//! Safe synchronization of the bundled PetUI skill with existing agent homes.
use super::{SkillInstallEntry, SKILL_NAME};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const RECEIPT: &str = ".hachimo-petui-v1";

// One immutable snapshot per sync, never a persistent mtime cache. On a miss
// install exactly the bytes we compared, without reopening the source tree.
enum PetuiSkillEntry {
    Directory,
    File(Vec<u8>, fs::Permissions),
}

#[derive(Default)]
pub(super) struct PetuiSkill(std::collections::BTreeMap<PathBuf, PetuiSkillEntry>);

impl PetuiSkill {
    fn ordinary(meta: &fs::Metadata) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return false;
            }
        }
        meta.is_dir() || meta.is_file()
    }

    fn unchanged(path: &Path, before: &fs::Metadata) -> std::io::Result<()> {
        let after = fs::symlink_metadata(path)?;
        let mut same = Self::ordinary(&after)
            && before.file_type() == after.file_type()
            && before.len() == after.len()
            && before.modified()? == after.modified()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            same &= (
                before.dev(),
                before.ino(),
                before.ctime(),
                before.ctime_nsec(),
            ) == (after.dev(), after.ino(), after.ctime(), after.ctime_nsec());
        }
        #[cfg(windows)]
        {
            same &= before.created()? == after.created()?;
        }
        if same {
            Ok(())
        } else {
            Err(std::io::Error::other("PetUI Skill 文件在同步时发生变化"))
        }
    }

    fn read_file(path: &Path, expected: Option<usize>) -> std::io::Result<Option<PetuiSkillEntry>> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            };
            options
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .share_mode(FILE_SHARE_READ);
        }
        let file = options.open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || !Self::ordinary(&meta) {
            return Err(std::io::Error::other("PetUI Skill 要求普通文件"));
        }
        // Reject a large replacement by length before allocating its contents.
        if expected.is_some_and(|n| meta.len() != n as u64) {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        (&file)
            .take(meta.len().saturating_add(1))
            .read_to_end(&mut bytes)?;
        Self::unchanged(path, &meta)?;
        if bytes.len() as u64 != meta.len() {
            return Err(std::io::Error::other("PetUI Skill 文件长度发生变化"));
        }
        Ok(Some(PetuiSkillEntry::File(bytes, meta.permissions())))
    }

    fn walk(
        root: &Path,
        relative: &Path,
        strict: bool,
        visit: &mut impl FnMut(&Path, &Path, bool) -> std::io::Result<bool>,
    ) -> std::io::Result<bool> {
        // A trailing slash would cause lstat to follow a root directory link.
        let dir = if relative.as_os_str().is_empty() {
            root.to_owned()
        } else {
            root.join(relative)
        };
        let before = fs::symlink_metadata(&dir)?;
        if !before.is_dir() || !Self::ordinary(&before) {
            return Ok(false);
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name();
            if !strict
                && (name == "__pycache__"
                    || name == ".DS_Store"
                    || Path::new(&name).extension().is_some_and(|ext| ext == "pyc"))
            {
                continue;
            }
            let kind = entry.file_type()?;
            let child = relative.join(name);
            if !(kind.is_dir() || kind.is_file())
                || !visit(&child, &entry.path(), kind.is_dir())?
                || (kind.is_dir() && !Self::walk(root, &child, strict, visit)?)
            {
                return Ok(false);
            }
        }
        Self::unchanged(&dir, &before)?;
        Ok(true)
    }

    pub(super) fn capture(root: &Path) -> std::io::Result<Self> {
        Self::snapshot(root, false)
    }

    fn snapshot(root: &Path, strict: bool) -> std::io::Result<Self> {
        let mut remaining = 64 * 1024 * 1024u64;
        let mut snapshot = Self::default();
        let valid = Self::walk(root, Path::new(""), strict, &mut |relative, path, dir| {
            if relative == Path::new(RECEIPT) {
                return Ok(strict && !dir);
            }
            if strict && !dir {
                let len = fs::symlink_metadata(path)?.len();
                let Some(left) = remaining.checked_sub(len) else {
                    return Ok(false);
                };
                remaining = left;
            }
            let item = if dir {
                PetuiSkillEntry::Directory
            } else {
                Self::read_file(path, None)?.ok_or(std::io::ErrorKind::InvalidData)?
            };
            Ok(snapshot.0.insert(relative.to_owned(), item).is_none())
        })?;
        if !valid {
            return Err(std::io::Error::other("PetUI Skill 包含链接或异常条目"));
        }
        Ok(snapshot)
    }

    pub(super) fn matches(&self, root: &Path) -> std::io::Result<bool> {
        let mut count = 0;
        let valid = Self::walk(root, Path::new(""), false, &mut |relative, path, dir| {
            if relative == Path::new(RECEIPT) {
                return Ok(!dir);
            }
            count += 1;
            Ok(match self.0.get(relative) {
                Some(PetuiSkillEntry::Directory) => dir,
                Some(PetuiSkillEntry::File(bytes, _)) if !dir => {
                    matches!(Self::read_file(path, Some(bytes.len()))?,
                        Some(PetuiSkillEntry::File(actual, _)) if actual == *bytes)
                }
                _ => false,
            })
        })?;
        Ok(valid && count == self.0.len())
    }

    // The receipt belongs to these exact bytes, not to the directory name.
    // Include empty directories and length-prefix both paths and file contents.
    fn digest(&self) -> [u8; 32] {
        let mut hash = Sha256::new();
        for (path, item) in &self.0 {
            let name = path.as_os_str().as_encoded_bytes();
            hash.update((name.len() as u64).to_le_bytes());
            hash.update(name);
            match item {
                PetuiSkillEntry::Directory => hash.update([0]),
                PetuiSkillEntry::File(data, _) => {
                    hash.update([1]);
                    hash.update((data.len() as u64).to_le_bytes());
                    hash.update(data);
                }
            }
        }
        hash.finalize().into()
    }

    // Only discard recognizable CPython build products paired with a
    // bundled source. A custom file, a lone .pyc, or any link still prevents
    // replacement, including inside a directory named __pycache__.
    fn without_bytecode(mut self) -> Self {
        let mut ignored = Vec::new();
        for (path, entry) in &self.0 {
            let Some(parent) = path.parent() else {
                continue;
            };
            if parent.file_name().is_none_or(|name| name != "__pycache__") {
                continue;
            }
            let PetuiSkillEntry::File(bytes, _) = entry else {
                continue;
            };
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some((stem, tag)) = name
                .strip_suffix(".pyc")
                .and_then(|n| n.rsplit_once(".cpython-"))
            else {
                continue;
            };
            let version = tag
                .strip_suffix(".opt-1")
                .or_else(|| tag.strip_suffix(".opt-2"))
                .unwrap_or(tag);
            if !stem.is_empty()
                && (2..=3).contains(&version.len())
                && version.bytes().all(|b| b.is_ascii_digit())
                && bytes.len() > 16
                && &bytes[2..4] == b"\r\n"
                && matches!(
                    self.0.get(&parent.with_file_name(format!("{stem}.py"))),
                    Some(PetuiSkillEntry::File(..))
                )
            {
                ignored.push(path.clone());
                ignored.push(parent.to_owned());
            }
        }
        for path in ignored {
            self.0.remove(&path);
        }
        self
    }

    fn differences(&self, root: &Path) -> std::io::Result<String> {
        let current = Self::snapshot(root, true)?.without_bytecode();
        let paths = current
            .0
            .keys()
            .chain(self.0.keys())
            .collect::<std::collections::BTreeSet<_>>();
        let changed = paths
            .into_iter()
            .filter(|path| match (self.0.get(*path), current.0.get(*path)) {
                (Some(PetuiSkillEntry::Directory), Some(PetuiSkillEntry::Directory)) => false,
                (Some(PetuiSkillEntry::File(a, _)), Some(PetuiSkillEntry::File(b, _))) => a != b,
                _ => true,
            })
            .take(5)
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>();
        Ok(if changed.is_empty() {
            String::new()
        } else {
            format!(
                "。与随包版本不同的文件（最多列出 5 项） {}",
                changed.join("、")
            )
        })
    }

    fn managed(root: &Path) -> std::io::Result<bool> {
        let meta = fs::symlink_metadata(root)?;
        if !meta.is_dir() || !Self::ordinary(&meta) {
            return Ok(false);
        }
        let path = root.join(RECEIPT);
        if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && Self::ordinary(&m)) {
            return Ok(false);
        }
        let Some(PetuiSkillEntry::File(bytes, _)) = Self::read_file(&path, Some(32))? else {
            return Ok(false);
        };
        // Scan and bound the entire directory before filtering build products.
        Ok(Self::snapshot(root, true)?
            .without_bytecode()
            .digest()
            .as_slice()
            == bytes)
    }

    fn stage(&self, root: &Path) -> std::io::Result<u32> {
        let mut count = 0;
        // BTreeMap orders every directory before its descendants.
        for (relative, entry) in &self.0 {
            let path = root.join(relative);
            match entry {
                PetuiSkillEntry::Directory => fs::create_dir(path)?,
                PetuiSkillEntry::File(bytes, mode) => {
                    let mut file = fs::File::create_new(path)?;
                    file.write_all(bytes)?;
                    file.set_permissions(mode.clone())?;
                    count += 1;
                }
            }
        }
        fs::File::create_new(root.join(RECEIPT))?.write_all(&self.digest())?;
        Ok(count)
    }
}

