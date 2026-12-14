//! Recover only uploads registered by this app. A live upload owns an OS lock from
//! reservation (before the WebView writes bytes) through manifest publication.
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};
use tauri::Manager;

const OWNER_DIR: &str = ".family-edit-owners";
const OWNER_MAGIC: &str = "HachimiDock family upload v1\n";
type Active = HashMap<(PathBuf, uuid::Uuid), File>;
fn active() -> &'static Mutex<Active> {
    static ACTIVE: OnceLock<Mutex<Active>> = OnceLock::new();
    ACTIVE.get_or_init(Mutex::default)
}

fn owner_path(dir: &Path, id: uuid::Uuid) -> PathBuf {
    dir.join("videos").join(OWNER_DIR).join(id.to_string())
}
fn candidate_paths(dir: &Path, id: uuid::Uuid) -> [PathBuf; 2] {
    [
        dir.join("videos").join(format!(".upload-{id}")),
        dir.join("videos").join(format!("edit-{id}.mp4")),
    ]
}

fn local_dir(home: &Path, appearance: &str) -> io::Result<PathBuf> {
    let appearance = crate::validate_appearance_id(appearance).map_err(io::Error::other)?;
    let root = home.join("custom-appearances");
    let dir = root.join(appearance);
    if appearance.eq_ignore_ascii_case("builtin-terrier")
        || !root.symlink_metadata()?.is_dir()
        || !dir.symlink_metadata()?.is_dir()
        || !dir.join("videos").symlink_metadata()?.is_dir()
    {
        return Err(io::Error::other("形象目录无效"));
    }
    Ok(dir)
}

pub(super) fn reserve(home: &Path, appearance: &str, id: uuid::Uuid) -> io::Result<()> {
    let dir = local_dir(home, appearance)?;
    let owner = owner_path(&dir, id);
    let folder = owner.parent().unwrap();
    fs::create_dir_all(folder)?;
    if !folder.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("暂存目录无效"));
    }
    for path in candidate_paths(&dir, id) {
        if path.symlink_metadata().is_ok() {
            return Err(io::Error::other("候选文件已存在"));
        }
    }
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&owner)?;
    file.try_lock().map_err(io::Error::other)?;
    file.write_all(OWNER_MAGIC.as_bytes())?;
    file.sync_all()?;
    active()
        .lock()
        .map_err(|_| io::Error::other("候选文件状态不可用"))?
        .insert((dir, id), file);
    Ok(())
}

pub(super) fn take(dir: &Path, id: uuid::Uuid) -> Option<File> {
    active().lock().ok()?.remove(&(dir.to_owned(), id))
}

