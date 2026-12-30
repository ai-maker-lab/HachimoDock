//! One short-lived joystick intent across WebView teardown and recreation.
//! The serial reader only records input. Switching the followed Agent remains
//! a single renderer transaction, including when the renderer is already live.
use crate::usb_serial::UsbSerialManager;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Mutex;
use tauri::Manager;

const LIFETIME_MS: u64 = 8_000;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Scope {
    board_device_id: String,
    boot_id: String,
    connection_id: String,
}

impl Scope {
    fn valid(&self) -> bool {
        let lower_hex = |s: &str, len| {
            s.len() == len
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        };
        self.board_device_id
            .strip_prefix("p4-")
            .is_some_and(|id| lower_hex(id, 12))
            && lower_hex(&self.boot_id, 16)
            && self.connection_id.parse::<u64>().is_ok_and(|id| {
                id > 0
                    && id.to_string() == self.connection_id
                    && id < crate::ble_transport::BLE_GENERATION_BIT
            })
    }

    fn current(&self, usb: &UsbSerialManager) -> bool {
        let status = usb.status();
        status.connected
            && !status.board_wedged
            && status.transport == "usb"
            && status.runtime == "esp-p4"
            && status.board_device_id == self.board_device_id
            && status.boot_id == self.boot_id
            && status.connection_id == self.connection_id
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Navigation {
    scope: Scope,
    origin: String,
    seq: u32,
    direction: i8,
    observed_at: u64,
    expires_at: u64,
}

impl Navigation {
    fn parse(payload: &Value, now: u64) -> Option<Self> {
        let native = &payload["_nativeUsbScope"];
        if payload["context"] != "main" || native["runtime"] != "esp-p4" {
            return None;
        }
        let direction = match payload["action"].as_str()? {
            "nav_left" => -1,
            "nav_right" => 1,
            _ => return None,
        };
        let seq = u32::try_from(payload["seq"].as_u64()?)
            .ok()
            .filter(|n| *n > 0)?;
        let scope: Scope = serde_json::from_value(native.clone()).ok()?;
        if !scope.valid()
            || payload["boardDeviceId"] != scope.board_device_id
            || payload["bootId"] != scope.boot_id
        {
            return None;
        }
        // A cardless main page may have an empty agent label. Only the native
        // session owner can supply the missing origin, never the WebView.
        let origin = match payload["agentId"].as_str()? {
            "" => crate::session_lease::agent().or_else(|| {
                let binding = crate::p4_session_binding().try_lock().ok()?;
                (binding.board_device_id == scope.board_device_id).then(|| binding.agent_id.clone())
            })?,
            id if id.len() <= 64 => id.to_owned(),
            _ => return None,
        };
        // Antigravity is a selectable P4 Agent with an opt-in monitor, so it
        // is absent from the default USB state sources. The persisted binding
        // (including pending/disabled checks) is required at take time for all.
        if !(crate::KNOWN_USB_STATE_SOURCES.contains(&origin.as_str()) || origin == "antigravity")
            || !crate::agent_available_on_host(&origin)
        {
            return None;
        }
        Some(Self {
            scope,
            origin,
            seq,
            direction,
            observed_at: now,
            expires_at: now.checked_add(LIFETIME_MS)?,
        })
    }

    fn fresh(&self, now: u64) -> bool {
        self.observed_at <= now && now < self.expires_at
    }
}

struct Inbox {
    cursor: Option<(Scope, u32)>,
    pending: Option<Navigation>,
}

impl Inbox {
    const fn new() -> Self {
        Self {
            cursor: None,
            pending: None,
        }
    }

    fn offer(&mut self, next: Navigation) -> bool {
        // The firmware's sequence counter belongs to the boot, even across a
        // serial reconnect. Rejected duplicates cannot extend the deadline.
        if self.cursor.as_ref().is_some_and(|(scope, seq)| {
            scope.board_device_id == next.scope.board_device_id
                && scope.boot_id == next.scope.boot_id
                && next.seq <= *seq
        }) {
            return false;
        }
        self.cursor = Some((next.scope.clone(), next.seq));
        if self
            .pending
            .as_ref()
            .is_some_and(|prior| prior.scope == next.scope && prior.fresh(next.observed_at))
        {
            return false;
        }
        self.pending = Some(next);
        true
    }

    fn leave_main(&mut self, payload: &Value) {
        let Some((scope, seq)) = &mut self.cursor else {
            return;
        };
        let Some(next) = payload["seq"].as_u64().and_then(|s| u32::try_from(s).ok()) else {
            return;
        };
        let native = &payload["_nativeUsbScope"];
        // Page actions do not always echo bootId, but the native reader
        // always stamps it. A different reader cannot cancel this intent.
        if next > *seq
            && native["runtime"] == "esp-p4"
            && native["boardDeviceId"] == scope.board_device_id
            && native["bootId"] == scope.boot_id
            && native["connectionId"] == scope.connection_id
            && payload["boardDeviceId"] == scope.board_device_id
            && payload
                .get("bootId")
                .is_none_or(|boot| *boot == scope.boot_id)
            && payload["context"]
                .as_str()
                .is_some_and(|page| !page.is_empty() && page != "main")
        {
            *seq = next;
            self.pending = None;
        }
    }

    fn pending(&mut self, now: u64) -> Option<&Navigation> {
        if !self.pending.as_ref()?.fresh(now) {
            self.pending = None;
        }
        self.pending.as_ref()
    }

    fn take(&mut self, scope: &Scope, seq: u32, now: u64) -> Option<Navigation> {
        // A late IPC must not drain a newer key or a new connection.
        let nav = self.pending(now)?;
        if nav.scope != *scope || nav.seq != seq {
            return None;
        }
        self.pending.take()
    }
}

static INBOX: Mutex<Inbox> = Mutex::new(Inbox::new());

// Destroyed can arrive just after the serial event observed a live renderer.
// The residency watcher must also see an outstanding handoff in that gap.
pub(crate) fn pending_input() -> bool {
    INBOX
        .lock()
        .is_ok_and(|mut inbox| inbox.pending(crate::current_timestamp_ms()).is_some())
}

pub(crate) fn observe(app: &tauri::AppHandle, payload: &Value) {
    if payload["context"] != "main" {
        if let Ok(mut inbox) = INBOX.lock() {
            inbox.leave_main(payload);
        }
        return;
    }
    let Some(nav) = Navigation::parse(payload, crate::current_timestamp_ms()) else {
        return;
    };
    let Some(usb) = app.try_state::<UsbSerialManager>() else {
        return;
    };
    if !nav.scope.current(&usb)
        || !crate::device_bindings::background_allowed(&nav.scope.board_device_id)
        || !usb.session_follow_target_is_current(
            &nav.scope.board_device_id,
            &nav.scope.connection_id,
            &nav.origin,
        )
    {
        return;
    }
    if INBOX.lock().is_ok_and(|mut inbox| inbox.offer(nav)) {
        crate::session_lease::require_renderer_for_input();
    }
}

#[tauri::command]
pub(crate) async fn take_usb_navigation(
    window: tauri::WebviewWindow,
    scope: Scope,
) -> Option<Navigation> {
    if window.label() != "main" || !scope.valid() {
        return None;
    }
    let usb = window.try_state::<UsbSerialManager>()?.inner().clone();
    let (seq, origin) = {
        let mut inbox = INBOX.lock().ok()?;
        let nav = inbox.pending(crate::current_timestamp_ms())?;
        if nav.scope != scope {
            return None;
        }
        (nav.seq, nav.origin.clone())
    };
    tauri::async_runtime::spawn_blocking(move || {
        let valid = scope.current(&usb)
            && crate::session_lease::bound_agent(&scope.board_device_id).as_ref() == Some(&origin)
            && usb
                .check_session_follow_target(
                    &scope.board_device_id,
                    &origin,
                    &scope.connection_id,
                    &scope.boot_id,
                )
                .is_ok();
        // Keep the key cancellable during disk/transport checks. A failed
        // check consumes only the same key, never a subsequent valid one.
        INBOX
            .lock()
            .ok()?
            .take(&scope, seq, crate::current_timestamp_ms())
            .filter(|_| valid)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn payload(seq: u32) -> Value {
        json!({
            "boardDeviceId":"p4-0123456789ab", "bootId":"0123456789abcdef",
            "action":"nav_right", "context":"main", "seq":seq, "agentId":"codex",
            "_nativeUsbScope":{
                "runtime":"esp-p4", "boardDeviceId":"p4-0123456789ab",
                "bootId":"0123456789abcdef", "connectionId":"9007199254740993"
            }
        })
    }

    #[test]
    fn admits_only_scoped_main_screen_navigation() {
        let row = payload(8);
        assert_eq!(Navigation::parse(&row, 42).unwrap().direction, 1);
        for (key, bad) in [
            ("seq", json!(0)),
            ("seq", json!(-1)),
            ("seq", json!(4294967296u64)),
            ("seq", json!("8")),
            ("context", json!("components")),
            ("action", json!("session_next")),
            ("agentId", json!("unknown")),
            ("agentId", json!("made-up-adapter")),
            ("agentId", json!("bad agent")),
            ("agentId", json!("codex&limit=2")),
            ("agentId", json!("Claude")),
            ("agentId", Value::Null),
            ("boardDeviceId", json!("other")),
            ("bootId", json!("old")),
            ("_nativeUsbScope", Value::Null),
        ] {
            let mut stale = row.clone();
            stale[key] = bad;
            assert!(
                Navigation::parse(&stale, 42).is_none(),
                "{key} = {}",
                stale[key]
            );
        }
        for value in [
            json!(1),
            json!("0"),
            json!("01"),
            json!("9223372036854775809"),
            json!("18446744073709551615"),
        ] {
            let mut stale = row.clone();
            stale["_nativeUsbScope"]["connectionId"] = value;
            assert!(Navigation::parse(&stale, 42).is_none());
        }
    }

    #[test]
    fn first_key_survives_once_and_duplicates_cannot_extend_or_replay_it() {
        let mut inbox = Inbox::new();
        let event = |seq, at| Navigation::parse(&payload(seq), at).unwrap();
        let scope = event(1, 1).scope;
        assert!(inbox.offer(event(8, 10)));
        assert!(!inbox.offer(event(9, 11)));
        assert_eq!(inbox.take(&scope, 8, 2500).unwrap().seq, 8);
        assert!(inbox.take(&scope, 8, 2501).is_none());
        assert!(!inbox.offer(event(9, 3000)));
        assert!(inbox.offer(event(10, 3000)));
        assert!(!inbox.offer(event(10, 6000)));
        assert!(inbox.take(&scope, 10, 3000 + LIFETIME_MS).is_none());
        assert!(inbox.offer(event(11, 12000)));
        assert!(inbox.take(&scope, 11, 11999).is_none());
        assert!(inbox.pending(12000).is_none());
    }

    #[test]
    fn leaving_main_cancels_only_a_matching_older_key() {
        let mut inbox = Inbox::new();
        let nav = Navigation::parse(&payload(8), 10).unwrap();
        let scope = nav.scope.clone();
        assert!(inbox.offer(nav));
        let mut leave = payload(9);
        leave["context"] = json!("components");
        leave.as_object_mut().unwrap().remove("bootId");
        let mut stale = leave.clone();
        stale["_nativeUsbScope"]["connectionId"] = json!("1");
        inbox.leave_main(&stale);
        assert!(inbox.pending(12).is_some());
        inbox.leave_main(&leave);
        assert!(inbox.pending(13).is_none());
        assert!(!inbox.offer(Navigation::parse(&payload(8), 14).unwrap()));
        assert!(inbox.offer(Navigation::parse(&payload(10), 15).unwrap()));
        assert!(inbox.take(&scope, 8, 16).is_none());
        assert!(inbox.take(&scope, 10, 16).is_some());
    }

    #[test]
    fn a_stale_reader_cannot_consume_a_new_generation() {
        let mut inbox = Inbox::new();
        let old = Navigation::parse(&payload(3), 10).unwrap();
        let old_scope = old.scope.clone();
        assert!(inbox.offer(old));
        let mut row = payload(4);
        row["action"] = json!("nav_left");
        row["_nativeUsbScope"]["connectionId"] = json!("9007199254740994");
        let new = Navigation::parse(&row, 11).unwrap();
        let new_scope = new.scope.clone();
        assert!(inbox.offer(new));
        assert!(inbox.take(&old_scope, 3, 12).is_none());
        assert_eq!(inbox.take(&new_scope, 4, 13).unwrap().direction, -1);
    }
}
