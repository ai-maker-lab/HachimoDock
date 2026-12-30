//! Agent presentation and authenticated status for a paired WiFi6 board.
#[path = "lan_agent/discovery.rs"]
mod discovery;
mod link_monitor;
pub(crate) mod test_message;
pub(crate) mod runtime_events;
pub(crate) mod maintenance;
#[path = "lan_agent/component.rs"]
pub(crate) mod component;
#[path = "lan_agent/appearance.rs"]
pub(crate) mod appearance;
#[path = "lan_agent/ota.rs"]
pub(crate) mod ota;
#[path = "lan_agent/reboot.rs"]
pub(crate) mod reboot;
#[path = "lan_agent/trust.rs"]
pub(crate) mod trust;
#[path = "lan_agent/realtime.rs"]
pub(crate) mod realtime;
pub(crate) mod voice;
mod idle_poll;
pub(crate) mod navigation;
pub(crate) mod private_feed;
pub(crate) mod component_av;
#[path = "lan_agent/component_events.rs"]
pub(crate) mod component_events;
#[path = "lan_agent/widget_data.rs"]
pub(crate) mod widget_data;
mod desktop_input;
pub(crate) mod press;
mod press_state;
pub(crate) mod bubble_pixels;
#[cfg(test)]
#[path = "lan_agent/confirmation_tests.rs"]
mod confirmation_tests;
use num_bigint_dig::BigUint;
use crate::shared_font::FontCheckError;
use crate::device_settings::{DeviceSetting, Repeat};
use ring::{
    aead, digest, hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde_json::{json, Map, Value};
use std::{
    io::{self, BufRead, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket},
    path::PathBuf,
    sync::Mutex,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const PORT: u16 = 29461;
const MAX_BODY: usize = 16384;
const REDISCOVER_INTERVAL: Duration = Duration::from_secs(15);
const PROBE_INTERVAL: Duration = Duration::from_secs(5);
const IO_TIMEOUT: Duration = Duration::from_millis(2200);
const STATUS_MAX_AGE_MS: u64 = crate::BRIDGE_STATUS_MAX_AGE_MS;
const SNAPSHOT_MAX_AGE: Duration = Duration::from_secs(9);
const PURPOSE: &str = "wifi6-agent-lan-v1";
const PROBE: u8 = 0;
const DEVICE_STATUS: u8 = 6;
const DEVICE_STATUS_MAX: usize = 576;
const VOLUME_REQUEST: u8 = 11;
const VOLUME_RESULT: u8 = 8;
const KEYBOARD_CONFIG: u8 = 15;
const KEYBOARD_CONFIG_REPLY_MAX: usize = 512;
const PANEL_CONTROL: u8 = 17;
const PANEL_REQUEST_MAX: usize = 8192;
const PAIR_PIN: u8 = 3;
const PAIR_TIMEOUT: Duration = Duration::from_secs(10);
const SRP_BYTES: usize = 384;
const SRP_IDENTITY: &[u8] = b"Hachimodock";
// RFC 5054 3072-bit group, matching ESP_NG_3072 on the device.
const SRP_PRIME: &str = concat!(
    "ffffffffffffffffc90fdaa22168c234c4c6628b80dc1cd129024e088a67cc74",
    "020bbea63b139b22514a08798e3404ddef9519b3cd3a431b302b0a6df25f1437",
    "4fe1356d6d51c245e485b576625e7ec6f44c42e9a637ed6b0bff5cb6f406b7ed",
    "ee386bfb5a899fa5ae9f24117c4b1fe649286651ece45b3dc2007cb8a163bf05",
    "98da48361c55d39a69163fa8fd24cf5f83655d23dca3ad961c62f356208552bb",
    "9ed529077096966d670c354e4abc9804f1746c08ca18217c32905e462e36ce3b",
    "e39e772c180e86039b2783a2ec07a28fb5c55df06f4c52c9de2bcbf695581718",
    "3995497cea956ae515d2261898fa051015728e5a8aaac42dad33170d04507a33",
    "a85521abdf1cba64ecfb850458dbef0a8aea71575d060c7db3970f85a6e1e4c7",
    "abf5ae8cdb0933d71e8c94e04a25619dcee3d2261ad2ee6bf12ffa06d98a0864",
    "d87602733ec86a64521f2b18177b200cbbe117577a615d6c770988c0bad946e2",
    "08e24fa074e5ab3143db5bfce0fd108e4b82d120a93ad2caffffffffffffffff",
);
const SNAPSHOT: u8 = 2;

#[derive(Clone)]
struct Peer {
    address: SocketAddr,
    key: Zeroizing<[u8; 16]>,
}

fn config_path() -> Result<PathBuf, String> {
    Ok(crate::get_home_dir()?.join(".claw-pet/lan-agent/peer.secure.json"))
}

fn parse_address(ip: &str) -> Result<SocketAddr, String> {
    let ip: Ipv4Addr = ip
        .parse()
        .map_err(|_| "Enter the IPv4 address shown on the device.")?;
    if ip.is_unspecified() || ip.is_loopback() || ip.is_multicast() || ip.is_broadcast() {
        return Err("Enter the Wi-Fi address shown on the device.".into());
    }
    Ok((ip, PORT).into())
}

fn parse_peer(ip: &str, code: &str) -> Result<Peer, String> {
    let address = parse_address(ip)?;
    let code = Zeroizing::new(
        code.chars()
            .filter(|c| *c != '-' && !c.is_ascii_whitespace())
            .collect::<String>(),
    );
    if code.len() != 32 || !code.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid stored LAN key.".into());
    }
    let mut key = Zeroizing::new([0; 16]);
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&code[i * 2..i * 2 + 2], 16)
            .map_err(|_| "Invalid stored LAN key.")?;
    }
    Ok(Peer { address, key })
}

fn session_digest(master: &[u8], client: &[u8; 16], server: &[u8; 16]) -> hmac::Tag {
    let master = hmac::Key::new(hmac::HMAC_SHA256, master);
    let mut ctx = hmac::Context::with_key(&master);
    ctx.update(b"P4LAN1");
    ctx.update(client);
    ctx.update(server);
    ctx.sign()
}

fn key_from_digest(digest: &hmac::Tag) -> aead::LessSafeKey {
    aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_128_GCM, &digest.as_ref()[..16])
            .expect("AES-128 key length"),
    )
}

#[cfg(test)]
fn session_key(master: &[u8], client: &[u8; 16], server: &[u8; 16]) -> aead::LessSafeKey {
    key_from_digest(&session_digest(master, client, server))
}

fn nonce(direction: u8) -> aead::Nonce {
    let mut bytes = [0; 12];
    bytes[0] = direction;
    aead::Nonce::assume_unique_for_key(bytes)
}

fn exchange(peer: &Peer, mode: u8, body: &[u8]) -> io::Result<()> {
    exchange_response(peer, mode, body, None).map(|_| ())
}

fn exchange_response(peer: &Peer, mode: u8, body: &[u8], response_max: Option<usize>) -> io::Result<Vec<u8>> {
    exchange_response_with_timeout(peer, mode, body, response_max, IO_TIMEOUT)
}

fn exchange_response_with_timeout(peer: &Peer, mode: u8, body: &[u8], response_max: Option<usize>,
                                  response_timeout: Duration) -> io::Result<Vec<u8>> {
    exchange_connection(peer, mode, body, response_max, response_timeout).map(|(_, _, reply)| reply)
}

fn retry_uncommitted_offer<T>(offer: impl Fn() -> std::io::Result<T>) -> std::io::Result<T> {
    use std::io::ErrorKind::*;
    offer().or_else(|error| {
        if matches!(error.kind(), TimedOut | WouldBlock | UnexpectedEof | ConnectionReset) {
            // Offers only establish a fresh authenticated socket. They do not
            // arm a microphone, write flash or start a component transaction.
            std::thread::sleep(Duration::from_millis(180));
            offer()
        } else {
            Err(error)
        }
    })
}

fn exchange_connection(peer: &Peer, mode: u8, body: &[u8], response_max: Option<usize>,
                       response_timeout: Duration) -> io::Result<(TcpStream, aead::LessSafeKey, Vec<u8>)> {
    let session = exchange_link(peer, mode, body, response_max, response_timeout)?;
    Ok((session.stream, session.key, session.reply))
}

struct AuthenticatedLink {
    stream: TcpStream,
    key: aead::LessSafeKey,
    reply: Vec<u8>,
    subkey: Option<Zeroizing<[u8; 16]>>,
}

fn exchange_link(peer: &Peer, mode: u8, body: &[u8], response_max: Option<usize>,
                 response_timeout: Duration) -> io::Result<AuthenticatedLink> {
    exchange_link_bounded(peer, mode, body, response_max, response_timeout, None)
}

// Optional assets have a total deadline including TCP/authentication, rather
// than just an ACK timeout. Existing control/audio callers keep their budgets.
fn exchange_link_bounded(peer: &Peer, mode: u8, body: &[u8], response_max: Option<usize>,
                 response_timeout: Duration, until: Option<Instant>) -> io::Result<AuthenticatedLink> {
    exchange_link_observed(peer, mode, body, response_max, response_timeout, until, || {})
}

// Crossing this boundary can mutate the device even if the reply never arrives.
fn exchange_link_observed(peer: &Peer, mode: u8, body: &[u8], response_max: Option<usize>,
                          response_timeout: Duration, until: Option<Instant>,
                          before_frame_write: impl FnOnce()) -> io::Result<AuthenticatedLink> {
    let budget = |limit: Duration| -> io::Result<Duration> {
        let remaining = until.map(|at| at.saturating_duration_since(Instant::now())).unwrap_or(limit);
        if remaining.is_zero() { return Err(io::ErrorKind::TimedOut.into()); }
        Ok(limit.min(remaining))
    };
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "LAN authentication failed");
    if body.len() > MAX_BODY {
        return Err(invalid());
    }
    let mut client = [0; 16];
    SystemRandom::new()
        .fill(&mut client)
        .map_err(|_| invalid())?;
    let stage = |e: io::Error, message| io::Error::new(e.kind(), message);
    let mut stream = TcpStream::connect_timeout(&peer.address, budget(IO_TIMEOUT)?)
        .map_err(|e| stage(e, "TCP 连接未建立"))?;
    let deadline = Instant::now() + budget(IO_TIMEOUT)?;
    stream.set_write_timeout(Some(budget(IO_TIMEOUT)?))?;
    stream.set_nodelay(true)?;
    stream.write_all(&client).map_err(|e| stage(e, "随机数握手未完成"))?;
    let mut server = [0; 16];
    read_before(&mut stream, &mut server, deadline).map_err(|e| stage(e, "随机数握手未完成"))?;
    let material = session_digest(peer.key.as_ref(), &client, &server);
    let key = key_from_digest(&material);
    let subkey = (mode == realtime::MODE).then(|| {
        let master = hmac::Key::new(hmac::HMAC_SHA256, peer.key.as_ref());
        let mut context = hmac::Context::with_key(&master);
        context.update(b"P4LAN-RTC-v1");
        context.update(&client);
        context.update(&server);
        context.update(body);
        let tag = context.sign();
        let mut key = Zeroizing::new([0; 16]);
        key.copy_from_slice(&tag.as_ref()[..16]);
        key
    });
    let length = (body.len() as u16).to_be_bytes();
    let header = [mode, length[0], length[1]];
    let mut ciphertext = Zeroizing::new(Vec::with_capacity(body.len() + 16));
    ciphertext.extend_from_slice(body);
    key.seal_in_place_append_tag(nonce(0), aead::Aad::from(header), &mut *ciphertext)
        .map_err(|_| invalid())?;
    let mut frame = Vec::with_capacity(header.len() + ciphertext.len());
    frame.extend_from_slice(&header);
    frame.extend_from_slice(&ciphertext);
    stream.set_write_timeout(Some(budget(IO_TIMEOUT)?))?;
    before_frame_write();
    stream.write_all(&frame).map_err(|e| stage(e, "未取得可验证的认证回执"))?;
    let deadline = Instant::now() + budget(response_timeout)?;
    let mut aad = header.to_vec();
    let length = if let Some(max) = response_max {
        let mut bytes = [0; 2];
        read_before(&mut stream, &mut bytes, deadline).map_err(|e| stage(e, "未取得可验证的认证回执"))?;
        let length = u16::from_be_bytes(bytes) as usize;
        if !(1..=max).contains(&length) {
            return Err(stage(invalid(), "认证回执长度无效"));
        }
        aad.extend_from_slice(&bytes);
        length
    } else {
        0
    };
    let mut reply = vec![0; length + aead::AES_128_GCM.tag_len()];
    read_before(&mut stream, &mut reply, deadline).map_err(|e| stage(e, "未取得可验证的认证回执"))?;
    let length = key.open_in_place(nonce(1), aead::Aad::from(aad), &mut reply)
        .map_err(|_| stage(invalid(), "认证回执验证失败"))?.len();
    reply.truncate(length);
    Ok(AuthenticatedLink { stream, key, reply, subkey })
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LanDeviceStatus {
    firmware: String,
    boot_id: String,
    wifi_connected: bool,
    clock_synchronized: bool,
    https_successes: u32,
    https_failures: u32,
    #[serde(default)]
    trusted_volume: bool,
    #[serde(default)]
    component_delivery: bool,
    #[serde(default)]
    component_bundle: bool,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    component_target: Option<ComponentTarget>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    component_target_error: Option<String>,
    #[serde(default, skip_deserializing)]
    center_thumb: bool,
    #[serde(default, rename(deserialize = "ac"))]
    appearance_capacity: u32,
    #[serde(default, rename(deserialize = "wd"))]
    widget_data_delivery: bool,
    #[serde(default, rename(deserialize = "a"))]
    component_host_flags: u8,
    #[serde(default, rename(deserialize = "ptt"))]
    wireless_voice_input: bool,
    #[serde(default, rename(deserialize = "pf"))]
    widget_credential_storage_ready: bool,
    #[serde(default)]
    input_double_press: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    system_settings: Option<bool>,
    // Keep this on the old desktop's 512-byte status wire budget.
    #[serde(default, rename(deserialize = "ops"))]
    panel_control: bool,
    #[serde(default)]
    reboot_supported: bool,
    #[serde(default)]
    control_trusted: bool,
    #[serde(default)]
    wireless_ota: bool,
    #[serde(default)]
    wireless_realtime: bool,
    #[serde(default)]
    rtc_key: u8,
    #[serde(skip_deserializing)]
    global_audio_cues: bool,
    #[serde(default)]
    wireless_realtime_busy: Option<bool>,
    #[serde(default)]
    board_device_id: String,
}

