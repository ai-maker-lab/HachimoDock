//! A single Codex app-server supplies identity, plan and every returned window.
//! Never join rollout history, email addresses, bearer credentials or workspaces.
use crate::local_telemetry::accounts;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf, time::UNIX_EPOCH};

#[cfg(any(test, target_os = "macos"))]
use std::path::Path;
#[cfg(test)]
mod tests;

#[cfg(any(test, target_os = "macos"))]
const PANEL: &str = "Codex 额度看板";
const CURRENT: &str = "Codex CLI";
type Failure = (&'static str, &'static str);

#[derive(PartialEq, Eq)]
struct Selection {
    // None means let Codex resolve its own current credential backend.
    slot: Option<u8>,
    count: usize,
    root: PathBuf,
    revision: u64,
    stamp: String,
}

impl Selection {
    fn source(&self) -> String {
        self.slot
            .map_or_else(|| CURRENT.into(), |slot| format!("Codex 看板账号 {slot}"))
    }
    fn detail(&self) -> String {
        match self.slot {
            Some(_) if self.count > 1 => {
                format!("已启用 {} 个账号，按看板顺序显示首个已授权账号", self.count)
            }
            Some(_) => "来自已勾选的额度看板账号".into(),
            None if self.stamp.starts_with("cli-store:") => {
                "CLI 最近一次查询，账号切换后需等待刷新".into()
            }
            None => "来自最近一次 Codex CLI 账号查询".into(),
        }
    }
    fn key(&self) -> String {
        let mut digest = Sha256::new();
        digest.update(self.root.as_os_str().as_encoded_bytes());
        digest.update([self.slot.unwrap_or_default()]);
        digest.update(self.revision.to_le_bytes());
        digest.update(self.count.to_le_bytes());
        digest.update(self.stamp.as_bytes());
        format!("codex:{:x}", digest.finalize())
    }
}

// Observe file replacement without opening any credential file. A keychain-only
// login has no file stamp. Its result is explicitly a dated CLI observation.
pub(super) fn file_stamp(meta: &fs::Metadata) -> String {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|x| x.duration_since(UNIX_EPOCH).ok())
        .map(|t| t.as_nanos());
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
    };
    #[cfg(windows)]
    let id = {
        use std::os::windows::fs::MetadataExt;
        (meta.creation_time(), meta.last_write_time())
    };
    format!("{id:?}:{mtime:?}:{}", meta.len())
}

fn current() -> Result<Selection, Failure> {
    let root = std::env::var_os("CODEX_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| crate::get_home_dir().ok().map(|home| home.join(".codex")))
        .filter(|p| p.is_absolute())
        .ok_or((CURRENT, "无法确认 Codex 当前目录"))?;
    current_at(root)
}

fn current_at(root: PathBuf) -> Result<Selection, Failure> {
    let login = match fs::metadata(root.join("auth.json")) {
        Ok(m) if m.is_file() => file_stamp(&m),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::from("cli-store"),
        _ => return Err((CURRENT, "暂未读到 Codex 当前账号状态")),
    };
    // A backend switch (for example file -> keychain) can leave auth.json in
    // place. Watch the configuration's metadata as well, never its contents.
    let config = match fs::metadata(root.join("config.toml")) {
        Ok(m) if m.is_file() => file_stamp(&m),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        _ => return Err((CURRENT, "无法确认 Codex 配置")),
    };
    Ok(Selection {
        root,
        slot: None,
        revision: 0,
        count: 1,
        stamp: format!("{login}:{config}"),
    })
}

#[cfg(any(test, target_os = "macos"))]
fn managed(base: &Path) -> Result<Option<Selection>, Failure> {
    const INVALID: Failure = (PANEL, "看板账号设置不可用，请检查账号管理");
    if !base.is_absolute() {
        return Err(INVALID);
    }
    let metadata = |p: &Path| match fs::symlink_metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Ok(m) if !m.file_type().is_symlink() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if m.uid() != unsafe { libc::geteuid() }
                    || m.mode() & 0o022 != 0
                    || (m.is_file() && m.nlink() != 1)
                {
                    return Err(INVALID);
                }
            }
            Ok(Some(m))
        }
        _ => Err(INVALID),
    };
    let Some(directory) = metadata(base)? else {
        return Ok(None);
    };
    if !directory.is_dir() {
        return Err(INVALID);
    }
    // Settings::default enables legacy slots. The panel requires an explicit
    // saved display choice and must not infer consent from that legacy default.
    let Some(config) = metadata(&base.join("display-settings.json"))? else {
        return Ok(None);
    };
    if !config.is_file() {
        return Err(INVALID);
    }
    let settings = accounts::settings::load(base).map_err(|_| INVALID)?;
    // load() also supports legacy defaults when a file is absent. A concurrent
    // removal must never turn those defaults into a panel authorization.
    if settings.revision == 0
        || metadata(&base.join("display-settings.json"))?
            .is_none_or(|m| file_stamp(&m) != file_stamp(&config))
    {
        return Err(INVALID);
    }
    let mut selected = None;
    let mut count = 0;
    for slot in settings.displayed() {
        let root = base.join(slot.to_string());
        let Some(dir) = metadata(&root)? else {
            continue;
        };
        if !dir.is_dir() {
            return Err(INVALID);
        }
        let Some(auth) = metadata(&root.join("auth.json"))? else {
            continue;
        };
        if !auth.is_file() || auth.len() == 0 || auth.len() > 65536 {
            return Err(INVALID);
        }
        count += 1;
        if selected.is_none() {
            selected = Some(Selection {
                root,
                slot: Some(slot),
                count,
                revision: settings.revision,
                stamp: format!("{}:{}", file_stamp(&config), file_stamp(&auth)),
            });
        }
    }
    let mut selected = selected.ok_or((PANEL, "请在额度看板中勾选已授权的账号"))?;
    selected.count = count;
    Ok(Some(selected))
}

