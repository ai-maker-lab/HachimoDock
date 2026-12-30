//! A revision is a wake-up hint only. Each transport still runs its own
//! connection, ownership, freshness and deduplication checks before sending.
use crate::bridge_capability;
pub(crate) use hachimi_agent::Kind;
use hachimi_agent::{Change, Index, Snapshot, Window, RECONCILE};
use std::{
    io::Read,
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};
use std::{path::Path, sync::Arc};

#[cfg(any(target_os = "macos", windows))]
mod directory;

const TICK: Duration = Duration::from_millis(800);
const COALESCE: Duration = Duration::from_millis(15);

#[derive(Default)]
struct State {
    sequence: u64,
    connected: bool,
}

static STATE: Mutex<State> = Mutex::new(State {
    sequence: 0,
    connected: false,
});
static WAKE: Condvar = Condvar::new();

pub(crate) fn binding_changed() {
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    state.sequence = state.sequence.wrapping_add(1);
    WAKE.notify_all();
}

static RECORDS: std::sync::LazyLock<[Mutex<Index>; 2]> = std::sync::LazyLock::new(Default::default);

fn index_for(kind: Kind) -> &'static Mutex<Index> {
    &RECORDS[match kind {
        Kind::State => 0,
        Kind::Speech => 1,
    }]
}

