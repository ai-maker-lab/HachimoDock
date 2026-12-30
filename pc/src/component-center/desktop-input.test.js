import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { buildSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { createInputSession, followsOnOpen, inspectDesktopText, validInputFlags, desktopKeyOwner, listenWindowKeys, windowKey } from "./desktop-input.js";

const reply = { flags: 3, transport: "usb", running: true, systemCounter: true, keySession: "c".repeat(32) };
const counter = { widgetId: "example-counter", flags: 1 };
const following = { ...reply, flags: 1 };
function setup({ widgetId = "test", flags = 3, board = "board", desktopKeys, call = () => ({ ...reply, flags, running: followsOnOpen(flags) }) } = {}) {
  const messages = [], views = [];
  const session = createInputSession(async (command, args) => {
    assert.equal(command, "component_desktop_input");
    assert.equal(args.widgetId, widgetId);
    assert.equal(args.expectedBoardDeviceId, board);
    messages.push(args);
    return call(args);
  }, widgetId, board, flags, state => views.push(state), desktopKeys);
  return { ...session, messages, views, last: () => views.at(-1),
    send: (action, value) => session.send(action, value, value?.testSurface) };
}

test("desktop text counts UTF-8 bytes and preserves tabs, whitespace and line breaks", () => {
  const boundary = "测".repeat(64);
  assert.deepEqual(inspectDesktopText(boundary), { bytes: 192, error: "", valid: true });
  assert.equal(inspectDesktopText("🙂\t\n").bytes, 6);
  assert.equal(inspectDesktopText("\tHACHI-KEY/1\tKeyA").valid, false);
  assert.equal(inspectDesktopText("text\tHACHI-KEY/1\tKeyA").valid, true);
  for (const text of [" ", "\t", "\n", "  测\t🙂\n"]) assert.ok(inspectDesktopText(text).valid);
  for (const text of ["", boundary+"x", "🙂".repeat(49), "\ud800", "\udc00", "\r","\u007f","a\0", "\u001f"]) {
    assert.equal(inspectDesktopText(text).valid, false);
  }
});

test("invalid flags, empty targets and missing sessions block all input", async () => {
  for (const flags of [0, -1, true, "1", 1.1, 4, 7, undefined]) {
    assert.equal(validInputFlags(flags), false);
    assert.equal(followsOnOpen(flags), false);
  }
  for (const panel of [setup({ board: "" }), setup({ widgetId: "" }), setup({ flags: 7 })]) {
    await panel.status();
    for (const action of ["tap", "probe", "start", "stop", "text"]) assert.equal(await panel.send(action,"x"), false);
    assert.equal(panel.messages.length, 0);
  }
});

test("text-only widgets retain probe and explicit submit without automatic follow", async () => {
  const textOnly = { ...reply, flags: 2, running: false };
  const panel = setup({ flags: 2 });
  await panel.status();
  assert.equal(panel.messages.length, 0);
  assert.equal(await panel.send("text", "draft"), false);
  assert.equal(await panel.send("probe"), true);
  assert.equal(panel.last().ready, true);
  assert.equal(panel.last().running, false);
  for (const action of ["tap", "start", "stop"]) assert.equal(await panel.send(action), false);
  assert.equal(await panel.send("text", "draft"), true);
  assert.deepEqual(panel.messages.map(m => m.action), ["probe", "text"]);
  for (const malformed of [{ ...textOnly, flags: 1 }, { ...textOnly, transport: "ble" }]) {
    const bad = setup({ flags: 2, call: () => malformed });
    assert.equal(await bad.send("probe"), false);
    assert.equal(await bad.send("text", "x"), false);
    assert.equal(bad.last().ready, false);
  }
});

test("combined widgets auto-follow over USB and Wi-Fi and send text only on explicit submit", async () => {
  for (const transport of ["usb", "wifi"]) {
    let running = true;
    const panel = setup({ widgetId: "another-widget", call: () => ({ ...reply, transport, running }) });
    assert.equal(await panel.send("text", "draft"), false);
    await panel.status();
    assert.equal(panel.last().transport, transport);
    assert.ok(panel.last().running && panel.last().ready);
    for (const action of ["probe", "start", "stop"]) assert.equal(await panel.send(action), false);
    assert.equal(await panel.send("text", "a\u0000"), false);
    assert.equal(await panel.send("tap", "not a payload"), true);
    await panel.status();
    assert.equal(await panel.send("text", " 字\t\n🙂"), true);
    assert.deepEqual(panel.messages.map(m => m.action), ["status", "tap", "status", "text"]);
    assert.ok(panel.messages.slice(0,-1).every(packet => !("text" in packet)));
    assert.equal(panel.messages.at(-1).text, " 字\t\n🙂");
    running = false;
    await panel.status();
    assert.equal(await panel.send("text", "draft"), false);
    assert.equal(await panel.send("tap"), false);
  }
});

test("late probes, queued practice taps and text replies cannot cross a target change", async () => {
  for (const [flags, action] of [[2,"probe"], [2,"text"], [3,"text"], [3,"tap"]]) {
    let finish;
    const response = { ...reply, flags, running: flags === 3 };
    const panel = setup({ flags, call: args => args.action !== action ? response : new Promise(resolve => { finish = resolve; }) });
    if (flags === 3) await panel.status();
    else if (action !== "probe") await panel.send("probe");
    const result = panel.send(action, "draft");
    await panel.send(action, "draft");
    await panel.status();
    const before = panel.views.length;
    panel.dispose();
    finish(response);
    assert.equal(await result, false);
    assert.equal(panel.views.length, before);
    assert.equal(panel.messages.filter(m => m.action === action).length, 1);
  }
});

test("text failures survive recovery and never trigger automatic resubmission", async () => {
  for (const flags of [2, 3]) {
    let fail = true;
    const panel = setup({ flags, call: ({ action }) => {
      if (action === "text" && fail) throw "请刷新";
      return { ...reply, flags, running: flags === 3 };
    } });
    const reconnect = () => flags === 2 ? panel.send("probe") : panel.status();
    await reconnect();
    assert.equal(await panel.send("text", "sample"), false);
    assert.equal(panel.last().ready, false);
    assert.equal(await panel.send("text", "sample"), false);
    fail = false;
    await reconnect();
    await panel.status();
    assert.equal(panel.last().textUnconfirmed, true);
    assert.equal(panel.messages.filter(m => m.action === "text").length, 1);
    assert.equal(await panel.send("text", "sample"), true);
    assert.equal(panel.last().textUnconfirmed, false);
  }
});

test("delayed status cannot overwrite the outcome of a newer text request", async () => {
  let finish;
  let delayed = false;
  const panel = setup({ call: ({ action }) => action === "status" && delayed
    ? new Promise(resolve => { finish = resolve; }) : reply });
  await panel.status();
  delayed = true;
  const pending = panel.status();
  assert.equal(await panel.send("text", "sample"), true);
  finish({ running: false });
  await pending;
  assert.ok(panel.last().ready);
  assert.equal(panel.last().message, "文字已发送。");
});

test("the pulse-only widget observes device opens and closes on USB and Wi-Fi without manual actions", async () => {
  let result = { running: false };
  const panel = setup({ ...counter, call: () => result });
  await panel.status();
  assert.equal(panel.last().ready, false);
  assert.equal(await panel.send("tap"), false);
  for (const transport of ["usb", "wifi"]) {
    result = { ...following, transport, systemCounter: transport === "usb" };
    await panel.status();
    assert.ok(panel.last().running && panel.last().ready);
    assert.equal(panel.last().transport, transport);
    assert.equal(panel.last().systemCounter, result.systemCounter);
    for (const action of ["probe", "start", "stop", "text"]) assert.equal(await panel.send(action, "draft"), false);
    assert.equal(await panel.send("tap", "draft"), true);
    assert.deepEqual(panel.messages.at(-1), { widgetId: counter.widgetId, expectedBoardDeviceId: "board", action: "tap" });
    result = { running: false };
    await panel.status();
    assert.equal(panel.last().running, false);
    assert.equal(panel.last().ready, false);
    assert.equal(await panel.send("tap"), false);
  }
  panel.dispose();
  assert.deepEqual(panel.messages.map(m => m.action), ["status", "status", "tap", "status", "status", "tap", "status"]);
});

test("auto-follow status requires a selected board, ignores stale replies and does not pile up slow queries", async () => {
  const offline = setup({ ...counter, board: "" });
  await offline.status();
  assert.equal(offline.messages.length, 0);
  let finish;
  const panel = setup({ ...counter, call: () => new Promise(resolve => { finish = resolve; }) });
  const pending = panel.status();
  await panel.status();
  assert.equal(panel.messages.length, 1);
  panel.dispose();
  finish(following);
  await pending;
  assert.equal(panel.views.length, 0);
  const next = setup({ ...counter, board: "next" });
  assert.equal(await next.send("tap"), false);
});

test("auto-follow recovers from mismatched or failed status and tap replies without replaying input", async () => {
  let result;
  const panel = setup({ ...counter, call: () => {
    if (!result) throw new Error("offline");
    return result;
  } });
  for (result of [{ ...following, flags: 3 }, { ...following, transport: "ble" }, undefined]) {
    await panel.status();
    assert.equal(panel.last().ready, false);
    assert.equal(await panel.send("tap"), false);
  }
  assert.match(panel.last().error, /自动重试/);
  result = following;
  await panel.status();
  assert.equal(panel.last().error, "");
  result = { running: false };
  assert.equal(await panel.send("tap"), false);
  assert.equal(panel.last().ready, false);
  result = following;
  await panel.status();
  assert.equal(panel.last().ready, true);
  assert.equal(panel.messages.filter(m => m.action === "tap").length, 1);
});

test("practice taps serialize bounded bursts and never store an event or draft", async () => {
  let finish;
  const panel = setup({call:({action})=>action==="tap"
    ? new Promise(resolve=>{finish=()=>resolve(reply);}) : reply});
  await panel.status();
  for (let i=0; i<12; i++) void panel.send("tap");
  for (let i=0; i<9; i++) {
    assert.equal(panel.messages.length,i+2);
    assert.deepEqual(panel.messages.at(-1),{action:"tap",widgetId:"test",expectedBoardDeviceId:"board"});
    finish();
    await new Promise(resolve=>setImmediate(resolve));
  }
  assert.equal(panel.last().pending,"");
  assert.equal(panel.messages.length,10);
});

function keyDown(code, extra = {}) {
  const body = { matches: () => false };
  const doc = { hasFocus: () => true, visibilityState: "visible", activeElement: body, body, querySelectorAll: () => [] };
  const surface = { isConnected: true, getClientRects: () => [{}], closest: () => null, ownerDocument: doc };
  return {
    code, type: "keydown", isTrusted: true, currentTarget: doc, target: body, testSurface: surface, composedPath: () => [body],
    get key() { throw new Error("must not inspect the typed character"); },
    ...extra,
  };
}

test("key routing requires one live, valid, current and explicitly declared revision", () => {
  const entry = {id:"demo",version:"2.0",versionHash:"hash",valid:true,desktopInput:3,desktopKeys:true};
  const item = {id:"demo",version:"2.0",manifestState:"valid",active:true};
  const inv = {freshness:"live",scope:"usb:1",activeWidgetId:"demo",items:[item]};
  const owner = (inventory=inv, entries=[entry]) => desktopKeyOwner(inventory, "usb:1", entries);
  assert.equal(owner(), entry);
  for (const invalid of [{freshness:"stale"},{scope:"usb:2"},{activeWidgetId:"other"},{items:[]},
    {items:[item,item]}, {items:[{...item,active:false}]},{items:[{...item,manifestState:"missing"}]}]) {
    assert.equal(owner({...inv,...invalid}), null);
  }
  for (const invalid of [{valid:false},{desktopKeys:false},{desktopKeys:"true"},{version:"1.0"},
    {versionHash:""},{desktopInput:1},{desktopInput:7},{id:"other"}]) {
    assert.equal(owner(inv,[{...entry,...invalid}]), null);
  }
  assert.equal(owner(inv,[entry,{...entry,versionHash:"conflict"}]),null);
  assert.equal(owner(inv,[{...entry,desktopInput:2}]).id, "demo");
});

test("a key never leaves without a current native ticket, and never crosses a session change", async () => {
  let ticket;
  const panel=setup({desktopKeys:true,call:()=>({...reply,keySession:ticket})});
  for (ticket of [null, "", 3, "x".repeat(32), "1".repeat(33), "short"]) {
    await panel.status();
    assert.equal(await panel.send("key",keyDown("Space")),false);
  }
  for (ticket of ["a".repeat(32),"b".repeat(32)]) {
    await panel.status();
    assert.equal(await panel.send("key",keyDown("Space")),true);
    assert.equal(panel.messages.at(-1).expectedKeySession,ticket);
  }
  assert.equal(panel.messages.filter(m=>m.action==="key").length,2);
  assert.ok(panel.views.every(v=>!JSON.stringify(v).includes(ticket)));
});

test("focused keys require both the explicit declaration and the text channel", async () => {
  for (const [flags, desktopKeys] of [[1, true], [2, false], [3, undefined], [3, 1], [3, "true"]]) {
    const panel = setup({ flags, desktopKeys });
    if (flags === 2) await panel.send("probe");
    else await panel.status();
    assert.equal(await panel.send("key", keyDown("KeyA")), false);
    assert.equal(panel.messages.length, 1);
  }
});

test("focused keys send only canonical codes and ordered modifiers across USB and Wi-Fi", async () => {
  for (const flags of [2, 3]) for (const transport of ["usb", "wifi"]) {
    const panel = setup({ flags, desktopKeys: true, call: () => ({ ...reply, flags, transport, running: flags === 3 }) });
    assert.equal(await panel.send("key", keyDown("KeyA")), false);
    if (flags === 2) await panel.send("probe");
    else await panel.status();
    const combo = keyDown("KeyA", { metaKey: true, shiftKey: true, ctrlKey: true, altKey: true });
    assert.equal(await panel.send("key", combo), true);
    assert.deepEqual(panel.messages.at(-1), {
      widgetId: "test", expectedBoardDeviceId: "board", action: "key", text: "ctrl+alt+shift+meta+KeyA",
      expectedKeySession: reply.keySession,
    });
    assert.equal(await panel.send("key", keyDown("ArrowRight", { shiftKey: true, ctrlKey: true })), true);
    assert.equal(panel.messages.at(-1).text, "ctrl+shift+ArrowRight");
    for (const code of ["KeyZ", "Digit0", "Digit9", "ArrowUp", "ArrowDown", "ArrowLeft", "Enter", "Space",
      "Backspace", "Delete", "Home", "End", "PageUp", "PageDown", "Insert", "F1", "F9", "F10", "F12", "Numpad0",
      "Numpad9", "NumpadAdd", "NumpadSubtract", "NumpadMultiply", "NumpadDivide", "NumpadDecimal", "NumpadEnter",
      "Minus", "Equal", "BracketLeft", "BracketRight", "Backslash", "Semicolon", "Quote", "Comma", "Period", "Slash", "Backquote"]) {
      assert.equal(await panel.send("key", keyDown(code)), true, code);
      assert.equal(panel.messages.at(-1).text, code);
    }
    assert.equal(await panel.send("text", "draft"), true);
    assert.equal(panel.messages.at(-1).action, "text");
    assert.equal(panel.last().message, "文字已发送。");
    assert.ok(panel.views.every(view => !JSON.stringify(view).includes("KeyA")));
  }
});

test("blank window focus ignores controls, IME, repeats, untrusted keys, nested dialogs and system navigation", async () => {
  const panel = setup({ desktopKeys: true });
  await panel.status();
  for (const invalid of ["KeyA", null, ...["Tab", "ControlLeft", "ShiftRight", "AltLeft", "MetaLeft", "F0",
    "F13", "Numpad00", "KeyAA", "Digit10", "ctrl+KeyA", "KeyA\n", "Unidentified"].map(code => keyDown(code))]) {
    assert.equal(await panel.send("key", invalid), false);
  }
  for (const extra of [{ type: "keyup" }, { isTrusted: false }, { repeat: true }, { isComposing: true },
    { keyCode: 229 }, { getModifierState: () => true }, { defaultPrevented: true }, { target: {} }]) {
    assert.equal(await panel.send("key", keyDown("KeyA", extra)), false);
  }
  for (const mutate of [
    e => {e.currentTarget.hasFocus=()=>false;},
    e => {e.currentTarget.visibilityState="hidden";},
    e => {e.currentTarget.designMode="on";},
    e => {e.target.isContentEditable=true;},
    e => {e.currentTarget.querySelectorAll=()=>[{getClientRects:()=>[{}]}];},
    e => {e.testSurface.getClientRects=()=>[];},
    e => {e.testSurface.isConnected=false;},
    e => {e.composedPath=()=>[{},e.target];},
    e => {e.target=e.currentTarget.activeElement={matches:()=>false};e.composedPath=()=>[e.target];},
    e => {e.code="Escape";e.stopPropagation=()=>assert.fail("should not consume Esc");},
  ]) {
    const event=keyDown("Space");mutate(event);
    assert.equal(await panel.send("key", event), false);
  }
  assert.equal(panel.messages.length, 1);
  const event=keyDown("Space");
  const modal={getClientRects:()=>[{}]};
  event.testSurface.closest=selector=>selector==='[role="dialog"]'?modal:null;
  event.currentTarget.querySelectorAll=()=>[modal];
  event.target=event.currentTarget.activeElement=modal;
  event.composedPath=()=>[modal];
  assert.equal(windowKey(event,event.testSurface),"Space");
});

test("clicking a control pauses window keys even when WebKit leaves bare focus on the page", () => {
  const {testSurface: surface, currentTarget: doc} = keyDown("Space");
  const listeners = new Map();
  doc.addEventListener = (name,handler)=>listeners.set(name, handler);
  doc.removeEventListener = (name,handler)=>{assert.equal(listeners.get(name),handler);listeners.delete(name);};
  let sent = 0;
  const stop = listenWindowKeys(surface, () => sent++);
  listeners.get("pointerdown")({composedPath: () => [{}, {matches: selector=>selector.includes("button")},doc.body]});
  listeners.get("keydown")(keyDown("Space"));
  listeners.get("keydown")(keyDown("Enter"));
  assert.equal(sent,0);
  listeners.get("pointerdown")({composedPath: () => [doc.body,doc]});
  listeners.get("keydown")(keyDown("Space"));
  assert.equal(sent,1);
  stop();
  assert.equal(listeners.size,0);
});

test("a busy count transfer drops only the current key without disabling subsequent input", async () => {
  for (const flags of [2,3]) {
    const panel = setup({desktopKeys:true,flags, call: args => args.action === "key" && args.text === "KeyB"
      ? {keyBusy:true} : {...reply, flags, running:flags===3}});
    if (flags === 2) await panel.send("probe");
    else await panel.status();
    assert.equal(await panel.send("key",keyDown("KeyB")),false);
    assert.ok(panel.last().keysReady && !panel.last().pending);
    assert.equal(await panel.send("key",keyDown("Space")),true);
    assert.deepEqual(panel.messages.slice(1).map(m=>m.text),["KeyB","Space"]);
  }
});

test("busy, failed and stale key sends never queue or replay on recovery", async () => {
  let finish;
  const panel = setup({ desktopKeys: true, call: ({ action }) => action === "key"
    ? new Promise(resolve => { finish = resolve; }) : reply });
  await panel.status();
  const first = panel.send("key", keyDown("KeyA"));
  assert.equal(await panel.send("key", keyDown("KeyB")), false);
  finish(reply);
  assert.equal(await first, true);
  assert.match(panel.last().message, /未发送/);
  const next = panel.send("key", keyDown("KeyC"));
  finish({ ...reply, flags: 1 });
  assert.equal(await next, false);
  assert.match(panel.last().error, /未确认按键/);
  await panel.status();
  assert.equal(panel.last().ready, true);
  const last = panel.send("key", keyDown("KeyD"));
  panel.dispose();
  finish(reply);
  assert.equal(await last, false);
  assert.equal(await panel.send("key", keyDown("KeyE")), false);
  assert.deepEqual(panel.messages.filter(m => m.action === "key").map(m => m.text), ["KeyA", "KeyC", "KeyD"]);
});

test("the library passes explicit input declarations to the real panel", () => {
  const center = readFileSync(new URL("../ComponentCenter.jsx", import.meta.url), "utf8");
  const mapping = center.match(/function buildLibraryComponent\(entry\) \{[\s\S]*?\n  \}/);
  assert.ok(mapping);
  const build = runInNewContext(`(${mapping[0]})`, {
    buildLibraryGoal: () => "", resolveComponentKind: () => "tool",
  });
  const bundle=buildSync({
    entryPoints:[fileURLToPath(new URL("./DesktopInputPanel.jsx",import.meta.url))],
    bundle:true,write:false,platform:"node",format:"cjs",packages:"external",loader:{".css":"empty"},
  });
  const mod={exports:{}};
  runInNewContext(bundle.outputFiles[0].text, {
    module:mod, exports:mod.exports, require:createRequire(import.meta.url), TextEncoder,
  });
  const html=(flags, id="i", boardDeviceId="", desktopKeys=false) => renderToStaticMarkup(React.createElement(
    mod.exports.default, {component:build({id,desktopInput:flags,desktopKeys}),boardDeviceId}));
  assert.equal(html(undefined),"");
  assert.equal(html("3"),"");
  for (const flags of [1,3]) {
    assert.match(html(flags), /USB.*Wi-Fi/);
    const waiting = html(flags, "any-widget", "board");
    assert.match(waiting, /在设备上打开这个组件后，电脑会自动连接/);
    assert.doesNotMatch(waiting, /开启跟随|停止跟随|刷新|试敲/);
  }
  assert.doesNotMatch(html(1), /textarea/);
  assert.doesNotMatch(html(1, "i", "board", true), /键位输入区/);
  assert.match(html(2), /刷新状态/);
  assert.doesNotMatch(html(2), /试敲/);
  for (const flags of [2,3]) {
    assert.match(html(flags), /发送文字/);
    assert.match(html(flags), /textarea/);
    assert.doesNotMatch(html(flags), /键位输入区/);
    assert.doesNotMatch(html(flags, "i", "board", "true"), /键位输入区/);
    const withKeys = html(flags, "i", "board", true);
    assert.doesNotMatch(withKeys, /键位输入区|data-desktop-keys|点击这里后按下按键/);
    assert.match(withKeys, /本页直接按键/);
    assert.match(withKeys, /发送文字/);
    assert.doesNotMatch(withKeys, /autofocus/i);
  }
});