const USB_CONTROL_BUSY: &str = "设备暂时无法接受 Wi-Fi 操作，请稍后重试。";

impl LanDeviceStatus {
    // R354 reports bit 1 even when the USB owner is on another computer.
    // A successful authenticated status read alone doesn't grant control.
    fn usb_active(&self) -> bool { self.rtc_key & 2 != 0 }

    fn require_wireless_control(&self) -> Result<(), String> {
        if self.usb_active() { return Err(USB_CONTROL_BUSY.into()); }
        Ok(())
    }
}

// The retry here only applies to a read. A volume request is sent once.
fn read_with_recovery<T>(read: impl Fn(&Peer) -> io::Result<T>, error: &str) -> Result<(Peer, T), String> {
    let peer = read_peer()?.ok_or("请先配对 Wi-Fi 设备。")?;
    read_peer_with_recovery(peer, read, error)
}

fn read_peer_with_recovery<T>(peer: Peer, read: impl Fn(&Peer) -> io::Result<T>, error: &str) -> Result<(Peer, T), String> {
    let last = match read(&peer).or_else(|_| read(&peer)) {
        Ok(result) => return Ok((peer, result)),
        Err(last) => last,
    };
    recover_pairing(&peer).map_err(|reason| format!("{error} 已保存地址：{last}；{reason}"))?;
    let moved = read_peer()?.filter(|current| {
        current.address != peer.address && current.key.as_ref() == peer.key.as_ref()
    }).ok_or_else(|| format!("{error} 配对在重新发现期间已变更。"))?;
    let result = read(&moved).map_err(|e| format!("{error} 新地址：{e}"))?;
    Ok((moved, result))
}

fn query_status(peer: &Peer) -> io::Result<LanDeviceStatus> {
    query_status_until(peer, None)
}

fn query_status_until(peer: &Peer, until: Option<Instant>) -> io::Result<LanDeviceStatus> {
    let request = |body: &[u8]| {
        exchange_link_bounded(peer, DEVICE_STATUS, body, Some(DEVICE_STATUS_MAX), IO_TIMEOUT, until)
            .map(|link| link.reply)
    };
    // The single-byte request opts into extended fields. Released firmware
    // returns the original status only for an empty request.
    let reply = request(&[1])
        .or_else(|error| match error.kind() {
            io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe =>
                request(&[]),
            _ => Err(error),
        })?;
    let status = decode_status(&reply)?;
    link_monitor::remember(peer, &status);
    Ok(status)
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ComponentTarget {
    board_device_id: String,
    boot_id: String,
    association: u32,
    capabilities: Value,
}

fn query_component_status(peer: &Peer) -> io::Result<LanDeviceStatus> {
    let mut status = query_status(peer)?;
    if !status.usb_active() && status.control_trusted && status.wifi_connected && status.component_bundle && status.rtc_key & 64 != 0 {
        match read_component_target(peer, &status) {
            Ok(target) => status.component_target = Some(target),
            Err(error) => {
                let message = match error.kind() {
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "无线组件能力查询超时，请刷新连接。".into(),
                    io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset | io::ErrorKind::BrokenPipe =>
                        "无线设备在能力查询期间断开，请恢复连接。".into(),
                    _ => format!("未取得当前 Wi-Fi 组件能力：{error}"),
                };
                status.component_target_error = Some(message);
            }
        }
    }
    Ok(status)
}

fn read_component_target(peer: &Peer, status: &LanDeviceStatus) -> io::Result<ComponentTarget> {
    // An intermediate firmware returned the full table on selector 2.
    let selector = if status.rtc_key & 128 != 0 { 3 } else { 2 };
    let reply = exchange_response(peer, DEVICE_STATUS, &[selector], Some(16 * 1024 - 2))?;
    let target: ComponentTarget = serde_json::from_slice(&reply)?;
    if target.board_device_id.is_empty() || target.board_device_id != status.board_device_id
        || target.boot_id != status.boot_id || target.boot_id.len() != 16
        || !target.boot_id.bytes().all(|b| b.is_ascii_hexdigit())
        || target.association == 0 || !target.capabilities.is_object() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "无线连接或设备身份变化，请刷新能力"));
    }
    Ok(target)
}

fn decode_status(reply: &[u8]) -> io::Result<LanDeviceStatus> {
    let mut status: LanDeviceStatus = serde_json::from_slice(reply)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "认证已通过，状态格式无法解析"))?;
    status.center_thumb = status.rtc_key & 32 != 0;
    status.global_audio_cues = status.rtc_key & 16 != 0;
    Ok(status)
}

#[tauri::command]
pub(crate) async fn lan_device_status(app: tauri::AppHandle) -> Result<PairedLanStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        current_status(&app, read_peer()?.ok_or("请先配对 Wi-Fi 设备。")?)
            .map(|(_, status)| status)
    }).await.map_err(|_| "Wi-Fi 设备状态查询任务未完成。")?
}

#[derive(serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct LocalSelection {
    #[serde(default)]
    direction: i8,
    #[serde(default)]
    navigation_poll: bool,
    boot_id: String,
    sequence: u32,
    agent_id: String,
    session_id: String,
}

fn read_local_selection(peer: &Peer, boot: &str, request: u8) -> io::Result<LocalSelection> {
    read_selection_until(peer, boot, request, None)
}

fn read_selection_until(peer: &Peer, boot: &str, request: u8, until: Option<Instant>) -> io::Result<LocalSelection> {
    let bytes = exchange_link_bounded(peer, DEVICE_STATUS, &[request], Some(2048), IO_TIMEOUT, until)?.reply;
    let row: LocalSelection = serde_json::from_slice(&bytes)?;
    if row.boot_id != boot { return Err(io::Error::other("Wi-Fi device restarted")); }
    Ok(row)
}

fn current_status(app: &tauri::AppHandle, peer: Peer) -> Result<(Peer, PairedLanStatus), String> {
    let (peer, device) = read_peer_with_recovery(peer, query_component_status,
        "无法读取 Wi-Fi 设备状态，请确认设备在线且固件支持无线状态查询。")?;
    let (version, blocked) = ota::bundled_wifi6_status(app, &device.board_device_id);
    // The status payload is at its wire budget, so session selection is
    // advertised by answering selector 4 rather than by a rtcKey bit or field.
    let revision = component_events::pairing_revision();
    let selection = if device.control_trusted && !device.usb_active() {
        read_local_selection(&peer, &device.boot_id, 4).ok()
    } else { None };
    if let Some(row) = &selection { navigation::observe(&device.board_device_id, revision, row); }
    let session_selection = selection.is_some();
    // Status reads do not schedule writes. Background repairs have an independent owner.
    let status = PairedLanStatus {
        firmware_disposition: crate::firmware_policy::disposition(
            &device.firmware, version, blocked,
            crate::firmware_policy::Link::Wifi {
                supported: device.wireless_ota,
                trusted: device.control_trusted,
                usb_busy: device.usb_active(),
            },
        ),
        needs_font_check: crate::shared_font::supports(&device.firmware),
        session_selection, selection,
        address: peer.address.ip().to_string(),
        bundled_firmware_version: version,
        bundled_firmware_rollback_blocked: blocked,
        device,
    };
    Ok((peer, status))
}

#[derive(serde::Serialize)]
pub(crate) struct ConnectionSnapshot {
    address: Option<String>,
    status: Option<PairedLanStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[tauri::command]
pub(crate) async fn lan_connection_snapshot(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
) -> Result<ConnectionSnapshot, String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();
        let pairing = component_events::pairing_revision();
        let Some(peer) = read_peer()? else {
            // An unpaired desktop has no failed connection to diagnose.
            usb.observe_paired_wifi(pairing, started, None);
            return Ok(ConnectionSnapshot { address: None, status: None, error: None });
        };
        let address = peer.address.ip().to_string();
        let status = current_status(&app, peer).and_then(|(verified_peer, status)| {
            let current_pairing = component_events::pairing_revision();
            if current_pairing != pairing
                && !read_peer()?.is_some_and(|peer| widget_data::same_peer(&peer, &verified_peer))
            {
                return Err("Wi-Fi 配对已变化，请重新读取状态。".into());
            }
            // Address recovery can update the revision while retaining the authenticated peer.
            observe_route(&usb, current_pairing, started, Some(&status.device));
            Ok(status)
        });
        if status.is_err() {
            observe_route(&usb, pairing, started, None);
        }
        Ok(match status {
            Ok(status) => ConnectionSnapshot { address: Some(status.address.clone()), status: Some(status), error: None },
            Err(reason) => ConnectionSnapshot { address: Some(address), status: None, error: Some(reason) },
        })
    }).await.map_err(|_| "Wi-Fi 设备状态查询任务未完成。")?
}

// Both the dashboard and the background key monitor publish here after
// paired status reads. Discovery candidates, retries and media packets are
// not connection transitions. Remember no address, board ID or pairing key.
struct WifiActivity {
    last: Option<(u64, Instant, bool)>,
}

impl WifiActivity {
    fn change(&mut self, pairing: u64, current: u64, started: Instant, online: bool) -> Option<&'static str> {
        if pairing != current || self.last.is_some_and(|(_, at, _)| started < at) {
            return None;
        }
        let previous = self.last.replace((pairing, started, online));
        if previous.is_some_and(|(revision, _, up)| revision == pairing && up == online) {
            return None;
        }
        Some(if online { "ok" } else { "error" })
    }
}

