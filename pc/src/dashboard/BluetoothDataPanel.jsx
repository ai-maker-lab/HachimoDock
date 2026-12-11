import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import Card from "../shell/Card.jsx";
import Switch from "../shell/Switch.jsx";
import Button from "../shell/Button.jsx";
import { pollWhileVisible } from "../lib/visible-poll.js";

export default function BluetoothDataPanel({ usb, wifi, active }) {
  const wired = usb?.connected && usb.transport !== "ble";
  const board = wired ? usb.boardDeviceId : wifi?.controlTrusted ? wifi.boardDeviceId : null;
  const connection = wired ? usb.connectionId : wifi?.bootId;
  const [state, setState] = useState(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [saveError, setSaveError] = useState("");
  const [revision, refresh] = useState(0);
  const request = (action) => invoke(wired ? "usb_bluetooth_keyboard_config" : "lan_bluetooth_keyboard_config", {
    boardDeviceId: board, ...(wired ? { connectionId: connection } : { expectedBootId: connection }),
    ...(action ? { conditional: { pairAction: action } } : {}),
  });
  // Scope by device identity only: leaving the settings page (active=false)
  // must neither drop the last snapshot nor skip the PC-side persist.
  const scope = JSON.stringify([board, connection, Boolean(wired)]);
  const latest = useRef(scope);
  latest.current = scope;

  useEffect(() => {
    if (!active || busy) return;
    let stopped = false, reading = false;
    async function read() {
      if (reading) return;
      reading = true;
      try {
        const host = await invoke("desktop_ble_setting");
        const config = host.supported && board && connection ? await request() : null;
        if (!stopped) {
          setState({ host, config, scope });
          setError("");
        }
      } catch (e) {
        // Keep the last snapshot for this device on transient poll errors.
        if (!stopped) { setState(prev => prev?.scope === scope ? prev : null); setError(String(e?.message || e)); }
      } finally { reading = false; }
    }
    void read();
    const stop = pollWhileVisible(read, 4000);
    return () => { stopped = true; stop(); };
  }, [scope, active, busy, revision]);

  useEffect(() => { setSaveError(""); setError(""); }, [scope]);
  const current = state?.scope === scope ? state : null;
  const configured = current?.config?.ok && current.config.boardDeviceId === board &&
    typeof current.config.dataEnabled === "boolean";
  const selected = Boolean(current?.host.target && (!board || board === current.host.target));
  const enabled = selected && (!configured || current.config.dataEnabled);
  async function change(next, retry = false) {
    if (busy) return;
    setBusy(true);
    setSaveError("");
    try {
      if (configured) {
        const result = await request(retry ? "open" : next ? "data-on" : "data-off");
        if (!result?.ok || !result.conditionalApplied || result.boardDeviceId !== board ||
            (!retry && result.dataEnabled !== next)) throw new Error("设备尚未确认蓝牙数据设置。");
      }
      if (latest.current === scope) await invoke("desktop_ble_setting", { board: board || current.host.target, enabled: next });
    } catch (e) { if (latest.current === scope) setSaveError(String(e?.message || e)); }
    finally { setBusy(false); refresh(value => value + 1); }
  }
  async function forgetAndRepair() {
    if (busy || !configured) return;
    setBusy(true);
    setSaveError("");
    try {
      if (current.config.paired && !current.config.connected) {
        await request("forget");
      }
      const reopened = await request("data-on");
      if (!reopened?.ok || !reopened.conditionalApplied || reopened.dataEnabled !== true) {
        throw new Error("设备尚未确认重新配对。");
      }
      if (latest.current === scope) await invoke("desktop_ble_setting", { board: board || current.host.target, enabled: true });
    } catch (e) { if (latest.current === scope) setSaveError(String(e?.message || e)); }
    finally { setBusy(false); refresh(value => value + 1); }
  }
  const stalePairing = Boolean(enabled && !current?.host?.connected && (current?.host?.pairingRemoved || current?.config?.hostPairingRemoved));
  const message = !current ? (error ? "读取蓝牙设置失败，正在重试…" : "正在读取蓝牙设置…")
    : !current.host.supported ? "当前客户端暂不支持蓝牙数据连接。"
    : current.host.connected && selected ? "蓝牙数据已连接"
    : stalePairing ? "检测到电脑仍保留旧的 HachimiDock 配对记录，请先在系统蓝牙设置中忽略此设备。"
    : enabled ? "等待已选设备连接"
    : configured ? "蓝牙数据连接已关闭。"
    : board ? "当前设备尚未提供独立的蓝牙数据开关。"
    : "首次开启时，请通过 USB 或已配对的 Wi-Fi 连接设备。";
  return <Card id="device-settings-bluetooth" title="蓝牙数据连接" subtitle={message}
    actions={<Switch ariaLabel="蓝牙数据连接" checked={enabled} disabled={busy || !current?.host.supported || (!configured && !selected)}
      onCheckedChange={next => void change(next)} />}>
    <dl className="device-settings__bluetooth-info">
      <div><dt>同步内容</dt><dd>Agent 状态、会话气泡、电脑时间和支持的组件数据，也可调节设备音量和切换组件。</dd></div>
      <div><dt>连接优先级</dt><dd>USB → 已配对且在线的 Wi-Fi → 蓝牙</dd></div>
      <div><dt>蓝牙快捷键</dt><dd>在「键盘配置」中单独开启。两个开关互相独立。</dd></div>
    </dl>
    {stalePairing && <div role="group" aria-label="清理旧蓝牙配对" style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", marginTop: 8 }}>
      <Button type="button" disabled={busy} onClick={() => void invoke("open_system_bluetooth_settings").catch(() => {})}>打开系统蓝牙设置</Button>
      {configured && <Button type="button" disabled={busy} onClick={() => void change(true, true)}>重新发起配对</Button>}
    </div>}
    {!stalePairing && enabled && configured && !current.config.paired && <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", marginTop: 8 }}>
      {current.config.pairing
        ? <><span>正在等待首次配对。如果系统询问，请点“连接”。</span><Button type="button" disabled={busy} onClick={() => void invoke("open_system_bluetooth_settings").catch(() => {})}>打开系统蓝牙设置</Button></>
        : <Button type="button" disabled={busy} onClick={() => void change(true,true)}>重新发起配对</Button>}
    </div>}
    {!stalePairing && enabled && configured && current.config.paired && !current.host.connected && !current.config.connected && <div style={{ display: "flex", gap: 8, flexWrap: "wrap", alignItems: "center", marginTop: 8 }}>
      <Button type="button" disabled={busy} onClick={() => void forgetAndRepair()}>连接不上？清除旧配对并重连</Button>
      <Button type="button" disabled={busy} onClick={() => void invoke("open_system_bluetooth_settings").catch(() => {})}>打开系统蓝牙设置</Button>
    </div>}
    {(saveError || error) && <p className="api-settings__result is-error" role="alert">{saveError || error}</p>}
  </Card>;
}
