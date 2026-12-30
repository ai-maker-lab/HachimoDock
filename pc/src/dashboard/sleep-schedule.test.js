import test from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { buildSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import {
  formatMinute, formatTimeEntry, parseMinute, saveSleepSchedule, scheduleFields,
  scheduleFromFields, scheduleProblem, scheduleRetry, showTemporaryWake,
  sleepScheduleError, sleepScheduleTarget, sleepWakeView, wakeTemporarily,
} from "./sleep-schedule.js";
import { normalizeUsbStatusPayload, pairedWifiTarget, usbStatusSnapshotsEqual } from "../shell/DeviceContext.pure.js";

const defaults = { enabled: false, repeat: "daily", sleepMinute: 1140, wakeMinute: 540 };
const schedule = { enabled: true, repeat: "weekdays", sleepMinute: 1375, wakeMinute: 360 };
const device = { boardDeviceId: "p4-1234567890ab", bootId: "0123456789abcdef" };
const capabilities = { sleepSchedule: "p4-sleep-schedule-v1", sleepScheduleValue: defaults };
const usb = normalizeUsbStatusPayload({
  connected: true, transport: "usb", ...device, capabilities, connectionId: "9007199254740993",
});
const wifi = pairedWifiTarget({
  ...device, wifiConnected: true, panelControl: true, controlTrusted: true, componentBundle: true,
  componentTarget: { ...device, association: 12, capabilities },
});
// The last online board and the paired Wi-Fi target can both differ from the sleeping board.
const notice = {
  ...schedule, boardDeviceId: "p4-abcdef012345", bootId: "fedcba9876543210",
  connectionId: "18446744073709551615", wakeUtcMs: Date.now() + 3_600_000, canWake: true,
};
const sleepingUsb = sleepWake => normalizeUsbStatusPayload({
  ...usb, connected: false, scanState: "sleeping", sleepWake,
});

function createPanelRenderer() {
  const require = createRequire(import.meta.url);
  const bundle = buildSync({
    entryPoints: [fileURLToPath(new URL("./SleepSchedulePanel.jsx", import.meta.url))],
    bundle: true, write: false, platform: "node", format: "cjs", packages: "external", loader: { ".css": "empty" },
  });
  const module = { exports: {} };
  runInNewContext(bundle.outputFiles[0].text, {
    module, exports: module.exports,
    require: id => id === "react" ? { ...React, useLayoutEffect: React.useEffect } : require(id),
  });
  return props => renderToStaticMarkup(React.createElement(module.exports.default, props));
}
const render = createPanelRenderer();

test("the panel displays sleep → wake in tab order with the original minute bindings", () => {
  const daily = render({ wifi });
  assert.match(daily, /定时休眠已关闭。/);
  assert.doesNotMatch(daily, /无法确认是否已关闭/);
  assert.match(daily, /aria-label="休眠时间（上一天）"[^>]*value="19:00".*sleep-schedule__arrow.*aria-label="开启时间（下一天）"[^>]*value="09:00"/);
  assert.match(daily, /休眠时间（上一天）<input.*sleep-schedule__arrow.*开启时间（下一天）<input/);
  assert.match(daily, /次日自动开启/);
  const weekdays = render({ usb: { ...usb, capabilities: { ...capabilities, sleepScheduleValue: schedule } } });
  assert.match(weekdays, /aria-label="休眠时间（上一天）"[^>]*value="22:55".*aria-label="开启时间（下一天）"[^>]*value="06:00"/);
  assert.match(weekdays, /<input(?=[^>]*value="weekdays")[^>]*checked=""[^>]*\/>周一至周五/);
  assert.match(weekdays, /升级固件后.*法定工作日和调休/);
  assert.doesNotMatch(weekdays, /周五休眠后|<input[^>]*disabled/);
});

test("the calendar advertised by the current board controls the weekdays label over USB and LAN", () => {
  const preset = { enabled: false, repeat: "weekdays", sleepMinute: 1200, wakeMinute: 540 };
  const caps = { ...capabilities, sleepWorkCalendar: "cn-2025-2027-v1", sleepScheduleValue: preset };
  const lan = { ...wifi, componentTarget: { ...wifi.componentTarget, capabilities: caps } };
  for (const props of [{ usb: { ...usb, capabilities: caps } }, { wifi: lan }]) {
    const html = render(props);
    assert.match(html, /定时休眠已关闭/);
    assert.match(html, /aria-label="休眠时间（上一天）"[^>]*value="20:00".*aria-label="开启时间（下一天）"[^>]*value="09:00"/);
    assert.match(html, /<input(?=[^>]*value="weekdays")[^>]*checked=""[^>]*\/>法定工作日/);
    assert.match(html, /中国大陆.*2025–2027.*法定节假日休息.*调休补班日开启.*其他年份按周一至周五/);
    assert.doesNotMatch(html, /升级固件后|周五休眠后/);
    assert.deepEqual(sleepScheduleTarget(props.usb, props.wifi).value, preset);
  }
  const original = render({ usb: { ...usb, capabilities: { ...caps, sleepScheduleValue: defaults } } });
  assert.match(original, /<input(?=[^>]*value="daily")[^>]*checked=""[^>]*\/>每天/);
  assert.match(original, /aria-label="休眠时间（上一天）"[^>]*value="19:00"/);
  assert.match(original, /次日自动开启/);
  assert.doesNotMatch(original, /调休补班日开启/);
  for (const sleepWorkCalendar of [null, false, "cn-2025-2027-v2", undefined]) {
    const legacy = render({ usb: { ...usb, capabilities: { ...caps, sleepWorkCalendar } }, wifi: lan });
    assert.match(legacy, /\/>周一至周五/);
    assert.match(legacy, /升级固件后/);
  }
});

test("sleeping boards use their own calendar and keep the same weekdays write protocol", async () => {
  const calendar = "cn-2025-2027-v1";
  const sleeping = sleepingUsb({ ...notice, sleepWorkCalendar: calendar, restored: true });
  const html = render({ usb: sleeping, wifi });
  assert.match(html, /\/>法定工作日/);
  assert.match(html, /临时唤醒/);
  assert.doesNotMatch(html, /升级固件后|周五休眠后|<input[^>]*disabled/);
  const target = sleepScheduleTarget(sleeping, wifi);
  assert.deepEqual(target.value, schedule);
  const next = { ...schedule, sleepMinute: 1200 };
  const calls = [];
  await saveSleepSchedule(async (...args) => { calls.push(args); return next; }, target, next);
  assert.deepEqual(calls, [["usb_wake_and_set_sleep_schedule", {
    expectedBoardDeviceId: notice.boardDeviceId, expectedConnectionId: notice.connectionId,
    expectedBootId: notice.bootId, ...next,
  }]]);
  const paired = { ...wifi, componentTarget: { ...wifi.componentTarget,
    capabilities: { ...capabilities, sleepWorkCalendar: calendar } } };
  assert.match(render({ usb: sleepingUsb(notice), wifi: paired }), /\/>周一至周五/);
});

test("an unreadable schedule never shows an off switch, fallback times or save controls", () => {
  for (const [props, hint] of [
    [{}, /请先通过 USB/],
    [{ usb: { ...usb, connected: false, scanState: "probing" } }, /请先通过 USB/],
    [{ usb: { ...usb, capabilities: {} }, wifi }, /请先升级固件/],
    [{ usb: { ...usb, capabilities: { ...capabilities, sleepScheduleValue: null } } }, /请重新连接设备/],
    [{ usb: sleepingUsb({ ...notice, wakeUtcMs: Date.now() - 1000 }), wifi }, /休眠信息已过期/],
  ]) {
    const html = render(props);
    assert.match(html, /未读取到设备的定时休眠设置，无法确认是否已关闭。/);
    assert.match(html, hint);
    assert.doesNotMatch(html, /<input|<button|默认时间预览|定时休眠已关闭|休眠时间|开启时间|自动开启|保存到设备/);
  }
});

test("a valid sleep notice still displays the enabled plan even when wake is unavailable", () => {
  const html = render({ usb: sleepingUsb({ ...notice, canWake: false }), wifi });
  assert.match(html, /role="switch"[^>]*disabled=""[^>]*checked=""/);
  assert.match(html, /aria-label="休眠时间（上一天）"[^>]*value="22:55".*aria-label="开启时间（下一天）"[^>]*value="06:00"/);
  assert.match(html, /当前连接暂时不能唤醒/);
  assert.equal((html.match(/<input[^>]*disabled=""/g) || []).length, 5);
  assert.doesNotMatch(html, /默认时间预览|定时休眠已关闭|无法确认是否已关闭|临时唤醒/);
});

test("a wakeable sleeping device offers time and repeat edits before a single save", () => {
  const html = render({ usb: sleepingUsb(notice), wifi });
  assert.equal((html.match(/<input/g) || []).length, 5);
  assert.doesNotMatch(html, /<input[^>]*disabled/);
  assert.match(html, /保存时将先唤醒设备.*立即生效/);
  assert.match(html, /临时唤醒不修改计划.*60 秒/);
  assert.match(html, /<button[^>]*><span[^>]*>临时唤醒<\/span>/);
  assert.match(html, /<button[^>]*disabled[^>]*>.*保存到设备/);
});

test("temporary wake calls only the pinned USB wake and verifies a fresh connection without a plan write", async () => {
  const target = sleepScheduleTarget(sleepingUsb(notice), wifi);
  const calls = [];
  await wakeTemporarily(async (...args) => { calls.push(args); return true; }, target);
  assert.deepEqual(calls, [["usb_wake_sleeping_device", {
    expectedBoardDeviceId: notice.boardDeviceId, expectedConnectionId: notice.connectionId,
    expectedBootId: notice.bootId,
  }]]);
  assert.deepEqual(target.value, schedule);
  for (const reply of [null, false, { ok: true }, schedule]) {
    await assert.rejects(wakeTemporarily(async () => reply, target), /未确认原设备/);
  }
  for (const blocked of [sleepScheduleTarget(), sleepScheduleTarget(usb), sleepScheduleTarget(null, wifi),
    sleepScheduleTarget(sleepingUsb({ ...notice, canWake: false }), wifi),
    { ...target, wakeUtcMs: Date.now() - 1000 }]) {
    await assert.rejects(wakeTemporarily(assert.fail, blocked), /连接|唤醒|过期/);
  }
});

test("temporary wake hides on edits, locks during reboot, and cannot claim another device's status", () => {
  const target = sleepScheduleTarget(sleepingUsb(notice));
  const wake = { target, temporary: true };
  const fresh = sleepScheduleTarget({ ...usb, boardDeviceId: notice.boardDeviceId,
    capabilities: { ...capabilities, sleepScheduleValue: schedule } });
  assert.equal(showTemporaryWake({ target }, false), true);
  assert.equal(showTemporaryWake({ target }, true), false);
  assert.equal(showTemporaryWake({ target, pending: true }, false), false);
  const waiting = sleepWakeView(sleepScheduleTarget(), { ...wake, pending: true });
  assert.equal(waiting.pending, true);
  assert.match(waiting.status, /临时唤醒原设备/);
  assert.equal(showTemporaryWake(sleepWakeView(target, wake), false), false);
  assert.equal(sleepWakeView(target, wake).refreshing, true);
  const result = sleepWakeView(fresh, wake);
  assert.match(result.status, /已临时唤醒.*未修改定时计划.*1 分钟/);
  assert.equal(result.target, fresh);
  const failure = sleepWakeView(fresh, { ...wake, error: "设备正忙" });
  assert.equal(failure.error, "设备正忙");
  assert.equal(failure.retry, undefined);
  for (const other of [sleepScheduleTarget(usb), sleepScheduleTarget(null, wifi), sleepScheduleTarget()]) {
    assert.deepEqual(sleepWakeView(other, wake), { target: other });
  }
});

test("old USB and Wi-Fi busy failures are localized without guessing the cause or replaying writes", async () => {
  const legacy = "device busy; sleep schedule was not changed";
  const reason = "设备正在同步组件，定时休眠设置未更改。请稍后重试。";
  for (const target of [sleepScheduleTarget(usb), sleepScheduleTarget(null, wifi)]) {
    let calls = 0;
    for (const error of [legacy, new Error(legacy), { code: "device_busy" }, { error: legacy }]) {
      await assert.rejects(saveSleepSchedule(async () => { calls++; throw error; }, target, schedule), err => {
        assert.equal(sleepScheduleError(err), "设备正忙，定时休眠设置未更改。请稍后重试。");
        return true;
      });
    }
    assert.equal(calls, 4);
    assert.deepEqual(target.value, defaults);
  }
  assert.equal(sleepScheduleError(reason), reason);
  assert.equal(sleepScheduleError(new Error(reason)), reason);
  assert.match(sleepScheduleError("device response timed out for system/sleep-schedule"), /未收到设备确认/);
});

test("retry keeps the failed draft across heartbeats and never disables a changed schedule", () => {
  const disabled = { ...schedule, enabled: false };
  assert.equal(scheduleRetry(null, schedule, defaults), null);
  assert.deepEqual(scheduleRetry(schedule, schedule, defaults), schedule);
  assert.deepEqual(scheduleRetry(schedule, schedule, { ...schedule }), schedule);
  assert.equal(scheduleRetry(schedule, { ...schedule, wakeMinute: 400 }, defaults), null);
  assert.deepEqual(scheduleRetry(disabled, schedule, schedule), disabled);
  assert.equal(scheduleRetry(disabled, schedule, { ...schedule, sleepMinute: 1350 }), null);
  assert.equal(scheduleRetry(disabled, schedule, { ...schedule, repeat: "daily" }), null);
});

test("one HHMM input accepts continuous digits, a colon or full-width pasted times", () => {
  for (let minute = 0; minute < 1440; minute++) {
    const hhmm = formatMinute(minute);
    const typed = [...hhmm.replace(":", "")].reduce((value, digit) => formatTimeEntry(value + digit), "");
    assert.equal(typed, hhmm);
    assert.equal(formatTimeEntry(hhmm), hhmm);
  }
  assert.equal(formatTimeEntry(" ０８：３０ "), "08:30");
  assert.equal(formatTimeEntry("8:30"), "08:30");
  assert.equal(formatTimeEntry("１６３０"), "16:30");
  assert.deepEqual(scheduleFromFields(scheduleFields(schedule)), schedule);
});

test("incomplete or invalid time edits survive editing the other field but cannot be saved", async () => {
  for (const raw of ["", "0", "08", "083", "08:", "08:3", "2400", "1260", "12345", "8x30", "08:30:12"]) {
    const fields = { ...scheduleFields(schedule), wake: formatTimeEntry(raw), sleep: formatTimeEntry("1630") };
    assert.equal(fields.wake, formatTimeEntry(raw));
    const invalid = scheduleFromFields(fields);
    assert.equal(invalid.wakeMinute, null);
    assert.equal(invalid.sleepMinute, 990);
    await assert.rejects(saveSleepSchedule(assert.fail, sleepScheduleTarget(usb), invalid), /填写/);
  }
});

test("only same-day intervals with a strictly earlier start are accepted", () => {
  for (let i = 0; i < 1440; i++) assert.equal(parseMinute(formatMinute(i)), i);
  assert.equal(parseMinute("00:00:00"), 0);
  for (const text of ["", "24:00", "-1:10", "23:60", "10:52:30", 0, null]) assert.equal(parseMinute(text), null);
  assert.equal(formatMinute(defaults.wakeMinute), "09:00");
  assert.equal(formatMinute(defaults.sleepMinute), "19:00");
  assert.equal(scheduleProblem(defaults), "");
  assert.equal(scheduleProblem(schedule), "");
  assert.equal(scheduleProblem({ ...schedule, wakeMinute: 0, sleepMinute: 1439 }), "");
  assert.match(scheduleProblem({ ...schedule, wakeMinute: schedule.sleepMinute }), /早于/);
  assert.match(scheduleProblem({ ...schedule, wakeMinute: 1381 }), /早于/);
});

test("malformed settings are never shown as defaults or written to the board", async () => {
  for (const change of [{ repeat: "weekend" }, { repeat: null }, { sleepMinute: null }, { wakeMinute: -1 }, { sleepMinute: 1440 }, { enabled: 0 },
    { enabled: "false" }, { wakeMinute: 1.5 }, { sleepMinute: "123" }, { wakeMinute: 1140 }]) {
    const invalid = { ...defaults, ...change };
    const target = sleepScheduleTarget({ ...usb, capabilities: { ...capabilities, sleepScheduleValue: invalid } });
    assert.match(target.reason, /计划无效/);
    assert.equal(target.value, undefined);
    await assert.rejects(saveSleepSchedule(assert.fail, sleepScheduleTarget(usb), invalid), /填写|早于|重复/);
  }
});

test("an unsupported or unverified direct connection never falls through to another device", async () => {
  const blocked = [
    sleepScheduleTarget(null, null),
    sleepScheduleTarget({ ...usb, transport: "ble" }, wifi),
    sleepScheduleTarget({ ...usb, capabilities: {} }, wifi),
    sleepScheduleTarget({ ...usb, boardDeviceId: "" }, wifi),
    sleepScheduleTarget({ ...usb, bootId: "" }, wifi),
    sleepScheduleTarget({ ...usb, boardWedged: true }, wifi),
    sleepScheduleTarget({ ...usb, connectionId: "" }, wifi),
    sleepScheduleTarget({ ...usb, connectionId: 9007199254740992 }, wifi),
    ...[{ wifiConnected: false }, { usbActive: true }, { controlTrusted: false }, { componentTarget: null },
      { panelControl: false }, { bootId: "1123456789abcdef" }, { boardDeviceId: "p4-aaaaaaaabbbb" }]
      .map(change => sleepScheduleTarget(null, { ...wifi, ...change })),
  ];
  for (const target of blocked) {
    assert.ok(target.reason);
    await assert.rejects(saveSleepSchedule(assert.fail, target, schedule), { message: target.reason });
  }
});

test("USB binds board, boot and precise connection id and requires matching readback", async () => {
  const target = sleepScheduleTarget(usb, wifi);
  assert.deepEqual(target.value, defaults);
  for (const change of [{ connectionId: "9007199254740992" }, { bootId: "f123456789abcdef" }, { boardDeviceId: "other" }]) {
    assert.notEqual(sleepScheduleTarget({ ...usb, ...change }).key, target.key);
  }
  const calls = [];
  const result = await saveSleepSchedule(async (...args) => { calls.push(args); return schedule; }, target, schedule);
  assert.deepEqual(calls, [["usb_set_sleep_schedule", { ...schedule, expectedBoardDeviceId: device.boardDeviceId,
    expectedConnectionId: "9007199254740993", expectedBootId: device.bootId }]]);
  assert.deepEqual(result, schedule);
  for (const reply of [null, { ok: true }, defaults, { ...schedule, sleepMinute: 1 }, { ...schedule, repeat: "daily" },
    { ...schedule, ok: false }, { ...schedule, persisted: false }]) {
    await assert.rejects(saveSleepSchedule(async () => reply, target, schedule), /未确认/);
  }
});

test("Wi-Fi binds the trusted boot, validates persistence and supports disabling", async () => {
  const target = sleepScheduleTarget(null, wifi);
  assert.notEqual(target.key, sleepScheduleTarget(usb).key);
  const disabled = { ...schedule, enabled: false };
  const ack = { ...device, ...disabled, ok: true, persisted: true };
  const calls = [];
  const result = await saveSleepSchedule(async (...args) => { calls.push(args); return ack; }, target, disabled);
  assert.deepEqual(calls, [["lan_panel_control", { boardDeviceId: device.boardDeviceId, expectedBootId: device.bootId,
    operation: "setSleepSchedule", ...disabled }]]);
  assert.deepEqual(result, disabled);
  for (const change of [{ ok: false }, { persisted: false }, { wakeMinute: "360" }, { repeat: "daily" },
    { boardDeviceId: "other" }, { bootId: "1123456789abcdef" }]) {
    await assert.rejects(saveSleepSchedule(async () => ({ ...ack, ...change }), target, disabled), /未确认/);
  }
});

test("sleep notices survive offline snapshots, trigger updates and disappear on disconnect or reconnect", () => {
  const sleeping = sleepingUsb(notice);
  assert.deepEqual(sleeping.sleepWake, notice);
  assert.equal(sleeping.boardDeviceId, "");
  assert.equal(sleeping.connectionId, "");
  assert.equal(sleeping.bootId, "");
  assert.equal(usbStatusSnapshotsEqual(sleeping, sleepingUsb({ ...notice })), true);
  for (const change of [{ canWake: false }, { wakeUtcMs: notice.wakeUtcMs + 1 },
    { sleepMinute: 1200 }, { connectionId: "18446744073709551614" }]) {
    assert.equal(usbStatusSnapshotsEqual(sleeping, sleepingUsb({ ...notice, ...change })), false);
  }
  const offline = normalizeUsbStatusPayload({ ...sleeping, scanState: "missing" });
  const online = normalizeUsbStatusPayload({ ...usb, scanState: "sleeping", sleepWake: notice });
  for (const status of [offline, online]) {
    assert.equal(status.sleepWake, undefined);
    assert.equal(usbStatusSnapshotsEqual(sleeping, status), false);
  }
  assert.ok(sleepScheduleTarget(offline).reason);
  assert.equal(sleepScheduleTarget(online, wifi).key, sleepScheduleTarget(usb).key);
});

test("wake and disable pins the sleeping board, boot and exact u64 connection despite a paired Wi-Fi peer", async () => {
  const target = sleepScheduleTarget(sleepingUsb(notice), wifi);
  assert.equal(target.sleeping, true);
  assert.deepEqual(target.value, schedule);
  for (const change of [{ boardDeviceId: device.boardDeviceId }, { bootId: device.bootId },
    { connectionId: "18446744073709551614" }]) {
    const changed = sleepScheduleTarget(sleepingUsb({ ...notice, ...change }), wifi);
    assert.ok(changed.key);
    assert.notEqual(changed.key, target.key);
  }
  const disabled = { ...schedule, enabled: false };
  const calls = [];
  const result = await saveSleepSchedule(async (...args) => { calls.push(args); return disabled; }, target, disabled);
  assert.deepEqual(calls, [["usb_wake_and_disable_sleep", {
    expectedBoardDeviceId: notice.boardDeviceId, expectedBootId: notice.bootId, expectedConnectionId: notice.connectionId,
  }]]);
  assert.deepEqual(result, disabled);
  assert.deepEqual(target.value, schedule);
});

test("wake and edit submits one pinned USB request without disabling or forwarding unrelated fields", async () => {
  const target = sleepScheduleTarget(sleepingUsb(notice), wifi);
  for (const change of [{ repeat: "daily" }, { sleepMinute: 1315 }, { wakeMinute: 405 }]) {
    const next = { ...schedule, ...change };
    const calls = [];
    const saved = await saveSleepSchedule(async (...args) => { calls.push(args); return next; },
      target, { ...next, boardDeviceId: "other", wakeUtcMs: 0 });
    assert.deepEqual(calls, [["usb_wake_and_set_sleep_schedule", {
      expectedBoardDeviceId: notice.boardDeviceId, expectedConnectionId: notice.connectionId,
      expectedBootId: notice.bootId, ...next,
    }]]);
    assert.deepEqual(saved, next);
    assert.deepEqual(target.value, schedule);
    for (const reply of [null, schedule, { ...next, ok: false }, { ...next, persisted: false },
      { ...next, enabled: false }, { ...next, wakeMinute: String(next.wakeMinute) }]) {
      await assert.rejects(saveSleepSchedule(async () => reply, target, next), /未确认/);
    }
  }
  const changed = { ...schedule, sleepMinute: 1300 };
  await assert.rejects(saveSleepSchedule(assert.fail, { ...target, wakeUtcMs: Date.now() - 1 }, changed), /过期/);
  await assert.rejects(saveSleepSchedule(assert.fail, target, { ...changed, wakeMinute: 1400 }), /早于/);
  await assert.rejects(saveSleepSchedule(assert.fail, target, schedule), /没有更改/);
});

test("the wake view locks across reboot and does not attribute one board's receipt to another", () => {
  const target = sleepScheduleTarget(sleepingUsb(notice));
  const next = { ...schedule, sleepMinute: 1300 };
  const pending = { target, next, pending: true };
  const received = { target, next };
  const failed = { target, next, error: "未收到设备确认" };
  const online = value => sleepScheduleTarget({ ...usb, boardDeviceId: notice.boardDeviceId,
    capabilities: { ...capabilities, sleepScheduleValue: value } });
  for (const live of [target, sleepScheduleTarget(), online(schedule), online(next)]) {
    const waiting = sleepWakeView(live, pending);
    assert.equal(waiting.pending, true);
    assert.equal(waiting.target, target);
    assert.match(waiting.status, /唤醒原设备并保存/);
    assert.equal(sleepWakeView(live, failed).error, failed.error);
  }
  const lateSnapshot = sleepWakeView(target, received);
  assert.equal(lateSnapshot.refreshing, true);
  assert.deepEqual(lateSnapshot.target.value, next);
  assert.match(sleepWakeView(online(next), received).status, /已保存并生效/);
  assert.deepEqual(sleepWakeView(online(schedule), failed).retry, next);
  assert.equal(sleepWakeView(online(next), failed).retry, null);
  assert.equal(sleepWakeView(online(schedule), received).status, undefined);
  const disabled = { ...schedule, enabled: false };
  assert.match(sleepWakeView(online(disabled), { target, next: disabled }).status, /已关闭/);
  for (const other of [sleepScheduleTarget(usb), sleepScheduleTarget(null, wifi)]) {
    const waiting = sleepWakeView(other, pending);
    assert.equal(waiting.pending, true);
    assert.equal(waiting.target, other);
    assert.deepEqual(sleepWakeView(other, received), { target: other });
    assert.deepEqual(sleepWakeView(other, failed), { target: other });
  }
  const laterSleep = sleepScheduleTarget(sleepingUsb({ ...notice, ...next, connectionId: "2" }));
  assert.deepEqual(sleepWakeView(laterSleep, received), { target: laterSleep });
});

test("missing, expired, malformed or unwakeable notices block edits and disabling without Wi-Fi fallback", async () => {
  const disabled = { ...schedule, enabled: false };
  const invalid = [
    { boardDeviceId: "unknown" }, { bootId: "" }, { connectionId: 123 }, { connectionId: "0" },
    { connectionId: "01" }, { connectionId: "18446744073709551616" },
    { wakeUtcMs: Date.now() }, { wakeUtcMs: String(notice.wakeUtcMs) }, { wakeUtcMs: Number.MAX_SAFE_INTEGER + 1 },
    { enabled: false }, { repeat: "weekend" }, { wakeMinute: schedule.sleepMinute },
  ];
  for (const value of [null, ...invalid.map(change => ({ ...notice, ...change }))]) {
    const target = sleepScheduleTarget(sleepingUsb(value), wifi);
    assert.match(target.reason, /过期/);
    assert.equal(target.value, undefined);
    await assert.rejects(saveSleepSchedule(assert.fail, target, disabled), { message: target.reason });
    await assert.rejects(saveSleepSchedule(assert.fail, target, { ...schedule, repeat: "daily" }), { message: target.reason });
  }
  for (const canWake of [false, undefined, "true"]) {
    const target = sleepScheduleTarget(sleepingUsb({ ...notice, canWake }), wifi);
    assert.match(target.reason, /不能唤醒/);
    assert.deepEqual(target.value, schedule);
    await assert.rejects(saveSleepSchedule(assert.fail, target, disabled), { message: target.reason });
    await assert.rejects(saveSleepSchedule(assert.fail, target, { ...schedule, repeat: "daily" }), { message: target.reason });
  }
});

test("disabling a sleeping board preserves the original hours and requires confirmed readback", async () => {
  const target = sleepScheduleTarget(sleepingUsb(notice), wifi);
  const disabled = { ...schedule, enabled: false };
  for (const change of [{ repeat: "daily" }, { wakeMinute: 420 }, { sleepMinute: 1200 }]) {
    await assert.rejects(saveSleepSchedule(assert.fail, target, { ...disabled, ...change }), /不能同时更改/);
  }
  for (const reply of [null, { ok: true }, schedule, defaults, { ...disabled, wakeMinute: "360" }]) {
    await assert.rejects(saveSleepSchedule(async () => reply, target, disabled), /未确认/);
  }
  await assert.rejects(saveSleepSchedule(async () => { throw new Error("wake timeout"); }, target, disabled), /wake timeout/);
  assert.deepEqual(target.value, schedule);
});
