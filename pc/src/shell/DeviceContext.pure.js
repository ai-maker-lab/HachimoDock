/**
 * [Input] agentAppearanceMap, enabledAgents, appearances, agentOptions, and a verified P4 USB snapshot.
 * [Output] Pure helpers that preserve verified USB runtime/capability/baud metadata, compare normalized snapshots without forcing Context churn, and stay importable in unit tests without pulling in @tauri-apps/api transitively.
 * [Pos] lib node in pc/src/shell
 * [Sync] If this file changes, update `pc/src/shell/.folder.md`.
 */

import {wifiComponentTarget} from "../lib/wifi-device-control.js";
import {
  appearanceById,
  channelLabelForId,
} from "../lib/agent-appearance-config.js";

export function deviceDisplayId(boardDeviceId) {
  return String(boardDeviceId || "").slice(-6);
}

export function deriveCurrentDisplay(appearanceId, enabledAgents, appearances, agentOptions, activeAgentId = "") {
  const agentId = enabledAgents?.has(activeAgentId) ? activeAgentId : [...(enabledAgents || [])][0] || "";
  return {
    agentId,
    appearance: appearanceById(appearances, appearanceId),
    channelLabel: agentId ? channelLabelForId(agentOptions, agentId) : "",
  };
}

// The device's active pack is the authority for "当前形象". Given a read-only
// observation of the device, decide whether the locally remembered appearance
// id must follow the device. Fails closed: anything malformed or already in
// sync yields null and the display stays untouched.
export function reconcileAppearanceFromDeviceObservation(observation, currentAppearanceId) {
  const slot = observation?.activeSlot;
  const appearanceId = String(observation?.appearanceId || "");
  if (!Number.isInteger(slot) || slot < 0 || slot > 1) return null;
  if (!appearanceId || !/^[A-Za-z0-9._-]+$/.test(appearanceId)) return null;
  if (appearanceId === String(currentAppearanceId || "")) return null;
  return { appearanceId };
}

// A source-video association is useful for display but is not permission to
// delete anything. Only the device's exact active pack can authorize that.
export function appearanceObservation(scope, observation) {
  const [transport, boardDeviceId, bootId, connectionId] = JSON.parse(scope);
  if (!boardDeviceId || !bootId || !["usb", "wifi"].includes(transport) ||
      (transport === "usb" && (!connectionId || typeof connectionId !== "string" ||
        observation?.boardDeviceId !== boardDeviceId || observation.bootId !== bootId ||
        observation.connectionId !== connectionId))) {
    return { scope, status: "changed" };
  }
  const target = reconcileAppearanceFromDeviceObservation(observation, "");
  if (!target) return { scope, status: "unmatched" };
  const { activeSlot, activePackId, appearanceMatch } = observation;
  const exact = appearanceMatch === "pack" && typeof activePackId === "string" &&
    /^[!-~]{1,64}$/.test(activePackId);
  return {
    scope, transport, boardDeviceId, bootId, connectionId,
    appearanceId: target.appearanceId,
    status: exact ? "verified" : "unmatched",
    proof: exact ? JSON.stringify([scope, activeSlot, activePackId, target.appearanceId]) : "",
  };
}

// Only retry a read when the device explicitly reports contention. A timeout
// or malformed response requires a fresh request, never a repeated write.
export async function readAppearanceWhenReady(read, isCurrent, delay = ms => new Promise(resolve => setTimeout(resolve, ms))) {
  const delays = [450, 1100, 2400];
  for (let i = 0; isCurrent(); i++) {
    try {
      const result = await read();
      return isCurrent() ? result : undefined;
    } catch (error) {
      const reason = String(error?.code || error?.message || error);
      if (i >= delays.length || !["appearance_recovery_busy", "appearance_recovery_waiting_quiescence", "usb_busy"].includes(reason)) throw error;
      if (!isCurrent()) return;
      await delay(delays[i]);
    }
  }
}

export function resolveUsbRuntime(status) {
  const explicit = String(status?.runtime || "").trim().toLowerCase();
  if (["esp-p4", "esp32-p4", "esp32_p4", "p4"].includes(explicit)) return "esp-p4";
  if (["linux", "linux-board", "raspberry-pi", "raspberry", "radxa"].includes(explicit)) return "linux";
  if (explicit) return explicit;

  const model = String(status?.deviceModel || "").trim().toLowerCase();
  if (model.includes("esp32-p4") || model.includes("esp-p4")) return "esp-p4";

  const capabilities = status?.capabilities && typeof status.capabilities === "object"
    ? status.capabilities
    : null;
  const assetFormats = Array.isArray(capabilities?.assetFormats)
    ? capabilities.assetFormats
    : Array.isArray(capabilities?.appearance?.formats)
      ? capabilities.appearance.formats
      : [];
  const nativeProtocol = String(
    capabilities?.nativeProtocol || capabilities?.transport?.nativeProtocol || "",
  ).toLowerCase();
  if (
    assetFormats.some((format) => String(format).toLowerCase().startsWith("p4-"))
    || nativeProtocol === "pet-usb-native-v1"
  ) {
    return "esp-p4";
  }
  return "";
}

