/*
 * [Input] A unique or current-visible ChatGPT（Codex）/Claude task, a pinned WorkBuddy composer, or a captured MiMoCode terminal caret, plus staged device speech and a later explicit Confirm action.
 * [Output] Read-only active-Agent detection, native consent with activation-ordered Accessibility-pane routing,
 *          activation-gated Chromium AX priming, scoped editor selection excluding diff panes, AX-only stable/rebindable
 *          exact-session per-recording draft append with original-prefix preservation, including
 *          no-op-safe Claude focus confirmation across CLI/desktop metadata aliases, plus
 *          ID-deeplink-confirmed visible-composer recovery
 *          when a Codex build omits both the active title and sidebar row,
 *          nonempty-current-draft Confirm submission (Codex uses a unique native
 *          Send/Queue/Steer action first, never retries an attempted submission), and clipboard-preserving
 *          current-caret insertion separated from the later Return.
 * [Pos] macOS foreground-input backend for codex_composer.rs; requests Apple's native consent alert first and routes the activated System Settings window only after the user chooses to open it.
 * [Sync] If this file changes, update pc/.folder.md.
 */

#[cfg(test)]
#[path = "codex_voice_receipt.rs"]
mod voice_receipt;

#[path = "antigravity_readback.rs"]
mod antigravity_readback;

#[path = "antigravity_editor.rs"]
mod antigravity_editor;

#[path = "composer_visibility.rs"]
mod composer_visibility;

#[path = "pasteboard_ownership.rs"]
mod pasteboard_ownership;

#[path = "composer_page.rs"]
mod composer_page;

#[path = "minimax_append.rs"]
mod minimax_append;

#[path = "orca_editor.rs"]
mod orca_editor;

#[path = "mimo_voice_target.rs"]
mod mimo_voice_target;

#[path = "workbuddy_voice_wake.rs"]
mod workbuddy_voice_wake;

use accessibility::{AXAttribute, AXUIElement, AXUIElementActions, AXUIElementAttributes};
use accessibility_sys::{
    error_string, kAXErrorSuccess, kAXTrustedCheckOptionPrompt, kAXValueTypeCGPoint,
    kAXValueTypeCGSize, kAXValueTypeCFRange, AXValueCreate, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElementGetPid,
    AXUIElementPostKeyboardEvent, AXUIElementCopyElementAtPosition, AXUIElementRef, AXValueGetType, AXValueGetTypeID,
    AXValueGetValue, AXValueRef,
};
use core_foundation::number::CFNumber;
use core_foundation::{
    array::CFArray,
    base::{CFHash, CFType, CFRange, TCFType},
    boolean::CFBoolean,
    dictionary::CFDictionary,
    string::CFString,
};
use core_graphics::{
    event::{CGEvent, CGEventFlags, CGEventTapLocation, KeyCode},
    event_source::{CGEventSource, CGEventSourceStateID},
    geometry::{CGPoint, CGSize},
};
use dispatch2::run_on_main;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSPasteboardItem, NSPasteboardTypeString,
    NSPasteboardWriting, NSRunningApplication,
};
use objc2_foundation::{NSArray, NSData, NSString};
use std::{
    collections::{HashMap, HashSet},
    ffi::c_void,
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

const MAX_TREE_ELEMENTS: usize = 12_000;
const MAX_TREE_DEPTH: usize = 64;
const MAX_ANCESTOR_DEPTH: usize = 20;
const MAX_CLAUDE_SESSION_METADATA_DEPTH: usize = 4;
const MAX_CLAUDE_SESSION_METADATA_BYTES: u64 = 2 * 1024 * 1024;
const SESSION_CONFIRM_TIMEOUT: Duration = Duration::from_millis(2_500);
const COMPOSER_READBACK_TIMEOUT: Duration = Duration::from_millis(500);
/* Electron clients can take well over 500 ms to expose an updated caret/selection
 * in AX after it was set programmatically; the short budget made dictation fail
 * with "末尾光标未确认" even though the editor had accepted the range. */
const CARET_READBACK_TIMEOUT: Duration = Duration::from_millis(2000);
const SUBMIT_CONFIRM_TIMEOUT: Duration = Duration::from_millis(3_000);
const SUBMIT_FALLBACK_DELAY: Duration = Duration::from_millis(800);
const DEEPLINK_FOCUS_DELAY: Duration = Duration::from_millis(450);
const KEYBOARD_READBACK_DELAY: Duration = Duration::from_millis(80);
const ACCESSIBILITY_TREE_READY_TIMEOUT: Duration = Duration::from_millis(750);
const ACCESSIBILITY_TREE_RETRY_DELAY: Duration = Duration::from_millis(25);
const AGENT_LAUNCH_WINDOW_TIMEOUT: Duration = Duration::from_millis(4_500);
const AGENT_FRONTMOST_TIMEOUT: Duration = Duration::from_millis(2_500);
const COMPOSER_STABILITY_TIMEOUT: Duration = Duration::from_millis(2_500);
const COMPOSER_STABILITY_DELAY: Duration = Duration::from_millis(120);
const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_Accessibility";
const ACCESSIBILITY_SETTINGS_WATCH_TIMEOUT: Duration = Duration::from_secs(300);
const ACCESSIBILITY_SETTINGS_WATCH_INTERVAL: Duration = Duration::from_millis(100);
const ACCESSIBILITY_SETTINGS_ROUTE_DELAY: Duration = Duration::from_secs(4);
const MAC_KEYCODE_V: u16 = 9;

#[derive(Clone)]
struct CodexWindow {
    app: AXUIElement,
    window: AXUIElement,
}

struct SessionRow {
    app: AXUIElement,
    window: AXUIElement,
    target: AXUIElement,
    workspace_matches: bool,
}

#[derive(Clone)]
struct ComposerTarget {
    agent: MacosAgent,
    app: AXUIElement,
    window: AXUIElement,
    composer: AXUIElement,
    value: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum MacosAgent {
    Codex,
    Claude,
    WorkBuddy,
    DeepSeekHarness,
    Antigravity,
    DoubaoWork,
    QianwenWork,
    MiniMax,
    Orca,
    MimoDesktop,
    Trae,
    Qoder,
}

impl MacosAgent {
    fn current_electron(self) -> bool { matches!(self, Self::WorkBuddy | Self::DeepSeekHarness | Self::Antigravity | Self::DoubaoWork | Self::QianwenWork | Self::MiniMax | Self::Orca | Self::Trae | Self::Qoder | Self::MimoDesktop) }
    fn label(self) -> &'static str {
        match self {
            Self::Codex => "ChatGPT（Codex）",
            Self::Claude => "Claude",
            Self::WorkBuddy => "WorkBuddy",
            Self::DeepSeekHarness => "DeepSeek Harness",
            Self::DoubaoWork => "豆包工作",
            Self::QianwenWork => "千问办公",
            Self::MiniMax => "MiniMax Code",
            Self::Orca => "Orca",
            Self::MimoDesktop => "MiMo Desktop",
            Self::Trae => "TRAE",
            Self::Qoder => "Qoder",
            Self::Antigravity => "Antigravity",
        }
    }
}

/// Bring the agent's app forward without raising a specific window or waiting.
/// Used before device dictation starts so the safety checks in the composer
/// worker see the expected frontmost app.
pub(super) fn activate_agent(agent: MacosAgent) {
    for bundle_identifier in agent_bundle_identifiers(agent) {
        let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(bundle_identifier),
        );
        for application in applications.iter() {
            let _ = application.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
            return;
        }
    }
}

// Query the window server on the voice worker. AppKit foreground notifications
// are run-loop driven and can still describe the previous app on this thread.
fn foreground_process_id() -> Option<i32> {
    #[repr(C)]
    #[derive(Default)]
    struct ProcessSerialNumber { high: u32, low: u32 }
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn GetFrontProcess(process: *mut ProcessSerialNumber) -> i16;
        fn GetProcessPID(process: *const ProcessSerialNumber, pid: *mut i32) -> i32;
    }
    let mut process = ProcessSerialNumber::default();
    let mut pid = 0;
    let found = unsafe { GetFrontProcess(&mut process) == 0 && GetProcessPID(&process, &mut pid) == 0 };
    (found && pid > 0).then_some(pid)
}

fn foreground_pid_is(pid: i32) -> bool {
    foreground_process_id() == Some(pid)
}

/// A device press has no AppKit activation event. Wait on the same running
/// process while the receiver buffers this utterance, then let Begin pin the
/// actual conversation window and editor before it admits any text.
pub(super) fn wake_for_device_voice(agent: MacosAgent, current: impl Fn() -> bool) -> bool {
    for bundle in agent_bundle_identifiers(agent) {
        let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(bundle));
        let mut live = apps.iter().filter(|app| !app.isTerminated());
        let Some(app) = live.next() else { continue };
        if live.next().is_some() || !current() { return false; }
        let pid = app.processIdentifier();
        if pid <= 0 { return false; }
        let ax = AXUIElement::application(pid);
        let _ = ax.set_messaging_timeout(0.4);
        if app.isHidden() { let _ = app.unhide(); }
        #[allow(deprecated)]
        let _ = app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
        // MiniMax receives the activation first. Avoid synchronously waiting
        // on a cold Electron renderer once the window server confirms it.
        if matches!(agent, MacosAgent::MiniMax | MacosAgent::Orca) && foreground_pid_is(pid) { return current(); }
        if current() && unsafe { AXIsProcessTrusted() } {
            let _ = ax.set_frontmost(CFBoolean::true_value());
            if let Ok(window) = ax.main_window() { let _ = window.raise(); }
        }
        let deadline = Instant::now() + AGENT_FRONTMOST_TIMEOUT;
        while current() && !app.isTerminated() {
            if foreground_pid_is(pid) { return true; }
            if Instant::now() >= deadline { break; }
            thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
        }
        return false;
    }
    false
}

pub(super) fn agent_is_frontmost(agent: MacosAgent) -> bool {
    for bundle_identifier in agent_bundle_identifiers(agent) {
        let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(bundle_identifier),
        );
        if applications
            .iter()
            .any(|application| foreground_pid_is(application.processIdentifier()))
        {
            return true;
        }
    }
    agent_application_pids(agent).into_iter().any(|pid| {
        NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
            .is_some_and(|application| foreground_pid_is(application.processIdentifier()))
    })
}

fn agent_bundle_identifiers(agent: MacosAgent) -> &'static [&'static str] {
    match agent {
        MacosAgent::Codex => &["com.openai.codex", "com.openai.chat", "com.openai.chatgpt"],
        MacosAgent::Claude => &["com.anthropic.claudefordesktop", "com.anthropic.claude"],
        MacosAgent::WorkBuddy => &["com.tencent.workbuddy.mac"],
        MacosAgent::DeepSeekHarness => &["com.deepseek.dsh"],
        MacosAgent::DoubaoWork => &["com.work.pc.doubao"],
        MacosAgent::QianwenWork => &["cn.qwenwork.desktop.mac", "ai.qwenwork.desktop.mac"],
        MacosAgent::MiniMax => &["com.minimax.agent.cn", "com.minimax.agent"],
        MacosAgent::Orca => &["com.stablyai.orca"],
        MacosAgent::MimoDesktop => &[mimo_voice_target::DESKTOP_BUNDLE_ID],
        MacosAgent::Trae => &["cn.trae.app", "com.trae.app"],
        MacosAgent::Qoder => &["com.qodercn.app", "com.qoder.app", "com.qodercn.app.canary", "com.qoder.app.canary"],
        MacosAgent::Antigravity => &["com.google.antigravity"],
    }
}

fn agent_application_names(agent: MacosAgent) -> &'static [&'static str] {
    match agent {
        MacosAgent::Codex => &["Codex", "ChatGPT"],
        MacosAgent::Claude => &["Claude"],
        MacosAgent::WorkBuddy => crate::workbuddy_paths::MAC_NAMES,
        MacosAgent::DeepSeekHarness => &["DeepSeek Harness"],
        MacosAgent::DoubaoWork => &["DoubaoWork", "豆包工作"],
        MacosAgent::QianwenWork => &["QwenWorkCN", "千问办公", "QwenWork"],
        MacosAgent::MiniMax => &["MiniMax Code", "MiniMax Agent"],
        MacosAgent::Orca => &["Orca"],
        MacosAgent::MimoDesktop => &["Xiaomi MiMo"],
        MacosAgent::Trae => &["Trae CN", "Trae"],
        MacosAgent::Qoder => &["Qoder CN", "Qoder", "Qoder CN App", "Qoder App"],
        MacosAgent::Antigravity => &["Antigravity"],
    }
}

/// Last text this writer confirmed in the DeepSeek Harness composer. Kept across
/// utterances because each recording builds a fresh composer state, and every AX
/// read on Electron costs ~700 ms.
static LAST_DSH_WRITTEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The DSH composer becomes empty after a submitted draft, so the cached value
/// must be dropped instead of being reused by the next utterance.
pub(super) fn clear_last_dsh_written() {
    if let Ok(mut cached) = LAST_DSH_WRITTEN.lock() { *cached = None; }
}

#[derive(Debug, Clone, Copy, Default)]
#[allow(dead_code)]
pub struct AgentDiagnostics {
    pub pids: usize,
}

#[allow(dead_code)]
pub(super) fn agent_pid_count(agent: MacosAgent) -> usize {
    agent_application_pids(agent).len()
}

pub(super) struct MacosComposerState {
    current_task: bool,
    orca: Option<orca_editor::Binding>,
    /// Text this writer last confirmed in the client's composer.
    pub(super) last_written_value: Option<String>,
    antigravity_paste: antigravity_readback::Paste,
    agent: MacosAgent,
    session_id: String,
    session_title: String,
    draft: crate::voice_draft::VoiceDraft,
    current_visible_target: Option<ComposerTarget>,
    task_identity: Option<Vec<String>>,
    // Last acknowledged draft's confirm-only fingerprint; never an AX URL.
    confirmation_identity: Option<Vec<String>>,
    native_voice_text: String,
}

#[derive(Clone, Debug)]
pub(super) struct FocusedTextTarget {
    pid: i32,
    role: String,
    subrole: String,
    identifier: String,
    window_title: String,
    element_bounds: Option<(i64, i64, i64, i64)>,
    window_bounds: Option<(i64, i64, i64, i64)>,
    element_hash: usize,
    window_hash: Option<usize>,
    desktop_draft: Option<String>,
}

enum PasteboardField {
    Data { data_type: String, bytes: Vec<u8> },
    Text { data_type: String, value: String },
}

impl PasteboardField {
    fn data_type(&self) -> &str {
        match self {
            Self::Data { data_type, .. } | Self::Text { data_type, .. } => data_type,
        }
    }
}

struct PasteboardSnapshot {
    items: Vec<Vec<PasteboardField>>,
    ownership: pasteboard_ownership::ChangeOwner,
    _lease: pasteboard_ownership::InputLease,
}

fn is_equivalent_plain_text_type(data_type: &str) -> bool {
    matches!(
        data_type,
        "public.utf16-external-plain-text"
            | "public.utf8-plain-text"
            | "public.plain-text"
            | "public.text"
            | "NSStringPboardType"
            | "NeXT plain ascii pasteboard type"
    )
}

fn normalize_text(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn accessibility_permission_granted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

#[derive(Debug)]
struct SettingsActivationGate {
    observed_inactive: bool,
}

impl SettingsActivationGate {
    fn new(is_active: bool) -> Self {
        Self {
            observed_inactive: !is_active,
        }
    }

    fn update(&mut self, is_active: bool) -> bool {
        if !is_active {
            self.observed_inactive = true;
            return false;
        }
        self.observed_inactive
    }
}

fn system_settings_is_active() -> bool {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(
        "com.apple.systempreferences",
    ))
    .iter()
    .any(|application| application.isActive())
}

fn open_accessibility_settings_pane() -> bool {
    crate::command_for_host("open")
        .arg(ACCESSIBILITY_SETTINGS_URL)
        .status()
        .is_ok_and(|status| status.success())
}

fn arm_accessibility_settings_redirect() {
    static WATCHER_ACTIVE: AtomicBool = AtomicBool::new(false);
    if WATCHER_ACTIVE
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    thread::spawn(|| {
        let deadline = Instant::now() + ACCESSIBILITY_SETTINGS_WATCH_TIMEOUT;
        let mut activation_gate = SettingsActivationGate::new(system_settings_is_active());
        loop {
            if accessibility_permission_granted() || Instant::now() >= deadline {
                break;
            }
            if activation_gate.update(system_settings_is_active()) {
                // Apple's consent button activates System Settings asynchronously.
                // A cold Privacy & Security extension can rebuild its navigation
                // stack for roughly two seconds after activation. Route only after
                // that initialization settles; otherwise the correct Accessibility
                // pane flashes briefly and the extension replaces it with its root.
                thread::sleep(ACCESSIBILITY_SETTINGS_ROUTE_DELAY);
                if !accessibility_permission_granted() && !open_accessibility_settings_pane() {
                    eprintln!("[accessibility] failed to route System Settings to Accessibility");
                }
                break;
            }
            thread::sleep(ACCESSIBILITY_SETTINGS_WATCH_INTERVAL);
        }
        WATCHER_ACTIVE.store(false, Ordering::SeqCst);
    });
}

pub(super) fn request_accessibility_permission() -> bool {
    if accessibility_permission_granted() {
        return true;
    }

    let prompt_key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
    let options = CFDictionary::from_CFType_pairs(&[(prompt_key, CFBoolean::true_value())]);
    let trusted = unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) };
    if !trusted {
        arm_accessibility_settings_redirect();
    }
    trusted
}

fn ensure_accessibility_permission() -> Result<(), String> {
    if request_accessibility_permission() {
        Ok(())
    } else {
        Err("Pet Manager 需要 macOS 辅助功能权限；请在系统授权弹窗中点击“打开系统设置”，打开 Pet Manager 开关后再重试".to_string())
    }
}

impl PasteboardSnapshot {
    fn capture() -> Result<Self, String> {
        let lease = pasteboard_ownership::InputLease::try_claim()
            .ok_or("另一次前台输入正在使用剪贴板，请稍后重试")?;
        let (items, change) = run_on_main(|_| {
            let pasteboard = NSPasteboard::generalPasteboard();
            let change = pasteboard.changeCount();
            let Some(items) = pasteboard.pasteboardItems() else {
                return Ok((Vec::new(), change));
            };
            let mut snapshot = Vec::new();
            for item in items.iter() {
                let mut fields = Vec::new();
                let mut unreadable_types = Vec::new();
                for data_type in item.types().iter() {
                    let data_type_name = data_type.to_string();
                    if let Some(data) = item.dataForType(&data_type) {
                        fields.push(PasteboardField::Data {
                            data_type: data_type_name,
                            bytes: data.to_vec(),
                        });
                    } else if is_equivalent_plain_text_type(&data_type_name) {
                        if let Some(value) = item.stringForType(&data_type) {
                            fields.push(PasteboardField::Text {
                                data_type: data_type_name,
                                value: value.to_string(),
                            });
                        } else {
                            unreadable_types.push(data_type_name);
                        }
                    } else {
                        unreadable_types.push(data_type_name);
                    }
                }

                let has_equivalent_plain_text = fields
                    .iter()
                    .any(|field| is_equivalent_plain_text_type(field.data_type()));
                if let Some(data_type) = unreadable_types.into_iter().find(|data_type| {
                    !is_equivalent_plain_text_type(data_type) || !has_equivalent_plain_text
                }) {
                    return Err(format!(
                        "无法完整备份剪贴板类型 {}，已停止前台 Agent 输入操作",
                        data_type
                    ));
                }
                snapshot.push(fields);
            }
            if pasteboard.changeCount() != change {
                return Err("备份期间剪贴板已变化，未执行输入".into());
            }
            Ok((snapshot, change))
        })?;
        Ok(Self { items, ownership: pasteboard_ownership::ChangeOwner::captured(change), _lease: lease })
    }

    fn set_text(&mut self, text: &str) -> Result<(), String> {
        let ownership = self.ownership;
        let (change, written) = run_on_main(|_| {
            let pasteboard = NSPasteboard::generalPasteboard();
            if !ownership.may_write(pasteboard.changeCount()) {
                return Err("剪贴板已被其他操作修改，本次未粘贴".to_string());
            }
            let _ = pasteboard.clearContents();
            let written = pasteboard.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
            Ok((pasteboard.changeCount(), written))
        })?;
        // clearContents already changed our temporary board even if setting text
        // failed. Only that exact change count may subsequently be restored.
        self.ownership.wrote(change);
        if written { Ok(()) } else { Err("无法准备 macOS 前台 Agent 输入框安全检查".into()) }
    }

    fn verify_written(&self) -> Result<(), String> {
        let ownership = self.ownership;
        run_on_main(|_| {
            if ownership.owns_written(NSPasteboard::generalPasteboard().changeCount()) { Ok(()) }
            else { Err("粘贴前剪贴板已变化，本次未发送粘贴按键".into()) }
        })
    }

    fn restore(self) {
        let Self { items, ownership, _lease } = self;
        run_on_main(move |_| {
            let pasteboard = NSPasteboard::generalPasteboard();
            // Do not undo a user copy during focus/readback, or touch the board
            // at all when this operation failed before its temporary write.
            if !ownership.owns_written(pasteboard.changeCount()) { return; }
            let items = items
                .into_iter()
                .map(|fields| {
                    let item = NSPasteboardItem::new();
                    for field in fields {
                        match field {
                            PasteboardField::Data { data_type, bytes } => {
                                let data_type = NSString::from_str(&data_type);
                                let data = NSData::with_bytes(&bytes);
                                let _ = item.setData_forType(&data, &data_type);
                            }
                            PasteboardField::Text { data_type, value } => {
                                let data_type = NSString::from_str(&data_type);
                                let value = NSString::from_str(&value);
                                let _ = item.setString_forType(&value, &data_type);
                            }
                        }
                    }
                    ProtocolObject::<dyn NSPasteboardWriting>::from_retained(item)
                })
                .collect::<Vec<_>>();
            // Rebuilding a rich snapshot can take time; recheck at publication.
            if !ownership.owns_written(pasteboard.changeCount()) { return; }
            let _ = pasteboard.clearContents();
            if !items.is_empty() {
                let items = NSArray::from_retained_slice(&items);
                let _ = pasteboard.writeObjects(&items);
            }
        });
    }
}

fn post_keyboard_event(keycode: u16, flags: CGEventFlags) -> Result<(), String> {
    let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
        .map_err(|_| "无法创建 macOS 键盘事件源".to_string())?;
    let down = CGEvent::new_keyboard_event(source.clone(), keycode, true)
        .map_err(|_| "无法创建 macOS 按键按下事件".to_string())?;
    down.set_flags(flags);
    down.post(CGEventTapLocation::HID);
    let up = CGEvent::new_keyboard_event(source, keycode, false)
        .map_err(|_| "无法创建 macOS 按键释放事件".to_string())?;
    up.set_flags(flags);
    up.post(CGEventTapLocation::HID);
    Ok(())
}

fn post_command_key(keycode: u16) -> Result<(), String> {
    post_keyboard_event(keycode, CGEventFlags::CGEventFlagCommand)
}

fn paste_focused_text(snapshot: &mut PasteboardSnapshot, text: &str) -> Result<(), String> {
    snapshot.set_text(text)?;
    snapshot.verify_written()?;
    post_command_key(MAC_KEYCODE_V)?;
    thread::sleep(KEYBOARD_READBACK_DELAY);
    Ok(())
}

// WorkBuddy must never emit global HID shortcuts: desktop screenshot tools can
// intercept them before the editor sees them. Use a private source and a pinned
// process destination; failure must not fall back to the global event stream.
fn post_workbuddy_key(app: &AXUIElement, keycode: u16, flags: CGEventFlags) -> Result<(), String> {
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(app.as_concrete_TypeRef(), &mut pid) } != kAXErrorSuccess || pid <= 0 {
        return Err("无法确认 WorkBuddy 输入进程，未发送按键".into());
    }
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|_| "无法创建 WorkBuddy 定向输入事件".to_string())?;
    for pressed in [true, false] {
        let event = CGEvent::new_keyboard_event(source.clone(), keycode, pressed)
            .map_err(|_| "无法创建 WorkBuddy 定向按键".to_string())?;
        event.set_flags(flags);
        event.post_to_pid(pid);
    }
    Ok(())
}

fn select_workbuddy_draft(composer: &AXUIElement) -> Result<(), String> {
    // AX ranges count UTF-16 code units, including the editor's leading BOM.
    // Setting selection does not bypass rich-editor input events like AXValue.
    let range = CFRange::init(0, element_value(composer).encode_utf16().count() as isize);
    let value = unsafe { AXValueCreate(kAXValueTypeCFRange, &range as *const CFRange as *const c_void) };
    if value.is_null() { return Err("无法创建 WorkBuddy 输入框选区".into()); }
    let value = unsafe { CFType::wrap_under_create_rule(value as _) };
    composer.set_attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange")), value)
        .map_err(|_| "WorkBuddy 输入框不支持安全选区，本次语音未写入".into())
}

fn ax_element_attribute(element: &AXUIElement, name: &str) -> Option<AXUIElement> {
    let attribute = AXAttribute::new(&CFString::new(name));
    let value: CFType = element.attribute(&attribute).ok()?;
    if value.type_of() != AXUIElement::type_id() {
        return None;
    }
    Some(unsafe { AXUIElement::wrap_under_get_rule(value.as_CFTypeRef() as AXUIElementRef) })
}

fn ax_string_attribute(element: &AXUIElement, name: &str) -> String {
    let attribute = AXAttribute::new(&CFString::new(name));
    element
        .attribute(&attribute)
        .ok()
        .and_then(|value: CFType| value.downcast::<CFString>())
        .map(|value| value.to_string())
        .unwrap_or_default()
}

fn rounded_bounds(element: &AXUIElement) -> Option<(i64, i64, i64, i64)> {
    let position = ax_point_attribute(element, "AXPosition")?;
    let size = ax_size_attribute(element, "AXSize")?;
    Some((
        position.x.round() as i64,
        position.y.round() as i64,
        size.width.round() as i64,
        size.height.round() as i64,
    ))
}

fn focused_text_role_is_supported(role: &str) -> bool {
    matches!(
        role,
        "AXTextArea" | "AXTextField" | "AXSearchField" | "AXComboBox"
    )
}

fn capture_focused_text_target_unchecked() -> Result<FocusedTextTarget, String> {
    let system = AXUIElement::system_wide();
    let app = ax_element_attribute(&system, "AXFocusedApplication")
        .ok_or_else(|| "无法读取 macOS 当前前台应用".to_string())?;
    let mut pid = 0;
    let result = unsafe { AXUIElementGetPid(app.as_concrete_TypeRef(), &mut pid) };
    if result != kAXErrorSuccess || pid <= 0 {
        return Err(format!(
            "无法确认 macOS 当前前台应用进程: {}",
            error_string(result)
        ));
    }
    let focused = ax_element_attribute(&app, "AXFocusedUIElement")
        .ok_or_else(|| "MiMo Desktop / MiMoCode 当前没有可读取的文本光标；请先点击 MiMo Desktop 输入框或 MiMoCode 终端输入位置".to_string())?;
    let role = ax_string_attribute(&focused, "AXRole");
    if !focused_text_role_is_supported(&role) {
        return Err(format!(
            "MiMo Desktop / MiMoCode 当前焦点不是可输入文本的位置（{}）；请先点击 MiMo Desktop 输入框或 MiMoCode 终端输入位置",
            if role.is_empty() {
                "未知控件"
            } else {
                &role
            }
        ));
    }
    let window = ax_element_attribute(&focused, "AXWindow")
        .or_else(|| ax_element_attribute(&app, "AXFocusedWindow"));
    let identifier = [
        ax_string_attribute(&focused, "AXIdentifier"),
        ax_string_attribute(&focused, "AXDOMIdentifier"),
        ax_string_attribute(&focused, "AXDocument"),
    ]
    .into_iter()
    .find(|value| !value.trim().is_empty())
    .unwrap_or_default();
    Ok(FocusedTextTarget {
        pid,
        role,
        subrole: ax_string_attribute(&focused, "AXSubrole"),
        identifier,
        window_title: window
            .as_ref()
            .map(|window| ax_string_attribute(window, "AXTitle"))
            .unwrap_or_default(),
        element_bounds: rounded_bounds(&focused),
        window_bounds: window.as_ref().and_then(rounded_bounds),
        element_hash: unsafe { CFHash(focused.as_CFTypeRef()) } as usize,
        window_hash: window.as_ref().map(|window| unsafe { CFHash(window.as_CFTypeRef()) } as usize),
        desktop_draft: None,
    })
}

fn focused_text_target_matches(captured: &FocusedTextTarget, current: &FocusedTextTarget) -> bool {
    captured.pid == current.pid
        && (captured.desktop_draft.is_none() || (captured.element_hash == current.element_hash
            && captured.window_hash == current.window_hash))
        && captured.role == current.role
        && captured.subrole == current.subrole
        // Losing previously captured identity is uncertainty, not a match.
        && (captured.identifier.is_empty()
            || captured.identifier == current.identifier)
        && (captured.window_title.is_empty()
            || captured.window_title == current.window_title)
        // A rich editor may grow after paste. Desktop uses exact AX identity;
        // CLI keeps its original conservative geometry guard.
        && (captured.desktop_draft.is_some() || captured.element_bounds.is_none()
            || captured.element_bounds == current.element_bounds)
        && (captured.desktop_draft.is_some() || captured.window_bounds.is_none()
            || captured.window_bounds == current.window_bounds)
}

fn mimo_error(code: &str) -> String {
    let hint = match code {
        "composer_missing" => "未找到可见输入框，请打开目标任务",
        "composer_ambiguous" => "无法唯一确定 MiMo 对话输入框，请回到目标任务后重试",
        "window_ambiguous" => "有多个主窗口，请只保留目标窗口后重试",
        "window_missing" => "未找到可用主窗口，请打开目标任务",
        "modal_open" => "存在弹窗，请先处理弹窗",
        "draft_changed" => "草稿内容已变化，已保留原文，请重新录音",
        "focus_changed" => "前台窗口或输入框已变化，请重新录音",
        "caret_unconfirmed" => "无法确认末尾光标，已保留原文，请手动点击输入框后重试",
        "activation_failed" => "无法切到前台，请打开应用后重试",
        _ => "无法确认输入目标，请打开 MiMo Desktop 输入框或 MiMoCode 终端后重试",
    };
    format!("MiMo Desktop / MiMoCode [{code}] {hint}；本次未自动发送")
}

fn mimo_window_is_current(window: &CodexWindow) -> bool {
    ax_element_attribute(&AXUIElement::system_wide(), "AXFocusedApplication").as_ref() == Some(&window.app)
        && ax_element_attribute(&window.app, "AXFocusedWindow").as_ref() == Some(&window.window)
        && !task_window_is_blocked(&window.window)
}

fn mimo_composer_candidates(window: &CodexWindow, current: &impl Fn() -> bool)
    -> Result<Vec<(composer_page::MimoEditor, AXUIElement)>, String> {
    let mut stack = vec![(window.window.clone(), 0usize)];
    let mut seen = HashBucketSet::<AXUIElement>::new();
    let mut visited = 0usize;
    let mut result = Vec::new();
    while let Some((element, depth)) = stack.pop() {
        if !current() { return Err(mimo_error("prepare_cancelled")); }
        if !seen.insert(ax_element_hash(&element), element.clone()) { continue; }
        visited += 1;
        if visited > MAX_TREE_ELEMENTS || depth > MAX_TREE_DEPTH { return Err(mimo_error("tree_limit")); }
        // WebContents in the side panel can contain thousands of unrelated
        // nodes. Prune it here and independently verify each editor's owner
        // because AXVisibleChildren can also expose descendants directly.
        let role = element_role(&element);
        if role == "AXWebArea" && !composer_page::web_url(&element).as_deref()
            .is_some_and(composer_page::mimo_main) {
            continue;
        }
        if role == "AXTextArea" && element_is_enabled(&element)
            && composer_is_visible(&element, window)
            && ax_element_attribute(&element, "AXWindow").as_ref() == Some(&window.window) {
            if let Some(kind) = composer_page::mimo_editor(&element) {
                result.push((kind, element.clone()));
            }
        }
        for children in [element.children().ok(), element.visible_children().ok()].into_iter().flatten() {
            for child in children.iter() {
                if stack.len() >= MAX_TREE_ELEMENTS { return Err(mimo_error("tree_limit")); }
                stack.push((child.clone(), depth + 1));
            }
        }
    }
    Ok(result)
}

