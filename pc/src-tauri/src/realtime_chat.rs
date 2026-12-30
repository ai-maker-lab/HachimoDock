/*
 * [Input] A board and appearance selection, a local persona document,
 *         global volume, profile updates, continuous 16 kHz PCM frames from the board's `audio/chunk` stream while a
 *         session is live, `realtime_chat` button events, and stop requests.
 * [Output] The realtime persona conversation loop: energy VAD → Doubao streaming ASR → persona LLM
 *          (streamed) → Doubao TTS sentences → paced `audio/play_*` playback on the board, plus
 *          `ui/conversation` HUD updates, `realtime-chat-state` events for the UI, and the
 *          native board-scoped persona resolution on hardware activation. AEC/VAD-capable boards stay listening during replies;
 *          candidate speech is checked by streaming ASR before barge-in cancels generation,
 *          TTS and queued playback. Empty/noise candidates leave the reply intact. Global gain applies once at the output boundary.
 * [Pos] Tauri-side orchestrator for 实时对话, with current-window Codex delegation,
 *       bounded session-local handoff history and isolated result announcements.
 * [Sync] Update `pc/.folder.md` and `pc/docs/realtime-chat.md`; wire changes also update `firmware/protocol.md`.
 */

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::doubao_tts::{scale_pcm16, DoubaoTtsClient};
use crate::persona_llm::{self, ChatTurn, SentenceSplitter};
use crate::usb_serial::{UsbConnectionStatus, UsbSerialManager};
use crate::voice_chat_settings;
use crate::realtime_chat_log as diagnostics;
use crate::volcengine_asr::{StreamingSpeechEvent, StreamingSpeechRecognizer};

#[path = "realtime_barge.rs"]
mod barge_policy;
#[path = "realtime_audio_ack.rs"]
mod audio_ack;
#[path = "realtime_chat/lan_audio.rs"]
pub(crate) mod lan_audio;
#[path = "realtime_chat/wifi.rs"]
mod wifi;

pub(crate) mod hardware;
pub(crate) mod native_persona;
mod opening;

pub const STATE_EVENT: &str = "realtime-chat-state";
pub const ACTION_ID: &str = "realtime_chat";

const FRAME_BYTES: usize = 640; // 20 ms @ 16 kHz mono s16le
const CAPTURE_JUMP_FRAMES: u64 = 50; // One second missing requires a second sequence number.
const PREROLL_FRAMES: usize = 30; // 600 ms, includes device VAD debounce and PC confirmation
const SPEECH_START_FRAMES: usize = 3; // 60 ms above threshold
const SPEECH_END_FRAMES: usize = 35; // 700 ms of silence
const MAX_UTTERANCE_MS: u64 = 15_000;
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const fn final_capture_limit(budget: Duration) -> usize {
    budget.as_millis() as usize / 20 + 128 // Incoming 20 ms frames plus one ingress burst.
}
const FINAL_CAPTURE_LIMIT: usize = final_capture_limit(crate::volcengine_asr::MAX_FINAL_WAIT);
const POST_SPEAK_GUARD: Duration = Duration::from_millis(250);
const PLAYBACK_LEAD_MS: u64 = 1200;
const PLAY_CHUNK_BYTES: usize = 3200; // 100 ms
const VAD_ABS_MIN: f32 = 380.0;
const VAD_NOISE_RATIO: f32 = 2.6;
// AEC can leave tiny speech-shaped residuals that WebRTC VAD labels as speech.
// This is a signal-quality floor, not a playback mute: near-end speech is still
// evaluated on every frame while the speaker is active.
const PROCESSED_VAD_ABS_MIN: f32 = 160.0;
const PROCESSED_SPEECH_START_FRAMES: usize = 8; // 160 ms; reject brief AEC onset transients
const BARGE_CONFIRM_TIMEOUT: Duration = Duration::from_secs(3);
const BARGE_CONFIRM_MAX_FRAMES: usize = 150; // bounded even when Windows delivers queued frames in a burst
const LISTENING_VAD_ABS_MIN: f32 = 96.0;
const LISTENING_SPEECH_START_FRAMES: usize = 5; // 100 ms; reject isolated low-energy hints
const ONSET_SOFT_GAPS: usize = 2;
const LISTENING_ONSET_MASK: u8 = (1 << (LISTENING_SPEECH_START_FRAMES + ONSET_SOFT_GAPS)) - 1;
const PREVIEW_MAX_SECONDS: u64 = 20;

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSpec {
    #[serde(skip_serializing_if = "crate::persona_tts::VoiceOverrides::is_empty")]
    pub(crate) tts_overrides: crate::persona_tts::VoiceOverrides,
    pub speaker: String,
    pub clone_speaker_id: String,
    pub speed: f32,
    pub volume: f32,
}

impl VoiceSpec {
    pub(crate) fn tts_config(&self) -> Result<crate::doubao_tts::DoubaoTtsConfig, String> {
        self.tts_overrides.config(&self.speaker, &self.clone_speaker_id, self.speed())
    }

    fn speed(&self) -> f32 {
        if self.speed.is_finite() && self.speed > 0.0 { self.speed } else { 1.0 }
    }
    fn volume(&self) -> f32 {
        if self.volume.is_finite() && self.volume > 0.0 { self.volume } else { voice_chat_settings::DEFAULT_REALTIME_VOLUME }
    }
}

// JS may still send the historical full payload. Only identity crosses this
// boundary now. The profile is resolved in Rust after the start guard.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeChatSelection {
    board_device_id: String,
    appearance_id: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeChatStartInput {
    pub board_device_id: String,
    pub appearance_id: String,
    pub display_name: String,
    pub system_prompt: String,
    #[serde(default)]
    pub greeting: String,
    #[serde(default)]
    pub voice: VoiceSpec,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonaVoicePreviewInput {
    pub text: String,
    #[serde(default)]
    pub voice: VoiceSpec,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RealtimeChatStatus {
    pub active: bool,
    pub state: String,
    pub session_id: String,
    pub board_device_id: String,
    pub appearance_id: String,
    pub display_name: String,
    pub transcript: String,
    pub reply: String,
    pub error: String,
    pub error_stage: Option<&'static str>,
    pub reason: String,
    pub started_at_ms: u64,
    pub turns: u32,
    pub search_state: String,
    pub search_error: String,
    pub search_provider: String,
    pub search_sources: Vec<crate::web_search::Source>,
    pub search_retrieved_at: String,
    pub device_stop_state: String,
}

fn model_error_stage(reason: &str, error: &str) -> Option<&'static str> {
    if error.is_empty() { return None; }
    if error.starts_with(crate::model_issue::ASR) { return Some("asr"); }
    if error.starts_with(crate::model_issue::TTS) { return Some("tts"); }
    if error.starts_with(crate::model_issue::LLM) { return Some("chat"); }
    match reason {
        "asr" | "asr_timeout" => Some("asr"),
        "tts" => Some("tts"),
        "llm" => Some("chat"),
        _ => None,
    }
}

fn clear_search(status: &mut RealtimeChatStatus) {
    status.search_state.clear();
    status.search_error.clear();
    status.search_provider.clear();
    status.search_sources.clear();
    status.search_retrieved_at.clear();
}

fn update_search(status: &mut RealtimeChatStatus, event: crate::web_search::Event) {
    match event {
        crate::web_search::Event::Started => { clear_search(status); status.search_state="searching".into(); },
        crate::web_search::Event::Finished(result) => {
            status.search_state = "completed".into();
            status.search_error.clear();
            status.search_provider = result.provider;
            status.search_sources = result.sources;
            status.search_retrieved_at = result.retrieved_at;
        },
        crate::web_search::Event::Failed(error) => {
            clear_search(status); status.search_state="failed".into(); status.search_error=error;
        },
    }
}

enum Input {
    Pcm(Vec<u8>, Option<bool>),
}

struct CaptureTransport {
    usb: UsbSerialManager,
    connection: String,
    boot: String,
}

struct Session {
    id: String,
    board_device_id: String,
    transport: Option<CaptureTransport>,
    wifi: Option<wifi::Link>,
    capture_stream: Mutex<Option<CaptureStream>>,
    audio_requests: Arc<Mutex<audio_ack::Requests>>,
    audio_egress: Mutex<()>,
    cancelled: AtomicBool,
    duplex: AtomicBool,
    capture_armed: AtomicBool,
    capture_ready: AtomicBool,
    stop_notify: tokio::sync::Notify,
    input: mpsc::Sender<Input>,
    status: Mutex<RealtimeChatStatus>,
    completed_playback: Mutex<String>,
    pending_persona: Mutex<Option<RealtimeChatStartInput>>,
    playback_volume: AtomicU32,
    corrupt_capture_streak: AtomicU32,
}

impl Session {
    fn playback_volume(&self) -> f32 {
        f32::from_bits(self.playback_volume.load(Ordering::Acquire))
    }

    fn set_playback_volume(&self, voice: &VoiceSpec) {
        self.playback_volume.store(voice.volume().to_bits(), Ordering::Release);
    }
}

// Apply once, at the last PC playback boundary, after frame assembly and pacing.
// Raw queued TTS can then use a newly saved gain, even during a long sentence.
fn playback_pcm(session: &Session, raw: &[u8]) -> (Vec<u8>, f32) {
    let gain = session.playback_volume();
    let mut pcm = raw.to_vec();
    scale_pcm16(&mut pcm, gain);
    (pcm, gain)
}

fn active_slot() -> &'static Mutex<Option<Arc<Session>>> {
    static SLOT: OnceLock<Mutex<Option<Arc<Session>>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

fn retire_stop_after_device_reboot(session: &Session, previous_boot: &str, current: &UsbConnectionStatus) -> bool {
    // A different connection on the same boot is not evidence of a stopped
    // microphone. Require this board's verified connection and new boot.
    if !current.connected || current.board_device_id != session.board_device_id
        || current.runtime != "esp-p4" || previous_boot.len() != 16
        || current.boot_id.len() != 16 || current.boot_id == previous_boot
        || !current.connection_id.parse::<u64>().is_ok_and(|id| id != 0)
        || !session.cancelled.load(Ordering::Acquire)
    {
        return false;
    }
    let Ok(mut status) = session.status.lock() else { return false; };
    if !status.active || status.state != "stop_unconfirmed" { return false; }
    status.active = false;
    status.state = "ended".into();
    status.device_stop_state = "device_reboot_verified".into();
    status.error.clear(); // Replug guidance no longer applies after verified recovery.
    true
}

// Never perform a blocking diagnostic exchange on the serial reader. Both
// the original and replacement connection use the same read-only proof.
fn observe_usb_idle(session: &Session, scope: &CaptureTransport, current: &UsbConnectionStatus,
    manual: bool) -> bool {
    let Ok(previous) = scope.connection.parse::<u64>() else { return false; };
    let Ok(generation) = current.connection_id.parse::<u64>() else { return false; };
    if previous == 0 || generation < previous || !current.connected || current.runtime != "esp-p4"
        || current.board_device_id != session.board_device_id || current.boot_id != scope.boot
        || current.boot_id.len() != 16 || !session.cancelled.load(Ordering::Acquire) {
        return false;
    }
    let epoch = {
        let Ok(mut requests) = session.audio_requests.lock() else { return false; };
        if generation == previous && !requests.probe_confirmed() { return false; }
        if requests.snapshot_idle(generation) { return true; }
        let Some(epoch) = requests.claim_snapshot(generation, manual) else { return false; };
        epoch
    };
    let requests = session.audio_requests.clone();
    let (usb, board, boot) = (scope.usb.clone(), session.board_device_id.clone(), scope.boot.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let idle = usb.realtime_audio_idle(&board, &boot, generation);
        if let Ok(mut state) = requests.lock() { state.finish_snapshot(epoch, idle); }
    });
    false
}

