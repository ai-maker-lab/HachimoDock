//! Quota broker for followed desktop clients. One active request per followed Agent.
//! The Windows build does not compile a quota browser or a login command.
mod api;
mod billing;
mod claude;
mod cli_providers;
mod codex;
mod commands;
#[cfg(target_os = "macos")]
mod desktop_macos;
#[cfg(any(windows, test))]
mod desktop_windows;
#[cfg(any(target_os = "macos", windows, test))]
mod minimax;
mod native;
pub(crate) use native::run as start_background;
mod sources;
#[cfg(not(windows))]
mod web;
#[cfg(any(target_os = "macos", windows))]
mod workbuddy;

use commands::{resolve_cli, run_cli};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(crate) use claude::status_line;

fn unavailable(source: &str, detail: &str) -> Value {
    json!({"status":"unavailable","source":source,"detail":detail,"windows":[]})
}

// These reads can finish during a tab change, but only a visible dashboard
// snapshot starts a new one. They are not part of the desktop heartbeat.
fn dashboard_cli(id: &str) -> bool {
    matches!(id, "codex" | "antigravity" | "openclaw")
}

// Metadata only. A changed local profile invalidates the previous observation.
// An unknown profile may finish its query but cannot carry readings across a pause.
fn cli_revision(id: &str, home: &std::path::Path) -> Option<String> {
    let path = match id {
        "antigravity" => ".gemini/antigravity-cli/jetski_state.pbtxt",
        "openclaw" => ".openclaw/agents/main/agent/auth-profiles.json",
        _ => return None,
    };
    let meta = home.join(path).symlink_metadata().ok()?;
    (meta.is_file() && meta.len() > 0).then(|| format!("cli:{id}:{}", codex::file_stamp(&meta)))
}

fn cli_key(id: &str) -> String {
    let custom = id == "openclaw"
        && [
            "OPENCLAW_STATE_DIR",
            "OPENCLAW_HOME",
            "OPENCLAW_CONFIG_PATH",
        ]
        .iter()
        .any(|name| std::env::var_os(name).is_some());
    if !custom {
        if let Some(key) = crate::get_home_dir()
            .ok()
            .and_then(|home| cli_revision(id, &home))
        {
            return key;
        }
    }
    "cli".into()
}

fn read(_app: &tauri::AppHandle, id: &str, source: &str) -> Value {
    match (id, source) {
        _ if native::handles(id, source) => native::read(id),
        ("codex", "native") => codex::read(),
        (_, "api") => api::read(id),
        (_, "cli") => cli_providers::read(id),
        #[cfg(not(windows))]
        ("workbuddy" | "doubao-work", "official") => web::read(_app, id),
        _ => unavailable("", "未配置额度来源"),
    }
}

// The cache entry already separates accounts and sources. Compare only
// final result classes; never journal an account, balance or provider body.
fn refresh_change(previous: &Value, result: &Value) -> Option<&'static str> {
    fn outcome(row: &Value) -> Option<&'static str> {
        match row["status"].as_str() {
            Some("ok" | "balance") => Some("ok"),
            Some("stale") => Some("warning"),
            Some("unlinked") => Some("cancelled"),
            Some("pending") => None,
            _ => Some("error"),
        }
    }
    outcome(result).filter(|&current| Some(current) != outcome(previous))
}

