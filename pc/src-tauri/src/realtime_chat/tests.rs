include!("../realtime_aec_ingress_tests.rs");
#[test]
fn usb_realtime_input_rejects_foreign_or_retired_connection() {
    use super::*;
    let boot = "0123456789abcdef";
    let event = json!({"boardDeviceId":"board-a", "_nativeUsbScope":{
        "boardDeviceId":"board-a", "connectionId":"7", "bootId":boot, "runtime":"esp-p4"}});
    assert!(realtime_usb_input_matches("board-a", "7", boot, &event));
    assert!(!realtime_usb_input_matches("board-b", "7", boot, &event));
    assert!(!realtime_usb_input_matches("board-a", "8", boot, &event));
    assert!(!realtime_usb_input_matches(
        "board-a",
        "7",
        "1123456789abcdef",
        &event
    ));
    assert!(!realtime_usb_input_matches(
        "board-a",
        "7",
        boot,
        &json!({"boardDeviceId":"board-a"})
    ));
    let mut wrong = event.clone();
    wrong["boardDeviceId"] = json!("board-b");
    assert!(!realtime_usb_input_matches("board-a", "7", boot, &wrong));
    assert!(!realtime_usb_input_matches("board-a", "0", boot, &event));
}
#[test]
fn interruption_keeps_displayed_question_without_claiming_it_was_completed() {
    let mut history = Vec::new();
    let mut conversation = crate::desktop_agent::Conversation::default();
    super::remember_interrupted_reply(
        &mut history,
        &mut conversation,
        "安装Chrome",
        "要交给桌面助手安装吗？",
    );
    assert_eq!(history[0].content, "安装Chrome");
    assert!(history[1].content.contains("要交给桌面助手安装吗？"));
    assert!(history[1].content.contains("不能据此推断执行结果"));
    assert_eq!(
        history[2].role,
        crate::persona_llm::interruption_turn().role
    );
    let mut empty = Vec::new();
    super::remember_interrupted_reply(&mut empty, &mut conversation, "安装Chrome", "");
    assert_eq!(empty.len(), 2);
}
#[test]
fn typed_pcm_preserves_usb_wire_contract() {
    use super::*;
    let (topic, body) = PlaybackFrame::Pcm {
        seq: 17,
        bytes: &[0, 128, 255, 127],
    }
    .usb_payload("turn");
    assert_eq!(topic, "audio/play_chunk");
    assert_eq!(
        body,
        json!({"sessionId":"turn","seq":17,"bytes":4,"data":"AID/fw=="})
    );
}

#[test]
fn output_gain_is_global_and_applies_once_even_to_already_queued_pcm() {
    use super::*;
    let (session, _) = routing_session();
    let raw: Vec<u8> = [10000i16, -10000, 0]
        .iter()
        .flat_map(|s| s.to_le_bytes())
        .collect();
    session.set_playback_volume(&VoiceSpec {
        volume: 0.3,
        ..Default::default()
    });
    let (quiet, gain) = playback_pcm(&session, &raw);
    assert_eq!(gain, 0.3);
    assert_eq!(
        quiet,
        [3000i16, -3000, 0]
            .iter()
            .flat_map(|s| s.to_le_bytes())
            .collect::<Vec<_>>()
    );
    session.set_playback_volume(&VoiceSpec {
        volume: 1.0,
        ..Default::default()
    });
    assert_eq!(playback_pcm(&session, &raw).0, raw);
    // An unrelated persona save must not restore its legacy per-pet gain.
    let update = RealtimeChatStartInput {
        board_device_id: "board".into(),
        appearance_id: "".into(),
        display_name: "pet".into(),
        system_prompt: "prompt".into(),
        greeting: "".into(),
        voice: VoiceSpec {
            volume: 1.5,
            ..Default::default()
        },
    };
    queue_persona_update(&session, update).unwrap();
    assert_eq!(session.playback_volume(), 1.0);
}
fn routing_session() -> (super::Session, tokio::sync::mpsc::Receiver<super::Input>) {
    use super::*;
    let (input, rx) = mpsc::channel(8);
    (
        Session {
            id: "rtc-new".into(),
            board_device_id: "board".into(),
            transport: None,
            wifi: None,
            capture_stream: Mutex::new(None),
            audio_egress: Mutex::new(()),
            audio_requests: Arc::new(Mutex::new({
                let mut r = audio_ack::Requests::default();
                r.playback(Some("rtc-new-turn")).unwrap();
                r
            })),
            cancelled: AtomicBool::new(false),
            duplex: AtomicBool::new(true),
            capture_armed: AtomicBool::new(false),
            capture_ready: AtomicBool::new(false),
            stop_notify: tokio::sync::Notify::new(),
            input,
            status: Mutex::new(RealtimeChatStatus {
                active: true,
                ..Default::default()
            }),
            completed_playback: Mutex::new(String::new()),
            pending_persona: Mutex::new(None),
            playback_volume: AtomicU32::new(1.0f32.to_bits()),
            corrupt_capture_streak: AtomicU32::new(0),
        },
        rx,
    )
}

#[test]
fn local_dismissal_only_releases_matching_unconfirmed_owner_without_faking_stop() {
    use super::*;
    let (session, _rx) = routing_session();
    assert!(!dismiss_unconfirmed(&session, &session.id));
    session.cancelled.store(true, Ordering::Release);
    assert!(!dismiss_unconfirmed(&session, &session.id));
    session.status.lock().unwrap().state = "stop_unconfirmed".into();
    assert!(!dismiss_unconfirmed(&session, "rtc-previous"));
    assert!(dismiss_unconfirmed(&session, &session.id));
    assert!(!dismiss_unconfirmed(&session, &session.id));
    let status = session.status.lock().unwrap();
    assert_eq!(status.device_stop_state, "user_dismissed_unconfirmed");
    assert!(!status.active);
    assert!(!session.audio_requests.lock().unwrap().stopped());
}

#[test]
fn starting_again_without_the_original_link_preserves_unconfirmed_stop() {
    use super::*;
    let (session, _rx) = routing_session();
    session.cancelled.store(true, Ordering::Release);
    {
        let mut status = session.status.lock().unwrap();
        status.state = "stop_unconfirmed".into();
        status.error = "设备停止尚未确认。".into();
    }
    assert!(require_previous_stop(&session).is_err());
    {
        let status = session.status.lock().unwrap();
        assert!(status.active);
        assert_eq!(status.state, "stop_unconfirmed");
        assert_eq!(status.error, "设备停止尚未确认。");
    }
    assert!(dismiss_unconfirmed(&session, &session.id));
    assert!(require_previous_stop(&session).is_ok());
    assert!(!session.audio_requests.lock().unwrap().stopped());
}

#[test]
fn verified_reboot_releases_only_the_old_unconfirmed_session() {
    use super::*;
    let (session, _rx) = routing_session();
    let boot = "0123456789abcdef";
    let mut current: UsbConnectionStatus = serde_json::from_value(json!({
        "connected": true, "boardDeviceId": session.board_device_id,
        "runtime": "esp-p4", "connectionId": "2", "bootId": boot,
        "portName": "", "transport": "usb", "deviceModel": "", "firmware": "",
        "wireProtocol": "", "capabilities": null
    }))
    .unwrap();
    session.cancelled.store(true, Ordering::Release);
    {
        let mut status = session.status.lock().unwrap();
        status.state = "stop_unconfirmed".into();
        status.error = "设备音频传输失败".into();
    }
    assert!(!retire_stop_after_device_reboot(&session, boot, &current)); // USB reopen alone.
    current.boot_id = "fedcba9876543210".into();
    current.connected = false;
    assert!(!retire_stop_after_device_reboot(&session, boot, &current));
    current.connected = true;
    current.board_device_id = "other-board".into();
    assert!(!retire_stop_after_device_reboot(&session, boot, &current));
    current.board_device_id = session.board_device_id.clone();
    session.status.lock().unwrap().state = "stopping".into();
    assert!(!retire_stop_after_device_reboot(&session, boot, &current));
    session.status.lock().unwrap().state = "stop_unconfirmed".into();
    assert!(retire_stop_after_device_reboot(&session, boot, &current));
    assert!(!retire_stop_after_device_reboot(&session, boot, &current));
    let status = session.status.lock().unwrap();
    assert!(!status.active);
    assert_eq!(status.state, "ended");
    assert_eq!(status.device_stop_state, "device_reboot_verified");
    assert!(status.error.is_empty());
    assert!(!session.audio_requests.lock().unwrap().stopped()); // Never fabricate an ACK.
}

