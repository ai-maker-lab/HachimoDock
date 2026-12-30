import assert from "node:assert/strict";
import test from "node:test";
import { componentKeySubscription, foregroundComponentTarget, supportsForegroundComponentKeys } from "./foreground-component-keys.js";

const usb = { connected: true, boardDeviceId: "test-board", connectionId: "6", transport: "usb" };
const wifi = { wifiConnected: true, panelControl: true, controlTrusted: true, componentDelivery: true,
  boardDeviceId: "wifi-board", bootId: "a123456789012345", componentTarget: { association: 7 } };
const widget = { id: "widget", valid: true, version: "1.2.3", versionHash: "library-verified", desktopInput: 3, desktopKeys: true };
const tick = () => new Promise(setImmediate);

class Events {
  handlers = new Map();
  addEventListener(name, listener) {
    if (!this.handlers.has(name)) this.handlers.set(name, new Set());
    this.handlers.get(name).add(listener);
  }
  removeEventListener(name, listener) { this.handlers.get(name)?.delete(listener); }
  fire(name, event) { for (const listener of this.handlers.get(name) || []) listener(event); }
}

function fixture({ view = "dashboard", target = foregroundComponentTarget(usb), focused = true } = {}) {
  let time = 0;
  const flags = { focused, busy: false, version: widget.version, ticket: "a".repeat(32), match: true, overlays: [] };
  const win = new Events();
  let poll = () => {};
  win.setInterval = listener => { poll = listener; return 1; };
  win.clearInterval = () => { poll = () => {}; };
  const doc = new Events();
  Object.assign(doc, { visibilityState: "visible", hasFocus: () => flags.focused, defaultView: win,
    querySelectorAll: () => flags.overlays });
  const surface = { isConnected: true, ownerDocument: doc, dataset: { foregroundKeyPage: view },
    closest: () => null, matches: selector => selector === "main.app-content", getClientRects: () => [{}] };
  doc.activeElement = surface;
  const output = [];
  const input = [];
  const status = () => ({ flags: widget.desktopInput, transport: target.transport,
    running: true, systemCounter: true, keySession: flags.ticket });
  const inventory = () => ({ freshness: "live", complete: true, transport: target.transport, activeWidgetId: widget.id,
    items: [{ id: widget.id, active: true, version: flags.version, manifestState: "valid" }] });
  const invoke = async (command, args) => {
    output.push({ command, args });
    if (command === "list_device_widgets" || command === "lan_panel_control") return inventory();
    if (command === "list_component_library") return { warnings: [], components: flags.match ? [widget] : [] };
    assert.equal(command, "component_desktop_input");
    if (args.action === "key") input.push(args);
    return status();
  };
  const clear = componentKeySubscription({ surface, view, target, invoke, isBusy: () => flags.busy, now: () => time });
  const press = (overrides = {}) => doc.fire("keydown", {
    type: "keydown", currentTarget: doc, target: surface, isTrusted: true, code: "KeyA", composedPath: () => [surface], ...overrides,
  });
  return { win, doc, surface, flags, target, output, input, press, clear, step(ms = 1500) { time += ms; poll(); } };
}

test("only the four normal HachimoDock pages own a foreground listener", async () => {
  for (const view of ["dashboard", "settings", "gallery", "home"]) {
    assert.equal(supportsForegroundComponentKeys(view), true);
    const session = fixture({ view });
    await tick();
    session.press();
    assert.equal(session.input[0]?.text, "KeyA", view);
    assert.equal(session.input[0]?.expectedBoardDeviceId, usb.boardDeviceId);
    assert.equal(session.input[0]?.expectedKeySession, "a".repeat(32));
    session.clear();
    session.press();
    assert.equal(session.input.length, 1);
  }
  for (const view of ["components", "setup", "wizard", "api", "detail", "keyboard", "external"]) {
    const session = fixture({ view });
    await tick();
    session.press();
    assert.deepEqual(session.output, [], view);
    session.clear();
  }
});

test("idle, hidden and outside the focused HachimoDock window do not read or send", async () => {
  const session = fixture({ focused: false });
  session.step(); session.press();
  assert.deepEqual(session.output, []);
  session.flags.focused = true;
  session.win.fire("focus");
  await tick();
  session.press();
  assert.equal(session.input.length, 1);
  session.flags.focused = false;
  session.win.fire("blur");
  session.doc.visibilityState = "hidden";
  session.doc.fire("visibilitychange");
  const count = session.output.length;
  session.step(30000); session.press();
  assert.equal(session.output.length, count);
  session.clear();
});

test("native USB and authenticated paired Wi-Fi use their exact scope without fallback", async () => {
  assert.equal(foregroundComponentTarget({ connected: true, boardDeviceId: "missing-connection" }, wifi), null);
  assert.equal(foregroundComponentTarget(null, { ...wifi, controlTrusted: false }), null);
  assert.equal(foregroundComponentTarget(null, { ...wifi, usbActive: true }), null);
  assert.equal(foregroundComponentTarget(null, { ...wifi, componentDelivery: false }), null);
  const session = fixture({ target: foregroundComponentTarget(null, wifi) });
  await tick();
  const req = session.output.find(r => r.command === "lan_panel_control").args;
  assert.equal(req.expectedBootId, wifi.bootId);
  assert.equal(req.boardDeviceId, wifi.boardDeviceId);
  assert.equal(req.operation, "readComponents");
  session.press();
  assert.equal(session.input[0]?.expectedBoardDeviceId, wifi.boardDeviceId);
  session.clear();
});

test("editors, IME, nested modal and changed page preserve the existing key filter", async () => {
  const session = fixture();
  await tick();
  const editor = { matches: () => true, isContentEditable: true };
  session.doc.activeElement = editor;
  session.press({ target: editor, composedPath: () => [editor] });
  session.doc.activeElement = session.surface;
  session.press({ isComposing: true });
  session.press({ isTrusted: false });
  session.flags.overlays = [{ getClientRects: () => [{}] }];
  session.press();
  session.flags.overlays = [];
  session.doc.fire("pointerdown", { composedPath: () => [editor] });
  session.press();
  assert.deepEqual(session.input, []);
  session.doc.fire("pointerdown", { composedPath: () => [session.surface] });
  session.surface.dataset.foregroundKeyPage = "api";
  session.press();
  assert.deepEqual(session.input, []);
  session.surface.dataset.foregroundKeyPage = "dashboard";
  session.press();
  assert.equal(session.input.length, 1);
  session.clear();
});

test("rotated same-ID device ticket is not accepted without a new exact version check", async () => {
  const session = fixture();
  await tick();
  session.press();
  await tick();
  assert.equal(session.input[0]?.expectedKeySession, "a".repeat(32));
  session.flags.ticket = "b".repeat(32);
  session.flags.version = "9.0.0";
  session.step();
  await tick();
  session.press();
  session.step();
  await tick();
  assert.equal(session.output.filter(r => r.command === "list_device_widgets").length, 2);
  session.press();
  assert.equal(session.input.length, 1);
  session.flags.version = widget.version;
  session.step(15000);
  await tick();
  session.press();
  assert.equal(session.input[1]?.expectedKeySession, "b".repeat(32));
  session.clear();
});