fn select() -> Result<Selection, Failure> {
    #[cfg(target_os = "macos")]
    if let Some(base) = accounts::root() {
        if let Some(selected) = managed(&base)? {
            return Ok(selected);
        }
    }
    current()
}

pub(super) fn cache_key() -> String {
    match select() {
        Ok(source) => source.key(),
        Err((source, message)) => format!("codex:{source}:{message}"),
    }
}

pub(super) fn read() -> Value {
    let source = match select() {
        Ok(source) => source,
        Err((source, message)) => return super::unavailable(source, message),
    };
    let name = source.source();
    let Some(binary) = super::resolve_cli("codex") else {
        return super::unavailable(&name, "暂未发现本机 Codex 的额度查询服务");
    };
    let result =
        accounts::quota_for_panel(&binary, source.slot.map(|_| source.root.as_path()), || {
            select().as_ref().ok() == Some(&source)
        });
    finish(&source, select(), result, crate::current_timestamp_ms())
}

fn finish(
    source: &Selection,
    after: Result<Selection, Failure>,
    result: Result<Value, String>,
    now: u64,
) -> Value {
    let name = source.source();
    if after.as_ref().ok() != Some(source) {
        return super::unavailable(&name, "账号或看板选择已变更，请刷新");
    }
    let raw = match result {
        Ok(raw) => raw,
        Err(error) => {
            let message = match error.as_str() {
                "未确认 ChatGPT 账号" => "Codex 暂未提供当前账号的套餐信息，稍后自动重试",
                "账号正在更新" => "看板账号正在更新，请稍后刷新",
                "账号已变更，请重新查询" | "账号更新通知" => {
                    "Codex 账号正在切换，稍后自动刷新"
                }
                "额度查询超时" => "Codex 额度查询超时，稍后自动重试",
                "额度工具已退出" | "无法启动 Codex 额度工具" => {
                    "Codex 本机查询服务未能运行，稍后自动重试"
                }
                "Codex 查询受限" => "Codex 查询过于频繁，稍后自动重试",
                "Codex 未授权额度查询" => "Codex 暂未授权读取此账号的额度",
                "Codex 额度服务暂时不可用" => "Codex 额度服务连接失败，稍后自动重试",
                "本机 Codex 不支持额度接口" => "本机 Codex 版本未提供额度查询接口",
                "Codex 额度服务初始化失败" => "Codex 本机查询服务初始化失败，稍后自动重试",
                "Codex 账号查询未完成" => "Codex 暂未返回当前账号，稍后自动重试",
                "Codex 额度接口未返回结果" => "Codex 额度服务未返回用量，稍后自动重试",
                _ => "Codex 暂未返回可用的额度，稍后自动重试",
            };
            return super::unavailable(&name, message);
        }
    };
    if raw["limit_id"] != "codex" {
        return super::unavailable(&name, "未返回 Codex 额度");
    }
    let plan = match raw["plan_type"].as_str() {
        Some("free") => Some("Free"),
        Some("go") => Some("Go"),
        Some("plus") => Some("Plus"),
        Some("prolite") => Some("Pro"),
        Some("pro") => Some("Pro (More)"),
        Some("promax") => Some("Pro (Max)"),
        Some("team") => Some("Team"),
        Some("business") => Some("Business"),
        Some("edu") => Some("Edu"),
        Some("enterprise") => Some("Enterprise"),
        _ => None,
    };
    let windows = ["primary", "secondary"]
        .iter()
        .filter_map(|key| window(&raw[*key], now))
        .collect::<Vec<_>>();
    if windows.is_empty() {
        return super::unavailable(&name, "未返回有效的 Codex 额度窗口");
    }
    json!({"status":"ok","source":name,"detail":source.detail(),"plan":plan,
        "windows":windows,"observedAt":now})
}

fn window(raw: &Value, now: u64) -> Option<Value> {
    let used = raw["used_percent"]
        .as_f64()
        .filter(|p| p.is_finite() && (0.0..=100.0).contains(p))?;
    let minutes = raw["window_minutes"]
        .as_u64()
        .filter(|v| (1..=525600).contains(v))?;
    let label = if minutes % 1440 == 0 {
        format!("{} 天", minutes / 1440)
    } else if minutes % 60 == 0 {
        format!("{} 小时", minutes / 60)
    } else {
        format!("{minutes} 分钟")
    };
    let reset = if raw["resets_at"].is_null() {
        None
    } else {
        let ms = raw["resets_at"].as_u64()?.checked_mul(1000)?;
        if ms <= now || ms - now > (minutes + 5) * 60000 {
            return None;
        }
        Some(ms)
    };
    Some(json!({"label":label,"usedPercent":used,"resetsAt":reset}))
}