#[test]
fn audio_egress_serializes_admitted_write_before_once_terminal_pair() {
    use super::*;
    let (session, _rx) = routing_session();
    let session = Arc::new(session);
    let writes = Arc::new(Mutex::new(Vec::<String>::new()));
    let (entered_tx, entered_rx) = std_mpsc::channel();
    let (resume_tx, resume_rx) = std_mpsc::channel();
    let old = session.clone();
    let old_writes = writes.clone();
    let ordinary = std::thread::spawn(move || {
        with_ordinary_audio_egress(&old, || {
            assert!(old.audio_requests.try_lock().is_ok());
            entered_tx.send(()).unwrap();
            resume_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            old_writes.lock().unwrap().push("ordinary".into());
            Ok(())
        })
    });
    entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(session.audio_egress.try_lock().is_err());
    session.cancelled.store(true, Ordering::SeqCst);
    let terminal = session.clone();
    let terminal_writes = writes.clone();
    let (starting_tx, starting_rx) = std_mpsc::channel();
    let finisher = std::thread::spawn(move || {
        starting_tx.send(()).unwrap();
        attempt_terminal_controls(&terminal, |kind, id| {
            assert!(terminal.audio_requests.try_lock().is_ok()); // RX may acquire requests during TX.
            terminal_writes.lock().unwrap().push(kind.topic().into());
            route_session_audio(
                &terminal,
                "protocol/ack",
                &json!({"requestTopic":kind.topic(),"requestId":id,"ok":true}),
            );
            Ok(())
        })
    });
    starting_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    resume_tx.send(()).unwrap();
    ordinary.join().unwrap().unwrap();
    assert!(finisher.join().unwrap().unwrap());
    assert_eq!(
        *writes.lock().unwrap(),
        vec!["ordinary", "audio/play_flush", "audio/conversation"]
    );
    assert!(session.audio_requests.lock().unwrap().terminal_acks());
    assert!(
        !attempt_terminal_controls(&session, |_, _| panic!("terminal pair must stay once"))
            .unwrap()
    );
}
#[test]
fn audio_egress_rejects_pre_gate_old_sender_after_terminal_even_without_cancel_flag() {
    use super::*;
    for cancel in [false, true] {
        let (session, _rx) = routing_session();
        let session = Arc::new(session);
        let writes = Arc::new(Mutex::new(Vec::<String>::new()));
        let (ready_tx, ready_rx) = std_mpsc::channel();
        let (resume_tx, resume_rx) = std_mpsc::channel();
        let old = session.clone();
        let old_writes = writes.clone();
        let ordinary = std::thread::spawn(move || {
            ready_tx.send(()).unwrap();
            resume_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            with_ordinary_audio_egress(&old, || {
                old_writes.lock().unwrap().push("stale".into());
                Ok(())
            })
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        session.cancelled.store(cancel, Ordering::SeqCst);
        assert!(attempt_terminal_controls(&session, |kind, _| {
            writes.lock().unwrap().push(kind.topic().into());
            Ok(())
        })
        .unwrap());
        resume_tx.send(()).unwrap();
        assert!(ordinary.join().unwrap().is_err());
        assert_eq!(
            *writes.lock().unwrap(),
            vec!["audio/play_flush", "audio/conversation"]
        );
    }
}
#[test]
fn terminal_writes_are_once_and_independent_of_full_normal_window_and_cancelled_ack_is_consumed() {
    use super::*;
    let (session, _rx) = routing_session();
    for _ in 0..audio_ack::MAX_PENDING {
        session
            .audio_requests
            .lock()
            .unwrap()
            .issue(&session.id, "audio/play_chunk", "rtc-new-turn")
            .unwrap();
    }
    session.cancelled.store(true, Ordering::SeqCst);
    session.status.lock().unwrap().error = "first-cause".into();
    let mut writes = Vec::new();
    assert!(attempt_terminal_controls(&session, |kind, id| {
        writes.push(kind);
        // Real route ACK delivery interleaves before writer return, with
        // cancellation already set and the ordinary table completely full.
        route_session_audio(
            &session,
            "protocol/ack",
            &json!({"requestTopic":kind.topic(),"requestId":id,"ok":true}),
        );
        Ok(())
    })
    .unwrap());
    assert_eq!(
        writes,
        vec![audio_ack::Terminal::Flush, audio_ack::Terminal::Disable]
    );
    assert!(!attempt_terminal_controls(&session, |_, _| panic!("no second terminal TX")).unwrap());
    assert!(session.audio_requests.lock().unwrap().terminal_acks());
    assert!(!session.audio_requests.lock().unwrap().stopped());
    assert_eq!(session.status.lock().unwrap().error, "first-cause");
    assert!(session.audio_requests.lock().unwrap().claim_probe());
    session.audio_requests.lock().unwrap().probe_written(true);
    route_session_audio(
        &session,
        "audio/status",
        &json!({"active":false,"conversation":false,"playbackActive":false,"streamActive":false,"conversationSessionId":""}),
    );
    assert!(!session.audio_requests.lock().unwrap().stopped());
    route_session_audio(
        &session,
        "protocol/ack",
        &json!({"requestTopic":"audio/query","requestId":format!("{}-stop-observe",session.id),"sessionId":session.id,"ok":true}),
    );
    assert!(!session.audio_requests.lock().unwrap().stopped());
    for (id, owner) in [("rtc-old-stop-observe", "rtc-new"), ("rtc-new-stop-observe", "rtc-old"),
                        ("rtc-new-stop-observe","rtc-new")] {
        route_session_audio(&session, "audio/status", &json!({
            "active":false,"capturePending":false,"conversation":false,"playbackActive":false,
            "streamActive":false,"conversationSessionId":"","requestId":id,"querySessionId":owner
        }));
        assert_eq!(session.audio_requests.lock().unwrap().stopped(), id == "rtc-new-stop-observe" && owner == "rtc-new");
    }
}
#[test]
fn player_begin_and_flush_retire_old_epoch_ack_before_replacement_utterance() {
    use super::*;
    let (session, _rx) = routing_session();
    session.capture_armed.store(true, Ordering::SeqCst);
    let (player, _commands) = Player::channel(session.audio_requests.clone());
    player.send(PlayerCmd::Begin("rtc-new-a".into())).unwrap();
    let old = session
        .audio_requests
        .lock()
        .unwrap()
        .issue(&session.id, "audio/play_chunk", "rtc-new-a")
        .unwrap();
    player.send(PlayerCmd::Flush).unwrap();
    player.send(PlayerCmd::Begin("rtc-new-b".into())).unwrap();
    let current = session
        .audio_requests
        .lock()
        .unwrap()
        .issue(&session.id, "audio/play_chunk", "rtc-new-b")
        .unwrap();
    route_session_audio(
        &session,
        "protocol/ack",
        &json!({"requestTopic":"audio/play_chunk","requestId":old,"ok":false,"code":"audio_chunk_rejected"}),
    );
    assert!(!session.cancelled.load(Ordering::SeqCst));
    route_session_audio(
        &session,
        "protocol/ack",
        &json!({"requestTopic":"audio/play_chunk","requestId":current,"ok":false,"code":"audio_chunk_rejected"}),
    );
    assert!(session.cancelled.load(Ordering::SeqCst));
    assert_eq!(
        session.status.lock().unwrap().reason,
        "device_protocol_error"
    );
}
#[test]
fn foreign_notes_stop_ack_cannot_cancel_new_realtime_session() {
    use super::*;
    let (session, _rx) = routing_session();
    session.capture_armed.store(true, Ordering::SeqCst);
    let payload = json!({"requestTopic":"audio/control","requestId":"notes-old-stop","ok":false,"code":"audio_control_failed"});
    route_session_audio(&session, "protocol/ack", &payload);
    assert!(!session.cancelled.load(Ordering::SeqCst));
    assert!(session.status.lock().unwrap().reason.is_empty());
}

#[test]
fn issued_malformed_optional_audio_ack_fails_closed_but_foreign_receipts_do_not_consume() {
    use super::*;
    for field in ["sessionId", "conversationSessionId"] {
        for invalid in [Value::Null, json!(true), json!(7), json!([]), json!({})] {
            // Exact actual current-round request, not inferred from topic
            // or prefix. Current ACKs may omit the fields; present bad
            // types are not absence, for both success and failure ACKs.
            for ok in [true, false] {
                let (session, _rx) = routing_session();
                session.capture_armed.store(true, Ordering::SeqCst);
                let id = session
                    .audio_requests
                    .lock()
                    .unwrap()
                    .issue(&session.id, "audio/play_chunk", "rtc-new-turn")
                    .unwrap();
                let mut receipt = json!({"requestTopic":"audio/play_chunk","requestId":id,"ok":ok});
                receipt[field] = invalid.clone();
                assert!(route_session_audio(&session, "protocol/ack", &receipt));
                assert!(
                    session.cancelled.load(Ordering::SeqCst),
                    "current malformed {field} ok={ok}"
                );
                assert_eq!(
                    session.status.lock().unwrap().reason,
                    "device_protocol_ack_invalid"
                );
                assert_eq!(
                    session.audio_requests.lock().unwrap().accept(
                        &session.id,
                        "audio/play_chunk",
                        &id,
                        None,
                        None
                    ),
                    audio_ack::Receipt::Unmatched
                );
                let saved = session.status.lock().unwrap().error.clone();
                route_session_audio(
                    &session,
                    "protocol/ack",
                    &json!({"requestTopic":"audio/play_chunk","requestId":id,"ok":false,"code":"audio_chunk_rejected"}),
                );
                assert_eq!(
                    session.status.lock().unwrap().reason,
                    "device_protocol_ack_invalid"
                );
                assert_eq!(session.status.lock().unwrap().error, saved);
            }
            // A foreign ID and a mismatched issued topic with the same bad
            // field cannot consume/kill the current round. A subsequent
            // genuine current rejection must still take the fail-closed path.
            let (session, _rx) = routing_session();
            session.capture_armed.store(true, Ordering::SeqCst);
            let id = session
                .audio_requests
                .lock()
                .unwrap()
                .issue(&session.id, "audio/play_chunk", "rtc-new-turn")
                .unwrap();
            for (topic, key) in [
                ("audio/play_chunk", "rtc-old-a1"),
                ("audio/play_begin", id.as_str()),
                ("audio/control", id.as_str()),
            ] {
                let mut receipt = json!({"requestTopic":topic,"requestId":key,"ok":false});
                receipt[field] = invalid.clone();
                route_session_audio(&session, "protocol/ack", &receipt);
                assert!(
                    !session.cancelled.load(Ordering::SeqCst),
                    "foreign malformed {field} topic={topic}"
                );
            }
            route_session_audio(
                &session,
                "protocol/ack",
                &json!({"requestTopic":"audio/play_chunk","requestId":id,"ok":false,"code":"audio_chunk_rejected"}),
            );
            assert!(session.cancelled.load(Ordering::SeqCst));
            assert_eq!(
                session.status.lock().unwrap().reason,
                "device_protocol_error"
            );
        }
    }
}

#[test]
fn only_issued_current_audio_ack_fails_closed_and_success_cannot_be_replayed() {
    use super::*;
    let (session, _rx) = routing_session();
    session.capture_armed.store(true, Ordering::SeqCst);
    let id = session
        .audio_requests
        .lock()
        .unwrap()
        .issue(&session.id, "audio/play_chunk", "rtc-new-turn")
        .unwrap();
    for payload in [
        json!({"requestTopic":"audio/play_chunk","requestId":"rtc-old-a1","ok":false}),
        json!({"requestTopic":"audio/play_begin","requestId":id,"ok":false}),
        json!({"requestTopic":"audio/play_chunk","requestId":id,"sessionId":"rtc-old-turn","ok":false}),
    ] {
        route_session_audio(&session, "protocol/ack", &payload);
        assert!(!session.cancelled.load(Ordering::SeqCst));
    }
    route_session_audio(
        &session,
        "protocol/ack",
        &json!({"requestTopic":"audio/play_chunk","requestId":id,"ok":true}),
    );
    route_session_audio(
        &session,
        "protocol/ack",
        &json!({"requestTopic":"audio/play_chunk","requestId":id,"ok":false}),
    );
    assert!(!session.cancelled.load(Ordering::SeqCst));
    let current = session
        .audio_requests
        .lock()
        .unwrap()
        .issue(&session.id, "audio/play_chunk", "rtc-new-turn")
        .unwrap();
    route_session_audio(
        &session,
        "protocol/ack",
        &json!({"requestTopic":"audio/play_chunk","requestId":current,"ok":false,"code":"audio_chunk_rejected"}),
    );
    assert!(session.cancelled.load(Ordering::SeqCst));
    assert_eq!(
        session.status.lock().unwrap().reason,
        "device_protocol_error"
    );
    assert!(!session.status.lock().unwrap().error.is_empty());
}

fn rtc_chunk(id: &str, seq: u64, value: u8) -> Value {
    use crate::usb_audio::{fnv1a64_update, FNV1A64_OFFSET};
    let pcm = [value; FRAME_BYTES];
    let checksum = fnv1a64_update(FNV1A64_OFFSET, &pcm);
    json!({"conversationSessionId":"rtc-new","sessionId":id,
        "aec":true,"vadSpeech":true,"data":BASE64.encode(pcm),
        "seq":seq,"bytes":FRAME_BYTES,"checksum":format!("{checksum:016x}")})
}

#[test]
fn realtime_usb_integrity_precedes_capture_ready_and_binding() {
    for (key, bad) in [
        ("seq", json!(-1)),
        ("seq", json!("0")),
        ("seq", Value::Null),
        ("seq", json!(u32::MAX as u64 + 1)),
        ("seq", json!(0.5)),
        ("bytes", json!(639)),
        ("bytes", json!("640")),
        ("bytes", Value::Null),
        ("checksum", json!("0000000000000000")),
        ("checksum", json!(123)),
        ("checksum", json!("0")),
        ("checksum", Value::Null),
        ("sessionId", json!(100)),
        ("data", json!(BASE64.encode([2u8; FRAME_BYTES]))),
    ] {
        let (session, mut rx) = routing_session();
        session.capture_armed.store(true, Ordering::SeqCst);
        let mut invalid = rtc_chunk("bad", 0, 1);
        invalid[key] = bad;
        assert!(route_session_audio(&session, "audio/chunk", &invalid));
        assert!(rx.try_recv().is_err(), "{key}");
        assert!(session.capture_stream.lock().unwrap().is_none());
        assert!(!session.capture_ready.load(Ordering::SeqCst));
        assert!(!session.cancelled.load(Ordering::SeqCst));
        assert!(route_session_audio(
            &session,
            "audio/chunk",
            &rtc_chunk("good", 7, 1)
        ));
        assert!(
            matches!(rx.try_recv(),Ok(Input::Pcm(bytes,Some(true))) if bytes==[1; FRAME_BYTES])
        );
        assert!(session.capture_ready.load(Ordering::SeqCst));
        assert_eq!(session.corrupt_capture_streak.load(Ordering::Relaxed), 0);
        let active = session.capture_stream.lock().unwrap();
        let stream = active.as_ref().unwrap();
        assert_eq!(stream.id, "good");
        assert_eq!((stream.next_seq, stream.missing), (Some(8), 0));
    }
}

#[test]
fn realtime_usb_tracks_gaps_without_silence_replay_or_cross_session_rewind() {
    let (s, mut rx) = routing_session();
    s.capture_armed.store(true, Ordering::SeqCst);
    let begin = json!({"conversationSessionId":"rtc-new","sessionId":"mic"});
    assert!(route_session_audio(&s, "audio/begin", &begin));
    let first = rtc_chunk("mic", 1, 11);
    assert!(route_session_audio(&s, "audio/chunk", &first));
    assert!(route_session_audio(&s, "audio/begin", &begin));
    assert!(route_session_audio(&s, "audio/chunk", &first));
    let wrong = rtc_chunk("other", 42, 42);
    assert!(route_session_audio(&s, "audio/begin", &wrong));
    assert!(route_session_audio(&s, "audio/chunk", &wrong));
    assert!(route_session_audio(&s, "audio/end", &wrong));
    assert!(route_session_audio(&s, "audio/error", &wrong));
    let mut old = rtc_chunk("mic", 111, 42);
    old["conversationSessionId"] = json!("rtc-old");
    assert!(route_session_audio(&s, "audio/chunk", &old));

    let mut corrupt = rtc_chunk("mic", 2, 12);
    corrupt["data"] = json!(BASE64.encode([0u8; FRAME_BYTES]));
    assert!(route_session_audio(&s, "audio/chunk", &corrupt));
    assert!(route_session_audio(
        &s,
        "audio/chunk",
        &rtc_chunk("mic", 2, 12)
    ));
    assert!(route_session_audio(
        &s,
        "audio/chunk",
        &rtc_chunk("mic", 5, 15)
    ));
    assert!(route_session_audio(
        &s,
        "audio/chunk",
        &rtc_chunk("mic", 4, 14)
    ));
    for value in [11, 12, 15] {
        assert!(
            matches!(rx.try_recv(),Ok(Input::Pcm(bytes,Some(true))) if bytes==[value;FRAME_BYTES])
        );
    }
    assert!(rx.try_recv().is_err());
    assert!(!s.cancelled.load(Ordering::SeqCst));
    {
        let active = s.capture_stream.lock().unwrap();
        let stream = active.as_ref().unwrap();
        assert_eq!(
            (stream.next_seq, stream.missing, stream.duplicates),
            (Some(6), 3, 2)
        );
    }
    assert!(route_session_audio(
        &s,
        "audio/end",
        &json!({"sessionId":"mic"})
    ));
    assert_eq!(s.status.lock().unwrap().reason, "device_capture_ended");
}

#[test]
fn realtime_usb_half_duplex_gates_delivery_without_creating_false_packet_loss() {
    let (s, mut rx) = routing_session();
    s.capture_armed.store(true, Ordering::SeqCst);
    s.duplex.store(false, Ordering::SeqCst);
    let begin = json!({"conversationSessionId":"rtc-new","sessionId":"mic"});
    assert!(route_session_audio(&s, "audio/begin", &begin));
    let raw = |seq| {
        let mut p = rtc_chunk("mic", seq, seq as u8);
        p["aec"] = json!(false);
        p.as_object_mut().unwrap().remove("vadSpeech");
        p
    };
    s.status.lock().unwrap().state = "listening".into();
    assert!(route_session_audio(&s, "audio/chunk", &raw(0)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(_, None))));
    s.status.lock().unwrap().state = "thinking".into();
    let mut damaged = raw(1);
    damaged["checksum"] = json!("bad");
    assert!(route_session_audio(&s, "audio/chunk", &damaged));
    assert_eq!(s.corrupt_capture_streak.load(Ordering::Relaxed), 1);
    for seq in 1..=65 {
        assert!(route_session_audio(&s, "audio/chunk", &raw(seq)));
    }
    assert_eq!(s.corrupt_capture_streak.load(Ordering::Relaxed), 0);
    assert!(rx.try_recv().is_err() && !s.cancelled.load(Ordering::SeqCst));
    s.status.lock().unwrap().state = "listening".into();
    assert!(route_session_audio(&s, "audio/begin", &begin));
    assert!(route_session_audio(&s, "audio/chunk", &raw(65)));
    assert!(route_session_audio(&s, "audio/chunk", &raw(66)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, None)) if p == [66; FRAME_BYTES]));
    assert!(rx.try_recv().is_err());
    {
        let active = s.capture_stream.lock().unwrap();
        let stream = active.as_ref().unwrap();
        assert_eq!((stream.next_seq, stream.missing, stream.duplicates), (Some(67), 0, 1));
    }
    // A real gap spanning the switch must not reintroduce gated audio.
    s.status.lock().unwrap().state = "speaking".into();
    assert!(route_session_audio(&s, "audio/chunk", &raw(117)));
    s.status.lock().unwrap().state = "listening".into();
    assert!(route_session_audio(&s, "audio/chunk", &raw(118)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, None)) if p == [118; FRAME_BYTES]));
    assert!(rx.try_recv().is_err());
    assert_eq!(s.capture_stream.lock().unwrap().as_ref().unwrap().missing, 50);
}

#[test]
fn realtime_usb_isolated_sequence_spike_cannot_stall_or_replay_pcm() {
    let (s, mut rx) = routing_session();
    s.capture_armed.store(true, Ordering::SeqCst);
    // Takeover starts at the first verified packet even without a begin.
    assert!(route_session_audio(&s, "audio/chunk", &rtc_chunk("mic", 100, 1)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, _)) if p == [1; FRAME_BYTES]));
    for seq in [9101, 9101, u32::MAX as u64] {
        assert!(route_session_audio(&s, "audio/chunk", &rtc_chunk("mic", seq, 2)));
    }
    assert!(rx.try_recv().is_err());
    assert!(route_session_audio(&s, "audio/chunk", &rtc_chunk("mic", 102, 3)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, _)) if p == [3; FRAME_BYTES]));
    assert!(rx.try_recv().is_err());
    let active = s.capture_stream.lock().unwrap();
    let stream = active.as_ref().unwrap();
    assert_eq!((stream.next_seq, stream.missing, stream.duplicates), (Some(103), 1, 1));
    assert!(stream.pending_jump.is_none());
}

#[test]
fn realtime_usb_large_gap_requires_a_verified_successor_and_keeps_both_frames() {
    let (s, mut rx) = routing_session();
    s.capture_armed.store(true, Ordering::SeqCst);
    let begin = json!({"conversationSessionId":"rtc-new","sessionId":"mic"});
    assert!(route_session_audio(&s, "audio/begin", &begin));
    // 49 missing packets still pass immediately. At 50 we wait for one more.
    assert!(route_session_audio(&s, "audio/chunk", &rtc_chunk("mic", 49, 1)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, _)) if p == [1; FRAME_BYTES]));
    let mut first = rtc_chunk("mic", 100, 2);
    first["vadSpeech"] = json!(false);
    assert!(route_session_audio(&s, "audio/chunk", &first));
    assert!(route_session_audio(&s, "audio/begin", &begin));
    assert!(route_session_audio(&s, "audio/chunk", &first));
    assert!(route_session_audio(&s, "audio/chunk", &rtc_chunk("other", 101, 3)));
    let mut damaged = rtc_chunk("mic", 101, 3);
    damaged["checksum"] = json!("bad");
    assert!(route_session_audio(&s, "audio/chunk", &damaged));
    assert!(rx.try_recv().is_err());
    assert!(route_session_audio(&s, "audio/chunk", &rtc_chunk("mic", 101, 4)));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, Some(false))) if p == [2; FRAME_BYTES]));
    assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, Some(true))) if p == [4; FRAME_BYTES]));
    assert!(rx.try_recv().is_err());
    let active = s.capture_stream.lock().unwrap();
    let stream = active.as_ref().unwrap();
    assert_eq!((stream.next_seq, stream.missing, stream.duplicates), (Some(102), 99, 1));
    assert!(stream.pending_jump.is_none());
}

