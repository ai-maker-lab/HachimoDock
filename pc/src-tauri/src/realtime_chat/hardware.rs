//! Hardware actions are admitted by Rust. Webviews only display their results.
use super::{native_persona, RealtimeChatStartInput};
use crate::{lan_agent::widget_data::Route, usb_serial::UsbSerialManager};
use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const CHANGED: &str = "设备连接已变更，请重新发起实时对话。";
const UNKNOWN: &str = "未能确认设备当前形象，请等待同步完成后重试。";
const UNMAPPED: &str = "本机画廊未找到设备当前形象，请先在画廊同步形象。";
pub(super) const EXPIRED: &str = "实时对话准备超时，请重新长按。";
const BUSY: &str = "设备正在同步，请稍后重新长按。";
const KEY_BUDGET: Duration = Duration::from_secs(5);
const RETRY_BUDGET: Duration = Duration::from_millis(650);

// Only fixed stage names cross this boundary. No device IDs, input payload,
// conversation titles or provider errors belong in the key trace.
pub(super) fn key_log(stage: &'static str) {
    crate::realtime_chat_log::record("", "rtc_usb_key", json!({"stage":stage}));
}

// Only contention before a command or a verified busy observation is safe
// to retry. An unknown ACK, stale identity or malformed response is final.
fn busy_delay(error: &str, retry: usize, elapsed: Duration) -> Result<Duration, &'static str> {
    match error {
        "appearance_recovery_busy" => key_log("appearance_lock_busy"),
        "appearance_recovery_waiting_quiescence" => key_log("appearance_device_busy"),
        _ => {
            key_log(match error {
                "appearance_recovery_query_unknown_no_replay" => "appearance_ack_unknown",
                "appearance_recovery_not_quiescent_or_unproven" => "appearance_unproven",
                "appearance_recovery_requires_firmware_update" => "appearance_unsupported",
                "appearance_recovery_connection_changed" => "appearance_connection_changed",
                "appearance_recovery_cancelled" => "appearance_cancelled",
                _ => "appearance_read_failed",
            });
            return Err(UNKNOWN);
        }
    }
    let delay = Duration::from_millis(*[30, 70, 130, 200].get(retry).ok_or(BUSY)?);
    (elapsed.saturating_add(delay) <= RETRY_BUDGET)
        .then_some(delay)
        .ok_or(BUSY)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct UsbOrigin {
    board: String,
    connection: String,
    boot: String,
}
impl UsbOrigin {
    pub(super) fn current(&self, s: &crate::usb_serial::UsbConnectionStatus) -> bool {
        s.connected
            && s.runtime == "esp-p4"
            && s.board_device_id == self.board
            && s.boot_id == self.boot
            && s.connection_id == self.connection
    }
    pub(super) fn new(s: &crate::usb_serial::UsbConnectionStatus) -> Self {
        Self {
            board: s.board_device_id.clone(),
            connection: s.connection_id.clone(),
            boot: s.boot_id.clone(),
        }
    }
}

#[derive(Default)]
struct UsbKeys {
    last: Option<(UsbOrigin, u32)>,
    starting: Option<(UsbOrigin, u32)>,
}
impl UsbKeys {
    fn admit(&mut self, origin: &UsbOrigin, seq: u32, start: bool) -> bool {
        if let Some((prior, n)) = &self.last {
            if prior == origin && (seq == *n || seq.wrapping_sub(*n) > i32::MAX as u32) {
                return false;
            }
        }
        self.last = Some((origin.clone(), seq));
        if start {
            if self.starting.as_ref().is_some_and(|(owner, _)| owner == origin) {
                self.starting = None;
                return false;
            }
            self.starting = Some((origin.clone(), seq));
        }
        true
    }
}
static KEYS: Mutex<UsbKeys> = Mutex::new(UsbKeys {
    last: None,
    starting: None,
});
struct Permit(UsbOrigin, u32);

