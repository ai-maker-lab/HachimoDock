//! Discovery only schedules a probe. A verified HELLO still owns identity,
//! and retirement never retries a command or changes the target transport.
use super::{
    cache_usb_status, control_integrity, UsbConnectionStatus, UsbDeviceInfo, UsbSerialManager,
};
use serde_json::{json, Value};
use std::sync::atomic::Ordering;

const SILENT_MS: u64 = 30_000;
const MAX_MISSED: u8 = 3;

// Accessed inside the wire/connection critical section. RX can still be
// healthy when every host write times out. Count only observed zero-byte
// heartbeat failures, and invalidate that evidence on ANY completed frame.
#[derive(Default)]
pub(super) struct TxHealth {
    generation: u64,
    missed: u8,
    last_timeout: Option<std::time::Instant>,
}

impl TxHealth {
    pub(super) fn failed(&mut self, generation: u64, topic: &str, zero: bool) {
        if self.generation != generation || !zero {
            *self = Self { generation, ..Self::default() };
        }
        if zero {
            self.last_timeout = Some(std::time::Instant::now());
            if topic == "system/heartbeat" {
                self.missed = self.missed.saturating_add(1);
            }
        }
    }

    pub(super) fn progress(&mut self) {
        *self = Self::default();
    }

    pub(super) fn defer_snapshot(&self, generation: u64) -> bool {
        self.generation == generation && self.last_timeout.is_some_and(|at| {
            at.elapsed() < std::time::Duration::from_secs(3)
        })
    }

    fn stalled(&self, generation: u64) -> bool {
        self.missed >= 5 && self.defer_snapshot(generation)
    }
}

impl UsbDeviceInfo {
    pub(super) fn matches_scan(&self, current: Option<&Self>) -> bool {
        current.is_some_and(|d| {
            self.port_name.eq_ignore_ascii_case(&d.port_name)
                && self.vid == d.vid
                && self.pid == d.pid
                && self.serial_number == d.serial_number
        })
    }
}

#[derive(Default)]
pub(super) struct Heartbeat {
    generation: u64,
    confirmed: bool,
    expected: Option<String>,
    sent_ms: u64,
    last_rx: u64,
    sent_without_rx: u8,
}

#[derive(Debug, PartialEq)]
enum Check {
    Lease,
    Probe(String),
    Identity,
    Retire,
}

impl Heartbeat {
    #[cfg(test)]
    fn plan(&mut self, generation: u64, now: u64, last_rx: u64, idle: bool) -> Check {
        self.plan_with_identity(generation, now, last_rx, idle, false)
    }

    // The initial heartbeat ACK itself may be lost. If the firmware explicitly
    // offers a read-only identity query, use it as an independent RX check.
    // Older firmware still needs a proven ACK before silent retirement.
    fn plan_with_identity(&mut self, generation: u64, now: u64, last_rx: u64,
                          idle: bool, identity_supported: bool) -> Check {
        if self.generation != generation {
            *self = Self {
                generation,
                ..Self::default()
            };
        }
        // A paused host cannot establish consecutive missed responses. Give
        // the serial driver a full set of fresh intervals after wake.
        let interrupted = now.saturating_sub(self.sent_ms) > 6_000 || now < self.sent_ms;
        if !idle || self.last_rx != last_rx || interrupted {
            self.sent_without_rx = 0;
        }
        self.last_rx = last_rx;
        if !idle {
            return Check::Lease;
        }
        let fallback = !self.confirmed && identity_supported && self.expected.is_some();
        if self.confirmed || fallback {
            if now.saturating_sub(last_rx) < SILENT_MS {
                return Check::Lease;
            }
            if self.sent_without_rx >= MAX_MISSED {
                self.sent_without_rx = 0;
                return Check::Retire;
            }
            self.sent_without_rx += 1;
            if fallback {
                self.sent_ms = now;
                return Check::Identity;
            }
        } else if self.expected.is_some() && now.saturating_sub(self.sent_ms) < SILENT_MS {
            return Check::Lease;
        }
        let id = uuid::Uuid::new_v4().simple().to_string();
        self.expected = Some(id.clone());
        self.sent_ms = now;
        Check::Probe(id)
    }

