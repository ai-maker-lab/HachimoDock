//! Native owner of the local Agent Bus reads. A renderer subscription owns
//! only its ordered output channel, never the Agent selection or a device.
use crate::{bridge_capability, current_timestamp_ms, JSON_SAFE_INTEGER_MAX};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
    time::Duration,
};
use tauri::ipc::Channel;
use tokio::{
    sync::watch,
    time::{sleep, Instant},
};

pub(super) mod bridge_changes;

const SNAPSHOT_INTERVAL: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_millis(750);
const MAX_EVENTS: usize = 100;
static PRESENT: AtomicBool = AtomicBool::new(true);

// There is one native feed pump. A retained notification closes the gap
// between reading the lease and parking, without waking it on every card.
static LEASE_CHANGED: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(crate) fn lease_changed() {
    LEASE_CHANGED.notify_one();
}

pub(crate) fn renderer_present() -> bool {
    PRESENT.load(Ordering::Acquire)
}

pub(crate) fn renderer_ready() {
    if !PRESENT.swap(true, Ordering::AcqRel) {
        lease_changed();
    }
    crate::session_lease::renderer_ready();
}

#[derive(Clone)]
struct Subscriber {
    agent: String,
    id: String,
    channel: Channel<Value>,
}

fn subscription() -> &'static watch::Sender<Option<Subscriber>> {
    static SLOT: OnceLock<watch::Sender<Option<Subscriber>>> = OnceLock::new();
    SLOT.get_or_init(|| watch::channel(None).0)
}