pub(super) fn prepare_mimo_text_target(still_current: impl Fn() -> bool) -> Result<FocusedTextTarget, String> {
    let started = Instant::now();
    let current = || still_current() && started.elapsed() < Duration::from_secs(8);
    let check = || if current() { Ok(()) } else { Err(mimo_error("prepare_cancelled")) };
    check()?;
    ensure_accessibility_permission()?;
    let bundle = NSString::from_str(mimo_voice_target::DESKTOP_BUNDLE_ID);
    let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&bundle);
    let installed = std::path::Path::new("/Applications/Xiaomi MiMo.app").is_dir()
        || std::env::var_os("HOME").is_some_and(|home| PathBuf::from(home).join("Applications/Xiaomi MiMo.app").is_dir());
    // An arbitrary text area is not evidence of MiMoCode. Desktop selection wins
    // whenever Desktop is available; CLI fallback requires a known terminal and
    // explicit MiMo title, and is never used after a Desktop preparation error.
    let cli = if running.is_empty() && !installed {
        capture_focused_text_target_unchecked().ok().filter(|target| {
            let terminal = NSRunningApplication::runningApplicationWithProcessIdentifier(target.pid)
                .and_then(|app| app.bundleIdentifier()).map(|id| id.to_string())
                .is_some_and(|id| matches!(id.as_str(), "com.apple.Terminal" | "com.googlecode.iterm2"));
            terminal && target.window_title.to_lowercase().split(|c: char| !c.is_alphanumeric())
                .any(|token| matches!(token, "mimo" | "mimocode"))
        })
    } else { None };
    if !mimo_voice_target::use_desktop(!running.is_empty() || installed, cli.is_some()).map_err(mimo_error)? {
        return cli.ok_or_else(|| mimo_error("mimo_target_unavailable"));
    }
    let reopen = || -> Result<(), String> {
        check()?;
        let status = crate::command_for_host("open").args(["-b", mimo_voice_target::DESKTOP_BUNDLE_ID]).status()
            .map_err(|_| mimo_error("activation_failed"))?;
        if status.success() { Ok(()) } else { Err(mimo_error("activation_failed")) }
    };
    let launched = running.is_empty();
    if launched { reopen()?; }
    let deadline = Instant::now() + AGENT_LAUNCH_WINDOW_TIMEOUT;
    let application = loop {
        check()?;
        let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&bundle);
        if apps.len() > 1 { return Err(mimo_error("window_ambiguous")); }
        if let Some(app) = apps.iter().next() { break app; }
        if Instant::now() >= deadline { return Err(mimo_error("activation_failed")); }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    };
    let pid = application.processIdentifier();
    let app = AXUIElement::application(pid);
    let _ = app.set_messaging_timeout(1.5);
    // Reopen through LaunchServices so Electron restores its window after
    // closing to the tray. Raising the running AX process alone cannot do so.
    check()?;
    if !launched && (!application.isActive()
        || !matches!(app.windows(), Ok(windows) if windows.iter().next().is_some())) {
        reopen()?;
    }
    if !application.isActive() {
        let _ = application.unhide();
        let requested = application.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        // A hardware press does not give the companion app AppKit activation
        // authority. Request AX frontmost on the exact verified MiMo PID too.
        let ax_requested = app.set_frontmost(CFBoolean::true_value()).is_ok();
        if !requested && !ax_requested { return Err(mimo_error("activation_failed")); }
    }
    let activation_deadline = Instant::now() + AGENT_FRONTMOST_TIMEOUT;
    while !application.isActive() {
        check()?;
        if Instant::now() >= activation_deadline { return Err(mimo_error("activation_failed")); }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
    prime_agent_accessibility_once(&app, pid);
    let window_deadline = Instant::now() + AGENT_LAUNCH_WINDOW_TIMEOUT;
    let windows = loop {
        check()?;
        if !application.isActive() { return Err(mimo_error("focus_changed")); }
        if let Ok(windows) = app.windows() {
            if windows.iter().next().is_some() { break windows; }
        }
        if Instant::now() >= window_deadline { return Err(mimo_error("window_missing")); }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    };
    if windows.iter().any(|window| task_window_is_blocked(&window)) { return Err(mimo_error("modal_open")); }
    let candidates = windows.iter().filter(|window| {
        let role = ax_string_attribute(window, "AXSubrole");
        role == "AXStandardWindow" || (matches!(role.as_str(), "" | "AXUnknown")
            && ax_string_attribute(window, "AXTitle") == "Xiaomi MiMo")
    }).collect::<Vec<_>>();
    let window = match candidates.as_slice() {
        [window] => CodexWindow { app: app.clone(), window: (*window).clone() },
        [] => return Err(mimo_error("window_missing")),
        _ => return Err(mimo_error("window_ambiguous")),
    };
    // Do not disturb an already active editor by raising the window again.
    check()?;
    if !application.isActive() { return Err(mimo_error("focus_changed")); }
    if !mimo_window_is_current(&window) || window.window.minimized().map(bool::from).unwrap_or(false) {
        let _ = window.window.set_attribute(&AXAttribute::new(&CFString::new("AXMinimized")), CFBoolean::false_value().into_CFType());
        let _ = window.window.raise();
    }
    let deadline = Instant::now() + AGENT_FRONTMOST_TIMEOUT;
    while !mimo_window_is_current(&window) {
        check()?;
        if Instant::now() >= deadline { return Err(mimo_error("activation_failed")); }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
    let focus = || ax_element_attribute(&app, "AXFocusedUIElement");
    let initial_focus = focus();
    let mut refreshed = false;
    let (composer, resolved_focus) = mimo_voice_target::capture_when_ready(|| {
        let mut candidates = mimo_composer_candidates(&window, &current)?;
        if !mimo_window_is_current(&window) { return Err(mimo_error("focus_changed")); }
        if candidates.is_empty() && !refreshed {
            refreshed = true;
            let _ = enable_agent_accessibility(&app);
        }
        // Choose without trusting focus. Activation can finish asynchronously
        // while we enumerate AX nodes, including when the browser had focus.
        let index = composer_page::choose_mimo(&candidates).map_err(mimo_error)?;
        let editor = candidates.swap_remove(index).1;
        let now = focus();
        mimo_voice_target::editor_focused(initial_focus.as_ref(), now.as_ref(), &editor).map_err(mimo_error)?;
        Ok((editor, now))
    }, || current() && mimo_window_is_current(&window),
        || thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY))
        .map_err(|error| if current() { error } else { mimo_error("prepare_cancelled") })?;
    let original = current_electron_raw_value(&composer)?;
    check()?;
    if !mimo_window_is_current(&window) { return Err(mimo_error("focus_changed")); }
    let already_focused = mimo_voice_target::editor_focused(
        resolved_focus.as_ref(), focus().as_ref(), &composer,
    ).map_err(mimo_error)?;
    if !already_focused {
        composer.set_attribute(&AXAttribute::focused(), CFBoolean::true_value())
            .map_err(|_| mimo_error("caret_unconfirmed"))?;
    }
    let deadline = Instant::now() + CARET_READBACK_TIMEOUT;
    loop {
        check()?;
        if !mimo_window_is_current(&window) { return Err(mimo_error("focus_changed")); }
        if current_electron_raw_value(&composer)? != original { return Err(mimo_error("draft_changed")); }
        let focused = focus();
        if focused.as_ref() == Some(&composer) { break; }
        if already_focused || focused != resolved_focus { return Err(mimo_error("focus_changed")); }
        if Instant::now() >= deadline { return Err(mimo_error("caret_unconfirmed")); }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
    check()?;
    let mut target = capture_focused_text_target_unchecked()?;
    if target.pid != pid || target.element_hash != unsafe { CFHash(composer.as_CFTypeRef()) } as usize {
        return Err(mimo_error("focus_changed"));
    }
    if composer_page::mimo_editor(&composer).is_none() {
        return Err(mimo_error("focus_changed"));
    }
    target.desktop_draft = Some(original);
    Ok(target)
}

// Preserve the old public entry point for callers; preparation now scopes the
// target to MiMo Desktop (or an explicitly identified CLI terminal).
#[allow(dead_code)]
pub(super) fn capture_focused_text_target() -> Result<FocusedTextTarget, String> {
    prepare_mimo_text_target(|| true)
}

fn checked_mimo_focus(captured: &FocusedTextTarget, app: &AXUIElement) -> Result<AXUIElement, String> {
    let current = capture_focused_text_target_unchecked()?;
    if !focused_text_target_matches(captured, &current) { return Err(mimo_error("focus_changed")); }
    let editor = ax_element_attribute(app, "AXFocusedUIElement").ok_or_else(|| mimo_error("focus_changed"))?;
    let window = ax_element_attribute(&editor, "AXWindow").ok_or_else(|| mimo_error("focus_changed"))?;
    let scope = CodexWindow { app: app.clone(), window };
    if ax_element_hash(&editor) != captured.element_hash
        || Some(ax_element_hash(&scope.window)) != captured.window_hash
        || !element_is_enabled(&editor) || !composer_is_visible(&editor, &scope)
        || composer_page::mimo_editor(&editor).is_none()
        || !mimo_window_is_current(&scope)
        || ax_element_attribute(app, "AXFocusedUIElement").as_ref() != Some(&editor) {
        return Err(mimo_error("focus_changed"));
    }
    Ok(editor)
}

fn mimo_desktop_append(captured: &FocusedTextTarget, text: &str, original: &str) -> Result<(), String> {
    let app = AXUIElement::application(captured.pid);
    let assert_target = || -> Result<AXUIElement, String> {
        let composer = checked_mimo_focus(captured, &app)?;
        if current_electron_raw_value(&composer)? != original { return Err(mimo_error("draft_changed")); }
        Ok(composer)
    };
    let composer = assert_target()?;
    let end = isize::try_from(original.encode_utf16().count()).map_err(|_| mimo_error("caret_unconfirmed"))?;
    let range = CFRange::init(end, 0);
    let ptr = unsafe { AXValueCreate(kAXValueTypeCFRange, &range as *const CFRange as *const c_void) };
    if ptr.is_null() { return Err(mimo_error("caret_unconfirmed")); }
    let value = unsafe { CFType::wrap_under_create_rule(ptr as _) };
    composer.set_attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange")), value)
        .map_err(|_| mimo_error("caret_unconfirmed"))?;
    let deadline = Instant::now() + CARET_READBACK_TIMEOUT;
    loop {
        let composer = assert_target()?;
        if mimo_voice_target::append_guard(true, original, &current_electron_raw_value(&composer)?, current_composer_selection(&composer)) { break; }
        if Instant::now() >= deadline { return Err(mimo_error("caret_unconfirmed")); }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
    let mut snapshot = PasteboardSnapshot::capture()?;
    let result = (|| {
        snapshot.set_text(text)?;
        snapshot.verify_written()?;
        let composer = assert_target()?;
        if !mimo_voice_target::append_guard(true, original, &current_electron_raw_value(&composer)?, current_composer_selection(&composer)) {
            return Err(mimo_error("caret_unconfirmed"));
        }
        // Reuse the existing private PID-addressed key primitive. Never emit
        // a global HID paste when a Desktop target has been selected.
        post_workbuddy_key(&app, MAC_KEYCODE_V, CGEventFlags::CGEventFlagCommand)
            .map_err(|_| mimo_error("input_event_failed"))?;
        let expected = format!("{original}{text}");
        let deadline = Instant::now() + COMPOSER_READBACK_TIMEOUT;
        loop {
            let current = capture_focused_text_target_unchecked()?;
            if !focused_text_target_matches(captured, &current) { return Err(mimo_error("focus_changed")); }
            if current_electron_raw_value(&composer)? == expected { return Ok(()); }
            if Instant::now() >= deadline { return Err(mimo_error("write_unconfirmed")); }
            thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY); // Read-only, never replay paste.
        }
    })();
    snapshot.restore();
    result
}

pub(super) fn insert_at_focused_text_target(
    captured: &FocusedTextTarget,
    text: &str,
) -> Result<(), String> {
    ensure_accessibility_permission()?;
    if let Some(original) = captured.desktop_draft.as_deref() {
        return mimo_desktop_append(captured, text, original);
    }
    let current = capture_focused_text_target_unchecked()?;
    if !focused_text_target_matches(captured, &current) {
        return Err(
            "MiMo Desktop / MiMoCode 录音期间前台窗口或文本光标已变化，本次语音未写入；请将光标停在 MiMo Desktop 输入框或 MiMoCode 终端输入位置后重试"
                .to_string(),
        );
    }
    let mut snapshot = PasteboardSnapshot::capture()?;
    let current = match capture_focused_text_target_unchecked() {
        Ok(current) => current,
        Err(error) => {
            snapshot.restore();
            return Err(error);
        }
    };
    if !focused_text_target_matches(captured, &current) {
        snapshot.restore();
        return Err(
            "MiMo Desktop / MiMoCode 备份剪贴板期间前台窗口或文本光标已变化，本次语音未写入；请将光标停在 MiMo Desktop 输入框或 MiMoCode 终端输入位置后重试"
                .to_string(),
        );
    }
    let result: Result<(), String> = (|| {
        paste_focused_text(&mut snapshot, text)?;
        Ok(())
    })();
    snapshot.restore();
    result.map_err(|error| {
        if error.starts_with("MiMo ") {
            error
        } else {
            format!("MiMo Desktop / MiMoCode 当前光标输入失败: {error}")
        }
    })
}

pub(super) fn submit_at_focused_text_target(captured: &FocusedTextTarget) -> Result<(), String> {
    ensure_accessibility_permission()?;
    if captured.desktop_draft.is_some() {
        let app = AXUIElement::application(captured.pid);
        checked_mimo_focus(captured, &app)?;
        return post_workbuddy_key(&app, KeyCode::RETURN, CGEventFlags::CGEventFlagNull)
            .map_err(|_| mimo_error("input_event_failed"));
    }
    let current = capture_focused_text_target_unchecked()?;
    if !focused_text_target_matches(captured, &current) {
        return Err("MiMo Desktop / MiMoCode 语音草稿写入后前台窗口或文本光标已变化，未执行确认键".to_string());
    }
    post_keyboard_event(KeyCode::RETURN, CGEventFlags::CGEventFlagNull)
        .map_err(|error| format!("MiMo Desktop / MiMoCode 确认键发送失败: {error}"))
}

fn ax_point_attribute(element: &AXUIElement, name: &str) -> Option<CGPoint> {
    let attribute = AXAttribute::new(&CFString::new(name));
    let value: CFType = element.attribute(&attribute).ok()?;
    if value.type_of() != unsafe { AXValueGetTypeID() } {
        return None;
    }
    let value = value.as_CFTypeRef() as AXValueRef;
    if unsafe { AXValueGetType(value) } != kAXValueTypeCGPoint {
        return None;
    }
    let mut point = CGPoint::default();
    unsafe {
        AXValueGetValue(
            value,
            kAXValueTypeCGPoint,
            &mut point as *mut CGPoint as *mut c_void,
        )
    }
    .then_some(point)
}

fn ax_size_attribute(element: &AXUIElement, name: &str) -> Option<CGSize> {
    let attribute = AXAttribute::new(&CFString::new(name));
    let value: CFType = element.attribute(&attribute).ok()?;
    if value.type_of() != unsafe { AXValueGetTypeID() } {
        return None;
    }
    let value = value.as_CFTypeRef() as AXValueRef;
    if unsafe { AXValueGetType(value) } != kAXValueTypeCGSize {
        return None;
    }
    let mut size = CGSize::default();
    unsafe {
        AXValueGetValue(
            value,
            kAXValueTypeCGSize,
            &mut size as *mut CGSize as *mut c_void,
        )
    }
    .then_some(size)
}

fn thread_deeplink(session_id: &str) -> Result<String, String> {
    let session_id = session_id.trim();
    if session_id.is_empty()
        || session_id.len() > 512
        || !session_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err("当前 ChatGPT（Codex）会话没有可用的精确 task ID".to_string());
    }
    Ok(format!("codex://threads/{session_id}"))
}

fn session_deeplink(
    agent: MacosAgent,
    session_id: &str,
    requested_deep_link: &str,
) -> Result<String, String> {
    if agent == MacosAgent::Codex {
        return thread_deeplink(session_id);
    }
    if agent.current_electron() {
        return Err("请在目标客户端 中打开目标对话；不使用未验证的会话深链".into());
    }
    let requested_deep_link = requested_deep_link.trim();
    if requested_deep_link.starts_with("claude://code/")
        || requested_deep_link.starts_with("claude://resume?session=")
    {
        Ok(requested_deep_link.to_string())
    } else {
        Err("当前 Claude 会话没有可用的精确 Code session 深链".to_string())
    }
}

fn focus_session_deeplink(
    agent: MacosAgent,
    session_id: &str,
    requested_deep_link: &str,
) -> Result<(), String> {
    ensure_accessibility_permission()?;
    let deeplink = session_deeplink(agent, session_id, requested_deep_link)?;
    let status = crate::command_for_host("open")
        .arg(&deeplink)
        .status()
        .map_err(|error| format!("无法打开 {} 会话深链: {error}", agent.label()))?;
    if !status.success() {
        return Err(format!("{} 会话深链打开失败: {status}", agent.label()));
    }
    // LaunchServices delivers the route but does not guarantee that the
    // receiving app becomes frontmost. Pet Manager must explicitly activate
    // and raise Codex before posting any global keyboard events, otherwise the
    // safety probe can read Pet Manager's own page and reject a valid composer.
    thread::sleep(Duration::from_millis(150));
    focus_agent_front_window(agent)?;
    thread::sleep(DEEPLINK_FOCUS_DELAY);
    Ok(())
}

#[derive(Clone, Debug)]
struct ClaudeDesktopFocusMarker {
    path: PathBuf,
    last_focused_at: u64,
    modified_at: Option<SystemTime>,
}

#[derive(Clone, Debug)]
struct ClaudeDesktopFocusSnapshot {
    target: Option<ClaudeDesktopFocusMarker>,
    target_is_latest: bool,
}

fn claude_desktop_sessions_root() -> Option<PathBuf> {
    if let Some(configured) = std::env::var_os("CLAUDE_DESKTOP_SESSIONS_DIR") {
        let configured = PathBuf::from(configured);
        if !configured.as_os_str().is_empty() {
            return Some(configured);
        }
    }
    std::env::var_os("HOME").map(|home| {
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("Claude")
            .join("claude-code-sessions")
    })
}

fn claude_metadata_timestamp(value: Option<&serde_json::Value>) -> u64 {
    value
        .and_then(|value| {
            value
                .as_u64()
                .or_else(|| value.as_f64().map(|number| number.max(0.0) as u64))
        })
        .unwrap_or_default()
}

fn claude_desktop_focus_snapshot_from_root(
    root: &std::path::Path,
    session_id: &str,
) -> ClaudeDesktopFocusSnapshot {
    let session_id = session_id.trim();
    if session_id.is_empty() {
        return ClaudeDesktopFocusSnapshot {
            target: None,
            target_is_latest: false,
        };
    }
    let mut target = None;
    let mut newest_last_focused_at = 0_u64;
    let mut pending = vec![(root.to_path_buf(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        let Ok(entries) = fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_dir() {
                if depth < MAX_CLAUDE_SESSION_METADATA_DEPTH {
                    pending.push((path, depth + 1));
                }
                continue;
            }
            let file_name = entry.file_name();
            let file_name = file_name.to_string_lossy();
            if !file_type.is_file()
                || !file_name.starts_with("local_")
                || !file_name.ends_with(".json")
            {
                continue;
            }
            let Ok(metadata) = fs::metadata(&path) else {
                continue;
            };
            if metadata.len() > MAX_CLAUDE_SESSION_METADATA_BYTES {
                continue;
            }
            let Some(value) = fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            else {
                continue;
            };
            if value
                .get("isArchived")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                continue;
            }
            let last_focused_at = claude_metadata_timestamp(value.get("lastFocusedAt"));
            newest_last_focused_at = newest_last_focused_at.max(last_focused_at);
            let file_session_id = file_name
                .strip_prefix("local_")
                .and_then(|value| value.strip_suffix(".json"))
                .unwrap_or_default();
            let cli_session_id = value
                .get("cliSessionId")
                .or_else(|| value.get("cli_session_id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .trim();
            let raw_desktop_session_id = value
                .get("sessionId")
                .or_else(|| value.get("session_id"))
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .trim();
            let desktop_session_id = raw_desktop_session_id
                .strip_prefix("local_")
                .unwrap_or(raw_desktop_session_id);
            if !file_session_id.eq_ignore_ascii_case(session_id)
                && !cli_session_id.eq_ignore_ascii_case(session_id)
                && !desktop_session_id.eq_ignore_ascii_case(session_id)
            {
                continue;
            }
            let candidate = ClaudeDesktopFocusMarker {
                path,
                last_focused_at,
                modified_at: metadata.modified().ok(),
            };
            let replace = target
                .as_ref()
                .is_none_or(|current: &ClaudeDesktopFocusMarker| {
                    candidate.last_focused_at > current.last_focused_at
                        || (candidate.last_focused_at == current.last_focused_at
                            && candidate.modified_at > current.modified_at)
                });
            if replace {
                target = Some(candidate);
            }
        }
    }
    let target_is_latest = target.as_ref().is_some_and(|target| {
        target.last_focused_at > 0 && target.last_focused_at == newest_last_focused_at
    });
    ClaudeDesktopFocusSnapshot {
        target,
        target_is_latest,
    }
}

fn claude_desktop_focus_snapshot(session_id: &str) -> ClaudeDesktopFocusSnapshot {
    claude_desktop_sessions_root()
        .map(|root| claude_desktop_focus_snapshot_from_root(&root, session_id))
        .unwrap_or(ClaudeDesktopFocusSnapshot {
            target: None,
            target_is_latest: false,
        })
}

fn claude_focus_marker_advanced(
    before: Option<&ClaudeDesktopFocusMarker>,
    after: &ClaudeDesktopFocusMarker,
) -> bool {
    let Some(before) = before else {
        return true;
    };
    before.path != after.path
        || after.last_focused_at > before.last_focused_at
        || after.modified_at > before.modified_at
}

fn claude_focus_snapshot_confirms_session(
    before: &ClaudeDesktopFocusSnapshot,
    after: &ClaudeDesktopFocusSnapshot,
) -> bool {
    after.target.as_ref().is_some_and(|after_marker| {
        claude_focus_marker_advanced(before.target.as_ref(), after_marker)
    }) || (before.target.is_some() && before.target_is_latest && after.target_is_latest)
}

fn claude_session_is_latest_focused(session_id: &str) -> bool {
    claude_desktop_focus_snapshot(session_id).target_is_latest
}

fn cf_string(result: Result<CFString, accessibility::Error>) -> Option<String> {
    result.ok().map(|value| value.to_string())
}

fn element_value(element: &AXUIElement) -> String {
    element
        .value()
        .ok()
        .and_then(|value| value.downcast::<CFString>())
        .map(|value| value.to_string())
        .unwrap_or_default()
}

fn element_role(element: &AXUIElement) -> String {
    cf_string(element.role()).unwrap_or_default()
}

fn element_labels(element: &AXUIElement) -> Vec<String> {
    let mut labels = Vec::new();
    for value in [
        cf_string(element.title()),
        cf_string(element.description()),
        cf_string(element.help()),
        cf_string(element.placeholder_value()),
        Some(element_value(element)),
    ]
    .into_iter()
    .flatten()
    {
        let normalized = normalize_text(&value);
        if !normalized.is_empty() && !labels.iter().any(|label| label == &normalized) {
            labels.push(normalized);
        }
    }
    labels
}

fn element_has_exact_label(element: &AXUIElement, expected: &str) -> bool {
    let expected = normalize_text(expected);
    !expected.is_empty()
        && element_labels(element)
            .iter()
            .any(|label| label.eq_ignore_ascii_case(&expected))
}

fn element_label_contains(element: &AXUIElement, needles: &[&str]) -> bool {
    element_labels(element).iter().any(|label| {
        let label = label.to_lowercase();
        needles.iter().any(|needle| label.contains(needle))
    })
}

fn element_is_enabled(element: &AXUIElement) -> bool {
    element.enabled().map(bool::from).unwrap_or(true)
}

fn element_supports_action(element: &AXUIElement, action: &str) -> bool {
    element
        .action_names()
        .map(|actions| {
            actions
                .into_iter()
                .any(|candidate| candidate.to_string() == action)
        })
        .unwrap_or(false)
}

fn element_supports_press(element: &AXUIElement) -> bool {
    element_supports_action(element, "AXPress")
}

fn element_array_attribute(element: &AXUIElement, name: &str) -> Vec<AXUIElement> {
    let attribute = AXAttribute::new(&CFString::new(name));
    element
        .attribute(&attribute)
        .ok()
        .and_then(|value: CFType| value.downcast::<CFArray>())
        .map(|values| {
            values
                .get_all_values()
                .into_iter()
                .filter(|value| !value.is_null())
                .map(|value| unsafe { AXUIElement::wrap_under_get_rule(value as AXUIElementRef) })
                .collect()
        })
        .unwrap_or_default()
}

struct HashBucketSet<T> {
    buckets: HashMap<usize, Vec<T>>,
}

impl<T: PartialEq> HashBucketSet<T> {
    fn new() -> Self {
        Self {
            buckets: HashMap::new(),
        }
    }

    fn insert(&mut self, hash: usize, item: T) -> bool {
        let bucket = self.buckets.entry(hash).or_default();
        if bucket.iter().any(|existing| existing == &item) {
            return false;
        }
        bucket.push(item);
        true
    }
}

fn ax_element_hash(element: &AXUIElement) -> usize {
    unsafe { CFHash(element.as_CFTypeRef()) as usize }
}

fn walk_elements(
    root: &AXUIElement,
    mut visit: impl FnMut(&AXUIElement) -> bool,
) -> Vec<AXUIElement> {
    let mut matches = Vec::new();
    let mut stack = vec![(root.clone(), 0usize)];
    let mut seen = HashBucketSet::<AXUIElement>::new();
    let mut visited = 0usize;
    while let Some((element, depth)) = stack.pop() {
        if !seen.insert(ax_element_hash(&element), element.clone()) {
            continue;
        }
        visited += 1;
        if visit(&element) {
            matches.push(element.clone());
        }
        if visited >= MAX_TREE_ELEMENTS || depth >= MAX_TREE_DEPTH {
            continue;
        }
        let mut children = Vec::new();
        let mut child_seen = HashBucketSet::<AXUIElement>::new();
        let mut push_child = |child: AXUIElement| {
            if child_seen.insert(ax_element_hash(&child), child.clone()) {
                children.push(child);
            }
        };
        for candidates in [
            element.children().ok(),
            element.visible_children().ok(),
            element.selected_children().ok(),
        ]
        .into_iter()
        .flatten()
        {
            for child in candidates.iter().map(|child| child.clone()) {
                push_child(child);
            }
        }
        for attribute in ["AXChildrenInNavigationOrder", "AXRows"] {
            for child in element_array_attribute(&element, attribute) {
                push_child(child);
            }
        }
        if let Ok(contents) = element.contents() {
            push_child(contents);
        }
        children.reverse();
        stack.extend(children.into_iter().map(|child| (child, depth + 1)));
    }
    matches
}

/// Window ownership for desktop editors. DoubaoWork 2.39 (Chromium 147) returns a dead
/// AXWindow (no role, no frame) for every web element, so the strict AXWindow equality
/// found 0 editors. A real, different window still rejects the element; an invalid one
/// falls back to proving the parent chain reaches this exact window.
fn element_in_window(element: &AXUIElement, window: &AXUIElement) -> bool {
    match ax_element_attribute(element, "AXWindow") {
        Some(owner) if &owner == window => true,
        Some(owner) if !element_role(&owner).is_empty() => false,
        _ => {
            let mut current = element.clone();
            for _ in 0..MAX_TREE_DEPTH {
                let Ok(parent) = current.parent() else { return false; };
                if &parent == window { return true; }
                if parent == current { return false; }
                current = parent;
            }
            false
        }
    }
}

fn ancestors(element: &AXUIElement) -> Vec<AXUIElement> {
    let mut result = Vec::new();
    let mut current = element.clone();
    for _ in 0..MAX_ANCESTOR_DEPTH {
        let Ok(parent) = current.parent() else {
            break;
        };
        if result.iter().any(|existing| existing == &parent) {
            break;
        }
        result.push(parent.clone());
        current = parent;
    }
    result
}

fn nearest_pressable(element: &AXUIElement) -> Option<AXUIElement> {
    if element_supports_press(element) {
        return Some(element.clone());
    }
    ancestors(element).into_iter().find(element_supports_press)
}

fn ancestor_has_exact_label(element: &AXUIElement, expected: &str) -> bool {
    ancestors(element)
        .iter()
        .any(|ancestor| element_has_exact_label(ancestor, expected))
}

fn pgrep_exact(process_name: &str) -> Vec<i32> {
    let output = crate::command_for_host("pgrep")
        .args(["-x", process_name])
        .output();
    let Ok(output) = output else {
        return Vec::new();
    };
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<i32>().ok())
        .collect()
}

fn agent_application_pids(agent: MacosAgent) -> Vec<i32> {
    let mut pids = Vec::new();
    for bundle_identifier in agent_bundle_identifiers(agent) {
        let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str(bundle_identifier),
        );
        for application in applications.iter() {
            let pid = application.processIdentifier();
            if pid > 0 && !pids.contains(&pid) {
                pids.push(pid);
            }
        }
    }
    if pids.is_empty() && !matches!(agent, MacosAgent::MiniMax | MacosAgent::Orca) {
        for process_name in agent_application_names(agent) {
            for pid in pgrep_exact(process_name) {
                // A name alone cannot authorize a WorkBuddy draft or wake.
                if agent == MacosAgent::WorkBuddy && !NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
                    .is_some_and(|app| !app.isTerminated() && app.bundleIdentifier().is_some_and(|id| {
                        agent_bundle_identifiers(agent).contains(&id.to_string().as_str())
                    })) {
                    continue;
                }
                if !pids.contains(&pid) {
                    pids.push(pid);
                }
            }
        }
    }
    pids
}

fn primed_agent_application_pids() -> &'static Mutex<HashSet<i32>> {
    static PRIMED_PIDS: OnceLock<Mutex<HashSet<i32>>> = OnceLock::new();
    PRIMED_PIDS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn record_agent_accessibility_primed(primed_pids: &mut HashSet<i32>, pid: i32, succeeded: bool) {
    if succeeded {
        primed_pids.insert(pid);
    }
}

fn enable_agent_accessibility(app: &AXUIElement) -> bool {
    let manual_accessibility = AXAttribute::new(&CFString::new("AXManualAccessibility"));
    let manual = app.set_attribute(&manual_accessibility, CFBoolean::true_value().into_CFType());
    let enhanced_accessibility = AXAttribute::new(&CFString::new("AXEnhancedUserInterface"));
    let enhanced = app.set_attribute(
        &enhanced_accessibility,
        CFBoolean::true_value().into_CFType(),
    );
    manual.is_ok() || enhanced.is_ok()
}

fn prime_agent_accessibility_once(app: &AXUIElement, pid: i32) -> bool {
    let mut primed_pids = primed_agent_application_pids()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if primed_pids.contains(&pid) {
        return false;
    }
    // A background/cold Electron process can reject the opt-in. Never cache
    // that failure as success for the lifetime of the process.
    let succeeded = enable_agent_accessibility(app);
    record_agent_accessibility_primed(&mut primed_pids, pid, succeeded);
    succeeded
}

fn should_recover_workbuddy_tree(agent: MacosAgent, count: usize, attempted: bool) -> bool {
    agent.current_electron() && count == 0 && !attempted
}

