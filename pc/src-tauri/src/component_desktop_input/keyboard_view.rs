//! Input Monitoring is scoped to the paired display, with no guest or UI sink.
use super::envelope;
use crate::lan_agent::widget_data::{Route, Target};
use crate::usb_serial::UsbSerialManager;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(target_os = "macos", test))]
mod macos_codes;
#[cfg(any(windows, test))]
mod windows_codes;

#[cfg(windows)]
pub(super) fn windows_usage(code: tauri_runtime_wry::tao::keyboard::KeyCode) -> Option<u8> {
    windows_codes::usage(code)
}

const RENEW: Duration = Duration::from_millis(1300);
const RETRY: Duration = Duration::from_millis(800);
const MAX_AGE: Duration = Duration::from_millis(125);
const CLEAR: u8 = 1;
const LEASE: u8 = 0;
const CONNECT: &str = "请先通过 USB 或已配对的 Wi-Fi 连接要授权的设备";
const AVAILABLE: bool = cfg!(any(windows, target_os = "macos"));
const SETTINGS_FILE: &str = "keyboard-detection-v1.json";
const STORAGE_ERROR: &str = "无法读取键盘检测设置，请重新授权";
const SAVE_ERROR: &str = "键盘检测设置保存失败";

#[derive(Clone, Default, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
struct Preference {
    approved_device: Option<String>,
}

fn board_digest(route: &Route) -> String {
    let (Route::Usb { board, .. } | Route::Wifi { board, .. }) = route;
    format!("{:x}", Sha256::digest(board.as_bytes()))
}

impl Preference {
    fn load(path: &Path) -> Result<Self, &'static str> {
        match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= 1024 => {}
            _ => return Err(STORAGE_ERROR),
        }
        let mut raw = Vec::new();
        File::open(path)
            .map_err(|_| STORAGE_ERROR)?
            .take(1025)
            .read_to_end(&mut raw)
            .map_err(|_| STORAGE_ERROR)?;
        if raw.len() > 1024 {
            return Err(STORAGE_ERROR);
        }
        let pref: Self = serde_json::from_slice(&raw).map_err(|_| STORAGE_ERROR)?;
        if pref.approved_device.as_ref().is_some_and(|value| {
            value.len() != 64
                || !value
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        }) {
            return Err(STORAGE_ERROR);
        }
        Ok(pref)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Off,
    WaitingForDevice,
    DifferentDevice,
    UnsupportedDevice,
    PermissionRequired,
    WaitingForComponent,
    Paused,
    Playing,
}

impl Phase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::WaitingForDevice => "device",
            Self::DifferentDevice => "different-device",
            Self::UnsupportedDevice => "unsupported-device",
            Self::PermissionRequired => "permission",
            Self::WaitingForComponent => "component",
            Self::Paused => "paused",
            Self::Playing => "playing",
        }
    }
}

#[derive(Default)]
struct Control {
    preference: Preference,
    generation: u64,
    phase: Phase,
    error: Option<&'static str>,
    disable_needs_save: bool,
    closing: bool,
}

struct Service {
    file: PathBuf,
    control: Mutex<Control>,
}

static SERVICE: OnceLock<(Arc<Service>, thread::Thread)> = OnceLock::new();

impl Control {
    fn live(&self, generation: u64) -> bool {
        !self.closing && self.generation == generation && self.preference.approved_device.is_some()
    }

    fn set_preference(&mut self, preference: Preference) {
        self.preference = preference;
        self.generation = self.generation.wrapping_add(1);
        self.phase = if self.preference.approved_device.is_some() {
            Phase::WaitingForDevice
        } else {
            Phase::Off
        };
        self.error = None;
        self.disable_needs_save = false;
    }
}

impl Service {
    fn live(&self, generation: u64) -> bool {
        self.control.lock().is_ok_and(|ctl| ctl.live(generation))
    }
    fn set_phase(&self, generation: u64, phase: Phase, error: Option<&'static str>) {
        if let Ok(mut ctl) = self.control.lock() {
            if ctl.live(generation) {
                ctl.phase = phase;
                ctl.error = error;
            }
        }
    }
}