struct Entry {
    key: String,
    value: Value,
    fresh_until: Instant,
    running: Option<Arc<()>>,
    failures: u8,
    discard_on_finish: bool,
    interactive: bool,
    revision: native::Revision,
    refresh_after: Instant,
    manual_after: Instant,
}
impl Entry {
    fn new(key: String) -> Self {
        Self {
            key,
            value: json!({"status":"pending","windows":[]}),
            fresh_until: Instant::now(),
            running: None,
            failures: 0,
            discard_on_finish: false,
            interactive: false,
            revision: native::Revision::default(),
            refresh_after: Instant::now(),
            manual_after: Instant::now(),
        }
    }
    fn due(&self, now: u64) -> bool {
        self.running.is_none()
            && (Instant::now() >= self.fresh_until
                || self.value["windows"].as_array().is_some_and(|ws| {
                    ws.iter()
                        .any(|w| w["resetsAt"].as_u64().is_some_and(|t| t <= now))
                }))
    }
    fn begin_if_due(&mut self, key: String, now: u64) -> Option<Arc<()>> {
        if self.key != key {
            if self.running.is_some() && self.key.starts_with("cli") && key.starts_with("cli") {
                // Keep the slot occupied until the old process exits, but
                // never publish its result under a different profile.
                self.discard_on_finish = true;
                return None;
            }
            *self = Self::new(key);
        }
        if !self.due(now) {
            return None;
        }
        let ticket = Arc::new(());
        self.running = Some(ticket.clone());
        Some(ticket)
    }

    // Re-entering the page never discards a valid result. Explicit refresh
    // can replace one, but neither path can interrupt an in-flight read or
    // shorten a provider's rate limit.
    fn request_refresh(&mut self, manual: bool) {
        let now = Instant::now();
        let threshold = if manual {
            self.manual_after
        } else {
            self.refresh_after
        };
        if self.running.is_none()
            && !self.interactive
            && now >= threshold
            && (manual || self.failures > 0)
        {
            self.fresh_until = now;
            // A click just after an automatic read must work. Throttle only
            // successive clicks, independently of route changes.
            if manual {
                self.manual_after = now + Duration::from_secs(2);
            }
        }
    }

    fn row(&self, id: &str) -> Value {
        if self.running.is_some() {
            // Only Codex has a login-aware cache key. The UI independently
            // drops reset windows and labels the previous observation.
            if id == "codex"
                && self.value["status"] == "ok"
                && self.fresh_until.elapsed() < Duration::from_secs(20)
            {
                let mut old = self.value.clone();
                old["refreshing"] = json!(true);
                return old;
            }
            return json!({"status":"pending","windows":[],"connecting":self.interactive});
        }
        let mut row = self.value.clone();
        if row["status"] == "unavailable" && row["waitingForClient"] != true {
            let delay = self.fresh_until.saturating_duration_since(Instant::now());
            row["retryAfterMs"] = json!(delay.as_millis() as u64);
        }
        row
    }

    fn finish_dashboard(&mut self, id: &str, source: &str, value: Value, now: u64) {
        if self.discard_on_finish {
            *self = Self::new(self.key.clone());
            return;
        }
        let network = source == "api" && value["detail"] == api::NETWORK;
        self.finish(value, source, now);
        if (dashboard_cli(id) || network) && self.failures > 0 {
            // Recover promptly from a busy account or a slow first startup,
            // then back off repeated errors. An idle dashboard has no timer here.
            let secs = [10, 30, 60, 120, 300][usize::from(self.failures - 1)];
            self.fresh_until = Instant::now() + Duration::from_secs(secs);
        }
    }

