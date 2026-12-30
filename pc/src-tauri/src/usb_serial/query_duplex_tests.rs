use super::*;

#[derive(Default)]
struct CheckedState {
    bytes: Vec<u8>,
    flushes: usize,
    transient_after_prefix: bool,
}

struct CheckedWriter {
    pause: Arc<AtomicBool>,
    expected: bool,
    state: Arc<Mutex<CheckedState>>,
}

impl Write for CheckedWriter {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        assert_eq!(self.pause.load(Ordering::Acquire), self.expected);
        let mut state = self.state.lock().unwrap();
        if state.transient_after_prefix && state.bytes.len() >= 7 {
            state.transient_after_prefix = false;
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "synthetic zero progress"));
        }
        let count = bytes.len().min(7);
        state.bytes.extend_from_slice(&bytes[..count]);
        Ok(count)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        assert!(self.expected, "bounded query must not flush");
        self.state.lock().unwrap().flushes += 1;
        Ok(())
    }
}

fn manager(expected_pause: bool, transient: bool) -> (UsbSerialManager, Arc<Mutex<CheckedState>>) {
    let manager = UsbSerialManager::new();
    let state = Arc::new(Mutex::new(CheckedState {
        transient_after_prefix: transient,
        ..CheckedState::default()
    }));
    *manager.connection.lock().unwrap() = Some(UsbConnection {
        connection_id: 1, port_name: "memory-query-duplex".into(), baud_rate: P4_USB_UART_BAUD,
        writer: Box::new(CheckedWriter {
            pause: manager.serial_body_write_active.clone(), expected: expected_pause, state: state.clone(),
        }),
        board_device_id: "p4-memory".into(), runtime: "esp-p4".into(), device_model: String::new(),
        firmware: String::new(), build_id: String::new(), git_sha: String::new(), build_dirty: false,
        protocol_schema: 7, wire_protocol: String::new(), capabilities: serde_json::Value::Null,
        connected: true, cancel_reader: Arc::new(AtomicBool::new(false)),
        capture_active: Arc::new(AtomicBool::new(false)),
    });
manager.activate_memory_test_connection();
    (manager, state)
}

#[test]
fn diagnostic_query_manager_keeps_rx_and_resumes_only_unwritten_suffix() {
    let (manager, state) = manager(false, true);
    let payload = serde_json::json!({"requestId": "memory-once", "unused": "x".repeat(180)});
    manager.send("diagnostics/query", &payload).unwrap();
    let state = state.lock().unwrap();
    let expected = format!("{}\n", serde_json::json!({"topic":"diagnostics/query", "payload":payload}));
    assert_eq!(state.bytes, expected.as_bytes(), "no logical frame replay or duplicated prefix");
    assert_eq!(state.flushes, 0);
    assert!(!state.transient_after_prefix);
    assert!(!manager.serial_body_write_active.load(Ordering::Acquire));
    assert!(manager.connection.lock().unwrap().as_ref().unwrap().connected);
}

#[test]
fn ordinary_mutation_still_pauses_and_keeps_legacy_flush_policy() {
    let (manager, state) = manager(true, false);
    manager.send("widget/activate", &serde_json::json!({"widgetId":"memory-only"})).unwrap();
    assert!(!manager.serial_body_write_active.load(Ordering::Acquire));
    let state = state.lock().unwrap();
    assert_eq!(state.bytes.iter().filter(|&&byte| byte == b'\n').count(), 1);
    #[cfg(target_os = "macos")]
    assert_eq!(state.flushes, 0);
    #[cfg(not(target_os = "macos"))]
    assert!(state.flushes > 0);
}

