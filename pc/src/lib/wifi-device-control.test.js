import test from "node:test";
import assert from "node:assert/strict";
import { wifiDeviceControl, wifiDeviceControlReady } from "./wifi-device-control.js";

test("authenticated Wi-Fi stays online but cannot issue panel requests while USB owns the board", async () => {
  const peer = { wifiConnected: true, boardDeviceId: "p4-0123456789ab", bootId: "0123456789abcdef",
    controlTrusted: true, panelControl: true };
  const busy = { ...peer, usbActive: true };
  const calls = [];
  const invoke = async (...args) => { calls.push(args); return { ok: true }; };
  assert.equal(wifiDeviceControlReady(busy), true);
  for (const operation of ["enableMicrophone", "disableMicrophone", "readInput", "writeInput", "returnHome"]) {
    await assert.rejects(wifiDeviceControl(invoke, busy, operation), /请稍后重试/);
  }
  assert.deepEqual(calls, []);
  assert.equal(wifiDeviceControlReady(peer), true);
  const released = { ...peer, usbActive: false };
  assert.equal(wifiDeviceControlReady(released), true);
  await wifiDeviceControl(invoke, released, "readInput");
  assert.deepEqual(calls, [["lan_panel_control", {
    boardDeviceId: peer.boardDeviceId, expectedBootId: peer.bootId, operation: "readInput",
  }]]);
  for (const missing of ["panelControl", "controlTrusted", "bootId", "boardDeviceId"]) {
    assert.equal(wifiDeviceControlReady({ ...released, [missing]: undefined }), false);
  }
});
