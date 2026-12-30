//! Rebuild display cards from the current read-only Agent snapshot and source
//! events. The device's display selection is not an authorization to inject.
use super::{
    active,
    background::{Route, MANUAL_MS},
    projection::{card_from, title},
    Lease, MAX_SOURCE_AGE_MS,
};
use crate::{agent_session_feed::NativeSnapshot, P4SessionBinding};
use serde_json::{json, Value};
use std::collections::HashSet;

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id != "auto"
        && id.len() <= 127
        && id.trim() == id
        && !id.chars().any(char::is_control)
}

fn agrees(event: &Value, row: &Value, agent: &str, cleared: u64, now: u64) -> bool {
    let session = &event["session"];
    let stamp = row["statusUpdatedAt"].as_u64().unwrap_or(0);
    event["source"] == agent
        && session["id"] == row["id"]
        && session["state"] == row["state"]
        && session["sessionClosed"] != true
        && row["sessionClosed"] != true
        && event["updatedAt"]
            .as_u64()
            .is_some_and(|ts| ts > cleared && ts <= stamp && stamp <= now)
        && session
            .get("epoch")
            .is_none_or(|epoch| epoch == &row["epoch"])
        && session
            .get("sourceSeq")
            .is_none_or(|seq| seq == &row["sourceSeq"])
}

// A newer session, even under the same Agent, requires a new renderer-owned
// voice decision. Two identical window titles also require an exact cwd.
fn exact_target(
    voice: &P4SessionBinding,
    rows: &[Value],
    route: &Route,
    agent: &str,
    chosen: &str,
) -> bool {
    if voice.agent_id != agent
        || voice.board_device_id != route.board
        || voice.session_id != chosen
        || !valid_id(chosen)
    {
        return false;
    }
    let Some(row) = rows.iter().find(|row| row["id"] == chosen) else {
        return false;
    };
    let Some(name) = title(row) else { return false };
    if row["sessionClosed"] == true
        || row["cwd"].as_str().unwrap_or("").trim() != voice.session_cwd
        || name != voice.session_title
    {
        return false;
    }
    let same_title = rows.iter().filter(|r| title(r).is_some_and(|v| v == name));
    same_title.clone().count() == 1
        || (!voice.session_cwd.is_empty()
            && same_title
                .filter(|r| r["cwd"].as_str().unwrap_or("").trim() == voice.session_cwd)
                .count()
                == 1)
}

