/*
 * [Input] ESP-IDF application images plus post-reboot P4 diagnostics.
 * [Output] Firmware image metadata/preflight, capability-sized adaptive Base64
 *          wire chunks, OTA limits/errors, and validated reboot results.
 * [Pos] Pure firmware transaction contract beneath usb_serial.rs.
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::time::Duration;

// Protocol-schema-6 firmware fixes the OTA idle-clock race and advertises a
// decoded 4 KiB receiver with a 32 KiB JSON line buffer. Keep three bytes below
// that decoded ceiling so full Base64 chunks have no padding. Schema-5 boards
// have the same receiver budget but may spuriously clear a live transaction;
// the desktop stops rather than guessing whether that transaction survived.
// Older receivers retain the sub-4-KiB wire line below. Every size is drained
// through short physical serial writes.
pub(super) const P4_FIRMWARE_FAST_CHUNK_SIZE: usize = 4_092;
pub(super) const P4_FIRMWARE_CHUNK_SIZE: usize = 2_046;
pub(super) const P4_FIRMWARE_FALLBACK_CHUNK_SIZE: usize = 1_020;
pub(super) const P4_FIRMWARE_SAFE_CHUNK_SIZE: usize = 510;
pub(super) const P4_FIRMWARE_FAST_PROTOCOL_SCHEMA: u32 = 6;
pub(super) const P4_FIRMWARE_IDLE_CLOCK_BUG_SCHEMA: u32 = 5;
pub(super) const P4_FIRMWARE_CORRUPTION_RETRIES_BEFORE_FALLBACK: usize = 3;
pub(super) const P4_FIRMWARE_RECOVERY_SUCCESS_STREAK: usize = 32;
pub(super) const P4_FIRMWARE_MAX_IMAGE_SIZE: usize = 0x300000;
#[allow(dead_code)]
pub(super) const P4_FIRMWARE_ACK_TIMEOUT: Duration = Duration::from_secs(5);
// Leave room for a slow flash write or delayed USB delivery. Healthy chunks
// still advance as soon as their acknowledgement arrives.
pub(super) const P4_FIRMWARE_CHUNK_ACK_TIMEOUT: Duration = Duration::from_millis(750);
pub(super) const P4_FIRMWARE_COMMIT_ACK_TIMEOUT: Duration = Duration::from_secs(3);
pub(super) const P4_FIRMWARE_RECONNECT_TIMEOUT: Duration = Duration::from_secs(90);
pub(super) const P4_FIRMWARE_CHUNK_MAX_ATTEMPTS: usize = 20;
pub(super) const P4_FIRMWARE_PROJECT_NAME: &str = "pet_manager_p4_runtime";
pub(super) const ESP_IMAGE_HEADER_SIZE: usize = 24;
pub(super) const ESP_IMAGE_SEGMENT_HEADER_SIZE: usize = 8;
pub(super) const ESP_APP_DESC_SIZE: usize = 256;
pub(super) const ESP_APP_DESC_MAGIC: u32 = 0xABCD_5432;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareUpdateResult {
    pub transfer_id: String,
    pub bytes: u64,
    pub sha256: String,
    pub target_partition: String,
    pub version: String,
    pub project_name: String,
    pub connection_id: String,
    pub image_state: String,
    pub pending_reboot: bool,
    pub font_sync_pending: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirmwareImageInfo {
    pub version: String,
    pub project_name: String,
    pub bytes: u64,
    #[serde(skip)]
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EspIdfAppDescriptor {
    pub(super) version: String,
    pub(super) project_name: String,
}

#[derive(Debug)]
pub(super) enum FirmwareCommandError {
    Send(String),
    Timeout { phase: String },
    Rejected(String),
}

// A desktop image ceiling never enlarges an existing device's physical slot.
// Check its current table before any stale-transfer abort or begin/erase.
pub(super) fn ensure_device_firmware_headroom(status:&Value,image_bytes:usize)->Result<(),String> {
    let size=status.pointer("/nextPartition/size").and_then(Value::as_u64)
        .filter(|v|*v>0 && *v<=P4_FIRMWARE_MAX_IMAGE_SIZE as u64 && *v%4096==0)
        .ok_or("无法确认设备实际 OTA 分区容量；未开始更新，也未清除任何传输")?;
    let next=status.pointer("/nextPartition/label").and_then(Value::as_str);
    let running=status.pointer("/runningPartition/label").and_then(Value::as_str);
    if status["supported"]!=true || !matches!(next,Some("ota_0"|"ota_1")) || !matches!(running,Some("ota_0"|"ota_1")) || next==running {
        return Err("设备未提供独立的 OTA 更新槽，未开始更新".into());
    }
    ensure_ota_capacity(size, image_bytes)
}

pub(crate) fn ensure_ota_capacity(size: u64, image_bytes: usize) -> Result<(), String> {
    const MIN_HEADROOM: u64 = 131_072;
    if size == 0 || size > P4_FIRMWARE_MAX_IMAGE_SIZE as u64 || size % 4096 != 0 {
        return Err("无法确认设备实际 OTA 分区容量".into());
    }
    if image_bytes==0 || (image_bytes as u64).checked_add(MIN_HEADROOM).is_none_or(|need|need>size) {
        return Err("设备当前 OTA 分区余量不足，须保留至少 128 KiB。普通 OTA 不会扩大分区；如需调整，请使用完整 USB 初始化流程（会清空设备资源）。此次未开始更新。".into());
    }
    Ok(())
}
#[cfg(test)]mod capacity_tests {
    use super::*;use serde_json::json;
    fn status(size:u64)->Value {json!({"supported":true,"runningPartition":{"label":"ota_0"},"nextPartition":{"label":"ota_1","size":size}})}
    #[test]fn actual_old_and_new_slots_keep_the_same_headroom_boundary(){
        for size in [0x280000,0x300000] {assert!(ensure_device_firmware_headroom(&status(size),size as usize-131072).is_ok());assert!(ensure_device_firmware_headroom(&status(size),size as usize-131071).is_err());}
        assert!(ensure_device_firmware_headroom(&status(0x280000),0x290000).is_err());
        assert!(ensure_device_firmware_headroom(&status(0x300000),0x290000).is_ok());
    }
    #[test]fn missing_coerced_oversize_and_same_slot_fail_closed(){
        for size in [Value::Null,json!("3145728"),json!(-1),json!(3145728.5),json!(0x400000)] {let mut s=status(0x300000);s["nextPartition"]["size"]=size;assert!(ensure_device_firmware_headroom(&s,1024).is_err());}
        let mut s=status(0x300000);s["nextPartition"]["label"]="ota_0".into();assert!(ensure_device_firmware_headroom(&s,1024).is_err());
        assert!(ensure_device_firmware_headroom(&status(0x300000),0).is_err());
    }
}

// A free-text rejection is not proof that the requested bytes were un-applied.
// The current firmware emits this exact shape before esp_ota_write and before
// advancing its progress. Missing/contradictory fields must remain Unknown.
pub(super) fn chunk_rejection_unapplied(
    ack: &Value, request: &Value, expected_next: u64, expected_bytes: u64, binary: bool,
) -> bool {
    let Some(sequence) = expected_next.checked_sub(1) else { return false; };
    let Some(size) = request["decodedSize"].as_u64().filter(|v| *v > 0) else { return false; };
    let Some(offset) = expected_bytes.checked_sub(size) else { return false; };
    ack["ok"].as_bool() == Some(false)
        && ack["error"].as_str() == Some(if binary { "firmware chunk crc mismatch" } else { "firmware chunk base64 mismatch" })
        && ack["phase"] == "chunk"
        && request["transferId"].as_str().is_some_and(|id| !id.is_empty() && ack["transferId"].as_str() == Some(id))
        && request["seq"].as_u64() == Some(sequence)
        && ack["seq"].as_u64() == Some(sequence)
        && ack["nextSequence"].as_u64() == Some(sequence)
        && ack["receivedBytes"].as_u64() == Some(offset)
        && ack["chunkBytes"].as_u64() == Some(0)
        && ack["duplicate"].as_bool() == Some(false)
}

pub(super) fn firmware_corruption_fallback_size(
    current_size: usize,
    error: &FirmwareCommandError,
) -> Option<usize> {
    if !matches!(
        error,
        FirmwareCommandError::Rejected(message)
            if message == "firmware chunk base64 mismatch"
    ) {
        return None;
    }
    if current_size > P4_FIRMWARE_CHUNK_SIZE {
        Some(P4_FIRMWARE_CHUNK_SIZE)
    } else if current_size > P4_FIRMWARE_FALLBACK_CHUNK_SIZE {
        Some(P4_FIRMWARE_FALLBACK_CHUNK_SIZE)
    } else if current_size > P4_FIRMWARE_SAFE_CHUNK_SIZE {
        Some(P4_FIRMWARE_SAFE_CHUNK_SIZE)
    } else {
        None
    }
}

pub(super) fn preferred_firmware_chunk_size(protocol_schema: u32, capabilities: &Value) -> usize {
    let advertised_max = capabilities
        .pointer("/firmwareUpdate/chunkBytes")
        .and_then(Value::as_u64)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or_default();
    if protocol_schema >= P4_FIRMWARE_FAST_PROTOCOL_SCHEMA
        && advertised_max >= P4_FIRMWARE_FAST_CHUNK_SIZE
    {
        P4_FIRMWARE_FAST_CHUNK_SIZE
    } else if protocol_schema == P4_FIRMWARE_IDLE_CLOCK_BUG_SCHEMA
        && advertised_max >= P4_FIRMWARE_FAST_CHUNK_SIZE
    {
        P4_FIRMWARE_FAST_CHUNK_SIZE
    } else {
        P4_FIRMWARE_CHUNK_SIZE
    }
}

pub(super) fn initial_firmware_chunk_size(protocol_schema: u32, preferred_size: usize) -> usize {
    if protocol_schema == P4_FIRMWARE_IDLE_CLOCK_BUG_SCHEMA {
        preferred_size.min(P4_FIRMWARE_SAFE_CHUNK_SIZE)
    } else {
        preferred_size
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum FirmwareChunkProgress {
    Applied,
    Unchanged,
    Unknown,
}

pub(super) fn firmware_chunk_progress(
    status: &Value,
    transfer_id: &str,
    total_bytes: u64,
    sequence: u64,
    before_bytes: u64,
    after_bytes: u64,
) -> FirmwareChunkProgress {
    use FirmwareChunkProgress::*;
    if status["active"].as_bool() != Some(true)
        || status["transferId"].as_str() != Some(transfer_id)
        || status["expectedBytes"].as_u64() != Some(total_bytes) {
        return Unknown;
    }
    let reported_sequence = status["nextSequence"].as_u64();
    let reported_bytes = status["receivedBytes"].as_u64();
    if reported_sequence == sequence.checked_add(1) && reported_bytes == Some(after_bytes) {
        Applied
    } else if reported_sequence == Some(sequence) && reported_bytes == Some(before_bytes) {
        Unchanged
    } else {
        Unknown
    }
}

pub(super) fn firmware_chunk_error_is_retryable(error: &FirmwareCommandError) -> bool {
    match error {
        // Timeout is an unknown write outcome, never permission to replay.
        FirmwareCommandError::Timeout { .. } => false,
        FirmwareCommandError::Rejected(message) => {
            message == "firmware chunk base64 mismatch"
        }
        FirmwareCommandError::Send(_) => false,
    }
}

pub(super) fn firmware_recovery_chunk_size(
    current_size: usize,
    preferred_size: usize,
    successful_chunks: usize,
) -> Option<usize> {
    if current_size >= preferred_size || successful_chunks < P4_FIRMWARE_RECOVERY_SUCCESS_STREAK {
        return None;
    }
    let next_size = if current_size < P4_FIRMWARE_FALLBACK_CHUNK_SIZE {
        P4_FIRMWARE_FALLBACK_CHUNK_SIZE
    } else if current_size < P4_FIRMWARE_CHUNK_SIZE {
        P4_FIRMWARE_CHUNK_SIZE
    } else {
        P4_FIRMWARE_FAST_CHUNK_SIZE
    };
    Some(next_size.min(preferred_size))
}

impl std::fmt::Display for FirmwareCommandError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Send(error) | Self::Rejected(error) => formatter.write_str(error),
            Self::Timeout { phase } => {
                write!(
                    formatter,
                    "firmware OTA acknowledgement timed out at {phase}"
                )
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct VerifiedFirmware {
    pub(super) partition: String,
    pub(super) image_state: String,
}

fn parse_descriptor_string(bytes: &[u8], field_name: &str) -> Result<String, String> {
    let end = bytes
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(bytes.len());
    let value = std::str::from_utf8(&bytes[..end])
        .map_err(|_| format!("ESP-IDF app descriptor {field_name} is not valid UTF-8"))?
        .trim();
    if value.is_empty() {
        return Err(format!(
            "ESP-IDF app descriptor {field_name} must not be empty"
        ));
    }
    Ok(value.to_string())
}

pub(super) fn parse_esp_idf_app_descriptor(firmware: &[u8]) -> Result<EspIdfAppDescriptor, String> {
    let descriptor_offset = ESP_IMAGE_HEADER_SIZE + ESP_IMAGE_SEGMENT_HEADER_SIZE;
    let descriptor_end = descriptor_offset + ESP_APP_DESC_SIZE;
    if firmware.len() < descriptor_end {
        return Err("selected file is too small to contain an ESP-IDF app descriptor".to_string());
    }
    if firmware[0] != 0xE9 {
        return Err("selected file is not an ESP-IDF application image".to_string());
    }

    let first_segment_size = u32::from_le_bytes(
        firmware[ESP_IMAGE_HEADER_SIZE + 4..ESP_IMAGE_HEADER_SIZE + 8]
            .try_into()
            .map_err(|_| "ESP-IDF first segment header is truncated".to_string())?,
    ) as usize;
    if first_segment_size < ESP_APP_DESC_SIZE
        || descriptor_offset
            .checked_add(first_segment_size)
            .is_none_or(|end| end > firmware.len())
    {
        return Err("ESP-IDF first segment does not contain a complete app descriptor".to_string());
    }

    let magic = u32::from_le_bytes(
        firmware[descriptor_offset..descriptor_offset + 4]
            .try_into()
            .map_err(|_| "ESP-IDF app descriptor is truncated".to_string())?,
    );
    if magic != ESP_APP_DESC_MAGIC {
        return Err("ESP-IDF app descriptor magic is invalid".to_string());
    }

    let version = parse_descriptor_string(
        &firmware[descriptor_offset + 16..descriptor_offset + 48],
        "version",
    )?;
    let project_name = parse_descriptor_string(
        &firmware[descriptor_offset + 48..descriptor_offset + 80],
        "projectName",
    )?;
    if project_name != P4_FIRMWARE_PROJECT_NAME {
        return Err(format!(
            "firmware projectName must be {P4_FIRMWARE_PROJECT_NAME}, got {project_name}"
        ));
    }

    Ok(EspIdfAppDescriptor {
        version,
        project_name,
    })
}

pub(crate) fn inspect_firmware_image(
    path: &std::path::Path,
    target: super::firmware_chip::P4ChipTarget,
    board: super::firmware_chip::P4BoardModel,
) -> Result<FirmwareImageInfo, String> {
    let (info, _) = read_firmware_image(path, target, board)?;
    Ok(info)
}

pub(crate) fn read_firmware_image(
    path: &std::path::Path,
    target: super::firmware_chip::P4ChipTarget,
    board: super::firmware_chip::P4BoardModel,
) -> Result<(FirmwareImageInfo, Vec<u8>), String> {
    use std::io::Read;
    if !path.is_file() {
        return Err("请选择有效的固件文件。".into());
    }
    let file = std::fs::File::open(path).map_err(|_| "无法打开固件文件。")?;
    let mut firmware = Vec::new();
    file.take((P4_FIRMWARE_MAX_IMAGE_SIZE + 1) as u64)
        .read_to_end(&mut firmware).map_err(|_| "无法读取固件文件。")?;
    if firmware.is_empty() || firmware.len() > P4_FIRMWARE_MAX_IMAGE_SIZE {
        return Err(format!(
            "firmware image must be 1..={} bytes, got {}",
            P4_FIRMWARE_MAX_IMAGE_SIZE,
            firmware.len()
        ));
    }
    let range = super::firmware_chip::firmware_chip_range(&firmware)?;
    super::firmware_chip::validate_firmware_chip(range, target)?;
    let descriptor = parse_esp_idf_app_descriptor(&firmware)?;
    if !board.image_version_matches(&descriptor.version) {
        return Err("固件板型标记缺失或不匹配".into());
    }
    // ESP-IDF appends its native digest after the final segment. Check the same
    // immutable bytes on every path, including manually selected USB images.
    let end = firmware.len() - 32;
    if firmware[23] != 1 || <[u8; 32]>::from(Sha256::digest(&firmware[..end])) != firmware[end..] {
        return Err("固件校验失败，镜像摘要缺失或不匹配".into());
    }
    Ok((FirmwareImageInfo {
        version: descriptor.version,
        project_name: descriptor.project_name,
        bytes: firmware.len() as u64,
        sha256: Sha256::digest(&firmware).into(),
    }, firmware))
}

pub(super) const COMMIT_UNKNOWN: &str = "firmware_commit_unconfirmed";

pub(super) fn matches_new_identity(
    identity: &Value, board: &str, previous_boot: &str, expected_elf: &[u8],
) -> bool {
    let boot = identity["bootId"].as_str().unwrap_or_default();
    identity["engine"] == "p4-evidence-identity-v1"
        && identity["boardDeviceId"] == board
        && !board.is_empty() && !previous_boot.is_empty()
        && boot.len() == 16 && boot.bytes().all(|b| b.is_ascii_hexdigit())
        && boot != previous_boot
        && expected_elf.len() == 32 && expected_elf.iter().any(|&byte| byte != 0)
        && identity["appElfSha256"] == expected_elf.iter().map(|b| format!("{b:02x}")).collect::<String>()
}

#[test]
fn lost_commit_requires_exact_image_and_a_new_boot_on_the_expected_board() {
    let mut identity = serde_json::json!({"engine":"p4-evidence-identity-v1", "boardDeviceId":"p4-one",
        "bootId":"aaaa1111aaaa1111", "appElfSha256":"22".repeat(32)});
    let previous = "eeee1111eeee1111";
    assert!(matches_new_identity(&identity, "p4-one", previous, &[0x22;32]));
    assert!(!matches_new_identity(&identity, "p4-two", previous, &[0x22;32]));
    assert!(!matches_new_identity(&identity, "p4-one", "aaaa1111aaaa1111", &[0x22;32]));
    assert!(!matches_new_identity(&identity, "p4-one", previous, &[0x12;32]));
    identity["appElfSha256"] = Value::Null;
    assert!(!matches_new_identity(&identity, "p4-one", previous, &[0x22;32]));
}

pub(super) fn evaluate_firmware_validation(
    diagnostics: &Value,
    expected_version: &str,
    expected_partition: &str,
    original_version: &str,
    original_partition: &str,
    baseline_boot_count: u64,
) -> Result<Option<VerifiedFirmware>, &'static str> {
    let boot_count = diagnostics
        .get("bootCount")
        .and_then(Value::as_u64)
        .ok_or("ota_boot_count_missing")?;
    if boot_count <= baseline_boot_count {
        return Ok(None);
    }

    let runtime = diagnostics
        .get("runtime")
        .and_then(Value::as_object)
        .ok_or("ota_runtime_missing")?;
    let version = runtime
        .get("firmware")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let partition = runtime
        .get("runningPartition")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let image_state = runtime
        .get("imageState")
        .and_then(Value::as_str)
        .unwrap_or_default();

    if !original_version.is_empty()
        && !original_partition.is_empty()
        && original_partition != expected_partition
        && version == original_version
        && partition == original_partition
    {
        return Err(crate::firmware_rollback::ROLLED_BACK);
    }
    if version != expected_version {
        return Err("ota_version_mismatch");
    }
    if partition != expected_partition {
        return Err("ota_partition_mismatch");
    }

    match image_state {
        "valid" => Ok(Some(VerifiedFirmware {
            partition: partition.to_string(),
            image_state: image_state.to_string(),
        })),
        "pending_verify" | "new" => Ok(None),
        "" => Err("ota_image_state_missing"),
        _ => Err("ota_image_state_invalid"),
    }
}

#[cfg(test)]
mod ack_rejection_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rollback_requires_a_new_boot_of_the_prior_version_and_partition() {
        let mut diagnostics = json!({
            "bootCount": 4,
            "runtime": {"firmware": "1.0.0", "runningPartition": "ota_0", "imageState": "valid"}
        });
        let evaluate = |data: &Value| {
            evaluate_firmware_validation(data, "2.0.0", "ota_1", "1.0.0", "ota_0", 4)
        };
        assert!(matches!(evaluate(&diagnostics), Ok(None)));
        diagnostics["bootCount"] = json!(6);
        assert_eq!(evaluate(&diagnostics).unwrap_err(), crate::firmware_rollback::ROLLED_BACK);
        diagnostics["runtime"]["runningPartition"] = json!("ota_1");
        assert_eq!(evaluate(&diagnostics).unwrap_err(), "ota_version_mismatch");
    }

    #[test]
    fn chunk_timeout_progress_must_prove_exact_transfer_and_boundary() {
        let before = json!({"active":true,"transferId":"tx","expectedBytes":512,
            "nextSequence":2,"receivedBytes":32});
        let classify = |status: &Value| firmware_chunk_progress(status, "tx", 512, 2, 32, 48);
        assert_eq!(classify(&before), FirmwareChunkProgress::Unchanged);
        let mut after = before.clone();
        after["nextSequence"] = 3.into();
        assert_eq!(classify(&after), FirmwareChunkProgress::Unknown);
        after["receivedBytes"] = 48.into();
        assert_eq!(classify(&after), FirmwareChunkProgress::Applied);
        for (key, bad) in [("transferId", json!("other")), ("active", json!(false)),
            ("expectedBytes", json!(1024)), ("receivedBytes", json!(49)), ("nextSequence", json!(null))] {
            let mut status = after.clone();
            status[key] = bad;
            assert_eq!(classify(&status), FirmwareChunkProgress::Unknown);
        }
    }

    #[test]
    fn only_complete_unadvanced_base64_rejection_proves_not_applied() {
        let request=json!({"transferId":"tx","seq":2,"decodedSize":16});
        let ack=json!({"transferId":"tx","phase":"chunk","ok":false,"error":"firmware chunk base64 mismatch",
            "seq":2,"nextSequence":2,"receivedBytes":32,"chunkBytes":0,"duplicate":false});
        assert!(chunk_rejection_unapplied(&ack,&request,3,48,false));
        for (key,value) in [("ok",json!(null)),("ok",json!("false")),("seq",json!(1)),
            ("nextSequence",json!(3)),("receivedBytes",json!(48)),("chunkBytes",json!(16)),
            ("duplicate",json!(true)),("duplicate",json!(null)),("transferId",json!("other")),
            ("error",json!("prefix firmware chunk base64 mismatch")),("phase",json!("commit"))] {
            let mut bad=ack.clone();bad[key]=value;
            assert!(!chunk_rejection_unapplied(&bad,&request,3,48,false),"{key}: {bad}");
        }
        for key in ["ok","seq","nextSequence","receivedBytes","chunkBytes","duplicate","transferId","phase","error"] {
            let mut bad=ack.clone();bad.as_object_mut().unwrap().remove(key);
            assert!(!chunk_rejection_unapplied(&bad,&request,3,48,false),"missing {key}");
        }
        assert!(!chunk_rejection_unapplied(&ack,&request,0,48,false));
        assert!(!chunk_rejection_unapplied(&ack,&request,3,15,false));
        let near=FirmwareCommandError::Rejected("prefix firmware chunk base64 mismatch".into());
        assert!(!firmware_chunk_error_is_retryable(&near));
        assert!(firmware_corruption_fallback_size(P4_FIRMWARE_FAST_CHUNK_SIZE,&near).is_none());
    }
}
