//! An explicit USB wake may resume the original board without modifying its
//! plan. Only save and disable requests are allowed to write after reconnect.
use crate::device_settings::{require_support, DeviceSetting, Repeat, SLEEP_TOPIC, STALE};
use crate::usb_serial::{UsbConnectionStatus, UsbSerialManager};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tauri::Emitter;

const CHANGED: &str = "设备的定时计划已变化，未覆盖新设置。";
const TIMEOUT: &str = "已请求唤醒，但还未确认原设备重新连接。请检查 USB 连接后重新确认定时设置。";

fn notice_plan(notice: &Value, enabled: bool) -> Result<DeviceSetting, String> {
    let minute = |field: &str| {
        notice[field]
            .as_u64()
            .and_then(|v| u16::try_from(v).ok())
            .ok_or(STALE)
    };
    let repeat = match notice["repeat"].as_str() {
        Some("daily") => Repeat::Daily,
        Some("weekdays") => Repeat::Weekdays,
        _ => return Err(STALE.into()),
    };
    if notice["enabled"] != true || notice["canWake"] != true {
        return Err(
            "设备即将自行开启，或当前 USB 连接不支持唤醒。请在设备连接后修改定时休眠。".into(),
        );
    }
    DeviceSetting::sleep(
        enabled,
        repeat,
        minute("sleepMinute")?,
        minute("wakeMinute")?,
    )
}

#[derive(Debug, PartialEq)]
enum Next {
    Waiting,
    AlreadySaved,
    Save,
}

fn original_reconnected(prior: &Value, live: &UsbConnectionStatus) -> Result<bool, String> {
    if !live.connected || live.board_device_id.is_empty() {
        return Ok(false);
    }
    if live.transport != "usb"
        || live.runtime != "esp-p4"
        || live.board_wedged
        || live.board_device_id != prior["boardDeviceId"]
        || live.connection_id.is_empty()
        || live.connection_id == prior["connectionId"]
        || live.boot_id == prior["bootId"]
        || live.boot_id.len() != 16
        || !live.boot_id.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(STALE.into());
    }
    Ok(true)
}

fn next_action(
    prior: &Value,
    live: &UsbConnectionStatus,
    desired: &DeviceSetting,
) -> Result<Next, String> {
    if !original_reconnected(prior, live)? {
        return Ok(Next::Waiting);
    }
    require_support(SLEEP_TOPIC, &live.capabilities)?;
    let plan = &live.capabilities["sleepScheduleValue"];
    if *plan == json!(desired) {
        return Ok(Next::AlreadySaved);
    }
    if *plan != json!(notice_plan(prior, true)?)
        || live.capabilities["sleepWake"] != "p4-sleep-wake-v1"
    {
        return Err(CHANGED.into());
    }
    Ok(Next::Save)
}

fn bound_notice(
    usb: &UsbSerialManager,
    board: &str,
    connection: &str,
    boot: &str,
) -> Result<Value, String> {
    let notice = usb.sleeping_device().ok_or(STALE)?;
    if notice["boardDeviceId"] != board
        || notice["connectionId"] != connection
        || notice["bootId"] != boot
    {
        return Err(STALE.into());
    }
    Ok(notice)
}

