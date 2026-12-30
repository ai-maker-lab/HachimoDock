import { invoke } from "@tauri-apps/api/core";
import { runFirmwareUpdate } from "./firmware-progress.js";

// Capture only the reviewed identity. Never coerce a native u64 to Number,
// infer a connection from another screen, or change targets after a failure.
export function directWriteTarget({ boardDeviceId, connectionId, bootId, transport = "usb" }) {
  if (!boardDeviceId || !["usb", "ble"].includes(transport)
    || typeof connectionId !== "string" || !/^[1-9][0-9]{0,19}$/.test(connectionId)
    || BigInt(connectionId) > 18446744073709551615n) {
    throw new Error("无法确认设备连接，请刷新后重新确认。");
  }
  return { transport, boardDeviceId, connectionId, bootId: bootId || "" };
}

export function wifiWriteTarget({ boardDeviceId, bootId }) {
  if (!boardDeviceId || !bootId) throw new Error("无法确认无线设备身份，请刷新后重新确认。");
  return { transport: "wifi", boardDeviceId, connectionId: "", bootId };
}

export function updateDeviceFirmware(target, image, confirmedBoardModel) {
  return runFirmwareUpdate(target.transport === "wifi", updateId =>
    invoke("device_update_firmware", { target, image, updateId, confirmedBoardModel }));
}

export function installDeviceComponent(input) {
  return invoke("device_install_component", { input });
}
