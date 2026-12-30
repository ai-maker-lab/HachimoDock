//! Refresh only followed native desktop sources while the management WebView is
//! parked. WorkBuddy authenticates its own billing queries over WBIPC and
//! DSH owns its wallet. Neither launches a client or prompts for permissions.
use super::{sources, Entry, CACHE, CONFIG};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

#[cfg(any(target_os = "macos", windows))]
mod observe;

pub(super) const KEY: &str = "followed-desktop";
const HB: Duration = Duration::from_secs(20);
pub(super) const WORKBUDDY_TTL: u64 = 180;

pub(super) fn handles(id: &str, source: &str) -> bool {
    source == "native"
        && (id == "deepseek-harness"
            || (cfg!(any(target_os = "macos", windows)) && matches!(id, "workbuddy" | "minimax"))
            || (cfg!(windows) && matches!(id, "mimocode" | "doubao-work")))
}

pub(super) fn followed() -> Vec<String> {
    let Some(profile) = crate::get_bridge_profile_path()
        .ok()
        .and_then(|p| crate::read_bridge_profile(&p).ok().flatten())
    else {
        return Vec::new();
    };
    if profile.pending_follow.is_some() {
        return Vec::new();
    }
    crate::apply_bridge_profile_defaults(crate::normalize_bridge_profile(profile)).enabled_agents
}

fn eligible(
    agents: &[String],
    prefs: Option<&sources::Choices>,
    detected: impl Fn(&str) -> bool,
) -> Vec<String> {
    let Some(prefs) = prefs else { return vec![] };
    agents
        .iter()
        .take(3)
        .filter(|id| handles(id, sources::selected(id, prefs)) && detected(id))
        .cloned()
        .collect()
}

fn allowed(prefs: Option<&sources::Choices>) -> Vec<String> {
    eligible(&followed(), prefs, |id| match id {
        #[cfg(any(target_os = "macos", windows))]
        "workbuddy" => crate::detect_workbuddy().detected,
        #[cfg(any(target_os = "macos", windows))]
        "minimax" => {
            crate::minimax_desktop::activity_root(crate::get_home_dir().ok().as_deref()).is_some()
        }
        "deepseek-harness" => crate::detect_dsh().detected,
        #[cfg(windows)]
        "mimocode" => crate::detect_mimocode().detected,
        #[cfg(windows)]
        "doubao-work" => {
            crate::detect_desktop_work_agent("doubao-work", "豆包工作", &["DoubaoWork"]).detected
        }
        _ => false,
    })
}

pub(super) fn still_enabled(id: &str, source: &str) -> bool {
    if !handles(id, source) && !super::dashboard_cli(id) {
        return true;
    }
    let prefs = crate::get_home_dir().ok().and_then(|h| sources::load(&h));
    if super::dashboard_cli(id) {
        return prefs.is_some_and(|p| sources::selected(id, &p) == source)
            && followed().iter().take(3).any(|agent| agent == id);
    }
    allowed(prefs.as_ref()).iter().any(|agent| agent == id)
}

// A revision is only a scheduling hint. Only dsh_auth may open the
// capability and authorize a wallet read. Never send file stamps to the UI.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) enum Revision {
    #[default]
    Unknown,
    Dsh {
        pid: Option<u32>,
        stamp: Option<String>,
    },
    #[cfg(any(target_os = "macos", windows))]
    WorkBuddy(Option<super::workbuddy::Host>),
    #[cfg(any(target_os = "macos", windows))]
    MiniMax(Option<super::minimax::Revision>),
    #[cfg(any(windows, test))]
    Window(Option<(u32, usize)>),
}

fn dsh_stamp(path: &std::path::Path) -> Option<String> {
    let parent = path.parent()?.symlink_metadata().ok()?;
    if !parent.is_dir() {
        return None;
    }
    let meta = path.symlink_metadata().ok()?;
    (meta.is_file() && meta.len() <= 4096).then(|| super::codex::file_stamp(&meta))
}

pub(super) fn revision(id: &str) -> Revision {
    match id {
        "deepseek-harness" => {
            #[cfg(target_os = "macos")]
            let pid = super::desktop_macos::dsh_process();
            #[cfg(windows)]
            let pid = super::desktop_windows::lifecycle(id).map(|(pid, _)| pid);
            #[cfg(not(any(target_os = "macos", windows)))]
            let pid = None;
            let stamp = crate::dsh_auth::capability_path()
                .as_deref()
                .and_then(dsh_stamp);
            Revision::Dsh { pid, stamp }
        }
        #[cfg(any(target_os = "macos", windows))]
        "workbuddy" => Revision::WorkBuddy(super::workbuddy::current()),
        #[cfg(any(target_os = "macos", windows))]
        "minimax" => Revision::MiniMax(super::minimax::revision()),
        #[cfg(windows)]
        "mimocode" | "doubao-work" => Revision::Window(super::desktop_windows::lifecycle(id)),
        _ => Revision::Unknown,
    }
}

