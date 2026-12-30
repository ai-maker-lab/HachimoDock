//! A final, framed sleep announcement is a one-shot lease on the open
//! USB-UART bridge. Neither timeouts nor a remembered COM path grant a lease.
//! Windows can resume a sealed notice on the same uninterrupted PnP
//! attachment. Discovery never pulses. Only an explicit user action can.
use super::*;
use serde_json::{json, Value};
use std::sync::Weak;

#[cfg(windows)]
mod restart;
#[cfg(windows)]
mod windows_bridge;

pub(super) const ASLEEP: &str =
    "设备正在定时休眠，可在定时休眠设置中修改计划或关闭开关并唤醒设备。";
const STALE: &str = "设备休眠状态已变化，请重新确认设备。";
const BUSY: &str = "设备正在使用，请稍后再唤醒。";
const UNSUPPORTED: &str = "当前连接不支持远程唤醒，请给原设备重新接电。";
const FAILED: &str = "未确认唤醒，未重复操作。请检查设备供电和 USB 连接。";
const SETTLE: Duration = Duration::from_millis(800);
const RECONNECT: Duration = Duration::from_secs(45);
const WORK_CALENDAR: &str = "cn-2025-2027-v1";

fn notice_limit_ms(repeat: &str, work_calendar: bool) -> u64 {
    // A nine-day holiday can span two weekends. Only the calendar-aware
    // weekday mode is allowed to exceed the original four-day limit.
    let days = if work_calendar && repeat == "weekdays" {
        15
    } else {
        4
    };
    days * 86_400_000
}

trait Pulse: Send + Sync {
    fn pulse(&self) -> Result<(), String>;
}

// Strong ownership stays inside the ordinary writer. No extra serial descriptor
// can outlive disconnect or keep a Windows COM port open during reconnect.
type Port = Mutex<Box<dyn serialport::SerialPort>>;
struct Writer(Arc<Port>);
impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .map_err(|_| std::io::Error::other(FAILED))?
            .write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0
            .lock()
            .map_err(|_| std::io::Error::other(FAILED))?
            .flush()
    }
}

impl Pulse for Port {
    fn pulse(&self) -> Result<(), String> {
        let mut port = self.try_lock().map_err(|_| BUSY)?;
        // Release both modem lines before pulling EN low. DTR must stay
        // deasserted during reset so the P4 boots the installed application.
        port.write_request_to_send(false).map_err(|_| FAILED)?;
        port.write_data_terminal_ready(false).map_err(|_| FAILED)?;
        let asserted = port.write_request_to_send(true);
        if asserted.is_ok() {
            thread::sleep(Duration::from_millis(100));
        }
        // Even a failed driver call can have changed the line.
        let released = port.write_request_to_send(false);
        asserted.and(released).map_err(|_| FAILED.to_owned())
    }
}

struct Bridge {
    device: UsbDeviceInfo,
    control: Weak<dyn Pulse>,
}

struct Notice {
    generation: u64,
    work_calendar: bool,
    board: String,
    boot: String,
    plan: Value,
    wake: u64,
    since: Instant,
    lifetime: Duration,
}

impl Notice {
    fn validated(
        status: &UsbConnectionStatus,
        generation: u64,
        nonce: Option<&str>,
        p: &Value,
        now: u64,
    ) -> Option<Self> {
        let caps = &status.capabilities;
        let nonce = nonce.filter(|s| control_integrity::valid_nonce(s))?;
        let plan = &caps["sleepScheduleValue"];
        let wake = p["wakeUtcMs"].as_u64()?;
        let delay = wake.checked_sub(now)?;
        let work_calendar = caps["sleepWorkCalendar"] == WORK_CALENDAR;
        if !status.connected
            || status.transport != "usb"
            || status.runtime != "esp-p4"
            || status.board_device_id.is_empty()
            || status.connection_id != generation.to_string()
            || !bubble_pixels::valid_boot(&status.boot_id)
            || caps["sleepWake"] != "p4-sleep-wake-v1"
            || caps["sleepSchedule"] != "p4-sleep-schedule-v1"
            || caps["serialControlIntegrity"] != control_integrity::ENGINE
            || caps["serialControlNonce"] != nonce
            || p["serialControlNonce"] != nonce
            || p["boardDeviceId"] != status.board_device_id
            || p["bootId"] != status.boot_id
            || p["enabled"] != true
            || !matches!(p["repeat"].as_str(), Some("daily" | "weekdays"))
            || p["sleepMinute"].as_u64()? >= 1440
            || p["wakeMinute"].as_u64()? >= p["sleepMinute"].as_u64()?
            || !["enabled", "repeat", "wakeMinute", "sleepMinute"]
                .iter()
                .all(|&k| p[k] == plan[k])
            || !(1..=notice_limit_ms(p["repeat"].as_str()?, work_calendar)).contains(&delay)
        {
            return None;
        }
        Some(Self {
            generation,
            work_calendar,
            board: status.board_device_id.clone(),
            boot: status.boot_id.clone(),
            plan: plan.clone(),
            wake,
            since: Instant::now(),
            lifetime: Duration::from_millis(delay),
        })
    }

