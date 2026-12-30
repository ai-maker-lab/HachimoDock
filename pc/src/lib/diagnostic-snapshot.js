// One in-memory sample from an existing, identity-checked diagnostics read.
// Keep only counters. Scope keys stay private and never enter the export.
let lastSample;
const counter = n => Number.isInteger(n) && n >= 0 && n <= 0xffffffff;
const identity = id => typeof id === "string" && id.length > 0 && id.length <= 96;
const boot = id => typeof id === "string" && /^[0-9a-f]{16}$/.test(id);
function count(out, key, n) {
  if (counter(n)) out[key] = n;
}
function flag(out, key, value) {
  if (typeof value === "boolean") out[key] = value;
}

export function captureDeviceDiagnostics(payload, scope = payload) {
  const { boardDeviceId, bootId } = scope ?? {};
  const connectionId = identity(scope?.connectionId) ? scope.connectionId : null;
  if (!identity(boardDeviceId) || payload?.boardDeviceId !== boardDeviceId || !boot(bootId)) return;
  // The full USB report can omit bootId. In that case require the exact
  // connection that issued the read. LAN reports carry the boot ID.
  if (payload.bootId === undefined ? !identity(connectionId) : payload.bootId !== bootId) return;

  const { runtime, storage, memory, audio } = payload;
  const values = {};
  count(values, "bootCount", payload.bootCount);
  count(values, "faultResetCount", payload.faultResetCount);
  count(values, "lcdUnderruns", runtime?.lcdScanout?.underruns);
  count(values, "wasmDroppedInputs", payload.wasmDroppedInputs);
  count(values, "inputDroppedEvents", runtime?.inputDroppedEvents);
  count(values, "touchPollErrors", runtime?.touchHealth?.pollErrors);
  count(values, "minimumFreeHeapBytes", memory?.minimumFreeHeapBytes);
  count(values, "minimumFreePsramBytes", memory?.minimumFreePsramBytes);
  count(values, "completionCueSuppressed", audio?.completionCueSuppressed);
  if (counter(runtime?.protocolSchema) && runtime.protocolSchema > 0) values.protocolSchema = runtime.protocolSchema;
  if (counter(storage?.totalBytes) && storage.totalBytes > 0 && counter(storage.usedBytes)
      && storage.statisticsAvailable !== false && (!storage.statisticsCached || storage.statisticsAvailable === true)
      && !storage.statisticsStale && !storage.statisticsClockInvalid) {
    count(values, "storageFreeBytes", storage.totalBytes - storage.usedBytes);
  }
  const video = runtime?.conversationVideo;
  if (counter(video?.elapsedMs) && video.elapsedMs > 0 && counter(video.fpsX10)) {
    values.videoElapsedMs = video.elapsedMs;
    for (const key of ["fpsX10", "stallsOver100Ms", "peakGapMs", "streamUnderruns", "dspOver20msFrames", "throttledMs"]) {
      count(values, key, video[key]);
    }
  }
  values.deviceSampledAtMs = Date.now();
  lastSample = { boardDeviceId, bootId, connectionId, values };
}

export function diagnosticSnapshot({ usb, wifi, busStatus, realtimeChat, agentOptions, agentScan } = {}) {
  const out = {};
  const direct = usb?.connected === true;
  const target = direct ? usb : wifi?.wifiConnected === true ? wifi : null;
  if (lastSample && target?.boardDeviceId === lastSample.boardDeviceId && target.bootId === lastSample.bootId
      && (lastSample.connectionId == null || (direct && usb.connectionId === lastSample.connectionId))) {
    Object.assign(out, lastSample.values);
  }
  if (direct) {
    if (usb.transport === "usb" && counter(usb.baudRate) && usb.baudRate > 0) out.usbBaudRate = usb.baudRate;
    if (counter(usb.protocolSchema) && usb.protocolSchema > 0) out.protocolSchema = usb.protocolSchema;
  } else if (target) {
    flag(out, "wifiClockSynchronized", wifi.clockSynchronized);
    flag(out, "wifiControlTrusted", wifi.controlTrusted);
  }
  if (identity(target?.boardDeviceId) && realtimeChat?.boardDeviceId === target.boardDeviceId
      && (!realtimeChat.bootId || realtimeChat.bootId === target.bootId)) {
    flag(out, "realtimeActive", realtimeChat.active);
    if (realtimeChat.active === true) count(out, "realtimeTurns", realtimeChat.turns);
  }

  // A fresh WebView initially renders every option as undetected.
  if (Array.isArray(agentOptions) && Number.isSafeInteger(agentScan?.scannedAt) && agentScan.scannedAt > 0
      && !agentScan.pending && !agentScan.error && agentOptions.every(a => typeof a?.detected === "boolean")) {
    out.agentsDetected = agentOptions.filter(a => a?.detected === true).length;
  }
  flag(out, "agentBusReady", busStatus?.ok);
  const health = busStatus?.followHealth;
  if (busStatus?.ok === true && health) {
    flag(out, "followReady", health.ready);
    const rows = health.entries;
    if (Array.isArray(rows) && rows.every(r => ["starting", "healthy", "failed", "retrying"].includes(r?.phase))) {
      out.followMonitors = rows.length;
      out.followFailed = rows.filter(row => row.phase === "failed").length;
      out.followRetrying = rows.filter(row => row.phase === "retrying").length;
    }
  }
  return out;
}
