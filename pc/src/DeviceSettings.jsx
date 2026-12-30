import React, { useMemo, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useExitProtection } from "./lib/exit-protection.js";
import SettingsSectionLinks from "./shell/SettingsSectionLinks.jsx";
import Button from "./shell/Button.jsx";
import Card from "./shell/Card.jsx";
import PageShell from "./shell/PageShell.jsx";
import Switch from "./shell/Switch.jsx";
import DesktopUpdate from "./DesktopUpdate.jsx";
import DesktopLogin from "./DesktopLogin.jsx";
import DesktopThemePicker from "./DesktopThemePicker.jsx";
import DeviceVolumePanel from "./dashboard/DeviceVolumePanel.jsx";
import BootTargetPanel from "./dashboard/BootTargetPanel.jsx";
import SleepSchedulePanel from "./dashboard/SleepSchedulePanel.jsx";
import BubbleOpacityPanel from "./dashboard/BubbleOpacityPanel.jsx";
import SharedLocationPanel from "./dashboard/SharedLocationPanel.jsx";
import { createSharedLocationController } from "./dashboard/shared-location-model.js";
import BluetoothDataPanel from "./dashboard/BluetoothDataPanel.jsx";
import LanAgentPairingPanel from "./dashboard/LanAgentPairingPanel.jsx";

const DEVICE_SECTIONS = [
  ["device-settings-theme", "客户端外观"],
  ["desktop-update", "客户端更新"],
  ["desktop-login", "登录时后台运行"],
  ["device-settings-volume", "音量与提示音"],
  ["device-settings-bubble-opacity", "气泡透明度"],
  ["device-settings-boot", "开机进入"],
  ["device-settings-sleep", "定时休眠"],
  ["device-settings-location", "所在地区"],
  ["wifi-device-pairing", "Wi-Fi 配对"],
  ["device-settings-bluetooth", "蓝牙数据"],
  ["device-settings-keyboard-view", "键盘检测"],
];

const KEYBOARD_STATUS = {
  off: "关闭。开启后，重新启动客户端也会保留授权。",
  device: "已开启，等待授权设备连接。",
  "different-device": "当前设备尚未获准显示键盘反馈。",
  "unsupported-device": "当前设备固件暂不支持键盘检测。",
  permission: "系统键盘权限不可用，请确认权限后重新授权。",
  component: "已开启，等待设备打开支持按键反馈的组件。",
  paused: "系统正在保护键盘输入，反馈已暂停。",
  playing: "已开启。切换到其他应用或电脑桌面后，按键反馈仍会显示。",
};

function KeyboardViewSettings({ active }) {
  const [status, setStatus] = useState(null);
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  const revision = useRef(0);
  const busy = useRef(false);

  useEffect(() => {
    if (!active) return undefined;
    let mounted = true;
    const refresh = async () => {
      if (busy.current) return;
      const ticket = ++revision.current;
      try {
        const result = await invoke("component_keyboard_view", { action: "status" });
        if (mounted && ticket === revision.current) setStatus(result);
      } catch {
        // The web preview and older test fixtures may not expose this command.
      }
    };
    void refresh();
    const timer = window.setInterval(refresh, 1300);
    return () => {
      mounted = false;
      window.clearInterval(timer);
    };
  }, [active]);

  async function update(action) {
    if (busy.current) return;
    busy.current = true;
    ++revision.current;
    setPending(true);
    setError("");
    try {
      setStatus(await invoke("component_keyboard_view", { action }));
    } catch (message) {
      setError(typeof message === "string" ? message : "无法更新键盘检测");
    } finally {
      busy.current = false;
      setPending(false);
    }
  }

  const supported = status?.available === true;
  const enabled = status?.enabled === true;
  const retryDisable = status?.disableNeedsSave === true;
  const reauthorize = enabled && ["different-device", "permission"].includes(status?.phase);
  const message = error || status?.error || (supported
    ? KEYBOARD_STATUS[status.phase] || KEYBOARD_STATUS.off
    : status ? "当前客户端不支持键盘检测。" : "正在读取键盘检测设置…");
  return <Card id="device-settings-keyboard-view" title="键盘检测"
    subtitle="是否允许Hachimodock客户端和设备获取本机键盘动作"
    actions={<Switch ariaLabel="键盘检测" checked={enabled} disabled={!supported || pending || retryDisable}
      onCheckedChange={next => void update(next ? "enable" : "disable")} />}>
    <p className="device-settings__keyboard-status" role="status">{pending ? "正在设置…" : message}</p>
    {retryDisable && <Button type="button" size="small" disabled={pending}
      onClick={() => void update("disable")}>重试关闭键盘检测</Button>}
    {reauthorize && <Button type="button" size="small" disabled={pending}
      onClick={() => void update("enable")}>重新授权</Button>}
  </Card>;
}

export default function DeviceSettings({ usb, wifi, active = true, wirelessMaintenanceRequest, pairingScrollRequest = 0 }) {
  const locationController = useMemo(() => createSharedLocationController({ invoke }), []);
  const locationState = useSyncExternalStore(locationController.subscribe, locationController.getSnapshot, locationController.getSnapshot);
  useExitProtection(locationState.saving ? "位置设置正在保存" : locationState.dirty ? "位置设置有未保存的修改" : "");
  useEffect(() => () => locationController.setActive(false), [locationController]);
  useEffect(() => {
    if (!active || !pairingScrollRequest || typeof document === "undefined") return;
    const frame = requestAnimationFrame(() => {
      document.getElementById("wifi-device-pairing")?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
    return () => cancelAnimationFrame(frame);
  }, [active, pairingScrollRequest]);
  return <section className="api-settings-page device-settings settings-surface" data-active={active}>
    <PageShell title="其它设置" subtitle="切换客户端外观，设置设备音量、气泡透明度、开机界面和定时休眠，管理所在地区与无线连接。">
    <SettingsSectionLinks links={DEVICE_SECTIONS} active={active} label="跳至其它设置项目" />
    <Card id="device-settings-theme" title="客户端外观">
      <DesktopThemePicker />
    </Card>
    <DesktopUpdate />
    <DesktopLogin active={active} />
    <Card id="device-settings-volume" title="设备总音量" subtitle="调节设备扬声器的总音量。松开滑块后生效，并在设备空闲时保存。">
      <DeviceVolumePanel usb={usb} wifi={wifi} active={active} />
    </Card>
    <Card id="device-settings-bubble-opacity" title="气泡背景透明度" subtitle="调节主屏对话和通知气泡的透明程度。默认 70% 深色磨砂透明，100% 为实心浅色卡片。">
      <BubbleOpacityPanel usb={usb} wifi={wifi} />
    </Card>
    <BootTargetPanel usb={usb} wifi={wifi} active={active} />
    <SleepSchedulePanel usb={usb} wifi={wifi} />
    <Card id="device-settings-location" title="所在地区" subtitle="设置所在城市。对话和组件会按这里查询当地时间与天气，可自动识别或手动填写。">
      <SharedLocationPanel active={active} controller={locationController} />
    </Card>
    <LanAgentPairingPanel usb={usb} wifi={wifi} active={active} maintenanceRequest={wirelessMaintenanceRequest} />
    <BluetoothDataPanel usb={usb} wifi={wifi} active={active} />
    <KeyboardViewSettings active={active} />
    </PageShell>
  </section>;
}
