import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { runInNewContext } from "node:vm";
import { reserveAppearance } from "../lib/appearance-jobs.js";
import * as assignment from "../lib/desktop-pet-assignment.js";
import * as retry from "../lib/appearance-switch-retry.js";
import { deliverAppearance, appearanceTarget } from "../lib/appearance-delivery.js";
import { normalizeUsbStatusPayload, appearanceObservation, readAppearanceWhenReady } from "./DeviceContext.pure.js";

// Run the actual provider closures with deterministic transport timing. No WebView or device.
const source = readFileSync(new URL("./DeviceContext.jsx", import.meta.url), "utf8");
function section(start, end) {
  const a = source.indexOf(start), b = source.indexOf(end, a);
  assert.ok(a >= 0 && b > a);
  return source.slice(a, b);
}
const callbacks = section("const publishAppearanceSettled =", "const acknowledgeAppearanceSettled =")
  + section("const applyWifiDesktopPet =", "const pushToast =")
  + section("const cancelAppearanceSync =", "const setBinding =");
const usb = { connected: true, transport: "usb", boardDeviceId: "p4-000000000001",
  connectionId: "17", bootId: "0123456789abcdef" };
const wifi = { boardDeviceId: usb.boardDeviceId, bootId: usb.bootId, wifiConnected: true,
  appearanceCapacity: 1000, controlTrusted: true };
const pet = { id: "pet-test", name: "test" };
const noop = () => {};

function verificationFixture(invoke) {
  const scope = JSON.stringify(["usb", usb.boardDeviceId, usb.bootId, usb.connectionId]);
  const observationScopeRef = { current: scope };
  const confirmed = [], observations = [];
  const handlers = runInNewContext('"use strict";\n'
    + section("const reconcileAppearanceFromDevice =", "const scheduleAppearanceReconcile =")
    + "\n({reconcileAppearanceFromDevice,verifyAppearanceForDeletion})", {
    invoke, usb, wifi: null, useCallback: fn => fn, clearTimeout, isFirmwareUpdating: () => false,
    observationScopeRef, appearanceScope: scope, appearanceAssignmentOwnerRef: { current: null },
    appearanceSyncTokenRef: {current: 0}, pendingObservationRef: {current: null},
    appearanceReconcileTimerRef: {current: null}, appearanceObservation, readAppearanceWhenReady,
    readActiveAppearanceId: () => "", setObservedAppearance: observation => observations.push(observation),
    confirmAppearance: id => confirmed.push(id),
  });
  return { ...handlers, scope: observationScopeRef, confirmed, observations };
}

test("a gallery refresh shares the in-flight read and discards a late reply after reconnect", async () => {
  let resolve, calls = 0;
  const f = verificationFixture(() => { calls++; return new Promise(done => { resolve = done; }); });
  const first = f.reconcileAppearanceFromDevice();
  const refresh = f.reconcileAppearanceFromDevice();
  f.scope.current = "reconnected";
  resolve({ ...usb, activeSlot: 1, appearanceId: pet.id, activePackId: "pack", appearanceMatch: "pack" });
  await Promise.all([first, refresh]);
  assert.equal(calls, 1);
  assert.deepEqual(f.confirmed, []);
  assert.deepEqual(f.observations, []);
});

test("a deletion waits for a gallery read and rechecks against a new response", async () => {
  let resolve, calls = 0;
  const ack = { ...usb, activeSlot: 1, appearanceId: pet.id, activePackId: "original", appearanceMatch: "pack" };
  const f = verificationFixture(() => {
    calls++;
    if (calls === 1) return new Promise(done => { resolve = done; });
    return { ...ack, activePackId: "replacement" };
  });
  const proof = JSON.stringify([f.scope.current, ack.activeSlot, ack.activePackId, pet.id]);
  const refresh = f.reconcileAppearanceFromDevice();
  const verifying = f.verifyAppearanceForDeletion(pet.id, proof);
  assert.equal(calls, 1);
  resolve(ack);
  assert.equal((await refresh).proof, proof);
  await assert.rejects(verifying, /已变化/);
  assert.equal(calls, 2);
});