pub(crate) fn configure(dir: PathBuf, usb: UsbSerialManager) -> Result<(), &'static str> {
    if !AVAILABLE || SERVICE.get().is_some() {
        return Ok(());
    }
    let file = dir.join(SETTINGS_FILE);
    let mut control = Control::default();
    match Preference::load(&file) {
        Ok(pref) => control.set_preference(pref),
        Err(error) => control.error = Some(error),
    }
    let service = Arc::new(Service {
        file,
        control: Mutex::new(control),
    });
    let worker = Arc::clone(&service);
    let thread = thread::Builder::new()
        .name("component-keyboard-view".into())
        .spawn(move || serve(&usb, &worker))
        .map_err(|_| "无法初始化键盘检测")?;
    SERVICE
        .set((service, thread.thread().clone()))
        .map_err(|_| "键盘检测已初始化")?;
    Ok(())
}

pub(super) fn foreground_keys_paused() -> bool {
    SERVICE.get().is_some_and(|(service, _)| {
        service.control.try_lock().map_or(true, |ctl| {
            matches!(ctl.phase, Phase::Playing | Phase::Paused)
        })
    })
}

pub(crate) fn status() -> Value {
    let Some((service, _)) = SERVICE.get() else {
        return json!({"available":false, "enabled":false, "ready":false, "phase":"off"});
    };
    let ctl = service.control.lock().unwrap_or_else(|e| e.into_inner());
    json!({"available":true, "enabled":ctl.preference.approved_device.is_some(), "ready":ctl.phase==Phase::Playing,
        "phase":ctl.phase.as_str(), "error":ctl.error, "disableNeedsSave":ctl.disable_needs_save})
}

pub(crate) fn disable() -> Result<(), String> {
    let (service, worker) = SERVICE.get().ok_or("键盘检测暂不可用")?;
    let mut ctl = service.control.lock().map_err(|_| "键盘检测暂不可用")?;
    // Revoke the running route even if the disk cannot save the change.
    ctl.set_preference(Preference::default());
    let saved = crate::device_bindings::write_json(&service.file, &ctl.preference);
    if saved.is_err() {
        ctl.error = Some("本次键盘检测已关闭，但未保存关闭设置");
        ctl.disable_needs_save = true;
    }
    worker.unpark();
    saved.map_err(|_| "本次键盘检测已关闭，但未保存关闭设置".into())
}

pub(crate) fn shutdown() {
    if let Some((service, worker)) = SERVICE.get() {
        if let Ok(mut ctl) = service.control.lock() {
            ctl.closing = true;
            ctl.phase = Phase::Off;
        }
        worker.unpark();
    }
}

fn selected_device(usb: &UsbSerialManager) -> Result<String, String> {
    let target = Target::current(usb).ok_or(CONNECT)?;
    if !target.desktop_input_supported || !target.protected_view_supported(usb) {
        return Err("当前设备固件暂不支持键盘检测".into());
    }
    Ok(board_digest(&target.route))
}

pub(crate) struct Authorization {
    device: String,
    generation: u64,
}

pub(crate) fn authorization_target(usb: &UsbSerialManager) -> Result<Authorization, String> {
    let (service, _) = SERVICE.get().ok_or("键盘检测暂不可用")?;
    let generation = service
        .control
        .lock()
        .map_err(|_| "键盘检测暂不可用")?
        .generation;
    Ok(Authorization {
        device: selected_device(usb)?,
        generation,
    })
}

pub(crate) fn authorize(
    usb: &UsbSerialManager,
    authorization: Authorization,
) -> Result<(), String> {
    let (service, worker) = SERVICE.get().ok_or("键盘检测暂不可用")?;
    #[cfg(target_os = "macos")]
    macos::request_permission()?;
    #[cfg(windows)]
    if !super::windows_activity::available() {
        return Err("系统键盘事件暂不可用".into());
    }
    if selected_device(usb).as_ref() != Ok(&authorization.device) {
        return Err("设备连接已变化，请核对后重新授权".into());
    }
    let mut ctl = service.control.lock().map_err(|_| "键盘检测暂不可用")?;
    if ctl.closing || ctl.generation != authorization.generation {
        return Err("键盘检测设置已变化，请刷新后重试".into());
    }
    let pref = Preference {
        approved_device: Some(authorization.device),
    };
    crate::device_bindings::write_json(&service.file, &pref).map_err(|_| SAVE_ERROR)?;
    ctl.set_preference(pref);
    worker.unpark();
    Ok(())
}