    fn remaining(&self) -> Duration {
        Duration::from_millis(self.wake.saturating_sub(crate::current_timestamp_ms()))
            .min(self.lifetime.saturating_sub(self.since.elapsed()))
    }
    fn can_pulse(&self) -> bool {
        // Don't race a normal timer boot.
        self.remaining() > Duration::from_secs(10)
    }
    fn matches(&self, board: &str, connection: &str, boot: &str) -> bool {
        self.board == board && self.generation.to_string() == connection && self.boot == boot
    }
}

#[derive(Default)]
struct Inner {
    bridge: Option<Bridge>,
    notice: Option<Notice>,
    #[cfg(windows)]
    recovery: restart::Recovery,
    // Absolute deadline shared with the explicit wake-and-save operation.
    reconnect: Option<(Instant, UsbDeviceInfo)>,
}

impl Inner {
    fn parked(&self) -> bool {
        #[cfg(windows)]
        {
            self.recovery.port.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    // Consume the permission to pulse BEFORE the reader releases its dispatch
    // gate. The generation fence stays up until retirement, so ordinary
    // writers still cannot use the old connection. Neither repeated scans nor
    // a delayed first boot frame may extend the reconnect window.
    fn resume_discovery(&mut self) -> Option<Instant> {
        self.notice.take()?;
        #[cfg(windows)]
        self.recovery.release();
        let device = self.bridge.as_ref()?.device.clone();
        let deadline = Instant::now() + RECONNECT;
        self.reconnect = Some((deadline, device));
        Some(deadline)
    }
}

#[derive(Default)]
pub(super) struct State {
    // Independent of the wire, RX and transfer locks. Reconnect must remain
    // able to probe, negotiate the session, and receive a settings ACK.
    saving_plan: Mutex<()>,
    #[cfg(windows)]
    recovery_path: OnceLock<PathBuf>,
    generation: AtomicU64,
    inner: Mutex<Inner>,
}

impl State {
    pub(super) fn attach(
        &self,
        port: Box<dyn serialport::SerialPort>,
        info: Option<&UsbDeviceInfo>,
    ) -> Box<dyn Write + Send> {
        #[cfg(windows)]
        let attachment = self.recovery_path.get().and_then(|path| {
            // A fresh verified handshake supersedes any earlier notice.
            let _ = std::fs::remove_file(path);
            let device = info.filter(|d| (d.vid, d.pid) == (0x1a86, 0x55d3))?;
            windows_bridge::attachment(&device.port_name)
        });
        let Ok(mut inner) = self.inner.lock() else {
            return port;
        };
        self.generation.store(0, Ordering::Release);
        *inner = Inner::default();
        #[cfg(windows)]
        {
            inner.recovery.attachment = attachment;
        }
        let Some(device) = info.filter(|d| (d.vid, d.pid) == (0x1a86, 0x55d3)) else {
            return port;
        };
        let handle = Arc::new(Mutex::new(port));
        let control: Arc<dyn Pulse> = handle.clone();
        inner.bridge = Some(Bridge {
            device: device.clone(),
            control: Arc::downgrade(&control),
        });
        Box::new(Writer(handle))
    }

    pub(super) fn has_notice(&self, generation: u64) -> bool {
        generation != 0 && self.generation.load(Ordering::Acquire) == generation
    }

    // A timer may fire before the host's clock reaches the announced time.
    // Any RX invalidates the old sleep notice. Only a fresh HELLO can bind.
    pub(super) fn prefer_after_rx(&self, generation: u64) {
        if let Ok(mut inner) = self.inner.lock() {
            if self.has_notice(generation) {
                let _ = inner.resume_discovery();
            }
        }
    }

    pub(super) fn forget(&self, generation: u64) {
        if !self.has_notice(generation) {
            return;
        }
        if let Ok(mut inner) = self.inner.lock() {
            if self.has_notice(generation) {
                self.generation.store(0, Ordering::Release);
                inner.notice = None;
                #[cfg(windows)]
                inner.recovery.release();
            }
        }
    }

    pub(super) fn accepts_reconnect(&self, device: &UsbDeviceInfo) -> bool {
        self.inner.lock().is_ok_and(|inner| {
            inner.reconnect.as_ref().is_none_or(|(deadline, prior)| {
                Instant::now() >= *deadline || prior.matches_scan(Some(device))
            })
        })
    }
}

impl UsbSerialManager {
    pub(crate) fn reserve_wake_save(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        self.sleep_wake
            .saving_plan
            .try_lock()
            .map_err(|_| BUSY.into())
    }

    // Boot settings automatically fetch the whole catalog on reconnection.
    // Wait before acquiring the shared transfer mutex, never while holding it.
    pub(super) fn wait_for_wake_save(&self) -> Result<(), String> {
        let start = Instant::now();
        loop {
            match self.sleep_wake.saving_plan.try_lock() {
                Ok(_) => return Ok(()),
                Err(std::sync::TryLockError::WouldBlock)
                    if !self.is_shutting_down() && start.elapsed() < Duration::from_secs(12) =>
                {
                    thread::sleep(Duration::from_millis(25));
                }
                _ => return Err("正在唤醒设备，请稍后刷新组件列表。".into()),
            }
        }
    }

    pub(crate) fn auto_wake_candidate(&self, device: &UsbDeviceInfo) -> bool {
        self.sleeping_device().is_none() && self.sleep_wake.accepts_reconnect(device)
    }

    // Called under the reader dispatch gate after validation of framing.
    // The final packet must not wait behind a writer holding connection.
    pub(super) fn record_sleep(
        &self,
        generation: u64,
        nonce: Option<&str>,
        payload: &Value,
    ) -> bool {
        let Ok(mut status) = self.status_snapshot.lock() else {
            return false;
        };
        let Some(notice) = Notice::validated(
            &status,
            generation,
            nonce,
            payload,
            crate::current_timestamp_ms(),
        ) else {
            return false;
        };
        if !self.inbound_owner.is_current(generation) || self.is_shutting_down() {
            return false;
        }
        let Ok(mut inner) = self.sleep_wake.inner.lock() else {
            return false;
        };
        #[cfg(windows)]
        let receipt = restart::Receipt::capture(&notice, &inner, &status);
        inner.notice = Some(notice);
        self.sleep_wake
            .generation
            .store(generation, Ordering::Release);
        *status = disconnected_usb_status();
        drop(inner);
        drop(status);
        #[cfg(windows)]
        if let Some(receipt) = receipt {
            self.sleep_wake.persist_receipt(generation, receipt);
        }
        if let Ok(mut conn) = self.connection.try_lock() {
            if let Some(c) = conn.as_mut().filter(|c| c.connection_id == generation) {
                c.connected = false;
                cache_usb_status(&self.status_snapshot, Some(c));
            }
        }
        true
    }

    pub(crate) fn sleeping_device(&self) -> Option<Value> {
        if self.is_shutting_down() {
            return None;
        }
        let mut inner = self.sleep_wake.inner.lock().ok()?;
        let n = inner.notice.as_ref()?;
        if !inner.parked() && !self.inbound_owner.is_current(n.generation) {
            return None;
        }
        #[cfg(windows)]
        if !inner.recovery.quiet() {
            let _ = inner.resume_discovery();
            return None;
        }
        if n.remaining().is_zero() {
            let _ = inner.resume_discovery();
            return None;
        }
        let can_wake = n.can_pulse()
            && inner
                .bridge
                .as_ref()
                .is_some_and(|b| b.control.strong_count() != 0);
        Some(
            json!({"boardDeviceId":n.board,"bootId":n.boot,"connectionId":n.generation.to_string(),
            "wakeUtcMs":n.wake, "enabled":true,"repeat":n.plan["repeat"],"wakeMinute":n.plan["wakeMinute"],
            "sleepWorkCalendar":n.work_calendar.then_some(WORK_CALENDAR),
            "sleepMinute":n.plan["sleepMinute"],"canWake":can_wake,"restored":inner.parked()}),
        )
    }

    pub(crate) fn wake_sleeping_device(
        &self,
        board: &str,
        connection: &str,
        boot: &str,
    ) -> Result<Instant, String> {
        let wait = {
            let state = self.sleep_wake.inner.lock().map_err(|_| STALE)?;
            let n = state
                .notice
                .as_ref()
                .filter(|n| n.matches(board, connection, boot))
                .ok_or(STALE)?;
            SETTLE.saturating_sub(n.since.elapsed())
        };
        if !wait.is_zero() {
            thread::sleep(wait);
        }
        // Same lock order as heartbeat retirement. Never hold a dispatch or
        // connection gate while waiting for activity to finish.
        let _ota = self.try_firmware_connection_guard()?;
        let _connect = self.connect_guard.try_lock().map_err(|_| BUSY)?;
        let _transfer = self.asset_transfer_guard.try_lock().map_err(|_| BUSY)?;
        let dispatch = self.inbound_owner.try_lock().ok_or(BUSY)?;
        let wire = self.wire_guard.try_lock().map_err(|_| BUSY)?;
        let mut link = self.connection.try_lock().map_err(|_| BUSY)?;
        if self.is_shutting_down() {
            return Err(STALE.into());
        }
        if let Some(c) = link.as_mut() {
            self.refresh_pending_hello(c);
            if c.connected
                || !self.inbound_owner.is_current(c.connection_id)
                || c.cancel_reader.load(Ordering::Acquire)
                || c.board_device_id != board
                || c.capabilities["debugBootId"] != boot
                || !self.sleep_wake.has_notice(c.connection_id)
            {
                return Err(STALE.into());
            }
        }
        if link
            .as_ref()
            .is_some_and(|c| c.capture_active.load(Ordering::Acquire))
            || self.appearance_sync_active.load(Ordering::Acquire)
            || self.serial_body_write_active.load(Ordering::Acquire)
            || self.media_requests_pending.load(Ordering::Acquire) != 0
        {
            return Err(BUSY.into());
        }
        let mut state = self.sleep_wake.inner.lock().map_err(|_| STALE)?;
        let n = state
            .notice
            .as_ref()
            .filter(|n| n.matches(board, connection, boot))
            .ok_or(STALE)?;
        if !n.can_pulse() || !self.sleep_wake.has_notice(n.generation) {
            return Err(STALE.into());
        }
        let bridge = state.bridge.as_ref().ok_or(UNSUPPORTED)?;
        let port_name = &bridge.device.port_name;
        match link.as_ref() {
            Some(c)
                if !state.parked()
                    && n.generation == c.connection_id
                    && n.plan == c.capabilities["sleepScheduleValue"]
                    && port_name.eq_ignore_ascii_case(&c.port_name) => {}
            None if state.parked() => {}
            _ => return Err(STALE.into()),
        }
        self.ensure_wire_available(port_name, Some(board))?;
        let control = bridge.control.upgrade().ok_or(UNSUPPORTED)?;
        #[cfg(windows)]
        {
            if !state.recovery.still_attached(port_name) || !state.recovery.quiet() {
                let _ = state.resume_discovery();
                return Err(STALE.into());
            }
            state.recovery.consume()?;
        }
        let deadline = state.resume_discovery().ok_or(UNSUPPORTED)?;
        self.sleep_wake.generation.store(0, Ordering::Release);
        drop(state);
        if let Some(c) = link.as_ref() {
            c.cancel_reader.store(true, Ordering::Release);
            self.inbound_owner.retire(c.connection_id);
        }
        let old = link.take();
        cache_usb_status(&self.status_snapshot, None);
        drop(link);
        drop(wire);
        drop(dispatch);
        let result = control.pulse();
        drop(control);
        drop(old);
        self.clear_inflight_waiters();
        if let Ok(mut bridge) = self.bubble_renderer.lock() {
            bridge.clear_peer();
        }
        result.map(|()| deadline)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOARD: &str = "p4-010203040506";
    const NONCE: &str = "0123456789abcdef0123456789abcdef";
    const BOOT: &str = "0123456789abcdef";

    struct Mock {
        pulses: Arc<AtomicUsize>,
        fails: bool,
    }
    impl Pulse for Mock {
        fn pulse(&self) -> Result<(), String> {
            self.pulses.fetch_add(1, Ordering::SeqCst);
            if self.fails {
                Err(FAILED.to_owned())
            } else {
                Ok(())
            }
        }
    }

    fn adapter(name: &str) -> UsbDeviceInfo {
        UsbDeviceInfo {
            port_name: name.into(),
            vid: 0x1a86,
            pid: 0x55d3,
            serial_number: "mock-bridge".into(),
            manufacturer: String::new(),
            product: String::new(),
        }
    }

    fn fixture() -> (UsbSerialManager, Value) {
        let usb = UsbSerialManager::new();
        let mut event =
            json!({"enabled":true, "repeat":"weekdays","wakeMinute":540,"sleepMinute":1140});
        *usb.connection.lock().unwrap() = Some(UsbConnection {
            connection_id: 7,
            port_name: "mock".to_owned(),
            baud_rate: P4_UNIFIED_UART_BAUD,
            writer: Box::new(Vec::<u8>::new()),
            board_device_id: BOARD.into(),
            runtime: "esp-p4".into(),
            device_model: String::new(),
            firmware: String::new(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 7,
            wire_protocol: String::new(),
            capabilities: json!({"sleepSchedule":"p4-sleep-schedule-v1","sleepWake":"p4-sleep-wake-v1",
                "debugBootId":BOOT,"sleepScheduleValue":event,"serialControlNonce":NONCE,
                "serialControlIntegrity":control_integrity::ENGINE,"serialControlOffer":control_integrity::ENGINE}),
            connected: true,
            cancel_reader: Arc::new(AtomicBool::new(false)),
            capture_active: Arc::new(AtomicBool::new(false)),
        });
        usb.activate_memory_test_connection();
        event["serialControlNonce"] = json!(NONCE);
        event["bootId"] = json!(BOOT);
        event["boardDeviceId"] = json!(BOARD);
        event["wakeUtcMs"] = json!(crate::current_timestamp_ms() + 90_000);
        (usb, event)
    }

    fn armed(fails: bool) -> (UsbSerialManager, Arc<Mock>) {
        let (usb, event) = fixture();
        let port = Arc::new(Mock {
            pulses: Arc::new(AtomicUsize::new(0)),
            fails,
        });
        let shared: Arc<dyn Pulse> = port.clone();
        usb.sleep_wake.inner.lock().unwrap().bridge = Some(Bridge {
            device: adapter("mock"),
            control: Arc::downgrade(&shared),
        });
        assert!(usb.record_sleep(7, Some(NONCE), &event));
        usb.sleep_wake
            .inner
            .lock()
            .unwrap()
            .notice
            .as_mut()
            .unwrap()
            .since -= SETTLE;
        (usb, port)
    }

    #[test]
    fn accepts_only_framed_matching_sleep_and_forgets_it_on_physical_eof() {
        for framed in [false, true] {
            let (usb, event) = fixture();
            let mut bytes =
                serde_json::to_vec(&json!({"topic":"system/sleeping","payload":event})).unwrap();
            if framed {
                let mut header = format!(
                    "!P4C1:{:05}:{:08x}:",
                    bytes.len(),
                    control_integrity::fingerprint(&bytes)
                )
                .into_bytes();
                header.append(&mut bytes);
                bytes = header;
            }
            bytes.push(b'\n');
            let events = AtomicUsize::new(0);
            usb.read_connected(
                std::io::Cursor::new(bytes),
                7,
                P4_UNIFIED_UART_BAUD,
                Arc::new(AtomicBool::new(false)),
                Arc::new(AtomicBool::new(false)),
                true,
                Some(NONCE.into()),
                |topic, _| {
                    assert_eq!(topic, "system/sleeping");
                    let status = usb.sleeping_device().unwrap();
                    assert_eq!(status["canWake"], false);
                    assert!(status.get("serialControlNonce").is_none());
                    assert_eq!(status["connectionId"], "7");
                    assert!(!usb.status().connected);
                    events.fetch_add(1, Ordering::Relaxed);
                },
            );
            assert_eq!(events.load(Ordering::Relaxed), usize::from(framed));
            assert!(usb.sleeping_device().is_none());
        }
    }

    #[test]
    fn long_holiday_notice_requires_calendar_support_and_weekday_mode() {
        let (usb, mut event) = fixture();
        let now = crate::current_timestamp_ms();
        event["wakeUtcMs"] = json!(now + 10 * 86_400_000_u64);
        assert!(!usb.record_sleep(7, Some(NONCE), &event));
        usb.status_snapshot.lock().unwrap().capabilities["sleepWorkCalendar"] =
            json!(WORK_CALENDAR);
        assert!(usb.record_sleep(7, Some(NONCE), &event));
        assert_eq!(
            usb.sleeping_device().unwrap()["sleepWorkCalendar"],
            WORK_CALENDAR
        );
        assert_eq!(notice_limit_ms("daily", true), 4 * 86_400_000);
    }

    #[test]
    fn arbitrary_sleep_or_port_silence_never_arms_a_pulse() {
        let (usb, event) = fixture();
        for (field, value) in [
            ("boardDeviceId", json!("other")),
            ("bootId", json!("f123456789abcdef")),
            ("serialControlNonce", json!("bad")),
            ("wakeUtcMs", json!(2)),
            ("repeat", json!("daily")),
            ("sleepMinute", json!(800)),
            ("enabled", json!(false)),
        ] {
            let mut altered = event.clone();
            altered[field] = value;
            assert!(!usb.record_sleep(7, Some(NONCE), &altered));
        }
        assert!(!usb.record_sleep(8, Some(NONCE), &event));
        assert!(!usb.record_sleep(7, None, &event));
        assert!(usb.sleeping_device().is_none());
        assert!(usb.status().connected);
        assert!(usb.wake_sleeping_device(BOARD, "7", BOOT).is_err());
    }

    #[test]
    fn explicit_wake_consumes_lease_even_after_a_driver_error_and_pins_reconnect() {
        for fails in [false, true] {
            let (usb, port) = armed(fails);
            assert!(usb.sleeping_device().unwrap()["canWake"] == true);
            assert!(!usb.retire_silent_heartbeat_generation("7", 0));
            assert!(usb.wake_sleeping_device("other", "7", BOOT).is_err());
            assert!(usb.wake_sleeping_device(BOARD, "8", BOOT).is_err());
            assert!(usb.wake_sleeping_device(BOARD, "7", "other").is_err());
            for gate in [
                &usb.asset_transfer_guard,
                &usb.firmware_reconnect_guard,
                &usb.wire_guard,
            ] {
                let _held = gate.lock().unwrap();
                assert!(usb.wake_sleeping_device(BOARD, "7", BOOT).is_err());
            }
            assert_eq!(port.pulses.load(Ordering::SeqCst), 0);
            let before = Instant::now();
            let result = usb.wake_sleeping_device(BOARD, "7", BOOT);
            assert_eq!(result.is_err(), fails);
            let deadline = {
                let state = usb.sleep_wake.inner.lock().unwrap();
                state.reconnect.as_ref().unwrap().0
            };
            assert!(deadline >= before + Duration::from_secs(45));
            if let Ok(until) = result {
                assert_eq!(until, deadline);
            }
            assert!(usb.sleeping_device().is_none());
            assert!(!usb.inbound_owner.is_current(7));
            assert!(usb.wake_sleeping_device(BOARD, "7", BOOT).is_err());
            assert_eq!(port.pulses.load(Ordering::SeqCst), 1);
            assert!(!usb.sleep_wake.accepts_reconnect(&adapter("other")));
            let mut other = adapter("mock");
            other.serial_number = "changed".into();
            assert!(!usb.sleep_wake.accepts_reconnect(&other));
            assert!(usb.sleep_wake.accepts_reconnect(&adapter("mock")));
        }
    }

    #[test]
    fn timer_and_first_rx_prefer_only_the_original_adapter_without_pulsing() {
        for early_rx in [false, true] {
            let (usb, port) = armed(false);
            assert!(!usb.auto_wake_candidate(&adapter("mock")));
            usb.sleep_wake.prefer_after_rx(6);
            assert!(usb.sleeping_device().is_some());
            if early_rx {
                usb.sleep_wake.prefer_after_rx(7);
            } else {
                let mut state = usb.sleep_wake.inner.lock().unwrap();
                state.notice.as_mut().unwrap().lifetime = Duration::ZERO;
            }
            assert!(!usb.auto_wake_candidate(&adapter("other")));
            assert!(usb.auto_wake_candidate(&adapter("mock")));
            let mut replacement = adapter("mock");
            replacement.serial_number = "replaced".into();
            assert!(!usb.auto_wake_candidate(&replacement));
            assert!(usb.sleeping_device().is_none());
            assert!(usb.wake_sleeping_device(BOARD, "7", BOOT).is_err());
            assert_eq!(port.pulses.load(Ordering::SeqCst), 0);

            // A late boot frame and reader retirement cannot reset the clock.
            {
                let mut state = usb.sleep_wake.inner.lock().unwrap();
                state.reconnect.as_mut().unwrap().0 = Instant::now();
            }
            usb.sleep_wake.prefer_after_rx(7);
            usb.sleep_wake.forget(7);
            assert!(usb.auto_wake_candidate(&adapter("other")));
        }
    }

    #[test]
    fn early_rx_preference_survives_retirement_but_an_unplug_alone_does_not_pin() {
        for rx in [false, true] {
            let (usb, _port) = armed(false);
            let input: &[u8] = if rx { b"boot\n" } else { b"" };
            usb.read_connected(
                std::io::Cursor::new(input),
                7,
                P4_UNIFIED_UART_BAUD,
                Arc::new(AtomicBool::new(false)),
                Arc::new(AtomicBool::new(false)),
                true,
                Some(NONCE.into()),
                |_, _| panic!("retired connection dispatched a boot frame"),
            );
            assert!(!usb.inbound_owner.is_current(7));
            assert_eq!(usb.auto_wake_candidate(&adapter("other")), !rx);
            assert!(usb.auto_wake_candidate(&adapter("mock")));
        }
    }

    #[test]
    fn a_plan_change_after_notice_prevents_an_explicit_pulse() {
        let (usb, port) = armed(false);
        {
            let mut link = usb.connection.lock().unwrap();
            link.as_mut().unwrap().capabilities["sleepScheduleValue"]["wakeMinute"] = json!(480);
        }
        assert_eq!(
            usb.wake_sleeping_device(BOARD, "7", BOOT).unwrap_err(),
            STALE
        );
        assert_eq!(port.pulses.load(Ordering::SeqCst), 0);
        assert!(usb.sleep_wake.inner.lock().unwrap().reconnect.is_none());
    }

    #[test]
    fn normal_timer_or_changed_handle_cannot_be_forced_to_reset() {
        for scenario in 0..4 {
            let (usb, port) = armed(false);
            match scenario {
                0 => {
                    usb.sleep_wake
                        .inner
                        .lock()
                        .unwrap()
                        .notice
                        .as_mut()
                        .unwrap()
                        .wake = crate::current_timestamp_ms() + 5_000
                }
                1 => usb.inbound_owner.retire(7),
                2 => usb.disconnect(),
                _ => usb
                    .connection
                    .lock()
                    .unwrap()
                    .as_mut()
                    .unwrap()
                    .capture_active
                    .store(true, Ordering::Release),
            }
            assert!(usb.wake_sleeping_device(BOARD, "7", BOOT).is_err());
            assert_eq!(port.pulses.load(Ordering::SeqCst), 0);
        }
    }
}