fn wait_for_agent_windows(app: &AXUIElement) -> bool {
    let deadline = Instant::now() + ACCESSIBILITY_TREE_READY_TIMEOUT;
    loop {
        if matches!(app.windows(), Ok(windows) if windows.iter().next().is_some()) {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
}

fn agent_applications(agent: MacosAgent) -> Result<Vec<AXUIElement>, String> {
    ensure_accessibility_permission()?;
    let pids = agent_application_pids(agent);
    if pids.is_empty() {
        return Err(format!("未找到正在运行的 {} macOS 应用", agent.label()));
    }
    let mut apps = Vec::new();
    for pid in pids {
        let app = AXUIElement::application(pid);
        let _ = app.set_messaging_timeout(1.5);
        prime_agent_accessibility_once(&app, pid);
        if wait_for_agent_windows(&app) {
            apps.push(app);
        }
    }
    if apps.is_empty() {
        Err(format!(
            "{} 已运行，但 macOS 辅助功能无法读取其窗口",
            agent.label()
        ))
    } else {
        Ok(apps)
    }
}

fn agent_windows(agent: MacosAgent) -> Result<Vec<CodexWindow>, String> {
    let mut result = Vec::new();
    for app in agent_applications(agent)? {
        let windows = app
            .windows()
            .map_err(|error| format!("读取 {} macOS 窗口失败: {error}", agent.label()))?;
        for window in windows.iter().map(|window| window.clone()) {
            result.push(CodexWindow {
                app: app.clone(),
                window,
            });
        }
    }
    if result.is_empty() {
        Err(format!("未找到可见的 {} macOS 窗口", agent.label()))
    } else {
        Ok(result)
    }
}

fn is_agent_primary_window_title(agent: MacosAgent, title: &str) -> bool {
    let title = normalize_text(title).to_lowercase();
    match agent {
        MacosAgent::Codex => matches!(title.as_str(), "codex" | "chatgpt"),
        MacosAgent::Claude => title == "claude",
        MacosAgent::WorkBuddy => agent_application_names(agent).iter().any(|name| title.eq_ignore_ascii_case(name)),
        MacosAgent::DeepSeekHarness => title == "deepseek harness",
        MacosAgent::DoubaoWork => matches!(title.as_str(), "豆包工作" | "doubaowork"),
        MacosAgent::Orca => title == "orca" || title.ends_with(" — orca") || title.ends_with(" - orca"),
        MacosAgent::MiniMax => matches!(title.as_str(), "minimax code" | "minimax agent")
            || [" - minimax code", " — minimax code", " - minimax agent", " — minimax agent"]
                .iter().any(|suffix| title.ends_with(*suffix)),
        MacosAgent::QianwenWork => matches!(title.as_str(), "千问办公" | "qwenworkcn" | "qwenwork")
            || title.ends_with(" - 千问办公")
            || title.ends_with(" — 千问办公")
            || title.ends_with(" - qwenworkcn")
            || title.ends_with(" - qwenwork"),
        MacosAgent::Trae => matches!(title.as_str(), "trae" | "trae cn"),
        MacosAgent::Qoder => {
            matches!(title.as_str(), "qoder cn" | "qoder" | "qoder cn canary" | "qoder canary")
                || title.ends_with("— qoder cn")
                || title.ends_with("- qoder cn")
                || title.ends_with("— qoder")
                || title.ends_with("- qoder")
        }
        MacosAgent::Antigravity => {
            title == "antigravity"
                || title.ends_with("— antigravity")
                || title.ends_with("- antigravity")
        }
        MacosAgent::MimoDesktop => title == "xiaomi mimo",
    }
}

fn window_area(window: &AXUIElement) -> f64 {
    ax_size_attribute(window, "AXSize")
        .map(|size| size.width.max(0.0) * size.height.max(0.0))
        .unwrap_or_default()
}

fn primary_agent_window(agent: MacosAgent) -> Result<CodexWindow, String> {
    let windows = agent_windows(agent)?;
    if agent == MacosAgent::WorkBuddy {
        let window = &windows[workbuddy_window_index(&windows)?];
        // Keep the existing product-title requirement for editor lookup.
        // A restored Electron window can briefly have no title during wake.
        if !cf_string(window.window.title()).is_some_and(|title| is_agent_primary_window_title(agent, &title)) {
            return Err("WorkBuddy 对话主窗口尚未就绪".into());
        }
        return Ok(window.clone());
    }
    if agent == MacosAgent::MiniMax {
        return minimax_window(&windows);
    }
    if matches!(agent, MacosAgent::Trae | MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::Qoder | MacosAgent::Orca) {
        let metadata = windows.iter().map(|w| (
            ax_string_attribute(&w.window, "AXSubrole"), task_window_is_blocked(&w.window)
        )).collect::<Vec<_>>();
        let index = current_task_window_index(&metadata)
            .map_err(|_| format!("请在 {} 保留一个可见的对话窗口，关闭弹窗后重试。", agent.label()))?;
        return Ok(windows[index].clone());
    }
    if agent == MacosAgent::Codex {
        let metadata = windows.iter().map(|target| (
            cf_string(target.window.title())
                .is_some_and(|title| is_agent_primary_window_title(agent, &title)),
            ax_string_attribute(&target.window, "AXSubrole"),
            task_window_is_blocked(&target.window),
        )).collect::<Vec<_>>();
        let index = codex_primary_window_index(&metadata).map_err(|reason| match reason {
            "DESKTOP_TASK_MODAL_OPEN" => "ChatGPT（Codex）存在模态弹窗，请先处理弹窗后重试".to_string(),
            "DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS" => "检测到多个 ChatGPT（Codex）主窗口，请保留目标主窗口后重试；尚未写入或发送文字".to_string(),
            _ => "ChatGPT（Codex）窗口可访问，但没有可确认的对话主窗口；请打开目标对话后重试".to_string(),
        })?;
        return Ok(windows[index].clone());
    }
    let preferred = windows
        .iter()
        .filter(|target| {
            cf_string(target.window.title())
                .is_some_and(|title| is_agent_primary_window_title(agent, &title))
        })
        .cloned()
        .collect::<Vec<_>>();
    let candidates = if preferred.is_empty()
        && matches!(agent, MacosAgent::Claude | MacosAgent::Antigravity)
    {
        windows
    } else {
        preferred
    };
    if agent.current_electron() && candidates.len() != 1 {
        return Err("请保留一个 WorkBuddy 主窗口并打开目标对话，再重新开始语音输入".into());
    }
    candidates
        .into_iter()
        // Recent Codex builds can expose a small utility surface titled
        // "Codex" alongside the full "ChatGPT" primary window. Selecting the
        // first title match raises the utility surface and makes every
        // composer candidate invalid, so prefer the largest exact-title
        // window instead.
        .max_by(|left, right| window_area(&left.window).total_cmp(&window_area(&right.window)))
        .ok_or_else(|| format!("未找到 {} macOS 主窗口", agent.label()))
}

// The failed 0.1.138 path reached a nonempty AX window list, then discarded
// every window because none had an exact product-name title. A conversation
// title is not a window identity. Prefer a unique standard window, never a pet
// overlay, a modal, an editor in a utility dialog, or the largest arbitrary UI.
fn codex_primary_window_index(windows: &[(bool, String, bool)]) -> Result<usize, &'static str> {
    if windows.iter().any(|(_, _, blocked)| *blocked) {
        return Err("DESKTOP_TASK_MODAL_OPEN");
    }
    let standard = windows.iter().enumerate()
        .filter(|(_, (_, role, _))| role == "AXStandardWindow")
        .map(|(index, _)| index).collect::<Vec<_>>();
    match standard.as_slice() {
        [index] => return Ok(*index),
        [] => (),
        _ => return Err("DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS"),
    }
    // Some older AX implementations omit the subrole. Keep their exact-name
    // compatibility only when unique; explicit AXDialog/utility roles never
    // become conversation windows even if titled "Codex" or "ChatGPT".
    let legacy = windows.iter().enumerate()
        .filter(|(_, (exact, role, _))| *exact && matches!(role.as_str(), "" | "AXUnknown"))
        .map(|(index, _)| index).collect::<Vec<_>>();
    match legacy.as_slice() {
        [index] => Ok(*index),
        [] => Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"),
        _ => Err("DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS"),
    }
}

fn launch_agent_application(agent: MacosAgent) -> Result<(), String> {
    let mut errors = Vec::new();
    for bundle_identifier in agent_bundle_identifiers(agent) {
        match crate::command_for_host("open")
            .args(["-b", *bundle_identifier])
            .status()
        {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => errors.push(format!("{bundle_identifier}: {status}")),
            Err(error) => errors.push(format!("{bundle_identifier}: {error}")),
        }
    }
    if matches!(agent, MacosAgent::MiniMax | MacosAgent::Orca) {
        return Err(format!("未找到可启动的 {} 桌面客户端。", agent.label()));
    }
    for application_name in agent_application_names(agent) {
        match crate::command_for_host("open")
            .args(["-a", *application_name])
            .status()
        {
            Ok(status) if status.success() => return Ok(()),
            Ok(status) => errors.push(format!("{application_name}: {status}")),
            Err(error) => errors.push(format!("{application_name}: {error}")),
        }
    }
    Err(format!(
        "无法启动 {} macOS 应用: {}",
        agent.label(),
        errors.join("; ")
    ))
}

fn primary_or_launch_agent_window(agent: MacosAgent, current: &dyn Fn() -> bool) -> Result<CodexWindow, String> {
    ensure_accessibility_permission()?;
    if let Ok(target) = primary_agent_window(agent) {
        return Ok(target);
    }
    // A running app with an unrecognized/temporarily unavailable window is
    // not a missing app. Never relaunch it as a window-selection fallback.
    let launched = agent_application_pids(agent).is_empty();
    if launched { check_workbuddy_round(agent, current)?; launch_agent_application(agent)?; }

    let deadline = Instant::now() + AGENT_LAUNCH_WINDOW_TIMEOUT;
    loop {
        let error = match primary_agent_window(agent) {
            Ok(target) => return Ok(target),
            Err(error) => error,
        };
        if Instant::now() >= deadline {
            return Err(format!(
                "{} macOS {}: {error}",
                agent.label(),
                if launched { "应用启动后目标窗口尚未就绪" } else { "应用已运行，但目标窗口尚未就绪" },
            ));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

fn focus_agent_front_window(agent: MacosAgent) -> Result<(), String> {
    let target = primary_agent_window(agent)?;
    focus_window(&target)
}

fn active_title_matches(window: &AXUIElement, expected_title: &str) -> bool {
    if cf_string(window.title())
        .is_some_and(|title| normalize_text(&title).eq_ignore_ascii_case(expected_title))
    {
        return true;
    }
    walk_elements(window, |element| {
        if !element_has_exact_label(element, expected_title) {
            return false;
        }
        let role = element_role(element);
        role == "AXHeading"
            || ancestors(element)
                .iter()
                .any(|ancestor| element_role(ancestor) == "AXHeading")
            || nearest_pressable(element).is_none()
    })
    .into_iter()
    .next()
    .is_some()
}

fn focus_window(target: &CodexWindow) -> Result<(), String> {
    // Do not repeatedly unminimize/activate/raise an already focused Electron
    // window: ASR updates and readback must not churn its rendering/focus state.
    if ax_element_attribute(&AXUIElement::system_wide(), "AXFocusedApplication")
        .as_ref() == Some(&target.app)
        && ax_element_attribute(&target.app, "AXFocusedWindow").as_ref() == Some(&target.window)
    {
        return Ok(());
    }
    let minimized = AXAttribute::new(&CFString::new("AXMinimized"));
    let _ = target
        .window
        .set_attribute(&minimized, CFBoolean::false_value().into_CFType());
    let mut pid = 0;
    let pid_result = unsafe { AXUIElementGetPid(target.app.as_concrete_TypeRef(), &mut pid) };
    let running_application = (pid_result == kAXErrorSuccess && pid > 0)
        .then(|| NSRunningApplication::runningApplicationWithProcessIdentifier(pid))
        .flatten();
    if let Some(application) = running_application.as_ref() {
        if application.isHidden() {
            let _ = application.unhide();
        }
        let _ = application.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    }
    target
        .app
        .set_frontmost(CFBoolean::true_value())
        .map_err(|error| format!("Agent macOS 应用无法切到前台: {error}"))?;
    let _ = target.window.raise();
    let deadline = Instant::now() + AGENT_FRONTMOST_TIMEOUT;
    loop {
        let ax_frontmost =
            ax_element_attribute(&AXUIElement::system_wide(), "AXFocusedApplication")
                .is_some_and(|application| application == target.app);
        let appkit_frontmost = running_application
            .as_ref()
            .is_some_and(|application| application.isActive());
        if ax_frontmost || appkit_frontmost || (pid_result == kAXErrorSuccess && foreground_pid_is(pid)) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "{} macOS 应用已启动，但无法确认已切到前台",
                cf_string(target.window.title())
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| "Agent".to_string())
            ));
        }
        if let Some(application) = running_application.as_ref() {
            let _ =
                application.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        }
        let _ = target.app.set_frontmost(CFBoolean::true_value());
        let _ = target.window.raise();
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
}

fn show_sidebar(target: &CodexWindow) {
    let buttons = walk_elements(&target.window, |element| {
        element_role(element) == "AXButton"
            && element_is_enabled(element)
            && element_label_contains(
                element,
                &["show sidebar", "open sidebar", "显示边栏", "展开边栏"],
            )
            && element_supports_press(element)
    });
    if let Some(button) = buttons.first() {
        let _ = focus_window(target);
        let _ = button.press();
        thread::sleep(Duration::from_millis(120));
    }
}

fn find_session_rows(
    windows: &[CodexWindow],
    session_title: &str,
    workspace_label: &str,
) -> Vec<SessionRow> {
    let mut rows = Vec::new();
    for target in windows {
        for label in walk_elements(&target.window, |element| {
            element_has_exact_label(element, session_title)
        }) {
            let Some(pressable) = nearest_pressable(&label) else {
                continue;
            };
            if rows
                .iter()
                .any(|existing: &SessionRow| existing.target == pressable)
            {
                continue;
            }
            rows.push(SessionRow {
                app: target.app.clone(),
                window: target.window.clone(),
                target: pressable,
                workspace_matches: !workspace_label.is_empty()
                    && ancestor_has_exact_label(&label, workspace_label),
            });
        }
    }
    rows
}

fn press_unique_session_row(
    agent: MacosAgent,
    session_title: &str,
    workspace_label: &str,
) -> Result<(), String> {
    let session_title = normalize_text(session_title);
    if session_title.is_empty() {
        return Err(format!("当前 {} 会话没有可定位的标题", agent.label()));
    }
    let mut windows = agent_windows(agent)?;
    for target in &windows {
        show_sidebar(target);
    }
    windows = agent_windows(agent)?;
    let mut rows = find_session_rows(&windows, &session_title, workspace_label);
    if rows.len() > 1 && !workspace_label.is_empty() {
        rows.retain(|row| row.workspace_matches);
    }
    if rows.is_empty() {
        return Err(format!(
            "在 {} macOS 侧边栏中没有找到绑定会话",
            agent.label()
        ));
    }
    if rows.len() > 1 {
        return Err(format!(
            "{} macOS 侧边栏中有多个同名会话，无法安全定位",
            agent.label()
        ));
    }
    let row = rows.remove(0);
    let target = CodexWindow {
        app: row.app,
        window: row.window,
    };
    focus_window(&target)?;
    let scroll_to_visible = CFString::new("AXScrollToVisible");
    if element_supports_action(&row.target, "AXScrollToVisible") {
        let _ = row.target.perform_action(&scroll_to_visible);
        thread::sleep(Duration::from_millis(80));
    }
    row.target
        .press()
        .map_err(|error| format!("无法打开 {} macOS 会话: {error}", agent.label()))
}

pub(super) fn focus_session(
    agent: MacosAgent,
    deep_link: &str,
    session_id: &str,
    session_title: &str,
    workspace_label: &str,
) -> Result<(), String> {
    if !session_id.trim().is_empty() {
        let claude_focus_before =
            (agent == MacosAgent::Claude).then(|| claude_desktop_focus_snapshot(session_id));
        focus_session_deeplink(agent, session_id, deep_link)?;
        if agent != MacosAgent::Claude {
            return Ok(());
        }
        let claude_focus_before = claude_focus_before.unwrap_or(ClaudeDesktopFocusSnapshot {
            target: None,
            target_is_latest: false,
        });
        let session_title = normalize_text(session_title);
        let deadline = Instant::now() + SESSION_CONFIRM_TIMEOUT;
        while Instant::now() < deadline {
            let claude_focus_after = claude_desktop_focus_snapshot(session_id);
            if claude_focus_snapshot_confirms_session(&claude_focus_before, &claude_focus_after) {
                return Ok(());
            }
            if !session_title.is_empty()
                && agent_windows(agent)?
                    .iter()
                    .any(|target| active_title_matches(&target.window, &session_title))
            {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(50));
        }
        return Err("Claude macOS 深链已打开，但客户端没有确认目标 Code 会话".to_string());
    }
    let session_title = normalize_text(session_title);
    if session_title.is_empty() {
        return Err(format!("当前 {} 会话没有可定位的标题", agent.label()));
    }
    let windows = agent_windows(agent)?;
    if windows
        .iter()
        .any(|target| active_title_matches(&target.window, &session_title))
    {
        return Ok(());
    }
    press_unique_session_row(agent, &session_title, workspace_label)?;

    let deadline = Instant::now() + SESSION_CONFIRM_TIMEOUT;
    while Instant::now() < deadline {
        if agent_windows(agent)?
            .iter()
            .any(|candidate| active_title_matches(&candidate.window, &session_title))
        {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(format!("{} macOS 在切换后没有确认目标会话", agent.label()))
}

fn is_placeholder(value: &str) -> bool {
    let value = normalize_text(value).to_lowercase();
    matches!(
        value.as_str(),
        "随心输入"
            | "输入消息"
            | "message codex"
            | "ask anything"
            | "do anything"
            | "write your prompt to claude"
            | "type / for commands"
            | "write a message"
            | "write a message..."
    )
}

fn released_composer_labels_match(role: &str, labels: &[String]) -> bool {
    if role != "AXTextArea" && role != "AXTextField" {
        return false;
    }
    let labels = labels.iter().map(|label| label.to_lowercase())
        .collect::<Vec<_>>();
    let recognized = labels.iter().any(|label| {
        [
            "message codex",
            "ask anything",
            "do anything",
            "write your prompt to claude",
            "type / for commands",
            "write a message",
            "随心输入",
            "输入消息",
            "输入内容",
            "描述你的工作",
            "跟进任务",
        ]
        .iter()
        .any(|needle| label.contains(needle))
    });
    let search_field = labels
        .iter()
        .any(|label| label.contains("search") || label.contains("搜索"));
    recognized || (role == "AXTextArea" && !search_field)
}

fn is_composer_element(element: &AXUIElement) -> bool {
    // Draft contents are not control metadata: saying "search" must not make
    // the real composer disappear, nor may prompt words turn another field
    // into an editor. Keep the old policy only in the comparison diagnostic.
    let role = element_role(element);
    if role != "AXTextArea" && role != "AXTextField" { return false; }
    let readonly = element.attribute(&AXAttribute::new(&CFString::new("AXReadOnly")))
        .ok().and_then(|value: CFType| value.downcast::<CFBoolean>())
        .map(bool::from).unwrap_or(false);
    current_composer_metadata_matches(&role, &composer_metadata(element),
        &composer_dom_metadata(element), readonly)
}

fn composer_dom_metadata(element: &AXUIElement) -> Vec<String> {
    let mut result = vec![ax_string_attribute(element,"AXDOMIdentifier"),
        ax_string_attribute(element,"AXSubrole")];
    let value: Result<CFType,_> = element.attribute(&AXAttribute::new(&CFString::new("AXDOMClassList")));
    if let Ok(value) = value { result.extend(string_attribute_values(value)); }
    result
}

fn string_attribute_values(value: CFType) -> Vec<String> {
    if let Some(text) = value.downcast::<CFString>() { return vec![text.to_string()]; }
    let mut result = Vec::new();
    if let Some(values) = value.downcast::<CFArray>() {
        for raw in values.get_all_values().into_iter().take(64).filter(|raw| !raw.is_null()) {
            let value = unsafe { CFType::wrap_under_get_rule(raw) };
            if let Some(text) = value.downcast::<CFString>() { result.push(text.to_string()); }
        }
    }
    result
}

fn current_composer_metadata_matches(role: &str, labels: &[String], dom: &[String], readonly: bool) -> bool {
    if readonly { return false; }
    // Negative metadata wins even if a search control also says "ask anything".
    // Never classify from draft contents. DOM tokens are bounded control hints,
    // not a substring rule that would reject names such as "research-composer".
    let search = labels.iter().any(|label| {
        let label = label.to_lowercase(); label.contains("search") || label.contains("搜索")
    }) || dom.iter().any(|hint| hint.to_lowercase()
        .split(|c: char| !c.is_alphanumeric()).any(|token|
            matches!(token,"search"|"searchbox"|"searchfield"|"searchinput"|"axsearchfield")));
    !search && released_composer_labels_match(role, labels)
}

fn composer_metadata(element: &AXUIElement) -> Vec<String> {
    [cf_string(element.title()), cf_string(element.description()),
        cf_string(element.help()), cf_string(element.placeholder_value())]
        .into_iter().flatten().collect()
}

fn composer_geometry_visible(hidden: bool, bounds: Option<(i64,i64,i64,i64)>, window: Option<(i64,i64,i64,i64)>) -> bool {
    if hidden { return false; }
    let Some((x,y,w,h)) = bounds else { return true; };
    if w <= 0 || h <= 0 { return false; }
    let Some((wx,wy,ww,wh)) = window.filter(|(_,_,w,h)| *w > 0 && *h > 0) else { return true; };
    x < wx.saturating_add(ww) && y < wy.saturating_add(wh)
        && x.saturating_add(w) > wx && y.saturating_add(h) > wy
}

fn composer_is_visible(element: &AXUIElement, window: &CodexWindow) -> bool {
    let hidden = element.attribute(&AXAttribute::new(&CFString::new("AXHidden")))
        .ok().and_then(|value: CFType| value.downcast::<CFBoolean>())
        .map(bool::from).unwrap_or(false);
    // Unsupported visibility metadata stays unknown; never infer hidden just
    // because an AX provider omits a property or uses negative screen origins.
    composer_geometry_visible(hidden, rounded_bounds(element), rounded_bounds(&window.window))
}

fn focused_snapshot_eligible(agent: MacosAgent, owns_window: bool, enabled: bool, metadata_match: bool, visible: bool) -> bool {
    agent == MacosAgent::Codex && owns_window && enabled && metadata_match && visible
}

fn focused_codex_composer(agent: MacosAgent, window: &CodexWindow) -> Option<(AXUIElement, String)> {
    if agent != MacosAgent::Codex { return None; }
    let focus = ax_element_attribute(&window.app, "AXFocusedUIElement")?;
    if !focused_snapshot_eligible(agent,
        ax_element_attribute(&focus, "AXWindow").as_ref() == Some(&window.window),
        element_is_enabled(&focus), is_composer_element(&focus),
        composer_is_visible(&focus, window))
        || !composer_page::allows(agent, &focus) { return None; }
    let value = composer_value(&focus);
    // Pin only an unchanged focus snapshot. A scan of thousands of nodes is
    // not a prerequisite for honoring the user's explicitly selected editor.
    if ax_element_attribute(&window.app, "AXFocusedUIElement").as_ref() != Some(&focus) { return None; }
    Some((focus, value))
}

fn composer_value(element: &AXUIElement) -> String {
    normalize_element_composer_value(element, &element_value(element))
}

/// Every hint an editor can show while it is empty: its own placeholder / title /
/// description / help, plus placeholder-only static-text children. Real user-text
/// `AXStaticText` children inside contenteditable editors (such as Qoder's
/// `loop-rich-editor`, which writes `e.textContent = text`) must NEVER be treated
/// as hints when the editor reports positive character count.
fn child_is_placeholder_hint(child: &AXUIElement, parent_characters: Option<i64>) -> bool {
    if parent_characters == Some(0) {
        return true;
    }
    composer_dom_metadata(child)
        .iter()
        .any(|token| token.to_ascii_lowercase().contains("placeholder"))
}

fn element_hint_texts(element: &AXUIElement, characters: Option<i64>) -> Vec<String> {
    let mut hints: Vec<String> = [
        cf_string(element.title()),
        cf_string(element.description()),
        cf_string(element.help()),
        cf_string(element.placeholder_value()),
    ]
    .into_iter()
    .flatten()
    .map(|text| normalize_text(&text))
    .filter(|text| !text.is_empty())
    .collect();
    if let Ok(children) = element.children() {
        for child in children.iter().take(24) {
            if element_role(&child) != "AXStaticText" { continue; }
            if !child_is_placeholder_hint(&child, characters) { continue; }
            for text in [Some(element_value(&child)), cf_string(child.title()), cf_string(child.description())].into_iter().flatten() {
                let text = normalize_text(&text);
                if !text.is_empty() && !hints.contains(&text) { hints.push(text); }
            }
        }
    }
    hints
}

/// Chromium exposes an empty contenteditable paragraph (`<p><br></p>`) as a lone "\n",
/// and custom rich editors (such as Qoder's `loop-rich-editor`) insert a zero-width
/// caret sentinel ("\u{200b}") when empty. None of these is user draft text.
fn is_blank_editor_value(raw: &str) -> bool {
    let value = raw.trim_start_matches('\u{feff}');
    !value.is_empty() && value.chars().all(|c| matches!(c, '\n' | '\r' | '\u{feff}' | '\u{200b}'))
}

fn normalize_rich_editor_readback(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\u{feff}', "")
        .replace('\u{200b}', "")
        .replace('\u{a0}', " ")
}

fn desktop_rich_editor_value_matches(agent: MacosAgent, actual: &str, expected: &str) -> bool {
    if actual == expected {
        return true;
    }
    if !matches!(
        agent,
        MacosAgent::WorkBuddy
            | MacosAgent::DoubaoWork
            | MacosAgent::QianwenWork
            | MacosAgent::MiniMax
            | MacosAgent::Trae
            | MacosAgent::Qoder
    ) {
        return false;
    }
    let actual_norm = normalize_rich_editor_readback(actual);
    let expected_norm = normalize_rich_editor_readback(expected);
    if actual_norm == expected_norm {
        return true;
    }
    // Chromium block contenteditable editors (e.g. ProseMirror/TipTap `<p>text</p>`)
    // commonly expose a single structural trailing '\n' in AXValue even after pasting
    // single-line plain text without a trailing newline.
    actual_norm.strip_suffix('\n') == Some(expected_norm.as_str())
}

fn normalize_element_composer_value(element: &AXUIElement, raw: &str) -> String {
    if is_blank_editor_value(raw) {
        return String::new();
    }
    let cleaned_raw = raw.replace('\u{200b}', "");
    let raw = cleaned_raw.as_str();
    let placeholder = cf_string(element.placeholder_value());
    let characters = element.attribute(&AXAttribute::new(&CFString::new("AXNumberOfCharacters")))
        .ok().and_then(|value: CFType| value.downcast::<CFNumber>())
        .and_then(|value| value.to_i64());
    let value = composer_value_with_placeholder(raw, placeholder.as_deref(), characters);
    if raw == "\n" && composer_dom_metadata(element).iter().any(|class| class == "chat-input-v2-input-box-editable") {
        let paragraphs = walk_elements(element, |node| composer_dom_metadata(node).iter().any(|class| class == "chat-input-v2__paragraph"));
        if paragraphs.len() == 1 && walk_elements(&paragraphs[0], |child|
            element_role(child) == "AXStaticText" && !element_value(child).is_empty()).is_empty() {
            return String::new();
        }
    }
    if raw.trim() == "发消息或创建任务... / 使用技能 @ 添加资料"
        && composer_dom_metadata(element).iter().any(|class| class == "tiptap")
        && ancestors(element).iter().take(7).any(|parent| ax_string_attribute(parent, "AXDOMIdentifier") == "input-engine-container") {
        return String::new();
    }
    if matches!(
        normalize_text(raw).to_lowercase().as_str(),
        "描述你的工作，输入“/”使用技能或使用语音讲述"
            | "描述你的工作，輸入「/」使用技能或使用語音講述"
            | "跟进任务..."
            | "跟进任务…"
            | "describe your work, type “/” to use skills or dictate with voice"
            | "follow up on this task..."
            | "follow up…"
    ) && ancestors(element).iter().take(7).any(|parent| composer_dom_metadata(parent).iter().any(|class| class == "group/composer")) {
        return String::new();
    }
    // Generic rule: text that only mirrors one of the editor's own hints is the
    // gray placeholder, not a draft. Only element metadata or explicit placeholder
    // children qualify so real typed/pasted AXStaticText children are never erased.
    if !value.is_empty()
        && (is_workbuddy_hint(&value) || composer_value_is_hint(&value, &element_hint_texts(element, characters)))
    {
        return String::new();
    }
    value
}

fn composer_value_is_hint(value: &str, hints: &[String]) -> bool {
    let value = normalize_text(value.trim_start_matches('\u{feff}'));
    !value.is_empty() && hints.iter().any(|hint| hint == &value)
}

fn composer_value_with_placeholder(raw: &str, placeholder: Option<&str>, characters: Option<i64>) -> String {
    let value = raw.replace("\r\n", "\n");
    let value = value.trim_start_matches('\u{feff}');
    // Some AX providers expose the empty editor's hint as AXValue. Only
    // accept exact placeholder metadata, never length/suffix heuristics.
    // A positive character count is evidence of actual user text (including
    // text that happens to equal the hint), and must be preserved verbatim.
    if placeholder.is_some_and(|hint| !hint.is_empty()
        && value == hint.replace("\r\n", "\n")) && !characters.is_some_and(|n| n > 0) {
        return String::new();
    }
    if characters.is_some_and(|n| n > 0) { return value.to_string(); }
    normalize_composer_value(value)
}

/// WorkBuddy's empty composer exposes its hint as AXValue without placeholder
/// metadata. The hint's middle segment has changed across releases
/// ("@ 引用对话文件，/ 调用技能与指令" → "@ 添加上下文，/调用技能与指令"), so match
/// the stable opening question plus the skills-and-commands tail instead of one
/// exact release string; real drafts never start with that question.
fn is_workbuddy_hint(value: &str) -> bool {
    let text = normalize_text(value);
    // The whole value must be the hint: a real draft that merely begins with
    // the question (or one polluted by an earlier hint paste) keeps its text.
    text.starts_with("今天帮你做些什么？") && text.ends_with("调用技能与指令") && text.contains('@')
}

fn normalize_composer_value(value: &str) -> String {
    let value = value.trim_start_matches('\u{feff}');
    if is_workbuddy_hint(value) {
        return String::new();
    }
    if is_placeholder(&value) {
        String::new()
    } else {
        value.to_string()
    }
}

fn workbuddy_selection_matches(selected: Option<&str>, expected: &str) -> bool {
    selected.is_some_and(|value| {
        let selected = normalize_composer_value(&value.replace("\r\n", "\n"));
        // WorkBuddy exposes HTML paragraph breaks in AXValue but omits them
        // from AXSelectedText (verified in its real multiline editor). Keep
        // spaces/characters exact, and still require exact full-value readback
        // after paste; do not treat an unavailable selection as empty.
        selected == expected || (!expected.replace('\n', "").is_empty()
            && selected.replace('\n', "") == expected.replace('\n', ""))
    })
}

fn composer_candidates(agent: MacosAgent, window: &CodexWindow) -> Vec<(AXUIElement, String)> {
    let mut composers = Vec::new();
    for composer in walk_elements(&window.window, is_composer_element) {
        if !element_is_enabled(&composer) || !composer_is_visible(&composer, window)
            || !composer_page::allows(agent, &composer) {
            continue;
        }
        let value = composer_value(&composer);
        composers.push((composer, value));
    }
    composers
}

fn unique_composer(agent: MacosAgent, mut composers: Vec<(AXUIElement, String)>) -> Result<(AXUIElement, String), String> {
    if composers.len() != 1 {
        return Err(format!(
            "需要唯一的 {} macOS 输入框，实际找到 {} 个",
            agent.label(),
            composers.len()
        ));
    }
    Ok(composers.remove(0))
}

fn antigravity_editor_label(role: &str, labels: &[String]) -> bool {
    role == "AXTextArea" && labels.iter().any(|label|
        label.trim().eq_ignore_ascii_case("Message input")
            || matches!(label.trim(), "消息输入" | "消息输入框" | "聊天输入框"))
}

fn read_desktop_editor_draft(editor: &AXUIElement) -> Result<String, String> {
    match current_electron_raw_value(editor) {
        Ok(text) => Ok(text),
        Err(error) => {
            // Chromium can expose an untouched blank field without AXValue.
            // Require a separate affirmative AX signal before treating it as empty.
            let characters = editor.attribute(&AXAttribute::new(&CFString::new("AXNumberOfCharacters")))
                .ok().and_then(|value: CFType| value.downcast::<CFNumber>())
                .and_then(|value| value.to_i64());
            if characters == Some(0) { Ok(String::new()) } else { Err(error) }
        }
    }
}

fn antigravity_message_editor(window: &CodexWindow) -> Result<AXUIElement, String> {
    let mut editors = walk_elements(&window.window, |element| {
        antigravity_editor_label(&element_role(element), &composer_metadata(element))
            && element_is_enabled(element) && composer_is_visible(element, window)
            && antigravity_conversation(element).is_some()
    });
    if editors.len() != 1 {
        return Err("需要一个可见的 Antigravity 消息输入框，请关闭搜索或弹窗后重新长按。".into());
    }
    Ok(editors.remove(0))
}

fn find_antigravity_composer(window: &CodexWindow) -> Result<(AXUIElement, String), String> {
    let editor = antigravity_message_editor(window)?;
    // Cold Chromium trees may expose the field but no text until focus.
    // Only recover the single owned field in the same live conversation.
    let draft = match antigravity_editor::draft(&editor, None) {
        Ok(text) => text,
        Err(error) => {
            let conversation = antigravity_conversation(&editor).ok_or(error)?;
            let pinned = ComposerTarget {
                agent: MacosAgent::Antigravity, app: window.app.clone(), window: window.window.clone(),
                composer: editor.clone(), value: String::new(),
            };
            assert_antigravity_target(&pinned, &conversation)?;
            focus_composer(&pinned)?;
            thread::sleep(COMPOSER_STABILITY_DELAY);
            assert_antigravity_target(&pinned, &conversation)?;
            assert_submission_focus(&pinned)?;
            let recovered = antigravity_editor::draft(&editor, None)?;
            assert_antigravity_target(&pinned, &conversation)?;
            recovered
        }
    };
    Ok((editor, draft))
}

fn valid_antigravity_conversation_url(url: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(url) else { return false; };
    if !matches!(url.scheme(), "http" | "https")
        || !matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
        || url.port().is_none() {
        return false;
    }
    url.path() == "/" || url.path().strip_prefix("/c/")
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

fn editor_web_area<T: Clone + PartialEq>(
    editor: &T,
    parent: impl Fn(&T) -> Option<T>,
    role: impl Fn(&T) -> String,
) -> Option<T> {
    // Chromium can place 25 AXGroups between Message input and its web area.
    const MAX_PARENT_HOPS: usize = 64;
    let mut chain = vec![editor.clone()];
    for _ in 0..MAX_PARENT_HOPS {
        let next = parent(chain.last()?)?;
        if chain.contains(&next) { return None; }
        match role(&next).as_str() {
            "AXWebArea" => return Some(next),
            "" | "AXWindow" | "AXApplication" => return None,
            _ => chain.push(next),
        }
    }
    None
}

fn antigravity_conversation(editor: &AXUIElement) -> Option<String> {
    if !composer_page::editor_allowed(MacosAgent::Antigravity, editor) { return None; }
    let web = editor_web_area(editor, |element| element.parent().ok(), element_role)?;
    let url = composer_page::web_url(&web)?;
    valid_antigravity_conversation_url(&url).then_some(url)
}

fn assert_antigravity_target(target: &ComposerTarget, conversation: &str) -> Result<(), String> {
    if !agent_is_frontmost(MacosAgent::Antigravity)
        || task_window_is_blocked(&target.window)
        || ax_element_attribute(&target.app, "AXFocusedWindow").as_ref() != Some(&target.window)
        || ax_element_attribute(&target.composer, "AXWindow").as_ref() != Some(&target.window)
        // The placeholder may disappear as soon as a character is inserted.
        // Keep the captured AX object and check its role, never rebind by label.
        || element_role(&target.composer) != "AXTextArea"
        || antigravity_conversation(&target.composer).as_deref() != Some(conversation)
    {
        return Err("Antigravity 当前会话已变化，请回到目标对话重新长按。".into());
    }
    Ok(())
}

fn find_composer(agent: MacosAgent, window: &CodexWindow) -> Result<(AXUIElement, String), String> {
    if agent == MacosAgent::Orca { return orca_editor::locate(window); }
    if matches!(agent, MacosAgent::MimoDesktop | MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::MiniMax) {
        let mut editors = walk_elements(&window.window, |editor| {
            element_role(editor) == "AXTextArea" && element_is_enabled(editor)
                && composer_is_visible(editor, window)
                && element_in_window(editor, &window.window)
                && is_composer_element(editor) && composer_page::allows(agent, editor)
                && (agent == MacosAgent::MiniMax || desktop_editor_container(agent, editor).is_some())
        });
        if editors.len() != 1 {
            return Err(format!("需要唯一的 {} macOS 输入框，实际找到 {} 个", agent.label(), editors.len()));
        }
        let editor = editors.remove(0);
        let value = normalize_element_composer_value(&editor, &read_desktop_editor_draft(&editor)?);
        return Ok((editor, value));
    }
    if agent == MacosAgent::Antigravity { return find_antigravity_composer(window); }
    if let Some(focused) = focused_codex_composer(agent, window) { return Ok(focused); }
    select_window_composer(agent, window, composer_candidates(agent, window))
}

fn focused_composer_index(agent: MacosAgent, count: usize, focused: Option<usize>, owns_window: bool) -> Option<usize> {
    if agent == MacosAgent::Codex && count > 1 && owns_window {
        focused.filter(|index| *index < count)
    } else { None }
}

fn nearest_hit_text_control(window: &CodexWindow, point: (f32,f32)) -> Option<Option<AXUIElement>> {
    let mut raw: AXUIElementRef = std::ptr::null_mut();
    // Read-only hit test against the actually exposed screen, not a guessed
    // coordinate click. A covering window must not expose the editor below it.
    let status = unsafe { AXUIElementCopyElementAtPosition(
        AXUIElement::system_wide().as_concrete_TypeRef(), point.0, point.1, &mut raw) };
    if raw.is_null() { return None; }
    let mut hit = unsafe { AXUIElement::wrap_under_create_rule(raw) };
    if status != kAXErrorSuccess { return None; }
    let mut seen = Vec::new();
    for _ in 0..MAX_TREE_DEPTH {
        if seen.contains(&hit) { return None; }
        seen.push(hit.clone());
        if matches!(element_role(&hit).as_str(), "AXTextArea" | "AXTextField" | "AXSearchField") {
            return Some((ax_element_attribute(&hit,"AXWindow").as_ref() == Some(&window.window)).then_some(hit));
        }
        if hit == window.window { return Some(None); }
        match hit.parent() { Ok(parent) => hit = parent, Err(_) => return None }
    }
    None
}

fn candidate_exposure(window: &CodexWindow, candidate: &AXUIElement) -> composer_visibility::Exposure {
    let hits = composer_visibility::probe_points(rounded_bounds(candidate), rounded_bounds(&window.window))
        .into_iter().map(|point| nearest_hit_text_control(window, point)
            .map(|hit| hit.as_ref() == Some(candidate))).collect::<Vec<_>>();
    composer_visibility::exposure(&hits)
}

fn select_window_composer(agent: MacosAgent, window: &CodexWindow, mut candidates: Vec<(AXUIElement, String)>) -> Result<(AXUIElement, String), String> {
    if matches!(agent, MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::Trae | MacosAgent::Qoder) {
        candidates.retain(|(element,_)| {
            if !composer_is_visible(element, window) {
                return false;
            }
            if agent == MacosAgent::Qoder {
                return composer_dom_metadata(element).iter().any(|token| token == "loop-rich-editor")
                    && desktop_editor_container(agent, element).is_some();
            }
            let metadata = std::iter::once(element.clone()).chain(ancestors(element).into_iter().take(7)
                .take_while(|node| element_role(node) != "AXWebArea"))
                .flat_map(|el| composer_dom_metadata(&el)).collect::<Vec<_>>().join(" ").to_lowercase();
            if agent == MacosAgent::DoubaoWork {
                metadata.contains("input-engine-container") || metadata.contains("guidance-input")
            } else if agent == MacosAgent::QianwenWork {
                metadata.split_whitespace().any(|token| matches!(token, "group/composer" | "chat-input-editor-text" | "new-task-chat-input"))
            } else {
                metadata.split_whitespace().any(|token| token.starts_with("chat-input-") || token == "messageinputeditorwrapper")
            }
        });
    }
    if agent == MacosAgent::Codex {
        candidates.retain(|(element,_)| composer_is_visible(element, window));
    }
    let focused = ax_element_attribute(&window.app, "AXFocusedUIElement");
    let index = focused.as_ref().and_then(|focus| candidates.iter().position(|(element, _)| element == focus));
    // The user's selected editor can be nested more than twenty groups deep.
    // AXWindow gives direct ownership, without a guessed ancestor-depth limit.
    let owns_window = focused.as_ref().is_some_and(|focus|
        ax_element_attribute(focus, "AXWindow").as_ref() == Some(&window.window));
    if let Some(index) = focused_composer_index(agent, candidates.len(), index, owns_window) {
        return Ok(candidates.remove(index));
    }
    let mut exposures = Vec::new();
    let focus_role = focused.as_ref().map(element_role);
    let foreign_owner = focused.as_ref().and_then(|element| ax_element_attribute(element,"AXWindow"))
        .is_some_and(|owner| owner != window.window);
    let may_auto_focus = composer_visibility::may_auto_focus(
        ax_element_attribute(&AXUIElement::system_wide(),"AXFocusedApplication").as_ref() == Some(&window.app),
        ax_element_attribute(&window.app,"AXFocusedWindow").as_ref() == Some(&window.window),
        foreign_owner, focus_role.as_deref());
    if agent == MacosAgent::Codex && (2..=8).contains(&candidates.len()) && may_auto_focus
    {
        exposures = candidates.iter().map(|(element,_)| candidate_exposure(window, element)).collect();
        let selected=composer_visibility::sole_exposed(&exposures).or_else(||{
            let bounds=candidates.iter().map(|(e,_)|rounded_bounds(e)).collect::<Vec<_>>();
            let rich=candidates.iter().map(|(e,_)|composer_dom_metadata(e).iter().any(|v|
                v.split_whitespace().any(|token|token.eq_ignore_ascii_case("prosemirror")))).collect::<Vec<_>>();
            let chains=candidates.iter().map(|(e,_)|ancestors(e).into_iter().take(3).collect::<Vec<_>>()).collect::<Vec<_>>();
            let related=chains.iter().map(|left|chains.iter().map(|right|left.iter().any(|a|right.contains(a))).collect::<Vec<_>>()).collect::<Vec<_>>();
            composer_visibility::stacked_chat_composer(&bounds,&rich,&exposures,&related,rounded_bounds(&window.window))
        });
        if let Some(index) = selected {
            // Do not steal the user's focus if it changed during the probe.
            if ax_element_attribute(&window.app,"AXFocusedUIElement") == focused
                && ax_element_attribute(&AXUIElement::system_wide(),"AXFocusedApplication").as_ref() == Some(&window.app)
                && ax_element_attribute(&window.app,"AXFocusedWindow").as_ref() == Some(&window.window)
            {
                return Ok(candidates.remove(index));
            }
        }
    }
    if agent == MacosAgent::Codex && candidates.len() > 1 && CAPTURE_AMBIGUOUS_EVIDENCE.with(|enabled| enabled.get()) {
        AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.is_none() {
                let elements = candidates.iter().map(|(element,_)| element.clone()).collect::<Vec<_>>();
                *slot = Some(serde_json::json!({"schema":1,"stage":"firstAmbiguousSelection",
                    "candidateCount":candidates.len(),"exposure":format!("{exposures:?}"),
                    "structure":candidate_structure(window, &elements)}));
            }
        });
    }
    unique_composer(agent, candidates).map_err(|error| {
        format!("{error}；定位诊断：焦点角色={}；焦点在候选中={}；焦点属于目标窗口={owns_window}；可见命中={exposures:?}",
            focused.as_ref().map(element_role).unwrap_or_else(|| "不可读".into()), index.is_some())
    })
}

fn find_target(
    agent: MacosAgent,
    session_id: &str,
    session_title: &str,
) -> Result<ComposerTarget, String> {
    if agent == MacosAgent::Claude && !claude_session_is_latest_focused(session_id) {
        return Err("Claude macOS 当前会话与设备选中的会话不一致".to_string());
    }
    let mut matched_title = false;
    let mut errors = Vec::new();
    for target in agent_windows(agent)? {
        if agent != MacosAgent::Claude && !active_title_matches(&target.window, session_title) {
            continue;
        }
        matched_title = true;
        match find_composer(agent, &target) {
            Ok((composer, value)) => {
                return Ok(ComposerTarget {
                    agent,
                    app: target.app,
                    window: target.window,
                    composer,
                    value,
                });
            }
            Err(error) => errors.push(error),
        }
    }
    if !matched_title {
        Err(format!(
            "{} macOS 当前会话与设备选中的会话不一致",
            agent.label()
        ))
    } else {
        Err(format!(
            "{} macOS 会话已匹配，但输入框不可用: {}",
            agent.label(),
            errors.join("; ")
        ))
    }
}

fn find_current_visible_target(agent: MacosAgent) -> Result<ComposerTarget, String> {
    find_stable_current_target(agent, false, None, &|| true)
}

fn legacy_codex_window_index(windows: &[(bool, f64)]) -> Option<usize> {
    // Exact copy of the released 135/138 Codex window-selection policy.
    windows.iter().enumerate().filter(|(_, (exact, _))| *exact)
        .max_by(|(_, (_, a)), (_, (_, b))| a.total_cmp(b)).map(|(index, _)| index)
}

thread_local! {
    // One bounded in-memory snapshot per lookup, on the same voice worker.
    // No file, telemetry, clipboard, draft, title or identity persistence.
    static AMBIGUOUS_COMPOSER_EVIDENCE: std::cell::RefCell<Option<serde_json::Value>> = const { std::cell::RefCell::new(None) };
    static CAPTURE_AMBIGUOUS_EVIDENCE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct ComposerEvidenceScope;
impl ComposerEvidenceScope {
    fn begin(enabled: bool) -> Self {
        AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| slot.borrow_mut().take());
        CAPTURE_AMBIGUOUS_EVIDENCE.with(|flag| flag.set(enabled));
        Self
    }
}
impl Drop for ComposerEvidenceScope {
    fn drop(&mut self) {
        CAPTURE_AMBIGUOUS_EVIDENCE.with(|flag| flag.set(false));
        AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| slot.borrow_mut().take());
    }
}

fn diagnostic_candidate_structure(window: &CodexWindow) -> serde_json::Value {
    let candidates = composer_candidates(MacosAgent::Codex, window).into_iter().map(|(element,_)| element).collect::<Vec<_>>();
    candidate_structure(window, &candidates)
}

fn candidate_structure(window: &CodexWindow, all: &[AXUIElement]) -> serde_json::Value {
    // Geometry and relationships from the failed selection's candidates, never
    // labels, identifiers, draft values, clipboard contents or selection text.
    let truncated = all.len() > 8;
    let deadline = Instant::now() + Duration::from_millis(300);
    let candidates = all.iter().take(8).cloned().collect::<Vec<_>>();
    let window_bounds = rounded_bounds(&window.window);
    let chains = candidates.iter().map(|candidate| {
        let mut chain = vec![candidate.clone()];
        let mut current = candidate.clone();
        for _ in 0..MAX_TREE_DEPTH {
            if Instant::now() >= deadline { break; }
            let Ok(parent) = current.parent() else { break; };
            if chain.contains(&parent) { break; }
            chain.push(parent.clone());
            if parent == window.window { break; }
            current = parent;
        }
        chain
    }).collect::<Vec<_>>();
    let controls = candidates.iter().enumerate().map(|(index, candidate)| {
        let bounds = rounded_bounds(candidate);
        let relative = bounds.zip(window_bounds).map(|((x,y,w,h),(wx,wy,_,_))|
            (x.saturating_sub(wx), y.saturating_sub(wy), w, h));
        let hits = composer_visibility::probe_points(bounds, window_bounds).into_iter().map(|point| {
            if Instant::now() >= deadline { return serde_json::json!({"status":"notSampledBudget"}); }
            match nearest_hit_text_control(window, point) {
                None => serde_json::json!({"status":"unknown"}),
                Some(None) => serde_json::json!({"status":"notTextControl"}),
                Some(Some(hit)) => serde_json::json!({"status":"textControl",
                    "candidateIndex":candidates.iter().position(|item| item == &hit)}),
            }
        }).collect::<Vec<_>>();
        let dom = if Instant::now() < deadline { composer_dom_metadata(candidate).join(" ").to_lowercase() } else { String::new() };
        let kinds = ["composer","prompt","message","lexical","prosemirror","monaco","terminal","search"]
            .into_iter().filter(|kind| dom.contains(kind)).collect::<Vec<_>>();
        serde_json::json!({"index":index,"relativeBounds":relative,"role":element_role(candidate),"domKindHints":kinds,
            "ancestorCandidateIndices":candidates.iter().enumerate()
                .filter(|(other, element)| *other != index && chains[index].contains(element))
                .map(|(other,_)| other).collect::<Vec<_>>(),
            "ancestorRoles":chains[index].iter().skip(1).map(element_role).collect::<Vec<_>>(),
            "reachesWindow":chains[index].last() == Some(&window.window),
            "hitTests":hits})
    }).collect::<Vec<_>>();
    serde_json::json!({"truncated":truncated,"budgetExpired":Instant::now() >= deadline,"controls":controls,
        "windowSize":window_bounds.map(|(_,_,w,h)| (w,h)),
        "sharedAncestorDepths":chains.iter().map(|left| chains.iter().map(|right| {
            left.iter().enumerate().find_map(|(i,ancestor)|
                right.iter().position(|other| other == ancestor).map(|j| (i,j)))
        }).collect::<Vec<_>>()).collect::<Vec<_>>()})
}

fn diagnostic_composer_counts(window: &CodexWindow) -> serde_json::Value {
    let (mut nodes, mut web, mut areas, mut fields, mut matches, mut disabled, mut metadata_matches) = (0usize,0usize,0usize,0usize,0usize,0usize,0usize);
    let focused = ax_element_attribute(&window.app, "AXFocusedUIElement");
    let mut focused_in_scan = false;
    let mut text_controls = Vec::new();
    walk_elements(&window.window, |element| {
        nodes += 1;
        if focused.as_ref() == Some(element) { focused_in_scan = true; }
        let role = element_role(element);
        match role.as_str() { "AXWebArea" => web += 1, "AXTextArea" => areas += 1, "AXTextField" => fields += 1, _ => () }
        if matches!(role.as_str(), "AXTextArea" | "AXTextField") {
            let enabled = element_is_enabled(element);
            let original_match = released_composer_labels_match(&role, &element_labels(element));
            if original_match { if enabled { matches += 1; } else { disabled += 1; } }
            let labels = [cf_string(element.title()), cf_string(element.description()), cf_string(element.help()), cf_string(element.placeholder_value())]
                .into_iter().flatten().collect::<Vec<_>>();
            if enabled && is_composer_element(element) { metadata_matches += 1; }
            // Only categorical metadata is returned. Never return labels,
            // DOM identifiers, values, selected text or character counts.
            let mut settable = 0u8;
            let attribute = CFString::new("AXValue");
            let status = unsafe { accessibility_sys::AXUIElementIsAttributeSettable(
                element.as_concrete_TypeRef(), attribute.as_concrete_TypeRef(), &mut settable) };
            let dom = composer_dom_metadata(element).join(" ").to_lowercase();
            let kinds = ["composer", "prompt", "message", "lexical", "prosemirror", "monaco", "terminal", "search"]
                .into_iter().filter(|kind| dom.contains(kind)).collect::<Vec<_>>();
            text_controls.push(serde_json::json!({
                "ordinal":text_controls.len(), "role":role, "enabled":enabled,
                "releasedMatch":original_match,
                "recognizedPromptLabel":released_composer_labels_match("AXTextField", &labels),
                "searchMetadata":labels.iter().any(|s| { let s=s.to_lowercase(); s.contains("search") || s.contains("搜索") }),
                "valueSettable":if status == kAXErrorSuccess { Some(settable != 0) } else { None },
                "isFocusedElement":focused.as_ref() == Some(element),
                "directWindowMatches":ax_element_attribute(element,"AXWindow").as_ref() == Some(&window.window),
                "currentMetadataMatch":is_composer_element(element),
                "currentVisibilityEligible":composer_is_visible(element, window),
                "ancestorRoles":ancestors(element).iter().map(element_role).collect::<Vec<_>>(),
                "domKindHints":kinds
            }));
        }
        false
    });
    let focused_in_window = focused.as_ref().is_some_and(|e| e == &window.window || ancestors(e).iter().any(|a| a == &window.window));
    serde_json::json!({"nodes":nodes,"webAreas":web,"textAreas":areas,"textFields":fields,
        "releasedMatches":matches,"disabledMatches":disabled,"metadataOnlyMatches":metadata_matches,
        "nodeLimitReached":nodes>=MAX_TREE_ELEMENTS,"focusedRole":focused.as_ref().map(element_role),"focusedInWindow":focused_in_window,
        "focusedInScan":focused_in_scan,"textControls":text_controls,
        "candidateStructure":diagnostic_candidate_structure(window)})
}

pub(super) fn diagnose_current_composer(agent: MacosAgent) -> Result<serde_json::Value, String> {
    // Invoked explicitly by the user in the diagnostic UI. No text/labels,
    // titles, paths or IDs leave this function; counts and roles only.
    if agent != MacosAgent::Codex { return Err("此次 135/142 同环境对照仅检查 Codex".into()); }
    if !accessibility_permission_granted() { return Err("辅助功能尚未授权；本次未请求新权限、未读取输入框".into()); }
    let windows = agent_windows(agent)?;
    let metadata = windows.iter().map(|w| (
        cf_string(w.window.title()).is_some_and(|title| is_agent_primary_window_title(agent, &title)),
        ax_string_attribute(&w.window,"AXSubrole"), task_window_is_blocked(&w.window),
    )).collect::<Vec<_>>();
    let legacy = legacy_codex_window_index(&windows.iter().zip(&metadata).map(|(w,(exact,_,_))| (*exact,window_area(&w.window))).collect::<Vec<_>>());
    let current = codex_primary_window_index(&metadata);
    let mut snapshots = Vec::new();
    for index in [legacy, current.as_ref().ok().copied()].into_iter().flatten() {
        if snapshots.iter().any(|value: &serde_json::Value| value["index"].as_u64() == Some(index as u64)) { continue; }
        snapshots.push(serde_json::json!({"index":index,"beforeFocus":diagnostic_composer_counts(&windows[index])}));
    }
    let mut focus_error: Option<String> = None;
    let after_focus = if let Ok(index) = current.as_ref() {
        let target = &windows[*index];
        match focus_window(target) {
            Ok(()) => {
                thread::sleep(COMPOSER_STABILITY_DELAY);
                Some(diagnostic_composer_counts(target))
            },
            Err(error) => { focus_error = Some(error); None },
        }
    } else { None };
    let selection = current.as_ref().ok().map(|index| {
        // Same read-only resolver as actual voice input, not just a count of
        // the legacy classifier's candidates. Never focuses/writes a textbox.
        match find_composer(agent, &windows[*index]) {
            Ok(_) => serde_json::json!({"ok":true}),
            Err(error) => serde_json::json!({"ok":false,"error":error}),
        }
    });
    Ok(serde_json::json!({"schema":4,"baseline":"135/138 released policy","current":"focused-owned-visible composer",
        "windows":metadata.iter().enumerate().map(|(i,(exact,role,blocked))| serde_json::json!({"index":i,"exactProductTitle":exact,"subrole":role,"blocked":blocked})).collect::<Vec<_>>(),
        "legacyWindow":legacy,"currentWindow":current.as_ref().ok(),"currentSelectionError":current.err(),
        "snapshots":snapshots,"afterFocus":after_focus,"focusError":focus_error,"voiceSelection":selection,
        "safety":{"draftWrites":0,"submissions":0,"microphone":false,"modelCalls":0,"forcedRecovery":false,"sessionNavigation":false}}))
}

fn find_stable_current_target(agent: MacosAgent, current_task: bool, prepared: Option<CodexWindow>, current: &dyn Fn() -> bool) -> Result<ComposerTarget, String> {
    // For voice, the binding is the editor, window and conversation. Its AX
    // text may be stale indefinitely. Task replacement still needs full text.
    let direct_input = !current_task && agent == MacosAgent::Antigravity;
    let locate = |window: &CodexWindow| {
        if direct_input {
            antigravity_message_editor(window).map(|editor| (editor, String::new()))
        } else {
            find_composer(agent, window)
        }
    };
    let current_task = current_task || matches!(agent, MacosAgent::DeepSeekHarness | MacosAgent::Antigravity);
    let _evidence_scope = ComposerEvidenceScope::begin(agent == MacosAgent::Codex);
    // Tasks share voice input's cold-webview recovery, but must never launch,
    // select another window, or bypass a modal while waiting for the editor.
    let workbuddy_prepared = prepared.is_some();
    let mut target = if let Some(window) = prepared {
        window
    } else if current_task {
        current_task_window_for(agent)?
    } else {
        primary_or_launch_agent_window(agent, current)?
    };
    let pinned_window = target.window.clone();
    // Activation completion is not editor-focus completion. The diagnostic
    // already waited here; voice input must use the same settling interval.
    let check_prepared = |window: &CodexWindow| -> Result<(), String> {
        if workbuddy_prepared { assert_workbuddy_window(&window.app, &window.window)?; }
        check_workbuddy_round(agent, current)
    };
    check_prepared(&target)?;
    focus_window(&target)?;
    thread::sleep(COMPOSER_STABILITY_DELAY);
    let deadline = Instant::now() + COMPOSER_STABILITY_TIMEOUT;
    let mut recovery_attempted = false;
    loop {
        if current_task {
            let current = current_task_window_for(agent)?;
            if current.window != pinned_window {
                return Err("DESKTOP_TASK_TARGET_CHANGED".into());
            }
            target = current;
        } else if let Ok(current) = primary_agent_window(agent) {
            if current.window != pinned_window {
                return Err("语音定位期间目标窗口已变化，未写入文字，请在目标对话重新长按".into());
            }
            target = current;
        }
        check_prepared(&target)?;
        let result = (|| {
            focus_window(&target)?;
            // Task handoff and push-to-talk choose the same editor: honor the
            // owned visible focus first, otherwise resolve the exposed bottom
            // chat composer. Task window/modal and pinned-target checks remain
            // independent of editor selection and must not be bypassed.
            let focused = focused_codex_composer(agent, &target);
            let (composer, value) = if agent == MacosAgent::MiniMax {
                // An existing Electron PID may now own a newly created renderer.
                // Prime only an empty AX tree, once, and stay on the pinned window.
                match locate(&target) {
                    Err(error) if !recovery_attempted && agent_is_frontmost(agent)
                        && walk_elements(&target.window, |e| element_role(e) == "AXWebArea").is_empty() => {
                        recovery_attempted = true;
                        let _ = enable_agent_accessibility(&target.app);
                        return Err(error);
                    }
                    result => result?,
                }
            } else if matches!(agent, MacosAgent::Antigravity | MacosAgent::MimoDesktop | MacosAgent::DoubaoWork | MacosAgent::QianwenWork) {
                locate(&target)?
            } else if let Some(focused) = focused {
                focused
            } else {
              let candidates = composer_candidates(agent, &target);
              if should_recover_workbuddy_tree(agent, candidates.len(), recovery_attempted) {
                recovery_attempted = true;
                // One foreground recovery per recording, not every scan: a
                // cached PID does not prove a newly loaded webview is ready.
                // Do not reinitialize a healthy or ambiguous editor, send keys,
                // select another conversation, or write until stability checks pass.
                let enabled = enable_agent_accessibility(&target.app);
                eprintln!("[composer] {} empty tree: foreground recovery accepted={enabled}", agent.label());
                thread::sleep(COMPOSER_STABILITY_DELAY);
                return Err(format!("{} 输入框尚未就绪，正在恢复辅助功能树", agent.label()));
              }
              select_window_composer(agent, &target, candidates)?
            };
            let candidate = ComposerTarget {
                agent,
                app: target.app.clone(),
                window: target.window.clone(),
                composer: composer.clone(),
                value,
            };
            check_prepared(&target)?;
            focus_composer(&candidate)?;
            thread::sleep(COMPOSER_STABILITY_DELAY);
            let refreshed = if current_task {
                current_task_window_for(agent)?
            } else {
                primary_agent_window(agent)?
            };
            if refreshed.window != target.window {
                return Err(format!("{} macOS 主窗口仍在恢复", agent.label()));
            }
            let (refreshed_composer, refreshed_value) = locate(&refreshed)?;
            if refreshed_composer != composer {
                return Err(format!("{} macOS 输入框仍在恢复", agent.label()));
            }
            if refreshed_value != candidate.value {
                return Err(format!("{} macOS 输入框内容仍在变化", agent.label()));
            }
            Ok(ComposerTarget {
                agent,
                app: refreshed.app,
                window: refreshed.window,
                composer: refreshed_composer,
                value: refreshed_value,
            })
        })();
        let last_error = match result {
            Ok(target) => {
                AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| slot.borrow_mut().take());
                return Ok(target);
            },
            Err(error) => error,
        };
        if Instant::now() >= deadline {
            let evidence = AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| slot.borrow_mut().take());
            let details = evidence.map(|value| format!("\n[COMPOSER_EVIDENCE]{}[/COMPOSER_EVIDENCE]",value))
                .unwrap_or_default();
            return Err(format!(
                "{} macOS 应用已置前，但输入框未稳定: {last_error}；尚未写入或发送文字。失败现场已保留时可展开定位详情。{details}",
                agent.label()
            ));
        }
        thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
    }
}

