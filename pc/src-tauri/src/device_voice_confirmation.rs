//! One physical confirmation and one ready draft belong to one recording.
//! Either can arrive first. A desktop task can claim an unconfirmed, ready
//! draft, but cannot steal a confirmation already held for finalization.
use std::sync::atomic::{AtomicU8, Ordering};

const WAITING: u8 = 0;
const PRESSED: u8 = 1;
const READY: u8 = 2;
const CLAIMED: u8 = 3;

#[derive(Default)]
pub(super) struct DraftConfirmation(AtomicU8);

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Press {
    Rejected,
    Consumed,
    Submit,
}

impl DraftConfirmation {
    pub fn ready(&self) -> bool {
        self.0.load(Ordering::Acquire) >= READY
    }

    // Return true only to the caller that owns this submission.
    pub fn publish_ready(&self) -> bool {
        self.0.fetch_or(READY, Ordering::AcqRel) == PRESSED
    }

    pub fn press(&self, allow_early: bool) -> Press {
        let previous =
            self.0
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| match state {
                    WAITING if allow_early => Some(PRESSED),
                    READY => Some(CLAIMED),
                    _ => None,
                });
        match previous {
            Ok(READY) => Press::Submit,
            Err(WAITING) => Press::Rejected,
            _ => Press::Consumed,
        }
    }

    pub fn claim_for_desktop_task(&self) -> bool {
        self.0
            .compare_exchange(READY, CLAIMED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_arrival_orders_and_replays_have_exactly_one_owner() {
        for early in [false, true] {
            let gate = DraftConfirmation::default();
            assert!(!gate.claim_for_desktop_task());
            assert_eq!(gate.press(false), Press::Rejected);
            if early {
                assert_eq!(gate.press(true), Press::Consumed);
                assert_eq!(gate.press(true), Press::Consumed);
                assert!(gate.publish_ready());
            } else {
                assert!(!gate.publish_ready());
                assert_eq!(gate.press(false), Press::Submit);
            }
            assert!(gate.ready());
            assert!(!gate.publish_ready());
            assert!(!gate.claim_for_desktop_task());
            assert_eq!(gate.press(true), Press::Consumed);
        }
        let gate = DraftConfirmation::default();
        assert!(!gate.publish_ready());
        assert!(gate.claim_for_desktop_task());
        assert_eq!(gate.press(true), Press::Consumed);
    }

    #[test]
    fn disconnect_cannot_claim_an_early_press_or_an_inflight_submit() {
        let pending = DraftConfirmation::default();
        assert_eq!(pending.press(true), Press::Consumed);
        assert!(!pending.claim_for_desktop_task());
        assert!(pending.publish_ready());
        assert!(!pending.claim_for_desktop_task());

        for _ in 0..100 {
            let draft = DraftConfirmation::default();
            assert!(!draft.publish_ready());
            std::thread::scope(|scope| {
                let confirm = scope.spawn(|| draft.press(true) == Press::Submit);
                let preserve = draft.claim_for_desktop_task();
                assert_ne!(confirm.join().unwrap(), preserve);
            });
            assert!(!draft.claim_for_desktop_task());
            assert_eq!(draft.press(true), Press::Consumed);
        }
    }

    #[test]
    fn racing_confirmation_and_finalization_never_lose_or_repeat_a_submission() {
        for _ in 0..200 {
            let gate = DraftConfirmation::default();
            std::thread::scope(|scope| {
                let press = scope.spawn(|| gate.press(true) == Press::Submit);
                let ready = gate.publish_ready();
                assert_ne!(press.join().unwrap(), ready);
            });
        }
    }
}
