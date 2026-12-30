//! Shared USB / paired LAN input for the foreground widget.
//! Never switch transports or repeat a request after submission.
use super::{
    exchange_link_bounded, load_peer,
    widget_data::{self, Route, Target},
    Peer, PAIRING_MUTATION,
};
use crate::usb_serial::UsbSerialManager;
use serde_json::Value;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const MODE: u8 = 27;
const REQUEST_MAX: usize = 1024;
const REPLY_MAX: usize = 256;
const DEADLINE: Duration = Duration::from_millis(600);
const INVALID: &str = "组件电脑输入格式不正确";
const BAD_REPLY: &str = "组件输入回执无效，请先核对设备显示";
const CHANGED: &str = "设备连接已变化，请重新打开组件";

fn request_id(payload: &Value) -> Result<&str, String> {
    let id = payload["requestId"].as_str().ok_or(INVALID)?;
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return Err(INVALID.into());
    }
    Ok(id)
}

fn checked_reply(reply: Value, id: &str) -> Result<Value, String> {
    if reply["requestId"].as_str() != Some(id) || !reply["ok"].is_boolean() {
        return Err(BAD_REPLY.into());
    }
    // Return only protocol fields. Never forward device diagnostics or echoed text.
    Ok(serde_json::json!({
        "requestId": id, "ok": reply["ok"],
        "session": reply["session"].as_u64(), "flags": reply["flags"].as_u64(),
        "keyboardView": reply["keyboardView"] == true
    }))
}

fn wifi_exchange(peer: &Peer, board: &str, boot: &str, encoded: &[u8]) -> Result<Value, String> {
    if !widget_data::valid_identity(board, boot) {
        return Err(CHANGED.into());
    }
    let mut body = Zeroizing::new(Vec::with_capacity(31 + encoded.len()));
    body.extend_from_slice(boot.as_bytes());
    body.extend_from_slice(board.as_bytes());
    body.extend_from_slice(encoded);
    let link = exchange_link_bounded(
        peer,
        MODE,
        &body,
        Some(REPLY_MAX),
        DEADLINE,
        Some(Instant::now() + DEADLINE),
    )
    .map_err(|_| "Wi-Fi 未收到组件输入回执，请检查连接和固件版本")?;
    serde_json::from_slice(&link.reply).map_err(|_| BAD_REPLY.into())
}

// R355's paired panel query provides the active ID without requiring the
// package or its UI on this computer. A selection is not a foreground grant.
fn active_widget(reply: &Value, board: &str, boot: &str) -> Option<String> {
    if !super::panel_receipt_matches(reply, board, boot)
        || reply["ok"] != true
        || reply["complete"] != true
        || reply["recoveryBlocked"] != false
    {
        return None;
    }
    let id = reply["activeWidgetId"].as_str()?;
    crate::component_extension::valid_id(id).then(|| id.to_owned())
}

fn wifi_view(peer: &Peer, board: &str, boot: &str) -> Result<String, String> {
    if !widget_data::valid_identity(board, boot) {
        return Err(CHANGED.into());
    }
    let mut body = boot.as_bytes().to_vec();
    body.push(super::LanPanelOperation::ReadComponents as u8);
    let link = exchange_link_bounded(
        peer,
        super::PANEL_CONTROL,
        &body,
        Some(super::MAX_BODY - 2),
        DEADLINE,
        Some(Instant::now() + DEADLINE),
    )
    .map_err(|_| CHANGED)?;
    let reply = serde_json::from_slice(&link.reply).map_err(|_| BAD_REPLY)?;
    active_widget(&reply, board, boot).ok_or_else(|| CHANGED.into())
}

