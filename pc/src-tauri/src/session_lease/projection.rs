//! Display-only fallback for a suspended renderer. Never synthesize a voice
//! binding, selection, live Agent or completion from metadata alone.
use super::{active, Lease, MAX_SOURCE_AGE_MS};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

fn clipped(text: &str, limit: usize) -> String {
    let mut out = String::new();
    for c in text
        .trim()
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
    {
        if out.len() + c.len_utf8() > limit {
            break;
        }
        out.push(c);
    }
    out
}

pub(super) fn title(row: &Value) -> Option<String> {
    ["name", "displayTitle", "summary"]
        .into_iter()
        .filter_map(|field| row[field].as_str())
        .map(|s| clipped(s, 191))
        .find(|s| {
            !s.is_empty()
                && !s.starts_with("<recommended_plugins>")
                && !matches!(
                    s.as_str(),
                    "会话"
                        | "Claude 会话"
                        | "Codex 会话"
                        | "MiMoCode 会话"
                        | "WorkBuddy 会话"
                        | "OpenClaw 会话"
                )
        })
}

pub(super) fn card_from(row: &Value, prior: Option<&Value>, age: u64, now: u64) -> Option<Value> {
    let state = match row["state"].as_str()? {
        state if active(row) => state,
        "done" | "completed" | "complete" => "done",
        "reply_complete" => "reply_complete",
        "stopped" => "stopped",
        "error" | "failed" => "error",
        _ => return None,
    };
    let name = title(row).or_else(|| prior?["title"].as_str().map(|s| clipped(s, 191)))?;
    // Match formatDeviceSessionContent. The answer itself can equal the
    // title. Only a fallback summary is redundant in that case.
    let content = ["displayContent", "summary"]
        .into_iter()
        .find_map(|field| {
            let text = row[field].as_str()?.trim();
            (!text.is_empty()
                && (field != "summary" || text != name)
                && !text.starts_with("<recommended_plugins>"))
            .then(|| clipped(text, 383))
        })
        .unwrap_or_default();
    let stamp = row["statusUpdatedAt"].as_u64()?;
    let same = prior.is_some_and(|card| card["state"] == state);
    let last_revision = prior
        .and_then(|card| card["transitionRevision"].as_u64())
        .unwrap_or(0);
    let revision = if same {
        last_revision
    } else {
        last_revision.checked_add(1)?.max(stamp)
    }
    .max(row["transitionRevision"].as_u64().unwrap_or(0));
    let remaining = if active(row) {
        0
    } else {
        let remaining = if same { Some(prior?["terminalRemainingMs"].as_u64()?) } else { None };
        hachimi_agent::cards::terminal_remaining(now, stamp, remaining, age)
    };
    crate::validate_p4_session_transition_metadata(state, revision, remaining).ok()?;
    Some(
        json!({"id":row["id"],"title":name,"content":content,"state":state,
        "transitionRevision":revision,"terminalRemainingMs":remaining}),
    )
}

