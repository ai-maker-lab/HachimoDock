//! Verify boot and ownership on every attempt. Lost ACKs never authorize replay.
use super::*;
use crate::device_settings::{
    require_support, sleep_busy, sleep_busy_message, DeviceSetting, SLEEP_RETRY_MS, SLEEP_TOPIC,
    STALE,
};

const READINESS_POLL: Duration = Duration::from_millis(250);
const PROBE_TIMEOUT: Duration = Duration::from_millis(1200);
const NOT_READY: &str = "未能确认设备已空闲，定时休眠未更改。请检查连接后重试。";

/// New boards expose the write gate. R378 exposes the real audio owner,
/// independently of whether the player UI still says "playing".
fn readiness_busy(
    report: &serde_json::Value,
    board: &str,
    boot: &str,
) -> Result<Option<&'static str>, String> {
    if report["boardDeviceId"] != board || report["bootId"] != boot {
        return Err(STALE.into());
    }
    if report["ok"] != true {
        return Err(NOT_READY.into());
    }
    let rt = &report["runtime"];
    if let Some(ready) = rt.get("sleepScheduleReady") {
        return match ready.as_bool() {
            Some(true) if rt.get("sleepScheduleBusyReason").is_none() => Ok(None),
            Some(false) => Ok(Some(sleep_busy_message(
                rt["sleepScheduleBusyReason"].as_str(),
            ))),
            _ => Err(NOT_READY.into()),
        };
    }
    if rt.get("sleepScheduleBusyReason").is_some() {
        return Err(NOT_READY.into());
    }
    let playback = rt["audioPlaybackActive"].as_bool().ok_or(NOT_READY)?;
    let Some(media) = rt.get("audioResources") else {
        // Older audioOnly snapshots only attest to playback. The firmware's
        // final write gate is still authoritative for all other owners.
        return Ok(playback.then(|| sleep_busy_message(Some("playback"))));
    };
    if media["bootId"] != boot || media["ok"] != true {
        return Err(NOT_READY.into());
    }
    let reason = match media["audioResourceState"].as_str() {
        Some("idle") if media["audioActive"] == false && !playback => return Ok(None),
        Some("capture") => "recording",
        Some("conversation") => "conversation",
        Some("music") => "music",
        Some("playback") => "playback",
        _ if playback => "playback",
        _ => "audio_busy",
    };
    Ok(Some(sleep_busy_message(Some(reason))))
}