fn refresh_device_stop_metadata(session: &Session) {
    if !session.cancelled.load(Ordering::Acquire) { return; }
    if let Some(wifi) = &session.wifi {
        if wifi.stopped() {
            if let Ok(mut status) = session.status.lock() {
                status.active = false;
                status.state = "ended".into();
                status.device_stop_state = "wifi_idle_verified".into();
            }
        }
        return;
    }
    let confirmed = session.audio_requests.lock().is_ok_and(|r| r.stopped());
    if confirmed {
        if let Ok(mut status) = session.status.lock() {
            if status.active || status.device_stop_state == "user_dismissed_unconfirmed" {
                status.active = false;
                status.state = "ended".into();
                if status.error == "设备停止尚未确认。" { status.error.clear(); }
                status.device_stop_state = "acknowledged_idle_observed".into();
            }
        }
    } else if session.status.lock().is_ok_and(|s| s.active && s.state == "stop_unconfirmed") {
        if let Some(scope) = &session.transport {
            let current_usb = scope.usb.status();
            if retire_stop_after_device_reboot(session, &scope.boot, &current_usb) {
                diagnostics::record(&session.id, "device_reboot_recovered", json!({"ok": true}));
            } else if observe_usb_idle(session, scope, &current_usb, false) {
                if let Ok(mut status) = session.status.lock() {
                    if status.active && status.state == "stop_unconfirmed" {
                        status.active = false;
                        status.state = "ended".into();
                        status.device_stop_state = if current_usb.connection_id == scope.connection {
                            "acknowledged_idle_observed"
                        } else { "usb_reconnected_idle_verified" }.into();
                        if status.error.starts_with("设备停止尚未确认。") { status.error.clear(); }
                    }
                }
            }
        }
    }
}
fn active_session()->Option<Arc<Session>>{
    let session=active_slot().lock().ok().and_then(|slot|slot.clone())?;
    // A late exact stop ACK/status can resolve an earlier unknown without
    // another physical send. A verified reboot also ends this boot's ownership.
    refresh_device_stop_metadata(&session);
    let active=session.status.lock().map(|s|s.active).unwrap_or(false);
    active.then_some(session)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn status() -> RealtimeChatStatus {
    match active_slot().lock().ok().and_then(|slot| slot.clone()) {
        Some(session) => {refresh_device_stop_metadata(&session);session.status.lock().map(|s|s.clone()).unwrap_or_default()},
        None => RealtimeChatStatus::default(),
    }
}

fn publish(app: &AppHandle, session: &Session, update: impl FnOnce(&mut RealtimeChatStatus)) {
    let Ok(owner) = active_slot().lock() else { return; };
    if !owner.as_ref().is_some_and(|current| std::ptr::eq(current.as_ref(), session)) { return; }
    let snapshot = match session.status.lock() {
        Ok(mut status) => {
            let previous = status.state.clone();
            let mut next = status.clone();
            update(&mut next);
            if session.cancelled.load(Ordering::SeqCst) {
                let ended=!next.active&&next.state=="ended";
                let stopping=next.active&&matches!(next.state.as_str(),"stopping"|"stop_unconfirmed");
                if !ended&&!stopping { return; }
                if stopping && !status.active { return; }
                next.reason = status.reason.clone();
                next.error = status.error.clone();
            }
            next.error_stage = model_error_stage(&next.reason, &next.error);
            *status = next;
            if status.state != previous {
                diagnostics::record(&session.id, "state", json!({"state": status.state, "turn": status.turns}));
            }
            status.clone()
        }
        Err(_) => return,
    };
    drop(owner); // Never hold the lifecycle mutex across external event handlers.
    if !active_slot().lock().ok().is_some_and(|slot| slot.as_ref()
        .is_some_and(|current| std::ptr::eq(current.as_ref(), session))) { return; }
    let _ = app.emit(STATE_EVENT, &snapshot);
}

fn send_board(usb: &UsbSerialManager, board: &str, topic: &str, payload: Value) {
    let owned = active_session().filter(|s| s.board_device_id == board
        && payload["sessionId"].as_str().is_some_and(|id| id == s.id || id.starts_with(&format!("{}-", s.id))));
    let result = if let Some(session) = owned {
        send_session_board(usb, &session, topic, &payload)
    } else if payload["sessionId"].as_str().is_some_and(|id| id.starts_with("rtc-")) {
        return; // Retired realtime UI/playback callbacks cannot target a successor.
    } else { usb.send_to_board(board, topic, &payload) };
    if let Err(error) = result {
        eprintln!("[realtime-chat] send {topic} failed: {error}");
    }
}

fn transport_current(session: &Session) -> bool {
    if let Some(link) = &session.wifi { return link.current(); }
    session.transport.as_ref().is_none_or(|scope| {
        let status = scope.usb.status();
        status.connected && status.board_device_id == session.board_device_id
            && status.connection_id == scope.connection && status.boot_id == scope.boot
    })
}

fn send_bound_session_payload(usb:&UsbSerialManager,session:&Session,topic:&str,payload:&Value)->Result<(),String>{
    if let Some(scope)=&session.transport{
        if !active_slot().lock().ok().is_some_and(|slot|slot.as_ref().is_some_and(|s|std::ptr::eq(s.as_ref(),session))){
            return Err("实时对话轮次已结束，本次指令未发送".into());
        }
        if !transport_current(session){return Err("实时对话 USB 连接已变化，本次指令未发送".into());}
        let generation=scope.connection.parse::<u64>().map_err(|_|"实时对话连接身份无效")?;
        usb.send_approval_bound(&session.board_device_id,generation,topic,payload)
    }else{usb.send_to_board(&session.board_device_id,topic,payload)}
}

/// One synchronous session ordering point. The request-state guard is gone
/// before invoking the physical writer; RX ACKs never acquire audio_egress.
fn with_ordinary_audio_egress<T>(session:&Session,write:impl FnOnce()->Result<T,String>)->Result<T,String>{
    let _egress=session.audio_egress.lock().map_err(|_|"实时音频发送顺序不可用，未发送")?;
    let closing={session.audio_requests.lock().map_err(|_|"实时音频回执状态不可用")?.closing()};
    if session.cancelled.load(Ordering::SeqCst)||closing{return Err("实时对话已停止接收普通音频指令，未发送".into());}
    if (session.transport.is_some() || session.wifi.is_some())&&(!transport_current(session)
        ||!active_slot().lock().ok().is_some_and(|slot|slot.as_ref().is_some_and(|s|std::ptr::eq(s.as_ref(),session)))){
        return Err("实时对话所有者或连接已变化，未发送".into());
    }
    write()
}

fn send_session_board(usb:&UsbSerialManager,session:&Session,topic:&str,payload:&Value)->Result<(),String>{
    with_ordinary_audio_egress(session, || {
        if session.wifi.is_some() {
            return match topic {
                "ui/conversation" => wifi::Link::hud(session, payload),
                _ => Err("这条指令不属于 Wi-Fi 实时音频协议。".into()),
            };
        }
        send_usb_audio(usb, session, topic, payload.clone())
    })
}

fn send_usb_audio(usb: &UsbSerialManager, session: &Session, topic: &str, mut request: Value) -> Result<(), String> {
    if audio_ack::managed_topic(topic){
        let id=session.audio_requests.lock().map_err(|_|"实时音频回执状态不可用")?
            .issue(&session.id,topic,request["sessionId"].as_str().unwrap_or(""))?;
        request["requestId"]=json!(id);
    }
    send_bound_session_payload(usb,session,topic,&request)
}

#[derive(Clone, Copy)]
enum PlaybackFrame<'a> {
    Begin,
    Pcm { seq: u32, bytes: &'a [u8] },
    Subtitle { offset: u32, text: &'a str },
    End { bytes: u64 },
    Flush,
}

impl PlaybackFrame<'_> {
    fn usb_payload(self, turn: &str) -> (&'static str, Value) {
        match self {
            PlaybackFrame::Begin => ("audio/play_begin", json!({"sessionId":turn,"sampleRate":16000,"channels":1,"format":"pcm_s16le"})),
            PlaybackFrame::Pcm { seq, bytes } => ("audio/play_chunk", json!({"sessionId":turn,"seq":seq,"bytes":bytes.len(),"data":BASE64.encode(bytes)})),
            PlaybackFrame::Subtitle { offset, text } => ("audio/play_subtitle", json!({"sessionId":turn,"offsetBytes":offset,"text":text})),
            PlaybackFrame::End { bytes } => ("audio/play_end", json!({"sessionId":turn,"bytes":bytes})),
            PlaybackFrame::Flush => ("audio/play_flush", json!({"sessionId":turn})),
        }
    }
}

fn send_playback(usb: &UsbSerialManager, session: &Session, turn: &str, frame: PlaybackFrame<'_>) -> Result<(), String> {
    with_ordinary_audio_egress(session, || {
        if let Some(link) = &session.wifi {
            use lan_audio::Playback;
            return match frame {
                PlaybackFrame::Begin => link.playback(Playback::Begin, turn, &[]),
                PlaybackFrame::Pcm { bytes, .. } => link.playback(Playback::Pcm, turn, bytes),
                PlaybackFrame::Subtitle { offset, text } => link.subtitle(turn, offset, text),
                PlaybackFrame::End { .. } => link.playback(Playback::End, turn, &[]),
                PlaybackFrame::Flush => link.playback(Playback::Flush, turn, &[]),
            };
        }
        let (topic, payload) = frame.usb_payload(turn);
        send_usb_audio(usb, session, topic, payload)
    })
}

fn send_player_board(usb: &UsbSerialManager, session: &Session, turn: &str, frame: PlaybackFrame<'_>) {
    if send_playback(usb, session, turn, frame).is_err() {
        request_failure(session, "playback_write_failed", Some("设备音频传输失败，请检查设备连接后重试"));
    }
}

fn check_button_owner(board: &str, capture: Option<(&str, crate::VoiceSwitchBlock)>) -> Result<(), String> {
    if capture.is_some_and(|(owner, _)| owner == board) {
        return Err("按键语音正在录音、识别或写入草稿，请稍后再开始实时对话。".into());
    }
    Ok(())
}

fn require_idle_button_voice(board: &str) -> Result<(), String> {
    let capture = crate::incoming_voice_capture();
    check_button_owner(board, capture.as_ref().and_then(|context| {
        crate::current_voice_switch_block(context).map(|block| (context.board_device_id.as_str(), block))
    }))
}

async fn begin_capture(usb: &UsbSerialManager, session: &Arc<Session>, duplex: bool) -> Result<(), String> {
    // A key can be pressed while the provider initializes. Check before
    // arming so failed starts never issue a stop for a button recording.
    require_idle_button_voice(&session.board_device_id)?;
    session.capture_ready.store(false, Ordering::SeqCst);
    session.capture_armed.store(true, Ordering::SeqCst);
    if session.wifi.is_some() {
        wifi::Link::start(session)?;
    } else {
        send_session_board(usb, session, "audio/conversation",
            &json!({"enabled":true,"halfDuplex": !duplex,"sessionId":session.id}))?;
    }
    // Do not start the greeting speaker/reference clock until the DSP owner has
    // rebuilt its filters. Old firmware confirms through conversation status.
    let readiness_timeout = if session.wifi.is_some() { 10 } else { 3 };
    timeout(Duration::from_secs(readiness_timeout), async {
        loop {
            if session.cancelled.load(Ordering::SeqCst) {
                let error=session.status.lock().map(|s|s.error.clone()).unwrap_or_default();
                return Err(if error.is_empty() {"设备收音启动已停止".into()} else {error});
            }
            if session.capture_ready.load(Ordering::SeqCst) { return Ok(()); }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.map_err(|_| "设备收音启动超时，请重新进入；若持续出现，请更新固件并导出实时对话日志".to_string())?
}

fn capture_payload_matches(session: &Session, payload: &Value) -> bool {
    session.capture_armed.load(Ordering::SeqCst)
        && payload.get("boardDeviceId").and_then(Value::as_str)
            .map(|id| id == session.board_device_id).unwrap_or(true)
        && payload.get("conversationSessionId").and_then(Value::as_str)
            .map(|id| id == session.id).unwrap_or(session.transport.is_none())
}

fn aec_unavailable(session: &Session, topic: &str, payload: &Value) {
    let failure = diagnostics::aec::failure(topic, payload, diagnostics::aec::Context {
        board_id: &session.board_device_id, timeline_id: &session.id,
        duplex: session.duplex.load(Ordering::SeqCst),
        armed: session.capture_armed.load(Ordering::SeqCst),
        ready: session.capture_ready.load(Ordering::SeqCst),
    });
    diagnostics::record(&session.id, "aec_fallback", failure.metadata);
    let error = format!("设备音频保护已停止双向对话（{}）。请重新进入以恢复；若持续出现，请更新固件并导出实时对话日志", failure.detail);
    // Same fail-closed stop and same ingress predicates: no raw echo to ASR.
    request_failure(session, "aec_unavailable", Some(&error));
}

fn hud(usb: &UsbSerialManager, board: &str, session_id: &str, state: &str, name: &str, text: &str) {
    send_board(
        usb,
        board,
        "ui/conversation",
        json!({ "sessionId": session_id, "state": state, "name": name, "text": text }),
    );
}

fn user_caption(usb: &UsbSerialManager, board: &str, id: &str, name: &str, text: &str, final_text: bool) {
    send_board(usb, board, "ui/conversation", json!({"sessionId":id,"state":if final_text { "thinking" } else { "listening" },
        "name":name,"text":text,"role":"user","final":final_text}));
}

/// Called from the USB message dispatcher: consume `audio/*` topics while a session is live.
/// Returns true when the message belongs to realtime chat (so push-to-talk logic must skip it).
pub fn route_device_audio(topic: &str, payload: &Value) -> bool {
    if let Some(session) = active_session() {
        if payload.get("boardDeviceId").and_then(Value::as_str)
            .is_some_and(|id| id != session.board_device_id) { return false; }
    }
    if topic == "audio/diagnostic" {
        if payload.get("event").and_then(Value::as_str) == Some("playback_completed") {
            if let (Some(session), Some(id)) = (active_session(), payload.get("sessionId").and_then(Value::as_str)) {
                if id.starts_with(&format!("{}-", session.id)) {
                    if let Ok(mut completed) = session.completed_playback.lock() { *completed = id.to_owned(); }
                }
            }
        }
        let id = active_session().map(|s| s.id.clone()).unwrap_or_default();
        // Device metadata is allowlisted; never log the full audio payload.
        diagnostics::record(&id, "device", json!({"stage": payload.get("event"), "bytes": payload.get("bytes"),
            "bufferedMs": payload.get("bufferedMs"), "uptimeMs": payload.get("uptimeMs"), "seq":payload.get("seq"), "ok":payload.get("ok"), "firmware":payload.get("firmware"),
            "reason":diagnostics::aec::reported_reason(payload), "dspFrames":payload.get("dspFrames"), "dspLastUs":payload.get("dspLastUs"), "dspMaxUs":payload.get("dspMaxUs"),
            "dspAecUs":payload.get("dspAecUs"), "dspNsUs":payload.get("dspNsUs"), "dspVadUs":payload.get("dspVadUs"), "aecReferenceSamples":payload.get("aecReferenceSamples"),
            "internalFreeBytes":payload.get("internalFreeBytes"), "internalLargestBytes":payload.get("internalLargestBytes"),
            "captureTxLastUs":payload.get("captureTxLastUs"), "captureTxMaxUs":payload.get("captureTxMaxUs"), "captureStackMinBytes":payload.get("captureStackMinBytes")}));
        return true;
    }
    let Some(session) = active_session() else { return false };
    route_session_audio(&session, topic, payload)
}

fn skip_corrupt_capture_frame(session: &Session, reason: &'static str) {
    match session.corrupt_capture_streak.fetch_add(1, Ordering::Relaxed) {
        0 => diagnostics::record(&session.id, "capture_frame_skipped", json!({ "reason": reason })),
        2 => request_failure(session, "capture_frame_invalid",
            Some("设备连续收到损坏的音频帧，本轮对话已停止")),
        _ => {}
    }
}

// One USB recording belongs to one live conversation. An observed field is
// required on subsequent frames from that recording; older firmware that
// never emitted it can keep using the legacy format.
#[derive(Default)]
struct CaptureStream {
    id: String,
    next_seq: Option<u64>,
    pending_jump: Option<CaptureJump>,
    checked_bytes: bool,
    checked_checksum: bool,
    missing: u64,
    duplicates: u64,
}

struct CaptureJump {
    seq: u64,
    // Never retain microphone audio discarded during half-duplex playback.
    frame: Option<Input>,
}

enum CaptureDecision {
    Duplicate,
    Pending,
    Accepted { previous: Option<Input>, current: Input },
}

impl CaptureStream {
    fn decode(&mut self, payload: &Value, hint: Option<bool>, gated: bool) -> Result<CaptureDecision, &'static str> {
        use crate::usb_audio::{fnv1a64_update, FNV1A64_OFFSET};

        let seq = match payload.get("seq") {
            Some(n) => Some(
                n.as_u64()
                    .filter(|n| *n <= u32::MAX as u64)
                    .ok_or("frame_sequence")?,
            ),
            None if self.next_seq.is_some_and(|n| n > 0) || self.pending_jump.is_some() => return Err("frame_sequence"),
            None => None,
        };
        if let Some((seq, expected)) = seq.zip(self.next_seq) {
            if seq < expected || self.pending_jump.as_ref().is_some_and(|jump| jump.seq == seq) {
                self.duplicates = self.duplicates.saturating_add(1);
                return Ok(CaptureDecision::Duplicate);
            }
        }
        let bytes = payload.get("bytes");
        if (self.checked_bytes || bytes.is_some())
            && bytes.and_then(Value::as_u64) != Some(FRAME_BYTES as u64)
        {
            return Err("frame_length");
        }
        let data = payload["data"].as_str().ok_or("base64_decode")?;
        let pcm = BASE64.decode(data).map_err(|_| "base64_decode")?;
        if pcm.len() != FRAME_BYTES {
            return Err("frame_length");
        }
        let checksum = payload.get("checksum");
        if self.checked_checksum || checksum.is_some() {
            let hex = checksum.and_then(Value::as_str).ok_or("frame_checksum")?;
            if hex.len() != 16
                || !hex
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
                || u64::from_str_radix(hex, 16).ok() != Some(fnv1a64_update(FNV1A64_OFFSET, &pcm))
            {
                return Err("frame_checksum");
            }
        }
        // The checksum covers PCM, not seq. A single bad digit must not
        // turn all following frames into duplicates. Hold at most one frame
        // until a verified, consecutive successor confirms a large jump.
        let current = Input::Pcm(pcm, hint);
        let mut previous = None;
        if let Some(seq) = seq {
            let mut gap = seq - self.next_seq.unwrap_or(seq);
            let pending = self.pending_jump.take();
            if gap >= CAPTURE_JUMP_FRAMES {
                if let Some(jump) = pending.filter(|jump| jump.seq + 1 == seq) {
                    gap -= 1;
                    previous = jump.frame;
                } else {
                    self.pending_jump = Some(CaptureJump { seq, frame: (!gated).then_some(current) });
                    return Ok(CaptureDecision::Pending);
                }
            }
            self.missing += gap;
            self.next_seq = Some(seq + 1);
        }
        self.checked_bytes = bytes.is_some();
        self.checked_checksum = checksum.is_some();
        Ok(CaptureDecision::Accepted { previous, current })
    }
}

fn route_capture_chunk(session: &Session, payload: &Value) {
    let Ok(mut active) = session.capture_stream.lock() else {
        request_failure(
            session,
            "capture_frame_invalid",
            Some("设备录音状态不可用，本轮对话已停止"),
        );
        return;
    };
    let id = match payload.get("sessionId") {
        Some(Value::String(id)) if !id.is_empty() => id.as_str(),
        _ if session.transport.is_some() => {
            drop(active);
            request_failure(
                session,
                "capture_frame_invalid",
                Some("设备音频帧缺少录音身份，本轮对话已停止"),
            );
            return;
        }
        None if active.as_ref().is_none_or(|s| s.id.is_empty()) => "",
        _ => {
            drop(active);
            skip_corrupt_capture_frame(session, "capture_identity");
            return;
        }
    };
    if active.as_ref().is_some_and(|s| s.id != id) {
        return;
    }
    let processed = payload["aec"] == true && payload["vadSpeech"].is_boolean();
    let duplex = session.duplex.load(Ordering::SeqCst);
    if duplex && !processed {
        // Legacy firmware can still have pre-entry PTT frames queued.
        if !session.capture_ready.load(Ordering::SeqCst)
            && payload.get("conversationSessionId").is_none()
        {
            return;
        }
        drop(active);
        aec_unavailable(session, "audio/chunk", payload);
        return;
    }
    // The USB microphone keeps the same sequence through thinking, playback
    // and the echo guard. Validate frames even while ASR delivery is gated.
    let gated = !duplex
        && !session
            .status
            .lock()
            .map(|s| s.state == "listening")
            .unwrap_or(false);
    let hint = if duplex { payload["vadSpeech"].as_bool() } else { None };

    // Without a begin (e.g. takeover of a running capture), the first verified
    // packet establishes the identity and baseline. Never bind to a bad packet.
    let mut unbound = CaptureStream::default();
    let stream = active.as_mut().unwrap_or(&mut unbound);
    let before = stream.missing;
    let (previous, current) = match stream.decode(payload, hint, gated) {
        Ok(CaptureDecision::Accepted { previous, current }) => (previous, current),
        Ok(CaptureDecision::Pending) => return,
        Ok(CaptureDecision::Duplicate) => {
            let count = stream.duplicates;
            drop(active);
            if count.is_power_of_two() {
                diagnostics::record(&session.id, "capture_duplicate", json!({"count":count}));
            }
            return;
        }
        Err(reason) => {
            drop(active);
            skip_corrupt_capture_frame(session, reason);
            return;
        }
    };
    let gap = stream.missing - before;
    if active.is_none() {
        unbound.id = id.to_owned();
        *active = Some(unbound);
    }
    if processed && !gated {
        session.capture_ready.store(true, Ordering::SeqCst);
    }
    session.corrupt_capture_streak.store(0, Ordering::Relaxed);
    let sent = if gated {
        Ok(())
    } else {
        previous.into_iter().chain(std::iter::once(current))
            .try_for_each(|frame| session.input.try_send(frame))
    };
    drop(active);
    if gap > 0 {
        diagnostics::record(
            &session.id,
            "capture_sequence_gap",
            json!({"seq":payload["seq"],"count":gap}),
        );
    }
    if sent.is_err() {
        request_failure(
            session,
            "capture_overflow",
            Some("收音处理队列繁忙，请重新开始对话"),
        );
    }
}

fn route_session_audio(session: &Session, topic: &str, payload: &Value) -> bool {
    if session.wifi.is_some() { return false; } // Wi-Fi audio owns a separate authenticated socket.
    if let Some(scope) = &session.transport {
        if !transport_current(session) {
            request_failure(session, "capture_connection_changed", Some("设备连接已变化，实时对话已停止，请重新进入"));
            return false;
        }
        if topic.starts_with("audio/") || topic=="protocol/ack" {
            let incoming = &payload["_nativeUsbScope"];
            if !audio_ack::scope_matches((&session.board_device_id,&scope.connection,&scope.boot),
                (incoming["boardDeviceId"].as_str(),incoming["connectionId"].as_str(),incoming["bootId"].as_str(),incoming["runtime"].as_str())) { return false; }
        }
    }
    if payload.get("boardDeviceId").and_then(Value::as_str)
        .is_some_and(|id| id != session.board_device_id) { return false; }
    if topic == "protocol/ack" {
        let request_topic=payload["requestTopic"].as_str().unwrap_or("");
        // RTC never issues audio/control. Let notes/the actual owner consume
        // those ACKs; neither a foreign topic nor an unissued ID can stop RTC.
        if !audio_ack::managed_topic(request_topic)&&request_topic!="audio/query" { return false; }
        let invalid_session_metadata=["sessionId","conversationSessionId"].iter().any(|key|
            payload.get(*key).is_some_and(|value|!value.is_string()));
        // Establish actual issued ID/topic ownership before classifying bad
        // optional metadata. Foreign receipts cannot consume a pending ID;
        // a current malformed receipt is an invalid ACK, never a silent drop.
        let receipt=match session.audio_requests.lock(){
            Ok(mut requests)=>requests.accept(&session.id,request_topic,payload["requestId"].as_str().unwrap_or(""),
                if invalid_session_metadata{None}else{payload.get("sessionId").and_then(Value::as_str)},
                if invalid_session_metadata{None}else{payload.get("conversationSessionId").and_then(Value::as_str)}),
            Err(_)=>{request_failure(session,"audio_ack_state_unavailable",Some("音频回执状态不可用，已停止本轮对话"));return true;}
        };
        match receipt{
            audio_ack::Receipt::Unmatched|audio_ack::Receipt::Retired=>return true,
            audio_ack::Receipt::Terminal(kind)=>{
                if let Ok(mut requests)=session.audio_requests.lock(){
                    requests.terminal_receipt(kind,!invalid_session_metadata&&payload["ok"].is_boolean(),payload["ok"]==true);
                }
                return true;
            },
            audio_ack::Receipt::Probe=>{
                if let Ok(mut requests)=session.audio_requests.lock(){requests.probe_receipt(payload["requestId"].as_str().unwrap_or(""), !invalid_session_metadata&&payload["ok"].is_boolean(),payload["ok"]==true);}
                return true;
            },
            audio_ack::Receipt::Current=>{},
        }
        if session.cancelled.load(Ordering::SeqCst){return true;}
        if invalid_session_metadata {
            request_failure(session,"device_protocol_ack_invalid",Some("设备音频回执会话字段无效，已停止本轮对话"));
            return true;
        }
        if payload["ok"]==true { return true; }
        if !session.capture_armed.load(Ordering::SeqCst) { return true; }
        if !payload["ok"].is_boolean() {
            request_failure(session,"device_protocol_ack_invalid",Some("设备音频回执格式无效，已停止本轮对话"));
            return true;
        }
        let stage = match payload["requestTopic"].as_str().unwrap_or("") {
            "audio/play_chunk" => "audio_play_chunk", "audio/play_begin" => "audio_play_begin",
            "audio/play_end" => "audio_play_end", "audio/play_subtitle" => "audio_play_subtitle",
            "audio/conversation" => "audio_conversation", _ => "audio_other",
        };
        let reason = match payload["code"].as_str().unwrap_or("") {
            "audio_chunk_rejected" => "audio_chunk_rejected", "audio_chunk_invalid" => "audio_chunk_invalid",
            "audio_playback_failed" => "audio_playback_failed", "invalid_subtitle" => "invalid_subtitle",
            _ => "audio_command_rejected",
        };
        diagnostics::record(&session.id, "protocol_rejected", json!({"stage":stage,"reason":reason,"ok":false}));
        let error: String = if reason == "audio_chunk_rejected" || reason == "audio_chunk_invalid" {
                "设备未能接收音频数据，已停止播放；请提供实时对话日志排查 USB 传输".into()
            } else { "设备拒绝音频指令，请检查固件及设备音频状态".into() };
        request_failure(session, "device_protocol_error", Some(&error));
        return true;
    }
    if !topic.starts_with("audio/") { return false; }
    if session.cancelled.load(Ordering::SeqCst) {
        // Same admitted native scope was checked above. Only a post-ACK,
        // single-probe idle observation can confirm device quiescence.
        if topic=="audio/status"{
            let idle=["active","capturePending","conversation","playbackActive","streamActive"].iter().all(|k|payload[*k]==false)
                &&payload["conversationSessionId"].as_str().is_some_and(|id|id.is_empty()||id==session.id);
            if let Ok(mut requests)=session.audio_requests.lock() {
                requests.observe_status(payload["requestId"].as_str().unwrap_or(""),
                    payload["querySessionId"].as_str().unwrap_or(""), idle);
            }
        }
        return true;
    }
    // Ignore pre-entry PTT frames, previous capture timelines and stale status.
    // New firmware echoes the control session independently of capture sessionId.
    if payload.get("conversationSessionId").is_some_and(|id| id.as_str() != Some(session.id.as_str())) { return true; }
    // Firmware may stamp an old recording's terminal error with the current
    // conversation. Match the bound mic independently. Playback failures use
    // the conversation/turn ID and must still stop the live owner.
    let mut capture_terminal = false;
    if matches!(topic, "audio/end" | "audio/error") {
        if let Some(id) = payload["sessionId"].as_str().filter(|id| !id.is_empty()) {
            if let Ok(active) = session.capture_stream.lock() {
                if let Some(stream) = active.as_ref().filter(|s| !s.id.is_empty()) {
                    capture_terminal = stream.id == id;
                    if !capture_terminal && id != session.id
                        && !id.strip_prefix(&session.id).is_some_and(|tail| tail.starts_with('-'))
                    {
                        return true;
                    }
                }
            }
        }
    }
    if !capture_payload_matches(&session, payload) && !capture_terminal { return true; }
    if topic == "audio/begin" {
        if let Some(id) = payload["sessionId"].as_str().filter(|id| !id.is_empty()) {
            if let Ok(mut capture) = session.capture_stream.lock() {
                // Duplicated or delayed begin packets cannot rewind the sequence
                // or replace the owner of an already established recording.
                capture.get_or_insert_with(|| CaptureStream {
                    id: id.to_owned(), next_seq: Some(0), ..Default::default()
                });
            }
        }
        return true;
    }
    if topic == "audio/status" {
        if payload["conversation"] != true || payload["audioAecPreparing"] == true { return true; }
        if session.duplex.load(Ordering::SeqCst) && payload["audioAec"] == false {
            aec_unavailable(&session, topic, payload);
        } else if !session.duplex.load(Ordering::SeqCst) || payload["audioAec"] == true {
            session.capture_ready.store(true, Ordering::SeqCst);
        }
        return true;
    }
    if topic == "audio/chunk" {
        route_capture_chunk(session, payload);
        return true;
    }
    if topic == "audio/error" {
        request_failure(session, "device_audio_error", Some("设备报告音频错误，请检查设备连接后重试"));
        return true;
    }
    if topic == "audio/end" && capture_terminal {
        session.capture_ready.store(false, Ordering::SeqCst);
        request_failure(session, "device_capture_ended", Some("设备收音已结束，实时对话已停止；请重新进入"));
    }
    true
}

/// Called from the USB message dispatcher for `input/event`. Handles the `realtime_chat` action:
/// a live session stops; otherwise the UI is asked to start one for the current appearance.
pub(crate) const HOME_REQUIRED: &str = "请先返回设备的宠物主页，再启动实时对话。";

fn realtime_entry_context(payload: &Value) -> bool {
    payload["context"].as_str() == Some("main")
        && payload["handledLocally"] == false
        && payload.get("stopOnly").is_none_or(|flag| flag == false)
        && payload.get("stopSessionId").is_none()
}

// Check again after persona resolution, before preempting component audio.
// Legacy USB full diagnostics lack bootId. Only the connection-scoped USB
// receipt can use that fallback, with a second live identity check below.
fn require_pet_home(report: &Value, board: &str, boot: &str, usb: bool) -> Result<(), String> {
    if board.is_empty() || boot.len() != 16 || report["ok"] != true
        || report["boardDeviceId"].as_str() != Some(board)
        || !(report["bootId"].as_str() == Some(boot) || (usb && report.get("bootId").is_none()))
    {
        return Err("设备连接已变化，无法确认宠物主页。".into());
    }
    if report["runtime"]["screenPage"].as_str() != Some("main") {
        return Err(HOME_REQUIRED.into());
    }
    Ok(())
}

fn realtime_usb_input_matches(board: &str, connection: &str, boot: &str, payload: &Value) -> bool {
    let incoming = &payload["_nativeUsbScope"];
    !board.is_empty() && connection.parse::<u64>().is_ok_and(|id| id != 0)
        && boot.len() == 16
        && payload["boardDeviceId"].as_str() == Some(board)
        && audio_ack::scope_matches((board, connection, boot),
            (incoming["boardDeviceId"].as_str(), incoming["connectionId"].as_str(),
             incoming["bootId"].as_str(), incoming["runtime"].as_str()))
}

pub fn handle_input_event(app: &AppHandle, payload: &Value) -> bool {
    let realtime_action = payload["action"].as_str() == Some(ACTION_ID);
    if realtime_action { hardware::key_log("received"); }
    // Capture only once: an input for an ended session must not stop its successor.
    if let Some(session) = active_session() {
        if payload.get("boardDeviceId").and_then(Value::as_str) == Some(session.board_device_id.as_str()) {
            if realtime_action && payload["handledLocally"] == false
                && payload.get("stopSessionId").is_none_or(|id| id.as_str() == Some(session.id.as_str()))
                && session.transport.as_ref().is_some_and(|scope|
                transport_current(&session) && realtime_usb_input_matches(
                    &session.board_device_id, &scope.connection, &scope.boot, payload)) {
                let status=app.state::<UsbSerialManager>().status();
                if status.connected && realtime_usb_input_matches(
                    &status.board_device_id,&status.connection_id,&status.boot_id,payload)
                    && hardware::admit_key(&hardware::UsbOrigin::new(&status),payload,false).is_some() {
                    request_stop(&session, "key");
                }
            }
            return true; // No Agent/session navigation or submission while realtime owns this board.
        }
        return realtime_action; // A foreign board cannot toggle this session.
    }
    if !realtime_action {
        return false;
    }
    // Consume stale or component-local RTC events instead of forwarding to an Agent.
    if !realtime_entry_context(payload) {
        hardware::key_log("rejected_context");
        return true;
    }
    let status = app.state::<UsbSerialManager>().status();
    if !status.connected || !realtime_usb_input_matches(
        &status.board_device_id, &status.connection_id, &status.boot_id, payload) {
        hardware::key_log("rejected_origin");
        return true;
    }
    let origin=hardware::UsbOrigin::new(&status);
    // Serialize the last pending-key check and slot publication. If the
    // first key just crossed that boundary, cancel that exact owner instead.
    let Ok(slot) = active_slot().lock() else { return true; };
    if let Some(current) = slot.as_ref().filter(|s| s.status.lock().is_ok_and(|st| st.active)).cloned() {
        drop(slot);
        if current.board_device_id == status.board_device_id && current.transport.as_ref()
            .is_some_and(|scope| scope.connection == status.connection_id && scope.boot == status.boot_id)
            && hardware::admit_key(&origin, payload, false).is_some() {
            request_stop(&current, "key");
        }
        return true;
    }
    let admitted = hardware::admit_key(&origin, payload, true);
    drop(slot);
    if let Some(sequence) = admitted {
        hardware::usb_key(app, origin, sequence);
    }
    true
}

fn dismiss_unconfirmed(session: &Session, expected: &str) -> bool {
    if expected.is_empty() || expected != session.id || !session.cancelled.load(Ordering::Acquire) {
        return false;
    }
    let Ok(mut status) = session.status.lock() else { return false; };
    if !status.active || status.state != "stop_unconfirmed" { return false; }
    status.active = false;
    status.state = "ended".into();
    status.device_stop_state = "user_dismissed_unconfirmed".into();
    if status.error == "设备停止尚未确认。" { status.error.clear(); }
    true
}

// Starting on another transport or board cannot stand in for a stop
// receipt or the user's explicit local-only dismissal.
fn require_previous_stop(previous: &Session) -> Result<(), String> {
    if previous.cancelled.load(Ordering::Acquire) {
        if let Some(link) = &previous.wifi { link.observe_idle(); }
        refresh_device_stop_metadata(previous);
    }
    let status = previous.status.lock().map_err(|_| "无法核对上一轮实时对话状态")?;
    if !status.active { return Ok(()); }
    if status.state == "stop_unconfirmed" {
        return Err("上一轮对话的设备停止尚未确认，请重新检查或仅释放本地会话。".into());
    }
    Err("已有实时对话，请先结束后再开始".into())
}

fn recheck_stop(session: &Session) {
    if !session.cancelled.load(Ordering::Acquire)
        || !session.status.lock().is_ok_and(|s| s.active && s.state == "stop_unconfirmed") {
        return;
    }
    if let Some(link) = &session.wifi {
        link.observe_idle();
        return;
    }
    let Some(scope) = &session.transport else { return; };
    let current = scope.usb.status();
    if current.connection_id != scope.connection {
        observe_usb_idle(session, scope, &current, true);
        return;
    }
    let Some(id) = session.audio_requests.lock().ok().and_then(|mut requests| requests.recheck_idle()) else { return; };
    let ok = send_bound_session_payload(&scope.usb, session, "audio/query", &json!({"requestId":id, "sessionId":session.id})).is_ok();
    if let Ok(mut requests) = session.audio_requests.lock() {
        requests.mark_recheck(&id, ok);
    }
}

fn request_stop(session: &Session, reason: &str) {
    request_failure(session, reason, None);
}

fn request_failure(session: &Session, reason: &str, error: Option<&str>) {
    // Publish the first cause atomically with cancellation. Late protocol/end
    // errors cannot rewrite it; cancellation never waits for more PCM/Ready.
    let Ok(mut status) = session.status.lock() else {
        session.cancelled.store(true, Ordering::SeqCst);
        session.stop_notify.notify_one();
        return;
    };
    if session.cancelled.swap(true, Ordering::SeqCst) { return; }
    status.reason = reason.to_owned();
    // Earlier recoverable-round warnings are not a new user-stop failure.
    status.error = error.unwrap_or_default().to_owned();
    status.error_stage = model_error_stage(&status.reason, &status.error);
    drop(status);
    crate::smart_home::cancel_voice_session(&session.id);
    session.stop_notify.notify_one();
}

fn start_guard() -> &'static Mutex<()> {
    static START_GUARD: OnceLock<Mutex<()>> = OnceLock::new();
    START_GUARD.get_or_init(|| Mutex::new(()))
}

pub(crate) fn stop_wifi_bound(board: &str, boot: &str, session_id: &str) -> Result<RealtimeChatStatus, String> {
    let session = active_session().ok_or("Wi-Fi 对话已结束")?;
    if session.id != session_id || session.board_device_id != board || session.transport.is_some()
        || !session.wifi.as_ref().is_some_and(|link| link.boot_matches(boot)) {
        return Err("对话连接已变化，未停止其他会话".into());
    }
    request_stop(&session, "key");
    let result = session.status.lock().map(|s| s.clone()).map_err(|_| "对话状态不可用".into());
    result
}
pub(crate) fn start_wifi_bound(app: &AppHandle, input: RealtimeChatStartInput, target: crate::lan_agent::realtime::AudioTarget) -> Result<RealtimeChatStatus, String> {
    start_with_target(app, &input.board_device_id, &input.appearance_id, Some(target), None)
}
fn start_with_target(app: &AppHandle, requested_board: &str, appearance_id: &str,
    lan_target: Option<crate::lan_agent::realtime::AudioTarget>, usb_origin: Option<(&hardware::UsbOrigin, u32, Instant)>
) -> Result<RealtimeChatStatus, String> {
    let _update_permit = crate::desktop_update::begin_work()?;
    let _guard = start_guard().lock().map_err(|_| "实时对话启动锁异常")?;
    if usb_origin.is_some_and(|(origin, seq, end)| Instant::now() >= end || !hardware::pending(origin, seq)) {
        return Err(hardware::EXPIRED.into());
    }
    // Reload after the start barrier. A save racing a key admission cannot
    // restore stale instructions, credentials or an outdated voice.
    let mut input = native_persona::load(app, requested_board, appearance_id)?;
    let mut board = input.board_device_id.trim().to_string();
    if input.system_prompt.trim().is_empty() {
        return Err("这个形象还没有人设，先在画廊里点「人设与声音」设置".to_string());
    }
    let settings = voice_chat_settings::status()?;
    if !settings.llm_configured {
        return Err("[LLM] 对话大模型未配置，请在「API 配置」填写大模型 API Key".to_string());
    }
    if !settings.tts_configured {
        return Err("[TTS] 语音合成未配置，请在「API 配置」填写语音合成 API Key".to_string());
    }
    if !crate::volcengine_asr::settings_status()?.configured {
        return Err("[ASR] 语音识别未配置，请先在 API 配置填写 ASR Key".into());
    }
    let usb = app.state::<UsbSerialManager>().inner().clone();
    let usb_status = usb.status();
    if usb_origin.is_some_and(|(scope, seq, _)| !scope.current(&usb_status) || !hardware::pending(scope, seq)) {
        return Err("USB 会话已切换，未执行旧设备按键".into());
    }
    if let Some(ref target) = lan_target {
        if usb_status.connected
            && (usb_status.board_device_id.is_empty() || usb_status.board_device_id == target.board_id())
        {
            return Err("USB 已接管，未启动旧 Wi-Fi 按键请求".into());
        }
    }
    if let Some(previous) = active_session() {
        require_previous_stop(&previous)?;
    }
    if usb_status.connected && !board.is_empty() && usb_status.board_device_id != board {
        return Err("USB 已连接另一台设备，请从当前设备发起实时对话。".into());
    }
    let (transport, wifi, duplex) = if usb_status.connected {
        if board.is_empty() { board = usb_status.board_device_id.clone(); }
        if usb_status.connection_id.parse::<u64>().ok().filter(|id| *id != 0).is_none()
            || usb_status.boot_id.len() != 16 {
            return Err("设备连接身份尚未确认，请等待 USB 重新连接后进入对话".into());
        }
        let generation = usb_status.connection_id.parse().map_err(|_| "USB 连接已变化")?;
        let report = usb.realtime_page(&board, generation)?;
        if !hardware::UsbOrigin::new(&usb_status).current(&usb.status()) {
            return Err("USB 会话已切换，未启动实时对话".into());
        }
        require_pet_home(&report, &board, &usb_status.boot_id, true)?;
        let duplex = usb_status.capabilities["features"]["audioAecRecovery"] == true
            || ["audioAec","audioVad","audioFullDuplex"].iter().all(|key| usb_status.capabilities["features"][*key] == true);
        (Some(CaptureTransport { usb:usb.clone(), connection:usb_status.connection_id.clone(), boot:usb_status.boot_id.clone() }), None, duplex)
    } else {
        let target = match lan_target {
            Some(target) => {
                if target.board_id() != board { return Err("Wi-Fi 按键目标设备已变化".into()); }
                target.ensure_current_pair()?;
                target
            }
            None => crate::lan_agent::realtime::AudioTarget::find(&board).map_err(|error| {
                if usb.link_status().transport == "ble" {
                    "当前仅通过蓝牙连接，实时语音需要 USB 或 Wi-Fi 连接".to_string()
                } else {
                    error
                }
            })?,
        };
        board = target.board_id().to_owned();
        let (report, boot) = target.realtime_page()?;
        if crate::lan_agent::usb_preempts_board(&usb, Some(&board)) {
            return Err("USB 已接管，未启动 Wi-Fi 实时对话".into());
        }
        require_pet_home(&report, &board, boot, false)?;
        (None, Some(wifi::Link::new(target)), true)
    };
    // The page response and settings lookup consume the same key budget.
    // Do not preempt audio for a stale press or a replaced connection.
    if let Some((origin, sequence, deadline)) = usb_origin {
        if !hardware::pending(origin, sequence) || Instant::now() >= deadline { return Err(hardware::EXPIRED.into()); }
        if !origin.current(&usb.status()) { return Err("USB 会话已切换，未启动实时对话".into()); }
    }
    require_idle_button_voice(&board)?;
    let _audio_start = crate::usb_serial::component_install_audio::acquire_conversation(&board)?;
    crate::component_notes::stop_recording_all();
    crate::component_audio::stop(None);
    // The native global setting is authoritative; ignore legacy per-pet gain
    // and stale frontend snapshots, including on hardware-button entry.
    input.voice.volume = voice_chat_settings::realtime_volume()?;

    let (tx, rx) = mpsc::channel(128);
    let session_id = format!("rtc-{}", uuid::Uuid::new_v4());
    let session = Arc::new(Session {
        id: session_id.clone(),
        board_device_id: board.clone(),
        transport,
        wifi,
        capture_stream: Mutex::new(None),
        audio_egress: Mutex::new(()),
        audio_requests: Arc::new(Mutex::new(Default::default())),
        cancelled: AtomicBool::new(false),
        duplex: AtomicBool::new(duplex),
        capture_armed: AtomicBool::new(false),
        capture_ready: AtomicBool::new(false),
        stop_notify: tokio::sync::Notify::new(),
        input: tx,
        completed_playback: Mutex::new(String::new()),
        pending_persona: Mutex::new(None),
        playback_volume: AtomicU32::new(input.voice.volume().to_bits()), corrupt_capture_streak: AtomicU32::new(0),
        status: Mutex::new(RealtimeChatStatus {
            active: true,
            state: "preparing".to_string(),
            session_id: session_id.clone(),
            board_device_id: board.clone(),
            appearance_id: input.appearance_id.clone(),
            display_name: input.display_name.clone(),
            started_at_ms: now_ms(),
            ..RealtimeChatStatus::default()
        }),
    });
    {
        let mut slot = active_slot().lock().map_err(|_| "实时对话状态不可用")?;
        if usb_origin.is_some_and(|(origin, seq, end)| Instant::now() >= end || !hardware::pending(origin, seq)) {
            return Err(hardware::EXPIRED.into());
        }
        *slot = Some(session.clone());
    }
    let snapshot = session.status.lock().map(|s| s.clone()).unwrap_or_default();
    let _ = app.emit(STATE_EVENT, &snapshot);

    let app_clone = app.clone();
    tauri::async_runtime::spawn(async move {
        diagnostics::record(&session.id, "started", json!({"volume":session.playback_volume()}));
        tokio::select! {
            biased;
            _ = session.stop_notify.notified() => {
                let (reason, error) = session.status.lock().map(|s| (s.reason.clone(), s.error.clone())).unwrap_or_default();
                finish(&app_clone, &usb, &session, &reason, &error).await;
            }
            _ = async {
                while transport_current(&session) && !session.cancelled.load(Ordering::SeqCst) &&
                    !(session.wifi.is_some() && usb.status().connected) {
                    // Status snapshot only; no serial reader, probe or command.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            } => {
                let message = if session.wifi.is_some() && usb.status().connected {
                    "USB 已接入，已结束本次 Wi-Fi 对话。重新开始将使用 USB。"
                } else {
                    "设备连接已变化，实时对话已停止，请重新进入"
                };
                request_failure(&session, "capture_connection_changed", Some(message));
                finish(&app_clone, &usb, &session, "capture_connection_changed", "").await;
            }
            _ = run_session(app_clone.clone(), usb.clone(), session.clone(), input, rx) => {}
        }
    });
    Ok(snapshot)
}

// ---- energy VAD ---------------------------------------------------------------------------

struct Vad {
    noise: f32,
    processed_noise: f32,
    speech_run: usize,
    silence_run: usize,
    in_speech: bool,
    preroll: Vec<Vec<u8>>,
    speech_started: Option<Instant>,
    soft_gap: usize,
    listening_onset: u8,
    onset_context: Option<VadContext>,
    metrics: VadMetrics,
    diagnostic_session: String,
    reply_tail_until: Option<Instant>,
    session: Option<Arc<Session>>,
    previous_user: String,
    turn_started: Option<Instant>,
    awaiting_fresh_silence: bool,
    fresh_silence_run: usize,
}

#[derive(Default)]
struct VadMetrics {
    frames: usize,
    hints: usize,
    rejected: usize,
    peak: f32,
    starts: usize,
    reply_frames: usize,
}

#[derive(Default)]
struct AsrCaptureStats { frames: usize, peak: f32 }
impl AsrCaptureStats {
    fn observe(&mut self, frame: &[u8]) {
        self.frames += 1;
        self.peak = self.peak.max(Vad::rms(frame));
    }
    fn record(&self, session: &str, turn: u32) {
        diagnostics::record(session, "asr_audio_submitted", json!({"turn":turn,"frames":self.frames,
            "bytes":self.frames*FRAME_BYTES,"peakRms":self.peak.round()}));
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum VadContext { Listening, Reply }

enum VadStep {
    Idle,
    Start(Vec<Vec<u8>>),
    Speech,
    End,
}

impl Vad {
    fn new() -> Self {
        Self { noise: 200.0, processed_noise: 16.0, speech_run: 0, silence_run: 0, in_speech: false, preroll: Vec::new(), speech_started: None, soft_gap: 0, listening_onset: 0, onset_context: None, metrics: VadMetrics::default(), diagnostic_session: String::new(), reply_tail_until: None, session: None, previous_user: String::new(), turn_started: None, awaiting_fresh_silence:false, fresh_silence_run:0 }
    }

    fn rms(frame: &[u8]) -> f32 {
        let mut acc = 0f64;
        let mut n = 0usize;
        for pair in frame.chunks_exact(2) {
            let v = i16::from_le_bytes([pair[0], pair[1]]) as f64;
            acc += v * v;
            n += 1;
        }
        if n == 0 { 0.0 } else { (acc / n as f64).sqrt() as f32 }
    }

    #[cfg(test)]
    fn step(&mut self, frame: &[u8]) -> VadStep {
        self.step_with_hint(frame, None)
    }

    fn step_with_hint(&mut self, frame: &[u8], speech: Option<bool>) -> VadStep {
        self.step_in_context(frame, speech, VadContext::Reply)
    }

    fn step_in_context(&mut self, frame: &[u8], speech: Option<bool>, context: VadContext) -> VadStep {
        let context = if self.reply_tail_until.is_some_and(|until| Instant::now() < until) { VadContext::Reply } else { context };
        let level = Self::rms(frame);
        let floor = if matches!(context, VadContext::Listening) { LISTENING_VAD_ABS_MIN } else { PROCESSED_VAD_ABS_MIN };
        if !self.in_speech {
            // slow-tracking noise floor, only while nobody is talking
            self.noise = if level < self.noise { self.noise * 0.9 + level * 0.1 } else { self.noise * 0.995 + level * 0.005 };
        }
        let threshold = (self.noise * VAD_NOISE_RATIO).max(VAD_ABS_MIN);
        let voiced = match speech {
            Some(hint) => {
                if !self.in_speech && !hint {
                    self.processed_noise = if level < self.processed_noise {
                        self.processed_noise * 0.9 + level * 0.1
                    } else { self.processed_noise * 0.995 + level * 0.005 };
                }
                let credible = if self.in_speech {
                    (self.processed_noise * 1.4).max(LISTENING_VAD_ABS_MIN / 2.0)
                } else { (self.processed_noise * VAD_NOISE_RATIO).max(floor) };
                hint && level >= credible
            }
            None => level >= threshold,
        };
        self.metrics.frames += 1;
        self.metrics.reply_frames += usize::from(matches!(context, VadContext::Reply));
        self.metrics.hints += usize::from(speech == Some(true));
        self.metrics.rejected += usize::from(speech == Some(true) && !voiced);
        self.metrics.peak = self.metrics.peak.max(level);
        self.log_metrics();
        if self.awaiting_fresh_silence {
            // Lifecycle rearm only: use the existing voiced predicate and
            // existing silence duration, never a new acoustic threshold or
            // synthetic PCM. Continuous failed/provisional speech cannot
            // silently open another paid recognition request.
            self.fresh_silence_run = if voiced { 0 } else { self.fresh_silence_run.saturating_add(1) };
            if self.fresh_silence_run >= SPEECH_END_FRAMES { self.reset(); }
            return VadStep::Idle;
        }
        if !self.in_speech {
            // The effective context includes the speaker tail. Keep the
            // original PCM, but never borrow evidence across thresholds.
            if self.onset_context != Some(context) {
                self.onset_context = Some(context);
                self.speech_run = 0;
                self.soft_gap = 0;
                self.listening_onset = 0;
            }
            self.preroll.push(frame.to_vec());
            if self.preroll.len() > PREROLL_FRAMES {
                self.preroll.remove(0);
            }
            // A weak lead-in must not consume the next word's dip allowance.
            // Keep the last seven consecutive listening hints so a third dip
            // can discard an old gap without discarding newer credible frames.
            // Never carry this evidence across playback, tail or a false hint.
            self.listening_onset = if matches!(context, VadContext::Listening) && speech == Some(true) {
                ((self.listening_onset << 1) | u8::from(voiced)) & LISTENING_ONSET_MASK
            } else { 0 };
            if voiced {
                self.speech_run += 1;
                let start_frames = if speech.is_none() { SPEECH_START_FRAMES }
                    else if matches!(context, VadContext::Listening) { LISTENING_SPEECH_START_FRAMES }
                    else { PROCESSED_SPEECH_START_FRAMES };
                if self.speech_run >= start_frames || self.listening_onset.count_ones() as usize >= start_frames {
                    self.speech_run = self.speech_run.max(start_frames);
                    self.listening_onset = 0;
                    self.metrics.starts += 1;
                    self.in_speech = true;
                    self.silence_run = 0;
                    self.speech_started = Some(Instant::now());
                    let preroll = std::mem::take(&mut self.preroll);
                    return VadStep::Start(preroll);
                }
            } else {
                // Keep short, speech-labelled energy dips (consonants) without
                // counting them as evidence. A false device VAD immediately
                // breaks the run, preserving onset-echo rejection during playback.
                self.soft_gap += 1;
                if speech != Some(true) || self.soft_gap > ONSET_SOFT_GAPS {
                    self.speech_run = 0;
                    self.soft_gap = 0;
                }
            }
            return VadStep::Idle;
        }
        if voiced {
            self.silence_run = 0;
        } else {
            self.silence_run += 1;
        }
        let too_long = self
            .speech_started
            .map(|t| t.elapsed() >= Duration::from_millis(MAX_UTTERANCE_MS))
            .unwrap_or(false);
        if self.silence_run >= SPEECH_END_FRAMES || too_long {
            self.in_speech = false;
            self.speech_run = 0;
            self.soft_gap = 0;
            self.silence_run = 0;
            self.speech_started = None;
            return VadStep::End;
        }
        VadStep::Speech
    }

    fn reset(&mut self) {
        self.in_speech = false;
        self.speech_run = 0;
        self.soft_gap = 0;
        self.listening_onset = 0;
        self.onset_context = None;
        self.silence_run = 0;
        self.preroll.clear();
        self.speech_started = None;
        self.awaiting_fresh_silence = false;
        self.fresh_silence_run = 0;
    }

    fn await_new_utterance(&mut self) {
        self.reset();
        self.awaiting_fresh_silence = true;
    }

    fn log_metrics(&mut self) {
        if self.metrics.frames < 250 { return; }
        let m = std::mem::take(&mut self.metrics);
        if self.diagnostic_session.is_empty() { return; }
        diagnostics::record(&self.diagnostic_session, "vad_window", json!({"frames":m.frames,"hintFrames":m.hints,
            "rejectedFrames":m.rejected,"peakRms":m.peak.round(),"count":m.starts,"replyFrames":m.reply_frames}));
    }
}

// ---- board playback sender ------------------------------------------------------------------

enum PlayerCmd {
    Begin(String),
    Subtitle(String),
    Pcm(Vec<u8>, tokio::sync::OwnedSemaphorePermit),
    End(std_mpsc::Sender<()>),
    Flush,
}

type PlayerCommands = Arc<Mutex<VecDeque<(u64, PlayerCmd)>>>;
const PLAYER_CONTROL_LIMIT: usize = 32;

// The one-slot channel wakes the worker and reports sender disconnect. The
// deque lets Flush release stale PCM permits immediately, even during pacing.
struct PlayerReceiver {
    commands: PlayerCommands,
    wake: std_mpsc::Receiver<()>,
    pcm_budget: Arc<tokio::sync::Semaphore>,
}

impl PlayerReceiver {
    fn recv(&self) -> Result<(u64, PlayerCmd), ()> {
        loop {
            if let Some(next) = self.commands.lock().map_err(|_| ())?.pop_front() {
                return Ok(next);
            }
            self.wake.recv().map_err(|_| ())?;
        }
    }
}

impl Drop for PlayerReceiver {
    fn drop(&mut self) {
        self.pcm_budget.close();
        if let Ok(mut commands) = self.commands.lock() { commands.clear(); }
    }
}

#[derive(Clone)]
struct Player {
    wake: std_mpsc::SyncSender<()>,
    commands: PlayerCommands,
    pcm_budget: Arc<tokio::sync::Semaphore>,
    epoch: Arc<AtomicU64>,
    ack_requests:Arc<Mutex<audio_ack::Requests>>,
}
impl Player {
    fn channel(ack_requests: Arc<Mutex<audio_ack::Requests>>) -> (Self, PlayerReceiver) {
        let (tx, rx) = std_mpsc::sync_channel(1);
        let commands = Arc::new(Mutex::new(VecDeque::new()));
        let pcm_budget = Arc::new(tokio::sync::Semaphore::new(64000));
        let receiver = PlayerReceiver { commands: commands.clone(), wake: rx, pcm_budget: pcm_budget.clone() };
        (Self { wake: tx, commands, pcm_budget, epoch: Arc::new(AtomicU64::new(0)), ack_requests }, receiver)
    }

    async fn pcm(&self, epoch: u64, bytes: &[u8]) -> Result<(), String> {
        for chunk in bytes.chunks(8000) {
            self.pcm_chunk(epoch, chunk).await?;
        }
        Ok(())
    }

    // Move a callback's owned block directly into the queue. Larger responses
    // still acquire one bounded permit per slice before copying that slice.
    async fn pcm_chunk(&self, epoch: u64, chunk: impl AsRef<[u8]> + Into<Vec<u8>>) -> Result<(), String> {
        let len = chunk.as_ref().len();
        debug_assert!((1..=8000).contains(&len));
        let permit = self.pcm_budget.clone().acquire_many_owned(len.max(FRAME_BYTES) as u32).await
            .map_err(|_| "设备播放通道已关闭")?;
        if self.epoch.load(Ordering::SeqCst) != epoch { return Err("本轮播放已取消".into()); }
        self.enqueue(Some(epoch), PlayerCmd::Pcm(chunk.into(), permit)).map_err(|_| "设备播放通道已关闭".into())
    }

    fn send(&self, cmd: PlayerCmd) -> Result<(), ()> {
        self.enqueue(None, cmd)
    }

    fn enqueue(&self, expected: Option<u64>, cmd: PlayerCmd) -> Result<(), ()> {
        let mut commands = self.commands.lock().map_err(|_| ())?;
        let mut epoch = self.epoch.load(Ordering::SeqCst);
        if expected.is_some_and(|e| e != epoch) || self.pcm_budget.is_closed() { return Err(()); }
        if matches!(cmd, PlayerCmd::Flush) {
            self.ack_requests.lock().map_err(|_| ())?.playback(None).map_err(|_| ())?;
            epoch = self.epoch.fetch_add(1, Ordering::SeqCst) + 1;
            commands.clear();
        } else if !matches!(cmd, PlayerCmd::Pcm(..)) {
            // Leave two control slots for a turn boundary when subtitles back up.
            let limit = if matches!(cmd, PlayerCmd::Subtitle(_)) { PLAYER_CONTROL_LIMIT - 2 } else { PLAYER_CONTROL_LIMIT };
            if commands.iter().filter(|(_, c)| !matches!(c, PlayerCmd::Pcm(..))).count() >= limit { return Err(()); }
            if let PlayerCmd::Begin(id) = &cmd {
                self.ack_requests.lock().map_err(|_| ())?.playback(Some(id)).map_err(|_| ())?;
            }
        }
        commands.push_back((epoch, cmd));
        match self.wake.try_send(()) {
            Ok(()) | Err(std_mpsc::TrySendError::Full(())) => Ok(()),
            Err(std_mpsc::TrySendError::Disconnected(())) => { commands.clear(); Err(()) }
        }
    }
}

/// Dedicated thread: packs PCM into 100 ms `audio/play_chunk` frames and paces them so the board
/// never holds more than ~1.2 s of audio ahead of real time.
fn spawn_player(usb: UsbSerialManager, _board: String, session: Arc<Session>) -> Player {
    let subtitles = session.wifi.as_ref().map_or_else(
        || usb.status().capabilities.pointer("/features/conversationSubtitles").and_then(Value::as_bool) == Some(true),
        wifi::Link::timed_captions,
    );
    let await_device = session.wifi.is_some() || (subtitles && active_session().map(|s| s.id == session.id).unwrap_or(false));
    let playback_lead_ms = if session.wifi.is_some() { wifi::PLAYBACK_LEAD_MS } else { PLAYBACK_LEAD_MS };
    let (player, rx) = Player::channel(session.audio_requests.clone());
    let epoch = player.epoch.clone();
    thread::spawn(move || {
        #[cfg(target_os = "macos")]
        let _audio_activity = {
            let activity = crate::realtime_audio_macos::AudioActivity::begin_on_player_thread();
            diagnostics::record(&session.id, "playback_scheduling", json!({
                "platform":"macos", "activity":"latency_critical", "qos":"user_initiated",
                "qosApplied":activity.qos_error == 0, "qosError":activity.qos_error
            }));
            activity
        };
        let mut current_epoch = 0;
        let mut turn_id = String::new();
        let mut turn_number = 0u64;
        let mut pending: Vec<u8> = Vec::new();
        let mut seq: u32 = 0;
        let mut begin_at: Option<Instant> = None;
        let mut sent_bytes: u64 = 0;
        let flush_chunk = |usb: &UsbSerialManager, turn_id: &str, turn_number: u64, seq: &mut u32, chunk: &[u8], begin_at: &mut Option<Instant>, sent_bytes: &mut u64, expected: u64| {
            if chunk.is_empty() {
                return;
            }
            let started = *begin_at.get_or_insert_with(Instant::now);
            let lead_ms = (*sent_bytes * 1000 / 32_000) as i64 - started.elapsed().as_millis() as i64;
            let wait = Duration::from_millis(lead_ms.saturating_sub(playback_lead_ms as i64).max(0) as u64);
            let until = Instant::now() + wait;
            while Instant::now() < until && !session.cancelled.load(Ordering::SeqCst) && epoch.load(Ordering::SeqCst) == expected { thread::sleep(Duration::from_millis(10)); }
            if session.cancelled.load(Ordering::SeqCst) || epoch.load(Ordering::SeqCst) != expected { return; }
            let write_started = Instant::now();
            let (pcm, gain) = playback_pcm(&session, chunk);
            let result = send_playback(usb, &session, turn_id, PlaybackFrame::Pcm { seq: *seq, bytes: &pcm });
            let elapsed_ms = write_started.elapsed().as_millis();
            // Metadata only: no PCM, transcript, key, port or personal path.
            if *seq < 3 || *seq % 10 == 0 || elapsed_ms >= 80 || result.is_err() {
                diagnostics::record(&session.id, "playback_tx", json!({"seq":*seq,
                    "generation":expected,"turn":turn_number,"positionMs":*sent_bytes/32,"bytes":chunk.len(),"elapsedMs":elapsed_ms,"ok":result.is_ok(),"volume":gain,
                    "errorKind":result.as_ref().err().map(|error|diagnostics::error_kind(error))}));
            }
            if let Err(error) = result {
                eprintln!("[realtime-chat] device audio transport write failed: {error}");
                request_failure(&session, "playback_write_failed", Some("设备音频传输失败，请检查设备连接后重试"));
                return;
            }
            *seq += 1;
            *sent_bytes += chunk.len() as u64;
        };
        while let Ok((expected, cmd)) = rx.recv() {
            if session.cancelled.load(Ordering::SeqCst) { break; }
            if expected != epoch.load(Ordering::SeqCst) { continue; }
            if current_epoch != expected {
                pending.clear(); begin_at = None; sent_bytes = 0;
                if !turn_id.is_empty() {
                    send_player_board(&usb, &session, &turn_id, PlaybackFrame::Flush);
                    turn_id.clear();
                }
                current_epoch = expected;
            }
            match cmd {
                PlayerCmd::Begin(id) => {
                    if let Ok(mut completed) = session.completed_playback.lock() { completed.clear(); }
                    turn_id = id;
                    turn_number += 1;
                    pending.clear();
                    seq = 0;
                    begin_at = None;
                    sent_bytes = 0;
                    send_player_board(&usb, &session, &turn_id, PlaybackFrame::Begin);
                }
                PlayerCmd::Subtitle(text) => {
                    if subtitles {
                        let Ok(offset) = u32::try_from(sent_bytes + pending.len() as u64) else {
                            request_failure(&session, "playback_offset_overflow", None);
                            break;
                        };
                        send_player_board(&usb, &session, &turn_id, PlaybackFrame::Subtitle { offset, text: &text });
                        diagnostics::record(&session.id, "playback_caption", json!({"generation":expected,"turn":turn_number,"seq":seq,"bytes":offset,"positionMs":offset/32}));
                    } else {
                        // The Wi-Fi HUD and older USB peers use the conversation envelope.
                        let name = session.status.lock().map(|s| s.display_name.clone()).unwrap_or_default();
                        send_board(&usb, &session.board_device_id, "ui/conversation", json!({
                            "sessionId":session.id,"state":"speaking","name":name,"text":text,"final":true
                        }));
                    }
                }
                PlayerCmd::Pcm(bytes, _permit) => {
                    let mut rest = bytes.as_slice();
                    while !rest.is_empty() {
                        // Send the first complete 20 ms frame, then resume normal pacing.
                        // Wi-Fi pads a partial frame only at the end of a turn.
                        let target = if seq == 0 { FRAME_BYTES } else { PLAY_CHUNK_BYTES };
                        let n = rest.len().min(target - pending.len());
                        pending.extend_from_slice(&rest[..n]);
                        rest = &rest[n..];
                        if pending.len() == target {
                            flush_chunk(&usb, &turn_id, turn_number, &mut seq, &pending, &mut begin_at, &mut sent_bytes, expected);
                            pending.clear();
                            if session.cancelled.load(Ordering::SeqCst) || epoch.load(Ordering::SeqCst) != expected { break; }
                        }
                    }
                }
                PlayerCmd::End(done) => {
                    let chunk = std::mem::take(&mut pending);
                    flush_chunk(&usb, &turn_id, turn_number, &mut seq, &chunk, &mut begin_at, &mut sent_bytes, expected);
                    if session.cancelled.load(Ordering::SeqCst) || epoch.load(Ordering::SeqCst) != expected { continue; }
                    send_player_board(&usb, &session, &turn_id, PlaybackFrame::End { bytes: sent_bytes });
                    if let Some(started) = begin_at {
                        let total = Duration::from_millis(sent_bytes * 1000 / 32_000);
                        let elapsed = started.elapsed();
                        if total > elapsed {
                            let until = Instant::now() + total - elapsed;
                            while Instant::now() < until && !session.cancelled.load(Ordering::SeqCst) && epoch.load(Ordering::SeqCst) == expected { thread::sleep(Duration::from_millis(10)); }
                        }
                    }
                    if await_device && sent_bytes > 0 {
                        // Do not clear the spoken caption or resume ASR while buffered audio is still playing.
                        let deadline = Instant::now() + Duration::from_secs(5);
                        while !session.cancelled.load(Ordering::SeqCst)
                            && epoch.load(Ordering::SeqCst) == expected
                            && !session.completed_playback.lock().map(|id| *id == turn_id).unwrap_or(false) {
                            if Instant::now() >= deadline {
                                request_failure(&session, "playback_timeout", Some("设备播放完成确认超时，请检查设备连接"));
                                break;
                            }
                            thread::sleep(Duration::from_millis(10));
                        }
                    }
                    let _ = done.send(());
                    begin_at = None;
                    sent_bytes = 0;
                }
                PlayerCmd::Flush => {} // The epoch transition above owns the physical flush.
            }
        }
    });
    player
}

// ---- session loop ---------------------------------------------------------------------------

fn announce_listening(app: &AppHandle, usb: &UsbSerialManager, session: &Session, name: &str, started: Instant) {
    publish(app, session, |s| s.state = "listening".into());
    hud(usb, &session.board_device_id, &session.id, "listening", name, "");
    diagnostics::record(&session.id, "listening_ready", json!({"elapsedMs":started.elapsed().as_millis()}));
}

async fn run_session(
    app: AppHandle,
    usb: UsbSerialManager,
    session: Arc<Session>,
    mut input: RealtimeChatStartInput,
    mut rx: mpsc::Receiver<Input>,
) {
    let board = session.board_device_id.clone();
    let mut name = input.display_name.clone();
    let voice = input.voice.clone();
    let reason: String;
    let mut history: Vec<ChatTurn> = Vec::new();
    let mut desktop_conversation = crate::desktop_agent::Conversation::default();
    crate::smart_home::prepare_agent_capabilities();

    let llm_cfg = voice_chat_settings::llm_config().map_err(|e| crate::model_issue::local(crate::model_issue::LLM,e));
    let tts_cfg = voice.tts_config()
        .map_err(|e| crate::model_issue::local(crate::model_issue::TTS,e));
    let (llm_cfg, tts_cfg) = match (llm_cfg, tts_cfg) {
        (Ok(l), Ok(t)) => (l, t),
        (Err(error), _) | (_, Err(error)) => {
            finish(&app, &usb, &session, "config", &error).await;
            return;
        }
    };
    let mut tts = DoubaoTtsClient::new(tts_cfg);
    let player = spawn_player(usb.clone(), board.clone(), session.clone());
    let duplex = session.duplex.load(Ordering::SeqCst);
    let mut vad = Vad::new();
    vad.diagnostic_session = session.id.clone();
    vad.session = Some(session.clone());
    let mut pending_speech = None;
    let mut deferred_audio = VecDeque::new();
    diagnostics::record(&session.id, "audio_mode", json!({"state":if duplex {"full_duplex"} else {"half_duplex"}}));

    hud(&usb, &board, &session.id, "preparing", &name, "准备中");

    let greeting = input.greeting.trim();
    let mut first_turn = None;
    // A confirmed full-duplex session can listen before the remote greeting
    // returns. Never advertise listening before the board has acknowledged it.
    let listen_now = duplex || greeting.is_empty();
    let start_time = Instant::now();
    if listen_now {
        if let Err(error) = begin_capture(&usb, &session, duplex).await {
            finish(&app, &usb, &session, "audio", &error).await; return;
        }
        if !duplex { drain_pending(&mut rx); }
        announce_listening(&app, &usb, &session, &name, start_time);
    }
    if !greeting.is_empty() {
        if !duplex {
            publish(&app, &session, |s| { s.state = "synthesizing".into(); s.reply = greeting.into(); });
        }
        let key = opening::key(&board, &input.appearance_id, greeting, tts.config());
        let began = AtomicBool::new(false);
        let result = opening::listen(async {
            speak_with_cache(&mut tts, &player, greeting, &session.id, async {
                player.send(PlayerCmd::Begin(format!("{}-greeting", session.id))).map_err(|_| "设备播放队列不可用".to_string())
            }, || {
                began.store(true, Ordering::Release);
                publish(&app, &session, |s| { s.state = "speaking".into(); s.reply = greeting.into(); });
            }, Some(key)).await?;
            wait_playback(&player).await
        }, &began, &mut rx, &mut deferred_audio, &mut vad, duplex).await;
        match result {
            Ok(opening::Outcome::UserFirst(frames)) => {
                // The synthesis future has been dropped. No speaker command
                // was enqueued and no second request may replay this greeting.
                tts.interrupt();
                first_turn = Some(frames);
                diagnostics::record(&session.id, "greeting_skipped", json!({"elapsedMs":start_time.elapsed().as_millis()}));
            }
            Ok(opening::Outcome::Played(frames)) => {
                pending_speech = frames;
                if pending_speech.as_ref().is_some_and(|speech| !speech.reply_completed) {
                    let _ = player.send(PlayerCmd::Flush); tts.interrupt();
                }
                if !duplex {
                    if let Err(error) = begin_capture(&usb, &session, false).await {
                        finish(&app, &usb, &session, "audio", &error).await; return;
                    }
                    drain_pending(&mut rx);
                }
                if !listen_now {
                    announce_listening(&app, &usb, &session, &name, start_time);
                } else {
                    publish(&app, &session, |s| s.state = "listening".into());
                    hud(&usb, &board, &session.id, "listening", &name, "");
                }
            }
            Err(error) => {
                let stage = if error.starts_with("[TTS") { "tts" }
                    else if error.starts_with(ASR_USER_ACTION_PREFIX) { "asr" } else { "audio" };
                finish(&app, &usb, &session, stage, &error).await; return;
            }
        }
    }

    let mut recognizer: Option<StreamingSpeechRecognizer> = None;
    let mut capture_stats = AsrCaptureStats::default();
    // Each mailbox belongs to exactly one recognizer generation. Dropping a
    // failed round drops its mailbox; old worker callbacks never target a new one.
    let mut asr_rx: Option<(u64, mpsc::UnboundedReceiver<StreamingSpeechEvent>)> = None;
    let mut asr_generation = 0;
    let mut last_activity = Instant::now();
    let mut turns: u32 = 0;
    let mut latest_asr = String::new();
    let mut displayed_asr = String::new();
    let mut final_asr: Option<String> = None;
    let mut recognizer_terminal = false;
    let mut caption_sent_at = Instant::now();
    let mut desktop_progress = String::new();
    let mut asr_started_at = Instant::now();
    let mut asr_error: Option<(String, &'static str)> = None;
    let mut asr_timeouts: u32 = 0;

    'conversation: loop {
        if session.cancelled.load(Ordering::SeqCst) {
            reason = "cancelled".into();
            break;
        }
        if let Some((error, stage)) = asr_error.take() {
            diagnostics::record(&session.id, "asr_round_failed", json!({
                "generation":asr_generation,"stage":stage,"errorKind":asr_failure_cause(&error),
                "elapsedMs":asr_started_at.elapsed().as_millis(),"count":asr_timeouts
            }));
            if !recoverable_asr_error(&error) {
                finish(&app, &usb, &session, "asr", &error).await;
                return;
            }
            // Abandon this recognizer, including any late results. Do not replay
            // audio or send partial text to the model. USB capture/AEC stay live.
            recognizer.take(); asr_rx.take();
            reset_timed_out_asr(&mut vad, &mut latest_asr, &mut displayed_asr,
                &mut final_asr, &mut recognizer_terminal, &mut deferred_audio);
            // Discard already queued PCM as well as deferred frames. Recovery
            // only admits a fresh user utterance, never historical audio replay.
            drain_pending(&mut rx);
            asr_timeouts = asr_timeouts.saturating_add(1);
            last_activity = Instant::now();
            publish(&app, &session, |s| {
                s.state="listening".into(); s.transcript.clear();
                s.reason="asr_timeout".into();
                s.error=format!("{error}。仍在聆听，请再说一次。");
            });
            user_caption(&usb, &board, &session.id, &name, "", false);
            hud(&usb, &board, &session.id, "listening", &name, "识别中断，请再说一次");
            diagnostics::record(&session.id, "asr_recovered", json!({"generation":asr_generation,"reason":asr_failure_cause(&error), "count":asr_timeouts}));
        }
        if let Some(speech) = pending_speech.take() {
            asr_started_at = Instant::now();
            latest_asr = speech.text; displayed_asr.clear();
            recognizer_terminal = speech.terminal;
            final_asr = speech.terminal.then(|| latest_asr.clone());
            last_activity = Instant::now();
            capture_stats = speech.stats;
            asr_generation = speech.recognizer.generation();
            recognizer = Some(speech.recognizer); asr_rx = Some((asr_generation, speech.events));
            publish(&app, &session, |s| {s.state="listening".into(); s.transcript = latest_asr.clone(); s.error.clear(); s.reason.clear();});
            user_caption(&usb,&board,&session.id,&name,&latest_asr,false);
            diagnostics::record(&session.id,"asr_started",json!({"turn":turns+1,"reason":"confirmed_barge_in"}));
        }
        match apply_pending_persona(&session, &mut input, &mut tts, false).await {
            Ok(true) => {
                name = input.display_name.clone();
                publish(&app, &session, |s| s.display_name = name.clone());
                hud(&usb, &board, &session.id, "listening", &name, &latest_asr);
            }
            Ok(false) => {}
            Err(error) => { finish(&app, &usb, &session, "config", &error).await; return; }
        }
        if recognizer.is_none() && !vad.in_speech && vad.speech_run==0 && pending_speech.is_none() && deferred_audio.is_empty() {
            if let Some(message)=crate::desktop_agent::take_notification(&session.id,&board, desktop_conversation.selected_agent()) {
                diagnostics::record(&session.id,"desktop_receipt",json!({"stage":"playback_started", "chars":message.chars().count()}));
                desktop_conversation.push("desktop_receipt", &message);
                let notification_turn=format!("{}-desktop-{}",session.id,now_ms());
                publish(&app,&session,|s|{s.state="synthesizing".into();s.reply=message.clone();});
                let announcement=async {
                    player.send(PlayerCmd::Begin(notification_turn)).map_err(|_| "设备播放队列不可用")?;
                    speak_one_logged(&mut tts,&player,&message,&session.id, std::future::ready(Ok(())),
                        || speaking(&app, &session)).await?;
                    wait_playback(&player).await
                };
                match listen_with_verified_barge_in(announcement,&mut rx,&mut deferred_audio,&mut vad,duplex).await {
                    Ok(speech)=>{
                        diagnostics::record(&session.id,"desktop_receipt",json!({"stage":"playback_finished", "ok":speech.as_ref().is_none_or(|s|s.reply_completed), "reason":if speech.as_ref().is_some_and(|s|!s.reply_completed) {"interrupted"} else {"completed"}}));
                        if speech.as_ref().is_some_and(|s|!s.reply_completed) {let _=player.send(PlayerCmd::Flush);tts.interrupt();}
                        pending_speech=speech;
                    }
                    Err(error)=>{
                        if error.starts_with(ASR_USER_ACTION_PREFIX) { finish(&app,&usb,&session,"asr",&error).await; return; }
                        diagnostics::record(&session.id,"desktop_receipt",json!({"stage":"playback_finished", "ok":false, "errorKind":diagnostics::error_kind(&error)}));let _=player.send(PlayerCmd::Flush);publish(&app,&session,|s|s.error=error);
                    }
                }
                last_activity=Instant::now();desktop_progress.clear();
                publish(&app,&session,|s|s.state="listening".into());
                hud(&usb,&board,&session.id,"listening",&name,"");
                continue;
            }
            let progress=crate::desktop_agent::progress(&session.id,&board, desktop_conversation.selected_agent()).unwrap_or_default();
            if progress!=desktop_progress {
                hud(&usb,&board,&session.id,"listening",&name,&progress);
                desktop_progress=progress;
            }
        }
        if last_activity.elapsed() >= IDLE_TIMEOUT {
            reason = "idle".into();
            break;
        }
        if let Some((generation, events)) = asr_rx.as_mut() {
            while !recognizer_terminal {
                let event = match events.try_recv() {
                    Ok(event) => event,
                    Err(mpsc::error::TryRecvError::Empty) => break,
                    Err(mpsc::error::TryRecvError::Disconnected) => {
                        asr_error = Some(("云端 ASR 连接已关闭，未收到最终结果".into(), "worker_ended"));
                        continue 'conversation;
                    }
                };
                if !asr_generation_matches(asr_generation, *generation) { continue; }
                match event {
                    StreamingSpeechEvent::Partial { text, .. } => {
                        if !text.trim().is_empty() {
                            if latest_asr.is_empty() {
                                diagnostics::record(&session.id, "asr_first_partial", json!({"turn": turns + 1, "elapsedMs": asr_started_at.elapsed().as_millis()}));
                            }
                            latest_asr = text;
                        }
                    }
                    StreamingSpeechEvent::Final { text, .. } => {
                        if !text.trim().is_empty() { latest_asr = text; }
                        final_asr = Some(latest_asr.clone());
                        recognizer_terminal = true;
                        // First Final owns this mailbox. Never let a queued
                        // later Error/Partial replace it or reopen the stream.
                        break;
                    }
                    StreamingSpeechEvent::Error(error) => {
                        asr_error=Some((error,"stream"));
                        continue 'conversation;
                    }
                    StreamingSpeechEvent::Ready => {
                        diagnostics::record(&session.id,"asr_ready",json!({"turn":turns+1,"elapsedMs":asr_started_at.elapsed().as_millis()}));
                    }
                }
            }
            if latest_asr != displayed_asr && caption_sent_at.elapsed() >= Duration::from_millis(200) {
                user_caption(&usb, &board, &session.id, &name, &latest_asr, false);
                publish(&app, &session, |s| s.transcript = latest_asr.clone());
                displayed_asr = latest_asr.clone();
                caption_sent_at = Instant::now();
            }
        }
        // A terminal ASR packet closes its worker. Finalize immediately rather
        // than writing more PCM into a closed recognizer or waiting for USB input.
        // Terminal dispatch carries no PCM at all. The single empty control
        // step below is never pushed, counted as audio, padded or sent to ASR.
        let terminal_step = recognizer_terminal && recognizer.is_some();
        let next = if terminal_step || first_turn.is_some() {
            None
        } else if let Some(item) = deferred_audio.pop_front() { Some(item) } else { match timeout(Duration::from_millis(500), rx.recv()).await {
            Ok(Some(item)) => Some(item),
            Ok(None) => { reason = "closed".into(); break; }
            Err(_) => continue,
        }};
        let (pcm, speech) = match next { Some(Input::Pcm(pcm, speech)) => (pcm, speech), None => (Vec::new(), None) };
                for frame in pcm.chunks(FRAME_BYTES).chain((terminal_step || first_turn.is_some()).then_some(&[][..])) {
                    let step = if let Some(preroll) = first_turn.take() { VadStep::Start(preroll) }
                        else if terminal_step { vad.reset(); VadStep::End }
                        else { vad.step_in_context(frame, speech, VadContext::Listening) };
                    match step {
                        VadStep::Idle => {}
                        VadStep::Start(preroll) => {
                            asr_started_at = Instant::now();
                            latest_asr.clear();
                            displayed_asr.clear();
                            final_asr = None;
                            recognizer_terminal = false;
                            user_caption(&usb, &board, &session.id, &name, "", false);
                            last_activity = Instant::now();
                            let (tx, rx_events) = mpsc::unbounded_channel();
                            match StreamingSpeechRecognizer::start(move |event| { let _ = tx.send(event); }) {
                                Ok(rec) => {
                                    asr_generation = rec.generation();
                                    capture_stats = AsrCaptureStats::default();
                                    for f in preroll {
                                        if let Err(error) = rec.push_pcm(&f) {
                                            asr_error=Some((error,"preroll")); continue 'conversation;
                                        }
                                        capture_stats.observe(&f);
                                    }
                                    // The trigger frame is already part of preroll.
                                    recognizer = Some(rec);
                                    asr_rx = Some((asr_generation, rx_events));
                                    publish(&app, &session, |s| { s.state = "listening".into(); s.transcript.clear(); s.error.clear(); s.reason.clear(); });
                                    diagnostics::record(&session.id, "asr_started", json!({"turn": turns + 1}));
                                }
                                Err(error) => {
                                    asr_error=Some((error,"start")); continue 'conversation;
                                }
                            }
                        }
                        VadStep::Speech => {
                            if let Some(rec) = recognizer.as_ref() {
                                if let Err(error) = rec.push_pcm(frame) {
                                    asr_error=Some((error,"audio_push")); continue 'conversation;
                                }
                                capture_stats.observe(frame);
                            }
                        }
                        VadStep::End => {
                            let Some(rec) = recognizer.take() else { continue };
                            let Some((generation, mut events)) = asr_rx.take() else { continue };
                            if !asr_generation_matches(asr_generation, generation) { continue; }
                            let asr_finish_at = Instant::now();
                            if !recognizer_terminal {
                                if let Err(error) = rec.push_pcm(frame).and_then(|_| rec.finish()) {
                                    asr_error=Some((error,"finish")); continue 'conversation;
                                }
                                capture_stats.observe(frame);
                            }
                            recognizer_terminal = false;
                            capture_stats.record(&session.id, turns+1);
                            publish(&app, &session, |s| s.state = "thinking".into());
                            if latest_asr.is_empty() {
                                hud(&usb, &board, &session.id, "thinking", &name, "正在处理");
                            }
                            let final_result = match final_asr.take() {
                                Some(text) => Ok(text),
                                None => wait_for_asr_final(&rec, &mut events, latest_asr.clone(),
                                    &mut rx, &mut deferred_audio, duplex).await,
                            };
                            let text = match final_result {
                                Ok(text) => text,
                                Err(error) => {
                                    diagnostics::record(&session.id,"asr_final_wait_failed",json!({"turn":turns+1,"elapsedMs":asr_finish_at.elapsed().as_millis(),"errorKind":diagnostics::error_kind(&error),"ok":false}));
                                    asr_error=Some((error,"final_wait")); continue 'conversation;
                                }
                            };
                            drop(rec);
                            asr_timeouts = 0;
                            let text = text.trim().to_string();
                            if text.is_empty() {
                                diagnostics::record(&session.id, "asr_empty", json!({"turn":turns+1,"elapsedMs":asr_finish_at.elapsed().as_millis(),"reason":"no_transcript"}));
                                publish(&app, &session, |s| s.state = "listening".into());
                                // VAD can be triggered by environmental noise. No transcript is
                                // not proof the user spoke; keep listening without blaming them.
                                hud(&usb, &board, &session.id, "listening", &name, "");
                                continue;
                            }
                            if is_explicit_stop(&text) {
                                // Stop means stop speaking, not a new LLM request
                                // that starts another spoken acknowledgement.
                                diagnostics::record(&session.id,"voice_stop",json!({"turn":turns,"chars":1}));
                                vad.reset();
                                publish(&app, &session, |s| {s.state="listening".into(); s.transcript=text.clone();});
                                hud(&usb, &board, &session.id, "listening", &name, "");
                                continue;
                            }
                            turns += 1;
                            // A renderer can disappear between saving a profile and sending
                            // its update notification. Recheck at the next turn, not per frame.
                            let owner=session.clone();
                            let profile_app=app.clone();
                            let id=input.appearance_id.clone();
                            let reload=tauri::async_runtime::spawn_blocking(move||{
                                let _guard=start_guard().lock().map_err(|_|"实时对话启动锁异常")?;
                                let next=native_persona::load(&profile_app,&owner.board_device_id,&id)?;
                                queue_persona_update(&owner,next)
                            }).await.unwrap_or_else(|_|Err("无法读取人设".into()));
                            if let Err(error)=reload {
                                finish(&app,&usb,&session,"config",&error).await;
                                return;
                            }
                            if let Err(error) = apply_pending_persona(&session, &mut input, &mut tts, true).await {
                                finish(&app, &usb, &session, "config", &error).await; return;
                            }
                            name = input.display_name.clone();
                            publish(&app, &session, |s| s.display_name = name.clone());
                            let user_text = text.clone();
                            user_caption(&usb, &board, &session.id, &name, &user_text, true);
                            publish(&app, &session, |s| { s.transcript = user_text.clone(); s.turns = turns; });
                            diagnostics::record(&session.id, "asr_final", json!({"turn":turns,"chars":user_text.chars().count(),"elapsedMs":asr_finish_at.elapsed().as_millis()}));
                            vad.reset();
                            vad.previous_user = user_text.clone();
                            vad.turn_started = Some(Instant::now());
                            match listen_with_verified_barge_in(answer_turn(&app, &session, &llm_cfg, &input.system_prompt, &mut history, &mut desktop_conversation, &user_text, &mut tts, &player), &mut rx, &mut deferred_audio, &mut vad, duplex).await {
                                Ok(Some(speech)) => {
                                    if !speech.reply_completed {
                                        // The reply future is now dropped: aborts LLM and TTS callbacks.
                                        publish(&app, &session, clear_search);
                                        let _ = player.send(PlayerCmd::Flush);
                                        tts.interrupt();
                                        crate::smart_home::cancel_voice_session(&session.id);
                                        diagnostics::record(&session.id,"barge_in",json!({"turn":turns,"bytes":speech.stats.frames*FRAME_BYTES,"reason":"asr_confirmed"}));
                                        let partial=session.status.lock().map(|s|s.reply.clone()).unwrap_or_default();
                                        remember_interrupted_reply(&mut history,&mut desktop_conversation,&user_text,&partial);
                                    }
                                    pending_speech = Some(speech);
                                }
                                Ok(None) => {}
                                Err(error) => {
                                    if error.starts_with(ASR_USER_ACTION_PREFIX) {
                                        finish(&app, &usb, &session, "asr", &error).await; return;
                                    }
                                    diagnostics::record(&session.id, "turn_failed", json!({"errorKind":diagnostics::error_kind(&error)}));
                                    crate::smart_home::clear_voice_pending(&session.id).await;
                                    let _ = player.send(PlayerCmd::Flush);
                                    publish(&app, &session, |s| s.error = error.clone());
                                    hud(&usb, &board, &session.id, "listening", &name, "刚才没说成，请再说一遍");
                                }
                            }
                            if pending_speech.is_none() && crate::music_player::take_voice_handoff() {
                                reason = "music_playback".into();
                                break 'conversation;
                            }
                            if !duplex {
                                tokio::time::sleep(POST_SPEAK_GUARD).await;
                                drain_pending(&mut rx);
                                vad.reset();
                            }
                            last_activity = Instant::now();
                            publish(&app, &session, |s| { s.state = "listening".into(); if s.search_state=="searching" {clear_search(s);} });
                            hud(&usb, &board, &session.id, "listening", &name, "");
                        }
                    }
                }
    }
    if let Some(rec) = recognizer.take() { rec.cancel(); }
    let _ = player.send(PlayerCmd::Flush);
    finish(&app, &usb, &session, &reason, "").await;
}

/// Streaming ASR is speculative until it yields at least two meaningful characters
/// or the explicit single-character stop command “停”.
/// The same recognizer is then handed to the conversation loop, preserving the
/// first syllables without replaying PCM or opening a second cloud request.
struct VerifiedSpeech {
    recognizer: StreamingSpeechRecognizer,
    events: mpsc::UnboundedReceiver<StreamingSpeechEvent>,
    stats: AsrCaptureStats,
    text: String,
    reply_completed: bool,
    terminal: bool,
}

fn is_explicit_stop(text: &str) -> bool {
    let mut chars = text.chars().filter(|ch| ch.is_alphanumeric());
    chars.next() == Some('停') && chars.next().is_none()
}

fn has_barge_in_text(text: &str) -> bool {
    let mut chars = text.chars().filter(|ch| ch.is_alphanumeric());
    match (chars.next(), chars.next()) {
        (Some('停'), None) | (Some(_), Some(_)) => true,
        _ => false,
    }
}

fn start_barge_probe(frames: Vec<Vec<u8>>) -> Result<VerifiedSpeech, String> {
    let (tx, events) = mpsc::unbounded_channel();
    let recognizer = StreamingSpeechRecognizer::start(move |event| { let _ = tx.send(event); })?;
    let mut stats = AsrCaptureStats::default();
    for frame in frames {
        recognizer.push_pcm(&frame)?;
        stats.observe(&frame);
    }
    Ok(VerifiedSpeech { recognizer, events, stats, text: String::new(), reply_completed: false, terminal: false })
}

async fn listen_with_verified_barge_in<F>(reply: F, rx: &mut mpsc::Receiver<Input>, deferred: &mut VecDeque<Input>, vad: &mut Vad, duplex: bool)
    -> Result<Option<VerifiedSpeech>, String>
where F: std::future::Future<Output=Result<(), String>> {
    verify_barge_in_with(reply, rx, deferred, vad, duplex, start_barge_probe).await
}

async fn verify_barge_in_with<F, S>(reply: F, rx: &mut mpsc::Receiver<Input>, deferred: &mut VecDeque<Input>, vad: &mut Vad, duplex: bool, mut start: S)
    -> Result<Option<VerifiedSpeech>, String>
where F: std::future::Future<Output=Result<(), String>>,
      S: FnMut(Vec<Vec<u8>>) -> Result<VerifiedSpeech, String> {
    if !duplex { reply.await?; return Ok(None); }
    tokio::pin!(reply);
    loop {
        // Borrow, don't drop the reply future when VAD finds a candidate. Until
        // ASR confirms it, synthesis, queued PCM and the current sentence survive.
        let Some(frames) = listen_during_reply(reply.as_mut(), rx, deferred, vad, true).await? else { return Ok(None); };
        let candidate_phase=vad.session.as_ref().and_then(|s|s.status.lock().ok().map(|s|s.state.clone())).unwrap_or_else(||"thinking".into());
        // Capture provenance now: cloud ASR may return seconds later. Measuring
        // the tail window when the result arrives loses protection against the
        // just-finished utterance and can cancel its pending todo write.
        let previous_user = if barge_policy::protect_previous_tail(vad.turn_started.map(|t| t.elapsed())) {
            vad.previous_user.clone()
        } else { String::new() };
        diagnostics::record(&vad.diagnostic_session, "barge_candidate", json!({"frames":frames.len(),"bufferedMs":deferred.len()*20,"state":candidate_phase}));
        let mut probe = match start(frames) {
            Ok(probe) => probe,
            Err(error) => {
                if asr_failure_cause(&error) == "configuration" { return Err(asr_user_action_error(&error)); }
                diagnostics::record(&vad.diagnostic_session,"barge_rejected",json!({"reason":"asr_start_failed","errorKind":diagnostics::error_kind(&error)}));
                vad.await_new_utterance();
                continue;
            }
        };
        let started = Instant::now();
        let deadline = tokio::time::sleep(BARGE_CONFIRM_TIMEOUT);
        tokio::pin!(deadline);
        let mut added_frames = 0;
        let mut voiced_frames = vad.speech_run;
        let mut confirmation = barge_policy::Confirmation::default();
        let mut input_finished = false;
        // A slow preceding upload may have retained more audio than a short
        // confirmation window. Keep that backlog and bound fresh arrivals too.
        let max_new = BARGE_CONFIRM_MAX_FRAMES + 128;
        let capture_limit = deferred.len().min(FINAL_CAPTURE_LIMIT) + max_new;
        let mut rejection = "no_transcript";
        loop {
            // Poll ASR and the reply even when Windows has delivered a burst of
            // retained frames. A backlog must not starve confirmation or playback.
            tokio::select! {
                biased;
                _ = &mut deadline => { rejection = "confirmation_timeout"; break; }
                event = probe.events.recv() => match event {
                    Some(event @ (StreamingSpeechEvent::Partial { .. } | StreamingSpeechEvent::Final { .. })) => {
                        let (text, terminal, confidence) = match event {
                            StreamingSpeechEvent::Partial {text,confidence,..} => (text,false,confidence),
                            StreamingSpeechEvent::Final {text,confidence,..} => (text,true,confidence),
                            _ => unreachable!(),
                        };
                        // Terminal empty/single-character candidates cannot improve.
                        // Reject now instead of leaving a completed stream polling.
                        if terminal && !has_barge_in_text(&text) { break; }
                        if !has_barge_in_text(&text) { continue; }
                        if input_finished && !terminal { continue; }
                        let (phase, reply_text) = vad.session.as_ref().and_then(|s| s.status.lock().ok().map(|s| (s.state.clone(),s.reply.clone())))
                            .unwrap_or_else(|| ("thinking".into(),String::new()));
                        if !confirmation.accept(&text, terminal, confidence, started.elapsed(), voiced_frames, &phase, &reply_text, &previous_user) {
                            if terminal { rejection="unverified_speech"; break; }
                            continue;
                        }
                        probe.text = text;
                        probe.terminal = terminal;
                        // The candidate may have ended while waiting for cloud ASR.
                        // Continue with the SAME stream; ordinary silence detection
                        // sends its final marker once, without losing later speech.
                        vad.in_speech = true;
                        vad.silence_run = 0;
                        vad.speech_started.get_or_insert_with(Instant::now);
                        diagnostics::record(&vad.diagnostic_session,"barge_confirmed",json!({"chars":probe.text.chars().filter(|ch|ch.is_alphanumeric()).count(),"elapsedMs":started.elapsed().as_millis(),"frames":probe.stats.frames,"state":phase,"reason":if terminal {"final_transcript"} else if is_explicit_stop(&probe.text) {"explicit_stop"} else {"stable_transcript"}}));
                        return Ok(Some(probe));
                    }
                    Some(StreamingSpeechEvent::Error(error)) => {
                        if asr_failure_cause(&error) == "configuration" { return Err(asr_user_action_error(&error)); }
                        diagnostics::record(&vad.diagnostic_session,"barge_probe_error",json!({"errorKind":diagnostics::error_kind(&error)}));
                        rejection = "asr_error"; break;
                    }
                    Some(StreamingSpeechEvent::Ready) => {},
                    None => break,
                },
                result = &mut reply, if !probe.reply_completed => {
                    result?;
                    probe.reply_completed = true;
                    vad.reply_tail_until = Some(Instant::now() + POST_SPEAK_GUARD);
                }
                incoming = async { if !input_finished && !deferred.is_empty() { deferred.pop_front() } else { rx.recv().await } } => {
                    let Some(Input::Pcm(pcm, speech)) = incoming else { return Err("设备收音通道关闭".into()); };
                    if speech.is_none() || pcm.len() != FRAME_BYTES { return Err("设备 AEC/VAD 音频帧无效".into()); }
                    if input_finished {
                        if deferred.len() >= capture_limit { return Err("收音缓冲已满".into()); }
                        deferred.push_back(Input::Pcm(pcm,speech));
                        continue;
                    }
                    if let Err(error) = probe.recognizer.push_pcm(&pcm) {
                        if asr_failure_cause(&error) == "configuration" { return Err(asr_user_action_error(&error)); }
                        diagnostics::record(&vad.diagnostic_session,"barge_probe_error",json!({"errorKind":diagnostics::error_kind(&error)}));
                        rejection = "asr_error"; break;
                    }
                    probe.stats.observe(&pcm);
                    added_frames += 1;
                    if speech == Some(true) && Vad::rms(&pcm) >= PROCESSED_VAD_ABS_MIN { voiced_frames += 1; }
                    // Keep feeding silence to streaming ASR; an empty VAD end is
                    // never itself permission to cancel the reply.
                    if matches!(vad.step_with_hint(&pcm, speech),VadStep::End) || added_frames >= BARGE_CONFIRM_MAX_FRAMES {
                        if let Err(error) = probe.recognizer.finish() {
                            if asr_failure_cause(&error) == "configuration" { return Err(asr_user_action_error(&error)); }
                            rejection="asr_error"; break;
                        }
                        input_finished=true;
                    }
                }
            }
        }
        diagnostics::record(&vad.diagnostic_session,"barge_rejected",json!({"reason":rejection,"elapsedMs":started.elapsed().as_millis(),"frames":probe.stats.frames}));
        probe.recognizer.cancel();
        vad.await_new_utterance();
        if probe.reply_completed { return Ok(None); }
    }
}

/// Capture remains polled while the reply is thinking, synthesizing or playing.
/// Only AEC/VAD-tagged device PCM enables this branch. The verification wrapper
/// borrows `reply` here, so finding a candidate does not cancel playback.
async fn listen_during_reply<F>(reply: F, rx: &mut mpsc::Receiver<Input>, deferred: &mut VecDeque<Input>, vad: &mut Vad, duplex: bool)
    -> Result<Option<Vec<Vec<u8>>>, String>
where F: std::future::Future<Output=Result<(), String>> {
    if !duplex {reply.await?; return Ok(None);}
    tokio::pin!(reply);
    loop {
        // Process audio retained during the ASR final wait before starting a
        // reply. Any resumed speech can cancel the reply without losing its tail.
        let incoming = if let Some(input) = deferred.pop_front() { Some(input) } else { tokio::select! {
            result = &mut reply => {
                // Continue listening, but retain playback-level echo rejection
                // for the brief acoustic/DMA tail. Never discard these frames.
                vad.reply_tail_until = Some(Instant::now() + POST_SPEAK_GUARD);
                result?; return Ok(None);
            }
            incoming = rx.recv() => incoming,
        }};
        let Some(Input::Pcm(pcm, speech)) = incoming else {return Err("设备收音通道关闭".into());};
        if speech.is_none() {return Err("设备 AEC/VAD 不可用，请重新进入对话".into());}
        for frame in pcm.chunks(FRAME_BYTES) {
            if let VadStep::Start(preroll) = vad.step_with_hint(frame, speech) {return Ok(Some(preroll));}
        }
    }
}

/// A buffered ASR upload can take up to a minute; the live ingress queue only
/// holds 2.56 seconds. Keep draining it without discarding a user's next words.
/// The bounded backlog is replayed through the same VAD before any new reply.
async fn await_with_capture<F, T>(result: F, rx: &mut mpsc::Receiver<Input>, deferred: &mut VecDeque<Input>, duplex: bool, limit: usize) -> Result<T, String>
where F: std::future::Future<Output=Result<T, String>> {
    if !duplex { return result.await; }
    tokio::pin!(result);
    loop {
        tokio::select! {
            value = &mut result => return value,
            incoming = rx.recv() => {
                let Some(Input::Pcm(pcm, speech)) = incoming else {return Err("设备收音通道关闭".into());};
                if speech.is_none() || pcm.len() != FRAME_BYTES { return Err("设备 AEC/VAD 音频帧无效".into()); }
                if deferred.len() >= limit { return Err("语音识别等待过久，收音缓冲已满，请重新开始对话".into()); }
                deferred.push_back(Input::Pcm(pcm, speech));
            }
        }
    }
}

fn drain_pending(rx: &mut mpsc::Receiver<Input>) {
    // Control cancellation has its own Notify and cannot be dropped with old microphone frames.
    while rx.try_recv().is_ok() {}
}

fn queue_persona_update(session: &Session, input: RealtimeChatStartInput) -> Result<bool, String> {
    let status = session.status.lock().map_err(|_| "实时对话状态锁异常")?;
    if !status.active || session.cancelled.load(Ordering::SeqCst) || status.appearance_id != input.appearance_id { return Ok(false); }
    if input.system_prompt.trim().is_empty() || input.display_name.trim().is_empty() { return Err("人设名称或内容不能为空".into()); }
    let mut pending = session.pending_persona.lock().map_err(|_| "实时对话配置锁异常")?;
    *pending = Some(input);
    Ok(true)
}

async fn apply_pending_persona(session: &Session, current: &mut RealtimeChatStartInput, tts: &mut DoubaoTtsClient,
    starting_reply: bool) -> Result<bool, String> {
    apply_pending_persona_with(session, current, tts, starting_reply, VoiceSpec::tts_config).await
}

async fn apply_pending_persona_with(session: &Session, current: &mut RealtimeChatStartInput, tts: &mut DoubaoTtsClient,
    starting_reply: bool, config_for: impl FnOnce(&VoiceSpec) -> Result<crate::doubao_tts::DoubaoTtsConfig, String>) -> Result<bool, String> {
    // A new reply can follow a provider switch even when the pet was not edited.
    // Resolve once at the turn boundary, or when a changed voice is queued.
    let pending = session.pending_persona.lock().map_err(|_| "实时对话配置锁异常")?.take();
    let voice_changed = pending.as_ref().is_some_and(|next| next.voice.speaker != current.voice.speaker
        || next.voice.clone_speaker_id != current.voice.clone_speaker_id || next.voice.speed() != current.voice.speed()
        || next.voice.tts_overrides != current.voice.tts_overrides);
    if starting_reply || voice_changed {
        let voice = pending.as_ref().map_or(&current.voice, |next| &next.voice);
        let cfg = config_for(voice)?;
        if tts.config() != &cfg {
            tts.reset().await;
            *tts = DoubaoTtsClient::new(cfg);
        }
    }
    let Some(next) = pending else { return Ok(false); };
    current.display_name = next.display_name;
    current.system_prompt = next.system_prompt;
    current.greeting = next.greeting;
    current.voice = next.voice;
    Ok(true)
}

#[tauri::command]
pub async fn realtime_chat_update_persona(app:AppHandle,input: RealtimeChatSelection) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move||{
        let _guard=start_guard().lock().map_err(|_|"实时对话启动锁异常")?;
        let Some(session)=active_session() else{return Ok(false);};
        let fresh=native_persona::load(&app,&session.board_device_id,&input.appearance_id)?;
        queue_persona_update(&session,fresh)
    }).await.map_err(|_|"人设更新任务异常")?
}

#[tauri::command]
pub fn load_realtime_voice_volume() -> Result<f32, String> {
    voice_chat_settings::realtime_volume()
}

#[tauri::command]
pub fn save_realtime_voice_volume(volume: f32) -> Result<f32, String> {
    // Share the start barrier so a concurrent start cannot publish an old gain
    // after a successful save. Persist first; errors leave live audio unchanged.
    let _guard = start_guard().lock().map_err(|_| "实时对话启动锁异常")?;
    let saved = voice_chat_settings::save_realtime_volume(volume)?;
    if let Some(session) = active_session() {
        session.set_playback_volume(&VoiceSpec { volume:saved, ..Default::default() });
        diagnostics::record(&session.id, "voice_volume_updated", json!({"volume":saved}));
    }
    Ok(saved)
}

fn recoverable_asr_error(error: &str) -> bool {
    // Authentication/configuration errors still need user action; do not loop
    // blindly or retry paid requests. Recovery only permits a NEW utterance.
    matches!(asr_failure_cause(error), "timeout" | "transport" | "worker_ended")
}

const ASR_USER_ACTION_PREFIX: &str = "云端 ASR 需要用户处理：";

fn asr_user_action_error(error: &str) -> String {
    format!("{ASR_USER_ACTION_PREFIX}{}", crate::model_issue::local(crate::model_issue::ASR,error.into()))
}

fn asr_generation_matches(current: u64, incoming: u64) -> bool {
    current != 0 && current == incoming
}

fn asr_failure_cause(error: &str) -> &'static str {
    let error = error.strip_prefix("[ASR] ").unwrap_or(error);
    if error.starts_with("[CREDENTIALS]") { return "configuration"; }
    if error.starts_with("[NETWORK]") {
        if error.contains("证书") { return "configuration"; }
        return if error.contains("超时") { "timeout" } else { "transport" };
    }
    for prefix in ["WebSocket HTTP ", "HTTP ", "code=", "WS "] {
        if let Some(token) = error.strip_prefix(prefix).and_then(|raw| raw.split_whitespace().next()) {
            return match token {
                "401" | "402" | "403" | "404" | "407" | "429" | "1008" | "invalid_api_key" | "permission_denied"
                    | "model_not_found" | "insufficient_quota" | "rate_limit_exceeded" => "configuration",
                "408" | "45000081" => "timeout",
                "502" | "503" | "504" | "1000" | "1001" | "1006" | "1011" | "1012" | "1013" => "transport",
                _ => "service",
            };
        }
    }
    let text = error.to_lowercase();
    let code = |raw: &str| -> Option<u32> {
        let end = raw.find(|c: char| !c.is_ascii_digit()).unwrap_or(raw.len());
        if end == 0 || end > 10 || raw[end..].chars().next()
            .is_some_and(|c| !c.is_whitespace() && !matches!(c, ',' | ')' | '）')) { return None; }
        raw[..end].parse().ok()
    };
    // Only the shared ASR formatter's explicit outer code is authoritative.
    // A log ID or provider detail containing "401", "auth" or "quota" is not
    // an authentication result. Keep the original error unchanged for the UI.
    for prefix in ["语音识别服务等待音频超时，本段已结束（provider=volcengine, code=",
        "语音识别服务返回错误（provider=volcengine, code="] {
        if let Some(raw) = text.strip_prefix(prefix) {
            return match code(raw) {
                Some(45_000_081) => "timeout",
                Some(401 | 403 | 429) => "configuration",
                Some(502 | 503 | 504) => "transport",
                _ => "service", // Unknown service codes stay fatal, never retry.
            };
        }
    }
    let without_trace = text.split(", logid=").next().unwrap_or(&text);
    for prefix in ["连接火山引擎 asr 失败: http error: ", "http error: ", "http status: "] {
        if let Some(raw) = without_trace.strip_prefix(prefix) {
            return match code(raw) {
                Some(401 | 403 | 429) => "configuration",
                Some(502 | 503 | 504) => "transport",
                _ => "service",
            };
        }
    }
    // Classify controlled local stages, not arbitrary words/numbers in nested
    // exception bodies, provider messages, URLs, filenames or trace metadata.
    let stage = without_trace.split([':', '：', '（', '(']).next().unwrap_or(without_trace).trim();
    if ["未配置", "请配置", "请填写", "macos asr 本地配置", "火山引擎 asr 安全配置",
        "火山引擎 asr 本地配置", "无法序列化火山引擎 asr 配置", "当前平台仅支持通过环境变量配置",
        "余额不足", "额度不足", "欠费", "限流"].iter().any(|prefix| stage.starts_with(prefix)) {
        return "configuration";
    }
    if stage.starts_with("云端 asr 工作任务在最终结果前结束") { return "worker_ended"; }
    if !["语音识别", "等待语音识别", "本地等待真实麦克风 pcm", "本地真实麦克风 pcm",
        "连接火山引擎 asr", "火山引擎 asr", "云端 asr", "asr connection",
        "cloud speech recognition input is closed"].iter().any(|prefix| stage.starts_with(prefix)) {
        return "service";
    }
    if stage.contains("timeout") || stage.contains("超时") { return "timeout"; }
    if ["connection", "连接", "接收失败", "发送失败", "input is closed", "broken pipe",
        "connection reset", "transport", "websocket"]
        .iter().any(|marker| stage.contains(marker)) { return "transport"; }
    "service"
}

fn reset_timed_out_asr(vad: &mut Vad, latest: &mut String, displayed: &mut String,
    final_text: &mut Option<String>, terminal: &mut bool, deferred: &mut VecDeque<Input>) {
    vad.await_new_utterance();
    latest.clear(); displayed.clear(); *final_text=None; *terminal=false;
    // Never re-feed stale audio into a new paid recognition attempt. Stop and
    // persona updates live outside this PCM queue and are left untouched.
    deferred.retain(|input| !matches!(input, Input::Pcm(..)));
}

async fn wait_for_asr_final(rec: &StreamingSpeechRecognizer, events: &mut mpsc::UnboundedReceiver<StreamingSpeechEvent>,
    latest: String, rx: &mut mpsc::Receiver<Input>, deferred: &mut VecDeque<Input>, duplex: bool) -> Result<String, String> {
    let budget = rec.final_wait_budget();
    let limit = final_capture_limit(budget);
    await_with_capture(await_final_text_with_timeout(events, latest, budget), rx, deferred, duplex, limit).await
}

#[cfg(test)]
async fn await_final_text(events: &mut mpsc::UnboundedReceiver<StreamingSpeechEvent>, latest: String) -> Result<String, String> {
    await_final_text_with_timeout(events, latest, Duration::from_secs(9)).await
}

async fn await_final_text_with_timeout(events: &mut mpsc::UnboundedReceiver<StreamingSpeechEvent>, mut latest: String, budget: Duration) -> Result<String, String> {
    let deadline = Instant::now() + budget;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("语音识别结果超时".into());
        }
        match timeout(remaining, events.recv()).await {
            Ok(Some(StreamingSpeechEvent::Final { text, .. })) => return Ok(if text.trim().is_empty() { latest } else { text }),
            Ok(Some(StreamingSpeechEvent::Partial { text, .. })) => { if !text.trim().is_empty() { latest = text; } }
            Ok(Some(StreamingSpeechEvent::Error(error))) => {
                return Err(error);
            }
            Ok(Some(StreamingSpeechEvent::Ready)) => {}
            Err(_) => return Err("语音识别结果超时".into()),
            Ok(None) => return Err("云端 ASR 连接已关闭，未收到最终结果，请重新发声".into()),
        }
    }
}