fn observe_route(
    usb: &crate::usb_serial::UsbSerialManager, pairing: u64, started: Instant,
    status: Option<&LanDeviceStatus>,
) {
    fn lower_hex(text: &str, len: usize) -> bool {
        text.len() == len && text.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    }
    let online = status.filter(|status| {
        status.wifi_connected
            && status.board_device_id.strip_prefix("p4-").is_some_and(|id| lower_hex(id, 12))
            && lower_hex(&status.boot_id, 16)
    });
    usb.observe_paired_wifi(pairing, started, online.map(|s| (s.board_device_id.as_str(), s.boot_id.as_str())));
    static ACTIVITY: Mutex<WifiActivity> = Mutex::new(WifiActivity { last: None });
    if let Ok(mut activity) = ACTIVITY.lock() {
        if let Some(outcome) = activity.change(pairing, component_events::pairing_revision(), started, online.is_some()) {
            crate::client_activity::native("wifi", "connection", outcome);
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PairedLanStatus {
    firmware_disposition: crate::firmware_policy::Disposition,
    needs_font_check: bool,
    session_selection: bool,
    selection: Option<LocalSelection>,
    address: String,
    bundled_firmware_version: Option<&'static str>,
    bundled_firmware_rollback_blocked: bool,
    #[serde(flatten)]
    device: LanDeviceStatus,
}

#[tauri::command]
pub(crate) async fn lan_bluetooth_keyboard_config(
    app_handle: tauri::AppHandle,
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
    board_device_id: String,
    expected_boot_id: String,
    enabled: Option<bool>,
    slot: Option<u8>,
    chord: Option<u16>,
    conditional: Option<crate::ConditionalKeyboardUpdate>,
) -> Result<Value, String> {
    let guarded = conditional.is_some();
    let payload = crate::bluetooth_keyboard_payload(enabled, slot, chord, conditional)?;
    let reading = !guarded && enabled.is_none() && slot.is_none();
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_no_usb(&usb)?;
        let (peer, status) = read_with_recovery(query_status, "无法读取 Wi-Fi 设备状态。")?;
        if !status.control_trusted || !status.wifi_connected
            || status.board_device_id != board_device_id || status.boot_id != expected_boot_id
            || expected_boot_id.len() != 16 || !expected_boot_id.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("请确认当前 Wi-Fi 设备已配对并在线，再重新读取配置。".into());
        }
        let mut body = expected_boot_id.into_bytes();
        body.extend_from_slice(payload.to_string().as_bytes());
        require_no_usb(&usb)?;
        let bytes = exchange_response_with_timeout(&peer, KEYBOARD_CONFIG, &body,
            Some(KEYBOARD_CONFIG_REPLY_MAX), Duration::from_secs(5)).map_err(|_| {
                if reading { "无法读取 Wi-Fi 蓝牙快捷键配置，请确认设备在线且固件支持此功能。" }
                else { "Wi-Fi 未返回保存确认，请重新读取配置确认结果。" }
            })?;
        if bytes == [0] {
            return Err("设备未接受 Wi-Fi 配置请求，请确认 USB 已断开且设备空闲。".into());
        }
        let reply: Value = serde_json::from_slice(&bytes).map_err(|_| "设备返回的蓝牙配置无效。")?;
        if reply["boardDeviceId"].as_str() != Some(board_device_id.as_str()) {
            return Err("设备身份已变化，请重新读取配置。".into());
        }
        if reply["ok"].as_bool() != Some(true) {
            return Err(reply["message"].as_str().unwrap_or("设备未接受蓝牙配置。").into());
        }
        let mut verified = crate::verify_keyboard_update(reply, guarded)?;
        crate::assist_bluetooth_keyboard_after_config(&app_handle, &usb, &payload, &mut verified);
        Ok(verified)
    }).await.map_err(|_| "Wi-Fi 蓝牙配置任务未完成。")?
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum LanPanelOperation {
    ReadInput = 1,
    WriteInput = 2,
    ReadVolume = 3,
    ReadDiagnostics = 4,
    ReturnHome = 5,
    ReadComponents = 6,
    ResetInput = 7,
    RemoveComponent = 8,
    EnableMicrophone = 9,
    DisableMicrophone = 10,
    SetBubbleOpacity = 14,
    SetSleepSchedule = 15,
    SetBootTarget = 16,
}

#[derive(Default)]
pub(crate) struct PanelArgs {
    bindings: Option<Vec<crate::ButtonConfigBinding>>,
    removal: Option<LanComponentRemoval>,
    opacity: Option<u8>,
    enabled: Option<bool>,
    repeat: Option<Repeat>,
    sleep_minute: Option<u16>,
    wake_minute: Option<u16>,
    component_id: Option<String>,
}

impl PanelArgs {
    fn setting(&self, op: LanPanelOperation) -> Result<Option<DeviceSetting>, String> {
        use LanPanelOperation::{SetBootTarget, SetSleepSchedule};
        let invalid = || "设备设置参数无效。".to_string();
        match (op, self.enabled, self.repeat, self.sleep_minute, self.wake_minute, &self.component_id) {
            (SetSleepSchedule, Some(enabled), Some(repeat), Some(sleep), Some(wake), None) =>
                DeviceSetting::sleep(enabled, repeat, sleep, wake).map(Some),
            (SetBootTarget, None, None, None, None, Some(id)) =>
                DeviceSetting::boot_target(id.clone()).map(Some),
            (SetBootTarget | SetSleepSchedule, ..) => Err(invalid()),
            (_, None, None, None, None, None) => Ok(None),
            _ => Err(invalid()),
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LanComponentRemoval {
    component_id: String,
    preserve_save: bool,
    clear_device_save_confirmed: bool,
}

fn validate_font_target(status: &LanDeviceStatus, board: &str, boot: &str) -> Result<(), FontCheckError> {
    if !status.control_trusted || !status.panel_control || !status.wifi_connected ||
        status.board_device_id != board || status.boot_id != boot || !crate::usb_serial::bubble_pixels::valid_boot(boot) ||
        !crate::shared_font::supports(&status.firmware) {
        return Err(FontCheckError::manual("无线设备或配对状态已变化。"));
    }
    status.require_wireless_control().map_err(|message| FontCheckError::UsbBusy { message })
}

fn font_reply(bytes: &[u8], rid: &str, board: &str, boot: &str, probe: bool) -> Result<Value, String> {
    if bytes == [0] { return Err("设备暂未接受无线字库请求，请核对控制通道。".into()); }
    let reply: Value = serde_json::from_slice(bytes).map_err(|_| "设备未返回字库确认")?;
    if reply["requestId"] != rid || !panel_receipt_matches(&reply, board, boot) {
        return Err("无线字库确认标识不匹配。".into());
    }
    if probe && (reply["ok"] != true || !reply["loaded"].is_boolean()) {
        return Err("设备未确认字库状态。".into());
    }
    Ok(reply)
}

fn font_failure(write_attempted: bool, message: String) -> FontCheckError {
    if write_attempted { FontCheckError::manual(message) } else { FontCheckError::probe_unavailable() }
}

pub(crate) fn ensure_bubble_font(usb: &crate::usb_serial::UsbSerialManager, board: &str, boot: &str) -> Result<(), FontCheckError> {
    require_no_usb(usb).map_err(|message| FontCheckError::UsbBusy { message })?;
    let (peer, status) = read_with_recovery(query_status, "无法读取设备状态。")
        .map_err(|_| FontCheckError::probe_unavailable())?;
    validate_font_target(&status, board, boot)?;
    let current = || {
        require_no_usb(usb)?;
        if !read_peer()?.is_some_and(|saved| widget_data::same_peer(&saved, &peer)) {
            return Err("无线配对已变化。".into());
        }
        Ok(())
    };
    let mut write_attempted = false;
    let result = crate::shared_font::ensure_with_stream(board, |mut payload| {
        current()?;
        let rid = uuid::Uuid::new_v4().simple().to_string();
        payload["requestId"] = json!(rid);
        let mut body = boot.as_bytes().to_vec();
        body.push(12); // PET_LAN_PANEL_BUBBLE_FONT
        serde_json::to_writer(&mut body, &payload).map_err(|e| e.to_string())?;
        let probe = payload["phase"] == "status";
        // A lost begin ACK, a failed abort or a post-commit status timeout
        // must never promote the entire transaction to an automatic retry.
        write_attempted |= !probe;
        let bytes = exchange_response_with_timeout(&peer, PANEL_CONTROL, &body, Some(512), Duration::from_secs(12)).map_err(|e| e.to_string())?;
        font_reply(&bytes, &rid, board, boot, probe)
    }, Some(&mut |id, bytes| component::send_font(&peer, boot, id, bytes, current, || require_no_usb(usb))), None, current);
    result.map_err(|message| font_failure(write_attempted, message))
}

fn panel_receipt_matches(response: &Value, board: &str, boot: &str) -> bool {
    response["boardDeviceId"].as_str() == Some(board)
        && response.get("bootId").is_none_or(|id| id.as_str() == Some(boot))
}

// Pin the first authenticated read. A new Wi-Fi association or a schedule
// edited elsewhere must not inherit an outstanding retry.
struct LanSleepOrigin {
    peer: Peer,
    association: u32,
    plan: Value,
}

fn bind_sleep_origin(origin: &mut Option<LanSleepOrigin>, peer: &Peer, target: &ComponentTarget) -> Result<(), String> {
    let plan = &target.capabilities["sleepScheduleValue"];
    if let Some(first) = origin {
        if !widget_data::same_peer(peer, &first.peer) || target.association != first.association {
            return Err(crate::device_settings::STALE.into());
        }
        if plan != &first.plan {
            return Err("设备的定时计划已变化，未覆盖新设置。".into());
        }
    } else {
        let times = (plan["wakeMinute"].as_u64(), plan["sleepMinute"].as_u64());
        if !plan["enabled"].is_boolean() || !matches!(plan["repeat"].as_str(), Some("daily" | "weekdays"))
            || !matches!(times, (Some(wake), Some(sleep)) if wake < sleep && sleep < 1440)
        {
            return Err("未能读取当前定时休眠设置，请重新连接设备。".into());
        }
        *origin = Some(LanSleepOrigin { peer: peer.clone(), association: target.association, plan: plan.clone() });
    }
    Ok(())
}

fn sleep_retry_delay(reply: &Value, board: &str, boot: &str, retries: usize) -> Result<Duration, String> {
    use crate::device_settings::{sleep_busy, sleep_busy_message, SLEEP_RETRY_MS};
    if let Some(message) = sleep_busy(reply, board, boot) {
        return SLEEP_RETRY_MS.get(retries).copied().map(Duration::from_millis).ok_or(message);
    }
    // A transport change, identity change or pending reboot is terminal.
    if reply["boardDeviceId"] == board && reply["bootId"] == boot && reply["code"] == "device_busy"
        && reply["persisted"] == false && reply["ok"] == false
    {
        return Err(sleep_busy_message(reply["busyReason"].as_str()).into());
    }
    Err("设备未确认保存，请重新读取定时休眠设置。".into())
}

#[tauri::command]
pub(crate) async fn lan_panel_control(
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
    board_device_id: String,
    expected_boot_id: String,
    operation: LanPanelOperation,
    bindings: Option<Vec<crate::ButtonConfigBinding>>,
    removal: Option<LanComponentRemoval>,
    opacity: Option<u8>,
    enabled: Option<bool>,
    repeat: Option<Repeat>,
    sleep_minute: Option<u16>,
    wake_minute: Option<u16>,
    component_id: Option<String>,
) -> Result<Value, String> {
    run_panel_control(usb_manager, board_device_id, expected_boot_id, operation, PanelArgs {
        bindings, removal, opacity, enabled, repeat, sleep_minute, wake_minute, component_id,
    }).await
}

pub(crate) async fn run_panel_control(
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
    board_device_id: String,
    expected_boot_id: String,
    operation: LanPanelOperation,
    args: PanelArgs,
) -> Result<Value, String> {
    if expected_boot_id.len() != 16 || !expected_boot_id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("无法确认设备的启动身份，请重新连接。".into());
    }
    let mut body = expected_boot_id.clone().into_bytes();
    body.push(operation as u8);
    let setting = args.setting(operation)?;
    let PanelArgs {bindings, removal, opacity, ..} = args;
    let removed = removal.as_ref().map(|r| r.component_id.clone());
    match (operation, bindings, removal, opacity) {
        (LanPanelOperation::WriteInput, Some(bindings), None, None) if (1..=19).contains(&bindings.len()) => {
            let rows = crate::normalize_button_config_bindings(bindings, true)?;
            body.extend_from_slice(json!({"bindings": rows}).to_string().as_bytes());
        }
        (LanPanelOperation::RemoveComponent, None, Some(removal), None)
            if component::valid_id(&removal.component_id, 47)
                && removal.preserve_save != removal.clear_device_save_confirmed =>
        {
            body.extend_from_slice(json!({
                "componentId": removal.component_id,
                "preserveSave": removal.preserve_save,
            }).to_string().as_bytes());
        }
        (LanPanelOperation::SetBubbleOpacity, None, None, Some(value)) if (40..=100).contains(&value) => {
            body.extend_from_slice(json!({ "opacity": value }).to_string().as_bytes());
        }
        (LanPanelOperation::WriteInput | LanPanelOperation::RemoveComponent | LanPanelOperation::SetBubbleOpacity, _, _, _)
        | (_, Some(_), _, _) | (_, _, Some(_), _) | (_, _, _, Some(_)) => return Err("设备操作参数无效。".into()),
        (_, None, None, None) => {}
    }
    if body.len() > PANEL_REQUEST_MAX {
        return Err("设备操作内容超过长度限制。".into());
    }
    let usb = usb_manager.inner().clone();
    let mut origin: Option<LanSleepOrigin> = None;
    let mut retries = 0;
    let prefix_len = body.len();
    tauri::async_runtime::spawn_blocking(move || loop {
        require_no_usb(&usb)?;
        let (peer, status) = if let Some(first) = &origin {
            // After a negative receipt, do not rediscover or switch peers.
            let peer = read_peer()?.filter(|saved| widget_data::same_peer(saved, &first.peer))
                .ok_or(crate::device_settings::STALE)?;
            let status = query_status(&peer).map_err(|_| "无法读取 Wi-Fi 设备状态。")?;
            (peer, status)
        } else {
            read_with_recovery(query_status, "无法读取 Wi-Fi 设备状态。")?
        };
        if !status.wifi_connected || status.board_device_id != board_device_id || status.boot_id != expected_boot_id {
            return Err("Wi-Fi 设备身份已变化，请重新读取状态。".into());
        }
        if !status.panel_control
            || (matches!(operation, LanPanelOperation::EnableMicrophone | LanPanelOperation::DisableMicrophone)
                && !status.wireless_voice_input)
        {
            return Err("当前设备固件暂不支持这项无线操作。".into());
        }
        if !status.control_trusted {
            return Err("当前设备尚未授权 Wi-Fi 控制。".into());
        }
        status.require_wireless_control()?;
        if let Some(setting) = &setting {
            // The compact status header omits both settings. Recheck
            // the extended, boot-bound capability before every mutation.
            let target = read_component_target(&peer, &status)
                .map_err(|_| "无法确认无线设备是否支持此设置，请重新读取状态。")?;
            crate::device_settings::require_support(setting.topic(), &target.capabilities)?;
            if matches!(setting, DeviceSetting::Sleep { .. }) {
                bind_sleep_origin(&mut origin, &peer, &target)?;
            }
            if !read_peer()?.is_some_and(|saved| widget_data::same_peer(&saved, &peer)) {
                return Err(crate::device_settings::STALE.into());
            }
            let json = setting.payload().to_string();
            if json.len() > 256 {
                return Err("设备设置超过支持的长度。".into());
            }
            body.truncate(prefix_len);
            body.extend_from_slice(json.as_bytes());
        }
        require_no_usb(&usb)?;
        let bytes = exchange_response_with_timeout(&peer, PANEL_CONTROL, &body,
            Some(MAX_BODY - 2), Duration::from_secs(10)).map_err(|_| "设备未返回确认，请重新读取当前状态。")?;
        if bytes == [0] {
            // USB may have taken over between the query and the command.
            // Only refresh status. Never replay the original operation.
            if let Ok(latest) = query_status(&peer) {
                if latest.board_device_id == board_device_id && latest.boot_id == expected_boot_id {
                    latest.require_wireless_control()?;
                }
            }
            return Err("设备未接受无线请求，请检查连接和设备状态。".into());
        }
        let response: Value = serde_json::from_slice(&bytes).map_err(|_| "设备返回无效数据。")?;
        if require_no_usb(&usb).is_err() || !panel_receipt_matches(&response, &board_device_id, &expected_boot_id) {
            return Err("设备连接已变化，本次结果待核对。请读取当前设备状态。".into());
        }
        if response["ok"].as_bool() != Some(true) {
            if origin.is_some() {
                if !read_peer()?.is_some_and(|saved| widget_data::same_peer(&saved, &peer)) {
                    return Err(crate::device_settings::STALE.into());
                }
                let delay = sleep_retry_delay(&response, &board_device_id, &expected_boot_id, retries)?;
                retries += 1;
                std::thread::sleep(delay);
                continue;
            }
            return Err(response["message"].as_str().unwrap_or("设备拒绝这项无线操作。").into());
        }
        if let Some(setting) = &setting {
            if !read_peer()?.is_some_and(|saved| widget_data::same_peer(&saved, &peer)) {
                return Err(crate::device_settings::STALE.into());
            }
            setting.verify(&response, &board_device_id, &expected_boot_id)?;
        }
        if matches!(operation, LanPanelOperation::WriteInput | LanPanelOperation::ResetInput) {
            crate::voice_engine::buttons_changed();
        }
        if let Some(id) = removed { crate::activity_lifecycle::forget(&id, Some(&board_device_id)); }
        return Ok(response);
    }).await.map_err(|_| "无线设备操作任务未完成。")?
}

#[derive(serde::Serialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub(crate) enum LanVolumeResult {
    Unknown,
    Pending,
    Applying,
    Applied,
    Failed,
    Cancelled,
}

fn volume_result(reply: &[u8]) -> io::Result<LanVolumeResult> {
    match reply {
        [0] => Ok(LanVolumeResult::Unknown),
        [2] => Ok(LanVolumeResult::Pending),
        [3 | 4] => Ok(LanVolumeResult::Applying),
        [5] => Ok(LanVolumeResult::Applied),
        [6] => Ok(LanVolumeResult::Failed),
        [7] => Ok(LanVolumeResult::Cancelled),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

fn volume_request_body(id: [u8; 16], boot: &str, volume: u8) -> Result<[u8; 33], String> {
    if boot.len() != 16 || !boot.bytes().all(|b| b.is_ascii_hexdigit()) || volume > 100 {
        return Err("请确认设备启动 ID 及 0–100 的整数音量。".into());
    }
    let mut body = [0; 33];
    body[..16].copy_from_slice(boot.as_bytes());
    body[16..32].copy_from_slice(&id);
    body[32] = volume;
    Ok(body)
}

#[tauri::command]
pub(crate) async fn lan_volume_request(
    expected_boot_id: String,
    volume: u8,
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
) -> Result<([u8; 16], LanVolumeResult), String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        require_no_usb(&usb)?;
        let mut id = [0; 16];
        SystemRandom::new().fill(&mut id).map_err(|_| "无法生成音量请求。")?;
        let body = volume_request_body(id, &expected_boot_id, volume)?;
        let (peer, status) = read_with_recovery(query_status, "设备当前不可达，音量请求未发送。")?;
        if !status.trusted_volume || !status.control_trusted || status.boot_id != expected_boot_id {
            return Err("音量请求需要已授权的当前设备，请重新读取状态。".into());
        }
        require_no_usb(&usb)?;
        let result = match exchange_response(&peer, VOLUME_REQUEST, &body, Some(1)).as_deref() {
            Ok([0]) => return Err("设备未接受音量请求，请确认设备在线且空闲。".into()),
            Ok([3]) => LanVolumeResult::Applying,
            _ => LanVolumeResult::Unknown,
        };
        Ok((id, result))
    }).await.map_err(|_| "音量请求任务未完成。")?
}

#[tauri::command]
pub(crate) async fn lan_volume_result(id: [u8; 16]) -> Result<LanVolumeResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let (_, result) = read_with_recovery(|peer| {
            let reply = exchange_response(peer, VOLUME_RESULT, &id, Some(1))?;
            volume_result(&reply)
        }, "无法查询音量结果，请检查设备连接。")?;
        Ok(result)
    }).await.map_err(|_| "音量查询任务未完成。")?
}

