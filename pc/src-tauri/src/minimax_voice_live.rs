//! Manual, one-shot macOS P4 test. Run alone, with the desktop client disconnected,
//! a MiniMax Code conversation open and Accessibility already granted. No follow
//! queue, product event dispatcher, fallback target, confirmation or submit route.
//! Compile the test helper with swiftc -parse-as-library
//! ../scripts/test-minimax-offline-speech.swift -o <local-path>. Run it with
//! --check first. Set HACHIMI_TEST_LOCAL_SPEECH to that absolute path, and
//! supply the existing bound board and port through the opt-in variables below.
//! Run the ignored test alone with --exact and --nocapture; wait for "ready".
use crate::{
    codex_composer::CodexComposerBridge,
    pc_audio,
    usb_audio::{UsbAudioRelay, DEFAULT_PCM_RELAY_PORT},
    usb_serial::{UsbConnectionStatus, UsbSerialManager},
    voice_draft::VoiceDraft,
};
use serde_json::{json, Value};
use std::{
    env,
    io::Write,
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

type Check<T> = Result<T, &'static str>;
const MINIMAX: &str = "minimax";

struct Port(UsbSerialManager);
impl Drop for Port {
    fn drop(&mut self) {
        self.0.disconnect();
    }
}

fn same_connection(usb: &UsbSerialManager, original: &UsbConnectionStatus) -> bool {
    let s = usb.status();
    s.connected
        && s.port_name == original.port_name
        && s.runtime == "esp-p4"
        && s.board_device_id == original.board_device_id
        && s.connection_id == original.connection_id
        && s.boot_id == original.boot_id
}

// Keep only validated PCM in memory. Never forward audio from an incomplete
// recording, a second capture, a component, or a realtime conversation to ASR.
fn receive(
    usb: &UsbSerialManager,
    rx: Receiver<(String, Value)>,
    s: &UsbConnectionStatus,
    mut relay: UsbAudioRelay,
    writer: &mut Option<std::thread::JoinHandle<Check<CodexComposerBridge>>>,
) -> Check<Vec<u8>> {
    let mut deadline = Instant::now() + Duration::from_secs(300);
    let mut tick = Instant::now();
    let mut press = None;
    let mut begin = None;
    let mut capture = String::new();
    let mut pcm = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err("No PTT before timeout");
        }
        if Instant::now() >= tick {
            if !same_connection(usb, s) {
                return Err("USB disconnected before hold");
            }
            usb.send_host_heartbeat(s, crate::current_timestamp_ms(), false)
                .map_err(|_| "Heartbeat failed")?;
            tick = Instant::now() + Duration::from_millis(1500);
        }
        let (topic, p) =
            match rx.recv_timeout(tick.min(deadline).saturating_duration_since(Instant::now())) {
                Ok(item) => item,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("USB reader closed"),
            };
        if topic == "protocol/ack" {
            continue;
        }
        let scope = &p["_nativeUsbScope"];
        if scope["runtime"] != "esp-p4"
            || scope["boardDeviceId"] != s.board_device_id.as_str()
            || scope["connectionId"] != s.connection_id.as_str()
            || scope["bootId"] != s.boot_id.as_str()
        {
            return Err("USB origin changed");
        }
        if topic == "input/event" {
            if p["action"] != "voice_ptt" || p["gesture"] != "hold_start" {
                continue;
            }
            if press.is_some()
                || p["context"] != "main"
                || p["handledLocally"] != true
                || p["control"] != "key.1"
                || !pc_audio::physical_hold(&p)
            {
                return Err("Expected one physical SW1 hold on pet home");
            }
            let start = Instant::now();
            press = Some(start);
            // Mirror production preparation at the press edge, never on the
            // serial reader. Drain PCM in parallel, even during cold AX startup.
            *writer = Some(std::thread::spawn(move || {
                let front = CodexComposerBridge::is_agent_frontmost(MINIMAX);
                let active = front || CodexComposerBridge::wake_for_device_voice(MINIMAX, || true);
                eprintln!(
                    "MINIMAX_LIVE foreground already={front} active={active} afterMs={}",
                    start.elapsed().as_millis()
                );
                if !active {
                    return Err("MiniMax not foreground");
                }
                let writer = CodexComposerBridge::start_current(MINIMAX, |_| {})
                    .map_err(|_| "MiniMax voice editor unavailable")?;
                eprintln!(
                    "MINIMAX_LIVE editor ready afterMs={}",
                    start.elapsed().as_millis()
                );
                Ok(writer)
            }));
            continue;
        }
        if topic == "audio/begin" {
            if begin.is_some()
                || p["conversation"] == true
                || p["conversationSessionId"]
                    .as_str()
                    .is_some_and(|id| !id.is_empty())
                || p.get("context").is_some_and(|c| c != "main")
            {
                return Err("Unexpected recording owner");
            }
            begin = Some(Instant::now());
            deadline = Instant::now() + Duration::from_secs(40);
        }
        let event =
            relay.handle_scoped(&topic, &p, &s.board_device_id, &s.connection_id, &s.boot_id);
        if event
            .as_ref()
            .is_some_and(|e| e["ok"] == false || e["staleCapture"] == true)
        {
            return Err("USB audio rejected or cancelled");
        }
        if topic == "audio/begin" {
            capture = event
                .as_ref()
                .and_then(|e| e["captureId"].as_str())
                .filter(|id| !id.is_empty())
                .ok_or("USB begin rejected")?
                .to_owned();
            eprintln!("MINIMAX_LIVE recording");
        }
        if let Some(chunk) = relay.take_validated_chunk() {
            if capture.is_empty()
                || chunk.capture_id != capture
                || pcm.len() + chunk.pcm.len() > 960_000
            {
                return Err("USB chunk outside recording");
            }
            pcm.extend_from_slice(&chunk.pcm);
        }
        if let Some(done) = relay.take_completed() {
            let edge = press.ok_or("Missing physical SW1 event")?;
            let start = begin.ok_or("Missing USB begin")?;
            if edge.max(start).duration_since(edge.min(start)) > Duration::from_millis(500)
                || done.capture_id != capture
                || done.total_bytes != pcm.len() as u64
                || pcm.is_empty()
            {
                return Err("USB audio did not match physical press");
            }
            return Ok(pcm);
        }
    }
}

