//! Resume a previously authenticated sleep notice, never a live USB session.
//! The parked handle is exclusive and has no writer in the normal connection
//! table. RX stays queued in the driver until inspection; it revokes the notice.
use super::*;

const PURPOSE: &str = "usb-sleep-receipt-v1";
const FILE: &str = "usb-sleep-v1.json";

fn uptime_ms() -> u64 {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
    }
    // SAFETY: The uptime clock has no pointer parameters or preconditions.
    unsafe { GetTickCount64() }
}

#[derive(Default)]
pub(super) struct Recovery {
    pub(super) attachment: Option<String>,
    pub(super) port: Option<Arc<Port>>,
    file: Option<PathBuf>,
}

impl Recovery {
    pub(super) fn quiet(&self) -> bool {
        self.port.as_ref().is_none_or(|port| {
            port.try_lock()
                .is_ok_and(|p| matches!(p.bytes_to_read(), Ok(0)))
        })
    }

    pub(super) fn still_attached(&self, name: &str) -> bool {
        match &self.attachment {
            Some(id) => windows_bridge::attachment(name).as_ref() == Some(id),
            None => self.port.is_none(),
        }
    }

    // Delete before pulsing, even if a later driver call or HELLO fails.
    pub(super) fn consume(&mut self) -> Result<(), String> {
        if let Some(path) = &self.file {
            match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err("无法清除休眠记录，未执行唤醒，请稍后重试。".into()),
            }
            self.file = None;
        }
        Ok(())
    }

    pub(super) fn release(&mut self) {
        let _ = self.consume();
        self.port = None;
    }
}

// Explicit allowlist: never serialize HELLO, control nonces or other settings.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Receipt {
    port: String,
    attachment: String,
    baud: u32,
    board: String,
    boot: String,
    repeat: String,
    #[serde(default)]
    work_calendar: bool,
    sleep_minute: u16,
    wake_minute: u16,
    wake: u64,
    saved: u64,
    ticks: u64,
}

impl Receipt {
    pub(super) fn capture(n: &Notice, state: &Inner, status: &UsbConnectionStatus) -> Option<Self> {
        let port = &state.bridge.as_ref()?.device.port_name;
        if !port.eq_ignore_ascii_case(&status.port_name) || state.parked() {
            return None;
        }
        Some(Self {
            port: port.clone(),
            attachment: state.recovery.attachment.clone()?,
            baud: status.baud_rate,
            board: n.board.clone(),
            boot: n.boot.clone(),
            repeat: n.plan["repeat"].as_str()?.into(),
            work_calendar: n.work_calendar,
            sleep_minute: n.plan["sleepMinute"].as_u64()?.try_into().ok()?,
            wake_minute: n.plan["wakeMinute"].as_u64()?.try_into().ok()?,
            wake: n.wake,
            saved: crate::current_timestamp_ms(),
            ticks: uptime_ms(),
        })
    }

    fn remaining(&self, now: u64, ticks: u64) -> Option<Duration> {
        let lifetime = self.wake.checked_sub(self.saved)?;
        let elapsed = now
            .checked_sub(self.saved)?
            .max(ticks.checked_sub(self.ticks)?);
        let left = lifetime.checked_sub(elapsed)?;
        if !(1..=notice_limit_ms(&self.repeat, self.work_calendar)).contains(&lifetime)
            || left == 0
            || !matches!(self.baud, P4_UNIFIED_UART_BAUD | P4_COMPAT_UART_BAUD)
            || !crate::app_catalog::valid_board(&self.board)
            || !bubble_pixels::valid_boot(&self.boot)
            || !matches!(self.repeat.as_str(), "daily" | "weekdays")
            || self.sleep_minute >= 1440
            || self.wake_minute >= self.sleep_minute
        {
            return None;
        }
        Some(Duration::from_millis(left))
    }

    fn matches(&self, current: Option<String>) -> bool {
        current.as_ref() == Some(&self.attachment)
    }

    fn notice(&self, generation: u64, lifetime: Duration) -> Notice {
        Notice {
            generation,
            work_calendar: self.work_calendar,
            board: self.board.clone(),
            boot: self.boot.clone(),
            plan: json!({"enabled":true, "repeat":self.repeat,
                "sleepMinute":self.sleep_minute, "wakeMinute":self.wake_minute}),
            wake: self.wake,
            since: Instant::now(),
            lifetime,
        }
    }
}

