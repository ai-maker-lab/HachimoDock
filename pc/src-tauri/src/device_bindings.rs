//! Keep the original binding array readable by older desktops. The exclusion
//! file is authoritative until an explicit rebind has durably written its row.
use super::{ensure_private_directory, upsert_device_binding, DeviceBinding};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::Path,
    sync::{Mutex, RwLock},
};

pub(super) const MANUAL_REQUIRED: &str = "device_binding_manual_required";
// Production has one native runtime owner (the USB journal lock). Serialize
// its background handshake, setup and unbind commands, including profile changes.
pub(super) static WRITERS: Mutex<()> = Mutex::new(());
static EXCLUDED: RwLock<Option<BTreeSet<String>>> = RwLock::new(None);

// Separate from WRITERS, which also covers profile changes. Reads never
// acquire that outer lock while the bridge runtime holds its lifecycle lock.
static FILE_IO: RwLock<()> = RwLock::new(());

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviousFile {
    bindings: Vec<DeviceBinding>,
    excluded_boards: BTreeSet<String>,
}

pub(super) struct BindingFile {
    pub bindings: Vec<DeviceBinding>,
    excluded_boards: BTreeSet<String>,
    persisted_exclusions: BTreeSet<String>,
    needs_repair: bool,
}

fn read_optional(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let parent = path.parent().ok_or("绑定文件目录无效")?;
    ensure_private_directory(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut temp, value).map_err(|e| e.to_string())?;
    temp.flush()
        .and_then(|()| temp.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    #[cfg(windows)]
    persist_windows(temp, path)?;
    #[cfg(not(windows))]
    temp.persist(path).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    fs::File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| e.to_string())?;
    Ok(())
}

// File data was flushed above. Wait for the replacement itself before the
// next phase can lift an exclusion. tempfile::persist omits WRITE_THROUGH.
#[cfg(windows)]
fn persist_windows(temp: tempfile::NamedTempFile, path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    };
    // keep() clears Windows' temporary file attribute.
    let (file, old) = temp.keep().map_err(|e| e.to_string())?;
    drop(file);
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let from = wide(&old);
    let to = wide(path);
    // Both NUL-terminated paths outlive this synchronous Win32 call.
    if unsafe {
        MoveFileExW(
            from.as_ptr(),
            to.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        let error = std::io::Error::last_os_error();
        let _ = fs::remove_file(old);
        return Err(error.to_string());
    }
    Ok(())
}

impl BindingFile {
    pub fn read(path: &Path) -> Result<Self, String> {
        let _guard = FILE_IO.read().map_err(|_| "设备绑定读取不可用")?;
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Disk {
            Legacy(Vec<DeviceBinding>),
            WithExclusions(PreviousFile),
        }
        let sidecar = path.with_file_name("device-binding-exclusions.json");
        let persisted_exclusions: BTreeSet<String> = read_optional(&sidecar)?
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()
            .map_err(|e| format!("解析解绑记录失败: {e}"))?
            .unwrap_or_default();
        let mut excluded_boards = persisted_exclusions.clone();
        let disk = read_optional(path)?
            .map(|bytes| serde_json::from_slice::<Disk>(&bytes))
            .transpose()
            .map_err(|e| format!("解析绑定数据失败: {e}"))?;
        let (mut bindings, mut needs_repair) = match disk {
            Some(Disk::Legacy(rows)) => (rows, false),
            Some(Disk::WithExclusions(old)) => {
                excluded_boards.extend(old.excluded_boards);
                (old.bindings, true)
            }
            None => (vec![], false),
        };
        let count = bindings.len();
        bindings.retain(|row| !excluded_boards.contains(&row.board_device_id));
        needs_repair |= bindings.len() != count;
        Ok(Self {
            bindings,
            excluded_boards,
            persisted_exclusions,
            needs_repair,
        })
    }

    // Called before any background workers start. Also reconciles stale rows
    // written by an older client that did not know about explicit unbinds.
    pub fn initialize(path: &Path) -> Result<(), String> {
        let file = Self::read(path)?;
        if file.needs_repair {
            file.commit(path)?;
        } else {
            file.publish_exclusions();
        }
        Ok(())
    }

    pub fn save(&mut self, binding: DeviceBinding, automatic: bool) -> Result<bool, String> {
        if binding.board_device_id.trim().is_empty() {
            return Err("设备身份为空".into());
        }
        if automatic && self.excluded_boards.contains(&binding.board_device_id) {
            return Err(MANUAL_REQUIRED.into());
        }
        let restored = self.excluded_boards.remove(&binding.board_device_id);
        upsert_device_binding(&mut self.bindings, binding);
        Ok(restored)
    }

    pub fn forget(&mut self, board: &str) {
        self.bindings.retain(|entry| entry.board_device_id != board);
        self.excluded_boards.insert(board.to_owned());
    }

    pub fn commit(&self, path: &Path) -> Result<(), String> {
        self.commit_with(path, write_json::<serde_json::Value>)
    }

