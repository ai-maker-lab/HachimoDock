//! One physical confirmation and one ready draft belong to one recording.
//! Either can arrive first. A desktop task can claim an unconfirmed, ready
//! draft, but cannot steal a confirmation already held for finalization.
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const USB_WINDOW: Duration = super::device_voice_feedback::CONFIRM_WINDOW;
const FEEDBACK_GRACE: Duration = Duration::from_secs(2);
const WIFI_WINDOW: Duration = Duration::from_secs(20);

const WAITING: u8 = 0;
const PRESSED: u8 = 1;
const READY: u8 = 2;
const CLAIMED: u8 = 3;
const RETIRED: u8 = 4;

#[derive(Default)]
pub(super) struct DraftConfirmation {
    state: AtomicU8,
    ready_at: OnceLock<Instant>,
    wireless_until: OnceLock<Instant>,
}

#[derive(PartialEq, Eq, Debug)]
pub(super) enum Press {
    Rejected,
    Consumed,
    Submit,
}

impl DraftConfirmation {
    pub fn ready(&self) -> bool {
        matches!(self.state.load(Ordering::Acquire), READY | CLAIMED)
    }

    // Return true only to the caller that owns this submission.
    pub fn publish_ready(&self) -> bool {
        let ready = *self.ready_at.get_or_init(Instant::now);
        if self.wireless_expired(ready) {
            self.retire_unconfirmed();
            return false;
        }
        self.state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| match state {
                WAITING => Some(READY),
                PRESSED => Some(CLAIMED),
                _ => None,
            })
            == Ok(PRESSED)
    }

    // Start the Wi-Fi deadline at audio close, even if ASR is still finishing.
    pub fn close_wireless_capture(&self) -> Instant {
        *self
            .wireless_until
            .get_or_init(|| Instant::now() + WIFI_WINDOW)
    }

    // A USB v2 confirmation is valid relative to the actual feedback write.
    // Failed writes must not retain the editor indefinitely. Legacy USB has
    // no write receipt. Never expire a recording that is still being written.
    pub fn deadline(&self, feedback: Option<&OnceLock<Instant>>) -> Option<Instant> {
        let ready = *self.ready_at.get()?;
        if let Some(until) = self.wireless_until.get() {
            return Some(*until);
        }
        let origin = match feedback {
            Some(sent) => sent.get().copied().unwrap_or(ready + FEEDBACK_GRACE),
            None => ready,
        };
        Some(origin + USB_WINDOW)
    }

    pub fn press(&self, allow_early: bool) -> Press {
        let previous = self
            .state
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

    // Drop any queued early press if the editor could only post the text.
    pub fn retire_unconfirmed(&self) {
        let _ = self.state.fetch_update(Ordering::AcqRel, Ordering::Acquire, |state|
            matches!(state, WAITING | PRESSED).then_some(RETIRED));
    }

    pub fn claim_for_desktop_task(&self) -> bool {
        self.state
            .compare_exchange(READY, RETIRED, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    // Both capture admission and the ready handoff hold the active-slot lock.
    // Only a released, not-yet-written round can own a single waiting capture.
    pub fn wireless_expired(&self, now: Instant) -> bool {
        self.wireless_until.get().is_some_and(|until| now >= *until)
    }

    pub fn can_buffer_next(&self, released: bool, same_destination: bool) -> bool {
        released && same_destination && self.state.load(Ordering::Acquire) == WAITING
    }

    // Called with the active capture lock held. A new recording cannot
    // overtake an early physical confirmation or an in-flight submission.
    pub fn retire_for_new_capture(&self) -> bool {
        self.state
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |state| match state {
                READY | RETIRED => Some(RETIRED),
                _ => None,
            })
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

#[cfg(test)]
mod deadline_tests {
    use super::*;
    #[test]
    fn usb_uses_write_receipt_and_has_a_bounded_missing_feedback_fallback() {
        let draft = DraftConfirmation::default();
        let sent = OnceLock::new();
        assert!(draft.deadline(Some(&sent)).is_none());
        assert!(!draft.publish_ready());
        let ready = *draft.ready_at.get().unwrap();
        assert_eq!(draft.deadline(None), Some(ready + USB_WINDOW));
        assert_eq!(
            draft.deadline(Some(&sent)),
            Some(ready + FEEDBACK_GRACE + USB_WINDOW)
        );
        let written = ready + Duration::from_millis(320);
        sent.set(written).unwrap();
        assert_eq!(draft.deadline(Some(&sent)), Some(written + USB_WINDOW));
    }
    #[test]
    fn wifi_uses_original_close_and_does_not_expire_asr() {
        let draft = DraftConfirmation::default();
        let until = draft.close_wireless_capture();
        assert_eq!(draft.deadline(None), None);
        assert!(!draft.claim_for_desktop_task());
        assert!(!draft.publish_ready());
        assert_eq!(draft.deadline(None), Some(until));
        assert!(draft.claim_for_desktop_task());
        assert_eq!(draft.press(true), Press::Consumed);
        assert!(!draft.ready());
    }
    #[test]
    fn supersession_cannot_steal_submission_or_resurrect_old_draft() {
        let early = DraftConfirmation::default();
        assert_eq!(early.press(true), Press::Consumed);
        assert!(!early.retire_for_new_capture());
        assert!(!early.can_buffer_next(true, true));
        assert!(early.publish_ready());
        assert!(!early.retire_for_new_capture());
        assert!(!early.can_buffer_next(true, true));
        for ready in [false, true] {
            let old = DraftConfirmation::default();
            if ready {
                assert!(!old.publish_ready());
            }
            assert_eq!(old.retire_for_new_capture(), ready);
            if !ready {
                assert!(old.can_buffer_next(true, true));
                assert!(!old.can_buffer_next(false, true));
                assert!(!old.can_buffer_next(true, false));
                assert!(!old.publish_ready());
                assert!(old.ready());
                assert!(!old.can_buffer_next(true, true));
                assert!(old.retire_for_new_capture());
            }
            assert!(!old.publish_ready());
            assert_eq!(old.press(true), Press::Consumed);
            assert!(!old.claim_for_desktop_task());
        }
    }
}

#[test]
fn manual_review_never_arms_or_consumes_an_early_press_as_submit() {
    for early in [false, true] {
        let draft = DraftConfirmation::default();
        if early { assert_eq!(draft.press(true), Press::Consumed); }
        draft.retire_unconfirmed();
        assert!(!draft.publish_ready());
        assert!(!draft.ready());
        assert_ne!(draft.press(true), Press::Submit);
    }
}


#[test]
fn wireless_confirmation_expires_even_when_pressed_before_an_overdue_final() {
    let draft = DraftConfirmation::default();
    assert_eq!(draft.press(true), Press::Consumed);
    draft.wireless_until.set(Instant::now()).unwrap();
    assert!(!draft.publish_ready());
    assert!(!draft.ready());
    assert_ne!(draft.press(true), Press::Submit);
}
