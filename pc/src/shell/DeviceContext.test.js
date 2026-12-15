

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

import {
  bindingRemovalScope,
  deriveCurrentDisplay,
  deriveDeviceReachability,
  normalizeUsbStatusPayload,
  pairedWifiTarget,
  pairedWifiTargetsEqual,
  preferredCompanionLinks,
  reconcileAppearanceFromDeviceObservation,
  resolveUsbRuntime,
  usbStatusSnapshotsEqual,
} from "./DeviceContext.pure.js";
import { createStatusReconciler } from "../lib/status-reconciler.js";
import { isFirmwareUpdating, runFirmwareUpdate } from "../lib/firmware-progress.js";
import { componentPetVoice } from "../lib/component-pet-voice.js";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "DeviceContext.jsx"), "utf8");

const APPEARANCES = [
  { id: "ap-a", name: "Terrier" },
  { id: "ap-b", name: "Westie" },
];
const AGENTS = [
  { id: "codex", label: "ChatGPT（Codex）", detected: true },
  { id: "claude-code", label: "Claude", detected: true },
];

test("deriveCurrentDisplay returns the active global appearance with Agent + label", () => {
  const out = deriveCurrentDisplay(
    "ap-a",
    new Set(["codex"]),
    APPEARANCES,
    AGENTS,
    "codex",
  );
  assert.equal(out.agentId, "codex");
  assert.equal(out.appearance?.id, "ap-a");
  assert.equal(out.channelLabel, "ChatGPT（Codex）");
});

test("deriveCurrentDisplay returns null appearance when no appearance id is configured", () => {
  const out = deriveCurrentDisplay("", new Set(), APPEARANCES, AGENTS);
  assert.equal(out.agentId, "");
  assert.equal(out.appearance, null);
});

test("deriveCurrentDisplay falls back to the first enabled Agent when the active id is not enabled", () => {
  const out = deriveCurrentDisplay(
    "ap-b",
    new Set(["codex"]),
    APPEARANCES,
    AGENTS,
    "claude-code",
  );
  assert.equal(out.agentId, "codex");
  assert.equal(out.appearance?.id, "ap-b");
});