#[test]
fn realtime_usb_current_microphone_and_playback_errors_still_stop_the_session() {
    for id in ["mic", "rtc-new-123"] {
        let (s, _rx) = routing_session();
        s.capture_armed.store(true, Ordering::SeqCst);
        let begin = json!({"conversationSessionId":"rtc-new","sessionId":"mic"});
        assert!(route_session_audio(&s, "audio/begin", &begin));
        let error = json!({"conversationSessionId":"rtc-new","sessionId":id});
        assert!(route_session_audio(&s, "audio/error", &error));
        assert_eq!(s.status.lock().unwrap().reason, "device_audio_error");
    }
}

#[test]
fn realtime_usb_legacy_packets_work_but_verified_stream_cannot_drop_fields() {
    let (s, mut rx) = routing_session();
    s.capture_armed.store(true, Ordering::SeqCst);
    let mut legacy = rtc_chunk("mic", 0, 4);
    for key in ["bytes", "checksum", "seq"] {
        legacy.as_object_mut().unwrap().remove(key);
    }
    assert!(route_session_audio(&s, "audio/begin", &legacy));
    for _ in 0..2 {
        assert!(route_session_audio(&s, "audio/chunk", &legacy));
        assert!(matches!(rx.try_recv(),Ok(Input::Pcm(bytes,Some(true))) if bytes==[4;FRAME_BYTES]));
    }
    let current = rtc_chunk("mic", 0, 9);
    assert!(route_session_audio(&s, "audio/chunk", &current));
    assert!(rx.try_recv().is_ok());
    for (index, key) in ["bytes", "checksum", "seq"].into_iter().enumerate() {
        let mut stripped = rtc_chunk("mic", 1, 5);
        stripped.as_object_mut().unwrap().remove(key);
        assert!(route_session_audio(&s, "audio/chunk", &stripped));
        // A duplicate cannot hide a consecutive failure or repeat audio.
        assert!(route_session_audio(&s, "audio/chunk", &current));
        assert_eq!(s.cancelled.load(Ordering::SeqCst), index == 2);
        assert!(rx.try_recv().is_err());
    }
    assert_eq!(s.status.lock().unwrap().reason, "capture_frame_invalid");
}

#[test]
fn capture_routing_ignores_preentry_ptt_other_boards_and_old_timelines() {
    use super::*;
    let (session, mut rx) = routing_session();
    assert!(route_session_audio(
        &session,
        "audio/chunk",
        &json!({"aec":false})
    ));
    assert!(!session.cancelled.load(Ordering::SeqCst));
    session.capture_armed.store(true, Ordering::SeqCst);
    assert!(!route_session_audio(
        &session,
        "audio/status",
        &json!({
        "boardDeviceId":"other", "conversation":true, "audioAec":false})
    ));
    for payload in [
        json!({"conversationSessionId":"", "aec":false}),
        json!({"conversationSessionId":"rtc-old", "aec":false}),
        json!({"conversationSessionId":"rtc-old", "aec":true, "vadSpeech":true, "data":BASE64.encode(vec![0; FRAME_BYTES])}),
    ] {
        assert!(route_session_audio(&session, "audio/chunk", &payload));
    }
    assert!(route_session_audio(
        &session,
        "audio/status",
        &json!({
        "conversationSessionId":"rtc-old", "conversation":true, "audioAec":false})
    ));
    assert!(route_session_audio(
        &session,
        "audio/status",
        &json!({"conversation":false,"audioAec":false})
    ));
    assert!(!session.cancelled.load(Ordering::SeqCst));
    assert!(!session.capture_ready.load(Ordering::SeqCst));
    assert!(rx.try_recv().is_err());
}

#[test]
fn aec_preparation_waits_then_routes_only_processed_current_audio() {
    use super::*;
    let (session, mut rx) = routing_session();
    session.capture_armed.store(true, Ordering::SeqCst);
    assert!(route_session_audio(
        &session,
        "audio/status",
        &json!({
        "conversationSessionId":"rtc-new", "conversation":true,
        "audioAec":false, "audioAecPreparing":true})
    ));
    assert!(!session.cancelled.load(Ordering::SeqCst));
    assert!(!session.capture_ready.load(Ordering::SeqCst));
    assert!(route_session_audio(
        &session,
        "audio/status",
        &json!({
        "conversationSessionId":"rtc-new", "conversation":true,
        "audioAec":true, "audioAecPreparing":false})
    ));
    assert!(session.capture_ready.load(Ordering::SeqCst));
    let pcm = vec![0; FRAME_BYTES];
    assert!(route_session_audio(
        &session,
        "audio/chunk",
        &json!({
        "conversationSessionId":"rtc-new", "aec":true, "vadSpeech":false,"data":BASE64.encode(&pcm)})
    ));
    assert!(matches!(rx.try_recv(),Ok(Input::Pcm(data,Some(false))) if data==pcm));
    assert!(route_session_audio(
        &session,
        "audio/chunk",
        &json!({
        "conversationSessionId":"rtc-new", "aec":false,"data":BASE64.encode(&pcm)})
    ));
    assert!(session.cancelled.load(Ordering::SeqCst));
    assert!(rx.try_recv().is_err());
}

#[test]
fn aec_failures_are_explained_and_legacy_firmware_stays_fail_closed() {
    use super::*;
    for (reason, expected) in [
        ("init_failed", "初始化失败"),
        ("stream_reset_failed", "初始化失败"),
        ("reference_overflow", "参考缓冲溢出"),
        ("processed_queue_overflow", "处理缓冲溢出"),
        ("dsp_too_slow", "持续超时"),
    ] {
        let (session, _) = routing_session();
        session.capture_armed.store(true, Ordering::SeqCst);
        route_session_audio(
            &session,
            "audio/status",
            &json!({"conversationSessionId":"rtc-new",
            "conversation":true,"audioAec":false,"aecReason":reason}),
        );
        assert!(session.cancelled.load(Ordering::SeqCst));
        assert!(session.status.lock().unwrap().error.contains(expected));
    }
    let (session, mut rx) = routing_session();
    session.capture_armed.store(true, Ordering::SeqCst);
    route_session_audio(&session, "audio/chunk", &json!({"aec":false}));
    assert!(!session.cancelled.load(Ordering::SeqCst));
    route_session_audio(
        &session,
        "audio/status",
        &json!({"conversation":true,"audioAec":true}),
    );
    assert!(session.capture_ready.load(Ordering::SeqCst));
    route_session_audio(&session, "audio/chunk", &json!({"aec":true})); // Missing boolean VAD is invalid too.
    assert!(session.cancelled.load(Ordering::SeqCst));
    assert!(rx.try_recv().is_err());
}

#[test]
fn search_status_resets_between_turns_and_on_failure() {
    use super::*;
    let mut status = RealtimeChatStatus::default();
    update_search(&mut status, crate::web_search::Event::Started);
    assert_eq!(status.search_state, "searching");
    update_search(
        &mut status,
        crate::web_search::Event::Finished(crate::web_search::SearchResult {
            provider: "豆包".into(),
            summary: "not sent to UI".into(),
            sources: vec![crate::web_search::Source {
                url: "https://example.com".into(),
                ..Default::default()
            }],
            retrieved_at: "2026-09-22".into(),
        }),
    );
    assert_eq!(status.search_state, "completed");
    let snapshot = serde_json::to_string(&status).unwrap();
    assert!(!snapshot.contains("not sent to UI"));
    assert!(snapshot.contains("https://example.com") && snapshot.contains("searchRetrievedAt"));
    assert_eq!(status.search_sources.len(), 1);
    assert_eq!(status.search_provider, "豆包");
    clear_search(&mut status);
    assert!(status.search_state.is_empty());
    assert!(status.search_sources.is_empty() && status.search_retrieved_at.is_empty());
    update_search(
        &mut status,
        crate::web_search::Event::Failed("未授权".into()),
    );
    assert_eq!(status.search_state, "failed");
    update_search(&mut status, crate::web_search::Event::Started);
    assert!(status.search_error.is_empty());
}
use super::*;

fn fake_barge_probe(
    frames: Vec<Vec<u8>>,
    texts: &[&str],
    keep_events_open: bool,
) -> (VerifiedSpeech, impl Sized) {
    let (recognizer, sink) = StreamingSpeechRecognizer::test_sink();
    let (tx, events) = mpsc::unbounded_channel();
    for (revision, text) in texts.iter().enumerate() {
        tx.send(StreamingSpeechEvent::Partial {
            revision: revision as u64,
            text: (*text).into(),
            confidence: None,
        })
        .unwrap();
    }
    let mut stats = AsrCaptureStats::default();
    for frame in frames {
        recognizer.push_pcm(&frame).unwrap();
        stats.observe(&frame);
    }
    (
        VerifiedSpeech {
            recognizer,
            events,
            stats,
            text: String::new(),
            reply_completed: false,
            terminal: false,
        },
        (sink, if keep_events_open { Some(tx) } else { None }),
    )
}

#[test]
fn barge_in_needs_two_real_characters_or_explicit_stop() {
    for text in ["", "  ", "……！", "嗯", "啊，！", "a", "🙂🙂"] {
        assert!(!has_barge_in_text(text), "{text}");
    }
    for text in ["停", " 停！ ", "停下", "等 一 下！", "你好", "OK", "换歌"] {
        assert!(has_barge_in_text(text), "{text}");
    }
    for text in ["停", " 停！ "] {
        assert!(is_explicit_stop(text));
    }
    for text in ["", "停下", "停止音乐", "等一下", "不停", "嗯"] {
        assert!(!is_explicit_stop(text));
    }
}

#[test]
fn delayed_tail_asr_does_not_abort_the_pending_task() {
    tauri::async_runtime::block_on(async {
        let (_tx, mut rx) = mpsc::channel(1);
        let mut deferred = (0..PROCESSED_SPEECH_START_FRAMES)
            .map(|_| Input::Pcm(frame(180), Some(true)))
            .collect();
        let mut vad = Vad::new();
        vad.previous_user = "帮我添加买火车票的待办".into();
        vad.turn_started = Some(Instant::now());
        let mut guards = Vec::new();
        let completed = Arc::new(AtomicBool::new(false));
        let flag = completed.clone();
        let reply = async move {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            flag.store(true, Ordering::SeqCst);
            Ok(())
        };
        let result =
            verify_barge_in_with(reply, &mut rx, &mut deferred, &mut vad, true, |frames| {
                let (mut probe, guard) = fake_barge_probe(frames, &[], true);
                guards.push(guard);
                let (tx, events) = mpsc::unbounded_channel();
                probe.events = events;
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(950)).await;
                    let _ = tx.send(StreamingSpeechEvent::Final {
                        revision: 1,
                        text: "的待办".into(),
                        confidence: None,
                    });
                });
                Ok(probe)
            })
            .await
            .unwrap();
        assert!(result.is_none());
        assert!(completed.load(Ordering::SeqCst));
    });
}

#[test]
fn terminal_confirmation_is_handed_off_without_writing_a_closed_asr_stream() {
    tauri::async_runtime::block_on(async {
        for text in ["停", "换歌", "嗯", ""] {
            let (_tx, mut rx) = mpsc::channel(1);
            let mut deferred = (0..PROCESSED_SPEECH_START_FRAMES)
                .map(|_| Input::Pcm(frame(180), Some(true)))
                .collect();
            let mut vad = Vad::new();
            let mut guards = Vec::new();
            let result = verify_barge_in_with(
                async { Ok(()) },
                &mut rx,
                &mut deferred,
                &mut vad,
                true,
                |frames| {
                    let (mut probe, guard) = fake_barge_probe(frames, &[], false);
                    guards.push(guard);
                    let (tx, events) = mpsc::unbounded_channel();
                    probe.events = events;
                    tx.send(StreamingSpeechEvent::Final {
                        revision: 1,
                        text: text.into(),
                        confidence: None,
                    })
                    .unwrap();
                    Ok(probe)
                },
            )
            .await
            .unwrap();
            if has_barge_in_text(text) {
                let speech = result.unwrap();
                assert!(speech.terminal);
                assert_eq!(speech.text, text);
            } else {
                assert!(result.is_none());
            }
        }
    });
}

#[test]
fn failed_or_timed_out_probe_keeps_the_original_reply_running() {
    tauri::async_runtime::block_on(async {
        for failure in ["start", "stream", "timeout"] {
            let (_tx, mut rx) = mpsc::channel(1);
            let mut deferred = (0..PROCESSED_SPEECH_START_FRAMES)
                .map(|_| Input::Pcm(frame(180), Some(true)))
                .collect();
            let mut vad = Vad::new();
            let mut guards = Vec::new();
            let completed = Arc::new(AtomicBool::new(false));
            let flag = completed.clone();
            let reply = async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            };
            let result = timeout(
                BARGE_CONFIRM_TIMEOUT + Duration::from_secs(1),
                verify_barge_in_with(reply, &mut rx, &mut deferred, &mut vad, true, |frames| {
                    if failure == "start" {
                        return Err("test ASR unavailable".into());
                    }
                    let (mut probe, guard) = fake_barge_probe(frames, &[], true);
                    guards.push(guard);
                    if failure == "stream" {
                        let (tx, events) = mpsc::unbounded_channel();
                        probe.events = events;
                        tx.send(StreamingSpeechEvent::Error("test ASR closed".into()))
                            .unwrap();
                    }
                    Ok(probe)
                }),
            )
            .await
            .expect("candidate must be bounded")
            .unwrap();
            assert!(result.is_none());
            assert!(completed.load(Ordering::SeqCst));
        }
    });
}

#[tokio::test]
async fn delayed_final_backlog_survives_barge_probe_finish() {
    let (mic, mut rx) = mpsc::channel(1);
    let mut deferred: VecDeque<_> = (0..20)
        .map(|_| Input::Pcm(frame(400), Some(true)))
        .collect();
    deferred.extend((0..800).map(|_| Input::Pcm(frame(0), Some(false))));
    mic.send(Input::Pcm(frame(0), Some(false))).await.unwrap();
    let mut guards = Vec::new();
    let mut vad = Vad::new();
    let result = verify_barge_in_with(
        std::future::pending(),
        &mut rx,
        &mut deferred,
        &mut vad,
        true,
        |frames| {
            let (mut probe, guard) = fake_barge_probe(frames, &[], true);
            guards.push(guard);
            let (tx, events) = mpsc::unbounded_channel();
            probe.events = events;
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(30)).await;
                tx.send(StreamingSpeechEvent::Final {
                    revision: 1,
                    text: "停".into(),
                    confidence: None,
                })
                .unwrap();
            });
            Ok(probe)
        },
    )
    .await
    .unwrap()
    .unwrap();
    assert!(result.terminal);
    assert!(deferred.len() > 576);
    assert_eq!(mic.capacity(), 1);
}

