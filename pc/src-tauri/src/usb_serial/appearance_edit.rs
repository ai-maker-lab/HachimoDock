//! Source edits use immutable video files. manifest.json is the single source commit.
//! A marker keeps an interrupted device-cache update out of transfers until rebuilt.
use serde::Deserialize;
use serde_json::{json, Value};
use std::{fs, io::Write, path::Path};
use tauri::Manager;

const PENDING: &str = ".family-edit-pending";

// Direct imports use a newly reserved directory, invisible to the gallery
// and migration until the encoder succeeds. Existing generation checkpoints
// always use their published manifest and are never rolled back here.
pub(super) fn prepare_source<T>(
    dir: &Path,
    prepare: impl FnOnce(&Value) -> Result<T, String>,
) -> Result<T, String> {
    let published = dir.join("manifest.json");
    let pending = dir.join("pending-upload.json");
    let importing = !published.try_exists().map_err(|e| e.to_string())? && pending.is_file();
    let source = if importing { &pending } else { &published };
    let manifest: Value = serde_json::from_slice(
        &fs::read(source).map_err(|e| format!("read appearance manifest failed: {e}"))?,
    ).map_err(|e| format!("parse appearance manifest failed: {e}"))?;
    if importing && (manifest["provider"] != "local-upload"
        || manifest["id"].as_str() != dir.file_name().and_then(|s| s.to_str())) {
        return Err("上传视频的形象标识不一致。".into());
    }
    let result = prepare(&manifest)?;
    clear_pending(dir)?;
    if importing {
        tempfile::TempPath::try_from_path(pending)
            .map_err(|e| e.to_string())?
            .persist_noclobber(published)
            .map_err(|e| format!("发布本地形象失败：{e}"))?;
    }
    Ok(result)
}

pub(super) fn require_ready(dir: &Path) -> Result<(), String> {
    if dir.join(PENDING).try_exists().map_err(|e| e.to_string())? {
        return Err("形象设备素材尚未准备完成，请重新准备后再同步。".into());
    }
    Ok(())
}

pub(super) fn mark_pending(dir: &Path) -> Result<(), String> {
    fs::write(dir.join(PENDING), b"1").map_err(|e| e.to_string())
}

