//! Explicit read-only observation/archival; never resumes or resends appearance changes.
use tauri::Manager;

#[tauri::command]
pub async fn usb_reconcile_appearance_unknown(
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
    user_intent_id: String,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        manager
            .reconcile_appearance_unknown(&expected_board_device_id, &user_intent_id)
            .map_err(|error| match error.as_str() {
                "appearance_recovery_requires_firmware_update"
                | "appearance_recovery_not_quiescent_or_unproven"
                | "appearance_recovery_busy"
                | "appearance_recovery_cancelled"
                | "appearance_recovery_connection_changed"
                | "appearance_raw_stream_quarantined_no_probe"
                | "appearance_recovery_no_pending"
                | "appearance_recovery_fresh_intent_required"
                | "appearance_recovery_query_unknown_no_replay"
                | "appearance_safety_journal_unavailable" => error,
                _ => "appearance_recovery_read_only_failed".to_owned(),
            })
    })
    .await
    .map_err(|_| "appearance_recovery_worker_failed".to_owned())?
}

/// Read-only device-anchored observation for UI display reconciliation.
/// Reports which appearance the device is actually using right now. Never
/// mutates, never archives, never acknowledges or replays an older unknown.
#[tauri::command]
pub async fn usb_query_active_appearance(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
    expected_board_device_id: String,
) -> Result<serde_json::Value, String> {
    let manager = usb_manager.inner().clone();
    let app_data = app_handle
        .path()
        .app_local_data_dir()
        .map_err(|_| "appearance_recovery_read_only_failed".to_owned())?;
    tauri::async_runtime::spawn_blocking(move || {
        let result = manager.query_active_appearance(&expected_board_device_id)?;
        let display = display_observation(&app_data, result);
        // Library matching can take time. Discard the proof if USB changed
        // while walking manifests, even before the WebView sees a new snapshot.
        let live = manager.status();
        if !live.connected || live.board_wedged
            || display["boardDeviceId"] != live.board_device_id
            || display["connectionId"] != live.connection_id
            || display["bootId"] != live.boot_id
        {
            return Err("appearance_recovery_connection_changed".to_owned());
        }
        eprintln!("[appearance-query] slot={} match={}", display["activeSlot"], display["appearanceMatch"]);
        Ok::<_, String>(display)
    })
    .await
    .map_err(|_| "appearance_recovery_worker_failed".to_owned())?
    .map_err(|error| match error.as_str() {
        "appearance_recovery_requires_firmware_update"
        | "appearance_recovery_not_quiescent_or_unproven"
        | "appearance_recovery_waiting_quiescence"
        | "appearance_recovery_busy"
        | "appearance_recovery_cancelled"
        | "appearance_recovery_connection_changed"
        | "appearance_raw_stream_quarantined_no_probe"
        | "appearance_recovery_fresh_intent_required"
        | "appearance_recovery_query_unknown_no_replay"
        | "appearance_safety_journal_unavailable" => error,
        _ => "appearance_recovery_read_only_failed".to_owned(),
    })
    .inspect_err(|reason| eprintln!("[appearance-query] {reason}"))
}

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

pub(crate) fn display_observation(root: &Path, mut result: Value) -> Value {
    let matched = identify(
        root,
        result["activeSlot"].as_u64().unwrap_or(u64::MAX),
        result["activePackId"].as_str().unwrap_or(""),
        &result["videos"],
    );
    if let Some(fields) = result.as_object_mut() {
        fields.remove("videos");
        fields.insert(
            "appearanceId".into(),
            matched.as_ref().map(|v| v.0.as_str()).into(),
        );
        fields.insert("appearanceMatch".into(), matched.map(|v| v.1).into());
    }
    result
}

/// Pack equality is the only identity used outside the display/voice path.
pub(crate) fn resolve_appearance_id_for_pack(root: &Path, slot: u64, pack: &str) -> Value {
    resolve_appearance_id_for_observation(root, slot, pack, &Value::Null)
}

