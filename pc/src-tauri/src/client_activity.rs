//! A bounded journal for app operations. Never persist IPC arguments, responses,
//! input, error strings or stable identifiers. Logs read back from disk are
//! treated as untrusted and pass through the same allowlist again on export.
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    io::Write,
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, LazyLock, OnceLock,
    },
    time::Duration,
};

static COMMANDS: LazyLock<HashSet<String>> = LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!("../permissions/local-app-commands.json"))
        .ok()
        .and_then(|v| {
            v["permission"][0]["commands"]["allow"]
                .as_array()
                .map(|names| {
                    names
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
        })
        .unwrap_or_default()
});
pub(crate) const MODULES: &[&str] = &[
    "desktop",
    "ui",
    "agent",
    "quota",
    "voice",
    "realtime",
    "appearance",
    "generation",
    "components",
    "petui",
    "community",
    "smart_home",
    "keyboard",
    "settings",
    "models",
    "usb",
    "wifi",
    "ble",
    "device",
    "firmware",
    "update",
    "tools",
];
fn command_module(name: &str) -> &'static str {
    if name.starts_with("agent_quota_") || name == "codex_accounts_request" {
        return "quota";
    }
    if name.contains("desktop_update") {
        return "update";
    }
    if name.contains("firmware") {
        return "firmware";
    }
    if name.starts_with("frontend_startup_") {
        return "desktop";
    }
    if name.contains("generation")
        || matches!(
            name,
            "download_bytes" | "http_request_text" | "check_ffmpeg_available"
        )
    {
        return "generation";
    }
    if name.contains("appearance") || name.contains("codex_pet") || name.contains("reference_image")
    {
        return "appearance";
    }
    if name.starts_with("realtime_")
        || name.contains("persona_voice")
        || name.contains("realtime_voice")
    {
        return "realtime";
    }
    if name.starts_with("smart_home") {
        return "smart_home";
    }
    if name.contains("community") {
        return "community";
    }
    if name.contains("petui") || name.contains("wasm") || name == "install_widget_skill" {
        return "petui";
    }
    if name.contains("component")
        || name.contains("clawpkg")
        || name.contains("widget")
        || name.contains("hachiapp")
        || name.contains("catalog")
        || name.contains("background_program")
        || name.starts_with("program_autostart")
    {
        return "components";
    }
    if name.contains("keyboard")
        || name.contains("button_config")
        || name.contains("input_config")
        || name == "dispatch_remote_cli_binding"
    {
        return "keyboard";
    }
    if name.contains("sleep")
        || name.contains("boot_target")
        || name.contains("keep_awake")
        || name.contains("desktop_login")
        || name.contains("bubble_opacity")
        || name.contains("volume")
    {
        return "settings";
    }
    if name.contains("llm_network")
        || name.contains("voice_chat")
        || name.contains("auth_provider")
        || name.contains("devin_cloud")
    {
        return "models";
    }
    if name.contains("voice")
        || name.contains("speech")
        || name.contains("asr")
        || name.contains("tts")
        || name.contains("composer")
        || name.contains("audio")
        || name.contains("accessibility")
    {
        return "voice";
    }
    if name.contains("bluetooth") || name.contains("_ble_") {
        return "ble";
    }
    if name.contains("wifi") || name.starts_with("lan_") {
        return "wifi";
    }
    if name.contains("usb_") {
        return "usb";
    }
    if name.contains("agent")
        || name.contains("bridge")
        || name.contains("dsh")
        || name.contains("session")
        || name.contains("bubble")
    {
        return "agent";
    }
    if name.contains("device") {
        return "device";
    }
    if name.starts_with("stock_")
        || name.starts_with("music_")
        || name.starts_with("local_tool")
        || name.starts_with("shared_location")
    {
        return "tools";
    }
    "desktop"
}
fn valid_event(module: &str, event: &str) -> bool {
    match module {
        "ui" => matches!(
            event,
            "loading"
                | "dashboard"
                | "setup"
                | "gallery"
                | "wizard"
                | "detail"
                | "components"
                | "home"
                | "api"
                | "keyboard"
                | "settings"
                | "device"
                | "ui_error"
                | "unhandled_rejection"
                | "visible"
                | "hidden"
        ),
        "generation" => matches!(
            event,
            "task"
                | "processing"
                | "generating"
                | "saving"
                | "validating"
                | "converting"
                | "trial_review"
                | "reference_review"
                | "download"
                | "thinking"
                | "image_edit"
                | "video_submit"
                | "video_poll"
                | "start_frame"
                | "action_review"
        ),
        "desktop" => matches!(
            event,
            "startup"
                | "exit"
                | "webview_start"
                | "webview_close"
                | "webview_destroyed"
                | "diagnostic_dropped"
                | "binding_storage"
        ),
        "agent" => matches!(
            event,
            "feed_changed" | "feed_reset" | "feed_unavailable" | "feed_snapshot"
        ),
        "quota" => event == "refresh",
        "ble" => matches!(
            event,
            "connected" | "disconnected" | "secure" | "pairing_removed"
        ),
        "wifi" => event == "connection",
        "petui" => event == "prepare",
        _ => false,
    }
}
pub(crate) fn clean(v: &Value) -> Option<Value> {
    let ts = v["timestampMs"]
        .as_u64()
        .filter(|n| (1..=253402300799999).contains(n))?;
    let module = v["module"].as_str()?;
    let event = v["event"].as_str()?;
    let outcome = v["outcome"].as_str()?;
    if !matches!(
        outcome,
        "start" | "info" | "ok" | "cancelled" | "warning" | "error"
    ) {
        return None;
    }
    let module = if event != "record_client_activity" && COMMANDS.contains(event) {
        command_module(event)
    } else if valid_event(module, event) {
        module
    } else {
        return None;
    };
    let mut out = json!({"timestampMs":ts,"module":module,"event":event,"outcome":outcome});
    if let Some(reason) = v["reason"].as_str().filter(|x| {
        matches!(
            *x,
            "timeout"
                | "network"
                | "permission"
                | "auth"
                | "not_found"
                | "busy"
                | "storage"
                | "invalid"
                | "unknown"
                | "rate_limit"
                | "provider"
                | "model"
                | "safety"
                | "decode"
                | "inspection"
                | "quality"
                | "configuration"
                | "conversion"
                | "save"
                | "cancelled"
                | "aborted"
                | "conflict"
                | "transport"
                | "rejected"
                | "parse"
                | "quota"
        )
    }) {
        out["reason"] = json!(reason);
    }
    if let Some(n) = v["count"].as_u64().filter(|x| *x > 0) {
        out["count"] = json!(n.min(u32::MAX.into()));
    }
    if let Some(n) = v["elapsedMs"].as_u64() {
        out["elapsedMs"] = json!(n.min(86400000));
    }
    if let Some(s) = v["version"].as_str().filter(|s| {
        event == "startup"
            && s.len() <= 24
            && s.split('.').count() == 3
            && s.split('.').all(|n| n.parse::<u16>().is_ok())
    }) {
        out["version"] = json!(s);
    }
    Some(out)
}