impl State {
    pub(super) fn persist_receipt(&self, generation: u64, r: Receipt) {
        let Some(path) = self.recovery_path.get() else {
            return;
        };
        if !r.matches(windows_bridge::attachment(&r.port))
            || r.remaining(crate::current_timestamp_ms(), uptime_ms())
                .is_none()
        {
            return;
        }
        let Ok(raw) = serde_json::to_vec(&r) else {
            return;
        };
        // record_sleep holds the dispatch gate. Keep disk and vault work out
        // of the status/inner locks, then check for expiry or retirement.
        if crate::secure_config::write(path, PURPOSE, &raw).is_err() {
            eprintln!("[usb-sleep] could not persist receipt");
            return;
        }
        if let Ok(mut state) = self.inner.lock() {
            if state
                .notice
                .as_ref()
                .is_some_and(|n| n.generation == generation)
            {
                state.recovery.file = Some(path.clone());
                eprintln!("[usb-sleep] sealed final sleep notice for {}", r.port);
                return;
            }
        }
        let _ = std::fs::remove_file(path);
    }

    pub(in crate::usb_serial) fn release_parked(&self) {
        if let Ok(mut state) = self.inner.lock() {
            if state.parked() {
                self.generation.store(0, Ordering::Release);
                state.notice = None;
                state.recovery.release();
            }
        }
    }
}

impl UsbSerialManager {
    pub(crate) fn configure_sleep_recovery(&self, dir: Option<PathBuf>) {
        if let Some(dir) = dir {
            let _ = self.sleep_wake.recovery_path.set(dir.join(FILE));
        }
    }

    // Startup worker only, before regular probing. Never send data or assert
    // modem lines. An invalid receipt cannot grant a pulse, even on a quiet COM.
    pub(crate) fn recover_windows_sleep(&self) {
        let Some(path) = self.sleep_wake.recovery_path.get() else {
            return;
        };
        let Ok(_ota) = self.try_firmware_connection_guard() else {
            return;
        };
        let Ok(_connect) = self.connect_guard.lock() else {
            return;
        };
        if self.is_shutting_down() || !self.connection.lock().is_ok_and(|c| c.is_none()) {
            return;
        }
        let receipt = match crate::secure_config::read_authenticated(path, PURPOSE) {
            Ok(None) => return,
            Ok(Some(s)) => serde_json::from_str::<Receipt>(&s).ok(),
            Err(_) => None,
        };
        if receipt
            .as_ref()
            .and_then(|r| self.park_sleeping_port(path, r))
            .is_none()
            && !self.is_shutting_down()
        {
            let _ = std::fs::remove_file(path);
            eprintln!("[usb-sleep] receipt invalid or device active, resuming normal discovery");
        }
    }

