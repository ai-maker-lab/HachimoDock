import test from "node:test";
import assert from "node:assert/strict";
import { bootTarget, listBootComponents, saveBootTarget } from "./boot-target.js";
import { normalizeUsbStatusPayload, pairedWifiTarget } from "../shell/DeviceContext.pure.js";

const device = { boardDeviceId: "p4-1234567890ab", bootId: "0123456789abcdef" };
const capabilities = { bootTarget: "p4-boot-target-v1", bootTargetValue: { componentId: "" } };
const usb = normalizeUsbStatusPayload({
  ...device, connected: true, transport: "usb", connectionId: "9007199254740993", capabilities,
});
const wifi = pairedWifiTarget({
  ...device, wifiConnected: true, panelControl: true, controlTrusted: true,
  componentDelivery: true, componentBundle: true, componentTarget: { ...device, association: 12, capabilities },
});
const component = { id: "focus_1", name: "番茄专注钟", manifestState: "valid" };
const live = { freshness: "live", transport: "usb", items: [component] };
const usbIdentity = { expectedBoardDeviceId: device.boardDeviceId, expectedBootId: device.bootId,
  expectedConnectionId: usb.connectionId };
const wifiIdentity = { boardDeviceId: device.boardDeviceId, expectedBootId: device.bootId };

test("only the current USB connection or paired Wi-Fi session may offer boot settings", async () => {
  assert.equal(bootTarget(usb, wifi).componentId, "");
  assert.equal(bootTarget({ ...usb, capabilities: { ...capabilities,
    bootTargetValue: { componentId: "clock" } } }).componentId, "clock");
  for (const change of [{ boardDeviceId: "other" }, { bootId: "1123456789abcdef" },
    { connectionId: "9007199254740992" }]) {
    assert.notEqual(bootTarget(usb).key, bootTarget({ ...usb, ...change }).key);
  }
  assert.notEqual(bootTarget(usb).key, bootTarget(null, wifi).key);
  const blocked = [
    bootTarget(null, null), bootTarget({ ...usb, capabilities: {} }, wifi),
    ...[{ boardDeviceId: "" }, { bootId: "" }, { bootId: "invalid" }, { connectionId: "" },
      { transport: "ble" }].map(change => bootTarget({ ...usb, ...change }, wifi)),
    ...[{ panelControl: false }, { usbActive: true }, { controlTrusted: false }, { componentTarget: null },
      { bootId: "1123456789abcdef" }, { boardDeviceId: "p4-000000000000" }]
      .map(change => bootTarget(null, { ...wifi, ...change })),
  ];
  for (const target of blocked) {
    assert.ok(target.reason);
    await assert.rejects(listBootComponents(assert.fail, target), { message: target.reason });
    await assert.rejects(saveBootTarget(assert.fail, target, ""), { message: target.reason });
  }
});

test("malformed boot targets never silently turn into a request to open the pet", async () => {
  for (const componentId of [undefined, null, false, 1, {}, "Clock", "1test", "../clock", "a".repeat(48)]) {
    const target = bootTarget({ ...usb, capabilities: { ...capabilities, bootTargetValue: { componentId } } });
    assert.match(target.reason, /未读取/);
    await assert.rejects(saveBootTarget(assert.fail, bootTarget(usb), componentId), /请选择/);
  }
});

test("the selector uses only live launchable inventory, including device-only entries", async () => {
  const target = bootTarget(usb);
  const items = [component, { ...component, id: "focus-2" }, { ...component, id: "other", name: "" },
    { ...component, id: "bad!", name: "bad" },
    ...["missing", "invalid", "resources-incomplete"].map((manifestState, i) => (
      { ...component, id: "broken" + i, manifestState }))];
  assert.deepEqual(await listBootComponents(async () => ({ ...live, items }), target), [
    { id: "focus_1", label: "番茄专注钟（focus_1）" }, { id: "focus-2", label: "番茄专注钟（focus-2）" },
    { id: "other", label: "other" },
  ]);
  assert.deepEqual(await listBootComponents(async () => ({ ...live, items: [] }), target), []);
  for (const change of [{ freshness: "stale" }, { freshness: "unsupported" }, { items: null },
    { items: [component, component] }, { warnings: ["inventory-incomplete"] }]) {
    await assert.rejects(listBootComponents(async () => ({ ...live, ...change }), target), /完整/);
  }
});

test("USB rechecks installation at save time, validates the reply and can clear a removed target", async () => {
  const target = bootTarget(usb, wifi);
  const calls = [];
  const result = await saveBootTarget(async (command, args) => {
    calls.push([command, args]);
    return command === "list_device_widgets" ? live : { componentId: component.id };
  }, target, component.id);
  assert.equal(result, component.id);
  assert.deepEqual(calls, [
    ["list_device_widgets", { input: { transport: "usb", boardDeviceId: device.boardDeviceId, sshHost: "" } }],
    ["usb_set_boot_target", { ...usbIdentity, componentId: component.id }],
  ]);
  const removed = [];
  await assert.rejects(saveBootTarget(async command => {
    removed.push(command);
    return { ...live, items: [] };
  }, target, component.id), /移除/);
  assert.deepEqual(removed, ["list_device_widgets"]);
  assert.equal(await saveBootTarget(async (command, args) => {
    assert.equal(command, "usb_set_boot_target");
    assert.deepEqual(args, { ...usbIdentity, componentId: "" });
    return { componentId: "" };
  }, target, ""), "");
  for (const reply of [null, {}, { componentId: null }, { componentId: "other" }]) {
    await assert.rejects(saveBootTarget(async () => reply, target, ""), /未确认/);
  }
});

test("retiring the old device during inventory lookup prevents a late write", async () => {
  const controller = new AbortController();
  const calls = [];
  await assert.rejects(saveBootTarget(async command => {
    calls.push(command);
    controller.abort();
    return live;
  }, bootTarget(usb), component.id, controller.signal), /连接已改变/);
  assert.deepEqual(calls, ["list_device_widgets"]);
});

test("Wi-Fi uses the paired board and boot for both inventory and persisted confirmation", async () => {
  const target = bootTarget(null, wifi);
  const calls = [];
  const ack = { ...device, ok: true, persisted: true, componentId: component.id };
  assert.equal(await saveBootTarget(async (command, args) => {
    calls.push([command, args]);
    return args.operation === "readComponents" ? { complete: true, items: [component] } : ack;
  }, target, component.id), component.id);
  assert.deepEqual(calls, [
    ["lan_panel_control", { ...wifiIdentity, operation: "readComponents" }],
    ["lan_panel_control", { ...wifiIdentity, operation: "setBootTarget", componentId: component.id }],
  ]);
  for (const change of [{ complete: false }, { recoveryBlocked: true }]) {
    await assert.rejects(listBootComponents(async () => ({ complete: true, items: [component], ...change }), target), /完整/);
  }
  for (const change of [{ bootId: "1123456789abcdef" }, { boardDeviceId: "other" }, { ok: false },
    { persisted: false }, { componentId: "other" }]) {
    await assert.rejects(saveBootTarget(async () => ({ ...ack, componentId: "", ...change }), target, ""), /未确认/);
  }
});
