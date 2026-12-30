/*
 * [Input] Device ACK/response topics and their request-correlated JSON payloads.
 * [Output] One-shot waiter matching for appearance, widget, firmware ACK/status,
 *          and device requests.
 * [Pos] Shared transaction-response routing boundary beneath usb_serial.rs.
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

use serde_json::Value;
use std::sync::{mpsc, Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct AssetPreparation {
    pub stage: &'static str,
    pub percent: Option<u8>,
    pub elapsed_ms: u64,
}

// The receive thread never calls the UI, performs IO or feeds progress into
// the one-shot ACK channel. The firmware reports at most seven observations.
pub(super) struct PreparationSink {
    sender: mpsc::SyncSender<AssetPreparation>,
    last: Option<(u8, u64)>,
}

impl PreparationSink {
    pub(super) fn channel() -> (Self, mpsc::Receiver<AssetPreparation>) {
        let (sender, receiver) = mpsc::sync_channel(7);
        (Self { sender, last: None }, receiver)
    }

    fn observe(&mut self, payload: &Value) -> Option<()> {
        let elapsed_ms = payload.get("elapsedMs")?.as_u64()?;
        let (stage, percent, order) = match payload.get("stage")?.as_str()? {
            "clearing_slot" => ("clearing_slot", None, 0),
            "erasing_raw" => {
                let done = payload.get("doneBytes")?.as_u64()?;
                let total = payload.get("totalBytes")?.as_u64()?;
                if total == 0 || done > total || total > u32::MAX as u64 { return None; }
                let percent = (done * 100 / total) as u8;
                ("erasing_raw", Some(percent), 1 + percent / 25)
            }
            "reclaiming_storage" => ("reclaiming_storage", None, 6),
            _ => return None,
        };
        if self.last.is_some_and(|(prev, t)| order <= prev || elapsed_ms < t) {
            return None;
        }
        self.sender.try_send(AssetPreparation { stage, percent, elapsed_ms }).ok()?;
        self.last = Some((order, elapsed_ms));
        Some(())
    }
}

pub(super) struct AssetAckWaiter {
    pub(super) transfer_id: String,
    pub(super) phase: String,
    pub(super) path: Option<String>,
    pub(super) index: Option<u32>,
    pub(super) sender: mpsc::Sender<Value>,
    pub(super) preparation: Option<PreparationSink>,
}

pub(super) struct WidgetAckWaiter {
    pub(super) transfer_id: String,
    pub(super) phase: String,
    pub(super) path: Option<String>,
    pub(super) index: Option<u32>,
    pub(super) sender: mpsc::Sender<Value>,
}

pub(super) struct FirmwareAckWaiter {
    pub(super) transfer_id: String,
    pub(super) phase: String,
    pub(super) expected_next_sequence: u64,
    pub(super) expected_received_bytes: u64,
    pub(super) sender: mpsc::Sender<Value>,
}

pub(super) struct FirmwareStatusWaiter {
    pub(super) request_id: String,
    pub(super) sender: mpsc::Sender<Value>,
}

pub(super) struct DeviceResponseWaiter {
    pub(super) request_id: String,
    pub(super) response_topic: String,
    pub(super) sender: mpsc::Sender<Value>,
}

pub(super) fn resolve_asset_ack(
    waiters: &Arc<Mutex<Vec<AssetAckWaiter>>>,
    topic: &str,
    payload: &Value,
) {
    if topic == "asset/progress" {
        if let Some(id) = payload.get("transferId").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            if let Ok(mut pending) = waiters.lock() {
                if let Some(sink) = pending.iter_mut()
                    .find(|w| w.transfer_id == id && w.phase == "begin")
                    .and_then(|w| w.preparation.as_mut())
                {
                    sink.observe(payload);
                }
            }
        }
        return;
    }
    if topic != "asset/ack" {
        return;
    }
    let transfer_id = payload
        .get("transferId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let phase = payload
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let path = payload.get("path").and_then(Value::as_str);
    let index = payload.get("index").and_then(|value| {
        value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .or_else(|| value.as_str().and_then(|text| text.parse::<u32>().ok()))
    });
    if transfer_id.is_empty() || phase.is_empty() {
        return;
    }

    let sender = waiters.lock().ok().and_then(|mut waiters| {
        let matched_index = waiters.iter().position(|waiter| {
            waiter.transfer_id == transfer_id
                && waiter.phase == phase
                && waiter.path.as_deref() == path
                && (waiter.index == index || index.is_none())
        })?;
        Some(waiters.remove(matched_index).sender)
    });
    eprintln!(
        "[usb-appearance-ota] ack transfer_id={} phase={} path={} index={:?} matched={}",
        transfer_id,
        phase,
        path.unwrap_or(""),
        index,
        sender.is_some()
    );
    if let Some(sender) = sender {
        let _ = sender.send(payload.clone());
    }
}

pub(super) fn resolve_widget_ack(
    waiters: &Arc<Mutex<Vec<WidgetAckWaiter>>>,
    topic: &str,
    payload: &Value,
) {
    if topic != "widget-install-ack" {
        return;
    }
    let transfer_id = payload
        .get("transferId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let phase = payload
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let path = payload.get("path").and_then(Value::as_str);
    let index = payload.get("index").and_then(|value| {
        value
            .as_u64()
            .and_then(|number| u32::try_from(number).ok())
            .or_else(|| value.as_str().and_then(|text| text.parse::<u32>().ok()))
    });
    if transfer_id.is_empty() || phase.is_empty() {
        return;
    }
    let sender = waiters.lock().ok().and_then(|mut waiters| {
        let exact = waiters.iter().position(|waiter| {
            waiter.transfer_id == transfer_id
                && waiter.phase == phase
                && waiter.path.as_deref() == path
                && waiter.index == index
        });
        // Older firmware routes unsupported widget/delete through the widget
        // dispatcher and replies with a correlated phase="unknown" NACK.
        let legacy_delete_nack = (exact.is_none()
            && phase == "unknown"
            && payload.get("ok").and_then(Value::as_bool) == Some(false))
        .then(|| {
            waiters.iter().position(|waiter| {
                waiter.transfer_id == transfer_id
                    && waiter.phase == "delete"
                    && waiter.path.is_none()
                    && waiter.index.is_none()
            })
        })
        .flatten();
        let index = exact.or(legacy_delete_nack)?;
        Some(waiters.remove(index).sender)
    });
    eprintln!(
        "[widget-ota] ack transfer_id={} phase={} path={} index={:?} matched={}",
        transfer_id,
        phase,
        path.unwrap_or(""),
        index,
        sender.is_some()
    );
    if let Some(sender) = sender {
        let _ = sender.send(payload.clone());
    }
}

pub(super) fn resolve_firmware_ack(
    waiters: &Arc<Mutex<Vec<FirmwareAckWaiter>>>,
    topic: &str,
    payload: &Value,
) {
    if topic != "firmware/ack" {
        return;
    }
    let transfer_id = payload
        .get("transferId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let phase = payload
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let ok = payload.get("ok").and_then(Value::as_bool) == Some(true);
    let next_sequence = payload.get("nextSequence").and_then(Value::as_u64);
    let received_bytes = payload.get("receivedBytes").and_then(Value::as_u64);
    let chunk_sequence = payload.get("seq").and_then(Value::as_u64);
    if transfer_id.is_empty() || phase.is_empty() {
        return;
    }
    let sender = waiters.lock().ok().and_then(|mut waiters| {
        let index = waiters.iter().position(|waiter| {
            if waiter.transfer_id != transfer_id || waiter.phase != phase {
                return false;
            }
            if ok {
                return next_sequence == Some(waiter.expected_next_sequence)
                    && received_bytes == Some(waiter.expected_received_bytes);
            }
            phase != "chunk"
                || chunk_sequence == Some(waiter.expected_next_sequence.saturating_sub(1))
        })?;
        Some(waiters.remove(index).sender)
    });
    if phase != "chunk" || !ok || sender.is_none() {
        eprintln!(
            "[usb-firmware-ota] ack transfer_id={} phase={} next_sequence={} received_bytes={} matched={}",
            transfer_id,
            phase,
            next_sequence.unwrap_or_default(),
            received_bytes.unwrap_or_default(),
            sender.is_some()
        );
    }
    if let Some(sender) = sender {
        let _ = sender.send(payload.clone());
    }
}

pub(super) fn resolve_firmware_status(
    waiters: &Arc<Mutex<Vec<FirmwareStatusWaiter>>>,
    topic: &str,
    payload: &Value,
) {
    if topic != "firmware/status" {
        return;
    }
    let response_request_id = payload
        .get("requestId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let sender = waiters.lock().ok().and_then(|mut waiters| {
        // Current firmware echoes requestId. Older schema-5 builds do not, so
        // the sole serialized firmware transaction may consume the next status
        // frame as a backwards-compatible response.
        let index = if response_request_id.is_empty() {
            (waiters.len() == 1).then_some(0)
        } else {
            waiters
                .iter()
                .position(|waiter| waiter.request_id == response_request_id)
        }?;
        Some(waiters.remove(index).sender)
    });
    if let Some(sender) = sender {
        let _ = sender.send(payload.clone());
    }
}

pub(super) fn resolve_device_response(
    waiters: &Arc<Mutex<Vec<DeviceResponseWaiter>>>,
    topic: &str,
    payload: &Value,
) {
    let request_id = payload
        .get("requestId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if request_id.is_empty() {
        return;
    }
    let sender = waiters.lock().ok().and_then(|mut waiters| {
        let index = waiters
            .iter()
            .position(|waiter| waiter.request_id == request_id && waiter.response_topic == topic)?;
        Some(waiters.remove(index).sender)
    });
    if let Some(sender) = sender {
        let _ = sender.send(payload.clone());
    }
}

#[cfg(test)]
mod preparation_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_correlated_monotone_progress_reaches_the_ui_and_never_acks() {
        let (sender, ack) = mpsc::channel();
        let (sink, events) = PreparationSink::channel();
        let pending = Arc::new(Mutex::new(vec![AssetAckWaiter {
            transfer_id: "tx".into(), phase: "begin".into(), path: None, index: None,
            sender, preparation: Some(sink),
        }]));
        let post = |event| resolve_asset_ack(&pending, "asset/progress", &event);
        post(json!({"transferId":"old","stage":"clearing_slot","elapsedMs":1}));
        post(json!({"transferId":"tx","stage":"unknown","elapsedMs":2,"ok":true}));
        assert!(events.try_recv().is_err());
        post(json!({"transferId":"tx","stage":"clearing_slot","elapsedMs":5}));
        for (t, done, total) in [(7, 1, 0), (8, 203, 200), (9, 1, u64::MAX),
                                  (10, 0, 200), (11, 0, 200), (12, 51, 200),
                                  (13, 49, 200), (4, 100, 200), (16, 200, 200)] {
            post(json!({"transferId":"tx","phase":"begin","stage":"erasing_raw","ok":true,
                        "doneBytes":done,"totalBytes":total,"elapsedMs":t}));
        }
        post(json!({"transferId":"tx","stage":"reclaiming_storage","elapsedMs":19}));
        assert_eq!(events.try_iter().map(|p|(p.stage,p.percent)).collect::<Vec<_>>(),
                   [("clearing_slot",None), ("erasing_raw",Some(0)), ("erasing_raw",Some(25)),
                    ("erasing_raw",Some(100)), ("reclaiming_storage",None)]);
        assert!(matches!(ack.try_recv(), Err(mpsc::TryRecvError::Empty)));
        assert_eq!(pending.lock().unwrap().len(), 1);
        resolve_asset_ack(&pending, "asset/ack", &json!({"transferId":"tx","phase":"begin","ok":false}));
        assert_eq!(ack.try_recv().unwrap()["ok"], false);
        assert!(pending.lock().unwrap().is_empty());
        post(json!({"transferId":"tx","stage":"reclaiming_storage","elapsedMs":22}));
        assert!(events.try_recv().is_err());
    }
}