#[test]
fn diagnostic_whitelist_does_not_include_nearby_actions_or_bulk() {
    assert!(serial_frame_is_bounded("diagnostics/query", false));
    assert!(serial_frame_is_bounded("system/heartbeat", false));
    assert!(serial_frame_is_bounded("debug/identity", false));
    for topic in ["debug/identity/start", "debug/identity-extra", "debug/restart", "diagnostics/touch-test", "diagnostics/query-extra", "diagnostics/query/start",
        "widget/activate", "asset/query", "asset/raw-chunk", "firmware/query", "firmware/begin"] {
        assert!(!serial_frame_is_bounded(topic, false), "{topic}");
    }
}

#[test]
fn connected_memory_fixture_cannot_send_after_dispatch_retirement_or_cancel() {
    for cancelled in [false, true] {
        let (manager, state) = manager(false, false);
        assert!(manager.inbound_owner.is_current(1));
        if cancelled {
            manager.connection.lock().unwrap().as_ref().unwrap().cancel_reader.store(true, Ordering::Release);
        } else {
            let _dispatch = manager.inbound_owner.lock().unwrap();
            manager.inbound_owner.retire(1);
        }
        assert!(manager.connection.lock().unwrap().as_ref().unwrap().connected,
            "physical connected flag alone must not grant admission");
        if cancelled {
            assert!(!manager.status().connected, "cancelled connection is correctly reported offline");
        }
        let error = manager.send("diagnostics/query", &serde_json::json!({"requestId":"retired"})).unwrap_err();
        assert!(error.contains("USB connection retired"));
        assert!(state.lock().unwrap().bytes.is_empty());
        assert!(manager.device_response_waiters.lock().unwrap().is_empty());
    }
}

const RTC_BOOT: &str = "0123456789abcdef";

// Exercise the real serial writer and ACK registry. Lose the first reply, send
// it late during the second query, then answer busy and finally quiescent.
struct AppearancePort {
    pending: Vec<u8>,
    queries: Arc<Mutex<Vec<serde_json::Value>>>,
    waiters: Arc<Mutex<Vec<AssetAckWaiter>>>,
}

