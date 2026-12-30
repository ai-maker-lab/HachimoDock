//! Shared publication route for already projected widget/data snapshots.
use super::{exchange_response, load_peer, query_status, require_no_usb, Peer};
use crate::usb_serial::UsbSerialManager;
use serde_json::Value;
use std::{
    sync::{Mutex, RwLock, RwLockReadGuard, RwLockWriteGuard},
    time::{Duration, Instant},
};

const MODE: u8 = 19;
// Includes the fixed identity prefix and worst-case escaping for 20 widget rows.
const BODY_MAX: usize = 10 * 1024;
const STATUS_INTERVAL: Duration = Duration::from_secs(4);

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Route {
    Usb { board: String, connection: u64 },
    Wifi { board: String, boot: String },
}

#[derive(Clone)]
pub(crate) struct Target {
    pub(crate) route: Route,
    wifi: Option<Peer>,
    expiry: bool,
    device_watchlist: bool,
    pub(crate) desktop_input_supported: bool,
    pub(super) host_flags: u8,
}

struct CheckedPeer {
    peer: Peer,
    at: Instant,
    route: Option<Route>,
    desktop_input_supported: bool,
    host_flags: u8,
}

static STATUS: Mutex<Option<CheckedPeer>> = Mutex::new(None);
// Foreground operations can retain their existing concurrency. Each background
// exchange needs the lane to itself and yields immediately if it is occupied.
static LAN_LANE: RwLock<()> = RwLock::new(());

pub(super) fn foreground() -> Result<RwLockReadGuard<'static, ()>, String> {
    LAN_LANE.read().map_err(|_| "无线传输暂不可用".into())
}

pub(super) fn background(usb: &UsbSerialManager) -> Option<RwLockWriteGuard<'static, ()>> {
    let lane = LAN_LANE.try_write().ok()?;
    require_no_usb(usb).ok()?;
    if usb.transfer_in_progress()
        || crate::component_audio::voice_busy()
        || crate::component_audio::active_for_exit()
    {
        return None;
    }
    Some(lane)
}

pub(super) fn same_peer(a: &Peer, b: &Peer) -> bool {
    a.address == b.address && a.key.as_ref() == b.key.as_ref()
}