pub(super) fn clear_pending(dir: &Path) -> Result<(), String> {
    match fs::remove_file(dir.join(PENDING)) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result.map_err(|e| format!("更新形象素材状态失败：{e}")),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FamilyEdit {
    appearance_id: String,
    candidate_id: String,
    family: String,
    prompt: Option<String>,
    task_id: Option<String>,
    video_url: Option<String>,
    defer_preparation: bool,
    // Older whole-appearance tasks without a baseline may only fill empty actions.
    // The empty string explicitly expects an action with no video.
    expected_video_path: Option<String>,
}

#[tauri::command]
pub(crate) async fn replace_appearance_family(
    app_handle: tauri::AppHandle,
    edit: FamilyEdit,
) -> Result<Value, String> {
    let home = app_handle
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        edit_source(&home, edit, |dir, manifest| {
            super::prepare_p4_manifest(dir, &home, None, manifest, true).map(|_| ())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

fn edit_source(
    home: &Path,
    edit: FamilyEdit,
    prepare: impl FnOnce(&Path, &Value) -> Result<(), String>,
) -> Result<Value, String> {
    let id = crate::validate_appearance_id(&edit.appearance_id)?;
    let candidate = uuid::Uuid::parse_str(&edit.candidate_id).map_err(|_| "无效的候选视频标识")?;
    if id.eq_ignore_ascii_case("builtin-terrier")
        || edit.family.is_empty()
        || edit.family.len() > 64
        || !edit
            .family
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
    {
        return Err("形象或动作名称无效".into());
    }
    // Read the latest manifest under the same lock as migration and preparation.
    let _guard = super::p4_ready_prepare_lock()
        .lock()
        .map_err(|e| e.to_string())?;
    let prefix = format!("custom-appearances/{id}/videos/");
    let relative = format!("{prefix}edit-{candidate}.mp4");
    let dir = home.join("custom-appearances").join(id);
    let path = dir.join("manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
        .map_err(|e| format!("读取形象清单失败：{e}"))?;
    let families = manifest["families"]
        .as_array_mut()
        .ok_or("形象清单缺少动作列表")?;
    let previous = families.iter().position(|f| f["family"] == edit.family);
    let previous_clip = previous
        .and_then(|i| families[i]["videoPath"].as_str())
        .map(str::to_owned);
    if previous_clip.as_deref() == Some(&relative) {
        return Ok(manifest);
    }
    let expected = edit.expected_video_path.as_deref().or_else(|| edit.defer_preparation.then_some(""));
    if let Some(expected) = expected {
        if previous_clip.as_deref().unwrap_or("") != expected {
            return Err("此动作已被其他操作更新，保留现有视频。请刷新查看，勿重复提交生成。".into());
        }
    }
    let mut owner = super::appearance_uploads::take(&dir, candidate).ok_or("候选视频尚未登记")?;
    let mut next = json!({ "family":edit.family, "ok":true, "videoPath":relative });
    next["prompt"] = json!(edit
        .prompt
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| previous.and_then(|i| families[i]["prompt"].as_str()))
        .unwrap_or(""));
    if let Some(value) = edit.task_id {
        next["taskId"] = json!(value);
    }
    if let Some(value) = edit.video_url {
        next["videoUrl"] = json!(value);
    }
    if let Some(i) = previous {
        let previous_family = &families[i];
        if let Some(audio) = previous_family.get("audioPath") {
            next["audioPath"] = audio.clone();
            if let Some(source) = previous_family.get("audioSource") {
                next["audioSource"] = source.clone();
            }
        } else if let Some(audio) =
            super::family_video_path(previous_family, &edit.family, &dir, home).and_then(|video| {
                super::family_audio_path(previous_family, &edit.family, &video, &dir, home)
            })
        {
            // Legacy Linux packs can have an implicit sidecar. Keep it available
            // there without introducing this default audio into a P4 pack.
            next["audioPath"] = json!(audio
                .strip_prefix(home)
                .unwrap_or(&audio)
                .to_string_lossy()
                .replace('\\', "/"));
            next["audioSource"] = json!("default");
        }
        families[i] = next;
    } else {
        families.push(next);
    }

    let mut candidate_manifest =
        tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&mut candidate_manifest, &manifest).map_err(|e| e.to_string())?;
    candidate_manifest
        .flush()
        .and_then(|_| candidate_manifest.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    let video = home.join(&relative);
    let staging = dir.join("videos").join(format!(".upload-{candidate}"));
    super::appearance_uploads::record_digest(&mut owner, &staging)?;
    tempfile::TempPath::try_from_path(staging)
        .map_err(|e| e.to_string())?
        .persist_noclobber(&video)
        .map_err(|e| format!("读取候选动作视频失败：{e}"))?;
    let result = (|| {
        if edit.defer_preparation {
            mark_pending(&dir)?;
        } else {
            prepare(&dir, &manifest)?;
        }
        candidate_manifest
            .persist(&path)
            .map_err(|e| format!("保存形象清单失败：{e}"))?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(video);
        return Err(error);
    }
    if !edit.defer_preparation {
        clear_pending(&dir).map_err(|e| format!("动作已保存，设备素材需要重新准备：{e}"))?;
    }
    if let Some(previous) = previous_clip {
        super::appearance_uploads::retire_previous(home, &dir, &previous, &prefix);
    }
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("custom-appearances/pet");
        fs::create_dir_all(dir.join("videos")).unwrap();
        fs::write(dir.join("videos/done.mp4"), b"original").unwrap();
        let manifest = json!({"families":[{"family":"done", "ok":true, "prompt":"first",
            "videoPath":"custom-appearances/pet/videos/done.mp4", "audioPath":"cue.wav"}]});
        fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
        home
    }

    fn upload(home: &Path, family: &str, data: &[u8], defer: bool) -> FamilyEdit {
        let uid = uuid::Uuid::new_v4();
        super::super::appearance_uploads::reserve(home, "pet", uid).unwrap();
        let id = uid.to_string();
        fs::write(
            home.join("custom-appearances/pet/videos")
                .join(format!(".upload-{id}")),
            data,
        )
        .unwrap();
        FamilyEdit {
            appearance_id: "pet".into(),
            candidate_id: id,
            family: family.into(),
            prompt: None,
            task_id: None,
            video_url: None,
            defer_preparation: defer,
            expected_video_path: None,
        }
    }

    #[test]
    fn direct_upload_is_only_published_after_conversion() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("pet");
        fs::create_dir(&dir).unwrap();
        let published = dir.join("manifest.json");
        let pending = dir.join("pending-upload.json");
        fs::write(&pending, br#"{"id":"pet","provider":"local-upload"}"#).unwrap();
        assert!(prepare_source::<()>(&dir, |_| Err("decode failed".into())).is_err());
        assert!(!published.exists());
        prepare_source(&dir, |_| {
            assert!(!published.exists());
            Ok(())
        }).unwrap();
        assert!(published.exists() && !pending.exists());
        let before = fs::read(&published).unwrap();
        fs::write(&pending, b"invalid").unwrap();
        prepare_source(&dir, |_| Ok(())).unwrap();
        assert_eq!(fs::read(published).unwrap(), before);
    }

    #[test]
    fn legacy_whole_generation_only_fills_empty_actions() {
        let temp = setup();
        let home = temp.path();
        let manual = upload(home, "idle", b"manual", false);
        let saved = edit_source(home, manual, |_, _| Ok(())).unwrap();
        let late = upload(home, "idle", b"late", true);
        assert!(edit_source(home, late, |_, _| unreachable!()).unwrap_err().contains("已被其他操作更新"));
        let path = saved["families"][1]["videoPath"].as_str().unwrap();
        assert_eq!(fs::read(home.join(path)).unwrap(), b"manual");
        let empty = upload(home, "new", b"first", true);
        edit_source(home, empty, |_, _| unreachable!()).unwrap();
    }

    #[test]
    fn stale_generation_cannot_replace_a_newer_video() {
        let temp = setup();
        let home = temp.path();
        let path = home.join("custom-appearances/pet/manifest.json");
        let before = fs::read(&path).unwrap();
        let mut edit = upload(home, "done", b"old result", false);
        edit.expected_video_path = Some(String::new());
        let error = edit_source(home, edit, |_, _| panic!("must not prepare stale candidate")).unwrap_err();
        assert!(error.contains("已被其他操作更新"));
        assert_eq!(fs::read(path).unwrap(), before);
    }

    #[test]
    fn failed_conversion_preserves_source_then_valid_retry_commits() {
        let temp = setup();
        let home = temp.path();
        let dir = home.join("custom-appearances/pet");
        let before = fs::read(dir.join("manifest.json")).unwrap();
        let encode = |_: &Path, manifest: &Value| {
            let path = manifest["families"][0]["videoPath"].as_str().unwrap();
            if fs::read(home.join(path)).unwrap() != b"valid" {
                return Err("decode failed".into());
            }
            mark_pending(&dir)
        };
        let bad = upload(home, "done", b"damaged", false);
        assert!(edit_source(home, bad, encode).is_err());
        assert_eq!(fs::read(dir.join("manifest.json")).unwrap(), before);
        assert_eq!(fs::read(dir.join("videos/done.mp4")).unwrap(), b"original");
        assert_eq!(
            fs::read_dir(dir.join("videos"))
                .unwrap()
                .flatten()
                .filter(|e| e.file_type().unwrap().is_file())
                .count(),
            1
        );
        require_ready(&dir).unwrap();
        let good = upload(home, "done", b"valid", false);
        let manifest = edit_source(home, good, encode).unwrap();
        let family = &manifest["families"][0];
        assert_eq!(family["prompt"], "first");
        assert_eq!(family["audioPath"], "cue.wav");
        assert_eq!(
            fs::read(home.join(family["videoPath"].as_str().unwrap())).unwrap(),
            b"valid"
        );
        assert_eq!(
            manifest,
            serde_json::from_slice::<Value>(&fs::read(dir.join("manifest.json")).unwrap()).unwrap()
        );
        require_ready(&dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_locked_manifest_preserves_old_source_then_retries() {
        use std::os::windows::fs::OpenOptionsExt;
        let temp = setup();
        let home = temp.path();
        let dir = home.join("custom-appearances/pet");
        let manifest = dir.join("manifest.json");
        let old = fs::read(&manifest).unwrap();
        // Permit reads but refuse the delete sharing needed for atomic replacement.
        let reader = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&manifest)
            .unwrap();
        let candidate = upload(home, "done", b"valid", false);
        let prepare = |d: &Path, _: &Value| mark_pending(d);
        assert!(edit_source(home, candidate, prepare).is_err());
        assert_eq!(fs::read(&manifest).unwrap(), old);
        assert_eq!(fs::read(dir.join("videos/done.mp4")).unwrap(), b"original");
        assert!(require_ready(&dir).is_err());
        drop(reader);
        edit_source(home, upload(home, "done", b"retry", false), prepare).unwrap();
        require_ready(&dir).unwrap();
        assert_ne!(fs::read(manifest).unwrap(), old);
    }

    #[test]
    fn parallel_edits_merge_and_deferred_sources_invalidate_the_old_device_pack() {
        let temp = setup();
        let home = temp.path();
        std::thread::scope(|scope| {
            for family in ["done", "welcome"] {
                scope.spawn(move || {
                    let mut edit = upload(home, family, family.as_bytes(), true);
                    if family == "done" {
                        edit.expected_video_path = Some("custom-appearances/pet/videos/done.mp4".into());
                    }
                    edit_source(home, edit, |_, _| panic!("deferred edit started encoder"))
                        .unwrap();
                });
            }
        });
        let dir = home.join("custom-appearances/pet");
        let manifest: Value =
            serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        let families = manifest["families"].as_array().unwrap();
        assert_eq!(families.len(), 2);
        for f in families {
            assert_eq!(
                fs::read(home.join(f["videoPath"].as_str().unwrap())).unwrap(),
                f["family"].as_str().unwrap().as_bytes()
            );
        }
        assert!(require_ready(&dir).is_err());
        let retry = upload(home, "done", b"new", false);
        edit_source(home, retry, |_, _| Ok(())).unwrap();
        require_ready(&dir).unwrap();
        assert_eq!(
            fs::read_dir(dir.join("videos"))
                .unwrap()
                .flatten()
                .filter(|e| e.file_type().unwrap().is_file())
                .count(),
            3
        );
    }
}