#[test]
fn noise_and_one_character_do_not_cancel_the_reply() {
    tauri::async_runtime::block_on(async {
        for texts in [vec![], vec!["嗯", "嗯，！"]] {
            let (_tx, mut rx) = mpsc::channel(32);
            let mut deferred = (0..PROCESSED_SPEECH_START_FRAMES)
                .map(|_| Input::Pcm(frame(2500), Some(true)))
                .collect();
            let mut vad = Vad::new();
            let mut guards = Vec::new();
            let completed = Arc::new(AtomicBool::new(false));
            let flag = completed.clone();
            let reply = async move {
                flag.store(true, Ordering::SeqCst);
                Ok(())
            };
            let result =
                verify_barge_in_with(reply, &mut rx, &mut deferred, &mut vad, true, |frames| {
                    let (probe, guard) = fake_barge_probe(frames, &texts, false);
                    guards.push(guard);
                    Ok(probe)
                })
                .await
                .unwrap();
            assert!(result.is_none());
            assert!(completed.load(Ordering::SeqCst));
        }
    });
}

#[test]
fn final_two_characters_confirm_and_reuse_the_existing_asr_stream() {
    tauri::async_runtime::block_on(async {
        let (_tx, mut rx) = mpsc::channel(32);
        let mut deferred = (0..PREROLL_FRAMES)
            .map(|_| Input::Pcm(frame(180), Some(true)))
            .collect();
        let mut vad = Vad::new();
        let mut guards = Vec::new();
        let mut starts = 0;
        let reply = std::future::pending::<Result<(), String>>();
        let speech =
            verify_barge_in_with(reply, &mut rx, &mut deferred, &mut vad, true, |frames| {
                starts += 1;
                let (mut probe, guard) = fake_barge_probe(frames, &[], true);
                guards.push(guard);
                let (tx, events) = mpsc::unbounded_channel();
                probe.events = events;
                for text in ["等", "等，", "等下"] {
                    tx.send(StreamingSpeechEvent::Partial {
                        revision: 1,
                        text: text.into(),
                        confidence: None,
                    })
                    .unwrap();
                }
                tx.send(StreamingSpeechEvent::Final {
                    revision: 2,
                    text: "等下".into(),
                    confidence: None,
                })
                .unwrap();
                Ok(probe)
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(starts, 1);
        assert_eq!(speech.text, "等下");
        assert!(speech.terminal);
        assert!(!speech.reply_completed);
        assert_eq!(speech.stats.frames, PROCESSED_SPEECH_START_FRAMES);
        assert_eq!(
            deferred.len(),
            PREROLL_FRAMES - PROCESSED_SPEECH_START_FRAMES
        );
        assert!(vad.in_speech);
        assert!(speech.recognizer.push_pcm(&frame(180)).is_ok());
    });
}

#[test]
fn provisional_two_words_do_not_abort_waiting_tool_reply() {
    tauri::async_runtime::block_on(async {
        let (_tx, mut rx) = mpsc::channel(1);
        let mut deferred = (0..PROCESSED_SPEECH_START_FRAMES)
            .map(|_| Input::Pcm(frame(200), Some(true)))
            .collect();
        let mut vad = Vad::new();
        let mut guards = Vec::new();
        let completed = Arc::new(AtomicBool::new(false));
        let flag = completed.clone();
        let reply = async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            flag.store(true, Ordering::SeqCst);
            Ok(())
        };
        let result =
            verify_barge_in_with(reply, &mut rx, &mut deferred, &mut vad, true, |frames| {
                let (probe, guard) = fake_barge_probe(frames, &["你好", "谢谢"], false);
                guards.push(guard);
                Ok(probe)
            })
            .await
            .unwrap();
        assert!(result.is_none());
        assert!(completed.load(Ordering::SeqCst));
    });
}

#[test]
fn windows_style_audio_burst_without_text_does_not_cancel_or_grow_unbounded() {
    tauri::async_runtime::block_on(async {
        let (_tx, mut rx) = mpsc::channel(1);
        let mut deferred = (0..(PROCESSED_SPEECH_START_FRAMES + BARGE_CONFIRM_MAX_FRAMES))
            .map(|_| Input::Pcm(frame(2500), Some(true)))
            .collect();
        let mut vad = Vad::new();
        let mut guards = Vec::new();
        let mut starts = 0;
        let result = verify_barge_in_with(
            async { Ok(()) },
            &mut rx,
            &mut deferred,
            &mut vad,
            true,
            |frames| {
                starts += 1;
                let (probe, guard) = fake_barge_probe(frames, &[], true);
                guards.push(guard);
                Ok(probe)
            },
        )
        .await
        .unwrap();
        assert!(result.is_none());
        assert_eq!(starts, 1);
        assert!(deferred.is_empty());
    });
}

#[test]
fn single_stop_interrupts_but_late_confirmation_does_not_recancel_a_finished_reply() {
    tauri::async_runtime::block_on(async {
        for finish_first in [false, true] {
            let (_tx, mut rx) = mpsc::channel(1);
            let mut deferred = (0..PROCESSED_SPEECH_START_FRAMES)
                .map(|_| Input::Pcm(frame(180), Some(true)))
                .collect();
            let mut vad = Vad::new();
            let mut guards = Vec::new();
            let reply = async move {
                if !finish_first {
                    std::future::pending::<()>().await;
                }
                Ok(())
            };
            let result =
                verify_barge_in_with(reply, &mut rx, &mut deferred, &mut vad, true, |frames| {
                    let (mut probe, guard) = fake_barge_probe(frames, &[], true);
                    guards.push(guard);
                    let (tx, events) = mpsc::unbounded_channel();
                    probe.events = events;
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        tx.send(StreamingSpeechEvent::Partial {
                            revision: 1,
                            text: "停！".into(),
                            confidence: None,
                        })
                        .unwrap();
                    });
                    Ok(probe)
                })
                .await
                .unwrap()
                .unwrap();
            assert_eq!(result.text, "停！");
            assert_eq!(result.reply_completed, finish_first);
        }
    });
}

#[test]
fn listening_accepts_short_soft_speech_without_weakening_playback_gate() {
    let mut listening = Vad::new();
    let mut replying = Vad::new();
    for _ in 0..60 {
        listening.step_in_context(&frame(15), Some(false), VadContext::Listening);
        replying.step_with_hint(&frame(15), Some(false));
    }
    for _ in 0..(LISTENING_SPEECH_START_FRAMES - 1) {
        assert!(matches!(
            listening.step_in_context(&frame(100), Some(true), VadContext::Listening),
            VadStep::Idle
        ));
    }
    let VadStep::Start(preroll) =
        listening.step_in_context(&frame(100), Some(true), VadContext::Listening)
    else {
        panic!("soft short words must trigger while listening")
    };
    assert_eq!(preroll.len(), PREROLL_FRAMES);
    for _ in 0..50 {
        assert!(matches!(
            replying.step_with_hint(&frame(100), Some(true)),
            VadStep::Idle
        ));
    }
}

#[test]
fn listening_checks_the_latest_onset_without_counting_leading_weak_hints_as_gaps() {
    // Every frame carries device VAD. A weak lead-in must not spend the
    // following word's two dips. No weak frame supplies positive evidence.
    let mut vad = Vad::new();
    let onset = [62, 70, 111, 61, 115, 127, 81, 118, 121];
    let mut expected = Vec::new();
    for (i, amplitude) in onset.into_iter().enumerate() {
        let pcm = frame(amplitude);
        expected.push(pcm.clone());
        let step = vad.step_in_context(&pcm, Some(true), VadContext::Listening);
        if i + 1 < onset.len() {
            assert!(matches!(step, VadStep::Idle));
        } else {
            let VadStep::Start(preroll) = step else {
                panic!("valid five-of-seven onset lost")
            };
            assert_eq!(preroll, expected);
        }
    }
}

#[test]
fn listening_onsets_require_five_credible_frames_in_seven_consecutive_hints() {
    // Check all placements of weak frames, including overlapping windows.
    let high = frame(118);
    let low = frame(68);
    for pattern in 0..1024u16 {
        let mut vad = Vad::new();
        let mut accepted = 0;
        for i in 0..10 {
            let strong = pattern & (1 << i) != 0;
            if strong {
                accepted += 1;
            }
            if i >= 7 && pattern & (1 << (i - 7)) != 0 {
                accepted -= 1;
            }
            let pcm = if strong { &high } else { &low };
            let step = vad.step_in_context(pcm, Some(true), VadContext::Listening);
            assert_eq!(
                matches!(step, VadStep::Start(_)),
                accepted >= 5,
                "{pattern:010b} at {i}"
            );
            if accepted >= 5 {
                break;
            }
        }
    }
}

#[test]
fn listening_evidence_cannot_cross_a_negative_hint_reset_or_playback_tail() {
    for boundary in 0..4 {
        let mut vad = Vad::new();
        for _ in 0..4 {
            assert!(matches!(
                vad.step_in_context(&frame(112), Some(true), VadContext::Listening),
                VadStep::Idle
            ));
        }
        match boundary {
            0 => {
                vad.step_in_context(&frame(1900), Some(false), VadContext::Listening);
            }
            1 => vad.reset(),
            2 => {
                vad.step_with_hint(&frame(30), Some(false));
            }
            _ => {
                vad.reply_tail_until = Some(Instant::now() + POST_SPEAK_GUARD);
                vad.step_in_context(&frame(112), Some(false), VadContext::Listening);
                vad.reply_tail_until = None;
            }
        }
        assert!(matches!(
            vad.step_in_context(&frame(125), Some(true), VadContext::Listening),
            VadStep::Idle
        ));
    }
}

#[test]
fn effective_vad_context_restarts_only_onset_evidence_and_preserves_preroll() {
    for leaving_tail in [false, true] {
        let mut vad = Vad::new();
        let (lead, next, context, required) = if leaving_tail {
            vad.reply_tail_until = Some(Instant::now() + Duration::from_secs(10));
            (180, 112, VadContext::Listening, LISTENING_SPEECH_START_FRAMES)
        } else {
            (112, 180, VadContext::Reply, PROCESSED_SPEECH_START_FRAMES)
        };
        let mut expected = Vec::new();
        for amplitude in [lead, lead, 40, lead, lead] {
            let pcm = frame(amplitude);
            assert!(matches!(vad.step_in_context(&pcm, Some(true), VadContext::Listening), VadStep::Idle));
            expected.push(pcm);
        }
        assert_eq!((vad.speech_run, vad.soft_gap), (4, 1));
        vad.reply_tail_until = None;
        for i in 1..=required {
            let pcm = frame(next);
            let step = vad.step_in_context(&pcm, Some(true), context);
            expected.push(pcm);
            if i < required {
                assert!(matches!(step, VadStep::Idle));
                assert_eq!((vad.speech_run, vad.soft_gap), (i, 0));
            } else {
                let VadStep::Start(preroll) = step else { panic!("missing fresh onset") };
                assert_eq!(preroll, expected);
            }
        }
        let other = if leaving_tail { VadContext::Reply } else { VadContext::Listening };
        assert!(matches!(vad.step_in_context(&frame(180), Some(true), other), VadStep::Speech));
        assert_eq!(vad.speech_run, required);
    }
}

#[test]
fn processed_vad_preserves_onset_and_tolerates_brief_consonant_dip() {
    let mut vad = Vad::new();
    for _ in 0..25 {
        vad.step_with_hint(&frame(20), Some(false));
    }
    for _ in 0..4 {
        assert!(matches!(
            vad.step_with_hint(&frame(200), Some(true)),
            VadStep::Idle
        ));
    }
    for _ in 0..2 {
        assert!(matches!(
            vad.step_with_hint(&frame(65), Some(true)),
            VadStep::Idle
        ));
    }
    for _ in 0..3 {
        assert!(matches!(
            vad.step_with_hint(&frame(200), Some(true)),
            VadStep::Idle
        ));
    }
    let VadStep::Start(preroll) = vad.step_with_hint(&frame(200), Some(true)) else {
        panic!("speech-labelled energy dip must not reset the whole word")
    };
    assert_eq!(preroll.len(), PREROLL_FRAMES);
    assert_eq!(preroll[preroll.len() - 10], frame(200));
}

#[test]
fn sparse_speech_hints_and_playback_tail_do_not_trigger_soft_gate() {
    let mut vad = Vad::new();
    for _ in 0..20 {
        assert!(matches!(
            vad.step_with_hint(&frame(200), Some(true)),
            VadStep::Idle
        ));
        for _ in 0..2 {
            assert!(matches!(
                vad.step_with_hint(&frame(20), Some(true)),
                VadStep::Idle
            ));
        }
    }
    vad.reset();
    vad.reply_tail_until = Some(Instant::now() + POST_SPEAK_GUARD);
    for _ in 0..20 {
        assert!(matches!(
            vad.step_in_context(&frame(100), Some(true), VadContext::Listening),
            VadStep::Idle
        ));
    }
}

#[test]
fn listening_rejects_low_level_hints_and_short_post_playback_noise() {
    let mut vad = Vad::new();
    for _ in 0..250 {
        assert!(matches!(
            vad.step_in_context(&frame(85), Some(true), VadContext::Listening),
            VadStep::Idle
        ));
    }
    for _ in 0..3 {
        assert!(matches!(
            vad.step_in_context(&frame(114), Some(true), VadContext::Listening),
            VadStep::Idle
        ));
    }
    assert!(matches!(
        vad.step_in_context(&frame(20), Some(false), VadContext::Listening),
        VadStep::Idle
    ));
    assert!(!vad.in_speech);
}

#[test]
fn processed_vad_rejects_quiet_speech_shaped_echo_but_accepts_near_speech() {
    let mut vad = Vad::new();
    for _ in 0..150 {
        assert!(matches!(
            vad.step_with_hint(&frame(15), Some(false)),
            VadStep::Idle
        ));
    }
    for _ in 0..50 {
        assert!(matches!(
            vad.step_with_hint(&frame(40), Some(true)),
            VadStep::Idle
        ));
    }
    let mut started = false;
    for _ in 0..PROCESSED_SPEECH_START_FRAMES {
        if matches!(
            vad.step_with_hint(&frame(180), Some(true)),
            VadStep::Start(_)
        ) {
            started = true;
        }
    }
    assert!(
        started,
        "speech must remain interruptible, even at modest processed level"
    );
    assert!(matches!(
        vad.step_with_hint(&frame(45), Some(true)),
        VadStep::Speech
    ));
}

#[test]
fn processed_vad_ignores_short_onset_bursts_without_muting_sustained_speech() {
    let mut vad = Vad::new();
    for _ in 0..3 {
        for _ in 0..(PROCESSED_SPEECH_START_FRAMES - 1) {
            assert!(matches!(
                vad.step_with_hint(&frame(2500), Some(true)),
                VadStep::Idle
            ));
        }
        assert!(matches!(
            vad.step_with_hint(&frame(20), Some(false)),
            VadStep::Idle
        ));
    }
    for _ in 0..(PROCESSED_SPEECH_START_FRAMES - 1) {
        assert!(matches!(
            vad.step_with_hint(&frame(180), Some(true)),
            VadStep::Idle
        ));
    }
    assert!(matches!(
        vad.step_with_hint(&frame(180), Some(true)),
        VadStep::Start(_)
    ));
}