impl Target {
    pub(crate) fn protected_view_supported(&self, usb: &UsbSerialManager) -> bool {
        const PROFILE: &str = "hachi-keyboard-view-v1";
        match &self.route {
            Route::Usb { board, connection } => {
                let status = usb.link_status();
                status.connected
                    && status.board_device_id == *board
                    && status.connection_id.parse::<u64>().ok() == Some(*connection)
                    && status.capabilities["widgetKeyboardView"] == PROFILE
            }
            Route::Wifi { board, boot } => self.with_input_peer(usb, |peer| {
                let status = super::query_status(peer).map_err(|_| CHANGED)?;
                if status.board_device_id != *board || status.boot_id != *boot || status.usb_active()
                    || !status.wifi_connected || !status.control_trusted
                    || !status.component_bundle || status.rtc_key & 128 == 0
                {
                    return Err(CHANGED.into());
                }
                let descriptor = super::read_component_target(peer, &status).map_err(|_| CHANGED)?;
                Ok(descriptor.capabilities["widgetKeyboardView"] == PROFILE)
            }).unwrap_or(false),
        }
    }

    fn with_input_peer<T>(
        &self,
        usb: &UsbSerialManager,
        send: impl FnOnce(&Peer) -> Result<T, String>,
    ) -> Result<T, String> {
        let _lane = widget_data::background(usb).ok_or("无线组件通道正忙")?;
        let _pairing = PAIRING_MUTATION.try_lock().map_err(|_| CHANGED)?;
        let peer = self.paired_peer().ok_or(CHANGED)?;
        let current = load_peer().ok_or(CHANGED)?;
        if !widget_data::same_peer(peer, &current) || usb.link_status().connected {
            return Err(CHANGED.into());
        }
        send(peer)
    }

    pub(crate) fn desktop_input_widget(&self, usb: &UsbSerialManager) -> Option<String> {
        match &self.route {
            Route::Usb { board, connection } => usb.desktop_view(board, *connection),
            Route::Wifi { board, boot } => self
                .with_input_peer(usb, |peer| wifi_view(peer, board, boot))
                .ok(),
        }
    }