fn read_before(stream: &mut TcpStream, mut buffer: &mut [u8], deadline: Instant) -> io::Result<()> {
    while !buffer.is_empty() {
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        stream.set_read_timeout(Some(timeout))?;
        let read = stream.read(buffer)?;
        if read == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        buffer = &mut buffer[read..];
    }
    Ok(())
}

#[allow(dead_code)]
pub(crate) fn pairing_cli() -> Option<Result<(), String>> {
    let mut args = std::env::args_os().skip(1);
    match args.next()?.to_str()? {
        "--lan-agent-pair" => Some((|| {
            let ip = args
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or("Usage: --lan-agent-pair <device IPv4>; pass the code on stdin.")?;
            if args.next().is_some() {
                return Err("Pass the pairing code on stdin only.".into());
            }
            let mut code = Zeroizing::new(String::new());
            io::stdin()
                .lock()
                .take(96)
                .read_line(&mut code)
                .map_err(|_| "Cannot read the pairing code.")?;
            pair(&ip, &code).map(|_| ())
        })()),
        "--lan-agent-forget" => Some((|| {
            if args.next().is_some() {
                return Err("Usage: --lan-agent-forget".into());
            }
            forget()
        })()),
        _ => None,
    }
}

fn sha512(parts: &[&[u8]]) -> Zeroizing<[u8; 64]> {
    let mut hash = digest::Context::new(&digest::SHA512);
    for part in parts {
        hash.update(part);
    }
    let mut output = Zeroizing::new([0; 64]);
    output.copy_from_slice(hash.finish().as_ref());
    output
}

fn srp_client_secret(
    prime: &BigUint,
    private_a: &BigUint,
    public_a: &[u8],
    public_b: &[u8],
    salt: &[u8; 16],
    pin: &[u8],
) -> io::Result<(Zeroizing<[u8; 64]>, Zeroizing<[u8; 64]>)> {
    let generator = BigUint::from(5u8);
    let b = BigUint::from_bytes_be(public_b);
    if public_b.is_empty() || public_b.len() > SRP_BYTES || public_b[0] == 0 || &b >= prime {
        return Err(io::ErrorKind::InvalidData.into());
    }

    let prime_bytes = prime.to_bytes_be();
    let mut padded_g = [0; SRP_BYTES];
    padded_g[SRP_BYTES - 1] = 5;
    let padding = [0; SRP_BYTES];
    let k = BigUint::from_bytes_be(sha512(&[&prime_bytes, &padded_g]).as_ref());
    let u = BigUint::from_bytes_be(
        sha512(&[public_a, &padding[..SRP_BYTES - public_b.len()], public_b]).as_ref(),
    );
    if u == BigUint::from(0u8) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let password_hash = sha512(&[SRP_IDENTITY, b":", pin]);
    let x = Zeroizing::new(BigUint::from_bytes_be(
        sha512(&[salt, password_hash.as_ref()]).as_ref(),
    ));
    let verifier = Zeroizing::new(generator.modpow(&x, prime));
    let kv = Zeroizing::new((k * &*verifier) % prime);
    let base = Zeroizing::new((b + prime - &*kv) % prime);
    if *base == BigUint::from(0u8) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let exponent = Zeroizing::new(private_a + u * &*x);
    let shared = Zeroizing::new(base.modpow(&exponent, prime));
    let shared_bytes = Zeroizing::new(shared.to_bytes_be());
    let secret = sha512(&[&shared_bytes]);
    let mut group_hash = sha512(&[&prime_bytes]);
    for (byte, other) in group_hash.iter_mut().zip(sha512(&[&padded_g]).iter()) {
        *byte ^= *other;
    }
    let identity_hash = sha512(&[SRP_IDENTITY]);
    let proof = sha512(&[
        group_hash.as_ref(),
        identity_hash.as_ref(),
        salt,
        public_a,
        public_b,
        secret.as_ref(),
    ]);
    Ok((secret, proof))
}

fn pair_with_pin(address: SocketAddr, pin: &[u8]) -> io::Result<Peer> { pair_exchange(address,pin,false) }
fn pair_exchange(address: SocketAddr, pin: &[u8], confirm:bool) -> io::Result<Peer> {
    let prime = BigUint::parse_bytes(SRP_PRIME.as_bytes(), 16).expect("SRP group prime");
    let generator = BigUint::from(5u8);
    let rng = SystemRandom::new();
    let mut private = Zeroizing::new([0u8; 32]);
    let (private_a, public_a) = loop {
        rng.fill(private.as_mut())
            .map_err(|_| io::ErrorKind::Other)?;
        private[0] |= 0x80;
        let a = Zeroizing::new(BigUint::from_bytes_be(private.as_ref()));
        let public = generator.modpow(&a, &prime).to_bytes_be();
        if public.len() == SRP_BYTES && public[0] < 0x80 {
            break (a, public);
        }
    };
    let mut client_nonce = [0; 16];
    rng.fill(&mut client_nonce)
        .map_err(|_| io::ErrorKind::Other)?;
    let mut stream = TcpStream::connect_timeout(&address, IO_TIMEOUT)?;
    let deadline = Instant::now() + if confirm {Duration::from_secs(20)} else {PAIR_TIMEOUT};
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.set_nodelay(true)?;
    stream.write_all(&client_nonce)?;
    let mut server_nonce = [0; 16];
    read_before(&mut stream, &mut server_nonce, deadline)?;
    let size = (SRP_BYTES as u16).to_be_bytes();
    stream.write_all(&[if confirm {5} else {PAIR_PIN}, size[0], size[1]])?;
    stream.write_all(&public_a)?;
    let mut salt = [0; 16];
    read_before(&mut stream, &mut salt, deadline)?;
    let mut length = [0; 2];
    read_before(&mut stream, &mut length, deadline)?;
    let length = u16::from_be_bytes(length) as usize;
    if !(1..=SRP_BYTES).contains(&length) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut public_b = [0; SRP_BYTES];
    read_before(&mut stream, &mut public_b[..length], deadline)?;
    let (secret, proof) = srp_client_secret(
        &prime,
        &private_a,
        &public_a,
        &public_b[..length],
        &salt,
        pin,
    )?;
    let master = hmac::Key::new(hmac::HMAC_SHA256, secret.as_ref());
    let mut transcript = hmac::Context::with_key(&master);
    transcript.update(b"P4LAN1");
    transcript.update(&client_nonce);
    transcript.update(&server_nonce);
    let mut key = Zeroizing::new([0; 16]);
    key.copy_from_slice(&transcript.sign().as_ref()[..16]);
    let peer = Peer { address, key };

    let mut response = Zeroizing::new([0; 64]);
    let result = stream
        .write_all(proof.as_ref())
        .and_then(|_| read_before(&mut stream, response.as_mut(), deadline));
    drop(stream);
    if result.is_ok() {
        let expected = sha512(&[&public_a, proof.as_ref(), secret.as_ref()]);
        // Use a constant-time comparison of the server's proof.
        #[allow(deprecated)]
        ring::constant_time::verify_slices_are_equal(expected.as_ref(), response.as_ref())
            .map_err(|_| io::ErrorKind::InvalidData)?;
    }
    // A lost acknowledgement may follow a successful device commit. Verify
    // the derived key with a read-only probe, without replaying the pairing.
    retry_uncommitted_offer(|| exchange(&peer, PROBE, &[]))?;
    Ok(peer)
}

