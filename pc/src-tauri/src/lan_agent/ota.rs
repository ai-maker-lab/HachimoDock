use super::{
    exchange_connection, query_status, read_before, read_peer, read_with_recovery, recover_pairing,
    Peer, IO_TIMEOUT,
};
use crate::firmware_rollback;
use crate::usb_serial::{self, P4BoardModel, P4ChipTarget};
use crate::wireless_ota::{self, Boot, Error, Offer, Receipt, TransferId, TrustedOtaLink};
use ring::{
    aead,
    rand::{SecureRandom, SystemRandom},
};
use std::{
    io::Write,
    net::{Shutdown, TcpStream},
    sync::OnceLock,
    time::{Duration, Instant},
};

use tauri::{Emitter, Manager};

const MODE: u8 = 12;
const FRAME_TIMEOUT: Duration = Duration::from_secs(4);

// Wi-Fi status identifies the board family. Offer a version comparison only
// when both bundled chip variants agree; chip selection remains in the updater.
pub(super) fn bundled_wifi6_status(app: &tauri::AppHandle, board_id: &str) -> (Option<&'static str>, bool) {
    static BUNDLED: OnceLock<(String, [[u8; 32]; 2])> = OnceLock::new();
    static ATTEMPT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if BUNDLED.get().is_none() {
        let Ok(mut attempt) = ATTEMPT.lock() else { return (None, false); };
        if BUNDLED.get().is_none() && attempt.is_none_or(|last| last.elapsed() >= Duration::from_secs(10)) {
            *attempt = Some(Instant::now());
            let inspect_bundle = || {
                let board = P4BoardModel::Wifi6;
                let inspect = |target| {
                    let path = crate::bundled_p4_firmware_path(
                        app,
                        usb_serial::bundled_resource_for_device(board, target),
                    )
                    .ok()?;
                    let info = usb_serial::inspect_firmware_image(&path, target, board).ok()?;
                    board
                        .image_version_matches(&info.version)
                        .then_some(info)
                };
                let v1 = inspect(P4ChipTarget::LegacyV1)?;
                let v3 = inspect(P4ChipTarget::Revision(302))?;
                (v1.version == v3.version).then_some((v1.version, [v1.sha256, v3.sha256]))
            };
            if let Some(bundle) = inspect_bundle() { let _ = BUNDLED.set(bundle); }
        }
    }
    let Some((version, digests)) = BUNDLED.get() else { return (None, false); };
    let blocked = app.path().app_data_dir().is_ok_and(|app_data| {
        let directory = firmware_rollback::directory(&app_data);
        // A board's chip revision cannot change, and installs can only record
        // the variant they authenticated and selected for that board.
        !board_id.is_empty() && digests.iter().any(|digest| {
            firmware_rollback::is_blocked(&directory, board_id, digest).unwrap_or(false)
        })
    });
    (Some(version), blocked)
}

struct Link {
    stream: TcpStream,
    key: aead::LessSafeKey,
    sequence: u32,
    id: String,
    revision: u16,
}

fn record_nonce(direction: u8, sequence: u32) -> aead::Nonce {
    let mut bytes = [0; 12];
    bytes[0] = direction;
    bytes[8..].copy_from_slice(&sequence.to_be_bytes());
    aead::Nonce::assume_unique_for_key(bytes)
}

fn malformed() -> Error {
    Error::Unknown("无线升级回执格式无效。".into())
}

impl Link {
    fn open(peer: &Peer) -> Result<Self, Error> {
        let (stream, key, admitted) = exchange_connection(peer, MODE, &[], Some(1), IO_TIMEOUT)
            .map_err(|err| Error::Unknown(err.to_string()))?;
        if admitted != [1] {
            return Err(Error::Rejected(
                "设备尚未授权当前配对电脑进行无线升级。".into(),
            ));
        }
        let mut link = Self {
            stream,
            key,
            sequence: 0,
            id: String::new(),
            revision: 0,
        };
        let reply = link.request(vec![0])?;
        if reply.len() != 8 {
            return Err(malformed());
        }
        link.revision = u16::from_be_bytes([reply[0], reply[1]]);
        link.id = format!(
            "p4-{}",
            reply[2..]
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        );
        Ok(link)
    }