fn remember_interrupted_reply(history:&mut Vec<ChatTurn>, conversation:&mut crate::desktop_agent::Conversation,
    user:&str, displayed:&str) {
    history.push(ChatTurn{role:"user".into(),content:user.into()});
    if !displayed.trim().is_empty() && !persona_llm::is_internal_reply(displayed) {
        let partial=format!("中断前显示的未完整播报内容（仅作上下文，不能据此推断执行结果）：{displayed}");
        history.push(ChatTurn{role:"assistant".into(),content:partial.clone()});
        conversation.push("pet_partial",&partial);
    }
    history.push(persona_llm::interruption_turn());
    conversation.push("interrupted","本轮回复被打断；已发出的操作不会撤回，执行结果须核对，不得自动重复。");
    persona_llm::trim_history(history);
}

#[allow(clippy::too_many_arguments)]
async fn answer_turn(
    app: &AppHandle,
    session: &Arc<Session>,
    llm_cfg: &persona_llm::LlmConfig,
    system_prompt: &str,
    history: &mut Vec<ChatTurn>,
    desktop_conversation: &mut crate::desktop_agent::Conversation,
    user_text: &str,
    tts: &mut DoubaoTtsClient,
    player: &Player,
) -> Result<(), String> {
    enum ReplyEvent { Sentence(String), Search(crate::web_search::Event) }
    // This receiver belongs only to this reply. Dropping it on a verified
    // interruption makes late events unreachable by subsequent turns.
    let (sentence_tx, mut sentence_rx) = mpsc::unbounded_channel::<ReplyEvent>();
    let search_tx=sentence_tx.clone();
    publish(app,session,|s| {clear_search(s); s.reply.clear(); s.error.clear();});
    let mut splitter = SentenceSplitter::for_buffered_tts(crate::voice_chat_settings::buffered_speech(&tts.config().tts_provider));
    let llm_cfg = llm_cfg.clone();
    let prompt = format!("{}{}", system_prompt, crate::shared_location::chat_context());
    let user = user_text.to_string();
    let turn_started = Instant::now();
    let log_session = session.id.clone();
    let turn_number = session.status.lock().map(|s|s.turns).unwrap_or(0);
    let desktop_context=crate::desktop_agent::Context::new(&session.id,&session.board_device_id,
        turn_number,user_text)
        .with_followed_agent();
    if desktop_conversation.select_agent(desktop_context.default_agent()) {
        history.clear();
    }
    let history_snapshot = history.clone();
    let desktop_context = desktop_context.with_conversation(desktop_conversation);
    // Retain the user turn even if the reply future is interrupted or fails.
    desktop_conversation.push("user", user_text);
    diagnostics::record(&session.id, "llm_started", json!({"turn":turn_number}));
    let llm_task = tokio::spawn(async move {
        let mut first_delta = true;
        let mut first_sentence = true;
        let result = persona_llm::stream_chat_with_desktop(&llm_cfg, &prompt, &history_snapshot, &user, Some(&log_session), Some(desktop_context), |delta| {
            if first_delta {
                diagnostics::record(&log_session, "llm_first_delta", json!({"turn":turn_number,"elapsedMs":turn_started.elapsed().as_millis()}));
                first_delta = false;
            }
            for sentence in splitter.push(delta) {
                if first_sentence {
                    diagnostics::record(&log_session, "llm_first_sentence", json!({"turn":turn_number,"elapsedMs":turn_started.elapsed().as_millis()}));
                    first_sentence = false;
                }
                let _ = sentence_tx.send(ReplyEvent::Sentence(sentence));
            }
        }, |event| {let _ = search_tx.send(ReplyEvent::Search(event));})
        .await;
        if let Some(rest) = splitter.flush() {
            if first_sentence {
                diagnostics::record(&log_session, "llm_first_sentence", json!({"turn":turn_number,"elapsedMs":turn_started.elapsed().as_millis()}));
            }
            let _ = sentence_tx.send(ReplyEvent::Sentence(rest));
        }
        result
    });
    struct AbortOnDrop(tokio::task::AbortHandle);
    impl Drop for AbortOnDrop { fn drop(&mut self) { self.0.abort(); } }
    let _abort = AbortOnDrop(llm_task.abort_handle());

    let turn_id = format!("{}-{}", session.id, now_ms());
    let mut spoken = false;
    let mut reply = String::new();
    let slow_hint = tokio::time::sleep(Duration::from_secs(3));
    tokio::pin!(slow_hint);
    let mut hinted = false;
    loop {
        let event = tokio::select! {
            event = sentence_rx.recv() => match event { Some(event) => event, None => break },
            _ = &mut slow_hint, if !spoken && !hinted => {
                hinted = true;
                diagnostics::record(&session.id,"model_wait_hint",json!({"elapsedMs":turn_started.elapsed().as_millis()}));
                continue;
            }
        };
        if session.cancelled.load(Ordering::SeqCst) {
            break;
        }
        let sentence=match event {
            ReplyEvent::Sentence(sentence)=>sentence,
            ReplyEvent::Search(event)=>{
                if matches!(event,crate::web_search::Event::Started) {
                    hinted = true;
                }
                publish(app,session,|s|update_search(s,event));
                continue;
            },
        };
        let clean = persona_llm::clean_spoken_text(&sentence);
        if persona_llm::is_internal_reply(&sentence) {
            diagnostics::record(&session.id,"internal_reply_blocked",json!({"turn":session.status.lock().map(|s|s.turns).unwrap_or(0)}));
            return Err("本轮回答异常，已拦截内部状态文案；请重新提问".into());
        }
        if clean.is_empty() {
            continue;
        }
        let first_sentence = !spoken;
        if first_sentence {
            spoken = true;
            player.send(PlayerCmd::Begin(turn_id.clone())).map_err(|_| "设备播放队列不可用")?;
            publish(app, session, |s| s.state = "synthesizing".into());
        }
        reply.push_str(&clean);
        let shown = reply.clone();
        publish(app, session, |s| s.reply = shown.clone());
        speak_one_logged(tts, player, &clean, &session.id, std::future::ready(Ok(())),
            || { if first_sentence {
                diagnostics::record(&session.id, "reply_first_pcm_queued", json!({"turn":turn_number,"elapsedMs":turn_started.elapsed().as_millis()}));
                speaking(app, session);
            } }).await?;
    }
    let full = match llm_task.await {
        Ok(Ok(text)) => text,
        Ok(Err(error)) => {
            if spoken {
                let _ = wait_playback(player).await;
            }
            return Err(error);
        }
        Err(_) => return Err("[LLM] 对话任务中断，请重试".into()),
    };
    if spoken {
        wait_playback(player).await?;
    } else {
        let fallback = "嗯……我刚才走神了，你再说一遍？";
        player.send(PlayerCmd::Begin(turn_id.clone())).map_err(|_| "设备播放队列不可用")?;
        publish(app, session, |s| { s.state = "synthesizing".into(); s.reply = fallback.into(); });
        speak_one_logged(tts, player, fallback, &session.id, std::future::ready(Ok(())),
            || speaking(app, session)).await?;
        wait_playback(player).await?;
    }
    crate::smart_home::arm_voice_pending(&session.id).await;
    diagnostics::record(&session.id, "turn_completed", json!({"chars": full.chars().count(),"elapsedMs":turn_started.elapsed().as_millis()}));
    history.push(ChatTurn { role: "user".into(), content: user_text.to_string() });
    let final_reply = if full.trim().is_empty() { reply } else { full };
    desktop_conversation.push("pet", &final_reply);
    history.push(ChatTurn { role: "assistant".into(), content: final_reply });
    persona_llm::trim_history(history);
    Ok(())
}