fn valid_agent(agent: &str) -> bool {
    !agent.is_empty()
        && agent.len() <= 64
        && agent
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

#[tauri::command]
pub(crate) fn subscribe_agent_session_feed(
    window: tauri::WebviewWindow,
    agent_id: String,
    subscription_id: String,
    channel: Channel<Value>,
) -> Result<(), String> {
    if !renderer_present()
        || window.label() != "main"
        || !valid_agent(&agent_id)
        || subscription_id.is_empty()
        || subscription_id.len() > 80
    {
        return Err("invalid session subscription".into());
    }
    subscription().send_replace(Some(Subscriber {
        agent: agent_id,
        id: subscription_id,
        channel,
    }));
    Ok(())
}

#[tauri::command]
pub(crate) fn unsubscribe_agent_session_feed(
    window: tauri::WebviewWindow,
    subscription_id: String,
) {
    if window.label() == "main" {
        remove(&subscription_id);
    }
}

pub(super) fn renderer_gone() {
    PRESENT.store(false, Ordering::Release);
    subscription().send_replace(None);
    crate::session_lease::renderer_gone();
}

pub(super) fn can_release_renderer() -> bool {
    crate::session_lease::can_release_renderer()
}

fn remove(id: &str) {
    subscription().send_if_modified(|current| {
        if current.as_ref().is_some_and(|s| s.id == id) {
            *current = None;
            return true;
        }
        false
    });
}

fn publish(target: &Option<Subscriber>, kind: &str, data: &Value) {
    if let Some(s) = target {
        let frame = json!({"kind":kind, "agentId":s.agent, "observedAt":current_timestamp_ms(), "data":data});
        if s.channel.send(frame).is_err() {
            remove(&s.id);
        }
    }
}

// Snapshots and deltas are separate requests. Keep enough verified history
// for an independent display consumer to check that no transition was lost.
#[derive(Default)]
struct Feed {
    agent: String,
    stream: String,
    cursor: u64,
    floor: u64,
    history: VecDeque<Value>,
    // Bootstrap events share one cursor. Keep per-session source evidence
    // separately from the ordered delta log used to renew renderer leases.
    latest: HashMap<String, Value>,
    display_revision: u64,
    snapshot: Option<(Value, Instant)>,
    contact: Option<Instant>,
}

impl Feed {
    fn accepts(&self, data: &Value) -> bool {
        data["ok"] == true && data["agentId"] == self.agent
    }

    fn replace(&mut self, data: &Value) -> bool {
        if !self.accepts(data)
            || !data["sessions"]
                .as_array()
                .is_some_and(|rows| rows.len() <= 20)
            || (self.agent == "deepseek-harness" && data["ready"] != true)
        {
            return false;
        }
        self.snapshot = Some((data.clone(), Instant::now()));
        true
    }

    fn event_route(&self) -> String {
        let mut route = format!(
            "/agent/session-events?agentId={}&limit={MAX_EVENTS}",
            self.agent
        );
        if !self.stream.is_empty() {
            route.push_str(&format!(
                "&cursor={}&streamId={}&waitMs=2000",
                self.cursor, self.stream
            ));
        }
        route
    }

    fn advance(&mut self, data: &Value) -> Option<bool> {
        if !self.accepts(data) {
            return None;
        }
        let stream = data["streamId"].as_str()?;
        uuid::Uuid::parse_str(stream).ok()?;
        let end = data["cursor"]
            .as_u64()
            .filter(|v| *v <= JSON_SAFE_INTEGER_MAX)?;
        let reset = data["reset"].as_bool()? || (!self.stream.is_empty() && self.stream != stream);
        let bootstrap = reset || self.stream.is_empty();
        let events = data["events"].as_array()?;
        if !bootstrap && (events.len() > MAX_EVENTS || end < self.cursor) {
            return None;
        }
        let mut prev = self.cursor;
        for event in events {
            let seq = event["cursor"].as_u64()?;
            if seq > end
                || (!bootstrap && seq <= prev)
                || event["session"]["id"].as_str()?.trim().is_empty()
                || event.get("source").is_some_and(|src| src != &self.agent)
            {
                return None;
            }
            prev = seq;
        }
        if bootstrap {
            self.history.clear();
            self.latest.clear();
            self.floor = end;
            self.stream = stream.into();
            if reset {
                self.snapshot = None;
            }
        } else {
            for event in events {
                self.history.push_back(event.clone());
                if self.history.len() > MAX_EVENTS {
                    self.floor = self.history.pop_front()?["cursor"].as_u64()?;
                }
            }
        }
        for event in events {
            let id = event["session"]["id"].as_str()?;
            if self.latest.len() >= MAX_EVENTS && !self.latest.contains_key(id) {
                if let Some(oldest) = self
                    .latest
                    .iter()
                    .min_by_key(|(_, e)| e["updatedAt"].as_u64())
                    .map(|(id, _)| id.clone())
                {
                    self.latest.remove(&oldest);
                }
            }
            if event["source"] == self.agent
                && self.latest.get(id).is_none_or(|old| {
                    [
                        "state",
                        "name",
                        "displayTitle",
                        "displayContent",
                        "summary",
                        "sessionClosed",
                    ]
                    .iter()
                    .any(|key| old["session"][*key] != event["session"][*key])
                })
            {
                self.display_revision = self.display_revision.wrapping_add(1);
            }
            self.latest.insert(id.into(), event.clone());
        }
        self.cursor = end;
        self.contact = Some(Instant::now());
        Some(reset)
    }

    fn evidence(&self, agent: &str, stream: &str, cursor: u64) -> Option<(Value, Value)> {
        let (snapshot, at) = self.snapshot.as_ref()?;
        if self.agent != agent
            || self.stream != stream
            || stream.is_empty()
            || cursor < self.floor
            || cursor > self.cursor
            || self.contact? < *at
            || at.elapsed() > Duration::from_secs(7)
            || self.contact?.elapsed() > Duration::from_secs(3)
        {
            return None;
        }
        let events: Vec<_> = self
            .history
            .iter()
            .filter(|event| event["cursor"].as_u64().is_some_and(|seq| seq > cursor))
            .collect();
        Some((
            snapshot.clone(),
            json!({"ok":true,"agentId":agent,"streamId":stream,
            "reset":false,"cursor":self.cursor,"events":events}),
        ))
    }
}

pub(super) struct NativeSnapshot {
    pub stream: String,
    pub cursor: u64,
    pub rows: Vec<Value>,
    pub events: HashMap<String, Value>,
}

pub(super) fn native_snapshot(agent: &str) -> Option<NativeSnapshot> {
    let feed = shared().lock().ok()?;
    let (snapshot, at) = feed.snapshot.as_ref()?;
    if feed.agent != agent
        || feed.stream.is_empty()
        || snapshot["ready"] != true
        || feed.contact? < *at
        || at.elapsed() > Duration::from_secs(8)
        || feed.contact?.elapsed() > Duration::from_secs(4)
    {
        return None;
    }
    Some(NativeSnapshot {
        stream: feed.stream.clone(),
        cursor: feed.cursor,
        rows: snapshot["sessions"].as_array()?.clone(),
        events: feed.latest.clone(),
    })
}

fn shared() -> &'static Mutex<Feed> {
    static FEED: OnceLock<Mutex<Feed>> = OnceLock::new();
    FEED.get_or_init(|| Mutex::new(Feed::default()))
}