    fn request(&mut self, mut payload: Vec<u8>) -> Result<Vec<u8>, Error> {
        let command = payload[0];
        let sequence = self.sequence;
        self.sequence += 1;
        let mut length = (payload.len() as u16).to_be_bytes();
        self.key
            .seal_in_place_append_tag(
                record_nonce(2, sequence),
                aead::Aad::from(length),
                &mut payload,
            )
            .map_err(|_| malformed())?;
        let response_timeout = match command {
            2 => Duration::from_secs(25),
            4 => Duration::from_secs(14),
            _ => FRAME_TIMEOUT,
        };
        let deadline = Instant::now() + response_timeout;
        self.stream
            .write_all(&length)
            .and_then(|_| self.stream.write_all(&payload))
            .and_then(|_| read_before(&mut self.stream, &mut length, deadline))
            .map_err(|err| Error::Unknown(err.to_string()))?;
        let count = u16::from_be_bytes(length) as usize;
        if !(1..=121).contains(&count) {
            return Err(malformed());
        }
        let mut reply = vec![0; count + 16];
        read_before(&mut self.stream, &mut reply, deadline)
            .map_err(|err| Error::Unknown(err.to_string()))?;
        let plain = self
            .key
            .open_in_place(
                record_nonce(3, sequence),
                aead::Aad::from(length),
                &mut reply,
            )
            .map_err(|_| malformed())?;
        match plain {
            [1, rest @ ..] => Ok(rest.to_vec()),
            [0, rest @ ..] => Err(Error::Rejected(String::from_utf8_lossy(rest).into_owned())),
            _ => Err(malformed()),
        }
    }
}

impl TrustedOtaLink for Link {
    fn board_id(&self) -> &str {
        &self.id
    }

    fn query_boot(&mut self) -> Result<Boot, Error> {
        let reply = self.request(vec![1])?;
        if reply.len() != 53
            || !matches!(reply[0], 0 | 1)
            || !reply[1..17].iter().all(u8::is_ascii_hexdigit)
        {
            return Err(malformed());
        }
        Ok(Boot {
            valid: reply[0] == 1,
            id: String::from_utf8_lossy(&reply[1..17]).into_owned(),
            partition: u32::from_be_bytes(reply[17..21].try_into().map_err(|_| malformed())?),
            digest: reply[21..].try_into().map_err(|_| malformed())?,
        })
    }

    fn begin(&mut self, offer: &Offer<'_>) -> Result<(), Error> {
        let mut frame = vec![2];
        frame.extend_from_slice(offer.prior.id.as_bytes());
        frame.extend_from_slice(&offer.prior.partition.to_be_bytes());
        frame.extend_from_slice(&offer.prior.digest);
        frame.extend_from_slice(&offer.id);
        frame.extend_from_slice(&offer.sha256);
        frame.extend_from_slice(&offer.installed_digest);
        frame.extend_from_slice(&offer.bytes.to_be_bytes());
        frame.extend_from_slice(&offer.revision_min.to_be_bytes());
        frame.extend_from_slice(&offer.revision_max.to_be_bytes());
        self.request(frame)?
            .is_empty()
            .then_some(())
            .ok_or_else(malformed)
    }

    fn chunk(&mut self, id: TransferId, sequence: u32, bytes: &[u8]) -> Result<(), Error> {
        let mut frame = Vec::with_capacity(21 + bytes.len());
        frame.push(3);
        frame.extend_from_slice(&id);
        frame.extend_from_slice(&sequence.to_be_bytes());
        frame.extend_from_slice(bytes);
        self.request(frame)?
            .is_empty()
            .then_some(())
            .ok_or_else(malformed)
    }

    fn commit(&mut self, id: TransferId) -> Result<Receipt, Error> {
        let mut frame = vec![4];
        frame.extend_from_slice(&id);
        let reply = self.request(frame)?;
        if reply.len() != 36 {
            return Err(malformed());
        }
        Ok(Receipt {
            partition: u32::from_be_bytes(reply[..4].try_into().map_err(|_| malformed())?),
            installed_digest: reply[4..].try_into().map_err(|_| malformed())?,
        })
    }