    // Called only for accepted, framed RX from the current reader.
    pub(super) fn observe_ack(&mut self, generation: u64, payload: &Value) {
        if self.generation == generation
            && self
                .expected
                .as_ref()
                .is_some_and(|id| payload["requestId"].as_str() == Some(id.as_str()))
            && payload["requestTopic"] == "system/heartbeat"
            && payload["ok"] == true
        {
            self.confirmed = true;
            self.expected = None;
            self.sent_without_rx = 0;
        }
    }
}

fn supports_probe(status: &UsbConnectionStatus) -> bool {
    let caps = &status.capabilities;
    status.transport == "usb"
        && status.runtime == "esp-p4"
        && status.protocol_schema >= 7
        && !status.boot_id.is_empty()
        && caps["serialControlIntegrity"] == control_integrity::ENGINE
        && caps["serialControlOffer"] == control_integrity::ENGINE
        && caps["serialControlNonce"]
            .as_str()
            .is_some_and(control_integrity::valid_nonce)
}

impl UsbSerialManager {
    // Exit and WebView release checks run on the main thread. If the serial
    // writer owns the connection, preserve the recording guard without waiting.
    pub(crate) fn capture_busy_for_ui(&self) -> bool {
        let Ok(connection) = self.connection.try_lock() else {
            return true;
        };
        connection
            .as_ref()
            .is_some_and(|conn| conn.capture_active.load(Ordering::Acquire))
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.closing.load(Ordering::Acquire)
    }

    pub(super) fn ensure_running(&self) -> Result<(), String> {
        if self.is_shutting_down() {
            Err("USB shutdown in progress".into())
        } else {
            Ok(())
        }
    }

    // Final application exit only. Do not wait on a blocked open, writer or
    // callback on the main thread. Closing also cancels discovery/reader loops.
    pub(crate) fn shutdown(&self) {
        self.closing.store(true, Ordering::Release);
        if let Ok(mut connection) = self.connection.try_lock() {
            if let Some(old) = connection.take() {
                old.cancel_reader.store(true, Ordering::Release);
                self.inbound_owner.retire(old.connection_id);
                cache_usb_status(&self.status_snapshot, None);
                drop(connection);
                drop(old);
            }
        }
    }

    // Caller holds connect_guard, excluding a new connection until the old
    // waiters have been closed. No dispatch, wire or connection lock is held
    // across peer cleanup, OS handle destruction or the application callback.
    pub(super) fn finish_failed_reader(&self, reader: Option<u64>) -> bool {
        let old = {
            let Ok(mut slot) = self.connection.lock() else { return false; };
            let Some(conn) = slot.as_ref() else { return false; };
            let cancelled = conn.cancel_reader.load(Ordering::Acquire);
            match reader {
                Some(id) if id != conn.connection_id => return false,
                None if conn.connected || !cancelled => return false,
                // An intentional handoff (including OTA) is managed by its owner.
                Some(_) if cancelled && conn.connected => return false,
                _ => {}
            }
            self.inbound_owner.retire(conn.connection_id);
            conn.cancel_reader.store(true, Ordering::Release);
            cache_usb_status(&self.status_snapshot, None);
            slot.take().unwrap()
        };
        if !self.is_shutting_down() { self.sleep_wake.forget(old.connection_id); }
        let board = old.board_device_id.clone();
        drop(old);
        self.clear_inflight_waiters();
        if let Ok(mut bridge) = self.bubble_renderer.lock() {
            bridge.clear_peer();
        }
        let callback = self.disconnect_listener.lock().ok().and_then(|slot| slot.clone());
        if let Some(notify) = callback {
            notify(board);
        }
        true
    }

    fn link_busy(&self) -> bool {
        self.is_shutting_down()
            || self.appearance_sync_active.load(Ordering::Acquire)
            || self.serial_body_write_active.load(Ordering::Acquire)
            || self.media_requests_pending.load(Ordering::Acquire) != 0
    }

    fn heartbeat_idle(&self, generation: u64) -> bool {
        !self.link_busy()
            && !self.transfer_in_progress()
            && self.firmware_reconnect_guard.try_lock().is_ok()
            && self.connection.try_lock().is_ok_and(|guard| {
                guard.as_ref().is_some_and(|conn| {
                    conn.connected
                        && conn.connection_id == generation
                        && !conn.capture_active.load(Ordering::Acquire)
                })
            })
    }

