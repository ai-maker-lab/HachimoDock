//! Bounded explicit-voice wake ordering. No native, network or UI side effects.

use std::time::Duration;

// A normal switch takes only a few UI ticks. Leave most of the existing
// foreground budget to Electron when it needs a LaunchServices reopen.
const REOPEN_GRACE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Window {
    Unavailable,
    Empty,
    Minimized,
    Restoring,
    Focused,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Step {
    Wait,
    Reopen,
    Ready,
}

/// One explicit press may switch from its initial owner to the pinned process.
/// A later switch away, or a third owner, cancels this attempt.
pub(super) struct Wake {
    pid: i32,
    initial: Option<i32>,
    activated: bool,
    reopened: bool,
}

impl Wake {
    pub(super) fn new(pid: i32, initial: Option<i32>) -> Self {
        Self { pid, initial, activated: initial == Some(pid), reopened: false }
    }

    pub(super) fn observe(&mut self, front: Option<i32>) -> Result<(), String> {
        if self.pid <= 0 || (front != Some(self.pid)
            && front.is_some() && (self.activated || front != self.initial)) {
            return Err("WorkBuddy 准备期间前台已变化，已停止本次语音输入".into());
        }
        self.activated |= front == Some(self.pid);
        Ok(())
    }

    pub(super) fn step(&mut self, front: Option<i32>, focused: Option<i32>,
                      window: Window, elapsed: Duration) -> Result<Step, String> {
        self.observe(front)?;
        let active = front == Some(self.pid);
        // Until the window is restored AX can still report the previous app.
        // Never accept that as readiness, or steal focus from a third app.
        if front.is_none() || focused.is_some_and(|pid| Some(pid) != self.initial && pid != self.pid) {
            return Ok(Step::Wait);
        }
        if window == Window::Focused && windows_ready(self.pid, active, focused, 1) {
            return Ok(Step::Ready);
        }
        // A failed AX query is never evidence that the window was closed.
        if !self.reopened && elapsed >= REOPEN_GRACE && window != Window::Unavailable
            && (!active || matches!(window, Window::Empty | Window::Minimized)) {
            self.reopened = true;
            return Ok(Step::Reopen);
        }
        Ok(Step::Wait)
    }
}

pub(super) fn unique_existing_pid(rows: &[(i32, bool, bool)]) -> Result<Option<i32>, String> {
    let live = rows.iter().filter(|(_, _, terminated)| !terminated).collect::<Vec<_>>();
    match live.as_slice() {
        [] => Ok(None),
        [row] if row.0 > 0 && row.1 => Ok(Some(row.0)),
        _ => Err("WorkBuddy 运行实例身份不唯一或不匹配，未选择其它实例".into()),
    }
}

/// Read-only readiness for one independently pinned AppKit application.
/// Missing AX focused-app metadata does not overrule exact active PID plus
/// actual windows. An explicit foreign AX focus is never accepted. This does
/// not authorize editor writes; their own identity and focus checks still run.
pub(super) fn windows_ready(
    expected_pid: i32,
    application_active: bool,
    focused_pid: Option<i32>,
    window_count: usize,
) -> bool {
    expected_pid > 0
        && application_active
        && window_count > 0
        && focused_pid.map_or(true, |pid| pid == expected_pid)
}

pub(super) fn prepare_existing_once(
    pid: Option<i32>,
    activate: impl FnOnce(i32) -> Result<(), String>,
    verify_windows: impl FnOnce(i32) -> Result<bool, String>,
    cache_ready: impl FnOnce(i32, bool),
) -> Result<(), String> {
    let Some(pid) = pid else { return Ok(()); };
    if pid <= 0 { return Err("WorkBuddy 运行实例无效，未唤起".into()); }
    activate(pid)?;
    let primed = verify_windows(pid)?;
    cache_ready(pid, primed);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn background_app_with_stalled_activation_recovers_once_in_same_press() {
        let mut wake = Wake::new(17, Some(9));
        assert_eq!(wake.step(Some(9), Some(9), Window::Focused, Duration::ZERO), Ok(Step::Wait));
        assert_eq!(wake.step(Some(9), Some(9), Window::Focused, REOPEN_GRACE), Ok(Step::Reopen));
        assert_eq!(wake.step(Some(9), Some(9), Window::Focused, REOPEN_GRACE * 2), Ok(Step::Wait));
        // AX still belongs to the previous app.
        assert_eq!(wake.step(Some(17), Some(9), Window::Focused, REOPEN_GRACE * 3), Ok(Step::Wait));
        assert_eq!(wake.step(Some(17), Some(17), Window::Focused, REOPEN_GRACE * 4), Ok(Step::Ready));
    }

    #[test]
    fn empty_window_list_can_recover_but_unreadable_windows_cannot_authorize_reopen() {
        for front in [9, 17] {
            let mut wake = Wake::new(17, Some(front));
            for _ in 0..3 {
                assert_eq!(wake.step(Some(front), None, Window::Unavailable, REOPEN_GRACE), Ok(Step::Wait));
            }
            assert_eq!(wake.step(Some(front), None, Window::Empty, REOPEN_GRACE), Ok(Step::Reopen));
            assert_eq!(wake.step(Some(17), None, Window::Empty, REOPEN_GRACE), Ok(Step::Wait));
            assert_eq!(wake.step(Some(17), None, Window::Restoring, REOPEN_GRACE), Ok(Step::Wait));
            assert_eq!(wake.step(Some(17), None, Window::Focused, REOPEN_GRACE), Ok(Step::Ready));
        }
    }

    #[test]
    fn already_focused_or_restored_minimized_window_needs_no_reopen() {
        let mut wake = Wake::new(17, Some(9));
        assert_eq!(wake.step(Some(17), None, Window::Restoring, REOPEN_GRACE), Ok(Step::Wait));
        assert_eq!(wake.step(Some(17), Some(17), Window::Focused, REOPEN_GRACE), Ok(Step::Ready));
        assert!(!wake.reopened);
    }

    #[test]
    fn failed_unminimize_or_closed_window_can_recover_before_ax_focus_updates() {
        for window in [Window::Minimized, Window::Empty] {
            let mut wake = Wake::new(17, Some(9));
            assert_eq!(wake.step(Some(17), Some(9), window, Duration::ZERO), Ok(Step::Wait));
            assert_eq!(wake.step(Some(17), Some(9), window, REOPEN_GRACE), Ok(Step::Reopen));
            assert_eq!(wake.step(Some(17), Some(9), Window::Focused, REOPEN_GRACE), Ok(Step::Wait));
            assert_eq!(wake.step(Some(17), Some(17), Window::Focused, REOPEN_GRACE), Ok(Step::Ready));
        }
    }

    #[test]
    fn focus_changes_and_missing_or_conflicting_foreground_are_not_reopen_authority() {
        let mut wake = Wake::new(17, Some(9));
        assert_eq!(wake.step(None, None, Window::Empty, REOPEN_GRACE), Ok(Step::Wait));
        assert_eq!(wake.step(Some(9), Some(33), Window::Empty, REOPEN_GRACE), Ok(Step::Wait));
        assert!(wake.step(Some(33), Some(33), Window::Empty, REOPEN_GRACE).is_err());
        assert!(!wake.reopened);
        let mut wake = Wake::new(17, Some(9));
        wake.observe(Some(17)).unwrap();
        assert!(wake.step(Some(9), Some(9), Window::Focused, REOPEN_GRACE).is_err());
        assert!(Wake::new(0, None).observe(None).is_err());
    }

    #[test]
    fn device_revocation_guard_does_not_lock_composer_or_reject_asr_finalization() {
        let client = include_str!("lib.rs");
        let owner = client.split("move || voice_owner.upgrade()").nth(1).unwrap()
            .split("}).map(").next().unwrap().split("}),").next().unwrap();
        assert!(owner.contains("owner.cancelled.load") && owner.contains("voice_engine::authorized"));
        assert!(!owner.contains("final_handled") && !owner.contains(".composer.lock"));
        let native = include_str!("codex_composer_macos.rs");
        assert!(native.contains("check_workbuddy_round(target.agent, current)?;\n                post_workbuddy_key(&target.app, MAC_KEYCODE_V"));
        assert!(native.contains("check_workbuddy_round(agent, current)?;\n                let requested = reopen_running_application("));
    }

    #[test]
    fn workbuddy_begin_is_the_only_activation_owner_and_does_not_type() {
        let client = include_str!("lib.rs");
        let prepare = client.split("fn prepare_device_voice_agent(").nth(1).unwrap()
            .split("fn device_voice_round_is_current(").next().unwrap();
        assert!(prepare.find("if agent_id == \"workbuddy\"").unwrap()
            < prepare.find("CodexComposerBridge::wake_for_device_voice(").unwrap());
        let source = include_str!("codex_composer_macos.rs");
        let wake = source.split("fn prepare_existing_workbuddy_for_voice_begin(").nth(1).unwrap()
            .split("pub(super) fn begin_voice(").next().unwrap();
        assert_eq!(wake.matches("reopen_running_application(").count(), 1);
        assert!(wake.contains("AXMinimized") && wake.contains(".unhide()"));
        assert!(wake.contains("old.window != target.window"));
        for forbidden in ["post_workbuddy_key(", "press_enter(", "post_keyboard_event(",
                          "paste_focused_text(", "replace_composer_text(", "focus_session("] {
            assert!(!wake.contains(forbidden));
        }
    }

    #[test]
    fn exact_single_live_bundle_instance_is_required() {
        assert_eq!(unique_existing_pid(&[]).unwrap(), None);
        assert_eq!(unique_existing_pid(&[(7,true,true)]).unwrap(), None);
        assert_eq!(unique_existing_pid(&[(17,true,false)]).unwrap(), Some(17));
        for rows in [&[(17,false,false)][..], &[(0,true,false)][..],
                     &[(17,true,false),(18,true,false)][..]] {
            assert!(unique_existing_pid(rows).is_err());
        }
    }

    #[test]
    fn activate_precedes_real_window_proof_and_success_cache() {
        let trace=RefCell::new(Vec::new());
        prepare_existing_once(Some(17),
            |pid| { assert_eq!(pid,17); trace.borrow_mut().push("activate-existing-once");Ok(()) },
            |pid| { assert_eq!(pid,17); trace.borrow_mut().push("real-window-ready");Ok(true) },
            |pid,primed| { assert_eq!(pid,17);assert!(primed);trace.borrow_mut().push("cache-ready"); },
        ).unwrap();
        assert_eq!(*trace.borrow(),["activate-existing-once","real-window-ready","cache-ready"]);
    }

    #[test]
    fn zero_windows_or_activation_failure_never_caches_success() {
        let activations=Cell::new(0);
        let r=prepare_existing_once(Some(17),
            |_| {activations.set(activations.get()+1);Ok(())},
            |_| Err("AX zero windows".into()),
            |_,_| panic!("no real windows: no cached readiness"));
        assert!(r.is_err());assert_eq!(activations.get(),1);
        assert!(prepare_existing_once(Some(17), |_|Err("activation unknown".into()),
            |_|panic!("no read after denied activation"), |_,_|panic!("no cache")).is_err());
    }

    #[test]
    fn no_instance_or_invalid_pin_never_activates_or_creates_one() {
        assert!(prepare_existing_once(None, |_|panic!("must not launch"),
            |_|panic!("must not query"), |_,_|panic!("no cache")).is_ok());
        assert!(prepare_existing_once(Some(0), |_|panic!("invalid pid"),
            |_|panic!("must not query"), |_,_|panic!("no cache")).is_err());
    }

    #[test]
    fn native_wake_is_only_reached_from_explicit_voice_begin() {
        let source = include_str!("codex_composer_macos.rs");
        let observer = source.split("fn agent_applications(").nth(1).unwrap()
            .split("fn is_agent_primary_window_title(").next().unwrap();
        assert!(!observer.contains("prepare_existing_workbuddy_for_voice_begin"));
        assert!(!observer.contains("activateWithOptions"));
        let current = source.split("pub(super) fn begin_current_voice(").nth(1).unwrap()
            .split("fn task_window_identity(").next().unwrap();
        assert!(current.find("prepare_existing_workbuddy_for_voice_begin(agent, current)").unwrap()
            < current.find("find_current_visible_target(agent)").unwrap());
        let bound = source.split("pub(super) fn begin_voice(").nth(1).unwrap()
            .split("pub(super) fn begin_current_voice(").next().unwrap();
        assert!(bound.find("prepare_existing_workbuddy_for_voice_begin(agent, &|| true)?").unwrap()
            < bound.find("focus_session(agent,").unwrap());
        let update = source.split("pub(super) fn update_voice(").nth(1).unwrap()
            .split("fn send_button_label_score(").next().unwrap();
        assert!(!update.contains("prepare_existing_workbuddy_for_voice_begin"));
        assert_eq!(source.matches("prepare_existing_workbuddy_for_voice_begin(").count(), 3);
    }

    #[test]
    fn stale_owner_or_focus_change_stops_once_without_cache_or_retry() {
        let attempts=Cell::new(0);
        assert!(prepare_existing_once(Some(17),
            |_| {attempts.set(attempts.get()+1);Ok(())},
            |_| Err("pinned process/focus changed".into()),
            |_,_|panic!("stale process must not cache")).is_err());
        assert_eq!(attempts.get(),1);
    }
    #[test]
    fn unknown_ax_focus_accepts_only_active_pinned_app_with_real_windows() {
        assert!(windows_ready(17, true, None, 1));
        assert!(windows_ready(17, true, Some(17), 2));
    }

    #[test]
    fn inactive_windowless_or_invalid_pins_are_not_ready() {
        for focused in [None, Some(17)] {
            assert!(!windows_ready(17, false, focused, 1));
            assert!(!windows_ready(17, true, focused, 0));
        }
        for pid in [0, -1] {
            assert!(!windows_ready(pid, true, None, 1));
            assert!(!windows_ready(pid, true, Some(pid), 1));
        }
    }

    #[test]
    fn explicit_foreign_or_invalid_ax_focus_is_never_ignored() {
        for focused in [18, 0, -1] {
            assert!(!windows_ready(17, true, Some(focused), 1));
        }
    }

    #[test]
    fn readiness_is_not_latched_after_success_or_failure() {
        assert!(!windows_ready(17, true, Some(18), 1));
        assert!(windows_ready(17, true, None, 1));
        assert!(!windows_ready(17, false, None, 1));
        assert!(windows_ready(17, true, Some(17), 1));
        assert!(!windows_ready(17, true, Some(18), 1));
    }

    #[test]
    fn denied_readiness_never_reaches_prepare_cache_and_does_not_poison_next_call() {
        let cached=Cell::new(0);
        for focused in [Some(18), None] {
            let result=prepare_existing_once(Some(17), |_| Ok(()), |pid| {
                if windows_ready(pid, true, focused, 1) { Ok(true) }
                else { Err("readiness not proved".into()) }
            }, |_,ready| { assert!(ready); cached.set(cached.get()+1); });
            assert_eq!(result.is_ok(), focused.is_none());
        }
        assert_eq!(cached.get(), 1);
    }

}