    fn park_sleeping_port(&self, path: &Path, r: &Receipt) -> Option<()> {
        let _transfer = self.asset_transfer_guard.try_lock().ok()?;
        let _wire = self.wire_guard.try_lock().ok()?;
        r.remaining(crate::current_timestamp_ms(), uptime_ms())?;
        let name = &r.port;
        let mut devices = Self::enumerate_serial_devices()
            .ok()?
            .into_iter()
            .filter(|d| d.port_name.eq_ignore_ascii_case(name));
        let device = devices.next()?;
        if devices.next().is_some()
            || (device.vid, device.pid) != (0x1a86, 0x55d3)
            || !r.matches(windows_bridge::attachment(name))
        {
            return None;
        }
        self.ensure_probe_candidate(name, Some(&device)).ok()?;
        self.ensure_wire_available(name, Some(&r.board)).ok()?;
        self.ensure_running().ok()?;
        let port: Box<dyn serialport::SerialPort> = Box::new(
            windows_serial::WindowsSerialPort::open(name, r.baud, Duration::from_millis(20))
                .ok()?,
        );
        // A powered-up P4 can broadcast HELLO only once every two seconds.
        // Silence can veto neither a changed PnP identity nor a missing receipt.
        let deadline = Instant::now() + Duration::from_millis(2600);
        while Instant::now() < deadline {
            if self.is_shutting_down() || port.bytes_to_read().ok()? != 0 {
                return None;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if !r.matches(windows_bridge::attachment(name)) || port.bytes_to_read().ok()? != 0 {
            return None;
        }
        let lifetime = r.remaining(crate::current_timestamp_ms(), uptime_ms())?;
        let mut state = self.sleep_wake.inner.lock().ok()?;
        if self.is_shutting_down() || state.notice.is_some() {
            return None;
        }
        let generation = self.next_connection_id.fetch_add(1, Ordering::SeqCst) + 1;
        let port = Arc::new(Mutex::new(port));
        let control: Arc<dyn Pulse> = port.clone();
        *state = Inner {
            notice: Some(r.notice(generation, lifetime)),
            bridge: Some(Bridge {
                device,
                control: Arc::downgrade(&control),
            }),
            recovery: Recovery {
                attachment: Some(r.attachment.clone()),
                port: Some(port),
                file: Some(path.to_owned()),
            },
            reconnect: None,
        };
        self.sleep_wake
            .generation
            .store(generation, Ordering::Release);
        eprintln!("[usb-sleep] restored same uninterrupted USB attachment on {name}, waiting for user or timer");
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> Receipt {
        Receipt {
            port: "COM57".into(),
            attachment: "bridge|123".into(),
            baud: P4_UNIFIED_UART_BAUD,
            board: "p4-010203040506".into(),
            boot: "0123456789abcdef".into(),
            repeat: "daily".into(),
            work_calendar: false,
            sleep_minute: 1238,
            wake_minute: 1237,
            wake: 100_000,
            saved: 20_000,
            ticks: 500_000,
        }
    }

    #[test]
    fn same_port_with_new_arrival_or_unknown_identity_cannot_resume() {
        let r = example();
        assert!(r.matches(Some("bridge|123".into())));
        assert!(!r.matches(Some("bridge|124".into())));
        assert!(!r.matches(Some("other|123".into())));
        assert!(!r.matches(None));
        let notice = r.notice(2, Duration::from_secs(40));
        assert_eq!(
            notice.plan,
            json!({"enabled":true,"repeat":"daily","sleepMinute":1238,"wakeMinute":1237})
        );
        assert_eq!(notice.generation, 2);
    }

    #[test]
    fn receipt_never_outlives_wall_clock_or_uptime_and_rejects_rollback() {
        let mut r = example();
        assert_eq!(r.remaining(30_000, 520_000), Some(Duration::from_secs(60)));
        for (wall, tick) in [
            (100_000, 501_000),
            (30_000, 580_000),
            (19_999, 500_000),
            (21_000, 499_999),
        ] {
            assert!(r.remaining(wall, tick).is_none());
        }
        r.wake_minute = r.sleep_minute;
        assert!(r.remaining(30_000, 520_000).is_none());
        r.wake_minute = 1237;
        r.wake = r.saved + 4 * 86_400_000 + 1;
        assert!(r.remaining(30_000, 520_000).is_none());
        r.work_calendar = true;
        assert!(r.remaining(30_000, 520_000).is_none());
        r.repeat = "weekdays".into();
        r.wake = r.saved + 10 * 86_400_000;
        assert!(r.remaining(30_000, 520_000).is_some());
        r.wake = r.saved + 15 * 86_400_000 + 1;
        assert!(r.remaining(30_000, 520_000).is_none());
    }

    #[test]
    fn receipt_requires_authenticated_storage_and_is_consumed_before_wake() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let raw = serde_json::to_vec(&example()).unwrap();
        std::fs::write(&path, &raw).unwrap();
        assert!(crate::secure_config::read_authenticated(&path, PURPOSE).is_err());
        crate::secure_config::write(&path, PURPOSE, &raw).unwrap();
        assert!(crate::secure_config::read_authenticated(&path, "different").is_err());
        let s = crate::secure_config::read_authenticated(&path, PURPOSE)
            .unwrap()
            .unwrap();
        assert_eq!(s.as_bytes(), raw);
        let mut state = Recovery {
            file: Some(path.clone()),
            ..Default::default()
        };
        state.consume().unwrap();
        assert!(!path.exists());
    }
}
