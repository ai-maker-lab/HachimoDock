//! Physical push-to-talk policy shared by USB and the authenticated LAN path.
//! A bound board's live push-to-talk mapping is the sole switch. Enabling
//! the transport never begins a capture. Only the physical hold does.
use crate::{
    lan_agent::{self, LanPanelOperation},
    session_lease,
    usb_serial::UsbSerialManager,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex, OnceLock, RwLock,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

pub(super) mod legacy_bus;

const CHANGED: &str = "设备连接或当前 Agent 已变化，已取消语音操作。";
const INVALID: &str = "设备按键配置尚未核实，请在客户端核对语音按键。";
const STORAGE: &str = "无法读取设备语音偏好，请检查本机配置。";
const VISIBLE: &str = "请在管理窗口操作。";
const UNMAPPED: &str = "设备未配置按键语音，请在键盘配置中设置长按语音输入。";

pub(super) fn require_visible(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main"
        && matches!(window.is_visible(), Ok(true))
        && matches!(window.is_minimized(), Ok(false))
        && matches!(window.is_focused(), Ok(true))
    {
        Ok(())
    } else {
        Err(VISIBLE.into())
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    Restore,
    Retry,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Control {
    action: Action,
    board_device_id: String,
    connection_id: String,
    boot_id: String,
    agent_id: String,
    // Accept old renderers’ drafts, but never use one as a device binding.
    #[serde(rename = "voiceButton", default)]
    _voice_button: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Transport {
    Usb(String),
    Wifi(u64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Link {
    board: String,
    boot: String,
    transport: Transport,
}

impl Link {
    fn current(usb: &UsbSerialManager) -> Option<Self> {
        let status = usb.status();
        let link = if status.connected {
            if status.runtime != "esp-p4"
                || status.transport == "ble"
                || !status
                    .connection_id
                    .parse::<u64>()
                    .is_ok_and(|v| v != 0 && v.to_string() == status.connection_id)
            {
                return None;
            }
            Self {
                board: status.board_device_id,
                boot: status.boot_id,
                transport: Transport::Usb(status.connection_id),
            }
        } else {
            let revision = lan_agent::component_events::pairing_revision();
            let (board, boot) = usb.paired_wifi_identity()?;
            Self {
                board,
                boot,
                transport: Transport::Wifi(revision),
            }
        };
        let suffix = link.board.strip_prefix("p4-")?;
        if suffix.len() != 12
            || link.boot.len() != 16
            || !suffix
                .bytes()
                .chain(link.boot.bytes())
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        {
            return None;
        }
        Some(link)
    }
    fn connection(&self) -> &str {
        match &self.transport {
            Transport::Usb(id) => id,
            Transport::Wifi(_) => "",
        }
    }
    fn matches(&self, control: &Control) -> bool {
        self.board == control.board_device_id
            && self.boot == control.boot_id
            && self.connection() == control.connection_id
    }
    fn agent(&self) -> Option<String> {
        match self.transport {
            Transport::Usb(_) => session_lease::bound_agent(&self.board),
            Transport::Wifi(_) => session_lease::paired_agent(&self.board),
        }
    }
    fn panel(&self, app: &AppHandle, op: LanPanelOperation) -> Result<Value, String> {
        // Always on the worker or a blocking IPC task. The panel implementation
        // authenticates the peer again, checks for physical USB and verifies ACK.
        tauri::async_runtime::block_on(lan_agent::run_panel_control(
            app.state(),
            self.board.clone(),
            self.boot.clone(),
            op,
            Default::default(),
        ))
    }
    fn readback(&self, app: &AppHandle) -> Result<Option<String>, String> {
        let raw = match self.transport {
            Transport::Usb(_) => app
                .state::<UsbSerialManager>()
                .query_button_config(&self.board)?,
            Transport::Wifi(_) => self.panel(app, LanPanelOperation::ReadInput)?,
        };
        verify_buttons(&raw, &self.board, &self.boot)
    }
    fn signal(&self, app: &AppHandle, start: bool, button: &str) -> Result<(), String> {
        match &self.transport {
            Transport::Usb(id) => {
                crate::audio_bridge_signal_blocking(
                    self.board.clone(),
                    if start { "start" } else { "stop" }.into(),
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(button.to_owned()),
                    Some(id.clone()),
                    Some(&self.boot),
                    app.state::<UsbSerialManager>().inner().clone(),
                )?;
            }
            Transport::Wifi(_) => {
                self.panel(
                    app,
                    if start {
                        LanPanelOperation::EnableMicrophone
                    } else {
                        LanPanelOperation::DisableMicrophone
                    },
                )?;
            }
        }
        Ok(())
    }
}

// The native firmware can expose multiple physical holds. Its own primary
// event wins when valid. Ignore unrelated shortcuts and never persist their
// values. A disabled or unassigned board must not inherit an old SW1 default.
fn verify_buttons(raw: &Value, board: &str, boot: &str) -> Result<Option<String>, String> {
    const HOLDS: [(&str, &str); 4] = [
        ("button.sw1.hold", "sw1.hold"),
        ("button.sw2.hold", "sw2.hold"),
        ("button.sw3.hold", "sw3.hold"),
        ("button.encoder.hold", "encoder_button.hold"),
    ];
    let config = raw
        .get("config")
        .filter(|v| v.get("bindings").is_some())
        .unwrap_or(raw);
    let rows = config["bindings"].as_array().ok_or(INVALID)?;
    if raw["ok"] != true
        || raw["boardDeviceId"] != board
        || raw.get("bootId").is_some_and(|id| id != boot)
        || raw
            .get("bindingCount")
            .is_some_and(|n| n.as_u64() != Some(rows.len() as u64))
        || !(1..=19).contains(&rows.len())
    {
        return Err(INVALID.into());
    }
    let mut map = BTreeMap::new();
    for row in rows {
        let event = row["event"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(INVALID)?;
        let action = row["action"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or(INVALID)?;
        if map.insert(event, action).is_some()
            || (!row["value"].is_null() && !row["value"].is_string())
            || (action == "voice_ptt" && !HOLDS.iter().any(|(e, _)| *e == event))
        {
            return Err(INVALID.into());
        }
    }
    let holds = || {
        HOLDS
            .iter()
            .filter(|(event, _)| map.get(event) == Some(&"voice_ptt"))
    };
    let first = holds().next();
    if let Some(enabled) = config.get("voiceEnabled") {
        if !enabled.as_bool().ok_or(INVALID)? {
            return Ok(None);
        }
        if first.is_none() {
            return Err(INVALID.into());
        }
    }
    let primary = config
        .get("voiceButton")
        .map(|v| v.as_str().ok_or(INVALID))
        .transpose()?
        .unwrap_or("");
    if primary.is_empty() {
        return Ok(first.map(|(_, id)| (*id).to_owned()));
    }
    holds()
        .find(|(e, id)| *e == primary || *id == primary)
        .map(|(_, id)| Some((*id).to_owned()))
        .ok_or_else(|| INVALID.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    link: Link,
    agent: String,
    button: String,
}
#[derive(Default)]
struct State {
    // Last observation is scoped to exactly one route and Agent.
    observation: Option<(Target, Value)>,
    // A lost acknowledgement may represent a completed write. Never retry
    // automatically for this generation, even across a renderer remount.
    attempted: Option<(Target, Result<(), String>)>,
    credentials: Option<(Target, u64, Result<Value, String>)>,
    legacy: Option<(
        String,
        String,
        String,
        Result<crate::VoiceRuntimeStatusResponse, String>,
    )>,
    armed: Option<Target>,
    // Wake the management shell only for the failed connection generation.
    needs_ui: Option<Link>,
}
impl State {
    fn can_release(&self, link: &Link) -> bool {
        self.needs_ui.as_ref() != Some(link)
    }

    fn prior(&self, target: &Target, action: Action, epoch: u64) -> Option<Result<Value, String>> {
        if let Some((_, reply)) = self.attempted.as_ref().filter(|(old, _)| old == target) {
            if let Err(message) = reply {
                return Some(Err(message.clone()));
            }
            if self.armed.as_ref() == Some(target) {
                return Some(Ok(
                    json!({"ok":true,"running":true,"usbSent":true,"voiceButton":target.button}),
                ));
            }
        }
        self.credentials
            .as_ref()
            .filter(|(old, rev, _)| old == target && *rev == epoch && action != Action::Retry)
            .map(|(_, _, reply)| reply.clone())
    }

    fn remember(&mut self, target: &Target, result: &Result<Value, String>) {
        // Busy transfers and transient read errors before readback must not
        // replace a verified live observation with a blank button. A bad
        // mapping or a real removal explicitly disarms the target first.
        if target.button.is_empty()
            && result.is_err()
            && self
                .armed
                .as_ref()
                .is_some_and(|old| old.link == target.link && old.agent == target.agent)
        {
            return;
        }
        let (unmapped, message) = match result {
            Ok(value) => (
                value["unmapped"] == true,
                value["message"].as_str().unwrap_or(""),
            ),
            Err(e) => (false, e.as_str()),
        };
        let armed = self.armed.as_ref() == Some(target);
        self.observation = Some((
            target.clone(),
            json!({
                "armed":armed, "unmapped":unmapped,"voiceButton":target.button,
                "voiceMessage":if armed {""}else{message}
            }),
        ));
        self.needs_ui = self
            .attempted
            .as_ref()
            .filter(|(old, r)| old == target && r.is_err())
            .map(|_| target.link.clone());
    }

    fn recovery_remaining(
        &self,
        target: &Target,
        epoch: u64,
        remaining: u8,
        result: &Result<Value, String>,
    ) -> u8 {
        if result.is_err() && remaining > 1 && self.prior(target, Action::Restore, epoch).is_none()
        {
            remaining - 1
        } else {
            0
        }
    }

    fn disarm(&mut self, link: &Link) -> bool {
        let active = self.armed.as_ref().is_some_and(|old| &old.link == link);
        if active {
            self.armed = None;
        }
        // Forget a cached success when its physical key no longer exists.
        // Preserve ambiguous writes until the connection generation changes.
        if self
            .attempted
            .as_ref()
            .is_some_and(|(old, result)| &old.link == link && result.is_ok())
        {
            self.attempted = None;
        }
        active
    }

    fn revoke(&mut self, board: &str) {
        if self
            .observation
            .as_ref()
            .is_some_and(|(t, _)| t.link.board == board)
        {
            self.observation = None;
        }
        if self
            .needs_ui
            .as_ref()
            .is_some_and(|link| link.board == board)
        {
            self.needs_ui = None;
        }
        if self.armed.as_ref().is_some_and(|t| t.link.board == board) {
            self.armed = None;
        }
        if self
            .attempted
            .as_ref()
            .is_some_and(|(t, _)| t.link.board == board)
        {
            self.attempted = None;
        }
        if self
            .credentials
            .as_ref()
            .is_some_and(|(t, _, _)| t.link.board == board)
        {
            self.credentials = None;
        }
    }
}
#[derive(Default)]
struct VoiceEngine {
    serial: Mutex<()>,
    settings: AtomicU64,
    state: RwLock<State>,
    cancellation: AtomicU64,
    closing: AtomicBool,
    legacy_paused: AtomicBool,
}
fn engine() -> &'static VoiceEngine {
    static ENGINE: OnceLock<VoiceEngine> = OnceLock::new();
    ENGINE.get_or_init(Default::default)
}

impl VoiceEngine {
    fn check(&self, usb: &UsbSerialManager, target: &Target, revision: u64) -> Result<(), String> {
        if self.closing.load(Ordering::Acquire)
            || self.cancellation.load(Ordering::Acquire) != revision
            || Link::current(usb).as_ref() != Some(&target.link)
            || target.link.agent().as_ref() != Some(&target.agent)
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    fn arm(
        &self,
        app: &AppHandle,
        target: &mut Target,
        action: Action,
        revision: u64,
    ) -> Result<Value, String> {
        let mut result = self.prepare(app, target, action, revision);
        if let Ok(value) = &mut result {
            value["voiceButton"] = json!(target.button);
        }
        if let Ok(mut state) = self.state.write() {
            if self.cancellation.load(Ordering::Acquire) == revision {
                state.remember(target, &result);
            }
        }
        result
    }
    fn prepare(
        &self,
        app: &AppHandle,
        target: &mut Target,
        action: Action,
        revision: u64,
    ) -> Result<Value, String> {
        let usb = app.state::<UsbSerialManager>();
        self.check(&usb, target, revision)?;
        if let Some(error) =
            crate::device_voice_platform_block_reason(&target.agent, std::env::consts::OS)
        {
            return Err(error.into());
        }
        if usb.transfer_in_progress()
            || usb.is_capture_active()
            || crate::realtime_chat::status().active
        {
            return Err("设备正在使用中，请稍后重试。".into());
        }
        let epoch = self.settings.load(Ordering::Acquire);
        let readback = target.link.readback(app);
        self.check(&usb, target, revision)?;
        let selected = match readback {
            Ok(Some(key)) => key,
            Ok(None) => {
                let active = self
                    .state
                    .write()
                    .map_err(|_| STORAGE)?
                    .disarm(&target.link);
                if active {
                    self.check(&usb, target, revision)?;
                    target.link.signal(app, false, "sw1.hold")?;
                }
                return Ok(json!({"ok":true,"running":false,"unmapped":true,"message":UNMAPPED}));
            }
            Err(error) => {
                if error == INVALID {
                    self.state
                        .write()
                        .map_err(|_| STORAGE)?
                        .disarm(&target.link);
                }
                return Err(error);
            }
        };
        target.button = selected;
        {
            let mut state = self.state.write().map_err(|_| STORAGE)?;
            if state.armed.as_ref().is_some_and(|old| old != target) {
                state.armed = None;
            }
            if let Some(reply) = state.prior(target, action, epoch) {
                return reply;
            }
        }
        // Only readiness is retried. Never loop over a credential request or
        // repeat a command when a reply might have been lost.
        for delay in [0, 500, 1500, 3000, 5000] {
            if delay != 0 {
                for _ in 0..delay / 100 {
                    thread::sleep(Duration::from_millis(100));
                    if self.cancellation.load(Ordering::Acquire) != revision
                        || self.closing.load(Ordering::Acquire)
                    {
                        return Err(CHANGED.into());
                    }
                }
            }
            self.check(&usb, target, revision)?;
            if crate::bridge_runtime::ready().is_some() {
                break;
            }
            if delay == 0
                && crate::bridge_runtime::current()
                    .is_none_or(|instance| !crate::bridge_http::available(instance))
            {
                let _ = crate::ensure_bridge_runtime_blocking(app.clone(), None);
                if crate::bridge_runtime::ready().is_some() {
                    break;
                }
            }
            if delay == 5000 {
                return Err("本地 Bridge 未启动，请检查 Agent 连接。".into());
            }
        }
        self.check(&usb, target, revision)?;
        let status = crate::volcengine_asr::settings_status_for_automatic_restore();
        let refused = match status {
            Err(error) => Some(Err(error)),
            Ok(s) if s.deferred || !s.configured => Some(Ok(
                json!({"ok":false,"running":false,"deferred":s.deferred,"message":s.message}),
            )),
            Ok(_) => None,
        };
        if let Some(reply) = refused {
            self.state.write().map_err(|_| STORAGE)?.credentials =
                Some((target.clone(), epoch, reply.clone()));
            return reply;
        }
        self.check(&usb, target, revision)?;
        if usb.transfer_in_progress()
            || usb.is_capture_active()
            || crate::realtime_chat::status().active
        {
            return Err("设备正在使用中，请稍后重试。".into());
        }
        let dispatched = target.link.signal(app, true, &target.button);
        // Only a failed dispatch is ambiguous. If an acknowledged button
        // edit overtook a successful start, re-read it on the next pass.
        let current = self.check(&usb, target, revision);
        let mut state = self.state.write().map_err(|_| STORAGE)?;
        state.credentials = None;
        state.needs_ui = dispatched.is_err().then(|| target.link.clone());
        state.attempted = Some((target.clone(), dispatched.clone()));
        let result = dispatched.and(current);
        state.armed = result.is_ok().then(|| target.clone());
        result.map(|_| json!({"ok":true,"running":true,"usbSent":true}))
    }
}

pub(super) async fn control(
    app: AppHandle,
    window: tauri::WebviewWindow,
    control: Control,
) -> Result<Value, String> {
    static IPC_ORDER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    if window.label() != "main" {
        return Err(VISIBLE.into());
    }
    let engine = engine();
    let link = Link::current(&app.state::<UsbSerialManager>())
        .filter(|link| link.matches(&control))
        .ok_or(CHANGED)?;
    let revision = engine.cancellation.load(Ordering::Acquire);
    let _order = IPC_ORDER.lock().await;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = engine.serial.lock().map_err(|_| STORAGE)?;
        let mut target = Target {
            link,
            agent: control.agent_id,
            button: String::new(),
        };
        engine.arm(&app, &mut target, control.action, revision)
    })
    .await
    .map_err(|_| "设备语音任务已中断")?
}

// Never expose a prior board or Agent's status on the asynchronous UI poll.
pub(super) fn append_status(app: &AppHandle, reply: &mut Value) {
    reply["armed"] = json!(false);
    reply["selectedAgentId"] = Value::Null;
    let Some(link) = Link::current(&app.state::<UsbSerialManager>()) else {
        return;
    };
    let agent = link.agent();
    reply["selectedAgentId"] = json!(agent);
    let snapshot = engine().state.read().ok().and_then(|state| {
        state
            .observation
            .as_ref()
            .filter(|(t, _)| t.link == link && Some(&t.agent) == agent.as_ref())
            .map(|(_, v)| v.clone())
    });
    if let Some(Value::Object(fields)) = snapshot {
        if let Some(row) = reply.as_object_mut() {
            row.extend(fields)
        }
    }
}

// Capture actions use only the in-memory authorization on the serial reader.
pub(super) fn authorized(board: &str, boot: &str, connection: &str, agent: &str) -> bool {
    !engine().closing.load(Ordering::Acquire)
        && crate::device_bindings::background_allowed(board)
        && engine().state.read().is_ok_and(|s| {
            s.armed.as_ref().is_some_and(|t| {
                t.link.board == board
                    && t.link.boot == boot
                    && t.link.connection() == connection
                    && t.agent == agent
                    && match t.link.transport {
                        Transport::Wifi(revision) => {
                            revision == lan_agent::component_events::pairing_revision()
                        }
                        Transport::Usb(_) => true,
                    }
            })
        })
}

// Validate file-backed ownership off the reader before opening a cloud stream.
pub(super) fn bound(board: &str, agent: &str, wifi: bool) -> bool {
    let current = if wifi {
        session_lease::paired_agent(board)
    } else {
        session_lease::bound_agent(board)
    };
    current.as_deref() == Some(agent)
}

pub(super) fn credentials_changed() {
    engine().settings.fetch_add(1, Ordering::AcqRel);
}
pub(super) fn forget(board: &str) {
    let e = engine();
    e.cancellation.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut s) = e.state.write() {
        s.revoke(board);
    }
}

// A confirmed write (including a reset) wakes the native worker. No window
// is required, and changing a non-voice key cannot disable an armed relay.
pub(super) fn buttons_changed() {
    engine().cancellation.fetch_add(1, Ordering::AcqRel);
}

pub(super) fn legacy_status(app: &AppHandle) -> Result<crate::VoiceRuntimeStatusResponse, String> {
    let mut service = crate::voice_runtime_lifecycle_lock()
        .try_lock()
        .map_err(|_| "正在准备语音服务。")?;
    allow_legacy_start(false)?;
    let status = app.state::<UsbSerialManager>().status();
    let agent = session_lease::bound_agent(&status.board_device_id).ok_or(CHANGED)?;
    require_legacy(app, &agent)?;
    let reply = engine()
        .state
        .read()
        .map_err(|_| STORAGE)?
        .legacy
        .as_ref()
        .filter(|(b, c, a, _)| {
            b == &status.board_device_id && c == &status.connection_id && a == &agent
        })
        .map(|(_, _, _, result)| result.clone())
        .unwrap_or_else(|| Err("正在准备语音服务。".into()))?;
    if reply.running
        && reply.pid.is_some()
        && (service.live_pid()? != reply.pid
            || service.changed(&agent, &legacy_bus::Endpoint::current()?))
    {
        return Err("正在重新连接语音服务。".into());
    }
    Ok(reply)
}

// Called inside the legacy lifecycle lock as well as on the polling path.
// A stop cannot be undone by an already queued automatic health check.
pub(super) fn pause_legacy() {
    engine().legacy_paused.store(true, Ordering::Release);
    if let Ok(mut state) = engine().state.write() {
        state.legacy = None;
    }
}
pub(super) fn allow_legacy_start(explicit: bool) -> Result<(), String> {
    if closing() {
        return Err(CHANGED.into());
    }
    legacy_policy(&engine().legacy_paused, explicit)
}
fn legacy_policy(paused: &AtomicBool, explicit: bool) -> Result<(), String> {
    if explicit {
        paused.store(false, Ordering::Release);
    } else if paused.load(Ordering::Acquire) {
        return Err("语音服务已暂停，请手动启动。".into());
    }
    Ok(())
}

pub(super) fn can_release_renderer(app: &AppHandle) -> bool {
    let Some(link) = Link::current(&app.state::<UsbSerialManager>()) else {
        return true;
    };
    engine().state.read().is_ok_and(|s| s.can_release(&link))
}

pub(super) fn start(app: AppHandle) {
    let e = engine();
    let _ = thread::Builder::new()
        .name("device-voice-recovery".into())
        .spawn(move || {
            let usb = app.state::<UsbSerialManager>();
            let mut previous = None;
            let mut transient_retries = 0;
            let mut retry_after: Option<Instant> = None;
            let mut last_legacy = None;
            while !e.closing.load(Ordering::Acquire) {
                thread::sleep(Duration::from_secs(2));
                if e.closing.load(Ordering::Acquire) {
                    break;
                }
                let status = usb.status();
                if status.connected
                    && is_legacy(&status.runtime)
                    && status.transport != "ble"
                    && !e.legacy_paused.load(Ordering::Acquire)
                    && last_legacy
                        .is_none_or(|last: Instant| last.elapsed() >= Duration::from_secs(5))
                {
                    last_legacy = Some(Instant::now());
                    if let Some(agent) = session_lease::bound_agent(&status.board_device_id) {
                        let reply = crate::ensure_voice_runtime_blocking(app.clone(), None);
                        if let Ok(mut state) = e.state.write() {
                            if e.legacy_paused.load(Ordering::Acquire)
                                || e.closing.load(Ordering::Acquire)
                            {
                                continue;
                            }
                            state.legacy = Some((
                                status.board_device_id.clone(),
                                status.connection_id.clone(),
                                agent,
                                reply,
                            ));
                        }
                    }
                }
                let Some(link) = Link::current(&usb) else {
                    previous = None;
                    continue;
                };
                let Some(agent) = link.agent() else {
                    previous = None;
                    continue;
                };
                let revision = e.cancellation.load(Ordering::Acquire);
                let mut target = Target {
                    link,
                    agent,
                    button: String::new(),
                };
                let next = (target.clone(), e.settings.load(Ordering::Acquire), revision);
                if previous.as_ref() != Some(&next) {
                    transient_retries = 3;
                    retry_after = None;
                } else if transient_retries == 0 {
                    if retry_after.is_none_or(|at| Instant::now() < at) {
                        continue;
                    }
                    transient_retries = 1;
                }
                if usb.transfer_in_progress()
                    || usb.is_capture_active()
                    || crate::realtime_chat::status().active
                {
                    continue;
                }
                let Ok(_guard) = e.serial.try_lock() else {
                    continue;
                };
                previous = Some(next);
                let result = e.arm(&app, &mut target, Action::Restore, revision);
                if let Ok(state) = e.state.read() {
                    transient_retries = state.recovery_remaining(
                        &target,
                        e.settings.load(Ordering::Acquire),
                        transient_retries,
                        &result,
                    );
                    // Throttle only transient preflight errors. A missing
                    // response after dispatch must never trigger a replay.
                    retry_after = (transient_retries == 0
                        && result.is_err()
                        && state
                            .prior(&target, Action::Restore, e.settings.load(Ordering::Acquire))
                            .is_none()
                        && !matches!(&result,Err(error) if error==INVALID))
                    .then(|| Instant::now() + Duration::from_secs(60));
                }
            }
        });
}
pub(super) fn is_legacy(runtime: &str) -> bool {
    matches!(
        runtime,
        "linux" | "linux-board" | "raspberry-pi" | "raspberry" | "radxa"
    )
}
pub(super) fn require_legacy(app: &AppHandle, agent: &str) -> Result<(String, String), String> {
    let usb = app.state::<UsbSerialManager>();
    let status = usb.status();
    if engine().closing.load(Ordering::Acquire)
        || !status.connected
        || !is_legacy(&status.runtime)
        || status.transport == "ble"
        || status
            .connection_id
            .parse::<u64>()
            .ok()
            .is_none_or(|id| id == 0)
        || session_lease::bound_agent(&status.board_device_id).as_deref() != Some(agent)
    {
        return Err(CHANGED.into());
    }
    Ok((status.board_device_id, status.connection_id))
}
pub(super) fn closing() -> bool {
    engine().closing.load(Ordering::Acquire)
}

pub(super) fn shutdown() {
    let e = engine();
    e.closing.store(true, Ordering::Release);
    e.cancellation.fetch_add(1, Ordering::AcqRel);
    // The closing flag interrupts readiness polling. Serialize the final
    // stop with the spawn itself even when the profile directory is gone.
    let mut service = crate::voice_runtime_lifecycle_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let _ = service.stop();
}

#[cfg(test)]
mod tests;
