//! The tray and native services outlive an idle main WebView. Window events
//! commit lifecycle transitions on the event loop; only the WebView2 build
//! runs on a worker. Never hold STATE across calls into Tauri.
use super::{activity, TRAY_ID};
use hachimi_core::lifecycle::Shell;
use std::{
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use tauri::{AppHandle, Manager, WebviewWindowBuilder};

const GRACE: Duration = Duration::from_secs(90);
const RETRY: Duration = Duration::from_secs(15);
// Request fresh device evidence before the grace deadline. The native session
// worker checks it every two seconds. No authority is granted by this hint.
const HANDOFF_LEAD: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Phase {
    Live,
    Releasing,
    Parked,
    Building,
}

#[derive(Debug, PartialEq, Eq)]
enum Wake {
    Wait,
    Focus,
    Build,
}

struct Residency {
    phase: Phase,
    foreground: bool,
    generation: u64,
}

impl Residency {
    const fn new() -> Self {
        Self {
            phase: Phase::Live,
            foreground: true,
            generation: 0,
        }
    }

    fn hide(&mut self) -> Option<u64> {
        if self.phase != Phase::Live {
            return None;
        }
        self.foreground = false;
        self.generation = self.generation.wrapping_add(1);
        Some(self.generation)
    }

    fn hidden_at(&self, generation: u64) -> bool {
        self.phase == Phase::Live && !self.foreground && self.generation == generation
    }

    fn begin_release(&mut self, generation: u64, shell: Shell) -> bool {
        if !self.hidden_at(generation) || !shell.releasable() {
            return false;
        }
        self.phase = Phase::Releasing;
        true
    }

    fn destroyed(&mut self) -> Option<bool> {
        if self.phase != Phase::Releasing {
            return None;
        }
        self.phase = Phase::Parked;
        Some(self.foreground)
    }

    // An unexpected native main-window destruction must not tear down
    // device ownership. Stay parked until a real wake rather than repeatedly
    // recreating a renderer that might be failing to initialize.
    fn lost(&mut self, recoverable: bool) -> Option<bool> {
        if self.phase == Phase::Live && recoverable {
            self.generation = self.generation.wrapping_add(1);
            self.phase = Phase::Parked;
            self.foreground = false;
            return Some(false);
        }
        self.destroyed()
    }

    fn wake(&mut self, foreground: bool) -> Wake {
        self.foreground |= foreground;
        match self.phase {
            Phase::Live if foreground => Wake::Focus,
            Phase::Parked => {
                self.phase = Phase::Building;
                self.generation = self.generation.wrapping_add(1);
                Wake::Build
            }
            // During destroy() the old window still owns the label. Remember
            // foreground requests until Destroyed, even if it takes seconds.
            _ => Wake::Wait,
        }
    }

    fn built(&mut self, success: bool) -> bool {
        self.phase = if success { Phase::Live } else { Phase::Parked };
        let foreground = self.foreground;
        if !success {
            self.foreground = false;
        }
        foreground
    }

    fn suppress_exit(&self, code: Option<i32>) -> bool {
        code.is_none() && self.phase != Phase::Live
    }
}

static STATE: Mutex<Residency> = Mutex::new(Residency::new());
fn state() -> MutexGuard<'static, Residency> {
    STATE.lock().unwrap_or_else(|error| error.into_inner())
}

fn needs_view(app: &AppHandle) -> bool {
    crate::desktop_navigation::pending_input()
        || !crate::agent_session_feed::can_release_renderer()
        || !crate::voice_engine::can_release_renderer(app)
}

pub(crate) fn suppress_last_window_exit(code: Option<i32>) -> bool {
    state().suppress_exit(code)
}

fn watch_for_device(app: AppHandle, delay: Duration) {
    let generation = state().generation;
    let current = move || {
        let s = state();
        s.phase == Phase::Parked && s.generation == generation
    };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(delay).await;
        while current() {
            if needs_view(&app) {
                let owner = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if current() {
                        restore(&owner, false);
                    }
                });
                return;
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
}

pub(crate) fn start_background(app: &AppHandle) {
    crate::agent_session_feed::renderer_gone();
    {
        let mut s = state();
        s.phase = Phase::Parked;
        s.foreground = false;
    }
    app.state::<crate::startup_supervision::Supervisor>().park();
    if app.tray_by_id(TRAY_ID).is_none() {
        restore(app, true);
    } else {
        watch_for_device(app.clone(), Duration::ZERO);
    }
}

pub(super) fn hidden(app: &AppHandle) {
    let generation = state().hide();
    if let Some(generation) = generation {
        schedule_release(app.clone(), generation, GRACE);
    }
}

fn schedule_release(app: AppHandle, generation: u64, delay: Duration) {
    tauri::async_runtime::spawn(async move {
        let deadline = tokio::time::Instant::now() + delay;
        if delay == GRACE {
            tokio::time::sleep_until(deadline - HANDOFF_LEAD).await;
            if !state().hidden_at(generation) {
                return;
            }
            let _ = crate::agent_session_feed::can_release_renderer();
        }
        tokio::time::sleep_until(deadline).await;
        let mut reported = false;
        while state().hidden_at(generation) {
            if !needs_view(&app) {
                let owner = app.clone();
                let _ = app.run_on_main_thread(move || try_release(owner, generation));
                return;
            }
            if !reported {
                eprintln!("[desktop-window] waiting for native input, session or voice handoff");
                reported = true;
            }
            tokio::time::sleep(RETRY).await;
        }
    });
}