fn stable_confirmation_identity(before: Option<Vec<String>>, after: Option<Vec<String>>) -> Option<Vec<String>> {
    before.filter(|prior| after.as_ref() == Some(prior))
}

fn client_foreground_return_allowed(is_current_electron: bool, user_intent: bool,
    foreground_pid: Option<i32>, client_pid: u32, client_active: bool) -> bool {
    is_current_electron && user_intent && client_active && client_pid > 0
        && i32::try_from(client_pid).ok().filter(|pid| *pid > 0)
            .is_some_and(|pid| foreground_pid == Some(pid))
}

// One activation, surrounded by real native pin/draft checks. No write/submit
// callback or retry exists here; failure never clears a writer/Unknown owner.
fn return_to_pinned_once<T>(allowed: bool,
    before: impl FnOnce() -> Result<T, String>,
    activate: impl FnOnce() -> Result<(), String>,
    after: impl FnOnce(T) -> Result<(), String>) -> Result<(), String> {
    if !allowed { return Err("DESKTOP_TASK_TARGET_CHANGED".into()); }
    let proof = before()?;
    activate()?;
    after(proof)
}

fn current_foreground_pid() -> Option<i32> {
    let application = ax_element_attribute(&AXUIElement::system_wide(), "AXFocusedApplication")?;
    let mut pid = 0;
    (unsafe { AXUIElementGetPid(application.as_concrete_TypeRef(), &mut pid) } == kAXErrorSuccess
        && pid > 0).then_some(pid)
}

fn restore_exact_pinned_electron_from_current_client(state: &MacosComposerState,
    window: &CodexWindow, pinned: &ComposerTarget, user_intent: bool) -> Result<(), String> {
    let admitted = || client_foreground_return_allowed(
        state.agent.current_electron(), user_intent,
        current_foreground_pid(), std::process::id(),
        NSRunningApplication::currentApplication().isActive());
    let verify_pin = || -> Result<String, String> {
        let current = current_task_window_for(state.agent)?;
        if current.app != pinned.app || current.window != pinned.window
            || window.app != pinned.app || window.window != pinned.window
            || task_window_is_blocked(&current.window)
            || state.confirmation_identity.as_ref() != Some(&task_window_identity(&current.window))
            || state.task_identity.as_ref().is_some_and(|identity| *identity != task_window_identity(&current.window)) {
            return Err("DESKTOP_TASK_TARGET_CHANGED".into());
        }
        let (editor, _) = find_composer(state.agent, &current)?;
        if editor != pinned.composer || !element_is_enabled(&editor)
            || !composer_is_visible(&editor, &current)
            || !element_in_window(&editor, &pinned.window) {
            return Err("DESKTOP_TASK_TARGET_CHANGED".into());
        }
        let raw = current_electron_raw_value(&editor)?;
        let actual = normalize_element_composer_value(&editor, &raw);
        if actual.is_empty() || !desktop_rich_editor_value_matches(state.agent, &actual, &state.draft.last) {
            return Err("DESKTOP_TASK_READBACK_CHANGED".into());
        }
        Ok(raw)
    };
    return_to_pinned_once(admitted(), || {
        let raw = verify_pin()?;
        // Check again immediately before the one activation, not just at entry.
        if !admitted() { return Err("DESKTOP_TASK_TARGET_CHANGED".into()); }
        Ok(raw)
    }, || {
        focus_composer(&ComposerTarget { agent: state.agent, app: pinned.app.clone(),
            window: pinned.window.clone(), composer: pinned.composer.clone(),
            value: state.draft.last.clone() })
    }, |raw| {
        if verify_pin()? != raw { return Err("DESKTOP_TASK_READBACK_CHANGED".into()); }
        if !agent_is_frontmost(state.agent)
            || ax_element_attribute(&AXUIElement::system_wide(), "AXFocusedApplication").as_ref() != Some(&pinned.app)
            || ax_element_attribute(&pinned.app, "AXFocusedWindow").as_ref() != Some(&pinned.window)
            || ax_element_attribute(&pinned.app, "AXFocusedUIElement").as_ref() != Some(&pinned.composer) {
            return Err("DESKTOP_TASK_TARGET_CHANGED".into());
        }
        Ok(())
    })
}

fn find_voice_target(state: &mut MacosComposerState) -> Result<ComposerTarget, String> {
    let Some(pinned) = state.current_visible_target.as_ref() else {
        return find_target(state.agent, &state.session_id, &state.session_title);
    };
    if state.agent == MacosAgent::Antigravity {
        let conversation = state.task_identity.as_ref().and_then(|items| items.first())
            .ok_or("Antigravity 当前会话身份不可用。")?;
        assert_antigravity_target(pinned, conversation)?;
        let before = (state.draft.last != state.draft.base || state.last_written_value.is_some())
            .then_some(state.draft.base.as_str());
        let value = antigravity_editor::draft(&pinned.composer, before)?;
        return Ok(ComposerTarget {
            agent: pinned.agent, app: pinned.app.clone(), window: pinned.window.clone(),
            composer: pinned.composer.clone(), value,
        });
    }
    let pinned_window = pinned.window.clone();
    let pinned_composer = pinned.composer.clone();
    if !composer_page::allows(state.agent, &pinned_composer) {
        return Err("输入框所属页面已变化，已保留草稿，请回到原对话重新长按".into());
    }
    if let Some(identity) = &state.task_identity {
        let current = current_task_window_for(state.agent)?;
        if current.window != pinned_window || task_window_identity(&current.window) != *identity {
            return Err("DESKTOP_TASK_TARGET_CHANGED".into());
        }
    }
    /* Reuse the pinned window instead of re-enumerating every AX window of the
     * client on each update: Electron's AX tree walk cost seconds per insert and
     * made dictation feel slow. Focus/identity are verified before any write. */
    let window = CodexWindow { app: pinned.app.clone(), window: pinned_window };
    if state.agent.current_electron() {
        if state.agent == MacosAgent::WorkBuddy {
            // Only Begin may restore WorkBuddy. Losing focus after the editor
            // was pinned must not transfer an utterance to another window.
            assert_workbuddy_window(&pinned.app, &pinned.window)?;
        } else if !agent_is_frontmost(state.agent) {
            /* Device dictation always targets this client: re-activate it once
             * (cheap NSRunningApplication call) instead of aborting the utterance
             * because focus moved to another window between speaking and writing. */
            activate_agent(state.agent);
            for _ in 0..6 {
                std::thread::sleep(Duration::from_millis(40));
                if agent_is_frontmost(state.agent) { break; }
            }
        }
        if !agent_is_frontmost(state.agent) {
            return Err(format!("{} 已不在前台，已停止写入，请回到目标对话重新长按", state.agent.label()));
        }
    } else {
        focus_window(&window)?;
    }
    /* Electron clients: the composer element is already pinned from the first
     * lookup. Re-running the AX tree search cost ~1.4 s per utterance, so reuse
     * the element and only re-read its value (single AX call). Non-Electron
     * clients keep the full search. */
    let (composer, value) = if state.agent.current_electron() {
        /* After our own successful write the composer holds exactly that text,
         * so reuse it instead of paying another ~700 ms AX read. A manual edit
         * makes the append guard reject the write instead of corrupting it. */
        let value = if state.current_task && state.agent != MacosAgent::WorkBuddy {
            Some(normalize_element_composer_value(&pinned_composer, &read_desktop_editor_draft(&pinned_composer)?))
        } else if state.agent == MacosAgent::DeepSeekHarness {
            LAST_DSH_WRITTEN.lock().ok().and_then(|v| v.clone())
        } else if matches!(state.agent, MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::MiniMax | MacosAgent::Trae | MacosAgent::Qoder) {
            Some(current_electron_value(&pinned_composer)?)
        } else {
            state.last_written_value.clone()
        }
        .unwrap_or_else(|| composer_value(&pinned_composer));
        (pinned_composer.clone(), value)
    } else {
        find_composer(state.agent, &window)?
    };
    if composer != pinned_composer {
        if state.task_identity.is_some() {
            return Err("DESKTOP_TASK_TARGET_CHANGED".into());
        }
        if state.agent.current_electron() {
            return Err("目标客户端输入框已变化，已停止写入并保留草稿，请在目标对话重新长按".into());
        }
        if state.agent == MacosAgent::Codex {
            return Err("Codex 输入框已变化，已停止写入并保留草稿，请点击目标输入框后重新长按".into());
        }
        if !composer_page::same_document(&pinned_composer, &composer) {
            return Err("对话页面已变化，已停止写入并保留草稿".into());
        }
        if let Some(pinned) = state.current_visible_target.as_mut() {
            pinned.app = window.app.clone();
            pinned.window = window.window.clone();
            pinned.composer = composer.clone();
            pinned.value = value.clone();
        }
    }
    Ok(ComposerTarget {
        agent: state.agent,
        app: window.app,
        window: window.window,
        composer,
        value,
    })
}

fn focus_composer(target: &ComposerTarget) -> Result<(), String> {
    if !composer_page::allows(target.agent, &target.composer) {
        return Err("无法确认当前对话页面，未操作输入框".into());
    }
    focus_window(&CodexWindow {
        app: target.app.clone(),
        window: target.window.clone(),
    })?;
    if ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() == Some(&target.composer) {
        return Ok(());
    }
    target
        .composer
        .set_attribute(&AXAttribute::focused(), CFBoolean::true_value())
        .map_err(|error| format!("{} macOS 输入框无法获得焦点: {error}", target.agent.label()))
}

// No hint/whitespace normalization: preserve the complete old draft and type
// only an exact added suffix. A revision that changes the prefix is not append.
fn current_electron_append_suffix<'a>(current: &str, next: &'a str) -> Option<&'a str> {
    next.strip_prefix(current)
}

fn current_electron_append_guard(actual: &str, expected: &str,
    selection: Option<(isize, isize)>, utf16_end: usize) -> bool {
    let Ok(end) = isize::try_from(utf16_end) else { return false; };
    actual == expected && selection == Some((end, 0))
}

fn require_current_electron_text_value(raw: Option<String>) -> Result<String, String> {
    raw.ok_or_else(|| "前台输入框实际内容读取失败，未继续写入且不会自动重试".into())
}

fn current_electron_raw_value(composer: &AXUIElement) -> Result<String, String> {
    // An unsupported, failed or wrongly typed AXValue is unknown, not empty.
    require_current_electron_text_value(composer.value().ok()
        .and_then(|value| value.downcast::<CFString>()).map(|value| value.to_string()))
}

fn current_electron_value(composer: &AXUIElement) -> Result<String, String> {
    let raw = current_electron_raw_value(composer)?;
    Ok(normalize_element_composer_value(composer, &raw))
}

fn current_composer_selection(composer: &AXUIElement) -> Option<(isize, isize)> {
    let value: CFType = composer.attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange"))).ok()?;
    composer_selection_range(&value)
}

fn composer_selection_range(value: &CFType) -> Option<(isize, isize)> {
    if value.type_of() != unsafe { AXValueGetTypeID() }
        || unsafe { AXValueGetType(value.as_CFTypeRef() as AXValueRef) } != kAXValueTypeCFRange {
        return None;
    }
    let mut range = CFRange::init(-1, -1);
    if !unsafe { AXValueGetValue(value.as_CFTypeRef() as AXValueRef, kAXValueTypeCFRange,
        &mut range as *mut CFRange as *mut c_void) } { return None; }
    (range.location >= 0 && range.length >= 0).then_some((range.location, range.length))
}

fn replace_current_electron_without_clipboard(target: &ComposerTarget, text: &str) -> Result<(), String> {
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(target.app.as_concrete_TypeRef(), &mut pid) } != kAXErrorSuccess || pid <= 0 {
        return Err("DeepSeek Harness 输入进程未知，尚未写入".into());
    }
    let identity = task_window_identity(&target.window);
    let assert_target = || -> Result<(), String> {
        if !agent_is_frontmost(target.agent)
            || ax_element_attribute(&target.app, "AXFocusedWindow").as_ref() != Some(&target.window)
            || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer)
            || task_window_identity(&target.window) != identity {
            return Err("DESKTOP_TASK_TARGET_CHANGED".into());
        }
        Ok(())
    };
    let assert_started = std::time::Instant::now();
    /* Electron AX reads cost ~700 ms each, so for DeepSeek Harness only the
     * cheap NSRunningApplication frontmost check runs before writing; the final
     * readback still proves the text landed in the pinned composer. */
    let fast_target = target.agent == MacosAgent::DeepSeekHarness;
    if fast_target {
        if !agent_is_frontmost(target.agent) {
            return Err(format!("{} 已不在前台，已停止写入", target.agent.label()));
        }
    } else {
        assert_target()?;
    }
    /* Cheap write-time guard: on Electron every full assert_target() costs two
     * extra AX reads, and it ran twice per typed chunk. Frontmost plus the final
     * value readback are enough to prove the text landed correctly. */
    let assert_writable = || -> Result<(), String> {
        if fast_target {
            if !agent_is_frontmost(target.agent) {
                return Err(format!("{} 已不在前台，已停止写入", target.agent.label()));
            }
            Ok(())
        } else {
            assert_target()
        }
    };
    let skip_initial_value_read = fast_target;
    if !skip_initial_value_read && current_electron_value(&target.composer)? != target.value {
        return Err("DESKTOP_TASK_READBACK_CHANGED".into());
    }
    let append = current_electron_append_suffix(&target.value, text);
    let mut append_end = None;
    crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
        "stage": "assert_and_read", "elapsedMs": assert_started.elapsed().as_millis() as u64,
        "ok": true, "count": append.is_some() as u64,
    }));
    let caret_started = std::time::Instant::now();
    if append.is_some() {
        /* Empty DSH composer: skip the pre-insert raw read; the trailing
         * verification proves the whole text arrived. */
        let raw = if fast_target && target.value.is_empty() {
            String::new()
        } else {
            current_electron_raw_value(&target.composer)?
        };
        if normalize_element_composer_value(&target.composer, &raw) != target.value {
            return Err("DESKTOP_TASK_READBACK_CHANGED".into());
        }
        if raw.is_empty() && target.value.is_empty() {
            /* Empty composer: the caret is already at the only valid position.
             * Electron exposes the programmatic caret change slowly, so the
             * range-set + readback below cost up to CARET_READBACK_TIMEOUT for
             * no benefit. Insert directly and verify the final value instead. */
            append_end = None;
        } else {
        let end = raw.encode_utf16().count();
        if !current_electron_append_guard(&target.value, &target.value,
            current_composer_selection(&target.composer), end) {
            let end = isize::try_from(end).map_err(|_| "DeepSeek Harness 光标范围无效，未写入".to_owned())?;
            let range = CFRange::init(end, 0);
            let ptr = unsafe { AXValueCreate(kAXValueTypeCFRange, &range as *const CFRange as *const c_void) };
            if ptr.is_null() { return Err("DeepSeek Harness 无法创建末尾光标，未写入".into()); }
            let value = unsafe { CFType::wrap_under_create_rule(ptr as _) };
            target.composer.set_attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange")), value)
                .map_err(|_| "DeepSeek Harness 无法设置末尾光标，未写入".to_owned())?;
        }
        let deadline = Instant::now() + CARET_READBACK_TIMEOUT;
        let mut stable_since = None;
        loop {
            assert_target()?;
            // Preserve even all-newline drafts. No selected-text equality or
            // character-count heuristic can authorize discarding their bytes.
            if current_electron_raw_value(&target.composer)? != raw {
                return Err("DESKTOP_TASK_READBACK_CHANGED".into());
            }
            if current_electron_append_guard(&current_electron_value(&target.composer)?, &target.value,
                current_composer_selection(&target.composer), end) {
                if stable_since.get_or_insert_with(Instant::now).elapsed() >= KEYBOARD_READBACK_DELAY { break; }
            } else { stable_since = None; }
            if Instant::now() >= deadline { return Err("DeepSeek Harness 末尾光标未确认，已保留原文且未写入".into()); }
            thread::sleep(Duration::from_millis(25));
        }
        append_end = Some(end);
        }
    } else if !target.value.is_empty() {
        // Existing explicit task replacement remains strict. Voice callers
        // reject non-append revisions before entering this legacy branch.
        select_workbuddy_draft(&target.composer).map_err(|_| "DeepSeek Harness 无法确认原文选区，未写入".to_owned())?;
        let deadline = Instant::now() + CARET_READBACK_TIMEOUT;
        loop {
            assert_target()?;
            let selected = target.composer.attribute(&AXAttribute::new(&CFString::new("AXSelectedText")))
                .ok().and_then(|value: CFType| value.downcast::<CFString>()).map(|value| value.to_string());
            if workbuddy_selection_matches(selected.as_deref(), &target.value) { break; }
            if Instant::now() >= deadline { return Err("DeepSeek Harness 原文选区未确认，未写入".into()); }
            thread::sleep(Duration::from_millis(25));
        }
    }
    crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
        "stage": "caret", "elapsedMs": caret_started.elapsed().as_millis() as u64,
        "ok": append_end.is_some(), "count": append_end.unwrap_or(0) as u64,
    }));
    if text.is_empty() {
        if !target.value.is_empty() { assert_target()?; post_workbuddy_key(&target.app, 51, CGEventFlags::CGEventFlagNull)?; }
        return Ok(());
    }
    let typing_started = std::time::Instant::now();
    let mut chunks_sent = 0u64;
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|_| "DeepSeek Harness 无法创建定向输入事件".to_owned())?;
    let input = append.unwrap_or(text);
    let chars = input.chars().collect::<Vec<_>>();
    let mut expected = if append_end.is_some() { target.value.clone() } else { String::new() };
    for chars in chars.chunks(64) {
        assert_writable()?;
        if let Some(end) = append_end {
            if !current_electron_append_guard(&current_electron_value(&target.composer)?, &expected,
                current_composer_selection(&target.composer), end) {
                return Err("DeepSeek Harness 草稿或光标已变化，未继续写入且不会自动重试".into());
            }
        }
        let part: String = chars.iter().collect();
        for pressed in [true, false] {
            let event = CGEvent::new_keyboard_event(source.clone(), 0, pressed)
                .map_err(|_| "DeepSeek Harness 定向输入失败，不会自动重试".to_owned())?;
            event.set_flags(CGEventFlags::CGEventFlagNull);
            event.set_string(&part);
            event.post_to_pid(pid);
        }
        expected.push_str(&part);
        chunks_sent += 1;
        append_end = append_end.map(|end| end + part.encode_utf16().count());
        let deadline = Instant::now() + COMPOSER_READBACK_TIMEOUT;
        loop {
            assert_writable()?;
            let actual = current_electron_value(&target.composer)
                .map_err(|_| "DeepSeek Harness 草稿写入未确认，未自动重试".to_owned())?;
            let confirmed = match append_end {
                Some(end) => current_electron_append_guard(&actual, &expected,
                    current_composer_selection(&target.composer), end),
                None => actual == expected,
            };
            if confirmed { break; }
            if Instant::now() >= deadline { return Err("DeepSeek Harness 草稿写入未确认，未自动重试".into()); }
            thread::sleep(Duration::from_millis(25));
        }
    }
    crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
        "stage": "typing", "elapsedMs": typing_started.elapsed().as_millis() as u64,
        "ok": true, "count": chunks_sent,
    }));
    Ok(())
}

fn check_workbuddy_round(agent: MacosAgent, current: &dyn Fn() -> bool) -> Result<(), String> {
    if agent == MacosAgent::WorkBuddy && !current() {
        return Err("WorkBuddy 本轮录音已取消或目标已变更，已停止操作".into());
    }
    Ok(())
}

fn replace_composer_text(target: &ComposerTarget, text: &str, current: &dyn Fn() -> bool) -> Result<(), String> {
    if target.agent == MacosAgent::Orca { return Err(orca_editor::DRAFT_ONLY.into()); }
    let text = text.replace("\r\n", "\n");
    if target.agent == MacosAgent::WorkBuddy {
        assert_workbuddy_window(&target.app, &target.window)?;
        if ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer) {
            return Err("WorkBuddy 输入焦点已变化，已保留原草稿".into());
        }
    } else {
        focus_composer(target)?;
    }
    /* DeepSeek Harness: find_voice_target has just read this exact value through
     * AX; every extra read costs ~700 ms on Electron, so do not repeat it. */
    if target.agent != MacosAgent::DeepSeekHarness && composer_value(&target.composer) != target.value {
        return Err("输入框内容在获取焦点后发生变化，已保留原文".into());
    }
    if target.agent == MacosAgent::DeepSeekHarness {
        replace_current_electron_without_clipboard(target, &text)?;
    } else if matches!(target.agent, MacosAgent::WorkBuddy | MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::MiniMax | MacosAgent::Trae | MacosAgent::Qoder) {
        // Its rich-text editor can expose writable AXValue while bypassing the
        // editor's input events. Use a guarded native paste, never mutate AXValue.
        let mut snapshot = PasteboardSnapshot::capture()?;
        let result = (|| {
            let assert_focus = || -> Result<(), String> {
                if target.agent == MacosAgent::WorkBuddy {
                    check_workbuddy_round(target.agent, current)?;
                    assert_workbuddy_window(&target.app, &target.window)?;
                }
                if !agent_is_frontmost(target.agent)
                    || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer)
                    || composer_value(&target.composer) != target.value
                {
                    return Err(format!("{} 焦点或草稿已变化，已停止写入", target.agent.label()));
                }
                Ok(())
            };
            assert_focus()?;
            // An editor that only shows its gray hint has no draft to preserve:
            // selecting/verifying the hint would either fail (no selectable
            // text) or paste over the hint node. Insert at the caret instead.
            if !target.value.is_empty() {
            check_workbuddy_round(target.agent, current)?;
            let mut used_targeted_select = select_workbuddy_draft(&target.composer).is_err();
            if used_targeted_select {
                check_workbuddy_round(target.agent, current)?;
                post_workbuddy_key(&target.app, 0, CGEventFlags::CGEventFlagCommand)?;
            }
            // Verify the editor applied its AX selection before native paste.
            let mut selection_deadline = Instant::now() + COMPOSER_READBACK_TIMEOUT;
            let mut selection_stable_since = None;
            loop {
                assert_focus()?;
                let selected = target.composer
                    .attribute(&AXAttribute::new(&CFString::new("AXSelectedText")))
                    .ok()
                    .and_then(|value: CFType| value.downcast::<CFString>())
                    .map(|value| value.to_string());
                if workbuddy_selection_matches(selected.as_deref(), &target.value) {
                    // Give Chromium time to commit its selection before another
                    // shortcut; one optimistic AX snapshot is not sufficient.
                    if selection_stable_since.get_or_insert_with(Instant::now).elapsed()
                        >= KEYBOARD_READBACK_DELAY
                    {
                        break;
                    }
                } else {
                    selection_stable_since = None;
                }
                if Instant::now() >= selection_deadline {
                    if !used_targeted_select {
                        // Slate sometimes ignores AX ranges for multiline/emoji
                        // drafts. Select inside this PID only, never via HID.
                        check_workbuddy_round(target.agent, current)?;
                        post_workbuddy_key(&target.app, 0, CGEventFlags::CGEventFlagCommand)?;
                        used_targeted_select = true;
                        selection_stable_since = None;
                        selection_deadline = Instant::now() + COMPOSER_READBACK_TIMEOUT;
                        continue;
                    }
                    return Err(format!(
                        "{} 未确认选中输入框原文，请重新长按。", target.agent.label()
                    ));
                }
                thread::sleep(Duration::from_millis(25));
            }
            }
            assert_focus()?;
            if text.is_empty() {
                check_workbuddy_round(target.agent, current)?;
                post_workbuddy_key(&target.app, 51, CGEventFlags::CGEventFlagNull)?;
                thread::sleep(KEYBOARD_READBACK_DELAY);
            } else {
                snapshot.set_text(&text)?;
                assert_focus()?;
                snapshot.verify_written()?;
                check_workbuddy_round(target.agent, current)?;
                post_workbuddy_key(&target.app, MAC_KEYCODE_V, CGEventFlags::CGEventFlagCommand)?;
                thread::sleep(KEYBOARD_READBACK_DELAY);
            }
            let deadline = Instant::now() + Duration::from_secs(2);
            while Instant::now() < deadline {
                if desktop_rich_editor_value_matches(target.agent, &composer_value(&target.composer), &text) {
                    return Ok::<(), String>(());
                }
                thread::sleep(Duration::from_millis(25));
            }
            let actual = composer_value(&target.composer);
            let raw_len = element_value(&target.composer).chars().count();
            let state_label = if actual.is_empty() && raw_len == 0 {
                "empty_raw"
            } else if actual.is_empty() {
                "wiped_by_normalize"
            } else if actual == target.value {
                "unchanged_before"
            } else if actual.trim_end_matches('\n') == text.trim_end_matches('\n') {
                "trailing_newline_only"
            } else {
                "different"
            };
            crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
                "stage": "write_readback",
                "ok": false,
                "state": state_label,
                "actualChars": actual.chars().count(),
                "rawChars": raw_len,
                "expectedChars": text.chars().count(),
            }));
            Err(format!("{} 未确认语音文字写入，请检查当前草稿", target.agent.label()))
        })();
        snapshot.restore();
        result?;
    } else {
        target
            .composer
            .set_attribute(&AXAttribute::value(), CFString::new(&text).into_CFType())
            .map_err(|error| format!("{} macOS 输入框写入失败: {error}", target.agent.label()))?;
    }
    let deadline = Instant::now() + COMPOSER_READBACK_TIMEOUT;
    while Instant::now() < deadline {
        if desktop_rich_editor_value_matches(target.agent, &composer_value(&target.composer), &text) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(25));
    }
    if target.agent == MacosAgent::Codex {
        let actual=composer_value(&target.composer);
        crate::realtime_chat_log::record("", "task_composer", serde_json::json!({
            "stage":"write_readback","state":if actual.trim_end_matches('\n')==text.trim_end_matches('\n') {
                "trailing_newline_only"
            } else { "different" },"ok":false}));
    }
    Err(format!(
        "{} macOS 输入框没有确认语音文本",
        target.agent.label()
    ))
}

fn voice_draft_at_target(target: &ComposerTarget) -> Result<crate::voice_draft::VoiceDraft, String> {
    if target.agent != MacosAgent::Codex {
        return Ok(crate::voice_draft::VoiceDraft::new(target.value.clone()));
    }
    let attribute = AXAttribute::new(&CFString::new("AXSelectedTextRange"));
    let value: CFType = target.composer.attribute(&attribute)
        .map_err(|_| "无法读取 Codex 光标位置，请点击输入框后重新长按".to_string())?;
    if value.type_of() != unsafe { AXValueGetTypeID() } {
        return Err("Codex 未提供有效光标位置，尚未写入".into());
    }
    let value = value.as_CFTypeRef() as AXValueRef;
    let mut range = CFRange::init(0, 0);
    if unsafe { AXValueGetType(value) } != kAXValueTypeCFRange
        || !unsafe { AXValueGetValue(value, kAXValueTypeCFRange, &mut range as *mut CFRange as *mut c_void) }
        || range.location < 0 || range.length != 0 {
        return Err("请将光标放在要插入语音的位置，取消文字选中后重新长按".into());
    }
    let raw = element_value(&target.composer);
    let units = raw.encode_utf16().collect::<Vec<_>>();
    let prefix = units.get(..range.location as usize)
        .and_then(|units| String::from_utf16(units).ok())
        .ok_or("Codex 光标位置已变化，尚未写入")?;
    if normalize_element_composer_value(&target.composer, &raw) != target.value {
        return Err("输入框内容在读取光标时发生变化，已保留原文".into());
    }
    let offset = if target.value.is_empty() { 0 } else {
        prefix.trim_start_matches('\u{feff}').replace("\r\n", "\n").encode_utf16().count()
    };
    crate::voice_draft::VoiceDraft::at_utf16_caret(target.value.clone(), offset)
}

