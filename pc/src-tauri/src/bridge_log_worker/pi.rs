//! Pi has no external hook. A private bridge reader projects only state,
//! opaque session identity and local-day counts, never prompts or tool data.
use super::{filename_ok, modified, plain, root, safe_relative, Cursor, Kind, Source, BUDGET};
use chrono::{DateTime, Local, NaiveDate};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

const RECENT_MS: u64 = 300_000;
const DONE_MS: u64 = 60_000;
const REFRESH_MS: u64 = 25_000;
const KEYS: [&str; 5] = [
    "totalTokens",
    "inputTokens",
    "outputTokens",
    "cachedInputTokens",
    "cacheCreationInputTokens",
];

fn directory(dir: &Path) -> bool {
    fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && plain(&m))
}

pub(crate) fn installed() -> bool {
    root(Kind::Pi).is_some_and(|dir| dir.parent().is_some_and(directory) && directory(&dir))
}

fn timestamp(ts: &Value) -> Option<u64> {
    ts.as_u64().or_else(|| {
        DateTime::parse_from_rfc3339(ts.as_str()?)
            .ok()?
            .timestamp_millis()
            .try_into()
            .ok()
    })
}

fn tokens(raw: &Value) -> Option<Value> {
    if !raw.is_object() {
        return None;
    }
    let mut usage = json!({});
    let mut sum = 0;
    for (key, name) in ["input", "output", "cacheRead", "cacheWrite"]
        .iter()
        .zip(&KEYS[1..])
    {
        let value = match raw.get(*key) {
            None => 0,
            Some(v) => v.as_u64().filter(|n| *n <= crate::JSON_SAFE_INTEGER_MAX)?,
        };
        usage[*name] = json!(value);
        sum += value;
    }
    let total = match raw.get("totalTokens") {
        Some(value) => value.as_u64()?,
        None => sum,
    };
    if total > crate::JSON_SAFE_INTEGER_MAX {
        return None;
    }
    usage["totalTokens"] = json!(total);
    Some(usage)
}

pub(super) fn project(record: &Value) -> Option<Value> {
    let msg = &record["message"];
    let (state, event, usage) = match record["type"].as_str()? {
        "session" => {
            let id = record["id"].as_str()?.trim();
            if id.is_empty() || id.len() > 256 {
                return None;
            }
            let opaque = format!("{:x}", Sha256::digest(id.as_bytes()));
            return Some(json!({"id":format!("pi-{}", &opaque[..24])}));
        }
        "compaction" => ("working", "pi_compaction", tokens(&record["usage"])),
        "message" => match msg["role"].as_str()? {
            "user" => ("working", "pi_user", None),
            // Failed tools may be retried. Only an assistant error ends a task.
            "toolResult" if msg["isError"] == true => ("working", "pi_tool_failed", None),
            "toolResult" => ("working", "pi_tool_result", None),
            "assistant" => {
                let (state, event) = match msg["stopReason"].as_str() {
                    Some("aborted") => ("idle", "pi_aborted"),
                    Some("error") => ("error", "pi_error"),
                    Some("toolUse") => ("working", "pi_tool_call"),
                    Some("stop" | "length") => ("done", "pi_done"),
                    _ if msg["errorMessage"].as_str().is_some_and(|s| !s.is_empty()) => {
                        ("error", "pi_error")
                    }
                    _ => ("speaking", "pi_reply"),
                };
                (state, event, tokens(&msg["usage"]))
            }
            _ => return None,
        },
        _ => return None,
    };
    let at = timestamp(&msg["timestamp"]).or_else(|| timestamp(&record["timestamp"]))?;
    Some(json!({"at":at, "state":state, "event":event, "usage":usage}))
}

#[derive(Default)]
struct Session {
    cursor: Cursor,
    id: String,
    totals: [u64; 5],
    latest: Option<Value>,
}

impl Session {
    fn record(&mut self, row: Value, day: NaiveDate, now: u64) {
        if let Some(id) = row["id"].as_str() {
            self.id = id.to_owned();
            return;
        }
        if self.id.is_empty() {
            return;
        }
        let Some(at) = row["at"]
            .as_u64()
            .filter(|&n| n <= now.saturating_add(60_000))
        else {
            return;
        };
        if row["usage"].is_object()
            && DateTime::from_timestamp_millis(at as i64)
                .is_some_and(|t| t.with_timezone(&Local).date_naive() == day)
        {
            for (sum, key) in self.totals.iter_mut().zip(KEYS) {
                *sum = sum.saturating_add(row["usage"][key].as_u64().unwrap_or_default());
            }
        }
        if now.saturating_sub(at) <= RECENT_MS {
            self.latest = Some(row);
        }
    }
}

pub(super) struct Monitor {
    files: Source,
    sessions: HashMap<PathBuf, Session>,
    pending: VecDeque<PathBuf>,
    date: NaiveDate,
    last: Option<(Value, u64)>,
    baseline: bool,
}

pub(super) fn handle(slot: &mut Option<Monitor>, request: &Value) -> Option<Value> {
    let op = request["op"].as_str()?;
    if op == "stop" {
        *slot = None;
        return Some(json!({"rows":[],"more":false}));
    }
    let now = Local::now();
    if op == "start" {
        *slot = Some(Monitor::new(root(Kind::Pi)?, now.date_naive()));
    }
    let monitor = slot.as_mut()?;
    match op {
        "start" | "poll" if monitor.pending.is_empty() => {
            monitor.plan(request, &now)?;
        }
        "more" => {}
        _ => return None,
    }
    monitor.page(&now)
}