pub(super) fn project(
    route: &Route,
    agent: &str,
    snapshot: &NativeSnapshot,
    prior: Option<&Lease>,
    exact: Option<&P4SessionBinding>,
    now: u64,
) -> Option<Lease> {
    // Antigravity has a single source bubble and no selectable card. Passing
    // it through the normal empty-queue write would erase that bubble.
    if agent == "antigravity" {
        return None;
    }
    let cleared = prior.map_or(0, |l| l.cleared_at);
    let selected = prior.map_or(0, |l| l.selected_at);
    let manual = selected != 0;
    let old_id = prior
        .and_then(|l| l.payload["sessionId"].as_str())
        .unwrap_or("auto");
    let old = prior
        .filter(|l| l.stream == snapshot.stream)
        .and_then(|l| l.payload["sessions"].as_array())
        .map_or(&[][..], Vec::as_slice);
    let elapsed = now.checked_sub(prior.map_or(now, |l| l.observed_at))?;
    if let Some(l) = prior {
        if l.stream == snapshot.stream && snapshot.cursor < l.cursor {
            return None;
        }
        if !route.same(l)
            || l.agent != agent
            || l.exact_voice != (exact.is_some() && !route.is_ble())
            || l.exact_ble != (exact.is_some() && route.is_ble())
            || (exact.is_some() || manual) && (l.stream != snapshot.stream || elapsed >= 8000)
        {
            return None;
        }
        if manual && (agent == "deepseek-harness" || now.checked_sub(selected)? >= MANUAL_MS) {
            return None;
        }
    } else if exact.is_some() {
        return None;
    }
    let mut seen = HashSet::new();
    let mut cards = Vec::<Value>::new();
    for row in &snapshot.rows {
        let id = row["id"].as_str()?;
        if !seen.insert(id) || row.get("agentId").is_some_and(|a| a != agent) {
            return None;
        }
        let previous = old.iter().find(|card| card["id"] == id);
        let stamp = row["statusUpdatedAt"].as_u64().unwrap_or(0);
        let event = snapshot.events.get(id);
        if event.is_some_and(|e| {
            active(&e["session"])
                && e["updatedAt"].as_u64().is_some_and(|at| at > cleared)
                && !agrees(e, row, agent, cleared, now)
        }) {
            return None;
        }
        if row["sessionClosed"] == true || stamp <= cleared {
            continue;
        }
        let running = active(row);
        // Never resurrect a historical completion on cold startup.
        if !running && previous.is_none() {
            continue;
        }
        let age = now.checked_sub(stamp)?;
        if running && age > MAX_SOURCE_AGE_MS {
            return None;
        }
        if !running && age >= hachimi_agent::cards::HOLD_MS {
            continue;
        }
        if !valid_id(id) {
            return None;
        }
        if !event.is_some_and(|e| agrees(e, row, agent, cleared, now)) {
            // A terminal already seen on screen may only continue its
            // original countdown. It must never be restarted by a scan.
            if running
                || previous.is_none_or(|card| card["state"] != row["state"])
                || event.is_some()
            {
                return None;
            }
        }
        let mut card = card_from(row, previous, elapsed, now)?;
        if !running && card["terminalRemainingMs"] == 0 {
            continue;
        }
        if route.connection.is_none() {
            card["agentId"] = json!(agent);
        }
        // Match the dashboard and P4. Text alone cannot identify a pending
        // user decision, and a completion must not hide a still-active card.
        hachimi_agent::cards::push_distinct(&mut cards, card, manual.then_some(old_id));
    }
    // An in-flight scan cannot silently drop a just-started card, or permit a
    // stale terminal to hide a newer active event omitted from that scan.
    if snapshot.events.values().any(|e| {
        active(&e["session"])
            && e["updatedAt"]
                .as_u64()
                .is_some_and(|at| at > cleared && at <= now && now - at <= MAX_SOURCE_AGE_MS)
            && !e["session"]["id"]
                .as_str()
                .is_some_and(|id| seen.contains(id))
    }) {
        return None;
    }
    // The dashboard keeps existing card order. New activity can displace
    // terminal cards when the device's eight slots are full.
    cards.sort_by_key(|card| {
        old.iter()
            .position(|prev| prev["id"] == card["id"])
            .unwrap_or(usize::MAX)
    });
    hachimi_agent::cards::limit(&mut cards, manual.then_some(old_id), active);
    let chosen = if manual {
        if !cards.iter().any(|c| c["id"] == old_id) {
            return None;
        }
        old_id
    } else if agent == "deepseek-harness" {
        "auto"
    } else if let Some(first) = cards.first() {
        first["id"].as_str()?
    } else if exact.is_some() {
        // Keep an existing cardless routing target only while it is still
        // the same most recent eligible conversation in the trusted scan.
        snapshot.rows.iter().find(|r| {
            r["sessionClosed"] != true
                && (cleared == 0
                    || r["statusUpdatedAt"]
                        .as_u64()
                        .or_else(|| r["lastModified"].as_u64())
                        .is_some_and(|at| at > cleared))
        })?["id"]
            .as_str()?
    } else {
        "auto"
    };
    if let Some(binding) = exact {
        if chosen != old_id
            || binding.auto_follow == manual
            || !exact_target(binding, &snapshot.rows, route, agent, chosen)
        {
            return None;
        }
    }
    let index = cards.iter().position(|c| c["id"] == chosen);
    let payload = json!({
        "agentId":agent,"sessionId":chosen,"title":index.map_or(json!(""),|i|cards[i]["title"].clone()),
        "index":index.map_or(0,|i|i+1),"count":cards.len(),"displayEnabled":!cards.is_empty(),
        "notice":"","activeSessionIds":cards.iter().filter(|c|active(c)).map(|c|&c["id"]).collect::<Vec<_>>(),
        "sessions":cards
    });
    Some(Lease {
        board: route.board.clone(),
        boot: route.boot.clone(),
        connection: route.connection,
        pairing: route.pairing,
        agent: agent.into(),
        stream: snapshot.stream.clone(),
        cursor: snapshot.cursor,
        observed_at: now,
        background_since: Some(now),
        cleared_at: cleared,
        selected_at: selected,
        exact_voice: exact.is_some() && !route.is_ble(),
        exact_ble: exact.is_some() && route.is_ble(),
        payload,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: u64 = 500_000;
    fn route() -> Route {
        Route {
            board: "p4-a".into(),
            boot: "one".into(),
            connection: Some(3),
            pairing: 0,
        }
    }
    fn snapshot() -> NativeSnapshot {
        let row = json!({"id":"a","name":"工作","state":"working","statusUpdatedAt":NOW-1000,"cwd":"dir"});
        NativeSnapshot {
            stream: "one".into(),
            cursor: 4,
            rows: vec![row.clone()],
            events: [(
                "a".into(),
                json!({"source":"codex","cursor":4,"session":row,"updatedAt":NOW-1000}),
            )]
            .into(),
        }
    }

    #[test]
    fn same_text_cards_match_the_dashboard_across_snapshot_replay() {
        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../test-fixtures/session-card-dedup.json"
        )).unwrap();
        for case in cases {
            let mut input = snapshot();
            let mut previous = None;
            for states in [json!(["waiting_user", "waiting_user"]), case["states"].clone(), case["states"].clone()] {
                input.rows.clear();
                for (i, id) in ["a", "b"].iter().enumerate() {
                    let stamp = NOW - i as u64 * 100;
                    let row = json!({"id":id, "name":"任务", "displayContent":"同文",
                        "state":states[i], "statusUpdatedAt":stamp});
                    input.events.insert((*id).into(), json!({"source":"codex", "cursor":4,
                        "session":row, "updatedAt":stamp}));
                    input.rows.push(row);
                }
                let lease = project(&route(), "codex", &input, previous.as_ref(), None, NOW).unwrap();
                if previous.is_some() {
                    let ids: Vec<_> = lease.payload["sessions"].as_array().unwrap()
                        .iter().map(|c| &c["id"]).collect();
                    assert_eq!(json!(ids), case["ids"], "{states}");
                }
                previous = Some(lease);
            }
        }
    }

    #[test]
    fn newer_lookalike_cannot_displace_manual_voice_session() {
        let r = route();
        let mut input = snapshot();
        let mut previous = project(&r, "codex", &input, None, None, NOW).unwrap();
        previous.selected_at = NOW;
        previous.exact_voice = true;
        let binding = P4SessionBinding {
            board_device_id: r.board.clone(),
            agent_id: "codex".into(),
            session_id: "a".into(),
            session_title: "工作".into(),
            session_cwd: "dir".into(),
            auto_follow: false,
            ..Default::default()
        };
        let newer = json!({"id":"b","name":"工作","state":"working",
            "statusUpdatedAt":NOW,"cwd":"other"});
        input.events.insert("b".into(), json!({"source":"codex","cursor":5,
            "session":newer,"updatedAt":NOW}));
        input.cursor = 5;
        input.rows.insert(0, newer);
        for _ in 0..2 {
            let lease = project(&r, "codex", &input, Some(&previous), Some(&binding), NOW + 100)
                .expect("manual voice target is still present");
            assert_eq!(lease.payload["sessionId"], "a");
            assert_eq!(lease.payload["count"], 1);
            assert_eq!(lease.payload["sessions"][0]["id"], "a");
            input.rows.reverse();
        }
        input.rows[0]["cwd"] = json!("dir");
        assert!(project(&r, "codex", &input, Some(&previous), Some(&binding), NOW + 100).is_none());
    }

    #[test]
    fn fallback_preserves_manual_target_when_two_prompts_resume_with_identical_text() {
        let mut lease = project(&route(), "codex", &snapshot(), None, None, NOW).unwrap();
        lease.selected_at = NOW;
        lease.payload["sessionId"] = json!("b");
        lease.payload["activeSessionIds"] = json!(["a", "b"]);
        lease.payload["sessions"] = json!([
            {"id":"a","title":"工作","state":"waiting_user"},
            {"id":"b","title":"工作","state":"waiting_user"}
        ]);
        let rows: Vec<_> = ["a", "b"].iter().map(|id| {
            json!({"id":id,"name":"工作","state":"working","statusUpdatedAt":NOW+8000})
        }).collect();
        let events: Vec<_> = rows.iter().map(|row| {
            json!({"session":row,"updatedAt":NOW+8000})
        }).collect();
        let next = lease.project(&rows, &events, NOW, 6, NOW + 9000).unwrap();
        assert_eq!(next.payload["activeSessionIds"], json!(["b"]));
        assert_eq!(next.payload["sessions"][0]["id"], "b");
        assert_eq!(next.payload["index"], 1);
    }

    #[test]
    fn cold_display_needs_live_event_and_snapshot_for_both_transports() {
        let mut r = route();
        let mut input = snapshot();
        let usb = project(&r, "codex", &input, None, None, NOW).unwrap();
        assert_eq!(usb.payload["activeSessionIds"], json!(["a"]));
        assert_eq!(usb.payload["sessionId"], "a");
        assert!(usb.payload.get("selectionSequence").is_none());
        assert!(usb.payload.get("sessionCwd").is_none());
        assert_eq!(usb.selected_at, 0);
        r.connection = None;
        let lan = project(&r, "codex", &input, None, None, NOW).unwrap();
        assert_eq!(lan.payload["sessions"][0]["agentId"], "codex");
        assert!(project(&r, "other", &input, None, None, NOW).is_none());
        assert!(project(&r, "codex", &input, None, None, NOW + MAX_SOURCE_AGE_MS).is_none());
        input.events.clear();
        assert!(project(&r, "codex", &input, None, None, NOW).is_none());
        input.rows[0]["state"] = json!("done");
        let idle = project(&r, "codex", &input, None, None, NOW).unwrap();
        assert_eq!(idle.payload["displayEnabled"], false);
    }

    #[test]
    fn ble_display_proof_cannot_migrate_to_a_voice_or_reconnected_route() {
        let mut r = route();
        let gen = crate::ble_transport::BLE_GENERATION_BIT | 4;
        r.connection = Some(gen);
        let input = snapshot();
        let binding = P4SessionBinding {
            board_device_id: r.board.clone(),
            agent_id: "codex".into(),
            session_id: "a".into(),
            session_title: "工作".into(),
            session_cwd: "dir".into(),
            auto_follow: true,
            ..Default::default()
        };
        let mut previous = project(&r, "codex", &input, None, None, NOW).unwrap();
        assert!(!previous.exact_voice && !previous.exact_ble);
        assert!(project(&r, "codex", &input, Some(&previous), Some(&binding), NOW).is_none());
        previous.exact_ble = true;
        let next = project(
            &r,
            "codex",
            &input,
            Some(&previous),
            Some(&binding),
            NOW + 1000,
        )
        .unwrap();
        assert!(next.exact_ble && !next.exact_voice);
        let allows = |source: &str, id: &str, at: u64| {
            super::super::display::matches_card(
                &r,
                &next,
                &binding,
                source,
                &json!({"sessionId": id}),
                at,
            )
        };
        assert!(allows("codex", "a", NOW + 2000));
        assert!(!allows("codex", "other", NOW + 2000));
        assert!(!allows("other", "a", NOW + 2000));
        assert!(!allows("codex", "a", NOW + 9000));
        assert!(project(&r, "codex", &input, Some(&next), None, NOW + 2000).is_none());
        for id in [Some(gen + 1), Some(3), None] {
            r.connection = id;
            assert!(
                project(&r, "codex", &input, Some(&next), Some(&binding), NOW + 2000).is_none()
            );
        }
        let empty = NativeSnapshot {
            rows: vec![],
            events: Default::default(),
            ..input
        };
        assert!(project(&r, "antigravity", &empty, None, None, NOW).is_none());
    }

    #[test]
    fn no_retarget_after_expiry_epoch_change_or_ambiguous_name() {
        let r = route();
        let mut input = snapshot();
        let mut previous = project(&r, "codex", &input, None, None, NOW).unwrap();
        let original = previous.clone();
        previous.exact_voice = true;
        let binding = P4SessionBinding {
            board_device_id: r.board.clone(),
            agent_id: "codex".into(),
            session_id: "a".into(),
            session_title: "工作".into(),
            session_cwd: "dir".into(),
            auto_follow: true,
            ..Default::default()
        };
        let accepts = |s: &NativeSnapshot, p: &Lease, now| {
            project(&r, "codex", s, Some(p), Some(&binding), now).is_some()
        };
        assert!(accepts(&input, &previous, NOW + 3000));
        assert!(!accepts(&input, &original, NOW));
        assert!(project(&r, "codex", &input, Some(&previous), None, NOW).is_none());
        assert!(!accepts(&input, &previous, NOW + 8000));
        assert!(project(&r, "codex", &input, None, Some(&binding), NOW).is_none());
        input.stream = "two".into();
        assert!(!accepts(&input, &previous, NOW));
        input.stream = "one".into();
        input.rows.push(json!({"id":"b","name":"工作","cwd":"dir"}));
        assert!(!accepts(&input, &previous, NOW));
        input.rows[1]["cwd"] = json!("other");
        assert!(accepts(&input, &previous, NOW));
        input.rows[0]["cwd"] = json!("renamed");
        assert!(!accepts(&input, &previous, NOW));
        previous.exact_voice = false;
        previous.selected_at = NOW - MANUAL_MS;
        assert!(project(&r, "codex", &input, Some(&previous), None, NOW).is_none());
    }

    #[test]
    fn dismissed_activity_stays_hidden_and_terminal_countdown_does_not_restart() {
        let r = route();
        let mut input = snapshot();
        let mut previous = project(&r, "codex", &input, None, None, NOW).unwrap();
        previous.cleared_at = NOW;
        let cleared = project(&r, "codex", &input, Some(&previous), None, NOW + 500).unwrap();
        assert_eq!(cleared.payload["count"], 0);
        input.rows[0]["statusUpdatedAt"] = json!(NOW + 600);
        input.events.get_mut("a").unwrap()["updatedAt"] = json!(NOW + 600);
        previous = project(&r, "codex", &input, Some(&cleared), None, NOW + 1000).unwrap();
        assert_eq!(previous.payload["count"], 1);
        let event = input.events.get_mut("a").unwrap();
        event["session"]["state"] = json!("done");
        event["updatedAt"] = json!(NOW + 1200);
        assert!(project(&r, "codex", &input, Some(&previous), None, NOW + 1400).is_none());
        input.rows[0]["statusUpdatedAt"] = json!(NOW + 1200);
        input.rows[0]["state"] = json!("done");
        let done = project(&r, "codex", &input, Some(&previous), None, NOW + 1500).unwrap();
        let refreshed = project(&r, "codex", &input, Some(&done), None, NOW + 2500).unwrap();
        assert_eq!(
            refreshed.payload["sessions"][0]["terminalRemainingMs"],
            58_700
        );
        assert_eq!(refreshed.payload["activeSessionIds"], json!([]));
    }
}
