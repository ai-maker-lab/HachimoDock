//! One bounded physical USB frame. A missing receipt is never replayed.
use super::{DeviceResponseWaiter, UsbConnection, UsbSerialManager};
use serde_json::Value;
use std::{
    sync::{atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

pub(super) const TOPIC: &str = "component/input";
pub(super) const REPLY: &str = "component/input-result";
const DEADLINE: Duration = Duration::from_millis(600);
pub(super) const BUSY: &str = "USB 正在传输，请稍后再试";
const UNSUPPORTED: &str = "固件不支持组件电脑输入，请先升级固件";
const STALE: &str = "USB 连接已变化，请重新打开组件";

pub(super) const VIEW: &str = "miniapp/query";
const STATE: &str = "miniapp/state";
const VIEW_PREFIX: &str = "desktop-view-";

pub(super) fn view_message(topic: &str, payload: &Value) -> bool {
    matches!(topic, VIEW | STATE | "protocol/ack")
        && payload["requestId"]
            .as_str()
            .is_some_and(|id| id.starts_with(VIEW_PREFIX))
}

impl UsbSerialManager {
    // Called inside send_inner_admitted, after refreshing capabilities and
    // validating the exact board and connection, while holding the wire.
    pub(super) fn check_desktop_input_writer(&self, conn: &UsbConnection) -> Result<(), String> {
        if conn.capabilities["widgetDesktopInput"] != "hachi-input-v1" {
            return Err(UNSUPPORTED.into());
        }
        if conn.capture_active.load(Ordering::Acquire)
            || self.media_requests_pending.load(Ordering::Acquire) != 0
            || self.appearance_sync_active.load(Ordering::Acquire)
        {
            return Err(BUSY.into());
        }
        Ok(())
    }

    pub(crate) fn send_desktop_input(
        &self,
        board: &str,
        generation: u64,
        request_id: &str,
        payload: &Value,
    ) -> Result<Value, String> {
        self.desktop_exchange(board, generation, TOPIC, REPLY, request_id, payload)
    }

    pub(crate) fn desktop_view(&self, board: &str, generation: u64) -> Option<String> {
        let id = format!("{VIEW_PREFIX}{}", uuid::Uuid::new_v4().simple());
        let state = self
            .desktop_exchange(
                board,
                generation,
                VIEW,
                STATE,
                &id,
                &serde_json::json!({"requestId":id}),
            )
            .ok()?;
        if state["observationAvailable"] != true
            || state["active"] != true
            || state["requestId"] != id
        {
            return None;
        }
        Some(state["widgetId"].as_str()?.to_owned())
    }

    fn desktop_exchange(
        &self,
        board: &str,
        generation: u64,
        topic: &str,
        reply_topic: &str,
        request_id: &str,
        payload: &Value,
    ) -> Result<Value, String> {
        if !self.inbound_owner.is_current(generation)
            || crate::ble_transport::is_ble_generation(generation)
        {
            return Err(STALE.into());
        }
        let until = Instant::now() + DEADLINE;
        let (sender, receiver) = mpsc::channel();
        {
            let _transfer = self.asset_transfer_guard.try_lock().map_err(|_| BUSY)?;
            {
                let mut waiters = self.device_response_waiters.lock().map_err(|_| BUSY)?;
                if waiters
                    .iter()
                    .any(|w| w.response_topic == reply_topic && w.request_id == request_id)
                {
                    return Err(BUSY.into());
                }
                waiters.push(DeviceResponseWaiter {
                    request_id: request_id.into(),
                    response_topic: reply_topic.into(),
                    sender,
                });
            }
            if let Err(error) =
                self.send_inner(topic, payload, false, Some(board), Some(generation), None)
            {
                self.remove_device_response_waiter(request_id, reply_topic);
                // Do not pass through driver errors, identifiers or device messages.
                return Err(match error.as_str() {
                    UNSUPPORTED | BUSY => error,
                    _ => "USB 未能确认组件输入".into(),
                });
            }
        }
        // No lock is held during this wait. Media, OTA and RX can all advance.
        let result = receiver.recv_timeout(until.saturating_duration_since(Instant::now()));
        self.remove_device_response_waiter(request_id, reply_topic);
        let reply = result.map_err(|_| "USB 未收到组件输入回执，请先核对设备显示")?;
        if !self.inbound_owner.is_current(generation) {
            return Err(STALE.into());
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lan_agent::widget_data::Target;
    use crate::usb_serial::{resolve_device_response, DeviceResponseWaiter};
    use serde_json::json;
    use std::io::{self, Write};
    use std::sync::{atomic::AtomicBool, Arc, Mutex};

    const BOARD: &str = "p4-001122334455";

    struct Wire {
        pending: Vec<u8>,
        received: Arc<Mutex<Vec<Value>>>,
        waiters: Arc<Mutex<Vec<DeviceResponseWaiter>>>,
        rx_paused: Arc<AtomicBool>,
        session: u32,
        flags: u8,
    }

    impl Write for Wire {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            assert!(!self.rx_paused.load(Ordering::Acquire));
            self.pending.extend_from_slice(bytes);
            if self.pending.ends_with(b"\n") {
                assert!(self.pending.len() <= 1280);
                let msg: Value = serde_json::from_slice(&self.pending).unwrap();
                self.pending.clear();
                if msg["topic"] == "miniapp/query" {
                    let id = &msg["payload"]["requestId"];
                    assert!(view_message(VIEW, &msg["payload"]));
                    let mut state = json!({"requestId":"desktop-view-old","observationAvailable":true,
                        "active":true,"widgetId":"other"});
                    resolve_device_response(&self.waiters, STATE, &state);
                    state["requestId"] = id.clone();
                    state["widgetId"] = "demo".into();
                    resolve_device_response(&self.waiters, STATE, &state);
                    return Ok(bytes.len());
                }
                assert_eq!(msg["topic"], TOPIC);
                let request = &msg["payload"];
                self.received.lock().unwrap().push(request.clone());
                // Neither the old request nor the right ID on a different topic
                // may satisfy this operation, even for the same component.
                let mut reply = json!({"ok":true,"requestId":"other","session":0,"flags":2});
                resolve_device_response(&self.waiters, REPLY, &reply);
                reply["requestId"] = request["requestId"].clone();
                resolve_device_response(&self.waiters, "component/config-result", &reply);
                if request["requestId"] != "lost" {
                    reply["session"] = self.session.into();
                    reply["flags"] = self.flags.into();
                    if request["kind"] == "visual" {
                        reply["keyboardView"] = true.into();
                    }
                    resolve_device_response(&self.waiters, REPLY, &reply);
                }
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            panic!("component input must not drain the serial driver")
        }
    }

    impl UsbSerialManager {
        pub(crate) fn desktop_input_test_link(
            connection_id: u64,
            session: u32,
            flags: u8,
        ) -> (Self, Arc<Mutex<Vec<Value>>>) {
            let usb = UsbSerialManager::new();
            let received = Arc::new(Mutex::new(Vec::new()));
            *usb.connection.lock().unwrap() = Some(UsbConnection {
                connection_id,
                port_name: "memory-component-input".into(),
                baud_rate: super::super::P4_USB_UART_BAUD,
                writer: Box::new(Wire {
                    pending: Vec::new(),
                    received: received.clone(),
                    waiters: usb.device_response_waiters.clone(),
                    rx_paused: usb.serial_body_write_active.clone(),
                    session,
                    flags,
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
                capabilities: json!({"widgetData": crate::widget_data::PROTOCOL,"widgetDesktopInput":"hachi-input-v1"}),
                connected: true,
                cancel_reader: Arc::new(AtomicBool::new(false)),
                capture_active: Arc::new(AtomicBool::new(false)),
            });
            usb.activate_memory_test_connection();
            (usb, received)
        }
    }

    fn fixture() -> (UsbSerialManager, Arc<Mutex<Vec<Value>>>) {
        UsbSerialManager::desktop_input_test_link(1, 2, 3)
    }

    #[test]
    fn physical_usb_correlates_receipts_and_never_replays_lost_input() {
        let (usb, received) = fixture();
        let target = Target::current(&usb).unwrap();
        for payload in [
            json!({"requestId":"probe","widgetId":"demo","kind":"probe"}),
            json!({"requestId":"count","widgetId":"demo","kind":"activity","session":2,"count":8}),
            json!({"requestId":"text","widgetId":"demo","kind":"text","session":2,"text":"🐈\n你好"}),
        ] {
            let reply = target.desktop_input(&usb, &payload).unwrap();
            assert_eq!(reply["requestId"], payload["requestId"]);
            assert_eq!(reply["session"], 2);
            assert_eq!(received.lock().unwrap().last(), Some(&payload));
        }
        let lost = json!({"requestId":"lost","widgetId":"demo","kind":"text","session":2,"text":"synthetic"});
        let error = target.desktop_input(&usb, &lost).unwrap_err();
        assert!(!error.contains("synthetic"));
        assert_eq!(received.lock().unwrap().len(), 4);
        assert!(usb.device_response_waiters.lock().unwrap().is_empty());
    }

    #[test]
    fn protected_visual_preset_uses_only_the_authenticated_physical_endpoint() {
        let (usb, received) = fixture();
        let target = Target::current(&usb).unwrap();
        assert!(!target.protected_view_supported(&usb));
        usb.connection.lock().unwrap().as_mut().unwrap().capabilities["widgetKeyboardView"] =
            "hachi-keyboard-view-v1".into();
        assert!(target.protected_view_supported(&usb));
        for (request, preset) in [("lease", 0), ("space", 44), ("clear", 1)] {
            let frame = json!({"requestId":request,"widgetId":"demo","kind":"visual","session":2,"preset":preset});
            let reply = target.desktop_input(&usb, &frame).unwrap();
            assert_eq!(reply["keyboardView"], true);
            assert!(reply.get("preset").is_none());
            assert!(received.lock().unwrap().last().is_some_and(|frame| {
                frame.get("text").is_none() && frame["preset"] == preset
            }));
        }
        usb.inbound_owner.retire(1);
        let frame = json!({"requestId":"old","widgetId":"demo","kind":"visual","session":2,"preset":44});
        assert!(target.desktop_input(&usb, &frame).is_err());
        assert_eq!(received.lock().unwrap().len(), 3);
    }

    #[test]
    fn physical_usb_skips_busy_unbound_retired_and_unsupported_links() {
        let (usb, received) = fixture();
        let target = Target::current(&usb).unwrap();
        assert!(target.desktop_input_supported);
        let probe = json!({"requestId":"check","widgetId":"demo","kind":"probe"});
        assert!(usb.send(TOPIC, &probe).is_err());
        assert!(usb
            .send_desktop_input("p4-111111111111", 1, "check", &probe)
            .is_err());
        assert!(usb.send_desktop_input(BOARD, 2, "check", &probe).is_err());
        assert!(usb
            .send_desktop_input(
                BOARD,
                crate::ble_transport::BLE_GENERATION_BIT | 1,
                "check",
                &probe
            )
            .is_err());
        {
            let _guard = usb.asset_transfer_guard.lock().unwrap();
            assert!(target.desktop_input(&usb, &probe).is_err());
        }
        {
            let _guard = usb.wire_guard.lock().unwrap();
            assert!(target.desktop_input(&usb, &probe).is_err());
        }
        let too_large = json!({"requestId":"text","widgetId":"demo","kind":"text","session":2,"text":"界".repeat(420)});
        assert!(target.desktop_input(&usb, &too_large).is_err());
        let capture = usb
            .connection
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .capture_active
            .clone();
        capture.store(true, Ordering::Release);
        assert!(target.desktop_input(&usb, &probe).is_err());
        capture.store(false, Ordering::Release);
        usb.connection
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .capabilities["widgetDesktopInput"] = Value::Null;
        usb.activate_memory_test_connection();
        assert!(!Target::current(&usb).unwrap().desktop_input_supported);
        assert!(usb.desktop_view(BOARD, 1).is_none());
        assert_eq!(target.desktop_input(&usb, &probe).unwrap_err(), UNSUPPORTED);
        usb.inbound_owner.retire(1);
        assert_eq!(target.desktop_input(&usb, &probe).unwrap_err(), STALE);
        assert!(usb.device_response_waiters.lock().unwrap().is_empty());
        assert!(received.lock().unwrap().is_empty());
    }
}
