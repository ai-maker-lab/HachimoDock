//! Restore only an unexpectedly lost managed adapter. The lifecycle lock in
//! the launcher serializes the final identity check with Stop and Restart.
//! No application request is replayed as part of recovery.
use super::{lookup, Exchange, Instance};
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, Weak,
    },
    time::{Duration, Instant},
};

// Only explicit stop/restart, profile removal, or a new supervisor retires
// the intent. A failed recovery can leave the slot empty for the next try.
static GENERATION: AtomicU64 = AtomicU64::new(0);
static EXITING: AtomicBool = AtomicBool::new(false);
static RETRIES: Mutex<Retries> = Mutex::new(Retries {
    last: None,
    attempts: 0,
});
struct Retries {
    last: Option<Instant>,
    attempts: usize,
}
impl Retries {
    fn next(&mut self, now: Instant) -> Option<Duration> {
        if self
            .last
            .is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(120))
        {
            self.attempts = 0;
        }
        let seconds = *[1, 3, 10].get(self.attempts)?;
        self.attempts += 1;
        self.last = Some(now);
        Some(Duration::from_secs(seconds))
    }
}

pub(crate) fn cancel_recovery() {
    GENERATION.fetch_add(1, Ordering::AcqRel);
}

pub(crate) fn exiting() -> bool {
    EXITING.load(Ordering::Acquire)
}

pub(crate) fn shutdown() {
    EXITING.store(true, Ordering::Release);
}

#[derive(Clone)]
pub(crate) struct Ticket {
    instance: Instance,
    expected: Weak<Exchange>,
    generation: u64,
    retrying: bool,
}
impl Ticket {
    fn valid(
        &self,
        generation: u64,
        closing: bool,
        current: Option<Instance>,
        active: Option<&Arc<Exchange>>,
    ) -> bool {
        if closing || self.generation != generation {
            return false;
        }
        match current {
            None => self.retrying && active.is_none(),
            Some(instance) if instance == self.instance => active.is_some_and(|ex| {
                !ex.active() && Weak::ptr_eq(&self.expected, &Arc::downgrade(ex))
            }),
            _ => false,
        }
    }
    pub(crate) fn current(&self) -> bool {
        let current = crate::bridge_runtime::current();
        let active = lookup(self.instance);
        self.valid(
            GENERATION.load(Ordering::Acquire),
            exiting(),
            current,
            active.as_ref(),
        )
    }
}

pub(crate) fn supervise(app: tauri::AppHandle, pid: u32) {
    let Some(instance) = crate::bridge_runtime::current().filter(|i| i.pid == pid) else {
        return;
    };
    let Some(exchange) = lookup(instance) else {
        return;
    };
    let mut stop = exchange.subscribe();
    let mut ticket = Ticket {
        instance,
        expected: Arc::downgrade(&exchange),
        generation: GENERATION.fetch_add(1, Ordering::AcqRel).wrapping_add(1),
        retrying: false,
    };
    tauri::async_runtime::spawn(async move {
        if !*stop.borrow_and_update() {
            let _ = stop.changed().await;
        }
        while ticket.current() {
            let delay = RETRIES
                .lock()
                .ok()
                .and_then(|mut retries| retries.next(Instant::now()));
            let Some(delay) = delay else {
                eprintln!("[bridge-runtime] adapter recovery paused after repeated exits");
                return;
            };
            tokio::time::sleep(delay).await;
            if !ticket.current() {
                return;
            }
            let next = ticket.clone();
            let handle = app.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                crate::ensure_bridge_runtime_guarded(handle, None, Some(next))
            })
            .await;
            match result {
                Ok(Ok(status)) if status.running || status.mode == "inactive" => return,
                Err(_) => return,
                _ => ticket.retrying = true,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_slot_retry_requires_a_failed_attempt_and_the_same_lifecycle() {
        let instance = Instance {
            pid: 11,
            ports: crate::bridge_runtime::Ports::DEFAULT,
        };
        let mut ticket = Ticket {
            instance,
            expected: Weak::new(),
            generation: 9,
            retrying: false,
        };
        assert!(!ticket.valid(9, false, None, None));
        ticket.retrying = true;
        assert!(ticket.valid(9, false, None, None));
        assert!(!ticket.valid(9, true, None, None));
        assert!(!ticket.valid(10, false, None, None));
        assert!(!ticket.valid(9, false, Some(instance), None));
        assert!(!ticket.valid(
            9,
            false,
            Some(Instance {
                pid: 12,
                ..instance
            }),
            None
        ));
    }

    #[test]
    fn recovery_is_limited_and_resets_after_a_quiet_interval() {
        let now = Instant::now();
        let mut tries = Retries {
            last: None,
            attempts: 0,
        };
        for seconds in [1, 3, 10] {
            assert_eq!(tries.next(now), Some(Duration::from_secs(seconds)));
        }
        assert_eq!(tries.next(now + Duration::from_secs(119)), None);
        assert_eq!(
            tries.next(now + Duration::from_secs(120)),
            Some(Duration::from_secs(1))
        );
    }
}