#[test]
fn duplex_uses_processed_vad_and_preserves_interruption_preroll() {
    tauri::async_runtime::block_on(async {
        let (tx, mut rx) = mpsc::channel(32);
        let frame = vec![20; FRAME_BYTES];
        for _ in 0..10 {
            tx.send(Input::Pcm(frame.clone(), Some(false)))
                .await
                .unwrap();
        }
        for _ in 0..(PROCESSED_SPEECH_START_FRAMES + 1) {
            tx.send(Input::Pcm(frame.clone(), Some(true)))
                .await
                .unwrap();
        }
        let dropped = Arc::new(AtomicBool::new(false));
        struct MarkDrop(Arc<AtomicBool>);
        impl Drop for MarkDrop {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let marker = MarkDrop(dropped.clone());
        let response = async move {
            let _marker = marker;
            std::future::pending::<Result<(), String>>().await
        };
        let mut vad = Vad::new();
        let frames = listen_during_reply(response, &mut rx, &mut VecDeque::new(), &mut vad, true)
            .await
            .unwrap()
            .unwrap();
        assert!(
            dropped.load(Ordering::SeqCst),
            "old generation must be cancelled"
        );
        assert_eq!(frames.len(), 10 + PROCESSED_SPEECH_START_FRAMES);
        assert!(vad.in_speech);
        assert!(
            matches!(rx.try_recv(), Ok(Input::Pcm(_, Some(true)))),
            "new speech must not be drained"
        );
        assert!(matches!(
            vad.step_with_hint(&frame, Some(true)),
            VadStep::Speech
        ));
    });
}

#[test]
fn duplex_rejects_raw_pcm_and_keeps_preroll_when_reply_finishes() {
    tauri::async_runtime::block_on(async {
        let (tx, mut rx) = mpsc::channel(8);
        let mut vad = Vad::new();
        tx.send(Input::Pcm(vec![0; FRAME_BYTES], None))
            .await
            .unwrap();
        assert!(listen_during_reply(
            std::future::pending(),
            &mut rx,
            &mut VecDeque::new(),
            &mut vad,
            true
        )
        .await
        .is_err());
        vad.step_with_hint(&vec![0; FRAME_BYTES], Some(false));
        assert!(listen_during_reply(
            async { Ok(()) },
            &mut rx,
            &mut VecDeque::new(),
            &mut vad,
            true
        )
        .await
        .unwrap()
        .is_none());
        assert_eq!(vad.preroll.len(), 1);
    });
}

#[test]
fn slow_asr_final_drains_live_queue_and_preserves_followup_speech() {
    tauri::async_runtime::block_on(async {
        let (tx, mut rx) = mpsc::channel(128);
        let (done, finished) = tokio::sync::oneshot::channel();
        let sender = tokio::spawn(async move {
            // More than the ingress capacity; simulates a slow final reply.
            for _ in 0..300 {
                tx.send(Input::Pcm(frame(15), Some(false))).await.unwrap();
            }
            for _ in 0..10 {
                tx.send(Input::Pcm(frame(800), Some(true))).await.unwrap();
            }
            // Wait for the consumer to collect every frame, without closing ingress.
            while tx.capacity() != 128 {
                tokio::task::yield_now().await;
            }
            let _ = done.send(());
            tx
        });
        let mut deferred = VecDeque::new();
        let text = await_with_capture(
            async {
                finished.await.unwrap();
                Ok("first sentence")
            },
            &mut rx,
            &mut deferred,
            true,
            FINAL_CAPTURE_LIMIT,
        )
        .await
        .unwrap();
        let _tx = sender.await.unwrap();
        assert_eq!(text, "first sentence");
        assert_eq!(deferred.len(), 310);
        let mut vad = Vad::new();
        let frames = listen_during_reply(
            async { panic!("resumed speech must be evaluated before generating a reply") },
            &mut rx,
            &mut deferred,
            &mut vad,
            true,
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(frames.len(), PREROLL_FRAMES);
        assert_eq!(deferred.len(), 10 - PROCESSED_SPEECH_START_FRAMES);
    });
}

#[test]
fn final_capture_backlog_is_bounded_and_rejects_raw_audio() {
    tauri::async_runtime::block_on(async {
        let (tx, mut rx) = mpsc::channel(2);
        let mut deferred = VecDeque::new();
        tx.send(Input::Pcm(frame(0), None)).await.unwrap();
        assert!(await_with_capture(
            std::future::pending::<Result<(), String>>(),
            &mut rx,
            &mut deferred,
            true,
            FINAL_CAPTURE_LIMIT
        )
        .await
        .is_err());
        for _ in 0..FINAL_CAPTURE_LIMIT {
            deferred.push_back(Input::Pcm(frame(0), Some(false)));
        }
        tx.send(Input::Pcm(frame(0), Some(false))).await.unwrap();
        assert!(await_with_capture(
            std::future::pending::<Result<(), String>>(),
            &mut rx,
            &mut deferred,
            true,
            FINAL_CAPTURE_LIMIT
        )
        .await
        .is_err());
        assert_eq!(deferred.len(), FINAL_CAPTURE_LIMIT);
    });
}

#[test]
fn player_moves_owned_pcm_and_preserves_queue_limits_and_epoch() {
    let (player, rx) = Player::channel(Arc::new(Mutex::new(Default::default())));
    tauri::async_runtime::block_on(async {
        let bytes = vec![42u8; 8000];
        let ptr = bytes.as_ptr();
        player.pcm_chunk(0, bytes).await.unwrap();
        assert_eq!(player.pcm_budget.available_permits(), 56000);
        match rx.recv().unwrap() {
            (0, PlayerCmd::Pcm(chunk, _permit)) => assert_eq!(chunk.as_ptr(), ptr),
            _ => panic!("expected PCM"),
        }
        assert_eq!(player.pcm_budget.available_permits(), 64000);
        player.pcm(0, &[1; 8002]).await.unwrap();
        assert!(matches!(rx.recv().unwrap(), (0, PlayerCmd::Pcm(chunk, _)) if chunk.len() == 8000));
        assert!(matches!(rx.recv().unwrap(), (0, PlayerCmd::Pcm(chunk, _)) if chunk.len() == 2));
        player.send(PlayerCmd::Flush).unwrap();
        assert!(player.pcm_chunk(0, vec![1u8; 640]).await.is_err());
        assert_eq!(player.pcm_budget.available_permits(), 64000);
    });
}

#[test]
fn playback_flush_invalidates_already_queued_pcm_and_subtitles() {
    let (player, rx) = Player::channel(Arc::new(Mutex::new(Default::default())));
    player.send(PlayerCmd::Begin("old".into())).unwrap();
    tauri::async_runtime::block_on(player.pcm(0, &[1; 640])).unwrap();
    for _ in 1..PLAYER_CONTROL_LIMIT - 2 {
        player.send(PlayerCmd::Subtitle("old".into())).unwrap();
    }
    assert!(player.send(PlayerCmd::Subtitle("overflow".into())).is_err());
    player.send(PlayerCmd::Flush).unwrap();
    player.send(PlayerCmd::Begin("new".into())).unwrap();
    assert!(player
        .enqueue(Some(0), PlayerCmd::Subtitle("late".into()))
        .is_err());
    assert_eq!(player.pcm_budget.available_permits(), 64000);
    assert!(matches!(rx.recv().unwrap(), (1, PlayerCmd::Flush)));
    assert!(matches!(rx.recv().unwrap(),(1,PlayerCmd::Begin(id)) if id=="new"));
}

#[test]
fn saved_persona_is_targeted_latest_wins_and_survives_audio_drain() {
    tauri::async_runtime::block_on(async {
        let (tx, mut rx) = mpsc::channel(128);
        let session = Session {
            id: "rtc-test".into(),
            board_device_id: "board".into(),
            transport: None,
            wifi: None,
            capture_stream: Mutex::new(None),
            audio_egress: Mutex::new(()),
            audio_requests: Arc::new(Mutex::new(Default::default())),
            cancelled: AtomicBool::new(false),
            duplex: AtomicBool::new(false),
            capture_armed: AtomicBool::new(false),
            capture_ready: AtomicBool::new(false),
            stop_notify: tokio::sync::Notify::new(),
            input: tx,
            status: Mutex::new(RealtimeChatStatus {
                active: true,
                appearance_id: "pet-a".into(),
                ..Default::default()
            }),
            completed_playback: Mutex::new(String::new()),
            pending_persona: Mutex::new(None),
            playback_volume: AtomicU32::new(1.0f32.to_bits()),
            corrupt_capture_streak: AtomicU32::new(0),
        };
        let mut current = RealtimeChatStartInput {
            board_device_id: "board".into(),
            appearance_id: "pet-a".into(),
            display_name: "old".into(),
            system_prompt: "old prompt".into(),
            greeting: "hello".into(),
            voice: VoiceSpec::default(),
        };
        let mut next = current.clone();
        next.appearance_id = "pet-b".into();
        assert!(!queue_persona_update(&session, next.clone()).unwrap());
        next.appearance_id = "pet-a".into();
        next.display_name = "new".into();
        next.voice.speaker = "new-speaker".into();
        next.voice.speed = 1.2;
        next.voice.volume = 0.8;
        assert!(queue_persona_update(&session, next.clone()).unwrap());
        next.system_prompt = "latest prompt".into();
        next.board_device_id.clear();
        assert!(queue_persona_update(&session, next).unwrap());
        session
            .input
            .try_send(Input::Pcm(vec![0; FRAME_BYTES], None))
            .unwrap();
        drain_pending(&mut rx);
        let mut tts = DoubaoTtsClient::new(crate::doubao_tts::DoubaoTtsConfig::new(
            "test", "old", "", 1.0, "",
        ));
        assert!(
            apply_pending_persona_with(&session, &mut current, &mut tts, false, |voice| {
                assert_eq!(voice.speaker, "new-speaker");
                assert_eq!(voice.speed, 1.2);
                assert_eq!(voice.volume, 0.8);
                Ok(crate::doubao_tts::DoubaoTtsConfig::new(
                    "test",
                    &voice.speaker,
                    "",
                    voice.speed(),
                    "",
                ))
            })
            .await
            .unwrap()
        );
        assert_eq!(current.system_prompt, "latest prompt");
        assert_eq!(current.display_name, "new");
        assert_eq!(current.board_device_id, "board");
        assert_eq!(current.appearance_id, "pet-a");
        let mut prompt_only = current.clone();
        prompt_only.system_prompt = "next prompt".into();
        prompt_only.voice.volume = 0.6;
        queue_persona_update(&session, prompt_only).unwrap();
        assert!(
            apply_pending_persona_with(&session, &mut current, &mut tts, false, |_| panic!(
                "unchanged voice must reuse TTS"
            ))
            .await
            .unwrap()
        );
        assert_eq!(current.voice.volume, 0.6);
        assert!(
            !apply_pending_persona_with(&session, &mut current, &mut tts, false, |_| panic!(
                "no pending update"
            ))
            .await
            .unwrap()
        );
        let mut changed_route = tts.config().clone();
        changed_route.tts_provider = "mimo".into();
        changed_route.tts_voice = "saved".into();
        assert!(
            !apply_pending_persona_with(&session, &mut current, &mut tts, true, |_| Ok(
                changed_route
            ))
            .await
            .unwrap()
        );
        assert_eq!(tts.config().tts_voice, "saved");
        session.cancelled.store(true, Ordering::SeqCst);
        assert!(!queue_persona_update(&session, current).unwrap());
    });
}

#[test]
fn closed_stream_requires_terminal_but_empty_final_preserves_displayed_partial() {
    tauri::async_runtime::block_on(async {
        let (tx, mut rx) = mpsc::unbounded_channel();
        drop(tx);
        assert!(await_final_text(&mut rx, "已经显示的语音".into())
            .await
            .is_err());
        let (tx, mut rx) = mpsc::unbounded_channel();
        tx.send(StreamingSpeechEvent::Partial {
            revision: 1,
            text: " ".into(),
            confidence: None,
        })
        .unwrap();
        tx.send(StreamingSpeechEvent::Final {
            revision: 2,
            text: "".into(),
            confidence: None,
        })
        .unwrap();
        assert_eq!(
            await_final_text(&mut rx, "停下".into()).await.unwrap(),
            "停下"
        );
        let (tx, mut rx) = mpsc::unbounded_channel();
        tx.send(StreamingSpeechEvent::Error("service failed".into()))
            .unwrap();
        drop(tx);
        assert!(await_final_text(&mut rx, "partial".into()).await.is_err());
    });
}

#[test]
fn cancellation_survives_microphone_queue_drain() {
    let (tx, mut rx) = mpsc::channel(128);
    let session = Session {
        id: "rtc-test".into(),
        board_device_id: "test".into(),
        transport: None,
        wifi: None,
        capture_stream: Mutex::new(None),
        audio_egress: Mutex::new(()),
        audio_requests: Arc::new(Mutex::new(Default::default())),
        cancelled: AtomicBool::new(false),
        duplex: AtomicBool::new(false),
        capture_armed: AtomicBool::new(false),
        capture_ready: AtomicBool::new(false),
        stop_notify: tokio::sync::Notify::new(),
        input: tx,
        status: Mutex::new(RealtimeChatStatus::default()),
        completed_playback: Mutex::new(String::new()),
        pending_persona: Mutex::new(None),
        playback_volume: AtomicU32::new(1.0f32.to_bits()),
        corrupt_capture_streak: AtomicU32::new(0),
    };
    session
        .input
        .try_send(Input::Pcm(vec![0; FRAME_BYTES], None))
        .unwrap();
    request_stop(&session, "key");
    drain_pending(&mut rx);
    assert!(session.cancelled.load(Ordering::SeqCst));
    tauri::async_runtime::block_on(async {
        timeout(Duration::from_millis(100), session.stop_notify.notified())
            .await
            .unwrap();
    });
}

#[test]
fn asr_timeout_discards_incomplete_round_and_next_utterance_succeeds() {
    tauri::async_runtime::block_on(async {
        let (old_tx, mut old_rx) = mpsc::unbounded_channel();
        old_tx
            .send(StreamingSpeechEvent::Partial {
                revision: 1,
                text: "打开".into(),
                confidence: None,
            })
            .unwrap();
        let error =
            await_final_text_with_timeout(&mut old_rx, String::new(), Duration::from_millis(5))
                .await
                .unwrap_err();
        assert!(recoverable_asr_error(&error));
        drop(old_rx);
        assert!(old_tx
            .send(StreamingSpeechEvent::Final {
                revision: 2,
                text: "过期指令".into(),
                confidence: None
            })
            .is_err());
        let mut vad = Vad::new();
        vad.in_speech = true;
        vad.speech_run = 10;
        let mut latest = "打开".to_string();
        let mut displayed = latest.clone();
        let mut final_text = Some("旧内容".into());
        let mut terminal = true;
        let mut pending = VecDeque::from([Input::Pcm(vec![0; FRAME_BYTES], None)]);
        reset_timed_out_asr(
            &mut vad,
            &mut latest,
            &mut displayed,
            &mut final_text,
            &mut terminal,
            &mut pending,
        );
        assert!(!vad.in_speech && vad.speech_run == 0 && pending.is_empty());
        assert!(latest.is_empty() && displayed.is_empty() && final_text.is_none() && !terminal);
        let (tx, mut rx) = mpsc::unbounded_channel();
        tx.send(StreamingSpeechEvent::Final {
            revision: 1,
            text: "帮我打开36kr".into(),
            confidence: None,
        })
        .unwrap();
        assert_eq!(
            await_final_text_with_timeout(&mut rx, String::new(), Duration::from_millis(50))
                .await
                .unwrap(),
            "帮我打开36kr"
        );
    });
}

#[test]
fn model_issue_asr_recovery_uses_status_without_retrying_configuration_denials() {
    for error in [
        "[ASR] WebSocket HTTP 403 检查授权",
        "[ASR] WS 1008",
        "[ASR] code=invalid_api_key",
        "[CREDENTIALS] 无法读取本地凭据",
        "[ASR] HTTP 429",
        "[ASR] [NETWORK] HTTPS 证书校验失败",
    ] {
        assert_eq!(asr_failure_cause(error), "configuration");
        assert!(!recoverable_asr_error(error));
    }
    assert!(recoverable_asr_error("[ASR] code=45000081 等待音频超时"));
    assert!(recoverable_asr_error("[ASR] WebSocket HTTP 503"));
    assert!(!recoverable_asr_error("[ASR] code=unknown"));
}

#[test]
fn asr_recovery_never_masks_configuration_or_authentication_errors() {
    assert!(recoverable_asr_error("语音识别结果超时"));
    assert!(recoverable_asr_error("ASR connection timeout"));
    for error in [
        "401 鉴权失败",
        "403 授权失败",
        "请配置 API Key",
        "协议错误",
        "401 request timeout",
    ] {
        assert!(!recoverable_asr_error(error), "{error}");
    }
}

#[test]
fn terminal_lifecycle_transient_rounds_recover_but_user_action_errors_do_not() {
    for error in [
        "cloud speech recognition input is closed",
        "ASR connection reset",
        "火山引擎 ASR 接收失败",
        "云端 ASR 工作任务在最终结果前结束，请重新发声",
    ] {
        assert!(recoverable_asr_error(error), "{error}");
    }
    for error in [
        "429 quota timeout",
        "403 connection closed",
        "余额不足",
        "额度不足",
        "未配置 API Key",
        "resource permission timeout",
        "协议错误",
    ] {
        assert!(!recoverable_asr_error(error), "{error}");
    }
}

#[test]
fn terminal_lifecycle_stale_generation_never_matches_active_round() {
    assert!(asr_generation_matches(2, 2));
    assert!(!asr_generation_matches(2, 1));
    assert!(!asr_generation_matches(0, 0));
}

#[test]
fn terminal_lifecycle_old_error_mailbox_cannot_replace_next_final() {
    tauri::async_runtime::block_on(async {
        let (old_tx, old_rx) = mpsc::unbounded_channel();
        drop(old_rx);
        let (next_tx, mut next_rx) = mpsc::unbounded_channel();
        assert!(old_tx
            .send(StreamingSpeechEvent::Error("old round".into()))
            .is_err());
        next_tx
            .send(StreamingSpeechEvent::Final {
                revision: 1,
                text: "synthetic next".into(),
                confidence: None,
            })
            .unwrap();
        assert_eq!(
            await_final_text(&mut next_rx, String::new()).await.unwrap(),
            "synthetic next"
        );
    });
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "explicit cloud integration test; requires PET_REALTIME_SETTINGS_DIR"]
fn live_voice_pipeline() {
    let dir = std::path::PathBuf::from(std::env::var("PET_REALTIME_SETTINGS_DIR").unwrap());
    voice_chat_settings::configure_storage_dir(dir.clone()).unwrap();
    crate::llm_network::configure_storage_dir(dir.clone()).unwrap();
    crate::volcengine_asr::configure_storage_dir(dir).unwrap();
    tauri::async_runtime::block_on(async {
        let cfg = voice_chat_settings::tts_config("zh_female_vv_uranus_bigtts", "", 1.0).unwrap();
        let mut tts = DoubaoTtsClient::new(cfg);
        let mut history = Vec::new();
        for turn in 0..3 {
            let mut question = Vec::new();
            tts.synthesize("你好，请告诉我你是谁。", |pcm| {
                question.extend_from_slice(pcm)
            })
            .await
            .unwrap();
            let (tx, mut rx) = mpsc::unbounded_channel();
            let rec = StreamingSpeechRecognizer::start(move |e| {
                let _ = tx.send(e);
            })
            .unwrap();
            for chunk in question.chunks(FRAME_BYTES) {
                rec.push_pcm(chunk).unwrap();
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            rec.finish().unwrap();
            let text = await_final_text(&mut rx, String::new()).await.unwrap();
            assert!(
                text.contains("你") && text.contains("谁"),
                "ASR did not recognize the synthetic test sentence"
            );
            let reply = persona_llm::stream_chat(
                &voice_chat_settings::llm_config().unwrap(),
                "你是桌面宠物小西。用中文一句话回答，不超过二十字。",
                &history,
                &text,
                |_| {},
            )
            .await
            .unwrap();
            assert!(!reply.trim().is_empty());
            let mut bytes = 0;
            tts.synthesize(&reply, |pcm| bytes += pcm.len())
                .await
                .unwrap();
            assert!(bytes > 6400);
            history.push(ChatTurn {
                role: "user".into(),
                content: text.clone(),
            });
            history.push(ChatTurn {
                role: "assistant".into(),
                content: reply.clone(),
            });
            // Cancel an actual streaming TTS response after the first PCM arrives.
            // Synthetic near-end PCM exercises the production VAD/cancellation
            // boundary; the separate hardware test covers actual acoustic input.
            let (tx, mut rx) = mpsc::channel(32);
            let ready = Arc::new(tokio::sync::Notify::new());
            let started = ready.clone();
            let injection = tokio::spawn(async move {
                started.notified().await;
                for _ in 0..PROCESSED_SPEECH_START_FRAMES {
                    tx.send(Input::Pcm(frame(1000), Some(true))).await.unwrap();
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                tx
            });
            let response = async {
                tts.synthesize("这是一段用于检验打断的较长回复。用户可以在我说话的时候提出新的问题。我会停止旧的回复，继续倾听新的内容。", |_|ready.notify_one()).await?;
                std::future::pending::<Result<(), String>>().await
            };
            let mut vad = Vad::new();
            let interruption = timeout(
                Duration::from_secs(30),
                listen_during_reply(response, &mut rx, &mut VecDeque::new(), &mut vad, true),
            )
            .await
            .unwrap()
            .unwrap();
            assert!(interruption.is_some());
            tts.interrupt();
            injection.await.unwrap();
            // Reuse the client after interruption; stale audio must not poison it.
            let mut resumed = 0;
            tts.synthesize("好的，请继续。", |pcm| resumed += pcm.len())
                .await
                .unwrap();
            assert!(resumed > 6400);
            println!("PASS cloud turn={}: TTS → ASR → LLM → TTS; interruption and next TTS recovered; ASR chars={}, reply chars={}, PCM bytes={bytes}",turn+1,text.chars().count(),reply.chars().count());
        }
        tts.reset().await;
    });
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "exclusive P4 port; Mac speaker emits synthetic speech into the real device microphone; cloud ASR only"]
fn live_device_near_end_asr() {
    let dir = std::path::PathBuf::from(std::env::var("PET_REALTIME_SETTINGS_DIR").unwrap());
    voice_chat_settings::configure_storage_dir(dir.clone()).unwrap();
    crate::llm_network::configure_storage_dir(dir.clone()).unwrap();
    crate::volcengine_asr::configure_storage_dir(dir).unwrap();
    // Generated stimulus only. Microphone PCM is never written to disk.
    let pcm = tauri::async_runtime::block_on(async {
        let cfg = voice_chat_settings::tts_config("zh_female_vv_uranus_bigtts", "", 1.0).unwrap();
        let mut tts = DoubaoTtsClient::new(cfg);
        let mut pcm = Vec::new();
        tts.synthesize("你好，请告诉我你是谁。", |data| {
            pcm.extend_from_slice(data)
        })
        .await
        .unwrap();
        tts.reset().await;
        pcm
    });
    let temp = tempfile::tempdir().unwrap();
    let wav = temp.path().join("synthetic-near-end.wav");
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36u32 + pcm.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&16000u32.to_le_bytes());
    bytes.extend_from_slice(&32000u32.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&pcm);
    std::fs::write(&wav, bytes).unwrap();
    let usb = UsbSerialManager::new();
    let (tx, events) = std_mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, payload| {
            let _ = tx.send((topic, payload));
        },
    )
    .unwrap();
    let board = usb.status().board_device_id;
    assert_eq!(board, std::env::var("P4_EXPECTED_BOARD_ID").unwrap());
    assert_eq!(
        usb.status().capabilities["features"]["audioFullDuplex"],
        true
    );
    struct Cleanup(UsbSerialManager, String, Option<std::process::Child>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            if let Some(child) = self.2.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
            let _ = self
                .0
                .send_to_board(&self.1, "audio/conversation", &json!({"enabled":false}));
            self.0.disconnect();
        }
    }
    let mut cleanup = Cleanup(usb.clone(), board.clone(), None);
    usb.send_to_board(
        &board,
        "audio/conversation",
        &json!({"enabled":true,"halfDuplex":false,"sessionId":"rtc-near-test"}),
    )
    .unwrap();
    let began = Instant::now();
    let mut vad = Vad::new();
    let mut rec: Option<StreamingSpeechRecognizer> = None;
    let (asr_tx, mut asr_events) = mpsc::unbounded_channel();
    let compare_cache = std::env::var("P4_COMPARE_CACHE").as_deref() == Ok("1");
    let capture_all = std::env::var("P4_NEAR_CAPTURE_ALL").as_deref() == Ok("1");
    let mut short_audio = Vec::new();
    let mut ended = false;
    let mut frames = 0;
    let mut hints = 0;
    let mut peak = 0f32;
    while began.elapsed() < Duration::from_secs(18) {
        if cleanup.2.is_none() && began.elapsed() > Duration::from_secs(2) {
            if capture_all {
                let tx = asr_tx.clone();
                rec = Some(
                    StreamingSpeechRecognizer::start(move |e| {
                        let _ = tx.send(e);
                    })
                    .unwrap(),
                );
            }
            cleanup.2 = Some(
                std::process::Command::new("/usr/bin/afplay")
                    .arg(&wav)
                    .spawn()
                    .unwrap(),
            );
        }
        let Ok((topic, p)) = events.recv_timeout(Duration::from_millis(30)) else {
            continue;
        };
        if topic == "audio/error" {
            panic!("device audio failure");
        }
        if topic != "audio/chunk" {
            continue;
        }
        assert_eq!(p["aec"], true);
        let data = BASE64.decode(p["data"].as_str().unwrap()).unwrap();
        frames += 1;
        hints += usize::from(p["vadSpeech"] == true);
        peak = peak.max(Vad::rms(&data));
        if capture_all {
            if let Some(rec) = rec.as_ref() {
                rec.push_pcm(&data).unwrap();
                if began.elapsed() > Duration::from_millis(3000 + pcm.len() as u64 * 1000 / 32000) {
                    rec.finish().unwrap();
                    ended = true;
                    break;
                }
            }
            continue;
        }
        match vad.step_in_context(&data, p["vadSpeech"].as_bool(), VadContext::Listening) {
            VadStep::Start(preroll) => {
                println!(
                    "near-end VAD start frame={frames} preroll={} rms={:.1}",
                    preroll.len(),
                    Vad::rms(&data)
                );
                if compare_cache {
                    for frame in preroll.iter().skip(preroll.len().saturating_sub(15)) {
                        short_audio.extend_from_slice(frame);
                    }
                }
                let asr_tx = asr_tx.clone();
                let next = StreamingSpeechRecognizer::start(move |e| {
                    let _ = asr_tx.send(e);
                })
                .unwrap();
                for frame in preroll {
                    next.push_pcm(&frame).unwrap();
                }
                rec = Some(next);
            }
            VadStep::Speech => {
                if compare_cache {
                    short_audio.extend_from_slice(&data);
                }
                if let Some(rec) = rec.as_ref() {
                    rec.push_pcm(&data).unwrap();
                }
            }
            VadStep::End => {
                if let Some(rec) = rec.as_ref() {
                    if compare_cache {
                        short_audio.extend_from_slice(&data);
                    }
                    rec.push_pcm(&data).unwrap();
                    rec.finish().unwrap();
                    ended = true;
                    break;
                }
            }
            VadStep::Idle => {}
        }
    }
    // Stop capture before waiting for the cloud; this test never executes tools/LLM.
    usb.send_to_board(&board, "audio/conversation", &json!({"enabled":false}))
        .unwrap();
    println!("near-end physical capture: frames={frames} hint_frames={hints} peak_rms={peak:.1} ended={ended}");
    assert!(ended,"external test speech did not produce a complete utterance; inspect physical output route/level and VAD metrics");
    let text =
        tauri::async_runtime::block_on(await_final_text(&mut asr_events, String::new())).unwrap();
    println!(
        "near-end ASR chars={} expected_phrase={}",
        text.chars().count(),
        text.contains("你是谁")
    );
    if compare_cache {
        let short = tauri::async_runtime::block_on(async {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let rec = StreamingSpeechRecognizer::start(move |e| {
                let _ = tx.send(e);
            })
            .unwrap();
            for frame in short_audio.chunks(FRAME_BYTES) {
                rec.push_pcm(frame).unwrap();
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            rec.finish().unwrap();
            await_final_text(&mut rx, String::new()).await.unwrap()
        });
        let normalized = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        };
        let expected = "你好请告诉我你是谁";
        println!("cache paired same capture: ms=300 chars={} exact={} keyword={}; ms=600 chars={} exact={} keyword={}",
            short.chars().count(),normalized(&short)==expected,short.contains("你是谁"),
            text.chars().count(),normalized(&text)==expected,text.contains("你是谁"));
    }
    assert!(
        text.contains("你是谁"),
        "captured speech did not retain the expected synthetic phrase"
    );
    drop(rec);
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires exclusive P4_SERIAL_PORT, saved credentials; plays a short test sentence"]
fn live_device_audio() {
    let dir = std::path::PathBuf::from(std::env::var("PET_REALTIME_SETTINGS_DIR").unwrap());
    voice_chat_settings::configure_storage_dir(dir.clone()).unwrap();
    crate::llm_network::configure_storage_dir(dir.clone()).unwrap();
    crate::volcengine_asr::configure_storage_dir(dir.clone()).unwrap();
    diagnostics::configure(&dir).unwrap();
    let port = std::env::var("P4_SERIAL_PORT").unwrap();
    let usb = UsbSerialManager::new();
    let (events_tx, events_rx) = std_mpsc::channel();
    usb.connect(&port, move |topic, payload| {
        let _ = events_tx.send((topic, payload));
    })
    .unwrap();
    let board = usb.status().board_device_id;
    assert!(!board.is_empty());
    assert_eq!(board, std::env::var("P4_EXPECTED_BOARD_ID").unwrap());
    assert_eq!(usb.status().runtime, "esp-p4");
    assert!(["audioAec", "audioVad", "audioFullDuplex"]
        .iter()
        .all(|key| usb.status().capabilities["features"][*key] == true));
    struct Cleanup(UsbSerialManager, String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self
                .0
                .send_to_board(&self.1, "audio/conversation", &json!({"enabled":false}));
            let _ = self
                .0
                .send_to_board(&self.1, "ui/conversation", &json!({"state":"ended"}));
            self.0.disconnect();
        }
    }
    let _cleanup = Cleanup(usb.clone(), board.clone());
    let diag = usb.query_diagnostics(&board).unwrap();
    assert_eq!(diag["runtime"]["audioReady"], true);
    assert_eq!(diag["runtime"]["audioPlaybackReady"], true);
    let id = format!("rtc-hil-{}", now_ms());
    let (input, _) = mpsc::channel(128);
    let session = Arc::new(Session {
        id: id.clone(),
        board_device_id: board.clone(),
        transport: None,
        wifi: None,
        capture_stream: Mutex::new(None),
        audio_egress: Mutex::new(()),
        audio_requests: Arc::new(Mutex::new(Default::default())),
        cancelled: AtomicBool::new(false),
        duplex: AtomicBool::new(true),
        capture_armed: AtomicBool::new(true),
        capture_ready: AtomicBool::new(false),
        stop_notify: tokio::sync::Notify::new(),
        input,
        status: Mutex::new(RealtimeChatStatus::default()),
        completed_playback: Mutex::new(String::new()),
        pending_persona: Mutex::new(None),
        playback_volume: AtomicU32::new(1.0f32.to_bits()),
        corrupt_capture_streak: AtomicU32::new(0),
    });
    let player = spawn_player(usb.clone(), board.clone(), session.clone());
    usb.send_to_board(
        &board,
        "audio/conversation",
        &json!({"enabled":true,"halfDuplex":false,"sessionId":id}),
    )
    .unwrap();
    // Match begin_capture: playback must not race DSP handle recreation.
    // Hardware tests written before the readiness handshake need the same
    // gate as production, not a greeting sent immediately after enable.
    let ready_until = Instant::now() + Duration::from_secs(3);
    let mut prepared = false;
    while Instant::now() < ready_until {
        if let Ok((topic, payload)) = events_rx.recv_timeout(Duration::from_millis(30)) {
            if topic == "audio/status"
                && payload["conversationSessionId"] == id
                && payload["conversation"] == true
                && payload["audioAec"] == true
                && payload["audioAecPreparing"] == false
            {
                prepared = true;
                break;
            }
        }
    }
    assert!(prepared, "DSP did not become ready before test playback");
    tauri::async_runtime::block_on(async {
        let cfg =
            voice_chat_settings::tts_config("zh_male_naiqimengwa_mars_bigtts", "", 1.05).unwrap();
        let mut tts = DoubaoTtsClient::new(cfg);
        hud(&usb, &board, &id, "preparing", "音频测试", "");
        player.send(PlayerCmd::Begin(id.clone())).unwrap();
        hud(&usb, &board, &id, "speaking", "音频测试", "");
        speak_one(&mut tts, &player, "你好，设备语音播放测试。请稍等。")
            .await
            .unwrap();
        wait_playback(&player).await.unwrap();
        tts.reset().await;
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut played = false;
    let mut vad = Vad::new();
    let mut false_starts = 0;
    let mut duplex_frames = 0;
    while Instant::now() < deadline {
        if let Ok((topic, payload)) = events_rx.recv_timeout(Duration::from_millis(100)) {
            if topic == "audio/chunk" {
                assert_eq!(payload["aec"], true);
                let pcm = BASE64.decode(payload["data"].as_str().unwrap()).unwrap();
                duplex_frames += 1;
                // Match the production reply/barge-in gate explicitly.
                if matches!(
                    vad.step_in_context(&pcm, payload["vadSpeech"].as_bool(), VadContext::Reply),
                    VadStep::Start(_)
                ) {
                    false_starts += 1;
                    println!(
                        "reply echo candidate frame={duplex_frames} rms={:.1}",
                        Vad::rms(&pcm)
                    );
                }
            }
            if topic == "audio/diagnostic" {
                diagnostics::record(
                    &id,
                    "device",
                    json!({"stage":payload["event"],"bytes":payload["bytes"],"ok":payload["ok"]}),
                );
                if payload["event"] == "playback_completed" {
                    played = true;
                    break;
                }
            }
        }
    }
    assert!(played, "device did not confirm playback completion");
    assert!(
        duplex_frames > 50,
        "full-duplex capture missing during actual cloud TTS playback"
    );
    assert_eq!(
        false_starts, 0,
        "actual cloud TTS echoed into production VAD"
    );
    usb.send_to_board(&board, "audio/query", &json!({}))
        .unwrap();
    hud(&usb, &board, &id, "listening", "收音测试", "");
    let deadline = Instant::now() + Duration::from_secs(4);
    let mut bytes = 0;
    let mut volume_confirmed = false;
    let mut peak_rms = 0f32;
    while Instant::now() < deadline {
        if let Ok((topic, payload)) = events_rx.recv_timeout(Duration::from_millis(100)) {
            if topic == "audio/chunk" {
                let pcm = BASE64.decode(payload["data"].as_str().unwrap()).unwrap();
                bytes += pcm.len();
                peak_rms = peak_rms.max(Vad::rms(&pcm));
            } else if topic == "audio/diagnostic"
                || topic == "audio/status"
                || topic == "audio/error"
                || topic == "protocol/ack"
            {
                if topic == "audio/status" && payload["playbackVolume"] == 100 {
                    volume_confirmed = true;
                }
                diagnostics::record(
                    &id,
                    "device",
                    json!({"stage":payload["event"],"bytes":payload["bytes"],"ok":payload["ok"]}),
                );
                println!(
                    "capture topic={topic} event={} active={} enabled={} conversation={} code={}",
                    payload["event"],
                    payload["active"],
                    payload["enabled"],
                    payload["conversation"],
                    payload["code"]
                );
            }
        }
        let _ = usb.send_to_board(&board, "system/heartbeat", &json!({}));
    }
    session.cancelled.store(true, Ordering::SeqCst);
    assert!(
        volume_confirmed,
        "device codec output volume is not confirmed at 100"
    );
    assert!(
        bytes > 32_000,
        "device microphone did not provide sustained PCM: bytes={bytes}"
    );
    diagnostics::record(&id, "hardware_passed", json!({"bytes":bytes,"ok":true}));
    println!("PASS actual cloud TTS device playback completed with {duplex_frames} duplex capture frames and zero echo-triggered starts; microphone bytes={bytes}, peak RMS={peak_rms:.1}");
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "exclusive P4 port and internal cloud defaults; repeats actual duplex device playback three times"]
fn live_duplex_three_hardware_turns() {
    for turn in 1..=3 {
        live_device_audio();
        println!("PASS actual duplex device round={turn}");
    }
}

#[test]
#[ignore = "exclusive physical P4; metadata-only DSP throughput test with silent duplex playback"]
fn live_device_dsp_timing() {
    let usb = UsbSerialManager::new();
    let (tx, rx) = std_mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, payload| {
            if topic == "audio/chunk" {
                let _ = tx.send((topic, json!({"aec":payload["aec"],"seq":payload["seq"]})));
            } else if matches!(topic.as_str(), "audio/status" | "audio/diagnostic") {
                let _ = tx.send((topic, payload));
            }
        },
    )
    .unwrap();
    let board = usb.status().board_device_id;
    assert_eq!(board, std::env::var("P4_EXPECTED_BOARD_ID").unwrap());
    struct Cleanup(UsbSerialManager, String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self
                .0
                .send_to_board(&self.1, "audio/conversation", &json!({"enabled":false}));
            self.0.disconnect();
        }
    }
    let _cleanup = Cleanup(usb.clone(), board.clone());
    let id = format!("dsp-probe-{}", now_ms());
    usb.send_to_board(
        &board,
        "audio/conversation",
        &json!({"enabled":true,"halfDuplex":false,"sessionId":id}),
    )
    .unwrap();
    let duration = std::env::var("P4_DSP_TEST_SECONDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(12)
        .clamp(5, 180);
    let started = Instant::now();
    let mut frames = 0;
    let mut failures = 0;
    let mut ready = false;
    let mut last_query = Instant::now();
    let mut next_play = Instant::now();
    let mut sequence = 0;
    let playback = std::env::var("P4_DSP_PLAYBACK").as_deref() == Ok("1");
    let play_id = format!("{id}-play");
    let silence = BASE64.encode(vec![0u8; 3200]);
    while started.elapsed() < Duration::from_secs(duration) {
        if let Ok((topic, payload)) = rx.recv_timeout(Duration::from_millis(10)) {
            if topic == "audio/chunk" {
                frames += 1;
                if payload["aec"] != true {
                    failures += 1;
                }
            } else if payload["conversationSessionId"] == id {
                let available = payload["audioAec"] == true && payload["audioAecPreparing"] != true;
                if topic == "audio/status" && available && !ready {
                    ready = true;
                    if playback {
                        usb.send_to_board(
                            &board,
                            "audio/play_begin",
                            &json!({"sessionId":play_id}),
                        )
                        .unwrap();
                    }
                }
                if payload["event"] == "aec_fallback" {
                    failures += 1;
                }
                let mut details = json!({"event":payload["event"],"available":available,"reason":payload["aecReason"]});
                for key in [
                    "dspFrames",
                    "dspLastUs",
                    "dspMaxUs",
                    "dspAecUs",
                    "dspNsUs",
                    "dspVadUs",
                    "aecReferenceSamples",
                    "internalFreeBytes",
                    "internalLargestBytes",
                    "captureTxLastUs",
                    "captureTxMaxUs",
                    "captureStackMinBytes",
                ] {
                    details[key] = payload[key].clone();
                }
                eprintln!("DSP {}", details);
            }
        }
        if ready && playback && Instant::now() >= next_play {
            usb.send_to_board(
                &board,
                "audio/play_chunk",
                &json!({"sessionId":play_id,"seq":sequence,"bytes":3200,"data":silence}),
            )
            .unwrap();
            sequence += 1;
            next_play += Duration::from_millis(100);
            if next_play + Duration::from_millis(500) < Instant::now() {
                next_play = Instant::now();
            }
        }
        if last_query.elapsed() >= Duration::from_secs(1) {
            usb.send_to_board(&board, "audio/query", &json!({}))
                .unwrap();
            usb.send_to_board(&board, "system/heartbeat", &json!({}))
                .unwrap();
            last_query = Instant::now();
        }
        if failures > 0 {
            break;
        }
    }
    eprintln!(
        "DSP SUMMARY frames={frames} elapsedMs={} failures={failures} playback={playback}",
        started.elapsed().as_millis()
    );
    assert_eq!(failures, 0, "device DSP failed");
    assert!(
        frames > duration * 40,
        "capture did not keep up with 20ms cadence"
    );
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "exclusive P4 and saved cloud credentials; actual TTS, microphone and production ASR-confirmed interruption path"]
fn live_device_verified_duplex() {
    let dir = std::path::PathBuf::from(std::env::var("PET_REALTIME_SETTINGS_DIR").unwrap());
    voice_chat_settings::configure_storage_dir(dir.clone()).unwrap();
    crate::llm_network::configure_storage_dir(dir.clone()).unwrap();
    crate::volcengine_asr::configure_storage_dir(dir.clone()).unwrap();
    diagnostics::configure(&dir).unwrap();
    let board = std::env::var("P4_EXPECTED_BOARD_ID").unwrap();
    let id = format!("rtc-verified-hil-{}", now_ms());
    let (input, mut rx) = mpsc::channel(128);
    let session = Arc::new(Session {
        id: id.clone(),
        board_device_id: board.clone(),
        transport: None,
        wifi: None,
        capture_stream: Mutex::new(None),
        audio_egress: Mutex::new(()),
        audio_requests: Arc::new(Mutex::new(Default::default())),
        cancelled: AtomicBool::new(false),
        duplex: AtomicBool::new(true),
        capture_armed: AtomicBool::new(false),
        capture_ready: AtomicBool::new(false),
        stop_notify: tokio::sync::Notify::new(),
        input,
        status: Mutex::new(Default::default()),
        completed_playback: Mutex::new(String::new()),
        pending_persona: Mutex::new(None),
        playback_volume: AtomicU32::new(1.0f32.to_bits()),
        corrupt_capture_streak: AtomicU32::new(0),
    });
    let frames = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let faults = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let usb = UsbSerialManager::new();
    let routed = session.clone();
    let counted = frames.clone();
    let failed = faults.clone();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, p| {
            if topic == "audio/chunk" {
                counted.fetch_add(1, Ordering::Relaxed);
            }
            if topic == "audio/diagnostic" {
                if p["event"] == "aec_fallback" {
                    failed.fetch_add(1, Ordering::Relaxed);
                }
                if p["event"] == "playback_completed" {
                    *routed.completed_playback.lock().unwrap() =
                        p["sessionId"].as_str().unwrap_or("").into();
                }
            }
            route_session_audio(&routed, &topic, &p);
        },
    )
    .unwrap();
    assert_eq!(usb.status().board_device_id, board);
    struct Cleanup(UsbSerialManager, Arc<Session>);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.1.cancelled.store(true, Ordering::SeqCst);
            let _ = self
                .0
                .send_to_board(&self.1.board_device_id, "audio/play_flush", &json!({}));
            let _ = self.0.send_to_board(
                &self.1.board_device_id,
                "audio/conversation",
                &json!({"enabled":false}),
            );
            let _ = self.0.send_to_board(
                &self.1.board_device_id,
                "ui/conversation",
                &json!({"state":"ended"}),
            );
            self.0.disconnect();
        }
    }
    let _cleanup = Cleanup(usb.clone(), session.clone());
    let player = spawn_player(usb.clone(), board, session.clone());
    tauri::async_runtime::block_on(async {
        hud(
            &usb,
            &session.board_device_id,
            &id,
            "preparing",
            "音频测试",
            "",
        );
        begin_capture(&usb, &session, true).await.unwrap();
        let mut tts = DoubaoTtsClient::new(
            voice_chat_settings::tts_config("zh_male_naiqimengwa_mars_bigtts", "", 1.05).unwrap(),
        );
        let mut vad = Vad::new();
        vad.session = Some(session.clone());
        vad.diagnostic_session = id.clone();
        let mut deferred = VecDeque::new();
        let text="你好，现在正在检查双向实时对话。设备会继续播放，同时保持收音。测试结束后就可以正常聊天了。";
        for turn in 1..=3 {
            {
                let mut status = session.status.lock().unwrap();
                status.state = "speaking".into();
                status.reply = text.into();
            }
            hud(
                &usb,
                &session.board_device_id,
                &id,
                "speaking",
                "音频测试",
                "",
            );
            let reply = async {
                player
                    .send(PlayerCmd::Begin(format!("{id}-{turn}")))
                    .unwrap();
                speak_one(&mut tts, &player, text).await?;
                wait_playback(&player).await
            };
            let interruption = timeout(
                Duration::from_secs(40),
                listen_with_verified_barge_in(reply, &mut rx, &mut deferred, &mut vad, true),
            )
            .await
            .unwrap()
            .unwrap();
            if let Some(speech) = interruption.as_ref() {
                let normalized = |s: &str| {
                    s.chars()
                        .filter(|c| c.is_alphanumeric())
                        .collect::<String>()
                };
                let candidate = normalized(&speech.text);
                eprintln!(
                    "VERIFIED candidate chars={} containedInSyntheticReply={}",
                    candidate.chars().count(),
                    normalized(text).contains(&candidate)
                );
            }
            assert!(
                interruption.is_none(),
                "actual ASR confirmation interrupted test playback"
            );
            assert!(
                !session.cancelled.load(Ordering::SeqCst),
                "capture or playback stopped"
            );
            eprintln!(
                "VERIFIED DUPLEX round={turn} frames={} aecFaults={} confirmedInterruptions=0",
                frames.load(Ordering::Relaxed),
                faults.load(Ordering::Relaxed)
            );
        }
        tts.reset().await;
    });
    assert_eq!(faults.load(Ordering::Relaxed), 0);
    assert!(frames.load(Ordering::Relaxed) > 600);
}

