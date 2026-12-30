//! Bounded, per-source Agent snapshots. The host supplies storage and the
//! current source. A notification can invalidate data, never select a target.
pub mod cards;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeSet, VecDeque},
    sync::Arc,
    time::{Duration, Instant},
};

pub const RECONCILE: Duration = Duration::from_secs(4);
const MAX_KEYS: usize = 128;
const MAX_RETAINED_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Deserialize, Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    State,
    Speech,
}
#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Change {
    kind: Kind,
    keys: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Window {
    pub revision: u64,
    changes: Option<Vec<Change>>,
}

fn valid_key(s: &str) -> bool {
    let (id, session) = s
        .split_once("--session-")
        .map_or((s, None), |(a, b)| (a, Some(b)));
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
        && session.is_none_or(|hash| {
            hash.len() == 24
                && hash
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}
impl Window {
    /// A missing range or legacy counter forces a fresh baseline. Never
    /// combine different producer processes, even with identical revisions.
    pub fn continuous(&self, after: Option<u64>) -> Option<&[Change]> {
        let delta = self.revision.checked_sub(after?)?;
        let rows = self.changes.as_deref()?;
        (delta <= 64
            && rows.len() as u64 == delta
            && rows.iter().all(|row| {
                (1..=2).contains(&row.keys.len()) && row.keys.iter().all(|key| valid_key(key))
            }))
        .then_some(rows)
    }
}

/// Exactly one journal belongs to one Bridge launch. A lost or malformed
/// change still advances the revision, forcing clients to reconcile.
#[derive(Default)]
pub struct Journal {
    revision: u64,
    rows: VecDeque<Option<Change>>,
}

impl Journal {
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn publish(&mut self, kind: Kind, keys: Vec<String>) {
        self.revision += 1;
        let valid = (1..=2).contains(&keys.len())
            && keys.iter().all(|key| key.len() <= 100 && valid_key(key));
        if self.rows.len() == 64 {
            self.rows.pop_front();
        }
        self.rows.push_back(valid.then_some(Change { kind, keys }));
    }

    pub fn window(&self, after: Option<u64>) -> Window {
        let changes = after.and_then(|last| {
            let count = usize::try_from(self.revision.checked_sub(last)?).ok()?;
            let start = self.rows.len().checked_sub(count)?;
            self.rows
                .range(start..)
                .cloned()
                .collect::<Option<Vec<_>>>()
        });
        Window {
            revision: self.revision,
            changes,
        }
    }
}

#[test]
fn journal_falls_back_across_gaps_and_never_echoes_invalid_keys() {
    let mut journal = Journal::default();
    journal.publish(Kind::Speech, vec!["../private".into()]);
    assert!(journal.window(Some(0)).changes.is_none());
    for _ in 0..64 {
        journal.publish(Kind::State, vec!["codex".into()]);
    }
    assert_eq!(
        journal.window(Some(1)).continuous(Some(1)).unwrap().len(),
        64
    );
    assert!(journal.window(None).changes.is_none());
    assert!(journal.window(Some(0)).changes.is_none());
    assert!(journal.window(Some(66)).changes.is_none());
    assert!(journal.window(Some(65)).changes.unwrap().is_empty());
}

#[derive(Debug)]
pub struct Snapshot {
    pub key: String,
    pub modified: u64,
    pub bytes: usize,
    pub value: Value,
}

#[derive(Default)]
pub struct Index {
    source: String,
    refreshed: Option<Instant>,
    rows: Vec<Arc<Snapshot>>,
    invalid: BTreeSet<String>,
}
impl Index {
    pub fn invalidate(&mut self, kind: Kind, updates: Option<&[Change]>) {
        if self.refreshed.is_none() {
            return;
        }
        let Some(updates) = updates else {
            *self = Self::default();
            return;
        };
        for update in updates.iter().filter(|row| row.kind == kind) {
            for key in &update.keys {
                if self.invalid.len() >= MAX_KEYS {
                    *self = Self::default();
                    return;
                }
                self.invalid.insert(key.clone());
            }
        }
    }

    // Snapshot creation and changed-key refresh are separate operations.
    // Return immutable references so host I/O never holds an index lock.
    pub fn read(
        &mut self,
        source: &str,
        now: Instant,
        max_rows: usize,
        list: impl FnOnce() -> Vec<String>,
        mut load: impl FnMut(&str) -> Option<Snapshot>,
    ) -> Vec<Arc<Snapshot>> {
        let full = self.source != source
            || self
                .refreshed
                .is_none_or(|at| now.saturating_duration_since(at) >= RECONCILE);
        let keys = if full {
            self.rows.clear();
            self.source = source.to_owned();
            self.refreshed = Some(now);
            self.invalid.clear();
            list()
        } else if self.invalid.is_empty() {
            return self.rows.clone();
        } else {
            self.rows.retain(|r| !self.invalid.contains(&r.key));
            std::mem::take(&mut self.invalid).into_iter().collect()
        };
        for key in keys {
            if valid_key(&key) {
                if let Some(row) = load(&key) {
                    if row.key == key {
                        self.rows.push(Arc::new(row));
                    }
                }
            }
        }
        self.rows
            .sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.key.cmp(&b.key)));
        self.rows.truncate(max_rows);
        let mut size = 0usize;
        self.rows.retain(|row| {
            size = size.saturating_add(row.bytes);
            size <= MAX_RETAINED_BYTES
        });
        self.rows.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn window(revision: u64, key: &str) -> Window {
        serde_json::from_value(
            json!({"revision":revision,"changes":[{"kind":"state","keys":[key]}]}),
        )
        .unwrap()
    }
    fn row(key: &str) -> Option<Snapshot> {
        Some(Snapshot {
            key: key.to_owned(),
            modified: 4,
            bytes: 110,
            value: json!({"state":"ok"}),
        })
    }
    #[test]
    fn missing_and_cross_epoch_cursors_never_advance_an_index() {
        let next = window(4, "codex");
        assert!(next.continuous(Some(3)).is_some());
        for after in [None, Some(1), Some(4), Some(5)] {
            assert!(next.continuous(after).is_none());
        }
        for key in [
            "../outside",
            "aa/b",
            "a--session-xyz",
            "a\\b",
            "unicode🐾",
            "a.json",
            "",
        ] {
            assert!(window(4, key).continuous(Some(3)).is_none());
        }
        let old: Window = serde_json::from_value(json!({"revision":4})).unwrap();
        assert!(old.continuous(Some(3)).is_none());
    }
    #[test]
    fn two_transports_share_one_read_and_one_key_update() {
        let mut index = Index::default();
        let now = Instant::now();
        let key = "codex--session-1234567890abcdef12345678";
        let initial = index.read("codex", now, 64, || vec!["codex".into(), key.into()], row);
        assert_eq!(initial.len(), 2);
        let event = window(1, key);
        index.invalidate(Kind::State, event.continuous(Some(0)));
        let mut reads = Vec::new();
        let delta = index.read(
            "codex",
            now,
            64,
            || panic!("no scan"),
            |k| {
                reads.push(k.to_owned());
                row(k)
            },
        );
        assert_eq!(reads, [key]);
        let second = index.read(
            "codex",
            now,
            64,
            || panic!("no scan"),
            |_| panic!("no repeated IO"),
        );
        assert!(Arc::ptr_eq(&initial[0], &delta[0]));
        assert!(Arc::ptr_eq(&second[1], &delta[1]));
        assert!(!Arc::ptr_eq(&initial[1], &delta[1]));
        assert!(index
            .read("codex", now + RECONCILE, 64, Vec::new, row)
            .is_empty());
    }
    #[test]
    fn retired_invalidated_and_deleted_keys_never_leak_into_a_new_scope() {
        let mut index = Index::default();
        let now = Instant::now();
        index.read("codex", now, 64, || vec!["codex".into()], row);
        index.invalidate(Kind::State, window(1, "codex").continuous(Some(0)));
        assert!(index
            .read("codex", now, 64, || panic!(), |_| None)
            .is_empty());
        assert_eq!(
            index.read("openclaw", now, 64, || vec!["openclaw".into()], row)[0].key,
            "openclaw"
        );
        index.invalidate(Kind::State, None);
        assert!(index.read("openclaw", now, 64, Vec::new, row).is_empty());
    }
}
