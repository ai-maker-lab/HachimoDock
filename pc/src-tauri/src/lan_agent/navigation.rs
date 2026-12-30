//! Selector 4 is a repeated peek, not a stream of new joystick inputs.
//! Keep receipts across WebView replacement and never transfer authorization
//! across a boot, device, or pairing. Manual desktop switches do not use these.
use super::{component_events, read_local_selection, LocalSelection, Peer};
use std::{io::Read, path::Path, sync::Mutex};

const MAX_AGE_MS: u64 = 8_000;
// The board repeats its last input for LAN_LEASE_MS (ten seconds). A
// process restart must not refresh the age of an already consumed input.
const DEVICE_LEASE_MS: u64 = 10_000;
static LAST: Mutex<Option<Receipt>> = Mutex::new(None);

#[derive(Debug)]
struct Receipt {
    revision: u64,
    board: String,
    boot: String,
    sequence: u32,
    origin: String,
    direction: i8,
    at: u64,
    taken: bool,
    submitted: bool,
}

impl Receipt {
    fn matches(&self, board: &str, boot: &str, revision: u64, seq: u32) -> bool {
        self.board == board
            && self.boot == boot
            && self.revision == revision
            && self.sequence == seq
    }

    fn fresh(&self, now: u64) -> bool {
        now.checked_sub(self.at).is_some_and(|age| age < MAX_AGE_MS)
    }

    fn claim(&mut self, now: u64) -> bool {
        if self.taken || !self.fresh(now) {
            return false;
        }
        self.taken = true;
        true
    }

    fn submit(&mut self, row: &LocalSelection, now: u64) -> bool {
        if !self.taken
            || self.submitted
            || !self.fresh(now)
            || self.boot != row.boot_id
            || self.sequence != row.sequence
            || self.direction != row.direction
            || self.origin != row.agent_id
        {
            return false;
        }
        self.submitted = true;
        true
    }
}

fn observe_at(
    last: &mut Option<Receipt>,
    board: &str,
    revision: u64,
    row: &LocalSelection,
    now: u64,
) {
    if row.sequence == 0 || board.is_empty() || row.boot_id.is_empty() {
        return;
    }
    if let Some(old) = last.as_ref() {
        if old.revision == revision && old.board == board && old.boot == row.boot_id {
            // Repeated peeks must never extend the deadline. Accept u32 wrap.
            let step = row.sequence.wrapping_sub(old.sequence);
            if step == 0 || step >= 1 << 31 {
                return;
            }
        }
    }
    *last = Some(Receipt {
        board: board.into(),
        boot: row.boot_id.clone(),
        revision,
        sequence: row.sequence,
        direction: row.direction,
        origin: row.agent_id.clone(),
        at: now,
        taken: false,
        submitted: false,
    });
}

pub(super) fn observe(board: &str, revision: u64, row: &LocalSelection) {
    if let Ok(mut last) = LAST.lock() {
        if revision == component_events::pairing_revision() {
            observe_at(
                &mut last,
                board,
                revision,
                row,
                crate::current_timestamp_ms(),
            );
        }
    }
}

pub(super) fn consumed(board: &str, boot: &str, revision: u64, seq: u32) -> bool {
    LAST.lock().is_ok_and(|last| {
        last.as_ref()
            .is_some_and(|entry| entry.taken && entry.matches(board, boot, revision, seq))
    })
}

// This is a denial record, never authorization. No Agent names, pairing keys,
// session IDs or drafts are persisted. Pair revisions are process-local; the
// device boot identity and the board sequence survive a desktop restart.
#[derive(serde::Serialize, serde::Deserialize)]
struct Consumed {
    board: String,
    boot: String,
    sequence: u32,
    at: u64,
}

fn claim_once(path: &Path, row: &mut Receipt, now: u64) -> Option<()> {
    if !row.claim(now) {
        return None;
    }
    // On an I/O error the input remains consumed, never eligible for submit.
    row.submitted = true;
    let mut history: Vec<Consumed> = match std::fs::File::open(path) {
        Ok(file) => serde_json::from_reader(file.take(64 * 1024)).ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(_) => return None,
    };
    history.retain(|item| now.saturating_sub(item.at) < DEVICE_LEASE_MS);
    if history.iter().any(|item| {
        item.board == row.board && item.boot == row.boot && item.sequence == row.sequence
    }) {
        return None;
    }
    // Only the newest sequence can be returned by selector 4 on this boot.
    history.retain(|item| item.board != row.board || item.boot != row.boot);
    history.push(Consumed {
        board: row.board.clone(),
        boot: row.boot.clone(),
        sequence: row.sequence,
        at: now,
    });
    crate::device_bindings::write_json(path, &history).ok()?;
    row.submitted = false;
    Some(())
}