fn frame(amplitude: i16) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAME_BYTES);
    for i in 0..(FRAME_BYTES / 2) {
        let v = if i % 2 == 0 { amplitude } else { -amplitude };
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[test]
#[ignore = "exclusive P4 port; plays supplied test WAV and measures processed microphone metadata only"]
fn live_device_duplex_echo_probe() {
    let wav = std::fs::read(std::env::var("P4_TEST_WAV").unwrap()).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    let mut at = 12;
    let mut pcm = None;
    let mut valid = false;
    while at + 8 <= wav.len() {
        let n = u32::from_le_bytes(wav[at + 4..at + 8].try_into().unwrap()) as usize;
        assert!(at + 8 + n <= wav.len());
        let chunk = &wav[at + 8..at + 8 + n];
        if &wav[at..at + 4] == b"fmt " {
            valid = chunk.len() >= 16
                && chunk[..4] == [1, 0, 1, 0]
                && chunk[4..8] == 16000u32.to_le_bytes()
                && chunk[14..16] == [16, 0];
        }
        if &wav[at..at + 4] == b"data" {
            pcm = Some(chunk.to_vec());
        }
        at += 8 + n + (n % 2);
    }
    assert!(valid);
    let pcm = pcm.unwrap();
    assert!(pcm.len() <= 32_000 * 40 && pcm.len() > 32_000);
    let repeats = std::env::var("P4_ECHO_REPEAT")
        .ok()
        .map(|v| v.parse::<usize>().unwrap())
        .unwrap_or(1);
    assert!((1..=2).contains(&repeats));
    let pcm = pcm.repeat(repeats);
    assert!(pcm.len() <= 32_000 * 40);
    let usb = UsbSerialManager::new();
    let (tx, events) = std_mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, payload| {
            let _ = tx.send((topic, payload));
        },
    )
    .unwrap();
    let board = usb.status().board_device_id;
    assert_eq!(board, std::env::var("P4_EXPECTED_BOARD_ID").unwrap());
    let caps = usb.status().capabilities;
    println!(
        "duplex capabilities aec={} vad={} duplex={}",
        caps["features"]["audioAec"],
        caps["features"]["audioVad"],
        caps["features"]["audioFullDuplex"]
    );
    assert!(["audioAec", "audioVad", "audioFullDuplex"]
        .iter()
        .all(|k| caps["features"][*k] == true));
    struct Cleanup(UsbSerialManager, String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self
                .0
                .send_to_board(&self.1, "audio/play_flush", &json!({}));
            let _ = self
                .0
                .send_to_board(&self.1, "audio/conversation", &json!({"enabled":false}));
            self.0.disconnect();
        }
    }
    let _cleanup = Cleanup(usb.clone(), board.clone());
    let id = format!("rtc-echo-{}", now_ms());
    let (input, _) = mpsc::channel(128);
    let session = Arc::new(Session {
        id: id.clone(),
        board_device_id: board.clone(),
        transport: None,
        wifi: None,
        capture_stream: Mutex::new(None),
        audio_egress: Mutex::new(()),
        audio_requests: Arc::new(Mutex::new(Default::default())),
        cancelled: AtomicBool::new(false),
        duplex: AtomicBool::new(true),
        capture_armed: AtomicBool::new(true),
        capture_ready: AtomicBool::new(false),
        stop_notify: tokio::sync::Notify::new(),
        input,
        status: Mutex::new(Default::default()),
        completed_playback: Mutex::new(String::new()),
        pending_persona: Mutex::new(None),
        playback_volume: AtomicU32::new(1.0f32.to_bits()),
        corrupt_capture_streak: AtomicU32::new(0),
    });
    let player = spawn_player(usb.clone(), board.clone(), session.clone());
    let raw_calibration = std::env::var("P4_ECHO_RAW").as_deref() == Ok("1");
    if raw_calibration {
        usb.send_to_board(&board, "audio/control", &json!({"action":"start"}))
            .unwrap();
    } else {
        usb.send_to_board(
            &board,
            "audio/conversation",
            &json!({"enabled":true,"halfDuplex":false,"sessionId":id}),
        )
        .unwrap();
    }
    let began = Instant::now();
    let mut started = false;
    let mut playing = false;
    let mut completed = false;
    let mut frames = [0usize; 3];
    let mut speech = [0usize; 3];
    let mut energy = [0f64; 3];
    let mut max_run = 0;
    let mut run = 0;
    let mut faults = 0;
    let mut production_vad = Vad::new();
    let mut false_starts = 0;
    let barge_test = std::env::var("P4_ECHO_BARGE").as_deref() == Ok("1");
    let mut barge_at: Option<Instant> = None;
    let mut flush_latency = None;
    let mut prompted = false;
    let mut credible_run = 0;
    let mut max_credible_run = 0;
    let mut voiced_levels: [Vec<f32>; 3] = Default::default();
    let mut raw_mic = Vec::<i16>::new();
    let mut playback_start_sample = 0usize;
    let capture_only = std::env::var("P4_ECHO_CAPTURE_ONLY").as_deref() == Ok("1");
    let duration = Duration::from_millis(pcm.len() as u64 * 1000 / 32000);
    let deadline = Instant::now()
        + if capture_only {
            Duration::from_secs(5)
        } else {
            duration + Duration::from_secs(10)
        };
    while Instant::now() < deadline {
        if barge_test && !prompted && began.elapsed() > Duration::from_secs(7) {
            hud(
                &usb,
                &board,
                &id,
                "speaking",
                "打断测试",
                "现在请说：停一下，我有一个新问题。",
            );
            println!("barge prompt: speak now while device continues playing");
            prompted = true;
        }
        if flush_latency.is_some()
            && barge_at
                .map(|at| at.elapsed() > Duration::from_secs(3))
                .unwrap_or(false)
        {
            break;
        }
        if !capture_only && !started && began.elapsed() > Duration::from_secs(3) {
            println!(
                "echo baseline frames={} (expected about 150 in 3 s)",
                frames[0]
            );
            if frames[0] < 110 || faults > 0 {
                break;
            }
            player.send(PlayerCmd::Begin(format!("{id}-play"))).unwrap();
            tauri::async_runtime::block_on(player.pcm(player.epoch.load(Ordering::SeqCst), &pcm))
                .unwrap();
            let (done, _) = std_mpsc::channel();
            player.send(PlayerCmd::End(done)).unwrap();
            started = true;
        }
        if let Ok((topic, p)) = events.recv_timeout(Duration::from_millis(30)) {
            if topic == "audio/diagnostic" {
                if p["event"] == "playback_started" {
                    playing = true;
                    playback_start_sample = raw_mic.len();
                }
                if p["event"] == "playback_completed" {
                    playing = false;
                    completed = true;
                    production_vad.reply_tail_until = Some(Instant::now() + POST_SPEAK_GUARD);
                }
                if p["event"] == "playback_flushed" {
                    if let Some(at) = barge_at {
                        if flush_latency.is_none() {
                            flush_latency = Some(at.elapsed());
                            playing = false;
                        }
                    }
                }
                if p["event"] == "aec_fallback" || p["event"] == "playback_overflow" {
                    faults += 1;
                }
                if p["ok"] == false {
                    println!("device diagnostic event={}", p["event"]);
                }
            }
            if topic == "audio/error" {
                faults += 1;
                println!("audio error code={}", p["code"]);
            }
            if topic == "audio/chunk" {
                if !raw_calibration && p["aec"] != true {
                    faults += 1;
                    continue;
                }
                let data = BASE64.decode(p["data"].as_str().unwrap()).unwrap();
                if raw_calibration {
                    raw_mic.extend(
                        data.chunks_exact(2)
                            .map(|b| i16::from_le_bytes([b[0], b[1]])),
                    );
                }
                let phase = if playing {
                    1
                } else if completed {
                    2
                } else {
                    0
                };
                frames[phase] += 1;
                energy[phase] += Vad::rms(&data) as f64;
                if playing && p["vadSpeech"] == true && Vad::rms(&data) >= PROCESSED_VAD_ABS_MIN {
                    credible_run += 1;
                    max_credible_run = max_credible_run.max(credible_run);
                } else {
                    credible_run = 0;
                }
                let context = if started && !completed && flush_latency.is_none() {
                    VadContext::Reply
                } else {
                    VadContext::Listening
                };
                if let VadStep::Start(_) =
                    production_vad.step_in_context(&data, p["vadSpeech"].as_bool(), context)
                {
                    if barge_test && prompted && barge_at.is_none() {
                        barge_at = Some(Instant::now());
                        player.send(PlayerCmd::Flush).unwrap();
                    } else if !barge_test || !prompted {
                        false_starts += 1;
                    }
                    println!(
                        "echo vad_start phase={phase} at_ms={} rms={:.1}",
                        began.elapsed().as_millis(),
                        Vad::rms(&data)
                    );
                }
                if p["vadSpeech"] == true {
                    voiced_levels[phase].push(Vad::rms(&data));
                }
                if p["vadSpeech"] == true {
                    speech[phase] += 1;
                    if playing {
                        run += 1;
                        max_run = max_run.max(run);
                    }
                } else {
                    run = 0;
                }
            }
        }
    }
    session.cancelled.store(true, Ordering::SeqCst);
    if barge_test {
        hud(&usb, &board, &id, "ended", "", "");
    }
    for i in 0..3 {
        voiced_levels[i].sort_by(|a, b| a.total_cmp(b));
        let levels = &voiced_levels[i];
        println!(
            "echo phase={i} frames={} voiced={} mean_rms={:.1} voiced_p95={:.1} voiced_max={:.1}",
            frames[i],
            speech[i],
            energy[i] / frames[i].max(1) as f64,
            levels.get(levels.len() * 95 / 100).copied().unwrap_or(0.0),
            levels.last().copied().unwrap_or(0.0)
        );
    }
    println!(
        "echo production_vad_starts={false_starts} max_credible_ms={}",
        max_credible_run * 20
    );
    println!(
        "echo longest_voiced_ms={} playback_completed={completed} faults={faults}",
        max_run * 20
    );
    if barge_test {
        assert_eq!(
            false_starts, 0,
            "speaker echo interrupted before the speak prompt"
        );
        let latency = flush_latency.expect("no near-end speech / device flush acknowledgement");
        println!("barge VAD-to-device-flush={} ms (codec DMA tail up to 30 ms; not mouth-to-stop latency)",latency.as_millis());
        assert!(
            latency < Duration::from_millis(300) && faults == 0,
            "barge-in transport latency/fault"
        );
        return;
    }
    if raw_calibration {
        let reference: Vec<f64> = pcm
            .chunks_exact(2)
            .map(|b| i16::from_le_bytes([b[0], b[1]]) as f64)
            .collect();
        let mut best = (0isize, 0f64);
        for lag in (-4096isize..8192).step_by(8) {
            let mut dot = 0f64;
            let mut x2 = 0f64;
            let mut y2 = 0f64;
            for i in (16000..reference.len().min(64000)).step_by(8) {
                let j = playback_start_sample as isize + i as isize + lag;
                if j < 0 || j as usize >= raw_mic.len() {
                    continue;
                }
                let x = reference[i];
                let y = raw_mic[j as usize] as f64;
                dot += x * y;
                x2 += x * x;
                y2 += y * y;
            }
            let score = dot.abs() / (x2 * y2).sqrt().max(1.0);
            if score > best.1 {
                best = (lag, score);
            }
        }
        println!("acoustic alignment mic_lag_samples={} mic_lag_ms={:.2} correlation={:.3} clipped={}/{}",best.0,best.0 as f64/16.0,best.1,raw_mic.iter().filter(|s|s.unsigned_abs()>32000).count(),raw_mic.len());
        assert!(
            completed && frames[1] > 50 && faults == 0,
            "raw calibration stream failed"
        );
        return;
    }
    if capture_only {
        assert!(
            frames[0] >= 200 && faults == 0,
            "capture alone cannot keep real-time cadence"
        );
        return;
    }
    assert!(
        completed && frames[1] > 50 && faults == 0,
        "full-duplex stream/codec failed"
    );
    assert_eq!(
        false_starts, 0,
        "speaker-only playback would trigger the production VAD; needs acoustic tuning"
    );
}