fn waiting(id: &str, revision: &Revision) -> Option<Value> {
    let (source, message) = match (id, revision) {
        ("deepseek-harness", Revision::Dsh { pid: Some(0), .. }) => {
            ("DeepSeek Harness · 客户端", "等待 DeepSeek 启动")
        }
        #[cfg(any(windows, test))]
        ("mimocode", Revision::Window(Some((0, _)))) => {
            ("MiMo Desktop · 客户端", "等待 MiMo Desktop 启动")
        }
        #[cfg(any(windows, test))]
        ("doubao-work", Revision::Window(Some((0, _)))) => {
            ("豆包工作 · 客户端", "等待豆包工作启动")
        }
        _ => return None,
    };
    let mut row = super::unavailable(source, message);
    row["waitingForClient"] = json!(true);
    Some(row)
}

// A replaced connection must also revoke the old ticket. A late reply from
// that host must never populate a new session, even when both use one account.
fn reconcile(entry: &mut Entry, revision: Revision) -> bool {
    if entry.key == KEY && entry.revision == revision {
        return false;
    }
    *entry = Entry::new(KEY.into());
    entry.revision = revision;
    true
}

pub(super) fn notify(app: &tauri::AppHandle, id: &str) {
    use tauri::Emitter;
    let _ = app.emit_to("main", "agent-quota-changed", id);
}

static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub(super) fn wake() {
    WAKE.notify_one();
}

// Both the foreground and background go through the same registration and
// in-flight tickets. A missing or uncommitted profile fails closed.
pub(super) fn refresh(
    app: &tauri::AppHandle,
    prefs: Option<&sources::Choices>,
    entered: &[String],
) {
    let keep = allowed(prefs);
    #[cfg(any(target_os = "macos", windows))]
    observe::sync(&keep);
    let revisions: Vec<_> = keep.iter().map(|id| revision(id)).collect();
    let mut changed = Vec::new();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|id, e| e.key != KEY || keep.contains(id));
    for (id, revision) in keep.into_iter().zip(revisions) {
        let entry = cache
            .entry(id.clone())
            .or_insert_with(|| Entry::new(KEY.into()));
        let replaced = reconcile(entry, revision);
        if let Some(row) = waiting(&id, &entry.revision) {
            // Do not contact a stale local port while its owner is absent.
            if entry.value != row {
                entry.value = row;
                changed.push(id);
            }
            continue;
        }
        if entered.contains(&id) {
            entry.request_refresh(false);
        }
        if let Some(ticket) = entry.begin_if_due(KEY.into(), crate::current_timestamp_ms()) {
            if replaced {
                changed.push(id.clone());
            }
            super::start(app.clone(), id, "native".into(), ticket);
        }
    }
    drop(cache);
    for id in changed {
        notify(app, &id);
    }
}

pub(crate) fn run(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        loop {
            let owner = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let _guard = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
                let prefs = crate::get_home_dir().ok().and_then(|h| sources::load(&h));
                refresh(&owner, prefs.as_ref(), &[]);
            })
            .await;
            // A single background timer. A connection event or the first
            // transient failure can advance the next heartbeat.
            let delay = {
                let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
                cache
                    .values()
                    .filter(|e| e.key == KEY && e.running.is_none() && e.failures == 1)
                    .map(|e| e.fresh_until.saturating_duration_since(Instant::now()))
                    .min()
                    .unwrap_or(HB)
                    .clamp(Duration::from_millis(250), HB)
            };
            tokio::select! {
                _ = tokio::time::sleep(delay) => {},
                _ = WAKE.notified() => {},
            }
        }
    });
}

pub(super) fn read(id: &str) -> Value {
    #[cfg(any(target_os = "macos", windows))]
    if id == "workbuddy" {
        return super::workbuddy::read();
    }
    #[cfg(any(target_os = "macos", windows))]
    if id == "minimax" {
        return super::minimax::read();
    }
    if id == "deepseek-harness" {
        use crate::dsh_auth::WalletError;
        let error = match crate::dsh_auth::account_balance() {
            Ok(body) => match wallet(&body) {
                Some(snapshot) => return snapshot,
                None => WalletError::Invalid,
            },
            Err(error) => error,
        };
        #[cfg(windows)]
        if let Some(snapshot) = super::desktop_windows::read(id) {
            return snapshot;
        }
        #[cfg(target_os = "macos")]
        if let Some(snapshot) = super::desktop_macos::read(id) {
            return snapshot;
        }
        let detail = match error {
            WalletError::NotReady => "客户端的本地连接尚未就绪，稍后自动重试。",
            WalletError::Unavailable => "客户端暂未提供余额数据，稍后自动重试。",
            WalletError::Access => "客户端的本地余额访问校验未通过，稍后自动重试。",
            WalletError::Busy => "客户端正在处理余额查询，稍后自动重试。",
            WalletError::Timeout => "客户端余额查询超时，稍后自动重试。",
            WalletError::Invalid => "客户端返回的余额格式不完整，稍后自动重试。",
            WalletError::Changed => "查询期间客户端连接已变更，稍后自动重试。",
        };
        let mut row = super::unavailable("DeepSeek Harness · 客户端", detail);
        if matches!(
            error,
            WalletError::Access | WalletError::Busy | WalletError::Invalid
        ) {
            row["providerCooldown"] = json!(true);
        }
        return row;
    }
    #[cfg(windows)]
    if matches!(id, "mimocode" | "doubao-work") {
        let source = if id == "mimocode" {
            "MiMo Desktop · 客户端"
        } else {
            "豆包工作 · 客户端"
        };
        return super::desktop_windows::read(id).unwrap_or_else(|| {
            super::unavailable(source, "暂未读到客户端的套餐数据，稍后自动重试。")
        });
    }
    super::unavailable("", "暂无客户端额度来源")
}