enum Message {
    Batch(Vec<Value>),
    Flush(mpsc::Sender<bool>),
}
static LOG: OnceLock<mpsc::SyncSender<Message>> = OnceLock::new();
static LOST: AtomicU64 = AtomicU64::new(0);
fn now() -> u64 {
    chrono::Utc::now().timestamp_millis().max(1) as u64
}

pub(crate) fn configure(app_data: &Path) {
    let dir = app_data.join("logs");
    if LOG.get().is_some() || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let (tx, rx) = mpsc::sync_channel(128);
    let path = dir.join("client-activity.jsonl");
    if std::thread::Builder::new()
        .name("client-diagnostics".into())
        .spawn(move || write_batches(&path, rx, &LOST))
        .is_ok()
    {
        let _ = LOG.set(tx);
        native("desktop", "startup", "ok");
    }
}

fn write_batches(path: &Path, rx: mpsc::Receiver<Message>, lost: &AtomicU64) {
    let mut file = crate::realtime_chat_log::LogFile::new(path.to_owned());
    let mut bytes = Vec::new();
    while let Ok(message) = rx.recv() {
        bytes.clear();
        let (events, barrier) = match message {
            Message::Batch(list) => (list, None),
            Message::Flush(ack) => (vec![], Some(ack)),
        };
        let dropped = lost.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            let row = json!({"timestampMs":now(),"module":"desktop","event":"diagnostic_dropped",
                "outcome":"warning","count":dropped});
            let _ = writeln!(bytes, "{row}");
        }
        for event in &events {
            let _ = writeln!(bytes, "{event}");
        }
        let ok = bytes.is_empty() || file.write(&bytes).is_ok();
        if !ok {
            file.reset();
            lost.fetch_add(dropped + events.len() as u64, Ordering::Relaxed);
        }
        if let Some(ack) = barrier {
            let _ = ack.send(ok);
        }
    }
}