fn speaking(app: &AppHandle, session: &Session) {
    // Timed boards enter speaking on the playback cue; legacy HUDs receive
    // state and text together. A later empty HUD would erase that caption.
    publish(app, session, |s| s.state = "speaking".into());
}

#[cfg(test)]
async fn speak_one(tts: &mut DoubaoTtsClient, player: &Player, text: &str) -> Result<(), String> {
    speak_one_logged(tts, player, text, "", std::future::ready(Ok(())), || {}).await
}

async fn speak_one_logged(tts: &mut DoubaoTtsClient, sender: &Player, text: &str, session_id: &str,
    ready: impl std::future::Future<Output = Result<(), String>>, accepted: impl FnOnce()) -> Result<(), String> {
    speak_with_cache(tts, sender, text, session_id, ready, accepted, None).await
}

async fn speak_with_cache(tts: &mut DoubaoTtsClient, sender: &Player, text: &str, session_id: &str,
    ready: impl std::future::Future<Output = Result<(), String>>, accepted: impl FnOnce(),
    key: Option<opening::Key>) -> Result<(), String> {
    let started = Instant::now();
    let mut first = Some((ready, accepted));
    let epoch = sender.epoch.load(Ordering::SeqCst);
    let hit = key.as_ref().and_then(opening::lookup);
    let mut recording = key.filter(|_| hit.is_none()).map(|_| opening::Buffer::default());
    let mut enqueue = |pcm: &[u8]| {
        opening::Buffer::append(&mut recording, pcm);
        let first = if pcm.is_empty() { None } else { first.take() };
        let bytes = pcm.to_vec();
        async move {
            if let Some((ready, accepted)) = first {
                diagnostics::record(session_id, "tts_first_pcm", json!({"elapsedMs":started.elapsed().as_millis()}));
                ready.await?;
                sender.enqueue(Some(epoch), PlayerCmd::Subtitle(text.to_owned())).map_err(|_| "设备播放字幕队列不可用")?;
                if bytes.len() <= 8000 {
                    sender.pcm_chunk(epoch, bytes).await?;
                    accepted();
                    return Ok(());
                }
                let (head, tail) = bytes.split_at(8000);
                sender.pcm(epoch, head).await?;
                accepted();
                sender.pcm(epoch, tail).await
            } else if !bytes.is_empty() && bytes.len() <= 8000 {
                sender.pcm_chunk(epoch, bytes).await
            } else { sender.pcm(epoch, &bytes).await }
        }
    };
    let result = if let Some(pcm) = hit {
        diagnostics::record(session_id, "greeting_cache_hit", json!({"bytes":pcm.len()}));
        enqueue(&pcm).await.map(|_| pcm.len())
    } else {
        let result = tts.synthesize_paced(text, enqueue).await;
        if let (Some(key), Some(buffer), Ok(written)) = (key, recording, &result) {
            buffer.save(key, *written);
        }
        result
    };
    result.and_then(|n| if n > 0 { Ok(()) } else { Err("语音合成没有返回音频".into()) }).map_err(|error| {
        diagnostics::record(session_id,"tts_turn_failed",json!({"errorKind":diagnostics::error_kind(&error)}));
        match error.as_str() {
            e if e.starts_with("设备") || e.starts_with("本轮播放") => error,
            _ => crate::model_issue::local(crate::model_issue::TTS,error),
        }
    })
}

