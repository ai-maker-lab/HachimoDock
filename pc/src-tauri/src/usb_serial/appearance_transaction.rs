/*
 * [Input] Prepared appearance assets, remote stats/slots, and asset OTA errors.
 * [Output] Integrity digests, sync plans, slot fallback, ACK policy, and stable pack IDs.
 * [Pos] Pure appearance transaction contract beneath usb_serial.rs.
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;

const FNV1A64_OFFSET: u64 = 0xcbf29ce484222325;
const FNV1A64_PRIME: u64 = 0x00000100000001b3;
pub(crate) const P4_BUILTIN_APPEARANCE_SLOT: u32 = 0;
pub(crate) const P4_RAW_APPEARANCE_SLOT: u32 = 1;

#[derive(Debug, Clone)]
pub(super) struct AppearanceAssetEntry {
    pub(super) family_name: String,
    pub(super) kind: &'static str,
    pub(super) source_path: PathBuf,
    pub(super) device_path: String,
}

// Keep the device's raw cursor in wire order. Only video starts are padded.
// Audio, the manifest, hashes, transfer totals and progress count real bytes.
pub(crate) fn p4_raw_end(cursor: u64, path: &str, length: u64) -> Option<u64> {
    if path.ends_with(".h264") || path.ends_with(".mjpg") {
        (cursor.checked_add(3)? & !3).checked_add(length)
    } else {
        Some(cursor)
    }
}

pub(super) fn p4_upload_sizes(assets: &[AppearanceAssetEntry]) -> Result<(u64, u64), String> {
    let mut total = 0u64;
    let mut raw = 0u64;
    for asset in assets {
        let info = std::fs::metadata(&asset.source_path).map_err(|_| "形象素材缺失，请重新保存或导入。")?;
        if !info.is_file() || info.len() == 0 {
            return Err("形象素材不完整，请重新保存或导入。".into());
        }
        total = total.checked_add(info.len()).ok_or("形象素材大小超出范围。")?;
        raw = p4_raw_end(raw, &asset.device_path, info.len()).ok_or("形象视频大小超出范围。")?;
    }
    if total > u64::from(u32::MAX) || raw > u64::from(u32::MAX) {
        return Err("形象素材大小超出设备支持的范围。".into());
    }
    Ok((total, raw))
}

// Acquire the exact bytes before changing the active slot or erasing flash.
// A concurrent edit, missing source or partial read must not leave an upload
// half-written. Cache hits skip this extra snapshot.
pub(super) fn p4_upload_snapshot(
    assets: &[AppearanceAssetEntry],
    total: u64,
    raw: u64,
    pack_id: &str,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    const CHANGED: &str = "形象素材已变化或读取失败，请重新切换。";
    let mut payloads = Vec::with_capacity(assets.len());
    let mut remaining = total;
    let mut cursor = 0;
    for asset in assets {
        let file = std::fs::File::open(&asset.source_path).map_err(|_| CHANGED)?;
        let mut data = Vec::new();
        file.take(remaining.saturating_add(1)).read_to_end(&mut data).map_err(|_| CHANGED)?;
        let length = data.len() as u64;
        remaining = remaining.checked_sub(length).ok_or(CHANGED)?;
        cursor = p4_raw_end(cursor, &asset.device_path, length).ok_or(CHANGED)?;
        payloads.push((asset.device_path.clone(), data));
    }
    if remaining != 0 || cursor != raw || !verified_p4_payload_snapshot(&payloads, pack_id) {
        return Err(CHANGED.into());
    }
    Ok(payloads)
}

#[test]
fn p4_raw_layout_aligns_only_before_actual_video_starts() {
    let mut end = 0;
    for (path, length) in [
        ("p4/manifest.json", 2766), ("p4/a.h264", 4093),
        ("p4/b.wav", 4096), ("p4/c.mjpg", 3),
    ] {
        end = p4_raw_end(end, path, length).unwrap();
    }
    assert_eq!(end, 4099);
    assert_eq!(p4_raw_end(4096, "video.h264", 1), Some(4097));
    assert_eq!(p4_raw_end(0, "sound.wav", 4096), Some(0));
    assert!(p4_raw_end(u64::MAX - 1, "video.h264", 1).is_none());
    assert!(p4_raw_end(u64::MAX - 3, "video.h264", 4).is_none());
}

#[test]
fn p4_upload_snapshot_pins_verified_wire_order_and_rejects_changed_media() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, data: &[u8]| {
        let file = dir.path().join(path);
        std::fs::write(&file, data).unwrap();
        AppearanceAssetEntry {
            family_name: "fixture".into(), kind: "fixture",
            device_path: format!("p4/{path}"), source_path: file,
        }
    };
    let first = write("z.h264", &[1; 4093]);
    let second = write("a.h264", &[2; 3]);
    let mut manifest = serde_json::json!({"packId":""});
    let identity = crate::json_canonical::canonical_vec(&manifest).unwrap();
    let pack = compute_p4_pack_id(&[first.clone(), second.clone()], &identity).unwrap();
    manifest["packId"] = Value::String(pack.clone());
    let manifest = serde_json::to_vec(&manifest).unwrap();
    let assets = [write("manifest.json", &manifest), first, second];
    let (total, raw) = p4_upload_sizes(&assets).unwrap();
    assert_eq!(total, 4096 + manifest.len() as u64);
    assert_eq!(raw, 4099);
    assert!(p4_upload_snapshot(&assets, total, raw - 3, &pack).is_err());
    let snapshot = p4_upload_snapshot(&assets, total, raw, &pack).unwrap();
    write("z.h264", &[7; 4093]);
    assert!(p4_upload_snapshot(&assets, total, raw, &pack).is_err());
    assert_eq!(snapshot[1].0, "p4/z.h264");
    assert_eq!(snapshot[1].1, vec![1; 4093]);
    write("z.h264", &[]);
    assert!(p4_upload_sizes(&assets).is_err());
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AppearanceAssetDigest {
    pub(super) kind: &'static str,
    pub(super) device_path: String,
    pub(super) size: u64,
    pub(super) checksum: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct AssetRemoteStat {
    pub(super) size: u64,
    pub(super) checksum: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct P4AppearanceSlot {
    pub(crate) slot: u32,
    pub(crate) pack_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct P4AppearanceSlotState {
    pub(crate) active_slot: Option<u32>,
    pub(crate) slots: Vec<P4AppearanceSlot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum P4CachedPackActivation {
    NotFound,
    AlreadyActive,
    Activated,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AppearanceSyncPlan {
    Full,
    AudioPatch(Vec<String>),
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) enum AppearanceFullSyncMode {
    Verified,
    LegacyCommitOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(super) enum AppearanceAssetAckPhase {
    Begin,
    Stat,
    File,
    Patch,
    Commit,
}

pub(crate) fn asset_checksum_hex(bytes: &[u8]) -> String {
    let checksum = fnv1a64_update(FNV1A64_OFFSET, bytes);
    format!("{checksum:016x}")
}

fn fnv1a64_update(mut checksum: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        checksum ^= u64::from(*byte);
        checksum = checksum.wrapping_mul(FNV1A64_PRIME);
    }
    checksum
}

pub(super) fn digest_appearance_assets(
    assets: &[AppearanceAssetEntry],
) -> Result<Vec<AppearanceAssetDigest>, String> {
    assets.iter().map(digest_appearance_asset).collect()
}

fn digest_appearance_asset(asset: &AppearanceAssetEntry) -> Result<AppearanceAssetDigest, String> {
    let bytes = std::fs::read(&asset.source_path).map_err(|error| {
        let label = if asset.kind == "audio" {
            "读取音效失败"
        } else {
            "读取视频失败"
        };
        format!("{} {}: {}", label, asset.family_name, error)
    })?;
    Ok(AppearanceAssetDigest {
        kind: asset.kind,
        device_path: asset.device_path.clone(),
        size: bytes.len() as u64,
        checksum: asset_checksum_hex(&bytes),
    })
}

pub(super) fn plan_appearance_sync_from_digests(
    local: &[AppearanceAssetDigest],
    remote: &HashMap<String, AssetRemoteStat>,
    remote_has_removed_audio: bool,
) -> AppearanceSyncPlan {
    for asset in local.iter().filter(|asset| asset.kind != "audio") {
        let Some(stat) = remote.get(&asset.device_path) else {
            return AppearanceSyncPlan::Full;
        };
        if stat.size != asset.size || stat.checksum != asset.checksum {
            return AppearanceSyncPlan::Full;
        }
    }

    if remote_has_removed_audio {
        return AppearanceSyncPlan::Full;
    }

    let changed_audio = local
        .iter()
        .filter(|asset| asset.kind == "audio")
        .filter_map(|asset| {
            let stat = remote.get(&asset.device_path)?;
            if stat.size == asset.size && stat.checksum == asset.checksum {
                None
            } else {
                Some(asset.device_path.clone())
            }
        })
        .chain(
            local
                .iter()
                .filter(|asset| asset.kind == "audio" && !remote.contains_key(&asset.device_path))
                .map(|asset| asset.device_path.clone()),
        )
        .collect::<Vec<_>>();

    if changed_audio.is_empty() {
        AppearanceSyncPlan::Skip
    } else {
        AppearanceSyncPlan::AudioPatch(changed_audio)
    }
}

pub(crate) fn build_asset_file_commit_payload(
    transfer_id: &str,
    path: &str,
    size: u64,
    checksum: &str,
    chunk_count: u64,
) -> Value {
    serde_json::json!({
        "transferId": transfer_id,
        "path": path,
        "size": size,
        "checksum": checksum,
        "chunkCount": chunk_count,
    })
}

pub(crate) fn parse_p4_appearance_slot_state(
    payload: &Value,
) -> Result<P4AppearanceSlotState, String> {
    let active_slot = payload
        .get("activeSlot")
        .and_then(Value::as_u64)
        .and_then(|value| u32::try_from(value).ok());
    // A partial snapshot cannot authorize erasing the custom slot on a two-slot P4.
    if payload["builtinProtected"] == true || payload["observationSchema"] == "p4-appearance-quiescent-v1" {
        let rows = payload["slots"].as_array().ok_or("设备形象槽位回读不完整")?;
        for index in [P4_BUILTIN_APPEARANCE_SLOT, P4_RAW_APPEARANCE_SLOT] {
            let mut entries = rows.iter().filter(|row| row["slot"].as_u64() == Some(index.into()));
            let row = entries.next().ok_or("设备形象槽位回读不完整")?;
            let explicit_state = match row["valid"].as_bool() {
                Some(true) => row["packId"].as_str().is_some_and(|id| !id.is_empty()),
                Some(false) => row["packId"].is_null(),
                None => false,
            };
            if !explicit_state || entries.next().is_some() {
                return Err("设备形象槽位信息不一致，请重新核对".into());
            }
        }
    }
    let slots = payload
        .get("slots")
        .and_then(Value::as_array)
        .ok_or_else(|| "P4 slot query response does not contain slots".to_string())?
        .iter()
        .filter(|slot| slot.get("valid").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|slot| {
            let slot_index = slot
                .get("slot")
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())?;
            let pack_id = slot
                .get("packId")
                .and_then(Value::as_str)
                .filter(|value| !value.is_empty())?;
            Some(P4AppearanceSlot {
                slot: slot_index,
                pack_id: pack_id.to_string(),
            })
        })
        .collect();
    Ok(P4AppearanceSlotState { active_slot, slots })
}

pub(super) fn p4_raw_transfer_fallback_slot(
    state: &P4AppearanceSlotState,
) -> Option<&P4AppearanceSlot> {
    if state.active_slot != Some(P4_RAW_APPEARANCE_SLOT) {
        return None;
    }
    state
        .slots
        .iter()
        .find(|slot| slot.slot == P4_BUILTIN_APPEARANCE_SLOT)
}

// A protected factory appearance is addressed by its slot identity, not the
// desktop bundle hash (which may differ after audio-only product updates).
pub(crate) fn p4_builtin_slot(state: &P4AppearanceSlotState) -> Result<&P4AppearanceSlot, String> {
    state.slots.iter().find(|slot| slot.slot == P4_BUILTIN_APPEARANCE_SLOT)
        .ok_or_else(|| "设备内置形象不可用；请修复出厂素材。未覆盖自定义形象，也未自动重传。".to_string())
}

#[allow(dead_code)]
pub(super) fn parse_missing_asset_ack_phase(error: &str) -> Option<AppearanceAssetAckPhase> {
    if !error.contains("未收到板端素材 OTA 确认:") {
        return None;
    }
    if error.contains("phase=begin") {
        return Some(AppearanceAssetAckPhase::Begin);
    }
    if error.contains("phase=stat") {
        return Some(AppearanceAssetAckPhase::Stat);
    }
    if error.contains("phase=file") {
        return Some(AppearanceAssetAckPhase::File);
    }
    if error.contains("phase=patch") {
        return Some(AppearanceAssetAckPhase::Patch);
    }
    if error.contains("phase=commit") {
        return Some(AppearanceAssetAckPhase::Commit);
    }
    None
}

#[allow(dead_code)]
pub(super) fn should_retry_appearance_with_legacy_full_sync(error: &str) -> bool {
    matches!(
        parse_missing_asset_ack_phase(error),
        Some(
            AppearanceAssetAckPhase::Stat
                | AppearanceAssetAckPhase::File
                | AppearanceAssetAckPhase::Patch
        )
    )
}

pub(super) fn p4_pack_digest(manifest_identity: &[u8]) -> Sha256 {
    let mut digest = Sha256::new();
    digest.update(b"pet-manager-p4-pack-v1\0");
    digest.update((manifest_identity.len() as u64).to_le_bytes());
    digest.update(manifest_identity);
    digest
}

pub(super) fn p4_pack_digest_file(digest: &mut Sha256, path: &str, size: u64) {
    digest.update((path.len() as u64).to_le_bytes());
    digest.update(path.as_bytes());
    digest.update(size.to_le_bytes());
}

pub(crate) fn verified_p4_payload_snapshot(payloads: &[(String, Vec<u8>)], pack_id: &str) -> bool {
    let mut assets = payloads.iter();
    let Some((path, manifest)) = assets.next() else { return false; };
    if path != "p4/manifest.json" { return false; }
    let Ok(mut manifest) = serde_json::from_slice::<Value>(manifest) else { return false; };
    if manifest["packId"] != pack_id { return false; }
    manifest["packId"] = Value::String(String::new());
    let Ok(identity) = crate::json_canonical::canonical_vec(&manifest) else { return false; };

    let mut ordered: Vec<_> = assets.collect();
    ordered.sort_by(|left, right| left.0.cmp(&right.0));
    let mut digest = p4_pack_digest(&identity);
    for (path, bytes) in ordered {
        p4_pack_digest_file(&mut digest, path, bytes.len() as u64);
        digest.update(bytes);
    }
    format!("{:x}", digest.finalize()) == pack_id
}

#[cfg(test)]
#[test]
fn p4_payload_snapshot_verifies_the_bytes_that_will_be_transferred() {
    let manifest = serde_json::json!({ "packId": "", "format": "p4-h264-v1" });
    let identity = crate::json_canonical::canonical_vec(&manifest).unwrap();
    let mut digest = p4_pack_digest(&identity);
    p4_pack_digest_file(&mut digest, "p4/idle.h264", 3);
    digest.update([1, 2, 3]);
    let pack_id = format!("{:x}", digest.finalize());
    let mut manifest = manifest;
    manifest["packId"] = Value::String(pack_id.clone());
    let mut snapshot = vec![
        ("p4/manifest.json".into(), serde_json::to_vec(&manifest).unwrap()),
        ("p4/idle.h264".into(), vec![1, 2, 3]),
    ];
    assert!(verified_p4_payload_snapshot(&snapshot, &pack_id));
    snapshot[1].1[1] = 9;
    assert!(!verified_p4_payload_snapshot(&snapshot, &pack_id));
}

pub(super) fn compute_p4_pack_id(
    assets: &[AppearanceAssetEntry],
    manifest_identity: &[u8],
) -> Result<String, String> {
    let mut ordered = assets.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| left.device_path.cmp(&right.device_path));
    let mut digest = p4_pack_digest(manifest_identity);
    for asset in ordered {
        let mut file = std::fs::File::open(&asset.source_path).map_err(|error| {
            format!(
                "open P4 pack asset failed {}: {}",
                asset.source_path.display(),
                error
            )
        })?;
        let size = file
            .metadata()
            .map_err(|error| {
                format!(
                    "stat P4 pack asset failed {}: {}",
                    asset.source_path.display(),
                    error
                )
            })?
            .len();
        p4_pack_digest_file(&mut digest, &asset.device_path, size);
        let mut buffer = [0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer).map_err(|error| {
                format!(
                    "read P4 pack asset failed {}: {}",
                    asset.source_path.display(),
                    error
                )
            })?;
            if read == 0 {
                break;
            }
            digest.update(&buffer[..read]);
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub(super) fn p4_pack_id_from_assets(assets: &[AppearanceAssetEntry]) -> Result<String, String> {
    let manifest = assets
        .iter()
        .find(|asset| asset.device_path == "p4/manifest.json")
        .ok_or_else(|| "P4 pack manifest is missing".to_string())?;
    let value: Value = serde_json::from_slice(
        &std::fs::read(&manifest.source_path)
            .map_err(|error| format!("read P4 pack manifest failed: {error}"))?,
    )
    .map_err(|error| format!("parse P4 pack manifest failed: {error}"))?;
    p4_pack_id_from_manifest(&value)
}

pub(super) fn p4_pack_id_from_manifest(value: &Value) -> Result<String, String> {
    value
        .get("packId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "P4 pack manifest does not contain packId".to_string())
}