fn enqueue(batch: Vec<Value>) -> bool {
    let Some(tx) = LOG.get() else { return false };
    let n = batch.len();
    if tx.try_send(Message::Batch(batch)).is_err() {
        LOST.fetch_add(n as u64, Ordering::Relaxed);
        return false;
    }
    true
}
pub(crate) fn native(module: &'static str, event: &'static str, outcome: &'static str) {
    if LOG.get().is_none() {
        return;
    }
    let v = json!({"timestampMs":now(),"module":module,"event":event,"outcome":outcome,"version":env!("CARGO_PKG_VERSION")});
    if let Some(item) = clean(&v) {
        enqueue(vec![item]);
    }
}
pub(crate) fn flush() -> bool {
    let Some(tx) = LOG.get() else { return false };
    let (done, rx) = mpsc::channel();
    tx.try_send(Message::Flush(done)).is_ok()
        && rx.recv_timeout(Duration::from_millis(750)) == Ok(true)
}
#[tauri::command]
pub(crate) fn record_client_activity(window: tauri::WebviewWindow, events: Vec<Value>) -> bool {
    if window.label() != "main" || events.len() > 24 || events.is_empty() {
        return false;
    }
    let clean: Vec<_> = events.iter().filter_map(clean).collect();
    let complete = clean.len() == events.len();
    !clean.is_empty() && enqueue(clean) && complete
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_command_has_a_known_module_and_cannot_leak_arguments() {
        assert!(COMMANDS.len() > 100 && COMMANDS.contains("record_client_activity"));
        for event in COMMANDS.iter() {
            let raw = json!({"module":"command","timestampMs":123,"event":event,"outcome":"ok","args":{"path":"private"},"reason":"private","detail":"private"});
            if event == "record_client_activity" {
                assert!(clean(&raw).is_none());
                continue;
            }
            let safe = clean(&raw).unwrap();
            assert!(MODULES.contains(&safe["module"].as_str().unwrap()));
            assert_eq!(clean(&safe), Some(safe.clone()));
            assert!(!safe.to_string().contains("private"));
        }
        for (name, module) in [
            ("usb_sync_appearance", "appearance"),
            ("replace_appearance_family", "appearance"),
            ("agent_quota_snapshot", "quota"),
            ("check_desktop_update", "update"),
            ("download_bytes", "generation"),
        ] {
            assert_eq!(command_module(name), module);
        }
        for (module, event) in [
            ("ui", "private"),
            ("private", "startup"),
            ("command", "private"),
        ] {
            assert!(
                clean(&json!({"module":module,"event":event,"timestampMs":33,"outcome":"ok"}))
                    .is_none()
            );
        }
    }

    #[test]
    fn export_barrier_reports_dropped_activity_and_flushes_the_last_batch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("client-activity.jsonl");
        let (tx, rx) = mpsc::sync_channel(2);
        let (ack, wait) = mpsc::channel();
        let event = json!({"timestampMs":1,"module":"ui","event":"gallery","outcome":"info"});
        tx.send(Message::Batch(vec![event.clone()])).unwrap();
        tx.send(Message::Flush(ack)).unwrap();
        drop(tx);
        write_batches(&path, rx, &AtomicU64::new(3));
        assert!(wait.recv().unwrap());
        let rows: Vec<Value> = std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|s| clean(&serde_json::from_str(s).unwrap()).unwrap())
            .collect();
        assert_eq!(rows[0]["event"], "diagnostic_dropped");
        assert_eq!(rows[0]["count"], 3);
        assert_eq!(rows[1], event);
    }

    #[test]
    fn rotating_activity_preserves_the_previous_voice_log() {
        let dir = tempfile::tempdir().unwrap();
        let voice = dir.path().join("realtime-chat.previous.jsonl");
        std::fs::write(&voice, b"voice").unwrap();
        let path = dir.path().join("client-activity.jsonl");
        let mut file = crate::realtime_chat_log::LogFile::new(path.clone());
        file.write(&vec![b'x'; 1024 * 1024]).unwrap();
        file.write(b"activity\n").unwrap();
        assert_eq!(std::fs::read(&voice).unwrap(), b"voice");
        assert_eq!(std::fs::read(path).unwrap(), b"activity\n");
        assert_eq!(
            std::fs::metadata(dir.path().join("client-activity.previous.jsonl"))
                .unwrap()
                .len(),
            1024 * 1024
        );
    }
}