impl UsbSerialManager {
    pub(crate) fn set_device_setting(
        &self,
        board: &str,
        connection: &str,
        expected_boot: &str,
        setting: &DeviceSetting,
    ) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_millis(1800);
        self.apply_setting(board, connection, expected_boot, setting, deadline, None)
    }

    pub(crate) fn save_sleep_after_wake(
        &self,
        board: &str,
        connection: &str,
        expected_boot: &str,
        original: &DeviceSetting,
        setting: &DeviceSetting,
        deadline: Instant,
    ) -> Result<(), String> {
        if !matches!(original, DeviceSetting::Sleep { enabled: true, .. })
            || !matches!(setting, DeviceSetting::Sleep { .. })
        {
            return Err(STALE.into());
        }
        let before = serde_json::json!(original);
        if matches!(setting, DeviceSetting::Sleep { enabled: false, .. }) {
            let mut expected = serde_json::json!(setting);
            expected["enabled"] = true.into();
            if expected != before {
                return Err(STALE.into());
            }
        }
        // A component already in flight may finish, but never wait beyond
        // the original wake deadline, including probes and rejected writes.
        let limit = deadline.min(Instant::now() + Duration::from_secs(10));
        self.apply_setting(
            board,
            connection,
            expected_boot,
            setting,
            limit,
            Some(before),
        )
    }

    fn apply_setting(
        &self,
        board: &str,
        connection: &str,
        expected_boot: &str,
        setting: &DeviceSetting,
        deadline: Instant,
        wake_from: Option<serde_json::Value>,
    ) -> Result<(), String> {
        let waking = wake_from.is_some();
        let generation = connection.parse::<u64>().map_err(|_| STALE)?;
        let topic = setting.topic();
        let end = if waking {
            deadline
        } else {
            Instant::now() + Duration::from_secs(10)
        };
        let mut rejected = 0;
        let mut prior_plan = None;
        let mut first_idle = false;
        let mut last_busy = None;
        loop {
            let lock_end = if rejected == 0 { deadline } else { end };
            let transfer = loop {
                match self.asset_transfer_guard.try_lock() {
                    Ok(guard) => break guard,
                    Err(std::sync::TryLockError::WouldBlock)
                        if matches!(setting, DeviceSetting::Sleep { .. })
                            && Instant::now() < lock_end
                            && !self.is_shutting_down() =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(35));
                    }
                    _ => return Err("设备正在传输，请稍后再保存设置。".into()),
                }
            };
            let status = self.status(); // USB only, never fall back to BLE or another board.
            if !status.connected
                || status.board_wedged
                || generation == 0
                || crate::ble_transport::is_ble_generation(generation)
                || status.connection_id != connection
                || status.board_device_id != board
                || !bubble_pixels::valid_boot(&status.boot_id)
                || expected_boot != status.boot_id
            {
                return Err(STALE.into());
            }
            require_support(topic, &status.capabilities)?;
            let actual = &status.capabilities[setting.cache_key()];
            if prior_plan
                .as_ref()
                .is_some_and(|plan: &serde_json::Value| plan != actual)
            {
                return Err("设备的定时计划已变化，未覆盖新设置。".into());
            }
            if let Some(original) = &wake_from {
                if status.capabilities["sleepWake"] != "p4-sleep-wake-v1" {
                    return Err(STALE.into());
                }
                // The plan can change while waiting for an earlier transfer.
                if actual == &serde_json::json!(setting) {
                    return Ok(());
                }
                if actual != original {
                    return Err("设备的定时计划已变化，未覆盖新设置。".into());
                }
            }
            if self.is_shutting_down() || Instant::now() >= end {
                return Err(last_busy.unwrap_or_else(|| NOT_READY.to_owned()));
            }
            if waking || rejected > 0 {
                // Never hold the transfer lock during poll intervals or backoff.
                // The two observations straddle startup rather than relying on HELLO.
                let report = self
                    .send_device_payload_and_wait_until(
                        board,
                        Some(generation),
                        "diagnostics/query",
                        "diagnostics/status",
                        serde_json::json!({"audioOnly":true,"sleepScheduleOnly":true}),
                        Some(end.min(Instant::now() + PROBE_TIMEOUT)),
                    )
                    .map_err(|_| last_busy.clone().unwrap_or_else(|| NOT_READY.to_owned()))?;
                let busy = readiness_busy(&report, board, expected_boot)?;
                if busy.is_some() || !first_idle {
                    if let Some(message) = busy {
                        last_busy = Some(message.to_owned());
                    }
                    first_idle = busy.is_none();
                    prior_plan = Some(actual.clone());
                    drop(transfer);
                    std::thread::sleep(
                        READINESS_POLL.min(end.saturating_duration_since(Instant::now())),
                    );
                    continue;
                }
                if self.is_shutting_down() || Instant::now() >= end {
                    return Err(NOT_READY.into());
                }
            }
            let apply_now = waking
                && matches!(setting, DeviceSetting::Sleep { enabled: true, .. })
                && status.capabilities["sleepScheduleApplyNow"] == "p4-sleep-apply-now-v1";
            let ack = if topic == SLEEP_TOPIC {
                let mut payload = setting.payload();
                // R378 rejects any extra key. Only request an early policy
                // check for a user edit that crossed a deliberate wake.
                if apply_now {
                    payload["applyNow"] = true.into();
                }
                self.exchange_device_payload_until(
                    board,
                    Some(generation),
                    topic,
                    "protocol/ack",
                    payload,
                    Some(end),
                )?
            } else {
                self.send_device_payload_and_wait_scoped(
                    board,
                    Some(generation),
                    topic,
                    "protocol/ack",
                    setting.payload(),
                )?
            };
            if ack["requestTopic"] != topic {
                return Err("设备未确认本次设置请求，请重新读取设置。".into());
            }
            if topic == SLEEP_TOPIC && ack["ok"] == false {
                if ack["boardDeviceId"] != board || ack["bootId"] != expected_boot {
                    return Err(STALE.into());
                }
                if let Some(message) = sleep_busy(&ack, board, expected_boot) {
                    let Some(ms) = SLEEP_RETRY_MS.get(rejected) else {
                        return Err(message);
                    };
                    let delay = Duration::from_millis(*ms);
                    if Instant::now() + delay + READINESS_POLL >= end {
                        return Err(message);
                    }
                    prior_plan = Some(actual.clone());
                    last_busy = Some(message);
                    rejected += 1;
                    first_idle = false;
                    drop(transfer);
                    std::thread::sleep(delay);
                    continue;
                }
                return Err(match ack["code"].as_str() {
                    Some("device_busy") if ack["persisted"] == false => {
                        sleep_busy_message(ack["busyReason"].as_str())
                    }
                    Some("invalid_sleep_schedule") => {
                        "设备未接受时间设置，请核对系统时钟和休眠时间。"
                    }
                    Some("persist_failed") => "设备未能保存定时休眠，请检查设备存储后重试。",
                    _ => "设备未确认定时休眠设置，请重新连接后核对。",
                }
                .into());
            }
            setting.verify(&ack, board, &status.boot_id)?;

            let mut guard = self.connection.lock().map_err(|_| STALE)?;
            let c = guard.as_mut().ok_or(STALE)?;
            self.refresh_pending_hello(c);
            if !c.connected
                || c.connection_id != generation
                || c.board_device_id != board
                || c.cancel_reader.load(Ordering::Acquire)
                || !self.inbound_owner.is_current(generation)
                || c.capabilities["debugBootId"] != status.boot_id
            {
                return Err(STALE.into());
            }
            require_support(topic, &c.capabilities)?;
            c.capabilities[setting.cache_key()] = serde_json::json!(setting);
            cache_usb_status(&self.status_snapshot, Some(c));
            if apply_now && ack["applyNow"] != true {
                return Err("计划已保存，但设备未确认立即执行，请核对设备状态。".into());
            }
            return Ok(());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_settings::{Repeat, BOOT_TOPIC, SLEEP_TOPIC};
    use serde_json::{json, Value};

    const BOOT: &str = "0123456789abcdef";
    const BOARD: &str = "p4-test";

    #[derive(Default)]
    struct Device {
        probes: Vec<Value>,
        replies: Vec<Value>,
        observed: Vec<String>,
    }

    struct Writer {
        pending: Vec<u8>,
        waiters: Arc<Mutex<Vec<DeviceResponseWaiter>>>,
        requests: Arc<Mutex<Vec<Value>>>,
        persisted: bool,
        device: Arc<Mutex<Device>>,
    }

    impl Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.pending.extend_from_slice(bytes);
            if self.pending.ends_with(b"\n") {
                let message: Value = serde_json::from_slice(&self.pending).unwrap();
                self.pending.clear();
                let p = &message["payload"];
                let mut device = self.device.lock().unwrap();
                device
                    .observed
                    .push(message["topic"].as_str().unwrap().into());
                if message["topic"] == "diagnostics/query" {
                    assert_eq!(p["audioOnly"], true);
                    assert_eq!(p["sleepScheduleOnly"], true);
                    let runtime = if device.probes.is_empty() {
                        json!({"audioPlaybackActive":false, "audioResources":{
                          "bootId":BOOT, "ok":true, "audioResourceState":"idle","audioActive":false
                        }})
                    } else {
                        device.probes.remove(0)
                    };
                    resolve_device_response(
                        &self.waiters,
                        "diagnostics/status",
                        &json!({
                            "requestId":p["requestId"],"ok":true,"runtime":runtime,
                            "boardDeviceId":BOARD,"bootId":BOOT
                        }),
                    );
                    return Ok(bytes.len());
                }
                let topic = if p.get("componentId").is_some() {
                    BOOT_TOPIC
                } else {
                    SLEEP_TOPIC
                };
                assert_eq!(message["topic"], topic);
                let mut ack = json!({
                    "requestTopic":topic, "requestId":p["requestId"], "boardDeviceId":BOARD,
                    "bootId":BOOT, "ok":true, "persisted":self.persisted,
                });
                for key in [
                    "enabled",
                    "repeat",
                    "sleepMinute",
                    "wakeMinute",
                    "componentId",
                    "applyNow",
                ] {
                    if let Some(value) = p.get(key) {
                        ack[key] = value.clone();
                    }
                }
                self.requests.lock().unwrap().push(p.clone());
                if !device.replies.is_empty() {
                    let reply = device.replies.remove(0);
                    if reply.is_null() {
                        return Ok(bytes.len());
                    } // drop the ACK
                    for (field, value) in reply.as_object().unwrap() {
                        ack[field] = value.clone();
                    }
                }
                resolve_device_response(&self.waiters, "protocol/ack", &ack);
            }
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn fixture(persisted: bool) -> (UsbSerialManager, Arc<Mutex<Vec<Value>>>) {
        scripted(persisted, Arc::default())
    }

    fn scripted(
        persisted: bool,
        device: Arc<Mutex<Device>>,
    ) -> (UsbSerialManager, Arc<Mutex<Vec<Value>>>) {
        let usb = UsbSerialManager::new();
        let requests = Arc::new(Mutex::new(Vec::new()));
        *usb.connection.lock().unwrap() = Some(UsbConnection {
            connection_id: 1,
            port_name: "memory-sleep".into(),
            baud_rate: P4_USB_UART_BAUD,
            writer: Box::new(Writer {
                pending: Vec::new(),
                waiters: usb.device_response_waiters.clone(),
                requests: requests.clone(),
                persisted,
                device,
            }),
            board_device_id: BOARD.into(),
            runtime: "esp-p4".into(),
            device_model: String::new(),
            firmware: String::new(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 7,
            wire_protocol: String::new(),
            capabilities: json!({
                "sleepSchedule":"p4-sleep-schedule-v1","debugBootId":BOOT,
                "bootTarget":"p4-boot-target-v1","bootTargetValue":{"componentId":""},
                "sleepScheduleValue":{"enabled":false,"repeat":"daily","sleepMinute":1140,"wakeMinute":540},
            }),
            connected: true,
            cancel_reader: Arc::new(AtomicBool::new(false)),
            capture_active: Arc::new(AtomicBool::new(false)),
        });
        usb.activate_memory_test_connection();
        (usb, requests)
    }

    fn busy() -> Value {
        json!({"ok":false,"persisted":false,"code":"device_busy", "busyReason":"recording"})
    }

    fn original_plan() -> DeviceSetting {
        DeviceSetting::sleep(true, Repeat::Daily, 1140, 540).unwrap()
    }
    fn awake_plan(usb: &UsbSerialManager) -> DeviceSetting {
        let mut conn = usb.connection.lock().unwrap();
        let caps = &mut conn.as_mut().unwrap().capabilities;
        caps["sleepWake"] = "p4-sleep-wake-v1".into();
        caps["sleepScheduleValue"]["enabled"] = true.into();
        DeviceSetting::sleep(false, Repeat::Daily, 1140, 540).unwrap()
    }

    #[test]
    fn sleep_edit_after_wake_supports_r378_and_opted_in_early_apply() {
        for fast in [false, true] {
            let device = Arc::new(Mutex::new(Device {
                replies: vec![busy()],
                ..Device::default()
            }));
            let (usb, writes) = scripted(true, device);
            awake_plan(&usb);
            if fast {
                usb.connection
                    .lock()
                    .unwrap()
                    .as_mut()
                    .unwrap()
                    .capabilities["sleepScheduleApplyNow"] = json!("p4-sleep-apply-now-v1");
            }
            let edit = DeviceSetting::sleep(true, Repeat::Weekdays, 1350, 390).unwrap();
            usb.save_sleep_after_wake(
                BOARD,
                "1",
                BOOT,
                &original_plan(),
                &edit,
                Instant::now() + Duration::from_secs(6),
            )
            .unwrap();
            let sent = writes.lock().unwrap();
            assert_eq!(sent.len(), 2);
            for payload in sent.iter() {
                assert_eq!(payload["repeat"], "weekdays");
                assert_eq!(payload["enabled"], true);
                assert_eq!(payload["sleepMinute"], 1350);
                assert_eq!(payload["wakeMinute"], 390);
                if fast {
                    assert_eq!(payload["applyNow"], true);
                } else {
                    assert_eq!(payload.as_object().unwrap().len(), 7);
                    assert!(payload.get("applyNow").is_none());
                }
            }
            assert_eq!(usb.status().capabilities["sleepScheduleValue"], json!(edit));
        }
    }

    #[test]
    fn sleep_edit_rechecks_changed_hours_before_any_write() {
        let (usb, writes) = fixture(true);
        awake_plan(&usb);
        let edit = DeviceSetting::sleep(true, Repeat::Daily, 1380, 450).unwrap();
        usb.connection
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .capabilities["sleepScheduleValue"]["wakeMinute"] = json!(600);
        assert!(usb
            .save_sleep_after_wake(
                BOARD,
                "1",
                BOOT,
                &original_plan(),
                &edit,
                Instant::now() + Duration::from_secs(4)
            )
            .unwrap_err()
            .contains("已变化"));
        assert!(writes.lock().unwrap().is_empty());
    }

    #[test]
    fn sleep_edit_unconfirmed_fast_apply_keeps_persisted_plan_and_does_not_retry() {
        let device = Arc::new(Mutex::new(Device {
            replies: vec![json!({"applyNow":false})],
            ..Device::default()
        }));
        let (usb, writes) = scripted(true, device);
        awake_plan(&usb);
        usb.connection
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .capabilities["sleepScheduleApplyNow"] = json!("p4-sleep-apply-now-v1");
        let edit = DeviceSetting::sleep(true, Repeat::Daily, 1380, 450).unwrap();
        assert!(usb
            .save_sleep_after_wake(
                BOARD,
                "1",
                BOOT,
                &original_plan(),
                &edit,
                Instant::now() + Duration::from_secs(4)
            )
            .unwrap_err()
            .contains("计划已保存"));
        assert_eq!(writes.lock().unwrap().len(), 1);
        assert_eq!(usb.status().capabilities["sleepScheduleValue"], json!(edit));
    }

    #[test]
    fn sleep_wake_polls_until_two_consecutive_idle_observations() {
        let device = Arc::new(Mutex::new(Device {
            probes: vec![
                json!({"sleepScheduleReady":true}),
                json!({"sleepScheduleReady":false,"sleepScheduleBusyReason":"asset_transfer"}),
                json!({"audioPlaybackActive":true}),
            ],
            ..Device::default()
        }));
        let (usb, writes) = scripted(true, device.clone());
        let plan = awake_plan(&usb);
        usb.save_sleep_after_wake(
            BOARD,
            "1",
            BOOT,
            &original_plan(),
            &plan,
            Instant::now() + Duration::from_secs(4),
        )
        .unwrap();
        let events = &device.lock().unwrap().observed;
        assert_eq!(events.len(), 6);
        assert!(events[..5].iter().all(|event| event == "diagnostics/query"));
        assert_eq!(events[5], SLEEP_TOPIC);
        assert_eq!(writes.lock().unwrap().len(), 1);
        assert_eq!(
            usb.status().capabilities["sleepScheduleValue"]["enabled"],
            false
        );
    }

    #[test]
    fn sleep_schedule_retries_only_proven_busy_and_uses_fresh_request_ids() {
        let legacy = json!({"ok":false,"persisted":false,"code":"device_busy"});
        let device = Arc::new(Mutex::new(Device {
            replies: vec![legacy, busy()],
            ..Device::default()
        }));
        let (usb, writes) = scripted(true, device.clone());
        let plan = DeviceSetting::sleep(true, Repeat::Daily, 1238, 1237).unwrap();
        usb.set_device_setting(BOARD, "1", BOOT, &plan).unwrap();
        let writes = writes.lock().unwrap();
        assert_eq!(writes.len(), 3);
        assert!(writes
            .windows(2)
            .all(|pair| pair[0]["requestId"] != pair[1]["requestId"]));
        assert_eq!(usb.status().capabilities["sleepScheduleValue"], json!(plan));
    }

    #[test]
    fn sleep_schedule_rejection_budget_preserves_the_previous_plan() {
        let device = Arc::new(Mutex::new(Device {
            replies: vec![busy(); 3],
            ..Device::default()
        }));
        let (usb, writes) = scripted(true, device);
        let plan = awake_plan(&usb);
        let err = usb
            .save_sleep_after_wake(
                BOARD,
                "1",
                BOOT,
                &original_plan(),
                &plan,
                Instant::now() + Duration::from_secs(5),
            )
            .unwrap_err();
        assert!(err.contains("录音"));
        assert_eq!(writes.lock().unwrap().len(), 3);
        assert_eq!(
            usb.status().capabilities["sleepScheduleValue"]["enabled"],
            true
        );
    }

    #[test]
    fn sleep_schedule_no_replay_of_ambiguous_or_foreign_responses() {
        for (key, value) in [
            ("bootId", json!("1123456789abcdef")),
            ("boardDeviceId", json!("other")),
            ("requestTopic", json!(BOOT_TOPIC)),
            ("persisted", Value::Null),
            ("ok", Value::Null),
            ("code", json!("persist_failed")),
            ("persisted", json!(true)),
            ("busyReason", json!("transport")),
        ] {
            let mut ack = busy();
            ack[key] = value;
            let (usb, writes) = scripted(
                true,
                Arc::new(Mutex::new(Device {
                    replies: vec![ack],
                    ..Device::default()
                })),
            );
            let plan = DeviceSetting::sleep(true, Repeat::Daily, 1238, 1237).unwrap();
            assert!(usb.set_device_setting(BOARD, "1", BOOT, &plan).is_err());
            assert_eq!(writes.lock().unwrap().len(), 1);
            assert_eq!(
                usb.status().capabilities["sleepScheduleValue"]["enabled"],
                false
            );
        }
    }

    #[test]
    fn sleep_wake_missing_ack_does_not_replay_or_change_cache() {
        let (usb, writes) = scripted(
            true,
            Arc::new(Mutex::new(Device {
                replies: vec![Value::Null],
                ..Device::default()
            })),
        );
        let plan = awake_plan(&usb);
        assert!(usb
            .save_sleep_after_wake(
                BOARD,
                "1",
                BOOT,
                &original_plan(),
                &plan,
                Instant::now() + Duration::from_millis(900)
            )
            .is_err());
        assert_eq!(writes.lock().unwrap().len(), 1);
        assert_eq!(
            usb.status().capabilities["sleepScheduleValue"]["enabled"],
            true
        );
    }

    #[test]
    fn sleep_wake_invalid_probe_never_writes() {
        for report in [
            json!({"sleepScheduleReady":"true"}),
            json!({"sleepScheduleReady":true,"sleepScheduleBusyReason":"ota"}),
            json!({"audioPlaybackActive":false,"audioResources":{"bootId":"other","ok":true}}),
        ] {
            let (usb, writes) = scripted(
                true,
                Arc::new(Mutex::new(Device {
                    probes: vec![report],
                    ..Device::default()
                })),
            );
            let plan = awake_plan(&usb);
            assert!(usb
                .save_sleep_after_wake(
                    BOARD,
                    "1",
                    BOOT,
                    &original_plan(),
                    &plan,
                    Instant::now() + Duration::from_secs(3)
                )
                .is_err());
            assert!(writes.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn wake_disable_precedes_catalog_without_holding_the_wire_or_duplicating_a_write() {
        let (usb, requests) = fixture(true);
        let plan = DeviceSetting::sleep(false, Repeat::Daily, 1140, 540).unwrap();
        {
            let mut conn = usb.connection.lock().unwrap();
            let caps = &mut conn.as_mut().unwrap().capabilities;
            caps["sleepWake"] = "p4-sleep-wake-v1".into();
            caps["sleepScheduleValue"]["enabled"] = true.into();
        }
        let priority = usb.reserve_wake_save().unwrap();
        assert!(usb.reserve_wake_save().is_err());
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = usb.clone();
        let reader = std::thread::spawn(move || {
            worker.wait_for_wake_save().unwrap();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(80)).is_err());
        assert!(usb.wire_guard.try_lock().is_ok());
        assert!(usb.asset_transfer_guard.try_lock().is_ok());
        let deadline = Instant::now() + Duration::from_secs(3);
        let changed = DeviceSetting::sleep(false, Repeat::Daily, 1100, 540).unwrap();
        assert!(usb
            .save_sleep_after_wake(BOARD, "1", BOOT, &original_plan(), &changed, deadline)
            .is_err());
        assert!(usb
            .save_sleep_after_wake(BOARD, "1", BOOT, &original_plan(), &plan, Instant::now())
            .is_err());
        assert!(requests.lock().unwrap().is_empty());
        usb.save_sleep_after_wake(BOARD, "1", BOOT, &original_plan(), &plan, deadline)
            .unwrap();
        usb.save_sleep_after_wake(BOARD, "1", BOOT, &original_plan(), &plan, deadline)
            .unwrap();
        assert_eq!(requests.lock().unwrap().len(), 1);
        drop(priority);
        rx.recv_timeout(Duration::from_secs(1)).unwrap();
        reader.join().unwrap();
    }

    #[test]
    fn wake_waits_out_an_existing_slow_catalog_but_never_replays_a_failed_ack() {
        let (usb, requests) = fixture(false);
        {
            let mut conn = usb.connection.lock().unwrap();
            let caps = &mut conn.as_mut().unwrap().capabilities;
            caps["sleepWake"] = "p4-sleep-wake-v1".into();
            caps["sleepScheduleValue"]["enabled"] = true.into();
        }
        let busy = usb.asset_transfer_guard.lock().unwrap();
        let worker = usb.clone();
        let task = std::thread::spawn(move || {
            let plan = DeviceSetting::sleep(false, Repeat::Daily, 1140, 540).unwrap();
            worker.save_sleep_after_wake(
                BOARD,
                "1",
                BOOT,
                &original_plan(),
                &plan,
                Instant::now() + Duration::from_secs(6),
            )
        });
        std::thread::sleep(Duration::from_millis(1900));
        assert!(requests.lock().unwrap().is_empty());
        drop(busy);
        assert!(task.join().unwrap().is_err());
        assert_eq!(requests.lock().unwrap().len(), 1);
        assert_eq!(
            usb.status().capabilities["sleepScheduleValue"]["enabled"],
            true
        );
    }

    #[test]
    fn boot_target_usb_saves_without_touching_sleep_schedule() {
        for persisted in [true, false] {
            let (usb, requests) = fixture(persisted);
            let before = usb.status().capabilities["sleepScheduleValue"].clone();
            for id in ["clock", ""] {
                let plan = DeviceSetting::boot_target(id.into()).unwrap();
                assert_eq!(
                    usb.set_device_setting(BOARD, "1", BOOT, &plan).is_ok(),
                    persisted
                );
                let expected = if persisted { id } else { "" };
                let status = usb.status();
                assert_eq!(
                    status.capabilities["bootTargetValue"],
                    json!({"componentId":expected})
                );
                assert_eq!(status.capabilities["sleepScheduleValue"], before);
                assert_eq!(
                    usb.status_snapshot.lock().unwrap().capabilities,
                    status.capabilities
                );
            }
            let sent = requests.lock().unwrap();
            assert_eq!(sent.len(), 2);
            for (p, id) in sent.iter().zip(["clock", ""]) {
                assert_eq!(p.as_object().unwrap().len(), 2);
                assert_eq!(p["componentId"], id);
                assert!(p["requestId"]
                    .as_str()
                    .unwrap()
                    .starts_with("device-request-"));
            }
        }
    }

    #[test]
    fn boot_target_unsupported_or_rebooted_device_cannot_receive_write() {
        let (usb, requests) = fixture(true);
        let plan = DeviceSetting::boot_target("clock".into()).unwrap();
        assert!(usb
            .set_device_setting(BOARD, "1", "0000000000000001", &plan)
            .is_err());
        usb.connection
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .capabilities["bootTarget"] = Value::Null;
        assert!(usb.set_device_setting(BOARD, "1", BOOT, &plan).is_err());
        assert!(requests.lock().unwrap().is_empty());
    }

    #[test]
    fn sleep_schedule_usb_single_write_and_cache_only_after_persistence() {
        let plan = DeviceSetting::sleep(true, Repeat::Weekdays, 1379, 479).unwrap();
        for persisted in [true, false] {
            let (usb, requests) = fixture(persisted);
            let before = usb.status().capabilities["sleepScheduleValue"].clone();
            assert_eq!(
                usb.set_device_setting(BOARD, "1", BOOT, &plan).is_ok(),
                persisted
            );
            let sent = requests.lock().unwrap();
            assert_eq!(sent.len(), 1);
            let p = &sent[0];
            assert_eq!(p.as_object().unwrap().len(), 7);
            assert!(p["requestId"]
                .as_str()
                .unwrap()
                .starts_with("device-request-"));
            assert!(p["utcMs"].is_u64());
            assert!((-840..=840).contains(&p["utcOffsetMinutes"].as_i64().unwrap()));
            let expected = if persisted { json!(plan) } else { before };
            assert_eq!(usb.status().capabilities["sleepScheduleValue"], expected);
            assert_eq!(
                usb.status_snapshot.lock().unwrap().capabilities["sleepScheduleValue"],
                expected
            );
        }
    }

    #[test]
    fn sleep_schedule_usb_rejects_changed_target_and_old_firmware_without_sending() {
        let (usb, requests) = fixture(true);
        let plan = DeviceSetting::sleep(true, Repeat::Daily, 1380, 480).unwrap();
        for (board, connection, boot) in [
            (BOARD, "1", "0000000000000001"),
            (BOARD, "2", BOOT),
            ("other", "1", BOOT),
        ] {
            assert!(usb
                .set_device_setting(board, connection, boot, &plan)
                .is_err());
        }
        usb.connection
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .capabilities["sleepSchedule"] = Value::Null;
        assert!(usb.set_device_setting(BOARD, "1", BOOT, &plan).is_err());
        assert!(requests.lock().unwrap().is_empty());
    }
}
