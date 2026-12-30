/**
 * [Input] open/onClose props, expected board identity, current ESP32-P4
 *         firmware version, native file picker, device_update_firmware command,
 *         and firmware progress events.
 * [Output] A/B firmware update dialog with .bin selection, acknowledged upload
 *          progress, reboot validation stages, and only reconnect-verified
 *          valid slot/version success. Boards that cannot report their
 *          hardware model require an explicit WiFi6/Pico choice before retry.
 * [Pos] component node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import { useDialogFocus } from "../component-center/use-dialog-focus.js";
import React, { useLayoutEffect, useMemo, useRef, useState } from "react";
import { directWriteTarget, updateDeviceFirmware, wifiWriteTarget } from "../lib/device-write.js";
import { isFirmwareUpdating, useFirmwareProgress, useFirmwareUpdating } from "../lib/firmware-progress.js";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { CheckCircle2, FileUp, LoaderCircle, X } from "lucide-react";

import { useExitProtection } from "../lib/exit-protection.js";
import { firmwareUpdateFailureMessage } from "../lib/firmware-update-error.js";

const BOARD_SELECTION_REQUIRED = "firmware_board_selection_required";
const BOARD_OPTIONS = [["wifi6", "WiFi6"], ["pico", "Pico"]];

function fileNameFromPath(path) {
  return String(path || "").split(/[\\/]/).filter(Boolean).at(-1) || "";
}

function formatBytes(value) {
  const bytes = Number(value) || 0;
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export default function FirmwareUpdateModal({
  open,
  onClose,
  usb,
  wifi,
  expectedWifiBootId,
  expectedBoardDeviceId,
}) {
  const updating = useRef(null);
  const dialogSession = useRef(0);
  const pickerSession = useRef(0);
  const [choosing, setChoosing] = useState(false);
  const [firmwarePath, setFirmwarePath] = useState("");
  const [running, setRunning] = useState(null);
  const [result, setResult] = useState(null);
  const [error, setError] = useState("");
  // Set only after the backend reports that the board cannot identify itself;
  // the user must then pick the physical board explicitly (never guessed).
  const [boardChoiceRequired, setBoardChoiceRequired] = useState(false);
  const [confirmedBoardModel, setConfirmedBoardModel] = useState("");

  const otherBoard = Boolean(usb?.connected && usb.boardDeviceId && usb.boardDeviceId !== expectedBoardDeviceId);
  const wireless = Boolean(expectedWifiBootId);
  const matchingConnection = wireless
    ? !usb?.connected && wifi?.wirelessOta && wifi?.controlTrusted && wifi?.bootId === expectedWifiBootId && wifi?.boardDeviceId === expectedBoardDeviceId
    : usb?.connected && usb.transport !== "ble" && usb.connectionId && usb.boardDeviceId === expectedBoardDeviceId;
  const canSelect = Boolean(open && expectedBoardDeviceId && matchingConnection);
  const pending = running && running.session === dialogSession.current;
  const progress = useFirmwareProgress(Boolean(pending));
  const busy = useFirmwareUpdating() || Boolean(running);
  useExitProtection(running ? "固件升级中，请等待设备重新连接并校验完成" : "");

  useLayoutEffect(() => {
    setResult(null);
    setError("");
    return () => { dialogSession.current++; };
  }, [open, expectedBoardDeviceId, otherBoard]);

  // A chosen file belongs to the USB session that presented the picker. Once
  // submitted, native owns reconnection and validates the new boot itself.
  useLayoutEffect(() => {
    setChoosing(false);
    setFirmwarePath("");
    setBoardChoiceRequired(false);
    setConfirmedBoardModel("");
    return () => { pickerSession.current++; };
  }, [open, expectedBoardDeviceId, usb?.boardDeviceId, usb?.connected, usb?.connectionId, usb?.bootId, expectedWifiBootId, canSelect]);

  const displayedPath = pending ? running.firmwarePath : firmwarePath;
  const selectedName = useMemo(() => fileNameFromPath(displayedPath), [displayedPath]);

  const selectFirmware = async () => {
    if (!canSelect || updating.current || isFirmwareUpdating()) return;
    const session = ++pickerSession.current;
    setChoosing(true);
    setError("");
    try {
      const selected = await openDialog({
        multiple: false,
        directory: false,
        filters: [{ name: "ESP32-P4 firmware", extensions: ["bin"] }],
      });
      if (session === pickerSession.current && typeof selected === "string") {
        setFirmwarePath(selected);
        setBoardChoiceRequired(false);
        setConfirmedBoardModel("");
        setResult(null);
      }
    } catch (problem) {
      if (session === pickerSession.current) setError(String(problem?.message || problem));
    } finally {
      if (session === pickerSession.current) setChoosing(false);
    }
  };

  const boardChoicePending = !wireless && boardChoiceRequired && !confirmedBoardModel;

  const startUpdate = async () => {
    if (!canSelect || !firmwarePath || choosing || updating.current || isFirmwareUpdating() || boardChoicePending) return;
    const boardModel = !wireless && boardChoiceRequired ? confirmedBoardModel : "";
    const owner = { session: dialogSession.current, firmwarePath };
    updating.current = owner;
    setRunning(owner);
    setResult(null);
    setError("");
    try {
      const target = wireless
        ? wifiWriteTarget({ boardDeviceId: expectedBoardDeviceId, bootId: expectedWifiBootId })
        : directWriteTarget(usb);
      const nextResult = await updateDeviceFirmware(target, { source: "file", path: firmwarePath }, boardModel || undefined);
      if (owner.session !== dialogSession.current) return;
      setResult(nextResult);
    } catch (updateError) {
      if (owner.session !== dialogSession.current) return;
      const raw = typeof updateError === "string" ? updateError : String(updateError?.message || updateError);
      if (!wireless && raw === BOARD_SELECTION_REQUIRED) {
        setBoardChoiceRequired(true);
        setConfirmedBoardModel("");
      }
      setError(firmwareUpdateFailureMessage(raw, { wireless }));
    } finally {
      updating.current = null;
      setRunning(null);
    }
  };


  const close = () => {
    if (updating.current?.session === dialogSession.current) return;
    pickerSession.current++;
    onClose?.();
  };
  const dialogRef = useDialogFocus(close, Boolean(pending) || choosing, open);
  if (!open) return null;
  const percent = result ? 100 : progress?.percent ?? 0;

  return (
    <div className="modal-backdrop" role="presentation" onMouseDown={close}>
      <div
        ref={dialogRef} tabIndex={-1}
        className="modal-card firmware-update-modal"
        role="dialog"
        aria-modal="true"
        aria-label="ESP32-P4 固件升级"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <div className="modal-header">
          <div>
            <h3 className="modal-title">ESP32-P4 固件升级</h3>
            <p className="firmware-update-modal__subtitle">
              目标设备：<code>{expectedBoardDeviceId}</code> · 当前版本：<code>{canSelect ? (wireless ? wifi.firmware : usb.firmware) || "未知" : "未知"}</code>
            </p>
          </div>
          <button type="button" className="icon-btn" onClick={close} disabled={pending} aria-label="关闭">
            <X size={16} />
          </button>
        </div>

        <div className="modal-body firmware-update-modal__body">
          <button
            type="button"
            data-card-surface="" className="firmware-update-modal__picker"
            onClick={selectFirmware}
            disabled={!canSelect || busy || choosing}
          >
            <FileUp size={20} />
            <span>
              <strong>{selectedName || "选择 firmware.bin"}</strong>
              <small>{displayedPath || "仅接受 ESP-IDF 生成的 .bin 应用镜像"}</small>
            </span>
          </button>

          {(progress || result) && (
            <div className="firmware-update-modal__progress" aria-live="polite">
              <div className="firmware-update-modal__progress-meta">
                <span>{pending ? <LoaderCircle className="spin" size={15} /> : <CheckCircle2 size={15} />}</span>
                <strong>{result ? "新固件已在设备上确认有效" : progress.detail}</strong>
                {progress?.elapsed
                  ? <span aria-hidden="true">已等待 {progress.elapsed}</span>
                  : <span>{percent}%</span>}
              </div>
              <div className="firmware-update-modal__progress-track">
                <span style={{ width: `${percent}%` }} />
              </div>
              {progress?.elapsed
                ? <small>{progress.hint}</small>
                : progress?.bytesTotal > 0 && <small>{formatBytes(progress.bytesSent)} / {formatBytes(progress.bytesTotal)}</small>}
            </div>
          )}

          {result && (
            <div className="firmware-update-modal__result" data-tone="success">
              设备已重连，新版本 <code>{result.version || "未知"}</code> 已在
              <code>{result.targetPartition || "备用槽"}</code> 确认为 <code>{result.imageState || "valid"}</code>。
              {result.fontSyncPending && <p role="status">气泡字库仍待同步。</p>}
            </div>
          )}
          {error && <div className="firmware-update-modal__result" data-tone="error">{error}</div>}
          {!wireless && boardChoiceRequired && !running && !result && (
            <fieldset className="firmware-board-dialog__options" aria-label="选择设备板型">
              <p>暂时无法自动确认板型。请核对开发板上的型号标识后再选择。</p>
              {BOARD_OPTIONS.map(([value, label]) => (
                <label key={value}>
                  <input
                    type="radio"
                    name="firmware-modal-board-model"
                    value={value}
                    checked={confirmedBoardModel === value}
                    onChange={() => setConfirmedBoardModel(value)}
                  />
                  {label}
                </label>
              ))}
            </fieldset>
          )}
          {otherBoard && <p role="status">USB 已切换到另一台设备。请关闭弹窗，在目标设备上重新选择固件。</p>}
          {!canSelect && !otherBoard && !pending && !result && <p role="status">请重新连接目标设备，再选择固件。</p>}
          {busy && !pending && <p role="status">正在等待上一次升级结束。</p>}
          {canSelect && !busy && !result && !error && (
            <p className="firmware-update-modal__notice">
              升级写入备用槽，不会覆盖当前可启动版本。传输开始后请保持{wireless ? " Wi-Fi " : " USB "}连接和设备供电。
            </p>
          )}
        </div>

        <div className="modal-footer firmware-update-modal__footer">
          <button type="button" className="btn-secondary" onClick={close} disabled={pending}>
            {result ? "完成" : "取消"}
          </button>
          {!result && (
            <button
              type="button"
              className="btn-primary"
              onClick={startUpdate}
              disabled={!canSelect || !firmwarePath || busy || choosing || boardChoicePending}
            >
              {pending ? "升级中..." : "开始升级"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
