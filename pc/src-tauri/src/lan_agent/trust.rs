use super::{query_status, read_with_recovery};
use ring::hmac;
use zeroize::Zeroizing;

const CHALLENGE_BYTES: usize = 36;

fn challenge_proof(key: &[u8], encoded: &str, boot_id: &str) -> Result<Zeroizing<String>, String> {
    if encoded.len() != CHALLENGE_BYTES * 2 || !encoded.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("USB 返回的授权挑战无效。".into());
    }
    let mut challenge = [0; CHALLENGE_BYTES];
    for (i, byte) in challenge.iter_mut().enumerate() {
        *byte =
            u8::from_str_radix(&encoded[2 * i..2 * i + 2], 16).map_err(|_| "USB 授权挑战无效。")?;
    }
    if &challenge[16..32] != boot_id.as_bytes() {
        return Err("USB 上的设备与当前 Wi-Fi 配对目标不一致。".into());
    }
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    let tag = hmac::sign(&key, &challenge);
    Ok(Zeroizing::new(
        tag.as_ref().iter().map(|b| format!("{b:02x}")).collect(),
    ))
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrustTarget {
    board_device_id: String,
    boot_id: String,
    connection_id: String,
}

impl TrustTarget {
    fn matches(&self, usb_board: &str, connection_id: u64, lan_board: &str, lan_boot: &str) -> bool {
        self.board_device_id == usb_board && usb_board == lan_board
            && self.boot_id == lan_boot && self.connection_id == connection_id.to_string()
    }
}

#[tauri::command]
pub(crate) async fn lan_trust_usb(
    target: Option<TrustTarget>,
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
) -> Result<(), String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (board, connection_id) = usb
            .approval_connection()
            .ok_or("请用 USB 连接当前 Wi-Fi 配对的设备。")?;
        let (peer, status) = read_with_recovery(query_status, "无法读取已配对的 Wi-Fi 设备。")?;
        if board != status.board_device_id || target.as_ref().is_some_and(|t|
            !t.matches(&board, connection_id, &status.board_device_id, &status.boot_id)
        ) {
            return Err("USB 连接或 Wi-Fi 配对目标已改变，请刷新后重试。".into());
        }
        if status.control_trusted {
            return Ok(());
        }
        if !status.reboot_supported || !status.wifi_connected {
            return Err("设备未开放 USB 授权的无线控制。".into());
        }
        usb.with_asset_transfer_guard(|| {
            let challenge = usb.lan_trust_request(&board, connection_id, None)?;
            let encoded = challenge["challenge"]
                .as_str()
                .ok_or("USB 授权挑战缺失。")?;
            let proof = challenge_proof(peer.key.as_ref(), encoded, &status.boot_id)?;
            let reply = usb.lan_trust_request(&board, connection_id, Some(proof.as_str()));
            // Read back using the same key even if confirmation was lost.
            if query_status(&peer)
                .is_ok_and(|live| live.boot_id == status.boot_id && live.control_trusted)
            {
                return Ok(());
            }
            reply?;
            Err("无线控制授权未能确认，请重新读取设备状态。".into())
        })
    })
    .await
    .map_err(|_| "USB 授权任务未完成。")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Hardware: explicit board, USB port and optional enrollment of an unpaired device"]
    fn component_usage_over_paired_wifi() {
        use super::super::{config_path, discover, load_peer, pair_exchange, parse_address, save_peer, widget_data::{Route, Target}};
        use crate::usb_serial::UsbSerialManager;
        use serde_json::json;
        let board = std::env::var("PETUI_USAGE_HIL_BOARD").expect("explicit board");
        let usb = UsbSerialManager::new();
        if let Ok(port) = std::env::var("PETUI_USAGE_HIL_ENROLL_PORT") {
            usb.connect(&port, |_, _| {}).expect("USB handshake");
            let (wired, connection) = usb.approval_connection().expect("active USB generation");
            assert_eq!(wired, board);
            let device = discover().unwrap().into_iter().find(|v| v["id"] == board).expect("selected board online");
            let peer = if device["paired"] == false && device["ready"] == true {
                let address = parse_address(device["ip"].as_str().unwrap()).unwrap();
                let peer = pair_exchange(address, b"Hachimodock-auto-v1", true).expect("pair selected board");
                assert_eq!(query_status(&peer).unwrap().board_device_id, board);
                save_peer(&config_path().unwrap(), &peer).expect("save verified pairing");
                peer
            } else {
                load_peer().expect("use existing pairing")
            };
            let status = query_status(&peer).unwrap();
            assert_eq!(status.board_device_id, board);
            if !status.control_trusted {
                let challenge = usb.lan_trust_request(&board, connection, None).unwrap();
                let proof = challenge_proof(peer.key.as_ref(), challenge["challenge"].as_str().unwrap(), &status.boot_id).unwrap();
                usb.lan_trust_request(&board, connection, Some(proof.as_str())).unwrap();
                assert!(query_status(&peer).unwrap().control_trusted);
            }
            usb.disconnect();
        }
        let target = Target::current(&usb).expect("paired wireless route with no USB connection");
        assert!(matches!(&target.route, Route::Wifi { board: id, .. } if id == &board));
        let rows: Vec<_> = [("today", "123456"), ("last60s", "789")].into_iter().map(|(id,value)|
            json!({"id":id,"label":id,"value":value,"meta":"","detail":"","tone":0})).collect();
        target.publish(&usb, &json!({"source":"agent.usage","schema":1,"status":"ok","rows":rows,
            "message":"","ttlMs":10000,"clearOnExpire":true})).expect("firmware ACK");
    }

    #[test]
    fn displayed_target_must_still_match_both_transports() {
        let target = TrustTarget {
            board_device_id: "a".into(), boot_id: "new".into(), connection_id: u64::MAX.to_string(),
        };
        assert!(target.matches("a", u64::MAX, "a", "new"));
        assert!(!target.matches("a", u64::MAX - 1, "a", "new"));
        assert!(!target.matches("a", u64::MAX, "a", "old"));
        assert!(!target.matches("a", u64::MAX, "b", "new"));
        assert!(!target.matches("b", u64::MAX, "b", "new"));
    }

    #[test]
    fn proof_binds_nonce_boot_generation_and_key() {
        let key = [0x71; 16];
        let boot = "0123456789abcdef";
        let challenge = "000000000000000000000000000000003031323334353637383961626364656600000001";
        let expected = challenge_proof(&key, challenge, boot).unwrap();
        assert_eq!(expected.len(), 64);
        assert!(challenge_proof(&key, challenge, "1123456789abcdef").is_err());
        assert_ne!(
            *expected,
            *challenge_proof(&[0x72; 16], challenge, boot).unwrap()
        );
        let next = format!("{}2", &challenge[..71]);
        assert_ne!(*expected, *challenge_proof(&key, &next, boot).unwrap());
    }
}
