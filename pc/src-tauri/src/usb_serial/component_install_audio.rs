//! Installation and real audio producers share a board-scoped reservation.
//! The owners mutex is never held over I/O. A queued worker keeps its token until it has
//! actually retired, even if a newer operation has cancelled it.
use super::{media_arbitration, UsbConnectionStatus, UsbSerialManager};
use serde_json::{json, Value};
use std::sync::{atomic::Ordering, Arc, Mutex};

const LEGACY: &str =
    "设备未提供完整的音频占用信息，尚未开始同步。请升级到 R375 或更新版本的固件后重新检查。";
const UNKNOWN: &str = "无法确认设备音频资源是否已释放，尚未开始同步。请稍后重新检查。";
const CHANGED: &str = "设备连接已变化，请重新确认同步目标。";

fn verdict(reason: &str, message: &str, source: Option<&str>, owner: Option<&str>) -> Value {
    json!({"blocked": !matches!(reason, "ready" | "notice"), "reason":reason,
        "message":message,"source":source,"owner":owner})
}
pub(crate) fn unavailable(message: &str) -> Value {
    verdict("unknown", message, None, None)
}
fn unknown() -> Value {
    unavailable(UNKNOWN)
}
fn capture() -> Value {
    verdict("voice", "设备正在录音，请结束录音后重新检查。", None, None)
}
fn conversation() -> Value {
    verdict(
        "conversation",
        "设备正在实时对话，请结束对话后重新检查。",
        None,
        None,
    )
}
pub(crate) fn occupied() -> Value {
    verdict(
        "occupied",
        "设备音频资源尚未释放，请稍后重新检查。",
        None,
        None,
    )
}
pub(crate) fn blocked_receipt(audio: Value) -> Value {
    json!({"ok":false,"errors":[audio["message"]],"syncAudio":audio,"transferredBytes":0})
}

#[derive(PartialEq, Eq)]
enum Phase {
    Installing,
    Preparing,
    Streaming,
    Conversation,
}

struct Entry {
    board: String,
    boot: String,
    connection: String,
    source: String,
    operation: u64,
    phase: Phase,
    key: Arc<()>,
}
static OWNERS: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

#[must_use]
pub(crate) struct MediaPermit(Arc<()>);
impl MediaPermit {
    pub(crate) fn started(&self) {
        if let Ok(mut entries) = OWNERS.lock() {
            if let Some(e) = entries.iter_mut().find(|e| Arc::ptr_eq(&e.key, &self.0)) {
                if e.phase == Phase::Preparing {
                    e.phase = Phase::Streaming;
                }
            }
        }
    }
}
impl Drop for MediaPermit {
    fn drop(&mut self) {
        if let Ok(mut entries) = OWNERS.lock() {
            entries.retain(|e| !Arc::ptr_eq(&e.key, &self.0));
        }
    }
}

fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:".contains(&b))
}
pub(crate) fn acquire_media(
    board: &str,
    connection: &str,
    boot: &str,
    source: &str,
    operation: u64,
) -> Result<MediaPermit, String> {
    if board.is_empty()
        || boot.is_empty()
        || connection.is_empty()
        || operation == 0
        || !identifier(source)
    {
        return Err("设备媒体任务身份未确认".into());
    }
    register(board, connection, boot, source, operation, Phase::Preparing)
}

pub(crate) fn acquire_conversation(board: &str) -> Result<MediaPermit, String> {
    register(board, "", "", "", 0, Phase::Conversation)
}

fn register(
    board: &str,
    connection: &str,
    boot: &str,
    source: &str,
    operation: u64,
    phase: Phase,
) -> Result<MediaPermit, String> {
    let mut all = OWNERS.lock().map_err(|_| UNKNOWN)?;
    if all
        .iter()
        .any(|e| e.board == board && e.phase == Phase::Installing)
    {
        return Err("当前设备正在安装组件，请稍后再启动音频。".into());
    }
    Ok(insert(
        &mut all, board, connection, boot, source, operation, phase,
    ))
}
fn insert(
    all: &mut Vec<Entry>,
    board: &str,
    connection: &str,
    boot: &str,
    source: &str,
    operation: u64,
    phase: Phase,
) -> MediaPermit {
    let key = Arc::new(());
    all.push(Entry {
        board: board.into(),
        boot: boot.into(),
        connection: connection.into(),
        source: source.into(),
        operation,
        phase,
        key: key.clone(),
    });
    MediaPermit(key)
}

