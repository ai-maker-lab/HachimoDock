//! Device-owned settings shared by USB and paired Wi-Fi. Only a bound, explicit
//! negative receipt that proves no sleep setting was persisted permits a retry.
use crate::usb_serial::UsbSerialManager;
use serde_json::{json, Value};

pub(crate) const SLEEP_TOPIC: &str = "system/sleep-schedule";
pub(crate) const BOOT_TOPIC: &str = "system/boot-target";
pub(crate) const STALE: &str = "设备连接已变化，请重新读取设备设置。";

pub(crate) const SLEEP_RETRY_MS: [u64; 2] = [250, 650];

pub(crate) fn sleep_busy_message(reason: Option<&str>) -> &'static str {
    match reason {
        Some("asset_transfer") => "设备正在传输资源，请在传输完成后重试。",
        Some("appearance") => "设备正在同步形象，请在同步完成后重试。",
        Some("appearance_locked") => "形象存储暂时不可写，请等待恢复后重试。",
        Some("ota") => "设备正在更新固件，请等待更新完成。",
        Some("reboot") => "设备即将重启，请在重新连接后重试。",
        Some("recording") => "设备正在录音，请在录音结束后重试。",
        Some("conversation") => "设备正在实时对话，请在对话结束后重试。",
        Some("playback") => "设备正在播放音频，请在播放结束后重试。",
        Some("music") => "设备的媒体播放通道仍被占用，请停止播放后重试。",
        Some("audio_busy") => "设备音频通道正忙，请稍后重试。",
        Some("storage") => "设备存储正忙，请稍后重试。",
        Some("checkpoint") => "设备正在保存运行进度，请稍后重试。",
        Some("approval") => "设备正在等待操作确认，请先完成确认。",
        Some("transport") => "设备连接不可写，请检查连接后重试。",
        Some("identity") => STALE,
        _ => "设备暂时忙碌，定时休眠未更改。请等待设备空闲后重试。",
    }
}

/// Do not classify by matching error text. USB also checks requestId and
/// requestTopic. Wi-Fi calls this only for the dedicated sleep panel action.
pub(crate) fn sleep_busy(ack: &Value, board: &str, boot: &str) -> Option<String> {
    if board.is_empty()
        || boot.is_empty()
        || ack["boardDeviceId"] != board
        || ack["bootId"] != boot
        || ack["ok"] != false
        || ack["persisted"] != false
        || ack["code"] != "device_busy"
    {
        return None;
    }
    let reason = ack["busyReason"].as_str();
    if matches!(reason, Some("identity" | "transport" | "reboot")) {
        return None;
    }
    Some(sleep_busy_message(reason).to_owned())
}

pub(crate) fn require_support(topic: &str, caps: &Value) -> Result<(), String> {
    match topic {
        SLEEP_TOPIC if caps["sleepSchedule"] == "p4-sleep-schedule-v1" => Ok(()),
        BOOT_TOPIC if caps["bootTarget"] == "p4-boot-target-v1" => Ok(()),
        _ => Err("当前设备不支持这项设置，请先升级固件。".into()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Repeat {
    Daily,
    Weekdays,
}

#[derive(Debug, serde::Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub(crate) enum DeviceSetting {
    Sleep {
        enabled: bool,
        repeat: Repeat,
        sleep_minute: u16,
        wake_minute: u16,
    },
    BootTarget {
        component_id: String,
    },
}

impl DeviceSetting {
    pub(crate) fn sleep(
        enabled: bool,
        repeat: Repeat,
        sleep_minute: u16,
        wake_minute: u16,
    ) -> Result<Self, String> {
        if sleep_minute >= 24 * 60 || wake_minute >= sleep_minute {
            return Err("请设置有效时间，开启时间必须早于休眠时间。".into());
        }
        Ok(Self::Sleep {
            enabled,
            repeat,
            sleep_minute,
            wake_minute,
        })
    }

    pub(crate) fn boot_target(component_id: String) -> Result<Self, String> {
        // Empty explicitly selects the pet. Never trim or map a bad ID to it.
        // The device verifies installation against its live catalog at commit.
        if !component_id.is_empty()
            && !crate::app_program_background::valid_widget_id(&component_id)
        {
            return Err("开机组件 ID 无效，请重新选择。".into());
        }
        Ok(Self::BootTarget { component_id })
    }

    pub(crate) fn topic(&self) -> &'static str {
        match self {
            Self::Sleep { .. } => SLEEP_TOPIC,
            Self::BootTarget { .. } => BOOT_TOPIC,
        }
    }

    pub(crate) fn cache_key(&self) -> &'static str {
        match self {
            Self::Sleep { .. } => "sleepScheduleValue",
            Self::BootTarget { .. } => "bootTargetValue",
        }
    }

    pub(crate) fn payload(&self) -> Value {
        let mut data = json!(self);
        if matches!(self, Self::Sleep { .. }) {
            // Anchor the clock even when the device cannot reach an NTP server.
            // A manual device timezone still takes precedence over this offset.
            let now = chrono::Local::now();
            data["utcMs"] = now.timestamp_millis().into();
            data["utcOffsetMinutes"] = (now.offset().local_minus_utc() / 60).into();
        }
        data
    }

    pub(crate) fn verify(&self, ack: &Value, board: &str, boot: &str) -> Result<(), String> {
        if board.trim().is_empty()
            || boot.is_empty()
            || ack["boardDeviceId"] != board
            || ack["bootId"] != boot
        {
            return Err(STALE.into());
        }
        let echoed = json!(self).as_object().is_some_and(|fields| {
            fields
                .iter()
                .all(|(key, value)| ack.get(key) == Some(value))
        });
        if ack["ok"] != true || ack["persisted"] != true || !echoed {
            return Err("未收到设备设置的完整保存确认，请重新读取设备状态。".into());
        }
        Ok(())
    }
}

