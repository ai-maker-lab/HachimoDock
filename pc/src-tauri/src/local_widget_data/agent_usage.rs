//! The managed Bridge atomically replaces a single cumulative ledger. Every
//! consumer shares its numeric projection. No agent, run or session identifiers
//! are retained in the cache or exposed to the device.
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{self, File, Metadata, OpenOptions},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

// 17 bundled adapters can each retain up to 4,096 hashed turn baselines.
const LEDGER_LIMIT: u64 = 16 * 1024 * 1024;
const LEGACY_LIMIT: u64 = 4096;

#[derive(Deserialize)]
struct Agent {
    today: u64,
}

#[derive(Deserialize)]
struct Ledger {
    day: String,
    agents: BTreeMap<String, Agent>,
    windows: BTreeMap<i64, u64>,
}

#[derive(Deserialize)]
struct Totals {
    day: String,
    today: u64,
    #[serde(default)]
    windows: BTreeMap<i64, u64>,
}

impl Totals {
    fn parse(bytes: &[u8], legacy: bool) -> Option<Self> {
        let summary: Self = if legacy {
            serde_json::from_slice(bytes).ok()?
        } else {
            // Skip each private baselines object, never deserialize arbitrary
            // conversation data into a Value or use status events as deltas.
            let ledger: Ledger = serde_json::from_slice(bytes).ok()?;
            let today = ledger
                .agents
                .values()
                .try_fold(0u64, |sum, a| sum.checked_add(a.today))?;
            Self {
                day: ledger.day,
                today,
                windows: ledger.windows,
            }
        };
        (summary.day.len() == 10 && summary.windows.len() <= 256).then_some(summary)
    }

    fn at(&self, day: &str, now: i64) -> Option<(u64, u64)> {
        if self.day != day {
            return None;
        }
        // The window keeps aging while there are no events or file changes.
        let recent = self
            .windows
            .range((now.saturating_sub(59))..=now)
            .try_fold(0u64, |sum, (_, value)| sum.checked_add(*value))?;
        Some((self.today, recent))
    }
}

#[derive(PartialEq)]
struct Version {
    path: PathBuf,
    len: u64,
    modified: SystemTime,
    identity: (u64, u64),
}

fn ordinary(metadata: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        metadata.uid() == unsafe { libc::geteuid() }
            && metadata.mode() & 0o022 == 0
            && (metadata.is_dir() || metadata.nlink() == 1)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
    }
}

fn open(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

fn version(path: &Path, file: &File, limit: u64) -> Option<Version> {
    let info = file.metadata().ok()?;
    if !info.is_file() || !ordinary(&info) || info.len() > limit {
        return None;
    }
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (info.dev(), info.ino())
    };
    #[cfg(windows)]
    let identity = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut details: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut details) } == 0
            || details.nNumberOfLinks != 1
        {
            return None;
        }
        (
            u64::from(details.dwVolumeSerialNumber),
            (u64::from(details.nFileIndexHigh) << 32) | u64::from(details.nFileIndexLow),
        )
    };
    Some(Version {
        path: path.to_path_buf(),
        len: info.len(),
        modified: info.modified().ok()?,
        identity,
    })
}

#[derive(Default)]
struct Cache(Mutex<Option<(Version, Totals)>>);

impl Cache {
    fn read(&self, root: &Path, day: &str, now: i64) -> Option<(u64, u64)> {
        let mut entry = self.0.lock().ok()?;
        let dir = root.join("component-usage");
        for directory in [root, &dir] {
            let m = fs::symlink_metadata(directory).ok()?;
            if !m.is_dir() || !ordinary(&m) {
                return None;
            }
        }
        let mut path = dir.join("counts.json");
        // A damaged, stale or inaccessible ledger must never resurrect a
        // previously published snapshot. Fallback is for snapshot-only hosts.
        let (file, legacy, limit) = match open(&path) {
            Ok(file) => (file, false, LEDGER_LIMIT),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                path = dir.join("snapshot.json");
                (open(&path).ok()?, true, LEGACY_LIMIT)
            }
            Err(_) => return None,
        };
        let stamp = version(&path, &file, limit)?;
        if let Some((_, totals)) = entry.as_ref().filter(|(key, _)| key == &stamp) {
            return totals.at(day, now);
        }
        let mut bytes = Vec::with_capacity(stamp.len as usize);
        (&file).take(stamp.len + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 != stamp.len || version(&path, &file, limit)? != stamp {
            return None;
        }
        let totals = Totals::parse(&bytes, legacy)?;
        let result = totals.at(day, now);
        *entry = Some((stamp, totals));
        result
    }
}

