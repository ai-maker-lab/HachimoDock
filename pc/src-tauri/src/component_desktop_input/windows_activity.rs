//! An anonymous press counter on the application's existing Tao event loop.
//! Only a live foreground activity session requests background delivery.
//! The counter never consumes the event and never inspects a key identifier.
#![cfg_attr(not(windows), allow(dead_code))]
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Mutex, OnceLock,
};
use tauri::{App, AppHandle, DeviceEventFilter, EventLoopMessage};
use tauri_runtime_wry::{
    tao::{
        event::{DeviceEvent, ElementState, Event, RawKeyEvent},
        event_loop::{ControlFlow, EventLoopProxy, EventLoopWindowTarget},
    },
    Context, EventLoopIterationContext, Message, Plugin, PluginBuilder, WebContextStore,
};

static APP: OnceLock<AppHandle> = OnceLock::new();
static SOURCE: Counter = Counter::new();

#[cfg(windows)]
struct ProtectedView {
    sink: super::keyboard_view::SourceSink,
    pressed: std::collections::HashMap<tauri_runtime_wry::tao::event::DeviceId, [bool; 256]>,
    _subscription: Subscription,
}

#[cfg(windows)]
static VIEW: Mutex<Option<ProtectedView>> = Mutex::new(None);

#[cfg(windows)]
pub(super) fn start_protected_view(
    sink: super::keyboard_view::SourceSink,
) -> Result<(), &'static str> {
    let mut view = VIEW.lock().map_err(|_| "无法启动 Windows 跨应用跟键")?;
    if view.is_some() {
        return Err("跨应用跟键已启动");
    }
    *view = Some(ProtectedView {
        sink,
        pressed: Default::default(),
        _subscription: subscribe().ok_or("系统键盘事件暂不可用")?,
    });
    Ok(())
}

#[cfg(windows)]
pub(super) fn stop_protected_view() {
    if let Ok(mut view) = VIEW.lock() {
        *view = None;
    }
}

#[cfg(windows)]
pub(super) fn clear_protected_held_keys() {
    if let Ok(mut view) = VIEW.try_lock() {
        if let Some(view) = view.as_mut() {
            view.pressed.clear();
        }
    }
}

#[cfg(windows)]
pub(super) fn ordinary_desktop() -> bool {
    use windows_sys::Win32::System::{
        StationsAndDesktops::{
            CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop,
            DESKTOP_READOBJECTS, HDESK, UOI_NAME,
        },
        Threading::GetCurrentThreadId,
    };
    unsafe fn name(desk: HDESK) -> Option<[u16; 64]> {
        let mut buf = [0; 64];
        let mut used = 0;
        (GetUserObjectInformationW(
            desk,
            UOI_NAME,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut used,
        ) != 0)
            .then_some(buf)
    }
    unsafe {
        // Raw keyboard delivery remains on the interactive input desktop.
        // Fail closed if Windows switches to a protected or ambiguous desktop.
        let input = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if input.is_null() {
            return false;
        }
        let current = GetThreadDesktop(GetCurrentThreadId());
        let match_session_desktop = name(input).is_some_and(|active| {
            name(current) == Some(active)
                && active.starts_with(&[68, 101, 102, 97, 117, 108, 116, 0]) // Default
        });
        CloseDesktop(input);
        match_session_desktop
    }
}

#[cfg(windows)]
fn observe_protected(device_id: tauri_runtime_wry::tao::event::DeviceId, event: &DeviceEvent) {
    let Ok(mut current) = VIEW.try_lock() else {
        return;
    };
    let Some(view) = current.as_mut() else { return };
    match event {
        DeviceEvent::Removed => {
            view.pressed.remove(&device_id);
        }
        DeviceEvent::Key(RawKeyEvent {
            physical_key,
            state,
        }) => {
            if !ordinary_desktop() {
                view.pressed.clear();
                return;
            }
            let Some(usage) = super::keyboard_view::windows_usage(*physical_key) else {
                return;
            };
            if view.pressed.len() == 16 && !view.pressed.contains_key(&device_id) {
                return;
            }
            let pressed = *state == ElementState::Pressed;
            let states = view.pressed.entry(device_id).or_insert([false; 256]);
            let prior = std::mem::replace(&mut states[usize::from(usage)], pressed);
            if pressed && !prior {
                view.sink.offer(usage);
            }
        }
        _ => {}
    }
}

struct Counter {
    subscribers: Mutex<usize>,
    enabled: AtomicBool,
    total: AtomicU32,
}
impl Counter {
    const fn new() -> Self {
        Self {
            subscribers: Mutex::new(0),
            enabled: AtomicBool::new(false),
            total: AtomicU32::new(0),
        }
    }