// Verify only this recording's inserted text at the resulting caret. The
// pre-existing editor value may be a visual hint; it is not a submission gate.
// UTF-16 is used solely for the native caret's coordinate system, not to compare
// expected/actual draft lengths. No full-document reconstruction or overwrite.
fn codex_base_without_inserted_utterance(actual: &str, transcript: &str, caret: Option<usize>) -> Option<String> {
    let text = transcript.trim();
    if text.is_empty() { return None; }
    let end = caret?;
    let actual = actual.encode_utf16().collect::<Vec<_>>();
    let inserted = text.encode_utf16().collect::<Vec<_>>();
    let start = end.checked_sub(inserted.len())?;
    if actual.get(start..end) != Some(inserted.as_slice()) { return None; }
    String::from_utf16(&[&actual[..start], &actual[end..]].concat()).ok()
}

fn codex_inserted_utterance_present(actual: &str, transcript: &str, caret: Option<usize>) -> bool {
    codex_base_without_inserted_utterance(actual, transcript, caret).is_some()
}

#[derive(Debug, PartialEq, Eq)]
struct VoiceEdit { start: usize, replace: String, insert: String }

fn voice_edit(previous: &str, next: &str, origin: usize) -> VoiceEdit {
    match next.strip_prefix(previous) {
        Some(suffix) => VoiceEdit { start: origin + previous.encode_utf16().count(), replace: String::new(), insert: suffix.into() },
        None => VoiceEdit { start: origin, replace: previous.into(), insert: next.into() },
    }
}

fn voice_edit_without_ack(previous: &str, next: &str, origin: usize, actual: &str, caret: Option<usize>) -> VoiceEdit {
    let mut edit = voice_edit(previous, next, origin);
    if !edit.replace.is_empty() {
        if codex_inserted_utterance_present(actual, previous, caret) {
            edit.start = caret.unwrap() - previous.encode_utf16().count();
        } else {
            // Unknown earlier write: insert, never overwrite an unowned range.
            edit.replace.clear();
        }
    }
    edit
}

fn select_codex_voice_revision(target: &ComposerTarget, edit: &VoiceEdit) -> Result<(), String> {
    if edit.replace.is_empty() { return Ok(()); }
    // Select only text owned by this recording. Never select-all or overwrite
    // AXValue. Verify both the exact selected text and native range before paste.
    let raw = element_value(&target.composer);
    let leading = raw.chars().take_while(|c| *c == '\u{feff}').count();
    let range = CFRange::init((edit.start + leading) as isize, edit.replace.encode_utf16().count() as isize);
    let ptr = unsafe { AXValueCreate(kAXValueTypeCFRange, &range as *const CFRange as *const c_void) };
    if ptr.is_null() { return Err("无法定位本次语音的修订片段".into()); }
    let value = unsafe { CFType::wrap_under_create_rule(ptr as _) };
    target.composer.set_attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange")), value)
        .map_err(|_| "输入框无法选择本次语音片段，已保留现有文字".to_string())?;
    let deadline = Instant::now() + Duration::from_millis(300);
    loop {
        let selection: Option<CFType> = target.composer.attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange"))).ok();
        let mut read = CFRange::init(-1, -1);
        let range_ok = selection.as_ref().is_some_and(|value| value.type_of() == unsafe { AXValueGetTypeID() }
            && unsafe { AXValueGetValue(value.as_CFTypeRef() as AXValueRef, kAXValueTypeCFRange, &mut read as *mut CFRange as *mut c_void) }
            && read.location == range.location && read.length == range.length);
        let selected = target.composer.attribute(&AXAttribute::new(&CFString::new("AXSelectedText"))).ok()
            .and_then(|value: CFType| value.downcast::<CFString>());
        let text_ok = selected.is_some_and(|text| text.to_string() == edit.replace);
        if range_ok && text_ok { return Ok(()); }
        if Instant::now() >= deadline { return Err("未确认本次语音修订选区，未替换或重复粘贴".into()); }
        thread::sleep(Duration::from_millis(15));
    }
}

fn post_codex_paste(app: &AXUIElement) -> Result<(), String> {
    post_codex_command(app, MAC_KEYCODE_V)
}

fn post_codex_command(app: &AXUIElement, keycode: u16) -> Result<(), String> {
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(app.as_concrete_TypeRef(), &mut pid) } != kAXErrorSuccess || pid <= 0 {
        return Err("无法确认 Codex 输入进程，本次未粘贴".into());
    }
    let source = CGEventSource::new(CGEventSourceStateID::Private).map_err(|_| "无法创建 Codex 输入事件".to_string())?;
    let down = CGEvent::new_keyboard_event(source.clone(), keycode, true).map_err(|_| "无法创建 Codex 输入事件".to_string())?;
    let up = CGEvent::new_keyboard_event(source, keycode, false).map_err(|_| "无法创建 Codex 输入事件".to_string())?;
    down.set_flags(CGEventFlags::CGEventFlagCommand); up.set_flags(CGEventFlags::CGEventFlagCommand);
    down.post_to_pid(pid); up.post_to_pid(pid);
    Ok(())
}

fn insert_codex_voice_once(state: &mut MacosComposerState, transcript: &str) -> Result<String, String> {
    let transcript = transcript.trim();
    // Track dispatched ASR text, not AX readback acknowledgements. An unchanged
    // partial/final event is a no-op; a new hypothesis must never be locked out
    // by an earlier editor acknowledgement that was late or unavailable.
    if transcript.is_empty() || transcript == state.native_voice_text {
        return Ok(state.draft.last.clone());
    }
    let target = find_voice_target(state)?;
    let origin = state.draft.caret_after("").ok_or("语音插入位置不可用")?;
    let caret = voice_draft_at_target(&target).ok().and_then(|draft| draft.caret_after(""));
    let edit = voice_edit_without_ack(&state.native_voice_text, transcript, origin, &target.value, caret);
    let mut snapshot = PasteboardSnapshot::capture()?;
    let result = (|| {
        if !agent_is_frontmost(MacosAgent::Codex)
            || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer) {
            return Err("Codex 焦点已变化，本次未粘贴".into());
        }
        // Only replacing an earlier hypothesis needs an ownership check. A
        // missing/stale AX value must not prevent fresh ASR from being inserted.
        // If ownership cannot be established, append the new hypothesis at the
        // current caret instead of deleting any possibly user-owned text.
        if !edit.replace.is_empty() {
            select_codex_voice_revision(&target, &edit)?;
        }
        snapshot.set_text(&edit.insert)?;
        if !agent_is_frontmost(MacosAgent::Codex)
            || ax_element_attribute(&target.app,"AXFocusedUIElement").as_ref()!=Some(&target.composer) {
            return Err("语音修订期间焦点已变化，未粘贴".into());
        }
        snapshot.verify_written()?;
        post_codex_paste(&target.app)?;
        state.native_voice_text = transcript.into();
        state.draft.last = state.draft.desired(transcript);
        // Let the target consume the clipboard before restoring it. This is a
        // fixed transport delay, not a content/caret/receipt confirmation gate.
        thread::sleep(KEYBOARD_READBACK_DELAY);
        Ok(state.draft.last.clone())
    })();
    snapshot.restore();
    result
}

fn existing_workbuddy_pid() -> Result<Option<i32>, String> {
    let bundle = agent_bundle_identifiers(MacosAgent::WorkBuddy)[0];
    let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str(bundle));
    let rows = applications.iter().map(|application| (
        application.processIdentifier(),
        application.bundleIdentifier().is_some_and(|id| id.to_string() == bundle),
        application.isTerminated(),
    )).collect::<Vec<_>>();
    workbuddy_voice_wake::unique_existing_pid(&rows)
}

fn assert_workbuddy_window(app: &AXUIElement, window: &AXUIElement) -> Result<(), String> {
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(app.as_concrete_TypeRef(), &mut pid) } != kAXErrorSuccess
        || pid <= 0 || existing_workbuddy_pid()? != Some(pid)
        || !foreground_pid_is(pid)
        || current_foreground_pid().is_some_and(|owner| owner != pid)
        || ax_element_attribute(app, "AXFocusedWindow").as_ref() != Some(window)
        || task_window_is_blocked(window)
    {
        return Err("WorkBuddy 前台或对话窗口已变化，已停止写入并保留原草稿".into());
    }
    Ok(())
}

fn workbuddy_window_index(windows: &[CodexWindow]) -> Result<usize, String> {
    let metadata = windows.iter().map(|target| (
        cf_string(target.window.title())
            .is_some_and(|title| is_agent_primary_window_title(MacosAgent::WorkBuddy, &title)),
        ax_string_attribute(&target.window, "AXSubrole"),
        task_window_is_blocked(&target.window),
    )).collect::<Vec<_>>();
    codex_primary_window_index(&metadata)
        .map_err(|_| "请在 WorkBuddy 保留一个对话主窗口，关闭弹窗后重试。".to_owned())
}

fn reopen_running_application(application: &NSRunningApplication) -> bool {
    let Some(path) = application.bundleURL().and_then(|url| url.path()) else { return false; };
    if application.isTerminated() { return false; }
    // Use the live application's exact bundle path. No URL, document,
    // new-instance flag or request to create a new conversation.
    crate::command_for_host("/usr/bin/open")
        .arg("-a").arg(path.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

// Only explicit voice Begin owns this operation. Nothing here writes a draft,
// navigates, or submits. Carry the exact recovered window into editor lookup.
fn prepare_existing_workbuddy_for_voice_begin(agent: MacosAgent, current: &dyn Fn() -> bool) -> Result<Option<CodexWindow>, String> {
    use workbuddy_voice_wake::{Step, Wake, Window};

    if agent != MacosAgent::WorkBuddy { return Ok(None); }
    check_workbuddy_round(agent, current)?;
    let Some(pid) = existing_workbuddy_pid()? else {
        // Preserve the existing first-launch and accessibility consent paths.
        return Ok(None);
    };
    if !unsafe { AXIsProcessTrusted() } { return Ok(None); }
    let application = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
        .ok_or_else(|| "WorkBuddy 原进程已退出，未转向其它实例".to_owned())?;
    let app = AXUIElement::application(pid);
    let _ = app.set_messaging_timeout(0.4);
    let still_same = || -> Result<(), String> {
        if application.isTerminated() || existing_workbuddy_pid()? != Some(pid) {
            return Err("WorkBuddy 原进程已变化，未转向其它实例".into());
        }
        check_workbuddy_round(agent, current)
    };
    let started = Instant::now();
    let mut wake = Wake::new(pid, foreground_process_id());
    let mut pinned: Option<CodexWindow> = None;
    workbuddy_voice_wake::prepare_existing_once(Some(pid), |_| {
        still_same()?;
        if application.isHidden() { let _ = application.unhide(); }
        if !foreground_pid_is(pid) {
            check_workbuddy_round(agent, current)?;
            #[allow(deprecated)] // Also preserve the device-wake hint on older macOS versions.
            let _ = application.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows
                | NSApplicationActivationOptions::ActivateIgnoringOtherApps);
            check_workbuddy_round(agent, current)?;
            let _ = app.set_frontmost(CFBoolean::true_value());
        }
        // The return values above acknowledge requests, not actual foreground.
        Ok(())
    }, |_| {
        let primed = enable_agent_accessibility(&app);
        loop {
            still_same()?;
            wake.observe(foreground_process_id())?;
            let window = match app.windows() {
                Err(_) => Window::Unavailable,
                Ok(list) if list.iter().next().is_none() => {
                    if pinned.is_some() {
                        return Err("WorkBuddy 原窗口已关闭，已停止本次语音输入".into());
                    }
                    Window::Empty
                }
                Ok(list) => {
                    let windows = list.iter().map(|window| CodexWindow {
                        app: app.clone(), window: window.clone(),
                    }).collect::<Vec<_>>();
                    let index = match workbuddy_window_index(&windows) {
                        Ok(index) => index,
                        Err(_) if windows.len() == 1 && !task_window_is_blocked(&windows[0].window)
                            && matches!(ax_string_attribute(&windows[0].window, "AXSubrole").as_str(), "" | "AXUnknown")
                            && started.elapsed() < AGENT_FRONTMOST_TIMEOUT => {
                                // A newly restored Electron window can expose its title
                                // and subrole one or two ticks after it appears.
                                thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
                                continue;
                            }
                        Err(error) => return Err(error),
                    };
                    let target = &windows[index];
                    if pinned.as_ref().is_some_and(|old| old.window != target.window) {
                        return Err("WorkBuddy 主窗口已变化，已停止本次语音输入".into());
                    }
                    let minimized = AXAttribute::new(&CFString::new("AXMinimized"));
                    let is_minimized = target.window.attribute(&minimized).ok()
                        .and_then(|value: CFType| value.downcast::<CFBoolean>()).is_some_and(bool::from);
                    let focused = !is_minimized && ax_element_attribute(&app, "AXFocusedWindow")
                        .as_ref() == Some(&target.window);
                    if pinned.is_none() {
                        pinned = Some(target.clone());
                        if !focused || !foreground_pid_is(pid) {
                            still_same()?;
                            wake.observe(foreground_process_id())?;
                            if is_minimized {
                                let _ = target.window.set_attribute(&minimized, CFBoolean::false_value().into_CFType());
                            }
                            check_workbuddy_round(agent, current)?;
                            let _ = target.window.raise();
                        }
                    }
                    if is_minimized { Window::Minimized }
                    else if focused { Window::Focused }
                    else { Window::Restoring }
                }
            };
            let focused_pid = current_foreground_pid();
            let front = foreground_process_id();
            let elapsed = started.elapsed();
            let step = wake.step(front, focused_pid, window, elapsed)?;
            if step == Step::Ready || elapsed >= AGENT_FRONTMOST_TIMEOUT {
                let ready = step == Step::Ready;
                let reason = if ready { "ready" } else if front != Some(pid) { "not_frontmost" }
                    else if window == Window::Empty { "no_windows" }
                    else if window == Window::Unavailable { "ax_read_failed" }
                    else { "window_not_focused" };
                crate::realtime_chat_log::record("", "workbuddy_wake", serde_json::json!({
                    "stage":"window_readiness", "ok":ready, "elapsedMs":elapsed.as_millis(),
                    "count":usize::from(pinned.is_some()), "reason":reason,
                }));
                if !ready {
                    return Err("未能恢复 WorkBuddy 前台对话窗口，请打开目标对话后重新长按。".into());
                }
                still_same()?;
                return Ok(primed);
            }
            if step == Step::Reopen {
                still_same()?;
                let owner = foreground_process_id();
                wake.observe(owner)?;
                if owner.is_none() || (owner == Some(pid) && front != owner
                    && !matches!(window, Window::Empty | Window::Minimized)) {
                    // The activation finished between sampling and fallback.
                    continue;
                }
                check_workbuddy_round(agent, current)?;
                let requested = reopen_running_application(&application);
                crate::realtime_chat_log::record("", "voice_window_reopen", serde_json::json!({
                    "stage":"reopen", "ok":requested, "elapsedMs":started.elapsed().as_millis(),
                    "reason":match window {
                        Window::Empty => "no_windows",
                        Window::Minimized => "minimized",
                        _ => "not_frontmost",
                    },
                }));
                // LaunchServices success is not proof of activation. Re-check
                // the original PID, window and foreground on the next sample.
            }
            thread::sleep(ACCESSIBILITY_TREE_RETRY_DELAY);
        }
    }, |pid, primed| {
        if primed {
            let mut cache = primed_agent_application_pids().lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            record_agent_accessibility_primed(&mut cache, pid, true);
        }
    })?;
    let _ = app.set_messaging_timeout(1.5);
    Ok(pinned)
}

pub(super) fn begin_voice(
    agent: MacosAgent,
    deep_link: &str,
    session_id: &str,
    session_title: &str,
    workspace_label: &str,
    require_session_match: bool,
) -> Result<MacosComposerState, String> {
    if agent == MacosAgent::DeepSeekHarness { return Err("DeepSeek Harness 仅支持当前可见输入框".into()); }
    if agent == MacosAgent::Orca { return Err(orca_editor::DRAFT_ONLY.into()); }
    let prepared = prepare_existing_workbuddy_for_voice_begin(agent, &|| true)?;
    focus_session(agent, deep_link, session_id, session_title, workspace_label)?;
    let session_title = normalize_text(session_title);
    let deadline = Instant::now() + SESSION_CONFIRM_TIMEOUT;
    let matched = loop {
        let result = find_target(agent, session_id, &session_title);
        if result.is_ok() || !require_session_match || Instant::now() >= deadline {
            break result;
        }
        thread::sleep(Duration::from_millis(50));
    };
    let (target, pin_visible_target) = match matched {
        Ok(target) => (target, false),
        Err(session_match_error) if !require_session_match && agent == MacosAgent::Codex && !session_id.trim().is_empty() => {
            // A successful exact ID deep link has already selected the requested
            // Codex task. Some Codex builds expose neither the active title nor
            // the matching sidebar row through AX; in that case bind the one
            // stable composer now visible in the foreground window. Pinning the
            // element keeps later updates from falling back to title matching.
            let target = find_current_visible_target(agent)
                .map_err(|focus_error| format!("{session_match_error}; {focus_error}"))?;
            (target, true)
        }
        Err(error) => return Err(error),
    };
    if let Some(window) = prepared {
        if window.app != target.app || window.window != target.window {
            return Err("WorkBuddy 目标窗口已变化，已停止本次语音输入".into());
        }
        assert_workbuddy_window(&target.app, &target.window)?;
    }
    focus_composer(&target)?;
    Ok(MacosComposerState {
        orca: None,
        current_task: false,
        last_written_value: None,
        antigravity_paste: antigravity_readback::Paste::Ready,
        agent,
        session_id: session_id.to_string(),
        session_title,
        draft: voice_draft_at_target(&target)?,
        current_visible_target: pin_visible_target.then_some(target),
        task_identity: None,
        confirmation_identity: None,
        native_voice_text: String::new(),
    })
}

// Only explicit dictation Begin may reopen the already selected app. If AX
// had no window to pin, a fresh press must confirm the restored conversation.
fn recover_window_after_failed_voice_begin(agent: MacosAgent) -> Option<String> {
    // WorkBuddy owns its single restore attempt before editor lookup.
    if matches!(agent, MacosAgent::Antigravity | MacosAgent::WorkBuddy)
        || !agent.current_electron() || !unsafe { AXIsProcessTrusted() } {
        return None;
    }
    let bundle = agent_bundle_identifiers(agent)[0];
    let applications = NSRunningApplication::runningApplicationsWithBundleIdentifier(
        &NSString::from_str(bundle),
    );
    let mut live = applications.iter().filter(|app| !app.isTerminated());
    let application = live.next()?;
    let pid = application.processIdentifier();
    if live.next().is_some() || pid <= 0 || !foreground_pid_is(pid) {
        return None;
    }
    let ax = AXUIElement::application(pid);
    let _ = ax.set_messaging_timeout(1.5);
    if !matches!(ax.windows(), Ok(windows) if windows.iter().next().is_none())
        || application.isTerminated() || !foreground_pid_is(pid)
    {
        return None;
    }
    let requested = reopen_running_application(&application);
    crate::realtime_chat_log::record("", "voice_window_reopen", serde_json::json!({
        "stage": "reopen", "ok": requested,
    }));
    Some(if requested {
        format!("已请求恢复 {} 窗口。确认目标对话后，请重新长按 1 键。", agent.label())
    } else {
        format!("{} 已激活但没有可用窗口。请打开目标对话后重新长按 1 键。", agent.label())
    })
}

pub(super) fn begin_current_voice(agent: MacosAgent, current: &dyn Fn() -> bool) -> Result<MacosComposerState, String> {
    if agent == MacosAgent::Orca { return orca_editor::begin(current); }
    let recover = |error| recover_window_after_failed_voice_begin(agent).unwrap_or(error);
    let mut target = if agent == MacosAgent::WorkBuddy {
        let window = prepare_existing_workbuddy_for_voice_begin(agent, current)?;
        find_stable_current_target(agent, false, window, current)?
    } else {
        find_current_visible_target(agent).map_err(recover)?
    };
    if agent == MacosAgent::WorkBuddy {
        assert_workbuddy_window(&target.app, &target.window)?;
        check_workbuddy_round(agent, current)?;
    }
    focus_composer(&target)?;
    let mut antigravity_paste = antigravity_readback::Paste::Ready;
    let identity = if agent == MacosAgent::Antigravity {
        let conversation = antigravity_conversation(&target.composer)
            .ok_or("请打开可见的 Antigravity 对话后重新长按。")?;
        assert_antigravity_target(&target, &conversation)?;
        // One optional snapshot during recording, exclusively for the later
        // physical Confirm. A missing snapshot cannot veto a paste.
        if let Some(snapshot) = antigravity_editor::read(&target.composer, None) {
            target.value = snapshot.raw;
        } else {
            antigravity_paste = antigravity_readback::Paste::ReadyWithoutBaseline;
        }
        assert_antigravity_target(&target, &conversation)?;
        Some(vec![conversation])
    } else if agent == MacosAgent::MiniMax {
        target.value = minimax_read(&target.composer)?.value;
        Some(task_window_identity(&target.window))
    } else {
        (agent == MacosAgent::DeepSeekHarness).then(|| task_window_identity(&target.window))
    };
    Ok(MacosComposerState {
        orca: None,
        current_task: false,
        last_written_value: None,
        antigravity_paste,
        agent,
        session_id: String::new(),
        session_title: String::new(),
        draft: voice_draft_at_target(&target)?,
        current_visible_target: Some(target),
        task_identity: identity,
        confirmation_identity: None,
        native_voice_text: String::new(),
    })
}

fn task_window_identity(window: &AXUIElement) -> Vec<String> {
    let mut labels = vec![cf_string(window.title()).unwrap_or_default()];
    for element in walk_elements(window, |e| element_role(e) == "AXHeading") {
        labels.extend(element_labels(&element));
    }
    labels
}

fn current_task_window_index(windows: &[(String, bool)]) -> Result<usize, &'static str> {
    if windows.iter().any(|(_, blocked)| *blocked) {
        return Err("DESKTOP_TASK_MODAL_OPEN");
    }
    // Codex also exposes nonmodal AXDialog utility windows with editable
    // textareas. They are not conversations, even when larger than the main
    // window. Neither editor count, title, area nor AXMain can disambiguate
    // multiple real conversation windows safely.
    let mut standard = windows.iter().enumerate()
        .filter(|(_, (subrole, _))| subrole == "AXStandardWindow");
    let index = standard.next().map(|(index, _)| index)
        .ok_or("DESKTOP_TASK_MAIN_WINDOW_MISSING")?;
    if standard.next().is_some() {
        return Err("DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS");
    }
    Ok(index)
}

fn task_window_is_blocked(window: &AXUIElement) -> bool {
    let modal: Result<CFType, _> = window.attribute(&AXAttribute::new(&CFString::new("AXModal")));
    let sheets: Result<CFType, _> = window.attribute(&AXAttribute::new(&CFString::new("AXSheets")));
    modal.ok().and_then(|v| v.downcast::<CFBoolean>()).is_some_and(bool::from)
        || sheets.ok().and_then(|v| v.downcast::<CFArray>()).is_some_and(|v| v.len() > 0)
}

#[allow(dead_code)]
fn current_task_window() -> Result<CodexWindow, String> {
    current_task_window_for(MacosAgent::Codex)
}
fn minimax_window(windows: &[CodexWindow]) -> Result<CodexWindow, String> {
    let metadata = windows.iter().map(|w| (
        ax_string_attribute(&w.window, "AXSubrole"), task_window_is_blocked(&w.window)
    )).collect::<Vec<_>>();
    let index = current_task_window_index(&metadata).map_err(str::to_owned)?;
    let target = &windows[index];
    if !cf_string(target.window.title()).is_some_and(|title| is_agent_primary_window_title(MacosAgent::MiniMax, &title)) {
        return Err("请打开 MiniMax Code 主窗口并进入目标对话。".into());
    }
    Ok(target.clone())
}

fn current_task_window_for(agent: MacosAgent) -> Result<CodexWindow, String> {
    // Never launch, navigate, or choose a most-recent thread/window here.
    let windows = agent_windows(agent)?;
    if agent == MacosAgent::MiniMax { return minimax_window(&windows); }
    let metadata = windows.iter().map(|w| (
        ax_string_attribute(&w.window, "AXSubrole"), task_window_is_blocked(&w.window),
    )).collect::<Vec<_>>();
    let index = current_task_window_index(&metadata).map_err(str::to_owned)?;
    Ok(windows[index].clone())
}

#[allow(dead_code)]
pub(super) fn begin_current_task() -> Result<MacosComposerState, String> {
    begin_current_task_for(MacosAgent::Codex)
}
pub(super) fn begin_current_task_for(agent: MacosAgent) -> Result<MacosComposerState, String> {
    if agent == MacosAgent::Orca { return Err(orca_editor::DRAFT_ONLY.into()); }
    let target = find_stable_current_target(agent, true, None, &|| true)?;
    let identity = if agent == MacosAgent::Antigravity {
        let conversation = antigravity_conversation(&target.composer).ok_or("DESKTOP_TASK_TARGET_CHANGED")?;
        assert_antigravity_target(&target, &conversation)?;
        vec![conversation]
    } else {
        task_window_identity(&target.window)
    };
    Ok(MacosComposerState { current_task: true, orca: None, last_written_value: None,
        antigravity_paste: antigravity_readback::Paste::Ready, agent, session_id: String::new(),
        session_title: String::new(), draft: crate::voice_draft::VoiceDraft::new(target.value.clone()),
        current_visible_target: Some(target), task_identity: Some(identity), confirmation_identity: None, native_voice_text: String::new() })
}

/// Rebuild the recording draft around the composer's current value so this
/// utterance appends at the end, even when the original baseline was sent,
/// cleared or edited between recordings.
fn rebase_voice_draft(state: &mut MacosComposerState, current: &str, transcript: &str) -> Option<String> {
    let caret = current.encode_utf16().count();
    let draft = crate::voice_draft::VoiceDraft::at_utf16_caret(current.to_string(), caret).ok()?;
    let desired = draft.desired(transcript);
    state.draft = draft;
    state.draft.last = desired.clone();
    Some(desired)
}

impl MacosComposerState {
    pub(super) fn paste_receipt(&self) -> Option<&'static str> {
        use antigravity_readback::Paste;
        match self.antigravity_paste {
            Paste::Posted => Some("posted"),
            Paste::PostedWithoutBaseline => Some("manual"),
            _ => None,
        }
    }
}

// An unobservable selection is not an empty selection. Keep direct paste for
// editors without AX ranges, but never knowingly insert in the middle of text.
fn caret_before_end(position: Option<(isize, isize)>, count: Option<usize>, base: Option<&str>) -> bool {
    let Some((offset, length)) = position else { return false };
    if length != 0 || offset < 0 { return true; }
    let units = count.or_else(|| base.map(|text| text.trim_end_matches(['\n','\r','\u{200b}','\u{feff}']).encode_utf16().count()));
    units.is_some_and(|n| (offset as usize) < n)
}

fn editor_units(editor: &AXUIElement) -> Option<usize> {
    editor.attribute(&AXAttribute::new(&CFString::new("AXNumberOfCharacters")))
        .ok().and_then(|v: CFType| v.downcast::<CFNumber>()).and_then(|v| v.to_i64())
        .and_then(|n| usize::try_from(n).ok())
}

fn antigravity_suffix(transcript: &str, position: Option<(isize, isize)>, base: Option<&str>) -> Result<String, String> {
    if transcript.trim().is_empty() { return Err("没有识别到可写入的语音。".into()); }
    if position.is_some_and(|(_, length)| length != 0) {
        return Err("Antigravity 仍有选中的文字，已保留原稿。".into());
    }
    let needs_space = match (position, base) {
        (Some((0, _)), _) => false,
        (Some((offset, _)), Some(text)) if text.encode_utf16().count() == offset as usize =>
            !text.ends_with(char::is_whitespace),
        (Some(_), _) => true,
        (None, Some(text)) => !text.is_empty() && !text.ends_with(char::is_whitespace),
        (None, None) => false,
    };
    Ok(if needs_space { format!(" {transcript}") } else { transcript.to_owned() })
}

fn append_antigravity_voice(state: &mut MacosComposerState, transcript: &str) -> Result<String, String> {
    use antigravity_readback::Paste;
    if state.current_task || !matches!(state.antigravity_paste, Paste::Ready | Paste::ReadyWithoutBaseline) {
        return Err(format!("{}，本次录音已尝试写入，未重复粘贴或发送。", crate::ANTIGRAVITY_DRAFT_UNCONFIRMED));
    }
    let target = state.current_visible_target.as_ref().ok_or("Antigravity 输入框不可用。")?;
    let conversation = state.task_identity.as_ref().and_then(|items| items.first())
        .ok_or("Antigravity 会话身份不可用。")?;
    assert_antigravity_target(target, conversation)?;
    focus_composer(target)?;
    let deadline = Instant::now() + CARET_READBACK_TIMEOUT;
    loop {
        assert_antigravity_target(target, conversation)?;
        if assert_submission_focus(target).is_ok() { break; }
        if Instant::now() >= deadline { return Err("Antigravity 输入框未获得焦点，未执行粘贴。".into()); }
        thread::sleep(Duration::from_millis(25));
    }
    // Let the native editor collapse the selection at document end. Never
    // index into a possibly stale AXValue, select all or replace the draft.
    const MAC_KEYCODE_DOWN: u16 = 125;
    post_workbuddy_key(&target.app, MAC_KEYCODE_DOWN, CGEventFlags::CGEventFlagCommand)?;
    thread::sleep(Duration::from_millis(35));
    assert_antigravity_target(target, conversation)?;
    assert_submission_focus(target)?;
    let known = state.antigravity_paste == Paste::Ready;
    let base = known.then_some(state.draft.base.as_str());
    let mut position = current_composer_selection(&target.composer);
    let mut count = editor_units(&target.composer);
    if caret_before_end(position, count, base) {
        // Reposition only. Never paste twice or use the length to select text.
        post_workbuddy_key(&target.app, MAC_KEYCODE_DOWN, CGEventFlags::CGEventFlagCommand)?;
        thread::sleep(KEYBOARD_READBACK_DELAY);
        assert_antigravity_target(target, conversation)?;
        assert_submission_focus(target)?;
        position = current_composer_selection(&target.composer);
        count = editor_units(&target.composer).or(count);
        if position.is_none() || caret_before_end(position, count, base) {
            return Err("Antigravity 光标未移至末尾，已保留原稿。".into());
        }
    }
    let suffix = antigravity_suffix(transcript, position, base)?;
    let mut snapshot = PasteboardSnapshot::capture()?;
    let result = (|| -> Result<(), String> {
        snapshot.set_text(&suffix)?;
        assert_antigravity_target(target, conversation)?;
        assert_submission_focus(target)?;
        let final_position = current_composer_selection(&target.composer);
        if caret_before_end(final_position, editor_units(&target.composer).or(count), base)
            || (position.is_some() && final_position != position) {
            return Err("Antigravity 光标已变化，已保留原稿。".into());
        }
        snapshot.verify_written()?;
        if !state.antigravity_paste.begin() {
            return Err(crate::ANTIGRAVITY_DRAFT_UNCONFIRMED.to_owned());
        }
        post_workbuddy_key(&target.app, MAC_KEYCODE_V, CGEventFlags::CGEventFlagCommand)
            .map_err(|_| format!("{}，定向粘贴结果未知，未重试。", crate::ANTIGRAVITY_DRAFT_UNCONFIRMED))?;
        // Allow the target process to consume the pasteboard before restoring
        // it. No readback loop or second paste, regardless of the AX cache.
        thread::sleep(KEYBOARD_READBACK_DELAY);
        Ok(())
    })();
    snapshot.restore();
    result?;
    state.antigravity_paste.posted(known);
    state.draft.last = format!("{}{suffix}", state.draft.base);
    Ok(state.draft.last.clone())
}

// Only a separate explicit confirmation can reach this point. A key event
// alone proves neither delivery nor permission to send unseen prior text.
fn verify_posted_antigravity_draft(state: &mut MacosComposerState) -> Result<(), String> {
    use antigravity_readback::Paste;
    if state.antigravity_paste == Paste::PostedWithoutBaseline {
        return Err("无法核对原草稿，未发送。请在 Antigravity 中查看输入框。".into());
    }
    if state.antigravity_paste != Paste::Posted { return Ok(()); }
    let target = state.current_visible_target.as_ref().ok_or("Antigravity 输入框不可用。")?;
    let conversation = state.task_identity.as_ref().and_then(|items| items.first())
        .ok_or("Antigravity 会话身份不可用。")?;
    let started = Instant::now();
    let deadline = started + antigravity_readback::BUDGET;
    let receipt = antigravity_readback::verify(
        &state.draft.base,
        &state.draft.last,
        || {
            assert_antigravity_target(target, conversation).map_err(|_| ())?;
            assert_submission_focus(target).map_err(|_| ())?;
            let current = antigravity_editor::read(&target.composer, Some(&state.draft.base));
            if Instant::now() > deadline { return Ok(None); }
            Ok(current)
        },
        || {
            let pause = Duration::from_millis(40);
            if Instant::now() + pause >= deadline { return false; }
            thread::sleep(pause);
            true
        },
    ).and_then(|receipt| {
        assert_antigravity_target(target, conversation).map_err(|_| "target_changed")?;
        assert_submission_focus(target).map_err(|_| "target_changed")?;
        Ok(receipt)
    });
    let outcome = match &receipt { Ok(r) => r.kind, Err(reason) => *reason };
    crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
        "stage": "antigravity_readback", "ok": receipt.is_ok(),
        "source": receipt.as_ref().map(|r| r.reading.source.name()).unwrap_or("unknown"),
        "state": outcome, "elapsedMs": started.elapsed().as_millis() as u64,
    }));
    let receipt = receipt.map_err(|_| "无法核对 Antigravity 原对话与完整草稿，未发送。".to_owned())?;
    state.antigravity_paste = Paste::Verified(receipt.reading.source);
    state.last_written_value = Some(receipt.reading.raw);
    Ok(())
}

// Only MiniMax's own TipTap textarea is eligible. Keep the document and
// draft captured at Begin; never rebase this utterance onto a different tab.
fn minimax_read(editor: &AXUIElement) -> Result<minimax_append::Reading, String> {
    let raw = read_desktop_editor_draft(editor)?;
    let units = editor_units(editor);
    let selection = if let Some(range) = current_composer_selection(editor) {
        Some(range)
    } else {
        let ranges = editor.attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRanges")))
            .ok().and_then(|v: CFType| v.downcast::<CFArray>());
        match ranges {
            Some(all) if all.len() > 1 => return Err(minimax_append::CARET.into()),
            Some(all) if all.len() == 1 => {
                let raw_range = all.get_all_values()[0];
                if raw_range.is_null() { return Err(minimax_append::CARET.into()); }
                let range = unsafe { CFType::wrap_under_get_rule(raw_range) };
                composer_selection_range(&range)
            }
            _ => None,
        }
    };
    let description = cf_string(editor.description());
    let hint = cf_string(editor.placeholder_value());
    let empty_paragraph = editor.children().ok().is_some_and(|children| {
        if children.len() != 1 { return false; }
        let Some(child) = children.iter().next() else { return false; };
        let classes = composer_dom_metadata(&child);
        classes.iter().any(|s| s == "is-empty") && classes.iter().any(|s| s == "is-editor-empty")
    });
    Ok(minimax_append::Reading::from_editor(raw, units, selection, description.as_deref(),
        empty_paragraph, hint.as_deref()))
}

fn append_minimax_voice(target: &ComposerTarget, identity: &[String], transcript: &str,
    current: &dyn Fn() -> bool) -> Result<String, String> {
    append_tiptap_voice(target, transcript, current,
        || composer_page::allows(target.agent, &target.composer),
        || task_window_identity(&target.window) == identity)
}

// Both desktop clients use TipTap. The candidate, document and conversation
// checks remain specific to each host. Only the append/receipt path is shared.
fn append_tiptap_voice(target: &ComposerTarget, transcript: &str, current: &dyn Fn() -> bool,
    editor_matches: impl Fn() -> bool, identity_matches: impl Fn() -> bool) -> Result<String, String> {
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(target.app.as_concrete_TypeRef(), &mut pid) } != kAXErrorSuccess || pid <= 0 {
        return Err("无法确认 MiniMax Code 输入进程".into());
    }
    let verify = || {
        if !current() || !agent_is_frontmost(target.agent)
            || ax_element_attribute(&target.app, "AXFocusedWindow").as_ref() != Some(&target.window)
            || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer)
            || !editor_matches() {
            return Err(minimax_append::FOCUS.to_owned());
        }
        Ok(())
    };
    let verify_document = || {
        if !identity_matches() { return Err(minimax_append::FOCUS.to_owned()); }
        verify()
    };
    let started = Instant::now();
    let ready = verify_document();
    crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
        "stage": "find_target", "elapsedMs": started.elapsed().as_millis() as u64,
        "ok": ready.is_ok(),
    }));
    ready?;
    let source = CGEventSource::new(CGEventSourceStateID::Private)
        .map_err(|_| "MiniMax Code 定向输入不可用".to_owned())?;
    let mut caret_state = "unknown";
    let mut reposition = "none";
    let result = minimax_append::append(&target.value, transcript,
        |before_post| {
            // Walk the window before taking the final value/selection pair;
            // avoid a slow tree traversal between the guard and the key event.
            if before_post { verify_document()?; } else { verify()?; }
            let frame = minimax_read(&target.composer)?;
            caret_state = match frame.selection {
                _ if frame.placeholder => "placeholder",
                None if frame.caret() == Some(0) => "empty",
                None => "missing",
                Some((_, len)) if len != 0 => "selection",
                _ if frame.editable(false).is_some() => "end",
                _ if frame.editable(true).is_some() => "terminal_break",
                _ => "offset",
            };
            Ok(frame)
        },
        |prior, native| {
            reposition = if native { "native_end" } else { "ax_range" };
            verify_document()?;
            let fresh = minimax_read(&target.composer)?;
            if fresh.raw != prior.raw || fresh.value != prior.value || fresh.placeholder != prior.placeholder {
                return Err(minimax_append::CHANGED.into());
            }
            if fresh.selection.is_some_and(|(_, length)| length != 0) {
                return Err(minimax_append::CARET.into());
            }
            if fresh.editable(false).is_some() { return Ok(()); }
            if fresh.selection.is_none() {
                let selected = target.composer.attribute(&AXAttribute::new(&CFString::new("AXSelectedText")))
                    .ok().and_then(|v: CFType| v.downcast::<CFString>());
                if !selected.is_some_and(|s| s.to_string().is_empty()) {
                    return Err(minimax_append::CARET.into());
                }
            }
            verify()?;
            if native {
                // A single PID-targeted Cmd+Down moves the insertion point
                // without selecting or replacing the existing draft.
                const DOWN: u16 = 125;
                return post_workbuddy_key(&target.app, DOWN, CGEventFlags::CGEventFlagCommand)
                    .map_err(|_| minimax_append::CARET.to_owned());
            }
            let range = CFRange::init(isize::try_from(fresh.full_end()).map_err(|_| minimax_append::CARET)?, 0);
            let ptr = unsafe { AXValueCreate(kAXValueTypeCFRange, &range as *const CFRange as *const c_void) };
            if ptr.is_null() { return Err(minimax_append::CARET.into()); }
            let value = unsafe { CFType::wrap_under_create_rule(ptr as _) };
            target.composer.set_attribute(&AXAttribute::new(&CFString::new("AXSelectedTextRange")), value)
                .map_err(|_| minimax_append::CARET.to_owned())
        },
        |part| {
            let key = |down| {
                let event = CGEvent::new_keyboard_event(source.clone(), 0, down)
                    .map_err(|_| "MiniMax Code 定向输入不可用".to_owned())?;
                event.set_flags(CGEventFlags::CGEventFlagNull);
                event.set_string(part);
                Ok::<_, String>(event)
            };
            let events = [key(true)?, key(false)?];
            verify()?;
            for event in events { event.post_to_pid(pid); }
            Ok(())
        },
        || thread::sleep(Duration::from_millis(25)),
    );
    // Labels only, no draft, selection contents, window name or transcript.
    crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
        "stage": if target.agent == MacosAgent::Orca { "orca_caret" } else { "minimax_caret" },
        "ok": result.is_ok(), "state": caret_state,
        "source": reposition, "elapsedMs": started.elapsed().as_millis() as u64,
    }));
    result
}