pub(super) fn install_skill_into_agent(
    snapshot: &PetuiSkill,
    agent_home: &std::path::Path,
    agent_label: &str,
) -> Result<SkillInstallEntry, String> {
    if fs::symlink_metadata(agent_home).is_ok_and(|m| !m.is_dir() || !PetuiSkill::ordinary(&m)) {
        return Err("已保留链接或异常的 Agent 目录".into());
    }
    let skills_root = agent_home.join("skills");
    std::fs::create_dir_all(&skills_root).map_err(|e| format!("create skills root: {}", e))?;
    let meta = fs::symlink_metadata(&skills_root).map_err(|e| e.to_string())?;
    if !meta.is_dir() || !PetuiSkill::ordinary(&meta) {
        return Err("PetUI Skill 安装目录不能是链接".into());
    }
    let dst = skills_root.join(SKILL_NAME);
    let previous = match fs::symlink_metadata(&dst) {
        Ok(meta) => Some(meta),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let has_previous = previous.is_some();
    if previous.as_ref().is_some_and(|meta| meta.is_dir())
        && snapshot.matches(&dst).map_err(|e| e.to_string())?
    {
        return Ok(SkillInstallEntry {
            agent: agent_label.into(),
            home_dir: agent_home
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?")
                .into(),
            target_path: dst.display().to_string(),
            file_count: 0,
            overwrote: false,
        });
    }
    if has_previous && !PetuiSkill::managed(&dst).unwrap_or(false) {
        let detail = snapshot.differences(&dst).unwrap_or_default();
        return Err(format!(
            "已保留未托管或有本地改动的 PetUI Skill，未覆盖任何文件{detail}"
        ));
    }
    let overwrote = has_previous;
    let operation_id = uuid::Uuid::new_v4();
    let staging = skills_root.join(format!(".{SKILL_NAME}.install-{operation_id}"));
    let backup = skills_root.join(format!(".{SKILL_NAME}.backup-{operation_id}"));
    fs::create_dir(&staging).map_err(|e| format!("创建临时目录失败: {e}"))?;
    let file_count = match snapshot.stage(&staging) {
        Ok(count) => count,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("拷贝到临时目录失败: {error}"));
        }
    };
    if has_previous {
        std::fs::rename(&dst, &backup).map_err(|error| {
            let _ = std::fs::remove_dir_all(&staging);
            format!("备份旧 skill 目录失败: {error}")
        })?;
    }
    if has_previous && !PetuiSkill::managed(&backup).unwrap_or(false) {
        let _ = fs::remove_dir_all(&staging);
        fs::rename(&backup, &dst)
            .map_err(|_| format!("同步时旧目录变化，已保留到 {}", backup.display()))?;
        return Err("同步时检测到本地改动，已恢复原目录".into());
    }
    if let Err(error) = std::fs::rename(&staging, &dst) {
        let restore_error = if has_previous {
            std::fs::rename(&backup, &dst).err()
        } else {
            None
        };
        let _ = std::fs::remove_dir_all(&staging);
        return Err(match restore_error {
            Some(restore_error) => {
                format!("切换新版 skill 失败: {error}；恢复旧版也失败: {restore_error}")
            }
            None => format!("切换新版 skill 失败，已保留旧版: {error}"),
        });
    }
    if has_previous {
        fs::remove_dir_all(&backup)
            .map_err(|e| format!("新版已安装，但清理旧 skill 备份失败: {e}"))?;
    }
    Ok(SkillInstallEntry {
        agent: agent_label.to_string(),
        home_dir: agent_home
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("?")
            .to_string(),
        target_path: dst.display().to_string(),
        file_count,
        overwrote,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_accepts_cpython_cache_but_preserves_local_files() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("source");
        let agent = temp.path().join("agent");
        let dst = agent.join("skills/petui/scripts");
        let cache = dst.join("__pycache__");
        fs::create_dir_all(src.join("scripts")).unwrap();
        fs::write(src.join("scripts/check.py"), "pass").unwrap();
        let sync = || install_skill_into_agent(&PetuiSkill::capture(&src).unwrap(), &agent, "test");
        sync().unwrap();
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join("check.cpython-312.pyc"), b"xx\r\n0123456789012").unwrap();
        fs::write(src.join("scripts/check.py"), "print(1)").unwrap();
        fs::write(cache.join("custom.py"), "print(2)").unwrap();
        let reason = sync().err().unwrap();
        assert!(reason.contains("custom.py"));
        assert_eq!(fs::read(cache.join("custom.py")).unwrap(), b"print(2)");
        fs::remove_file(cache.join("custom.py")).unwrap();
        fs::write(dst.join("check.py"), "user edit").unwrap();
        assert!(sync().err().unwrap().contains("check.py"));
        assert_eq!(fs::read(dst.join("check.py")).unwrap(), b"user edit");
        fs::write(dst.join("check.py"), "pass").unwrap();
        assert!(sync().unwrap().overwrote);
        assert_eq!(fs::read(dst.join("check.py")).unwrap(), b"print(1)");
        assert!(!cache.exists());
    }
}