// The reconnect path needs a fresh read. It uses the same file and size
// checks as the incremental index, without waiting for cache expiry.
pub(crate) fn read_record(path: &Path, key: &str) -> Option<Snapshot> {
    let info = std::fs::symlink_metadata(path).ok()?;
    const LIMIT: u64 = 256 * 1024;
    if !info.is_file() || info.len() > LIMIT {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let modified = file
        .metadata()
        .ok()?
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis() as u64;
    let mut bytes = Vec::new();
    file.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > LIMIT {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    if !value.is_object() {
        return None;
    }
    Some(Snapshot {
        key: key.into(),
        modified,
        bytes: bytes.len(),
        value,
    })
}

pub(crate) fn snapshots(
    kind: Kind,
    directory: &Path,
    source: &str,
    now_ms: u64,
) -> Vec<Arc<Snapshot>> {
    if source.is_empty() {
        return Vec::new();
    }
    let live = STATE.lock().is_ok_and(|s| s.connected);
    #[cfg(any(target_os = "macos", windows))]
    if !live {
        directory::observe(kind, directory);
    }
    let mut index = index_for(kind)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Unknown producers have no reliable invalidation channel.
    if !live {
        *index = Index::default();
    }
    let rows = index.read(
        source,
        Instant::now(),
        crate::USB_BRIDGE_SCAN_MAX_FILES,
        || {
            crate::recent_bridge_json_paths(directory, now_ms, source)
                .into_iter()
                .filter_map(|p| p.file_stem()?.to_str().map(str::to_owned))
                .collect()
        },
        |key| {
            if crate::usb_state_source_from_file_stem(key) != source {
                return None;
            }
            let path = directory.join(format!("{key}.json"));
            read_record(&path, key)
        },
    );
    drop(index);
    // TTL and payload ownership remain live checks on every consumption.
    rows.into_iter()
        .filter(|row| {
            let at = row.value["tsMs"]
                .as_u64()
                .filter(|t| *t != 0)
                .unwrap_or(row.modified);
            now_ms.saturating_sub(at) <= crate::USB_STATE_MAX_AGE_MS
                && now_ms.saturating_sub(row.modified) <= crate::USB_STATE_MAX_AGE_MS
        })
        .collect()
}

fn update(connected: bool, changed: bool, delta: Option<&[Change]>) {
    if changed || !connected {
        for kind in [Kind::State, Kind::Speech] {
            if let Ok(mut index) = index_for(kind).lock() {
                index.invalidate(kind, delta);
            }
        }
    }
    let mut state = STATE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if changed || connected != state.connected {
        state.connected = connected;
        state.sequence = state.sequence.wrapping_add(1);
        WAKE.notify_all();
    }
}

#[derive(Default)]
pub(crate) struct Listener {
    seen: u64,
    last_scan: Option<Instant>,
    disconnected: bool,
}

impl Listener {
    // An explicit connection/pairing notification still wakes immediately.
    // Fall back to a longer recheck only when there is no input to poll.
    pub(crate) fn no_target(&mut self) {
        self.disconnected = true;
    }

    fn interval(&mut self) -> Duration {
        if std::mem::take(&mut self.disconnected) {
            Duration::from_secs(8)
        } else {
            TICK
        }
    }

    pub(crate) fn wait(&mut self) {
        let state = STATE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let interval = self.interval();
        let (next, _) = WAKE
            .wait_timeout_while(state, interval, |s| s.sequence == self.seen)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.seen != next.sequence {
            self.seen = next.sequence;
            self.last_scan = None;
        }
    }

    // A capture can start after a scan was admitted. Do not let the
    // reconciliation interval suppress that last unsent snapshot.
    pub(crate) fn defer_scan(&mut self) {
        self.last_scan = None;
    }

    pub(crate) fn scan_due(&mut self, force: bool) -> bool {
        let online = STATE.lock().is_ok_and(|s| s.connected);
        self.due(Instant::now(), online, force)
    }

    fn due(&mut self, now: Instant, online: bool, force: bool) -> bool {
        if !force
            && online
            && self
                .last_scan
                .is_some_and(|at| now.duration_since(at) < RECONCILE)
        {
            return false;
        }
        self.last_scan = Some(now);
        true
    }
}

// A native-only cursor with optional bounded invalidation keys. No user content.
// On an older Bridge, disconnect, missing capability or bad reply we return
// to the old polling interval and periodically try to re-establish the wait.
fn read_revision(
    client: &reqwest::blocking::Client,
    previous: Option<&(String, u64)>,
) -> Option<(String, Window)> {
    let cap = bridge_capability::load("read").ok()?;
    let mut request = client
        .get(format!("{}/agent/state-revision?keys=1", cap.base_url))
        .bearer_auth(&cap.token);
    if let Some((_, counter)) = previous.filter(|(epoch, _)| *epoch == cap.epoch) {
        request = request.query(&[("after", counter)]);
    }
    Some((cap.epoch, read_window(request)?))
}

fn read_window(request: reqwest::blocking::RequestBuilder) -> Option<Window> {
    let response = request.send().ok()?.error_for_status().ok()?;
    let mut body = Vec::new();
    response.take(32769).read_to_end(&mut body).ok()?;
    if body.len() > 32768 {
        return None;
    }
    serde_json::from_slice(&body).ok()
}

pub(super) fn start() {
    std::thread::spawn(|| {
        let mut legacy_client = None;
        let mut previous = None;
        loop {
            if previous.is_none() {
                crate::bridge_runtime::wait_for_publication();
            }
            let next = crate::bridge_runtime::ready().and_then(|instance| {
                crate::bridge_http::read_revision(instance, previous.as_ref())
                    .unwrap_or_else(|| {
                        if legacy_client.is_none() {
                            legacy_client = bridge_capability::blocking_client(Duration::from_secs(18)).ok();
                        }
                        read_revision(legacy_client.as_ref()?, previous.as_ref())
                    })
            });
            let cursor = next.as_ref().map(|(epoch, w)| (epoch.clone(), w.revision));
            let delta = next.as_ref().and_then(|(epoch, w)| {
                w.continuous(
                    previous
                        .as_ref()
                        .filter(|(e, _)| e == epoch)
                        .map(|(_, n)| *n),
                )
            });
            update(next.is_some(), cursor != previous, delta);
            previous = cursor;
            std::thread::sleep(if previous.is_some() {
                COALESCE
            } else {
                Duration::from_secs(3)
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_and_indexed_reads_reject_oversize_and_non_object_records() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("codex.json");
        std::fs::write(&path, b"{}").unwrap();
        assert!(read_record(&path, "codex").is_some());
        std::fs::write(&path, b"[]").unwrap();
        assert!(read_record(&path, "codex").is_none());
        std::fs::write(&path, format!("{{}}{}", " ".repeat(256 * 1024))).unwrap();
        assert!(read_record(&path, "codex").is_none());
        #[cfg(unix)]
        {
            let alias = root.path().join("alias.json");
            std::fs::write(&path, b"{}").unwrap();
            std::os::unix::fs::symlink(&path, &alias).unwrap();
            assert!(read_record(&alias, "alias").is_none());
        }
    }

    #[test]
    fn disconnected_backoff_requires_fresh_absence_on_each_pass() {
        let mut receiver = Listener::default();
        assert_eq!(receiver.interval(), TICK);
        receiver.no_target();
        assert_eq!(receiver.interval(), Duration::from_secs(8));
        assert_eq!(receiver.interval(), TICK);
    }

    #[test]
    fn updates_and_reconnects_bypass_idle_reconciliation() {
        let now = Instant::now();
        let mut receiver = Listener::default();
        assert!(receiver.due(now, true, false));
        assert!(!receiver.due(now + TICK, true, false));
        assert!(receiver.due(now + RECONCILE, true, false));
        assert!(receiver.due(now + RECONCILE, true, true));
        assert!(receiver.due(now + RECONCILE, false, false));
        assert!(receiver.due(now + RECONCILE + TICK, false, false));
    }
}

#[cfg(test)]
#[path = "delivery_benchmark.rs"]
mod delivery_benchmark;

#[test]
fn ptt_burst_rescans_once_after_release_even_without_another_publication() {
    let mut listener = Listener::default();
    let now = Instant::now();
    assert!(listener.due(now, true, false));
    for _ in 0..80 {
        listener.defer_scan();
    }
    assert!(listener.due(now, true, false));
    assert!(!listener.due(now, true, false));
    assert!(listener.due(now, true, true));
}
