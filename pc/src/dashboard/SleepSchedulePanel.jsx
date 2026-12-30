import React, { useId, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ArrowRight, Moon, Sunrise } from "lucide-react";
import DeviceSettingActions from "./DeviceSettingActions.jsx";
import { useSettingDraft, useSettingReadback } from "./use-setting-draft.js";
import Button from "../shell/Button.jsx";
import Card from "../shell/Card.jsx";
import Switch from "../shell/Switch.jsx";
import { useExitProtection } from "../lib/exit-protection.js";
import {
  formatTimeEntry, sameSchedule, saveSleepSchedule, scheduleFields,
  scheduleFromFields, scheduleProblem, scheduleRetry, showTemporaryWake,
  sleepScheduleError, sleepScheduleTarget, sleepWakeView, wakeTemporarily,
} from "./sleep-schedule.js";
import "./sleep-schedule.css";

const SLEEP_LABEL = "休眠时间（上一天）";
const WAKE_LABEL = "开启时间（下一天）";

export default function SleepSchedulePanel({ usb, wifi }) {
  const live = sleepScheduleTarget(usb, wifi);
  const [wake, setWake] = useState(null);
  const saving = useRef(false);
  const view = sleepWakeView(live, wake);
  const { target } = view;
  const drafts = useSettingDraft(target, "定时休眠设置尚未保存");
  // A receipt or recovered draft belongs only to the first USB reconnect.
  useLayoutEffect(() => {
    if (!wake || wake.pending || live.key === wake.target.key) return;
    if (wake.reconnectedKey && live.key !== wake.reconnectedKey) setWake(null);
    else if (!wake.reconnectedKey && live.key) {
      if (live.wifi || live.sleeping || live.boardDeviceId !== wake.target.boardDeviceId) setWake(null);
      else setWake({ ...wake, reconnectedKey: live.key });
    }
  }, [wake, live.key, live.boardDeviceId, live.sleeping, live.wifi]);
  useExitProtection(view.pending ? view.status : "");
  return <div id="device-settings-sleep" tabIndex={-1}>
    {target.value
      ? <ScheduleEditor key={target.key} view={view} drafts={drafts} setWake={setWake} saving={saving} />
      : <Card title="定时休眠" subtitle="未读取到设备的定时休眠设置，无法确认是否已关闭。">
          <div className="device-setting-actions">
            {view.error && <p role="alert">{view.error}</p>}
            <p role="status">{target.reason}</p>
          </div>
        </Card>}
  </div>;
}

function ScheduleTimeInput({ label, value, disabled, onChange }) {
  return <input className="ui-control" type="text" inputMode="numeric" autoComplete="off"
    placeholder="HH:MM" aria-label={label} title="连续输入四位数字，例如 2000 或 0900"
    value={value} disabled={disabled}
    onFocus={event => event.currentTarget.select()}
    onMouseDown={event => {
      // Keep the first click from collapsing the selection in WebKit.
      // Subsequent clicks and drag selection still edit individual digits.
      const input = event.currentTarget;
      if (event.button === 0 && !disabled && input.ownerDocument.activeElement !== input) {
        event.preventDefault();
        input.focus();
        input.select();
      }
    }}
    onChange={event => onChange(formatTimeEntry(event.currentTarget.value))} />;
}