test("provider source exposes useDeviceContext and DeviceContextProvider", () => {
  assert.match(source, /export function DeviceContextProvider\s*\(/);
  assert.match(source, /export function useDeviceContext\s*\(/);
});

test("first scan persists a detected choice only when there is no saved selection", () => {
  assert.match(source, /pickFirstDetectedAgentId\(detected, "codex"\)/);
  assert.match(source, /const needsInitialSelection = !bridgeEnabled/);
  assert.match(source, /onlyIfUnset: true/);
  assert.match(source, /selectedAgentId: activeAgentId/);
});

test("provider centralizes the documented polling and bridge invocations", () => {
  // No new Tauri commands — strictly re-uses existing ones from the dashboards.
  for (const command of [
    "usb_get_status",
    "usb_scan_devices",
    "usb_connect",
    "load_bridge_profile",
    "load_device_bindings",
    "detect_local_agents",
  ]) {
    assert.match(source, new RegExp(`["']${command}["']`), `expected provider to invoke ${command}`);
  }
});

test("provider hydrates the active channel from bridge profile instead of stale localStorage only", () => {
  assert.match(source, /const loadBridgeSelection = useCallback/);
  assert.match(source, /invoke\(["']load_bridge_profile["']\)/);
  assert.match(source, /profile\?\.selectedAgentId/);
  assert.match(source, /profile\?\.enabledAgents/);
  assert.match(source, /setEnabledAgents\(bridgeEnabled\)/);
  assert.match(source, /saveEnabledAgents\(bridgeEnabled\)/);
});

test("provider polls USB status but does not auto-connect inside the polling effect", () => {
  const pollEffect = source.match(/\/\/ --- USB status poll[\s\S]*?\n  \}, \[[^\]]*\]\);/);
  assert.ok(pollEffect, "expected USB status poll effect");
  assert.match(pollEffect[0], /usb_get_status/);
  assert.doesNotMatch(pollEffect[0], /["']usb_scan_devices["']/);
  assert.doesNotMatch(pollEffect[0], /["']usb_connect["']/);
  assert.doesNotMatch(source, /usb auto-connect failed/);
});

test("provider obtains Wi-Fi reachability from the authenticated paired status", () => {
  assert.match(source, /invoke\("lan_connection_snapshot"\)/);
  assert.match(source, /watchWifi = !wired \|\| wifiSettingsOpen/);
  assert.match(source, /preferredCompanionLinks\(direct, pairedStatus\)/);
  assert.match(source, /status && pairedWifiTarget\(status\)/);
  assert.match(source, /activeBoardDeviceId = onlineBoardDeviceId \|\| binding\?\.boardDeviceId/);
  assert.match(source, /deriveDeviceReachability\(\{ usb, wifi \}\)/);
});

test("companion routing uses USB, then online paired Wi-Fi, then BLE", () => {
  const usb = { connected: true, transport: "usb", boardDeviceId: "p4-000000000001" };
  const ble = { connected: true, transport: "ble", boardDeviceId: "p4-000000000002" };
  const wifi = pairedWifiTarget({
    boardDeviceId: "p4-000000000003", bootId: "0123456789abcdef", wifiConnected: true,
  });
  const offline = pairedWifiTarget({ ...wifi, wifiConnected: false });

  assert.deepEqual(preferredCompanionLinks(usb, wifi), { usb, wifi: null });
  const wifiPreferred = preferredCompanionLinks(ble, wifi);
  assert.equal(wifiPreferred.usb.connected, false);
  assert.equal(wifiPreferred.wifi, wifi);
  assert.equal(deriveDeviceReachability(wifiPreferred).onlineBoardDeviceId, wifi.boardDeviceId);
  assert.deepEqual(preferredCompanionLinks(ble, offline), { usb: ble, wifi: null });
});

test("USB status normalization keeps P4 capability metadata", () => {
  const out = normalizeUsbStatusPayload({
    connected: true,
    portName: "COM15",
    baudRate: 4_000_000,
    boardDeviceId: "p4-devkit-001",
    runtime: "esp-p4",
    deviceModel: "ESP32-P4",
    firmware: "0.1.0-p4",
    buildId: "0.1.0-p4+abc123-dirty",
    gitSha: "abc123",
    buildDirty: true,
    protocolSchema: 4,
    wireProtocol: "pet-usb-jsonl-v2",
    capabilities: { usbOnly: true },
  });

  assert.equal(out.connected, true);
  assert.equal(out.runtime, "esp-p4");
  assert.equal(out.baudRate, 4_000_000);
  assert.equal(out.capabilities.usbOnly, true);
  assert.equal(out.buildId, "0.1.0-p4+abc123-dirty");
  assert.equal(out.gitSha, "abc123");
  assert.equal(out.buildDirty, true);
  assert.equal(out.protocolSchema, 4);
});

test("USB status equality suppresses unchanged snapshots but preserves meaningful changes", () => {
  const first = normalizeUsbStatusPayload({
    connected: true,
    portName: "COM15",
    baudRate: 4_000_000,
    boardDeviceId: "p4-devkit-001",
    runtime: "esp-p4",
    firmware: "0.1.0-p4",
    capabilities: { appearance: { formats: ["p4-h264-v1"] } },
  });
  const same = normalizeUsbStatusPayload({
    connected: true,
    portName: "COM15",
    baudRate: 4_000_000,
    boardDeviceId: "p4-devkit-001",
    runtime: "esp-p4",
    firmware: "0.1.0-p4",
    capabilities: { appearance: { formats: ["p4-h264-v1"] } },
  });

  assert.equal(usbStatusSnapshotsEqual(first, same), true);
  assert.equal(usbStatusSnapshotsEqual(first, { ...same, firmware: "0.1.1-p4" }), false);
  assert.equal(usbStatusSnapshotsEqual(first, { ...same, buildId: "0.1.0-p4+other" }), false);
});

test("provider keeps USB status polling single-flight and reuses unchanged state", () => {
  const pollEffect = source.match(/\/\/ --- USB status poll[\s\S]*?\n  \}, \[[^\]]*\]\);/);
  assert.ok(pollEffect, "expected USB status poll effect");
  assert.match(pollEffect[0], /if \(cancelled \|\| inFlight\) return/);
  assert.match(pollEffect[0], /inFlight = true/);
  assert.match(pollEffect[0], /finally\s*\{[\s\S]*inFlight = false/);
  assert.match(pollEffect[0], /usbStatusSnapshotsEqual\(currentUsb, nextUsb\) \? currentUsb : nextUsb/);
});

test("USB runtime comes from handshake metadata and never from a COM number", () => {
  assert.equal(resolveUsbRuntime({ portName: "COM3" }), "");
  assert.equal(resolveUsbRuntime({ portName: "COM5" }), "");
  assert.equal(resolveUsbRuntime({ deviceModel: "ESP32-P4 RISC-V Dual-Core" }), "esp-p4");
  assert.equal(resolveUsbRuntime({
    capabilities: { appearance: { formats: ["p4-mjpeg-v1"] } },
  }), "esp-p4");
  assert.equal(resolveUsbRuntime({ runtime: "radxa" }), "linux");
});

test("P4 reachability prefers USB and uses authenticated Wi-Fi when USB disconnects", () => {
  const usb = normalizeUsbStatusPayload({
    connected: true,
    boardDeviceId: "p4-devkit-001",
    runtime: "esp-p4",
    capabilities: { usbOnly: true },
  });
  const connected = deriveDeviceReachability({
    usb,
  });
  assert.equal(connected.deviceOnline, true);
  assert.equal(connected.onlineBoardDeviceId, "p4-devkit-001");

  const disconnected = deriveDeviceReachability({
    usb: { ...usb, connected: false, boardDeviceId: "" },
  });
  assert.equal(disconnected.deviceOnline, false);
  assert.equal(disconnected.onlineBoardDeviceId, "");
  const status = { boardDeviceId: "p4-123456789abc", wifiConnected: true, bootId: "0123456789abcdef" };
  assert.equal(pairedWifiTarget({ ...status, boardDeviceId: "p4-other" }), null);
  assert.equal(pairedWifiTarget({ ...status, wifiConnected: false }), null);
  assert.equal(pairedWifiTarget({ ...status, bootId: "" }), null);
  const wifi = pairedWifiTarget(status);
  assert.equal(pairedWifiTarget({ ...status, centerThumb: true, componentBundle: true }).centerThumb, true);
  assert.equal(pairedWifiTarget({ ...status, centerThumb: true }).centerThumb, false);
  assert.equal(pairedWifiTarget({ ...status, centerThumb: 1, componentBundle: true }).centerThumb, false);
  const wifiCapabilities = { globalAudioCues: true, trustedVolume: true, controlTrusted: true, wirelessOta: true, componentDelivery: true, appearanceCapacity: 8388608, panelControl: true };
  assert.deepEqual(wifi, { boardDeviceId: status.boardDeviceId, bootId: status.bootId,
    address: "", firmware: "", bundledFirmwareVersion: "", bundledFirmwareRollbackBlocked: false, wifiConnected: true, usbActive: false,
    sessionSelection: false, selectionDirection: 0, selectionSequence: 0, selectionAgent: "", selectionSession: "",
    clockSynchronized: false, widgetCredentialStorageReady: false, rebootSupported: false, wirelessRealtime: false, wirelessVoiceInput: false,
    globalAudioCues: false, trustedVolume: false, controlTrusted: false, wirelessOta: false, componentDelivery: false, componentBundle: false, componentTarget: null, componentTargetError: null, centerThumb: false,
    appearanceCapacity: 0, inputDoublePress: false, systemSettings: false, panelControl: false });
  assert.deepEqual(pairedWifiTarget({ ...status, ...wifiCapabilities }), { ...wifi, ...wifiCapabilities });
  assert.deepEqual(deriveDeviceReachability({ usb, wifi }), connected);
  assert.deepEqual(deriveDeviceReachability({ usb: { connected: false }, wifi }), {
    deviceOnline: true, onlineBoardDeviceId: status.boardDeviceId,
  });
});

test("Wi-Fi status reconciliation preserves version and recovery information", () => {
  const status = { boardDeviceId: "p4-123456789abc", bootId: "0123456789abcdef", wifiConnected: true,
    address: "192.168.1.12", firmware: "0.7.103-p4-r285-wifi6", bundledFirmwareVersion: "0.7.103-p4-r286-wifi6" };
  const old = pairedWifiTarget(status);
  assert.equal(old.address, status.address);
  assert.equal(old.firmware, status.firmware);
  assert.equal(old.bundledFirmwareVersion, status.bundledFirmwareVersion);
  assert.equal(pairedWifiTargetsEqual(old, pairedWifiTarget({ ...status, bundledFirmwareRollbackBlocked: true })), false);
  assert.equal(pairedWifiTargetsEqual(old, pairedWifiTarget({ ...status })), true);
  assert.equal(pairedWifiTargetsEqual(old, pairedWifiTarget({ ...status, firmware: status.bundledFirmwareVersion })), false);
  assert.equal(pairedWifiTargetsEqual(old, pairedWifiTarget({ ...status, address: "192.168.1.13" })), false);
  assert.equal(pairedWifiTargetsEqual(old, null), false);
});

test("Wi-Fi stays online and publishes both edges of a device-side USB lease", () => {
  const status = { boardDeviceId: "p4-123456789abc", bootId: "0123456789abcdef", wifiConnected: true };
  const online = pairedWifiTarget(status);
  for (const rtcKey of [5, 253]) {
    const free = pairedWifiTarget({ ...status, rtcKey });
    const busy = pairedWifiTarget({ ...status, rtcKey: rtcKey | 2 });
    assert.equal(pairedWifiTargetsEqual(online, free), true);
    assert.equal(busy.usbActive, true);
    assert.equal(busy.wifiConnected, true);
    assert.equal(pairedWifiTargetsEqual(free, busy), false);
    assert.equal(pairedWifiTargetsEqual(busy, free), false);
  }
});

test("authenticated Wi-Fi keeps double-press capability and recognizes released WiFi6 system settings", () => {
  const status = { boardDeviceId: "p4-123456789abc", bootId: "0123456789abcdef", wifiConnected: true,
    firmware: "0.7.103-p4-r284-wifi6", inputDoublePress: true };
  assert.equal(pairedWifiTarget(status).inputDoublePress, true);
  assert.equal(pairedWifiTarget(status).systemSettings, true);
  assert.equal(pairedWifiTarget({ ...status, systemSettings: false }).systemSettings, false);
  assert.equal(pairedWifiTarget({ ...status, firmware: "0.7.103-p4-r284-pico" }).systemSettings, false);
  assert.equal(pairedWifiTarget({ ...status, firmware: "0.7.103-p4-r284" }).systemSettings, false);
  assert.equal(pairedWifiTarget({ ...status, wifiConnected: false }), null);
});

test("provider hydrates followed channels locally without network availability reconciliation", () => {
  assert.match(source, /selectedAgentId: activeAgentId/);
  assert.match(source, /setActiveAgentId\(selected\)/);
  assert.doesNotMatch(source, /check_device_availability/);
});

test("provider exposes manual USB serial rescan and connect action", () => {
  assert.match(source, /const\s+rescanUsbDevices\s*=\s*useCallback\(\s*async\s*\(\)\s*=>/);
  assert.match(source, /invoke\(["']usb_scan_devices["']\)/);
  assert.match(source, /invoke\(["']usb_connect["'],\s*\{\s*portName(?:\s*:|\s*\})/);
  assert.match(source, /for\s*\(const device of list\)/);
  assert.match(source, /candidateStatus\.connected/);
  assert.match(source, /rescanUsbDevices/);
});

test("provider exposes a focused force-refresh for immediate picker use", () => {
  assert.match(source, /const\s+loadAppearancesData\s*=\s*useCallback\(\s*async\s*\(\{\s*force\s*=\s*false\s*\}\s*=\s*\{\}\)\s*=>/);
  assert.match(source, /listAppearances\(\{\s*force\s*\}\)/);
  assert.match(source, /const\s+refreshAppearances\s*=\s*useCallback\([\s\S]*loadAppearancesData\(\{\s*force:\s*true\s*\}\)/);
  assert.match(source, /refreshAppearances,\s*\n\s*refresh,/);
});

test("USB rescan yields to OTA even when enumeration started first and resumes after release", async () => {
  const body = source.match(/const rescanUsbDevices = useCallback\((async \(\) => \{[\s\S]*?\n  \}), \[\]\);/)[1];
  const calls = [];
  const invoke = async command => {
    calls.push(command);
    if (command === "usb_scan_devices") return [{ portName: "mock-port" }];
    return { connected: false };
  };
  const scan = new Function("invoke", "isFirmwareUpdating", "normalizeUsbStatusPayload", "setUsb", `return ${body}`)(
    invoke, isFirmwareUpdating, normalizeUsbStatusPayload, () => calls.push("setUsb"),
  );
  const pending = scan();
  await runFirmwareUpdate(false, async () => {
    assert.equal(await pending, null);
    assert.equal(await scan(), null);
    assert.deepEqual(calls, ["usb_scan_devices"]);
  }, async () => {});
  await scan();
  assert.deepEqual(calls.slice(1), ["usb_scan_devices", "usb_connect", "usb_get_status", "setUsb"]);
});

test("provider exposes a deduplicated Agent refresh with low-frequency focus-based stale scanning", () => {
  assert.match(source, /const\s+AGENT_SCAN_FOCUS_STALE_MS\s*=\s*5\s*\*\s*60_000/);
  assert.match(source, /const\s+\[agentScan,\s*setAgentScan\]\s*=\s*useState/);
  assert.match(source, /agentScanRequestRef/);
  assert.match(source, /const\s+refreshAgents\s*=\s*useCallback\(\s*async\s*\(\)\s*=>/);
  assert.match(source, /if\s*\(agentScanRequestRef\.current\)\s*return\s+agentScanRequestRef\.current/);
  assert.match(source, /window\.addEventListener\("focus",\s*refreshIfStale\)/);
  assert.match(source, /document\.addEventListener\("visibilitychange",\s*refreshIfStale\)/);
  assert.match(source, /elapsed\s*<\s*AGENT_SCAN_FOCUS_STALE_MS/);
  assert.doesNotMatch(source, /setInterval\(refreshAgents/);
});

test("device appearance stays global while the selected Session source only changes Agent focus", () => {
  const current = source.slice(source.indexOf("const currentDisplay"), source.indexOf("const deviceConnected"));
  assert.match(current, /deriveCurrentDisplay\(/);
  assert.match(current, /appearanceId \|\| BUILTIN_TERRIER_APPEARANCE_ID/);
  assert.match(current, /enabledAgents,/);
  assert.match(current, /activeAgentId,/);
  assert.doesNotMatch(current, /appearanceAgentId|agentAppearanceMap/);
  const remember = source.slice(source.indexOf("const rememberAgent"), source.indexOf("const enableQueuedAgent"));
  assert.doesNotMatch(remember, /setAppearanceAgentId/);
  assert.match(remember, /changeSources\("select", id\)/);
  const usbApply = source.slice(
    source.indexOf("const applyDesktopPet = useCallback"),
    source.indexOf("const rememberAgent"),
  );
  assert.match(usbApply, /const currentAppearanceId = currentDisplay\.appearance\?\.id/);
  assert.match(usbApply, /applyDesktopPetAssignment\(/);
  assert.match(usbApply, /confirmAppearance\(appearance\.id\)/);
});

test("removing a queued Agent keeps the last one and moves focus when needed", () => {
  const change = source.slice(source.indexOf("const changeSources"), source.indexOf("const rememberAgent"));
  assert.match(change, /updateFollowQueue\(current, operation, id, intent\)/);
  assert.match(change, /invoke\("save_agent_selection"/);
  const remove = source.slice(source.indexOf("const removeQueuedAgent"), source.indexOf("const cancelAppearanceSync"));
  assert.match(remove, /changeSources\("remove", id\)/);
  assert.match(remove, /已关闭/);
});

test("provider exposes the documented context shape fields", () => {
  for (const field of [
    "binding",
    "setBinding",
    "usb",
    "wifi",
    "wifiPairing",
    "pairedStatus",
    "wifiReadError",
    "setWifiSettingsOpen",
    "readWifiStatus",
    "activeBoardDeviceId",
    "realtimeWifiReady",
    "deviceOnline",
    "onlineBoardDeviceId",
    "deviceConnected",
    "appearances",
    "enabledAgents",
    "activeAgentId",
    "selectedAgentId",
    "agentOptions",
    "agentScan",
    "currentDisplay",
    "currentComponent",
    "currentComponentTarget",
    "appearanceSync",
    "appearanceRecovery",
    "realtimeChat",
    "usageHelp",
    "setUsageHelp",
    "startRealtimeChat",
    "stopRealtimeChat",
    "applyDesktopPet",
    "rememberAgent",
    "enableQueuedAgent",
    "removeQueuedAgent",
    "cancelAppearanceSync",
    "rescanUsbDevices",
    "recoverAppearanceSerial",
    "getAppearanceSerialResetRequired",
    "refreshAgents",
    "refreshAppearances",
    "refresh",
  ]) {
    assert.match(source, new RegExp(`\\b${field}\\b`), `expected context field ${field}`);
  }
});

test("provider reuses applyDesktopPetAssignment from lib (does not re-implement)", () => {
  assert.match(source, /from\s+["'][^"']*desktop-pet-assignment[^"']*["']/);
  assert.match(source, /applyDesktopPetAssignment\(/);
});

test("provider owns appearance USB sync progress so dashboard tab switches keep the task visible", () => {
  assert.match(source, /const\s+\[appearanceSync,\s*setAppearanceSync\]\s*=\s*useState/);
  assert.match(source, /appearanceSyncTokenRef/);
  assert.match(source, /setAppearanceSync\(\(current\)\s*=>\s*\(\{\s*pending:\s*true/);
  assert.match(
    source,
    /setAppearanceSync\(\{\s*pending:\s*false,\s*cancelling:\s*false,\s*progress:\s*null/,
  );
  assert.match(source, /onProgress\?\.\(progress\)/);
});

test("provider exposes a persistent appearance USB cancellation action", () => {
  assert.match(source, /const\s+cancelAppearanceSync\s*=\s*useCallback/);
  assert.match(source, /invoke\("usb_cancel_appearance_sync", \{ requestId: owner\.requestId \}\)/);
  assert.match(source, /cancelling:\s*true/);
  assert.match(source, /正在中断 USB 形象传输/);
});

test("provider resolves currentComponent through the exact USB or SSH target", () => {
  assert.match(source, /readActiveComponentForTarget/);
  assert.match(source, /readConfiguredComponentSshHost/);
  assert.match(source, /const currentComponentTarget = useMemo/);
  assert.match(source, /transport: "usb", boardDeviceId/);
  assert.match(source, /transport: "ssh", sshHost/);
  assert.match(source, /readActiveComponentForTarget\(currentComponentTarget\)/);
});


test("USB identity retains native decimal u64 and verified boot IDs without local substitution", () => {
 const raw={connected:true,runtime:"esp-p4",boardDeviceId:"board",connectionId:"18446744073709551615",bootId:"0011223344556677"};
 const before=normalizeUsbStatusPayload(raw);
 assert.equal(before.connectionId,raw.connectionId);assert.equal(before.bootId,raw.bootId);
 assert.equal(usbStatusSnapshotsEqual(before,normalizeUsbStatusPayload({...raw,connectionId:"18446744073709551614"})),false);
 assert.equal(usbStatusSnapshotsEqual(before,normalizeUsbStatusPayload({...raw,bootId:"8899aabbccddeeff"})),false);
 assert.equal(usbStatusSnapshotsEqual(before,normalizeUsbStatusPayload(raw)),true);
});


test("supported Wi-Fi appearance changes verify the native pack before confirming locally", () => {
  const flow = source.slice(source.indexOf("const applyWifiDesktopPet"), source.indexOf("const applyDesktopPet"));
  assert.match(flow, /invoke\("lan_sync_appearance",/);
  assert.match(flow, /\["alreadyActive", "activated", "uploaded"\]\.includes\(outcome\)/);
  assert.match(flow, /setWifiAppearance\(\{ boardDeviceId: wifi\.boardDeviceId, bootId: wifi\.bootId, appearanceId: appearance\.id \}\)/);
  assert.match(flow, /confirmAppearance\(appearance\.id\)/);
  assert.doesNotMatch(flow, /lan_follow_agent/);
});

test("LAN snapshots retain capabilities only for the authenticated board, association and boot",()=>{
  const identity={boardDeviceId:"p4-0123456789ab",bootId:"0123456789abcdef",association:2};
  const status={...identity,wifiConnected:true,controlTrusted:true,componentBundle:true,
    componentTarget:{...identity,capabilities:{widgetWasm:"hachi-wasm-v1"}}};
  const first=pairedWifiTarget(status);
  assert.deepEqual(first.componentTarget,status.componentTarget);
  assert.equal(pairedWifiTargetsEqual(first,pairedWifiTarget(structuredClone(status))),true);
  assert.equal(pairedWifiTargetsEqual(first,pairedWifiTarget({...status,componentTarget:{...status.componentTarget,association:3}})),false);
  assert.equal(pairedWifiTarget({...status,bootId:"0000000000000001"}).componentTarget,null);
  assert.equal(pairedWifiTarget({...status,controlTrusted:false}).componentTarget,null);
});

test("offline scan progress updates the UI only when the reason changes", () => {
  const snapshot = scanState => normalizeUsbStatusPayload({ connected: false, scanState });
  assert.equal(usbStatusSnapshotsEqual(snapshot("missing"), snapshot("unresponsive")), false);
  assert.equal(usbStatusSnapshotsEqual(snapshot("unresponsive"), snapshot("unresponsive")), true);
});

test("BLE transport metadata is preserved and foreground focus triggers link refresh", () => {
  const ble = normalizeUsbStatusPayload({
    connected: true,
    transport: "ble",
    portName: "BLE",
    boardDeviceId: "p4-aabbccddeeff",
    connectionId: "9223372036854775809",
    bootId: "0123456789abcdef",
    runtime: "esp-p4",
    capabilities: { ble: true, bleBubbleFont: true },
  });
  assert.equal(ble.transport, "ble");
  assert.equal(ble.connected, true);
  assert.equal(usbStatusSnapshotsEqual(ble, normalizeUsbStatusPayload({ ...ble, transport: "usb" })), false);
  assert.equal(normalizeUsbStatusPayload({ connected: false, transport: "ble" }).transport, "");

  const pollEffect = source.match(/\/\/ --- USB status poll[\s\S]*?\n  \}, \[[^\]]*\]\);/);
  assert.ok(pollEffect, "expected USB/BLE status poll effect");
  assert.match(pollEffect[0], /window\.addEventListener\("focus",\s*requestRefresh\)/);
  assert.match(pollEffect[0], /document\.addEventListener\("visibilitychange",\s*onVisibilityRefresh\)/);
});

test("reconcileAppearanceFromDeviceObservation follows the device pack and fails closed", () => {
  assert.deepEqual(
    reconcileAppearanceFromDeviceObservation({ activeSlot: 1, appearanceId: "ap-b" }, "ap-a"),
    { appearanceId: "ap-b" },
  );
  assert.deepEqual(
    reconcileAppearanceFromDeviceObservation({ activeSlot: 0, appearanceId: "builtin-terrier" }, "ap-a"),
    { appearanceId: "builtin-terrier" },
  );
  assert.equal(reconcileAppearanceFromDeviceObservation({ activeSlot: 1, appearanceId: "ap-a" }, "ap-a"), null);
  assert.deepEqual(reconcileAppearanceFromDeviceObservation({ activeSlot: 1, appearanceId: "ap-a" }, ""), { appearanceId: "ap-a" });
  assert.equal(reconcileAppearanceFromDeviceObservation({ activeSlot: 1, appearanceId: "" }, "ap-a"), null);
  assert.equal(reconcileAppearanceFromDeviceObservation({ activeSlot: 2, appearanceId: "ap-b" }, "ap-a"), null);
  assert.equal(reconcileAppearanceFromDeviceObservation({ activeSlot: 1 }, "ap-a"), null);
  assert.equal(reconcileAppearanceFromDeviceObservation({ activeSlot: 1, appearanceId: "bad id" }, "ap-a"), null);
  assert.equal(reconcileAppearanceFromDeviceObservation(null, "ap-a"), null);
});

test("display reconciliation is read-only, device-authoritative and never preempts a live click", () => {
  assert.match(source, /usb_query_active_appearance/);
  assert.match(source, /lan_query_active_appearance/);
  assert.match(source, /scope !== observationScopeRef.current/);
  assert.match(source, /generation !== appearanceSyncTokenRef.current/);
  assert.match(source, /target.appearanceId !== readActiveAppearanceId\(\)/);
  assert.match(source, /listen\("usb-sync-progress"/);
  assert.match(source, /scheduleAppearanceReconcile\(\);/);
  // The click path still confirms only after the native sync resolved.
  const usbApply = source.slice(
    source.indexOf("const applyDesktopPet = useCallback"),
    source.indexOf("const pushToast"),
  );
  const confirmed = usbApply.indexOf("confirmAppearance(appearance.id)");
  const resolved = usbApply.indexOf("applyDesktopPetAssignment({");
  assert.ok(resolved >= 0 && confirmed > resolved, "confirmAppearance must stay after the awaited assignment");
});

test("hidden window keeps component_speech_set_pet_voice 5s heartbeat alive", () => {
  const match = source.match(
    /useEffect\(\(\) => \{\s*\n\s*const input = componentPetVoice\(currentDisplay\.appearance, usb, wifi\);([\s\S]*?)\n  \}, \[currentDisplay\.appearance/,
  );
  assert.ok(match, "expected componentVoiceSync effect");
  const body = `const input = componentPetVoice(currentDisplay.appearance, usb, wifi);${match[1]}`;
  const runEffect = new Function(
    "componentPetVoice", "currentDisplay", "usb", "wifi", "componentVoiceSync",
    "setInterval", "clearInterval", "document",
    body,
  );
  const calls = [];
  let intervalFn = null;
  let intervalMs = 0;
  let cleared = false;
  const fakeDoc = { hidden: true };
  const appearance = { id: "pet-a", personaVoice: { voice: { speaker: "voice-a" } } };
  const wifi = { wifiConnected: true, controlTrusted: true, boardDeviceId: "p4-0123456789ab", bootId: "0123456789abcdef" };
  const dispose = runEffect(
    componentPetVoice,
    { appearance },
    { connected: false },
    wifi,
    { current: (payload) => calls.push(payload) },
    (fn, ms) => { intervalFn = fn; intervalMs = ms; return 42; },
    (id) => { if (id === 42) cleared = true; },
    fakeDoc,
  );
  assert.equal(intervalMs, 5000);
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0]?.route, { wifi: wifi.bootId });
  // Must keep firing while minimized/hidden so pet voice TTS stays armed.
  intervalFn();
  intervalFn();
  assert.equal(calls.length, 3);
  assert.deepEqual(calls[2]?.route, { wifi: wifi.bootId });
  dispose();
  assert.equal(cleared, true);
  assert.equal(calls.at(-1), null);
});

test("Wi-Fi polling refreshes on a slower background cadence when hidden and avoids synthetic disconnect wipe on stale focus", async () => {
  const match = source.match(
    /useEffect\(\(\) => \{\s*\n\s*if \(!watchWifi\) \{([\s\S]*?)\n  \}, \[watchWifi, wifiRoute\]\);/,
  );
  assert.ok(match, "expected watchWifi effect");
  const body = `if (!watchWifi) {${match[1]}`;
  const runEffect = new Function(
    "watchWifi", "wifiRoute", "createStatusReconciler", "boundedLanRead", "invoke", "listen",
    "pairedWifiTarget", "pairedWifiTargetsEqual", "setWifiStatus", "setWifiReadError",
    "setObservedRoute", "setWifiPairing", "wifiRefresh", "LAN_AGENT_PAIRING_UPDATED",
    "WIFI_STATUS_POLL_MS", "WIFI_STATUS_HIDDEN_POLL_TICKS", "WIFI_STATUS_HIDDEN_POLL_MS", "WIFI_STATUS_STALE_MS",
    "setInterval", "clearInterval", "window", "document", "Date",
    body,
  );
  const flush = async () => { for (let i = 0; i < 8; i += 1) await Promise.resolve(); };
  let now = 1_000_000;
  const FakeDate = { now: () => now };
  const snapshots = [];
  let wifiStatus = null;
  const statusHistory = [];
  let wifiError = "";
  const errorHistory = [];
  const winListeners = new Map();
  const docListeners = new Map();
  let intervalFn = null;
  const fakeWindow = {
    addEventListener: (name, fn) => winListeners.set(name, fn),
    removeEventListener: (name, fn) => { if (winListeners.get(name) === fn) winListeners.delete(name); },
  };
  const fakeDoc = {
    hidden: false,
    addEventListener: (name, fn) => docListeners.set(name, fn),
    removeEventListener: (name, fn) => { if (docListeners.get(name) === fn) docListeners.delete(name); },
  };
  const onlineBoot1 = {
    address: "192.168.1.20",
    status: {
      boardDeviceId: "p4-0123456789ab",
      bootId: "0123456789abcdef",
      wifiConnected: true,
      controlTrusted: true,
      panelControl: true,
    },
  };
  const onlineBoot2 = {
    address: "192.168.1.20",
    status: { ...onlineBoot1.status, bootId: "fedcba9876543210" },
  };

  const dispose = runEffect(
    true, "lan", createStatusReconciler, (promise) => promise,
    (cmd) => {
      assert.equal(cmd, "lan_connection_snapshot");
      return new Promise((resolve, reject) => snapshots.push({ resolve, reject }));
    },
    () => Promise.resolve(() => {}),
    pairedWifiTarget, pairedWifiTargetsEqual,
    (next) => {
      wifiStatus = typeof next === "function" ? next(wifiStatus) : next;
      statusHistory.push(wifiStatus);
    },
    (next) => {
      wifiError = typeof next === "function" ? next(wifiError) : next;
      errorHistory.push(wifiError);
    },
    () => {},
    () => {},
    { current: null },
    "lan-agent-pairing-updated",
    5_000, 3, 15_000, 15_000,
    (fn) => { intervalFn = fn; return 7; },
    () => {},
    fakeWindow, fakeDoc, FakeDate,
  );

  // Initial snapshot resolves online.
  assert.equal(snapshots.length, 1);
  snapshots[0].resolve(onlineBoot1);
  await flush();
  assert.equal(wifiStatus?.bootId, "0123456789abcdef");
  const initialRef = wifiStatus;

  // Minimize window: first two 5s ticks skip, 3rd tick (15s) refreshes and picks up a reboot bootId.
  fakeDoc.hidden = true;
  now += 5_000;
  intervalFn();
  assert.equal(snapshots.length, 1);
  now += 5_000;
  intervalFn();
  assert.equal(snapshots.length, 1);
  now += 5_000;
  intervalFn();
  assert.equal(snapshots.length, 2);
  // Existing wifiStatus stays intact while the background refresh is in flight.
  assert.equal(wifiStatus, initialRef);
  snapshots[1].resolve(onlineBoot2);
  await flush();
  assert.equal(wifiStatus?.bootId, "fedcba9876543210");
  const rebootedRef = wifiStatus;

  // Simulate long sleep/background pause past WIFI_STATUS_STALE_MS, then focus window.
  now += 60_000;
  fakeDoc.hidden = false;
  const historyLenBeforeFocus = statusHistory.length;
  winListeners.get("focus")({ type: "focus" });
  assert.equal(snapshots.length, 3);
  // Must NOT eagerly wipe wifiStatus to null or set an error while the fresh snapshot is in flight.
  assert.equal(wifiStatus, rebootedRef);
  assert.equal(statusHistory.length, historyLenBeforeFocus);
  assert.equal(wifiError, "");
  // Same online device returns: reference stays identical with zero offline flicker.
  snapshots[2].resolve(onlineBoot2);
  await flush();
  assert.equal(wifiStatus, rebootedRef);
  assert.equal(statusHistory.slice(historyLenBeforeFocus).includes(null), false);

  // If a pre-sleep snapshot hung and then the device actually went offline, stale focus replaces it
  // and clears wifiStatus only once the fresh snapshot confirms offline/error.
  now += 5_000;
  intervalFn();
  assert.equal(snapshots.length, 4); // pre-sleep hung request
  now += 60_000;
  winListeners.get("focus")({ type: "focus" });
  assert.equal(snapshots.length, 5); // fresh request replaces hung pre-sleep request
  assert.equal(wifiStatus, rebootedRef);
  snapshots[4].resolve({ address: "192.168.1.20", status: null, error: "设备离线" });
  await flush();
  assert.equal(wifiStatus, null);
  assert.equal(wifiError, "设备离线");
  // Late reply from the discarded pre-sleep request cannot resurrect stale online status.
  snapshots[3].resolve(onlineBoot2);
  await flush();
  assert.equal(wifiStatus, null);

  dispose();
});

test("binding removal is restricted to the exact USB session or a board that stays offline", () => {
  const binding = { boardDeviceId: "B" };
  const usb = { connected: true, transport: "usb", boardDeviceId: "B", connectionId: "7", bootId: "a".repeat(16) };
  const original = bindingRemovalScope(binding, usb);
  assert.ok(original);
  assert.equal(bindingRemovalScope({ boardDeviceId: "A" }, usb), "");
  assert.equal(bindingRemovalScope(binding, { ...usb, transport: "ble" }), "");
  assert.equal(bindingRemovalScope(binding, { ...usb, connectionId: "" }), "");
  for (const change of [{ connectionId: "8" }, { bootId: "b".repeat(16) }, { boardDeviceId: "C" }, { connected: false }]) {
    assert.notEqual(bindingRemovalScope(binding, { ...usb, ...change }), original);
  }
  assert.ok(bindingRemovalScope(binding, { connected: false }));
});
