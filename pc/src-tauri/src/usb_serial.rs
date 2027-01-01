/*
 * [Input] serialport-enumerated CDC USB ports plus JSON-line OTA/state payloads.
 * [Output] USB serial manager for device handshake, state/speech forwarding,
 *          timeout-preserving bounded frames, boot-aware Windows probing,
 *          reusable port handles, verified-rate reconnect caching and
 *          lifecycle-updated status snapshots during bulk writes;
 *          persistent prebuilt P4 H.264 Annex-B/WAV ready packs plus
 *          LGPL-safe VideoToolbox/Media Foundation custom-media encoding with
 *          native-SPS structural and full-decode validation, plus paced
 *          4 Mbaud JSON controls, negotiated 8/16 KiB raw chunks on macOS
 *          and independent 64-byte macOS CH343 write pacing,
 *          transactional OTA with checksum acks and deterministic pack IDs
 *          with bounded app-data JSONL diagnostics and durable unknown-result latches
 *          that instantly reactivate either cached P4 A/B slot,
 *          serialized bulk-write transactions and native-USB raw-pack
 *          rejection before any destructive full-sync write plus nonce-bound
 *          boardDeviceId selection across multiple native-USB candidates,
 *          audio-only patch commits, no post-submission transport fallback, short-id ACK-gated widget
 *          .clawpkg OTA with frame-contiguous PNG-to-RGB565-alpha sprite compilation,
 *          plus capability-gated removal with legacy unsupported-phase NACK
 *          correlation and same-connection read-only checks after missing ACKs,
 *          capability-sized,
 *          retry-before-downshift Base64 firmware chunks with stale-transfer
 *          discovery, exact abort recovery, and connection-generation pinning,
 *          request-id-matched live device widget inventory, and persisted
 *          input configuration reads/writes serialized behind bulk transfers;
 *          transaction_waiters owns shared ACK/request matching;
 *          appearance_transaction owns appearance integrity, sync planning,
 *          slot fallback, ACK fallback, and deterministic pack-ID policy;
 *          widget_transaction owns component capability/path/payload policy;
 *          while the manager retains transfer sequencing;
 *          firmware_transaction owns reusable bundled/manual ESP-IDF image
 *          inspection, preflight, and rollback validation
 *          while the manager performs
 *          ESP32-P4 A/B OTA with SHA-256 and per-chunk ACKs; macOS
 *          scans prefer /dev/cu.* callout ports to avoid blocking /dev/tty.*
 *          opens, reconnects cancel stale reader clones before reopening, and
 *          connection_handle owns paired serial resources and keeps Windows
 *          handles non-inheritable by Bridge child processes; windows_serial
 *          opens overlapped RX/TX with separate completion events;
 *          failed macOS probes return both handles to the open worker for cleanup;
 *          background probes use bounded handshakes and per-adapter retry backoff;
 *          recovery handles reader silence, lease checks and shutdown;
 *          ignored hardware coverage verifies active-set-driven terminal-card
 *          retention and stable first-seen ordering across working refreshes.
 * [Output] Fixed-category media rejection diagnostics without device message text.
 * [Pos] Tauri USB transport node in pc/src-tauri/src
 * [Sync] If this file changes, update `pc/.folder.md`.
 */

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serialport::SerialPortType;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

pub(crate) mod appearance_transaction;
mod appearance_recovery;
mod appearance_reset;
mod connection_handle;
mod recovery;
mod live_audio_pacing;
mod media_arbitration;
pub(crate) mod component_install_audio;
mod component_relay;
mod desktop_input;
mod master_volume;
mod device_settings;
mod sleep_wake;
use live_audio_pacing::write_serial_live_frame;
#[cfg(windows)]
mod windows_serial;
#[cfg(any(windows,test))]
mod windows_configuration;
mod firmware_transaction;
mod firmware_begin_wait;
mod firmware_diagnostics;
mod firmware_validation;
mod firmware_fast;
mod firmware_upload;
use firmware_upload::{ChunkFrame, UploadTiming};
mod firmware_chip;
pub(crate) use firmware_chip::{board_model_from_device, bundled_resource_for_device, P4BoardModel, P4ChipTarget, BOARD_MODEL_REQUIRED};
use firmware_chip::chip_target_from_device;
use firmware_chip::firmware_chip_range;
mod native_usb_protocol;
mod transaction_waiters;
pub(crate) mod transfer_log;
mod receive_buffer;
mod ptt;
mod ptt_home;
mod ptt_link;
#[cfg(test)]
mod ptt_integration_tests;
mod receive_diagnostics;
mod control_integrity;
#[cfg(test)]
mod control_integrity_capture;
#[cfg(test)]
mod control_integrity_transport_tests;
#[cfg(test)]
mod control_integrity_connected_transport_tests;
#[cfg(test)]
mod query_duplex_tests;
#[cfg(test)]
mod appearance_commit_acceptance;
mod appearance_safety;
mod appearance_activation_evidence;
pub(crate) mod appearance_edit;
pub(crate) mod appearance_uploads;
mod inbound_owner;
#[cfg(test)]
mod lifecycle_safety_tests;
pub(crate) mod center_thumb;
mod widget_transaction;
mod inventory_read;
pub(crate) mod catalog;
pub(crate) mod program_autostart_host;
#[cfg(test)]
mod component_sync_safety_tests;
#[cfg(test)]
mod ble_link_tests;
pub(crate) mod bubble_pixels;
pub(crate) use bubble_pixels::BubbleFrame;

use appearance_transaction::{
    asset_checksum_hex, build_asset_file_commit_payload, compute_p4_pack_id,
    digest_appearance_assets, p4_pack_id_from_assets, p4_raw_transfer_fallback_slot, p4_builtin_slot,
    parse_p4_appearance_slot_state, p4_upload_sizes, p4_upload_snapshot,
    plan_appearance_sync_from_digests,
    AppearanceAssetDigest, AppearanceAssetEntry, AppearanceFullSyncMode,
    AppearanceSyncPlan, AssetRemoteStat, P4AppearanceSlotState, P4CachedPackActivation,
};
#[cfg(test)]
use appearance_transaction::{
    P4AppearanceSlot, P4_BUILTIN_APPEARANCE_SLOT, P4_RAW_APPEARANCE_SLOT,
    AppearanceAssetAckPhase, parse_missing_asset_ack_phase, should_retry_appearance_with_legacy_full_sync,
};
#[cfg(test)]
use connection_handle::serial_open_error_is_transient;
use connection_handle::{open_serial_pair_with_retry, ProbedSerialPort, UsbConnection};
use firmware_transaction::{
    evaluate_firmware_validation, firmware_chunk_error_is_retryable,
    firmware_corruption_fallback_size, firmware_recovery_chunk_size, initial_firmware_chunk_size,
    preferred_firmware_chunk_size,
    FirmwareCommandError, VerifiedFirmware,
    P4_FIRMWARE_CHUNK_MAX_ATTEMPTS, P4_FIRMWARE_COMMIT_ACK_TIMEOUT,
    P4_FIRMWARE_CORRUPTION_RETRIES_BEFORE_FALLBACK,
    P4_FIRMWARE_RECONNECT_TIMEOUT,
};
pub(crate) use firmware_transaction::{ensure_ota_capacity, inspect_firmware_image, read_firmware_image};
pub use firmware_transaction::FirmwareUpdateResult;
#[cfg(test)]
use firmware_transaction::{
    parse_esp_idf_app_descriptor, P4_FIRMWARE_MAX_IMAGE_SIZE,
    ESP_APP_DESC_MAGIC, ESP_APP_DESC_SIZE, ESP_IMAGE_HEADER_SIZE, ESP_IMAGE_SEGMENT_HEADER_SIZE,
    P4_FIRMWARE_CHUNK_SIZE, P4_FIRMWARE_FALLBACK_CHUNK_SIZE, P4_FIRMWARE_FAST_CHUNK_SIZE,
    P4_FIRMWARE_PROJECT_NAME, P4_FIRMWARE_RECOVERY_SUCCESS_STREAK, P4_FIRMWARE_SAFE_CHUNK_SIZE,
};
use transaction_waiters::{
    resolve_asset_ack, resolve_device_response, resolve_firmware_ack, resolve_firmware_status,
    resolve_widget_ack, AssetAckWaiter, DeviceResponseWaiter, FirmwareAckWaiter,
    FirmwareStatusWaiter, WidgetAckWaiter,
};
#[cfg(test)]
use widget_transaction::P4_WIDGET_JSON_MAX_BYTES;
pub(crate) use widget_transaction::{prepare_p4_widget_file, widget_package_digest};
use widget_transaction::{
    build_widget_chunk_payload, ensure_widget_delete_supported, ensure_widget_inventory_supported,
    format_widget_ack_timeout, prepare_p4_widget_sprite_files,
    widget_ota_relative_path, widget_ota_should_skip_path, WIDGET_BEGIN_ACK_TIMEOUT,
    WIDGET_CHUNK_ACK_TIMEOUT, WIDGET_CHUNK_MAX_ATTEMPTS, WIDGET_COMMIT_ACK_TIMEOUT,
    WIDGET_DELETE_ACK_TIMEOUT,
};

use native_usb_protocol::{
    encode_native_usb_frame, next_native_usb_nonce, parse_native_usb_pong,
    select_native_usb_candidate, try_pop_native_usb_frame, NativeUsbCandidateIdentity,
    NativeUsbFrame, NativeUsbIdentity, P4_NATIVE_KIND_COMMIT, P4_NATIVE_KIND_FILE_BEGIN,
    P4_NATIVE_KIND_FILE_DATA, P4_NATIVE_KIND_FILE_END, P4_NATIVE_KIND_JSON, P4_NATIVE_KIND_PING,
    P4_NATIVE_USB_MAX_PAYLOAD,
};

pub fn configure_transfer_logging(app_data_dir: &Path) -> Result<PathBuf, String> {
    let path=transfer_log::configure(app_data_dir)?;
    appearance_safety::configure(app_data_dir)?;
    Ok(path)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbDeviceInfo {
    pub port_name: String,
    pub vid: u16,
    pub pid: u16,
    pub serial_number: String,
    pub manufacturer: String,
    pub product: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsbConnectionStatus {
    pub connected: bool,
    #[serde(default)]
    pub connection_id: String,
    #[serde(default)]
    pub boot_id: String,
    pub port_name: String,
    #[serde(default)]
    pub baud_rate: u32,
    pub board_device_id: String,
    pub transport: String,
    pub runtime: String,
    pub device_model: String,
    pub firmware: String,
    #[serde(default)]
    pub build_id: String,
    #[serde(default)]
    pub git_sha: String,
    #[serde(default)]
    pub build_dirty: bool,
    #[serde(default)]
    pub protocol_schema: u32,
    pub wire_protocol: String,
    pub capabilities: serde_json::Value,
    #[serde(default)]
    pub board_wedged: bool,
}

impl UsbConnectionStatus {
    pub(crate) fn reusable_for_rescan(&self) -> bool {
        self.connected
            && self.transport == "usb"
            && !self.board_wedged
            && !self.board_device_id.trim().is_empty()
            && !self.port_name.is_empty()
            && self.connection_id.parse::<u64>().is_ok_and(|id| id > 0)
    }
}

#[derive(Debug, Clone, Deserialize)]
struct SerialMessage {
    topic: String,
    payload: serde_json::Value,
}

fn admit_voice_shortcut<'a>(
    status: &UsbConnectionStatus,
    generation: u64,
    framed: bool,
    payload: &'a serde_json::Value,
    cursor: &mut Option<(u64, String, u32)>,
) -> Option<&'a str> {
    if !framed || !status.connected || status.connection_id != generation.to_string()
        || status.runtime != "esp-p4" || status.boot_id.is_empty()
        || status.capabilities["nativeUsbHid"] != "p4-hid-keyboard-v1"
        || status.board_device_id.is_empty() || payload["boardDeviceId"] != status.board_device_id
        || payload["action"] != "voice_key_forward" || payload["context"] != "main"
        || payload["handledLocally"] != false
    {
        return None;
    }
    let (button, gesture) = payload["event"].as_str()?.rsplit_once('.')?;
    let control = match button {
        "button.sw1" => "key.1",
        "button.sw2" => "key.2",
        "button.sw3" => "key.3",
        "button.encoder" => "encoder.press",
        _ => return None,
    };
    let allowed_gesture = matches!(gesture, "short_press" | "long_press")
        || (gesture == "double_press" && button != "button.encoder"
            && status.capabilities["inputDoublePress"] == true);
    if payload["control"] != control || payload["gesture"] != gesture || !allowed_gesture {
        return None;
    }
    let profile = payload["value"].as_str()?;
    let supports_custom_chords = status.capabilities["nativeUsbHidChords"] == "hid-usage-v1"
        || status.capabilities["bluetoothShortcutKeys"] == "hid-usage-v1";
    let allowed_profile = matches!(profile, "win-ctrl" | "win-h" | "mac-ctrl-alt-d")
        || (supports_custom_chords && crate::hotkeys::valid_safe_hid_voice_chord(profile));
    if !allowed_profile {
        return None;
    }
    let seq = u32::try_from(payload["seq"].as_u64()?).ok()?;
    if cursor.as_ref().is_some_and(|(prior_generation, boot, prior_seq)|
        *prior_generation == generation && boot == &status.boot_id && seq <= *prior_seq)
    {
        return None;
    }
    *cursor = Some((generation, status.boot_id.clone(), seq));
    Some(profile)
}

struct VoiceShortcutJob {
    profile: String,
    board_device_id: serde_json::Value,
    send_preset: Box<dyn FnOnce(&str) -> Result<(), String> + Send + 'static>,
    emit: Box<dyn FnOnce(String, serde_json::Value) + Send + 'static>,
}

fn voice_shortcut_result_payload(
    board_device_id: serde_json::Value,
    result: Result<(), String>,
) -> serde_json::Value {
    serde_json::json!({
        "boardDeviceId": board_device_id,
        "ok": result.is_ok(),
        "message": result.err().unwrap_or_else(|| "已发送电脑语音快捷键".into()),
    })
}

static VOICE_SHORTCUT_WORKER: OnceLock<mpsc::SyncSender<VoiceShortcutJob>> = OnceLock::new();

// Execute desktop hotkey presets (e.g. Linux X11 xdotool) off the serial RX
// loop so UART frames and inbound_owner lifecycle locks never stall.
fn enqueue_voice_shortcut(job: VoiceShortcutJob) {
    let tx = VOICE_SHORTCUT_WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<VoiceShortcutJob>(8);
        let _ = thread::Builder::new()
            .name("usb-voice-shortcut".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let result = (job.send_preset)(&job.profile);
                    (job.emit)(
                        "input/voice-shortcut-result".into(),
                        voice_shortcut_result_payload(job.board_device_id, result),
                    );
                }
            });
        tx
    });
    match tx.try_send(job) {
        Ok(()) => {}
        Err(mpsc::TrySendError::Full(job)) => {
            (job.emit)(
                "input/voice-shortcut-result".into(),
                voice_shortcut_result_payload(
                    job.board_device_id,
                    Err("语音快捷键队列繁忙，请稍后再试".into()),
                ),
            );
        }
        Err(mpsc::TrySendError::Disconnected(job)) => {
            (job.emit)(
                "input/voice-shortcut-result".into(),
                voice_shortcut_result_payload(
                    job.board_device_id,
                    Err("语音快捷键后台线程不可用".into()),
                ),
            );
        }
    }
}

const APPEARANCE_ASSET_CHUNK_SIZE: usize = 49_152;
const DEFAULT_USB_SERIAL_BAUD: u32 = 921_600;
const LEGACY_USB_SERIAL_BAUD: u32 = 115_200;
const P4_UNIFIED_UART_BAUD: u32 = 4_000_000;
const P4_COMPAT_UART_BAUD: u32 = 2_000_000;
// These platform-specific budgets retain the proven transmission pacing;
// discovery and firmware UART configuration are independent of this budget.
#[cfg(windows)]
const P4_USB_UART_BAUD: u32 = 2_000_000;
#[cfg(not(windows))]
const P4_USB_UART_BAUD: u32 = 4_000_000;
const P4_USB_UART_TRANSITION_BAUD: u32 = 3_000_000;
// Keep legacy discovery bounded. A recognized P4 serial bridge may reset the
// board at open and a full catalog restore can delay HELLO for over 27 seconds.
const SERIAL_PROBE_TIMEOUT: Duration = Duration::from_secs(8);
const SERIAL_AUTO_PROBE_TIMEOUT: Duration = Duration::from_millis(1_500);
const SERIAL_P4_COLD_BOOT_TIMEOUT: Duration = Duration::from_secs(40);
const SERIAL_PROBE_HANDSHAKE_RETRY_INTERVAL: Duration = Duration::from_millis(750);
const APPEARANCE_ASSET_CHUNK_DELAY_FLOOR_MS: u64 = 35;
const APPEARANCE_ASSET_CHUNK_DELAY_MARGIN_MS: u64 = 25;
const ASSET_ACK_TIMEOUT: Duration = Duration::from_secs(45);
const ASSET_BEGIN_ACK_TIMEOUT: Duration = Duration::from_secs(120);
const ASSET_STAT_TIMEOUT: Duration = Duration::from_secs(2);
// Allow the firmware's 15-second abandoned-transfer idle cleanup to finish.
const APPEARANCE_SLOT_WAIT: Duration = Duration::from_secs(17);
const P4_RAW_ASSET_ACK_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) struct AppearanceSyncLease(UsbSerialManager);

impl Drop for AppearanceSyncLease {
    fn drop(&mut self) {
        self.0.finish_appearance_sync();
    }
}

pub const APPEARANCE_SYNC_CANCELLED_ERROR: &str = "形象素材传输已中断";
const P4_APPEARANCE_WIDTH: u32 = 640;
const P4_APPEARANCE_HEIGHT: u32 = 480;
// A 360-line widescreen image in whole 16-line H.264 macroblocks. The
// renderer centers this strip on the same 640x480 canvas as full-height packs.
const P4_WIDE_CODED_HEIGHT: u32 = 368;
// Built-in appearance profile. The factory pack (16 clips of 10-15 s) already fills
// 97% of an appearance slot at 15 fps, so it stays pinned to firmware/factory-config.json.
const P4_APPEARANCE_FPS: u32 = 15;
const P4_APPEARANCE_MAX_FRAMES: u32 = 225;
const P4_APPEARANCE_H264_CRF: u32 = 27;
const P4_READY_DIR_NAME: &str = "p4-ready";
const P4_READY_PROFILE_VERSION: u32 = 9;
// Generated/imported appearances: provider clips are 24 fps. The frame cap matches the
// previous firmware catalog limit of 320, so firmware that predates
// the 33 ms render interval still accepts these packs.
const P4_CUSTOM_APPEARANCE_FPS: u32 = 24;
const P4_CUSTOM_APPEARANCE_MAX_FRAMES: u32 = 320;
// v12 measures the mapped video track, never reuse v10 container-derived durations.
const P4_CUSTOM_READY_PROFILE_VERSION: u32 = 12;
// Appearance slot is 0x880000 bytes with a 4 KiB header; keep 0.5 MiB spare.
const P4_RAW_PACK_BUDGET_BYTES: u64 = 8 * 1024 * 1024;
// Firmware PET_P4_ASSET_CACHE_MAX_FILE_BYTES: one clip must fit one PSRAM cache slot.
const P4_CLIP_STREAM_MAX_BYTES: u32 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct P4ReadyProfile {
    version: u32,
    fps: u32,
    max_frames: u32,
}

const P4_BUILTIN_H264_CRF: u32 = 28;
const P4_BUILTIN_READY_PROFILE: P4ReadyProfile = P4ReadyProfile {
    version: 11,
    fps: 24,
    max_frames: 384,
};
const P4_LEGACY_READY_PROFILE: P4ReadyProfile = P4ReadyProfile {
    version: P4_READY_PROFILE_VERSION,
    fps: P4_APPEARANCE_FPS,
    max_frames: P4_APPEARANCE_MAX_FRAMES,
};
const P4_CUSTOM_READY_PROFILE: P4ReadyProfile = P4ReadyProfile {
    version: P4_CUSTOM_READY_PROFILE_VERSION,
    fps: P4_CUSTOM_APPEARANCE_FPS,
    max_frames: P4_CUSTOM_APPEARANCE_MAX_FRAMES,
};

impl P4ReadyProfile {
    fn for_appearance_dir(appearance_dir: &Path) -> Self {
        match appearance_dir.file_name().and_then(|name| name.to_str()) {
            Some("builtin-terrier" | "terrier-clips") => P4_BUILTIN_READY_PROFILE,
            _ => P4_CUSTOM_READY_PROFILE,
        }
    }

    fn id(self) -> String {
        format!(
            "v{}-{}x{}-{}fps-{}f-h264-crf{}",
            self.version,
            P4_APPEARANCE_WIDTH,
            P4_APPEARANCE_HEIGHT,
            self.fps,
            self.max_frames,
            if self == P4_BUILTIN_READY_PROFILE { P4_BUILTIN_H264_CRF } else { P4_APPEARANCE_H264_CRF }
        )
    }
}
const P4_APPEARANCE_AUDIO_MAX_BYTES: usize = 1024 * 1024;
// Keep the logical raw chunk bounded so each checksum/ACK retry stays cheap.
// The physical CH343 write must still be paced below because this link has no
// RTS/CTS and silently drops bytes when macOS queues one large write.
// Keep each raw chunk divisible by three so its Base64 form has no trailing
// padding. Some ESP-IDF/Mbed TLS combinations reject otherwise valid padded
// payloads when JSON arrives in several UART reads.
const P4_APPEARANCE_ASSET_CHUNK_SIZE: usize = 20_478;
#[cfg(windows)]
const P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE: usize = 2 * 1024;
#[cfg(not(windows))]
const P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE: usize = 8 * 1024;
#[cfg(windows)]
const P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE: usize = 64 * 1024;
#[cfg(not(windows))]
const P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE: usize = P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE;
#[allow(dead_code)]
const P4_RAW_APPEARANCE_CHUNK_MAX_ATTEMPTS: u32 = 4;
#[allow(dead_code)]
const P4_RAW_APPEARANCE_RECOVERY_DELAY: Duration = Duration::from_millis(100);
const P4_APPEARANCE_CHUNK_DECODE_MAX_ATTEMPTS: u32 = 3;
const P4_NATIVE_USB_VID: u16 = 0x303a;
const P4_NATIVE_USB_PID: u16 = 0x4040;
const P4_NATIVE_USB_INTERFACE: u8 = 0;
const P4_NATIVE_USB_EP_OUT: u8 = 0x01;
const P4_NATIVE_USB_EP_IN: u8 = 0x81;
const P4_NATIVE_USB_FILE_CHUNK_SIZE: usize = 32 * 1024;
const P4_NATIVE_USB_IO_TIMEOUT: Duration = Duration::from_secs(5);
const P4_NATIVE_USB_ACK_TIMEOUT: Duration = Duration::from_secs(20);
const P4_NATIVE_USB_IDENTITY_TIMEOUT: Duration = Duration::from_secs(2);
const P4_DEVICE_RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);
const P4_FIRMWARE_STATUS_TIMEOUT: Duration = Duration::from_secs(2);
// Control frames keep the proven 64-byte packetization on both desktop OSes.
// Raw bodies use wider Windows WriteFile calls to reduce syscall overhead;
// macOS retains the hardware-proven drained 64-byte write for every slice.
const P4_CH343_SERIAL_WRITE_SLICE_BYTES: usize = 64;
#[cfg(windows)]
const P4_CH343_SERIAL_WRITE_GAP: Duration = Duration::from_micros(400);
#[cfg(not(windows))]
const P4_CH343_SERIAL_WRITE_GAP: Duration = Duration::from_micros(250);
#[cfg(windows)]
const P4_CH343_RAW_WRITE_SLICE_BYTES: usize = 128;
#[cfg(not(windows))]
const P4_CH343_RAW_WRITE_SLICE_BYTES: usize = 64;
#[cfg(windows)]
const P4_CH343_RAW_WRITE_GAP: Duration = Duration::from_micros(500);
#[cfg(not(windows))]
const P4_CH343_RAW_WRITE_GAP: Duration = Duration::from_micros(250);
const P4_FIRMWARE_CHUNK_RETRY_DELAY: Duration = Duration::from_millis(1);

// native USB bulk is the high-speed ESP32-P4 OTG data plane. UART remains as a fallback.
struct NativeUsbP4Transport {
    handle: rusb::DeviceHandle<rusb::GlobalContext>,
    rx_buffer: Vec<u8>,
    next_seq: u32,
    appearance_owner: Option<UsbSerialManager>,
    asset_transfer_id: Option<String>,
}

fn enumerate_native_usb_devices() -> Result<Vec<rusb::Device<rusb::GlobalContext>>, String> {
    let devices =
        rusb::devices().map_err(|error| format!("Native USB enumeration failed: {error}"))?;
    let mut candidates = Vec::new();
    for device in devices.iter() {
        let Ok(descriptor) = device.device_descriptor() else {
            continue;
        };
        if descriptor.vendor_id() == P4_NATIVE_USB_VID
            && descriptor.product_id() == P4_NATIVE_USB_PID
        {
            candidates.push(device);
        }
    }
    if candidates.is_empty() {
        return Err("Native USB device 303A:4040 not found".to_string());
    }
    Ok(candidates)
}

impl NativeUsbP4Transport {
    fn open_device(device: &rusb::Device<rusb::GlobalContext>) -> Result<Self, String> {
        let handle = device
            .open()
            .map_err(|error| format!("Native USB open failed: {error}"))?;
        if handle.active_configuration().ok() != Some(1) {
            let _ = handle.set_active_configuration(1);
        }
        #[cfg(any(target_os = "linux", target_os = "android"))]
        {
            if handle
                .kernel_driver_active(P4_NATIVE_USB_INTERFACE)
                .unwrap_or(false)
            {
                let _ = handle.detach_kernel_driver(P4_NATIVE_USB_INTERFACE);
            }
        }
        handle
            .claim_interface(P4_NATIVE_USB_INTERFACE)
            .map_err(|e| format!("Native USB open failed: {e}"))?;
        Ok(Self {
            handle,
            rx_buffer: Vec::new(),
            next_seq: 1,
            appearance_owner: None,
            asset_transfer_id: None,
        })
    }

    fn open(expected_board_device_id: &str) -> Result<Self, String> {
        let expected_board_device_id = validate_expected_board_device_id(expected_board_device_id)?;
        let devices = enumerate_native_usb_devices()?;
        let mut identities = Vec::new();
        let mut failures = Vec::new();
        for device in &devices {
            let bus = device.bus_number();
            let address = device.address();
            let result =
                Self::open_device(device).and_then(|mut transport| transport.probe_identity());
            match result {
                Ok(identity) => identities.push(NativeUsbCandidateIdentity {
                    bus,
                    address,
                    identity,
                }),
                Err(error) => failures.push(format!("bus {bus} address {address}: {error}")),
            }
        }
        let selected = select_native_usb_candidate(expected_board_device_id, &identities).map_err(
            |error| {
                if failures.is_empty() {
                    error
                } else {
                    format!("{error}；握手失败：{}", failures.join("；"))
                }
            },
        )?;
        let selected_identity = &identities[selected];
        let selected_device = devices
            .iter()
            .find(|device| {
                device.bus_number() == selected_identity.bus
                    && device.address() == selected_identity.address
            })
            .ok_or("Native USB target disappeared after identity selection")?;
        let mut transport = Self::open_device(selected_device)?;
        let confirmed = transport.probe_identity()?;
        if confirmed.board_device_id != expected_board_device_id {
            return Err(format!(
                "Native USB board changed during selection: expected {expected_board_device_id}, got {}",
                confirmed.board_device_id
            ));
        }
        Ok(transport)
    }

    fn send_frame(&mut self, kind: u8, payload: &[u8]) -> Result<(), String> {
        if payload.len()>P4_NATIVE_USB_MAX_PAYLOAD {return Err("Native USB payload too large".into());}
        let native_owner=self.appearance_owner.clone();
        let _admission=match native_owner.as_ref(){
            Some(owner)=>{let attempt=owner.active_appearance_attempt()?.ok_or("appearance owner missing")?;
                let admission=owner.appearance_admission(&attempt)?;
                let c=admission.1.as_ref().ok_or("appearance connection missing")?;
                owner.ensure_wire_available(&c.port_name,Some(&c.board_device_id))?;
                Some(admission)},
            None=>None,
        };
        if let Some(owner)=&native_owner {
            let command=if kind==P4_NATIVE_KIND_FILE_DATA||kind==P4_NATIVE_KIND_PING {None}
                else{Some(serde_json::from_slice::<serde_json::Value>(payload).map_err(|_|"invalid native asset metadata")?)};
            let mutation=kind!=P4_NATIVE_KIND_PING&&(kind!=P4_NATIVE_KIND_JSON
                ||command.as_ref().is_some_and(|v|appearance_safety::mutation(v["topic"].as_str().unwrap_or(""))));
            let transfer_id=match kind {
                P4_NATIVE_KIND_JSON=>Some(appearance_safety::command_id(command.as_ref().unwrap()["topic"].as_str().unwrap_or(""),&command.as_ref().unwrap()["payload"] )?.to_owned()),
                P4_NATIVE_KIND_FILE_BEGIN|P4_NATIVE_KIND_FILE_END|P4_NATIVE_KIND_COMMIT=>Some(appearance_safety::command_id("asset/native",command.as_ref().unwrap())?.to_owned()),
                P4_NATIVE_KIND_FILE_DATA=>Some(self.asset_transfer_id.clone().ok_or("native asset owner missing")?),
                P4_NATIVE_KIND_PING=>None,
                _=>return Err("unsupported native asset frame".into()),
            };
            if kind==P4_NATIVE_KIND_FILE_BEGIN {
                if self.asset_transfer_id.as_ref().is_some_and(|old|Some(old)!=transfer_id.as_ref()){return Err("native asset transferId changed".into());}
                self.asset_transfer_id=transfer_id.clone();
            }else if matches!(kind,P4_NATIVE_KIND_FILE_END|P4_NATIVE_KIND_COMMIT)
                &&self.asset_transfer_id.as_ref()!=transfer_id.as_ref(){return Err("native asset transferId changed".into());}
            if mutation {owner.active_appearance_attempt()?.ok_or("appearance owner missing")?.before_mutation(
                if kind==P4_NATIVE_KIND_COMMIT {"asset/native-commit"}else{"asset/native-frame"},transfer_id.as_deref().ok_or("native transferId missing")?)?;}
        }
        let frame = encode_native_usb_frame(kind, self.next_seq, payload);
        self.next_seq = self.next_seq.wrapping_add(1);
        let activating=kind==P4_NATIVE_KIND_JSON && serde_json::from_slice::<serde_json::Value>(payload).ok().is_some_and(|v|v["topic"]=="asset/activate");
        if activating {if let Some(owner)=&native_owner {owner.activation_update(|t|t.write_started());}}
        let mut offset = 0usize;
        while offset < frame.len() {
            let written = self
                .handle
                .write_bulk(
                    P4_NATIVE_USB_EP_OUT,
                    &frame[offset..],
                    P4_NATIVE_USB_IO_TIMEOUT,
                )
                .map_err(|e| format!("Native USB write failed: {e}"))?;
            if written == 0 {
                return Err("Native USB write returned 0 bytes".to_string());
            }
            offset += written;
        }
        if activating {if let Some(owner)=&native_owner {owner.activation_update(|t|t.write_completed());}}
        Ok(())
    }

    fn send_json_value(&mut self, value: &serde_json::Value) -> Result<(), String> {
        if value["topic"]=="asset/activate" {if let Some(owner)=&self.appearance_owner {owner.activation_start();}}
        let payload = serde_json::to_vec(value).map_err(|e| e.to_string())?;
        self.send_frame(P4_NATIVE_KIND_JSON, &payload)
    }

    fn probe_identity(&mut self) -> Result<NativeUsbIdentity, String> {
        let nonce = next_native_usb_nonce();
        let payload = serde_json::to_vec(&serde_json::json!({ "nonce": nonce }))
            .map_err(|error| error.to_string())?;
        self.send_frame(P4_NATIVE_KIND_PING, &payload)?;
        let started = Instant::now();
        loop {
            if started.elapsed() >= P4_NATIVE_USB_IDENTITY_TIMEOUT {
                return Err("Native USB identity handshake timed out".to_string());
            }
            let remaining = P4_NATIVE_USB_IDENTITY_TIMEOUT
                .checked_sub(started.elapsed())
                .unwrap_or_else(|| Duration::from_millis(1));
            let frame = match self.read_frame(remaining.min(Duration::from_millis(200))) {
                Ok(frame) => frame,
                Err(error) if error == "Native USB read timeout" => continue,
                Err(error) => return Err(error),
            };
            if frame.kind != P4_NATIVE_KIND_JSON {
                continue;
            }
            let Ok(message) = serde_json::from_slice::<serde_json::Value>(&frame.payload) else {
                continue;
            };
            if message.get("topic").and_then(|value| value.as_str()) != Some("native/pong") {
                continue;
            }
            return parse_native_usb_pong(&frame.payload, &nonce);
        }
    }

    fn read_frame(&mut self, timeout: Duration) -> Result<NativeUsbFrame, String> {
        let started = std::time::Instant::now();
        let mut buf = [0u8; 4096];
        loop {
            if let Some(frame) = try_pop_native_usb_frame(&mut self.rx_buffer)? {
                return Ok(frame);
            }
            let remaining = timeout
                .checked_sub(started.elapsed())
                .unwrap_or_else(|| Duration::from_millis(1));
            if started.elapsed() >= timeout {
                return Err("Native USB read timeout".to_string());
            }
            match self.handle.read_bulk(
                P4_NATIVE_USB_EP_IN,
                &mut buf,
                remaining.min(P4_NATIVE_USB_IO_TIMEOUT),
            ) {
                Ok(n) if n > 0 => self.rx_buffer.extend_from_slice(&buf[..n]),
                Ok(_) => {}
                Err(rusb::Error::Timeout) => {}
                Err(e) => return Err(format!("Native USB read failed: {e}")),
            }
        }
    }

    fn wait_asset_ack(
        &mut self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        cancel_requested: &AtomicBool,
    ) -> Result<serde_json::Value, String> {
        self.wait_asset_ack_timeout(
            transfer_id,
            phase,
            path,
            cancel_requested,
            P4_NATIVE_USB_ACK_TIMEOUT,
        )
    }

    fn wait_asset_ack_timeout(
        &mut self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        cancel_requested: &AtomicBool,
        timeout: Duration,
    ) -> Result<serde_json::Value, String> {
        let diagnostic_owner=self.appearance_owner.clone();
        let mark=|kind|{if phase=="activate" {if let Some(owner)=&diagnostic_owner {owner.activation_update(|t|t.fail(kind));}}};
        if phase=="activate" {if let Some(owner)=&diagnostic_owner {owner.activation_update(|t|t.ack_wait_started());}}
        let started = std::time::Instant::now();
        loop {
            if cancel_requested.load(Ordering::SeqCst) {
                mark(appearance_activation_evidence::Kind::Cancelled);
                return Err(APPEARANCE_SYNC_CANCELLED_ERROR.to_string());
            }
            let remaining = timeout
                .checked_sub(started.elapsed())
                .unwrap_or_else(|| Duration::from_millis(1));
            if started.elapsed() >= timeout {
                mark(appearance_activation_evidence::Kind::AckTimeout);
                return Err(format!("Native USB ack timeout at phase {phase}"));
            }
            let frame = match self.read_frame(remaining.min(Duration::from_millis(100))) {
                Ok(frame) => frame,
                Err(error) if error == "Native USB read timeout" => continue,
                Err(error) => {mark(appearance_activation_evidence::Kind::AckReadFailed);return Err(error)},
            };
            if frame.kind != P4_NATIVE_KIND_JSON {
                continue;
            }
            let message: SerialMessage = serde_json::from_slice(&frame.payload)
                .map_err(|e| {mark(appearance_activation_evidence::Kind::MalformedResponse);format!("Native USB JSON parse failed: {e}")})?;
            if message.topic != "asset/ack" {
                continue;
            }
            let payload = message.payload;
            if payload
                .get("transferId")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                != transfer_id
            {
                continue;
            }
            if payload
                .get("phase")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                != phase
            {
                continue;
            }
            if let Some(expected_path) = path {
                if payload
                    .get("path")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    != expected_path
                {
                    continue;
                }
            }
            if phase=="activate" {if let Some(owner)=&diagnostic_owner {owner.activation_update(|t|t.response(payload.get("ok").and_then(|v|v.as_bool())));}}
            let ok = payload.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
            if ok {
                return Ok(payload);
            }
            return Err(payload
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("Native USB asset ack failed")
                .to_string());
        }
    }
}

fn p4_slot_query_failure_kind(transfer_id: &str, error: &str) -> &'static str {
    match error {
        "appearance IO active" | "appearance storage unavailable" => "slot_query_busy",
        "appearance read snapshot unavailable" => "slot_query_snapshot_changed",
        "appearance outcome unknown" => "result_unknown_no_replay",
        _ if error == format!("未收到板端素材 OTA 确认: transferId={transfer_id} phase=slot-query") => "ack_timeout",
        _ => "slot_query_other",
    }
}

pub fn p4_native_usb_available() -> bool {
    let Ok(devices) = rusb::devices() else {
        return false;
    };
    devices.iter().any(|device| {
        device
            .device_descriptor()
            .map(|descriptor| {
                descriptor.vendor_id() == P4_NATIVE_USB_VID
                    && descriptor.product_id() == P4_NATIVE_USB_PID
            })
            .unwrap_or(false)
    })
}

fn usb_uart_wire_bytes_per_sec(baud: u32) -> u64 {
    u64::from(baud) / 10
}

fn p4_force_full_sync_requested() -> bool {
    std::env::var("P4_FORCE_FULL_SYNC").as_deref() == Ok("1")
}

fn p4_raw_asset_chunk_size_for_limit(advertised_limit: Option<u64>) -> usize {
    advertised_limit
        .and_then(|size| usize::try_from(size).ok())
        .map(|size| size.min(P4_RAW_APPEARANCE_ASSET_CHUNK_SIZE))
        .filter(|size| *size >= P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE)
        .unwrap_or(P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE)
}

fn p4_raw_chunk_size_for_link(link: &UsbConnectionStatus) -> usize {
    let transport = &link.capabilities["transport"];
    let limit = transport["rawAssetChunkBytes"].as_u64();
    // A large legacy size limit alone does not imply the faster receiver.
    // Group two blocks into one acknowledged operation only on a matched
    // fast UART. Physical writes and both recovery barriers remain unchanged.
    #[cfg(target_os = "macos")]
    if link.connected && !link.board_wedged && link.transport == "usb"
        && link.baud_rate == P4_UNIFIED_UART_BAUD
        && transport["rawAssetChunks"] == true
        && transport["rawAssetReadyAck"] == true
        && transport["rawAssetFastControl"] == true
        && limit.is_some_and(|n| n >= 16 * 1024)
    {
        return 16 * 1024;
    }
    p4_raw_asset_chunk_size_for_limit(limit)
}

fn exact_raw_receipt(
    value: &serde_json::Value, id: &str, phase: &str, path: &str, index: u32,
) -> bool {
    let ack_index = value["index"].as_u64().or_else(|| {
        value["index"].as_str().and_then(|s| s.parse::<u64>().ok())
    });
    value["transferId"] == id && value["phase"] == phase && value["path"] == path
        && ack_index == Some(u64::from(index)) && value["ok"].is_boolean()
}

// Durations are accumulated only for fully acknowledged chunks. These are
// disjoint host intervals, distinct from the inclusive readyElapsedMs metric.
#[derive(Debug, Default)]
struct RawChunkTiming {
    blocks: u64,
    intent: Duration,
    header: Duration,
    ready_wait: Duration,
    body: Duration,
    terminal_wait: Duration,
    confirmed: Duration,
}

impl RawChunkTiming {
    fn add(&mut self, chunk: Self) {
        self.blocks += chunk.blocks;
        self.intent += chunk.intent;
        self.header += chunk.header;
        self.ready_wait += chunk.ready_wait;
        self.body += chunk.body;
        self.terminal_wait += chunk.terminal_wait;
        self.confirmed += chunk.confirmed;
    }

    fn metadata(&self) -> serde_json::Value {
        serde_json::json!({
            "rawBlocks": self.blocks,
            "rawIntentUs": self.intent.as_micros() as u64,
            "rawHeaderUs": self.header.as_micros() as u64,
            "rawReadyWaitUs": self.ready_wait.as_micros() as u64,
            "rawBodyUs": self.body.as_micros() as u64,
            "rawTerminalWaitUs": self.terminal_wait.as_micros() as u64,
            "rawConfirmedUs": self.confirmed.as_micros() as u64,
        })
    }
}

#[allow(dead_code)]
fn should_downgrade_p4_raw_chunk_size(error: &str) -> bool {
    error.contains("raw chunk checksum mismatch")
        || error.contains("timed out waiting for raw P4 asset chunk")
}

fn record_firmware_failure_snapshot(row: firmware_diagnostics::Snapshot) {
    transfer_log::record("firmware", "failure_metadata", serde_json::json!({
        "scope": if row.command { "command" } else { "transaction" },
        "phase": row.phase.label(), "stage": row.stage.label(), "outcome": row.outcome.label(),
        "sequence": row.sequence, "offset": row.offset, "expectedBytes": row.expected_bytes,
        "totalBytes": row.total_bytes, "attempt": row.attempt,
        "lastAckPhase": row.last_ack.map(|ack| ack.phase.label()),
        "lastAckNextSequence": row.last_ack.map(|ack| ack.next_sequence),
        "lastAckReceivedBytes": row.last_ack.map(|ack| ack.received_bytes),
        "elapsedMs": row.elapsed_ms,
    }));
}

struct SerialReaderPause<'a>(&'a AtomicBool);

impl<'a> SerialReaderPause<'a> {
    fn new(flag: &'a AtomicBool) -> Self {
        flag.store(true, Ordering::Release);
        Self(flag)
    }
}

impl Drop for SerialReaderPause<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

// Only exact, read-only probe topics get the heartbeat write budget.
// Do not generalize this to debug/*, */query or action-bearing control topics.
fn serial_frame_is_bounded(topic: &str, live_frame: bool) -> bool {
    live_frame || matches!(topic, "system/heartbeat" | "diagnostics/query" | "debug/identity")
        || topic == desktop_input::TOPIC
}

fn flush_serial_writer<W: Write + ?Sized>(writer: &mut W) -> std::io::Result<()> {
    // Serial writes are unbuffered in user space. macOS tcdrain has no bounded
    // timeout; use the peer's protocol ACK as the delivery barrier instead.
    #[cfg(target_os = "macos")]
    { let _ = writer; Ok(()) }
    #[cfg(not(target_os = "macos"))]
    { writer.flush() }
}

fn write_serial_bytes_paced(
    writer: &mut dyn Write,
    bytes: &[u8],
    slice_bytes: usize,
    gap: Duration,
) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let slice_bytes = slice_bytes.max(1);
        let chunks = bytes.chunks(slice_bytes);
        let chunk_count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            writer.write_all(chunk)?;
            // TTYPort::flush calls tcdrain on macOS. WCH drivers can block
            // there indefinitely, ignoring the configured write timeout and
            // wedging the port even after disconnect. Pace bounded writes;
            // protocol acknowledgements, not a kernel drain, confirm delivery.
            if index + 1 < chunk_count && !gap.is_zero() {
                thread::sleep(gap);
            }
        }
        return Ok(());
    }

    #[cfg(windows)]
    {
        // WriteFile boundaries are enough to keep the CH343 stream packetized
        // on Windows. FlushFileBuffers after every physical write takes hundreds
        // of milliseconds on some WCH drivers, so drain only once per logical
        // protocol frame or raw chunk.
        let chunks = bytes.chunks(slice_bytes.max(1));
        let chunk_count = chunks.len();
        for (index, chunk) in chunks.enumerate() {
            writer.write_all(chunk)?;
            if index + 1 < chunk_count && !gap.is_zero() {
                live_audio_pacing::wait_windows_serial_gap(gap);
            }
        }
        writer.flush()?;
        return Ok(());
    }

    #[cfg(target_os = "linux")]
    {
        // The CH343 has no hardware flow control. Pace the physical writes
        // within a raw body, then drain once per logical frame or body.
        write_serial_bytes_in_slices(writer, bytes, slice_bytes, gap, thread::sleep)?;
        writer.flush()
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (slice_bytes, gap);
        writer.write_all(bytes)?;
        writer.flush()?;
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn write_serial_bytes_in_slices(
    writer: &mut dyn Write,
    bytes: &[u8],
    slice_bytes: usize,
    gap: Duration,
    mut sleep: impl FnMut(Duration),
) -> std::io::Result<()> {
    let slice_bytes = slice_bytes.max(1);
    let chunks = bytes.chunks(slice_bytes);
    let chunk_count = chunks.len();
    for (index, chunk) in chunks.enumerate() {
        writer.write_all(chunk)?;
        if index + 1 < chunk_count && !gap.is_zero() {
            sleep(gap);
        }
    }
    Ok(())
}

fn observe_serial_capture(
    revision: &Mutex<u64>, active: &AtomicBool, topic: &str, payload: &serde_json::Value,
) {
    let value = match topic {
        "audio/begin" | "audio/chunk" => true,
        "audio/end" => false,
        "audio/status" => {
            let Some(capturing) = payload.get("active").and_then(serde_json::Value::as_bool) else {
                return;
            };
            capturing || payload.get("conversation").and_then(serde_json::Value::as_bool) == Some(true)
        }
        _ => return,
    };
    // Even true -> true confirms that RX now owns the flag. Never lock the
    // connection on this path: live writes deliberately keep RX running.
    let mut revision = revision.lock().unwrap_or_else(|e| e.into_inner());
    *revision = revision.wrapping_add(1);
    active.store(value, Ordering::Release);
}

fn usb_serial_device_prefers_high_speed(device: &UsbDeviceInfo) -> bool {
    if device.vid == 0x1a86 || device.vid == 0x303a {
        return true;
    }
    let identity = format!(
        "{} {} {}",
        device.port_name, device.manufacturer, device.product
    )
    .to_ascii_lowercase();
    [
        "wchusbserial",
        "usb-enhanced-serial",
        "ch340",
        "ch343",
        "ch344",
        "ch347",
    ]
    .iter()
    .any(|token| identity.contains(token))
}

fn usb_serial_device_may_need_p4_boot_window(device: &UsbDeviceInfo) -> bool {
    if device.vid == 0x303a || matches!((device.vid, device.pid), (0x1a86, 0x55d3 | 0x55d4)) {
        return true;
    }
    let product = device.product.to_ascii_lowercase();
    let port = device.port_name.to_ascii_lowercase();
    // macOS WCH drivers sometimes expose a port name without VID/PID.
    product.contains("ch343")
        || (device.vid == 0
            && (port.contains("wchusbserial") || port.contains("usb-enhanced-serial")))
}

// Boot-window heuristics require enumeration metadata that may disappear
// on macOS reconnect. A verified high-speed P4 on a WCH tty needs continuous
// RX even if the second enumeration returned no product or a new PID.
fn use_physical_rx_worker(runtime: &str, baud: u32, bridge: bool, port: &str) -> bool {
    if !runtime.eq_ignore_ascii_case("esp-p4") || baud < P4_USB_UART_BAUD {
        return false;
    }
    let port = port.to_ascii_lowercase();
    bridge || port.contains("wchusbserial") || port.contains("usb-enhanced-serial")
}

fn serial_baud_candidates_for_device(device: Option<&UsbDeviceInfo>) -> Vec<u32> {
    let high_speed_first = device.is_some_and(usb_serial_device_prefers_high_speed);
    if high_speed_first {
        vec![
            P4_UNIFIED_UART_BAUD,
            P4_COMPAT_UART_BAUD,
            P4_USB_UART_TRANSITION_BAUD,
            DEFAULT_USB_SERIAL_BAUD,
            LEGACY_USB_SERIAL_BAUD,
        ]
    } else {
        vec![
            DEFAULT_USB_SERIAL_BAUD,
            LEGACY_USB_SERIAL_BAUD,
            P4_UNIFIED_UART_BAUD,
            P4_COMPAT_UART_BAUD,
            P4_USB_UART_TRANSITION_BAUD,
        ]
    }
}

fn canonical_runtime_id(runtime: &str) -> String {
    match runtime.trim().to_ascii_lowercase().as_str() {
        "esp-p4" | "esp32-p4" | "esp32_p4" | "p4" => "esp-p4".to_string(),
        "linux" | "linux-board" | "board-runtime" | "board-server-c" | "pet-screen"
        | "raspberry-pi" | "raspberry" | "radxa" => "linux".to_string(),
        other => other.to_string(),
    }
}

fn runtime_from_hello_payload(payload: &serde_json::Value) -> String {
    let explicit = first_json_string(payload, &["runtime", "runtimeKind", "deviceRuntime"]);
    if !explicit.is_empty() {
        let runtime = canonical_runtime_id(&explicit);
        if matches!(runtime.as_str(), "esp-p4" | "linux") {
            return runtime;
        }
    }

    let model =
        first_json_string(payload, &["deviceModel", "model", "boardModel"]).to_ascii_lowercase();
    if model.contains("esp32-p4") || model.contains("esp-p4") {
        return "esp-p4".to_string();
    }
    if model.contains("linux")
        || model.contains("raspberry")
        || model.contains("radxa")
        || model.contains("pet screen")
    {
        return "linux".to_string();
    }

    let capabilities = payload.get("capabilities");
    let asset_formats = capabilities
        .and_then(|value| value.get("assetFormats"))
        .or_else(|| {
            capabilities
                .and_then(|value| value.get("appearance"))
                .and_then(|value| value.get("formats"))
        });
    let p4_asset_format = asset_formats
        .and_then(|value| value.as_array())
        .is_some_and(|formats| {
            formats.iter().any(|format| {
                format
                    .as_str()
                    .is_some_and(|format| format.to_ascii_lowercase().starts_with("p4-"))
            })
        });
    let native_protocol = capabilities
        .and_then(|value| value.get("nativeProtocol"))
        .or_else(|| {
            capabilities
                .and_then(|value| value.get("transport"))
                .and_then(|value| value.get("nativeProtocol"))
        });
    let p4_native_transport = native_protocol
        .and_then(|value| value.as_str())
        .is_some_and(|protocol| protocol.eq_ignore_ascii_case("pet-usb-native-v1"));
    if p4_asset_format || p4_native_transport {
        return "esp-p4".to_string();
    }

    // Current Linux board-runtime hello frames predate the runtime field. The
    // exact protocol signature is still stronger evidence than adapter or COM
    // metadata: an online Pet Manager board id over the declared USB transport.
    let linux_usb_hello = payload
        .get("online")
        .and_then(|value| value.as_bool())
        .is_some_and(|online| online)
        && first_json_string(payload, &["transport"]).eq_ignore_ascii_case("usb")
        && (payload
            .get("tsMs")
            .and_then(|value| value.as_i64())
            .is_some()
            || !first_json_string(payload, &["ts"]).is_empty());
    if linux_usb_hello {
        return "linux".to_string();
    }

    String::new()
}

fn parse_serial_message(line: &str) -> Option<SerialMessage> {
    let root: serde_json::Value = serde_json::from_str(line).ok()?;
    if let Some(topic) = root.get("topic").and_then(|value| value.as_str()) {
        return Some(SerialMessage {
            topic: topic.to_string(),
            payload: root
                .get("payload")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})),
        });
    }

    let legacy_type = root.get("type").and_then(|value| value.as_str())?;
    let mut payload = root.clone();
    let topic = if legacy_type == "hello_ack" {
        if let Some(object) = payload.as_object_mut() {
            object.insert("runtime".to_string(), serde_json::json!("linux"));
            object.insert(
                "deviceModel".to_string(),
                serde_json::json!("Linux board runtime"),
            );
            object.insert(
                "wireProtocol".to_string(),
                serde_json::json!("pet-usb-legacy-v1"),
            );
        }
        "hello".to_string()
    } else {
        legacy_type.to_string()
    };
    Some(SerialMessage { topic, payload })
}

fn validate_hello_message(message: &mut SerialMessage) -> Result<(), String> {
    if message.topic != "hello" {
        return Err("device did not return a hello message".to_string());
    }
    let board_device_id = first_json_string(
        &message.payload,
        &["boardDeviceId", "localDeviceId", "deviceId"],
    );
    if board_device_id.is_empty() {
        return Err("hello did not include a board device id".to_string());
    }
    let runtime = runtime_from_hello_payload(&message.payload);
    if !matches!(runtime.as_str(), "esp-p4" | "linux") {
        return Err("hello did not identify a supported device runtime".to_string());
    }
    if let Some(object) = message.payload.as_object_mut() {
        object.insert("runtime".to_string(), serde_json::json!(runtime));
    }
    Ok(())
}

fn hello_ack_due(last_sent: Option<Instant>, now: Instant, desktop_device_id: &str) -> bool {
    // P4 acknowledges bind/ack with hello. Echoing every hello creates an
    // unbounded hello -> ack -> hello loop. Linux/P4 periodic hello still lets
    // a lost ACK retry; an empty desktop identity cannot establish a binding.
    !desktop_device_id.trim().is_empty()
        && last_sent.is_none_or(|last| now.saturating_duration_since(last) >= Duration::from_secs(2))
}

fn serial_probe_handshake_messages(desktop_device_id: &str) -> [serde_json::Value; 2] {
    [
        serde_json::json!({
            // P4 replies to bind immediately. Linux board-runtime ignores it
            // and keeps its short hello heartbeat active; sending ack here
            // would suppress that heartbeat before identity is verified.
            "topic": "bind",
            "payload": { "desktopDeviceId": desktop_device_id },
        }),
        serde_json::json!({
            "v": 1,
            "type": "hello",
            "desktopDeviceId": desktop_device_id,
            "namespace": "desk",
        }),
    ]
}

fn send_serial_probe_handshakes(
    writer: &mut dyn serialport::SerialPort,
    desktop_device_id: &str,
    nonce: &str,
    p4_jsonl_probe: bool,
) -> Result<(), String> {
    if !control_integrity::valid_nonce(nonce) { return Err("invalid control handshake nonce".to_string()); }
    let mut messages=serial_probe_handshake_messages(desktop_device_id);
    messages[0]["payload"]=control_integrity::ack_payload(desktop_device_id,Some(nonce))
        .ok_or_else(||"invalid control handshake nonce".to_string())?;
    if p4_jsonl_probe {
        let mut bytes = live_audio_pacing::P4_DISCARD_LINE.to_vec();
        for message in &messages {
            serde_json::to_writer(&mut bytes, message).map_err(|error| error.to_string())?;
            bytes.push(b'\n');
        }
        return write_serial_live_frame(
            writer, &bytes, P4_CH343_SERIAL_WRITE_SLICE_BYTES, P4_CH343_SERIAL_WRITE_GAP,
        ).map(|_| ()).map_err(|error| format!("serial handshake write failed: {error}"));
    }
    for message in messages {
        let mut line = serde_json::to_string(&message).map_err(|error| error.to_string())?;
        line.push('\n');
        writer
            .write_all(line.as_bytes())
            .map_err(|error| format!("serial handshake write failed: {error}"))?;
    }
    flush_serial_writer(writer)
        .map_err(|error| format!("serial handshake flush failed: {error}"))
}

fn serial_probe_attempt_timeout(first: bool, baud: u32, timeout: Duration, p4_bridge: bool) -> Duration {
    if p4_bridge {
        if first { timeout.max(SERIAL_P4_COLD_BOOT_TIMEOUT) } else { SERIAL_AUTO_PROBE_TIMEOUT }
    } else if first && (matches!(baud, P4_UNIFIED_UART_BAUD | P4_COMPAT_UART_BAUD) || !cfg!(windows)) {
        timeout.max(SERIAL_PROBE_TIMEOUT)
    } else {
        timeout
    }
}

// A temporary read error does not invalidate a partial physical frame. Use
// the same policy while probing and while connected; callers retain their
// original deadline/cancellation checks. This never retries a write.
fn serial_read_recovery_delay(error: &std::io::Error) -> Option<Duration> {
    match error.kind() {
        std::io::ErrorKind::TimedOut => Some(Duration::ZERO),
        std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock => {
            Some(Duration::from_millis(2))
        }
        _ => None,
    }
}

fn probe_serial_port(
    port_name: &str,
    baud_candidates: &[u32],
    desktop_device_id: &str,
    probe_timeout: Duration,
    p4_bridge: bool,
    deadline: Option<Instant>,
    closing: &AtomicBool,
) -> Result<ProbedSerialPort, String> {
    probe_serial_port_with(port_name, baud_candidates, desktop_device_id, probe_timeout,
        p4_bridge, deadline, closing, |port, baud| connection_handle::open_serial_pair_until(port, baud, deadline, Some(closing)),
        |port, baud| port.set_baud_rate(baud))
}

#[allow(clippy::too_many_arguments)]
fn probe_serial_port_with(
    port_name: &str,
    baud_candidates: &[u32],
    desktop_device_id: &str,
    probe_timeout: Duration,
    p4_bridge: bool,
    deadline: Option<Instant>,
    closing: &AtomicBool,
    mut open: impl FnMut(&str, u32) -> connection_handle::ProbeResult,
    mut change_baud: impl FnMut(&mut dyn serialport::SerialPort, u32) -> serialport::Result<()>,
) -> Result<ProbedSerialPort, String> {
    let ensure_open = || {
        if closing.load(Ordering::Acquire) { Err("USB shutdown in progress") } else { Ok(()) }
    };
    ensure_open()?;
    if baud_candidates.is_empty() {
        return Err("no baud candidates for serial probe".into());
    }
    if deadline.is_some_and(|end| Instant::now() >= end) {
        return Err("serial probe deadline expired".into());
    }
    // Open once at a supported baseline. Drivers may reject 4 Mbaud after
    // opening the physical port; test high rates on the same live handles.
    // Every unsuccessful return, including cancellation and I/O errors, hands
    // the unverified pair back to the macOS driver worker.
    let mut pending = open(port_name, LEGACY_USB_SERIAL_BAUD)?;
    let (writer, reader) = pending.handles();
    let mut configured_baud = Some(LEGACY_USB_SERIAL_BAUD);
    let mut failures = Vec::new();
    let mut first = true;
    for baud in baud_candidates.iter().copied() {
        ensure_open()?;
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Err("serial probe deadline expired".into());
        }
        if configured_baud != Some(baud) {
            configured_baud = None;
            if let Err(error) = change_baud(writer.as_mut(), baud) {
                failures.push(format!("{baud} baud: {error}"));
                continue;
            }
            configured_baud = Some(baud);
            reader.consume(reader.buffer().len());
            let _ = writer.clear(serialport::ClearBuffer::Input);
        }

        let normal_timeout = serial_probe_attempt_timeout(first, baud, probe_timeout, p4_bridge);
        let attempt_timeout = deadline.map_or(normal_timeout, |end|
            normal_timeout.min(end.saturating_duration_since(Instant::now())));
        if attempt_timeout.is_zero() { return Err("serial probe deadline expired".into()); }
        first = false;
        transfer_log::record(
            "connection",
            "probe",
            serde_json::json!({
                "port": port_name, "baud": baud, "timeoutMs": attempt_timeout.as_millis(),
            }),
        );
        let control_nonce=uuid::Uuid::new_v4().simple().to_string();
        send_serial_probe_handshakes(writer.as_mut(), desktop_device_id, &control_nonce, p4_bridge)
            .map_err(|error| format!("{baud} baud: {error}"))?;

        let started = Instant::now();
        let mut next_handshake_at = started + SERIAL_PROBE_HANDSHAKE_RETRY_INTERVAL;
        let mut line_buffer = Vec::with_capacity(32 * 1024);
        let mut rejections = receive_diagnostics::Rejections::default();
        let mut integrity_rejections=[0u64;6];
        while started.elapsed() < attempt_timeout && deadline.is_none_or(|end| Instant::now() < end) {
            ensure_open()?;
            if Instant::now() >= next_handshake_at {
                if let Err(error) = send_serial_probe_handshakes(writer.as_mut(), desktop_device_id,&control_nonce,p4_bridge)
                {
                    return Err(format!("{baud} baud handshake retry failed: {error}"));
                }
                next_handshake_at = Instant::now() + SERIAL_PROBE_HANDSHAKE_RETRY_INTERVAL;
            }
            let frame = match read_serial_frame(reader, &mut line_buffer) {
                Ok(Some(line)) => line,
                Ok(None) => return Err(format!("{baud} baud: serial port closed during probe")),
                Err(error) if serial_read_recovery_delay(&error).is_some() => {
                    let delay = serial_read_recovery_delay(&error).unwrap();
                    if !delay.is_zero() { thread::sleep(delay); }
                    continue;
                }
                Err(error) => {
                    return Err(format!("{baud} baud read failed: {error}"));
                }
            };
            let line = &frame.text;
            let Some(mut message) = parse_serial_frame(&frame) else {
                if let Some(reason)=frame.integrity.failure.or_else(||(frame.integrity.framed&&!frame.valid_utf8).then_some(control_integrity::Failure::Utf8)) {
                    log_serial_integrity_failure(frame.integrity,reason,&mut integrity_rejections,"probe",0,baud);
                }
                log_rejected_serial_line(&line, &mut rejections, "probe", 0, baud);
                continue;
            };
            if message.topic != "hello" {
                continue;
            }
            if !control_integrity::hello_matches_probe(&message.payload,frame.integrity.framed,&control_nonce) {
                log_serial_integrity_failure(frame.integrity,control_integrity::Failure::Negotiation,&mut integrity_rejections,"probe",0,baud);
                continue;
            }
            if let Err(error) = validate_hello_message(&mut message) {
                failures.push(format!("{baud} baud rejected hello: {error}"));
                continue;
            }
            let (writer, reader) = pending.accept();
            return Ok(ProbedSerialPort::from_verified_reader(writer, reader, baud, message));
        }
        failures.push(format!("{baud} baud: no valid protocol hello"));
    }

    Err(format!(
        "{port_name} did not identify as a supported Pet Manager device ({})",
        failures.join("; ")
    ))
}

#[allow(dead_code)]
const P4_AUDIO_PATCH_CONTRACT: &str = "p4-audio-patch-v1";

#[derive(Clone)]
struct P4AudioPatchFile {
    family: String,
    path: String,
    bytes: Vec<u8>,
}

fn validate_p4_audio_patch_wav(bytes: &[u8]) -> Result<(), String> {
    // Keep the existing profile/size limit, then match the overlay firmware's
    // exact RIFF framing before admission. This never edits/repairs WAV bytes.
    validate_p4_audio_wav(bytes)?;
    let u32_at = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    if u32_at(4) != bytes.len() - 8 { return Err("audio-only WAV RIFF size mismatch".into()); }
    let mut offset = 12usize;
    let mut format = false;
    let mut data = false;
    while offset + 8 <= bytes.len() {
        let tag = &bytes[offset..offset + 4];
        let size = u32_at(offset + 4);
        offset += 8;
        let end = offset.checked_add(size).filter(|end| *end <= bytes.len()).ok_or("audio-only WAV chunk overflow")?;
        if tag == b"fmt " {
            if size < 16 { return Err("audio-only WAV format truncated".into()); }
            format = bytes[offset..offset + 4] == [1, 0, 1, 0]
                && u32_at(offset + 4) == 16_000 && u32_at(offset + 8) == 32_000
                && bytes[offset + 12..offset + 16] == [2, 0, 16, 0];
        } else if tag == b"data" {
            if !format || size == 0 || size & 1 != 0 || size > 1024 * 1024 {
                return Err("audio-only WAV data/profile mismatch".into());
            }
            data = true;
        }
        offset = end.checked_add(size & 1).filter(|end| *end <= bytes.len()).ok_or("audio-only WAV padding overflow")?;
    }
    if !format || !data || offset != bytes.len() { return Err("audio-only WAV framing mismatch".into()); }
    Ok(())
}

fn p4_audio_patch_byte_count(files: &[P4AudioPatchFile]) -> Result<u64, String> {
    if files.len() > 24 { return Err("audio-only file limit exceeded".into()); }
    let mut paths = HashSet::new();
    let mut families = HashSet::new();
    let mut total = 0u64;
    for file in files {
        if file.family.is_empty() || file.family.len() > 32
            || !file.family.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.')
            || file.path != format!("p4/audio/{}.wav", file.family)
            || !paths.insert(file.path.as_str()) || !families.insert(file.family.as_str()) {
            return Err("audio-only requires unique bounded family WAV paths".into());
        }
        validate_p4_audio_patch_wav(&file.bytes)?;
        total = total.checked_add(file.bytes.len() as u64).ok_or("audio-only size overflow")?;
    }
    if total > 2 * 1024 * 1024 { return Err("audio-only total exceeds 2 MiB".into()); }
    Ok(total)
}

fn p4_audio_patch_send_files<F, P>(
    files: &[P4AudioPatchFile], mut send_chunk: F, on_progress: &P,
) -> Result<(), String>
where F: FnMut(&str, u32, u64, &[u8]) -> Result<(), String>,
      P: Fn(u32, u32, u64, u64) {
    let total = p4_audio_patch_byte_count(files)?;
    let mut sent = 0u64;
    on_progress(0, files.len() as u32, 0, total);
    for (file_index, file) in files.iter().enumerate() {
        let mut offset = 0u64;
        for (index, chunk) in file.bytes.chunks(4096).enumerate() {
            send_chunk(&file.path, index as u32, offset, chunk)?;
            offset += chunk.len() as u64;
            sent += chunk.len() as u64;
            on_progress(file_index as u32, files.len() as u32, sent, total);
        }
        on_progress(file_index as u32 + 1, files.len() as u32, sent, total);
    }
    Ok(())
}

#[allow(dead_code)]
fn p4_audio_patch_target(
    builtin: bool, builtin_protected: bool, active_slot: Option<u32>,
    active_pack: &str, capability: Option<&str>,
) -> Result<u32, String> {
    if capability != Some(P4_AUDIO_PATCH_CONTRACT) {
        return Err("设备固件不支持安全的独立音效更新，请升级固件；未下发视频或切换形象。".into());
    }
    if active_pack.len() != 64 || !active_pack.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
        return Err("当前形象身份未确认，未下发音效。".into());
    }
    let target = if builtin { 0 } else { 1 };
    if active_slot != Some(target) || (builtin && !builtin_protected) {
        return Err("设备当前形象与音效目标不一致，请先确认当前形象；未自动切换或完整上传。".into());
    }
    Ok(target)
}

fn p4_audio_patch_transfer_assets(assets: &[AppearanceAssetEntry]) -> Result<Vec<&AppearanceAssetEntry>, String> {
    let mut selected = Vec::new();
    for asset in assets {
        match asset.kind {
            "p4-audio" if asset.device_path.starts_with("p4/audio/") && asset.device_path.ends_with(".wav") => selected.push(asset),
            "p4-manifest" | "p4-h264" => {},
            _ => return Err("audio-only invalid prepared asset kind/path".into()),
        }
    }
    Ok(selected)
}

fn load_p4_audio_patch_files(
    appearance_dir: &Path, app_data_dir: &Path, builtin: bool,
) -> Result<(Vec<P4AudioPatchFile>, Vec<AppearanceAssetDigest>), String> {
    if builtin {
        // Do not inspect/prepare the default video pack. Only the explicit WAV
        // override map is input; firmware supplies the protected default identity.
        let map_path = appearance_dir.join("audio-overrides.json");
        if map_path.is_symlink() || appearance_dir.ancestors().any(|p| p.is_symlink()) {
            return Err("audio-only override path must be regular local source".into());
        }
        let overrides: std::collections::BTreeMap<String, String> = match std::fs::File::open(&map_path) {
            Ok(file) => {
                let mut bytes=Vec::new();
                file.take(65_537).read_to_end(&mut bytes).map_err(|_| "无法读取内置形象音效设置")?;
                if bytes.len()>65_536 { return Err("audio-only override map is too large".into()); }
                serde_json::from_slice(&bytes).map_err(|_| "内置形象音效设置损坏")?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Default::default(),
            Err(_) => return Err("无法读取内置形象音效设置".into()),
        };
        if overrides.len() > 24 { return Err("audio-only file limit exceeded".into()); }
        let mut files = Vec::new();
        let temporary = tempfile::tempdir().map_err(|_| "audio-only staging unavailable")?;
        if !overrides.is_empty() {
            let directory = appearance_dir.join("audio-overrides");
            if directory.is_symlink() { return Err("audio-only override directory must not be a symlink".into()); }
            let root = directory.canonicalize().map_err(|_| "audio-only override directory unavailable")?;
            if !root.starts_with(app_data_dir.canonicalize().map_err(|_| "audio-only local source root unavailable")?) {
                return Err("audio-only override directory escaped local source".into());
            }
            for (family, relative) in overrides {
                if family.is_empty() || family.len() > 32
                    || !family.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.') {
                    return Err("audio-only invalid family".into());
                }
                let rel = Path::new(&relative);
                if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
                    return Err("audio-only invalid source path".into());
                }
                let source = app_data_dir.join(rel);
                if source.ancestors().any(|p|p.is_symlink()) || source.extension().and_then(|v| v.to_str()) != Some("wav")
                    || source.canonicalize().map_err(|_| "audio-only source unavailable")? != root.join(format!("{family}.wav")) {
                    return Err("audio-only source is outside the selected override directory".into());
                }
                let output = temporary.path().join(format!("{family}.wav"));
                stage_p4_audio_cue(&source, &output)?;
                let bytes = std::fs::read(output).map_err(|_| "audio-only normalized WAV unavailable")?;
                files.push(P4AudioPatchFile { path: format!("p4/audio/{family}.wav"), family, bytes });
            }
        }
        p4_audio_patch_byte_count(&files)?;
        return Ok((files, Vec::new()));
    }
    // A custom appearance still requires its validated ready profile/video
    // identity. Only WAV bytes enter the transfer set, never manifest/video.
    let assets = load_prepared_p4_appearance_pack(appearance_dir)?;
    let mut files = Vec::new();
    let mut videos = Vec::new();
    for asset in p4_audio_patch_transfer_assets(&assets)? {
        let bytes = std::fs::read(&asset.source_path).map_err(|_| "audio-only WAV unavailable")?;
        files.push(P4AudioPatchFile { family: asset.family_name.clone(), path: asset.device_path.clone(), bytes });
    }
    for asset in assets.into_iter().filter(|asset| asset.kind == "p4-h264") {
        videos.extend(digest_appearance_assets(&[asset])?);
    }
    p4_audio_patch_byte_count(&files)?;
    Ok((files, videos))
}

const CENTER_TITLE_PATH: &str = "runtime/center-title.rle";

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct ComponentCenterTitle {
    text: String,
    data: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GlobalCuePhase {
    Slots,
    Begin,
    Chunk,
    Commit,
    Abort,
}

impl GlobalCuePhase {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Slots => "slot-query",
            Self::Begin => "audio-begin",
            Self::Chunk => "audio-chunk",
            Self::Commit => "audio-commit",
            Self::Abort => "audio-abort",
        }
    }
}

/// Run the global WAV transaction over a board- and boot-bound transport.
/// A transport submits each mutation once and returns the authenticated phase ACK.
pub(crate) fn sync_global_cues<E>(
    app_data_dir: &Path,
    expected_board_device_id: &str,
    boot: &str,
    id: &str,
    current: impl Fn() -> Result<(), String>,
    mut exchange: E,
    abort_on_cancel: bool,
    on_progress: impl Fn(u32, u32, u64, u64),
) -> Result<(u32, u64, bool), String>
where
    E: FnMut(GlobalCuePhase, &serde_json::Value) -> Result<serde_json::Value, String>,
{
    current()?;
    // Fresh, nonce-bound readonly proof; no cached activation or Full.
    let query = serde_json::json!({"transferId":id,"queryNonce":id,"scope":"global",
        "observationSchema":appearance_recovery::SCHEMA,
        "expectedBoardDeviceId":expected_board_device_id,"expectedBootId":boot});
    let state = exchange(GlobalCuePhase::Slots, &query)?;
    current()?;
    if state["ok"] != true
        || state["transferId"] != id
        || state["phase"] != "slot-query"
        || state["queryNonce"].as_str() != Some(id)
        || state["boardDeviceId"].as_str() != Some(expected_board_device_id)
        || state["bootId"].as_str() != Some(boot)
        || state["serialized"] != true
        || state["quiescent"] != true
        || state["observationSchema"].as_str() != Some(appearance_recovery::SCHEMA)
        || state.get("errorCode").is_some()
        || state.get("proof").is_some()
        || !state["nativeIoEpoch"]
            .as_u64()
            .is_some_and(|n| n < u64::from(u32::MAX))
    {
        return Err("audio-only current identity proof unavailable".into());
    }
    for key in [
        "snapshotChanged",
        "assetTransferActive",
        "rawReceiving",
        "appearanceOwnerActive",
        "assetFileOpen",
        "assetSlotPending",
        "nativeTransferActive",
        "nativeReceiving",
        "nativeWorkerPending",
        "protocolWorkerPending",
        "storageWorkerPending",
        "firmwareOtaActive",
        "rebootPending",
    ] {
        if state[key].as_bool() != Some(false) {
            return Err("audio-only device is not quiescent".into());
        }
    }
    let rows = state["slots"]
        .as_array()
        .filter(|rows| rows.len() == 2)
        .ok_or("audio-only slot proof unavailable")?;
    let mut seen = HashSet::new();
    for row in rows {
        let n = row["slot"]
            .as_u64()
            .filter(|n| *n <= 1)
            .ok_or("audio-only invalid slot proof")?;
        if !seen.insert(n) || row["valid"].as_bool().is_none() {
            return Err("audio-only invalid slot proof".into());
        }
    }
    let slots = parse_p4_appearance_slot_state(&state)?;
    let active = slots
        .active_slot
        .and_then(|slot| slots.slots.iter().find(|s| s.slot == slot))
        .ok_or("audio-only current slot unavailable")?;
    // The active slot is readonly transport authority, not cue storage identity.
    let slot = slots
        .active_slot
        .filter(|n| *n <= 1)
        .ok_or("audio-only current slot unavailable")?;
    if active.pack_id.len() != 64
        || !active
            .pack_id
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err("audio-only current identity unavailable".into());
    }
    let global_dir = app_data_dir.join("global-audio-cues");
    let (files, _) = load_p4_audio_patch_files(&global_dir, app_data_dir, true)?;
    let total = p4_audio_patch_byte_count(&files)?;
    let metadata = files
        .iter()
        .map(|f| {
            serde_json::json!({"family":f.family,"path":f.path,
        "size":f.bytes.len(),"checksum":asset_checksum_hex(&f.bytes)})
        })
        .collect::<Vec<_>>();
    let binding = || {
        serde_json::json!({"transferId":id,
        "boardDeviceId":expected_board_device_id,"bootId":boot,"slot":slot,
        "packId":active.pack_id,"scope":"global"})
    };
    let mut begin = binding();
    begin["files"] = serde_json::json!(metadata);
    begin["totalBytes"] = serde_json::json!(total);
    current()?;
    // New protocol only: original manifest/raw/builtin files remain
    // protected. Unknown results never reach a replay, Full or abort.
    let admitted = exchange(GlobalCuePhase::Begin, &begin)?;
    let exact = |ack: &serde_json::Value, phase: &str| {
        ack["ok"].as_bool() == Some(true)
            && ack.get("errorCode").is_none()
            && ack.get("error").is_none()
            && ack["transferId"].as_str() == Some(id)
            && ack["phase"].as_str() == Some(phase)
            && ack["boardDeviceId"].as_str() == Some(expected_board_device_id)
            && ack["bootId"].as_str() == Some(boot)
            && ack["slot"].as_u64() == Some(u64::from(slot))
            && ack["packId"].as_str() == Some(active.pack_id.as_str())
    };
    if !exact(&admitted, "audio-begin") {
        return Err("audio-only admission outcome unknown; no replay".into());
    }
    // An explicit cancellation between acknowledged phases may retire the exact
    // admitted LAN staging transaction. Never send abort after an uncertain send.
    let check_before_write = |send: &mut E| -> Result<(), String> {
        match current() {
            Err(error) if abort_on_cancel && error == APPEARANCE_SYNC_CANCELLED_ERROR => {
                let ack = send(GlobalCuePhase::Abort, &binding())?;
                if !exact(&ack, "audio-abort") {
                    return Err("音效中止结果未确认。".into());
                }
                Err(error)
            }
            result => result,
        }
    };
    p4_audio_patch_send_files(
        &files,
        |path, index, offset, chunk| {
            check_before_write(&mut exchange)?;
            let mut payload = binding();
            payload["path"] = serde_json::json!(path);
            payload["index"] = serde_json::json!(index);
            payload["offset"] = serde_json::json!(offset);
            payload["data"] =
                serde_json::json!(base64::engine::general_purpose::STANDARD.encode(chunk));
            let ack = exchange(GlobalCuePhase::Chunk, &payload)?;
            let next = offset + chunk.len() as u64;
            if !exact(&ack, "audio-chunk")
                || ack["path"].as_str() != Some(path)
                || ack["index"].as_u64() != Some(u64::from(index))
                || ack["nextIndex"].as_u64() != Some(u64::from(index) + 1)
                || ack["receivedBytes"].as_u64() != Some(next)
            {
                return Err("audio-only chunk outcome unknown; no replay".into());
            }
            Ok(())
        },
        &on_progress,
    )?;
    check_before_write(&mut exchange)?;
    let mut commit = binding();
    commit["files"] = serde_json::json!(files.len());
    commit["totalBytes"] = serde_json::json!(total);
    let committed = exchange(GlobalCuePhase::Commit, &commit)?;
    if !exact(&committed, "audio-commit")
        || committed["files"].as_u64() != Some(files.len() as u64)
        || committed["totalBytes"].as_u64() != Some(total)
        || !committed["audioGeneration"]
            .as_u64()
            .is_some_and(|n| n > 0 && n <= u64::from(u32::MAX))
    {
        return Err("audio-only commit outcome unknown; no replay".into());
    }
    current()?;
    Ok((files.len() as u32, total, false))
}

impl UsbSerialManager {
    pub fn sync_appearance_audio_only_p4<F>(
        &self,
        _appearance_dir: &Path,
        app_data_dir: &Path,
        expected_board_device_id: &str,
        _builtin: bool,
        on_progress: F,
    ) -> Result<(u32, u64, bool), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        let guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|_| "audio-only owner unavailable")?;
        self.with_appearance_user_intent(expected_board_device_id, None, &guard, || {
            let (status, generation) = self.connected_board_snapshot(expected_board_device_id)?;
            if status.capabilities["globalAudioCues"].as_str() != Some("p4-global-audio-cues-v1") {
                return Err(
                    "设备固件不支持安全的独立音效更新，请升级固件；未下发视频或切换形象。".into(),
                );
            }
            let boot = status.boot_id.clone();
            if boot.is_empty() {
                return Err("audio-only boot identity unavailable".into());
            }
            let current = || -> Result<(), String> {
                self.ensure_appearance_sync_not_cancelled(None)?;
                self.check_appearance_connection()?;
                let (now, id) = self.connected_board_snapshot(expected_board_device_id)?;
                if id != generation || now.boot_id != boot {
                    return Err("audio-only connection changed; no replay".into());
                }
                Ok(())
            };
            let id = format!("audio-only-{}", uuid::Uuid::new_v4());
            sync_global_cues(
                app_data_dir,
                expected_board_device_id,
                &boot,
                &id,
                current,
                |phase, payload| {
                    let index = payload["index"]
                        .as_u64()
                        .and_then(|n| u32::try_from(n).ok());
                    self.send_asset_command_and_wait_timeout(
                        &format!("asset/{}", phase.label()),
                        payload,
                        &id,
                        phase.label(),
                        payload["path"].as_str(),
                        index,
                        if phase == GlobalCuePhase::Slots {
                            ASSET_STAT_TIMEOUT
                        } else {
                            ASSET_ACK_TIMEOUT
                        },
                    )
                },
                false,
                on_progress,
            )
        })
    }
}

fn sync_appearance_p4_native<F>(
    owner: &UsbSerialManager,
    appearance_dir: &std::path::Path,
    _app_data_dir: &std::path::Path,
    expected_board_device_id: &str,
    use_device_builtin: bool,
    cancel_requested: &AtomicBool,
    on_progress: F,
) -> Result<(u32, u64, bool), String>
where
    F: Fn(u32, u32, u64, u64),
{
    if cancel_requested.load(Ordering::SeqCst) {
        return Err(APPEARANCE_SYNC_CANCELLED_ERROR.to_string());
    }
    owner.check_appearance_connection()?;
    let mut transport = NativeUsbP4Transport::open(expected_board_device_id)?;
    transport.appearance_owner=Some(owner.clone());
    if use_device_builtin {
        let id = format!("builtin-{}", uuid::Uuid::new_v4());
        transport.send_json_value(&serde_json::json!({"topic":"asset/slot-query","payload":{"transferId":id}}))?;
        let ack = transport.wait_asset_ack_timeout(&id,"slot-query",None,cancel_requested,ASSET_STAT_TIMEOUT)?;
        if ack["builtinProtected"] != true {
            return Err("设备尚未声明受保护的内置形象，请先升级固件；未自动重传。".into());
        }
        let state = parse_p4_appearance_slot_state(&ack)?;
        let slot = p4_builtin_slot(&state)?;
        if state.active_slot != Some(slot.slot) {
            owner.ensure_appearance_sync_not_cancelled(None)?;
            transport.send_json_value(&serde_json::json!({"topic":"asset/activate","payload":{"transferId":id,"slot":slot.slot,"packId":slot.pack_id}}))?;
            transport.wait_asset_ack_timeout(&id,"activate",None,cancel_requested,ASSET_ACK_TIMEOUT)?;
        }
        transfer_log::record("appearance","builtin_activated",serde_json::json!({"files":0,"bytes":0,"transport":"native-usb"}));
        on_progress(0,0,0,0);
        return Ok((0,0,true));
    }
    let assets = load_prepared_p4_appearance_pack(appearance_dir)?;
    if prepared_p4_requires_system_cues(appearance_dir)? {
        let id = format!("cue-check-{}", uuid::Uuid::new_v4());
        transport.send_json_value(&serde_json::json!({"topic":"asset/slot-query","payload":{"transferId":id}}))?;
        let ack = transport.wait_asset_ack_timeout(&id,"slot-query",None,cancel_requested,ASSET_STAT_TIMEOUT)?;
        if ack["systemCues"] != true {
            return Err("此形象使用公共提示音，请先升级设备固件至 0.7.63 或更新版本。".into());
        }
    }
    if cancel_requested.load(Ordering::SeqCst) {
        return Err(APPEARANCE_SYNC_CANCELLED_ERROR.to_string());
    }

    let total_files: u32 = assets.len() as u32;
    let (total_bytes, native_raw_bytes) = p4_upload_sizes(&assets)?;
    let pack_id = p4_pack_id_from_assets(&assets)?;
    let transfer_id = format!(
        "p4-native-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
    );
    transport.send_json_value(&serde_json::json!({
        "topic": "asset/slot-query",
        "payload": {"transferId": transfer_id}
    }))?;
    match transport
        .wait_asset_ack_timeout(
            &transfer_id,
            "slot-query",
            None,
            cancel_requested,
            ASSET_STAT_TIMEOUT,
        )
        .and_then(|ack| parse_p4_appearance_slot_state(&ack))
    {
        Ok(state) => {
            if let Some(cached) = state.slots.iter().find(|slot| slot.pack_id == pack_id) {
                if state.active_slot == Some(cached.slot) {
                    eprintln!(
                        "[usb-p4-native-ota] skip transfer: active slot already has pack_id={}",
                        pack_id
                    );
                    on_progress(0, total_files, 0, total_bytes);
                    return Ok((0, 0, false));
                }
                owner.ensure_appearance_sync_not_cancelled(None)?;
                transport.send_json_value(&serde_json::json!({
                    "topic": "asset/activate",
                    "payload": {
                        "transferId": transfer_id,
                        "slot": cached.slot,
                        "packId": pack_id,
                    }
                }))?;
                transport.wait_asset_ack_timeout(
                    &transfer_id,
                    "activate",
                    None,
                    cancel_requested,
                    ASSET_ACK_TIMEOUT,
                )?;
                eprintln!(
                    "[usb-p4-native-ota] reactivated cached slot={} pack_id={}",
                    cached.slot, pack_id
                );
                on_progress(0, total_files, 0, total_bytes);
                return Ok((0, 0, true));
            }
        }
        Err(error) => return Err(error),
    }
    ensure_p4_native_full_pack_supported(&assets)?;
    let payloads = p4_upload_snapshot(&assets, total_bytes, native_raw_bytes, &pack_id)?;
    eprintln!(
        "[usb-p4-native-ota] begin native USB bulk transfer_id={} files={} bytes={}",
        transfer_id, total_files, total_bytes
    );
    transfer_log::record(
        "appearance",
        "native_transaction_started",
        serde_json::json!({
            "transferId": transfer_id.as_str(),
            "boardDeviceId": expected_board_device_id,
            "files": total_files,
            "bytes": total_bytes,
            "transport": "native-usb-v1",
            "packId": pack_id.as_str(),
        }),
    );

    let transfer_result = (|| {
        let mut file_count = 0u32;
        let mut byte_count = 0u64;
        on_progress(0, total_files, 0, total_bytes);
        for (asset, (_, bytes)) in assets.iter().zip(&payloads) {
            if cancel_requested.load(Ordering::SeqCst) {
                return Err(APPEARANCE_SYNC_CANCELLED_ERROR.to_string());
            }
            let file_size = bytes.len() as u64;
            let checksum = asset_checksum_hex(bytes);
            transfer_log::record(
                "appearance",
                "native_file_started",
                serde_json::json!({
                    "transferId": transfer_id.as_str(),
                    "devicePath": asset.device_path.as_str(),
                    "sourcePath": &asset.source_path,
                    "size": file_size,
                    "checksum": checksum.as_str(),
                }),
            );
            let metadata = serde_json::to_vec(&serde_json::json!({
                "transferId": transfer_id.as_str(),
                "path": asset.device_path.as_str(),
                "size": file_size,
                "checksum": checksum.as_str(),
                "rawBytes": native_raw_bytes,
            }))
            .map_err(|e| e.to_string())?;
            transport.send_frame(P4_NATIVE_KIND_FILE_BEGIN, &metadata)?;
            transport.wait_asset_ack(
                &transfer_id,
                "file-begin",
                Some(&asset.device_path),
                cancel_requested,
            )?;

            for (index, chunk) in bytes.chunks(P4_NATIVE_USB_FILE_CHUNK_SIZE).enumerate() {
                if cancel_requested.load(Ordering::SeqCst) {
                    return Err(APPEARANCE_SYNC_CANCELLED_ERROR.to_string());
                }
                transport.send_frame(P4_NATIVE_KIND_FILE_DATA, chunk)?;
                let chunk_bytes_sent = std::cmp::min(
                    ((index + 1) * P4_NATIVE_USB_FILE_CHUNK_SIZE) as u64,
                    file_size,
                );
                on_progress(
                    file_count,
                    total_files,
                    byte_count + chunk_bytes_sent,
                    total_bytes,
                );
            }

            let end_metadata = serde_json::to_vec(&serde_json::json!({
                "transferId": transfer_id.as_str(),
                "path": asset.device_path.as_str(),
            }))
            .map_err(|e| e.to_string())?;
            transport.send_frame(P4_NATIVE_KIND_FILE_END, &end_metadata)?;
            transport.wait_asset_ack(
                &transfer_id,
                "file",
                Some(&asset.device_path),
                cancel_requested,
            )?;

            file_count += 1;
            byte_count += file_size;
            on_progress(file_count, total_files, byte_count, total_bytes);
        }

        let commit_metadata = serde_json::to_vec(&serde_json::json!({
            "transferId": transfer_id.as_str(),
            "fileCount": file_count,
            "totalBytes": byte_count,
        }))
        .map_err(|e| e.to_string())?;
        transport.send_frame(P4_NATIVE_KIND_COMMIT, &commit_metadata)?;
        transport.wait_asset_ack(&transfer_id, "commit", None, cancel_requested)?;
        eprintln!(
            "[usb-p4-native-ota] commit transfer_id={} sent_files={} sent_bytes={}",
            transfer_id, file_count, byte_count
        );
        transfer_log::record(
            "appearance",
            "native_transaction_committed",
            serde_json::json!({
                "transferId": transfer_id.as_str(),
                "files": file_count,
                "bytes": byte_count,
            }),
        );

        Ok((file_count, byte_count, false))
    })();
    if let Err(error) = &transfer_result {
        transfer_log::record(
            "appearance",
            "native_transaction_failed",
            serde_json::json!({
                "transferId": transfer_id.as_str(),
                "error": error,
            }),
        );
        // Preserve unknown native state; no implicit abort/patch commit.
    }
    transfer_result
}

fn ensure_p4_native_full_pack_supported(assets: &[AppearanceAssetEntry]) -> Result<(), String> {
    let raw_video_count = assets
        .iter()
        .filter(|asset| {
            asset.device_path.ends_with(".h264") || asset.device_path.ends_with(".mjpg")
        })
        .count();
    if raw_video_count == 0 {
        return Ok(());
    }

    Err(format!(
        "原生 USB 当前只能安全激活设备上的缓存形象，不能完整写入包含 {raw_video_count} 个 raw 视频的形象包；请将 Type-C 切回 USB-UART 模式后重试"
    ))
}

#[derive(Default)]
struct OtaSerialRebind {
    original_generation: u64,
    rebound_generation: u64,
    binding: bool,
}

struct OtaSerialRebindScope<'a>(&'a Mutex<OtaSerialRebind>);

impl Drop for OtaSerialRebindScope<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.0.lock() {
            *state = OtaSerialRebind::default();
        }
    }
}

struct PendingOtaHello {
    board: String,
    boot: String,
    nonce: String,
    next_bind: Instant,
}

fn hello_boot_id(payload: &serde_json::Value) -> Option<&str> {
    payload["capabilities"]["debugBootId"].as_str()
        .filter(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

impl PendingOtaHello {
    fn from_offer(payload: &serde_json::Value, old: &UsbConnectionStatus) -> Option<Self> {
        let board = first_json_string(payload, &["boardDeviceId", "localDeviceId", "deviceId"]);
        let boot = hello_boot_id(payload)?;
        if board != old.board_device_id || old.boot_id.is_empty() || boot == old.boot_id
            || runtime_from_hello_payload(payload) != "esp-p4" {
            return None;
        }
        Some(Self {
            board,
            boot: boot.to_owned(),
            nonce: uuid::Uuid::new_v4().simple().to_string(),
            next_bind: Instant::now(),
        })
    }

    fn confirms(&self, message: &SerialMessage, framed: bool) -> bool {
        message.topic == "hello" && framed
            && control_integrity::confirmed_nonce(&message.payload) == Some(self.nonce.as_str())
            && hello_boot_id(&message.payload) == Some(self.boot.as_str())
            && first_json_string(&message.payload, &["boardDeviceId", "localDeviceId", "deviceId"]) == self.board
            && runtime_from_hello_payload(&message.payload) == "esp-p4"
    }
}

struct WidgetTransferIntent {
    board: String,
    widget: String,
    digest: String,
    id: String,
}

enum WidgetTransferStatus {
    Missing,
    Pending(usize),
    Committed,
}

/// Injectable desktop BLE link backend (CoreBluetooth on macOS, mock in tests).
/// Never relies on process-global `OnceLock` singletons so unit tests can run
/// in parallel in-process with isolated instances.
pub(crate) trait BleLinkBackend: Send + Sync {
    fn status(&self) -> UsbConnectionStatus;
    fn send_line_bound(&self, generation: u64, line: &str) -> Result<(), String>;
    fn verify_current_board(&self, board: &str, generation: u64) -> Result<(), String>;
    fn clear_tx_queue(&self) {}
}

struct BleBulkGuard<'a> {
    count: Option<&'a AtomicUsize>,
}

impl<'a> BleBulkGuard<'a> {
    fn acquire(count: &'a AtomicUsize, active: bool) -> Self {
        if active {
            count.fetch_add(1, Ordering::AcqRel);
            Self { count: Some(count) }
        } else {
            Self { count: None }
        }
    }
}

impl Drop for BleBulkGuard<'_> {
    fn drop(&mut self) {
        if let Some(count) = self.count {
            count.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

struct PairedWifiObservation {
    pairing: u64,
    started: Instant,
    // Only the authenticated status reader can populate this identity.
    identity: Option<(String, String)>,
}

impl PairedWifiObservation {
    fn is_current(&self, pairing: u64, now: Instant) -> bool {
        // Allow two five-second status intervals before releasing the BLE fallback.
        self.pairing == pairing
            && self.identity.is_some()
            && now.duration_since(self.started) < Duration::from_secs(12)
    }
}

#[derive(Clone)]
pub struct UsbSerialManager {
    ble_backend: Arc<Mutex<Option<Arc<dyn BleLinkBackend>>>>,
    paired_wifi: Arc<Mutex<Option<PairedWifiObservation>>>,
    ble_bulk_active: Arc<AtomicUsize>,
    bubble_renderer: Arc<Mutex<bubble_pixels::RenderBridge>>,
    bubble_worker: Arc<AtomicBool>,
    last_serial_baud: Arc<Mutex<Option<(String, u32)>>>,
    connection: Arc<Mutex<Option<UsbConnection>>>,
    status_snapshot: Arc<Mutex<UsbConnectionStatus>>,
    // Exact-generation validated HELLO retained across a busy writer lock.
    pending_hello: Arc<Mutex<Option<(u64, serde_json::Value)>>>,
    follow_scope: Arc<Mutex<Option<UsbFollowScope>>>,
    desktop_device_id: Arc<Mutex<String>>,
    connect_guard: Arc<Mutex<()>>,
    firmware_reconnect_guard: Arc<Mutex<()>>,
    ota_serial_rebind: Arc<Mutex<OtaSerialRebind>>,
    // Logical physical-frame reservation. Raw-ready may release connection/gate
    // for RX while retaining this lease against interleaved UART writes.
    wire_guard: Arc<Mutex<()>>,
    inbound_owner: Arc<inbound_owner::Owner>,
    capture_rx_revision: Arc<Mutex<u64>>,
    appearance_attempt: Arc<Mutex<Option<Arc<appearance_safety::Attempt>>>>,
    #[cfg(test)]
    appearance_journal: Arc<appearance_safety::Journal>,
    asset_transfer_guard: Arc<Mutex<()>>,
    widget_resume: Arc<Mutex<Option<WidgetTransferIntent>>>,
    media_requests_pending: Arc<AtomicUsize>,
    appearance_sync_active: Arc<AtomicBool>,
    appearance_sync_owner: Arc<Mutex<Option<String>>>,
    appearance_sync_cancel_requested: Arc<AtomicBool>,
    serial_body_write_active: Arc<AtomicBool>,
    // Board wedge (deadlock) detector: set by the heartbeat monitor when the
    // board stops answering (writes fail AND RX is silent); all senders fail
    // fast instead of parking threads inside the serial driver.
    closing: Arc<AtomicBool>,
    heartbeat: Arc<Mutex<recovery::Heartbeat>>,
    tx_health: Arc<Mutex<recovery::TxHealth>>,
    sleep_wake: Arc<sleep_wake::State>,
    board_wedged: Arc<AtomicBool>,
    last_rx_activity_ms: Arc<AtomicU64>,
    next_connection_id: Arc<AtomicU64>,
    asset_ack_waiters: Arc<Mutex<Vec<AssetAckWaiter>>>,
    widget_ack_waiters: Arc<Mutex<Vec<WidgetAckWaiter>>>,
    firmware_ack_waiters: Arc<Mutex<Vec<FirmwareAckWaiter>>>,
    firmware_status_waiters: Arc<Mutex<Vec<FirmwareStatusWaiter>>>,
    device_response_waiters: Arc<Mutex<Vec<DeviceResponseWaiter>>>,
    disconnect_listener: Arc<Mutex<Option<Arc<dyn Fn(String) + Send + Sync>>>>,
}
// Physical-send admission, independent of the forwarder's cached profile.
// A queued old agent/session cannot overwrite a newly submitted follow.
struct UsbFollowScope {
    generation: u64,
    board: String,
    agent: String,
    session: Option<String>,
    submitted: bool,
}
impl UsbFollowScope {
    fn allows(&self, topic: &str, payload: &serde_json::Value) -> bool {
        let source = if let Some(source) = topic.strip_prefix("state/") {
            if source == "active" { payload["source"].as_str() } else { Some(source) }
        } else if topic == "session/current" {
            payload["agentId"].as_str()
        } else if topic == "speech/text" {
            payload["source"].as_str().or_else(|| payload["agentId"].as_str())
        } else { return true; };
        if !self.submitted || source.and_then(crate::normalize_agent_id).as_deref() != Some(self.agent.as_str()) {
            return false;
        }
        if topic == "session/current" { return true; }
        if let Some(session) = self.session.as_deref() {
            return payload["sessionId"].as_str() == Some(session);
        }
        true
    }
}

// Text is retained for bounded diagnostics, but lossy decoding must NEVER turn
// corrupted bytes inside a JSON string into an accepted protocol payload.
struct SerialFrame {
    // Only an explicitly prefixed binary line may bypass UTF-8. Never feed
    // binary bytes into JSON, control parsing, diagnostics or text recovery.
    binary: Option<Vec<u8>>,
    text: String,
    valid_utf8: bool,
    integrity: control_integrity::Observation,
    #[cfg(test)]
    diagnostic_failure: Option<control_integrity_capture::Snapshot>,
}

fn parse_serial_frame(frame: &SerialFrame) -> Option<SerialMessage> {
    if !frame.valid_utf8 || frame.integrity.failure.is_some() { return None; }
    parse_serial_message(&frame.text)
}

fn read_serial_frame<R: BufRead>(
    reader: &mut R,
    buffer: &mut Vec<u8>,
) -> std::io::Result<Option<SerialFrame>> {
    // Keep incomplete frames across I/O timeouts, including during probing.
    // Bound both memory and work per call so noise cannot stall the probe loop.
    const MAX_SERIAL_LINE_BYTES: usize = 256 * 1024;
    const READ_SLICE: Duration = Duration::from_millis(100);
    let started = Instant::now();
    loop {
        let bytes = reader.fill_buf()?;
        if bytes.is_empty() {
            buffer.clear();
            return Ok(None);
        }
        let newline = bytes.iter().position(|byte| *byte == b'\n');
        let count = newline.map_or(bytes.len(), |index| index + 1);
        if buffer.len().saturating_add(count) > MAX_SERIAL_LINE_BYTES {
            buffer.clear();
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "serial frame exceeds size limit",
            ));
        }
        buffer.extend_from_slice(&bytes[..count]);
        reader.consume(count);
        if newline.is_some() {
            break;
        }
        if started.elapsed() >= READ_SLICE {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
    }
    // Test-only evidence observes the complete physical line BEFORE trimming,
    // decoding or clearing it. It cannot supply bytes to the protocol parser.
    #[cfg(test)]
    let diagnostic_failure = control_integrity_capture::capture_candidate(buffer);
    while matches!(buffer.last(), Some(b'\n' | b'\r')) {
        buffer.pop();
    }
    let (body,integrity)=control_integrity::decode(buffer);
    if body.starts_with(ptt::PREFIX) && !integrity.framed {
        let binary = Some(body.to_vec());
        buffer.clear();
        return Ok(Some(SerialFrame { binary, text: String::new(), valid_utf8: false, integrity,
            #[cfg(test)] diagnostic_failure: None,
        }));
    }
    let (text, valid_utf8) = match std::str::from_utf8(body) {
        Ok(text) => (text.to_owned(), true),
        Err(_) => (String::from_utf8_lossy(body).into_owned(), false),
    };
    buffer.clear();
    Ok(Some(SerialFrame { binary: None, text, valid_utf8, integrity,
        #[cfg(test)] diagnostic_failure,
    }))
}

// Existing byte-fragment/timeout tests inspect the diagnostic text too. Real
// readers above/below always keep the original encoding verdict through parse.
#[cfg(test)]
fn read_serial_line_lossy<R: BufRead>(reader: &mut R, buffer: &mut Vec<u8>)
    -> std::io::Result<Option<String>> {
    read_serial_frame(reader, buffer).map(|frame| frame.map(|frame| frame.text))
}

fn log_raw_serial_line(line: &str) {
    #[cfg(test)]
    crate::acoustic_acceptance::observe_rejected_line(line);
    if std::env::var("P4_SERIAL_LOG_RAW").as_deref() != Ok("1") {
        return;
    }
    let line = line.trim_matches('\0').trim();
    if !line.is_empty() {
        eprintln!("[usb_serial/raw] {line}");
    }
}

// Only the firmware's fixed numeric widget timing report may cross the raw
// text boundary. Parse into numbers; never persist the source line or payload.
fn widget_numeric_trace(line: &str) -> Option<serde_json::Value> {
    if line.len() > 4096 { return None; }
    let mut text = line;
    if let Some(color) = text.strip_prefix("\x1b[") {
        let end = color.find('m')?;
        if end == 0 || end > 16 || !color[..end].bytes().all(|b| b.is_ascii_digit() || b == b';') {
            return None;
        }
        text = &color[end + 1..];
        text = text.strip_suffix("\x1b[0m").unwrap_or(text);
    }
    if let Some(log) = text.strip_prefix("I (") {
        let (stamp, body) = log.split_once(") pet-widget-trace: ")?;
        if stamp.is_empty() || stamp.len() > 20 || !stamp.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text = body;
    }
    fn number(text: &str) -> Option<u64> {
        if text.is_empty() || text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    }
    let mut fields = text.strip_prefix("P4 widget trace ")?.split(' ');
    let part = number(fields.next()?.strip_prefix("part=")?)?;
    let (first, last) = match part { 1 => (1, 10), 2 => (11, 20), 3 => (21, 22), _ => return None };
    let mut values = serde_json::Map::new();
    values.insert("part".into(), serde_json::json!(part));
    for name in ["lane", "seq", "kind", "start_us", "end_us", "ok", "bad", "rejected"] {
        let (key, value) = fields.next()?.split_once('=')?;
        if key != name { return None; }
        let value = number(value)?;
        if name == "ok" && value > 1 { return None; }
        values.insert(name.into(), serde_json::json!(value));
    }
    for index in first..=last {
        let (key, value) = fields.next()?.split_once('=')?;
        if key != format!("v{index}") { return None; }
        let mut triple = value.split(',');
        let count = number(triple.next()?)?;
        let sum = number(triple.next()?)?;
        let max = number(triple.next()?)?;
        if triple.next().is_some() || count > u64::from(u32::MAX) { return None; }
        values.insert(key.into(), serde_json::json!([count, sum, max]));
    }
    if fields.next().is_some() { return None; }
    Some(serde_json::Value::Object(values))
}

fn log_rejected_serial_line(line: &str, stats: &mut receive_diagnostics::Rejections,
    phase: &'static str, generation: u64, baud: u32) {
    if let Some(trace) = widget_numeric_trace(line) {
        transfer_log::record("widget", "device_numeric_trace", serde_json::json!({
            "phase": phase, "generation": generation, "baud": baud,
            "authenticated": false, "trace": trace,
        }));
        return;
    }
    if let Some(report) = stats.observe(line) {
        transfer_log::record("connection", "unparsed_line", serde_json::json!({
            "phase":phase,"generation":generation,"baud":baud,"kind":report.kind.label(),
            "occurrences":report.occurrences,"totalLines":report.total_lines,
            "decodedBytes":report.decoded_bytes,"lineBytes":line.len(),"nulChars":report.nul_chars,
            "replacementChars":report.replacement_chars
        }));
        if let Some(hint)=report.fault_hint {
            transfer_log::record("connection","device_fault_hint",serde_json::json!({
                "phase":phase,"generation":generation,"baud":baud,"kind":hint.kind.label(),
                "occurrences":hint.occurrences,"authenticated":false,"resetProven":false
            }));
        }
        if let Some(site)=report.abort_site {
            transfer_log::record("connection","device_abort_site",serde_json::json!({
                "phase":phase,"generation":generation,"baud":baud,"pc":site.pc,"core":site.core,
                "authenticated":false,"resetProven":false,"scope":"native_abort_site_only"
            }));
        }
    }
    // Existing explicit local raw-debug opt-in only; default logs contain none.
    log_raw_serial_line(line);
}

fn log_serial_integrity_failure(observation:control_integrity::Observation,reason:control_integrity::Failure,
    counts:&mut [u64;6],phase:&'static str,generation:u64,baud:u32){
    let count=&mut counts[reason.index()];*count=count.saturating_add(1);
    if count.is_power_of_two(){
        transfer_log::record("connection","control_integrity_rejected",serde_json::json!({
            "phase":phase,"generation":generation,"baud":baud,"kind":reason.label(),"occurrences":*count,
            "expectedBytes":observation.expected,"actualBytes":observation.actual,"framed":observation.framed,
            "byteScope":if observation.expected.is_some(){"body"}else{"physical_line"}
        }));
    }
}

fn validate_expected_board_device_id(expected_board_device_id: &str) -> Result<&str, String> {
    let expected_board_device_id = expected_board_device_id.trim();
    if expected_board_device_id.is_empty() {
        return Err("expectedBoardDeviceId is required".to_string());
    }
    Ok(expected_board_device_id)
}

// Scoped to this test thread. Release and ordinary tests retain the production
// retry policy. The capability harness uses this guard around ONE install call.
#[cfg(test)]
pub(crate) mod installer_acceptance {
    use serde::Serialize;
    use std::{cell::RefCell, collections::BTreeMap};
    #[derive(Default, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct Chunk {
        pub attempts: u32,
        pub outcome: &'static str,
    }
    #[derive(Default, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub(crate) struct Receipt {
        pub configured_max_attempts: usize,
        pub chunks: BTreeMap<String, Chunk>,
    }
    impl Receipt {
        pub(crate) fn single_attempts_only(&self) -> bool {
            self.configured_max_attempts == 1 && self.chunks.values().all(|c| c.attempts == 1)
        }
    }
    thread_local! {static STATE:RefCell<Option<Receipt>>=const{RefCell::new(None)};}
    pub(crate) fn limit(default: usize) -> usize {
        STATE.with(|s| if s.borrow().is_some() { 1 } else { default })
    }
    pub(crate) fn attempt(transfer: &str, path: &str, index: u32) {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                let chunk = state
                    .chunks
                    .entry(format!("{transfer}:{path}:{index}"))
                    .or_default();
                chunk.attempts += 1;
                chunk.outcome = "submitted_unknown";
            }
        });
    }
    pub(crate) fn outcome(transfer: &str, path: &str, index: u32, value: &'static str) {
        STATE.with(|s| {
            if let Some(state) = s.borrow_mut().as_mut() {
                if let Some(chunk) = state.chunks.get_mut(&format!("{transfer}:{path}:{index}")) {
                    chunk.outcome = value;
                }
            }
        });
    }
    pub(crate) fn single_attempt<T>(operation: impl FnOnce() -> T) -> (T, Receipt) {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                STATE.with(|s| {
                    s.replace(None);
                });
            }
        }
        STATE.with(|s| {
            assert!(s.borrow().is_none(), "nested installer probe");
            s.replace(Some(Receipt {
                configured_max_attempts: 1,
                chunks: BTreeMap::new(),
            }));
        });
        let reset = Reset;
        let result = operation();
        let receipt = STATE.with(|s| s.take().expect("installer probe missing"));
        drop(reset);
        (result, receipt)
    }
    pub(crate) fn missing_chunk_ack_probe() -> (Result<(u32, u64), String>, Receipt, Vec<String>) {
        use super::*;
        struct Writer {
            pending: Vec<u8>,
            waiters: Arc<Mutex<Vec<WidgetAckWaiter>>>,
            topics: Arc<Mutex<Vec<String>>>,
        }
        impl Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.pending.extend_from_slice(bytes);
                while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
                    let row = self.pending.drain(..=end).collect::<Vec<_>>();
                    let request: serde_json::Value = serde_json::from_slice(&row).unwrap();
                    let topic = request["topic"].as_str().unwrap();
                    self.topics.lock().unwrap().push(topic.into());
                    if topic == "widget/begin" {
                        resolve_widget_ack(
                            &self.waiters,
                            "widget-install-ack",
                            &serde_json::json!({"transferId":request["payload"]["transferId"],"phase":"begin","ok":true}),
                        );
                    } else if topic == "widget/chunk" {
                        // Unknown delivery: the matching waiter is disconnected,
                        // not ACKed. Same production error branch as timeout.
                        self.waiters.lock().unwrap().clear();
                    } else {
                        panic!("unexpected post-unknown mutation {topic}");
                    }
                }
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let manager = UsbSerialManager::new();
        let topics = Arc::new(Mutex::new(Vec::new()));
        *manager.connection.lock().unwrap() = Some(UsbConnection {
            connection_id: 1,
            port_name: "test-only-fake-writer-no-port".into(),
            baud_rate: 115200,
            writer: Box::new(Writer {
                pending: Vec::new(),
                waiters: manager.widget_ack_waiters.clone(),
                topics: topics.clone(),
            }),
            board_device_id: "test-board".into(),
            runtime: "esp-p4".into(),
            device_model: String::new(),
            firmware: String::new(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 7,
            wire_protocol: String::new(),
            capabilities: serde_json::json!({}),
            connected: true,
            cancel_reader: Arc::new(AtomicBool::new(false)),
            capture_active: Arc::new(AtomicBool::new(false)),
        });
manager.activate_memory_test_connection();
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("runtime")).unwrap();
        std::fs::write(
            tmp.path().join("runtime/widget.json"),
            br#"{"schema_version":1,"states":["ready"],"initial_state":"ready","dashboard":{}}"#,
        ).unwrap();
        let (result, receipt) = single_attempt(|| {
            manager.install_widget_clawpkg_on_board(
                "test-board",
                "test-fixture",
                tmp.path(),
                &std::collections::HashMap::new(),
                |_, _, _| {},
            )
        });
        let sent = topics.lock().unwrap().clone();
        (result, receipt, sent)
    }
}


#[cfg(test)]
pub(crate) fn configure_acceptance_transfer_log(directory: &std::path::Path) {
    transfer_log::configure(directory).expect("configure private acceptance metadata log");
}

impl UsbSerialManager {
    // Memory transports must publish the same dispatch generation as connect().
    // This does not register fake replies or bypass send/retirement checks.
    #[cfg(test)]
    fn activate_memory_test_connection(&self) {
        let (_dispatch, connection) = self.inbound_owner.connection(&self.connection).unwrap();
        let conn = connection.as_ref().expect("memory test connection");
        assert!(conn.connected && conn.connection_id != 0);
        assert!(!conn.cancel_reader.load(Ordering::Acquire));
        self.inbound_owner.publish(conn.connection_id);
        cache_usb_status(&self.status_snapshot, connection.as_ref());
    }

    pub fn new() -> Self {
        Self {
            ble_backend: Arc::new(Mutex::new(None)),
            paired_wifi: Arc::new(Mutex::new(None)),
            ble_bulk_active: Arc::new(AtomicUsize::new(0)),
            bubble_renderer: Arc::new(Mutex::new(bubble_pixels::RenderBridge::default())),
            bubble_worker: Arc::new(AtomicBool::new(false)),
            last_serial_baud: Arc::new(Mutex::new(None)),
            connection: Arc::new(Mutex::new(None)),
            status_snapshot: Arc::new(Mutex::new(disconnected_usb_status())),
            pending_hello: Arc::new(Mutex::new(None)),
            follow_scope: Arc::new(Mutex::new(None)),
            desktop_device_id: Arc::new(Mutex::new(String::new())),
            connect_guard: Arc::new(Mutex::new(())),
            firmware_reconnect_guard: Arc::new(Mutex::new(())),
            ota_serial_rebind: Arc::new(Mutex::new(OtaSerialRebind::default())),
            wire_guard: Arc::new(Mutex::new(())),
            inbound_owner: Arc::new(inbound_owner::Owner::default()),
            capture_rx_revision: Arc::new(Mutex::new(0)),
            appearance_attempt: Arc::new(Mutex::new(None)),
            #[cfg(test)]
            appearance_journal: Arc::new(appearance_safety::Journal::memory()),
            asset_transfer_guard: Arc::new(Mutex::new(())),
            widget_resume: Arc::new(Mutex::new(None)),
            media_requests_pending: Arc::new(AtomicUsize::new(0)),
            appearance_sync_active: Arc::new(AtomicBool::new(false)),
            appearance_sync_owner: Arc::new(Mutex::new(None)),
            appearance_sync_cancel_requested: Arc::new(AtomicBool::new(false)),
            serial_body_write_active: Arc::new(AtomicBool::new(false)),
            closing: Arc::new(AtomicBool::new(false)),
            heartbeat: Arc::new(Mutex::new(recovery::Heartbeat::default())),
            tx_health: Arc::default(),
            sleep_wake: Arc::default(),
            board_wedged: Arc::new(AtomicBool::new(false)),
            last_rx_activity_ms: Arc::new(AtomicU64::new(0)),
            next_connection_id: Arc::new(AtomicU64::new(0)),
            asset_ack_waiters: Arc::new(Mutex::new(Vec::new())),
            widget_ack_waiters: Arc::new(Mutex::new(Vec::new())),
            firmware_ack_waiters: Arc::new(Mutex::new(Vec::new())),
            firmware_status_waiters: Arc::new(Mutex::new(Vec::new())),
            device_response_waiters: Arc::new(Mutex::new(Vec::new())),
            disconnect_listener: Arc::new(Mutex::new(None)),
        }
    }

    pub(crate) fn set_disconnect_listener(&self, listener: Arc<dyn Fn(String) + Send + Sync>) {
        if let Ok(mut slot) = self.disconnect_listener.lock() {
            *slot = Some(listener);
        }
    }

    pub(crate) fn is_capture_active(&self) -> bool {
        self.connection
            .lock()
            .ok()
            .and_then(|conn| conn.as_ref().map(|c| c.capture_active.load(Ordering::Acquire)))
            .unwrap_or(false)
    }

    fn clear_inflight_waiters(&self) {
        if let Ok(mut waiters) = self.asset_ack_waiters.lock() { waiters.clear(); }
        if let Ok(mut waiters) = self.widget_ack_waiters.lock() { waiters.clear(); }
        if let Ok(mut waiters) = self.firmware_ack_waiters.lock() { waiters.clear(); }
        if let Ok(mut waiters) = self.firmware_status_waiters.lock() { waiters.clear(); }
        if let Ok(mut waiters) = self.device_response_waiters.lock() { waiters.clear(); }
    }

    // Caller owns connection; enqueue never holds pending_hello while acquiring
    // connection. Never block the RX reader behind a bulk writer.
    fn refresh_pending_hello(&self, c: &mut UsbConnection) -> Option<serde_json::Value> {
        if self.sleep_wake.has_notice(c.connection_id) {
            c.connected = false;
            return None;
        }
        let mut pending = self.pending_hello.lock().ok()?;
        let (generation, payload) = pending.as_ref()?;
        if *generation != c.connection_id || !self.inbound_owner.is_current(*generation) {
            if !self.inbound_owner.is_current(*generation) { *pending = None; }
            return None;
        }
        let payload = payload.clone();
        *pending = None;
        drop(pending);
        let next_board = first_json_string(&payload, &["boardDeviceId", "localDeviceId", "deviceId"]);
        let old_boot = c.capabilities["debugBootId"].as_str().unwrap_or("");
        let next_boot = payload["capabilities"]["debugBootId"].as_str().unwrap_or("");
        if (!next_board.is_empty() && next_board != c.board_device_id)
            || (!old_boot.is_empty() && old_boot != next_boot) {
            // A reboot is a new probe/connection generation, never a refresh of
            // an old mutation owner. No pending journal is cleared or replayed.
            self.inbound_owner.retire(c.connection_id);
            c.cancel_reader.store(true, Ordering::Release);
            c.connected = false;
            c.capabilities = serde_json::Value::Null;
            cache_usb_status(&self.status_snapshot, Some(c));
            return None;
        }
        apply_hello_payload_to_connection(c, &payload);
        cache_usb_status(&self.status_snapshot, Some(c));
        Some(payload)
    }

    pub fn set_desktop_device_id(&self, id: &str) {
        if let Ok(mut did) = self.desktop_device_id.lock() {
            *did = id.to_string();
        }
    }

    pub(crate) fn claim_appearance_sync(&self, request: Option<String>) -> Result<AppearanceSyncLease, String> {
        self.begin_owned_appearance_sync(request)?;
        Ok(AppearanceSyncLease(self.clone()))
    }

    pub fn begin_appearance_sync(&self) -> Result<(), String> {
        self.begin_owned_appearance_sync(None)
    }

    pub fn begin_owned_appearance_sync(&self, request: Option<String>) -> Result<(), String> {
        if request.as_ref().is_some_and(|id| uuid::Uuid::parse_str(id).is_err()) {
            return Err("形象传输请求标识无效".into());
        }
        let mut owner = self.appearance_sync_owner.lock().map_err(|_| "形象传输状态不可用")?;
        self.appearance_sync_active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| "已有形象素材正在传输，请等待完成或先中断当前传输".to_string())?;
        self.appearance_sync_cancel_requested
            .store(false, Ordering::SeqCst);
        *owner = request;
        Ok(())
    }

    #[cfg(test)]
    pub fn cancel_appearance_sync(&self) -> bool {
        self.cancel_owned_appearance_sync(None)
    }

    pub fn cancel_owned_appearance_sync(&self, request: Option<&str>) -> bool {
        let Ok(owner) = self.appearance_sync_owner.lock() else { return false };
        if !self.appearance_sync_active.load(Ordering::SeqCst) || owner.as_deref() != request {
            return false;
        }
        self.appearance_sync_cancel_requested
            .store(true, Ordering::SeqCst);
        true
    }

    pub fn finish_appearance_sync(&self) {
        let mut owner = self.appearance_sync_owner.lock().unwrap_or_else(|e| e.into_inner());
        *owner = None;
        self.appearance_sync_active.store(false, Ordering::SeqCst);
        self.appearance_sync_cancel_requested
            .store(false, Ordering::SeqCst);
    }

    pub(crate) fn ensure_appearance_sync_not_cancelled(
        &self,
        transfer_id: Option<&str>,
    ) -> Result<(), String> {
        if !self.appearance_sync_cancel_requested.load(Ordering::SeqCst) {
            return Ok(());
        }
        let _ = transfer_id;
        Err(APPEARANCE_SYNC_CANCELLED_ERROR.to_string())
    }

    /// Scan for CDC-ACM USB serial devices
    pub fn scan_devices(&self) -> Vec<UsbDeviceInfo> {
        self.try_scan_devices().unwrap_or_default()
    }

    pub(crate) fn try_scan_devices(&self) -> serialport::Result<Vec<UsbDeviceInfo>> {
        let mut devices = prioritize_usb_serial_devices(Self::enumerate_serial_devices()?);
        devices.retain(|device| self.sleep_wake.accepts_reconnect(device));
        Ok(devices)
    }

    fn enumerate_serial_devices() -> serialport::Result<Vec<UsbDeviceInfo>> {
        let ports = serialport::available_ports()?;

        let devices = ports
            .into_iter()
            .filter_map(|port| {
                if let SerialPortType::UsbPort(info) = &port.port_type {
                    // Match CDC-ACM / USB gadget and common USB-UART serial devices:
                    // - macOS CDC: port name contains "usbmodem"
                    // - macOS USB-UART: port name contains "usbserial" / "SLAB_USBtoUART"
                    // - Linux: port name contains "ttyACM" / "ttyUSB"
                    // - VID 0x1d6b = Linux Foundation (configfs gadget)
                    // - VID 0x0525 = Netchip/PLX (g_serial default)
                    let port_name = &port.port_name;
                    if is_supported_usb_serial_port(port_name, info.vid) {
                        return Some(UsbDeviceInfo {
                            port_name: port.port_name.clone(),
                            vid: info.vid,
                            pid: info.pid,
                            serial_number: info.serial_number.clone().unwrap_or_default(),
                            manufacturer: info.manufacturer.clone().unwrap_or_default(),
                            product: info.product.clone().unwrap_or_default(),
                        });
                    }
                }
                None
            })
            .collect();
        Ok(devices)
    }

    /// Connect to a USB serial device
    pub fn connect<F>(&self, port_name: &str, on_message: F) -> Result<(), String>
    where
        F: Fn(String, serde_json::Value) + Send + 'static,
    {
        self.connect_with_probe_timeout(port_name, SERIAL_PROBE_TIMEOUT, on_message)
    }

    pub(crate) fn try_firmware_connection_guard(&self) -> Result<std::sync::MutexGuard<'_, ()>, String> {
        self.firmware_reconnect_guard.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => "固件升级进行中，请等待设备完成验证".to_owned(),
            std::sync::TryLockError::Poisoned(error) => error.to_string(),
        })
    }

    pub(crate) fn connect_for_ota<F>(
        &self, port_name: &str, deadline: Instant, on_message: F,
    ) -> Result<(), String>
    where
        F: Fn(String, serde_json::Value) + Send + 'static,
    {
        self.connect_with_reset_option(port_name, SERIAL_PROBE_TIMEOUT, None, None, Some(deadline), on_message)
    }

    pub(crate) fn connect_for_auto<F>(&self, candidate: &UsbDeviceInfo, on_message: F) -> Result<bool, String>
    where
        F: Fn(String, serde_json::Value) + Send + 'static,
    {
        // The OTA transaction owns reconnect through validation. An independent
        // probe can reopen a bridge and reset a still-pending image.
        let _guard = match self.firmware_reconnect_guard.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::WouldBlock) => return Ok(false),
            Err(error) => return Err(error.to_string()),
        };
        if self.sleeping_device().is_some() || !self.sleep_wake.accepts_reconnect(candidate) {
            return Ok(false);
        }
        let port_name = candidate.port_name.as_str();
        eprintln!("[usb-auto] probing {port_name}");
        match self.connect_with_reset_option(port_name, SERIAL_AUTO_PROBE_TIMEOUT, None, Some(candidate), None, on_message) {
            Err(reason) if matches!(reason.as_str(), "usb_auto_connection_already_active" | "usb_auto_candidate_changed") => Ok(false),
            result => result.map(|()| true),
        }
    }

    fn connect_with_probe_timeout<F>(
        &self,
        port_name: &str,
        probe_timeout: Duration,
        on_message: F,
    ) -> Result<(), String>
    where
        F: Fn(String, serde_json::Value) + Send + 'static,
    {
        self.connect_with_reset_option(port_name, probe_timeout, None, None, None, on_message)
    }

    pub(crate) fn appearance_serial_reset_required(&self, board: &str) -> Result<bool, String> {
        self.reset_recovery_journal()?.reset_required(board)
    }

    pub(crate) fn recover_appearance_serial<F>(&self, board: &str, on_message: F) -> Result<(), String>
    where
        F: Fn(String, serde_json::Value) + Send + 'static,
    {
        self.connect_with_reset_option("", SERIAL_PROBE_TIMEOUT, Some(board), None, None, on_message)
    }

    fn connect_with_reset_option<F>(
        &self,
        port_name: &str,
        probe_timeout: Duration,
        recovery_board: Option<&str>,
        automatic: Option<&UsbDeviceInfo>,
        deadline: Option<Instant>,
        on_message: F,
    ) -> Result<(), String>
    where
        F: Fn(String, serde_json::Value) + Send + 'static,
    {
        self.ensure_running()?;
        // No bind/probe/open against a possibly raw physical stream, including
        // aliases/newly enumerated ports after process restart. No TTL bypass.
        if recovery_board.is_none() { self.ensure_wire_available(port_name,None)?; }
        if self.sleeping_device().is_some() { return Err(sleep_wake::ASLEEP.into()); }
        // Serialize connect/disconnect operations across background auto-connect,
        // UI polling, and manual setup flow to avoid COM-port races.
        let _guard = self.connect_guard.lock().map_err(|e| e.to_string())?;
        self.ensure_running()?;

        {
            let conn = self.connection.lock().map_err(|e| e.to_string())?;
            if let Some(existing) = conn.as_ref() {
                // A manual connection may have won the guard after the scanner took its snapshot.
                if automatic.is_some() && existing.connected && self.inbound_owner.is_current(existing.connection_id) {
                    return Err("usb_auto_connection_already_active".into());
                }
                if recovery_board.is_some() && existing.connected
                    && self.inbound_owner.is_current(existing.connection_id) {
                    return Err("appearance_recovery_busy".into());
                }
                if existing.connected && existing.port_name.eq_ignore_ascii_case(port_name)
                    && self.inbound_owner.is_current(existing.connection_id) {
                    return Ok(());
                }
            }
        }

        // The scanner may reach this point before the cancelled reader exits.
        // Finish a failed generation before publishing a new set of waiters.
        self.finish_failed_reader(None);
        let probe_wire=self.wire_guard.lock().map_err(|_|"USB wire owner unavailable")?;
        // A stale manual selection may now refer to an unrelated adapter.
        // Refuse it before retiring an existing connection or opening any fd.
        let enumerated = Self::enumerate_serial_devices().unwrap_or_default();
        if excluded_serial_target(&enumerated, port_name) {
            return Err("usb_unrelated_serial_device".into());
        }
        let devices = prioritize_usb_serial_devices(enumerated);
        let recovery = recovery_board.map(|board| {
            self.reset_recovery_journal()?.raw_recovery_target(board, &devices)
        }).transpose()?;
        let port_name = recovery.as_ref().map_or(port_name, |(_, port)| port.as_str());
        let detected_device = devices.into_iter()
            .find(|device| device.port_name.eq_ignore_ascii_case(port_name));
        if recovery.is_none() { self.ensure_probe_candidate(port_name, detected_device.as_ref())?; }
        // The port may have disappeared or changed owners between the scanner
        // snapshot and acquiring the connection/wire locks. Do not probe a
        // stale name or discard the current writer in that case.
        if automatic.is_some_and(|old| !old.matches_scan(detected_device.as_ref())) {
            return Err("usb_auto_candidate_changed".into());
        }
        self.ensure_running()?;
        {
            let (_dispatch,mut conn) = self.inbound_owner.connection(&self.connection)?;
            // The last sleep frame may have arrived during enumeration. Keep
            // the exact open bridge alive until a wake or physical disconnect.
            if self.sleeping_device().is_some() { return Err(sleep_wake::ASLEEP.into()); }
            if let Some(existing) = conn.as_mut() {
                if !existing.connected && existing.cancel_reader.load(Ordering::Acquire) {
                    // Failed during enumeration. Let its reader own cleanup
                    // instead of issuing a callback while holding the wire.
                    return Err("USB connection retired during scan".into());
                }
                existing.cancel_reader.store(true, Ordering::SeqCst);
                self.inbound_owner.retire(existing.connection_id);
            }
            *conn = None;
            cache_usb_status(&self.status_snapshot, None);
        }

        let probe_key = detected_device
            .as_ref()
            .map(|device| {
                format!(
                    "{}|{:04x}|{:04x}|{}",
                    device.port_name, device.vid, device.pid, device.serial_number
                )
            })
            .unwrap_or_else(|| port_name.to_string());
        let p4_bridge = detected_device
            .as_ref()
            .is_some_and(usb_serial_device_may_need_p4_boot_window);
        let mut baud_candidates = serial_baud_candidates_for_device(detected_device.as_ref());
        if let Ok(cached) = self.last_serial_baud.lock() {
            if let Some((key, baud)) = cached.as_ref().filter(|(key, _)| key == &probe_key) {
                let _ = key;
                baud_candidates.retain(|candidate| candidate != baud);
                baud_candidates.insert(0, *baud);
            }
        }
        let desktop_id = self
            .desktop_device_id
            .lock()
            .map(|value| value.clone())
            .unwrap_or_default();
        let probe = match &recovery {
            Some((target, _)) => appearance_reset::probe_after_reset(port_name, target, &desktop_id),
            None => probe_serial_port(port_name, &baud_candidates, &desktop_id, probe_timeout, p4_bridge, deadline, &self.closing),
        };
        let probed = match probe {
                Ok(probed) => probed,
                Err(error) => {
                    transfer_log::record(
                        "connection",
                        "failed",
                        serde_json::json!({"port": port_name, "error": error}),
                    );
                    return Err(error);
                }
            };
        if let Some((target, _)) = &recovery {
            self.reset_recovery_journal()?.release_raw_after_reset(target)?;
        }
        if let Ok(mut cached) = self.last_serial_baud.lock() {
            *cached = Some((probe_key, probed.baud));
        }
        transfer_log::record(
            "connection",
            "verified",
            serde_json::json!({
                "port": port_name, "baud": probed.baud,
                "firmware": first_json_string(&probed.hello.payload, &["fw", "firmware", "version"]),
            }),
        );
        eprintln!(
            "[usb_serial] verified {} at {} baud as runtime={} board={} firmware={}",
            port_name,
            probed.baud,
            runtime_from_hello_payload(&probed.hello.payload),
            first_json_string(
                &probed.hello.payload,
                &["boardDeviceId", "localDeviceId", "deviceId"]
            ),
            first_json_string(&probed.hello.payload, &["fw", "firmware", "version"])
        );

        let connection_id = self.next_connection_id.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel_reader = Arc::new(AtomicBool::new(false));
        let capture_active = Arc::new(AtomicBool::new(false));

        let writer = self.sleep_wake.attach(probed.writer, detected_device.as_ref());
        let mut connection = UsbConnection {
            connection_id,
            port_name: port_name.to_string(),
            baud_rate: probed.baud,
            writer,
            board_device_id: String::new(),
            runtime: String::new(),
            device_model: String::new(),
            firmware: String::new(),
            build_id: String::new(),
            git_sha: String::new(),
            build_dirty: false,
            protocol_schema: 0,
            wire_protocol: String::new(),
            capabilities: serde_json::Value::Null,
            connected: true,
            cancel_reader: Arc::clone(&cancel_reader),
            capture_active: Arc::clone(&capture_active),
        };
        apply_hello_payload_to_connection(&mut connection, &probed.hello.payload);
        let initial_hello = probed.hello.clone();
        let negotiated_control_integrity=control_integrity::required_from_hello(&initial_hello.payload);
        let negotiated_control_nonce=control_integrity::confirmed_nonce(&initial_hello.payload).map(str::to_owned);
        let reader_baud = probed.baud;
        let mut rx_monitor = None;
        let observing_ptt = std::cell::Cell::new(false);
        let reader_port: Box<dyn BufRead + Send> = if use_physical_rx_worker(
            &connection.runtime, reader_baud, p4_bridge, port_name,
        ) {
            // Protocol callbacks and paced writes can stall dispatch long enough
            // to overflow a CH343 tty. Only this worker reads the physical port.
            let buffer = receive_buffer::ReceiveBuffer::start(probed.reader, cancel_reader.clone())
                .map_err(|e| format!("USB 接收缓冲启动失败: {e}"))?;
            rx_monitor = Some(buffer.monitor());
            Box::new(BufReader::new(buffer))
        } else {
            Box::new(probed.reader)
        };

        let shared_on_message = Arc::new(Mutex::new(on_message));
        {
            let (_dispatch,mut conn) = self.inbound_owner.connection(&self.connection)?;
            self.ensure_running()?;
            *conn = Some(connection);
            self.inbound_owner.publish(connection_id);
            self.last_rx_activity_ms.store(crate::current_timestamp_ms(), Ordering::Release);
            self.clear_board_wedged();
            cache_usb_status(&self.status_snapshot, conn.as_ref());
            drop(conn);
            drop(probe_wire);
            self.retire_ble_data();
            // No connection/waiter/physical-wire mutex is held during callback.
            if let Ok(callback) = shared_on_message.lock() {
                callback(initial_hello.topic, initial_hello.payload);
            }
        }

        // The generic reader is also exercised with memory transports; no alternate parser.
        let reader_owner=self.clone();
        let reader_emit = {
            let shared = Arc::clone(&shared_on_message);
            move |topic: String, payload: serde_json::Value| {
                if let Some(monitor) = &rx_monitor {
                    if topic == "audio/begin" {
                        observing_ptt.set(payload["voiceFeedbackToken"].as_u64().is_some_and(|n| n > 0)
                            && payload["captureOwner"] == "" && payload["conversation"] == false);
                        if observing_ptt.get() { monitor.take(); }
                    } else if observing_ptt.get() && matches!(topic.as_str(), "audio/end" | "audio/error") {
                        observing_ptt.set(false);
                        let stats = monitor.take();
                        crate::realtime_chat_log::record("", "usb_audio_rx", serde_json::json!({
                            "stage":"usb_audio_rx", "rxReads":stats.reads, "rxBytes":stats.bytes,
                            "largestRead":stats.largest, "peakQueued":stats.peak,
                        }));
                    }
                }
                if let Ok(callback) = shared.lock() {
                    callback(topic, payload);
                }
            }
        };
        let voice_shortcut_emit: Arc<dyn Fn(String, serde_json::Value) + Send + Sync> = {
            let shared = Arc::clone(&shared_on_message);
            Arc::new(move |topic: String, payload: serde_json::Value| {
                if let Ok(callback) = shared.lock() {
                    callback(topic, payload);
                }
            })
        };
        thread::spawn(move || reader_owner.read_connected_with_voice_shortcut_worker(
            reader_port,
            connection_id,
            reader_baud,
            cancel_reader,
            capture_active,
            negotiated_control_integrity,
            negotiated_control_nonce,
            reader_emit,
            Some(voice_shortcut_emit),
            crate::hotkeys::send_voice_preset,
        ));

        Ok(())
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn read_connected<R:BufRead,F:Fn(String,serde_json::Value)>(&self,reader:R,connection_id:u64,reader_baud:u32,
        cancel_reader:Arc<AtomicBool>,capture_active:Arc<AtomicBool>,negotiated_control_integrity:bool,
        negotiated_control_nonce:Option<String>,on_message:F) {
        self.read_connected_with_voice_shortcut_worker(
            reader,
            connection_id,
            reader_baud,
            cancel_reader,
            capture_active,
            negotiated_control_integrity,
            negotiated_control_nonce,
            on_message,
            None,
            crate::hotkeys::send_voice_preset,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn read_connected_with_voice_shortcut_worker<R:BufRead,F:Fn(String,serde_json::Value)>(
        &self,
        mut reader:R,
        mut connection_id:u64,
        reader_baud:u32,
        cancel_reader:Arc<AtomicBool>,
        mut capture_active:Arc<AtomicBool>,
        negotiated_control_integrity:bool,
        mut negotiated_control_nonce:Option<String>,
        on_message:F,
        voice_shortcut_emit: Option<Arc<dyn Fn(String, serde_json::Value) + Send + Sync>>,
        send_voice_preset: fn(&str) -> Result<(), String>,
    ) {
        let conn_ref=&self.connection;
        let inbound_owner=&self.inbound_owner;
        let status_snapshot=&self.status_snapshot;
        let desktop_id_ref=&self.desktop_device_id;
        let asset_ack_waiters=&self.asset_ack_waiters;
        let widget_ack_waiters=&self.widget_ack_waiters;
        let firmware_ack_waiters=&self.firmware_ack_waiters;
        let firmware_status_waiters=&self.firmware_status_waiters;
        let device_response_waiters=&self.device_response_waiters;
        let serial_body_write_active=&self.serial_body_write_active;
        let bubble_ref=&self.bubble_renderer;
            let mut relay = component_relay::Relay::default();
            let mut rejections = receive_diagnostics::Rejections::default();
            let mut integrity_rejections=[0u64;6];
            // Sticky for this exact connection generation; later unframed
            // HELLO/state can never downgrade it before resolving any waiter.
            let mut require_control_integrity=negotiated_control_integrity;
            let mut line_buffer = Vec::with_capacity(32 * 1024);
            let mut read_failure=None;
            let mut last_hello_ack = None;
            let mut ota_hello: Option<PendingOtaHello> = None;
            let mut voice_shortcut_cursor = None;
            let mut ptt = ptt_link::Link::default();
            // Both the binary receiver and legacy JSON path attach trusted
            // scope before this callback. Only an admitted Begin may preempt
            // component startup or reach the Agent microphone relay.
            let home = std::cell::RefCell::new(ptt_home::Gate::default());
            let publish = |topic: String, payload: serde_json::Value| {
                if topic == "audio/begin" {
                    let scope = &payload["_nativeUsbScope"];
                    if let (Some(board), Some(id)) = (scope["boardDeviceId"].as_str(),
                        scope["connectionId"].as_str().and_then(|v| v.parse::<u64>().ok())) {
                        crate::program_autostart::native::preempt_rx(board, id);
                    }
                }
                on_message(topic, payload);
            };
            let on_message = |topic, payload| home.borrow_mut().dispatch(topic, payload, Instant::now(), &publish);
            loop {
                if self.is_shutting_down() || cancel_reader.load(Ordering::SeqCst) {
                    break;
                }
                // Retry publication even if the board never sends another
                // HELLO. This is metadata only; never resend a business frame.
                {
                    let Ok(_lease) = inbound_owner.enter(&cancel_reader, connection_id) else { break; };
                    // Poll on every read cycle, including OS read timeouts. A
                    // dropped final frame otherwise leaves the microphone UI armed.
                    if ptt.active() && ota_hello.is_none() {
                        ptt.poll(self, connection_id, &capture_active, &on_message);
                    }
                    if let Some(pending) = ota_hello.as_mut() {
                        if !self.ota_rebind_allowed(connection_id) { break; }
                        if Instant::now() >= pending.next_bind {
                            if let (Ok(_wire), Ok(mut conn)) = (self.wire_guard.try_lock(), conn_ref.try_lock()) {
                                let Some(c) = conn.as_mut().filter(|c| c.connection_id == connection_id) else { break; };
                                c.connected = false;
                                cache_usb_status(status_snapshot, Some(c));
                                let desktop_id = desktop_id_ref.lock().map(|d| d.clone()).unwrap_or_default();
                                let payload = control_integrity::ack_payload(&desktop_id, Some(&pending.nonce))
                                    .expect("generated OTA handshake nonce");
                                let line = format!("{}\n", serde_json::json!({"topic":"bind","payload":payload}));
                                if self.ensure_wire_available(&c.port_name, Some(&c.board_device_id)).is_err()
                                    || c.writer.write_all(line.as_bytes()).is_err() {
                                    break;
                                }
                                pending.next_bind = Instant::now() + SERIAL_PROBE_HANDSHAKE_RETRY_INTERVAL;
                            }
                        }
                    }
                    let published = conn_ref.try_lock().ok().and_then(|mut conn|
                        conn.as_mut().filter(|c| c.connection_id == connection_id)
                            .filter(|_| ota_hello.is_none())
                            .and_then(|c| self.refresh_pending_hello(c)));
                    if let Some(payload) = published { on_message("hello".into(), payload); }
                }
                if serial_body_write_active.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let frame = match read_serial_frame(&mut reader, &mut line_buffer) {
                    Ok(Some(line)) => line,
                    Ok(None) => { read_failure=Some(("read_eof","end_of_stream",None)); break; },
                    Err(e) if serial_read_recovery_delay(&e).is_some() => {
                        if cancel_reader.load(Ordering::SeqCst) {
                            break;
                        }
                        let delay = serial_read_recovery_delay(&e).unwrap();
                        if !delay.is_zero() { thread::sleep(delay); }
                        continue;
                    }
                    Err(e) => {
                        read_failure=Some(("read_error",live_audio_pacing::io_kind(&e),e.raw_os_error()));
                        eprintln!("[usb_serial] read error: {} (kind={:?})", e, e.kind());
                        break;
                    }
                };

                let _dispatch = match inbound_owner.enter(&cancel_reader,connection_id) {
                    Ok(guard)=>guard,Err(_)=>break,
                };
                // A sleeping processor cannot emit another frame. A timer
                // wake or unexpected RX must re-probe before any business I/O.
                if self.sleep_wake.has_notice(connection_id)
                    && (frame.binary.is_some() || !frame.text.trim().is_empty()) {
                    self.sleep_wake.prefer_after_rx(connection_id);
                    break;
                }
                if let Some(bytes) = &frame.binary {
                    if ptt.active() && ota_hello.is_none() {
                        ptt.binary(self, connection_id, &capture_active, &on_message, bytes);
                    }
                    continue;
                }
                let line = &frame.text;
                if line.trim().is_empty() {
                    continue;
                }

                let mut msg = match parse_serial_frame(&frame) {
                    Some(message) => message,
                    None => {
                        #[cfg(test)]
                        if let Some(snapshot) = &frame.diagnostic_failure {
                            let outcome = control_integrity_capture::save(snapshot, connection_id, reader_baud);
                            transfer_log::record("connection", "diagnostic_failed_frame_capture",
                                serde_json::json!({"outcome":outcome,"generation":connection_id,
                                    "mode":"diagnostics-structure-v1","originalPayloadRetained":false}));
                        }
                        if let Some(reason)=frame.integrity.failure.or_else(||(frame.integrity.framed&&!frame.valid_utf8).then_some(control_integrity::Failure::Utf8)) {
                            log_serial_integrity_failure(frame.integrity,reason,&mut integrity_rejections,"connected",connection_id,reader_baud);
                        }
                        log_rejected_serial_line(&line, &mut rejections, "connected", connection_id, reader_baud);
                        continue;
                    }
                };

                if let Some(pending) = ota_hello.as_ref() {
                    // No old-generation messages may reach callbacks or waiters during rebind.
                    if !pending.confirms(&msg, frame.integrity.framed) || validate_hello_message(&mut msg).is_err() {
                        continue;
                    }
                    let Ok(mut conn) = conn_ref.try_lock() else { continue; };
                    let Some(c) = conn.as_mut().filter(|c| c.connection_id == connection_id) else { break; };
                    let Ok(mut ota) = self.ota_serial_rebind.lock() else { break; };
                    if ota.original_generation != connection_id || ota.rebound_generation != 0 { break; }

                    // Preserve the OS handle, but publish a fresh logical owner.
                    // Old request scopes and cached HELLO cannot cross a boot boundary.
                    let new_generation = self.next_connection_id.fetch_add(1, Ordering::SeqCst) + 1;
                    if let Ok(mut old) = self.pending_hello.lock() { *old = None; }
                    if let Ok(mut bridge) = self.bubble_renderer.lock() { bridge.clear_peer(); }
                    c.connection_id = new_generation;
                    relay = component_relay::Relay::default();
                    ptt = ptt_link::Link::default();
                    capture_active = Arc::new(AtomicBool::new(false));
                    c.capture_active = capture_active.clone();
                    apply_hello_payload_to_connection(c, &msg.payload);
                    c.connected = true;
                    connection_id = new_generation;
                    negotiated_control_nonce = Some(pending.nonce.clone());
                    require_control_integrity = true;
                    last_hello_ack = Some(Instant::now());
                    inbound_owner.publish(new_generation);
                    cache_usb_status(status_snapshot, Some(c));
                    ota.rebound_generation = new_generation;
                    ota.binding = false;
                    drop(ota);
                    drop(conn);
                    ota_hello = None;
                    transfer_log::record("firmware", "validation_same_port_rebound",
                        serde_json::json!({"generation": new_generation}));
                    on_message(msg.topic, msg.payload);
                    continue;
                }

                if msg.topic=="hello" {
                    let claims=control_integrity::required_from_hello(&msg.payload);
                    let nonce_matches=match negotiated_control_nonce.as_deref(){
                        Some(nonce)=>control_integrity::hello_matches_probe(&msg.payload,frame.integrity.framed,nonce)
                            &&control_integrity::confirmed_nonce(&msg.payload)==Some(nonce),
                        None=>msg.payload.get("capabilities").and_then(|v|v.get("serialControlOffer")).is_none(),
                    };
                    if !nonce_matches || claims!=frame.integrity.framed || (require_control_integrity&&!claims){
                        log_serial_integrity_failure(frame.integrity,control_integrity::Failure::Negotiation,&mut integrity_rejections,"connected",connection_id,reader_baud);
                        // An older firmware may have connected without a nonce.
                        // During OTA, a fresh offer from the same board can
                        // still establish framing, with a new nonce and boot ID.
                        if self.ota_rebind_allowed(connection_id)
                            && inbound_owner::is_framing_offer(&msg.payload, frame.integrity.framed) {
                            if let Some(pending) = status_snapshot.lock().ok()
                                .and_then(|old| PendingOtaHello::from_offer(&msg.payload, &old)) {
                                // Publish the offer under the reader's dispatch lease, even
                                // when the first bind write has to wait for the wire lock.
                                let Ok(mut ota) = self.ota_serial_rebind.lock() else { break; };
                                if ota.original_generation != connection_id || ota.rebound_generation != 0 { break; }
                                ota.binding = true;
                                ota_hello = Some(pending);
                                continue;
                            }
                        }
                        if inbound_owner::requires_reprobe(&msg.payload, frame.integrity.framed, negotiated_control_nonce.as_deref()) {
                            // Never accept this HELLO as identity/ACK or downgrade.
                            // Retire only this generation and let the connection owner
                            // open a fresh probe nonce; do not replay business requests.
                            inbound_owner.retire(connection_id);
                            cancel_reader.store(true,Ordering::Release);
                            if let Ok(mut conn)=conn_ref.try_lock() {
                                if let Some(c)=conn.as_mut().filter(|c|c.connection_id==connection_id) {
                                    c.connected=false;cache_usb_status(&status_snapshot,Some(c));
                                }
                            }
                            break;
                        }
                        continue;
                    }
                    require_control_integrity|=claims;
                }
                if !control_integrity::permitted(frame.integrity,require_control_integrity,&msg.topic){
                    log_serial_integrity_failure(frame.integrity,control_integrity::Failure::Missing,&mut integrity_rejections,"connected",connection_id,reader_baud);
                    continue;
                }
                self.last_rx_activity_ms.store(crate::current_timestamp_ms(), Ordering::Release);
                self.clear_board_wedged();
                if msg.topic == "system/sleeping" {
                    if frame.integrity.framed && require_control_integrity && ota_hello.is_none()
                        && self.record_sleep(connection_id, negotiated_control_nonce.as_deref(), &msg.payload) {
                        on_message(msg.topic, serde_json::Value::Null);
                    }
                    continue;
                }
                if frame.integrity.framed && msg.topic == "protocol/ack" {
                    if let Ok(mut heartbeat) = self.heartbeat.lock() {
                        heartbeat.observe_ack(connection_id, &msg.payload);
                    }
                }

                if ptt.owns(&msg) {
                    if ota_hello.is_none() {
                        ptt.observe(self, connection_id, &capture_active, &on_message, msg,
                            frame.integrity.framed, negotiated_control_nonce.as_deref());
                    }
                    continue;
                }
                if msg.topic == "component/net" {
                    if let Some(nonce) = negotiated_control_nonce.as_deref().filter(|_| frame.integrity.framed) {
                        let board = status_snapshot.lock().ok().filter(|s| s.connected &&
                            s.connection_id == connection_id.to_string()).map(|s| s.board_device_id.clone());
                        if let Some(board) = board {
                            relay.receive(self, board, connection_id, cancel_reader.clone(), nonce, &msg.payload);
                        }
                    }
                    continue;
                }
                resolve_asset_ack(&asset_ack_waiters, &msg.topic, &msg.payload);
                // A released key can report inactive before the last missing PCM
                // has been replayed. Keep the wire reserved until verification.
                if msg.topic != "audio/status" || !ptt.active() {
                    observe_serial_capture(&self.capture_rx_revision, &capture_active, &msg.topic, &msg.payload);
                }
                if msg.topic=="media/event"&&matches!(msg.payload["operation"].as_str(),Some("play"|"resume"|"select"|"stop")){
                    let board=status_snapshot.try_lock().ok().map(|s|s.board_device_id.clone()).unwrap_or_default();
                    crate::program_autostart::native::preempt_rx(&board,connection_id);
                }
                resolve_widget_ack(&widget_ack_waiters, &msg.topic, &msg.payload);
                resolve_firmware_ack(&firmware_ack_waiters, &msg.topic, &msg.payload);
                resolve_firmware_status(&firmware_status_waiters, &msg.topic, &msg.payload);
                resolve_device_response(&device_response_waiters, &msg.topic, &msg.payload);
                // Per-input receipts are private to the scoped waiter. Keep them
                // off the application-wide USB event stream.
                if msg.topic == desktop_input::REPLY || desktop_input::view_message(&msg.topic, &msg.payload) { continue; }

                // Handle hello -> retain validated identity and send ack. Never block the
                // reader behind an in-flight bulk write: send_inner holds this
                // mutex while flushing, and the board cannot finish consuming
                // that write if its TX path is back-pressured by an unread
                // hello/asset ACK. Pending publication survives this frame.
                if msg.topic == "hello" {
                    if let Err(error) = validate_hello_message(&mut msg) {
                        eprintln!("[usb_serial] ignored invalid hello: {error}");
                        continue;
                    }
                    let scope_changed = status_snapshot.lock().map(|old| {
                        let board = first_json_string(&msg.payload, &["boardDeviceId", "localDeviceId", "deviceId"]);
                        let boot = msg.payload["capabilities"]["debugBootId"].as_str().unwrap_or("");
                        old.connection_id == connection_id.to_string()
                            && ((!board.is_empty() && old.board_device_id != board)
                                || (!old.boot_id.is_empty() && old.boot_id != boot))
                    }).unwrap_or(true);
                    if scope_changed {
                        // Retire before resolving any later buffered ACK, even
                        // if a writer currently owns the connection mutex.
                        inbound_owner.retire(connection_id);
                        cancel_reader.store(true, Ordering::Release);
                        if let Ok(mut cached) = status_snapshot.lock() { *cached = disconnected_usb_status(); }
                        break;
                    }
                    if let Ok(mut pending) = self.pending_hello.lock() {
                        *pending = Some((connection_id, msg.payload.clone()));
                    } else { continue; }
                    let desktop_id = desktop_id_ref.lock().map(|d| d.clone()).unwrap_or_default();
                    let Some(ack_payload)=control_integrity::ack_payload(&desktop_id,negotiated_control_nonce.as_deref()) else { continue; };
                    let ack = format!("{}\n", serde_json::json!({"topic":"ack", "payload":ack_payload}));
                    let mut published = false;
                    if let Ok(mut conn) = conn_ref.try_lock() {
                        if let Some(ref mut c) = *conn {
                            if c.connection_id == connection_id {
                                published = self.refresh_pending_hello(c).is_some();
                                if !c.connected { break; }
                                if let Ok(status)=status_snapshot.try_lock(){crate::program_autostart::native::connected_status(&status,connection_id);}
                                let now = Instant::now();
                                if hello_ack_due(last_hello_ack, now, &desktop_id) {
                                    if let Ok(_wire)=self.wire_guard.try_lock(){
                                        if self.ensure_wire_available(&c.port_name,Some(&c.board_device_id)).is_ok()&&c.writer.write_all(ack.as_bytes()).is_ok(){
                                            last_hello_ack=Some(now);
                                            if !capture_active.load(Ordering::Acquire){let _=flush_serial_writer(c.writer.as_mut());}
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // UI must not see a new firmware/HELLO while native still
                    // holds old capabilities. Reader/status will publish later.
                    if !published { continue; }
                }

                if msg.topic=="ui/text-pixels/need" {
                    let delivery=conn_ref.try_lock().ok().and_then(|conn|conn.as_ref().and_then(|c|{
                        if c.connection_id!=connection_id||c.capabilities["bubblePixelsBoot"]!=msg.payload["boot"]{return None;}
                        let mut bridge=bubble_ref.lock().ok()?;
                        Some((bridge.sink(),bridge.need(&msg.payload,connection_id,&c.board_device_id)))
                    }));
                    if let Some((Some(sink),events))=delivery{for event in events{sink(event);}}
                }
                if msg.topic == "wasm/weather_request" {
                    if let Ok(status) = status_snapshot.lock() {
                        if status.connected && status.connection_id == connection_id.to_string()
                            && status.capabilities["widgetWasmHost"] == crate::clawpkg::HACHI_HOST_PROFILE {
                            crate::local_widget_data::weather_requested(crate::lan_agent::widget_data::Route::Usb {
                                board: status.board_device_id.clone(), connection: connection_id });
                        }
                    }
                    continue;
                }
                if msg.topic == "wasm/uv_request" {
                    if status_snapshot.lock().is_ok_and(|status| {
                        status.connected && status.connection_id == connection_id.to_string()
                            && status.capabilities["widgetWasmHost"] == crate::clawpkg::HACHI_HOST_PROFILE
                    }) {
                        crate::wasm_uv::requested(connection_id);
                    }
                    continue;
                }
                if msg.topic.starts_with("audio/") || msg.topic=="protocol/ack"
                    || matches!(msg.topic.as_str(), "input/event" | "input/action" | "media/event") {
                    // Replace any device-provided copy. Only the admitted
                    // reader may attach physical connection provenance.
                    if !self.attach_usb_scope(&mut msg, connection_id) { continue; }
                }
                if msg.topic == "input/event" && msg.payload["action"] == "voice_key_forward" {
                    let profile = status_snapshot.lock().ok().and_then(|status| {
                        admit_voice_shortcut(&status, connection_id, frame.integrity.framed,
                            &msg.payload, &mut voice_shortcut_cursor)
                    });
                    if let Some(profile) = profile {
                        let board_device_id = msg.payload["boardDeviceId"].clone();
                        if let Some(emit) = voice_shortcut_emit.as_ref().map(Arc::clone) {
                            enqueue_voice_shortcut(VoiceShortcutJob {
                                profile: profile.to_owned(),
                                board_device_id,
                                send_preset: Box::new(move |preset| send_voice_preset(preset)),
                                emit: Box::new(move |topic, payload| emit(topic, payload)),
                            });
                        } else {
                            let result = send_voice_preset(profile);
                            on_message(
                                "input/voice-shortcut-result".into(),
                                voice_shortcut_result_payload(board_device_id, result),
                            );
                        }
                    }
                }
                on_message(msg.topic, msg.payload);
            }

            // Reader thread ended -> mark only its own generation disconnected.
            inbound_owner.retire(connection_id);
            if !self.is_shutting_down() { self.sleep_wake.forget(connection_id); }
            #[cfg(test)] lifecycle_safety_tests::pause_before_disconnect();
            // Release the physical reader before waiting on a concurrent
            // re-probe. Never clear the replacement generation's waiters.
            drop(reader);
            let Ok(_connecting) = self.connect_guard.lock() else { return; };
            if self.finish_failed_reader(Some(connection_id)) {
                if let Some((reason,error_kind,os_error))=read_failure {
                    let details=serde_json::json!({"reason":reason,"errorKind":error_kind,"osError":os_error,
                        "generation":connection_id,"ok":false});
                    transfer_log::record("connection","serial_read_ended",details.clone());
                    crate::realtime_chat_log::record("","serial_read_ended",details);
                }
            }
    }

    /// Disconnect from USB serial device
    pub fn disconnect(&self) {
        if let Ok(_guard) = self.connect_guard.lock() {
            let Ok((_dispatch,mut conn)) = self.inbound_owner.connection(&self.connection) else { return; };
            let had_connection = conn.is_some();
            #[cfg(windows)]
            if !had_connection && !self.is_shutting_down() {
                self.sleep_wake.release_parked();
            }
            if let Some(existing) = conn.as_mut() {
                existing.cancel_reader.store(true, Ordering::SeqCst);
                self.inbound_owner.retire(existing.connection_id);
                self.sleep_wake.forget(existing.connection_id);
            }
            *conn = None;
            drop(conn);
            if had_connection {
                self.clear_inflight_waiters();
            }
            if let Ok(mut bridge)=self.bubble_renderer.lock(){bridge.clear_peer();}
            cache_usb_status(&self.status_snapshot, None);
        }
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn set_ble_backend(&self, backend: Arc<dyn BleLinkBackend>) {
        if let Ok(mut slot) = self.ble_backend.lock() {
            *slot = Some(backend);
        }
    }

    fn ble_backend(&self) -> Option<Arc<dyn BleLinkBackend>> {
        self.ble_backend.lock().ok().and_then(|slot| slot.clone())
    }

    pub(crate) fn observe_paired_wifi(&self, pairing: u64, started: Instant, identity: Option<(&str, &str)>) {
        let pairing_now = crate::lan_agent::component_events::pairing_revision();
        if pairing != pairing_now {
            return;
        }
        let Ok(mut state) = self.paired_wifi.lock() else {
            return;
        };
        if state.as_ref().is_some_and(|old| old.started > started) {
            return;
        }
        let now = Instant::now();
        let was_online = state
            .as_ref()
            .is_some_and(|old| old.is_current(pairing, now));
        let updated = PairedWifiObservation {
            pairing,
            started,
            identity: identity.map(|(board, boot)| (board.to_owned(), boot.to_owned())),
        };
        let acquired = !was_online && updated.is_current(pairing, now);
        *state = Some(updated);
        drop(state);
        if acquired && !self.status().connected && self.prefers_wifi() {
            self.retire_ble_data();
        }
    }

    pub(crate) fn paired_wifi_identity(&self) -> Option<(String, String)> {
        let state = self.paired_wifi.lock().ok()?;
        let observation = state.as_ref()?;
        let pairing = crate::lan_agent::component_events::pairing_revision();
        if !observation.is_current(pairing, Instant::now()) {
            return None;
        }
        observation.identity.clone()
    }

    pub(crate) fn prefers_wifi(&self) -> bool {
        let pairing = crate::lan_agent::component_events::pairing_revision();
        self.paired_wifi.lock().is_ok_and(|state| {
            state
                .as_ref()
                .is_some_and(|wifi| wifi.is_current(pairing, Instant::now()))
        })
    }

    fn check_ble_priority(&self) -> Result<(), String> {
        if self.status().connected {
            return Err("USB 已连接，蓝牙链路已让位".into());
        }
        if self.prefers_wifi() {
            return Err("已配对的 Wi-Fi 在线，蓝牙数据链路已让位".into());
        }
        Ok(())
    }

    pub(crate) fn ble_status(&self) -> UsbConnectionStatus {
        if self.status().connected || self.prefers_wifi() {
            return disconnected_usb_status();
        }
        self.ble_backend()
            .map(|backend| backend.status())
            .filter(|s| s.connected && s.transport == "ble")
            .unwrap_or_else(disconnected_usb_status)
    }

    /// Preferred serial-compatible link. Online paired Wi-Fi uses LAN commands
    /// directly and reserves this slot against BLE until it loses reachability.
    pub fn link_status(&self) -> UsbConnectionStatus {
        let usb = self.status();
        if usb.connected {
            return usb;
        }
        let ble = self.ble_status();
        if ble.connected {
            return ble;
        }
        usb
    }

    pub(crate) fn ble_bulk_active(&self) -> bool {
        self.ble_bulk_active.load(Ordering::Acquire) > 0
    }

    pub(crate) fn verify_ble_board(&self, board: &str, generation: u64) -> Result<(), String> {
        self.check_ble_priority()?;
        let backend = self.ble_backend().ok_or("蓝牙未连接")?;
        backend.verify_current_board(board, generation)
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn ble_status_from_hello(
        generation: u64,
        hello: &serde_json::Value,
    ) -> UsbConnectionStatus {
        let board_device_id =
            first_json_string(hello, &["boardDeviceId", "localDeviceId", "deviceId"]);
        let capabilities = hello
            .get("capabilities")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let boot_id = capabilities["debugBootId"]
            .as_str()
            .filter(|s| {
                s.len() == 16
                    && s.bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            })
            .unwrap_or_default()
            .to_owned();
        let connected = crate::ble_transport::is_ble_generation(generation)
            && !board_device_id.is_empty();
        UsbConnectionStatus {
            connected,
            board_wedged: false,
            connection_id: if connected {
                generation.to_string()
            } else {
                String::new()
            },
            boot_id: if connected { boot_id } else { String::new() },
            port_name: if connected {
                "BLE".to_string()
            } else {
                String::new()
            },
            baud_rate: 0,
            board_device_id,
            transport: if connected {
                "ble".to_string()
            } else {
                "mqtt".to_string()
            },
            runtime: runtime_from_hello_payload(hello),
            device_model: first_json_string(hello, &["deviceModel", "model", "boardModel"]),
            firmware: first_json_string(hello, &["fw", "firmware", "firmwareVersion"]),
            build_id: first_json_string(hello, &["buildId"]),
            git_sha: first_json_string(hello, &["gitSha"]),
            build_dirty: hello
                .get("buildDirty")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
            protocol_schema: hello
                .get("protocolSchema")
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0),
            wire_protocol: first_json_string(hello, &["wireProtocol", "protocol"]),
            capabilities: if connected {
                capabilities
            } else {
                serde_json::Value::Null
            },
        }
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn handle_ble_message(
        &self,
        generation: u64,
        topic: &str,
        payload: &serde_json::Value,
    ) -> bool {
        if topic == desktop_input::REPLY || !crate::ble_transport::is_ble_generation(generation) || self.status().connected {
            return false;
        }
        let ble = self.ble_status();
        if !ble.connected || ble.connection_id != generation.to_string() {
            return false;
        }
        self.last_rx_activity_ms
            .store(crate::current_timestamp_ms(), Ordering::Release);
        resolve_asset_ack(&self.asset_ack_waiters, topic, payload);
        resolve_widget_ack(&self.widget_ack_waiters, topic, payload);
        resolve_device_response(&self.device_response_waiters, topic, payload);
        if topic == "wasm/weather_request" {
            if ble.capabilities["widgetWasmHost"] == crate::clawpkg::HACHI_HOST_PROFILE {
                crate::local_widget_data::weather_requested(crate::lan_agent::widget_data::Route::Usb {
                    board: ble.board_device_id.clone(), connection: generation });
            }
            return true;
        }
        if topic == "wasm/uv_request" {
            if ble.capabilities["widgetWasmHost"] == crate::clawpkg::HACHI_HOST_PROFILE {
                crate::wasm_uv::requested(generation);
            }
            return true;
        }
        if topic == "ui/text-pixels/need"
            && ble.capabilities["bubblePixelsBoot"] == payload["boot"]
        {
            let delivery = self.bubble_renderer.lock().ok().map(|mut bridge| {
                (
                    bridge.sink(),
                    bridge.need(payload, generation, &ble.board_device_id),
                )
            });
            if let Some((Some(sink), events)) = delivery {
                for event in events {
                    sink(event);
                }
            }
        }
        true
    }

    fn retire_ble_data(&self) {
        let mut had_ble = false;
        if let Some(backend) = self.ble_backend() {
            had_ble = backend.status().connected;
            backend.clear_tx_queue();
        }
        if let Ok(Some(attempt)) = self.active_appearance_attempt() {
            if crate::ble_transport::is_ble_generation(attempt.generation) {
                attempt.uncertain();
                had_ble = true;
            }
        }
        if let Ok(mut scope) = self.follow_scope.lock() {
            if scope
                .as_ref()
                .is_some_and(|s| crate::ble_transport::is_ble_generation(s.generation))
            {
                *scope = None;
                had_ble = true;
            }
        }
        if had_ble {
            if let Ok(mut waiters) = self.asset_ack_waiters.lock() {
                waiters.clear();
            }
            if let Ok(mut waiters) = self.widget_ack_waiters.lock() {
                waiters.clear();
            }
            if let Ok(mut waiters) = self.device_response_waiters.lock() {
                waiters.clear();
            }
            if let Ok(mut bridge) = self.bubble_renderer.lock() {
                bridge.clear_peer();
            }
        }
    }

    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn ble_disconnected(&self, old_generation: u64) {
        if let Ok(Some(attempt)) = self.active_appearance_attempt() {
            if crate::ble_transport::is_ble_generation(attempt.generation)
                && (old_generation == 0 || attempt.generation == old_generation)
            {
                attempt.uncertain();
            }
        }
        let superseded_by_newer_ble = old_generation != 0
            && self.ble_backend().is_some_and(|backend| {
                let s = backend.status();
                s.connected && s.connection_id != old_generation.to_string()
            });
        if !self.status().connected && !superseded_by_newer_ble {
            if let Ok(mut waiters) = self.asset_ack_waiters.lock() {
                waiters.clear();
            }
            if let Ok(mut waiters) = self.widget_ack_waiters.lock() {
                waiters.clear();
            }
            if let Ok(mut waiters) = self.device_response_waiters.lock() {
                waiters.clear();
            }
            if let Ok(mut bridge) = self.bubble_renderer.lock() {
                bridge.clear_peer();
            }
            if let Ok(mut scope) = self.follow_scope.lock() {
                if scope.as_ref().is_some_and(|s| {
                    crate::ble_transport::is_ble_generation(s.generation)
                        && (old_generation == 0 || s.generation == old_generation)
                }) {
                    *scope = None;
                }
            }
        }
    }

    fn attach_host_clock(
        topic: &str,
        payload: &mut serde_json::Value,
        capabilities: &serde_json::Value,
        connection_id: u64,
    ) {
        if topic == "system/heartbeat" && payload.is_object() {
            let services =
                capabilities["widgetWasmHost"] == crate::clawpkg::HACHI_HOST_PROFILE;
            if services || capabilities["widgetLocalTools"] == "p4-local-tools-v1" {
                let now = chrono::Local::now();
                payload["clock"] = serde_json::json!({
                    "unixSeconds": now.timestamp(),
                    "utcOffsetMinutes": now.offset().local_minus_utc() / 60,
                });
                if services {
                    payload["clock"]["subsecondMs"] = now.timestamp_subsec_millis().into();
                    payload["wasmUv"] = crate::wasm_uv::heartbeat(connection_id, now.timestamp());
                }
            }
        }
    }

    fn attach_bubble_text(
        &self,
        topic: &str,
        payload: &mut serde_json::Value,
        capabilities: &serde_json::Value,
        connection_id: u64,
        board_device_id: &str,
    ) -> Result<(Option<bubble_pixels::RenderSink>, Vec<serde_json::Value>), String> {
        if capabilities["bubblePixels"] == bubble_pixels::SCHEMA
            && bubble_pixels::is_text_topic(topic)
            && payload.is_object()
        {
            let mut bridge = self
                .bubble_renderer
                .lock()
                .map_err(|_| "BUBBLE_FALLBACK: lifecycle")?;
            let boot = capabilities["bubblePixelsBoot"].as_str().unwrap_or("");
            bridge.set_format(
                capabilities["bubbleGlyphCells"] == true,
                capabilities["bubbleBodyMasks"] == true,
                capabilities["bubbleTitleMasks"] == true,
            );
            let events = bridge.observe(topic, payload, connection_id, board_device_id, boot);
            let metadata = bridge.metadata(topic, boot);
            payload["textPixels"] = metadata;
            return Ok((bridge.sink(), events));
        }
        Ok((None, Vec::new()))
    }

    fn send_ble_admitted(
        &self,
        topic: &str,
        payload: &serde_json::Value,
        expected_board_device_id: Option<&str>,
        expected_connection_id: Option<u64>,
        test_speech: bool,
        expected_boot: Option<&str>,
    ) -> Result<(), String> {
        self.check_ble_priority()?;
        if !crate::ble_transport::ble_topic_allowed(topic, payload) {
            return Err(format!("蓝牙连接不支持 {topic}，请使用 USB 连接"));
        }
        let backend = self.ble_backend().ok_or("Not connected")?;
        let ble = backend.status();
        if expected_boot.is_some_and(|boot| boot != ble.boot_id) {
            return Err("设备已重启，请重新确认移除。".into());
        }
        let ble_gen = ble
            .connection_id
            .parse::<u64>()
            .ok()
            .filter(|g| crate::ble_transport::is_ble_generation(*g))
            .ok_or("Not connected")?;
        if !ble.connected || ble.transport != "ble" {
            return Err("Not connected".to_string());
        }
        if let Some(expected_connection_id) = expected_connection_id {
            if ble_gen != expected_connection_id {
                return Err(format!(
                    "BLE connection changed: expected session {expected_connection_id}, got {ble_gen}"
                ));
            }
        }
        if let Some(expected_board_device_id) = expected_board_device_id {
            let expected_board_device_id =
                validate_expected_board_device_id(expected_board_device_id)?;
            if ble.board_device_id.is_empty() {
                return Err("connected BLE board identity is not available yet".to_string());
            }
            if ble.board_device_id != expected_board_device_id {
                return Err(format!(
                    "connected BLE board changed: expected {expected_board_device_id}, got {}",
                    ble.board_device_id
                ));
            }
        }
        if topic.starts_with("asset/") {
            appearance_safety::command_id(topic, payload)?;
        }
        let appearance = if topic.starts_with("asset/") {
            self.active_appearance_attempt()?
        } else {
            None
        };
        if let Some(attempt) = &appearance {
            attempt.check(&ble.board_device_id, ble_gen)?;
            backend.verify_current_board(&ble.board_device_id, ble_gen)?;
        } else if appearance_safety::mutation(topic) {
            self.ensure_unowned_asset_write(&ble.board_device_id)?;
        }
        if topic == "widget/data" && self.ble_bulk_active() {
            return Err("蓝牙正在传输组件或字库，稍后更新组件数据".into());
        }

        let next_follow = if topic == "control/remote-cli-binding" && payload["enabled"] == true {
            Some(
                crate::normalize_agent_id(payload["targetSource"].as_str().unwrap_or(""))
                    .ok_or("follow source is not recognized")?,
            )
        } else {
            None
        };
        let mut test_payload = test_speech.then(|| payload.clone());
        {
            let mut scope = self
                .follow_scope
                .lock()
                .map_err(|_| "follow scope unavailable")?;
            if scope
                .as_ref()
                .is_some_and(|s| s.generation != ble_gen || s.board != ble.board_device_id)
            {
                *scope = None;
            }
            if let Some(agent) = &next_follow {
                *scope = Some(UsbFollowScope {
                    generation: ble_gen,
                    board: ble.board_device_id.clone(),
                    agent: agent.clone(),
                    session: None,
                    submitted: false,
                });
            } else if let Some(scope) = scope.as_ref() {
                if let Some(test) = test_payload.as_mut() {
                    test["source"] = serde_json::json!(scope.agent);
                    if let Some(session) = &scope.session {
                        test["sessionId"] = serde_json::json!(session);
                    }
                }
                if !scope.allows(topic, test_payload.as_ref().unwrap_or(payload)) {
                    return Err(if test_speech {
                        "Agent 跟随尚未就绪，请稍后重试测试消息"
                    } else {
                        "stale follow agent/session; state not submitted"
                    }
                    .into());
                }
            }
        }
        let payload = test_payload.as_ref().unwrap_or(payload);
        if topic == "audio/volume" {
            master_volume::validate_write_ble(
                &ble,
                ble_gen,
                expected_board_device_id,
                expected_connection_id,
                payload,
            )?;
        }

        let mut payload = payload.clone();
        let pixel_wire_guard = if topic == "ui/text-pixels" {
            if self.ble_bulk_active()
                || self.appearance_sync_active.load(Ordering::Acquire)
            {
                return Err("BUBBLE_FALLBACK: protected transport".into());
            }
            let bridge = self
                .bubble_renderer
                .lock()
                .map_err(|_| "BUBBLE_FALLBACK: lifecycle")?;
            let boot = ble.capabilities["bubblePixelsBoot"].as_str().unwrap_or("");
            if ble.capabilities["bubblePixels"] != bubble_pixels::SCHEMA
                || !bridge.current_wire(&payload, ble_gen, &ble.board_device_id, boot)
            {
                return Err("BUBBLE_FALLBACK: stale peer/content".into());
            }
            Some(bridge)
        } else {
            None
        };
        let (bubble_sink, bubble_events) = self.attach_bubble_text(
            topic,
            &mut payload,
            &ble.capabilities,
            ble_gen,
            &ble.board_device_id,
        )?;
        Self::attach_host_clock(topic, &mut payload, &ble.capabilities, ble_gen);

        let msg = serde_json::json!({
            "topic": topic,
            "payload": payload,
        });
        let line = serde_json::to_string(&msg).map_err(|e| e.to_string())?;
        self.check_ble_priority()?;
        if let Some(attempt) = &appearance {
            if appearance_safety::mutation(topic) {
                attempt.before_mutation(topic, appearance_safety::command_id(topic, &payload)?)?;
            }
        }
        if topic == "asset/activate" {
            self.activation_update(|t| t.write_started());
        }
        let write_result = backend.send_line_bound(ble_gen, &line);
        if let Err(error) = write_result {
            if let Some(attempt) = &appearance {
                attempt.uncertain();
            }
            return Err(error);
        }
        if topic == "asset/activate" {
            self.activation_update(|t| t.write_completed());
        }
        {
            let mut scope = self
                .follow_scope
                .lock()
                .map_err(|_| "follow scope unavailable")?;
            if let Some(scope) = scope
                .as_mut()
                .filter(|s| s.generation == ble_gen && s.board == ble.board_device_id)
            {
                if next_follow.is_some() {
                    scope.submitted = true;
                }
                if topic == "session/current" {
                    scope.session = payload["sessionId"]
                        .as_str()
                        .filter(|id| !id.is_empty() && *id != "auto")
                        .map(str::to_owned);
                }
            }
        }
        drop(pixel_wire_guard);
        if let Some(sink) = bubble_sink {
            for event in bubble_events {
                sink(event);
            }
        }
        Ok(())
    }

    /// Send a message to the device
    pub fn send(&self, topic: &str, payload: &serde_json::Value) -> Result<(), String> {
        self.send_inner(topic, payload, true, None, None, None)
    }

    pub(crate) fn set_bubble_renderer(
        &self,
        instance: &str,
        sink: Option<bubble_pixels::RenderSink>,
    ) -> bool {
        self.bubble_renderer
            .lock()
            .map(|mut bridge| bridge.set_sink(instance, sink))
            .unwrap_or(false)
    }
    pub(crate) fn reserve_bubble_worker(
        &self,
        frame: &BubbleFrame,
    ) -> Result<bubble_pixels::WorkerLease, String> {
        if frame.data.len() > 43692 {
            return Err("BUBBLE_FALLBACK: encoded limit".into());
        }
        let current = if frame.wifi {
            if self.status().connected { return Err("BUBBLE_FALLBACK: USB takeover".into()); }
            crate::lan_agent::bubble_pixels::admit(frame)?;
            true
        } else {
            self.bubble_renderer.lock().map_err(|_| "BUBBLE_FALLBACK: lifecycle")?.current(frame)
        };
        if !current {
            return Err("BUBBLE_FALLBACK: stale content".into());
        }
        bubble_pixels::WorkerLease::acquire(self.bubble_worker.clone())
    }
    pub(crate) fn send_bubble_pixels(&self, frame: BubbleFrame) -> Result<(), String> {
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&frame.data)
            .map_err(|_| "BUBBLE_FALLBACK: base64")?;
        bubble_pixels::validate_frame(&frame, &bytes)?;
        let status = self.link_status();
        if status.capabilities["bubblePixels"] != bubble_pixels::SCHEMA {
            return Err("BUBBLE_FALLBACK: unsupported peer".into());
        }
        let connection_id = frame
            .connection_id
            .parse::<u64>()
            .map_err(|_| "BUBBLE_FALLBACK: connection")?;
        let is_ble = status.transport == "ble" || crate::ble_transport::is_ble_generation(connection_id);
        let rate = if is_ble { 8192 } else { bubble_pixels::wire_rate(status.baud_rate) };
        if bubble_pixels::estimated_wire_bytes(bytes.len())
            > rate * bubble_pixels::DEADLINE_MS as usize / 1000
        {
            return Err("BUBBLE_FALLBACK: asset cannot fit wire budget".into());
        }
        let deadline = Instant::now() + Duration::from_millis(bubble_pixels::DEADLINE_MS);
        let transfer = uuid::Uuid::new_v4().simple().to_string();
        let mut next_write = Instant::now();
        let mut phase = |name: &str,
                         extra: serde_json::Value|
         -> Result<serde_json::Value, String> {
            while Instant::now() < next_write {
                if Instant::now() >= deadline
                    || !self
                        .bubble_renderer
                        .lock()
                        .map_err(|_| "BUBBLE_FALLBACK: lifecycle")?
                        .current(&frame)
                {
                    return Err("BUBBLE_FALLBACK: retired".into());
                }
                thread::sleep(
                    next_write
                        .saturating_duration_since(Instant::now())
                        .min(Duration::from_millis(10)),
                );
            }
            if Instant::now() >= deadline {
                return Err("BUBBLE_FALLBACK: deadline".into());
            }
            let request_id = format!("bubble-{}", uuid::Uuid::new_v4());
            let mut payload = serde_json::json!({"phase":name,"requestId":request_id,"boot":frame.boot_id,
                "client":frame.renderer_id,"owner":frame.owner,"version":frame.version,"transfer":transfer,
                "id":frame.id,"style":frame.style});
            if let Some(extra) = extra.as_object() {
                for (k, v) in extra {
                    payload[k] = v.clone();
                }
            }
            let cost = serde_json::to_vec(
                &serde_json::json!({"topic":"ui/text-pixels","payload":payload}),
            )
            .map_err(|_| "BUBBLE_FALLBACK: JSON")?
            .len()
                + 1;
            if cost > 1536 {
                return Err("BUBBLE_FALLBACK: frame budget".into());
            }
            let (sender, receiver) = mpsc::channel();
            self.device_response_waiters
                .lock()
                .map_err(|_| "BUBBLE_FALLBACK: waiter")?
                .push(DeviceResponseWaiter {
                    request_id: request_id.clone(),
                    response_topic: "ui/text-pixels/status".into(),
                    sender,
                });
            let result = (|| {
                // One FRAME owns the low-priority guard. It is released before
                // token sleep or ACK wait, allowing media/OTA between frames.
                {
                    if self.media_requests_pending.load(Ordering::SeqCst) != 0 {
                        return Err("BUBBLE_FALLBACK: media pending".into());
                    }
                    let _guard = self
                        .asset_transfer_guard
                        .try_lock()
                        .map_err(|_| "BUBBLE_FALLBACK: transfer contention")?;
                    self.send_inner(
                        "ui/text-pixels",
                        &payload,
                        false,
                        Some(&frame.board_device_id),
                        Some(connection_id),
                        None,
                    )?;
                }
                next_write = Instant::now() + Duration::from_secs_f64(cost as f64 / rate as f64);
                let wait = deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(if is_ble { 2500 } else { 1000 }));
                let reply = receiver
                    .recv_timeout(wait)
                    .map_err(|_| "BUBBLE_FALLBACK: unknown ACK; no replay")?;
                for key in [
                    "phase", "boot", "client", "owner", "version", "transfer", "id",
                ] {
                    if reply[key] != payload[key] {
                        return Err("BUBBLE_FALLBACK: stale ACK".into());
                    }
                }
                if reply["ok"] != true {
                    return Err("BUBBLE_FALLBACK: device declined".into());
                }
                Ok(reply)
            })();
            self.remove_device_response_waiter(&request_id, "ui/text-pixels/status");
            result
        };
        let result = bubble_pixels::transfer_frame(&frame, &bytes, &mut phase);
        // No uncertain image/frame replay. Superseding text invalidates its
        // device stage; otherwise the bounded idle/absolute timeout retires it.
        result
    }

    /// Low-priority snapshots never interleave with firmware/widget/appearance transfers.
    #[allow(dead_code)]
    pub(crate) fn send_widget_data(&self, board: &str, payload: &serde_json::Value) -> Result<(), String> {
        self.send_widget_data_scoped(board, None, payload)
    }

    pub(crate) fn send_widget_data_scoped(
        &self,
        board: &str,
        connection: Option<u64>,
        payload: &serde_json::Value,
    ) -> Result<(), String> {
        if self.media_requests_pending.load(Ordering::SeqCst) != 0 {
            return Err("音乐正在传输，稍后更新组件数据".into());
        }
        let _guard = self.asset_transfer_guard.try_lock().map_err(|_| "设备正在传输，稍后更新行情")?;
        if self.media_requests_pending.load(Ordering::SeqCst) != 0 {
            return Err("音乐正在传输，稍后更新组件数据".into());
        }
        self.send_inner("widget/data", payload, true, Some(board), connection, None)
    }
    #[allow(dead_code)]
    pub(crate) fn send_app_snapshot(&self,board:&str,payload:&serde_json::Value)->Result<(),String>{
        self.app_snapshot_scoped(board,None,payload,false)
    }
    #[allow(dead_code)]
    pub(crate) fn try_send_app_snapshot(&self,board:&str,payload:&serde_json::Value)->Result<(),String>{
        self.app_snapshot_scoped(board,None,payload,true)
    }
    pub(crate) fn app_snapshot_scoped(&self,board:&str,connection:Option<u64>,payload:&serde_json::Value,try_only:bool)->Result<(),String>{
        if serde_json::to_vec(payload).map_err(|e|e.to_string())?.len()>2048{return Err("应用快照过大".into());}
        // The serial reader cannot wait for media ACKs. Workers may wait for a chunk boundary.
        let _guard=if try_only {self.asset_transfer_guard.try_lock().map_err(|_|"设备资源同步中")?}
            else {media_arbitration::acquire(&self.asset_transfer_guard,Duration::from_millis(250)).map_err(|_|"设备传输繁忙，等待下一次状态更新")?};
        self.send_inner("app/snapshot",payload,true,Some(board),connection,None)
    }

    /// Send without flush - for streaming bulk data.
    fn send_no_flush(&self, topic: &str, payload: &serde_json::Value) -> Result<(), String> {
        self.send_inner(topic, payload, false, None, None, None)
    }

    pub(crate) fn send_owned_notes_control(&self,board:&str,generation:u64,owner:&str,action:&str)->Result<(),String>{
        if generation==0||owner.is_empty()||owner.len()>64||!owner.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
            ||!matches!(action,"start"|"stop"){return Err("invalid notes control owner".into());}
        self.send_inner("audio/control",&serde_json::json!({"action":action,"captureOwner":owner,
            "requestId":format!("notes-{owner}-{action}")}),true,Some(board),Some(generation),None)
    }
    // Approval ownership is bound to a physical connection generation; no
    // decoder, scheduling or generic transport behavior changes here.
    pub(crate) fn approval_connection(&self) -> Option<(String, u64)> {
        let conn = self.connection.lock().ok()?;
        let c = conn.as_ref()?;
        if !c.connected || c.board_device_id.is_empty() { return None; }
        Some((c.board_device_id.clone(), c.connection_id))
    }
    pub(crate) fn send_approval_bound(&self, board: &str, generation: u64, topic: &str, payload: &serde_json::Value) -> Result<(), String> {
        self.send_inner(topic, payload, true, Some(board), Some(generation), None)
    }

    /// A transient notice belongs to the boot that raised the hardware event.
    /// Recheck all three identifiers under the wire lock. Never route it to speech.
    pub(crate) fn send_notice_bound(
        &self, board: &str, generation: u64, boot: &str, payload: &serde_json::Value,
    ) -> Result<(), String> {
        if board.is_empty() || generation == 0 || boot.is_empty()
            || !crate::widget_notify::valid_payload(payload)
        {
            return Err("invalid connection-bound notice".into());
        }
        self.send_inner_for_boot(crate::widget_notify::TOPIC, payload, true, Some(board),
            Some(generation), None, None, false, Some(boot))
    }

    pub(crate) fn send_audio_bridge_command_for_connection(
        &self,
        expected_board_device_id: &str,
        expected_connection_id: u64,
        payload: &serde_json::Value,
    ) -> Result<(), String> {
        if expected_connection_id == 0 || payload["type"] != "audio_bridge"
            || !matches!(payload["action"].as_str(), Some("start" | "stop"))
        {
            return Err("invalid connection-bound audio bridge command".into());
        }
        self.send_inner("control/command", payload, true,
            Some(expected_board_device_id), Some(expected_connection_id), None)
    }

    // Callback-safe metadata only: never wait for a writer/connection mutex.
    pub(crate) fn session_follow_target_is_current(&self, board: &str, generation: &str, agent: &str) -> bool {
        // Every holder only inspects/updates metadata; none performs IO or UI
        // work under this mutex. Contention alone must not retire valid speech.
        let Ok(scope) = self.follow_scope.lock() else { return false; };
        scope.as_ref().filter(|scope| scope.generation.to_string() == generation && scope.board == board)
            .is_none_or(|scope| scope.allows("session/current", &serde_json::json!({"agentId":agent})))
    }

    pub(crate) fn check_session_follow_target(
        &self, board: &str, agent: &str, expected_connection: &str, expected_boot: &str,
    ) -> Result<u64, String> {
        let want_ble = expected_connection
            .parse::<u64>()
            .ok()
            .is_some_and(crate::ble_transport::is_ble_generation);
        let current_generation = if want_ble {
            let ble = self.ble_status();
            let ble_gen = ble.connection_id.parse::<u64>().ok()
                .filter(|g| crate::ble_transport::is_ble_generation(*g))
                .ok_or("Not connected")?;
            if !ble.connected || ble.board_device_id != board
                || (!expected_connection.is_empty() && expected_connection != ble.connection_id)
                || (!expected_boot.is_empty() && ble.capabilities["debugBootId"].as_str() != Some(expected_boot))
            {
                return Err("BLE session scope changed; binding not committed".into());
            }
            ble_gen
        } else {
            let mut connection = self.connection.lock().map_err(|_| "session connection unavailable")?;
            if let Some(conn) = connection.as_mut() {
                self.refresh_pending_hello(conn);
                if !conn.connected || conn.cancel_reader.load(Ordering::Acquire)
                    || !self.inbound_owner.is_current(conn.connection_id)
                    || conn.board_device_id != board
                    || (!expected_connection.is_empty() && expected_connection != conn.connection_id.to_string())
                    || (!expected_boot.is_empty() && conn.capabilities["debugBootId"].as_str() != Some(expected_boot))
                { return Err("USB session scope changed; binding not committed".into()); }
                conn.connection_id
            } else {
                drop(connection);
                let ble = self.ble_status();
                let ble_gen = ble.connection_id.parse::<u64>().ok()
                    .filter(|g| crate::ble_transport::is_ble_generation(*g))
                    .ok_or("Not connected")?;
                if !ble.connected || ble.board_device_id != board
                    || (!expected_connection.is_empty() && expected_connection != ble.connection_id)
                    || (!expected_boot.is_empty() && ble.capabilities["debugBootId"].as_str() != Some(expected_boot))
                {
                    return Err("BLE session scope changed; binding not committed".into());
                }
                ble_gen
            }
        };
        let scope = self.follow_scope.lock().map_err(|_| "follow scope unavailable")?;
        if scope.as_ref().filter(|scope| scope.generation == current_generation && scope.board == board)
            .is_some_and(|scope| !scope.allows("session/current", &serde_json::json!({"agentId":agent})))
        { return Err("stale follow agent/session; binding not committed".into()); }
        Ok(current_generation)
    }

    pub(crate) fn send_follow_change_for_connection(
        &self, board: &str, generation: u64, topic: &str, payload: &serde_json::Value,
    ) -> Result<(), String> {
        if generation == 0 || !(topic == "control/remote-cli-binding" || topic.starts_with("state/")) {
            return Err("invalid follow change scope".into());
        }
        self.send_inner(topic, payload, true, Some(board), Some(generation), None)
    }

    pub(crate) fn send_session_current_for_connection(
        &self, board: &str, generation: u64, payload: &serde_json::Value,
    ) -> Result<(), String> {
        if generation == 0 { return Err("invalid session connection".into()); }
        self.send_inner("session/current", payload, true, Some(board), Some(generation), None)
    }

    pub(crate) fn send_to_board(
        &self,
        expected_board_device_id: &str,
        topic: &str,
        payload: &serde_json::Value,
    ) -> Result<(), String> {
        self.send_inner(
            topic,
            payload,
            true,
            Some(expected_board_device_id),
            None,
            None,
        )
    }

    pub(crate) fn send_button_config_to_generation(
        &self, board: &str, generation: u64, payload: &serde_json::Value,
    ) -> Result<(), String> {
        self.send_inner("input/config", payload, true, Some(board), Some(generation), None)
    }

    pub(crate) fn send_voice_feedback(
        &self, board: &str, connection: u64, payload: &serde_json::Value,
    ) -> Result<(), String> {
        self.send_inner(crate::device_voice_feedback::TOPIC, payload, false,
            Some(board), Some(connection), None)
    }

    fn send_firmware_to_board(
        &self,
        expected_board_device_id: &str,
        expected_connection_id: u64,
        topic: &str,
        payload: &serde_json::Value,
    ) -> Result<(), String> {
        self.send_inner(
            topic,
            payload,
            true,
            Some(expected_board_device_id),
            Some(expected_connection_id),
            Some(P4_CH343_SERIAL_WRITE_SLICE_BYTES),
        )
    }

    fn send_inner(
        &self,
        topic: &str,
        payload: &serde_json::Value,
        flush: bool,
        expected_board_device_id: Option<&str>,
        expected_connection_id: Option<u64>,
        write_slice_bytes: Option<usize>,
    ) -> Result<(), String> {
        let frame = write_slice_bytes.map(|slice_bytes| ChunkFrame {
            binary: None, slice_bytes, gap: P4_CH343_SERIAL_WRITE_GAP,
        });
        self.send_inner_admitted(topic,payload,flush,expected_board_device_id,expected_connection_id,frame,None,false)
    }
    fn send_inner_admitted(
        &self,topic:&str,payload:&serde_json::Value,flush:bool,
        expected_board_device_id:Option<&str>,expected_connection_id:Option<u64>,frame:Option<ChunkFrame<'_>>,program_epoch:Option<u64>,test_speech:bool,
    )->Result<(),String>{
        self.send_inner_for_boot(topic, payload, flush, expected_board_device_id, expected_connection_id,
            frame, program_epoch, test_speech, None)
    }
    fn send_inner_for_boot(
        &self, topic: &str, payload: &serde_json::Value, flush: bool,
        expected_board_device_id: Option<&str>, expected_connection_id: Option<u64>,
        frame: Option<ChunkFrame<'_>>, program_epoch: Option<u64>, test_speech: bool,
        expected_boot: Option<&str>,
    ) -> Result<(), String> {
        self.ensure_running()?;
        let desktop_frame = topic == desktop_input::TOPIC
            || (topic == desktop_input::VIEW && desktop_input::view_message(topic, payload));
        if desktop_frame && (expected_board_device_id.is_none()
            || expected_connection_id.is_none_or(|id| id == 0 || crate::ble_transport::is_ble_generation(id))) {
            return Err("电脑输入需要已连接的 USB 设备".into());
        }
        if program_epoch.is_none() && expected_connection_id.is_some_and(crate::ble_transport::is_ble_generation) {
            return self.send_ble_admitted(topic, payload, expected_board_device_id, expected_connection_id, test_speech, expected_boot);
        }
        let owned_notes=topic=="audio/control"&&expected_connection_id.is_some()&&payload.get("captureOwner").is_some();
        let preempt_on_send = !owned_notes&&((topic=="audio/conversation"&&payload["enabled"]==true)
            ||(topic=="audio/control"&&payload["action"]=="start")
            ||topic=="audio/play_begin"||topic=="media/begin"||topic=="media/play"||topic=="media/resume"||topic=="widget/program-stop");
        if topic.starts_with("asset/") {appearance_safety::command_id(topic,payload)?;}
        let appearance = if topic.starts_with("asset/") { self.active_appearance_attempt()? } else { None };
        // Retain the inbound lease through the physical write for these
        // board- and generation-bound settings, just like owned notes.
        let persistent_setting = matches!(topic, crate::device_settings::SLEEP_TOPIC | crate::device_settings::BOOT_TOPIC);
        let owned_setting = (topic == "audio/volume" || persistent_setting)
            && expected_board_device_id.is_some() && expected_connection_id.is_some();
        let owned_control=owned_notes||owned_setting;
        let (_admission,_wire,mut connection_guard)=if topic == "widget/data" {
            // Supersedable data must not pin transfer admission while heartbeat
            // or audio owns the writer. The producer retains its latest value.
            let busy = "设备正在传输，稍后更新组件数据";
            let wire = self.wire_guard.try_lock().map_err(|_| busy)?;
            (None, wire, self.connection.try_lock().map_err(|_| busy)?)
        } else if desktop_frame {
            // Short-lived activity must not queue behind audio or a slow writer.
            let wire = self.wire_guard.try_lock().map_err(|_| desktop_input::BUSY)?;
            (None, wire, self.connection.try_lock().map_err(|_| desktop_input::BUSY)?)
        } else if appearance.is_some()||owned_control {
            // RX callbacks can submit an ordinary bounded notice. Do not own
            // their wire while waiting for the dispatch lease they still hold.
            let (lease,wire,connection)=self.inbound_owner.wire_connection(&self.wire_guard,&self.connection)?;
            (Some(lease),wire,connection)
        } else {
            let wire=self.wire_guard.lock().map_err(|_|"USB wire owner unavailable")?;
            (None,wire,self.connection.lock().map_err(|e|e.to_string())?)
        };
        self.ensure_running()?;
        let usb_connected = connection_guard.as_ref().is_some_and(|c| c.connected);
        if !usb_connected && program_epoch.is_none() && expected_connection_id.is_none() && self.ble_status().connected {
            drop(connection_guard);
            drop(_admission);
            drop(_wire);
            return self.send_ble_admitted(topic, payload, expected_board_device_id, None, test_speech, expected_boot);
        }
        let conn = connection_guard.as_mut().ok_or("Not connected")?;
        if self.board_wedged.load(Ordering::Acquire) {
            return Err("board wedged: re-plug the USB cable to recover".into());
        }
        self.refresh_pending_hello(conn);
        // A HELLO can replace the boot while the writer is waiting on another
        // frame. Compare under the wire/connection locks, before submission.
        if let Some(boot) = expected_boot {
            let current = conn.capabilities.get("debugBootId");
            if current.map_or(!boot.is_empty(), |value| value.as_str() != Some(boot)) {
                if topic == "widget/list" {
                    return Err("设备已重启，请重新读取组件清单。".into());
                }
                return Err("设备已重启，请重新确认移除。".into());
            }
        }
        if conn.cancel_reader.load(Ordering::Acquire) || !self.inbound_owner.is_current(conn.connection_id) {
            return Err("USB connection retired; request not submitted".into());
        }
        // Only the standalone inventory read supplies a boot scope here.
        // Recheck after acquiring the writer, before putting a retry on USB.
        if topic == "widget/list" && expected_boot.is_some()
            && (conn.capture_active.load(Ordering::Acquire)
                || self.media_requests_pending.load(Ordering::Acquire) != 0)
        {
            return Err("音频传输优先，请稍后刷新组件清单".into());
        }
        if topic == "widget/data" && self.tx_health.lock().is_ok_and(|tx| tx.defer_snapshot(conn.connection_id)) {
            return Err("USB 写入繁忙，稍后更新组件数据".into());
        }
        self.ensure_wire_available(&conn.port_name,Some(&conn.board_device_id))?;
        if owned_control&&(conn.cancel_reader.load(Ordering::Acquire)||!self.inbound_owner.is_current(conn.connection_id)){
            return Err("owned connection retired; control not submitted".into());
        }
        if let Some(attempt)=&appearance {
            self.check_appearance_locked(attempt,conn)?;
        } else if appearance_safety::mutation(topic) {
            self.ensure_unowned_asset_write(&conn.board_device_id)?;
        }
        if let Some(epoch)=program_epoch{
            if topic!="widget/program-start"||crate::program_autostart::native::admission()!=Some(epoch)||conn.capture_active.load(Ordering::Acquire)
                ||self.media_requests_pending.load(Ordering::Acquire)!=0{return Err("autostart admission changed".into());}
        }

        if !conn.connected {
            return Err("Connection lost".to_string());
        }
        if let Some(expected_connection_id) = expected_connection_id {
            if conn.connection_id != expected_connection_id {
                return Err(format!(
                    "USB connection changed during firmware update: expected session {expected_connection_id}, got {}",
                    conn.connection_id
                ));
            }
        }
        if let Some(expected_board_device_id) = expected_board_device_id {
            let expected_board_device_id =
                validate_expected_board_device_id(expected_board_device_id)?;
            if conn.board_device_id.is_empty() {
                return Err("connected USB board identity is not available yet".to_string());
            }
            if conn.board_device_id != expected_board_device_id {
                return Err(format!(
                    "connected USB board changed: expected {expected_board_device_id}, got {}",
                    conn.board_device_id
                ));
            }
        }

        if desktop_frame {
            self.check_desktop_input_writer(conn)?;
        }
        let voice_feedback = topic == crate::device_voice_feedback::TOPIC;
        if voice_feedback && (expected_connection_id.is_none()
            || conn.runtime != "esp-p4"
            || conn.capabilities["voiceFeedback"] != crate::device_voice_feedback::ENGINE
            || payload["boardDeviceId"] != conn.board_device_id.as_str()
            || !payload["bootId"].as_str().is_some_and(|boot|
                !boot.is_empty() && conn.capabilities["debugBootId"] == boot))
        {
            return Err("voice feedback peer changed".into());
        }

        let next_follow = if topic == "control/remote-cli-binding" && payload["enabled"] == true {
            Some(crate::normalize_agent_id(payload["targetSource"].as_str().unwrap_or(""))
                .ok_or("follow source is not recognized")?)
        } else { None };
        let mut test_payload = test_speech.then(|| payload.clone());
        {
            let mut scope = self.follow_scope.lock().map_err(|_| "follow scope unavailable")?;
            if scope.as_ref().is_some_and(|s| s.generation != conn.connection_id || s.board != conn.board_device_id) {
                *scope = None;
            }
            if let Some(agent) = &next_follow {
                // A failed/unknown binding write leaves status forwarding closed;
                // only a new explicit binding submission can reopen it.
                *scope = Some(UsbFollowScope { generation: conn.connection_id, board: conn.board_device_id.clone(),
                    agent: agent.clone(), session: None, submitted: false });
            } else if let Some(scope) = scope.as_ref() {
                if let Some(test) = test_payload.as_mut() {
                    // Only the local test command is stamped from the current
                    // physical scope, while the wire/connection locks are held.
                    test["source"] = serde_json::json!(scope.agent);
                    if let Some(session) = &scope.session {
                        test["sessionId"] = serde_json::json!(session);
                    }
                }
                if !scope.allows(topic, test_payload.as_ref().unwrap_or(payload)) {
                    return Err(if test_speech {
                        "Agent 跟随尚未就绪，请稍后重试测试消息"
                    } else {
                        "stale follow agent/session; state not submitted"
                    }.into());
                }
            }
        }
        let payload = test_payload.as_ref().unwrap_or(payload);

        if topic=="audio/volume" {
            master_volume::validate_write(conn,expected_board_device_id,expected_connection_id,payload)?;
        }
        if persistent_setting {
            // A HELLO with a new boot retires this generation in refresh_pending_hello.
            if expected_connection_id.is_none() || expected_board_device_id.is_none() {
                return Err(crate::device_settings::STALE.into());
            }
            crate::device_settings::require_support(topic, &conn.capabilities)?;
        }
        // Suppress only the connection admitted above. A rejected stale bound
        // request must not suppress the current board/boot's autostart policy.
        // This RX-safe callback never reacquires the held connection mutex.
        if preempt_on_send||(owned_notes&&payload["action"]=="start") {
            crate::program_autostart::native::preempt_rx(&conn.board_device_id,conn.connection_id);
        }
        // Background widgets must never delay duplex audio on the serial writer.
        // Their providers retain the newest snapshot and retry after capture ends.
        if topic == "widget/data" && conn.capture_active.load(Ordering::Acquire) {
            return Err("语音通道使用中，稍后更新组件数据".into());
        }
        let mut payload = payload.clone();
        let pixel_wire_guard=if topic=="ui/text-pixels" {
            if conn.capture_active.load(Ordering::Acquire)||self.media_requests_pending.load(Ordering::SeqCst)!=0
                ||self.appearance_sync_active.load(Ordering::Acquire)||conn.cancel_reader.load(Ordering::Acquire){
                return Err("BUBBLE_FALLBACK: protected transport".into());
            }
            let bridge=self.bubble_renderer.lock().map_err(|_|"BUBBLE_FALLBACK: lifecycle")?;
            let boot=conn.capabilities["bubblePixelsBoot"].as_str().unwrap_or("");
            if conn.capabilities["bubblePixels"]!=bubble_pixels::SCHEMA||!bridge.current_wire(&payload,conn.connection_id,&conn.board_device_id,boot){
                return Err("BUBBLE_FALLBACK: stale peer/content".into());
            }
            Some(bridge) // Linearize invalidation with this final physical write.
        }else{None};
        let (bubble_sink, bubble_events) = self.attach_bubble_text(
            topic,
            &mut payload,
            &conn.capabilities,
            conn.connection_id,
            &conn.board_device_id,
        )?;
        Self::attach_host_clock(topic, &mut payload, &conn.capabilities, conn.connection_id);
        // Both encodings share the same generation, writer, ownership checks,
        // and partial-write failure handling. A binary frame is one complete
        // LF-delimited line, never a transition to a raw-body receive mode.
        let json_bytes;
        let bytes = if let Some(bytes) = frame.and_then(|frame| frame.binary) {
            if topic != "firmware/chunk" || expected_connection_id.is_none()
                || expected_board_device_id.is_none()
                || conn.capabilities["firmwareUpdate"]["binaryChunk"] != "p4-bin1" {
                return Err("firmware chunk capability or session changed".into());
            }
            bytes
        } else {
            let msg = serde_json::json!({"topic": topic, "payload": payload});
            let mut line = serde_json::to_vec(&msg).map_err(|e| e.to_string())?;
            line.push(b'\n');
            json_bytes = line;
            &json_bytes
        };
        if let Some(attempt)=&appearance {
            if appearance_safety::mutation(topic) { attempt.before_mutation(topic,appearance_safety::command_id(topic,&payload)?)?; }
        }
        // The P4 CH343 link has no hardware flow control. Pace every outbound
        // frame at high baud, not only firmware/raw bodies: button-config JSON
        // and asset transaction headers can otherwise be truncated before the
        // board parser sees a newline, which presents to the UI as a missing
        // ACK and makes an identical second attempt appear to fix itself.
        let paced_slice_bytes = frame.map(|f| f.slice_bytes).filter(|size| *size > 0).or_else(|| {
            (conn.baud_rate >= P4_USB_UART_BAUD && conn.runtime.eq_ignore_ascii_case("esp-p4"))
                .then_some(P4_CH343_SERIAL_WRITE_SLICE_BYTES)
        });
        let audio_frame = topic.starts_with("audio/") || topic.starts_with("media/") || topic == "ui/conversation";
        let capture_hint = if (topic == "audio/conversation" && payload.get("enabled").and_then(serde_json::Value::as_bool) == Some(true))
            || (topic == "audio/control" && payload.get("action").and_then(serde_json::Value::as_str) == Some("start")) {
            let revision = self.capture_rx_revision.lock().unwrap_or_else(|e| e.into_inner());
            (!conn.capture_active.swap(true, Ordering::AcqRel)).then_some(*revision)
        } else {
            None
        };
        let bulk_frame = topic.starts_with("asset/") || topic.starts_with("firmware/");
        // Replaceable widget snapshots share the audio-safe paced path. A
        // driver's blocking drain can otherwise hold the mutex indefinitely
        // even after media itself stopped using flush()/tcdrain().
        let live_frame = audio_frame || voice_feedback || topic == "widget/data" || topic == "app/snapshot" || topic == "ui/text-pixels"
            || (!bulk_frame && conn.capture_active.load(Ordering::Acquire));
        // Heartbeats must keep RX running and recover only the unwritten
        // suffix, just like live frames. A busy device is not a dead handle.
        // Read-only diagnostics must also leave the physical RX reader running.
        let bounded_frame = desktop_frame || serial_frame_is_bounded(topic, live_frame);
        let write_started = Instant::now();
        let mut failure_progress = None;
        let mut audio_line_discarded = false;
        if topic=="asset/activate" { self.activation_update(|t|t.write_started()); }
        let write_result = {
            let _pause = (!bounded_frame).then(|| SerialReaderPause::new(&self.serial_body_write_active));
            (|| {
                if bounded_frame {
                    let started=Instant::now();
                    let result=write_serial_live_frame(conn.writer.as_mut(), bytes,
                        paced_slice_bytes.unwrap_or(bytes.len()), live_audio_pacing::serial_frame_gap(topic, P4_CH343_SERIAL_WRITE_GAP));
                    let report=match &result {Ok(report)=>report,Err(error)=>&error.report};
                    if result.is_err() {
                        failure_progress = Some((report.bytes_written, report.retries, report.error_kind, report.os_error));
                        // The wire and connection locks still exclude another writer.
                        // Discard only the damaged line. The write still failed,
                        // and an audio session still needs its normal stop ACK.
                        if (topic == "audio/play_chunk" || voice_feedback) && conn.runtime.eq_ignore_ascii_case("esp-p4")
                            && !conn.cancel_reader.load(Ordering::Acquire) {
                            audio_line_discarded = live_audio_pacing::recover_p4_audio_line(
                                conn.writer.as_mut(), bytes.len(), report,
                            );
                        }
                    }
                    if result.is_err() || report.retries > 0 {
                        let stage=match topic {
                            "audio/play_chunk"=>"audio_chunk", "audio/play_begin"=>"audio_begin",
                            "audio/play_end"=>"audio_end", "audio/play_flush"=>"audio_flush",
                            "audio/conversation"=>"conversation", "ui/conversation"=>"conversation_ui",
                            "widget/data"=>"widget", "app/snapshot"=>"app_snapshot", "system/heartbeat"=>"heartbeat",
                            "diagnostics/query"=>"diagnostics_query", _=>"other_live",
                        };
                        let event=if result.is_ok() {"live_write_recovered"}else{"live_write_failed"};
                        // Never log JSON bodies, PCM, board IDs or driver text.
                        let details=serde_json::json!({"stage":stage,"ok":result.is_ok(),
                            "bytes":bytes.len(),"writtenBytes":report.bytes_written,"retries":report.retries,
                            "elapsedMs":started.elapsed().as_millis(),"errorKind":report.error_kind,
                            "osError":report.os_error,"generation":conn.connection_id});
                        transfer_log::record("connection",event,details.clone());
                        crate::realtime_chat_log::record(payload.get("sessionId").and_then(serde_json::Value::as_str).unwrap_or(""),event,details);
                    }
                    return result.map(|_|()).map_err(|error| format!("Live serial write failed: {error}"));
                }
                if let Some(write_slice_bytes) = paced_slice_bytes {
                    write_serial_bytes_paced(
                        conn.writer.as_mut(),
                        bytes,
                        write_slice_bytes,
                        frame.map_or(P4_CH343_SERIAL_WRITE_GAP, |frame| frame.gap),
                    )
                    .map_err(|error| format!("Paced serial write failed: {error}"))
                } else {
                    conn.writer
                        .write_all(bytes)
                        .map_err(|error| format!("Write failed: {error}"))?;
                    if flush {
                        flush_serial_writer(conn.writer.as_mut())
                            .map_err(|error| format!("Flush failed: {error}"))?;
                    }
                    Ok(())
                }
            })()
        };
        if let Err(error) = write_result {
            if let Some(attempt)=&appearance { attempt.uncertain(); }
            // Keep the stream only when no bytes were written or the P4
            // discard boundary was submitted. Device stop still needs proof.
            let zero_progress = failure_progress.is_some_and(|(written, _, kind, _)|
                written == 0 && matches!(kind, Some("timeout" | "would_block" | "interrupted")));
            let keep_connection = !conn.cancel_reader.load(Ordering::Acquire)
                && (audio_line_discarded || zero_progress);
            if let Ok(mut tx) = self.tx_health.lock() {
                tx.failed(conn.connection_id, topic, zero_progress && keep_connection);
            }
            // No command reached the board, so no terminal status will follow.
            // The wire + connection locks still pin this exact attempt. Undo
            // only its own false -> true hint, never a concurrent recording.
            if let Some(before) = capture_hint.filter(|_| keep_connection && zero_progress) {
                let revision = self.capture_rx_revision.lock().unwrap_or_else(|e| e.into_inner());
                if *revision == before {
                    conn.capture_active.store(false, Ordering::Release);
                }
            }
            let details = serde_json::json!({
                "stage": if topic == "system/heartbeat" {"heartbeat"} else if topic == "widget/data" {"widget"}
                    else if topic == "app/snapshot" {"app_snapshot"} else if live_frame {"live"} else if bulk_frame {"bulk"} else {"control"},
                "generation": conn.connection_id, "bytes": bytes.len(),
                "writtenBytes": failure_progress.map(|p| p.0),
                "retries": failure_progress.map(|p| p.1),
                "errorKind": failure_progress.and_then(|p| p.2).unwrap_or("write_progress_unknown"),
                "osError": failure_progress.and_then(|p| p.3),
                "elapsedMs": write_started.elapsed().as_millis(),
                "connectedAfter": keep_connection,
                "reason": if keep_connection && audio_line_discarded {"audio_partial_line_discarded"}
                    else if keep_connection {"zero_progress_transient"} else {"hard_or_partial_or_unknown_write"}
            });
            transfer_log::record("connection", "serial_write_failed", details.clone());
            crate::realtime_chat_log::record("", "serial_write_failed", details);
            if !keep_connection {
                conn.connected = false;
                conn.cancel_reader.store(true,Ordering::Release);
            }
            cache_usb_status(&self.status_snapshot, Some(conn));
            return Err(error);
        }

        if let Ok(mut tx) = self.tx_health.lock() {
            tx.progress();
        }
        if topic=="asset/activate" { self.activation_update(|t|t.write_completed()); }
        {
            let mut scope = self.follow_scope.lock().map_err(|_| "follow scope unavailable")?;
            if let Some(scope) = scope.as_mut().filter(|s| s.generation == conn.connection_id && s.board == conn.board_device_id) {
                if next_follow.is_some() { scope.submitted = true; }
                if topic == "session/current" {
                    scope.session = payload["sessionId"].as_str().filter(|id| !id.is_empty() && *id != "auto").map(str::to_owned);
                }
            }
        }
        drop(pixel_wire_guard);
        drop(connection_guard);
        drop(_admission);
        drop(_wire);
        if let Some(sink)=bubble_sink {for event in bubble_events {sink(event);}}

        Ok(())
    }

    /// Flush the writer
    pub fn flush(&self) -> Result<(), String> {
        let mut conn = self.connection.lock().map_err(|e| e.to_string())?;
        let conn = conn.as_mut().ok_or("Not connected")?;
        flush_serial_writer(conn.writer.as_mut())
            .map_err(|e| format!("Flush failed: {}", e))
    }

    pub fn query_diagnostics(
        &self,
        expected_board_device_id: &str,
    ) -> Result<serde_json::Value, String> {
        let result=self.send_device_request_and_wait(
            expected_board_device_id,
            "diagnostics/query",
            "diagnostics/status",
        )?;
        if let Some(failure)=result["runtime"].get("wasmLastFailure") {
            transfer_log::record_runtime_failure(failure);
        }
        Ok(result)
    }

    pub(crate) fn bluetooth_keyboard_config(
        &self,
        board: &str,
        connection_id: u64,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        if connection_id == 0 ||
            self.link_status().capabilities["bluetoothKeyboardConfig"] != "p4-ble-keyboard-config-v1"
        {
            return Err("当前设备固件不支持蓝牙键盘配置".into());
        }
        let _guard = self.asset_transfer_guard.try_lock()
            .map_err(|_| "设备正在传输资源，请稍后重试")?;
        self.send_device_payload_and_wait_scoped(
            board, Some(connection_id), "keyboard/config", "keyboard/config-state", payload,
        )
    }

    pub fn query_button_config(
        &self,
        expected_board_device_id: &str,
    ) -> Result<serde_json::Value, String> {
        self.with_asset_transfer_guard(|| {
            self.send_device_request_and_wait(
                expected_board_device_id,
                "input/config-query",
                "input/config-state",
            )
        })
    }

    pub(crate) fn transfer_in_progress(&self) -> bool {
        self.asset_transfer_guard.try_lock().is_err()
    }

    pub(crate) fn with_asset_transfer_guard<T>(
        &self,
        operation: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let _transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|error| error.to_string())?;
        operation()
    }

    pub fn reset_input_config(
        &self,
        expected_board_device_id: &str,
    ) -> Result<serde_json::Value, String> {
        self.send_device_request_and_wait(
            expected_board_device_id,
            "system/reset-inputs",
            "diagnostics/action",
        )
    }

    pub fn reboot_device(
        &self,
        expected_board_device_id: &str,
    ) -> Result<serde_json::Value, String> {
        self.send_device_request_and_wait(
            expected_board_device_id,
            "system/reboot",
            "diagnostics/action",
        )
    }

    pub fn query_widget_inventory(
        &self,
        expected_board_device_id: &str,
    ) -> Result<serde_json::Value, String> {
        self.wait_for_wake_save()?;
        let _transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|error| error.to_string())?;
        let (status, generation) = self.connected_link_snapshot(expected_board_device_id)?;
        ensure_widget_inventory_supported(&status)?;
        if status.transport != "usb" {
            return self.send_device_payload_and_wait_scoped(
                expected_board_device_id, Some(generation), "widget/list", "widget/inventory",
                serde_json::json!({}),
            );
        }
        self.read_usb_inventory(&status, generation, P4_DEVICE_RESPONSE_TIMEOUT)
    }

    fn background_program_supported(&self,board:&str)->Result<(),String>{
        let status=self.connected_link_status(board)?;
        if status.runtime!="esp-p4"||!crate::app_program_background::supported(&status.capabilities){
            return Err("当前设备未开放后台程序管理，未更改程序状态".into());
        }
        Ok(())
    }

    pub fn query_background_programs(&self,board:&str)->Result<crate::app_program_background::Snapshot,String>{
        let _guard=self.asset_transfer_guard.try_lock().map_err(|_|"设备传输忙，未查询后台程序")?;
        self.background_program_supported(board)?;
        let reply=self.send_device_request_and_wait(board,"widget/program-query","widget/program-status")?;
        crate::app_program_background::snapshot(&reply,board,None)
    }

    pub fn start_background_program(&self,board:&str,id:&str)->Result<crate::app_program_background::Outcome,String>{
        if !crate::app_program_background::valid_widget_id(id){return Err("组件 ID 无效，未启动程序".into());}
        let _guard=self.asset_transfer_guard.try_lock().map_err(|_|"设备传输忙，未启动后台程序")?;
        self.background_program_supported(board)?;
        // Inventory verifies installed resources. Never derive native checksums
        // from a local preview/version or a differently formatted JSON file.
        let inventory=self.send_device_request_and_wait(board,"widget/list","widget/inventory")?;
        if inventory["boardDeviceId"]!=board||inventory["ok"]!=true||inventory["complete"]!=true||inventory["recoveryBlocked"]!=false
            ||!inventory["items"].as_array().is_some_and(|rows|{
                inventory["maxInstalled"].as_u64().is_some_and(|limit| rows.len() as u64 <= limit)
                    && rows.iter().any(|row|row["id"]==id)
            }){
            return Err("设备组件清单尚未确认，未启动程序，已有数据保留".into());
        }
        let inspected=self.send_device_payload_and_wait(board,"widget/program-inspect","widget/program-status",serde_json::json!({"widgetId":id}))?;
        let content=crate::app_program_background::installed(&inspected,board,id)?;
        let payload=crate::app_program_background::start_payload(&content);
        // Exactly one mutation submission. A lost/invalid/negative reply is
        // conservative unknown, never a second start or rollback/reset.
        Ok(match self.send_device_payload_and_wait(board,"widget/program-start","widget/program-status",payload){
            Ok(reply)=>crate::app_program_background::Outcome::started(&reply,board,&content),
            Err(_)=>crate::app_program_background::Outcome::unknown(),
        })
    }

    pub fn stop_background_program(&self,board:&str,id:&str,boot_id:&str,registration:&str)->Result<crate::app_program_background::Outcome,String>{
        if !crate::app_program_background::valid_widget_id(id){return Err("组件 ID 无效，未停止程序".into());}
        let payload=crate::app_program_background::stop_payload(id,boot_id,registration)?;
        crate::program_autostart::native::suppress_now(board,boot_id);
        let _guard=self.asset_transfer_guard.try_lock().map_err(|_|"设备传输忙，未停止后台程序")?;
        self.background_program_supported(board)?;
        // Never replace the user's observed owner with a newly queried serial.
        Ok(match self.send_device_payload_and_wait(board,"widget/program-stop","widget/program-status",payload){
            Ok(reply)=>crate::app_program_background::Outcome::stopped(&reply,board,id,boot_id,registration),
            Err(_)=>crate::app_program_background::Outcome::unknown(),
        })
    }

    fn send_device_request_and_wait(
        &self,
        expected_board_device_id: &str,
        request_topic: &str,
        response_topic: &str,
    ) -> Result<serde_json::Value, String> {
        self.send_device_payload_and_wait(expected_board_device_id,request_topic,response_topic,serde_json::json!({}))
    }

    pub fn activate_installed_widget(&self,board:&str,widget_id:&str,show:bool)->Result<serde_json::Value,String>{
        if !crate::component_extension::valid_id(widget_id){return Err("组件 ID 无效，未打开".into());}
        let _guard=self.asset_transfer_guard.try_lock().map_err(|_|"设备传输忙，未切换组件")?;
        let status=self.connected_link_status(board)?;
        if status.capabilities["widgetActivation"]!="p4-widget-activation-v1"{return Err("设备不支持直接打开已安装组件，请先升级固件；未覆盖安装".into());}
        self.send_device_payload_and_wait(board,"widget/activate","protocol/ack",serde_json::json!({"widgetId":widget_id,"show":show}))
    }

    pub fn get_wasm_config_slots(
        &self,
        expected_board_device_id: Option<&str>,
        widget_id: &str,
        slots: &[u8],
    ) -> Result<std::collections::BTreeMap<String, String>, String> {
        if !crate::component_extension::valid_id(widget_id) {
            return Err("组件 ID 无效".into());
        }
        let status = self.link_status();
        if !status.connected {
            return Err("USB 设备未连接".into());
        }
        if status.capabilities["widgetWasmConfig"] != crate::wasm_config::ENGINE {
            return Err("当前设备固件暂不支持组件详情页配置同步".into());
        }
        let board = expected_board_device_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or(status.board_device_id.as_str());
        let reply = self.send_device_payload_and_wait(
            board,
            "component/config-get",
            "component/config-state",
            serde_json::json!({ "widgetId": widget_id, "slots": slots }),
        )?;
        if reply["ok"] != true {
            return Err("设备读取组件配置失败".into());
        }
        let mut out = std::collections::BTreeMap::new();
        if let Some(map) = reply["slots"].as_object() {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    out.insert(k.clone(), s.to_owned());
                }
            }
        }
        Ok(out)
    }

    pub fn set_wasm_config_slots(
        &self,
        expected_board_device_id: Option<&str>,
        widget_id: &str,
        slots: &std::collections::BTreeMap<String, String>,
    ) -> Result<(), String> {
        if !crate::component_extension::valid_id(widget_id) {
            return Err("组件 ID 无效".into());
        }
        let entries = crate::wasm_config::validate_slot_map(slots)?;
        let status = self.link_status();
        if !status.connected {
            return Err("USB 设备未连接".into());
        }
        if status.capabilities["widgetWasmConfig"] != crate::wasm_config::ENGINE {
            return Err("当前设备固件暂不支持组件详情页配置同步".into());
        }
        let board = expected_board_device_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or(status.board_device_id.as_str());
        let wire_slots: Vec<serde_json::Value> = entries
            .into_iter()
            .map(|(slot, value)| serde_json::json!({ "slot": slot, "value": value }))
            .collect();
        let reply = self.send_device_payload_and_wait(
            board,
            "component/config-set",
            "component/config-result",
            serde_json::json!({ "widgetId": widget_id, "slots": wire_slots }),
        )?;
        if reply["ok"] != true {
            return Err("设备写入组件配置失败".into());
        }
        Ok(())
    }

    pub fn set_bubble_opacity(&self, expected_board_device_id: Option<&str>, opacity: u8) -> Result<u8, String> {
        let status = self.link_status();
        if !status.connected {
            return Err("设备未连接，无法设置气泡透明度".to_string());
        }
        if status.capabilities["bubbleOpacity"] != "p4-bubble-opacity-v1" {
            return Err("当前设备固件暂不支持气泡背景透明度调节".to_string());
        }
        let board = expected_board_device_id
            .filter(|id| !id.trim().is_empty())
            .unwrap_or(status.board_device_id.as_str());
        let ack = self.send_device_payload_and_wait(
            board,
            "ui/bubble-opacity",
            "protocol/ack",
            serde_json::json!({ "opacity": opacity }),
        )?;
        if ack["ok"] != true {
            let detail = ack["message"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or("设备未能保存气泡背景透明度");
            return Err(detail.to_string());
        }
        if let Ok(mut guard) = self.connection.lock() {
            if let Some(c) = guard.as_mut() {
                if c.connected && c.board_device_id == board {
                    if let Some(obj) = c.capabilities.as_object_mut() {
                        obj.insert("bubbleOpacityValue".into(), serde_json::json!(opacity));
                    }
                    cache_usb_status(&self.status_snapshot, Some(c));
                }
            }
        }
        Ok(opacity)
    }

    fn send_device_payload_and_wait(&self,expected_board_device_id:&str,request_topic:&str,response_topic:&str,payload:serde_json::Value)->Result<serde_json::Value,String>{
        self.send_device_payload_and_wait_scoped(expected_board_device_id, None, request_topic, response_topic, payload)
    }

    pub(crate) fn realtime_page(&self, board: &str, generation: u64) -> Result<serde_json::Value, String> {
        self.send_device_payload_and_wait_until(board, Some(generation), "diagnostics/query",
            "diagnostics/status", serde_json::json!({"pageOnly": true}),
            Some(Instant::now() + Duration::from_millis(1200)))
    }

    pub(crate) fn follow_observation(&self, board: &str, generation: u64) -> Result<serde_json::Value, String> {
        self.send_device_payload_and_wait_scoped(board, Some(generation), "diagnostics/query",
            "diagnostics/status", serde_json::json!({"followOnly": true}))
    }

    pub(crate) fn test_message_exchange(&self, board: &str, connection: u64, payload: serde_json::Value) -> Result<serde_json::Value, String> {
        self.send_device_payload_and_wait_scoped(board, Some(connection), "ui/test-message", "ui/test-message/status", payload)
    }

    fn send_device_payload_and_wait_scoped(
        &self,
        expected_board_device_id: &str,
        connection_id: Option<u64>,
        request_topic: &str,
        response_topic: &str,
        payload: serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        self.send_device_payload_and_wait_until(expected_board_device_id, connection_id,
            request_topic, response_topic, payload, None)
    }

    fn send_device_payload_and_wait_until(
        &self,
        expected_board_device_id: &str,
        connection_id: Option<u64>,
        request_topic: &str,
        response_topic: &str,
        payload: serde_json::Value,
        deadline: Option<Instant>,
    ) -> Result<serde_json::Value, String> {
        let response = self.exchange_device_payload_until(expected_board_device_id, connection_id,
            request_topic, response_topic, payload, deadline)?;
        if response.get("ok").and_then(|value| value.as_bool()) == Some(false) {
            return Err(response
                .get("message")
                .or_else(|| response.get("error"))
                .and_then(|value| value.as_str())
                .unwrap_or("device rejected the request")
                .to_string());
        }
        Ok(response)
    }

    // Preserve the full negative receipt for settings that must distinguish
    // definite rejection from a lost ACK. Other callers retain their errors.
    fn exchange_device_payload_until(
        &self,
        expected_board_device_id: &str,
        connection_id: Option<u64>,
        request_topic: &str,
        response_topic: &str,
        mut payload: serde_json::Value,
        deadline: Option<Instant>,
    ) -> Result<serde_json::Value, String> {
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(format!("device response timed out for {request_topic}"));
        }
        let expected_board_device_id = validate_expected_board_device_id(expected_board_device_id)?;
        let request_id = format!("device-request-{}", uuid::Uuid::new_v4());
        payload["requestId"]=request_id.clone().into();
        let (sender, receiver) = mpsc::channel();
        self.device_response_waiters
            .lock()
            .map_err(|error| error.to_string())?
            .push(DeviceResponseWaiter {
                request_id: request_id.clone(),
                response_topic: response_topic.to_string(),
                sender,
            });
        let sent = if request_topic == "speech/text" && response_topic == "protocol/ack" {
            self.send_inner_admitted(request_topic, &payload, true, Some(expected_board_device_id),
                connection_id, None, None, true)
        } else {
            self.send_inner(request_topic, &payload, true, Some(expected_board_device_id), connection_id, None)
        };
        if let Err(error) = sent {
            self.remove_device_response_waiter(&request_id, response_topic);
            return Err(error);
        }
        let is_ble = connection_id.is_some_and(crate::ble_transport::is_ble_generation)
            || (!self.status().connected && self.ble_status().connected);
        let timeout = if is_ble && request_topic == "resources/bubble-font" {
            Duration::from_secs(12)
        } else {
            P4_DEVICE_RESPONSE_TIMEOUT
        };
        let remaining = deadline.map_or(timeout, |end| timeout.min(end.saturating_duration_since(Instant::now())));
        let response = receiver
            .recv_timeout(remaining)
            .map_err(|_| {
                self.remove_device_response_waiter(&request_id, response_topic);
                format!("device response timed out for {request_topic}")
            })?;
        let response_board_device_id = response
            .get("boardDeviceId")
            .and_then(|value| value.as_str())
            .unwrap_or_default();
        if !response_board_device_id.is_empty()
            && response_board_device_id != expected_board_device_id
        {
            return Err(format!(
                "device response board mismatch: expected {expected_board_device_id}, got {response_board_device_id}"
            ));
        }
        Ok(response)
    }

    pub(crate) fn lan_trust_request(
        &self, board: &str, connection_id: u64, proof: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        let payload = match proof {
            Some(proof) => serde_json::json!({"proof": proof}),
            None => serde_json::json!({}),
        };
        self.send_device_payload_and_wait_scoped(
            board, Some(connection_id), "lan/trust", "lan/trust-status", payload,
        )
    }

    pub(crate) fn ensure_bubble_font(&self, board: &str, connection: &str) -> Result<(), String> {
        let status = self.connected_link_status(board)?;
        let generation = connection.parse::<u64>().ok().filter(|n| *n != 0)
            .ok_or("设备连接标识无效。")?;
        if status.connection_id != connection || !crate::shared_font::supports(&status.firmware) {
            return Err("设备或固件版本已变化。".into());
        }
        let is_ble = status.transport == "ble" || crate::ble_transport::is_ble_generation(generation);
        if is_ble && status.capabilities["bleBubbleFont"] != true {
            return Err("当前固件不支持通过蓝牙同步抗锯齿字库，请通过 USB 连接一次完成字库写入。".into());
        }
        let _ble_bulk = BleBulkGuard::acquire(&self.ble_bulk_active, is_ble);
        crate::shared_font::ensure_with_stream(board, |payload| self.send_device_payload_and_wait_scoped(
            board, Some(generation), "resources/bubble-font", "resources/bubble-font/status", payload),
            None, Some(&self.asset_transfer_guard), || {
                if self.connected_link_status(board)?.connection_id != connection {
                    return Err("设备连接已变化。".into());
                }
                Ok(())
            })
    }

    pub(crate) fn service_image_request(&self,board:&str,connection:u64,payload:serde_json::Value)->Result<serde_json::Value,String>{
        if self.link_status().capabilities["widgetServiceBridge"]!="p4-service-bridge-v1"{return Err("设备未声明服务桥图片能力".into());}
        if self.media_requests_pending.load(Ordering::Acquire)>0{return Err("音频传输优先，图片稍后更新".into());}
        let _guard=self.asset_transfer_guard.try_lock().map_err(|_|"资源传输繁忙，图片稍后更新")?;
        self.send_device_payload_and_wait_scoped(board,Some(connection),"app/image","protocol/ack",payload)
    }

    pub(crate) fn media_request(&self, board: &str, topic: &str, payload: serde_json::Value) -> Result<serde_json::Value,String> {
        self.media_request_scoped(board,None,topic,payload,false,None)
    }
    #[allow(dead_code)]
    pub(crate) fn media_request_for_connection(&self, board:&str, generation:u64, topic:&str, payload:serde_json::Value)->Result<serde_json::Value,String> {
        if generation==0 {return Err("invalid radio connection scope".into());}
        self.media_request_scoped(board,Some(generation),topic,payload,false,None)
    }
    /// Return a correlated status even when the device rejected the command.
    /// Callers must validate typed terminal evidence; this is never a success ACK.
    pub(crate) fn media_status_for_boot(&self,board:&str,generation:u64,boot:&str,topic:&str,payload:serde_json::Value)->Result<serde_json::Value,String>{
        if generation==0 || boot.is_empty() {return Err("invalid radio connection scope".into());}
        let response=self.media_request_scoped(board,Some(generation),topic,payload,true,Some(boot))?;
        let (current,live)=self.connected_link_snapshot(board)?;
        if current.boot_id!=boot || live!=generation {return Err("设备媒体连接已变化".into());}
        Ok(response)
    }
    fn media_request_scoped(&self, board:&str, generation:Option<u64>, topic:&str, mut payload:serde_json::Value, return_rejection:bool, expected_boot:Option<&str>)->Result<serde_json::Value,String> {
        let _priority = media_arbitration::PendingMedia::new(&self.media_requests_pending);
        let started = Instant::now();
        let guard = media_arbitration::acquire(&self.asset_transfer_guard, media_arbitration::WAIT_BUDGET);
        if started.elapsed() >= Duration::from_millis(2) || guard.is_err() {
            crate::realtime_chat_log::record("", "music_transport", serde_json::json!({
                "stage":"lock_wait", "elapsedMs":started.elapsed().as_millis(), "ok":guard.is_ok()
            }));
        }
        let _guard = guard?;
        let request_id=format!("media-{}",uuid::Uuid::new_v4());
        let (sender,receiver)=mpsc::channel();
        payload["requestId"]=serde_json::json!(request_id);
        self.device_response_waiters.lock().map_err(|_|"音乐回执队列不可用")?.push(DeviceResponseWaiter{request_id:request_id.clone(),response_topic:"media/status".into(),sender});
        if let Err(e)=self.send_inner_for_boot(topic,&payload,true,Some(board),generation,None,None,false,expected_boot) {self.remove_device_response_waiter(&request_id,"media/status");return Err(e);}
        #[cfg(test)] let write_ms=started.elapsed().as_millis();
        let result=receiver.recv_timeout(Duration::from_secs(3));
        if started.elapsed() >= Duration::from_millis(150) || result.is_err() {
            crate::realtime_chat_log::record("", "music_transport", serde_json::json!({
                "stage":"response", "elapsedMs":started.elapsed().as_millis(), "ok":result.is_ok()
            }));
        }
        #[cfg(test)] if started.elapsed() >= Duration::from_millis(150) || result.is_err() || topic=="media/chunk" && payload["seq"].as_u64().is_some_and(|n|n<8) {eprintln!("media timing: topic={topic}, writeMs={write_ms}, totalMs={}, ok={}",started.elapsed().as_millis(),result.is_ok());}
        self.remove_device_response_waiter(&request_id,"media/status");
        let response=result.map_err(|_|"设备音乐响应超时，请检查连接及固件")?;
        if response["ok"]!=true {
            let message=response["message"].as_str().unwrap_or("设备拒绝音乐指令");
            let operation=match topic {"media/begin"=>"begin","media/chunk"=>"chunk","media/query"=>"query","media/stop"=>"stop","media/library"=>"library",_=>"other"};
            crate::realtime_chat_log::record("", "media_device_rejected", serde_json::json!({
                "stage":operation,"reason":media_arbitration::rejection_category(message),
                "seq":payload["seq"].as_u64(),"bufferedMs":response["bufferedMs"].as_u64(),
                "state":match response["state"].as_str(){Some(s @ ("idle"|"ended"|"error"|"interrupted"|"playing"|"buffering"|"paused"))=>s,_=>"unknown"},
                "count":match response["sessionId"].as_str(){Some("")=>0,Some(_)=>1,None=>2}
            }));
            if !return_rejection { return Err(message.into()); }
        }
        Ok(response)
    }

    fn remove_device_response_waiter(&self, request_id: &str, response_topic: &str) {
        if let Ok(mut waiters) = self.device_response_waiters.lock() {
            waiters.retain(|waiter| {
                waiter.request_id != request_id || waiter.response_topic != response_topic
            });
        }
    }

    fn query_firmware_status(
        &self,
        expected_board_device_id: &str,
        expected_connection_id: u64,
    ) -> Result<serde_json::Value, String> {
        self.query_firmware_status_until(expected_board_device_id, expected_connection_id, None)
    }

    fn query_firmware_status_until(
        &self,
        expected_board_device_id: &str,
        expected_connection_id: u64,
        deadline: Option<Instant>,
    ) -> Result<serde_json::Value, String> {
        if deadline.is_some_and(|end| Instant::now() >= end) {
            return Err("firmware status query timed out".into());
        }
        let request_id = format!("firmware-status-{}", uuid::Uuid::new_v4());
        let (sender, receiver) = mpsc::channel();
        self.firmware_status_waiters
            .lock()
            .map_err(|error| error.to_string())?
            .push(FirmwareStatusWaiter {
                request_id: request_id.clone(),
                sender,
            });
        if let Err(error) = self.send_firmware_to_board(
            expected_board_device_id,
            expected_connection_id,
            "firmware/query",
            &serde_json::json!({ "requestId": request_id }),
        ) {
            self.remove_firmware_status_waiter(&request_id);
            return Err(error);
        }
        let remaining = deadline.map_or(P4_FIRMWARE_STATUS_TIMEOUT, |end|
            P4_FIRMWARE_STATUS_TIMEOUT.min(end.saturating_duration_since(Instant::now())));
        receiver
            .recv_timeout(remaining)
            .map_err(|_| {
                self.remove_firmware_status_waiter(&request_id);
                "firmware status query timed out".to_string()
            })
    }

    fn remove_firmware_status_waiter(&self, request_id: &str) {
        if let Ok(mut waiters) = self.firmware_status_waiters.lock() {
            waiters.retain(|waiter| waiter.request_id != request_id);
        }
    }

    fn ensure_firmware_transfer_idle(status: &serde_json::Value) -> Result<(), String> {
        match status.get("active").and_then(serde_json::Value::as_bool) {
            Some(false) if status["pendingVerify"] == true =>
                Err("running firmware is still pending validation".into()),
            Some(false) => Ok(()),
            Some(true) => Err("firmware transfer already active; no automatic abort or restart; read-only reconciliation required".into()),
            None => Err("firmware transfer state unknown; no mutation submitted".into()),
        }
    }

    pub(crate) fn firmware_chip_target(&self, expected_board_device_id: &str) -> Result<P4ChipTarget, String> {
        let (status, connection_id) = self.connected_board_snapshot(expected_board_device_id)?;
        if status.capabilities.pointer("/firmwareUpdate/chipRevision").is_some() {
            return chip_target_from_device(&status.capabilities, None);
        }
        let diagnostics = self.query_diagnostics(expected_board_device_id)?;
        let (_, current_connection_id) = self.connected_board_snapshot(expected_board_device_id)?;
        if current_connection_id != connection_id {
            return Err("USB 设备连接已切换".into());
        }
        chip_target_from_device(&status.capabilities, Some(&diagnostics))
    }

    pub fn update_firmware<F, R>(
        &self,
        firmware_path: &Path,
        expected_board_device_id: &str,
        expected_connection_id: Option<&str>,
        confirmed_board_model: Option<&str>,
        rollback_directory: Option<&Path>,
        on_progress: F,
        mut reconnect: R,
    ) -> Result<FirmwareUpdateResult, String>
    where
        F: Fn(u64, u64, &str),
        R: FnMut(Instant) -> Result<(), String>,
    {
        let mut ota_diagnostic = firmware_diagnostics::Diagnostic::new(false, record_firmware_failure_snapshot);
        let expected_board_device_id =
            validate_expected_board_device_id(expected_board_device_id)?.to_string();
        let _reconnect_guard = self
            .firmware_reconnect_guard
            .lock()
            .map_err(|error| error.to_string())?;
        let _transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|error| error.to_string())?;
        let (status, firmware_connection_id) =
            self.connected_board_snapshot(&expected_board_device_id)?;
        if expected_connection_id.is_some_and(|id| id != status.connection_id) {
            return Err("USB 设备连接已切换".into());
        }
        if !status.runtime.eq_ignore_ascii_case("esp-p4") {
            return Err(format!(
                "firmware OTA is only supported by ESP32-P4, connected runtime is {}",
                status.runtime
            ));
        }
        // Validate the image before any abort, erase or upload side effect.
        let board = board_model_from_device(&status.capabilities, confirmed_board_model)?;
        let chip_target = self.firmware_chip_target(&expected_board_device_id)?;
        let (descriptor, firmware) = read_firmware_image(firmware_path, chip_target, board)?;
        ota_diagnostic.snapshot.total_bytes = descriptor.bytes;
        let digest = descriptor.sha256;
        let sha256 = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
        if let Some(directory) = rollback_directory {
            crate::firmware_rollback::ensure_allowed(directory, &expected_board_device_id, &digest)?;
        }
        let chip_range = firmware_chip_range(&firmware)?;
        // Capacity and idle must come from one observation on the same wire.
        // A second query adds a failure point on older firmware and can mix
        // capacity from one snapshot with the transfer state of another.
        let actual_ota_status = self.query_firmware_status(&expected_board_device_id, firmware_connection_id)?;
        Self::ensure_firmware_transfer_idle(&actual_ota_status)?;
        firmware_transaction::ensure_device_firmware_headroom(&actual_ota_status, firmware.len())?;
        let preferred_chunk_size =
            preferred_firmware_chunk_size(status.protocol_schema, &status.capabilities);
        let initial_chunk_size =
            initial_firmware_chunk_size(status.protocol_schema, preferred_chunk_size);
        // Never clear an unknown appearance transaction with a guessed ID.
        // firmware/begin remains authoritative about device resource ownership.
        let initial_diagnostics = self.query_diagnostics(&expected_board_device_id)?;
        let baseline_boot_count = initial_diagnostics
            .get("bootCount")
            .and_then(|value| value.as_u64())
            .ok_or("device diagnostics did not include bootCount")?;
        let initial_runtime = initial_diagnostics
            .get("runtime")
            .and_then(|value| value.as_object())
            .ok_or("device diagnostics did not include runtime")?;
        let original_version = initial_runtime
            .get("firmware")
            .and_then(|value| value.as_str())
            .unwrap_or(&status.firmware)
            .to_string();
        let original_partition = initial_runtime
            .get("runningPartition")
            .and_then(|value| value.as_str())
            .unwrap_or_default()
            .to_string();

        let transfer_id = format!("firmware-{}", uuid::Uuid::new_v4());
        let total_bytes = firmware.len() as u64;
        transfer_log::record(
            "firmware",
            "transaction_started",
            serde_json::json!({
                "transferId": transfer_id.as_str(),
                "boardDeviceId": expected_board_device_id.as_str(),
                "sourceFirmware": status.firmware.as_str(),
                "targetFirmware": descriptor.version.as_str(),
                "protocolSchema": status.protocol_schema,
                "initialChunkBytes": initial_chunk_size,
                "chunkBytes": preferred_chunk_size,
                "bytes": total_bytes,
            }),
        );
        on_progress(0, total_bytes, "begin");

        // An asynchronous hardware probe may now contradict a manual choice.
        let (current, generation) = self.connected_board_snapshot(&expected_board_device_id)?;
        if generation != firmware_connection_id || current.boot_id != status.boot_id
            || board_model_from_device(&current.capabilities, confirmed_board_model)? != board
        {
            return Err("USB 设备连接或板型已切换".into());
        }
        let binary_offered = firmware_upload::binary_offered(&status);
        // Enumeration only. Never open a second port to infer the active link.
        let fast_link = cfg!(target_os = "macos") && status.baud_rate == P4_UNIFIED_UART_BAUD
            && status.protocol_schema >= 6 && self.scan_devices().iter().any(|dev|
                dev.port_name == status.port_name && dev.vid == 0x1a86 && matches!(dev.pid, 0x55d3 | 0x55d4));
        let mut begin_payload = serde_json::json!({
            "transferId": transfer_id,
            "size": total_bytes,
            "sha256": sha256,
            "chipRevisionMin": chip_range.min,
            "chipRevisionMax": chip_range.max,
        });
        if binary_offered { begin_payload["binaryChunk"] = "p4-bin1".into(); }
        let erase_plan = firmware_upload::ErasePlan::request(&status, &mut begin_payload);
        ota_diagnostic.request(firmware_diagnostics::Phase::Begin, Some(0), 0, 0, 1);
        let begin_ack = self.begin_firmware_transfer(
            &expected_board_device_id,
            firmware_connection_id,
            &begin_payload,
            &transfer_id,
        )?;
        ota_diagnostic.ack(firmware_diagnostics::Phase::Begin, 0, 0);
        let target_partition = begin_ack
            .get("targetPartition")
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                "firmware begin acknowledgement did not include targetPartition".to_string()
            })?
            .to_string();

        let mut binary = binary_offered && begin_ack["binaryChunk"] == "p4-bin1";
        let erase_plan = erase_plan.confirmed(&begin_ack);
        let mut pacing = firmware_fast::Pacing::new(fast_link, binary);
        let mut timing = UploadTiming::default();
        let upload_started = Instant::now();
        let mut upload_attempts = 0usize;
        let mut upload_corruption_rejections = 0usize;
        let mut upload_fallbacks = 0usize;
        let transaction_attempt = 1usize;
        let transfer_result = (|| {
                let mut offset = 0usize;
                let mut sequence = 0u64;
                let mut chunk_size = initial_chunk_size;
                let mut successful_chunks_at_size = 0usize;
                while offset < firmware.len() {
                    let chunk_end = offset.saturating_add(chunk_size).min(firmware.len());
                    let chunk = &firmware[offset..chunk_end];
                    let received_bytes = chunk_end as u64;
                    let mut payload = serde_json::json!({
                        "transferId": transfer_id,
                        "seq": sequence,
                        "decodedSize": chunk.len(),
                    });
                    let mut chunk_result = Err(FirmwareCommandError::Send(
                        "firmware chunk was not attempted".to_string(),
                    ));
                    let mut fallback_size = None;
                    let mut retried_after_status = false;
                    let mut corruption_rejections = 0usize;
                    let mut resume_binary_on_ack = false;
                    for attempt in 1..=P4_FIRMWARE_CHUNK_MAX_ATTEMPTS {
                        let encoded = if binary {
                            Some(firmware_fast::encode(&transfer_id, sequence, chunk)?)
                        } else {
                            if payload.get("data").is_none() {
                                payload["data"] = base64::engine::general_purpose::STANDARD.encode(chunk).into();
                            }
                            None
                        };
                        let (slice_bytes, gap) = pacing.current();
                        let frame = ChunkFrame { binary: encoded.as_deref(), slice_bytes, gap };
                        upload_attempts += 1;
                        ota_diagnostic.request(firmware_diagnostics::Phase::Chunk, Some(sequence), offset as u64, received_bytes, attempt as u64);
                        chunk_result = self.send_firmware_command_and_wait(
                            &expected_board_device_id,
                            firmware_connection_id,
                            "firmware/chunk",
                            &payload,
                            &transfer_id,
                            "chunk",
                            sequence + 1,
                            received_bytes,
                            erase_plan.chunk_timeout(offset, chunk_end),
                            Some((frame, &mut timing)),
                        );
                        if chunk_result.is_ok() {
                            // Resume only after a direct ACK for the replacement
                            // JSON chunk. The slower pacing is permanent.
                            binary |= resume_binary_on_ack;
                            pacing.success();
                            ota_diagnostic.ack(firmware_diagnostics::Phase::Chunk, sequence + 1, received_bytes);
                            break;
                        }
                        // Fall back in this transaction only. An encoding change
                        // never authorizes replay of an unconfirmed write.
                        let was_binary = binary;
                        binary = false;
                        resume_binary_on_ack = false;
                        pacing.degrade();
                        if matches!(chunk_result, Err(FirmwareCommandError::Timeout { .. })) {
                            // Query the same physical session. An exact status
                            // can prove the chunk was applied or never arrived.
                            // Unknown progress never authorizes another write.
                            let observe = || self.query_firmware_status(&expected_board_device_id, firmware_connection_id);
                            // With a lost final LF the first read-only query can
                            // terminate the damaged frame. Never replay a write
                            // until we have positive evidence of unchanged state.
                            let observed = observe().or_else(|e| if was_binary && e.contains("timed out") {
                                observe()
                            } else { Err(e) });
                            if let Ok(status) = observed {
                                use firmware_transaction::FirmwareChunkProgress::*;
                                match firmware_transaction::firmware_chunk_progress(
                                    &status, &transfer_id, total_bytes, sequence, offset as u64, received_bytes,
                                ) {
                                    Applied => {
                                        transfer_log::record("firmware", "chunk_timeout_status_applied",
                                            serde_json::json!({"seq":sequence,"bytes":received_bytes}));
                                        ota_diagnostic.ack(firmware_diagnostics::Phase::Chunk, sequence + 1, received_bytes);
                                        chunk_result = Ok(status);
                                        break;
                                    }
                                    Unchanged if !retried_after_status && attempt < P4_FIRMWARE_CHUNK_MAX_ATTEMPTS => {
                                        retried_after_status = true;
                                        transfer_log::record("firmware", "chunk_timeout_status_retry",
                                            serde_json::json!({"seq":sequence,"bytes":offset}));
                                        continue;
                                    }
                                    _ => {}
                                }
                            }
                        }
                        if was_binary && matches!(&chunk_result,
                            Err(FirmwareCommandError::Rejected(message)) if message == "firmware chunk crc mismatch")
                            && attempt < P4_FIRMWARE_CHUNK_MAX_ATTEMPTS {
                            // The ACK validator proved zero bytes written for
                            // this sequence. Only the first CRC rejection can
                            // recover. A second fault locks the link to JSON.
                            upload_corruption_rejections += 1;
                            resume_binary_on_ack = upload_corruption_rejections == 1;
                            continue;
                        }
                        if matches!(
                            chunk_result.as_ref().unwrap_err(),
                            FirmwareCommandError::Rejected(message)
                                if message == "firmware chunk base64 mismatch"
                        ) {
                            upload_corruption_rejections += 1;
                            corruption_rejections += 1;
                            if corruption_rejections
                                >= P4_FIRMWARE_CORRUPTION_RETRIES_BEFORE_FALLBACK
                            {
                                if let Some(smaller_size) = firmware_corruption_fallback_size(
                                    chunk_size,
                                    chunk_result.as_ref().unwrap_err(),
                                ) {
                                    fallback_size = Some(smaller_size);
                                    upload_fallbacks += 1;
                                    eprintln!(
                                        "[usb-firmware-ota] repeated payload corruption at seq={sequence}; reducing decoded chunks from {chunk_size} to {smaller_size} bytes"
                                    );
                                    break;
                                }
                            }
                        }
                        eprintln!(
                            "[usb-firmware-ota] failed chunk seq={} attempt={}/{} error={}",
                            sequence,
                            attempt,
                            P4_FIRMWARE_CHUNK_MAX_ATTEMPTS,
                            chunk_result.as_ref().unwrap_err()
                        );
                        transfer_log::record(
                            "firmware",
                            "chunk_attempt_failed",
                            serde_json::json!({
                                "transferId": transfer_id.as_str(),
                                "transactionAttempt": transaction_attempt,
                                "seq": sequence,
                                "offset": offset,
                                "chunkBytes": chunk_size,
                                "attempt": attempt,
                                "error": chunk_result.as_ref().unwrap_err().to_string(),
                            }),
                        );
                        if !firmware_chunk_error_is_retryable(chunk_result.as_ref().unwrap_err()) {
                            break;
                        }
                        if attempt < P4_FIRMWARE_CHUNK_MAX_ATTEMPTS {
                            thread::sleep(P4_FIRMWARE_CHUNK_RETRY_DELAY);
                        }
                    }
                    if let Some(smaller_size) = fallback_size {
                        chunk_size = smaller_size;
                        successful_chunks_at_size = 0;
                        continue;
                    }
                    chunk_result.map_err(|error| {
                        format!(
                            "firmware upload failed at seq {sequence}, offset {offset}, chunk {chunk_size}: {error}"
                        )
                    })?;
                    on_progress(received_bytes, total_bytes, "upload");
                    offset = chunk_end;
                    sequence += 1;
                    successful_chunks_at_size += 1;
                    if let Some(larger_size) = firmware_recovery_chunk_size(
                        chunk_size,
                        preferred_chunk_size,
                        successful_chunks_at_size,
                    ) {
                        eprintln!(
                            "[usb-firmware-ota] serial link stable for {successful_chunks_at_size} chunks; restoring decoded chunks from {chunk_size} to {larger_size} bytes"
                        );
                        chunk_size = larger_size;
                        successful_chunks_at_size = 0;
                    }
                }
                Ok::<u64, String>(sequence)
        })();

        timing.record(upload_started.elapsed(), upload_attempts);
        let expected_next_sequence = match transfer_result {
            Ok(sequence) => {
                eprintln!(
                    "[usb-firmware-ota] upload complete transaction_attempt={} bytes={} chunks={} attempts={} corruption_rejections={} fallbacks={} elapsed_ms={}",
                    transaction_attempt,
                    total_bytes,
                    sequence,
                    upload_attempts,
                    upload_corruption_rejections,
                    upload_fallbacks,
                    upload_started.elapsed().as_millis()
                );
                sequence
            }
            Err(error) => {
                transfer_log::record(
                    "firmware",
                    "transaction_failed",
                    serde_json::json!({
                        "transferId": transfer_id.as_str(),
                        "error": error.as_str(),
                    }),
                );
                return Err(error);
            }
        };

        on_progress(total_bytes, total_bytes, "verify");
        let commit_payload = serde_json::json!({ "transferId": transfer_id });
        ota_diagnostic.request(firmware_diagnostics::Phase::Commit, Some(expected_next_sequence), total_bytes, total_bytes, 1);
        let commit = self.send_firmware_command_and_wait(
            &expected_board_device_id, firmware_connection_id, "firmware/commit",
            &commit_payload, &transfer_id, "commit", expected_next_sequence,
            total_bytes, P4_FIRMWARE_COMMIT_ACK_TIMEOUT, None,
        );
        let confirmed = match commit {
            Ok(ref ack) if ack["sha256"] == sha256 && ack["targetPartition"] == target_partition
                && ack["version"] == descriptor.version && ack["projectName"] == descriptor.project_name
                && ack["bytes"] == total_bytes => true,
            Err(FirmwareCommandError::Rejected(reason)) => return Err(format!("firmware commit failed: {reason}")),
            _ => false,
        };
        // Never replay a commit. A missing/malformed receipt needs stronger
        // proof than a version string. Older boards may lack that proof.
        if !confirmed {
            transfer_log::record("firmware", "commit_unconfirmed",
                serde_json::json!({"transferId": transfer_id.as_str()}));
            if status.boot_id.is_empty() || firmware[176..208].iter().all(|&v| v == 0)
                || actual_ota_status["nextPartition"]["label"] != target_partition
            {
                return Err(firmware_transaction::COMMIT_UNKNOWN.into());
            }
        }
        let _same_port_scope = OtaSerialRebindScope(&self.ota_serial_rebind);
        *self.ota_serial_rebind.lock().map_err(|e| e.to_string())? = OtaSerialRebind {
            original_generation: firmware_connection_id,
            rebound_generation: 0,
            binding: false,
        };
        if confirmed {
            ota_diagnostic.ack(firmware_diagnostics::Phase::Commit, expected_next_sequence, total_bytes);
            transfer_log::record("firmware", "commit_acknowledged",
                serde_json::json!({"transferId":transfer_id.as_str(),"attempt":1}));
        }
        if confirmed && firmware_upload::receipt_offered(&status) {
            // This is a best-effort notification after proof of commit.
            // No response is required. A lost receipt keeps the old timer.
            let receipt = serde_json::json!({
                "transferId": transfer_id, "sha256": sha256, "targetPartition": target_partition,
            });
            let sent = self.send_firmware_to_board(&expected_board_device_id, firmware_connection_id,
                "firmware/receipt", &receipt).is_ok();
            transfer_log::record("firmware", "commit_receipt", serde_json::json!({"ok":sent}));
            #[cfg(test)]
            eprintln!("[ota-metrics] receipt={sent}");
        }
        on_progress(total_bytes, total_bytes, "reboot");

        ota_diagnostic.snapshot.phase = firmware_diagnostics::Phase::Validate;
        ota_diagnostic.snapshot.stage = firmware_diagnostics::Stage::ValidateBoot;
        let (verified, verified_connection_id) = self.wait_for_firmware_validation(
            &expected_board_device_id,
            firmware_connection_id,
            !status.boot_id.is_empty() && status.capabilities["serialControlIntegrity"] == control_integrity::ENGINE,
            &descriptor.version,
            &target_partition,
            &original_version,
            &original_partition,
            baseline_boot_count,
            (!confirmed).then_some((status.boot_id.as_str(), &firmware[176..208])),
            &mut reconnect,
            &on_progress,
            total_bytes,
        )
        .map_err(|error| {
            if !confirmed {
                return firmware_transaction::COMMIT_UNKNOWN.to_owned();
            }
            if error == crate::firmware_rollback::ROLLED_BACK {
                if let Some(directory) = rollback_directory {
                    crate::firmware_rollback::record(directory, &expected_board_device_id, &digest);
                }
            }
            transfer_log::record(
                "firmware",
                "transaction_failed",
                serde_json::json!({
                    "transferId": transfer_id.as_str(),
                    "phase": "validate",
                    "error": error.as_str(),
                }),
            );
            error
        })?;

        transfer_log::record(
            "firmware",
            "transaction_committed",
            serde_json::json!({
                "transferId": transfer_id.as_str(),
                "version": descriptor.version.as_str(),
                "partition": verified.partition.as_str(),
                "bytes": total_bytes,
                "attempts": upload_attempts,
                "elapsedMs": upload_started.elapsed().as_millis(),
            }),
        );

        ota_diagnostic.finish(firmware_diagnostics::Outcome::Success);
        Ok(FirmwareUpdateResult {
            transfer_id,
            bytes: total_bytes,
            sha256,
            target_partition: verified.partition,
            version: descriptor.version,
            project_name: descriptor.project_name,
            connection_id: verified_connection_id.to_string(),
            image_state: verified.image_state,
            pending_reboot: false,
            font_sync_pending: false,
        })
    }

    fn connected_link_status(
        &self,
        expected_board_device_id: &str,
    ) -> Result<UsbConnectionStatus, String> {
        self.connected_link_snapshot(expected_board_device_id)
            .map(|(status, _)| status)
    }

    fn connected_link_snapshot(
        &self,
        expected_board_device_id: &str,
    ) -> Result<(UsbConnectionStatus, u64), String> {
        if self.status().connected {
            return self.connected_board_snapshot(expected_board_device_id);
        }
        let expected_board_device_id = validate_expected_board_device_id(expected_board_device_id)?;
        let ble = self.ble_status();
        let ble_gen = ble
            .connection_id
            .parse::<u64>()
            .ok()
            .filter(|g| crate::ble_transport::is_ble_generation(*g))
            .ok_or("USB is not connected")?;
        if !ble.connected {
            return Err("USB is not connected".to_string());
        }
        if ble.board_device_id != expected_board_device_id {
            return Err(format!(
                "connected BLE board changed: expected {expected_board_device_id}, got {}",
                if ble.board_device_id.is_empty() {
                    "<missing>"
                } else {
                    &ble.board_device_id
                }
            ));
        }
        Ok((ble, ble_gen))
    }

    fn connected_board_snapshot(
        &self,
        expected_board_device_id: &str,
    ) -> Result<(UsbConnectionStatus, u64), String> {
        let expected_board_device_id = validate_expected_board_device_id(expected_board_device_id)?;
        let conn = self.connection.lock().map_err(|error| error.to_string())?;
        let conn = conn.as_ref().ok_or("USB is not connected")?;
        if !conn.connected {
            return Err("USB connection is not active".to_string());
        }
        if conn.board_device_id != expected_board_device_id {
            return Err(format!(
                "connected USB board changed: expected {expected_board_device_id}, got {}",
                if conn.board_device_id.is_empty() {
                    "<missing>"
                } else {
                    &conn.board_device_id
                }
            ));
        }
        let connection_id = conn.connection_id;
        Ok((usb_connection_status(conn),connection_id))
    }

    fn ota_rebind_allowed(&self, generation: u64) -> bool {
        generation != 0 && self.ota_serial_rebind.lock().is_ok_and(|state|
            state.original_generation == generation && state.rebound_generation == 0)
    }

    fn firmware_validation_step(
        &self,
        policy: &mut firmware_validation::Policy,
        board: &str,
        started: Instant,
    ) -> Result<firmware_validation::Step, String> {
        use firmware_validation::{Link, Step};
        // HELLO handling holds this same dispatch lease. Check and retire a
        // stale generation atomically so a late rebind cannot lose its port
        // to the previous generation's failed diagnostics.
        let (_lease, mut connection) = self.inbound_owner.connection(&self.connection)?;
        let current = connection.as_mut().filter(|c|
            self.inbound_owner.is_current(c.connection_id) && !c.cancel_reader.load(Ordering::Acquire));
        let link = match current.as_ref() {
            Some(c) if c.board_device_id == board => {
                let ota = self.ota_serial_rebind.lock().map_err(|e| e.to_string())?;
                if ota.original_generation == c.connection_id && ota.binding {
                    Link::Binding(c.connection_id)
                } else if c.connected {
                    Link::Active(c.connection_id)
                } else {
                    Link::Offline
                }
            }
            _ => Link::Offline,
        };
        let step = policy.next(started.elapsed(), link);
        if step == Step::Reconnect {
            if let Some(c) = current {
                c.cancel_reader.store(true, Ordering::Release);
                self.inbound_owner.retire(c.connection_id);
                cache_usb_status(&self.status_snapshot, Some(c));
            }
        }
        Ok(step)
    }

    #[allow(clippy::too_many_arguments)]
    fn wait_for_firmware_validation<F, R>(
        &self,
        expected_board_device_id: &str,
        original_generation: u64,
        expects_offer: bool,
        expected_version: &str,
        expected_partition: &str,
        original_version: &str,
        original_partition: &str,
        baseline_boot_count: u64,
        unconfirmed: Option<(&str, &[u8])>,
        reconnect: &mut R,
        on_progress: &F,
        total_bytes: u64,
    ) -> Result<(VerifiedFirmware, u64), String>
    where
        F: Fn(u64, u64, &str),
        R: FnMut(Instant) -> Result<(), String>,
    {
        use firmware_validation::{Policy, Step};
        let started = Instant::now();
        let deadline = started + P4_FIRMWARE_RECONNECT_TIMEOUT;
        let mut policy = Policy::new(original_generation, expects_offer, P4_FIRMWARE_RECONNECT_TIMEOUT);
        let mut last_observation = "waiting for the device to reboot".to_string();
        let pause = || thread::sleep(Duration::from_millis(250)
            .min(deadline.saturating_duration_since(Instant::now())));
        while Instant::now() < deadline {
            let step = self.firmware_validation_step(&mut policy, expected_board_device_id, started)?;
            let (connection_id, include_memory) = match step {
                Step::Expired => break,
                Step::Wait => {
                    on_progress(total_bytes, total_bytes, "reboot");
                    pause();
                    continue;
                }
                Step::Reconnect => {
                    on_progress(total_bytes, total_bytes, "recover");
                    transfer_log::record("firmware", "validation_reconnect_started",
                        serde_json::json!({ "elapsedMs": started.elapsed().as_millis() }));
                    if let Err(error) = reconnect(deadline) {
                        transfer_log::record("firmware", "validation_reconnect_failed",
                            serde_json::json!({ "boardDeviceId": expected_board_device_id, "error": error.as_str() }));
                        last_observation = error;
                        pause();
                    }
                    // Re-sample the admitted board and generation, including
                    // after a physical port change, before sending any query.
                    continue;
                }
                Step::Health(id) => {
                    on_progress(total_bytes, total_bytes, "health");
                    let status = self.query_firmware_status_until(expected_board_device_id, id, Some(deadline));
                    if !self.inbound_owner.is_current(id) { continue; }
                    let image = status.as_ref().ok().and_then(|s| s["imageState"].as_str());
                    match policy.after_health(image) {
                        Step::Validate(id, memory) => (id, memory),
                        _ => {
                            last_observation = "new firmware is still pending validation".into();
                            thread::sleep(Duration::from_millis(500)
                                .min(deadline.saturating_duration_since(Instant::now())));
                            continue;
                        }
                    }
                }
                Step::Validate(id, memory) => (id, memory),
            };
            if Instant::now() >= deadline { break; }
            on_progress(total_bytes, total_bytes, "validate");
            let payload = if include_memory { serde_json::json!({"includeBootMemory": true}) }
                else { serde_json::json!({}) };
            let result = self.send_device_payload_and_wait_until(
                expected_board_device_id, Some(connection_id), "diagnostics/query",
                "diagnostics/status", payload, Some(deadline),
            );
            if !self.inbound_owner.is_current(connection_id) { continue; }
            match result {
                Ok(diagnostics) => {
                    if let Some(failure) = diagnostics["runtime"].get("wasmLastFailure") {
                        transfer_log::record_runtime_failure(failure);
                    }
                    match evaluate_firmware_validation(
                        &diagnostics,
                        expected_version,
                        expected_partition,
                        original_version,
                        original_partition,
                        baseline_boot_count,
                    ) {
                        Ok(Some(verified)) => {
                            if let Some((old_boot, elf)) = unconfirmed {
                                let identity = self.send_device_payload_and_wait_until(
                                    expected_board_device_id, Some(connection_id), "debug/identity",
                                    "debug/identity", serde_json::json!({}), Some(deadline),
                                )?;
                                if !firmware_transaction::matches_new_identity(&identity, expected_board_device_id, old_boot, elf)
                                    || !self.inbound_owner.is_current(connection_id)
                                {
                                    return Err(firmware_transaction::COMMIT_UNKNOWN.into());
                                }
                            }
                            {
                                let (_dispatch, mut conn) = self.inbound_owner.connection(&self.connection)?;
                                if Instant::now() >= deadline { break; }
                                let Some(c) = conn.as_mut().filter(|c|
                                    c.connected && !c.cancel_reader.load(Ordering::Acquire)
                                        && c.connection_id == connection_id && c.board_device_id == expected_board_device_id
                                        && self.inbound_owner.is_current(connection_id)) else { continue; };
                                // Diagnostics have proved the boot even if the new
                                // HELLO has not yet replaced cached metadata.
                                c.firmware = expected_version.to_owned();
                                cache_usb_status(&self.status_snapshot, Some(c));
                            }
                            transfer_log::record_ota_boot(&diagnostics, baseline_boot_count, started.elapsed());
                            return Ok((verified, connection_id));
                        }
                        Ok(None) => {
                            policy.pending();
                            last_observation = "new firmware is still pending validation".to_string();
                            transfer_log::record("firmware", "validation_pending", serde_json::json!({
                                "expectedVersion": expected_version,
                                "baselineBootCount": baseline_boot_count,
                            }));
                        }
                        Err(code) => {
                            transfer_log::record(
                                "firmware",
                                "validation_rejected",
                                serde_json::json!({
                                    "errorCode": code,
                                    "elapsedMs": started.elapsed().as_millis(),
                                    "bootCountDelta": diagnostics["bootCount"].as_u64()
                                        .and_then(|count| count.checked_sub(baseline_boot_count)),
                                    "resetReasonCode": diagnostics["lastResetReasonCode"].as_u64(),
                                }),
                            );
                            return Err(code.to_owned());
                        }
                    }
                }
                Err(error) => {
                    transfer_log::record("firmware", "validation_query_failed",
                        serde_json::json!({ "boardDeviceId": expected_board_device_id, "error": error.as_str() }));
                    last_observation = error;
                    policy.query_failed(include_memory);
                }
            }
            pause();
        }

        let error = format!(
            "timed out waiting for board {expected_board_device_id} to reconnect with firmware {expected_version} in imageState=valid: {last_observation}"
        );
        transfer_log::record(
            "firmware",
            "validation_timeout",
            serde_json::json!({
                "boardDeviceId": expected_board_device_id,
                "expectedVersion": expected_version,
                "lastObservation": last_observation.as_str(),
            }),
        );
        Err(error)
    }

    fn begin_firmware_transfer(
        &self, expected_board_device_id: &str, expected_connection_id: u64,
        begin_payload: &serde_json::Value, transfer_id: &str,
    ) -> Result<serde_json::Value, String> {
        self.begin_firmware_transfer_once(expected_board_device_id, expected_connection_id,
            begin_payload, transfer_id, firmware_begin_wait::BEGIN_ACK_TIMEOUT)
    }

    // Per-call timeout is a test seam, not a global override or retry policy.
    fn begin_firmware_transfer_once(
        &self, expected_board_device_id: &str, expected_connection_id: u64,
        begin_payload: &serde_json::Value, transfer_id: &str, timeout: Duration,
    ) -> Result<serde_json::Value, String> {
        self.send_firmware_command_and_wait(expected_board_device_id, expected_connection_id,
            "firmware/begin", begin_payload, transfer_id, "begin", 0, 0, timeout, None)
            .map_err(|error| format!("firmware begin failed: {error}; no replay or automatic abort; read-only reconciliation required"))
    }

    #[allow(clippy::too_many_arguments)]
    fn send_firmware_command_and_wait(
        &self,
        expected_board_device_id: &str,
        expected_connection_id: u64,
        topic: &str,
        payload: &serde_json::Value,
        transfer_id: &str,
        phase: &str,
        expected_next_sequence: u64,
        expected_received_bytes: u64,
        timeout: Duration,
        chunk: Option<(ChunkFrame<'_>, &mut UploadTiming)>,
    ) -> Result<serde_json::Value, FirmwareCommandError> {
        let mut diagnostic = firmware_diagnostics::Diagnostic::new(true, record_firmware_failure_snapshot);
        let diagnostic_phase = firmware_diagnostics::Phase::from_command(phase);
        let diagnostic_size = if diagnostic_phase == firmware_diagnostics::Phase::Chunk {
            payload.get("decodedSize").and_then(serde_json::Value::as_u64).unwrap_or(0)
        } else { 0 };
        diagnostic.request(diagnostic_phase,
            if diagnostic_phase == firmware_diagnostics::Phase::Chunk { expected_next_sequence.checked_sub(1) } else { Some(expected_next_sequence) },
            expected_received_bytes.saturating_sub(diagnostic_size), expected_received_bytes, 0);
        diagnostic.snapshot.stage = firmware_diagnostics::Stage::RegisterWaiter;
        let result = (|| {
        let receiver = self
            .register_firmware_ack_waiter(
                transfer_id,
                phase,
                expected_next_sequence,
                expected_received_bytes,
            )
            .map_err(FirmwareCommandError::Send)?;
        diagnostic.snapshot.stage = firmware_diagnostics::Stage::Write;
        let frame = chunk.as_ref().map(|(frame, _)| *frame);
        let started = Instant::now();
        let written = if let Some(frame) = frame {
            self.send_inner_admitted(topic, payload, true, Some(expected_board_device_id),
                Some(expected_connection_id), Some(frame), None, false)
        } else {
            self.send_firmware_to_board(expected_board_device_id, expected_connection_id, topic, payload)
        };
        if let Err(error) = written {
            self.remove_firmware_ack_waiter(
                transfer_id,
                phase,
                expected_next_sequence,
                expected_received_bytes,
            );
            return Err(FirmwareCommandError::Send(error));
        }
        let write_time = started.elapsed();
        let wait_started = Instant::now();
        diagnostic.snapshot.stage = firmware_diagnostics::Stage::WaitAck;
        let ack_result = if phase == "begin" {
            firmware_begin_wait::wait(&receiver, timeout,
                || self.inbound_owner.is_current(expected_connection_id))
                .map_err(|error| match error {
                    firmware_begin_wait::WaitError::Timeout => FirmwareCommandError::Timeout { phase: phase.to_string() },
                    firmware_begin_wait::WaitError::ConnectionChanged => FirmwareCommandError::Send(
                        "firmware begin connection retired before ACK; result unknown; no replay".into()),
                    firmware_begin_wait::WaitError::ChannelClosed => FirmwareCommandError::Send(
                        "firmware begin ACK channel closed; result unknown; no replay".into()),
                })
        } else {
            receiver.recv_timeout(timeout).map_err(|_| FirmwareCommandError::Timeout { phase: phase.to_string() })
        };
        if let Some((sent, timing)) = chunk {
            timing.observe(sent, write_time, wait_started.elapsed(), timeout);
        }
        let ack = ack_result.map_err(|error| {
            self.remove_firmware_ack_waiter(
                transfer_id, phase, expected_next_sequence, expected_received_bytes,
            );
            error
        })?;
        diagnostic.snapshot.stage = firmware_diagnostics::Stage::ValidateAck;
        match ack.get("ok").and_then(serde_json::Value::as_bool) {
            Some(true) => Ok(ack),
            Some(false) => {
                let message = ack.get("error").or_else(|| ack.get("message"))
                    .and_then(serde_json::Value::as_str).unwrap_or("device rejected firmware OTA command");
                let binary = frame.is_some_and(|f| f.binary.is_some());
                if matches!(message, "firmware chunk base64 mismatch" | "firmware chunk crc mismatch")
                    && (phase != "chunk" || !firmware_transaction::chunk_rejection_unapplied(
                        &ack, payload, expected_next_sequence, expected_received_bytes, binary))
                {
                    return Err(FirmwareCommandError::Send(
                        "firmware rejection does not prove unchanged progress; result unknown; no replay".into()));
                }
                Err(FirmwareCommandError::Rejected(message.to_string()))
            },
            // A malformed result is not a known NACK. In particular its free
            // text must never authorize a chunk replay or base64 downshift.
            None => Err(FirmwareCommandError::Send(
                format!("firmware {phase} acknowledgement has missing or invalid ok; result unknown; no replay"),
            )),
        }
        })();
        diagnostic.finish(match &result {
            Ok(_) => firmware_diagnostics::Outcome::Acknowledged,
            Err(FirmwareCommandError::Send(_)) => firmware_diagnostics::Outcome::SendError,
            Err(FirmwareCommandError::Timeout { .. }) => firmware_diagnostics::Outcome::AckTimeout,
            Err(FirmwareCommandError::Rejected(_)) => firmware_diagnostics::Outcome::Rejected,
        });
        result
    }

    fn register_firmware_ack_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        expected_next_sequence: u64,
        expected_received_bytes: u64,
    ) -> Result<mpsc::Receiver<serde_json::Value>, String> {
        let (sender, receiver) = mpsc::channel();
        let mut waiters = self
            .firmware_ack_waiters
            .lock()
            .map_err(|error| error.to_string())?;
        waiters.push(FirmwareAckWaiter {
            transfer_id: transfer_id.to_string(),
            phase: phase.to_string(),
            expected_next_sequence,
            expected_received_bytes,
            sender,
        });
        Ok(receiver)
    }

    fn remove_firmware_ack_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        expected_next_sequence: u64,
        expected_received_bytes: u64,
    ) {
        if let Ok(mut waiters) = self.firmware_ack_waiters.lock() {
            waiters.retain(|waiter| {
                waiter.transfer_id != transfer_id
                    || waiter.phase != phase
                    || waiter.expected_next_sequence != expected_next_sequence
                    || waiter.expected_received_bytes != expected_received_bytes
            });
        }
    }

    /// Send a state update to the device
    pub fn send_state(&self, source: &str, payload: &serde_json::Value) -> Result<(), String> {
        let topic = format!("state/{}", source);
        self.send(&topic, payload)
    }

    pub(crate) fn send_test_speech_confirmed(&self, board: &str, generation: u64, text: &str) -> Result<(), String> {
        let ack = self.send_device_payload_and_wait_scoped(board, Some(generation),
            "speech/text", "protocol/ack", serde_json::json!({"text": text}))
            .map_err(|_| "设备未确认测试消息，请查看桌宠屏幕。本次不会自动重发。")?;
        if ack["requestTopic"] != "speech/text" || ack["ok"] != true {
            return Err("设备未提供匹配的测试消息回执。".into());
        }
        Ok(())
    }

    pub(crate) fn send_test_speech_bound(&self, board: &str, generation: u64, text: &str) -> Result<(), String> {
        self.send_inner_admitted("speech/text", &serde_json::json!({"text": text}), true,
            Some(board), Some(generation), None, None, true)
    }

    /// Send a local test bubble under the current device follow scope.
    pub fn send_speech(&self, text: &str) -> Result<(), String> {
        let payload = serde_json::json!({"text": text});
        self.send_inner_admitted("speech/text", &payload, true, None, None, None, None, true)
    }

    /// Send a control command to the device
    pub fn send_command(&self, command: &str) -> Result<(), String> {
        let payload = serde_json::json!({"command": command});
        self.send("control/command", &payload)
    }

    /// Send asset_begin with ack - the unchecked `send_asset_begin` was
    /// removed 2026-06-01; the checked variant is the sole entry point.
    fn send_asset_begin_checked(&self, transfer_id: &str, total_bytes: u64) -> Result<(), String> {
        self.send_asset_begin_checked_with_raw_bytes(transfer_id, total_bytes, None, None)
    }

    fn send_asset_begin_checked_with_raw_bytes(
        &self,
        transfer_id: &str,
        total_bytes: u64,
        raw_bytes: Option<u64>,
        progress: Option<&dyn Fn(transaction_waiters::AssetPreparation)>,
    ) -> Result<(), String> {
        self.ensure_appearance_sync_not_cancelled(None)?;
        let mut payload = serde_json::json!({
            "transferId": transfer_id,
            "totalBytes": total_bytes,
        });
        if let Some(raw_bytes) = raw_bytes {
            payload["rawBytes"] = serde_json::Value::from(raw_bytes);
        }
        if progress.is_some() {
            payload["progressV1"] = serde_json::Value::Bool(true);
        }
        self.wait_asset_command_with_preparation(
            "asset/begin",
            &payload,
            transfer_id,
            "begin",
            None,
            None,
            ASSET_BEGIN_ACK_TIMEOUT,
            progress,
        )?;
        Ok(())
    }

    #[cfg(test)]
    fn best_effort_asset_abort(&self, transfer_id: &str) {
        let status = self.status();
        let needs_legacy_release = status.runtime.eq_ignore_ascii_case("esp-p4")
            && status
                .capabilities
                .get("transport")
                .and_then(|value| value.get("rawAssetChunks"))
                .and_then(|value| value.as_bool())
                != Some(true);
        transfer_log::record(
            "appearance",
            "abort_requested",
            serde_json::json!({
                "transferId": transfer_id,
                "legacyRelease": needs_legacy_release,
            }),
        );
        let _ = self.send(
            "asset/abort",
            &serde_json::json!({ "transferId": transfer_id }),
        );
        // Older P4 firmware predates asset/abort. Its zero-file patch commit
        // safely releases asset_transfer_active without switching the active
        // slot; never use this compatibility release on Linux boards because
        // they could apply a partially staged audio patch.
        if needs_legacy_release {
            let _ = self.send(
                "asset/patch-commit",
                &serde_json::json!({
                    "transferId": transfer_id,
                    "fileCount": 0,
                    "totalBytes": 0,
                }),
            );
        }
    }

    fn run_serial_asset_transaction<T, F>(
        &self,
        transfer_id: &str,
        operation: F,
    ) -> Result<T, String>
    where
        F: FnOnce() -> Result<T, String>,
    {
        let result = operation();
        if let Err(error) = &result {
            transfer_log::record(
                "appearance",
                "transaction_failed",
                serde_json::json!({
                    "transferId": transfer_id,
                    "error": error,
                }),
            );
            // A failed operation is not evidence that its last mutation failed.
            self.appearance_uncertain();
        }
        result
    }

    /// Send asset_chunk: a base64-encoded file chunk
    pub fn send_asset_chunk(
        &self,
        transfer_id: &str,
        path: &str,
        data_base64: &str,
        index: u32,
    ) -> Result<(), String> {
        let payload = serde_json::json!({
            "transferId": transfer_id,
            "path": path,
            "data": data_base64,
            "index": index.to_string()
        });
        self.send_no_flush("asset/chunk", &payload)
    }

    fn send_asset_chunk_checked(
        &self,
        transfer_id: &str,
        path: &str,
        data_base64: &str,
        decoded_size: usize,
        index: u32,
    ) -> Result<(), String> {
        let payload = serde_json::json!({
            "transferId": transfer_id,
            "path": path,
            "data": data_base64,
            "size": decoded_size,
            "index": index.to_string()
        });
        self.send_asset_command_and_wait(
            "asset/chunk",
            &payload,
            transfer_id,
            "chunk",
            Some(path),
            Some(index),
        )?;
        Ok(())
    }

    fn send_asset_raw_chunk_once(
        &self,
        transfer_id: &str,
        path: &str,
        chunk: &[u8],
        index: u32,
    ) -> Result<RawChunkTiming, String> {
        let phase = "raw-chunk";
        let ready_phase = "raw-ready";
        let (wait_for_ready, fast_control) = self.p4_raw_control_mode();
        #[cfg(target_os = "macos")]
        if chunk.len() > P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE && (!wait_for_ready || !fast_control) {
            return Err("设备高速形象接收能力已变化，已停止发送。".into());
        }
        let mut timing = RawChunkTiming::default();
        let receiver =
            self.register_asset_ack_waiter(transfer_id, phase, Some(path), Some(index))?;
        let ready_receiver = if wait_for_ready {
            Some(self.register_asset_ack_waiter(
                transfer_id,
                ready_phase,
                Some(path),
                Some(index),
            )?)
        } else {
            None
        };
        let chunk_checksum = asset_checksum_hex(chunk);
        let header = serde_json::json!({
            "topic": "asset/raw-chunk",
            "payload": {
                "transferId": transfer_id,
                "path": path,
                "size": chunk.len(),
                "checksum": chunk_checksum.as_str(),
                "index": index.to_string(),
            },
        });
        let mut line = serde_json::to_vec(&header).map_err(|error| error.to_string())?;
        line.push(b'\n');
        if !appearance_safety::valid_transfer_id(transfer_id){return Err("invalid appearance transferId".into());}
        let appearance=self.active_appearance_attempt()?.ok_or("appearance transaction owner required")?;
        let send_started=Instant::now();
        let mut ready_ack=None;
        let mut ready_elapsed_ms=0u128;
        let mut raw_write_elapsed_ms=0u128;
        let mut physical_header_submitted=false;
        let mut terminal_raw_proven=false;
        // Reserve only the physical stream across raw-ready. RX, lifecycle and
        // state queries remain free; no dispatch/connection lock waits for ACK.
        let wire=self.wire_guard.lock().map_err(|_|"USB wire owner unavailable")?;
        let send_result=(||{
            {
                let (_lease,mut slot)=self.appearance_admission(&appearance)?;
                let connection=slot.as_mut().ok_or("Not connected")?;
                self.ensure_wire_available(&connection.port_name,Some(&connection.board_device_id))?;
                appearance.before_mutation("asset/raw-chunk",transfer_id)?;
                let intent_started = Instant::now();
                appearance.raw_intent(&connection.port_name, self.raw_usb_identity(&connection.port_name),
                    connection.capabilities["debugBootId"].as_str())?;
                timing.intent = intent_started.elapsed();
                physical_header_submitted=true;
                let header_started = Instant::now();
                let _pause=SerialReaderPause::new(&self.serial_body_write_active);
                if let Err(error)=write_serial_bytes_paced(connection.writer.as_mut(),&line,
                    P4_CH343_SERIAL_WRITE_SLICE_BYTES,P4_CH343_SERIAL_WRITE_GAP){
                    connection.connected=false;connection.cancel_reader.store(true,Ordering::Release);
                    cache_usb_status(&self.status_snapshot,Some(connection));
                    return Err(format!("Raw asset paced header write failed: {error}"));
                }
                timing.header = header_started.elapsed();
            }
            if let Some(receiver)=ready_receiver.as_ref(){
                let ready_started = Instant::now();
                let ready=receiver.recv_timeout(P4_RAW_ASSET_ACK_TIMEOUT).map_err(|error|match error{
                    mpsc::RecvTimeoutError::Timeout=>format!("timed out waiting for raw P4 asset chunk readiness: transferId={transfer_id} path={path} index={index}"),
                    mpsc::RecvTimeoutError::Disconnected=>"P4 raw asset readiness channel closed".to_string(),
                })?;
                timing.ready_wait = ready_started.elapsed();
                let ok=ready.get("ok").and_then(|v|v.as_bool())==Some(true);
                // Legacy waiters may also match a response without an index.
                // Never let that authorize a binary body on the fast receiver.
                if ok && fast_control && !exact_raw_receipt(&ready, transfer_id, ready_phase, path, index) {
                    return Err("raw-ready receipt not exact".into());
                }
                ready_ack=Some(ready);ready_elapsed_ms=send_started.elapsed().as_millis();
                if !ok{
                    let ready=ready_ack.as_ref().ok_or("raw-ready receipt missing")?;
                    {
                        // This branch precedes every raw body write. Only an
                        // exact current typed idle proof can release raw-intent.
                        let (_lease,slot)=self.appearance_admission(&appearance)?;
                        let connection=slot.as_ref().ok_or("appearance connection missing")?;
                        let boot=connection.capabilities["debugBootId"].as_str().unwrap_or("");
                        if appearance_safety::raw_ready_rejected_idle(ready,transfer_id,path,index,&connection.board_device_id,boot){
                            appearance.raw_confirmed()?;
                            terminal_raw_proven=true; // Parser boundary only; NOT operation success.
                        }
                    }
                    transfer_log::record("appearance","raw_ready_rejected",serde_json::json!({
                        "errorCode":appearance_safety::raw_ready_error_code(ready),
                        "rawBoundaryProven":terminal_raw_proven,"rawBodyWritten":false,"index":index,
                    }));
                    return Err(format!("device rejected raw P4 asset chunk header: {}",appearance_safety::raw_ready_error_code(ready)));
                }
            }
            #[cfg(test)]
            if ready_ack.is_some() { lifecycle_safety_tests::after_raw_ready(); }
            // The body may have been prepared before reboot/cancellation. Its
            // own physical submission must linearize AFTER a fresh admission.
            let raw_started=Instant::now();
            {
                let (_lease,mut slot)=self.appearance_admission(&appearance)?;
                let connection=slot.as_mut().ok_or("Not connected")?;
                let _pause=SerialReaderPause::new(&self.serial_body_write_active);
                if let Err(error)=write_serial_bytes_paced(connection.writer.as_mut(),chunk,
                    P4_CH343_RAW_WRITE_SLICE_BYTES,P4_CH343_RAW_WRITE_GAP){
                    connection.connected=false;connection.cancel_reader.store(true,Ordering::Release);
                    cache_usb_status(&self.status_snapshot,Some(connection));
                    return Err(format!("Raw asset paced write failed: {error}"));
                }
            }
            timing.body = raw_started.elapsed();
            raw_write_elapsed_ms = timing.body.as_millis();
            Ok(())
        })();
        let raw_result=(||{
        if let Some(ready) = ready_ack.as_ref() {
            // Persist diagnostics only after the binary payload has left the
            // critical raw-ready window. Opening a log file here previously
            // delayed the board while it was already waiting for raw bytes.
            transfer_log::record(
                "appearance",
                "raw_ready_ack",
                serde_json::json!({
                    "index": index,
                    "size": chunk.len(),
                    "readyElapsedMs": ready_elapsed_ms,
                    "rawWriteElapsedMs": raw_write_elapsed_ms,
                    "response": appearance_safety::raw_ready_diagnostics(ready),
                }),
            );
        }
        if let Err(error) = send_result {
            transfer_log::record(
                "appearance",
                "raw_chunk_send_failed",
                serde_json::json!({
                    "transferId": transfer_id,
                    "path": path,
                    "index": index,
                    "size": chunk.len(),
                    "checksum": chunk_checksum.as_str(),
                    "error": error.as_str(),
                }),
            );
            self.remove_asset_ack_waiter(transfer_id, phase, Some(path), Some(index));
            if wait_for_ready {
                self.remove_asset_ack_waiter(transfer_id, ready_phase, Some(path), Some(index));
            }
            return Err(error);
        }

        let wait_started = Instant::now();
        let ack = loop {
            if let Err(error) = self.ensure_appearance_sync_not_cancelled(Some(transfer_id)) {
                self.remove_asset_ack_waiter(transfer_id, phase, Some(path), Some(index));
                return Err(error);
            }
            let Some(remaining) = P4_RAW_ASSET_ACK_TIMEOUT.checked_sub(wait_started.elapsed())
            else {
                self.remove_asset_ack_waiter(transfer_id, phase, Some(path), Some(index));
                return Err(format!(
                    "timed out waiting for raw P4 asset chunk: transferId={transfer_id} path={path} index={index}"
                ));
            };
            match receiver.recv_timeout(remaining.min(Duration::from_millis(100))) {
                Ok(ack) => break ack,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.remove_asset_ack_waiter(transfer_id, phase, Some(path), Some(index));
                    return Err("P4 raw asset acknowledgement channel closed".to_string());
                }
            }
        };
        timing.terminal_wait = wait_started.elapsed();
        transfer_log::record(
            "appearance",
            "raw_chunk_ack",
            serde_json::json!({
                "transferId": transfer_id,
                "path": path,
                "index": index,
                "size": chunk.len(),
                "checksum": chunk_checksum.as_str(),
                "elapsedMs": send_started.elapsed().as_millis(),
                "response": &ack,
            }),
        );
        if !exact_raw_receipt(&ack, transfer_id, phase, path, index) {
            return Err("raw terminal receipt not exact".into());
        }
        {
            let _admission=self.appearance_admission(&appearance)?;
            let confirmed_started = Instant::now();
            appearance.raw_confirmed()?;terminal_raw_proven=true;
            timing.confirmed = confirmed_started.elapsed();
        }
        // An exact terminal NACK also proves the binary buffer was consumed;
        // it does NOT prove the enclosing appearance operation committed.
        if ack.get("ok").and_then(|value| value.as_bool()) != Some(true) {
            return Err(ack
                .get("error")
                .or_else(|| ack.get("message"))
                .and_then(|value| value.as_str())
                .unwrap_or("device rejected raw P4 asset chunk")
                .to_string());
        }
        let elapsed = send_started.elapsed();
        if elapsed >= Duration::from_millis(300) {
            eprintln!(
                "[usb-p4-ota] slow raw chunk elapsed_ms={} bytes={} path={} index={}",
                elapsed.as_millis(),
                chunk.len(),
                path,
                index
            );
        }
        timing.blocks = 1;
        Ok(timing)
        })();
        if raw_result.is_err()&&physical_header_submitted&&!terminal_raw_proven{self.retire_uncertain_raw(&appearance);}
        drop(wire);
        raw_result
    }

    fn send_asset_raw_chunk_checked(
        &self,
        transfer_id: &str,
        path: &str,
        chunk: &[u8],
        index: u32,
    ) -> Result<RawChunkTiming, String> {
        let result=self.send_asset_raw_chunk_once(transfer_id,path,chunk,index);
        if result.is_err() { self.appearance_uncertain(); }
        result
    }

    fn send_asset_file_commit_checked(
        &self,
        transfer_id: &str,
        path: &str,
        size: u64,
        checksum: &str,
        chunk_count: u64,
    ) -> Result<(), String> {
        let payload =
            build_asset_file_commit_payload(transfer_id, path, size, checksum, chunk_count);
        self.send_asset_command_and_wait(
            "asset/file",
            &payload,
            transfer_id,
            "file",
            Some(path),
            None,
        )?;
        Ok(())
    }

    fn send_asset_commit_checked(
        &self,
        transfer_id: &str,
        file_count: u32,
        byte_count: u64,
    ) -> Result<(), String> {
        let payload = serde_json::json!({
            "transferId": transfer_id,
            "fileCount": file_count,
            "totalBytes": byte_count,
        });
        self.send_asset_command_and_wait(
            "asset/commit",
            &payload,
            transfer_id,
            "commit",
            None,
            None,
        )?;
        Ok(())
    }

    fn send_asset_stat_checked(
        &self,
        transfer_id: &str,
        path: &str,
    ) -> Result<Option<AssetRemoteStat>, String> {
        let payload = serde_json::json!({
            "transferId": transfer_id,
            "path": path,
        });
        let ack = self.send_asset_command_and_wait_timeout(
            "asset/stat",
            &payload,
            transfer_id,
            "stat",
            Some(path),
            None,
            ASSET_STAT_TIMEOUT,
        )?;
        let Some(size) = ack.get("size").and_then(|value| value.as_u64()) else {
            return Ok(None);
        };
        let Some(checksum) = ack.get("checksum").and_then(|value| value.as_str()) else {
            return Ok(None);
        };
        Ok(Some(AssetRemoteStat {
            size,
            checksum: checksum.to_string(),
        }))
    }

    fn supports_p4_appearance_slot_reuse(&self) -> bool {
        let capabilities = self.link_status().capabilities;
        capabilities
            .get("appearanceSlotReuse")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
            || capabilities
                .get("appearance")
                .and_then(|value| value.get("slotReuse"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
    }

    fn supports_p4_raw_asset_chunks(&self) -> bool {
        let capabilities = self.status().capabilities;
        capabilities
            .get("transport")
            .and_then(|value| value.get("rawAssetChunks"))
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
            && capabilities
                .get("transport")
                .and_then(|value| value.get("rawAssetChunkBytes"))
                .and_then(|value| value.as_u64())
                .is_some_and(|size| size >= P4_RAW_APPEARANCE_SAFE_CHUNK_SIZE as u64)
    }

    #[cfg(test)]
    fn supports_p4_raw_ready_ack(&self) -> bool {
        self.p4_raw_control_mode().0
    }

    fn p4_raw_control_mode(&self) -> (bool, bool) {
        let flags = |caps: &serde_json::Value| {
            let transport = &caps["transport"];
            (transport["rawAssetReadyAck"] == true, transport["rawAssetFastControl"] == true)
        };
        self.connection.lock().ok()
            .and_then(|conn| conn.as_ref().map(|c| flags(&c.capabilities)))
            .unwrap_or_else(|| flags(&self.status().capabilities))
    }

    fn supports_p4_raw_appearance_slot(&self) -> bool {
        let capabilities = self.link_status().capabilities;
        capabilities
            .get("rawAppearanceSlot1")
            .and_then(|value| value.as_bool())
            .unwrap_or(false)
            || capabilities
                .get("appearance")
                .and_then(|value| value.get("rawSlot1"))
                .and_then(|value| value.as_bool())
                .unwrap_or(false)
    }

    #[cfg(test)]
    fn query_p4_appearance_slots(&self, transfer_id: &str) -> Result<P4AppearanceSlotState, String> {
        self.query_p4_appearance_slots_with_timeout(transfer_id, ASSET_STAT_TIMEOUT)
    }

    fn query_p4_appearance_slots_with_timeout(
        &self,
        transfer_id: &str,
        timeout: Duration,
    ) -> Result<P4AppearanceSlotState, String> {
        let payload = serde_json::json!({ "transferId": transfer_id });
        let ack = self.send_asset_command_and_wait_timeout(
            "asset/slot-query",
            &payload,
            transfer_id,
            "slot-query",
            None,
            None,
            timeout,
        )?;
        parse_p4_appearance_slot_state(&ack)
    }

    fn query_p4_appearance_slots_before_submission(
        &self,
        transfer_id: &str,
        on_storage_wait: &impl Fn(),
    ) -> Result<P4AppearanceSlotState, String> {
        let mut id = transfer_id.to_owned();
        let mut retried_timeout = false;
        let mut reported_busy = false;
        let mut backoff = Duration::from_millis(120);
        let deadline = Instant::now() + APPEARANCE_SLOT_WAIT;
        let boot = self.link_status().boot_id;
        loop {
            self.ensure_appearance_sync_not_cancelled(None)?;
            self.check_appearance_connection()?;
            if !boot.is_empty() && self.link_status().boot_id != boot {
                return Err("appearance_connection_retired_no_replay".into());
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(if reported_busy { "appearance_slot_query_busy" } else { "appearance_slot_query_timeout" }.into());
            }
            let error = match self.query_p4_appearance_slots_with_timeout(&id, remaining.min(ASSET_STAT_TIMEOUT)) {
                Ok(state) => {
                    if !boot.is_empty() && self.link_status().boot_id != boot {
                        return Err("appearance_connection_retired_no_replay".into());
                    }
                    return Ok(state);
                }
                Err(error) => error,
            };
            let kind = p4_slot_query_failure_kind(&id, &error);
            let busy = matches!(kind, "slot_query_busy" | "slot_query_snapshot_changed");
            let retry = !self.appearance_submitted() && Instant::now() < deadline
                && (busy || (kind == "ack_timeout" && !retried_timeout));
            transfer_log::record("appearance", "slot_query_failed", serde_json::json!({
                "errorKind": kind, "automaticRetry": retry,
            }));
            if !retry {
                return Err(match kind {
                    "slot_query_busy" | "slot_query_snapshot_changed" => "appearance_slot_query_busy".into(),
                    "ack_timeout" => "appearance_slot_query_timeout".into(),
                    _ => error,
                });
            }
            if busy && !reported_busy {
                reported_busy = true;
                on_storage_wait();
            }
            retried_timeout |= kind == "ack_timeout";
            let wake = (Instant::now() + backoff).min(deadline);
            while Instant::now() < wake {
                self.ensure_appearance_sync_not_cancelled(None)?;
                thread::sleep(wake.saturating_duration_since(Instant::now()).min(Duration::from_millis(50)));
            }
            backoff = (backoff * 2).min(Duration::from_secs(2));
            // A delayed reply belongs to its original request. This only repeats
            // the read-only query within one explicit intent and never a write.
            id = format!("slot-check-{}", uuid::Uuid::new_v4());
        }
    }

    fn activate_p4_appearance_slot(
        &self,
        transfer_id: &str,
        slot: u32,
        pack_id: &str,
    ) -> Result<(), String> {
        self.ensure_appearance_sync_not_cancelled(None)?;
        self.activation_start();
        let payload = serde_json::json!({
            "transferId": transfer_id,
            "slot": slot,
            "packId": pack_id,
        });
        self.send_asset_command_and_wait_timeout(
            "asset/activate",
            &payload,
            transfer_id,
            "activate",
            None,
            None,
            ASSET_ACK_TIMEOUT,
        )?;
        Ok(())
    }

    fn prepare_p4_raw_transfer_slot(&self, transfer_id: &str, on_storage_wait: &impl Fn()) -> Result<bool, String> {
        let state = self.query_p4_appearance_slots_before_submission(transfer_id, on_storage_wait)?;
        // Without a verified rollback slot a failed full write could leave
        // no valid appearance. Unknown active slots never authorize erasure.
        p4_builtin_slot(&state)?;
        let Some(fallback) = p4_raw_transfer_fallback_slot(&state) else {
            if state.active_slot != Some(appearance_transaction::P4_BUILTIN_APPEARANCE_SLOT) {
                return Err("无法确认设备当前形象槽位，已保留原素材。".into());
            }
            return Ok(false);
        };
        self.activate_p4_appearance_slot(transfer_id, fallback.slot, &fallback.pack_id)?;
        Ok(true)
    }

    fn try_activate_cached_p4_pack(
        &self,
        transfer_id: &str,
        pack_id: &str,
        on_storage_wait: &impl Fn(),
    ) -> Result<P4CachedPackActivation, String> {
        let state = self.query_p4_appearance_slots_before_submission(transfer_id, on_storage_wait)?;
        let Some(cached) = state.slots.iter().find(|slot| slot.pack_id == pack_id) else {
            return Ok(P4CachedPackActivation::NotFound);
        };
        if state.active_slot == Some(cached.slot) {
            return Ok(P4CachedPackActivation::AlreadyActive);
        }
        self.activate_p4_appearance_slot(transfer_id, cached.slot, pack_id)?;
        Ok(P4CachedPackActivation::Activated)
    }

    fn send_asset_patch_commit_checked(
        &self,
        transfer_id: &str,
        file_count: u32,
        byte_count: u64,
    ) -> Result<(), String> {
        let payload = serde_json::json!({
            "transferId": transfer_id,
            "fileCount": file_count,
            "totalBytes": byte_count,
        });
        self.send_asset_command_and_wait(
            "asset/patch-commit",
            &payload,
            transfer_id,
            "patch",
            None,
            None,
        )?;
        Ok(())
    }

    fn send_asset_command_and_wait(
        &self,
        topic: &str,
        payload: &serde_json::Value,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
    ) -> Result<serde_json::Value, String> {
        self.send_asset_command_and_wait_timeout(
            topic,
            payload,
            transfer_id,
            phase,
            path,
            index,
            ASSET_ACK_TIMEOUT,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn send_asset_command_and_wait_timeout(
        &self,
        topic: &str,
        payload: &serde_json::Value,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
        timeout: Duration,
    ) -> Result<serde_json::Value, String> {
        self.wait_asset_command_with_preparation(
            topic, payload, transfer_id, phase, path, index, timeout, None,
        )
    }

    fn wait_asset_command_with_preparation(
        &self,
        topic: &str,
        payload: &serde_json::Value,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
        timeout: Duration,
        progress: Option<&dyn Fn(transaction_waiters::AssetPreparation)>,
    ) -> Result<serde_json::Value, String> {
        let mark=|kind|{if phase=="activate" {self.activation_update(|t|t.fail(kind));}};
        let mut explicit_rejection=false;
        let result=(|| {
        // Progress shares the lifetime of this pending begin only. It cannot
        // consume the ACK, trigger a retry or restart the fixed timeout.
        let (sink, updates) = if progress.is_some() {
            let (tx, rx) = transaction_waiters::PreparationSink::channel();
            (Some(tx), Some(rx))
        } else { (None, None) };
        let receiver = self.register_asset_waiter(transfer_id, phase, path, index, sink)?;
        let command_started = Instant::now();
        if let Err(error) = self.send(topic, payload) {
            self.remove_asset_ack_waiter(transfer_id, phase, path, index);
            return Err(error);
        }
        if phase=="activate" {self.activation_update(|t|t.ack_wait_started());}
        let send_elapsed = command_started.elapsed();
        let started = Instant::now();
        let ack = loop {
            if let Err(error) = self.ensure_appearance_sync_not_cancelled(Some(transfer_id)) {
                mark(appearance_activation_evidence::Kind::Cancelled);
                self.remove_asset_ack_waiter(transfer_id, phase, path, index);
                return Err(error);
            }
            let Some(remaining) = timeout.checked_sub(started.elapsed()) else {
                self.remove_asset_ack_waiter(transfer_id, phase, path, index);
                mark(appearance_activation_evidence::Kind::AckTimeout);
                return Err(format!(
                    "未收到板端素材 OTA 确认: transferId={} phase={}{}",
                    transfer_id,
                    phase,
                    path.map(|value| format!(" path={value}"))
                        .unwrap_or_default()
                ));
            };
            let response = receiver.recv_timeout(remaining.min(Duration::from_millis(100)));
            if let (Some(cb), Some(events)) = (progress, &updates) {
                for update in events.try_iter() { cb(update); }
            }
            match response {
                Ok(ack) => break ack,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.remove_asset_ack_waiter(transfer_id, phase, path, index);
                    mark(appearance_activation_evidence::Kind::AckChannelClosed);
                    return Err("板端素材 OTA 确认通道已断开".to_string());
                }
            }
        };
        let ack_elapsed = started.elapsed();
        if phase == "chunk"
            && (send_elapsed >= Duration::from_millis(250)
                || ack_elapsed >= Duration::from_millis(250))
        {
            eprintln!(
                "[usb-p4-ota] slow chunk send_ms={} ack_ms={} path={}",
                send_elapsed.as_millis(),
                ack_elapsed.as_millis(),
                path.unwrap_or_default()
            );
        }
        if phase=="activate" {self.activation_update(|t|t.response(ack.get("ok").and_then(|v|v.as_bool())));}
        if ack.get("ok").and_then(|value| value.as_bool()) != Some(true) {
            explicit_rejection=ack.get("ok").and_then(|value|value.as_bool())==Some(false);
            return Err(ack
                .get("error")
                .or_else(|| ack.get("message"))
                .and_then(|value| value.as_str())
                .unwrap_or("板端素材 OTA 写入失败")
                .to_string());
        }
        Ok(ack)

        })();
        if result.is_err()&&!explicit_rejection { self.appearance_uncertain(); }
        result
    }

    fn register_asset_ack_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
    ) -> Result<mpsc::Receiver<serde_json::Value>, String> {
        self.register_asset_waiter(transfer_id, phase, path, index, None)
    }

    fn register_asset_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
        preparation: Option<transaction_waiters::PreparationSink>,
    ) -> Result<mpsc::Receiver<serde_json::Value>, String> {
        let (sender, receiver) = mpsc::channel();
        let mut waiters = self.asset_ack_waiters.lock().map_err(|e| e.to_string())?;
        waiters.push(AssetAckWaiter {
            preparation,
            transfer_id: transfer_id.to_string(),
            phase: phase.to_string(),
            path: path.map(str::to_string),
            index,
            sender,
        });
        Ok(receiver)
    }

    fn remove_asset_ack_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
    ) {
        if let Ok(mut waiters) = self.asset_ack_waiters.lock() {
            waiters.retain(|waiter| {
                waiter.transfer_id != transfer_id
                    || waiter.phase != phase
                    || waiter.path.as_deref() != path
                    || waiter.index != index
            });
        }
    }

    fn register_widget_ack_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
    ) -> Result<mpsc::Receiver<serde_json::Value>, String> {
        let (sender, receiver) = mpsc::channel();
        let mut waiters = self.widget_ack_waiters.lock().map_err(|e| e.to_string())?;
        waiters.push(WidgetAckWaiter {
            transfer_id: transfer_id.to_string(),
            phase: phase.to_string(),
            path: path.map(str::to_string),
            index,
            sender,
        });
        Ok(receiver)
    }

    fn remove_widget_ack_waiter(
        &self,
        transfer_id: &str,
        phase: &str,
        path: Option<&str>,
        index: Option<u32>,
    ) {
        if let Ok(mut waiters) = self.widget_ack_waiters.lock() {
            waiters.retain(|waiter| {
                waiter.transfer_id != transfer_id
                    || waiter.phase != phase
                    || waiter.path.as_deref() != path
                    || waiter.index != index
            });
        }
    }

    /// Widget OTA: begin transfer of a .clawpkg widget directory.
    #[allow(dead_code)]
    pub fn send_widget_install_begin(
        &self,
        transfer_id: &str,
        widget_id: &str,
    ) -> Result<(), String> {
        let payload = serde_json::json!({"transferId": transfer_id, "widgetId": widget_id});
        self.send("widget/begin", &payload)
    }

    /// Widget OTA: send one file's content as base64 chunk.
    /// Mirrors send_asset_chunk wire format (path/data/index) - server-side
    /// uses the same b64 staging + decode helpers.
    #[allow(dead_code)]
    pub fn send_widget_install_chunk(
        &self,
        transfer_id: &str,
        relative_path: &str,
        data_base64: &str,
        index: u32,
        decoded_size: usize,
        checksum: &str,
    ) -> Result<(), String> {
        let payload = build_widget_chunk_payload(
            transfer_id,
            relative_path,
            data_base64,
            index,
            decoded_size,
            checksum,
        );
        // Each widget file is ACK-gated. Flush it now so the board can reply
        // before the per-file timeout instead of waiting for a later write.
        self.send("widget/chunk", &payload)
    }

    /// Widget OTA: commit - server unpacks staging into widgets/<id>/ and
    /// writes .active-widget so board-widget-runtime reloads.
    #[allow(dead_code)]
    pub fn send_widget_install_commit(
        &self,
        transfer_id: &str,
        widget_id: &str,
    ) -> Result<(), String> {
        let payload = serde_json::json!({"transferId": transfer_id, "widgetId": widget_id});
        self.send("widget/commit", &payload)
    }

    /// Remove an installed widget and wait until the board confirms both
    /// package cleanup and the return to its main screen.
    #[allow(dead_code)]
    pub fn remove_widget(
        &self,
        expected_board_device_id: &str,
        widget_id: &str,
    ) -> Result<(), String> {
        self.remove_widget_with_save_policy(expected_board_device_id,widget_id,true)
    }

    pub(crate) fn remove_widget_with_save_policy(&self, expected_board_device_id:&str, widget_id:&str, preserve_save:bool)->Result<(),String>{
        let status = self.link_status();
        self.remove_widget_on_link(expected_board_device_id, widget_id, preserve_save, &status.connection_id, &status.boot_id)
    }

    pub(crate) fn remove_widget_on_link(
        &self, expected_board_device_id: &str, widget_id: &str, preserve_save: bool,
        expected_connection: &str, expected_boot: &str,
    ) -> Result<(), String> {
        let _transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|error| error.to_string())?;
        let (status,connection_id) = self.connected_link_snapshot(expected_board_device_id)?;
        // A legacy board may omit boot identity on both snapshots. It must
        // still match the exact connection reviewed in the removal dialog.
        if expected_connection.is_empty() || status.connection_id != expected_connection
            || status.boot_id != expected_boot {
            return Err("设备连接已变化，请重新确认移除。".into());
        }
        let _ble_bulk = BleBulkGuard::acquire(&self.ble_bulk_active, status.transport == "ble");
        ensure_widget_delete_supported(&status)?;
        if preserve_save&&status.capabilities["widgetDeletePreserveSave"]!=true{return Err("设备不支持保留存档卸载；未删除组件".into());}
        crate::program_autostart::native::component_changed(widget_id,true);
        let transfer_id = format!("widget-delete-{}", uuid::Uuid::new_v4());
        let receiver = self.register_widget_ack_waiter(&transfer_id, "delete", None, None)?;
        let payload = serde_json::json!({
            "transferId": &transfer_id,
            "widgetId": widget_id,
            "preserveSave": preserve_save,
        });
        if let Err(error) = self.send_inner_for_boot("widget/delete", &payload, true, Some(expected_board_device_id),
            Some(connection_id), None, None, false, Some(expected_boot))
        {
            self.remove_widget_ack_waiter(&transfer_id, "delete", None, None);
            return Err(error);
        }
        match receiver.recv_timeout(WIDGET_DELETE_ACK_TIMEOUT) {
            Ok(ack) if ack.get("ok").and_then(|value| value.as_bool()) == Some(true) => Ok(()),
            Ok(ack) => Err(ack
                .get("msg")
                .or_else(|| ack.get("error"))
                .and_then(|value| value.as_str())
                .unwrap_or("板端拒绝删除组件")
                .to_string()),
            Err(_) => {
                self.remove_widget_ack_waiter(&transfer_id, "delete", None, None);
                self.reconcile_widget_removal(&status, connection_id, widget_id, preserve_save)
            }
        }
    }

    fn reconcile_widget_removal(
        &self,
        status: &UsbConnectionStatus,
        connection_id: u64,
        widget_id: &str,
        preserve_save: bool,
    ) -> Result<(), String> {
        let unconfirmed = || "设备未确认删除，也未能核对完整组件清单。本机组件未清除。请关闭弹窗，刷新组件库核对。".to_string();
        ensure_widget_inventory_supported(status).map_err(|_| unconfirmed())?;
        let board = &status.board_device_id;
        // The caller still holds the asset-transfer guard. Query the original
        // connection directly, without reacquiring the guard or replaying delete.
        let inventory = self.send_device_payload_and_wait_scoped(
            board,
            Some(connection_id),
            "widget/list",
            "widget/inventory",
            serde_json::json!({}),
        ).map_err(|_| unconfirmed())?;
        if self.connected_link_snapshot(board).map(|(_, id)| id) != Ok(connection_id)
            || inventory["schemaVersion"] != 1
            || inventory["boardDeviceId"] != *board
            || inventory["ok"] != true
            || inventory["complete"] != true
            || inventory["recoveryBlocked"] != false
        {
            return Err(unconfirmed());
        }
        let items = inventory["items"].as_array().ok_or_else(unconfirmed)?;
        if !items.iter().all(|item| item["id"].as_str().is_some_and(|id| !id.is_empty())) {
            return Err(unconfirmed());
        }
        if inventory["activeWidgetId"] == widget_id || items.iter().any(|item| item["id"] == widget_id) {
            return Err("设备未确认删除。核对时该组件仍在设备上，本机组件未清除。".into());
        }
        if !preserve_save {
            return Err("已确认组件不在设备清单中，存档是否清除仍未确认。本机组件未清除。".into());
        }
        Ok(())
    }

    /// Push a local .clawpkg directory to the device via USB widget OTA.
    /// Walks all regular files under `widget_dir`, sends each as a base64
    /// chunk, commits. Optional binding_overrides applied to buttons.json
    /// before sending (action -> new_control mapping).
    /// Returns (file_count, byte_count_sent_base64).
    #[allow(dead_code)]
    #[cfg(test)]
    pub fn install_widget_clawpkg<F>(
        &self,
        widget_id: &str,
        widget_dir: &std::path::Path,
        binding_overrides: &std::collections::HashMap<String, String>,
        on_progress: F,
    ) -> Result<(u32, u64), String>
    where
        F: Fn(u32, u32, u64),
    {
        let target=self.link_status().board_device_id;
        self.install_widget_clawpkg_on_board(&target,widget_id,widget_dir,binding_overrides,on_progress)
    }

    #[allow(dead_code)]
    #[cfg(test)]
    pub fn install_widget_clawpkg_on_board<F>(
        &self,
        expected_board_device_id:&str,
        widget_id:&str,
        widget_dir:&std::path::Path,
        binding_overrides:&std::collections::HashMap<String,String>,
        on_progress:F,
    )->Result<(u32,u64),String>
    where F:Fn(u32,u32,u64),
    {
        self.install_widget_clawpkg_with_title(expected_board_device_id,None,widget_id,widget_dir,binding_overrides,None,on_progress)
    }

    // Legacy static dashboards still use control/command. Both writes must
    // stay on the same link as the user's install confirmation.
    #[cfg(test)]
    pub(crate) fn install_static_widget(
        &self, board: &str, expected_link: &str, write: &str, switch: &str,
    ) -> Result<(), String> {
        let _guard = self.asset_transfer_guard.lock().map_err(|e| e.to_string())?;
        self.install_static_widget_locked(board,expected_link,None,write,switch)
    }
    fn install_static_widget_locked(&self, board:&str, expected_link:&str, boot:Option<&str>, write:&str, switch:&str) -> Result<(),String>{
        let (status, connection) = self.connected_link_snapshot(board)?;
        if status.connection_id != expected_link || boot.is_some_and(|b| b!=status.boot_id) {
            return Err("设备连接已切换，请重新确认安装目标".into());
        }
        let send = |command: &str| self.send_inner_for_boot("control/command",
            &serde_json::json!({"command":command}), true, Some(board), Some(connection), None,None,false,boot);
        send(write)?;
        let _ = send(switch);
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn install_widget_clawpkg_with_title<F>(
        &self, board: &str, expected_link: Option<&str>, id: &str, dir: &std::path::Path,
        overrides: &std::collections::HashMap<String, String>,
        title: Option<&ComponentCenterTitle>, on_progress: F,
    ) -> Result<(u32, u64), String>
    where F: Fn(u32, u32, u64) {
        self.install_widget_clawpkg_mode(board, id, dir, overrides, on_progress, false, title, expected_link)
    }

    pub(crate) fn repair_center_thumb(&self, board: &str,id: &str,files: &[(String,Vec<u8>)]) -> Result<(),String> {
        let _guard=self.asset_transfer_guard.lock().map_err(|e|e.to_string())?;
        let (status,connection)=self.connected_link_snapshot(board)?;
        let _ble_bulk = BleBulkGuard::acquire(&self.ble_bulk_active, status.transport == "ble");
        if status.capabilities["widgetCenterThumb"]!=center_thumb::PROFILE
            || status.capabilities["widgetTransfer"]!=widget_transaction::WIDGET_FILE_TRANSFER {
            return Err("此固件不支持仅补封面，请先更新设备固件".into());
        }
        self.install_widget_file_transfer(board,id,connection,&status.capabilities,files,|_,_,_|{}).map(|_|())
    }

    pub(crate) fn repair_widget_resources(&self,board:&str,id:&str,dir:&std::path::Path)->Result<(u32,u64),String>{
        if self.link_status().capabilities["widgetResourceIntegrity"]!="p4-resource-integrity-v1"{
            return Err("设备尚不支持保留配置的资源恢复".into());
        }
        self.install_widget_clawpkg_mode(board,id,dir,&std::collections::HashMap::new(),|_,_,_|{},true,None,None)
    }

    pub(crate) fn prepare_widget_delivery(
        widget_id: &str,
        widget_dir: &std::path::Path,
        binding_overrides: &std::collections::HashMap<String, String>,
        center_title: Option<&ComponentCenterTitle>,
        capabilities: Option<&serde_json::Value>,
    ) -> Result<Vec<(String, Vec<u8>)>, String> {
        let extension_path=widget_dir.join("pc/extension.json");
        if extension_path.is_file() {
            if extension_path.metadata().map_err(|_|"无法读取媒体扩展")?.len()>16384 {return Err("媒体扩展超过安全上限".into());}
            // Validate the declaration, not the peer's optional feature adverts.
            crate::component_extension::parse(&std::fs::read(extension_path).map_err(|_|"无法读取媒体扩展")?)?;
        }
        // Collect only the device payload. Authoring-only resources stay on the PC.
        let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
        fn walk(
            root: &std::path::Path,
            cur: &std::path::Path,
            out: &mut Vec<(String, Vec<u8>)>,
        ) -> Result<(), String> {
            for ent in
                std::fs::read_dir(cur).map_err(|e| format!("read_dir {}: {}", cur.display(), e))?
            {
                let ent = ent.map_err(|e| e.to_string())?;
                let p = ent.path();
                if ent.file_type().map_err(|e|e.to_string())?.is_symlink(){return Err("组件资源不允许符号链接".into());}
                if p.is_dir() {
                    walk(root, &p, out)?;
                } else if p.is_file() {
                    let rel = widget_ota_relative_path(root, &p)?;
                    if matches!(rel.as_str(), CENTER_TITLE_PATH | center_thumb::PATH | center_thumb::MATCH) || widget_ota_should_skip_path(&rel) {
                        continue;
                    }
                    let bytes =
                        std::fs::read(&p).map_err(|e| format!("read {}: {}", p.display(), e))?;
                    out.push((rel, bytes));
                }
            }
            Ok(())
        }
        walk(widget_dir, widget_dir, &mut entries)?;
        if let Some((_, bytes)) = entries.iter().find(|(path, _)| path == "runtime/app.wasm") {
            if capabilities.is_some_and(|caps| caps["widgetWasm"] != "hachi-wasm-v1") {
                return Err("这台设备需要先升级支持 .hachiapp 的固件".into());
            }
            let validation = crate::clawpkg::validate_clawpkg_at_path(widget_dir)?;
            if !validation.ok { return Err(validation.errors.join("；")); }
            if let Some(capabilities) = capabilities {
                widget_transaction::check_wasm_device_budget(bytes, capabilities)?;
            }
            let manifest = entries.iter().find(|(path, _)| path == "runtime/widget.json")
                .ok_or("WASM 组件缺少运行清单")?;
            let manifest: serde_json::Value = serde_json::from_slice(&manifest.1).map_err(|e| e.to_string())?;
            use sha2::{Digest, Sha256};
            if manifest["hachiWasm"].as_str() != Some(format!("{:x}", Sha256::digest(bytes)).as_str()) {
                return Err("准备发送的 WASM 与清单不匹配，请重新导入组件".into());
            }
            crate::petui_authoring::validate_wasm(bytes)?;
        }

        // The package keeps author-friendly PNG sheets for validation and the
        // desktop preview. P4 receives compact RGB565+alpha runtime files
        // generated from the exact same source images. Raw assets are not part
        // of the bounded firmware file contract.
        let widget_source = entries
            .iter()
            .find(|(relative_path, _)| relative_path == "runtime/widget.json")
            .map(|(_, bytes)| bytes.as_slice())
            .ok_or_else(|| "component package is missing runtime/widget.json".to_string())?;
        let widget_definition: serde_json::Value = serde_json::from_slice(widget_source).map_err(|e| e.to_string())?;
        let wasm = entries.iter().find(|(path, _)| path == "runtime/app.wasm").map(|(_, bytes)| bytes.as_slice());
        crate::clawpkg::validate_component_services(&widget_definition, wasm)?;
        crate::clawpkg::validate_wasm_render_declarations(&widget_definition, wasm)?;
        if capabilities.is_none() && widget_definition.as_object().is_some_and(crate::clawpkg::has_wasm_render_declaration) {
            return Err("设备尚未报告 Mirui 渲染能力，请刷新 USB 或已配对 Wi-Fi 设备状态".into());
        }
        if widget_definition.get("hachiCredentials").is_some() && capabilities.is_none() {
            return Err("设备未报告组件凭据存储能力，请升级设备固件。".into());
        }
        if widget_definition.get("hachiNetwork").is_some() && capabilities.is_none() {
            return Err("设备尚未报告联网组件能力，请刷新 USB 或已配对 Wi-Fi 设备状态".into());
        }
        crate::app_component_program::validate(&widget_definition)?;
        if let Some(capabilities) = capabilities {
            crate::clawpkg::ComponentSyncRequirements::from_runtime(&widget_definition)
                .check_usb(capabilities)?;
            if widget_definition["hachiCanvas"] == crate::clawpkg::HACHI_NATIVE_CANVAS
                && capabilities["widgetWasmCanvas"] != crate::clawpkg::HACHI_NATIVE_CANVAS
            {
                return Err("该组件需要支持 WASM 640×480 原生画布的固件".into());
            }
            // Optional advertised features/hardware do not prohibit installation.
            // Keep executable/package/resource validation; firmware remains the
            // authority for parsing/accepting the actual uploaded component.
            if widget_definition["hachiHost"] == crate::clawpkg::HACHI_HOST_PROFILE
                && capabilities["widgetWasmHost"] != crate::clawpkg::HACHI_HOST_PROFILE
            {
                return Err("该组件需要支持 WASM 时钟、UV 与随机数接口的固件".into());
            }
            if widget_definition["hachiData"] == crate::clawpkg::HACHI_DATA_PROFILE
                && capabilities["widgetWasmData"] != crate::clawpkg::HACHI_DATA_PROFILE
            {
                return Err("该组件需要支持 WASM 读取已声明数据源的固件".into());
            }
            crate::component_extension::app_form::require_capability(&widget_definition, capabilities)?;
            // This is a proven legacy memory boundary, not an optional feature:
            // old peers advertised 24/64 items while their draw buffer held only16.
            let extended_local_deck=widget_definition["local"]["kind"]=="deck"
                &&widget_definition["local"]["groups"].as_array().is_some_and(|groups|groups.iter().any(|group|
                    group["items"].as_array().is_some_and(|items|items.len()>16)));
            if extended_local_deck&&capabilities["widgetLocalToolsMasks"]!="p4-local-masks-v2" {
                return Err("离线内容池超过旧固件安全的 16 项接收边界；未写入组件".into());
            }
        }
        let compiled_sprites = prepare_p4_widget_sprite_files(widget_dir, widget_source)?;
        let compiled_media=crate::component_capability_ext::prepare_p4_widget_media_files(widget_dir,&widget_definition)?;
        if widget_definition["hachiAudio"] == crate::wasm_audio::PROFILE {
            use sha2::{Digest, Sha256};
            let (path, bank) = entries.iter_mut().find(|(path, _)| path == crate::wasm_audio::ASSET)
                .ok_or("组件缺少离线语音资源")?;
            crate::wasm_audio::validate(bank)?;
            if widget_definition["hachiAudioSha256"].as_str() != Some(format!("{:x}", Sha256::digest(bank.as_slice())).as_str()) {
                return Err("准备发送的语音资源与清单不匹配，请重新导入组件".into());
            }
            *path = crate::wasm_audio::DEVICE_PATH.to_owned();
        }
        entries.retain(|(relative_path, _)| !relative_path.starts_with("assets/"));
        entries.extend(compiled_sprites);
        entries.extend(compiled_media);
        if capabilities.is_some_and(|caps| caps["widgetCenterThumb"] == center_thumb::PROFILE) {
            center_thumb::append_source(widget_dir,widget_dir,widget_id,&mut entries)?;
        }
        // LAN supplies a title only after its authenticated panel capability check.
        if capabilities.is_none_or(|caps| caps["widgetCenterTitle"] == "rle4-v1") {
            if let Some(title) = center_title.filter(|title| {
                !title.text.is_empty() && title.text.len() <= 63 && !title.text.contains('\0')
                    && title.data.len() <= 8192
            }) {
                if let Ok(mask) = base64::engine::general_purpose::STANDARD.decode(&title.data) {
                    if (4..=6144).contains(&mask.len()) {
                        let mut bytes = title.text.as_bytes().to_vec();
                        bytes.push(0);
                        bytes.extend(mask);
                        entries.push((CENTER_TITLE_PATH.to_owned(), bytes));
                    }
                }
            }
        }


        // 2) apply binding overrides to buttons.json in-memory
        if !binding_overrides.is_empty() {
            for (rel, bytes) in entries.iter_mut() {
                if rel == "buttons.json" {
                    if let Ok(mut arr) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) {
                        for ent in arr.iter_mut() {
                            if let Some(obj) = ent.as_object_mut() {
                                if let Some(action) = obj.get("action").and_then(|v| v.as_str()) {
                                    if let Some(new_control) = binding_overrides.get(action) {
                                        if let Some((canonical_control, new_event)) =
                                            canonical_binding_for_control(new_control)
                                        {
                                            obj.insert(
                                                "control".into(),
                                                serde_json::Value::String(
                                                    canonical_control.to_string(),
                                                ),
                                            );
                                            obj.insert(
                                                "event".into(),
                                                serde_json::Value::String(new_event.to_string()),
                                            );
                                        } else {
                                            obj.insert(
                                                "control".into(),
                                                serde_json::Value::String(new_control.clone()),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        *bytes = serde_json::to_vec(&arr).map_err(|e| e.to_string())?;
                    }
                    break;
                }
            }
        }
        // Normalize the two JSON files consumed by the bounded P4 mini-app
        // runtime. Whitespace must not spend the device's fixed receive buffer.
        for (rel, bytes) in entries.iter_mut() {
            *bytes = prepare_p4_widget_file(widget_id, rel, bytes)?;
        }

        if let Some((_, bytes)) = entries.iter().find(|(path, _)| path == "buttons.json") {
            let buttons: Vec<serde_json::Value> = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
            if capabilities.is_some_and(|caps| caps["inputDoublePress"] != true)
                && buttons.iter().any(|button| button["event"].as_str()
                    .is_some_and(|event| event.ends_with(".double_press")))
            {
                return Err("组件使用实体键双击，请先升级设备固件。".into());
            }
        }

        if widget_definition.get("hachiWasm").is_some() {
            let (_, buttons) = entries.iter().find(|(path, _)| path == "buttons.json")
                .ok_or("WASM 组件缺少按键映射")?;
            let buttons = serde_json::from_slice(buttons).map_err(|e| e.to_string())?;
            crate::wasm_input_contract::bindings(widget_id, &buttons)?;
        }

        // Validate actual user-remapped form controls, never assume SW1/SW2 roles.
        // This is still before widget/begin, so a bad override writes no device state.
        if widget_definition.get("form").is_some(){
            let buttons=entries.iter().find(|(path,_)|path=="buttons.json")
                .ok_or("表单缺少物理动作映射")?;
            let buttons:serde_json::Value=serde_json::from_slice(&buttons.1).map_err(|e|e.to_string())?;
            crate::component_extension::app_form::validate_bindings(&widget_definition,&buttons)?;
        }

        Ok(entries)
    }

    pub(crate) fn check_petui_delivery(&self, widget_id: &str, package: &std::path::Path)
        -> Result<Option<()>, String> {
        let status = self.link_status();
        if !status.connected || !status.runtime.eq_ignore_ascii_case("esp-p4") || status.board_device_id.is_empty() {
            return Ok(None);
        }
        let (status, _) = self.connected_link_snapshot(&status.board_device_id)?;
        let mut entries = Self::prepare_widget_delivery(widget_id, package,
            &std::collections::HashMap::new(), None, Some(&status.capabilities))?;
        if widget_transaction::supports_sorted_widget_transfer(&status.capabilities, &entries) {
            entries.retain(|(_, bytes)| !bytes.is_empty());
            entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            widget_transaction::widget_package_digest(&entries)?;
        } else {
            widget_transaction::check_legacy_widget_frames(
                "widget-install-00000000-0000-0000-0000-000000000000", &entries)?;
        }
        Ok(Some(()))
    }

    fn install_widget_clawpkg_mode<F>(
        &self,expected_board_device_id:&str,widget_id:&str,widget_dir:&std::path::Path,
        binding_overrides:&std::collections::HashMap<String,String>,on_progress:F,repair_resources:bool,center_title:Option<&ComponentCenterTitle>,
        expected_link:Option<&str>,
    )->Result<(u32,u64),String> where F:Fn(u32,u32,u64) {
        let _transfer_guard = self.asset_transfer_guard.lock().map_err(|e| e.to_string())?;
        self.install_widget_clawpkg_locked(expected_board_device_id,widget_id,widget_dir,binding_overrides,
            on_progress,repair_resources,center_title,expected_link,None)
    }

    fn install_widget_clawpkg_locked<F>(
        &self,expected_board_device_id:&str,widget_id:&str,widget_dir:&std::path::Path,
        binding_overrides:&std::collections::HashMap<String,String>,on_progress:F,repair_resources:bool,center_title:Option<&ComponentCenterTitle>,
        expected_link:Option<&str>, expected_boot:Option<&str>,
    )->Result<(u32,u64),String> where F:Fn(u32,u32,u64) {
        use base64::Engine;
        let (install_status,connection_id)=self.connected_link_snapshot(expected_board_device_id)?;
        if expected_link.is_some_and(|id| id != install_status.connection_id)
            || expected_boot.is_some_and(|b| b != install_status.boot_id) {
            return Err("设备连接已切换，请重新确认安装目标".into());
        }
        let is_ble = install_status.transport == "ble" || crate::ble_transport::is_ble_generation(connection_id);
        let _ble_bulk = BleBulkGuard::acquire(&self.ble_bulk_active, is_ble);
        let begin_ack_timeout = if is_ble { WIDGET_BEGIN_ACK_TIMEOUT.max(Duration::from_secs(5)) } else { WIDGET_BEGIN_ACK_TIMEOUT };
        let chunk_ack_timeout = if is_ble { WIDGET_CHUNK_ACK_TIMEOUT.max(Duration::from_secs(5)) } else { WIDGET_CHUNK_ACK_TIMEOUT };
        let send_bound=|topic:&str,payload:&serde_json::Value|self.send_inner_for_boot(topic,payload,true,Some(expected_board_device_id),Some(connection_id),None,None,false,expected_boot);
        // Stay below the P4 runtime's 64-byte transaction buffer even when
        // the manifest uses the maximum 47-byte component id.
        let transfer_id = format!("widget-install-{}", uuid::Uuid::new_v4());
        let transaction_started = std::time::Instant::now();
        // Only generated transaction IDs, phase timing and numeric/boolean
        // outcomes: never persist package paths, definitions or device messages.
        let record_phase = |event: &str, phase: &str, started: std::time::Instant,
                            metadata: serde_json::Value| {
            transfer_log::record("widget", event, serde_json::json!({
                "transferId": &transfer_id,
                "phase": phase,
                "elapsedMs": started.elapsed().as_millis(),
                "transactionElapsedMs": transaction_started.elapsed().as_millis(),
                "metadata": metadata,
            }));
        };

        let mut entries = Self::prepare_widget_delivery(widget_id, widget_dir, binding_overrides,
            center_title, Some(&install_status.capabilities))?;
        // Library selection can change while waiting for another asset
        // transfer or assembling the payload. Check before either begin mode.
        // Drafts and bundled paths are deliberately outside the library check.
        if !repair_resources && expected_link.is_some() {
            crate::component_library::require_selected_for_install(widget_dir, widget_id)?;
        }
        crate::program_autostart::native::component_changed(widget_id,false);
        if repair_resources && entries.iter().any(|(path, _)| path == crate::wasm_audio::DEVICE_PATH) {
            return Err("离线音频组件需要使用「保存并同步」重新安装完整资源".into());
        }
        if !repair_resources && widget_transaction::supports_sorted_widget_transfer(&install_status.capabilities, &entries) {
            entries.retain(|(_, bytes)| !bytes.is_empty());
            entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            return self.install_widget_file_transfer(
                expected_board_device_id, widget_id, connection_id, &install_status.capabilities,
                &entries, on_progress,
            );
        }
        widget_transaction::check_legacy_widget_frames(&transfer_id, &entries)?;

        // 3) begin - register ack waiter BEFORE sending so we don't miss
        //    a very-fast reply on a healthy board (~50ms).
        // The same connection snapshot that binds every send negotiates this
        // optimization. Old peers retain their exact legacy begin envelope;
        // repairs always take the original physical repair transaction.
        let begin_payload=widget_transaction::build_widget_begin_payload(&transfer_id,widget_id,repair_resources,&install_status.capabilities);
        let begin_rx = self.register_widget_ack_waiter(&transfer_id, "begin", None, None)?;
        let begin_started = std::time::Instant::now();
        record_phase("phase_started", "begin", begin_started,
            serde_json::json!({"timeoutMs": begin_ack_timeout.as_millis()}));
        if let Err(error)=send_bound("widget/begin",&begin_payload){
            record_phase("phase_send_failed", "begin", begin_started, serde_json::json!({}));
            self.remove_widget_ack_waiter(&transfer_id,"begin",None,None);return Err(error);
        }
        match begin_rx.recv_timeout(begin_ack_timeout) {
            Ok(ack) => {
                record_phase("phase_ack", "begin", begin_started,
                    serde_json::json!({"ok": ack.get("ok").and_then(|v| v.as_bool())}));
                if ack.get("ok").and_then(serde_json::Value::as_bool).is_none() {
                    self.remove_widget_ack_waiter(&transfer_id,"begin",None,None);
                    return Err("组件开始回执格式未确认，结果未知；不会自动重发或取消传输。".into());
                }
                if ack.get("ok").and_then(|v| v.as_bool()) == Some(false) {
                    self.remove_widget_ack_waiter(&transfer_id, "begin", None, None);
                    if ack["errorCode"]=="begin_audio_busy" {return Err(component_install_audio::BEGIN_BUSY.into());}
                    let msg = ack
                        .get("msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("板端拒绝组件传输开始");
                    return Err(format!("widget begin rejected: {}", msg));
                }
            }
            Err(error) => {
                record_phase(if matches!(error, std::sync::mpsc::RecvTimeoutError::Timeout) {
                    "phase_timed_out"
                } else { "phase_wait_disconnected" }, "begin", begin_started, serde_json::json!({}));
                self.remove_widget_ack_waiter(&transfer_id, "begin", None, None);
                return Err(format_widget_ack_timeout(&transfer_id, "begin"));
            }
        }

        // 4) chunks. Skip zero-byte files (.keep markers). P4 acknowledges each
        // file with decoded size + checksum validation. Unknown or rejected
        // chunks stop this intent; metadata conflict never authorizes a replay.
        let b64 = base64::engine::general_purpose::STANDARD;
        let total = entries.len() as u32;
        let mut sent_bytes: u64 = 0;
        for (i, (rel, bytes)) in entries.iter().enumerate() {
            if bytes.is_empty() {
                continue;
            }
            for (chunk_index,bytes) in bytes.chunks(widget_transaction::legacy_chunk_bytes(rel, bytes.len())).enumerate(){
            let chunk_index=chunk_index as u32;
            let encoded = b64.encode(bytes);
            let checksum = asset_checksum_hex(bytes);
            {
                let attempt = 1usize;
                let chunk_rx =
                    self.register_widget_ack_waiter(&transfer_id, "chunk", Some(rel), Some(chunk_index))?;
                #[cfg(test)] installer_acceptance::attempt(&transfer_id,rel,chunk_index);
                let chunk_started = std::time::Instant::now();
                let chunk_metadata = |ok: Option<bool>| serde_json::json!({
                    "fileIndex": i, "chunkIndex": chunk_index, "attempt": attempt,
                    "decodedSize": bytes.len(), "ok": ok,
                    "timeoutMs": chunk_ack_timeout.as_millis(),
                });
                record_phase("phase_started", "chunk", chunk_started, chunk_metadata(None));
                if let Err(error) = send_bound("widget/chunk",&build_widget_chunk_payload(&transfer_id,rel,&encoded,chunk_index,bytes.len(),&checksum)) {
                    record_phase("phase_send_failed", "chunk", chunk_started, chunk_metadata(None));
                    #[cfg(test)] installer_acceptance::outcome(&transfer_id,rel,chunk_index,"send_failed_unknown");
                    self.remove_widget_ack_waiter(&transfer_id, "chunk", Some(rel), Some(chunk_index));
                    return Err(error);
                }
                let chunk_reply = if is_ble {
                    chunk_rx.recv_timeout(chunk_ack_timeout)
                } else {
                    chunk_rx.recv_timeout(WIDGET_CHUNK_ACK_TIMEOUT)
                };
                match chunk_reply {
                    Ok(ack) if ack.get("ok").and_then(|value| value.as_bool()) == Some(true) => {
                        record_phase("phase_ack", "chunk", chunk_started, chunk_metadata(Some(true)));
                        #[cfg(test)] installer_acceptance::outcome(&transfer_id,rel,chunk_index,"acknowledged");
                    }
                    Ok(ack) if ack.get("ok").and_then(serde_json::Value::as_bool) == Some(false) => {
                        record_phase("phase_ack", "chunk", chunk_started, chunk_metadata(Some(false)));
                        #[cfg(test)] installer_acceptance::outcome(&transfer_id,rel,chunk_index,"rejected_no_replay");
                        // Even a real metadata conflict is not permission to
                        // overwrite/re-send that chunk under the old intent.
                        let message = ack.get("msg").and_then(serde_json::Value::as_str).unwrap_or("widget chunk rejected");
                        return Err(format!("widget chunk rejected; no automatic retry: {message}"));
                    }
                    Ok(_) => {
                        record_phase("phase_ack_invalid", "chunk", chunk_started, chunk_metadata(None));
                        #[cfg(test)] installer_acceptance::outcome(&transfer_id,rel,chunk_index,"ack_unknown_no_replay");
                        self.remove_widget_ack_waiter(&transfer_id,"chunk",Some(rel),Some(chunk_index));
                        return Err("组件数据回执格式未确认，已停止发送且不会自动重发。请先刷新设备清单核对结果。".into());
                    }
                    Err(error) => {
                        record_phase(if matches!(error, std::sync::mpsc::RecvTimeoutError::Timeout) {
                            "phase_timed_out"
                        } else { "phase_wait_disconnected" }, "chunk", chunk_started, chunk_metadata(None));
                        #[cfg(test)] installer_acceptance::outcome(&transfer_id,rel,chunk_index,"ack_unknown_no_replay");
                        self.remove_widget_ack_waiter(&transfer_id, "chunk", Some(rel), Some(chunk_index));
                        // Unknown outcome: never replay this chunk, commit or abort.
                        return Err("组件数据回执未确认，已停止发送且不会自动重发。请先刷新设备清单核对结果，再决定后续处理。".into());
                    }
                }
            }
            sent_bytes += encoded.len() as u64;
            }
            on_progress(i as u32 + 1, total, sent_bytes);
        }

        // 5) commit - wait for board to finish decode+rename+activate so the
        // caller's "success" toast lines up with the device actually showing
        // the new widget.
        let commit_rx = self.register_widget_ack_waiter(&transfer_id, "commit", None, None)?;
        let commit_started = std::time::Instant::now();
        record_phase("phase_started", "commit", commit_started,
            serde_json::json!({"timeoutMs": WIDGET_COMMIT_ACK_TIMEOUT.as_millis(),
                "files": total, "encodedBytes": sent_bytes}));
        if let Err(error)=send_bound("widget/commit",&serde_json::json!({"transferId":transfer_id,"widgetId":widget_id})){
            record_phase("phase_send_failed", "commit", commit_started, serde_json::json!({}));
            self.remove_widget_ack_waiter(&transfer_id,"commit",None,None);return Err(error);
        }
        match commit_rx.recv_timeout(WIDGET_COMMIT_ACK_TIMEOUT) {
            Ok(ack) => {
                record_phase("phase_ack", "commit", commit_started,
                    serde_json::json!({"ok": ack.get("ok").and_then(|v| v.as_bool())}));
                if ack.get("ok").and_then(serde_json::Value::as_bool).is_none() {
                    return Err("组件提交回执格式未确认，结果未知；不会自动重发或取消传输。".into());
                }
                if ack.get("ok").and_then(|v| v.as_bool()) == Some(false) {
                    let msg = ack
                        .get("msg")
                        .and_then(|v| v.as_str())
                        .unwrap_or("板端组件提交失败")
                        .to_string();
                    return Err(msg);
                }
            }
            Err(error) => {
                record_phase(if matches!(error, std::sync::mpsc::RecvTimeoutError::Timeout) {
                    "phase_timed_out"
                } else { "phase_wait_disconnected" }, "commit", commit_started, serde_json::json!({}));
                self.remove_widget_ack_waiter(&transfer_id, "commit", None, None);
                return Err(format_widget_ack_timeout(&transfer_id, "commit"));
            }
        }
        record_phase("transaction_completed", "commit", commit_started,
            serde_json::json!({"files": total, "encodedBytes": sent_bytes}));
        Ok((total, sent_bytes))
    }

    fn widget_transfer_status(
        &self, board: &str, connection_id: u64, id: &str, digest: &str, expected_boot: Option<&str>,
    ) -> Result<WidgetTransferStatus, String> {
        use std::sync::atomic::AtomicU32;
        static NONCE: AtomicU32 = AtomicU32::new(1);
        let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
        let receiver = self.register_widget_ack_waiter(id, "status", None, Some(nonce))?;
        let request = serde_json::json!({"transferId":id,"packageSha256":digest,"index":nonce});
        let status_timeout = if crate::ble_transport::is_ble_generation(connection_id) {
            WIDGET_CHUNK_ACK_TIMEOUT.max(Duration::from_secs(5))
        } else {
            WIDGET_CHUNK_ACK_TIMEOUT
        };
        let result = self.send_inner_for_boot("widget/status", &request, true, Some(board), Some(connection_id),
            None, None, false, expected_boot)
            .and_then(|()| receiver.recv_timeout(status_timeout)
                .map_err(|_| "无法确认设备上的组件传输状态，重新连接后可继续。".to_owned()));
        self.remove_widget_ack_waiter(id, "status", None, Some(nonce));
        let reply = result?;
        match (reply["ok"].as_bool(), reply["state"].as_str()) {
            (Some(true), Some("missing")) => Ok(WidgetTransferStatus::Missing),
            (Some(true), Some("pending")) => reply["nextSequence"].as_u64()
                .and_then(|n| usize::try_from(n).ok()).map(WidgetTransferStatus::Pending)
                .ok_or_else(|| "设备返回的组件续传位置无效".into()),
            (Some(true), Some("committed")) => Ok(WidgetTransferStatus::Committed),
            (Some(true), Some("busy")) => Err("设备正在处理组件，稍后可继续同步。".into()),
            _ => Err("设备返回的组件传输状态无效".into()),
        }
    }

    fn install_widget_file_transfer<F>(
        &self, board: &str, widget: &str, connection_id: u64, caps: &serde_json::Value,
        entries: &[(String, Vec<u8>)], on_progress: F,
    ) -> Result<(u32, u64), String>
    where F: Fn(u32, u32, u64) {
        use base64::Engine;
        use widget_transaction::{WIDGET_FILE_CHUNK_BYTES as CHUNK, WIDGET_FILE_TRANSFER};

        let is_ble = crate::ble_transport::is_ble_generation(connection_id);
        let begin_ack_timeout = if is_ble { WIDGET_BEGIN_ACK_TIMEOUT.max(Duration::from_secs(5)) } else { WIDGET_BEGIN_ACK_TIMEOUT };
        let chunk_ack_timeout = if is_ble { WIDGET_CHUNK_ACK_TIMEOUT.max(Duration::from_secs(5)) } else { WIDGET_CHUNK_ACK_TIMEOUT };
        let (digest, total_bytes) = widget_transaction::widget_package_digest(entries)?;
        let total_files = entries.len() as u32;
        let total_chunks: usize = entries.iter().map(|(_, data)| data.len().div_ceil(CHUNK)).sum();
        let (id, retrying) = {
            let mut intent = self.widget_resume.lock().map_err(|e| e.to_string())?;
            if let Some(existing) = intent.as_ref().filter(|t| t.board == board && t.widget == widget && t.digest == digest) {
                (existing.id.clone(), true)
            } else {
                let id = format!("widget-install-{}", uuid::Uuid::new_v4());
                *intent = Some(WidgetTransferIntent {
                    board: board.into(), widget: widget.into(), digest: digest.clone(), id: id.clone(),
                });
                (id, false)
            }
        };
        let status = || self.widget_transfer_status(board, connection_id, &id, &digest,
            caps["debugBootId"].as_str().filter(|id| !id.is_empty()));
        let completed = || -> Result<(u32, u64), String> {
            *self.widget_resume.lock().map_err(|e| e.to_string())? = None;
            on_progress(total_files, total_files, total_bytes as u64);
            Ok((total_files, total_bytes as u64))
        };
        let send_phase = |topic: &str, phase: &str, payload: &serde_json::Value,
                          path: Option<&str>, index: Option<u32>, timeout: Duration|
            -> Result<Option<serde_json::Value>, String> {
            let receiver = self.register_widget_ack_waiter(&id, phase, path, index)?;
            let sent = self.send_inner_for_boot(topic,payload,true,Some(board),Some(connection_id),None,None,false,
                caps["debugBootId"].as_str().filter(|id|!id.is_empty()));
            let reply = sent.ok().and_then(|()| receiver.recv_timeout(timeout).ok());
            self.remove_widget_ack_waiter(&id, phase, path, index);
            Ok(reply.filter(|ack| ack["ok"].is_boolean()))
        };
        let first = if retrying { status()? } else { WidgetTransferStatus::Missing };
        let skip = match first {
            WidgetTransferStatus::Committed => return completed(),
            WidgetTransferStatus::Pending(next) => next,
            WidgetTransferStatus::Missing => {
                let mut begin = widget_transaction::build_widget_begin_payload(&id, widget, false, caps);
                begin["transferProtocol"] = WIDGET_FILE_TRANSFER.into();
                begin["packageSha256"] = digest.clone().into();
                begin["fileCount"] = total_files.into();
                begin["totalBytes"] = total_bytes.into();
                match send_phase("widget/begin", "begin", &begin, None, None, begin_ack_timeout)? {
                    Some(ack) if ack["ok"] == true => 0,
                    Some(ack) if ack["errorCode"]=="begin_audio_busy" => return Err(component_install_audio::BEGIN_BUSY.into()),
                    Some(ack) => return Err(ack["msg"].as_str().unwrap_or("设备拒绝开始组件同步").into()),
                    None => match status()? {
                        WidgetTransferStatus::Pending(next) => next,
                        WidgetTransferStatus::Committed => return completed(),
                        WidgetTransferStatus::Missing => return Err("设备未确认开始组件同步，重新同步可继续。".into()),
                    },
                }
            }
        };
        if skip > total_chunks {
            return Err("设备返回的组件续传位置超过传输清单".into());
        }

        let mut sequence = 0;
        let mut sent_bytes = 0;
        for (file_index, (path, data)) in entries.iter().enumerate() {
            for (index, chunk) in data.chunks(CHUNK).enumerate() {
                if sequence >= skip {
                    let encoded = base64::engine::general_purpose::STANDARD.encode(chunk);
                    let mut payload = build_widget_chunk_payload(&id, path, &encoded, index as u32,
                        chunk.len(), &asset_checksum_hex(chunk));
                    payload["index"] = index.into();
                    payload["fileIndex"] = file_index.into();
                    payload["fileBytes"] = data.len().into();
                    payload["offset"] = (index * CHUNK).into();
                    payload["sequence"] = sequence.into();
                    widget_transaction::check_widget_wire_frame(path, &payload, 0)?;
                    let started = Instant::now();
                    let mut confirmed = false;
                    for attempt in 1..=WIDGET_CHUNK_MAX_ATTEMPTS {
                        let reply = send_phase("widget/chunk", "chunk", &payload, Some(path),
                            Some(index as u32), chunk_ack_timeout)?;
                        let ok = reply.as_ref().and_then(|ack| ack["ok"].as_bool());
                        transfer_log::record("widget", if ok.is_some() { "phase_ack" } else { "phase_timed_out" },
                            serde_json::json!({"phase":"chunk","fileIndex":file_index,"chunkIndex":index,
                                "sequence":sequence,"decodedSize":chunk.len(),"attempt":attempt,
                                "elapsedMs":started.elapsed().as_millis(),"ok":ok}));
                        match ok {
                            Some(true) => { confirmed = true; break; }
                            Some(false) => {
                                let ack = reply.as_ref().expect("validated acknowledgement");
                                if ack["errorCode"] == "chunk_audio_busy" {
                                    return Err("同步期间音频资源被占用，组件尚未提交。请稍后重新检查。".into());
                                }
                                return Err(format!("组件资源 {path}：{}", ack["msg"].as_str().unwrap_or("设备拒绝该数据块")));
                            }
                            None => match status()? {
                                WidgetTransferStatus::Pending(next) if next == sequence + 1 => { confirmed = true; break; }
                                WidgetTransferStatus::Pending(next) if next == sequence => {}
                                WidgetTransferStatus::Committed => return completed(),
                                _ => return Err("设备的组件传输位置已变化，重新同步可继续。".into()),
                            },
                        }
                    }
                    if !confirmed {
                        return Err(format!("组件资源 {path} 的数据块 {index} 未确认，重新同步可继续。"));
                    }
                }
                sequence += 1;
            }
            sent_bytes += data.len() as u64;
            on_progress(file_index as u32 + 1, total_files, sent_bytes);
        }

        let commit = serde_json::json!({"transferId":id,"widgetId":widget,"packageSha256":digest});
        let started = Instant::now();
        let retry_window = Duration::from_millis(3500);
        let mut backoff = [100, 250, 500, 850, 1300].into_iter().map(Duration::from_millis);
        let mut attempt = 1u32;
        loop {
            // Each retry uses a distinct ACK key. The package identity and
            // the original board/connection fence remain bound by send_phase.
            let index = (attempt > 1).then_some(attempt);
            let mut payload = commit.clone();
            if let Some(index) = index {
                payload["index"] = index.into();
            }
            let attempt_started = Instant::now();
            transfer_log::record("widget", "phase_started", serde_json::json!({
                "phase":"commit", "files":total_files, "bytes":total_bytes, "attempt":attempt,
                "timeoutMs":WIDGET_COMMIT_ACK_TIMEOUT.as_millis()
            }));
            let reply = send_phase("widget/commit", "commit", &payload, None, index, WIDGET_COMMIT_ACK_TIMEOUT)?;
            let ok = reply.as_ref().and_then(|ack| ack["ok"].as_bool());
            let error_code = match reply.as_ref().and_then(|ack| ack["errorCode"].as_str()) {
                Some(code @ ("commit_storage_deferred" | "commit_audio_busy" | "commit_storage_interrupted")) => code,
                _ => "none",
            };
            transfer_log::record("widget", if ok.is_some() { "phase_ack" } else { "phase_timed_out" },
                serde_json::json!({"phase":"commit","attempt":attempt,"elapsedMs":attempt_started.elapsed().as_millis(),
                    "transactionElapsedMs":started.elapsed().as_millis(),"ok":ok,
                    "errorCode":transfer_log::widget_commit_log_code(error_code, reply.as_ref())}));
            match reply.as_ref() {
                Some(ack) if ack["ok"] == true => return completed(),
                Some(ack) => {
                    // Only the pre-write negative ACK authorizes repeating
                    // the commit. The board revalidates the same staged ID/digest.
                    if ok == Some(false) && error_code == "commit_storage_deferred" {
                        if let Some(delay) = backoff.next()
                            .filter(|delay| started.elapsed().saturating_add(*delay) <= retry_window)
                        {
                            std::thread::sleep(delay);
                            if started.elapsed() <= retry_window {
                                attempt += 1;
                                continue;
                            }
                        }
                    }
                    return Err(ack["msg"].as_str().unwrap_or("设备拒绝提交组件").into());
                }
                None => {
                    return match status() {
                        Ok(WidgetTransferStatus::Committed) => completed(),
                        _ => Err("组件提交结果尚未确认，请刷新设备组件清单核对。".into()),
                    };
                }
            }
        }
    }

    /// Transfer appearance video files and optional WAV cues to device via asset protocol.
    /// Reads manifest.json, sends each ok family's assets as base64 chunks.
    /// `app_data_dir` is the app's local data root (videoPath is relative to it).
    /// `on_progress` is called with (current_file, total_files, bytes_sent, total_bytes).
    /// Returns (file_count, byte_count).
    pub fn sync_appearance<F>(
        &self,
        appearance_dir: &std::path::Path,
        app_data_dir: &std::path::Path,
        expected_board_device_id: &str,
        expected_scope: Option<(u64, &str)>,
        on_progress: F,
    ) -> Result<(u32, u64), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        let _asset_transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|e| e.to_string())?;
        self.with_appearance_user_intent(expected_board_device_id, expected_scope, &_asset_transfer_guard, || {
        self.ensure_appearance_sync_not_cancelled(None)?;
        let manifest_path = appearance_dir.join("manifest.json");
        let manifest_str = std::fs::read_to_string(&manifest_path)
            .map_err(|e| format!("读取 manifest 失败: {}", e))?;
        let manifest: serde_json::Value = serde_json::from_str(&manifest_str)
            .map_err(|e| format!("解析 manifest 失败: {}", e))?;

        let families = manifest
            .get("families")
            .and_then(|v| v.as_array())
            .ok_or("manifest 中没有 families 数组")?;

        // Pre-calculate total files and bytes for progress reporting.
        let assets = collect_appearance_assets(families, appearance_dir, app_data_dir);
        let audio_device_paths =
            collect_appearance_audio_device_paths(families, appearance_dir, app_data_dir);
        let total_files: u32 = assets.len() as u32;
        let total_bytes: u64 = assets
            .iter()
            .filter_map(|asset| std::fs::metadata(&asset.source_path).ok())
            .map(|meta| meta.len())
            .sum();
        let digests = digest_appearance_assets(&assets)?;
        match self.plan_incremental_appearance_sync(&digests, &audio_device_paths) {
            Ok(AppearanceSyncPlan::Skip) => {
                eprintln!("[usb-appearance-ota] skip transfer: board assets already match");
                on_progress(0, total_files, 0, total_bytes);
                return Ok((0, 0));
            }
            Ok(AppearanceSyncPlan::AudioPatch(paths)) => {
                let changed_audio = assets
                    .iter()
                    .filter(|asset| paths.iter().any(|path| path == &asset.device_path))
                    .cloned()
                    .collect::<Vec<_>>();
                return self.sync_appearance_audio_patch(changed_audio, &on_progress);
            }
            Ok(AppearanceSyncPlan::Full) => {}
            Err(error) => {
                eprintln!(
                    "[usb-appearance-ota] remote stat unavailable; falling back to full sync: {}",
                    error
                );
            }
        }

        self.sync_appearance_full_with_legacy_fallback(
            &assets,
            total_files,
            total_bytes,
            &on_progress,
        )
        })
    }

    fn sync_appearance_full_with_legacy_fallback<F>(
        &self,
        assets: &[AppearanceAssetEntry],
        total_files: u32,
        total_bytes: u64,
        on_progress: &F,
    ) -> Result<(u32, u64), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        self.sync_appearance_full(assets,total_files,total_bytes,on_progress,AppearanceFullSyncMode::Verified)
    }

    fn sync_appearance_full<F>(
        &self,
        assets: &[AppearanceAssetEntry],
        total_files: u32,
        total_bytes: u64,
        on_progress: &F,
        mode: AppearanceFullSyncMode,
    ) -> Result<(u32, u64), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        let transfer_prefix = match mode {
            AppearanceFullSyncMode::Verified => "sync",
            AppearanceFullSyncMode::LegacyCommitOnly => "legacy-sync",
        };
        let transfer_id = format!(
            "{}-{}",
            transfer_prefix,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );

        eprintln!(
            "[usb-appearance-ota] begin transfer_id={} mode={:?} files={} bytes={}",
            transfer_id, mode, total_files, total_bytes
        );
        self.send_asset_begin_checked(&transfer_id, total_bytes)?;

        let mut file_count: u32 = 0;
        let mut byte_count: u64 = 0;
        on_progress(0, total_files, 0, total_bytes);

        for asset in assets {
            self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
            eprintln!(
                "[usb-appearance-ota] file family={} kind={} path={} mode={:?}",
                asset.family_name,
                asset.kind,
                asset.source_path.display(),
                mode
            );

            let open_label = if asset.kind == "audio" {
                "打开音效文件失败"
            } else {
                "打开视频文件失败"
            };
            let read_label = if asset.kind == "audio" {
                "读取音效失败"
            } else {
                "读取视频失败"
            };
            let mut file = std::fs::File::open(&asset.source_path)
                .map_err(|e| format!("{} {}: {}", open_label, asset.family_name, e))?;
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .map_err(|e| format!("{} {}: {}", read_label, asset.family_name, e))?;

            let file_size = buf.len() as u64;
            let checksum = asset_checksum_hex(&buf);
            let mut chunk_count = 0u64;
            for (i, chunk) in buf.chunks(APPEARANCE_ASSET_CHUNK_SIZE).enumerate() {
                self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(chunk);
                self.send_asset_chunk(&transfer_id, &asset.device_path, &b64, i as u32)?;
                chunk_count += 1;
                let _ = self.flush();
                std::thread::sleep(appearance_asset_chunk_delay(b64.len()));
                let chunk_bytes_sent =
                    std::cmp::min(((i + 1) * APPEARANCE_ASSET_CHUNK_SIZE) as u64, file_size);
                on_progress(
                    file_count,
                    total_files,
                    byte_count + chunk_bytes_sent,
                    total_bytes,
                );
            }
            if mode == AppearanceFullSyncMode::Verified {
                self.send_asset_file_commit_checked(
                    &transfer_id,
                    &asset.device_path,
                    file_size,
                    &checksum,
                    chunk_count,
                )?;
            }

            file_count += 1;
            byte_count += file_size;
            on_progress(file_count, total_files, byte_count, total_bytes);
        }

        self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
        self.send_asset_commit_checked(&transfer_id, file_count, byte_count)?;
        eprintln!(
            "[usb-appearance-ota] commit transfer_id={} mode={:?} sent_files={} sent_bytes={}",
            transfer_id, mode, file_count, byte_count
        );

        Ok((file_count, byte_count))
    }

    #[allow(dead_code)]
    pub fn sync_appearance_p4<F>(
        &self,
        appearance_dir: &std::path::Path,
        app_data_dir: &std::path::Path,
        expected_board_device_id: &str,
        use_device_builtin: bool,
        on_progress: F,
    ) -> Result<(u32, u64, bool), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        self.sync_appearance_p4_with_stages(
            appearance_dir,
            app_data_dir,
            expected_board_device_id,
            None,
            use_device_builtin,
            on_progress,
            |_, _| {},
        )
    }

    /// Same as `sync_appearance_p4`, and also names each pre-transfer step
    /// (cache query, remote comparison, slot preparation, device flash
    /// erase) so the UI is not a silent 0% before the first file byte.
    pub fn sync_appearance_p4_with_stages<F, S>(
        &self,
        appearance_dir: &std::path::Path,
        app_data_dir: &std::path::Path,
        expected_board_device_id: &str,
        expected_scope: Option<(u64, &str)>,
        use_device_builtin: bool,
        on_progress: F,
        on_stage: S,
    ) -> Result<(u32, u64, bool), String>
    where
        F: Fn(u32, u32, u64, u64),
        S: Fn(&'static str, Option<u8>),
    {
        let sync_started = Instant::now();
        let stage = |name: &'static str| {
            transfer_log::record(
                "appearance",
                "stage",
                serde_json::json!({
                    "stage": name,
                    "elapsedMs": sync_started.elapsed().as_millis() as u64,
                }),
            );
            on_stage(name, None);
        };
        let preparing = |update: transaction_waiters::AssetPreparation| {
            transfer_log::record("appearance", "stage", serde_json::json!({
                "stage": update.stage, "deviceElapsedMs": update.elapsed_ms,
                "erasePercent": update.percent, "elapsedMs": sync_started.elapsed().as_millis() as u64,
            }));
            on_stage(update.stage, update.percent);
        };
        let on_storage_wait = || stage("waiting_storage");
        let _asset_transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|error| error.to_string())?;
        self.with_appearance_user_intent(expected_board_device_id, expected_scope, &_asset_transfer_guard, || {
        let link = self.connected_link_status(expected_board_device_id)?;
        let is_ble = link.transport == "ble";
        let _ble_bulk = BleBulkGuard::acquire(&self.ble_bulk_active, is_ble);
        if is_ble && !use_device_builtin && link.capabilities["bleAppearanceChunks"] != true {
            return Err("当前固件不支持通过蓝牙同步形象资源，请使用 USB 或升级固件。".into());
        }
        self.ensure_appearance_sync_not_cancelled(None)?;
        if !is_ble && p4_native_usb_available() {
            if let Some(result)=self.native_appearance_or_fallback(||sync_appearance_p4_native(
                self,appearance_dir,app_data_dir,expected_board_device_id,use_device_builtin,
                &self.appearance_sync_cancel_requested,&on_progress,
            ))? {return Ok(result);}

        }

        if use_device_builtin {
            let started = Instant::now();
            let id = format!("builtin-{}", uuid::Uuid::new_v4());
            let state = self.query_p4_appearance_slots_before_submission(&id, &on_storage_wait)?;
            let slot = p4_builtin_slot(&state)?;
            self.ensure_appearance_sync_not_cancelled(None)?;
            if state.active_slot != Some(slot.slot) {
                self.activate_p4_appearance_slot(&id, slot.slot, &slot.pack_id)?;
            }
            transfer_log::record("appearance","builtin_activated",serde_json::json!({"files":0,"bytes":0,"elapsedMs":started.elapsed().as_millis()}));
            on_progress(0,0,0,0);
            return Ok((0,0,true));
        }
        let _ = app_data_dir;
        let assets = load_prepared_p4_appearance_pack(appearance_dir)?;
        self.ensure_appearance_sync_not_cancelled(None)?;

        let total_files: u32 = assets.len() as u32;
        let (total_bytes, raw_bytes) = p4_upload_sizes(&assets)?;
        let pack_id = p4_pack_id_from_assets(&assets)?;
        let force_full_sync = p4_force_full_sync_requested();
        if force_full_sync {
            eprintln!("[usb-p4-ota] forcing full transfer for hardware validation");
        }
        if !force_full_sync && self.supports_p4_appearance_slot_reuse() {
            stage("checking_cache");
            let cache_transfer_id = format!(
                "p4-slot-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            );
            match self.try_activate_cached_p4_pack(&cache_transfer_id, &pack_id, &on_storage_wait) {
                Ok(P4CachedPackActivation::Activated) => {
                    eprintln!(
                        "[usb-p4-ota] reactivated cached appearance pack_id={}",
                        pack_id
                    );
                    on_progress(0, total_files, 0, total_bytes);
                    return Ok((0, 0, true));
                }
                Ok(P4CachedPackActivation::AlreadyActive) => {
                    eprintln!(
                        "[usb-p4-ota] skip transfer: active slot already has pack_id={}",
                        pack_id
                    );
                    on_progress(0, total_files, 0, total_bytes);
                    return Ok((0, 0, false));
                }
                Ok(P4CachedPackActivation::NotFound) => {}
                // A slot-capable board must positively report a miss before any upload.
                Err(error) => return Err(error),
            }
        }
        if !force_full_sync && !is_ble {
            stage("comparing_assets");
            let digests = digest_appearance_assets(&assets)?;
            match self.plan_incremental_appearance_sync(&digests, &[]) {
                Ok(AppearanceSyncPlan::Skip) => {
                    eprintln!("[usb-p4-ota] skip transfer: board p4 assets already match");
                    on_progress(0, total_files, 0, total_bytes);
                    return Ok((0, 0, false));
                }
                Ok(AppearanceSyncPlan::Full) => {}
                Ok(AppearanceSyncPlan::AudioPatch(_)) => {}
                Err(error) => {
                    eprintln!(
                        "[usb-p4-ota] remote stat unavailable; falling back to full sync: {}",
                        error
                    );
                }
            }
        }

        let use_raw_chunks = !is_ble && self.supports_p4_raw_asset_chunks();
        let use_raw_slot = (use_raw_chunks || is_ble) && self.supports_p4_raw_appearance_slot();
        if use_raw_slot {
            if raw_bytes == 0 {
                return Err("整包形象缺少视频，已保留设备原素材。".into());
            }
            let capabilities = self.link_status().capabilities;
            let raw_capacity = capabilities
                .get("rawAppearanceCapacityBytes")
                .and_then(|value| value.as_u64())
                .or_else(|| {
                    capabilities
                        .get("appearance")
                        .and_then(|value| value.get("customCapacityBytes"))
                        .and_then(|value| value.as_u64())
                });
            if raw_capacity.is_some_and(|capacity| raw_bytes > capacity) {
                return Err(format!(
                    "P4 appearance videos require {raw_bytes} bytes but the custom slot only has {} bytes",
                    raw_capacity.unwrap_or_default()
                ));
            }
        }
        let payloads = p4_upload_snapshot(&assets, total_bytes, raw_bytes, &pack_id)?;
        let negotiated_baud = link.baud_rate;
        let preferred_chunk_size = if use_raw_chunks {
            p4_raw_chunk_size_for_link(&link)
        } else {
            P4_APPEARANCE_ASSET_CHUNK_SIZE
        };
        let run_transfer = |chunk_size: usize| -> Result<(u32, u64, bool), String> {
            let transfer_id = format!(
                "p4-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_millis()
            );
            if use_raw_slot {
                stage("preparing_slot");
            }
            if use_raw_slot && self.prepare_p4_raw_transfer_slot(&transfer_id, &on_storage_wait)? {
                eprintln!(
                    "[usb-p4-ota] activated slot0 before full sync so raw slot1 remains the transfer target"
                );
            }
            eprintln!(
                "[usb-p4-ota] begin transfer_id={} files={} bytes={} transport={} baud={} chunk_bytes={}",
                transfer_id,
                total_files,
                total_bytes,
                if use_raw_chunks {
                    "uart-raw-v1"
                } else {
                    "json-base64-v1"
                },
                negotiated_baud,
                chunk_size
            );
            transfer_log::record(
                "appearance",
                "transaction_started",
                serde_json::json!({
                    "transferId": transfer_id,
                    "boardDeviceId": expected_board_device_id,
                    "files": total_files,
                    "bytes": total_bytes,
                    "rawBytes": raw_bytes,
                    "transport": if use_raw_chunks { "uart-raw-v1" } else { "json-base64-v1" },
                    "baud": negotiated_baud,
                    "chunkBytes": chunk_size,
                    "packId": pack_id.as_str(),
                }),
            );
            let transfer_started = Instant::now();
            self.run_serial_asset_transaction(&transfer_id, || {
                // Legacy links get the original single begin response. Only
                // a negotiated UART link can stream preparation observations.
                stage("preparing_storage");
                self.ensure_appearance_sync_not_cancelled(None)?;
                let begin_started = Instant::now();
                self.send_asset_begin_checked_with_raw_bytes(
                    &transfer_id,
                    total_bytes,
                    use_raw_slot.then_some(raw_bytes),
                    if use_raw_chunks && link.capabilities["transport"]["rawAssetFastControl"] == true {
                        Some(&preparing)
                    } else { None },
                )?;
                transfer_log::record(
                    "appearance",
                    "begin_acknowledged",
                    serde_json::json!({
                        "transferId": transfer_id.as_str(),
                        "rawBytes": raw_bytes,
                        "elapsedMs": begin_started.elapsed().as_millis() as u64,
                    }),
                );
                stage("transferring");

                let mut file_count: u32 = 0;
                let mut byte_count: u64 = 0;
                let mut raw_timing = RawChunkTiming::default();
                on_progress(0, total_files, 0, total_bytes);

                for (asset, (_, buf)) in assets.iter().zip(&payloads) {
                    self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
                    eprintln!("[usb-p4-ota] transferring prepared asset kind={}", asset.kind);
                    let file_size = buf.len() as u64;
                    let checksum = asset_checksum_hex(buf);
                    transfer_log::record(
                        "appearance",
                        "file_started",
                        serde_json::json!({
                            "transferId": transfer_id.as_str(),
                            "family": asset.family_name.as_str(),
                            "kind": asset.kind,
                            "sourcePath": &asset.source_path,
                            "devicePath": asset.device_path.as_str(),
                            "size": file_size,
                            "checksum": checksum.as_str(),
                        }),
                    );
                    let mut chunk_count = 0u64;
                    for (i, chunk) in buf.chunks(chunk_size).enumerate() {
                        self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
                        if use_raw_chunks {
                            raw_timing.add(self.send_asset_raw_chunk_checked(
                                &transfer_id,
                                &asset.device_path,
                                chunk,
                                i as u32,
                            )?);
                        } else {
                            let b64 = base64::engine::general_purpose::STANDARD.encode(chunk);
                            let mut accepted = false;
                            let mut last_error = String::new();
                            for attempt in 1..=P4_APPEARANCE_CHUNK_DECODE_MAX_ATTEMPTS {
                                self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
                                match self.send_asset_chunk_checked(
                                    &transfer_id,
                                    &asset.device_path,
                                    &b64,
                                    chunk.len(),
                                    i as u32,
                                ) {
                                    Ok(()) => {
                                        accepted = true;
                                        break;
                                    }
                                    Err(error) if error.contains("base64 decode failed") => {
                                        last_error = error;
                                        eprintln!(
                                            "[usb-p4-ota] retry decoded chunk path={} index={} attempt={}",
                                            asset.device_path, i, attempt
                                        );
                                        thread::sleep(Duration::from_millis(10));
                                    }
                                    Err(error) => return Err(error),
                                }
                            }
                            if !accepted {
                                return Err(format!(
                                    "P4 asset chunk failed after {} decode attempts: path={} index={} error={}",
                                    P4_APPEARANCE_CHUNK_DECODE_MAX_ATTEMPTS,
                                    asset.device_path,
                                    i,
                                    last_error
                                ));
                            }
                        }
                        chunk_count += 1;
                        let chunk_bytes_sent = std::cmp::min(((i + 1) * chunk_size) as u64, file_size);
                        on_progress(
                            file_count,
                            total_files,
                            byte_count + chunk_bytes_sent,
                            total_bytes,
                        );
                    }
                    self.send_asset_file_commit_checked(
                        &transfer_id,
                        &asset.device_path,
                        file_size,
                        &checksum,
                        chunk_count,
                    )?;
                    transfer_log::record(
                        "appearance",
                        "file_committed",
                        serde_json::json!({
                            "transferId": transfer_id.as_str(),
                            "devicePath": asset.device_path.as_str(),
                            "size": file_size,
                            "checksum": checksum.as_str(),
                            "chunks": chunk_count,
                        }),
                    );

                    file_count += 1;
                    byte_count += file_size;
                    on_progress(file_count, total_files, byte_count, total_bytes);
                }

                self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
                stage("verifying_assets");
                self.send_asset_commit_checked(&transfer_id, file_count, byte_count)?;
                let elapsed = transfer_started.elapsed();
                let effective_bytes_per_sec = if elapsed.is_zero() {
                    0
                } else {
                    (byte_count as u128 * 1_000 / elapsed.as_millis().max(1)) as u64
                };
                eprintln!(
                    "[usb-p4-ota] commit transfer_id={} sent_files={} sent_bytes={} transport={} baud={} elapsed_ms={} effective_kib_s={:.1}",
                    transfer_id,
                    file_count,
                    byte_count,
                    if use_raw_chunks {
                        "uart-raw-v1"
                    } else {
                        "json-base64-v1"
                    },
                    negotiated_baud,
                    elapsed.as_millis(),
                    effective_bytes_per_sec as f64 / 1024.0
                );
                transfer_log::record(
                    "appearance",
                    "transaction_committed",
                    serde_json::json!({
                        "transferId": transfer_id.as_str(),
                        "files": file_count,
                        "bytes": byte_count,
                        "baud": negotiated_baud,
                        "elapsedMs": elapsed.as_millis(),
                        "effectiveBytesPerSecond": effective_bytes_per_sec,
                        "metadata": raw_timing.metadata(),
                    }),
                );

                Ok((file_count, byte_count, false))
            })
        };

        run_transfer(preferred_chunk_size)
        })
    }

    pub fn sync_appearance_p4_native_only<F>(
        &self,
        appearance_dir: &std::path::Path,
        app_data_dir: &std::path::Path,
        expected_board_device_id: &str,
        use_device_builtin: bool,
        on_progress: F,
    ) -> Result<(u32, u64, bool), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        let _asset_transfer_guard = self
            .asset_transfer_guard
            .lock()
            .map_err(|error| error.to_string())?;
        self.with_appearance_user_intent(expected_board_device_id, None, &_asset_transfer_guard, || {
        sync_appearance_p4_native(
            self,
            appearance_dir,
            app_data_dir,
            expected_board_device_id,
            use_device_builtin,
            self.appearance_sync_cancel_requested.as_ref(),
            on_progress,
        )
        })
    }

    fn plan_incremental_appearance_sync(
        &self,
        local: &[AppearanceAssetDigest],
        audio_device_paths: &[String],
    ) -> Result<AppearanceSyncPlan, String> {
        let transfer_id = format!(
            "stat-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
        let mut remote = HashMap::new();
        for asset in local {
            if let Some(stat) = self.send_asset_stat_checked(&transfer_id, &asset.device_path)? {
                remote.insert(asset.device_path.clone(), stat);
            }
        }
        let local_audio_paths = local
            .iter()
            .filter(|asset| asset.kind == "audio")
            .map(|asset| asset.device_path.as_str())
            .collect::<HashSet<_>>();
        let mut remote_has_removed_audio = false;
        for path in audio_device_paths {
            if local_audio_paths.contains(path.as_str()) {
                continue;
            }
            if let Some(stat) = self.send_asset_stat_checked(&transfer_id, path)? {
                remote.insert(path.clone(), stat);
                remote_has_removed_audio = true;
            }
        }
        Ok(plan_appearance_sync_from_digests(
            local,
            &remote,
            remote_has_removed_audio,
        ))
    }

    fn sync_appearance_audio_patch<F>(
        &self,
        assets: Vec<AppearanceAssetEntry>,
        on_progress: &F,
    ) -> Result<(u32, u64), String>
    where
        F: Fn(u32, u32, u64, u64),
    {
        if assets.iter().any(|asset| asset.kind != "audio") {
            return Err("音效增量 OTA 只能下发 WAV 文件".to_string());
        }
        let transfer_id = format!(
            "audio-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
        );
        let total_files: u32 = assets.len() as u32;
        let total_bytes: u64 = assets
            .iter()
            .filter_map(|asset| std::fs::metadata(&asset.source_path).ok())
            .map(|meta| meta.len())
            .sum();

        eprintln!(
            "[usb-appearance-ota] begin audio patch transfer_id={} files={} bytes={}",
            transfer_id, total_files, total_bytes
        );
        self.send_asset_begin_checked(&transfer_id, total_bytes)?;

        let mut file_count: u32 = 0;
        let mut byte_count: u64 = 0;
        on_progress(0, total_files, 0, total_bytes);

        for asset in assets {
            self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
            let mut file = std::fs::File::open(&asset.source_path)
                .map_err(|e| format!("打开音效文件失败 {}: {}", asset.family_name, e))?;
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .map_err(|e| format!("读取音效失败 {}: {}", asset.family_name, e))?;

            let file_size = buf.len() as u64;
            let checksum = asset_checksum_hex(&buf);
            let mut chunk_count = 0u64;
            for (i, chunk) in buf.chunks(APPEARANCE_ASSET_CHUNK_SIZE).enumerate() {
                self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(chunk);
                self.send_asset_chunk(&transfer_id, &asset.device_path, &b64, i as u32)?;
                chunk_count += 1;
                let _ = self.flush();
                std::thread::sleep(appearance_asset_chunk_delay(b64.len()));
                let chunk_bytes_sent =
                    std::cmp::min(((i + 1) * APPEARANCE_ASSET_CHUNK_SIZE) as u64, file_size);
                on_progress(
                    file_count,
                    total_files,
                    byte_count + chunk_bytes_sent,
                    total_bytes,
                );
            }
            self.send_asset_file_commit_checked(
                &transfer_id,
                &asset.device_path,
                file_size,
                &checksum,
                chunk_count,
            )?;

            file_count += 1;
            byte_count += file_size;
            on_progress(file_count, total_files, byte_count, total_bytes);
        }

        self.ensure_appearance_sync_not_cancelled(Some(&transfer_id))?;
        self.send_asset_patch_commit_checked(&transfer_id, file_count, byte_count)?;
        eprintln!(
            "[usb-appearance-ota] audio patch commit transfer_id={} sent_files={} sent_bytes={}",
            transfer_id, file_count, byte_count
        );
        Ok((file_count, byte_count))
    }

    /// Get current connection status
    pub fn status(&self) -> UsbConnectionStatus {
        if let Ok(mut connection) = self.connection.try_lock() {
            if let Some(c) = connection.as_mut() { self.refresh_pending_hello(c); }
            let mut snapshot = connection
                .as_ref()
                .map(usb_connection_status)
                .unwrap_or_else(disconnected_usb_status);
            snapshot.board_wedged = self.board_wedged.load(Ordering::Acquire);
            if let Ok(mut cached) = self.status_snapshot.lock() {
                *cached = snapshot.clone();
            }
            return snapshot;
        }

        let mut snapshot = self.status_snapshot
            .lock()
            .map(|snapshot| snapshot.clone())
            .unwrap_or_else(|_| disconnected_usb_status());
        snapshot.board_wedged = self.board_wedged.load(Ordering::Acquire);
        snapshot
    }

    pub fn board_wedged(&self) -> bool {
        self.board_wedged.load(Ordering::Acquire)
    }

    pub fn clear_board_wedged(&self) {
        self.board_wedged.store(false, Ordering::Release);
    }

    pub fn last_rx_activity_ms(&self) -> u64 {
        self.last_rx_activity_ms.load(std::sync::atomic::Ordering::Relaxed)
    }
}

fn usb_connection_status(connection: &UsbConnection) -> UsbConnectionStatus {
    let connected = connection.connected && !connection.cancel_reader.load(Ordering::Acquire);
    UsbConnectionStatus {
        connected,
        board_wedged: false,
        connection_id: if connected&&connection.connection_id!=0{connection.connection_id.to_string()}else{String::new()},
        boot_id: if connected{connection.capabilities["debugBootId"].as_str()
            .filter(|s|s.len()==16&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)))
            .unwrap_or_default().to_owned()}else{String::new()},
        port_name: connection.port_name.clone(),
        baud_rate: connection.baud_rate,
        board_device_id: connection.board_device_id.clone(),
        transport: "usb".to_string(),
        runtime: connection.runtime.clone(),
        device_model: connection.device_model.clone(),
        firmware: connection.firmware.clone(),
        build_id: connection.build_id.clone(),
        git_sha: connection.git_sha.clone(),
        build_dirty: connection.build_dirty,
        protocol_schema: connection.protocol_schema,
        wire_protocol: connection.wire_protocol.clone(),
        capabilities: if connected {
            connection.capabilities.clone()
        } else { serde_json::Value::Null },
    }
}

// Call while holding the connection lock, before releasing it or doing I/O.
// Every lifecycle transition must replace the snapshot, not just status polls.
fn cache_usb_status(cache: &Mutex<UsbConnectionStatus>, connection: Option<&UsbConnection>) {
    if let Ok(mut cached) = cache.lock() {
        *cached = connection.map(usb_connection_status).unwrap_or_else(disconnected_usb_status);
    }
}

fn disconnected_usb_status() -> UsbConnectionStatus {
    UsbConnectionStatus {
        connected: false,
        connection_id: String::new(),
        boot_id: String::new(),
        port_name: String::new(),
        baud_rate: 0,
        board_device_id: String::new(),
        transport: "mqtt".to_string(),
        runtime: String::new(),
        device_model: String::new(),
        firmware: String::new(),
        build_id: String::new(),
        git_sha: String::new(),
        build_dirty: false,
        protocol_schema: 0,
        wire_protocol: String::new(),
        capabilities: serde_json::Value::Null,
        board_wedged: false,
    }
}

fn first_json_string(payload: &serde_json::Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| payload.get(*key).and_then(|value| value.as_str()))
        .unwrap_or_default()
        .trim()
        .to_string()
}

fn apply_hello_payload_to_connection(conn: &mut UsbConnection, payload: &serde_json::Value) {
    let board_device_id =
        first_json_string(payload, &["boardDeviceId", "localDeviceId", "deviceId"]);
    if !board_device_id.is_empty() {
        conn.board_device_id = board_device_id;
    }
    let runtime = runtime_from_hello_payload(payload);
    if !runtime.is_empty() {
        conn.runtime = runtime;
    }
    let device_model = first_json_string(payload, &["deviceModel", "model", "boardModel"]);
    if !device_model.is_empty() {
        conn.device_model = device_model;
    }
    let firmware = first_json_string(payload, &["fw", "firmware", "firmwareVersion"]);
    if !firmware.is_empty() {
        conn.firmware = firmware;
    }
    let build_id = first_json_string(payload, &["buildId"]);
    if !build_id.is_empty() {
        conn.build_id = build_id;
    }
    let git_sha = first_json_string(payload, &["gitSha"]);
    if !git_sha.is_empty() {
        conn.git_sha = git_sha;
    }
    if let Some(build_dirty) = payload.get("buildDirty").and_then(|value| value.as_bool()) {
        conn.build_dirty = build_dirty;
    }
    if let Some(protocol_schema) = payload
        .get("protocolSchema")
        .and_then(|value| value.as_u64())
        .and_then(|value| u32::try_from(value).ok())
    {
        conn.protocol_schema = protocol_schema;
    }
    let wire_protocol = first_json_string(payload, &["wireProtocol", "protocol"]);
    if !wire_protocol.is_empty() {
        conn.wire_protocol = wire_protocol;
    }
    // HELLO capabilities are a snapshot, not a patch. Missing/new boot data
    // cannot inherit capabilities from a previous firmware generation.
    conn.capabilities = payload.get("capabilities").cloned().unwrap_or(serde_json::Value::Null);
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedP4Appearance {
    pub profile: String,
    pub pack_id: String,
    pub file_count: u32,
    pub byte_count: u64,
}


fn p4_ready_prepare_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn p4_ready_profile_root(appearance_dir: &Path, profile: P4ReadyProfile) -> PathBuf {
    appearance_dir.join(P4_READY_DIR_NAME).join(profile.id())
}

fn p4_existing_ready_profile(appearance_dir: &Path) -> (PathBuf, P4ReadyProfile) {
    let profile = P4ReadyProfile::for_appearance_dir(appearance_dir);
    let root = p4_ready_profile_root(appearance_dir, profile);
    // Legacy factory packs retain their identity. Custom v9/v10 caches used
    // container durations and must be regenerated from the original clips.
    if profile == P4_BUILTIN_READY_PROFILE && !root.exists() {
        let legacy_root = p4_ready_profile_root(appearance_dir, P4_LEGACY_READY_PROFILE);
        if legacy_root.exists() {
            return (legacy_root, P4_LEGACY_READY_PROFILE);
        }
    }
    (root, profile)
}

fn p4_ready_asset_path(profile_root: &Path, device_path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(device_path);
    if !device_path.starts_with("p4/")
        || device_path.contains('\\')
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(format!("invalid P4 ready asset path: {device_path}"));
    }
    Ok(profile_root.join(relative))
}

fn prepared_p4_summary(
    profile: P4ReadyProfile,
    assets: &[AppearanceAssetEntry],
    pack_id: String,
) -> Result<PreparedP4Appearance, String> {
    let byte_count = assets.iter().try_fold(0u64, |total, asset| {
        let size = std::fs::metadata(&asset.source_path)
            .map_err(|error| {
                format!(
                    "stat P4 ready asset failed {}: {}",
                    asset.source_path.display(),
                    error
                )
            })?
            .len();
        Ok::<u64, String>(total.saturating_add(size))
    })?;
    Ok(PreparedP4Appearance {
        profile: profile.id(),
        pack_id,
        file_count: u32::try_from(assets.len())
            .map_err(|_| "P4 ready pack contains too many files".to_string())?,
        byte_count,
    })
}

fn p4_ready_manifest(
    profile_root: &Path,
    profile: P4ReadyProfile,
) -> Result<serde_json::Value, String> {
    let manifest_path = profile_root.join("p4").join("manifest.json");
    let manifest_bytes = std::fs::read(&manifest_path).map_err(|error| {
        format!(
            "P4 ready pack is missing for profile {}: {} ({})",
            profile.id(),
            manifest_path.display(),
            error
        )
    })?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|error| format!("parse P4 ready manifest failed: {error}"))?;
    let manifest_fps = manifest.get("fps").and_then(|value| value.as_u64());
    let fps_matches = manifest_fps == Some(u64::from(profile.fps))
        || (profile == P4_CUSTOM_READY_PROFILE && manifest_fps == Some(u64::from(P4_APPEARANCE_FPS)));
    if manifest.get("format").and_then(|value| value.as_str()) != Some("p4-h264-v1")
        || manifest.get("codec").and_then(|value| value.as_str()) != Some("h264")
        || manifest.get("container").and_then(|value| value.as_str()) != Some("annex-b")
        || manifest.get("width").and_then(|value| value.as_u64())
            != Some(u64::from(P4_APPEARANCE_WIDTH))
        || !matches!(manifest["height"].as_u64().and_then(|h| u32::try_from(h).ok()),
            Some(P4_APPEARANCE_HEIGHT | P4_WIDE_CODED_HEIGHT))
        || !fps_matches
    {
        return Err(format!(
            "P4 ready manifest does not match profile {}",
            profile.id()
        ));
    }

    Ok(manifest)
}

pub(crate) fn prepared_p4_pack_identity(appearance_dir: &Path) -> Result<String, String> {
    appearance_edit::require_ready(appearance_dir)?;
    let (root, profile) = p4_existing_ready_profile(appearance_dir);
    let manifest = p4_ready_manifest(&root, profile)?;
    manifest["packId"].as_str().filter(|id| id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()))
        .map(str::to_owned).ok_or_else(|| "形象素材缺少有效的设备版本标识，请重新保存或导入。".to_owned())
}

fn load_p4_pack_from_profile_root(
    profile_root: &Path,
    profile: P4ReadyProfile,
) -> Result<(Vec<AppearanceAssetEntry>, PreparedP4Appearance), String> {
    inspect_p4_payloads(profile_root, profile, |path| std::fs::read(path))
}

fn inspect_p4_payloads(
    profile_root: &Path,
    profile: P4ReadyProfile,
    mut read_payload: impl FnMut(&Path) -> std::io::Result<Vec<u8>>,
) -> Result<(Vec<AppearanceAssetEntry>, PreparedP4Appearance), String> {
    let manifest_path = profile_root.join("p4").join("manifest.json");
    let manifest = p4_ready_manifest(profile_root, profile)?;
    let coded_height = manifest["height"].as_u64().ok_or("invalid P4 asset height")? as u32;
    let pack_fps = manifest["fps"].as_u64().unwrap_or(u64::from(profile.fps));
    let max_frames = if pack_fps == u64::from(P4_APPEARANCE_FPS) {
        P4_APPEARANCE_MAX_FRAMES
    } else {
        profile.max_frames
    };
    let families = manifest
        .get("families")
        .and_then(|value| value.as_array())
        .filter(|families| !families.is_empty())
        .ok_or_else(|| "P4 ready manifest contains no families".to_string())?;
    let mut assets = vec![AppearanceAssetEntry {
        family_name: "manifest".to_string(),
        kind: "p4-manifest",
        source_path: manifest_path,
        device_path: "p4/manifest.json".to_string(),
    }];
    // Retain manifest order for transfer. Aliases may share a payload only
    // when their role and every expected video property agree.
    #[derive(PartialEq)]
    enum Expected { Video(u64, u64), Audio }
    let mut expected = HashMap::new();
    let mut register = |family: &str, path: &str, spec: Expected| -> Result<(), String> {
        if path == "p4/manifest.json" { return Err("P4 manifest cannot be a media file".into()); }
        if let Some(previous) = expected.get(path) {
            if *previous != spec {
                return Err(format!("P4 ready family {family} has conflicting metadata for {path}"));
            }
            return Ok(());
        }
        assets.push(AppearanceAssetEntry {
            family_name: family.to_owned(),
            kind: match spec { Expected::Video(..) => "p4-h264", Expected::Audio => "p4-audio" },
            source_path: p4_ready_asset_path(profile_root, path)?,
            device_path: path.to_owned(),
        });
        expected.insert(path.to_owned(), spec);
        Ok(())
    };

    for family in families {
        let family_name = family
            .get("family")
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| "P4 ready family is missing its name".to_string())?
            .to_string();
        let device_path = family
            .get("path")
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| format!("P4 ready family {family_name} is missing its path"))?
            .to_string();
        let frame_count = family
            .get("frames")
            .and_then(|value| value.as_u64())
            .filter(|value| *value > 0 && *value <= u64::from(max_frames))
            .ok_or_else(|| format!("P4 ready family {family_name} has an invalid frame count"))?;
        let expected_stream_bytes = family
            .get("streamBytes")
            .and_then(|value| value.as_u64())
            .filter(|value| *value > 0 && *value <= u64::from(u32::MAX))
            .ok_or_else(|| format!("P4 ready family {family_name} has invalid streamBytes"))?;
        let family_fps = family
            .get("fps")
            .and_then(|value| value.as_u64())
            .filter(|value| *value > 0 && *value <= pack_fps)
            .ok_or_else(|| format!("P4 ready family {family_name} has an invalid fps"))?;
        let frame_duration_ms = family
            .get("frameDurationMs")
            .and_then(|value| value.as_u64())
            .filter(|value| *value > 0 && *value <= u64::from(u32::MAX))
            .ok_or_else(|| {
                format!("P4 ready family {family_name} has an invalid frameDurationMs")
            })?;
        let duration_ms = family
            .get("durationMs")
            .and_then(|value| value.as_u64())
            .filter(|value| *value > 0 && *value <= u64::from(u32::MAX))
            .ok_or_else(|| format!("P4 ready family {family_name} has an invalid durationMs"))?;
        let maximum_duration_ms = frame_duration_ms
            .checked_mul(frame_count)
            .ok_or_else(|| format!("P4 ready family {family_name} duration overflows"))?;
        let minimum_duration_ms = frame_duration_ms
            .saturating_sub(1)
            .saturating_mul(frame_count);
        if duration_ms <= minimum_duration_ms || duration_ms > maximum_duration_ms {
            return Err(format!(
                "P4 ready family {family_name} durationMs does not match its frame timing"
            ));
        }
        let _ = family_fps;

        register(&family_name, &device_path, Expected::Video(frame_count, expected_stream_bytes))?;
        if let Some(audio) = family.get("audioPath").and_then(|v| v.as_str()).filter(|p| !p.is_empty()) {
            register(&family_name, audio, Expected::Audio)?;
        }
    }

    let pack_id = appearance_transaction::p4_pack_id_from_manifest(&manifest)?;
    let mut identity_manifest = manifest;
    identity_manifest["packId"] = serde_json::Value::String(String::new());
    let manifest_identity =
        crate::json_canonical::canonical_vec(&identity_manifest).map_err(|error| error.to_string())?;
    let mut digest = appearance_transaction::p4_pack_digest(&manifest_identity);
    let mut ordered: Vec<_> = assets[1..].iter().collect();
    ordered.sort_unstable_by(|a, b| a.device_path.cmp(&b.device_path));
    for asset in ordered {
        // Validate and hash the same bytes, holding just one media file at once.
        let bytes = read_payload(&asset.source_path).map_err(|error| {
            format!("read P4 ready asset failed {}: {error}", asset.source_path.display())
        })?;
        match expected[&asset.device_path] {
            Expected::Video(frames, size) => {
                let actual = parse_p4_h264_stream(&bytes, P4_APPEARANCE_WIDTH, coded_height)?;
                if u64::from(actual.frames) != frames || u64::from(actual.stream_bytes) != size {
                    return Err(format!("P4 ready family {} frame index does not match {}",
                        asset.family_name, asset.source_path.display()));
                }
            }
            Expected::Audio => validate_p4_audio_wav(&bytes)?,
        }
        appearance_transaction::p4_pack_digest_file(&mut digest, &asset.device_path, bytes.len() as u64);
        digest.update(&bytes);
    }
    let computed_pack_id = format!("{:x}", digest.finalize());
    if computed_pack_id != pack_id {
        return Err(format!(
            "P4 ready pack checksum mismatch: manifest={pack_id} computed={computed_pack_id}"
        ));
    }
    let summary = prepared_p4_summary(profile, &assets, pack_id)?;
    Ok((assets, summary))
}

fn load_prepared_p4_appearance_pack(
    appearance_dir: &Path,
) -> Result<Vec<AppearanceAssetEntry>, String> {
    appearance_edit::require_ready(appearance_dir)?;
    let (root, profile) = p4_existing_ready_profile(appearance_dir);
    load_p4_pack_from_profile_root(&root, profile)
    .map(|(assets, _)| assets)
        .map_err(|error| {
            format!(
                "{error}. Re-save or re-import this appearance so Pet Manager can prepare it before device transfer"
            )
        })
}

pub(crate) fn prepared_p4_lan_files(
    appearance_dir: &Path,
) -> Result<(PreparedP4Appearance, Vec<(String, PathBuf)>), String> {
    appearance_edit::require_ready(appearance_dir)?;
    let (root, profile) = p4_existing_ready_profile(appearance_dir);
    let (assets, prepared) = load_p4_pack_from_profile_root(&root, profile)
        .map_err(|_| "设备素材未准备好，请在形象画廊重新保存或导入形象。")?;
    Ok((prepared, assets.into_iter().map(|asset| (asset.device_path, asset.source_path)).collect()))
}

pub fn inspect_prepared_p4_appearance(
    appearance_dir: &Path,
) -> Result<PreparedP4Appearance, String> {
    appearance_edit::require_ready(appearance_dir)?;
    let (root, profile) = p4_existing_ready_profile(appearance_dir);
    load_p4_pack_from_profile_root(&root, profile).map(|(_, prepared)| prepared)
}

pub fn prepared_p4_requires_system_cues(appearance_dir: &Path) -> Result<bool, String> {
    appearance_edit::require_ready(appearance_dir)?;
    let (root, profile) = p4_existing_ready_profile(appearance_dir);
    let manifest = p4_ready_manifest(&root, profile)?;
    Ok(manifest["systemCues"] == true)
}

// Keep the capacity decision local. A verified output pack alone cannot tell
// whether the source or the encoder has since changed.
fn p4_capacity_key(
    ffmpeg: &str, families: &[serde_json::Value], appearance_dir: &Path, app_data_dir: &Path,
) -> Option<String> {
    let mut sources = Vec::new();
    let mut hashes = HashMap::new();
    let mut hash = |path: &Path| -> Option<String> {
        if !hashes.contains_key(path) {
            hashes.insert(path.to_owned(), p4_file_sha256_hex(path).ok()?);
        }
        hashes.get(path).cloned()
    };
    for family in families.iter().filter(|f| f["ok"] == true) {
        let name = family["family"].as_str().unwrap_or("unknown");
        let Some(video) = family_video_path(family, name, appearance_dir, app_data_dir)
            .filter(|path| path.is_file()) else { continue };
        let audio = match p4_custom_audio_path(family, name, &video, appearance_dir, app_data_dir)
            .filter(|path| path.is_file()) {
            Some(path) => Some(hash(&path)?),
            None => None,
        };
        sources.push((name, hash(&video)?, audio));
    }
    let policy = (1, P4_CUSTOM_READY_PROFILE.id(), P4_LEGACY_READY_PROFILE.id(),
        P4_CLIP_STREAM_MAX_BYTES, P4_RAW_PACK_BUDGET_BYTES, P4_WIDE_CODED_HEIGHT,
        crate::codex_import::expected_platform_h264_encoder().ok()?.codec_name(),
        hash(Path::new(ffmpeg))?, sources);
    Some(format!("{:x}", Sha256::digest(serde_json::to_vec(&policy).ok()?)))
}

pub fn prepare_p4_appearance(
    appearance_dir: &Path,
    app_data_dir: &Path,
) -> Result<PreparedP4Appearance, String> {
    prepare_p4_appearance_from_source(appearance_dir, app_data_dir, None)
}

pub fn prepare_p4_appearance_if_needed(
    appearance_dir: &Path,
    app_data_dir: &Path,
) -> Result<PreparedP4Appearance, String> {
    {
        let _guard = p4_ready_prepare_lock()
            .lock()
            .map_err(|error| format!("lock P4 ready preparation failed: {error}"))?;
        if let Ok(existing) = inspect_prepared_p4_appearance(appearance_dir) {
            return Ok(existing);
        }
    }
    prepare_p4_appearance_from_source(appearance_dir, app_data_dir, None)
}

pub(crate) fn prepare_p4_appearance_from_source(
    appearance_dir: &Path,
    app_data_dir: &Path,
    bundled_clips: Option<&Path>,
) -> Result<PreparedP4Appearance, String> {
    let _guard = p4_ready_prepare_lock()
        .lock()
        .map_err(|error| format!("lock P4 ready preparation failed: {error}"))?;
    appearance_edit::prepare_source(appearance_dir, |manifest| {
        prepare_p4_manifest(appearance_dir, app_data_dir, bundled_clips, manifest, false)
    })
}

// The caller holds p4_ready_prepare_lock. The editor can verify a proposed
// manifest using the existing encoder and disk cache before publishing source changes.
fn prepare_p4_manifest(
    appearance_dir: &Path,
    app_data_dir: &Path,
    bundled_clips: Option<&Path>,
    manifest: &serde_json::Value,
    publishing_edit: bool,
) -> Result<PreparedP4Appearance, String> {
    let families = manifest
        .get("families")
        .and_then(|value| value.as_array())
        .ok_or_else(|| "appearance manifest contains no families array".to_string())?;

    let ready_base = appearance_dir.join(P4_READY_DIR_NAME);
    std::fs::create_dir_all(&ready_base)
        .map_err(|error| format!("create P4 ready directory failed: {error}"))?;
    let profile = P4ReadyProfile::for_appearance_dir(appearance_dir);
    let final_root = p4_ready_profile_root(appearance_dir, profile);
    let existing = load_p4_pack_from_profile_root(&final_root, profile)
        .ok()
        .map(|(_, prepared)| prepared);
    // Reuse the exact factory streams when preparing local Westie audio overrides.
    let cache_root = bundled_clips.map(|dir| p4_ready_profile_root(dir, profile))
        .unwrap_or_else(|| final_root.clone());
    let cached = if bundled_clips.is_some() {
        load_p4_pack_from_profile_root(&cache_root, profile)?;
        Some(p4_ready_manifest(&cache_root, profile)?)
    } else {
        existing.as_ref().and_then(|_| p4_ready_manifest(&cache_root, profile).ok())
    };
    let cached_fps = cached.as_ref().and_then(|m| m["fps"].as_u64());
    let cached_height = cached.as_ref().and_then(|m| m["height"].as_u64());
    // Only reuse streams named in the verified manifest. Paths are derived
    // from source content, so a renamed copy can reuse the same timing.
    let cached_durations: HashMap<PathBuf, u64> = cached.as_ref()
        .and_then(|m| m["families"].as_array())
        .into_iter().flatten()
        .filter_map(|f| Some((PathBuf::from(f["path"].as_str()?), f["durationMs"].as_u64()?)))
        .collect();
    let ffmpeg = crate::codex_import::resolve_ffmpeg()?;
    let capacity_receipt = ready_base.join(".capacity-fallback");
    let mut fallback_key = None;
    if profile == P4_CUSTOM_READY_PROFILE && cached_fps == Some(u64::from(P4_LEGACY_READY_PROFILE.fps)) {
        fallback_key = p4_capacity_key(&ffmpeg, families, appearance_dir, app_data_dir);
        if let (Some(key), Some(pack)) = (&fallback_key, &existing) {
            let expected = format!("{key} {}", pack.pack_id);
            if std::fs::read_to_string(&capacity_receipt).ok().as_ref() == Some(&expected) {
                return Ok(pack.clone());
            }
        }
    }
    let mut coded_height = if cached_height == Some(u64::from(P4_APPEARANCE_HEIGHT)) {
        // Preserve existing device pack identities when re-saving an appearance.
        P4_APPEARANCE_HEIGHT
    } else {
        p4_pack_coded_height(&ffmpeg, families, appearance_dir, app_data_dir, &cached_durations)
    };
    let mut encoding = profile;
    let (staging, prepared) = loop {
        let staging = tempfile::Builder::new()
            .prefix(".prepare-")
            .tempdir_in(&ready_base)
            .map_err(|error| format!("create P4 ready staging directory failed: {error}"))?;
        let reuse_cache = cached_fps == Some(u64::from(encoding.fps))
            && cached_height == Some(u64::from(coded_height));
        let mut retry_full_height = false;
        let staged = stage_p4_appearance_pack_with_exporter(
            encoding,
            coded_height,
            families,
            appearance_dir,
            app_data_dir,
            staging.path(),
            |input, output| {
                if let Some((relative, &duration_ms)) = output.strip_prefix(staging.path()).ok()
                    .filter(|_| reuse_cache)
                    .and_then(|path| cached_durations.get(path).map(|duration| (path, duration)))
                {
                    let cached_file = cache_root.join(relative);
                    // The staging exporter creates the output parent. A failed
                    // cache read falls back to encoding from the original clip.
                    if std::fs::copy(cached_file, output).is_ok() {
                        if let Some(stream) = std::fs::read(output).ok().and_then(|bytes| {
                            parse_p4_h264_stream(&bytes, P4_APPEARANCE_WIDTH, coded_height).ok()
                        }) {
                            return p4_exported_stream(encoding, duration_ms, stream.frames, stream.stream_bytes);
                        }
                    }
                }
                if bundled_clips.is_some() {
                    return Err("西高地视频与内置素材版本不匹配，请重新安装客户端。".into());
                }
                let exported = export_p4_h264_stream(&ffmpeg, input, output, encoding, coded_height);
                retry_full_height = exported.is_err() && coded_height < P4_APPEARANCE_HEIGHT;
                exported
            },
        );
        if retry_full_height {
            // A clip may change shape mid-stream or an encoder may reject the
            // smaller size. Retry the complete pack with the original canvas.
            coded_height = P4_APPEARANCE_HEIGHT;
            continue;
        }
        staged?;
        let (assets, prepared) = load_p4_pack_from_profile_root(staging.path(), profile)?;
        if bundled_clips.is_some() || p4_pack_fits_device_slot(&assets)? {
            break (staging, prepared);
        }
        if coded_height < P4_APPEARANCE_HEIGHT {
            // Encoder rate control can make a compact stream larger. Try the
            // other geometry at the same cadence before reducing the frame rate.
            coded_height = P4_APPEARANCE_HEIGHT;
            continue;
        }
        if profile == P4_BUILTIN_READY_PROFILE {
            return Err("西高地素材超出设备容量，请使用随客户端提供的内置素材。".to_string());
        }
        if encoding == P4_LEGACY_READY_PROFILE {
            return Err("形象素材以 15 FPS 打包后仍超出设备容量，请缩短动作视频或减少动作数量。".to_string());
        }
        if fallback_key.is_none() {
            fallback_key = p4_capacity_key(&ffmpeg, families, appearance_dir, app_data_dir);
        }
        encoding = P4_LEGACY_READY_PROFILE;
    };

    // The receipt includes the validated pack ID. An interrupted replacement
    // or a concurrent reader can at worst miss the cache.
    if profile == P4_CUSTOM_READY_PROFILE && encoding == P4_LEGACY_READY_PROFILE {
        if let Some(key) = fallback_key {
            if let Ok(mut file) = tempfile::NamedTempFile::new_in(&ready_base) {
                if write!(file, "{key} {}", prepared.pack_id).is_ok() {
                    let _ = file.persist(&capacity_receipt);
                }
            }
        }
    }
    if let Some(existing) = existing.filter(|existing| existing.pack_id == prepared.pack_id) {
        return Ok(existing);
    }

    if publishing_edit { appearance_edit::mark_pending(appearance_dir)?; }
    let backup = ready_base.join(format!(".replace-{}", uuid::Uuid::new_v4().simple()));
    if final_root.exists() {
        std::fs::rename(&final_root, &backup)
            .map_err(|error| format!("stage previous P4 ready pack failed: {error}"))?;
    }
    let staging_path = staging.keep();
    if let Err(error) = std::fs::rename(&staging_path, &final_root) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, &final_root);
        }
        let _ = std::fs::remove_dir_all(&staging_path);
        return Err(format!("activate prepared P4 ready pack failed: {error}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    eprintln!(
        "[p4-ready] prepared profile={} pack_id={} files={} bytes={} source={}",
        prepared.profile,
        prepared.pack_id,
        prepared.file_count,
        prepared.byte_count,
        appearance_dir.display()
    );
    Ok(prepared)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct P4ExportedStream {
    frames: u32,
    stream_bytes: u32,
    fps: u32,
    frame_duration_ms: u32,
    duration_ms: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct P4FrameSpec {
    family_name: String,
    device_path: String,
    frames: u32,
    stream_bytes: u32,
    fps: u32,
    frame_duration_ms: u32,
    duration_ms: u32,
    audio_device_path: Option<String>,
}

fn manifest_asset_path(
    family: &serde_json::Value,
    key: &str,
    app_data_dir: &Path,
) -> Option<PathBuf> {
    family
        .get(key)
        .and_then(|v| v.as_str())
        .filter(|p| !p.is_empty())
        .map(|p| {
            let path = Path::new(p);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                app_data_dir.join(path)
            }
        })
}

fn family_video_path(
    family: &serde_json::Value,
    family_name: &str,
    appearance_dir: &Path,
    app_data_dir: &Path,
) -> Option<PathBuf> {
    manifest_asset_path(family, "videoPath", app_data_dir).or_else(|| {
        let candidate = appearance_dir.join(format!("{}.mp4", family_name));
        candidate.exists().then_some(candidate)
    })
}

fn family_audio_path(
    family: &serde_json::Value,
    family_name: &str,
    video_path: &Path,
    appearance_dir: &Path,
    app_data_dir: &Path,
) -> Option<PathBuf> {
    manifest_asset_path(family, "audioPath", app_data_dir)
        .or_else(|| {
            let candidate = video_path.with_extension("wav");
            candidate.exists().then_some(candidate)
        })
        .or_else(|| {
            let candidate = appearance_dir.join(format!("{}.wav", family_name));
            candidate.exists().then_some(candidate)
        })
}

fn collect_appearance_assets(
    families: &[serde_json::Value],
    appearance_dir: &Path,
    app_data_dir: &Path,
) -> Vec<AppearanceAssetEntry> {
    let mut assets = Vec::new();
    for family in families {
        let ok = family.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if !ok {
            continue;
        }

        let family_name = family
            .get("family")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let Some(video_path) =
            family_video_path(family, &family_name, appearance_dir, app_data_dir)
        else {
            continue;
        };
        if !video_path.exists() {
            continue;
        }

        // Device activates files under terrier-clips after commit. Keep both
        // single and dotted family names intact, e.g. videos/working.mp4 and
        // videos/working.thinking.mp4. WAV cues live beside their matching MP4s.
        assets.push(AppearanceAssetEntry {
            family_name: family_name.clone(),
            kind: "video",
            source_path: video_path.clone(),
            device_path: format!("videos/{}.mp4", family_name),
        });

        if let Some(audio_path) = family_audio_path(
            family,
            &family_name,
            &video_path,
            appearance_dir,
            app_data_dir,
        ) {
            if audio_path.exists() {
                assets.push(AppearanceAssetEntry {
                    family_name: family_name.clone(),
                    kind: "audio",
                    source_path: audio_path,
                    device_path: format!("videos/{}.wav", family_name),
                });
            }
        }
    }
    assets
}

fn collect_appearance_audio_device_paths(
    families: &[serde_json::Value],
    appearance_dir: &Path,
    app_data_dir: &Path,
) -> Vec<String> {
    let mut paths = Vec::new();
    for family in families {
        let ok = family.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if !ok {
            continue;
        }

        let family_name = family
            .get("family")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let Some(video_path) =
            family_video_path(family, &family_name, appearance_dir, app_data_dir)
        else {
            continue;
        };
        if !video_path.exists() {
            continue;
        }

        paths.push(format!("videos/{}.wav", family_name));
    }
    paths
}

fn p4_safe_family_file_stem(family_name: &str) -> String {
    let stem = family_name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect::<String>();
    if stem.is_empty() {
        "unknown".to_string()
    } else {
        stem
    }
}

fn p4_file_sha256_hex(path: &Path) -> Result<String, String> {
    let mut file = std::fs::File::open(path)
        .map_err(|error| format!("open P4 source asset failed {}: {}", path.display(), error))?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer).map_err(|error| {
            format!("read P4 source asset failed {}: {}", path.display(), error)
        })?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn p4_content_addressed_video_path(sha256: &str) -> Result<String, String> {
    let prefix = sha256
        .get(..24)
        .ok_or_else(|| "P4 video SHA-256 is too short".to_string())?;
    Ok(format!("p4/families/sha256-{prefix}.h264"))
}

fn build_p4_h264_manifest(
    specs: &[P4FrameSpec],
    width: u32,
    height: u32,
    fps: u32,
    pack_id: &str,
) -> serde_json::Value {
    let p4_families = specs
        .iter()
        .filter(|spec| spec.frames > 0 && spec.stream_bytes > 0)
        .map(|spec| {
            let mut family = serde_json::json!({
                "family": spec.family_name,
                "path": spec.device_path,
                "frames": spec.frames,
                "streamBytes": spec.stream_bytes,
                "fps": spec.fps,
                "frameDurationMs": spec.frame_duration_ms,
                "durationMs": spec.duration_ms,
            });
            if let Some(audio_path) = spec.audio_device_path.as_deref() {
                family["audioPath"] = serde_json::json!(audio_path);
                family["audioSource"] = serde_json::json!("custom");
            }
            family
        })
        .collect::<Vec<_>>();

    serde_json::json!({
        "format": "p4-h264-v1",
        "systemCues": true,
        "packId": pack_id,
        "codec": "h264",
        "container": "annex-b",
        "width": width,
        "height": height,
        "fps": fps,
        "families": p4_families,
    })
}

pub(crate) fn ffmpeg_container_duration_ms(stderr: &[u8]) -> Option<u64> {
    let text = String::from_utf8_lossy(stderr);
    let marker = "Duration: ";
    for line in text.lines() {
        let Some((_, remainder)) = line.split_once(marker) else {
            continue;
        };
        let Some(value) = remainder.split(',').next().map(str::trim) else {
            continue;
        };
        let mut parts = value.split(':');
        let (Some(hours), Some(minutes), Some(seconds)) = (
            parts.next().and_then(|part| part.parse::<u64>().ok()),
            parts.next().and_then(|part| part.parse::<u64>().ok()),
            parts.next().and_then(|part| part.parse::<f64>().ok()),
        ) else {
            continue;
        };
        if parts.next().is_some() || !seconds.is_finite() || seconds < 0.0 {
            continue;
        }
        let duration_ms =
            ((hours as f64 * 3600.0 + minutes as f64 * 60.0 + seconds) * 1000.0).round();
        if duration_ms > 0.0 && duration_ms <= u64::MAX as f64 {
            return Some(duration_ms as u64);
        }
    }
    None
}

mod video_timeline;

fn probe_video_duration_ms(ffmpeg: &str, input: &Path) -> Result<u64, String> {
    let output = video_timeline::probe(
        crate::command_for_host(ffmpeg)
            .args(["-hide_banner", "-nostdin", "-i"])
            .arg(input)
            .args(["-map", video_timeline::TRACK, "-c:v", "copy"])
            .args(["-f", "framecrc", "pipe:1", "-nostats"]),
    )
    .map_err(|error| format!("run ffmpeg duration probe failed: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!(
            "ffmpeg duration probe failed for {}: {}",
            input.display(),
            if stderr.is_empty() {
                format!("exit {:?}", output.status.code())
            } else {
                stderr
            }
        ));
    }
    output.duration_ms
        .ok_or_else(|| format!("ffmpeg did not report a video duration for {}", input.display()))
}

fn p4_sampling_fps(profile: P4ReadyProfile, duration_ms: u64) -> f64 {
    let ceiling = f64::from(profile.fps);
    if duration_ms == 0 {
        return ceiling;
    }
    (f64::from(profile.max_frames) * 1000.0 / duration_ms as f64)
        .min(ceiling)
        .max(0.01)
}

// Count each staged file once, including the manifest and any custom audio.
fn p4_pack_fits_device_slot(assets: &[AppearanceAssetEntry]) -> Result<bool, String> {
    let mut bytes = 0u64;
    for asset in assets {
        let len = std::fs::metadata(&asset.source_path)
            .map_err(|error| format!("stat P4 ready asset failed {}: {error}", asset.source_path.display()))?
            .len();
        if asset.kind == "p4-h264" && len > u64::from(P4_CLIP_STREAM_MAX_BYTES) {
            return Ok(false);
        }
        bytes = bytes.saturating_add(len);
    }
    Ok(bytes <= P4_RAW_PACK_BUDGET_BYTES)
}

fn p4_exported_stream(
    profile: P4ReadyProfile,
    duration_ms: u64,
    frames: u32,
    stream_bytes: u32,
) -> Result<P4ExportedStream, String> {
    if frames == 0 || stream_bytes == 0 {
        return Err("P4 H.264 stream contains no frames".to_string());
    }
    let frame_count = u64::from(frames);
    let frame_duration_ms = duration_ms.max(1).div_ceil(frame_count);
    let fallback_fps =
        ((1000 + frame_duration_ms / 2) / frame_duration_ms).clamp(1, u64::from(profile.fps));
    Ok(P4ExportedStream {
        frames,
        stream_bytes,
        fps: fallback_fps as u32,
        frame_duration_ms: u32::try_from(frame_duration_ms)
            .map_err(|_| "P4 video frame duration exceeds u32".to_string())?,
        duration_ms: u32::try_from(duration_ms.max(1))
            .map_err(|_| "P4 video duration exceeds u32".to_string())?,
    })
}

fn p4_widescreen_probe_matches(output: &[u8]) -> bool {
    String::from_utf8_lossy(output).lines().any(|line| {
        let Some(dimensions) = line.strip_prefix("#dimensions 0:") else { return false };
        let Some((width, height)) = dimensions.trim().split_once('x') else { return false };
        width.parse() == Ok(P4_APPEARANCE_WIDTH)
            && height.parse::<u32>().is_ok_and(|h| (1..=P4_WIDE_CODED_HEIGHT).contains(&h))
    })
}

fn p4_pack_coded_height(
    ffmpeg: &str,
    families: &[serde_json::Value],
    appearance_dir: &Path,
    app_data_dir: &Path,
    cached_wide_streams: &HashMap<PathBuf, u64>,
) -> u32 {
    let mut checked = HashSet::new();
    let scale = format!(
        "scale={P4_APPEARANCE_WIDTH}:{P4_APPEARANCE_HEIGHT}:force_original_aspect_ratio=decrease"
    );
    for family in families.iter().filter(|family| family["ok"] == true) {
        let name = family["family"].as_str().unwrap_or("unknown");
        let Some(path) = family_video_path(family, name, appearance_dir, app_data_dir) else {
            continue;
        };
        if !path.is_file() || !checked.insert(path.clone()) {
            continue;
        }
        if !cached_wide_streams.is_empty() {
            let device_path = p4_file_sha256_hex(&path).and_then(|sha| p4_content_addressed_video_path(&sha));
            if device_path.is_ok_and(|p| cached_wide_streams.contains_key(Path::new(&p))) {
                continue;
            }
        }
        // Ask the same scaler that exports the clip, so display rotation is
        // applied before deciding how many lines the device needs to decode.
        let probe = video_timeline::probe(
            crate::command_for_host(ffmpeg)
                .args(["-v", "error", "-nostdin", "-i"])
                .arg(path)
                .args(["-map", video_timeline::TRACK, "-vf", &scale, "-an", "-frames:v", "1"])
                .args(["-c:v", "rawvideo", "-f", "framecrc", "pipe:1"]),
        );
        if !probe.is_ok_and(|p| p.status.success() && p4_widescreen_probe_matches(&p.dimensions)) {
            return P4_APPEARANCE_HEIGHT;
        }
    }
    if checked.is_empty() { P4_APPEARANCE_HEIGHT } else { P4_WIDE_CODED_HEIGHT }
}

fn build_p4_h264_ffmpeg_args(
    input: &Path,
    output: &Path,
    width: u32,
    height: u32,
    sampling_fps: f64,
    max_frames: u32,
    encoder: crate::codex_import::PlatformH264Encoder,
) -> Vec<String> {
    let mut args = vec![
        "-y".to_string(),
        "-v".to_string(),
        "error".to_string(),
        "-nostdin".to_string(),
        "-i".to_string(),
        input.display().to_string(),
        "-map".to_string(),
        video_timeline::TRACK.to_string(),
        "-vf".to_string(),
        format!(
            "fps={sampling_fps:.6},scale={width}:{P4_APPEARANCE_HEIGHT}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:black"
        ),
        "-frames:v".to_string(),
        max_frames.to_string(),
        "-an".to_string(),
        "-c:v".to_string(),
        encoder.codec_name().to_string(),
        "-profile:v".to_string(),
        encoder.profile_value().to_string(),
        "-level:v".to_string(),
        encoder.level_arg().to_string(),
        "-pix_fmt".to_string(),
        "nv12".to_string(),
        "-g".to_string(),
        max_frames.to_string(),
        "-bf".to_string(),
        "0".to_string(),
        "-refs".to_string(),
        "1".to_string(),
        "-b:v".to_string(),
        "900k".to_string(),
        "-maxrate".to_string(),
        "1200k".to_string(),
        "-bufsize".to_string(),
        "2400k".to_string(),
    ];
    encoder.append_quality_args(&mut args);
    // Do not insert an additional AUD into Media Foundation output. The P4
    // parser below still rejects missing/invalid frame boundaries. Retain the
    // existing AUD insertion for VideoToolbox.
    if encoder == crate::codex_import::PlatformH264Encoder::VideoToolbox {
        args.extend(["-bsf:v".to_string(), "h264_metadata=aud=insert".to_string()]);
    }
    args.extend([
        "-f".to_string(),
        "h264".to_string(),
        output.display().to_string(),
    ]);
    args
}

fn build_p4_audio_ffmpeg_args(input: &Path, output: &Path) -> Vec<String> {
    vec![
        "-y".to_string(),
        "-v".to_string(),
        "error".to_string(),
        "-i".to_string(),
        input.display().to_string(),
        "-map".to_string(),
        "0:a:0".to_string(),
        "-vn".to_string(),
        "-ac".to_string(),
        "1".to_string(),
        "-ar".to_string(),
        "16000".to_string(),
        "-c:a".to_string(),
        "pcm_s16le".to_string(),
        "-f".to_string(),
        "wav".to_string(),
        output.display().to_string(),
    ]
}

#[derive(Debug, Clone, Copy)]
struct P4AnnexBNal {
    start: usize,
    prefix_size: usize,
    end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct P4H264Stream {
    frames: u32,
    stream_bytes: u32,
}

fn p4_annex_b_nals(bytes: &[u8]) -> Vec<P4AnnexBNal> {
    let mut starts = Vec::new();
    let mut cursor = 0usize;
    while cursor + 3 <= bytes.len() {
        if cursor + 4 <= bytes.len() && bytes[cursor..cursor + 4] == [0, 0, 0, 1] {
            starts.push((cursor, 4usize));
            cursor += 4;
        } else if bytes[cursor..cursor + 3] == [0, 0, 1] {
            starts.push((cursor, 3usize));
            cursor += 3;
        } else {
            cursor += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(index, (start, prefix_size))| P4AnnexBNal {
            start: *start,
            prefix_size: *prefix_size,
            end: starts
                .get(index + 1)
                .map(|(next, _)| *next)
                .unwrap_or(bytes.len()),
        })
        .collect()
}

mod h264_geometry;

fn parse_p4_h264_stream(bytes: &[u8], width: u32, height: u32) -> Result<P4H264Stream, String> {
    if width == 0 || height == 0 || width & 1 != 0 || height & 1 != 0 {
        return Err("P4 H.264 width and height must be positive even values".to_string());
    }
    let mut access_units = 0u32;
    let mut slices_in_access_unit = 0u32;
    let mut has_sps = false;
    let mut has_pps = false;
    for nal in p4_annex_b_nals(bytes) {
        let payload_start = nal.start + nal.prefix_size;
        if payload_start >= nal.end {
            continue;
        }
        match bytes[payload_start] & 0x1f {
            1 | 5 => {
                if access_units == 0 {
                    return Err("P4 H.264 stream is missing access unit delimiters".to_string());
                }
                slices_in_access_unit = slices_in_access_unit.saturating_add(1);
                if slices_in_access_unit > 1 {
                    return Err(
                        "P4 H.264 stream must contain exactly one slice per access unit"
                            .to_string(),
                    );
                }
            }
            7 => {
                let sps = &bytes[payload_start..nal.end];
                if sps.len() < 4 || sps[1] != 66 || sps[3] > 30 {
                    return Err(
                        "P4 H.264 stream must use Baseline profile at level 3.0 or lower"
                            .to_string(),
                    );
                }
                if h264_geometry::matches(sps, width, height) != Some(true) {
                    return Err(format!("P4 H.264 SPS dimensions must match the {width}x{height} manifest"));
                }
                has_sps = true;
            }
            8 => has_pps = true,
            9 => {
                if access_units > 0 && slices_in_access_unit != 1 {
                    return Err(
                        "P4 H.264 stream must contain exactly one slice per access unit"
                            .to_string(),
                    );
                }
                access_units = access_units.saturating_add(1);
                slices_in_access_unit = 0;
            }
            _ => {}
        }
    }
    if access_units == 0 || slices_in_access_unit != 1 {
        return Err("P4 H.264 stream must contain exactly one slice per access unit".to_string());
    }
    if !has_sps || !has_pps {
        return Err("P4 H.264 stream is missing SPS, PPS, or video frames".to_string());
    }
    Ok(P4H264Stream {
        frames: access_units,
        stream_bytes: u32::try_from(bytes.len())
            .map_err(|_| "P4 H.264 stream is too large".to_string())?,
    })
}

fn validate_p4_audio_wav(bytes: &[u8]) -> Result<(), String> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("P4 audio cue is not a RIFF/WAVE file".to_string());
    }
    if bytes.len() > P4_APPEARANCE_AUDIO_MAX_BYTES {
        return Err(format!(
            "P4 audio cue exceeds {} bytes",
            P4_APPEARANCE_AUDIO_MAX_BYTES
        ));
    }

    let mut offset = 12usize;
    let mut format_ok = false;
    let mut data_ok = false;
    while offset + 8 <= bytes.len() {
        let chunk_size = u32::from_le_bytes(
            bytes[offset + 4..offset + 8]
                .try_into()
                .map_err(|_| "P4 WAV chunk size is invalid")?,
        ) as usize;
        let data_offset = offset + 8;
        let data_end = data_offset
            .checked_add(chunk_size)
            .ok_or("P4 WAV chunk size overflow")?;
        if data_end > bytes.len() {
            return Err("P4 WAV chunk exceeds file size".to_string());
        }
        match &bytes[offset..offset + 4] {
            b"fmt " if chunk_size >= 16 => {
                let audio_format =
                    u16::from_le_bytes(bytes[data_offset..data_offset + 2].try_into().unwrap());
                let channels =
                    u16::from_le_bytes(bytes[data_offset + 2..data_offset + 4].try_into().unwrap());
                let sample_rate =
                    u32::from_le_bytes(bytes[data_offset + 4..data_offset + 8].try_into().unwrap());
                let bits = u16::from_le_bytes(
                    bytes[data_offset + 14..data_offset + 16]
                        .try_into()
                        .unwrap(),
                );
                format_ok =
                    audio_format == 1 && channels == 1 && sample_rate == 16_000 && bits == 16;
            }
            b"data" => data_ok = chunk_size > 0 && chunk_size & 1 == 0,
            _ => {}
        }
        offset = data_end + (chunk_size & 1);
    }
    if !format_ok {
        return Err("P4 audio cue must be PCM 16 kHz mono 16-bit WAV".to_string());
    }
    if !data_ok {
        return Err("P4 audio cue has no aligned PCM data".to_string());
    }
    Ok(())
}

fn stage_p4_audio_cue(source: &Path, output: &Path) -> Result<(), String> {
    let bytes = std::fs::read(source)
        .map_err(|error| format!("read P4 audio cue failed {}: {}", source.display(), error))?;
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("create P4 audio directory failed: {}", error))?;
    }
    match validate_p4_audio_wav(&bytes) {
        Ok(()) => std::fs::write(output, bytes)
            .map_err(|error| format!("write P4 audio cue failed {}: {}", output.display(), error)),
        Err(source_error) => {
            let ffmpeg = crate::codex_import::resolve_ffmpeg().map_err(|error| {
                format!(
                    "{}; automatic P4 audio conversion is unavailable: {}",
                    source_error, error
                )
            })?;
            let result = crate::command_for_host(&ffmpeg)
                .args(build_p4_audio_ffmpeg_args(source, output))
                .output()
                .map_err(|error| {
                    format!(
                        "{}; start ffmpeg P4 audio conversion failed for {}: {}",
                        source_error,
                        source.display(),
                        error
                    )
                })?;
            if !result.status.success() {
                let _ = std::fs::remove_file(output);
                let stderr = String::from_utf8_lossy(&result.stderr).trim().to_string();
                return Err(format!(
                    "{}; ffmpeg P4 audio conversion failed for {}: {}",
                    source_error,
                    source.display(),
                    if stderr.is_empty() {
                        format!("exit {:?}", result.status.code())
                    } else {
                        stderr
                    }
                ));
            }
            let normalized = std::fs::read(output).map_err(|error| {
                format!(
                    "read normalized P4 audio cue failed {}: {}",
                    output.display(),
                    error
                )
            })?;
            if let Err(normalized_error) = validate_p4_audio_wav(&normalized) {
                let _ = std::fs::remove_file(output);
                return Err(format!(
                    "normalized P4 audio cue is invalid for {}: {}",
                    source.display(),
                    normalized_error
                ));
            }
            eprintln!(
                "[usb-p4-ota] normalized legacy audio cue to PCM 16 kHz mono 16-bit: {}",
                source.display()
            );
            Ok(())
        }
    }
}

fn collect_p4_asset_pack(
    staging_dir: &Path,
    specs: &[P4FrameSpec],
    width: u32,
    height: u32,
    fps: u32,
) -> Result<Vec<AppearanceAssetEntry>, String> {
    let mut payload_assets = Vec::new();
    let mut seen_device_paths = HashSet::new();
    for spec in specs
        .iter()
        .filter(|spec| spec.frames > 0 && spec.stream_bytes > 0)
    {
        if seen_device_paths.insert(spec.device_path.clone()) {
            let source_path = staging_dir.join(&spec.device_path);
            if !source_path.is_file() {
                return Err(format!("P4 帧文件不存在: {}", source_path.display()));
            }
            payload_assets.push(AppearanceAssetEntry {
                family_name: spec.family_name.clone(),
                kind: "p4-h264",
                source_path,
                device_path: spec.device_path.clone(),
            });
        }
        if let Some(device_path) = spec.audio_device_path.as_deref() {
            if !seen_device_paths.insert(device_path.to_string()) {
                continue;
            }
            let source_path = staging_dir.join(device_path);
            if !source_path.is_file() {
                return Err(format!(
                    "P4 audio cue is missing: {}",
                    source_path.display()
                ));
            }
            payload_assets.push(AppearanceAssetEntry {
                family_name: spec.family_name.clone(),
                kind: "p4-audio",
                source_path,
                device_path: device_path.to_string(),
            });
        }
    }

    let identity_manifest = build_p4_h264_manifest(specs, width, height, fps, "");
    let manifest_identity =
        crate::json_canonical::canonical_vec(&identity_manifest).map_err(|error| error.to_string())?;
    let pack_id = compute_p4_pack_id(&payload_assets, &manifest_identity)?;
    let manifest = build_p4_h264_manifest(specs, width, height, fps, &pack_id);
    let manifest_path = staging_dir.join("p4").join("manifest.json");
    if let Some(parent) = manifest_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("创建 P4 manifest 目录失败: {}", e))?;
    }
    std::fs::write(
        &manifest_path,
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| format!("写入 P4 manifest 失败: {}", e))?;

    let mut assets = vec![AppearanceAssetEntry {
        family_name: "manifest".to_string(),
        kind: "p4-manifest",
        source_path: manifest_path,
        device_path: "p4/manifest.json".to_string(),
    }];

    assets.extend(payload_assets);

    Ok(assets)
}

fn stage_p4_appearance_pack_with_exporter<F>(
    profile: P4ReadyProfile,
    coded_height: u32,
    families: &[serde_json::Value],
    appearance_dir: &Path,
    app_data_dir: &Path,
    staging_dir: &Path,
    mut exporter: F,
) -> Result<Vec<AppearanceAssetEntry>, String>
where
    F: FnMut(&Path, &Path) -> Result<P4ExportedStream, String>,
{
    let frames_dir = staging_dir.join("p4").join("families");
    std::fs::create_dir_all(&frames_dir).map_err(|e| format!("创建 P4 帧目录失败: {}", e))?;

    let mut specs = Vec::new();
    let mut shared_videos: HashMap<String, (String, P4ExportedStream)> = HashMap::new();
    for family in families {
        let ok = family.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
        if !ok {
            continue;
        }
        let family_name = family
            .get("family")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();
        let Some(video_path) =
            family_video_path(family, &family_name, appearance_dir, app_data_dir)
        else {
            continue;
        };
        if !video_path.exists() {
            continue;
        }

        let source_sha256 = p4_file_sha256_hex(&video_path)?;
        let (device_path, exported) =
            if let Some(shared) = shared_videos.get(&source_sha256).cloned() {
                shared
            } else {
                let device_path = p4_content_addressed_video_path(&source_sha256)?;
                let output_path = staging_dir.join(&device_path);
                let exported = exporter(&video_path, &output_path)?;
                if exported.frames == 0 || exported.stream_bytes == 0 {
                    continue;
                }
                if !output_path.is_file() {
                    return Err(format!(
                        "P4 pre-conversion did not create output: {}",
                        output_path.display()
                    ));
                }
                shared_videos.insert(source_sha256, (device_path.clone(), exported.clone()));
                (device_path, exported)
            };
        let audio_device_path = if let Some(audio_path) = p4_custom_audio_path(
            family,
            &family_name,
            &video_path,
            appearance_dir,
            app_data_dir,
        )
        .filter(|path| path.is_file())
        {
            let device_path = format!("p4/audio/{}.wav", p4_safe_family_file_stem(&family_name));
            stage_p4_audio_cue(&audio_path, &staging_dir.join(&device_path))?;
            Some(device_path)
        } else {
            None
        };
        specs.push(P4FrameSpec {
            family_name,
            device_path,
            frames: exported.frames,
            stream_bytes: exported.stream_bytes,
            fps: exported.fps,
            frame_duration_ms: exported.frame_duration_ms,
            duration_ms: exported.duration_ms,
            audio_device_path,
        });
    }

    if specs.is_empty() {
        return Err("没有可同步到 ESP-P4 的形象帧".to_string());
    }

    collect_p4_asset_pack(
        staging_dir,
        &specs,
        P4_APPEARANCE_WIDTH,
        coded_height,
        profile.fps,
    )
}

fn p4_custom_audio_path(
    family: &serde_json::Value, family_name: &str, video_path: &Path,
    appearance_dir: &Path, app_data_dir: &Path,
) -> Option<PathBuf> {
    // Implicit sibling WAVs were injected defaults. Only explicit user audio
    // travels with a new P4 pack; Linux's legacy asset path stays unchanged.
    if family["audioSource"] == "default" || family["audioPath"].as_str().is_none() { return None; }
    family_audio_path(family, family_name, video_path, appearance_dir, app_data_dir)
}

fn export_p4_h264_stream(
    ffmpeg: &str,
    input: &Path,
    output: &Path,
    profile: P4ReadyProfile,
    coded_height: u32,
) -> Result<P4ExportedStream, String> {
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!(
                "create P4 video output directory failed {}: {}",
                parent.display(),
                e
            )
        })?;
    }
    let encoder = crate::codex_import::platform_h264_encoder(ffmpeg)?;
    let duration_ms = probe_video_duration_ms(ffmpeg, input)?;
    let args = build_p4_h264_ffmpeg_args(
        input,
        output,
        P4_APPEARANCE_WIDTH,
        coded_height,
        p4_sampling_fps(profile, duration_ms),
        profile.max_frames,
        encoder,
    );
    let result = crate::command_for_host(ffmpeg)
        .args(&args)
        .output()
        .map_err(|e| format!("start ffmpeg P4 export failed: {}", e))?;
    if !result.status.success() {
        let stderr = String::from_utf8_lossy(&result.stderr).trim().to_string();
        return Err(format!(
            "ffmpeg P4 export failed for {}: {}",
            input.display(),
            if stderr.is_empty() {
                format!("exit {:?}", result.status.code())
            } else {
                stderr
            }
        ));
    }
    let bytes = std::fs::read(output)
        .map_err(|e| format!("read P4 H.264 stream failed {}: {}", output.display(), e))?;
    let stream = parse_p4_h264_stream(&bytes, P4_APPEARANCE_WIDTH, coded_height)?;
    let decode = crate::command_for_host(ffmpeg)
        .args(["-v", "error", "-nostdin", "-f", "h264", "-i"])
        .arg(output)
        .args(["-an", "-f", "null", "-"])
        .output()
        .map_err(|error| format!("start P4 H.264 decode validation failed: {error}"))?;
    if !decode.status.success() {
        return Err(format!(
            "P4 H.264 stream failed post-encode decode validation: {}",
            String::from_utf8_lossy(&decode.stderr).trim()
        ));
    }
    p4_exported_stream(profile, duration_ms, stream.frames, stream.stream_bytes)
}
fn appearance_asset_chunk_delay(encoded_len: usize) -> Duration {
    let transfer_ms = ((encoded_len as u64) * 1000)
        .div_ceil(usb_uart_wire_bytes_per_sec(DEFAULT_USB_SERIAL_BAUD));
    let delay_ms = transfer_ms
        .saturating_add(APPEARANCE_ASSET_CHUNK_DELAY_MARGIN_MS)
        .max(APPEARANCE_ASSET_CHUNK_DELAY_FLOOR_MS);
    Duration::from_millis(delay_ms)
}

#[cfg(test)]
fn p4_appearance_asset_chunk_wire_time(encoded_len: usize) -> Duration {
    Duration::from_millis(
        ((encoded_len as u64) * 1000).div_ceil(usb_uart_wire_bytes_per_sec(P4_USB_UART_BAUD)),
    )
}

fn prefer_callout_ports_for_macos(mut devices: Vec<UsbDeviceInfo>) -> Vec<UsbDeviceInfo> {
    let callout_suffixes: HashSet<String> = devices
        .iter()
        .filter_map(|device| {
            device
                .port_name
                .strip_prefix("/dev/cu.")
                .map(|suffix| suffix.to_string())
        })
        .collect();

    devices.retain(|device| {
        device
            .port_name
            .strip_prefix("/dev/tty.")
            .map(|suffix| !callout_suffixes.contains(suffix))
            .unwrap_or(true)
    });
    devices.sort_by(|left, right| {
        serial_port_priority(&left.port_name)
            .cmp(&serial_port_priority(&right.port_name))
            .then_with(|| left.port_name.cmp(&right.port_name))
    });
    devices
}

// The ESP-Iris exposes two unrelated CDC interfaces. Its VID/PID is shared
// with other Espressif projects, so neither the IDs nor a port name alone
// can disqualify a device. All other candidates still require a valid hello.
fn unrelated_serial_device(device: &UsbDeviceInfo) -> bool {
    (device.vid, device.pid) == (0x303a, 0x4002)
        && ["ESP_Iris Mosaico Prism", "ESP-Iris Mosaico Prism"]
            .iter().any(|name| device.product.trim().eq_ignore_ascii_case(name))
}

fn excluded_serial_target(devices: &[UsbDeviceInfo], port: &str) -> bool {
    devices.iter().any(|device| unrelated_serial_device(device)
        && connection_handle::port_key(&device.port_name)
            .eq_ignore_ascii_case(&connection_handle::port_key(port)))
}

fn prioritize_usb_serial_devices(devices: Vec<UsbDeviceInfo>) -> Vec<UsbDeviceInfo> {
    let mut devices = prefer_callout_ports_for_macos(devices);
    devices.retain(|device| !unrelated_serial_device(device));
    devices.sort_by(|left, right| {
        usb_device_auto_connect_priority(left)
            .cmp(&usb_device_auto_connect_priority(right))
            .then_with(|| {
                serial_port_priority(&left.port_name).cmp(&serial_port_priority(&right.port_name))
            })
            .then_with(|| left.port_name.cmp(&right.port_name))
    });
    devices
}

fn usb_device_auto_connect_priority(device: &UsbDeviceInfo) -> u8 {
    match (device.vid, device.pid) {
        (0x303a, _) => 0,
        (0x1a86, 0x55d3) => 1,
        (0x1d6b, _) | (0x0525, _) => 2,
        (0x10c4, _) | (0x0403, _) => 3,
        (0x1a86, _) => 4,
        _ => 5,
    }
}

fn serial_port_priority(port_name: &str) -> u8 {
    if port_name.starts_with("/dev/cu.") {
        0
    } else if port_name.contains("usbmodem") || port_name.contains("ttyACM") {
        1
    } else {
        2
    }
}

fn is_supported_usb_serial_port(port_name: &str, vid: u16) -> bool {
    if port_name.trim().is_empty() {
        return false;
    }
    port_name.contains("ttyACM")
        || port_name.contains("ttyUSB")
        || port_name.contains("usbmodem")
        || port_name.contains("usbserial")
        || port_name.contains("SLAB_USBtoUART")
        || vid == 0x1d6b
        || vid == 0x0525
        || vid == 0x303a
        || vid == 0x1a86
        || vid == 0x10c4
        || vid == 0x0403
}

fn canonical_binding_for_control(control: &str) -> Option<(&'static str, &'static str)> {
    let binding = match control {
        "屏幕点击" => ("屏幕区域", "screen.region.tap"),
        "屏幕长按" => ("屏幕区域", "screen.region.long_press"),
        "SW1 短按" => ("SW1", "button.sw1.short_press"),
        "SW1 双击" => ("SW1", "button.sw1.double_press"),
        "SW1 长按" => ("SW1", "button.sw1.long_press"),
        "SW2 短按" => ("SW2", "button.sw2.short_press"),
        "SW2 双击" => ("SW2", "button.sw2.double_press"),
        "SW3 短按" => ("SW3", "button.sw3.short_press"),
        "SW3 双击" => ("SW3", "button.sw3.double_press"),
        "摇杆中按短按" => ("前方摇杆", "button.encoder.short_press"),
        "摇杆中按长按" => ("前方摇杆", "button.encoder.long_press"),
        "摇杆向上" => ("前方摇杆", "joystick.up"),
        "摇杆向下" => ("前方摇杆", "joystick.down"),
        "摇杆向左" => ("前方摇杆", "knob.rotate_ccw"),
        "摇杆向右" => ("前方摇杆", "knob.rotate_cw"),
        "摇杆左右方向" => ("前方摇杆", "knob.rotate_cw / knob.rotate_ccw"),
        // Backward-compatible labels and event names from encoder hardware.
        "旋钮短按" => ("前方旋钮", "button.encoder.short_press"),
        "旋钮长按" => ("前方旋钮", "button.encoder.long_press"),
        "旋钮顺时针" => ("前方旋钮", "knob.rotate_cw"),
        "旋钮逆时针" => ("前方旋钮", "knob.rotate_ccw"),
        "旋钮双向旋转" => ("前方旋钮", "knob.rotate_cw / knob.rotate_ccw"),
        "旋钮旋转" => ("前方旋钮", "knob.rotate_cw / knob.rotate_ccw"),
        "屏幕区域" => ("屏幕区域", "screen.region.tap"),
        _ => return None,
    };
    Some(binding)
}

#[cfg(test)]
mod tests;

/// The v3 profile covers v2 declarations; plural advertisements also explicitly list support.
#[allow(dead_code)]
fn widget_quota_supported(required: &str, capabilities: &serde_json::Value) -> bool {
    if !matches!(required, "p4-quota-v2" | "p4-quota-v3") { return false; }
    matches!((required, capabilities["widgetQuota"].as_str()),
        ("p4-quota-v2", Some("p4-quota-v2" | "p4-quota-v3")) |
        ("p4-quota-v3", Some("p4-quota-v3"))) ||
        capabilities["widgetQuotas"].as_array().is_some_and(|profiles|
            profiles.iter().any(|profile| profile.as_str() == Some(required)))
}

#[cfg(test)]
mod quota_negotiation_tests {
    use super::widget_quota_supported;
    use serde_json::json;
    #[test]
    fn installation_quota_negotiation_preserves_older_packages_and_refuses_unavailable_profiles() {
        let v2 = json!({"widgetQuota":"p4-quota-v2"});
        let v3 = json!({"widgetQuota":"p4-quota-v3"});
        assert!(widget_quota_supported("p4-quota-v2", &v2));
        assert!(widget_quota_supported("p4-quota-v2", &v3));
        assert!(widget_quota_supported("p4-quota-v3", &v3));
        assert!(!widget_quota_supported("p4-quota-v3", &v2));
        assert!(!widget_quota_supported("p4-quota-v2", &json!({})));
        assert!(!widget_quota_supported("arbitrary", &json!({"widgetQuotas":["arbitrary"]})));
        assert!(widget_quota_supported("p4-quota-v2", &json!({"widgetQuotas":["p4-quota-v2"]})));
    }
}

#[cfg(test)]mod appearance_audio_only_tests {
use super::*;
fn wav()->Vec<u8>{let mut b=b"RIFF".to_vec();b.extend_from_slice(&38u32.to_le_bytes());b.extend_from_slice(b"WAVEfmt ");b.extend_from_slice(&16u32.to_le_bytes());b.extend_from_slice(&1u16.to_le_bytes());b.extend_from_slice(&1u16.to_le_bytes());b.extend_from_slice(&16000u32.to_le_bytes());b.extend_from_slice(&32000u32.to_le_bytes());b.extend_from_slice(&2u16.to_le_bytes());b.extend_from_slice(&16u16.to_le_bytes());b.extend_from_slice(b"data");b.extend_from_slice(&2u32.to_le_bytes());b.extend_from_slice(&[0,0]);b}
fn audio(f:&str)->P4AudioPatchFile{P4AudioPatchFile{family:f.into(),path:format!("p4/audio/{f}.wav"),bytes:wav()}}
fn pack()->String{"a".repeat(64)}
#[test]fn builtin_uses_protected_current_default_identity(){assert_eq!(p4_audio_patch_target(true,true,Some(0),&pack(),Some(P4_AUDIO_PATCH_CONTRACT)).unwrap(),0);}
#[test]fn builtin_never_switches_or_writes_custom(){assert!(p4_audio_patch_target(true,true,Some(1),&pack(),Some(P4_AUDIO_PATCH_CONTRACT)).is_err());}
#[test]fn builtin_requires_protection(){assert!(p4_audio_patch_target(true,false,Some(0),&pack(),Some(P4_AUDIO_PATCH_CONTRACT)).is_err());}
#[test]fn custom_requires_current_custom_slot(){assert_eq!(p4_audio_patch_target(false,true,Some(1),&pack(),Some(P4_AUDIO_PATCH_CONTRACT)).unwrap(),1);assert!(p4_audio_patch_target(false,true,Some(0),&pack(),Some(P4_AUDIO_PATCH_CONTRACT)).is_err());}
#[test]fn missing_capability_fails_before_admission(){assert!(p4_audio_patch_target(true,true,Some(0),&pack(),None).unwrap_err().contains("升级固件"));}
#[test]fn invalid_pack_identity_refused(){for p in ["", "not-a-pack",&"A".repeat(64)]{assert!(p4_audio_patch_target(true,true,Some(0),p,Some(P4_AUDIO_PATCH_CONTRACT)).is_err());}}
#[test]fn actual_byte_set_is_wav_only(){let a=vec![audio("welcome"),audio("done")];assert_eq!(p4_audio_patch_byte_count(&a).unwrap(),92);}
#[test]fn video_and_manifest_never_enter_transfer_set(){let mut a=Vec::new();for(k,p)in[("p4-manifest","p4/manifest.json"),("p4-h264","p4/video/large.h264"),("p4-audio","p4/audio/welcome.wav")]{a.push(AppearanceAssetEntry{kind:k,device_path:p.into(),source_path:PathBuf::from("synthetic-only"),family_name:"welcome".into()});}let x=p4_audio_patch_transfer_assets(&a).unwrap();assert_eq!(x.len(),1);assert_eq!(x[0].device_path,"p4/audio/welcome.wav");}
#[test]fn disguised_video_path_and_duplicate_rejected(){let mut a=audio("done");a.path="p4/video/x.h264".into();assert!(p4_audio_patch_byte_count(&[a]).is_err());assert!(p4_audio_patch_byte_count(&[audio("done"),audio("done")]).is_err());}
#[test]fn malformed_or_wrong_profile_wav_rejected(){let mut a=audio("done");a.bytes[24..28].copy_from_slice(&48000u32.to_le_bytes());assert!(p4_audio_patch_byte_count(&[a]).is_err());let mut a=audio("done");a.bytes=vec![0;46];assert!(p4_audio_patch_byte_count(&[a]).is_err());}
#[test]fn empty_audio_set_is_explicit_default_restore_not_full(){assert_eq!(p4_audio_patch_byte_count(&[]).unwrap(),0);}
fn large_wav(data:usize)->Vec<u8>{let mut b=wav();b.truncate(44);b[4..8].copy_from_slice(&((data+36)as u32).to_le_bytes());b[40..44].copy_from_slice(&(data as u32).to_le_bytes());b.resize(44+data,0);b}
#[test]fn actual_upload_loop_stops_unknown_without_second_send(){let f=P4AudioPatchFile{family:"done".into(),path:"p4/audio/done.wav".into(),bytes:large_wav(9000)};let mut calls=0;let r=p4_audio_patch_send_files(&[f],|_,_,_,_|{calls+=1;if calls==1{Err("lost ACK unknown".into())}else{Ok(())}},&|_,_,_,_|{});assert!(r.is_err());assert_eq!(calls,1);}
#[test]fn actual_upload_loop_offsets_and_boundaries(){let f=P4AudioPatchFile{family:"done".into(),path:"p4/audio/done.wav".into(),bytes:large_wav(9000)};let mut seen=Vec::new();p4_audio_patch_send_files(&[f],|path,index,offset,chunk|{seen.push((path.to_owned(),index,offset,chunk.len()));Ok(())},&|_,_,_,_|{}).unwrap();assert_eq!(seen.iter().map(|(_,i,o,n)|(*i,*o,*n)).collect::<Vec<_>>(),vec![(0,0,4096),(1,4096,4096),(2,8192,852)]);assert!(seen.iter().all(|x|x.0=="p4/audio/done.wav"));}
#[test]fn file_and_total_budget_enforced_before_send(){let many=(0..25).map(|i|audio(&format!("f{i}"))).collect::<Vec<_>>();assert!(p4_audio_patch_byte_count(&many).is_err());let big=(0..3).map(|i|P4AudioPatchFile{family:format!("f{i}"),path:format!("p4/audio/f{i}.wav"),bytes:large_wav(800000)}).collect::<Vec<_>>();let mut called=false;assert!(p4_audio_patch_send_files(&big,|_,_,_,_|{called=true;Ok(())},&|_,_,_,_|{}).is_err());assert!(!called);}
#[test]fn malformed_riff_and_pcm_metadata_are_rejected_before_admission(){
    let mut bad=wav();bad[4..8].copy_from_slice(&0u32.to_le_bytes());
    assert!(validate_p4_audio_wav(&bad).is_ok(),"old validator counterexample must execute");
    assert!(validate_p4_audio_patch_wav(&bad).is_err());
    for (offset,value) in [(28,1234u32),(32,0x00100004u32)] {
        let mut bad=wav();bad[offset..offset+4].copy_from_slice(&value.to_le_bytes());
        assert!(validate_p4_audio_wav(&bad).is_ok());assert!(validate_p4_audio_patch_wav(&bad).is_err());
    }
    let good=wav();let before=good.clone();validate_p4_audio_patch_wav(&good).unwrap();assert_eq!(good,before);
}
#[test]fn trailing_bytes_and_data_before_format_are_rejected(){
    let mut bad=wav();bad.push(0);bad[4..8].copy_from_slice(&39u32.to_le_bytes());
    assert!(validate_p4_audio_wav(&bad).is_ok());assert!(validate_p4_audio_patch_wav(&bad).is_err());
    let good=wav();let mut bad=good[..12].to_vec();bad.extend_from_slice(&good[36..]);bad.extend_from_slice(&good[12..36]);
    assert!(validate_p4_audio_wav(&bad).is_ok());assert!(validate_p4_audio_patch_wav(&bad).is_err());
}
#[test]fn unknown_prepared_asset_is_not_silently_transferred(){let a=AppearanceAssetEntry{kind:"video",device_path:"foo.mp4".into(),family_name:"x".into(),source_path:PathBuf::new()};assert!(p4_audio_patch_transfer_assets(&[a]).is_err());}
}
