/* Shared by the USB dispatcher and the trusted LAN panel. */
#include "pet_p4_sleep_schedule_wire.h"
#include "pet_p4_sleep_schedule.h"
#include <math.h>
#include <string.h>

static const struct { const char *reason, *message; } schedule_busy[] = {
  [PET_SETTING_TRANSPORT] = {"transport", "请通过当前设备的 USB 连接保存定时休眠设置"},
  [PET_SETTING_IDENTITY] = {"identity", "设备身份尚未就绪，请重新连接设备"},
  [PET_SETTING_STORAGE] = {"storage", "设备存储正忙，请稍后再保存定时休眠设置"},
  [PET_SETTING_CHECKPOINT] = {"checkpoint", "设备正在保存运行进度，请稍后再试"},
  [PET_SETTING_REBOOT] = {"reboot", "设备即将重启，请在重新连接后再试"},
  [PET_SETTING_OTA] = {"ota", "设备正在更新固件，请在更新完成后再试"},
  [PET_SETTING_APPROVAL] = {"approval", "设备正在等待操作确认，请先完成确认"},
  [PET_SETTING_ASSET_TRANSFER] = {"asset_transfer", "设备正在传输资源，请在传输完成后再试"},
  [PET_SETTING_APPEARANCE] = {"appearance", "设备正在同步形象，请在同步完成后再试"},
  [PET_SETTING_APPEARANCE_LOCKED] = {"appearance_locked", "设备外观存储暂时不可写，请稍后再试"},
  [PET_SETTING_RECORDING] = {"recording", "设备正在录音，请在录音结束后再试"},
  [PET_SETTING_CONVERSATION] = {"conversation", "设备正在实时对话，请在对话结束后再试"},
  [PET_SETTING_PLAYBACK] = {"playback", "设备正在播放音频，请在播放结束后再试"},
  [PET_SETTING_MUSIC] = {"music", "设备的媒体播放通道仍被占用，请停止播放后重试"},
  [PET_SETTING_AUDIO_BUSY] = {"audio_busy", "设备音频通道正忙，请稍后再试"},
};

static pet_setting_gate_t schedule_gate(pet_setting_gate_t gate, const char *board, const char *boot) {
  if (gate != PET_SETTING_READY) return gate;
  return board[0] && strlen(boot) == 16 ? PET_SETTING_READY : PET_SETTING_IDENTITY;
}

void pet_sleep_schedule_add_readiness(cJSON *runtime, const char *board, const char *boot,
                                      pet_setting_gate_t gate) {
  gate = schedule_gate(gate, board, boot);
  if (!runtime) return;
  if (gate != PET_SETTING_READY &&
      !cJSON_AddStringToObject(runtime, "sleepScheduleBusyReason", schedule_busy[gate].reason)) return;
  cJSON_AddBoolToObject(runtime, "sleepScheduleReady", gate == PET_SETTING_READY);
}

static bool schedule_fields(cJSON *out, pet_sleep_schedule_t plan) {
  return cJSON_AddBoolToObject(out, "enabled", plan.enabled) &&
    cJSON_AddStringToObject(out, "repeat", plan.weekdays ? "weekdays" : "daily") &&
    cJSON_AddNumberToObject(out, "sleepMinute", plan.sleep_minute) &&
    cJSON_AddNumberToObject(out, "wakeMinute", plan.wake_minute);
}

void pet_sleep_schedule_add_capabilities(cJSON *capabilities) {
  cJSON *value = cJSON_AddObjectToObject(capabilities, "sleepScheduleValue");
  if (value && (!schedule_fields(value, pet_sleep_schedule_get()) ||
      !cJSON_AddStringToObject(capabilities, "sleepSchedule", "p4-sleep-schedule-v1"))) {
    cJSON_DeleteItemFromObjectCaseSensitive(capabilities, "sleepScheduleValue");
  } else if (value && !cJSON_AddStringToObject(capabilities, "sleepWorkCalendar", "cn-2025-2027-v1")) {
    cJSON_DeleteItemFromObjectCaseSensitive(capabilities, "sleepScheduleValue");
    cJSON_DeleteItemFromObjectCaseSensitive(capabilities, "sleepSchedule");
  }
}

static bool schedule_integer(const cJSON *field, double min, double max) {
  return cJSON_IsNumber(field) && isfinite(field->valuedouble) &&
    field->valuedouble >= min && field->valuedouble <= max &&
    field->valuedouble == (double)(int64_t)field->valuedouble;
}