impl Monitor {
    pub(super) fn new(dir: PathBuf, date: NaiveDate) -> Self {
        Self {
            files: Source::new(dir, Kind::Pi),
            sessions: HashMap::new(),
            pending: VecDeque::new(),
            date,
            last: None,
            baseline: true,
        }
    }

    fn available(&self) -> bool {
        self.files.root.parent().is_some_and(directory) && directory(&self.files.root)
    }

    fn plan(&mut self, request: &Value, now: &DateTime<Local>) -> Option<()> {
        let date = now.date_naive();
        if self.date != date {
            self.sessions.clear();
            self.date = date;
            self.baseline = true;
        }
        if !self.available() {
            self.sessions.clear();
            return Some(());
        }
        let mut files = HashSet::new();
        if self.baseline || request["full"] == true {
            self.files.list(Path::new(""), true, &mut files)?;
            self.sessions.retain(|path, _| files.contains(path));
        } else {
            for entry in request["dirty"].as_array().into_iter().flatten().take(128) {
                let rel = PathBuf::from(entry.as_str()?);
                if safe_relative(&rel) && filename_ok(Kind::Pi, &rel) {
                    files.insert(rel);
                }
            }
        }
        self.pending.extend(files);
        Some(())
    }

    // Yield to Codex/Claude and other readers between bounded pages.
    fn page(&mut self, now: &DateTime<Local>) -> Option<Value> {
        let ms = now.timestamp_millis() as u64;
        // The root can itself be replaced between two pages.
        if !self.pending.is_empty() && !self.available() {
            self.pending.clear();
            self.sessions.clear();
        }
        let mut budget = BUDGET;
        for _ in 0..128 {
            let Some(rel) = self.pending.pop_front() else {
                break;
            };
            let candidate = self.files.checked(&rel).and_then(|p| {
                let m = fs::symlink_metadata(&p).ok()?;
                if !m.is_file() || !plain(&m) {
                    return None;
                }
                let changed = modified(&m);
                if ms.saturating_sub(changed) > RECENT_MS
                    && DateTime::from_timestamp_millis(changed as i64)
                        .is_none_or(|v| v.with_timezone(&Local).date_naive() != self.date)
                {
                    return None;
                }
                Some((p, m))
            });
            let Some((path, meta)) = candidate else {
                self.sessions.remove(&rel);
                continue;
            };
            let session = self.sessions.entry(rel.clone()).or_default();
            let start = session.cursor.offset;
            let Ok(Some(batch)) = session.cursor.scan(&path, Kind::Pi, budget, &meta) else {
                continue;
            };
            if batch.reset {
                *session = Session {
                    cursor: std::mem::take(&mut session.cursor),
                    ..Session::default()
                };
            }
            let consumed =
                session
                    .cursor
                    .offset
                    .saturating_sub(if batch.reset { 0 } else { start });
            for (_, row) in batch.records {
                session.record(row, self.date, ms);
            }
            if session.cursor.offset < meta.len() {
                self.pending.push_back(rel);
            }
            budget = budget.saturating_sub(consumed);
            if budget == 0 {
                break;
            }
        }
        if !self.pending.is_empty() {
            return Some(json!({"rows":[],"more":true}));
        }
        if self.date != now.date_naive() {
            self.plan(&json!({"full":true}), now)?;
            return Some(json!({"rows":[],"more":true}));
        }
        Some(self.snapshot(ms))
    }

    fn snapshot(&mut self, ms: u64) -> Value {
        let mut totals = [0_u64; 5];
        // A copied/rotated session file must not double the day's count.
        let mut unique = HashMap::new();
        for session in self.sessions.values().filter(|s| !s.id.is_empty()) {
            let previous = unique.entry(&session.id).or_insert(session);
            if session.totals[0] > previous.totals[0] {
                *previous = session;
            }
        }
        for session in unique.values() {
            for (sum, value) in totals.iter_mut().zip(session.totals) {
                *sum = sum.saturating_add(value);
            }
        }
        let mut usage = json!({});
        if totals.iter().all(|n| *n <= crate::JSON_SAFE_INTEGER_MAX) {
            for (key, value) in KEYS.iter().zip(totals) {
                usage[*key] = json!(value);
            }
        }
        let mut rows = Vec::new();
        let latest = self
            .sessions
            .values()
            .filter_map(|s| {
                let row = s.latest.as_ref()?;
                Some((row["at"].as_u64()?, &s.id, row))
            })
            .max_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        if let Some((at, id, row)) = latest.filter(|(at, _, row)| {
            let ttl = if matches!(row["state"].as_str(), Some("working" | "speaking")) {
                RECENT_MS
            } else {
                DONE_MS
            };
            ms.saturating_sub(*at) < ttl
        }) {
            // Pi follows just the newest session. Retire the previous one so
            // the session bus cannot keep showing a superseded working card.
            if let Some((prev, _)) = &self.last {
                if prev["session_id"] != id.as_str() && prev["state"] != "idle" {
                    rows.push(
                        json!({"session_id":prev["session_id"],"state":"idle","event":"pi_idle"}),
                    );
                }
            }
            let next = json!({"session_id":id, "state":row["state"], "event":row["event"],"at":at});
            if self.last.as_ref().is_none_or(|(prev, sent)| {
                next != *prev
                    || (matches!(row["state"].as_str(), Some("working" | "speaking"))
                        && ms.saturating_sub(*sent) >= REFRESH_MS)
            }) {
                rows.push(next.clone());
                self.last = Some((next, ms));
            }
        } else if let Some((prev, _)) = self.last.take().filter(|(prev, _)| prev["state"] != "idle")
        {
            rows.push(json!({"session_id":prev["session_id"],"state":"idle","event":"pi_idle"}));
        }
        json!({"rows":rows,"usage":usage,"baseline":std::mem::take(&mut self.baseline),"more":false})
    }
}