fn valid_pin(code: &str) -> bool {
    code.len() == 4 && code.bytes().all(|b| b.is_ascii_digit())
}

fn pair(ip: &str, code: &str) -> Result<String, String> {
    if ip.len() > 32 || code.len() > 96 {
        return Err("Invalid LAN pairing input.".into());
    }
    let code = code.trim();
    if !valid_pin(code) {
        return Err("Enter the four digits shown on the device.".into());
    }
    let address = parse_address(ip.trim())?;
    let path = config_path()?;
    crate::ensure_private_directory(path.parent().ok_or("Invalid pairing directory.")?)?;
    let peer = pair_with_pin(address, code.as_bytes())
        .map_err(|_| "Pairing failed. Generate a new code on the device before retrying.")?;
    save_pairing(&path, &peer)
}
static PAIRING_MUTATION: Mutex<()> = Mutex::new(());

fn save_pairing(path: &std::path::Path, peer: &Peer) -> Result<String, String> {
    let _guard = PAIRING_MUTATION.lock().map_err(|_| "配对记录繁忙")?;
    save_peer(path, peer)
}

fn save_peer(path:&std::path::Path, peer:&Peer)->Result<String,String>{
    let address=peer.address.ip().to_string();
    let mut config=Zeroizing::new(format!("{address}\n"));
    for byte in peer.key.iter(){use std::fmt::Write as _;write!(config,"{byte:02x}").expect("String");}
    crate::secure_config::write(path,PURPOSE,config.as_bytes())?;
    invalidate_peer_cache();
    component_events::pairing_changed();
    Ok(address)
}
static DISCOVERED: Mutex<Vec<(String,SocketAddr,Instant,bool)>>=Mutex::new(Vec::new());
fn scan_network(timeout: Duration) -> Result<Vec<Value>, String> {
    let socket=UdpSocket::bind((Ipv4Addr::UNSPECIFIED,0)).map_err(|_|"无法开启局域网发现")?;
    socket.set_broadcast(true).map_err(|_|"无法开启局域网发现")?;
    socket.set_read_timeout(Some(Duration::from_millis(200))).map_err(|_|"无法开启局域网发现")?;
    let nonce=uuid::Uuid::new_v4().simple().to_string();
    let request=format!("HACHI-DISCOVER-1 {nonce}");
    let networks=sysinfo::Networks::new_with_refreshed_list();
    let targets=discovery::broadcast_targets(networks.iter().flat_map(|(_,network)|network.ip_networks()).filter_map(|network|match network.addr {
        std::net::IpAddr::V4(ip)=>Some((ip,network.prefix)), _=>None,
    }));
    let mut results=Vec::new();let mut peers=Vec::new();let deadline=Instant::now()+timeout;
    let mut sent=false;let mut send_error=String::new();
    let mut last=Instant::now()-Duration::from_secs(1);
    while Instant::now()<deadline{
      if last.elapsed()>Duration::from_millis(700){
        // macOS may deny the first datagram while showing its permission prompt.
        // Give authorization time to complete instead of immediately failing.
        for target in &targets {
          match socket.send_to(request.as_bytes(),(*target,29462)) {
            Ok(_)=>sent=true,
            Err(error)=>send_error=error.to_string(),
          }
        }
        last=Instant::now();
      }
      let mut data=[0u8;512];if let Ok((n,from))=socket.recv_from(&mut data){
        let Ok(v)=serde_json::from_slice::<Value>(&data[..n]) else{continue};
        if v["protocol"]!=2 || v["nonce"]!=nonce || from.port()!=29462{continue}
        let Some(id)=v["id"].as_str().filter(|s|s.starts_with("p4-")&&s.len()==15&&s[3..].bytes().all(|b|b.is_ascii_hexdigit())) else{continue};
        let address=SocketAddr::new(from.ip(),PORT);
        if parse_address(&from.ip().to_string()).is_err() || peers.iter().any(|(_,a,_,_)|*a==address){continue}
        let automatic = v["pairing"] == "auto-unpaired-v1";
        let ready = automatic && v["ready"] == true;
        peers.push((id.to_owned(),address,Instant::now(),ready));
        results.push(json!({"id":id,"ip":from.ip().to_string(),"ready":ready,
          "supportsAutomatic":automatic,"paired":v["paired"].as_bool()}));
        if peers.len()>=32{break}
      }
    }
    if !sent {return Err(format!("无法发送设备发现请求：{send_error}。请允许客户端访问本地网络后重试。"));}
    Ok(results)
}
fn discover() -> Result<Vec<Value>, String> {
    let results = scan_network(Duration::from_secs(6))?;
    let now = Instant::now();
    *DISCOVERED.lock().map_err(|_| "设备发现繁忙")? = results.iter().filter_map(|result| {
        Some((
            result["id"].as_str()?.to_owned(),
            parse_address(result["ip"].as_str()?).ok()?,
            now,
            result["ready"] == true,
        ))
    }).collect();
    Ok(results)
}

fn find_paired_peer(
    previous: &Peer,
    candidates: impl IntoIterator<Item = SocketAddr>,
    mut authenticate: impl FnMut(&Peer) -> bool,
) -> Option<Peer> {
    candidates.into_iter().filter(|address| *address != previous.address).take(8).find_map(|address| {
        let candidate = Peer { address, key: previous.key.clone() };
        authenticate(&candidate).then_some(candidate)
    })
}

fn recover_pairing(previous: &Peer) -> Result<(), String> {
    static SCAN: Mutex<()> = Mutex::new(());
    let _scan = SCAN.try_lock().map_err(|_| "正在重新发现 Wi-Fi 设备，请稍后重试。")?;
    if !load_peer().is_some_and(|p| widget_data::same_peer(&p, previous)) {
        return Err("配对已变更，停止重新发现。".into());
    }
    let results = scan_network(Duration::from_millis(1700))?;
    let addresses = link_monitor::candidates(previous, &results);
    let mut failure = None;
    let Some(recovered) = find_paired_peer(previous, addresses, |candidate| {
        // Discovery is just a hint. Authenticate using the original pairing.
        let deadline = Instant::now() + IO_TIMEOUT;
        match exchange_link_bounded(candidate, PROBE, &[], None, IO_TIMEOUT, Some(deadline)) {
            Ok(_) => true,
            Err(error) => { failure = Some(error); false }
        }
    }) else {
        return Err(failure.map_or_else(|| "未发现其他已配对候选地址。".into(),
            |last| format!("发现了候选地址，最后一次原配对探测：{last}。")));
    };
    let _guard = PAIRING_MUTATION.lock().map_err(|_| "配对记录繁忙")?;
    if read_peer()?.is_some_and(|current| current.address == previous.address && current.key.as_ref() == previous.key.as_ref()) {
        save_peer(&config_path()?, &recovered)?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn lan_agent_discover()->Result<Vec<Value>,String>{tauri::async_runtime::spawn_blocking(discover).await.map_err(|_|"设备发现失败")?}
#[tauri::command]
pub(crate) async fn lan_agent_pair_confirm(
    app: tauri::AppHandle, id: String, ip: String,
) -> Result<String, String> {
    let address = DISCOVERED.lock().map_err(|_| "设备发现繁忙")?.iter()
        .find(|(board_id, address, seen, ready)| *ready && board_id == &id
            && address.ip().to_string() == ip && seen.elapsed() < Duration::from_secs(180))
        .map(|(_, address, _, _)| *address)
        .ok_or("设备发现已过期，请重新发现")?;
    let saved = tauri::async_runtime::spawn_blocking(move || {
        let path = config_path()?;
        crate::ensure_private_directory(path.parent().ok_or("配对目录无效")?)?;
        let _pairing = PAIRING_MUTATION.lock().map_err(|_| "配对记录繁忙")?;
        let peer = pair_exchange(address, b"Hachimodock-auto-v1", true)
            .map_err(|_| "配对未完成，请重新发现后重试。设备若已与其他电脑配对，请先在设备上解除配对。")?;
        let status = query_status(&peer).or_else(|_| query_status(&peer))
            .map_err(|_| "无法核对设备身份，请在设备上解除配对后重试。")?;
        if status.board_device_id != id || !status.wifi_connected {
            return Err("配对设备与所选设备不一致，原有本机配对已保留。".into());
        }
        save_peer(&path, &peer)
    }).await.map_err(|_| "配对任务失败")??;
    std::thread::spawn(move || { let _ = crate::ensure_bridge_runtime_blocking(app, None); });
    Ok(saved)
}

fn forget() -> Result<(), String> {
    let _guard = PAIRING_MUTATION.lock().map_err(|_| "配对记录繁忙")?;
    invalidate_peer_cache();
    let result = match std::fs::remove_file(config_path()?) {
        Ok(()) => { component_events::pairing_changed(); Ok(()) },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("Cannot remove the local LAN pairing.".into()),
    };
    drop(_guard);
    #[cfg(windows)]
    if result.is_ok() && crate::windows_login::retire_if_unbound().is_err() {
        eprintln!("[lan-agent] could not check the Windows login item");
    }
    result
}

#[cfg(windows)]
pub(crate) fn has_pairing_record() -> Result<bool, String> {
    config_path()?.try_exists().map_err(|e| e.to_string())
}

#[tauri::command]
pub(crate) async fn lan_agent_pair(
    app: tauri::AppHandle,
    ip: String,
    code: String,
) -> Result<String, String> {
    let code = Zeroizing::new(code);
    let address = tauri::async_runtime::spawn_blocking(move || pair(&ip, &code))
        .await
        .map_err(|_| "LAN pairing worker unavailable.")??;
    std::thread::spawn(move || {
        let _ = crate::ensure_bridge_runtime_blocking(app, None);
    });
    Ok(address)
}

#[tauri::command]
pub(crate) async fn lan_agent_forget() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(forget)
        .await
        .map_err(|_| "LAN pairing worker unavailable.")?
}

#[tauri::command]
pub(crate) async fn lan_agent_pair_status() -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        read_peer().map(|peer| peer.map(|peer| peer.address.ip().to_string()))
    })
    .await
    .map_err(|_| "LAN pairing worker unavailable.")?
}

fn read_peer() -> Result<Option<Peer>, String> {
    let Some(config) = crate::secure_config::read(&config_path()?, PURPOSE)? else {
        return Ok(None);
    };
    let config = Zeroizing::new(config);
    let (ip, code) = config.split_once('\n').ok_or("Invalid LAN pairing data.")?;
    parse_peer(ip, code).map(Some)
}

static PEER_CACHE: Mutex<Option<(u64, Instant, Option<Peer>)>> = Mutex::new(None);
const PEER_CACHE_TTL: Duration = Duration::from_secs(5);

fn invalidate_peer_cache() {
    link_monitor::invalidate();
    if let Ok(mut guard) = PEER_CACHE.lock() {
        *guard = None;
        idle_poll::CACHE_CHANGED.notify_all();
    }
}

fn load_peer() -> Option<Peer> {
    let revision = component_events::pairing_revision();
    if let Ok(guard) = PEER_CACHE.lock() {
        if let Some((cached_rev, cached_at, cached_peer)) = guard.as_ref() {
            if *cached_rev == revision && cached_at.elapsed() < PEER_CACHE_TTL {
                return cached_peer.clone();
            }
        }
    }
    let loaded = read_peer().ok().flatten();
    if let Ok(mut guard) = PEER_CACHE.lock() {
        if component_events::pairing_revision() == revision {
            let became_available = loaded.is_some() && matches!(guard.as_ref(), Some((_, _, None)));
            *guard = Some((revision, Instant::now(), loaded.clone()));
            if became_available {
                idle_poll::CACHE_CHANGED.notify_all();
            }
        }
    }
    loaded
}

pub(crate) fn paired() -> bool {
    load_peer().is_some()
}

mod background_sessions;
pub(super) use background_sessions::publish_background_sessions;

struct SessionSnapshot {
    // Local only. A background display refresh must not echo a selection ACK.
    seen_selection: Option<(u64, u32)>,
    value: Value,
    observed: Instant,
    voice_observed: Option<Instant>,
    voice_target: crate::P4SessionBinding,
    boot_id: String,
}
static SESSIONS: Mutex<Option<SessionSnapshot>> = Mutex::new(None);
// Order explicit follow changes with background presentation snapshots.
static FOLLOW: Mutex<()> = Mutex::new(());