pub(super) fn finish(entry: &mut Entry, id: &str, value: Value, now: u64) {
    // Never keep a previous account’s wallet or credits after an unsuccessful read.
    let limited = value["providerCooldown"] == true;
    entry.finish(value, "native", now);
    let ttl = match (id, entry.value["status"].as_str()) {
        ("workbuddy", Some("ok")) => WORKBUDDY_TTL,
        ("deepseek-harness" | "minimax" | "doubao-work" | "mimocode", Some("balance" | "ok")) => {
            120
        }
        (_, Some("unavailable")) if !limited && entry.failures == 1 => 5,
        ("workbuddy", _) => (60u64 << entry.failures.saturating_sub(1).min(3)).min(300),
        _ => 60,
    };
    entry.fresh_until = Instant::now() + Duration::from_secs(ttl);
    if limited {
        entry.refresh_after = entry.fresh_until;
        entry.manual_after = entry.fresh_until;
    }
    if ttl == 5 {
        wake();
    }
}

pub(super) fn row(id: &str) -> Value {
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(entry) = cache.get(id).filter(|entry| entry.key == KEY) else {
        return super::unavailable("", "等待当前跟随队列和客户端就绪");
    };
    entry.row(id)
}

#[cfg(test)]
mod tests;

// The host returns signed decimal strings (including "0E-16"). Keep the
// original precision while formatting and never infer a total or percentage.
pub(super) fn amount(raw: &str) -> Option<String> {
    if raw.is_empty() || raw.len() > 48 {
        return None;
    }
    let (mantissa, exp) = match raw.split_once(['e', 'E']) {
        None => (raw, 0i32),
        Some((m, e)) => {
            let digits = e.strip_prefix(['-', '+']).unwrap_or(e);
            if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            (m, e.parse().ok()?)
        }
    };
    let unsigned = mantissa.strip_prefix(['-', '+']).unwrap_or(mantissa);
    let (whole, frac) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if whole.is_empty()
        || unsigned.ends_with('.')
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{whole}{frac}");
    let point = whole.len() as i32 + exp;
    let split = point.clamp(0, digits.len() as i32) as usize;
    let mut left = digits[..split].to_owned();
    if point > digits.len() as i32 {
        left.push_str(&"0".repeat(point as usize - digits.len()));
    }
    let left = left.trim_start_matches('0');
    if left.len() > 15 {
        return None;
    }
    let right = format!(
        "{}{}",
        "0".repeat((-point).max(0) as usize),
        &digits[split..]
    );
    let right = right.trim_end_matches('0');
    let negative = mantissa.starts_with('-') && !(left.is_empty() && right.is_empty());
    if right.len() > 8 {
        let sign = if negative { "-" } else { "" };
        if left.is_empty() && right.starts_with("00") {
            return Some(if negative { ">-0.01" } else { "<0.01" }.into());
        }
        return Some(format!(
            "{sign}{}.{:0<8}…",
            if left.is_empty() { "0" } else { left },
            &right[..8]
        ));
    }
    Some(format!(
        "{}{}.{right:0<2}",
        if negative { "-" } else { "" },
        if left.is_empty() { "0" } else { left }
    ))
}

fn wallet(body: &Value) -> Option<Value> {
    if body["status"] != "ready" {
        return None;
    }
    let mut labels = Vec::new();
    for (key, title) in [("value", "充值余额"), ("bonusWallets", "赠金")] {
        let wallets = body[key].as_array()?;
        if wallets.len() > 16 {
            return None;
        }
        for w in wallets {
            let unit = match w["currency"].as_str()? {
                "CNY" => "元",
                "USD" => "美元",
                _ => return None,
            };
            let n = amount(w["balance"].as_str()?)?;
            labels.push(format!("{title} {n} {unit}"));
        }
    }
    if labels.is_empty() {
        return None;
    }
    Some(
        json!({"status":"balance","source":"DeepSeek Harness · 登录账号","detail":labels.join(" · "),"windows":[], "observedAt":crate::current_timestamp_ms()}),
    )
}
