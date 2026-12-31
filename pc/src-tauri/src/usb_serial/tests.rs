#[test]
fn voice_shortcut_requires_current_physical_home_gesture_once() {
    let mut status = super::disconnected_usb_status();
    status.connected = true;
    status.connection_id = "2".into();
    status.boot_id = "0123456789abcdef".into();
    status.board_device_id = "p4-fixture".into();
    status.runtime = "esp-p4".into();
    status.capabilities = serde_json::json!({"nativeUsbHid":"p4-hid-keyboard-v1"});
    let event = serde_json::json!({
        "boardDeviceId": "p4-fixture", "action": "voice_key_forward", "context": "main",
        "handledLocally": false, "event": "button.sw1.short_press", "control": "key.1",
        "gesture": "short_press", "value": "mac-ctrl-alt-d", "seq": 7
    });
    let mut cursor = None;
    assert!(super::admit_voice_shortcut(&status, 1, true, &event, &mut cursor).is_none());
    assert!(super::admit_voice_shortcut(&status, 2, false, &event, &mut cursor).is_none());
    for (field, value) in [
        ("boardDeviceId", serde_json::json!("p4-other")),
        ("handledLocally", serde_json::json!(true)),
        ("control", serde_json::json!("key.3")),
        ("context", serde_json::json!("app")),
        ("value", serde_json::json!("untrusted-combination")),
    ] {
        let mut invalid = event.clone();
        invalid[field] = value;
        assert!(super::admit_voice_shortcut(&status, 2, true, &invalid, &mut cursor).is_none());
    }
    assert_eq!(
        super::admit_voice_shortcut(&status, 2, true, &event, &mut cursor),
        Some("mac-ctrl-alt-d")
    );
    assert!(super::admit_voice_shortcut(&status, 2, true, &event, &mut cursor).is_none());
    status.boot_id = "1123456789abcdef".into();
    assert!(super::admit_voice_shortcut(&status, 2, true, &event, &mut cursor).is_some());
    let mut double = event;
    double["event"] = serde_json::json!("button.sw1.double_press");
    double["gesture"] = serde_json::json!("double_press");
    double["seq"] = serde_json::json!(8);
    assert!(super::admit_voice_shortcut(&status, 2, true, &double, &mut cursor).is_none());
    status.capabilities["inputDoublePress"] = serde_json::json!(true);
    assert!(super::admit_voice_shortcut(&status, 2, true, &double, &mut cursor).is_some());
    assert!(super::admit_voice_shortcut(&status, 2, true, &double, &mut cursor).is_none());

    // Custom hid-XX-YY chords require explicit firmware capability and reject dangerous OS combos.
    let mut custom = double;
    custom["value"] = serde_json::json!("hid-0a-06");
    custom["seq"] = serde_json::json!(9);
    assert!(super::admit_voice_shortcut(&status, 2, true, &custom, &mut cursor).is_none());
    status.capabilities["nativeUsbHidChords"] = serde_json::json!("hid-usage-v1");
    assert_eq!(
        super::admit_voice_shortcut(&status, 2, true, &custom, &mut cursor),
        Some("hid-0a-06")
    );
    let mut dangerous = custom;
    for (idx, blocked) in ["hid-05-4c", "hid-0c-29", "hid-04-3d", "hid-08-14"]
        .into_iter()
        .enumerate()
    {
        dangerous["value"] = serde_json::json!(blocked);
        dangerous["seq"] = serde_json::json!(10 + idx as u64);
        assert!(super::admit_voice_shortcut(&status, 2, true, &dangerous, &mut cursor).is_none());
    }
}

#[test]
fn voice_shortcut_offloads_off_serial_rx_without_stalling_frames_or_inbound_owner() {
    use std::io::Cursor;

    static HOOK_STARTED: OnceLock<Mutex<Option<mpsc::Sender<String>>>> = OnceLock::new();
    static HOOK_RELEASE: OnceLock<Mutex<Option<mpsc::Receiver<()>>>> = OnceLock::new();
    fn blocking_voice_preset(profile: &str) -> Result<(), String> {
        if let Some(tx) = HOOK_STARTED
            .get()
            .and_then(|slot| slot.lock().ok())
            .and_then(|mut g| g.take())
        {
            let _ = tx.send(profile.to_string());
        }
        if let Some(rx) = HOOK_RELEASE
            .get()
            .and_then(|slot| slot.lock().ok())
            .and_then(|mut g| g.take())
        {
            let _ = rx.recv_timeout(Duration::from_secs(3));
        }
        Ok(())
    }

    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *HOOK_STARTED
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(started_tx);
    *HOOK_RELEASE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap() = Some(release_rx);

    let manager = super::UsbSerialManager::new();
    let mut status = super::disconnected_usb_status();
    status.connected = true;
    status.connection_id = "2".into();
    status.boot_id = "0123456789abcdef".into();
    status.board_device_id = "p4-fixture".into();
    status.runtime = "esp-p4".into();
    status.capabilities = serde_json::json!({"nativeUsbHid":"p4-hid-keyboard-v1"});
    *manager.status_snapshot.lock().unwrap() = status;
    {
        let _owner = manager.inbound_owner.lock().unwrap();
        manager.inbound_owner.publish(2);
    }

    let frame = |topic: &str, payload: serde_json::Value| -> Vec<u8> {
        let body =
            serde_json::to_vec(&serde_json::json!({"topic": topic, "payload": payload})).unwrap();
        let mut bytes = format!(
            "!P4C1:{:05}:{:08x}:",
            body.len(),
            super::control_integrity::fingerprint(&body)
        )
        .into_bytes();
        bytes.extend(body);
        bytes.push(b'\n');
        bytes
    };

    let mut wire = frame(
        "input/event",
        serde_json::json!({
            "boardDeviceId": "p4-fixture",
            "action": "voice_key_forward",
            "context": "main",
            "handledLocally": false,
            "event": "button.sw1.short_press",
            "control": "key.1",
            "gesture": "short_press",
            "value": "mac-ctrl-alt-d",
            "seq": 1
        }),
    );
    wire.extend(frame("state", serde_json::json!({"ok": true})));

    let (event_tx, event_rx) = mpsc::channel::<(String, serde_json::Value)>();
    let async_tx = event_tx.clone();
    let async_emit: Arc<dyn Fn(String, serde_json::Value) + Send + Sync> =
        Arc::new(move |topic, payload| {
            let _ = async_tx.send((topic, payload));
        });
    let cancel = Arc::new(AtomicBool::new(false));
    let capture = Arc::new(AtomicBool::new(false));

    let reader_manager = manager.clone();
    let reader_done = thread::spawn(move || {
        reader_manager.read_connected_with_voice_shortcut_worker(
            Cursor::new(wire),
            2,
            115200,
            cancel,
            capture,
            true,
            None,
            move |topic, payload| {
                let _ = event_tx.send((topic, payload));
            },
            Some(async_emit),
            blocking_voice_preset,
        );
    });

    // Wait until the worker thread is actively blocked inside send_voice_preset.
    assert_eq!(
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
        "mac-ctrl-alt-d"
    );
    // Serial RX must drain the following frame and exit (releasing inbound_owner)
    // WITHOUT waiting for send_voice_preset to return.
    reader_done
        .join()
        .expect("serial RX must not block on send_voice_preset");
    let _owner_lock = manager
        .inbound_owner
        .connection(&manager.connection)
        .unwrap();

    let mut seen_before_unblock = Vec::new();
    while let Ok((topic, _)) = event_rx.try_recv() {
        seen_before_unblock.push(topic);
    }
    assert!(seen_before_unblock.iter().any(|t| t == "input/event"));
    assert!(seen_before_unblock.iter().any(|t| t == "state"));
    assert!(!seen_before_unblock
        .iter()
        .any(|t| t == "input/voice-shortcut-result"));

    // Release the simulated xdotool worker and verify the shortcut result arrives asynchronously.
    let _ = release_tx.send(());
    let (topic, payload) = event_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(topic, "input/voice-shortcut-result");
    assert_eq!(payload["boardDeviceId"], "p4-fixture");
    assert_eq!(payload["ok"], true);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Requires an authorized Pico, free USB serial port and a physical key press"]
fn p4_voice_shortcut_serial_hardware() {
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let usb = super::UsbSerialManager::new();
    usb.set_desktop_device_id("pico-voice-shortcut-hil");
    let (tx, rx) = std::sync::mpsc::channel();
    usb.connect(&port, move |topic, payload| {
        crate::resolve_button_config_ack(&topic, &payload);
        if topic == "input/voice-shortcut-result" {
            let _ = tx.send(payload);
        }
    })
    .expect("connect Pico");
    let status = usb.status();
    assert_eq!(status.board_device_id, board);
    assert_eq!(status.capabilities["nativeUsbHid"], "p4-hid-keyboard-v1");
    let original = usb.query_button_config(&board).unwrap()["config"]["bindings"].clone();
    let set = |bindings: &serde_json::Value| {
        let request = uuid::Uuid::new_v4().to_string();
        let data = serde_json::json!({"requestId":request,"bindings":bindings});
        crate::send_button_config_and_wait_for_ack(
            &usb,
            &board,
            None,
            "input/config",
            &request,
            &data,
            bindings.as_array().unwrap().len(),
        )
    };
    let mut changed = original.clone();
    let binding = changed
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|binding| binding["event"] == "button.sw1.short_press")
        .expect("SW1 binding");
    binding["action"] = serde_json::json!("voice_key_forward");
    binding["value"] = serde_json::json!("mac-ctrl-alt-d");

    let granted = crate::hotkeys::accessibility_ready();
    let outcome = set(&changed).map(|_| {
        eprintln!("PICO_VOICE_READY accessibility={granted}");
        rx.recv_timeout(std::time::Duration::from_secs(90))
    });
    set(&original).expect("restore original button mappings");
    assert_eq!(
        usb.query_button_config(&board).unwrap()["config"]["bindings"],
        original
    );
    usb.disconnect();
    let result = outcome
        .expect("temporary binding accepted")
        .expect("physical key press");
    assert_eq!(result["boardDeviceId"], board);
    assert_eq!(result["ok"], granted, "{result}");
    eprintln!("PICO_VOICE_RESULT {result}");
}
#[test]
fn component_sync_ended_music_retains_lease_until_owner_releases_it() {
    let boot = "0123456789abcdef";
    for state in ["playing", "buffering", "preparing", "paused", "ended", "idle", "stopped"] {
        let mut media = serde_json::json!({
            "ok":true, "bootId":boot, "displayState":state, "state":state,
            "audioResourceState":"music", "audioActive":true, "bufferedMs":0,
            "resourceSessionId":"song", "sessionId":"song", "resourceSource":"audio.player",
            "preparingOwner":null
        });
        assert_eq!(super::component_install_audio::classify(&media, boot, None)["blocked"], true, "{state}");
        media["audioResourceState"] = "idle".into();
        media["audioActive"] = false.into();
        media["resourceSessionId"] = "".into();
        media["sessionId"] = "".into();
        media["resourceSource"] = "".into();
        assert_eq!(super::component_install_audio::classify(&media, boot, None)["blocked"], false, "{state}");
    }
}
include!("silent_acceptance.rs");
include!("new_components_acceptance.rs");
include!("framework_install_acceptance.rs");
#[test]
#[cfg(target_os = "macos")]
fn paced_macos_serial_writes_do_not_drain_driver() {
    struct Writer(Vec<u8>, Vec<usize>);
    impl std::io::Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(bytes);
            self.1.push(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            panic!("macOS serial drain must not be called");
        }
    }
    let mut writer = Writer(Vec::new(), Vec::new());
    super::write_serial_bytes_paced(&mut writer, b"abcdefg", 3, std::time::Duration::ZERO).unwrap();
    super::flush_serial_writer(&mut writer).unwrap();
    assert_eq!(writer.0, b"abcdefg");
    assert_eq!(writer.1, vec![3, 3, 1]);
}
#[test]
#[cfg(target_os = "linux")]
fn paced_linux_serial_slices_preserve_bytes_and_sleep_only_between_slices() {
    struct Recorder(Vec<u8>, Vec<usize>);
    impl std::io::Write for Recorder {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(bytes);
            self.1.push(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let gap = std::time::Duration::from_micros(250);
    let mut writer = Recorder(Vec::new(), Vec::new());
    let mut sleeps = Vec::new();
    super::write_serial_bytes_in_slices(&mut writer, b"abcdefghij", 3, gap, |d| sleeps.push(d)).unwrap();
    assert_eq!(writer.0, b"abcdefghij");
    assert_eq!(writer.1, vec![3, 3, 3, 1]);
    assert_eq!(sleeps, vec![gap; 3]);

    // Check the production raw block size and pacing constants without a real delay.
    let raw = [0x5a; 8192];
    let mut block = Recorder(Vec::new(), Vec::new());
    sleeps.clear();
    super::write_serial_bytes_in_slices(
        &mut block, &raw, super::P4_CH343_RAW_WRITE_SLICE_BYTES,
        super::P4_CH343_RAW_WRITE_GAP, |d| sleeps.push(d),
    ).unwrap();
    assert_eq!(block.0, raw);
    assert_eq!(block.1, vec![64; 128]);
    assert_eq!(sleeps, vec![gap; 127]);

    // Trailing single chunk and empty input never sleep; zero gap never sleeps.
    sleeps.clear();
    super::write_serial_bytes_in_slices(&mut writer, b"xy", 8, gap, |d| sleeps.push(d)).unwrap();
    assert!(sleeps.is_empty());
    super::write_serial_bytes_in_slices(&mut writer, b"", 4, gap, |d| sleeps.push(d)).unwrap();
    assert!(sleeps.is_empty());
    let mut tiny = Recorder(Vec::new(), Vec::new());
    super::write_serial_bytes_in_slices(&mut tiny, b"ab", 0, std::time::Duration::ZERO, |_| {
        panic!("zero gap must not sleep")
    }).unwrap();
    assert_eq!(tiny.0, b"ab");
    assert_eq!(tiny.1, vec![1, 1]);
}
#[test]
#[cfg(target_os = "linux")]
fn paced_linux_serial_writes_split_slices_and_flush_once_after_body() {
    struct Writer(Vec<u8>, Vec<usize>, usize);
    impl std::io::Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.extend_from_slice(bytes);
            self.1.push(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.2 += 1;
            Ok(())
        }
    }
    let mut writer = Writer(Vec::new(), Vec::new(), 0);
    super::write_serial_bytes_paced(
        &mut writer, b"abcdefg", 3, std::time::Duration::from_micros(250),
    ).unwrap();
    assert_eq!(writer.0, b"abcdefg");
    assert_eq!(writer.1, vec![3, 3, 1]);
    assert_eq!(writer.2, 1);
}
#[test]
fn protected_builtin_selection_ignores_desktop_hash_but_never_uses_custom_slot() {
    use super::*;
    let state = P4AppearanceSlotState {
        active_slot: Some(1),
        slots: vec![
            P4AppearanceSlot {
                slot: 0,
                pack_id: "old-factory-hash".into(),
            },
            P4AppearanceSlot {
                slot: 1,
                pack_id: "new-desktop-hash".into(),
            },
        ],
    };
    assert_eq!(p4_builtin_slot(&state).unwrap().slot, 0);
    assert_eq!(p4_builtin_slot(&state).unwrap().pack_id, "old-factory-hash");
    let missing = P4AppearanceSlotState {
        active_slot: Some(1),
        slots: vec![state.slots[1].clone()],
    };
    assert!(p4_builtin_slot(&missing).is_err());
}

#[test]
fn new_p4_packs_exclude_implicit_defaults_and_keep_explicit_overrides() {
    use super::*;
    let tmp = tempfile::tempdir().unwrap();
    let video = tmp.path().join("done.mp4");
    std::fs::write(&video, b"video").unwrap();
    std::fs::write(video.with_extension("wav"), p4_test_wav()).unwrap();
    let implicit = serde_json::json!({"family":"done","ok":true});
    assert!(p4_custom_audio_path(&implicit, "done", &video, tmp.path(), tmp.path()).is_none());
    let default = serde_json::json!({"audioPath":"done.wav","audioSource":"default"});
    assert!(p4_custom_audio_path(&default, "done", &video, tmp.path(), tmp.path()).is_none());
    for source in [
        serde_json::json!({"audioPath":"done.wav"}),
        serde_json::json!({"audioPath":"done.wav","audioSource":"custom"}),
    ] {
        assert_eq!(
            p4_custom_audio_path(&source, "done", &video, tmp.path(), tmp.path()),
            Some(video.with_extension("wav"))
        );
    }
}

#[test]
fn changing_default_wav_does_not_change_p4_pack_identity() {
    use super::*;
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("done.mp4"), b"video").unwrap();
    let build = |family: serde_json::Value, name: &str| {
        let assets = stage_p4_appearance_pack_with_exporter(
            P4_LEGACY_READY_PROFILE,
            P4_APPEARANCE_HEIGHT,
            &[family],
            tmp.path(),
            tmp.path(),
            &tmp.path().join(name),
            |_, output| {
                std::fs::write(output, b"stream").unwrap();
                Ok(P4ExportedStream {
                    frames: 1,
                    stream_bytes: 6,
                    fps: 15,
                    frame_duration_ms: 67,
                    duration_ms: 67,
                })
            },
        )
        .unwrap();
        p4_pack_id_from_assets(&assets).unwrap()
    };
    let family = serde_json::json!({"family":"done","ok":true});
    std::fs::write(tmp.path().join("done.wav"), p4_test_wav()).unwrap();
    let first = build(family.clone(), "first");
    let mut other = p4_test_wav();
    *other.last_mut().unwrap() ^= 1;
    std::fs::write(tmp.path().join("done.wav"), &other).unwrap();
    assert_eq!(first, build(family, "second"));
    let custom = serde_json::json!({"family":"done","ok":true,"audioPath":"done.wav"});
    let third = build(custom.clone(), "third");
    assert_ne!(first, third);
    std::fs::write(tmp.path().join("done.wav"), p4_test_wav()).unwrap();
    assert_ne!(third, build(custom, "fourth"));
}
use super::*;

fn background_test_manager(mode: usize) -> (UsbSerialManager, Arc<Mutex<Vec<String>>>) {
    struct ReplyWriter {
        pending: Vec<u8>,
        waiters: Arc<Mutex<Vec<DeviceResponseWaiter>>>,
        topics: Arc<Mutex<Vec<String>>>,
        mode: usize,
        running: bool,
    }
    impl Write for ReplyWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.pending.extend_from_slice(bytes);
            assert!(self.pending.len() < 8192);
            while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                let row = self.pending.drain(..=end).collect::<Vec<_>>();
                let request: serde_json::Value = serde_json::from_slice(&row).unwrap();
                let topic = request["topic"].as_str().unwrap();
                self.topics.lock().unwrap().push(topic.into());
                let mut reply = serde_json::json!({"requestId":request["payload"]["requestId"],"ok":true,"boardDeviceId":"p4-test","engine":crate::app_program_background::ENGINE,"bootId":"0123456789abcdef","items":[]});
                let response = if topic == "widget/list" {
                    reply["maxInstalled"] = serde_json::json!(40);
                    reply["complete"] = serde_json::json!(self.mode != 3);
                    reply["recoveryBlocked"] = serde_json::json!(false);
                    reply["items"] = serde_json::json!([{"id":"focus"}]);
                    "widget/inventory"
                } else {
                    match topic {
                        "widget/program-query" => {}
                        "widget/program-inspect" => {
                            reply["installedContent"] = serde_json::json!({"widgetId":"focus","widgetChecksum":"ffffffff","buttonsChecksum":"00000001","spritesChecksum":"00000000"});
                        }
                        "widget/program-start" => {
                            assert_eq!(request["payload"]["widgetChecksum"], "ffffffff");
                            assert_eq!(request["payload"]["bootId"], "0123456789abcdef");
                            self.running = true;
                            if self.mode == 1 {
                                reply["bootId"] = serde_json::json!("1123456789abcdef");
                            }
                            if self.mode == 2 {
                                reply["ok"] = serde_json::json!(false);
                                reply["error"] = serde_json::json!("must-not-reflect");
                            }
                        }
                        "widget/program-stop" => {
                            assert_eq!(request["payload"]["registration"], "1");
                            assert_eq!(request["payload"]["bootId"], "0123456789abcdef");
                            self.running = false;
                        }
                        _ => panic!("unexpected background topic {topic}"),
                    }
                    if self.running || topic == "widget/program-stop" {
                        reply["items"] = serde_json::json!([{"widgetId":"focus","registration":if self.mode==4{"2"}else{"1"},"live":self.running,"stopped":!self.running,"checkpointPending":false,"revision":0,"phase":1,"lastStepUs":10,"maxStepUs":20}]);
                    }
                    "widget/program-status"
                };
                resolve_device_response(&self.waiters, response, &reply);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let manager = UsbSerialManager::new();
    let topics = Arc::new(Mutex::new(Vec::new()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "synthetic-background".into(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(ReplyWriter {
            pending: Vec::new(),
            waiters: manager.device_response_waiters.clone(),
            topics: topics.clone(),
            mode,
            running: false,
        }),
        board_device_id: "p4-test".into(),
        runtime: "esp-p4".into(),
        device_model: String::new(),
        firmware: String::new(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 7,
        wire_protocol: String::new(),
        capabilities: serde_json::json!({"widgetProgram":"p4-component-program-v1","widgetProgramBackground":crate::app_program_background::ENGINE,"widgetProgramInspect":crate::app_program_background::INSPECT,"widgetProgramBackgroundMaxActive":1}),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    (manager, topics)
}
#[test]
fn usb_auto_retires_only_silent_current_generation_outside_ota() {
    let (manager, _) = background_test_manager(0);
    manager
        .last_rx_activity_ms
        .store(crate::current_timestamp_ms(), Ordering::Release);
    assert!(!manager.retire_silent_heartbeat_generation("1", 30_000));
    manager.last_rx_activity_ms.store(0, Ordering::Release);
    assert!(!manager.retire_silent_heartbeat_generation("2", 30_000));
    {
        let _ota = manager.firmware_reconnect_guard.lock().unwrap();
        assert!(!manager.retire_silent_heartbeat_generation("1", 30_000));
    }
    assert!(manager.status().connected);
    let (cancel, capture) = {
        let conn = manager.connection.lock().unwrap();
        let old = conn.as_ref().unwrap();
        (old.cancel_reader.clone(), old.capture_active.clone())
    };
    capture.store(true, Ordering::Release);
    assert!(!manager.retire_silent_heartbeat_generation("1", 30_000));
    capture.store(false, Ordering::Release);
    {
        let _transfer = manager.asset_transfer_guard.lock().unwrap();
        assert!(!manager.retire_silent_heartbeat_generation("1", 30_000));
    }
    {
        let _lease = manager.inbound_owner.lock().unwrap();
        assert!(!manager.retire_silent_heartbeat_generation("1", 30_000));
    }
    assert!(manager.retire_silent_heartbeat_generation("1", 30_000));
    assert!(!manager.status().connected);
    assert!(cancel.load(Ordering::Acquire));
    assert!(!manager.inbound_owner.is_current(1));
    assert!(manager.connection.lock().unwrap().is_none(), "the silent writer was not closed");
}
#[test]
fn background_controller_exact_readonly_preflight_then_one_start_and_one_stop() {
    let (manager, topics) = background_test_manager(0);
    assert!(manager
        .query_background_programs("p4-test")
        .unwrap()
        .items
        .is_empty());
    assert!(
        manager
            .start_background_program("p4-test", "focus")
            .unwrap()
            .confirmed
    );
    assert!(
        manager
            .stop_background_program("p4-test", "focus", "0123456789abcdef", "1")
            .unwrap()
            .confirmed
    );
    assert_eq!(
        *topics.lock().unwrap(),
        [
            "widget/program-query",
            "widget/list",
            "widget/program-inspect",
            "widget/program-start",
            "widget/program-stop"
        ]
    );
    assert!(manager.device_response_waiters.lock().unwrap().is_empty());
}
#[test]
fn background_controller_unknown_never_replays_or_replaces_observed_owner() {
    for mode in [1, 2] {
        let (manager, topics) = background_test_manager(mode);
        let out = manager
            .start_background_program("p4-test", "focus")
            .unwrap();
        assert!(!out.confirmed && out.code == "result_unknown_no_replay");
        assert_eq!(
            topics
                .lock()
                .unwrap()
                .iter()
                .filter(|s| s.as_str() == "widget/program-start")
                .count(),
            1
        );
        assert!(!topics
            .lock()
            .unwrap()
            .iter()
            .any(|s| s == "widget/program-query"));
    }
    let (manager, topics) = background_test_manager(4);
    assert!(
        !manager
            .stop_background_program("p4-test", "focus", "0123456789abcdef", "1")
            .unwrap()
            .confirmed
    );
    assert_eq!(*topics.lock().unwrap(), ["widget/program-stop"]);
}
#[test]
fn background_controller_legacy_busy_or_incomplete_inventory_emits_no_mutation() {
    let (manager, topics) = background_test_manager(3);
    assert!(manager
        .start_background_program("p4-test", "focus")
        .is_err());
    assert_eq!(*topics.lock().unwrap(), ["widget/list"]);
    let (manager, topics) = background_test_manager(0);
    {
        let _guard = manager.asset_transfer_guard.lock().unwrap();
        assert!(manager
            .start_background_program("p4-test", "focus")
            .is_err());
    }
    assert!(topics.lock().unwrap().is_empty());
    manager
        .connection
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .capabilities["widgetProgramInspect"] = serde_json::Value::Null;
    assert!(manager.query_background_programs("p4-test").is_err());
    assert!(topics.lock().unwrap().is_empty());
}

#[test]
fn live_audio_keeps_reader_running_and_never_drains_but_bulk_is_unchanged() {
    struct CheckedWriter {
        pause: Arc<AtomicBool>,
        expected: Arc<AtomicBool>,
        stats: Arc<Mutex<PacedWriterState>>,
        fail_next: Arc<AtomicBool>,
    }
    impl Write for CheckedWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            assert_eq!(
                self.pause.load(Ordering::Acquire),
                self.expected.load(Ordering::Acquire)
            );
            if self.fail_next.swap(false, Ordering::SeqCst) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "synthetic zero-byte timeout",
                ));
            }
            self.stats.lock().unwrap().writes.push(bytes.to_vec());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            assert!(
                self.expected.load(Ordering::Acquire),
                "live traffic must not drain"
            );
            self.stats.lock().unwrap().flushes += 1;
            Ok(())
        }
    }
    let manager = UsbSerialManager::new();
    let stats = Arc::new(Mutex::new(PacedWriterState::default()));
    let expected = Arc::new(AtomicBool::new(false));
    let active = Arc::new(AtomicBool::new(false));
    let fail_next = Arc::new(AtomicBool::new(false));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "test".into(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(CheckedWriter {
            pause: manager.serial_body_write_active.clone(),
            expected: expected.clone(),
            stats: stats.clone(),
            fail_next: fail_next.clone(),
        }),
        board_device_id: "p4-test".into(),
        runtime: "esp-p4".into(),
        device_model: String::new(),
        firmware: String::new(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 7,
        wire_protocol: String::new(),
        capabilities: serde_json::Value::Null,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: active.clone(),
    });
    manager.activate_memory_test_connection();
    manager
        .send("audio/conversation", &serde_json::json!({"enabled":true}))
        .unwrap();
    assert!(active.load(Ordering::Acquire));
    fail_next.store(true, Ordering::SeqCst);
    manager
        .send(
            "audio/play_chunk",
            &serde_json::json!({"data":"a".repeat(4000)}),
        )
        .unwrap();
    assert!(
        manager
            .connection
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .connected,
        "recovered write must not disconnect"
    );
    let transmitted = stats.lock().unwrap().writes.concat();
    let lines = std::str::from_utf8(&transmitted)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 2, "each frame is sent exactly once");
    assert_eq!(lines[1]["payload"]["data"], "a".repeat(4000));
    let previous_writes = stats.lock().unwrap().writes.len();
    assert!(manager
        .send_widget_data("p4-test", &serde_json::json!({"source":"computer.status"}))
        .is_err());
    assert_eq!(
        stats.lock().unwrap().writes.len(),
        previous_writes,
        "widget traffic must yield to audio"
    );
    manager
        .send("system/heartbeat", &serde_json::json!({}))
        .unwrap();
    manager
        .send("ui/conversation", &serde_json::json!({"state":"speaking"}))
        .unwrap();
    assert_eq!(stats.lock().unwrap().flushes, 0);
    expected.store(true, Ordering::Release);
    manager
        .send("firmware/query", &serde_json::json!({}))
        .unwrap();
    #[cfg(target_os = "macos")]
    assert_eq!(
        stats.lock().unwrap().flushes,
        0,
        "macOS uses peer ACKs, never unbounded tcdrain"
    );
    #[cfg(not(target_os = "macos"))]
    assert!(stats.lock().unwrap().flushes > 0);
    assert!(!manager.serial_body_write_active.load(Ordering::Acquire));
    observe_serial_capture(&manager.capture_rx_revision, &active, "audio/end", &serde_json::json!({}));
    assert!(!active.load(Ordering::Acquire));
    expected.store(false, Ordering::Release);
    let before_widget_flushes = stats.lock().unwrap().flushes;
    let before = stats.lock().unwrap().writes.len();
    for try_only in [true, false] {
        assert!(manager
            .app_snapshot_scoped("p4-test", Some(2), &serde_json::json!({}), try_only)
            .is_err());
    }
    assert_eq!(
        before,
        stats.lock().unwrap().writes.len(),
        "retired component generation wrote a frame"
    );
    manager
        .send_widget_data("p4-test", &serde_json::json!({"source":"computer.status"}))
        .unwrap();
    assert_eq!(
        stats.lock().unwrap().flushes,
        before_widget_flushes,
        "background widgets must not block in driver drain"
    );
}

#[test]
fn session_binding_preflight_rejects_retired_agent_or_generation_without_a_write() {
    let manager = UsbSerialManager::new();
    let recorded = Arc::new(Mutex::new(PacedWriterState::default()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "COM21".into(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(PacedWriter(recorded.clone())),
        board_device_id: "p4-test".into(),
        runtime: "esp-p4".into(),
        device_model: "ESP32-P4".into(),
        firmware: "test".into(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 7,
        wire_protocol: "pet-usb-jsonl-v3".into(),
        capabilities: serde_json::json!({"debugBootId":"0123456789abcdef"}),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    {
        let _lease = manager.inbound_owner.lock().unwrap();
        manager.inbound_owner.publish(1);
    }
    *manager.follow_scope.lock().unwrap() = Some(UsbFollowScope {
        generation: 1,
        board: "p4-test".into(),
        agent: "codex".into(),
        session: None,
        submitted: true,
    });
    assert!(manager
        .check_session_follow_target("p4-test", "workbuddy", "1", "0123456789abcdef")
        .is_err());
    assert!(!manager.session_follow_target_is_current("p4-test", "1", "workbuddy"));
    assert!(manager.session_follow_target_is_current("p4-test", "1", "codex"));
    assert!(manager
        .check_session_follow_target("p4-test", "codex", "2", "0123456789abcdef")
        .is_err());
    assert!(manager
        .check_session_follow_target("p4-test", "codex", "1", "ffffffffffffffff")
        .is_err());
    assert_eq!(
        manager.check_session_follow_target("p4-test", "codex", "1", "0123456789abcdef"),
        Ok(1)
    );
    manager
        .follow_scope
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .submitted = false;
    assert!(manager
        .check_session_follow_target("p4-test", "codex", "1", "0123456789abcdef")
        .is_err());
    assert!(!manager.session_follow_target_is_current("p4-test", "1", "codex"));
    assert!(recorded.lock().unwrap().writes.is_empty());
    assert!(manager.send_speech("test").is_err());
    assert!(recorded.lock().unwrap().writes.is_empty());
    {
        let mut scope = manager.follow_scope.lock().unwrap();
        let scope = scope.as_mut().unwrap();
        scope.submitted = true;
        scope.session = Some("active-session".into());
    }
    assert!(manager
        .send(
            "speech/text",
            &serde_json::json!({"text":"old", "source":"codex","sessionId":"retired-session"})
        )
        .is_err());
    assert!(recorded.lock().unwrap().writes.is_empty());
    manager.send_speech("test").unwrap();
    let wire = recorded.lock().unwrap().writes.concat();
    let message: serde_json::Value = serde_json::from_slice(&wire).unwrap();
    assert_eq!(message["topic"], "speech/text");
    assert_eq!(message["payload"]["source"], "codex");
    assert_eq!(message["payload"]["sessionId"], "active-session");
    assert_eq!(message["payload"]["text"], "test");
}

#[test]
fn unwritten_capture_start_only_retracts_its_own_hint() {
    struct FailingWriter {
        revision: Arc<Mutex<u64>>,
        active: Arc<AtomicBool>,
        mode: &'static str,
    }
    impl Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            assert!(self.active.load(Ordering::Acquire));
            let timeout = std::io::Error::from(std::io::ErrorKind::TimedOut);
            match self.mode {
                "partial" => {
                    self.mode = "timeout";
                    return Ok(1);
                }
                "uncertain" => return Err(live_audio_pacing::uncertain_write_error(timeout)),
                "audio/begin" | "audio/chunk" | "audio/status" => observe_serial_capture(
                    &self.revision,
                    &self.active,
                    self.mode,
                    &serde_json::json!({"active":false,"conversation":true}),
                ),
                _ => {}
            }
            Err(timeout)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            panic!("live start must never drain")
        }
    }
    for (topic, payload) in [
        ("audio/conversation", serde_json::json!({"enabled":true})),
        ("audio/control", serde_json::json!({"action":"start"})),
    ] {
        for mode in ["timeout", "already-active", "audio/begin", "audio/chunk", "audio/status", "partial", "uncertain"] {
            let (manager, _) = background_test_manager(0);
            {
                let mut link = manager.connection.lock().unwrap();
                let conn = link.as_mut().unwrap();
                conn.capture_active.store(mode == "already-active", Ordering::Release);
                conn.writer = Box::new(FailingWriter {
                    revision: manager.capture_rx_revision.clone(),
                    active: conn.capture_active.clone(),
                    mode,
                });
            }
            assert!(manager.send(topic, &payload).is_err());
            assert_eq!(manager.is_capture_active(), mode != "timeout", "{topic} {mode}");
            assert_eq!(manager.status().connected, !matches!(mode, "partial" | "uncertain"), "{topic} {mode}");
        }
    }
}

#[test]
fn capture_state_follows_device_without_cross_connection_leakage() {
    let active = AtomicBool::new(false);
    let revision = Mutex::new(0);
    observe_serial_capture(&revision, &active, "audio/begin", &serde_json::json!({}));
    assert!(active.load(Ordering::Acquire));
    observe_serial_capture(
        &revision,
        &active,
        "audio/status",
        &serde_json::json!({"active":false,"conversation":true}),
    );
    assert!(active.load(Ordering::Acquire));
    observe_serial_capture(
        &revision,
        &active,
        "audio/status",
        &serde_json::json!({"active":false,"conversation":false}),
    );
    assert!(!active.load(Ordering::Acquire));
    observe_serial_capture(&revision, &active, "audio/status", &serde_json::json!({}));
    assert!(!active.load(Ordering::Acquire));
}

#[test]
fn ui_capture_guard_stays_conservative_without_waiting_for_the_writer() {
    assert!(!UsbSerialManager::new().capture_busy_for_ui());
    let (manager, _) = background_test_manager(0);
    assert!(!manager.capture_busy_for_ui());

    let writer = manager.connection.lock().unwrap();
    let capture = writer.as_ref().unwrap().capture_active.clone();
    let ui = manager.clone();
    let (tx, rx) = mpsc::channel();
    let check = thread::spawn(move || tx.send(ui.capture_busy_for_ui()).unwrap());
    // Release the lock even on timeout so a regression can't hang the suite.
    let busy = rx.recv_timeout(Duration::from_secs(1));
    drop(writer);
    check.join().unwrap();
    assert!(busy.expect("UI capture check waited for the serial writer"));

    assert!(!manager.capture_busy_for_ui());
    capture.store(true, Ordering::Release);
    assert!(manager.capture_busy_for_ui());
}

#[test]
fn status_returns_the_last_snapshot_while_the_writer_lock_is_busy() {
    let manager = UsbSerialManager::new();
    let recorded = Arc::new(Mutex::new(PacedWriterState::default()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: u64::MAX,
        port_name: "COM21".into(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(PacedWriter(recorded)),
        board_device_id: "p4-test".into(),
        runtime: "esp-p4".into(),
        device_model: "ESP32-P4".into(),
        firmware: "0.7.51-p4".into(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 7,
        wire_protocol: "pet-usb-jsonl-v3".into(),
        capabilities: serde_json::json!({"debugBootId":"0123456789abcdef"}),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();

    assert_eq!(manager.status().port_name, "COM21");
    assert_eq!(manager.status().connection_id, "18446744073709551615");
    assert_eq!(manager.status().boot_id, "0123456789abcdef");
    let mut legacy = serde_json::to_value(manager.status()).unwrap();
    legacy.as_object_mut().unwrap().remove("connectionId");
    legacy.as_object_mut().unwrap().remove("bootId");
    let legacy: UsbConnectionStatus = serde_json::from_value(legacy).unwrap();
    assert!(legacy.connection_id.is_empty() && legacy.boot_id.is_empty());
    let _writer_guard = manager.connection.lock().unwrap();
    let cached = manager.status();
    assert!(cached.connected);
    assert_eq!(cached.board_device_id, "p4-test");
    assert_eq!(cached.connection_id, "18446744073709551615");
    assert_eq!(cached.boot_id, "0123456789abcdef");
    drop(_writer_guard);

    // A new board must be visible even before the first successful poll.
    {
        let mut connection = manager.connection.lock().unwrap();
        connection.as_mut().unwrap().capabilities["debugBootId"] = "0123456789abcdeF".into();
        assert!(usb_connection_status(connection.as_ref().unwrap())
            .boot_id
            .is_empty());
        connection.as_mut().unwrap().board_device_id = "p4-replacement".into();
        cache_usb_status(&manager.status_snapshot, connection.as_ref());
        assert_eq!(manager.status().board_device_id, "p4-replacement");
        connection.as_mut().unwrap().connected = false;
        cache_usb_status(&manager.status_snapshot, connection.as_ref());
        assert!(!manager.status().connected);
        assert!(manager.status().connection_id.is_empty() && manager.status().boot_id.is_empty());
    }
    manager.disconnect();
    let _guard = manager.connection.lock().unwrap();
    let disconnected = manager.status();
    assert!(!disconnected.connected);
    assert!(disconnected.board_device_id.is_empty());
    assert!(disconnected.connection_id.is_empty() && disconnected.boot_id.is_empty());
}

#[test]
fn cross_chip_ota_rejects_before_any_serial_write_or_progress() {
    for (revision, name) in [(301, "firmware.bin"), (100, "firmware-v3.bin")] {
        let manager = UsbSerialManager::new();
        let recorded = Arc::new(Mutex::new(PacedWriterState::default()));
        *manager.connection.lock().unwrap() = Some(UsbConnection {
            connection_id: 1,
            port_name: "test-only".into(),
            baud_rate: P4_USB_UART_BAUD,
            writer: Box::new(PacedWriter(Arc::clone(&recorded))),
            board_device_id: "p4-test".into(),
            runtime: "esp-p4".into(),
            device_model: "ESP32-P4".into(),
            firmware: "0.7.51-p4".into(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 7,
            wire_protocol: "pet-usb-jsonl-v3".into(),
            capabilities: serde_json::json!({"firmwareUpdate":{"hardwareBoardModel":"wifi6","chipRevision":revision}}),
            connected: true,
            cancel_reader: Arc::new(AtomicBool::new(false)),
            capture_active: Arc::new(AtomicBool::new(false)),
        });
        manager.activate_memory_test_connection();
        let image = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("firmware/esp32-p4")
            .join(name);
        let result = manager.update_firmware(
            &image,
            "p4-test",
            None,
            None,
            None,
            |_, _, _| panic!("incompatible firmware must not start transfer"),
            |_| panic!("incompatible firmware must not reconnect"),
        );
        assert!(result.unwrap_err().contains("芯片版本不匹配"));
        assert!(recorded.lock().unwrap().writes.is_empty());
    }
}

#[test]
fn control_transactions_wait_for_an_active_asset_transfer() {
    let manager = UsbSerialManager::new();
    let transfer_manager = manager.clone();
    let (transfer_started_tx, transfer_started_rx) = mpsc::channel();
    let (release_transfer_tx, release_transfer_rx) = mpsc::channel();
    let transfer_thread = thread::spawn(move || {
        transfer_manager.with_asset_transfer_guard(|| {
            transfer_started_tx.send(()).unwrap();
            release_transfer_rx.recv().unwrap();
            Ok(())
        })
    });
    transfer_started_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("asset transfer should acquire the guard");

    let control_manager = manager.clone();
    let (control_started_tx, control_started_rx) = mpsc::channel();
    let control_thread = thread::spawn(move || {
        control_manager.with_asset_transfer_guard(|| {
            control_started_tx.send(()).unwrap();
            Ok(())
        })
    });
    assert!(control_started_rx
        .recv_timeout(Duration::from_millis(50))
        .is_err());

    release_transfer_tx.send(()).unwrap();
    transfer_thread.join().unwrap().unwrap();
    control_started_rx
        .recv_timeout(Duration::from_secs(1))
        .expect("control transaction should resume after the asset transfer");
    control_thread.join().unwrap().unwrap();
}

#[test]
fn app_snapshots_share_media_chunk_boundaries_without_blocking_reader() {
    let manager = UsbSerialManager::new();
    let _priority = media_arbitration::PendingMedia::new(&manager.media_requests_pending);
    // A pending stream isn't a reason to suppress all control feedback.
    assert_eq!(
        manager
            .send_app_snapshot("test", &serde_json::json!({}))
            .unwrap_err(),
        "Not connected"
    );
    let copy = manager.clone();
    let (tx, rx) = mpsc::channel();
    let writer = thread::spawn(move || {
        let _guard = copy.asset_transfer_guard.lock().unwrap();
        tx.send(()).unwrap();
        thread::sleep(Duration::from_millis(70));
    });
    rx.recv().unwrap();
    let at = Instant::now();
    assert!(manager
        .try_send_app_snapshot("test", &serde_json::json!({}))
        .unwrap_err()
        .contains("资源同步"));
    assert!(at.elapsed() < Duration::from_millis(50));
    assert_eq!(
        manager
            .send_app_snapshot("test", &serde_json::json!({}))
            .unwrap_err(),
        "Not connected"
    );
    writer.join().unwrap();
    assert!(manager
        .send_app_snapshot("test", &serde_json::json!({"values":"x".repeat(2049)}))
        .unwrap_err()
        .contains("过大"));
    let _bulk = manager.asset_transfer_guard.lock().unwrap();
    let at = Instant::now();
    assert!(manager
        .send_app_snapshot("test", &serde_json::json!({}))
        .unwrap_err()
        .contains("下一次状态更新"));
    assert!(at.elapsed() < Duration::from_secs(1));
}

#[test]
fn widget_snapshots_yield_to_media_and_priority_cleans_up_on_send_error() {
    let manager = UsbSerialManager::new();
    let priority = media_arbitration::PendingMedia::new(&manager.media_requests_pending);
    assert!(manager
        .send_widget_data("test", &serde_json::json!({}))
        .unwrap_err()
        .contains("音乐正在传输"));
    drop(priority);
    assert!(manager
        .media_request("test", "media/query", serde_json::json!({}))
        .is_err());
    assert_eq!(manager.media_requests_pending.load(Ordering::SeqCst), 0);
    assert!(manager.device_response_waiters.lock().unwrap().is_empty());
}

#[test]
fn preflight_slot_query_only_recognizes_exact_read_only_failures() {
    assert_eq!(
        p4_slot_query_failure_kind("query-a", "appearance IO active"),
        "slot_query_busy"
    );
    assert_eq!(
        p4_slot_query_failure_kind("query-a", "appearance storage unavailable"),
        "slot_query_busy"
    );
    assert_eq!(
        p4_slot_query_failure_kind("query-a", "appearance read snapshot unavailable"),
        "slot_query_snapshot_changed"
    );
    assert_eq!(
        p4_slot_query_failure_kind(
            "query-a",
            "未收到板端素材 OTA 确认: transferId=query-a phase=slot-query"
        ),
        "ack_timeout"
    );
    for error in [
        "未收到板端素材 OTA 确认: transferId=query-b phase=slot-query",
        "未收到板端素材 OTA 确认: transferId=query-a phase=activate",
        "USB connection retired",
    ] {
        assert_eq!(
            p4_slot_query_failure_kind("query-a", error),
            "slot_query_other"
        );
    }
    assert_eq!(
        p4_slot_query_failure_kind("query-a", "appearance outcome unknown"),
        "result_unknown_no_replay"
    );
}

#[test]
fn appearance_preflight_cancellation_is_retained_until_worker_entry_and_released_on_error() {
    let manager = UsbSerialManager::new();
    let id = uuid::Uuid::new_v4().to_string();
    let preflight = || -> Result<(), String> {
        let _request = manager.claim_appearance_sync(Some(id.clone()))?;
        assert!(!manager.cancel_owned_appearance_sync(Some("other")));
        assert!(manager.cancel_owned_appearance_sync(Some(&id)));
        manager.ensure_appearance_sync_not_cancelled(None)?;
        panic!("cancelled preflight must not reach worker")
    };
    assert_eq!(preflight().unwrap_err(), APPEARANCE_SYNC_CANCELLED_ERROR);
    assert!(!manager.cancel_owned_appearance_sync(Some(&id)));
    let _next = manager.claim_appearance_sync(Some(uuid::Uuid::new_v4().to_string())).unwrap();
    manager.ensure_appearance_sync_not_cancelled(None).unwrap();
}

#[test]
fn appearance_cancel_only_stops_the_clicked_request() {
    let manager = UsbSerialManager::new();
    let first = uuid::Uuid::new_v4().to_string();
    let second = uuid::Uuid::new_v4().to_string();
    manager
        .begin_owned_appearance_sync(Some(first.clone()))
        .unwrap();
    assert!(!manager.cancel_owned_appearance_sync(None));
    manager.finish_appearance_sync();
    manager
        .begin_owned_appearance_sync(Some(second.clone()))
        .unwrap();
    assert!(!manager.cancel_owned_appearance_sync(Some(&first)));
    assert!(manager.ensure_appearance_sync_not_cancelled(None).is_ok());
    assert!(manager.cancel_owned_appearance_sync(Some(&second)));
    assert!(manager.ensure_appearance_sync_not_cancelled(None).is_err());
    manager.finish_appearance_sync();
}

#[test]
fn appearance_sync_cancellation_is_scoped_to_an_active_transfer() {
    let manager = UsbSerialManager::new();
    assert!(!manager.cancel_appearance_sync());
    manager
        .begin_appearance_sync()
        .expect("begin appearance sync");
    assert!(manager.begin_appearance_sync().is_err());
    assert!(manager.cancel_appearance_sync());
    assert!(manager.ensure_appearance_sync_not_cancelled(None).is_err());
    manager.finish_appearance_sync();
    assert!(!manager.cancel_appearance_sync());
    manager
        .ensure_appearance_sync_not_cancelled(None)
        .expect("cancel flag resets after completion");
}

#[test]
fn cancelled_current_p4_asset_transaction_never_implicitly_aborts() {
    let manager = UsbSerialManager::new();
    let written = Arc::new(Mutex::new(Vec::new()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "COM15".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(SharedWriter(Arc::clone(&written))),
        board_device_id: "p4-board-a".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4".to_string(),
        firmware: "0.7.35-p4".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 5,
        wire_protocol: "pet-usb-jsonl-v3".to_string(),
        capabilities: serde_json::json!({
            "transport": {
                "rawAssetChunks": true,
                "rawAssetChunkBytes": P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE,
            },
        }),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    manager.begin_appearance_sync().unwrap();
    assert!(manager.cancel_appearance_sync());

    let result = manager.run_serial_asset_transaction("cancel-test", || {
        manager.ensure_appearance_sync_not_cancelled(Some("cancel-test"))
    });

    assert_eq!(result.unwrap_err(), APPEARANCE_SYNC_CANCELLED_ERROR);
    let output = String::from_utf8(written.lock().unwrap().clone()).unwrap();
    let messages = output
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .collect::<Vec<_>>();
    assert!(
        messages.is_empty(),
        "cancel cannot prove whether the prior mutation committed"
    );
    manager.finish_appearance_sync();
}

#[test]
fn usb_component_override_accepts_combined_encoder_rotation() {
    assert_eq!(
        canonical_binding_for_control("SW1 长按"),
        Some(("SW1", "button.sw1.long_press"))
    );
    assert_eq!(
        canonical_binding_for_control("旋钮双向旋转"),
        Some(("前方旋钮", "knob.rotate_cw / knob.rotate_ccw"))
    );
    assert_eq!(
        canonical_binding_for_control("摇杆向下"),
        Some(("前方摇杆", "joystick.down"))
    );
}

#[test]
fn usb_serial_source_contains_no_known_mojibake_codepoints() {
    let sources = [
        ("usb_serial.rs", include_str!("../usb_serial.rs")),
        (
            "usb_serial/connection_handle.rs",
            include_str!("connection_handle.rs"),
        ),
        (
            "usb_serial/transaction_waiters.rs",
            include_str!("transaction_waiters.rs"),
        ),
        (
            "usb_serial/firmware_transaction.rs",
            include_str!("firmware_transaction.rs"),
        ),
        (
            "usb_serial/widget_transaction.rs",
            include_str!("widget_transaction.rs"),
        ),
        (
            "usb_serial/appearance_transaction.rs",
            include_str!("appearance_transaction.rs"),
        ),
    ];
    let forbidden = [
        '\u{922b}', '\u{93c9}', '\u{705e}', '\u{93c3}', '\u{9352}', '\u{93b5}', '\u{7487}',
        '\u{6fb6}', '\u{752f}', '\u{5a0c}', '\u{fffd}',
    ];
    for (path, source) in sources {
        for character in forbidden {
            assert!(
                !source.contains(character),
                "{path} contains mojibake sentinel U+{:04X}",
                character as u32
            );
        }
    }
}

#[derive(Clone)]
struct SharedWriter(Arc<Mutex<Vec<u8>>>);

#[test]
fn local_extended_deck_rejects_historical_quota_before_transport_or_repair() {
    use serde_json::json;
    struct NoWrites;
    impl Write for NoWrites {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            panic!("local capability rejection must precede transport");
        }
        fn flush(&mut self) -> std::io::Result<()> {
            panic!("local capability rejection must not flush");
        }
    }
    for count in [17, 24, 25, 32, 33, 64] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("runtime")).unwrap();
        let runtime = json!({"local":{"kind":"deck","groups":[{"items":vec![json!({});count]}]}});
        std::fs::write(
            dir.path().join("runtime/widget.json"),
            serde_json::to_vec(&runtime).unwrap(),
        )
        .unwrap();
        for repair in [false, true] {
            let manager = UsbSerialManager::new();
            *manager.connection.lock().unwrap() = Some(UsbConnection {
                connection_id: 1,
                port_name: "synthetic-only".into(),
                baud_rate: P4_USB_UART_BAUD,
                writer: Box::new(NoWrites),
                board_device_id: "p4-mask-test".into(),
                runtime: "esp-p4".into(),
                device_model: String::new(),
                firmware: String::new(),
                build_id: String::new(),
                git_sha: String::new(),
                build_dirty: false,
                protocol_schema: 7,
                wire_protocol: String::new(),
                capabilities: json!({"widgetLocalTools":"p4-local-tools-v1","widgetQuota":"p4-quota-v3","maxLocalItems":64}),
                connected: true,
                cancel_reader: Arc::new(AtomicBool::new(false)),
                capture_active: Arc::new(AtomicBool::new(false)),
            });
            manager.activate_memory_test_connection();
            if count == 17 && !repair {
                let stale = manager
                    .install_widget_clawpkg_with_title(
                        "p4-mask-test",
                        Some("old-link"),
                        "synthetic-mask",
                        dir.path(),
                        &HashMap::new(),
                        None,
                        |_, _, _| {},
                    )
                    .unwrap_err();
                assert!(stale.contains("连接已切换"));
                assert!(manager
                    .install_static_widget("p4-mask-test", "old-link", "write", "switch")
                    .unwrap_err()
                    .contains("连接已切换"));
            }
            let error = manager
                .install_widget_clawpkg_mode(
                    "p4-mask-test",
                    "synthetic-mask",
                    dir.path(),
                    &HashMap::new(),
                    |_, _, _| {},
                    repair,
                    None,
                    None,
                )
                .unwrap_err();
            assert!(
                error.contains("16 项接收边界"),
                "count={count} repair={repair}: {error}"
            );
        }
    }
}

#[test]
fn app_form_transfer_rejects_old_capability_and_bad_overrides_before_any_write() {
    use serde_json::json;
    struct NoWrites;
    impl Write for NoWrites {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            panic!("form validation must precede widget/begin");
        }
        fn flush(&mut self) -> std::io::Result<()> {
            panic!("no transport operations during rejection");
        }
    }
    for with_png in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("runtime")).unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        let (mut runtime, buttons) = crate::component_extension::app_form::fixture();
        if with_png {
            runtime["surface"]["images"] = json!([{"id":"tiny","asset":"assets/tiny.png","frame_width":8,"frame_height":8,"frames":1,"fps":1}]);
            runtime["surface"]["elements"].as_array_mut().unwrap().push(
                json!({"type":"image","x":250,"y":20,"w":8,"h":8,"color":65535,"image":"tiny"}),
            );
            image::RgbaImage::from_pixel(8, 8, image::Rgba([20, 40, 60, 255]))
                .save(dir.path().join("assets/tiny.png"))
                .unwrap();
        }
        std::fs::write(
            dir.path().join("runtime/widget.json"),
            serde_json::to_vec(&runtime).unwrap(),
        )
        .unwrap();
        std::fs::write(
            dir.path().join("buttons.json"),
            serde_json::to_vec(&buttons).unwrap(),
        )
        .unwrap();
        for bad_override in [None, Some("SW3 短按"), Some("SW2 短按")] {
            let manager = UsbSerialManager::new();
            let mut capabilities = json!({"widgetAppSurface":"p4-app-surface-v1","widgetAppGraphics":"p4-app-graphics-v1","widgetVariableBindings":"p4-variable-bindings-v1","widgetInput":"p4-input-v1","widgetSurfaceImages":"p4-surface-images-v1"});
            if bad_override.is_some() {
                capabilities["widgetAppForm"] = json!(crate::component_extension::app_form::ENGINE);
            }
            *manager.connection.lock().unwrap() = Some(UsbConnection {
                connection_id: 1,
                port_name: "synthetic-only".into(),
                baud_rate: P4_USB_UART_BAUD,
                writer: Box::new(NoWrites),
                board_device_id: "p4-form-test".into(),
                runtime: "esp-p4".into(),
                device_model: String::new(),
                firmware: String::new(),
                build_id: String::new(),
                git_sha: String::new(),
                build_dirty: false,
                protocol_schema: 7,
                wire_protocol: String::new(),
                capabilities,
                connected: true,
                cancel_reader: Arc::new(AtomicBool::new(false)),
                capture_active: Arc::new(AtomicBool::new(false)),
            });
            manager.activate_memory_test_connection();
            let overrides = bad_override
                .map(|control| HashMap::from([("edit.accept".to_string(), control.to_string())]))
                .unwrap_or_default();
            let error = manager
                .install_widget_clawpkg_on_board(
                    "p4-form-test",
                    "synthetic-form",
                    dir.path(),
                    &overrides,
                    |_, _, _| {},
                )
                .unwrap_err();
            assert!(
                error.contains(if bad_override.is_none() {
                    "有界表单能力"
                } else {
                    "表单需要"
                }),
                "{with_png}: {error}"
            );
        }
    }
}

#[derive(Default)]
struct PacedWriterState {
    writes: Vec<Vec<u8>>,
    flushes: usize,
}

struct PacedWriter(Arc<Mutex<PacedWriterState>>);

fn p4_test_wav() -> Vec<u8> {
    let pcm = [0x00, 0x00, 0xff, 0x7f];
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&16_000u32.to_le_bytes());
    wav.extend_from_slice(&32_000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav
}

impl Write for SharedWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Write for PacedWriter {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().writes.push(buffer.to_vec());
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.lock().unwrap().flushes += 1;
        Ok(())
    }
}

#[test]
fn actual_reader_checks_control_bytes_before_json_and_retains_fragmented_tail() {
    use std::collections::VecDeque;
    struct Pieces {
        chunks: VecDeque<Result<Vec<u8>, std::io::ErrorKind>>,
    }
    impl Read for Pieces {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            match self.chunks.pop_front() {
                None => Ok(0),
                Some(Err(kind)) => Err(kind.into()),
                Some(Ok(bytes)) => {
                    let n = out.len().min(bytes.len());
                    out[..n].copy_from_slice(&bytes[..n]);
                    if n < bytes.len() {
                        self.chunks.push_front(Ok(bytes[n..].to_vec()));
                    }
                    Ok(n)
                }
            }
        }
    }
    let body = "{\"topic\":\"protocol/ack\",\"payload\":{\"value\":\"中文😀\"}}";
    let mut guarded = format!(
        "!P4C1:{:05}:{:08x}:",
        body.len(),
        control_integrity::fingerprint(body.as_bytes())
    )
    .into_bytes();
    guarded.extend_from_slice(body.as_bytes());
    guarded.push(b'\n');
    let following = b"{\"topic\":\"next\",\"payload\":{}}\n";
    for cut in 1..guarded.len() {
        let input = Pieces {
            chunks: VecDeque::from([
                Ok(guarded[..cut].to_vec()),
                Err(std::io::ErrorKind::TimedOut),
                Ok(guarded[cut..].to_vec()),
                Ok(following.to_vec()),
            ]),
        };
        let mut reader = BufReader::with_capacity(7, input);
        let mut pending = Vec::new();
        assert!(
            matches!(read_serial_frame(&mut reader,&mut pending),Err(ref e) if e.kind()==std::io::ErrorKind::TimedOut)
        );
        let frame = read_serial_frame(&mut reader, &mut pending)
            .unwrap()
            .unwrap();
        assert!(frame.integrity.framed && frame.integrity.failure.is_none() && frame.valid_utf8);
        assert_eq!(
            parse_serial_frame(&frame).unwrap().payload["value"],
            "中文😀"
        );
        let tail = read_serial_frame(&mut reader, &mut pending)
            .unwrap()
            .unwrap();
        assert_eq!(parse_serial_frame(&tail).unwrap().topic, "next");
        assert!(!tail.integrity.framed);
        assert!(!control_integrity::permitted(
            tail.integrity,
            true,
            "protocol/ack"
        ));
    }
    let mut damaged = guarded.clone();
    let at = damaged.iter().rposition(|b| *b == b'v').unwrap();
    damaged[at] = b'w';
    assert!(serde_json::from_slice::<serde_json::Value>(&damaged[21..damaged.len() - 1]).is_ok());
    let mut reader = BufReader::new(std::io::Cursor::new([damaged, following.to_vec()].concat()));
    let mut pending = Vec::new();
    let bad = read_serial_frame(&mut reader, &mut pending)
        .unwrap()
        .unwrap();
    assert_eq!(
        bad.integrity.failure,
        Some(control_integrity::Failure::Hash)
    );
    assert!(parse_serial_frame(&bad).is_none());
    assert_eq!(
        parse_serial_frame(
            &read_serial_frame(&mut reader, &mut pending)
                .unwrap()
                .unwrap()
        )
        .unwrap()
        .topic,
        "next"
    );
    // A checksum must NEVER make invalid UTF-8 acceptable by replacement.
    let raw = b"{\"topic\":\"reply\",\"payload\":{\"text\":\"\xff\"}}";
    let mut invalid = format!(
        "!P4C1:{:05}:{:08x}:",
        raw.len(),
        control_integrity::fingerprint(raw)
    )
    .into_bytes();
    invalid.extend_from_slice(raw);
    invalid.push(b'\n');
    let mut reader = BufReader::new(std::io::Cursor::new(invalid));
    let bad = read_serial_frame(&mut reader, &mut pending)
        .unwrap()
        .unwrap();
    assert!(
        bad.integrity.failure.is_none() && !bad.valid_utf8 && parse_serial_frame(&bad).is_none()
    );
}

#[test]
fn invalid_utf8_json_is_never_repaired_into_a_protocol_message() {
    let damaged = b"{\"topic\":\"hello\",\"payload\":{\"deviceId\":\"bo\xffard\"}}\n";
    let valid = "{\"topic\":\"next\",\"payload\":{\"text\":\"中文😀\u{fffd}\"}}\r\n";
    let input = [damaged.as_slice(), valid.as_bytes()].concat();
    for capacity in [1, 7, 64, 8192] {
        let mut reader = BufReader::with_capacity(capacity, std::io::Cursor::new(&input));
        let mut buffer = Vec::new();
        let frame = read_serial_frame(&mut reader, &mut buffer)
            .unwrap()
            .unwrap();
        assert!(!frame.valid_utf8);
        // This is precisely the former bug: syntactically valid JSON after
        // replacement could have resolved an ACK or changed device identity.
        assert!(parse_serial_message(&frame.text).is_some());
        assert!(parse_serial_frame(&frame).is_none());
        assert!(buffer.is_empty());
        let following = read_serial_frame(&mut reader, &mut buffer)
            .unwrap()
            .unwrap();
        assert!(following.valid_utf8);
        let message = parse_serial_frame(&following).unwrap();
        assert_eq!(message.topic, "next");
        // A deliberately encoded U+FFFD is valid data, not evidence of loss.
        assert_eq!(message.payload["text"], "中文😀\u{fffd}");
        assert!(read_serial_frame(&mut reader, &mut buffer)
            .unwrap()
            .is_none());
    }
}

#[test]
fn non_utf8_boot_frame_is_discarded_whole_before_next_valid_frame() {
    let input =
        b"\xff\xfe boot {\"topic\":\"not_salvaged\"}\n{\"topic\":\"hello\",\"payload\":{}}\n";
    let mut reader = BufReader::with_capacity(7, std::io::Cursor::new(input));
    let mut buffer = Vec::new();
    let boot = read_serial_frame(&mut reader, &mut buffer)
        .unwrap()
        .unwrap();
    assert!(!boot.valid_utf8 && parse_serial_frame(&boot).is_none());
    let next = read_serial_frame(&mut reader, &mut buffer)
        .unwrap()
        .unwrap();
    assert!(next.valid_utf8);
    assert_eq!(parse_serial_frame(&next).unwrap().topic, "hello");
}

#[test]
fn non_utf8_boot_output_does_not_block_following_json_message() {
    let input = b"\xff\xfeESP-ROM boot output\r\n{\"topic\":\"hello\",\"payload\":{\"fw\":\"0.4.0-p4\"}}\r\n";
    let mut reader = BufReader::new(std::io::Cursor::new(input));
    let mut buffer = Vec::new();

    let boot_line = read_serial_line_lossy(&mut reader, &mut buffer)
        .unwrap()
        .unwrap();
    assert!(serde_json::from_str::<SerialMessage>(&boot_line).is_err());

    let json_line = read_serial_line_lossy(&mut reader, &mut buffer)
        .unwrap()
        .unwrap();
    let message: SerialMessage = serde_json::from_str(&json_line).unwrap();

    assert_eq!(message.topic, "hello");
    assert_eq!(message.payload["fw"], "0.4.0-p4");
}

#[test]
fn serial_probe_handoff_retains_prefetched_frames() {
    let hello = b"{\"topic\":\"hello\",\"payload\":{}}\n";
    let next = b"{\"topic\":\"debug/identity\",\"payload\":{\"requestId\":\"local-proof\"}}\n";
    let final_line = b"{\"topic\":\"audio/status\",\"payload\":{\"active\":false}}\n";
    let input = [hello.as_slice(), next.as_slice(), final_line.as_slice()].concat();
    // Reproduce the old handoff with exactly the same production line reader.
    let mut old = BufReader::new(std::io::Cursor::new(&input));
    let mut line = Vec::new();
    assert_eq!(
        parse_serial_message(
            &read_serial_line_lossy(&mut old, &mut line)
                .unwrap()
                .unwrap()
        )
        .unwrap()
        .topic,
        "hello"
    );
    assert!(!old.buffer().is_empty());
    let mut discarded = BufReader::new(old.into_inner());
    assert!(read_serial_line_lossy(&mut discarded, &mut line)
        .unwrap()
        .is_none());
    // Includes a partially prefetched next frame, several complete frames,
    // and buffers too small to prefetch. No scanning/salvaging/replay added.
    for capacity in [1, 7, 32, 64, 512, 8192] {
        let mut reader = BufReader::with_capacity(capacity, std::io::Cursor::new(&input));
        let first = read_serial_line_lossy(&mut reader, &mut line)
            .unwrap()
            .unwrap();
        let message = parse_serial_message(&first).unwrap();
        let prefetched = reader.buffer().to_vec();
        let mut connected =
            ProbedSerialPort::from_verified_reader(Vec::<u8>::new(), reader, 4_000_000, message);
        assert_eq!(connected.reader.buffer(), prefetched);
        assert_eq!(connected.hello.topic, "hello");
        assert_eq!(connected.baud, 4_000_000);
        for expected in [next.as_slice(), final_line.as_slice()] {
            assert_eq!(
                read_serial_line_lossy(&mut connected.reader, &mut line)
                    .unwrap()
                    .unwrap()
                    .as_bytes(),
                &expected[..expected.len() - 1]
            );
        }
        assert!(read_serial_line_lossy(&mut connected.reader, &mut line)
            .unwrap()
            .is_none());
    }
}

#[test]
fn probe_and_connected_reads_share_bounded_transient_policy_without_losing_prefix() {
    use std::collections::VecDeque;
    struct Fragments(VecDeque<Result<Vec<u8>, std::io::ErrorKind>>);
    impl std::io::Read for Fragments {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            match self.0.pop_front() {
                Some(Err(kind)) => Err(kind.into()),
                Some(Ok(mut bytes)) => {
                    let count = bytes.len().min(out.len());
                    out[..count].copy_from_slice(&bytes[..count]);
                    if count < bytes.len() {
                        self.0.push_front(Ok(bytes.split_off(count)));
                    }
                    Ok(count)
                }
                None => Ok(0),
            }
        }
    }
    let line = b"{\"topic\":\"hello\",\"payload\":{\"ok\":true}}\n";
    for kind in [
        std::io::ErrorKind::TimedOut,
        std::io::ErrorKind::Interrupted,
        std::io::ErrorKind::WouldBlock,
    ] {
        for cut in 1..line.len() {
            let mut reader = BufReader::new(Fragments(VecDeque::from([
                Ok(line[..cut].to_vec()),
                Err(kind),
                Err(kind),
                Ok(line[cut..].to_vec()),
            ])));
            let mut pending = Vec::new();
            for _ in 0..2 {
                let error = match read_serial_frame(&mut reader, &mut pending) {
                    Err(error) => error,
                    Ok(_) => panic!("transient read must preserve the unfinished frame"),
                };
                assert_eq!(error.kind(), kind);
                let delay = serial_read_recovery_delay(&error).unwrap();
                assert_eq!(
                    delay,
                    if kind == std::io::ErrorKind::TimedOut {
                        Duration::ZERO
                    } else {
                        Duration::from_millis(2)
                    }
                );
                assert_eq!(pending, &line[..cut]);
            }
            let frame = read_serial_frame(&mut reader, &mut pending)
                .unwrap()
                .unwrap();
            assert_eq!(parse_serial_frame(&frame).unwrap().topic, "hello");
            assert!(pending.is_empty());
            assert!(read_serial_frame(&mut reader, &mut pending)
                .unwrap()
                .is_none());
        }
    }
    for kind in [
        std::io::ErrorKind::BrokenPipe,
        std::io::ErrorKind::PermissionDenied,
        std::io::ErrorKind::InvalidData,
        std::io::ErrorKind::UnexpectedEof,
    ] {
        assert_eq!(serial_read_recovery_delay(&kind.into()), None);
    }
}

#[test]
fn serial_frames_survive_every_timeout_split_and_repeated_timeouts() {
    use std::collections::VecDeque;
    struct Fragmented(VecDeque<Option<Vec<u8>>>, std::io::ErrorKind);
    impl std::io::Read for Fragmented {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            match self.0.pop_front() {
                Some(None) => Err(self.1.into()),
                Some(Some(bytes)) => {
                    out[..bytes.len()].copy_from_slice(&bytes);
                    Ok(bytes.len())
                }
                None => Ok(0),
            }
        }
    }
    for (kind, topic) in [
        std::io::ErrorKind::TimedOut,
        std::io::ErrorKind::WouldBlock,
        std::io::ErrorKind::Interrupted,
    ]
    .into_iter()
    .flat_map(|kind| ["hello", "firmware/chunk_ack"].map(|topic| (kind, topic)))
    {
        let line = format!("{{\"topic\":\"{topic}\",\"payload\":{{\"ok\":true}}}}\r\n");
        for split in 1..line.len() - 1 {
            let port = Fragmented(
                VecDeque::from([
                    Some(line.as_bytes()[..split].to_vec()),
                    None,
                    None,
                    Some(line.as_bytes()[split..].to_vec()),
                    Some(b"{\"topic\":\"next\",\"payload\":{}}\n".to_vec()),
                ]),
                kind,
            );
            let mut reader = BufReader::new(port);
            let mut buffer = Vec::new();
            for _ in 0..2 {
                assert_eq!(
                    read_serial_line_lossy(&mut reader, &mut buffer)
                        .unwrap_err()
                        .kind(),
                    kind
                );
            }
            let frame = read_serial_line_lossy(&mut reader, &mut buffer)
                .unwrap()
                .unwrap();
            assert_eq!(frame, line.trim_end());
            assert_eq!(parse_serial_message(&frame).unwrap().topic, topic);
            assert!(buffer.is_empty());
            assert_eq!(
                parse_serial_message(
                    &read_serial_line_lossy(&mut reader, &mut buffer)
                        .unwrap()
                        .unwrap()
                )
                .unwrap()
                .topic,
                "next"
            );
        }
    }
}

#[test]
fn screenshot_serial_frames_preserve_base64_across_fragments_and_timeouts() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use std::collections::VecDeque;

    struct Fragmented {
        reads: VecDeque<Result<Vec<u8>, std::io::ErrorKind>>,
    }
    impl std::io::Read for Fragmented {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            match self.reads.pop_front() {
                Some(Ok(bytes)) => {
                    let count = out.len().min(bytes.len());
                    out[..count].copy_from_slice(&bytes[..count]);
                    if count < bytes.len() {
                        self.reads.push_front(Ok(bytes[count..].to_vec()));
                    }
                    Ok(count)
                }
                Some(Err(kind)) => Err(kind.into()),
                None => Ok(0),
            }
        }
    }

    let raw = (0..3072)
        .map(|i| ((i * 73 + i / 7) % 256) as u8)
        .collect::<Vec<_>>();
    let encoded = STANDARD.encode(&raw);
    assert_eq!(encoded.len(), 4096);
    let checksum = raw.iter().fold(2166136261u32, |sum, byte| {
        (sum ^ u32::from(*byte)).wrapping_mul(16777619)
    });
    let payload = serde_json::json!({"id":"offline-frame","index":23,"rawSize":3072,"checksum":format!("{checksum:08x}"),"data":encoded});
    let line = format!(
        "{}\r\n",
        serde_json::json!({"topic":"debug/screenshot_chunk","payload":payload})
    );
    let following = "{\"topic\":\"debug/screenshot_end\",\"payload\":{\"id\":\"offline-frame\",\"chunks\":200}}\n";
    let verify_chunk = |frame: &str| {
        assert_eq!(frame, line.trim_end_matches(['\r', '\n']));
        let message = parse_serial_message(frame).unwrap();
        assert_eq!(message.topic, "debug/screenshot_chunk");
        assert_eq!(message.payload, payload);
        let data = message.payload["data"].as_str().unwrap();
        assert_eq!(data.len(), 4096);
        assert_eq!(STANDARD.decode(data).unwrap(), raw);
    };
    let verify_following = |reader: &mut BufReader<Fragmented>, buffer: &mut Vec<u8>| {
        let next = read_serial_line_lossy(reader, buffer).unwrap().unwrap();
        assert_eq!(next, following.trim_end());
        assert_eq!(
            parse_serial_message(&next).unwrap().topic,
            "debug/screenshot_end"
        );
        assert!(buffer.is_empty());
    };

    // Exercise every boundary, including JSON syntax, all base64 bytes,
    // and CR/LF. Temporary errors never mean that a prefix may be dropped.
    for kind in [
        std::io::ErrorKind::TimedOut,
        std::io::ErrorKind::WouldBlock,
        std::io::ErrorKind::Interrupted,
    ] {
        for split in 1..line.len() {
            let mut rest = line.as_bytes()[split..].to_vec();
            rest.extend_from_slice(following.as_bytes());
            let mut reader = BufReader::new(Fragmented {
                reads: VecDeque::from([
                    Ok(line.as_bytes()[..split].to_vec()),
                    Err(kind),
                    Err(kind),
                    Ok(rest),
                ]),
            });
            let mut buffer = Vec::new();
            for _ in 0..2 {
                assert_eq!(
                    read_serial_line_lossy(&mut reader, &mut buffer)
                        .unwrap_err()
                        .kind(),
                    kind,
                    "split={split}, kind={kind:?}"
                );
                assert_eq!(
                    buffer,
                    line.as_bytes()[..split],
                    "split={split}, kind={kind:?}"
                );
            }
            verify_chunk(
                &read_serial_line_lossy(&mut reader, &mut buffer)
                    .unwrap()
                    .unwrap(),
            );
            verify_following(&mut reader, &mut buffer);
        }
    }

    // A single syscall can also end inside either line or return both;
    // packet-sized fragmentation must not add, omit or consume ahead bytes.
    let stream = [line.as_bytes(), following.as_bytes()].concat();
    for size in [1, 63, 64, 127, 128, 129, 255, 1023, 4095, 4096, 8192] {
        let reads = stream
            .chunks(size)
            .map(|chunk| Ok(chunk.to_vec()))
            .collect();
        let mut reader = BufReader::new(Fragmented { reads });
        let mut buffer = Vec::new();
        verify_chunk(
            &read_serial_line_lossy(&mut reader, &mut buffer)
                .unwrap()
                .unwrap(),
        );
        verify_following(&mut reader, &mut buffer);
    }
}

#[test]
fn serial_noise_is_bounded_and_eof_discards_an_incomplete_frame() {
    let mut reader = BufReader::new(std::io::Cursor::new(vec![b'x'; 256 * 1024 + 1]));
    let mut buffer = Vec::new();
    assert_eq!(
        read_serial_line_lossy(&mut reader, &mut buffer)
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidData
    );
    assert!(buffer.is_empty());
    let mut reader = BufReader::new(std::io::Cursor::new(b"incomplete"));
    assert!(read_serial_line_lossy(&mut reader, &mut buffer)
        .unwrap()
        .is_none());
    assert!(buffer.is_empty());
}

#[test]
fn prefers_macos_callout_port_over_blocking_tty_pair() {
    let devices = vec![
        UsbDeviceInfo {
            port_name: "/dev/tty.usbmodem11201".to_string(),
            vid: 0x0525,
            pid: 0xa4a7,
            serial_number: String::new(),
            manufacturer: String::new(),
            product: "Gadget Serial v2.4".to_string(),
        },
        UsbDeviceInfo {
            port_name: "/dev/cu.usbmodem11201".to_string(),
            vid: 0x0525,
            pid: 0xa4a7,
            serial_number: String::new(),
            manufacturer: String::new(),
            product: "Gadget Serial v2.4".to_string(),
        },
    ];

    let normalized = prefer_callout_ports_for_macos(devices);

    assert_eq!(normalized.len(), 1);
    assert_eq!(normalized[0].port_name, "/dev/cu.usbmodem11201");
}

#[test]
fn accepts_documented_usbserial_adapter_ports() {
    assert!(is_supported_usb_serial_port(
        "/dev/cu.usbserial-210",
        0x1a86
    ));
}

#[test]
fn accepts_espressif_native_usb_cdc_ports() {
    assert!(is_supported_usb_serial_port("COM15", 0x303a));
}

#[test]
fn rejects_usb_serial_devices_without_an_assigned_port_name() {
    for vid in [0x1d6b, 0x0525, 0x303a, 0x1a86, 0x10c4, 0x0403] {
        assert!(!is_supported_usb_serial_port("", vid));
        assert!(!is_supported_usb_serial_port("   ", vid));
    }
}

#[test]
fn wch_adapters_probe_protocol_bauds_without_using_the_com_number() {
    for (pid, port_name) in [
        (0x55d3, "COM5"),
        (0x55d4, "/dev/cu.wchusbserial1420"),
        (0x7523, "COM3"),
    ] {
        let device = UsbDeviceInfo {
            port_name: port_name.to_string(),
            vid: 0x1a86,
            pid,
            serial_number: String::new(),
            manufacturer: "wch.cn".to_string(),
            product: "WCH USB serial".to_string(),
        };
        assert_eq!(
            serial_baud_candidates_for_device(Some(&device)),
            vec![
                P4_UNIFIED_UART_BAUD,
                P4_COMPAT_UART_BAUD,
                P4_USB_UART_TRANSITION_BAUD,
                DEFAULT_USB_SERIAL_BAUD,
                LEGACY_USB_SERIAL_BAUD
            ]
        );
    }

    let macos_driver_name_only = UsbDeviceInfo {
        port_name: "/dev/cu.wchusbserial110".to_string(),
        vid: 0,
        pid: 0,
        serial_number: String::new(),
        manufacturer: String::new(),
        product: String::new(),
    };
    assert!(usb_serial_device_prefers_high_speed(
        &macos_driver_name_only
    ));
}

#[test]
fn probe_requests_identity_without_acknowledging_an_unverified_device() {
    let messages = serial_probe_handshake_messages("desktop-1");

    assert!(SERIAL_PROBE_TIMEOUT >= Duration::from_secs(8));
    assert_eq!(SERIAL_AUTO_PROBE_TIMEOUT, Duration::from_millis(1500));
    assert!(SERIAL_AUTO_PROBE_TIMEOUT < SERIAL_PROBE_TIMEOUT);
    assert_eq!(
        serial_probe_attempt_timeout(true, P4_UNIFIED_UART_BAUD, SERIAL_AUTO_PROBE_TIMEOUT, false),
        SERIAL_PROBE_TIMEOUT
    );
    assert!(SERIAL_PROBE_HANDSHAKE_RETRY_INTERVAL <= Duration::from_secs(1));
    assert_eq!(messages[0]["topic"], "bind");
    assert_eq!(messages[0]["payload"]["desktopDeviceId"], "desktop-1");
    assert_eq!(messages[1]["type"], "hello");
    assert!(messages.iter().all(|message| message["topic"] != "ack"));
}

#[test]
fn known_bridge_waits_for_cold_boot_at_first_usable_baud_only() {
    for first_baud in [
        P4_UNIFIED_UART_BAUD,
        P4_COMPAT_UART_BAUD,
        DEFAULT_USB_SERIAL_BAUD,
    ] {
        for mode in [SERIAL_AUTO_PROBE_TIMEOUT, SERIAL_PROBE_TIMEOUT] {
            assert_eq!(
                serial_probe_attempt_timeout(true, first_baud, mode, true),
                Duration::from_secs(40)
            );
            assert_eq!(
                serial_probe_attempt_timeout(false, first_baud, mode, true),
                Duration::from_millis(1500)
            );
        }
    }
}

#[test]
fn unknown_ports_keep_legacy_probe_budgets() {
    let first_auto = if cfg!(windows) {
        SERIAL_AUTO_PROBE_TIMEOUT
    } else {
        SERIAL_PROBE_TIMEOUT
    };
    for baud in [DEFAULT_USB_SERIAL_BAUD, LEGACY_USB_SERIAL_BAUD] {
        assert_eq!(
            serial_probe_attempt_timeout(true, baud, SERIAL_AUTO_PROBE_TIMEOUT, false),
            first_auto
        );
        assert_eq!(
            serial_probe_attempt_timeout(false, baud, SERIAL_AUTO_PROBE_TIMEOUT, false),
            SERIAL_AUTO_PROBE_TIMEOUT
        );
        assert_eq!(
            serial_probe_attempt_timeout(false, baud, SERIAL_PROBE_TIMEOUT, false),
            SERIAL_PROBE_TIMEOUT
        );
    }
}

#[test]
fn cold_boot_budget_is_limited_to_recognized_serial_bridges() {
    let mut device = UsbDeviceInfo {
        port_name: "/dev/cu.wchusbserial1420".into(),
        vid: 0x1a86,
        pid: 0x55d3,
        serial_number: String::new(),
        manufacturer: String::new(),
        product: String::new(),
    };
    assert!(usb_serial_device_may_need_p4_boot_window(&device));
    device.vid = 0;
    assert!(usb_serial_device_may_need_p4_boot_window(&device));
    device.vid = 0x1a86;
    device.pid = 0x7523;
    assert!(!usb_serial_device_may_need_p4_boot_window(&device));
}

#[cfg(unix)]
#[test]
fn fallback_baud_keeps_the_same_open_port_and_buffered_tail() {
    use serialport::SerialPort;
    let (mut host, mut board) = serialport::TTYPort::pair().expect("create test PTY");
    host.set_timeout(Duration::from_millis(20)).unwrap();
    board.set_timeout(Duration::from_millis(20)).unwrap();
    let mut handles = Some((
        Box::new(host.try_clone_native().unwrap()) as Box<dyn SerialPort>,
        Box::new(host) as Box<dyn SerialPort>,
    ));
    let peer = thread::spawn(move || {
        let mut first_nonce = None;
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut reader = BufReader::new(&mut board);
        let mut pending = Vec::new();
        while Instant::now() < deadline {
            match read_serial_frame(&mut reader, &mut pending) {
                Ok(Some(frame)) => {
                    let Some(message) = parse_serial_frame(&frame) else {
                        continue;
                    };
                    if message.topic != "bind" {
                        continue;
                    }
                    let nonce = message.payload["serialControl"]["nonce"].as_str().unwrap();
                    match &first_nonce {
                        None => first_nonce = Some(nonce.to_owned()),
                        Some(first) if first != nonce => {
                            reader.get_mut().write_all(concat!(
                                    r#"{"topic":"hello","payload":{"runtime":"esp-p4","boardDeviceId":"pty-board"}}"#, "\n",
                                    r#"{"topic":"debug/test","payload":{}}"#, "\n"
                                ).as_bytes()).unwrap();
                            return board;
                        }
                        _ => {}
                    }
                }
                Err(error) if serial_read_recovery_delay(&error).is_some() => {}
                other => panic!("test board read failed: {}", other.is_ok()),
            }
        }
        panic!("fallback handshake did not arrive");
    });
    let mut changed = Vec::new();
    let mut probed = probe_serial_port_with(
        "test-pty",
        &[4_000_000, 9_600, 19_200],
        "desktop-1",
        Duration::from_millis(250),
        false,
        None,
        &AtomicBool::new(false),
        |_, baud| {
            assert_eq!(baud, LEGACY_USB_SERIAL_BAUD);
            let (writer, reader) = handles.take().expect("a fallback must never reopen the port");
            Ok(connection_handle::ProbeHandles::direct((writer, BufReader::new(reader))))
        },
        |_, baud| {
            // A PTY carries the real handshake bytes but has no hardware baud control.
            changed.push(baud);
            if baud == 4_000_000 {
                return Err(serialport::Error::new(
                    serialport::ErrorKind::InvalidInput,
                    "test driver does not support this rate",
                ));
            }
            Ok(())
        },
    )
    .expect("fallback hello");
    assert_eq!(changed, [4_000_000, 9_600, 19_200]);
    assert_eq!(probed.baud, 19_200);
    let _board = peer.join().unwrap();
    let frame = read_serial_frame(&mut probed.reader, &mut Vec::new())
        .unwrap()
        .unwrap();
    assert_eq!(parse_serial_frame(&frame).unwrap().topic, "debug/test");
}

#[test]
fn protocol_hello_not_port_metadata_decides_the_runtime() {
    let p4 = serde_json::json!({
        "boardDeviceId": "board-a",
        "runtime": "ESP32-P4",
    });
    let nested_p4 = serde_json::json!({
        "boardDeviceId": "board-b",
        "runtime": "future-runtime-name",
        "capabilities": {
            "appearance": { "formats": ["p4-mjpeg-v1"] },
            "transport": { "nativeProtocol": "pet-usb-native-v1" },
        },
    });
    let unknown = serde_json::json!({ "boardDeviceId": "board-a" });

    assert_eq!(runtime_from_hello_payload(&p4), "esp-p4");
    assert_eq!(runtime_from_hello_payload(&nested_p4), "esp-p4");
    assert_eq!(runtime_from_hello_payload(&unknown), "");
}

#[test]
fn linux_runtime_is_verified_from_protocol_metadata_not_adapter_metadata() {
    let explicit = serde_json::json!({
        "boardDeviceId": "linux-board-1",
        "runtime": "board-server-c",
    });
    let compatible_usb_hello = serde_json::json!({
        "boardDeviceId": "linux-board-2",
        "online": true,
        "transport": "usb",
        "ts": "2026-07-20T00:00:00Z",
        "tsMs": 1784505600000_i64,
    });
    let arbitrary_serial_json = serde_json::json!({
        "boardDeviceId": "not-enough-evidence",
        "transport": "usb",
    });

    assert_eq!(runtime_from_hello_payload(&explicit), "linux");
    assert_eq!(runtime_from_hello_payload(&compatible_usb_hello), "linux");
    assert_eq!(runtime_from_hello_payload(&arbitrary_serial_json), "");
}

#[test]
fn legacy_type_hello_is_normalized_to_a_verified_linux_runtime() {
    let message = parse_serial_message(
        r#"{"v":1,"type":"hello_ack","boardDeviceId":"linux-board-1","fw":"0.1.0"}"#,
    )
    .unwrap();

    assert_eq!(message.topic, "hello");
    assert_eq!(message.payload["runtime"], "linux");
    assert_eq!(message.payload["wireProtocol"], "pet-usb-legacy-v1");
}

#[test]
fn scan_skips_only_confirmed_prism_interfaces_and_keeps_esp_and_wch_boards() {
    let adapter = |name: &str, vid, pid, product: &str| UsbDeviceInfo {
        port_name: name.into(), vid, pid, product: product.into(),
        manufacturer: String::new(), serial_number: String::new(),
    };
    let devices = vec![
        adapter("/dev/cu.usbmodem1", 0x303a, 0x4002, "ESP_Iris Mosaico Prism"),
        adapter("/dev/cu.usbmodem3", 0x303a, 0x4002, "ESP-Iris Mosaico Prism"),
        adapter("/dev/cu.wchusbserial", 0x1a86, 0x55d4, "WCH USB serial"),
        adapter("COM5", 0x303a, 0x4002, "Espressif CDC"),
        adapter("COM6", 0x303a, 0x4002, ""),
        adapter("COM7", 0x303a, 0x1001, "ESP_Iris Mosaico Prism"),
        adapter("COM8", 0x1a86, 0x4002, "ESP_Iris Mosaico Prism"),
    ];
    assert!(excluded_serial_target(&devices, "/dev/tty.usbmodem1"));
    assert!(excluded_serial_target(&devices, "/dev/cu.usbmodem3"));
    assert!(!excluded_serial_target(&devices, "/dev/cu.wchusbserial"));
    let remaining: HashSet<_> = prioritize_usb_serial_devices(devices)
        .into_iter().map(|d| d.port_name).collect();
    assert_eq!(remaining, ["/dev/cu.wchusbserial", "COM5", "COM6", "COM7", "COM8"]
        .into_iter().map(str::to_owned).collect::<HashSet<_>>());
}

#[test]
fn windows_scan_uses_stable_adapter_priority_without_assigning_runtime() {
    let devices = vec![
        UsbDeviceInfo {
            port_name: "COM3".to_string(),
            vid: 0x1a86,
            pid: 0x7523,
            serial_number: "ch340-debug".to_string(),
            manufacturer: "wch.cn".to_string(),
            product: "USB-SERIAL CH340".to_string(),
        },
        UsbDeviceInfo {
            port_name: "COM5".to_string(),
            vid: 0x1a86,
            pid: 0x55d3,
            serial_number: "p4-ch343".to_string(),
            manufacturer: "wch.cn".to_string(),
            product: "USB-Enhanced-SERIAL CH343".to_string(),
        },
    ];

    let prioritized = prioritize_usb_serial_devices(devices);

    assert_eq!(prioritized[0].port_name, "COM5");
    assert_eq!(prioritized[1].port_name, "COM3");
}

#[test]
fn serial_open_retries_documented_windows_lock_errors() {
    assert!(serial_open_error_is_transient("Access is denied"));
    assert!(serial_open_error_is_transient("拒绝访问。"));
    assert!(serial_open_error_is_transient(
        "Unable to acquire exclusive lock"
    ));
    assert!(!serial_open_error_is_transient(
        "The device is not connected"
    ));
}

#[test]
fn checked_asset_chunk_waits_for_matching_board_ack() {
    let manager = UsbSerialManager::new();
    {
        let mut conn = manager.connection.lock().unwrap();
        *conn = Some(UsbConnection {
            connection_id: 1,
            port_name: "COM5".to_string(),
            baud_rate: P4_USB_UART_BAUD,
            writer: Box::new(Vec::<u8>::new()),
            board_device_id: "p4-test".into(),
            runtime: String::new(),
            device_model: String::new(),
            firmware: String::new(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 0,
            wire_protocol: String::new(),
            capabilities: serde_json::Value::Null,
            connected: true,
            cancel_reader: Arc::new(AtomicBool::new(false)),
            capture_active: Arc::new(AtomicBool::new(false)),
        });
    }
    {
        let _lease = manager.inbound_owner.lock().unwrap();
        manager.inbound_owner.publish(1);
    }
    let waiters = Arc::clone(&manager.asset_ack_waiters);
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        resolve_asset_ack(
            &waiters,
            "asset/ack",
            &serde_json::json!({
                "transferId": "chunk-test",
                "phase": "chunk",
                "path": "p4/families/idle.default.h264",
                "ok": true,
            }),
        );
    });

    let started = std::time::Instant::now();
    manager
        .with_appearance_attempt("p4-test", || {
            manager.send_asset_chunk_checked(
                "chunk-test",
                "p4/families/idle.default.h264",
                "aGVsbG8=",
                5,
                0,
            )
        })
        .unwrap();

    assert!(started.elapsed() >= Duration::from_millis(40));
}

#[test]
fn raw_asset_chunk_writes_json_header_then_unencoded_bytes() {
    let manager = UsbSerialManager::new();
    let recorded = Arc::new(Mutex::new(PacedWriterState::default()));
    {
        let mut conn = manager.connection.lock().unwrap();
        *conn = Some(UsbConnection {
            connection_id: 1,
            port_name: "COM15".to_string(),
            baud_rate: P4_USB_UART_BAUD,
            writer: Box::new(PacedWriter(Arc::clone(&recorded))),
            board_device_id: "p4-test".to_string(),
            runtime: "esp-p4".to_string(),
            device_model: "ESP32-P4".to_string(),
            firmware: "0.7.11-p4".to_string(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 0,
            wire_protocol: "pet-usb-jsonl-v3".to_string(),
            capabilities: serde_json::Value::Null,
            connected: true,
            cancel_reader: Arc::new(AtomicBool::new(false)),
            capture_active: Arc::new(AtomicBool::new(false)),
        });
    }
    {
        let _lease = manager.inbound_owner.lock().unwrap();
        manager.inbound_owner.publish(1);
    }
    let waiters = Arc::clone(&manager.asset_ack_waiters);
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(20));
        resolve_asset_ack(
            &waiters,
            "asset/ack",
            &serde_json::json!({
                "transferId": "raw-test",
                "phase": "raw-chunk",
                "path": "p4/families/idle.default.h264",
                "index": "7",
                "ok": true,
            }),
        );
    });

    let mut chunk = vec![0u8; P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE];
    for (index, byte) in chunk.iter_mut().enumerate() {
        *byte = (index % 251) as u8;
    }
    manager
        .with_appearance_attempt("p4-test", || {
            manager.send_asset_raw_chunk_checked(
                "raw-test",
                "p4/families/idle.default.h264",
                &chunk,
                7,
            )
        })
        .unwrap();

    let recorded = recorded.lock().unwrap();
    assert!(recorded.writes.len() >= 2);
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    {
        let mut header_complete = false;
        for write in &recorded.writes {
            let slice_limit = if header_complete {
                P4_CH343_RAW_WRITE_SLICE_BYTES
            } else {
                P4_CH343_SERIAL_WRITE_SLICE_BYTES
            };
            assert!(write.len() <= slice_limit);
            if !header_complete && write.contains(&b'\n') {
                header_complete = true;
            }
        }
        assert!(header_complete);
    }
    #[cfg(target_os = "macos")]
    assert_eq!(recorded.flushes, 0);
    #[cfg(any(windows, target_os = "linux"))]
    {
        assert!(recorded.writes.len() > 2);
        assert_eq!(recorded.flushes, 2);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        assert_eq!(recorded.writes.len(), 2);
        assert_eq!(recorded.flushes, 2);
    }
    let bytes = recorded.writes.concat();
    let header_end = bytes
        .iter()
        .position(|byte| *byte == b'\n')
        .expect("raw chunk header terminator");
    let header: serde_json::Value =
        serde_json::from_slice(&bytes[..header_end]).expect("raw chunk JSON header");

    assert_eq!(header["topic"], "asset/raw-chunk");
    assert_eq!(header["payload"]["transferId"], "raw-test");
    assert_eq!(header["payload"]["path"], "p4/families/idle.default.h264");
    assert_eq!(header["payload"]["size"], chunk.len());
    assert_eq!(header["payload"]["index"], "7");
    assert_eq!(header["payload"]["checksum"], asset_checksum_hex(&chunk));
    assert!(header["payload"].get("data").is_none());
    assert_eq!(&bytes[(header_end + 1)..], chunk.as_slice());
}

// Raw unknown-result behavior is covered by lifecycle_safety_tests using
// the actual header/body sender; no padding-recovery API remains.

#[test]
fn asset_chunk_ack_requires_the_current_index_when_firmware_provides_one() {
    let manager = UsbSerialManager::new();
    let receiver = manager
        .register_asset_ack_waiter(
            "indexed-asset-test",
            "raw-chunk",
            Some("p4/families/working.typing.h264"),
            Some(2),
        )
        .unwrap();
    let waiters = Arc::clone(&manager.asset_ack_waiters);

    resolve_asset_ack(
        &waiters,
        "asset/ack",
        &serde_json::json!({
            "transferId": "indexed-asset-test",
            "phase": "raw-chunk",
            "path": "p4/families/working.typing.h264",
            "index": "1",
            "ok": true,
        }),
    );
    assert!(matches!(
        receiver.try_recv(),
        Err(mpsc::TryRecvError::Empty)
    ));

    resolve_asset_ack(
        &waiters,
        "asset/ack",
        &serde_json::json!({
            "transferId": "indexed-asset-test",
            "phase": "raw-chunk",
            "path": "p4/families/working.typing.h264",
            "index": "2",
            "ok": true,
        }),
    );
    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(50)).unwrap()["index"],
        "2"
    );
}

#[test]
fn hello_payload_records_p4_runtime_capabilities() {
    let mut conn = UsbConnection {
        connection_id: 1,
        port_name: "COM15".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(Vec::<u8>::new()),
        board_device_id: String::new(),
        runtime: String::new(),
        device_model: String::new(),
        firmware: String::new(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: String::new(),
        capabilities: serde_json::Value::Null,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    };
    let payload = serde_json::json!({
        "boardDeviceId": "p4-devkit-001",
        "runtime": "esp-p4",
        "deviceModel": "ESP32-P4 + ESP32-C6",
        "fw": "0.1.0-p4",
        "buildId": "0.1.0-p4+abc123-dirty",
        "gitSha": "abc123",
        "buildDirty": true,
        "protocolSchema": 4,
        "wireProtocol": "pet-usb-jsonl-v2",
        "capabilities": {
            "usbOnly": true,
            "display": {"width": 640, "height": 480},
            "assetFormats": ["p4-mjpeg-v1"]
        }
    });

    apply_hello_payload_to_connection(&mut conn, &payload);

    assert_eq!(conn.board_device_id, "p4-devkit-001");
    assert_eq!(conn.runtime, "esp-p4");
    assert_eq!(conn.device_model, "ESP32-P4 + ESP32-C6");
    assert_eq!(conn.firmware, "0.1.0-p4");
    assert_eq!(conn.build_id, "0.1.0-p4+abc123-dirty");
    assert_eq!(conn.git_sha, "abc123");
    assert!(conn.build_dirty);
    assert_eq!(conn.protocol_schema, 4);
    assert_eq!(conn.wire_protocol, "pet-usb-jsonl-v2");
    assert_eq!(conn.capabilities["usbOnly"], true);
    assert_eq!(conn.capabilities["display"]["width"], 640);
}

#[test]
fn partial_hello_preserves_display_metadata_but_invalidates_capability_identity() {
    let mut conn = UsbConnection {
        connection_id: 1,
        port_name: "COM3".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(Vec::<u8>::new()),
        board_device_id: "old-board".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4".to_string(),
        firmware: "0.5.0-p4".to_string(),
        build_id: "0.5.0-p4+old".to_string(),
        git_sha: "old".to_string(),
        build_dirty: false,
        protocol_schema: 3,
        wire_protocol: "pet-usb-jsonl-v2".to_string(),
        capabilities: serde_json::json!({ "usbOnly": true }),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    };

    // First establish a complete HELLO; later partial HELLOs cannot inherit
    // the old boot's capability/nonce/identity proof, even on the same port.
    apply_hello_payload_to_connection(
        &mut conn,
        &serde_json::json!({
            "boardDeviceId":"old-board", "runtime":"esp-p4", "firmware":"0.5.0-p4",
            "capabilities":{"usbOnly":true,"debugBootId":"0123456789abcdef"}
        }),
    );
    assert_eq!(conn.capabilities["usbOnly"], true);
    apply_hello_payload_to_connection(
        &mut conn,
        &serde_json::json!({ "boardDeviceId": "new-board" }),
    );

    assert_eq!(conn.board_device_id, "new-board");
    assert_eq!(conn.runtime, "esp-p4");
    assert_eq!(conn.device_model, "ESP32-P4");
    assert_eq!(conn.firmware, "0.5.0-p4");
    assert_eq!(conn.build_id, "0.5.0-p4+old");
    assert_eq!(conn.git_sha, "old");
    assert!(!conn.build_dirty);
    assert_eq!(conn.protocol_schema, 3);
    assert_eq!(conn.wire_protocol, "pet-usb-jsonl-v2");
    assert!(conn.capabilities.is_null());
    apply_hello_payload_to_connection(
        &mut conn,
        &serde_json::json!({
            "boardDeviceId":"new-board", "runtime":"esp-p4", "firmware":"0.6.0-p4",
            "capabilities":{"usbOnly":false,"debugBootId":"1123456789abcdef"}
        }),
    );
    assert_eq!(conn.firmware, "0.6.0-p4");
    assert_eq!(conn.capabilities["debugBootId"], "1123456789abcdef");
    apply_hello_payload_to_connection(&mut conn, &serde_json::json!({"boardDeviceId":"new-board"}));
    assert!(
        conn.capabilities.is_null(),
        "same-board partial HELLO is not a capability patch"
    );
}

#[test]
fn native_full_pack_preflight_rejects_raw_video_but_allows_spiffs_metadata() {
    let manifest = AppearanceAssetEntry {
        family_name: "manifest".to_string(),
        kind: "p4-manifest",
        source_path: PathBuf::from("manifest.json"),
        device_path: "p4/manifest.json".to_string(),
    };
    assert!(ensure_p4_native_full_pack_supported(&[manifest.clone()]).is_ok());

    let video = AppearanceAssetEntry {
        family_name: "idle.default".to_string(),
        kind: "p4-h264",
        source_path: PathBuf::from("idle.default.h264"),
        device_path: "p4/families/idle.default.h264".to_string(),
    };
    let error = ensure_p4_native_full_pack_supported(&[manifest, video]).unwrap_err();
    assert!(error.contains("不能完整写入"));
    assert!(error.contains("USB-UART"));
}

#[test]
fn p4_manifest_maps_ok_families_to_h264_streams() {
    let specs = vec![P4FrameSpec {
        family_name: "idle.default".to_string(),
        device_path: "p4/families/idle.default.h264".to_string(),
        frames: 2,
        stream_bytes: 6912,
        fps: 2,
        frame_duration_ms: 480,
        duration_ms: 960,
        audio_device_path: Some("p4/audio/idle.default.wav".to_string()),
    }];

    let manifest = build_p4_h264_manifest(&specs, 640, 480, 10, "test-pack");

    assert_eq!(manifest["format"], "p4-h264-v1");
    assert_eq!(manifest["packId"], "test-pack");
    assert_eq!(manifest["codec"], "h264");
    assert_eq!(manifest["container"], "annex-b");
    assert_eq!(manifest["width"], 640);
    assert_eq!(manifest["height"], 480);
    assert_eq!(manifest["fps"], 10);
    assert_eq!(manifest["families"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["families"][0]["family"], "idle.default");
    assert_eq!(manifest["families"][0]["frames"], 2);
    assert_eq!(manifest["families"][0]["fps"], 2);
    assert_eq!(manifest["families"][0]["frameDurationMs"], 480);
    assert_eq!(manifest["families"][0]["durationMs"], 960);
    assert_eq!(manifest["families"][0]["streamBytes"], 6912);
    assert_eq!(
        manifest["families"][0]["path"],
        "p4/families/idle.default.h264"
    );
    assert_eq!(
        manifest["families"][0]["audioPath"],
        "p4/audio/idle.default.wav"
    );
}

#[test]
fn p4_capacity_key_tracks_video_custom_audio_and_encoder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let tool = root.join("encoder");
    std::fs::write(&tool, b"v1").unwrap();
    std::fs::write(root.join("idle.mp4"), b"clip").unwrap();
    let mut families = vec![serde_json::json!({"family":"idle","ok":true,"audioPath":"cue.wav"})];
    let key = |items: &[serde_json::Value]| {
        p4_capacity_key(tool.to_str().unwrap(), items, root, root).unwrap()
    };
    let silent = key(&families);
    std::fs::write(root.join("cue.wav"), b"user audio").unwrap();
    let with_audio = key(&families);
    assert_ne!(silent, with_audio);
    families[0]["audioSource"] = serde_json::json!("default");
    assert_eq!(key(&families), silent);
    std::fs::write(root.join("idle.mp4"), b"other clip").unwrap();
    let changed = key(&families);
    assert_ne!(changed, silent);
    std::fs::write(&tool, b"v2").unwrap();
    assert_ne!(key(&families), changed);
}

#[test]
fn p4_family_file_stem_replaces_path_unsafe_chars() {
    assert_eq!(
        p4_safe_family_file_stem("working/../../bad name"),
        "working_.._.._bad_name"
    );
}

#[test]
fn p4_ffmpeg_args_use_only_platform_h264_encoders() {
    for encoder in [
        crate::codex_import::PlatformH264Encoder::VideoToolbox,
        crate::codex_import::PlatformH264Encoder::MediaFoundation,
        crate::codex_import::PlatformH264Encoder::SystemX264,
    ] {
        let args = build_p4_h264_ffmpeg_args(
            Path::new("input.mp4"),
            Path::new("out.h264"),
            P4_APPEARANCE_WIDTH,
            P4_APPEARANCE_HEIGHT,
            f64::from(P4_APPEARANCE_FPS),
            P4_APPEARANCE_MAX_FRAMES,
            encoder,
        );
        let joined = args.join(" ");

        assert!(joined.contains("-map 0:v:0"));
        assert!(joined.contains("fps=15"));
        assert!(joined.contains("scale=640:480:force_original_aspect_ratio=decrease"));
        assert!(joined.contains("pad=640:480:(ow-iw)/2:(oh-ih)/2:black"));
        assert!(joined.contains("-frames:v 225"));
        assert!(joined.contains(&format!("-c:v {}", encoder.codec_name())));
        // Assert the external encoder contract, not the value returned by
        // the implementation under test (which hid the Windows regression).
        match encoder {
            crate::codex_import::PlatformH264Encoder::SystemX264 => {
                assert!(args.windows(2).any(|p| p == ["-profile:v", "baseline"]));
                assert!(args
                    .windows(2)
                    .any(|p| p == ["-x264-params", "aud=1:slices=1:repeat-headers=1"]));
            }
            crate::codex_import::PlatformH264Encoder::MediaFoundation => {
                assert!(args.windows(2).any(|pair| pair == ["-profile:v", "66"]));
                assert!(args.windows(2).any(|pair| pair == ["-level:v", "30"]));
                assert!(args.windows(2).any(|pair| pair == ["-slices", "1"]));
                assert!(!args.iter().any(|arg| arg == "h264_metadata=aud=insert"));
                assert!(!args.iter().any(|arg| arg == "baseline"));
            }
            crate::codex_import::PlatformH264Encoder::VideoToolbox => {
                assert!(args
                    .windows(2)
                    .any(|pair| pair == ["-profile:v", "constrained_baseline"]));
                assert!(args.windows(2).any(|pair| pair == ["-level:v", "3.0"]));
                assert!(args
                    .windows(2)
                    .any(|pair| pair == ["-bsf:v", "h264_metadata=aud=insert"]));
                assert!(!args.iter().any(|arg| arg == "-slices"));
            }
        }
        assert!(joined.contains("-pix_fmt nv12"));
        assert_eq!(
            joined.contains("libx264"),
            encoder == crate::codex_import::PlatformH264Encoder::SystemX264
        );
        assert!(!joined.contains("libopenh264"));
        assert!(!joined.contains("-crf"));
        assert!(joined.contains("-f h264"));
    }
}

#[test]
#[ignore = "requires PET_MANAGER_FFMPEG_SMOKE_INPUT and a host LGPL FFmpeg runtime"]
fn p4_platform_h264_encoder_validates_and_decodes_a_real_clip() {
    let ffmpeg = std::env::var("PET_MANAGER_FFMPEG_SMOKE_BIN")
        .expect("PET_MANAGER_FFMPEG_SMOKE_BIN is required");
    let input = PathBuf::from(
        std::env::var("PET_MANAGER_FFMPEG_SMOKE_INPUT")
            .expect("PET_MANAGER_FFMPEG_SMOKE_INPUT is required"),
    );
    let temp = tempfile::tempdir().expect("create smoke output directory");
    let output = temp.path().join("platform.h264");
    let exported = export_p4_h264_stream(
        &ffmpeg,
        &input,
        &output,
        P4_CUSTOM_READY_PROFILE,
        P4_APPEARANCE_HEIGHT,
    )
    .expect("platform H.264 output must survive P4 structural and decode validation");
    assert!(exported.frames > 0);
    assert!(exported.stream_bytes > 0);
}

#[test]
fn p4_compact_widescreen_keeps_original_scale_and_checks_content_height() {
    for dimensions in ["640x360", "640x368"] {
        assert!(p4_widescreen_probe_matches(
            format!("#dimensions 0: {dimensions}").as_bytes()
        ));
    }
    for dimensions in ["640x369", "480x480", "270x480", "640x0", "640x", ""] {
        assert!(!p4_widescreen_probe_matches(
            format!("#dimensions 0: {dimensions}").as_bytes()
        ));
    }
    let args = build_p4_h264_ffmpeg_args(
        Path::new("clip.mp4"),
        Path::new("clip.h264"),
        P4_APPEARANCE_WIDTH,
        P4_WIDE_CODED_HEIGHT,
        24.0,
        320,
        crate::codex_import::PlatformH264Encoder::VideoToolbox,
    );
    assert!(args.iter().any(|arg| arg.contains(
        "scale=640:480:force_original_aspect_ratio=decrease,pad=640:368:(ow-iw)/2:(oh-ih)/2:black"
    )));
}

#[test]
fn p4_duration_container_fallback_is_available_when_packet_timing_is_missing() {
    let stderr = b"Input #0\n  Duration: 00:00:15.13, start: 0.000000, bitrate: 269 kb/s\n";
    assert_eq!(ffmpeg_container_duration_ms(stderr), Some(15_130));
    assert_eq!(ffmpeg_container_duration_ms(b"Duration: N/A"), None);
}

#[test]
fn p4_long_clips_sample_the_full_timeline_without_growing_the_pack() {
    let builtin = P4_LEGACY_READY_PROFILE;
    assert_eq!(
        p4_sampling_fps(builtin, 1_000),
        f64::from(P4_APPEARANCE_FPS)
    );
    let full_speed_sampling_fps = p4_sampling_fps(builtin, 15_000);
    assert_eq!(full_speed_sampling_fps, f64::from(P4_APPEARANCE_FPS));
    let capped_sampling_fps = p4_sampling_fps(builtin, 20_000);
    assert!((capped_sampling_fps - 11.25).abs() < 0.000_001);

    let exported = p4_exported_stream(builtin, 15_000, 225, 750_000).unwrap();
    assert_eq!(exported.frames, P4_APPEARANCE_MAX_FRAMES);
    assert_eq!(exported.stream_bytes, 750_000);
    assert_eq!(exported.fps, 15);
    assert_eq!(exported.frame_duration_ms, 67);
    assert_eq!(exported.duration_ms, 15_000);
}

#[test]
fn custom_appearances_sample_at_24_fps_within_the_firmware_frame_catalog() {
    let custom = P4_CUSTOM_READY_PROFILE;
    assert_eq!(custom.id(), "v12-640x480-24fps-320f-h264-crf27");
    // Provider clips are 24 fps and 5 s: sampled 1:1, 121 frames, no duplicate frames.
    assert_eq!(p4_sampling_fps(custom, 5_040), 24.0);
    // The 15 s ceiling still fits 320 frames at 21.3 fps; longer clips lower the rate.
    assert!((p4_sampling_fps(custom, 15_000) - 320.0 / 15.0).abs() < 1e-9);
    assert!((p4_sampling_fps(custom, 20_000) - 16.0).abs() < 1e-9);
    // The 15 fps fallback rung never samples above its own ceiling.
    assert_eq!(p4_sampling_fps(P4_LEGACY_READY_PROFILE, 5_040), 15.0);
    // Custom packs remain compatible with the previous 320-frame catalog.
    assert!(custom.max_frames <= 320);

    let exported = p4_exported_stream(custom, 5_040, 121, 600_000).unwrap();
    assert_eq!(exported.fps, 24);
    assert_eq!(exported.frame_duration_ms, 42);
    assert_eq!(exported.duration_ms, 5_040);
}

#[test]
fn profile_follows_the_appearance_directory_and_selects_the_factory_pack() {
    for name in ["builtin-terrier", "terrier-clips"] {
        let dir = Path::new("data").join("custom-appearances").join(name);
        assert_eq!(
            P4ReadyProfile::for_appearance_dir(&dir),
            P4_BUILTIN_READY_PROFILE
        );
        assert_eq!(
            P4ReadyProfile::for_appearance_dir(&dir).id(),
            "v11-640x480-24fps-384f-h264-crf28"
        );
    }
    let custom = Path::new("data")
        .join("custom-appearances")
        .join("04d21795");
    assert_eq!(
        P4ReadyProfile::for_appearance_dir(&custom),
        P4_CUSTOM_READY_PROFILE
    );
    let temp = tempfile::tempdir().unwrap();
    let legacy = p4_ready_profile_root(temp.path(), P4_LEGACY_READY_PROFILE);
    std::fs::create_dir_all(&legacy).unwrap();
    let current = p4_ready_profile_root(temp.path(), P4_CUSTOM_READY_PROFILE);
    assert_eq!(
        p4_existing_ready_profile(temp.path()),
        (current.clone(), P4_CUSTOM_READY_PROFILE)
    );
    let builtin = temp.path().join("builtin-terrier");
    let factory = p4_ready_profile_root(&builtin, P4_LEGACY_READY_PROFILE);
    std::fs::create_dir_all(&factory).unwrap();
    assert_eq!(p4_existing_ready_profile(&builtin), (factory, P4_LEGACY_READY_PROFILE));
    std::fs::create_dir(&current).unwrap();
    assert_eq!(
        p4_existing_ready_profile(temp.path()),
        (current, P4_CUSTOM_READY_PROFILE)
    );
}

#[test]
fn manifests_accept_the_encoding_rate_and_custom_fallback() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("p4-ready").join("probe");
    std::fs::create_dir_all(root.join("p4")).unwrap();
    let manifest = |fps: u32| {
        serde_json::json!({
            "format": "p4-h264-v1", "codec": "h264", "container": "annex-b",
            "width": 640, "height": 480, "fps": fps, "families": [],
        })
    };
    for (profile, good, bad) in [
        (P4_CUSTOM_READY_PROFILE, 24u32, 30u32),
        (P4_LEGACY_READY_PROFILE, 15, 24),
    ] {
        std::fs::write(root.join("p4/manifest.json"), manifest(good).to_string()).unwrap();
        assert!(p4_ready_manifest(&root, profile).is_ok());
        std::fs::write(root.join("p4/manifest.json"), manifest(bad).to_string()).unwrap();
        assert!(p4_ready_manifest(&root, profile).is_err());
    }
    std::fs::write(root.join("p4/manifest.json"), manifest(15).to_string()).unwrap();
    assert!(p4_ready_manifest(&root, P4_CUSTOM_READY_PROFILE).is_ok());
}

#[test]
fn oversized_custom_packs_are_detected_before_device_transfer() {
    let tmp = tempfile::tempdir().unwrap();
    let build = |name: &str, stream_len: usize, clips: usize| {
        let root = tmp.path().join(name);
        let families: Vec<_> = (0..clips)
            .map(|i| serde_json::json!({"family": format!("f{i}"), "ok": true}))
            .collect();
        let appearance = tmp.path().join(format!("src-{name}"));
        let data = tmp.path().join(format!("data-{name}"));
        std::fs::create_dir_all(&appearance).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        for i in 0..clips {
            std::fs::write(appearance.join(format!("f{i}.mp4")), format!("source-{i}")).unwrap();
        }
        let assets = stage_p4_appearance_pack_with_exporter(
            P4_CUSTOM_READY_PROFILE,
            P4_APPEARANCE_HEIGHT,
            &families,
            &appearance,
            &data,
            &root,
            |_, output| {
                std::fs::write(output, vec![7u8; stream_len]).unwrap();
                Ok(P4ExportedStream {
                    frames: 120,
                    stream_bytes: stream_len as u32,
                    fps: 24,
                    frame_duration_ms: 42,
                    duration_ms: 5_040,
                })
            },
        )
        .unwrap();
        assets
    };
    // 11 x 700 KB = 7.3 MiB: fits. 11 x 800 KB = 8.4 MiB: over the 8 MiB budget.
    assert!(p4_pack_fits_device_slot(&build("small", 700_000, 11)).unwrap());
    assert!(!p4_pack_fits_device_slot(&build("big", 800_000, 11)).unwrap());
    // One clip above the firmware's 2 MiB cache slot is rejected on its own.
    assert!(!p4_pack_fits_device_slot(&build("clip", 2 * 1024 * 1024 + 1, 1)).unwrap());
}

#[test]
fn bundled_terrier_p4_ready_pack_matches_desktop_profile() {
    let appearance_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("public")
        .join("terrier-clips");
    let prepared = inspect_prepared_p4_appearance(&appearance_dir).unwrap();
    assert_eq!(prepared.profile, "v11-640x480-24fps-384f-h264-crf28");
    assert_eq!(prepared.pack_id.len(), 64);
    assert_eq!(prepared.file_count, 17);
    assert!(prepared_p4_requires_system_cues(&appearance_dir).unwrap());
    assert!(load_prepared_p4_appearance_pack(&appearance_dir)
        .unwrap()
        .iter()
        .all(|a| a.kind != "p4-audio"));
    assert!(prepared.byte_count > 5_000_000);
}

#[test]
fn shared_ready_media_is_read_once_but_every_family_still_has_to_match() {
    let root = tempfile::tempdir().unwrap();
    let staging = root.path();
    std::fs::create_dir_all(staging.join("p4")).unwrap();
    let bundled = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../public/terrier-clips");
    let profile = P4_BUILTIN_READY_PROFILE;
    let source = p4_ready_profile_root(&bundled, profile);
    let manifest = p4_ready_manifest(&source, profile).unwrap();
    let family = &manifest["families"][0];
    std::fs::copy(
        source.join(family["path"].as_str().unwrap()),
        staging.join("p4/video.h264"),
    )
    .unwrap();
    let wav = p4_test_wav();
    std::fs::write(staging.join("p4/audio.wav"), &wav).unwrap();
    let first = P4FrameSpec {
        family_name: "first".into(),
        device_path: "p4/video.h264".into(),
        frames: family["frames"].as_u64().unwrap() as u32,
        stream_bytes: family["streamBytes"].as_u64().unwrap() as u32,
        fps: family["fps"].as_u64().unwrap() as u32,
        frame_duration_ms: family["frameDurationMs"].as_u64().unwrap() as u32,
        duration_ms: family["durationMs"].as_u64().unwrap() as u32,
        audio_device_path: Some("p4/audio.wav".into()),
    };
    let second = P4FrameSpec {
        family_name: "second".into(),
        ..first.clone()
    };
    let specs = [first, second];
    let generated = collect_p4_asset_pack(
        staging,
        &specs,
        640,
        manifest["height"].as_u64().unwrap() as u32,
        profile.fps,
    )
    .unwrap();
    let mut reads = Vec::new();
    let (assets, summary) = inspect_p4_payloads(staging, profile, |path| {
        reads.push(path.file_name().unwrap().to_str().unwrap().to_owned());
        std::fs::read(path)
    })
    .unwrap();
    assert_eq!(reads, ["audio.wav", "video.h264"]);
    assert_eq!(summary.pack_id, p4_pack_id_from_assets(&generated).unwrap());
    assert_eq!(summary.file_count, 3);
    assert_eq!(assets[1].device_path, "p4/video.h264");
    let mut changed = wav.clone();
    changed[44] ^= 1;
    std::fs::write(staging.join("p4/audio.wav"), &changed).unwrap();
    assert!(load_p4_pack_from_profile_root(staging, profile)
        .unwrap_err()
        .contains("checksum mismatch"));
    changed[22] = 2;
    std::fs::write(staging.join("p4/audio.wav"), changed).unwrap();
    assert!(load_p4_pack_from_profile_root(staging, profile).is_err());
    std::fs::write(staging.join("p4/audio.wav"), wav).unwrap();
    assert!(load_p4_pack_from_profile_root(staging, profile).is_ok());
    let mut conflicting = p4_ready_manifest(staging, profile).unwrap();
    conflicting["families"][1]["streamBytes"] = serde_json::json!(1);
    std::fs::write(staging.join("p4/manifest.json"), conflicting.to_string()).unwrap();
    assert!(load_p4_pack_from_profile_root(staging, profile)
        .unwrap_err()
        .contains("conflicting metadata"));
}

#[test]
fn p4_h264_accepts_native_baseline_sps_and_rejects_unsupported_profiles() {
    let baseline = vec![
        0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1e, 0xda, 0x02, 0x80, 0xbf, 0xe5, 0x84, 0, 0, 3, 0, 4, 0,
        0, 3, 0, 0x7a, 0x3c, 0x58, 0xba, 0x80, 0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80, 0, 0, 0, 1,
        0x09, 0xf0, 0, 0, 0, 1, 0x65, 0x88, 0x84,
    ];
    // 40 x 23 macroblocks, cropped by eight bottom rows.
    let parsed = parse_p4_h264_stream(&baseline, 640, 360).unwrap();
    assert_eq!(parsed.frames, 1);
    assert!(parse_p4_h264_stream(&baseline, 640, 368).is_err());
    let mut high_profile = baseline.clone();
    high_profile[5] = 100;
    assert!(parse_p4_h264_stream(&high_profile, 640, 360)
        .unwrap_err()
        .contains("Baseline profile"));
    let mut multi_slice = baseline;
    multi_slice.extend_from_slice(&[0, 0, 0, 1, 0x65, 0x88, 0x84]);
    assert!(parse_p4_h264_stream(&multi_slice, 640, 360)
        .unwrap_err()
        .contains("exactly one slice"));
}

#[test]
fn p4_audio_cue_requires_board_pcm_format() {
    assert!(validate_p4_audio_wav(&p4_test_wav()).is_ok());
    let mut stereo = p4_test_wav();
    stereo[22..24].copy_from_slice(&2u16.to_le_bytes());
    assert!(validate_p4_audio_wav(&stereo).is_err());
}

#[test]
fn p4_audio_ffmpeg_args_normalize_legacy_cues() {
    let args = build_p4_audio_ffmpeg_args(
        Path::new("legacy-48k-stereo.wav"),
        Path::new("p4-16k-mono.wav"),
    );
    let joined = args.join(" ");

    assert!(joined.contains("-map 0:a:0"));
    assert!(joined.contains("-vn"));
    assert!(joined.contains("-ac 1"));
    assert!(joined.contains("-ar 16000"));
    assert!(joined.contains("-c:a pcm_s16le"));
    assert!(joined.contains("-f wav"));
}

#[test]
fn p4_asset_chunk_size_fits_firmware_json_line_buffer() {
    let encoded_len = P4_APPEARANCE_ASSET_CHUNK_SIZE.div_ceil(3) * 4;

    assert_eq!(P4_APPEARANCE_ASSET_CHUNK_SIZE % 3, 0);
    assert!(
        encoded_len + 1024 < 32 * 1024,
        "P4 CDC JSON line buffer is 32KB; keep encoded asset chunks below it"
    );
    #[cfg(windows)]
    assert_eq!(usb_uart_wire_bytes_per_sec(P4_USB_UART_BAUD), 200_000);
    #[cfg(not(windows))]
    assert_eq!(usb_uart_wire_bytes_per_sec(P4_USB_UART_BAUD), 400_000);
    assert!(p4_appearance_asset_chunk_wire_time(encoded_len) < Duration::from_millis(150));
    #[cfg(windows)]
    {
        assert_eq!(P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE, 2_048);
        assert_eq!(P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE, 65_536);
    }
    #[cfg(not(windows))]
    {
        assert_eq!(P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE, 8_192);
        assert_eq!(P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE, 8_192);
    }
    assert!(
        Duration::from_millis(
            (P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE as u64 * 1000)
                .div_ceil(usb_uart_wire_bytes_per_sec(P4_USB_UART_BAUD))
        ) < Duration::from_millis(350)
    );
}

#[test]
fn p4_fast_raw_grouping_requires_current_link_and_complete_admission() {
    let mut link = disconnected_usb_status();
    link.connected = true;
    link.transport = "usb".into();
    link.baud_rate = P4_UNIFIED_UART_BAUD;
    link.capabilities = serde_json::json!({"transport":{
        "rawAssetChunks":true, "rawAssetReadyAck":true, "rawAssetFastControl":true,
        "rawAssetChunkBytes":65536,
    }});
    let ordinary = P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE;
    let fast = if cfg!(target_os = "macos") {
        16 * 1024
    } else {
        ordinary
    };
    assert_eq!(p4_raw_chunk_size_for_link(&link), fast);
    for field in ["rawAssetReadyAck", "rawAssetChunks", "rawAssetFastControl"] {
        for value in [
            serde_json::Value::Null,
            serde_json::json!(false),
            serde_json::json!("true"),
        ] {
            let mut old = link.clone();
            old.capabilities["transport"][field] = value;
            assert_eq!(p4_raw_chunk_size_for_link(&old), ordinary);
        }
    }
    let mut low = link.clone();
    low.capabilities["transport"]["rawAssetChunkBytes"] = serde_json::json!(8192);
    assert_eq!(p4_raw_chunk_size_for_link(&low), 8192);
    let mut low = link.clone();
    low.baud_rate = P4_COMPAT_UART_BAUD;
    assert_eq!(p4_raw_chunk_size_for_link(&low), ordinary);
    link.board_wedged = true;
    assert_eq!(p4_raw_chunk_size_for_link(&link), ordinary);
}

#[test]
fn p4_raw_chunk_policy_uses_platform_limit_and_safe_integrity_fallback() {
    assert_eq!(
        p4_raw_asset_chunk_size_for_limit(Some(4 * 1024)),
        P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE
            .min(4 * 1024)
            .max(P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE)
    );
    assert_eq!(
        p4_raw_asset_chunk_size_for_limit(Some(8 * 1024)),
        P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE.min(8 * 1024)
    );
    assert_eq!(
        p4_raw_asset_chunk_size_for_limit(Some(64 * 1024)),
        P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE
    );
    assert!(should_downgrade_p4_raw_chunk_size(
        "raw chunk checksum mismatch expected=aa actual=bb"
    ));
    assert!(should_downgrade_p4_raw_chunk_size(
        "timed out waiting for raw P4 asset chunk: transferId=test"
    ));
    assert!(!should_downgrade_p4_raw_chunk_size(
        "raw appearance partition write failed"
    ));
}

#[test]
fn p4_asset_pack_includes_manifest_and_h264_streams() {
    let tmp = tempfile::tempdir().unwrap();
    let staging = tmp.path().join("p4-stage");
    std::fs::create_dir_all(staging.join("p4/families")).unwrap();
    let frame_file = staging.join("p4/families/idle.default.h264");
    std::fs::write(&frame_file, b"fake-h264").unwrap();

    let specs = vec![P4FrameSpec {
        family_name: "idle.default".to_string(),
        device_path: "p4/families/idle.default.h264".to_string(),
        frames: 2,
        stream_bytes: 9,
        fps: 4,
        frame_duration_ms: 250,
        duration_ms: 500,
        audio_device_path: None,
    }];

    let assets = collect_p4_asset_pack(&staging, &specs, 640, 480, 10).unwrap();

    assert_eq!(assets.len(), 2);
    assert_eq!(assets[0].kind, "p4-manifest");
    assert_eq!(assets[0].device_path, "p4/manifest.json");
    assert!(assets[0].source_path.exists());
    assert_eq!(assets[1].kind, "p4-h264");
    assert_eq!(assets[1].family_name, "idle.default");
    assert_eq!(assets[1].device_path, "p4/families/idle.default.h264");

    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&assets[0].source_path).unwrap()).unwrap();
    assert_eq!(manifest["format"], "p4-h264-v1");
    assert_eq!(manifest["packId"].as_str().unwrap().len(), 64);
    assert_eq!(
        manifest["packId"].as_str().unwrap(),
        p4_pack_id_from_assets(&assets).unwrap()
    );
    assert_eq!(manifest["families"][0]["frames"], 2);
}

#[test]
fn p4_pack_id_is_stable_and_changes_with_payload_bytes() {
    let tmp = tempfile::tempdir().unwrap();
    let first_path = tmp.path().join("first.h264");
    let second_path = tmp.path().join("second.wav");
    std::fs::write(&first_path, b"first").unwrap();
    std::fs::write(&second_path, b"second").unwrap();
    let assets = vec![
        AppearanceAssetEntry {
            family_name: "audio".to_string(),
            kind: "p4-audio",
            source_path: second_path.clone(),
            device_path: "p4/audio/done.wav".to_string(),
        },
        AppearanceAssetEntry {
            family_name: "video".to_string(),
            kind: "p4-h264",
            source_path: first_path.clone(),
            device_path: "p4/families/idle.h264".to_string(),
        },
    ];
    let first = compute_p4_pack_id(&assets, b"manifest-a").unwrap();
    let reversed = compute_p4_pack_id(
        &assets.iter().cloned().rev().collect::<Vec<_>>(),
        b"manifest-a",
    )
    .unwrap();
    assert_eq!(first, reversed);
    assert_eq!(first.len(), 64);
    assert_ne!(first, compute_p4_pack_id(&assets, b"manifest-b").unwrap());

    std::fs::write(&first_path, b"changed").unwrap();
    assert_ne!(first, compute_p4_pack_id(&assets, b"manifest-a").unwrap());
}

#[test]
fn p4_protected_slot_snapshot_never_treats_a_missing_or_ambiguous_row_as_an_upload() {
    let factory = serde_json::json!({"slot": 0, "valid": true, "packId": "factory"});
    let empty = serde_json::json!({"slot": 1, "valid": false});
    for rows in [
        serde_json::json!([factory]),
        serde_json::json!([factory, empty, empty]),
        serde_json::json!([factory, {"slot": 1, "valid": true}]),
        serde_json::json!([factory, {"slot": 1, "valid": false, "packId": "old"}]),
    ] {
        assert!(parse_p4_appearance_slot_state(&serde_json::json!({
            "builtinProtected": true, "slots": rows
        }))
        .is_err());
    }
    assert!(parse_p4_appearance_slot_state(&serde_json::json!({
        "builtinProtected": true, "slots": [factory, empty]
    }))
    .is_ok());
}

#[test]
fn p4_slot_query_parses_only_valid_pack_ids() {
    let state = parse_p4_appearance_slot_state(&serde_json::json!({
        "activeSlot": 1,
        "slots": [
            {"slot": 0, "valid": true, "packId": "pack-a"},
            {"slot": 1, "valid": true, "packId": "pack-b"},
            {"slot": 2, "valid": false}
        ]
    }))
    .unwrap();
    assert_eq!(state.active_slot, Some(1));
    assert_eq!(
        state.slots,
        vec![
            P4AppearanceSlot {
                slot: 0,
                pack_id: "pack-a".to_string(),
            },
            P4AppearanceSlot {
                slot: 1,
                pack_id: "pack-b".to_string(),
            },
        ]
    );
}

#[test]
fn p4_raw_transfer_uses_valid_slot_zero_only_when_slot_one_is_active() {
    let raw_active = P4AppearanceSlotState {
        active_slot: Some(P4_RAW_APPEARANCE_SLOT),
        slots: vec![
            P4AppearanceSlot {
                slot: P4_BUILTIN_APPEARANCE_SLOT,
                pack_id: "builtin-pack".to_string(),
            },
            P4AppearanceSlot {
                slot: P4_RAW_APPEARANCE_SLOT,
                pack_id: "current-pack".to_string(),
            },
        ],
    };
    let fallback = p4_raw_transfer_fallback_slot(&raw_active).unwrap();
    assert_eq!(fallback.slot, P4_BUILTIN_APPEARANCE_SLOT);
    assert_eq!(fallback.pack_id, "builtin-pack");

    let builtin_active = P4AppearanceSlotState {
        active_slot: Some(P4_BUILTIN_APPEARANCE_SLOT),
        slots: raw_active.slots.clone(),
    };
    assert!(p4_raw_transfer_fallback_slot(&builtin_active).is_none());

    let missing_builtin = P4AppearanceSlotState {
        active_slot: Some(P4_RAW_APPEARANCE_SLOT),
        slots: vec![raw_active.slots[1].clone()],
    };
    assert!(p4_raw_transfer_fallback_slot(&missing_builtin).is_none());
}

#[test]
fn p4_stage_exports_ok_families_into_asset_pack() {
    let tmp = tempfile::tempdir().unwrap();
    let appearance_dir = tmp.path().join("appearance");
    let app_data_dir = tmp.path().join("app-data");
    let staging = tmp.path().join("stage");
    std::fs::create_dir_all(&appearance_dir).unwrap();
    std::fs::create_dir_all(&app_data_dir).unwrap();
    std::fs::write(appearance_dir.join("idle.default.mp4"), b"fake mp4").unwrap();
    std::fs::write(appearance_dir.join("idle.default.wav"), p4_test_wav()).unwrap();
    std::fs::write(app_data_dir.join("custom.wav"), p4_test_wav()).unwrap();

    let families = vec![
        serde_json::json!({"family": "idle.default", "ok": true, "audioPath":"custom.wav"}),
        serde_json::json!({"family": "broken", "ok": false}),
    ];

    let assets = stage_p4_appearance_pack_with_exporter(
        P4_LEGACY_READY_PROFILE,
        P4_APPEARANCE_HEIGHT,
        &families,
        &appearance_dir,
        &app_data_dir,
        &staging,
        |input, output| {
            assert_eq!(input, appearance_dir.join("idle.default.mp4"));
            std::fs::write(output, b"h264-stream").unwrap();
            Ok(P4ExportedStream {
                frames: 3,
                stream_bytes: 11,
                fps: 6,
                frame_duration_ms: 167,
                duration_ms: 500,
            })
        },
    )
    .unwrap();

    assert_eq!(assets.len(), 3);
    assert_eq!(assets[0].device_path, "p4/manifest.json");
    assert!(assets[1].device_path.starts_with("p4/families/sha256-"));
    assert_eq!(assets[2].kind, "p4-audio");
    assert_eq!(assets[2].device_path, "p4/audio/idle.default.wav");
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&assets[0].source_path).unwrap()).unwrap();
    assert_eq!(manifest["fps"], P4_APPEARANCE_FPS);
    assert_eq!(manifest["families"].as_array().unwrap().len(), 1);
    assert_eq!(manifest["families"][0]["family"], "idle.default");
    assert_eq!(manifest["families"][0]["frames"], 3);
    assert_eq!(manifest["families"][0]["path"], assets[1].device_path);
    assert_eq!(
        manifest["families"][0]["audioPath"],
        "p4/audio/idle.default.wav"
    );
}

#[test]
fn p4_stage_deduplicates_identical_video_content() {
    let tmp = tempfile::tempdir().unwrap();
    let appearance_dir = tmp.path().join("appearance");
    let app_data_dir = tmp.path().join("app-data");
    let staging = tmp.path().join("stage");
    std::fs::create_dir_all(&appearance_dir).unwrap();
    std::fs::create_dir_all(&app_data_dir).unwrap();
    std::fs::write(appearance_dir.join("idle.default.mp4"), b"same fake mp4").unwrap();
    std::fs::write(appearance_dir.join("working.mp4"), b"same fake mp4").unwrap();

    let families = vec![
        serde_json::json!({"family": "idle.default", "ok": true}),
        serde_json::json!({"family": "working", "ok": true}),
    ];
    let export_count = std::cell::Cell::new(0u32);

    let assets = stage_p4_appearance_pack_with_exporter(
        P4_LEGACY_READY_PROFILE,
        P4_APPEARANCE_HEIGHT,
        &families,
        &appearance_dir,
        &app_data_dir,
        &staging,
        |_, output| {
            export_count.set(export_count.get() + 1);
            std::fs::write(output, b"h264").unwrap();
            Ok(P4ExportedStream {
                frames: 1,
                stream_bytes: 4,
                fps: 5,
                frame_duration_ms: 200,
                duration_ms: 200,
            })
        },
    )
    .unwrap();

    assert_eq!(export_count.get(), 1);
    assert_eq!(assets.len(), 2);
    assert_eq!(assets[0].device_path, "p4/manifest.json");
    assert!(assets[1].device_path.starts_with("p4/families/sha256-"));

    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&assets[0].source_path).unwrap()).unwrap();
    assert_eq!(manifest["families"].as_array().unwrap().len(), 2);
    assert_eq!(
        manifest["families"][0]["path"],
        manifest["families"][1]["path"]
    );
    assert_eq!(
        manifest["families"][0]["streamBytes"],
        manifest["families"][1]["streamBytes"]
    );
}

#[test]
fn asset_chunk_delay_tracks_serial_wire_time() {
    let delay = appearance_asset_chunk_delay(65_536);
    let expected_ms = (65_536u64 * 1000)
        .div_ceil(usb_uart_wire_bytes_per_sec(DEFAULT_USB_SERIAL_BAUD))
        + APPEARANCE_ASSET_CHUNK_DELAY_MARGIN_MS;

    assert_eq!(delay, Duration::from_millis(expected_ms));
}

#[test]
fn asset_file_checksum_is_stable_for_transfer_integrity() {
    assert_eq!(asset_checksum_hex(b"hello"), "a430d84680aabd0b");
}

#[test]
fn widget_chunk_ack_requires_the_exact_file_and_index() {
    let waiters = Arc::new(Mutex::new(Vec::new()));
    let (sender, receiver) = mpsc::channel();
    waiters.lock().unwrap().push(WidgetAckWaiter {
        transfer_id: "widget-1".to_string(),
        phase: "chunk".to_string(),
        path: Some("runtime/widget.json".to_string()),
        index: Some(0),
        sender,
    });

    resolve_widget_ack(
        &waiters,
        "widget-install-ack",
        &serde_json::json!({
            "transferId": "widget-1",
            "phase": "chunk",
            "path": "buttons.json",
            "index": "0",
            "ok": true,
        }),
    );
    assert!(receiver.try_recv().is_err());

    resolve_widget_ack(
        &waiters,
        "widget-install-ack",
        &serde_json::json!({
            "transferId": "widget-1",
            "phase": "chunk",
            "path": "runtime/widget.json",
            "index": "0",
            "ok": true,
        }),
    );
    assert_eq!(receiver.recv().unwrap()["ok"], true);
}

#[test]
fn legacy_unknown_phase_widget_nack_reaches_the_delete_waiter() {
    let waiters = Arc::new(Mutex::new(Vec::new()));
    let (sender, receiver) = mpsc::channel();
    waiters.lock().unwrap().push(WidgetAckWaiter {
        transfer_id: "widget-delete-legacy".to_string(),
        phase: "delete".to_string(),
        path: None,
        index: None,
        sender,
    });

    resolve_widget_ack(
        &waiters,
        "widget-install-ack",
        &serde_json::json!({
            "transferId": "widget-delete-legacy",
            "phase": "unknown",
            "ok": false,
            "msg": "unsupported widget phase",
        }),
    );

    let ack = receiver.recv().unwrap();
    assert_eq!(ack["ok"], false);
    assert_eq!(ack["msg"], "unsupported widget phase");
    assert!(waiters.lock().unwrap().is_empty());
}

#[test]
fn p4_widget_delete_requires_the_advertised_capability() {
    let status = |runtime: &str, capabilities: serde_json::Value| UsbConnectionStatus {
        connected: true,
        connection_id: String::new(),
        boot_id: String::new(),
        port_name: "test-port".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        board_device_id: "board-test".to_string(),
        transport: "usb".to_string(),
        runtime: runtime.to_string(),
        device_model: "test-device".to_string(),
        firmware: "0.6.1-p4".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: "pet-usb-jsonl-v2".to_string(),
        capabilities,
        board_wedged: false,
    };

    let old_p4 = status("esp-p4", serde_json::Value::Null);
    let error = ensure_widget_delete_supported(&old_p4).unwrap_err();
    assert!(error.contains("0.6.1-p4"));
    assert!(error.contains("升级板端固件"));

    assert!(ensure_widget_delete_supported(&status(
        "esp-p4",
        serde_json::json!({ "widgetDelete": true }),
    ))
    .is_ok());
    assert!(ensure_widget_delete_supported(&status(
        "esp-p4",
        serde_json::json!({ "features": { "widgetDelete": true } }),
    ))
    .is_ok());
    assert!(ensure_widget_delete_supported(&status("linux", serde_json::Value::Null)).is_ok());
}

#[test]
fn p4_widget_inventory_requires_the_advertised_capability() {
    let status = |runtime: &str, capabilities: serde_json::Value| UsbConnectionStatus {
        connected: true,
        connection_id: String::new(),
        boot_id: String::new(),
        port_name: "test-port".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        board_device_id: "board-test".to_string(),
        transport: "usb".to_string(),
        runtime: runtime.to_string(),
        device_model: "test-device".to_string(),
        firmware: "0.6.1-p4".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: "pet-usb-jsonl-v2".to_string(),
        capabilities,
        board_wedged: false,
    };

    let error =
        ensure_widget_inventory_supported(&status("esp-p4", serde_json::Value::Null)).unwrap_err();
    assert!(error.contains("组件清单能力"));
    assert!(error.contains("升级板端固件"));
    assert!(ensure_widget_inventory_supported(&status(
        "esp-p4",
        serde_json::json!({ "widgetInventory": true }),
    ))
    .is_ok());
    assert!(ensure_widget_inventory_supported(&status(
        "esp-p4",
        serde_json::json!({ "features": { "widgetInventory": true } }),
    ))
    .is_ok());
    assert!(ensure_widget_inventory_supported(&status("linux", serde_json::Value::Null)).is_ok());
}

#[test]
fn firmware_ack_requires_transfer_phase_and_exact_progress() {
    let waiters = Arc::new(Mutex::new(Vec::new()));
    let (sender, receiver) = mpsc::channel();
    waiters.lock().unwrap().push(FirmwareAckWaiter {
        transfer_id: "firmware-1".to_string(),
        phase: "chunk".to_string(),
        expected_next_sequence: 2,
        expected_received_bytes: 8192,
        sender,
    });

    resolve_firmware_ack(
        &waiters,
        "firmware/ack",
        &serde_json::json!({
            "transferId": "firmware-1",
            "phase": "begin",
            "ok": true,
            "nextSequence": 2,
            "receivedBytes": 8192,
        }),
    );
    assert!(receiver.try_recv().is_err());

    // A duplicate ACK for the previous block must not satisfy block 2.
    resolve_firmware_ack(
        &waiters,
        "firmware/ack",
        &serde_json::json!({
            "transferId": "firmware-1",
            "phase": "chunk",
            "ok": true,
            "nextSequence": 1,
            "receivedBytes": 4096,
        }),
    );
    assert!(receiver.try_recv().is_err());

    // Both progress counters are part of the waiter identity.
    resolve_firmware_ack(
        &waiters,
        "firmware/ack",
        &serde_json::json!({
            "transferId": "firmware-1",
            "phase": "chunk",
            "ok": true,
            "nextSequence": 2,
            "receivedBytes": 4096,
        }),
    );
    assert!(receiver.try_recv().is_err());

    resolve_firmware_ack(
        &waiters,
        "firmware/ack",
        &serde_json::json!({
            "transferId": "firmware-1",
            "phase": "chunk",
            "ok": true,
            "nextSequence": 2,
            "receivedBytes": 8192,
        }),
    );

    let ack = receiver.recv_timeout(Duration::from_millis(50)).unwrap();
    assert_eq!(ack["ok"], true);
    assert_eq!(ack["nextSequence"], 2);
    assert_eq!(ack["receivedBytes"], 8192);
}

#[test]
fn firmware_chunk_nack_matches_the_requested_sequence_without_advanced_progress() {
    let waiters = Arc::new(Mutex::new(Vec::new()));
    let (sender, receiver) = mpsc::channel();
    waiters.lock().unwrap().push(FirmwareAckWaiter {
        transfer_id: "firmware-2".to_string(),
        phase: "chunk".to_string(),
        expected_next_sequence: 3,
        expected_received_bytes: 12_288,
        sender,
    });

    resolve_firmware_ack(
        &waiters,
        "firmware/ack",
        &serde_json::json!({
            "transferId": "firmware-2",
            "phase": "chunk",
            "ok": false,
            "seq": 2,
            "nextSequence": 2,
            "receivedBytes": 8192,
            "error": "invalid firmware chunk size",
        }),
    );

    let ack = receiver.recv_timeout(Duration::from_millis(50)).unwrap();
    assert_eq!(ack["ok"], false);
    assert_eq!(ack["seq"], 2);
}

fn app_image_fixture(project_name: &str, version: &str) -> Vec<u8> {
    let descriptor_offset = ESP_IMAGE_HEADER_SIZE + ESP_IMAGE_SEGMENT_HEADER_SIZE;
    let mut image = vec![0u8; descriptor_offset + ESP_APP_DESC_SIZE];
    image[0] = 0xE9;
    image[ESP_IMAGE_HEADER_SIZE + 4..ESP_IMAGE_HEADER_SIZE + 8]
        .copy_from_slice(&(ESP_APP_DESC_SIZE as u32).to_le_bytes());
    image[descriptor_offset..descriptor_offset + 4]
        .copy_from_slice(&ESP_APP_DESC_MAGIC.to_le_bytes());
    image[descriptor_offset + 16..descriptor_offset + 16 + version.len()]
        .copy_from_slice(version.as_bytes());
    image[descriptor_offset + 48..descriptor_offset + 48 + project_name.len()]
        .copy_from_slice(project_name.as_bytes());
    image
}

#[test]
fn esp_idf_descriptor_preflight_extracts_expected_runtime_version() {
    let image = app_image_fixture(P4_FIRMWARE_PROJECT_NAME, "1.7.3-p4");

    let descriptor = parse_esp_idf_app_descriptor(&image).unwrap();

    assert_eq!(descriptor.project_name, P4_FIRMWARE_PROJECT_NAME);
    assert_eq!(descriptor.version, "1.7.3-p4");
}

#[test]
fn esp_idf_descriptor_preflight_rejects_another_project() {
    let image = app_image_fixture("unrelated_firmware", "9.9.9");

    let error = parse_esp_idf_app_descriptor(&image).unwrap_err();

    assert!(error.contains("projectName must be pet_manager_p4_runtime"));
}

#[test]
fn board_targeted_send_rejects_blank_or_changed_identity_under_lock() {
    let manager = UsbSerialManager::new();
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "COM15".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(Vec::<u8>::new()),
        board_device_id: "p4-board-a".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4".to_string(),
        firmware: "1.0.0".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: "pet-usb-jsonl-v2".to_string(),
        capabilities: serde_json::Value::Null,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();

    assert!(manager
        .send_to_board("", "diagnostics/query", &serde_json::json!({}))
        .unwrap_err()
        .contains("expectedBoardDeviceId is required"));
    assert!(manager
        .send_to_board("p4-board-b", "diagnostics/query", &serde_json::json!({}))
        .unwrap_err()
        .contains("connected USB board changed"));
    manager
        .send_to_board("p4-board-a", "diagnostics/query", &serde_json::json!({}))
        .unwrap();
}

#[test]
fn high_speed_p4_control_frames_use_the_platform_serial_slice_size() {
    let manager = UsbSerialManager::new();
    let recorded = Arc::new(Mutex::new(PacedWriterState::default()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "COM15".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(PacedWriter(Arc::clone(&recorded))),
        board_device_id: "p4-board-a".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4".to_string(),
        firmware: "1.0.0".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: "pet-usb-jsonl-v3".to_string(),
        capabilities: serde_json::Value::Null,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    let bindings = (0..16)
        .map(|index| {
            serde_json::json!({
                "event": format!("button.test.{index}"),
                "action": "disabled",
                "value": "",
            })
        })
        .collect::<Vec<_>>();

    manager
        .send_to_board(
            "p4-board-a",
            "input/config",
            &serde_json::json!({ "requestId": "config-1", "bindings": bindings }),
        )
        .unwrap();

    let recorded = recorded.lock().unwrap();
    assert!(!recorded.writes.is_empty());
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    assert!(recorded
        .writes
        .iter()
        .all(|write| write.len() <= P4_CH343_SERIAL_WRITE_SLICE_BYTES));
    #[cfg(target_os = "macos")]
    assert_eq!(recorded.flushes, 0);
    #[cfg(any(windows, target_os = "linux"))]
    {
        assert!(recorded.writes.len() > 1);
        assert_eq!(recorded.flushes, 1);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        assert_eq!(recorded.writes.len(), 1);
        assert_eq!(recorded.flushes, 1);
    }
    let line = recorded.writes.concat();
    assert!(line.ends_with(b"\n"));
    let message: serde_json::Value = serde_json::from_slice(&line[..line.len() - 1]).unwrap();
    assert_eq!(message["topic"], "input/config");
    assert_eq!(message["payload"]["bindings"].as_array().unwrap().len(), 16);
}

#[test]
fn firmware_validation_waits_for_new_boot_and_valid_image() {
    let pending_old_boot = serde_json::json!({
        "bootCount": 4,
        "runtime": {
            "firmware": "2.0.0",
            "runningPartition": "ota_1",
            "imageState": "valid",
        }
    });
    assert_eq!(
        evaluate_firmware_validation(&pending_old_boot, "2.0.0", "ota_1", "1.0.0", "ota_0", 4,)
            .unwrap(),
        None
    );

    let pending_verify = serde_json::json!({
        "bootCount": 5,
        "runtime": {
            "firmware": "2.0.0",
            "runningPartition": "ota_1",
            "imageState": "pending_verify",
        }
    });
    assert_eq!(
        evaluate_firmware_validation(&pending_verify, "2.0.0", "ota_1", "1.0.0", "ota_0", 4,)
            .unwrap(),
        None
    );

    let valid = serde_json::json!({
        "bootCount": 5,
        "runtime": {
            "firmware": "2.0.0",
            "runningPartition": "ota_1",
            "imageState": "valid",
        }
    });
    assert_eq!(
        evaluate_firmware_validation(&valid, "2.0.0", "ota_1", "1.0.0", "ota_0", 4,).unwrap(),
        Some(VerifiedFirmware {
            partition: "ota_1".to_string(),
            image_state: "valid".to_string(),
        })
    );
}

#[test]
fn firmware_validation_reports_rollback_to_old_version() {
    let rolled_back = serde_json::json!({
        "bootCount": 6,
        "runtime": {
            "firmware": "1.0.0",
            "runningPartition": "ota_0",
            "imageState": "valid",
        }
    });

    let error = evaluate_firmware_validation(&rolled_back, "2.0.0", "ota_1", "1.0.0", "ota_0", 4)
        .unwrap_err();

    assert_eq!(error, "ota_rollback");
}

#[test]
fn firmware_commit_ack_wait_is_bounded_without_extending_validation_timeout() {
    assert_eq!(P4_FIRMWARE_COMMIT_ACK_TIMEOUT, Duration::from_secs(3));
    assert!(P4_FIRMWARE_COMMIT_ACK_TIMEOUT < P4_FIRMWARE_RECONNECT_TIMEOUT);
}

#[test]
fn firmware_image_limit_matches_the_current_ota_partition() {
    assert_eq!(P4_FIRMWARE_MAX_IMAGE_SIZE, 0x300000);
}

#[test]
fn legacy_firmware_chunk_json_stays_below_four_kibibytes() {
    let encoded_len = P4_FIRMWARE_CHUNK_SIZE.div_ceil(3) * 4;
    let payload = serde_json::json!({
        "topic": "firmware/chunk",
        "payload": {
            "transferId": "firmware-00000000-0000-0000-0000-000000000000",
            "seq": 9999,
            "decodedSize": P4_FIRMWARE_CHUNK_SIZE,
            "data": "A".repeat(encoded_len),
        },
    });
    let line = serde_json::to_string(&payload).unwrap();

    assert_eq!(P4_FIRMWARE_CHUNK_SIZE % 3, 0);
    assert!(
        line.len() < 4 * 1024,
        "firmware Base64 JSON must fit the legacy P4 line buffer"
    );
}

#[test]
fn schema_five_starts_safely_then_recovers_to_fast_chunks() {
    let capabilities = serde_json::json!({
        "firmwareUpdate": { "chunkBytes": 4096 }
    });
    assert_eq!(
        preferred_firmware_chunk_size(5, &capabilities),
        P4_FIRMWARE_FAST_CHUNK_SIZE
    );
    assert_eq!(
        initial_firmware_chunk_size(5, P4_FIRMWARE_FAST_CHUNK_SIZE),
        P4_FIRMWARE_SAFE_CHUNK_SIZE
    );
    assert_eq!(
        preferred_firmware_chunk_size(6, &capabilities),
        P4_FIRMWARE_FAST_CHUNK_SIZE
    );
    assert_eq!(
        initial_firmware_chunk_size(6, P4_FIRMWARE_FAST_CHUNK_SIZE),
        P4_FIRMWARE_FAST_CHUNK_SIZE
    );
    assert_eq!(
        preferred_firmware_chunk_size(4, &capabilities),
        P4_FIRMWARE_CHUNK_SIZE
    );
    assert_eq!(
        preferred_firmware_chunk_size(
            5,
            &serde_json::json!({ "firmwareUpdate": { "chunkBytes": 2048 } }),
        ),
        P4_FIRMWARE_CHUNK_SIZE
    );

    let encoded_len = P4_FIRMWARE_FAST_CHUNK_SIZE.div_ceil(3) * 4;
    let payload = serde_json::json!({
        "topic": "firmware/chunk",
        "payload": {
            "transferId": "firmware-00000000-0000-0000-0000-000000000000",
            "seq": 9999,
            "decodedSize": P4_FIRMWARE_FAST_CHUNK_SIZE,
            "data": "A".repeat(encoded_len),
        },
    });
    let line = serde_json::to_string(&payload).unwrap();
    assert_eq!(P4_FIRMWARE_FAST_CHUNK_SIZE % 3, 0);
    assert!(line.len() < 8 * 1024);
}

#[test]
fn firmware_base64_corruption_downshifts_without_restarting_the_transfer() {
    let corruption = FirmwareCommandError::Rejected("firmware chunk base64 mismatch".to_string());
    assert_eq!(
        firmware_corruption_fallback_size(P4_FIRMWARE_FAST_CHUNK_SIZE, &corruption),
        Some(P4_FIRMWARE_CHUNK_SIZE)
    );
    assert_eq!(
        firmware_corruption_fallback_size(P4_FIRMWARE_CHUNK_SIZE, &corruption),
        Some(P4_FIRMWARE_FALLBACK_CHUNK_SIZE)
    );
    assert_eq!(
        firmware_corruption_fallback_size(P4_FIRMWARE_FALLBACK_CHUNK_SIZE, &corruption),
        Some(P4_FIRMWARE_SAFE_CHUNK_SIZE)
    );
    assert_eq!(
        firmware_corruption_fallback_size(P4_FIRMWARE_SAFE_CHUNK_SIZE, &corruption),
        None
    );
    assert_eq!(
        firmware_corruption_fallback_size(
            P4_FIRMWARE_CHUNK_SIZE,
            &FirmwareCommandError::Rejected("firmware transferId mismatch".to_string()),
        ),
        None
    );
    assert_eq!(P4_FIRMWARE_FAST_CHUNK_SIZE % 3, 0);
    assert_eq!(P4_FIRMWARE_CHUNK_SIZE % 3, 0);
    assert_eq!(P4_FIRMWARE_FALLBACK_CHUNK_SIZE % 3, 0);
    assert_eq!(P4_FIRMWARE_SAFE_CHUNK_SIZE % 3, 0);
}

#[test]
fn firmware_chunk_only_retries_explicit_not_applied_base64_rejection() {
    assert!(!firmware_chunk_error_is_retryable(
        &FirmwareCommandError::Timeout {
            phase: "chunk".to_string(),
        }
    ));
    assert!(firmware_chunk_error_is_retryable(
        &FirmwareCommandError::Rejected("firmware chunk base64 mismatch".to_string())
    ));
    assert!(!firmware_chunk_error_is_retryable(
        &FirmwareCommandError::Rejected("firmware transferId mismatch".to_string())
    ));
    assert!(!firmware_chunk_error_is_retryable(
        &FirmwareCommandError::Rejected("ESP_ERR_FLASH_OP_FAIL".to_string())
    ));
}

#[test]
fn firmware_chunk_size_recovers_only_after_a_stable_success_streak() {
    assert_eq!(
        firmware_recovery_chunk_size(
            P4_FIRMWARE_SAFE_CHUNK_SIZE,
            P4_FIRMWARE_FAST_CHUNK_SIZE,
            P4_FIRMWARE_RECOVERY_SUCCESS_STREAK - 1,
        ),
        None
    );
    assert_eq!(
        firmware_recovery_chunk_size(
            P4_FIRMWARE_SAFE_CHUNK_SIZE,
            P4_FIRMWARE_FAST_CHUNK_SIZE,
            P4_FIRMWARE_RECOVERY_SUCCESS_STREAK,
        ),
        Some(P4_FIRMWARE_FALLBACK_CHUNK_SIZE)
    );
    assert_eq!(
        firmware_recovery_chunk_size(
            P4_FIRMWARE_FALLBACK_CHUNK_SIZE,
            P4_FIRMWARE_FAST_CHUNK_SIZE,
            P4_FIRMWARE_RECOVERY_SUCCESS_STREAK,
        ),
        Some(P4_FIRMWARE_CHUNK_SIZE)
    );
    assert_eq!(
        firmware_recovery_chunk_size(
            P4_FIRMWARE_CHUNK_SIZE,
            P4_FIRMWARE_FAST_CHUNK_SIZE,
            P4_FIRMWARE_RECOVERY_SUCCESS_STREAK,
        ),
        Some(P4_FIRMWARE_FAST_CHUNK_SIZE)
    );
}

#[test]
fn firmware_commands_use_the_platform_serial_slice_size() {
    let manager = UsbSerialManager::new();
    let recorded = Arc::new(Mutex::new(PacedWriterState::default()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "COM15".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(PacedWriter(Arc::clone(&recorded))),
        board_device_id: "p4-board-a".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4".to_string(),
        firmware: "1.0.0".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: "pet-usb-jsonl-v2".to_string(),
        capabilities: serde_json::Value::Null,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    let payload = serde_json::json!({
        "transferId": "firmware-1",
        "seq": 0,
        "decodedSize": P4_FIRMWARE_CHUNK_SIZE,
        "data": "A".repeat(P4_FIRMWARE_CHUNK_SIZE.div_ceil(3) * 4),
    });

    manager
        .send_firmware_to_board("p4-board-a", 1, "firmware/chunk", &payload)
        .unwrap();

    let recorded = recorded.lock().unwrap();
    assert!(!recorded.writes.is_empty());
    #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
    assert!(recorded
        .writes
        .iter()
        .all(|write| write.len() <= P4_CH343_SERIAL_WRITE_SLICE_BYTES));
    #[cfg(target_os = "macos")]
    assert_eq!(recorded.flushes, 0);
    #[cfg(any(windows, target_os = "linux"))]
    {
        assert!(recorded.writes.len() > 1);
        assert_eq!(recorded.flushes, 1);
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        assert_eq!(recorded.writes.len(), 1);
        assert_eq!(recorded.flushes, 1);
    }
    let line = recorded.writes.concat();
    assert!(line.ends_with(b"\n"));
    let message: serde_json::Value = serde_json::from_slice(&line[..line.len() - 1]).unwrap();
    assert_eq!(message["topic"], "firmware/chunk");
    assert_eq!(message["payload"]["decodedSize"], P4_FIRMWARE_CHUNK_SIZE);
}

#[test]
fn firmware_command_refuses_to_cross_a_usb_reconnect() {
    let manager = UsbSerialManager::new();
    let written = Arc::new(Mutex::new(Vec::new()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 2,
        port_name: "COM15".to_string(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(SharedWriter(Arc::clone(&written))),
        board_device_id: "p4-board-a".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4".to_string(),
        firmware: "1.0.0".to_string(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 5,
        wire_protocol: "pet-usb-jsonl-v3".to_string(),
        capabilities: serde_json::Value::Null,
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();

    let error = manager
        .send_firmware_to_board(
            "p4-board-a",
            1,
            "firmware/chunk",
            &serde_json::json!({ "transferId": "old-transfer" }),
        )
        .unwrap_err();

    assert!(error.contains("USB connection changed"));
    assert!(written.lock().unwrap().is_empty());
}

// Decode actual bytes collected across writer slices. Record binary and
// JSON bodies in a common shape so fallback must preserve every byte.
fn firmware_test_frame(line: &[u8]) -> serde_json::Value {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    if !line.starts_with(b"~P4B1:") {
        return serde_json::from_slice(line).unwrap();
    }
    let id = std::str::from_utf8(&line[6..51]).unwrap();
    let seq = u64::from_str_radix(std::str::from_utf8(&line[52..60]).unwrap(), 16).unwrap();
    let mut bytes = line[75..line.len() - 1].iter().copied();
    let mut data = Vec::new();
    while let Some(b) = bytes.next() {
        data.push(if b == 0x1b {
            bytes.next().unwrap() ^ 0x40
        } else {
            b
        });
    }
    assert_eq!(line, firmware_fast::encode(id, seq, &data).unwrap());
    serde_json::json!({
        "topic":"firmware/chunk", "binary":true,
        "payload":{"transferId":id,"seq":seq,"decodedSize":data.len(),"data":STANDARD.encode(data)}
    })
}

// A per-instance scripted wire resolves the production waiters. Any extra
// abort/replay/restart is an unexpected real frame, not a source-text pin.
fn firmware_once_test_manager(
    script: Vec<(&'static str, Option<serde_json::Value>)>,
) -> (UsbSerialManager, Arc<Mutex<Vec<serde_json::Value>>>) {
    struct Writer {
        pending: Vec<u8>,
        script: std::collections::VecDeque<(&'static str, Option<serde_json::Value>)>,
        trace: Arc<Mutex<Vec<serde_json::Value>>>,
        acks: Arc<Mutex<Vec<FirmwareAckWaiter>>>,
        statuses: Arc<Mutex<Vec<FirmwareStatusWaiter>>>,
        replies: Arc<Mutex<Vec<DeviceResponseWaiter>>>,
        received: u64,
        transfer_id: serde_json::Value,
        transfer_size: serde_json::Value,
    }
    impl Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.pending.extend_from_slice(bytes);
            assert!(self.pending.len() < 16384);
            while let Some(at) = self.pending.iter().position(|b| *b == b'\n') {
                let line = self.pending.drain(..=at).collect::<Vec<_>>();
                let request = firmware_test_frame(&line);
                self.trace.lock().unwrap().push(request.clone());
                let topic = request["topic"].as_str().unwrap();
                let (expected, reply) = self
                    .script
                    .pop_front()
                    .expect("unexpected replay/abort/restart frame");
                assert_eq!(topic, expected);
                if let Some(mut reply) = reply {
                    let p = &request["payload"];
                    if topic == "firmware/query" {
                        if reply["active"] == true && reply.get("transferId").is_none() {
                            reply["transferId"] = self.transfer_id.clone();
                            reply["expectedBytes"] = self.transfer_size.clone();
                            self.received =
                                reply["receivedBytes"].as_u64().unwrap_or(self.received);
                        }
                        reply["requestId"] = p["requestId"].clone();
                        resolve_firmware_status(&self.statuses, "firmware/status", &reply);
                    } else if topic == "diagnostics/query" {
                        reply["requestId"] = p["requestId"].clone();
                        reply["boardDeviceId"] = "p4-board-a".into();
                        resolve_device_response(&self.replies, "diagnostics/status", &reply);
                    } else if topic == "debug/identity" {
                        reply["requestId"] = p["requestId"].clone();
                        resolve_device_response(&self.replies, "debug/identity", &reply);
                    } else {
                        let phase = topic
                            .strip_prefix("firmware/")
                            .expect("firmware-only script");
                        reply["transferId"] = p["transferId"].clone();
                        reply["phase"] = phase.into();
                        let positive = reply["ok"].as_bool() == Some(true);
                        if phase == "begin" && positive {
                            self.transfer_id = p["transferId"].clone();
                            self.transfer_size = p["size"].clone();
                        }
                        if phase == "chunk" {
                            if positive {
                                self.received += p["decodedSize"].as_u64().unwrap();
                            }
                            if reply.get("seq").is_none() {
                                reply["seq"] = p["seq"].clone();
                            }
                            if reply.get("chunkBytes").is_none() {
                                reply["chunkBytes"] = if positive {
                                    p["decodedSize"].clone()
                                } else {
                                    0.into()
                                };
                            }
                            if reply.get("duplicate").is_none() {
                                reply["duplicate"] = false.into();
                            }
                        }
                        if reply.get("nextSequence").is_none() {
                            reply["nextSequence"] =
                                if phase == "begin" || (phase == "chunk" && !positive) {
                                    0.into()
                                } else {
                                    1.into()
                                };
                        }
                        if reply.get("receivedBytes").is_none() {
                            reply["receivedBytes"] = self.received.into();
                        }
                        resolve_firmware_ack(&self.acks, "firmware/ack", &reply);
                    }
                }
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let manager = UsbSerialManager::new();
    let trace = Arc::new(Mutex::new(Vec::new()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "memory-firmware-once".into(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(Writer {
            pending: Vec::new(),
            script: script.into(),
            trace: trace.clone(),
            acks: manager.firmware_ack_waiters.clone(),
            statuses: manager.firmware_status_waiters.clone(),
            replies: manager.device_response_waiters.clone(),
            received: 0,
            transfer_id: serde_json::Value::Null,
            transfer_size: serde_json::Value::Null,
        }),
        board_device_id: "p4-board-a".into(),
        runtime: "esp-p4".into(),
        device_model: "test-only".into(),
        firmware: "0.7.103-p4-old".into(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 5,
        wire_protocol: "pet-usb-jsonl-v3".into(),
        capabilities: serde_json::json!({"firmwareUpdate":{"chipRevision":103}}),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    (manager, trace)
}

#[test]
fn ota_owner_distinguishes_an_in_progress_bind_from_reader_exit() {
    use firmware_validation::{Policy, Step};
    let (manager, trace) = firmware_once_test_manager(vec![]);
    let guard = manager.try_firmware_connection_guard().unwrap();
    assert!(manager.try_firmware_connection_guard().is_err());
    drop(guard);
    manager
        .connection
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .connected = false;
    *manager.ota_serial_rebind.lock().unwrap() = OtaSerialRebind {
        original_generation: 1,
        binding: true,
        ..Default::default()
    };
    let mut policy = Policy::new(1, true, P4_FIRMWARE_RECONNECT_TIMEOUT);
    let started = Instant::now() - Duration::from_secs(71);
    let step = |policy: &mut Policy| {
        manager
            .firmware_validation_step(policy, "p4-board-a", started)
            .unwrap()
    };
    assert_eq!(step(&mut policy), Step::Wait);
    assert!(manager.inbound_owner.is_current(1));
    manager.inbound_owner.retire(1);
    assert_eq!(step(&mut policy), Step::Reconnect);
    assert!(trace.lock().unwrap().is_empty());
}

#[test]
fn ota_validation_probes_status_then_pins_final_diagnostics_and_identity_to_new_generation() {
    use serde_json::json;
    for same_port in [false, true] {
        let mut script = vec![
            (
                "firmware/query",
                Some(json!({"imageState":"pending_verify"})),
            ),
            ("firmware/query", Some(json!({"imageState":"valid"}))),
        ];
        if !same_port {
            script.push((
                "diagnostics/query",
                Some(json!({"ok":false,"error":"unsupported"})),
            ));
        }
        script.push((
            "diagnostics/query",
            Some(json!({"bootCount":4, "runtime":{
                "firmware":"new","runningPartition":"ota_1","imageState":"valid"}})),
        ));
        script.push(("debug/identity", Some(json!({"engine":"p4-evidence-identity-v1",
                "boardDeviceId":"p4-board-a","bootId":"0123456789abcdef","appElfSha256":"22".repeat(32)}))));
        let (manager, trace) = firmware_once_test_manager(script);
        manager
            .connection
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .connection_id = 2;
        manager.activate_memory_test_connection();
        *manager.ota_serial_rebind.lock().unwrap() = OtaSerialRebind {
            original_generation: 1,
            rebound_generation: if same_port { 2 } else { 0 },
            binding: false,
        };
        let progress = Mutex::new(Vec::new());
        let (_, id) = manager
            .wait_for_firmware_validation(
                "p4-board-a",
                1,
                true,
                "new",
                "ota_1",
                "old",
                "ota_0",
                3,
                Some(("eeee1111eeee1111", &[0x22; 32])),
                &mut |_| panic!("unexpected reopen"),
                &|_, _, stage| progress.lock().unwrap().push(stage.to_string()),
                1,
            )
            .unwrap();
        assert_eq!(id, 2);
        let requests = trace.lock().unwrap();
        assert_eq!(requests[2]["payload"]["includeBootMemory"], true);
        if !same_port {
            assert!(requests[3]["payload"].get("includeBootMemory").is_none());
        }
        assert_eq!(requests.last().unwrap()["topic"], "debug/identity");
        assert!(manager.firmware_status_waiters.lock().unwrap().is_empty());
        assert!(manager.device_response_waiters.lock().unwrap().is_empty());
        assert_eq!(
            &progress.into_inner().unwrap()[..3],
            ["health", "health", "validate"]
        );
    }
}

#[test]
fn ota_valid_status_cannot_bypass_rollback_check() {
    use serde_json::json;
    let (manager, _) = firmware_once_test_manager(vec![
        ("firmware/query", Some(json!({"imageState":"valid"}))),
        (
            "diagnostics/query",
            Some(json!({"bootCount":4,"runtime":{
                "firmware":"old","runningPartition":"ota_0","imageState":"valid"}})),
        ),
    ]);
    manager
        .connection
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .connection_id = 2;
    manager.activate_memory_test_connection();
    let result = manager.wait_for_firmware_validation(
        "p4-board-a",
        1,
        true,
        "new",
        "ota_1",
        "old",
        "ota_0",
        3,
        None,
        &mut |_| panic!("unexpected reopen"),
        &|_, _, _| {},
        1,
    );
    assert!(matches!(result, Err(error) if error == crate::firmware_rollback::ROLLED_BACK));
}

#[test]
fn ota_expired_deadline_never_opens_or_sends_on_a_serial_port() {
    let expired = Some(Instant::now());
    let (manager, trace) = firmware_once_test_manager(vec![]);
    assert!(manager
        .query_firmware_status_until("p4-board-a", 1, expired)
        .is_err());
    assert!(manager
        .send_device_payload_and_wait_until(
            "p4-board-a",
            Some(1),
            "diagnostics/query",
            "diagnostics/status",
            serde_json::json!({}),
            expired,
        )
        .is_err());
    assert!(probe_serial_port_with(
        "memory",
        &[4_000_000],
        "desktop",
        SERIAL_PROBE_TIMEOUT,
        true,
        expired,
        &AtomicBool::new(false),
        |_, _| panic!("unexpected open"),
        |_, _| panic!("unexpected baud change")
    )
    .is_err());
    assert!(trace.lock().unwrap().is_empty());
}

#[test]
fn firmware_preflight_keeps_an_interrupted_or_unknown_transfer_read_only() {
    for (status, allowed) in [
        (
            serde_json::json!({"active":true,"transferId":"interrupted"}),
            false,
        ),
        (
            serde_json::json!({"active":false,"pendingVerify":true}),
            false,
        ),
        (serde_json::json!({}), false),
        (serde_json::json!({"active":false}), true),
    ] {
        assert_eq!(
            UsbSerialManager::ensure_firmware_transfer_idle(&status).is_ok(),
            allowed
        );
    }
}

#[test]
fn rejected_firmware_begin_is_sent_once_without_abort_or_stale_recovery() {
    for error in ["begin rejected", "another firmware transfer is active"] {
        let (manager, trace) = firmware_once_test_manager(vec![(
            "firmware/begin",
            Some(serde_json::json!({"ok":false,"error":error})),
        )]);
        let result = manager.begin_firmware_transfer(
            "p4-board-a",
            1,
            &serde_json::json!({"transferId":"firmware-test","size":4096,"sha256":"00".repeat(32)}),
            "firmware-test",
        );
        assert!(result.unwrap_err().contains(error));
        let trace = trace.lock().unwrap();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0]["topic"], "firmware/begin");
        assert!(manager.firmware_ack_waiters.lock().unwrap().is_empty());
    }
}

#[test]
fn malformed_firmware_ack_is_unknown_even_with_retryable_error_text() {
    for (topic, phase, next, received) in [
        ("firmware/begin", "begin", 0, 0),
        ("firmware/chunk", "chunk", 1, 16),
        ("firmware/commit", "commit", 1, 0),
    ] {
        for ok in [
            None,
            Some(serde_json::Value::Null),
            Some(serde_json::json!("false")),
            Some(serde_json::json!("true")),
            Some(serde_json::json!(0)),
        ] {
            let mut ack = serde_json::json!({"error":"firmware chunk base64 mismatch"});
            if let Some(ok) = ok {
                ack["ok"] = ok;
            }
            let (manager, trace) = firmware_once_test_manager(vec![(topic, Some(ack))]);
            let error = manager
                .send_firmware_command_and_wait(
                    "p4-board-a",
                    1,
                    topic,
                    &serde_json::json!({"transferId":"malformed-test","seq":0,"decodedSize":16}),
                    "malformed-test",
                    phase,
                    next,
                    received,
                    Duration::from_millis(25),
                    None,
                )
                .unwrap_err();
            assert!(
                matches!(&error,FirmwareCommandError::Send(message) if message.contains("result unknown")),
                "{phase}: {error}"
            );
            assert!(!firmware_chunk_error_is_retryable(&error));
            assert!(
                firmware_corruption_fallback_size(P4_FIRMWARE_FAST_CHUNK_SIZE, &error).is_none()
            );
            assert_eq!(trace.lock().unwrap().len(), 1);
            assert!(manager.firmware_ack_waiters.lock().unwrap().is_empty());
        }
        for ok in [false, true] {
            let (manager, trace) = firmware_once_test_manager(vec![(
                topic,
                Some(
                    serde_json::json!({"ok":ok,"error":if phase=="chunk" {"firmware chunk base64 mismatch"} else {"explicit rejection"}}),
                ),
            )]);
            let result = manager.send_firmware_command_and_wait(
                "p4-board-a",
                1,
                topic,
                &serde_json::json!({"transferId":"explicit-test","seq":0,"decodedSize":16}),
                "explicit-test",
                phase,
                next,
                received,
                Duration::from_millis(25),
                None,
            );
            if ok {
                assert!(result.is_ok());
            } else {
                assert!(matches!(result, Err(FirmwareCommandError::Rejected(_))));
            }
            assert_eq!(trace.lock().unwrap().len(), 1);
        }
    }
}

#[test]
fn missing_firmware_begin_ack_is_unknown_without_replay_or_abort() {
    let (manager, trace) = firmware_once_test_manager(vec![("firmware/begin", None)]);
    let timeout = Duration::from_millis(25);
    let started = Instant::now();
    let result = manager.begin_firmware_transfer_once(
        "p4-board-a",
        1,
        &serde_json::json!({"transferId":"firmware-test","size":4096,"sha256":"00".repeat(32)}),
        "firmware-test",
        timeout,
    );
    assert!(started.elapsed() >= timeout);
    assert!(result.unwrap_err().contains("timed out"));
    let trace = trace.lock().unwrap();
    assert_eq!(trace.len(), 1);
    assert_eq!(trace[0]["topic"], "firmware/begin");
    assert!(manager.firmware_ack_waiters.lock().unwrap().is_empty());
    assert!(manager.inbound_owner.is_current(1));
    assert!(
        manager
            .connection
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .connected,
        "a still-live transport must not cause mutation replay"
    );
}

#[test]
fn firmware_manual_rejects_unknown_image_board_and_bad_digest_before_begin() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firmware.bin");
    for (version, confirmed, corrupt, reason) in [
        ("0.7.103-p4-test", Some("wifi6"), false, "板型标记"),
        ("0.7.103-p4-r40-pico", Some("wifi6"), false, "板型标记"),
        ("0.7.103-p4-r40-wifi6", None, false, BOARD_MODEL_REQUIRED),
        ("0.7.103-p4-r40-wifi6", Some("wifi6"), true, "镜像摘要"),
    ] {
        let (manager, trace) = firmware_once_test_manager(vec![]);
        let mut image = app_image_fixture(P4_FIRMWARE_PROJECT_NAME, version);
        image[12..14].copy_from_slice(&18u16.to_le_bytes());
        image[15..17].copy_from_slice(&1u16.to_le_bytes());
        image[17..19].copy_from_slice(&199u16.to_le_bytes());
        image[23] = 1;
        image.extend_from_slice(&Sha256::digest(&image));
        if corrupt {
            image[180] ^= 1;
        }
        std::fs::write(&path, image).unwrap();
        let error = manager
            .update_firmware(
                &path,
                "p4-board-a",
                Some("1"),
                confirmed,
                None,
                |_, _, _| panic!("must not begin"),
                |_| panic!("must not reconnect"),
            )
            .unwrap_err();
        assert!(error.contains(reason), "{error}");
        assert!(trace.lock().unwrap().is_empty());
    }
}

fn configure_binary_ota_test_link(manager: &UsbSerialManager) {
    {
        let mut guard = manager.connection.lock().unwrap();
        let connection = guard.as_mut().unwrap();
        connection.baud_rate = 2_000_000;
        connection.protocol_schema = 7;
        connection.capabilities = serde_json::json!({
            "serialControlIntegrity":control_integrity::ENGINE,
            "debugBootId":"0123456789abcdef",
            "firmwareUpdate":{"chipRevision":103,"chunkBytes":4096,
                "binaryChunk":"p4-bin1","commitReceipt":"p4-receipt1","eraseWindowBytes":65536}
        });
    }
    manager.activate_memory_test_connection();
}

#[test]
fn binary_ota_receipt_requires_verified_commit_and_still_validates_the_new_boot() {
    use serde_json::json;
    let version = "0.7.103-p4-r40-wifi6";
    let mut image = app_image_fixture(P4_FIRMWARE_PROJECT_NAME, version);
    image[12..14].copy_from_slice(&18u16.to_le_bytes());
    image[15..17].copy_from_slice(&103u16.to_le_bytes());
    image[17..19].copy_from_slice(&103u16.to_le_bytes());
    image[23] = 1;
    image[176..208].fill(0x22);
    image.extend_from_slice(&Sha256::digest(&image));
    let digest = format!("{:x}", Sha256::digest(&image));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firmware.bin");
    std::fs::write(&path, &image).unwrap();
    for confirmed in [true, false] {
        let mut script = vec![
            (
                "firmware/query",
                Some(json!({"supported":true,"active":false,
                    "runningPartition":{"label":"ota_0"},"nextPartition":{"label":"ota_1","size":2621440}})),
            ),
            (
                "diagnostics/query",
                Some(json!({"bootCount":1,"runtime":{
                    "firmware":"0.7.103-p4-old","runningPartition":"ota_0"}})),
            ),
            (
                "firmware/begin",
                Some(
                    json!({"ok":true,"targetPartition":"ota_1","binaryChunk":"p4-bin1","eraseWindowBytes":65536}),
                ),
            ),
            ("firmware/chunk", Some(json!({"ok":true}))),
            (
                "firmware/commit",
                Some(json!({"ok":true,"targetPartition":"ota_1",
                    "version":version,"projectName":P4_FIRMWARE_PROJECT_NAME,"bytes":image.len(),
                    "sha256":if confirmed { digest.as_str() } else { "mismatched" }})),
            ),
        ];
        if confirmed {
            script.push(("firmware/receipt", None));
        }
        script.push(("firmware/query", Some(json!({"imageState":"valid"}))));
        script.push((
            "diagnostics/query",
            Some(json!({"bootCount":2,"runtime":{
                "firmware":version,"runningPartition":"ota_1","imageState":"valid"}})),
        ));
        if !confirmed {
            script.push(("debug/identity", Some(json!({"engine":"p4-evidence-identity-v1",
                    "boardDeviceId":"p4-board-a","bootId":"0123456789abcdee","appElfSha256":"22".repeat(32)}))));
        }
        let frames = script.len();
        let (manager, trace) = firmware_once_test_manager(script);
        configure_binary_ota_test_link(&manager);
        let result = manager
            .update_firmware(
                &path,
                "p4-board-a",
                Some("1"),
                Some("wifi6"),
                None,
                |_, _, stage| {
                    if stage != "reboot" {
                        return;
                    }
                    {
                        let mut guard = manager.connection.lock().unwrap();
                        let connection = guard.as_mut().unwrap();
                        assert_eq!(connection.connection_id, 1);
                        connection.connection_id = 2;
                        connection.capabilities["debugBootId"] = "0123456789abcdee".into();
                    }
                    manager.activate_memory_test_connection();
                    manager.ota_serial_rebind.lock().unwrap().rebound_generation = 2;
                },
                |_| panic!("unexpected physical reopen"),
            )
            .unwrap();
        assert_eq!(result.connection_id, "2");
        assert_eq!(result.target_partition, "ota_1");
        assert_eq!(result.version, version);
        assert_eq!(result.image_state, "valid");
        assert!(!result.pending_reboot);
        let trace = trace.lock().unwrap();
        assert_eq!(trace.len(), frames);
        assert_eq!(trace[2]["payload"]["eraseWindowBytes"], 65536);
        assert_eq!(trace[3]["binary"], true);
        if confirmed {
            assert_eq!(
                trace[5]["payload"],
                json!({
                    "transferId":result.transfer_id,"sha256":digest,"targetPartition":"ota_1"
                })
            );
        } else {
            assert_eq!(trace.last().unwrap()["topic"], "debug/identity");
        }
    }
}

#[test]
fn binary_ota_requires_begin_confirmation_and_never_replays_uncertain_writes() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use serde_json::json;
    let mut image = app_image_fixture(P4_FIRMWARE_PROJECT_NAME, "0.7.103-p4-r40-wifi6");
    image[12..14].copy_from_slice(&18u16.to_le_bytes());
    image[15..17].copy_from_slice(&103u16.to_le_bytes());
    image[17..19].copy_from_slice(&103u16.to_le_bytes());
    image[23] = 1;
    image.extend((0..8192).map(|i| i as u8));
    image.extend_from_slice(&Sha256::digest(&image));
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("firmware.bin");
    std::fs::write(&path, &image).unwrap();
    let split = P4_FIRMWARE_FAST_CHUNK_SIZE;
    let crc = "firmware chunk crc mismatch";
    for case in [
        "binary",
        "no-echo",
        "bad-echo",
        "crc",
        "crc-twice",
        "crc-advanced",
        "crc-duplicate",
        "wrong-codec",
        "timeout-applied",
        "timeout-unchanged",
        "timeout-conflict",
    ] {
        let mut begin = json!({"ok":true,"targetPartition":"ota_1","binaryChunk":"p4-bin1"});
        match case {
            "no-echo" => {
                begin.as_object_mut().unwrap().remove("binaryChunk");
            }
            "bad-echo" => begin["binaryChunk"] = "unknown".into(),
            _ => {}
        }
        let mut script = vec![
            (
                "firmware/query",
                Some(json!({"supported":true,"active":false,
                    "runningPartition":{"label":"ota_0"},"nextPartition":{"label":"ota_1","size":2621440}})),
            ),
            (
                "diagnostics/query",
                Some(json!({"bootCount":1,"runtime":{
                    "firmware":"0.7.103-p4-old","runningPartition":"ota_0"}})),
            ),
            ("firmware/begin", Some(begin)),
        ];
        let response = match case {
            "crc" | "crc-twice" => Some(json!({"ok":false,"error":crc})),
            "crc-advanced" => Some(json!({"ok":false,"error":crc,"receivedBytes":split})),
            "crc-duplicate" => Some(json!({"ok":false,"error":crc,"duplicate":true})),
            "wrong-codec" => Some(json!({"ok":false,"error":"firmware chunk base64 mismatch"})),
            name if name.starts_with("timeout-") => None,
            _ => Some(json!({"ok":true})),
        };
        script.push(("firmware/chunk", response));
        if case.starts_with("timeout-") {
            script.push((
                "firmware/query",
                Some(json!({
                    "active":true, "nextSequence":u64::from(case != "timeout-unchanged"),
                    "receivedBytes":if case == "timeout-applied" {split} else {0}
                })),
            ));
        }
        let retry = matches!(case, "crc" | "crc-twice" | "timeout-unchanged");
        if retry {
            script.push(("firmware/chunk", Some(json!({"ok":true}))));
        }
        let stop = matches!(
            case,
            "crc-advanced" | "crc-duplicate" | "wrong-codec" | "timeout-conflict"
        );
        if !stop {
            if case == "crc-twice" {
                script.push((
                    "firmware/chunk",
                    Some(json!({"ok":false,"error":crc,"nextSequence":1})),
                ));
            }
            script.push(("firmware/chunk", Some(json!({"ok":true,"nextSequence":2}))));
            script.push(("firmware/chunk", Some(json!({"ok":true,"nextSequence":3}))));
            // Stop at the final commit boundary. No reboot or port enumeration.
            script.push((
                "firmware/commit",
                Some(json!({"ok":false,"error":"commit rejected"})),
            ));
        }
        let frame_count = script.len();
        let (manager, trace) = firmware_once_test_manager(script);
        configure_binary_ota_test_link(&manager);
        let error = manager
            .update_firmware(
                &path,
                "p4-board-a",
                Some("1"),
                Some("wifi6"),
                None,
                |_, _, _| {},
                |_| panic!("reconnect after unknown write or rejected commit"),
            )
            .unwrap_err();
        let reason = match case {
            "timeout-conflict" => "timed out",
            _ if stop => "result unknown",
            _ => "commit rejected",
        };
        assert!(error.contains(reason), "{case}: {error}");
        let trace = trace.lock().unwrap();
        assert_eq!(trace.len(), frame_count, "{case}");
        let request = &trace[2]["payload"];
        assert_eq!(request["binaryChunk"], "p4-bin1");
        let chunks = trace
            .iter()
            .filter(|r| r["topic"] == "firmware/chunk")
            .collect::<Vec<_>>();
        assert_eq!(
            chunks[0]["binary"] == true,
            !matches!(case, "no-echo" | "bad-echo")
        );
        for (index, row) in chunks.iter().enumerate() {
            let payload = &row["payload"];
            let seq = index.saturating_sub(usize::from(retry))
                - usize::from(case == "crc-twice" && index >= 3);
            assert_eq!(payload["transferId"], request["transferId"], "{case}");
            assert_eq!(payload["seq"], seq, "{case}");
            let decoded = STANDARD.decode(payload["data"].as_str().unwrap()).unwrap();
            assert_eq!(
                decoded,
                &image[seq * split..image.len().min((seq + 1) * split)]
            );
            if index != 0 {
                let resumed = (case == "crc" && index >= 2) || (case == "crc-twice" && index == 2);
                assert_eq!(row["binary"] == true, case == "binary" || resumed, "{case}");
            }
        }
        assert!(manager.firmware_ack_waiters.lock().unwrap().is_empty());
        assert!(manager.firmware_status_waiters.lock().unwrap().is_empty());
        assert!(manager.device_response_waiters.lock().unwrap().is_empty());
    }
}

#[test]
fn real_firmware_update_never_restarts_aborts_or_replays_unknown_steps() {
    let mut image = app_image_fixture(P4_FIRMWARE_PROJECT_NAME, "0.7.103-p4-r40-wifi6");
    image[12..14].copy_from_slice(&18u16.to_le_bytes());
    image[15..17].copy_from_slice(&103u16.to_le_bytes());
    image[17..19].copy_from_slice(&103u16.to_le_bytes());
    image[23] = 1;
    image.extend_from_slice(&Sha256::digest(&image));
    for phase in [
        "begin-metadata",
        "begin-rejected",
        "chunk-mismatch",
        "chunk-timeout",
        "chunk-ok-missing",
        "chunk-ok-null",
        "chunk-ok-string-false",
        "chunk-ok-string-true",
        "chunk-ok-number",
        "chunk-progress-next",
        "chunk-progress-bytes",
        "chunk-progress-duplicate",
        "chunk-progress-size",
        "chunk-progress-null",
        "chunk-base64-known",
        "chunk-timeout-applied",
        "chunk-timeout-unchanged",
        "commit-rejected",
        "commit-timeout",
    ] {
        let status = serde_json::json!({"supported":true,"active":false,
                "runningPartition":{"label":"ota_0"},"nextPartition":{"label":"ota_1","size":2621440}});
        let mut script = vec![
            ("firmware/query", Some(status)),
            (
                "diagnostics/query",
                Some(
                    serde_json::json!({"bootCount":1,"runtime":{"firmware":"0.7.103-p4-old","runningPartition":"ota_0"}}),
                ),
            ),
        ];
        script.push((
            "firmware/begin",
            Some(match phase {
                "begin-metadata" => serde_json::json!({"ok":true}),
                "begin-rejected" => {
                    serde_json::json!({"ok":false,"error":"another firmware transfer is active"})
                }
                _ => serde_json::json!({"ok":true,"targetPartition":"ota_1"}),
            }),
        ));
        if !phase.starts_with("begin-") {
            script.push(("firmware/chunk",match phase {
                    "chunk-mismatch" => Some(serde_json::json!({"ok":false,"error":"firmware transferId mismatch"})),
                    "chunk-timeout" | "chunk-timeout-applied" | "chunk-timeout-unchanged" => None,
                    // Correlated frames deliberately claim the only retryable
                    // error while omitting/mistyping its actual result. The real
                    // waiter must deliver them; the production classifier stops.
                    "chunk-ok-missing" => Some(serde_json::json!({"error":"firmware chunk base64 mismatch"})),
                    "chunk-ok-null" => Some(serde_json::json!({"ok":null,"error":"firmware chunk base64 mismatch"})),
                    "chunk-ok-string-false" => Some(serde_json::json!({"ok":"false","error":"firmware chunk base64 mismatch"})),
                    "chunk-ok-string-true" => Some(serde_json::json!({"ok":"true","error":"firmware chunk base64 mismatch"})),
                    "chunk-ok-number" => Some(serde_json::json!({"ok":0,"error":"firmware chunk base64 mismatch"})),
                    "chunk-base64-known" => Some(serde_json::json!({"ok":false,"error":"firmware chunk base64 mismatch"})),
                    "chunk-progress-next" => Some(serde_json::json!({"ok":false,"error":"firmware chunk base64 mismatch","nextSequence":1})),
                    "chunk-progress-bytes" => Some(serde_json::json!({"ok":false,"error":"firmware chunk base64 mismatch","receivedBytes":image.len()})),
                    "chunk-progress-duplicate" => Some(serde_json::json!({"ok":false,"error":"firmware chunk base64 mismatch","duplicate":true})),
                    "chunk-progress-size" => Some(serde_json::json!({"ok":false,"error":"firmware chunk base64 mismatch","chunkBytes":1})),
                    "chunk-progress-null" => Some(serde_json::json!({"ok":false,"error":"firmware chunk base64 mismatch","receivedBytes":null})),
                    _ => Some(serde_json::json!({"ok":true})),
                }));
        }
        if phase == "chunk-timeout" {
            script.push(("firmware/query", Some(serde_json::json!({"active":false}))));
        }
        if phase == "chunk-timeout-applied" {
            script.push((
                "firmware/query",
                Some(
                    serde_json::json!({"active":true,"nextSequence":1,"receivedBytes":image.len()}),
                ),
            ));
        }
        if phase == "chunk-timeout-unchanged" {
            script.push((
                "firmware/query",
                Some(serde_json::json!({"active":true,"nextSequence":0,"receivedBytes":0})),
            ));
            script.push(("firmware/chunk", Some(serde_json::json!({"ok":true}))));
        }
        if phase == "chunk-base64-known" {
            script.push(("firmware/chunk", Some(serde_json::json!({"ok":true}))));
        }
        if phase.starts_with("commit-")
            || matches!(
                phase,
                "chunk-base64-known" | "chunk-timeout-applied" | "chunk-timeout-unchanged"
            )
        {
            script.push((
                "firmware/commit",
                if phase == "commit-timeout" {
                    None
                } else {
                    Some(serde_json::json!({"ok":false,"error":"commit rejected"}))
                },
            ));
        }
        let expected = script.iter().map(|(topic, _)| *topic).collect::<Vec<_>>();
        let (manager, trace) = firmware_once_test_manager(script);
        let dir = tempfile::tempdir().unwrap();
        let image_path = dir.path().join("firmware.bin");
        std::fs::write(&image_path, &image).unwrap();
        let started = Instant::now();
        let error = manager
            .update_firmware(
                &image_path,
                "p4-board-a",
                Some("1"),
                Some("wifi6"),
                None,
                |_, _, _| {},
                |_| panic!("unknown/rejected transaction must not reconnect or validate"),
            )
            .unwrap_err();
        let reason = match phase {
            "commit-timeout" => firmware_transaction::COMMIT_UNKNOWN,
            "begin-metadata" => "targetPartition",
            "begin-rejected" => "another firmware transfer is active",
            "chunk-mismatch" => "firmware transferId mismatch",
            "commit-rejected"
            | "chunk-base64-known"
            | "chunk-timeout-applied"
            | "chunk-timeout-unchanged" => "commit rejected",
            p if p.starts_with("chunk-ok-") || p.starts_with("chunk-progress-") => "result unknown",
            _ => "timed out",
        };
        assert!(error.contains(reason), "{phase}: {error}");
        if phase == "chunk-timeout" {
            assert!(started.elapsed() >= firmware_transaction::P4_FIRMWARE_CHUNK_ACK_TIMEOUT);
        }
        if phase == "commit-timeout" {
            assert!(started.elapsed() >= P4_FIRMWARE_COMMIT_ACK_TIMEOUT);
        }
        let trace = trace.lock().unwrap();
        assert_eq!(
            trace
                .iter()
                .map(|r| r["topic"].as_str().unwrap())
                .collect::<Vec<_>>(),
            expected,
            "{phase}"
        );
        if phase == "chunk-timeout-unchanged" {
            let chunks = trace
                .iter()
                .filter(|row| row["topic"] == "firmware/chunk")
                .collect::<Vec<_>>();
            assert_eq!(chunks.len(), 2);
            assert_eq!(chunks[0], chunks[1]);
        }
        assert!(manager.firmware_ack_waiters.lock().unwrap().is_empty());
        assert!(manager.firmware_status_waiters.lock().unwrap().is_empty());
        assert!(manager.device_response_waiters.lock().unwrap().is_empty());
        assert!(manager.inbound_owner.is_current(1));
    }
}

#[test]
fn device_response_resolves_only_matching_topic_and_request_id() {
    let waiters = Arc::new(Mutex::new(Vec::new()));
    let (sender, receiver) = mpsc::channel();
    waiters.lock().unwrap().push(DeviceResponseWaiter {
        request_id: "diagnostics-1".to_string(),
        response_topic: "diagnostics/status".to_string(),
        sender,
    });

    resolve_device_response(
        &waiters,
        "diagnostics/action",
        &serde_json::json!({"requestId": "diagnostics-1", "ok": true}),
    );
    resolve_device_response(
        &waiters,
        "diagnostics/status",
        &serde_json::json!({"requestId": "diagnostics-2", "ok": true}),
    );
    assert!(receiver.try_recv().is_err());

    resolve_device_response(
        &waiters,
        "diagnostics/status",
        &serde_json::json!({
            "requestId": "diagnostics-1",
            "ok": true,
            "lastResetReason": "software",
        }),
    );
    let response = receiver.recv_timeout(Duration::from_millis(50)).unwrap();
    assert_eq!(response["lastResetReason"], "software");
}

#[test]
fn hello_ack_breaks_echo_loops_but_allows_lost_ack_retry() {
    let now = Instant::now();
    assert!(!hello_ack_due(None, now, ""));
    assert!(!hello_ack_due(None, now, "  "));
    assert!(hello_ack_due(None, now, "desktop"));
    for ms in [0, 1, 100, 1999] {
        assert!(!hello_ack_due(
            Some(now),
            now + Duration::from_millis(ms),
            "desktop"
        ));
    }
    assert!(hello_ack_due(
        Some(now),
        now + Duration::from_secs(2),
        "desktop"
    ));
    assert!(hello_ack_due(
        Some(now),
        now + Duration::from_secs(3),
        "desktop"
    ));
}

#[test]
#[ignore = "Requires explicit permission and exclusive USB: updates only the selected existing media package"]
fn p4_media_surface_hardware_sync_and_reenter() {
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let expected_board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let expected_version = std::env::var("P4_EXPECTED_VERSION").expect("explicit firmware");
    let package = PathBuf::from(std::env::var("P4_WIDGET_DIR").expect("explicit package"));
    let entry = crate::component_library::inspect(&package).expect("validate package");
    assert!(entry.valid, "{:?}", entry.validation_errors);
    let expected_id =
        std::env::var("P4_EXPECTED_WIDGET_ID").expect("explicit existing component ID");
    assert_eq!(entry.id, expected_id);
    assert!(
        entry.pc_extension.is_some(),
        "a declarative media package is required"
    );
    assert_eq!(
        entry.version,
        std::env::var("P4_EXPECTED_WIDGET_VERSION").expect("explicit component version")
    );
    // Pass the current component-specific controls explicitly; never infer
    // that an empty override map is safe for another user's installation.
    let bindings: HashMap<String, String> = serde_json::from_str(
        &std::env::var("P4_WIDGET_BINDINGS_JSON").expect("explicit preserved bindings"),
    )
    .unwrap();
    let usb = UsbSerialManager::new();
    usb.set_desktop_device_id("radio-surface-hil");
    usb.connect(&port, |_, _| {}).expect("exclusive USB");
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    assert_eq!(usb.status().board_device_id, expected_board);
    let command = |topic: &str, mut payload: serde_json::Value| {
        let request_id = format!("radio-hil-{}", uuid::Uuid::new_v4());
        payload["requestId"] = serde_json::json!(request_id);
        let (sender, receiver) = mpsc::channel();
        usb.device_response_waiters
            .lock()
            .unwrap()
            .push(DeviceResponseWaiter {
                request_id: request_id.clone(),
                response_topic: "protocol/ack".into(),
                sender,
            });
        let sent = usb.send_to_board(&expected_board, topic, &payload);
        let reply = receiver.recv_timeout(Duration::from_secs(3));
        usb.remove_device_response_waiter(&request_id, "protocol/ack");
        sent.expect("send display command");
        let reply = reply.expect("correlated display ACK");
        assert_eq!(reply["ok"], true, "{reply}");
    };
    let before = usb.query_diagnostics(&expected_board).unwrap();
    assert_eq!(
        before["runtime"]["firmware"].as_str(),
        Some(expected_version.as_str())
    );
    assert_eq!(before["runtime"]["imageState"], "valid");
    let media = usb
        .media_request(&expected_board, "media/query", serde_json::json!({}))
        .unwrap();
    assert!(
        !matches!(
            media["state"].as_str(),
            Some("playing" | "buffering" | "paused")
        ),
        "existing playback must remain untouched"
    );
    let config = usb.query_button_config(&expected_board).unwrap();
    let inventory = usb.query_widget_inventory(&expected_board).unwrap();
    let ids = |v: &serde_json::Value| -> HashSet<String> {
        assert_eq!(v["ok"], true);
        assert_eq!(v["complete"], true);
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let prior_ids = ids(&inventory);
    assert!(
        prior_ids.contains(&expected_id),
        "only update the authorized existing component"
    );
    let result = usb
        .install_widget_clawpkg(&expected_id, &package, &bindings, |file, total, bytes| {
            eprintln!("radio sync {file}/{total}, transferred={bytes}");
        })
        .expect("atomic component sync");
    let after_inventory = usb.query_widget_inventory(&expected_board).unwrap();
    assert_eq!(ids(&after_inventory), prior_ids);
    assert_eq!(after_inventory["activeWidgetId"], expected_id);
    for cycle in 0..10 {
        for page in ["main", "app"] {
            command("control/screen-page", serde_json::json!({"page":page}));
            thread::sleep(Duration::from_millis(400));
            let d = usb.query_diagnostics(&expected_board).unwrap();
            assert_eq!(d["runtime"]["screenPage"], page);
            assert_eq!(d["bootCount"], before["bootCount"]);
            assert_eq!(d["faultResetCount"], before["faultResetCount"]);
        }
        for _ in 0..2 {
            command("miniapp/event", serde_json::json!({"action":"media.queue"}));
            thread::sleep(Duration::from_millis(400));
            usb.media_request(&expected_board, "media/query", serde_json::json!({}))
                .unwrap();
        }
        eprintln!("radio render cycle {} passed", cycle + 1);
    }
    let final_state = usb.query_diagnostics(&expected_board).unwrap();
    assert_eq!(final_state["bootCount"], before["bootCount"]);
    assert_eq!(final_state["faultResetCount"], before["faultResetCount"]);
    assert_eq!(
        final_state["storage"]["activeAppearanceSlot"],
        before["storage"]["activeAppearanceSlot"]
    );
    let final_config = usb.query_button_config(&expected_board).unwrap();
    assert_eq!(final_config["config"], config["config"]);
    eprintln!("RADIO SURFACE PASS: files={}, catalogPreserved=true, globalButtonsPreserved=true, cycles=10, firmware={}, boot={}, faults={}, page={}", result.0, final_state["runtime"]["firmware"], final_state["bootCount"], final_state["faultResetCount"], final_state["runtime"]["screenPage"]);
}

#[test]
#[ignore = "Explicit approval: install three classic game surfaces; no firmware/audio/microphone"]
fn p4_classic_games_surface_hardware() {
    use base64::Engine;
    use serde_json::{json, Value};
    assert_eq!(
        std::env::var("PET_CLASSIC_GAMES_LIVE_TEST").as_deref(),
        Ok("1")
    );
    let root = PathBuf::from(std::env::var("P4_APP_PACKAGES").unwrap());
    let output = PathBuf::from(std::env::var("PET_CLASSIC_GAMES_REPORT_DIR").unwrap());
    std::fs::create_dir_all(&output).unwrap();
    let selected =
        std::env::var("P4_CLASSIC_GAME_IDS").unwrap_or("snake-turn,block-combo,flappy-bird".into());
    let ids: Vec<&str> = selected.split(',').collect();
    assert!(ids.iter().all(|id| matches!(
        *id,
        "snake-turn"
            | "block-combo"
            | "flappy-bird"
            | "bloomfrog_companion"
            | "two-key-pong"
            | "upcoming-todos"
            | "computer-status"
    )));
    if ids.iter().any(|id| {
        matches!(
            *id,
            "bloomfrog_companion" | "two-key-pong" | "upcoming-todos" | "computer-status"
        )
    }) {
        assert_eq!(
            std::env::var("PET_COMPANION_SURFACES_LIVE_TEST").as_deref(),
            Ok("1")
        );
    }
    for id in &ids {
        let e = crate::component_library::inspect(&root.join(id)).unwrap();
        assert!(e.valid, "{id}: {:?}", e.validation_errors);
    }
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, p| {
            if topic == "miniapp/state" || topic.starts_with("debug/") {
                let _ = tx.send((topic, p));
            }
        },
    )
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    let board = usb.status().board_device_id;
    assert_eq!(board, std::env::var("P4_EXPECTED_BOARD_ID").unwrap());
    assert_eq!(
        usb.status().capabilities["widgetGameSurface"],
        "p4-game-surface-v1"
    );
    if std::env::var("PET_COMPANION_SURFACES_LIVE_TEST").as_deref() == Ok("1") {
        assert_eq!(
            usb.status().capabilities["widgetSceneSurface"],
            "p4-scene-surface-v1"
        );
        assert_eq!(
            usb.status().capabilities["widgetDataSurface"],
            "p4-data-surface-v1"
        );
    }
    let before = usb.query_diagnostics(&board).unwrap();
    let keys = usb.query_button_config(&board).unwrap();
    assert_eq!(
        before["runtime"]["firmware"],
        std::env::var("P4_EXPECTED_FW").unwrap_or("0.7.88-p4".into())
    );
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let media = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(!matches!(
        media["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    std::fs::write(
        output.join("before.json"),
        serde_json::to_vec_pretty(
            &json!({"diagnostics":before,"inventory":inventory,"buttons":keys}),
        )
        .unwrap(),
    )
    .unwrap();
    let shown = |id: &str| {
        while rx.try_recv().is_ok() {}
        usb.send_to_board(&board, "miniapp/query", &json!({}))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Ok((topic, v)) = rx.recv_timeout(Duration::from_millis(100)) {
                if topic == "miniapp/state" && v["widgetId"] == id {
                    return v;
                }
            }
        }
        panic!("No state for {id}");
    };
    let capture = |id: &str| {
        while rx.try_recv().is_ok() {}
        usb.send_to_board(&board, "debug/screenshot", &json!({"fullResolution":true}))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        let mut identity = Value::Null;
        let mut data = Vec::new();
        let mut index = 0;
        while Instant::now() < until {
            let Ok((topic, p)) = rx.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            assert_ne!(topic, "debug/screenshot_error", "{p}");
            if topic == "debug/screenshot_begin" {
                assert_eq!(p["width"], 640);
                assert_eq!(p["height"], 480);
                assert_eq!(p["format"], "rgb565le");
                identity = p["id"].clone();
            } else if topic == "debug/screenshot_chunk" && p["id"] == identity {
                assert_eq!(p["index"], index);
                index += 1;
                data.extend(
                    base64::engine::general_purpose::STANDARD
                        .decode(p["data"].as_str().unwrap())
                        .unwrap(),
                );
            } else if topic == "debug/screenshot_end" && p["id"] == identity {
                assert_eq!(data.len(), 640 * 480 * 2);
                assert_eq!(p["chunks"], index);
                let mut hash = 2166136261u32;
                let mut image = image::RgbImage::new(640, 480);
                for (at, raw) in data.chunks_exact(2).enumerate() {
                    let px = u16::from_le_bytes([raw[0], raw[1]]);
                    hash = (hash ^ px as u32).wrapping_mul(16777619);
                    let (r, g, b) = ((px >> 11) as u8, ((px >> 5) & 63) as u8, (px & 31) as u8);
                    image.put_pixel(
                        at as u32 % 640,
                        at as u32 / 640,
                        image::Rgb([
                            (r << 3) | (r >> 2),
                            (g << 2) | (g >> 4),
                            (b << 3) | (b >> 2),
                        ]),
                    );
                }
                assert_eq!(p["checksum"], format!("{hash:08x}"));
                image.save(output.join(format!("{id}.png"))).unwrap();
                return;
            }
        }
        panic!("Screenshot timeout");
    };
    for (id, start, moves) in [
        (
            "snake-turn",
            "snake.start",
            vec!["snake.turn_left", "snake.turn_right"],
        ),
        (
            "block-combo",
            "blocks.start",
            vec![
                "blocks.left",
                "blocks.right",
                "blocks.rotate",
                "blocks.drop",
            ],
        ),
        ("flappy-bird", "flappy.flap", vec!["flappy.flap"]),
        (
            "bloomfrog_companion",
            "pet_pet",
            vec!["move_left", "move_right", "feed_pet"],
        ),
        ("two-key-pong", "start", vec!["shift_left", "shift_right"]),
        (
            "upcoming-todos",
            "first_page",
            vec!["next_page", "previous_page"],
        ),
        (
            "computer-status",
            "first_page",
            vec!["next_page", "previous_page"],
        ),
    ] {
        if !ids.contains(&id) {
            continue;
        }
        usb.install_widget_clawpkg(id, &root.join(id), &HashMap::new(), |f, n, b| {
            eprintln!("{id}: file {f}/{n}, {b} bytes")
        })
        .unwrap();
        usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
            .unwrap();
        thread::sleep(Duration::from_millis(800));
        capture(id);
        let event = |action| {
            usb.send_to_board(&board, "miniapp/event", &json!({"action":action}))
                .unwrap()
        };
        let classic = matches!(
            id,
            "snake-turn" | "block-combo" | "flappy-bird" | "two-key-pong"
        );
        if classic {
            assert_eq!(shown(id)["gameRunning"], false);
        }
        event(start);
        if classic {
            assert_eq!(shown(id)["gameRunning"], true);
        }
        if id == "bloomfrog_companion" {
            assert!(shown(id)["headline"].as_str().unwrap().contains("舒服"));
        }
        let first = shown(id);
        for action in moves {
            event(action);
            thread::sleep(Duration::from_millis(30));
        }
        thread::sleep(Duration::from_millis(400));
        let next = shown(id);
        if classic || id == "bloomfrog_companion" {
            assert!(
                next["gameRevision"].as_u64().unwrap() > first["gameRevision"].as_u64().unwrap()
            );
        } else {
            // Exercise the actual live-data protocol using explicitly marked test
            // rows in RAM only; never create user todos or publish dummy covers.
            let source = if id == "upcoming-todos" {
                "todos.upcoming"
            } else {
                "computer.status"
            };
            let rows:Vec<_>=(0..6).map(|i|json!({"id":format!("qa-{i}"),"label":format!("验收测试 {}",i+1),"value":"10-20 12:30","detail":if i%2==0{"未完成"}else{"已完成"},"meta":"","tone":if i%2==0{1}else{-1}})).collect();
            usb.send_widget_data(&board,&json!({"schema":1,"source":source,"date":"2026-10-20","ttlMs":10000,"status":"ok","message":"验收用临时数据，不写入用户记录","rows":rows})).unwrap();
            event("first_page");
            thread::sleep(Duration::from_millis(200));
            capture(&format!("{id}-test-rows"));
            let page1 = shown(id);
            event("next_page");
            let page2 = shown(id);
            assert_ne!(page1, page2, "data paging must change device state");
            event("previous_page");
            // Restore the real provider snapshot, never leave test data visible.
            let real = if id == "upcoming-todos" {
                crate::todos::snapshot()
            } else {
                crate::local_widget_data::computer_status()
            };
            usb.send_widget_data(&board, &serde_json::to_value(real).unwrap())
                .unwrap();
        }
        let d = usb.query_diagnostics(&board).unwrap();
        assert_eq!(d["bootCount"], before["bootCount"]);
        assert_eq!(d["faultResetCount"], before["faultResetCount"]);
        usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
            .unwrap();
        assert_eq!(
            usb.query_diagnostics(&board).unwrap()["runtime"]["screenPage"],
            "main"
        );
        eprintln!("PASS {id}: native display screenshot, start/actions/tick, exit and no reset");
    }
    let after = usb.query_diagnostics(&board).unwrap();
    let next = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(next["complete"], true);
    let installed = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<HashSet<_>>()
    };
    let mut expected = installed(&inventory);
    for id in &ids {
        expected.insert((*id).into());
    }
    assert_eq!(installed(&next), expected);
    assert_eq!(
        keys["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    std::fs::write(
        output.join("after.json"),
        serde_json::to_vec_pretty(&json!({"diagnostics":after,"inventory":next})).unwrap(),
    )
    .unwrap();
    eprintln!("PASS selected game surfaces {selected}; physical button/touch feel still requires manual verification.");
}

#[test]
#[ignore = "Explicit approval: refresh three classic tools only, no firmware/audio/microphone"]
fn p4_classic_tools_surface_hardware() {
    use serde_json::{json, Value};
    assert_eq!(
        std::env::var("PET_CLASSIC_TOOLS_LIVE_TEST").as_deref(),
        Ok("1")
    );
    let root = PathBuf::from(std::env::var("P4_APP_PACKAGES").unwrap());
    let ids = ["drink-reminder", "tomato-clock", "token-usage"];
    for id in ids {
        let e = crate::component_library::inspect(&root.join(id)).unwrap();
        assert!(e.valid, "{id}: {:?}", e.validation_errors);
        assert_eq!(e.id, id);
    }
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, payload| {
            if topic == "miniapp/state" {
                let _ = tx.send(payload);
            }
        },
    )
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    let board = usb.status().board_device_id;
    assert!(!board.is_empty());
    assert_eq!(
        usb.status().capabilities["widgetAppGraphics"],
        "p4-app-graphics-v1"
    );
    assert_eq!(
        usb.status().capabilities["widgetAppTypography"],
        "p4-app-type-v1"
    );
    let before = usb.query_diagnostics(&board).unwrap();
    let keys = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let media = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(
        !matches!(
            media["state"].as_str(),
            Some("playing" | "buffering" | "paused")
        ),
        "Do not interrupt audio"
    );
    let installed = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<HashSet<_>>()
    };
    let mut expected = installed(&inventory);
    for id in ids {
        expected.insert(id.into());
    }
    assert!(expected.len() <= inventory["maxInstalled"].as_u64().unwrap() as usize);
    if let Ok(dir) = std::env::var("PET_CLASSIC_TOOLS_REPORT_DIR") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            Path::new(&dir).join("before.json"),
            serde_json::to_vec_pretty(
                &json!({"diagnostics":before,"inventory":inventory,"buttons":keys}),
            )
            .unwrap(),
        )
        .unwrap();
    }
    let shown = |id: &str| {
        while rx.try_recv().is_ok() {}
        usb.send_to_board(&board, "miniapp/query", &json!({}))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if let Ok(v) = rx.recv_timeout(Duration::from_millis(100)) {
                if v["widgetId"] == id {
                    return v;
                }
            }
        }
        panic!("No current state for {id}");
    };
    let event = |a| {
        usb.send_to_board(&board, "miniapp/event", &json!({"action":a}))
            .unwrap()
    };
    for id in ids {
        usb.install_widget_clawpkg(id, &root.join(id), &HashMap::new(), |f, n, b| {
            eprintln!("{id}: file {f}/{n}, {b} bytes")
        })
        .unwrap();
        usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
            .unwrap();
        thread::sleep(Duration::from_millis(700));
        assert!(!shown(id)["headline"].as_str().unwrap_or("").is_empty());
        match id {
            "drink-reminder" => {
                event("reminder.pause_resume");
                assert_eq!(shown(id)["metricUnit"], "继续提醒");
                event("reminder.pause_resume");
                assert_eq!(shown(id)["metricUnit"], "暂停提醒");
                // Don't fabricate a drink acknowledgement in the user's counters.
                event("reminder.switch_view");
                assert_eq!(shown(id)["metricLabel"], "本次使用已记录");
                event("reminder.switch_view");
                assert_eq!(shown(id)["metricLabel"], "距离下次提醒");
            }
            "tomato-clock" => {
                event("tomato.start_pause");
                assert_eq!(shown(id)["metricUnit"], "继续专注");
                event("tomato.skip_phase");
                let v = shown(id);
                assert_eq!(v["badge"], "0");
                assert_eq!(v["metricUnit"], "暂停休息");
                event("tomato.skip_phase");
                assert_eq!(shown(id)["metricUnit"], "暂停专注");
            }
            _ => {
                event("stats.show_input");
                assert_eq!(shown(id)["metricLabel"], "输入 Token");
                event("stats.show_output");
                assert_eq!(shown(id)["metricLabel"], "输出 Token");
                event("stats.show_total");
                assert_eq!(shown(id)["metricLabel"], "总 Token");
            }
        }
        let d = usb.query_diagnostics(&board).unwrap();
        assert_eq!(d["bootCount"], before["bootCount"]);
        assert_eq!(d["faultResetCount"], before["faultResetCount"]);
        assert_eq!(d["runtime"]["screenPage"], "app");
        eprintln!("PASS {id}: installed/rendered/action state confirmed");
    }
    let after = usb.query_diagnostics(&board).unwrap();
    let next = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(next["complete"], true);
    assert_eq!(installed(&next), expected);
    assert_eq!(
        keys["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    if let Ok(dir) = std::env::var("PET_CLASSIC_TOOLS_REPORT_DIR") {
        std::fs::write(
            Path::new(&dir).join("after.json"),
            serde_json::to_vec_pretty(&json!({"diagnostics":after,"inventory":next})).unwrap(),
        )
        .unwrap();
    }
    eprintln!("PASS three classic tools; other inventory, appearance, global controls and boot count preserved. Physical touch and perceived image quality require user verification.");
}

#[test]
#[ignore = "Explicit device approval: sync one authored Hachimi sample, preserve other components and global controls"]
fn p4_app_graphics_hardware_sample() {
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let dir = PathBuf::from(std::env::var("P4_WIDGET_DIR").expect("explicit package"));
    let entry = crate::component_library::inspect(&dir).unwrap();
    assert!(entry.valid, "{:?}", entry.validation_errors);
    assert!(matches!(
        entry.id.as_str(),
        "hachimi-home" | "hachimi-garden"
    ));
    let usb = UsbSerialManager::new();
    usb.set_desktop_device_id("app-graphics-hil");
    usb.connect(&port, |_, _| {}).unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    assert_eq!(usb.status().board_device_id, board);
    assert_eq!(
        usb.status().capabilities["widgetAppGraphics"],
        "p4-app-graphics-v1"
    );
    let before = usb.query_diagnostics(&board).unwrap();
    let config = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let ids: HashSet<String> = inventory["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().into())
        .collect();
    let media = usb
        .media_request(&board, "media/query", serde_json::json!({}))
        .unwrap();
    assert!(!matches!(
        media["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    usb.install_widget_clawpkg(&entry.id, &dir, &HashMap::new(), |file, total, bytes| {
        eprintln!("app sync {file}/{total}: {bytes} bytes");
    })
    .unwrap();
    usb.send_to_board(
        &board,
        "control/screen-page",
        &serde_json::json!({"page":"app"}),
    )
    .unwrap();
    thread::sleep(Duration::from_secs(3));
    let after = usb.query_diagnostics(&board).unwrap();
    let next = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(next["complete"], true);
    let next_ids: HashSet<String> = next["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().into())
        .collect();
    assert_eq!(
        next_ids,
        ids.union(&HashSet::from([entry.id.clone()]))
            .cloned()
            .collect()
    );
    assert_eq!(before["bootCount"], after["bootCount"]);
    assert_eq!(before["faultResetCount"], after["faultResetCount"]);
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    assert_eq!(
        config["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    eprintln!(
        "APP GRAPHICS SAMPLE PASS; original catalog/appearance/global controls preserved; no reset"
    );
}

#[test]
#[ignore = "Explicit approval: sync weather only, real forecast, isolated city settings, no firmware/audio/microphone"]
fn p4_weather_resource_package_hardware() {
    use serde_json::{json, Value};
    assert_eq!(std::env::var("PET_WEATHER_LIVE_TEST").as_deref(), Ok("1"));
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit connected port");
    let package = PathBuf::from(std::env::var("P4_WIDGET_DIR").expect("explicit weather package"));
    let entry = crate::component_library::inspect(&package).unwrap();
    assert!(entry.valid, "{:?}", entry.validation_errors);
    assert_eq!(entry.id, "hachimi-weather");
    let storage = tempfile::tempdir().unwrap();
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    usb.connect(&port, move |topic, payload| {
        if matches!(
            topic.as_str(),
            "app/event" | "miniapp/state" | "protocol/ack"
        ) {
            let _ = tx.send((topic, payload));
        }
    })
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    let board = usb.status().board_device_id;
    assert!(!board.is_empty());
    assert_eq!(usb.status().capabilities["widgetAppHost"], "p4-app-host-v1");
    let before = usb.query_diagnostics(&board).unwrap();
    let buttons = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let ids = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<HashSet<_>>()
    };
    let media = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(
        !matches!(
            media["state"].as_str(),
            Some("playing" | "buffering" | "paused")
        ),
        "do not interrupt active audio"
    );
    if std::env::var("P4_WEATHER_ALREADY_INSTALLED").as_deref() != Ok("1") {
        usb.install_widget_clawpkg(
            "hachimi-weather",
            &package,
            &HashMap::new(),
            |file, total, bytes| eprintln!("weather sync {file}/{total}: {bytes} bytes"),
        )
        .unwrap();
    } else {
        assert!(
            inventory["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["id"] == "hachimi-weather" && i["active"] == true),
            "reuse only the previously confirmed active weather install"
        );
    }
    let request =
        |input| crate::component_app::test_request(&package, storage.path(), input, &usb).unwrap();
    let mut latest = Value::Null;
    let mut seen = HashSet::new();
    let mut pump = |seconds: u64| {
        usb.send_to_board(&board, "miniapp/query", &json!({}))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(seconds);
        let mut queried = Instant::now();
        while Instant::now() < until {
            if queried.elapsed() > Duration::from_millis(400) {
                usb.send_to_board(&board, "miniapp/query", &json!({}))
                    .unwrap();
                queried = Instant::now();
            }
            let Ok((topic, p)) = rx.recv_timeout(Duration::from_millis(40)) else {
                continue;
            };
            if topic == "miniapp/state" && p["widgetId"] == "hachimi-weather" {
                latest = p;
                continue;
            }
            // A new input intentionally invalidates an in-flight older status
            // reply. Assert final displayed state below, not every raced ACK.
            if topic == "protocol/ack" && p["requestTopic"] == "app/snapshot" && p["ok"] == false {
                eprintln!("weather snapshot ACK rejected (checking converged state): {p}");
            }
            if topic != "app/event" || p["componentId"] != "hachimi-weather" || p["visible"] != true
            {
                continue;
            }
            assert_eq!(p["boardDeviceId"], board);
            if !seen.insert(format!("{}:{}", p["instance"], p["sequence"])) {
                continue;
            }
            // Only this weather package's declared actions; never microphone or task dispatch.
            let action = p["action"].as_str().unwrap_or("status");
            assert!(matches!(
                action,
                "status"
                    | "host.choose"
                    | "host.previous"
                    | "host.next"
                    | "host.primary"
                    | "host.secondary"
                    | "host.details"
            ));
            let result = request(if action == "status" {
                json!({"operation":"status"})
            } else {
                json!({"operation":"action","action":action})
            });
            usb.send_app_snapshot(&board,&json!({"componentId":"hachimi-weather","instance":p["instance"],"sequence":p["sequence"],"values":result["values"]})).unwrap();
        }
        latest.clone()
    };
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    for (city, lat, lon) in [
        ("北京", 39.904, 116.407),
        ("上海", 31.230, 121.474),
        ("北京", 39.904, 116.407),
    ] {
        request(json!({"operation":"configure","city":{"city":city,"lat":lat,"lon":lon}}));
        let state = pump(30);
        assert!(
            state["eyebrow"].as_str().unwrap_or("").contains(city),
            "device did not receive selected city: {}",
            state["eyebrow"]
        );
        assert!(
            state["metricValue"].as_str().unwrap_or("").contains("°C"),
            "real forecast not displayed: {}",
            state["headline"]
        );
        eprintln!("PASS selected {city}: real forecast + correlated device snapshot");
    }
    for (action, headline) in [("host.choose", "北京"), ("host.next", "上海")] {
        usb.send_to_board(&board, "miniapp/event", &json!({"action":action}))
            .unwrap();
        let shown = pump(2);
        assert_eq!(shown["headline"], headline);
        assert_eq!(shown["eyebrow"], "北京 · 切换");
    }
    usb.send_to_board(&board, "miniapp/event", &json!({"action":"host.secondary"}))
        .unwrap();
    pump(2);
    assert_eq!(
        request(json!({"operation":"status"}))["state"]["city"]["city"],
        "北京"
    );
    for action in ["host.choose", "host.next", "host.primary"] {
        usb.send_to_board(&board, "miniapp/event", &json!({"action":action}))
            .unwrap();
        pump(2);
    }
    assert_eq!(
        request(json!({"operation":"status"}))["state"]["city"]["city"],
        "上海"
    );
    assert_eq!(pump(2)["eyebrow"], "上海 · 切换");
    request(json!({"operation":"configure","city":{"city":"北京","lat":39.904,"lon":116.407}}));
    pump(2);
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
        .unwrap();
    pump(1);
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    assert!(pump(4)["eyebrow"].as_str().unwrap_or("").contains("北京"));
    let after = usb.query_diagnostics(&board).unwrap();
    let next = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(next["complete"], true);
    let mut expected = ids(&inventory);
    expected.insert("hachimi-weather".into());
    assert_eq!(ids(&next), expected);
    assert_eq!(before["bootCount"], after["bootCount"]);
    assert_eq!(before["faultResetCount"], after["faultResetCount"]);
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    assert_eq!(
        buttons["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
        .unwrap();
    eprintln!("PASS weather-only sync; Beijing/Shanghai/Beijing; device picker cancel/confirm; exit/reentry; original catalog/appearance/buttons preserved; no user city files changed; physical touch still requires user verification");
}

#[test]
#[ignore = "Explicit approval: sync knowledge only; no firmware, microphone, speech or other components"]
fn p4_knowledge_library_hardware() {
    use serde_json::{json, Value};
    assert_eq!(std::env::var("PET_KNOWLEDGE_LIVE_TEST").as_deref(), Ok("1"));
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit connected port");
    let package = PathBuf::from(std::env::var("PET_KNOWLEDGE_PACKAGE").expect("knowledge package"));
    let entry = crate::component_library::inspect(&package).unwrap();
    assert!(entry.valid, "{:?}", entry.validation_errors);
    assert_eq!(entry.id, "hachimi-learn");
    let storage = tempfile::tempdir().unwrap();
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    usb.connect(&port, move |topic, payload| {
        if matches!(
            topic.as_str(),
            "app/event" | "miniapp/state" | "protocol/ack"
        ) {
            let _ = tx.send((topic, payload));
        }
    })
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            let b = self.0.status().board_device_id;
            let _ = self
                .0
                .send_to_board(&b, "control/screen-page", &json!({"page":"main"}));
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    let board = usb.status().board_device_id;
    assert!(!board.is_empty());
    assert_eq!(usb.status().capabilities["widgetAppHost"], "p4-app-host-v1");
    let before = usb.query_diagnostics(&board).unwrap();
    let buttons = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let ids = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<HashSet<_>>()
    };
    let media = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(
        !matches!(
            media["state"].as_str(),
            Some("playing" | "buffering" | "paused")
        ),
        "do not interrupt active audio"
    );
    usb.install_widget_clawpkg(
        "hachimi-learn",
        &package,
        &HashMap::new(),
        |file, total, bytes| eprintln!("knowledge sync {file}/{total}: {bytes} bytes"),
    )
    .unwrap();
    let request =
        |input| crate::component_app::test_request(&package, storage.path(), input, &usb).unwrap();
    let mut latest = Value::Null;
    let mut seen = HashSet::new();
    let mut pump = |seconds: u64| {
        let until = Instant::now() + Duration::from_secs(seconds);
        let mut queried = Instant::now() - Duration::from_secs(1);
        while Instant::now() < until {
            if queried.elapsed() > Duration::from_millis(400) {
                usb.send_to_board(&board, "miniapp/query", &json!({}))
                    .unwrap();
                queried = Instant::now();
            }
            let Ok((topic, p)) = rx.recv_timeout(Duration::from_millis(40)) else {
                continue;
            };
            if topic == "miniapp/state" && p["widgetId"] == "hachimi-learn" {
                latest = p;
                continue;
            }
            if topic != "app/event" || p["componentId"] != "hachimi-learn" || p["visible"] != true {
                continue;
            }
            assert_eq!(p["boardDeviceId"], board);
            if !seen.insert(format!("{}:{}", p["instance"], p["sequence"])) {
                continue;
            }
            let action = p["action"].as_str().unwrap_or("status");
            // Speech is not authorized in this acceptance; never call it.
            assert!(
                matches!(
                    action,
                    "status"
                        | "host.primary"
                        | "host.secondary"
                        | "host.previous"
                        | "host.next"
                        | "host.favorite"
                ),
                "speech excluded"
            );
            let result = request(if action == "status" {
                json!({"operation":"status"})
            } else {
                json!({"operation":"action","action":action})
            });
            usb.send_app_snapshot(&board,&json!({"componentId":"hachimi-learn","instance":p["instance"],"sequence":p["sequence"],"values":result["values"]})).unwrap();
        }
        latest.clone()
    };
    let event = |action: &str| {
        usb.send_to_board(&board, "miniapp/event", &json!({"action":action}))
            .unwrap()
    };
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    pump(4);
    let initial = request(json!({"operation":"status"}));
    let pages = initial["knowledge"]["pages"].as_u64().unwrap();
    let title = initial["values"]["headline"].clone();
    for page in 0..pages {
        if page > 0 {
            event("host.next");
        }
        let shown = pump(2);
        let expected = request(json!({"operation":"status"}));
        assert_eq!(shown["headline"], title);
        assert_eq!(shown["note"], expected["values"]["note"]);
        assert_eq!(shown["footer"], expected["values"]["footer"]);
        assert_eq!(shown["badge"], expected["values"]["badge"]);
    }
    event("host.next");
    pump(2);
    assert_eq!(
        request(json!({"operation":"status"}))["knowledge"]["page"],
        pages - 1
    );
    for _ in 0..10 {
        let prior = request(json!({"operation":"status"}));
        event("host.secondary");
        pump(2);
        event("host.next");
        pump(2);
        event("host.primary");
        let shown = pump(2);
        let selected = request(json!({"operation":"status"}));
        assert_ne!(
            selected["knowledge"]["category"],
            prior["knowledge"]["category"]
        );
        assert_eq!(selected["knowledge"]["page"], 0);
        assert_eq!(shown["eyebrow"], selected["values"]["eyebrow"]);
        assert_eq!(shown["headline"], selected["values"]["headline"]);
        eprintln!(
            "PASS device category {}, article {}, pages {}",
            selected["knowledge"]["category"],
            selected["knowledge"]["current"]["id"],
            selected["knowledge"]["pages"]
        );
    }
    let before_cancel = request(json!({"operation":"status"}));
    event("host.secondary");
    pump(2);
    event("host.next");
    pump(2);
    event("host.secondary");
    pump(2);
    assert_eq!(
        request(json!({"operation":"status"}))["knowledge"]["current"]["id"],
        before_cancel["knowledge"]["current"]["id"]
    );
    event("host.primary");
    pump(2);
    let final_state = request(json!({"operation":"status"}));
    assert_ne!(
        final_state["knowledge"]["current"]["id"],
        before_cancel["knowledge"]["current"]["id"]
    );
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
        .unwrap();
    pump(1);
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    let reentry = pump(3);
    assert_eq!(reentry["headline"], final_state["values"]["headline"]);
    let after = usb.query_diagnostics(&board).unwrap();
    let next = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(next["complete"], true);
    let mut expected = ids(&inventory);
    expected.insert("hachimi-learn".into());
    assert_eq!(ids(&next), expected);
    assert_eq!(before["bootCount"], after["bootCount"]);
    assert_eq!(before["faultResetCount"], after["faultResetCount"]);
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    assert_eq!(
        buttons["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    assert!(!crate::component_audio::playing("hachimi-learn"));
    eprintln!("PASS knowledge-only sync, ten category loop, random/confirm/cancel, complete article pages, exit/reentry; no resets, firmware, speech or user-save changes. Physical touch/visual quality still require user verification.");
}

#[test]
#[ignore = "Explicit approval: journey-only device selection; isolated progress, no audio/firmware"]
fn p4_journey_device_selection_hardware() {
    use serde_json::{json, Value};
    assert_eq!(std::env::var("PET_JOURNEY_LIVE_TEST").as_deref(), Ok("1"));
    let package = PathBuf::from(std::env::var("PET_JOURNEY_PACKAGE").unwrap());
    let entry = crate::component_library::inspect(&package).unwrap();
    assert!(entry.valid);
    assert_eq!(entry.id, "hachimi-travel");
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    let (frame_tx, frame_rx) = mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, payload| {
            if topic.starts_with("debug/") {
                let _ = frame_tx.send((topic.clone(), payload.clone()));
            }
            if matches!(topic.as_str(), "app/event" | "miniapp/state") {
                let _ = tx.send((topic, payload));
            }
        },
    )
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            let b = self.0.status().board_device_id;
            let _ = self
                .0
                .send_to_board(&b, "control/screen-page", &json!({"page":"main"}));
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    let board = usb.status().board_device_id;
    let before = usb.query_diagnostics(&board).unwrap();
    let buttons = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let media = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(!matches!(
        media["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    usb.install_widget_clawpkg("hachimi-travel", &package, &HashMap::new(), |_, _, _| {})
        .unwrap();
    let storage = tempfile::tempdir().unwrap();
    let mut seen = HashSet::new();
    let mut shown = Value::Null;
    let request =
        |input| crate::component_app::test_request(&package, storage.path(), input, &usb).unwrap();
    let mut pump = || {
        let until = Instant::now() + Duration::from_millis(1600);
        let mut queried = Instant::now() - Duration::from_secs(1);
        while Instant::now() < until {
            if queried.elapsed() > Duration::from_millis(300) {
                usb.send_to_board(&board, "miniapp/query", &json!({}))
                    .unwrap();
                queried = Instant::now();
            }
            let Ok((topic, p)) = rx.recv_timeout(Duration::from_millis(40)) else {
                continue;
            };
            if topic == "miniapp/state" && p["widgetId"] == "hachimi-travel" {
                shown = p;
                continue;
            }
            if topic != "app/event" || p["componentId"] != "hachimi-travel" || p["visible"] != true
            {
                continue;
            }
            if !seen.insert(format!("{}:{}", p["instance"], p["sequence"])) {
                continue;
            }
            let action = p["action"].as_str().unwrap_or("status");
            assert!(matches!(
                action,
                "status" | "host.primary" | "host.secondary" | "host.previous" | "host.next"
            ));
            let result = request(if action == "status" {
                json!({"operation":"status"})
            } else {
                json!({"operation":"action","action":action})
            });
            usb.send_app_snapshot(&board,&json!({"componentId":"hachimi-travel","instance":p["instance"],"sequence":p["sequence"],"values":result["values"]})).unwrap();
        }
        shown.clone()
    };
    let event = |action| {
        usb.send_to_board(&board, "miniapp/event", &json!({"action":action}))
            .unwrap()
    };
    let capture = |index: usize| {
        use base64::Engine;
        let Ok(folder) = std::env::var("PET_JOURNEY_REPORT_DIR") else {
            return;
        };
        std::fs::create_dir_all(&folder).unwrap();
        while frame_rx.try_recv().is_ok() {}
        usb.send_to_board(&board, "debug/screenshot", &json!({"fullResolution":true}))
            .unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        let mut identity = Value::Null;
        let mut bytes = Vec::new();
        let mut sequence = 0;
        while Instant::now() < until {
            let Ok((topic, p)) = frame_rx.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            assert_ne!(topic, "debug/screenshot_error", "{p}");
            if topic == "debug/screenshot_begin" {
                assert_eq!(p["width"], 640);
                assert_eq!(p["height"], 480);
                assert_eq!(p["format"], "rgb565le");
                identity = p["id"].clone();
            } else if topic == "debug/screenshot_chunk" && p["id"] == identity {
                assert_eq!(p["index"], sequence);
                sequence += 1;
                bytes.extend(
                    base64::engine::general_purpose::STANDARD
                        .decode(p["data"].as_str().unwrap())
                        .unwrap(),
                );
            } else if topic == "debug/screenshot_end" && p["id"] == identity {
                assert_eq!(bytes.len(), 640 * 480 * 2);
                assert_eq!(p["chunks"], sequence);
                let mut hash = 2166136261u32;
                let mut image = image::RgbImage::new(640, 480);
                for (at, raw) in bytes.chunks_exact(2).enumerate() {
                    let px = u16::from_le_bytes([raw[0], raw[1]]);
                    hash = (hash ^ px as u32).wrapping_mul(16777619);
                    let (r, g, b) = ((px >> 11) as u8, ((px >> 5) & 63) as u8, (px & 31) as u8);
                    image.put_pixel(
                        at as u32 % 640,
                        at as u32 / 640,
                        image::Rgb([
                            (r << 3) | (r >> 2),
                            (g << 2) | (g >> 4),
                            (b << 3) | (b >> 2),
                        ]),
                    );
                }
                assert_eq!(p["checksum"], format!("{hash:08x}"));
                image
                    .save(Path::new(&folder).join(format!("postcard-{index}.png")))
                    .unwrap();
                return;
            }
        }
        panic!("Travel screenshot timed out");
    };
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    pump();
    assert_eq!(pump()["headline"], "风铃海岸");
    event("host.secondary");
    for (index, title) in ["风铃海岸", "苔藓森林", "云朵山丘", "星光小镇"]
        .into_iter()
        .enumerate()
    {
        let card = pump();
        assert_eq!(card["headline"], title);
        assert_eq!(card["eyebrow"], "默认明信片 · 目的地预览");
        assert!(card["note"].as_str().unwrap().chars().count() > 20);
        assert_eq!(card["metricValue"], "已带回 0/4");
        capture(index);
        event("host.next");
    }
    pump();
    event("host.secondary");
    pump();
    let empty = request(json!({"operation":"status"}));
    assert_eq!(empty["state"]["visits"], 0);
    assert_eq!(empty["state"]["favorites"], json!([]));
    event("host.next");
    assert_eq!(pump()["headline"], "苔藓森林");
    event("host.primary");
    pump();
    let trip = request(json!({"operation":"status"}))["state"]["trip"].clone();
    assert_eq!(trip["id"], "forest");
    event("host.next");
    assert_eq!(pump()["headline"], "云朵山丘");
    assert_eq!(
        request(json!({"operation":"status"}))["state"]["selected"],
        1
    );
    event("host.secondary");
    assert_eq!(pump()["headline"], "苔藓森林");
    assert_eq!(
        request(json!({"operation":"status"}))["state"]["selected"],
        1
    );
    event("host.next");
    pump();
    event("host.primary");
    let current = pump();
    assert_eq!(current["headline"], "苔藓森林");
    assert!(current["note"].as_str().unwrap().contains("云朵山丘"));
    let saved = request(json!({"operation":"status"}));
    assert_eq!(saved["state"]["trip"], trip);
    assert_eq!(saved["state"]["selected"], 2);
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
        .unwrap();
    pump();
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    assert_eq!(pump()["headline"], "苔藓森林");
    assert_eq!(
        request(json!({"operation":"status"}))["state"]["trip"],
        trip
    );
    let after = usb.query_diagnostics(&board).unwrap();
    let next = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(next["complete"], true);
    let ids = |v: &Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect::<HashSet<_>>()
    };
    let mut expected = ids(&inventory);
    expected.insert("hachimi-travel".into());
    assert_eq!(ids(&next), expected);
    assert_eq!(before["bootCount"], after["bootCount"]);
    assert_eq!(before["faultResetCount"], after["faultResetCount"]);
    assert_eq!(
        buttons["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    eprintln!("PASS device destination selection, departure, active trip candidate cancel/confirm, no timer restart, exit/reentry, other widget inventory and keys preserved; isolated progress, no firmware/audio. Physical touch still requires manual verification.");
}

#[test]
#[ignore = "Explicit approval and prior notice: knowledge automatic speech; no microphone or firmware"]
fn p4_knowledge_autoread_hardware() {
    use serde_json::{json, Value};
    assert_eq!(
        std::env::var("PET_KNOWLEDGE_AUDIO_TEST").as_deref(),
        Ok("1")
    );
    let package = PathBuf::from(std::env::var("PET_KNOWLEDGE_PACKAGE").unwrap());
    let entry = crate::component_library::inspect(&package).unwrap();
    assert!(entry.valid);
    assert_eq!(entry.id, "hachimi-learn");
    let config = PathBuf::from(std::env::var("P4_SERVICE_CONFIG").unwrap());
    #[cfg(target_os = "macos")]
    crate::volcengine_asr::configure_storage_dir(config.clone()).unwrap();
    crate::voice_chat_settings::configure_storage_dir(config).unwrap();
    let volume = (crate::voice_chat_settings::realtime_volume()
        .unwrap()
        .clamp(0.0, 0.35)
        * 100.0) as u32;
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    usb.connect(
        &std::env::var("P4_SERIAL_PORT").unwrap(),
        move |topic, payload| {
            crate::component_audio::observe(&topic, &payload);
            if topic == "app/event" {
                if let Some(id) = payload["componentId"].as_str() {
                    crate::component_audio::heartbeat(id, payload["visible"] == true);
                }
                let _ = tx.send(payload);
            }
        },
    )
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            crate::component_audio::stop(Some("hachimi-learn"));
            let b = self.0.status().board_device_id;
            let _ = self
                .0
                .send_to_board(&b, "control/screen-page", &json!({"page":"main"}));
            thread::sleep(Duration::from_millis(1500));
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    let board = usb.status().board_device_id;
    let prior = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(!matches!(
        prior["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    let before = usb.query_diagnostics(&board).unwrap();
    let buttons = usb.query_button_config(&board).unwrap();
    usb.install_widget_clawpkg("hachimi-learn", &package, &HashMap::new(), |_, _, _| {})
        .unwrap();
    let storage = tempfile::tempdir().unwrap();
    let mut narration = crate::knowledge_narration::Narration::default();
    let mut seen = HashSet::new();
    let mut starts = 0;
    let mut visible = false;
    let mut epoch = 0;
    let mut article = Value::Null;
    let mut pump = |ms: u64| {
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            let Ok(p) = rx.recv_timeout(Duration::from_millis(40)) else {
                continue;
            };
            if p["componentId"] != "hachimi-learn" {
                continue;
            }
            let now = p["visible"] == true;
            if now != visible {
                epoch += 1;
                visible = now;
            }
            if !visible {
                continue;
            }
            let action = p["action"].as_str().unwrap_or("status");
            if action != "status" && !seen.insert(format!("{}:{}", p["instance"], p["sequence"])) {
                continue;
            }
            assert!(
                matches!(action, "status" | "host.primary"),
                "only approved test actions"
            );
            let result = crate::component_app::test_request(
                &package,
                storage.path(),
                if action == "status" {
                    json!({"operation":"status"})
                } else {
                    json!({"operation":"action","action":action})
                },
                &usb,
            )
            .unwrap();
            article = result["knowledge"]["current"]["id"].clone();
            let audio = crate::component_audio::status("hachimi-learn");
            assert_ne!(audio["phase"], "error", "{}", audio["error"]);
            if let Some(text) =
                narration.next(epoch, &result, audio["phase"].as_str().unwrap_or("idle"))
            {
                crate::component_audio::start(
                    "hachimi-learn",
                    &usb,
                    crate::component_audio::Source::Speech(text),
                    volume,
                )
                .unwrap();
                starts += 1;
                eprintln!("AUTO NARRATION segment start {starts}");
            }
            usb.send_app_snapshot(&board,&json!({"componentId":"hachimi-learn","instance":p["instance"],"sequence":p["sequence"],"values":result["values"]})).unwrap();
        }
        (
            starts,
            article.clone(),
            crate::component_audio::status("hachimi-learn")["phase"].clone(),
        )
    };
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(110);
    let first = loop {
        let s = pump(250);
        assert!(
            Instant::now() < deadline,
            "no automatic sequential playback"
        );
        if s.0 >= 2 && s.2 == "playing" {
            break s;
        }
    };
    assert_eq!(first.0, 2, "polling must not duplicate active speech");
    eprintln!("PASS automatic entry and natural completion advanced to second segment");
    usb.send_to_board(&board, "miniapp/event", &json!({"action":"host.primary"}))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(45);
    loop {
        let s = pump(250);
        assert!(Instant::now() < deadline, "new article did not play");
        if s.1 != first.1 && s.2 == "playing" {
            assert_eq!(s.0, 3);
            break;
        }
    }
    pump(1500);
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
        .unwrap();
    pump(2500);
    assert!(!crate::component_audio::playing("hachimi-learn"));
    let stopped = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(!matches!(
        stopped["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    assert_eq!(pump(3000).0, 3, "exit must not restart speech");
    let after = usb.query_diagnostics(&board).unwrap();
    assert_eq!(before["bootCount"], after["bootCount"]);
    assert_eq!(before["faultResetCount"], after["faultResetCount"]);
    assert_eq!(
        buttons["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    eprintln!("PASS device entry auto-read, bounded sequential speech, random changes article, exact-session exit stop without replay; no microphone/firmware/user-save changes. Uses production host requests + narration/audio modules, not desktop UI.");
}

#[test]
#[ignore = "Explicit approval: install eight retained Hachimi components without removing existing data"]
fn p4_hachimi_all_packages_hardware() {
    let root = PathBuf::from(std::env::var("P4_APP_PACKAGES").expect("explicit package root"));
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let ids = [
        "hachimi-garden",
        "hachimi-travel",
        "hachimi-weather",
        "hachimi-notes",
        "hachimi-learn",
        "hachimi-sounds",
        "hachimi-break",
        "hachimi-home",
    ];
    // Preflight every package before any write.
    let entries: Vec<_> = ids
        .iter()
        .map(|id| {
            let e = crate::component_library::inspect(&root.join(id)).unwrap();
            assert!(e.valid, "{id}: {:?}", e.validation_errors);
            assert_eq!(&e.id, id);
            e
        })
        .collect();
    let usb = UsbSerialManager::new();
    usb.set_desktop_device_id("hachimi-hil");
    usb.connect(&port, |_, _| {}).unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    assert_eq!(usb.status().board_device_id, board);
    assert_eq!(
        usb.status().capabilities["widgetAppInteraction"],
        "p4-app-interaction-v1"
    );
    let before = usb.query_diagnostics(&board).unwrap();
    let config = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let mut expected: HashSet<String> = inventory["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().into())
        .collect();
    for id in ids {
        expected.insert(id.into());
    }
    assert!(expected.len() <= inventory["maxInstalled"].as_u64().unwrap() as usize);
    for e in entries {
        eprintln!("INSTALL {}", e.id);
        usb.install_widget_clawpkg(&e.id, &root.join(&e.id), &HashMap::new(), |_, _, _| {})
            .unwrap();
        usb.send_to_board(
            &board,
            "control/screen-page",
            &serde_json::json!({"page":"app"}),
        )
        .unwrap();
        thread::sleep(Duration::from_secs(2));
        let after = usb.query_diagnostics(&board).unwrap();
        assert_eq!(before["bootCount"], after["bootCount"]);
        assert_eq!(before["faultResetCount"], after["faultResetCount"]);
        assert_eq!(after["runtime"]["screenPage"], "app");
    }
    let after = usb.query_diagnostics(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(inventory["complete"], true);
    let actual: HashSet<String> = inventory["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().into())
        .collect();
    assert_eq!(actual, expected);
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    assert_eq!(
        config["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    eprintln!("PASS: ten packages installed/rendered without resets; {} total entries, original appearance and global buttons preserved. Host services NOT verified by this test.",actual.len());
}

#[test]
#[ignore = "Explicit device acceptance: eight retained components, short speaker test, NO microphone or external task dispatch"]
fn p4_hachimi_acceptance_without_microphone() {
    use serde_json::{json, Value};
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let root = PathBuf::from(std::env::var("P4_APP_PACKAGES").expect("explicit packages"));
    let storage = tempfile::tempdir().unwrap();
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    usb.connect(&port, move |topic, payload| {
        crate::component_audio::observe(&topic, &payload);
        if topic == "app/event" {
            if let Some(id) = payload["componentId"].as_str() {
                crate::component_audio::heartbeat(id, payload["visible"] == true);
            }
        }
        if matches!(
            topic.as_str(),
            "app/event" | "miniapp/state" | "protocol/ack"
        ) {
            let _ = tx.send((topic, payload));
        }
    })
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            crate::component_audio::stop(None);
            thread::sleep(Duration::from_millis(1500));
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    assert_eq!(usb.status().board_device_id, board);
    let before = usb.query_diagnostics(&board).unwrap();
    let config = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    let prior = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(!matches!(
        prior["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    let mut latest = Value::Null;
    let mut seen = HashSet::new();
    // Hardware requests pass through production declaration/authorization/storage/application logic.
    // Only the desktop UI notification is deliberately unavailable; recording is never invoked.
    let mut pump = |id: &str, ms: u64, respond: bool| {
        let deadline = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < deadline {
            let Ok((topic, p)) = rx.recv_timeout(Duration::from_millis(40)) else {
                continue;
            };
            if topic == "miniapp/state" && p["widgetId"] == id {
                latest = p;
                continue;
            }
            if topic == "protocol/ack" && p["requestTopic"] == "app/snapshot" {
                assert_ne!(p["ok"], false, "snapshot rejected: {p}");
            }
            if topic != "app/event" || p["componentId"] != id || p["visible"] != true || !respond {
                continue;
            }
            assert_eq!(p["boardDeviceId"], board);
            let action = p["action"].as_str().unwrap();
            let key = format!("{}:{}", p["instance"], p["sequence"]);
            if !seen.insert(key) {
                continue;
            }
            assert!(
                !(id == "hachimi-notes" && action == "host.primary"),
                "recording intentionally deferred"
            );
            assert!(
                !(id == "hachimi-agent" && action == "host.primary"),
                "real-time conversation intentionally deferred"
            );
            let input = if action == "status" {
                json!({"operation":"status"})
            } else {
                json!({"operation":"action","action":action})
            };
            let result =
                crate::component_app::test_request(&root.join(id), storage.path(), input, &usb)
                    .expect("production host request");
            usb.send_app_snapshot(&board,&json!({"componentId":id,"instance":p["instance"],"sequence":p["sequence"],"values":result["values"]})).unwrap();
        }
        latest.clone()
    };
    for id in [
        "hachimi-home",
        "hachimi-garden",
        "hachimi-break",
        "hachimi-travel",
        "hachimi-weather",
        "hachimi-notes",
        "hachimi-learn",
        "hachimi-sounds",
    ] {
        let package = root.join(id);
        usb.install_widget_clawpkg(id, &package, &HashMap::new(), |_, _, _| {})
            .unwrap();
        usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
            .unwrap();
        pump(id, 2400, true);
        usb.send_to_board(&board, "miniapp/query", &json!({}))
            .unwrap();
        let initial = pump(id, 300, true);
        assert_eq!(initial["widgetId"], id);
        let actions: Vec<&str> = match id {
            "hachimi-home" => vec![
                "previous",
                "primary",
                "primary",
                "primary",
                "secondary",
                "primary",
                "primary",
                "primary",
                "secondary",
                "primary",
                "primary",
                "primary",
                "secondary",
            ],
            "hachimi-garden" => {
                if initial["state"] == "run" {
                    vec!["primary", "secondary", "secondary"]
                } else {
                    vec!["primary", "primary", "secondary", "secondary"]
                }
            }
            "hachimi-desk" => vec!["more", "less"],
            "hachimi-break" => vec!["next", "previous", "primary", "primary"],
            "hachimi-travel" => vec![
                "host.next",
                "host.primary",
                "host.secondary",
                "host.previous",
                "host.secondary",
            ],
            "hachimi-weather" => vec!["host.details", "host.details"],
            "hachimi-agent" => vec![
                "host.secondary",
                "host.next",
                "host.previous",
                "host.secondary",
            ],
            "hachimi-notes" => vec!["host.next", "host.previous"],
            "hachimi-learn" => vec![
                "host.next",
                "host.secondary",
                "host.secondary",
                "host.previous",
            ],
            _ => vec![
                "host.next",
                "host.up",
                "host.down",
                "host.secondary",
                "host.primary",
            ],
        };
        for action in actions {
            usb.send_to_board(&board, "miniapp/event", &json!({"action":action}))
                .unwrap();
            pump(id, 350, true);
        }
        if id == "hachimi-sounds" {
            for _ in 0..30 {
                pump(id, 250, true);
                if crate::component_audio::status(id)["phase"] == "playing" {
                    break;
                }
            }
            assert_eq!(crate::component_audio::status(id)["phase"], "playing");
            pump(id, 2500, true);
        }
        usb.send_to_board(&board, "miniapp/query", &json!({}))
            .unwrap();
        let after = pump(id, 300, true);
        assert!(
            !matches!(
                after["headline"].as_str(),
                Some("正在处理" | "等待电脑连接" | "操作未完成")
            ),
            "{id} host loop did not settle"
        );
        if id == "hachimi-garden" {
            assert_eq!(after["state"], "paused");
        }
        if id == "hachimi-travel" {
            assert!(after["metricValue"].as_str().unwrap().contains("分钟"));
        }
        if id == "hachimi-weather" {
            assert_eq!(after["headline"], "先选一座城市");
        }
        usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
            .unwrap();
        pump(id, 1200, true);
        if id == "hachimi-sounds" {
            for _ in 0..20 {
                if crate::component_audio::status(id)["phase"] == "idle" {
                    break;
                }
                pump(id, 150, true);
            }
            assert_eq!(crate::component_audio::status(id)["phase"], "idle");
            assert!(!matches!(
                usb.media_request(&board, "media/query", json!({})).unwrap()["state"].as_str(),
                Some("playing" | "buffering" | "paused")
            ));
        }
        usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
            .unwrap();
        pump(id, 2400, true);
        if package.join("pc/application.json").exists() {
            pump(id, 11000, false);
            usb.send_to_board(&board, "miniapp/query", &json!({}))
                .unwrap();
            assert_eq!(pump(id, 300, false)["headline"], "等待电脑连接");
            pump(id, 2400, true);
            usb.send_to_board(&board, "miniapp/query", &json!({}))
                .unwrap();
            assert_ne!(pump(id, 300, true)["headline"], "等待电脑连接");
        }
        let d = usb.query_diagnostics(&board).unwrap();
        assert_eq!(d["bootCount"], before["bootCount"]);
        assert_eq!(d["faultResetCount"], before["faultResetCount"]);
        eprintln!("ACCEPTED {id}: real device action/state + host snapshots where applicable, exit/reentry, host timeout/recovery; recording/voice excluded");
    }
    let after = usb.query_widget_inventory(&board).unwrap();
    assert_eq!(
        after["items"].as_array().unwrap().len(),
        inventory["items"].as_array().unwrap().len()
    );
    assert_eq!(
        usb.query_button_config(&board).unwrap()["config"],
        config["config"]
    );
    assert_eq!(
        crate::component_notes::diagnostics("hachimi-notes"),
        Value::Null
    );
    assert!(!storage.path().join("hachimi-notes/notes.json").exists());
    eprintln!("PASS: all ten device loops; private service state isolated; no microphone, no notes/todos, no external task dispatched");
}

#[test]
#[ignore = "Explicit device acceptance: preserve/reboot the paused garden; no audio or microphone"]
fn p4_hachimi_saved_garden_survives_reboot() {
    use serde_json::{json, Value};
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let root = PathBuf::from(std::env::var("P4_APP_PACKAGES").expect("explicit packages"));
    let usb = UsbSerialManager::new();
    let (tx, rx) = mpsc::channel();
    let sender = tx.clone();
    usb.connect(&port, move |topic, payload| {
        if topic == "miniapp/state" {
            let _ = sender.send(payload);
        }
    })
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    assert_eq!(usb.status().board_device_id, board);
    let audio = usb.media_request(&board, "media/query", json!({})).unwrap();
    assert!(!matches!(
        audio["state"].as_str(),
        Some("playing" | "buffering" | "paused")
    ));
    let before = usb.query_diagnostics(&board).unwrap();
    let buttons = usb.query_button_config(&board).unwrap();
    let inventory = usb.query_widget_inventory(&board).unwrap();
    if inventory["activeWidgetId"] != "hachimi-garden" {
        usb.install_widget_clawpkg(
            "hachimi-garden",
            &root.join("hachimi-garden"),
            &HashMap::new(),
            |_, _, _| {},
        )
        .unwrap();
    }
    let query = || -> Value {
        while rx.try_recv().is_ok() {}
        usb.send_to_board(&board, "miniapp/query", &json!({}))
            .unwrap();
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    };
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    thread::sleep(Duration::from_millis(500));
    let saved = query();
    assert_eq!(saved["widgetId"], "hachimi-garden");
    assert_eq!(
        saved["state"], "paused",
        "run the non-recording acceptance first; do not disturb an active timer"
    );
    // Save worker coalesces writes for 30s. Keep the real production policy.
    thread::sleep(Duration::from_secs(35));
    let ack = usb.reboot_device(&board).unwrap();
    assert_eq!(ack["preservedAppearanceAssets"], true);
    thread::sleep(Duration::from_secs(3));
    usb.disconnect();
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let sender = tx.clone();
        if usb
            .connect(&port, move |topic, payload| {
                if topic == "miniapp/state" {
                    let _ = sender.send(payload);
                }
            })
            .is_ok()
        {
            break;
        }
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(500));
    }
    assert_eq!(usb.status().board_device_id, board);
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"app"}))
        .unwrap();
    thread::sleep(Duration::from_millis(600));
    let restored = query();
    for key in [
        "widgetId",
        "state",
        "page",
        "metricValue",
        "metricLabel",
        "metricUnit",
        "progressPercent",
    ] {
        assert_eq!(restored[key], saved[key], "saved field {key}");
    }
    let after = usb.query_diagnostics(&board).unwrap();
    assert_eq!(after["faultResetCount"], before["faultResetCount"]);
    assert!(after["bootCount"].as_u64().unwrap() > before["bootCount"].as_u64().unwrap());
    assert_eq!(
        after["storage"]["activeAppearanceSlot"],
        before["storage"]["activeAppearanceSlot"]
    );
    assert_eq!(
        buttons["config"],
        usb.query_button_config(&board).unwrap()["config"]
    );
    eprintln!("PASS: paused garden timer/page/progress restored after real reboot; appearance/global buttons preserved");
    usb.send_to_board(&board, "control/screen-page", &json!({"page":"main"}))
        .unwrap();
}

#[test]
#[ignore = "Explicit approval and notice required: real component microphone or speaker; never saves notes/todos"]
fn p4_hachimi_service_hardware() {
    let mode = std::env::var("P4_SERVICE_TEST").expect("notes, sound, or speech");
    assert!(matches!(mode.as_str(), "notes" | "sound" | "speech"));
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let root = PathBuf::from(std::env::var("P4_APP_PACKAGES").expect("explicit package root"));
    let id = match mode.as_str() {
        "notes" => "hachimi-notes",
        "sound" => "hachimi-sounds",
        _ => "hachimi-learn",
    };
    let package = root.join(id);
    let entry = crate::component_library::inspect(&package).unwrap();
    assert!(entry.valid);
    #[cfg(target_os = "macos")]
    if mode != "sound" {
        let config = PathBuf::from(
            std::env::var("P4_SERVICE_CONFIG").expect("existing app config directory"),
        );
        #[cfg(target_os = "macos")]
        crate::volcengine_asr::configure_storage_dir(config.clone()).unwrap();
        crate::voice_chat_settings::configure_storage_dir(config).unwrap();
    }
    if mode == "notes" {
        assert!(
            crate::volcengine_asr::settings_status().unwrap().configured,
            "ASR not configured; microphone not started"
        );
    }
    let usb = UsbSerialManager::new();
    usb.set_desktop_device_id("hachimi-service-hil");
    let event = std::sync::Arc::new(std::sync::Mutex::new(serde_json::Value::Null));
    let last_event = event.clone();
    usb.connect(&port, move |topic, payload| {
        crate::component_notes::route(&topic, &payload);
        crate::component_audio::observe(&topic, &payload);
        if topic == "app/event" {
            if let Some(id) = payload["componentId"].as_str() {
                crate::component_audio::heartbeat(id, payload["visible"] == true);
            }
            *last_event.lock().unwrap() = payload;
        }
    })
    .unwrap();
    struct Close(UsbSerialManager);
    impl Drop for Close {
        fn drop(&mut self) {
            crate::component_notes::cancel(None);
            crate::component_audio::stop(None);
            thread::sleep(Duration::from_millis(1500));
            self.0.disconnect();
        }
    }
    let _close = Close(usb.clone());
    assert_eq!(usb.status().board_device_id, board);
    let before = usb.query_diagnostics(&board).unwrap();
    let prior = usb
        .media_request(&board, "media/query", serde_json::json!({}))
        .unwrap();
    assert!(
        !matches!(
            prior["state"].as_str(),
            Some("playing" | "buffering" | "paused")
        ),
        "do not interrupt existing audio"
    );
    usb.install_widget_clawpkg(id, &package, &HashMap::new(), |_, _, _| {})
        .unwrap();
    usb.send_to_board(
        &board,
        "control/screen-page",
        &serde_json::json!({"page":"app"}),
    )
    .unwrap();
    thread::sleep(Duration::from_secs(1));
    for _ in 0..20 {
        if event.lock().unwrap()["componentId"] == id {
            break;
        }
        thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(
        event.lock().unwrap()["boardDeviceId"],
        board,
        "host events must carry the real device identity"
    );
    if mode == "notes" {
        let dir = tempfile::tempdir().unwrap();
        let show = |mut values: serde_json::Value| {
            if let Some(note) = values["note"].as_str() {
                values["note"] = crate::widget_data::bounded_text(note, 156).into();
            }
            let event = event.lock().unwrap().clone();
            if event["componentId"] == id {
                usb.send_app_snapshot(&board,&serde_json::json!({"componentId":id,"instance":event["instance"],"sequence":event["sequence"],"values":values})).unwrap();
            }
        };
        eprintln!("MICROPHONE PREPARING: device countdown, then 20 seconds; nothing will be saved");
        for seconds in (1..=3).rev() {
            show(
                serde_json::json!({"headline":"准备录音测试","metricValue":seconds.to_string(),"note":"看到正在录音后，请说：明天下午记得买水果"}),
            );
            thread::sleep(Duration::from_secs(1));
        }
        crate::component_notes::execute(id, "record", &serde_json::json!({}), dir.path(), &usb)
            .unwrap();
        let mut recording_notified = false;
        for _ in 0..80 {
            let mut s = crate::component_notes::execute(
                id,
                "status",
                &serde_json::json!({}),
                dir.path(),
                &usb,
            )
            .unwrap();
            if s["headline"] == "正在录音" && !recording_notified {
                eprintln!("MICROPHONE RECORDING CONFIRMED: speak now");
                recording_notified = true;
            }
            if s["headline"] == "正在录音" && s["note"].as_str().unwrap_or("").is_empty() {
                s["note"] = "请说：明天下午记得买水果；测试不会保存笔记".into();
            }
            show(s);
            thread::sleep(Duration::from_millis(250));
        }
        crate::component_notes::stop_recording(id);
        let mut draft = false;
        let mut final_phase = String::new();
        for _ in 0..80 {
            let s = crate::component_notes::execute(
                id,
                "status",
                &serde_json::json!({}),
                dir.path(),
                &usb,
            )
            .unwrap();
            show(s.clone());
            final_phase = s["headline"].as_str().unwrap_or("").into();
            if s["headline"] == "转写完成 · 待确认" {
                assert!(!s["note"].as_str().unwrap_or("").trim().is_empty());
                draft = true;
                break;
            }
            if s["headline"] == "录音未完成" {
                panic!(
                    "ASR failed: {}; diagnostic={}",
                    s["note"],
                    crate::component_notes::diagnostics(id)
                );
            }
            thread::sleep(Duration::from_millis(250));
        }
        eprintln!(
            "Capture diagnostic: {}",
            crate::component_notes::diagnostics(id)
        );
        crate::component_notes::cancel(Some(id));
        assert!(draft, "no final nonempty draft; phase={final_phase}");
        assert!(!dir.path().join("notes.json").exists());
        eprintln!("PASS: real device capture -> configured ASR -> nonempty final draft; text not logged; no note/todo saved");
    } else {
        let source = if mode == "sound" {
            crate::component_audio::Source::Sound {
                kind: 0,
                minutes: 1,
            }
        } else {
            crate::component_audio::Source::Speech(
                "这是哈基米知识卡的朗读测试，测试结束后会自动停止。".into(),
            )
        };
        crate::component_audio::start(id, &usb, source, 35).unwrap();
        let mut heard = false;
        for _ in 0..180 {
            crate::component_audio::heartbeat(id, true);
            let s = crate::component_audio::status(id);
            assert_ne!(s["phase"], "error", "{}", s["error"]);
            if s["phase"] == "playing" {
                heard = true;
                break;
            }
            thread::sleep(Duration::from_millis(250));
        }
        assert!(heard, "device never reported playing");
        for _ in 0..32 {
            crate::component_audio::heartbeat(id, true);
            thread::sleep(Duration::from_millis(250));
        }
        crate::component_audio::heartbeat(id, false);
        for _ in 0..40 {
            if crate::component_audio::status(id)["phase"] == "idle" {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(crate::component_audio::status(id)["phase"], "idle");
        let stopped = usb
            .media_request(&board, "media/query", serde_json::json!({}))
            .unwrap();
        assert!(!matches!(
            stopped["state"].as_str(),
            Some("playing" | "buffering" | "paused")
        ));
        eprintln!("PASS: {mode} reached device playing, then exact-session stop; listening quality requires user confirmation");
    }
    let after = usb.query_diagnostics(&board).unwrap();
    assert_eq!(before["bootCount"], after["bootCount"]);
    assert_eq!(before["faultResetCount"], after["faultResetCount"]);
}

#[test]
#[ignore = "requires an explicitly selected ESP32-P4, expected board ID and application image"]
fn p4_firmware_ota_hardware_reboots_into_valid_inactive_slot() {
    let port_name = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let expected = std::env::var("P4_EXPECTED_BOARD_ID").expect("explicit board");
    let firmware_path = std::env::var("P4_FIRMWARE_BIN")
        .map(PathBuf::from)
        .expect("P4_FIRMWARE_BIN is required");
    if let Ok(digest) = std::env::var("P4_EXPECTED_IMAGE_SHA256") {
        let image = std::fs::read(&firmware_path).unwrap();
        assert_eq!(format!("{:x}", Sha256::digest(image)), digest);
    }
    let manager = UsbSerialManager::new();
    manager.set_desktop_device_id("radio-ota-hil");
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");

    let hello_deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < hello_deadline {
        if manager.status().runtime.eq_ignore_ascii_case("esp-p4") {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(manager.status().runtime, "esp-p4");
    let expected_board_device_id = manager.status().board_device_id;
    assert!(!expected_board_device_id.is_empty());
    assert!(
        expected_board_device_id == expected,
        "refusing OTA to a different board"
    );
    let connection = manager.status().connection_id;
    let before = manager
        .query_diagnostics(&expected_board_device_id)
        .unwrap();
    assert_ne!(
        before["runtime"]["audioPlaybackActive"], true,
        "board is busy"
    );
    if let Ok(version) = std::env::var("P4_EXPECTED_SOURCE_VERSION") {
        assert_eq!(before["runtime"]["firmware"], version);
    }
    if let Ok(boot) = std::env::var("P4_EXPECTED_BOOT_COUNT") {
        assert_eq!(before["bootCount"], boot.parse::<u64>().unwrap());
    }
    let inventory_before = manager
        .query_widget_inventory(&expected_board_device_id)
        .unwrap();
    assert_eq!(inventory_before["complete"], true);
    let buttons_before = manager
        .query_button_config(&expected_board_device_id)
        .unwrap();
    eprintln!(
        "[p4-firmware-hil] before chip={} firmware={} partition={}",
        before["runtime"]["chipRevision"],
        before["runtime"]["firmware"],
        before["runtime"]["runningPartition"]
    );
    let reconnect_manager = manager.clone();
    let reconnect_port_name = port_name.clone();
    let reconnect_board_device_id = expected_board_device_id.clone();

    let confirmed_board_model = std::env::var("P4_CONFIRMED_BOARD_MODEL").ok();
    let started = Instant::now();
    let result = manager
        .update_firmware(
            &firmware_path,
            &expected_board_device_id,
            Some(&connection),
            confirmed_board_model.as_deref(),
            None,
            |sent, total, stage| {
                if stage != "upload" || sent == total || sent % (64 * 1024) == 0 {
                    eprintln!(
                        "[p4-firmware-hil] ms={} stage={stage} bytes={sent}/{total}",
                        started.elapsed().as_millis()
                    );
                }
            },
            move |validation_deadline| {
                eprintln!(
                    "[p4-firmware-hil] ms={} reopening serial",
                    started.elapsed().as_millis()
                );
                reconnect_manager.disconnect();
                let deadline = validation_deadline.min(Instant::now() + Duration::from_secs(20));
                loop {
                    match reconnect_manager.connect_for_ota(
                        &reconnect_port_name,
                        deadline,
                        |_topic, _payload| {},
                    ) {
                        Ok(()) => {
                            let hello_deadline =
                                deadline.min(Instant::now() + Duration::from_secs(5));
                            while Instant::now() < hello_deadline {
                                let status = reconnect_manager.status();
                                if status.connected
                                    && status.board_device_id == reconnect_board_device_id
                                {
                                    return Ok(());
                                }
                                thread::sleep(Duration::from_millis(100));
                            }
                            reconnect_manager.disconnect();
                        }
                        Err(error) if Instant::now() >= deadline => return Err(error),
                        Err(_) => {}
                    }
                    if Instant::now() >= deadline {
                        return Err("timed out reconnecting HIL board".to_string());
                    }
                    thread::sleep(Duration::from_millis(500));
                }
            },
        )
        .expect("firmware OTA transfer");
    eprintln!(
        "[p4-firmware-hil] ms={} verified",
        started.elapsed().as_millis()
    );
    assert!(!result.pending_reboot);
    assert_eq!(result.image_state, "valid");
    assert!(!result.target_partition.is_empty());
    assert_eq!(
        result.bytes,
        std::fs::metadata(&firmware_path).unwrap().len()
    );
    let after = manager
        .query_diagnostics(&expected_board_device_id)
        .unwrap();
    eprintln!(
        "[p4-firmware-hil] after chip={} firmware={} partition={} state={}",
        after["runtime"]["chipRevision"],
        after["runtime"]["firmware"],
        after["runtime"]["runningPartition"],
        after["runtime"]["imageState"]
    );
    // SPIFFS also contains build-owned bootstrap packages and migration
    // markers. Their legitimate update can change total usage; compare
    // identities/configuration instead of treating byte equality as proof
    // of user-data preservation. This does not prove every saved value.
    let inventory_after = manager
        .query_widget_inventory(&expected_board_device_id)
        .unwrap();
    assert_eq!(inventory_after["complete"], true);
    let ids = |v: &serde_json::Value| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_owned())
            .collect::<HashSet<_>>()
    };
    let before_ids = ids(&inventory_before);
    let after_ids = ids(&inventory_after);
    let missing: Vec<_> = before_ids.difference(&after_ids).collect();
    if !missing.is_empty() {
        // Merged legacy entries may become hidden in the public inventory.
        // The underlying package must still exist in the physical catalog.
        let physical = manager
            .send_device_request_and_wait(
                &expected_board_device_id,
                "widget/catalog_inspect",
                "widget/catalog_snapshot",
            )
            .unwrap();
        assert_eq!(physical["complete"], true);
        assert_eq!(physical["boardDeviceId"], expected_board_device_id);
        let physical_rows = physical["items"].as_array().unwrap();
        for id in missing {
            assert!(
                matches!(id.as_str(), "upcoming-todos" | "music-player")
                    && physical_rows.iter().any(|entry| entry["id"] == id.as_str()
                        && entry["visible"] == false
                        && entry["resourceState"] == "ready"),
                "OTA lost installed component {id}"
            );
        }
    }
    let bundle: serde_json::Value =
        serde_json::from_str(include_str!("../../../../firmware/factory-config.json")).unwrap();
    let bundled: HashSet<String> = bundle["components"]["ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert!(
        after_ids
            .difference(&before_ids)
            .all(|id| bundled.contains(id)),
        "OTA may only add declared builtins"
    );
    assert!(
        buttons_before["config"]
            == manager
                .query_button_config(&expected_board_device_id)
                .unwrap()["config"],
        "button configuration changed"
    );
    assert_eq!(
        before["storage"]["activeAppearanceSlot"],
        after["storage"]["activeAppearanceSlot"]
    );
    manager.disconnect();
}

#[test]
#[ignore = "Requires explicit permission: verify a committed OTA; reboot without erasing if still on old firmware"]
fn p4_committed_ota_hardware_verify_or_reboot() {
    let port = std::env::var("P4_SERIAL_PORT").expect("explicit port");
    let expected = std::env::var("P4_EXPECTED_VERSION").expect("expected version");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("expected board");
    let manager = UsbSerialManager::new();
    manager.connect(&port, |_, _| {}).unwrap();
    assert_eq!(manager.status().board_device_id, board);
    let before = manager.query_diagnostics(&board).unwrap();
    eprintln!(
        "OTA inspection: version={} partition={} state={} boot={}",
        before["runtime"]["firmware"],
        before["runtime"]["runningPartition"],
        before["runtime"]["imageState"],
        before["bootCount"]
    );
    if before["runtime"]["firmware"].as_str() != Some(expected.as_str()) {
        let reply = manager.reboot_device(&board).expect("preserving reboot");
        assert_eq!(reply["ok"], true);
        assert_eq!(reply["preservedAppearanceAssets"], true);
        std::thread::sleep(Duration::from_secs(3));
        manager.disconnect();
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            if manager.connect(&port, |_, _| {}).is_ok() {
                break;
            }
            assert!(Instant::now() < until, "reconnect timeout");
            std::thread::sleep(Duration::from_millis(500));
        }
    }
    let until = Instant::now() + Duration::from_secs(40);
    loop {
        let after = manager.query_diagnostics(&board).unwrap();
        assert_eq!(
            after["runtime"]["firmware"].as_str(),
            Some(expected.as_str()),
            "expected committed firmware after reboot"
        );
        if after["runtime"]["imageState"] == "valid" {
            assert_eq!(
                before["storage"]["usedBytes"],
                after["storage"]["usedBytes"]
            );
            assert_eq!(
                before["storage"]["activeAppearanceSlot"],
                after["storage"]["activeAppearanceSlot"]
            );
            eprintln!(
                "OTA verified: version={} state=valid storagePreserved=true",
                expected
            );
            break;
        }
        assert!(Instant::now() < until, "validation timeout");
        std::thread::sleep(Duration::from_millis(500));
    }
    manager.disconnect();
}

#[test]
#[ignore = "requires a connected ESP32-P4 with appearance slot reuse firmware"]
fn p4_appearance_hardware_queries_slot_cache() {
    let port_name = std::env::var("P4_SERIAL_PORT").unwrap_or_else(|_| "COM5".to_string());
    let manager = UsbSerialManager::new();
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");
    assert_eq!(manager.status().runtime, "esp-p4");
    assert!(manager.supports_p4_appearance_slot_reuse());
    manager.best_effort_asset_abort("p4-slot-hil-preflight");
    thread::sleep(Duration::from_millis(250));

    let state = manager
        .query_p4_appearance_slots("p4-slot-hil-query")
        .expect("query P4 appearance slots");
    eprintln!("[p4-slot-hil] state={state:?}");
    let diagnostics = manager
        .query_diagnostics(&manager.status().board_device_id)
        .expect("query P4 storage diagnostics");
    eprintln!("[p4-slot-hil] storage={}", diagnostics["storage"]);
    assert!(state.active_slot.is_none() || state.active_slot.is_some_and(|slot| slot <= 1));
    assert!(state.slots.iter().all(|slot| slot.slot <= 1));
    manager.disconnect();
}

#[test]
#[ignore = "requires a connected ESP32-P4 and P4_APPEARANCE_DIR"]
fn p4_appearance_hardware_syncs_production_pack_and_samples_performance() {
    let port_name = std::env::var("P4_SERIAL_PORT").unwrap_or_else(|_| "COM5".to_string());
    let appearance_dir = std::env::var("P4_APPEARANCE_DIR")
        .map(PathBuf::from)
        .expect("P4_APPEARANCE_DIR is required");
    let app_data_dir = std::env::var("P4_APP_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            appearance_dir
                .parent()
                .and_then(Path::parent)
                .expect("appearance must live below the app data directory")
                .to_path_buf()
        });
    configure_transfer_logging(&app_data_dir).expect("configure hardware transfer log");
    let manager = UsbSerialManager::new();
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");

    let hello_deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < hello_deadline {
        if manager.status().runtime.eq_ignore_ascii_case("esp-p4") {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(manager.status().runtime, "esp-p4");
    let board_device_id = manager.status().board_device_id;
    assert!(!board_device_id.is_empty());

    let (file_count, byte_count, reused_slot) = manager
        .sync_appearance_p4(
            &appearance_dir,
            &app_data_dir,
            &board_device_id,
            false,
            |files, total, bytes, total_bytes| {
                if files == total || bytes == total_bytes || bytes % (256 * 1024) < 16 * 1024 {
                    eprintln!(
                        "[p4-appearance-hil] files={files}/{total} bytes={bytes}/{total_bytes}"
                    );
                }
            },
        )
        .expect("sync production P4 appearance");
    if std::env::var("P4_EXPECT_REUSED_SLOT").as_deref() == Ok("1") {
        assert_eq!(file_count, 0, "cached pack should not resend files");
        assert_eq!(byte_count, 0, "cached pack should not resend bytes");
        eprintln!(
            "[p4-appearance-hil] exact pack skipped; inactive_slot_reactivated={reused_slot}"
        );
    } else {
        assert!(
            file_count > 0,
            "12 FPS pack should differ from the active pack"
        );
        assert!(byte_count > 0);
    }

    let sample_seconds = std::env::var("P4_PERF_SAMPLE_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(8);
    eprintln!("[p4-appearance-hil] sampling renderer for {sample_seconds}s");
    thread::sleep(Duration::from_secs(sample_seconds));
    manager.disconnect();
}

#[test]
#[ignore = "requires a connected ESP32-P4 with the production appearance pack"]
fn p4_render_hardware_samples_working_session_queue() {
    let port_name = std::env::var("P4_SERIAL_PORT").unwrap_or_else(|_| "COM5".to_string());
    let manager = UsbSerialManager::new();
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");

    let hello_deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < hello_deadline {
        if manager.status().runtime.eq_ignore_ascii_case("esp-p4") {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(manager.status().runtime, "esp-p4");
    let board_device_id = manager.status().board_device_id;
    assert!(!board_device_id.is_empty());

    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "sessionId": "session-b",
                "title": "优化桌宠播放性能",
                "index": 2,
                "count": 3,
                "sessions": [
                    {
                        "id": "session-a",
                        "title": "同步资源",
                        "content": "准备动画资源",
                        "state": "done"
                    },
                    {
                        "id": "session-b",
                        "title": "优化桌宠播放性能",
                        "content": "硬件 JPEG 与缓存渲染",
                        "state": "working"
                    },
                    {
                        "id": "session-c",
                        "title": "真机验证",
                        "content": "采集帧率与阶段耗时",
                        "state": "idle"
                    }
                ]
            }),
        )
        .expect("send P4 session queue");
    manager
        .send_to_board(
            &board_device_id,
            "state/openclaw",
            &serde_json::json!({
                "state": "working",
                "status": "working",
                "statusText": "正在优化播放性能",
                "sessionTitle": "优化桌宠播放性能",
                "tsMs": 1
            }),
        )
        .expect("send P4 working state");

    let sample_seconds = std::env::var("P4_PERF_SAMPLE_SECS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(12);
    eprintln!("[p4-render-hil] sampling working session queue for {sample_seconds}s");
    thread::sleep(Duration::from_secs(sample_seconds));
    manager.disconnect();
}

#[test]
#[ignore = "requires a connected ESP32-P4 with active-ID retention firmware"]
fn p4_session_retention_hardware_survives_omitted_active_snapshot() {
    let port_name = std::env::var("P4_SERIAL_PORT").unwrap_or_else(|_| "COM5".to_string());
    let manager = UsbSerialManager::new();
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");
    let board_device_id = manager.status().board_device_id;
    assert!(!board_device_id.is_empty());

    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "agentId": "codex",
                "sessionId": "retention-hil",
                "title": "活动卡片保活验证",
                "index": 1,
                "count": 1,
                "sessions": [{
                    "id": "retention-hil",
                    "title": "活动卡片保活验证",
                    "content": "模拟一次漏采样",
                    "state": "working"
                }],
                "activeSessionIds": ["retention-hil"],
                "displayEnabled": true
            }),
        )
        .expect("send active retention session");
    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "agentId": "codex",
                "sessionId": "auto",
                "title": "",
                "index": 0,
                "count": 0,
                "sessions": [],
                "activeSessionIds": ["retention-hil"],
                "displayEnabled": true
            }),
        )
        .expect("omit active session from one queue snapshot");

    thread::sleep(Duration::from_secs(13));

    let retained = manager
        .query_diagnostics(&board_device_id)
        .expect("query active-ID retained session diagnostics");
    assert_eq!(retained["runtime"]["sessionQueueCount"], 1);
    assert_eq!(retained["runtime"]["retainedSessionCount"], 0);
    assert_eq!(retained["runtime"]["currentSessionId"], "auto");

    thread::sleep(Duration::from_secs(19));
    let expired = manager
        .query_diagnostics(&board_device_id)
        .expect("query expired orphan session diagnostics");
    assert_eq!(expired["runtime"]["sessionQueueCount"], 0);
    assert_eq!(expired["runtime"]["retainedSessionCount"], 0);

    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "agentId": "codex",
                "sessionId": "auto",
                "title": "",
                "index": 0,
                "count": 0,
                "sessions": [],
                "activeSessionIds": [],
                "displayEnabled": false
            }),
        )
        .expect("clear session display after retention test");
    thread::sleep(Duration::from_millis(150));
    let cleared = manager
        .query_diagnostics(&board_device_id)
        .expect("query cleared session diagnostics");
    assert_eq!(cleared["runtime"]["sessionQueueCount"], 0);
    assert_eq!(cleared["runtime"]["retainedSessionCount"], 0);
    manager.disconnect();
}

#[test]
#[ignore = "requires a connected ESP32-P4 with stable session-order diagnostics"]
fn p4_session_queue_hardware_preserves_first_seen_order() {
    let port_name = std::env::var("P4_SERIAL_PORT").unwrap_or_else(|_| "COM5".to_string());
    let manager = UsbSerialManager::new();
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");
    let board_device_id = manager.status().board_device_id;
    assert!(!board_device_id.is_empty());

    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "agentId": "codex",
                "sessionId": "order-a",
                "title": "顺序 A",
                "index": 1,
                "count": 3,
                "sessions": [
                    {"id": "order-a", "title": "顺序 A", "content": "开始", "state": "working"},
                    {"id": "order-b", "title": "顺序 B", "content": "开始", "state": "thinking"},
                    {"id": "order-c", "title": "顺序 C", "content": "开始", "state": "tool_running"}
                ],
                "activeSessionIds": ["order-a", "order-b", "order-c"],
                "displayEnabled": true
            }),
        )
        .expect("send first-seen session order");
    manager
            .send_to_board(
                &board_device_id,
                "session/current",
                &serde_json::json!({
                    "agentId": "codex",
                    "sessionId": "order-c",
                    "title": "顺序 C",
                    "index": 1,
                    "count": 3,
                    "sessions": [
                        {"id": "order-c", "title": "顺序 C", "content": "最新输出", "state": "working"},
                        {"id": "order-a", "title": "顺序 A", "content": "继续工作", "state": "thinking"},
                        {"id": "order-b", "title": "顺序 B", "content": "调用工具", "state": "tool_running"}
                    ],
                    "activeSessionIds": ["order-c", "order-a", "order-b"],
                    "displayEnabled": true
                }),
            )
            .expect("refresh sessions in changing activity order");
    thread::sleep(Duration::from_millis(150));
    let active = manager
        .query_diagnostics(&board_device_id)
        .expect("query stable active session order");
    assert_eq!(
        active["runtime"]["sessionQueueIds"],
        serde_json::json!(["order-a", "order-b", "order-c"])
    );
    assert_eq!(active["runtime"]["currentSessionId"], "order-c");

    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "agentId": "codex",
                "sessionId": "order-c",
                "title": "顺序 C",
                "index": 1,
                "count": 2,
                "sessions": [
                    {"id": "order-c", "title": "顺序 C", "content": "继续", "state": "working"},
                    {"id": "order-a", "title": "顺序 A", "content": "继续", "state": "thinking"}
                ],
                "activeSessionIds": ["order-c", "order-a"],
                "displayEnabled": true
            }),
        )
        .expect("retain completed middle session in place");
    thread::sleep(Duration::from_millis(150));
    let retained = manager
        .query_diagnostics(&board_device_id)
        .expect("query stable retained session order");
    assert_eq!(
        retained["runtime"]["sessionQueueIds"],
        serde_json::json!(["order-a", "order-b", "order-c"])
    );

    manager
        .send_to_board(
            &board_device_id,
            "session/current",
            &serde_json::json!({
                "agentId": "codex",
                "sessionId": "auto",
                "title": "",
                "index": 0,
                "count": 0,
                "sessions": [],
                "activeSessionIds": [],
                "displayEnabled": false
            }),
        )
        .expect("clear stable-order test sessions");
    manager.disconnect();
}

#[test]
#[ignore = "exclusive WiFi6 test board; preserving reboot across CH343"]
fn wifi6_ch343_probe_survives_single_reboot() {
    let port = std::env::var("P4_SERIAL_PORT").expect("test port required");
    let board = std::env::var("P4_EXPECTED_BOARD_ID").expect("test board required");
    let manager = UsbSerialManager::new();
    manager.set_desktop_device_id("wifi6-ch343-reboot-test");
    manager.connect(&port, |_, _| {}).expect("first probe");
    assert_eq!(manager.status().board_device_id, board);
    let before = manager.query_diagnostics(&board).expect("before reboot");
    let boot = before["bootCount"].as_u64().expect("boot counter");
    let started = Instant::now();
    let reboot = manager
        .reboot_device(&board)
        .expect("request preserving reboot");
    assert_eq!(reboot["ok"], true);
    manager.disconnect();
    // Open during startup, so a serial open that also resets the board
    // shows up as an extra boot instead of passing on a warm connection.
    thread::sleep(Duration::from_millis(650));
    manager
        .connect(&port, |_, _| {})
        .expect("probe during reboot");
    assert_eq!(manager.status().board_device_id, board);
    let after = manager.query_diagnostics(&board).expect("after reboot");
    assert_eq!(after["bootCount"].as_u64(), Some(boot + 1));
    assert_eq!(after["lastResetReason"], "software");
    assert_eq!(after["lastResetWasFault"], false);
    println!(
        "WiFi6 boot verified in {} ms at {} baud, exactly one software reboot",
        started.elapsed().as_millis(),
        manager.status().baud_rate
    );
    manager.disconnect();
}

#[test]
#[ignore = "requires a connected ESP32-P4 with diagnostics firmware"]
fn p4_diagnostics_hardware_preserves_assets_across_reset_and_reboot() {
    let port_name = std::env::var("P4_SERIAL_PORT").unwrap_or_else(|_| "COM5".to_string());
    let manager = UsbSerialManager::new();
    manager
        .connect(&port_name, |_topic, _payload| {})
        .expect("connect P4 serial");

    let hello_deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < hello_deadline {
        if manager.status().runtime.eq_ignore_ascii_case("esp-p4") {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(manager.status().runtime, "esp-p4");
    let expected_board_device_id = manager.status().board_device_id;
    assert!(!expected_board_device_id.is_empty());

    let before = manager
        .query_diagnostics(&expected_board_device_id)
        .expect("query diagnostics");
    let boot_count = before["bootCount"].as_u64().expect("boot count");
    let storage_used = before["storage"]["usedBytes"]
        .as_u64()
        .expect("SPIFFS used bytes");
    let appearance_slot = before["storage"]["activeAppearanceSlot"].clone();
    assert!(storage_used > 0, "appearance storage should not be empty");
    assert!(before["memory"]["freeHeapBytes"].as_u64().unwrap_or(0) > 0);
    assert!(before["memory"]["freePsramBytes"].as_u64().unwrap_or(0) > 0);

    let reset = manager
        .reset_input_config(&expected_board_device_id)
        .expect("reset input config");
    assert_eq!(reset["ok"], true);
    assert_eq!(reset["preservedAppearanceAssets"], true);

    let reboot = manager
        .reboot_device(&expected_board_device_id)
        .expect("schedule reboot");
    assert_eq!(reboot["ok"], true);
    assert_eq!(reboot["preservedAppearanceAssets"], true);
    thread::sleep(Duration::from_secs(2));
    manager.disconnect();

    let reopen_deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        match manager.connect(&port_name, |_topic, _payload| {}) {
            Ok(()) => break,
            Err(_) if std::time::Instant::now() < reopen_deadline => {
                thread::sleep(Duration::from_millis(500));
            }
            Err(error) => panic!("reconnect after diagnostic reboot: {error}"),
        }
    }
    let hello_deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < hello_deadline {
        if manager.status().runtime.eq_ignore_ascii_case("esp-p4") {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let after = manager
        .query_diagnostics(&expected_board_device_id)
        .expect("query after reboot");
    assert!(after["bootCount"].as_u64().unwrap_or(0) > boot_count);
    assert_eq!(after["lastResetReason"], "software");
    assert_eq!(after["lastResetWasFault"], false);
    assert_eq!(after["storage"]["usedBytes"].as_u64(), Some(storage_used));
    assert_eq!(after["storage"]["activeAppearanceSlot"], appearance_slot);
    manager.disconnect();
}

#[test]
fn widget_chunk_payload_carries_integrity_fields() {
    let payload = build_widget_chunk_payload(
        "widget-1",
        "runtime/widget.json",
        "aGVsbG8=",
        0,
        5,
        "a430d84680aabd0b",
    );

    assert_eq!(payload["decodedSize"], 5);
    assert_eq!(payload["checksum"], "a430d84680aabd0b");
    assert_eq!(payload["index"], "0");
}

#[test]
fn asset_file_commit_payload_carries_integrity_fields() {
    let payload =
        build_asset_file_commit_payload("transfer-1", "videos/idle.mp4", 5, "a430d84680aabd0b", 2);

    assert_eq!(payload["transferId"], "transfer-1");
    assert_eq!(payload["path"], "videos/idle.mp4");
    assert_eq!(payload["size"], 5);
    assert_eq!(payload["checksum"], "a430d84680aabd0b");
    assert_eq!(payload["chunkCount"], 2);
}

#[test]
fn widget_ota_relative_path_uses_device_safe_forward_slashes() {
    let root = Path::new("meeting-timer");
    let path = root.join("runtime").join("widget.json");

    assert_eq!(
        widget_ota_relative_path(root, &path).unwrap(),
        "runtime/widget.json"
    );
}

#[test]
fn widget_ota_skips_directory_placeholder_files() {
    assert!(widget_ota_should_skip_path("hachiapp.json"));
    assert!(widget_ota_should_skip_path("pc/application.json"));
    assert!(widget_ota_should_skip_path("pc/plugin.py"));
    assert!(widget_ota_should_skip_path("pc/cover.png"));
    assert!(widget_ota_should_skip_path("assets/.keep"));
    assert!(widget_ota_should_skip_path("pc/extension.json"));
    assert!(widget_ota_should_skip_path("runtime/.keep"));
    assert!(!widget_ota_should_skip_path("runtime/widget.json"));
    assert!(!widget_ota_should_skip_path("assets/icon.png"));
}

#[test]
fn hachiapp_desktop_metadata_never_reaches_the_device_installer() {
    struct DeviceWriter {
        pending: Vec<u8>,
        waiters: Arc<Mutex<Vec<WidgetAckWaiter>>>,
        files: Arc<Mutex<Vec<String>>>,
    }
    impl Write for DeviceWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.pending.extend_from_slice(bytes);
            while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                let row = self.pending.drain(..=end).collect::<Vec<_>>();
                let request: serde_json::Value = serde_json::from_slice(&row).unwrap();
                let p = &request["payload"];
                let phase = match request["topic"].as_str().unwrap() {
                    "widget/begin" => "begin",
                    "widget/chunk" => "chunk",
                    "widget/commit" => "commit",
                    other => panic!("unexpected topic {other}"),
                };
                let mut ack =
                    serde_json::json!({"transferId":p["transferId"],"phase":phase,"ok":true});
                if phase == "chunk" {
                    let path = p["path"].as_str().unwrap();
                    self.files.lock().unwrap().push(path.into());
                    ack["path"] = p["path"].clone();
                    ack["index"] = p["index"].clone();
                    if ![
                        "component.json",
                        "negative-screen.json",
                        "share.json",
                        "buttons.json",
                        "runtime/widget.json",
                    ]
                    .contains(&path)
                    {
                        ack["ok"] = serde_json::json!(false);
                        ack["msg"] =
                            serde_json::json!("P4 mini-app package contains an unsupported file");
                    }
                }
                resolve_widget_ack(&self.waiters, "widget-install-ack", &ack);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let manager = UsbSerialManager::new();
    let files = Arc::new(Mutex::new(Vec::new()));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1,
        port_name: "synthetic-hachiapp-no-device".into(),
        baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(DeviceWriter {
            pending: Vec::new(),
            waiters: manager.widget_ack_waiters.clone(),
            files: files.clone(),
        }),
        board_device_id: "test-board".into(),
        runtime: "esp-p4".into(),
        device_model: String::new(),
        firmware: String::new(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 7,
        wire_protocol: String::new(),
        capabilities: serde_json::json!({}),
        connected: true,
        cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
    manager.activate_memory_test_connection();
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir(tmp.path().join("runtime")).unwrap();
    std::fs::create_dir(tmp.path().join("pc")).unwrap();
    for (path, content) in [
        ("hachiapp.json", r#"{"format":"hachiapp/1","id":"fixture"}"#),
        (
            "component.json",
            r#"{"id":"fixture","name":"Fixture","kind":"tool","version":"1.0.0"}"#,
        ),
        (
            "runtime/widget.json",
            r#"{"schema_version":1,"engine":"p4-bounded-runtime-v4","vars":{},"states":["idle"],"initial_state":"idle","transitions":[],"tick":[],"dashboard":{"title":"Fixture"}}"#,
        ),
        ("buttons.json", "[]"),
        ("negative-screen.json", "{}"),
        ("share.json", "{}"),
        ("pc/application.json", "{}"),
        ("pc/cover.png", "desktop-only-cover"),
    ] {
        std::fs::write(tmp.path().join(path), content).unwrap();
    }
    let installed = manager
        .install_widget_clawpkg_on_board(
            "test-board",
            "fixture",
            tmp.path(),
            &HashMap::new(),
            |_, _, _| {},
        )
        .unwrap();
    let mut sent = files.lock().unwrap().clone();
    sent.sort();
    assert_eq!(
        sent,
        [
            "buttons.json",
            "component.json",
            "negative-screen.json",
            "runtime/widget.json",
            "share.json"
        ]
    );
    assert_eq!(installed.0, 5);
}

#[test]
fn p4_widget_sprite_sheet_compiles_to_rgb565_alpha_frames() {
    let temporary = tempfile::tempdir().unwrap();
    let assets = temporary.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    let mut sheet = image::RgbaImage::new(16, 8);
    for (x, _, pixel) in sheet.enumerate_pixels_mut() {
        *pixel = if x < 8 {
            image::Rgba([255, 0, 0, 128])
        } else {
            image::Rgba([0, 255, 0, 255])
        };
    }
    sheet.save(assets.join("hero.png")).unwrap();
    let widget = serde_json::to_vec(&serde_json::json!({
        "scene": {
            "sprites": [{
                "id": "hero",
                "asset": "assets/hero.png",
                "frame_width": 8,
                "frame_height": 8,
                "frames": 2,
                "fps": 6
            }]
        }
    }))
    .unwrap();

    let compiled = prepare_p4_widget_sprite_files(temporary.path(), &widget).unwrap();

    assert_eq!(compiled.len(), 1);
    assert_eq!(compiled[0].0, "runtime/sprites/hero.p4s");
    assert_eq!(&compiled[0].1[..8], b"P4S1\x08\x08\x02\x06");
    assert_eq!(compiled[0].1.len(), 8 + 16 * 8 * 3);
    assert_eq!(&compiled[0].1[8..11], &[0x00, 0xf8, 128]);
    let frame_bytes = 8 * 8 * 3;
    assert_eq!(
        &compiled[0].1[8 + frame_bytes - 3..8 + frame_bytes],
        &[0x00, 0xf8, 128],
    );
    assert_eq!(
        &compiled[0].1[8 + frame_bytes..8 + frame_bytes + 3],
        &[0xe0, 0x07, 255],
    );
}

#[test]
fn token_usage_widget_is_compiled_for_the_bounded_p4_runtime() {
    let source = br#"{
            "schema_version": 1,
            "states": ["ready"], "initial_state": "ready",
            "readers": {"stats": {"path": ".stats-display"}},
            "fetchers": {"remote": {"url": "https://example.invalid"}},
            "dashboard": {"metricValue": {"var": "tokens_display"}}
        }"#;

    let prepared = prepare_p4_widget_file("token-usage", "runtime/widget.json", source).unwrap();
    let runtime: serde_json::Value = serde_json::from_slice(&prepared).unwrap();

    assert!(runtime.get("readers").is_none());
    assert!(runtime.get("fetchers").is_none());
    assert_eq!(runtime["dashboard"]["metricValue"]["var"], "tokens_display");
}

#[test]
fn p4_widget_pages_drop_legacy_display_labels_before_transfer() {
    let source = br#"{
            "schema_version": 1,
            "states": ["ready"], "initial_state": "ready", "dashboard": {},
            "initial_page": "overview",
            "pages": [
                {"id": "overview", "label": "Overview"},
                {"id": "details"}
            ]
        }"#;
    let prepared = prepare_p4_widget_file("third-party", "runtime/widget.json", source).unwrap();
    let runtime: serde_json::Value = serde_json::from_slice(&prepared).unwrap();

    assert_eq!(runtime["pages"][0], serde_json::json!({"id": "overview"}));
    assert_eq!(runtime["pages"][1], serde_json::json!({"id": "details"}));
}

#[test]
fn p4_widget_normalizes_legacy_missing_or_empty_array_vars() {
    for source in [
            br#"{"schema_version":1,"states":["idle"],"initial_state":"idle","dashboard":{}}"#.as_slice(),
            br#"{"schema_version":1,"vars":[],"states":["idle"],"initial_state":"idle","dashboard":{}}"#.as_slice(),
        ] {
            let prepared =
                prepare_p4_widget_file("third-party", "runtime/widget.json", source).unwrap();
            let runtime: serde_json::Value = serde_json::from_slice(&prepared).unwrap();

            assert_eq!(runtime["vars"], serde_json::json!({}));
        }
}

#[test]
fn p4_widget_rejects_nonempty_array_vars_before_transfer() {
    let source = br#"{
            "schema_version":1,
            "vars":[{"name":"count","type":"int","init":0}],
            "states":["idle"]
        }"#;
    let error = prepare_p4_widget_file("third-party", "runtime/widget.json", source).unwrap_err();

    assert!(error.contains("vars 必须是以变量名为键的 JSON 对象"));
    assert!(error.contains("{}"));
}

#[test]
fn p4_widget_rejects_unsupported_var_fields_before_transfer() {
    let source = br#"{
            "schema_version":1,
            "vars":{"score":{"type":"int","init":0,"max":99}},
            "states":["idle"]
        }"#;
    let error = prepare_p4_widget_file("third-party", "runtime/widget.json", source).unwrap_err();

    assert!(error.contains("runtime/widget.json.vars.score"));
    assert!(error.contains("max"));
    assert!(error.contains("type"));
    assert!(error.contains("init"));
}

#[test]
fn arbitrary_widget_readers_are_not_silently_enabled_for_p4() {
    let source = br#"{"schema_version":1,"readers":{"local":{}},"states":["ready"],"initial_state":"ready","dashboard":{}}"#;
    let prepared = prepare_p4_widget_file("third-party", "runtime/widget.json", source).unwrap();
    let runtime: serde_json::Value = serde_json::from_slice(&prepared).unwrap();

    assert_eq!(runtime["readers"], serde_json::json!({"local": {}}));
    assert_eq!(runtime["vars"], serde_json::json!({}));
}

#[test]
fn p4_widget_json_is_compacted_before_bounded_ota() {
    let source = br#"{
          "schema_version": 1,
          "states": ["ready", "playing"],
          "initial_state": "ready",
          "dashboard": {"title": "Whack A Mole"}
        }"#;
    let prepared = prepare_p4_widget_file("whack-a-mole", "runtime/widget.json", source).unwrap();

    assert!(prepared.len() < source.len());
    assert!(!prepared.contains(&b'\n'));
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&prepared).unwrap()["states"][1],
        "playing"
    );
}

#[test]
fn p4_widget_buttons_drop_legacy_component_navigation_actions() {
    let source = br#"[
          {"action":"game.start","control":"SW3","event":"button.sw3.short_press","label":"start"},
          {"action":"page_main","control":"SW1","event":"button.sw1.short_press","label":"exit"},
          {"action":"page_back","control":"SW2","event":"button.sw2.short_press","label":"back"}
        ]"#;
    let prepared = prepare_p4_widget_file("legacy-game", "buttons.json", source).unwrap();
    let buttons: serde_json::Value = serde_json::from_slice(&prepared).unwrap();

    assert_eq!(
        buttons,
        serde_json::json!([{
            "action": "game.start",
            "control": "SW3",
            "event": "button.sw3.short_press",
            "label": "start"
        }])
    );
}

#[test]
fn p4_widget_json_rejects_compacted_content_beyond_device_buffer() {
    let source = serde_json::to_vec(&serde_json::json!({
        "schema_version": 1,
        "oversized": "x".repeat(P4_WIDGET_JSON_MAX_BYTES),
    }))
    .unwrap();
    let error =
        prepare_p4_widget_file("oversized-widget", "runtime/widget.json", &source).unwrap_err();

    assert!(error.contains("after JSON compaction"));
    assert!(error.contains("4095"));
}

#[test]
fn appearance_sync_plan_patches_only_changed_audio_when_videos_match() {
    let local = vec![
        AppearanceAssetDigest {
            kind: "video",
            device_path: "videos/done.mp4".to_string(),
            size: 100,
            checksum: "video-same".to_string(),
        },
        AppearanceAssetDigest {
            kind: "audio",
            device_path: "videos/done.wav".to_string(),
            size: 6,
            checksum: "audio-new".to_string(),
        },
        AppearanceAssetDigest {
            kind: "audio",
            device_path: "videos/error.wav".to_string(),
            size: 5,
            checksum: "audio-same".to_string(),
        },
    ];
    let remote = std::collections::HashMap::from([
        (
            "videos/done.mp4".to_string(),
            AssetRemoteStat {
                size: 100,
                checksum: "video-same".to_string(),
            },
        ),
        (
            "videos/done.wav".to_string(),
            AssetRemoteStat {
                size: 4,
                checksum: "audio-old".to_string(),
            },
        ),
        (
            "videos/error.wav".to_string(),
            AssetRemoteStat {
                size: 5,
                checksum: "audio-same".to_string(),
            },
        ),
    ]);

    assert_eq!(
        plan_appearance_sync_from_digests(&local, &remote, false),
        AppearanceSyncPlan::AudioPatch(vec!["videos/done.wav".to_string()])
    );
}

#[test]
fn appearance_sync_plan_uses_full_sync_when_video_differs() {
    let local = vec![
        AppearanceAssetDigest {
            kind: "video",
            device_path: "videos/done.mp4".to_string(),
            size: 100,
            checksum: "video-new".to_string(),
        },
        AppearanceAssetDigest {
            kind: "audio",
            device_path: "videos/done.wav".to_string(),
            size: 6,
            checksum: "audio-new".to_string(),
        },
    ];
    let remote = std::collections::HashMap::from([(
        "videos/done.mp4".to_string(),
        AssetRemoteStat {
            size: 99,
            checksum: "video-old".to_string(),
        },
    )]);

    assert_eq!(
        plan_appearance_sync_from_digests(&local, &remote, false),
        AppearanceSyncPlan::Full
    );
}

#[test]
fn appearance_sync_plan_uses_full_sync_when_p4_h264_stream_differs() {
    let local = vec![AppearanceAssetDigest {
        kind: "p4-h264",
        device_path: "p4/families/idle.default.h264".to_string(),
        size: 100,
        checksum: "h264-new".to_string(),
    }];
    let remote = std::collections::HashMap::from([(
        "p4/families/idle.default.h264".to_string(),
        AssetRemoteStat {
            size: 100,
            checksum: "h264-old".to_string(),
        },
    )]);

    assert_eq!(
        plan_appearance_sync_from_digests(&local, &remote, false),
        AppearanceSyncPlan::Full
    );
}

#[test]
fn appearance_sync_plan_uses_full_sync_when_remote_has_removed_audio() {
    let local = vec![AppearanceAssetDigest {
        kind: "video",
        device_path: "videos/done.mp4".to_string(),
        size: 100,
        checksum: "video-same".to_string(),
    }];
    let remote = std::collections::HashMap::from([
        (
            "videos/done.mp4".to_string(),
            AssetRemoteStat {
                size: 100,
                checksum: "video-same".to_string(),
            },
        ),
        (
            "videos/done.wav".to_string(),
            AssetRemoteStat {
                size: 6,
                checksum: "audio-removed".to_string(),
            },
        ),
    ]);

    assert_eq!(
        plan_appearance_sync_from_digests(&local, &remote, true),
        AppearanceSyncPlan::Full
    );
}

#[test]
fn appearance_sync_plan_skips_when_video_and_audio_match() {
    let local = vec![
        AppearanceAssetDigest {
            kind: "video",
            device_path: "videos/done.mp4".to_string(),
            size: 100,
            checksum: "video-same".to_string(),
        },
        AppearanceAssetDigest {
            kind: "audio",
            device_path: "videos/done.wav".to_string(),
            size: 6,
            checksum: "audio-same".to_string(),
        },
    ];
    let remote = std::collections::HashMap::from([
        (
            "videos/done.mp4".to_string(),
            AssetRemoteStat {
                size: 100,
                checksum: "video-same".to_string(),
            },
        ),
        (
            "videos/done.wav".to_string(),
            AssetRemoteStat {
                size: 6,
                checksum: "audio-same".to_string(),
            },
        ),
    ]);

    assert_eq!(
        plan_appearance_sync_from_digests(&local, &remote, false),
        AppearanceSyncPlan::Skip
    );
}

#[test]
fn appearance_sync_timeout_phase_detection_identifies_protocol_gated_steps() {
    assert_eq!(
        parse_missing_asset_ack_phase(
            "未收到板端素材 OTA 确认: transferId=t phase=stat path=videos/done.mp4"
        ),
        Some(AppearanceAssetAckPhase::Stat)
    );
    assert_eq!(
        parse_missing_asset_ack_phase(
            "未收到板端素材 OTA 确认: transferId=t phase=file path=videos/done.mp4"
        ),
        Some(AppearanceAssetAckPhase::File)
    );
    assert_eq!(
        parse_missing_asset_ack_phase("未收到板端素材 OTA 确认: transferId=t phase=patch"),
        Some(AppearanceAssetAckPhase::Patch)
    );
    assert_eq!(
        parse_missing_asset_ack_phase("未收到板端素材 OTA 确认: transferId=t phase=commit"),
        Some(AppearanceAssetAckPhase::Commit)
    );
    assert_eq!(parse_missing_asset_ack_phase("板端素材 OTA 写入失败"), None);
}

#[test]
fn appearance_sync_legacy_retry_is_limited_to_newer_protocol_phases() {
    assert!(should_retry_appearance_with_legacy_full_sync(
        "未收到板端素材 OTA 确认: transferId=t phase=stat path=videos/done.mp4"
    ));
    assert!(should_retry_appearance_with_legacy_full_sync(
        "未收到板端素材 OTA 确认: transferId=t phase=file path=videos/done.mp4"
    ));
    assert!(should_retry_appearance_with_legacy_full_sync(
        "未收到板端素材 OTA 确认: transferId=t phase=patch"
    ));
    assert!(!should_retry_appearance_with_legacy_full_sync(
        "未收到板端素材 OTA 确认: transferId=t phase=begin"
    ));
    assert!(!should_retry_appearance_with_legacy_full_sync(
        "未收到板端素材 OTA 确认: transferId=t phase=commit"
    ));
}

#[test]
fn rescan_keeps_only_a_live_identified_usb_session() {
    let mut active = super::disconnected_usb_status();
    active.connected = true;
    active.transport = "usb".into();
    active.board_device_id = "p4-123456789abc".into();
    active.port_name = "/dev/cu.wchusbserial-test".into();
    active.connection_id = "42".into();
    assert!(active.reusable_for_rescan());
    for transient in [
        super::UsbConnectionStatus { connected: false, ..active.clone() },
        super::UsbConnectionStatus { transport: "ble".into(), ..active.clone() },
        super::UsbConnectionStatus { board_wedged: true, ..active.clone() },
        super::UsbConnectionStatus { board_device_id: String::new(), ..active.clone() },
        super::UsbConnectionStatus { port_name: String::new(), ..active.clone() },
        super::UsbConnectionStatus { connection_id: "0".into(), ..active },
    ] {
        assert!(!transient.reusable_for_rescan());
    }
}

#[test]
fn verified_wch_reconnect_keeps_physical_rx_without_enumeration_hints() {
    for port in ["/dev/cu.wchusbserial1", "/dev/cu.USB-Enhanced-Serial"] {
        assert!(use_physical_rx_worker("esp-p4", P4_UNIFIED_UART_BAUD, false, port));
        assert!(!use_physical_rx_worker("linux", P4_UNIFIED_UART_BAUD, true, port));
        assert!(!use_physical_rx_worker("esp-p4", 115200, true, port));
    }
    assert!(!use_physical_rx_worker("esp-p4", P4_UNIFIED_UART_BAUD, false, "other"));
    assert!(use_physical_rx_worker("esp-p4", P4_UNIFIED_UART_BAUD, true, "other"));
}

#[test]
fn ptt_58_gap_retires_only_one_capture_then_recovers_across_fragmented_reads() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use serde_json::json;
    // A driver may return a burst, a partial line or a transient EINTR.
    // Exercise the real buffered reader, JSON framing and audio validator.
    struct Bursts(std::io::Cursor<Vec<u8>>, usize);
    impl std::io::Read for Bursts {
        fn read(&mut self, dst: &mut [u8]) -> std::io::Result<usize> {
            self.1 += 1;
            let size = [0, 228, 319, 512, 8192, 1, 2048][self.1 % 7];
            if size == 0 { return Err(std::io::ErrorKind::Interrupted.into()); }
            let n = dst.len().min(size);
            self.0.read(&mut dst[..n])
        }
    }
    let mut wire = Vec::new();
    let mut emit = |topic: &str, payload: serde_json::Value| {
        wire.extend(json!({"topic":topic, "payload":payload}).to_string().as_bytes());
        wire.push(b'\n');
    };
    let checksum = |hash: u64, data: &[u8]| data.iter().fold(hash, |h, b|
        (h ^ u64::from(*b)).wrapping_mul(0x100000001b3));
    let offset = 0xcbf29ce484222325;
    for id in ["broken", "fresh"] {
        emit("audio/begin", json!({"sessionId":id,"boardDeviceId":"board-p4",
            "format":"pcm_s16le","sampleRate":16000,"channels":1,"bitsPerSample":16}));
        let mut total = offset;
        for seq in 0..80u8 {
            let pcm = [seq; 640];
            total = checksum(total, &pcm);
            if id == "broken" && seq == 58 { continue; }
            emit("audio/chunk", json!({"sessionId":id, "seq":seq,"bytes":640,
                "checksum":format!("{:016x}",checksum(offset,&pcm)), "data":STANDARD.encode(pcm)}));
        }
        emit("audio/end", json!({"sessionId":id,"chunks":80,"bytes":80*640,
            "reason":"released","checksum":format!("{total:016x}")}));
    }
    let mut relay = crate::usb_audio::UsbAudioRelay::default();
    assert_eq!(relay.configure(true, 50001, false)["ok"], true);
    let rx = receive_buffer::ReceiveBuffer::start(Bursts(std::io::Cursor::new(wire),0),
        Arc::new(AtomicBool::new(false))).unwrap();
    let mut reader = BufReader::new(rx);
    let mut line = Vec::new();
    let mut rejected = 0;
    let mut accepted = [0, 0];
    let mut complete = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = match read_serial_frame(&mut reader, &mut line) {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(error) if error.kind() == std::io::ErrorKind::TimedOut && Instant::now() < deadline => continue,
            Err(error) => panic!("unexpected serial read failure: {error}"),
        };
        let msg = parse_serial_frame(&frame).unwrap();
        if let Some(event) = relay.handle(&msg.topic, &msg.payload) {
            if event["terminalAlreadyReported"] != true && event["ok"] == false {
                assert_eq!(event["error"], "audio sequence mismatch: expected 58, got 59");
                rejected += 1;
            }
        }
        if let Some(chunk) = relay.take_validated_chunk() {
            let i = usize::from(chunk.session_id == "fresh");
            assert_eq!(chunk.sequence, accepted[i]);
            assert_eq!(chunk.pcm, vec![chunk.sequence as u8; 640]);
            accepted[i] += 1;
        }
        if let Some(done) = relay.take_completed() {
            complete.push((done.session_id, done.total_bytes));
        }
    }
    assert_eq!(rejected, 1);
    assert_eq!(accepted, [58, 80]);
    assert_eq!(complete, vec![("fresh".to_owned(), 80 * 640)]);
}

#[test]
fn r368_ptt_repairs_the_short_ninth_sequence_across_fragmented_serial_reads() {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    use serde_json::json;

    let mut wire = Vec::new();
    let mut emit = |topic: &str, payload: serde_json::Value| {
        wire.extend(json!({"topic":topic, "payload":payload}).to_string().as_bytes());
        wire.extend_from_slice(b"\r\n");
    };
    emit("audio/begin", json!({"sessionId":"ptt","boardDeviceId":"board-p4","captureOwner":"",
        "voiceFeedbackToken":7,"conversation":false,"conversationSessionId":"","transport":"usb-jsonl-pcm-v1","format":"pcm_s16le",
        "sampleRate":16000,"channels":1,"bitsPerSample":16}));
    let mut stream = 0xcbf29ce484222325u64;
    let expected = |seq: u64| (0..640).map(|i| ((i + seq) % 251) as u8).collect::<Vec<_>>();
    for seq in 0..12 {
        let pcm = expected(seq);
        let mut frame = 0xcbf29ce484222325u64;
        for &b in &pcm {
            frame = (frame ^ u64::from(b)).wrapping_mul(0x100000001b3);
            stream = (stream ^ u64::from(b)).wrapping_mul(0x100000001b3);
        }
        let mut data = STANDARD.encode(&pcm);
        let mut parity = [0u8; 128];
        for (i, byte) in data.bytes().enumerate() {
            parity[i % 128] ^= byte;
        }
        if seq == 9 {
            data.replace_range(193..257, "");
            assert_eq!(data.len(), 792);
            assert_eq!(STANDARD.decode(&data).unwrap().len(), 592);
        }
        emit("audio/chunk", json!({"sessionId":"ptt","seq":seq,"bytes":640,
            "checksum":format!("{frame:016x}"),"data":data,"pttXor128":STANDARD.encode(parity),
            "aec":false,"conversationSessionId":""}));
    }
    emit("audio/end", json!({"sessionId":"ptt","chunks":12,"bytes":7680,
        "reason":"released","checksum":format!("{stream:016x}")}));

    let mut relay = crate::usb_audio::UsbAudioRelay::default();
    let scope = ("board-p4", "17", "0123456789abcdef");
    relay.configure_scoped(true, 50001, false, scope.0, scope.1, scope.2);
    let rx = receive_buffer::ReceiveBuffer::start(
        std::io::Cursor::new(wire), Arc::new(AtomicBool::new(false)),
    ).unwrap();
    // Force many partial reads through the real JSONL parser, including
    // splits inside the parity string as well as the PCM string.
    let mut reader = BufReader::with_capacity(61, rx);
    let mut line = Vec::new();
    let mut accepted = 0;
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let frame = match read_serial_frame(&mut reader, &mut line) {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut && Instant::now() < deadline => continue,
            Err(e) => panic!("unexpected serial read failure: {e}"),
        };
        let msg = parse_serial_frame(&frame).unwrap();
        if let Some(event) = relay.handle_scoped(&msg.topic, &msg.payload, scope.0, scope.1, scope.2) {
            assert_eq!(event["ok"], true);
        }
        if let Some(chunk) = relay.take_validated_chunk() {
            assert_eq!(chunk.sequence, accepted);
            assert_eq!(chunk.pcm, expected(accepted));
            accepted += 1;
        }
    }
    assert_eq!(accepted, 12);
    assert_eq!(relay.take_completed().unwrap().total_bytes, 7680);
}

#[test]
fn stalled_tx_retires_only_the_failing_idle_generation_even_with_fresh_rx() {
    struct Timeout;
    impl Write for Timeout {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::TimedOut.into())
        }
        fn flush(&mut self) -> std::io::Result<()> { panic!("unexpected drain") }
    }
    let (manager, _) = background_test_manager(0);
    manager.connection.lock().unwrap().as_mut().unwrap().writer = Box::new(Timeout);
    let fail = || {
        manager.last_rx_activity_ms.store(crate::current_timestamp_ms(), Ordering::Release);
        let err = manager.send_host_heartbeat(&manager.status(), crate::current_timestamp_ms(), true).unwrap_err();
        assert!(err.starts_with("Live serial write failed:"), "{err}");
    };
    for _ in 0..4 {
        fail();
        assert!(!manager.retire_stalled_transmitter("1"));
    }
    assert!(manager.send_widget_data("p4-test", &serde_json::json!({})).unwrap_err().contains("稍后"));
    fail();
    assert!(!manager.retire_stalled_transmitter("2"));
    assert!(!manager.retire_silent_heartbeat_generation("1", 30_000));
    {
        let _guard = manager.firmware_reconnect_guard.lock().unwrap();
        assert!(!manager.retire_stalled_transmitter("1"));
    }
    {
        let _guard = manager.asset_transfer_guard.lock().unwrap();
        assert!(!manager.retire_stalled_transmitter("1"));
    }
    let capture = manager.connection.lock().unwrap().as_ref().unwrap().capture_active.clone();
    capture.store(true, Ordering::Release);
    assert!(!manager.retire_stalled_transmitter("1"));
    capture.store(false, Ordering::Release);
    manager.connection.lock().unwrap().as_mut().unwrap().writer = Box::new(std::io::sink());
    manager.send_host_heartbeat(&manager.status(), crate::current_timestamp_ms(), true).unwrap();
    assert!(!manager.retire_stalled_transmitter("1"));
    manager.connection.lock().unwrap().as_mut().unwrap().writer = Box::new(Timeout);
    for _ in 0..5 { fail(); }
    assert!(manager.retire_stalled_transmitter("1"));
    assert!(!manager.status().connected);
}

#[test]
fn failed_writer_disconnects_once_and_cannot_clear_a_new_waiter() {
    struct Partial(bool);
    impl Write for Partial {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if !self.0 { self.0 = true; return Ok(bytes.len().min(2)); }
            Err(std::io::ErrorKind::TimedOut.into())
        }
        fn flush(&mut self) -> std::io::Result<()> { panic!("unexpected drain") }
    }
    for reader_first in [true, false] {
        let (manager, _) = background_test_manager(0);
        let (tx, rx) = std::sync::mpsc::channel();
        manager.set_disconnect_listener(Arc::new(move |board| tx.send(board).unwrap()));
        let waiter = manager.register_asset_ack_waiter("old", "activate", None, None).unwrap();
        manager.connection.lock().unwrap().as_mut().unwrap().writer = Box::new(Partial(false));
        let err = manager.send_widget_data("p4-test", &serde_json::json!({"data":"sample"})).unwrap_err();
        assert!(err.starts_with("Live serial write failed:"), "{err}");
        assert!(!manager.status().connected);
        let _guard = manager.connect_guard.lock().unwrap();
        assert!(manager.finish_failed_reader(reader_first.then_some(1)));
        assert_eq!(rx.try_recv().unwrap(), "p4-test");
        assert!(matches!(waiter.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected)));
        let (fresh, _) = background_test_manager(0);
        let mut next = fresh.connection.lock().unwrap().take().unwrap();
        next.connection_id = 2;
        *manager.connection.lock().unwrap() = Some(next);
        manager.inbound_owner.publish(2);
        let new = manager.register_asset_ack_waiter("new", "activate", None, None).unwrap();
        assert!(!manager.finish_failed_reader(Some(1)));
        assert!(!manager.finish_failed_reader(None));
        assert!(matches!(new.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        assert!(rx.try_recv().is_err());
        assert!(manager.status().connected);
    }
}

#[test]
fn widget_snapshot_yields_to_occupied_wire_without_blocking_a_transfer() {
    let (manager, topics) = background_test_manager(0);
    let _busy = manager.wire_guard.lock().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let sender = manager.clone();
    let thread = std::thread::spawn(move || {
        let _ = tx.send(sender.send_widget_data("p4-test", &serde_json::json!({})));
    });
    let result = rx.recv_timeout(Duration::from_secs(1));
    drop(_busy);
    thread.join().unwrap();
    assert!(result.unwrap().unwrap_err().contains("稍后"));
    assert!(manager.asset_transfer_guard.try_lock().is_ok());
    assert!(topics.lock().unwrap().is_empty());
}

#[test]
fn usb_inventory_read_retries_only_one_real_timeout_with_a_fresh_request() {
    use std::sync::mpsc;
    struct InventoryWire {
        line: Vec<u8>,
        requests: mpsc::Sender<String>,
        waiters: Arc<Mutex<Vec<DeviceResponseWaiter>>>,
        previous: Option<String>,
        mode: &'static str,
    }
    impl Write for InventoryWire {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.line.extend_from_slice(bytes);
            if self.line.ends_with(b"\n") {
                let request: serde_json::Value = serde_json::from_slice(&self.line).unwrap();
                self.line.clear();
                assert_eq!(request["topic"], "widget/list");
                let id = request["payload"]["requestId"].as_str().unwrap().to_owned();
                self.requests.send(id.clone()).unwrap();
                let respond = |id: &str, ok: bool| {
                    resolve_device_response(&self.waiters, "widget/inventory", &serde_json::json!({
                        "boardDeviceId":"p4-test", "requestId":id, "ok":ok,
                        "error":"device response timed out for widget/list", "items":[]
                    }));
                };
                match self.mode {
                    "ok" => respond(&id, true),
                    "reject" => respond(&id, false),
                    "disconnect" => self.waiters.lock().unwrap().clear(),
                    "repair" if self.previous.is_some() => {
                        respond(self.previous.as_ref().unwrap(), false);
                        respond(&id, true);
                    }
                    _ => {}
                }
                self.previous = Some(id);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    for (mode, count) in [
        ("ok", 1), ("repair", 2), ("lost", 2), ("reject", 1), ("disconnect", 1),
        ("reconnect", 1), ("audio", 1), ("busy", 0),
    ] {
        let (manager, _) = background_test_manager(0);
        let (requests, received) = mpsc::channel();
        {
            let mut slot = manager.connection.lock().unwrap();
            let conn = slot.as_mut().unwrap();
            conn.capabilities["widgetInventory"] = true.into();
            conn.writer = Box::new(InventoryWire {
                line: vec![], requests, waiters: manager.device_response_waiters.clone(),
                previous: None, mode,
            });
        }
        manager.activate_memory_test_connection();
        let (status, generation) = manager.connected_board_snapshot("p4-test").unwrap();
        let mut ids = Vec::new();
        let result = if mode == "ok" {
            manager.query_widget_inventory("p4-test")
        } else if mode == "reconnect" || mode == "audio" {
            std::thread::scope(|scope| {
                let call = scope.spawn(|| manager.read_usb_inventory(&status, generation, Duration::from_millis(250)));
                ids.push(received.recv_timeout(Duration::from_secs(1)).unwrap());
                if mode == "reconnect" {
                    manager.connection.lock().unwrap().as_mut().unwrap().connection_id += 1;
                    manager.activate_memory_test_connection();
                } else {
                    manager.media_requests_pending.store(1, Ordering::Release);
                }
                call.join().unwrap()
            })
        } else {
            if mode == "busy" { manager.media_requests_pending.store(1, Ordering::Release); }
            manager.read_usb_inventory(&status, generation, Duration::from_millis(8))
        };
        ids.extend(received.try_iter());
        assert_eq!(ids.len(), count, "{mode}");
        if count == 2 { assert_ne!(ids[0], ids[1]); }
        assert_eq!(result.is_ok(), matches!(mode, "ok" | "repair"), "{mode}: {result:?}");
        if let Ok(reply) = result { assert_eq!(reply["requestId"], ids.last().unwrap().as_str()); }
        assert!(manager.device_response_waiters.lock().unwrap().is_empty());
    }
}