/// Read-only persona association. A second encode of the same originals
/// changes the pack digest and H.264 bytes. Never use this to approve a write,
/// skip synchronization, or resolve a previous transfer's unknown outcome.
pub(crate) fn resolve_appearance_id_for_observation(
    root: &Path,
    slot: u64,
    pack: &str,
    videos: &Value,
) -> Value {
    identify(root, slot, pack, videos).map(|v| v.0).into()
}

fn directory(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|m| m.is_dir())
}
fn read_json(path: &Path) -> Option<Value> {
    const MAX: u64 = 4 * 1024 * 1024;
    let meta = path.symlink_metadata().ok()?;
    if !meta.is_file() || meta.len() > MAX {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}
fn lower_hex(s: &str, n: usize) -> bool {
    s.len() == n
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn source_tag(path: &str) -> Option<&str> {
    let tag = path
        .strip_prefix("p4/families/sha256-")?
        .strip_suffix(".h264")?;
    lower_hex(tag, 24).then_some(tag)
}
fn evidence(videos: &Value) -> Option<BTreeSet<&str>> {
    let rows = videos.as_array()?;
    if !(1..=24).contains(&rows.len()) {
        return None;
    }
    let mut tags = BTreeSet::new();
    let mut total = 0;
    for row in rows {
        let tag = source_tag(row["path"].as_str()?)?;
        let size = row["size"].as_u64()?;
        if !(1..=2 * 1024 * 1024).contains(&size)
            || !lower_hex(row["checksum"].as_str()?, 16)
            || !tags.insert(tag)
        {
            return None;
        }
        total += size;
    }
    (total <= 8 * 1024 * 1024).then_some(tags)
}
// Profiles from different encoders may have different timing and sizes,
// but a single persona must agree on every family-to-original mapping.
fn profile_sources(profile: &Value, tags: &BTreeSet<&str>) -> Option<BTreeMap<String, String>> {
    let rows = profile["families"].as_array()?;
    if rows.len() > 24
        || profile["format"] != "p4-h264-v1"
        || !profile["packId"].as_str().is_some_and(|v| lower_hex(v, 64))
    {
        return None;
    }
    let mut local = BTreeSet::new();
    let mut expected = BTreeMap::new();
    for row in rows {
        let tag = source_tag(row["path"].as_str()?)?;
        let name = row["family"].as_str()?;
        if !tags.contains(tag)
            || name.is_empty()
            || name.len() > 128
            || expected.insert(name.to_owned(), tag.to_owned()).is_some()
        {
            return None;
        }
        local.insert(tag);
    }
    (local == *tags).then_some(expected)
}

// Only the unique metadata candidate is allowed to open original videos.
// Recompute the same source fingerprints as p4_content_addressed_video_path.
// The device's path is never joined to a local path.
fn verify_sources(dir: &Path, id: &str, mut expected: BTreeMap<String, String>) -> Option<()> {
    let root = read_json(&dir.join("manifest.json"))?;
    if root["id"] != id || !directory(&dir.join("videos")) {
        return None;
    }
    let prefix = format!("custom-appearances/{id}/videos/");
    let mut budget = 256u64 * 1024 * 1024;
    let mut cache: BTreeMap<&str, String> = BTreeMap::new();
    for row in root["families"].as_array()? {
        if !row["ok"].as_bool()? {
            continue;
        }
        let tag = expected.remove(row["family"].as_str()?)?;
        let file = row["videoPath"].as_str()?.strip_prefix(&prefix)?;
        if file.is_empty() || file.contains(['/', '\\', ':']) || matches!(file, "." | "..") {
            return None;
        }
        if let Some(other) = cache.get(file) {
            if other != &tag {
                return None;
            }
            continue;
        }
        let path = dir.join("videos").join(file);
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        budget = budget.checked_sub(meta.len())?;
        let mut reader = fs::File::open(path).ok()?.take(meta.len() + 1);
        let mut hash = Sha256::new();
        let mut buffer = [0u8; 32768];
        let mut size = 0;
        loop {
            let n = reader.read(&mut buffer).ok()?;
            if n == 0 {
                break;
            }
            size += n as u64;
            hash.update(&buffer[..n]);
        }
        if size != meta.len() || &format!("{:x}", hash.finalize())[..24] != tag {
            return None;
        }
        cache.insert(file, tag);
    }
    expected.is_empty().then_some(())
}

fn identify(root: &Path, slot: u64, pack: &str, videos: &Value) -> Option<(String, &'static str)> {
    if slot == 0 {
        return Some(("builtin-terrier".into(), "pack"));
    }
    if slot != 1 || pack.is_empty() {
        return None;
    }
    let gallery = root.join("custom-appearances");
    if !directory(&gallery) {
        return None;
    }
    let tags = lower_hex(pack, 64).then(|| evidence(videos)).flatten();
    let mut exact = BTreeSet::new();
    let mut candidates = BTreeMap::new();
    let mut conflict = false;
    for folder in fs::read_dir(&gallery).ok()? {
        let folder = folder.ok()?;
        if !folder.file_type().ok()?.is_dir() {
            continue;
        }
        let Ok(id) = folder.file_name().into_string() else {
            continue;
        };
        if id.starts_with('.')
            || id.len() > 128
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        {
            continue;
        }
        let ready = folder.path().join("p4-ready");
        if !directory(&ready) {
            continue;
        }
        for profile in fs::read_dir(&ready).ok()? {
            let profile = profile.ok()?;
            if !profile.file_type().ok()?.is_dir()
                || profile.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            let p4 = profile.path().join("p4");
            if !directory(&p4) {
                continue;
            }
            let Some(value) = read_json(&p4.join("manifest.json")) else {
                continue;
            };
            if value["packId"] == pack {
                exact.insert(id.clone());
            } else if let Some(mapping) =
                tags.as_ref().and_then(|tags| profile_sources(&value, tags))
            {
                if let Some(other) = candidates.insert(id.clone(), mapping.clone()) {
                    conflict |= other != mapping;
                }
            }
        }
    }
    if !exact.is_empty() {
        return if exact.len() == 1 {
            Some((exact.pop_first()?, "pack"))
        } else {
            None
        };
    }
    if conflict || candidates.len() != 1 {
        return None;
    }
    let (id, profile) = candidates.pop_first()?;
    verify_sources(&gallery.join(&id), &id, profile)?;
    Some((id, "sourceVideos"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture(root: &Path, id: &str) -> Value {
        let dir = root.join("custom-appearances").join(id);
        let ready = dir.join("p4-ready/v9-test/p4");
        fs::create_dir_all(&ready).unwrap();
        fs::create_dir_all(dir.join("videos")).unwrap();
        let (mut source, mut family, mut videos) = (Vec::new(), Vec::new(), Vec::new());
        for name in ["idle", "done"] {
            let raw = name.as_bytes();
            fs::write(dir.join("videos").join(name), raw).unwrap();
            let digest = format!("{:x}", Sha256::digest(raw));
            let path = format!("p4/families/sha256-{}.h264", &digest[..24]);
            source.push(json!({"ok":true,"family":name,"videoPath":format!("custom-appearances/{id}/videos/{name}")}));
            family.push(json!({"family":name,"path":path,"streamBytes":87}));
            videos.push(json!({"path":path,"size":76,"checksum":"0123456789abcdef"}));
        }
        fs::write(
            dir.join("manifest.json"),
            json!({"id":id,"families":source}).to_string(),
        )
        .unwrap();
        fs::write(
            ready.join("manifest.json"),
            json!({"format":"p4-h264-v1","packId":"a".repeat(64),"families":family}).to_string(),
        )
        .unwrap();
        videos.reverse();
        Value::Array(videos)
    }
    #[test]
    fn source_match_is_display_only_and_never_substitutes_a_pack() {
        let t = tempfile::tempdir().unwrap();
        let videos = fixture(t.path(), "demo");
        let pack = "b".repeat(64);
        let read =
            |videos: &Value| resolve_appearance_id_for_observation(t.path(), 1, &pack, videos);
        assert_eq!(read(&videos), "demo");
        assert!(resolve_appearance_id_for_pack(t.path(), 1, &pack).is_null());
        let out = display_observation(
            t.path(),
            json!({"activeSlot":1,"activePackId":pack,"videos":videos}),
        );
        assert_eq!(out["activePackId"], pack);
        assert_eq!(out["appearanceMatch"], "sourceVideos");
        assert!(out.get("videos").is_none());
        for invalid in [
            json!([videos[0]]),
            json!([videos[0], videos[0]]),
            json!([]),
            Value::Null,
        ] {
            assert!(read(&invalid).is_null());
        }
        for (key, value) in [
            ("size", json!(0)),
            ("checksum", json!("invalid")),
            ("path", json!("../foo.h264")),
        ] {
            let mut invalid = videos.clone();
            invalid[0][key] = value;
            assert!(read(&invalid).is_null());
        }
        fs::write(
            t.path().join("custom-appearances/demo/videos/idle"),
            b"changed",
        )
        .unwrap();
        assert!(read(&videos).is_null());
        assert_eq!(
            resolve_appearance_id_for_pack(t.path(), 1, &"a".repeat(64)),
            "demo"
        );
    }
    #[test]
    fn duplicate_profile_variants_must_agree_on_the_source_mapping() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let videos = fixture(root, "demo");
        let ready = root.join("custom-appearances/demo/p4-ready");
        let mut profile = read_json(&ready.join("v9-test/p4/manifest.json")).unwrap();
        let other = ready.join("v10-test/p4");
        fs::create_dir_all(&other).unwrap();
        let manifest = other.join("manifest.json");
        fs::write(&manifest, profile.to_string()).unwrap();
        let resolve = || resolve_appearance_id_for_observation(root, 1, &"b".repeat(64), &videos);
        assert_eq!(resolve(), "demo");
        profile["families"][0]["family"] = json!("unrelated");
        fs::write(&manifest, profile.to_string()).unwrap();
        assert!(resolve().is_null());
    }
    #[test]
    fn duplicate_appearances_cannot_choose_persona_by_directory_order() {
        let t = tempfile::tempdir().unwrap();
        let videos = fixture(t.path(), "first");
        fixture(t.path(), "second");
        for pack in ["a".repeat(64), "b".repeat(64)] {
            assert!(resolve_appearance_id_for_observation(t.path(), 1, &pack, &videos).is_null());
        }
        assert_eq!(
            resolve_appearance_id_for_pack(t.path(), 0, "factory"),
            "builtin-terrier"
        );
    }
    #[test]
    #[ignore = "offline only, requires HACHIMI_RTC_REPLAY and HACHIMI_RTC_ROOT"]
    fn offline_rtc_replay() {
        let path = std::path::PathBuf::from(std::env::var_os("HACHIMI_RTC_REPLAY").unwrap());
        let root = std::path::PathBuf::from(std::env::var_os("HACHIMI_RTC_ROOT").unwrap());
        let ack = read_json(&path).unwrap();
        assert_eq!(ack["ok"], true);
        assert_eq!(ack["quiescent"], true);
        let slot = ack["activeSlot"].as_u64().unwrap();
        let pack = ack["slots"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["slot"] == slot && s["valid"] == true)
            .unwrap()["packId"]
            .as_str()
            .unwrap();
        assert!(resolve_appearance_id_for_pack(&root, slot, pack).is_null());
        let start = std::time::Instant::now();
        let id = resolve_appearance_id_for_observation(&root, slot, pack, &ack["videos"]);
        assert!(id.is_string());
        eprintln!(
            "Unique local persona verified in {} ms",
            start.elapsed().as_millis()
        );
        assert!(root
            .join("custom-appearances")
            .join(id.as_str().unwrap())
            .join("persona-voice.json")
            .is_file());
    }
}