async fn wait_playback(player: &Player) -> Result<(), String> {
    let (done_tx, done_rx) = std_mpsc::channel::<()>();
    player.send(PlayerCmd::End(done_tx)).map_err(|_| "设备播放队列不可用")?;
    tauri::async_runtime::spawn_blocking(move || done_rx.recv_timeout(Duration::from_secs(120)))
        .await.map_err(|_| "设备播放等待失败")?.map_err(|_| "设备播放完成等待失败".into())
}

/// The closure is the same one production finish uses: two pre-reserved,
/// once-only physical attempts. A writer Ok is NOT a device ACK or idle proof.
fn attempt_terminal_controls(session:&Session,mut send:impl FnMut(audio_ack::Terminal,&str)->Result<(),String>)->Result<bool,String>{
    // The same gate spans reservation and BOTH physical writes. An ordinary
    // sender already in the gate finishes first; one waiting outside is denied
    // by the in-gate cancelled/closing check. No await in this critical section.
    let _egress=session.audio_egress.lock().map_err(|_|"实时音频终止发送顺序不可用")?;
    let batch=session.audio_requests.lock().map_err(|_|"音频终止状态不可用")?.begin_terminal(&session.id)?;
    let Some(batch)=batch else{return Ok(false);};
    for (kind,id) in batch{
        if send(kind,&id).is_err(){
            if let Ok(mut requests)=session.audio_requests.lock(){requests.terminal_write_unknown(kind);}
        }
    }
    Ok(true)
}