test("deletion re-reads the active pack and refuses an unverified or different pack for the same pet", async () => {
  let calls = 0;
  const ack = { ...usb, activeSlot: 1, appearanceId: pet.id, activePackId: "original", appearanceMatch: "pack" };
  const f = verificationFixture(async name => {
    assert.equal(name, "usb_query_active_appearance");
    calls++;
    return ack;
  });
  const initial = await f.reconcileAppearanceFromDevice();
  assert.ok(initial.proof);
  const target = await f.verifyAppearanceForDeletion(pet.id, initial.proof);
  assert.equal(target.connectionId, usb.connectionId);
  ack.activePackId = "other";
  await assert.rejects(f.verifyAppearanceForDeletion(pet.id, initial.proof), /变化/);
  ack.activePackId = "original";
  ack.appearanceMatch = "sourceVideos";
  await assert.rejects(f.verifyAppearanceForDeletion(pet.id, initial.proof), /未能确认/);
  assert.equal(calls, 4);
});

function fixture(link, invoke) {
  const events = [], confirmed = [], calls = [];
  const scope = { current: link ? "wifi" : "usb" };
  const appearanceSync = { pending: true, cancelling: false, progress: { text: "checking" } };
  const handlers = runInNewContext('"use strict";\n' + callbacks +
    "\n({retryAppearanceSwitch,applyDesktopPet,cancelAppearanceSync})", {
    ...assignment, ...retry, reserveAppearance, Error, normalizeUsbStatusPayload, usb: link ? {connected:false} : usb,
    wifi: link, appearances: [pet], binding: null, currentDisplay: {}, activeAgentId: "test",
    onlineBoardDeviceId: usb.boardDeviceId, observationScopeRef: scope,
    EMPTY_APPEARANCE_SYNC: {}, appearanceAssignmentOwnerRef: {current: null},
    appearanceRetryIntentRef: {current: link ? null : {...usb, appearanceId: pet.id}},
    appearanceSyncTokenRef: {current: 0}, appearanceUsbRef: {current: usb},
    useCallback: fn => fn, listen: async () => noop, setUsb: noop, appearanceSync,
    setAppearanceSync: next => Object.assign(appearanceSync, typeof next === "function" ? next(appearanceSync) : next),
    setObservedAppearance: noop, confirmAppearance: id => confirmed.push(id), setAppearanceRecovery: noop,
    scheduleAppearanceReconcile: noop, appearanceSettledSeqRef: {current: 0},
    setAppearanceSettled: event => events.push(event),
    invoke: async (name, params) => { calls.push({name, params}); return invoke(name, params); },
  });
  return {...handlers, calls, events, confirmed, scope, appearanceSync};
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

for (const requested of [true, false]) {
  test("native success wins a racing USB cancellation, requested=" + requested, async () => {
    const f = fixture(null, async (name, params) => {
      if (name === "usb_get_status") return usb;
      if (name === "usb_reconcile_appearance_unknown") throw "appearance_recovery_no_pending";
      if (name === "usb_cancel_appearance_sync") return { requested };
      if (name === "usb_sync_appearance") {
        const before = f.appearanceSync.progress;
        assert.equal((await f.cancelAppearanceSync(params.requestId)).requested, requested);
        if (!requested) {
          assert.equal(f.appearanceSync.cancelling, false);
          assert.equal(f.appearanceSync.progress, before);
        }
        return { ok: true };
      }
      assert.fail(name);
    });
    await f.applyDesktopPet(pet);
    assert.deepEqual(f.confirmed, [pet.id]);
    assert.equal(f.events[0].ok, true);
  });
}

test("local cancellation before USB submission never reaches a mutating IPC", async () => {
  const f = fixture(null, async name => {
    assert.equal(name, "usb_get_status");
    assert.equal((await f.cancelAppearanceSync()).requested, true);
    return usb;
  });
  await assert.rejects(f.applyDesktopPet(pet), { userCancelled: true });
  assert.deepEqual(f.confirmed, []);
  assert.equal(f.calls.length, 1);
});

function deletionFixture(query, link = wifi) {
  const scope = { current: JSON.stringify([link.transport || "wifi", link.boardDeviceId, link.bootId, link.connectionId || null]) };
  const proof = (appearanceId, pack = "a".repeat(64), slot = 1) => JSON.stringify([scope.current, slot, pack, appearanceId]);
  const calls = [], confirmed = [];
  const verify = runInNewContext(section("const reconcileAppearanceFromDevice =", "const scheduleAppearanceReconcile =")
    + "\nverifyAppearanceForDeletion", {
      useCallback: fn => fn, appearanceScope: scope.current, observationScopeRef: scope, wifi: link.connected ? null : link, usb: {connected: !!link.connected},
      pendingObservationRef: { current: null }, appearanceAssignmentOwnerRef: { current: null },
      appearanceSyncTokenRef: { current: 0 }, isFirmwareUpdating: () => false,
      invoke: async (name, params) => { calls.push({ name, ...params }); return query(scope); },
      readActiveAppearanceId: () => "old", setObservedAppearance: noop, confirmAppearance: id => confirmed.push(id),
      clearTimeout, appearanceReconcileTimerRef: {current: null}, appearanceObservation, readAppearanceWhenReady,
    });
  return { verify, calls, confirmed, proof };
}

test("Wi-Fi deletion rechecks the current boot and requires confirmation after a pack change", async () => {
  const f = deletionFixture(() => ({ activeSlot: 1, appearanceId: "new", appearanceMatch: "pack", activePackId: "a".repeat(64) }));
  await assert.rejects(f.verify("old"), /已变化/);
  assert.deepEqual(f.confirmed, ["new"]);
  assert.deepEqual(f.calls, [{ name: "lan_query_active_appearance", boardDeviceId: wifi.boardDeviceId, bootId: wifi.bootId }]);
  await f.verify("new", f.proof("new"));
  assert.equal(f.calls.length, 2);
});

test("Wi-Fi deletion refuses stale, malformed, disconnected and unauthorised observations", async () => {
  for (const query of [() => { throw Error("offline"); }, () => ({ activeSlot: -1, appearanceId: "old" }),
    scope => { scope.current = "reboot"; return { activeSlot: 1, appearanceId: "old" }; }]) {
    const f = deletionFixture(query);
    await assert.rejects(f.verify("old"), /未能确认/);
    assert.deepEqual(f.confirmed, []);
  }
  const f = deletionFixture(() => assert.fail("untrusted Wi-Fi queried"), { ...wifi, controlTrusted: false });
  await assert.rejects(f.verify("old"), /授权/);
  assert.equal(f.calls.length, 0);
});

test("USB deletion requires a fresh, unique pack match on the same connection and boot", async () => {
  const observed = { ...usb, activeSlot: 1, activePackId: "a".repeat(64), appearanceId: "pet", appearanceMatch: "pack" };
  for (const patch of [{ appearanceId: null }, { appearanceMatch: "sourceVideos" }, { boardDeviceId: "other" },
    { bootId: "different" }, { connectionId: "18" }, { activePackId: "" }, { activePackId: "b".repeat(64) }]) {
    const f = deletionFixture(() => ({ ...observed, ...patch }), usb);
    await assert.rejects(f.verify("pet", f.proof("pet")), /未能确认|已变化/);
    assert.deepEqual(f.calls, [{name:"usb_query_active_appearance",expectedBoardDeviceId:usb.boardDeviceId}]);
  }
  const f = deletionFixture(() => observed, usb);
  await assert.rejects(f.verify("pet"), /已变化/);
  const target = await f.verify("pet", f.proof("pet"));
  assert.equal(target.connectionId, usb.connectionId);
  assert.equal(target.bootId, usb.bootId);
  assert.equal(f.calls.length, 2);
});