pub(super) fn record_digest(owner: &mut File, candidate: &Path) -> Result<(), String> {
    let digest = super::p4_file_sha256_hex(candidate)?;
    owner
        .seek(io::SeekFrom::End(0))
        .and_then(|_| owner.write_all(digest.as_bytes()))
        .and_then(|_| owner.sync_all())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn reserve_appearance_upload(
    app: tauri::AppHandle,
    appearance_id: String,
    candidate_id: String,
) -> Result<(), String> {
    let home = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::parse_str(&candidate_id).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        reserve(&home, &appearance_id, id).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(crate) async fn abandon_appearance_upload(
    app: tauri::AppHandle,
    appearance_id: String,
    candidate_id: String,
) -> Result<(), String> {
    let home = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let id = uuid::Uuid::parse_str(&candidate_id).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let dir = local_dir(&home, &appearance_id)?;
        // edit_source takes this lock before publishing. A lost IPC response can
        // never discard a candidate already adopted by that command.
        if let Some(owner) = take(&dir, id) {
            let staging = candidate_paths(&dir, id)[0].clone();
            match fs::remove_file(staging) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            drop(owner);
            fs::remove_file(owner_path(&dir, id))?;
        }
        Ok::<_, io::Error>(())
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

fn reference_key(path: &Path) -> String {
    let s = path.to_string_lossy();
    if cfg!(any(windows, target_os = "macos")) {
        s.to_lowercase()
    } else {
        s.into_owned()
    }
}

fn references(home: &Path) -> io::Result<HashSet<String>> {
    let scope = home.canonicalize()?;
    let mut refs = HashSet::new();
    for entry in fs::read_dir(home.join("custom-appearances"))? {
        let entry = entry?;
        // A linked directory may own references which we cannot safely enumerate.
        if entry.file_type()?.is_symlink() {
            return Err(io::Error::other("存在链接形象目录"));
        }
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let manifest_path = entry.path().join("manifest.json");
        let canonical = match manifest_path.canonicalize() {
            Ok(path) if path.starts_with(&scope) => path,
            Ok(_) => return Err(io::Error::other("形象清单超出本机数据目录")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let v: serde_json::Value = serde_json::from_slice(&fs::read(canonical)?)?;
        let families = v["families"]
            .as_array()
            .ok_or_else(|| io::Error::other("形象清单缺少动作列表"))?;
        let paths = families
            .iter()
            .flat_map(|f| [f["videoPath"].as_str(), f["audioPath"].as_str()])
            .chain([
                v["source_image"].as_str(),
                v["original_image"].as_str(),
                v["source_preview"].as_str(),
            ])
            .flatten();
        for path in paths {
            match home.join(path).canonicalize() {
                Ok(path) => {
                    refs.insert(reference_key(&path));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
    }
    Ok(refs)
}

// No filename-only ownership guesses. Unknown/corrupt records, changed committed
// content, open files and references held by other appearances survive cleanup.
fn reclaim(
    home: &Path,
    dir: &Path,
    id: uuid::Uuid,
    earlier: Option<&HashSet<String>>,
) -> io::Result<()> {
    let owner = owner_path(dir, id);
    if !owner.symlink_metadata()?.is_file() {
        return Ok(());
    }
    let mut lease = OpenOptions::new().read(true).write(true).open(&owner)?;
    if lease.try_lock().is_err() {
        return Ok(());
    }
    let mut receipt = String::new();
    (&mut lease).take(128).read_to_string(&mut receipt)?;
    let Some(digest) = receipt.strip_prefix(OWNER_MAGIC) else {
        return Ok(());
    };
    if !(digest.is_empty() || (digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())))
    {
        return Ok(());
    }
    let [stage, video] = candidate_paths(dir, id);
    let mut candidates = Vec::new();
    for path in [&stage, &video] {
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let key = reference_key(&path.canonicalize()?);
        if !meta.is_file() || earlier.is_some_and(|refs| refs.contains(&key)) {
            return Ok(());
        }
        candidates.push(key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() > 1 {
                return Ok(());
            }
        }
        if path == &video && digest.is_empty() {
            return Ok(());
        }
        if !digest.is_empty()
            && super::p4_file_sha256_hex(path).map_err(io::Error::other)? != digest
        {
            return Ok(());
        }
    }
    // An earlier scan may have observed the old manifest immediately before
    // another process published this candidate and released the owner lock.
    if !candidates.is_empty() {
        let current = references(home)?;
        if candidates.iter().any(|key| current.contains(key)) {
            return Ok(());
        }
    }
    for path in [stage, video] {
        if let Err(e) = fs::remove_file(path) {
            if e.kind() != io::ErrorKind::NotFound {
                return Err(e);
            }
        }
    }
    drop(lease);
    fs::remove_file(owner)
}

pub(super) fn retire_previous(home: &Path, dir: &Path, path: &str, prefix: &str) {
    let id = path
        .strip_prefix(prefix)
        .and_then(|s| s.strip_prefix("edit-"))
        .and_then(|s| s.strip_suffix(".mp4"))
        .and_then(|s| uuid::Uuid::parse_str(s).ok());
    if let Some(id) = id {
        if owner_path(dir, id).is_file() {
            let _ = reclaim(home, dir, id, None);
        }
    }
}

pub(crate) fn recover(home: &Path) -> io::Result<()> {
    let gallery = home.join("custom-appearances");
    if !gallery.symlink_metadata()?.is_dir() {
        return Ok(());
    }
    let mut refs = None;
    for entry in fs::read_dir(&gallery)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Ok(dir) = local_dir(home, &name) else {
            continue;
        };
        let owners = dir.join("videos").join(OWNER_DIR);
        if !owners.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        for file in fs::read_dir(owners)? {
            let file = file?;
            let file_name = file.file_name();
            let Some(id) = file_name
                .to_str()
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
            else {
                continue;
            };
            if refs.is_none() {
                refs = Some(references(home)?);
            }
            let _ = reclaim(home, &dir, id, refs.as_ref());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webview_can_write_only_the_expected_hidden_uploads() {
        use tauri::scope::fs::Pattern;

        let capability: serde_json::Value =
            serde_json::from_str(include_str!("../../capabilities/default.json")).unwrap();
        let permissions = capability["permissions"].as_array().unwrap();
        // Match tauri-plugin-fs's union of global and command scopes, with
        // Tauri's Unix glob options even when this regression runs on Windows.
        let matches = |scope: &str, path: &Path| {
            permissions
                .iter()
                .filter(|p| p["identifier"] == scope)
                .flat_map(|p| p["allow"].as_array().unwrap())
                .any(|rule| {
                    Pattern::new(rule["path"].as_str().unwrap())
                        .unwrap()
                        .matches_path_with(
                            path,
                            glob::MatchOptions {
                                require_literal_separator: true,
                                require_literal_leading_dot: true,
                                ..Default::default()
                            },
                        )
                })
        };
        let can_write =
            |path: &Path| matches("fs:scope", path) || matches("fs:allow-write-file", path);
        let dir = Path::new("$APPLOCALDATA/custom-appearances/pet");
        let id = uuid::Uuid::new_v4();
        let [stage, video] = candidate_paths(dir, id);
        assert!(can_write(&video));
        assert!(can_write(&dir.join("manifest.json")));
        assert!(!matches("fs:scope", &stage));
        assert!(can_write(&stage));
        for blocked in [
            owner_path(dir, id),
            dir.join("videos/.upload-invalid"),
            dir.join(format!("videos/.upload-{id}.bak")),
            dir.join(format!("videos/subdir/.upload-{id}")),
            dir.join(format!(".upload-{id}")),
            dir.join(format!("nested/videos/.upload-{id}")),
            dir.join(format!("videos/.upload-{}", uuid::Uuid::nil())),
            Path::new("$APPLOCALDATA/other/pet/videos").join(format!(".upload-{id}")),
        ] {
            assert!(!can_write(&blocked), "{blocked:?}");
        }
    }

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("custom-appearances/pet");
        fs::create_dir_all(dir.join("videos")).unwrap();
        fs::write(dir.join("manifest.json"), br#"{"families":[]}"#).unwrap();
        (temp, dir)
    }
    fn written(home: &Path, dir: &Path, data: &[u8]) -> (uuid::Uuid, PathBuf, File) {
        let id = uuid::Uuid::new_v4();
        reserve(home, "pet", id).unwrap();
        let [stage, video] = candidate_paths(dir, id);
        fs::write(&stage, data).unwrap();
        let mut lease = take(dir, id).unwrap();
        record_digest(&mut lease, &stage).unwrap();
        fs::rename(stage, &video).unwrap();
        (id, video, lease)
    }

    #[test]
    fn interrupted_upload_is_reclaimed_only_after_its_owner_exits() {
        let (home, dir) = fixture();
        let id = uuid::Uuid::new_v4();
        reserve(home.path(), "pet", id).unwrap();
        let [stage, _] = candidate_paths(&dir, id);
        fs::write(&stage, b"incomplete").unwrap();
        recover(home.path()).unwrap();
        assert!(stage.exists());
        drop(take(&dir, id));
        recover(home.path()).unwrap();
        assert!(!stage.exists());
        assert!(!owner_path(&dir, id).exists());
        recover(home.path()).unwrap();
    }
    #[test]
    fn cross_appearance_sources_changed_files_and_unknown_files_survive_recovery() {
        let (home, dir) = fixture();
        let (id, video, lease) = written(home.path(), &dir, b"original");
        let other = dir.with_file_name("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(
            other.join("manifest.json"),
            serde_json::to_vec(&serde_json::json!({
                "families":[{"videoPath":video.strip_prefix(home.path()).unwrap()}]
            }))
            .unwrap(),
        )
        .unwrap();
        drop(lease);
        // Simulate a stale scan that predates publication.
        reclaim(home.path(), &dir, id, Some(&HashSet::new())).unwrap();
        assert!(video.exists());
        fs::write(other.join("manifest.json"), b"{").unwrap();
        assert!(recover(home.path()).is_err());
        assert!(video.exists());
        fs::write(other.join("manifest.json"), br#"{"families":[]}"#).unwrap();
        fs::write(&video, b"modified locally").unwrap();
        let unknown = candidate_paths(&dir, uuid::Uuid::new_v4())[1].clone();
        fs::write(&unknown, b"not app owned").unwrap();
        recover(home.path()).unwrap();
        assert!(video.exists());
        assert!(unknown.exists());
        fs::write(&video, b"original").unwrap();
        recover(home.path()).unwrap();
        assert!(!video.exists());
        assert!(unknown.exists());
    }
    #[test]
    fn killed_uploader_releases_claim_and_startup_recovers_partial_bytes() {
        const CHILD: &str = "HACHIMI_TEST_CRASHED_UPLOAD_HOME";
        if let Some(home) = std::env::var_os(CHILD) {
            let home = PathBuf::from(home);
            let dir = home.join("custom-appearances/pet");
            let id = uuid::Uuid::new_v4();
            reserve(&home, "pet", id).unwrap();
            fs::write(&candidate_paths(&dir, id)[0], b"partial").unwrap();
            fs::write(home.join("ready"), id.to_string()).unwrap();
            // Parent terminates the process without allowing Rust destructors to run.
            std::thread::sleep(std::time::Duration::from_secs(10));
            return;
        }
        let (home, dir) = fixture();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "usb_serial::appearance_uploads::tests::killed_uploader_releases_claim_and_startup_recovers_partial_bytes"])
            .env(CHILD, home.path()).stdout(std::process::Stdio::null()).spawn().unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        let id = loop {
            if let Some(id) = fs::read_to_string(home.path().join("ready"))
                .ok()
                .and_then(|s| uuid::Uuid::parse_str(&s).ok())
            {
                break id;
            }
            if child.try_wait().unwrap().is_some() || std::time::Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                panic!("uploader did not start");
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        };
        let stage = candidate_paths(&dir, id)[0].clone();
        recover(home.path()).unwrap();
        let remained_while_active = stage.exists();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(remained_while_active);
        recover(home.path()).unwrap();
        assert!(!stage.exists());
        assert!(!owner_path(&dir, id).exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_open_file_without_delete_sharing_is_retried_after_close() {
        use std::os::windows::fs::OpenOptionsExt;
        let (home, dir) = fixture();
        let (id, video, lease) = written(home.path(), &dir, b"confirmed content");
        drop(lease);
        let reader = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&video)
            .unwrap();
        recover(home.path()).unwrap();
        assert!(video.exists());
        assert!(owner_path(&dir, id).exists());
        drop(reader);
        recover(home.path()).unwrap();
        assert!(!video.exists());
    }
}
