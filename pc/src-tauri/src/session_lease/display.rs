//! Display-only paths. Neither the BLE generation nor a source-only bubble
//! can stand in for an authenticated voice route or a follow transaction.
use super::{
    background::{self, Route},
    current_timestamp_ms, Lease, UsbSerialManager,
};
use crate::{
    ble_transport::{is_ble_generation, BLE_GENERATION_BIT},
    P4SessionBinding,
};
use serde_json::Value;

fn direct_generation(transport: &str, connection: &str, board: &str, boot: &str) -> Option<u64> {
    let id = connection.parse::<u64>().ok()?;
    if id == 0 || id.to_string() != connection {
        return None;
    }
    match transport {
        "usb" if id < BLE_GENERATION_BIT => Some(id),
        "ble" if is_ble_generation(id) && id != BLE_GENERATION_BIT => {
            let serial = board.strip_prefix("p4-")?;
            (serial.len() == 12
                && boot.len() == 16
                && serial
                    .bytes()
                    .chain(boot.bytes())
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()))
            .then_some(id)
        }
        _ => None,
    }
}

fn permits_data(board: &str, configured: Option<&str>, allowed: bool) -> bool {
    allowed && !board.is_empty() && configured == Some(board)
}

pub(super) fn configured_ble_target(board: &str) -> bool {
    // A keyboard-only pairing is not opt-in to the BLE data channel.
    #[cfg(target_os = "macos")]
    let configured = crate::desktop_ble_target();
    #[cfg(not(target_os = "macos"))]
    let configured: Option<String> = None;
    permits_data(
        board,
        configured.as_deref(),
        crate::device_bindings::background_allowed(board),
    )
}

impl Route {
    pub(super) fn direct(link: crate::usb_serial::UsbConnectionStatus) -> Option<Self> {
        if !link.connected
            || link.runtime != "esp-p4"
            || link.board_wedged
            || link.board_device_id.is_empty()
            || link.boot_id.is_empty()
        {
            return None;
        }
        let generation = direct_generation(
            &link.transport,
            &link.connection_id,
            &link.board_device_id,
            &link.boot_id,
        )?;
        Some(Self {
            board: link.board_device_id,
            boot: link.boot_id,
            connection: Some(generation),
            pairing: 0,
        })
    }

    pub(super) fn is_ble(&self) -> bool {
        self.connection.is_some_and(is_ble_generation)
    }

    pub(super) fn available(&self, usb: &UsbSerialManager) -> bool {
        if !self.is_ble() {
            return true;
        }
        !usb.ble_bulk_active()
            && self
                .connection
                .is_some_and(|id| usb.verify_ble_board(&self.board, id).is_ok())
    }
}

pub(super) fn matches_card(
    route: &Route,
    lease: &Lease,
    binding: &P4SessionBinding,
    source: &str,
    payload: &Value,
    now: u64,
) -> bool {
    if !route.is_ble()
        || !route.same(lease)
        || lease.agent != source
        || lease.exact_voice
        || now
            .checked_sub(lease.observed_at)
            .is_none_or(|age| age >= 8000)
    {
        return false;
    }
    let display_id = lease.payload["sessionId"].as_str().unwrap_or_default();
    if !display_id.is_empty()
        && display_id != "auto"
        && payload["sessionId"].as_str().map(str::trim) != Some(display_id)
    {
        return false;
    }
    if !lease.exact_ble {
        return binding.board_device_id != route.board || binding.session_id.is_empty();
    }
    binding.board_device_id == route.board
        && binding.agent_id == source
        && !binding.session_id.is_empty()
        && display_id == binding.session_id
}

// Called only by the state/speech filter. Keep the injection path on the
// physical USB-only check, even if the same board is subsequently plugged in.
pub(crate) fn ble_display_allows(board: &str, source: &str, payload: &Value) -> Option<bool> {
    if crate::agent_session_feed::renderer_present() {
        return None;
    }
    let usb = background::manager()?;
    let link = usb.ble_status();
    if !link.connected {
        return None;
    }
    let Some(route) = Route::direct(link) else {
        return Some(false);
    };
    let agent = crate::normalize_agent_id(source).unwrap_or_default();
    if route.board != board
        || !route.available(usb)
        || !crate::device_bindings::background_allowed(board)
        || !background::checked_ble_owner(&route, &agent)
    {
        return Some(false);
    }
    if agent == "antigravity" {
        return Some(cardless_current(&route, false));
    }
    let Some(lease) = background::latest() else {
        return Some(false);
    };
    Some(crate::p4_session_binding().try_lock().is_ok_and(|binding| {
        matches_card(
            &route,
            &lease,
            &binding,
            &agent,
            payload,
            current_timestamp_ms(),
        )
    }))
}

fn matches_empty(
    route: &Route,
    binding: &P4SessionBinding,
    marker: Option<&crate::AntigravityEmptySnapshot>,
) -> bool {
    binding.board_device_id == route.board
        && binding.agent_id == "antigravity"
        && binding.generation != 0
        && binding.session_id.is_empty()
        && marker.is_some_and(|m| {
            m.board == route.board
                && m.boot == route.boot
                && Some(m.connection) == route.connection
                && m.binding_generation == binding.generation
        })
}