pub(super) fn valid_identity(board: &str, boot: &str) -> bool {
    boot.len() == 16
        && boot.bytes().all(|b| b.is_ascii_hexdigit())
        && board
            .strip_prefix("p4-")
            .is_some_and(|mac| mac.len() == 12 && mac.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl Target {
    pub(crate) fn wifi_address(&self) -> Option<std::net::SocketAddr> {
        self.wifi.as_ref().map(|peer| peer.address)
    }

    fn resolve_wifi_target(
        peer: Peer,
        query: impl FnOnce(&Peer) -> std::io::Result<super::LanDeviceStatus>,
    ) -> Option<(Self, bool)> {
        let mut cached = STATUS.lock().ok()?;
        let mut wake = false;
        if cached
            .as_ref()
            .is_none_or(|old| !same_peer(&old.peer, &peer) || old.at.elapsed() >= STATUS_INTERVAL)
        {
            let mut host_flags = 0;
            let mut desktop_input_supported = false;
            let route = query(&peer).ok().and_then(|status| {
                host_flags = status.component_host_flags;
                // Mode 27 first shipped in R355. Older peers have no input mailbox.
                desktop_input_supported = !status.usb_active()
                    && crate::parse_firmware_revision(&status.firmware) >= 355;
                (status.wifi_connected
                    && status.control_trusted
                    && status.widget_data_delivery
                    && status.wireless_realtime_busy != Some(true)
                    && valid_identity(&status.board_device_id, &status.boot_id))
                .then_some(Route::Wifi {
                    board: status.board_device_id,
                    boot: status.boot_id,
                })
            });
            wake = host_flags == 3
                && route.is_some()
                && cached.as_ref().is_some_and(|old| {
                    old.host_flags == 1 && old.route == route && same_peer(&old.peer, &peer)
                });
            *cached = Some(CheckedPeer {
                peer: peer.clone(),
                at: Instant::now(),
                route,
                desktop_input_supported,
                host_flags,
            });
        }
        let status = cached.as_ref()?;
        let route = status.route.clone()?;
        let host_flags = status.host_flags;
        Some((
            Self {
                route,
                wifi: Some(peer),
                expiry: true,
                device_watchlist: true,
                desktop_input_supported: status.desktop_input_supported,
                host_flags,
            },
            wake,
        ))
    }

    pub(crate) fn current(usb: &UsbSerialManager) -> Option<Self> {
        let status = usb.link_status();
        if status.connected {
            let connection = status.connection_id.parse::<u64>().ok()?;
            return (connection != 0
                && !status.board_device_id.is_empty()
                && status.capabilities["widgetData"] == crate::widget_data::PROTOCOL)
                .then(|| Self {
                    route: Route::Usb {
                        board: status.board_device_id,
                        connection,
                    },
                    wifi: None,
                    host_flags: 0,
                    desktop_input_supported: status.capabilities["widgetDesktopInput"] == "hachi-input-v1",
                    expiry: status.capabilities["widgetDataExpiry"] == "p4-data-expiry-v1",
                    device_watchlist: status.capabilities["widgetWifiData"] == "p4-wifi-data-v1",
                });
        }

        let _lane = background(usb)?;
        let peer = load_peer()?;
        let (target, wake) = Self::resolve_wifi_target(peer, query_status)?;
        drop(_lane);
        if wake {
            super::component_events::foreground_observed();
        }
        Some(target)
    }

    fn current_for_events_with(
        usb: &UsbSerialManager,
        load: impl FnOnce() -> Option<Peer>,
        query: impl FnOnce(&Peer) -> std::io::Result<super::LanDeviceStatus>,
    ) -> Option<Self> {
        if usb.link_status().connected || usb.transfer_in_progress() {
            return None;
        }
        require_no_usb(usb).ok()?;
        let _lane = foreground().ok()?;
        if usb.link_status().connected || usb.transfer_in_progress() {
            return None;
        }
        require_no_usb(usb).ok()?;
        let peer = load()?;
        let (target, wake) = Self::resolve_wifi_target(peer, query)?;
        drop(_lane);
        if wake {
            super::component_events::foreground_observed();
        }
        Some(target)
    }

    /// Foreground-critical event/heartbeat target lookup. Shares `STATUS` with
    /// `Target::current` and refreshes via the shared `foreground()` read lock
    /// so active component audio or note capture never starves mode-22 polling.
    pub(crate) fn current_for_events(usb: &UsbSerialManager) -> Option<Self> {
        Self::current_for_events_with(usb, load_peer, query_status)
    }

    pub(super) fn paired_peer(&self) -> Option<&Peer> {
        self.wifi.as_ref()
    }

    pub(crate) fn supports_expiry(&self) -> bool {
        self.expiry
    }

    pub(crate) fn supports_device_watchlist(&self) -> bool {
        self.device_watchlist
    }

    pub(crate) fn publish(&self, usb: &UsbSerialManager, payload: &Value) -> Result<(), String> {
        if self.host_flags == 1 && self.wifi.is_some() && payload["source"] == "computer.status" {
            let mut hinted = payload.clone();
            hinted["hostActivityHint"] = true.into();
            return publish_scoped(&self.route, self.wifi.as_ref(), usb, &hinted);
        }
        publish_scoped(&self.route, self.wifi.as_ref(), usb, payload)
    }
}

// A fetch completion already owns a checked route. Reuse that exact peer and
// USB generation without doing discovery again.
pub(super) fn publish_scoped(
    route: &Route,
    wifi: Option<&Peer>,
    usb: &UsbSerialManager,
    payload: &Value,
) -> Result<(), String> {
    match route {
        Route::Usb { board, connection } => {
            usb.send_widget_data_scoped(board, Some(*connection), payload)
        }
        Route::Wifi { board, boot } => {
            let body = request_body(board, boot, payload).ok_or("组件数据超过无线传输限制")?;
            let _lane = background(usb).ok_or("无线组件数据传输忙")?;
            let peer = wifi.ok_or("无线组件数据未连接")?;
            let current = load_peer().ok_or("无线配对已变化")?;
            if !same_peer(&current, peer) {
                return Err("无线配对已变化".into());
            }
            require_no_usb(usb)?;
            let reply = exchange_response(peer, MODE, &body, Some(1))
                .map_err(|_| "无线组件数据未获确认")?;
            let ack = match reply.as_slice() {
                [5 | 7] if payload["weatherProbe"] == true => {
                    crate::local_widget_data::weather_requested(route.clone());
                    reply[0] & !4
                }
                [code] => *code,
                _ => return Err("无线组件数据回执无效".into()),
            };
            if ack == 3 && payload["hostActivityHint"] == true {
                let mut cached = STATUS.lock().map_err(|_| "无线状态不可用")?;
                let wake = cached.as_mut().is_some_and(|old| old.mark_active(route, peer));
                drop(cached);
                drop(_lane);
                if wake { super::component_events::foreground_observed(); }
                return Ok(());
            }
            (ack == 1).then_some(()).ok_or_else(|| "设备未接收组件数据".into())
        }
    }
}

impl CheckedPeer {
    fn mark_active(&mut self, route: &Route, peer: &Peer) -> bool {
        if self.host_flags != 1 || self.route.as_ref() != Some(route) || !same_peer(&self.peer, peer) {
            return false;
        }
        self.host_flags = 3;
        true
    }
}

fn request_body(board: &str, boot: &str, payload: &Value) -> Option<Vec<u8>> {
    let mut body = boot.as_bytes().to_vec();
    body.extend_from_slice(board.as_bytes());
    serde_json::to_writer(&mut body, payload).ok()?;
    (body.len() <= BODY_MAX).then_some(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    impl Target {
        // The status cache and the temporary audio-busy guard are process-wide.
        pub(crate) fn desktop_input_test_guard() -> std::sync::MutexGuard<'static, ()> {
            static SERIAL: Mutex<()> = Mutex::new(());
            SERIAL.lock().unwrap()
        }
    }

    #[test]
    fn activity_hint_requires_same_pairing_route_and_rising_edge() {
        let peer = Peer { address:"127.0.0.1:1234".parse().unwrap(), key:zeroize::Zeroizing::new([1;16]) };
        let route = Route::Wifi {board:"board".into(), boot:"boot".into()};
        let mut state = CheckedPeer {peer:peer.clone(), at:Instant::now(),route:Some(route.clone()), host_flags:1, desktop_input_supported:false};
        let mut other = peer.clone();
        other.key = zeroize::Zeroizing::new([2;16]);
        assert!(!state.mark_active(&route,&other));
        assert!(!state.mark_active(&Route::Wifi {board:"board".into(), boot:"next".into()},&peer));
        assert!(state.mark_active(&route,&peer));
        assert!(!state.mark_active(&route,&peer));
        state.host_flags=0;
        assert!(!state.mark_active(&route,&peer));
    }

    #[test]
    fn request_preserves_projected_snapshot_schema_and_ttl() {
        let board = "p4-001122334455";
        let boot = "0123456789abcdef";
        assert!(valid_identity(board, boot));
        assert!(!valid_identity("p4-00112233445x", boot));
        assert!(!valid_identity(board, "bad-boot"));
        for source in [
            "computer.status",
            "todos.upcoming",
            "location.current",
            "github.me",
            "stocks.watchlist",
            "fetch.example",
        ] {
            let payload = json!({
                "schema": 1, "source": source, "rows": [], "ttlMs": 30000,
                "status": "empty", "message": "", "clearOnExpire": true,
            });
            let body = request_body(board, boot, &payload).unwrap();
            assert_eq!(&body[..16], boot.as_bytes());
            assert_eq!(&body[16..31], board.as_bytes());
            assert_eq!(
                serde_json::from_slice::<Value>(&body[31..]).unwrap(),
                payload
            );
        }
        assert!(request_body(board, boot, &json!({"message": "x".repeat(BODY_MAX)})).is_none());
    }

    #[test]
    fn body_budget_covers_a_full_list_with_escaped_values() {
        let rows: Vec<_> = (0..20)
            .map(|i| {
                json!({
                    "id": format!("{i:02}{}", "\\".repeat(21)),
                    "label": "\\".repeat(36), "value": "\\".repeat(24),
                    "detail": "\\".repeat(24), "meta": "\\".repeat(63), "tone": -1,
                })
            })
            .collect();
        let payload = json!({
            "schema": 1, "source": format!("fetch.{}", "a".repeat(41)),
            "rows": rows, "ttlMs": 300000, "status": "error", "date": "2026-11-19",
            "message": "\\".repeat(90), "clearOnExpire": true,
        });
        assert!(request_body("p4-001122334455", "0123456789abcdef", &payload).is_some());
    }

    fn wifi_status() -> Value {
        json!({
            "firmware": "v1",
            "bootId": "0123456789abcdef",
            "boardDeviceId": "p4-001122334455",
            "wifiConnected": true,
            "controlTrusted": true,
            "wd": true,
            "ops": true,
            "wirelessRealtimeBusy": false,
            "a": 3,
            "clockSynchronized": true,
            "httpsSuccesses": 0,
            "httpsFailures": 0
        })
    }

    #[test]
    fn desktop_input_wifi_checks_revision_usb_owner_trust_and_pairing_changes() {
        let _guard = Target::desktop_input_test_guard();
        let mut peer = Peer {
            address: "127.0.0.1:29462".parse().unwrap(),
            key: zeroize::Zeroizing::new([0x42; 16]),
        };
        let read = |peer: &Peer, value: &Value| {
            Target::resolve_wifi_target(peer.clone(), |_| {
                Ok(serde_json::from_value(value.clone()).unwrap())
            })
            .map(|(target, _)| target)
        };
        let mut value = wifi_status();
        for (version, rtc_key, supported) in [
            ("v1", 0, false),
            ("0.7.148-p4-r354-wifi6", 0, false),
            ("0.7.148-p4-r355-wifi6", 0, true),
            ("0.7.148-p4-r355-wifi6", 2, false),
            ("0.7.148-p4-r356-wifi6", 1, true),
        ] {
            *STATUS.lock().unwrap() = None;
            value["firmware"] = version.into();
            value["rtcKey"] = rtc_key.into();
            let target = read(&peer, &value).expect("regular widget data is still available");
            assert_eq!(target.desktop_input_supported, supported);
            let (cached, _) =
                Target::resolve_wifi_target(peer.clone(), |_| panic!("cache miss")).unwrap();
            assert_eq!(cached.desktop_input_supported, supported);
        }
        let old = read(&peer, &value).unwrap();
        peer.key = zeroize::Zeroizing::new([0x43; 16]);
        value["bootId"] = "0123456789abcdee".into();
        value["firmware"] = "0.7.148-p4-r354-wifi6".into();
        let changed = read(&peer, &value).unwrap();
        assert!(changed.route != old.route);
        assert!(!changed.desktop_input_supported);

        value["firmware"] = "0.7.148-p4-r355-wifi6".into();
        for (key, invalid) in [
            ("wifiConnected", json!(false)),
            ("controlTrusted", json!(false)),
            ("wd", json!(false)),
            ("wirelessRealtimeBusy", json!(true)),
            ("bootId", json!("invalid")),
            ("boardDeviceId", json!("invalid")),
        ] {
            *STATUS.lock().unwrap() = None;
            let mut reject = value.clone();
            reject[key] = invalid;
            assert!(read(&peer, &reject).is_none(), "{key}");
        }
        *STATUS.lock().unwrap() = None;
    }

    #[test]
    fn current_for_events_succeeds_while_audio_active_and_foreground_held() {
        let _guard = Target::desktop_input_test_guard();
        let usb = UsbSerialManager::new();
        let peer = Peer {
            address: "127.0.0.1:29461".parse().unwrap(),
            key: zeroize::Zeroizing::new([0x55; 16]),
        };
        let status_json = wifi_status();
        let parsed: super::super::LanDeviceStatus =
            serde_json::from_value(status_json.clone()).unwrap();
        assert_eq!(parsed.component_host_flags, 3);
        assert!(parsed.widget_data_delivery);

        // Hold both active component_audio and a concurrent foreground() read lock.
        let _audio_active = crate::component_audio::test_active_for_exit_guard();
        assert!(crate::component_audio::active_for_exit());
        let _fg = foreground().unwrap();
        assert!(background(&usb).is_none());

        let queries = std::cell::Cell::new(0usize);
        let first = Target::current_for_events_with(
            &usb,
            || Some(peer.clone()),
            |_| {
                queries.set(queries.get() + 1);
                Ok(serde_json::from_value(status_json.clone()).unwrap())
            },
        )
        .expect("events target must not be blocked by audio playback or foreground read lock");
        assert_eq!(queries.get(), 1);
        assert_eq!(first.host_flags, 3);
        assert!(matches!(
            first.route,
            Route::Wifi { ref board, ref boot }
                if board == "p4-001122334455" && boot == "0123456789abcdef"
        ));

        // Second call within STATUS_INTERVAL reuses the shared STATUS cache.
        let second = Target::current_for_events_with(
            &usb,
            || Some(peer.clone()),
            |_| panic!("fresh STATUS cache should be reused"),
        )
        .expect("cached events target");
        assert_eq!(second.host_flags, 3);
        assert_eq!(queries.get(), 1);
        *STATUS.lock().unwrap() = None;
    }
}