    pub(crate) fn send_host_heartbeat(
        &self,
        status: &UsbConnectionStatus,
        now: u64,
        services_idle: bool,
    ) -> Result<(), String> {
        let mut payload = json!({ "tsMs": now });
        if status.transport != "usb" {
            return self.send("system/heartbeat", &payload);
        }
        let generation = status
            .connection_id
            .parse::<u64>()
            .map_err(|_| "invalid USB generation")?;
        let idle = services_idle && supports_probe(status) && self.heartbeat_idle(generation);
        let plan = self
            .heartbeat
            .lock()
            .map_err(|_| "USB heartbeat unavailable")?
            .plan_with_identity(generation, now, self.last_rx_activity_ms(), idle,
                status.capabilities["debugEvidenceIdentity"] == "p4-evidence-identity-v1");
        match plan {
            Check::Lease | Check::Identity => {}
            Check::Probe(ref id) => payload["requestId"] = id.as_str().into(),
            Check::Retire => {
                if self.retire_silent_heartbeat_generation(&status.connection_id, SILENT_MS) {
                    eprintln!("[usb-heartbeat] no RX after three negotiated probes, retired for rescan");
                    return Ok(());
                }
            }
        }
        let result = self.send_inner(
            "system/heartbeat",
            &payload,
            true,
            Some(&status.board_device_id),
            Some(generation),
            None,
        );
        // A query is never a substitute for renewing the host lease. Do not
        // queue one if another service acquired the wire or the reader advanced.
        if result.is_ok() && plan == Check::Identity {
            let queried = self.heartbeat_idle(generation)
                && now.saturating_sub(self.last_rx_activity_ms()) >= SILENT_MS
                && self.send_inner("debug/identity",
                    &json!({"requestId": uuid::Uuid::new_v4().simple().to_string()}),
                    true, Some(&status.board_device_id), Some(generation), None).is_ok();
            if !queried {
                if let Ok(mut h) = self.heartbeat.lock() {
                    if h.generation == generation { h.sent_without_rx = 0; }
                }
            }
        }
        if result.is_err() {
            // A rejected or failed send is not a missing reply.
            if let Ok(mut tracker) = self.heartbeat.lock() {
                if tracker.generation == generation {
                    tracker.sent_without_rx = 0;
                }
            }
        }
        result
    }

    pub(crate) fn retire_silent_heartbeat_generation(
        &self,
        generation: &str,
        silence_ms: u64,
    ) -> bool {
        self.retire_heartbeat(generation, Some(silence_ms))
    }

    pub(crate) fn retire_stalled_transmitter(&self, generation: &str) -> bool {
        self.retire_heartbeat(generation, None)
    }