    // Only workers change subscriptions. Serialize filter transitions so a
    // retiring worker cannot turn off the next session's background delivery.
    fn change(&self, acquire: bool, set_filter: impl FnOnce(DeviceEventFilter)) {
        let mut n = self.subscribers.lock().unwrap_or_else(|e| e.into_inner());
        if acquire {
            *n += 1;
            if *n == 1 {
                self.enabled.store(true, Ordering::Release);
                set_filter(DeviceEventFilter::Never);
            }
        } else {
            *n -= 1;
            if *n == 0 {
                self.enabled.store(false, Ordering::Release);
                set_filter(DeviceEventFilter::Unfocused);
            }
        }
    }

    #[inline]
    fn observe(&self, event: &DeviceEvent) {
        // A device press is counted exactly once. In particular, never
        // combine it with a window event, IME composition or a mouse event.
        if self.enabled.load(Ordering::Acquire)
            && matches!(
                event,
                DeviceEvent::Key(RawKeyEvent {
                    state: ElementState::Pressed,
                    ..
                })
            )
        {
            self.total.fetch_add(1, Ordering::Relaxed);
        }
    }
}

struct Activity;
impl PluginBuilder<EventLoopMessage> for Activity {
    type Plugin = Self;
    fn build(self, _: Context<EventLoopMessage>) -> Self {
        self
    }
}

impl Plugin<EventLoopMessage> for Activity {
    fn on_event(
        &mut self,
        event: &Event<'_, Message<EventLoopMessage>>,
        _: &EventLoopWindowTarget<Message<EventLoopMessage>>,
        _: &EventLoopProxy<Message<EventLoopMessage>>,
        _: &mut ControlFlow,
        _: EventLoopIterationContext<'_, EventLoopMessage>,
        _: &WebContextStore,
    ) -> bool {
        if let Event::DeviceEvent { event, .. } = event {
            SOURCE.observe(event);
        }
        #[cfg(windows)]
        if let Event::DeviceEvent {
            device_id, event, ..
        } = event
        {
            observe_protected(*device_id, event);
        }
        false
    }
}

pub(crate) fn install(app: &mut App) -> std::io::Result<()> {
    APP.set(app.handle().clone())
        .map_err(|_| std::io::Error::other("windows-activity-counter already initialized"))?;
    app.wry_plugin(Activity);
    Ok(())
}

pub(crate) fn available() -> bool {
    APP.get().is_some()
}

pub(crate) struct Subscription(&'static AppHandle);

pub(crate) fn subscribe() -> Option<Subscription> {
    let app = APP.get()?;
    SOURCE.change(true, |filter| app.set_device_event_filter(filter));
    Some(Subscription(app))
}

impl Drop for Subscription {
    fn drop(&mut self) {
        SOURCE.change(false, |filter| self.0.set_device_event_filter(filter));
    }
}

pub(super) fn total() -> u32 {
    SOURCE.total.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_runtime_wry::tao::keyboard::KeyCode;

    #[test]
    fn only_press_events_while_subscribed_reach_the_shared_count() {
        let source = Counter::new();
        let press = DeviceEvent::Key(RawKeyEvent {
            physical_key: KeyCode::Space,
            state: ElementState::Pressed,
        });
        let release = DeviceEvent::Key(RawKeyEvent {
            physical_key: KeyCode::Space,
            state: ElementState::Released,
        });
        let current = || source.total.load(Ordering::Relaxed);
        source.observe(&press);
        assert_eq!(current(), 0);
        source.change(true, |filter| {
            assert!(matches!(filter, DeviceEventFilter::Never))
        });
        source.observe(&release);
        source.observe(&DeviceEvent::Added);
        assert_eq!(current(), 0);
        source.observe(&press);
        let prior = current();
        source.change(true, |_| panic!("second reader re-registered the filter"));
        source.observe(&press);
        source.observe(&release);
        source.change(false, |_| panic!("one reader still active"));
        source.observe(&press);
        assert_eq!(current(), 3);
        assert_eq!(
            super::super::pulse(prior, current(), std::time::Duration::ZERO),
            Some(2)
        );
        source.change(false, |filter| {
            assert!(matches!(filter, DeviceEventFilter::Unfocused))
        });
        source.observe(&press);
        assert_eq!(current(), 3);
        source.change(true, |_| {});
        source.total.store(u32::MAX, Ordering::Relaxed);
        source.observe(&press);
        assert_eq!(current(), 0);
        source.change(false, |_| {});
    }
}
