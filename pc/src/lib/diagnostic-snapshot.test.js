import assert from "node:assert/strict";
import test from "node:test";
import { captureDeviceDiagnostics, diagnosticSnapshot } from "./diagnostic-snapshot.js";

const boardDeviceId = "p4-0123456789ab";
const bootId = "1234567890abcdef";
const usb = { connected: true, transport: "usb", boardDeviceId, bootId, connectionId: "18446744073709551610" };
const wifi = { wifiConnected: true, boardDeviceId, bootId };

test("full USB report: export only measured counters, from the exact connection that read it", () => {
  const raw = {
    boardDeviceId, bootCount: 4, faultResetCount: 0, wasmDroppedInputs: 6,
    previousNativePanic: { sites: [{ pc: 12345 }] }, wasmLastFailure: { error: "secret" },
    audio: { completionCueSuppressed: 2, text: "secret" },
    memory: { minimumFreeHeapBytes: 400, minimumFreePsramBytes: 1800 },
    storage: { totalBytes: 5000, usedBytes: 1000, activeAppearanceSlot: 2 },
    runtime: {
      protocolSchema: 3, lcdScanout: { underruns: 2 }, touchHealth: { pollErrors: 1 },
      inputDroppedEvents: 0, agentId: "secret", buildId: "secret",
      conversationVideo: { elapsedMs: 2400, fpsX10: 235, stallsOver100Ms: 0, peakGapMs: 95,
        streamUnderruns: 3, dspOver20msFrames: 1, throttledMs: 45, private: "secret" },
    },
  };
  const before = Date.now();
  captureDeviceDiagnostics(raw, usb);
  raw.audio.completionCueSuppressed = 999;
  const { deviceSampledAtMs, ...values } = diagnosticSnapshot({ usb: { ...usb, baudRate: 4000000 } });
  assert.ok(deviceSampledAtMs >= before && deviceSampledAtMs <= Date.now());
  assert.deepEqual(values, {
    usbBaudRate: 4000000, protocolSchema: 3, bootCount: 4, faultResetCount: 0,
    lcdUnderruns: 2, touchPollErrors: 1, inputDroppedEvents: 0, wasmDroppedInputs: 6,
    videoElapsedMs: 2400, fpsX10: 235, stallsOver100Ms: 0, peakGapMs: 95,
    streamUnderruns: 3, dspOver20msFrames: 1, throttledMs: 45,
    minimumFreeHeapBytes: 400, minimumFreePsramBytes: 1800,
    storageFreeBytes: 4000, completionCueSuppressed: 2,
  });
  for (const changed of [{ connected: false }, { boardDeviceId: "other" }, { bootId: "fedcba0987654321" },
    { connectionId: "18446744073709551611" }, { bootId: "" }]) {
    assert.deepEqual(diagnosticSnapshot({ usb: { ...usb, ...changed } }), {});
  }
  assert.deepEqual(diagnosticSnapshot({ wifi }), {});
});

test("Wi-Fi reports require current board and boot and do not follow another live USB target", () => {
  const report = { boardDeviceId, bootId, faultResetCount: 2 };
  captureDeviceDiagnostics(report, wifi);
  for (const invalid of [{ boardDeviceId: "other" }, { bootId: "bad" }, { bootId: undefined }]) {
    captureDeviceDiagnostics({ ...report, faultResetCount: 999, ...invalid }, wifi);
  }
  const { deviceSampledAtMs, ...values } = diagnosticSnapshot({
    wifi: { ...wifi, clockSynchronized: true, controlTrusted: false, address: "secret" },
  });
  assert.ok(deviceSampledAtMs);
  assert.deepEqual(values, { faultResetCount: 2, wifiClockSynchronized: true, wifiControlTrusted: false });
  assert.deepEqual(diagnosticSnapshot({ wifi, usb: { ...usb, boardDeviceId: "other" } }), {});
  assert.deepEqual(diagnosticSnapshot({ wifi: { ...wifi, bootId: "fedcba0987654321" } }), {});
  assert.deepEqual(diagnosticSnapshot({ wifi: { ...wifi, wifiConnected: false } }), {});
});

test("no invented zeros from absent metrics, zero-length video or invalid storage statistics", () => {
  for (const storage of [
    { totalBytes: 0, usedBytes: 0 }, { totalBytes: 5, usedBytes: 7 }, { totalBytes: 5, usedBytes: 1, statisticsAvailable: false },
    { totalBytes: 5, usedBytes: 1, statisticsStale: true }, { totalBytes: 5, usedBytes: 1, statisticsClockInvalid: true },
  ]) {
    captureDeviceDiagnostics({ boardDeviceId, bootId, storage, bootCount: "5", faultResetCount: -1,
      wasmDroppedInputs: 1.2, audio: { completionCueSuppressed: true },
      runtime: { inputDroppedEvents: 2 ** 48, conversationVideo: { elapsedMs: 0, fpsX10: 0, peakGapMs: 0 } },
    });
    const values = diagnosticSnapshot({ usb: { ...usb, protocolSchema: 0, baudRate: 0 } });
    assert.deepEqual(Object.keys(values), ["deviceSampledAtMs"]);
  }
  assert.deepEqual(diagnosticSnapshot(), {});
});

test("follow health, detection and live chat use counts and booleans without names, IDs or conversation data", () => {
  const agentOptions = [{ detected: true, label: "secret" }, { detected: false, detail: "secret" }];
  const entries = ["starting", "healthy", "retrying", "failed"].map(phase => ({ phase, agentId: "secret" }));
  const target = { ...usb, boardDeviceId: "p4-aaaaaaaaaaaa", transport: "ble", baudRate: 1000 };
  const realtimeChat = { active: true, turns: 0, boardDeviceId: target.boardDeviceId, sessionId: "secret",
    transcript: "secret", reply: "secret", error: "secret" };
  const out = diagnosticSnapshot({ usb: target, agentOptions, agentScan: { scannedAt: Date.now() },
    busStatus: { ok: true, followHealth: { ready: false, entries } }, realtimeChat });
  assert.deepEqual(out, { followReady: false, followMonitors: 4, followFailed: 1, followRetrying: 1,
    agentsDetected: 1, agentBusReady: true, realtimeActive: true, realtimeTurns: 0 });
  assert.deepEqual(diagnosticSnapshot({ usb: { ...target, boardDeviceId: "p4-bbbbbbbbbbbb" }, realtimeChat,
    agentOptions, agentScan: { scannedAt: 0 }, busStatus: { ok: false, followHealth: { ready: true, entries } },
  }), { agentBusReady: false });
  assert.deepEqual(diagnosticSnapshot({ usb: target, realtimeChat: { ...realtimeChat, bootId: "fedcba0987654321" } }), {});
  assert.deepEqual(diagnosticSnapshot({ agentOptions, agentScan: { scannedAt: Date.now(), error: "secret" } }), {});
  assert.deepEqual(diagnosticSnapshot({ agentOptions: [], agentScan: { scannedAt: Date.now() } }), { agentsDetected: 0 });
});
