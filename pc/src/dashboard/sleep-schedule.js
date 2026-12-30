import { deviceSettingTarget, writeDeviceSetting } from "./device-setting.js";

const CAPABILITY = "p4-sleep-schedule-v1";
const WORK_CALENDAR = "cn-2025-2027-v1";
const validMinute = value => Number.isInteger(value) && value >= 0 && value < 1440;

export function parseMinute(value) {
  if (typeof value !== "string" || !/^(?:[01]\d|2[0-3]):[0-5]\d(?::00)?$/.test(value)) return null;
  return Number(value.slice(0, 2)) * 60 + Number(value.slice(3, 5));
}

export function formatMinute(value) {
  if (!validMinute(value)) return "";
  const pad = number => String(number).padStart(2, "0");
  return pad(Math.floor(value / 60)) + ":" + pad(value % 60);
}

// Keep partial input intact. Format only a complete HHMM or H:MM entry.
// Do not truncate or clamp invalid times to a different, valid schedule.
export function formatTimeEntry(raw) {
  const value = raw.trim().replace(/[０-９]/g, digit => String(digit.charCodeAt(0) - 0xff10))
    .replace(/：/g, ":");
  if (/^\d{4}$/.test(value)) return value.slice(0, 2) + ":" + value.slice(2);
  if (/^\d:\d{2}$/.test(value)) return "0" + value;
  return value;
}

export function scheduleFields({ enabled, repeat, wakeMinute, sleepMinute }) {
  return { enabled, repeat, wake: formatMinute(wakeMinute), sleep: formatMinute(sleepMinute) };
}

export function scheduleFromFields({ enabled, repeat, wake, sleep }) {
  return { enabled, repeat, wakeMinute: parseMinute(wake), sleepMinute: parseMinute(sleep) };
}

export function scheduleProblem(value) {
  if (typeof value?.enabled !== "boolean" || !validMinute(value.sleepMinute) || !validMinute(value.wakeMinute)) {
    return "请填写有效的 24 小时时间，例如 2000 或 20:00。";
  }
  if (value.repeat !== "daily" && value.repeat !== "weekdays") return "请选择重复方式。";
  return value.wakeMinute >= value.sleepMinute ? "按一天内的时刻计算，开启时间需早于休眠时间，例如 20:00 休眠、09:00 开启。" : "";
}

// Newer native clients explain the device's actual reason. Older USB and LAN
// clients forward only the firmware's generic English rejection.
export function sleepScheduleError(error) {
  const message = String(error?.message || error?.error || error || "").trim();
  if (/[\u3400-\u9fff]/.test(message)) return message;
  if (/^device[ _]busy(?:;\s*sleep schedule was not changed)?\.?$/i.test(message) || error?.code === "device_busy") {
    return "设备正忙，定时休眠设置未更改。请稍后重试。";
  }
  if (message === "invalid sleep schedule or clock") return "请检查定时休眠时间和电脑的日期、时区后重试。";
  if (message === "could not save sleep schedule") return "设备未能保存定时休眠设置，请稍后重试。";
  return "未收到设备确认，请重新连接后核对定时休眠设置。";
}

export function sameSchedule(a, b) {
  return a?.enabled === b?.enabled && a?.repeat === b?.repeat
    && a?.sleepMinute === b?.sleepMinute && a?.wakeMinute === b?.wakeMinute;
}

// A heartbeat is not a receipt. Keep manual retry available for the same
// draft, but never replay a disable over different hours or a new repeat mode.
export function scheduleRetry(failed, plan, saved) {
  if (!failed) return null;
  const current = failed.enabled ? plan : { ...saved, enabled: false };
  return sameSchedule(failed, current) ? failed : null;
}

export function sleepScheduleTarget(usb, wifi) {
  // A sleeping USB board is distinct from a stale or missing connection.
  // Do not redirect a wake request to an unrelated online Wi-Fi peer.
  if (!usb?.connected && usb?.scanState === "sleeping") {
    const h = usb.sleepWake;
    if (!h || !/^p4-[a-f0-9]{12}$/.test(h.boardDeviceId || "") || !/^[a-f0-9]{16}$/.test(h.bootId || "")
        || typeof h.connectionId !== "string" || !/^[1-9]\d{0,19}$/.test(h.connectionId)
        || BigInt(h.connectionId) > 18446744073709551615n || h.enabled !== true
        || !Number.isSafeInteger(h.wakeUtcMs) || h.wakeUtcMs <= Date.now() || scheduleProblem(h)) {
      return { reason: "休眠信息已过期，请等待设备重新连接。" };
    }
    const { boardDeviceId, bootId, connectionId, repeat, wakeMinute, sleepMinute } = h;
    return {
      key: JSON.stringify(["sleeping", boardDeviceId, bootId, connectionId]),
      sleeping: true, boardDeviceId, bootId, connectionId, wakeUtcMs: h.wakeUtcMs,
      statutoryWorkdays: h.sleepWorkCalendar === WORK_CALENDAR,
      value: { enabled: true, repeat, wakeMinute, sleepMinute },
      reason: h.canWake === true ? "" : "当前连接暂时不能唤醒，请等待定时开启或给原设备重新接电。",
    };
  }
  const target = deviceSettingTarget(usb, wifi, "定时休眠", "sleepSchedule", CAPABILITY);
  if (target.reason) return target;
  const value = target.capabilities.sleepScheduleValue;
  if (scheduleProblem(value)) return { reason: "设备返回的计划无效，请重新连接设备。" };
  return {
    ...target,
    statutoryWorkdays: target.capabilities.sleepWorkCalendar === WORK_CALENDAR,
    value: { enabled: value.enabled, repeat: value.repeat, sleepMinute: value.sleepMinute, wakeMinute: value.wakeMinute },
  };
}

