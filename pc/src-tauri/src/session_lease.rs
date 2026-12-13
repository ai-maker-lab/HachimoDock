//! Renew a rendered card queue when the WebView has stopped scheduling.
//! Only an unchanged, independently verified set of active cards is eligible.
//! This path cannot select another card, issue a voice lease or replay a notice.
use super::{
    bridge_capability, current_timestamp_ms, device_bindings, lan_agent, p4_session_update_gate,
    resolve_usb_inject_agent_id, usb_serial::UsbSerialManager,
};
use serde_json::{json, Value};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const FALLBACK_MS: u64 = 8_000;
const RETIRE_MS: u64 = 24_000; // Never revive activity after the device's 30s cutoff.
const MAX_SOURCE_AGE_MS: u64 = 15_000;

#[derive(Clone)]
struct Lease {
    board: String,
    boot: String,
    connection: Option<u64>,
    agent: String,
    stream: String,
    cursor: u64,
    observed_at: u64,
    payload: Value,
}

static LATEST: Mutex<Option<Arc<Lease>>> = Mutex::new(None);

pub(super) fn remember(
    board: &str,
    boot: &str,
    connection: Option<u64>,
    stream: &str,
    cursor: u64,
    payload: &Value,
) {
    let Ok(mut slot) = LATEST.lock() else { return };
    *slot = None;
    let Some(agent) = payload["agentId"]
        .as_str()
        .and_then(super::normalize_agent_id)
    else {
        return;
    };
    if board.is_empty()
        || boot.is_empty()
        || uuid::Uuid::parse_str(stream).is_err()
        || payload["displayEnabled"] != true
        || !payload["activeSessionIds"]
            .as_array()
            .is_some_and(|ids| !ids.is_empty())
    {
        return;
    }
    *slot = Some(Arc::new(Lease {
        board: board.into(),
        boot: boot.into(),
        connection,
        agent,
        stream: stream.into(),
        cursor,
        observed_at: current_timestamp_ms(),
        payload: payload.clone(),
    }));
}

pub(super) fn invalidate() {
    if let Ok(mut latest) = LATEST.lock() {
        *latest = None;
    }
}

fn active(row: &Value) -> bool {
    row["sessionClosed"] != true
        && matches!(
            row["state"].as_str(),
            Some("working" | "thinking" | "tool_running" | "speaking" | "waiting_user")
        )
}

impl Lease {
    fn age(&self, now: u64) -> Option<u64> {
        now.checked_sub(self.observed_at)
            .filter(|age| (FALLBACK_MS..RETIRE_MS).contains(age))
    }
    fn refreshed(&self, snapshot: &Value, events: &Value, now: u64) -> Option<Self> {
        let age = self.age(now)?;
        let end = events["cursor"].as_u64()?;
        let deltas = events["events"].as_array()?;
        if snapshot["ok"] != true
            || snapshot["ready"] != true
            || snapshot["agentId"] != self.agent
            || events["ok"] != true
            || events["agentId"] != self.agent
            || events["streamId"] != self.stream
            || events["reset"] != false
            || end < self.cursor
            || deltas.len() >= 100
        {
            return None;
        }
        let mut cursor = self.cursor;
        for event in deltas {
            let seq = event["cursor"].as_u64()?;
            if seq <= cursor || seq > end || event["session"]["id"].as_str()?.is_empty() {
                return None;
            }
            cursor = seq;
        }
        let mut next = self.clone();
        let ids = self.payload["activeSessionIds"].as_array()?;
        let rows = snapshot["sessions"].as_array()?;
        let mut active_ids = std::collections::HashSet::new();
        for card in next.payload["sessions"].as_array_mut()? {
            let id = card["id"].as_str()?;
            if !active(card) {
                if ids.iter().any(|v| v == id) {
                    return None;
                }
                let remaining = card["terminalRemainingMs"].as_u64()?.saturating_sub(age);
                card["terminalRemainingMs"] = json!(remaining);
                continue;
            }
            if !ids.iter().any(|v| v == id) {
                return None;
            }
            let mut matches = rows.iter().filter(|row| row["id"] == id);
            let row = matches.next()?;
            if matches.next().is_some() || !active(row) || row["state"] != card["state"] {
                return None;
            }
            let stamp = row["statusUpdatedAt"].as_u64()?;
            if now.checked_sub(stamp)? > MAX_SOURCE_AGE_MS {
                return None;
            }
            // No terminal/closed transition may be masked by a later stale snapshot.
            for event in deltas.iter().filter(|event| event["session"]["id"] == id) {
                if !active(&event["session"])
                    || event["session"]["state"] != card["state"]
                    || event["updatedAt"].as_u64()? > stamp
                {
                    return None;
                }
            }
            if !active_ids.insert(id.to_owned()) {
                return None;
            }
        }
        if active_ids.is_empty() || active_ids.len() != ids.len() {
            return None;
        }
        next.payload["notice"] = json!("");
        for key in [
            "selectionSequence",
            "desktopLocation",
            "desktopLocationError",
        ] {
            next.payload.as_object_mut()?.remove(key);
        }
        next.cursor = end;
        next.observed_at = now;
        Some(next)
    }
}