#[test]
fn vad_starts_on_sustained_speech_and_ends_after_silence() {
    let mut vad = Vad::new();
    for _ in 0..20 {
        assert!(matches!(vad.step(&frame(50)), VadStep::Idle));
    }
    let mut started = false;
    for _ in 0..SPEECH_START_FRAMES {
        if let VadStep::Start(preroll) = vad.step(&frame(6000)) {
            started = true;
            assert!(!preroll.is_empty());
        }
    }
    assert!(started);
    for _ in 0..5 {
        assert!(matches!(vad.step(&frame(6000)), VadStep::Speech));
    }
    let mut ended = false;
    for _ in 0..SPEECH_END_FRAMES {
        if let VadStep::End = vad.step(&frame(40)) {
            ended = true;
        }
    }
    assert!(ended);
}

#[test]
fn realtime_key_events_are_recognized_by_action_id() {
    let payload = json!({ "action": "realtime_chat", "context": "main", "boardDeviceId": "b1" });
    assert_eq!(
        payload.get("action").and_then(Value::as_str),
        Some(ACTION_ID)
    );
    assert!(realtime_entry_context(&json!({"context":"main","handledLocally":false})));
    for event in [
        json!({"handledLocally":false}), json!({"context":"main"}),
        json!({"context":"main","handledLocally":true}),
        json!({"context":"main","handledLocally":"false"}),
        json!({"context":"main","handledLocally":false,"stopOnly":true}),
        json!({"context":1,"handledLocally":false}),
    ] {
        assert!(!realtime_entry_context(&event));
    }
    for page in ["app", "components", "settings", "touch_test", "alarm", "", "unknown"] {
        assert!(!realtime_entry_context(&json!({"context":page,"handledLocally":false})));
    }
}