    pub(crate) fn desktop_input(
        &self,
        usb: &UsbSerialManager,
        payload: &Value,
    ) -> Result<Value, String> {
        let id = request_id(payload)?;
        let encoded = Zeroizing::new(serde_json::to_vec(payload).map_err(|_| INVALID)?);
        if encoded.len() > REQUEST_MAX {
            return Err("组件输入内容过长".into());
        }
        let reply = match &self.route {
            Route::Usb { board, connection } => {
                usb.send_desktop_input(board, *connection, id, payload)?
            }
            Route::Wifi { board, boot } => {
                self.with_input_peer(usb, |peer| wifi_exchange(peer, board, boot, &encoded))?
            }
        };
        checked_reply(reply, id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lan_agent::{
        confirmation_tests::{accept, assert_no_replay},
        nonce, session_key,
    };
    use ring::aead;
    use serde_json::json;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    const BOARD: &str = "p4-001122334455";
    const BOOT: &str = "0123456789abcdef";

    #[test]
    fn discovery_uses_only_the_active_id_on_the_checked_device() {
        let reply = json!({"boardDeviceId":BOARD, "bootId":BOOT, "ok":true, "complete":true,
            "recoveryBlocked":false, "activeWidgetId":"new-instrument", "selectedWidgetId":"other"});
        assert_eq!(
            active_widget(&reply, BOARD, BOOT).as_deref(),
            Some("new-instrument")
        );
        for (key, value) in [
            ("boardDeviceId", json!("wrong")),
            ("bootId", json!("stale")),
            ("ok", json!(false)),
            ("complete", json!(false)),
            ("recoveryBlocked", json!(true)),
            ("activeWidgetId", Value::Null),
            ("activeWidgetId", json!("../other")),
        ] {
            let mut bad = reply.clone();
            bad[key] = value;
            assert!(active_widget(&bad, BOARD, BOOT).is_none());
        }
    }

    #[test]
    fn scoped_receipts_do_not_echo_input_or_accept_a_different_request() {
        for id in ["", "a\nb", "中文", &"x".repeat(65)] {
            assert!(request_id(&json!({"requestId":id})).is_err());
        }
        for reply in [
            json!({"requestId":"old","ok":true}),
            json!({"requestId":"new","ok":1}),
            json!({"ok":true}),
        ] {
            assert!(checked_reply(reply, "new").is_err());
        }
        let reply = checked_reply(
            json!({"requestId":"new","ok":false,"message":"echo","text":"synthetic"}),
            "new",
        )
        .unwrap();
        assert_eq!(reply["ok"], false);
        assert!(reply.get("text").is_none() && reply.get("message").is_none());
        let protected = checked_reply(
            json!({"requestId":"visual","ok":true,"session":7,"flags":3,"keyboardView":true,"preset":44}),
            "visual",
        )
        .unwrap();
        assert_eq!(protected["keyboardView"], true);
        assert!(protected.get("preset").is_none());
    }

    #[test]
    fn paired_input_validates_identity_receipt_and_no_replay() {
        for fault in ["", "lost", "tag", "oversize", "other", "visual"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let peer = Peer {
                address: listener.local_addr().unwrap(),
                key: Zeroizing::new([31; 16]),
            };
            let visual = fault == "visual";
            let payload = if visual {
                json!({"requestId":"input","widgetId":"demo","kind":"visual","session":8,"preset":44})
            } else {
                json!({"requestId":"input","widgetId":"demo","kind":"text","session":8,"text":"输入🚀\n"})
            };
            let encoded = serde_json::to_vec(&payload).unwrap();
            assert!(wifi_exchange(&peer, "p4-bad", BOOT, &encoded).is_err());
            assert!(wifi_exchange(&peer, BOARD, "invalid", &encoded).is_err());
            let server = std::thread::spawn(move || {
                let mut socket = accept(&listener);
                let mut client = [0; 16];
                socket.read_exact(&mut client).unwrap();
                let server = [12; 16];
                socket.write_all(&server).unwrap();
                let key = session_key(&[31; 16], &client, &server);
                let mut h = [0; 3];
                socket.read_exact(&mut h).unwrap();
                assert_eq!(h[0], 27);
                let len = u16::from_be_bytes([h[1], h[2]]) as usize;
                let mut packet = vec![0; len + 16];
                socket.read_exact(&mut packet).unwrap();
                let body = key
                    .open_in_place(nonce(0), aead::Aad::from(h), &mut packet)
                    .unwrap();
                assert_eq!(&body[..16], BOOT.as_bytes());
                assert_eq!(&body[16..31], BOARD.as_bytes());
                assert_eq!(
                    serde_json::from_slice::<Value>(&body[31..]).unwrap(),
                    payload
                );
                if fault == "lost" {
                    return listener;
                }
                if fault == "oversize" {
                    socket.write_all(&257u16.to_be_bytes()).unwrap();
                    return listener;
                }
                let id = if fault == "other" { "old" } else { "input" };
                let mut reply = serde_json::to_vec(&json!({
                    "requestId":id, "ok":true, "flags":3, "session":8, "keyboardView":visual,
                })).unwrap();
                let count = (reply.len() as u16).to_be_bytes();
                key.seal_in_place_append_tag(
                    nonce(1),
                    aead::Aad::from([h[0], h[1], h[2], count[0], count[1]]),
                    &mut reply,
                )
                .unwrap();
                if fault == "tag" {
                    reply[0] ^= 1;
                }
                socket.write_all(&count).unwrap();
                socket.write_all(&reply).unwrap();
                listener
            });
            let result =
                wifi_exchange(&peer, BOARD, BOOT, &encoded).and_then(|v| checked_reply(v, "input"));
            assert_eq!(result.is_ok(), fault.is_empty() || visual);
            if visual {
                let receipt = result.unwrap();
                assert_eq!(receipt["keyboardView"], true);
                assert!(receipt.get("preset").is_none());
            }
            assert_no_replay(server.join().unwrap());
        }
    }
}
