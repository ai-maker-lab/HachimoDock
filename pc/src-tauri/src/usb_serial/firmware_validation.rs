//! Post-commit USB scheduling. Only full diagnostics and (when required)
//! image identity can complete an OTA. This policy never authorizes success.
use std::time::Duration;

const REBOOT_GRACE: Duration = Duration::from_secs(6);
const LEGACY_QUIET: Duration = Duration::from_secs(20);
const LEGACY_REOPEN: Duration = Duration::from_secs(30);
// A populated board can first advertise its new boot after 67s. The reader
// reacts to HELLO immediately. Reserve the final 20s for a lost announcement,
// a physical probe and the device's 8s self-test.
const RECOVERY_RESERVE: Duration = Duration::from_secs(20);
const BIND_GRACE: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Link {
    Offline,
    Binding(u64),
    Active(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    Reconnect,
    Health(u64),
    Validate(u64, bool),
    Expired,
}

pub(super) struct Policy {
    budget: Duration,
    original: u64,
    expects_offer: bool,
    generation: u64,
    binding_since: Option<Duration>,
    failures: u8,
    plain_retry: bool,
    requested_memory: bool,
}

impl Policy {
    pub(super) fn new(original: u64, expects_offer: bool, budget: Duration) -> Self {
        Self {
            budget,
            original,
            expects_offer,
            generation: original,
            binding_since: None,
            failures: 0,
            plain_retry: false,
            requested_memory: false,
        }
    }

    pub(super) fn next(&mut self, elapsed: Duration, link: Link) -> Step {
        if elapsed >= self.budget {
            return Step::Expired;
        }
        let fallback = self.budget.saturating_sub(RECOVERY_RESERVE);
        let generation = match link {
            Link::Offline => {
                return if elapsed < REBOOT_GRACE {
                    Step::Wait
                } else {
                    Step::Reconnect
                };
            }
            Link::Binding(id) if id == self.original => {
                let since = *self.binding_since.get_or_insert(elapsed);
                // The reader deliberately marks connected=false while awaiting
                // its nonce. Let even a last-moment offer finish the handshake.
                return if elapsed < fallback.max(since) + BIND_GRACE {
                    Step::Wait
                } else {
                    Step::Reconnect
                };
            }
            Link::Binding(_) => return Step::Wait,
            Link::Active(id) => id,
        };
        if generation != self.generation {
            self.generation = generation;
            self.failures = 0;
            self.plain_retry = false;
        }
        if generation == self.original {
            if self.expects_offer {
                // The old nonce cannot authenticate the new boot. Do not put
                // diagnostic traffic on the port before the new HELLO.
                return if elapsed < fallback {
                    Step::Wait
                } else {
                    Step::Reconnect
                };
            }
            if elapsed < LEGACY_QUIET {
                return Step::Wait;
            }
        }
        if self.failures >= 2 {
            return if generation == self.original && elapsed < LEGACY_REOPEN {
                Step::Wait
            } else {
                Step::Reconnect
            };
        }
        if generation == self.original || self.plain_retry {
            return Step::Validate(generation, false);
        }
        Step::Health(generation)
    }

    // A missing or legacy status still goes through ordinary diagnostics.
    // Request boot counters once, only after the image reports itself valid.
    pub(super) fn after_health(&mut self, image_state: Option<&str>) -> Step {
        if matches!(image_state, Some("new" | "pending_verify")) {
            self.pending();
            return Step::Wait;
        }
        let include_memory = image_state == Some("valid") && !self.requested_memory;
        self.requested_memory |= include_memory;
        Step::Validate(self.generation, include_memory)
    }

    pub(super) fn pending(&mut self) {
        self.failures = 0;
        self.plain_retry = false;
    }

    pub(super) fn query_failed(&mut self, included_memory: bool) {
        self.plain_retry = included_memory;
        if !included_memory {
            self.failures = self.failures.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Link::*, Policy, Step::*, *};
    const BUDGET: Duration = Duration::from_secs(90);
    fn ms(t: u64) -> Duration {
        Duration::from_millis(t)
    }

    #[test]
    fn loaded_board_waits_for_actual_hello_then_health_without_reopening() {
        let mut p = Policy::new(1, true, BUDGET);
        for t in (0..67_450).step_by(250) {
            assert_eq!(p.next(ms(t), Active(1)), Wait);
        }
        assert_eq!(p.next(ms(67_450), Binding(1)), Wait);
        assert_eq!(p.next(ms(67_500), Active(2)), Health(2));
        assert_eq!(p.after_health(Some("new")), Wait);
        assert_eq!(p.next(ms(73_000), Active(2)), Health(2));
        assert_eq!(p.after_health(Some("pending_verify")), Wait);
        assert_eq!(p.next(ms(75_900), Active(2)), Health(2));
        assert_eq!(p.after_health(Some("valid")), Validate(2, true));
    }

    #[test]
    fn late_bind_is_protected_but_missing_hello_or_stuck_nonce_gets_recovery() {
        let mut p = Policy::new(1, true, BUDGET);
        assert_eq!(p.next(ms(69_999), Active(1)), Wait);
        assert_eq!(p.next(ms(70_001), Binding(1)), Wait);
        assert_eq!(p.next(ms(73_000), Binding(1)), Wait);
        assert_eq!(p.next(ms(73_500), Active(2)), Health(2));
        let mut p = Policy::new(1, true, BUDGET);
        assert_eq!(p.next(ms(70_000), Active(1)), Reconnect);
        let mut p = Policy::new(1, true, BUDGET);
        assert_eq!(p.next(ms(68_000), Binding(1)), Wait);
        assert_eq!(p.next(ms(78_000), Binding(1)), Reconnect);
    }

    #[test]
    fn physical_loss_uses_its_own_grace_then_also_checks_lightweight_status() {
        let mut p = Policy::new(1, true, BUDGET);
        assert_eq!(p.next(ms(1_000), Offline), Wait);
        assert_eq!(p.next(ms(7_000), Offline), Reconnect);
        assert_eq!(p.next(ms(7_500), Active(3)), Health(3));
        assert_eq!(p.after_health(Some("pending_verify")), Wait);
        assert_eq!(p.next(ms(8_000), Offline), Reconnect);
        assert_eq!(p.next(ms(8_500), Active(4)), Health(4));
        assert_eq!(p.after_health(None), Validate(4, false));
        assert_eq!(p.next(ms(90_000), Offline), Expired);
        assert_eq!(p.next(ms(90_001), Active(4)), Expired);
    }

    #[test]
    fn old_generation_failures_do_not_reopen_new_generation_or_interrupt_binding() {
        let mut p = Policy::new(1, false, BUDGET);
        assert_eq!(p.next(ms(19_999), Active(1)), Wait);
        assert_eq!(p.next(ms(20_000), Active(1)), Validate(1, false));
        p.query_failed(false);
        assert_eq!(p.next(ms(25_500), Active(1)), Validate(1, false));
        p.query_failed(false);
        assert_eq!(p.next(ms(29_999), Active(1)), Wait);
        assert_eq!(p.next(ms(31_000), Active(1)), Reconnect);
        assert_eq!(p.next(ms(31_000), Binding(1)), Wait);
        assert_eq!(p.next(ms(31_500), Active(2)), Health(2));
        p.query_failed(false);
        assert_eq!(p.next(ms(39_000), Active(2)), Health(2));
        p.pending();
        p.query_failed(false);
        assert_eq!(p.next(ms(46_000), Active(2)), Health(2));
    }

    #[test]
    fn optional_boot_observation_failure_gets_one_plain_retry_without_reconnect() {
        let mut p = Policy::new(1, true, BUDGET);
        assert_eq!(p.next(ms(9_000), Active(2)), Health(2));
        p.query_failed(false);
        assert_eq!(p.next(ms(16_500), Active(2)), Health(2));
        assert_eq!(p.after_health(Some("valid")), Validate(2, true));
        p.query_failed(true);
        assert_eq!(p.next(ms(22_000), Active(2)), Validate(2, false));
        p.pending();
        assert_eq!(p.next(ms(23_000), Active(2)), Health(2));
        assert_eq!(p.after_health(Some("valid")), Validate(2, false));
    }
}