pub(crate) fn agent_usage_counts() -> Option<(u64, u64)> {
    static CACHE: Cache = Cache(Mutex::new(None));
    let root = match std::env::var("STATUS_BRIDGE_LOCAL_STATE_DIR") {
        Ok(s) if !s.trim().is_empty() => {
            // A relative override resolves in Node's workspace, not the
            // desktop's working directory. Never substitute a different ledger.
            let path = PathBuf::from(s.trim());
            if !path.is_absolute() {
                return None;
            }
            path
        }
        Err(std::env::VarError::NotUnicode(_)) => return None,
        _ => std::env::temp_dir().join("pet-manager-bridge-state"),
    };
    let now = chrono::Local::now();
    CACHE.read(&root, &now.format("%Y-%m-%d").to_string(), now.timestamp())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const DAY: &str = "2026-03-04";
    const NOW: i64 = 1_772_596_800;
    // The Node test produces exactly this ledger through the public observer.
    const LEDGER: &[u8] = include_bytes!("../../bridge/test/fixtures/component-usage-ledger.json");
    const SNAPSHOT: &[u8] = br#"{"day":"2026-03-04","today":55,"windows":{"1772596800":3}}"#;

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("component-usage");
        fs::create_dir(&dir).unwrap();
        (root, dir)
    }

    fn replace(path: &Path, bytes: &[u8]) {
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).unwrap();
        temp.write_all(bytes).unwrap();
        temp.persist(path).unwrap();
    }

    #[test]
    fn shared_node_ledger_rolls_forward_without_another_write() {
        let (root, dir) = fixture();
        replace(&dir.join("counts.json"), LEDGER);
        let cache = Cache::default();
        let read = |s| cache.read(root.path(), DAY, NOW + s);
        assert_eq!(read(0), Some((1017, 0)));
        assert_eq!(read(1), Some((1017, 10)));
        assert_eq!(read(2), Some((1017, 17)));
        assert_eq!(read(60), Some((1017, 17)));
        assert_eq!(read(61), Some((1017, 7)));
        assert_eq!(read(62), Some((1017, 0)));
        assert_eq!(cache.read(root.path(), "2026-03-05", NOW + 86400), None);
    }

    #[test]
    fn independent_readers_share_atomic_versions_not_timestamps_or_paths() {
        let (root, dir) = fixture();
        let file = dir.join("counts.json");
        replace(&file, LEDGER);
        let cache = Cache::default();
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    assert_eq!(cache.read(root.path(), DAY, NOW + 2), Some((1017, 17)));
                    assert_eq!(cache.read(root.path(), DAY, NOW + 62), Some((1017, 0)));
                });
            }
        });
        let next = std::str::from_utf8(LEDGER).unwrap().replace("1010", "2020");
        replace(&file, next.as_bytes());
        assert_eq!(cache.read(root.path(), DAY, NOW + 2), Some((2027, 17)));
        let (other, other_dir) = fixture();
        replace(&other_dir.join("counts.json"), LEDGER);
        assert_eq!(cache.read(other.path(), DAY, NOW + 2), Some((1017, 17)));
    }

    #[test]
    fn broken_or_outdated_ledgers_do_not_reanimate_an_old_snapshot() {
        let (root, dir) = fixture();
        let file = dir.join("counts.json");
        let cache = Cache::default();
        replace(&dir.join("snapshot.json"), SNAPSHOT);
        assert_eq!(cache.read(root.path(), DAY, NOW), Some((55, 3)));
        replace(&file, LEDGER);
        assert_eq!(cache.read(root.path(), DAY, NOW), Some((1017, 0)));
        for bad in [
            r#"{"day":"2026-03-04","agents":{"x":{"today":-1}},"windows":{}}"#,
            r#"{"day":"2026-03-03","agents":{"x":{"today":91}},"windows":{}}"#,
            r#"{"day":"2026-03-04","agents":{"x":{"today":18446744073709551615},"y":{"today":1}},"windows":{}}"#,
            r#"{"day":"2026-03-04","agents":{},"windows":{"private":1}}"#,
            "{",
        ] {
            replace(&file, bad.as_bytes());
            assert_eq!(cache.read(root.path(), DAY, NOW), None);
        }
        File::create(&file)
            .unwrap()
            .set_len(LEDGER_LIMIT + 1)
            .unwrap();
        assert_eq!(cache.read(root.path(), DAY, NOW), None);
    }

    #[cfg(unix)]
    #[test]
    fn neither_links_nor_shared_writable_roots_supply_telemetry() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let (root, dir) = fixture();
        let private = root.path().join("private");
        replace(&private, LEDGER);
        let file = dir.join("counts.json");
        let cache = Cache::default();
        symlink(&private, &file).unwrap();
        assert_eq!(cache.read(root.path(), DAY, NOW), None);
        fs::remove_file(&file).unwrap();
        fs::hard_link(private, &file).unwrap();
        assert_eq!(cache.read(root.path(), DAY, NOW), None);
        replace(&file, LEDGER);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o777)).unwrap();
        assert_eq!(cache.read(root.path(), DAY, NOW), None);
    }
}
