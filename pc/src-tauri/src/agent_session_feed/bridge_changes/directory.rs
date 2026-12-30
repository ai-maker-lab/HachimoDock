//! Older publishers replace state and speech files atomically but have no
//! authenticated revision stream. A directory notification only shortens the
//! next recheck. Never grant it the authority to mark an index current.
use super::{Kind, STATE, WAKE};
use std::{
    path::Path,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const LEASE: Duration = Duration::from_secs(8);
const MIN_INTERVAL: Duration = Duration::from_millis(80);
type Demand = Mutex<Option<Instant>>;
static STATE_READERS: Demand = Mutex::new(None);
static SPEECH_READERS: Demand = Mutex::new(None);

fn request(slot: &Demand, now: Instant) -> bool {
    let Ok(mut current) = slot.lock() else {
        return false;
    };
    current.replace(now + LEASE).is_none()
}

fn renew(slot: &Demand, now: Instant, available: bool) -> bool {
    let Ok(mut expiry) = slot.lock() else {
        return false;
    };
    if available && expiry.is_some_and(|until| now < until) {
        return true;
    }
    *expiry = None;
    false
}

fn hint(state: &mut super::State) -> bool {
    if state.connected {
        return false;
    }
    state.sequence = state.sequence.wrapping_add(1);
    true
}

pub(super) fn observe(kind: Kind, path: &Path) {
    let (slot, name) = match kind {
        Kind::State => (&STATE_READERS, "pet-manager-bridge-state"),
        Kind::Speech => (&SPEECH_READERS, "pet-manager-bridge-speech"),
    };
    if path.file_name().is_none_or(|leaf| leaf != name) || !request(slot, Instant::now()) {
        return;
    }
    let watching = std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.is_dir())
        .and_then(|_| platform::Watch::open(path));
    let Some(mut watch) = watching else {
        renew(slot, Instant::now(), false);
        return;
    };
    // Limited to one thread per directory, started only on fallback reads.
    let worker = thread::Builder::new()
        .name(format!("observe-{kind:?}"))
        .spawn(move || loop {
            let event = watch.wait(LEASE);
            let Ok(mut state) = STATE.lock() else {
                renew(slot, Instant::now(), false);
                return;
            };
            if !renew(slot, Instant::now(), !state.connected && event.is_some()) {
                return;
            }
            if event == Some(true) && hint(&mut state) {
                WAKE.notify_all();
            }
            drop(state);
            if event == Some(true) {
                thread::sleep(MIN_INTERVAL);
            }
        });
    if worker.is_err() {
        renew(slot, Instant::now(), false);
    }
}

use crate::directory_watch as platform;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_watcher_runs_until_the_last_reader_expires_or_the_stream_returns() {
        let now = Instant::now();
        let slot = Mutex::new(None);
        assert!(request(&slot, now));
        assert!(!request(&slot, now + MIN_INTERVAL));
        assert!(renew(&slot, now + LEASE, true));
        assert!(!renew(&slot, now + LEASE + MIN_INTERVAL, true));
        assert!(request(&slot, now));
        assert!(!renew(&slot, now, false));
        assert!(request(&slot, now));
    }

    #[test]
    fn hints_do_not_override_managed_revisions_or_mark_a_cache_current() {
        let mut state = super::super::State::default();
        assert!(hint(&mut state));
        assert!(!state.connected);
        assert_eq!(state.sequence, 1);
        state.connected = true;
        assert!(!hint(&mut state));
        assert_eq!(state.sequence, 1);
    }

    #[test]
    fn observes_real_atomic_publication_without_watching_the_parent() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("pet-manager-bridge-state");
        std::fs::create_dir(&dir).unwrap();
        let mut watch = platform::Watch::open(&dir).unwrap();
        let temp = root.path().join("pending");
        std::fs::write(&temp, b"{}").unwrap();
        assert_eq!(watch.wait(Duration::from_millis(20)), Some(false));
        std::fs::rename(temp, dir.join("codex.json")).unwrap();
        assert_eq!(watch.wait(Duration::from_secs(2)), Some(true));
    }
}