// The last persisted board and the connected board can diverge on hot-plug.
// An offline binding is removable only while the direct link stays offline.
export function bindingRemovalScope(binding, direct) {
  const board = String(binding?.boardDeviceId || "").trim();
  if (!board) return "";
  if (!direct?.connected) return JSON.stringify([board, "offline"]);
  const status = normalizeUsbStatusPayload(direct);
  if (status.transport !== "usb" || status.boardDeviceId !== board || !status.connectionId) return "";
  return JSON.stringify([board, status.connectionId, status.bootId]);
}

export function normalizeUsbStatusPayload(status) {
  const capabilities = status?.capabilities && typeof status.capabilities === "object"
    ? status.capabilities
    : null;
  // Connection IDs are native u64 values serialized as decimal strings. Never
  // round them through Number, or substitute a local timestamp/generation.
  const rawConnectionId = status?.connectionId;
  const connectionId = status?.connected && typeof rawConnectionId === "string"
    && /^[1-9][0-9]{0,19}$/.test(rawConnectionId)
    && BigInt(rawConnectionId) <= 18446744073709551615n ? rawConnectionId : "";
  const rawBootId = typeof status?.bootId === "string" && status.bootId
    ? status.bootId : capabilities?.debugBootId;
  const bootId = status?.connected && typeof rawBootId === "string"
    && /^[0-9a-f]{16}$/.test(rawBootId) ? rawBootId : "";
  return {
    connectionId,
    bootId,
    connected: !!status?.connected,
    scanState: status?.scanState || "",
    ...(!status?.connected && status?.scanState === "sleeping" && status.sleepWake
      ? { sleepWake: status.sleepWake } : {}),
    boardWedged: !!status?.boardWedged,
    transport: status?.connected ? String(status?.transport || "usb") : "",
    portName: status?.portName || "",
    baudRate: Number(status?.baudRate) || 0,
    boardDeviceId: status?.connected ? status?.boardDeviceId || "" : "",
    runtime: resolveUsbRuntime({ ...status, capabilities }),
    deviceModel: status?.deviceModel || "",
    firmware: status?.firmware || "",
    needsFontCheck: status?.needsFontCheck === true,
    buildId: status?.buildId || "",
    gitSha: status?.gitSha || "",
    buildDirty: !!status?.buildDirty,
    protocolSchema: Number(status?.protocolSchema) || 0,
    wireProtocol: status?.wireProtocol || "",
    capabilities,
  };
}

export function usbStatusSnapshotsEqual(left, right) {
  if (left === right) return true;
  if (!left || !right) return false;
  return left.connected === right.connected
    && (left.boardWedged ?? false) === (right.boardWedged ?? false)
    && left.scanState === right.scanState
    && JSON.stringify(left.sleepWake ?? null) === JSON.stringify(right.sleepWake ?? null)
    && (left.transport || "") === (right.transport || "")
    && left.portName === right.portName
    && left.baudRate === right.baudRate
    && left.boardDeviceId === right.boardDeviceId
    && left.connectionId === right.connectionId
    && left.bootId === right.bootId
    && left.runtime === right.runtime
    && left.deviceModel === right.deviceModel
    && left.firmware === right.firmware
    && left.needsFontCheck === right.needsFontCheck
    && left.buildId === right.buildId
    && left.gitSha === right.gitSha
    && left.buildDirty === right.buildDirty
    && left.protocolSchema === right.protocolSchema
    && left.wireProtocol === right.wireProtocol
    && JSON.stringify(left.capabilities ?? null) === JSON.stringify(right.capabilities ?? null);
}

