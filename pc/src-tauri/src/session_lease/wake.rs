//! A burst sets one bit. Notifications never carry a device command, and a
//! missed signal cannot prevent the regular recovery and expiry checks.
use serde_json::Value;
use std::{
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

const HEARTBEAT: Duration = Duration::from_secs(2);
const MIN_GAP: Duration = Duration::from_millis(80);

pub(super) fn changed(previous: Option<&Value>, next: &Value) -> bool {
    let Some(cards) = next["sessions"].as_array().filter(|rows| !rows.is_empty()) else {
        return false;
    };
    let Some(old) = previous else { return true };
    let Some(before) = old["sessions"].as_array() else {
        return true;
    };
    old["sessionId"] != next["sessionId"]
        || before.len() != cards.len()
        || before.iter().zip(cards).any(|(a, b)| {
            ["id", "state", "title", "content"]
                .iter()
                .any(|k| a[*k] != b[*k])
        })
}

pub(super) struct Clock {
    pending: Mutex<bool>,
    wake: Condvar,
}
impl Clock {
    pub(super) const fn new() -> Self {
        Self {
            pending: Mutex::new(false),
            wake: Condvar::new(),
        }
    }
    pub(super) fn notify(&self) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        if !*pending {
            *pending = true;
            self.wake.notify_one();
        }
    }
    pub(super) fn wait(&self) {
        let since = Instant::now();
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let interval = if *pending { MIN_GAP } else { HEARTBEAT };
            let remaining = interval.saturating_sub(since.elapsed());
            if remaining.is_zero() {
                *pending = false;
                return;
            }
            let (next, _) = self
                .wake
                .wait_timeout(pending, remaining)
                .unwrap_or_else(|e| e.into_inner());
            pending = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn wake_only_for_a_visible_change_not_an_empty_queue_or_timer() {
        let card = json!({"sessionId":"a","sessions":[{"id":"a","title":"one","state":"done","terminalRemainingMs":50000}]});
        assert!(!changed(Some(&card), &json!({"sessions":[]})));
        let mut next = card.clone();
        next["sessions"][0]["terminalRemainingMs"] = json!(45000);
        next["sessions"][0]["transitionRevision"] = json!(23);
        assert!(!changed(Some(&card), &next));
        next["sessions"][0]["content"] = json!("new text");
        assert!(changed(Some(&card), &next));
    }
    #[test]
    fn a_burst_is_coalesced_even_when_it_arrives_before_the_worker_waits() {
        let clock = Clock::new();
        for _ in 0..500 {
            clock.notify();
        }
        let start = Instant::now();
        clock.wait();
        assert!(start.elapsed() >= MIN_GAP);
        assert!(!*clock.pending.lock().unwrap());
        assert_eq!(HEARTBEAT, Duration::from_secs(2));
    }
}
