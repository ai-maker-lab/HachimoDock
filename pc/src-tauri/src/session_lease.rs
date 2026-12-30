//! Preserve a suspended renderer's lease or own a verified display while the
//! renderer is absent. Never create a voice target or replay a control.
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
    pairing: u64,
    agent: String,
    stream: String,
    cursor: u64,
    observed_at: u64,
    background_since: Option<u64>,
    cleared_at: u64,
    selected_at: u64,
    // Only a renderer's exact target can establish this flag.
    exact_voice: bool,
    // BLE may select a card for display, but can never authorize audio.
    exact_ble: bool,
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
    background_display: bool,
    cleared_at: u64,
    selected_at: u64,
) {
    if !crate::agent_session_feed::renderer_present() {
        return;
    }
    if connection.is_some() {
        background::renderer_bound();
    }
    let Ok(mut slot) = LATEST.lock() else { return };
    let previous = slot.take();
    let Some(agent) = payload["agentId"]
        .as_str()
        .and_then(super::normalize_agent_id)
    else {
        return;
    };
    if board.is_empty()
        || boot.is_empty()
        || uuid::Uuid::parse_str(stream).is_err()
        || agent == "antigravity"
        || (!background_display
            && (payload["displayEnabled"] != true
                || !payload["activeSessionIds"]
                    .as_array()
                    .is_some_and(|ids| !ids.is_empty())))
    {
        return;
    }
    let now = current_timestamp_ms();
    let exact = payload["sessionId"]
        .as_str()
        .is_some_and(|id| !id.is_empty() && id != "auto");
    let ble = connection.is_some_and(crate::ble_transport::is_ble_generation);
    if previous.as_ref().is_none_or(|prior| prior.agent != agent) {
        crate::agent_session_feed::lease_changed();
    }
    *slot = Some(Arc::new(Lease {
        board: board.into(),
        boot: boot.into(),
        connection,
        pairing: if connection.is_none() {
            lan_agent::component_events::pairing_revision()
        } else {
            0
        },
        agent,
        stream: stream.into(),
        cursor,
        observed_at: now,
        background_since: background_display.then_some(now),
        cleared_at: cleared_at.min(now),
        selected_at: selected_at.min(now),
        exact_voice: exact && !ble,
        exact_ble: exact && ble,
        payload: payload.clone(),
    }));
}

pub(super) fn agent() -> Option<String> {
    if !crate::agent_session_feed::renderer_present() {
        return background::agent();
    }
    LATEST
        .lock()
        .ok()?
        .as_ref()
        .map(|lease| lease.agent.clone())
}

pub(super) fn invalidate() {
    if let Ok(mut latest) = LATEST.lock() {
        if latest.take().is_some() {
            crate::agent_session_feed::lease_changed();
        }
    }
    background::invalidate();
}

fn selected_profile(board: &str) -> Option<(String, String)> {
    if board.is_empty()
        || crate::is_preview_board_device_id(board)
        || !device_bindings::background_allowed(board)
    {
        return None;
    }
    let profile = crate::read_bridge_profile(&crate::get_bridge_profile_path().ok()?).ok()??;
    if profile.pending_follow.is_some() {
        return None;
    }
    // An empty selection is not consent to promote the first enabled adapter.
    let agent = crate::normalize_agent_id(&profile.selected_agent_id)?;
    let local = std::fs::read_to_string(
        crate::device_bindings_path()
            .ok()?
            .with_file_name(crate::DESKTOP_DEVICE_ID_FILE_NAME),
    )
    .ok()?;
    if local.trim().is_empty()
        || local.trim() != profile.desktop_device_id
        || !crate::agent_available_on_host(&agent)
    {
        return None;
    }
    Some((agent, profile.desktop_device_id))
}

pub(crate) fn bound_agent(board: &str) -> Option<String> {
    let (agent, desktop) = selected_profile(board)?;
    let bindings = crate::load_device_bindings_inner(&crate::device_bindings_path().ok()?).ok()?;
    let mut rows = bindings.iter().filter(|row| row.board_device_id == board);
    (rows.next()?.desktop_device_id == desktop && rows.next().is_none()).then_some(agent)
}