pub(super) fn pending(origin: &UsbOrigin, sequence: u32) -> bool {
    KEYS.lock().is_ok_and(|keys| keys.starting.as_ref()
        .is_some_and(|(owner, seq)| owner == origin && *seq == sequence))
}
impl Drop for Permit {
    fn drop(&mut self) {
        if let Ok(mut keys) = KEYS.lock() {
            if keys.starting.as_ref().is_some_and(|(owner, seq)| owner == &self.0 && *seq == self.1) {
                keys.starting = None;
            }
        }
    }
}

pub(super) fn admit_key(origin: &UsbOrigin, payload: &Value, start: bool) -> Option<u32> {
    let Some(seq) = payload["seq"].as_u64().and_then(|n| u32::try_from(n).ok()) else {
        key_log("rejected_sequence");
        return None;
    };
    let Ok(mut keys) = KEYS.lock() else {
        key_log("rejected_key_state");
        return None;
    };
    let pending = start && keys.starting.as_ref().is_some_and(|(owner, _)| owner == origin);
    let admitted = keys.admit(origin, seq, start);
    let cancelled = pending && keys.starting.is_none();
    drop(keys);
    key_log(match (admitted, start, cancelled) {
        (true, true, _) => "admitted_start",
        (true, false, _) => "admitted_stop",
        (false, _, true) => "cancelled_start_pending",
        _ => "rejected_duplicate_or_stale",
    });
    admitted.then_some(seq)
}

pub(crate) fn failure(app: &AppHandle, board: &str, error: String) {
    if super::active_session().is_some() {
        return;
    }
    let _ = app.emit(
        "realtime-chat-start-error",
        json!({"boardDeviceId":board,"error":error}),
    );
}

// The firmware expires this independent card after five seconds. Only send
// fixed local copy here: provider diagnostics belong to the desktop.
fn key_notice(error: &str) -> Value {
    let text = match error {
        UNKNOWN => "暂时无法确认当前形象，请稍后长按 2 键重试。",
        UNMAPPED => UNMAPPED,
        BUSY => BUSY,
        EXPIRED => EXPIRED,
        _ if error.starts_with("按键语音正在") => "请先结束按键语音。",
        _ => "启动失败，请在客户端查看详情。",
    };
    json!({"componentId":"realtime-chat","title":"实时对话","text":text})
}

/// Reuse the same board-bound, read-only observation as the gallery. The
/// serial reader must be released before awaiting the slot query response.
pub(crate) async fn resolve(
    app: &AppHandle,
    route: &Route,
) -> Result<RealtimeChatStartInput, String> {
    let usb = app.state::<UsbSerialManager>();
    let (board, observed) = match route {
        Route::Usb { board, connection } => {
            let current = || {
                let s = usb.link_status();
                s.connected
                    && s.runtime == "esp-p4"
                    && s.board_device_id == *board
                    && s.connection_id.parse::<u64>() == Ok(*connection)
                    && *connection != 0
            };
            if !current() {
                return Err(CHANGED.into());
            }
            let result = crate::appearance_recovery_ipc::usb_query_active_appearance(
                app.clone(),
                app.state(),
                board.clone(),
            )
            .await
            .map_err(|_| UNKNOWN)?;
            if !current() {
                return Err(CHANGED.into());
            }
            (board, result)
        }
        Route::Wifi { board, boot } => {
            let result = crate::lan_agent::appearance::lan_query_active_appearance(
                app.clone(),
                app.state(),
                board.clone(),
                boot.clone(),
            )
            .await
            .map_err(|_| UNKNOWN)?;
            (board, result)
        }
    };
    let id = observed["appearanceId"].as_str().ok_or(UNKNOWN)?.to_owned();
    let app = app.clone();
    let board = board.clone();
    tauri::async_runtime::spawn_blocking(move || native_persona::load(&app, &board, &id))
        .await
        .map_err(|_| UNKNOWN)?
}

