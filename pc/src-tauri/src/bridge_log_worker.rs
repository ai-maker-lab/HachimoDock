//! Managed Codex, Claude, Pi and Antigravity JSONL sources. One per private Bridge lifetime.
//! No sockets, component IPC, transcript logging or caller-selected roots.
mod antigravity;
pub(crate) mod pi;
mod projection;
mod tail;
#[cfg(test)]
mod tests;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use tail::{Cursor, BUDGET};

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Codex,
    Claude,
    Pi,
}
const MAX_PAGE: usize = 700 * 1024;
const MAX_TREE: usize = 100_000;
const MAX_TASKS: usize = 256;

#[derive(Default)]
pub(crate) struct Worker {
    codex: Option<Source>,
    claude: Option<Source>,
    pi: Option<pi::Monitor>,
    antigravity: Option<antigravity::Source>,
}
struct Source {
    root: PathBuf,
    kind: Kind,
    known: HashSet<PathBuf>,
    tracked: HashMap<PathBuf, Cursor>,
    visible: Vec<PathBuf>,
    pending: VecDeque<Task>,
    output: VecDeque<(usize, Value)>,
}
struct Task {
    path: PathBuf,
    restore: bool,
    daily: bool,
    daily_only: bool,
    baseline: bool,
    seed: bool,
}
fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}
fn root(kind: Kind) -> Option<PathBuf> {
    let from_env = |key: &str| {
        std::env::var(key)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let home = || crate::get_home_dir().ok();
    let dir = match kind {
        Kind::Codex => from_env("CLAWD_CODEX_SESSION_DIR")
            .or_else(|| from_env("CODEX_SESSION_DIR"))
            .or_else(|| {
                from_env("CLAWD_CODEX_HOME")
                    .or_else(|| from_env("CODEX_HOME"))
                    .or_else(|| home().map(|h| h.join(".codex")))
                    .map(|d| d.join("sessions"))
            }),
        Kind::Pi => from_env("PI_CODING_AGENT_DIR")
            .or_else(|| home().map(|h| h.join(".pi").join("agent")))
            .map(|dir| dir.join("sessions")),
        Kind::Claude => from_env("CLAWD_CLAUDE_PROJECTS_ROOT").or_else(|| {
            from_env("CLAUDE_HOME")
                .or_else(|| from_env("HOME"))
                .or_else(|| from_env("USERPROFILE"))
                .or_else(home)
                .map(|h| h.join(".claude").join("projects"))
        }),
    }?;
    dir.is_absolute().then_some(dir)
}
fn modified(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|v| v.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}
fn safe_relative(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().count() <= 5
        && path
            .components()
            .all(|piece| matches!(piece, Component::Normal(_)))
        && path
            .to_str()
            .is_some_and(|s| s.len() <= 4096 && !s.contains([':', '\0']))
}
fn filename_ok(kind: Kind, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !name.ends_with(".jsonl") {
        return false;
    }
    if kind == Kind::Pi {
        return path.components().count() <= 2;
    }
    if kind == Kind::Claude {
        return path.components().count() == 2;
    }
    let Some(stem) = name
        .strip_prefix("rollout-")
        .and_then(|s| s.strip_suffix(".jsonl"))
    else {
        return false;
    };
    let Some((_, id)) = stem.rsplit_once('-') else {
        return false;
    };
    if id.len() != 12 {
        return false;
    }
    let mut pieces = stem.rsplitn(2, '_');
    let Some(last) = pieces.next() else {
        return false;
    };
    let base = if uuid::Uuid::parse_str(last).is_ok() && last.len() == 36 {
        pieces.next().unwrap_or(stem)
    } else {
        stem
    };
    base.len() > 36
        && base.get(base.len() - 37..base.len() - 36) == Some("-")
        && base
            .get(base.len() - 36..)
            .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok())
}

impl Worker {
    pub(crate) fn handle(&mut self, request: Value) -> Value {
        self.try_handle(request).unwrap_or(Value::Null)
    }
    fn try_handle(&mut self, request: Value) -> Option<Value> {
        let (kind, slot) = match request["kind"].as_str()? {
            "pi" => return pi::handle(&mut self.pi, &request),
            "antigravity" => return antigravity::handle(&mut self.antigravity, &request),
            "codex" => (Kind::Codex, &mut self.codex),
            "claude" => (Kind::Claude, &mut self.claude),
            _ => return None,
        };
        let operation = request["op"].as_str()?;
        if operation == "stop" {
            *slot = None;
            return Some(json!({"rows":[],"more":false}));
        }
        if operation == "start" {
            let dir = root(kind)?;
            if Path::new(request["root"].as_str()?) != dir {
                return None;
            }
            *slot = Some(Source::new(dir, kind));
        }
        let source = slot.as_mut()?;
        if operation == "start" || operation == "poll" {
            if !source.pending.is_empty() || !source.output.is_empty() {
                return None;
            }
            source.plan(&request, operation == "start")?;
        } else if operation != "more" {
            return None;
        }
        Some(source.page())
    }
}

