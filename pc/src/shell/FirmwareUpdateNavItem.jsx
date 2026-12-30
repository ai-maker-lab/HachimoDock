/**
 * [Input] Verified USB and Wi-Fi device snapshots, bundled-firmware metadata/update Tauri
 *         commands, firmware progress events, and toast feedback.
 * [Output] Sidebar-only firmware module: older devices show an inline Update
 *          button, equal/newer devices show non-interactive Up to date copy,
 *          both transports upgrade directly from the sidebar with operation-scoped progress and read-only USB probe retries.
 * [Pos] app-shell sidebar node in pc/src/shell.
 * [Sync] If this file changes, update `pc/src/shell/.folder.md` and `pc/src/.folder.md`.
 */

import React, { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { invoke } from "@tauri-apps/api/core";
import { isFirmwareUpdating, useFirmwareProgress } from "../lib/firmware-progress.js";
import { directWriteTarget, updateDeviceFirmware, wifiWriteTarget } from "../lib/device-write.js";
import { Download, LoaderCircle } from "lucide-react";
import { currentFirmwareCompletion } from "../lib/firmware-version.js";
import { useToast } from "./ToastStack.jsx";
import { useExitProtection } from "../lib/exit-protection.js";
import { firmwareAlreadyLatest, firmwareRollback, firmwareUpdateFailureMessage } from "../lib/firmware-update-error.js";

import { useDialogFocus } from "../component-center/use-dialog-focus.js";

function FirmwareBoardDialog({ onCancel, onConfirm }) {
  const [board, setBoard] = useState("");
  const dialogRef = useDialogFocus(onCancel);
  return createPortal(
    <div className="modal-backdrop" onClick={onCancel}>
      <form
        ref={dialogRef}
        className="modal-card firmware-board-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="firmware-board-title"
        onClick={(event) => event.stopPropagation()}
        onSubmit={(event) => {
          event.preventDefault();
          if (board) onConfirm(board);
        }}
      >
        <div className="modal-header">
          <h3 id="firmware-board-title" className="modal-title">选择设备板型</h3>
        </div>
        <div className="modal-body">
          <p>暂时无法自动确认板型。请核对开发板上的型号标识后再选择。</p>
          <div className="firmware-board-dialog__options">
            {[["wifi6", "WiFi6"], ["pico", "Pico"]].map(([value, label]) => (
              <label key={value}>
                <input
                  type="radio"
                  name="firmware-board-model"
                  value={value}
                  checked={board === value}
                  onChange={() => setBoard(value)}
                />
                {label}
              </label>
            ))}
          </div>
        </div>
        <div className="channel-switch-confirm-modal__actions">
          <button type="button" className="btn-secondary" onClick={onCancel}>取消</button>
          <button type="submit" className="btn-primary" disabled={!board}>开始更新</button>
        </div>
      </form>
    </div>,
    document.body,
  );
}

export default function FirmwareUpdateNavItem({ usb = {}, wifi: pairedWifi }) {
  // The sleeping USB board still owns the sidebar until the notice expires.
  const asleep = !usb.connected && usb.scanState === "sleeping" && usb.sleepWake?.wakeUtcMs > Date.now();
  const wifi = asleep ? null : pairedWifi;
  const { push } = useToast();
  const [probe, setProbe] = useState(null);
  const [probeRefresh, setProbeRefresh] = useState(0);
  const [expiredProbe, setExpiredProbe] = useState(null);
  const [choosingBoard, setChoosingBoard] = useState(null);
  const [completed, setCompleted] = useState(null);
  const [rollbackBoardId, setRollbackBoardId] = useState(null);
  const [wifiCompleted, setWifiCompleted] = useState(null);
  const progress = useFirmwareProgress();
  const pending = Boolean(progress);
  const { boardDeviceId, connectionId, firmware } = usb;
  const reportedBoard = usb.capabilities?.firmwareUpdate?.hardwareBoardModel;
  const chipRevision = usb.capabilities?.firmwareUpdate?.chipRevision;
  const isBle = usb.connected === true && usb.transport === "ble";
  const connectedP4 = usb.connected === true && !isBle && usb.runtime === "esp-p4" && Boolean(boardDeviceId && connectionId);
  const bleFontReady = isBle && usb.runtime === "esp-p4" && usb.capabilities?.bleBubbleFont === true && Boolean(boardDeviceId && connectionId);
  const hardwareProbePending = usb.capabilities?.firmwareUpdate?.hardwareBoardProbe === "pending";
  const probeKey = JSON.stringify([boardDeviceId, connectionId, firmware, reportedBoard, chipRevision, hardwareProbePending]);
  const awaitingBoardProbe = hardwareProbePending && expiredProbe !== probeKey;
  const currentProbe = connectedP4 && probe?.key === probeKey ? probe : null;
  const bundledFirmware = currentProbe?.info;
  const currentCompletion = currentFirmwareCompletion(usb, completed);
  const usbRollback = connectedP4 && !currentCompletion &&
    (bundledFirmware?.rollbackBlocked || rollbackBoardId === boardDeviceId);
  const requiresBoardChoice = currentProbe?.info === null && !awaitingBoardProbe && !currentCompletion && !usbRollback;
  const boardDialogOpen = requiresBoardChoice && choosingBoard === probeKey && !pending;
  const boardLabel = { wifi6: "WiFi6", pico: "Pico" }[bundledFirmware?.boardModel || currentCompletion?.boardModel];
  useExitProtection(pending ? "固件升级中，请等待设备重新连接并校验完成" : "");

  useEffect(() => {
    setChoosingBoard(null);
    if (pending || !connectedP4) return;
    if (awaitingBoardProbe) {
      const timer = setTimeout(() => setExpiredProbe(probeKey), 2500);
      return () => clearTimeout(timer);
    }
    let cancelled = false;
    invoke("usb_get_bundled_firmware_info", {
      expectedBoardDeviceId: boardDeviceId,
      expectedConnectionId: connectionId,
    }).then((info) => {
      if (!cancelled) setProbe({ key: probeKey, info });
    }).catch(() => {
      if (!cancelled) setProbe({ key: probeKey, label: "暂不可更新" });
    });
    return () => {
      cancelled = true;
    };
  }, [pending, connectedP4, probeKey, boardDeviceId, connectionId, awaitingBoardProbe, probeRefresh]);

  const currentVersion = currentCompletion?.version || String(bundledFirmware?.currentVersion || firmware || "");
  const disposition = connectedP4
    ? currentCompletion ? "latest" : bundledFirmware?.firmwareDisposition || "unknown"
    : "unknown";
  const currentWifiCompletion = wifi && wifiCompleted?.boardDeviceId === wifi.boardDeviceId
    && (wifiCompleted.previousBootId === wifi.bootId || wifiCompleted.bootId === wifi.bootId)
    ? wifiCompleted : null;
  const wifiVersion = currentWifiCompletion?.version || wifi?.firmware;
  const wifiDisposition = !usb.connected && wifi
    ? currentWifiCompletion ? "latest" : wifi.firmwareDisposition || "unknown"
    : "unknown";
  const wifiRollback = !usb.connected && wifiDisposition !== "latest" &&
    (wifiDisposition === "blocked" || wifi?.bundledFirmwareRollbackBlocked || rollbackBoardId === wifi?.boardDeviceId);
  const showRollback = disposition === "blocked" || (usbRollback && disposition !== "latest") || wifiRollback;

  // Also reconcile when a client reconnects after an interrupted update.
  const directFontLink = connectedP4 || bleFontReady;
  const wifiFontReady = !usb.connected && wifi?.wifiConnected && wifi.controlTrusted && wifi.panelControl && !wifi.usbActive;
  const fontBoard = directFontLink ? boardDeviceId : wifiFontReady ? wifi.boardDeviceId : "";
  const fontConnection = directFontLink ? connectionId : null;
  const fontBoot = directFontLink ? null : wifi?.bootId;
  const needsFontCheck = (directFontLink ? usb.needsFontCheck : wifi?.needsFontCheck) === true;
  const fontKey = JSON.stringify([fontBoard, fontConnection, fontBoot]);
  const [fontCheck, setFontCheck] = useState(null);
  const [fontAttempt, setFontAttempt] = useState(0);
  const fontState = needsFontCheck && fontBoard && fontCheck?.key === fontKey ? fontCheck.state : null;
  // A Wi-Fi write may have reached the board even if its receipt was lost.
  // Do not replay it on a timer or when this same boot regains control.
  const waitForManualRetry = !directFontLink && fontState === "failed" && fontCheck.attempt === fontAttempt;
  useEffect(() => {
    if (pending || waitForManualRetry || !needsFontCheck || !fontBoard || !(fontConnection || fontBoot)) return;
    let active = true;
    let timer;
    const check = (attempt) => {
      if (!active || isFirmwareUpdating()) return;
      if (!attempt || fontConnection) setFontCheck({ key: fontKey, state: "checking" });
      invoke("ensure_device_bubble_font", { board: fontBoard, connection: fontConnection, boot: fontBoot })
        .then(() => { if (active) setFontCheck({ key: fontKey, state: "ready" }); })
        .catch(error => {
          if (!active) return;
          // Only pre-write failures are safe to retry on Wi-Fi. The USB lease
          // can also change between a normal status poll and this request.
          const busy = error?.code === "usb_busy";
          if (fontBoot && (busy || error?.code === "font_probe_unavailable")) {
            setFontCheck({ key: fontKey, state: busy ? "usbBusy" : "waiting" });
            timer = setTimeout(() => check(attempt + 1), Math.min(5000 * 2 ** attempt, 60000));
            return;
          }
          setFontCheck({ key: fontKey, state: "failed", error: String(error?.message || error), attempt: fontAttempt });
          if (fontConnection && !attempt) timer = setTimeout(() => check(1), 16000);
        });
    };
    check(0);
    return () => { active = false; clearTimeout(timer); };
  }, [pending, waitForManualRetry, needsFontCheck, fontBoard, fontConnection, fontBoot, fontKey, fontAttempt]);

  const wifiUsbBusy = !usb.connected && (wifi?.usbActive || wifiDisposition === "usbBusy" || fontState === "usbBusy");
  const wifiUpdate = !usb.connected && wifi?.wirelessOta && !wifiRollback &&
    ["update", "needsTrust", "usbBusy"].includes(wifiDisposition);
  const wifiFontHint = wifiDisposition === "latest" && needsFontCheck && !wifiUsbBusy && !fontBoard
    ? (wifi.controlTrusted ? "设备未开放无线字库核对，请连接 USB 核对。" : "授权无线控制后可核对字库。")
    : undefined;

  const startUpdate = async (confirmedBoardModel) => {
    if (isFirmwareUpdating() || showRollback || wifiUsbBusy) return;
    if (wifiUpdate) {
      if (wifiDisposition === "needsTrust" || !wifi.controlTrusted) {
        push({
          tone: "warning",
          title: "尚未授权无线更新",
          message: "请将同一台设备通过 USB 连接一次，授权无线控制后可直接更新。",
        });
        return;
      }
      if (wifiDisposition !== "update" || !wifi.boardDeviceId || !wifi.bootId) {
        push({ tone: "warning", title: "暂未确认设备状态", message: "请等待设备重新上线后再更新。" });
        return;
      }
    } else if (requiresBoardChoice ? !boardDialogOpen || !confirmedBoardModel : disposition !== "update") {
      return;
    }

    setChoosingBoard(null);
    const wifiScope = wifiUpdate ? { boardDeviceId: wifi.boardDeviceId, previousBootId: wifi.bootId } : null;
    try {
      const target = wifiUpdate ? wifiWriteTarget(wifi) : directWriteTarget(usb);
      const result = await updateDeviceFirmware(target, { source: "bundled" }, confirmedBoardModel);
      const version = String(result?.version || bundledFirmware?.version || "");
      if (wifiUpdate) {
        setWifiCompleted({ ...wifiScope, bootId: result.bootId, version });
      } else {
        setCompleted({
          boardDeviceId,
          connectionId: result?.connectionId,
          version,
          boardModel: confirmedBoardModel || bundledFirmware?.boardModel,
        });
      }
      push({
        tone: result?.fontSyncPending ? "warning" : "success",
        title: "设备固件已更新",
        message: `版本 ${version || "未知"} 已确认有效。${result?.fontSyncPending ? "气泡字库仍待同步。" : ""}`,
      });
    } catch (error) {
      if (firmwareRollback(error)) {
        setRollbackBoardId(wifiScope?.boardDeviceId || boardDeviceId);
      }
      if (firmwareAlreadyLatest(error)) {
        if (wifiUpdate) {
          setWifiCompleted({ ...wifiScope, version: wifi.bundledFirmwareVersion });
        } else {
          setProbe(null);
          setProbeRefresh((value) => value + 1);
        }
        push({ tone: "info", title: "固件已是最新", message: "当前设备无需升级。" });
        return;
      }
      push({
        tone: "error",
        title: "固件升级未完成",
        message: firmwareUpdateFailureMessage(error, { wireless: wifiUpdate }),
      });
    }
  };

  const hoverBoard = usb.connected ? boardLabel : wifi && "WiFi6";
  const deviceVersion = usb.connected ? currentVersion : wifiVersion;
  const packageVersion = usb.connected ? bundledFirmware?.version : wifi?.bundledFirmwareVersion;
  const firmwareDetails = [
    hoverBoard,
    deviceVersion && `设备 ${deviceVersion}`,
    packageVersion && `内置 ${packageVersion}`,
  ].filter(Boolean).join(" · ");

  return (
    <div
      className="sidebar-nav__item sidebar-firmware-update"
      aria-label="固件升级"
      title={pending ? `${progress.detail}。${progress.hint}` : firmwareDetails || "固件升级"}
    >
      {pending ? <LoaderCircle size={16} className="spin" /> : <Download size={16} />}
      <span className="sidebar-nav-label">固件升级</span>
      {!pending && !usb.connected && !wifi && <span className="sidebar-firmware-update__latest">{asleep ? "已休眠" : "未连接"}</span>}
      {!pending && !showRollback && !usb.connected && wifi && !wifiUpdate && !wifiUsbBusy && wifiDisposition !== "latest" && (
        <span className="sidebar-firmware-update__latest" role="status" title="请连接 USB 核对设备和内置固件版本">
          {wifiDisposition === "unknown" ? "版本待核对" : "需 USB 升级"}
        </span>
      )}
      {isBle && !pending && fontState !== "checking" && fontState !== "failed" && (
        <span className="sidebar-firmware-update__latest" title="蓝牙模式不支持固件升级，请连接 USB 后升级">需 USB 升级</span>
      )}
      {connectedP4 && !pending && !showRollback && boardLabel && disposition === "unknown" && (
        <span className="sidebar-firmware-update__latest" role="status">版本待核对</span>
      )}
      {connectedP4 && !pending && !showRollback && !boardLabel && !requiresBoardChoice && disposition !== "latest" && (
        currentProbe?.label
          ? <button type="button" className="sidebar-firmware-update__action" title="重新读取固件版本，不会开始升级"
              onClick={() => { setProbe(null); setProbeRefresh(value => value + 1); }}>重试识别</button>
          : <span className="sidebar-firmware-update__latest" role="status">正在识别</span>
      )}
      {(pending || (!showRollback && (disposition === "update" || wifiUpdate || requiresBoardChoice))) && (
        <button
          type="button"
          className="sidebar-firmware-update__action"
          onClick={() => {
            if (requiresBoardChoice) setChoosingBoard(probeKey);
            else startUpdate();
          }}
          disabled={pending || wifiUsbBusy}
          aria-live="polite"
        >
          {pending ? <>{progress.label}<span aria-hidden="true">{progress.elapsed && ` ${progress.elapsed}`}</span></> : "更新"}
        </button>
      )}
      {boardDialogOpen && (
        <FirmwareBoardDialog onCancel={() => setChoosingBoard(null)} onConfirm={startUpdate} />
      )}
      {!pending && showRollback && (
        <span className="sidebar-firmware-update__latest" role="status">已回退</span>
      )}
      {!pending && (wifiDisposition === "latest" || (disposition === "latest" && (!needsFontCheck || fontState === "ready"))) && (
        <span className="sidebar-firmware-update__latest" title={wifiFontHint}>{wifiFontHint ? "固件已最新" : "已最新"}</span>
      )}
      {!pending && fontState === "waiting" && (
        <span className="sidebar-firmware-update__latest" role="status" title="暂未收到设备的字库状态，将自动重新核对。">字库待核对</span>
      )}
      {!pending && fontState === "failed" && (
        <button type="button" className="sidebar-firmware-update__action" title={fontCheck.error}
          onClick={() => setFontAttempt(n => n + 1)}>重试字库</button>
      )}
      {!pending && fontState === "checking" && (
        <span className="sidebar-firmware-update__latest" role="status">核对字库中</span>
      )}
    </div>
  );
}