// Only resolve the pack identity here. start_with_target loads the actual
// persona once under its start guard, including any concurrent settings save.
async fn key_appearance(
    app: &AppHandle,
    origin: &UsbOrigin,
    sequence: u32,
    connection: u64,
    deadline: Instant,
) -> Result<String, String> {
    let manager = app.state::<UsbSerialManager>().inner().clone();
    let started = Instant::now();
    let mut retries = 0;
    loop {
        if Instant::now() >= deadline {
            return Err(EXPIRED.into());
        }
        if !pending(origin, sequence) || !origin.current(&manager.status()) {
            return Err(CHANGED.into());
        }
        if super::active_session().is_some() {
            return Err("已有实时对话".into());
        }
        super::require_idle_button_voice(&origin.board)?;
        if retries > 0 && started.elapsed() >= RETRY_BUDGET {
            return Err(BUSY.into());
        }
        let usb = manager.clone();
        let bound = origin.clone();
        let worker = app.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let observed =
                usb.query_realtime_appearance(&bound.board, connection, &bound.boot, deadline)?;
            let root = worker
                .path()
                .app_local_data_dir()
                .map_err(|_| UNKNOWN.to_owned())?;
            let slot = observed["activeSlot"].as_u64().ok_or(UNKNOWN)?;
            let pack = observed["activePackId"].as_str().ok_or(UNKNOWN)?;
            let exact =
                crate::appearance_recovery_ipc::resolve_appearance_id_for_pack(&root, slot, pack);
            if let Some(id) = exact.as_str() {
                return Ok(id.to_owned());
            }
            if slot != 1 || pack.is_empty() {
                return Err(UNMAPPED.to_owned());
            }
            // The same source clips can be encoded by different desktop versions.
            // Only on a pack miss, request a second nonce-bound observation.
            key_log("appearance_check_sources");
            let full =
                usb.read_bound_appearance(&bound.board, connection, &bound.boot, deadline, false)?;
            if full["activeSlot"] != slot || full["activePackId"] != pack {
                return Err("appearance_recovery_slot_changed".to_owned());
            }
            let id = crate::appearance_recovery_ipc::resolve_appearance_id_for_observation(
                &root,
                slot,
                pack,
                &full["videos"],
            );
            let id = id.as_str().ok_or_else(|| UNMAPPED.to_owned())?;
            key_log("appearance_sources_matched");
            Ok(id.to_owned())
        })
        .await
        .map_err(|_| UNKNOWN)?;
        match result {
            Ok(id) => return Ok(id),
            Err(error) if error == UNMAPPED => return Err(error),
            Err(error)
                if error == "appearance_recovery_key_expired" || Instant::now() >= deadline =>
            {
                return Err(EXPIRED.into())
            }
            Err(error) => {
                let delay = busy_delay(&error, retries, started.elapsed())?;
                retries += 1;
                tokio::time::sleep(delay).await;
            }
        }
    }
}