fn clipped(value: &Value, bytes: usize) -> Value {
    let mut text = String::new();
    for c in value
        .as_str()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control() || *c == '\n' || *c == '\r' || *c == '\t')
    {
        if text.len() + c.len_utf8() > bytes {
            break;
        }
        text.push(c);
    }
    Value::String(text)
}

fn session_payload(input: &Value, agent: &str) -> Result<Value, String> {
    let rows = input["sessions"]
        .as_array()
        .filter(|rows| rows.len() <= 8)
        .ok_or("Invalid LAN session queue.")?;
    let active = input["activeSessionIds"]
        .as_array()
        .filter(|ids| ids.len() <= 8)
        .ok_or("Invalid LAN active sessions.")?;
    let sessions: Vec<_> = rows.iter().map(|row| json!({
        "id": clipped(&row["id"], 127),
        "agentId": agent,
        "title": clipped(&row["title"], 191),
        "content": clipped(&row["content"], 383),
        "state": clipped(&row["state"], 23),
        "transitionRevision": row["transitionRevision"].as_u64().unwrap_or(0).min(9_007_199_254_740_991),
        "terminalRemainingMs": row["terminalRemainingMs"].as_u64().unwrap_or(0).min(60_000),
    })).collect();
    Ok(json!({
        "agentId": agent,
        "sessionId": clipped(&input["sessionId"], 127),
        "title": clipped(&input["title"], 191),
        "index": input["index"].as_u64().unwrap_or(0).min(999),
        "count": input["count"].as_u64().unwrap_or(0).min(999),
        "displayEnabled": input["displayEnabled"].as_bool().unwrap_or(false),
        "selectionSequence": input["selectionSequence"].as_u64(),
        "activeSessionIds": active.iter().map(|id| clipped(id, 127)).collect::<Vec<_>>(),
        "sessions": sessions,
    }))
}

#[tauri::command]
pub(crate) fn lan_agent_sessions(input: Value) -> Result<(), String> {
    if !crate::agent_session_feed::renderer_present() {return Err("管理窗口已关闭，请刷新会话".into());}
    let agent = input["agentId"]
        .as_str()
        .and_then(crate::normalize_agent_id)
        .ok_or("Invalid LAN Agent.")?;
    if agent != crate::resolve_usb_inject_agent_id() {
        return Ok(());
    }
    let value = session_payload(&input, &agent)?;
    let mut slot = SESSIONS.lock().map_err(|_| "LAN session queue unavailable.")?;
    if !crate::agent_session_feed::renderer_present() {return Err("管理窗口已关闭，请刷新会话".into());}
    let now = Instant::now();
    crate::session_lease::remember(input["boardDeviceId"].as_str().unwrap_or_default(),
        input["bootId"].as_str().unwrap_or_default(), None, input["streamId"].as_str().unwrap_or_default(),
        input["cursor"].as_u64().unwrap_or_default(), &value, input["backgroundDisplay"] == true,
        input["clearedAt"].as_u64().unwrap_or_default(), input["selectedAt"].as_u64().unwrap_or_default());
    *slot = Some(SessionSnapshot {
        seen_selection: value["selectionSequence"].as_u64()
            .and_then(|n| u32::try_from(n).ok()).filter(|n| *n != 0)
            .map(|n| (component_events::pairing_revision(), n)),
        voice_target: crate::P4SessionBinding {
            board_device_id: input["boardDeviceId"].as_str().unwrap_or_default().into(),
            agent_id: agent,
            session_id: input["sessionId"].as_str().filter(|s| *s != "auto").unwrap_or_default().into(),
            session_title: input["title"].as_str().unwrap_or_default().into(),
            session_cwd: input["sessionCwd"].as_str().unwrap_or_default().into(),
            session_title_unique: input["sessionTitleUnique"] == true,
            auto_follow: input["autoFollow"] == true,
            ..Default::default()
        },
        boot_id: input["bootId"].as_str().unwrap_or_default().into(),
        value,
        observed: now,
        voice_observed: Some(now),
    });
    Ok(())
}

pub(crate) fn voice_target(board: &str, boot: &str) -> Option<crate::P4SessionBinding> {
    let guard = SESSIONS.lock().ok()?;
    let row = guard.as_ref()?;
    (row.voice_target.board_device_id == board && row.boot_id == boot &&
        row.voice_observed?.elapsed() <= SNAPSHOT_MAX_AGE).then(|| row.voice_target.clone())
}

// Fresh display evidence does not renew the voice route or acknowledge a
// joystick selection. USB takeover, a new boot or a new UI snapshot wins.
pub(super) fn refresh_display_lease(
    usb: &crate::usb_serial::UsbSerialManager, board: &str, boot: &str, old: &Value, renewed: &Value,
) -> Option<()> {
    require_no_usb(usb).ok()?;
    let peer = load_peer()?;
    let status = query_status(&peer).ok()?;
    if !status.wifi_connected || status.board_device_id != board || status.boot_id != boot {return None}
    let _follow = FOLLOW.try_lock().ok()?;
    require_no_usb(usb).ok()?;
    if !widget_data::same_peer(&peer, &load_peer()?) {return None}
    let mut guard = SESSIONS.lock().ok()?;
    let snapshot = guard.as_mut()?;
    if snapshot.voice_target.board_device_id != board || snapshot.boot_id != boot
        || snapshot.value != *old || snapshot.observed.elapsed() < Duration::from_secs(7) {return None}
    snapshot.value = renewed.clone();
    snapshot.observed = Instant::now();
    Some(())
}

fn current_sessions(agent: &str) -> Option<Value> {
    let snapshot = SESSIONS.lock().ok()?;
    let snapshot = snapshot.as_ref()?;
    if agent == "antigravity" && snapshot.value["sessions"].as_array().is_some_and(Vec::is_empty) { return None; }
    let age = snapshot.observed.elapsed();
    if age > SNAPSHOT_MAX_AGE || snapshot.value["agentId"] != agent {
        return None;
    }
    let mut value = snapshot.value.clone();
    for row in value["sessions"].as_array_mut()? {
        let remaining = row["terminalRemainingMs"].as_u64().unwrap_or(0);
        row["terminalRemainingMs"] = json!(remaining.saturating_sub(age.as_millis() as u64));
    }
    Some(value)
}

pub(crate) fn initial_follow_sessions(agent: &str, input: Option<&Value>) -> Result<Option<Value>, String> {
    let Some(snapshot) = input else { return Ok(None); };
    if snapshot["agentId"].as_str() != Some(agent) {
        return Err("会话与目标 Agent 不一致。".into());
    }
    session_payload(snapshot, agent).map(Some)
}

pub(crate) fn initial_follow_status(agent: &str, sessions: Option<&Value>) -> Value {
    let mut state = json!({"source": agent, "state": "idle", "event": "source.follow_changed",
        "reason": "source.follow_changed", "tsMs": crate::current_timestamp_ms()});
    if let Some(row) = sessions.filter(|s| s["displayEnabled"] == true)
        .and_then(|s| s["sessions"].as_array()).and_then(|rows| rows.first()) {
        state["state"] = row["state"].clone();
        state["sessionId"] = row["id"].clone();
        state["displayTitle"] = row["title"].clone();
        state["displayContent"] = row["content"].clone();
    }
    state
}

#[tauri::command]
pub(crate) async fn lan_follow_agent(
    navigation_sequence: Option<u32>,
    initial_sessions: Option<Value>,
    enabled_agents: Option<Vec<String>>,
    board_device_id: String,
    boot_id: String,
    agent_id: String,
    usb_manager: tauri::State<'_, crate::usb_serial::UsbSerialManager>,
) -> Result<(), String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let agent = crate::normalize_agent_id(&agent_id).ok_or("目标 Agent 无效。")?;
        crate::require_detected_follow_target(&agent)?;
        require_no_usb(&usb)?;
        let _session = crate::p4_session_update_gate().lock().map_err(|_| "切换跟随暂不可用。")?;
        let _follow = FOLLOW.lock().map_err(|_| "切换跟随暂不可用。")?;
        let (peer, status) = read_with_recovery(query_status, "无法确认已配对的 Wi-Fi 设备。")?;
        if board_device_id.is_empty() || boot_id.is_empty() || !status.wifi_connected
            || status.board_device_id != board_device_id || status.boot_id != boot_id
        {
            return Err("设备或启动状态已变化，本次未切换跟随。".into());
        }
        status.require_wireless_control()?;
        let _pairing = PAIRING_MUTATION.lock().map_err(|_| "配对记录繁忙")?;
        require_no_usb(&usb)?;
        if !load_peer().is_some_and(|current| current.address == peer.address
            && current.key.as_ref() == peer.key.as_ref())
        {
            return Err("Wi-Fi 配对已变化，本次未切换跟随。".into());
        }
        if navigation_sequence.is_some_and(|seq| !navigation::submit(&peer, &board_device_id, &boot_id, seq)) {
            return Err("摇杆输入已失效，本次未切换跟随。".into());
        }
        require_no_usb(&usb)?;
        let _switch = crate::require_idle_agent_switch(Some(&board_device_id))?;
        let sessions = initial_follow_sessions(&agent, initial_sessions.as_ref())?.or_else(|| current_sessions(&agent)).unwrap_or_else(|| json!({
            "agentId": agent, "sessionId": "auto", "sessions": [],
            "activeSessionIds": [], "displayEnabled": false,
        }));
        let body = serde_json::to_vec(&json!({
            "source": agent, "sessions": sessions, "status": initial_follow_status(&agent, Some(&sessions)),
        }))
            .map_err(|_| "无法准备 Wi-Fi 跟随指令。")?;
        let mut intent = crate::follow_transaction::Intent::begin(&board_device_id, &boot_id, None,
            &agent, enabled_agents.unwrap_or_else(|| vec![agent.clone()]))?;
        exchange(&peer, SNAPSHOT, &body).map_err(|_| crate::follow_transaction::PENDING)?;
        intent.finish_wifi()
    }).await.map_err(|_| "Wi-Fi 跟随任务未完成。")?
}

pub(super) fn observe_follow(usb: &crate::usb_serial::UsbSerialManager, board: &str, boot: &str) -> Result<Value, String> {
    let pending = crate::follow_transaction::PENDING;
    require_no_usb(usb)?;
    let _follow = FOLLOW.lock().map_err(|_| pending)?;
    let _pair = PAIRING_MUTATION.lock().map_err(|_| pending)?;
    let peer = read_peer()?.ok_or(pending)?;
    let status = query_status(&peer).map_err(|_| pending)?;
    if status.usb_active() || !status.control_trusted || !status.panel_control || !status.wifi_connected
        || status.board_device_id != board || status.boot_id != boot || boot.len() != 16 {
        return Err(pending.into());
    }
    let mut body = boot.as_bytes().to_vec();
    body.push(LanPanelOperation::ReadDiagnostics as u8);
    let reply = exchange_response(&peer, PANEL_CONTROL, &body, Some(MAX_BODY-2)).map_err(|_| pending)?;
    require_no_usb(usb)?;
    serde_json::from_slice(&reply).map_err(|_| pending.into())
}

fn status_payload(input: &Value) -> Value {
    let mut result = Map::new();
    for (key, max) in [
        ("state", 31),
        ("status", 31),
        ("event", 95),
        ("statusText", 95),
        ("sessionId", 127),
        ("sessionTitle", 191),
        ("displayTitle", 191),
        ("displayContent", 383),
        ("text", 383),
        ("message", 383),
        ("title", 191),
    ] {
        if input[key].is_string() {
            result.insert(key.to_string(), clipped(&input[key], max));
        }
    }
    if let Some(ts) = input["tsMs"].as_u64() {
        result.insert("tsMs".into(), json!(ts));
    }
    Value::Object(result)
}

fn matches_session(sessions: Option<&Value>, payload: &Value) -> bool {
    let Some(target) = sessions.and_then(|snapshot| snapshot["sessionId"].as_str()) else {
        return true;
    };
    target.is_empty() || target == "auto" || payload["sessionId"].as_str() == Some(target)
}

fn current_speech(source: &str, sessions: Option<&Value>, now_ms: u64) -> Option<Value> {
    let directory = std::env::temp_dir().join("pet-manager-bridge-speech");
    crate::agent_session_feed::bridge_changes::snapshots(
        crate::agent_session_feed::bridge_changes::Kind::Speech,&directory,source,now_ms)
        .into_iter().filter(|row|row.bytes<=MAX_BODY)
        .filter_map(|row| {
            let payload=&row.value;
            let ts = payload["tsMs"].as_u64()?;
            let expires = payload["expiresAtMs"]
                .as_u64()
                .unwrap_or(ts.saturating_add(STATUS_MAX_AGE_MS));
            (ts <= now_ms
                && now_ms - ts <= STATUS_MAX_AGE_MS
                && now_ms < expires
                && matches_session(sessions, &payload))
            .then_some((ts, row))
        })
        .max_by_key(|(ts, _)| *ts)
        .map(|(_, row)| status_payload(&row.value))
}

use link_monitor::known_board_for_peer;

