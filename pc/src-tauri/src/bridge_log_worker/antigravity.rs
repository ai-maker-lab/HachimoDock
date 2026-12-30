//! Antigravity compacts transcripts in place. An offset alone cannot distinguish
//! a new turn from repeated responses in a trimmed or rewritten file.
use super::{modified, plain, tail, MAX_PAGE};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    fs,
    path::{Path, PathBuf},
};

mod projection;
#[cfg(test)]
mod tests;

const FILES: usize = 16;
const TAIL: u64 = 1024 * 1024;
const LINES: usize = 256;
type Key = [u8; 32];

struct Candidate {
    id: String,
    path: PathBuf,
    meta: fs::Metadata,
}
struct Cursor {
    id: String,
    version: tail::Version,
    keys: Vec<Key>,
}
pub(super) struct Source {
    root: PathBuf,
    started: u64,
    baseline: bool,
    tracked: VecDeque<Cursor>,
    pending: VecDeque<Candidate>,
    output: VecDeque<(usize, Value)>,
}

fn root() -> Option<PathBuf> {
    let home = ["HOME", "USERPROFILE"]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| crate::get_home_dir().ok())?;
    home.is_absolute()
        .then(|| home.join(".gemini").join("antigravity").join("brain"))
}

pub(super) fn handle(slot: &mut Option<Source>, request: &Value) -> Option<Value> {
    let op = request["op"].as_str()?;
    if op == "stop" {
        *slot = None;
        return Some(json!({"rows":[],"more":false}));
    }
    if op == "start" {
        let root = root()?;
        if Path::new(request["root"].as_str()?) != root {
            return None;
        }
        *slot = Some(Source::new(root, request["now"].as_u64()?));
    }
    let source = slot.as_mut()?;
    match op {
        "start" | "poll" if source.pending.is_empty() && source.output.is_empty() => {
            source.discover(op == "start")
        }
        "more" => {}
        _ => return None,
    }
    source.page()
}

fn directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && plain(&m))
}
fn candidate(root: &Path, id: String) -> Option<Candidate> {
    if id.is_empty()
        || id.len() > 127
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
    {
        return None;
    }
    let mut path = root.join(&id);
    if !directory(&path) {
        return None;
    }
    for part in [".system_generated", "logs"] {
        path.push(part);
        if !directory(&path) {
            return None;
        }
    }
    path.push("transcript.jsonl");
    let meta = fs::symlink_metadata(&path).ok()?;
    (meta.is_file() && plain(&meta)).then_some(Candidate { id, path, meta })
}

fn lines(bytes: &[u8], cropped: bool) -> Vec<&[u8]> {
    let mut split = bytes.split(|b| *b == b'\n');
    split.next_back(); // Wait for the final newline, including split UTF-8.
    if cropped {
        split.next();
    }
    let mut lines = split
        .rev()
        .take(LINES)
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .filter(|line| !line.iter().all(u8::is_ascii_whitespace))
        .collect::<Vec<_>>();
    lines.reverse();
    lines
}