// The caller must independently verify the paired peer, boot and route.
// An authenticated Wi-Fi pairing need not have a USB binding row.
pub(crate) fn paired_agent(board: &str) -> Option<String> {
    selected_profile(board).map(|(agent, _)| agent)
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
            if seq <= cursor
                || seq > end
                || event["session"]["id"].as_str()?.is_empty()
                || event
                    .get("source")
                    .is_some_and(|value| value != &self.agent)
            {
                return None;
            }
            cursor = seq;
        }
        if let Some(since) = self.background_since {
            return self.project(snapshot["sessions"].as_array()?, deltas, since, end, now);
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

mod background;
mod display;
mod presentation;
mod projection;
pub(super) mod submission;
mod wake;
pub(crate) use background::{
    can_release_renderer, notify_change, renderer_gone, renderer_ready, require_renderer_for_input,
    resume, usb_input, usb_target_current,
};
pub(crate) use display::ble_display_allows;

fn refresh(usb: &UsbSerialManager) -> Option<()> {
    if !crate::agent_session_feed::renderer_present() {
        return None;
    }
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
    // A restoring WebView must provide its own fresh USB decision. Do not
    // silently renew an inherited target while its first snapshot is pending.
    if (lease.connection.is_some() && background::awaiting_usb_handoff())
        || resolve_usb_inject_agent_id() != lease.agent
        || usb.transfer_in_progress()
        || usb.is_capture_active()
    {
        return None;
    }
    let start = Instant::now();
    let ble = if lease
        .connection
        .is_some_and(crate::ble_transport::is_ble_generation)
    {
        let route = background::Route::current(usb).ok()??;
        if !route.same(&lease) || !route.available(usb) || route.selected()? != lease.agent {
            return None;
        }
        route.proof(usb, &lease.agent)?;
        Some(route)
    } else {
        None
    };
    let read = |route| tauri::async_runtime::block_on(bridge_capability::request(route, None)).ok();
    let (snapshot, events) =
        crate::agent_session_feed::evidence(&lease.agent, &lease.stream, lease.cursor).or_else(
            || {
                // An interrupted subscription, cold bootstrap or bounded-history gap
                // requires an independent read at the exact rendered checkpoint.
                let snapshot = read(format!("/agent/sessions?agentId={}&limit=20", lease.agent))?;
                let events = read(format!(
                    "/agent/session-events?agentId={}&cursor={}&streamId={}&limit=100",
                    lease.agent, lease.cursor, lease.stream
                ))?;
                Some((snapshot, events))
            },
        )?;
    let next = lease.refreshed(&snapshot, &events, current_timestamp_ms())?;
    let _session = p4_session_update_gate().try_lock().ok()?;
    if !crate::agent_session_feed::renderer_present()
        || start.elapsed() > Duration::from_secs(7)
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
    if let Some(route) = ble {
        if background::Route::current(usb).ok()?? != route
            || !route.available(usb)
            || route.selected()? != lease.agent
        {
            return None;
        }
    }
    match lease.connection {
        Some(generation) => {
            if background::awaiting_usb_handoff() || bound_agent(&lease.board)? != lease.agent {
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
        None if lease.pairing != lan_agent::component_events::pairing_revision()
            || paired_agent(&lease.board)? != lease.agent =>
        {
            return None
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
    crate::agent_session_feed::start();
    background::start(usb);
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
            pairing: 0,
            agent: "codex".into(),
            stream: "stream".into(),
            cursor: 7,
            observed_at: 100000,
            background_since: None,
            selected_at: 0,
            exact_voice: false,
            exact_ble: false,
            cleared_at: 0,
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

    #[test]
    fn background_updates_verified_cards_and_never_selects_another_session() {
        let (mut lease, mut snapshot, mut events) = fixture();
        lease.background_since = Some(100000);
        snapshot["sessions"] = json!([
            {"id":"a","state":"done","statusUpdatedAt":106000,"name":"上一个任务"},
            {"id":"c","state":"working","statusUpdatedAt":107000,"name":"新任务","displayContent":"处理中"},
            {"id":"history","state":"working","statusUpdatedAt":107000,"name":"只有快照"}
        ]);
        events["events"] = json!([
            {"cursor":8,"updatedAt":106000,"session":{"id":"a","state":"done"}},
            {"cursor":9,"updatedAt":107000,"session":{"id":"c","state":"working"}}
        ]);
        events["cursor"] = json!(9);
        let renewed = lease.refreshed(&snapshot, &events, 108000).unwrap();
        assert_eq!(renewed.payload["sessionId"], "a");
        assert_eq!(renewed.payload["activeSessionIds"], json!(["c"]));
        assert_eq!(renewed.payload["sessions"][0]["terminalRemainingMs"], 58000);
        assert_eq!(renewed.payload["sessions"][2]["content"], "处理中");
        assert_eq!(renewed.payload["notice"], "");
        assert!(renewed.payload.get("selectionSequence").is_none());
        let mut stale = snapshot.clone();
        stale["sessions"][0]["state"] = json!("working");
        assert!(lease.refreshed(&stale, &events, 108000).is_none());
        events["reset"] = json!(true);
        assert!(lease.refreshed(&snapshot, &events, 108000).is_none());
    }

    #[test]
    fn idle_display_requires_fresh_unambiguous_activity_and_clips_utf8() {
        let (mut lease, mut snapshot, mut events) = fixture();
        lease.background_since = Some(100000);
        lease.payload =
            json!({"agentId":"codex","sessionId":"auto","sessions":[],"activeSessionIds":[]});
        lease.connection = None;
        snapshot["sessions"][0]["name"] = json!("中".repeat(100));
        let idle = lease.refreshed(&snapshot, &events, 108000).unwrap();
        assert_eq!(idle.payload["displayEnabled"], false);
        events["events"] =
            json!([{"cursor":8,"updatedAt":106000,"session":{"id":"a","state":"working"}}]);
        let live = lease.refreshed(&snapshot, &events, 108000).unwrap();
        assert_eq!(live.payload["sessionId"], "auto");
        assert_eq!(live.payload["activeSessionIds"], json!(["a"]));
        assert_eq!(
            live.payload["sessions"][0]["title"].as_str().unwrap().len(),
            189
        );
        assert_eq!(live.payload["sessions"][0]["agentId"], "codex");
        snapshot["sessions"][0]["statusUpdatedAt"] = json!(105999);
        assert!(lease.refreshed(&snapshot, &events, 108000).is_none());
    }
}
