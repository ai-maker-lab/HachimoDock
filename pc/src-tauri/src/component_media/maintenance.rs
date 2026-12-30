//! Sleep through empty service tables. Keep the same one-second maintenance
//! and five-tick version checks when the first service enters the table.
use super::{Host, Service};
use std::{
    sync::{Arc, Condvar},
    thread,
    time::{Duration, Instant},
};

pub(super) static SERVICE_ADDED: Condvar = Condvar::new();

fn skip_empty_ticks(due: Instant, now: Instant, tick: &mut u64) -> Instant {
    let skipped = now.saturating_duration_since(due).as_secs() + 1;
    *tick = tick.wrapping_add(skipped);
    due + Duration::from_secs(skipped)
}

pub(super) fn next_services(host: &Host, tick: &mut u64) -> Vec<Arc<Service>> {
    let mut due = Instant::now() + Duration::from_secs(1);
    loop {
        thread::sleep(due.saturating_duration_since(Instant::now()));
        let services = host.services.lock().unwrap();
        if !services.is_empty() {
            return services.values().cloned().collect();
        }
        // The sole insertion site notifies under host.services. A removal
        // before the next tick is handled by taking a fresh snapshot there.
        drop(
            SERVICE_ADDED
                .wait_while(services, |s| s.is_empty())
                .unwrap(),
        );
        due = skip_empty_ticks(due, Instant::now(), tick);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn service_arrival_preserves_the_original_version_check_phase() {
        let due = Instant::now();
        for seconds in [0, 1, 4, 5, 60, 86_400] {
            let mut tick = 2;
            let now = due + Duration::from_secs(seconds) + Duration::from_millis(250);
            let next = skip_empty_ticks(due, now, &mut tick);
            assert_eq!(next - now, Duration::from_millis(750));
            assert_eq!(tick, 2 + seconds + 1);
        }
        let mut tick = u64::MAX;
        assert_eq!(
            skip_empty_ticks(due, due, &mut tick),
            due + Duration::from_secs(1)
        );
        assert_eq!(tick, 0);
    }
}