pub(super) fn cardless_current(route: &Route, present: bool) -> bool {
    if route.connection.is_some() {
        // The first empty clear belongs to the confirmed frontend transition.
        // Repeating it would erase the speech bubble. Never synthesize it.
        let Ok(binding) = crate::p4_session_binding().try_lock() else {
            return false;
        };
        return crate::antigravity_empty_snapshot()
            .try_lock()
            .is_ok_and(|marker| matches_empty(route, &binding, marker.as_ref()));
    }
    // An armed Wi-Fi PTT still needs its foreground selector, even when
    // there are no cards. Display-only snapshots cannot renew that grant.
    lan_cardless(
        route,
        present,
        crate::voice_engine::authorized(&route.board, &route.boot, "", "antigravity"),
        crate::lan_agent::voice_target(&route.board, &route.boot).as_ref(),
    )
}

fn lan_cardless(
    route: &Route,
    require_selector: bool,
    armed: bool,
    target: Option<&P4SessionBinding>,
) -> bool {
    !armed
        && match target {
            Some(t) => {
                t.board_device_id == route.board
                    && t.agent_id == "antigravity"
                    && t.session_id.is_empty()
            }
            None => !require_selector,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb_serial::{BleLinkBackend, UsbConnectionStatus};
    use serde_json::json;
    use std::{sync::Arc, time::Instant};

    const BOARD: &str = "p4-aabbccddeeff";
    const BOOT: &str = "1234567890abcdef";
    const GEN: u64 = BLE_GENERATION_BIT | 7;

    struct Link;
    impl BleLinkBackend for Link {
        fn status(&self) -> UsbConnectionStatus {
            UsbSerialManager::ble_status_from_hello(
                GEN,
                &json!({
                    "boardDeviceId": BOARD, "runtime": "esp-p4", "capabilities":{"debugBootId": BOOT}
                }),
            )
        }
        fn verify_current_board(&self, board: &str, generation: u64) -> Result<(), String> {
            if board == BOARD && generation == GEN {
                Ok(())
            } else {
                Err("stale".into())
            }
        }
        fn send_line_bound(&self, generation: u64, line: &str) -> Result<(), String> {
            let message: Value = serde_json::from_str(line).unwrap();
            assert_eq!(generation, GEN);
            assert_eq!(message["topic"], "diagnostics/query");
            assert_eq!(message["payload"]["followOnly"], true);
            Err("lost follow receipt".into())
        }
    }

    #[test]
    fn ble_link_requires_scoped_proof_and_yields_to_trusted_wifi() {
        let manager = UsbSerialManager::new();
        manager.set_ble_backend(Arc::new(Link));
        let mut route = Route::current(&manager).unwrap().unwrap();
        assert!(route.is_ble() && route.available(&manager));
        assert!(route.proof(&manager, "codex").is_none());
        route.connection = Some(GEN + 1);
        assert!(!route.available(&manager));
        route.connection = Some(GEN);
        let pairing = crate::lan_agent::component_events::pairing_revision();
        manager.observe_paired_wifi(pairing, Instant::now(), Some((BOARD, BOOT)));
        assert!(!route.available(&manager));
        let wifi = Route::current(&manager).unwrap().unwrap();
        assert_eq!(wifi.connection, None);
        let mut physical = Link.status();
        physical.transport = "usb".into();
        assert!(Route::direct(physical.clone()).is_none());
        physical.connection_id = "38".into();
        let wired = Route::direct(physical).unwrap();
        assert!(!wired.is_ble());
        assert_ne!(wired, route);
        assert_ne!(wired, wifi);
    }

    #[test]
    fn never_promote_an_unknown_or_malformed_link() {
        assert!(permits_data(BOARD, Some(BOARD), true));
        assert!(!permits_data(BOARD, Some(BOARD), false));
        assert!(!permits_data(BOARD, None, true));
        assert!(!permits_data(BOARD, Some("p4-other"), true));
        for id in [0, 7, BLE_GENERATION_BIT, u64::MAX] {
            assert_eq!(direct_generation("ble", &id.to_string(), BOARD, BOOT), None);
        }
        for (transport, id, board, boot) in [
            ("ble", GEN.to_string(), BOARD, ""),
            ("ble", GEN.to_string(), "other", BOOT),
            ("ble", format!("0{GEN}"), BOARD, BOOT),
            ("usb", GEN.to_string(), BOARD, BOOT),
            ("mqtt", "7".to_string(), BOARD, BOOT),
        ] {
            assert!(direct_generation(transport, &id, board, boot).is_none());
        }
    }

    #[test]
    fn source_only_confirmation_is_bound_to_the_empty_clear_and_generation() {
        let mut route = Route::direct(Link.status()).unwrap();
        let mut binding = P4SessionBinding {
            board_device_id: BOARD.into(),
            agent_id: "antigravity".into(),
            generation: 5,
            ..Default::default()
        };
        let marker = crate::AntigravityEmptySnapshot {
            board: BOARD.into(),
            boot: BOOT.into(),
            connection: GEN,
            binding_generation: 5,
        };
        assert!(matches_empty(&route, &binding, Some(&marker)));
        assert!(!matches_empty(&route, &binding, None));
        route.connection = Some(GEN + 1);
        assert!(!matches_empty(&route, &binding, Some(&marker)));
        route.connection = Some(GEN);
        binding.generation += 1;
        assert!(!matches_empty(&route, &binding, Some(&marker)));
        route.connection = None;
        assert!(lan_cardless(&route, true, false, Some(&binding)));
        assert!(!lan_cardless(&route, true, false, None));
        assert!(!lan_cardless(&route, false, true, Some(&binding)));
        binding.session_id = "unexpected".into();
        assert!(!lan_cardless(&route, false, false, Some(&binding)));
    }
}