// A USB wake spans two editor instances. Keep the original editor while the
// native command owns the transition, then only attest to its actual readback.
export function sleepWakeView(live, wake) {
  if (!wake) return { target: live };
  const original = !live.boardDeviceId || live.boardDeviceId === wake.target.boardDeviceId;
  if (wake.pending) {
    return {
      target: original ? wake.target : live,
      pending: true,
      temporary: wake.temporary,
      status: !original ? "正在等待原设备确认，请稍候…"
        : wake.temporary ? "正在临时唤醒原设备，等待重新连接…"
        : wake.next.enabled ? "正在唤醒原设备并保存新计划…"
        : "正在唤醒原设备并关闭定时休眠…",
    };
  }
  if (!original || live.wifi || (live.sleeping && live.key !== wake.target.key)) return { target: live };
  if (wake.temporary) {
    if (wake.error) return { target: live, error: wake.error };
    if (live.key === wake.target.key) {
      return { target: live, refreshing: true, status: "设备已唤醒，正在刷新设置…" };
    }
    if (!live.value || live.bootId === wake.target.bootId || live.connectionId === wake.target.connectionId) {
      return { target: live };
    }
    return { target: live, status: "设备已临时唤醒，未修改定时计划。若仍在休眠时段，约 1 分钟后将再次休眠。" };
  }
  if (wake.error) {
    // Restore only an unsaved draft, on the original USB board and unchanged
    // plan. Never send it on a heartbeat or switch to a Wi-Fi peer.
    const canRestore = live.boardDeviceId === wake.target.boardDeviceId && !live.sleeping
      && live.bootId !== wake.target.bootId && live.connectionId !== wake.target.connectionId
      && sameSchedule(live.value, wake.target.value);
    return { target: live, error: wake.error, retry: canRestore ? wake.next : null };
  }
  const refreshing = live.key === wake.target.key;
  if (!refreshing && !sameSchedule(live.value, wake.next)) return { target: live };
  return {
    target: refreshing ? { ...live, value: wake.next } : live,
    refreshing,
    status: wake.next.enabled
      ? "新计划已保存并生效。若仍在休眠时段，设备会再次休眠，R378 固件约需 60 秒。"
      : "设备已唤醒，定时休眠已关闭。",
  };
}

function sleepIdentity(target) {
  if (!target.sleeping || target.reason || !Number.isSafeInteger(target.wakeUtcMs) || target.wakeUtcMs <= Date.now()) {
    throw new Error(target.reason || "休眠信息已过期，请等待设备重新连接。");
  }
  return {
    expectedBoardDeviceId: target.boardDeviceId, expectedConnectionId: target.connectionId,
    expectedBootId: target.bootId,
  };
}

export function showTemporaryWake({ target, refreshing, pending, temporary }, dirty) {
  return Boolean(target.sleeping && !target.reason && !dirty && !refreshing && (!pending || temporary));
}

export async function wakeTemporarily(invoke, target) {
  const reply = await invoke("usb_wake_sleeping_device", sleepIdentity(target));
  if (reply !== true) throw new Error("未确认原设备重新连接，请检查 USB 连接。");
}

export async function saveSleepSchedule(invoke, target, value) {
  const problem = target.reason || scheduleProblem(value);
  if (problem) throw new Error(problem);
  const { enabled, repeat, sleepMinute, wakeMinute } = value;
  const settings = { enabled, repeat, sleepMinute, wakeMinute };
  let reply;
  if (target.sleeping) {
    const identity = sleepIdentity(target);
    if (!enabled && !sameSchedule({ ...settings, enabled: true }, target.value)) {
      throw new Error("关闭定时休眠时不能同时更改原计划。");
    }
    if (sameSchedule(settings, target.value)) throw new Error("定时计划没有更改。");
    reply = enabled
      ? await invoke("usb_wake_and_set_sleep_schedule", { ...identity, ...settings })
      : await invoke("usb_wake_and_disable_sleep", identity);
  } else {
    reply = await writeDeviceSetting(invoke, target, "usb_set_sleep_schedule", "setSleepSchedule", settings);
  }
  // USB normally returns just the verified fields. An explicit negative
  // receipt must never count as success even when it echoes those fields.
  if (!sameSchedule(reply, settings) || reply.ok === false || reply.persisted === false) {
    throw new Error("设备未确认保存，请重新连接后核对休眠设置。");
  }
  return settings;
}
