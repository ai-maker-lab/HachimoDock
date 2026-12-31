/*
 * [Input] Tauri commands invoked by the React Pet Manager client.
 * [Output] Desktop runtime services for device pairing, single-instance bridge management,
 *          local agent discovery, on-demand quota snapshots and atomic all-Agent petui Skill replacement,
 *          Codex pet import, external/community help links,
 *          controlled Codex Pets CLI installs, exact-board USB-only device
 *          follow-source binding, background Bridge/voice lifecycle and
 *          Session/audio commands that never wait on the window thread,
 *          stale-state-safe, bounded local-file USB-first forwarding with Session-independent
 *          current-followed-Agent daily Token telemetry, SSH state fallback, and
 *          active speech sync plus immediate reconnect replay, a P4 host
 *          heartbeat, and verified USB binding refresh, built-in
 *          appearance default/override WAV cue sync plus P4 cached-slot reuse,
 *          persistent USB transfer diagnostics, and serialized, exact-board
 *          native-only appearance attempts,
 *          USB desktop identity propagation,
 *          foreground-Agent-first / device-bubble-fallback append-only-across-recordings visible-composer
 *          voice drafts consumed only by an explicit same-board global Confirm action,
 *          plus exact selected-card routing for authenticated Wi-Fi dictation,
 *          formal local component latest-version listing/deletion with game/tool kind
 *          and manifest descriptions for component-center card summaries, without a manual import command,
 *          .clawpkg USB/SSH installs with per-component button-function
 *          overrides plus explicit target-bound transactional removal and
 *          live USB/SSH installed-component inventory,
 *          runtime-aware Linux/P4 input configuration with
 *          transfer-serialized reads/writes, backend-held ACK confirmation,
 *          client-authoritative reconciliation, and configurable P4
 *          two-page/enter/back navigation,
 *          P4 hardware Agent-event injection,
 *          Agent-switch-isolated selected-Session title/position/display-enable
 *          and active-ID sync to the P4 display plus
 *          explicit-action-only Codex/Claude Desktop task navigation,
 *          and stale USB writer reconnect retry,
 *          ACK-gated ESP32-P4 A/B firmware OTA with SHA-256 verification,
 *          a version-guarded bundled-image update path with source-tree fallback
 *          restricted to debug builds, and desktop progress events,
 *          validated P4 device-microphone PCM with capture-start frozen
 *          Agent/Session routing, utterance-correlated delivery events,
 *          single-claim final recognition, cloud speech recognition, and
 *          prompt-free owner-only macOS ASR credential-file initialization,
 *          activation-gated, prefix-preserving, AX-node-rebindable live/final Codex/Claude visible-composer synchronization
 *          plus Windows MiMo Desktop current-editor drafts and macOS MiMo Desktop/CLI caret insertion,
 *          with Return/send reserved for the device Confirm action,
 *          with non-prompting macOS Accessibility diagnostics and native system-consent requests at startup and protected operations,
 *          without background fallback, managed bridge-only non-visible-agent voice injection, stale
 *          LaunchAgent/legacy bridge cleanup with install-relative Node resources
 *          and user PATH propagation for CLI shims, environment-relative coding-agent
 *          discovery including Finder-standard macOS application directories and
 *          Claude Desktop's newest bundled Code runtime, credential-preserving partial bridge-profile updates,
 *          selected-agent adapter health self-restart, creation-time-sorted component
 *          draft discovery, immutable app-local component sync snapshots, and
 *          packaged bridge assets.
 * [Pos] Tauri runtime node in pc/src-tauri/src
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

mod startup_policy;
mod workbuddy_paths;
mod startup_supervision;
mod dsh_approval;
mod dsh_auth;
mod bridge_capability;
#[cfg(any(windows, test))]
mod bridge_listener;
mod bridge_runtime;
mod bridge_http;
mod bridge_log_worker;
#[cfg(target_os = "macos")]
mod legacy_bridge_agent;
mod dsh_desktop;
mod dsh_paths;
mod dsh_windows_acl;
mod clawpkg;
mod component_network;
mod component_vault;
mod wasm_config;
mod wasm_audio;
mod json_canonical;
mod app_shell;
mod app_data_rows;
mod app_longtext;
mod widget_notify;
mod widget_data;
mod stock_quotes;
mod todos;
mod local_tools;
mod music_player;
mod component_extension;
mod surface_image;
mod app_graphics;
mod component_media;
mod component_ssh;
mod component_capability_ext;
mod app_services;
mod service_bridge;
mod pc_fetch;
mod knowledge_library;
mod app_text_flow;
mod component_calendar;
mod component_news;
mod knowledge_narration;
mod app_weather;
mod wasm_uv;
mod petui_authoring;
mod wasm_preview_session;
mod wasm_input_contract;
mod shared_location;
mod location_profile;
mod component_app;
mod component_composition;
mod agent_quota;
#[cfg(any(target_os = "macos", windows))]
mod directory_watch;
mod local_telemetry;
mod component_python;
mod codex_accounts;
mod component_collection;
mod app_host_collection;
mod app_component_program;
mod app_variable_owners;
mod app_program_background;
mod app_catalog;
mod program_autostart;
// Default-closed building block; no production connector/journal or JSON route.
#[allow(dead_code)]
mod component_external_outcome;
mod component_runtime_lifecycle;
mod component_expr;
mod component_ledger;
mod side_scene;
mod component_service_settings;
mod component_notes;
mod component_todos;
mod component_audio;
mod component_voice;
mod persona_tts;
mod media_network;
mod media_catalog;
mod media_dns;
mod media_codec;
mod media_now_playing;
mod local_widget_data;
mod hotkeys;
mod keep_awake;
mod auth_provider;
mod codex_composer;
mod codex_import;
mod component_library;
mod component_desktop_input;
mod desktop_activity;
mod service_lifecycle;
mod activity_lifecycle;
mod devin_cloud;
mod secure_config;
mod lan_agent;
mod firmware_rollback;
mod shared_font;
mod device_settings;
mod sleep_wake;
mod wireless_ota;
#[cfg(target_os = "macos")]
mod desktop_takeover_macos;
mod desktop_window;
mod desktop_update;
mod desktop_login;
mod desktop_navigation;
#[cfg(target_os = "macos")]
mod core_activation;
#[cfg(any(windows, test))]
mod windows_login;
mod community;
mod community_credentials;
mod doubao_tts;
mod openai_tts;
mod pc_audio;
mod pc_playback;
mod persona_llm;
mod voice_decision;
mod web_search;
mod miot_protocol;
mod smart_home;
mod smart_home_credentials;
mod user_home;
mod llm_network;
mod model_issue;
mod client_activity;
mod diagnostic_export;
mod generation_diagnostics;
mod generation_http;
#[cfg(test)]
mod generation_probe_tests;
mod service_credentials;
mod voice_draft;
mod realtime_chat;
#[cfg(test)]
mod acoustic_acceptance;
#[cfg(test)]
mod graphics_acceptance;
mod ble_transport;
#[cfg(test)]
mod background_acceptance;
mod desktop_agent;
mod minimax_desktop;
mod orca;
#[cfg(all(test, target_os = "macos"))]
mod minimax_voice_live;
#[cfg(target_os = "macos")]
mod realtime_audio_macos;
mod reference_image;
mod realtime_chat_log;
mod usb_audio;
mod device_voice_lifecycle;
mod device_voice_feedback;
mod device_voice_confirmation;
mod device_bindings;
mod follow_transaction;
mod follow_selection;
mod follow_monitors;
mod device_snapshot;
mod device_write;
mod voice_engine;
use hachimi_core::firmware_policy;
mod agent_session_feed;
mod session_lease;
mod usb_replay;
mod usb_serial;
mod appearance_recovery_ipc;
mod appearance_gallery;
mod voice_chat_settings;
mod volcengine_asr;

use serde::{Deserialize, Serialize};
use std::cmp::Ordering as VersionOrdering;
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, UdpSocket};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{Emitter, Manager, RunEvent};

const DEVICE_AP_SSID: &str = "claw-pet";
const DEVICE_AP_PASSWORD: &str = "88888888";
const DEVICE_AP_HOST: &str = "192.168.44.1";
const DEVICE_AP_PORT: u16 = 80;
const DESKTOP_DEVICE_ID_FILE_NAME: &str = "desktop-device-id";
const DEVICE_BINDINGS_FILE_NAME: &str = "device-bindings.json";

const BRIDGE_PROFILE_FILE_NAME: &str = "pet-bridge.json";
const PET_SCREENS_FILE_NAME: &str = "pet-screens.json";
const DEFAULT_NAMESPACE: &str = "desk";
const DEFAULT_PET_CHANNEL_ID: &str = "openclaw";
const DEFAULT_BRIDGE_PORT: u16 = 23333;
const DEFAULT_AGENT_BUS_PORT: u16 = 8181;
const CLAW_PET_DIR_NAME: &str = ".claw-pet";
const LEGACY_OPENCLAW_DIR_NAME: &str = ".openclaw";
const COMPONENT_SYNC_CACHE_DIR_NAME: &str = "component-sync-cache";
const LEGACY_BRIDGE_PORT: u16 = 23334;
const BUTTON_CONFIG_ACK_TIMEOUT_SECS: u64 = 12;
const BUTTON_CONFIG_ACK_TIMEOUT_MESSAGE: &str =
    "未收到板端按钮配置确认；设备端可能还没更新到支持 button-config-ack 的运行时，或板端未写入 .button-config。";
const DEFAULT_BOARD_RUNTIME_ROOT: &str = "/opt/board-runtime";
const SSH_STATE_FALLBACK_ERROR_LOG_MS: u64 = 10_000;
const SSH_STATE_FALLBACK_RETRY_MS: u64 = 30_000;
const P4_SESSION_TERMINAL_HOLD_MS: u64 = hachimi_agent::cards::HOLD_MS;
const JSON_SAFE_INTEGER_MAX: u64 = 9_007_199_254_740_991;

fn desktop_build_info() -> serde_json::Value {
    serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "buildId": env!("PET_MANAGER_BUILD_ID"),
        "gitSha": env!("PET_MANAGER_BUILD_GIT_SHA"),
        "dirty": env!("PET_MANAGER_BUILD_DIRTY") == "1",
        "protocolSchema": env!("PET_MANAGER_PROTOCOL_SCHEMA")
            .parse::<u32>()
            .unwrap_or(0),
    })
}

fn default_appearance_audio_cue_name(family: &str) -> Option<&'static str> {
    match family {
        "done" => Some("done.wav"),
        "error" => Some("error.wav"),
        "waiting_user" => Some("waiting_user.wav"),
        _ => None,
    }
}

fn ensure_default_appearance_audio_cues(
    appearance_dir: &Path,
    clips_dir: &Path,
) -> Result<(), String> {
    if !clips_dir.is_dir() {
        return Ok(());
    }
    let manifest_path = appearance_dir.join("manifest.json");
    if !manifest_path.is_file() {
        return Ok(());
    }
    let raw = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("读取形象 manifest 失败 {}: {}", manifest_path.display(), e))?;
    let manifest: serde_json::Value = serde_json::from_str(&raw)
        .map_err(|e| format!("解析形象 manifest 失败 {}: {}", manifest_path.display(), e))?;
    let Some(families) = manifest.get("families").and_then(|v| v.as_array()) else {
        return Ok(());
    };
    let videos_dir = appearance_dir.join("videos");
    let _ = fs::create_dir_all(&videos_dir);
    for family in families {
        let ok = family.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if !ok || family.get("audioPath").and_then(|v| v.as_str()).is_some() {
            continue;
        }
        let Some(family_name) = family.get("family").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(cue_name) = default_appearance_audio_cue_name(family_name) else {
            continue;
        };
        let source = clips_dir.join(cue_name);
        if !source.is_file() {
            continue;
        }
        let dest = videos_dir.join(format!("{}.wav", family_name));
        // Only families without an explicit audioPath use our bundled default.
        // Refresh stale defaults after app upgrades; never replace uploaded cues.
        let bundled = fs::read(&source)
            .map_err(|e| format!("读取默认提示音失败: {e}"))?;
        if fs::read(&dest).ok().as_deref() != Some(bundled.as_slice()) {
            fs::write(&dest, &bundled)
                .map_err(|e| format!("更新默认提示音失败: {e}"))?;
        }
    }
    Ok(())
}

static BUTTON_CONFIG_ACK_WAITERS: OnceLock<
    Mutex<HashMap<String, mpsc::Sender<serde_json::Value>>>,
> = OnceLock::new();

fn button_config_ack_waiters() -> &'static Mutex<HashMap<String, mpsc::Sender<serde_json::Value>>> {
    BUTTON_CONFIG_ACK_WAITERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_button_config_ack_waiter(
    request_id: &str,
) -> Result<mpsc::Receiver<serde_json::Value>, String> {
    let (sender, receiver) = mpsc::channel();
    let mut waiters = button_config_ack_waiters()
        .lock()
        .map_err(|_| "按钮配置确认等待队列已损坏".to_string())?;
    waiters.insert(request_id.to_string(), sender);
    Ok(receiver)
}

fn remove_button_config_ack_waiter(request_id: &str) {
    if let Ok(mut waiters) = button_config_ack_waiters().lock() {
        waiters.remove(request_id);
    }
}

fn resolve_button_config_ack(topic: &str, payload: &serde_json::Value) {
    if topic != "button-config-ack" && topic != "input/config-ack" {
        return;
    }

    let Some(request_id) = payload
        .get("requestId")
        .or_else(|| payload.get("request_id"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
    else {
        return;
    };

    let sender = button_config_ack_waiters()
        .lock()
        .ok()
        .and_then(|mut waiters| waiters.remove(&request_id));
    eprintln!(
        "[button-config] ack received requestId={} matched={}",
        request_id,
        sender.is_some()
    );
    if let Some(sender) = sender {
        let _ = sender.send(payload.clone());
    }
}

#[allow(dead_code)]
fn reconnect_usb_serial_for_command(
    app_handle: &tauri::AppHandle,
    usb_manager: &usb_serial::UsbSerialManager,
) -> Result<usb_serial::UsbConnectionStatus, String> {
    let _ownership = usb_manager.try_firmware_connection_guard()?;
    usb_manager.disconnect();
    thread::sleep(Duration::from_millis(250));
    let devices = usb_manager.scan_devices();
    if devices.is_empty() {
        return Err("USB 重新连接失败：未找到可用串口".to_string());
    }
    let mut failures = Vec::new();
    for device in devices {
        let port_name = device.port_name.clone();
        eprintln!(
            "[button-config] probing stale USB writer candidate {}",
            port_name
        );
        let emitter = app_handle.clone();
        match usb_manager.connect(&port_name, move |topic, payload| {
            handle_incoming_usb_message(&emitter, topic, payload);
        }) {
            Ok(()) => return Ok(usb_manager.status()),
            Err(error) => {
                failures.push(format!("{port_name}: {error}"));
                usb_manager.disconnect();
            }
        }
    }
    Err(format!(
        "USB 重新连接失败：没有串口通过 Pet Manager 协议握手（{}）",
        failures.join("；")
    ))
}

fn reconnect_usb_serial_to_expected_board(
    app_handle: &tauri::AppHandle,
    usb_manager: &usb_serial::UsbSerialManager,
    expected_board_device_id: &str,
    deadline: std::time::Instant,
) -> Result<(), String> {
    let expected_board_device_id = expected_board_device_id.trim();
    if expected_board_device_id.is_empty() {
        return Err("expectedBoardDeviceId is required".to_string());
    }

    // Opening the bridge can reset it. Never start a probe after validation expires.
    if deadline.saturating_duration_since(std::time::Instant::now()) <= Duration::from_millis(250) {
        return Err("固件验证剩余时间不足，未重新打开串口".into());
    }
    usb_manager.disconnect();
    thread::sleep(Duration::from_millis(250));
    if std::time::Instant::now() >= deadline {
        return Err("固件验证等待超时".into());
    }
    let devices = usb_manager.scan_devices();
    if devices.is_empty() {
        return Err(format!(
            "waiting for board {expected_board_device_id}: no USB serial device found"
        ));
    }

    let mut last_error = String::new();
    for device in devices {
        if std::time::Instant::now() >= deadline {
            break;
        }
        let emitter = app_handle.clone();
        if let Err(error) = usb_manager.connect_for_ota(&device.port_name, deadline, move |topic, payload| {
            handle_incoming_usb_message(&emitter, topic, payload);
        }) {
            last_error = format!("{}: {error}", device.port_name);
            continue;
        }

        let hello_deadline = deadline.min(std::time::Instant::now() + Duration::from_secs(3));
        while std::time::Instant::now() < hello_deadline {
            let status = usb_manager.status();
            if !status.connected {
                break;
            }
            if !status.board_device_id.is_empty() {
                if status.board_device_id == expected_board_device_id {
                    return Ok(());
                }
                last_error = format!(
                    "{} identified as {}, expected {}",
                    device.port_name, status.board_device_id, expected_board_device_id
                );
                break;
            }
            thread::sleep(Duration::from_millis(100).min(
                hello_deadline.saturating_duration_since(std::time::Instant::now()),
            ));
        }
        usb_manager.disconnect();
    }

    Err(if last_error.is_empty() {
        format!("waiting for board {expected_board_device_id} to reconnect")
    } else {
        format!("waiting for board {expected_board_device_id}: {last_error}")
    })
}

/// Build a reqwest blocking client that is *immune* to system / shell HTTP
/// proxy env vars (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, …).
///
/// HTTP routed through this helper is exclusively loopback or LAN
/// (`127.0.0.1:23333` to the bridge sidecar, `192.168.44.1:80` to the
/// board's AP-mode HTTP server). `reqwest`'s default behaviour is to
/// honour `ALL_PROXY` regardless, and its `NO_PROXY` parser is stricter
/// than curl's — so a developer who runs a SOCKS/HTTP proxy in their
/// shell (e.g. `ALL_PROXY=http://127.0.0.1:63762`) ends up routing
/// loopback-to-loopback traffic through the proxy, which then refuses
/// to relay it back into 127.0.0.1 and we surface "error sending
/// request for url …". The user-visible symptom looked like the bridge
/// was down, when in fact only the HTTP transport was misrouted.
///
/// We never want to proxy these calls; force `.no_proxy()` everywhere.
fn lan_http_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())
}

fn resolve_usb_inject_agent_id() -> String {
    let profile = get_bridge_profile_path()
        .ok()
        .and_then(|path| read_bridge_profile(&path).ok().flatten())
        .map(|profile| apply_bridge_profile_defaults(normalize_bridge_profile(profile)))
        .unwrap_or_default();

    if profile.pending_follow.is_some() { return String::new(); }
    normalize_agent_id(&profile.selected_agent_id)
        .or_else(|| {
            profile
                .enabled_agents
                .iter()
                .find_map(|agent| normalize_agent_id(agent))
        })
        .unwrap_or_default()
}

fn extract_usb_voice_input_text(payload: &serde_json::Value) -> Option<String> {
    let view = payload.get("view").and_then(|v| v.as_str())?;
    if !view.trim().eq_ignore_ascii_case("voice_input") {
        return None;
    }
    let text = payload
        .get("state")
        .and_then(|v| v.as_str())
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

fn usb_audio_relay() -> &'static Mutex<usb_audio::UsbAudioRelay> {
    static RELAY: OnceLock<Mutex<usb_audio::UsbAudioRelay>> = OnceLock::new();
    RELAY.get_or_init(|| Mutex::new(usb_audio::UsbAudioRelay::default()))
}

fn pc_audio_capture() -> &'static Mutex<pc_audio::PcAudioCapture> {
    static CAPTURE: OnceLock<Mutex<pc_audio::PcAudioCapture>> = OnceLock::new();
    CAPTURE.get_or_init(|| Mutex::new(pc_audio::PcAudioCapture::default()))
}

#[derive(Debug, Clone, Default)]
struct PcAudioBoardBinding {
    board_device_id: String,
    generation: u64,
    active_capture_id: Option<u64>,
    active_hold: Option<(String, String, String)>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct P4SessionBinding {
    board_device_id: String,
    agent_id: String,
    session_id: String,
    auto_follow: bool,
    session_title: String,
    session_cwd: String,
    session_title_unique: bool,
    desktop_location: String,
    desktop_location_error: String,
    generation: u64,
}

fn p4_session_agent_switch_required(
    current: &P4SessionBinding,
    board_device_id: &str,
    agent_id: &str,
) -> bool {
    current.board_device_id != board_device_id || current.agent_id != agent_id
}

fn reset_p4_session_binding_for_agent(
    current: &mut P4SessionBinding,
    board_device_id: &str,
    agent_id: &str,
) -> bool {
    if !p4_session_agent_switch_required(current, board_device_id, agent_id) {
        return false;
    }
    current.board_device_id = board_device_id.to_string();
    current.agent_id = agent_id.to_string();
    current.session_id.clear();
    current.auto_follow = false;
    current.session_title.clear();
    current.session_cwd.clear();
    current.session_title_unique = false;
    current.desktop_location = if agent_uses_visible_composer(agent_id) {
        "not_requested"
    } else {
        "not_applicable"
    }
    .to_string();
    current.desktop_location_error.clear();
    current.generation = current.generation.wrapping_add(1).max(1);
    true
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SetP4SessionBindingInput {
    #[serde(default)]
    cleared_at: u64,
    #[serde(default)]
    selected_at: u64,
    #[serde(default)]
    background_display: bool,
    #[serde(default)]
    stream_id: String,
    #[serde(default)]
    cursor: u64,
    board_device_id: String,
    #[serde(default)]
    expected_connection_id: String,
    #[serde(default)]
    expected_boot_id: String,
    agent_id: String,
    session_id: String,
    #[serde(default)]
    auto_follow: bool,
    #[serde(default)]
    session_title: String,
    #[serde(default)]
    device_title: Option<String>,
    #[serde(default)]
    session_cwd: String,
    #[serde(default)]
    session_title_unique: bool,
    #[serde(default)]
    locate_desktop: bool,
    #[serde(default)]
    session_index: u32,
    #[serde(default)]
    session_count: u32,
    #[serde(default)]
    sessions: Vec<P4SessionQueueInput>,
    #[serde(default)]
    active_session_ids: Vec<String>,
    #[serde(default = "default_true")]
    display_enabled: bool,
    #[serde(default)]
    notice: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct P4SessionQueueInput {
    id: String,
    title: String,
    #[serde(default)]
    cwd: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    transition_revision: u64,
    #[serde(default)]
    terminal_remaining_ms: u64,
}

fn validate_p4_session_transition_metadata(
    state: &str,
    transition_revision: u64,
    terminal_remaining_ms: u64,
) -> Result<(), String> {
    if transition_revision > JSON_SAFE_INTEGER_MAX {
        return Err("设备会话转换版本号超出 JSON 安全整数范围".to_string());
    }
    if terminal_remaining_ms > P4_SESSION_TERMINAL_HOLD_MS {
        return Err("设备会话终态保留时间不能超过 60 秒".to_string());
    }
    if terminal_remaining_ms > 0 && transition_revision == 0 {
        return Err("设备会话终态保留时间缺少转换版本号".to_string());
    }
    let terminal = matches!(
        state,
        "done" | "reply_complete" | "error" | "failed" | "complete" | "completed" | "stopped"
    );
    if terminal_remaining_ms > 0 && !terminal {
        return Err("非终态设备会话不能携带终态保留时间".to_string());
    }
    Ok(())
}

fn p4_session_target_is_unique(
    session_title: &str,
    session_cwd: &str,
    sessions: &[P4SessionQueueInput],
) -> bool {
    if session_title.is_empty() {
        return false;
    }
    let title_matches = sessions
        .iter()
        .filter(|session| session.title.trim() == session_title)
        .collect::<Vec<_>>();
    if title_matches.len() <= 1 {
        return true;
    }
    !session_cwd.is_empty()
        && title_matches
            .iter()
            .filter(|session| session.cwd.trim() == session_cwd)
            .count()
            == 1
}

fn agent_uses_visible_composer(agent_id: &str) -> bool {
    /* DeepSeek Harness desktop voice is the OS accessibility composer adapter
     * (see integrations/dsh-hachimodock/README.md); the plugin voice endpoints
     * are a legacy ticket flow and do not register a desktop voice owner. */
    // The shared MiMo ID uses the retained UIA writer only on Windows.
    // macOS captures a Desktop editor or verified CLI caret independently.
    matches!(agent_id, "codex" | "claude-code")
        || (agent_uses_current_composer_only(agent_id) && (agent_id != "mimocode" || cfg!(windows)))
}

fn agent_streams_voice_draft(agent_id: &str) -> bool {
    // Rich-text desktop editors use one final insertion, preserving the same
    // draft and selection rather than pasting every ASR hypothesis.
    agent_uses_visible_composer(agent_id) && !agent_uses_current_composer_only(agent_id)
}

// Only a scoped P4 USB button press supplies a positive feedback token.
// macOS update_voice writes to the actual editor, so a cancelled hold must
// preview partials exclusively on the device and in the desktop client.
fn voice_streams_editor_updates(agent_id: &str, token: Option<u32>, wireless: bool) -> bool {
    agent_streams_voice_draft(agent_id) && (wireless || token.unwrap_or_default() == 0)
}

#[test]
fn cancellable_usb_button_partials_never_modify_the_original_editor_draft() {
    for agent in ["codex", "claude-code"] {
        assert!(!voice_streams_editor_updates(agent, Some(1), false));
        assert!(!voice_streams_editor_updates(agent, Some(u32::MAX), false));
        assert!(voice_streams_editor_updates(agent, None, false));
        assert!(voice_streams_editor_updates(agent, Some(0), false));
        assert!(voice_streams_editor_updates(agent, None, true));
        assert!(voice_streams_editor_updates(agent, Some(1), true));
    }
    for agent in ["antigravity", "workbuddy", "deepseek-harness", "mimocode", "minimax"] {
        assert!(!voice_streams_editor_updates(agent, Some(1), false));
        assert!(!voice_streams_editor_updates(agent, None, true));
    }
}

fn device_voice_platform_block_reason(agent_id: &str, platform: &str) -> Option<&'static str> {
    if agent_id == "orca" && !matches!(platform, "macos" | "windows") {
        return Some("Orca 按键语音支持 macOS 和 Windows 桌面版。");
    }
    if agent_id == "minimax" && !matches!(platform, "macos" | "windows") {
        return Some("MiniMax Code 按键语音支持 macOS 和 Windows 桌面版。");
    }
    if agent_id == "hermes" {
        return Some("Hermes 目前只支持状态跟随，暂不支持按键语音输入。");
    }
    if agent_id == "kiro" {
        return Some("Kiro 支持状态跟随，暂不支持按键语音输入。");
    }
    if agent_id == "pi" {
        return Some("Pi 目前只支持状态跟随，暂不支持按键语音输入。");
    }
    if agent_id == "mico" && platform != "windows" {
        return Some("MiCo 按键语音输入仅支持 Windows 桌面版。");
    }
    if agent_id == "opencode" {
        return Some("OpenCode 目前只支持状态跟随，暂不支持按键语音输入。");
    }
    if agent_id == "antigravity" && platform != "macos" {
        return Some("Antigravity 按键语音输入目前支持 macOS 桌面版。");
    }
    if agent_id == "devin" && platform != "windows" {
        return Some("Devin 的按键语音输入仅支持 Windows Devin Desktop。");
    }
    (agent_id == "mimocode" && !matches!(platform, "windows" | "macos")).then_some(
        "MiMo 按键语音支持 Windows 和 macOS 上的 MiMo Desktop，以及 macOS 上的 MiMoCode 终端。当前系统仅支持状态跟随与设备实时对话。",
    )
}

fn visible_composer_agent_label(agent_id: &str) -> &'static str {
    match agent_id {
        "mimocode" => "MiMo Desktop",
        "mico" => "MiCo",
        "orca" => "Orca",
        "workbuddy" => "WorkBuddy",
        "devin" => "Devin",
        "deepseek-harness" => "DeepSeek",
        "antigravity" => "Antigravity",
        "trae" => "TRAE",
        "qoder" => "Qoder",
        "doubao-work" => "豆包工作",
        "qianwen-work" => "千问办公",
        "minimax" => "MiniMax Code",
        "cursor-agent" => "Cursor",
        "claude-code" => "Claude",
        _ => "ChatGPT（Codex）",
    }
}

fn should_locate_desktop_session(locate_desktop: bool, agent_id: &str) -> bool {
    locate_desktop && matches!(agent_id, "codex" | "claude-code")
}

#[tauri::command]
fn check_codex_accessibility_permission() -> serde_json::Value {
    #[cfg(target_os = "macos")]
    let trusted = codex_composer::CodexComposerBridge::accessibility_permission_granted();
    #[cfg(not(target_os = "macos"))]
    let trusted = true;

    serde_json::json!({
        "platform": if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "other"
        },
        "trusted": trusted,
    })
}

#[tauri::command]
async fn dsh_connection_status(session_id: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || dsh_desktop::status(&session_id))
        .await.map_err(|_| "DeepSeek 状态检查未完成".to_string())?
}

#[tauri::command]
async fn connect_dsh_desktop(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let resource = app.path().resource_dir().map_err(|_| "DeepSeek 安装资源不可用")?.join("dsh-bridge/managed-install.js");
        let node = resolve_node_path(&app)?;
        let output = command_for_host(&node).arg(resource).arg("--install")
            .env_remove("NODE_OPTIONS").env_remove("NODE_PATH")
            .stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null())
            .output().map_err(|_| "DeepSeek 本地安装未完成")?;
        if output.stdout.len() > 4096 { return Err("DeepSeek 安装回执无效".to_string()); }
        let receipt: serde_json::Value = serde_json::from_slice(&output.stdout).map_err(|_| "DeepSeek 安装回执无效")?;
        if output.status.success() && receipt["ok"] == true { Ok(receipt) }
        else {
            let code = receipt["code"].as_str().filter(|s| s.len() <= 80 && s.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')).unwrap_or("local-install-unavailable");
            Err(format!("DeepSeek 本地连接未启用：{code}"))
        }
    }).await.map_err(|_| "DeepSeek 本地连接未完成".to_string())?
}

#[tauri::command]
async fn dsh_pair_session(session_id: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || dsh_desktop::pair(&session_id))
        .await.map_err(|_| "DeepSeek 配对未完成".to_string())?
}

#[tauri::command]
async fn check_voice_composer_readiness(agent_id: String) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _gate = desktop_agent::composer_gate()?;
        let active = active_device_voice_context().try_lock()
            .map_err(|_| "请先结束本次语音输入，再检查定位".to_string())?;
        if active.is_some() { return Err("请先结束本次语音输入，再检查定位；未修改草稿".into()); }
        drop(active);
        ensure_pending_voice_writer_released()?;
        // Check/focus only: no recording, draft update, submit, Agent request,
        // session navigation or API-key access is part of this command.
        codex_composer::diagnose_current_composer(&agent_id)
    }).await.map_err(|_| "输入框定位检查线程异常".to_string())?
}

#[tauri::command]
async fn write_workbuddy_voice_test_draft(text: String, app: tauri::AppHandle) -> Result<(), String> {
    if text.trim().is_empty() || text.chars().count() > 2048 {
        return Err("请输入 1–2048 字的测试文本".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        // Serialize against recording startup. This diagnostic only exercises
        // the production draft writer; never send Enter, call an Agent or ASR.
        let _gate = desktop_agent::composer_gate()?;
        let active = active_device_voice_context().try_lock()
            .map_err(|_| "请先结束设备语音输入再测试".to_string())?;
        if active.is_some() { return Err("请等待当前语音输入结束后再测试草稿写入".into()); }
        drop(active);
        ensure_pending_voice_writer_released()?;
        let emitter = &app;
        let id = uuid::Uuid::new_v4().to_string();
        let board_device_id = "";
        let utterance_id = id.as_str();
        let capture_id = id.as_str();
        let connection_id = "";
        let boot_id = "";
        let wireless_route = None;
        let target = P4SessionBinding { agent_id: "workbuddy".into(), ..P4SessionBinding::default() };
        let session_queue_empty_at_start = true;
        let use_current_visible_session = true;
    let context = Arc::new(DeviceVoiceContext {
        capture_order: next_device_voice_order(),
        emitter: emitter.clone(),
        utterance_id: utterance_id.to_string(),
        board_device_id: board_device_id.to_string(),
        capture_id: capture_id.to_string(),
        connection_id: connection_id.to_string(),
        boot_id: boot_id.to_string(),
        wireless_route,
        target,
        session_queue_empty_at_start,
        use_current_visible_session: AtomicBool::new(use_current_visible_session),
        final_requested: AtomicBool::new(false),
        pending_final: Mutex::new(None),
        final_handled: AtomicBool::new(false),
        draft_confirmation: Default::default(),
        following_capture: Mutex::new(None),
        cancelled: AtomicBool::new(false),
        cleanup_started: AtomicBool::new(false),
        lifecycle: Arc::new(device_voice_lifecycle::DeviceVoiceLifecycle::new()),
        latest_revision: AtomicU64::new(0),
        latest_text: Mutex::new(String::new()),
        latest_confidence: Mutex::new(None),
        streaming_error: Mutex::new(String::new()),
        composer_error: Mutex::new(String::new()),
        composer_visible: AtomicBool::new(false),
        feedback_token: None,
        feedback_epoch: 0,
        feedback_inserted: AtomicBool::new(false),
        feedback_draft_sent: None,
        recognizer: Mutex::new(DeviceVoiceInput::default()),
        composer: Mutex::new(None),
        composer_startup_complete: Mutex::new(false),
        composer_startup_ready: Condvar::new(),
        started_at: Instant::now(),
        #[cfg(target_os = "macos")]
        focused_text_target: Mutex::new(None),
    });
        {
            let mut pending = pending_voice_writer().lock().map_err(|_| "旧语音屏障不可用")?;
            if pending.is_some() { return Err("上一段语音writer尚未释放".into()); }
            *pending = Some(context.clone());
        }
        let startup = context.lifecycle.begin_startup()?;
        let bridge = match codex_composer::CodexComposerBridge::start_current("workbuddy", |_| {}) {
            Ok(bridge) => bridge,
            Err(error) => { drop(startup); return Err(error); }
        };
        *context.composer.lock().map_err(|_| "诊断writer状态不可用")? = Some(bridge);
        startup.finish_startup(device_voice_lifecycle::WriterState::Ready)?;
        let result = context.composer.lock().map_err(|_| "诊断writer状态不可用")?
            .as_ref().ok_or("诊断writer缺失")?.update_confirmed(1, &text);
        let released = ensure_device_voice_writer_released(&context);
        result.and(released)
    }).await.map_err(|_| "WorkBuddy 草稿测试线程异常".to_string())?
}

#[tauri::command]
fn request_codex_accessibility_permission() -> serde_json::Value {
    #[cfg(target_os = "macos")]
    let trusted = codex_composer::CodexComposerBridge::request_accessibility_permission();
    #[cfg(not(target_os = "macos"))]
    let trusted = true;

    serde_json::json!({
        "platform": if cfg!(target_os = "macos") {
            "macos"
        } else if cfg!(windows) {
            "windows"
        } else if cfg!(target_os = "linux") {
            "linux"
        } else {
            "other"
        },
        "trusted": trusted,
    })
}

struct PcAudioRecognitionJob {
    emitter: tauri::AppHandle,
    pcm: Vec<u8>,
    board_device_id: String,
    generation: u64,
    capture_id: u64,
}

// At 16 kHz / signed 16-bit mono this holds at most ten seconds of the
// current utterance while local scoped-composer capture is pending. It has
// never been forwarded; it is not retry/replay storage.
const DSH_PENDING_PCM_BYTES: usize = 320_000;
const DSH_PENDING_PCM_CHUNKS: usize = 512;

#[derive(Default)]
struct DeviceVoiceInput {
    recognizer: Option<pc_audio::StreamingSpeechRecognizer>,
    pending_pcm: Vec<Vec<u8>>,
    pending_bytes: usize,
    next_sequence: u64,
    finish_sent: bool,
    closed: bool,
}

impl DeviceVoiceInput {
    fn buffer(&mut self, pcm: Vec<u8>) -> Result<(), String> {
        if self.closed { return Err("语音输入已结束".into()); }
        if self.pending_bytes.saturating_add(pcm.len()) > DSH_PENDING_PCM_BYTES
            || self.pending_pcm.len() >= DSH_PENDING_PCM_CHUNKS {
            self.discard();
            return Err("输入准备超过当前语音缓冲上限；本段已丢弃，请重新按住说话".into());
        }
        self.pending_bytes += pcm.len();
        self.pending_pcm.push(pcm);
        Ok(())
    }

    fn discard(&mut self) {
        self.closed = true;
        self.pending_pcm.clear();
        self.pending_bytes = 0;
        if let Some(recognizer) = self.recognizer.take() { recognizer.cancel(); }
    }
}

#[test]
fn consecutive_recording_keeps_first_final_and_a_separate_ordered_bounded_prefix() {
    let first = device_voice_confirmation::DraftConfirmation::default();
    let mut next = DeviceVoiceInput::default();
    assert!(!first.retire_for_new_capture());
    assert!(first.can_buffer_next(true, true));
    next.buffer(vec![1,2]).unwrap();
    next.buffer(vec![3,4]).unwrap();
    assert!(!first.publish_ready());
    assert!(first.retire_for_new_capture());
    assert_eq!(std::mem::take(&mut next.pending_pcm).concat(), vec![1,2,3,4]);
    assert!(!first.ready());
    let mut limit = DeviceVoiceInput::default();
    limit.buffer(vec![0; DSH_PENDING_PCM_BYTES]).unwrap();
    assert!(limit.buffer(vec![1]).is_err());
    assert!(limit.closed && limit.pending_pcm.is_empty());
}

fn next_device_voice_order() -> u64 {
    static ORDER: AtomicU64 = AtomicU64::new(1);
    ORDER.fetch_add(1, Ordering::Relaxed)
}

struct DeviceVoiceContext {
    capture_order: u64,
    emitter: tauri::AppHandle,
    utterance_id: String,
    board_device_id: String,
    capture_id: String,
    connection_id: String,
    boot_id: String,
    wireless_route: Option<lan_agent::voice::Route>,
    target: P4SessionBinding,
    session_queue_empty_at_start: bool,
    use_current_visible_session: AtomicBool,
    final_requested: AtomicBool,
    pending_final: Mutex<Option<(u64, String, Option<f64>)>>,
    final_handled: AtomicBool,
    draft_confirmation: device_voice_confirmation::DraftConfirmation,
    // Only the writer is active. The next recording can buffer validated PCM
    // while the previous Final is in flight, but cannot own an editor yet.
    following_capture: Mutex<Option<Arc<DeviceVoiceContext>>>,
    cancelled: AtomicBool,
    cleanup_started: AtomicBool,
    lifecycle: Arc<device_voice_lifecycle::DeviceVoiceLifecycle>,
    latest_revision: AtomicU64,
    latest_text: Mutex<String>,
    latest_confidence: Mutex<Option<f64>>,
    streaming_error: Mutex<String>,
    composer_error: Mutex<String>,
    composer_visible: AtomicBool,
    // Some(0) is a capable peer without a current physical button capture.
    feedback_token: Option<u32>,
    feedback_epoch: u64,
    feedback_inserted: AtomicBool,
    feedback_draft_sent: Option<Arc<OnceLock<Instant>>>,
    recognizer: Mutex<DeviceVoiceInput>,
    composer: Mutex<Option<codex_composer::CodexComposerBridge>>,
    composer_startup_complete: Mutex<bool>,
    composer_startup_ready: Condvar,
    started_at: Instant,
    #[cfg(target_os = "macos")]
    focused_text_target: Mutex<Option<codex_composer::FocusedTextTarget>>,
}

// Push-to-talk latency timeline: fixed stage names and elapsed milliseconds
// since audio/begin only; never transcripts, drafts or device identifiers.
fn record_device_voice_timing(context: &DeviceVoiceContext, stage: &str, ok: bool) {
    realtime_chat_log::record(
        &context.utterance_id,
        "device_voice_timing",
        serde_json::json!({
            "stage": stage,
            "ok": ok,
            "elapsedMs": context.started_at.elapsed().as_millis() as u64,
        }),
    );
}

const VISIBLE_COMPOSER_SUBMIT_TIMEOUT: Duration = Duration::from_secs(8);
const VISIBLE_COMPOSER_START_TIMEOUT: Duration = Duration::from_secs(3);
const VISIBLE_COMPOSER_PREPARE_WAIT: Duration = Duration::from_secs(8);

#[derive(Debug, PartialEq, Eq)]
enum VisibleComposerSubmitOutcome {
    Submitted,
    ExplicitFailure(String),
    Unconfirmed(String),
}

fn classify_visible_composer_submit(
    result: Result<Result<serde_json::Value, String>, codex_composer::CodexComposerWaitError>,
) -> VisibleComposerSubmitOutcome {
    match result {
        Ok(Ok(_)) => VisibleComposerSubmitOutcome::Submitted,
        Ok(Err(error))
            if error.starts_with("COMPOSER_SUBMIT_UNCONFIRMED:")
                || error.starts_with("CODEX_SUBMIT_UNCONFIRMED:")
                || error.contains("提交结果未确认") || error.contains("无法安全确认发送结果")
                || error.contains("Codex 已执行一次发送") =>
        {
            VisibleComposerSubmitOutcome::Unconfirmed(error)
        }
        Ok(Err(error)) => VisibleComposerSubmitOutcome::ExplicitFailure(error),
        Err(codex_composer::CodexComposerWaitError::StartTimeout) => {
            VisibleComposerSubmitOutcome::Unconfirmed(
                "Visible composer waited too long to start submission".to_string(),
            )
        }
        Err(codex_composer::CodexComposerWaitError::StartDisconnected) => {
            VisibleComposerSubmitOutcome::Unconfirmed(
                "Visible composer closed before submission started".to_string(),
            )
        }
        Err(codex_composer::CodexComposerWaitError::CompletionTimeout) => {
            VisibleComposerSubmitOutcome::Unconfirmed(
                "Visible composer submission timed out".to_string(),
            )
        }
        Err(codex_composer::CodexComposerWaitError::CompletionDisconnected) => {
            VisibleComposerSubmitOutcome::Unconfirmed(
                "Visible composer closed without confirming submission".to_string(),
            )
        }
    }
}

fn pc_audio_board_binding() -> &'static Mutex<PcAudioBoardBinding> {
    static BINDING: OnceLock<Mutex<PcAudioBoardBinding>> = OnceLock::new();
    BINDING.get_or_init(|| Mutex::new(PcAudioBoardBinding::default()))
}

// Worker-only transaction gate: follow changes and session updates share one
// order. Never acquire this gate from a USB reader, ASR callback or heartbeat.
fn p4_session_update_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

// Empty Antigravity snapshots can be deduplicated because this read-only
// source has no device cards that need the session lease.
#[derive(PartialEq, Eq)]
struct AntigravityEmptySnapshot {
    board: String,
    connection: u64,
    boot: String,
    binding_generation: u64,
}

fn antigravity_empty_snapshot() -> &'static Mutex<Option<AntigravityEmptySnapshot>> {
    static SNAPSHOT: Mutex<Option<AntigravityEmptySnapshot>> = Mutex::new(None);
    &SNAPSHOT
}

fn p4_session_binding() -> &'static Mutex<P4SessionBinding> {
    static BINDING: OnceLock<Mutex<P4SessionBinding>> = OnceLock::new();
    BINDING.get_or_init(|| Mutex::new(P4SessionBinding::default()))
}

fn active_device_voice_context() -> &'static Mutex<Option<Arc<DeviceVoiceContext>>> {
    static CONTEXT: OnceLock<Mutex<Option<Arc<DeviceVoiceContext>>>> = OnceLock::new();
    CONTEXT.get_or_init(|| Mutex::new(None))
}

// Always acquire the writer slot before a following_capture lock. This makes
// the last PCM/End and the transition to the new writer see the same Arc.
fn incoming_voice_capture() -> Option<Arc<DeviceVoiceContext>> {
    let slot = active_device_voice_context().lock().ok()?;
    let writer = slot.as_ref()?;
    let next = writer.following_capture.lock().ok()?;
    Some(next.as_ref().unwrap_or(writer).clone())
}

fn may_follow_voice_writer(old: &DeviceVoiceContext, next: &DeviceVoiceContext) -> bool {
    // Never queue a send-only draft, a different route, or a different editor.
    old.draft_confirmation.can_buffer_next(old.final_requested.load(Ordering::Acquire),
        agent_uses_visible_composer(&old.target.agent_id)
        && old.utterance_id != next.utterance_id
        && old.board_device_id == next.board_device_id
        && old.boot_id == next.boot_id && old.connection_id == next.connection_id
        && match (&old.wireless_route, &next.wireless_route) {
            (None, None) => true,
            (Some(a), Some(b)) => a.same_owner(b),
            _ => false,
        }
        && old.target.agent_id == next.target.agent_id
        && old.target.session_id == next.target.session_id
        && old.session_queue_empty_at_start == next.session_queue_empty_at_start)
}

// Independent of active: a failed newer round must not erase an old Unknown writer.
fn pending_voice_writer() -> &'static Mutex<Option<Arc<DeviceVoiceContext>>> {
    static WRITER: OnceLock<Mutex<Option<Arc<DeviceVoiceContext>>>> = OnceLock::new();
    WRITER.get_or_init(|| Mutex::new(None))
}

fn clear_pending_voice_writer(context: &Arc<DeviceVoiceContext>) {
    if !matches!(context.lifecycle.release_result(), Ok(Some(Ok(())))) { return; }
    if let Ok(mut pending) = pending_voice_writer().lock() {
        if pending.as_ref().is_some_and(|old| Arc::ptr_eq(old, context)) { *pending = None; }
    }
}

// Worker-only: no USB/ASR/heartbeat caller waits for UI release here.
fn ensure_device_voice_writer_released(context: &Arc<DeviceVoiceContext>) -> Result<(), String> {
    use device_voice_lifecycle::{ReleaseRole, WriterState};
    #[cfg(any(windows, target_os = "macos"))]
    if matches!(context.lifecycle.release_result(), Ok(Some(Err(_)))) {
        // Read-only observation of the exact retained Bridge. Do not retry
        // preserve/confirm/cancel after an unknown result.
        let writer = context.composer.lock().map_err(|_| "旧语音writer状态不可用".to_string())?;
        #[cfg(target_os = "macos")]
        let proof = writer.as_ref().map(|w| w.writer_termination_proof()).transpose()?.flatten();
        #[cfg(windows)]
        let proof = writer.as_ref().map(|w| w.reap_owned_writer(VISIBLE_COMPOSER_PREPARE_WAIT)).transpose()?.flatten();
        if let Some(proof) = proof {
            context.lifecycle.observe_terminated_writer(&proof)?;
        }
    }
    let result = match context.lifecycle.release()? {
        ReleaseRole::Waiter(waiter) => waiter.wait(VISIBLE_COMPOSER_PREPARE_WAIT + VISIBLE_COMPOSER_SUBMIT_TIMEOUT),
        ReleaseRole::Owner(mut owner) => {
            let result = (|| -> Result<(), String> {
                match owner.wait_startup(VISIBLE_COMPOSER_PREPARE_WAIT)? {
                    WriterState::NoWriter => Ok(()),
                    WriterState::Ready => {
                        let writer = context.composer.lock().map_err(|_| "旧语音写入通道不可用，释放未确认".to_string())?;
                        writer.as_ref().ok_or_else(|| "旧语音writer缺失，释放未确认".to_string())?.preserve_draft()
                    }
                }
            })();
            owner.finish(result)
        }
    };
    if result.is_ok() { clear_pending_voice_writer(context); }
    result
}

// Caller holds composer_gate, so a newer startup cannot enter during this check.
fn ensure_pending_voice_writer_released() -> Result<(), String> {
    let old = pending_voice_writer().lock().map_err(|_| "旧语音屏障不可用".to_string())?.clone();
    if let Some(old) = old { ensure_device_voice_writer_released(&old)?; }
    Ok(())
}

fn register_device_voice_writer_startup(context: &Arc<DeviceVoiceContext>)
    -> Result<device_voice_lifecycle::StartupPermit, String>
{
    let _gate = desktop_agent::composer_gate()?;
    if !device_voice_target_is_current(context)
        || !active_device_voice_context().lock().map_err(|_| "语音owner不可用")?
            .as_ref().is_some_and(|active| Arc::ptr_eq(active, context)) {
        return Err("当前语音已退役，未启动writer".into());
    }
    let mut pending = pending_voice_writer().lock().map_err(|_| "旧语音屏障不可用")?;
    if pending.as_ref().is_some_and(|old| !Arc::ptr_eq(old, context)) {
        return Err("上一段语音writer尚未确认释放".into());
    }
    *pending = Some(context.clone()); // Register BEFORE admission/spawn/native factory.
    context.lifecycle.begin_startup()
}

fn device_voice_target_snapshot(board_device_id: &str) -> P4SessionBinding {
    let board_device_id = board_device_id.trim();
    let agent_id = resolve_usb_inject_agent_id();
    if let Some(binding) = p4_session_binding().lock().ok().map(|v| v.clone()) {
        if !board_device_id.is_empty() && binding.board_device_id == board_device_id
            && !agent_id.is_empty() && binding.agent_id == agent_id
        {
            if !binding.session_id.is_empty() && !session_lease::usb_target_current(board_device_id, &agent_id, &binding.session_id) {
                // Do not silently retarget a stale explicit selection to 'auto'.
                return P4SessionBinding::default();
            }
            return binding;
        }
    }
    P4SessionBinding {
        board_device_id: board_device_id.to_string(),
        agent_id,
        session_title: String::new(),
        ..P4SessionBinding::default()
    }
}

fn audio_begin_session_queue_empty(payload: &serde_json::Value) -> bool {
    payload
        .get("sessionQueueEmpty")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn should_use_current_visible_session(
    agent_is_frontmost: bool,
    session_queue_empty: bool,
    agent_id: &str,
) -> bool {
    agent_uses_visible_composer(agent_id)
        && (agent_is_frontmost
            || session_queue_empty
            || agent_id == "codex"
            || agent_uses_current_composer_only(agent_id))
}

pub(crate) fn agent_uses_current_composer_only(agent_id: &str) -> bool {
    (cfg!(windows) && agent_id == "mico")
        || (cfg!(any(windows, target_os = "macos")) && agent_id == "orca")
        || matches!(
        agent_id,
        "workbuddy"
            | "devin"
            | "deepseek-harness"
            | "antigravity"
            | "doubao-work"
            | "qianwen-work"
            | "minimax"
            | "trae"
            | "qoder"
            | "mimocode"
    )
}

fn voice_needs_current_composer(
    target: &P4SessionBinding,
    frontmost: bool,
    empty_queue: bool,
    wireless: bool,
) -> bool {
    if wireless && !empty_queue && !agent_uses_current_composer_only(&target.agent_id) {
        return false;
    }
    // A queued display entry is not evidence of an addressable session. Fresh
    // Codex chats can have a visible composer before the session feed has an ID.
    // Let the existing AX bridge validate and pin the unique visible composer;
    // never synthesize an ID or navigate to another conversation here.
    should_use_current_visible_session(frontmost, empty_queue, &target.agent_id)
        || (agent_uses_visible_composer(&target.agent_id) && target.session_id.trim().is_empty())
}

fn device_voice_uses_current_visible_session(context: &DeviceVoiceContext) -> bool {
    context.use_current_visible_session.load(Ordering::SeqCst)
}

fn device_voice_bound_target_is_addressable(
    session_queue_empty: bool,
    target: &P4SessionBinding,
) -> bool {
    !agent_uses_current_composer_only(&target.agent_id)
        && !session_queue_empty
        && !target.session_id.is_empty()
        && !target.session_title.is_empty()
        && (target.agent_id == "claude-code"
            || cfg!(target_os = "macos")
            || target.session_title_unique)
}

fn device_voice_binding_matches(target: &P4SessionBinding, binding: &P4SessionBinding) -> bool {
    binding.board_device_id == target.board_device_id
        && binding.agent_id == target.agent_id
        // Auto mode may follow a newer display session while an utterance is
        // active. Keep the exact composer target captured at audio/begin until
        // that utterance completes; an explicit session change still cancels.
        && ((target.auto_follow && binding.auto_follow)
            || (binding.session_id == target.session_id
                && binding.generation == target.generation))
}

// A MiMo display card cannot address a Desktop editor. Automatic status
// updates may arrive during dictation, but an explicit selection change must
// retire the old recording/confirmation even if the Agent ID is unchanged.
#[cfg(any(windows, test))]
fn mimo_voice_selection_matches(target: &P4SessionBinding, current: Option<&P4SessionBinding>) -> bool {
    let explicit = |binding: &P4SessionBinding| !binding.auto_follow && !binding.session_id.is_empty();
    let Some(binding) = current else { return !explicit(target); };
    if explicit(target) || explicit(binding) {
        return explicit(target) && explicit(binding) && device_voice_binding_matches(target, binding);
    }
    binding.board_device_id == target.board_device_id && binding.agent_id == target.agent_id
}

fn should_preserve_exact_auto_binding(
    current: &P4SessionBinding,
    board_device_id: &str,
    agent_id: &str,
    session_id: &str,
    auto_follow: bool,
) -> bool {
    auto_follow
        && agent_uses_visible_composer(agent_id)
        && session_id.is_empty()
        && current.board_device_id == board_device_id
        && current.agent_id == agent_id
        && !current.session_id.is_empty()
}

fn device_voice_target_is_current(context: &DeviceVoiceContext) -> bool {
    if context.cancelled.load(Ordering::SeqCst) || !context.lifecycle.admission_open() {
        return false;
    }
    if !voice_engine::authorized(&context.board_device_id, &context.boot_id,
        &context.connection_id, &context.target.agent_id) { return false; }
    if let Some(route) = &context.wireless_route {
        if !route.is_current() || resolve_usb_inject_agent_id() != context.target.agent_id { return false; }
        #[cfg(windows)]
        if context.target.agent_id == "mimocode" {
            let binding = lan_agent::voice_target(&context.board_device_id, &context.boot_id);
            return mimo_voice_selection_matches(&context.target, binding.as_ref());
        }
        if !context.session_queue_empty_at_start
            && !agent_uses_current_composer_only(&context.target.agent_id)
        {
            return lan_agent::voice_target(&context.board_device_id, &context.boot_id)
                .is_some_and(|target| target.agent_id == context.target.agent_id
                    && target.session_id == context.target.session_id
                    && !target.session_id.is_empty());
        }
        if device_voice_uses_current_visible_session(context)
            || (cfg!(target_os = "macos") && context.target.agent_id == "mimocode")
            || context.target.session_id.is_empty()
        {
            return true;
        }
        return lan_agent::voice_target(&context.board_device_id, &context.boot_id)
            .is_some_and(|target| device_voice_binding_matches(&context.target, &target));
    }
    if !context.connection_id.is_empty() {
        let manager = context.emitter.state::<usb_serial::UsbSerialManager>();
        let status = manager.status();
        if !status.connected || status.board_device_id != context.board_device_id
            || status.connection_id != context.connection_id || status.boot_id != context.boot_id
            || !manager.session_follow_target_is_current(&context.board_device_id, &context.connection_id, &context.target.agent_id)
        {
            return false;
        }
    }
    #[cfg(windows)]
    if context.target.agent_id == "mimocode" {
        return p4_session_binding().lock().is_ok_and(|binding| {
            let selection = (!binding.board_device_id.is_empty()).then_some(&*binding);
            mimo_voice_selection_matches(&context.target, selection)
        });
    }
    if device_voice_uses_current_visible_session(context) {
        if let Ok(binding) = p4_session_binding().lock() {
            if binding.board_device_id == context.target.board_device_id
                && binding.agent_id == context.target.agent_id
            {
                return true;
            }
        }
        let (agent_id, _) = resolve_usb_inject_target(&context.board_device_id);
        return agent_id == context.target.agent_id;
    }
    #[cfg(target_os = "macos")]
    if context.target.agent_id == "mimocode" {
        if let Ok(binding) = p4_session_binding().lock() {
            if binding.board_device_id == context.target.board_device_id
                && binding.agent_id == context.target.agent_id
            {
                return true;
            }
        }
        if context.target.generation != 0 {
            return false;
        }
        let (agent_id, _) = resolve_usb_inject_target(&context.board_device_id);
        return agent_id == context.target.agent_id;
    }
    if let Ok(binding) = p4_session_binding().lock() {
        if device_voice_binding_matches(&context.target, &binding) {
            return true;
        }
    }
    if context.target.generation != 0 {
        return false;
    }
    let (agent_id, session_id) = resolve_usb_inject_target(&context.board_device_id);
    agent_id == context.target.agent_id
        && session_id
            == if context.target.session_id.is_empty() {
                "auto"
            } else {
                context.target.session_id.as_str()
            }
}

fn p4_session_binding_inject_session_id(target: &P4SessionBinding) -> &str {
    if target.session_id.is_empty() {
        "auto"
    } else {
        target.session_id.as_str()
    }
}

fn device_voice_session_id(context: &DeviceVoiceContext) -> &str {
    if device_voice_uses_current_visible_session(context) {
        "current"
    } else {
        p4_session_binding_inject_session_id(&context.target)
    }
}

fn frozen_device_voice_inject_target(
    voice_utterance_id: &str,
    board_device_id: &str,
    active_utterance_id: &str,
    active_board_device_id: &str,
    target: &P4SessionBinding,
    cancelled: bool,
) -> Option<(String, String)> {
    if voice_utterance_id.is_empty()
        || cancelled
        || voice_utterance_id != active_utterance_id
        || board_device_id != active_board_device_id
    {
        return None;
    }
    Some((
        target.agent_id.clone(),
        p4_session_binding_inject_session_id(target).to_string(),
    ))
}

fn claim_device_voice_final(final_handled: &AtomicBool) -> bool {
    !final_handled.swap(true, Ordering::SeqCst)
}

fn device_voice_composer_mode(context: &DeviceVoiceContext) -> &'static str {
    #[cfg(target_os = "macos")]
    if context.target.agent_id == "mimocode" {
        return if context
            .focused_text_target
            .lock()
            .map(|target| target.is_some())
            .unwrap_or(false)
        {
            "focused-input"
        } else {
            "unavailable"
        };
    }
    if !agent_uses_visible_composer(&context.target.agent_id) {
        "agent-bus"
    } else if context.composer_visible.load(Ordering::SeqCst) {
        "visible"
    } else {
        "unavailable"
    }
}

struct DeviceVoiceFeedbackMessage {
    emitter: tauri::AppHandle,
    connection: u64,
    payload: serde_json::Value,
    draft_sent: Option<Arc<OnceLock<Instant>>>,
}

fn device_voice_feedback_mailbox(
) -> Option<&'static device_voice_feedback::Mailbox<DeviceVoiceFeedbackMessage>> {
    static MAILBOX: OnceLock<device_voice_feedback::Mailbox<DeviceVoiceFeedbackMessage>> =
        OnceLock::new();
    static WORKER: OnceLock<bool> = OnceLock::new();
    let mailbox = MAILBOX.get_or_init(device_voice_feedback::Mailbox::new);
    WORKER
        .get_or_init(|| {
            thread::Builder::new()
                .name("pet-voice-feedback".into())
                .spawn(move || {
                    while let Some(message) = mailbox.receive() {
                        let board = message.payload["boardDeviceId"].as_str().unwrap_or_default();
                        let realtime = realtime_chat::status();
                        if realtime.active && realtime.board_device_id == board {
                            continue;
                        }
                        let manager = message.emitter.state::<usb_serial::UsbSerialManager>();
                        if manager.send_voice_feedback(board, message.connection, &message.payload).is_ok() {
                            if let Some(sent) = message.draft_sent {
                                let _ = sent.set(Instant::now());
                            }
                        }
                    }
                })
                .is_ok()
        })
        .then_some(mailbox)
}

fn publish_device_voice_feedback(
    context: &DeviceVoiceContext, display: device_voice_feedback::Display<'_>, revision: u64,
) {
    if context.feedback_epoch == 0 {
        return;
    }
    let Ok(connection) = context.connection_id.parse::<u64>() else {
        return;
    };
    let projection = device_voice_feedback::Projection {
        board: &context.board_device_id,
        boot: &context.boot_id,
        capture: &context.utterance_id,
        token: context.feedback_token.unwrap_or(0),
        display,
        revision,
        inserted: context.feedback_inserted.load(Ordering::Acquire),
    };
    if let (Some(payload), Some(mailbox)) = (projection.payload(), device_voice_feedback_mailbox()) {
        mailbox.publish(
            context.feedback_epoch,
            revision,
            display.phase,
            DeviceVoiceFeedbackMessage {
                emitter: context.emitter.clone(),
                connection,
                payload,
                draft_sent: (display.phase == "draft_ready")
                    .then(|| context.feedback_draft_sent.clone())
                    .flatten(),
            },
        );
    }
}

const ANTIGRAVITY_DRAFT_UNCONFIRMED: &str = "Antigravity 草稿写入未确认";
const MINIMAX_DRAFT_UNCONFIRMED: &str = "MiniMax Code 草稿写入未确认";
const DRAFT_UNCONFIRMED_CODE: &str = device_voice_feedback::DRAFT_UNCONFIRMED;

fn device_voice_draft_unconfirmed(agent_id: &str, error: &str) -> bool {
    // update_confirmed can time out after the editor received all or part of
    // the suffix. Retire the recording without arming a confirm or replay.
    let update_timeout = error.contains("语音草稿写入结果未确认");
    match agent_id {
        "antigravity" => error.contains(ANTIGRAVITY_DRAFT_UNCONFIRMED) || update_timeout,
        "orca" => error.contains("Orca 草稿写入未确认") || update_timeout,
        "minimax" => error.contains(MINIMAX_DRAFT_UNCONFIRMED)
            || (cfg!(target_os = "macos") && update_timeout),
        _ => false,
    }
}

// Only fixed categories may leave the composer via diagnostics. A failed
// post can include a secondary caret/focus error; uncertainty takes priority.
fn device_voice_composer_error_kind(agent_id: &str, error: &str) -> &'static str {
    if agent_id == "codex" {
        // Match the fixed messages emitted by Get-CodexVoiceWindow and its
        // UIA checks. The wrapping exception may contain user paths or text.
        for (marker, kind) in [
            ("未检测到 Codex 桌面版", "codex_desktop_missing"),
            ("未找到正在运行的 codex", "codex_desktop_missing"),
            ("没有可用的桌面窗口", "codex_window_missing"),
            ("Open the intended Codex window", "codex_window_missing"),
            ("检测到多个 Codex 窗口", "codex_window_ambiguous"),
            ("恢复期间发现多个目标主窗口", "codex_window_ambiguous"),
            ("Multiple Codex windows", "codex_window_ambiguous"),
            ("无法确认 Codex 桌面主窗口", "codex_window_unverified"),
            ("恢复期间原主窗口已无法确认", "codex_window_unverified"),
            ("原 Codex 窗口已变化", "codex_window_changed"),
            ("Codex 输入页面与原窗口不一致", "codex_window_changed"),
            ("目标 Agent 主窗口已变化", "codex_window_changed"),
            ("目标进程已变化", "codex_window_changed"),
            ("Codex 对话窗口尚未恢复", "codex_restore_timeout"),
            ("无法激活目标 Agent 窗口", "codex_activate_failed"),
            ("主窗口无法切换到前台", "codex_activate_failed"),
            ("已离开前台", "lost_foreground"),
            ("已失去前台焦点", "lost_foreground"),
            ("焦点已移出原输入框", "focus_rejected"),
            ("原输入框未能保持焦点", "focus_rejected"),
            ("Visible Agent 输入框未就绪", "codex_editor_missing"),
            ("前台输入框无法定位", "codex_editor_missing"),
            ("No writable visible semantic composer", "codex_editor_missing"),
        ] {
            if error.contains(marker) { return kind; }
        }
    }
    if device_voice_draft_unconfirmed(agent_id, error) {
        "draft_unconfirmed"
    } else if agent_id == "minimax" && error.contains("MiniMax Code 原稿已变化") {
        "draft_changed"
    } else if agent_id == "minimax" && error.contains("MiniMax Code 无法确认末尾光标") {
        "caret_unconfirmed"
    } else if agent_id == "minimax" && error.contains("MiniMax Code 对话或输入焦点已变化") {
        "composer_changed"
    } else if error.contains("did not confirm")
        || error.contains("未确认语音文字写入")
        || error.contains("没有确认语音文本")
    {
        "readback_timeout"
    } else if error.contains("edited outside")
        || error.contains("草稿已被其他操作修改")
        || error.contains("输入框已被手动修改")
    {
        "external_edit"
    } else if error.contains("changed during") || error.contains("焦点或草稿已变化") {
        "composer_changed"
    } else if error.contains("keyboard focus") || error.contains("无法获得焦点") {
        "focus_rejected"
    } else if error.contains("已不在前台") || error.contains("foreground") {
        "lost_foreground"
    } else if error.contains("未确认") {
        "bridge_timeout"
    } else {
        "other"
    }
}

#[test]
fn minimax_posted_voice_is_terminal_and_not_a_confirmable_draft() {
    let update = "MiniMax Code macOS 前台语音更新失败: MiniMax Code 草稿写入未确认，MiniMax Code 无法确认末尾光标";
    assert!(device_voice_draft_unconfirmed("minimax", update));
    assert_eq!(device_voice_composer_error_kind("minimax", update), "draft_unconfirmed");
    assert_eq!(DRAFT_UNCONFIRMED_CODE, "VISIBLE_COMPOSER_DRAFT_UNCONFIRMED");
    let result = device_voice_feedback::display("error", "private draft", DRAFT_UNCONFIRMED_CODE);
    assert_eq!(result.phase, "submit_unknown");
    assert_eq!(result.draft_outcome, Some(device_voice_feedback::DraftOutcome::Unconfirmed));
    assert_eq!(device_voice_draft_unconfirmed("minimax", "语音草稿写入结果未确认，请检查输入框"),
        cfg!(target_os = "macos"));
    for agent in ["workbuddy", "antigravity", "codex", "mimocode"] {
        assert!(!device_voice_draft_unconfirmed(agent, update));
    }
    for error in ["Antigravity 草稿写入未确认", "COMPOSER_SUBMIT_UNCONFIRMED: MiniMax Code 提交结果未确认"] {
        assert!(!device_voice_draft_unconfirmed("minimax", error));
    }
}

#[test]
fn minimax_prewrite_guards_are_redacted_and_distinct_from_a_post() {
    for (message, kind) in [
        ("MiniMax Code 原稿已变化", "draft_changed"),
        ("MiniMax Code 无法确认末尾光标", "caret_unconfirmed"),
        ("MiniMax Code 对话或输入焦点已变化", "composer_changed"),
        ("unclassified", "other"),
    ] {
        let error = format!("{message} [private-draft-fixture]");
        assert!(!device_voice_draft_unconfirmed("minimax", &error));
        assert_eq!(device_voice_composer_error_kind("minimax", &error), kind);
        assert_eq!(device_voice_composer_error_kind("workbuddy", &error), "other");
    }
}

fn emit_device_voice_transcript(
    context: &DeviceVoiceContext,
    phase: &str,
    revision: u64,
    text: &str,
    is_final: bool,
    outcome: Result<(), (&str, &str)>,
) {
    let ok = outcome.is_ok();
    let (code, error) = outcome.err().unwrap_or_default();
    let composer_error = context
        .composer_error
        .lock()
        .map(|value| value.clone())
        .unwrap_or_default();
    let confidence = context
        .latest_confidence
        .lock()
        .map(|value| *value)
        .unwrap_or(None);
    let mut event = serde_json::json!({
        "utteranceId": context.utterance_id,
        "transport": if context.wireless_route.is_some() { "wifi" } else { "usb" },
        "captureId": context.capture_id,
        "captureOrder": context.capture_order,
        "connectionId": context.connection_id,
        "bootId": context.boot_id,
        "boardDeviceId": context.board_device_id,
        "agentId": context.target.agent_id,
        "sessionId": device_voice_session_id(context),
        "sessionQueueEmpty": context.session_queue_empty_at_start,
        "revision": revision,
        "text": text,
        "isFinal": is_final,
        "phase": phase,
        "ok": ok,
        "confidence": confidence,
        "composerMode": device_voice_composer_mode(context),
        "pasteOnly": cfg!(target_os = "macos") && context.target.agent_id == "antigravity",
        "finalAppend": agent_uses_visible_composer(&context.target.agent_id)
            && !voice_streams_editor_updates(&context.target.agent_id, context.feedback_token, context.wireless_route.is_some()),
        "composerError": composer_error,
        "error": error,
    });
    if matches!(context.lifecycle.stop_reason(), Ok(Some(device_voice_lifecycle::StopReason::DeliveryError(_)))) {
        event["failureDomain"] = serde_json::json!("delivery");
    }
    if !code.is_empty() {
        event["code"] = serde_json::json!(code);
    }
    if ok && phase == "submitted" && device_voice_session_id(context) == "current" {
        session_lease::submission::current(context);
    }
    publish_device_voice_feedback(context, device_voice_feedback::display(phase, text, code), revision);
    let _ = context.emitter.emit("voice-transcript", event);
}

fn complete_device_voice_context(context: &Arc<DeviceVoiceContext>) {
    retire_device_voice_input(context);
    schedule_device_voice_cleanup(context, "");
}

fn clear_active_device_voice_context(context: &Arc<DeviceVoiceContext>) {
    if let Ok(mut input) = context.recognizer.lock() { input.discard(); }
    if let Ok(mut active) = active_device_voice_context().lock() {
        if active.as_ref().is_some_and(|current| Arc::ptr_eq(current, context)) { *active = None; }
    }
}

fn usb_voice_scope_detached(
    board: &str, connection: &str, boot: &str, status: &usb_serial::UsbConnectionStatus,
) -> bool {
    !connection.is_empty() && (!status.connected || status.board_device_id != board
        || status.connection_id != connection || status.boot_id != boot)
}

fn retire_changed_device_voice_transport(
    context: &Arc<DeviceVoiceContext>, manager: &usb_serial::UsbSerialManager,
) {
    if context.cancelled.load(Ordering::SeqCst) { return; }
    // Read after capturing the owner. A missed Wi-Fi poll cannot retire a route.
    let detached = match &context.wireless_route {
        Some(route) => route.retired(),
        None => usb_voice_scope_detached(&context.board_device_id, &context.connection_id,
            &context.boot_id, &manager.status()),
    };
    if !detached { return; }
    if context.final_handled.load(Ordering::SeqCst) {
        // Final can precede the editor write. Only an unconfirmed READY draft
        // can be preserved here. A racing press or submit keeps ownership.
        if context.draft_confirmation.claim_for_desktop_task() {
            record_device_voice_timing(context, "draft_detached", true);
            complete_device_voice_context(context);
            notify_preserved_draft(context, "draft_released");
        }
    } else if context.wireless_route.is_none() {
        fail_device_voice_stage(context, device_voice_feedback::INTERRUPTED,
            "USB 设备已断开或重新连接，本段录音已停止；连接就绪后请重新按住说话");
    }
}

fn mark_visible_composer_startup_complete(context: &DeviceVoiceContext) {
    if let Ok(mut complete) = context.composer_startup_complete.lock() {
        *complete = true;
    }
    context.composer_startup_ready.notify_all();
}

fn wait_for_visible_composer_startup(context: &DeviceVoiceContext) {
    let Ok(complete) = context.composer_startup_complete.lock() else {
        return;
    };
    let budget = VISIBLE_COMPOSER_PREPARE_WAIT;
    // A short recording can finish while Windows is still reattaching the
    // tray window. Allow the existing writer to finish its one startup attempt.
    #[cfg(windows)]
    let budget = if device_voice_uses_current_visible_session(context) {
        Duration::from_secs(codex_composer::CODEX_COMPOSER_STARTUP_TIMEOUT_SECS)
    } else {
        budget
    };
    drop(context.composer_startup_ready.wait_timeout_while(complete, budget, |done| {
        !*done && !context.cancelled.load(Ordering::SeqCst)
    }));
}

fn retire_device_voice_input(context: &Arc<DeviceVoiceContext>) -> bool {
    let _ = context.lifecycle.close_admission();
    let first = !context.cancelled.swap(true, Ordering::SeqCst);
    // A failed/detached writer must not start buffered input on a new target.
    let waiting = context.following_capture.lock().ok().and_then(|mut next| next.take());
    if let Some(next) = waiting {
        fail_device_voice_context(&next, "上一段语音未完成，后续录音未写入，请核对原对话后重试。");
    }
    context.composer_startup_ready.notify_all();
    if let Ok(mut input) = context.recognizer.lock() { input.discard(); }
    if let Ok(mut pending) = context.pending_final.lock() { pending.take(); }
    first
}

fn finish_stopping_device_voice_context(
    context: &Arc<DeviceVoiceContext>, reason: &str, emit_cancelled: bool,
) -> Result<(), String> {
    if emit_cancelled { cancel_device_voice_context(context, reason); }
    let result = ensure_device_voice_writer_released(context);
    if result.is_ok() { clear_active_device_voice_context(context); }
    result
}

fn stop_device_voice_context(
    context: &Arc<DeviceVoiceContext>,
    reason: &str,
    emit_cancelled: bool,
) -> Result<(), String> {
    if !emit_cancelled { retire_device_voice_input(context); }
    finish_stopping_device_voice_context(context, reason, emit_cancelled)
}

fn cancel_device_voice_context(context: &Arc<DeviceVoiceContext>, reason: &str) {
    let won = context.lifecycle.stop_once(device_voice_lifecycle::StopReason::Cancelled(reason.into()));
    retire_device_voice_input(context);
    if matches!(won, Ok(true)) {
        context.final_handled.store(true, Ordering::SeqCst);
        let revision = context.latest_revision.load(Ordering::SeqCst);
        let text = context.latest_text.lock().map(|value| value.clone()).unwrap_or_default();
        emit_device_voice_transcript(context, "cancelled", revision, &text, false, Err(("", reason)));
    }
    schedule_device_voice_cleanup(context, reason);
}

fn supersede_device_voice_context(context: &Arc<DeviceVoiceContext>) -> Result<(), String> {
    stop_device_voice_context(context, "superseded by a new device recording", false)
}

fn completed_voice_can_yield_to_task(same_board: bool, final_handled: bool, draft_ready: bool, cancelled: bool) -> bool {
    same_board && final_handled && draft_ready && !cancelled
}

// Caller owns composer_gate, so a new recording cannot replace this context.
// Completed push-to-talk drafts used to retain the input lock indefinitely,
// even after the user had manually sent/cleared that draft in the client.
fn release_completed_voice_for_desktop_task(board: &str) -> Result<(), &'static str> {
    let context = active_device_voice_context().lock()
        .map_err(|_| "voice_busy")?.clone();
    let Some(context) = context else {
        return ensure_pending_voice_writer_released().map_err(|_| "voice_release_failed");
    };
    if !completed_voice_can_yield_to_task(
        context.board_device_id == board,
        context.final_handled.load(Ordering::SeqCst),
        context.draft_confirmation.ready(),
        context.cancelled.load(Ordering::SeqCst),
    ) { return Err("voice_busy"); }
    // Atomically exclude the physical Confirm key before releasing ownership.
    // A submission already in flight is never interrupted or assumed complete.
    if !context.draft_confirmation.claim_for_desktop_task() { return Err("voice_busy"); }
    // Preserve the text exactly; task preflight still rejects a nonempty draft.
    let released = supersede_device_voice_context(&context);
    notify_preserved_draft(&context, "draft_released");
    released.map_err(|_| "voice_release_failed")?;
    ensure_pending_voice_writer_released().map_err(|_| "voice_release_failed")
}

fn interrupt_dsh_session(session_id: &str) -> Result<(), String> {
    let cap = dsh_auth::load("voice")?;
    let receipt = dsh_auth::post(&cap, "/interrupt", &serde_json::json!({ "sessionId": session_id }))?;
    if receipt["sessionId"] != session_id { return Err("DSH cancel receipt mismatch".into()); }
    Ok(())
}

fn submit_device_voice_via_agent_bus(context: Arc<DeviceVoiceContext>, text: String) {
    if !device_voice_target_is_current(&context) {
        cancel_device_voice_context(&context, "voice target changed before final submission");
        return;
    }
    handle_incoming_usb_message_with_voice_feedback(
        &context.emitter,
        "input/action".to_string(),
        serde_json::json!({
            "view": "voice_input",
            "state": text,
            "type": "voice_ptt_streaming_stt",
            "event": "device.microphone.hold",
            "boardDeviceId": context.board_device_id,
            "voiceUtteranceId": context.utterance_id,
            "requestId": format!("p4-device-ptt-{}", context.utterance_id),
        }),
        Some(context.clone()),
    );
}

fn report_device_voice_delivery_failure(
    context: &Arc<DeviceVoiceContext>,
    revision: u64,
    text: &str,
    error: &str,
    message: &str,
    code: &str,
) {
    let won = context.lifecycle.stop_once(device_voice_lifecycle::StopReason::DeliveryError(error.into()));
    retire_device_voice_input(context);
    if !matches!(won, Ok(true)) { schedule_device_voice_cleanup(context, error); return; }

    if let Ok(mut composer_error) = context.composer_error.lock() {
        *composer_error = error.to_string();
    }
    // Business uncertainty is terminal and must not be presented as a known
    // rejection. Ownership cleanup below remains identical: no submit replay.
    let phase = if code == "VISIBLE_COMPOSER_UNCONFIRMED" { "submit_unknown" } else { "error" };
    emit_device_voice_transcript(context, phase, revision, text, true, Err((code, error)));
    let _ = context.emitter.emit(
        "usb-input-action-result",
        serde_json::json!({
            "ok": false,
            "pending": false,
            "view": "voice_input",
            "utteranceId": context.utterance_id,
            "captureId": context.capture_id,
            "connectionId": context.connection_id,
            "bootId": context.boot_id,
            "boardDeviceId": context.board_device_id,
            "text": text,
            "agentId": context.target.agent_id,
            "sessionId": device_voice_session_id(context),
            "message": message,
            "error": error,
            "code": code,
            "composerMode": device_voice_composer_mode(context),
        "pasteOnly": cfg!(target_os = "macos") && context.target.agent_id == "antigravity",
            "composerError": error,
        }),
    );
    schedule_device_voice_cleanup(context, error);
}

fn stage_device_voice_final(
    context: Arc<DeviceVoiceContext>, revision: u64, text: String, confidence: Option<f64>,
) {
    if context.cancelled.load(Ordering::SeqCst) || !context.lifecycle.admission_open() { return; }
    // Same context/capture owns this cache. A provider Final is not a physical
    // End: keep validating USB PCM until the actual scoped End is received.
    let cached = (|| -> Result<bool, String> {
        let mut pending = context.pending_final.lock().map_err(|_| "语音Final缓存不可用".to_string())?;
        if !context.final_requested.load(Ordering::SeqCst) {
            if pending.is_none() { *pending = Some((revision, text.clone(), confidence)); }
            return Ok(true);
        }
        Ok(false)
    })();
    match cached {
        Ok(true) => return,
        Err(error) => { fail_device_voice_context(&context, &error); return; }
        Ok(false) => {}
    }
    if !claim_device_voice_final(&context.final_handled) { return; }
    let final_context = context.clone();
    if thread::Builder::new().name("pet-device-voice-finalize".into()).spawn(move || {
        finalize_device_voice_final(final_context, revision, text, confidence);
    }).is_err() {
        report_device_voice_delivery_failure(&context, revision, "", "无法启动本段语音草稿处理", "草稿未写入或发送", "VOICE_FINALIZE_UNAVAILABLE");
    }
}

// A stopped local round is not evidence that its route changed. Recheck
// admission before publishing cancellation because startup can fail concurrently.
fn device_voice_finalization_target_is_current(context: &Arc<DeviceVoiceContext>, reason: &str) -> bool {
    if context.cancelled.load(Ordering::SeqCst) || !context.lifecycle.admission_open() { return false; }
    if device_voice_target_is_current(context) { return true; }
    if !context.cancelled.load(Ordering::SeqCst) && context.lifecycle.admission_open() {
        cancel_device_voice_context(context, reason);
    }
    false
}

fn finalize_device_voice_final(
    context: Arc<DeviceVoiceContext>,
    revision: u64,
    text: String,
    confidence: Option<f64>,
) {
    let text = text.trim().to_string();
    if text.is_empty() || !context.final_requested.load(Ordering::SeqCst) {
        return;
    }
    if !device_voice_finalization_target_is_current(&context, "voice target changed during recognition") {
        return;
    }
    context.latest_revision.store(revision, Ordering::SeqCst);
    if let Ok(mut latest_text) = context.latest_text.lock() {
        *latest_text = text.clone();
    }
    if let Ok(mut latest_confidence) = context.latest_confidence.lock() {
        *latest_confidence = confidence;
    }
    emit_device_voice_transcript(&context, "finalizing", revision, &text, true, Ok(()));

    #[cfg(target_os = "macos")]
    if context.target.agent_id == "mimocode" {
        // ASR and native preparation run concurrently. Only this finalization
        // worker waits; USB PCM/Finish and ASR callbacks never wait for AX.
        let ready = context.composer_startup_complete.lock().ok().and_then(|complete|
            context.composer_startup_ready.wait_timeout_while(complete, VISIBLE_COMPOSER_PREPARE_WAIT,
                |complete| !*complete && !context.cancelled.load(Ordering::SeqCst)).ok()
        ).is_some_and(|(complete, _)| *complete);
        if !device_voice_finalization_target_is_current(&context, "MiMo target changed during preparation") { return; }
        if !ready {
            crate::realtime_chat_log::record("", "mimo_voice_target",
                serde_json::json!({"stage":"insert", "ok":false, "reason":"prepare_timeout"}));
            report_device_voice_delivery_failure(&context, revision, &text,
                "MiMo Desktop 输入框准备超时；请打开目标输入框后重试", "MiMo 草稿未写入或发送", "FOCUSED_TEXT_INPUT_UNAVAILABLE");
            return;
        }
        let target = context
            .focused_text_target
            .lock()
            .ok()
            .and_then(|target| target.as_ref().cloned());
        let Some(target) = target else {
            let error = context
                .composer_error
                .lock()
                .map(|value| value.clone())
                .unwrap_or_default();
            crate::realtime_chat_log::record("", "mimo_voice_target",
                serde_json::json!({"stage":"insert", "ok":false, "reason":"target_unavailable"}));
            let unavailable =
                "MiMo Desktop / MiMoCode 当前光标未定位，本次语音未写入；请先点击 MiMo Desktop 输入框或 MiMoCode 终端输入位置".to_string();
            report_device_voice_delivery_failure(
                &context,
                revision,
                &text,
                if error.trim().is_empty() {
                    unavailable.as_str()
                } else {
                    error.as_str()
                },
                &unavailable,
                "FOCUSED_TEXT_INPUT_UNAVAILABLE",
            );
            return;
        };
        thread::spawn(move || {
            if !device_voice_target_is_current(&context) {
                crate::realtime_chat_log::record("", "mimo_voice_target",
                    serde_json::json!({"stage":"insert", "ok":false, "reason":"target_changed"}));
                cancel_device_voice_context(
                    &context,
                    "voice target changed before MiMoCode draft insertion",
                );
                return;
            }
            let insertion = codex_composer::insert_at_focused_text_target(&target, &text);
            crate::realtime_chat_log::record("", "mimo_voice_target",
                serde_json::json!({"stage":"insert", "ok":insertion.is_ok(),
                    "reason":insertion.as_ref().err().map(|error| mimo_voice_diagnostics::failure_reason(error)).unwrap_or("written")}));
            match insertion {
                Ok(()) => {
                    if let Ok(mut composer_error) = context.composer_error.lock() {
                        composer_error.clear();
                    }
                    context.feedback_inserted.store(true, Ordering::Release);
                    publish_ready_device_voice_draft(&context, revision, &text);
                }
                Err(error) => report_device_voice_delivery_failure(
                    &context,
                    revision,
                    &text,
                    &error,
                    "MiMo Desktop / MiMoCode 当前光标草稿写入失败",
                    "FOCUSED_TEXT_INPUT_FAILED",
                ),
            }
        });
        return;
    }

    if agent_uses_visible_composer(&context.target.agent_id) {
        wait_for_visible_composer_startup(&context);
        record_device_voice_timing(&context, "composer_wait_done", true);
        if !device_voice_finalization_target_is_current(&context, "voice target changed while preparing the visible composer") {
            return;
        }
    }

    let composer_update = context.composer.lock().ok().and_then(|composer| {
        composer
            .as_ref()
            .map(|bridge| bridge.update_confirmed(revision, &text))
    });
    let posted_only = cfg!(target_os = "macos") && context.target.agent_id == "antigravity";
    record_device_voice_timing(
        &context,
        if posted_only { "draft_posted" } else { "draft_written" },
        matches!(composer_update, Some(Ok(_))),
    );
    if let Some(Err(error)) = &composer_update {
        let kind = device_voice_composer_error_kind(&context.target.agent_id, error);
        realtime_chat_log::record(
            &context.utterance_id,
            "device_voice_timing",
            serde_json::json!({ "stage": "draft_failed", "ok": false, "errorKind": kind }),
        );
    }
    let Some(update_result) = composer_update else {
        if agent_uses_visible_composer(&context.target.agent_id) {
            let agent_label = visible_composer_agent_label(&context.target.agent_id);
            let error = context
                .composer_error
                .lock()
                .map(|value| value.clone())
                .unwrap_or_default();
            let unavailable = format!("{agent_label} 前台会话未定位，语音草稿未写入");
            report_device_voice_delivery_failure(
                &context,
                revision,
                &text,
                if error.trim().is_empty() {
                    unavailable.as_str()
                } else {
                    error.as_str()
                },
                &unavailable,
                "VISIBLE_COMPOSER_UNAVAILABLE",
            );
        } else {
            publish_ready_device_voice_draft(&context, revision, &text);
        }
        return;
    };
    let receipt = match update_result {
        Ok(receipt) => receipt,
        Err(error) => {
            let agent_label = visible_composer_agent_label(&context.target.agent_id);
            let (code, message) = if device_voice_draft_unconfirmed(&context.target.agent_id, &error) {
                (DRAFT_UNCONFIRMED_CODE, format!("{agent_label} 草稿写入未确认，请先检查原输入框。尚未发送。"))
            } else {
                ("VISIBLE_COMPOSER_DRAFT_FAILED", format!("{agent_label} 语音草稿写入失败"))
            };
            report_device_voice_delivery_failure(&context, revision, &text, &error, &message, code);
            return;
        }
    };
    context.feedback_inserted.store(
        draft_insertion_verified(receipt, posted_only), Ordering::Release,
    );
    finish_device_voice_draft(&context, revision, &text, receipt);
}

fn publish_ready_device_voice_draft(context: &Arc<DeviceVoiceContext>, revision: u64, text: &str) {
    finish_device_voice_draft(context, revision, text, codex_composer::DraftReceipt::Written);
}

fn draft_insertion_verified(receipt: codex_composer::DraftReceipt, posted_only: bool) -> bool {
    !posted_only && receipt == codex_composer::DraftReceipt::Written
}

// Orca Chat only accepts drafts. Even a physical confirm queued during ASR
// must retire with the recording, without emitting a submit request.
fn terminal_draft_phase(agent: &str, receipt: codex_composer::DraftReceipt) -> Option<&'static str> {
    use codex_composer::DraftReceipt::*;
    match (agent, receipt) {
        ("orca", Written) => Some("draft_inserted"),
        ("orca", _) | (_, ManualReview) => Some("draft_posted"),
        _ => None,
    }
}

#[test]
fn orca_verified_and_unverified_drafts_never_arm_submit() {
    use codex_composer::DraftReceipt::*;
    assert_eq!(terminal_draft_phase("orca", Written), Some("draft_inserted"));
    let result = device_voice_feedback::display("draft_inserted", "", "");
    assert_eq!(result.phase, "submit_unknown");
    assert_eq!(result.draft_outcome, Some(device_voice_feedback::DraftOutcome::Inserted));
    assert!(draft_insertion_verified(Written, false));
    assert!(!draft_insertion_verified(Written, true));
    for receipt in [Posted, ManualReview] {
        assert_eq!(terminal_draft_phase("orca", receipt), Some("draft_posted"));
        assert!(!draft_insertion_verified(receipt, false));
        assert!(!draft_insertion_verified(receipt, true));
    }
    assert_eq!(terminal_draft_phase("antigravity", Posted), None);
    assert_eq!(terminal_draft_phase("antigravity", ManualReview), Some("draft_posted"));
    assert_eq!(terminal_draft_phase("mico", Written), None);
}

fn finish_device_voice_draft(context: &Arc<DeviceVoiceContext>, revision: u64, text: &str, receipt: codex_composer::DraftReceipt) {
    // The editor already returned a receipt. Losing the target now revokes
    // the chance to submit, but cannot undo an insertion on the old target.
    if !device_voice_target_is_current(context) {
        let phase = terminal_draft_phase(&context.target.agent_id, receipt).unwrap_or("draft_released");
        retire_draft_after_target_change(context, phase);
        return;
    }
    // Serialize publishing with both capture admission and physical Confirm.
    // A queued round owns the newest button token. Never arm its predecessor.
    let submit = {
        let Ok(mut active) = active_device_voice_context().lock() else { return };
        if !active.as_ref().is_some_and(|c| Arc::ptr_eq(c, context))
            || context.cancelled.load(Ordering::Acquire) { return; }
        let next = context.following_capture.lock().ok().and_then(|mut slot| slot.take());
        if let Some(next) = next.filter(|n| !n.cancelled.load(Ordering::Acquire)) {
            *active = Some(next.clone());
            drop(active);
            record_device_voice_timing(context, "draft_preserved_for_next", true);
            start_admitted_voice_writer(next, Some(context.clone()));
            return;
        }
        if let Some(phase) = terminal_draft_phase(&context.target.agent_id, receipt) {
            context.draft_confirmation.retire_unconfirmed();
            drop(active);
            emit_device_voice_transcript(context, phase, revision, text, true, Ok(()));
            complete_device_voice_context(context);
            return;
        }
        context.draft_confirmation.publish_ready()
    };
    if !submit && !context.draft_confirmation.ready() && context.draft_confirmation.wireless_expired(Instant::now()) {
        notify_preserved_draft(context, "draft_expired");
        complete_device_voice_context(context);
        return;
    }
    emit_device_voice_transcript(context, "draft_ready", revision, text, true, Ok(()));
    if submit {
        submit_confirmed_device_voice_draft(context.clone());
    } else {
        schedule_draft_expiry(context);
    }
}

fn retire_draft_after_target_change(context: &Arc<DeviceVoiceContext>, phase: &str) {
    if context.cancelled.load(Ordering::Acquire) || !context.lifecycle.admission_open() { return; }
    context.draft_confirmation.retire_unconfirmed();
    complete_device_voice_context(context);
    notify_preserved_draft(context, phase);
}

fn notify_preserved_draft(context: &DeviceVoiceContext, phase: &str) {
    let revision = context.latest_revision.load(Ordering::Acquire);
    let text = context.latest_text.lock().map(|v| v.clone()).unwrap_or_default();
    record_device_voice_timing(context, phase, true);
    emit_device_voice_transcript(context, phase, revision, &text, true, Ok(()));
}

// A single timer per written draft. It owns neither the editor nor the audio
// context and never synthesizes a press. The USB write receipt can arrive
// after draft_ready, so re-read the actual deadline on wakeup.
fn schedule_draft_expiry(context: &Arc<DeviceVoiceContext>) {
    let weak = Arc::downgrade(context);
    tauri::async_runtime::spawn(async move {
        loop {
            let Some(context) = weak.upgrade() else { return };
            let Some(until) = context.draft_confirmation.deadline(context.feedback_draft_sent.as_deref()) else { return };
            let remaining = until.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                let delay = remaining.min(device_voice_feedback::CONFIRM_WINDOW);
                drop(context);
                tokio::time::sleep(delay).await;
                continue;
            }
            let claimed = active_device_voice_context().lock().is_ok_and(|slot| {
                slot.as_ref().is_some_and(|active| Arc::ptr_eq(active, &context))
                    && !context.cancelled.load(Ordering::Acquire)
                    && context.draft_confirmation.claim_for_desktop_task()
            });
            if claimed {
                complete_device_voice_context(&context);
                notify_preserved_draft(&context, "draft_expired");
            }
            return;
        }
    });
}

fn input_event_matches_device_voice_confirm(
    topic: &str,
    payload: &serde_json::Value,
    board_device_id: &str,
    draft_ready: bool,
    cancelled: bool,
) -> bool {
    if topic != "input/event"
        || payload.get("action").and_then(serde_json::Value::as_str) != Some("page_enter")
        || payload.get("context").is_some_and(|v| v != "main")
        || payload.get("gesture").is_some_and(|v| v != "short_press")
        || (payload["_nativeUsbScope"]["runtime"] == "esp-p4"
            && (payload["context"] != "main" || payload["gesture"] != "short_press"
                || payload["handledLocally"] != false))
        || payload
            .get("handledLocally")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        || !draft_ready
        || cancelled
    {
        return false;
    }
    payload
        .get("boardDeviceId")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|payload_board_device_id| payload_board_device_id == board_device_id)
}

#[test]
fn p4_draft_confirmation_requires_a_home_short_press_even_without_feedback() {
    let mut press = serde_json::json!({"action":"page_enter","handledLocally":false,
        "boardDeviceId":"board","_nativeUsbScope":{"runtime":"esp-p4"}});
    let allowed = |p: &serde_json::Value| input_event_matches_device_voice_confirm("input/event", p, "board", true, false);
    assert!(!allowed(&press));
    press["context"] = "main".into();
    press["gesture"] = "short_press".into();
    assert!(allowed(&press));
    press["gesture"] = "hold_end".into();
    assert!(!allowed(&press));
    press["gesture"] = "short_press".into();
    press["context"] = "app".into();
    assert!(!allowed(&press));
}

fn confirm_pending_device_voice_draft(topic: &str, payload: &serde_json::Value) -> bool {
    let context = active_device_voice_context()
        .lock()
        .ok()
        .and_then(|active| active.clone());
    let Some(context) = context else {
        return false;
    };
    // Wireless controls enter via their authenticated route with the original
    // recording context. A serial/UI event cannot confirm a wireless recording.
    if context.wireless_route.is_some() || !input_event_matches_device_voice_confirm(
        topic, payload, &context.board_device_id, true, context.cancelled.load(Ordering::Acquire),
    ) { return false; }
    let requested = payload.get("voiceUtteranceId").and_then(serde_json::Value::as_str);
    if let Some(token) = context.feedback_token {
        if !device_voice_feedback::confirms(
            payload,
            &context.utterance_id,
            token,
            &context.board_device_id,
            &context.boot_id,
            &context.connection_id,
        ) || !context.feedback_draft_sent.as_deref().and_then(OnceLock::get)
            .is_some_and(|sent| device_voice_feedback::confirm_window_open(sent.elapsed()))
        {
            return false;
        }
        let realtime = realtime_chat::status();
        if realtime.active && realtime.board_device_id == context.board_device_id {
            return false;
        }
    } else {
        let scope=&payload["_nativeUsbScope"];
        if (!context.connection_id.is_empty() && (scope["boardDeviceId"] != context.board_device_id
            || scope["connectionId"] != context.connection_id || scope["bootId"] != context.boot_id))
            || payload.get("voiceDraftVisible").is_some() || requested.is_some_and(|id| id != context.utterance_id) {
            return false;
        }
    }
    // Older generic USB page-enter packets have no recording identity. An
    // identified press can be retained only after the recording has closed.
    let allow_early = context.final_requested.load(Ordering::Acquire)
        && (requested == Some(context.utterance_id.as_str()) || context.feedback_token.is_some());
    accept_device_voice_confirmation(context, allow_early)
}

fn accept_device_voice_confirmation(context: Arc<DeviceVoiceContext>, allow_early: bool) -> bool {
    let press = {
        let Ok(slot) = active_device_voice_context().lock() else { return false };
        if !slot.as_ref().is_some_and(|active| Arc::ptr_eq(active, &context))
            || !context.following_capture.lock().is_ok_and(|next| next.is_none())
            || context.cancelled.load(Ordering::Acquire) || !context.lifecycle.admission_open()
            || context.draft_confirmation.deadline(context.feedback_draft_sent.as_deref())
                .is_some_and(|until| Instant::now() >= until)
        {
            return false;
        }
        context.draft_confirmation.press(allow_early)
    };
    match press {
        device_voice_confirmation::Press::Rejected => false,
        device_voice_confirmation::Press::Consumed => true,
        device_voice_confirmation::Press::Submit => submit_confirmed_device_voice_draft(context),
    }
}

// A submit was already attempted. Never claim cancellation, update a new
// session's lease or replay the request when its original route disappears.
fn report_voice_submit_target_changed(context: &Arc<DeviceVoiceContext>, revision: u64, text: &str) {
    if context.cancelled.load(Ordering::Acquire) || !context.lifecycle.admission_open() { return; }
    let message = "发送期间目标已变化，请核对原对话，本次不会自动重发。";
    report_device_voice_delivery_failure(context, revision, text, message, message, "VISIBLE_COMPOSER_UNCONFIRMED");
}

fn submit_confirmed_device_voice_draft(context: Arc<DeviceVoiceContext>) -> bool {
    if context.wireless_route.as_ref().is_some_and(|route| !route.confirmation_boot_is_current())
        || !device_voice_target_is_current(&context) {
        retire_draft_after_target_change(&context, "draft_released");
        return true;
    }
    let revision = context.latest_revision.load(Ordering::SeqCst);
    let text = context
        .latest_text
        .lock()
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    if text.is_empty() {
        report_device_voice_delivery_failure(
            &context,
            revision,
            "",
            "语音草稿为空",
            "语音草稿为空，未执行确认发送",
            "VOICE_DRAFT_EMPTY",
        );
        return true;
    }
    #[cfg(target_os = "macos")]
    if context.target.agent_id == "mimocode" {
        let target = context
            .focused_text_target
            .lock()
            .ok()
            .and_then(|target| target.as_ref().cloned());
        let Some(target) = target else {
            report_device_voice_delivery_failure(
                &context,
                revision,
                &text,
                "MiMo Desktop / MiMoCode 语音草稿的光标定位已丢失",
                "MiMo Desktop / MiMoCode 当前光标未定位，未执行确认发送",
                "FOCUSED_TEXT_INPUT_UNAVAILABLE",
            );
            return true;
        };
        thread::spawn(
            move || {
                if !device_voice_target_is_current(&context) {
                    retire_draft_after_target_change(&context, "draft_released");
                    return;
                }
                emit_device_voice_transcript(&context, "submitting", revision, &text, true, Ok(()));
                match codex_composer::submit_at_focused_text_target(&target) {
                Ok(()) if device_voice_target_is_current(&context) => {
                    emit_device_voice_transcript(
                        &context,
                        "submitted",
                        revision,
                        &text,
                        true,
                        Ok(()),
                    );
                    let _ = context.emitter.emit(
                        "usb-input-action-result",
                        serde_json::json!({
                            "ok": true,
                            "pending": false,
                            "view": "voice_input",
                            "utteranceId": context.utterance_id,
                            "text": text,
                            "agentId": context.target.agent_id,
                            "sessionId": device_voice_session_id(&context),
                            "message": "已通过设备确认键发送 MiMoCode 语音草稿",
                            "composerMode": "focused-input",
                            "composerError": "",
                        }),
                    );
                    complete_device_voice_context(&context);
                }
                Ok(()) => report_voice_submit_target_changed(&context, revision, &text),
                Err(error) => report_device_voice_delivery_failure(
                    &context,
                    revision,
                    &text,
                    &error,
                    "MiMoCode 确认键发送失败，语音草稿未自动重发",
                    "FOCUSED_TEXT_SUBMIT_FAILED",
                ),
                }
            },
        );
        return true;
    }

    emit_device_voice_transcript(&context, "submitting", revision, &text, true, Ok(()));
    if !agent_uses_visible_composer(&context.target.agent_id) {
        submit_device_voice_via_agent_bus(context, text);
        return true;
    }

    let composer_submission = context.composer.lock().ok().and_then(|composer| {
        composer
            .as_ref()
            .map(|bridge| bridge.confirm(revision, &text))
    });
    let Some(submission) = composer_submission else {
        let agent_label = visible_composer_agent_label(&context.target.agent_id);
        report_device_voice_delivery_failure(
            &context,
            revision,
            &text,
            &format!("{agent_label} 语音草稿桥接已关闭"),
            &format!("{agent_label} 输入框已无法确认，本次未发送"),
            "VISIBLE_COMPOSER_UNAVAILABLE",
        );
        return true;
    };

    thread::spawn(move || {
        match classify_visible_composer_submit(submission.wait(
            VISIBLE_COMPOSER_START_TIMEOUT,
            VISIBLE_COMPOSER_SUBMIT_TIMEOUT,
        )) {
            VisibleComposerSubmitOutcome::Submitted if device_voice_target_is_current(&context) => {
                let agent_label = visible_composer_agent_label(&context.target.agent_id);
                context.composer_visible.store(true, Ordering::SeqCst);
                if let Ok(mut composer_error) = context.composer_error.lock() {
                    composer_error.clear();
                }
                emit_device_voice_transcript(
                    &context,
                    "submitted",
                    revision,
                    &text,
                    true,
                    Ok(()),
                );
                let _ = context.emitter.emit(
                    "usb-input-action-result",
                    serde_json::json!({
                        "ok": true,
                        "pending": false,
                        "view": "voice_input",
                        "utteranceId": context.utterance_id,
                        "text": text,
                        "agentId": context.target.agent_id,
                        "sessionId": device_voice_session_id(&context),
                        "message": format!("已触发 {agent_label} 输入框提交，可继续语音输入"),
                        "composerMode": "visible",
                        "composerError": "",
                    }),
                );
                complete_device_voice_context(&context);
            }
            VisibleComposerSubmitOutcome::Submitted => {
                report_voice_submit_target_changed(&context, revision, &text);
            }
            VisibleComposerSubmitOutcome::ExplicitFailure(error) => {
                let agent_label = visible_composer_agent_label(&context.target.agent_id);
                report_device_voice_delivery_failure(
                    &context,
                    revision,
                    &text,
                    &error,
                    &format!("{agent_label} 确认键发送失败，语音草稿未自动重发"),
                    "VISIBLE_COMPOSER_FAILED",
                );
            }
            VisibleComposerSubmitOutcome::Unconfirmed(error) => {
                let agent_label = visible_composer_agent_label(&context.target.agent_id);
                report_device_voice_delivery_failure(
                    &context,
                    revision,
                    &text,
                    &error,
                    &format!("{agent_label} 确认键发送结果未确认，语音草稿不会重复发送"),
                    "VISIBLE_COMPOSER_UNCONFIRMED",
                );
            }
        }
    });
    true
}

#[cfg(any(windows, target_os = "macos"))]
fn is_deepseek_draft_send_press(topic: &str, payload: &serde_json::Value) -> bool {
    topic == "input/event"
        && payload["event"] == "button.sw1.short_press"
        && payload["action"] == "page_enter"
        && payload["context"] == "main"
        && payload["handledLocally"] == false
        && payload.get("voiceUtteranceId").is_none()
        && payload.get("voiceFeedbackToken").is_none()
        && payload.get("voiceDraftVisible").is_none()
}

// Firmware numbers input events with a wrapping unsigned 32-bit counter.
// One native connection owns the foreground composer at a time.
#[cfg(any(windows, target_os = "macos", test))]
#[derive(Default)]
struct DeepSeekPressCursor {
    board: String,
    connection: String,
    boot: String,
    seq: Option<u32>,
}

#[cfg(any(windows, target_os = "macos", test))]
impl DeepSeekPressCursor {
    fn admit(&mut self, board: &str, connection: &str, boot: &str, seq: u32) -> bool {
        if self.board == board && self.connection == connection && self.boot == boot {
            if self.seq.is_some_and(|last| !matches!(seq.wrapping_sub(last), 1..=0x7fff_ffff)) {
                return false;
            }
        }
        *self = Self { board: board.into(), connection: connection.into(), boot: boot.into(), seq: Some(seq) };
        true
    }
}

#[test]
fn deepseek_press_is_once_per_scope_including_counter_rollover() {
    let mut gate = DeepSeekPressCursor::default();
    assert!(gate.admit("a", "1", "first", u32::MAX));
    assert!(!gate.admit("a", "1", "first", u32::MAX));
    assert!(gate.admit("a", "1", "first", 0));
    assert!(!gate.admit("a", "1", "first", u32::MAX));
    assert!(gate.admit("a", "1", "second", 0));
    assert!(gate.admit("a", "2", "second", 0));
    assert!(gate.admit("b", "2", "second", 0));
    assert!(gate.admit("b", "2", "second", 9));
    assert!(!gate.admit("b", "2", "second", 8));
}

#[cfg(any(windows, target_os = "macos"))]
fn confirm_current_deepseek_draft(
    emitter: &tauri::AppHandle,
    topic: &str,
    payload: &serde_json::Value,
) -> bool {
    use codex_composer::CodexComposerBridge;
    const AGENT: &str = "deepseek-harness";
    if !is_deepseek_draft_send_press(topic, payload)
        || !active_device_voice_context().lock().is_ok_and(|active| active.is_none())
    {
        return false;
    }
    let Some(board) = payload["boardDeviceId"].as_str().filter(|id| !id.is_empty()) else {
        return false;
    };
    let manager = emitter.state::<usb_serial::UsbSerialManager>();
    let expected = manager.status();
    if !expected.connected || expected.board_device_id != board || expected.connection_id.is_empty()
        || resolve_usb_inject_target(board).0 != AGENT
    {
        return false;
    }
    if let Some(scope) = payload.get("_nativeUsbScope") {
        if scope["boardDeviceId"] != board || scope["connectionId"] != expected.connection_id
            || scope["bootId"] != expected.boot_id {
            return true;
        }
    }
    // Older peers omit seq. Preserve that single-press path, but reject
    // malformed counters or replay before opening any composer adapter.
    if let Some(raw) = payload.get("seq") {
        static LAST: OnceLock<Mutex<DeepSeekPressCursor>> = OnceLock::new();
        let Some(seq) = raw.as_u64().and_then(|n| u32::try_from(n).ok()) else { return true; };
        if !LAST.get_or_init(Default::default).lock().is_ok_and(|mut cursor|
            cursor.admit(board, &expected.connection_id, &expected.boot_id, seq)) {
            return true;
        }
    }
    // A manual SW1 confirmation has no utterance. Announce its identity
    // before the worker starts so an older completion cannot win a race.
    static NEXT_CONFIRM: AtomicU64 = AtomicU64::new(1);
    let order = NEXT_CONFIRM.fetch_add(1, Ordering::Relaxed);
    let confirmation = serde_json::json!({
        "boardDeviceId": board, "connectionId": expected.connection_id,
        "bootId": expected.boot_id, "seq": payload["seq"].as_u64().unwrap_or(order),
        "order": order,
    });
    let _ = emitter.emit("usb-input-action-result", serde_json::json!({
        "pending": true, "view": "voice_input", "agentId": AGENT,
        "manualConfirmation": confirmation,
    }));
    let emitter = emitter.clone();
    thread::spawn(move || {
        let manager = emitter.state::<usb_serial::UsbSerialManager>();
        let target_current = || {
            let status = manager.status();
            status.connected && status.board_device_id == expected.board_device_id
                && status.connection_id == expected.connection_id && status.boot_id == expected.boot_id
                && resolve_usb_inject_target(&expected.board_device_id).0 == AGENT
                && manager.session_follow_target_is_current(&expected.board_device_id, &expected.connection_id, AGENT)
                && CodexComposerBridge::is_agent_frontmost(AGENT)
        };
        let result = (|| -> Result<(), String> {
            let _gate = desktop_agent::try_composer_gate().map_err(|_| "桌面输入通道忙，本次未发送")?;
            if !target_current() || !active_device_voice_context().lock().is_ok_and(|active| active.is_none()) {
                return Err("请保持 DeepSeek 目标对话在前台，当前输入框未确认".into());
            }
            ensure_pending_voice_writer_released()?;
            if !target_current() {
                return Err("DeepSeek 目标已变化，本次未发送".into());
            }
            // Open the existing visible-composer adapter without recording or
            // replacing text. The explicit Confirm reads the live editor.
            desktop_agent::with_current_deepseek_writer(|bridge| {
                if !target_current() {
                    return Err("DeepSeek 目标已变化，本次未发送".into());
                }
                match classify_visible_composer_submit(bridge.confirm(0, "").wait(
                    VISIBLE_COMPOSER_START_TIMEOUT, VISIBLE_COMPOSER_SUBMIT_TIMEOUT,
                )) {
                    VisibleComposerSubmitOutcome::Submitted => Ok(()),
                    VisibleComposerSubmitOutcome::ExplicitFailure(error) => Err(error),
                    VisibleComposerSubmitOutcome::Unconfirmed(_) =>
                        Err("DeepSeek 提交结果未确认，请查看当前对话".into()),
                }
            })
        })();
        let _ = emitter.emit("usb-input-action-result", serde_json::json!({
            "ok": result.is_ok(),
            "pending": false,
            "view": "voice_input",
            "agentId": AGENT,
            "manualConfirmation": confirmation,
            "message": result.err().unwrap_or_else(|| "已触发 DeepSeek 输入框提交".into()),
        }));
    });
    true
}

fn schedule_device_voice_cleanup(context: &Arc<DeviceVoiceContext>, _error: &str) {
    if context.cleanup_started.swap(true, Ordering::SeqCst) { return; }
    let cleanup_context = context.clone();
    if thread::Builder::new().name("pet-device-voice-cleanup".into()).spawn(move || {
        let cause = cleanup_context.lifecycle.stop_reason().ok().flatten();
        if let Some(cause) = cause {
            let (error, delivery_failure) = match cause {
                device_voice_lifecycle::StopReason::DeliveryError(error) => (error, true),
                device_voice_lifecycle::StopReason::Error(error)
                | device_voice_lifecycle::StopReason::Cancelled(error) => (error, false),
            };
            let terminal = usb_audio_relay().lock().ok().and_then(|mut relay|
                relay.terminate_capture(&cleanup_context.capture_id, &error));
            if let Some(mut terminal) = terminal {
                // Keep the actual first cause and cleanup; only its presentation
                // domain differs. A delivery error is not a failed microphone.
                if delivery_failure { terminal["failureDomain"] = serde_json::json!("delivery"); }
                let _ = cleanup_context.emitter.emit("usb-audio-stream", terminal.clone());
                let _ = cleanup_context.emitter.emit("usb-audio-result", terminal);
            }
        }
        // Queued cancel/closed flags never count as release evidence.
        match ensure_device_voice_writer_released(&cleanup_context) {
            Ok(()) => clear_active_device_voice_context(&cleanup_context),
            Err(_) => record_device_voice_timing(&cleanup_context, "writer_release_unconfirmed", false),
        }
    }).is_err() {
        // Do not clear active or pending on spawn failure. A later startup
        // can claim the still-unclaimed release; no synchronous UI fallback.
        record_device_voice_timing(context, "cleanup_spawn_failed", false);
    }
}

// Startup lookup failure is not a scope-change receipt. Publish its first
// lifecycle cause before closing admission/waking Final, even if Final already
// claimed final_handled. Cleanup still needs the real retained writer release.
fn visible_composer_startup_is_target_changed(error: &str) -> bool {
    let error = error.trim();
    error == "DESKTOP_TASK_TARGET_CHANGED" || error.starts_with("DESKTOP_TASK_TARGET_CHANGED:")
}

fn composer_startup_failure_metadata(agent: &str, error: &str, elapsed_ms: u64) -> serde_json::Value {
    serde_json::json!({
        "stage": "composer_failed",
        "ok": false,
        "elapsedMs": elapsed_ms,
        "errorKind": device_voice_composer_error_kind(agent, error),
    })
}

fn fail_visible_composer_startup(context: &Arc<DeviceVoiceContext>, error: &str) {
    if visible_composer_startup_is_target_changed(error) {
        cancel_device_voice_context(context, error);
        return;
    }
    let won = context.lifecycle.stop_once(device_voice_lifecycle::StopReason::DeliveryError(error.into()));
    retire_device_voice_input(context);
    if matches!(won, Ok(true)) {
        context.final_handled.store(true, Ordering::SeqCst);
        // Correlate with the other timing samples for this recording. Never
        // include exception text, account names, paths or transcripts in the metadata.
        realtime_chat_log::record(
            &context.utterance_id,
            "device_voice_timing",
            composer_startup_failure_metadata(
                &context.target.agent_id, error, context.started_at.elapsed().as_millis() as u64,
            ),
        );
        if let Ok(mut composer_error) = context.composer_error.lock() { *composer_error = error.into(); }
        let revision = context.latest_revision.fetch_add(1, Ordering::SeqCst) + 1;
        let text = context.latest_text.lock().map(|value| value.clone()).unwrap_or_default();
        emit_device_voice_transcript(context, "error", revision, &text, false,
            Err(("VISIBLE_COMPOSER_UNAVAILABLE", error)));
    }
    schedule_device_voice_cleanup(context, error);
}

fn fail_device_voice_context(context: &Arc<DeviceVoiceContext>, error: &str) {
    fail_device_voice_stage(context, "VOICE_SETUP_FAILED", error);
}

fn fail_device_voice_stage(context: &Arc<DeviceVoiceContext>, code: &str, error: &str) {
    if !claim_device_voice_final(&context.final_handled) { return; }
    let won = context.lifecycle.stop_once(device_voice_lifecycle::StopReason::Error(error.into()));
    retire_device_voice_input(context);
    if matches!(won, Ok(true)) {
        let revision = context.latest_revision.fetch_add(1, Ordering::SeqCst) + 1;
        let text = context.latest_text.lock().map(|value| value.clone()).unwrap_or_default();
        emit_device_voice_transcript(context, "error", revision, &text, false, Err((code, error)));
    }
    schedule_device_voice_cleanup(context, error);
}

fn start_device_voice_context(
    emitter: &tauri::AppHandle,
    capture_order: u64,
    board_device_id: &str,
    utterance_id: &str,
    capture_id: &str,
    connection_id: &str,
    boot_id: &str,
    session_queue_empty_at_start: bool,
    wireless_route: Option<lan_agent::voice::Route>,
    feedback_token: Option<u32>,
    captured_target: Option<P4SessionBinding>,
) {
    let target = captured_target.unwrap_or_else(|| if wireless_route.is_some() {
        P4SessionBinding {
            board_device_id: board_device_id.to_string(),
            agent_id: resolve_usb_inject_agent_id(),
            ..P4SessionBinding::default()
        }
    } else {
        device_voice_target_snapshot(board_device_id)
    });
    if !voice_engine::authorized(board_device_id, boot_id, connection_id, &target.agent_id) {
        let _ = emitter.emit("voice-transcript", serde_json::json!({
            "phase":"error","ok":false,"boardDeviceId":board_device_id,"captureId":capture_id,
            "code":"VOICE_SETUP_FAILED","connectionId":connection_id,"bootId":boot_id,"captureOrder":capture_order,
            "utteranceId":utterance_id,"error":"语音按键尚未就绪，请核对设备与 Agent 后重新按住说话。"
        }));
        return;
    }
    // Publish the capture before doing any desktop work. The USB reader can
    // then drain incoming PCM into the existing bounded pending queue.
    let use_current_visible_session = voice_needs_current_composer(
        &target, false, session_queue_empty_at_start, wireless_route.is_some(),
    );
    let context = Arc::new(DeviceVoiceContext {
        capture_order,
        emitter: emitter.clone(),
        utterance_id: utterance_id.to_string(),
        board_device_id: board_device_id.to_string(),
        capture_id: capture_id.to_string(),
        connection_id: connection_id.to_string(),
        boot_id: boot_id.to_string(),
        wireless_route,
        target,
        session_queue_empty_at_start,
        use_current_visible_session: AtomicBool::new(use_current_visible_session),
        final_requested: AtomicBool::new(false),
        pending_final: Mutex::new(None),
        final_handled: AtomicBool::new(false),
        draft_confirmation: Default::default(),
        following_capture: Mutex::new(None),
        cancelled: AtomicBool::new(false),
        cleanup_started: AtomicBool::new(false),
        lifecycle: Arc::new(device_voice_lifecycle::DeviceVoiceLifecycle::new()),
        latest_revision: AtomicU64::new(0),
        latest_text: Mutex::new(String::new()),
        latest_confidence: Mutex::new(None),
        streaming_error: Mutex::new(String::new()),
        composer_error: Mutex::new(String::new()),
        composer_visible: AtomicBool::new(false),
        feedback_token,
        feedback_epoch: feedback_token.filter(|token| *token != 0)
            .and_then(|_| device_voice_feedback_mailbox())
            .map_or(0, |mailbox| mailbox.begin()),
        feedback_inserted: AtomicBool::new(false),
        feedback_draft_sent: feedback_token.filter(|token| *token != 0)
            .map(|_| Arc::new(OnceLock::new())),
        recognizer: Mutex::new(DeviceVoiceInput::default()),
        composer: Mutex::new(None),
        composer_startup_complete: Mutex::new(false),
        composer_startup_ready: Condvar::new(),
        started_at: Instant::now(),
        #[cfg(target_os = "macos")]
        focused_text_target: Mutex::new(None),
    });
    if context.target.agent_id.is_empty() {
        fail_device_voice_context(&context, "暂无可跟随的 Agent，请在客户端检测并选择 Agent 后再试。");
        return;
    }
    let _update_permit = match desktop_update::begin_work() {
        Ok(permit) => permit,
        Err(error) => { fail_device_voice_context(&context, &error); return; }
    };
    // The desktop task gate can include a slow release acknowledgement.
    // A USB receive callback must reject this new capture rather than wait.
    let composer_gate = match desktop_agent::try_composer_gate() {
        Ok(gate) => gate,
        Err(error) => { fail_device_voice_context(&context, &error); return; }
    };
    if desktop_agent::composer_busy() {
        drop(composer_gate);
        fail_device_voice_context(&context,"Codex 桌面任务正在发送，请稍后再使用按键语音输入");
        return;
    }
    let previous = {
        let Ok(mut active) = active_device_voice_context().lock() else {
            drop(composer_gate);
            fail_device_voice_context(&context, "语音状态不可用，请稍后重试");
            return;
        };
        if let Some(old) = active.as_ref().filter(|old| !old.cancelled.load(Ordering::Acquire)) {
            if !old.draft_confirmation.retire_for_new_capture() {
                let queued = may_follow_voice_writer(old, &context)
                    && old.following_capture.lock().is_ok_and(|mut next| {
                        if next.is_some() || old.cancelled.load(Ordering::Acquire) { return false; }
                        *next = Some(context.clone());
                        true
                    });
                drop(active);
                drop(composer_gate);
                if queued {
                    record_device_voice_timing(&context, "capture_buffered", true);
                } else {
                    fail_device_voice_stage(&context, "VOICE_INPUT_BUSY",
                        "上一段语音仍在处理，本次未录入，请等待草稿出现后再录音。");
                }
                return;
            }
        }
        active.replace(context.clone())
    };
    drop(composer_gate);
    start_admitted_voice_writer(context, previous);
}

fn start_admitted_voice_writer(context: Arc<DeviceVoiceContext>, previous: Option<Arc<DeviceVoiceContext>>) {
    record_device_voice_timing(&context, "context_started", true);
    // Stop old cloud input immediately, but never wait for a desktop release
    // acknowledgement on the USB reader (Windows may take up to 8 seconds).
    let previous = previous.map(|previous| {
        // Even an already cancelled context can still own an unresolved UI
        // write. Keep its release barrier until the new startup verifies it.
        retire_device_voice_input(&previous);
        previous
    });

    if let Some(reason) = device_voice_platform_block_reason(&context.target.agent_id, std::env::consts::OS) {
        fail_device_voice_context(&context, reason);
        return;
    }
    // Credential access and desktop preparation may be slow on Windows. The
    // serial reader must keep draining verified PCM while they run; this
    // capture's bounded pending prefix is drained once by ASR installation.
    let startup_context = context.clone();
    if thread::Builder::new().name("pet-device-voice-startup".into())
        .spawn(move || {
            let pending = (|| -> Result<Option<Arc<DeviceVoiceContext>>, String> {
                let _gate = desktop_agent::composer_gate()?;
                if !device_voice_round_is_current(&startup_context) { return Err("当前语音owner已变化".into()); }
                Ok(pending_voice_writer().lock().map_err(|_| "旧语音屏障不可用")?.clone())
            })();
            let released = pending.and_then(|pending| {
                if let Some(old) = pending { ensure_device_voice_writer_released(&old)?; }
                Ok(())
            });
            if released.is_err() {
                fail_device_voice_context(&startup_context, "上一段语音写入释放未确认，未启动新writer");
                return;
            }
            if let Some(previous) = previous {
                if let Err(error) = finish_stopping_device_voice_context(
                    &previous, "superseded by a new device recording", false)
                {
                    fail_device_voice_context(&startup_context,
                        &format!("上一段语音仍在写入，原草稿已保留，请稍后重试：{error}"));
                    return;
                }
            }
            if !voice_engine::bound(&startup_context.board_device_id, &startup_context.target.agent_id,
                startup_context.wireless_route.is_some()) {
                cancel_device_voice_context(&startup_context, "设备绑定或 Agent 已变化，请重新按住说话");
                return;
            }
            let agent_is_frontmost = prepare_device_voice_agent(&startup_context);
            if !device_voice_round_is_current(&startup_context) {
                if !startup_context.cancelled.load(Ordering::SeqCst)
                    && !startup_context.final_handled.load(Ordering::SeqCst) {
                    cancel_device_voice_context(&startup_context, "语音目标已变化，请重新长按录音");
                }
                return;
            }
            startup_context.use_current_visible_session.store(
                voice_needs_current_composer(&startup_context.target, agent_is_frontmost,
                    startup_context.session_queue_empty_at_start, startup_context.wireless_route.is_some()),
                Ordering::SeqCst,
            );
            continue_device_voice_context_start(startup_context, agent_is_frontmost);
        })
        .is_err()
    {
        fail_device_voice_context(&context, "无法启动本次录音处理；未重试或发送音频");
    }
}

#[cfg(any(target_os = "macos", test))]
#[path = "mimo_voice_diagnostics.rs"]
mod mimo_voice_diagnostics;

fn prepare_device_voice_agent(context: &DeviceVoiceContext) -> bool {
    if !device_voice_target_is_current(context) {
        return false;
    }
    let agent_id = &context.target.agent_id;
    #[cfg(target_os = "macos")]
    if agent_id == "mimocode" {
        // MiMo has dedicated Desktop activation/unique-editor preparation below;
        // the generic agent lookup does not support MiMo and must not run.
        crate::realtime_chat_log::record("", "mimo_voice_target",
            serde_json::json!({"stage":"prepare", "reason":"desktop_or_verified_cli"}));
        return false; // No generic foreground assertion; capture validates the target.
    }
    let frontmost = codex_composer::CodexComposerBridge::is_agent_frontmost(agent_id);
    #[cfg(target_os = "macos")]
    {
        // WorkBuddy always uses the current editor. Its Begin worker owns
        // activation and window restoration in parallel with ASR. A generic
        // wake here used to wait 2.5s before Begin repeated the same wait.
        if agent_id == "workbuddy" {
            return frontmost;
        }
        let active = frontmost || codex_composer::CodexComposerBridge::wake_for_device_voice(
            agent_id, || device_voice_target_is_current(context),
        );
        crate::realtime_chat_log::record("", "voice_focus",
            serde_json::json!({"stage":"start","reason":if active {"ok"} else {"not_frontmost"},
                "ok":active,"agent":agent_id}));
        active
    }
    #[cfg(not(target_os = "macos"))]
    frontmost
}

fn device_voice_round_is_current(context: &Arc<DeviceVoiceContext>) -> bool {
    !context.cancelled.load(Ordering::SeqCst)
        && !context.final_handled.load(Ordering::SeqCst)
        && active_device_voice_context().lock().is_ok_and(|active|
            active.as_ref().is_some_and(|current| Arc::ptr_eq(current, context)
                || current.following_capture.lock().is_ok_and(|next|
                    next.as_ref().is_some_and(|n| Arc::ptr_eq(n, context)))))
        && device_voice_target_is_current(context)
}

fn arm_device_voice_finish_timeout(context: &Arc<DeviceVoiceContext>) {
    let Some(budget) = context.recognizer.lock().ok().and_then(|input|
        input.recognizer.as_ref().map(|rec| rec.final_wait_budget())) else { return; };
    let owner = Arc::downgrade(context);
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(budget).await;
        let Some(timeout_context) = owner.upgrade() else { return; };
        if !timeout_context.final_handled.load(Ordering::SeqCst)
            && !timeout_context.cancelled.load(Ordering::SeqCst)
        {
            fail_device_voice_stage(&timeout_context, device_voice_feedback::RECOGNITION_FAILED,
                "[ASR] 等待识别最终文本超时，请重新说一次");
        }
    });
}

fn continue_device_voice_context_start(context: Arc<DeviceVoiceContext>, agent_is_frontmost: bool) {
    if context.cancelled.load(Ordering::SeqCst) || context.final_handled.load(Ordering::SeqCst) { return; }
    if !device_voice_round_is_current(&context) {
        cancel_device_voice_context(&context, "voice target changed before ASR");
        return;
    }
    let session_queue_empty_at_start = context.session_queue_empty_at_start;
    let use_selected_wireless_session = context.wireless_route.is_some()
        && !session_queue_empty_at_start
        && !agent_uses_current_composer_only(&context.target.agent_id);
    let bound_target_is_addressable =
        device_voice_bound_target_is_addressable(session_queue_empty_at_start, &context.target);
    if use_selected_wireless_session
        && agent_uses_visible_composer(&context.target.agent_id)
        && !bound_target_is_addressable
    {
        record_device_voice_timing(&context, "selected_session_unaddressable", false);
        fail_device_voice_context(&context, "无法定位设备选中的会话，语音草稿未写入。");
        return;
    }
    emit_device_voice_transcript(&context, "listening", 0, "", false, Ok(()));

    #[cfg(target_os = "macos")]
    if context.target.agent_id == "mimocode" {
        let permit = match register_device_voice_writer_startup(&context) {
            Ok(permit) => permit,
            Err(error) => { fail_device_voice_context(&context, &error); return; }
        };
        let permit = Arc::new(Mutex::new(Some(permit)));
        let worker_permit = permit.clone();
        let startup = context.clone();
        if thread::Builder::new().name("pet-mimo-composer-startup".into()).spawn(move || {
            let permit = match worker_permit.lock() {
                Ok(mut slot) => match slot.take() { Some(permit) => permit, None => return },
                Err(_) => return,
            };
            let capture = codex_composer::prepare_mimo_text_target(|| device_voice_target_is_current(&startup));
            crate::realtime_chat_log::record("", "mimo_voice_target",
                serde_json::json!({"stage":"capture", "ok":capture.is_ok(),
                    "reason":capture.as_ref().err().map(|error| mimo_voice_diagnostics::failure_reason(error)).unwrap_or("ready")}));
            if device_voice_target_is_current(&startup) {
                match capture {
                    Ok(target) => {
                        if let Ok(mut slot) = startup.focused_text_target.lock() { *slot = Some(target); }
                        if let Ok(mut error) = startup.composer_error.lock() { error.clear(); }
                    }
                    Err(error) => {
                        if let Ok(mut slot) = startup.composer_error.lock() { *slot = error; }
                    }
                }
            }
            // Preparation only focuses; no persistent writer/Bridge exists.
            // Keep startup registered until this thread's last UI operation ends.
            let _ = permit.finish_startup(device_voice_lifecycle::WriterState::NoWriter);
            mark_visible_composer_startup_complete(&startup);
            if device_voice_target_is_current(&startup) && !startup.final_handled.load(Ordering::SeqCst) {
                emit_device_voice_transcript(&startup, "listening", 0, "", false, Ok(()));
            }
        }).is_err() {
            if let Ok(mut slot) = permit.lock() {
                if let Some(permit) = slot.take() { let _ = permit.finish_startup(device_voice_lifecycle::WriterState::NoWriter); }
            }
            mark_visible_composer_startup_complete(&context);
            fail_device_voice_context(&context, "无法启动 MiMo 输入框准备线程，未写入或发送");
            return;
        }
    }

    if device_voice_uses_current_visible_session(&context) {
        eprintln!(
            "[device-voice] current visible {} session selected (frontmost={}, empty_queue={})",
            context.target.agent_id, agent_is_frontmost, session_queue_empty_at_start,
        );
    }

    let visible_target_is_addressable =
        device_voice_uses_current_visible_session(&context) || bound_target_is_addressable;
    if agent_uses_visible_composer(&context.target.agent_id) && visible_target_is_addressable {
        let startup_permit = match register_device_voice_writer_startup(&context) {
            Ok(permit) => permit,
            Err(error) => { fail_device_voice_context(&context, &error); return; }
        };
        let startup_context = context.clone();
        // Keep the permit in the parent until the thread actually enters. If
        // spawning fails, dropping its closure must not turn no factory into Unknown.
        let startup_permit = Arc::new(Mutex::new(Some(startup_permit)));
        let worker_startup_permit = startup_permit.clone();
        if let Err(error) = thread::Builder::new()
            .name("pet-visible-composer-startup".to_string())
            .spawn(move || {
                let startup_permit = match worker_startup_permit.lock() {
                    Ok(mut slot) => match slot.take() { Some(permit) => permit, None => return },
                    Err(_) => return,
                };
                if !startup_context.lifecycle.admission_open() {
                    let _ = startup_permit.finish_startup(device_voice_lifecycle::WriterState::NoWriter);
                    mark_visible_composer_startup_complete(&startup_context);
                    return;
                }
                let composer_context = Arc::downgrade(&startup_context);
                let callback_agent_id = startup_context.target.agent_id.clone();
                let callback = Arc::new(move |event: codex_composer::CodexComposerEvent| {
                    let Some(context) = composer_context.upgrade() else {
                        return;
                    };
                    // Late readiness/error events cannot reopen a retired round
                    // or replace its first cause while real release drains.
                    if !context.lifecycle.admission_open() { return; }
                    if !event.ok && event.phase == "begin" {
                        fail_visible_composer_startup(&context, &event.error);
                        return;
                    }
                    if event.ok && matches!(event.phase.as_str(), "ready" | "updated" | "submitted")
                    {
                        context.composer_visible.store(true, Ordering::SeqCst);
                        if let Ok(mut composer_error) = context.composer_error.lock() {
                            composer_error.clear();
                        }
                    } else if !event.ok {
                        eprintln!(
                            "[device-voice] {} visible composer {} failed: {}",
                            callback_agent_id, event.phase,
                            device_voice_composer_error_kind(&callback_agent_id, &event.error)
                        );
                        context.composer_visible.store(false, Ordering::SeqCst);
                        if let Ok(mut composer_error) = context.composer_error.lock() {
                            *composer_error = event.error.clone();
                        }
                    }
                    // Finalization owns its status until readback completes;
                    // an asynchronous worker callback must not turn it back into
                    // "listening" or hide a final delivery failure.
                    if context.final_handled.load(Ordering::SeqCst)
                        || context.cancelled.load(Ordering::SeqCst)
                    {
                        return;
                    }
                    let revision = context.latest_revision.load(Ordering::SeqCst);
                    let text = context
                        .latest_text
                        .lock()
                        .map(|value| value.clone())
                        .unwrap_or_default();
                    emit_device_voice_transcript(
                        &context,
                        if event.ok { "listening" } else { "partial" },
                        revision,
                        &text,
                        false,
                        Ok(()),
                    );
                });
                let start_bound = |callback: Arc<
                    dyn Fn(codex_composer::CodexComposerEvent) + Send + Sync,
                >| {
                    if agent_uses_current_composer_only(&startup_context.target.agent_id) {
                        Err(format!("请打开 {} 的目标对话后再开始语音输入", visible_composer_agent_label(&startup_context.target.agent_id)))
                    } else if startup_context.target.agent_id == "claude-code" {
                        codex_composer::CodexComposerBridge::start_claude(
                            &startup_context.target.session_id,
                            &startup_context.target.session_title,
                            &startup_context.target.session_cwd,
                            move |event| callback(event),
                        )
                    } else {
                        codex_composer::CodexComposerBridge::start(
                            &startup_context.target.session_id,
                            &startup_context.target.session_title,
                            &startup_context.target.session_cwd,
                            move |event| callback(event),
                        )
                    }
                };
                #[cfg(any(windows, target_os = "macos"))]
                let mut current_startup_error: Option<String> = None;
                #[cfg(not(any(windows, target_os = "macos")))]
                let current_startup_error: Option<String> = None;
                #[cfg(any(windows, target_os = "macos"))] let mut current_no_writer_proven = false;
                #[cfg(not(any(windows, target_os = "macos")))] let current_no_writer_proven = false;
                let composer_result = if device_voice_uses_current_visible_session(&startup_context)
                {
                    let current_callback = callback.clone();
                    #[cfg(target_os = "macos")]
                    let voice_owner = Arc::downgrade(&startup_context);
                    #[cfg(target_os = "macos")]
                    let current_result = codex_composer::CodexComposerBridge::start_current_retained(
                        &startup_context.target.agent_id, move |event| current_callback(event),
                        // update_confirmed can hold the composer lock. Check only in-memory
                        // recording authority here. ASR finalization is not cancellation.
                        move || voice_owner.upgrade().is_some_and(|owner| {
                            !owner.cancelled.load(Ordering::Acquire) && owner.lifecycle.admission_open()
                                && voice_engine::authorized(&owner.board_device_id, &owner.boot_id,
                                    &owner.connection_id, &owner.target.agent_id)
                        }),
                    ).map(|startup| {
                        current_startup_error = startup.readiness.err();
                        startup.bridge
                    }).map_err(|error| { current_no_writer_proven=true; error.into_message() });
                    #[cfg(windows)]
                    let current_result = codex_composer::CodexComposerBridge::start_current_retained(
                        &startup_context.target.agent_id, move |event| current_callback(event),
                    ).map(|startup| { current_startup_error=startup.readiness.err(); startup.bridge })
                    .map_err(|error| { current_no_writer_proven=true; error.into_message() });
                    #[cfg(not(any(windows, target_os = "macos")))]
                    let current_result = codex_composer::CodexComposerBridge::start_current(
                        &startup_context.target.agent_id, move |event| current_callback(event),
                    );
                    match current_result {
                        Ok(composer) => Ok(composer),
                        Err(current_error) if bound_target_is_addressable && startup_context.target.agent_id != "codex" => {
                            eprintln!(
                                "[device-voice] current visible composer unavailable, falling back to device session: {}",
                                device_voice_composer_error_kind(&startup_context.target.agent_id, &current_error)
                            );
                            startup_context
                                .use_current_visible_session
                                .store(false, Ordering::SeqCst);
                            #[cfg(any(windows, target_os = "macos"))] { current_no_writer_proven=false; }
                            start_bound(callback.clone()).map_err(|bound_error| {
                                format!(
                                    "当前会话输入框不可用: {current_error}; 设备气泡会话定位也失败: {bound_error}"
                                )
                            })
                        }
                        Err(error) => Err(error),
                    }
                } else if use_selected_wireless_session {
                    #[cfg(any(windows, target_os = "macos"))]
                    {
                        codex_composer::CodexComposerBridge::start_selected_retained(
                            &startup_context.target.agent_id,
                            &startup_context.target.session_id,
                            &startup_context.target.session_title,
                            &startup_context.target.session_cwd,
                            move |event| callback(event),
                        ).map(|startup| {
                            current_startup_error = startup.readiness.err();
                            startup.bridge
                        }).map_err(|error| {
                            current_no_writer_proven = true;
                            error.into_message()
                        })
                    }
                    #[cfg(not(any(windows, target_os = "macos")))]
                    start_bound(callback.clone())
                } else {
                    start_bound(callback.clone())
                };
                record_device_voice_timing(&startup_context, "composer_ready", composer_result.is_ok() && current_startup_error.is_none());
                match composer_result {
                    Ok(composer) => {
                        // Even a terminal/late Bridge belongs to this pending
                        // context. Publish the slot BEFORE Ready, never cancel/drop it.
                        let stored = if let Ok(mut slot) = startup_context.composer.lock() {
                            *slot = Some(composer);
                            true
                        } else { false };
                        // Claim the real startup cause before Ready publication.
                        // This atomically closes ordinary admission without letting
                        // an early Final relabel lookup failure as target change.
                        if let Some(error) = current_startup_error.as_deref() {
                            fail_visible_composer_startup(&startup_context, error);
                        }
                        if stored {
                            let admitted = startup_permit.finish_startup(device_voice_lifecycle::WriterState::Ready);
                            if matches!(admitted, Ok(true)) && !startup_context.final_handled.load(Ordering::SeqCst) {
                                let latest = startup_context.latest_text.lock().map(|text| text.clone()).unwrap_or_default();
                                if voice_streams_editor_updates(&startup_context.target.agent_id,
                                    startup_context.feedback_token, startup_context.wireless_route.is_some())
                                    && !latest.trim().is_empty() {
                                    if let Ok(slot) = startup_context.composer.try_lock() {
                                        if startup_context.lifecycle.admission_open() {
                                            if let Some(bridge) = slot.as_ref() { let _ = bridge.update(startup_context.latest_revision.load(Ordering::SeqCst), &latest); }
                                        }
                                    }
                                }
                            } else if !startup_context.lifecycle.admission_open()
                                && current_startup_error.is_none() {
                                schedule_device_voice_cleanup(&startup_context, "");
                            }
                        }
                        // A poisoned slot leaves the permit Unknown and the
                        // global barrier retained; it is never NoWriter.
                    }
                    Err(error) => {
                        // Factory failure can follow a spawned native worker.
                        // Without an actual join/release ACK, absence of a
                        // returned Bridge is Unknown, never NoWriter success.
                        if current_no_writer_proven {
                            let _=startup_permit.finish_startup(device_voice_lifecycle::WriterState::NoWriter);
                        } else { drop(startup_permit); }
                        fail_visible_composer_startup(&startup_context, &error);
                    }
                }
                mark_visible_composer_startup_complete(&startup_context);
            })
        {
            if let Ok(mut slot) = startup_permit.lock() {
                if let Some(permit) = slot.take() {
                    let _ = permit.finish_startup(device_voice_lifecycle::WriterState::NoWriter);
                }
            }
            fail_visible_composer_startup(&context, &format!("无法启动前台输入准备线程: {error}"));
            mark_visible_composer_startup_complete(&context);
        }
    } else if agent_uses_visible_composer(&context.target.agent_id) {
        if let Ok(mut composer_error) = context.composer_error.lock() {
            let agent_label = visible_composer_agent_label(&context.target.agent_id);
            *composer_error = if context.target.session_id.is_empty() {
                format!("当前 {agent_label} 会话没有可定位的 session ID")
            } else if context.target.session_title.is_empty() {
                format!("当前 {agent_label} 会话没有可校验的标题")
            } else {
                format!("当前 {agent_label} 会话标题不唯一，无法安全定位可见输入框")
            };
        }
        mark_visible_composer_startup_complete(&context);
    } else if !(cfg!(target_os = "macos") && context.target.agent_id == "mimocode") {
        mark_visible_composer_startup_complete(&context);
    }

    let recognizer_context = Arc::downgrade(&context);
    match pc_audio::StreamingSpeechRecognizer::start(move |event| {
        let Some(context) = recognizer_context.upgrade() else {
            return;
        };
        if !device_voice_target_is_current(&context) {
            cancel_device_voice_context(&context, "voice target changed during recording");
            return;
        }
        match event {
            pc_audio::StreamingSpeechEvent::Ready => {
                record_device_voice_timing(&context, "asr_ready", true);
                emit_device_voice_transcript(&context, "listening", 0, "", false, Ok(()))
            }
            pc_audio::StreamingSpeechEvent::Partial {
                revision,
                text,
                confidence,
            } => {
                if context.final_handled.load(Ordering::SeqCst) {
                    return;
                }
                context.latest_revision.store(revision, Ordering::SeqCst);
                if let Ok(mut latest_text) = context.latest_text.lock() {
                    *latest_text = text.clone();
                }
                if let Ok(mut latest_confidence) = context.latest_confidence.lock() {
                    *latest_confidence = confidence;
                }
                if voice_streams_editor_updates(&context.target.agent_id, context.feedback_token,
                    context.wireless_route.is_some()) {
                    if let Ok(composer) = context.composer.try_lock() {
                        if let Some(composer) = composer.as_ref().filter(|_| context.lifecycle.admission_open()) {
                            if let Err(error) = composer.update(revision, &text) {
                                context.composer_visible.store(false, Ordering::SeqCst);
                                if let Ok(mut composer_error) = context.composer_error.lock() {
                                    *composer_error = error;
                                }
                            }
                        }
                    }
                }
                emit_device_voice_transcript(&context, "partial", revision, &text, false, Ok(()));
            }
            pc_audio::StreamingSpeechEvent::Final {
                revision,
                text,
                confidence,
            } => {
                record_device_voice_timing(&context, "asr_final", !text.trim().is_empty());
                if text.trim().is_empty() {
                    fail_device_voice_stage(&context, device_voice_feedback::RECOGNITION_FAILED,
                        "[ASR] 未检测到有效语音，请重新说一次");
                } else {
                    stage_device_voice_final(context, revision, text, confidence);
                }
            }
            pc_audio::StreamingSpeechEvent::Error(error) => {
                let error = model_issue::local(model_issue::ASR,error);
                if let Ok(mut streaming_error) = context.streaming_error.lock() {
                    *streaming_error = error.clone();
                }
                fail_device_voice_stage(&context, device_voice_feedback::RECOGNITION_FAILED, &error);
            }
        }
    }) {
        Ok(recognizer) => {
            if context.target.agent_id == "deepseek-harness" && !device_voice_round_is_current(&context) {
                recognizer.cancel();
                if !context.final_handled.load(Ordering::SeqCst) && !context.cancelled.load(Ordering::SeqCst) {
                    cancel_device_voice_context(&context, "DeepSeek voice target changed during ASR setup");
                }
                return;
            }
            let installed = (|| -> Result<bool, String> {
                let mut input = context.recognizer.lock().map_err(|_| "语音输入队列不可用".to_string())?;
                if input.closed || context.cancelled.load(Ordering::SeqCst)
                    || context.final_handled.load(Ordering::SeqCst) {
                    recognizer.cancel();
                    return Ok(false);
                }
                input.recognizer = Some(recognizer);
                // Publishing and draining use the same mutex as live pushes
                // and Finish. No live chunk can pass the pending prefix.
                let pending = std::mem::take(&mut input.pending_pcm);
                input.pending_bytes = 0;
                for pcm in pending {
                    if context.cancelled.load(Ordering::SeqCst) { input.discard(); return Ok(false); }
                    input.recognizer.as_ref().unwrap().push_pcm(&pcm)?;
                }
                if context.final_requested.load(Ordering::SeqCst) && !input.finish_sent {
                    input.recognizer.as_ref().unwrap().finish()?;
                    input.finish_sent = true;
                    return Ok(true);
                }
                Ok(false)
            })();
            match installed {
                Ok(true) => arm_device_voice_finish_timeout(&context),
                Ok(false) => {}
                Err(error) => fail_device_voice_stage(&context, device_voice_feedback::RECOGNITION_FAILED, &error),
            }
        }
        Err(error) => {
            if let Ok(mut streaming_error) = context.streaming_error.lock() {
                *streaming_error = error.clone();
            }
            fail_device_voice_stage(&context, device_voice_feedback::RECOGNITION_FAILED, &error);
        }
    }
}

fn push_device_voice_chunk(chunk: usb_audio::ValidatedUsbAudioChunk) {
    let context = incoming_voice_capture();
    let Some(context) = context else {
        return;
    };
    if context.utterance_id != chunk.session_id
        || context.board_device_id != chunk.board_device_id
        || context.capture_id != chunk.capture_id
        || context.connection_id != chunk.connection_id
        || context.boot_id != chunk.boot_id
        || context.cancelled.load(Ordering::SeqCst)
    {
        return;
    }
    if chunk.sequence == 0 {
        observe_voice_switch_lock(&context, VoiceSwitchBlock::Recording);
    }
    push_device_voice_pcm(&context, chunk.sequence, chunk.pcm);
}

fn push_device_voice_pcm(context: &Arc<DeviceVoiceContext>, sequence: u64, pcm: Vec<u8>) {
    if context.final_handled.load(Ordering::SeqCst) { return; }
    let dsh = context.target.agent_id == "deepseek-harness";
    if dsh && !device_voice_round_is_current(&context) {
        cancel_device_voice_context(&context, "DeepSeek voice target changed while buffering");
        return;
    }
    let pushed = (|| -> Result<(), String> {
        let mut input = context.recognizer.lock().map_err(|_| "语音输入队列不可用".to_string())?;
        if input.closed || context.cancelled.load(Ordering::SeqCst)
            || context.final_handled.load(Ordering::SeqCst)
            || context.final_requested.load(Ordering::SeqCst) { return Ok(()); }
        if sequence != input.next_sequence {
            input.discard();
            return Err("当前语音分片顺序不一致；本段已丢弃，请重新按住说话".into());
        }
        input.next_sequence += 1;
        if let Some(recognizer) = input.recognizer.as_ref() {
            return recognizer.push_pcm(&pcm);
        }
        input.buffer(pcm)
    })();
    let push_error = pushed.err();
    if let Some(error) = push_error {
        let error = format!("云端音频分片 {sequence} 发送失败: {error}");
        if let Ok(mut streaming_error) = context.streaming_error.lock() {
            *streaming_error = error.clone();
        }
        fail_device_voice_stage(&context, device_voice_feedback::RECOGNITION_FAILED, &error);
    }
}

fn finish_device_voice_context(completed: usb_audio::CompletedUsbAudio) {
    let context = incoming_voice_capture();
    let Some(context) = context else {
        return;
    };
    if context.utterance_id != completed.session_id
        || context.board_device_id != completed.board_device_id
        || context.capture_id != completed.capture_id
        || context.connection_id != completed.connection_id
        || context.boot_id != completed.boot_id
    {
        // A late completion has no authority over a newer active capture.
        return;
    }
    finish_device_voice_capture(&context, completed.total_bytes != 0);
}

fn finish_device_voice_capture(context: &Arc<DeviceVoiceContext>, has_pcm: bool) {
    // A normal early Final/draft must survive a later audio/end. Likewise a
    // prior Error/Cancelled remains this round's first terminal cause.
    if context.final_handled.load(Ordering::SeqCst) || context.cancelled.load(Ordering::SeqCst) { return; }
    record_device_voice_timing(context, "audio_end", has_pcm);
    if !has_pcm {
        fail_device_voice_stage(&context, device_voice_feedback::RECORDING_FAILED, "设备没有返回可识别的麦克风音频");
        return;
    }
    if context.target.agent_id == "deepseek-harness" && !device_voice_round_is_current(&context) {
        cancel_device_voice_context(&context, "DeepSeek voice target changed before audio end");
        return;
    }
    let finished = (|| -> Result<bool, String> {
        let mut input = context.recognizer.lock().map_err(|_| "语音输入队列不可用".to_string())?;
        if input.closed || context.final_handled.load(Ordering::SeqCst)
            || context.cancelled.load(Ordering::SeqCst) { return Ok(false); }
        if context.final_requested.swap(true, Ordering::SeqCst) { return Ok(false); }
        match input.recognizer.as_ref() {
            Some(recognizer) => {
                recognizer.finish()?;
                input.finish_sent = true;
                Ok(true)
            }
            None => {
                // A short utterance may finish before local capture/ASR setup.
                // Keep its already validated bounded PCM; installation drains
                // it and sends Finish once, in that order, for this round only.
                Ok(false)
            }
        }
    })();
    if finished.is_ok() && context.final_requested.load(Ordering::SeqCst) {
        let pending_final = context.pending_final.lock().ok().and_then(|mut pending| pending.take());
        if let Some((revision, text, confidence)) = pending_final {
            stage_device_voice_final(context.clone(), revision, text, confidence);
        } else if matches!(finished, Ok(true)) && !context.final_handled.load(Ordering::SeqCst) {
            observe_voice_switch_lock(context, VoiceSwitchBlock::Recognizing);
        }
    }
    match finished {
        Ok(true) => arm_device_voice_finish_timeout(&context),
        Ok(false) => {}
        Err(error) => fail_device_voice_stage(&context, device_voice_feedback::RECOGNITION_FAILED, &error),
    }
}

fn p4_session_binding_for_board(board_device_id: &str) -> Option<P4SessionBinding> {
    let board_device_id = board_device_id.trim();
    let binding = p4_session_binding().lock().ok()?.clone();
    if board_device_id.is_empty()
        || binding.board_device_id != board_device_id
        || binding.agent_id.is_empty()
        || binding.session_id.is_empty()
        || !session_lease::usb_target_current(board_device_id, &binding.agent_id, &binding.session_id)
    {
        return None;
    }
    Some(binding)
}

fn stale_explicit_usb_binding(board: &str) -> bool {
    let Some(target)=p4_session_binding().lock().ok().map(|b| b.clone()) else {return true};
    target.board_device_id==board && !target.session_id.is_empty()
        && !session_lease::usb_target_current(board, &target.agent_id, &target.session_id)
}

fn usb_session_binding_allows(
    board_device_id: &str,
    source: &str,
    payload: &serde_json::Value,
) -> bool {
    if let Some(allowed) = session_lease::ble_display_allows(board_device_id, source, payload) {
        return allowed;
    }
    let Some(binding) = p4_session_binding_for_board(board_device_id) else {
        return !stale_explicit_usb_binding(board_device_id);
    };
    let source = normalize_agent_id(source).unwrap_or_else(|| source.trim().to_ascii_lowercase());
    let session_id = payload
        .get("sessionId")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .unwrap_or_default();
    source == binding.agent_id && session_id == binding.session_id
}

fn resolve_usb_inject_target(board_device_id: &str) -> (String, String) {
    let selected = resolve_usb_inject_agent_id();
    if let Some(binding) = p4_session_binding_for_board(board_device_id) {
        if binding.agent_id == selected {
            return (selected, binding.session_id);
        }
    }
    if stale_explicit_usb_binding(board_device_id) { return Default::default(); }
    (selected, "auto".to_string())
}

fn pc_audio_binding_matches(board_device_id: &str, generation: u64) -> bool {
    pc_audio_board_binding().lock().is_ok_and(|binding| {
        !binding.board_device_id.is_empty()
            && binding.board_device_id == board_device_id
            && binding.generation == generation
    })
}

fn take_pc_audio_binding_for_capture(capture_id: u64) -> Option<PcAudioBoardBinding> {
    let mut binding = pc_audio_board_binding().lock().ok()?;
    if binding.active_capture_id != Some(capture_id) || binding.board_device_id.is_empty() {
        return None;
    }
    binding.active_capture_id = None;
    binding.active_hold = None;
    Some(binding.clone())
}

fn pc_audio_payload_is_current(payload: &serde_json::Value) -> bool {
    let Some(generation) = payload
        .get("pcAudioGeneration")
        .and_then(|value| value.as_u64())
    else {
        return true;
    };
    let board_device_id = payload
        .get("boardDeviceId")
        .and_then(|value| value.as_str())
        .unwrap_or_default();
    pc_audio_binding_matches(board_device_id, generation)
}

fn pc_audio_recognition_sender() -> &'static mpsc::SyncSender<PcAudioRecognitionJob> {
    static SENDER: OnceLock<mpsc::SyncSender<PcAudioRecognitionJob>> = OnceLock::new();
    SENDER.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel::<PcAudioRecognitionJob>(2);
        thread::Builder::new()
            .name("pet-pc-speech-recognition".to_string())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    if !pc_audio_binding_matches(&job.board_device_id, job.generation) {
                        continue;
                    }
                    let _ = job.emitter.emit(
                        "usb-audio-stream",
                        serde_json::json!({
                            "phase": "recognizing",
                            "ok": true,
                            "source": "windows-speech",
                            "bytes": job.pcm.len(),
                            "captureId": job.capture_id,
                        }),
                    );
                    match pc_audio::transcribe_pcm_s16le(&job.pcm) {
                        Ok(text)
                            if pc_audio_binding_matches(&job.board_device_id, job.generation) =>
                        {
                            let _ = job.emitter.emit(
                                "usb-audio-result",
                                serde_json::json!({
                                    "phase": "recognized",
                                    "ok": true,
                                    "source": "windows-speech",
                                    "text": text,
                                    "captureId": job.capture_id,
                                }),
                            );
                            handle_incoming_usb_message(
                                &job.emitter,
                                "input/action".to_string(),
                                serde_json::json!({
                                    "view": "voice_input",
                                    "state": text,
                                    "type": "voice_ptt_stt",
                                    "event": "button.sw1.hold",
                                    "boardDeviceId": job.board_device_id,
                                    "pcAudioGeneration": job.generation,
                                    "requestId": format!(
                                        "p4-ptt-{}-{}",
                                        job.generation, job.capture_id
                                    ),
                                }),
                            );
                        }
                        Ok(_) => {
                            let _ = job.emitter.emit(
                                "usb-audio-result",
                                serde_json::json!({
                                    "phase": "cancelled",
                                    "ok": false,
                                    "source": "windows-speech",
                                    "captureId": job.capture_id,
                                    "error": "voice target changed before recognition completed",
                                }),
                            );
                        }
                        Err(error) => {
                            let _ = job.emitter.emit(
                                "usb-audio-result",
                                serde_json::json!({
                                    "phase": "error",
                                    "ok": false,
                                    "source": "windows-speech",
                                    "captureId": job.capture_id,
                                    "error": error,
                                }),
                            );
                        }
                    }
                }
            })
            .expect("failed to start PC speech recognition worker");
        sender
    })
}

fn process_pc_audio_capture_result(
    emitter: &tauri::AppHandle,
    result: pc_audio::PcAudioCaptureResult,
    binding: PcAudioBoardBinding,
) {
    let event = result.event.clone();
    let _ = emitter.emit("usb-audio-stream", event.clone());
    let _ = emitter.emit("usb-audio-result", event);
    if result.pcm.is_empty() || probe_voice_service_running(DEFAULT_VOICE_SERVICE_PORT) {
        return;
    }
    let job = PcAudioRecognitionJob {
        emitter: emitter.clone(),
        pcm: result.pcm,
        board_device_id: binding.board_device_id,
        generation: binding.generation,
        capture_id: result.capture_id,
    };
    if let Err(error) = pc_audio_recognition_sender().try_send(job) {
        let _ = emitter.emit(
            "usb-audio-result",
            serde_json::json!({
                "phase": "error",
                "ok": false,
                "source": "windows-speech",
                "error": format!("speech recognition queue is busy: {error}"),
            }),
        );
    }
}

fn ensure_pc_audio_completion_monitor(emitter: &tauri::AppHandle) {
    static STARTED: OnceLock<()> = OnceLock::new();
    let emitter = emitter.clone();
    STARTED.get_or_init(|| {
        thread::Builder::new()
            .name("pet-pc-microphone-timeout".to_string())
            .spawn(move || loop {
                let completed = pc_audio_capture()
                    .lock()
                    .ok()
                    .and_then(|mut capture| capture.take_completed());
                if let Some(result) = completed {
                    if let Some(binding) = take_pc_audio_binding_for_capture(result.capture_id) {
                        process_pc_audio_capture_result(&emitter, result, binding);
                    }
                }
                thread::sleep(Duration::from_millis(100));
            })
            .expect("failed to start PC microphone timeout monitor");
    });
}

#[derive(Debug, Clone)]
struct UsbAgentInput {
    text: String,
    view: &'static str,
    button_event: String,
    source: &'static str,
    input_type: &'static str,
    action_type: String,
}

fn extract_usb_agent_input(topic: &str, payload: &serde_json::Value) -> Option<UsbAgentInput> {
    if topic == "input/action" {
        return Some(UsbAgentInput {
            text: extract_usb_voice_input_text(payload)?,
            view: "voice_input",
            button_event: payload
                .get("event")
                .and_then(|v| v.as_str())
                .unwrap_or("button.encoder.long_press")
                .to_string(),
            source: "usb-input-action",
            input_type: "voice-text",
            action_type: payload
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
        });
    }
    if topic != "input/event"
        || payload
            .get("handledLocally")
            .and_then(|value| value.as_bool())
            == Some(true)
    {
        return None;
    }

    let action = payload.get("action").and_then(|v| v.as_str())?.trim();
    let text = match action {
        "agent_enter" => "继续当前任务。".to_string(),
        "agent_prompt" => payload
            .get("value")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|value| !value.is_empty())?
            .to_string(),
        _ => return None,
    };
    Some(UsbAgentInput {
        text,
        view: "hardware_input",
        button_event: payload
            .get("event")
            .and_then(|v| v.as_str())
            .unwrap_or("device.input")
            .to_string(),
        source: "usb-input-event",
        input_type: "hardware-control",
        action_type: action.to_string(),
    })
}

fn resolve_usb_input_route_snapshot(payload: &serde_json::Value) -> (String, String, String) {
    let board_device_id = payload
        .get("boardDeviceId")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim();
    let voice_utterance_id = payload
        .get("voiceUtteranceId")
        .or_else(|| payload.get("utteranceId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_string();

    if !voice_utterance_id.is_empty() {
        let active = active_device_voice_context()
            .lock()
            .ok()
            .and_then(|active| active.clone());
        if let Some(context) = active {
            if let Some((agent_id, session_id)) = frozen_device_voice_inject_target(
                &voice_utterance_id,
                board_device_id,
                &context.utterance_id,
                &context.board_device_id,
                &context.target,
                context.cancelled.load(Ordering::SeqCst),
            ) {
                return (agent_id, session_id, voice_utterance_id);
            }
        }
    }

    let (agent_id, session_id) = resolve_usb_inject_target(board_device_id);
    (agent_id, session_id, voice_utterance_id)
}

fn forward_usb_agent_input_to_bridge(
    payload: &serde_json::Value,
    input: &UsbAgentInput,
    agent_id: &str,
    session_id: &str,
) -> Result<serde_json::Value, String> {
    if input.text.trim().is_empty() {
        return Ok(serde_json::json!({
            "ok": true,
            "skipped": true,
            "reason": "empty device input",
        }));
    }

    let board_device_id = payload
        .get("boardDeviceId")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let agent_id = agent_id.trim().to_string();
    if agent_id.is_empty() {
        return Err("暂无可跟随的 Agent，请在客户端检测并选择 Agent 后再试。".into());
    }
    let session_id = if session_id.trim().is_empty() {
        "auto".to_string()
    } else {
        session_id.trim().to_string()
    };
    if agent_id == "cursor-agent" && matches!(session_id.as_str(), "auto" | "default" | "new") {
        return Err("请先在 Cursor 中打开并使用目标会话，待设备跟随后再发送。".into());
    }
    let local_device_id = payload
        .get("localDeviceId")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let request_id = payload
        .get("requestId")
        .and_then(|value| value.as_str())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("usb-input-{}", uuid::Uuid::new_v4()));

    let body = serde_json::json!({
        "requestId": request_id.clone(),
        "agentId": agent_id,
        "sessionId": session_id,
        "text": input.text,
        "buttonEvent": input.button_event,
        "metadata": {
            "source": input.source,
            "inputType": input.input_type,
            "trigger": "device-button",
            "transport": "usb",
            "boardDeviceId": board_device_id,
            "localDeviceId": local_device_id,
            "actionType": input.action_type,
            "requestId": request_id,
        }
    });

    // Bridge may be in a short restart window during dev hot-reload.
    // Only target the managed bridge; a stale legacy bridge cannot share the
    // agent-session-bus port and would report misleading injection failures.
    for attempt in 1..=8 {
        let cap = match bridge_capability::load("control") {
            Ok(cap) => cap,
            Err(_) if attempt < 8 => { thread::sleep(Duration::from_millis(250)); continue; }
            Err(e) => return Err(e),
        };
        let url = format!("{}/mock-button-inject", cap.base_url);
        let client = bridge_capability::blocking_client(Duration::from_secs(150))?;
        let response = match client.post(&url).bearer_auth(&cap.token).json(&body).send() {
            Ok(resp) => resp,
            Err(error) if error.is_connect() && attempt < 8 => {
                thread::sleep(Duration::from_millis(250));
                continue;
            }
            Err(_) => return Err("usb input delivery unknown; not resent".into()),
        };
        let status = response.status();
        let response_text = response.text().unwrap_or_default();
        if !status.is_success() {
            return Err(format!(
                "usb device input inject http {} on {}: {}",
                status, cap.base_url, response_text
            ));
        }
        println!("[usb-device-input] bridge response status {}", status);

        let parsed =
            serde_json::from_str::<serde_json::Value>(&response_text).unwrap_or_else(|_| {
                serde_json::json!({
                    "ok": true,
                    "raw": response_text,
                })
            });
        if parsed
            .get("ok")
            .and_then(|v| v.as_bool())
            .is_some_and(|ok| !ok)
        {
            return Err(parsed
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("mock-button-inject returned ok=false")
                .to_string());
        }
        return Ok(parsed);
    }

    Err("usb device input inject failed while bridge was unavailable".to_string())
}

fn handle_incoming_usb_message(
    emitter: &tauri::AppHandle,
    topic: String,
    payload: serde_json::Value,
) {
    handle_incoming_usb_message_with_voice_feedback(emitter, topic, payload, None);
}

fn handle_incoming_usb_message_with_voice_feedback(
    emitter: &tauri::AppHandle,
    topic: String,
    payload: serde_json::Value,
    voice_feedback: Option<Arc<DeviceVoiceContext>>,
) {
    if topic == "system/sleeping" {
        // The serial nonce stays in Rust. React takes a fresh local snapshot.
        let _ = emitter.emit("usb-message", serde_json::json!({"topic":"availability"}));
        return;
    }
    if topic == "input/voice-shortcut-result" {
        let _ = emitter.emit("usb-voice-shortcut-result", payload);
        return;
    }
    resolve_button_config_ack(&topic, &payload);
    if topic == "approval/decision" {
        dsh_approval::handle_device_decision(&payload);
        return;
    }
    if topic=="app/event"{component_app::device_event(&payload);return;}
    if topic=="widget/notify"{widget_notify::device_event(emitter,&payload);return;}
    if topic=="widget/data/refresh"{component_app::data_refresh_event(&payload);return;}
    music_player::observe_capture(&topic,&payload);
    component_media::observe_capture(&topic,&payload);
    component_audio::observe(&topic,&payload);
    if topic=="media/event" && payload["global"]==true {component_media::stop_all();}
    if topic == "media/event" {
        if payload["source"].as_str().is_some_and(|s|s.starts_with("pc.")) { component_media::device_event(&payload); }
        else if !payload["source"].as_str().is_some_and(|s|s.starts_with("app.")) { music_player::device_event(&payload); }
        return;
    }

    // 实时对话进行中：设备麦克风流归实时对话，不进 PTT 语音输入链路。
    if (topic.starts_with("audio/") || topic == "protocol/ack") && realtime_chat::route_device_audio(&topic, &payload) {
        return;
    }

    if (topic.starts_with("audio/")||topic=="protocol/ack")&&component_notes::route(&topic,&payload){return;}
    if topic.starts_with("audio/") {
        // A delayed realtime Begin belongs only to its original conversation.
        // If that owner has stopped, do not reinterpret it as Agent dictation.
        if topic == "audio/begin" && payload["_nativeUsbScope"]["runtime"] == "esp-p4"
            && (payload["conversation"] == true || payload["conversationSessionId"].as_str().is_some_and(|s| !s.is_empty()))
        { return; }
        let (relay_event, validated_chunk, completed_audio) = match usb_audio_relay().lock() {
            Ok(mut relay) => {
                let scope = &payload["_nativeUsbScope"];
                let event = if scope["runtime"] == "esp-p4" {
                    relay.handle_scoped(&topic, &payload,
                        scope["boardDeviceId"].as_str().unwrap_or_default(),
                        scope["connectionId"].as_str().unwrap_or_default(),
                        scope["bootId"].as_str().unwrap_or_default())
                } else {
                    relay.handle(&topic, &payload)
                };
                let chunk = relay.take_validated_chunk();
                let completed = relay.take_completed();
                (event, chunk, completed)
            }
            Err(error) => (
                Some(serde_json::json!({
                    "phase": "error",
                    "ok": false,
                    "error": format!("USB audio relay lock failed: {error}"),
                })),
                None,
                None,
            ),
        };
        if relay_event.as_ref().is_some_and(|event|
            event["terminalAlreadyReported"] == true || event["staleCapture"] == true)
        {
            // Already retired packets are drained, never presented as a new
            // outcome or allowed to affect a newer recording.
            return;
        }
        if topic != "audio/chunk" {
            let _ = emitter.emit(
                "usb-message",
                serde_json::json!({"topic": topic, "payload": payload}),
            );
        }
        if let Some(mut event) = relay_event {
            if topic == "audio/error" && event["phase"] == "cancelled" && event["code"] == "ptt_cancelled" {
                // The relay matched the native connection, boot and session.
                // Close only this capture before a late ASR callback can write.
                if let Some(active) = incoming_voice_capture().filter(|c| !c.capture_id.is_empty()
                    && event["captureId"] == c.capture_id && c.wireless_route.is_none())
                {
                    event["agentId"] = serde_json::json!(active.target.agent_id);
                    cancel_device_voice_context(&active, "录音已取消，原草稿已保留。");
                }
                let _ = emitter.emit("usb-audio-stream", event.clone());
                let _ = emitter.emit("usb-audio-result", event);
                return;
            }
            // The stream error can reach the UI before the native transcript.
            // Attribute both to the same capture, even if the selection changes.
            let failed_capture = if event["ok"] == false {
                let code = device_voice_feedback::relay_failure(&topic, event["error"].as_str().unwrap_or_default());
                // Preserve the firmware's own audio/error code.
                event["voiceFailureCode"] = serde_json::json!(code);
                incoming_voice_capture()
                    .filter(|active| !active.capture_id.is_empty()
                        && event["captureId"].as_str() == Some(active.capture_id.as_str()))
                    .map(|active| (active, code))
            } else { None };
            if let Some((active, _)) = &failed_capture {
                event["agentId"] = serde_json::json!(active.target.agent_id);
            }
            if topic == "audio/begin" && event["duplicate"] != true {
                event["captureOrder"] = serde_json::json!(next_device_voice_order());
            }
            // Publish the admitted capture before startup can synchronously
            // reject it. Otherwise a fast Error can race ahead of Begin and
            // be mistaken by the UI for a stale recording.
            let terminal = matches!(event["phase"].as_str(), Some("end" | "error"))
                || event["ok"] == false;
            let _ = emitter.emit("usb-audio-stream", event.clone());
            if terminal { let _ = emitter.emit("usb-audio-result", event.clone()); }
            if topic == "audio/begin"
                && event.get("ok").and_then(|value| value.as_bool()) == Some(true)
                && event.get("duplicate").and_then(|value| value.as_bool()) != Some(true)
            {
                let board = event["boardDeviceId"].as_str().unwrap_or_default();
                let target = device_voice_target_snapshot(board);
                if target.board_device_id.is_empty() || stale_explicit_usb_binding(board) {
                    session_lease::require_renderer_for_input();
                    let _ = emitter.emit("voice-transcript", serde_json::json!({
                        "phase":"error","ok":false,"boardDeviceId":board,"code":"VOICE_SETUP_FAILED",
                        "captureId":event["captureId"],"utteranceId":event["utteranceId"],
                        "error":"会话已变化，请核对后重新按住说话。"
                    }));
                    return;
                }
                if let Some(agent) = payload["targetAgentId"].as_str() {
                    if agent != target.agent_id || payload["targetSessionId"].as_str().is_some_and(|id| id != target.session_id) {
                        let _ = emitter.emit("voice-transcript", serde_json::json!({
                            "phase":"error","ok":false,"boardDeviceId":board,"code":"VOICE_SETUP_FAILED",
                            "captureId":event["captureId"],"utteranceId":event["utteranceId"],
                            "error": "所选会话正在同步，请重新按住说话。"
                        }));
                        return;
                    }
                }
                eprintln!("[device-voice] validated audio capture began");
                start_device_voice_context(
                    emitter,
                    event["captureOrder"].as_u64().unwrap_or_default(),
                    event
                        .get("boardDeviceId")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default(),
                    payload
                        .get("sessionId")
                        .and_then(|value| value.as_str())
                        .unwrap_or_default(),
                    event["captureId"].as_str().unwrap_or_default(),
                    event["connectionId"].as_str().unwrap_or_default(),
                    event["bootId"].as_str().unwrap_or_default(),
                    audio_begin_session_queue_empty(&payload),
                    None,
                    device_voice_feedback::supported(&payload["_nativeUsbScope"])
                        .then(|| device_voice_feedback::token(&payload["voiceFeedbackToken"])),
                    Some(target),
                );
            } else if let Some((active, code)) = failed_capture {
                fail_device_voice_stage(
                    &active, code,
                    event["error"].as_str().unwrap_or("device microphone reported an error"),
                );
            }
        }
        if let Some(chunk) = validated_chunk {
            push_device_voice_chunk(chunk);
        }
        if let Some(completed) = completed_audio {
            finish_device_voice_context(completed);
        }
        return;
    }

    let pc_audio_context = pc_audio_board_binding().lock().ok().and_then(|mut binding| {
        let action = pc_audio::fallback_gesture_for_board(&topic, &payload, &binding.board_device_id)?;
        let scope = &payload["_nativeUsbScope"];
        let hold = (payload["control"].as_str().unwrap_or_default().to_owned(), scope["connectionId"].as_str()?.to_owned(),
            scope["bootId"].as_str().unwrap_or_default().to_owned());
        if action != "start" && (binding.active_capture_id.is_none() || binding.active_hold.as_ref() != Some(&hold)) {
            return None;
        }
        let owner=binding.clone();
        if action == "cancel" {
            // Revoke before the microphone timeout worker can claim this PCM.
            binding.active_capture_id=None;
            binding.active_hold=None;
        }
        Some((action, owner, hold))
    });
    if let Some((action, binding_snapshot, hold)) = pc_audio_context {
        if action == "start" {
            let Ok(_update_permit) = desktop_update::begin_work() else {
                let event = serde_json::json!({"phase":"begin", "ok":false, "source":"pc-microphone",
                    "error":"客户端正在安装更新，请在重启后再录音。"});
                let _ = emitter.emit("usb-audio-stream", event.clone());
                let _ = emitter.emit("usb-audio-result", event);
                return;
            };
            ensure_pc_audio_completion_monitor(emitter);
            let event = match pc_audio_capture().lock() {
                Ok(mut capture) => capture.start(),
                Err(error) => serde_json::json!({
                    "phase": "begin",
                    "ok": false,
                    "source": "pc-microphone",
                    "error": format!("PC microphone fallback lock failed: {error}"),
                }),
            };
            if event.get("ok").and_then(|value| value.as_bool()) == Some(true) {
                if let Some(capture_id) = event.get("captureId").and_then(|value| value.as_u64()) {
                    if let Ok(mut binding) = pc_audio_board_binding().lock() {
                        if binding.board_device_id == binding_snapshot.board_device_id
                            && binding.generation == binding_snapshot.generation
                        {
                            binding.active_capture_id = Some(capture_id);
                            binding.active_hold = Some(hold);
                        }
                    }
                }
            }
            let terminal = event.get("ok").and_then(|value| value.as_bool()) == Some(false);
            let _ = emitter.emit("usb-audio-stream", event.clone());
            if terminal {
                let _ = emitter.emit("usb-audio-result", event);
            }
        } else {
            // Bind this release before taking the recorder lock. An older
            // queued stop must not end a recording installed in the meantime.
            let result = binding_snapshot.active_capture_id.and_then(|capture_id|
                pc_audio_capture().lock().ok().and_then(|mut capture|
                    capture.stop_with_pcm_for_capture(capture_id)));
            if action == "cancel" {
                drop(result);
                let event=serde_json::json!({"phase":"cancelled","ok":false,"source":"pc-microphone",
                    "captureId":binding_snapshot.active_capture_id,"error":"录音已取消，原草稿已保留。"});
                let _=emitter.emit("usb-audio-stream",event.clone());
                let _=emitter.emit("usb-audio-result",event);
            } else if let Some(result) = result {
                if let Some(binding) = take_pc_audio_binding_for_capture(result.capture_id) {
                    process_pc_audio_capture_result(emitter, result, binding);
                } else {
                    let _ = emitter.emit("usb-audio-stream", result.event.clone());
                    let _ = emitter.emit("usb-audio-result", result.event);
                }
            }
        }
    }

    if topic == "input/event" {
        desktop_navigation::observe(emitter, &payload);
    }
    if topic == "input/event" &&
        matches!(payload["action"].as_str(), Some("session_next" | "session_previous" | "session_clear")) {
        session_lease::usb_input(&payload);
    }
    let _ = emitter.emit(
        "usb-message",
        serde_json::json!({"topic": topic, "payload": payload}),
    );

    if confirm_pending_device_voice_draft(&topic, &payload) {
        return;
    }

    if topic == "availability" {
        if let Some(online) = payload.get("online").and_then(|v| v.as_bool()) {
            if !online {
                let disconnected_board_id = payload
                    .get("boardDeviceId")
                    .and_then(|value| value.as_str())
                    .unwrap_or_default();
                notify_usb_board_disconnected(emitter, disconnected_board_id);
            }
        }
        return;
    }

    if topic == "input/action" || topic == "input/event" {
        if realtime_chat::handle_input_event(emitter, &payload) {
            return;
        }
        #[cfg(any(windows, target_os = "macos"))]
        if confirm_current_deepseek_draft(emitter, &topic, &payload) {
            return;
        }
        if payload.get("action").and_then(|value| value.as_str()) == Some("dsh_interrupt")
            && payload
                .get("handledLocally")
                .and_then(|value| value.as_bool())
                != Some(true)
        {
            let board_device_id = payload
                .get("boardDeviceId")
                .and_then(|value| value.as_str())
                .unwrap_or_default()
                .to_string();
            let (agent_id, session_id) = resolve_usb_inject_target(&board_device_id);
            if agent_id != "deepseek-harness" {
                let _ = emitter.emit(
                    "usb-input-action-result",
                    serde_json::json!({
                        "ok": false,
                        "pending": false,
                        "actionType": "dsh_interrupt",
                        "agentId": agent_id,
                        "sessionId": session_id,
                        "message": "打断 DSH 任务仅在跟随 DeepSeek Harness 时可用",
                    }),
                );
                return;
            }
            let emitter = emitter.clone();
            thread::spawn(move || {
                match interrupt_dsh_session(&session_id) {
                    Ok(()) => {
                        let _ = emitter.emit(
                            "usb-input-action-result",
                            serde_json::json!({
                                "ok": true,
                                "pending": false,
                                "actionType": "dsh_interrupt",
                                "agentId": "deepseek-harness",
                                "sessionId": session_id,
                                "message": "已发送打断请求",
                            }),
                        );
                    }
                    Err(error) => {
                        let _ = emitter.emit(
                            "usb-input-action-result",
                            serde_json::json!({
                                "ok": false,
                                "pending": false,
                                "actionType": "dsh_interrupt",
                                "agentId": "deepseek-harness",
                                "sessionId": session_id,
                                "message": "打断 DSH 任务失败",
                                "error": error,
                            }),
                        );
                    }
                }
            });
            return;
        }
        let Some(agent_input) = extract_usb_agent_input(&topic, &payload) else {
            return;
        };
        // Hardware dictation carries its original target even if another
        // recording starts before this worker runs. Never fall back to the
        // USB follow selection for a confirmed Wi-Fi recording.
        let (route_agent_id, route_session_id, voice_utterance_id) = match &voice_feedback {
            Some(voice) => (voice.target.agent_id.clone(), device_voice_session_id(voice).into(), voice.utterance_id.clone()),
            None => resolve_usb_input_route_snapshot(&payload),
        };
        println!("[usb-device-input] received topic={} view={}", topic, agent_input.view);
        let emitter = emitter.clone();
        thread::spawn(move || {
            if !pc_audio_payload_is_current(&payload) || voice_feedback.as_ref().is_some_and(|voice| !device_voice_target_is_current(voice)) {
                if let Some(voice) = &voice_feedback {
                    cancel_device_voice_context(voice, "voice target changed before Agent injection");
                }
                let _ = emitter.emit(
                    "usb-input-action-result",
                    serde_json::json!({
                        "ok": false,
                        "cancelled": true,
                        "view": agent_input.view,
                        "utteranceId": voice_utterance_id,
                        "message": "voice target changed before Agent injection",
                    }),
                );
                return;
            }
            let input_text = agent_input.text.clone();
            let input_view = agent_input.view;
            let pending_agent_id = route_agent_id.clone();
            let pending_session_id = route_session_id.clone();
            let _ = emitter.emit(
                "usb-input-action-result",
                serde_json::json!({
                    "ok": true,
                    "pending": true,
                    "view": input_view,
                    "utteranceId": voice_utterance_id.clone(),
                    "text": input_text.clone(),
                    "agentId": pending_agent_id.clone(),
                    "sessionId": pending_session_id,
                    "message": format!("已发送到 {}，等待模型回复...", pending_agent_id),
                }),
            );

            match forward_usb_agent_input_to_bridge(
                &payload,
                &agent_input,
                &route_agent_id,
                &route_session_id,
            ) {
                Ok(response) => {
                    let request = response.get("request").unwrap_or(&serde_json::Value::Null);
                    let mut agent_id = request
                        .get("agentId")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if agent_id.is_empty() {
                        agent_id = route_agent_id.clone();
                    }

                    let mut session_id = response
                        .get("done")
                        .and_then(|v| v.get("sessionId"))
                        .and_then(|v| v.as_str())
                        .or_else(|| {
                            response
                                .get("ready")
                                .and_then(|v| v.get("sessionId"))
                                .and_then(|v| v.as_str())
                        })
                        .or_else(|| request.get("sessionId").and_then(|v| v.as_str()))
                        .unwrap_or("auto")
                        .trim()
                        .to_string();
                    if session_id.is_empty() {
                        session_id = "auto".to_string();
                    }

                    let reply_preview = response
                        .get("tokenPreview")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    let queued = response
                        .get("queued")
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false);
                    if let Some(voice) = &voice_feedback {
                        let phase = if queued { "queued" } else { "submitted" };
                        publish_device_voice_feedback(voice, device_voice_feedback::Display::plain(phase, &input_text),
                            voice.latest_revision.load(Ordering::Acquire));
                    }
                    let message = if queued {
                        response
                            .get("message")
                            .and_then(|value| value.as_str())
                            .unwrap_or("当前任务仍在运行，设备语音已排队。")
                            .to_string()
                    } else {
                        format!("已发送到 {} · 会话 {}", agent_id, session_id)
                    };
                    let _ = emitter.emit(
                        "usb-input-action-result",
                        serde_json::json!({
                            "ok": true,
                            "pending": queued,
                            "queued": queued,
                            "view": input_view,
                            "utteranceId": voice_utterance_id.clone(),
                            "text": input_text,
                            "agentId": agent_id,
                            "sessionId": session_id,
                            "message": message,
                            "tokenPreview": reply_preview,
                            "replyPreview": reply_preview,
                            "response": response,
                        }),
                    );
                    println!("[usb-device-input] forward ok");
                }
                Err(error) => {
                    let error_message = error.to_string();
                    let lower = error_message.to_ascii_lowercase();
                    let transient = lower.contains("error sending request for url")
                        || lower.contains("connection refused")
                        || lower.contains("timed out")
                        || lower.contains("failed on 23333");
                    if let Some(voice) = &voice_feedback {
                        let phase = if transient { "submit_unknown" } else { "error" };
                        publish_device_voice_feedback(voice, device_voice_feedback::Display::plain(phase, &input_text),
                            voice.latest_revision.load(Ordering::Acquire));
                    }
                    let _ = emitter.emit(
                        "usb-input-action-result",
                        serde_json::json!({
                            "ok": false,
                            "view": input_view,
                            "utteranceId": voice_utterance_id,
                            "text": input_text,
                            "agentId": route_agent_id,
                            "sessionId": route_session_id,
                            "message": error_message,
                            "error": error_message,
                            "transient": transient,
                        }),
                    );
                    eprintln!("[usb-device-input] forward failed: {}", error);
                }
            }
            // Hold the frozen route until the single submission attempt ends.
            if let Some(voice) = &voice_feedback { complete_device_voice_context(voice); }
        });
    }
}
const DEFAULT_VOICE_SERVICE_HOST: &str = "127.0.0.1";
const DEFAULT_VOICE_SERVICE_PORT: u16 = 8080;
const VOICE_SERVICE_RESOURCE_ROOT: &str = "voice-service";
const VOICE_SERVICE_ENTRY_RELATIVE_PATH: &str = "src/index.mjs";
const VOICE_SERVICE_LOG_FILE_NAME: &str = "voice-service.log";
const VOICE_SERVICE_PID_FILE_NAME: &str = "voice-service.pid";
const VOICE_SERVICE_AGENT_ID_FILE_NAME: &str = "voice-service.agent-id";
const VOICE_SERVICE_LAUNCH_SCRIPT_FILE_NAME: &str = "run-voice-service.sh";
const BRIDGE_RESOURCE_ROOT: &str = "bridge";
const BRIDGE_WORKSPACE_RELATIVE_PATH: &str = "packages/clawd-backend-service";
const BRIDGE_ENTRY_RELATIVE_PATH: &str = "packages/clawd-backend-service/src/headless-mqtt.js";
const BRIDGE_LOG_FILE_NAME: &str = "status-bridge.log";
const BRIDGE_PID_FILE_NAME: &str = "status-bridge.pid";
const BRIDGE_LAUNCH_SCRIPT_FILE_NAME: &str = "run-status-bridge.sh";
#[cfg(windows)]
const BRIDGE_WINDOWS_LAUNCH_SCRIPT_FILE_NAME: &str = "run-status-bridge.ps1";
#[cfg(windows)]
const BRIDGE_WINDOWS_STARTUP_SCRIPT_NAME: &str = "Pet Manager Status Bridge.cmd";
const USB_STATE_MAX_AGE_MS: u64 = 10 * 60 * 1000;
const USB_BRIDGE_SCAN_MAX_FILES: usize = 64;
const KNOWN_USB_STATE_SOURCES: [&str; 19] = [
    "claude-code",
    "codex",
    "openclaw",
    "mimocode",
    "deepseek-harness",
    "workbuddy",
    "devin",
    "hermes",
    "cursor-agent",
    "doubao-work",
    "qianwen-work",
    "minimax",
    "trae",
    "qoder",
    "kiro",
    "opencode",
    "mico",
    "pi",
    "orca",
];
#[cfg(windows)]
const CREATE_NO_WINDOW_FLAG: u32 = 0x08000000;

fn command_for_host<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    #[cfg(windows)]
    {
        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW_FLAG);
        command
    }
    #[cfg(not(windows))]
    {
        Command::new(program)
    }
}

#[cfg(any(unix, test))]
fn is_managed_claw_pet_directory(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == std::ffi::OsStr::new(".claw-pet"))
}

fn ensure_private_directory(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    let should_harden = !path.is_dir() || is_managed_claw_pet_directory(path);
    fs::create_dir_all(path).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    if should_harden {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        ensure_private_directory(parent)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(path).map_err(|error| error.to_string())?;
    file.write_all(bytes).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn write_private_executable(path: &Path, bytes: &[u8]) -> Result<(), String> {
    write_private_file(path, bytes)?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|error| error.to_string())?;
    Ok(())
}

fn open_private_append_file(path: &Path) -> Result<std::fs::File, String> {
    if let Some(parent) = path.parent() {
        ensure_private_directory(parent)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    options.mode(0o600);
    let file = options.open(path).map_err(|error| error.to_string())?;
    #[cfg(unix)]
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))
        .map_err(|error| error.to_string())?;
    Ok(file)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct BridgeProfileFile {
    version: u8,
    updated_at: u64,
    desktop_device_id: String,
    // Preserve old device configuration on disk, including exact password bytes.
    // Only the namespace is still used by device follow commands.
    mqtt_url: String,
    mqtt_namespace: String,
    mqtt_username: String,
    mqtt_password: String,
    pet_channel_id: String,
    enabled_agents: Vec<String>,
    selected_agent_id: String,
    dsh_approval_timeout_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pending_follow: Option<follow_transaction::Intent>,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PetScreensStoreFile {
    screens: Vec<PetScreenStateFallbackConfig>,
    active_board_device_id: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PetScreenStateFallbackConfig {
    board_device_id: String,
    host: String,
    ssh_host: String,
    ssh_user: String,
    ssh_port: Option<u16>,
    ssh_password: String,
    ssh_root_dir: String,
}

#[derive(Debug, Clone)]
struct SshStateFallbackTarget {
    host: String,
    port: Option<u16>,
    password: String,
    root_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BridgeProfileInput {
    desktop_device_id: String,
    mqtt_url: Option<String>,
    mqtt_namespace: Option<String>,
    mqtt_username: Option<String>,
    mqtt_password: Option<String>,
    pet_channel_id: Option<String>,
    enabled_agents: Option<Vec<String>>,
    selected_agent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BridgeProfileResponse {
    version: u8,
    updated_at: u64,
    desktop_device_id: String,
    mqtt_namespace: String,
    pet_channel_id: String,
    enabled_agents: Vec<String>,
    selected_agent_id: String,
    pending_follow: Option<follow_transaction::Intent>,
    config_path: String,
    topic_base: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EnsureBridgeRuntimeInput {
    force_restart: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct EnsureVoiceRuntimeInput {
    force_restart: bool,
    status_only: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VoiceRuntimeStatusResponse {
    configured: bool,
    running: bool,
    pid: Option<u32>,
    host: String,
    port: u16,
    selected_agent_id: String,
    enabled_agents: Vec<String>,
    log_path: String,
    pid_path: String,
    launch_script_path: String,
    executable_path: String,
    resource_root: String,
    message: String,
    mode: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct BridgeRuntimeStatusResponse {
    configured: bool,
    running: bool,
    pid: Option<u32>,
    topic_base: String,
    log_path: String,
    pid_path: String,
    launch_script_path: String,
    launch_agent_path: String,
    auto_start_installed: bool,
    node_path: String,
    bridge_workspace_root: String,
    bridge_entry_path: String,
    message: String,
    mode: String,
}

#[derive(Debug, Clone)]
struct BridgeRuntimePaths {
    #[allow(dead_code)]
    config_dir: PathBuf,
    log_path: PathBuf,
    pid_path: PathBuf,
    launch_script_path: PathBuf,
    launch_agent_path: Option<PathBuf>,
}

#[derive(Debug, Clone)]
struct ResolvedBridgeAssets {
    resource_root: PathBuf,
    workspace_root: PathBuf,
    entry_path: PathBuf,
}

#[derive(Debug, Clone)]
struct VoiceRuntimePaths {
    log_path: PathBuf,
    pid_path: PathBuf,
    agent_id_path: PathBuf,
    launch_script_path: PathBuf,
}

#[derive(Debug, Clone)]
struct ResolvedVoiceServiceAssets {
    resource_root: PathBuf,
    executable_path: PathBuf,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentSelectionInput {
    #[serde(default)]
    membership_only: bool,
    expected_enabled_agents: Option<Vec<String>>,
    enabled_agents: Vec<String>,
    selected_agent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct AgentSelectionResponse {
    enabled_agents: Vec<String>,
    selected_agent_id: String,
    has_saved_selection: bool,
    config_path: String,
}

// ── Device setup data structures ──

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WifiStatusResponse {
    interface: String,
    current_ssid: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct WifiConnectResult {
    ok: bool,
    ssid: String,
    message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct PairingStateResponse {
    board_device_id: String,
    pairing_state: String,
    pairing_mode: String,
    ap_ip: String,
    ap_ssid: String,
    hint: String,
    desktop_device_id: String,
    mqtt_namespace: String,
    last_attempt: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct WifiNetwork {
    ssid: String,
    signal: i32,
    secure: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct WifiScanResponse {
    networks: Vec<WifiNetwork>,
    updated_at: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApplyConfigInput {
    ssid: String,
    password: String,
    desktop_device_id: Option<String>,
    mqtt_namespace: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct ApplyConfigResponse {
    ok: bool,
    pairing_state: String,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeviceBinding {
    board_device_id: String,
    desktop_device_id: String,
    wifi_ssid: String,
    bound_at: u64,
}

// ── WiFi operation commands ──

#[tauri::command]
async fn wifi_get_status() -> Result<WifiStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let interface = detect_wifi_interface()?;
        let current_ssid = get_current_ssid(&interface)?;
        Ok(WifiStatusResponse {
            interface,
            current_ssid,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn wifi_connect_ap() -> Result<WifiConnectResult, String> {
    let result = tauri::async_runtime::spawn_blocking(|| {
        let interface = detect_wifi_interface()?;

        // Check if already connected to the device AP
        if let Ok(Some(ref ssid)) = get_current_ssid(&interface) {
            if ssid == DEVICE_AP_SSID {
                return Ok::<WifiConnectResult, String>(WifiConnectResult {
                    ok: true,
                    ssid: DEVICE_AP_SSID.to_string(),
                    message: format!("已连接到 {DEVICE_AP_SSID}"),
                });
            }
        }

        connect_wifi(&interface, DEVICE_AP_SSID, DEVICE_AP_PASSWORD)?;
        // connect_wifi returns Ok only when networksetup reports success,
        // so we trust it and just wait briefly for the link to stabilize.
        thread::sleep(Duration::from_secs(2));

        Ok(WifiConnectResult {
            ok: true,
            ssid: DEVICE_AP_SSID.to_string(),
            message: format!("已连接到 {DEVICE_AP_SSID}"),
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    result
}

#[tauri::command]
async fn wifi_restore(ssid: String, password: String) -> Result<WifiConnectResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let interface = detect_wifi_interface()?;
        connect_wifi(&interface, &ssid, &password)?;
        thread::sleep(Duration::from_secs(2));
        let connected_ssid = get_current_ssid(&interface)?;
        let ok = connected_ssid.as_deref() == Some(ssid.as_str());
        Ok(WifiConnectResult {
            ok,
            ssid: ssid.clone(),
            message: if ok {
                format!("已恢复到 {ssid}")
            } else {
                "恢复网络失败，请手动切换 WiFi".to_string()
            },
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

// ── Device API proxy commands ──

/// HTTP GET with retries. Uses `lan_http_client` so it stays immune to
/// system HTTP/SOCKS proxy env vars (the device's AP is loopback-adjacent).
fn device_http_get(path: &str, timeout_secs: u64, max_retries: u32) -> Result<String, String> {
    let url = format!("http://{}:{}{}", DEVICE_AP_HOST, DEVICE_AP_PORT, path);
    let client = lan_http_client(Duration::from_secs(timeout_secs))?;

    let mut last_err = String::new();
    for attempt in 0..=max_retries {
        if attempt > 0 {
            thread::sleep(Duration::from_secs(2));
        }
        match client.get(&url).send() {
            Ok(resp) => match resp.text() {
                Ok(body) => return Ok(body),
                Err(e) => last_err = e.to_string(),
            },
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!(
        "无法连接设备（已重试 {max_retries} 次）: {last_err}"
    ))
}

#[tauri::command]
async fn device_get_pairing_state() -> Result<PairingStateResponse, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let body = device_http_get("/pairing/state", 5, 2)?;
        serde_json::from_str(&body).map_err(|e| format!("解析设备响应失败: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn device_get_wifi_scan() -> Result<WifiScanResponse, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let body = device_http_get("/wifi/scan", 5, 2)?;
        serde_json::from_str(&body).map_err(|e| format!("解析 WiFi 扫描结果失败: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn device_apply_config(input: ApplyConfigInput) -> Result<ApplyConfigResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let desktop_id = match &input.desktop_device_id {
            Some(id) if !id.is_empty() => id.clone(),
            _ => get_or_create_desktop_device_id_inner()?,
        };
        let namespace = input
            .mqtt_namespace
            .unwrap_or_else(|| DEFAULT_NAMESPACE.to_string());

        let payload = serde_json::json!({
            "ssid": input.ssid,
            "password": input.password,
            "desktopDeviceId": desktop_id,
            "mqttNamespace": namespace,
        });

        let url = format!(
            "http://{}:{}/pairing/apply-config",
            DEVICE_AP_HOST, DEVICE_AP_PORT
        );
        let client = lan_http_client(Duration::from_secs(10))?;

        let mut last_err = String::new();
        for attempt in 0..=2u32 {
            if attempt > 0 {
                thread::sleep(Duration::from_secs(2));
            }
            match client.post(&url).json(&payload).send() {
                Ok(resp) => match resp.text() {
                    Ok(body) => {
                        return serde_json::from_str(&body)
                            .map_err(|e| format!("解析配置响应失败: {e}"));
                    }
                    Err(e) => last_err = e.to_string(),
                },
                Err(e) => last_err = e.to_string(),
            }
        }
        Err(format!("无法连接设备（已重试 2 次）: {last_err}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn device_poll_pairing_result() -> Result<PairingStateResponse, String> {
    device_get_pairing_state().await
}

// ── Device availability via bridge ──

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct DispatchRemoteCliBindingInput {
    enabled_agents: Vec<String>,
    #[serde(default)]
    initial_sessions: Option<serde_json::Value>,
    #[serde(default)]
    board_device_id: String,
    expected_connection_id: String,
    #[serde(default)]
    expected_boot_id: String,
    #[serde(default)]
    target_device_id: String,
    #[serde(default)]
    target_source: String,
    #[serde(default)]
    previous_source: String,
    #[serde(default)]
    mqtt_namespace: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct DispatchRemoteCliBindingResponse {
    request_id: String,
    device_confirmed: bool,
    profile_saved: bool,
    ok: bool,
    board_device_id: String,
    target_device_id: String,
    target_source: String,
    usb_sent: bool,
    sessions_reset: bool,
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HttpTextResponse {
    status: u16,
    ok: bool,
    body: String,
    diagnostic: generation_diagnostics::Record,
}

// Pure scope admission: an IPC queued on generation A cannot become a fresh
// follow intent merely because the same board reconnects as generation B.
fn follow_connection_generation(
    status: &usb_serial::UsbConnectionStatus, board: &str, expected_connection: &str, expected_boot: &str,
) -> Result<u64, String> {
    let generation = expected_connection.parse::<u64>().ok().filter(|n| *n > 0)
        .ok_or_else(|| "follow connection identity missing; not submitted".to_string())?;
    if !status.connected || status.board_device_id != board
        || status.connection_id != generation.to_string() || status.boot_id != expected_boot
        || (status.runtime.eq_ignore_ascii_case("esp-p4") && expected_boot.is_empty())
    { return Err("follow USB scope changed; not submitted".into()); }
    Ok(generation)
}

// The caller holds only the worker transaction gate. Clone metadata before IO;
// RX/ASR callbacks must still be able to read the current binding during a send.
fn reset_p4_session_binding_after_send(
    binding: &Mutex<P4SessionBinding>, board: &str, source: &str,
    send: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
    let mut next = binding.lock().map_err(|error| error.to_string())?.clone();
    // Explicit recovery may restore the saved Agent after a partial send.
    // The local binding alone cannot prove which Agent the device now has.
    send()?;
    if !p4_session_agent_switch_required(&next, board, source) { return Ok(false); }
    let changed = reset_p4_session_binding_for_agent(&mut next, board, source);
    *binding.lock().map_err(|error| error.to_string())? = next;
    Ok(changed)
}

#[tauri::command]
async fn dispatch_remote_cli_binding(
    input: DispatchRemoteCliBindingInput,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<DispatchRemoteCliBindingResponse, String> {
    let usb_manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _session_gate = p4_session_update_gate().lock().map_err(|_| "session update gate unavailable".to_string())?;
        let namespace = normalize_topic_segment(
            input
                .mqtt_namespace
                .unwrap_or_else(|| DEFAULT_NAMESPACE.to_string()),
            DEFAULT_NAMESPACE,
        );
        let target_device_id = normalize_topic_segment(input.target_device_id, "");
        let target_source_raw = input.target_source;
        let target_source = normalize_agent_id(&target_source_raw)
            .unwrap_or_else(|| normalize_topic_segment(target_source_raw, ""));
        let previous_source_raw = input.previous_source;
        let previous_source = normalize_agent_id(&previous_source_raw)
            .unwrap_or_else(|| normalize_topic_segment(previous_source_raw, ""));
        let requested_board_device_id = normalize_topic_segment(input.board_device_id, "");
        if target_device_id.is_empty() || target_source.is_empty() {
            return Err("缺少目标桌面设备或渠道。".to_string());
        }

        require_detected_follow_target(&target_source)?;

        let usb_status = usb_manager.link_status();
        if !usb_status.connected {
            return Err("切换跟随需要 USB 或蓝牙连接，请连接设备后重试。".to_string());
        }
        let board_device_id = normalize_topic_segment(usb_status.board_device_id.clone(), "");
        if board_device_id.is_empty() {
            return Err("当前 USB 设备身份尚未确认，请稍后重试。".to_string());
        }
        if !requested_board_device_id.is_empty()
            && requested_board_device_id != board_device_id
        {
            return Err(format!(
                "USB 设备已变化：当前连接的是 {board_device_id}，不是目标设备 {requested_board_device_id}。"
            ));
        }

        let connection_generation = follow_connection_generation(
            &usb_status, &board_device_id, &input.expected_connection_id, &input.expected_boot_id)?;

        let initial_sessions = lan_agent::initial_follow_sessions(&target_source, input.initial_sessions.as_ref())?;
        let _switch = require_idle_agent_switch(Some(&board_device_id))?;
        let payload = serde_json::json!({
            "command": "remote_cli_binding.update",
            "enabled": true,
            "targetDeviceId": target_device_id.clone(),
            "targetSource": target_source.clone(),
            "mqttNamespace": namespace.clone(),
            "updatedBy": "pet-manager",
            "tsMs": current_timestamp_ms(),
        });

        let mut intent = follow_transaction::Intent::begin(
            &board_device_id, &usb_status.boot_id, Some(usb_status.connection_id.clone()),
            &target_source, input.enabled_agents)?;
        // Persisting intent may block. Recheck the boot while holding the voice gate.
        follow_connection_generation(&usb_manager.link_status(), &board_device_id,
            &input.expected_connection_id, &input.expected_boot_id)?;
        let mut warning = None;
        if !usb_status.runtime.eq_ignore_ascii_case("esp-p4")
            && !previous_source.is_empty() && previous_source != target_source {
            let disabled_payload = build_disabled_usb_state_payload(&previous_source);
            let disabled_topic = format!("state/{previous_source}");
            if let Err(error) =
                usb_manager.send_follow_change_for_connection(&board_device_id, connection_generation, &disabled_topic, &disabled_payload)
            {
                warning = Some(format!("USB 清理旧渠道失败: {error}"));
            }
        }
        usb_manager
            .send_follow_change_for_connection(
                &board_device_id,
                connection_generation,
                "control/remote-cli-binding",
                &payload,
            )
            .map_err(|error| format!("USB 下发渠道切换失败: {error}"))?;

        let first_state = lan_agent::initial_follow_status(&target_source, initial_sessions.as_ref());
        usb_manager.send_follow_change_for_connection(&board_device_id, connection_generation,
            &format!("state/{target_source}"), &first_state)
            .map_err(|_| "跟随已提交，但新渠道状态尚未确认；请检查连接，不要重复发送。".to_string())?;

        let mut sessions_reset = false;
        if usb_status.runtime.eq_ignore_ascii_case("esp-p4") {
            sessions_reset = reset_p4_session_binding_after_send(
                p4_session_binding(), &board_device_id, &target_source, || {
                    usb_manager.send_session_current_for_connection(
                        &board_device_id, connection_generation,
                        initial_sessions.as_ref().unwrap_or(&serde_json::json!({
                            "sessionId": "auto", "title": "", "index": 0, "count": 0,
                            "sessions": [], "agentId": &target_source, "activeSessionIds": [],
                            "displayEnabled": true, "notice": "",
                        })),
                    ).map_err(|error| format!("USB 清理旧 Agent 会话失败: {error}"))
                },
            )?;
            if sessions_reset {
                if target_source == "antigravity" {
                    let generation = p4_session_binding()
                        .lock()
                        .map_err(|_| "session binding unavailable")?
                        .generation;
                    *antigravity_empty_snapshot().lock().map_err(|_| "session snapshot unavailable")? =
                        Some(AntigravityEmptySnapshot {
                            board: board_device_id.clone(),
                            connection: connection_generation,
                            boot: usb_status.boot_id.clone(),
                            binding_generation: generation,
                        });
                }
                if let Ok(mut audio_binding) = pc_audio_board_binding().lock() {
                    if audio_binding.board_device_id == board_device_id {
                        audio_binding.generation = audio_binding.generation.wrapping_add(1).max(1);
                        audio_binding.active_capture_id = None;
                        audio_binding.active_hold = None;
                    }
                }
            }
        }

        let device_confirmed = intent.finish_usb(&usb_manager, usb_status.runtime.eq_ignore_ascii_case("esp-p4"))?;
        Ok(DispatchRemoteCliBindingResponse {
            request_id: intent.request_id,
            device_confirmed,
            profile_saved: true,
            ok: true,
            board_device_id,
            target_device_id,
            target_source,
            usb_sent: true,
            sessions_reset,
            error: warning,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

// ── Desktop device ID ──

#[tauri::command]
fn get_or_create_desktop_device_id(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<String, String> {
    sync_usb_desktop_device_id(usb_manager.inner())
}

fn get_or_create_desktop_device_id_inner() -> Result<String, String> {
    let config_dir = get_home_dir()?.join(".claw-pet");
    ensure_private_directory(&config_dir)?;
    let id_path = config_dir.join(DESKTOP_DEVICE_ID_FILE_NAME);

    if id_path.exists() {
        let id = fs::read_to_string(&id_path)
            .map_err(|e| e.to_string())?
            .trim()
            .to_string();
        if !id.is_empty() {
            return Ok(id);
        }
    }

    let id = format!("desktop-{}", uuid::Uuid::new_v4());
    write_private_file(&id_path, id.as_bytes())?;
    Ok(id)
}

fn sync_usb_desktop_device_id(
    usb_manager: &usb_serial::UsbSerialManager,
) -> Result<String, String> {
    let id = get_or_create_desktop_device_id_inner()?;
    usb_manager.set_desktop_device_id(&id);
    Ok(id)
}

fn is_preview_board_device_id(board_device_id: &str) -> bool {
    let normalized = board_device_id.trim().to_ascii_lowercase();
    normalized.contains("preview")
        || normalized == "board-ethernet-preview-001"
        || normalized == "board-preview-001"
}

// ── Device binding persistence ──

fn upsert_device_binding(bindings: &mut Vec<DeviceBinding>, binding: DeviceBinding) {
    // Drop legacy mock/preview bindings whenever a stable board id is saved.
    if !is_preview_board_device_id(&binding.board_device_id) {
        bindings.retain(|item| !is_preview_board_device_id(&item.board_device_id));
    }

    // App.jsx treats the last binding as the most recently active device.
    // Move an existing binding to the end as well as replacing its contents.
    bindings.retain(|item| item.board_device_id != binding.board_device_id);
    bindings.push(binding);
}

fn device_bindings_path() -> Result<PathBuf, String> {
    Ok(get_home_dir()?.join(".claw-pet").join(DEVICE_BINDINGS_FILE_NAME))
}

#[tauri::command]
fn save_device_binding(binding: DeviceBinding, automatic: Option<bool>,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<Vec<DeviceBinding>, String> {
    let board = binding.board_device_id.clone();
    let (bindings, restored) = save_binding_record(binding, automatic.unwrap_or(false))?;
    if restored && usb_manager.status().board_device_id == board {
        program_autostart::native::connected(usb_manager.inner());
        let _ = forward_current_state_after_usb_connect(usb_manager.inner());
    }
    Ok(bindings)
}

fn save_binding_record(binding: DeviceBinding, automatic: bool) -> Result<(Vec<DeviceBinding>, bool), String> {
    let _writer = device_bindings::WRITERS.lock().map_err(|_| "设备绑定更新不可用")?;
    let bindings_path = device_bindings_path()?;
    let mut file = device_bindings::BindingFile::read(&bindings_path)?;
    let desktop_device_id = binding.desktop_device_id.clone();
    let restored = file.save(binding, automatic)?;

    // Auto-create bridge profile if it doesn't exist, so ensure_bridge_runtime
    // can start the bridge without manual setup.
    let _profile_gate = bridge_profile_write_gate().lock().map_err(|_| "profile update unavailable".to_string())?;
    let config_path = get_bridge_profile_path()?;
    let mut profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    if profile.desktop_device_id.trim().is_empty() {
        // First-run Agent scanning can save a selection before the first USB binding.
        profile.desktop_device_id = desktop_device_id;
        profile.version = 1;
        profile.updated_at = current_timestamp_ms();
        profile = apply_bridge_profile_defaults(normalize_bridge_profile(profile));
        device_bindings::write_json(&config_path, &profile)?;
    }

    file.commit(&bindings_path)?;
    Ok((file.bindings, restored))
}

fn persist_connected_usb_binding(port_name: &str, board_device_id: &str) -> Result<(), String> {
    let board_device_id = board_device_id.trim();
    if board_device_id.is_empty() {
        return Err("USB handshake did not provide a board device id".to_string());
    }
    let desktop_device_id = get_or_create_desktop_device_id_inner()?;
    save_binding_record(DeviceBinding {
        board_device_id: board_device_id.to_string(),
        desktop_device_id,
        wifi_ssid: format!("USB({})", port_name.trim()),
        bound_at: current_timestamp_ms(),
    }, true)?;
    Ok(())
}

fn notify_usb_board_disconnected(emitter: &tauri::AppHandle, disconnected_board_id: &str) {
    let should_disable = pc_audio_board_binding().lock().is_ok_and(|binding| {
        !binding.board_device_id.is_empty()
            && (disconnected_board_id.is_empty()
                || binding.board_device_id == disconnected_board_id)
    });
    if should_disable {
        if let Ok(mut capture) = pc_audio_capture().lock() {
            let _ = capture.configure(false, usb_audio::DEFAULT_PCM_RELAY_PORT);
        }
        if let Ok(mut binding) = pc_audio_board_binding().lock() {
            binding.generation = binding.generation.wrapping_add(1).max(1);
            binding.board_device_id.clear();
            binding.active_capture_id = None;
            binding.active_hold = None;
        }
    }
    let _ = emitter.emit("usb-disconnected", ());
}

#[tauri::command]
async fn remove_device_binding(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
) -> Result<Vec<DeviceBinding>, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        remove_device_binding_blocking(&manager, board_device_id, expected_connection_id, expected_boot_id)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn remove_device_binding_blocking(
    manager: &usb_serial::UsbSerialManager,
    board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
) -> Result<Vec<DeviceBinding>, String> {
    let board = board_device_id.trim();
    if board.is_empty() { return Err("设备身份为空".into()); }
    let _writer = device_bindings::WRITERS.lock().map_err(|_| "设备绑定更新不可用")?;
    let bindings_path = device_bindings_path()?;
    let mut file = device_bindings::BindingFile::read(&bindings_path)?;
    // The writer queue may have waited behind discovery for a different board.
    // Empty expected IDs mean an explicitly confirmed offline binding.
    let link = manager.link_status();
    let matches = if expected_connection_id.is_empty() {
        !link.connected && expected_boot_id.is_empty()
    } else {
        link.connected && link.transport == "usb" && link.board_device_id == board
            && link.connection_id == expected_connection_id && link.boot_id == expected_boot_id
    };
    if !matches { return Err("确认期间设备连接已改变，未解绑。请核对设备后重试。".into()); }
    file.forget(board);
    file.commit(&bindings_path)?;
    voice_engine::forget(board);
    program_autostart::native::unbound(board);
    if !file.bindings.iter().any(|item| !is_preview_board_device_id(&item.board_device_id)) {
        let _ = clear_bridge_profile_blocking();
    }
    Ok(file.bindings)
}

/// Resolve the local LAN IP that the OS would use to reach the given peer.
///
/// Uses the well-known UDP-connect trick: opening a UDP socket and "connecting"
/// it to a remote address forces the kernel to pick a source IP, but no packets
/// are actually sent. Falls back to a public-DNS dummy peer when no peer hint
/// is provided so we still get a routable interface IP rather than 127.0.0.1.
fn detect_local_outgoing_ip(peer_hint: Option<&str>) -> Option<String> {
    let probes: [&str; 3] = [
        peer_hint.unwrap_or("8.8.8.8:53"),
        "8.8.8.8:53",
        "223.5.5.5:53",
    ];
    for probe in probes.iter() {
        let target = if probe.contains(':') {
            (*probe).to_string()
        } else {
            format!("{}:53", probe)
        };
        if let Some(ip) = local_ipv4_for_route(&target) {
            return Some(ip);
        }
    }
    None
}

fn local_ipv4_for_route(target: impl std::net::ToSocketAddrs) -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect(target).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

fn resolve_audio_bridge_pc_ip(
    action: &str,
    pc_ip: Option<String>,
    requires_lan_fields: bool,
) -> Result<Option<String>, String> {
    if action != "start" || !requires_lan_fields {
        return Ok(None);
    }
    pc_ip
        .filter(|value| !value.trim().is_empty())
        .or_else(|| detect_local_outgoing_ip(None))
        .map(Some)
        .ok_or_else(|| "无法自动获取本机 LAN IP, 请显式传 pcIp".to_string())
}

fn normalize_voice_button(input: Option<String>) -> Result<String, String> {
    let value = input.unwrap_or_else(|| "encoder_button.hold".to_string());
    let normalized = value.trim().replace('-', "_").to_lowercase();
    match normalized.as_str() {
        "" => Ok("encoder_button.hold".to_string()),
        "encoder_button"
        | "encoder_button.hold"
        | "rotary_button"
        | "rotary_button.hold"
        | "knob_button.hold" => Ok("encoder_button.hold".to_string()),
        "sw1" | "sw1.hold" | "button.sw1.hold" => Ok("sw1.hold".to_string()),
        "sw2" | "sw2.hold" | "button.sw2.hold" => Ok("sw2.hold".to_string()),
        "sw3" | "sw3.hold" | "button.sw3.hold" => Ok("sw3.hold".to_string()),
        _ => Err(format!(
            "invalid voiceButton '{value}', expected encoder_button.hold or sw1/sw2/sw3.hold"
        )),
    }
}

#[tauri::command]
#[allow(non_snake_case, clippy::too_many_arguments)]
async fn audio_bridge_signal(
    boardDeviceId: String,
    action: String,
    pcIp: Option<String>,
    pcPort: Option<u16>,
    listenPort: Option<u16>,
    captureDev: Option<String>,
    playDev: Option<String>,
    voiceButton: Option<String>,
    expectedConnectionId: Option<String>,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        // P4 uses the same identity-bound voice engine for USB and Wi-Fi.
        // This compatibility command only controls the older PC relay.
        if manager.status().runtime == "esp-p4" {
            return Err("请通过设备语音设置核对当前按键和 Agent。".into());
        }
        audio_bridge_signal_blocking(
            boardDeviceId, action, pcIp, pcPort, listenPort, captureDev, playDev,
            voiceButton, expectedConnectionId, None, manager,
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

#[allow(non_snake_case, clippy::too_many_arguments)]
fn audio_bridge_signal_blocking(
    boardDeviceId: String,
    action: String,
    pcIp: Option<String>,
    pcPort: Option<u16>,
    listenPort: Option<u16>,
    captureDev: Option<String>,
    playDev: Option<String>,
    voiceButton: Option<String>,
    expectedConnectionId: Option<String>,
    expected_boot: Option<&str>,
    usb_manager: usb_serial::UsbSerialManager,
) -> Result<serde_json::Value, String> {
    let action = action.trim().to_lowercase();
    if action != "start" && action != "stop" {
        return Err(format!("invalid action '{action}', expected start|stop"));
    }
    let voice_button = normalize_voice_button(voiceButton)?;
    let pcm_relay_port = pcPort.unwrap_or(usb_audio::DEFAULT_PCM_RELAY_PORT);
    if pcm_relay_port == 0 {
        return Err("pcPort must be between 1 and 65535".to_string());
    }
    let usb_status = usb_manager.status();
    if expectedConnectionId.as_ref().is_some_and(|expected|
        expected.is_empty() || *expected != usb_status.connection_id)
    {
        return Err("设备连接已变化，未提交旧连接的麦克风配置。".into());
    }
    let connection_generation = usb_status.connection_id.parse::<u64>()
        .ok().filter(|generation| *generation != 0)
        .ok_or("设备尚未完成连接确认，未提交麦克风配置。")?;
    let p4_usb_connected =
        usb_status.connected && usb_status.runtime.eq_ignore_ascii_case("esp-p4");
    if p4_usb_connected != expected_boot.is_some()
        || expected_boot.is_some_and(|boot| boot.is_empty() || boot != usb_status.boot_id)
        || expectedConnectionId.is_none() {
        return Err("设备启动身份已变化，未提交麦克风配置。".into());
    }
    if !p4_usb_connected && action == "start" {
        voice_engine::allow_legacy_start(false)?;
        if !voice_engine::is_legacy(&usb_status.runtime) || usb_status.transport == "ble"
            || session_lease::bound_agent(&boardDeviceId).is_none() {
            return Err("旧版语音通道需要已绑定的 USB 设备和当前 Agent。".into());
        }
    }

    // Build the JSON object consumed by the USB-connected board runtime.
    let mut obj = serde_json::Map::new();
    obj.insert(
        "type".to_string(),
        serde_json::Value::String("audio_bridge".to_string()),
    );
    obj.insert(
        "action".to_string(),
        serde_json::Value::String(action.clone()),
    );

    if action == "start" {
        let resolved_ip = resolve_audio_bridge_pc_ip(&action, pcIp.clone(), !p4_usb_connected)?;
        if let Some(resolved_ip) = resolved_ip {
            obj.insert("pc_ip".to_string(), serde_json::Value::String(resolved_ip));
        }
        obj.insert(
            "pc_port".to_string(),
            serde_json::Value::Number(pcm_relay_port.into()),
        );
        if !p4_usb_connected {
            obj.insert(
                "listen_port".to_string(),
                serde_json::Value::Number(listenPort.unwrap_or(50002).into()),
            );
            if let Some(dev) = captureDev.filter(|s| !s.is_empty()) {
                obj.insert("capture_dev".to_string(), serde_json::Value::String(dev));
            }
            if let Some(dev) = playDev.filter(|s| !s.is_empty()) {
                obj.insert("play_dev".to_string(), serde_json::Value::String(dev));
            }
        }
        obj.insert(
            "voice_button".to_string(),
            serde_json::Value::String(voice_button),
        );
    }

    let command_payload = serde_json::Value::Object(obj.clone());
    let mut usb_sent = false;
    let mut usb_error: Option<String> = None;
    if !usb_status.connected || usb_status.board_device_id != boardDeviceId {
        return Err("目标 USB 设备未连接，未提交麦克风配置。".into());
    }
    // Own the receive transition before the one control write. A begin frame
    // cannot overtake relay preparation, and an identical re-arm preserves
    // its current capture instead of discarding the PCM stream.
    let mut relay = usb_audio_relay().lock()
        .map_err(|error| format!("USB audio relay lock failed: {error}"))?;
    let usb_audio_relay_status = if p4_usb_connected {
        relay.configure_scoped(action == "start", pcm_relay_port, false,
            &boardDeviceId, &usb_status.connection_id, &usb_status.boot_id)
    } else {
        relay.configure(action == "start", pcm_relay_port, true)
    };
    if usb_audio_relay_status["ok"] != true {
        return Err(usb_audio_relay_status["error"].as_str()
            .unwrap_or("麦克风接收通道未准备完成").to_string());
    }
    match usb_manager.send_audio_bridge_command_for_connection(
        &boardDeviceId, connection_generation, &command_payload)
    {
        Ok(()) => usb_sent = true,
        Err(error) => usb_error = Some(error),
    }
    let mut terminated_capture = usb_audio_relay_status["terminatedCapture"].clone();
    if !usb_sent {
        let stopped = if p4_usb_connected {
            relay.configure_scoped(false, pcm_relay_port, false,
                &boardDeviceId, &usb_status.connection_id, &usb_status.boot_id)
        } else {
            relay.configure(false, pcm_relay_port, true)
        };
        if terminated_capture.is_null() { terminated_capture = stopped["terminatedCapture"].clone(); }
    }
    drop(relay);
    if !terminated_capture.is_null() {
        let active = incoming_voice_capture();
        if let Some(active) = active.filter(|active|
            terminated_capture["captureId"].as_str() == Some(active.capture_id.as_str()))
        {
            cancel_device_voice_context(&active, if action == "stop" {
                "device microphone listening explicitly stopped"
            } else { "device microphone transport changed or control write failed" });
        }
    }
    let mut pc_audio_capture_status = serde_json::Value::Null;
    if (action == "stop" || usb_sent) && usb_audio_relay_status["idempotent"] != true {
        match pc_audio_capture().lock() {
            Ok(mut capture) => {
                let pc_microphone_enabled = action == "start" && !p4_usb_connected;
                pc_audio_capture_status = capture.configure(pc_microphone_enabled, pcm_relay_port);
                if let Ok(mut binding) = pc_audio_board_binding().lock() {
                    binding.generation = binding.generation.wrapping_add(1).max(1);
                    binding.active_capture_id = None;
                    binding.active_hold = None;
                    binding.board_device_id.clear();
                }
            }
            Err(error) => {
                usb_error = Some(format!("PC microphone fallback lock failed: {error}"));
            }
        }
    }

    if !usb_sent {
        return Err(usb_error
            .unwrap_or_else(|| "USB 未连接，无法向 ESP32-P4 下发板端音频命令。".to_string()));
    }

    Ok(serde_json::json!({
        "ok": true,
        "boardDeviceId": boardDeviceId,
        "sent": serde_json::Value::Object(obj),
        "usbSent": usb_sent,
        "usbError": usb_error,
        "usbAudioRelay": usb_audio_relay_status,
        "pcAudioCapture": pc_audio_capture_status,
    }))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ButtonConfigBinding {
    event: String,
    action: String,
    value: Option<String>,
}

fn is_allowed_button_config_event(event: &str) -> bool {
    matches!(
        event,
        "button.encoder.short_press"
            | "button.encoder.long_press"
            | "knob.rotate_cw / knob.rotate_ccw"
            | "screen.region.tap"
            | "screen.region.long_press"
            | "button.sw1.short_press"
            | "button.sw1.double_press"
            | "button.sw1.long_press"
            | "button.sw1.hold"
            | "button.sw2.short_press"
            | "button.sw2.double_press"
            | "button.sw2.long_press"
            | "button.sw2.hold"
            | "button.sw3.short_press"
            | "button.sw3.double_press"
            | "button.sw3.long_press"
            | "button.sw3.hold"
            | "button.encoder.hold"
            | "knob.rotate_cw"
            | "knob.rotate_ccw"
            | "joystick.up"
            | "joystick.down"
    )
}

fn is_allowed_button_config_action(action: &str) -> bool {
    matches!(
        action,
        "voice_ptt"
            | "voice_key_forward"
            | realtime_chat::ACTION_ID
            | "system_page"
            | "system_settings"
            | "system_reset"
            | "volume_adjust"
            | "agent_enter"
            | "agent_prompt"
            | "session_next"
            | "nav_left" | "nav_right"
            | "session_previous"
            | "session_clear"
            | "dsh_interrupt"
            | "miniapp_screen_tap"
            | "miniapp_screen_long_press"
            | "component_center"
            | "miniapp_action"
            | "page_toggle"
            | "page_enter"
            | "page_back"
            | "page_main"
            | "page_app"
            | "disabled"
    )
}

#[tauri::command]
async fn set_p4_session_binding(
    input: SetP4SessionBindingInput,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<P4SessionBinding, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || set_p4_session_binding_blocking(input, manager))
        .await
        .map_err(|error| error.to_string())?
}

fn set_p4_session_binding_blocking(
    input: SetP4SessionBindingInput,
    usb_manager: usb_serial::UsbSerialManager,
) -> Result<P4SessionBinding, String> {
    let _session_gate = p4_session_update_gate().lock().map_err(|_| "session update gate unavailable".to_string())?;
    if !agent_session_feed::renderer_present() { return Err("管理窗口已关闭，请刷新会话".into()); }
    if read_bridge_profile(&get_bridge_profile_path()?)?.is_some_and(|p| p.pending_follow.is_some()) {
        return Err(follow_transaction::PENDING.into());
    }
    let board_device_id = input.board_device_id.trim().to_string();
    let agent_id = normalize_agent_id(&input.agent_id)
        .ok_or_else(|| "请选择一个受支持的 Agent".to_string())?;
    // A queued card selection from the previous Agent must not mask the
    // current transcript bubble when entering the cardless channel.
    let raw_session_id = if agent_id == "antigravity" {
        ""
    } else {
        input.session_id.trim()
    };
    let session_id = if raw_session_id.is_empty() || raw_session_id.eq_ignore_ascii_case("auto") {
        String::new()
    } else {
        if board_device_id.is_empty() {
            return Err("请选择已连接的 P4 设备后再绑定会话".to_string());
        }
        if raw_session_id.len() > 512 {
            return Err("会话 ID 过长".to_string());
        }
        raw_session_id.to_string()
    };
    let session_title = input.session_title.trim();
    if session_title.len() > 1024 {
        return Err("会话名称过长".to_string());
    }
    let device_title = input
        .device_title
        .as_deref()
        .unwrap_or(session_title)
        .trim()
        .to_string();
    if device_title.len() > 1024 {
        return Err("设备会话名称过长".to_string());
    }
    let session_cwd = input.session_cwd.trim();
    if session_cwd.len() > 2048 {
        return Err("会话工作目录过长".to_string());
    }
    let notice = input.notice.trim();
    if notice.len() > 256 {
        return Err("会话切换提示过长".to_string());
    }
    let session_count = input.session_count;
    let session_index = if session_count > 0 {
        input.session_index.min(session_count)
    } else {
        0
    };
    if input.sessions.len() > 8 {
        return Err("设备会话队列最多支持 8 项".to_string());
    }
    if input.active_session_ids.len() > 8 {
        return Err("设备活跃会话 ID 最多支持 8 项".to_string());
    }
    let mut active_session_ids = Vec::with_capacity(input.active_session_ids.len());
    for session_id in &input.active_session_ids {
        let session_id = session_id.trim();
        if session_id.is_empty() || session_id.len() > 128 {
            return Err("设备活跃会话 ID 无效".to_string());
        }
        active_session_ids.push(session_id.to_string());
    }
    let session_title_unique = input.session_title_unique
        && p4_session_target_is_unique(session_title, session_cwd, &input.sessions);
    let mut device_sessions = Vec::with_capacity(input.sessions.len());
    for session in &input.sessions {
        let id = session.id.trim();
        let title = session.title.trim();
        let cwd = session.cwd.trim();
        let content = session.content.trim();
        let state = session.state.trim().to_ascii_lowercase();
        if id.is_empty() || id.len() > 512 {
            return Err("设备会话 ID 无效".to_string());
        }
        if title.len() > 1024 {
            return Err("设备会话名称过长".to_string());
        }
        if cwd.len() > 2048 {
            return Err("设备会话工作目录过长".to_string());
        }
        if content.len() > 2048 {
            return Err("设备会话进展内容过长".to_string());
        }
        if state.len() > 32 {
            return Err("设备会话状态过长".to_string());
        }
        validate_p4_session_transition_metadata(
            &state,
            session.transition_revision,
            session.terminal_remaining_ms,
        )?;
        device_sessions.push(serde_json::json!({
            "id": id,
            "title": title,
            "content": content,
            "state": if state.is_empty() { "idle" } else { state.as_str() },
            "transitionRevision": session.transition_revision,
            "terminalRemainingMs": session.terminal_remaining_ms,
        }));
    }

    // Validate authoritative native follow ownership BEFORE any UI navigation
    // or PC voice-target changes. The same generation also owns the wire write.
    let connection_id = usb_manager.check_session_follow_target(
        &board_device_id, &agent_id, &input.expected_connection_id, &input.expected_boot_id)?;
    let mut binding = p4_session_binding()
        .lock()
        .map_err(|error| error.to_string())?.clone();
    if should_preserve_exact_auto_binding(
        &binding,
        &board_device_id,
        &agent_id,
        &session_id,
        input.auto_follow,
    ) {
        return Ok(binding.clone());
    }
    let target_changed = binding.board_device_id != board_device_id
        || binding.agent_id != agent_id
        || binding.session_id != session_id
        || binding.auto_follow != input.auto_follow
        || binding.session_title != session_title
        || binding.session_cwd != session_cwd
        || binding.session_title_unique != session_title_unique;
    if target_changed {
        binding.generation = binding.generation.wrapping_add(1).max(1);
    }
    binding.board_device_id = board_device_id.clone();
    binding.agent_id = agent_id;
    binding.session_id = session_id;
    binding.auto_follow = input.auto_follow;
    binding.session_title = session_title.to_string();
    binding.session_cwd = session_cwd.to_string();
    binding.session_title_unique = session_title_unique;
    let navigation_requested =
        should_locate_desktop_session(input.locate_desktop, &binding.agent_id);
    if target_changed || navigation_requested {
        binding.desktop_location = if navigation_requested {
            "pending"
        } else if agent_uses_visible_composer(&binding.agent_id) {
            "not_requested"
        } else {
            "not_applicable"
        }
        .to_string();
        binding.desktop_location_error.clear();
    }

    let navigation_agent = binding.agent_id.clone();
    let navigation_id = binding.session_id.clone();
    let navigation_title = binding.session_title.clone();
    let navigation_cwd = binding.session_cwd.clone();
    #[cfg(not(target_os = "macos"))]
    let navigation_title_unique = binding.session_title_unique;

    if navigation_requested {
        let navigation_is_claude = navigation_agent == "claude-code";
        #[cfg(target_os = "macos")]
        let navigation_result = if navigation_id.is_empty() {
            Err("当前会话没有可定位的 session ID".to_string())
        } else if navigation_is_claude {
            codex_composer::CodexComposerBridge::focus_claude_session(
                &navigation_id,
                &navigation_title,
                &navigation_cwd,
            )
        } else {
            codex_composer::CodexComposerBridge::focus_session(
                &navigation_id,
                &navigation_title,
                &navigation_cwd,
            )
        };
        #[cfg(not(target_os = "macos"))]
        let navigation_result = if navigation_title.is_empty() {
            Err("当前会话没有可定位的标题".to_string())
        } else if !navigation_is_claude && !navigation_title_unique {
            Err("当前 ChatGPT（Codex）会话标题不唯一，已停止自动定位".to_string())
        } else if navigation_is_claude {
            codex_composer::CodexComposerBridge::focus_claude_session(
                &navigation_id,
                &navigation_title,
                &navigation_cwd,
            )
        } else {
            codex_composer::CodexComposerBridge::focus_session(
                &navigation_id,
                &navigation_title,
                &navigation_cwd,
            )
        };
        match navigation_result {
            Ok(()) => {
                binding.desktop_location = "located".to_string();
                binding.desktop_location_error.clear();
            }
            Err(error) => {
                eprintln!("[p4-session] desktop location failed: {error}");
                binding.desktop_location = "failed".to_string();
                binding.desktop_location_error = error;
            }
        }
    }
    let result = binding;

    let status = usb_manager.link_status();
    if !status.connected || status.board_device_id != board_device_id || status.connection_id != connection_id.to_string() {
        return Err("USB session scope changed; binding not committed".into());
    }
    // The firmware resets the bubble on an empty queue. Deduplicate only
    // the cardless Antigravity refresh after the first successful send.
    let empty_snapshot = (result.agent_id == "antigravity"
        && result.session_id.is_empty()
        && device_sessions.is_empty()
        && notice.is_empty())
        .then(|| AntigravityEmptySnapshot {
            board: board_device_id.clone(),
            connection: connection_id,
            boot: status.boot_id.clone(),
            binding_generation: result.generation,
        });
    let already_sent_empty = empty_snapshot.is_some()
        && antigravity_empty_snapshot().lock().map_err(|_| "session snapshot unavailable")?.as_ref()
            == empty_snapshot.as_ref();
    if !already_sent_empty {
        let displayed_session_id = if result.session_id.is_empty() {
            "auto"
        } else {
            result.session_id.as_str()
        };
        let device_notice = if notice.is_empty() || !navigation_requested {
            notice.to_string()
        } else if result.desktop_location == "located" {
            "已切换并定位会话".to_string()
        } else {
            "会话已切换，客户端定位失败".to_string()
        };
        let device_snapshot = serde_json::json!({
                "sessionId": displayed_session_id,
                "title": device_title,
                "index": session_index,
                "count": session_count,
                "sessions": device_sessions,
                "agentId": &result.agent_id,
                "activeSessionIds": active_session_ids,
                "displayEnabled": input.display_enabled,
                "notice": device_notice,
                "desktopLocation": &result.desktop_location,
                "desktopLocationError": &result.desktop_location_error,
            });
        usb_manager.send_session_current_for_connection(&board_device_id, connection_id, &device_snapshot)?;
        session_lease::remember(&board_device_id, &input.expected_boot_id, Some(connection_id),
            &input.stream_id, input.cursor, &device_snapshot, input.background_display, input.cleared_at, input.selected_at);
        if result.agent_id == "antigravity" {
            *antigravity_empty_snapshot().lock().map_err(|_| "session snapshot unavailable")? = empty_snapshot;
        }
    }

    *p4_session_binding().lock().map_err(|error| error.to_string())? = result.clone();
    // A changed target must not let an already-recorded PC microphone capture
    // inject into the previously selected session.
    if target_changed {
        agent_session_feed::bridge_changes::binding_changed();
        if let Ok(mut audio_binding) = pc_audio_board_binding().lock() {
            if !board_device_id.is_empty() && audio_binding.board_device_id == board_device_id {
                audio_binding.generation = audio_binding.generation.wrapping_add(1).max(1);
                audio_binding.active_capture_id = None;
                audio_binding.active_hold = None;
            }
        }
    }

    Ok(result)
}

fn send_button_config_and_wait_for_ack(
    usb_manager: &usb_serial::UsbSerialManager,
    expected_board_device_id: &str,
    expected_connection_id: Option<u64>,
    topic: &str,
    request_id: &str,
    command_payload: &serde_json::Value,
    fallback_binding_count: usize,
) -> Result<(serde_json::Value, u64), String> {
    eprintln!(
        "[button-config] sending topic={} requestId={}",
        topic, request_id
    );
    let ack_receiver = register_button_config_ack_waiter(request_id)?;
    let send = match expected_connection_id {
        Some(generation) => usb_manager.send_button_config_to_generation(expected_board_device_id, generation, command_payload),
        None => usb_manager.send_to_board(expected_board_device_id, topic, command_payload),
    };
    if let Err(error) = send {
        remove_button_config_ack_waiter(request_id);
        return Err(format!("USB OTA 下发按钮配置失败: {error}"));
    }

    let ack_payload =
        match ack_receiver.recv_timeout(Duration::from_secs(BUTTON_CONFIG_ACK_TIMEOUT_SECS)) {
            Ok(payload) => payload,
            Err(_) => {
                remove_button_config_ack_waiter(request_id);
                eprintln!("[button-config] ack timeout requestId={}", request_id);
                return Err(BUTTON_CONFIG_ACK_TIMEOUT_MESSAGE.to_string());
            }
        };

    if ack_payload.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return Err(ack_payload
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("板端写入按钮配置失败")
            .to_string());
    }
    let binding_count = ack_payload
        .get("bindingCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(fallback_binding_count as u64);
    Ok((ack_payload, binding_count))
}

fn valid_bluetooth_shortcut_chord(value: &str) -> bool {
    hotkeys::valid_safe_hid_voice_chord(value)
}

fn normalize_button_config_bindings(
    bindings: Vec<ButtonConfigBinding>, supports_bluetooth_chords: bool,
) -> Result<Vec<serde_json::Value>, String> {
    let mut normalized_bindings = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let event = binding.event.trim();
        let action = binding.action.trim();
        if !is_allowed_button_config_event(event) {
            return Err(format!("invalid button event '{event}'"));
        }
        if !is_allowed_button_config_action(action) {
            return Err(format!("invalid button action '{action}'"));
        }
        let value = binding.value.as_deref().unwrap_or("").trim();
        if action == "voice_key_forward" && (!event.starts_with("button.") || event.ends_with(".hold")
            || !(matches!(value, "win-ctrl" | "win-h" | "mac-ctrl-alt-d")
                || (supports_bluetooth_chords
                    && valid_bluetooth_shortcut_chord(value)))) {
            return Err("请选择支持的电脑语音快捷键与实体按键手势".into());
        }
        if value.len() >= 160 {
            return Err("button action value exceeds 159 UTF-8 bytes".to_string());
        }
        normalized_bindings.push(serde_json::json!({
            "event": event,
            "action": action,
            "value": value,
        }));
    }
    Ok(normalized_bindings)
}

#[tauri::command]
#[allow(non_snake_case)]
async fn button_config_signal(
    _app_handle: tauri::AppHandle,
    boardDeviceId: String,
    bindings: Vec<ButtonConfigBinding>,
    requestId: Option<String>,
    voiceButton: Option<String>,
    voiceEnabled: Option<bool>,
    expectedConnectionId: Option<String>,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<serde_json::Value, String> {
    let usb_status = usb_manager.link_status();
    if !usb_status.connected {
        return Err("设备未连接,无法下发按钮配置".to_string());
    }
    if bindings.is_empty() {
        return Err("按钮配置为空,无法下发".to_string());
    }
    let voice_button = normalize_voice_button(voiceButton)?;
    let command_topic = if usb_status.runtime.eq_ignore_ascii_case("esp-p4") {
        "input/config"
    } else {
        "control/command"
    };
    let expected_generation = expectedConnectionId.map(|connection| {
        if command_topic != "input/config" || connection != usb_status.connection_id
            || boardDeviceId != usb_status.board_device_id
        {
            return Err("USB 连接已变化，请重新读取设备按键配置".to_owned());
        }
        connection.parse::<u64>().ok().filter(|id| *id != 0)
            .ok_or_else(|| "无法确认设备连接".to_owned())
    }).transpose()?;
    let normalized_bindings = normalize_button_config_bindings(
        bindings,
        usb_status.capabilities["bluetoothShortcutKeys"] == "hid-usage-v1"
            || usb_status.capabilities["nativeUsbHidChords"] == "hid-usage-v1",
    )?;
    let request_id = requestId
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("button-config-{}", current_timestamp_ms()));

    let command_payload = serde_json::json!({
        "type": "button_config",
        "version": 1,
        "request_id": request_id.clone(),
        "requestId": request_id.clone(),
        "voice_button": voice_button,
        "voice_enabled": voiceEnabled.unwrap_or(false),
        "bindings": normalized_bindings,
    });

    let manager = usb_manager.inner().clone();
    let wait_board_device_id = boardDeviceId.clone();
    let wait_request_id = request_id.clone();
    let wait_command_payload = command_payload.clone();
    let fallback_binding_count = normalized_bindings.len();
    let (ack_payload, binding_count) = tauri::async_runtime::spawn_blocking(move || {
        manager.with_asset_transfer_guard(|| {
            match send_button_config_and_wait_for_ack(
                &manager,
                &wait_board_device_id,
                expected_generation,
                command_topic,
                &wait_request_id,
                &wait_command_payload,
                fallback_binding_count,
            ) {
                Ok(result) => Ok(result),
                Err(error) if error == BUTTON_CONFIG_ACK_TIMEOUT_MESSAGE => {
                    Err(format!("{error}；结果未确认，未自动重发或重连，请先读取设备配置核对。"))
                }
                Err(error) => Err(error),
            }
        })
    })
    .await
    .map_err(|error| error.to_string())??;

    if command_topic == "input/config" {
        voice_engine::buttons_changed();
    }
    Ok(serde_json::json!({
        "ok": true,
        "boardDeviceId": boardDeviceId,
        "requestId": request_id,
        "sent": command_payload,
        "usbSent": true,
        "bindingCount": binding_count,
        "message": ack_payload.get("message").cloned().unwrap_or_else(|| serde_json::json!("button config written")),
        "ack": ack_payload,
    }))
}

#[tauri::command]
fn load_device_bindings() -> Result<Vec<DeviceBinding>, String> {
    let bindings_path = get_home_dir()?
        .join(".claw-pet")
        .join(DEVICE_BINDINGS_FILE_NAME);
    let bindings = load_device_bindings_inner(&bindings_path)?;
    Ok(bindings
        .into_iter()
        .filter(|item| !is_preview_board_device_id(&item.board_device_id))
        .collect())
}

fn load_device_bindings_inner(path: &Path) -> Result<Vec<DeviceBinding>, String> {
    Ok(device_bindings::BindingFile::read(path)?.bindings)
}

// ── WiFi helper functions (cross-platform) ──

struct WifiConnectAttemptOutcome {
    success: bool,
    retryable: bool,
    error: String,
}

impl WifiConnectAttemptOutcome {
    fn success() -> Self {
        Self {
            success: true,
            retryable: false,
            error: String::new(),
        }
    }

    fn failure(retryable: bool, error: String) -> Self {
        Self {
            success: false,
            retryable,
            error,
        }
    }
}

fn run_wifi_connect_with_retry<F>(max_attempts: usize, mut attempt_once: F) -> Result<(), String>
where
    F: FnMut(usize) -> Result<WifiConnectAttemptOutcome, String>,
{
    let mut last_err = "WiFi 连接失败".to_string();
    for attempt in 0..max_attempts {
        if attempt > 0 {
            thread::sleep(Duration::from_secs(2 + attempt as u64));
        }

        let outcome = attempt_once(attempt)?;
        if outcome.success {
            return Ok(());
        }

        if !outcome.error.trim().is_empty() {
            last_err = outcome.error;
        }
        if !outcome.retryable {
            return Err(last_err);
        }
    }

    Err(format!(
        "{last_err}\n(已重试 {max_attempts} 次，请确认设备已开机并进入配网模式)"
    ))
}

#[cfg(target_os = "macos")]
fn detect_wifi_interface() -> Result<String, String> {
    let output = command_for_host("networksetup")
        .arg("-listallhardwareports")
        .output()
        .map_err(|e| format!("执行 networksetup 失败: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut found_wifi = false;
    for line in stdout.lines() {
        if line.contains("Wi-Fi") || line.contains("AirPort") {
            found_wifi = true;
            continue;
        }
        if found_wifi && line.starts_with("Device:") {
            return Ok(line.trim_start_matches("Device:").trim().to_string());
        }
    }
    Err("未找到 Wi-Fi 网络接口".to_string())
}

#[cfg(target_os = "windows")]
fn parse_line_value_after_colon(line: &str) -> Option<String> {
    line.split_once(':')
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(target_os = "windows")]
fn detect_wifi_interface() -> Result<String, String> {
    let output = command_for_host("netsh")
        .args(["wlan", "show", "interfaces"])
        .output()
        .map_err(|e| format!("执行 netsh 失败: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let trimmed = line.trim();
        // Match both English "Name" and Chinese "名称"
        if trimmed.starts_with("Name") || trimmed.starts_with("名称") {
            if let Some(name) = parse_line_value_after_colon(trimmed) {
                return Ok(name);
            }
        }
    }
    Err("未找到 Wi-Fi 网络接口".to_string())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn detect_wifi_interface() -> Result<String, String> {
    Ok("wlan0".to_string())
}

#[cfg(target_os = "macos")]
fn get_current_ssid(interface: &str) -> Result<Option<String>, String> {
    let output = command_for_host("networksetup")
        .args(["-getairportnetwork", interface])
        .output()
        .map_err(|e| format!("获取当前 WiFi 失败: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let text = stdout.trim();
    if text.contains("not associated") || text.contains("未关联") || text.is_empty() {
        return Ok(None);
    }
    if let Some(pos) = text.rfind(": ") {
        let ssid = text[pos + 2..].trim();
        if !ssid.is_empty() {
            return Ok(Some(ssid.to_string()));
        }
    }
    Ok(None)
}

#[cfg(target_os = "windows")]
fn get_current_ssid(_interface: &str) -> Result<Option<String>, String> {
    let output = command_for_host("netsh")
        .args(["wlan", "show", "interfaces"])
        .output()
        .map_err(|e| format!("获取当前 WiFi 失败: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let trimmed = line.trim();
        // Match "SSID" but not "BSSID"
        if trimmed.starts_with("SSID") && !trimmed.starts_with("BSSID") {
            if let Some(ssid) = parse_line_value_after_colon(trimmed) {
                return Ok(Some(ssid));
            }
        }
    }
    Ok(None)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn get_current_ssid(_interface: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(target_os = "macos")]
fn trigger_wifi_scan(_interface: &str) {
    let airport =
        "/System/Library/PrivateFrameworks/Apple80211.framework/Versions/Current/Resources/airport";
    if Path::new(airport).exists() {
        if let Ok(mut child) = command_for_host(airport)
            .args(["-s"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            let start = std::time::Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) => {
                        if start.elapsed() > Duration::from_secs(6) {
                            let _ = child.kill();
                            break;
                        }
                        thread::sleep(Duration::from_millis(200));
                    }
                    Err(_) => break,
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn connect_wifi(interface: &str, ssid: &str, password: &str) -> Result<(), String> {
    run_wifi_connect_with_retry(10, |_| {
        trigger_wifi_scan(interface);
        thread::sleep(Duration::from_millis(1500));
        let output = command_for_host("networksetup")
            .args(["-setairportnetwork", interface, ssid, password])
            .output()
            .map_err(|e| format!("执行 WiFi 连接失败: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let text = stdout.trim();
        if text.is_empty() && stderr.trim().is_empty() {
            return Ok(WifiConnectAttemptOutcome::success());
        }
        let error = if !text.is_empty() {
            text.to_string()
        } else {
            stderr.trim().to_string()
        };
        Ok(WifiConnectAttemptOutcome::failure(
            error.contains("Could not find network"),
            error,
        ))
    })
}

#[cfg(any(target_os = "windows", test))]
fn escape_wlan_xml_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(any(target_os = "windows", test))]
fn build_windows_wlan_profile_xml(ssid: &str, password: &str) -> Result<String, String> {
    if ssid.is_empty() || ssid.len() > 32 || ssid.chars().any(|ch| ch == '\0' || ch == '\r' || ch == '\n') {
        return Err("WiFi 名称长度或字符无效".to_string());
    }
    if password.chars().any(|ch| ch == '\0' || ch == '\r' || ch == '\n') {
        return Err("WiFi 密码包含无效控制字符".to_string());
    }
    let escaped_ssid = escape_wlan_xml_text(ssid);
    let escaped_password = escape_wlan_xml_text(password);
    let mut ssid_hex = String::with_capacity(ssid.len() * 2);
    for byte in ssid.as_bytes() {
        use std::fmt::Write as _;
        let _ = write!(&mut ssid_hex, "{byte:02X}");
    }
    Ok(format!(
        r#"<?xml version="1.0"?>
<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
    <name>{escaped_ssid}</name>
    <SSIDConfig>
        <SSID>
            <hex>{ssid_hex}</hex>
            <name>{escaped_ssid}</name>
        </SSID>
    </SSIDConfig>
    <connectionType>ESS</connectionType>
    <connectionMode>manual</connectionMode>
    <MSM>
        <security>
            <authEncryption>
                <authentication>WPA2PSK</authentication>
                <encryption>AES</encryption>
                <useOneX>false</useOneX>
            </authEncryption>
            <sharedKey>
                <keyType>passPhrase</keyType>
                <protected>false</protected>
                <keyMaterial>{escaped_password}</keyMaterial>
            </sharedKey>
        </security>
    </MSM>
</WLANProfile>"#
    ))
}

#[cfg(target_os = "windows")]
fn connect_wifi(_interface: &str, ssid: &str, password: &str) -> Result<(), String> {
    // On Windows, netsh requires a saved profile to connect. Create an owner-only
    // unpredictable temporary profile XML, add it, then immediately delete it.
    let profile_xml = build_windows_wlan_profile_xml(ssid, password)?;
    let mut temp_profile = tempfile::Builder::new()
        .prefix("claw-pet-wifi-")
        .suffix(".xml")
        .tempfile()
        .map_err(|e| format!("创建临时 WiFi 配置文件失败: {e}"))?;
    temp_profile
        .write_all(profile_xml.as_bytes())
        .and_then(|_| temp_profile.flush())
        .map_err(|e| format!("写入 WiFi 配置文件失败: {e}"))?;

    // Add profile
    let output = command_for_host("netsh")
        .args(["wlan", "add", "profile"])
        .arg(format!("filename={}", temp_profile.path().display()))
        .output()
        .map_err(|e| format!("添加 WiFi 配置失败: {e}"))?;
    drop(temp_profile);

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "添加 WiFi 配置失败: {} {}",
            stdout.trim(),
            stderr.trim()
        ));
    }

    run_wifi_connect_with_retry(10, |_| {
        let output = command_for_host("netsh")
            .args(["wlan", "connect", &format!("name={ssid}")])
            .output()
            .map_err(|e| format!("执行 WiFi 连接失败: {e}"))?;
        let stdout = String::from_utf8_lossy(&output.stdout);

        // Wait for connection to establish
        thread::sleep(Duration::from_secs(3));

        // Verify we actually connected
        if let Ok(Some(ref current)) = get_current_ssid("") {
            if current == ssid {
                return Ok(WifiConnectAttemptOutcome::success());
            }
        }
        let error = {
            let raw = stdout.trim().to_string();
            if raw.is_empty() {
                format!("连接到 {ssid} 失败")
            } else {
                raw
            }
        };
        Ok(WifiConnectAttemptOutcome::failure(true, error))
    })
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn connect_wifi(_interface: &str, _ssid: &str, _password: &str) -> Result<(), String> {
    Err("当前平台不支持自动切换 WiFi，请手动连接".to_string())
}

// ── Existing bridge commands ──

#[tauri::command]
async fn load_bridge_profile(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<BridgeProfileResponse, String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Return the durable pending intent even if the readback is currently unavailable.
        let _ = follow_transaction::reconcile(&usb);
        load_profile_snapshot()
    }).await.map_err(|error| error.to_string())?
}

fn load_profile_snapshot() -> Result<BridgeProfileResponse, String> {
    let config_path = get_bridge_profile_path()?;
    let profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    Ok(build_bridge_profile_response(
        &config_path,
        apply_bridge_profile_defaults(normalize_bridge_profile(profile)),
    ))
}

fn merge_bridge_profile_input(
    existing: BridgeProfileFile,
    input: BridgeProfileInput,
) -> BridgeProfileFile {
    // No broker data is returned to the renderer. An omitted or blank form
    // field therefore cannot be treated as a request to erase a legacy value.
    let legacy = |value: Option<String>, saved: String| {
        value.filter(|s| !s.trim().is_empty()).unwrap_or(saved)
    };
    let mqtt_namespace = input.mqtt_namespace.unwrap_or_else(|| {
        if existing.mqtt_namespace.is_empty() {
            DEFAULT_NAMESPACE.to_string()
        } else {
            existing.mqtt_namespace.clone()
        }
    });
    let pet_channel_id = input.pet_channel_id.unwrap_or_else(|| {
        if existing.pet_channel_id.is_empty() {
            DEFAULT_PET_CHANNEL_ID.to_string()
        } else {
            existing.pet_channel_id.clone()
        }
    });
    normalize_bridge_profile(BridgeProfileFile {
        version: 1,
        updated_at: current_timestamp_ms(),
        desktop_device_id: input.desktop_device_id,
        mqtt_url: legacy(input.mqtt_url, existing.mqtt_url),
        mqtt_namespace,
        mqtt_username: legacy(input.mqtt_username, existing.mqtt_username),
        mqtt_password: legacy(input.mqtt_password, existing.mqtt_password),
        pet_channel_id,
        enabled_agents: input.enabled_agents.unwrap_or(existing.enabled_agents),
        selected_agent_id: input
            .selected_agent_id
            .unwrap_or(existing.selected_agent_id),
        dsh_approval_timeout_ms: existing.dsh_approval_timeout_ms,
        pending_follow: existing.pending_follow,
    })
}

// Serialize read/modify/write across every owner of this shared profile.
// Private file permissions remain enforced by the existing writer.
fn bridge_profile_write_gate() -> &'static Mutex<()> {
    static GATE: OnceLock<Mutex<()>> = OnceLock::new();
    GATE.get_or_init(|| Mutex::new(()))
}

#[tauri::command]
async fn save_bridge_profile(input: BridgeProfileInput) -> Result<BridgeProfileResponse, String> {
    tauri::async_runtime::spawn_blocking(move || save_bridge_profile_blocking(input))
        .await
        .map_err(|error| error.to_string())?
}

fn save_bridge_profile_blocking(input: BridgeProfileInput) -> Result<BridgeProfileResponse, String> {
    let _session_gate = p4_session_update_gate().lock().map_err(|_| follow_transaction::PENDING)?;
    let _profile_gate = bridge_profile_write_gate().lock().map_err(|_| "profile update unavailable".to_string())?;
    let config_path = get_bridge_profile_path()?;
    let existing = read_bridge_profile(&config_path)?.unwrap_or_default();
    if existing.pending_follow.is_some() && (input.selected_agent_id.is_some() || input.enabled_agents.is_some()) {
        return Err(follow_transaction::PENDING.into());
    }
    let existing = normalize_bridge_profile(existing);
    let editing_selection = input.enabled_agents.is_some() || input.selected_agent_id.is_some();
    let profile = merge_bridge_profile_input(existing.clone(), input);

    if profile.desktop_device_id.is_empty() {
        return Err("Desktop ID 不能为空。".to_string());
    }
    if editing_selection && !follow_selection::valid_queue(&profile.enabled_agents, &profile.selected_agent_id) {
        return Err("请保留有效的跟随目标。".into());
    }
    let _switch = (existing.selected_agent_id != profile.selected_agent_id)
        .then(|| require_idle_agent_switch(None)).transpose()?;

    if let Some(parent_dir) = config_path.parent() {
        ensure_private_directory(parent_dir)?;
    }

    device_bindings::write_json(&config_path, &profile)?;
    if editing_selection { follow_monitors::refresh(); }

    Ok(build_bridge_profile_response(&config_path, profile))
}

const DEFAULT_DSH_APPROVAL_TIMEOUT_MS: u64 = 30_000;
const MAX_DSH_APPROVAL_TIMEOUT_MS: u64 = 3_600_000;
const DSH_APPROVAL_NEVER_TIMEOUT_MS: u64 = 99_999;

#[tauri::command]
fn load_dsh_approval_timeout() -> Result<u64, String> {
    let config_path = get_bridge_profile_path()?;
    let profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    Ok(match profile.dsh_approval_timeout_ms {
        Some(value) if value > 0 => value,
        _ => DEFAULT_DSH_APPROVAL_TIMEOUT_MS,
    })
}

#[tauri::command]
fn save_dsh_approval_timeout(timeout_ms: u64) -> Result<u64, String> {
    let _profile_gate = bridge_profile_write_gate().lock().map_err(|_| "profile update unavailable".to_string())?;
    if timeout_ms != DSH_APPROVAL_NEVER_TIMEOUT_MS
        && (!(5_000..=MAX_DSH_APPROVAL_TIMEOUT_MS).contains(&timeout_ms))
    {
        return Err("审批超时必须在 5 秒到 1 小时之间，或选择永不超时。".to_string());
    }
    let config_path = get_bridge_profile_path()?;
    let mut profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    profile.version = 1;
    profile.updated_at = current_timestamp_ms();
    profile.dsh_approval_timeout_ms = Some(timeout_ms);
    if let Some(parent_dir) = config_path.parent() {
        ensure_private_directory(parent_dir)?;
    }
    device_bindings::write_json(&config_path, &profile)?;
    Ok(timeout_ms)
}

#[tauri::command]
async fn clear_bridge_profile() -> Result<BridgeProfileResponse, String> {
    tauri::async_runtime::spawn_blocking(clear_bridge_profile_blocking)
        .await
        .map_err(|error| error.to_string())?
}

fn clear_bridge_profile_blocking() -> Result<BridgeProfileResponse, String> {
    let _lifecycle_guard = bridge_runtime_lifecycle_lock()
        .lock()
        .map_err(|_| "Bridge 生命周期锁异常，请重启 Pet Manager 后重试。".to_string())?;
    bridge_http::cancel_recovery();
    let config_path = get_bridge_profile_path()?;
    let runtime_paths = resolve_bridge_runtime_paths(&config_path)?;

    stop_managed_bridge(&runtime_paths.pid_path)?;

    #[cfg(windows)]
    if !lan_agent::has_pairing_record().unwrap_or(true) && windows_login::update(&runtime_paths, false).is_err() {
        eprintln!("[bridge-runtime] could not retire the Windows login item");
    }
    let _profile_gate = bridge_profile_write_gate().lock().map_err(|_| "profile update unavailable".to_string())?;
    if config_path.exists() {
        fs::remove_file(&config_path).map_err(|error| error.to_string())?;
    }

    Ok(build_bridge_profile_response(
        &config_path,
        apply_bridge_profile_defaults(normalize_bridge_profile(BridgeProfileFile::default())),
    ))
}

#[tauri::command]
fn load_agent_selection() -> Result<AgentSelectionResponse, String> {
    let config_path = get_bridge_profile_path()?;
    let raw_profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    let has_saved_selection =
        !raw_profile.selected_agent_id.trim().is_empty() || !raw_profile.enabled_agents.is_empty();
    let profile = normalize_bridge_profile(raw_profile);
    Ok(AgentSelectionResponse {
        enabled_agents: profile.enabled_agents,
        selected_agent_id: profile.selected_agent_id,
        has_saved_selection,
        config_path: config_path.display().to_string(),
    })
}

// Retain the gate through the route commit. The USB reader uses try_lock:
// a new capture cannot slip between the idle check and the device write.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum VoiceSwitchBlock { Recording, Recognizing, WritingOrSending }

fn voice_switch_block(final_requested: bool, final_handled: bool, ready: bool) -> Option<VoiceSwitchBlock> {
    if final_handled {
        return (!ready).then_some(VoiceSwitchBlock::WritingOrSending);
    }
    Some(if final_requested { VoiceSwitchBlock::Recognizing } else { VoiceSwitchBlock::Recording })
}

fn current_voice_switch_block(context: &DeviceVoiceContext) -> Option<VoiceSwitchBlock> {
    if context.cancelled.load(Ordering::SeqCst) || !context.lifecycle.admission_open() {
        return None;
    }
    voice_switch_block(context.final_requested.load(Ordering::SeqCst),
        context.final_handled.load(Ordering::SeqCst), context.draft_confirmation.ready())
}

// Record the actual gate state once at each transport boundary. This only
// observes admission, never takes a draft, switches target or simulates a key.
fn observe_voice_switch_lock(context: &DeviceVoiceContext, expected: VoiceSwitchBlock) {
    let stage = match expected {
        VoiceSwitchBlock::Recording => "switch_lock_recording",
        VoiceSwitchBlock::Recognizing => "switch_lock_recognizing",
        VoiceSwitchBlock::WritingOrSending => return,
    };
    record_device_voice_timing(context, stage, current_voice_switch_block(context) == Some(expected));
}

fn reject_busy_switch(context: &DeviceVoiceContext) -> Result<(), String> {
    let Some(block) = current_voice_switch_block(context) else { return Ok(()); };
    let (stage, message) = match block {
        VoiceSwitchBlock::Recording => ("switch_blocked_recording", "正在录音，请等语音写入完成后再切换 Agent。"),
        VoiceSwitchBlock::Recognizing => ("switch_blocked_recognizing", "正在识别，请等语音写入完成后再切换 Agent。"),
        VoiceSwitchBlock::WritingOrSending => ("switch_blocked_writing", "正在处理语音草稿，请稍后再切换 Agent。"),
    };
    record_device_voice_timing(context, stage, true);
    Err(message.into())
}

// Check when the user clicks, before slow session discovery. Success here
// grants no lease. The committing path must still recheck under composer_gate.
#[tauri::command]
fn check_agent_switch() -> Result<(), String> {
    let active = active_device_voice_context().lock()
        .map_err(|_| "无法确认语音状态")?.clone();
    if let Some(context) = active { reject_busy_switch(&context)?; }
    Ok(())
}

#[test]
fn switch_preflight_never_releases_an_unfinished_or_claimed_voice_draft() {
    use VoiceSwitchBlock::*;
    for ready in [false, true] {
        assert_eq!(voice_switch_block(false, false, ready), Some(Recording));
        assert_eq!(voice_switch_block(true, false, ready), Some(Recognizing));
    }
    for requested in [false, true] {
        assert_eq!(voice_switch_block(requested, true, false), Some(WritingOrSending));
        assert_eq!(voice_switch_block(requested, true, true), None);
    }
}

fn require_idle_agent_switch(board: Option<&str>) -> Result<std::sync::MutexGuard<'static, ()>, String> {
    if realtime_chat::status().active {
        return Err("请先结束实时对话，再切换 Agent。".into());
    }
    let _gate = desktop_agent::try_composer_gate()
        .map_err(|_| "桌面输入正在处理，请稍后再切换 Agent。")?;
    let context = active_device_voice_context().lock()
        .map_err(|_| "无法确认语音状态")?.clone();
    if let Some(context) = context {
        // A switch may arrive before the next heartbeat sees the disconnect.
        // Preserve the old draft and still require its writer release below.
        if context.final_handled.load(Ordering::SeqCst) {
            let manager = context.emitter.state::<usb_serial::UsbSerialManager>();
            retire_changed_device_voice_transport(&context, &manager);
        }
        if !context.cancelled.load(Ordering::SeqCst) && context.lifecycle.admission_open() {
            reject_busy_switch(&context)?;
            // A written draft can outlive the device confirmation UI. Retire its
            // writer on navigation and atomically exclude a racing confirm.
            let board = board.ok_or("请先完成当前语音，再调整跟随队列。")?;
            release_completed_voice_for_desktop_task(board)
                .map_err(|reason| match reason {
                    "voice_busy" => "语音正在录入或发送，请稍后再切换 Agent。".to_owned(),
                    _ => "旧语音输入通道尚未释放，请稍后重试。".to_owned(),
                })?;
        }
    }
    ensure_pending_voice_writer_released()?;
    Ok(_gate)
}

fn persist_agent_selection(input: AgentSelectionInput, only_if_unset: bool) -> Result<AgentSelectionResponse, String> {
    let _session_gate = p4_session_update_gate().lock().map_err(|_| follow_transaction::PENDING)?;
    let _profile_gate = bridge_profile_write_gate().lock().map_err(|_| "profile update unavailable".to_string())?;
    let config_path = get_bridge_profile_path()?;
    let mut profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    if profile.pending_follow.is_some() { return Err(follow_transaction::PENDING.into()); }
    profile = normalize_bridge_profile(profile);
    if only_if_unset {
        if !profile.selected_agent_id.is_empty() {
            return Ok(AgentSelectionResponse {
                enabled_agents: profile.enabled_agents,
                selected_agent_id: profile.selected_agent_id,
                has_saved_selection: true,
                config_path: config_path.display().to_string(),
            });
        }
    }
    profile.version = 1;
    profile.updated_at = current_timestamp_ms();
    let switching = follow_selection::switches_target(&profile, &input)?;
    let _switch = switching.then(|| require_idle_agent_switch(None)).transpose()?;
    profile.enabled_agents = input.enabled_agents;
    profile.selected_agent_id = input.selected_agent_id.unwrap_or_default();
    profile = normalize_bridge_profile(profile);

    if let Some(parent_dir) = config_path.parent() {
        ensure_private_directory(parent_dir)?;
    }
    device_bindings::write_json(&config_path, &profile)?;
    follow_monitors::refresh();

    Ok(AgentSelectionResponse {
        enabled_agents: profile.enabled_agents,
        selected_agent_id: profile.selected_agent_id,
        has_saved_selection: true,
        config_path: config_path.display().to_string(),
    })
}

#[tauri::command]
async fn save_agent_selection(
    input: AgentSelectionInput,
    only_if_unset: Option<bool>,
) -> Result<AgentSelectionResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        persist_agent_selection(input, only_if_unset.unwrap_or(false))
    })
    .await
    .map_err(|error| error.to_string())?
}

fn bridge_runtime_lifecycle_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn voice_runtime_lifecycle_lock() -> &'static Mutex<voice_engine::legacy_bus::Service> {
    static LOCK: OnceLock<Mutex<voice_engine::legacy_bus::Service>> = OnceLock::new();
    LOCK.get_or_init(Default::default)
}

#[tauri::command]
async fn ensure_bridge_runtime(
    app_handle: tauri::AppHandle,
    input: Option<EnsureBridgeRuntimeInput>,
) -> Result<BridgeRuntimeStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(move || ensure_bridge_runtime_blocking(app_handle, input))
        .await
        .map_err(|error| error.to_string())?
}

fn ensure_bridge_runtime_blocking(
    app_handle: tauri::AppHandle,
    input: Option<EnsureBridgeRuntimeInput>,
) -> Result<BridgeRuntimeStatusResponse, String> {
    ensure_bridge_runtime_guarded(app_handle, input, None)
}

fn ensure_bridge_runtime_guarded(
    app_handle: tauri::AppHandle,
    input: Option<EnsureBridgeRuntimeInput>,
    recovery: Option<bridge_http::Ticket>,
) -> Result<BridgeRuntimeStatusResponse, String> {
    let _lifecycle_guard = bridge_runtime_lifecycle_lock()
        .lock()
        .map_err(|_| "Bridge 生命周期锁异常，请重启 Pet Manager 后重试。".to_string())?;
    if bridge_http::exiting() || recovery.as_ref().is_some_and(|ticket| !ticket.current()) {
        return Err("原服务已停止或被替换。".into());
    }
    let force_restart = input.unwrap_or_default().force_restart;
    let lifecycle_started = Instant::now();
    let config_path = get_bridge_profile_path()?;
    #[cfg(target_os = "macos")]
    if let Ok(home) = get_home_dir() {
        if let Err(error) = legacy_bridge_agent::retire(&home, &config_path) {
            eprintln!("[bridge-runtime] legacy login item cleanup: {error}");
        }
    }
    let _profile_gate = bridge_profile_write_gate().lock().map_err(|_| "profile update unavailable".to_string())?;
    let raw_profile = read_bridge_profile(&config_path)?.unwrap_or_default();
    let mut profile = apply_bridge_profile_defaults(normalize_bridge_profile(raw_profile));
    let runtime_paths = resolve_bridge_runtime_paths(&config_path)?;

    if profile.desktop_device_id.is_empty() {
        // Try to recover profile from device bindings so the bridge can start
        // even if pet-bridge.json was deleted (e.g. after unbind + re-pair).
        let bindings_path = get_home_dir()?
            .join(".claw-pet")
            .join(DEVICE_BINDINGS_FILE_NAME);
        let bindings = load_device_bindings_inner(&bindings_path)?;
        if let Some(binding) = bindings
            .iter()
            .find(|item| !is_preview_board_device_id(&item.board_device_id)
                && !normalize_topic_segment(item.desktop_device_id.clone(), "").is_empty())
        {
            // A partial legacy file can still hold device routing data.
            // Recover the missing desktop identity without rebuilding it.
            profile.desktop_device_id = normalize_topic_segment(binding.desktop_device_id.clone(), "");
            profile.updated_at = current_timestamp_ms();
            let _ = device_bindings::write_json(&config_path, &profile);
        } else if lan_agent::paired() {
            // An authenticated LAN pairing can establish the desktop profile
            // without fabricating a USB device binding.
            profile.version = 1;
            profile.updated_at = current_timestamp_ms();
            profile.desktop_device_id = get_or_create_desktop_device_id_inner()?;
            device_bindings::write_json(&config_path, &profile)?;
        } else {
            return Ok(build_bridge_runtime_status(
                &profile,
                &runtime_paths,
                None,
                None,
                false,
                "inactive",
                "填写 Desktop ID 并保存后，Pet Manager 会自动拉起本地 bridge。".to_string(),
            ));
        }
    }

    drop(_profile_gate); // Never hold a file transaction during process startup or shutdown.

    let bridge_assets = resolve_bridge_assets(&app_handle)?;
    let node_path = resolve_node_path(&app_handle)?;

    #[cfg(windows)]
    let auto_start_installed = windows_login::has_device()
        .and_then(|enabled| windows_login::update(&runtime_paths, enabled))
        .unwrap_or_else(|_| {
            eprintln!("[bridge-runtime] Windows login setup unavailable");
            false
        });
    #[cfg(not(windows))]
    let auto_start_installed = false;

    if force_restart {
        bridge_http::cancel_recovery();
        stop_managed_bridge(&runtime_paths.pid_path)?;
        realtime_chat_log::record(
            "",
            "bridge_lifecycle",
            serde_json::json!({
                "stage": "stopped_for_restart",
                "elapsedMs": lifecycle_started.elapsed().as_millis() as u64,
            }),
        );
    }

    stop_legacy_bridge_runtime();

    // A listener on a well-known port does not establish process ownership.
    // Use the retained child even if a legacy launcher replaced the PID file.
    let mut pid = None;
    if let Some(existing) = bridge_runtime::current() {
        if wait_for_bridge_ready(existing, 6, 250) {
            pid = Some(existing.pid);
        } else {
            eprintln!("[bridge-runtime] managed service unavailable; replacing it");
            stop_managed_bridge(&runtime_paths.pid_path)?;
        }
    }
    // launch_bridge_runtime selects ports *after* a confirmed stop. No
    // health result from a previous process is carried across a restart.
    let mut running = pid.is_some();

    let mut mode = if running { "ready" } else { "launching" };
    let mut message = if running {
        "本地 Agent 桥接服务已连接。".to_string()
    } else {
        "正在启动本地 Agent 桥接服务。".to_string()
    };

    if !running {
        let launch = launch_bridge_runtime(&node_path, &bridge_assets, &profile, &runtime_paths)?;
        (running, pid) = (launch.pid.is_some(), launch.pid);
        if let Some(id) = pid {
            bridge_http::supervise(app_handle.clone(), id);
        }
        mode = if running { "ready" } else { "error" };
        message = if running {
            "本地 Agent 桥接服务已启动。".to_string()
        } else {
            format!(
                "Bridge 已尝试启动。{} 日志：{}",
                launch.failure.unwrap_or("本地服务健康检查未通过。"),
                runtime_paths.log_path.display()
            )
        };
    }

    // Adapter readiness is independent of bridge health. Restarting here discards
    // hook-only sessions for every other Agent in the follow queue.

    realtime_chat_log::record(
        "",
        "bridge_lifecycle",
        serde_json::json!({
            "stage": if force_restart { "restart_done" } else { "ensure_done" },
            "ok": running,
            "elapsedMs": lifecycle_started.elapsed().as_millis() as u64,
        }),
    );
    Ok(build_bridge_runtime_status(
        &profile,
        &runtime_paths,
        Some(&bridge_assets),
        Some(&node_path),
        auto_start_installed,
        mode,
        message,
    )
    .with_runtime(running, pid))
}

#[tauri::command]
async fn stop_bridge_runtime(
    app_handle: tauri::AppHandle,
) -> Result<BridgeRuntimeStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(move || stop_bridge_runtime_blocking(app_handle))
        .await
        .map_err(|error| error.to_string())?
}

fn stop_bridge_runtime_blocking(
    app_handle: tauri::AppHandle,
) -> Result<BridgeRuntimeStatusResponse, String> {
    let _lifecycle_guard = bridge_runtime_lifecycle_lock()
        .lock()
        .map_err(|_| "Bridge 生命周期锁异常，请重启 Pet Manager 后重试。".to_string())?;
    bridge_http::cancel_recovery();
    let config_path = get_bridge_profile_path()?;
    let profile = apply_bridge_profile_defaults(normalize_bridge_profile(
        read_bridge_profile(&config_path)?.unwrap_or_default(),
    ));
    let runtime_paths = resolve_bridge_runtime_paths(&config_path)?;
    let bridge_assets = resolve_bridge_assets(&app_handle).ok();
    let node_path = resolve_node_path(&app_handle).ok();
    let auto_start_installed = runtime_paths
        .launch_agent_path
        .as_ref()
        .map(|path| path.exists())
        .unwrap_or(false);
    let had_child = bridge_runtime::current().is_some();
    stop_managed_bridge(&runtime_paths.pid_path)?;
    stop_legacy_bridge_runtime();
    let mode = "inactive";
    let message = if had_child {
        "已停止本地 Agent 桥接服务。".to_string()
    } else {
        "本地 Agent 桥接服务未运行。".to_string()
    };

    Ok(build_bridge_runtime_status(
        &profile,
        &runtime_paths,
        bridge_assets.as_ref(),
        node_path.as_ref(),
        auto_start_installed,
        mode,
        message,
    )
    .with_runtime(false, None))
}

#[tauri::command]
async fn load_device_asr_settings() -> Result<volcengine_asr::DeviceAsrSettingsStatus, String> {
    tauri::async_runtime::spawn_blocking(|| {
        // A legacy TTS key may supply the inactive profile. ASR may still be readable independently.
        let _ = voice_chat_settings::migrate_shared_speech_key();
        volcengine_asr::settings_status()
    }).await.map_err(|_| "读取语音识别配置失败")?
}

use voice_chat_settings::custom_speech;

#[tauri::command]
async fn load_custom_speech_settings() -> Result<custom_speech::Snapshot, String> {
    tauri::async_runtime::spawn_blocking(custom_speech::load)
        .await.map_err(|_| "[CREDENTIALS] 读取语音配置任务中断")?
}

#[tauri::command]
async fn save_custom_speech_stage(input: custom_speech::Input) -> Result<custom_speech::Snapshot, String> {
    let stage = input.stage;
    tauri::async_runtime::spawn_blocking(move || custom_speech::save(input))
        .await.map_err(|_| "[CREDENTIALS] 保存语音配置任务中断")?
        .inspect(|_| if matches!(stage, custom_speech::Stage::Asr) { voice_engine::credentials_changed(); })
        .map_err(|e| model_issue::local(stage.source(),e))
}

#[tauri::command]
async fn test_custom_speech_stage(stage: custom_speech::Stage) -> Result<custom_speech::Probe, String> {
    custom_speech::probe(stage).await.map_err(|e| model_issue::local(stage.source(),e))
}

#[tauri::command]
async fn save_speech_settings(
    input: voice_chat_settings::SpeechSettingsInput,
) -> Result<volcengine_asr::DeviceAsrSettingsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || voice_chat_settings::save_speech(input))
        .await.map_err(|_| "[CREDENTIALS] 保存语音凭据任务中断，请检查本机配置后重试")?
        .inspect(|_| voice_engine::credentials_changed())
}

#[tauri::command]
async fn save_device_asr_settings(
    input: volcengine_asr::DeviceAsrSettingsInput,
) -> Result<volcengine_asr::DeviceAsrSettingsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || volcengine_asr::save_settings(input))
        .await.map_err(|_| "[CREDENTIALS] 保存识别凭据任务中断，请检查本机配置后重试")?
        .inspect(|_| voice_engine::credentials_changed())
}

#[tauri::command]
async fn test_device_asr_settings() -> Result<volcengine_asr::DeviceAsrProbeStatus, String> {
    volcengine_asr::probe_saved_settings().await.map_err(|e| model_issue::local(model_issue::ASR,e))
}

#[tauri::command]
async fn test_device_tts_settings() -> Result<u128, String> {
    let config = voice_chat_settings::saved_tts_probe_config().map_err(|e| model_issue::local(model_issue::TTS,e))?;
    probe_device_tts(config).await
}

async fn probe_device_tts(config: doubao_tts::DoubaoTtsConfig) -> Result<u128, String> {
    let mut client = doubao_tts::DoubaoTtsClient::new(config);
    let started = std::time::Instant::now();
    let bytes = tokio::time::timeout(
        std::time::Duration::from_secs(25),
        client.synthesize("语音合成测试。", |_| {}),
    )
    .await
    .map_err(|_| "[TTS] 语音合成测试超时")?.map_err(|e| model_issue::local(model_issue::TTS,e))?;
    if bytes == 0 {
        return Err("[TTS] 语音合成服务未返回有效音频".into());
    }
    Ok(started.elapsed().as_millis())
}

#[tauri::command]
async fn ensure_device_voice_runtime(
    window: tauri::WebviewWindow,
    app_handle: tauri::AppHandle,
    input: Option<EnsureDeviceVoiceRuntimeInput>,
) -> Result<serde_json::Value, String> {
    let interactive = input.as_ref().map(|v| v.interactive).unwrap_or(true);
    if let Some(control) = input.and_then(|v| v.control) {
        return voice_engine::control(app_handle, window, control).await;
    }
    if interactive { voice_engine::require_visible(&window)?; }
    tauri::async_runtime::spawn_blocking(move || {
        let mut reply = device_voice_readiness(interactive)?;
        voice_engine::append_status(&app_handle, &mut reply);
        Ok(reply)
    })
        .await.map_err(|_|"读取设备语音状态失败")?
}

fn device_voice_readiness(interactive: bool) -> Result<serde_json::Value, String> {
    let status = if interactive {
        volcengine_asr::settings_status()?
    } else {
        volcengine_asr::settings_status_for_automatic_restore()?
    };
    Ok(serde_json::json!({
        "configured": status.configured,
        "running": status.configured && !status.deferred,
        "deferred": status.deferred,
        "provider": status.provider,
        "mode": status.mode,
        "endpoint": status.endpoint,
        "resourceId": status.resource_id,
        "credentialSource": status.credential_source,
        "port": 0,
        "message": status.message,
    }))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnsureDeviceVoiceRuntimeInput {
    interactive: bool,
    control: Option<voice_engine::Control>,
}

#[tauri::command]
async fn ensure_voice_runtime(
    window: tauri::WebviewWindow,
    app_handle: tauri::AppHandle,
    input: Option<EnsureVoiceRuntimeInput>,
) -> Result<VoiceRuntimeStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if input.as_ref().is_some_and(|request| request.status_only) {
            return voice_engine::legacy_status(&app_handle);
        }
        voice_engine::require_visible(&window)?;
        ensure_voice_runtime_blocking(app_handle, Some(input.unwrap_or_default()))
    })
        .await
        .map_err(|error| error.to_string())?
}

fn ensure_voice_runtime_blocking(
    app_handle: tauri::AppHandle,
    input: Option<EnsureVoiceRuntimeInput>,
) -> Result<VoiceRuntimeStatusResponse, String> {
    let mut service = voice_runtime_lifecycle_lock()
        .lock()
        .map_err(|_| "语音服务生命周期锁异常，请重启 Pet Manager 后重试。".to_string())?;
    let manual = input.is_some();
    let force_restart = input.unwrap_or_default().force_restart;
    let config_path = get_bridge_profile_path()?;
    let profile = normalize_bridge_profile(read_bridge_profile(&config_path)?.unwrap_or_default());
    let origin = voice_engine::require_legacy(&app_handle, &profile.selected_agent_id)?;
    voice_engine::allow_legacy_start(manual)?;
    let runtime_paths = resolve_voice_runtime_paths(&config_path)?;
    let voice_assets_result = resolve_voice_service_assets(&app_handle);
    let fallback_assets = ResolvedVoiceServiceAssets {
        resource_root: PathBuf::new(),
        executable_path: PathBuf::new(),
    };

    // Defensive guard: voice-service-node bakes VOICE_AGENT_ID into the
    // worker child's env at spawn time, so starting it without a
    // resolved selection produces a worker that throws ConfigError on
    // every job dispatch. Just report inactive and let the front-end
    // try again once the user has picked an agent.
    if profile.selected_agent_id.trim().is_empty() {
        voice_engine::legacy_bus::require_idle(&app_handle)?;
        service.stop()?;
        let _ = fs::remove_file(&runtime_paths.agent_id_path);
        return Ok(build_voice_runtime_status(
            &profile,
            &runtime_paths,
            voice_assets_result.as_ref().unwrap_or(&fallback_assets),
            "inactive",
            "暂未选择编程工具（agent），voice-service 不会启动。请在仪表盘选一个 agent 后重试。"
                .to_string(),
        )
        .with_runtime(false, None));
    }

    if voice_assets_result.is_err() {
        if let Ok(recognizer) = pc_audio::built_in_stt_status() {
            let mut status = build_voice_runtime_status(
                &profile,
                &runtime_paths,
                &fallback_assets,
                "windows-stt",
                format!(
                    "P4 语音已使用 Windows 本地识别器，识别文本将交给当前 Agent：{}（{}）",
                    profile.selected_agent_id, recognizer
                ),
            );
            status.configured = true;
            status.running = true;
            status.port = 0;
            return Ok(status);
        }
    }

    let voice_assets = voice_assets_result?;
    let node_path = resolve_node_path(&app_handle)?;
    // The legacy relay can be polled before Bridge startup. Let the next
    // poll retry if the parent has not published its actual endpoint yet.
    let endpoint = voice_engine::legacy_bus::Endpoint::current()?;
    let confirm_change = || {
        let guard = endpoint.pin()?;
        if voice_engine::require_legacy(&app_handle, &profile.selected_agent_id)? != origin {
            return Err("语音设备已切换，未启动旧连接的服务。".to_string());
        }
        voice_engine::allow_legacy_start(false)?;
        voice_engine::legacy_bus::require_idle(&app_handle)?;
        Ok(guard)
    };
    let mut running = probe_voice_service_running(DEFAULT_VOICE_SERVICE_PORT);
    let mut pid = service.live_pid()?;
    if let Some(existing_pid) = pid {
        let replace = force_restart || service.changed(&profile.selected_agent_id, &endpoint);
        if !running && !replace {
            running = wait_for_voice_service_ready(DEFAULT_VOICE_SERVICE_PORT, 6, 250);
        }
        if replace || !running {
            let guard = confirm_change()?;
            service.stop()?;
            drop(guard);
            let _ = fs::remove_file(&runtime_paths.agent_id_path);
            eprintln!("[voice-runtime] retired voice-service {existing_pid}");
            thread::sleep(Duration::from_millis(180));
            running = probe_voice_service_running(DEFAULT_VOICE_SERVICE_PORT);
            pid = None;
        }
    } else if read_live_managed_pid(&runtime_paths.pid_path).is_none() {
        let _ = fs::remove_file(&runtime_paths.agent_id_path);
    }

    if running && pid.is_none() {
        return Err("语音服务端口被其他实例占用，请关闭旧实例后重试；未终止其他程序。".into());
    }

    if !running {
        let guard = confirm_change()?;
        // Pin one URL for both the diagnostic script and the actual child.
        let bus_url = endpoint.url();
        let _ = write_voice_launch_script(
            &runtime_paths.launch_script_path,
            &runtime_paths.log_path,
            &voice_assets,
            &node_path,
            &profile,
            &bus_url,
        );
        let started_pid = start_voice_service_direct(
            &node_path,
            &voice_assets,
            &profile,
            &runtime_paths.log_path,
            &runtime_paths.pid_path,
            &bus_url,
        )?;
        service.remember(started_pid, &runtime_paths.pid_path, &profile.selected_agent_id, &endpoint);
        drop(guard);
        if let Err(error) = write_private_file(
            &runtime_paths.agent_id_path,
            profile.selected_agent_id.as_bytes(),
        ) {
            service.stop()?;
            return Err(error);
        }
        pid = Some(started_pid);
        running = wait_for_voice_service_ready(DEFAULT_VOICE_SERVICE_PORT, 50, 200);
        if !running {
            if !voice_engine::closing() {
                voice_engine::legacy_bus::require_idle(&app_handle)?;
            }
            service.stop()?;
            let _ = fs::remove_file(&runtime_paths.agent_id_path);
            pid = None;
        }
    }

    if running && (voice_engine::require_legacy(&app_handle, &profile.selected_agent_id)? != origin
        || voice_engine::legacy_bus::Endpoint::current()? != endpoint || service.live_pid()? != pid) {
        return Err("语音连接已变化，等待重新核验。".into());
    }
    let mode = if running { "ready" } else { "error" };
    let message = if running {
        format!(
            "voice-service 已启动，当前 agent 为 {}。",
            profile.selected_agent_id
        )
    } else {
        "voice-service 已尝试启动，但当前还没有连上本地 8080 端口。请检查日志。".to_string()
    };

    Ok(
        build_voice_runtime_status(&profile, &runtime_paths, &voice_assets, mode, message)
            .with_runtime(running, pid),
    )
}

#[tauri::command]
async fn stop_voice_runtime(app_handle: tauri::AppHandle) -> Result<VoiceRuntimeStatusResponse, String> {
    tauri::async_runtime::spawn_blocking(move || stop_voice_runtime_blocking(app_handle))
        .await
        .map_err(|error| error.to_string())?
}

fn stop_voice_runtime_blocking(app_handle: tauri::AppHandle) -> Result<VoiceRuntimeStatusResponse, String> {
    let mut service = voice_runtime_lifecycle_lock()
        .lock()
        .map_err(|_| "语音服务生命周期锁异常，请重启 Pet Manager 后重试。".to_string())?;
    voice_engine::pause_legacy();
    let config_path = get_bridge_profile_path()?;
    let profile = normalize_bridge_profile(read_bridge_profile(&config_path)?.unwrap_or_default());
    let runtime_paths = resolve_voice_runtime_paths(&config_path)?;
    let voice_assets = resolve_voice_service_assets(&app_handle).ok();
    let pid_before = service.live_pid()?;
    let running_before = probe_voice_service_running(DEFAULT_VOICE_SERVICE_PORT);

    if pid_before.is_some() {
        service.stop()?;
        thread::sleep(Duration::from_millis(180));
    }
    let _ = fs::remove_file(&runtime_paths.agent_id_path);

    let running_after = probe_voice_service_running(DEFAULT_VOICE_SERVICE_PORT);
    let pid_after = service.live_pid()?;
    let (mode, message) = if running_after {
        (
            "error",
            "已发送断开请求，但 voice-service 仍在运行。请检查日志或手动结束进程。".to_string(),
        )
    } else if pid_before.is_some() || running_before {
        ("inactive", "已断开本地 voice-service。".to_string())
    } else {
        (
            "inactive",
            "当前没有正在运行的本地 voice-service。".to_string(),
        )
    };

    let fallback_assets = ResolvedVoiceServiceAssets {
        resource_root: PathBuf::new(),
        executable_path: PathBuf::new(),
    };
    Ok(build_voice_runtime_status(
        &profile,
        &runtime_paths,
        voice_assets.as_ref().unwrap_or(&fallback_assets),
        mode,
        message,
    )
    .with_runtime(running_after, pid_after))
}

// ── Local agent detection ──

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DetectedAgent {
    id: String,
    label: String,
    detected: bool,
    ready: bool,
    status: String,
    detail: String,
    command_path: String,
    config_path: String,
    activity_path: String,
    can_sync_hook: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AgentDiscoveryResponse {
    scanned_at: u64,
    agents: Vec<DetectedAgent>,
}

/// Resolve the user's full login-shell PATH.  GUI apps on macOS/Linux inherit
/// a minimal PATH that misses ~/.npm-global/bin, nvm shims, cargo bin, etc.
/// We run the user's default shell in login mode to get the real PATH.
fn get_full_shell_path() -> Option<String> {
    #[cfg(unix)]
    {
        // A login shell can take seconds (nvm/conda profiles) and was spawned
        // for every CLI lookup and Bridge launch; resolve it once per run.
        static LOGIN_SHELL_PATH: OnceLock<Option<String>> = OnceLock::new();
        LOGIN_SHELL_PATH
            .get_or_init(|| {
                let shell = env::var("SHELL").unwrap_or_else(|_| "sh".to_string());
                let output = std::process::Command::new(&shell)
                    .args(["-l", "-c", "echo $PATH"])
                    .output()
                    .ok()?;
                let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
                (!path.is_empty()).then_some(path)
            })
            .clone()
    }
    #[cfg(windows)]
    {
        // GUI apps on Windows may inherit a minimal PATH.  Read the full
        // user + system PATH from the registry and merge them so we can
        // find executables installed via nvm-windows, npm global, etc.
        get_full_path_from_registry()
            .or_else(|| {
                // Fallback: ask PowerShell for the merged PATH
                command_for_host("powershell")
                    .args(["-NoProfile", "-Command", "[Environment]::GetEnvironmentVariable('PATH','Machine') + ';' + [Environment]::GetEnvironmentVariable('PATH','User')"])
                    .output()
                    .ok()
                    .and_then(|o| {
                        let p = String::from_utf8_lossy(&o.stdout).trim().to_string();
                        if p.is_empty() { None } else { Some(p) }
                    })
            })
            .or_else(|| env::var("PATH").ok())
    }
}

#[cfg(windows)]
fn get_full_path_from_registry() -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    let system_path = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment")
        .ok()
        .and_then(|key| key.get_value::<String, _>("Path").ok())
        .unwrap_or_default();

    let user_path = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Environment")
        .ok()
        .and_then(|key| key.get_value::<String, _>("Path").ok())
        .unwrap_or_default();

    let merged = format!("{};{}", system_path, user_path);
    let merged = merged.trim_matches(';').to_string();
    if merged.is_empty() {
        None
    } else {
        Some(merged)
    }
}

/// Discover npm's global bin directory by running `npm config get prefix`.
/// Returns `<prefix>/bin` on unix, `<prefix>` on Windows (npm puts .cmd there directly).
fn get_npm_global_bin() -> Option<PathBuf> {
    // A custom Windows prefix can point at global shims even if npm itself
    // isn't on the GUI process's inherited PATH.
    #[cfg(windows)]
    if let Some(prefix) = env::var_os("NPM_CONFIG_PREFIX").map(PathBuf::from).filter(|dir| dir.is_dir()) {
        return Some(prefix);
    }
    // `npm config get prefix` costs ~2 s on Windows and ran for every CLI
    // lookup, i.e. twice per Bridge restart on each Agent follow switch. The
    // configured prefix does not change while the app runs; cache only the
    // prefix and keep checking the directory so later global installs appear.
    static NPM_PREFIX: OnceLock<Option<String>> = OnceLock::new();
    let prefix = NPM_PREFIX
        .get_or_init(|| {
            let npm_name = if cfg!(windows) { "npm.cmd" } else { "npm" };
            let output = command_for_host(npm_name)
                .args(["config", "get", "prefix"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            let prefix = String::from_utf8_lossy(&output.stdout).trim().to_string();
            (!prefix.is_empty()).then_some(prefix)
        })
        .clone()?;
    let bin_dir = if cfg!(windows) {
        PathBuf::from(&prefix)
    } else {
        PathBuf::from(&prefix).join("bin")
    };
    if bin_dir.is_dir() {
        Some(bin_dir)
    } else {
        None
    }
}

// npm installs a POSIX shell script, a PowerShell script and a .cmd shim
// side by side. Only return entry points supported by the Windows launcher.
fn resolve_cli_entry(candidate: &Path, windows: bool) -> Option<PathBuf> {
    if !windows {
        return candidate.is_file().then(|| candidate.to_owned());
    }
    let extensions = ["exe", "cmd", "bat", "com"];
    if let Some(ext) = candidate.extension() {
        if extensions.iter().any(|suffix| ext.eq_ignore_ascii_case(suffix)) {
            return candidate.is_file().then(|| candidate.to_owned());
        }
        if !ext.eq_ignore_ascii_case("ps1") {
            return None;
        }
    }
    candidate.file_name()?;
    extensions.into_iter()
        .map(|extension| candidate.with_extension(extension))
        .find(|path| path.is_file())
}

fn find_executable_in(
    name: &str, extra_paths: &[&str], windows: bool,
    npm_bin: impl FnOnce() -> Option<PathBuf>,
    search_dirs: impl FnOnce() -> Vec<PathBuf>,
) -> Option<String> {
    let resolve = |path: &Path| resolve_cli_entry(path, windows);
    // Preserve directory priority and don't run npm or a login shell on a hit.
    extra_paths.iter().find_map(|p| resolve(Path::new(p)))
        .or_else(|| npm_bin().and_then(|dir| resolve(&dir.join(name))))
        .or_else(|| search_dirs().iter().find_map(|dir| resolve(&dir.join(name))))
        .map(|path| path.to_string_lossy().into_owned())
}

fn find_executable(name: &str, extra_paths: &[&str]) -> Option<String> {
    find_executable_in(name, extra_paths, cfg!(windows), get_npm_global_bin, || {
        let search_path = get_full_shell_path()
            .or_else(|| env::var("PATH").ok())
            .unwrap_or_default();
        let mut dirs: Vec<_> = env::split_paths(&search_path).collect();
        if cfg!(windows) {
            // A terminal can supply additional entries missing from the registry.
            if let Some(inherited) = env::var_os("PATH") {
                for dir in env::split_paths(&inherited) {
                    if !dirs.contains(&dir) { dirs.push(dir); }
                }
            }
            dirs.retain(|dir| !dir.as_os_str().is_empty());
        }
        dirs
    })
}

fn require_host_command(name: &str, purpose: &str) -> Result<String, String> {
    find_executable(name, &[]).ok_or_else(|| {
        if cfg!(windows) {
            format!(
                "{purpose}，但未找到本机命令 `{name}`。Windows 上请启用/安装 OpenSSH 客户端和 tar，或改用 USB 下发。"
            )
        } else {
            format!("{purpose}，但未找到本机命令 `{name}`。请先安装后重试，或改用 USB 下发。")
        }
    })
}

fn find_agent_executable(
    name: &str,
    home: Option<&Path>,
    home_relative_candidates: &[&str],
    windows_apps_name: &str,
) -> Option<String> {
    let mut extra = Vec::new();

    if let Some(home_dir) = home {
        for relative in home_relative_candidates {
            extra.push(home_dir.join(relative).to_string_lossy().to_string());
        }
    }

    #[cfg(windows)]
    {
        if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
            if name.eq_ignore_ascii_case("codex") {
                let local_app_data_path = PathBuf::from(&local_app_data);
                extra.push(
                    local_app_data_path
                        .join("OpenAI")
                        .join("Codex")
                        .join("bin")
                        .join("codex.exe")
                        .to_string_lossy()
                        .to_string(),
                );

                let packages_root = local_app_data_path.join("Packages");
                if let Ok(entries) = fs::read_dir(&packages_root) {
                    for entry in entries.flatten() {
                        let file_name = entry.file_name().to_string_lossy().to_string();
                        if !file_name.starts_with("OpenAI.Codex_") {
                            continue;
                        }
                        let package_bin_dir = entry
                            .path()
                            .join("LocalCache")
                            .join("Local")
                            .join("OpenAI")
                            .join("Codex")
                            .join("bin");
                        extra.push(
                            package_bin_dir
                                .join("codex.exe")
                                .to_string_lossy()
                                .to_string(),
                        );
                        if let Ok(bin_children) = fs::read_dir(&package_bin_dir) {
                            for child in bin_children.flatten() {
                                if child.path().is_dir() {
                                    extra.push(
                                        child
                                            .path()
                                            .join("codex.exe")
                                            .to_string_lossy()
                                            .to_string(),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            extra.push(
                PathBuf::from(local_app_data)
                    .join("Microsoft")
                    .join("WindowsApps")
                    .join(windows_apps_name)
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    #[cfg(not(windows))]
    {
        let _ = windows_apps_name;
    }

    let extra_refs: Vec<&str> = extra.iter().map(|s| s.as_str()).collect();
    find_executable(name, &extra_refs)
}

#[cfg(target_os = "macos")]
fn macos_application_directories(home: Option<&Path>) -> Vec<PathBuf> {
    use objc2_foundation::{
        NSSearchPathDirectory, NSSearchPathDomainMask, NSSearchPathForDirectoriesInDomains,
    };

    let mut directories = Vec::new();
    if let Some(home_dir) = home {
        push_unique_path(&mut directories, home_dir.join("Applications"));
    }

    let search_paths = NSSearchPathForDirectoriesInDomains(
        NSSearchPathDirectory::ApplicationDirectory,
        NSSearchPathDomainMask::LocalDomainMask | NSSearchPathDomainMask::UserDomainMask,
        true,
    );
    for path in search_paths.iter() {
        push_unique_path(&mut directories, PathBuf::from(path.to_string()));
    }

    directories
}

#[cfg(target_os = "macos")]
fn macos_app_bundle_candidates(
    home: Option<&Path>,
    app_names: &[&str],
    bundle_identifiers: &[&str],
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for applications_dir in macos_application_directories(home) {
        for app_name in app_names {
            push_unique_path(&mut candidates, applications_dir.join(app_name));
        }
    }

    if let Some(mdfind) = find_executable("mdfind", &[]) {
        for bundle_identifier in bundle_identifiers {
            let output = command_for_host(&mdfind)
                .arg(format!(
                    "kMDItemCFBundleIdentifier == '{bundle_identifier}'"
                ))
                .output();
            let Ok(output) = output else {
                continue;
            };
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                let candidate = PathBuf::from(line.trim());
                if candidate.is_dir() {
                    push_unique_path(&mut candidates, candidate);
                }
            }
        }
    }

    candidates
}

#[cfg(target_os = "macos")]
fn compare_numeric_version_labels(left: &str, right: &str) -> VersionOrdering {
    let parse = |value: &str| {
        value
            .split('.')
            .map(str::parse::<u64>)
            .collect::<Result<Vec<_>, _>>()
            .ok()
            .filter(|parts| !parts.is_empty())
    };
    match (parse(left), parse(right)) {
        (Some(mut left), Some(mut right)) => {
            let width = left.len().max(right.len());
            left.resize(width, 0);
            right.resize(width, 0);
            left.cmp(&right)
        }
        _ => left.cmp(right),
    }
}

#[cfg(target_os = "macos")]
fn macos_claude_desktop_cli_candidates(home: Option<&Path>) -> Vec<PathBuf> {
    let Some(home_dir) = home else {
        return Vec::new();
    };
    let runtime_root = home_dir
        .join("Library")
        .join("Application Support")
        .join("Claude")
        .join("claude-code");
    let Ok(entries) = fs::read_dir(runtime_root) else {
        return Vec::new();
    };

    let mut versions = entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| {
            (
                entry.file_name().to_string_lossy().to_string(),
                entry.path(),
            )
        })
        .collect::<Vec<_>>();
    versions.sort_by(|(left, _), (right, _)| compare_numeric_version_labels(right, left));
    versions
        .into_iter()
        .map(|(_, path)| {
            path.join("claude.app")
                .join("Contents")
                .join("MacOS")
                .join("claude")
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn macos_codex_app_cli_candidates(home: Option<&Path>) -> Vec<PathBuf> {
    macos_app_bundle_candidates(
        home,
        &["ChatGPT.app", "Codex.app"],
        &["com.openai.chatgpt", "com.openai.codex"],
    )
    .into_iter()
    .map(|app| app.join("Contents").join("Resources").join("codex"))
    .collect()
}

fn find_codex_executable(home: Option<&Path>) -> Option<String> {
    #[cfg(windows)]
    if let Ok(override_path) = env::var("CODEX_CLI_PATH") {
        let candidate = Path::new(override_path.trim().trim_matches('"'));
        if let Some(path) = resolve_cli_entry(candidate, true) {
            return Some(path.to_string_lossy().into_owned());
        }
    }
    // The desktop app and its bundled CLI are released together. Prefer that
    // compatible CLI over an older global npm installation, while still
    // letting Codex inherit the user's active profile and model configuration.
    #[cfg(target_os = "macos")]
    {
        for candidate in macos_codex_app_cli_candidates(home) {
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }

    find_agent_executable("codex", home, &[".local/bin/codex"], "codex.exe")
}

fn find_claude_desktop_install(home: Option<&Path>) -> Option<String> {
    #[cfg(not(target_os = "macos"))]
    let _ = home;

    #[cfg(target_os = "windows")]
    {
        let packages_root = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)?
            .join("Packages");
        if let Ok(entries) = fs::read_dir(packages_root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if entry.path().is_dir() && name.starts_with("Claude_") {
                    return Some(entry.path().to_string_lossy().to_string());
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        for path in macos_app_bundle_candidates(
            home,
            &["Claude.app", "Claude Desktop.app"],
            &["com.anthropic.claudefordesktop", "com.anthropic.claude"],
        ) {
            if path.is_dir() {
                return Some(path.to_string_lossy().to_string());
            }
        }
    }

    None
}

fn find_claude_executable(home: Option<&Path>) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        for candidate in macos_claude_desktop_cli_candidates(home) {
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }

    find_agent_executable(
        "claude",
        home,
        &[".local/bin/claude", ".claude/local/claude"],
        "claude.exe",
    )
}

fn detect_claude_code() -> DetectedAgent {
    #[path = "claude_hook_readiness.rs"]
    mod claude_hook_readiness;
    let home = get_home_dir().ok();
    let cli = find_claude_executable(home.as_deref());
    let desktop = find_claude_desktop_install(home.as_deref());
    let settings_path = home
        .as_ref()
        .map(|path| {
            path.join(".claude")
                .join("settings.json")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_default();
    let detected = cli.is_some() || desktop.is_some();
    let status = if !detected {
        "not_found"
    } else if claude_hook_readiness::registered(Path::new(&settings_path)) {
        "ready"
    } else {
        "needs_hook"
    }
    .to_string();
    let installed = match (&desktop, &cli) {
        (Some(_), Some(path)) => format!("Claude Desktop + CLI: {path}"),
        (Some(path), None) => format!("Claude Desktop: {path}"),
        (None, Some(path)) => format!("Claude CLI: {path}"),
        (None, None) => "未检测到 Claude 客户端或 CLI".to_string(),
    };
    let detail = if status == "needs_hook" {
        format!("{installed}；需要配置 hooks")
    } else {
        installed
    };

    DetectedAgent {
        id: "claude-code".to_string(),
        label: "Claude".to_string(),
        detected,
        ready: status == "ready",
        status,
        detail,
        command_path: cli.unwrap_or_default(),
        config_path: settings_path,
        activity_path: desktop.unwrap_or_default(),
        can_sync_hook: detected,
    }
}

fn codex_activity_path(
    home: Option<&Path>,
    get_env: impl Fn(&str) -> Option<String>,
) -> Option<PathBuf> {
    let configured = |key| {
        let value = get_env(key)?;
        let path = value.trim();
        (!path.is_empty()).then(|| PathBuf::from(path))
    };
    let root = configured("CLAWD_CODEX_HOME")
        .or_else(|| configured("CODEX_HOME"))
        .or_else(|| home.map(|dir| dir.join(".codex")));
    let sessions = configured("CLAWD_CODEX_SESSION_DIR")
        .or_else(|| configured("CODEX_SESSION_DIR"))
        .or_else(|| root.as_ref().map(|dir| dir.join("sessions")));
    sessions.filter(|dir| dir.is_dir())
        .or_else(|| root.map(|dir| dir.join("logs_2.sqlite")).filter(|file| file.is_file()))
}

#[cfg(test)]
#[test]
fn codex_detection_paths() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let default = home.join(".codex/sessions");
    let custom = home.join("自定义 Codex");
    let other = home.join("independent sessions");
    for dir in [&default, &custom.join("sessions"), &other] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let locate = |items: &[(&str, &Path)]| {
        codex_activity_path(Some(home), |key| {
            items.iter().find(|(name, _)| *name == key)
                .map(|(_, value)| value.display().to_string())
        })
    };
    assert_eq!(locate(&[]), Some(default));
    assert_eq!(locate(&[("CODEX_HOME", &custom)]), Some(custom.join("sessions")));
    let absent = home.join("absent");
    assert_eq!(locate(&[("CODEX_HOME", &absent)]), None);
    assert_eq!(locate(&[("CLAWD_CODEX_HOME", &custom), ("CODEX_HOME", &absent)]), Some(custom.join("sessions")));
    assert_eq!(locate(&[("CODEX_SESSION_DIR", &other), ("CODEX_HOME", &custom)]), Some(other.clone()));
    assert_eq!(locate(&[("CLAWD_CODEX_SESSION_DIR", &other), ("CODEX_SESSION_DIR", &absent)]), Some(other));
    let logs = custom.join("logs_2.sqlite");
    std::fs::write(&logs, []).unwrap();
    assert_eq!(locate(&[("CODEX_SESSION_DIR", &absent), ("CODEX_HOME", &custom)]), Some(logs));
}

fn detect_codex() -> DetectedAgent {
    let home = get_home_dir().ok();
    let cli_path = find_codex_executable(home.as_deref());
    let activity_path = codex_activity_path(home.as_deref(), |key| env::var(key).ok());

    let mut desktop_markers: Vec<String> = Vec::new();
    #[cfg(windows)]
    {
        if let Some(app_data) = env::var_os("APPDATA") {
            desktop_markers.push(
                PathBuf::from(app_data)
                    .join("Codex")
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home_dir) = home.as_ref() {
            desktop_markers.push(
                home_dir
                    .join("Library")
                    .join("Application Support")
                    .join("Codex")
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(home_dir) = home.as_ref() {
            desktop_markers.push(
                home_dir
                    .join(".config")
                    .join("Codex")
                    .to_string_lossy()
                    .to_string(),
            );
        }
    }
    let desktop_path = desktop_markers
        .iter()
        .find(|candidate| Path::new(candidate.as_str()).exists())
        .cloned();

    let has_activity_data = activity_path.is_some();
    let (detected, status, detail) = match &cli_path {
        Some(path) => {
            if has_activity_data {
                (
                    true,
                    "ready".to_string(),
                    format!("已检测到 Codex CLI 与本地会话数据: {}", path),
                )
            } else {
                (
                    true,
                    "ready".to_string(),
                    format!("已检测到 Codex CLI（等待会话数据生成）: {}", path),
                )
            }
        }
        None => {
            if has_activity_data {
                (
                    true,
                    "ready".to_string(),
                    "已检测到 ChatGPT（Codex）客户端本地会话数据（未发现 CLI 入口）".to_string(),
                )
            } else if let Some(client_path) = desktop_path.as_ref() {
                (
                    true,
                    "ready".to_string(),
                    format!("已检测到 ChatGPT（Codex）桌面客户端: {}", client_path),
                )
            } else {
                (
                    false,
                    "not_found".to_string(),
                    "未检测到 ChatGPT（Codex）桌面客户端或 Codex CLI".to_string(),
                )
            }
        }
    };

    DetectedAgent {
        id: "codex".to_string(),
        label: "ChatGPT（Codex）".to_string(),
        detected,
        ready: status == "ready",
        status,
        detail,
        command_path: cli_path.unwrap_or_default(),
        config_path: String::new(),
        activity_path: activity_path.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        can_sync_hook: false,
    }
}

/// Decide the OpenClaw discovery state from a real CLI entry and the local
/// status-bridge identity file.
///
/// `~/.status-bridge/openclaw-device.json` is created by the bundled status
/// bridge on first launch (it is only a local device identity), so its
/// presence must never be reported as an installed OpenClaw CLI/Gateway.
fn openclaw_detection(
    cli_path: Option<&str>,
    has_status_bridge_identity: bool,
) -> (bool, &'static str, String) {
    match (cli_path, has_status_bridge_identity) {
        (Some(path), true) => (
            true,
            "ready",
            format!("已检测到 OpenClaw CLI 与本地状态桥身份: {}", path),
        ),
        (Some(path), false) => (
            true,
            "ready",
            format!("已检测到 OpenClaw CLI（等待 Gateway 配置）: {}", path),
        ),
        (None, true) => (
            false,
            "not_found",
            "仅检测到 HachimoDock 本地状态桥身份文件（客户端自动生成），未安装 OpenClaw CLI"
                .to_string(),
        ),
        (None, false) => (
            false,
            "not_found",
            "未检测到 OpenClaw CLI 或 Gateway".to_string(),
        ),
    }
}

fn detect_openclaw() -> DetectedAgent {
    let home = get_home_dir().ok();
    let cli_path = find_agent_executable(
        "openclaw",
        home.as_deref(),
        &[".local/bin/openclaw", ".npm-global/bin/openclaw"],
        "openclaw.exe",
    );
    let config_path = home
        .as_ref()
        .map(|path| {
            path.join(".status-bridge")
                .join("openclaw-device.json")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_default();
    let has_status_bridge_identity =
        !config_path.is_empty() && Path::new(&config_path).exists();

    let (detected, status, detail) =
        openclaw_detection(cli_path.as_deref(), has_status_bridge_identity);

    DetectedAgent {
        id: "openclaw".to_string(),
        label: "OpenClaw".to_string(),
        detected,
        ready: status == "ready",
        status: status.to_string(),
        detail,
        command_path: cli_path.unwrap_or_default(),
        config_path,
        activity_path: String::new(),
        can_sync_hook: false,
    }
}

fn find_mimo_desktop(home: Option<&Path>) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        for app in macos_app_bundle_candidates(home, &["Xiaomi MiMo.app"], &["com.xiaomi.mimo.desktop"]) {
            if app.join("Contents/MacOS/Xiaomi MiMo").is_file() {
                return Some(app);
            }
        }
    }
    #[cfg(windows)]
    {
        for directory in [std::env::var_os("LOCALAPPDATA").map(|path| PathBuf::from(path).join("Programs")),
            std::env::var_os("ProgramFiles").map(PathBuf::from)].into_iter().flatten() {
            for folder in ["Xiaomi MiMo", "xiaomi-mimo-desktop"] {
                let executable = directory.join(folder).join("Xiaomi MiMo.exe");
                if executable.is_file() {
                    return Some(executable);
                }
            }
        }
    }
    None
}

fn detect_mimocode() -> DetectedAgent {
    let home = get_home_dir().ok();
    let desktop = find_mimo_desktop(home.as_deref());
    let cli_path = find_agent_executable(
        "mimo",
        home.as_deref(),
        &[
            ".mimocode/bin/mimo",
            ".mimocode/bin/mimo.exe",
            ".local/bin/mimo",
        ],
        "mimo.exe",
    );
    let config_path = home
        .as_ref()
        .map(|path| {
            path.join(".config")
                .join("mimocode")
                .join("plugin")
                .join("pet-manager.js")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_default();
    let activity_path = home
        .as_ref()
        .map(|path| {
            path.join(".local")
                .join("share")
                .join("mimocode")
                .join("mimocode.db")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_default();
    let plugin_ready = !config_path.is_empty() && Path::new(&config_path).is_file();

    let desktop_path = desktop.as_ref().map(|path| path.to_string_lossy().into_owned());
    let (detected, status, detail) = match desktop_path.as_ref().or(cli_path.as_ref()) {
        Some(_) if desktop.is_some() => (true, "ready".into(), if plugin_ready {
            "已检测到 MiMo Desktop，支持桌面状态跟随；MiMoCode 命令行状态插件也已安装。"
        } else {
            "已检测到 MiMo Desktop，启用后可同步桌面会话状态。"
        }.into()),
        Some(path) if plugin_ready => (
            true,
            "ready".to_string(),
            format!("已检测到 MiMoCode CLI，Pet Manager 状态插件已就绪: {path}"),
        ),
        Some(path) => (
            true,
            "ready".to_string(),
            format!("已检测到 MiMoCode CLI，启动 Bridge 后自动同步状态插件: {path}"),
        ),
        None => (
            false,
            "not_found".to_string(),
            "未检测到 MiMoCode CLI".to_string(),
        ),
    };

    DetectedAgent {
        id: "mimocode".to_string(),
        label: if cfg!(target_os = "linux") { "MiMoCode" } else { "MiMo Desktop / MiMoCode" }.to_string(),
        detected,
        ready: status == "ready",
        status,
        detail,
        command_path: cli_path.or(desktop_path).unwrap_or_default(),
        config_path,
        activity_path,
        can_sync_hook: detected,
    }
}

fn workbuddy_config_dir(home: &Path) -> Result<PathBuf, String> {
    workbuddy_paths::config_dir(home)
}

fn devin_config_dir(home: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(app_data) = env::var_os("APPDATA") {
            return PathBuf::from(app_data).join("devin");
        }
    }
    home.join(".config").join("devin")
}

fn detect_workbuddy() -> DetectedAgent {
    let home = get_home_dir().unwrap_or_default();
    let root = workbuddy_config_dir(&home);
    let custom = std::env::var_os("WORKBUDDY_INSTALL_DIR")
        .filter(|p| !p.is_empty()).map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let apps = workbuddy_paths::mac_apps(custom, &home);
    #[cfg(windows)]
    let apps = workbuddy_paths::windows_apps(
        custom,
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        std::env::var_os("ProgramFiles").map(PathBuf::from),
    );
    #[cfg(not(any(target_os = "macos", windows)))]
    let apps = custom.into_iter().map(|dir| dir.join("WorkBuddy"));
    let app = apps.into_iter().find(|p| p.exists());
    let ready = root.as_ref().is_ok_and(|path| path.is_dir());
    let detected = app.is_some() || ready;
    DetectedAgent {
        id: "workbuddy".into(), label: "WorkBuddy".into(), detected, ready,
        status: if ready { "ready" } else if detected { "needs_setup" } else { "not_found" }.into(),
        detail: if ready { "支持形象与任务状态跟随，启用后自动安装状态 Hook" }
            else if detected { "已安装 WorkBuddy；请先启动一次，再重新扫描并启用状态跟随" }
            else { "未检测到 WorkBuddy" }.into(),
        command_path: app.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        config_path: root.map(|path| path.join("settings.json").to_string_lossy().into_owned()).unwrap_or_default(),
        activity_path: String::new(), can_sync_hook: ready,
    }
}

fn detect_devin(cloud_enabled: bool) -> DetectedAgent {
    let home = get_home_dir().unwrap_or_default();
    let root = devin_config_dir(&home);
    let cli = find_agent_executable(
        "devin",
        Some(&home),
        &[".local/bin/devin"],
        codex_composer::DEVIN_DESKTOP_EXE_NAME,
    );
    #[cfg(windows)]
    let desktop = {
        let mut desktop_candidates = Vec::new();
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            desktop_candidates.push(
                PathBuf::from(&local)
                    .join("Programs")
                    .join("Devin")
                    .join(codex_composer::DEVIN_DESKTOP_EXE_NAME),
            );
            desktop_candidates.push(
                PathBuf::from(local)
                    .join("Devin")
                    .join(codex_composer::DEVIN_DESKTOP_EXE_NAME),
            );
        }
        if let Some(programs) = env::var_os("ProgramFiles") {
            desktop_candidates.push(
                PathBuf::from(programs)
                    .join("Devin")
                    .join(codex_composer::DEVIN_DESKTOP_EXE_NAME),
            );
        }
        desktop_candidates.into_iter().find(|candidate| candidate.is_file())
    };
    #[cfg(not(windows))]
    let desktop: Option<PathBuf> = None;
    let config_found = root.is_dir();
    let detected = cloud_enabled || config_found || cli.is_some() || desktop.is_some();
    let command_path = cli
        .or_else(|| desktop.map(|path| path.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let detail = if cloud_enabled {
        "已启用 Devin 云端会话状态同步".to_string()
    } else if !command_path.is_empty() {
        format!("已检测到 Devin Desktop 或 CLI: {command_path}")
    } else if config_found {
        format!("已检测到 Devin 配置目录: {}", root.display())
    } else {
        "未检测到 Devin Desktop、CLI 或已启用的云端配置".to_string()
    };
    DetectedAgent {
        id: "devin".to_string(),
        label: "Devin".to_string(),
        detected,
        ready: detected,
        status: if detected { "ready" } else { "not_found" }.to_string(),
        detail,
        command_path,
        config_path: root.to_string_lossy().into_owned(),
        activity_path: String::new(),
        can_sync_hook: false,
    }
}

// ── DeepSeek Harness (DSH) ──

#[cfg(target_os = "macos")]
const DSH_APP_BUNDLE_NAME: &str = "DeepSeek Harness.app";
#[cfg(target_os = "macos")]
const DSH_BUNDLE_IDENTIFIER: &str = "com.deepseek.dsh";
const DSH_BUNDLED_CLI_RELATIVE_PATH: &str = "Contents/Resources/runtime/cli/bin/dsh";

#[derive(Debug, Clone, PartialEq, Eq)]
struct DshDetection {
    detected: bool,
    ready: bool,
    status: String,
    detail: String,
}

/// Location of the CLI shipped inside the macOS application bundle.
fn dsh_bundled_cli_path(app_path: &Path) -> PathBuf {
    DSH_BUNDLED_CLI_RELATIVE_PATH
        .split('/')
        .fold(app_path.to_path_buf(), |path, segment| path.join(segment))
}

/// Classify an already-probed DSH install. All detected locations are injected
/// so present/absent cases stay unit-testable without touching the real host.
fn classify_dsh_detection(
    app_path: Option<&Path>,
    cli_path: Option<&Path>,
    profile_path: Option<&Path>,
    version: Option<&str>,
) -> DshDetection {
    let detected = app_path.is_some() || cli_path.is_some() || profile_path.is_some();
    if !detected {
        return DshDetection {
            detected: false,
            ready: false,
            status: "not_found".to_string(),
            detail: "未检测到 DeepSeek Harness 应用、CLI 或桌面配置".to_string(),
        };
    }

    let mut sources = Vec::new();
    if let Some(path) = app_path {
        sources.push(format!("应用 {}", path.display()));
    }
    if let Some(path) = cli_path {
        sources.push(format!("CLI {}", path.display()));
    }
    if let Some(path) = profile_path {
        sources.push(format!("配置 {}", path.display()));
    }
    let version = version
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| format!(" v{value}"))
        .unwrap_or_default();

    DshDetection {
        detected: true,
        ready: true,
        status: "ready".to_string(),
        detail: format!(
            "已检测到 DeepSeek Harness{version}（{}）",
            sources.join("；")
        ),
    }
}

/// Cheap version lookup: read CFBundleShortVersionString out of the bundle's
/// text Info.plist instead of spawning the Electron-backed CLI. Binary plists
/// simply fail the UTF-8 read and fall back to no version.
fn parse_dsh_plist_version(plist: &str) -> Option<String> {
    let key_index = plist.find("CFBundleShortVersionString")?;
    let after_key = &plist[key_index..];
    let value_start = after_key.find("<string>")? + "<string>".len();
    let value_end = after_key[value_start..].find("</string>")? + value_start;
    let version = after_key[value_start..value_end].trim();
    (!version.is_empty()).then(|| version.to_string())
}

fn read_dsh_bundle_version(app_path: Option<&Path>) -> Option<String> {
    let plist_path = app_path?.join("Contents").join("Info.plist");
    parse_dsh_plist_version(&fs::read_to_string(plist_path).ok()?)
}

fn find_dsh_app_bundle(home: Option<&Path>) -> Option<PathBuf> {
    #[cfg(not(target_os = "macos"))]
    let _ = home;

    #[cfg(target_os = "macos")]
    {
        for candidate in macos_app_bundle_candidates(
            home,
            &[DSH_APP_BUNDLE_NAME],
            &[DSH_BUNDLE_IDENTIFIER],
        ) {
            if candidate.is_dir() {
                return Some(candidate);
            }
        }
    }

    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        if let Some(local_app_data) = env::var_os("LOCALAPPDATA") {
            push_unique_path(
                &mut candidates,
                PathBuf::from(local_app_data)
                    .join("Programs")
                    .join("DeepSeek Harness")
                    .join("DeepSeek Harness.exe"),
            );
        }
        if let Some(program_files) = env::var_os("ProgramFiles") {
            push_unique_path(
                &mut candidates,
                PathBuf::from(program_files)
                    .join("DeepSeek Harness")
                    .join("DeepSeek Harness.exe"),
            );
        }
        for candidate in candidates {
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    None
}

fn find_dsh_cli(home: Option<&Path>, app_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(app_path) = app_path {
        let bundled = dsh_bundled_cli_path(app_path);
        if bundled.is_file() {
            return Some(bundled);
        }
    }
    find_agent_executable(
        "dsh",
        home,
        &[".dsh/bin/dsh", ".local/bin/dsh"],
        "dsh.exe",
    )
    .map(PathBuf::from)
}

fn find_dsh_profile_dir(home: Option<&Path>) -> Option<PathBuf> {
    let profile = dsh_paths::profile_dir(home, env::var_os("DSH_HOME").as_deref(), &env::current_dir().ok()?)?;
    profile.is_dir().then_some(profile)
}

fn detect_dsh() -> DetectedAgent {
    let home = dsh_paths::user_home(cfg!(windows), env::var_os("HOME").as_deref(), env::var_os("USERPROFILE").as_deref());
    detect_dsh_with_home(home.as_deref())
}

fn detect_dsh_with_home(home: Option<&Path>) -> DetectedAgent {
    let app_path = find_dsh_app_bundle(home);
    let cli_path = find_dsh_cli(home, app_path.as_deref());
    let profile_path = find_dsh_profile_dir(home);
    let version = read_dsh_bundle_version(app_path.as_deref());
    let detection = classify_dsh_detection(
        app_path.as_deref(),
        cli_path.as_deref(),
        profile_path.as_deref(),
        version.as_deref(),
    );

    DetectedAgent {
        id: "deepseek-harness".to_string(),
        label: "DeepSeek Harness".to_string(),
        detected: detection.detected,
        ready: detection.ready,
        status: detection.status,
        detail: detection.detail,
        command_path: cli_path
            .as_deref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        config_path: profile_path
            .as_deref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        activity_path: app_path
            .as_deref()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        can_sync_hook: false,
    }
}

const KIRO_HOOK_FILE_NAME: &str = "hachimodock-status.json";
fn classify_kiro_detection(
    has_install: bool,
    hooks_registered: bool,
) -> (bool, bool, &'static str, String) {
    if !has_install {
        return (
            false,
            false,
            "not_found",
            "当前没有发现 Kiro IDE、Kiro CLI 或 ~/.kiro 本地配置。".to_string(),
        );
    }
    if hooks_registered {
        // Hooks are Kiro's only transport, so registered hooks mean the
        // channel is fully usable for state following.
        return (
            true,
            true,
            "ready",
            "Kiro 状态 Hook 已就绪，可跟随状态与气泡；暂不支持按键语音输入。".into(),
        );
    }
    (
        true,
        false,
        "needs_hook",
        "已检测到 Kiro。跟随后客户端会在 ~/.kiro/hooks 写入状态 Hook。".into(),
    )
}
fn find_kiro_app(home: Option<&Path>) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let mut candidates = vec![PathBuf::from("/Applications/Kiro.app")];
        if let Some(home) = home {
            candidates.push(home.join("Applications/Kiro.app"));
        }
        if let Some(found) = candidates.into_iter().find(|path| path.is_dir()) {
            return Some(found);
        }
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let candidate = local.join("Programs").join("Kiro").join("Kiro.exe");
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    let _ = home;
    None
}
fn detect_desktop_work_agent(id: &str, name: &str, apps: &[&str]) -> DetectedAgent {
    let home = get_home_dir().ok();
    #[cfg(target_os = "macos")]
    let roots = macos_application_directories(home.as_deref());
    #[cfg(windows)]
    let roots: Vec<_> = [std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("Programs")),
        std::env::var_os("ProgramFiles").map(PathBuf::from)].into_iter().flatten().collect();
    #[cfg(target_os = "linux")]
    let roots = vec![PathBuf::from("/opt")];
    let app = roots.iter().flat_map(|root| apps.iter().map(move |app| {
        if cfg!(target_os = "macos") { root.join(format!("{app}.app")) }
        else if cfg!(windows) { root.join(app).join(format!("{app}.exe")) }
        else { root.join(app.to_lowercase()) }
    })).find(|path| path.exists());
    let config = if id == "trae" {
        home.as_ref().and_then(|root| [".trae-cn", ".trae"].iter()
            .map(|dir| root.join(dir)).find(|p| p.is_dir()))
    } else if id == "minimax" {
        minimax_desktop::activity_root(home.as_deref())
    } else if id == "qianwen-work" {
        if cfg!(target_os = "macos") {
            home.as_ref().and_then(|root| {
                ["Library/Application Support/QwenWorkCN", "Library/Application Support/QwenWork"]
                    .iter()
                    .map(|dir| root.join(dir))
                    .find(|p| p.is_dir())
                    .or_else(|| Some(root.join("Library/Application Support/QwenWorkCN")))
            })
        } else {
            let candidates: Vec<PathBuf> = [
                std::env::var_os("APPDATA").map(PathBuf::from),
                std::env::var_os("LOCALAPPDATA").map(PathBuf::from),
            ]
            .into_iter()
            .flatten()
            .flat_map(|root| [root.join("QwenWorkCN"), root.join("QwenWork")])
            .collect();
            let found = candidates.iter().find(|p| p.is_dir()).cloned();
            found.or_else(|| candidates.into_iter().next())
        }
    } else if id == "qoder" {
        home.as_ref().and_then(|root| [".qoder-cn", ".qoder"].iter()
            .map(|dir| root.join(dir)).find(|p| p.is_dir()))
            .or_else(|| {
                if cfg!(target_os = "macos") {
                    home.as_ref().and_then(|root| [
                        "Library/Application Support/com.qodercn.app.stable",
                        "Library/Application Support/com.qoder.app.stable",
                    ].iter().map(|dir| root.join(dir)).find(|p| p.is_dir()))
                } else if cfg!(windows) {
                    std::env::var_os("APPDATA").and_then(|p| {
                        let base = PathBuf::from(p);
                        ["com.qodercn.app.stable", "com.qoder.app.stable"].iter()
                            .map(|dir| base.join(dir)).find(|path| path.is_dir())
                    })
                } else {
                    None
                }
            })
    } else if cfg!(target_os = "macos") {
        home.map(|root| root.join("Library/Application Support/DoubaoWork"))
    } else { std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("DoubaoWork")) };
    let activity = if id == "qoder" {
        config.as_ref()
            .map(|p| p.join("logs").join("sessions"))
            .filter(|p| p.is_dir())
    } else {
        None
    };
    let detected = app.is_some() || config.as_ref().is_some_and(|p| p.is_dir());
    DetectedAgent {
        id: id.into(), label: name.into(), detected, ready: detected,
        status: if detected {"detected"} else {"missing"}.into(),
        detail: format!("跟随 {name} 的会话状态，向当前对话输入语音。"),
        command_path: app.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        config_path: config.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        activity_path: activity.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        can_sync_hook: detected && (id == "trae" || id == "qoder"),
    }
}

fn detect_kiro() -> DetectedAgent {
    let home = get_home_dir().ok();
    let kiro_dir = home.as_ref().map(|path| path.join(".kiro"));
    let has_config_dir = kiro_dir.as_ref().is_some_and(|path| path.is_dir());
    let hooks_path = kiro_dir
        .as_ref()
        .map(|path| path.join("hooks").join(KIRO_HOOK_FILE_NAME));
    let hooks_registered = hooks_path.as_ref().is_some_and(|path| {
        fs::read_to_string(path).is_ok_and(|text| text.contains("kiro-hook.js"))
    });
    let app = find_kiro_app(home.as_deref());
    let cli = find_agent_executable(
        "kiro-cli",
        home.as_deref(),
        &[".local/bin/kiro-cli", ".local/bin/kiro-cli.exe"],
        "kiro-cli.exe",
    );
    let (detected, ready, status, detail) =
        classify_kiro_detection(has_config_dir || app.is_some() || cli.is_some(), hooks_registered);
    DetectedAgent {
        id: "kiro".to_string(),
        label: "Kiro".to_string(),
        detected,
        ready,
        status: status.to_string(),
        detail,
        command_path: cli
            .or_else(|| app.map(|path| path.to_string_lossy().into_owned()))
            .unwrap_or_default(),
        config_path: hooks_path
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        activity_path: kiro_dir
            .map(|path| path.join("sessions").to_string_lossy().into_owned())
            .unwrap_or_default(),
        can_sync_hook: has_config_dir,
    }
}

fn classify_cursor_detection(
    cli_path: Option<&str>,
    has_config_dir: bool,
    hooks_registered: bool,
) -> (bool, bool, &'static str, String) {
    if cli_path.is_none() && !has_config_dir {
        return (
            false,
            false,
            "not_found",
            "当前没有发现 Cursor hooks.json 或可识别的本地配置。".to_string(),
        );
    }
    if cli_path.is_some() && hooks_registered {
        return (
            true,
            true,
            "ready",
            "Cursor 状态跟随和 Agent CLI 均已就绪。".into(),
        );
    }
    (
        true,
        false,
        if hooks_registered { "state_only" } else { "needs_hook" },
        if hooks_registered {
            "可跟随 Cursor 状态。要使用语音输入，请安装并登录 Cursor Agent CLI。".into()
        } else if cli_path.is_some() {
            "已检测到 Cursor Agent CLI。请打开 Cursor 并同步状态 Hook。".into()
        } else {
            "已检测到 Cursor 本地配置，但还没有注册状态 hook，也没有 agent CLI。".to_string()
        },
    )
}

fn find_cursor_cli(home: Option<&Path>) -> Option<String> {
    if let Some(bin) = env::var_os("CURSOR_AGENT_BIN").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(bin.to_string_lossy().into_owned());
    }
    #[cfg(windows)]
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for dir in ["cursor-agent", "Programs/cursor-agent"] {
            for name in ["cursor-agent.exe", "cursor-agent.cmd", "agent.exe", "agent.cmd"] {
                let candidate = local.join(dir).join(name);
                if candidate.is_file() {
                    return Some(candidate.to_string_lossy().into_owned());
                }
            }
        }
    }
    find_agent_executable(
        "cursor-agent", home,
        &[".local/bin/cursor-agent", ".cursor/bin/cursor-agent", ".local/bin/agent",
          ".local/bin/agent.exe", ".local/bin/agent.cmd", ".local/bin/cursor-agent.cmd",
          ".local/bin/cursor-agent.exe", ".cursor/bin/agent"],
        "cursor-agent.exe",
    )
}

fn detect_cursor() -> DetectedAgent {
    let home = get_home_dir().ok();
    let cursor_dir = home.as_ref().map(|path| path.join(".cursor"));
    let has_config_dir = cursor_dir.as_ref().is_some_and(|path| path.is_dir());
    let hooks_path = cursor_dir.as_ref().map(|path| path.join("hooks.json"));
    let hooks_registered = hooks_path.as_ref().is_some_and(|path| {
        fs::read_to_string(path).is_ok_and(|text| text.contains("cursor-hook.js"))
    });
    let cli = find_cursor_cli(home.as_deref());
    let (detected, ready, status, detail) =
        classify_cursor_detection(cli.as_deref(), has_config_dir, hooks_registered);
    DetectedAgent {
        id: "cursor-agent".to_string(),
        label: "Cursor".to_string(),
        detected,
        ready,
        status: status.to_string(),
        detail,
        command_path: cli.unwrap_or_default(),
        config_path: hooks_path
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        activity_path: cursor_dir
            .map(|path| path.join("projects").to_string_lossy().into_owned())
            .unwrap_or_default(),
        can_sync_hook: has_config_dir,
    }
}

// Detection only inspects metadata. Do not follow links or Windows junctions
// when looking for an installation or a profile's activity log.
fn mico_metadata(path: &Path) -> Option<fs::Metadata> {
    let meta = fs::symlink_metadata(path).ok()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return None; } // FILE_ATTRIBUTE_REPARSE_POINT
    }
    (!meta.file_type().is_symlink()).then_some(meta)
}

fn mico_daemon_log(root: &Path) -> Option<PathBuf> {
    let profiles = root.join("profiles");
    if !mico_metadata(&profiles)?.is_dir() { return None; }
    fs::read_dir(profiles).ok()?
        .filter_map(Result::ok)
        .filter(|entry| mico_metadata(&entry.path()).is_some_and(|meta| meta.is_dir()))
        .filter_map(|entry| {
            let file = entry.path().join("daemon.log");
            let meta = mico_metadata(&file)?;
            meta.is_file().then(|| (meta.modified().ok(), file))
        })
        .max()
        .map(|(_, file)| file)
}

fn detect_pi() -> DetectedAgent {
    let detected = bridge_log_worker::pi::installed();
    DetectedAgent {
        id: "pi".into(),
        label: "Pi".into(),
        detected,
        ready: detected,
        status: if detected { "ready" } else { "not_found" }.into(),
        detail: if detected {
            "只读跟随 Pi 编码会话，今日 Token 计入组件的 Agent 用量，暂不支持语音输入"
        } else {
            "尚未找到 Pi 会话目录"
        }.into(),
        command_path: String::new(),
        config_path: String::new(),
        activity_path: String::new(),
        can_sync_hook: false,
    }
}

#[cfg(any(windows, test))]
fn mico_desktop_in(programs: &Path) -> Option<PathBuf> {
    ["@micodesktop", "MiCo", "MiCo Desktop"].iter().find_map(|name| {
        let dir = programs.join(name);
        if !mico_metadata(&dir)?.is_dir() { return None; }
        let desktop = dir.join("MiCo.exe");
        if !mico_metadata(&desktop)?.is_file() { return None; }
        let resources = dir.join("resources");
        let bin = resources.join("bin");
        if !mico_metadata(&resources)?.is_dir() || !mico_metadata(&bin)?.is_dir() {
            return None;
        }
        mico_metadata(&bin.join("mico.exe"))?.is_file().then_some(desktop)
    })
}

fn mico_detection(root: Option<&Path>, desktop: Option<PathBuf>) -> DetectedAgent {
    let path = root.and_then(mico_daemon_log);
    let (status, detail) = if path.is_some() {
        ("ready", "跟随 MiCo Desktop 任务状态")
    } else if desktop.is_some() {
        ("runtime_unavailable", "已安装 MiCo Desktop，后台服务尚未就绪。请打开 MiCo 并启动一次任务后重新扫描。")
    } else {
        ("not_found", "尚未找到 MiCo Desktop 或本地运行日志。")
    };
    DetectedAgent {
        id: "mico".into(),
        label: "MiCO".into(),
        detected: desktop.is_some() || path.is_some(),
        ready: path.is_some(),
        status: status.into(),
        detail: detail.into(),
        command_path: desktop.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        config_path: root.filter(|p| mico_metadata(p).is_some_and(|m| m.is_dir()))
            .map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        activity_path: path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
        can_sync_hook: false,
    }
}

fn detect_mico() -> DetectedAgent {
    let root = std::env::var_os("MICO_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| get_home_dir().ok().map(|home| home.join(".mico")));
    #[cfg(windows)]
    let desktop = {
        let local = env::var_os("LOCALAPPDATA").map(PathBuf::from);
        [
            local.as_ref().map(|p| p.join("Programs")),
            local,
            env::var_os("ProgramFiles").map(PathBuf::from),
            env::var_os("ProgramFiles(x86)").map(PathBuf::from),
        ].into_iter().flatten().filter(|p| p.is_absolute()).find_map(|p| mico_desktop_in(&p))
    };
    #[cfg(not(windows))]
    let desktop = None;
    mico_detection(root.as_deref(), desktop)
}

fn detect_opencode() -> DetectedAgent {
    let home = get_home_dir().ok();
    let config_dir = home.as_ref().map(|path| path.join(".config").join("opencode"));
    let data_dir = home.as_ref().map(|path| path.join(".local").join("share").join("opencode"));
    let server_url = std::env::var("OPENCODE_SERVER_URL")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());
    let cli = find_agent_executable(
        "opencode",
        home.as_deref(),
        &[".opencode/bin/opencode", ".local/bin/opencode", ".local/bin/opencode.exe"],
        "opencode.exe",
    );
    let detected = server_url.is_some()
        || cli.is_some()
        || config_dir.as_ref().is_some_and(|path| path.is_dir())
        || data_dir.as_ref().is_some_and(|path| path.is_dir());
    DetectedAgent {
        id: "opencode".to_string(),
        label: "OpenCode".to_string(),
        detected,
        ready: detected,
        status: if detected { "ready" } else { "not_found" }.to_string(),
        detail: if detected {
            "跟随 OpenCode V2 本地或远程会话状态"
        } else {
            "尚未检测到 OpenCode V2（可配置远程监控脚本上报）"
        }
        .to_string(),
        command_path: cli.unwrap_or_default(),
        config_path: config_dir
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default(),
        activity_path: server_url
            .or_else(|| data_dir.map(|path| path.to_string_lossy().into_owned()))
            .unwrap_or_default(),
        can_sync_hook: false,
    }
}

fn detect_hermes() -> DetectedAgent {
    let path = std::env::var_os("HERMES_HOME").map(PathBuf::from)
        .or_else(|| get_home_dir().ok().map(|home| home.join(".hermes")))
        .map(|home| home.join("state.db"));
    let detected = path.as_ref().is_some_and(|path| path.is_file());
    DetectedAgent {
        id: "hermes".into(),
        label: "Hermes Agent".into(),
        detected,
        ready: detected,
        status: if detected { "ready" } else { "not_found" }.into(),
        detail: if detected { "跟随 Hermes 会话状态" } else { "尚未找到 Hermes 会话数据库" }.into(),
        command_path: String::new(),
        config_path: String::new(),
        activity_path: path.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
        can_sync_hook: false,
    }
}

fn detect_antigravity() -> DetectedAgent {
    let home = get_home_dir().ok();
    let brain = home.as_ref().map(|home| home.join(".gemini/antigravity/brain"));
    let mut bin_dirs = home
        .iter()
        .flat_map(|home| [home.join(".local/bin"), home.join(".gemini/antigravity/bin")])
        .collect::<Vec<_>>();
    if let Some(path) = env::var_os("PATH") {
        bin_dirs.extend(env::split_paths(&path));
    }
    #[cfg(target_os = "windows")]
    if let Some(local) = env::var_os("LOCALAPPDATA") {
        bin_dirs.push(PathBuf::from(local).join("Microsoft/WindowsApps"));
    }
    let names: &[&str] = if cfg!(target_os = "windows") {
        &["agy.exe", "agy.cmd", "agy.bat"]
    } else {
        &["agy"]
    };
    let cli = bin_dirs
        .iter()
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file());
    #[cfg(target_os = "macos")]
    let desktop = macos_application_directories(home.as_deref()).into_iter()
        .any(|directory| directory.join("Antigravity.app/Contents/MacOS/Antigravity").is_file());
    #[cfg(not(target_os = "macos"))]
    let desktop = false;
    let detected = desktop || brain.as_ref().is_some_and(|path| {
        fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
    }) || cli.is_some();
    DetectedAgent {
        id: "antigravity".into(),
        label: "Antigravity".into(),
        detected,
        ready: detected,
        status: if detected { "ready" } else { "not_found" }.into(),
        detail: if desktop {
            "跟随状态与气泡，支持向当前可见对话追加语音草稿"
        } else if detected {
            "跟随 Antigravity 的会话状态与气泡"
        } else {
            "尚未找到 Antigravity 桌面版、CLI 或会话目录"
        }.into(),
        command_path: cli.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
        config_path: String::new(),
        activity_path: brain.map(|path| path.to_string_lossy().into_owned()).unwrap_or_default(),
        can_sync_hook: false,
    }
}

fn agent_available_on_host(id: &str) -> bool {
    #[cfg(target_os = "linux")]
    {
        static EXCLUSIONS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
        !EXCLUSIONS.get_or_init(|| serde_json::from_str(include_str!("../../src/lib/linux-agent-exclusions.json"))
            .expect("valid packaged agent exclusions")).iter().any(|entry| entry == id)
    }
    #[cfg(not(target_os = "linux"))]
    { let _ = id; true }
}

fn require_detected_follow_target(agent: &str) -> Result<(), String> {
    if !agent_available_on_host(agent) {
        return Err("当前系统没有此 Agent 的原生客户端".into());
    }
    if agent == "antigravity" && !detect_antigravity().detected {
        return Err("尚未检测到 Antigravity，请打开桌面版或创建会话后重新扫描。".into());
    }
    Ok(())
}

fn antigravity_monitor_enabled_env(profile: &BridgeProfileFile) -> &'static str {
    if profile.enabled_agents.iter().any(|id| id == "antigravity") && detect_antigravity().detected {
        "true"
    } else {
        "false"
    }
}

fn detect_local_agents_inner(devin_cloud_enabled: bool) -> Result<AgentDiscoveryResponse, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);

    let agents = vec![
        detect_claude_code(),
        detect_codex(),
        detect_openclaw(),
        detect_mimocode(),
        detect_dsh(),
        #[cfg(not(target_os = "linux"))]
        detect_workbuddy(),
        detect_devin(devin_cloud_enabled),
        detect_hermes(),
        detect_antigravity(),
        detect_cursor(),
        detect_kiro(),
        detect_opencode(),
        detect_mico(),
        orca::detect(),
        detect_pi(),
        #[cfg(not(target_os = "linux"))]
        detect_desktop_work_agent("doubao-work", "豆包工作", &["DoubaoWork"]),
        #[cfg(not(target_os = "linux"))]
        detect_desktop_work_agent("qianwen-work", "千问办公", &["QwenWorkCN", "QwenWork"]),
        #[cfg(not(target_os = "linux"))]
        detect_desktop_work_agent("minimax", "MiniMax Code", &["MiniMax Code", "MiniMax Agent"]),
        detect_desktop_work_agent("trae", "TRAE", &["Trae CN", "Trae"]),
        detect_desktop_work_agent("qoder", "Qoder", &["Qoder CN", "Qoder"]),
    ];

    Ok(AgentDiscoveryResponse {
        scanned_at: now,
        agents,
    })
}

#[tauri::command]
async fn detect_local_agents(
    app: tauri::AppHandle,
) -> Result<AgentDiscoveryResponse, String> {
    let devin_cloud_enabled = app
        .path()
        .app_data_dir()
        .ok()
        .is_some_and(|path| devin_cloud::config_enabled(&path));
    tauri::async_runtime::spawn_blocking(move || detect_local_agents_inner(devin_cloud_enabled))
        .await
        .map_err(|error| format!("Agent detection worker failed: {error}"))?
}

#[tauri::command]
async fn devin_cloud_get_config(
    app: tauri::AppHandle,
) -> Result<devin_cloud::ConfigResponse, String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "配置目录不可用".to_string())?;
    tauri::async_runtime::spawn_blocking(move || devin_cloud::get_config(&app_data_dir))
        .await
        .map_err(|_| "Devin 配置读取失败".to_string())?
}

#[tauri::command]
async fn devin_cloud_save_config(
    app: tauri::AppHandle,
    token: Option<String>,
    org_id: String,
    enabled: bool,
) -> Result<(), String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "配置目录不可用".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        devin_cloud::save_config(&app_data_dir, token, org_id, enabled)
    })
    .await
    .map_err(|_| "Devin 配置保存失败".to_string())?
}

#[tauri::command]
async fn devin_cloud_test(app: tauri::AppHandle) -> Result<devin_cloud::TestResponse, String> {
    let app_data_dir = app
        .path()
        .app_data_dir()
        .map_err(|_| "配置目录不可用".to_string())?;
    tauri::async_runtime::spawn_blocking(move || devin_cloud::test_connection(&app_data_dir))
        .await
        .map_err(|_| "Devin 连接测试失败".to_string())
}

/// Download raw bytes from a URL on the Rust side, bypassing plugin-http's
/// `new Headers(responseHeaders)` path which throws `TypeError` when the
/// server returns header values containing bytes > 0xFF (e.g. non-ASCII
/// `Content-Disposition` filenames from Volcano TOS CDN).
#[tauri::command]
async fn download_bytes(url: String, timeout_ms: Option<u64>, max_bytes: Option<u64>) -> Result<Vec<u8>, String> {
    eprintln!("[download_bytes] GET");
    let started = std::time::Instant::now();
    let timeout_ms = timeout_ms.unwrap_or(120_000).clamp(1, 120_000);
    let mut diagnostic = generation_diagnostics::Record::new("download", timeout_ms);
    let result = async {
        let parsed = llm_network::validate_public_download_url(&url)?;
        let client = llm_network::download_client(Duration::from_millis(timeout_ms))?;
        diagnostic.phase = "request_wait".into();
        let response = client
            .get(parsed)
            .send().await
            .map_err(|e| diagnostic.transport_error(&e))?;
        let status = response.status();
        diagnostic.headers(&response);
        if !status.is_success() {
            diagnostic.outcome = "http_error".into();
            return Err(format!(
                "素材下载失败（HTTP {}）",
                status.as_u16()
            ));
        }
        let bytes = generation_http::read_download_bytes(response, &mut diagnostic, max_bytes).await?;
        diagnostic.phase = "complete".into();
        diagnostic.outcome = "success".into();
        Ok(bytes)
    }.await;
    if diagnostic.outcome == "pending" { diagnostic.outcome = "configuration_error".into(); }
    diagnostic.elapsed_ms = started.elapsed().as_millis() as u64;
    generation_diagnostics::persist_local(&diagnostic);
    match &result {
        Ok(bytes) => eprintln!(
            "[download_bytes] OK {} bytes in {} ms",
            bytes.len(),
            started.elapsed().as_millis()
        ),
        Err(e) => eprintln!(
            "[download_bytes] ERR in {} ms: {e}",
            started.elapsed().as_millis()
        ),
    }
    result.map_err(|hint| diagnostic.encode_error(&hint))
}

/// Run a text-based HTTP request on the Rust side so the desktop app does not
/// depend on WebView CORS or JS-side plugin probing for avatar-generation APIs.
#[tauri::command]
async fn http_request_text(
    url: String,
    method: Option<String>,
    headers_json: Option<String>,
    body: Option<String>,
    timeout_ms: Option<u64>,
    diagnostic_stage: Option<String>,
) -> Result<HttpTextResponse, String> {
    let method = if method.as_deref().unwrap_or("").trim().is_empty() {
        "GET".to_string()
    } else {
        method.clone().unwrap().trim().to_uppercase()
    };
    let url = url.trim().to_string();
    if url.is_empty() {
        return Err("http_request_text: url is required".to_string());
    }

    let headers: HashMap<String, String> = match headers_json {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(&raw).map_err(|_| "请求头格式无效".to_string())?
        }
        _ => HashMap::new(),
    };

    // Never log URLs: provider/CDN queries can carry signed credentials.
    eprintln!("[http_request_text] request");
    let started = std::time::Instant::now();
    let timeout_ms = generation_http::request_timeout_ms(timeout_ms, diagnostic_stage.as_deref(), &method);
    let mut diagnostic = generation_diagnostics::Record::new(diagnostic_stage.as_deref().unwrap_or("other"), timeout_ms);
    let result: Result<HttpTextResponse, String> = async {
        let parsed = llm_network::validate_http_url(&url)?;
        let client = llm_network::client(Duration::from_millis(timeout_ms))?;

        let req_method = reqwest::Method::from_bytes(method.as_bytes())
            .map_err(|_| "请求方法无效".to_string())?;
        let mut request = client.request(req_method.clone(), parsed);

        for (name, value) in headers {
            let value = service_credentials::resolve_service_header(&name, &value, &url)?;
            request = request.header(&name, value);
        }
        if let Some(body) = body {
            request = request.body(body);
        }

        diagnostic.phase = "request_wait".into();
        let response = request.send().await.map_err(|e| diagnostic.transport_error(&e))?;
        let status = response.status();
        diagnostic.headers(&response);
        let body = generation_http::read_text_bounded(response, &mut diagnostic).await?;
        diagnostic.phase = "complete".into();
        if !status.is_success() { diagnostic.error_body_id(&body); }
        diagnostic.finish(started, if status.is_success() { "success" } else { "http_error" });

        Ok(HttpTextResponse {
            status: status.as_u16(),
            ok: status.is_success(),
            body: service_credentials::redact_service_values(body),
            diagnostic: diagnostic.clone(),
        })
    }.await;

    if result.is_err() {
        if diagnostic.outcome == "pending" { diagnostic.outcome = "configuration_error".into(); }
        diagnostic.elapsed_ms = started.elapsed().as_millis() as u64;
    }
    if diagnostic.stage != "other" {
        generation_diagnostics::persist_local(&diagnostic);
    }

    match &result {
        Ok(response) => eprintln!(
            "[http_request_text] status {} in {} ms",
            response.status,
            started.elapsed().as_millis()
        ),
        Err(e) => eprintln!(
            "[http_request_text] failed in {} ms: {e}",
            started.elapsed().as_millis()
        ),
    }

    result.map_err(|hint| if diagnostic.stage == "other" { hint } else { diagnostic.encode_error(&hint) })
}

// ── Codex pet importer (M13.1) ──

#[tauri::command]
async fn check_ffmpeg_available() -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(|| Ok(codex_import::check_ffmpeg_available()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn list_codex_pets() -> Result<Vec<codex_import::CodexPetSummary>, String> {
    tauri::async_runtime::spawn_blocking(codex_import::list_codex_pets)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn import_codex_pet(
    app_handle: tauri::AppHandle,
    pet_id: String,
) -> Result<codex_import::CodexImportResult, String> {
    let app_local_data_dir = app_handle
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法解析 AppLocalData 目录: {}", e))?;
    tauri::async_runtime::spawn_blocking(move || {
        let imported = codex_import::import_codex_pet(&pet_id, &app_local_data_dir)?;
        usb_serial::prepare_p4_appearance(
            Path::new(&imported.appearance_dir),
            &app_local_data_dir,
        )?;
        Ok(imported)
    })
    .await
    .map_err(|e| e.to_string())?
}

// --- USB serial Tauri commands ---

#[tauri::command]
async fn usb_scan_devices(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<Vec<usb_serial::UsbDeviceInfo>, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || manager.scan_devices())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn usb_connect(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    port_name: String,
    rescan_only: Option<bool>,
) -> Result<usb_serial::UsbConnectionStatus, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ownership = manager.try_firmware_connection_guard()?;
        // Auto-connect can win the race after the renderer enumerates ports.
        // Inspect again under the same guard, before probing a different port
        // can retire the current reader and its push-to-talk session.
        if rescan_only == Some(true) {
            let current = manager.status();
            if current.reusable_for_rescan() {
                return Ok(current);
            }
        }
        let emitter = app_handle.clone();
        manager.connect(&port_name, move |topic, payload| {
            handle_incoming_usb_message(&emitter, topic, payload);
        })?;
        program_autostart::native::connected(&manager);
        Ok(manager.status())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn usb_appearance_serial_reset_required(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
) -> Result<bool, String> {
    usb_manager.appearance_serial_reset_required(&expected_board_device_id)
}

#[tauri::command]
async fn usb_recover_appearance_serial(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
) -> Result<usb_serial::UsbConnectionStatus, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ownership = manager.try_firmware_connection_guard()?;
        manager.recover_appearance_serial(&expected_board_device_id, move |topic, payload| {
            handle_incoming_usb_message(&app_handle, topic, payload);
        })?;
        Ok(manager.status())
    }).await.map_err(|_| "appearance_recovery_worker_failed".to_owned())?
}

#[tauri::command]
async fn usb_disconnect(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<(), String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ownership = manager.try_firmware_connection_guard()?;
        manager.disconnect();
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn usb_send_state(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    source: String,
    payload: serde_json::Value,
) -> Result<(), String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || manager.send_state(&source, &payload))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn usb_send_speech(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    text: String,
    expected_board_device_id: Option<String>,
    expected_connection_id: Option<String>,
    expected_boot_id: Option<String>,
    request_receipt: Option<bool>,
) -> Result<(), String> {
    // Snapshot the latest known active state before injecting transient test speech.
    let owner = usb_manager.link_status();
    if !owner.connected
        || expected_boot_id.as_ref().is_some_and(|boot| boot != &owner.boot_id)
        || expected_board_device_id.as_ref().is_some_and(|board| board != &owner.board_device_id)
        || expected_connection_id.as_ref().is_some_and(|id| id != &owner.connection_id)
    {
        return Err("USB 设备连接已切换，请在当前设备上重试".into());
    }
    let generation = owner.connection_id.parse::<u64>().map_err(|_| "设备尚未完成连接")?;
    let board_device_id = &owner.board_device_id;
    if let Some((source, payload)) = usb_replay::load(&owner)
        .or_else(|| pick_best_usb_bridge_state(false, board_device_id))
        .or_else(|| pick_best_usb_bridge_state(true, board_device_id))
    {
        usb_replay::store(&owner, &source, &payload);
    }

    if request_receipt == Some(true) {
        let manager = usb_manager.inner().clone();
        let board = board_device_id.clone();
        tauri::async_runtime::spawn_blocking(move || manager.send_test_speech_confirmed(&board, generation, &text))
            .await.map_err(|_| "测试消息回执未确认。")??;
    } else {
        let manager = usb_manager.inner().clone();
        let board = board_device_id.clone();
        tauri::async_runtime::spawn_blocking(move || manager.send_test_speech_bound(&board, generation, &text))
            .await.map_err(|error| error.to_string())??;
    }

    // Test speech is transient feedback; replay latest active state multiple times
    // so the pet reliably returns to the previous lifecycle even on transient USB jitter.
    let manager = usb_manager.inner().clone();
    thread::spawn(move || {
        let mut elapsed_ms = 0u64;

        let sleep_to = |elapsed_ms: &mut u64, target_ms: u64| {
            if target_ms > *elapsed_ms {
                thread::sleep(Duration::from_millis(target_ms - *elapsed_ms));
                *elapsed_ms = target_ms;
            }
        };

        for target_ms in [1400u64, 3200u64, 5400u64] {
            sleep_to(&mut elapsed_ms, target_ms);
            if let Err(error) = replay_usb_active_state(&manager, &owner, generation) {
                eprintln!(
                    "[usb-forwarder] replay active after speech failed(at {} ms): {}",
                    target_ms, error
                );
            }
        }
    });

    Ok(())
}

#[tauri::command]
fn usb_bubble_pixels_ready(
    window: tauri::WebviewWindow,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    ready: bool,
    instance: String,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Bubble renderer belongs to main window".into());
    }
    let sink = if ready {
        Some(Arc::new(move |event: serde_json::Value| {
            let _ = window.emit("usb-bubble-render", event);
        }) as Arc<dyn Fn(serde_json::Value) + Send + Sync>)
    } else {
        None
    };
    let changed = usb_manager.set_bubble_renderer(&instance, sink.clone());
    if changed { lan_agent::bubble_pixels::set_renderer(&instance, sink); }
    if ready && !changed { return Err("Invalid bubble renderer instance".into()); }
    Ok(())
}
#[tauri::command]
async fn usb_send_bubble_pixels(
    window: tauri::WebviewWindow,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    frame: usb_serial::BubbleFrame,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Bubble renderer belongs to main window".into());
    }
    let manager = usb_manager.inner().clone();
    let lease = manager.reserve_bubble_worker(&frame)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _lease = lease;
        if frame.wifi {
            lan_agent::bubble_pixels::send(&manager, frame)
        } else {
            manager.send_bubble_pixels(frame)
        }
    })
    .await
    .map_err(|_| "BUBBLE_FALLBACK: worker stopped".to_string())?
}

#[tauri::command]
async fn usb_send_command(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    command: String,
) -> Result<(), String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || manager.send_command(&command))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
#[allow(non_snake_case)]
async fn usb_audio_capture_control(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    boardDeviceId: String,
    action: String,
) -> Result<(), String> {
    let action = action.trim().to_ascii_lowercase();
    if action != "start" && action != "stop" {
        return Err(format!(
            "invalid audio capture action '{action}', expected start|stop"
        ));
    }
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        manager.send_to_board(
            &boardDeviceId,
            "audio/control",
            &serde_json::json!({ "action": action }),
        )
    })
    .await
    .map_err(|error| error.to_string())?
}

// Produced by the existing offline scanner; the UI status poll never opens a port.
static USB_SCAN_STATE: std::sync::Mutex<&'static str> = std::sync::Mutex::new("scanning");

fn set_usb_scan_state(value: &'static str) {
    if let Ok(mut state) = USB_SCAN_STATE.lock() { *state = value; }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DesktopUsbStatus {
    #[serde(flatten)]
    status: usb_serial::UsbConnectionStatus,
    scan_state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sleep_wake: Option<serde_json::Value>,
}

#[tauri::command]
async fn usb_get_status(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<DesktopUsbStatus, String> {
    let sleep_wake = usb_manager.sleeping_device();
    let status = if sleep_wake.is_some() { usb_manager.status() } else { usb_manager.link_status() };
    let scan_state = if sleep_wake.is_some() { "sleeping" } else if status.connected { "connected" } else {
        *USB_SCAN_STATE.lock().map_err(|e| e.to_string())?
    };
    Ok(DesktopUsbStatus { status, scan_state, sleep_wake })
}

#[cfg(target_os = "macos")]
fn desktop_ble_target_file() -> Result<PathBuf,String> {
    Ok(get_home_dir()?.join(".claw-pet/ble-data-board"))
}

#[cfg(target_os = "macos")]
fn valid_ble_target(value: &str) -> bool {
    value.len() == 15 && value.starts_with("p4-") && value[3..].bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(target_os = "macos")]
fn desktop_ble_target() -> Option<String> {
    std::fs::read_to_string(desktop_ble_target_file().ok()?).ok().filter(|s| valid_ble_target(s))
}

#[tauri::command]
fn desktop_ble_setting(app: tauri::AppHandle, usb: tauri::State<'_,usb_serial::UsbSerialManager>,
                       board: Option<String>, enabled: Option<bool>) -> Result<serde_json::Value,String> {
    #[cfg(target_os = "macos")]
    {
        static UPDATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = UPDATE.lock().map_err(|_| "蓝牙设置繁忙")?;
        let mut target = desktop_ble_target();
        if let Some(on) = enabled {
            let id = board.as_deref().filter(|s|valid_ble_target(s)).ok_or("请先选择设备")?;
            if !on && target.as_deref().is_some_and(|current| current != id) {
                return Err("当前蓝牙设备已变化，请重新读取。".into());
            }
            target = on.then(|| id.to_owned());
            let path = desktop_ble_target_file()?;
            let parent = path.parent().ok_or("无法保存蓝牙设置")?;
            ensure_private_directory(parent)?;
            let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e|e.to_string())?;
            std::io::Write::write_all(&mut file,target.as_deref().unwrap_or("").as_bytes()).map_err(|e|e.to_string())?;
            file.persist(path).map_err(|e|e.to_string())?;
            if on && BLE_TRANSPORT.get().is_none() {
                start_ble_transport(app, usb.inner().clone());
            }
            if let Some(link) = BLE_TRANSPORT.get() { link.set_target(target.clone()); }
        }
        let ble_status = BLE_TRANSPORT.get().map(|t| t.status());
        let connected = ble_status.as_ref().is_some_and(|s| s.secure_bonded) && target.is_some();
        let pairing_removed = ble_status.as_ref().is_some_and(|s| s.pairing_removed) && !connected;
        Ok(serde_json::json!({
            "supported": true,
            "target": target,
            "connected": connected,
            "pairingRemoved": pairing_removed,
        }))
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (app,usb,board,enabled); Ok(serde_json::json!({"supported":false})) }
}

#[tauri::command]
fn open_system_bluetooth_settings() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        command_for_host("open")
            .arg("x-apple.systempreferences:com.apple.BluetoothSettings")
            .spawn()
            .map_err(|e| format!("无法打开系统蓝牙设置：{e}"))?;
        Ok(())
    }
    #[cfg(windows)]
    {
        command_for_host("explorer.exe")
            .arg("ms-settings:bluetooth")
            .spawn()
            .map_err(|e| format!("无法打开系统蓝牙设置：{e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err("当前系统暂不支持直接打开蓝牙设置".into())
    }
}

pub(crate) fn assist_bluetooth_keyboard_after_config(
    app: &tauri::AppHandle,
    usb: &usb_serial::UsbSerialManager,
    request: &serde_json::Value,
    reply: &mut serde_json::Value,
) {
    #[cfg(target_os = "macos")]
    {
        let pair_action = request
            .get("pairAction")
            .or_else(|| request.pointer("/conditional/pairAction"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let explicit_enable = request.get("enabled").and_then(|v| v.as_bool()) == Some(true)
            || request.get("setEnabled").and_then(|v| v.as_bool()) == Some(true)
            || request.pointer("/conditional/setEnabled").and_then(|v| v.as_bool()) == Some(true)
            || matches!(pair_action, "open" | "data-on");
        let explicit_disable = request.get("enabled").and_then(|v| v.as_bool()) == Some(false)
            || request.get("setEnabled").and_then(|v| v.as_bool()) == Some(false)
            || request.pointer("/conditional/setEnabled").and_then(|v| v.as_bool()) == Some(false);
        let connected = reply.get("connected").and_then(|v| v.as_bool()) == Some(true)
            || reply.get("dataConnected").and_then(|v| v.as_bool()) == Some(true);
        let waiting_keyboard = reply.get("enabled").and_then(|v| v.as_bool()) == Some(true)
            && !connected
            && (reply.get("pairing").and_then(|v| v.as_bool()) == Some(true)
                || reply.get("paired").and_then(|v| v.as_bool()) == Some(true));

        if connected {
            if let Some(link) = BLE_TRANSPORT.get() {
                link.clear_pairing_removed();
                link.stop_keyboard_assist();
            }
        } else if pair_action == "forget" {
            if let Some(link) = BLE_TRANSPORT.get() {
                link.clear_pairing_removed();
                link.stop_keyboard_assist();
            }
        } else if explicit_disable {
            if let Some(link) = BLE_TRANSPORT.get() {
                link.stop_keyboard_assist();
            }
        } else if explicit_enable {
            if BLE_TRANSPORT.get().is_none() {
                start_ble_transport(app.clone(), usb.clone());
            }
            if let Some(link) = BLE_TRANSPORT.get() {
                link.request_keyboard_assist(Duration::from_secs(35), true);
            }
        } else if waiting_keyboard {
            if BLE_TRANSPORT.get().is_none() {
                start_ble_transport(app.clone(), usb.clone());
            }
            if let Some(link) = BLE_TRANSPORT.get() {
                link.request_keyboard_assist(Duration::from_secs(12), false);
            }
        }

        let pairing_removed = BLE_TRANSPORT
            .get()
            .is_some_and(|t| t.status().pairing_removed)
            && !connected;
        if pairing_removed {
            if let Some(obj) = reply.as_object_mut() {
                obj.insert("hostPairingRemoved".to_string(), serde_json::json!(true));
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, usb, request, reply);
    }
}

#[cfg(target_os = "macos")]
static BLE_TRANSPORT: OnceLock<Arc<ble_transport::imp::BleTransport>> = OnceLock::new();
#[cfg(target_os = "macos")]
static LAST_BLE_BIND_AT_MS: AtomicU64 = AtomicU64::new(0);
#[cfg(target_os = "macos")]
const BLE_BIND_RETRY_MS: u64 = 3_000;

#[cfg(target_os = "macos")]
fn send_ble_bind_for_generation(usb: &usb_serial::UsbSerialManager, generation: u64) {
    if usb.status().connected || usb.prefers_wifi() || generation == 0 {
        return;
    }
    let desktop_id = sync_usb_desktop_device_id(usb).unwrap_or_default();
    let bind = serde_json::json!({
        "topic": "bind",
        "payload": { "desktopDeviceId": desktop_id },
    });
    if let (Some(t), Ok(line)) = (BLE_TRANSPORT.get(), serde_json::to_string(&bind)) {
        LAST_BLE_BIND_AT_MS.store(current_timestamp_ms(), Ordering::Release);
        if let Err(err) = t.send_line_bound(generation, &line) {
            eprintln!("[ble] bind send failed: {err}");
        }
    }
}

#[cfg(target_os = "macos")]
fn ensure_ble_bind_when_usb_idle(usb: &usb_serial::UsbSerialManager, now_ms: u64) {
    if usb.status().connected || usb.prefers_wifi() {
        return;
    }
    if let Some(t) = BLE_TRANSPORT.get() {
        let status = t.status();
        if status.secure_bonded && status.generation != 0 && status.hello.is_none() {
            let last_ms = LAST_BLE_BIND_AT_MS.load(Ordering::Acquire);
            if now_ms.saturating_sub(last_ms) >= BLE_BIND_RETRY_MS {
                send_ble_bind_for_generation(usb, status.generation);
            }
        }
    }
}

#[cfg(target_os = "macos")]
struct MacBleBackend(Arc<ble_transport::imp::BleTransport>);

#[cfg(target_os = "macos")]
impl usb_serial::BleLinkBackend for MacBleBackend {
    fn status(&self) -> usb_serial::UsbConnectionStatus {
        let s = self.0.status();
        if !s.secure_bonded {
            return usb_serial::UsbSerialManager::ble_status_from_hello(0, &serde_json::Value::Null);
        }
        match s.hello.as_ref() {
            Some(hello) => usb_serial::UsbSerialManager::ble_status_from_hello(s.generation, hello),
            None => usb_serial::UsbSerialManager::ble_status_from_hello(0, &serde_json::Value::Null),
        }
    }

    fn send_line_bound(&self, generation: u64, line: &str) -> Result<(), String> {
        self.0.send_line_bound(generation, line)
    }

    fn verify_current_board(&self, board: &str, generation: u64) -> Result<(), String> {
        self.0.verify_current_board(board, generation)
    }

    fn clear_tx_queue(&self) {
        self.0.clear_tx_queue();
    }
}

#[cfg(target_os = "macos")]
fn start_ble_transport(
    app_handle: tauri::AppHandle,
    usb_manager: usb_serial::UsbSerialManager,
) {
    // Settings and keyboard-assist paths can both start the transport; a second
    // instance would silently replace the USB manager's BLE backend.
    static INIT: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _init = INIT.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if BLE_TRANSPORT.get().is_some() {
        return;
    }
    let emitter_line = app_handle.clone();
    let usb_line = usb_manager.clone();
    let emitter_ev = app_handle.clone();
    let usb_ev = usb_manager.clone();

    let transport = Arc::new(ble_transport::imp::BleTransport::new(
        move |generation, line| {
            let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&line) else {
                return;
            };
            let Some(topic) = parsed.get("topic").and_then(serde_json::Value::as_str) else {
                return;
            };
            let topic = topic.to_string();
            let mut payload = parsed
                .get("payload")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            // Transport identity is native metadata. A BLE message may not
            // supply a synthetic USB navigation scope or a retired generation.
            if let Some(object) = payload.as_object_mut() {
                object.remove("_nativeUsbScope");
                object.remove("_nativeBleGeneration");
                if topic == "input/event" {
                    object.insert("_nativeBleGeneration".into(), generation.to_string().into());
                }
            }
            if !usb_line.handle_ble_message(generation, &topic, &payload) {
                return;
            }

            if topic == "hello" {
                // Immediately send a heartbeat carrying host local clock + wasmUv
                // so time-dependent widgets (e.g. Hope Train) calibrate right away.
                let _ = usb_line.send(
                    "system/heartbeat",
                    &serde_json::json!({ "tsMs": current_timestamp_ms() }),
                );
                if !usb_line.status().connected {
                    let _ = forward_current_state_after_usb_connect(&usb_line);
                }
            }
            if !usb_line.status().connected && topic != "wasm/uv_request" {
                handle_incoming_usb_message(&emitter_line, topic, payload);
            }
        },
        move |event| match event {
            ble_transport::imp::BleEvent::Connected => client_activity::native("ble", "connected", "ok"),
            ble_transport::imp::BleEvent::Secure(generation) => {
                client_activity::native("ble", "secure", "info");
                // Only send bind immediately when USB is idle; while physical USB owns
                // the board, `ensure_ble_bind_when_usb_idle` self-heals once USB unplugs.
                LAST_BLE_BIND_AT_MS.store(0, Ordering::Release);
                if !usb_ev.status().connected {
                    send_ble_bind_for_generation(&usb_ev, generation);
                }
            }
            ble_transport::imp::BleEvent::Disconnected(old_generation) => {
                client_activity::native("ble", "disconnected", "info");
                LAST_BLE_BIND_AT_MS.store(0, Ordering::Release);
                usb_ev.ble_disconnected(old_generation);
                if !usb_ev.status().connected {
                    let _ = emitter_ev.emit("usb-disconnected", ());
                }
            }
            ble_transport::imp::BleEvent::PairingRemoved => {
                client_activity::native("ble", "pairing_removed", "info");
                eprintln!("[ble] peer removed pairing information; re-pairing required in macOS Bluetooth settings");
            }
        },
    ));
    let _ = BLE_TRANSPORT.set(transport.clone());
    agent_session_feed::bridge_changes::binding_changed();
    usb_manager.set_ble_backend(Arc::new(MacBleBackend(transport.clone())));
    transport.start_central();
}

/// Query or set the board's master volume. Any uncertain result requires a
/// fresh query; this command never replays a set on timeout or reconnect.
#[tauri::command]
async fn usb_device_volume(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
    volume: Option<u8>,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        manager.device_volume(&expected_board_device_id, volume)
    })
    .await
    .map_err(|_| "audio_volume_result_unknown_refresh_required: worker failed".to_string())?
}

/// Remote-set the device's screen page (main | app). Forwards via USB serial
/// as topic "control/screen-page" with {"page": "<value>"}. Used as both a
/// recovery hatch (when widget OTA leaves the device stuck on app) and a
/// diagnostic tool (success implies file-write + renderer alive; failure
/// implies the renderer layer is stuck).
fn validate_bubble_opacity(opacity: u8) -> Result<u8, String> {
    if !(40..=100).contains(&opacity) {
        return Err("气泡透明度仅支持 40% 到 100% 之间的整数".to_string());
    }
    Ok(opacity)
}

#[tauri::command]
async fn component_activity_control(
    component_id: String, action: String, mode: Option<service_lifecycle::Mode>, idle_days: Option<u8>,
) -> Result<serde_json::Value, String> {
    tauri::async_runtime::spawn_blocking(move || activity_lifecycle::control(&component_id, &action, mode, idle_days))
        .await.map_err(|_| "本机统计任务中断".to_owned())?
}

#[tauri::command]
async fn component_keyboard_view(
    window: tauri::WebviewWindow,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    action: String,
) -> Result<serde_json::Value, String> {
    if window.label() != "main" {
        return Err("请在 HachimoDock 主窗口设置键盘检测".into());
    }
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogResult};
        use component_desktop_input::keyboard_view;
        match action.as_str() {
            "status" => {}
            "disable" => keyboard_view::disable()?,
            "enable" => {
                if !matches!(window.is_visible(), Ok(true)) || !matches!(window.is_focused(), Ok(true)) {
                    return Err("请返回 HachimoDock 设置后开启键盘检测".into());
                }
                let target = keyboard_view::authorization_target(&usb)?;
                let result = window.dialog().message("允许键盘检测一直保持开启，直到你主动关闭？切到其他应用时，按键反馈也能显示在这台已连接的设备上。组件只收到敲击次数。")
                    .title("开启键盘检测")
                    .buttons(MessageDialogButtons::OkCancelCustom("开启".into(), "取消".into()))
                    .blocking_show_with_result();
                if matches!(&result, MessageDialogResult::Custom(value) if value == "开启")
                    || matches!(result, MessageDialogResult::Ok)
                {
                    keyboard_view::authorize(&usb, target)?;
                }
            }
            _ => return Err("无效的键盘检测操作".into()),
        }
        Ok(keyboard_view::status())
    }).await.map_err(|_| "键盘检测设置未完成".to_owned())?
}

#[tauri::command]
async fn component_desktop_input(
    window: tauri::WebviewWindow,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    widget_id: String,
    expected_board_device_id: String,
    action: String,
    text: Option<String>,
    expected_key_session: Option<String>,
) -> Result<serde_json::Value, String> {
    let usb = usb_manager.inner().clone();
    let received = std::time::Instant::now();
    tauri::async_runtime::spawn_blocking(move || {
        if action == "key" {
            // Use the invoking webview, never a label or focus supplied by JS.
            // Discard delayed events after one input transport deadline.
            return component_desktop_input::send_key(
                &usb, &widget_id, &expected_board_device_id, text.as_deref(),
                expected_key_session.as_deref(),
                || window.label() == "main"
                    && matches!(window.is_visible(), Ok(true))
                    && matches!(window.is_minimized(), Ok(false))
                    && matches!(window.is_focused(), Ok(true))
                    && received.elapsed() < std::time::Duration::from_millis(600),
            );
        }
        component_desktop_input::command(usb, widget_id, expected_board_device_id, action, text)
    }).await.map_err(|_| "组件输入任务中断".to_owned())?
}

#[tauri::command]
async fn wasm_component_config_read(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    widget_id: String,
    slots: Vec<u8>,
    layout: Option<String>,
    expected_board_device_id: Option<String>,
) -> Result<serde_json::Value, String> {
    if !component_extension::valid_id(&widget_id) {
        return Err("组件 ID 无效".into());
    }
    let home = get_home_dir()?;
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let local = wasm_config::load_local(&home, &widget_id, layout.as_deref())?;
        let Some(board) = expected_board_device_id.as_deref().filter(|id| !id.trim().is_empty()) else {
            return Ok(serde_json::json!({
                "slots": local, "deviceSynced": false, "deviceSupported": false, "transport": "offline"
            }));
        };
        let usb_status = manager.link_status();
        let (live, device_supported, transport) = if usb_status.connected {
            if usb_status.capabilities["widgetWasmConfig"] == wasm_config::ENGINE {
                match manager.get_wasm_config_slots(
                    Some(board),
                    &widget_id,
                    &slots,
                ) {
                    Ok(slots) => (Some(slots), true, "usb"),
                    Err(_) => (None, true, "usb"),
                }
            } else {
                (None, false, "usb")
            }
        } else {
            match lan_agent::get_wasm_config_slots(
                Some(board),
                &widget_id,
                &slots,
            ) {
                Ok(slots) => (Some(slots), true, "wifi"),
                Err(err) if err.contains("固件暂不支持") => (None, false, "wifi"),
                Err(_) => (None, false, "offline"),
            }
        };
        Ok(serde_json::json!({
            "slots": live.as_ref().unwrap_or(&local),
            "localSlots": local,
            "deviceSynced": live.is_some(),
            "deviceSupported": device_supported,
            "transport": transport
        }))
    })
    .await
    .map_err(|_| "读取组件配置任务失败".to_string())?
}

#[tauri::command]
async fn wasm_component_config_save(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    widget_id: String,
    slots: std::collections::BTreeMap<String, String>,
    layout: Option<String>,
    expected_board_device_id: Option<String>,
) -> Result<serde_json::Value, String> {
    if !component_extension::valid_id(&widget_id) {
        return Err("组件 ID 无效".into());
    }
    let _ = wasm_config::validate_slot_map(&slots)?;
    let home = get_home_dir()?;
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        wasm_config::save_local(&home, &widget_id, &slots, layout.as_deref())?;
        let Some(board) = expected_board_device_id.as_deref().filter(|id| !id.trim().is_empty()) else {
            return Ok(serde_json::json!({
                "ok": true, "deviceSynced": false, "transport": "offline", "message": "已保存到本机"
            }));
        };
        let usb_status = manager.link_status();
        if usb_status.connected {
            if usb_status.capabilities["widgetWasmConfig"] == wasm_config::ENGINE {
                manager.set_wasm_config_slots(
                    Some(board),
                    &widget_id,
                    &slots,
                ).map_err(|err| format!("已保存到本机，设备配置未确认，请重新读取：{err}"))?;
                return Ok(serde_json::json!({
                    "ok": true,
                    "deviceSynced": true,
                    "transport": "usb",
                    "message": "已保存并实时同步到设备（USB）"
                }));
            }
            return Ok(serde_json::json!({
                "ok": true,
                "deviceSynced": false,
                "transport": "usb",
                "message": "已保存到本机；当前设备固件暂不支持 PC 下发，升级固件后即可实时同步（设备端仍可独立设置）"
            }));
        }
        match lan_agent::set_wasm_config_slots(
            Some(board),
            &widget_id,
            &slots,
        ) {
            Ok(()) => Ok(serde_json::json!({
                "ok": true,
                "deviceSynced": true,
                "transport": "wifi",
                "message": "已保存并实时同步到设备（Wi-Fi）"
            })),
            Err(err) if err.contains("固件暂不支持") => Ok(serde_json::json!({
                "ok": true,
                "deviceSynced": false,
                "transport": "wifi",
                "message": "已保存到本机；当前设备固件暂不支持 PC 下发，升级固件后即可实时同步（设备端仍可独立设置）"
            })),
            Err(err) => Err(format!("已保存到本机，设备配置未确认，请重新读取：{err}")),
        }
    })
    .await
    .map_err(|_| "保存组件配置任务失败".to_string())?
}

#[tauri::command]
async fn usb_set_bubble_opacity(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    opacity: u8,
    expected_board_device_id: Option<String>,
) -> Result<u8, String> {
    let value = validate_bubble_opacity(opacity)?;
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        manager.set_bubble_opacity(expected_board_device_id.as_deref(), value)
    })
    .await
    .map_err(|_| "设置气泡透明度任务执行失败".to_string())?
}

#[tauri::command]
async fn usb_set_screen_page(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    page: String,
    expected_board_device_id: Option<String>,
) -> Result<(), String> {
    let payload = serde_json::json!({ "page": page });
    if let Some(board) = expected_board_device_id.as_deref() {
        return usb_manager.send_to_board(board, "control/screen-page", &payload);
    }
    usb_manager.send("control/screen-page", &payload)
}

#[tauri::command]
async fn usb_activate_installed_widget(usb_manager:tauri::State<'_,usb_serial::UsbSerialManager>,expected_board_device_id:String,component_id:String,show:bool)->Result<serde_json::Value,String>{
    let manager=usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move||manager.activate_installed_widget(&expected_board_device_id,&component_id,show)).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn usb_get_background_programs(usb_manager:tauri::State<'_,usb_serial::UsbSerialManager>,expected_board_device_id:String,maintenance_target:Option<lan_agent::maintenance::Scope>)->Result<app_program_background::Snapshot,String>{
    let manager=usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move||match maintenance_target {
        Some(scope)=>lan_agent::maintenance::query(&manager,&expected_board_device_id,&scope),
        None=>manager.query_background_programs(&expected_board_device_id),
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn usb_start_background_program(usb_manager:tauri::State<'_,usb_serial::UsbSerialManager>,expected_board_device_id:String,component_id:String,maintenance_target:Option<lan_agent::maintenance::Scope>)->Result<app_program_background::Outcome,String>{
    let manager=usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move||match maintenance_target {
        Some(scope)=>lan_agent::maintenance::start(&manager,&expected_board_device_id,&scope,&component_id),
        None=>manager.start_background_program(&expected_board_device_id,&component_id),
    }).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn usb_stop_background_program(usb_manager:tauri::State<'_,usb_serial::UsbSerialManager>,expected_board_device_id:String,component_id:String,boot_id:String,registration:String,maintenance_target:Option<lan_agent::maintenance::Scope>)->Result<app_program_background::Outcome,String>{
    let manager=usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move||match maintenance_target {
        Some(scope)=>lan_agent::maintenance::stop(&manager,&expected_board_device_id,&scope,&component_id,&boot_id,&registration),
        None=>manager.stop_background_program(&expected_board_device_id,&component_id,&boot_id,&registration),
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn usb_apply_wifi(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    ssid: String,
    psk: String,
) -> Result<(), String> {
    let payload = serde_json::json!({ "ssid": ssid, "password": psk });
    usb_manager.send("control/apply-wifi", &payload)
}

#[tauri::command]
async fn usb_get_diagnostics(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
    component_sync: Option<bool>,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    let mut report = tauri::async_runtime::spawn_blocking(move || {
        if component_sync == Some(true) {
            let audio=manager.component_sync_audio_status(&expected_board_device_id)
                .unwrap_or_else(|_| usb_serial::component_install_audio::unavailable("无法确认设备音频状态或连接，尚未开始同步。请重新检查。"));
            return Ok(serde_json::json!({"syncAudio":audio}));
        }
        manager.query_diagnostics(&expected_board_device_id)
    })
    .await
    .map_err(|error| error.to_string())??;
    if let Some(object) = report.as_object_mut() {
        object.insert("desktopBuild".to_string(), desktop_build_info());
    }
    Ok(report)
}

// The conditional form carries both values in a separate argument. An older
// native bridge receiving it sees only a read, never an unconditional write.
#[derive(Debug, serde::Deserialize, serde::Serialize)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
pub(crate) enum ConditionalKeyboardUpdate {
    Slot { slot: u8, set_chord: u16, expected_chord: u16 },
    Mode { set_enabled: bool, expected_enabled: bool },
    Pair { confirm_pair_attempt: u32 },
    PairWindow { pair_action: String },
}

fn verify_keyboard_update(reply: serde_json::Value, conditional: bool) -> Result<serde_json::Value, String> {
    if conditional && (reply["ok"] != true || reply["conditionalApplied"] != true ||
        reply["conditionalUpdate"] != "keyboard-cas-v1") {
        return Err("设备未确认条件更新，请重新读取配置。".into());
    }
    Ok(reply)
}

fn bluetooth_keyboard_payload(
    enabled: Option<bool>,
    slot: Option<u8>,
    chord: Option<u16>,
    conditional: Option<ConditionalKeyboardUpdate>,
) -> Result<serde_json::Value, String> {
    if let Some(update) = conditional {
        if enabled.is_some() || slot.is_some() || chord.is_some() ||
            matches!(update, ConditionalKeyboardUpdate::Slot { slot: 20.., .. }) {
            return Err("蓝牙快捷键条件更新参数无效".into());
        }
        return Ok(serde_json::json!(update));
    }
    let payload = match (enabled, slot, chord) {
        (None, None, None) => serde_json::json!({}),
        (Some(enabled), None, None) => serde_json::json!({"enabled": enabled}),
        (None, Some(slot @ 0..=19), Some(chord)) =>
            serde_json::json!({"slot": slot, "chord": chord}),
        _ => return Err("蓝牙快捷键配置无效".into()),
    };
    Ok(payload)
}

#[tauri::command]
async fn usb_bluetooth_keyboard_config(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    board_device_id: String,
    connection_id: String,
    enabled: Option<bool>,
    slot: Option<u8>,
    chord: Option<u16>,
    conditional: Option<ConditionalKeyboardUpdate>,
) -> Result<serde_json::Value, String> {
    let guarded = conditional.is_some();
    let payload = bluetooth_keyboard_payload(enabled, slot, chord, conditional)?;
    let connection_id = connection_id.parse::<u64>().ok().filter(|id| *id != 0)
        .ok_or_else(|| "无法确认设备连接".to_owned())?;
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let request = payload.clone();
        let reply = manager.bluetooth_keyboard_config(&board_device_id, connection_id, payload)?;
        let mut verified = verify_keyboard_update(reply, guarded)?;
        assist_bluetooth_keyboard_after_config(&app_handle, &manager, &request, &mut verified);
        Ok(verified)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn usb_get_button_config(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        manager.query_button_config(&expected_board_device_id)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn usb_reset_input_config(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let reply = manager.reset_input_config(&expected_board_device_id)?;
        voice_engine::buttons_changed();
        Ok(reply)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn usb_reboot_device(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || manager.reboot_device(&expected_board_device_id))
        .await
        .map_err(|error| error.to_string())?
}

use firmware_policy::{compare_firmware_versions, parse_firmware_revision};

fn bundled_p4_firmware_path(app_handle: &tauri::AppHandle, resource: &str) -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        candidates.push(resource_dir.join(resource));
    }
    #[cfg(debug_assertions)]
    candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(resource));
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| {
            format!("bundled P4 firmware resource was not found: {resource}")
        })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BundledFirmwareInfo {
    firmware_disposition: firmware_policy::Disposition,
    board_model: Option<&'static str>,
    current_version: String,
    version: String,
    rollback_blocked: bool,
}

async fn resolve_bundled_firmware(
    app_handle: &tauri::AppHandle,
    manager: &usb_serial::UsbSerialManager,
    expected_board_device_id: &str,
    expected_connection_id: &str,
    confirmed_board_model: Option<&str>,
    preview_only: bool,
) -> Result<(Option<PathBuf>, BundledFirmwareInfo), String> {
    let matches_connection = |status: &usb_serial::UsbConnectionStatus| {
        status.connected && status.runtime == "esp-p4"
            && !expected_board_device_id.is_empty()
            && status.board_device_id == expected_board_device_id
            && !expected_connection_id.is_empty()
            && status.connection_id == expected_connection_id
    };
    let initial = manager.status();
    if !matches_connection(&initial) {
        return Err("USB 设备连接已切换".into());
    }
    let chip_manager = manager.clone();
    let chip_board_id = expected_board_device_id.to_owned();
    let target = tauri::async_runtime::spawn_blocking(move || {
        chip_manager.firmware_chip_target(&chip_board_id)
    }).await.map_err(|error| error.to_string())??;
    let board = match usb_serial::board_model_from_device(&initial.capabilities, confirmed_board_model) {
        Ok(board) => Some(board),
        Err(error) if preview_only && error == usb_serial::BOARD_MODEL_REQUIRED => None,
        Err(error) => return Err(error),
    };
    let inspect = |board: usb_serial::P4BoardModel| {
        let path = bundled_p4_firmware_path(app_handle, usb_serial::bundled_resource_for_device(board, target))?;
        let info = usb_serial::inspect_firmware_image(&path, target, board)?;
        if !board.image_version_matches(&info.version) {
            return Err("内置固件的板型标记不匹配".into());
        }
        Ok::<_, String>((path, info))
    };
    let (path, version, rollback_blocked) = if let Some(board) = board {
        let (path, info) = inspect(board)?;
        let directory = firmware_rollback::directory(&app_handle.path().app_data_dir().map_err(|e| e.to_string())?);
        let blocked = firmware_rollback::is_blocked(&directory, expected_board_device_id, &info.sha256)?;
        (Some(path), info.version, blocked)
    } else {
        // Without a board identity we can still rule out updates if neither
        // compatible image is newer. There is no write path for this result.
        let wifi6 = inspect(usb_serial::P4BoardModel::Wifi6)?.1.version;
        let pico = inspect(usb_serial::P4BoardModel::Pico)?.1.version;
        let newest = if compare_firmware_versions(&wifi6, &pico)? == VersionOrdering::Less {
            pico
        } else {
            wifi6
        };
        (None, newest, false)
    };
    let status = manager.status();
    if !matches_connection(&status) {
        return Err("USB 设备连接已切换".into());
    }
    match (board, usb_serial::board_model_from_device(&status.capabilities, confirmed_board_model)) {
        (Some(expected), Ok(actual)) if expected == actual => {}
        (None, Err(error)) if error == usb_serial::BOARD_MODEL_REQUIRED => {
            if compare_firmware_versions(&status.firmware, &version)? == VersionOrdering::Less {
                return Err(error);
            }
        }
        _ => return Err("USB 设备板型已切换".into()),
    }
    Ok((path, BundledFirmwareInfo {
        firmware_disposition: firmware_policy::disposition(
            &status.firmware, Some(&version), rollback_blocked, firmware_policy::Link::Usb,
        ),
        board_model: board.map(usb_serial::P4BoardModel::as_str),
        current_version: status.firmware,
        version,
        rollback_blocked,
    }))
}

#[tauri::command]
async fn usb_get_bundled_firmware_info(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
) -> Result<Option<BundledFirmwareInfo>, String> {
    match resolve_bundled_firmware(
        &app_handle, usb_manager.inner(), &expected_board_device_id, &expected_connection_id, None, true,
    ).await {
        Ok((_, info)) => Ok(Some(info)),
        Err(error) if error == usb_serial::BOARD_MODEL_REQUIRED => Ok(None),
        Err(error) => Err(error),
    }
}

async fn run_usb_firmware_update(
    app_handle: tauri::AppHandle,
    manager: usb_serial::UsbSerialManager,
    firmware_path: PathBuf,
    expected_board_device_id: String,
    expected_connection_id: Option<String>,
    confirmed_board_model: Option<String>,
    update_id: Option<String>,
) -> Result<usb_serial::FirmwareUpdateResult, String> {
    let emitter = app_handle.clone();
    let reconnect_manager = manager.clone();
    let reconnect_app = app_handle.clone();
    let reconnect_board_device_id = expected_board_device_id.clone();
    let rollback_directory = firmware_rollback::directory(&app_handle.path().app_data_dir().map_err(|e| e.to_string())?);
    tauri::async_runtime::spawn_blocking(move || {
        let _update = firmware_rollback::start_update()?;
        if crate::desktop_update::busy() { return Err("正在更新客户端，请稍后再升级固件".into()); }
        let mut result = manager.update_firmware(
            &firmware_path,
            &expected_board_device_id,
            expected_connection_id.as_deref(),
            confirmed_board_model.as_deref(),
            Some(&rollback_directory),
            |bytes_sent, bytes_total, stage| {
                let percent = if bytes_total == 0 {
                    0
                } else {
                    ((bytes_sent.saturating_mul(100)) / bytes_total).min(100)
                };
                let _ = emitter.emit(
                    "usb-firmware-update-progress",
                    serde_json::json!({
                        "updateId": update_id,
                        "stage": stage,
                        "bytesSent": bytes_sent,
                        "bytesTotal": bytes_total,
                        "percent": percent,
                    }),
                );
            },
            |deadline| {
                reconnect_usb_serial_to_expected_board(
                    &reconnect_app,
                    &reconnect_manager,
                    &reconnect_board_device_id,
                    deadline,
                )
            },
        )?;
        if shared_font::supports(&result.version) {
            let _ = emitter.emit("usb-firmware-update-progress", serde_json::json!({"stage":"font","percent":100,"updateId":update_id}));
            result.font_sync_pending = manager.ensure_bubble_font(&expected_board_device_id, &result.connection_id).is_err();
        }
        Ok(result)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn usb_update_firmware(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    firmware_path: String,
    expected_board_device_id: String,
    expected_connection_id: String,
    update_id: Option<String>,
    // Explicit user choice for boards whose firmware does not report
    // hardwareBoardModel; never inferred by the client.
    confirmed_board_model: Option<String>,
) -> Result<usb_serial::FirmwareUpdateResult, String> {
    let path = PathBuf::from(firmware_path.trim());
    if !path.is_file() {
        return Err(format!("firmware image does not exist: {}", path.display()));
    }
    if !path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("bin"))
    {
        return Err("firmware image must use the .bin extension".to_string());
    }

    run_usb_firmware_update(
        app_handle,
        usb_manager.inner().clone(),
        path,
        expected_board_device_id,
        Some(expected_connection_id),
        confirmed_board_model.filter(|value| !value.trim().is_empty()),
        update_id,
    )
    .await
}

#[tauri::command]
async fn usb_update_bundled_firmware(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    confirmed_board_model: Option<String>,
    update_id: Option<String>,
) -> Result<usb_serial::FirmwareUpdateResult, String> {
    let manager = usb_manager.inner().clone();
    let (firmware_path, firmware_info) = resolve_bundled_firmware(
        &app_handle, &manager, &expected_board_device_id, &expected_connection_id,
        confirmed_board_model.as_deref(), false,
    ).await?;
    let firmware_path = firmware_path.ok_or(usb_serial::BOARD_MODEL_REQUIRED)?;
    let status = manager.status();
    if !status.connected || status.board_device_id != expected_board_device_id
        || status.connection_id != expected_connection_id
    {
        return Err("USB 设备连接已切换".into());
    }
    if compare_firmware_versions(&status.firmware, &firmware_info.version)? != VersionOrdering::Less
    {
        return Err("firmware_already_latest".into());
    }
    run_usb_firmware_update(
        app_handle, manager, firmware_path, expected_board_device_id,
        Some(expected_connection_id), confirmed_board_model, update_id,
    ).await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UsbSyncAppearanceResult {
    ok: bool,
    file_count: u32,
    byte_count: u64,
    reused_slot: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UsbCancelAppearanceSyncResult {
    requested: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UsbAppearanceSyncRuntime {
    Linux,
    EspP4,
}

fn usb_status_supports_p4_assets(status: &usb_serial::UsbConnectionStatus) -> bool {
    status.runtime.eq_ignore_ascii_case("esp-p4")
        || status
            .capabilities
            .get("assetFormats")
            .and_then(|value| value.as_array())
            .is_some_and(|formats| {
                formats.iter().any(|format| {
                    matches!(
                        format.as_str(),
                        Some("p4-h264-v1") | Some("p4-mjpeg-v1") | Some("p4-frames-v1")
                    )
                })
            })
}

fn usb_appearance_sync_runtime(
    status: &usb_serial::UsbConnectionStatus,
) -> Result<UsbAppearanceSyncRuntime, String> {
    if !status.connected {
        return Err("USB 未连接，请先通过 USB 连接设备".to_string());
    }
    if usb_status_supports_p4_assets(status) {
        Ok(UsbAppearanceSyncRuntime::EspP4)
    } else {
        Ok(UsbAppearanceSyncRuntime::Linux)
    }
}

fn validate_appearance_id(appearance_id: &str) -> Result<&str, String> {
    let appearance_id = appearance_id.trim();
    if appearance_id.is_empty()
        || appearance_id == "."
        || appearance_id == ".."
        || appearance_id.contains('/')
        || appearance_id.contains('\\')
    {
        return Err("invalid appearance id".to_string());
    }
    Ok(appearance_id)
}

// Following a protected built-in selects the device slot. Local cue edits
// belong to the explicit audio-only route, never a replacement video upload.
fn prefer_device_builtin_for_follow(
    appearance_id: &str, is_p4: bool, serial_connected: bool, builtin_protected: bool,
) -> bool {
    appearance_id == "builtin-terrier" && is_p4 && (!serial_connected || builtin_protected)
}

#[allow(dead_code)]
fn builtin_terrier_has_audio_overrides(local_dir: &Path) -> Result<bool, String> {
    let path = local_dir.join("audio-overrides.json");
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice::<HashMap<String, String>>(&bytes)
            .map(|items| !items.is_empty())
            .map_err(|_| "内置形象专属音效设置损坏，请重新保存；未忽略用户音效。".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("无法读取内置形象专属音效设置".into()),
    }
}

fn ensure_builtin_terrier_source(
    app_local_data_dir: &Path,
    clips_dir: &Path,
    include_default_audio: bool,
) -> Result<PathBuf, String> {
    if !clips_dir.is_dir() {
        return Err(format!(
            "built-in appearance resources were not found: {}",
            clips_dir.display()
        ));
    }
    let appearance_dir = app_local_data_dir
        .join("custom-appearances")
        .join("builtin-terrier");
    let videos_dir = appearance_dir.join("videos");
    fs::create_dir_all(&videos_dir)
        .map_err(|error| format!("create built-in appearance directory failed: {error}"))?;
    let audio_overrides: HashMap<String, String> =
        fs::read_to_string(appearance_dir.join("audio-overrides.json"))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
    let mut entries = fs::read_dir(clips_dir)
        .map_err(|error| format!("read built-in appearance resources failed: {error}"))?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().and_then(|value| value.to_str()) == Some("mp4"))
        .collect::<Vec<_>>();
    entries.sort_by_key(|entry| entry.file_name());

    let mut families = Vec::new();
    for entry in entries {
        let source = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let family = source
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_string();
        if family.is_empty() {
            continue;
        }
        let video_dest = videos_dir.join(&name);
        if !video_dest.is_file()
            || fs::metadata(&video_dest)
                .map(|meta| meta.len())
                .unwrap_or(0)
                != fs::metadata(&source).map(|meta| meta.len()).unwrap_or(1)
        {
            fs::copy(&source, &video_dest)
                .map_err(|error| format!("copy built-in video {name} failed: {error}"))?;
        }
        let mut family_entry = serde_json::json!({
            "family": family.clone(),
            "ok": true,
            "videoPath": format!("custom-appearances/builtin-terrier/videos/{name}"),
        });
        let audio_override = audio_overrides
            .get(&family)
            .map(|relative| app_local_data_dir.join(relative))
            .filter(|path| path.is_file());
        let audio_custom = audio_override.is_some();
        let audio_source = audio_override.or_else(|| {
            if !include_default_audio { return None; }
            default_appearance_audio_cue_name(&family)
                .map(|cue_name| clips_dir.join(cue_name))
                .filter(|path| path.is_file())
        });
        if let Some(audio_source) = audio_source {
            let audio_name = format!("{family}.wav");
            let audio_dest = videos_dir.join(&audio_name);
            fs::copy(&audio_source, &audio_dest)
                .map_err(|error| format!("copy built-in audio {audio_name} failed: {error}"))?;
            family_entry["audioPath"] = serde_json::json!(format!(
                "custom-appearances/builtin-terrier/videos/{audio_name}"
            ));
            family_entry["audioSource"] = serde_json::json!(if audio_custom { "custom" } else { "default" });
        }
        families.push(family_entry);
    }
    if families.is_empty() {
        return Err("built-in appearance contains no MP4 videos".to_string());
    }
    fs::write(
        appearance_dir.join("manifest.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "schema_version": 1,
            "id": "builtin-terrier",
            "type": "builtin",
            "families": families,
        }))
        .map_err(|error| error.to_string())?,
    )
    .map_err(|error| format!("write built-in appearance manifest failed: {error}"))?;
    Ok(appearance_dir)
}

fn prepare_p4_appearance_by_id(
    app_handle: &tauri::AppHandle,
    appearance_id: &str,
) -> Result<usb_serial::PreparedP4Appearance, String> {
    let appearance_id = validate_appearance_id(appearance_id)?;
    let app_local_data_dir = app_handle
        .path()
        .app_local_data_dir()
        .map_err(|error| format!("resolve AppLocalData failed: {error}"))?;
    let resource_dir = app_handle
        .path()
        .resource_dir()
        .map_err(|error| format!("resolve resource directory failed: {error}"))?;
    let clips_dir = resource_dir.join("terrier-clips");
    let appearance_dir = if appearance_id == "builtin-terrier" {
        ensure_builtin_terrier_source(&app_local_data_dir, &clips_dir, false)?
    } else {
        let dir = app_local_data_dir
            .join("custom-appearances")
            .join(appearance_id);
        dir
    };
    usb_serial::prepare_p4_appearance_from_source(
        &appearance_dir,
        &app_local_data_dir,
        (appearance_id == "builtin-terrier").then_some(clips_dir.as_path()),
    )
}

#[tauri::command]
async fn list_appearance_sources(app_handle: tauri::AppHandle) -> Result<appearance_gallery::GallerySnapshot, String> {
    let home = app_handle.path().app_local_data_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || appearance_gallery::read(&home).map_err(|e| e.to_string()))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn prepare_p4_appearance(
    app_handle: tauri::AppHandle,
    appearance_id: String,
) -> Result<usb_serial::PreparedP4Appearance, String> {
    tauri::async_runtime::spawn_blocking(move || {
        prepare_p4_appearance_by_id(&app_handle, &appearance_id)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn start_p4_ready_migration(app_handle: tauri::AppHandle) {
    thread::spawn(move || {
        let Ok(app_local_data_dir) = app_handle.path().app_local_data_dir() else {
            return;
        };
        // Active writers hold an OS lock. Reclaim only registered, unreferenced uploads.
        let _ = usb_serial::appearance_uploads::recover(&app_local_data_dir);
        let appearances_root = app_local_data_dir.join("custom-appearances");
        let Ok(entries) = fs::read_dir(&appearances_root) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let appearance_dir = entry.path();
            if !appearance_dir.is_dir()
                || entry.file_name().to_string_lossy() == "builtin-terrier"
                || !appearance_dir.join("manifest.json").is_file()
            {
                continue;
            }
            if let Err(error) = usb_serial::prepare_p4_appearance_if_needed(&appearance_dir, &app_local_data_dir)
            {
                eprintln!(
                    "[p4-ready] background migration failed source={}: {}",
                    appearance_dir.display(),
                    error
                );
            }
        }
    });
}

#[tauri::command]
fn usb_cancel_appearance_sync(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    request_id: Option<String>,
) -> UsbCancelAppearanceSyncResult {
    UsbCancelAppearanceSyncResult {
        requested: usb_manager.cancel_owned_appearance_sync(request_id.as_deref()),
    }
}

fn resolve_appearance_sync_board_device_id(
    serial_connected: bool,
    connected_board_device_id: &str,
    requested_board_device_id: &str,
) -> Result<String, String> {
    let connected_board_device_id = connected_board_device_id.trim();
    let requested_board_device_id = requested_board_device_id.trim();
    if serial_connected {
        if connected_board_device_id.is_empty() {
            return Err("当前 USB 连接没有可校验的 boardDeviceId，已拒绝下发".to_string());
        }
        if !requested_board_device_id.is_empty()
            && requested_board_device_id != connected_board_device_id
        {
            return Err(format!(
                "目标设备已变化：请求 {requested_board_device_id}，当前连接 {connected_board_device_id}。已拒绝下发"
            ));
        }
        return Ok(connected_board_device_id.to_string());
    }
    if requested_board_device_id.is_empty() {
        return Err(
            "原生 USB 模式需要明确的 boardDeviceId，无法从断开的串口连接推断目标设备".to_string(),
        );
    }
    Ok(requested_board_device_id.to_string())
}

#[tauri::command]
async fn usb_sync_appearance(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    appearance_id: String,
    board_device_id: Option<String>,
    audio_only: Option<bool>,
    expected_connection_id: Option<String>,
    expected_boot_id: Option<String>,
    request_id: Option<String>,
) -> Result<UsbSyncAppearanceResult, String> {
    let _update_permit = crate::desktop_update::begin_work()?;
    let status = usb_manager.link_status();
    let is_ble = status.connected && status.transport == "ble";
    if (!audio_only.unwrap_or(false) && status.connected
        && (expected_connection_id.as_deref().is_none_or(str::is_empty) || expected_boot_id.is_none()
            || request_id.is_none()))
        || expected_connection_id.as_ref().is_some_and(|id| !status.connected || *id != status.connection_id)
        || expected_boot_id.as_ref().is_some_and(|id| !status.connected || *id != status.boot_id)
    {
        return Err("设备连接已变化，请重新确认设备。".into());
    }
    let serial_scope = if status.connected && !audio_only.unwrap_or(false) {
        let generation = status.connection_id.parse::<u64>().map_err(|_| "设备尚未确认连接")?;
        Some((generation, status.capabilities["debugBootId"].as_str().unwrap_or_default().to_owned()))
    } else {
        None
    };
    let native_usb_available = if !status.connected && !is_ble {
        tauri::async_runtime::spawn_blocking(usb_serial::p4_native_usb_available)
            .await
            .map_err(|error| error.to_string())?
    } else {
        false
    };
    if !status.connected && !native_usb_available {
        return Err("设备未连接，请先通过 USB 或蓝牙连接设备".to_string());
    }
    let requested_board_device_id = board_device_id.unwrap_or_default().trim().to_string();
    let expected_board_device_id = resolve_appearance_sync_board_device_id(
        status.connected,
        &status.board_device_id,
        &requested_board_device_id,
    )?;

    let app_local_data_dir = app_handle
        .path()
        .app_local_data_dir()
        .map_err(|e| format!("无法解析 AppLocalData 目录: {}", e))?;

    let serial_connected = status.connected;
    let sync_runtime = if serial_connected {
        usb_appearance_sync_runtime(&status)?
    } else {
        UsbAppearanceSyncRuntime::EspP4
    };

    let appearance_id = validate_appearance_id(&appearance_id)?.to_string();
    // Explicit audio scope is dispatched BEFORE full profile inspection,
    // builtin video preparation, cached activation and Full/video capacity gates.
    if audio_only.unwrap_or(false) {
        if is_ble {
            return Err("蓝牙连接不支持独立音效更新，请通过 USB 或 Wi-Fi 同步。".into());
        }
        if !matches!(sync_runtime, UsbAppearanceSyncRuntime::EspP4) {
            return Err("当前设备不支持独立音效更新，请升级设备固件；未自动同步完整形象。".into());
        }
        let dir = app_local_data_dir.join("custom-appearances").join(&appearance_id);
        let builtin = appearance_id == "builtin-terrier";
        usb_manager.begin_appearance_sync()?;
        let manager = usb_manager.inner().clone();
        let worker = manager.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            worker.sync_appearance_audio_only_p4(&dir, &app_local_data_dir,
                &expected_board_device_id, builtin, |current, total, sent, bytes| {
                    let _ = app_handle.emit("usb-sync-progress", serde_json::json!({
                        "currentFile":current,"totalFiles":total,"bytesSent":sent,"bytesTotal":bytes,
                    }));
                }).map(|(file_count,byte_count,reused_slot)| UsbSyncAppearanceResult {
                    ok:true,file_count,byte_count,reused_slot,error:None,
                })
        }).await;
        manager.finish_appearance_sync();
        return result.map_err(|error| error.to_string())?;
    }
    let resource_dir = app_handle
        .path()
        .resource_dir()
        .map_err(|error| format!("无法解析 resource 目录: {error}"))?;
    let clips_dir = resource_dir.join("terrier-clips");
    let protected_builtin = prefer_device_builtin_for_follow(
        &appearance_id, matches!(sync_runtime, UsbAppearanceSyncRuntime::EspP4),
        serial_connected, status.capabilities["appearance"]["builtinProtected"] == true,
    );
    let builtin_protected = status.capabilities["appearance"]["builtinProtected"] == true;
    let ble_appearance_chunks = status.capabilities["bleAppearanceChunks"] == true;
    let system_cues_supported = status.capabilities["appearance"]["systemCues"] == true;
    // Own the request before any asynchronous file checks. Cancellation
    // during inspection must survive the hand-off to the transfer worker.
    let request = usb_manager.claim_appearance_sync(request_id)?;
    let preflight_data_dir = app_local_data_dir.clone();
    let (appearance_dir, use_device_builtin) = tauri::async_runtime::spawn_blocking(move || -> Result<(PathBuf, bool), String> {
        let appearance_dir = if protected_builtin {
            clips_dir.clone()
        } else if appearance_id == "builtin-terrier" {
            match sync_runtime {
                UsbAppearanceSyncRuntime::EspP4 => clips_dir.clone(),
                UsbAppearanceSyncRuntime::Linux => {
                    ensure_builtin_terrier_source(&preflight_data_dir, &clips_dir, true)?
                }
            }
        } else {
            let dir = preflight_data_dir
                .join("custom-appearances")
                .join(&appearance_id);
            if matches!(sync_runtime, UsbAppearanceSyncRuntime::Linux) {
                ensure_default_appearance_audio_cues(&dir, &clips_dir)?;
            }
            dir
        };

        let use_device_builtin = appearance_id == "builtin-terrier"
            && appearance_dir == clips_dir
            && (!serial_connected || builtin_protected);
        if is_ble && !use_device_builtin && !ble_appearance_chunks {
            return Err("当前固件不支持通过蓝牙同步形象资源，请使用 USB 连接或升级固件。".into());
        }
        match sync_runtime {
            UsbAppearanceSyncRuntime::EspP4 => {
                if !use_device_builtin { usb_serial::inspect_prepared_p4_appearance(&appearance_dir)?; }
                if !use_device_builtin && usb_serial::prepared_p4_requires_system_cues(&appearance_dir)?
                    && serial_connected
                    && !system_cues_supported {
                    return Err("此形象使用公共提示音，请先升级设备固件至 0.7.63 或更新版本。".into());
                }
            }
            UsbAppearanceSyncRuntime::Linux if !appearance_dir.join("manifest.json").is_file() => {
                return Err(format!("未找到形象素材: {}", appearance_dir.display()));
            }
            UsbAppearanceSyncRuntime::Linux => {}
        }
        Ok((appearance_dir, use_device_builtin))
    })
    .await
    .map_err(|error| error.to_string())??;

    usb_manager.ensure_appearance_sync_not_cancelled(None)?;
    // The preflight can outlive a replug. Recheck after inspection,
    // before any worker or native transport can use the stale intent.
    if serial_connected {
        let live = usb_manager.link_status();
        if !live.connected || live.board_device_id != expected_board_device_id
            || live.connection_id != status.connection_id || live.boot_id != status.boot_id {
            return Err("设备连接已变化，请重新确认设备。".into());
        }
    }
    let worker_mgr = usb_manager.inner().clone();
    let dir = appearance_dir.clone();
    let data_dir = app_local_data_dir.clone();
    let emitter = app_handle.clone();
    let worker_result = tauri::async_runtime::spawn_blocking(move || {
        let _request = request;
        let expected_scope = serial_scope.as_ref().map(|(id, boot)| (*id, boot.as_str()));
        let sync_result = match sync_runtime {
            UsbAppearanceSyncRuntime::EspP4 => {
                if serial_connected {
                    let stage_emitter = emitter.clone();
                    worker_mgr.sync_appearance_p4_with_stages(
                        &dir,
                        &data_dir,
                        &expected_board_device_id,
                        expected_scope,
                        use_device_builtin,
                        |current, total, bytes_sent, bytes_total| {
                            let _ = emitter.emit(
                                "usb-sync-progress",
                                serde_json::json!({
                                    "currentFile": current,
                                    "totalFiles": total,
                                    "bytesSent": bytes_sent,
                                    "bytesTotal": bytes_total,
                                }),
                            );
                        },
                        move |stage, erase_percent| {
                            let _ = stage_emitter.emit("usb-sync-progress", serde_json::json!({
                                "stage": stage, "erasePercent": erase_percent,
                            }));
                        },
                    )
                } else {
                    eprintln!(
                        "[usb-p4-native-ota] Native USB mode detected without serial COM port"
                    );
                    worker_mgr.sync_appearance_p4_native_only(
                        &dir,
                        &data_dir,
                        &expected_board_device_id,
                        use_device_builtin,
                        |current, total, bytes_sent, bytes_total| {
                            let _ = emitter.emit(
                                "usb-sync-progress",
                                serde_json::json!({
                                    "currentFile": current,
                                    "totalFiles": total,
                                    "bytesSent": bytes_sent,
                                    "bytesTotal": bytes_total,
                                }),
                            );
                        },
                    )
                }
            }
            UsbAppearanceSyncRuntime::Linux => worker_mgr
                .sync_appearance(
                    &dir,
                    &data_dir,
                    &expected_board_device_id,
                    expected_scope,
                    |current, total, bytes_sent, bytes_total| {
                        let _ = emitter.emit(
                            "usb-sync-progress",
                            serde_json::json!({
                                "currentFile": current,
                                "totalFiles": total,
                                "bytesSent": bytes_sent,
                                "bytesTotal": bytes_total,
                            }),
                        );
                    },
                )
                .map(|(file_count, byte_count)| (file_count, byte_count, false)),
        };
        match sync_result {
            Ok((file_count, byte_count, reused_slot)) => Ok(UsbSyncAppearanceResult {
                ok: true,
                file_count,
                byte_count,
                reused_slot,
                error: None,
            }),
            Err(e) => Ok(UsbSyncAppearanceResult {
                ok: false,
                file_count: 0,
                byte_count: 0,
                reused_slot: false,
                error: Some(e),
            }),
        }
    })
    .await;
    worker_result.map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// install_widget_skill — copy bundled skill to every detected coding-agent CLI
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillInstallEntry {
    agent: String,
    home_dir: String,
    target_path: String,
    file_count: u32,
    overwrote: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SkillSkipEntry {
    agent: String,
    home_dir: String,
    reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallWidgetSkillResult {
    ok: bool,
    installed: Vec<SkillInstallEntry>,
    skipped: Vec<SkillSkipEntry>,
    skill_source_path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

struct SkillTarget {
    agent: &'static str,
    home_dir: &'static str,
}

const SKILL_TARGETS: &[SkillTarget] = &[
    SkillTarget {
        agent: "WorkBuddy",
        home_dir: ".workbuddy",
    },
    SkillTarget {
        agent: "ChatGPT（Codex）",
        home_dir: ".codex",
    },
    SkillTarget {
        agent: "Claude",
        home_dir: ".claude",
    },
    SkillTarget {
        agent: "OpenClaw",
        home_dir: ".openclaw",
    },
    SkillTarget {
        agent: "MiMoCode / Agent Skills",
        home_dir: ".agents",
    },
    SkillTarget {
        agent: "Gemini CLI",
        home_dir: ".gemini",
    },
    SkillTarget {
        agent: "Cursor",
        home_dir: ".cursor",
    },
    SkillTarget {
        agent: "Devin",
        home_dir: "devin",
    },
];

const SKILL_NAME: &str = "petui";
/// Locate the on-disk `skills/petui` directory the
/// install_widget_skill command copies into each coding agent's home.
///
/// Paths, in order:
///   1. **Production bundle** — looks under `app.path().resource_dir()`
///      where tauri.conf.json's `bundle.resources` placed
///      `skills/petui` at build time.
///   2. **Debug fallback** — `CARGO_MANIFEST_DIR/../skills/petui`,
///      i.e. resolved relative to the source tree. Only meaningful when
///      running `npm run dev` / `cargo run` from the repo.
///
/// If neither exists, surface a single error listing both attempted paths.
fn resolve_skill_source_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let mut tried: Vec<String> = Vec::new();

    // 1. Bundled resource (production)
    if let Ok(res_dir) = app.path().resource_dir() {
        let bundled = res_dir.join("skills").join(SKILL_NAME);
        if bundled.exists() {
            return Ok(bundled);
        }
        tried.push(format!("bundle: {}", bundled.display()));
    }

    // 2. Debug fallback — source-tree path
    #[cfg(debug_assertions)]
    {
        let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        if let Some(dev_src) = manifest_dir
            .parent() // pc/
            .map(|p| p.join("skills").join(SKILL_NAME))
        {
            if dev_src.exists() {
                return Ok(dev_src);
            }
            tried.push(format!("debug:  {}", dev_src.display()));
        }
    }

    Err(format!(
        "skill 源目录不存在；尝试过:\n  {}\n(production: tauri.conf.json bundle.resources 必须包含 skills/petui; debug: 确认 pc/skills/petui 存在)",
        tried.join("\n  ")
    ))
}

fn copy_dir_recursive(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<u32> {
    std::fs::create_dir_all(dst)?;
    let mut count: u32 = 0;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let dst_path = dst.join(entry.file_name());
        if file_type.is_dir() {
            count += copy_dir_recursive(&entry.path(), &dst_path)?;
        } else if file_type.is_file() {
            std::fs::copy(entry.path(), dst_path)?;
            count += 1;
        }
    }
    Ok(count)
}

mod petui_skill;
use petui_skill::{install_skill_into_agent, PetuiSkill};

fn sync_widget_skills(src: &Path, home: &Path) -> Result<InstallWidgetSkillResult, String> {
    static SYNC: Mutex<()> = Mutex::new(());
    let _lock = SYNC.lock().map_err(|_| "PetUI Skill 正在更新")?;
    let snapshot = PetuiSkill::capture(src).map_err(|e| format!("读取 PetUI Skill 失败: {e}"))?;
    fs::create_dir_all(home.join(".agents")).map_err(|e| e.to_string())?;

    let mut installed: Vec<SkillInstallEntry> = Vec::new();
    let mut skipped: Vec<SkillSkipEntry> = Vec::new();

    for target in SKILL_TARGETS {
        let home_subdir = if target.agent == "WorkBuddy" {
            match workbuddy_config_dir(home) {
                Ok(path) => path,
                Err(reason) => {
                    skipped.push(SkillSkipEntry {
                        agent: target.agent.into(), home_dir: target.home_dir.into(), reason,
                    });
                    continue;
                }
            }
        } else if target.agent == "Devin" {
            devin_config_dir(home)
        } else {
            home.join(target.home_dir)
        };
        if !home_subdir.exists() {
            skipped.push(SkillSkipEntry {
                agent: target.agent.to_string(),
                home_dir: target.home_dir.to_string(),
                reason: "未检测到该 agent (config dir 不存在)".to_string(),
            });
            continue;
        }
        match install_skill_into_agent(&snapshot, &home_subdir, target.agent) {
            Ok(entry) => installed.push(entry),
            Err(e) => skipped.push(SkillSkipEntry {
                agent: target.agent.to_string(),
                home_dir: target.home_dir.to_string(),
                reason: format!("拷贝失败: {}", e),
            }),
        }
    }

    Ok(InstallWidgetSkillResult {
        ok: !installed.is_empty(),
        installed,
        skipped,
        skill_source_path: src.display().to_string(),
        error: None,
    })
}

#[tauri::command]
async fn install_widget_skill(app_handle: tauri::AppHandle) -> Result<InstallWidgetSkillResult, String> {
    let src = resolve_skill_source_dir(&app_handle)?;
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move || sync_widget_skills(&src, &home))
        .await.map_err(|e| e.to_string())?
}

#[doc(hidden)]
pub fn run_petui_cli(args: &[std::ffi::OsString]) -> Result<String, String> {
    petui_authoring::cli(args)
}

#[tauri::command]
async fn prepare_petui_authoring(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let skill = resolve_skill_source_dir(&app)?;
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move || {
        let skills = sync_widget_skills(&skill, &home)?;
        let skill_path = if skills.installed.iter().any(|entry| entry.home_dir == ".agents") {
            home.join(".agents/skills/petui")
        } else {
            skill.clone()
        };
        let command = petui_authoring::install_launcher(&home, &skill)?;
        petui_authoring::ensure_healthy(&skill)?;
        Ok(serde_json::json!({
            "command": command,
            "skillPath": skill_path,
            "skillWarnings": skills.skipped.iter().filter(|entry| entry.reason.starts_with("拷贝失败"))
                .map(|entry| format!("{}：{}", entry.agent, entry.reason)).collect::<Vec<_>>(),
        }))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn build_petui_project(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    project: String,
) -> Result<serde_json::Value, String> {
    let skill = resolve_skill_source_dir(&app)?;
    let home = get_home_dir()?;
    let resources = app.path().resource_dir().map_err(|e| e.to_string())?;
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let directory = tempfile::tempdir().map_err(|e| e.to_string())?;
        let archive = directory.path().join("component.hachiapp");
        let receipt = petui_authoring::build_project(&resources, &skill, Path::new(&project), &archive)?;
        let entry = component_library::import_built_package(&home, &archive, receipt)?;
        let package = Path::new(&entry.path);
        let preflight = match manager.check_petui_delivery(&entry.id, package) {
            Ok(None) if !manager.status().connected => lan_agent::component::check_petui_delivery(package),
            result => result,
        };
        let delivery = match preflight {
            Ok(Some(())) => serde_json::json!({"state":"ready"}),
            Ok(None) => serde_json::json!({"state":"offline"}),
            Err(error) => serde_json::json!({"state":"blocked","message":error}),
        };
        Ok(serde_json::json!({"entry":entry,"delivery":delivery}))
    }).await.map_err(|e| e.to_string())?
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallClawpkgInput {
    clawpkg_path: String,
    #[serde(default)]
    expected_version_hash: Option<String>,
    #[serde(default)]
    expected_board_device_id: Option<String>,
    #[serde(default)]
    expected_connection_id: Option<String>,
    /// Optional footer slot override — generated client-side from the user's
    /// (possibly customized) button bindings so config changes ride along with
    /// the install payload. Only used for legacy zip-based static dashboards.
    #[serde(default)]
    footer_override: Option<String>,
    #[serde(default)]
    center_title: Option<usb_serial::ComponentCenterTitle>,
    /// Action-id → new-control map from ComponentCenter's "按钮功能" UI.
    /// Used by the new widget OTA path (directory clawpkg) to rewrite
    /// buttons.json before pushing. Empty for legacy zip flow.
    #[serde(default)]
    binding_overrides: std::collections::HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallClawpkgResult {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    sync_audio: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    manifest: Option<crate::clawpkg::ClawpkgManifestPreview>,
    errors: Vec<String>,
    transferred_bytes: usize,
}

impl InstallClawpkgResult {
    fn blocked(audio: serde_json::Value) -> Self {
        Self { ok:false, manifest:None, transferred_bytes:0,
            errors:vec![audio["message"].as_str().unwrap_or("设备音频状态未确认").to_owned()],
            sync_audio:Some(audio) }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoveWidgetInput {
    component_id: String,
    transport: String,
    /// Omission preserves device saves. Clearing requires a second explicit flag.
    #[serde(default)]
    preserve_save: Option<bool>,
    #[serde(default)]
    clear_device_save_confirmed: bool,
    #[serde(default)]
    board_device_id: String,
    #[serde(default)]
    connection_id: String,
    #[serde(default)]
    boot_id: String,
    #[serde(default)]
    ssh_host: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoveWidgetResult {
    ok: bool,
    component_id: String,
    transport: String,
    input_config_reset: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    warning: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListDeviceWidgetsInput {
    transport: String,
    #[serde(default)]
    board_device_id: String,
    #[serde(default)]
    ssh_host: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct DeviceWidgetInventoryItem {
    id: String,
    name: Option<String>,
    kind: Option<String>,
    version: Option<String>,
    active: bool,
    manifest_state: String,
    removable: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct DeviceWidgetInventory {
    ok: bool,
    freshness: String,
    runtime: String,
    transport: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    board_device_id: Option<String>,
    queried_at_ms: u64,
    active_widget_id: Option<String>,
    supports_multiple: bool,
    max_installed: Option<u32>,
    items: Vec<DeviceWidgetInventoryItem>,
    warnings: Vec<String>,
}

const DEVICE_WIDGET_INVENTORY_MAX_ITEMS: usize = 128;
const SSH_WIDGET_INVENTORY_SCRIPT: &str = r#"
import json
import os
import re
import stat
import sys

root = sys.argv[1]
safe_id = re.compile(r"^[a-z][a-z0-9_-]{0,46}$")
warnings = []
active = None
board_id = None

try:
    with open(os.path.join(root, ".active-widget"), "r", encoding="utf-8") as handle:
        candidate = handle.read(128).strip()
    if candidate:
        if safe_id.fullmatch(candidate):
            active = candidate
        else:
            warnings.append("invalid-active-widget-marker")
except FileNotFoundError:
    pass
except (OSError, UnicodeError):
    warnings.append("unreadable-active-widget-marker")

try:
    with open(os.path.join(root, "device-config.json"), "r", encoding="utf-8") as handle:
        config = json.load(handle)
    if isinstance(config, dict):
        candidate = config.get("boardDeviceId")
        if isinstance(candidate, str) and candidate and len(candidate) <= 128:
            board_id = candidate
except (FileNotFoundError, OSError, UnicodeError, json.JSONDecodeError):
    pass

entries = []
widgets_root = os.path.join(root, "widgets")
try:
    with os.scandir(widgets_root) as scan:
        entries = sorted(
            (
                entry for entry in scan
                if safe_id.fullmatch(entry.name)
                and entry.is_dir(follow_symlinks=False)
            ),
            key=lambda entry: entry.name,
        )
except FileNotFoundError:
    pass

if len(entries) > 128:
    entries = entries[:128]
    warnings.append("inventory-limit-reached")

items = []
for entry in entries:
    item = {
        "id": entry.name,
        "name": entry.name,
        "kind": None,
        "version": None,
        "active": entry.name == active,
        "manifestState": "missing",
        "removable": True,
    }
    manifest_path = os.path.join(entry.path, "component.json")
    try:
        metadata = os.lstat(manifest_path)
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > 4095:
            item["manifestState"] = "invalid"
        else:
            with open(manifest_path, "r", encoding="utf-8") as handle:
                manifest = json.load(handle)
            manifest_id = manifest.get("id") if isinstance(manifest, dict) else None
            name = manifest.get("name") if isinstance(manifest, dict) else None
            version = manifest.get("version") if isinstance(manifest, dict) else None
            kind = manifest.get("kind") if isinstance(manifest, dict) else None
            if manifest_id != entry.name:
                item["manifestState"] = "id-mismatch"
            elif (
                not isinstance(name, str)
                or not name
                or not isinstance(version, str)
                or not version
                or (kind is not None and kind not in ("game", "tool"))
            ):
                item["manifestState"] = "invalid"
            else:
                item["name"] = name
                item["version"] = version
                item["kind"] = kind
                item["manifestState"] = "valid"
    except FileNotFoundError:
        pass
    except (OSError, UnicodeError, json.JSONDecodeError):
        item["manifestState"] = "invalid"
    items.append(item)

if active is not None and not any(item["id"] == active for item in items):
    warnings.append("active-package-missing")

print(json.dumps({
    "ok": True,
    "boardDeviceId": board_id,
    "activeWidgetId": active,
    "supportsMultiple": True,
    "maxInstalled": None,
    "items": items,
    "warnings": warnings,
}, ensure_ascii=False, separators=(",", ":")))
"#;

fn is_safe_builtin_clawpkg_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

fn is_safe_widget_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 48
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

fn normalize_widget_ssh_host(value: &str) -> Result<Option<String>, String> {
    let host = value.trim();
    if host.is_empty() {
        return Ok(None);
    }
    if host.len() > 255
        || host.starts_with('-')
        || !host.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || matches!(ch, '@' | '.' | '_' | '-' | ':' | '[' | ']' | '%')
        })
    {
        return Err("SSH 目标格式非法；请使用 user@host 或 user@IP。".to_string());
    }
    Ok(Some(host.to_string()))
}

fn normalized_optional_inventory_text(
    value: Option<&serde_json::Value>,
    max_bytes: usize,
) -> Option<String> {
    value
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= max_bytes)
        .filter(|value| !value.chars().any(char::is_control))
        .map(str::to_string)
}

fn normalize_device_widget_inventory(
    raw: &serde_json::Value,
    transport: &str,
    runtime: &str,
    expected_board_device_id: Option<&str>,
) -> Result<DeviceWidgetInventory, String> {
    if raw.get("ok").and_then(serde_json::Value::as_bool) == Some(false) {
        return Err(raw
            .get("error")
            .or_else(|| raw.get("message"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("设备组件清单查询失败")
            .to_string());
    }
    let mut warnings = raw
        .get("warnings")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str)
        .filter(|warning| !warning.is_empty() && warning.len() <= 160)
        .map(str::to_string)
        .collect::<Vec<_>>();
    if raw.get("complete").and_then(serde_json::Value::as_bool) == Some(false) {
        warnings.push("inventory-incomplete".to_string());
    }

    let active_widget_id = normalized_optional_inventory_text(raw.get("activeWidgetId"), 47)
        .filter(|id| is_safe_widget_id(id))
        .or_else(|| {
            if raw
                .get("activeWidgetId")
                .is_some_and(|value| !value.is_null())
            {
                warnings.push("invalid-active-widget-id".to_string());
            }
            None
        });
    let mut seen = HashSet::new();
    let mut items = Vec::new();
    for item in raw
        .get("items")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(id) = normalized_optional_inventory_text(item.get("id"), 47)
            .filter(|id| is_safe_widget_id(id))
        else {
            warnings.push("invalid-inventory-item-id".to_string());
            continue;
        };
        if !seen.insert(id.clone()) {
            warnings.push(format!("duplicate-inventory-item:{id}"));
            continue;
        }
        if items.len() >= DEVICE_WIDGET_INVENTORY_MAX_ITEMS {
            warnings.push("inventory-limit-reached".to_string());
            break;
        }
        let kind = normalized_optional_inventory_text(item.get("kind"), 16)
            .filter(|kind| matches!(kind.as_str(), "game" | "tool"));
        items.push(DeviceWidgetInventoryItem {
            name: normalized_optional_inventory_text(item.get("name"), 160),
            kind,
            version: normalized_optional_inventory_text(item.get("version"), 64),
            active: item
                .get("active")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or_else(|| active_widget_id.as_deref() == Some(id.as_str())),
            manifest_state: normalized_optional_inventory_text(item.get("manifestState"), 32)
                .unwrap_or_else(|| "unknown".to_string()),
            removable: item
                .get("removable")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            id,
        });
    }
    items.sort_by(|left, right| left.id.cmp(&right.id));

    let supports_multiple = raw
        .get("supportsMultiple")
        .and_then(serde_json::Value::as_bool)
        .unwrap_or_else(|| !runtime.eq_ignore_ascii_case("esp-p4"));
    let max_installed = raw
        .get("maxInstalled")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u32::try_from(value).ok())
        .or((!supports_multiple).then_some(1));
    let raw_board_device_id = normalized_optional_inventory_text(raw.get("boardDeviceId"), 128);
    let expected_board_device_id = expected_board_device_id
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let (Some(expected), Some(actual)) =
        (expected_board_device_id, raw_board_device_id.as_deref())
    {
        if expected != actual {
            return Err(format!(
                "设备组件清单身份不匹配：期望 {expected}，实际 {actual}"
            ));
        }
    }
    warnings.sort();
    warnings.dedup();

    Ok(DeviceWidgetInventory {
        ok: true,
        freshness: "live".to_string(),
        runtime: runtime.to_string(),
        transport: transport.to_string(),
        board_device_id: expected_board_device_id
            .map(str::to_string)
            .or(raw_board_device_id),
        queried_at_ms: current_timestamp_ms(),
        active_widget_id,
        supports_multiple,
        max_installed,
        items,
        warnings,
    })
}

fn run_widget_inventory_python(mut command: Command) -> Result<serde_json::Value, String> {
    let output = component_ssh::output(&mut command, SSH_WIDGET_INVENTORY_SCRIPT.as_bytes())
        .map_err(|error| format!("设备组件清单查询失败: {error}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if detail.is_empty() {
            format!("设备组件清单查询退出 {}", output.status)
        } else {
            format!("设备组件清单查询失败: {detail}")
        });
    }
    let stdout = String::from_utf8(output.stdout)
        .map_err(|error| format!("设备组件清单响应不是 UTF-8: {error}"))?;
    let payload = stdout
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .ok_or_else(|| "设备组件清单响应为空".to_string())?;
    serde_json::from_str(payload).map_err(|error| format!("设备组件清单响应不是有效 JSON: {error}"))
}

fn query_widgets_over_ssh(ssh_bin: &str, ssh_host: &str) -> Result<serde_json::Value, String> {
    let mut command = Command::new(ssh_bin);
    command.args(component_ssh::OPTIONS)
        .arg(ssh_host)
        .arg(
            "sudo flock -s -w 8 /opt/board-runtime/.widget-transaction.lock \
             python3 - /opt/board-runtime",
        );
    run_widget_inventory_python(command)
}

fn ssh_widget_delete_inner_script(widget_id: &str) -> String {
    format!(
        "set -eu; root=\"$1\"; active=\"\"; was_active=0; \
         if [ -f \"$root/.active-widget\" ]; then \
           active=$(tr -d \"[:space:]\" < \"$root/.active-widget\"); \
         fi; \
         if [ \"$active\" = \"{id}\" ]; then was_active=1; fi; \
         target=\"$root/widgets/{id}\"; \
         previous=\"$target.previous\"; \
         deleting=\"$root/widgets/.deleting-{id}\"; \
         deleting_previous=\"$deleting.previous\"; \
         rm -rf -- \"$root/.incoming-widget\" \"$deleting\" \"$deleting_previous\"; \
         rm -f -- \"$root/.incoming-widget-transfer\" \"$root/.incoming-widget-id\"; \
         if [ -e \"$target\" ]; then mv \"$target\" \"$deleting\"; fi; \
         if [ -e \"$previous\" ]; then \
           if ! mv \"$previous\" \"$deleting_previous\"; then \
             if [ -e \"$deleting\" ]; then mv \"$deleting\" \"$target\"; fi; \
             exit 43; \
           fi; \
         fi; \
         if [ \"$was_active\" -eq 1 ]; then \
           if ! printf \"\" > \"$root/.active-widget\"; then \
             if [ -e \"$deleting_previous\" ]; then \
               mv \"$deleting_previous\" \"$previous\"; \
             fi; \
             if [ -e \"$deleting\" ]; then mv \"$deleting\" \"$target\"; fi; \
             exit 44; \
           fi; \
           if ! printf main > \"$root/.screen-page\"; then \
             echo \"widget removed; screen switch pending\"; \
           fi; \
         fi; \
         rm -rf -- \"$deleting\" \"$deleting_previous\" \
           || echo \"widget removed; orphan cleanup pending\"; \
         rm -f -- \"$root/.widget-state-{id}.json\" \
           || echo \"widget removed; state cleanup pending\"",
        id = widget_id,
    )
}

fn builtin_clawpkg_candidates(app_handle: &tauri::AppHandle, id: &str) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        push_unique_path(
            &mut candidates,
            resource_dir.join("builtin-clawpkgs").join(id),
        );
    }

    #[cfg(debug_assertions)]
    {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        push_unique_path(
            &mut candidates,
            manifest_dir.join("../builtin-clawpkgs").join(id),
        );

        if let Ok(current_dir) = env::current_dir() {
            push_unique_path(
                &mut candidates,
                current_dir.join("builtin-clawpkgs").join(id),
            );
            push_unique_path(
                &mut candidates,
                current_dir.join("../builtin-clawpkgs").join(id),
            );
            push_unique_path(
                &mut candidates,
                current_dir.join("pc/builtin-clawpkgs").join(id),
            );
        }

        if let Ok(home) = get_home_dir() {
            push_unique_path(
                &mut candidates,
                home.join(".openclaw").join("builtin-clawpkgs").join(id),
            );
        }
    }

    candidates
}

#[tauri::command]
async fn resolve_builtin_clawpkg_path(
    app_handle: tauri::AppHandle,
    id: String,
) -> Result<String, String> {
    let id = id.trim().to_string();
    if !is_safe_builtin_clawpkg_id(&id) {
        return Err("内置组件 ID 非法".to_string());
    }

    let candidates = builtin_clawpkg_candidates(&app_handle, &id);
    tauri::async_runtime::spawn_blocking(move || {
        let attempted = candidates
            .iter()
            .map(|path| format!("  {}", path.display()))
            .collect::<Vec<_>>()
            .join("\n");

        for candidate in candidates {
            if !candidate.exists() {
                continue;
            }
            let validation = crate::clawpkg::validate_clawpkg_at_path(&candidate)?;
            if validation.ok {
                return Ok(candidate.to_string_lossy().to_string());
            }
            return Err(format!(
                "内置组件 {} 校验失败: {}",
                id,
                validation.errors.join("; ")
            ));
        }

        Err(format!("找不到内置组件 {}；尝试过:\n{}", id, attempted))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn install_clawpkg_over_usb(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    input: InstallClawpkgInput,
) -> Result<InstallClawpkgResult, String> {
    let _update_permit = crate::desktop_update::begin_work()?;
    /* connection precondition */
    let status = usb_manager.link_status();
    if !status.connected {
        return Err("设备未连接,请先通过 USB 或蓝牙连接设备".to_string());
    }
    if input.expected_board_device_id.as_deref().is_some_and(|id|id!=status.board_device_id)
        || input.expected_connection_id.as_deref().is_some_and(|id|id!=status.connection_id) {
        return Err("设备或连接已切换，请重新确认安装目标".into());
    }

    /* validate */
    let path = std::path::PathBuf::from(&input.clawpkg_path);
    let validation_path = path.clone();
    let (validation, is_dir) = tauri::async_runtime::spawn_blocking(move || {
        let validation = crate::clawpkg::validate_clawpkg_at_path(&validation_path)?;
        Ok::<_, String>((validation, validation_path.is_dir()))
    })
    .await
    .map_err(|error| error.to_string())??;
    if !validation.ok {
        return Ok(InstallClawpkgResult {
            sync_audio: None,
            ok: false,
            manifest: validation.manifest,
            errors: validation.errors,
            transferred_bytes: 0,
        });
    }
    let manifest = validation
        .manifest
        .clone()
        .ok_or_else(|| "manifest 缺失".to_string())?;
    manifest.sync_requirements.check_usb(&status.capabilities)?;
    if !is_dir && manifest.sync_requirements.requires_usb_capabilities() {
        return Err("请先导入组件包，再从「我的组件」同步服务桥组件。".into());
    }

    // The blocking writer owns both the producer reservation and transfer
    // lock from the final audio probe through the last device acknowledgement.
    let widget_id = manifest.id.clone();

    /* Dispatch on clawpkg shape:
    - DIRECTORY (skill-generated widget with runtime/widget.json) → full
      widget OTA via widget/begin+chunk+commit. Device-side board-widget-runtime
      picks up .active-widget change and starts the state machine.
    - ZIP file (legacy static .clawpkg) → just push the rendered
      COMPONENT_DASHBOARD_V1 payload via payload_write (single string,
      no state machine, no buttons functional). Kept for backward compat.
    The directory path is what the v2 skill emits and is what users will
    hit going forward. */
    if is_dir {
        let mgr = usb_manager.inner().clone();
        let src = path.clone();
        let overrides = input.binding_overrides.clone();
        let center_title = input.center_title;
        let wid = widget_id.clone();
        return tauri::async_runtime::spawn_blocking(move || -> Result<InstallClawpkgResult, String> {
            if let Some(expected) = input.expected_version_hash.as_deref() {
                if component_library::package_content_hash(&src)? != expected {
                    return Err("组件内容与打开的试玩版本不一致，请刷新组件详情后同步".into());
                }
                component_library::require_selected_for_install(&src, &wid)?;
            }
            let install = match mgr.begin_component_install(&status) {
                Ok(install) => install,
                Err(audio) => return Ok(InstallClawpkgResult::blocked(audio)),
            };
            let result = install.directory(&wid,&src,&overrides,center_title.as_ref(),|current,total,sent|{
                let _=app.emit("component-install-progress",serde_json::json!({"componentId":wid,"boardDeviceId":status.board_device_id,"current":current,"total":total,"bytes":sent}));
            });
            let (files, bytes) = match result {
                Err(error) if error==usb_serial::component_install_audio::BEGIN_BUSY =>
                    return Ok(InstallClawpkgResult::blocked(usb_serial::component_install_audio::occupied())),
                other => other?,
            };
            Ok(InstallClawpkgResult {
                ok:true, sync_audio:None, manifest:Some(manifest),
                errors:vec![format!("widget OTA done: {} files, {} bytes (base64)",files,bytes)],
                transferred_bytes:bytes as usize,
            })
        }).await.map_err(|e|e.to_string())?;
    }

    /* Legacy zip path: render dashboard string + send payload_write */
    let mut dashboard = manifest.dashboard.clone();
    if let Some(footer) = input
        .footer_override
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        dashboard.insert("footer".to_string(), footer.to_string());
    }
    let payload = crate::clawpkg::render_component_dashboard_payload(&dashboard);
    let payload_bytes = payload.len();

    let write_msg = serde_json::json!({
        "v": 1,
        "type": "payload_write",
        "path": ".stats-display",
        "content": payload,
    });
    let mut write_line =
        serde_json::to_string(&write_msg).map_err(|e| format!("serialize payload_write: {}", e))?;
    write_line.push('\n');

    let switch_msg = serde_json::json!({
        "v": 1,
        "type": "payload_write",
        "path": ".screen-page",
        "content": "stats\n",
    });
    let mut switch_line = serde_json::to_string(&switch_msg)
        .map_err(|e| format!("serialize screen switch: {}", e))?;
    switch_line.push('\n');
    let mgr = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<InstallClawpkgResult, String> {
        let install=match mgr.begin_component_install(&status) {
            Ok(install)=>install,
            Err(audio)=>return Ok(InstallClawpkgResult::blocked(audio)),
        };
        install.dashboard(&write_line, &switch_line)?;
        Ok(InstallClawpkgResult {
            ok:true, sync_audio:None, manifest:Some(manifest),
            errors:vec![], transferred_bytes:payload_bytes,
        })
    }).await.map_err(|e|e.to_string())?
}

/// Push a .clawpkg (directory OR zip) to a LAN-attached device over SSH.
///
/// Replaces the USB-serial transport for devices that aren't physically connected
/// (RPi via WiFi). Steps:
///   1. Validate the clawpkg locally (same `validate_clawpkg_at_path`)
///   2. Apply client-side `bindingOverrides` to `buttons.json` in-memory:
///      for each (action, new_control), find the matching entry in buttons.json
///      and swap its `control` + canonical `event`. widget.json transitions
///      reference action names so they stay untouched.
///   3. tar the (possibly mutated) widget dir into a temp file, scp to
///      `petagent@<ssh_host>:/tmp/`, ssh-extract under `/opt/board-runtime/widgets/<id>/`
///   4. SSH-write `<id>` to `/opt/board-runtime/.active-widget` — the device-side
///      `board-widget-runtime` daemon notices via inotify and re-loads.
///
/// Returns the same `InstallClawpkgResult` shape as the USB transport so the
/// frontend can use one render path. Errors surface as Err(String).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallClawpkgSshInput {
    /// Local filesystem path to .clawpkg directory or .zip file.
    clawpkg_path: String,
    /// SSH target like "petagent@<DEVICE_IP>". Reuses the user's existing SSH key /
    /// agent — we don't accept passwords here (privacy / one-off PAT semantics
    /// don't apply to long-lived SSH sessions).
    ssh_host: String,
    #[serde(default)]
    expected_version_hash: Option<String>,
    /// Action-id → new-control map from ComponentCenter's "按钮功能" UI.
    /// Empty map = no overrides, use buttons.json as-shipped.
    #[serde(default)]
    binding_overrides: std::collections::HashMap<String, String>,
}

#[tauri::command]
async fn install_clawpkg_over_ssh(
    input: InstallClawpkgSshInput,
) -> Result<InstallClawpkgResult, String> {
    let _update_permit = crate::desktop_update::begin_work()?;
    let src_path = std::path::PathBuf::from(&input.clawpkg_path);
    let validation = crate::clawpkg::validate_clawpkg_at_path(&src_path)?;
    if !validation.ok {
        return Ok(InstallClawpkgResult {
            sync_audio: None,
            ok: false,
            manifest: validation.manifest,
            errors: validation.errors,
            transferred_bytes: 0,
        });
    }
    let manifest = validation
        .manifest
        .clone()
        .ok_or_else(|| "manifest 缺失".to_string())?;
    manifest.sync_requirements.check_unnegotiated_transport()?;
    let widget_id = manifest.id.clone();

    let ssh_host = normalize_widget_ssh_host(&input.ssh_host)?
        .ok_or_else(|| "SSH 目标不能为空".to_string())?;
    let overrides = input.binding_overrides.clone();
    let src = src_path.clone();
    let tar_bin = require_host_command("tar", "SSH 下发组件需要本机 tar 命令")?;
    let ssh_bin = require_host_command("ssh", "SSH 下发组件需要本机 OpenSSH ssh 命令")?;

    tauri::async_runtime::spawn_blocking(move || -> Result<InstallClawpkgResult, String> {
        // Step 1: stage widget into a tmp dir we can mutate safely (avoid touching user's draft)
        let stage = tempfile::tempdir().map_err(|e| format!("tempdir: {}", e))?;
        let stage_widget = stage.path().join(&widget_id);
        if src.is_dir() {
            copy_dir_recursive(&src, &stage_widget).map_err(|e| format!("copy_dir: {}", e))?;
        } else {
            // zip path — unzip into stage_widget
            std::fs::create_dir_all(&stage_widget).map_err(|e| e.to_string())?;
            let f = std::fs::File::open(&src).map_err(|e| format!("open zip: {}", e))?;
            let mut archive = zip::ZipArchive::new(f).map_err(|e| format!("read zip: {}", e))?;
            if archive.has_duplicate_names() {
                return Err("clawpkg 含重复路径".into());
            }
            if archive.len() > crate::clawpkg::CLAWPKG_MAX_ENTRIES {
                return Err("clawpkg 文件数超过安全上限".to_string());
            }
            let mut expanded_bytes = 0u64;
            for i in 0..archive.len() {
                let entry = archive.by_index(i).map_err(|e| e.to_string())?;
                let relative_path = entry
                    .enclosed_name()
                    .ok_or("clawpkg 含不安全路径")?
                    .to_path_buf();
                if entry
                    .unix_mode()
                    .is_some_and(|mode| mode & 0o170000 == 0o120000)
                {
                    return Err("clawpkg 不允许符号链接".into());
                }
                if entry.size() > crate::clawpkg::CLAWPKG_MAX_ENTRY_BYTES {
                    return Err("clawpkg 文件过大".into());
                }
                expanded_bytes = expanded_bytes
                    .checked_add(entry.size())
                    .ok_or_else(|| "clawpkg 解压大小溢出".to_string())?;
                if expanded_bytes > crate::clawpkg::CLAWPKG_MAX_EXPANDED_BYTES {
                    return Err("clawpkg 解压后总大小超过安全上限".to_string());
                }
                let outpath = stage_widget.join(relative_path);
                if entry.is_dir() {
                    std::fs::create_dir_all(&outpath).map_err(|e| e.to_string())?;
                } else {
                    if let Some(parent) = outpath.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    let mut outfile = std::fs::File::create(&outpath).map_err(|e| e.to_string())?;
                    let mut limited = entry.take(crate::clawpkg::CLAWPKG_MAX_ENTRY_BYTES + 1);
                    let copied =
                        std::io::copy(&mut limited, &mut outfile).map_err(|e| e.to_string())?;
                    if copied > crate::clawpkg::CLAWPKG_MAX_ENTRY_BYTES {
                        return Err("clawpkg 文件解压后超过安全上限".to_string());
                    }
                }
            }
        }

        if let Some(expected) = input.expected_version_hash.as_deref() {
            if component_library::package_content_hash(&stage_widget)? != expected {
                return Err("组件内容与打开的试玩版本不一致，请刷新组件详情后同步".into());
            }
            component_library::require_selected_for_install(&src, &widget_id)?;
        }
        let wasm = stage_widget.join("runtime/app.wasm");
        if wasm.is_file() {
            let validation = crate::clawpkg::validate_clawpkg_at_path(&stage_widget)?;
            if !validation.ok { return Err(validation.errors.join("；")); }
            let bytes = crate::clawpkg::read_clawpkg_source_file(&wasm, crate::clawpkg::HACHI_MAX_MODULE_BYTES as u64)?;
            petui_authoring::validate_wasm(&bytes)?;
        }

        // Step 2: apply binding overrides to staged buttons.json
        if !overrides.is_empty() {
            let buttons_path = stage_widget.join("buttons.json");
            if buttons_path.exists() {
                let bytes = std::fs::read(&buttons_path).map_err(|e| e.to_string())?;
                if let Ok(mut arr) = serde_json::from_slice::<Vec<serde_json::Value>>(&bytes) {
                    for entry in arr.iter_mut() {
                        if let Some(obj) = entry.as_object_mut() {
                            if let Some(action) = obj.get("action").and_then(|v| v.as_str()) {
                                if let Some(new_control) = overrides.get(action) {
                                    if let Some((canonical_control, new_event)) =
                                        canonical_binding_for_control(new_control)
                                    {
                                        obj.insert(
                                            "control".to_string(),
                                            serde_json::Value::String(
                                                canonical_control.to_string(),
                                            ),
                                        );
                                        obj.insert(
                                            "event".to_string(),
                                            serde_json::Value::String(new_event.to_string()),
                                        );
                                    } else {
                                        obj.insert(
                                            "control".to_string(),
                                            serde_json::Value::String(new_control.clone()),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    std::fs::write(
                        &buttons_path,
                        serde_json::to_vec_pretty(&arr).map_err(|e| e.to_string())?,
                    )
                    .map_err(|e| e.to_string())?;
                }
            }
        }

        // Step 3+4+5 (merged): stream `tar c | ssh 'tar x; activate'` in a
        // single SSH handshake. The old 3-stage flow (local tar → scp → ssh
        // exec) cost ~1.8s in fixed handshake overhead for a ~3KB widget —
        // 100% overhead. Now: one ssh connection, tarball never lands on disk
        // (host-side OR device-side), staging dir is mktemp under the user
        // (no sudo for tar extract), then a single atomic `mv` swaps the
        // widget into place — slightly more atomic than the old in-place
        // `sudo tar -xzf -C {dir}` which exposed a partial-extract window.
        let remote_widgets_dir = "/opt/board-runtime/widgets";
        let remote_script = format!(
            "set -e; \
             sudo mkdir -p {dir}; \
             stage=$(mktemp -d); \
             trap 'rm -rf \"$stage\"' EXIT; \
             tar -xzf - -C \"$stage\"; \
             sudo flock -x -w 8 /opt/board-runtime/.widget-transaction.lock sh -c '\
               target={dir}/{id}; previous=\"$target.previous\"; \
               rm -rf -- \"$previous\"; \
               if [ -e \"$target\" ]; then mv \"$target\" \"$previous\"; fi; \
               if ! mv \"$1\" \"$target\"; then \
                 if [ -e \"$previous\" ]; then mv \"$previous\" \"$target\"; fi; \
                 exit 41; \
               fi; \
               if ! printf \"{id}\" > /opt/board-runtime/.active-widget; then \
                 rm -rf -- \"$target\"; \
                 if [ -e \"$previous\" ]; then mv \"$previous\" \"$target\"; fi; \
                 exit 42; \
               fi; \
               if ! printf stats > /opt/board-runtime/.screen-page; then \
                 echo \"widget installed; screen switch pending\" >&2; \
               fi' sh \"$stage/{id}\"; \
             rmdir \"$stage\" 2>/dev/null || true; \
             trap - EXIT",
            dir = remote_widgets_dir,
            id = widget_id,
        );
        component_ssh::install(
            Command::new(&tar_bin).arg("-czf").arg("-").arg("-C").arg(stage.path()).arg(&widget_id),
            Command::new(&ssh_bin).args(component_ssh::OPTIONS).arg(&ssh_host).arg(&remote_script),
        )?;
        // best-effort transferred-bytes accounting: walk the staged dir for
        // uncompressed payload size (more meaningful to the UI than the gzip
        // wire bytes which we no longer materialize).
        let transferred_bytes: usize = {
            fn dir_bytes(p: &std::path::Path) -> std::io::Result<u64> {
                let mut acc = 0u64;
                for ent in std::fs::read_dir(p)? {
                    let ent = ent?;
                    let t = ent.file_type()?;
                    if t.is_dir() {
                        acc += dir_bytes(&ent.path()).unwrap_or(0);
                    } else if t.is_file() {
                        acc += ent.metadata().map(|m| m.len()).unwrap_or(0);
                    }
                }
                Ok(acc)
            }
            dir_bytes(&stage_widget).unwrap_or(0) as usize
        };

        Ok(InstallClawpkgResult {
            sync_audio: None,
            ok: true,
            manifest: Some(manifest),
            errors: vec![],
            transferred_bytes,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Query one explicit device target for its live installed-component inventory.
/// USB uses the request-id-correlated board protocol; SSH evaluates one fixed
/// read-only Python scanner while holding the same shared widget lock as the
/// Linux runtime's native inventory handler.
#[tauri::command]
async fn list_device_widgets(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    input: ListDeviceWidgetsInput,
) -> Result<DeviceWidgetInventory, String> {
    let transport = input.transport.trim().to_ascii_lowercase();
    if transport == "ssh" {
        if !input.board_device_id.trim().is_empty() {
            return Err("SSH 组件清单不能同时指定 USB boardDeviceId。".to_string());
        }
        let ssh_host = normalize_widget_ssh_host(&input.ssh_host)?
            .ok_or_else(|| "SSH 组件清单必须指定目标主机。".to_string())?;
        let ssh_bin =
            require_host_command("ssh", "通过 SSH 查询组件清单需要本机 OpenSSH ssh 命令")?;
        let raw = tauri::async_runtime::spawn_blocking(move || {
            query_widgets_over_ssh(&ssh_bin, &ssh_host)
        })
        .await
        .map_err(|error| error.to_string())??;
        return normalize_device_widget_inventory(&raw, "ssh", "linux", None);
    }

    if transport != "usb" && transport != "ble" {
        return Err("组件清单传输方式必须明确为 usb、ble 或 ssh。".to_string());
    }
    if normalize_widget_ssh_host(&input.ssh_host)?.is_some() {
        return Err("USB 组件清单不能同时指定 SSH 主机。".to_string());
    }
    let expected_board_device_id = input.board_device_id.trim().to_string();
    if expected_board_device_id.is_empty() {
        return Err("USB 组件清单必须指定当前 boardDeviceId。".to_string());
    }
    let status = usb_manager.link_status();
    if !status.connected {
        return Err("设备未连接，请先连接设备后再查询组件清单。".to_string());
    }
    if status.board_device_id != expected_board_device_id {
        return Err(format!(
            "当前 USB 设备与查询目标不一致：期望 {}，实际 {}。",
            expected_board_device_id,
            if status.board_device_id.is_empty() {
                "<未识别>"
            } else {
                &status.board_device_id
            }
        ));
    }
    let manager = usb_manager.inner().clone();
    let query_board_device_id = expected_board_device_id.clone();
    let raw = tauri::async_runtime::spawn_blocking(move || {
        manager.query_widget_inventory(&query_board_device_id)
    })
    .await
    .map_err(|error| error.to_string())??;
    normalize_device_widget_inventory(
        &raw,
        "usb",
        &status.runtime,
        Some(&expected_board_device_id),
    )
}

/// Remove a component from one explicit install target. USB validates the
/// expected board id before the ACK-gated widget/delete protocol; SSH freezes
/// the recorded host and uses the shared widget transaction lock plus
/// tombstones so package cleanup cannot race an install.
#[tauri::command]
async fn remove_widget_from_device(
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
    input: RemoveWidgetInput,
) -> Result<RemoveWidgetResult, String> {
    let _update_permit = crate::desktop_update::begin_work()?;
    let component_id = input.component_id.trim().to_string();
    if !is_safe_widget_id(&component_id) {
        return Err("组件 ID 非法；只允许小写字母、数字、- 和 _。".to_string());
    }

    let transport = input.transport.trim().to_ascii_lowercase();
    let preserve_save = input.preserve_save.unwrap_or(true);
    if !preserve_save && !input.clear_device_save_confirmed {
        return Err("清除设备存档需要明确确认；未删除组件。".into());
    }
    if transport == "ssh" {
        if preserve_save { return Err("此 SSH 删除入口不能确认保留设备存档；未删除。请使用支持保留存档的 USB 设备，或明确选择清除设备存档。".into()); }
        let ssh_host = normalize_widget_ssh_host(&input.ssh_host)?
            .ok_or_else(|| "SSH 删除必须指定安装时的目标主机。".to_string())?;
        if !input.board_device_id.trim().is_empty() {
            return Err("SSH 删除不能同时指定 USB boardDeviceId。".to_string());
        }
        let ssh_bin = require_host_command("ssh", "通过 SSH 删除组件需要本机 OpenSSH ssh 命令")?;
        let widget_id = component_id.clone();
        let warning =
            tauri::async_runtime::spawn_blocking(move || -> Result<Option<String>, String> {
                let delete_inner = ssh_widget_delete_inner_script(&widget_id);
                let remote_script = format!(
                    "set -eu; root=/opt/board-runtime; \
                     sudo mkdir -p \"$root\"; \
                     sudo flock -x -w 8 \"$root/.widget-transaction.lock\" \
                       sh -c '{delete_inner}' sh \"$root\"",
                );
                let output = component_ssh::output(
                    Command::new(&ssh_bin).args(component_ssh::OPTIONS).arg(&ssh_host).arg(remote_script), &[],
                ).map_err(|error| format!("SSH 删除结果未确认，请先刷新设备组件清单：{error}"))?;
                if output.status.code() == Some(255) {
                    return Err("SSH 删除结果未确认，请先刷新设备组件清单。".into());
                }
                if output.status.success() {
                    let detail = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    Ok((!detail.is_empty()).then_some(detail))
                } else {
                    let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
                    Err(if detail.is_empty() {
                        format!("ssh exited {}", output.status)
                    } else {
                        format!("SSH 删除组件失败: {}", detail)
                    })
                }
            })
            .await
            .map_err(|error| error.to_string())??;
        return Ok(RemoveWidgetResult {
            ok: true,
            component_id,
            transport: "ssh".to_string(),
            input_config_reset: false,
            warning,
        });
    }

    if transport != "usb" && transport != "ble" {
        return Err("删除传输方式必须明确为 usb、ble 或 ssh。".to_string());
    }
    if normalize_widget_ssh_host(&input.ssh_host)?.is_some() {
        return Err("USB 删除不能同时指定 SSH 主机。".to_string());
    }
    let expected_board_device_id = input.board_device_id.trim().to_string();
    if expected_board_device_id.is_empty() {
        return Err("USB 删除必须指定安装时的 boardDeviceId。".to_string());
    }
    let status = usb_manager.link_status();
    if !status.connected {
        return Err("设备未连接，请先连接设备后再移除组件。".to_string());
    }
    if status.board_device_id != expected_board_device_id {
        return Err(format!(
            "当前 USB 设备与组件安装目标不一致：期望 {}，实际 {}。",
            expected_board_device_id,
            if status.board_device_id.is_empty() {
                "<未识别>"
            } else {
                &status.board_device_id
            }
        ));
    }
    if input.connection_id.is_empty() || status.connection_id != input.connection_id || status.boot_id != input.boot_id {
        return Err("设备连接已变化，请重新确认移除。".into());
    }
    let manager = usb_manager.inner().clone();
    let widget_id = component_id.clone();
    let board_device_id = expected_board_device_id;
    tauri::async_runtime::spawn_blocking(move || {
        manager.remove_widget_on_link(&board_device_id, &widget_id, preserve_save, &input.connection_id, &input.boot_id)?;
        activity_lifecycle::forget(&widget_id, Some(&board_device_id));
        Ok::<(),String>(())
    })
    .await
    .map_err(|error| error.to_string())??;
    Ok(RemoveWidgetResult {
        ok: true,
        component_id,
        transport: "usb".to_string(),
        input_config_reset: false,
        warning: None,
    })
}

/// For a ComponentCenter option label, return the canonical control + event
/// pair written into buttons.json when the user remaps an action.
fn canonical_binding_for_control(control: &str) -> Option<(&'static str, &'static str)> {
    let binding = match control {
        "屏幕点击" => ("屏幕区域", "screen.region.tap"),
        "屏幕长按" => ("屏幕区域", "screen.region.long_press"),
        "SW1 短按" => ("SW1", "button.sw1.short_press"),
        "SW1 双击" => ("SW1", "button.sw1.double_press"),
        "SW1 长按" => ("SW1", "button.sw1.long_press"),
        "SW2 短按" => ("SW2", "button.sw2.short_press"),
        "SW2 双击" => ("SW2", "button.sw2.double_press"),
        "SW3 短按" => ("SW3", "button.sw3.short_press"),
        "SW3 双击" => ("SW3", "button.sw3.double_press"),
        "摇杆中按短按" => ("前方摇杆", "button.encoder.short_press"),
        "摇杆中按长按" => ("前方摇杆", "button.encoder.long_press"),
        "摇杆向上" => ("前方摇杆", "joystick.up"),
        "摇杆向下" => ("前方摇杆", "joystick.down"),
        "摇杆向左" => ("前方摇杆", "knob.rotate_ccw"),
        "摇杆向右" => ("前方摇杆", "knob.rotate_cw"),
        "摇杆左右方向" => ("前方摇杆", "knob.rotate_cw / knob.rotate_ccw"),
        // Backward-compatible labels and event names from encoder hardware.
        "旋钮短按" => ("前方旋钮", "button.encoder.short_press"),
        "旋钮长按" => ("前方旋钮", "button.encoder.long_press"),
        "旋钮顺时针" => ("前方旋钮", "knob.rotate_cw"),
        "旋钮逆时针" => ("前方旋钮", "knob.rotate_ccw"),
        "旋钮双向旋转" => ("前方旋钮", "knob.rotate_cw / knob.rotate_ccw"),
        "旋钮旋转" => ("前方旋钮", "knob.rotate_cw / knob.rotate_ccw"),
        // Backward-compatible labels from older component-center builds.
        "屏幕区域" => ("屏幕区域", "screen.region.tap"),
        _ => return None,
    };
    Some(binding)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PrepareClawpkgForSyncInput {
    path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PreparedClawpkgForSyncResult {
    path: String,
    id: String,
    name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseClawpkgSyncSnapshotInput {
    path: String,
}

fn component_sync_cache_root(app_handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    app_handle
        .path()
        .app_data_dir()
        .map(|path| path.join(COMPONENT_SYNC_CACHE_DIR_NAME))
        .map_err(|error| format!("无法定位组件同步缓存目录: {}", error))
}

fn copy_clawpkg_sync_snapshot(source: &Path, cache_root: &Path) -> Result<PathBuf, String> {
    if !source.exists() {
        return Err(format!("组件安装源已不存在: {}", source.display()));
    }
    let validation = crate::clawpkg::validate_clawpkg_at_path(source)?;
    if !validation.ok {
        return Err(format!(
            "组件安装源校验失败: {}",
            validation.errors.join("; ")
        ));
    }

    fs::create_dir_all(cache_root)
        .map_err(|error| format!("创建组件同步缓存失败 {}: {}", cache_root.display(), error))?;
    let snapshot_root = cache_root.join(uuid::Uuid::new_v4().to_string());
    let snapshot_path = if source.is_dir() {
        snapshot_root.join("package")
    } else {
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .filter(|value| !value.is_empty())
            .unwrap_or("clawpkg");
        snapshot_root.join(format!("package.{}", extension))
    };

    let copied = if source.is_dir() {
        copy_dir_recursive(source, &snapshot_path)
            .map(|_| ())
            .map_err(|error| format!("冻结组件目录失败 {}: {}", source.display(), error))
    } else {
        fs::create_dir_all(&snapshot_root)
            .and_then(|_| fs::copy(source, &snapshot_path).map(|_| ()))
            .map_err(|error| format!("冻结组件文件失败 {}: {}", source.display(), error))
    };
    if let Err(error) = copied {
        let _ = fs::remove_dir_all(&snapshot_root);
        return Err(error);
    }

    match crate::clawpkg::validate_clawpkg_at_path(&snapshot_path) {
        Ok(result) if result.ok => Ok(snapshot_path),
        Ok(result) => {
            let _ = fs::remove_dir_all(&snapshot_root);
            Err(format!(
                "冻结后的组件包校验失败: {}",
                result.errors.join("; ")
            ))
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&snapshot_root);
            Err(error)
        }
    }
}

fn release_clawpkg_sync_snapshot_at_path(
    snapshot_path: &Path,
    cache_root: &Path,
) -> Result<bool, String> {
    if !snapshot_path.exists() {
        return Ok(false);
    }
    let canonical_root = cache_root
        .canonicalize()
        .map_err(|error| format!("无法解析组件同步缓存目录: {}", error))?;
    let canonical_snapshot = snapshot_path
        .canonicalize()
        .map_err(|error| format!("无法解析组件同步快照: {}", error))?;
    let relative = canonical_snapshot
        .strip_prefix(&canonical_root)
        .map_err(|_| "拒绝清理组件同步缓存目录之外的路径".to_string())?;
    let snapshot_id = relative
        .components()
        .next()
        .ok_or_else(|| "组件同步快照路径无效".to_string())?;
    let snapshot_root = canonical_root.join(snapshot_id.as_os_str());
    fs::remove_dir_all(&snapshot_root).map_err(|error| {
        format!(
            "清理组件同步快照失败 {}: {}",
            snapshot_root.display(),
            error
        )
    })?;
    Ok(true)
}

#[tauri::command]
async fn prepare_clawpkg_for_sync(
    app_handle: tauri::AppHandle,
    input: PrepareClawpkgForSyncInput,
) -> Result<PreparedClawpkgForSyncResult, String> {
    let source = PathBuf::from(&input.path);
    let cache_root = component_sync_cache_root(&app_handle)?;
    tauri::async_runtime::spawn_blocking(move || {
        let snapshot_path = copy_clawpkg_sync_snapshot(&source, &cache_root)?;
        let validation = crate::clawpkg::validate_clawpkg_at_path(&snapshot_path)?;
        let manifest = validation
            .manifest
            .ok_or_else(|| "冻结后的组件包缺少 manifest".to_string())?;
        Ok(PreparedClawpkgForSyncResult {
            path: snapshot_path.display().to_string(),
            id: manifest.id,
            name: manifest.name,
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn release_clawpkg_sync_snapshot(
    app_handle: tauri::AppHandle,
    input: ReleaseClawpkgSyncSnapshotInput,
) -> Result<bool, String> {
    let cache_root = component_sync_cache_root(&app_handle)?;
    let path = PathBuf::from(input.path);
    tauri::async_runtime::spawn_blocking(move || {
        release_clawpkg_sync_snapshot_at_path(&path, &cache_root)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn purge_clawpkg_sync_cache(app_handle: tauri::AppHandle) -> Result<bool, String> {
    let cache_root = component_sync_cache_root(&app_handle)?;
    tauri::async_runtime::spawn_blocking(move || {
        if !cache_root.exists() {
            return Ok(false);
        }
        fs::remove_dir_all(&cache_root)
            .map_err(|error| format!("清理组件同步缓存失败 {}: {}", cache_root.display(), error))?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

/// Publish the fixed bundled stock widget, without importing personal watchlist settings.
#[tauri::command]
async fn stock_widget_add(app: tauri::AppHandle) -> Result<component_library::ComponentLibraryEntry, String> {
    let home = get_home_dir()?;
    let source = app.path().resource_dir().map_err(|e| e.to_string())?.join("builtin-clawpkgs/stock-watchlist");
    #[cfg(debug_assertions)]
    let source = if source.exists() { source } else { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs/stock-watchlist") };
    tauri::async_runtime::spawn_blocking(move || component_library::publish_source(&home, &source))
        .await.map_err(|e| e.to_string())?
}

/// Run a community operation and optionally report received media bytes to its caller.
#[tauri::command]
async fn community_request(
    webview: tauri::Webview,
    input: community::CommunityInput,
    progress: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<serde_json::Value, community::CommunityError> {
    let home = get_home_dir()?;
    let preview_cache_dir = webview
        .app_handle()
        .path()
        .app_local_data_dir()
        .ok()
        .map(|dir| dir.join(community::PREVIEW_CACHE_DIR_NAME));
    let channel = progress.map(|id| id.channel_on(webview));
    tauri::async_runtime::spawn_blocking(move || {
        let report = |received, total| {
            if let Some(channel) = &channel { let _ = channel.send((received, total)); }
        };
        community::execute_with_cache(
            &home,
            preview_cache_dir.as_deref(),
            input,
            channel.as_ref().map(|_| &report as &dyn Fn(u64, Option<u64>)),
        )
    })
        .await.map_err(|_| "社区操作未完成，请刷新核对结果".to_string())?
}

#[tauri::command]
async fn load_generation_provider_configs(app: tauri::AppHandle) -> Result<serde_json::Value,String> {
    let dir=app.path().app_data_dir().map_err(|_|"配置目录不可用")?;
    tauri::async_runtime::spawn_blocking(move|| {
        secure_config::load_providers(&dir)
    }).await.map_err(|_|"读取生成配置失败")?
}
#[tauri::command]
async fn save_generation_provider_config(app: tauri::AppHandle,provider_id:String,mut config:serde_json::Value)->Result<String,String>{
    if config.get("apiKey").and_then(|v|v.as_str())==Some(service_credentials::ARK_HANDLE) {
        if let Some(object)=config.as_object_mut(){object.remove("apiKey");}
    }
    let dir=app.path().app_data_dir().map_err(|_|"配置目录不可用")?;
    tauri::async_runtime::spawn_blocking(move||secure_config::save_provider(&dir,&provider_id,config)).await.map_err(|_|"保存生成配置失败")?
}
#[tauri::command]
async fn list_component_library(app: tauri::AppHandle) -> Result<component_library::ComponentLibrarySnapshot, String> {
    let home = get_home_dir()?;
    let bundled=app.path().resource_dir().map_err(|e|e.to_string())?.join("builtin-clawpkgs");
    #[cfg(debug_assertions)]
    let bundled=if bundled.is_dir(){bundled}else{PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs")};
    tauri::async_runtime::spawn_blocking(move || {
        component_library::ensure_bundled_for_ui(&home,&bundled)?;
        component_library::list(&home)
    })
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_component_edition(component: String, pet_name: Option<String>, portrait: Option<Vec<u8>>)
    -> Result<component_library::ComponentLibraryEntry, String> {
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move ||
        component_library::offline_editions::import(&home, &component, pet_name.as_deref(), portrait)
    ).await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn import_hachiapp(path: String) -> Result<component_library::ComponentLibraryEntry, String> {
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move || component_library::import_hachiapp(&home, &PathBuf::from(path)))
        .await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn read_component_wasm_preview(id: String, version_hash: String, sha256: String) -> Result<Vec<u8>, String> {
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move || {
        let module = component_library::wasm_preview_module(&home, &id, &version_hash, &sha256)?;
        petui_authoring::validate_wasm(&module)?;
        Ok(module)
    }).await.map_err(|error| error.to_string())?
}

#[tauri::command]
async fn open_wasm_preview(bytes: Vec<u8>, epoch: u64, offset: i32) -> Result<String,String> {
    tauri::async_runtime::spawn_blocking(move || wasm_preview_session::open(bytes,epoch,offset)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn tick_wasm_preview(id: String, dt: u32, events: Vec<[i32;3]>, epoch: u64, offset: i32) -> Result<Vec<serde_json::Value>,String> {
    tauri::async_runtime::spawn_blocking(move || wasm_preview_session::tick(&id,dt,events,epoch,offset)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn close_wasm_preview(id: String) { let _=tauri::async_runtime::spawn_blocking(move || wasm_preview_session::close(&id)).await; }

#[tauri::command]
async fn read_component_wasm_audio(id: String, version_hash: String, sha256: String) -> Result<tauri::ipc::Response, String> {
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move || {
        component_library::wasm_preview_audio(&home, &id, &version_hash, &sha256)
            .map(tauri::ipc::Response::new)
    }).await.map_err(|error| error.to_string())?
}

/// Inspect an arbitrary package for sync preflight without publishing it.
#[tauri::command]
async fn inspect_clawpkg(path: String) -> Result<component_library::ComponentLibraryEntry, String> {
    let path = PathBuf::from(path);
    tauri::async_runtime::spawn_blocking(move || component_library::inspect(&path))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn delete_component_from_library(
    input: component_library::DeleteLibraryComponentInput,
) -> Result<component_library::DeleteLibraryComponentResult, String> {
    let home = get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move || component_library::delete(&home, input))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
async fn list_removed_components() -> Result<Vec<component_library::RemovedComponent>,String> {
    let home=get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move||component_library::removed(&home)).await.map_err(|e|e.to_string())?
}
#[tauri::command]
async fn restore_removed_component(recovery_id:String) -> Result<(),String> {
    let home=get_home_dir()?;
    tauri::async_runtime::spawn_blocking(move||component_library::restore(&home,&recovery_id)).await.map_err(|e|e.to_string())?
}

#[tauri::command]
async fn install_codex_community_pet(
    pet_id: String,
) -> Result<codex_import::CodexCommunityInstallResult, String> {
    tauri::async_runtime::spawn_blocking(move || codex_import::install_codex_community_pet(&pet_id))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn open_external_url(url: String) -> Result<(), String> {
    let target = resolve_open_target(&url)?;
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        #[cfg(target_os = "macos")]
        let status = command_for_host("open").arg(&target).status();
        #[cfg(target_os = "linux")]
        let status = command_for_host("xdg-open").arg(&target).status();
        #[cfg(target_os = "windows")]
        let status: Result<std::process::ExitStatus,std::io::Error> = {
            use std::os::windows::{ffi::OsStrExt,process::ExitStatusExt};
            // OAuth URLs contain '&'. Never pass them through cmd.exe or a shell.
            let url: Vec<u16> = std::ffi::OsStr::new(&target).encode_wide().chain(Some(0)).collect();
            let verb: Vec<u16> = std::ffi::OsStr::new("open").encode_wide().chain(Some(0)).collect();
            let code = unsafe { windows_sys::Win32::UI::Shell::ShellExecuteW(std::ptr::null_mut(),verb.as_ptr(),url.as_ptr(),std::ptr::null(),std::ptr::null(),1) } as isize;
            if code<=32 { Err(std::io::Error::other("无法打开系统浏览器")) } else { Ok(std::process::ExitStatus::from_raw(0)) }
        };
        match status {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("打开外部资源失败 (exit {:?})", s.code())),
            Err(e) => Err(format!("打开外部资源失败: {}", e)),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn resolve_open_target(input: &str) -> Result<String, String> {
    let trimmed = input.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return Ok(trimmed.to_string());
    }
    Err("仅支持 http(s) 外部链接".to_string())
}

fn normalize_agent_id(value: &str) -> Option<String> {
    let normalized = value.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "codex" => Some("codex".to_string()),
        "claude" | "claude-code" => Some("claude-code".to_string()),
        "openclaw" => Some("openclaw".to_string()),
        "mimo" | "mimo-code" | "mimocode" => Some("mimocode".to_string()),
        "deepseek-harness" | "deepseek" | "dsh" => Some("deepseek-harness".to_string()),
        "workbuddy" | "work-buddy" => Some("workbuddy".to_string()),
        "devin" | "devin-desktop" | "devin desktop" => Some("devin".to_string()),
        "copilot" | "copilot-cli" => Some("copilot-cli".to_string()),
        "gemini" | "gemini-cli" => Some("gemini-cli".to_string()),
        "cursor" | "cursor-agent" | "cursor agent" => Some("cursor-agent".to_string()),
        id @ ("doubao-work" | "trae") => Some(id.to_string()),
        "qianwen-work" | "qianwen" | "qwenwork" | "qwenworkcn" | "qwen-work" => {
            Some("qianwen-work".to_string())
        }
        "minimax" | "minimax code" | "minimax-code" | "minimax agent" | "minimax-agent" => Some("minimax".to_string()),
        "qoder" | "qoder-cn" | "qoder cn" | "qodercli" | "qoderclicn" => Some("qoder".to_string()),
        "kiro" | "kiro-ide" | "kiro-cli" => Some("kiro".to_string()),
        "mico" => Some("mico".to_string()),
        "orca" => Some("orca".to_string()),
        "pi" => Some("pi".to_string()),
        "opencode" | "open-code" | "open code" | "opencode-cli" | "opencode-v2" => {
            Some("opencode".to_string())
        }
        _ => {
            if normalized.is_empty() {
                None
            } else {
                Some(normalized)
            }
        }
    }
}

fn compact_usb_state_payload(source: &str, payload: &serde_json::Value) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    out.insert(
        "source".to_string(),
        serde_json::Value::String(source.to_string()),
    );

    for key in [
        "state",
        "rawState",
        "reason",
        "event",
        "channel",
        "sessionId",
        "ts",
    ] {
        if let Some(value) = payload.get(key) {
            out.insert(key.to_string(), value.clone());
        }
    }

    if let Some(value) = payload.get("sessionTitle").and_then(|value| value.as_str()) {
        out.insert("sessionTitle".to_string(), serde_json::json!(value));
    }
    if let Some(display) = payload.get("display").and_then(|value| value.as_object()) {
        if let Some(title) = display.get("title").and_then(|value| value.as_str()) {
            out.insert("displayTitle".to_string(), serde_json::json!(title));
        }
        if let Some(content) = display.get("content").and_then(|value| value.as_str()) {
            out.insert("displayContent".to_string(), serde_json::json!(content));
        }
        if let Some(status) = display.get("status").and_then(|value| value.as_str()) {
            out.insert("statusText".to_string(), serde_json::json!(status));
        }
    }

    if let Some(ts_ms) = payload.get("tsMs").and_then(|value| value.as_u64()) {
        out.insert("tsMs".to_string(), serde_json::json!(ts_ms));
    } else {
        out.insert(
            "tsMs".to_string(),
            serde_json::json!(current_timestamp_ms()),
        );
    }

    for key in ["dailyTokenUsage", "tokenUsage", "token_usage", "usage"] {
        if let Some(value) = payload.get(key).and_then(|value| value.as_object()) {
            out.insert(
                "tokenUsage".to_string(),
                serde_json::Value::Object(value.clone()),
            );
            if key == "dailyTokenUsage" {
                out.insert("tokenUsagePeriod".to_string(), serde_json::json!("today"));
            }
            break;
        }
    }

    if let Some(value) = payload.get("metrics").and_then(|value| value.as_object()) {
        out.insert(
            "metrics".to_string(),
            serde_json::Value::Object(value.clone()),
        );
    }

    if !out.contains_key("state") {
        if let Some(raw_state) = payload.get("rawState").and_then(|value| value.as_str()) {
            out.insert("state".to_string(), serde_json::json!(raw_state));
        }
    }

    serde_json::Value::Object(out)
}

fn compact_usb_daily_stats_payload(
    source: &str,
    payload: &serde_json::Value,
) -> Option<serde_json::Value> {
    let daily_usage = payload.get("dailyTokenUsage")?.as_object()?.clone();
    let ts_ms = payload
        .get("tsMs")
        .and_then(|value| value.as_u64())
        .unwrap_or_else(current_timestamp_ms);
    Some(serde_json::json!({
        "source": source,
        "tokenUsage": daily_usage,
        "tokenUsagePeriod": "today",
        "tsMs": ts_ms,
    }))
}

fn build_disabled_usb_state_payload(source: &str) -> serde_json::Value {
    serde_json::json!({
        "source": source,
        "state": "idle",
        "reason": "source.disabled",
        "event": "source.disabled",
        "tsMs": current_timestamp_ms(),
    })
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_u16_env(name: &str) -> Option<u16> {
    non_empty_env(name).and_then(|value| value.parse::<u16>().ok())
}

fn normalize_state_for_board(value: &str) -> String {
    match value.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "thinking" | "tool_running" | "working" => "working".to_string(),
        "speaking" => "speaking".to_string(),
        "waiting_user" | "waiting" | "needs_user" => "waiting_user".to_string(),
        "done" | "complete" | "completed" => "done".to_string(),
        "error" | "failed" => "error".to_string(),
        "idle" | "" => "idle".to_string(),
        _ => "idle".to_string(),
    }
}

fn fallback_speech_text_for_state(state: &str) -> &'static str {
    match state {
        "working" => "努力工作中",
        "speaking" => "正在回复",
        "waiting_user" => "等你确认",
        "done" => "任务完成",
        "error" => "出错了",
        _ => "休息中",
    }
}

fn speech_text_for_state_payload(payload: &serde_json::Value, state: &str) -> String {
    first_non_empty_string_field(
        payload,
        &[
            "displayContent",
            "display_content",
            "speechText",
            "speech_text",
            "content",
            "text",
            "message",
        ],
    )
    .unwrap_or_else(|| fallback_speech_text_for_state(state).to_string())
}

fn pet_screens_config_paths() -> Result<Vec<PathBuf>, String> {
    let home = get_home_dir()?;
    Ok(vec![
        home.join(CLAW_PET_DIR_NAME).join(PET_SCREENS_FILE_NAME),
        home.join(LEGACY_OPENCLAW_DIR_NAME)
            .join(PET_SCREENS_FILE_NAME),
    ])
}

fn read_pet_screen_ssh_fallback_from_file(path: &Path) -> Option<SshStateFallbackTarget> {
    let raw = fs::read_to_string(path).ok()?;
    let store: PetScreensStoreFile = serde_json::from_str(&raw).ok()?;
    let active = store.active_board_device_id.trim();
    let screen = store
        .screens
        .iter()
        .find(|screen| !active.is_empty() && screen.board_device_id.trim() == active)
        .or_else(|| store.screens.first())?;
    let host = if !screen.ssh_host.trim().is_empty() {
        screen.ssh_host.trim().to_string()
    } else if !screen.ssh_user.trim().is_empty() && !screen.host.trim().is_empty() {
        format!("{}@{}", screen.ssh_user.trim(), screen.host.trim())
    } else {
        String::new()
    };
    if host.is_empty() {
        return None;
    }
    Some(SshStateFallbackTarget {
        host,
        port: screen.ssh_port,
        password: screen.ssh_password.trim().to_string(),
        root_dir: if screen.ssh_root_dir.trim().is_empty() {
            DEFAULT_BOARD_RUNTIME_ROOT.to_string()
        } else {
            screen.ssh_root_dir.trim().to_string()
        },
    })
}

fn resolve_ssh_state_fallback_target() -> Option<SshStateFallbackTarget> {
    if let Some(host) = non_empty_env("PET_MANAGER_STATE_FALLBACK_SSH_HOST")
        .or_else(|| non_empty_env("PET_CLAW_STATE_FALLBACK_SSH_HOST"))
    {
        return Some(SshStateFallbackTarget {
            host,
            port: parse_u16_env("PET_MANAGER_STATE_FALLBACK_SSH_PORT")
                .or_else(|| parse_u16_env("PET_CLAW_STATE_FALLBACK_SSH_PORT")),
            password: non_empty_env("PET_MANAGER_STATE_FALLBACK_SSH_PASSWORD")
                .or_else(|| non_empty_env("PET_CLAW_STATE_FALLBACK_SSH_PASSWORD"))
                .unwrap_or_default(),
            root_dir: non_empty_env("PET_MANAGER_STATE_FALLBACK_ROOT")
                .or_else(|| non_empty_env("PET_CLAW_STATE_FALLBACK_ROOT"))
                .unwrap_or_else(|| DEFAULT_BOARD_RUNTIME_ROOT.to_string()),
        });
    }

    let paths = pet_screens_config_paths().ok()?;
    paths
        .iter()
        .find_map(|path| read_pet_screen_ssh_fallback_from_file(path))
}

fn build_ssh_fallback_debug_json(
    source: &str,
    payload: &serde_json::Value,
    state: &str,
    event: &str,
    reason: &str,
    now_ms: u64,
) -> String {
    let session_id = first_non_empty_string_field(payload, &["sessionId", "session_id"]);
    let session_key = first_non_empty_string_field(payload, &["sessionKey", "session_key"]);
    let active_key = session_id
        .as_ref()
        .map(|id| format!("{source}:session:{id}"))
        .or_else(|| {
            session_key
                .as_ref()
                .map(|id| format!("{source}:session:{id}"))
        })
        .unwrap_or_else(|| format!("{source}:source:{source}"));
    serde_json::json!({
        "resolvedState": state,
        "resolvedEvent": event,
        "activeSessionKey": active_key,
        "lastReason": reason,
        "updatedAtMs": now_ms,
        "records": [{
            "sessionKey": active_key,
            "source": source,
            "state": state,
            "event": event,
            "seq": 0,
            "updatedAtMs": now_ms,
            "displayUntilMs": 0,
            "candidate": true
        }]
    })
    .to_string()
}

fn build_ssh_state_fallback_command(target: &SshStateFallbackTarget) -> Result<Command, String> {
    let ssh_host = normalize_widget_ssh_host(&target.host)?
        .ok_or_else(|| "SSH 目标不能为空".to_string())?;
    let mut command = if target.password.is_empty() {
        let mut command = command_for_host("ssh");
        command.arg("-o").arg("BatchMode=yes");
        command
    } else {
        let mut command = command_for_host("sshpass");
        command.arg("-e").arg("ssh");
        command.env("SSHPASS", &target.password);
        command
    };
    // Keep OpenSSH's persistent known_hosts policy: trust on first use, reject
    // changed host keys. Never discard host identity to make password auth work.
    command
        .arg("-o")
        .arg("StrictHostKeyChecking=accept-new")
        .arg("-o")
        .arg("ConnectTimeout=2");
    if let Some(port) = target.port {
        command.arg("-p").arg(port.to_string());
    }
    command.arg(ssh_host);
    Ok(command)
}

#[cfg(test)]
#[path = "ssh_security_tests.rs"]
mod ssh_security_tests;

fn send_state_via_ssh_fallback(source: &str, payload: &serde_json::Value) -> Result<(), String> {
    let target = resolve_ssh_state_fallback_target()
        .ok_or_else(|| "未配置 SSH 状态 fallback 目标。".to_string())?;
    let mut command = build_ssh_state_fallback_command(&target)?;
    let state = normalize_state_for_board(
        payload
            .get("state")
            .and_then(|value| value.as_str())
            .unwrap_or("idle"),
    );
    let event = first_non_empty_string_field(payload, &["event"]).unwrap_or_default();
    let reason = first_non_empty_string_field(payload, &["reason"]).unwrap_or_default();
    let speech = speech_text_for_state_payload(payload, &state);
    let now_ms = current_timestamp_ms();
    let debug_json =
        build_ssh_fallback_debug_json(source, payload, &state, &event, &reason, now_ms);
    let script = format!(
        "set -eu\nroot={root}\nstate={state}\nevent={event}\nspeech={speech}\ndebug_json={debug_json}\nsudo mkdir -p \"$root\"\nprintf '%s' \"$state\" | sudo tee \"$root/.current-state\" >/dev/null\nprintf '%s' \"$event\" | sudo tee \"$root/.current-event\" >/dev/null\nprintf '%s' \"$speech\" | sudo tee \"$root/.current-speech\" >/dev/null\nprintf '%s' \"$debug_json\" | sudo tee \"$root/.debug-session-state.json\" >/dev/null\n",
        root = shell_quote(&target.root_dir),
        state = shell_quote(&state),
        event = shell_quote(&event),
        speech = shell_quote(&speech),
        debug_json = shell_quote(&debug_json),
    );

    let output = command
        .arg(script)
        .output()
        .map_err(|error| format!("SSH fallback 启动失败: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(format!(
            "SSH fallback 写入失败 ({}): {}",
            output.status, stderr
        ))
    }
}

mod agent_delivery;
use agent_delivery::*;

mod usb_discovery;
use usb_discovery::start_usb_auto_connect;

#[tauri::command]
fn frontend_startup_generation(window: tauri::WebviewWindow, supervisor: tauri::State<'_,startup_supervision::Supervisor>) -> Result<serde_json::Value,String> {
    if window.label()!="main" {return Err("startup window not allowed".into());}
    supervisor.challenge()
}
#[tauri::command]
fn frontend_startup_ready(window: tauri::WebviewWindow, supervisor: tauri::State<'_,startup_supervision::Supervisor>, generation:u64, token:String) -> Result<bool,String> {
    if window.label()!="main" || token.len()>64 {return Err("startup confirmation invalid".into());}
    Ok(supervisor.ready(generation,&token))
}

#[tauri::command]
fn set_keep_awake_mode(block_sleep: bool) -> Result<(), String> {
    keep_awake::set_mode(block_sleep)
}

pub fn run() {
    let background = std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--background"));
    run_host(false, !background);
}

pub fn client_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// A statusLine subprocess must never start a window, device runtime or tray.
pub fn handle_claude_status_line() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--claude-quota-statusline")) {
        return false;
    }
    if args.next().is_some_and(|arg| arg != "--quiet") || args.next().is_some() {
        std::process::exit(2);
    }
    agent_quota::status_line();
    true
}

/// The standalone binary owns the tray and device lifetimes. A second
/// launch can request a window but must never start a second device owner.
#[cfg(feature = "embedded-ui")]
pub fn run_standalone(show: bool) {
    run_host(true, show);
}

fn run_host(standalone: bool, show: bool) {
    #[cfg(target_os = "macos")]
    if !cfg!(feature = "composer-diagnostic")
        && std::env::args_os().nth(1).as_deref() != Some(std::ffi::OsStr::new("--after-desktop-update"))
        && core_activation::signal(show) {
        return;
    }
    #[cfg(target_os = "macos")]
    if !cfg!(feature = "composer-diagnostic") && !desktop_takeover_macos::prepare_launch() {
        return;
    }
    #[cfg(windows)]
    let login = std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--bridge-login"));
    #[cfg(windows)]
    let restore_event = if cfg!(feature = "composer-diagnostic") {
        None
    } else {
        if login && !windows_login::has_device().unwrap_or(false) {
            let _ = windows_login::retire_if_unbound();
            return;
        }
        match windows_login::instance::claim(login || !show) {
            Ok(None) => return,
            Ok(event) => event,
            Err(_) => {
                // The journal lock below remains the final ownership check.
                eprintln!("[desktop-launch] window restore event unavailable");
                None
            }
        }
    };
    #[cfg(not(windows))]
    let login = false;
    let usb_manager = usb_serial::UsbSerialManager::new();
    let usb_for_auto = usb_manager.clone();
    let owns_runtime = std::sync::Arc::new(AtomicBool::new(false));
    let owns_runtime_at_setup = owns_runtime.clone();

    let background = !cfg!(feature = "composer-diagnostic")
        && cfg!(any(windows, target_os = "macos")) && (login || !show);
    #[cfg(not(target_os = "macos"))]
    let _ = standalone;
    let mut context = tauri::generate_context!();
    if background {
        if let Some(main) = context.config_mut().app.windows.iter_mut().find(|w|w.label=="main") {
            main.create=false;
        }
    }
    let app = tauri::Builder::default()
        .manage(startup_supervision::Supervisor::default())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_http::init())
        .plugin(tauri_plugin_dialog::init())
        .on_page_load(|webview, payload| {
            if webview.label()=="main" && matches!(payload.event(),tauri::webview::PageLoadEvent::Started) {
                client_activity::native("desktop", "webview_start", "info");
                if let Some(supervisor)=webview.app_handle().try_state::<startup_supervision::Supervisor>() {
                    supervisor.navigate();
                }
            }
            // Only application-owned asset URL structure; no query, fragment or user paths.
            let url = payload.url();
            let path = url.path();
            let safe_path = if path == "/" || path == "/index.html" { path }
                else if path.starts_with("/assets/") && path.bytes().all(|b|b.is_ascii_alphanumeric()||b"/._-".contains(&b)) { path }
                else { "/<redacted>" };
            let safe_host = match url.host_str() { Some("localhost")=>"localhost", Some("tauri.localhost")=>"tauri.localhost", _=>"<redacted>" };
            let port = url.port().map(|port|format!(":{port}")).unwrap_or_default();
            eprintln!("[webview-load] window={} phase={:?} url={}://{}{}{}",
                if webview.label()=="main" {"main"} else {"other"}, payload.event(),
                url.scheme(), safe_host, port, safe_path);
        })
        .setup(move |app| {
            if cfg!(feature = "composer-diagnostic") {
                app.manage(program_autostart::ProgramAutostartState::unavailable());
                // No auto-connect, no credential reads/migrations, no audio,
                // no bridge and no persistent settings in the diagnostic app.
                if let Some(window) = app.get_webview_window("main") { window.show()?; }
                return Ok(());
            }
            let usb_transfer_log =
                app.path().app_local_data_dir().map_err(|error| error.to_string())
                    .and_then(|dir| usb_serial::configure_transfer_logging(&dir));
            if usb_transfer_log.is_err() {
                // Another launch may have won the journal lock after discovery.
                // Leave the window hidden and do not start USB or the sidecars.
                #[cfg(target_os = "macos")]
                for _ in 0..6 {
                    if core_activation::signal(show) {
                        app.handle().exit(0);
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(80));
                }
                eprintln!("[desktop-launch] USB safety storage unavailable");
                #[cfg(windows)]
                if !login {
                    windows_login::instance::storage_error();
                }
                app.handle().exit(1);
                return Ok(());
            }
            owns_runtime_at_setup.store(true, Ordering::Release);
            if let Ok(dir) = app.path().app_local_data_dir() {
                client_activity::configure(&dir);
            }
            if device_bindings_path().and_then(|path| device_bindings::BindingFile::initialize(&path)).is_err() {
                client_activity::native("desktop", "binding_storage", "error");
                eprintln!("[desktop-launch] device binding permissions unavailable");
            }
            #[cfg(target_os = "macos")]
            if let Some(board) = desktop_ble_target() {
                start_ble_transport(app.handle().clone(), usb_for_auto.clone());
                if let Some(link) = BLE_TRANSPORT.get() { link.set_target(Some(board)); }
            }
            let authoring_app = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = prepare_petui_authoring(authoring_app).await {
                    client_activity::native("petui", "prepare", "error");
                    eprintln!("[petui-prepare] {error}");
                } else {
                    client_activity::native("petui", "prepare", "ok");
                }
            });
            if let Err(error) = sync_usb_desktop_device_id(&usb_for_auto) {
                eprintln!("[usb-identity] desktop id unavailable: {error}");
            }
            let disconnect_emitter = app.handle().clone();
            usb_for_auto.set_disconnect_listener(Arc::new(move |board_id| {
                notify_usb_board_disconnected(&disconnect_emitter, &board_id);
            }));
            lan_agent::start(app.handle().clone(), usb_for_auto.clone());
            start_usb_host_heartbeat(usb_for_auto.clone());
            agent_quota::start_background(app.handle().clone());
            start_usb_state_forwarder(usb_for_auto.clone());
            session_lease::start(usb_for_auto.clone());
            dsh_approval::start(usb_for_auto.clone());
            app.state::<startup_supervision::Supervisor>().start(app.handle().clone())?;
            #[cfg(target_os = "macos")]
            if let Err(error) = desktop_window::guard_macos_system_quit(app.handle()) {
                eprintln!("[desktop-menu] system Quit guard unavailable: {error}");
            }
            #[cfg(target_os="macos")]
            if let Err(error)=desktop_window::route_macos_quit(app.handle()){
                eprintln!("[desktop-menu] guarded Quit unavailable: {}",error);
            }
            // The tray is optional: shell/icon failures must not prevent the
            // foreground app from starting. Without a tray, Close still exits.
            let tray = desktop_window::init_tray(app.handle());
            if let Err(error)=&tray {
                eprintln!("[desktop-tray] unavailable; keeping foreground close/exit behavior: {}",error);
            }
            if background {
                desktop_window::residency::start_background(app.handle());
            } else if !login || tray.is_err() {
                desktop_window::fit(app.handle(),true);
            }
            #[cfg(target_os = "macos")]
            if standalone {
                // Do not accept activation until exclusive USB journal
                // ownership and all tray creation decisions have completed.
                core_activation::listen(app.handle().clone())?;
            }
            #[cfg(windows)]
            if let Some(event) = restore_event {
                windows_login::instance::listen(app.handle().clone(), event)?;
            }
            let bundled=app.path().resource_dir()?.join("builtin-clawpkgs");
            #[cfg(debug_assertions)]
            let bundled=if bundled.is_dir(){bundled}else{PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs")};
            component_library::configure_bundled_host(get_home_dir().map_err(std::io::Error::other)?,bundled);
            if let Ok(app_data_dir) = app.path().app_data_dir() {
                devin_cloud::start_polling(&app_data_dir);
            }
            // Optional PC-online policy must never propagate a storage/lock/host
            // failure into setup. Always manage the availability wrapper.
            let autostart=match (app.path().app_data_dir(),get_home_dir()){
                (Ok(dir),Ok(home))=>program_autostart::native::configure(&dir.join("program-autostart"),home,usb_for_auto.clone()),
                _=>program_autostart::ProgramAutostartState::unavailable(),
            };
            app.manage(autostart);
            #[cfg(any(target_os = "macos", target_os = "linux"))]
            volcengine_asr::configure_storage_dir(app.path().app_data_dir()?)
                .map_err(std::io::Error::other)?;
            voice_chat_settings::configure_storage_dir(app.path().app_data_dir()?)
                .map_err(std::io::Error::other)?;
            llm_network::configure_storage_dir(app.path().app_data_dir()?)
                .map_err(std::io::Error::other)?;
            if let Ok(dir) = app.path().app_log_dir() { generation_diagnostics::configure(dir); }
            if let Err(error) = stock_quotes::configure(app.path().app_data_dir()?) {
                eprintln!("[stocks] {error}");
            }
            stock_quotes::start(usb_for_auto.clone());
            todos::configure(app.path().app_data_dir()?);
            auth_provider::configure(app.path().app_data_dir()?);
            shared_location::configure(app.path().app_local_data_dir()?);
            local_widget_data::start(usb_for_auto.clone(), app.path().app_local_data_dir()?);
            music_player::configure(app.path().app_data_dir()?,usb_for_auto.clone());
            component_media::configure(app.path().app_data_dir()?,usb_for_auto.clone());
            component_app::configure(app.path().app_data_dir()?,usb_for_auto.clone(),app.handle().clone());
            lan_agent::component_events::start(usb_for_auto.clone());
            #[cfg(windows)]
            component_desktop_input::windows_activity::install(app)?;
            component_desktop_input::start(usb_for_auto.clone())?;
            if let Ok(dir) = app.path().app_local_data_dir() {
                if let Err(error) = component_desktop_input::keyboard_view::configure(dir, usb_for_auto.clone()) {
                    eprintln!("[keyboard-detection] {error}");
                }
            }
            smart_home::configure_storage_dir(app.path().app_data_dir()?)
                .map_err(std::io::Error::other)?;
            realtime_chat_log::configure(&app.path().app_local_data_dir()?)
                .map_err(std::io::Error::other)?;
            // Resolve tool paths lazily. An unconfigured launch should not
            // start a login shell or npm just to warm unused CLI caches.
            let handle = app.handle().clone();
            start_usb_auto_connect(usb_for_auto, handle.clone());
            start_p4_ready_migration(handle.clone());
            // Start local Agent monitors once a desktop identity or device
            // pairing is available. Rust owns the device transports.
            thread::spawn(move || {
                thread::sleep(Duration::from_secs(3));
                if let Err(error) = ensure_bridge_runtime_blocking(
                    handle,
                    Some(EnsureBridgeRuntimeInput {
                        force_restart: false,
                    }),
                ) {
                    eprintln!("[bridge-auto] start skipped: {}", error);
                }
            });
            voice_engine::start(app.handle().clone());
            Ok(())
        })
        .manage(usb_manager)
        .invoke_handler(tauri::generate_handler![
            client_activity::record_client_activity,
            diagnostic_export::export_diagnostic_logs,
            agent_quota::agent_quota_snapshot,
            agent_quota::agent_quota_refresh,
            agent_quota::agent_quota_set_source,
            #[cfg(not(windows))]
            agent_quota::agent_quota_connect,
            agent_quota::agent_quota_claude_command,
            local_bridge_request,
            desktop_login::desktop_login_status,
            desktop_navigation::take_usb_navigation,
            desktop_login::set_desktop_login,
            desktop_update::check_desktop_update,
            desktop_update::install_desktop_update,
            desktop_update::cancel_desktop_update,
            agent_session_feed::subscribe_agent_session_feed,
            agent_session_feed::unsubscribe_agent_session_feed,
            device_snapshot::device_connection_snapshot,
            device_write::device_update_firmware,
            device_write::device_install_component,
            lan_agent::lan_agent_pair,
            lan_agent::lan_agent_discover,
            lan_agent::lan_agent_pair_confirm,
            lan_agent::lan_agent_forget,
            lan_agent::lan_agent_pair_status,
            lan_agent::lan_device_status,
            lan_agent::lan_connection_snapshot,
            lan_agent::navigation::take_wifi_navigation,
            lan_agent::lan_follow_agent,
            lan_agent::test_message::send_device_test_message,
            lan_agent::appearance::lan_sync_appearance,
            lan_agent::appearance::lan_read_appearance_slot,
            lan_agent::appearance::lan_query_active_appearance,
            lan_agent::appearance::lan_sync_global_audio_cues,
            lan_agent::lan_volume_request,
            lan_agent::lan_volume_result,
            lan_agent::lan_bluetooth_keyboard_config,
            lan_agent::lan_panel_control,
            lan_agent::component::lan_component_preview,
            lan_agent::component::repair_component_thumbnail,
            lan_agent::reboot::lan_reboot,
            lan_agent::trust::lan_trust_usb,
            lan_agent::lan_agent_sessions,
            appearance_recovery_ipc::usb_reconcile_appearance_unknown,
            appearance_recovery_ipc::usb_query_active_appearance,
            usb_recover_appearance_serial,
            usb_appearance_serial_reset_required,
            reference_image::reference_image_mount,
            reference_image::reference_image_action,
            desktop_window::set_exit_reasons,
            stock_quotes::stock_watchlist_status,
            local_tools::local_tool_execute,
            local_tools::local_tool_definitions,
            music_player::music_player_request,
            component_media::component_extension_request,
            component_app::component_app_request,
            component_voice::component_speech_set_pet_voice,
            music_player::music_player_import,
            local_widget_data::local_widget_snapshot,
            media_now_playing::media_now_playing_enabled,
            media_now_playing::media_now_playing_set_enabled,
            shared_location::shared_location_status,
            shared_location::shared_location_suggest,
            shared_location::shared_location_configure,
            auth_provider::auth_provider_status,
            auth_provider::auth_provider_forget,
            codex_accounts::codex_accounts_request,
            component_python::component_python_request,
            stock_quotes::stock_watchlist_save,
            stock_quotes::stock_watchlist_refresh,
            stock_quotes::stock_quote_lookup,
            stock_quotes::stock_search,
            stock_widget_add,
            smart_home::smart_home_request,
            smart_home::smart_home_cancel,
            smart_home::smart_home_chat,
            realtime_chat::realtime_chat_start,
            realtime_chat::realtime_chat_stop,
            realtime_chat::realtime_chat_status,
            realtime_chat::persona_voice_preview,
            realtime_chat::reserve_persona_voice_preview,
            realtime_chat::cancel_persona_voice_preview,
            realtime_chat::realtime_chat_update_persona,
            realtime_chat::load_realtime_voice_volume,
            realtime_chat::save_realtime_voice_volume,
            realtime_chat::load_voice_chat_settings,
            realtime_chat::list_voice_chat_models,
            realtime_chat::test_voice_chat_model,
            realtime_chat::save_voice_chat_settings,
            realtime_chat::clear_voice_chat_secret,
            devin_cloud_get_config,
            devin_cloud_save_config,
            devin_cloud_test,
            llm_network::load_llm_network_settings,
            llm_network::save_llm_network_settings,
            llm_network::test_llm_network_settings,
            wifi_get_status,
            wifi_connect_ap,
            wifi_restore,
            device_get_pairing_state,
            device_get_wifi_scan,
            device_apply_config,
            device_poll_pairing_result,
            get_or_create_desktop_device_id,
            save_device_binding,
            load_device_bindings,
            remove_device_binding,
            audio_bridge_signal,
            button_config_signal,
            check_codex_accessibility_permission,
            write_workbuddy_voice_test_draft,
            check_voice_composer_readiness,
            dsh_connection_status,
            connect_dsh_desktop,
            dsh_pair_session,
            request_codex_accessibility_permission,
            set_p4_session_binding,
            set_keep_awake_mode,
            check_agent_switch,
            dispatch_remote_cli_binding,
            load_bridge_profile,
            save_bridge_profile,
            load_dsh_approval_timeout,
            save_dsh_approval_timeout,
            clear_bridge_profile,
            load_agent_selection,
            save_agent_selection,
            ensure_bridge_runtime,
            stop_bridge_runtime,
            load_device_asr_settings,
            save_device_asr_settings,
            load_custom_speech_settings,
            save_custom_speech_stage,
            test_custom_speech_stage,
            save_speech_settings,
            test_device_asr_settings,
            test_device_tts_settings,
            ensure_device_voice_runtime,
            ensure_voice_runtime,
            stop_voice_runtime,
            detect_local_agents,
            download_bytes,
            http_request_text,
            check_ffmpeg_available,
            list_codex_pets,
            import_codex_pet,
            install_codex_community_pet,
            open_external_url,
            usb_scan_devices,
            usb_connect,
            usb_disconnect,
            usb_send_state,
            usb_send_speech,
            usb_bubble_pixels_ready,
            usb_send_bubble_pixels,
            usb_send_command,
            usb_audio_capture_control,
            usb_get_status,
            usb_device_volume,
            usb_set_screen_page,
            usb_set_bubble_opacity,
            device_settings::usb_set_sleep_schedule,
            sleep_wake::usb_wake_sleeping_device,
            sleep_wake::usb_wake_and_disable_sleep,
            sleep_wake::usb_wake_and_set_sleep_schedule,
            device_settings::usb_set_boot_target,
            component_activity_control,
            component_desktop_input,
            component_keyboard_view,
            wasm_component_config_read,
            wasm_component_config_save,
            usb_activate_installed_widget,
            usb_get_background_programs,
            usb_start_background_program,
            usb_stop_background_program,
            app_catalog::usb_catalog_inspect,
            app_catalog::usb_catalog_reconcile,
            program_autostart::program_autostart_get,
            program_autostart::program_autostart_inspect,
            program_autostart::program_autostart_enable,
            program_autostart::program_autostart_disable,
            program_autostart::program_autostart_observe,
            program_autostart::program_autostart_suppress_boot,
            program_autostart::program_autostart_component_changed,
            program_autostart::program_autostart_device_changed,
            usb_apply_wifi,
            usb_get_diagnostics,
            frontend_startup_generation,
            frontend_startup_ready,
            usb_get_button_config,
            desktop_ble_setting,
            open_system_bluetooth_settings,
            usb_bluetooth_keyboard_config,
            usb_reset_input_config,
            usb_reboot_device,
            usb_get_bundled_firmware_info,
            shared_font::ensure_device_bubble_font,
            prepare_p4_appearance,
            list_appearance_sources,
            usb_serial::appearance_edit::replace_appearance_family,
            usb_serial::appearance_uploads::reserve_appearance_upload,
            usb_serial::appearance_uploads::abandon_appearance_upload,
            usb_cancel_appearance_sync,
            usb_sync_appearance,
            resolve_builtin_clawpkg_path,
            install_clawpkg_over_ssh,
            list_device_widgets,
            remove_widget_from_device,
            install_widget_skill,
            prepare_petui_authoring,
            build_petui_project,
            list_component_library,
            import_hachiapp,
            import_component_edition,
            read_component_wasm_preview,
            open_wasm_preview, tick_wasm_preview, close_wasm_preview,
            read_component_wasm_audio,
            load_generation_provider_configs,
            save_generation_provider_config,
            community_request,
            inspect_clawpkg,
            delete_component_from_library,
            list_removed_components,
            restore_removed_component,
            prepare_clawpkg_for_sync,
            release_clawpkg_sync_snapshot,
            purge_clawpkg_sync_cache
        ])
        .build(context)
        .expect("error while building pet-manager tauri application");

    app.run(move |app_handle, event| {
        // This process did not start the shared runtime. Exiting it must never
        // stop the user's regular Pet Manager or its voice/USB connection.
        if cfg!(feature = "composer-diagnostic") { return; }
        match event {
            RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. }
                if !label.starts_with("quota-official-") => {
                if label=="main" { client_activity::native("desktop", "webview_close", "info"); }
                if label=="main" && desktop_window::hide_main(app_handle){
                    api.prevent_close();
                }else if desktop_window::request_exit(app_handle){api.prevent_close();}
            },
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => desktop_window::show_main(app_handle),
            RunEvent::WindowEvent { event: tauri::WindowEvent::ScaleFactorChanged { .. }, .. } => desktop_window::fit(app_handle,false),
            RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main" => {
                client_activity::native("desktop", "webview_destroyed", "info");
                agent_quota::release(app_handle);
                desktop_window::residency::destroyed(app_handle);
            },
            RunEvent::ExitRequested { api, code, .. } => {
                if desktop_window::residency::suppress_last_window_exit(code)
                    || desktop_window::request_exit(app_handle){api.prevent_exit();}
            },
            RunEvent::Exit => {
                app_handle.state::<startup_supervision::Supervisor>().close();
                if owns_runtime.load(Ordering::Acquire) {
                    app_handle.state::<usb_serial::UsbSerialManager>().shutdown();
                    stop_background_runtimes_on_exit();
                    client_activity::native("desktop", "exit", "info");
                    client_activity::flush();
                }
                realtime_chat_log::flush();
            },
            _ => {},
        }
    });
}

#[cfg(all(target_os = "macos", debug_assertions))]
pub fn run_codex_accessibility_probe(
    session_id: &str,
    session_title: &str,
    session_cwd: &str,
) -> Result<(), String> {
    codex_composer::CodexComposerBridge::debug_probe_visible_composer(
        session_id,
        session_title,
        session_cwd,
    )
}

#[cfg(all(target_os = "macos", debug_assertions))]
pub fn run_claude_accessibility_probe(
    session_id: &str,
    session_title: &str,
    session_cwd: &str,
) -> Result<(), String> {
    codex_composer::CodexComposerBridge::focus_claude_session(
        session_id,
        session_title,
        session_cwd,
    )
}

#[cfg(all(target_os = "macos", debug_assertions))]
pub fn dump_codex_accessibility_tree() -> Result<Vec<String>, String> {
    codex_composer::CodexComposerBridge::debug_dump_accessibility_tree()
}

fn stop_background_runtimes_on_exit() {
    bridge_http::shutdown();
    voice_engine::shutdown();
    component_desktop_input::keyboard_view::shutdown();
    static STOPPED: AtomicBool = AtomicBool::new(false);
    if STOPPED.swap(true, Ordering::SeqCst) {
        return;
    }
    devin_cloud::stop_polling();
    pc_fetch::host::shutdown();
    keep_awake::stop_on_exit();

    // The exit flag interrupts readiness waits. Serialize final cleanup with
    // any spawn that had already crossed its last admission check.
    let _guard = bridge_runtime_lifecycle_lock().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    #[cfg(windows)]
    {
        terminate_windows_background_job();
    }
    let paths = get_bridge_profile_path().and_then(|path| resolve_bridge_runtime_paths(&path));
    if let Ok(paths) = paths {
        let _ = stop_managed_bridge(&paths.pid_path);
    } else {
        let _ = retire_managed_bridge();
    }
    stop_legacy_bridge_runtime();
}

impl BridgeRuntimeStatusResponse {
    fn with_runtime(mut self, running: bool, pid: Option<u32>) -> Self {
        self.running = running;
        self.pid = pid;
        self
    }
}

impl VoiceRuntimeStatusResponse {
    fn with_runtime(mut self, running: bool, pid: Option<u32>) -> Self {
        self.running = running;
        self.pid = pid;
        self
    }
}

fn get_bridge_profile_path() -> Result<PathBuf, String> {
    if let Some(override_path) = env::var_os("PET_CLAW_SHARED_CONFIG_PATH") {
        return Ok(PathBuf::from(override_path));
    }

    Ok(get_home_dir()?
        .join(".claw-pet")
        .join(BRIDGE_PROFILE_FILE_NAME))
}

fn get_home_dir() -> Result<PathBuf, String> {
    user_home::current()
        .ok_or_else(|| "无法解析当前用户目录，无法写入共享 bridge 配置。".to_string())
}

fn resolve_bridge_runtime_paths(config_path: &Path) -> Result<BridgeRuntimePaths, String> {
    let config_dir = config_path
        .parent()
        .ok_or_else(|| "无法解析共享配置目录。".to_string())?
        .to_path_buf();
    let logs_dir = config_dir.join("logs");
    ensure_private_directory(&config_dir)?;
    ensure_private_directory(&logs_dir)?;

    Ok(BridgeRuntimePaths {
        config_dir: config_dir.clone(),
        log_path: logs_dir.join(BRIDGE_LOG_FILE_NAME),
        pid_path: config_dir.join(BRIDGE_PID_FILE_NAME),
        launch_script_path: config_dir.join(BRIDGE_LAUNCH_SCRIPT_FILE_NAME),
        launch_agent_path: resolve_launch_agent_path()?,
    })
}

fn read_bridge_profile(config_path: &PathBuf) -> Result<Option<BridgeProfileFile>, String> {
    if !config_path.exists() {
        return Ok(None);
    }

    let content = fs::read_to_string(config_path).map_err(|error| error.to_string())?;
    let content = content.trim_start_matches('\u{feff}');
    let profile =
        serde_json::from_str::<BridgeProfileFile>(content).map_err(|error| error.to_string())?;
    Ok(Some(profile))
}

fn normalize_bridge_profile(mut profile: BridgeProfileFile) -> BridgeProfileFile {
    profile.version = 1;
    profile.updated_at = if profile.updated_at > 0 {
        profile.updated_at
    } else if bridge_profile_has_saved_values(&profile) {
        current_timestamp_ms()
    } else {
        0
    };
    profile.desktop_device_id = normalize_topic_segment(profile.desktop_device_id, "");
    profile.mqtt_namespace = normalize_topic_segment(profile.mqtt_namespace, DEFAULT_NAMESPACE);
    profile.pet_channel_id = normalize_pet_channel_id(profile.pet_channel_id);
    // Joystick cycling follows the order chosen on the desktop.
    profile.enabled_agents = profile
        .enabled_agents
        .into_iter()
        .filter_map(|id| normalize_agent_id(&id))
        .collect();
    let mut seen = std::collections::HashSet::new();
    profile.enabled_agents.retain(|agent| agent_available_on_host(agent) && seen.insert(agent.clone()));
    // Step 2 (from feat/agent-session-bus): voice agent promotion logic.
    // We deliberately do NOT derive selected_agent_id from pet_channel_id
    // anymore. pet_channel_id is the legacy board-side MQTT routing slot, and
    // its default ("openclaw") used to silently end up as the user's voice
    // agent — which gives bad first-run UX once the agent-session-bus is in
    // play (the user gets "openclaw 未安装" before they even pick anything).
    // Empty selected_agent_id means "user hasn't explicitly chosen"; the
    // frontend's auto-pick path takes it from there based on what's actually
    // detected on this machine.
    profile.selected_agent_id = normalize_agent_id(&profile.selected_agent_id)
        .filter(|id| agent_available_on_host(id)).unwrap_or_default();

    if profile.selected_agent_id.is_empty() {
        profile.enabled_agents.retain(|agent| agent != "antigravity");
    }
    if !profile.selected_agent_id.is_empty()
        && !profile.enabled_agents.contains(&profile.selected_agent_id)
    {
        profile
            .enabled_agents
            .insert(0, profile.selected_agent_id.clone());
    }
    if profile.enabled_agents.len() > 3 {
        let selected = profile.selected_agent_id.clone();
        profile.enabled_agents.truncate(3);
        if !selected.is_empty() && !profile.enabled_agents.contains(&selected) {
            profile.enabled_agents[2] = selected;
        }
    }
    if profile.selected_agent_id.is_empty() && !profile.enabled_agents.is_empty() {
        profile.selected_agent_id = profile.enabled_agents[0].clone();
    }
    if !profile.selected_agent_id.is_empty() {
        profile.pet_channel_id = selected_agent_to_channel_id(&profile.selected_agent_id);
    }
    profile
}

fn apply_bridge_profile_defaults(mut profile: BridgeProfileFile) -> BridgeProfileFile {
    if profile.mqtt_namespace.is_empty() {
        profile.mqtt_namespace = DEFAULT_NAMESPACE.to_string();
    }

    if profile.pet_channel_id.is_empty() {
        profile.pet_channel_id = DEFAULT_PET_CHANNEL_ID.to_string();
    }

    if profile.enabled_agents.is_empty() && !profile.selected_agent_id.is_empty() {
        profile
            .enabled_agents
            .push(profile.selected_agent_id.clone());
    }

    profile
}

fn bridge_profile_has_saved_values(profile: &BridgeProfileFile) -> bool {
    !profile.desktop_device_id.trim().is_empty()
        || !profile.selected_agent_id.trim().is_empty()
        || !profile.enabled_agents.is_empty()
}

fn build_bridge_profile_response(
    config_path: &Path,
    profile: BridgeProfileFile,
) -> BridgeProfileResponse {
    let topic_base = build_topic_base(&profile);

    BridgeProfileResponse {
        version: profile.version,
        updated_at: profile.updated_at,
        desktop_device_id: profile.desktop_device_id,
        mqtt_namespace: profile.mqtt_namespace,
        pet_channel_id: profile.pet_channel_id,
        enabled_agents: profile.enabled_agents,
        selected_agent_id: profile.selected_agent_id,
        pending_follow: profile.pending_follow,
        config_path: config_path.display().to_string(),
        topic_base,
    }
}

// NOTE: `normalize_agent_id(&str) -> Option<String>` is defined once at the top
// of this file (used by both voice agent promotion + general agent dispatch).
// HEAD originally redeclared a `String -> String` version + a plural
// `normalize_agent_ids` helper here; both were removed during merge to avoid
// duplicate symbols, with `filter_map(normalize_agent_id)` + sort + dedup
// inlined at the only call site (`normalize_bridge_profile`).

fn selected_agent_to_channel_id(value: &str) -> String {
    match value {
        "claude-code" => "claude".to_string(),
        "codex" => "codex".to_string(),
        "openclaw" => "openclaw".to_string(),
        "mimocode" => "mimocode".to_string(),
        "deepseek-harness" => "deepseek-harness".to_string(),
        "workbuddy" => "workbuddy".to_string(),
        "devin" => "devin".to_string(),
        "hermes" => "hermes".to_string(),
        "antigravity" => "antigravity".to_string(),
        "cursor-agent" => "cursor-agent".to_string(),
        id @ ("doubao-work" | "qianwen-work" | "minimax" | "trae") => id.to_string(),
        "qoder" | "qoder-cn" | "qoder cn" | "qodercli" | "qoderclicn" => "qoder".to_string(),
        "kiro" | "kiro-ide" | "kiro-cli" => "kiro".to_string(),
        "mico" => "mico".to_string(),
        "orca" => "orca".to_string(),
        "pi" => "pi".to_string(),
        "opencode" | "open-code" | "open code" | "opencode-cli" | "opencode-v2" => {
            "opencode".to_string()
        }
        _ => DEFAULT_PET_CHANNEL_ID.to_string(),
    }
}

fn normalize_pet_channel_id(value: String) -> String {
    match value.trim().to_lowercase().as_str() {
        "codex" => "codex".to_string(),
        "claude" => "claude".to_string(),
        "openclaw" => "openclaw".to_string(),
        "mimocode" => "mimocode".to_string(),
        "deepseek-harness" | "deepseek" | "dsh" => "deepseek-harness".to_string(),
        "workbuddy" => "workbuddy".to_string(),
        "devin" | "devin-desktop" | "devin desktop" => "devin".to_string(),
        "hermes" => "hermes".to_string(),
        "antigravity" => "antigravity".to_string(),
        "cursor" | "cursor-agent" | "cursor agent" => "cursor-agent".to_string(),
        id @ ("doubao-work" | "trae") => id.to_string(),
        "minimax" | "minimax code" | "minimax-code" | "minimax agent" | "minimax-agent" => "minimax".to_string(),
        "qianwen-work" | "qianwen" | "qwenwork" | "qwenworkcn" | "qwen-work" => {
            "qianwen-work".to_string()
        }
        "qoder" | "qoder-cn" | "qoder cn" | "qodercli" | "qoderclicn" => "qoder".to_string(),
        "kiro" | "kiro-ide" | "kiro-cli" => "kiro".to_string(),
        "mico" => "mico".to_string(),
        "orca" => "orca".to_string(),
        "pi" => "pi".to_string(),
        "opencode" | "open-code" | "open code" | "opencode-cli" | "opencode-v2" => {
            "opencode".to_string()
        }
        _ => DEFAULT_PET_CHANNEL_ID.to_string(),
    }
}

fn build_bridge_runtime_status(
    profile: &BridgeProfileFile,
    runtime_paths: &BridgeRuntimePaths,
    bridge_assets: Option<&ResolvedBridgeAssets>,
    node_path: Option<&PathBuf>,
    auto_start_installed: bool,
    mode: &str,
    message: String,
) -> BridgeRuntimeStatusResponse {
    BridgeRuntimeStatusResponse {
        configured: !profile.desktop_device_id.trim().is_empty(),
        running: false,
        pid: None,
        topic_base: build_topic_base(profile),
        log_path: runtime_paths.log_path.display().to_string(),
        pid_path: runtime_paths.pid_path.display().to_string(),
        launch_script_path: runtime_paths.launch_script_path.display().to_string(),
        launch_agent_path: runtime_paths
            .launch_agent_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
        auto_start_installed,
        node_path: node_path
            .map(|path| path.display().to_string())
            .unwrap_or_default(),
        bridge_workspace_root: bridge_assets
            .map(|assets| assets.workspace_root.display().to_string())
            .unwrap_or_default(),
        bridge_entry_path: bridge_assets
            .map(|assets| assets.entry_path.display().to_string())
            .unwrap_or_default(),
        message,
        mode: mode.to_string(),
    }
}

fn build_voice_runtime_status(
    profile: &BridgeProfileFile,
    runtime_paths: &VoiceRuntimePaths,
    voice_assets: &ResolvedVoiceServiceAssets,
    mode: &str,
    message: String,
) -> VoiceRuntimeStatusResponse {
    VoiceRuntimeStatusResponse {
        configured: voice_assets.executable_path.exists(),
        running: false,
        pid: None,
        host: DEFAULT_VOICE_SERVICE_HOST.to_string(),
        port: DEFAULT_VOICE_SERVICE_PORT,
        selected_agent_id: profile.selected_agent_id.clone(),
        enabled_agents: profile.enabled_agents.clone(),
        log_path: runtime_paths.log_path.display().to_string(),
        pid_path: runtime_paths.pid_path.display().to_string(),
        launch_script_path: runtime_paths.launch_script_path.display().to_string(),
        executable_path: voice_assets.executable_path.display().to_string(),
        resource_root: voice_assets.resource_root.display().to_string(),
        message,
        mode: mode.to_string(),
    }
}

fn build_topic_base(profile: &BridgeProfileFile) -> String {
    if profile.desktop_device_id.is_empty() {
        String::new()
    } else {
        format!("{}/{}", profile.mqtt_namespace, profile.desktop_device_id)
    }
}

fn resolve_bridge_assets(app_handle: &tauri::AppHandle) -> Result<ResolvedBridgeAssets, String> {
    let mut candidates = Vec::new();

    if let Some(override_root) = env::var_os("PET_MANAGER_BRIDGE_ROOT") {
        candidates.push(PathBuf::from(override_root));
    }

    #[cfg(debug_assertions)]
    {
        let dev_bridge_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bridge");
        candidates.push(dev_bridge_root);
    }

    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        candidates.push(resource_dir.join(BRIDGE_RESOURCE_ROOT));
    }

    for root in candidates {
        let workspace_root = root.join(BRIDGE_WORKSPACE_RELATIVE_PATH);
        let entry_path = root.join(BRIDGE_ENTRY_RELATIVE_PATH);
        if workspace_root.exists() && entry_path.exists() {
            return Ok(ResolvedBridgeAssets {
                resource_root: root,
                workspace_root,
                entry_path,
            });
        }
    }

    Err("未找到 bridge 运行资源，Pet Manager 当前无法自动拉起本地 bridge。".to_string())
}

fn resolve_voice_runtime_paths(config_path: &Path) -> Result<VoiceRuntimePaths, String> {
    let config_dir = config_path
        .parent()
        .ok_or_else(|| "无法解析共享配置目录。".to_string())?
        .to_path_buf();
    let logs_dir = config_dir.join("logs");
    ensure_private_directory(&config_dir)?;
    ensure_private_directory(&logs_dir)?;

    Ok(VoiceRuntimePaths {
        log_path: logs_dir.join(VOICE_SERVICE_LOG_FILE_NAME),
        pid_path: config_dir.join(VOICE_SERVICE_PID_FILE_NAME),
        agent_id_path: config_dir.join(VOICE_SERVICE_AGENT_ID_FILE_NAME),
        launch_script_path: config_dir.join(VOICE_SERVICE_LAUNCH_SCRIPT_FILE_NAME),
    })
}

fn resolve_voice_service_assets(
    app_handle: &tauri::AppHandle,
) -> Result<ResolvedVoiceServiceAssets, String> {
    let mut candidates = Vec::new();
    if let Some(override_root) = env::var_os("PET_MANAGER_VOICE_SERVICE_ROOT") {
        candidates.push(PathBuf::from(override_root));
    }
    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        candidates.push(resource_dir.join(VOICE_SERVICE_RESOURCE_ROOT));
    }
    // Debug fallback: use the sibling voice-service-node checkout when present.
    #[cfg(debug_assertions)]
    {
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../openclaw-pet/voice-service-node"),
        );
    }

    for root in candidates {
        let entry_path = root.join(VOICE_SERVICE_ENTRY_RELATIVE_PATH);
        if entry_path.is_file() {
            return Ok(ResolvedVoiceServiceAssets {
                resource_root: root,
                executable_path: entry_path,
            });
        }
    }

    Err("未找到 voice-service-node 运行资源，Pet Manager 当前无法自动拉起语音服务。".to_string())
}

fn resolve_node_path(app_handle: &tauri::AppHandle) -> Result<PathBuf, String> {
    let node_name = if cfg!(windows) { "node.exe" } else { "node" };

    // Explicit environment override for a target-compatible Node runtime.
    if let Some(override_path) = env::var_os("PET_MANAGER_NODE_BIN") {
        let path = PathBuf::from(override_path);
        if path.is_file() {
            return Ok(path);
        }
    }

    // Debug builds can use the developer's PATH without copying a runtime.
    #[cfg(debug_assertions)]
    if let Some(system_node) = resolve_path_program(node_name) {
        return Ok(system_node);
    }

    // Bundled node inside app resources.
    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        let bundled = resource_dir.join("bridge/runtime").join(node_name);
        if bundled.is_file() {
            return Ok(bundled);
        }
    }

    // Last-resort user PATH lookup keeps unpackaged developer sessions useful.
    if let Some(path) = find_executable(node_name, &[]) {
        return Ok(PathBuf::from(path));
    }

    Err("未找到可用的 Node.js（安装包 bridge/runtime 或用户 PATH）。".to_string())
}

const VOICE_SERVICE_ALLOWED_CORS_ORIGINS: &str =
    "tauri://localhost,http://tauri.localhost,https://tauri.localhost,http://localhost:1420,http://127.0.0.1:1420";

fn write_voice_launch_script(
    script_path: &Path,
    log_path: &Path,
    voice_assets: &ResolvedVoiceServiceAssets,
    node_path: &Path,
    profile: &BridgeProfileFile,
    bus_url: &str,
) -> Result<(), String> {
    let env_exports = build_voice_agent_env_exports(profile, bus_url);
    let node_modules = voice_assets.resource_root.join("node_modules");
    let script = format!(
        "#!/bin/sh\nset -eu\nunset NODE_OPTIONS\nmkdir -p {logs_dir}\ncd {resource_root}\nexport NODE_PATH={node_modules}${{NODE_PATH:+:$NODE_PATH}}\nexport VOICE_SERVICE_HOST={host}\nexport VOICE_SERVICE_PORT={port}\nexport VOICE_SERVICE_CORS_ORIGINS={cors}\n{env_exports}\nexec {node_path} {entry_path} >> {log_path} 2>&1\n",
        logs_dir = shell_quote(
            log_path
                .parent()
                .and_then(|path| path.to_str())
                .unwrap_or("")
        ),
        resource_root = shell_quote(voice_assets.resource_root.to_string_lossy().as_ref()),
        node_modules = shell_quote(node_modules.to_string_lossy().as_ref()),
        host = shell_quote(DEFAULT_VOICE_SERVICE_HOST),
        port = shell_quote(&DEFAULT_VOICE_SERVICE_PORT.to_string()),
        cors = shell_quote(VOICE_SERVICE_ALLOWED_CORS_ORIGINS),
        env_exports = env_exports,
        node_path = shell_quote(node_path.to_string_lossy().as_ref()),
        entry_path = shell_quote(voice_assets.executable_path.to_string_lossy().as_ref()),
        log_path = shell_quote(log_path.to_string_lossy().as_ref()),
    );

    write_private_executable(script_path, script.as_bytes())
}

#[cfg(debug_assertions)]
fn resolve_path_program(program: &str) -> Option<PathBuf> {
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|path| path.join(program))
            .find(|candidate| candidate.is_file())
    })
}

fn enabled_agents_csv(profile: &BridgeProfileFile) -> String {
    profile.enabled_agents.join(",")
}

fn agent_enabled_env(profile: &BridgeProfileFile, id: &str) -> &'static str {
    if profile.enabled_agents.is_empty() || profile.enabled_agents.iter().any(|agent| agent == id) {
        "true"
    } else {
        "false"
    }
}

fn node_dir_for_path(node_path: &Path) -> Option<&Path> {
    node_path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
}

// Empty filters on pre-migration profiles mean all Agents. Do not
// drop a selected adapter during a pending change of the enabled list.
fn bridge_cli_path(profile: &BridgeProfileFile, agent: &str, find: impl FnOnce() -> Option<String>) -> Option<String> {
    (profile.selected_agent_id == agent || agent_enabled_env(profile, agent) == "true")
        .then(find).flatten()
}

fn bridge_needs_shell(profile: &BridgeProfileFile) -> bool {
    // Only skip shell initialization for known log/cloud-only configurations.
    // New adapters retain the normal CLI search until audited.
    profile.enabled_agents.is_empty() || profile.enabled_agents.iter().map(String::as_str)
        .chain(std::iter::once(profile.selected_agent_id.as_str()))
        .any(|agent| !matches!(agent, "" | "devin" | "doubao-work" | "qianwen-work" | "minimax" | "orca"))
}

fn merged_host_path(preferred_dir: Option<&Path>) -> Option<std::ffi::OsString> {
    host_path(true, preferred_dir)
}

fn host_path(include_shell: bool, preferred_dir: Option<&Path>) -> Option<std::ffi::OsString> {
    let mut directories = Vec::<PathBuf>::new();
    if let Some(path) = preferred_dir {
        push_unique_path(&mut directories, path.to_path_buf());
    }

    if let Some(paths) = include_shell.then(get_full_shell_path).flatten().map(std::ffi::OsString::from) {
        for path in env::split_paths(&paths) {
            push_unique_path(&mut directories, path);
        }
    }
    if let Some(paths) = env::var_os("PATH") {
        for path in env::split_paths(&paths) {
            push_unique_path(&mut directories, path);
        }
    }

    if directories.is_empty() {
        None
    } else {
        env::join_paths(directories).ok()
    }
}

fn write_launch_script(
    script_path: &Path,
    log_path: &Path,
    profile: &BridgeProfileFile,
    bridge_assets: &ResolvedBridgeAssets,
    node_path: &Path,
) -> Result<(), String> {
    let bridge_root_candidates = build_bridge_root_candidates(&bridge_assets.resource_root)
        .into_iter()
        .map(|path| shell_quote(path.to_string_lossy().as_ref()))
        .collect::<Vec<_>>()
        .join(" ");
    let search_path = host_path(bridge_needs_shell(profile), node_dir_for_path(node_path))
        .map(|path| shell_quote(path.to_string_lossy().as_ref()))
        .unwrap_or_else(|| "''".to_string());
    let codex_cli_export = bridge_cli_path(profile, "codex", || find_codex_executable(get_home_dir().ok().as_deref()))
        .map(|path| format!("export CODEX_CLI_PATH={}\n", shell_quote(&path)))
        .unwrap_or_default();
    let claude_cli_export = bridge_cli_path(profile, "claude-code", || find_claude_executable(get_home_dir().ok().as_deref()))
        .map(|path| format!("export CLAUDE_CLI_PATH={}\n", shell_quote(&path)))
        .unwrap_or_default();
    let bridge_port_export = format!(
        "{}\nexport CLAWD_BRIDGE_STRICT_PORT=1",
        shell_quote(&DEFAULT_BRIDGE_PORT.to_string())
    );
    let script = format!(
        "#!/bin/sh\nset -eu\nunset NODE_OPTIONS\nmkdir -p {logs_dir}\nBRIDGE_ROOT=''\nfor candidate in {bridge_root_candidates}; do\n  if [ -f \"$candidate/{entry_relative_path}\" ]; then\n    BRIDGE_ROOT=\"$candidate\"\n    break\n  fi\ndone\nif [ -z \"$BRIDGE_ROOT\" ]; then\n  printf '%s\\n' 'bridge resources not found in any detected local path' >> {log_path}\n  exit 1\nfi\ncd \"$BRIDGE_ROOT/{workspace_relative_path}\"\nexport PATH={search_path}\nexport NODE_PATH=\"$BRIDGE_ROOT/{workspace_relative_path}/node_modules${{NODE_PATH:+:$NODE_PATH}}\"\n{codex_cli_export}{claude_cli_export}export STATUS_BRIDGE_LOCAL_STATE_DIR={local_state_dir}\nexport CLAWD_BRIDGE_PORT={bridge_port}\nexport AGENT_BUS_PORT={agent_bus_port}\nexport PET_MANAGER_MANAGED_BRIDGE=1\nexport CLAWD_ENABLED_AGENTS={enabled_agents}\nexport CLAWD_SELECTED_AGENT_ID={selected_agent_id}\nexport CLAWD_ENABLE_ANTIGRAVITY_MONITOR={antigravity_enabled}\nexport CLAWD_DEVIN_CLOUD_ENABLED={devin_cloud_enabled}\nexport CLAWD_ENABLE_CLAUDE_LOG_MONITOR={claude_enabled}\nexport CLAWD_SYNC_HOOKS={claude_enabled}\nexport CLAWD_ENABLE_CODEX_MONITOR={codex_enabled}\nexport CLAWD_CODEX_SESSION_DIR={codex_session_dir}\nexport OPENCLAW_ENABLE={openclaw_enabled}\nexport CLAWD_ENABLE_MIMOCODE={mimocode_enabled}\nexec {node_path} \"$BRIDGE_ROOT/{entry_relative_path}\" >> {log_path} 2>&1\n",
        logs_dir = shell_quote(
            log_path
                .parent()
                .and_then(|path| path.to_str())
                .unwrap_or("")
        ),
        bridge_root_candidates = bridge_root_candidates,
        workspace_relative_path = BRIDGE_WORKSPACE_RELATIVE_PATH,
        entry_relative_path = BRIDGE_ENTRY_RELATIVE_PATH,
        search_path = search_path,
        codex_cli_export = codex_cli_export,
        claude_cli_export = claude_cli_export,
        local_state_dir = shell_quote(
            env::var("STATUS_BRIDGE_LOCAL_STATE_DIR")
                .unwrap_or_default()
                .as_str()
        ),
        bridge_port = bridge_port_export,
        agent_bus_port = shell_quote(&DEFAULT_AGENT_BUS_PORT.to_string()),
        enabled_agents = shell_quote(&enabled_agents_csv(profile)),
        selected_agent_id = shell_quote(&profile.selected_agent_id),
        antigravity_enabled = shell_quote(antigravity_monitor_enabled_env(profile)),
        devin_cloud_enabled = shell_quote(if devin_cloud::enabled_for_bridge() {
            "true"
        } else {
            "false"
        }),
        claude_enabled = shell_quote(agent_enabled_env(profile, "claude-code")),
        codex_enabled = shell_quote(agent_enabled_env(profile, "codex")),
        codex_session_dir = shell_quote(
            env::var("CLAWD_CODEX_SESSION_DIR")
                .unwrap_or_default()
                .as_str()
        ),
        openclaw_enabled = shell_quote(agent_enabled_env(profile, "openclaw")),
        mimocode_enabled = shell_quote(agent_enabled_env(profile, "mimocode")),
        node_path = shell_quote(node_path.to_string_lossy().as_ref()),
        log_path = shell_quote(log_path.to_string_lossy().as_ref()),
    );

    write_private_executable(script_path, script.as_bytes())
}

#[cfg(target_os = "windows")]
fn windows_bridge_launch_script_path(runtime_paths: &BridgeRuntimePaths) -> PathBuf {
    runtime_paths
        .config_dir
        .join(BRIDGE_WINDOWS_LAUNCH_SCRIPT_FILE_NAME)
}

#[cfg(target_os = "windows")]
fn build_windows_bridge_launcher_script(
    runtime_paths: &BridgeRuntimePaths,
    profile: &BridgeProfileFile,
    bridge_assets: &ResolvedBridgeAssets,
    node_path: &Path,
    ports: bridge_runtime::Ports,
) -> String {
    let node_path = child_process_path(node_path);
    let workspace_root = child_process_path(&bridge_assets.workspace_root);
    let node_modules = workspace_root.join("node_modules");
    let search_path = host_path(bridge_needs_shell(profile), node_dir_for_path(&node_path)).unwrap_or_default();
    let error_log_path = runtime_paths.log_path.with_extension("error.log");
    format!(
        "$ErrorActionPreference = 'Stop'\r\n\
New-Item -ItemType Directory -Force -Path {logs_dir} | Out-Null\r\n\
$env:NODE_OPTIONS = $null\r\n\
$env:PATH = {search_path}\r\n\
$env:NODE_PATH = {node_modules}\r\n\
$env:STATUS_BRIDGE_LOCAL_STATE_DIR = {local_state_dir}\r\n\
$env:CLAWD_BRIDGE_PORT = {bridge_port}\r\n\
$env:CLAWD_BRIDGE_STRICT_PORT = '1'\r\n\
$env:AGENT_BUS_PORT = {agent_bus_port}\r\n\
$env:PET_MANAGER_MANAGED_BRIDGE = '1'\r\n\
$env:CLAWD_ENABLED_AGENTS = {enabled_agents}\r\n\
$env:CLAWD_SELECTED_AGENT_ID = {selected_agent_id}\r\n\
$env:CLAWD_ENABLE_ANTIGRAVITY_MONITOR = {antigravity_enabled}\r\n\
$env:CLAWD_DEVIN_CLOUD_ENABLED = {devin_cloud_enabled}\r\n\
$env:CLAWD_ENABLE_CLAUDE_LOG_MONITOR = {claude_enabled}\r\n\
$env:CLAWD_SYNC_HOOKS = {claude_enabled}\r\n\
$env:CLAWD_ENABLE_CODEX_MONITOR = {codex_enabled}\r\n\
$env:CLAWD_CODEX_SESSION_DIR = {codex_session_dir}\r\n\
$env:OPENCLAW_ENABLE = {openclaw_enabled}\r\n\
$env:CLAWD_ENABLE_MIMOCODE = {mimocode_enabled}\r\n\
Set-Location -LiteralPath {working_dir}\r\n\
$nodePath = {node_path}\r\n\
$entryPath = {entry_path}\r\n\
$entryArg = '\"' + $entryPath + '\"'\r\n\
$process = Start-Process -PassThru -WindowStyle Hidden -FilePath $nodePath -ArgumentList $entryArg -WorkingDirectory {working_dir} -RedirectStandardOutput {log_path} -RedirectStandardError {error_log_path}\r\n\
Set-Content -LiteralPath {pid_path} -Value $process.Id -Encoding ascii\r\n",
        logs_dir = powershell_quote(
            runtime_paths
                .log_path
                .parent()
                .unwrap_or(runtime_paths.config_dir.as_path())
                .to_string_lossy()
                .as_ref()
        ),
        search_path = powershell_quote(search_path.to_string_lossy().as_ref()),
        node_modules = powershell_path_quote(&node_modules),
        local_state_dir = powershell_quote(
            env::var("STATUS_BRIDGE_LOCAL_STATE_DIR")
                .unwrap_or_default()
                .as_str(),
        ),
        bridge_port = powershell_quote(&ports.hook.to_string()),
        agent_bus_port = powershell_quote(&ports.bus.to_string()),
        enabled_agents = powershell_quote(&enabled_agents_csv(profile)),
        selected_agent_id = powershell_quote(&profile.selected_agent_id),
        antigravity_enabled = powershell_quote(antigravity_monitor_enabled_env(profile)),
        devin_cloud_enabled = powershell_quote(if devin_cloud::enabled_for_bridge() {
            "true"
        } else {
            "false"
        }),
        claude_enabled = powershell_quote(agent_enabled_env(profile, "claude-code")),
        codex_enabled = powershell_quote(agent_enabled_env(profile, "codex")),
        codex_session_dir = powershell_quote(
            env::var("CLAWD_CODEX_SESSION_DIR")
                .unwrap_or_default()
                .as_str(),
        ),
        openclaw_enabled = powershell_quote(agent_enabled_env(profile, "openclaw")),
        mimocode_enabled = powershell_quote(agent_enabled_env(profile, "mimocode")),
        working_dir = powershell_path_quote(&bridge_assets.workspace_root),
        node_path = powershell_path_quote(&node_path),
        entry_path = powershell_path_quote(&bridge_assets.entry_path),
        log_path = powershell_path_quote(&runtime_paths.log_path),
        error_log_path = powershell_path_quote(&error_log_path),
        pid_path = powershell_path_quote(&runtime_paths.pid_path),
    )
}

#[cfg(windows)]
static WINDOWS_BACKGROUND_JOB: OnceLock<Result<usize, String>> = OnceLock::new();

#[cfg(windows)]
fn windows_background_job_handle() -> Result<usize, String> {
    WINDOWS_BACKGROUND_JOB
        .get_or_init(|| unsafe {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::JobObjects::{
                CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
                JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            };

            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(format!(
                    "failed to create Windows background job: {}",
                    std::io::Error::last_os_error()
                ));
            }

            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let configured = SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if configured == 0 {
                let error = std::io::Error::last_os_error();
                CloseHandle(handle);
                return Err(format!(
                    "failed to configure Windows background job: {error}"
                ));
            }

            Ok(handle as usize)
        })
        .clone()
}

#[cfg(windows)]
fn assign_child_to_windows_background_job(child: &std::process::Child) -> Result<(), String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;

    let job = windows_background_job_handle()? as HANDLE;
    let process = child.as_raw_handle() as HANDLE;
    if unsafe { AssignProcessToJobObject(job, process) } == 0 {
        return Err(format!(
            "failed to assign child {} to Windows background job: {}",
            child.id(),
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn assign_pid_to_windows_background_job(pid: u32) -> Result<(), String> {
    let job = windows_background_job_handle()? as windows_sys::Win32::Foundation::HANDLE;
    managed_runtime::assign_windows_job(pid, job)
}

#[cfg(windows)]
fn terminate_windows_background_job() {
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::TerminateJobObject;

    let Some(Ok(handle)) = WINDOWS_BACKGROUND_JOB.get() else {
        return;
    };
    if unsafe { TerminateJobObject(*handle as HANDLE, 0) } == 0 {
        eprintln!(
            "[runtime-exit] failed to terminate Windows background job: {}",
            std::io::Error::last_os_error()
        );
    }
}

// Managed Node workers only serve the local Agent bus and voice runtime.
// Removing explicit exports is insufficient if a terminal launched the app
// with legacy broker settings. Scrub the child command, never the host.
fn remove_legacy_bridge_env(command: &mut Command) {
    for key in [
        "MQTT_URL", "MQTT_USERNAME", "MQTT_PASSWORD", "PET_CLAW_MQTT_PASSWORD",
        "PET_MANAGER_BUNDLED_MQTT_URL", "PET_MANAGER_BUNDLED_MQTT_USERNAME",
        "PET_MANAGER_BUNDLED_MQTT_PASSWORD", "STATUS_NAMESPACE", "STATUS_DEVICE_ID",
    ] {
        command.env_remove(key);
    }
}

fn allow_bridge_start() -> Result<(), String> {
    if bridge_http::exiting() {
        return Err("客户端正在退出。".into());
    }
    Ok(())
}

fn start_bridge_process(
    script_path: &Path,
    log_path: &Path,
    pid_path: &Path,
    node_path: &Path,
) -> Result<u32, String> {
    allow_bridge_start()?;
    #[cfg(unix)]
    {
        let _ = node_path;
        start_bridge_via_sh(script_path, log_path, pid_path)
    }
    #[cfg(windows)]
    {
        let _ = log_path;
        let _ = fs::remove_file(pid_path);
        let launched = std::time::SystemTime::now();
        let mut command = command_for_host("powershell.exe");
        remove_legacy_bridge_env(&mut command);
        let status = command
            .env("PET_MANAGER_PARENT_PID", std::process::id().to_string())
            .env("PET_MANAGER_NATIVE_USAGE", "1")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
            ])
            .arg(child_process_path(script_path))
            .status()
            .map_err(|error| format!("PowerShell bridge 备用启动失败: {error}"))?;
        if !status.success() {
            return Err(format!(
                "PowerShell bridge 备用启动退出码异常: {:?}",
                status.code()
            ));
        }
        for _ in 0..20 {
            if let Some(pid) = read_pid(pid_path) {
                managed_runtime::adopt_windows_child(pid, node_path, launched)?;
                if let Err(error) = assign_pid_to_windows_background_job(pid) {
                    eprintln!("[bridge-runtime] {error}");
                }
                return Ok(pid);
            }
            thread::sleep(Duration::from_millis(50));
        }
        Err("PowerShell bridge 备用启动未写入进程号".to_string())
    }
}

fn start_voice_service_direct(
    node_path: &Path,
    voice_assets: &ResolvedVoiceServiceAssets,
    profile: &BridgeProfileFile,
    log_path: &Path,
    pid_path: &Path,
    bus_url: &str,
) -> Result<u32, String> {
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    let stdout = open_private_append_file(log_path)?;
    let stderr = stdout.try_clone().map_err(|error| error.to_string())?;

    // executable_path here is the entry .mjs (resolve_voice_service_assets
    // populated it that way). We invoke the bundled node against it.
    let node_path = child_process_path(node_path);
    let resource_root = child_process_path(&voice_assets.resource_root);
    let executable_path = child_process_path(&voice_assets.executable_path);
    let node_modules = resource_root.join("node_modules");
    let path_separator = if cfg!(windows) { ";" } else { ":" };
    let node_path_env = match env::var_os("NODE_PATH") {
        Some(existing) => {
            let mut combined = node_modules.as_os_str().to_owned();
            combined.push(path_separator);
            combined.push(&existing);
            combined
        }
        None => node_modules.into_os_string(),
    };

    let mut command = command_for_host(&node_path);
    command.arg(&executable_path);
    command.current_dir(&resource_root);
    command.env_remove("NODE_OPTIONS");
    remove_legacy_bridge_env(&mut command);
    command.env("NODE_PATH", node_path_env);
    command.env("VOICE_SERVICE_HOST", DEFAULT_VOICE_SERVICE_HOST);
    command.env("VOICE_SERVICE_PORT", DEFAULT_VOICE_SERVICE_PORT.to_string());
    command.env("VOICE_SERVICE_CORS_ORIGINS", VOICE_SERVICE_ALLOWED_CORS_ORIGINS);
    for (key, value) in build_voice_agent_env_pairs(profile, bus_url) {
        command.env(key, value);
    }
    command.stdin(Stdio::null());
    command.stdout(Stdio::from(stdout));
    command.stderr(Stdio::from(stderr));
    #[cfg(unix)]
    {
        command.process_group(0);
    }

    let child = command.spawn().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    if let Err(error) = assign_child_to_windows_background_job(&child) {
        eprintln!("[voice-runtime] {error}");
    }
    remember_runtime_child(child, pid_path)
}

/// Spawn node directly with the correct env vars, bypassing the shell script.
/// This avoids macOS Permission denied errors when the Tauri app tries to
/// execute a user-owned external launch script.
fn start_bridge_direct(
    node_path: &Path,
    bridge_assets: &ResolvedBridgeAssets,
    profile: &BridgeProfileFile,
    log_path: &Path,
    pid_path: &Path,
    ports: bridge_runtime::Ports,
) -> Result<u32, String> {
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    let stderr = open_private_append_file(log_path)?;
    let listeners = bridge_http::Listeners::bind(ports)
        .map_err(|_| "无法监听本地 Agent 服务端口。".to_string())?;

    let node_path = child_process_path(node_path);
    let workspace_root = child_process_path(&bridge_assets.workspace_root);
    let entry_path = child_process_path(&bridge_assets.entry_path);
    let node_modules = workspace_root.join("node_modules");
    let path_separator = if cfg!(windows) { ";" } else { ":" };
    let node_path_env = match env::var_os("NODE_PATH") {
        Some(existing) => {
            let mut combined = node_modules.as_os_str().to_owned();
            combined.push(path_separator);
            combined.push(&existing);
            combined
        }
        None => node_modules.into_os_string(),
    };

    let mut command = command_for_host(&node_path);
    command.arg(&entry_path);
    command.args(["--managed-stdio-capability", "--managed-http-stdio"]);
    let bootstrap = bridge_capability::managed::fresh()?;
    command.current_dir(&workspace_root);
    command.env("PET_MANAGER_PARENT_PID", std::process::id().to_string());
    command.env("PET_MANAGER_MANAGED_BRIDGE", "1");
    command.env("PET_MANAGER_NATIVE_USAGE", "1");
    command.env_remove("NODE_OPTIONS");
    if let Some(path_env) = host_path(bridge_needs_shell(profile), node_dir_for_path(&node_path)) {
        command.env("PATH", path_env);
    }
    command.env("NODE_PATH", node_path_env);
    if let Some(codex_cli_path) = bridge_cli_path(profile, "codex", || find_codex_executable(get_home_dir().ok().as_deref())) {
        command.env("CODEX_CLI_PATH", codex_cli_path);
    }
    if let Some(claude_cli_path) = bridge_cli_path(profile, "claude-code", || find_claude_executable(get_home_dir().ok().as_deref())) {
        command.env("CLAUDE_CLI_PATH", claude_cli_path);
    }
    remove_legacy_bridge_env(&mut command);
    command.env("CLAWD_BRIDGE_PORT", ports.hook.to_string());
    command.env("CLAWD_BRIDGE_STRICT_PORT", "1");
    command.env("AGENT_BUS_PORT", ports.bus.to_string());
    command.env("CLAWD_ENABLED_AGENTS", enabled_agents_csv(profile));
    command.env("CLAWD_SELECTED_AGENT_ID", &profile.selected_agent_id);
    command.env("CLAWD_ENABLE_ANTIGRAVITY_MONITOR", antigravity_monitor_enabled_env(profile));
    command.env(
        "CLAWD_DEVIN_CLOUD_ENABLED",
        if devin_cloud::enabled_for_bridge() {
            "true"
        } else {
            "false"
        },
    );

    // Map enabled_agents to per-tool env vars.  Empty vec = all enabled
    // (backward compat with profiles saved before this field existed).
    let has_filter = !profile.enabled_agents.is_empty();
    let agent_on = |id: &str| !has_filter || profile.enabled_agents.iter().any(|a| a == id);
    command.env(
        "CLAWD_ENABLE_CLAUDE_LOG_MONITOR",
        if agent_on("claude-code") {
            "true"
        } else {
            "false"
        },
    );
    command.env(
        "CLAWD_SYNC_HOOKS",
        if agent_on("claude-code") {
            "true"
        } else {
            "false"
        },
    );
    command.env(
        "CLAWD_ENABLE_CODEX_MONITOR",
        if agent_on("codex") { "true" } else { "false" },
    );
    command.env(
        "OPENCLAW_ENABLE",
        if agent_on("openclaw") {
            "true"
        } else {
            "false"
        },
    );
    command.env(
        "CLAWD_ENABLE_MIMOCODE",
        if agent_on("mimocode") {
            "true"
        } else {
            "false"
        },
    );
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::from(stderr));
    #[cfg(unix)]
    command.process_group(0);
    allow_bridge_start()?;
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    #[cfg(windows)]
    if let Err(error) = assign_child_to_windows_background_job(&child) {
        eprintln!("[bridge-runtime] {error}");
    }
    if bridge_http::install(listeners, &mut child, bootstrap.clone()).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Bridge 私有启动通道初始化失败。".into());
    }
    let pid = child.id();
    if let Err(e) = remember_runtime_child(child, pid_path) {
        bridge_http::stop(pid);
        return Err(e);
    }
    if let Err(error) = bridge_capability::managed::set(pid, bootstrap) {
        bridge_runtime::register(pid, ports);
        stop_managed_bridge(pid_path)?;
        return Err(error);
    }
    Ok(pid)
}

struct BridgeLaunch {
    pid: Option<u32>,
    failure: Option<&'static str>,
}

fn launch_bridge_runtime(
    node_path: &Path,
    bridge_assets: &ResolvedBridgeAssets,
    profile: &BridgeProfileFile,
    runtime_paths: &BridgeRuntimePaths,
) -> Result<BridgeLaunch, String> {
    allow_bridge_start()?;
    let ports = bridge_runtime::Ports::for_launch()?;
    let direct_failure = match start_bridge_direct(
        node_path,
        bridge_assets,
        profile,
        &runtime_paths.log_path,
        &runtime_paths.pid_path,
        ports,
    ) {
        Ok(pid) => {
            let instance = bridge_runtime::register(pid, ports);
            if wait_for_bridge_ready(instance, 36, 200) {
                return Ok(BridgeLaunch { pid: Some(pid), failure: None });
            }
            let process_state = if process_exists(pid) {
                "仍在运行但端口未就绪"
            } else {
                "已提前退出"
            };
            let error = format!("直接启动进程 {pid} {process_state}");
            eprintln!("[bridge-runtime] {error}; trying managed launcher");
            stop_managed_bridge(&runtime_paths.pid_path)?;
            error
        }
        Err(error) => {
            let error = format!("直接启动失败: {error}");
            eprintln!("[bridge-runtime] {error}; trying managed launcher");
            error
        }
    };

    // A process can claim a port between our bind check and Node startup.
    allow_bridge_start()?;
    let ports = bridge_runtime::Ports::for_launch()?;
    #[cfg(target_os = "windows")]
    let fallback_script_path = {
        // Only stage the fallback when direct startup actually failed.
        // TempPath removes it on all return paths.
        let temp = tempfile::Builder::new().suffix(".ps1").tempfile_in(&runtime_paths.config_dir)
            .map_err(|error| error.to_string())?.into_temp_path();
        let launcher = build_windows_bridge_launcher_script(runtime_paths, profile, bridge_assets, node_path, ports);
        write_powershell_script_utf8_bom(&temp, &launcher)?;
        temp
    };
    #[cfg(not(target_os = "windows"))]
    let fallback_script_path = {
        write_launch_script(
            &runtime_paths.launch_script_path,
            &runtime_paths.log_path,
            profile,
            bridge_assets,
            node_path,
        )?;
        runtime_paths.launch_script_path.clone()
    };

    let fallback_pid = start_bridge_process(
        &fallback_script_path,
        &runtime_paths.log_path,
        &runtime_paths.pid_path,
        node_path,
    )
    .map_err(|error| format!("{direct_failure}；备用启动失败: {error}"))?;
    let instance = bridge_runtime::register(fallback_pid, ports);
    if wait_for_bridge_ready(instance, 36, 200) {
        return Ok(BridgeLaunch { pid: Some(fallback_pid), failure: None });
    }
    let failure = if !managed_runtime::is_live(fallback_pid) {
        "本地桥接进程在服务就绪前退出。"
    } else if !instance.owns_listeners() {
        "无法确认本地联动和会话服务均由当前客户端提供。"
    } else if !probe_bridge_running(ports.hook) {
        "Bridge 状态服务未通过健康检查。"
    } else {
        "Agent Bus 未通过健康检查。"
    };
    stop_managed_bridge(&runtime_paths.pid_path)?;
    eprintln!(
        "[bridge-runtime] fallback process {} {}; log={}",
        fallback_pid,
        failure,
        runtime_paths.log_path.display()
    );
    Ok(BridgeLaunch { pid: None, failure: Some(failure) })
}

#[cfg(unix)]
fn start_bridge_via_sh(
    script_path: &Path,
    log_path: &Path,
    pid_path: &Path,
) -> Result<u32, String> {
    if let Some(parent) = log_path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    let stdout = open_private_append_file(log_path)?;
    let stderr = stdout.try_clone().map_err(|error| error.to_string())?;

    let mut command = command_for_host("sh");
    command.arg(script_path);
    remove_legacy_bridge_env(&mut command);
    command.env("PET_MANAGER_PARENT_PID", std::process::id().to_string());
    command.env("PET_MANAGER_NATIVE_USAGE", "1");
    command.env_remove("NODE_OPTIONS");
    command.stdin(Stdio::null());
    command.stdout(Stdio::from(stdout));
    command.stderr(Stdio::from(stderr));
    #[cfg(unix)]
    {
        command.process_group(0);
    }

    let child = command.spawn().map_err(|error| error.to_string())?;
    remember_runtime_child(child, pid_path)
}

fn build_voice_agent_env_pairs(profile: &BridgeProfileFile, bus_url: &str) -> Vec<(&'static str, String)> {
    // The voice service no longer hosts an LLM provider — turns are routed
    // through agent-session-bus (started by the bridge sidecar on
    // VOICE_BUS_URL, default http://127.0.0.1:8181) which dispatches them
    // into the user's currently selected coding agent. The legacy
    // LOCAL_AGENT_* env vars (BACKEND / BASE_URL / MODEL) are intentionally
    // gone — see docs/voice-architecture.md.

    let mut pairs = vec![
        // Keep both names for compatibility with older voice workers.
        (
            "LOCAL_AGENT_SELECTED_AGENT_ID",
            profile.selected_agent_id.clone(),
        ),
        ("VOICE_AGENT_ID", profile.selected_agent_id.clone()),
        (
            "PET_MANAGER_ENABLED_AGENT_IDS",
            profile.enabled_agents.join(","),
        ),
        ("VOICE_BUS_URL", bus_url.to_owned()),
        // Empty / "auto" means the bus picks the user's most recent session
        // for the selected agent (see resolveActive() — 永远续最近). Pet-
        // manager UI may override this to a specific session id when the
        // user manually picks one from the session dropdown.
        (
            "VOICE_SESSION_ID",
            std::env::var("VOICE_SESSION_ID").unwrap_or_else(|_| "auto".to_string()),
        ),
    ];

    // Audio relay defaults — keep the relay subprocess running alongside the
    // token API so the moment a board ships its first mic UDP packet we already
    // have a livekit participant ready to publish. board_addr=auto means the
    // relay learns the board IP from that first packet.
    pairs.push(("VOICE_SERVICE_AUDIO_RELAY_ENABLED", "1".to_string()));
    pairs.push(("VOICE_SERVICE_AUDIO_RELAY_BOARD_ADDR", "auto".to_string()));
    pairs.push(("VOICE_SERVICE_AUDIO_RELAY_MIC_PORT", "50001".to_string()));

    pairs
}

fn build_voice_agent_env_exports(profile: &BridgeProfileFile, bus_url: &str) -> String {
    build_voice_agent_env_pairs(profile, bus_url)
        .into_iter()
        .map(|(key, value)| format!("export {key}={}\n", shell_quote(&value)))
        .collect::<Vec<_>>()
        .join("")
}

fn stop_legacy_bridge_runtime() {
    if !probe_bridge_running(LEGACY_BRIDGE_PORT) {
        return;
    }

    let default_pids: HashSet<u32> = find_listening_pids_on_port(DEFAULT_BRIDGE_PORT)
        .into_iter()
        .collect();
    for pid in find_listening_pids_on_port(LEGACY_BRIDGE_PORT) {
        if !default_pids.contains(&pid) {
            let _ = stop_process(pid);
        }
    }
}

fn find_listening_pids_on_port(port: u16) -> Vec<u32> {
    #[cfg(unix)]
    {
        let mut pids = HashSet::new();
        if let Ok(output) = command_for_host("lsof")
            .args(["-nP", "-t", &format!("-iTCP:{port}"), "-sTCP:LISTEN"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for pid_str in stdout.split_whitespace() {
                if let Ok(pid) = pid_str.parse::<u32>() {
                    pids.insert(pid);
                }
            }
        }
        return pids.into_iter().collect();
    }

    #[cfg(windows)]
    {
        let mut pids = HashSet::new();
        if let Ok(output) = command_for_host("netstat")
            .args(["-ano", "-p", "tcp"])
            .output()
        {
            let stdout = String::from_utf8_lossy(&output.stdout);
            for line in stdout.lines() {
                let columns: Vec<&str> = line.split_whitespace().collect();
                if columns.len() < 5 {
                    continue;
                }
                if !columns[0].eq_ignore_ascii_case("TCP") {
                    continue;
                }
                if !address_matches_port(columns[1], port) {
                    continue;
                }
                let state = columns[3];
                let state_lower = state.to_ascii_lowercase();
                let is_listening = state_lower == "listening" || state == "侦听";
                if !is_listening {
                    continue;
                }
                if let Ok(pid) = columns[4].parse::<u32>() {
                    pids.insert(pid);
                }
            }
        }
        return pids.into_iter().collect();
    }

    #[allow(unreachable_code)]
    Vec::new()
}

#[cfg(windows)]
fn address_matches_port(address: &str, port: u16) -> bool {
    let Some((_, port_text)) = address.rsplit_once(':') else {
        return false;
    };
    port_text.parse::<u16>().ok() == Some(port)
}

// Retain OS ownership, not merely a PID that the OS may reuse after exit.
mod managed_runtime {
    use std::{collections::HashMap, io, process::Child, sync::{Mutex, OnceLock}, time::Duration};
    enum Owned {
        Child(Child),
        #[cfg(windows)]
        LauncherChild(std::os::windows::io::OwnedHandle),
    }
    impl Owned {
        fn live(&mut self) -> io::Result<bool> {
            match self {
                Self::Child(child) => child.try_wait().map(|exit| exit.is_none()),
                #[cfg(windows)]
                Self::LauncherChild(handle) => {
                    use std::os::windows::io::AsRawHandle;
                    use windows_sys::Win32::{Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT}, System::Threading::WaitForSingleObject};
                    match unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) } {
                        WAIT_OBJECT_0 => Ok(false), WAIT_TIMEOUT => Ok(true), _ => Err(io::Error::last_os_error()),
                    }
                }
            }
        }
        fn stop(&mut self) -> bool {
            if !matches!(self.live(), Ok(true)) { return matches!(self.live(), Ok(false)); }
            match self {
                Self::Child(child) => {
                    #[cfg(unix)]
                    {
                        // This is our unreaped child: its PID cannot be reused while we wait.
                        unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM); }
                        for _ in 0..12 {
                            match child.try_wait() { Ok(Some(_)) => return true, Err(_) => return false, _ => {} }
                            std::thread::sleep(Duration::from_millis(120));
                        }
                    }
                    if child.kill().is_err() { return matches!(child.try_wait(), Ok(Some(_))); }
                    for _ in 0..25 {
                        match child.try_wait() { Ok(Some(_)) => return true, Err(_) => return false, _ => {} }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    false
                }
                #[cfg(windows)]
                Self::LauncherChild(handle) => {
                    use std::os::windows::io::AsRawHandle;
                    use windows_sys::Win32::{Foundation::WAIT_OBJECT_0, System::Threading::{TerminateProcess, WaitForSingleObject}};
                    // The retained handle refers to the original process even if its PID is reused.
                    unsafe { TerminateProcess(handle.as_raw_handle(), 1); }
                    unsafe { WaitForSingleObject(handle.as_raw_handle(), 1000) == WAIT_OBJECT_0 }
                }
            }
        }
    }
    fn processes() -> &'static Mutex<HashMap<u32, Owned>> {
        static OWNED: OnceLock<Mutex<HashMap<u32, Owned>>> = OnceLock::new();
        OWNED.get_or_init(Default::default)
    }
    pub(super) fn remember(mut child: Child) -> Result<u32, String> {
        let pid = child.id();
        match processes().lock() {
            Ok(mut owned) => { owned.insert(pid, Owned::Child(child)); Ok(pid) }
            Err(_) => {
                let _ = child.kill(); let _ = child.wait();
                Err("无法登记本地服务进程，启动已取消".into())
            }
        }
    }
    fn live_status(pid: u32) -> Option<bool> {
        let mut owned = processes().lock().ok()?;
        let Some(process) = owned.get_mut(&pid) else { return Some(false) };
        // An OS query failure is not a confirmed exit. Keep the only handle
        // that lets us safely retry a stop without trusting a reused PID.
        let live = process.live().ok()?;
        if !live { owned.remove(&pid); }
        Some(live)
    }
    pub(super) fn is_live(pid: u32) -> bool {
        live_status(pid) == Some(true)
    }
    pub(super) fn confirmed_gone(pid: u32) -> bool {
        live_status(pid) == Some(false)
    }
    pub(super) fn stop(pid: u32) -> bool {
        let Ok(mut owned) = processes().lock() else { return false; };
        let Some(process) = owned.get_mut(&pid) else { return false; };
        if !process.stop() { return false; }
        owned.remove(&pid);
        true
    }
    #[cfg(windows)]
    pub(super) fn assign_windows_job(pid: u32, job: windows_sys::Win32::Foundation::HANDLE) -> Result<(), String> {
        use std::os::windows::io::AsRawHandle;
        let owned = processes().lock().map_err(|_| "服务进程登记繁忙")?;
        let handle = match owned.get(&pid).ok_or("未持有服务进程句柄")? {
            Owned::Child(child) => child.as_raw_handle(),
            Owned::LauncherChild(handle) => handle.as_raw_handle(),
        };
        if unsafe { windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(job, handle) } == 0 {
            return Err("无法将服务进程加入后台任务组".into());
        }
        Ok(())
    }
    #[cfg(windows)]
    pub(super) fn adopt_windows_child(pid: u32, node_path: &std::path::Path, launched: std::time::SystemTime) -> Result<(), String> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
        use windows_sys::Win32::{Foundation::FILETIME, System::Threading::{OpenProcess, GetProcessTimes, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_SET_QUOTA}};
        if pid <= 1 || pid == std::process::id() { return Err("备用服务进程身份无效".into()); }
        const SYNCHRONIZE: u32 = 0x00100000;
        let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SET_QUOTA | SYNCHRONIZE, 0, pid) };
        if raw.is_null() { return Err("无法核验备用服务进程".into()); }
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        let mut created: FILETIME = unsafe { std::mem::zeroed() };
        let mut exited = created; let mut kernel = created; let mut user = created;
        if unsafe { GetProcessTimes(handle.as_raw_handle(), &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
            return Err("无法核验备用服务启动时间".into());
        }
        let ticks = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
        let earliest = launched.duration_since(std::time::UNIX_EPOCH).map_err(|_| "系统时间无效")?.as_nanos() / 100 + 116444736000000000u128;
        if (ticks as u128) < earliest { return Err("拒绝接管旧的备用服务进程".into()); }
        let mut name = vec![0u16; 32768]; let mut size = name.len() as u32;
        if unsafe { QueryFullProcessImageNameW(handle.as_raw_handle(), 0, name.as_mut_ptr(), &mut size) } == 0 {
            return Err("无法核验备用服务程序".into());
        }
        let normalize = |path: &std::path::Path| -> Result<String, String> {
            let path = std::fs::canonicalize(path).map_err(|_| "无法核验备用服务程序路径")?;
            Ok(path.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase())
        };
        let actual = std::path::PathBuf::from(String::from_utf16(&name[..size as usize]).map_err(|_| "备用程序路径无效")?);
        if normalize(&actual)? != normalize(node_path)? { return Err("备用服务程序与随包运行时不符".into()); }
        processes().lock().map_err(|_| "服务进程登记繁忙")?.insert(pid, Owned::LauncherChild(handle));
        Ok(())
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        fn child() -> Child {
            std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "managed_runtime::tests::fixture_child", "--nocapture"])
                .env("HACHIMO_OWNERSHIP_TEST_CHILD", "1")
                .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
                .spawn().unwrap()
        }
        #[test] fn fixture_child() {
            if std::env::var("HACHIMO_OWNERSHIP_TEST_CHILD").as_deref() == Ok("1") { std::thread::sleep(Duration::from_secs(30)); }
        }
        #[test] fn unknown_pid_never_authorizes_termination() {
            let mut foreign = child(); let pid = foreign.id();
            assert!(!is_live(pid)); assert!(!stop(pid));
            assert!(foreign.try_wait().unwrap().is_none());
            foreign.kill().unwrap(); foreign.wait().unwrap();
        }
        #[test] fn registered_child_is_stopped_and_retired() {
            let pid = remember(child()).unwrap(); assert!(is_live(pid));
            assert!(stop(pid)); assert!(!is_live(pid)); assert!(!stop(pid));
        }
        #[test] fn zero_and_current_process_are_not_owned() {
            assert!(!stop(0)); assert!(!stop(std::process::id()));
        }
    }
}

fn remember_runtime_child(child: std::process::Child, pid_path: &Path) -> Result<u32, String> {
    let pid = managed_runtime::remember(child)?;
    if let Err(error) = write_private_file(pid_path, format!("{pid}\n").as_bytes()) {
        managed_runtime::stop(pid);
        return Err(error);
    }
    Ok(pid)
}

fn retire_managed_bridge() -> Result<Option<bridge_runtime::Instance>, String> {
    let previous = bridge_runtime::retire()?;
    bridge_capability::managed::clear();
    if let Some(child) = previous {
        bridge_http::stop(child.pid);
    }
    Ok(previous)
}

fn stop_managed_bridge(pid_path: &Path) -> Result<(), String> {
    if let Some(child) = retire_managed_bridge()? {
        if read_pid(pid_path) == Some(child.pid) {
            let _ = fs::remove_file(pid_path);
        }
    }
    Ok(())
}

fn stop_process(pid: u32) -> bool {
    managed_runtime::stop(pid)
}

fn process_exists(pid: u32) -> bool {
    process_exists_platform(pid)
}

#[cfg(unix)]
fn process_exists_platform(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return false };
    if pid <= 0 { return false; }
    // Signal zero only queries this positive PID. EPERM still means it exists.
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

// Query the process handle directly. Spawning `tasklist` costs ~300 ms per
// call on Windows, and exit waits poll this repeatedly.
#[cfg(windows)]
fn process_exists_platform(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ACCESS_DENIED, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    if pid == 0 {
        return false;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        // A live process owned by another security context still exists.
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
    }
    let mut exit_code = 0_u32;
    let queried = unsafe { GetExitCodeProcess(handle, &mut exit_code) } != 0;
    unsafe { CloseHandle(handle) };
    !queried || exit_code == STILL_ACTIVE as u32
}

#[cfg(not(any(unix, windows)))]
fn process_exists_platform(_pid: u32) -> bool {
    false
}

#[cfg(not(any(unix, windows)))]
fn terminate_process_soft(_pid: u32) {}

#[cfg(not(any(unix, windows)))]
fn terminate_process_force(_pid: u32) {}

fn read_pid(pid_path: &Path) -> Option<u32> {
    let raw = fs::read_to_string(pid_path).ok()?;
    raw.trim().parse::<u32>().ok()
}

fn read_live_managed_pid(pid_path: &Path) -> Option<u32> {
    let pid = read_pid(pid_path)?;
    if managed_runtime::is_live(pid) { Some(pid) } else {
        // A legacy PID file is not evidence that we own the current process.
        if !process_exists(pid) { let _ = fs::remove_file(pid_path); }
        None
    }
}

fn probe_bridge_running(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = match TcpStream::connect_timeout(&address, Duration::from_millis(500)) {
        Ok(stream) => stream,
        Err(_) => return false,
    };

    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let request =
        format!("GET /state HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }

    let mut buffer = [0u8; 4096];
    let mut response = String::new();

    while response.len() < 8192 {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                response.push_str(&String::from_utf8_lossy(&buffer[..read]));
                if response.contains("clawd-status-bridge") {
                    return true;
                }
            }
            Err(_) => break,
        }
    }

    false
}

fn probe_agent_bus_running(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = match TcpStream::connect_timeout(&address, Duration::from_millis(500)) {
        Ok(stream) => stream,
        Err(_) => return false,
    };

    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let request = format!(
        "GET /agent/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }

    let mut buffer = [0u8; 2048];
    let mut response = String::new();
    while response.len() < 8192 {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                response.push_str(&String::from_utf8_lossy(&buffer[..read]));
                if agent_bus_health_matches(&response) {
                    return true;
                }
            }
            Err(_) => break,
        }
    }

    false
}

fn agent_bus_health_matches(response: &str) -> bool {
    let Some((headers, body)) = response.split_once("\r\n\r\n") else {
        return false;
    };
    if !headers.lines().next().is_some_and(|status| {
        matches!(status.split_whitespace().nth(1), Some("200"))
    }) {
        return false;
    }
    let Ok(body) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    body["ok"] == true && match body.get("service") {
        Some(service) => service == "agent-session-bus",
        None => body.get("adapters").is_some_and(serde_json::Value::is_array),
    }
}

fn probe_voice_service_running(port: u16) -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = match TcpStream::connect_timeout(&address, Duration::from_millis(500)) {
        Ok(stream) => stream,
        Err(_) => return false,
    };

    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    // PetAgent LiveKit Agent SDK exposes a tiny HTTP API: GET /healthz returns
    // `{"status":"ok"}`, POST /rtc/token mints a participant token. We probe
    // /healthz because it's free of side effects and we can match on the body.
    let request =
        format!("GET /healthz HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }

    let mut buffer = [0u8; 2048];
    let mut response = String::new();
    while response.len() < 8192 {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => {
                response.push_str(&String::from_utf8_lossy(&buffer[..read]));
                if response.contains("200 OK") && response.contains("\"status\":\"ok\"") {
                    return true;
                }
            }
            Err(_) => break,
        }
    }

    false
}

fn wait_for_bridge_ready(child: bridge_runtime::Instance, attempts: usize, sleep_ms: u64) -> bool {
    for attempt in 0..attempts {
        if bridge_http::exiting() || !managed_runtime::is_live(child.pid) {
            return false;
        }
        if bridge_http::available(child) && probe_bridge_running(child.ports.hook)
            && probe_agent_bus_running(child.ports.bus)
            && child.owns_listeners()
        {
            let published = !bridge_http::exiting() && bridge_runtime::publish(child);
            #[cfg(not(test))]
            if published { follow_monitors::refresh(); }
            return published;
        }
        if attempt + 1 < attempts {
            thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
    false
}

fn wait_for_voice_service_ready(port: u16, attempts: usize, sleep_ms: u64) -> bool {
    for _ in 0..attempts {
        if voice_engine::closing() {
            return false;
        }
        if probe_voice_service_running(port) {
            return true;
        }
        thread::sleep(Duration::from_millis(sleep_ms));
    }
    false
}

fn build_bridge_root_candidates(current_root: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    if let Some(override_root) = env::var_os("PET_MANAGER_BRIDGE_ROOT") {
        push_unique_path(&mut candidates, PathBuf::from(override_root));
    }

    push_unique_path(&mut candidates, current_root.to_path_buf());

    candidates
}

fn push_unique_path(paths: &mut Vec<PathBuf>, candidate: PathBuf) {
    if !paths.iter().any(|path| path == &candidate) {
        paths.push(candidate);
    }
}

fn resolve_launch_agent_path() -> Result<Option<PathBuf>, String> {
    #[cfg(target_os = "windows")]
    {
        let startup_dir = env::var_os("APPDATA")
            .map(PathBuf::from)
            .ok_or_else(|| "无法解析 APPDATA，无法安装 Windows 登录自启动。".to_string())?
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Startup");
        Ok(Some(startup_dir.join(BRIDGE_WINDOWS_STARTUP_SCRIPT_NAME)))
    }

    #[cfg(not(windows))]
    {
        Ok(None)
    }
}

fn normalize_topic_segment(value: String, fallback: &str) -> String {
    let mut normalized = String::new();
    let mut last_was_dash = false;

    for character in value.trim().chars() {
        let lowered = character.to_ascii_lowercase();
        let is_allowed =
            lowered.is_ascii_alphanumeric() || lowered == '.' || lowered == '_' || lowered == '-';

        if is_allowed {
            normalized.push(lowered);
            last_was_dash = false;
            continue;
        }

        if !last_was_dash {
            normalized.push('-');
            last_was_dash = true;
        }
    }

    let normalized = normalized.trim_matches('-').to_string();
    if normalized.is_empty() {
        fallback.to_string()
    } else {
        normalized
    }
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

#[cfg(target_os = "windows")]
fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(target_os = "windows")]
fn windows_powershell_path(value: &str) -> String {
    if let Some(rest) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = value.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        value.to_string()
    }
}

#[cfg(target_os = "windows")]
fn child_process_path(path: &Path) -> PathBuf {
    PathBuf::from(windows_powershell_path(path.to_string_lossy().as_ref()))
}

#[cfg(not(target_os = "windows"))]
fn child_process_path(path: &Path) -> PathBuf {
    path.to_path_buf()
}

#[cfg(target_os = "windows")]
fn powershell_path_quote(path: &Path) -> String {
    powershell_quote(&windows_powershell_path(path.to_string_lossy().as_ref()))
}

#[cfg(target_os = "windows")]
fn write_powershell_script_utf8_bom(path: &Path, script: &str) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(3 + script.len());
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(script.as_bytes());
    fs::write(path, bytes).map_err(|e| e.to_string())
}

fn current_timestamp_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "desktop_tests.rs"]
mod tests;

#[cfg(test)]
mod component_delete_policy_tests {
    use super::RemoveWidgetInput;
    #[test]
    fn missing_save_policy_defaults_to_preserve_and_no_clear_consent() {
        let input: RemoveWidgetInput = serde_json::from_value(serde_json::json!({"componentId":"fixture","transport":"usb"})).unwrap();
        assert!(input.preserve_save.unwrap_or(true));
        assert!(!input.clear_device_save_confirmed);
    }
    #[test]
    fn explicit_clear_keeps_independent_confirmation_bit() {
        let input: RemoveWidgetInput = serde_json::from_value(serde_json::json!({"componentId":"fixture","transport":"usb","preserveSave":false})).unwrap();
        assert_eq!(input.preserve_save,Some(false));
        assert!(!input.clear_device_save_confirmed);
    }
}

#[tauri::command]
async fn local_bridge_request(route: String, body: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
    bridge_capability::request(route, body).await
}