    fn commit_with(
        &self,
        path: &Path,
        mut write: impl FnMut(&Path, &serde_json::Value) -> Result<(), String>,
    ) -> Result<(), String> {
        let _guard = FILE_IO.write().map_err(|_| "设备绑定更新不可用")?;
        let sidecar = path.with_file_name("device-binding-exclusions.json");
        // A crash can delay a manual rebind or leave a removable stale row.
        // It must never let automatic discovery restore an excluded board.
        let guarded: BTreeSet<_> = self
            .persisted_exclusions
            .union(&self.excluded_boards)
            .cloned()
            .collect();
        if guarded != self.persisted_exclusions {
            *EXCLUDED.write().unwrap_or_else(|e| e.into_inner()) = Some(guarded.clone());
            write(
                &sidecar,
                &serde_json::to_value(&guarded).map_err(|e| e.to_string())?,
            )?;
        }
        write(
            path,
            &serde_json::to_value(&self.bindings).map_err(|e| e.to_string())?,
        )?;
        if guarded != self.excluded_boards {
            write(
                &sidecar,
                &serde_json::to_value(&self.excluded_boards).map_err(|e| e.to_string())?,
            )?;
        }
        self.publish_exclusions();
        Ok(())
    }

    pub fn publish_exclusions(&self) {
        *EXCLUDED.write().unwrap_or_else(|e| e.into_inner()) = Some(self.excluded_boards.clone());
    }
}

// The serial reader also calls this on HELLO. Never read the filesystem here.
pub(super) fn background_allowed(board: &str) -> bool {
    EXCLUDED
        .read()
        .is_ok_and(|excluded| excluded.as_ref().is_some_and(|set| !set.contains(board)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn binding(board: &str) -> DeviceBinding {
        DeviceBinding {
            board_device_id: board.into(),
            desktop_device_id: "pc".into(),
            wifi_ssid: "USB(test)".into(),
            bound_at: 1,
        }
    }

    #[test]
    fn a_legacy_list_survives_unbind_restarts_and_only_manual_rebinding_clears_its_board() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device-bindings.json");
        fs::write(
            &path,
            serde_json::to_vec(&[binding("a"), binding("b")]).unwrap(),
        )
        .unwrap();
        let mut file = BindingFile::read(&path).unwrap();
        file.forget("a");
        file.commit(&path).unwrap();
        let mut restarted = BindingFile::read(&path).unwrap();
        assert_eq!(restarted.bindings.len(), 1);
        assert_eq!(restarted.bindings[0].board_device_id, "b");
        assert_eq!(
            restarted.save(binding("a"), true).unwrap_err(),
            MANUAL_REQUIRED
        );
        assert!(!restarted.save(binding("c"), true).unwrap());
        restarted.commit(&path).unwrap();
        let mut explicit = BindingFile::read(&path).unwrap();
        assert!(explicit.save(binding("a"), false).unwrap());
        explicit.commit(&path).unwrap();
        let mut reconnected = BindingFile::read(&path).unwrap();
        assert!(!reconnected.save(binding("a"), true).unwrap());
        assert_eq!(reconnected.bindings.len(), 3);
        assert!(serde_json::from_slice::<Vec<DeviceBinding>>(&fs::read(&path).unwrap()).is_ok());
    }
    fn fail_on_write(file: &BindingFile, path: &Path, step: usize) {
        let mut index = 0;
        assert!(file
            .commit_with(path, |target, value| {
                index += 1;
                if index == step {
                    return Err("injected write failure".into());
                }
                write_json(target, value)
            })
            .is_err());
    }

    #[test]
    fn interrupted_unbind_and_rebind_remain_excluded_and_retry_safely() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device-bindings.json");
        write_json(&path, &vec![binding("a"), binding("b")]).unwrap();
        let mut file = BindingFile::read(&path).unwrap();
        file.forget("a");
        fail_on_write(&file, &path, 2); // New exclusion persisted, old rows still on disk.
        assert_eq!(BindingFile::read(&path).unwrap().bindings.len(), 1);
        BindingFile::initialize(&path).unwrap();
        let old: Vec<DeviceBinding> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(old[0].board_device_id, "b");
        assert_eq!(old.len(), 1);
        let mut file = BindingFile::read(&path).unwrap();
        assert!(file.save(binding("a"), false).unwrap());
        fail_on_write(&file, &path, 2); // Row present, lifting the exclusion failed.
        let mut file = BindingFile::read(&path).unwrap();
        assert!(file.save(binding("a"), true).is_err());
        assert!(file.save(binding("a"), false).unwrap());
        file.commit(&path).unwrap();
        assert_eq!(BindingFile::read(&path).unwrap().bindings.len(), 2);
    }

    #[test]
    fn prior_object_migrates_and_repairs_rows_added_by_a_downgraded_client() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("device-bindings.json");
        write_json(
            &path,
            &serde_json::json!({"bindings":[binding("b")],"excludedBoards":["a"]}),
        )
        .unwrap();
        let old = BindingFile::read(&path).unwrap();
        fail_on_write(&old, &path, 2);
        BindingFile::initialize(&path).unwrap();
        assert_eq!(
            serde_json::from_slice::<Vec<DeviceBinding>>(&fs::read(&path).unwrap())
                .unwrap()
                .len(),
            1
        );
        write_json(&path, &vec![binding("a"), binding("b"), binding("c")]).unwrap();
        BindingFile::initialize(&path).unwrap();
        let mut file = BindingFile::read(&path).unwrap();
        assert_eq!(file.bindings.len(), 2);
        assert!(file.save(binding("a"), true).is_err());
        fs::write(
            path.with_file_name("device-binding-exclusions.json"),
            b"broken",
        )
        .unwrap();
        assert!(BindingFile::read(&path).is_err());
    }
}