pub(super) fn update_voice(state: &mut MacosComposerState, text: &str, current: &dyn Fn() -> bool) -> Result<String, String> {
    if state.agent == MacosAgent::Orca { return orca_editor::update(state, text, current); }
    check_workbuddy_round(state.agent, current)?;
    if state.agent == MacosAgent::Antigravity { return append_antigravity_voice(state, text); }
    if state.agent == MacosAgent::MiniMax && !state.current_task {
        // One final transcript only. Do not enter the generic Electron
        // rebase/replace path, even if focus or the draft has changed.
        let target = state.current_visible_target.as_ref().ok_or(minimax_append::FOCUS)?;
        let identity = state.task_identity.as_deref().ok_or(minimax_append::FOCUS)?;
        let actual = append_minimax_voice(target, identity, text, current)
            .map_err(|e| format!("MiniMax Code macOS 前台语音更新失败: {e}"))?;
        state.confirmation_identity = Some(identity.to_vec());
        state.draft.last = actual.clone();
        state.last_written_value = Some(actual.clone());
        return Ok(actual);
    }
    if state.agent == MacosAgent::Codex && state.draft.caret_after(text).is_some() {
        return insert_codex_voice_once(state, text);
    }
    let raw_text = text.to_string();
    let mut text = state.draft.desired(text);
    let mut last_error = String::new();
    // An uncertain native paste must never be repeated: a delayed first paste
    // could otherwise duplicate the utterance on top of the retry.
    /* Electron paste is not retried blindly, but DeepSeek Harness may read a
     * stale cached draft value; one retry after dropping that cache is safe
     * because nothing was written yet (readback mismatch aborts before the
     * key events). */
    let attempts = if state.agent.current_electron() {
        if state.agent == MacosAgent::DeepSeekHarness { 2 } else { 1 }
    } else {
        2
    };
    for _ in 0..attempts {
        let find_started = std::time::Instant::now();
        let found = find_voice_target(state);
        crate::realtime_chat_log::record("", "voice_write_timing", serde_json::json!({
            "stage": "find_target", "elapsedMs": find_started.elapsed().as_millis() as u64,
            "ok": found.is_ok(),
        }));
        match found.and_then(|target| {
            /* Window identity costs another AX round-trip on Electron and is
             * only used as a confirmation hint; DeepSeek Harness skips it. */
            let want_identity = state.agent.current_electron()
                && state.agent != MacosAgent::DeepSeekHarness;
            let identity_before = want_identity.then(|| task_window_identity(&target.window));
            let can_update = state.draft.can_update(&target.value, &text)
                || (!state.draft.last.is_empty()
                    && desktop_rich_editor_value_matches(state.agent, &target.value, &state.draft.last));
            if !can_update {
                /* The draft baseline drifted from what the composer actually holds
                 * (previous draft was sent, cleared or edited). Rebuild the draft
                 * around the current value and append at its end instead of
                 * discarding this utterance. */
                if let Some(rebased) = rebase_voice_draft(state, &target.value, &raw_text) {
                    text = rebased;
                } else {
                    if let Ok(mut cached) = LAST_DSH_WRITTEN.lock() { *cached = None; }
                    return Err("输入框已被手动修改，已停止更新本段语音以保留原文".into());
                }
            }
            if state.agent == MacosAgent::DeepSeekHarness
                && current_electron_append_suffix(&target.value, &text).is_none() {
                /* The baseline and the composer drifted apart (draft sent, cleared
                 * or edited between utterances). Rebuild around the current value
                 * and retry instead of discarding the utterance. */
                match rebase_voice_draft(state, &target.value, &raw_text) {
                    Some(rebased)
                        if current_electron_append_suffix(&target.value, &rebased).is_some() => {
                        text = rebased;
                    }
                    _ => return Err(
                        "DeepSeek Harness 本次语音不是追加更新，已保留原草稿且未写入".into()),
                }
            }
            if !desktop_rich_editor_value_matches(target.agent, &target.value, &text) {
                match replace_composer_text(&target, &text, current) {
                    Ok(()) => {}
                    Err(error) => {
                        if let Ok(mut cached) = LAST_DSH_WRITTEN.lock() { *cached = None; }
                        return Err(error);
                    }
                }
            }
            state.last_written_value = Some(text.clone());
            if target.agent == MacosAgent::DeepSeekHarness {
                if let Ok(mut cached) = LAST_DSH_WRITTEN.lock() { *cached = Some(text.clone()); }
            }
            let identity_after = want_identity.then(|| task_window_identity(&target.window));
            Ok((target, stable_confirmation_identity(identity_before, identity_after)))
        }) {
            Ok((_target, confirmation_identity)) => {
                state.draft.last = text.clone();
                // Recording proof only: no new input/focus gate. Changed or
                // missing identity leaves self-client confirm restore disabled.
                state.confirmation_identity = confirmation_identity;
                return Ok(text);
            }
            Err(error) => {
                if error.contains("DESKTOP_TASK_READBACK_CHANGED") {
                    if let Ok(mut cached) = LAST_DSH_WRITTEN.lock() { *cached = None; }
                }
                last_error = error;
                thread::sleep(Duration::from_millis(40));
            }
        }
    }
    Err(format!(
        "{} macOS 前台语音更新失败: {last_error}",
        state.agent.label()
    ))
}

fn deepseek_busy_submit_kind(label: &str) -> Option<&'static str> {
    match label.trim().to_ascii_lowercase().as_str() {
        "queue message" | "排队发送" => Some("queue"),
        "steer message" | "插话发送" => Some("steer"),
        _ => None,
    }
}

fn send_button_label_score(agent: MacosAgent, labels: &[String]) -> Option<u8> {
    let labels = labels
        .iter()
        .map(|label| label.to_lowercase())
        .collect::<Vec<_>>();
    if agent == MacosAgent::MiniMax {
        let mut visible = labels.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).peekable();
        return (visible.peek().is_some() && visible.all(|label|
            matches!(label, "send" | "send message" | "发送" | "发送消息"))).then_some(0);
    }
    if agent == MacosAgent::DeepSeekHarness {
        if labels.iter().any(|label| matches!(label.as_str(), "stop" | "stop generating" | "停止" | "停止生成")) {
            return None;
        }
        if labels.iter().any(|label| deepseek_busy_submit_kind(label).is_some()) {
            return Some(1);
        }
    }
    if labels
        .iter()
        .any(|label| matches!(label.as_str(), "send" | "submit" | "发送" | "提交"))
    {
        return Some(0);
    }
    // Codex changes the same composer-adjacent submit control from “Send” to
    // “Queue” or “Steer” while a turn is running. These exact labels are safe
    // to accept because geometry and unchanged-draft guards are still applied;
    // deliberately do not accept “Stop” or broad queue substrings.
    if labels.iter().any(|label| {
        matches!(
            label.as_str(),
            "queue" | "steer" | "排队" | "引导" | "加入队列" | "排入队列" | "加入佇列" | "排入佇列"
        )
    }) {
        return Some(1);
    }
    if labels.iter().any(|label| {
        ["send message", "submit message", "发送消息", "發送訊息", "提交消息"]
            .iter()
            .any(|needle| label.contains(needle))
    }) {
        return Some(2);
    }
    None
}

fn desktop_editor_container(agent: MacosAgent, editor: &AXUIElement) -> Option<AXUIElement> {
    let marker = match agent {
        MacosAgent::DoubaoWork => "guidance-input-content",
        MacosAgent::QianwenWork => "group/composer",
        MacosAgent::MimoDesktop => "composer",
        MacosAgent::Trae => "chat-input-v2-editor-part",
        MacosAgent::Qoder => "group/chat-composer",
        _ => return None,
    };
    composer_page::container(editor, marker)
}

fn desktop_send_control(agent: MacosAgent, node: &AXUIElement) -> bool {
    if element_role(node) != "AXButton" { return false; }
    let labels = element_labels(node);
    if labels.iter().any(|label| matches!(label.to_lowercase().as_str(),
        "停止" | "停止生成" | "停止执行" | "正在停止生成" | "正在提交" | "stop" | "stop generating" | "stopping generation" | "stop execution" | "submitting" | "cancel" | "取消")) { return false; }
    match agent {
        MacosAgent::MimoDesktop => composer_dom_metadata(node).iter().any(|class| class == "send-btn")
            && (labels.iter().all(|label| label.trim().is_empty()) || send_button_label_score(agent, &labels).is_some()),
        MacosAgent::DoubaoWork => send_button_label_score(agent, &labels) == Some(0)
            && node.parent().ok().is_some_and(|parent| composer_dom_metadata(&parent).iter().any(|class| class == "send-btn-wrapper")),
        MacosAgent::Trae => composer_dom_metadata(node).iter().any(|class| class == "chat-input-v2-send-button")
            && (labels.iter().all(|label| label.trim().is_empty()) || send_button_label_score(agent, &labels).is_some()),
        MacosAgent::QianwenWork => send_button_label_score(agent, &labels).is_some()
            || labels.iter().any(|label| matches!(label.trim(), "傳送訊息" | "メッセージを送信"))
            || (composer_dom_metadata(node).iter().any(|class| matches!(class.as_str(), "SendButton-send" | "conversation-composer-compact-send"))
                && labels.iter().all(|label| label.trim().is_empty())),
        MacosAgent::Qoder => send_button_label_score(agent, &labels).is_some(),
        _ => false,
    }
}

fn send_button_score(agent: MacosAgent, element: &AXUIElement) -> Option<u8> {
    send_button_label_score(agent, &element_labels(element))
}

fn send_button_bounds_match_composer(
    composer: (i64, i64, i64, i64),
    button: (i64, i64, i64, i64),
) -> bool {
    let (composer_x, composer_y, composer_width, composer_height) = composer;
    let (button_x, button_y, button_width, button_height) = button;
    if composer_width <= 0 || composer_height <= 0 || button_width <= 0 || button_height <= 0 {
        return false;
    }

    let composer_right = composer_x.saturating_add(composer_width);
    let composer_bottom = composer_y.saturating_add(composer_height);
    let button_right = button_x.saturating_add(button_width);
    let button_center_x = button_x.saturating_add(button_width / 2);
    let button_center_y = button_y.saturating_add(button_height / 2);
    let vertical_margin = composer_height.clamp(24, 56);

    // Codex and Claude place the send control inside, or immediately to the
    // right of, the bottom composer. Image-result cards can also expose a
    // generic “Send” action, but it is vertically separated from the composer.
    button_center_y >= composer_y.saturating_sub(vertical_margin)
        && button_center_y <= composer_bottom.saturating_add(vertical_margin)
        && button_right >= composer_x.saturating_sub(24)
        && button_x <= composer_right.saturating_add(120)
        && button_center_x >= composer_x.saturating_add(composer_width / 3)
}

fn elements_share_near_ancestor(left: &AXUIElement, right: &AXUIElement) -> bool {
    let left_ancestors = ancestors(left);
    let right_ancestors = ancestors(right);
    left_ancestors.iter().take(5).any(|left_ancestor| {
        right_ancestors
            .iter()
            .take(5)
            .any(|right_ancestor| right_ancestor == left_ancestor)
    })
}

fn send_button_matches_composer(button: &AXUIElement, composer: &AXUIElement) -> bool {
    match (rounded_bounds(composer), rounded_bounds(button)) {
        (Some(composer_bounds), Some(button_bounds)) => {
            send_button_bounds_match_composer(composer_bounds, button_bounds)
        }
        _ => elements_share_near_ancestor(button, composer),
    }
}

fn press_enter(agent: MacosAgent, app: &AXUIElement) -> Result<(), String> {
    let result = unsafe { AXUIElementPostKeyboardEvent(app.as_concrete_TypeRef(), 13, 36, true) };
    if result != kAXErrorSuccess {
        return Err(format!(
            "COMPOSER_SUBMIT_UNCONFIRMED: {} macOS Enter 按键按下结果未确认: {}",
            agent.label(),
            error_string(result)
        ));
    }
    let result = unsafe { AXUIElementPostKeyboardEvent(app.as_concrete_TypeRef(), 13, 36, false) };
    if result == kAXErrorSuccess {
        Ok(())
    } else {
        Err(format!(
            "COMPOSER_SUBMIT_UNCONFIRMED: {} macOS Enter 按键释放结果未确认: {}",
            agent.label(),
            error_string(result)
        ))
    }
}

#[allow(dead_code)]
fn press_unique_send_button(target: &ComposerTarget, allow_queue: bool) -> Result<bool, String> {
    press_unique_submission(target, allow_queue).map(|mode| mode.is_some())
}

fn submission_kind(agent: MacosAgent, labels: &[String]) -> &'static str {
    if agent == MacosAgent::DeepSeekHarness {
        if let Some(kind) = labels.iter().find_map(|label| deepseek_busy_submit_kind(label)) {
            return kind;
        }
    }
    if labels.iter().any(|label| matches!(label.to_lowercase().as_str(),"steer"|"引导")) { "steer" }
    else if send_button_label_score(agent, labels)==Some(1) { "queue" }
    else { "send" }
}

fn assert_submission_focus(target: &ComposerTarget) -> Result<(), String> {
    if !composer_page::allows(target.agent, &target.composer)
        || !agent_is_frontmost(target.agent)
        || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer)
        || ax_element_attribute(&target.app, "AXFocusedWindow").as_ref() != Some(&target.window)
    {
        return Err("发送前焦点已变化，未执行发送".into());
    }
    Ok(())
}

fn assert_submission_target(target: &ComposerTarget) -> Result<(), String> {
    assert_submission_focus(target)?;
    if composer_value(&target.composer) != target.value {
        return Err("发送前焦点或草稿已变化，未执行发送".into());
    }
    Ok(())
}

fn submit_once(
    button: impl FnOnce() -> Result<Option<&'static str>, String>,
    enter: impl FnOnce() -> Result<(), String>,
) -> Result<&'static str, String> {
    match button()? {
        Some(mode) => Ok(mode),
        None => { enter()?; Ok("enter") }
    }
}

fn press_unique_submission(target: &ComposerTarget, allow_queue: bool) -> Result<Option<&'static str>, String> {
    press_native_submission(target, allow_queue, true)
}

