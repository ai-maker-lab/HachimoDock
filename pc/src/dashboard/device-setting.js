import { wifiComponentTarget, wifiDeviceControl, wifiDeviceControlReady } from "../lib/wifi-device-control.js";

// A direct connection owns this page. Do not fall through to a different paired board.
export function deviceSettingTarget(usb, wifi, title, capability, version) {
  const wired = usb?.connected === true;
  if (wired && usb.transport === "ble") return { reason: `蓝牙不支持${title}，请使用 USB 或已配对的 Wi-Fi。` };
  if (!wired && !wifi?.wifiConnected) return { reason: "请先通过 USB 或已配对的 Wi-Fi 连接设备。" };
  if (!wired && (wifi.usbActive || !wifiDeviceControlReady(wifi))) {
    return { reason: "设备暂时无法接受 Wi-Fi 设置，请改用 USB 或检查配对。" };
  }
  const boardDeviceId = wired ? usb.boardDeviceId : wifi.boardDeviceId;
  const bootId = wired ? usb.bootId || usb.capabilities?.debugBootId : wifi.bootId;
  const link = wired ? usb : wifiComponentTarget(wifi);
  const validLink = wired
    ? !usb.boardWedged && typeof usb.connectionId === "string" && /^[1-9]\d*$/.test(usb.connectionId)
    : Boolean(link);
  if (!validLink || typeof boardDeviceId !== "string" || !boardDeviceId.trim()) {
    return { reason: "尚未确认设备身份，请等待设备就绪。" };
  }
  if (link.capabilities?.[capability] !== version) {
    return { reason: `当前固件不支持${title}，请先升级固件。` };
  }
  if (typeof bootId !== "string" || !/^[0-9a-f]{16}$/.test(bootId)) {
    return { reason: "尚未确认设备启动状态，请等待设备就绪。" };
  }
  return {
    key: JSON.stringify([wired ? "usb" : "wifi", boardDeviceId, bootId, wired ? usb.connectionId : link.association]),
    boardDeviceId, bootId, connectionId: wired ? usb.connectionId : undefined,
    wifi: wired ? null : wifi, capabilities: link.capabilities,
  };
}

export async function writeDeviceSetting(invoke, target, usbCommand, wifiOperation, settings) {
  if (target.reason) throw new Error(target.reason);
  if (!target.wifi) return invoke(usbCommand, {
    expectedBoardDeviceId: target.boardDeviceId, expectedConnectionId: target.connectionId,
    expectedBootId: target.bootId, ...settings,
  });
  const reply = await wifiDeviceControl(invoke, target.wifi, wifiOperation, settings);
  if (reply?.ok !== true || reply.persisted !== true || reply.boardDeviceId !== target.boardDeviceId
      || reply.bootId !== target.bootId) {
    throw new Error("设备未确认保存，请重新连接后核对设置。");
  }
  return reply;
}