pub(crate) fn usb_preempts_board(
    usb: &crate::usb_serial::UsbSerialManager,
    lan_board_id: Option<&str>,
) -> bool {
    let status = usb.status();
    if !status.connected {
        return false;
    }
    let usb_board = status.board_device_id.trim();
    let lan_board = lan_board_id.map(str::trim).filter(|id| !id.is_empty());
    match (usb_board.is_empty(), lan_board) {
        (true, _) | (_, None) => true,
        (false, Some(lan_id)) => usb_board == lan_id,
    }
}

pub(crate) fn link_preempts_board(
    usb: &crate::usb_serial::UsbSerialManager,
    lan_board_id: Option<&str>,
) -> bool {
    let status = usb.link_status();
    if !status.connected {
        return false;
    }
    let link_board = status.board_device_id.trim();
    let lan_board = lan_board_id.map(str::trim).filter(|id| !id.is_empty());
    match (link_board.is_empty(), lan_board) {
        (true, _) | (_, None) => true,
        (false, Some(lan_id)) => link_board == lan_id,
    }
}

pub(crate) fn require_no_usb(usb: &crate::usb_serial::UsbSerialManager) -> Result<(), String> {
    let peer_board = load_peer().and_then(|peer| known_board_for_peer(&peer));
    if usb_preempts_board(usb, peer_board.as_deref()) {
        return Err("USB 已连接，请使用 USB 控制当前设备。".into());
    }
    Ok(())
}

pub(crate) fn start(app: tauri::AppHandle, usb: crate::usb_serial::UsbSerialManager) {
    link_monitor::start(app.clone(), usb.clone());
    runtime_events::start(app.clone(), usb.clone());
    voice::start(app.clone(), usb.clone());
    std::thread::spawn(move || {
        let mut presses = press::Poller::default();
        let mut last_sent: Option<(SocketAddr, Value, Instant)> = None;
        let mut next_scan = Instant::now();
        let mut changes = crate::agent_session_feed::bridge_changes::Listener::default();
        let mut next_press = Instant::now();
        loop {
            changes.wait();
            let pairing = component_events::pairing_revision();
            let Some(peer) = load_peer() else {
                changes.no_target();
                presses.reset();
                bubble_pixels::reset();
                next_scan = Instant::now();
                last_sent = None;
                continue;
            };
            if usb_preempts_board(&usb, known_board_for_peer(&peer).as_deref()) {
                presses.reset();
                bubble_pixels::reset();
                last_sent = None;
                continue;
            }
            // Bursts of status changes must not increase hardware key polling.
            if Instant::now() >= next_press {
                next_press = Instant::now() + Duration::from_millis(800);
                presses.tick(&app, &usb, &peer, pairing);
                if !crate::agent_session_feed::renderer_present() {
                    background_sessions::check_selection(&usb, &peer, pairing);
                }
            }
            let Ok(_follow) = FOLLOW.try_lock() else {
                continue;
            };
            if usb_preempts_board(&usb, known_board_for_peer(&peer).as_deref()) {
                bubble_pixels::reset();
                last_sent = None;
                continue;
            }
            if usb.ble_status().connected {
                bubble_pixels::reset();
                last_sent = None;
                continue;
            }
            let source = crate::resolve_usb_inject_agent_id();
            if source.is_empty() { last_sent = None; continue; }
            let sessions = current_sessions(&source);
            // The press poller and discovery above keep their own deadlines.
            // A new card queue must never wait for the next Bridge update.
            let mut queue_signature = sessions.clone();
            if let Some(rows) = queue_signature.as_mut().and_then(|s| s["sessions"].as_array_mut()) {
                for row in rows {
                    if let Some(fields) = row.as_object_mut() { fields.remove("terminalRemainingMs"); }
                }
            }
            let changed = match last_sent.as_ref() {
                Some((addr, prior, _)) => *addr != peer.address || prior["source"] != source
                    || prior.get("sessions") != queue_signature.as_ref(),
                None => sessions.is_some(),
            };
            let scan_due = Instant::now() >= next_scan;
            if !changes.scan_due(scan_due || changed) { continue; }
            if scan_due { next_scan = Instant::now() + PROBE_INTERVAL; }
            let now_ms = crate::current_timestamp_ms();
            let exact_session = sessions.as_ref().and_then(|s| s["sessionId"].as_str())
                .is_some_and(|id| !id.is_empty() && id != "auto");
            let best = crate::pick_best_bridge_state(false, |candidate, key, payload| {
                candidate == source && crate::state_scope_matches(key, exact_session)
                    && matches_session(sessions.as_ref(), payload)
            });
            let mut body = Map::new();
            if let Some((_, status)) = best {
                body.insert("status".into(), status_payload(&status));
            }
            if let Some(speech) = current_speech(&source, sessions.as_ref(), now_ms) {
                body.insert("speech".into(), speech);
            }
            if let Some(sessions) = sessions {
                body.insert("sessions".into(), sessions);
            }
            if body.is_empty() {
                bubble_pixels::reset();
                last_sent = None;
                continue;
            }
            body.insert("source".into(), json!(source));
            let mut body = Value::Object(body);
            bubble_pixels::prepare(&peer, &usb, &mut body);
            let mut signature = body.clone();
            if let Some(rows) = signature
                .pointer_mut("/sessions/sessions")
                .and_then(Value::as_array_mut)
            {
                for row in rows {
                    row.as_object_mut()
                        .map(|row| row.remove("terminalRemainingMs"));
                }
            }
            if last_sent.as_ref().is_some_and(|(address, previous, at)| {
                *address == peer.address
                    && *previous == signature
                    && at.elapsed() < Duration::from_secs(4)
            }) {
                continue;
            }
            if let Ok(payload) = serde_json::to_vec(&body) {
                let success = exchange(&peer, SNAPSHOT, &payload).is_ok();
                if success {
                    bubble_pixels::sent(&peer, &body);
                    last_sent = Some((peer.address, signature, Instant::now()));
                }
            }
        }
    });
}

const LAN_COMPONENT_NET_MODE: u8 = 23;
const LAN_NET_VAULT_GET: u8 = 3;
const LAN_NET_VAULT_SET: u8 = 4;

fn open_vault_lan_session(
    expected_board_device_id: Option<&str>,
) -> Result<(Peer, String, u32), String> {
    let peer = read_peer()?.ok_or("未配对 Wi-Fi 设备")?;
    let status = query_component_status(&peer).map_err(|e| format!("读取 Wi-Fi 设备状态失败: {e}"))?;
    let target = status
        .component_target
        .as_ref()
        .ok_or("Wi-Fi 设备未就绪")?;
    if !status.control_trusted
        || !status.wifi_connected
        || status.boot_id.len() != 16
        || target.association == 0
    {
        return Err("Wi-Fi 控制会话未授权".into());
    }
    if let Some(board) = expected_board_device_id.filter(|b| !b.trim().is_empty()) {
        if status.board_device_id != board {
            return Err("Wi-Fi 设备标识不匹配".into());
        }
    }
    if target.capabilities["widgetWasmConfig"] != crate::wasm_config::ENGINE {
        return Err("当前设备固件暂不支持组件详情页配置同步".into());
    }
    Ok((peer, status.boot_id, target.association))
}