fn is_usage(preset: u8) -> bool {
    matches!(preset, 0x04..=0xa4 | 0xb0..=0xdd | 0xe0..=0xe7)
}

#[derive(PartialEq, Eq)]
struct ViewBinding {
    widget: String,
    session: u32,
}

impl ViewBinding {
    fn confirm(widget: &str, reply: &Value) -> Option<Self> {
        if reply["ok"] != true || reply["keyboardView"] != true {
            return None;
        }
        let session = u32::try_from(reply["session"].as_u64()?).ok()?;
        (session != 0).then(|| Self {
            widget: widget.into(),
            session,
        })
    }

    fn message(&self, preset: u8) -> Value {
        let mut body = envelope(&self.widget);
        body["kind"] = "visual".into();
        body["preset"] = preset.into();
        body["session"] = self.session.into();
        body
    }

    fn send(&self, usb: &UsbSerialManager, target: &Target, preset: u8) -> bool {
        target
            .desktop_input(usb, &self.message(preset))
            .ok()
            .is_some_and(|reply| Self::confirm(&self.widget, &reply).as_ref() == Some(self))
    }
}

fn bind(
    usb: &UsbSerialManager,
    target: &Target,
    worker: &Service,
    generation: u64,
) -> Option<ViewBinding> {
    let widget = target.desktop_input_widget(usb)?;
    if !crate::component_extension::valid_id(&widget) || !worker.live(generation) {
        return None;
    }
    let mut probe = envelope(&widget);
    probe["kind"] = "probe".into();
    let reply = target.desktop_input(usb, &probe).ok()?;
    let binding = ViewBinding::confirm(&widget, &reply)?;
    (worker.live(generation) && binding.send(usb, target, LEASE)).then_some(binding)
}

struct Cue {
    usage: u8,
    when: Instant,
}

pub(super) struct SourceSink {
    enabled: Arc<AtomicBool>,
    sender: SyncSender<Cue>,
}

impl SourceSink {
    pub(super) fn offer(&self, usage: u8) {
        if self.enabled.load(Ordering::Acquire) && is_usage(usage) {
            // A busy link drops obsolete feedback. No replay or accumulation.
            let _ = self.sender.try_send(Cue {
                usage,
                when: Instant::now(),
            });
        }
    }
}

fn start_source(sink: SourceSink) -> Result<impl Drop, &'static str> {
    #[cfg(target_os = "macos")]
    return macos::start(sink);
    #[cfg(windows)]
    {
        struct WindowsSource;
        impl Drop for WindowsSource {
            fn drop(&mut self) {
                super::windows_activity::stop_protected_view();
            }
        }
        super::windows_activity::start_protected_view(sink)?;
        Ok(WindowsSource)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        struct Stub;
        impl Drop for Stub {
            fn drop(&mut self) {}
        }
        drop(sink);
        Err::<Stub, _>("此系统暂不支持跨应用跟键")
    }
}

fn source_permission_available() -> bool {
    #[cfg(target_os = "macos")]
    return macos::permission_available();
    #[cfg(windows)]
    return super::windows_activity::available();
    #[cfg(not(any(windows, target_os = "macos")))]
    false
}