pub(super) fn usb_key(app: &AppHandle, origin: UsbOrigin, sequence: u32) {
    let started = Instant::now();
    let permit = Permit(origin, sequence);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let origin = &permit.0;
        let Ok(connection) = origin.connection.parse::<u64>() else {
            key_log("rejected_connection");
            return;
        };
        let deadline = started + KEY_BUDGET;
        // The serial worker observes the same deadline even if the task is dropped.
        let loaded = tokio::time::timeout(
            KEY_BUDGET.saturating_sub(started.elapsed()),
            key_appearance(&app, origin, sequence, connection, deadline),
        )
        .await
        .unwrap_or_else(|_| Err(EXPIRED.into()));
        if !pending(origin, sequence) || !origin.current(&app.state::<UsbSerialManager>().status()) {
            key_log("rejected_origin_changed");
            return;
        }
        if super::active_session().is_some() {
            key_log("rejected_active_session");
            return;
        }
        let result = match loaded {
            Ok(appearance_id) => {
                let bound = origin.clone();
                let worker = app.clone();
                tauri::async_runtime::spawn_blocking(move || {
                    if started.elapsed() >= KEY_BUDGET {
                        return Err(EXPIRED.into());
                    }
                    if !bound.current(&worker.state::<UsbSerialManager>().status()) {
                        return Err(CHANGED.into());
                    }
                    key_log("appearance_ready");
                    super::start_with_target(
                        &worker,
                        &bound.board,
                        &appearance_id,
                        None,
                        Some((&bound, sequence, deadline)),
                    )
                })
                .await
                .unwrap_or_else(|_| Err("实时对话启动任务异常".into()))
            }
            Err(e) => Err(e),
        };
        if let Err(error) = result {
            if !pending(origin, sequence) { return; }
            key_log(match error.as_str() {
                EXPIRED => "prepare_timeout",
                UNMAPPED => "appearance_pack_unmapped",
                BUSY => "appearance_busy_exhausted",
                UNKNOWN => "appearance_unavailable",
                CHANGED => "rejected_origin_changed",
                super::HOME_REQUIRED => "rejected_page",
                _ if error.starts_with("按键语音正在") => "rejected_button_voice_busy",
                _ if error.contains("timed out") || error.contains("超时") => "start_timeout",
                _ => "start_failed",
            });
            if error == super::HOME_REQUIRED
                || !origin.current(&app.state::<UsbSerialManager>().status())
                || super::active_session().is_some()
            {
                return;
            }
            let notice = key_notice(&error);
            failure(&app, &origin.board, error);
            // Agent speech can acquire the followed session ID and overwrite
            // its reply. Older firmware gets desktop feedback only.
            let bound = origin.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || {
                let usb = app.state::<UsbSerialManager>();
                let status = usb.status();
                if pending(&bound, sequence) && bound.current(&status)
                    && status.capabilities[crate::widget_notify::CAPABILITY]
                        == crate::widget_notify::ENGINE
                    && super::active_session().is_none()
                {
                    let _ = usb.send_notice_bound(&bound.board, connection, &bound.boot, &notice);
                }
            })
            .await;
        } else {
            key_log("started");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn key_error_is_a_bounded_notice_without_agent_or_provider_data() {
        for error in [
            UNKNOWN,
            UNMAPPED,
            BUSY,
            EXPIRED,
            "按键语音正在识别",
            "provider details",
        ] {
            let notice = key_notice(error);
            assert!(crate::widget_notify::valid_payload(&notice));
            assert_eq!(notice["title"], "实时对话");
            assert_eq!(notice["componentId"], "realtime-chat");
            assert!(!notice.to_string().contains("provider details"));
        }
        let source = include_str!("hardware.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        assert!(source.contains("send_notice_bound"));
        assert!(!source.contains("usb_send_speech"));
    }
    #[test]
    fn only_definite_busy_can_repeat_the_read_within_the_key_budget() {
        for code in [
            "appearance_recovery_busy",
            "appearance_recovery_waiting_quiescence",
        ] {
            assert_eq!(
                busy_delay(code, 0, Duration::ZERO),
                Ok(Duration::from_millis(30))
            );
            assert_eq!(busy_delay(code, 4, Duration::ZERO), Err(BUSY));
            assert_eq!(busy_delay(code, 0, Duration::from_millis(640)), Err(BUSY));
        }
        for code in [
            "appearance_recovery_query_unknown_no_replay",
            "appearance_recovery_connection_changed",
            "appearance_recovery_cancelled",
            "appearance_recovery_not_quiescent_or_unproven",
            "appearance_recovery_read_only_failed",
            "unknown_busy",
        ] {
            assert_eq!(busy_delay(code, 0, Duration::ZERO), Err(UNKNOWN));
        }
    }
    #[test]
    fn usb_key_is_consumed_once_even_when_a_start_becomes_a_stop() {
        let a = UsbOrigin {
            board: "a".into(),
            boot: "0123456789abcdef".into(),
            connection: "7".into(),
        };
        let mut k = UsbKeys::default();
        assert!(k.admit(&a, 13, true));
        assert!(!k.admit(&a, 13, false));
        assert!(!k.admit(&a, 12, true));
        assert_eq!(k.starting.as_ref(), Some(&(a.clone(), 13)));
        assert!(!k.admit(&a, 14, true));
        assert!(k.starting.is_none());
        assert!(!k.admit(&a, 14, false));
        assert!(k.admit(&a, 15, true));
        assert_eq!(k.starting.as_ref(), Some(&(a.clone(), 15)));
        let b = UsbOrigin {
            connection: "8".into(),
            ..a
        };
        assert!(k.admit(&b, u32::MAX, true));
        assert!(k.admit(&b, 0, false));
        assert!(!k.admit(&b, u32::MAX, false));
    }
}
