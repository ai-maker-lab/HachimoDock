//! The only fake is a byte-level peer. Run the connected serial reader,
//! recovery writer and native relay with no physical port, provider or UDP.
use super::{control_integrity, UsbConnection, UsbSerialManager};
use crate::usb_audio::UsbAudioRelay;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::io::{self, BufReader, Cursor, Read, Write};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};

const BOARD: &str = "p4-ptt-test";
const BOOT: &str = "0123456789abcdef";
const NONCE: &str = "00000000000000001111111111111111";
const STREAM: u64 = 0x117e5b7b000a0dff;
const OFFSET: u64 = 0xcbf29ce484222325;

#[derive(Clone, Default)]
struct Wire(Arc<Mutex<Vec<u8>>>);
impl Write for Wire {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // Force partial writes on every retry request.
        let count = bytes.len().min(13);
        self.0.lock().unwrap().extend_from_slice(&bytes[..count]);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Wire {
    fn request(&self) -> Value {
        let bytes = self.0.lock().unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        serde_json::from_slice(&bytes).expect("one complete retry request")
    }
    fn silent(&self) {
        assert!(self.0.lock().unwrap().is_empty());
    }
}

fn connect(manager: &UsbSerialManager, generation: u64, advertised: bool) -> Wire {
    let wire = Wire::default();
    let mut caps = json!({"debugBootId":BOOT, "voiceFeedback":crate::device_voice_feedback::ENGINE,
        "serialControlOffer":control_integrity::ENGINE,"serialControlIntegrity":control_integrity::ENGINE,
        "serialControlNonce":NONCE});
    if advertised {
        caps["usbPtt"] = "p4-ptt-v2".into();
    }
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: generation,
        port_name: "memory-only-ptt".into(),
        baud_rate: 4000000,
        writer: Box::new(wire.clone()),
        board_device_id: BOARD.into(),
        runtime: "esp-p4".into(),
        device_model: "ESP32-P4".into(),
        firmware: String::new(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 7,
        wire_protocol: String::new(),
        capabilities: caps,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    wire
}

fn receive(
    manager: &UsbSerialManager,
    generation: u64,
    nonce: Option<&str>,
    input: impl Read,
) -> (Vec<(String, Value)>, bool) {
    let (cancel, active) = {
        let conn = manager.connection.lock().unwrap();
        let conn = conn.as_ref().unwrap();
        (conn.cancel_reader.clone(), conn.capture_active.clone())
    };
    let messages = RefCell::new(Vec::new());
    manager.read_connected(
        BufReader::with_capacity(113, input),
        generation,
        4000000,
        cancel,
        active.clone(),
        true,
        nonce.map(str::to_owned),
        |topic, payload| {
            let scope = &payload["_nativeUsbScope"];
            assert_eq!(scope["boardDeviceId"], BOARD);
            assert_eq!(scope["connectionId"], generation.to_string());
            assert_eq!(scope["bootId"], BOOT);
            messages.borrow_mut().push((topic, payload));
        },
    );
    (messages.into_inner(), active.load(Ordering::Acquire))
}

fn json_line(topic: &str, payload: Value, framed: bool) -> Vec<u8> {
    let body = serde_json::to_vec(&json!({"topic":topic,"payload":payload})).unwrap();
    let mut line = if framed {
        format!(
            "!P4C1:{:05}:{:08x}:",
            body.len(),
            control_integrity::fingerprint(&body)
        )
        .into_bytes()
    } else {
        Vec::new()
    };
    line.extend(body);
    line.push(b'\n');
    line
}

fn begin(id: u64) -> Value {
    json!({"sessionId":format!("mic-{id}"), "boardDeviceId":BOARD,
        "captureOwner":"", "sessionQueueEmpty":false, "voiceFeedbackToken":71,
        "format":"pcm_s16le","sampleRate":16000,"channels":1,"bitsPerSample":16,
        "frameMs":20,"transport":"usb-jsonl-pcm-v1","conversation":false,"conversationSessionId":"",
        "pttStream":format!("{id:016x}"),"pttBinary":1})
}

fn pcm(seq: u32) -> [u8; 640] {
    std::array::from_fn(|i| (i + seq as usize * 37) as u8)
}
fn hash(seed: u64, data: &[u8]) -> u64 {
    data.iter()
        .fold(seed, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}
fn frame(id: u64, seq: u32) -> Vec<u8> {
    let mut bytes = id.to_le_bytes().to_vec();
    bytes.extend(seq.to_le_bytes());
    bytes.extend(pcm(seq));
    bytes.extend(hash(OFFSET, &bytes).to_le_bytes());
    let mut line = b"!P2:".to_vec();
    for byte in bytes {
        if let Some(i) = [0, 10, 13, 123, 91, 126].iter().position(|b| *b == byte) {
            line.extend([126, i as u8 + 1]);
        } else {
            line.push(byte);
        }
    }
    line.push(b'\n');
    line
}
fn end(id: u64, n: u32) -> Vec<u8> {
    let checksum = (0..n).fold(OFFSET, |h, i| hash(h, &pcm(i)));
    json_line(
        "audio/end",
        json!({"sessionId":format!("mic-{id}"), "boardDeviceId":BOARD,
        "pttStream":format!("{id:016x}"), "reason":if n == 1500 {"timeout"} else {"released"},
        "chunks":n,"bytes":640*n,"durationMs":20*n,"checksum":format!("{checksum:016x}"),
        "pttSendErrors":0,"pttRetries":0,"pttRetryMisses":0,"pttEndRetries":0}),
        true,
    )
}

fn verify(events: Vec<(String, Value)>, generation: &str, frames: u32) {
    let mut relay = UsbAudioRelay::default();
    assert_eq!(
        relay.configure_scoped(true, 50001, false, BOARD, generation, BOOT)["ok"],
        true
    );
    assert_eq!(events.len(), frames as usize + 2);
    for (i, (topic, payload)) in events.into_iter().enumerate() {
        let status = relay.handle_scoped(&topic, &payload, BOARD, generation, BOOT);
        assert!(
            status.as_ref().is_none_or(|s| s["ok"] == true),
            "{status:?}"
        );
        if i == 0 {
            assert_eq!(topic, "audio/begin");
            assert_eq!(
                payload["_nativeUsbScope"]["voiceFeedback"],
                crate::device_voice_feedback::ENGINE
            );
        } else if i <= frames as usize {
            assert_eq!(topic, "audio/chunk");
            let chunk = relay.take_validated_chunk().unwrap();
            assert_eq!(chunk.sequence, (i - 1) as u64);
            assert_eq!(chunk.pcm, pcm((i - 1) as u32));
        } else {
            assert_eq!(topic, "audio/end");
            let capture = relay.take_completed().unwrap();
            assert_eq!(capture.total_bytes, u64::from(frames) * 640);
            assert_eq!(capture.connection_id, generation);
            assert_eq!(capture.boot_id, BOOT);
        }
        assert!(relay.take_completed().is_none());
    }
}

#[test]
fn connected_30s_recording_repairs_corruption_and_loss_once_before_relay_completion() {
    let manager = UsbSerialManager::new();
    let wire = connect(&manager, 1, true);
    let start = json_line("audio/begin", begin(STREAM), true);
    let mut before = start.repeat(2);
    for seq in 0..18 {
        before.extend(frame(STREAM, seq));
    }
    let mut short = frame(STREAM, 18);
    short.drain(70..454);
    before.extend(short);
    // Frame 19 never arrives. Frame 20 proves both holes.
    before.extend(frame(STREAM, 20));
    let mut after = Vec::new();
    for seq in [19, 19, 18, 18, 20].into_iter().chain(21..1500) {
        after.extend(frame(STREAM, seq));
    }
    after.extend(end(STREAM, 1500).repeat(2));
    after.extend(start); // late duplicate must not open a second recording

    // Supply the reply only after a full, correctly scoped write.
    struct Reply(Wire, Cursor<Vec<u8>>);
    impl Read for Reply {
        fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
            if self.1.position() == 0 {
                assert_eq!(
                    self.0.request(),
                    json!({"topic":"audio/ptt-retry","payload":{
                    "boardDeviceId":BOARD,"pttStream":format!("{STREAM:016x}"),"seq":18,"count":2,"end":false}})
                );
            }
            self.1.read(dst)
        }
    }
    let input = Cursor::new(before).chain(Reply(wire.clone(), Cursor::new(after)));
    let (events, active) = receive(&manager, 1, Some(NONCE), input);
    assert!(!active);
    assert_eq!(wire.request()["payload"]["seq"], 18);
    verify(events, "1", 1500);
}

#[test]
fn binary_requires_offer_current_nonce_board_and_integrity_protected_begin() {
    let ack = control_integrity::ack_payload("desktop", Some(NONCE)).unwrap();
    assert_eq!(ack["serialControl"]["nonce"], NONCE);
    assert_eq!(ack["usbPtt"], "p4-ptt-v2");
    assert!(control_integrity::ack_payload("desktop", Some("invalid")).is_none());
    for ack in [
        control_integrity::ack_payload("desktop", None),
        control_integrity::ack_payload("", Some(NONCE)),
    ] {
        assert!(ack.unwrap().get("usbPtt").is_none());
    }
    for (advertised, nonce, framed, board) in [
        (false, Some(NONCE), true, BOARD),
        (true, None, true, BOARD),
        (true, Some("1234567890abcdef1234567890abcdef"), true, BOARD),
        (true, Some(NONCE), false, BOARD),
        (true, Some(NONCE), true, "wrong-board"),
    ] {
        let manager = UsbSerialManager::new();
        let wire = connect(&manager, 1, advertised);
        let mut payload = begin(STREAM);
        payload["boardDeviceId"] = board.into();
        let mut input = json_line("audio/begin", payload, framed);
        input.extend(frame(STREAM, 1));
        input.extend(end(STREAM, 2));
        let (events, active) = receive(&manager, 1, nonce, Cursor::new(input));
        assert!(events.is_empty() && !active);
        wire.silent();
    }
}

#[test]
fn stale_reader_and_old_reply_cannot_complete_a_capture_after_reconnect() {
    let manager = UsbSerialManager::new();
    let wire = connect(&manager, 1, true);
    let mut broken = json_line("audio/begin", begin(STREAM), true);
    broken.extend(frame(STREAM, 0));
    broken.extend(frame(STREAM, 2));
    let (partial, _) = receive(&manager, 1, Some(NONCE), Cursor::new(&broken));
    assert_eq!(partial.len(), 2);
    assert_eq!(partial[1].0, "audio/chunk");
    assert_eq!(wire.request()["payload"]["seq"], 1);
    let current = connect(&manager, 2, true);
    assert!(receive(&manager, 1, Some(NONCE), Cursor::new(broken))
        .0
        .is_empty());
    let mut input = json_line("audio/begin", begin(STREAM + 1), true);
    input.extend(frame(STREAM + 1, 0));
    input.extend(frame(STREAM, 1));
    input.extend(end(STREAM, 3));
    input.extend(frame(STREAM + 1, 1));
    input.extend(end(STREAM + 1, 2));
    let (events, active) = receive(&manager, 2, Some(NONCE), Cursor::new(input));
    assert!(!active);
    assert!(events
        .iter()
        .all(|(_, p)| p["sessionId"] == format!("mic-{}", STREAM + 1)));
    current.silent();
    verify(events, "2", 2);
}

#[test]
fn legacy_ptt_and_realtime_keep_json_chunks_and_ignore_binary_replays() {
    for rtc in [false, true] {
        let manager = UsbSerialManager::new();
        let wire = connect(&manager, 1, true);
        let mut start = begin(STREAM);
        let fields = start.as_object_mut().unwrap();
        fields.remove("pttStream");
        fields.remove("pttBinary");
        if rtc {
            fields.remove("voiceFeedbackToken");
            start["conversation"] = true.into();
            start["conversationSessionId"] = "rtc".into();
        }
        let id = &start["sessionId"];
        let checksum = format!("{:016x}", hash(OFFSET, &pcm(0)));
        let chunk = json!({"sessionId":id,"seq":0,"data":STANDARD.encode(pcm(0)),
            "checksum":checksum,"bytes":640,"aec":rtc,"conversationSessionId":start["conversationSessionId"]});
        let finish = json!({"sessionId":id,"chunks":1,"bytes":640,"durationMs":20,
            "checksum":checksum,"reason":"released"});
        let mut input = json_line("audio/begin", start.clone(), false);
        input.extend(frame(STREAM, 4));
        input.extend(json_line("audio/chunk", chunk.clone(), false));
        input.extend(json_line("audio/end", finish.clone(), false));
        let (mut events, active) = receive(&manager, 1, Some(NONCE), Cursor::new(input));
        assert!(!active);
        wire.silent();
        if !rtc {
            verify(events.clone(), "1", 1);
        }
        for (_, p) in &mut events {
            p.as_object_mut().unwrap().remove("_nativeUsbScope");
        }
        assert_eq!(
            events,
            vec![
                ("audio/begin".into(), start),
                ("audio/chunk".into(), chunk),
                ("audio/end".into(), finish)
            ]
        );
    }
}

#[test]
fn legacy_recording_with_begin_before_button_edge_only_opens_asr_on_home() {
    for (feedback, page, admit) in [
        (true, "app", false),
        (true, "main", false),
        (false, "main", true),
        (false, "app", false),
        (false, "wifi", false),
    ] {
        let manager = UsbSerialManager::new();
        let wire = connect(&manager, 1, false);
        if !feedback {
            manager
                .connection
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .capabilities
                .as_object_mut()
                .unwrap()
                .remove("voiceFeedback");
            manager.activate_memory_test_connection();
        }
        let mut start = begin(STREAM);
        for k in ["pttStream", "pttBinary", "voiceFeedbackToken"] {
            start.as_object_mut().unwrap().remove(k);
        }
        let id = &start["sessionId"];
        let checksum = format!("{:016x}", hash(OFFSET, &pcm(0)));
        let mut input = json_line("audio/begin", start.clone(), false);
        input.extend(json_line(
            "audio/chunk",
            json!({"sessionId":id,"seq":0,"bytes":640,
            "data":STANDARD.encode(pcm(0)),"checksum":checksum}),
            false,
        ));
        input.extend(json_line(
            "input/event",
            json!({"action":"voice_ptt","event":"button.sw1.hold",
            "control":"key.1","context":page,"handledLocally":true,
            "boardDeviceId":BOARD,"gesture":"hold_start","seq":7}),
            true,
        ));
        input.extend(json_line(
            "audio/end",
            json!({"sessionId":id,"chunks":1,"bytes":640,
            "reason":"released","checksum":checksum}),
            false,
        ));
        let (events, active) = receive(&manager, 1, Some(NONCE), Cursor::new(input));
        assert!(!active);
        wire.silent();
        let mut relay = UsbAudioRelay::default();
        relay.configure_scoped(true, 50001, false, BOARD, "1", BOOT);
        let mut topics = Vec::new();
        for (topic, payload) in events {
            relay.handle_scoped(&topic, &payload, BOARD, "1", BOOT);
            topics.push(topic);
        }
        assert_eq!(relay.take_completed().is_some(), admit);
        if admit {
            assert_eq!(
                topics,
                ["audio/begin", "audio/chunk", "input/event", "audio/end"]
            );
        } else {
            assert_eq!(topics, ["input/event"]);
        }
    }
}

#[test]
fn binary_cancelled_end_is_not_a_transport_error_or_completed_capture() {
    let manager = UsbSerialManager::new();
    let wire = connect(&manager, 1, true);
    let mut input = json_line("audio/begin", begin(STREAM), true);
    input.extend(frame(STREAM, 0));
    let cancel = json_line(
        "audio/end",
        json!({"sessionId":format!("mic-{STREAM}"),
        "boardDeviceId":BOARD,"pttStream":format!("{STREAM:016x}"),"reason":"cancelled",
        "chunks":1,"bytes":640,"checksum":format!("{:016x}",hash(OFFSET,&pcm(0)))}),
        true,
    );
    input.extend(cancel.repeat(2));
    input.extend(end(STREAM, 1));
    let (events, active) = receive(&manager, 1, Some(NONCE), Cursor::new(input));
    assert!(!active);
    wire.silent();
    assert_eq!(events.len(), 3);
    let mut relay = UsbAudioRelay::default();
    relay.configure_scoped(true, 50001, false, BOARD, "1", BOOT);
    for (topic, payload) in events {
        let result = relay.handle_scoped(&topic, &payload, BOARD, "1", BOOT);
        if topic == "audio/error" {
            assert_eq!(result.unwrap()["phase"], "cancelled");
        } else {
            assert!(matches!(topic.as_str(), "audio/begin" | "audio/chunk"));
        }
    }
    assert!(relay.take_completed().is_none());
}

#[test]
fn usb_voice_feedback_keeps_draft_outcomes_and_rejects_stale_peers() {
    use crate::device_voice_feedback::{display, Projection, DRAFT_UNCONFIRMED, TOPIC};

    for (phase, code, outcome, inserted) in [
        ("draft_inserted", "", Some("inserted"), true),
        ("draft_posted", "", Some("posted"), false),
        ("draft_released", "", Some("retained"), true),
        ("error", DRAFT_UNCONFIRMED, Some("unconfirmed"), false),
        ("cancelled", "", None, true),
        ("submit_unknown", "", None, true),
        ("draft_ready", "", None, true),
    ] {
        let manager = UsbSerialManager::new();
        let wire = connect(&manager, 42, true);
        let packet = Projection {
            board: BOARD,
            boot: BOOT,
            capture: "mic-7",
            token: 7,
            revision: 3,
            display: display(phase, "原文", code),
            inserted: true,
        }
        .payload()
        .unwrap();
        assert!(manager.send_voice_feedback(BOARD, 41, &packet).is_err());
        wire.silent();
        manager.send_voice_feedback(BOARD, 42, &packet).unwrap();
        let message = wire.request();
        assert_eq!(message["topic"], TOPIC);
        let payload = &message["payload"];
        assert_eq!(payload["phase"], if outcome.is_some() { "submit_unknown" } else { phase });
        assert_eq!(payload.get("draftOutcome").map(|v| v.as_str().unwrap()), outcome);
        assert_eq!(payload["draftInserted"], inserted);
        assert_eq!(payload["captureId"], "mic-7");
        assert_eq!(payload["token"], 7);
    }
}