fn serve(usb: &UsbSerialManager, worker: &Service) {
    let mut validated_route = None;
    loop {
        let (approved_device, generation) = {
            let Ok(ctl) = worker.control.lock() else {
                return;
            };
            if ctl.closing {
                return;
            }
            (ctl.preference.approved_device.clone(), ctl.generation)
        };
        let Some(approved_device) = approved_device else {
            validated_route = None;
            thread::park();
            continue;
        };
        let result = (|| {
            let target = Target::current(usb).ok_or((Phase::WaitingForDevice, None))?;
            if board_digest(&target.route) != approved_device {
                return Err((Phase::DifferentDevice, None));
            }
            if !target.desktop_input_supported {
                return Err((Phase::UnsupportedDevice, None));
            }
            if validated_route.as_ref() != Some(&target.route) {
                if !target.protected_view_supported(usb) {
                    return Err((Phase::UnsupportedDevice, None));
                }
                validated_route = Some(target.route.clone());
            }
            if !source_permission_available() {
                return Err((Phase::PermissionRequired, None));
            }
            worker.set_phase(generation, Phase::WaitingForComponent, None);
            let binding =
                bind(usb, &target, worker, generation).ok_or((Phase::WaitingForComponent, None))?;
            let played = play(usb, &target, worker, generation, &binding);
            let _ = binding.send(usb, &target, CLEAR);
            played.map_err(|error| (Phase::PermissionRequired, Some(error)))
        })();
        match result {
            Ok(()) => worker.set_phase(generation, Phase::WaitingForComponent, None),
            Err((phase, error)) => worker.set_phase(generation, phase, error),
        }
        thread::park_timeout(RETRY);
    }
}

fn play(
    usb: &UsbSerialManager,
    target: &Target,
    worker: &Service,
    generation: u64,
    binding: &ViewBinding,
) -> Result<(), &'static str> {
    if !worker.live(generation) {
        return Ok(());
    }
    let (sender, receiver) = mpsc::sync_channel(8);
    let listening = Arc::new(AtomicBool::new(true));
    let mut protected = platform_input_protected();
    let _source = start_source(SourceSink {
        enabled: Arc::clone(&listening),
        sender,
    })?;
    worker.set_phase(
        generation,
        if protected {
            Phase::Paused
        } else {
            Phase::Playing
        },
        None,
    );
    let mut lease = Instant::now();
    while worker.live(generation) && listening.load(Ordering::Acquire) {
        let next_protected = platform_input_protected();
        if next_protected != protected {
            protected = next_protected;
            worker.set_phase(
                generation,
                if protected {
                    Phase::Paused
                } else {
                    Phase::Playing
                },
                None,
            );
        }
        #[cfg(windows)]
        if protected {
            super::windows_activity::clear_protected_held_keys();
        }
        if lease.elapsed() >= RENEW {
            if !Target::current(usb).is_some_and(|current| current.route == target.route)
                || !worker.live(generation)
                || !binding.send(usb, target, LEASE)
            {
                break;
            }
            lease = Instant::now();
        }
        if let Ok(cue) = receiver.recv_timeout(Duration::from_millis(50)) {
            if worker.live(generation)
                && listening.load(Ordering::Acquire)
                && cue.when.elapsed() <= MAX_AGE
                && !platform_input_protected()
            {
                let _ = binding.send(usb, target, cue.usage);
            }
        }
    }
    listening.store(false, Ordering::Release);
    Ok(())
}