cJSON *pet_sleep_schedule_reply(const cJSON *request, const char *board, const char *boot,
                                bool usb, pet_setting_gate_t gate) {
  const cJSON *id = cJSON_GetObjectItemCaseSensitive(request, "requestId");
  const cJSON *enabled = cJSON_GetObjectItemCaseSensitive(request, "enabled");
  const cJSON *repeat = cJSON_GetObjectItemCaseSensitive(request, "repeat");
  const cJSON *sleep = cJSON_GetObjectItemCaseSensitive(request, "sleepMinute");
  const cJSON *wake = cJSON_GetObjectItemCaseSensitive(request, "wakeMinute");
  const cJSON *utc = cJSON_GetObjectItemCaseSensitive(request, "utcMs");
  const cJSON *offset = cJSON_GetObjectItemCaseSensitive(request, "utcOffsetMinutes");
  const cJSON *apply = cJSON_GetObjectItemCaseSensitive(request, "applyNow");
  const bool has_id = cJSON_IsString(id) && id->valuestring[0] && strlen(id->valuestring) <= 64;
  cJSON *reply = cJSON_CreateObject();
  if (!reply || !cJSON_AddStringToObject(reply, "boardDeviceId", board) ||
      !cJSON_AddStringToObject(reply, "bootId", boot) ||
      (usb && (!cJSON_AddStringToObject(reply, "requestTopic", PET_SLEEP_SCHEDULE_TOPIC) ||
               (has_id && !cJSON_AddStringToObject(reply, "requestId", id->valuestring))))) {
    cJSON_Delete(reply);
    return NULL;
  }

  /* Require each field exactly once. cJSON's valueint saturates on millisecond epochs. */
  const char *code = "invalid_sleep_schedule";
  const char *error = "invalid sleep schedule or clock";
  if (cJSON_IsObject(request) && cJSON_GetArraySize(request) == (usb ? 7 : 6) + (apply != NULL) &&
      (!apply || (usb && cJSON_IsTrue(apply) && cJSON_IsTrue(enabled))) &&
      (!usb || has_id) && cJSON_IsBool(enabled) &&
      cJSON_IsString(repeat) && (!strcmp(repeat->valuestring, "daily") || !strcmp(repeat->valuestring, "weekdays")) &&
      schedule_integer(sleep, 0, 1439) && schedule_integer(wake, 0, 1439) &&
      wake->valuedouble < sleep->valuedouble &&
      schedule_integer(utc, 1577836800000.0, 4102444799999.0) &&
      schedule_integer(offset, -840, 840)) {
    gate = schedule_gate(gate, board, boot);
    if (gate != PET_SETTING_READY) {
      code = "device_busy";
      error = schedule_busy[gate].message;
      if (!cJSON_AddStringToObject(reply, "busyReason", schedule_busy[gate].reason)) {
        cJSON_Delete(reply);
        return NULL;
      }
    } else {
      const pet_sleep_schedule_t plan = {
        .enabled = cJSON_IsTrue(enabled),
        .sleep_minute = (uint16_t)sleep->valuedouble,
        .wake_minute = (uint16_t)wake->valuedouble,
        .weekdays = !strcmp(repeat->valuestring, "weekdays"),
      };
      /* Allocate the complete success ACK before mutating NVS. */
      if (!schedule_fields(reply, plan) || (apply && !cJSON_AddBoolToObject(reply, "applyNow", true)) ||
          !cJSON_AddBoolToObject(reply, "ok", true) ||
          !cJSON_AddBoolToObject(reply, "persisted", true)) {
        cJSON_Delete(reply);
        return NULL;
      }
      if (pet_sleep_schedule_save(plan, (uint64_t)utc->valuedouble, (int32_t)offset->valuedouble))
        return reply;
      cJSON_DeleteItemFromObjectCaseSensitive(reply, "ok");
      cJSON_DeleteItemFromObjectCaseSensitive(reply, "persisted");
      if (apply) cJSON_DeleteItemFromObjectCaseSensitive(reply, "applyNow");
      code = "persist_failed";
      error = "could not save sleep schedule";
    }
  }
  if (!cJSON_AddBoolToObject(reply, "ok", false) ||
      !cJSON_AddBoolToObject(reply, "persisted", false) ||
      !cJSON_AddStringToObject(reply, "code", code) ||
      !cJSON_AddStringToObject(reply, usb ? "error" : "message", error)) {
    cJSON_Delete(reply);
    return NULL;
  }
  return reply;
}