// Manual test only. A local recognizer consumes one recording over anonymous
// pipes. No recordings, transcripts, credentials or drafts in files or logs.
fn recognize(pcm: &[u8]) -> Check<String> {
    let helper = env::var_os("HACHIMI_TEST_LOCAL_SPEECH").ok_or("No local recognizer")?;
    let mut child = Command::new(helper)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Local recognizer unavailable")?;
    let sent = child
        .stdin
        .take()
        .ok_or("Missing speech pipe")?
        .write_all(pcm);
    let output = child.wait_with_output().map_err(|_| "Local speech error")?;
    if sent.is_err() || !output.status.success() || output.stdout.len() > 8192 {
        return Err("Local recognition failed");
    }
    let text = String::from_utf8(output.stdout).map_err(|_| "Invalid transcription")?;
    if text.trim().is_empty() || text.chars().any(char::is_control) {
        return Err("Empty or invalid transcription");
    }
    Ok(text)
}

#[test]
#[ignore = "Live macOS only. One physical P4 SW1 recording, local offline ASR and MiniMax draft append"]
fn minimax_usb_sw1_draft_only() -> Check<()> {
    if env::var("HACHIMI_LIVE_MINIMAX_DRAFT").as_deref() != Ok("append-once") {
        return Err("Explicit append-once opt-in required");
    }
    let port = env::var("HACHIMI_LIVE_USB_PORT").map_err(|_| "Exact USB port required")?;
    let board = env::var("HACHIMI_LIVE_BOARD_ID").map_err(|_| "Full board ID required")?;
    if !(port.starts_with("/dev/cu.usb") || port.starts_with("/dev/cu.wchusbserial"))
        || board.trim().is_empty()
        || !CodexComposerBridge::accessibility_permission_granted()
    {
        return Err("Check requested USB port, board and macOS Accessibility");
    }
    if !env::var_os("HACHIMI_TEST_LOCAL_SPEECH").is_some_and(|p| {
        std::path::Path::new(&p).is_absolute() && std::path::Path::new(&p).is_file()
    }) {
        return Err("Provide a local speech recognizer for this manual test");
    }
    let reader = CodexComposerBridge::start_current_task_for(MINIMAX)
        .map_err(|_| "MiniMax editor unavailable")?;
    let original = reader
        .inspect_task_draft()
        .map_err(|_| "Cannot read MiniMax draft")?;
    if original["target"]["agent"] != "MiniMax Code" {
        return Err("Wrong editor identity");
    }
    let base = original["text"].as_str().ok_or("Missing original draft")?;
    let connection = Port(UsbSerialManager::new());
    let usb = &connection.0;
    // As in the Tauri startup path, P4 requires the existing desktop ID and
    // a heartbeat every <6s. Do not generate or bind a new desktop identity.
    let profile = crate::get_home_dir()
        .map_err(|_| "No home")?
        .join(".claw-pet");
    let desktop = std::fs::read_to_string(profile.join(crate::DESKTOP_DEVICE_ID_FILE_NAME))
        .map_err(|_| "No existing desktop")?;
    let bindings: Value = serde_json::from_slice(
        &std::fs::read(profile.join("device-bindings.json")).map_err(|_| "No local bindings")?,
    )
    .map_err(|_| "Invalid bindings")?;
    if desktop.trim().is_empty()
        || !bindings.as_array().is_some_and(|a| {
            a.iter()
                .any(|d| d["boardDeviceId"] == board && d["desktopDeviceId"] == desktop.trim())
        })
    {
        return Err("Not the bound device");
    }
    usb.set_desktop_device_id(desktop.trim());
    let devices = usb.scan_devices();
    let mut matching = devices.iter().filter(|d| d.port_name == port);
    let candidate = matching.next().ok_or("Requested port not found")?;
    if matching.next().is_some() {
        return Err("Ambiguous USB port");
    }
    let (tx, rx) = mpsc::channel();
    let connected = usb
        .connect_for_auto(candidate, move |topic, p| {
            if matches!(
                topic.as_str(),
                "protocol/ack"
                    | "input/event"
                    | "audio/begin"
                    | "audio/chunk"
                    | "audio/end"
                    | "audio/error"
            ) {
                let _ = tx.send((topic, p));
            }
        })
        .map_err(|_| "USB connection failed")?;
    let s = usb.status();
    if !connected
        || !s.connected
        || s.port_name != port
        || s.runtime != "esp-p4"
        || s.board_device_id != board
        || s.boot_id.len() != 16
    {
        return Err("Original P4 not confirmed");
    }
    let generation = s
        .connection_id
        .parse::<u64>()
        .map_err(|_| "Invalid USB generation")?;
    usb.send_host_heartbeat(&s, crate::current_timestamp_ms(), false)
        .map_err(|_| "Initial heartbeat failed")?;
    let config = usb
        .query_button_config(&board)
        .map_err(|_| "SW1 query failed")?;
    if !config["config"]["bindings"].as_array().is_some_and(|a| {
        a.iter()
            .any(|b| b["event"] == "button.sw1.hold" && b["action"] == "voice_ptt")
    }) {
        return Err("Hold SW1 is not a voice key");
    }
    let page = usb
        .realtime_page(&board, generation)
        .map_err(|_| "Pet page unavailable")?;
    if page["runtime"]["screenPage"] != "main" || page["bootId"] != s.boot_id {
        return Err("Return to pet home first");
    }
    eprintln!("MINIMAX_LIVE bound heartbeat, home & SW1 verified");
    let mut relay = UsbAudioRelay::default();
    if relay.configure_scoped(
        true,
        DEFAULT_PCM_RELAY_PORT,
        false,
        &board,
        &s.connection_id,
        &s.boot_id,
    )["ok"]
        != true
    {
        return Err("Cannot prepare USB audio relay");
    }
    usb.send_audio_bridge_command_for_connection(&board, generation, &json!({
        "type":"audio_bridge", "requestId":"mm-voice-check", "action":"start", "pc_port":DEFAULT_PCM_RELAY_PORT, "voice_button":"sw1.hold"
    })).map_err(|_| "Cannot arm SW1")?;
    let mut startup = None;
    let recording = (|| {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let (topic, p) = rx
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .map_err(|_| "No device reply for audio start")?;
            if topic == "protocol/ack" && p["requestId"] == "mm-voice-check" {
                if p["ok"] != true || p["requestTopic"] != "control/command" {
                    return Err("Device rejected audio start");
                }
                break;
            }
            if topic.starts_with("audio/") {
                return Err("Unexpected audio before ready");
            }
        }
        eprintln!("MINIMAX_LIVE ready: audio confirmed by P4, hold SW1 once");
        receive(usb, rx, &s, relay, &mut startup)
    })();
    if !same_connection(usb, &s) {
        return Err("USB connection changed");
    }
    usb.send_audio_bridge_command_for_connection(
        &board,
        generation,
        &json!({
            "type":"audio_bridge", "action":"stop"
        }),
    )
    .map_err(|_| "Cannot disarm SW1")?;
    let pcm = recording?;
    eprintln!("MINIMAX_LIVE validated {} ms, recognizing", pcm.len() / 32);
    let text = recognize(&pcm)?;
    let expected = VoiceDraft::new(base.to_owned()).desired(&text);
    let writer = startup
        .ok_or("Missing MiniMax voice editor")?
        .join()
        .map_err(|_| "Editor worker failed")??;
    if reader.inspect_task_draft().ok().as_ref() != Some(&original) || !same_connection(usb, &s) {
        let _ = writer.preserve_draft();
        return Err("Draft, conversation or device changed before write");
    }
    let receipt = writer.update_confirmed(1, &text);
    if let Err(e) = &receipt {
        let failure = [
            "焦点",
            "光标",
            "未确认",
            "进程",
            "DESKTOP_TASK",
            "定向输入",
            "无法安全追加",
            "不可用",
            "手动修改",
        ]
        .into_iter()
        .find(|tag| e.contains(tag))
        .unwrap_or("other");
        eprintln!("MINIMAX_LIVE write failed class={failure}");
    } else {
        eprintln!("MINIMAX_LIVE writer confirmed");
    }
    let released = writer.preserve_draft();
    let after = reader.inspect_task_draft();
    reader
        .preserve_draft()
        .map_err(|_| "Reader release failed")?;
    let after = after.map_err(|_| "MiniMax readback unavailable; do not retry automatically")?;
    if after["target"] != original["target"]
        || !after["text"]
            .as_str()
            .is_some_and(|t| t == expected || t.strip_suffix('\n') == Some(expected.as_str()))
    {
        eprintln!(
            "MINIMAX_LIVE changed={} same target={}",
            after["text"] != original["text"],
            after["target"] == original["target"]
        );
        return Err("Exact append not verified; do not retry automatically");
    }
    if receipt.is_err() || released.is_err() {
        return Err("Append verified but writer status uncertain");
    }
    eprintln!("MINIMAX_LIVE verified exactly one append, original preserved, no submit");
    Ok(())
}
