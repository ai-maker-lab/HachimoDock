/**
 * [Input] Session-scoped USB / Wi-Fi snapshots. BLE cannot send the opacity command.
 * [Output] Settings panel for adjusting ESP32-P4 home bubble background opacity
 *          (default 70% dark frosted glass; 100% solid light card), synced to device NVS
 *          over USB (`usb_set_bubble_opacity`) or paired Wi-Fi (`setBubbleOpacity`).
 * [Pos] component node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import React, { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Layers } from "lucide-react";
import Button from "../shell/Button";
import {
  BUBBLE_OPACITY_PRESETS,
  deviceReportedBubbleOpacity,
  deviceSupportsBubbleOpacity,
  loadBubbleOpacity,
  saveBubbleOpacity,
} from "../lib/bubble-opacity.js";
import { wifiDeviceControl, wifiDeviceControlReady } from "../lib/wifi-device-control.js";
import "./device-volume.css";

export default function BubbleOpacityPanel({ usb, wifi }) {
  const link = usb?.connected ? usb : wifi;
  const scope = JSON.stringify([usb?.connected ? usb.transport || "usb" : "wifi",
    link?.boardDeviceId, link?.connectionId, link?.bootId]);
  return <ScopedBubbleOpacity key={scope} usb={usb} wifi={wifi} />;
}

function ScopedBubbleOpacity({ usb, wifi }) {
  const mounted = useRef(true);
  useLayoutEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  const wifiControlReady = wifiDeviceControlReady(wifi);
  const connected = Boolean(usb?.connected || wifiControlReady);
  const supported = deviceSupportsBubbleOpacity(usb, wifi, wifiControlReady);
  const reported = deviceReportedBubbleOpacity(usb, wifi, wifiControlReady);
  const [opacity, setOpacity] = useState(() => reported ?? loadBubbleOpacity());
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");

  useEffect(() => {
    if (reported !== null) {
      setOpacity(reported);
      saveBubbleOpacity(reported);
    }
  }, [reported]);

  const onSelect = useCallback(async (nextOpacity) => {
    if (!supported || busy) return;
    setBusy(true);
    setError("");
    setNotice("");
    try {
      if (!usb?.connected && wifiControlReady) {
        await wifiDeviceControl(invoke, wifi, "setBubbleOpacity", { opacity: nextOpacity });
      } else {
        await invoke("usb_set_bubble_opacity", {
          opacity: nextOpacity,
          expectedBoardDeviceId: usb?.boardDeviceId || undefined,
        });
      }
      if (!mounted.current) return;
      const saved = saveBubbleOpacity(nextOpacity);
      setOpacity(saved);
      setNotice(
        saved >= 100
          ? "已保存为 100% 实心浅色气泡。"
          : `已保存为 ${saved}% 深色磨砂透明气泡。`,
      );
    } catch (err) {
      setError(typeof err === "string" ? err : String(err?.message || err));
    } finally {
      setBusy(false);
    }
  }, [busy, supported, usb?.boardDeviceId, usb?.connected, wifi, wifiControlReady]);

  const statusText = error
    || (busy
      ? "正在应用，请等待设备确认…"
      : usb?.connected && usb.transport === "ble"
        ? "蓝牙暂不支持调整气泡透明度，请连接 USB 或已配对的 Wi-Fi。"
      : !connected
        ? "请先通过 USB 或已配对 Wi-Fi 连接设备。"
        : !supported
          ? "当前设备固件暂不支持气泡背景透明度调节，请先升级固件。"
          : notice || (opacity >= 100
            ? "当前为 100% 实心浅色气泡（已同步到设备）。"
            : `当前为 ${opacity}% 深色磨砂透明气泡（默认 70%）。`));

  return (
    <div className="device-volume">
      <div className="device-volume__presets" role="radiogroup" aria-label="气泡背景透明度">
        <span className="device-volume__preset-icon" aria-hidden="true">
          <Layers size={16} />
        </span>
        {BUBBLE_OPACITY_PRESETS.map((preset) => {
          const active = supported && opacity === preset.value;
          return (
            <Button
              key={preset.value}
              variant={active ? "primary" : "ghost"}
              size="small"
              role="radio"
              aria-checked={active}
              disabled={!supported || busy}
              onClick={() => { void onSelect(preset.value); }}
            >
              {preset.label}
            </Button>
          );
        })}
      </div>
      <p className="device-volume__message" role={error ? "alert" : undefined}>
        {statusText}
      </p>
    </div>
  );
}
