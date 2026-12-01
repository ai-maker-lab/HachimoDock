import React, { useMemo, useEffect, useSyncExternalStore } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useExitProtection } from "./lib/exit-protection.js";
import SettingsSectionLinks from "./shell/SettingsSectionLinks.jsx";
import Card from "./shell/Card.jsx";
import PageShell from "./shell/PageShell.jsx";
import DeviceVolumePanel from "./dashboard/DeviceVolumePanel.jsx";
import SharedLocationPanel from "./dashboard/SharedLocationPanel.jsx";
import { createSharedLocationController } from "./dashboard/shared-location-model.js";
import BluetoothDataPanel from "./dashboard/BluetoothDataPanel.jsx";
import LanAgentPairingPanel from "./dashboard/LanAgentPairingPanel.jsx";

const DEVICE_SECTIONS = [
  ["device-settings-volume", "音量与提示音"],
  ["device-settings-location", "所在地区"],
  ["wifi-device-pairing", "Wi-Fi 配对"],
  ["device-settings-bluetooth", "蓝牙数据"],
];

export default function DeviceSettings({ usb, wifi, active = true, wirelessMaintenanceRequest }) {
  const locationController = useMemo(() => createSharedLocationController({ invoke }), []);
  const locationState = useSyncExternalStore(locationController.subscribe, locationController.getSnapshot, locationController.getSnapshot);
  useExitProtection(locationState.saving ? "位置设置正在保存" : locationState.dirty ? "位置设置有未保存的修改" : "");
  useEffect(() => () => locationController.setActive(false), [locationController]);
  return <section className="api-settings-page device-settings settings-surface" data-active={active}>
    <PageShell title="其它设置" subtitle="调整设备音量和提示音、设置所在地区，或管理无线连接。">
    <SettingsSectionLinks links={DEVICE_SECTIONS} active={active} label="跳至其它设置项目" />
    <Card id="device-settings-volume" title="设备总音量" subtitle="调节设备扬声器的总音量。松开滑块后生效，并在设备空闲时保存。">
      <DeviceVolumePanel usb={usb} wifi={wifi} active={active} />
    </Card>
    <Card id="device-settings-location" title="所在地区" subtitle="设置所在城市。对话和组件会按这里查询当地时间与天气，可自动识别或手动填写。">
      <SharedLocationPanel active={active} controller={locationController} />
    </Card>
    <LanAgentPairingPanel usb={usb} wifi={wifi} active={active} maintenanceRequest={wirelessMaintenanceRequest} />
    <BluetoothDataPanel usb={usb} wifi={wifi} active={active} />
    </PageShell>
  </section>;
}
