//! Optional Claude Code statusLine receiver. Only store two numeric subscription
//! windows from https://code.claude.com/docs/en/statusline. No credentials,
//! config editing, command execution, transcript paths or session metadata.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

const SOURCE: &str = "Claude Code 状态栏";
const INPUT_LIMIT: u64 = 64 * 1024;
const SNAPSHOT_LIMIT: u64 = 1024;
const STALE_MS: u64 = 5 * 60_000;
const EXPIRE_MS: u64 = 15 * 60_000;
const FILENAME: &str = "claude.json";

// Ignore other fields at deserialization, especially cwd, transcripts, session
// names, account details, context-window tokens and unrelated spending limits.
#[derive(Deserialize)]
struct Input {
    rate_limits: Option<Limits>,
}
#[derive(Deserialize, Default)]
struct Limits {
    five_hour: Option<Incoming>,
    seven_day: Option<Incoming>,
}
#[derive(Deserialize)]
struct Incoming {
    used_percentage: f64,
    resets_at: Option<u64>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    version: u8,
    observed_ms: u64,
    five_hour: Option<Window>,
    seven_day: Option<Window>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Window {
    used: f64,
    reset_ms: Option<u64>,
}
impl Window {
    fn valid(&self, at: u64, duration: u64) -> bool {
        self.used.is_finite()
            && (0.0..=100.0).contains(&self.used)
            && self
                .reset_ms
                .is_none_or(|r| r > at && r - at <= (duration + 5) * 60_000)
    }
    fn from(value: Option<Incoming>, at: u64, duration: u64) -> Option<Self> {
        let value = value?;
        let window = Window {
            used: value.used_percentage,
            reset_ms: match value.resets_at {
                Some(s) => Some(s.checked_mul(1000)?),
                None => None,
            },
        };
        window.valid(at, duration).then_some(window)
    }
}
fn sample(reader: impl Read, now: u64) -> Sample {
    let mut buf = Vec::new();
    let limits = reader
        .take(INPUT_LIMIT + 1)
        .read_to_end(&mut buf)
        .ok()
        .filter(|n| *n as u64 <= INPUT_LIMIT)
        .and_then(|_| serde_json::from_slice::<Input>(&buf).ok())
        .and_then(|v| v.rate_limits)
        .unwrap_or_default();
    // An empty sample deliberately replaces prior usage on logout, API-key
    // sessions, unavailable limits or malformed input.
    Sample {
        version: 1,
        observed_ms: now,
        five_hour: Window::from(limits.five_hour, now, 300),
        seven_day: Window::from(limits.seven_day, now, 10080),
    }
}
fn summary(sample: &Sample) -> String {
    let mut line = String::from("Claude Code");
    for (name, window) in [("5h", &sample.five_hour), ("7d", &sample.seven_day)] {
        if let Some(window) = window {
            line.push_str(&format!(" · {name} 已用 {:.1}%", window.used));
        }
    }
    line
}

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}
pub(super) fn safe_dir(path: &Path, create: bool, private: bool) -> Option<()> {
    if create {
        #[cfg(unix)]
        let result = {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(path)
        };
        #[cfg(windows)]
        let result = fs::create_dir(path);
        if let Err(e) = result {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return None;
            }
        }
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_dir() || !plain(&meta) {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != unsafe { libc::geteuid() }
            || meta.mode() & (if private { 0o077 } else { 0o022 }) != 0
        {
            return None;
        }
    }
    #[cfg(windows)]
    let _ = private;
    Some(())
}
pub(super) fn directory(home: &Path, create: bool) -> Option<PathBuf> {
    if !home.is_absolute() {
        return None;
    }
    let h = fs::symlink_metadata(home).ok()?;
    if !h.is_dir() || !plain(&h) {
        return None;
    }
    let base = home.join(".claw-pet");
    safe_dir(&base, create, false)?;
    let dir = base.join("agent-quota");
    safe_dir(&dir, create, true)?;
    Some(dir)
}
pub(super) fn safe_file(meta: &fs::Metadata) -> bool {
    if !meta.is_file() || !plain(meta) {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o077 != 0 || meta.nlink() != 1
        {
            return false;
        }
    }
    true
}
fn save(home: &Path, sample: &Sample) -> Option<()> {
    let dir = directory(home, true)?;
    let path = dir.join(FILENAME);
    match fs::symlink_metadata(&path) {
        Ok(m) if safe_file(&m) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return None,
    }
    let mut file = tempfile::NamedTempFile::new_in(&dir).ok()?;
    serde_json::to_writer(file.as_file_mut(), sample).ok()?;
    file.flush().ok()?;
    if directory(home, false)? != dir {
        return None;
    }
    file.persist(path).ok()?;
    Some(())
}
fn load(home: &Path) -> Option<Sample> {
    let path = directory(home, false)?.join(FILENAME);
    let meta = fs::symlink_metadata(&path).ok()?;
    if !safe_file(&meta) || meta.len() > SNAPSHOT_LIMIT {
        return None;
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(&path).ok()?;
    let meta = file.metadata().ok()?;
    if !safe_file(&meta) || meta.len() > SNAPSHOT_LIMIT {
        return None;
    }
    let mut bytes = vec![];
    file.take(SNAPSHOT_LIMIT + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > SNAPSHOT_LIMIT {
        return None;
    }
    let sample: Sample = serde_json::from_slice(&bytes).ok()?;
    (sample.version == 1 && sample.observed_ms > 0).then_some(sample)
}
fn project(sample: Option<Sample>, now: u64) -> Value {
    let Some(sample) = sample else {
        return super::unavailable(SOURCE, "请接入 Claude Code 状态栏，发送一次消息后刷新");
    };
    let at = sample.observed_ms;
    let Some(age) = now.checked_sub(at).filter(|age| *age < EXPIRE_MS) else {
        return super::unavailable(SOURCE, "快照已失效，请在 Claude Code 中更新状态栏");
    };
    let mut windows = vec![];
    for (label, minutes, window) in [
        ("5 小时", 300, sample.five_hour),
        ("7 天", 10080, sample.seven_day),
    ] {
        if let Some(w) =
            window.filter(|w| w.valid(at, minutes) && w.reset_ms.is_none_or(|ms| ms > now))
        {
            windows.push(json!({"label":label,"usedPercent":w.used,"resetsAt":w.reset_ms}));
        }
    }
    if windows.is_empty() {
        return super::unavailable(
            SOURCE,
            "状态栏未提供有效的订阅额度，请在 Claude Code 中发送消息后刷新",
        );
    }
    let stale = age >= STALE_MS;
    json!({"source":SOURCE,"observedAt":at,"windows":windows,
        "status":if stale{"stale"}else{"ok"},
        "detail":if stale{"状态栏快照已超过 5 分钟，无法核验当前账号"}else{"最近一次状态栏快照，无法核验当前账号"}})
}

pub(crate) fn status_line() {
    let sample = sample(std::io::stdin().lock(), crate::current_timestamp_ms());
    if let Ok(home) = crate::get_home_dir() {
        let _ = save(&home, &sample);
    }
    if !std::env::args_os().any(|a| a == "--quiet") {
        let _ = writeln!(std::io::stdout().lock(), "{}", summary(&sample));
    }
}
pub(super) fn read() -> Value {
    project(
        crate::get_home_dir().ok().and_then(|home| load(&home)),
        crate::current_timestamp_ms(),
    )
}