fn active_voice(board: &str) -> Option<Value> {
    let rtc = crate::realtime_chat::status();
    if rtc.active && rtc.board_device_id == board {
        return Some(conversation());
    }
    let Ok(voice) = crate::active_device_voice_context().lock() else {
        return Some(unknown());
    };
    voice
        .as_ref()
        .filter(|v| {
            v.board_device_id == board
                && !v.cancelled.load(Ordering::Acquire)
                && !v.final_requested.load(Ordering::Acquire)
        })
        .map(|_| capture())
}

fn existing(entries: &[Entry], board: &str, boot: &str, connection: Option<&str>) -> Option<Value> {
    let owner = entries
        .iter()
        .filter(|e| e.board == board)
        .min_by_key(|e| match e.phase {
            Phase::Conversation => 0,
            Phase::Installing => 1,
            Phase::Streaming => 2,
            Phase::Preparing => 3,
        })?;
    if owner.phase == Phase::Conversation {
        return Some(conversation());
    }
    if owner.phase == Phase::Installing {
        return Some(unavailable("正在同步组件，请等待当前任务完成。"));
    }
    if owner.boot != boot || connection.is_some_and(|id| owner.connection != id) {
        return Some(unavailable(
            "上一次连接的音频任务尚未退出，请稍后重新检查。",
        ));
    }
    let mut result = if owner.phase == Phase::Preparing {
        verdict(
            "preparing",
            "电脑正在为设备准备音频，请等任务结束后重新检查。",
            Some(&owner.source),
            Some("pc"),
        )
    } else {
        verdict(
            "occupied",
            "电脑的音频任务尚未释放设备，请稍后重新检查。",
            Some(&owner.source),
            Some("pc"),
        )
    };
    result["operation"] = json!(owner.operation);
    Some(result)
}

/// Acquisition and the absence check are one operation. Never take the
/// voice/session locks under OWNERS. Check once more after the device reply.
pub(crate) fn reserve(
    board: &str,
    boot: &str,
    connection: Option<&str>,
) -> Result<MediaPermit, Value> {
    if board.is_empty() || boot.is_empty() {
        return Err(unavailable(LEGACY));
    }
    if let Some(reason) = active_voice(board) {
        return Err(reason);
    }
    let mut all = OWNERS.lock().map_err(|_| unknown())?;
    if let Some(reason) = existing(&all, board, boot, connection) {
        return Err(reason);
    }
    Ok(insert(
        &mut all,
        board,
        connection.unwrap_or(""),
        boot,
        "",
        0,
        Phase::Installing,
    ))
}