impl Lease {
    pub(super) fn project(
        &self,
        rows: &[Value],
        deltas: &[Value],
        since: u64,
        end: u64,
        now: u64,
    ) -> Option<Self> {
        let age = self.age(now)?;
        let prior = self.payload["sessions"].as_array()?;
        let active_ids = self.payload["activeSessionIds"].as_array()?;
        if prior.len() > 8
            || active_ids.len() != prior.iter().filter(|card| active(card)).count()
            || prior
                .iter()
                .any(|card| active(card) != active_ids.contains(&card["id"]))
        {
            return None;
        }
        let mut by_id = HashMap::new();
        for row in rows {
            let id = row["id"].as_str()?;
            if id.is_empty() || by_id.insert(id, row).is_some() {
                return None;
            }
        }
        // Do not advance the cursor past a transition an older snapshot
        // missed. A later scan can corroborate it, without replaying input.
        let mut last = HashMap::new();
        for event in deltas {
            let key = event["session"]["id"].as_str()?;
            last.insert(key, event);
        }
        for (&id, &event) in &last {
            if event["session"]["sessionClosed"] == true {
                if by_id.get(id).is_some_and(|row| active(row)) {
                    return None;
                }
                continue;
            }
            let Some(row) = by_id.get(id) else {
                if active(&event["session"]) || prior.iter().any(|card| card["id"] == id) {
                    return None;
                }
                continue;
            };
            let ts = event["updatedAt"].as_u64()?;
            if ts > row["statusUpdatedAt"].as_u64()?
                || ts > now
                || row["state"] != event["session"]["state"]
                || event["session"]["sourceSeq"].as_u64().is_some_and(|seq| {
                    row["sourceSeq"]
                        .as_u64()
                        .is_none_or(|snapshot| seq > snapshot)
                })
                || event["session"]
                    .get("epoch")
                    .is_some_and(|epoch| epoch != &row["epoch"])
            {
                return None;
            }
        }
        let pinned = self.payload["sessionId"].as_str();
        let mut cards = Vec::new();
        let mut seen = HashSet::new();
        for card in prior {
            let id = card["id"].as_str()?;
            if !seen.insert(id) {
                return None;
            }
            let row = by_id.get(id).copied();
            if row.is_some_and(|r| r["sessionClosed"] == true)
                || last
                    .get(id)
                    .is_some_and(|e| e["session"]["sessionClosed"] == true)
            {
                continue;
            }
            if !active(card) && !last.contains_key(id) {
                let remaining = card["terminalRemainingMs"].as_u64()?.saturating_sub(age);
                if remaining > 0 {
                    let mut old = card.clone();
                    old["terminalRemainingMs"] = json!(remaining);
                    hachimi_agent::cards::push_distinct(&mut cards, old, pinned);
                }
                continue;
            }
            let row = row?;
            if now.checked_sub(row["statusUpdatedAt"].as_u64()?)? > MAX_SOURCE_AGE_MS
                || (row["state"] != card["state"] && !last.contains_key(id))
            {
                return None;
            }
            let updated = card_from(row, Some(card), age, now)?;
            if active(&updated) || updated["terminalRemainingMs"] != 0 {
                hachimi_agent::cards::push_distinct(&mut cards, updated, pinned);
            }
        }
        for row in rows {
            let id = row["id"].as_str()?;
            if seen.contains(id)
                || id.len() > 127
                || id.trim() != id
                || id.chars().any(char::is_control)
                || !active(row)
                || last
                    .get(id)
                    .and_then(|e| e["updatedAt"].as_u64())
                    .is_none_or(|ts| ts <= since)
                || now.checked_sub(row["statusUpdatedAt"].as_u64()?)? > MAX_SOURCE_AGE_MS
            {
                continue;
            }
            if let Some(card) = card_from(row, None, age, now) {
                hachimi_agent::cards::push_distinct(&mut cards, card, pinned);
            }
        }
        hachimi_agent::cards::limit(&mut cards, pinned, active);
        let mut next = self.clone();
        let output = next.payload.as_object_mut()?;
        for key in [
            "selectionSequence",
            "desktopLocation",
            "desktopLocationError",
        ] {
            output.remove(key);
        }
        let selected = cards
            .iter()
            .position(|card| card["id"] == self.payload["sessionId"]);
        // Keep exact selection authority. Never substitute a new first card.
        output.insert("index".into(), json!(selected.map_or(0, |i| i + 1)));
        output.insert(
            "title".into(),
            selected.map_or(json!(""), |i| cards[i]["title"].clone()),
        );
        output.insert("count".into(), json!(cards.len()));
        output.insert("displayEnabled".into(), json!(!cards.is_empty()));
        output.insert("notice".into(), json!(""));
        output.insert(
            "activeSessionIds".into(),
            json!(cards
                .iter()
                .filter(|c| active(c))
                .map(|c| &c["id"])
                .collect::<Vec<_>>()),
        );
        if self.connection.is_none() {
            for card in &mut cards {
                card["agentId"] = json!(self.agent);
            }
        }
        output.insert("sessions".into(), Value::Array(cards));
        next.cursor = end;
        next.observed_at = now;
        Some(next)
    }
}

#[test]
fn explicit_reply_matching_title_replaces_progress_but_summary_does_not_duplicate_title() {
    let mut row = json!({"id":"mimo", "name":"你好", "state":"done", "statusUpdatedAt":2000,
        "displayContent":"你好", "summary":"你好"});
    let prior = json!({"state":"working","content":"正在读取资料","transitionRevision":1800});
    let card = card_from(&row, Some(&prior), 10, 2010).unwrap();
    assert_eq!(card["content"], "你好");
    row["displayContent"] = Value::Null;
    assert_eq!(
        card_from(&row, Some(&prior), 10, 2010).unwrap()["content"],
        ""
    );
}

#[test]
fn stop_uses_lifecycle_time_and_replay_cannot_extend_it() {
    let row = json!({"id":"a","name":"工作","state":"stopped",
        "statusUpdatedAt":110_000,"lastModified":150_000});
    let prior = json!({"id":"a","state":"working","transitionRevision":500});
    let stopped = card_from(&row, Some(&prior), 1_000, 151_000).unwrap();
    assert_eq!(stopped["terminalRemainingMs"], 19_000);
    let mut refreshed = row;
    refreshed["statusUpdatedAt"] = json!(152_000);
    let replay = card_from(&refreshed, Some(&stopped), 2_000, 153_000).unwrap();
    assert_eq!(replay["terminalRemainingMs"], 17_000);
}