// Match the newest surviving record and prefer the longest identical context.
// Equal matches keep the earliest position so an identical new reply survives.
fn resume(previous: &[Key], keys: &[Key]) -> usize {
    let Some(last) = previous.iter().rposition(|k| keys.contains(k)) else {
        return 0;
    };
    let mut best = 0;
    let mut offset = 0;
    for i in 0..keys.len() {
        let len = keys[..=i]
            .iter()
            .rev()
            .zip(previous[..=last].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        if len > best {
            best = len;
            offset = i + 1;
        }
    }
    offset
}

impl Source {
    pub(super) fn new(root: PathBuf, started: u64) -> Self {
        Self {
            root,
            started,
            baseline: false,
            tracked: VecDeque::new(),
            pending: VecDeque::new(),
            output: VecDeque::new(),
        }
    }
    fn discover(&mut self, baseline: bool) {
        self.baseline = baseline;
        if !directory(&self.root) {
            return;
        }
        let Ok(listing) = fs::read_dir(&self.root) else {
            return;
        };
        let mut newest = Vec::<Candidate>::new();
        for entry in listing.flatten() {
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            let Some(c) = candidate(&self.root, id) else {
                continue;
            };
            let index = newest.partition_point(|other| {
                (other.meta.modified().ok(), &other.id) <= (c.meta.modified().ok(), &c.id)
            });
            newest.insert(index, c);
            if newest.len() > FILES {
                newest.remove(0);
            }
        }
        self.pending.extend(newest.into_iter().filter(|c| {
            !self
                .tracked
                .iter()
                .any(|old| old.id == c.id && old.version == tail::version(&c.meta))
        }));
    }
    fn read(&mut self, c: Candidate, baseline: bool) -> Option<()> {
        // Recheck directory links for files queued before a page boundary.
        if !directory(&self.root) {
            return Some(());
        }
        let Some(current) = candidate(&self.root, c.id.clone()) else {
            return Some(());
        };
        let expected = tail::version(&c.meta);
        if tail::version(&current.meta) != expected {
            return Some(());
        }
        let Ok((mut file, actual)) = tail::open_plain(&c.path) else {
            return Some(());
        };
        if tail::version(&actual) != expected {
            return Some(());
        }
        let end = c.meta.len();
        let start = end.saturating_sub(TAIL);
        let Ok(bytes) = tail::read(&mut file, start.saturating_sub(1), end) else {
            return Some(());
        };
        if !file.metadata().is_ok_and(|m| tail::version(&m) == expected) {
            return Some(());
        }
        let records = lines(&bytes, start > 0);
        let mut keys = records
            .iter()
            .map(|line| Sha256::digest(line).into())
            .collect::<Vec<Key>>();
        let previous = self
            .tracked
            .iter()
            .position(|v| v.id == c.id)
            .and_then(|i| self.tracked.remove(i));
        let history = baseline || (previous.is_none() && modified(&c.meta) < self.started);
        let first = previous.as_ref().map_or(0, |p| resume(&p.keys, &keys));
        if keys.is_empty() {
            if let Some(old) = previous {
                keys = old.keys;
            }
        }
        let mut events = vec![];
        let mut size = 0;
        for line in &records[first..] {
            let Some(event) = projection::project(line) else {
                continue;
            };
            let len = serde_json::to_vec(&event).ok()?.len() + 1;
            if len > MAX_PAGE - 256 {
                return None;
            }
            if size + len > MAX_PAGE - 256 {
                self.enqueue(&c.id, history, std::mem::take(&mut events), size);
                size = 0;
            }
            events.push(event);
            size += len;
        }
        self.enqueue(&c.id, history, events, size);
        self.tracked.push_back(Cursor {
            id: c.id,
            version: expected,
            keys,
        });
        Some(())
    }
    fn enqueue(&mut self, id: &str, history: bool, events: Vec<Value>, size: usize) {
        let mut row = json!({"op":"transcript","id":id,"history":history});
        row["events"] = Value::Array(events);
        self.output.push_back((size + 256, row));
    }
    fn page(&mut self) -> Option<Value> {
        let mut size = 0;
        let mut rows = vec![];
        // Limit cold startup to four 1 MiB tails per turn to leave room
        // for other agents and permit cancellation between requests.
        let mut reads = 0;
        loop {
            if let Some((len, _)) = self.output.front() {
                if size + len > MAX_PAGE {
                    break;
                }
                size += len;
                rows.push(self.output.pop_front()?.1);
            } else if reads < 4 {
                let Some(next) = self.pending.pop_front() else {
                    break;
                };
                self.read(next, self.baseline)?;
                reads += 1;
            } else {
                break;
            }
        }
        let more = !self.pending.is_empty() || !self.output.is_empty();
        if !more {
            self.tracked
                .drain(..self.tracked.len().saturating_sub(FILES));
        }
        let mut result = json!({"more":more});
        result["rows"] = Value::Array(rows);
        Some(result)
    }
}