async fn finish(app:&AppHandle,usb:&UsbSerialManager,session:&Arc<Session>,reason:&str,error:&str){
    let error=error.strip_prefix(ASR_USER_ACTION_PREFIX).unwrap_or(error);
    {let Ok(mut status)=session.status.lock() else{return;};
        if !session.cancelled.swap(true,Ordering::SeqCst){
            if status.reason=="asr_timeout"{status.error.clear();}
            status.reason=reason.into();status.error=error.into();
            status.error_stage=model_error_stage(reason,error);
        }
    }
    session.capture_armed.store(false,Ordering::SeqCst);session.capture_ready.store(false,Ordering::SeqCst);
    if let Some(link) = &session.wifi {
        let (reason,error,name)=session.status.lock().map(|s|(s.reason.clone(),s.error.clone(),s.display_name.clone())).unwrap_or_default();
        let hint=match reason.as_str(){"tts"=>"语音合成失败，请查看 PC 实时对话提示","asr"=>"语音识别失败，请查看 PC 实时对话提示",_=>"实时对话失败，请查看 PC 提示"};
        link.finish_hud(&json!({"sessionId":session.id,"state":if error.is_empty(){"ended"}else{"error"},
            "name":name,"text":if error.is_empty(){""}else{hint}}));
        publish(app,session,|s|{s.active=true;s.state="stopping".into();s.device_stop_state="wifi_awaiting_idle".into();});
        let deadline = Instant::now() + Duration::from_secs(3);
        while !link.stopped() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        crate::smart_home::clear_voice_pending(&session.id).await;
        if !link.stopped() {
            // Only read the same paired board's owner state. A lost socket is
            // not proof of a stopped microphone, and capture is never restarted.
            let owner = session.clone();
            let idle = tauri::async_runtime::spawn_blocking(move || {
                owner.wifi.as_ref().is_some_and(wifi::Link::observe_idle)
            }).await.unwrap_or(false);
            if !idle {
                publish(app,session,|s|{s.active=true;s.state="stop_unconfirmed".into();s.device_stop_state="wifi_stop_unconfirmed".into();});
                let owner = session.clone();
                let app = app.clone();
                tauri::async_runtime::spawn(async move {
                    for _ in 0..10 {
                        let candidate = owner.clone();
                        let idle = tauri::async_runtime::spawn_blocking(move || {
                            candidate.wifi.as_ref().is_some_and(wifi::Link::observe_idle)
                        }).await.unwrap_or(false);
                        if idle {
                            publish(&app,&owner,|s|{s.active=false;s.state="ended".into();s.device_stop_state="wifi_idle_verified".into();});
                            return;
                        }
                        tokio::time::sleep(Duration::from_secs(1)).await;
                    }
                });
                return;
            }
        }
        diagnostics::record(&session.id,"ended",json!({"deviceStopState":"wifi_idle_verified"}));
        publish(app,session,|s|{s.active=false;s.state="ended".into();s.device_stop_state="wifi_idle_verified".into();if s.search_state=="searching"{clear_search(s);}});
        return;
    }

    let already_stopped=session.audio_requests.lock().map(|r|r.stopped()).unwrap_or(false);
    if !already_stopped{publish(app,session,|s|{s.active=true;s.state="stopping".into();s.device_stop_state="awaiting_ack".into();});}
    // No await between reserving the batch and BOTH physical attempts. A
    // cancelling select cannot abandon one command then let another caller retry.
    let _=attempt_terminal_controls(session,|kind,id|{
        let payload=match kind{
            audio_ack::Terminal::Flush=>json!({"sessionId":session.id,"requestId":id}),
            audio_ack::Terminal::Disable=>json!({"enabled":false,"sessionId":session.id,"requestId":id}),
        };
        send_bound_session_payload(usb,session,kind.topic(),&payload)
    });
    let deadline=Instant::now()+Duration::from_secs(3);
    let mut snapshot_idle = false;
    let mut fallback_after = None;
    loop{
        let (stopped,failed,probe)=match session.audio_requests.lock(){
            Ok(mut requests)=>(requests.stopped(),requests.terminal_failed(),requests.claim_probe()),
            Err(_)=>(false,true,false),
        };
        if stopped||failed{break;}
        if probe{
            // Separate, bounded, once-only read-only observation; no ordinary
            // ACK-window allocation, no flush/retry and no firmware gate change.
            let result=send_bound_session_payload(usb,session,"audio/query",
                &json!({"requestId":format!("{}-stop-observe",session.id),"sessionId":session.id}));
            if let Ok(mut requests)=session.audio_requests.lock(){requests.probe_written(result.is_ok());}
            fallback_after = Some(Instant::now() + Duration::from_millis(200));
        }
        // Older boards send an untagged audio/status. It cannot settle this
        // query. A new request-bound resource snapshot may do so after ACK.
        if fallback_after.is_some_and(|t| Instant::now() >= t) {
            if let Some(scope) = &session.transport {
                let current = scope.usb.status();
                if current.connection_id == scope.connection && observe_usb_idle(session, scope, &current, false) {
                    snapshot_idle = true;
                    break;
                }
            }
        }
        if Instant::now()>=deadline{break;}
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    crate::smart_home::clear_voice_pending(&session.id).await;
    let (stopped,stop_state)=session.audio_requests.lock().map(|r|(r.stopped(),r.stop_state())).unwrap_or((false,"state_unavailable"));
    let (stopped, stop_state) = if snapshot_idle { (true, "acknowledged_idle_observed") } else { (stopped, stop_state) };
    if !stopped{
        let connection_changed = !transport_current(session);
        if let Ok(mut status) = session.status.lock() {
            if !matches!(status.device_stop_state.as_str(), "acknowledged_idle_observed" | "device_reboot_verified") {
                if status.error.is_empty() { status.error = "设备停止尚未确认。".into(); }
                if connection_changed {
                    status.error.push_str(" 请断开 USB 后重新连接，等设备连上再发起实时对话。");
                }
            }
        }
        publish(app,session,|s|{s.active=true;s.state="stop_unconfirmed".into();s.device_stop_state=stop_state.into();});
        diagnostics::record(&session.id,"stop_unconfirmed",json!({"stage":stop_state,"ok":false,"terminalSlots":2}));
        return; // Keep owner admission closed; never label an unknown device idle.
    }
    let (reason,error,name)=session.status.lock().map(|s|(s.reason.clone(),s.error.clone(),s.display_name.clone())).unwrap_or_default();
    let hint=match reason.as_str(){"tts"=>"语音合成失败，请查看 PC 实时对话提示","asr"=>"语音识别失败，请查看 PC 实时对话提示",_=>"实时对话失败，请查看 PC 提示"};
    let _=send_bound_session_payload(usb,session,"ui/conversation",&json!({"sessionId":session.id,
        "state":if error.is_empty(){"ended"}else{"error"},"name":name,"text":if error.is_empty(){""}else{hint}}));
    diagnostics::record(&session.id,"ended",json!({"reason":reason,"ok":error.is_empty()&&reason!="aec_unavailable","errorKind":diagnostics::termination_error_kind(&reason,&error),"deviceStopState":stop_state}));
    publish(app,session,|s|{s.active=false;if s.search_state=="searching"{clear_search(s);}s.state="ended".into();s.device_stop_state=stop_state.into();});
}

// ---- preview -----------------------------------------------------------------------------------

pub(crate) async fn preview_pcm(input: PersonaVoicePreviewInput) -> Result<Vec<u8>, String> {
    let text = input.text.trim().to_string();
    if text.is_empty() {
        return Err("没有可试听的文本".to_string());
    }
    let cfg = input.voice.tts_config()?;
    let mut client = DoubaoTtsClient::new(cfg);
    let mut pcm: Vec<u8> = Vec::new();
    let limit = PREVIEW_MAX_SECONDS as usize * 32_000;
    client.synthesize(&text, |chunk| {
        pcm.extend_from_slice(&chunk[..chunk.len().min(limit - pcm.len())]);
    }).await?;
    client.reset().await;
    scale_pcm16(&mut pcm, input.voice.volume());
    Ok(pcm)
}

fn preview_owner() -> &'static tokio::sync::watch::Sender<Option<String>> {
    static OWNER: OnceLock<tokio::sync::watch::Sender<Option<String>>> = OnceLock::new();
    OWNER.get_or_init(|| tokio::sync::watch::channel(None).0)
}

