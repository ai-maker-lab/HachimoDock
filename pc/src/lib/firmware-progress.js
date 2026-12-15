/** One operation owns progress until the native command settles, including across USB reboots. */
import { useEffect, useState, useSyncExternalStore } from "react";
import { listen as tauriListen } from "@tauri-apps/api/event";

let active = null;
const listeners = new Set();
function subscribe(listener) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}
function publish(next) {
  active = next;
  for (const listener of listeners) listener();
}
export const isFirmwareUpdating = () => active !== null;
const idleSnapshot = () => null;
export const useFirmwareChannel = () => useSyncExternalStore(subscribe, () => active?.channel ?? null, idleSnapshot);
export const useFirmwareUpdating = () => Boolean(useFirmwareChannel());

const stages = {
  begin: ["准备升级", "正在准备备用固件槽"],
  updating: ["升级中", "暂时无法读取进度，正在等待升级结果"],
  upload: ["写入中", "正在传输并逐块校验"],
  verify: ["校验中", "正在校验镜像完整性"],
  reboot: ["等待启动", "正在等待设备重启并完成启动"],
  recover: ["正在重连", "正在重新连接设备"],
  health: ["等待自检", "正在等待设备完成启动健康检查"],
  validate: ["核对版本", "正在确认新版本有效，核对分区及启动状态"],
  font: ["同步字库", "固件已验证，正在同步气泡字库"],
};

export async function runFirmwareUpdate(wireless, submit, listen = tauriListen) {
  if (active) throw new Error("another firmware transfer is active");
  const updateId = crypto.randomUUID();
  publish({ updateId, channel: wireless ? "Wi-Fi" : "USB", stage: "begin", percent: 0, waitSince: null });
  const receive = ({ payload }) => {
    if (active?.updateId !== updateId || payload?.updateId !== updateId || !Object.hasOwn(stages, payload.stage)) return;
    const waiting = ["reboot", "recover", "health", "validate"].includes(payload.stage);
    // Native polling repeats the same state while waiting for the next boot.
    if (waiting && payload.stage === active.stage) return;
    publish({
      ...active, stage: payload.stage,
      percent: Math.max(0, Math.min(100, Number(payload.percent) || 0)),
      bytesSent: Number(payload.bytesSent) || 0,
      bytesTotal: Number(payload.bytesTotal) || 0,
      waitSince: waiting ? active.waitSince ?? Date.now() : null,
    });
  };
  let stop;
  try {
    try {
      stop = await (wireless ? listen("lan-firmware-update-progress", receive) : listen("usb-firmware-update-progress", receive));
    } catch {
      publish({ ...active, stage: "updating" });
    }
    return await submit(updateId);
  } finally {
    publish(null);
    if (stop) void Promise.resolve().then(stop).catch(() => {});
  }
}

export function firmwareProgress(snapshot = active) {
  if (!snapshot) return null;
  const { stage, channel, waitSince, percent } = snapshot;
  const [short, detail] = stages[stage];
  const seconds = waitSince === null ? null : Math.max(0, Math.floor((Date.now() - waitSince) / 1000));
  const elapsed = seconds === null ? "" : `${seconds} 秒`;
  const hint = seconds >= 90
    ? `等待时间较长，升级结果尚未确认。请保持 ${channel} 连接和设备供电，不要重复升级。`
    : `请保持 ${channel} 连接和设备供电。`;
  return {
    ...snapshot, elapsed, hint,
    label: `${channel} · ${short}${stage === "upload" ? ` ${percent}%` : ""}`,
    detail: `${channel} · ${detail}`,
  };
}

export function useFirmwareProgress(enabled = true) {
  const snapshot = useSyncExternalStore(subscribe, () => enabled ? active : null, idleSnapshot);
  const waitSince = snapshot?.waitSince;
  const [, tick] = useState(0);
  useEffect(() => {
    if (waitSince == null) return;
    const timer = setInterval(() => tick(value => value + 1), 1000);
    return () => clearInterval(timer);
  }, [waitSince]);
  return firmwareProgress(snapshot);
}