    fn finish(&mut self, mut value: Value, source: &str, now: u64) {
        // A successful CLI exit may still be serving an old provider snapshot.
        if value["status"] == "ok"
            && value["observedAt"]
                .as_u64()
                .is_some_and(|at| now.saturating_sub(at) >= 900_000)
        {
            value["status"] = json!("stale");
        }
        if let Some(windows) = value["windows"].as_array_mut() {
            windows.retain(|w| {
                w["usedPercent"]
                    .as_f64()
                    .is_some_and(|p| (0.0..=100.0).contains(&p))
                    && (w["resetsAt"].is_null() || w["resetsAt"].as_u64().is_some_and(|t| t > now))
            });
        }
        if value["status"] == "ok" && !value["windows"].as_array().is_some_and(|w| !w.is_empty()) {
            value = unavailable(
                value["source"].as_str().unwrap_or(""),
                "周期已重置，等待服务商更新",
            );
        }
        let ttl = if matches!(value["status"].as_str(), Some("ok" | "balance" | "stale")) {
            self.failures = 0;
            if value["observedAt"].is_null() {
                value["observedAt"] = json!(now);
            }
            if source == "native" {
                60
            } else {
                180
            }
        } else {
            self.failures = (self.failures + 1).min(5);
            60u64 << (self.failures - 1)
        };
        self.fresh_until = Instant::now() + Duration::from_secs(ttl);
        let limited = value
            .as_object_mut()
            .and_then(|obj| obj.remove("providerCooldown"))
            == Some(json!(true));
        self.refresh_after = Instant::now() + Duration::from_secs(2);
        if limited {
            self.manual_after = self.fresh_until;
            self.refresh_after = self.fresh_until;
        }
        if let Some(outcome) = refresh_change(&self.value, &value) {
            crate::client_activity::native("quota", "refresh", outcome);
        }
        self.value = value;
        self.running = None;
        self.interactive = false;
    }
    #[cfg(any(not(windows), test))]
    fn begin_login(&mut self) -> Result<Arc<()>, String> {
        if self.key != "official" || self.interactive {
            return Err("此额度页面已打开或来源已更改".into());
        }
        // Clear any previous account immediately. A slow background read
        // loses its ticket before showing the new account selection.
        *self = Self::new("official".into());
        let handle = Arc::new(());
        self.running = Some(handle.clone());
        self.interactive = true;
        Ok(handle)
    }
    fn owns(&self, handle: &Arc<()>) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| Arc::ptr_eq(r, handle))
    }
}

static CACHE: LazyLock<Mutex<HashMap<String, Entry>>> = LazyLock::new(Default::default);
static LIMIT: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
static CONFIG: Mutex<()> = Mutex::new(());
// A queued task can be invalidated before its blocking thread starts. Check
// the live registration again before opening the official WebView.
#[cfg(not(windows))]
fn expected_web_request(id: &str, interactive: bool) -> bool {
    CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .is_some_and(|e| e.key == "official" && e.interactive == interactive && e.running.is_some())
}

fn start(app: tauri::AppHandle, id: String, source: String, handle: Arc<()>) {
    tauri::async_runtime::spawn(async move {
        let Ok(_permit) = LIMIT.acquire().await else {
            return;
        };
        if !CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .is_some_and(|e| e.owns(&handle))
        {
            return;
        }
        let (agent, selected) = (id.clone(), source.clone());
        let ticket = handle.clone();
        let reader = app.clone();
        let value = tauri::async_runtime::spawn_blocking(move || {
            if !CACHE
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&agent)
                .is_some_and(|entry| entry.owns(&ticket))
            {
                return unavailable("", "已停止查询此 Agent");
            }
            if !native::still_enabled(&agent, &selected) {
                return unavailable("", "此 Agent 已停止跟随");
            }
            let value = read(&reader, &agent, &selected);
            if !native::still_enabled(&agent, &selected) {
                return json!({"status":"unlinked","windows":[]});
            }
            value
        })
        .await
        .unwrap_or_else(|_| unavailable("", "读取失败，稍后重试"));
        // A new bridge or account can replace the original while a request is
        // in flight. Never publish the first host's response under the new one.
        let revision = if native::handles(&id, &source) {
            let name = id.clone();
            tauri::async_runtime::spawn_blocking(move || native::revision(&name))
                .await
                .ok()
        } else {
            None
        };
        {
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = cache.get_mut(&id).filter(|e| e.owns(&handle)) else {
                return;
            };
            let now = crate::current_timestamp_ms();
            if entry.key == native::KEY {
                if revision.as_ref() != Some(&entry.revision) {
                    *entry = Entry::new(native::KEY.into());
                    native::wake();
                } else {
                    native::finish(entry, &id, value, now);
                }
            } else {
                entry.finish_dashboard(&id, &source, value, now);
            }
        }
        native::notify(&app, &id);
    });
}