fn wake_only(
    usb: &UsbSerialManager,
    board: &str,
    connection: &str,
    boot: &str,
) -> Result<bool, String> {
    let _priority = usb.reserve_wake_save()?;
    let notice = bound_notice(usb, board, connection, boot)?;
    notice_plan(&notice, true)?;
    // This operation ends at a verified new HELLO. It never sends settings,
    // even if the board reports different hours or has already disabled them.
    let deadline = usb.wake_sleeping_device(board, connection, boot)?;
    while Instant::now() < deadline && !usb.is_shutting_down() {
        if original_reconnected(&notice, &usb.status())? {
            return Ok(true);
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(TIMEOUT.into())
}

fn wake_and_apply(
    usb: &UsbSerialManager,
    board: &str,
    connection: &str,
    boot: &str,
    edit: Option<DeviceSetting>,
) -> Result<DeviceSetting, String> {
    // Claim priority before pulsing. RAII releases queued inventory reads
    // on every exit, including stale boot, timeout and negative ACK.
    let _priority = usb.reserve_wake_save()?;
    let notice = bound_notice(usb, board, connection, boot)?;
    let original = notice_plan(&notice, true)?;
    let desired = match edit {
        Some(plan @ DeviceSetting::Sleep { enabled: true, .. }) => plan,
        Some(_) => return Err(STALE.into()),
        None => notice_plan(&notice, false)?,
    };
    if json!(original) == json!(desired) {
        return Err("定时休眠计划没有变化，无需唤醒设备。".into());
    }
    let deadline = usb.wake_sleeping_device(board, connection, boot)?;
    // The normal USB worker negotiates a fresh session. Wait without holding
    // connection/transfer locks. Pulse once. Only a definitive busy rejection
    // with persisted=false allows another attempt on this exact new boot.
    // Use the original bridge's reservation deadline, even after a slow pulse.
    while Instant::now() < deadline && !usb.is_shutting_down() {
        let live = usb.status();
        match next_action(&notice, &live, &desired)? {
            Next::Waiting => std::thread::sleep(Duration::from_millis(150)),
            Next::AlreadySaved => return Ok(desired),
            Next::Save => {
                usb.save_sleep_after_wake(
                    board,
                    &live.connection_id,
                    &live.boot_id,
                    &original,
                    &desired,
                    deadline,
                )?;
                return Ok(desired);
            }
        }
    }
    Err(TIMEOUT.into())
}

#[tauri::command]
pub(crate) async fn usb_wake_sleeping_device(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
) -> Result<bool, String> {
    let usb = usb_manager.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        wake_only(
            &usb,
            &expected_board_device_id,
            &expected_connection_id,
            &expected_boot_id,
        )
    })
    .await
    .map_err(|_| "唤醒任务未完成。")?;
    let _ = app.emit("usb-message", json!({"topic":"availability"}));
    result
}

#[tauri::command]
pub(crate) async fn usb_wake_and_disable_sleep(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
) -> Result<DeviceSetting, String> {
    run_wake(
        app,
        usb_manager,
        expected_board_device_id,
        expected_connection_id,
        expected_boot_id,
        None,
    )
    .await
}

#[tauri::command]
pub(crate) async fn usb_wake_and_set_sleep_schedule(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
    enabled: bool,
    repeat: Repeat,
    sleep_minute: u16,
    wake_minute: u16,
) -> Result<DeviceSetting, String> {
    // Validate before taking the one-shot wake lease. Disabling uses a
    // separate command whose hours are supplied exclusively by the board.
    if !enabled {
        return Err("关闭定时休眠请使用原计划的开关。".into());
    }
    let plan = DeviceSetting::sleep(true, repeat, sleep_minute, wake_minute)?;
    run_wake(
        app,
        usb_manager,
        expected_board_device_id,
        expected_connection_id,
        expected_boot_id,
        Some(plan),
    )
    .await
}