fn press_native_submission(target: &ComposerTarget, allow_queue: bool, check_value: bool) -> Result<Option<&'static str>, String> {
    focus_composer(target)?;
    if matches!(target.agent, MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::Trae | MacosAgent::MimoDesktop | MacosAgent::Qoder) {
        let container = desktop_editor_container(target.agent, &target.composer)
            .ok_or("发送前无法确认当前对话输入区")?;
        let candidates = walk_elements(&container, |node|
            desktop_send_control(target.agent, node) && element_is_enabled(node) && element_supports_press(node)
                && composer_page::same_document(&target.composer, node));
        let [button] = candidates.as_slice() else { return Err("当前对话的发送按钮不可用或无法唯一确认".into()); };
        if check_value { assert_submission_target(target)?; }
        else { assert_submission_focus(target)?; }
        button.press().map_err(|err| format!("COMPOSER_SUBMIT_UNCONFIRMED: 发送按钮执行结果未确认：{err}"))?;
        return Ok(Some("send"));
    }
    let mut buttons = walk_elements(&target.window, |element| {
        element_role(element) == "AXButton"
            && element_is_enabled(element)
            && element_supports_press(element)
            && send_button_score(target.agent, element).is_some()
            && send_button_matches_composer(element, &target.composer)
            && composer_page::same_document(&target.composer, element)
    })
    .into_iter()
    .filter_map(|button| send_button_score(target.agent, &button).map(|score| (score, button)))
    .collect::<Vec<_>>();
    buttons.sort_by_key(|(score, _)| *score);
    if !allow_queue && buttons.iter().any(|(score, _)| *score == 1) {
        return Err("DESKTOP_TASK_TARGET_BUSY".into());
    }
    let best_score = buttons.first().map(|(score, _)| *score);
    let best = buttons
        .iter()
        .filter(|(score, _)| Some(*score) == best_score)
        .collect::<Vec<_>>();
    if best.len() == 1 {
        if check_value { assert_submission_target(target)?; }
        else { assert_submission_focus(target)?; }
        let mode=submission_kind(target.agent, &element_labels(&best[0].1));
        best[0]
            .1
            .press()
            .map_err(|error| format!("COMPOSER_SUBMIT_UNCONFIRMED: {} macOS 发送按钮执行失败: {error}", target.agent.label()))?;
        Ok(Some(mode))
    } else if best.is_empty() && target.agent == MacosAgent::MiniMax {
        return Err("未找到可确认的 MiniMax Code 发送按钮，请手动发送。".into());
    } else if best.is_empty() {
        Ok(None)
    } else {
        Err(format!(
            "{} macOS 主输入框附近存在多个可用发送按钮",
            target.agent.label()
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SubmitReadback {
    Confirmed,
    DraftUnchanged,
    ComposerChanged,
}

#[allow(dead_code)]
fn submit_readback(value: &str, submitted_text: &str) -> SubmitReadback {
    if value.is_empty() {
        SubmitReadback::Confirmed
    } else if value == submitted_text {
        SubmitReadback::DraftUnchanged
    } else {
        SubmitReadback::ComposerChanged
    }
}

fn submit_failure_diagnostic(state: &MacosComposerState, submitted_text: &str) -> String {
    let Some(pinned) = state.current_visible_target.as_ref() else {
        return "没有固定输入框".into();
    };
    let window = CodexWindow { app: pinned.app.clone(), window: pinned.window.clone() };
    let candidates = composer_candidates(state.agent, &window);
    let focus = ax_element_attribute(&pinned.app, "AXFocusedUIElement");
    // A missing AX value must not be mistaken for a cleared editor. This is
    // diagnostic only; it does not rebind a target or attempt submission.
    let raw = pinned.composer.value().ok().and_then(|value| value.downcast::<CFString>())
        .map(|value| value.to_string());
    let value = raw.as_ref().map(|value| normalize_element_composer_value(&pinned.composer, value));
    format!("候选数={}；原框仍在候选={}；焦点仍在原框={}；原框可读={}；原框长度={:?}；原框为空={:?}；原框仅换行={:?}；原文仍在={:?}",
        candidates.len(), candidates.iter().any(|(element, _)| element == &pinned.composer),
        focus.as_ref() == Some(&pinned.composer), value.is_some(),
        value.as_ref().map(|value| value.encode_utf16().count()),
        value.as_ref().map(|value| value.is_empty()), value.as_ref().map(|value| value == "\n"),
        value.as_ref().map(|value| value == submitted_text))
}

#[allow(dead_code)]
fn codex_successor_is_clear(same_identity: bool, old_still_present: bool, focused_owned: bool, value: Option<&str>) -> bool {
    same_identity && !old_still_present && focused_owned
        && value.is_some_and(|value| value.is_empty() || value == "\n")
}

#[allow(dead_code)]
fn cleared_codex_submit_successor(state: &MacosComposerState, identity: &[String]) -> Result<AXUIElement, String> {
    let pinned = state.current_visible_target.as_ref().ok_or("发送前未固定输入框")?;
    let window = agent_windows(state.agent)?.into_iter()
        .find(|window| window.window == pinned.window).ok_or("发送后原窗口已不存在")?;
    let same_identity = task_window_identity(&window.window) == identity;
    let candidates = composer_candidates(state.agent, &window);
    let old_still_present = candidates.iter().any(|(element, _)| element == &pinned.composer);
    let focused = ax_element_attribute(&window.app, "AXFocusedUIElement");
    let (successor, _) = select_window_composer(state.agent, &window, candidates)?;
    let focused_owned = focused.as_ref() == Some(&successor)
        && element_in_window(&successor, &window.window);
    let value = successor.value().ok().and_then(|value| value.downcast::<CFString>())
        .map(|value| normalize_element_composer_value(&successor, &value.to_string()));
    if codex_successor_is_clear(same_identity, old_still_present, focused_owned, value.as_deref()) {
        Ok(successor)
    } else {
        Err(format!("发送后新框尚未确认：对话标识一致={same_identity}；原框仍在={old_still_present}；新框焦点归属一致={focused_owned}；新框可读={}；新框长度={:?}",
            value.is_some(), value.as_ref().map(|value| value.encode_utf16().count())))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PostSubmitValue { Clear, Unchanged, Changed, Unproven }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PostSubmitError { ScopeChanged, Unavailable }
fn post_submit_value(raw: Option<&str>, characters: Option<i64>, exact_hint: bool, send_disabled: bool, submitted: &str) -> PostSubmitValue {
    let Some(raw) = raw else { return PostSubmitValue::Unproven; };
    if characters.is_some_and(|n|n<0) { return PostSubmitValue::Unproven; }
    let text=raw.replace("\r\n","\n");
    let text=text.trim_start_matches('\u{feff}');
    if text.is_empty() {
        return if characters.is_some_and(|n|n>0) && !send_disabled { PostSubmitValue::Unproven } else { PostSubmitValue::Clear };
    }
    // Chromium can expose structural paragraph/sentinel text for its empty
    // editor. Require an independent empty-state signal, not just trim().
    let sentinel_only=text.chars().all(|c|matches!(c,'\n'|'\r'|'\u{feff}'|'\u{200b}'));
    if sentinel_only {
        return if characters==Some(0) || send_disabled { PostSubmitValue::Clear } else { PostSubmitValue::Unproven };
    }
    if text==submitted { return PostSubmitValue::Unchanged; }
    // The old draft plus a transient paragraph break is not a receipt, nor a
    // reason to submit again. Wait for actual stable clear evidence.
    if text.strip_prefix(submitted).is_some_and(|tail| !tail.is_empty() && tail.chars().all(|c|matches!(c,'\n'|'\r'|'\u{feff}'|'\u{200b}'))) {
        return PostSubmitValue::Unproven;
    }
    if exact_hint {
        return if characters==Some(0) { PostSubmitValue::Clear } else { PostSubmitValue::Unproven };
    }
    PostSubmitValue::Changed
}
fn post_submit_scope(same_app_window: bool, same_conversation: bool, original_editor: bool, focused_owned_successor: bool) -> bool {
    same_app_window && same_conversation && (original_editor || focused_owned_successor)
}
fn observe_submit_readback(target:&ComposerTarget, submitted:&str, identity:&[String]) -> Result<(AXUIElement,PostSubmitValue),PostSubmitError> {
    let windows=agent_windows(target.agent).map_err(|_|PostSubmitError::Unavailable)?;
    let window=windows.into_iter().find(|window|window.window==target.window && window.app==target.app)
        .ok_or(PostSubmitError::ScopeChanged)?;
    let same_window=agent_is_frontmost(target.agent)
        && ax_element_attribute(&window.app,"AXFocusedWindow").as_ref()==Some(&window.window)
        && !task_window_is_blocked(&window.window);
    if !same_window || task_window_identity(&window.window)!=identity { return Err(PostSubmitError::ScopeChanged); }
    let candidates=composer_candidates(target.agent, &window).into_iter()
        .filter(|(element,_)|composer_is_visible(element,&window)).collect::<Vec<_>>();
    let old_present=candidates.iter().any(|(element,_)|element==&target.composer);
    let (editor,_)=if old_present {
        candidates.into_iter().find(|(element,_)|element==&target.composer).ok_or(PostSubmitError::Unavailable)?
    } else {
        select_window_composer(target.agent,&window,candidates).map_err(|_|PostSubmitError::Unavailable)?
    };
    let focused_owned=ax_element_attribute(&window.app,"AXFocusedUIElement").as_ref()==Some(&editor)
        && element_in_window(&editor, &window.window);
    if !post_submit_scope(same_window,true,old_present,focused_owned) { return Err(PostSubmitError::ScopeChanged); }
    // Read-only: do not refocus, rebind, cancel, or write to a successor editor.
    let raw=editor.value().ok().and_then(|v|v.downcast::<CFString>()).map(|v|v.to_string());
    let characters=editor.attribute(&AXAttribute::new(&CFString::new("AXNumberOfCharacters")))
        .ok().and_then(|v:CFType|v.downcast::<CFNumber>()).and_then(|v|v.to_i64());
    if matches!(target.agent, MacosAgent::DoubaoWork | MacosAgent::QianwenWork | MacosAgent::MiniMax | MacosAgent::Trae | MacosAgent::Qoder) {
        let value = raw.as_deref().map(|text| normalize_element_composer_value(&editor, text));
        let status = match value.as_deref() {
            Some("") => PostSubmitValue::Clear,
            Some(text) if desktop_rich_editor_value_matches(target.agent, text, submitted) => PostSubmitValue::Unchanged,
            Some(_) => PostSubmitValue::Changed,
            None => PostSubmitValue::Unproven,
        };
        return Ok((editor, status));
    }
    let buttons=walk_elements(&window.window,|button|element_role(button)=="AXButton"
        && send_button_score(target.agent, button).is_some() && send_button_matches_composer(button,&editor));
    // Missing AXEnabled is not disabled; ambiguous controls prove nothing.
    let send_disabled=buttons.len()==1 && buttons[0].enabled().ok().map(bool::from)==Some(false);
    let exact_hint=raw.as_ref().is_some_and(|raw|composer_value_is_hint(raw,&element_hint_texts(&editor, characters)));
    Ok((editor,post_submit_value(raw.as_deref(),characters,exact_hint,send_disabled,submitted)))
}

fn wait_for_submit_readback(
    _state: &mut MacosComposerState,
    submitted_text: &str,
    timeout: Duration,
    submit_identity: &[String],
    original_target: &ComposerTarget,
) -> Result<SubmitReadback, String> {
    let deadline=Instant::now()+timeout;
    let mut clear:Option<(AXUIElement,Instant)>=None;
    let mut changed=false;
    let mut scope_changed=false;
    let mut last_unchanged;
    loop {
        match observe_submit_readback(original_target,submitted_text,submit_identity) {
            Ok((editor,PostSubmitValue::Clear)) if !changed && !scope_changed => {
                last_unchanged=false;
                if let Some((prior,since))=&clear {
                    if prior==&editor && since.elapsed()>=Duration::from_millis(150) { return Ok(SubmitReadback::Confirmed); }
                }
                if clear.as_ref().is_none_or(|(prior,_)|prior!=&editor) { clear=Some((editor,Instant::now())); }
            },
            Ok((_,PostSubmitValue::Changed))=>{ changed=true;clear=None;last_unchanged=false; },
            Ok((_,PostSubmitValue::Unchanged))=>{ clear=None;last_unchanged=true; },
            Err(PostSubmitError::ScopeChanged)=>{ scope_changed=true;clear=None;last_unchanged=false; },
            _=>{ clear=None;last_unchanged=false; },
        }
        if Instant::now()>=deadline {
            if changed { return Ok(SubmitReadback::ComposerChanged); }
            if !scope_changed && last_unchanged { return Ok(SubmitReadback::DraftUnchanged); }
            return Err(if scope_changed { "提交后原窗口或对话已变化；未重发且保留当前草稿" } else { "提交后未观察到稳定的语义空输入框；未重发且保留当前草稿" }.into());
        }
        thread::sleep(Duration::from_millis(40));
    }
}

fn task_draft_snapshot(state: &MacosComposerState, target: &ComposerTarget) -> Result<serde_json::Value, String> {
    if !state.current_task || state.task_identity.is_none() {
        return Err("DESKTOP_TASK_TARGET_CHANGED".into());
    }
    let mut pid = 0;
    if unsafe { AXUIElementGetPid(target.app.as_concrete_TypeRef(), &mut pid) } != kAXErrorSuccess || pid <= 0 {
        return Err("DESKTOP_TASK_TARGET_CHANGED".into());
    }
    // AX equality is checked against the pinned native elements by
    // find_voice_target. These CF hashes only identify the in-memory snapshot.
    Ok(serde_json::json!({
        "target": {
            "agent":state.agent.label(),
            "processId":pid,
            "windowId":unsafe { CFHash(target.window.as_CFTypeRef()) },
            "composerId":unsafe { CFHash(target.composer.as_CFTypeRef()) },
            "taskIdentity":state.task_identity,
        },
        "text":target.value,
    }))
}

pub(super) fn inspect_task_draft(state: &mut MacosComposerState) -> Result<serde_json::Value, String> {
    let target = find_voice_target(state)?;
    task_draft_snapshot(state, &target)
}

fn task_composer_error_kind(error: &str) -> &'static str {
    if error.contains("DESKTOP_TASK_TARGET_CHANGED") { "target_changed" }
    else if error.contains("DESKTOP_TASK_READBACK_CHANGED") || error.contains("内容在获取焦点后发生变化") { "draft_changed" }
    else if error.contains("DESKTOP_TASK_SEND_UNAVAILABLE") { "send_unavailable" }
    else if error.contains("没有确认语音文本") { "write_readback_unconfirmed" }
    else if error.contains("发送前焦点或草稿已变化") { "submit_guard_changed" }
    else if error.contains("多个可用发送按钮") { "multiple_send_buttons" }
    else if error.contains("发送按钮执行失败") { "button_press_failed" }
    else if error.contains("输入框写入失败") { "write_failed" }
    else if error.contains("无法获得焦点") { "focus_failed" }
    else if error.contains("备份剪贴板") { "clipboard_backup_failed" }
    else if error.contains("无法准备 macOS") { "clipboard_write_failed" }
    else if error.contains("无法创建 Codex") { "input_event_failed" }
    else { "other" }
}

fn normalize_task_draft_text(text: &str) -> String {
    text.replace("\r\n", "\n")
}

// A task replaces the snapshot with a handoff containing that original draft.
// Unlike AXValue assignment, native paste updates the rich editor's input state.
// Native Select All is scoped to the pinned process/editor. AX text selection
// is not an acknowledgement: rich editors expose placeholders/structural text
// inconsistently. Do not gate a new request on selected-text or length equality.
// The original draft remains inside the handoff; paste and submit happen once.
fn replace_codex_task_text(target: &ComposerTarget, text: &str, conversation: Option<&str>) -> Result<(), String> {
    let normalized = normalize_task_draft_text(text);
    let text = normalized.as_str();
    focus_composer(target)?;
    let assert_unchanged = || -> Result<(), String> {
        if target.agent == MacosAgent::Antigravity {
            assert_antigravity_target(target, conversation.ok_or("DESKTOP_TASK_TARGET_CHANGED")?)?;
        }
        if !agent_is_frontmost(target.agent)
            || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer)
            || ax_element_attribute(&target.app, "AXFocusedWindow").as_ref() != Some(&target.window)
            || (if target.agent == MacosAgent::Antigravity { antigravity_editor::draft(&target.composer, None)? } else { composer_value(&target.composer) }) != target.value {
            return Err("DESKTOP_TASK_READBACK_CHANGED".into());
        }
        Ok(())
    };
    assert_unchanged()?;
    let mut snapshot = PasteboardSnapshot::capture()?;
    let result = (|| {
        post_codex_command(&target.app, 0)?; // macOS A: select all in this editor only.
        thread::sleep(KEYBOARD_READBACK_DELAY);
        assert_unchanged()?;
        snapshot.set_text(text)?;
        assert_unchanged()?;
        snapshot.verify_written()?;
        post_codex_paste(&target.app)?;
        // Same transport contract as dictation: let the editor consume the
        // clipboard, then submit. AXValue is not a receipt for native input;
        // it may expose a different rich-text representation indefinitely.
        thread::sleep(KEYBOARD_READBACK_DELAY);
        Ok(())
    })();
    snapshot.restore();
    result
}

fn task_composer_stage<T>(stage: &'static str, operation: impl FnOnce() -> Result<T,String>) -> Result<T,String> {
    crate::realtime_chat_log::record("", "task_composer", serde_json::json!({"stage":stage,"state":"started"}));
    let started=Instant::now();
    let result=operation();
    crate::realtime_chat_log::record("", "task_composer", serde_json::json!({"stage":stage,"state":"finished",
        "ok":result.is_ok(),"elapsedMs":started.elapsed().as_millis(),
        "errorKind":result.as_ref().err().map(|e|task_composer_error_kind(e)).unwrap_or("none")}));
    result
}

fn submit_mimo_desktop_task_after_paste(state: &mut MacosComposerState) -> Result<String, String> {
    // Revalidate the pinned window/editor ownership and focus, then press the
    // unique MimoDesktop send control inside desktop_editor_container without
    // demanding exact rich-text AXValue equality after native paste.
    let target = find_voice_target(state)?;
    if !element_in_window(&target.composer, &target.window) {
        return Err("DESKTOP_TASK_TARGET_CHANGED".into());
    }
    focus_composer(&target)?;
    assert_submission_focus(&target)?;
    let mode = task_composer_stage("submit_button", || {
        press_native_submission(&target, true, false)?
            .ok_or_else(|| "DESKTOP_TASK_SEND_UNAVAILABLE".to_string())
    })?;
    Ok(mode.into())
}

fn submit_codex_task_after_paste(state: &mut MacosComposerState) -> Result<String, String> {
    // Revalidate the pinned window/editor, not equality with the outgoing
    // payload or its length. Sending must not wait for AX text acknowledgement.
    let target = find_voice_target(state)?;
    focus_composer(&target)?;
    let mode = task_composer_stage("submit_button", || submit_once(
        || press_native_submission(&target, true, false),
        || { assert_submission_focus(&target)?; press_enter(target.agent, &target.app) },
    ))?;
    Ok(mode.into())
}

pub(super) fn dispatch_task_from_draft(
    state: &mut MacosComposerState,
    text: &str,
    expected: &serde_json::Value,
) -> Result<String, String> {
    let normalized = normalize_task_draft_text(text);
    let text = normalized.as_str();
    let target = task_composer_stage("target_refresh", || find_voice_target(state))?;
    let current = task_composer_stage("draft_snapshot", || task_draft_snapshot(state, &target))?;
    if expected.get("target") != current.get("target") {
        return Err("DESKTOP_TASK_TARGET_CHANGED".into());
    }
    if expected.get("text") != current.get("text") {
        return Err("DESKTOP_TASK_READBACK_CHANGED".into());
    }
    // The coordinator has already appended the new request to the live draft.
    // Do not run VoiceDraft::desired: it trims the complete text and adds the
    // old prefix again. Native replacement rechecks focus and current value.
    task_composer_stage("draft_write", || {
        if matches!(target.agent, MacosAgent::Codex | MacosAgent::Antigravity | MacosAgent::MimoDesktop) { replace_codex_task_text(&target, text, state.task_identity.as_ref().and_then(|ids| ids.first()).map(String::as_str)) }
        else { replace_composer_text(&target, text, &|| true) }
    }).map_err(|error| format!("DESKTOP_TASK_WRITE_NOT_CONFIRMED: {error}"))?;
    state.draft.last = text.to_string();
    task_composer_stage("confirm", || {
        if state.agent == MacosAgent::Codex { submit_codex_task_after_paste(state) }
        else if state.agent == MacosAgent::MimoDesktop { submit_mimo_desktop_task_after_paste(state) }
        else { confirm_voice_inner(state, Some(text)) }
    })
}

pub(super) fn dispatch_voice_task(state: &mut MacosComposerState, text: &str) -> Result<String, String> {
    let target = find_voice_target(state)?;
    if !matches!(state.agent, MacosAgent::Codex|MacosAgent::WorkBuddy|MacosAgent::DeepSeekHarness) || !state.draft.base.is_empty() || !target.value.is_empty() {
        return Err("DESKTOP_TASK_DRAFT_NOT_EMPTY".into());
    }
    update_voice(state, text, &|| true)?;
    confirm_voice_inner(state, Some(text))
}

pub(super) fn confirm_voice(
    state: &mut MacosComposerState,
    _staged_text: &str,
) -> Result<String, String> {
    confirm_voice_inner(state, None)
}

fn antigravity_send_label(label: &str) -> bool {
    label.trim().eq_ignore_ascii_case("Send message") || label.trim() == "发送消息"
}

fn confirm_antigravity_voice(state: &mut MacosComposerState) -> Result<String, String> {
    verify_posted_antigravity_draft(state)?;
    let target = find_voice_target(state)?;
    let acknowledged = state.last_written_value.as_deref().unwrap_or(&state.draft.last);
    if target.value.is_empty() || target.value != acknowledged || state.draft.last.is_empty()
        || state.draft.last == state.draft.base {
        return Err("Antigravity 语音草稿已变化，未执行发送。".into());
    }
    let conversation = state.task_identity.as_ref().and_then(|items| items.first())
        .ok_or("Antigravity 会话身份不可用。")?;
    focus_composer(&target)?;
    let buttons = walk_elements(&target.window, |element| {
        element_role(element) == "AXButton" && element_is_enabled(element)
            && element_supports_press(element) && send_button_matches_composer(element, &target.composer)
            && element_labels(element).iter().any(|label| antigravity_send_label(label))
    });
    let [button] = buttons.as_slice() else {
        return Err("未找到唯一的 Antigravity 发送消息按钮，草稿已保留。".into());
    };
    assert_antigravity_target(&target, conversation)?;
    assert_submission_focus(&target)?;
    let current = antigravity_editor::read(&target.composer, Some(&state.draft.base))
        .ok_or("无法核实 Antigravity 草稿全文，未执行发送。")?;
    let evidence = state.antigravity_paste.submit_evidence(&current, acknowledged, state.current_task)
        .ok_or("Antigravity 草稿已变化，未执行发送。")?;
    assert_antigravity_target(&target, conversation)?;
    assert_submission_focus(&target)?;
    // Retire this draft before the one native attempt, even if its ACK is lost.
    state.antigravity_paste = antigravity_readback::Paste::Retired;
    state.draft.last.clear();
    state.last_written_value = None;
    button.press().map_err(|_| "COMPOSER_SUBMIT_UNCONFIRMED: Antigravity 未确认按钮操作，未重试。".to_owned())?;
    let deadline = Instant::now() + SUBMIT_CONFIRM_TIMEOUT;
    let mut empty = false;
    while Instant::now() < deadline {
        if assert_antigravity_target(&target, conversation).is_err() { break; }
        let cleared = antigravity_editor::cleared(&target.composer, evidence);
        if empty && cleared {
            if assert_antigravity_target(&target, conversation).is_err() { break; }
            return Ok(String::new());
        }
        empty = cleared;
        thread::sleep(Duration::from_millis(50));
    }
    Err("COMPOSER_SUBMIT_UNCONFIRMED: Antigravity 提交结果未确认，请查看当前对话。".into())
}

fn confirm_voice_inner(state: &mut MacosComposerState, expected: Option<&str>) -> Result<String, String> {
    if state.agent == MacosAgent::Orca { return Err(orca_editor::DRAFT_ONLY.into()); }
    if state.agent == MacosAgent::Antigravity {
        if expected.is_some_and(|text| text != state.draft.last) { return Err("DESKTOP_TASK_READBACK_CHANGED".into()); }
        return confirm_antigravity_voice(state).map(|result| if expected.is_some() { "send".into() } else { result });
    }
    // Only explicit Confirm may return from this client's result UI. Shared
    // lookup, append, cancellation and submit-readback never gain this permit.
    if state.agent.current_electron() && expected.is_none()
        && !agent_is_frontmost(state.agent) {
        let pinned = state.current_visible_target.as_ref()
            .ok_or_else(|| "DESKTOP_TASK_TARGET_CHANGED".to_owned())?;
        let window = CodexWindow { app: pinned.app.clone(), window: pinned.window.clone() };
        restore_exact_pinned_electron_from_current_client(state, &window, pinned, true)?;
    }
    let target = find_voice_target(state)?;
    if state.agent == MacosAgent::MiniMax && !state.current_task
        && state.last_written_value.as_deref() != Some(target.value.as_str()) {
        return Err("MiniMax Code 原稿已变化，未执行发送。".into());
    }
    if expected.is_some_and(|text| target.value != text)
        && expected.is_some_and(|text| !desktop_rich_editor_value_matches(state.agent, &target.value, text))
    {
        return Err("DESKTOP_TASK_READBACK_CHANGED".into());
    }
    if target.value.is_empty() {
        return Err(format!(
            "{} macOS 语音草稿已不在输入框中，未重复发送",
            state.agent.label()
        ));
    }
    let text = target.value.clone();
    state.draft.last = text.clone();
    thread::sleep(Duration::from_millis(80));
    focus_composer(&target)?;
    if let Some(expected) = expected {
        let current = find_voice_target(state)?.value;
        if current != expected && !desktop_rich_editor_value_matches(state.agent, &current, expected) {
            return Err("DESKTOP_TASK_READBACK_CHANGED".into());
        }
    }
    if matches!(state.agent, MacosAgent::Codex | MacosAgent::DeepSeekHarness) && expected.is_none() {
        // Plain dictation is keyboard input, not an Agent task. Trigger one
        // native Send/Queue/Steer action and release immediately; no local bus,
        // receipt polling, model-state gate or automatic resend.
        submit_once(
            || press_unique_submission(&target, true),
            || { assert_submission_target(&target)?; press_enter(target.agent, &target.app) },
        ).map_err(|reason| {
            if state.agent == MacosAgent::Codex {
                format!("CODEX_SUBMIT_UNCONFIRMED: 提交操作未确认：{reason}；不会自动重发")
            } else {
                reason
            }
        })?;
        if state.agent == MacosAgent::DeepSeekHarness {
            clear_last_dsh_written();
        }
        state.draft.last.clear();
        return Ok(String::new());
    }
    if state.agent == MacosAgent::DeepSeekHarness && expected.is_some() {
        assert_submission_target(&target)?;
        let mode = press_unique_submission(&target, true)?
            .ok_or_else(|| "DESKTOP_TASK_SEND_UNAVAILABLE".to_owned())?;
        return Ok(mode.into());
    }
    let submit_identity = task_window_identity(&target.window);
    if expected.is_some() {
        // Codex tasks share dictation's one-shot submit: native button first,
        // Enter only when no button was attempted. Never retry an uncertain
        // press, press Stop or approve a permission prompt.
        let mode=task_composer_stage("submit_button", || {
            if state.agent == MacosAgent::Codex {
                submit_once(
                    || press_unique_submission(&target, true),
                    || { assert_submission_target(&target)?; press_enter(target.agent, &target.app) },
                )
            } else {
                press_unique_submission(&target, true)?
                    .ok_or_else(|| "DESKTOP_TASK_SEND_UNAVAILABLE".to_string())
            }
        })?;
        // The task coordinator confirms the exact user receipt on the event
        // bus. A successful button press is only an attempt, not a delivery
        // claim. Do not demand that a rerendered editor keep its pre-send ID.
        return Ok(mode.into());
    } else {
        // Ordinary Claude/WorkBuddy confirmation also owns one submission.
        // A missing button permits Enter; an attempted or uncertain button does not.
        submit_once(
            || press_unique_submission(&target, true),
            || { assert_submission_target(&target)?; press_enter(target.agent, &target.app) },
        ).map_err(|reason| if reason.starts_with("COMPOSER_SUBMIT_UNCONFIRMED:") { reason } else {
            format!("{} macOS 未执行提交：{reason}",state.agent.label())
        })?;
    }

    let final_readback_reason = match wait_for_submit_readback(state, &text, SUBMIT_FALLBACK_DELAY + SUBMIT_CONFIRM_TIMEOUT, &submit_identity, &target) {
        Ok(SubmitReadback::Confirmed) => {
            state.draft.last.clear();
            return Ok(String::new());
        }
        Ok(SubmitReadback::ComposerChanged) => {
            state.draft.last.clear();
            return Err(format!(
                "COMPOSER_SUBMIT_UNCONFIRMED: {} macOS 提交后输入框内容发生变化，无法安全确认发送结果",
                state.agent.label()
            ));
        }
        Ok(SubmitReadback::DraftUnchanged) => "原草稿仍在输入框".to_string(),
        Err(error) => error,
    };

    Err(format!(
        "COMPOSER_SUBMIT_UNCONFIRMED: {} macOS 提交结果未确认；请检查目标对话，避免重复发送。原因：{}。诊断：{}",
        state.agent.label(), final_readback_reason, submit_failure_diagnostic(state, &text)
    ))
}

pub(super) fn cancel_voice(state: &mut MacosComposerState) {
    if state.agent == MacosAgent::Orca {
        state.orca = None;
        return;
    }
    if state.agent == MacosAgent::Antigravity { return; }
    if let Ok(target) = find_voice_target(state) {
        let current = if !state.draft.last.is_empty()
            && desktop_rich_editor_value_matches(state.agent, &target.value, &state.draft.last)
        {
            state.draft.last.as_str()
        } else {
            target.value.as_str()
        };
        if let Some(base) = state.draft.rollback(current) {
            let _ = replace_composer_text(&target, base, &|| true);
        }
    }
    state.draft.last = state.draft.base.clone();
}

#[cfg(debug_assertions)]
pub(super) fn debug_probe_final_focus(state: &MacosComposerState) -> Result<(), String> {
    find_current_visible_target(state.agent).and_then(|target| focus_composer(&target))
}

#[cfg(debug_assertions)]
fn debug_attribute_value(element: &AXUIElement, name: &str) -> String {
    let attribute = AXAttribute::new(&CFString::new(name));
    let Ok(value): Result<CFType, _> = element.attribute(&attribute) else {
        return String::new();
    };
    if let Some(value) = value.downcast::<CFString>() {
        return value.to_string();
    }
    if let Some(value) = value.downcast::<CFBoolean>() {
        return bool::from(value).to_string();
    }
    if let Some(value) = value.downcast::<CFNumber>() {
        return value
            .to_i64()
            .map(|value| value.to_string())
            .unwrap_or_default();
    }
    if let Some(values) = value.downcast::<CFArray>() {
        return values
            .iter()
            .filter_map(|value| {
                let value = unsafe { CFType::wrap_under_get_rule(*value as _) };
                value.downcast::<CFString>().map(|value| value.to_string())
            })
            .collect::<Vec<_>>()
            .join(",");
    }
    String::new()
}

#[cfg(debug_assertions)]
pub(super) fn debug_dump_codex_tree() -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    for target in agent_windows(MacosAgent::Codex)? {
        let window_title = cf_string(target.window.title()).unwrap_or_default();
        let origin = ax_point_attribute(&target.window, "AXPosition").unwrap_or_default();
        let size = ax_size_attribute(&target.window, "AXSize").unwrap_or_default();
        lines.push(format!(
            "AXWindow | {} | x={} y={} width={} height={}",
            normalize_text(&window_title),
            origin.x,
            origin.y,
            size.width,
            size.height
        ));
        walk_elements(&target.window, |element| {
            if lines.len() >= 5_000 {
                return false;
            }
            let role = element_role(element);
            let labels = element_labels(element)
                .into_iter()
                .map(|label| label.chars().take(200).collect::<String>())
                .collect::<Vec<_>>();
            let attributes = element
                .attribute_names()
                .map(|names| {
                    names
                        .iter()
                        .map(|name| name.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .unwrap_or_default();
            lines.push(format!(
                "{} | {} | dom={} | classes={} | focused={} | chars={} | attrs={}",
                role,
                labels.join(" || "),
                debug_attribute_value(element, "AXDOMIdentifier"),
                debug_attribute_value(element, "AXDOMClassList"),
                debug_attribute_value(element, "AXFocused"),
                debug_attribute_value(element, "AXNumberOfCharacters"),
                attributes
            ));
            false
        });
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {

    #[test]
    #[ignore = "Live MiniMax editor on macOS. Only locates, focuses and verifies the binding."]
    fn minimax_live_locate_without_writing() {
        use super::*;
        let state = begin_current_voice(MacosAgent::MiniMax, &|| true)
            .expect("MiniMax Code editor not available");
        let pinned = state.current_visible_target.as_ref().expect("missing pinned editor");
        assert!(composer_page::allows(MacosAgent::MiniMax, &pinned.composer));
    }

    #[test]
    #[ignore = "Read-only check against an open, accessible desktop conversation"]
    fn current_task_inspects_live_agent_without_sending() {
        let id = std::env::var("HACHIMI_LIVE_VOICE_AGENT").unwrap();
        let bridge = super::super::CodexComposerBridge::start_current_task_for(&id)
            .expect("pin selected app and conversation");
        let snapshot = bridge.inspect_task_draft().expect("inspect live draft");
        assert!(snapshot["text"].is_string());
        assert_eq!(snapshot["target"]["agent"], crate::desktop_agent::Agent::from_id(&id).unwrap().label());
        bridge.preserve_draft().expect("release without writing");
    }

    #[test]
    #[ignore = "Requires an empty, dedicated conversation in the signed-in official desktop app"]
    fn desktop_agent_native_voice_roundtrip() {
        use super::*;
        let agent = match std::env::var("HACHIMI_LIVE_VOICE_AGENT").as_deref() {
            Ok("trae") => MacosAgent::Trae,
            Ok("doubao-work") => MacosAgent::DoubaoWork,
            Ok("qianwen-work") => MacosAgent::QianwenWork,
            Ok("minimax") => MacosAgent::MiniMax,
            Ok("qoder") => MacosAgent::Qoder,
            _ => panic!("Select a test Agent explicitly"),
        };
        assert!(wake_for_device_voice(agent, || true), "wake the target app");
        let mut state = begin_current_voice(agent, &|| true).expect("pin current chat input");
        assert!(state.draft.base.trim().is_empty(), "test requires an empty draft");
        let sample = "输入验证，请回复 OK。";
        update_voice(&mut state, sample, &|| true).expect("write transcript");
        let target = find_voice_target(&mut state).expect("verify editor");
        assert_eq!(current_electron_value(&target.composer).unwrap(), sample);
        confirm_voice(&mut state, sample).expect("verify submission to the same conversation");
    }

    #[test]
    fn empty_contenteditable_paragraph_is_not_a_draft() {
        use super::{desktop_rich_editor_value_matches, is_blank_editor_value, MacosAgent};
        for blank in ["\n", "\u{feff}\n", "\n\n", "\r\n", "\u{200b}", "\u{200b}\n"] {
            assert!(is_blank_editor_value(blank), "{blank:?}");
        }
        for draft in ["", "a", "\nHello", "Hello\n", " \n", "今天\n"] {
            assert!(!is_blank_editor_value(draft), "{draft:?}");
        }
        // Rich-editor readback accepts structural trailing '\n', zero-width caret sentinels,
        // and HTML NBSP while rejecting missing/altered characters or non-rich-editor agents.
        assert!(desktop_rich_editor_value_matches(MacosAgent::QianwenWork, "今天天气如何\n", "今天天气如何"));
        assert!(desktop_rich_editor_value_matches(MacosAgent::Qoder, "\u{200b}今天晚上吃什么？", "今天晚上吃什么？"));
        assert!(desktop_rich_editor_value_matches(MacosAgent::QianwenWork, "Hello,\u{a0}Hello\n", "Hello, Hello"));
        assert!(!desktop_rich_editor_value_matches(MacosAgent::Qoder, "今天天气如何\n\n", "今天天气如何"));
        assert!(!desktop_rich_editor_value_matches(MacosAgent::Qoder, "", "今天天气如何"));
        assert!(!desktop_rich_editor_value_matches(MacosAgent::Codex, "今天天气如何\n", "今天天气如何"));
    }

    #[test]
    fn antigravity_direct_dictation_pastes_only_the_suffix_without_readback() {
        use super::antigravity_suffix;
        assert_eq!(antigravity_suffix("新句", Some((11, 0)), None).unwrap(), " 新句");
        assert_eq!(antigravity_suffix("新句", Some((0, 0)), None).unwrap(), "新句");
        assert_eq!(antigravity_suffix("新句", None, None).unwrap(), "新句");
        assert_eq!(antigravity_suffix("新句", Some((4, 0)), Some("旧🙂\n")).unwrap(), "新句");
        assert!(antigravity_suffix("新句", Some((0, 4)), None).is_err());
        assert!(antigravity_suffix("", Some((1, 0)), None).is_err());
        let src = include_str!("codex_composer_macos.rs");
        let body = src.split("fn append_antigravity_voice(").nth(1).unwrap()
            .split("fn verify_posted_antigravity_draft(").next().unwrap();
        assert_eq!(body.matches("MAC_KEYCODE_V").count(), 1);
        for forbidden in ["antigravity_editor::", "find_voice_target(", "replace_composer_text(",
                          "submit_once(", "button.press(", "MAC_KEYCODE_RETURN", "antigravity_readback::verify("] {
            assert!(!body.contains(forbidden), "{forbidden}");
        }
        assert!(body.find("antigravity_paste.begin()").unwrap() < body.find("MAC_KEYCODE_V").unwrap());
    }

    #[test]
    fn antigravity_voice_selects_only_the_owned_message_input_and_exact_send_control() {
        use super::{antigravity_editor_label, antigravity_send_label};
        assert!(antigravity_editor_label("AXTextArea", &["Message input".into()]));
        for label in ["消息输入", "消息输入框", "聊天输入框", " Message input "] {
            assert!(antigravity_editor_label("AXTextArea", &[label.into()]));
            assert!(!antigravity_editor_label("AXTextField", &[label.into()]));
        }
        assert!(!antigravity_editor_label("AXTextArea", &["搜索消息输入框".into()]));
        assert!(!antigravity_editor_label("AXTextArea", &["Search conversations".into()]));
        assert!(!antigravity_editor_label("AXTextField", &["Message input".into()]));
        assert!(antigravity_send_label("Send message"));
        assert!(!antigravity_send_label("Start Voice mode"));
        assert!(!antigravity_send_label("Stop"));
        assert!(!antigravity_send_label("Resend message"));
    }

    #[test]
    fn antigravity_uses_the_editors_nearest_web_area_even_in_a_deep_group_tree() {
        use super::editor_web_area;
        let next = |n: &usize| Some(n + 1);
        let web_at = |n: &usize| match *n {
            26 | 33 => "AXWebArea",
            35 => "AXWindow",
            _ => "AXGroup",
        }.to_owned();
        assert_eq!(editor_web_area(&0, next, web_at), Some(26));
        for depth in [64, 65] {
            let role = |n: &usize| if *n == depth { "AXWebArea" } else { "AXGroup" }.to_owned();
            assert_eq!(editor_web_area(&0, next, role), (depth == 64).then_some(depth));
        }
        for boundary in ["AXWindow", "AXApplication", ""] {
            let role = |n: &usize| if *n == 1 { boundary } else { "AXWebArea" }.to_owned();
            assert_eq!(editor_web_area(&0, next, role), None);
        }
        assert_eq!(editor_web_area(&0, |n| Some(1 - n), |_| "AXGroup".into()), None);
        assert_eq!(editor_web_area(&0, |_| None, |_| "AXGroup".into()), None);
    }

    #[test]
    #[ignore = "Read-only AX lookup; requires an authorized Mac and a visible Antigravity conversation"]
    fn antigravity_live_editor_conversation_identity_is_stable() {
        use super::*;
        assert!(unsafe { AXIsProcessTrusted() }, "AX access required");
        let pids = agent_application_pids(MacosAgent::Antigravity);
        let [pid] = pids.as_slice() else { panic!("expected one Antigravity process"); };
        let app = AXUIElement::application(*pid);
        let window = ax_element_attribute(&app, "AXFocusedWindow").expect("Antigravity window");
        let editors = walk_elements(&window, |e| {
            element_role(e) == "AXTextArea" && element_is_enabled(e)
                && antigravity_editor_label("AXTextArea", &composer_metadata(e))
        });
        let [editor] = editors.as_slice() else { panic!("expected one message editor"); };
        assert!(ax_element_attribute(editor, "AXWindow").as_ref() == Some(&window));
        let identity = antigravity_conversation(editor).expect("editor must have a local conversation route");
        assert!(antigravity_conversation(editor).as_ref() == Some(&identity));
        assert!(ax_element_attribute(&app, "AXFocusedWindow").as_ref() == Some(&window));
    }

    #[test]
    fn antigravity_voice_accepts_the_local_blank_and_pinned_conversation_routes() {
        use super::valid_antigravity_conversation_url;
        assert!(valid_antigravity_conversation_url("http://127.0.0.1:61190/"));
        assert!(valid_antigravity_conversation_url(
            "http://127.0.0.1:61190/c/01234567-89ab-cdef-0123-456789abcdef?project=outside-of-project"
        ));
        for url in [
            "data:text/html,outer-shell",
            "https://example.com:61190/c/01234567-89ab-cdef-0123-456789abcdef",
            "http://127.0.0.1:61190/settings",
            "http://127.0.0.1:61190/c/abc",
            "http://127.0.0.1:61190/c/01234567-89ab-cdef-0123-456789abcdef/extra",
        ] {
            assert!(!valid_antigravity_conversation_url(url));
        }
    }
    #[test]
    fn deepseek_client_focus_return_requires_self_pid_and_explicit_entry() {
        for agent in [MacosAgent::WorkBuddy, MacosAgent::DeepSeekHarness] {
            assert!(client_foreground_return_allowed(agent.current_electron(),true,Some(17),17,true));
        }
        for agent in [MacosAgent::Codex, MacosAgent::Claude] {
            assert!(!client_foreground_return_allowed(agent.current_electron(),true,Some(17),17,true));
        }
        for (ds,intent,front,own,active) in [
            (false,true,Some(17),17,true), (true,false,Some(17),17,true),
            (true,true,None,17,true), (true,true,Some(18),17,true),
            (true,true,Some(17),17,false), (true,true,Some(0),0,true),
            (true,true,Some(-1),u32::MAX,true), (true,true,None,u32::MAX,true),
        ] { assert!(!client_foreground_return_allowed(ds,intent,front,own,active)); }
    }

    #[test]
    fn deepseek_focus_return_checks_before_and_after_one_activation() {
        use std::cell::RefCell;
        let trace=RefCell::new(Vec::new());
        return_to_pinned_once(true,
            || {trace.borrow_mut().push("pin-and-raw-before");Ok("exact snapshot")},
            || {trace.borrow_mut().push("activate-exact-pin");Ok(())},
            |proof| {assert_eq!(proof,"exact snapshot");trace.borrow_mut().push("pin-raw-and-focus-after");Ok(())}
        ).unwrap();
        assert_eq!(*trace.borrow(),["pin-and-raw-before","activate-exact-pin","pin-raw-and-focus-after"]);
    }

    #[test]
    fn deepseek_focus_denial_or_stale_pin_never_activates() {
        let activate=||->Result<(),String>{panic!("denied/stale pin must not activate")};
        assert!(return_to_pinned_once(false,||Ok(()),activate,|_|Ok(())).is_err());
        assert!(return_to_pinned_once(true,||Err::<(),_>("DESKTOP_TASK_READBACK_CHANGED".into()),activate,|_|Ok(())).is_err());
    }

    #[test]
    fn deepseek_focus_late_change_stops_after_single_activation_without_replay() {
        use std::cell::Cell;
        let attempts=Cell::new(0);
        let result=return_to_pinned_once(true,||Ok(()),
            ||{attempts.set(attempts.get()+1);Ok(())},
            |_|Err("DESKTOP_TASK_TARGET_CHANGED".into()));
        assert!(result.is_err());assert_eq!(attempts.get(),1);
        let result=return_to_pinned_once(true,||Ok(()),
            ||{attempts.set(attempts.get()+1);Err("activation result unknown".into())},
            |_|panic!("failed activation cannot authorize submit"));
        assert!(result.is_err());assert_eq!(attempts.get(),2);
    }

    #[test]
    fn electron_confirm_identity_requires_ack_before_and_after_same_snapshot() {
        let a=Some(vec!["window".to_owned(),"conversation-a".to_owned()]);
        let b=Some(vec!["window".to_owned(),"conversation-b".to_owned()]);
        assert_eq!(stable_confirmation_identity(a.clone(),a.clone()),a);
        assert!(stable_confirmation_identity(a.clone(),b).is_none());
        assert!(stable_confirmation_identity(None,a.clone()).is_none());
        assert!(stable_confirmation_identity(a,None).is_none());
        assert!(stable_confirmation_identity(None,None).is_none());
    }

    #[test]
    fn deepseek_typed_ax_value_never_turns_unknown_into_an_empty_draft() {
        assert!(require_current_electron_text_value(None).is_err());
        for value in ["", "\n", "\n\n", "  ", "原文\n🙂"] {
            assert_eq!(require_current_electron_text_value(Some(value.into())).unwrap(), value);
        }
        // The binding maps both read errors and non-CFString values to None;
        // neither can authorize the zero-length caret/empty-draft path.
        let mut writes = 0;
        if let Ok(value) = require_current_electron_text_value(None) {
            if current_electron_append_guard(&value, "", Some((0,0)), 0) { writes += 1; }
        }
        assert_eq!(writes, 0);
    }

    #[test]
    fn deepseek_append_preserves_all_blank_and_existing_draft_bytes() {
        for base in ["", "\n", "\n\n", "  ", "原文\n  ", "🙂\n"] {
            let draft = crate::voice_draft::VoiceDraft::new(base.into());
            let next = draft.desired("新增🙂");
            let suffix = current_electron_append_suffix(base, &next).unwrap();
            assert_eq!(format!("{base}{suffix}"), next);
            assert!(next.starts_with(base));
            assert!(!suffix.contains("原文"));
        }
        assert_eq!(current_electron_append_suffix("\n\n", "\n\n新增"), Some("新增"));
        assert_eq!(current_electron_append_suffix("旧稿", "新稿"), None);
        assert_eq!(current_electron_append_suffix("相同", "相同"), Some(""));
    }

    #[test]
    fn deepseek_append_requires_exact_collapsed_utf16_caret_and_full_draft() {
        let raw = "\u{feff}🙂\n\n";
        let value = "🙂\n\n";
        let end = raw.encode_utf16().count();
        assert!(current_electron_append_guard(value, value, Some((end as isize, 0)), end));
        for range in [None, Some((-1,0)), Some((0,0)), Some((end as isize,1)), Some((end as isize-1,0))] {
            assert!(!current_electron_append_guard(value, value, range, end));
        }
        assert!(!current_electron_append_guard("手动改稿", value, Some((end as isize,0)), end));
        assert!(!current_electron_append_guard(value, value, Some((end as isize,0)), usize::MAX));
    }

    #[test]
    fn deepseek_append_progress_never_authorizes_missing_ack_or_revised_prefix() {
        let base = "\n\n";
        let draft = crate::voice_draft::VoiceDraft::new(base.into());
        let next = draft.desired("一二三🙂四五六七八九");
        let suffix = current_electron_append_suffix(base, &next).unwrap();
        let mut actual = base.to_string();
        let mut end = base.encode_utf16().count();
        let mut writes = 0;
        for part in suffix.chars().collect::<Vec<_>>().chunks(8) {
            assert!(current_electron_append_guard(&actual, &actual, Some((end as isize,0)), end));
            let prior = actual.clone();
            let part = part.iter().collect::<String>();
            writes += 1; actual.push_str(&part); end += part.encode_utf16().count();
            assert!(!current_electron_append_guard(&prior, &actual, Some((end as isize,0)), end));
            assert!(current_electron_append_guard(&actual, &actual, Some((end as isize,0)), end));
        }
        assert_eq!(actual,next);assert_eq!(writes,2);
        assert!(current_electron_append_suffix(&actual,&draft.desired("改写前半句")).is_none());
        assert!(!current_electron_append_guard("用户新稿",&actual,Some((end as isize,0)),end));
    }

    #[test]
    fn native_submit_attempt_never_falls_back_after_button_success_or_error() {
        for mode in ["send", "queue", "steer"] {
            assert_eq!(super::submit_once(|| Ok(Some(mode)), || panic!("must not double-send")).unwrap(), mode);
        }
        assert!(super::submit_once(|| Err("press outcome unknown".into()), || panic!("must not retry an uncertain press")).is_err());
        let calls = std::cell::Cell::new(0);
        assert_eq!(super::submit_once(|| Ok(None), || { calls.set(calls.get()+1); Ok(()) }).unwrap(), "enter");
        assert_eq!(calls.get(), 1);
        assert!(super::submit_once(|| Ok(None), || Err("key-up failed".into())).is_err());
    }

    use super::*;

    #[test]
    fn streaming_voice_edits_only_the_owned_fragment() {
        assert_eq!(voice_edit("", "你好", 3), VoiceEdit{start:3,replace:"".into(),insert:"你好".into()});
        assert_eq!(voice_edit("你好", "你好呀", 3), VoiceEdit{start:5,replace:"".into(),insert:"呀".into()});
        assert_eq!(voice_edit("你好", "你好", 3), VoiceEdit{start:5,replace:"".into(),insert:"".into()});
        assert_eq!(voice_edit("我想去北京", "我想去南京。", 2), VoiceEdit{start:2,replace:"我想去北京".into(),insert:"我想去南京。".into()});
        assert_eq!(voice_edit("🙂", "🙂好", 3), VoiceEdit{start:5,replace:"".into(),insert:"好".into()});
        let prefix="用户前文🙂";let suffix="原有后文\n";
        let origin=prefix.encode_utf16().count();
        let mut document=format!("{prefix}{suffix}");let mut previous=String::new();
        for text in ["去北", "去北京", "去南京。", "去南京。", "去南京。谢谢"] {
            let edit=voice_edit(&previous,text,origin);
            let mut units=document.encode_utf16().collect::<Vec<_>>();
            let end=edit.start+edit.replace.encode_utf16().count();
            units.splice(edit.start..end,edit.insert.encode_utf16());
            document=String::from_utf16(&units).unwrap();
            assert_eq!(document,format!("{prefix}{text}{suffix}"));
            previous=text.into();
        }
    }

    #[test]
    fn voice_asr_dispatch_does_not_require_previous_readback() {
        for (actual, caret) in [("", None), ("灰色提示", Some(0)), ("其他草稿", Some(4))] {
            let append = voice_edit_without_ack("哈喽", "哈喽你好", 0, actual, caret);
            assert_eq!(append.insert, "你好");
            assert!(append.replace.is_empty());
            let revision = voice_edit_without_ack("哈罗", "哈喽", 0, actual, caret);
            assert_eq!(revision.insert, "哈喽");
            assert!(revision.replace.is_empty());
        }
        let revision = voice_edit_without_ack("哈罗", "哈喽", 0, "前哈罗后", Some(3));
        assert_eq!(revision, VoiceEdit { start: 1, replace: "哈罗".into(), insert: "哈喽".into() });
        let same = voice_edit_without_ack("哈喽", "哈喽", 0, "", None);
        assert!(same.insert.is_empty() && same.replace.is_empty());
    }

    #[test]
    fn voice_native_dispatch_has_no_acknowledgement_latch_or_poll() {
        let source = include_str!("codex_composer_macos.rs");
        let body = source.split("fn insert_codex_voice_once(").nth(1).unwrap()
            .split("pub(super) fn begin_voice(").next().unwrap();
        assert!(!body.contains("native_insert_attempted"));
        assert!(!body.contains("while Instant::now()"));
        assert!(!body.contains("expected_caret"));
        assert!(!body.contains("composer_value(&target.composer)"));
        assert!(body.contains("transcript == state.native_voice_text"));
        assert!(body.contains("post_codex_paste(&target.app)?"));
        assert!(body.contains("state.native_voice_text = transcript.into()"));
    }

    #[test]
    fn plain_dictation_submit_does_not_wait_for_agent_receipts() {
        let source=include_str!("codex_composer_macos.rs");
        let branch=source.split("if matches!(state.agent, MacosAgent::Codex | MacosAgent::DeepSeekHarness) && expected.is_none() {").nth(1).unwrap().split("let submit_identity").next().unwrap();
        assert!(branch.contains("submit_once("));
        assert!(!branch.contains("Receipt::capture"));
        assert!(!branch.contains("receipt.poll"));
        assert!(!branch.contains("wait_for_submit_readback"));
    }

    #[test]
    fn dynamic_placeholder_is_not_a_voice_draft_suffix() {
        let hint = "这是动态灰色提示，不是用户草稿。";
        for characters in [None, Some(0)] {
            let base = composer_value_with_placeholder(hint, Some(hint), characters);
            assert!(base.is_empty());
            let draft = crate::voice_draft::VoiceDraft::at_utf16_caret(base, 0).unwrap();
            assert_eq!(draft.desired("识别文本"), "识别文本");
            assert_eq!(draft.caret_after("识别文本"), Some(4));
        }
        assert_eq!(composer_value_with_placeholder(hint, Some(hint), Some(16)), hint);
        assert_eq!(composer_value_with_placeholder(hint, None, None), hint);
        assert_eq!(composer_value_with_placeholder("已有草稿", Some(hint), Some(0)), "已有草稿");
        assert_eq!(composer_value_with_placeholder("Ask anything", Some("Ask anything"), Some(12)), "Ask anything");
        assert_eq!(composer_value_with_placeholder("真实后文\n", Some(hint), None), "真实后文\n");
    }

    #[test]
    fn inserted_utterance_does_not_compare_old_draft_or_hint() {
        let speech = "哈喽哈喽，可以听到我说话吗？";
        let end = speech.encode_utf16().count();
        assert!(codex_inserted_utterance_present(speech,speech,Some(end)));
        assert!(codex_inserted_utterance_present(&format!("{speech}\n"),speech,Some(end)));
        assert!(codex_inserted_utterance_present(&format!("前🙂{speech}真实后文"),speech,Some(end+3)));
        assert!(!codex_inserted_utterance_present("哈喽",speech,Some(2)));
        assert!(!codex_inserted_utterance_present(speech,speech,None));
        assert!(!codex_inserted_utterance_present(speech,speech,Some(end-1)));
        assert!(!codex_inserted_utterance_present(speech,speech,Some(usize::MAX)));
        assert!(!codex_inserted_utterance_present("", " ",Some(0)));
        assert!(!codex_inserted_utterance_present("🙂", "🙂",Some(1)));
        assert!(codex_inserted_utterance_present("🙂", "🙂",Some(2)));
        assert_eq!(codex_base_without_inserted_utterance(speech,speech,Some(end)),Some(String::new()));
        assert_eq!(codex_base_without_inserted_utterance(&format!("前🙂{speech}真实后文"),speech,Some(end+3)),Some("前🙂真实后文".into()));
    }

    #[test]
    fn codex_send_successor_requires_same_identity_owned_focus_and_readable_empty_value() {
        for clear in ["", "\n"] {
            assert!(codex_successor_is_clear(true, false, true, Some(clear)));
            assert!(!codex_successor_is_clear(false, false, true, Some(clear)));
            assert!(!codex_successor_is_clear(true, true, true, Some(clear)));
            assert!(!codex_successor_is_clear(true, false, false, Some(clear)));
        }
        assert!(!codex_successor_is_clear(true, false, true, None));
        for draft in ["原草稿", "新草稿", " ", "\n\n", "正文\n"] {
            assert!(!codex_successor_is_clear(true, false, true, Some(draft)));
        }
    }

    #[test]
    fn repeated_utterances_are_verified_at_their_own_caret_without_document_equality() {
        let first="第一句";let second="第二句";
        assert!(codex_inserted_utterance_present(first, first,Some(3)));
        assert!(codex_inserted_utterance_present("第一句第二句",second,Some(6)));
        assert!(codex_inserted_utterance_present("前第一句第二句后",second,Some(7)));
        assert!(!codex_inserted_utterance_present("第二句第一句",second,Some(6)));
    }

    #[test]
    fn codex_multiple_editors_use_only_user_focus_in_same_window() {
        assert_eq!(focused_composer_index(MacosAgent::Codex, 2, Some(1), true), Some(1));
        assert_eq!(focused_composer_index(MacosAgent::Codex, 2, None, true), None);
        assert_eq!(focused_composer_index(MacosAgent::Codex, 2, Some(0), false), None);
        assert_eq!(focused_composer_index(MacosAgent::Codex, 0, Some(0), true), None);
        assert_eq!(focused_composer_index(MacosAgent::Codex, 2, Some(2), true), None);
        assert_eq!(focused_composer_index(MacosAgent::WorkBuddy, 2, Some(1), true), None);
        assert_eq!(focused_composer_index(MacosAgent::Claude, 2, Some(1), true), None);
    }

    #[test]
    fn codex_user_diagnostic_two_editors_does_not_require_unique_candidate() {
        // User's snapshot: two enabled text areas, no prompt labels; after
        // activation ordinal 0 owns this window and is the focused element.
        assert!(focused_snapshot_eligible(MacosAgent::Codex, true, true,
            released_composer_labels_match("AXTextArea", &[]), true));
        assert_eq!(focused_composer_index(MacosAgent::Codex, 2, Some(0), true), Some(0));
        assert_eq!(focused_composer_index(MacosAgent::Codex, 2, None, false), None);
    }

    #[test]
    fn codex_focused_snapshot_never_crosses_window_or_agent_or_hidden_control() {
        for facts in [(false,true,true,true),(true,false,true,true),
            (true,true,false,true),(true,true,true,false)] {
            assert!(!focused_snapshot_eligible(MacosAgent::Codex, facts.0,facts.1,facts.2,facts.3));
        }
        for agent in [MacosAgent::Claude, MacosAgent::WorkBuddy] {
            assert!(!focused_snapshot_eligible(agent, true,true,true,true));
        }
    }

    #[test]
    fn composer_visibility_rejects_only_explicit_hidden_or_outside_geometry() {
        let window = Some((-640,0,640,480));
        assert!(composer_geometry_visible(false, Some((-600,380,300,70)), window));
        assert!(composer_geometry_visible(false, Some((-20,380,100,70)), window));
        assert!(composer_geometry_visible(false, None, window));
        assert!(composer_geometry_visible(false, Some((0,0,100,70)), None));
        assert!(!composer_geometry_visible(true, None, None));
        assert!(!composer_geometry_visible(false, Some((0,0,0,70)), None));
        assert!(!composer_geometry_visible(false, Some((0,0,100,70)), window));
        assert!(!composer_geometry_visible(false, Some((-600,480,100,70)), window));
    }

    #[test]
    fn composer_matching_never_uses_draft_as_a_control_label() {
        let source = include_str!("codex_composer_macos.rs");
        let matcher = source.split("fn is_composer_element(").nth(1).unwrap()
            .split("fn composer_geometry_visible(").next().unwrap();
        assert!(matcher.contains("composer_metadata(element)"));
        assert!(!matcher.contains("element_value("));
        assert!(!matcher.contains("element_labels("));
        assert!(released_composer_labels_match("AXTextArea", &[]));
        assert!(!released_composer_labels_match("AXTextArea", &["Search".into()]));
    }

    #[test]
    fn composer_search_and_readonly_metadata_override_generic_textarea() {
        assert!(current_composer_metadata_matches("AXTextArea", &[], &[], false));
        assert!(!current_composer_metadata_matches("AXTextArea", &[], &[], true));
        for hint in ["search", "search-input", "search_box", "AXSearchField", "SearchInput"] {
            assert!(!current_composer_metadata_matches("AXTextArea", &[], &[hint.into()], false));
        }
        assert!(!current_composer_metadata_matches("AXTextArea", &["Ask anything search".into()], &[], false));
        for hint in ["research-composer", "prompt-textarea", "message-input"] {
            assert!(current_composer_metadata_matches("AXTextArea", &[], &[hint.into()], false));
        }
        // User's successful snapshot: text area accepted; search text field excluded.
        assert!(!current_composer_metadata_matches("AXTextField", &[], &["search".into()], false));
    }

    #[test]
    fn dom_classes_support_native_string_and_array_without_assuming_element_type() {
        assert_eq!(string_attribute_values(CFString::new("search-input").as_CFType()), vec!["search-input"]);
        let values = CFArray::from_CFTypes(&[CFString::new("prompt").as_CFType(),
            CFBoolean::true_value().as_CFType(),CFString::new("search").as_CFType()]);
        assert_eq!(string_attribute_values(values.as_CFType()),vec!["prompt","search"]);
        assert!(string_attribute_values(CFBoolean::false_value().as_CFType()).is_empty());
    }

    #[test]
    fn failure_evidence_is_scoped_and_cleared_on_success_or_early_exit() {
        {
            let _scope = ComposerEvidenceScope::begin(true);
            assert!(CAPTURE_AMBIGUOUS_EVIDENCE.with(|enabled| enabled.get()));
            AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| *slot.borrow_mut() = Some(serde_json::json!({"test":true})));
        }
        assert!(!CAPTURE_AMBIGUOUS_EVIDENCE.with(|enabled| enabled.get()));
        assert!(AMBIGUOUS_COMPOSER_EVIDENCE.with(|slot| slot.borrow().is_none()));
        let _scope = ComposerEvidenceScope::begin(false);
        assert!(!CAPTURE_AMBIGUOUS_EVIDENCE.with(|enabled| enabled.get()));
    }

    #[test]
    fn voice_and_task_share_editor_selection_and_keep_task_window_guards() {
        let source = include_str!("codex_composer_macos.rs");
        let finder = source.split("fn find_composer(").nth(1).unwrap()
            .split("fn focused_composer_index(").next().unwrap();
        assert!(finder.find("focused_codex_composer").unwrap() < finder.find("select_window_composer(agent, window, composer_candidates(agent, window))").unwrap());
        let startup = source.split("fn find_stable_current_target(").nth(1).unwrap()
            .split("fn find_voice_target(").next().unwrap();
        assert!(startup.contains("let focused = focused_codex_composer(agent, &target);"));
        assert!(!startup.contains("if current_task { None }"));
        assert!(startup.find("focused_codex_composer").unwrap() < startup.find("composer_candidates").unwrap());
        assert!(startup.find("thread::sleep(COMPOSER_STABILITY_DELAY)").unwrap() < startup.find("let deadline").unwrap());
        assert!(startup.contains("select_window_composer(agent, &target, candidates)?"));
        assert!(!startup.contains("unique_composer(agent, candidates)?"));
        assert!(startup.contains("ComposerEvidenceScope::begin(agent == MacosAgent::Codex)"));
        assert!(startup.contains("current_task_window_for(agent)?"));
        assert!(startup.contains("current.window != pinned_window"));
        assert!(startup.contains("refreshed_composer != composer"));
        assert!(startup.contains("refreshed_value != candidate.value"));
    }

    #[test]
    fn voice_window_regression_non_product_title_is_a_valid_standard_window() {
        let windows = vec![(false, "AXStandardWindow".into(), false)];
        // Models the old title exclusion; a fixture alone does not establish
        // the cause of a user's live failure.
        assert!(!windows.iter().any(|(exact, _, _)| *exact));
        assert_eq!(codex_primary_window_index(&windows), Ok(0));
        assert_eq!(codex_primary_window_index(&[
            (true, "AXDialog".into(), false), windows[0].clone(),
        ]), Ok(1));
    }

    #[test]
    fn voice_window_selection_never_uses_utility_editors_or_guesses_between_threads() {
        let main = (true, "AXStandardWindow".into(), false);
        assert_eq!(codex_primary_window_index(&[main.clone(), main]), Err("DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS"));
        assert_eq!(codex_primary_window_index(&[(true, "AXDialog".into(), false)]), Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"));
        assert_eq!(codex_primary_window_index(&[(false, "AXStandardWindow".into(), true)]), Err("DESKTOP_TASK_MODAL_OPEN"));
        assert_eq!(codex_primary_window_index(&[]), Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"));
        assert_eq!(codex_primary_window_index(&[(false, "AXUnknown".into(), false)]), Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"));
        assert_eq!(codex_primary_window_index(&[(true, "".into(), false)]), Ok(0));
        assert_eq!(codex_primary_window_index(&[(true, "AXUnknown".into(), false), (true, "".into(), false)]), Err("DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS"));
    }

    #[test]
    fn task_stage_diagnostics_preserve_results_and_never_retry() {
        use std::cell::Cell;
        let calls=Cell::new(0);
        let error="ChatGPT macOS 输入框没有确认语音文本 PRIVATE";
        let result:Result<(),String>=task_composer_stage("draft_write",||{
            calls.set(calls.get()+1);Err(error.into())
        });
        assert_eq!(calls.get(),1);
        assert_eq!(result.unwrap_err(),error);
        assert_eq!(task_composer_error_kind(error),"write_readback_unconfirmed");
        assert_eq!(task_composer_error_kind("发送前焦点或草稿已变化，未执行发送"),"submit_guard_changed");
        assert_eq!(task_composer_error_kind("PRIVATE arbitrary provider error"),"other");
        assert_eq!(task_composer_stage("confirm",||Ok::<_,String>("send")).unwrap(),"send");
    }

    #[test]
    fn codex_task_selects_natively_without_ax_text_acknowledgement() {
        let source=include_str!("codex_composer_macos.rs");
        let body=source.split("fn replace_codex_task_text(").nth(1).unwrap().split("fn task_composer_stage").next().unwrap();
        assert!(body.contains("post_codex_command(&target.app, 0)?"));
        assert!(body.contains("assert_unchanged()?"));
        assert!(!body.contains("AXSelectedText"));
        assert!(!body.contains("encode_utf16"));
        assert_eq!(body.matches("post_codex_paste(&target.app)?").count(),1);
        assert!(body.contains("snapshot.restore()"));
    }

    #[test]
    fn current_task_ignores_nonmodal_utility_editors() {
        let utility = ("AXDialog".into(), false);
        let main = ("AXStandardWindow".into(), false);
        assert_eq!(current_task_window_index(&[utility.clone(), main.clone()]), Ok(1));
        assert_eq!(current_task_window_index(&[main.clone(), utility.clone()]), Ok(0));
        assert_eq!(current_task_window_index(&[main.clone(), main]), Err("DESKTOP_TASK_MULTIPLE_MAIN_WINDOWS"));
        assert_eq!(current_task_window_index(&[utility]), Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"));
        assert_eq!(current_task_window_index(&[]), Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"));
    }

    #[test]
    fn current_task_does_not_bypass_modal_dialogs_or_sheets() {
        assert_eq!(current_task_window_index(&[("AXDialog".into(), true), ("AXStandardWindow".into(), false)]), Err("DESKTOP_TASK_MODAL_OPEN"));
        assert_eq!(current_task_window_index(&[("AXStandardWindow".into(), true)]), Err("DESKTOP_TASK_MODAL_OPEN"));
        assert_eq!(current_task_window_index(&[("AXUnknown".into(), false)]), Err("DESKTOP_TASK_MAIN_WINDOW_MISSING"));
    }

    #[test]
    #[ignore = "Opt-in live AX lookup only; requires an already authorized running Codex with one main window"]
    fn current_task_live_window_metadata_probe() {
        assert!(unsafe { AXIsProcessTrusted() });
        let target = current_task_window().expect("unique standard conversation window");
        assert_eq!(ax_string_attribute(&target.window, "AXSubrole"), "AXStandardWindow");
        let composers = composer_candidates(MacosAgent::Codex, &target);
        assert_eq!(composers.len(), 1, "one enabled composer in selected main window");
        let again = current_task_window().expect("stable current window");
        assert!(again.window == target.window);
        // No focus, text write, keypress, submit, or editor contents in output.
        println!("standard_window=1 enabled_composer=1 stable=true writes=0 sends=0");
    }

    #[test]
    #[ignore = "Requires an authorized Mac and a background WorkBuddy conversation; focuses the editor without writing"]
    fn background_workbuddy_first_voice_press_prepares_editor() {
        assert!(unsafe { AXIsProcessTrusted() }, "test process needs Accessibility access");
        let agent = MacosAgent::WorkBuddy;
        assert!(!agent_is_frontmost(agent), "WorkBuddy must start in the background");
        let original = foreground_process_id().and_then(|pid| NSRunningApplication::runningApplicationWithProcessIdentifier(pid));
        let pid = existing_workbuddy_pid().expect("unique instance").expect("WorkBuddy must be running");
        let started = Instant::now();
        // Exercise the same single Begin as a hardware press. Do not activate
        // through the generic wake path first or mask a failed first press.
        let result = begin_current_voice(agent, &|| true).and_then(|state| {
            let target = state.current_visible_target.as_ref().ok_or("missing pinned editor")?;
            assert_workbuddy_window(&target.app, &target.window)?;
            if existing_workbuddy_pid()? != Some(pid)
                || ax_element_attribute(&target.app, "AXFocusedUIElement").as_ref() != Some(&target.composer)
                || composer_value(&target.composer) != target.value {
                return Err("pinned editor or draft changed".into());
            }
            Ok(())
        });
        if let Some(app) = original {
            let _ = app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
        }
        result.expect("first press should pin the original process and a stable editor");
        println!("workbuddy_ready=true elapsed_ms={} writes=0 sends=0", started.elapsed().as_millis());
    }

    #[test]
    #[ignore = "Opt-in WorkBuddy focus/readiness check; never writes a draft or sends a task"]
    fn workbuddy_current_task_live_readiness_probe() {
        assert!(unsafe { AXIsProcessTrusted() });
        let before = current_task_window_for(MacosAgent::WorkBuddy).expect("unique WorkBuddy window");
        println!("before_composers={}", composer_candidates(MacosAgent::WorkBuddy, &before).len());
        let mut state = begin_current_task_for(MacosAgent::WorkBuddy).expect("stable WorkBuddy editor");
        let target = find_voice_target(&mut state).expect("pinned editor still current");
        assert!(target.window == before.window);
        assert!(state.task_identity.is_some());
        println!("stable=true writes=0 sends=0");
    }

    #[test]
    fn workbuddy_revocation_stops_begin_before_any_native_lookup() {
        assert!(begin_current_voice(MacosAgent::WorkBuddy, &|| false).is_err());
        assert!(check_workbuddy_round(MacosAgent::WorkBuddy, &|| true).is_ok());
        assert!(check_workbuddy_round(MacosAgent::Codex, &|| panic!("unrelated agent")).is_ok());
    }

    #[test]
    fn workbuddy_input_never_uses_global_keyboard_delivery() {
        let source = include_str!("codex_composer_macos.rs");
        let target_keys = source.split("fn post_workbuddy_key(").nth(1).unwrap().split("fn select_workbuddy_draft(").next().unwrap();
        assert!(target_keys.contains("CGEventSourceStateID::Private"));
        assert!(target_keys.contains("event.post_to_pid(pid)"));
        assert!(!target_keys.contains(".post(CGEventTapLocation::HID)"));
        let writer = source.split("fn replace_composer_text(").nth(1).unwrap().split("pub(super) fn begin_voice(").next().unwrap();
        assert!(writer.contains("select_workbuddy_draft(&target.composer)"));
        assert!(!writer.contains("post_command_key("));
        assert!(!writer.contains("post_keyboard_event("));
        assert!(!writer.contains("paste_focused_text("));
    }

    #[test]
    fn workbuddy_paste_requires_the_entire_original_draft_selected() {
        assert!(!workbuddy_selection_matches(None, ""));
        assert!(!workbuddy_selection_matches(Some(""), "查一下北京"));
        assert!(!workbuddy_selection_matches(Some("北京"), "查一下北京"));
        assert!(workbuddy_selection_matches(Some("查一下北京"), "查一下北京"));
        assert!(workbuddy_selection_matches(Some("\u{feff}中文🙂\r\n第二行"), "中文🙂\n第二行"));
        assert!(workbuddy_selection_matches(Some("中文🙂第二行"), "中文🙂\n第二行"));
        assert!(!workbuddy_selection_matches(Some("中文🙂"), "中文🙂\n第二行"));
        assert!(!workbuddy_selection_matches(Some(""), "\n"));
        assert!(!workbuddy_selection_matches(Some("原文"), "原文 "));
        assert!(workbuddy_selection_matches(Some("\u{feff}"), ""));
    }

    #[test]
    fn workbuddy_identity_and_placeholder_are_isolated() {
        assert_eq!(agent_bundle_identifiers(MacosAgent::WorkBuddy), &["com.tencent.workbuddy.mac"]);
        assert_eq!(agent_application_names(MacosAgent::WorkBuddy), &["WorkBuddy", "WorkBuddy-app"]);
        assert!(is_agent_primary_window_title(MacosAgent::WorkBuddy, "WorkBuddy"));
        assert!(is_agent_primary_window_title(MacosAgent::WorkBuddy, "WorkBuddy-app"));
        assert!(!is_agent_primary_window_title(MacosAgent::WorkBuddy, "WorkBuddy-app Helper"));
        assert!(!is_agent_primary_window_title(MacosAgent::WorkBuddy, "Electron"));
        assert!(!is_agent_primary_window_title(MacosAgent::WorkBuddy, "CodeBuddy"));
        assert!(session_deeplink(MacosAgent::WorkBuddy, "id", "claude://code/id").is_err());
        assert_eq!(normalize_composer_value("\u{feff}\n今天帮你做些什么？ @ 引用对话文件，/ 调用技能与指令"), "");
        // Current WorkBuddy release wording; the hint must never become a draft prefix.
        assert_eq!(normalize_composer_value("今天帮你做些什么？ @ 添加上下文，/调用技能与指令"), "");
        assert_eq!(normalize_composer_value("\u{feff}今天帮你做些什么？@ 添加上下文，/调用技能与指令 "), "");
        assert!(is_workbuddy_hint("今天帮你做些什么？ @ 添加上下文，/调用技能与指令"));
        // Any gray hint the editor itself exposes (placeholder, label, static-text child) is never a draft.
        let hints = vec![normalize_text("  Send a message to  WorkBuddy… "), normalize_text("输入内容")];
        assert!(composer_value_is_hint("Send a message to WorkBuddy…", &hints));
        assert!(composer_value_is_hint("\u{feff}输入内容", &hints));
        assert!(!composer_value_is_hint("输入内容 以及我的草稿", &hints));
        assert!(!composer_value_is_hint("", &hints));
        assert!(!is_workbuddy_hint("今天帮你做些什么？我想问个问题"));
        // A draft polluted by an earlier hint paste is real text and must be kept for select/verify.
        let polluted = "今天帮你做些什么？ @ 添加上下文，/调用技能与指令 哈喽，可以听到吗？";
        assert!(!is_workbuddy_hint(polluted));
        assert_eq!(normalize_composer_value(polluted), polluted);
        assert!(workbuddy_selection_matches(Some(polluted), polluted));
        assert_eq!(normalize_composer_value("今天帮你做些什么？我想问个问题"), "今天帮你做些什么？我想问个问题");
        assert_eq!(normalize_composer_value("\u{feff}"), "");
        assert_eq!(normalize_composer_value("已有草稿\n下一行"), "已有草稿\n下一行");
    }

    #[test]
    fn text_normalization_matches_windows_composer_contract() {
        assert_eq!(normalize_text("  hello\n world  "), "hello world");
    }

    #[test]
    fn chromium_accessibility_only_caches_successful_initialization() {
        let mut primed_pids = HashSet::new();
        record_agent_accessibility_primed(&mut primed_pids, 101, false);
        assert!(!primed_pids.contains(&101));
        record_agent_accessibility_primed(&mut primed_pids, 101, true);
        record_agent_accessibility_primed(&mut primed_pids, 101, true);
        assert_eq!(primed_pids.len(), 1);
        record_agent_accessibility_primed(&mut primed_pids, 202, true);
        assert_eq!(primed_pids.len(), 2);
    }

    #[test]
    fn workbuddy_tree_recovery_is_bounded_and_never_resolves_ambiguity() {
        assert!(should_recover_workbuddy_tree(MacosAgent::WorkBuddy, 0, false));
        assert!(!should_recover_workbuddy_tree(MacosAgent::WorkBuddy, 0, true));
        assert!(!should_recover_workbuddy_tree(MacosAgent::WorkBuddy, 1, false));
        assert!(!should_recover_workbuddy_tree(MacosAgent::WorkBuddy, 2, false));
        assert!(!should_recover_workbuddy_tree(MacosAgent::Codex, 0, false));
        assert!(!should_recover_workbuddy_tree(MacosAgent::Claude, 0, false));
    }

    #[test]
    fn comparison_keeps_the_released_classifier_including_its_search_word_behavior() {
        assert!(released_composer_labels_match("AXTextArea", &[]));
        assert!(released_composer_labels_match("AXTextField", &["Message Codex".into()]));
        assert!(!released_composer_labels_match("AXTextArea", &["Search chats".into()]));
        assert!(released_composer_labels_match("AXTextArea", &["Search chats".into(), "Message Codex".into()]));
        assert!(!released_composer_labels_match("AXGroup", &["Message Codex".into()]));
    }

    #[test]
    fn diagnostic_window_comparison_exposes_differences_without_changing_policies() {
        assert_eq!(legacy_codex_window_index(&[(false,900.),(false,1000.)]), None);
        assert_eq!(legacy_codex_window_index(&[(true,20.),(true,1000.),(false,2000.)]), Some(1));
        assert_eq!(codex_primary_window_index(&[(false,"AXStandardWindow".into(),false)]), Ok(0));
        assert_eq!(legacy_codex_window_index(&[(false,1000.)]), None);
        assert_eq!(codex_primary_window_index(&[(true,"AXStandardWindow".into(),true)]), Err("DESKTOP_TASK_MODAL_OPEN"));
    }

    #[test]
    fn accessibility_settings_redirect_waits_for_an_activation_edge() {
        let mut initially_inactive = SettingsActivationGate::new(false);
        assert!(!initially_inactive.update(false));
        assert!(initially_inactive.update(true));

        let mut initially_active = SettingsActivationGate::new(true);
        assert!(!initially_active.update(true));
        assert!(!initially_active.update(false));
        assert!(initially_active.update(true));
    }

    #[test]
    fn pasteboard_plain_text_aliases_allow_equivalent_backup() {
        assert!(is_equivalent_plain_text_type(
            "public.utf16-external-plain-text"
        ));
        assert!(is_equivalent_plain_text_type("public.utf8-plain-text"));
        assert!(!is_equivalent_plain_text_type("public.rtf"));
        assert!(!is_equivalent_plain_text_type("public.file-url"));
    }

    #[test]
    fn focused_text_input_only_accepts_editable_terminal_roles() {
        assert!(focused_text_role_is_supported("AXTextArea"));
        assert!(focused_text_role_is_supported("AXTextField"));
        assert!(!focused_text_role_is_supported("AXStaticText"));
        assert!(!focused_text_role_is_supported("AXButton"));
    }

    #[test]
    fn focused_text_input_rejects_changed_process_or_control() {
        let captured = FocusedTextTarget {
            pid: 101,
            role: "AXTextArea".to_string(),
            subrole: String::new(),
            identifier: "terminal-input".to_string(),
            window_title: "MiMoCode".to_string(),
            element_bounds: Some((10, 20, 800, 500)),
            window_bounds: Some((0, 0, 900, 600)),
            element_hash: 1,
            window_hash: Some(2),
            desktop_draft: None,
        };
        assert!(focused_text_target_matches(&captured, &captured));
        let desktop = FocusedTextTarget { desktop_draft: Some("draft".into()), ..captured.clone() };
        assert!(focused_text_target_matches(&desktop, &FocusedTextTarget {
            element_bounds: Some((10, 20, 800, 550)), ..desktop.clone()
        }));
        assert!(!focused_text_target_matches(&desktop, &FocusedTextTarget {
            element_hash: 99, ..desktop.clone()
        }));
        assert!(!focused_text_target_matches(&desktop, &FocusedTextTarget {
            window_hash: Some(99), ..desktop.clone()
        }));
        for missing in [
            FocusedTextTarget { identifier: String::new(), ..captured.clone() },
            FocusedTextTarget { window_title: String::new(), ..captured.clone() },
            FocusedTextTarget { element_bounds: None, ..captured.clone() },
            FocusedTextTarget { window_bounds: None, ..captured.clone() },
        ] {
            assert!(!focused_text_target_matches(&captured, &missing));
        }
        assert!(!focused_text_target_matches(
            &captured,
            &FocusedTextTarget {
                pid: 202,
                ..captured.clone()
            }
        ));
        assert!(!focused_text_target_matches(
            &captured,
            &FocusedTextTarget {
                identifier: "other-input".to_string(),
                ..captured.clone()
            }
        ));
        assert!(!focused_text_target_matches(
            &captured,
            &FocusedTextTarget {
                element_bounds: Some((20, 20, 800, 500)),
                ..captured.clone()
            }
        ));
    }

    #[test]
    fn primary_codex_window_excludes_pet_overlay_surfaces() {
        assert!(is_agent_primary_window_title(MacosAgent::Codex, "Codex"));
        assert!(is_agent_primary_window_title(MacosAgent::Codex, "ChatGPT"));
        assert!(!is_agent_primary_window_title(
            MacosAgent::Codex,
            "Codex Pet Composition Surface"
        ));
        assert!(!is_agent_primary_window_title(
            MacosAgent::Codex,
            "Codex Pet Mascot Effect"
        ));
        assert!(is_agent_primary_window_title(MacosAgent::Claude, "Claude"));
        assert!(is_agent_primary_window_title(MacosAgent::Antigravity, "Antigravity"));
        assert!(is_agent_primary_window_title(
            MacosAgent::Antigravity,
            "lib.rs — HachimoDock — Antigravity"
        ));
    }

    #[test]
    fn minimax_append_preserves_user_lines_and_has_no_clipboard_or_submit_action() {
        // Actual caret, receipt and repeated append cases are exercised in minimax_append.
        let source = include_str!("codex_composer_macos.rs");
        let body = source.split_once("fn append_minimax_voice(").unwrap().1.split_once("pub(super) fn update_voice(").unwrap().0;
        assert!(body.contains("post_to_pid(pid)"));
        for forbidden in ["PasteboardSnapshot","select_workbuddy_draft","post_keyboard_event","confirm_voice","submit("] {
            assert!(!body.contains(forbidden));
        }
    }

    #[test]
    fn minimax_recognizes_only_the_desktop_bundle_and_exact_send_labels() {
        let agent = MacosAgent::MiniMax;
        assert_eq!(agent_bundle_identifiers(agent), &["com.minimax.agent.cn", "com.minimax.agent"]);
        assert_eq!(agent_application_names(agent), &["MiniMax Code", "MiniMax Agent"]);
        assert!(agent.current_electron());
        for title in ["MiniMax Code", "计划 — MiniMax Code", "MiniMax Agent"] {
            assert!(is_agent_primary_window_title(agent, title));
        }
        for other in ["MiniMax", "MiniMax Code - Chrome", "Xiaomi MiMo", "MiniMax Code Help"] {
            assert!(!is_agent_primary_window_title(agent, other));
        }
        for label in ["发送", "发送消息", "Send", "Send message"] {
            assert_eq!(send_button_label_score(agent, &[label.into()]), Some(0));
        }
        for label in ["停止", "发送到手机", "queue", "approve", "cancel", ""] {
            assert_eq!(send_button_label_score(agent, &[label.into()]), None);
        }
        assert_eq!(send_button_label_score(agent, &["send".into(), "stop".into()]), None);
        assert!(desktop_rich_editor_value_matches(agent, "保留原文\n", "保留原文"));
        assert!(!desktop_rich_editor_value_matches(agent, "已编辑", "保留原文"));
        assert_eq!(current_electron_append_suffix("草稿", "草稿追加"), Some("追加"));
        assert_eq!(current_electron_append_suffix("原文", "追加"), None);
    }

    #[test]
    fn current_voice_launch_ids_cover_latest_agent_clients() {
        assert_eq!(
            agent_bundle_identifiers(MacosAgent::Codex),
            &["com.openai.codex", "com.openai.chat", "com.openai.chatgpt"]
        );
        assert_eq!(
            agent_bundle_identifiers(MacosAgent::Claude),
            &["com.anthropic.claudefordesktop", "com.anthropic.claude"]
        );
        assert_eq!(
            agent_application_names(MacosAgent::Codex),
            &["Codex", "ChatGPT"]
        );
        assert_eq!(agent_application_names(MacosAgent::Claude), &["Claude"]);
        assert_eq!(
            agent_bundle_identifiers(MacosAgent::QianwenWork),
            &["cn.qwenwork.desktop.mac", "ai.qwenwork.desktop.mac"]
        );
        assert_eq!(
            agent_application_names(MacosAgent::QianwenWork),
            &["QwenWorkCN", "千问办公", "QwenWork"]
        );
        assert_eq!(MacosAgent::QianwenWork.label(), "千问办公");
        assert!(MacosAgent::QianwenWork.current_electron());
        assert!(is_agent_primary_window_title(MacosAgent::QianwenWork, "千问办公"));
        assert!(is_agent_primary_window_title(MacosAgent::QianwenWork, "QwenWorkCN"));
        assert!(is_agent_primary_window_title(MacosAgent::QianwenWork, "周报整理 - 千问办公"));
        assert_eq!(
            send_button_label_score(MacosAgent::QianwenWork, &["发送消息".to_string()]),
            Some(2)
        );
        assert_eq!(
            send_button_label_score(MacosAgent::QianwenWork, &["Send message".to_string()]),
            Some(2)
        );
        assert_eq!(
            send_button_label_score(MacosAgent::QianwenWork, &["停止生成".to_string()]),
            None
        );
    }

    #[test]
    fn placeholder_detection_matches_codex_copy() {
        assert_eq!(normalize_text("Send"), "Send");
        assert!(is_placeholder("Ask anything"));
        assert!(is_placeholder("Do anything"));
        assert!(is_placeholder("Write your prompt to Claude"));
        assert!(is_placeholder("Type / for commands"));
        assert!(is_placeholder("Write a message..."));
        assert!(!is_placeholder("existing draft"));
    }

    #[test]
    fn send_button_geometry_accepts_only_composer_adjacent_controls() {
        let composer = (300, 800, 720, 96);
        assert!(send_button_bounds_match_composer(
            composer,
            (944, 824, 48, 48)
        ));
        assert!(send_button_bounds_match_composer(
            composer,
            (1008, 824, 48, 48)
        ));
        assert!(!send_button_bounds_match_composer(
            composer,
            (944, 360, 48, 48)
        ));
        assert!(!send_button_bounds_match_composer(
            composer,
            (80, 824, 48, 48)
        ));
    }

    #[test]
    fn running_task_submit_labels_match_without_accepting_stop_controls() {
        assert_eq!(submission_kind(MacosAgent::Codex, &["Queue".into()]),"queue");
        assert_eq!(submission_kind(MacosAgent::Codex, &["加入队列".into()]),"queue");
        assert_eq!(submission_kind(MacosAgent::Codex, &["Steer".into()]),"steer");
        assert_eq!(submission_kind(MacosAgent::Codex, &["引导".into()]),"steer");
        assert_eq!(submission_kind(MacosAgent::Codex, &["Send".into()]),"send");
        for label in [
            "Send",
            "Submit",
            "Queue",
            "Steer",
            "发送",
            "提交",
            "排队",
            "引导",
            "加入队列",
        ] {
            assert!(
                send_button_label_score(MacosAgent::Codex, &[label.to_string()]).is_some(),
                "expected submit label to match: {label}"
            );
        }
        for label in ["Stop", "停止", "Clear queue", "清空队列", "Resume"] {
            assert_eq!(
                send_button_label_score(MacosAgent::Codex, &[label.to_string()]),
                None,
                "unsafe non-submit control matched: {label}"
            );
        }
    }

    #[test]
    fn deepseek_running_composer_recognizes_its_native_queue_and_steer_controls() {
        let agent = MacosAgent::DeepSeekHarness;
        for (label, kind) in [("Queue message", "queue"), ("排队发送", "queue"),
            ("Steer message", "steer"), ("插话发送", "steer")] {
            let labels = [label.into()];
            assert_eq!(send_button_label_score(agent, &labels), Some(1));
            assert_eq!(submission_kind(agent, &labels), kind);
            assert_eq!(send_button_label_score(MacosAgent::Codex, &labels), None);
        }
        for label in ["Stop generating", "停止生成"] {
            assert_eq!(send_button_label_score(agent, &[label.into(), "Send message".into()]), None);
        }
        assert_eq!(send_button_label_score(agent, &["Clear queue".into()]), None);
        assert_eq!(send_button_label_score(agent, &["发送消息".into()]), Some(2));
    }

    #[test]
    fn submit_readback_only_retries_an_identical_remaining_draft() {
        assert_eq!(submit_readback("", "hello"), SubmitReadback::Confirmed);
        assert_eq!(
            submit_readback("hello", "hello"),
            SubmitReadback::DraftUnchanged
        );
        assert_eq!(
            submit_readback("new user draft", "hello"),
            SubmitReadback::ComposerChanged
        );
    }

    #[test]
    fn codex_thread_deeplink_accepts_only_bounded_task_ids() {
        assert_eq!(
            thread_deeplink("00000000-0000-7000-8000-000000000010").unwrap(),
            "codex://threads/00000000-0000-7000-8000-000000000010"
        );
        assert!(thread_deeplink("").is_err());
        assert!(thread_deeplink("../../settings").is_err());
        assert!(thread_deeplink("thread?id=other").is_err());
    }

    #[test]
    fn claude_session_deeplink_accepts_only_claude_routes() {
        let code = "claude://code/11111111-2222-4333-8444-555555555555";
        let resume = "claude://resume?session=11111111-2222-4333-8444-555555555555";
        assert_eq!(
            session_deeplink(MacosAgent::Claude, "ignored", code).unwrap(),
            code
        );
        assert_eq!(
            session_deeplink(MacosAgent::Claude, "ignored", resume).unwrap(),
            resume
        );
        assert!(session_deeplink(MacosAgent::Claude, "ignored", "https://example.com").is_err());
    }

    #[test]
    fn claude_desktop_focus_marker_requires_forward_progress() {
        let before = ClaudeDesktopFocusMarker {
            path: PathBuf::from("/tmp/local_session.json"),
            last_focused_at: 100,
            modified_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1)),
        };
        let unchanged = before.clone();
        let advanced = ClaudeDesktopFocusMarker {
            last_focused_at: 101,
            ..before.clone()
        };
        assert!(!claude_focus_marker_advanced(Some(&before), &unchanged));
        assert!(claude_focus_marker_advanced(Some(&before), &advanced));
        assert!(claude_focus_marker_advanced(None, &before));
    }

    #[test]
    fn claude_focus_snapshot_accepts_an_already_current_target_without_a_new_focus_edge() {
        let marker = ClaudeDesktopFocusMarker {
            path: PathBuf::from("/tmp/local_session.json"),
            last_focused_at: 100,
            modified_at: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1)),
        };
        let already_current = ClaudeDesktopFocusSnapshot {
            target: Some(marker.clone()),
            target_is_latest: true,
        };
        assert!(claude_focus_snapshot_confirms_session(
            &already_current,
            &already_current
        ));

        let stale = ClaudeDesktopFocusSnapshot {
            target: Some(marker.clone()),
            target_is_latest: false,
        };
        assert!(!claude_focus_snapshot_confirms_session(&stale, &stale));

        let advanced = ClaudeDesktopFocusSnapshot {
            target: Some(ClaudeDesktopFocusMarker {
                last_focused_at: 101,
                ..marker
            }),
            target_is_latest: true,
        };
        assert!(claude_focus_snapshot_confirms_session(&stale, &advanced));
    }

    #[test]
    fn claude_focus_snapshot_resolves_cli_and_desktop_metadata_aliases() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("account").join("workspace");
        fs::create_dir_all(&nested).unwrap();
        let cli_session_id = "00000000-0000-4000-8000-000000000011";
        let mapped = nested.join("local_00000000-0000-4000-8000-000000000012.json");
        fs::write(
            &mapped,
            serde_json::to_vec(&serde_json::json!({
                "cliSessionId": cli_session_id,
                "sessionId": "local_00000000-0000-4000-8000-000000000012",
                "lastFocusedAt": 100,
                "isArchived": false
            }))
            .unwrap(),
        )
        .unwrap();
        let direct = nested.join(format!("local_{cli_session_id}.json"));
        fs::write(
            &direct,
            serde_json::to_vec(&serde_json::json!({
                "cliSessionId": cli_session_id,
                "sessionId": format!("local_{cli_session_id}"),
                "lastFocusedAt": 200,
                "isArchived": false
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            nested.join("local_other.json"),
            serde_json::to_vec(&serde_json::json!({
                "cliSessionId": "other",
                "sessionId": "local_other",
                "lastFocusedAt": 150,
                "isArchived": false
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            nested.join("local_archived.json"),
            serde_json::to_vec(&serde_json::json!({
                "cliSessionId": "archived",
                "sessionId": "local_archived",
                "lastFocusedAt": 300,
                "isArchived": true
            }))
            .unwrap(),
        )
        .unwrap();

        let snapshot = claude_desktop_focus_snapshot_from_root(root.path(), cli_session_id);
        assert_eq!(snapshot.target.unwrap().path, direct);
        assert!(snapshot.target_is_latest);

        let mapped_only = claude_desktop_focus_snapshot_from_root(
            root.path(),
            "00000000-0000-4000-8000-000000000012",
        );
        assert_eq!(mapped_only.target.unwrap().path, mapped);
        assert!(!mapped_only.target_is_latest);
    }

    #[test]
    fn qoder_macos_metadata_supports_cn_and_international_editions() {
        assert!(MacosAgent::Qoder.current_electron());
        assert_eq!(MacosAgent::Qoder.label(), "Qoder");
        let bundles = agent_bundle_identifiers(MacosAgent::Qoder);
        assert!(bundles.contains(&"com.qodercn.app"));
        assert!(bundles.contains(&"com.qoder.app"));
        let names = agent_application_names(MacosAgent::Qoder);
        assert!(names.contains(&"Qoder CN"));
        assert!(names.contains(&"Qoder"));
        assert!(is_agent_primary_window_title(MacosAgent::Qoder, "Qoder CN"));
        assert!(is_agent_primary_window_title(MacosAgent::Qoder, "Qoder"));
        assert!(is_agent_primary_window_title(MacosAgent::Qoder, "workspace — Qoder CN"));
        assert!(!is_agent_primary_window_title(MacosAgent::Qoder, "Settings"));
        assert_eq!(
            send_button_label_score(MacosAgent::Qoder, &["发送消息".to_string()]),
            Some(2)
        );
        assert_eq!(
            send_button_label_score(MacosAgent::Qoder, &["Send message".to_string()]),
            Some(2)
        );
        assert_eq!(
            send_button_label_score(MacosAgent::Qoder, &["發送訊息".to_string()]),
            Some(2)
        );
        assert_eq!(
            send_button_label_score(MacosAgent::Qoder, &["停止生成".to_string()]),
            None
        );
    }

    #[test]
    fn hash_bucket_set_deduplicates_and_handles_hash_collisions() {
        let mut set = HashBucketSet::new();
        assert!(set.insert(42, "first"));
        assert!(!set.insert(42, "first"));
        assert!(set.insert(42, "colliding-second"));
        assert!(!set.insert(42, "colliding-second"));
        assert!(set.insert(99, "distinct-hash"));
        assert_eq!(set.buckets[&42], vec!["first", "colliding-second"]);
        assert_eq!(set.buckets[&99], vec!["distinct-hash"]);
    }

    #[test]
    fn mimo_desktop_task_dispatch_normalizes_and_submits_without_ax_value_equality() {
        assert_eq!(normalize_task_draft_text("line1\r\nline2\r\n"), "line1\nline2\n");
        assert_eq!(normalize_task_draft_text("已有草稿\r\n新请求"), "已有草稿\n新请求");
        assert_eq!(normalize_task_draft_text("already\nnormalized"), "already\nnormalized");

        let source = include_str!("codex_composer_macos.rs");
        let dispatch = source
            .split("pub(super) fn dispatch_task_from_draft(")
            .nth(1)
            .unwrap()
            .split("pub(super) fn dispatch_voice_task")
            .next()
            .unwrap();
        assert!(dispatch.contains("normalize_task_draft_text(text)"));
        assert!(dispatch.contains("state.agent == MacosAgent::MimoDesktop"));
        assert!(dispatch.contains("submit_mimo_desktop_task_after_paste(state)"));

        let mimo_submit = source
            .split("fn submit_mimo_desktop_task_after_paste(")
            .nth(1)
            .unwrap()
            .split("fn submit_codex_task_after_paste(")
            .next()
            .unwrap();
        assert!(mimo_submit.contains("find_voice_target(state)?"));
        assert!(mimo_submit.contains("element_in_window(&target.composer, &target.window)"));
        assert!(mimo_submit.contains("focus_composer(&target)?"));
        assert!(mimo_submit.contains("assert_submission_focus(&target)?"));
        assert!(mimo_submit.contains("press_native_submission(&target, true, false)"));
        assert!(!mimo_submit.contains("assert_submission_target"));
        assert!(!mimo_submit.contains("target.value"));

        let native_submit = source
            .split("fn press_native_submission(")
            .nth(1)
            .unwrap()
            .split("enum SubmitReadback")
            .next()
            .unwrap();
        let desktop_branch = native_submit
            .split("desktop_editor_container(target.agent, &target.composer)")
            .nth(1)
            .unwrap()
            .split("return Ok(Some(\"send\"));")
            .next()
            .unwrap();
        assert!(desktop_branch.contains("desktop_send_control(target.agent, node)"));
        assert!(desktop_branch.contains("if check_value { assert_submission_target(target)?; }"));
        assert!(desktop_branch.contains("else { assert_submission_focus(target)?; }"));
    }
}


#[test]
fn antigravity_direct_append_checks_only_observable_ranges_in_utf16() {
    assert!(caret_before_end(Some((2,0)), Some(4), Some("abcd")));
    assert!(caret_before_end(Some((0,0)), None, Some("旧🙂")));
    assert!(caret_before_end(Some((0,2)), None, None));
    assert!(!caret_before_end(None, Some(4), None));
    assert!(!caret_before_end(Some((3,0)), None, Some("旧🙂")));
    assert!(!caret_before_end(Some((0,0)), Some(0), Some("stale")));
}