// A hidden dashboard sends an empty subscription. Keep a foreground consent
// flow and the CLI tickets for agents still in the committed queue.
// Explicit queue replacement and window destruction invalidate those tickets.
fn retire(
    cache: &mut HashMap<String, Entry>,
    agents: &[String],
    parked: &[String],
    destroyed: bool,
) -> Vec<String> {
    let mut cancel = Vec::new();
    cache.retain(|id, e| {
        let subscribed =
            agents.is_empty() && !destroyed && dashboard_cli(id) && parked.contains(id);
        if subscribed && e.running.is_some() && e.key == "cli" {
            e.discard_on_finish = true;
        }
        let parked_cli = subscribed
            && (id == "codex"
                || e.key.starts_with("cli:")
                || e.running.is_some()
                || e.failures > 0);
        let keep = e.key == native::KEY
            || (!destroyed
                && (agents.contains(id) || (agents.is_empty() && (e.interactive || parked_cli))));
        if !keep && e.key == "official" && e.running.is_some() {
            cancel.push(id.clone());
        }
        keep
    });
    cancel
}

fn cancel_removed(_app: &tauri::AppHandle, agents: &[String], destroyed: bool) {
    let parked = if agents.is_empty() && !destroyed {
        native::followed()
    } else {
        Vec::new()
    };
    let _removed = retire(
        &mut CACHE.lock().unwrap_or_else(|e| e.into_inner()),
        agents,
        &parked,
        destroyed,
    );
    #[cfg(not(windows))]
    for id in _removed {
        web::cancel(_app, &id);
    }
}

pub(crate) fn release(app: &tauri::AppHandle) {
    cancel_removed(app, &[], true);
}

fn snapshot(app: &tauri::AppHandle, agents: Vec<String>, entered: bool) -> Vec<Value> {
    let _guard = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    cancel_removed(app, &agents, false);
    if agents.is_empty() {
        return Vec::new();
    }
    let prefs = crate::get_home_dir().ok().and_then(|h| sources::load(&h));
    native::refresh(app, prefs.as_ref(), if entered { &agents } else { &[] });
    let mut rows = Vec::new();
    for &id in sources::AGENTS
        .iter()
        .filter(|id| agents.iter().any(|a| a == **id))
    {
        let options = sources::options(id);
        let source = prefs
            .as_ref()
            .map(|p| sources::selected(id, p))
            .unwrap_or("off");
        let mut row = if options.is_empty() {
            json!({"status":"unsupported","detail":"尚无可核实的套餐额度来源","windows":[]})
        } else if source == "off" {
            let _previous = CACHE.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
            #[cfg(not(windows))]
            if _previous.is_some_and(|e| e.key == "official" && e.running.is_some()) {
                web::cancel(app, id);
            }
            json!({"status":"unlinked","detail":if prefs.is_none(){"来源设置不可用，请检查文件权限"}else{"已关闭此 Agent 的额度查询"},"windows":[]})
        } else if native::handles(id, source) {
            native::row(id)
        } else if id == "claude-code" && source == "native" {
            // Small local projection already carries its own generation time.
            claude::read()
        } else {
            let key = match (id, source) {
                ("codex", "native") => codex::cache_key(),
                ("antigravity" | "openclaw", "cli") => cli_key(id),
                _ => source.to_owned(),
            };
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            let entry = cache
                .entry(id.into())
                .or_insert_with(|| Entry::new(key.clone()));
            if entered {
                entry.request_refresh(false);
            }
            if let Some(handle) = entry.begin_if_due(key, crate::current_timestamp_ms()) {
                start(app.clone(), id.into(), source.into(), handle);
            }
            entry.row(id)
        };
        row["agentId"] = json!(id);
        row["selectedSource"] = json!(source);
        #[cfg(not(windows))]
        if source == "official" {
            row["quotaPage"] = json!({
                "openLabel":"打开官方用量页",
                "waitingLabel":"等待官方页面确认…",
            });
        }
        row["options"] = json!(options);
        rows.push(row)
    }
    rows
}

