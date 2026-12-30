//! A poll with no live route can do no work while load_peer() is guaranteed
//! to return the same cached absence. A pairing write interrupts that wait.
use super::{component_events::pairing_revision, PEER_CACHE, PEER_CACHE_TTL};
use std::{
    sync::Condvar,
    thread,
    time::{Duration, Instant},
};

pub(super) static CACHE_CHANGED: Condvar = Condvar::new();

// Keep the worker's normal tick boundaries, including after notification.
fn next_tick(interval: Duration, after: Duration) -> Duration {
    let count = after.as_nanos().div_ceil(interval.as_nanos()).max(1);
    interval.saturating_mul(u32::try_from(count).unwrap_or(u32::MAX))
}

fn absent_since<T>(cache: &Option<(u64, Instant, Option<T>)>, revision: u64) -> Option<Instant> {
    match cache {
        Some((id, at, None)) if *id == revision => Some(*at),
        _ => None,
    }
}

pub(super) fn wait(interval: Duration) {
    let start = Instant::now();
    let mut deadline = interval;
    if let Ok(cache) = PEER_CACHE.lock() {
        let revision = pairing_revision();
        if let Some(at) = absent_since(&cache, revision) {
            let remaining = PEER_CACHE_TTL.saturating_sub(start.saturating_duration_since(at));
            if remaining > interval {
                let due = next_tick(interval, remaining);
                // The predicate and invalidation use the same lock. Never
                // extend this sleep when another reader refreshes the cache.
                drop(CACHE_CHANGED.wait_timeout_while(
                    cache,
                    due.saturating_sub(start.elapsed()),
                    |c| pairing_revision() == revision && absent_since(c, revision) == Some(at),
                ));
                deadline = next_tick(interval, start.elapsed()).min(due);
            }
        }
    }
    let left = deadline.saturating_sub(start.elapsed());
    if !left.is_zero() {
        thread::sleep(left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_explicit_negative_on_the_same_pairing_can_skip_ticks() {
        let now = Instant::now();
        let empty = Some((7, now, None::<()>));
        assert_eq!(absent_since(&empty, 7), Some(now));
        assert_eq!(absent_since(&empty, 8), None);
        assert_eq!(absent_since::<()>(&None, 7), None);
        assert_eq!(absent_since(&Some((7, now, Some(()))), 7), None);
    }

    #[test]
    fn expiry_and_pairing_notifications_resume_on_the_original_poll_grid() {
        let voice = Duration::from_millis(250);
        let events = Duration::from_millis(1800);
        assert_eq!(next_tick(voice, PEER_CACHE_TTL), Duration::from_secs(5));
        assert_eq!(
            next_tick(events, PEER_CACHE_TTL),
            Duration::from_millis(5400)
        );
        for interval in [voice, events] {
            assert_eq!(next_tick(interval, Duration::ZERO), interval);
            for ms in 1..=5000 {
                let elapsed = Duration::from_millis(ms);
                let due = next_tick(interval, elapsed);
                assert!(due >= elapsed && due - elapsed < interval);
                assert_eq!(due.as_nanos() % interval.as_nanos(), 0);
            }
        }
    }
}
