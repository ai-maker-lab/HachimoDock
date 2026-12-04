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
        manager.reconcile_appearance_unknown(&expected_board_device_id, &user_intent_id)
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
    }).await.map_err(|_| "appearance_recovery_worker_failed".to_owned())?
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
    let mut result = tauri::async_runtime::spawn_blocking(move || {
        manager.query_active_appearance(&expected_board_device_id)
    }).await.map_err(|_| "appearance_recovery_worker_failed".to_owned())?
        .map_err(|error| match error.as_str() {
            "appearance_recovery_requires_firmware_update"
            | "appearance_recovery_not_quiescent_or_unproven"
            | "appearance_recovery_busy"
            | "appearance_recovery_cancelled"
            | "appearance_recovery_connection_changed"
            | "appearance_raw_stream_quarantined_no_probe"
            | "appearance_recovery_fresh_intent_required"
            | "appearance_recovery_query_unknown_no_replay"
            | "appearance_safety_journal_unavailable" => error,
            _ => "appearance_recovery_read_only_failed".to_owned(),
        })?;
    let app_data = app_handle.path().app_local_data_dir()
        .map_err(|_| "appearance_recovery_read_only_failed".to_owned())?;
    let active_slot = result["activeSlot"].as_u64().unwrap_or(u64::MAX);
    let active_pack_id = result["activePackId"].as_str().unwrap_or("");
    result["appearanceId"] = resolve_appearance_id_for_pack(&app_data, active_slot, active_pack_id);
    Ok(result)
}

pub(crate) fn resolve_appearance_id_for_pack(app_data: &std::path::Path, active_slot: u64, pack_id: &str) -> serde_json::Value {
    // Slot 0 is the protected factory pack shipped as builtin-terrier.
    if active_slot == 0 { return "builtin-terrier".into(); }
    if active_slot != 1 || pack_id.is_empty() { return serde_json::Value::Null; }
    let root = app_data.join("custom-appearances");
    let Ok(folders) = std::fs::read_dir(&root) else { return serde_json::Value::Null; };
    for folder in folders.flatten() {
        let dir = folder.path();
        if !dir.is_dir() { continue; }
        let Ok(profiles) = std::fs::read_dir(dir.join("p4-ready")) else { continue };
        for profile in profiles.flatten() {
            let manifest_path = profile.path().join("p4").join("manifest.json");
            let Ok(raw) = std::fs::read(&manifest_path) else { continue };
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(&raw) else { continue };
            if value["packId"].as_str() == Some(pack_id) {
                if let Some(id) = folder.file_name().to_str() { return id.to_owned().into(); }
            }
        }
    }
    serde_json::Value::Null
}