fn validate(agents: &[String]) -> Result<(), String> {
    if agents.len() > 3
        || agents
            .iter()
            .enumerate()
            .any(|(n, a)| !sources::AGENTS.contains(&a.as_str()) || agents[..n].contains(a))
    {
        return Err("只支持查询跟随队列中的至多 3 个 Agent".into());
    }
    Ok(())
}

fn dashboard(window: &tauri::WebviewWindow) -> Result<(), String> {
    (window.label() == "main")
        .then_some(())
        .ok_or_else(|| "只能在管理窗口操作".into())
}

#[tauri::command]
pub(crate) async fn agent_quota_snapshot(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    agents: Vec<String>,
    entered: Option<bool>,
) -> Result<Vec<Value>, String> {
    dashboard(&window)?;
    validate(&agents)?;
    tauri::async_runtime::spawn_blocking(move || snapshot(&app, agents, entered.unwrap_or(false)))
        .await
        .map_err(|_| "用量服务暂不可用".into())
}

// Expire only the requested, committed slot. The next normal snapshot
// re-checks the source, ownership and account identity before dispatching.
#[tauri::command]
pub(crate) async fn agent_quota_refresh(
    window: tauri::WebviewWindow,
    agent_id: String,
) -> Result<(), String> {
    dashboard(&window)?;
    validate(std::slice::from_ref(&agent_id))?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        let prefs = sources::load(&crate::get_home_dir()?).ok_or("额度来源设置不可用")?;
        if !native::followed().iter().take(3).any(|id| id == &agent_id)
            || sources::options(&agent_id).is_empty()
            || sources::selected(&agent_id, &prefs) == "off"
        {
            return Err("请先跟随并开启该 Agent 的额度查询".to_owned());
        }
        if let Some(entry) = CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&agent_id)
        {
            entry.request_refresh(true);
        }
        Ok(())
    })
    .await
    .map_err(|_| "刷新额度失败")?
}

#[tauri::command]
pub(crate) async fn agent_quota_set_source(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    agent_id: String,
    source: String,
) -> Result<(), String> {
    dashboard(&window)?;
    #[cfg(windows)]
    let _ = app;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
        let home = crate::get_home_dir()?;
        sources::save(&home, &agent_id, &source).ok_or("无法保存额度来源，请检查配置权限")?;
        CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&agent_id);
        #[cfg(not(windows))]
        if source == "off" && matches!(agent_id.as_str(), "workbuddy" | "doubao-work") {
            web::disable(&app, &agent_id);
        }
        Ok(())
    })
    .await
    .map_err(|_| "保存来源失败")?
}

#[cfg(not(windows))]
#[tauri::command]
pub(crate) async fn agent_quota_connect(
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    agent_id: String,
) -> Result<(), String> {
    dashboard(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        let ticket = {
            let _guard = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
            let home = crate::get_home_dir()?;
            let prefs = sources::load(&home).ok_or("额度来源设置不可用")?;
            if sources::selected(&agent_id, &prefs) != "official" {
                return Err("该来源未开启官方用量页".into());
            }
            let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            cache
                .get_mut(&agent_id)
                .ok_or("仅可连接当前跟随的 Agent")?
                .begin_login()?
        };
        // Never hold a config or cache lock while building or waiting on
        // a webview. Its completion may arrive after unsubscription.
        let result = web::connect(&app, &agent_id);
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let entry = cache
            .get_mut(&agent_id)
            .filter(|entry| entry.owns(&ticket))
            .ok_or("已停止查询此 Agent")?;
        let now = crate::current_timestamp_ms();
        match result {
            Ok(value) => {
                entry.finish(value, "official", now);
                Ok(())
            }
            Err(message) => {
                entry.finish(unavailable("", &message), "official", now);
                Err(message)
            }
        }
    })
    .await
    .map_err(|_| "无法打开官方额度页面")?
}

