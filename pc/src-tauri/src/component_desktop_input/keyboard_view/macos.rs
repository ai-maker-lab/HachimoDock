//! A listen-only tap. It reads physical positions without translating text.
use super::{macos_codes::usage, SourceSink};
use core_foundation::{
    base::TCFType,
    mach_port::{CFMachPort, CFMachPortInvalidate, CFMachPortRef},
    runloop::{kCFRunLoopDefaultMode, CFRunLoop, CFRunLoopRunResult},
};
use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const KEY_DOWN: u32 = 10;
const FLAGS_CHANGED: u32 = 12;
const DISABLED_BY_TIMEOUT: u32 = 0xffff_fffe;
const DISABLED_BY_USER_INPUT: u32 = 0xffff_ffff;
const KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;
const KEYBOARD_EVENT_KEYCODE: u32 = 9;
const HID_SYSTEM_STATE: i32 = 1;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGEventTapCreate(
        location: u32,
        place: u32,
        options: u32,
        mask: u64,
        callback: unsafe extern "C" fn(*mut c_void, u32, *mut c_void, *mut c_void) -> *mut c_void,
        context: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(port: CFMachPortRef, enable: bool);
    fn CGEventTapIsEnabled(port: CFMachPortRef) -> bool;
    fn CGEventGetIntegerValueField(event: *mut c_void, field: u32) -> i64;
    fn CGEventSourceKeyState(state_id: i32, keycode: u16) -> bool;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

pub(super) fn request_permission() -> Result<(), &'static str> {
    if permission_available() || unsafe { CGRequestListenEventAccess() } {
        Ok(())
    } else {
        Err("请在系统设置的「隐私与安全性 → 输入监控」允许 HachimoDock，然后重新开启")
    }
}

pub(super) fn permission_available() -> bool {
    unsafe { CGPreflightListenEventAccess() }
}

pub(super) fn secure_input() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

/// Disabled notifications can have no event object. Never create a nonnull
/// Core Foundation wrapper until the event type and pointer are admissible.
unsafe extern "C" fn on_event(
    _proxy: *mut c_void,
    kind: u32,
    event: *mut c_void,
    context: *mut c_void,
) -> *mut c_void {
    let sink = &*(context.cast::<SourceSink>());
    if matches!(kind, DISABLED_BY_TIMEOUT | DISABLED_BY_USER_INPUT) {
        sink.enabled.store(false, Ordering::Release);
        return event;
    }
    if event.is_null() || !sink.enabled.load(Ordering::Acquire) || secure_input() {
        return event;
    }
    if !matches!(kind, KEY_DOWN | FLAGS_CHANGED) {
        return event;
    }
    let code = CGEventGetIntegerValueField(event, KEYBOARD_EVENT_KEYCODE);
    if let Some(usage) = usage(code) {
        let pressed = match kind {
            KEY_DOWN => {
                // Event delivery alone does not establish a hardware press.
                // Skip repeat and posted events that have no matching HID state.
                CGEventGetIntegerValueField(event, KEYBOARD_EVENT_AUTOREPEAT) == 0
                    && CGEventSourceKeyState(HID_SYSTEM_STATE, code as u16)
            }
            // Query the actual side's state. A left-modifier release can leave
            // the shared flags set when the right modifier remains down.
            FLAGS_CHANGED => {
                usage == 0x39
                    || ((0xe0..=0xe7).contains(&usage)
                        && CGEventSourceKeyState(HID_SYSTEM_STATE, code as u16))
            }
            _ => false,
        };
        if pressed {
            sink.offer(usage);
        }
    }
    event
}

pub(super) struct Source {
    enabled: Arc<AtomicBool>,
    joined: Option<JoinHandle<()>>,
}

impl Drop for Source {
    fn drop(&mut self) {
        self.enabled.store(false, Ordering::Release);
        if let Some(thread) = self.joined.take() {
            let _ = thread.join();
        }
    }
}

pub(super) fn start(sink: SourceSink) -> Result<Source, &'static str> {
    if !permission_available() {
        return Err("跨应用跟键的系统输入监控权限已关闭");
    }
    let enabled = Arc::clone(&sink.enabled);
    let (ready, wait) = mpsc::sync_channel(1);
    let joined = thread::Builder::new()
        .name("protected-display-input".into())
        .spawn(move || {
            let mut sink = Box::new(sink);
            let port = unsafe {
                // Session location, tail append, listen-only. No injection or interception.
                CGEventTapCreate(
                    1,
                    1,
                    1,
                    (1 << KEY_DOWN) | (1 << FLAGS_CHANGED),
                    on_event,
                    (&mut *sink as *mut SourceSink).cast(),
                )
            };
            if port.is_null() {
                return;
            }
            let tap = unsafe { CFMachPort::wrap_under_create_rule(port) };
            let Ok(source) = tap.create_runloop_source(0) else {
                unsafe { CFMachPortInvalidate(port) };
                return;
            };
            let looper = CFRunLoop::get_current();
            let mode = unsafe { kCFRunLoopDefaultMode };
            looper.add_source(&source, mode);
            unsafe { CGEventTapEnable(port, true) };
            if unsafe { CGEventTapIsEnabled(port) } && ready.send(()).is_ok() {
                while sink.enabled.load(Ordering::Acquire) {
                    let result = CFRunLoop::run_in_mode(mode, Duration::from_millis(50), false);
                    if matches!(
                        result,
                        CFRunLoopRunResult::Stopped | CFRunLoopRunResult::Finished
                    ) || !unsafe { CGEventTapIsEnabled(port) || secure_input() }
                    {
                        break;
                    }
                }
            }
            sink.enabled.store(false, Ordering::Release);
            unsafe { CGEventTapEnable(port, false) };
            looper.remove_source(&source, mode);
            unsafe { CFMachPortInvalidate(port) };
        })
        .map_err(|_| "无法启动 Mac 跨应用跟键")?;
    let source = Source {
        enabled,
        joined: Some(joined),
    };
    wait.recv_timeout(Duration::from_secs(2))
        .map_err(|_| "无法启动输入监控，请检查系统权限")?;
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabling_with_no_event_object_stops_delivery() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let enabled = Arc::new(AtomicBool::new(true));
        let mut sink = SourceSink {
            enabled: Arc::clone(&enabled),
            sender,
        };
        let null = std::ptr::null_mut();
        let input = unsafe {
            on_event(
                null,
                DISABLED_BY_TIMEOUT,
                null,
                (&mut sink as *mut SourceSink).cast(),
            )
        };
        assert!(input.is_null());
        assert!(!enabled.load(Ordering::Acquire));
        assert!(receiver.try_recv().is_err());
    }
}