function ScheduleEditor({ view, drafts, setWake, saving }) {
  const { target, pending: waking } = view;
  const { reason } = target;
  const repeatId = useId();
  // Online drafts survive a route change within one boot. A sleeping edit
  // belongs to one USB notice only and must not use the live-route preflight.
  const [sleepDraft, setSleepDraft] = useState(null);
  const { entry, update } = target.sleeping ? { entry: sleepDraft, update: setSleepDraft } : drafts;
  const { saved, confirm, checking, readError, retry: retryRead, checkBeforeWrite } =
    useSettingReadback(target, drafts.entry, sleepScheduleTarget, sameSchedule);
  const [pending, setPending] = useState(false);
  const [editingTime, setEditingTime] = useState(false);
  const [failure, setFailure] = useState(null);
  const requestRef = useRef(null);
  const lastWrite = useRef(null);
  useLayoutEffect(() => () => requestRef.current?.abort(), []);

  const matches = entry && sameSchedule(scheduleFromFields(entry.fields), saved);
  const conflict = entry && !checking && !readError && !matches && !sameSchedule(entry.baseline, saved);
  const fields = entry && !checking && !readError && !conflict
    ? entry.fields : scheduleFields(view.retry?.enabled ? view.retry : saved);
  const plan = scheduleFromFields(fields);
  const dirty = entry ? !matches : !sameSchedule(plan, saved);
  const retry = scheduleRetry(failure?.plan || view.retry, plan, saved);
  const problem = reason ? "" : scheduleProblem(plan);
  // An acknowledged wake has consumed this notice even if the new USB snapshot is late.
  const disabled = Boolean(reason || conflict || checking || readError || pending || waking || view.refreshing);
  const readOnly = disabled || !plan.enabled;
  const canWake = showTemporaryWake(view, dirty);
  useExitProtection(pending && !target.sleeping ? "正在保存定时休眠设置" : dirty ? "定时休眠设置尚未保存" : "");
  useLayoutEffect(() => {
    if (matches && !checking && !readError) update(null);
  }, [matches, checking, readError]);

  function edit(next) {
    // The user may still discard a conflicting draft or explicitly rebase it.
    if (pending || waking || view.refreshing || saving.current) return;
    setWake(null);
    update(next && !sameSchedule(scheduleFromFields(next), saved) ? { baseline: saved, fields: next } : null);
    setFailure(null);
  }

  async function wakeOnly() {
    if (!canWake || disabled || saving.current) return;
    saving.current = true;
    const request = { target, temporary: true };
    setWake({ ...request, pending: true });
    setFailure(null);
    try {
      await wakeTemporarily(invoke, target);
      setWake(request);
    } catch (err) {
      setWake({ ...request, error: sleepScheduleError(err) });
    } finally {
      saving.current = false;
    }
  }

  async function save(next = plan) {
    if (disabled || saving.current || (sameSchedule(next, saved) && !sameSchedule(next, retry)) || scheduleProblem(next)) return;
    const controller = new AbortController();
    requestRef.current = controller;
    saving.current = true;
    const request = { target, next };
    setWake(target.sleeping ? { ...request, pending: true } : null);
    setPending(true);
    setFailure(null);
    try {
      if (!target.sleeping) await checkBeforeWrite(controller.signal);
      if (controller.signal.aborted) return;
      const result = await saveSleepSchedule(invoke, target, next);
      if (target.sleeping) setWake({ target, next: result });
      if (controller.signal.aborted) return;
      lastWrite.current = result;
      confirm(result);
      update(null);
    } catch (err) {
      const message = sleepScheduleError(err);
      if (target.sleeping) setWake({ ...request, pending: false, error: message });
      if (!controller.signal.aborted) setFailure({ message, plan: next });
    } finally {
      saving.current = false;
      if (!controller.signal.aborted) {
        requestRef.current = null;
        setPending(false);
      }
    }
  }

  function toggle(enabled) {
    if (disabled || saving.current) return;
    if (enabled) return edit({ ...fields, enabled: true });
    // Disable immediately using the last confirmed hours. If the user simply
    // cancelled an unsaved enable, there is nothing to write.
    edit(null);
    if (saved.enabled) void save({ ...saved, enabled: false });
  }

  const incomplete = editingTime && [fields.sleep, fields.wake].some(
    text => /^\d{0,3}$|^\d{1,2}:\d?$/.test(text),
  );
  const error = readError || failure?.message || view.error;
  function statusText() {
    if (waking) return view.status;
    if (pending) return "正在等待设备确认…";
    if (checking) return "正在核对设备的定时休眠设置…";
    if (conflict) return `设备设置已变化。当前显示设备时间，草稿为${entry.fields.repeat === "daily" ? "每天" : "工作日"} ${entry.fields.wake || "未填写"} 至 ${entry.fields.sleep || "未填写"}。可继续编辑草稿，或撤销草稿使用设备设置。`;
    if (error || reason) return error || reason;
    if (view.status) return view.status;
    if (incomplete) return "连续输入四位数字，例如 2000 表示 20:00，0900 表示 09:00。";
    if (problem) return problem;
    if (target.sleeping && !dirty) return "临时唤醒不修改计划，若仍在休眠时段，约 60 秒后将再次休眠。编辑后保存时将先唤醒设备，新计划写入后立即生效。";
    if (target.sleeping) return "保存时将先唤醒设备，新计划写入后立即生效。若仍在休眠时段，设备会再次休眠，R378 固件约需 60 秒。";
    if (dirty) return "尚未保存。写入后立即按新计划运行，若处于休眠时段，设备将自动休眠。";
    if (!plan.enabled) return "定时休眠已关闭。";
    return saved === lastWrite.current ? "计划已保存到设备，校时后自动执行。" : "设备已启用定时休眠，校时后自动执行。";
  }
  return <Card title="定时休眠" subtitle="设备按当地时间休眠和开启，请保持供电。深度休眠时，独立供电的背光可能仍亮。保持原 USB 连接，支持唤醒的设备可在休眠时修改计划或关闭定时休眠。"
    actions={<>
      {canWake && <Button size="small" disabled={disabled} loading={view.temporary}
        loadingLabel="唤醒中…" onClick={wakeOnly}>临时唤醒</Button>}
      <Switch ariaLabel="定时休眠" checked={plan.enabled} disabled={disabled}
        label={plan.enabled && !saved.enabled ? "待保存" : ""}
        onCheckedChange={toggle} />
    </>}>
    <div className="sleep-schedule" role="group" aria-label="重复方式">
      <span>重复</span>
      {["daily", "weekdays"].map(mode =>
        <label key={mode} className="sleep-schedule__mode">
          <input type="radio" name={repeatId} value={mode}
            checked={plan.repeat === mode} disabled={readOnly}
            onChange={() => edit({ ...fields, repeat: mode })} />
          {mode === "daily" ? "每天" : target.statutoryWorkdays ? "法定工作日" : "周一至周五"}
        </label>)}
      {target.sleeping && !dirty && !view.refreshing && <span className="sleep-schedule__hint">设备休眠前的计划</span>}
      <span className="sleep-schedule__hint">
        {plan.repeat === "daily" && "休眠后，次日自动开启。"}
        {plan.repeat === "weekdays" && target.statutoryWorkdays &&
          "按中国大陆 2025–2027 年安排，法定节假日休息，调休补班日开启。其他年份按周一至周五执行。"}
        {!target.statutoryWorkdays && "升级固件后可按法定工作日和调休安排自动开启。"}
      </span>
    </div>
    <div className="sleep-schedule sleep-schedule--times" onFocus={() => setEditingTime(true)} onBlur={() => setEditingTime(false)}>
      <label className="sleep-schedule__field">
        <Moon size={16} aria-hidden="true" />
        {SLEEP_LABEL}
        <ScheduleTimeInput label={SLEEP_LABEL} value={fields.sleep} disabled={readOnly}
          onChange={sleep => edit({ ...fields, sleep })} />
      </label>
      <ArrowRight className="sleep-schedule__arrow" size={16} aria-hidden="true" />
      <label className="sleep-schedule__field">
        <Sunrise size={16} aria-hidden="true" />
        {WAKE_LABEL}
        <ScheduleTimeInput label={WAKE_LABEL} value={fields.wake} disabled={readOnly}
          onChange={wake => edit({ ...fields, wake })} />
      </label>
    </div>
    {readError && <Button size="small" onClick={retryRead}>重新核对</Button>}
    {conflict && <Button size="small" onClick={() => edit(entry.fields)}>继续编辑草稿</Button>}
    <DeviceSettingActions status={statusText()} alert={Boolean(conflict || error || (problem && !incomplete))} pending={pending || (waking && !view.temporary)}
      dirty={dirty && !checking} blocked={Boolean(disabled || problem)} onUndo={() => edit(null)}
      retryLabel={retry && (retry.enabled ? "重新保存" : "重试关闭")} onSave={() => save(retry || plan)} />
  </Card>;
}
