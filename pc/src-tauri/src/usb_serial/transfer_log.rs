/*
 * [Input] Structured USB appearance and firmware transfer lifecycle/ack events.
 * [Output] Bounded JSONL diagnostics persisted under the current app-data directory.
 * [Pos] Release-safe USB transfer observability helper for usb_serial.
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

use serde_json::Value;
use sha2::{Digest,Sha256};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const TRANSFER_LOG_DIRECTORY: &str = "logs";
const TRANSFER_LOG_FILE: &str = "usb-transfer.jsonl";
const TRANSFER_LOG_BACKUP_FILE: &str = "usb-transfer.previous.jsonl";
const TRANSFER_LOG_MAX_BYTES: u64 = 4 * 1024 * 1024;

struct TransferLogState {
    path: PathBuf,
    writer: Mutex<Option<(fs::File, u64)>>,
}

static TRANSFER_LOG_STATE: OnceLock<TransferLogState> = OnceLock::new();

pub fn configure(app_data_dir: &Path) -> Result<PathBuf, String> {
    let log_dir = app_data_dir.join(TRANSFER_LOG_DIRECTORY);
    fs::create_dir_all(&log_dir).map_err(|error| {
        format!(
            "create USB transfer log directory failed {}: {error}",
            log_dir.display()
        )
    })?;
    let path = log_dir.join(TRANSFER_LOG_FILE);
    let configured = TRANSFER_LOG_STATE.get_or_init(|| TransferLogState {
        path: path.clone(),
        writer: Mutex::new(None),
    });
    record("logger", "configured", serde_json::json!({}));
    Ok(configured.path.clone())
}

pub fn record(scope: &str, event: &str, details: Value) {
    let Some(state) = TRANSFER_LOG_STATE.get() else {
        return;
    };
    let Ok(mut writer) = state.writer.lock() else {
        return;
    };
    if append_record_cached(&state.path, &mut writer, scope, event, details).is_err() {
        *writer = None;
        eprintln!("[usb-transfer-log] append failed");
    }
}

// Boot checkpoints are not in chronological order on the wire. Copy only
// known counters. Neither the full diagnostic nor the board identity is logged.
fn ota_boot_details(diagnostics: &Value, baseline: u64, elapsed: std::time::Duration) -> Value {
    let mut details = serde_json::json!({
        "elapsedMs": elapsed.as_millis(),
        "bootCountDelta": diagnostics["bootCount"].as_u64().and_then(|n| n.checked_sub(baseline)),
        "resetReasonCode": diagnostics["lastResetReasonCode"].as_u64().filter(|n| *n <= 255),
    });
    let stages = diagnostics["bootMemory"].as_array().map_or(&[][..], Vec::as_slice);
    for (stage, field) in [
        ("storage", "bootStorageMs"), ("first_frame", "bootFirstFrameMs"),
        ("catalog", "bootCatalogMs"), ("builtins", "bootBuiltinsMs"),
        ("rx_tasks", "bootRxMs"), ("ready", "bootReadyMs"),
    ] {
        let mut matches = stages.iter().filter(|entry| entry["stage"].as_str() == Some(stage));
        if let Some(ms) = matches.next().and_then(|entry| entry["uptimeMs"].as_u64()) {
            if ms <= u32::MAX as u64 && matches.next().is_none() {
                details[field] = Value::from(ms);
            }
        }
    }
    // These totals cover all file lookups since boot, not just migration.
    let lookup = &diagnostics["storage"]["lookupHint"];
    for (key, field) in [("negativeWallUs", "lookupMissUs"), ("negatives", "lookupMissCount")] {
        if let Some(n) = lookup[key].as_u64() {
            details[field] = Value::from(n);
        }
    }
    details
}

pub(super) fn record_ota_boot(diagnostics: &Value, baseline: u64, elapsed: std::time::Duration) {
    record("firmware", "validation_verified", ota_boot_details(diagnostics, baseline, elapsed));
}

fn encode_record_line(scope: &str, event: &str, details: Value) -> Result<Vec<u8>, String> {
    let timestamp_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let mut line = serde_json::to_vec(&serde_json::json!({
        "timestampMs": timestamp_ms,
        "scope": safe_label(scope),
        "event": safe_label(event),
        "details": diagnostic_details(&details, 0),
    }))
    .map_err(|error| format!("encode USB transfer log failed: {error}"))?;
    line.push(b'\n');
    Ok(line)
}

fn append_record_cached(
    path: &Path,
    cached: &mut Option<(fs::File, u64)>,
    scope: &str,
    event: &str,
    details: Value,
) -> Result<(), String> {
    let should_check_disk = cached
        .as_ref()
        .map_or(true, |(_, bytes)| *bytes >= TRANSFER_LOG_MAX_BYTES);
    if should_check_disk {
        // Drop any open file handle before rename on Windows.
        *cached = None;
        rotate_if_needed(path)?;
    }
    let line = encode_record_line(scope, event, details)?;
    if cached.is_none() {
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|error| format!("open USB transfer log failed {}: {error}", path.display()))?;
        let current_len = file.metadata().map(|m| m.len()).unwrap_or(0);
        *cached = Some((file, current_len));
    }
    let (file, written) = cached.as_mut().expect("transfer log handle initialized");
    file.write_all(&line)
        .map_err(|error| format!("write USB transfer log failed {}: {error}", path.display()))?;
    *written = written.saturating_add(line.len() as u64);
    Ok(())
}

#[cfg(test)]
fn append_record(path: &Path, scope: &str, event: &str, details: Value) -> Result<(), String> {
    let mut transient = None;
    append_record_cached(path, &mut transient, scope, event, details)
}

// Diagnostic output is a separate, deliberately smaller schema than the wire
// protocol. Never serialize a peer response, free-form error, path, content
// digest or stable device/user identifier verbatim, even inside a nested ACK.
pub(crate) fn diagnostic_details(details: &Value, depth: usize) -> Value {
    let mut clean = serde_json::Map::new();
    let Some(fields) = details.as_object() else { return Value::Object(clean); };
    for (key, value) in fields {
        if matches!(key.as_str(),"transferId"|"transactionId"|"sha256"|"contentHash") {
            if let Some(raw)=value.as_str().filter(|v|!v.is_empty()&&v.len()<=128){
                let token=format!("{:x}",Sha256::digest(raw.as_bytes()));
                clean.insert(format!("{key}Token"),Value::String(token[..16].to_owned()));
            }
            continue;
        }
        let permitted_number = matches!(key.as_str(),
            "index" | "seq" | "sequence" | "offset" | "size" | "files" | "bytes" |
            "fileCount" | "totalBytes" | "rawBytes" | "chunkBytes" | "initialChunkBytes" |
            "chunks" | "attempt" | "attempts" | "transactionAttempt" | "generation" |
            "baud" | "timeoutMs" | "elapsedMs" | "transactionElapsedMs" |
            "readyElapsedMs" | "rawWriteElapsedMs" | "effectiveBytesPerSecond" |
            "rawBlocks" | "rawIntentUs" | "rawHeaderUs" | "rawReadyWaitUs" |
            "rawBodyUs" | "rawTerminalWaitUs" | "rawConfirmedUs" |
            "expectedBytes" | "actualBytes" | "occurrences" | "totalLines" |
            "decodedBytes" | "lineBytes" | "decodedSize" | "fileIndex" | "chunkIndex" | "nulChars" | "replacementChars" | "core" |
            "lastAckNextSequence" | "lastAckReceivedBytes" | "protocolSchema" |
            "bootCountDelta" | "resetReasonCode" | "writtenBytes" | "retries" | "osError" |
            "bootStorageMs" | "bootFirstFrameMs" | "bootCatalogMs" | "bootBuiltinsMs" |
            "bootRxMs" | "bootReadyMs" | "lookupMissCount" | "lookupMissUs" |
            "binaryFrames" | "jsonFrames" | "writeMs" | "ackWaitMs" | "maxSliceBytes" |
            "deviceElapsedMs" | "erasePercent" | "eraseWindowAttempts" | "eraseWindowAckMs");
        let permitted_bool = matches!(key.as_str(),
            "ok" | "authenticated" | "resetProven" | "framed" | "rawBoundaryProven" |
            "rawBodyWritten" | "intentPersisted" | "automaticCleanup" | "automaticRetry" |
            "writeStarted" | "writeCompleted" | "mutationReplayed" | "newAttempt" |
            "originalPayloadRetained" | "legacyRelease" | "connectedAfter");
        if (permitted_number && value.as_u64().is_some()) || (permitted_bool && value.is_boolean()) {
            clean.insert(key.clone(), value.clone());
        } else if value.is_string() && matches!(key.as_str(), "scope" | "phase" | "stage" | "outcome" | "kind" | "reason" |
            "errorKind" | "errorCode" | "lastAckPhase" | "transport" | "byteScope" | "ack" | "oldResult") {
            if let Some(label) = value.as_str() {
                clean.insert(key.clone(), Value::String(safe_label(label).into()));
            }
        } else if depth < 2 && matches!(key.as_str(), "metadata" | "response" | "ack") && value.is_object() {
            clean.insert(key.clone(), diagnostic_details(value, depth + 1));
        }
    }
    Value::Object(clean)
}

// Diagnostic only. Peer text must never authorize a retry or enter the log.
// R373 and older can omit errorCode even on an explicit negative commit ACK.
pub(super) fn widget_commit_log_code<'a>(code: &'a str, ack: Option<&Value>) -> &'a str {
    if code != "none" {
        return code;
    }
    let Some(ack) = ack.filter(|ack| ack["ok"] == false) else { return "none" };
    match ack["msg"].as_str().and_then(|msg| msg.strip_prefix("component commit failed: ")) {
        Some("catalog allocation/validation") => "commit_staging_failed",
        Some("widget failed") => "commit_widget_failed",
        Some("buttons failed") => "commit_buttons_failed",
        Some("thumbnail failed") => "commit_thumbnail_failed",
        Some("title failed") => "commit_title_failed",
        Some("sprites failed") => "commit_sprites_failed",
        Some("media failed") => "commit_media_failed",
        Some("readback failed") => "commit_readback_failed",
        _ => "none",
    }
}

pub(crate) fn safe_label(label: &str) -> &str {
    match label {
        "logger" | "connection" | "appearance" | "firmware" | "widget" |
        "inventory_read" | "upload_timing" | "commit_receipt" | "configured" | "probe" | "failed" | "verified" | "stage" |
        "failure_metadata" | "transaction_started" | "transaction_failed" |
        "transaction_committed" | "native_transaction_started" | "native_transaction_committed" |
        "native_file_started" | "file_started" | "file_committed" | "builtin_activated" |
        "begin_acknowledged" | "commit_acknowledged" | "chunk_attempt" | "chunk_attempt_failed" | "chunk_timeout_status_applied" | "chunk_timeout_status_retry" |
        "validation_reconnected" | "validation_reconnect_started" | "validation_same_port_rebound" | "validation_timeout" | "validation_failed" |
        "validation_reconnect_failed" | "validation_query_failed" | "validation_pending" |
        "validation_rejected" | "validation_verified" | "validate" | "validate_boot" |
        "task_watchdog" | "interrupt_watchdog" | "panic" | "stack_guard" | "boot_reset" |
        "nul" | "lossy_text" | "invalid_json" | "other_text" | "connected" |
        "ota_boot_count_missing" | "ota_runtime_missing" | "ota_rollback" |
        "ota_version_mismatch" | "ota_partition_mismatch" |
        "ota_image_state_missing" | "ota_image_state_invalid" |
        "abort_requested" | "raw_ready_rejected" | "raw_ready_ack" | "raw_chunk_send_failed" |
        "raw_chunk_ack" | "device_numeric_trace" | "unparsed_line" | "device_fault_hint" |
        "device_abort_site" | "control_integrity_rejected" | "diagnostic_failed_frame_capture" |
        "serial_read_ended" | "serial_write_failed" | "result_unknown_no_replay" |
        "heartbeat" | "bulk" | "app_snapshot" | "control" | "diagnostics_query" |
        "live_write_failed" | "live_write_recovered" | "audio_chunk" |
        "audio_partial_line_discarded" | "zero_progress_transient" | "hard_or_partial_or_unknown_write" |
        "would_block" | "interrupted" | "broken_pipe" | "not_connected" | "write_progress_unknown" |
        "not_submitted" | "activation_failure" | "current_intent_observed_quiescent" | "slot_query_failed" | "slot_query_busy" |
        "slot_query_snapshot_changed" | "slot_query_other" | "checking_cache" |
        "slot_decision" | "custom_absent" | "different_pack" | "already_active" | "activate_cached" |
        "comparing_assets" | "preparing_slot" | "waiting_storage" |
        "clearing_slot" | "erasing_raw" | "reclaiming_storage" | "verifying_assets" |
        "phase_started" | "phase_ack" | "phase_timed_out" | "phase_wait_disconnected" |
        "phase_send_failed" | "phase_ack_invalid" | "transaction_completed" | "status" |
        "commit_storage_deferred" | "commit_audio_busy" | "commit_storage_interrupted" |
        "commit_staging_failed" | "commit_widget_failed" | "commit_buttons_failed" |
        "commit_thumbnail_failed" | "commit_title_failed" | "commit_sprites_failed" |
        "commit_media_failed" | "commit_readback_failed" |
        "begin" | "chunk" | "raw-chunk" | "raw-ready" | "commit" | "abort" | "file" | "activate" | "slot-query" |
        "idle" | "unknown" | "pending" | "accepted" | "rejected" | "timeout" |
        "read" | "write" | "probe_hello" | "live" | "preparing_storage" | "transferring" |
        "preparing" | "activating" | "validating" | "completed" | "cancelled" |
        "uart-raw-v1" | "json-base64-v1" | "native-usb" | "wifi" | "body" | "physical_line" |
        "header" | "length" | "hash" | "required_prefix" | "negotiation" | "utf8" |
        "admission" | "ack" | "response" | "admission_failed" | "write_failed" |
        "post_write_failed" | "ack_timeout" | "ack_channel_closed" | "ack_read_failed" |
        "malformed_response" | "device_rejected" | "none" | "not_observed" |
        "positive" | "exact_negative" | "malformed" | "audio" | "video" => label,
        _ => "other",
    }
}

fn rotate_if_needed(path: &Path) -> Result<(), String> {
    let Ok(metadata) = fs::metadata(path) else {
        return Ok(());
    };
    if metadata.len() < TRANSFER_LOG_MAX_BYTES {
        return Ok(());
    }
    let backup = path.with_file_name(TRANSFER_LOG_BACKUP_FILE);
    if backup.exists() {
        fs::remove_file(&backup).map_err(|error| {
            format!(
                "remove previous USB transfer log failed {}: {error}",
                backup.display()
            )
        })?;
    }
    fs::rename(path, &backup).map_err(|error| {
        format!(
            "rotate USB transfer log failed {} -> {}: {error}",
            path.display(),
            backup.display()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_timing_diagnostics_retain_only_bounded_numeric_fields() {
        let details = serde_json::json!({"metadata": {
            "rawBlocks":344, "rawIntentUs":19, "rawHeaderUs":4, "rawReadyWaitUs":8,
            "rawBodyUs":55, "rawTerminalWaitUs":10, "rawConfirmedUs":12,
            "rawPath":"private", "inputText":"private"
        }});
        let clean = diagnostic_details(&details, 0);
        assert_eq!(clean["metadata"].as_object().unwrap().len(), 7);
        assert_eq!(clean["metadata"]["rawBlocks"], 344);
        assert!(!clean.to_string().contains("private"));
        let bad = diagnostic_details(&serde_json::json!({"rawBlocks":"secret", "rawBodyUs":-1}), 0);
        assert!(bad.as_object().unwrap().is_empty());
    }

    #[test]
    fn validation_timing_is_numeric_and_stage_scoped() {
        let d = serde_json::json!({
            "boardDeviceId":"private-value", "bootCount":11, "lastResetReasonCode":3,
            "bootMemory":[
                {"stage":"builtins","uptimeMs":60423,"debug":"private-value"},
                {"stage":"catalog","uptimeMs":9530},
                {"stage":"storage","uptimeMs":"private-value"},
                {"stage":"ready","uptimeMs":1},{"stage":"ready","uptimeMs":2},
                {"stage":"private-value","uptimeMs":888}
            ],
            "storage":{"lookupHint":{"negatives":213,"negativeWallUs":46529425}}
        });
        let details = ota_boot_details(&d, 10, std::time::Duration::from_secs(76));
        let entry: Value = serde_json::from_slice(
            &encode_record_line("firmware", "validation_verified", details).unwrap()
        ).unwrap();
        assert_eq!(entry["event"], "validation_verified");
        assert_eq!(entry["details"], serde_json::json!({
            "bootCountDelta":1,"resetReasonCode":3,"elapsedMs":76000,
            "bootBuiltinsMs":60423,"bootCatalogMs":9530,"lookupMissCount":213,"lookupMissUs":46529425
        }));
        let legacy = ota_boot_details(&Value::Null, 10, std::time::Duration::ZERO);
        assert_eq!(diagnostic_details(&legacy, 0), serde_json::json!({"elapsedMs":0}));
        for label in ["task_watchdog","interrupt_watchdog","boot_reset","panic","stack_guard","abort"] {
            assert_eq!(safe_label(label), label);
        }
        assert_eq!(safe_label("task_watchdog: private-value"), "other");
    }

    #[test]
    fn appends_structured_jsonl_record() {
        let temp = tempfile::tempdir().expect("tempdir");
        let path = temp.path().join("transfer.jsonl");
        append_record(
            &path,
            "appearance",
            "raw_chunk_ack",
            serde_json::json!({ "index": 2, "ok": true }),
        )
        .expect("append record");
        let text = fs::read_to_string(path).expect("read record");
        let value: Value = serde_json::from_str(text.trim()).expect("valid json");
        assert_eq!(value["scope"], "appearance");
        assert_eq!(value["event"], "raw_chunk_ack");
        assert_eq!(value["details"]["index"], 2);
        assert_eq!(value["details"]["ok"], true);
    }

    #[test]
    fn drops_identifiers_paths_credentials_and_nested_peer_text() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("transfer.jsonl");
        let private = "synthetic-private-value";
        append_record(&path, private, private, serde_json::json!({
            "sourcePath": private, "boardDeviceId": private, "packId": private,
            "transferId": private, "error": private, "token": private,
            "phase": private, "index": private, "size": 4096, "ok": true,
            "response": {"path": private, "error": private, "index": 2, "ok": false,
                "metadata": {"sourcePath": private, "size": 128}},
            "unrecognized": {"size": 3, "secret": private}
        })).unwrap();
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains(private));
        let row: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(row["scope"], "other");
        assert_eq!(row["details"]["phase"], "other");
        assert_eq!(row["details"]["size"], 4096);
        assert_eq!(row["details"]["response"]["index"], 2);
        assert!(row["details"]["index"].is_null());
        assert!(row["details"]["unrecognized"].is_null());
    }

    #[test]
    fn rejects_wrong_types_and_unbounded_nesting() {
        let clean = diagnostic_details(&serde_json::json!({
            "bytes": -1, "index": 1.5, "ok": "true", "phase": ["begin"],
            "metadata": {"response": {"metadata": {"size": 1}, "size": 2}},
            "response": [ {"size": 3} ]
        }), 0);
        assert_eq!(clean, serde_json::json!({"metadata":{"response":{"size":2}}}));
    }

    #[test]
    fn preserves_fixed_failure_categories_without_peer_messages() {
        let clean = diagnostic_details(&serde_json::json!({
            "stage":"ack", "errorKind":"ack_timeout", "ack":"not_observed",
            "error":"untrusted peer message", "writeCompleted":true,
            "response":{"ok":false,"error":"untrusted peer message"}
        }), 0);
        assert_eq!(clean, serde_json::json!({"stage":"ack","errorKind":"ack_timeout",
            "ack":"not_observed","writeCompleted":true,"response":{"ok":false}}));
    }

    #[test]
    fn widget_commit_log_only_classifies_negative_receipts_and_never_copies_peer_text() {
        for (reason, expected) in [
            ("catalog allocation/validation", "commit_staging_failed"),
            ("sprites failed", "commit_sprites_failed"),
            ("readback failed", "commit_readback_failed"),
            ("sprites failed /private/data", "none"),
            ("commit_storage_deferred", "none"),
        ] {
            let mut ack = serde_json::json!({"ok":false,"msg":format!("component commit failed: {reason}")});
            let code = widget_commit_log_code("none", Some(&ack));
            assert_eq!(code, expected);
            assert_eq!(safe_label(code), expected);
            assert_eq!(widget_commit_log_code("commit_storage_interrupted", Some(&ack)), "commit_storage_interrupted");
            ack["ok"] = true.into();
            assert_eq!(widget_commit_log_code("none", Some(&ack)), "none");
        }
        assert_eq!(widget_commit_log_code("none", None), "none");
    }

    #[test]
    fn retains_ota_validation_reason_without_peer_data() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("transfer.jsonl");
        append_record(&path, "firmware", "validation_rejected", serde_json::json!({
            "phase": "validate", "stage": "validate_boot", "errorCode": "ota_rollback",
            "diagnostics": {"firmware":"untrusted-version"}, "error":"untrusted-error",
            "bootCountDelta":2, "resetReasonCode":1, "elapsedMs":34000
        })).unwrap();
        let row: Value = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(row["event"], "validation_rejected");
        assert_eq!(row["details"], serde_json::json!({
            "phase": "validate", "stage": "validate_boot", "errorCode": "ota_rollback",
            "bootCountDelta":2, "resetReasonCode":1, "elapsedMs":34000
        }));
    }

    #[test]
    fn rotates_without_retaining_raw_details() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("transfer.jsonl");
        let file = fs::File::create(&path).unwrap();
        file.set_len(TRANSFER_LOG_MAX_BYTES).unwrap();
        append_record(&path, "firmware", "transaction_failed", serde_json::json!({
            "error":"synthetic-private-error", "phase":"begin", "elapsedMs":100
        })).unwrap();
        assert!(path.with_file_name(TRANSFER_LOG_BACKUP_FILE).exists());
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("synthetic-private-error"));
        assert!(text.contains("elapsedMs"));
    }
}

/// Keep a stable, privacy-safe fault class across disconnects. Never log guest text.
pub fn record_runtime_failure(failure:&Value) {
    let text=failure["error"].as_str().unwrap_or("");
    if text.is_empty(){return;}
    let code=if text.contains("instruction"){1}else if text.contains("memory"){2}
        else if text.contains("palette")||text.contains("sprite"){3}else if text.contains("save"){4}else{5};
    record("widget","activation_failure",serde_json::json!({"index":code,"sha256":failure["wasmSha256"],"ok":false}));
}