pub(super) fn evidence(agent: &str, stream: &str, cursor: u64) -> Option<(Value, Value)> {
    shared().lock().ok()?.evidence(agent, stream, cursor)
}

async fn request_after(delay: Duration, route: String) -> Option<Value> {
    sleep(delay).await;
    bridge_capability::request(route, None).await.ok()
}

async fn scan_after(delay: Duration, route: String, target: Option<Subscriber>) -> Option<Value> {
    sleep(delay).await;
    publish(&target, "scanning", &Value::Null);
    bridge_capability::request(route, None).await.ok()
}

// Observe accepted reads only. A snapshot cannot report a recovery while
// the independent delta stream is still failing. No cursor, session or text
// is retained by the observer.
#[derive(Default)]
struct FeedActivity {
    available: Option<bool>,
    delta_failed: bool,
    last_change: Option<Instant>,
    last_reset: Option<Instant>,
}

impl FeedActivity {
    fn snapshot(&mut self, accepted: bool) -> Option<&'static str> {
        let ready = accepted && !self.delta_failed;
        if self.available.replace(ready) == Some(ready) {
            return None;
        }
        Some(if ready { "feed_snapshot" } else { "feed_unavailable" })
    }

    fn delta(&mut self, reset: Option<bool>, changed: bool, now: Instant) -> Option<&'static str> {
        self.delta_failed = reset.is_none();
        let (last, event) = match reset {
            None => return self.snapshot(false),
            Some(true) => (&mut self.last_reset, "feed_reset"),
            Some(false) if changed => (&mut self.last_change, "feed_changed"),
            _ => return None,
        };
        if last.is_some_and(|t| now.saturating_duration_since(t) < SNAPSHOT_INTERVAL) {
            return None;
        }
        *last = Some(now);
        Some(event)
    }

    fn record(event: Option<&'static str>) {
        if let Some(event) = event {
            let outcome = match event {
                "feed_unavailable" => "warning",
                "feed_snapshot" => "ok",
                _ => "info",
            };
            crate::client_activity::native("agent", event, outcome);
        }
    }
}

async fn pump(
    agent: String,
    target: Option<Subscriber>,
    rx: &mut watch::Receiver<Option<Subscriber>>,
) {
    if target.is_some() {
        if let Some(resume) = crate::session_lease::resume(&agent) {
            publish(&target, "resume", &resume);
        }
    }
    let snapshot_route = format!("/agent/sessions?agentId={agent}&limit=20");
    let initial = {
        let mut feed = shared()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // A new UI needs a cold bootstrap. Unmounting it keeps the native
        // cursor and the history needed to prove a display-only update.
        if feed.agent != agent || target.is_some() {
            *feed = Feed {
                agent: agent.clone(),
                ..Default::default()
            };
        }
        feed.event_route()
    };
    let mut delta = Box::pin(request_after(Duration::ZERO, initial));
    let mut scan = Box::pin(scan_after(
        Duration::ZERO,
        snapshot_route.clone(),
        target.clone(),
    ));
    let mut recheck = Instant::now() + Duration::from_secs(4);
    let mut last_scan = Instant::now();
    let mut scanning_change = false;
    let mut pending_change = false;
    let mut activity = FeedActivity::default();
    loop {
        tokio::select! {
            _ = rx.changed() => return,
            _ = LEASE_CHANGED.notified(), if target.is_none() => {
                if crate::session_lease::agent().as_deref() != Some(agent.as_str()) { return; }
            },
            _ = tokio::time::sleep_until(recheck), if target.is_none() => {
                if crate::session_lease::agent().as_deref() != Some(agent.as_str()) { return; }
                recheck = Instant::now() + Duration::from_secs(4);
            },
            response = &mut delta => {
                let (accepted, route, changed) = {
                    let mut feed = shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let before = feed.display_revision;
                    let accepted = response.as_ref().and_then(|d| feed.advance(d));
                    (accepted, feed.event_route(), feed.display_revision != before)
                };
                FeedActivity::record(activity.delta(accepted, changed, Instant::now()));
                if let (Some(reset), Some(data)) = (accepted, response) {
                    publish(&target, "events", &data);
                    let background = target.is_none() && !renderer_present();
                    pending_change = background && (changed || (!reset && pending_change));
                    if pending_change && crate::session_lease::notify_change(&agent) {
                        pending_change=false;
                    }
                    if reset {
                        scanning_change=pending_change;
                        scan = Box::pin(scan_after(Duration::ZERO, snapshot_route.clone(), target.clone()));
                    } else if changed && pending_change && !scanning_change {
                        // Bursts share one corroborating scan. Never starve an
                        // in-flight read by replacing it on each new delta.
                        scanning_change=true;
                        let delay=Duration::from_millis(750).saturating_sub(last_scan.elapsed());
                        scan=Box::pin(scan_after(delay,snapshot_route.clone(),None));
                    }
                }
                let delay = if accepted.is_some() {Duration::from_millis(40)} else {RETRY};
                delta = Box::pin(request_after(delay, route));
            },
            response = &mut scan => {
                last_scan = Instant::now();
                let mut delay = RETRY;
                let mut available = false;
                if let Some(data) = response {
                    let route=shared().lock().ok().and_then(|mut feed|feed.replace(&data).then(||feed.event_route()));
                    if let Some(route)=route {
                        available = data["ready"] != false;
                        publish(&target, "snapshot", &data);
                        delay = SNAPSHOT_INTERVAL;
                        if scanning_change && pending_change && !renderer_present()
                            && data["ready"]==true && data["sessions"].as_array().is_some_and(|s|!s.is_empty()) {
                            // A post-scan cursor check closes the evidence
                            // window without waiting for another long poll.
                            delta=Box::pin(request_after(Duration::ZERO,route.trim_end_matches("&waitMs=2000").into()));
                        }
                    }
                }
                FeedActivity::record(activity.snapshot(available));
                scanning_change=false;
                scan = Box::pin(scan_after(delay, snapshot_route.clone(), target.clone()));
            },
        }
    }
}

