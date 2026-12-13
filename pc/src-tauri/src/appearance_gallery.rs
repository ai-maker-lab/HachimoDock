//! One scoped read of gallery metadata. Media files are opened only for actual previews.
use serde::Serialize;
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GallerySource {
    absolute_dir: PathBuf,
    manifest: Value,
    persona: Option<Value>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GallerySnapshot {
    root: PathBuf,
    sources: Vec<GallerySource>,
    builtin_persona: Option<Value>,
    builtin_audio: Option<Value>,
}

fn read_document(dir: &Path, name: &str, scope: &Path) -> Option<Value> {
    let path = dir.join(name);
    let meta = path.symlink_metadata().ok()?;
    if meta.file_type().is_symlink() {
        let target = path.canonicalize().ok()?;
        if !target.starts_with(scope) || !target.is_file() {
            return None;
        }
    } else if !meta.is_file() {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

pub(crate) fn read(home: &Path) -> io::Result<GallerySnapshot> {
    let mut snapshot = GallerySnapshot {
        root: home.to_owned(),
        sources: Vec::new(),
        builtin_persona: None,
        builtin_audio: None,
    };
    let root = home.join("custom-appearances");
    let canonical_root = match root.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(snapshot),
        Err(error) => return Err(error),
    };
    let scope = home.canonicalize()?;
    if !canonical_root.starts_with(&scope) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "形象目录超出本机应用数据目录",
        ));
    }
    for entry in fs::read_dir(&canonical_root)?.flatten() {
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        let dir = entry.path();
        if entry.file_name() == "builtin-terrier" {
            snapshot.builtin_persona = read_document(&dir, "persona-voice.json", &scope);
            snapshot.builtin_audio = read_document(&dir, "audio-overrides.json", &scope);
        } else if let Some(manifest) = read_document(&dir, "manifest.json", &scope) {
            if !manifest.is_object() {
                continue;
            }
            let persona = read_document(&dir, "persona-voice.json", &scope);
            snapshot.sources.push(GallerySource {
                absolute_dir: dir,
                manifest,
                persona,
            });
        }
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_legacy_missing_and_corrupt_entries_without_losing_the_rest() {
        let temp = tempfile::tempdir().unwrap();
        assert!(read(temp.path()).unwrap().sources.is_empty());
        let gallery = temp.path().join("custom-appearances");
        for name in ["builtin-terrier", "old", "damaged", "unfinished"] {
            fs::create_dir_all(gallery.join(name)).unwrap();
        }
        fs::write(
            gallery.join("old/manifest.json"),
            br#"{"id":"old","families":[]}"#,
        )
        .unwrap();
        fs::write(gallery.join("old/persona-voice.json"), b"{").unwrap();
        fs::write(gallery.join("damaged/manifest.json"), b"null").unwrap();
        fs::write(
            gallery.join("builtin-terrier/audio-overrides.json"),
            br#"{"done":"cue.wav"}"#,
        )
        .unwrap();
        let snapshot = read(temp.path()).unwrap();
        assert_eq!(snapshot.sources.len(), 1);
        assert_eq!(snapshot.sources[0].manifest["id"], "old");
        assert!(snapshot.sources[0].persona.is_none());
        assert_eq!(snapshot.builtin_audio.unwrap()["done"], "cue.wav");
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_manifest_returns_after_permissions_are_restored() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("custom-appearances/limited");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("manifest.json");
        fs::write(&file, br#"{"id":"limited","families":[]}"#).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0)).unwrap();
        if fs::read(&file).is_err() {
            assert!(read(temp.path()).unwrap().sources.is_empty());
        }
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(read(temp.path()).unwrap().sources.len(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn temporarily_locked_manifest_reappears_after_reader_closes() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("custom-appearances/limited");
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("manifest.json");
        fs::write(&file, br#"{"id":"limited","families":[]}"#).unwrap();
        let locked = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        assert!(read(temp.path()).unwrap().sources.is_empty());
        drop(locked);
        assert_eq!(read(temp.path()).unwrap().sources.len(), 1);
    }
    #[cfg(unix)]
    #[test]
    fn external_manifest_link_never_enters_gallery_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let dir = temp.path().join("custom-appearances/pet");
        fs::create_dir_all(&dir).unwrap();
        let out = outside.path().join("manifest.json");
        fs::write(&out, br#"{"id":"outside","families":[]}"#).unwrap();
        std::os::unix::fs::symlink(out, dir.join("manifest.json")).unwrap();
        assert!(read(temp.path()).unwrap().sources.is_empty());
    }
}