#[tauri::command]
pub fn reserve_persona_voice_preview() -> String {
    let id = uuid::Uuid::new_v4().to_string();
    preview_owner().send_replace(Some(id.clone()));
    id
}

#[tauri::command]
pub fn cancel_persona_voice_preview(preview_id: String) {
    preview_owner().send_if_modified(|active| {
        if active.as_ref() != Some(&preview_id) { return false; }
        *active = None;
        true
    });
}

// ---- tauri commands --------------------------------------------------------------------------

#[tauri::command]
pub async fn realtime_chat_start(app: AppHandle, input: RealtimeChatSelection) -> Result<RealtimeChatStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if input.board_device_id.trim().is_empty() { return Err("请先连接设备".into()); }
        start_with_target(&app, &input.board_device_id, &input.appearance_id, None, None)
    })
        .await.map_err(|_| "实时对话启动任务异常")?
}

#[tauri::command]
pub async fn realtime_chat_stop(reason: Option<String>, expected_session_id: Option<String>) -> Result<RealtimeChatStatus, String> {
    let reason = reason.as_deref().unwrap_or("ui");
    if let Some(session) = active_session() {
        if expected_session_id.as_ref().is_some_and(|id| id != &session.id) {
            return Ok(status());
        }
        match reason {
            "dismiss_unconfirmed" => {
                dismiss_unconfirmed(&session, expected_session_id.as_deref().unwrap_or_default());
            }
            "recheck_stop" => {
                if expected_session_id.is_some() {
                    tauri::async_runtime::spawn_blocking(move || recheck_stop(&session))
                        .await.map_err(|_| "查询设备停止状态失败")?;
                }
            }
            _ => request_stop(&session, reason),
        }
    }
    Ok(status())
}