    fn retire_heartbeat(&self, generation: &str, silence_ms: Option<u64>) -> bool {
        // Never block the reader or interrupt a transfer, capture or OTA.
        let Ok(_ota) = self.firmware_reconnect_guard.try_lock() else {
            return false;
        };
        let Ok(_connect) = self.connect_guard.try_lock() else {
            return false;
        };
        let Ok(_transfer) = self.asset_transfer_guard.try_lock() else {
            return false;
        };
        let Some(dispatch) = self.inbound_owner.try_lock() else {
            return false;
        };
        let Ok(wire) = self.wire_guard.try_lock() else {
            return false;
        };
        let Ok(mut connection) = self.connection.try_lock() else {
            return false;
        };
        let Some(conn) = connection.as_ref() else {
            return false;
        };
        if !conn.connected
            || self.sleep_wake.has_notice(conn.connection_id)
            || generation.parse::<u64>().ok() != Some(conn.connection_id)
            || !self.inbound_owner.is_current(conn.connection_id)
            || self.link_busy()
            || conn.capture_active.load(Ordering::Acquire)
            || match silence_ms {
                Some(limit) => crate::current_timestamp_ms().saturating_sub(self.last_rx_activity_ms()) < limit,
                None => conn.runtime != "esp-p4" || !self.tx_health.lock().is_ok_and(|tx| tx.stalled(conn.connection_id)),
            }
        {
            return false;
        }
        self.board_wedged.store(true, Ordering::Release);
        conn.cancel_reader.store(true, Ordering::Release);
        self.inbound_owner.retire(conn.connection_id);
        let board = conn.board_device_id.clone();
        let old = connection.take();
        cache_usb_status(&self.status_snapshot, None);
        drop(connection);
        drop(wire);
        drop(dispatch);
        drop(old);
        self.clear_inflight_waiters();
        if let Ok(mut bridge) = self.bubble_renderer.lock() {
            bridge.clear_peer();
        }
        let listener = self
            .disconnect_listener
            .lock()
            .ok()
            .and_then(|slot| slot.clone());
        if let Some(notify) = listener {
            notify(board);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(h: &mut Heartbeat) -> Value {
        let Check::Probe(id) = h.plan(1, 1, 0, true) else {
            panic!("missing proof request")
        };
        json!({"requestId":id,"requestTopic":"system/heartbeat","ok":true})
    }

    #[test]
    fn failed_or_mismatched_heartbeat_ack_never_enables_silent_retirement() {
        let mut h = Heartbeat::default();
        let ack = issue(&mut h);
        h.observe_ack(2, &ack);
        let mut wrong = ack.clone();
        wrong["requestTopic"] = "audio/query".into();
        h.observe_ack(1, &wrong);
        wrong = ack.clone();
        wrong["ok"] = false.into();
        h.observe_ack(1, &wrong);
        wrong = ack;
        wrong["requestId"] = "earlier".into();
        h.observe_ack(1, &wrong);
        assert!(!h.confirmed);
        for second in 1..=300 {
            assert_ne!(h.plan(1, second * 1000, 0, true), Check::Retire);
        }
    }

    #[test]
    fn heartbeat_requires_three_silent_intervals_and_resets_on_rx_busy_or_reconnect() {
        let mut h = Heartbeat::default();
        let ack = issue(&mut h);
        h.observe_ack(1, &ack);
        assert_eq!(h.plan(1, 29_999, 0, true), Check::Lease);
        assert!(matches!(h.plan(1, 30_000, 0, true), Check::Probe(_)));
        assert!(matches!(h.plan(1, 32_000, 0, true), Check::Probe(_)));
        assert_eq!(h.plan(1, 34_000, 0, false), Check::Lease);
        assert_eq!(h.sent_without_rx, 0);
        assert!(matches!(h.plan(1, 36_000, 0, true), Check::Probe(_)));
        assert_eq!(h.plan(1, 38_000, 37_999, true), Check::Lease);
        for now in [68_000, 70_000, 72_000] {
            assert!(matches!(h.plan(1, now, 37_999, true), Check::Probe(_)));
        }
        // Suspending after the third send must not trigger immediate retirement.
        for now in [172_000, 174_000, 176_000] {
            assert!(matches!(h.plan(1, now, 37_999, true), Check::Probe(_)));
        }
        assert_eq!(h.plan(1, 178_000, 37_999, true), Check::Retire);
        assert!(matches!(h.plan(2, 180_000, 37_999, true), Check::Probe(_)));
        assert!(!h.confirmed);
    }

    #[test]
    fn first_ack_loss_uses_only_negotiated_identity_and_requires_contiguous_idle_silence() {
        let mut h = Heartbeat::default();
        let _ = issue(&mut h);
        for now in (2_000..30_000).step_by(2_000) {
            assert_eq!(h.plan_with_identity(1, now, 0, true, true), Check::Lease);
        }
        for now in [30_000, 32_000] {
            assert_eq!(h.plan_with_identity(1, now, 0, true, true), Check::Identity);
        }
        assert_eq!(h.plan_with_identity(1, 34_000, 33_500, true, true), Check::Lease);
        assert_eq!(h.plan_with_identity(1, 64_000, 33_500, true, true), Check::Identity);
        assert_eq!(h.plan_with_identity(1, 66_000, 33_500, false, true), Check::Lease);
        for now in [68_000,70_000,72_000] {
            assert_eq!(h.plan_with_identity(1, now, 33_500, true, true), Check::Identity);
        }
        assert_eq!(h.plan_with_identity(1, 74_000, 33_500, true, true), Check::Retire);
        assert!(matches!(h.plan_with_identity(2, 76_000, 33_500, true, true),Check::Probe(_)));
    }

    #[test]
    fn cancelled_usb_discovery_never_opens_a_port() {
        use std::sync::atomic::AtomicBool;
        use std::time::Duration;
        let result = super::super::probe_serial_port_with(
            "memory",
            &[4_000_000],
            "host",
            Duration::from_millis(1),
            true,
            None,
            &AtomicBool::new(true),
            |_, _| panic!("unexpected open"),
            |_, _| panic!("unexpected baud change"),
        );
        assert_eq!(result.err().as_deref(), Some("USB shutdown in progress"));
    }
}