#[tauri::command]
pub(crate) async fn take_wifi_navigation(
    window: tauri::WebviewWindow,
    board_device_id: String,
    boot_id: String,
    sequence: u32,
    origin: String,
    direction: i8,
) -> Option<serde_json::Value> {
    if window.label() != "main" || !matches!(direction, -1 | 1) || origin.is_empty() {
        return None;
    }
    tauri::async_runtime::spawn_blocking(move || {
        let path = super::config_path().ok()?.with_file_name("navigation-receipts.json");
        let mut last = LAST.lock().ok()?;
        let row = last.as_mut()?;
        if !row.matches(&board_device_id, &boot_id, component_events::pairing_revision(), sequence)
            || row.origin != origin || row.direction != direction {
            return None;
        }
        claim_once(&path, row, crate::current_timestamp_ms())?;
        Some(serde_json::json!({"observedAt": row.at, "expiresAt": row.at.saturating_add(MAX_AGE_MS)}))
    }).await.ok().flatten()
}

// Recheck the device's own expiry after session discovery and pairing checks.
// The board may have received newer input while the profile queue was busy.
pub(super) fn submit(peer: &Peer, board: &str, boot: &str, seq: u32) -> bool {
    let Ok(row) = read_local_selection(peer, boot, 4) else {
        return false;
    };
    if crate::session_lease::paired_agent(board).as_deref() != Some(row.agent_id.as_str()) {
        return false;
    }
    LAST.lock().is_ok_and(|mut last| {
        last.as_mut().is_some_and(|entry| {
            entry.matches(board, boot, component_events::pairing_revision(), seq)
                && entry.submit(&row, crate::current_timestamp_ms())
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wifi_joystick_once_across_poll_rebuild_and_expiry() {
        let mut last = None;
        let mut row = LocalSelection {
            navigation_poll: true,
            boot_id: "boot".into(),
            agent_id: "codex".into(),
            session_id: String::new(),
            direction: 1,
            sequence: 8,
        };
        observe_at(&mut last, "board", 1, &row, 10);
        assert!(last.as_mut().unwrap().claim(11));
        observe_at(&mut last, "board", 1, &row, 20);
        let e = last.as_mut().unwrap();
        assert!(!e.claim(21));
        assert!(!e.matches("other", "boot", 1, 8));
        assert!(!e.matches("board", "boot", 2, 8));
        assert!(!e.matches("board", "other", 1, 8));
        assert!(e.submit(&row, 22));
        assert!(!e.submit(&row, 23));
        row.sequence = 9;
        observe_at(&mut last, "board", 1, &row, 30);
        assert!(last.as_mut().unwrap().claim(31));
        observe_at(&mut last, "board", 1, &row, 8_029);
        assert!(!last.as_mut().unwrap().submit(&row, 8_030));
        row.sequence = 8;
        observe_at(&mut last, "board", 1, &row, 8_031);
        assert_eq!(last.as_ref().unwrap().sequence, 9);
        row.boot_id = "next".into();
        observe_at(&mut last, "board", 1, &row, 8_032);
        assert!(last.as_mut().unwrap().claim(8_033));
        row.sequence += 1;
        assert!(!last.as_mut().unwrap().submit(&row, 8_034));
    }

    #[test]
    fn wifi_consumption_survives_desktop_restart_without_losing_the_first_real_input() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("private/navigation-receipts.json");
        // Every call starts with a new process-local inbox and pairing revision.
        let restart = |board: &str, boot: &str, sequence, now| {
            let mut last = None;
            let row = LocalSelection {
                navigation_poll: true,
                boot_id: boot.into(),
                agent_id: "codex".into(),
                session_id: String::new(),
                direction: 1,
                sequence,
            };
            observe_at(&mut last, board, now, &row, now);
            let entry = last.as_mut().unwrap();
            let admitted = claim_once(&path, entry, now).is_some();
            assert_eq!(entry.submit(&row, now), admitted);
            admitted
        };
        assert!(restart("board", "boot", 8, 1_000));
        assert!(!restart("board", "boot", 8, 1_001));
        assert!(restart("second", "boot", 8, 1_002));
        assert!(restart("board", "new-boot", 8, 1_003));
        assert!(!restart("board", "boot", 8, 10_999));
        assert!(restart("board", "boot", 8, 11_000));
        assert!(restart("board", "boot", 9, 11_001));
        assert!(!restart("board", "boot", 9, 11_002));
        let text = std::fs::read_to_string(path).unwrap();
        assert!(!text.contains("codex"));
    }
}