export function pairedWifiTarget(status) {
  if (status?.wifiConnected !== true || !/^p4-[0-9a-f]{12}$/.test(status.boardDeviceId || "") ||
    !/^[0-9a-f]{16}$/.test(status.bootId || "")) return null;
  // Released WiFi6 builds such as R284 identify the dedicated system-settings
  // firmware by version, but predate an explicit flag in their LAN status.
  const wifi6SettingsFirmware = /^\d+\.\d+\.\d+-p4-r\d+-wifi6$/.test(status.firmware || "");
  return {
    boardDeviceId: status.boardDeviceId,
    bootId: status.bootId,
    address: status.address || "",
    firmware: status.firmware || "",
    bundledFirmwareVersion: status.bundledFirmwareVersion || "",
    firmwareDisposition: status.firmwareDisposition || "unknown",
    needsFontCheck: status.needsFontCheck === true,
    bundledFirmwareRollbackBlocked: status.bundledFirmwareRollbackBlocked === true,
    wifiConnected: true,
    // LAN status is still readable while a desktop holds the board's USB lease.
    // Keep false explicit so pairedWifiTargetsEqual sees the release as well.
    usbActive: Boolean(Number(status.rtcKey) & 2),
    sessionSelection: status.sessionSelection === true,
    selectionDirection: status.selection?.direction || 0,
    selectionSequence: status.selection?.sequence || 0,
    selectionAgent: status.selection?.agentId || "",
    selectionSession: status.selection?.sessionId || "",
    // Older LAN status versions default an absent vault flag to false.
    widgetCredentialStorageReady: status.widgetCredentialStorageReady === true,
    clockSynchronized: status.clockSynchronized === true,
    rebootSupported: status.rebootSupported === true,
    trustedVolume: status.trustedVolume === true,
    globalAudioCues: status.globalAudioCues === true,
    controlTrusted: status.controlTrusted === true,
    wirelessOta: status.wirelessOta === true,
    wirelessRealtime: status.wirelessRealtime === true,
    wirelessVoiceInput: status.wirelessVoiceInput === true,
    componentDelivery: status.componentDelivery === true,
    componentBundle: status.componentBundle === true,
    componentTarget: wifiComponentTarget(status),
    componentTargetError: status.componentTargetError || null,
    centerThumb: status.centerThumb === true && status.componentBundle === true,
    appearanceCapacity: Number.isSafeInteger(status.appearanceCapacity) && status.appearanceCapacity > 0
      ? status.appearanceCapacity : 0,
    inputDoublePress: status.inputDoublePress === true,
    systemSettings: status.systemSettings === true || (status.systemSettings == null && wifi6SettingsFirmware),
    panelControl: status.panelControl === true,
  };
}

export function pairedWifiTargetsEqual(left, right) {
  if (left === right) return true;
  return Boolean(left && right && Object.entries(right).every(([key, value]) =>
    key === "componentTarget" ? JSON.stringify(left[key]) === JSON.stringify(value) : left[key] === value));
}

export function deriveDeviceReachability({ usb, wifi }) {
  const deviceOnline = Boolean(usb?.connected || wifi);
  const onlineBoardDeviceId = usb?.connected
    ? String(usb.boardDeviceId || "").trim()
    : wifi?.boardDeviceId || "";
  return { deviceOnline, onlineBoardDeviceId };
}

// The native manager picks one route. An authenticated LAN status can be
// present for the settings panel while the current display still uses USB.
// Do not pass a previous board or a pre-reboot status to device operations.
export function routedWifi(route, paired) {
  return route?.transport === "wifi" && paired && route.boardDeviceId === paired.boardDeviceId
    && route.bootId === paired.bootId ? paired : null;
}

// A USB event read and an authenticated LAN query can finish in either order.
// Track the native sequence outside React state so an unchanged heartbeat
// does not invalidate every context subscriber.
export function createDeviceSnapshotSink(setUsb, setRoute) {
  let generation = 0n;
  return (snapshot) => {
    const { generation: raw, route, direct } = snapshot ?? {};
    if (typeof raw !== "string" || !/^[1-9][0-9]{0,19}$/.test(raw) || !direct ||
        !["usb", "ble", "wifi", "offline"].includes(route?.transport)) return false;
    const next = BigInt(raw);
    if (next <= generation || next > 18446744073709551615n) return false;
    const selectedDirect = route.transport === "usb" || route.transport === "ble";
    const usb = normalizeUsbStatusPayload(selectedDirect || !direct.connected ? direct : { connected: false });
    if (selectedDirect && (!usb.connected || usb.transport !== route.transport ||
        usb.connectionId !== route.connectionId || usb.boardDeviceId !== route.boardDeviceId ||
        usb.bootId !== route.bootId)) return false;
    generation = next;
    setUsb(current => usbStatusSnapshotsEqual(current, usb) ? current : usb);
    setRoute(current => {
      // A local-only read after sleep has no fresh LAN evidence. Keep the
      // last rendering while the authenticated refresh is still in flight.
      if (!snapshot.lan && route.transport === "offline" && current?.transport === "wifi") return current;
      return current?.transport === route.transport && current.boardDeviceId === route.boardDeviceId &&
        current.bootId === route.bootId && current.connectionId === route.connectionId ? current : route;
    });
    return true;
  };
}