async fn run_wake(
    app: tauri::AppHandle,
    usb_manager: tauri::State<'_, UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
    edit: Option<DeviceSetting>,
) -> Result<DeviceSetting, String> {
    let usb = usb_manager.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        wake_and_apply(
            &usb,
            &expected_board_device_id,
            &expected_connection_id,
            &expected_boot_id,
            edit,
        )
    })
    .await
    .map_err(|_| "唤醒任务未完成。")?;
    let _ = app.emit("usb-message", json!({"topic":"availability"}));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data() -> (Value, UsbConnectionStatus, DeviceSetting) {
        let p = json!({"enabled":true,"repeat":"weekdays","wakeMinute":485,"sleepMinute":990});
        let mut n = p.clone();
        n["canWake"] = json!(true);
        n["boardDeviceId"] = json!("p4-1234567890ab");
        n["connectionId"] = json!("9007199254740993");
        n["bootId"] = json!("0123456789abcdef");
        let mut live = UsbSerialManager::new().status();
        live.connected = true;
        live.transport = "usb".into();
        live.runtime = "esp-p4".into();
        live.connection_id = "9007199254740994".into();
        live.board_device_id = "p4-1234567890ab".into();
        live.boot_id = "1123456789abcdef".into();
        live.capabilities = json!({"sleepSchedule":"p4-sleep-schedule-v1",
            "sleepWake":"p4-sleep-wake-v1", "sleepScheduleValue":p});
        let off = notice_plan(&n, false).unwrap();
        (n, live, off)
    }

    #[test]
    fn explicit_wake_only_requires_an_original_notice_and_a_fresh_handshake() {
        let (n, mut live, off) = data();
        assert!(wake_only(
            &UsbSerialManager::new(),
            "p4-1234567890ab",
            "1",
            "0123456789abcdef"
        )
        .is_err());
        assert_eq!(original_reconnected(&n, &live), Ok(true));
        live.capabilities["sleepScheduleValue"] = json!(off);
        assert_eq!(original_reconnected(&n, &live), Ok(true));
        live.connected = false;
        assert_eq!(original_reconnected(&n, &live), Ok(false));
        live.connected = true;
        live.connection_id.clear();
        assert!(original_reconnected(&n, &live).is_err());
        live.connection_id = "123".into();
        live.boot_id = "0123456789abcdef".into();
        assert!(original_reconnected(&n, &live).is_err());
        live.boot_id = "2123456789abcdef".into();
        live.board_device_id = "p4-1234567890ac".into();
        assert!(original_reconnected(&n, &live).is_err());
    }

    #[test]
    fn wake_requires_exact_new_boot_board_and_old_plan() {
        let (n, mut live, off) = data();
        assert_eq!(next_action(&n, &live, &off), Ok(Next::Save));
        live.capabilities["sleepScheduleValue"]["wakeMinute"] = json!(480);
        assert_eq!(next_action(&n, &live, &off).unwrap_err(), CHANGED);
        live.capabilities["sleepScheduleValue"] = json!(off);
        assert_eq!(next_action(&n, &live, &off), Ok(Next::AlreadySaved));
        for bad in 0..5 {
            let (n, mut live, off) = data();
            match bad {
                0 => live.board_device_id = "p4-1234567890ac".into(),
                1 => live.boot_id = "0123456789abcdef".into(),
                2 => live.connection_id = "9007199254740993".into(),
                3 => live.transport = "ble".into(),
                _ => live.board_wedged = true,
            }
            assert!(next_action(&n, &live, &off).is_err());
        }
    }

    #[test]
    fn absent_devices_only_wait_and_ordinary_disconnect_cannot_authorize_a_reset() {
        let (mut n, mut live, off) = data();
        live.connected = false;
        assert_eq!(next_action(&n, &live, &off), Ok(Next::Waiting));
        assert!(wake_and_apply(
            &UsbSerialManager::new(),
            "p4-1234567890ab",
            "1",
            "0123456789abcdef",
            None
        )
        .is_err());
        n["canWake"] = json!(false);
        assert!(notice_plan(&n, false).is_err());
    }

    #[test]
    fn edited_plan_is_bound_to_the_original_notice_not_the_requested_hours() {
        let (n, mut live, _) = data();
        let edit = DeviceSetting::sleep(true, Repeat::Daily, 1380, 480).unwrap();
        assert_eq!(next_action(&n, &live, &edit), Ok(Next::Save));
        live.capabilities["sleepScheduleValue"]["repeat"] = json!("daily");
        assert_eq!(next_action(&n, &live, &edit).unwrap_err(), CHANGED);
        live.capabilities["sleepScheduleValue"] = json!(edit);
        assert_eq!(next_action(&n, &live, &edit), Ok(Next::AlreadySaved));
        live.board_device_id = "p4-000000000000".into();
        assert!(next_action(&n, &live, &edit).is_err());
        assert!(wake_and_apply(
            &UsbSerialManager::new(),
            "p4-1234567890ab",
            "1",
            "0123456789abcdef",
            Some(edit)
        )
        .is_err());
    }
}