impl Write for AppearancePort {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        use serde_json::json;
        self.pending.extend_from_slice(bytes);
        while let Some(end) = self.pending.iter().position(|&b| b == b'\n') {
            let line = self.pending.drain(..=end).collect::<Vec<_>>();
            let frame: serde_json::Value = serde_json::from_slice(&line).unwrap();
            assert_eq!(frame["topic"], "asset/slot-query");
            let p = &frame["payload"];
            assert_eq!(p["scope"], "global");
            assert_eq!(p["expectedBoardDeviceId"], "p4-memory");
            assert_eq!(p["expectedBootId"], RTC_BOOT);
            assert_eq!(p["observationSchema"], appearance_recovery::SCHEMA);
            assert_eq!(p["queryNonce"], p["transferId"]);
            let mut queries = self.queries.lock().unwrap();
            assert!(!queries.iter().any(|nonce| nonce == &p["queryNonce"]));
            queries.push(p["queryNonce"].clone());
            if queries.len() == 1 {
                continue;
            }
            let ready = |nonce: &serde_json::Value| json!({
                "phase":"slot-query", "transferId":nonce, "queryNonce":nonce, "ok":true,
                "observationSchema":appearance_recovery::SCHEMA, "boardDeviceId":"p4-memory",
                "bootId":RTC_BOOT, "serialized":true, "quiescent":true, "nativeIoEpoch":7,
                "activeSlot":1, "slots":[{"slot":0,"valid":true,"packId":"builtin"},
                                       {"slot":1,"valid":true,"packId":"current"}],
                "snapshotChanged":false, "assetTransferActive":false, "rawReceiving":false,
                "appearanceOwnerActive":false, "assetFileOpen":false, "assetSlotPending":false,
                "nativeTransferActive":false, "nativeReceiving":false, "nativeWorkerPending":false,
                "protocolWorkerPending":false, "storageWorkerPending":false,
                "firmwareOtaActive":false, "rebootPending":false
            });
            if queries.len() == 2 {
                resolve_asset_ack(&self.waiters, "asset/ack", &ready(&queries[0]));
                resolve_asset_ack(&self.waiters, "asset/ack", &json!({
                    "phase":"slot-query", "transferId":p["transferId"], "queryNonce":p["queryNonce"],
                    "observationSchema":appearance_recovery::SCHEMA, "boardDeviceId":"p4-memory",
                    "bootId":RTC_BOOT, "serialized":true, "quiescent":false, "proof":false,
                    "ok":false, "errorCode":"appearance_query_busy"
                }));
            } else {
                resolve_asset_ack(&self.waiters, "asset/ack", &ready(&p["queryNonce"]));
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

fn appearance_manager() -> (UsbSerialManager, Arc<Mutex<Vec<serde_json::Value>>>) {
    let (usb, _) = manager(false, false);
    let queries = Arc::new(Mutex::new(Vec::new()));
    {
        let mut connection = usb.connection.lock().unwrap();
        let port = connection.as_mut().unwrap();
        port.capabilities = serde_json::json!({
            "debugBootId":RTC_BOOT, "appearance":{"quiescentQuery":appearance_recovery::SCHEMA}
        });
        port.writer = Box::new(AppearancePort {
            pending: Vec::new(), queries: queries.clone(), waiters: usb.asset_ack_waiters.clone(),
        });
        cache_usb_status(&usb.status_snapshot, Some(port));
    }
    (usb, queries)
}

fn assert_appearance_query_released(usb: &UsbSerialManager) {
    assert!(!usb.appearance_sync_active.load(Ordering::Acquire));
    assert!(usb.asset_transfer_guard.try_lock().is_ok());
    assert!(usb.asset_ack_waiters.lock().unwrap().is_empty());
}

#[test]
fn realtime_appearance_lost_ack_releases_owner_and_late_reply_cannot_satisfy_next_key() {
    let (usb, queries) = appearance_manager();
    let query = |deadline| usb.query_realtime_appearance("p4-memory", 1, RTC_BOOT, deadline);
    let started = Instant::now();
    let deadline = started + Duration::from_millis(100);
    assert_eq!(query(deadline).unwrap_err(), "appearance_recovery_query_unknown_no_replay");
    assert!(Instant::now() >= deadline && started.elapsed() < Duration::from_secs(2));
    assert_eq!(queries.lock().unwrap().len(), 1, "never replay a missing ACK");
    assert_appearance_query_released(&usb);

    let busy = query(Instant::now() + Duration::from_secs(1)).unwrap_err();
    assert_eq!(busy, "appearance_recovery_waiting_quiescence");
    assert_appearance_query_released(&usb);
    let observed = query(Instant::now() + Duration::from_secs(1)).unwrap();
    assert_eq!(observed["activeSlot"], 1);
    assert_eq!(observed["activePackId"], "current");
    assert_eq!(observed["boardDeviceId"], "p4-memory");
    assert_eq!(observed["bootId"], RTC_BOOT);
    assert_eq!(observed["connectionId"], "1");
    assert_eq!(queries.lock().unwrap().len(), 3);
    assert_appearance_query_released(&usb);
}

#[test]
fn realtime_appearance_rejects_stale_origin_or_expired_key_before_writing() {
    let (usb, queries) = appearance_manager();
    let now = Instant::now();
    let valid_until = now + Duration::from_secs(1);
    for (generation, boot, deadline, expected) in [
        (1, "fedcba9876543210", valid_until, "appearance_recovery_connection_changed"),
        (2, RTC_BOOT, valid_until, "appearance_recovery_connection_changed"),
        (1, RTC_BOOT, now, "appearance_recovery_key_expired"),
    ] {
        assert_eq!(usb.query_realtime_appearance("p4-memory", generation, boot, deadline).unwrap_err(), expected);
        assert!(queries.lock().unwrap().is_empty());
        assert_appearance_query_released(&usb);
    }
}
