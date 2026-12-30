import test from "node:test";
import assert from "node:assert/strict";
import { appearanceTarget, deliverAppearance, wifiAppearanceProgress } from "./appearance-delivery.js";

const board = "p4-123456789abc";
const boot = "0123456789abcdef";
const wifi = { boardDeviceId: board, bootId: boot, wifiConnected: true, controlTrusted: true, appearanceCapacity: 1000 };
const usb = { boardDeviceId: board, bootId: boot, connectionId: "42", connected: true };

test("appearance delivery pins one live board and boot; a present USB never spills over to Wi-Fi", () => {
  assert.deepEqual(appearanceTarget(usb, wifi, board), { transport: "usb", boardDeviceId: board, connectionId: "42", bootId: boot });
  assert.equal(appearanceTarget({ ...usb, connectionId: "" }, wifi, board), null);
  for (const patch of [{ controlTrusted: false }, { wifiConnected: false }, { appearanceCapacity: 0 }, { bootId: "old" }, { boardDeviceId: "other" }]) {
    assert.equal(appearanceTarget(null, { ...wifi, ...patch }, board), null);
  }
  assert.equal(appearanceTarget(null, wifi, "p4-000000000000"), null);
  assert.deepEqual(appearanceTarget(null, wifi, board), { transport: "wifi", boardDeviceId: board, bootId: boot });
});

test("detail and recovery use the shared owner once, preserving target and unknown errors", async () => {
  const record = { id: "pet", name: "test" };
  for (const target of [appearanceTarget(usb, wifi, board), appearanceTarget(null, wifi, board)]) {
    const calls = [];
    const inline = () => true;
    await assert.rejects(deliverAppearance(async (...args) => {
      calls.push(args);
      throw new Error("lost ack");
    }, target, record, "request-1", inline), /lost ack/);
    assert.deepEqual(calls, [[record, {expectedTarget: target, requestId: "request-1", inline}]]);
  }
});

test("Wi-Fi slot checks, local preparation and cached activation never report transferred bytes", () => {
  const owner = { boardDeviceId: board, bootId: boot, requestId: "this-click" };
  for (const stage of ["preparing", "activating", "preparing_slot", "preparing_storage", "verifying_assets"]) {
    const progress = wifiAppearanceProgress({ ...owner, stage, reason: "different_pack", bytesSent: 4, bytesTotal: 100 }, owner);
    assert.equal(progress.indeterminate, true);
    assert.equal(progress.percent, undefined);
  }
  for (const reason of ["different_pack", "custom_absent"]) {
    const progress = wifiAppearanceProgress({ ...owner, stage: "preparing", reason }, owner);
    assert.match(progress.text, reason === "different_pack" ? /版本不同/ : /尚未缓存/);
  }
});

test("only valid acknowledged bytes for this board, boot and click show Wi-Fi transfer progress", () => {
  const owner = { boardDeviceId: board, bootId: boot, requestId: "this-click" };
  const chunk = { ...owner, stage: "transferring", bytesSent: 4096, bytesTotal: 102400 };
  for (const patch of [{ requestId: "previous-click" }, { requestId: null }, { bootId: "old" },
    { boardDeviceId: "other" }, { stage: "slot-query" }, { stage: undefined },
    { bytesSent: 0 }, { bytesTotal: 0 }, { bytesTotal: NaN }, { bytesSent: 102401 }]) {
    assert.equal(wifiAppearanceProgress({ ...chunk, ...patch }, owner), null);
  }
  assert.equal(wifiAppearanceProgress(chunk, owner).percent, 4);
  const done = wifiAppearanceProgress({ ...chunk, bytesSent: chunk.bytesTotal }, owner);
  assert.equal(done.indeterminate, true);
  assert.match(done.text, /校验并激活/);
});

test("a receipt for the old pack cannot clear an edit to another action in the same appearance", async () => {
  const { appearanceMediaVersion } = await import("./appearance-delivery.js");
  const source = { id: "pet", families: [
    { family: "welcome", ok: true, videoPath: "welcome.mp4" },
    { family: "working", ok: true, videoPath: "edit-1.mp4" },
  ] };
  const sent = appearanceMediaVersion(source);
  assert.equal(appearanceMediaVersion(structuredClone(source)), sent);
  source.families[1].videoPath = "edit-2.mp4";
  assert.notEqual(appearanceMediaVersion(source), sent);
});