#[tauri::command]
pub async fn realtime_chat_status() -> Result<RealtimeChatStatus, String> {
    Ok(status())
}

#[tauri::command]
pub async fn persona_voice_preview(input: PersonaVoicePreviewInput, preview_id: Option<String>) -> Result<(), String> {
    let id = preview_id.unwrap_or_else(reserve_persona_voice_preview);
    let mut owner = preview_owner().subscribe();
    if owner.borrow_and_update().as_ref() != Some(&id) { return Ok(()); }
    let result = tokio::select! {
        biased;
        _ = owner.changed() => Ok(()),
        result = preview_pcm(input) => match result {
            Err(error) => Err(error),
            Ok(pcm) => tauri::async_runtime::spawn_blocking(move || {
                crate::pc_playback::play_pcm16_mono_16k(&pcm, Duration::from_secs(PREVIEW_MAX_SECONDS),
                    move || owner.has_changed().unwrap_or(true))
            }).await.map_err(|_| "试听播放线程中断，请重试".to_string()).and_then(|r|r),
        }
    };
    cancel_persona_voice_preview(id);
    result
}

#[tauri::command]
pub async fn load_voice_chat_settings() -> Result<voice_chat_settings::VoiceChatSettingsStatus, String> {
    tauri::async_runtime::spawn_blocking(voice_chat_settings::status)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn test_voice_chat_model(input: voice_chat_settings::VoiceChatSettingsInput) -> Result<(), String> {
    voice_chat_settings::test_model(input).await.map_err(|e| crate::model_issue::local(crate::model_issue::LLM,e))
}

#[tauri::command]
pub async fn list_voice_chat_models(input: voice_chat_settings::VoiceChatSettingsInput) -> Result<Vec<String>, String> {
    voice_chat_settings::list_models(input).await.map_err(|e| crate::model_issue::local(crate::model_issue::LLM,e))
}

#[tauri::command]
pub async fn save_voice_chat_settings(
    input: voice_chat_settings::VoiceChatSettingsInput,
) -> Result<voice_chat_settings::VoiceChatSettingsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || voice_chat_settings::save(input))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn clear_voice_chat_secret(which: String, scope: Option<String>) -> Result<voice_chat_settings::VoiceChatSettingsStatus, String> {
    tauri::async_runtime::spawn_blocking(move || voice_chat_settings::clear_secret(&which, scope.as_deref()))
        .await
        .map_err(|error| error.to_string())?
}

#[cfg(test)]
#[path = "realtime_chat/voice_timing_tests.rs"]
mod voice_timing_tests;

#[cfg(test)]
mod tests;