#[tauri::command]
pub(crate) async fn usb_set_sleep_schedule(
    usb_manager: tauri::State<'_, UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
    enabled: bool,
    repeat: Repeat,
    sleep_minute: u16,
    wake_minute: u16,
) -> Result<DeviceSetting, String> {
    let setting = DeviceSetting::sleep(enabled, repeat, sleep_minute, wake_minute)?;
    save_usb(
        usb_manager,
        expected_board_device_id,
        expected_connection_id,
        expected_boot_id,
        setting,
    )
    .await
}

#[tauri::command]
pub(crate) async fn usb_set_boot_target(
    usb_manager: tauri::State<'_, UsbSerialManager>,
    expected_board_device_id: String,
    expected_connection_id: String,
    expected_boot_id: String,
    component_id: String,
) -> Result<DeviceSetting, String> {
    let setting = DeviceSetting::boot_target(component_id)?;
    save_usb(
        usb_manager,
        expected_board_device_id,
        expected_connection_id,
        expected_boot_id,
        setting,
    )
    .await
}

async fn save_usb(
    usb_manager: tauri::State<'_, UsbSerialManager>,
    board: String,
    connection: String,
    boot: String,
    setting: DeviceSetting,
) -> Result<DeviceSetting, String> {
    let usb = usb_manager.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        usb.set_device_setting(&board, &connection, &boot, &setting)?;
        Ok(setting)
    })
    .await
    .map_err(|_| "设备设置任务未完成。")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_target_requires_explicit_pet_or_exact_widget_id() {
        for id in ["", "clock", "timer-1_v2", &"x".repeat(47)] {
            let plan = DeviceSetting::boot_target(id.into()).unwrap();
            assert_eq!(plan.payload(), json!({"componentId":id}));
            assert_eq!(plan.topic(), BOOT_TOPIC);
            assert_eq!(plan.cache_key(), "bootTargetValue");
        }
        for id in [
            " ",
            "A",
            "1clock",
            "../app",
            "app ",
            "desk\0a",
            "天气",
            &"x".repeat(48),
        ] {
            assert!(DeviceSetting::boot_target(id.into()).is_err());
        }
    }

    #[test]
    fn boot_target_requires_persisted_echo_even_for_pet() {
        let boot = "aabbccddeeff1234";
        let mut ack = json!({"ok":true,"persisted":true,"boardDeviceId":"test","bootId":boot});
        let pet = DeviceSetting::boot_target("".into()).unwrap();
        assert!(pet.verify(&ack, "test", boot).is_err());
        ack["componentId"] = json!("");
        assert!(pet.verify(&ack, "test", boot).is_ok());
        ack["componentId"] = json!("timer");
        assert!(pet.verify(&ack, "test", boot).is_err());
        let timer = DeviceSetting::boot_target("timer".into()).unwrap();
        assert!(timer.verify(&ack, "test", boot).is_ok());
        assert!(timer.verify(&ack, "other", boot).is_err());
        assert!(timer.verify(&ack, "test", "2233445566778899").is_err());
        ack["persisted"] = json!(false);
        assert!(timer.verify(&ack, "test", boot).is_err());
    }

    #[test]
    fn sleep_schedule_requires_open_before_sleep_and_known_repeat() {
        assert!(DeviceSetting::sleep(true, Repeat::Daily, 1439, 0).is_ok());
        assert!(DeviceSetting::sleep(false, Repeat::Weekdays, 1380, 480).is_ok());
        for (s, w) in [
            (1440, 0),
            (0, 1440),
            (0, 1439),
            (480, 1380),
            (1, 1),
            (0, 0),
            (u16::MAX, 1),
        ] {
            assert!(DeviceSetting::sleep(true, Repeat::Daily, s, w).is_err());
            assert!(DeviceSetting::sleep(false, Repeat::Weekdays, s, w).is_err());
        }
        for v in [
            json!(""),
            json!("weekday"),
            json!("DAILY"),
            json!(1),
            Value::Null,
        ] {
            assert!(serde_json::from_value::<Repeat>(v).is_err());
        }
    }

    #[test]
    fn sleep_schedule_verifies_device_boot_and_exact_persisted_values() {
        let value = DeviceSetting::sleep(false, Repeat::Weekdays, 1380, 420).unwrap();
        let boot = "aabbccddeeff1234";
        let ack = json!({"ok":true,"persisted":true,"boardDeviceId":"test","bootId":boot,
            "enabled":false,"repeat":"weekdays","sleepMinute":1380,"wakeMinute":420});
        assert_eq!(value.verify(&ack, "test", boot), Ok(()));
        for (k, v) in [
            ("ok", json!(false)),
            ("persisted", json!(false)),
            ("enabled", json!(true)),
            ("repeat", json!("daily")),
            ("sleepMinute", json!(1379)),
            ("wakeMinute", json!("420")),
            ("boardDeviceId", json!("other")),
            ("bootId", json!("aabbccddeeff1235")),
        ] {
            let mut invalid = ack.clone();
            invalid[k] = v;
            assert!(value.verify(&invalid, "test", boot).is_err(), "wrong {k}");
            invalid.as_object_mut().unwrap().remove(k);
            assert!(value.verify(&invalid, "test", boot).is_err(), "missing {k}");
        }
    }
}