fn refresh(usb: &UsbSerialManager) -> Option<()> {
    let lease = {
        let mut slot = LATEST.lock().ok()?;
        let lease = slot.as_ref()?;
        match current_timestamp_ms().checked_sub(lease.observed_at) {
            Some(age) if age < FALLBACK_MS => return None,
            Some(age) if age < RETIRE_MS => lease.clone(),
            _ => {
                *slot = None;
                return None;
            }
        }
    };
    if resolve_usb_inject_agent_id() != lease.agent
        || usb.transfer_in_progress()
        || usb.is_capture_active()
    {
        return None;
    }
    let start = Instant::now();
    let read = |route| tauri::async_runtime::block_on(bridge_capability::request(route, None)).ok();
    let snapshot = read(format!("/agent/sessions?agentId={}&limit=20", lease.agent))?;
    let events = read(format!(
        "/agent/session-events?agentId={}&cursor={}&streamId={}&limit=100",
        lease.agent, lease.cursor, lease.stream
    ))?;
    let next = lease.refreshed(&snapshot, &events, current_timestamp_ms())?;
    let _session = p4_session_update_gate().try_lock().ok()?;
    if start.elapsed() > Duration::from_secs(7)
        || usb.transfer_in_progress()
        || usb.is_capture_active()
        || resolve_usb_inject_agent_id() != lease.agent
    {
        return None;
    }
    let current = || {
        LATEST
            .lock()
            .is_ok_and(|slot| slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, &lease)))
    };
    if !current() {
        return None;
    }
    match lease.connection {
        Some(generation) => {
            if !device_bindings::background_allowed(&lease.board) {
                return None;
            }
            let id = usb
                .check_session_follow_target(
                    &lease.board,
                    &lease.agent,
                    &generation.to_string(),
                    &lease.boot,
                )
                .ok()?;
            usb.send_session_current_for_connection(&lease.board, id, &next.payload)
                .ok()?;
        }
        None => lan_agent::refresh_display_lease(
            usb,
            &lease.board,
            &lease.boot,
            &lease.payload,
            &next.payload,
        )?,
    }
    let mut slot = LATEST.lock().ok()?;
    if slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, &lease)) {
        *slot = Some(Arc::new(next));
    }
    Some(())
}

pub(super) fn start(usb: UsbSerialManager) {
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(4));
        let _ = refresh(&usb);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Lease, Value, Value) {
        let card = json!({"id":"a","state":"working","transitionRevision":100});
        let lease = Lease {
            board: "p4".into(),
            boot: "boot".into(),
            connection: Some(1),
            agent: "codex".into(),
            stream: "stream".into(),
            cursor: 7,
            observed_at: 100000,
            payload: json!({
                "sessions":[card,{"id":"b","state":"done","terminalRemainingMs":60000}],
                "agentId":"codex","sessionId":"a","activeSessionIds":["a"],"notice":"previous",
                "selectionSequence":2,"desktopLocation":"located"}),
        };
        let snapshot = json!({"ok":true,"agentId":"codex","ready":true,"sessions":[{"id":"a","state":"working","statusUpdatedAt":106000}]});
        let events = json!({"ok":true,"agentId":"codex","streamId":"stream","reset":false,"cursor":8,"events":[]});
        (lease, snapshot, events)
    }
    #[test]
    fn paused_renderer_keeps_only_live_cards_for_forty_five_seconds() {
        let (mut lease, mut snapshot, events) = fixture();
        for step in 1..=5 {
            let now = 100000 + 9000 * step;
            snapshot["sessions"][0]["statusUpdatedAt"] = json!(now - 100);
            lease = lease.refreshed(&snapshot, &events, now).unwrap();
            assert_eq!(lease.payload["sessionId"], "a");
            assert_eq!(lease.payload["notice"], "");
            assert!(lease.payload.get("selectionSequence").is_none());
            assert_eq!(
                lease.payload["sessions"][1]["terminalRemainingMs"],
                60000 - 9000 * step
            );
        }
        assert!(lease.refreshed(&snapshot, &events, 165000).is_none());
        assert!(lease.refreshed(&snapshot, &events, 130000).is_none());
    }
    #[test]
    fn renderer_wins_and_stale_or_restarted_bridge_cannot_renew() {
        let (lease, mut snapshot, mut events) = fixture();
        assert!(lease.refreshed(&snapshot, &events, 104000).is_none());
        assert!(lease.refreshed(&snapshot, &events, 160000).is_none());
        assert!(lease.refreshed(&snapshot, &events, 108000).is_some());
        for (key, val) in [
            ("streamId", json!("new")),
            ("reset", json!(true)),
            ("cursor", json!(6)),
            (
                "events",
                json!([{"cursor":8,"session":{"id":"a","state":"done"},"updatedAt":106000}]),
            ),
        ] {
            let mut bad = events.clone();
            bad[key] = val;
            assert!(lease.refreshed(&snapshot, &bad, 108000).is_none());
        }
        events["events"] =
            json!([{"cursor":8,"session":{"id":"a","state":"working"},"updatedAt":106001}]);
        assert!(lease.refreshed(&snapshot, &events, 108000).is_none());
        events["events"] = json!([]);
        let mut duplicate = lease.clone();
        duplicate.payload["sessions"][1] = lease.payload["sessions"][0].clone();
        duplicate.payload["activeSessionIds"] = json!(["a", "b"]);
        assert!(duplicate.refreshed(&snapshot, &events, 108000).is_none());
        snapshot["sessions"][0]["sessionClosed"] = json!(true);
        assert!(lease.refreshed(&snapshot, &events, 108000).is_none());
    }
}
