//! Companion priority for verified observations. The direct tuple is the
//! transport, board, boot and connection ID. A paired target is board and boot.
//! A selected route is a view, not a lease to perform a write.
use serde::{Deserialize, Serialize};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transport {
    Usb,
    Wifi,
    Ble,
    Offline,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Route {
    pub transport: Transport,
    pub board_device_id: String,
    pub boot_id: String,
    pub connection_id: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteOperation {
    Firmware,
    Component,
}

impl Route {
    /// The caller confirms an exact route. Poll sequence numbers order
    /// observations, but only the connection generation and boot identify
    /// the device session. Transport-specific checks still run at commit.
    pub fn accepts_write(&self, expected: &Route, operation: WriteOperation) -> bool {
        if self != expected || self.board_device_id.trim().is_empty() {
            return false;
        }
        match self.transport {
            Transport::Offline => false,
            Transport::Wifi => {
                self.connection_id.is_empty()
                    && self.boot_id.len() == 16
                    && self
                        .boot_id
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
            }
            Transport::Usb | Transport::Ble => {
                (self.transport == Transport::Usb || operation == WriteOperation::Component)
                    && self
                        .connection_id
                        .parse::<u64>()
                        .is_ok_and(|id| id != 0 && id.to_string() == self.connection_id)
            }
        }
    }
}

pub fn select_route(
    direct: Option<(&str, &str, &str, &str)>,
    wifi: Option<(String, String)>,
) -> Route {
    match (direct, wifi) {
        (None | Some(("ble", ..)), Some((board_device_id, boot_id))) => Route {
            transport: Transport::Wifi,
            board_device_id,
            boot_id,
            connection_id: String::new(),
        },
        (Some((link @ ("usb" | "ble"), board, boot, connection)), _) => Route {
            transport: if link == "usb" {
                Transport::Usb
            } else {
                Transport::Ble
            },
            board_device_id: board.to_owned(),
            boot_id: boot.to_owned(),
            connection_id: connection.to_owned(),
        },
        // An unknown direct link must not authorize USB or a Wi-Fi fallback.
        _ => Route {
            transport: Transport::Offline,
            board_device_id: String::new(),
            boot_id: String::new(),
            connection_id: String::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_pin_direct_generation_board_boot_and_transport() {
        let usb =
            |board, boot, connection| select_route(Some(("usb", board, boot, connection)), None);
        let current = usb("a", "old", "9007199254740993");
        let ble = select_route(Some(("ble", "a", "old", "9223372036854775809")), None);
        assert!(current.accepts_write(&current, WriteOperation::Firmware));
        assert!(ble.accepts_write(&ble, WriteOperation::Component));
        assert!(!ble.accepts_write(&ble, WriteOperation::Firmware));
        for changed in [
            usb("b", "old", "9007199254740993"),
            usb("a", "new", "9007199254740993"),
            usb("a", "old", "9007199254740992"),
            ble,
            select_route(None, None),
        ] {
            assert!(!changed.accepts_write(&current, WriteOperation::Component));
            assert!(!changed.accepts_write(&current, WriteOperation::Firmware));
        }
        for generation in ["", "0", "+1", "01", "18446744073709551616"] {
            let incomplete = usb("a", "", generation);
            assert!(!incomplete.accepts_write(&incomplete, WriteOperation::Component));
        }
    }

    #[test]
    fn wifi_writes_never_follow_a_reboot_disconnect_or_usb_takeover() {
        let wifi = || Some(("paired".into(), "0123456789abcdef".into()));
        let expected = select_route(None, wifi());
        assert!(expected.accepts_write(&expected, WriteOperation::Firmware));
        for changed in [
            select_route(None, Some(("other".into(), "0123456789abcdef".into()))),
            select_route(None, Some(("paired".into(), "fedcba9876543210".into()))),
            select_route(Some(("usb", "paired", "0123456789abcdef", "1")), wifi()),
            select_route(Some(("unknown", "paired", "", "1")), wifi()),
            select_route(None, None),
        ] {
            assert!(!changed.accepts_write(&expected, WriteOperation::Component));
            assert!(!changed.accepts_write(&expected, WriteOperation::Firmware));
        }
        let invalid = select_route(None, Some(("paired".into(), "".into())));
        assert!(!invalid.accepts_write(&invalid, WriteOperation::Firmware));
    }

    #[test]
    fn route_priority_preserves_identity_and_exact_generation() {
        let wifi = Some(("board-wifi".into(), "boot-2".into()));
        let usb = Some(("usb", "board-usb", "boot-1", "9007199254740993"));
        let ble = Some(("ble", "board-ble", "boot-3", "9223372036854775809"));
        let wired = select_route(usb, wifi.clone());
        assert_eq!(wired.transport, Transport::Usb);
        assert_eq!(wired.board_device_id, "board-usb");
        assert_eq!(wired.connection_id, "9007199254740993");
        let paired = select_route(ble, wifi);
        assert_eq!(paired.transport, Transport::Wifi);
        assert_eq!(paired.board_device_id, "board-wifi");
        assert_eq!(paired.boot_id, "boot-2");
        assert!(paired.connection_id.is_empty());
        let bluetooth = select_route(ble, None);
        assert_eq!(bluetooth.transport, Transport::Ble);
        assert_eq!(bluetooth.connection_id, "9223372036854775809");
        let offline = select_route(None, None);
        assert_eq!(offline.transport, Transport::Offline);
        assert!(offline.board_device_id.is_empty());
        assert!(offline.boot_id.is_empty());
        assert!(offline.connection_id.is_empty());
    }
}