    fn close(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

fn error_text(error: Error) -> String {
    match error {
        Error::Image => "无线固件校验失败。".into(),
        Error::Device => "目标设备或启动身份已改变。".into(),
        Error::Rejected(message) => format!("设备拒绝无线升级（{message}）"),
        Error::Unknown(message) => format!("无线升级结果未确认（{message}）"),
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WirelessUpdateResult {
    version: String,
    board_device_id: String,
    boot_id: String,
    font_sync_pending: bool,
}

fn ensure_wireless_capacity(running: u32, reported: Option<u32>, bytes: usize) -> Result<(), String> {
    // Both published layouts start at 0x10000. Only the second slot's
    // address distinguishes them. Use their common lower bound on old peers.
    let known = match running {
        0x310000 => Some(0x300000),
        0x290000 => Some(0x280000),
        0x10000 => None,
        _ => return Err("wireless_ota_capacity_unknown".into()),
    };
    if let Some(size) = reported {
        if !matches!(size, 0x280000 | 0x300000) || known.is_some_and(|value| value != size) {
            return Err("wireless_ota_capacity_unknown".into());
        }
    }
    let capacity = reported.or(known);
    let result = usb_serial::ensure_ota_capacity(capacity.unwrap_or(0x280000).into(), bytes);
    if capacity.is_none() && result.is_err() {
        return Err("wireless_ota_capacity_unknown".into());
    }
    result
}

#[test]
fn wireless_ota_capacity_respects_both_layouts_and_does_not_guess_a_larger_slot() {
    for size in [0x280000, 0x300000] {
        let max = size as usize - 131072;
        assert!(ensure_wireless_capacity(0x10000, Some(size), max).is_ok());
        assert!(ensure_wireless_capacity(0x10000, Some(size), max + 1).is_err());
        assert!(ensure_wireless_capacity(0x10000 + size, None, max).is_ok());
        assert!(ensure_wireless_capacity(0x10000 + size, None, max + 1).is_err());
    }
    assert!(ensure_wireless_capacity(0x10000, None, 0x260000).is_ok());
    assert!(ensure_wireless_capacity(0x10000, None, 0x260001).is_err());
    assert!(ensure_wireless_capacity(0x290000, Some(0x300000), 1).is_err());
    assert!(ensure_wireless_capacity(0x10000, Some(0), 1).is_err());
    assert!(ensure_wireless_capacity(0xdead, Some(0x300000), 1).is_err());
}

// These are UI observations only. Pending still checks the board, boot,
// partition and image digest before accepting the update or a rollback.
fn wireless_boot_stage(
    expected_board: &str,
    previous_boot: &str,
    live_board: &str,
    boot: Option<&Boot>,
) -> &'static str {
    match boot {
        None => "recover",
        Some(boot) if live_board != expected_board || boot.id.is_empty() => "recover",
        Some(boot) if boot.id == previous_boot => "reboot",
        Some(boot) if !boot.valid => "health",
        Some(_) => "validate",
    }
}

#[test]
fn wireless_boot_progress_distinguishes_reconnection_self_test_and_validation() {
    let stage = |board, boot| wireless_boot_stage("paired", "prior", board, boot);
    let prior = Boot { id: "prior".into(), valid: true, partition: 0x10000, digest: [1; 32] };
    let pending = Boot { id: "next".into(), valid: false, partition: 0x310000, digest: [2; 32] };
    let healthy = Boot { valid: true, ..pending.clone() };
    assert_eq!(stage("paired", Some(&prior)), "reboot");
    assert_eq!(stage("paired", None), "recover");
    assert_eq!(stage("other", Some(&healthy)), "recover");
    assert_eq!(stage("paired", Some(&pending)), "health");
    assert_eq!(stage("paired", Some(&healthy)), "validate");
}

fn install_firmware(
    app: &tauri::AppHandle,
    usb: &usb_serial::UsbSerialManager,
    expected_board_device_id: &str,
    expected_boot_id: &str,
    selected: Option<&std::path::Path>,
    update_id: Option<&str>,
) -> Result<WirelessUpdateResult, String> {
    let _update = firmware_rollback::start_update()?;
    if crate::desktop_update::busy() { return Err("正在更新客户端，请稍后再升级固件".into()); }
    let _foreground = super::widget_data::foreground()?;
    let progress = |stage, percent| {
        let _ = app.emit(
            "lan-firmware-update-progress",
            serde_json::json!({
                "stage": stage, "percent": percent, "updateId": update_id,
            }),
        );
    };
    super::require_no_usb(usb)?;
    let (mut peer, status) = read_with_recovery(query_status, "无法读取已配对的 Wi-Fi 设备。")?;
    if !status.wifi_connected
        || status.board_device_id != expected_board_device_id
        || status.boot_id != expected_boot_id
    {
        return Err("目标设备或启动身份已改变。".into());
    }
    if !status.wireless_ota || !status.control_trusted {
        return Err("当前设备未开放无线升级，或尚未授权无线控制。".into());
    }
    status.require_wireless_control()?;
    // Resolve and inspect the bundled image outside of the transfer session.
    let mut link = Link::open(&peer).map_err(error_text)?;
    let revision = link.revision;
    let id = link.id.clone();
    let boot = link.query_boot().map_err(error_text)?;
    if boot.id != expected_boot_id || !boot.valid {
        return Err(error_text(Error::Device));
    }
    let capacity = match link.request(vec![5]) {
        Ok(data) => Some(u32::from_be_bytes(data.try_into().map_err(|_| error_text(malformed()))?)),
        // Older Mode 12 implementations explicitly reject unknown commands
        // and close this read-only connection. Never infer capacity on IO loss.
        Err(Error::Rejected(message)) if message == "invalid wireless OTA record" => None,
        Err(error) => return Err(error_text(error)),
    };
    link.close();
    if id != expected_board_device_id {
        return Err(error_text(Error::Device));
    }
    let target = P4ChipTarget::Revision(revision);
    let board = P4BoardModel::Wifi6;
    let path = match selected {
        Some(path) => path.to_owned(),
        None => crate::bundled_p4_firmware_path(app, usb_serial::bundled_resource_for_device(board, target))?,
    };
    let (info, bytes) = usb_serial::read_firmware_image(&path, target, board)?;
    if !board.image_version_matches(&info.version) {
        return Err("固件的板型标记不匹配。".into());
    }
    if crate::compare_firmware_versions(&status.firmware, &info.version)?
        != std::cmp::Ordering::Less
    {
        return Err("设备固件已是最新版本。".into());
    }
    ensure_wireless_capacity(boot.partition, capacity, bytes.len())?;
    let digest = bytes[bytes.len()-32..].try_into().map_err(|_| error_text(Error::Image))?;
    let sha256 = info.sha256;
    let image = wireless_ota::VerifiedImage::new(&bytes, sha256, digest, revision)
        .map_err(error_text)?;
    let directory = firmware_rollback::directory(&app.path().app_data_dir().map_err(|e| e.to_string())?);
    firmware_rollback::ensure_allowed(&directory, &id, &sha256)?;
    let mut transfer = [0; 16];
    SystemRandom::new()
        .fill(&mut transfer)
        .map_err(|_| "无法创建无线升级会话。")?;
    let mut link = Link::open(&peer).map_err(error_text)?;
    if link.id != id
        || link.revision != revision
        || link.query_boot().map_err(error_text)?.id != expected_boot_id
    {
        return Err(error_text(Error::Device));
    }
    super::require_no_usb(usb)?;
    let pending =
        wireless_ota::install(&mut link, &id, transfer, image, progress).map_err(error_text)?;
    // Even a missing receipt leaves us waiting for a new authenticated boot.
    progress("reboot", 100);
    let deadline = Instant::now() + Duration::from_secs(90);
    let mut next_scan = Instant::now() + Duration::from_secs(12);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1400));
        if let Ok(mut live) = Link::open(&peer) {
            let observed = live.query_boot();
            progress(wireless_boot_stage(&id, expected_boot_id, live.board_id(), observed.as_ref().ok()), 100);
            if let Ok(boot) = observed {
                if pending.validated(live.board_id(), &boot) {
                    let font_sync_pending = if crate::shared_font::supports(&info.version) {
                        live.close();
                        progress("font", 100);
                        super::ensure_bubble_font(usb, &id, &boot.id).is_err()
                    } else { false };
                    return Ok(WirelessUpdateResult {
                        version: info.version,
                        board_device_id: id,
                        boot_id: boot.id,
                        font_sync_pending,
                    });
                }
                if pending.rolled_back(live.board_id(), &boot) {
                    firmware_rollback::record(&directory, &id, &sha256);
                    return Err(firmware_rollback::ROLLED_BACK.into());
                }
            }
        } else {
            progress("recover", 100);
            if Instant::now() >= next_scan {
                let _ = recover_pairing(&peer);
                if let Ok(Some(recovered)) = read_peer() {
                    if recovered.key.as_ref() != peer.key.as_ref() {
                        return Err("无线升级期间配对已变更，当前镜像状态尚未确认。".into());
                    }
                    peer = recovered;
                }
                next_scan = Instant::now() + Duration::from_secs(8);
            }
        }
    }
    Err("尚未验证目标镜像已成功启动。请恢复连接后核对固件状态。".into())
}