fn valid_instance(value: &str) -> bool {
    value.len() == 17
        && value.as_bytes()[8] == b'-'
        && value
            .bytes()
            .enumerate()
            .all(|(i, c)| i == 8 || c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

/// Presentation fields never prove a lease. Validate a fresh, typed R375
/// snapshot, including explicit nulls. Missing data cannot authorize writes.
pub(crate) fn classify(media: &Value, boot: &str, playback: Option<bool>) -> Value {
    let Some(kind) = media["audioResourceState"].as_str() else {
        return unavailable(LEGACY);
    };
    let (Some(state), Some(source), Some(session), Some(active), Some(buffer), Some(preparing)) = (
        media["state"].as_str(),
        media["resourceSource"].as_str(),
        media["resourceSessionId"].as_str(),
        media["audioActive"].as_bool(),
        media["bufferedMs"].as_u64(),
        media.get("preparingOwner"),
    ) else {
        return unknown();
    };
    if media["ok"] != true
        || boot.is_empty()
        || media["bootId"] != boot
        || state.is_empty()
        || media["displayState"] != state
        || !media["sessionId"].is_string()
        || (!source.is_empty() && !identifier(source))
        || (!session.is_empty() && !identifier(session))
        || (kind != "preparing" && !preparing.is_null())
    {
        return unknown();
    }
    match kind {
        "capture" if active => capture(),
        "conversation" if active => conversation(),
        "preparing"
            if !active
                && !source.is_empty()
                && session.is_empty()
                && preparing["source"] == source
                && preparing["bootId"] == boot
                && preparing["generation"]
                    .as_u64()
                    .is_some_and(|v| (1..=u32::MAX as u64).contains(&v))
                && preparing["instance"].as_str().is_some_and(valid_instance) =>
        {
            verdict(
                "preparing",
                "设备正在准备音频，请等待准备结束后重新检查。",
                Some(source),
                Some("device"),
            )
        }
        "music" if active && !source.is_empty() && !session.is_empty() => {
            if state == "playing" {
                verdict(
                    "playback",
                    "设备正在播放音频，请结束播放后重新检查。",
                    Some(source),
                    Some("device"),
                )
            } else {
                verdict(
                    "occupied",
                    "设备的媒体会话尚未释放音频资源，请结束会话后重新检查。",
                    Some(source),
                    Some("device"),
                )
            }
        }
        "playback" if active => verdict(
            "playback",
            "设备正在播放音频，请结束播放后重新检查。",
            None,
            Some("device"),
        ),
        "idle" if !active && session.is_empty() && source.is_empty() && playback != Some(true) => {
            if buffer != 0 {
                return unknown();
            }
            if matches!(state, "idle" | "stopped") {
                verdict("ready", "音频空闲", None, None)
            } else {
                verdict("notice", "仅有媒体界面状态，音频资源已释放。", None, None)
            }
        }
        "unknown" if buffer > 0 && !active => verdict(
            "buffered",
            "设备音频缓存尚未排空，请稍后重新检查。",
            None,
            None,
        ),
        _ => unknown(),
    }
}

pub(crate) fn wireless_check(board: &str, boot: &str, media: &Value) -> Value {
    active_voice(board).unwrap_or_else(|| classify(media, boot, None))
}

impl UsbSerialManager {
    /// Read-only R375+ resource proof for RTC teardown. The installation
    /// preflight also considers desktop reservations, including this caller,
    /// so here only inspect the board's fresh request-bound observation.
    pub(crate) fn realtime_audio_idle(&self, board: &str, boot: &str, generation: u64) -> bool {
        let current = || {
            let status = self.status();
            status.connected && status.runtime == "esp-p4" && status.board_device_id == board
                && status.boot_id == boot && status.connection_id.parse::<u64>() == Ok(generation)
        };
        if !current() { return false; }
        let Ok(diag) = self.send_device_payload_and_wait_until(
            board, Some(generation), "diagnostics/query", "diagnostics/status",
            json!({"audioOnly":true}),
            Some(std::time::Instant::now() + std::time::Duration::from_millis(1200)),
        ) else { return false; };
        current() && diag["ok"] == true && diag["boardDeviceId"] == board
            && diag["bootId"] == boot && diag["runtime"]["audioPlaybackActive"] == false
            && classify(&diag["runtime"]["audioResources"], boot, Some(false))["blocked"] == false
    }

    fn capture_now(&self, generation: u64) -> Result<bool, String> {
        if crate::ble_transport::is_ble_generation(generation) {
            return Ok(false);
        }
        let link = self.connection.lock().map_err(|_| CHANGED)?;
        let connected = link
            .as_ref()
            .filter(|c| c.connection_id == generation)
            .ok_or(CHANGED)?;
        Ok(connected.capture_active.load(Ordering::Acquire))
    }

    fn audio_probe(&self, expected: &UsbConnectionStatus, preview: bool) -> Result<Value, String> {
        let board = &expected.board_device_id;
        let boot = &expected.boot_id;
        let current = || {
            let (s, g) = self.connected_link_snapshot(board)?;
            if !s.connected
                || s.connection_id != expected.connection_id
                || s.boot_id != *boot
                || s.transport != expected.transport
            {
                return Err(CHANGED.to_owned());
            }
            Ok(g)
        };
        let generation = current()?;
        let busy = || -> Result<Option<Value>, String> {
            if self.capture_now(generation)? {
                return Ok(Some(capture()));
            }
            if let Some(v) = active_voice(board) {
                return Ok(Some(v));
            }
            if preview {
                let owners = OWNERS.lock().map_err(|_| UNKNOWN)?;
                return Ok(existing(
                    &owners,
                    board,
                    boot,
                    Some(&expected.connection_id),
                ));
            }
            Ok(None)
        };
        if let Some(reason) = busy()? {
            return Ok(reason);
        }
        if boot.is_empty() {
            return Ok(unavailable(LEGACY));
        }
        let diag = self.send_device_payload_and_wait_scoped(
            board,
            Some(generation),
            "diagnostics/query",
            "diagnostics/status",
            json!({"audioOnly":true}),
        )?;
        current()?;
        let Some(playback) = diag["runtime"]["audioPlaybackActive"].as_bool() else {
            return Ok(unavailable(LEGACY));
        };
        let media = if diag["runtime"].get("audioResources").is_some() {
            // One compact snapshot across USB/BLE. Never fall back from an
            // inconsistent owner proof to a different, later observation.
            if diag["ok"] != true
                || diag["boardDeviceId"] != board.as_str()
                || diag["bootId"] != boot.as_str()
            {
                return Ok(unknown());
            }
            diag["runtime"]["audioResources"].clone()
        } else if expected.transport == "ble" {
            return Ok(unavailable(LEGACY));
        } else if expected.capabilities["widgetMedia"] == "p4-media-v1" {
            // The install transaction already owns asset_transfer_guard, so
            // don't use media_request here (it would reacquire the same lock).
            self.send_device_payload_and_wait_scoped(
                board,
                Some(generation),
                "media/query",
                "media/status",
                json!({}),
            )?
        } else {
            return Ok(unavailable(LEGACY));
        };
        current()?;
        if let Some(reason) = busy()? {
            return Ok(reason);
        }
        Ok(classify(&media, boot, Some(playback)))
    }

    /// Read-only UX hint. Never leave a reservation on behalf of a webview.
    pub(crate) fn component_sync_audio_status(&self, board: &str) -> Result<Value, String> {
        let (expected, generation) = self.connected_link_snapshot(board)?;
        if self.capture_now(generation)? {
            return Ok(capture());
        }
        if let Some(reason) = active_voice(board) {
            return Ok(reason);
        }
        {
            let owners = OWNERS.lock().map_err(|_| UNKNOWN)?;
            if let Some(v) = existing(
                &owners,
                board,
                &expected.boot_id,
                Some(&expected.connection_id),
            ) {
                return Ok(v);
            }
        }
        let Ok(_guard) =
            media_arbitration::acquire(&self.asset_transfer_guard, media_arbitration::WAIT_BUDGET)
        else {
            return Ok(unavailable("设备传输忙，请稍后重新检查。"));
        };
        self.audio_probe(&expected, true)
    }
    fn admit_install(&self, expected: &UsbConnectionStatus) -> Result<MediaPermit, Value> {
        let gate = reserve(
            &expected.board_device_id,
            &expected.boot_id,
            Some(&expected.connection_id),
        )?;
        let audio = self.audio_probe(expected, false).map_err(|_| unknown())?;
        if audio["blocked"] != false {
            return Err(audio);
        }
        Ok(gate)
    }
}

pub(crate) const BEGIN_BUSY: &str = "设备开始安装前音频资源被占用，请稍后重新检查。";

/// Lives on the blocking worker (not on its cancellable async caller). The
/// same USB/BT bulk lock covers both observations and every transfer frame.
pub(crate) struct DirectInstall<'a> {
    manager: &'a UsbSerialManager,
    expected: &'a UsbConnectionStatus,
    _guard: std::sync::MutexGuard<'a, ()>,
    _permit: MediaPermit,
}
impl UsbSerialManager {
    pub(crate) fn begin_component_install<'a>(
        &'a self,
        expected: &'a UsbConnectionStatus,
    ) -> Result<DirectInstall<'a>, Value> {
        let guard =
            media_arbitration::acquire(&self.asset_transfer_guard, media_arbitration::WAIT_BUDGET)
                .map_err(|_| unavailable("设备传输忙，请稍后重新检查。"))?;
        let permit = self.admit_install(expected)?;
        Ok(DirectInstall {
            manager: self,
            expected,
            _guard: guard,
            _permit: permit,
        })
    }
}
impl DirectInstall<'_> {
    pub(crate) fn directory(
        &self,
        id: &str,
        dir: &std::path::Path,
        overrides: &std::collections::HashMap<String, String>,
        title: Option<&super::ComponentCenterTitle>,
        progress: impl Fn(u32, u32, u64),
    ) -> Result<(u32, u64), String> {
        self.manager.install_widget_clawpkg_locked(
            &self.expected.board_device_id,
            id,
            dir,
            overrides,
            progress,
            false,
            title,
            Some(&self.expected.connection_id),
            Some(&self.expected.boot_id),
        )
    }
    pub(crate) fn dashboard(&self, write: &str, switch: &str) -> Result<(), String> {
        self.manager.install_static_widget_locked(
            &self.expected.board_device_id,
            &self.expected.connection_id,
            Some(&self.expected.boot_id),
            write,
            switch,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const BOOT: &str = "12345678abcdef01";
    fn notice() -> Value {
        json!({"ok":true,"state":"buffering","displayState":"buffering","sessionId":"",
            "playedBytes":0,"bufferedMs":0,"bootId":BOOT,"audioResourceState":"idle",
            "audioActive":false,"resourceSessionId":"","resourceSource":"","preparingOwner":null})
    }

    #[test]
    fn only_a_complete_resource_observation_can_clear_a_notice() {
        let m = notice();
        let allowed = classify(&m, BOOT, Some(false));
        assert_eq!(allowed["reason"], "notice");
        assert_eq!(allowed["blocked"], false);
        for key in [
            "ok",
            "state",
            "displayState",
            "sessionId",
            "bufferedMs",
            "bootId",
            "audioResourceState",
            "audioActive",
            "resourceSessionId",
            "resourceSource",
            "preparingOwner",
        ] {
            let mut v = m.clone();
            v.as_object_mut().unwrap().remove(key);
            assert_eq!(
                classify(&v, BOOT, None)["reason"],
                "unknown",
                "missing {key}"
            );
        }
        for (key, value) in [
            ("bufferedMs", json!(10)),
            ("audioActive", json!(true)),
            ("resourceSessionId", json!("active")),
            ("resourceSource", json!("pc.radio")),
            ("preparingOwner", json!({})),
            ("displayState", json!("playing")),
        ] {
            let mut v = m.clone();
            v[key] = value;
            assert_eq!(
                classify(&v, BOOT, Some(false))["blocked"],
                true,
                "contradiction {key}"
            );
        }
        assert_eq!(classify(&m, BOOT, Some(true))["reason"], "unknown");
        assert_eq!(classify(&m, "other-boot", None)["reason"], "unknown");
        for state in ["idle", "buffering", "paused", "ended"] {
            let legacy = json!({"ok":true,"state":state,"sessionId":"","bufferedMs":0});
            let v = classify(&legacy, BOOT, Some(false));
            assert_eq!(v["reason"], "unknown");
            assert!(v["message"].as_str().unwrap().contains("R375"));
            assert!(!v["message"].as_str().unwrap().contains("播放"));
        }
    }
    #[test]
    fn true_device_preparation_does_not_need_a_stream_session() {
        let mut v = notice();
        v["audioResourceState"] = json!("preparing");
        v["resourceSource"] = json!("wifi.audio");
        v["preparingOwner"] = json!({"bootId":BOOT,"source":"wifi.audio","instance":"ab120000-10000000","generation":2});
        assert_eq!(
            wireless_check("install-audio-test-a", BOOT, &v)["reason"],
            "preparing"
        );
        for (key, value) in [
            ("source", json!("other")),
            ("generation", json!(0)),
            ("bootId", json!("stale")),
            ("instance", json!("missing")),
        ] {
            let mut invalid = v.clone();
            invalid["preparingOwner"][key] = value;
            assert_eq!(classify(&invalid, BOOT, None)["reason"], "unknown");
        }
    }
    #[test]
    fn pending_producer_and_install_cannot_both_win_even_between_probe_and_write() {
        let board = "install-audio-test-b";
        let first = acquire_media(board, "3", BOOT, "pc.demo", 1).unwrap();
        let second = acquire_media(board, "3", BOOT, "pc.demo", 2).unwrap();
        drop(first);
        let busy = reserve(board, BOOT, Some("3")).err().unwrap();
        assert_eq!(busy["reason"], "preparing");
        assert_eq!(busy["operation"], 2);
        assert_eq!(busy["source"], "pc.demo");
        assert_eq!(
            reserve(board, BOOT, Some("4")).err().unwrap()["reason"],
            "unknown"
        );
        second.started();
        assert_eq!(
            reserve(board, BOOT, None).err().unwrap()["reason"],
            "occupied"
        );
        drop(second);
        let write = reserve(board, BOOT, Some("3")).unwrap();
        assert_eq!(classify(&notice(), BOOT, Some(false))["blocked"], false);
        assert!(
            std::thread::spawn(move || acquire_media(board, "3", BOOT, "pc.demo", 3).is_err())
                .join()
                .unwrap()
        );
        assert!(acquire_conversation(board).is_err());
        assert!(reserve(board, BOOT, None).is_err());
        assert!(acquire_media("another-board", "9", BOOT, "app.demo", 1).is_ok());
        drop(write);
        let conversation = acquire_conversation(board).unwrap();
        assert_eq!(
            reserve(board, BOOT, None).err().unwrap()["reason"],
            "conversation"
        );
        drop(conversation);
        assert!(reserve(board, BOOT, None).is_ok());
    }
}