impl Source {
    fn new(root: PathBuf, kind: Kind) -> Self {
        Self {
            root,
            kind,
            known: HashSet::new(),
            tracked: HashMap::new(),
            visible: vec![],
            pending: VecDeque::new(),
            output: VecDeque::new(),
        }
    }
    fn checked(&self, relative: &Path) -> Option<PathBuf> {
        if !safe_relative(relative) {
            return None;
        }
        let mut path = self.root.clone();
        for part in relative.components() {
            path.push(part);
            if !plain(&fs::symlink_metadata(&path).ok()?) {
                return None;
            }
        }
        Some(path)
    }
    fn list(&self, dir: &Path, recurse: bool, result: &mut HashSet<PathBuf>) -> Option<()> {
        let base = if dir.as_os_str().is_empty() {
            self.root.clone()
        } else {
            let Some(checked) = self.checked(dir) else {
                return Some(());
            };
            checked
        };
        let Ok(entries) = fs::read_dir(&base) else {
            return Some(());
        };
        for item in entries.flatten() {
            let rel = dir.join(item.file_name());
            let Ok(ty) = item.file_type() else { continue };
            if ty.is_dir()
                && recurse
                && rel.components().count() <= if self.kind == Kind::Codex { 4 } else { 1 }
            {
                self.list(&rel, true, result)?;
            } else if ty.is_file() && safe_relative(&rel) && filename_ok(self.kind, &rel) {
                result.insert(rel);
                if result.len() > MAX_TREE {
                    return None;
                }
            }
        }
        Some(())
    }
    fn push(&mut self, value: Value) {
        let size = serde_json::to_vec(&value).map_or(0, |v| v.len() + 1);
        self.output.push_back((size, value));
    }
    fn plan(&mut self, request: &Value, bootstrap: bool) -> Option<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()?
            .as_millis() as u64;
        let today = request["day"].as_u64()?;
        let tomorrow = request["tomorrow"].as_u64()?;
        let mut found = HashSet::new();
        let mut dirty = HashSet::new();
        let full = bootstrap || request["full"] == true;
        if full {
            self.list(Path::new(""), true, &mut found)?;
        }
        if self.kind == Kind::Codex {
            for name in request["dirty"]
                .as_array()
                .into_iter()
                .flatten()
                .take(MAX_TREE)
            {
                let rel = PathBuf::from(name.as_str()?);
                if safe_relative(&rel) && filename_ok(self.kind, &rel) {
                    dirty.insert(rel);
                }
            }
            if !full {
                for dir in request["dirs"].as_array().into_iter().flatten().take(31) {
                    let relative = Path::new(dir.as_str()?);
                    if relative.components().count() == 3 {
                        self.list(relative, false, &mut found)?;
                    }
                }
                if request["recent"] != true {
                    found.retain(|path| !self.known.contains(path));
                }
            }
            found.extend(dirty.iter().cloned());
            found.extend(self.tracked.keys().cloned());
        } else if !full {
            found.extend(self.visible.iter().cloned());
        }
        // One lstat per candidate on an idle poll. Validate common parent
        // directories once here, then recheck the whole path before each open.
        let mut parents = HashSet::<PathBuf>::new();
        let mut missing = self.tracked.keys().cloned().collect::<HashSet<_>>();
        let mut files = vec![];
        for path in found {
            let parent = path.parent()?;
            if !parent.as_os_str().is_empty() && !parents.contains(parent) {
                if self.checked(parent).is_none() {
                    continue;
                }
                parents.insert(parent.to_owned());
            }
            let Ok(meta) = fs::symlink_metadata(self.root.join(&path)) else {
                continue;
            };
            if !meta.is_file() || !plain(&meta) {
                continue;
            }
            missing.remove(&path);
            let unchanged = self.tracked.get(&path).is_some_and(|c| c.unchanged(&meta));
            if unchanged && self.kind == Kind::Codex {
                continue;
            }
            files.push((path, modified(&meta), unchanged));
        }
        files.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if self.kind == Kind::Claude {
            files.truncate(200);
            self.visible = files.iter().map(|(path, _, _)| path.clone()).collect();
        }
        let mut daily_count = 0;
        for (i, (path, mtime, unchanged)) in files.into_iter().enumerate() {
            if unchanged {
                continue;
            }
            let today_file = mtime >= today && mtime < tomorrow;
            let old = now.saturating_sub(mtime) > 120_000;
            let new = !self.tracked.contains_key(&path);
            let mut task = Task {
                path,
                restore: false,
                daily: false,
                daily_only: false,
                baseline: false,
                seed: false,
            };
            if self.kind == Kind::Codex {
                let known = !self.known.insert(task.path.clone());
                task.daily = bootstrap && today_file && daily_count < 256;
                daily_count += usize::from(task.daily);
                if old && new && !dirty.contains(&task.path) {
                    if !task.daily {
                        continue;
                    }
                    task.daily_only = true;
                }
                task.restore = new && !task.daily_only && (bootstrap || known);
            } else if new {
                task.seed = bootstrap && (i == 0 || !old || today_file);
                task.baseline = !task.seed && (bootstrap || old);
            }
            self.pending.push_back(task);
        }
        for path in missing {
            if self.root.join(&path).exists() {
                continue;
            }
            self.tracked.remove(&path);
            self.push(json!({"op":"drop","key":path}));
        }
        Some(())
    }
    fn read(&mut self, task: Task) -> u64 {
        let parent = task.path.parent().unwrap_or_else(|| Path::new(""));
        if !parent.as_os_str().is_empty() && self.checked(parent).is_none() {
            return 0;
        }
        let path = self.root.join(&task.path);
        let Ok(meta) = fs::symlink_metadata(&path) else {
            return 0;
        };
        if !meta.is_file() || !plain(&meta) {
            return 0;
        }
        let size = meta.len();
        let initial = if task.seed {
            0
        } else if task.baseline {
            size
        } else if task.daily_only {
            size.saturating_sub(BUDGET)
        } else {
            size.saturating_sub(2 * BUDGET)
        };
        let budget = if task.restore { 2 * BUDGET } else { BUDGET };
        let cursor = self.tracked.entry(task.path.clone()).or_insert_with(|| {
            Cursor::new(
                initial,
                initial > 0 && !task.baseline,
                if task.seed { size } else { 0 },
            )
        });
        let previous = cursor.offset;
        let fresh = cursor.initial;
        let Ok(Some(batch)) = cursor.scan(&path, self.kind, budget, &meta) else {
            if fresh {
                self.tracked.remove(&task.path);
            }
            return 0;
        };
        let history_end = cursor.history_end;
        let offset = cursor.offset;
        let seeded = history_end > 0 && offset >= history_end;
        if seeded {
            cursor.history_end = 0;
        }
        if task.daily_only {
            self.tracked.remove(&task.path);
        }
        let mut file = json!({"op":"file","key":task.path,"reset":fresh || batch.reset,"restore":task.restore,
            "daily":task.daily,"dailyOnly":task.daily_only,"modified":modified(&meta)});
        let mut rows = Vec::new();
        let mut bytes = 0;
        for (end, record) in batch.records {
            let history = end <= history_end;
            let daily = task.daily && end > size.saturating_sub(BUDGET);
            if task.daily_only
                && !matches!(
                    record["type"].as_str(),
                    Some("session_meta" | "turn_context")
                )
                && record["payload"]["type"] != "token_count"
            {
                continue;
            }
            let row = json!([history, daily, record]);
            let len = serde_json::to_vec(&row).map_or(0, |v| v.len() + 1);
            if bytes > 256 * 1024 {
                file["events"] = Value::Array(std::mem::take(&mut rows));
                self.push(file);
                file = json!({"op":"continue"});
                bytes = 0;
            }
            rows.push(row);
            bytes += len;
        }
        file["events"] = Value::Array(rows);
        file["last"] = json!(true);
        file["seeded"] = json!(seeded);
        file["offset"] = json!(offset);
        self.push(file);
        offset.saturating_sub(previous)
    }
    fn page(&mut self) -> Value {
        let mut rows = vec![];
        let mut used = 0;
        let mut count = 0;
        let mut read = 0;
        loop {
            if let Some((len, _)) = self.output.front() {
                if !rows.is_empty() && used + *len > MAX_PAGE {
                    break;
                }
                used += *len;
                rows.push(self.output.pop_front().unwrap().1);
            } else if count < MAX_TASKS && read < 4 * 1024 * 1024 {
                let Some(task) = self.pending.pop_front() else {
                    break;
                };
                read += self.read(task);
                count += 1;
            } else {
                break;
            }
        }
        json!({"rows":rows,"more":!self.pending.is_empty() || !self.output.is_empty()})
    }
}