fn try_release(app: AppHandle, generation: u64) {
    if !state().hidden_at(generation) {
        return;
    }
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let shell = Shell {
        hidden: window.is_visible().is_ok_and(|v| !v),
        tray: app.tray_by_id(TRAY_ID).is_some(),
        device_needs_ui: needs_view(&app),
        activity: activity(&app),
    };
    if !state().begin_release(generation, shell) {
        schedule_release(app, generation, RETRY);
        return;
    }
    if window.destroy().is_err() {
        state().phase = Phase::Live;
        schedule_release(app, generation, RETRY);
    }
}

// Tauri removes the main label before delivering Destroyed. The implicit
// ExitRequested(None) follows it, so stay parked/building until the new
// window has been committed on a subsequent turn of the event loop.
pub(crate) fn destroyed(app: &AppHandle) {
    let recoverable = cfg!(any(windows, target_os = "macos")) && app.tray_by_id(TRAY_ID).is_some();
    let Some(foreground) = state().lost(recoverable) else {
        return;
    };
    app.state::<crate::startup_supervision::Supervisor>().park();
    crate::agent_session_feed::renderer_gone();
    if foreground {
        restore(app, true);
    } else {
        watch_for_device(app.clone(), Duration::ZERO);
    }
}

pub(super) fn restore(app: &AppHandle, foreground: bool) {
    let action = state().wake(foreground);
    match action {
        Wake::Wait => return,
        Wake::Focus => return super::focus_main(app),
        Wake::Build => {}
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<crate::startup_supervision::Supervisor>()
            .navigate();
        let built = app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == "main")
            .is_some_and(|config| {
                WebviewWindowBuilder::from_config(&app, config)
                    .and_then(|builder| builder.build())
                    .is_ok()
            });
        let owner = app.clone();
        let _ = app.run_on_main_thread(move || finish_build(owner, built));
    });
}

fn finish_build(app: AppHandle, built: bool) {
    let success = built && app.get_webview_window("main").is_some();
    let foreground = state().built(success);
    if success {
        crate::agent_session_feed::renderer_ready();
        if foreground {
            super::focus_main(&app);
        } else {
            hidden(&app);
        }
        return;
    }

    app.state::<crate::startup_supervision::Supervisor>().park();
    eprintln!("[desktop-window] could not recreate the management window");
    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};
    if app.tray_by_id(TRAY_ID).is_none() {
        let owner = app.clone();
        app.dialog()
            .message("管理界面打开失败，是否重试？")
            .buttons(MessageDialogButtons::OkCancelCustom(
                "重试".into(),
                "退出客户端".into(),
            ))
            .show(move |retry| {
                let handle = owner.clone();
                let _ = owner.run_on_main_thread(move || {
                    if state().phase != Phase::Parked {
                        return;
                    }
                    if retry {
                        restore(&handle, true);
                    } else {
                        handle.exit(1);
                    }
                });
            });
    } else {
        if foreground {
            app.dialog()
                .message("管理界面打开失败，请通过托盘重试。")
                .show(|_| {});
        }
        // A failed background wake must not leave connected hardware without
        // a renderer forever, or present a dialog on every automatic retry.
        watch_for_device(app, RETRY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle_shell() -> Shell {
        Shell {
            hidden: true,
            tray: true,
            ..Shell::default()
        }
    }

    #[test]
    fn unexpected_loss_needs_a_tray_and_does_not_cancel_explicit_quit() {
        let mut s = Residency::new();
        assert_eq!(s.lost(false), None);
        assert!(!s.suppress_exit(None));
        let old = s.hide().unwrap();
        assert_eq!(s.lost(true), Some(false));
        assert!(!s.hidden_at(old));
        assert!(s.suppress_exit(None));
        assert!(!s.suppress_exit(Some(0)));
        assert_eq!(s.lost(true), None);
        assert_eq!(s.wake(true), Wake::Build);
        assert_eq!(s.wake(true), Wake::Wait);
        assert!(s.built(true));
    }

    #[test]
    fn blocked_release_can_retry_until_reopened() {
        let mut s = Residency::new();
        let first = s.hide().unwrap();
        let mut shell = idle_shell();
        shell.device_needs_ui = true;
        assert!(!s.begin_release(first, shell));
        shell.device_needs_ui = false;
        shell.activity.recording = true;
        assert!(!s.begin_release(first, shell));
        assert!(s.hidden_at(first));
        assert_eq!(s.wake(true), Wake::Focus);
        let second = s.hide().unwrap();
        assert!(!s.begin_release(first, idle_shell()));
        assert!(s.begin_release(second, idle_shell()));
    }

    #[test]
    fn foreground_request_waits_for_destroyed_and_coalesces_with_rebuild() {
        let mut s = Residency::new();
        assert_eq!(s.destroyed(), None);
        let generation = s.hide().unwrap();
        assert!(s.begin_release(generation, idle_shell()));
        assert_eq!(s.wake(true), Wake::Wait);
        assert!(s.suppress_exit(None));
        assert!(!s.suppress_exit(Some(0)));
        assert_eq!(s.destroyed(), Some(true));
        assert_eq!(s.wake(true), Wake::Build);
        assert_eq!(s.wake(true), Wake::Wait);
        assert!(s.suppress_exit(None));
        assert!(s.built(true));
        assert!(!s.suppress_exit(None));
        assert_eq!(s.wake(true), Wake::Focus);
    }

    #[test]
    fn background_build_can_retry_and_be_promoted_by_user() {
        let mut s = Residency::new();
        let generation = s.hide().unwrap();
        assert!(s.begin_release(generation, idle_shell()));
        assert_eq!(s.destroyed(), Some(false));
        assert_eq!(s.wake(false), Wake::Build);
        assert!(!s.built(false));
        assert!(s.suppress_exit(None));
        assert_eq!(s.wake(false), Wake::Build);
        assert_eq!(s.wake(true), Wake::Wait);
        assert!(s.built(true));
        assert_eq!(s.phase, Phase::Live);
    }
}
