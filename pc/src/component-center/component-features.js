import {featureView} from './client-feature-view.js';
export {featureView};

import {wifiComponentTarget} from "../lib/wifi-device-control.js";
import {PULSES, TEXT, validInputFlags} from "./desktop-input.js";

export function hasPythonPlugin(component) {
  const sources = component.pcApplication?.content?.[0]?.sources;
  return Object.values(sources ?? {}).some(source => source?.kind === "python");
}

// The native command verifies the current package revision. Run before
// archiving while the installed source is still available for verification.
export async function revokePythonForRemoval(invoke, component) {
  if (!component.isLocal || !component.id || !component.versionHash || !hasPythonPlugin(component)) {
    throw new Error("无法核对此组件的 Python 授权，请重新打开详情。");
  }
  const receipt = await invoke("component_python_request", {
    componentId: component.id, versionHash: component.versionHash, operation: "disable",
  });
  if (receipt?.enabled !== false) throw new Error("未确认撤销 Python 授权，已保留本机源。");
}

// This badge describes setup available in component details. It doesn't read
// or change the grant, and doesn't advertise device-side permission prompts.
export function requiresDetailPermission(component) {
  if (component.isDeviceOnly || component.valid === false) return false;
  return hasPythonPlugin(component) || component.pcApplication?.engine === "pc-fetch-v1";
}

// Never borrow a wireless observation from another USB board or a previous boot.
export function featureTarget(usb, wifi) {
  const trusted = wifi?.controlTrusted === true && wifi?.wifiConnected === true;
  if (usb?.connected && usb.boardDeviceId) {
    const boot = usb.bootId ?? usb.runtime?.bootId;
    const sameBoot = trusted && wifi.boardDeviceId === usb.boardDeviceId && boot && wifi.bootId === boot;
    return {boardDeviceId:usb.boardDeviceId,capabilities:usb.capabilities ?? {},wifiConnected:sameBoot ? true : usb.wifiConnected};
  }
  return trusted ? {boardDeviceId:wifi.boardDeviceId,capabilities:wifiComponentTarget(wifi)?.capabilities ?? {},wifiConnected:true} : null;
}

export function componentFeatures(item,target) {
  if (item?.valid === false || item?.isDeviceOnly) return featureView(null,target);
  const manifest = item?.featureManifest;
  const flags = item?.desktopInput;
  // The native library also recognizes compatible modules published before the manifest field.
  if (validInputFlags(flags) && Array.isArray(manifest?.features)
    && !manifest.features.some(row => row?.pcRequires?.widgetDesktopInput || row?.id === "desktop-input")) {
    const input = {
      id: "desktop-input",
      label: item.desktopKeys === true && (flags & TEXT) ? "窗口键位联动与发送文字"
        : flags === PULSES ? "按键跟随" : flags === TEXT ? "发送文字" : "按键跟随与发送文字",
      paths: ["pc-usb", "paired-pc-wifi"],
      pcRequires: {widgetDesktopInput: "hachi-input-v1"},
    };
    return featureView({...manifest, features: [...manifest.features, input]}, target);
  }
  return featureView(manifest, target);
}
