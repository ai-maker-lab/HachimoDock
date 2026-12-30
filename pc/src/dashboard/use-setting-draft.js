// Keep unsaved fields in the settings page only. A connection owns all IPC
// and acknowledgements, while a board + boot owns the user's draft.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useExitProtection } from "../lib/exit-protection.js";
import { normalizeUsbStatusPayload, pairedWifiTarget } from "../shell/DeviceContext.pure.js";
import { boundedLanRead } from "./lanAgentPairing.js";

export function useSettingDraft(target, warning) {
  const [entries, setEntries] = useState(() => new Map());
  const { boardDeviceId: board, bootId: boot } = target;
  const current = entries.get(board);
  const available = !!board && !!boot && !target.reason && !target.sleeping;
  useExitProtection(entries.size ? warning : "");
  useLayoutEffect(() => {
    if (!board || !boot) return;
    setEntries(previous => {
      if (!previous.has(board) || previous.get(board).boot === boot) return previous;
      const next = new Map(previous);
      next.delete(board);
      return next;
    });
  }, [board, boot]);

  function update(entry) {
    if (!available) return;
    setEntries(previous => {
      const next = new Map(previous);
      if (entry) next.set(board, { ...entry, boot });
      else next.delete(board);
      return next;
    });
  }
  return { entry: available && current?.boot === boot ? current : null, update };
}

// Both editors can reconnect in one React commit. Share only that turn's
// read. A later reconnect and every explicit write get an independent check.
const restoring = new Map();
function restoreSnapshot(target) {
  if (!restoring.has(target.key)) {
    restoring.set(target.key, invoke("device_connection_snapshot", { refreshWifi: !!target.wifi }));
    queueMicrotask(() => restoring.delete(target.key));
  }
  return restoring.get(target.key);
}

// Re-read the native route rather than treating an old paired LAN status or
// last known USB connection as authority. Wi-Fi target keys include association.
async function readSetting(target, resolve, restoringDraft = false) {
  const wifi = !!target.wifi;
  const request = restoringDraft ? restoreSnapshot(target) : invoke("device_connection_snapshot", { refreshWifi: wifi });
  const snapshot = await boundedLanRead(request,
    "设备设置核对超时，未写入设备。");
  const route = snapshot?.route;
  const live = wifi ? resolve(null, pairedWifiTarget(snapshot?.lan?.status))
    : resolve(normalizeUsbStatusPayload(snapshot?.direct));
  if (!target.key || live.reason || live.key !== target.key || route?.transport !== (wifi ? "wifi" : "usb") ||
      route.boardDeviceId !== target.boardDeviceId || route.bootId !== target.bootId ||
      (!wifi && route.connectionId !== target.connectionId)) {
    throw Error("设备连接已变化，未写入设备。请等待重新连接后核对。");
  }
  return live.value ?? live.componentId;
}

// Mounted inside the connection-keyed editor. An old read cannot confirm
// another connection or replace an updated heartbeat while it is in flight.
export function useSettingReadback(target, entry, resolve, equal, active = true) {
  const value = target.value ?? target.componentId;
  const [confirmed, confirm] = useState(null);
  const [checking, setChecking] = useState(Boolean(entry));
  const [readError, setReadError] = useState("");
  const latest = useRef(value);
  useLayoutEffect(() => {
    if (equal(value, latest.current)) return;
    latest.current = value;
    confirm(null);
  }, [value, equal]);

  useEffect(() => {
    if (!checking || !active) return;
    let stale = false;
    const before = latest.current;
    readSetting(target, resolve, true).then(result => {
      if (stale) return;
      if (!equal(before, latest.current) && !equal(result, latest.current)) {
        throw Error("设备设置发生变化，请重新核对。");
      }
      confirm(result);
    }).catch(error => {
      if (!stale) setReadError(error?.message || "暂时无法核对设备设置，已保留草稿。");
    }).finally(() => { if (!stale) setChecking(false); });
    return () => { stale = true; };
  }, [active, checking, target.key, resolve, equal]);

  const saved = confirmed ?? value;
  async function checkBeforeWrite(signal) {
    const before = latest.current;
    const result = await readSetting(target, resolve);
    if (signal.aborted) throw Error("设备连接已变化，未保存设置。");
    if (!equal(before, latest.current) && !equal(result, latest.current)) {
      throw Error("设备设置发生变化，请重新核对。");
    }
    if (!equal(saved, result)) {
      confirm(result);
      throw Error("设备设置已变化，请核对后重新保存。");
    }
  }
  function retry() { setReadError(""); setChecking(true); }
  return { saved, confirm, checking, readError, retry, checkBeforeWrite };
}