async fn wait_for_idle_change<T>(rx: &mut watch::Receiver<T>, lease: &tokio::sync::Notify) {
    tokio::select! {
        _ = rx.changed() => {},
        _ = lease.notified() => {},
        _ = sleep(Duration::from_secs(30)) => {},
    }
}

pub(super) fn start() {
    bridge_changes::start();
    let mut rx = subscription().subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let target = rx.borrow_and_update().clone();
            let agent = target
                .as_ref()
                .map(|s| s.agent.clone())
                .or_else(crate::session_lease::agent);
            if let Some(agent) = agent.filter(|a| valid_agent(a)) {
                pump(agent, target, &mut rx).await;
            } else {
                if let Ok(mut feed) = shared().lock() {
                    *feed = Feed::default();
                }
                wait_for_idle_change(&mut rx, &LEASE_CHANGED).await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activity_records_one_outage_until_both_feed_reads_recover() {
        let mut a = FeedActivity::default();
        let now = Instant::now();
        assert_eq!(a.snapshot(true), Some("feed_snapshot"));
        assert_eq!(a.snapshot(true), None);
        assert_eq!(a.delta(None, false, now), Some("feed_unavailable"));
        assert_eq!(a.snapshot(true), None);
        assert_eq!(a.delta(None, false, now), None);
        assert_eq!(a.snapshot(false), None);
        assert_eq!(a.delta(Some(false), false, now), None);
        assert_eq!(a.snapshot(true), Some("feed_snapshot"));
        assert_eq!(a.snapshot(false), Some("feed_unavailable"));
        assert_eq!(a.snapshot(false), None);
        assert_eq!(a.snapshot(true), Some("feed_snapshot"));
    }

    #[test]
    fn activity_throttles_changes_and_resets_independently() {
        let mut a = FeedActivity::default();
        let now = Instant::now();
        assert_eq!(a.delta(Some(false), false, now), None);
        assert_eq!(a.delta(Some(false), true, now), Some("feed_changed"));
        assert_eq!(a.delta(Some(true), true, now), Some("feed_reset"));
        for i in 1..100 {
            assert_eq!(a.delta(Some(i % 2 == 0), true, now + Duration::from_millis(i)), None);
        }
        assert_eq!(a.delta(Some(false), true, now + SNAPSHOT_INTERVAL), Some("feed_changed"));
        assert_eq!(a.delta(Some(true), false, now + SNAPSHOT_INTERVAL), Some("feed_reset"));
    }

    #[tokio::test]
    async fn idle_feed_keeps_early_lease_notifications_and_reacts_to_subscribers() {
        let (tx, mut rx) = watch::channel(0);
        let lease = tokio::sync::Notify::new();
        for _ in 0..100 {
            lease.notify_one();
        }
        tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_idle_change(&mut rx, &lease),
        )
        .await
        .unwrap();
        assert!(tokio::time::timeout(
            Duration::from_millis(10),
            wait_for_idle_change(&mut rx, &lease)
        )
        .await
        .is_err());
        tx.send(1).unwrap();
        tokio::time::timeout(
            Duration::from_secs(1),
            wait_for_idle_change(&mut rx, &lease),
        )
        .await
        .unwrap();
        assert_eq!(*rx.borrow(), 1);
    }

    const STREAM: &str = "00000000-0000-4000-8000-000000000007";
    fn data(end: u64, events: Value) -> Value {
        json!({"ok":true,"agentId":"codex","streamId":STREAM,"cursor":end,"reset":false,"events":events})
    }
    fn event(seq: u64, id: &str) -> Value {
        json!({"source":"codex","cursor":seq,"session":{"id":id,"state":"working"}})
    }
    fn fixture() -> Feed {
        let mut feed = Feed {
            agent: "codex".into(),
            ..Default::default()
        };
        assert!(feed.replace(&json!({"ok":true,"agentId":"codex","ready":true,"sessions":[]})));
        assert!(!feed.event_route().contains("cursor="));
        assert_eq!(
            feed.advance(&data(3, json!([event(3, "a"), event(3, "b")]))),
            Some(false)
        );
        feed
    }

    #[test]
    fn bootstrap_and_cursor_pages_stay_ordered_and_scoped() {
        let mut feed = fixture();
        assert_eq!(feed.latest.len(), 2);
        assert!(feed.event_route().contains("cursor=3"));
        assert!(feed.event_route().contains("waitMs=2000"));
        assert_eq!(
            feed.advance(&data(7, json!([event(4, "a"), event(6, "b")]))),
            Some(false)
        );
        let (_, proof) = feed.evidence("codex", STREAM, 4).unwrap();
        assert_eq!(proof["events"], json!([event(6, "b")]));
        assert!(feed.evidence("codex", STREAM, 2).is_none());
        assert!(feed.evidence("claude-code", STREAM, 4).is_none());
        for bad in [
            data(6, json!([])),
            data(8, json!([event(7, "a")])),
            data(8, json!([event(9, "b")])),
            data(9, json!([event(9, "a"), event(8, "b")])),
        ] {
            assert!(feed.advance(&bad).is_none());
            assert_eq!(feed.cursor, 7);
        }
        let mut reset = data(1, json!([event(1, "c")]));
        reset["reset"] = json!(true);
        assert_eq!(feed.advance(&reset), Some(true));
        assert!(feed.evidence("codex", STREAM, 1).is_none());
        assert!(feed.history.is_empty());
        assert_eq!(feed.latest.len(), 1);
        assert!(feed.latest.contains_key("c"));
    }

    #[test]
    fn duplicate_progress_and_foreign_events_do_not_accelerate_the_device_worker() {
        let mut feed = fixture();
        let original = feed.display_revision;
        let mut duplicate = event(4, "a");
        duplicate["updatedAt"] = json!(1100);
        duplicate["session"]["statusUpdatedAt"] = json!(1100);
        assert_eq!(feed.advance(&data(4, json!([duplicate]))), Some(false));
        assert_eq!(feed.advance(&data(5, json!([]))), Some(false));
        let mut other = event(6, "a");
        other["source"] = json!("other");
        assert_eq!(feed.advance(&data(6, json!([other]))), None);
        assert_eq!(feed.display_revision, original);
        let mut changed = event(6, "a");
        changed["session"]["displayContent"] = json!("new progress");
        assert_eq!(feed.advance(&data(6, json!([changed]))), Some(false));
        assert_eq!(feed.display_revision, original + 1);
    }

    #[test]
    fn stream_restart_bounds_retained_history_and_requires_a_new_scan() {
        let mut feed = fixture();
        for n in 4..=108 {
            assert_eq!(feed.advance(&data(n, json!([event(n, "x")]))), Some(false));
        }
        assert_eq!(feed.history.len(), MAX_EVENTS);
        assert!(feed.evidence("codex", STREAM, 7).is_none());
        let mut other = data(0, json!([]));
        other["streamId"] = json!("00000000-0000-4000-8000-000000000008");
        assert_eq!(feed.advance(&other), Some(true));
        assert!(feed.snapshot.is_none());
        assert!(!feed.replace(&json!({"ok":true,"agentId":"unrelated","sessions":[]})));
        feed.agent = "deepseek-harness".into();
        assert!(!feed.replace(&json!({"ok":true,"agentId":feed.agent,"ready":false,"sessions":[]})));
        assert!(!valid_agent("codex&limit=200"));
        assert!(valid_agent("deepseek-harness"));
    }
}
