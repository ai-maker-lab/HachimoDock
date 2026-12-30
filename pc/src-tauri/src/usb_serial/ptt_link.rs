//! USB button microphone transport. Owned by one serialized RX generation.
//! Only new peers enter this path. No provider requests, UI events or audio
//! content in diagnostics. Recovery messages cannot target another route.
use super::{ptt, SerialMessage, UsbSerialManager};
use serde_json::{json, Value};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub(super) const ENGINE: &str = "p4-ptt-v2";

#[derive(Default)]
pub(super) struct Link {
    rx: ptt::Receiver,
    written: u32,
    busy: u32,
    failures: u32,
}

impl UsbSerialManager {
    // Called only under inbound_owner. Device data must never supply provenance.
    pub(super) fn attach_usb_scope(&self, msg: &mut SerialMessage, generation: u64) -> bool {
        let Ok(status) = self.status_snapshot.lock() else {
            return false;
        };
        if !status.connected || status.connection_id != generation.to_string() {
            return false;
        }
        let mut scope = json!({
            "boardDeviceId":status.board_device_id,"connectionId": status.connection_id,
            "bootId":status.boot_id,"runtime":status.runtime,
        });
        if matches!(msg.topic.as_str(), "audio/begin" | "input/event")
            && status.capabilities["voiceFeedback"] == crate::device_voice_feedback::ENGINE
        {
            scope["voiceFeedback"] = crate::device_voice_feedback::ENGINE.into();
        }
        let Some(payload) = msg.payload.as_object_mut() else {
            return false;
        };
        payload.insert("_nativeUsbScope".into(), scope);
        true
    }
}

impl Link {
    pub(super) fn active(&self) -> bool {
        self.rx.active()
    }

    pub(super) fn owns(&self, msg: &SerialMessage) -> bool {
        matches!(
            msg.topic.as_str(),
            "audio/begin" | "audio/chunk" | "audio/end" | "audio/error"
        ) && (self.active() || tagged(&msg.payload))
    }

    pub(super) fn observe(
        &mut self,
        manager: &UsbSerialManager,
        generation: u64,
        active: &AtomicBool,
        emit: &impl Fn(String, Value),
        msg: SerialMessage,
        framed: bool,
        nonce: Option<&str>,
    ) {
        if tagged(&msg.payload) {
            let Ok(status) = manager.status_snapshot.lock() else {
                return;
            };
            if !framed
                || !status.connected
                || status.runtime != "esp-p4"
                || status.connection_id != generation.to_string()
                || status.boot_id.len() != 16
                || status.board_device_id.is_empty()
                || msg.payload["boardDeviceId"] != status.board_device_id
                || status.capabilities["usbPtt"] != ENGINE
                || nonce.is_none()
                || status.capabilities["serialControlNonce"].as_str() != nonce
            {
                return;
            }
        }
        let frames = self.rx.observe(msg, Instant::now());
        self.publish(manager, generation, active, emit, frames);
    }

    pub(super) fn binary(
        &mut self,
        manager: &UsbSerialManager,
        generation: u64,
        active: &AtomicBool,
        emit: &impl Fn(String, Value),
        bytes: &[u8],
    ) {
        let frames = self.rx.binary(bytes, Instant::now());
        if !frames.is_empty() {
            manager
                .last_rx_activity_ms
                .store(crate::current_timestamp_ms(), Ordering::Release);
            manager.clear_board_wedged();
        }
        self.publish(manager, generation, active, emit, frames);
    }

    pub(super) fn poll(
        &mut self,
        manager: &UsbSerialManager,
        generation: u64,
        active: &AtomicBool,
        emit: &impl Fn(String, Value),
    ) {
        let (frames, retry) = self.rx.poll(Instant::now());
        if let Some(request) = retry {
            // Matching the HELLO ACK path, never wait behind a bulk write.
            // A busy wire simply defers the bounded request to the next retry.
            match send_retry(manager, generation, request) {
                Some(true) => self.written += 1,
                Some(false) => self.failures += 1,
                None => self.busy += 1,
            }
        }
        self.publish(manager, generation, active, emit, frames);
    }

    fn publish(
        &mut self,
        manager: &UsbSerialManager,
        generation: u64,
        active: &AtomicBool,
        emit: &impl Fn(String, Value),
        frames: Vec<SerialMessage>,
    ) {
        for mut msg in frames {
            if !manager.attach_usb_scope(&mut msg, generation) {
                continue;
            }
            super::observe_serial_capture(&manager.capture_rx_revision, active, &msg.topic, &msg.payload);
            if msg.topic == "audio/error" && !self.active() {
                active.store(false, Ordering::Release);
            }
            emit(msg.topic, msg.payload);
        }
        if let Some(mut report) = self.rx.take_report() {
            report["retryWrites"] = std::mem::take(&mut self.written).into();
            report["retryBusy"] = std::mem::take(&mut self.busy).into();
            report["retryWriteFailures"] = std::mem::take(&mut self.failures).into();
            crate::realtime_chat_log::record("", "usb_ptt_recovery", report);
        }
    }
}

fn tagged(payload: &Value) -> bool {
    payload.get("pttStream").is_some() || payload.get("pttBinary").is_some()
}

fn send_retry(manager: &UsbSerialManager, generation: u64, payload: Value) -> Option<bool> {
    let board = payload["boardDeviceId"].as_str()?;
    let _wire = manager.wire_guard.try_lock().ok()?;
    let mut conn = manager.connection.try_lock().ok()?;
    let c = conn.as_mut().filter(|c| {
        c.connected
            && c.connection_id == generation
            && c.board_device_id == board
            && c.capabilities["usbPtt"] == ENGINE
            && !c.cancel_reader.load(Ordering::Acquire)
    })?;
    if !manager.inbound_owner.is_current(generation) {
        return None;
    }
    manager
        .ensure_wire_available(&c.port_name, Some(board))
        .ok()?;
    let line = format!("{}\n", json!({"topic":"audio/ptt-retry","payload":payload}));
    Some(c.writer.write_all(line.as_bytes()).is_ok())
}