pub(crate) fn get_wasm_config_slots(
    expected_board_device_id: Option<&str>,
    widget_id: &str,
    slots: &[u8],
) -> Result<std::collections::BTreeMap<String, String>, String> {
    if !crate::component_extension::valid_id(widget_id) {
        return Err("组件 ID 无效".into());
    }
    let (peer, boot, assoc) = open_vault_lan_session(expected_board_device_id)?;
    let mut mask = 0u8;
    for &s in slots {
        if (s as usize) < crate::wasm_config::MAX_SLOTS {
            mask |= 1u8 << s;
        }
    }
    let mut body = Vec::with_capacity(21 + widget_id.len() + 2);
    body.extend_from_slice(boot.as_bytes());
    body.extend_from_slice(&assoc.to_be_bytes());
    body.push(LAN_NET_VAULT_GET);
    body.extend_from_slice(widget_id.as_bytes());
    body.push(0);
    body.push(mask);
    let reply_bytes = exchange_response_with_timeout(
        &peer,
        LAN_COMPONENT_NET_MODE,
        &body,
        Some(4608),
        Duration::from_secs(5),
    )
    .map_err(|e| format!("Wi-Fi 读取组件配置失败: {e}"))?;
    let reply: Value = serde_json::from_slice(&reply_bytes).map_err(|_| "设备返回格式无效")?;
    if reply["ok"] != true {
        return Err("Wi-Fi 读取组件配置失败".into());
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

pub(crate) fn set_wasm_config_slots(
    expected_board_device_id: Option<&str>,
    widget_id: &str,
    slots: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    if !crate::component_extension::valid_id(widget_id) {
        return Err("组件 ID 无效".into());
    }
    let entries = crate::wasm_config::validate_slot_map(slots)?;
    let (peer, boot, assoc) = open_vault_lan_session(expected_board_device_id)?;
    for (slot, val) in entries {
        let mut body = Vec::with_capacity(21 + widget_id.len() + 2 + val.len() + 1);
        body.extend_from_slice(boot.as_bytes());
        body.extend_from_slice(&assoc.to_be_bytes());
        body.push(LAN_NET_VAULT_SET);
        body.extend_from_slice(widget_id.as_bytes());
        body.push(0);
        body.push(slot);
        body.extend_from_slice(val.as_bytes());
        body.push(0);
        let reply_bytes = exchange_response_with_timeout(
            &peer,
            LAN_COMPONENT_NET_MODE,
            &body,
            Some(512),
            Duration::from_secs(5),
        )
        .map_err(|e| format!("Wi-Fi 写入组件配置失败: {e}"))?;
        let reply: Value =
            serde_json::from_slice(&reply_bytes).map_err(|_| "设备返回格式无效")?;
        if reply["ok"] != true {
            return Err("Wi-Fi 写入组件配置失败".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn wifi_activity_ignores_stale_pairings_and_out_of_order_duplicate_polls() {
        use std::time::{Duration, Instant};
        let mut activity = super::WifiActivity { last: None };
        let now = Instant::now();
        let at = |n| now + Duration::from_millis(n);
        assert_eq!(activity.change(1, 1, at(0), true), Some("ok"));
        assert_eq!(activity.change(1, 1, at(3), true), None);
        assert_eq!(activity.change(1, 1, at(2), false), None);
        assert_eq!(activity.change(1, 1, at(4), false), Some("error"));
        assert_eq!(activity.change(1, 1, at(5), false), None);
        assert_eq!(activity.change(1, 1, at(6), true), Some("ok"));
        assert_eq!(activity.change(1, 2, at(8), false), None);
        assert_eq!(activity.change(2, 2, at(7), true), Some("ok"));
        assert_eq!(activity.change(2, 2, at(9), true), None);
    }

    #[test]
    fn sleep_schedule_lan_uses_only_complete_panel_operation_15() {
        use super::{PanelArgs, LanPanelOperation, Repeat};
        let set: LanPanelOperation = serde_json::from_str(r#""setSleepSchedule""#).unwrap();
        assert_eq!(set as u8, 15);
        let args = || PanelArgs {
            enabled: Some(true), repeat: Some(Repeat::Daily),
            sleep_minute: Some(1380), wake_minute: Some(480), ..Default::default()
        };
        let plan = args().setting(set).unwrap().unwrap();
        let body = plan.payload();
        assert_eq!(body["repeat"], "daily");
        assert_eq!(body.as_object().unwrap().len(), 6);
        assert!(body.to_string().len() <= 256);
        assert!(PanelArgs { enabled: None, ..args() }.setting(set).is_err());
        assert!(PanelArgs { repeat: None, ..args() }.setting(set).is_err());
        assert!(PanelArgs { wake_minute: Some(1400), ..args() }.setting(set).is_err());
        assert!(PanelArgs { component_id: Some("clock".into()), ..args() }.setting(set).is_err());
        assert!(args().setting(LanPanelOperation::ReturnHome).is_err());
        assert!(PanelArgs::default().setting(LanPanelOperation::ReturnHome).unwrap().is_none());
    }

    #[test]
    fn sleep_schedule_lan_retries_only_bound_negative_receipts_twice() {
        let (board, boot) = ("p4-1234567890ab", "0123456789abcdef");
        let busy = json!({
            "boardDeviceId":board, "bootId":boot, "ok":false, "persisted":false,
            "code":"device_busy", "message":"device busy; sleep schedule was not changed"
        });
        assert_eq!(sleep_retry_delay(&busy, board, boot, 0), Ok(Duration::from_millis(250)));
        assert_eq!(sleep_retry_delay(&busy, board, boot, 1), Ok(Duration::from_millis(650)));
        assert!(sleep_retry_delay(&busy, board, boot, 2).unwrap_err().contains("忙"));
        let mut detailed = busy.clone();
        detailed["busyReason"] = json!("recording");
        assert!(sleep_retry_delay(&detailed, board, boot, 2).unwrap_err().contains("录音"));
        for key in ["boardDeviceId", "bootId", "code", "persisted", "ok"] {
            let mut incomplete = busy.clone();
            incomplete.as_object_mut().unwrap().remove(key);
            assert!(sleep_retry_delay(&incomplete, board, boot, 0).is_err());
        }
        for (key, value) in [
            ("boardDeviceId", json!("other")), ("bootId", json!("1123456789abcdef")),
            ("ok", json!(true)), ("persisted", json!(true)), ("persisted", json!("false")),
            ("code", json!("persist_failed")), ("busyReason", json!("transport")),
            ("busyReason", json!("identity")), ("busyReason", json!("reboot")),
        ] {
            let mut stale = busy.clone();
            stale[key] = value;
            assert!(sleep_retry_delay(&stale, board, boot, 0).is_err());
        }
    }

    #[test]
    fn sleep_schedule_lan_rechecks_original_peer_association_and_plan() {
        let peer = Peer { address: "192.0.2.1:29461".parse().unwrap(), key: Zeroizing::new([1; 16]) };
        let mut target = ComponentTarget {
            board_device_id: "p4-1234567890ab".into(), boot_id: "0123456789abcdef".into(), association: 7,
            capabilities: json!({"sleepScheduleValue":{
                "enabled":true, "repeat":"daily", "wakeMinute":540, "sleepMinute":1140
            }}),
        };
        let mut first = None;
        bind_sleep_origin(&mut first, &peer, &target).unwrap();
        bind_sleep_origin(&mut first, &peer, &target).unwrap();
        let mut changed = peer.clone();
        changed.key[0] ^= 1;
        assert!(bind_sleep_origin(&mut first, &changed, &target).is_err());
        target.association += 1;
        assert!(bind_sleep_origin(&mut first, &peer, &target).is_err());
        target.association -= 1;
        target.capabilities["sleepScheduleValue"]["enabled"] = json!(false);
        assert!(bind_sleep_origin(&mut first, &peer, &target).is_err());
        target.capabilities["sleepScheduleValue"] = Value::Null;
        assert!(bind_sleep_origin(&mut None, &peer, &target).is_err());
    }

    #[test]
    fn boot_target_lan_panel_operation_16_requires_an_explicit_component_id() {
        use super::{PanelArgs, LanPanelOperation};
        let set: LanPanelOperation = serde_json::from_str(r#""setBootTarget""#).unwrap();
        assert_eq!(set as u8, 16);
        assert!(PanelArgs::default().setting(set).is_err());
        for id in ["", "timer-v2"] {
            let mut args = PanelArgs { component_id: Some(id.into()), ..Default::default() };
            let body = args.setting(set).unwrap().unwrap().payload();
            assert_eq!(body, serde_json::json!({"componentId": id}));
            assert!(args.setting(LanPanelOperation::ReturnHome).is_err());
            args.enabled = Some(false);
            assert!(args.setting(set).is_err());
        }
        let bad = PanelArgs { component_id: Some("  ".into()), ..Default::default() };
        assert!(bad.setting(set).is_err());
    }

    #[test]
    fn wifi_status_is_readable_during_usb_control_then_allows_the_same_boot_again() {
        let board = "p4-010203040506";
        let boot = "0000000000000001";
        let mut wire = json!({
            "boardDeviceId":board, "bootId":boot, "firmware":"0.7.148-p4-r354-wifi6",
            "ops":true, "ptt":true, "wifiConnected":true, "controlTrusted":true,
            "clockSynchronized":false, "httpsSuccesses":0, "httpsFailures":0,
        });
        for flags in [255, 253, 7, 5] {
            wire["rtcKey"] = json!(flags);
            let status = decode_status(&serde_json::to_vec(&wire).unwrap()).unwrap();
            assert!(status.wifi_connected && status.control_trusted && status.wireless_voice_input);
            assert_eq!(serde_json::to_value(&status).unwrap()["rtcKey"], flags);
            let result = validate_font_target(&status, board, boot);
            if flags == 255 || flags == 7 {
                assert_eq!(status.require_wireless_control().unwrap_err(), USB_CONTROL_BUSY);
                assert_eq!(serde_json::to_value(result.unwrap_err()).unwrap()["code"], "usb_busy");
            } else {
                status.require_wireless_control().unwrap();
                result.unwrap();
            }
            assert!(matches!(validate_font_target(&status, board, "0000000000000002"),
                Err(FontCheckError::ManualRetry { .. })));
        }
    }

    #[test]
    fn unconfirmed_wifi_font_status_never_counts_as_a_missing_font_or_replays_a_write() {
        let decode = |bytes: &[u8]| font_reply(bytes, "r", "board", "boot", true);
        assert!(decode(&[0]).is_err());
        for bad in [
            json!({"requestId":"r","boardDeviceId":"board","ok":true}),
            json!({"requestId":"other","boardDeviceId":"board","ok":true,"loaded":false}),
            json!({"requestId":"r","boardDeviceId":"other","ok":true,"loaded":false}),
            json!({"requestId":"r","boardDeviceId":"board","bootId":"old","ok":true,"loaded":false}),
            json!({"requestId":"r","boardDeviceId":"board","ok":false,"loaded":false}),
        ] {
            assert!(decode(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
        for loaded in [true, false] {
            let valid = json!({"requestId":"r","boardDeviceId":"board","ok":true,"loaded":loaded});
            assert_eq!(decode(&serde_json::to_vec(&valid).unwrap()).unwrap()["loaded"], loaded);
        }
        let code = |attempted| serde_json::to_value(font_failure(attempted, "lost ack".into())).unwrap();
        assert_eq!(code(false)["code"], "font_probe_unavailable");
        assert_eq!(code(true)["code"], "manual_retry");
    }

    #[test]
    fn follow_switch_uses_only_the_target_session_for_both_transports() {
        let source = json!({"agentId":"workbuddy","sessionId":"auto","displayEnabled":true,
            "activeSessionIds":["s"], "sessions":[{"id":"s","title":"音频连接","content":"北京攻略","state":"working"}]});
        assert!(initial_follow_sessions("codex", Some(&source)).is_err());
        let sessions = initial_follow_sessions("workbuddy", Some(&source)).unwrap();
        let first = initial_follow_status("workbuddy", sessions.as_ref());
        assert_eq!(first["source"], "workbuddy");
        assert_eq!(first["state"], "working");
        assert_eq!(first["displayTitle"], "音频连接");
        assert_eq!(first["displayContent"], "北京攻略");
        let mut hidden = sessions.unwrap();
        hidden["displayEnabled"] = false.into();
        assert_eq!(initial_follow_status("workbuddy", Some(&hidden))["state"], "idle");
    }

    #[test]
    fn panel_receipt_rejects_other_boards_reboots_and_invalid_boot_fields() {
        use super::panel_receipt_matches;
        use serde_json::json;
        let board = "p4-a";
        let boot = "100000000000000a";
        assert!(panel_receipt_matches(&json!({"boardDeviceId":board}), board, boot));
        assert!(panel_receipt_matches(&json!({"boardDeviceId":board,"bootId":boot}), board, boot));
        for receipt in [json!({"boardDeviceId":"p4-b"}),json!({"boardDeviceId":board,"bootId":"old"}),json!({"boardDeviceId":board,"bootId":null})] {
            assert!(!panel_receipt_matches(&receipt, board, boot));
        }
    }

    use super::*;

    fn hex(data: &[u8]) -> String {
        data.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn volume_wire_is_bounded_and_distinguishes_acceptance_from_readback() {
        let id = [42; 16];
        let body = volume_request_body(id, "0123456789abcdef", 100).unwrap();
        assert_eq!(&body[..16], b"0123456789abcdef");
        assert_eq!(&body[16..32], &id);
        assert_eq!(body[32], 100);
        assert!(volume_request_body(id, " 1020304", 0).is_err());
        assert!(volume_request_body(id, "0123456789abcdef", 101).is_err());
        assert_eq!(volume_result(&[2]).unwrap(), LanVolumeResult::Pending);
        assert_eq!(volume_result(&[3]).unwrap(), LanVolumeResult::Applying);
        assert_eq!(volume_result(&[5]).unwrap(), LanVolumeResult::Applied);
        assert_eq!(volume_result(&[7]).unwrap(), LanVolumeResult::Cancelled);
        assert!(volume_result(&[1]).is_err());
        assert!(volume_result(&[5, 0]).is_err());
    }

    #[test]
    fn confirmation_exchange_keeps_existing_credentials_on_early_disconnect() {
        use std::net::TcpListener;
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();let address=listener.local_addr().unwrap();
        let thread=std::thread::spawn(move||{let mut stream=confirmation_tests::accept(&listener);let mut nonce=[0;16];stream.read_exact(&mut nonce).unwrap();stream.write_all(&[1;16]).unwrap();let mut header=[0;3];stream.read_exact(&mut header).unwrap();assert_eq!(header,[5,1,128]);let mut public=[0;384];stream.read_exact(&mut public).unwrap();});
        assert!(pair_exchange(address,b"Hachimodock-auto-v1",true).is_err());thread.join().unwrap();
        // pair_exchange cannot persist anything: only a successful proof and
        // authenticated read-only probe return a Peer to save_peer.
    }
    #[test]
    fn p4lan1_known_answer_and_replay_rejection() {
        let master: [u8; 16] = std::array::from_fn(|i| i as u8);
        let client = [0x11; 16];
        let server = [0x22; 16];
        let key = session_key(&master, &client, &server);
        let mut request = br#"{"source":"codex","status":{"state":"working"}}"#.to_vec();
        let header = [SNAPSHOT, 0, request.len() as u8];
        key.seal_in_place_append_tag(nonce(0), aead::Aad::from(header), &mut request)
            .unwrap();
        assert_eq!(hex(&request),
            "8f0b825356e46c298ad8cd7b32907b4aa579e20a8766656267384a9456fd406cb018f72e2b236de9cee0136df12f1b1774745801a2fd222f17ce07898c1d07");
        let mut ack = Vec::new();
        key.seal_in_place_append_tag(nonce(1), aead::Aad::from(header), &mut ack)
            .unwrap();
        assert_eq!(hex(&ack), "c1638d062f619d9be75f4aa4f657c48e");
        assert!(session_key(&master, &client, &[0x33; 16])
            .open_in_place(nonce(0), aead::Aad::from(header), &mut request.clone())
            .is_err());
        assert!(session_key(&master, &[0x33; 16], &server)
            .open_in_place(nonce(0), aead::Aad::from(header), &mut request.clone())
            .is_err());
        assert!(key
            .open_in_place(nonce(0), aead::Aad::from(header), &mut ack.clone())
            .is_err());
        let mut wrong_header = header;
        wrong_header[0] = PAIR_PIN;
        assert!(key
            .open_in_place(nonce(1), aead::Aad::from(wrong_header), &mut ack.clone())
            .is_err());
        assert!(key
            .open_in_place(nonce(1), aead::Aad::from(header), &mut ack)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn local_pairing_code_is_exact_and_rejects_invalid_destinations() {
        let code = "0001 0203 0405 0607\n0809 0a0b 0c0d 0e0f";
        let peer = parse_peer("192.168.1.12", code).unwrap();
        assert_eq!(peer.address, ([192, 168, 1, 12], PORT).into());
        assert_eq!(hex(peer.key.as_ref()), "000102030405060708090a0b0c0d0e0f");
        for address in [
            "localhost",
            "127.0.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
        ] {
            assert!(parse_peer(address, code).is_err());
        }
        assert!(parse_peer("192.168.1.12", "123456").is_err());
    }

    #[test]
    fn session_wire_preserves_revision_and_caps_presentation() {
        let row = json!({
            "id": "task-id",
            "title": "名".repeat(90),
            "content": "\\\"".repeat(240),
            "cwd": "/private/worktree",
            "state": "done",
            "transitionRevision": 892381u64,
            "terminalRemainingMs": 90000,
        });
        let input = json!({
            "agentId": "claude-code", "sessionId": "task-id", "sessions": vec![row; 8],
            "displayEnabled": true, "activeSessionIds": [],
        });
        let payload = session_payload(&input, "codex").unwrap();
        assert_eq!(payload["agentId"], "codex");
        assert_eq!(payload["sessions"][0]["transitionRevision"], 892381);
        assert_eq!(payload["sessions"][0]["terminalRemainingMs"], 60000);
        assert_eq!(payload["sessions"][0]["title"].as_str().unwrap().len(), 189);
        assert!(payload["sessions"][0].get("cwd").is_none());
        assert!(matches_session(
            Some(&payload),
            &json!({"sessionId": "task-id"})
        ));
        assert!(!matches_session(
            Some(&payload),
            &json!({"sessionId": "other"})
        ));
        assert!(serde_json::to_vec(&payload).unwrap().len() < MAX_BODY);
    }
}