#[tauri::command]
pub(crate) fn agent_quota_claude_command(window: tauri::WebviewWindow) -> Result<String, String> {
    dashboard(&window)?;
    let exe = std::env::current_exe().map_err(|_| "无法定位客户端")?;
    let path = exe.to_str().ok_or("请手动配置客户端路径")?;
    if path.contains(['\n', '\r', '"', '%', '!']) {
        return Err("请手动配置客户端路径".into());
    }
    #[cfg(windows)]
    let path = path
        .strip_prefix(r"\\?\")
        .unwrap_or(path)
        .replace('\\', "/");
    #[cfg(unix)]
    let path = path
        .replace('\\', "\\\\")
        .replace('$', "\\$")
        .replace('`', "\\`");
    Ok(format!("\"{path}\" --claude-quota-statusline"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires both followed, enabled, signed-in CLIs and network access"]
    fn followed_dashboard_cli_smoke() {
        let providers = [("codex", "native"), ("antigravity", "cli")];
        assert!(providers
            .iter()
            .all(|(id, source)| native::still_enabled(id, source)));
        let handles = providers.map(|(id, source)| {
            std::thread::spawn(move || {
                let started = Instant::now();
                let key = if id == "codex" {
                    codex::cache_key()
                } else {
                    source.into()
                };
                let mut e = Entry::new(key);
                assert!(native::still_enabled(id, source));
                let value = if id == "codex" {
                    codex::read()
                } else {
                    cli_providers::read(id)
                };
                assert!(native::still_enabled(id, source));
                e.finish_dashboard(id, source, value, crate::current_timestamp_ms());
                let row = e.row(id);
                let count = row["windows"].as_array().map_or(0, Vec::len);
                let success = row["status"] == "ok"
                    && count > 0
                    && (id != "codex" || e.key == codex::cache_key());
                eprintln!(
                    "{id} ok={success} windows={count} elapsed_ms={}",
                    started.elapsed().as_millis()
                );
                success
            })
        });
        let results = handles.map(|h| h.join().unwrap_or(false));
        assert!(results.into_iter().all(|success| success));
    }

    #[test]
    fn tab_change_keeps_only_followed_cli_requests_and_never_invalidates_the_faster_result() {
        let mut cache = HashMap::new();
        let queue = ["codex".to_owned(), "antigravity".to_owned()];
        let mut codex = Entry::new("codex:first".into());
        let mut agy = Entry::new("cli".into());
        let a = codex.begin_if_due("codex:first".into(), 1).unwrap();
        let b = agy.begin_if_due("cli".into(), 1).unwrap();
        cache.insert(queue[0].clone(), codex);
        cache.insert(queue[1].clone(), agy);
        cache.insert("openclaw".into(), Entry::new("cli".into()));
        retire(&mut cache, &[], &queue, false);
        assert_eq!(cache.len(), 2);
        assert!(cache["codex"].owns(&a));
        assert!(cache["antigravity"].owns(&b));
        let entry = cache.get_mut("codex").unwrap();
        entry.finish_dashboard(
            "codex",
            "native",
            json!({"status":"ok","windows":[{"usedPercent":0,"resetsAt":1000}]}),
            2,
        );
        assert!(entry.begin_if_due("codex:first".into(), 3).is_none());
        assert_eq!(entry.row("codex")["windows"][0]["usedPercent"], 0);
        assert_eq!(cache["antigravity"].row("antigravity")["status"], "pending");
        assert!(cache
            .get_mut("antigravity")
            .unwrap()
            .begin_if_due("cli".into(), 3)
            .is_none());
        retire(&mut cache, &queue[..1], &queue, false);
        assert!(!cache.contains_key("antigravity"));
        retire(&mut cache, &[], &[], false);
        assert!(cache.is_empty());
    }

    #[test]
    fn ten_tab_switches_share_one_read_but_profile_changes_never_reuse_it() {
        let home = tempfile::tempdir().unwrap();
        let reading = || json!({"status":"ok","windows":[{"usedPercent":51}]});
        for (id, file) in [
            ("antigravity", ".gemini/antigravity-cli/jetski_state.pbtxt"),
            ("openclaw", ".openclaw/agents/main/agent/auth-profiles.json"),
        ] {
            let queue = [id.to_owned()];
            let path = home.path().join(file);
            assert!(cli_revision(id, home.path()).is_none());
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "profile-a").unwrap();
            let key = || cli_revision(id, home.path()).unwrap();
            let mut cache = HashMap::from([(id.to_owned(), Entry::new(key()))]);
            let mut calls = 0;
            for i in 0..10 {
                let row = cache.get_mut(id).unwrap();
                if row.begin_if_due(key(), i).is_some() {
                    calls += 1;
                }
                if i == 3 {
                    row.finish_dashboard(id, "cli", reading(), i);
                }
                retire(&mut cache, &[], &queue, false);
            }
            assert_eq!(calls, 1);
            let entry = cache.get_mut(id).unwrap();
            assert_eq!(entry.row(id)["windows"][0]["usedPercent"], 51);
            std::fs::write(&path, "profile-b-replaced").unwrap();
            assert!(entry.begin_if_due(key(), 11).is_some());
            assert_eq!(entry.row(id)["windows"], json!([]));
            std::fs::write(&path, "profile-c").unwrap();
            assert!(entry.begin_if_due(key(), 12).is_none());
            entry.finish_dashboard(id, "cli", reading(), 13);
            assert_eq!(entry.row(id)["windows"], json!([]));
            assert!(entry.begin_if_due(key(), 14).is_some());
            retire(&mut cache, &[], &[], false);
            assert!(cache.is_empty());

            // Without local identity, wait out the previous process and
            // require a fresh foreground read before showing any percentage.
            let mut unknown = Entry::new("cli".into());
            unknown.begin_if_due("cli".into(), 15).unwrap();
            cache.insert(id.into(), unknown);
            retire(&mut cache, &[], &queue, false);
            let entry = cache.get_mut(id).unwrap();
            assert!(entry.begin_if_due("cli".into(), 16).is_none());
            entry.finish_dashboard(id, "cli", reading(), 17);
            assert_eq!(entry.row(id)["windows"], json!([]));
            assert!(entry.begin_if_due("cli".into(), 18).is_some());
            retire(&mut cache, &[], &queue, true);
            assert!(cache.is_empty());
        }
    }

    #[test]
    fn dashboard_retry_deadlines_are_bounded_and_account_switch_drops_previous_read() {
        for (id, source) in [("codex", "native"), ("antigravity", "cli")] {
            let mut e = Entry::new(source.into());
            for seconds in [10u64, 30, 60, 120, 300, 300] {
                e.finish_dashboard(id, source, unavailable("", ""), 1000);
                let remaining = e.row(id)["retryAfterMs"].as_u64().unwrap();
                assert!((seconds * 1000 - 1000..=seconds * 1000).contains(&remaining));
                assert!(e.begin_if_due(source.into(), 1001).is_none());
            }
            e.finish_dashboard(
                id,
                source,
                json!({"status":"ok","windows":[{"usedPercent":80}]}),
                2000,
            );
            assert_eq!(e.failures, 0);
            assert!(e.row(id)["retryAfterMs"].is_null());
            e.fresh_until = Instant::now();
            let ticket = e.begin_if_due(source.into(), 2001).unwrap();
            let old = e.row(id);
            if id == "codex" {
                assert_eq!(old["refreshing"], true);
                assert_eq!(old["observedAt"], 2000);
            } else {
                assert_eq!(old["status"], "pending");
            }
            assert!(e.begin_if_due("other".into(), 2002).is_some());
            assert!(!e.owns(&ticket));
            assert_eq!(e.row(id)["windows"], json!([]));
        }
    }

    #[test]
    fn reject_bulk_queries_before_loading_profiles_or_tools() {
        let four = ["codex", "kiro", "devin", "opencode"]
            .map(String::from)
            .to_vec();
        assert!(validate(&four).is_err());
        assert!(validate(&["other".into()]).is_err());
        assert!(validate(&["workbuddy".into(), "workbuddy".into()]).is_err());
        assert!(validate(&[]).is_ok());
        assert!(validate(&[
            "workbuddy".into(),
            "antigravity".into(),
            "doubao-work".into()
        ])
        .is_ok());
    }
    #[test]
    fn foreground_ticket_invalidates_background_and_survives_temporary_blur() {
        let mut e = Entry::new("official".into());
        let old = Arc::new(());
        e.running = Some(old.clone());
        e.value = json!({"status":"ok","windows":[{"usedPercent":78}]});
        let login = e.begin_login().unwrap();
        assert!(!e.owns(&old));
        assert!(e.value["windows"].as_array().unwrap().is_empty());
        assert!(e.begin_login().is_err());
        let mut cache = HashMap::from([("doubao-work".to_owned(), e)]);
        assert!(retire(&mut cache, &[], &[], false).is_empty());
        assert!(cache["doubao-work"].owns(&login));
        assert_eq!(
            retire(&mut cache, &["codex".into()], &[], false),
            ["doubao-work"]
        );
        assert!(cache.is_empty());
    }
    #[test]
    fn destruction_releases_even_an_interactive_read() {
        let mut e = Entry::new("official".into());
        e.begin_login().unwrap();
        let mut cache = HashMap::from([("doubao-work".to_owned(), e)]);
        assert_eq!(retire(&mut cache, &[], &[], true), ["doubao-work"]);
        assert!(cache.is_empty());
        assert!(Entry::new("cli".into()).begin_login().is_err());
    }
    #[test]
    fn refresh_activity_is_scoped_to_result_changes_only() {
        let pending = json!({"status":"pending"});
        let balance = json!({"status":"balance","amount":34});
        let ok = json!({"status":"ok","detail":"private"});
        let stale = json!({"status":"stale"});
        let unavailable = unavailable("provider", "private");
        assert_eq!(refresh_change(&pending, &balance), Some("ok"));
        assert_eq!(refresh_change(&balance, &ok), None);
        assert_eq!(refresh_change(&ok, &stale), Some("warning"));
        assert_eq!(refresh_change(&stale, &unavailable), Some("error"));
        assert_eq!(
            refresh_change(&unavailable, &json!({"status":"unknown"})),
            None
        );
        assert_eq!(refresh_change(&unavailable, &ok), Some("ok"));
        assert_eq!(refresh_change(&ok, &pending), None);
        assert_eq!(
            refresh_change(&ok, &json!({"status":"unlinked"})),
            Some("cancelled")
        );
    }

    #[test]
    fn old_cli_snapshots_do_not_appear_fresh() {
        let mut e = Entry::new("cli".into());
        e.finish(
            json!({"status":"ok","observedAt":1000,"windows":[{"usedPercent":80}]}),
            "cli",
            902000,
        );
        assert_eq!(e.value["status"], "stale");
    }
    #[test]
    fn resets_failure_and_source_replacement_invalidate_data() {
        let mut e = Entry::new("one".into());
        let handle = Arc::new(());
        e.running = Some(handle.clone());
        assert!(e.owns(&handle));
        assert!(!e.due(0));
        e.finish(
            json!({"status":"ok","windows":[{"usedPercent":0,"resetsAt":501},{"usedPercent":101}]}),
            "api",
            500,
        );
        assert!(!e.due(500));
        assert!(e.due(501));
        assert_eq!(e.value["windows"].as_array().unwrap().len(), 1);
        e.finish(unavailable("", ""), "api", 600);
        assert!(e.value["windows"].as_array().unwrap().is_empty());
        assert_eq!(e.failures, 1);
        e = Entry::new("two".into());
        assert!(!e.owns(&handle));
        assert_eq!(e.value["status"], "pending");
    }
}
