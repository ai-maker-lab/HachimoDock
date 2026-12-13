import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";
import * as assignment from "../lib/desktop-pet-assignment.js";
import * as retry from "../lib/appearance-switch-retry.js";
import { deliverAppearance, appearanceTarget } from "../lib/appearance-delivery.js";
import { normalizeUsbStatusPayload } from "./DeviceContext.pure.js";

// Run the actual provider closures with deterministic transport timing. No WebView or device.
const source = readFileSync(new URL("./DeviceContext.jsx", import.meta.url), "utf8");
function section(start, end) {
  const a = source.indexOf(start), b = source.indexOf(end, a);
  assert.ok(a >= 0 && b > a);
  return source.slice(a, b);
}
const callbacks = section("const publishAppearanceSettled =", "const acknowledgeAppearanceSettled =")
  + section("const applyWifiDesktopPet =", "const pushToast =");
const usb = { connected: true, transport: "usb", boardDeviceId: "p4-000000000001",
  connectionId: "17", bootId: "0123456789abcdef" };
const wifi = { boardDeviceId: usb.boardDeviceId, bootId: usb.bootId, wifiConnected: true,
  appearanceCapacity: 1000, controlTrusted: true };
const pet = { id: "pet-test", name: "test" };
const noop = () => {};
function fixture(link, invoke) {
  const events = [], confirmed = [], calls = [];
  const scope = { current: link ? "wifi" : "usb" };
  const handlers = runInNewContext('"use strict";\n' + callbacks +
    "\n({retryAppearanceSwitch,applyDesktopPet})", {
    ...assignment, ...retry, Error, normalizeUsbStatusPayload, usb: link ? {connected:false} : usb,
    wifi: link, appearances: [pet], binding: null, currentDisplay: {}, activeAgentId: "test",
    onlineBoardDeviceId: usb.boardDeviceId, observationScopeRef: scope,
    EMPTY_APPEARANCE_SYNC: {}, appearanceAssignmentOwnerRef: {current: null},
    appearanceRetryIntentRef: {current: link ? null : {...usb, appearanceId: pet.id}},
    appearanceSyncTokenRef: {current: 0}, appearanceUsbRef: {current: usb},
    useCallback: fn => fn, listen: async () => noop, setUsb: noop, setAppearanceSync: noop,
    setWifiAppearance: noop, confirmAppearance: id => confirmed.push(id), setAppearanceRecovery: noop,
    scheduleAppearanceReconcile: noop, appearanceSettledSeqRef: {current: 0},
    setAppearanceSettled: event => events.push(event),
    invoke: async (name, params) => { calls.push({name, params}); return invoke(name, params); },
  });
  return {...handlers, calls, events, confirmed, scope};
}

for (const patch of [{connectionId:"18"}, {bootId:"fedcba9876543210"}]) {
  test("retry cannot follow same-board replug " + JSON.stringify(patch), async () => {
    const f = fixture(null, () => ({...usb, ...patch}));
    await assert.rejects(f.retryAppearanceSwitch(pet.id), {message:retry.APPEARANCE_RETRY_STALE_MESSAGE});
    assert.deepEqual(f.calls.map(call => call.name), ["usb_get_status"]);
    assert.equal(f.events.length, 0);
    assert.equal(f.confirmed.length, 0);
  });
}
test("USB changes after initial read are rejected even when React still has the earlier scope", async () => {
  let n = 0;
  const f = fixture(null, () => ++n === 1 ? usb : {...usb, connectionId:"18"});
  await assert.rejects(f.retryAppearanceSwitch(pet.id), {code:"appearance-confirmation-required"});
  assert.deepEqual(f.calls.map(call => call.name), ["usb_get_status", "usb_get_status"]);
  assert.equal(f.confirmed.length, 0);
});
test("Wi-Fi rejection preserves native text and publishes exactly one scoped failure", async () => {
  const f = fixture(wifi, () => {throw "无线操作暂不可用";});
  await assert.rejects(f.applyDesktopPet(pet), {message:"无线操作暂不可用"});
  assert.equal(f.events.length, 1);
  const event = f.events[0];
  assert.equal(event.requestId, f.calls[0].params.requestId);
  assert.equal(event.boardDeviceId, wifi.boardDeviceId);
  assert.equal(event.bootId, wifi.bootId);
  assert.equal(event.errorMessage, "无线操作暂不可用");
  assert.equal(event.ok, false);
});
test("detail action replaces the shared pet on the same Wi-Fi boot without replug", async () => {
  const f = fixture(wifi, () => "uploaded");
  await deliverAppearance(f.applyDesktopPet, appearanceTarget(null, wifi), pet, "request-A", () => true);
  assert.deepEqual(f.confirmed, [pet.id]);
  assert.equal(f.events.length, 1);
  assert.equal(f.events[0].requestId, "request-A");
  assert.equal(f.events[0].handledInline, true);
  assert.equal(f.calls[0].name, "lan_sync_appearance");
});
test("Wi-Fi late completion never changes the next device's voice or appearance", async () => {
  const f = fixture(wifi, () => { f.scope.current = "another boot"; return "activated"; });
  await assert.rejects(f.applyDesktopPet(pet), {message:retry.APPEARANCE_RETRY_STALE_MESSAGE});
  assert.deepEqual(f.confirmed, []);
  assert.deepEqual(f.events, []);
});