#[tauri::command]
pub(crate) async fn lan_update_bundled_firmware(
    app_handle: tauri::AppHandle,
    expected_board_device_id: String,
    expected_boot_id: String,
    update_id: Option<String>,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<WirelessUpdateResult, String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_firmware(
            &app_handle,
            &usb,
            &expected_board_device_id,
            &expected_boot_id,
            None,
            update_id.as_deref(),
        )
    })
    .await
    .map_err(|_| "无线升级任务未完成。")?
}

#[tauri::command]
pub(crate) async fn lan_update_firmware_file(
    app_handle: tauri::AppHandle,
    expected_board_device_id: String,
    expected_boot_id: String,
    firmware_path: String,
    update_id: String,
    usb_manager: tauri::State<'_, usb_serial::UsbSerialManager>,
) -> Result<WirelessUpdateResult, String> {
    let path = std::path::PathBuf::from(firmware_path);
    if !path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("bin")) {
        return Err("请选择 .bin 格式的应用固件。".into());
    }
    if uuid::Uuid::parse_str(&update_id).is_err() {
        return Err("无线升级任务标识无效。".into());
    }
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        install_firmware(&app_handle, &usb, &expected_board_device_id, &expected_boot_id, Some(&path), Some(&update_id))
    }).await.map_err(|_| "无线升级任务未完成。")?
}