#[test]
fn realtime_rechecks_page_and_origin_after_preparation() {
    let boot = "0123456789abcdef";
    let mut report = json!({"ok":true,"boardDeviceId":"b1","bootId":boot,"runtime":{"screenPage":"main"}});
    assert!(require_pet_home(&report,"b1",boot,false).is_ok());
    assert!(require_pet_home(&report,"b1",boot,true).is_ok());
    assert!(require_pet_home(&report,"b2",boot,true).is_err());
    assert!(require_pet_home(&report,"b1","1123456789abcdef",true).is_err());
    report.as_object_mut().unwrap().remove("bootId");
    assert!(require_pet_home(&report,"b1",boot,false).is_err());
    assert!(require_pet_home(&report,"b1",boot,true).is_ok());
    for page in ["app", "components", "touch_test", "settings", "unknown", ""] {
        report["runtime"]["screenPage"] = json!(page);
        assert_eq!(require_pet_home(&report,"b1",boot,true).unwrap_err(), HOME_REQUIRED);
    }
    report["runtime"] = Value::Null;
    assert!(require_pet_home(&report,"b1",boot,true).is_err());
}

#[test]
fn realtime_button_owner_covers_pending_voice_but_not_a_finished_draft() {
    for stage in [(false, false, false), (true, false, false), (true, true, false), (true, true, true)] {
        let blocked = crate::voice_switch_block(stage.0, stage.1, stage.2).map(|state| ("p4-a", state));
        assert_eq!(super::check_button_owner("p4-a", blocked).is_err(), !stage.2);
        assert!(super::check_button_owner("p4-b", blocked).is_ok());
    }
}