fn platform_input_protected() -> bool {
    #[cfg(target_os = "macos")]
    return macos::secure_input();
    #[cfg(windows)]
    return !super::windows_activity::ordinary_desktop();
    #[cfg(not(any(windows, target_os = "macos")))]
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usb_route(board: &str, connection: u64) -> Route {
        Route::Usb {
            board: board.to_owned(),
            connection,
        }
    }

    #[test]
    fn consent_is_durable_for_only_the_same_board_across_transport_and_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let usb = usb_route("p4-001122334455", 1);
        let wifi = Route::Wifi {
            board: "p4-001122334455".into(),
            boot: "0000000000000001".into(),
        };
        assert_ne!(usb_route("p4-001122334455", 2).eq(&usb), true);
        assert_eq!(Preference::load(&path), Ok(Preference::default()));
        crate::device_bindings::write_json(
            &path,
            &Preference {
                approved_device: Some(board_digest(&usb)),
            },
        )
        .unwrap();
        let restored = Preference::load(&path).unwrap();
        assert_eq!(
            restored.approved_device.as_deref(),
            Some(board_digest(&wifi).as_str())
        );
        assert_eq!(
            restored.approved_device.as_deref(),
            Some(board_digest(&usb_route("p4-001122334455", 2)).as_str())
        );
        assert_ne!(
            restored.approved_device.as_deref(),
            Some(board_digest(&usb_route("p4-001122334456", 1)).as_str())
        );
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("p4-001122334455"));
        crate::device_bindings::write_json(&path, &Preference::default()).unwrap();
        assert_eq!(Preference::load(&path), Ok(Preference::default()));
    }

    #[test]
    fn preference_corruption_cannot_authorize_and_disable_retires_old_binding() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        for value in [
            r#"{"approved_device":true}"#,
            r#"{"approved_device":"*"}"#,
            r#"{"enabled":true}"#,
            r#"{}"#,
        ] {
            std::fs::write(&path, value).unwrap();
            let loaded = Preference::load(&path);
            // A missing grant is also safe. All invalid claims fail closed.
            assert!(loaded.as_ref().is_err() || loaded.unwrap().approved_device.is_none());
        }
        let mut ctl = Control::default();
        ctl.set_preference(Preference {
            approved_device: Some(board_digest(&usb_route("p4-001122334455", 1))),
        });
        let previous = ctl.generation;
        assert!(ctl.live(previous));
        ctl.set_preference(Preference::default());
        assert!(!ctl.live(previous));
        assert!(!ctl.live(ctl.generation));
        assert_eq!(ctl.phase, Phase::Off);
    }

    #[test]
    fn only_explicit_visual_receipts_can_bind_and_keys_never_become_text() {
        assert!(ViewBinding::confirm("test", &json!({"ok":true,"session":7,"flags":3})).is_none());
        assert!(
            ViewBinding::confirm("test", &json!({"ok":true,"session":0,"keyboardView":true}))
                .is_none()
        );
        assert!(
            ViewBinding::confirm("test", &json!({"ok":true,"session":7,"keyboardView":1}))
                .is_none()
        );
        let binding =
            ViewBinding::confirm("test", &json!({"ok":true,"session":7,"keyboardView":true}))
                .unwrap();
        for preset in [LEASE, CLEAR, 0x2c, 0x04] {
            let data = binding.message(preset);
            assert_eq!(data["kind"], "visual");
            assert_eq!(data["session"], 7);
            assert_eq!(data["preset"], preset);
            assert!(data.get("text").is_none());
            assert!(data.get("count").is_none());
        }
    }

    #[test]
    fn source_queues_only_bounded_position_cues_while_running() {
        let (sender, receiver) = mpsc::sync_channel(1);
        let enabled = Arc::new(AtomicBool::new(false));
        let sink = SourceSink {
            enabled: enabled.clone(),
            sender,
        };
        sink.offer(0x2c);
        enabled.store(true, Ordering::Release);
        for reserved in [LEASE, CLEAR, 0xff] {
            sink.offer(reserved);
        }
        sink.offer(0x2c);
        sink.offer(0x04);
        assert_eq!(receiver.try_recv().unwrap().usage, 0x2c);
        assert!(receiver.try_recv().is_err());
        enabled.store(false, Ordering::Release);
        sink.offer(0x04);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn both_systems_use_physical_positions_for_same_visual_cues() {
        use tauri_runtime_wry::tao::keyboard::KeyCode;
        for (mac, win, expected) in [
            (0x00, KeyCode::KeyA, 0x04),
            (0x31, KeyCode::Space, 0x2c),
            (0x32, KeyCode::Backquote, 0x35),
            (0x4c, KeyCode::NumpadEnter, 0x58),
            (0x24, KeyCode::Enter, 0x28),
            (0x7d, KeyCode::ArrowDown, 0x51),
            (0x36, KeyCode::SuperRight, 0xe7),
            (0x38, KeyCode::ShiftLeft, 0xe1),
            (0x3c, KeyCode::ShiftRight, 0xe5),
            (0x5d, KeyCode::IntlYen, 0x89),
        ] {
            assert_eq!(macos_codes::usage(mac), Some(expected));
            assert_eq!(windows_codes::usage(win), Some(expected));
        }
    }
}
