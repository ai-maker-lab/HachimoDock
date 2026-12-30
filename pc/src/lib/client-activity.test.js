/**
 * [Input] Isolated Tauri stand-in, application resolver and diagnostic transport.
 * [Output] Invoke compatibility, privacy, bounded writes and UI lifecycle regressions.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";
import * as core from "@tauri-apps/api/core";
import * as bridge from "./activity-core.js";
import { flushActivity, installActivity, recordActivity } from "./client-activity.js";
import { clientActivityPlugin } from "../../vite.config.js";

const upload = "record_client_activity";
const tick = "tick_wasm_preview";
const script = path => fileURLToPath(new URL(path, import.meta.url)).replaceAll("\\", "/");
const read = path => readFileSync(new URL(path, import.meta.url), "utf8");

function desktop(t, handler, save = () => true) {
  const batches = [];
  globalThis.isTauri = true;
  globalThis.document = Object.assign(new EventTarget(), { visibilityState: "visible" });
  globalThis.window = Object.assign(new EventTarget(), {
    __TAURI_INTERNALS__: {
      invoke(cmd, args, options) {
        if (cmd !== upload) return handler(cmd, args, options);
        batches.push(args.events);
        return save(args.events);
      },
    },
  });
  t.after(async () => {
    await flushActivity();
    delete globalThis.isTauri;
    delete globalThis.window;
    delete globalThis.document;
  });
  return batches;
}

test("Vite wraps only app core imports, leaving native transport and tools alone", () => {
  const { resolveId, enforce } = clientActivityPlugin();
  const api = "@tauri-apps/api/core";
  assert.equal(enforce, "pre");
  for (const path of ["../main.jsx", "../App.jsx?v=123", "./avatar-pipeline/http.js"]) {
    const importer = script(path.split("?")[0]) + "?v=123";
    assert.equal(resolveId(api, importer), script("./activity-core.js"));
    assert.equal(resolveId(api, importer.replaceAll("/", "\\")), script("./activity-core.js"));
  }
  for (const path of ["./client-activity.js", "./activity-core.js", "./example.test.js",
    "../node_modules/client/index.js", "../../node_modules/tauri/index.js",
    "../../scripts/debug.mjs", "../../src-other/app.js", "../tools/tool.js"]) {
    assert.equal(resolveId(api, script(path) + "?v=123"), null);
  }
  assert.equal(resolveId(api), null);
  assert.equal(resolveId("@tauri-apps/api/event", script("../App.jsx")), null);
  assert.equal(resolveId(api, script("../App.jsx") + "/../../scripts/debug.js"), null);
  assert.match(read("../../vite.config.js"), /!diagnostic && clientActivityPlugin\(\)/);
  for (const name of Object.keys(core)) if (name !== "invoke") assert.equal(bridge[name], core[name]);
});

test("forward args, options and values unchanged, timing settlement with no payload inspection", async t => {
  const calls = [];
  const secret = { get value() { throw new Error("private payload accessed"); } };
  const options = { headers: { "X-Test": "private" } };
  let finish;
  const batches = desktop(t, (...call) => {
    calls.push(call);
    return new Promise(resolve => { finish = resolve; });
  });
  const before = Date.now();
  const response = bridge.invoke("load_device_bindings", secret, options);
  assert.equal(await flushActivity(), true);
  assert.equal(batches.length, 0);
  finish(secret);
  assert.equal(await response, secret);
  assert.equal(calls[0][1], secret);
  assert.equal(calls[0][2], options);
  assert.equal(batches.length, 0);
  assert.equal(await flushActivity(), true);
  const [[row]] = batches;
  assert.deepEqual(row, {
    timestampMs: row.timestampMs, module: "command", event: "load_device_bindings",
    outcome: "ok", elapsedMs: row.elapsedMs,
  });
  assert.ok(Number.isInteger(row.elapsedMs) && row.elapsedMs >= 0 && row.timestampMs >= before);
});

test("fold repeated successes, keep every failure and rethrow original rejections", async t => {
  const opaque = { get message() { throw new Error("secret"); }, get error() { throw new Error("secret"); } };
  const errors = ["device response timed out for widget/list?private", "已取消 private", opaque];
  const batches = desktop(t, (_, arg) => {
    if (arg.error) throw arg.error;
    return 7;
  });
  for (let i = 0; i < 150; i++) assert.equal(await bridge.invoke(tick), 7);
  for (const error of errors) await assert.rejects(bridge.invoke(tick, { error }), e => e === error);
  assert.equal(await flushActivity(), true);
  assert.equal(batches.length, 1);
  assert.deepEqual(batches.flat().map(row => [row.outcome, row.count, row.reason]), [
    ["ok", 150, undefined], ["error", undefined, "timeout"], ["cancelled", undefined, "cancelled"],
    ["error", undefined, "unknown"],
  ]);
  assert.doesNotMatch(JSON.stringify(batches), /secret|private|widget/);
});

test("retries following an error, normal writes and independent windows keep their own timing", async t => {
  const batches = desktop(t);
  let now = 1000;
  t.mock.method(Date, "now", () => now);
  const mark = (event, elapsedMs, outcome = "ok") => recordActivity({ module: "command", event, elapsedMs, outcome });
  mark(tick, 8);
  mark(tick, 5);
  mark(tick, 2, "error");
  mark(tick, 7);
  now += 1000;
  mark(tick, 10);
  mark("save_device_binding", 4);
  mark("save_device_binding", 9);
  await flushActivity();
  assert.deepEqual(batches.flat().map(row => [row.elapsedMs, row.count]), [
    [8, 2], [2, undefined], [7, undefined], [10, undefined], [4, undefined], [9, undefined],
  ]);
});

test("fixed schema drops extra properties, unregistered commands, arbitrary labels and self-reporting", async t => {
  const batches = desktop(t, () => "private");
  const generation = { module: "generation", event: "task", outcome: "start" };
  recordActivity({ ...generation, event: "private" });
  recordActivity({ ...generation, outcome: "private" });
  recordActivity({ ...generation, module: "private" });
  recordActivity({ module: "command", event: upload, outcome: "ok" });
  recordActivity({ module: "ui", event: "private", outcome: "info" });
  await bridge.invoke("private");
  await bridge.invoke(upload, { events: [] });
  recordActivity({ ...generation, count: Infinity, reason: "private", timestampMs: -1,
    elapsedMs: NaN, get key() { throw new Error("private"); } });
  recordActivity({ ...generation, event: "action_review", outcome: "error",
    reason: "quality", count: 1000000, elapsedMs: 1e30 });
  assert.equal(await flushActivity(), true);
  assert.equal(batches.length, 2);
  const [a, b] = batches[1];
  assert.equal(batches[1].length, 2);
  assert.deepEqual(a, { ...generation, timestampMs: a.timestampMs });
  assert.ok(a.timestampMs > 0);
  assert.deepEqual(b, { module: "generation", event: "action_review", outcome: "error",
    reason: "quality", count: 65535, elapsedMs: 86400000, timestampMs: b.timestampMs });
  assert.doesNotMatch(JSON.stringify(batches), /private/);
});

test("bounded queue evicts a success before failures, caps writes at 24 and drops rejected writes", async t => {
  const batches = desktop(t, () => 3, () => { throw new Error("native log unavailable"); });
  const failure = { module: "command", event: tick, outcome: "error" };
  recordActivity({ module: "ui", event: "ui_error", outcome: "error" });
  for (let i = 0; i < 190; i++) recordActivity(failure);
  assert.equal(await bridge.invoke(tick), 3);
  for (let i = 0; i < 42; i++) recordActivity(failure);
  assert.equal(await bridge.invoke(tick), 3);
  assert.equal(await flushActivity(), false);
  assert.equal(batches.length, 8);
  assert.ok(batches.every(batch => batch.length === 24));
  assert.ok(batches.flat().every(row => row.outcome === "error"));
  assert.equal(batches.flat()[0].event, "ui_error");
  assert.equal(await flushActivity(), true);
  assert.equal(batches.length, 8);
});

test("a saturated queue is reported even if the remaining batches are saved", async t => {
  const batches = desktop(t);
  for (let i = 0; i < 193; i++) recordActivity({module: "ui", event: "gallery", outcome: "info"});
  assert.equal(await flushActivity(), false);
  assert.equal(batches.flat().length, 192);
  assert.equal(await flushActivity(), true);
});

test("a stalled log write never blocks commands or causes overlapping batches, export wait is bounded", async t => {
  let release;
  const batches = desktop(t, () => 19, () => {
    if (!release) return new Promise(resolve => { release = resolve; });
    return false;
  });
  assert.equal(await bridge.invoke(tick), 19);
  assert.equal(await flushActivity(10), false);
  assert.equal(await bridge.invoke("load_device_bindings"), 19);
  const next = flushActivity();
  assert.equal(batches.length, 1);
  release(true);
  assert.equal(await next, false);
  assert.deepEqual(batches.flat().map(row => row.event), [tick, "load_device_bindings"]);
});

test("UI sees only visibility and error categories, installs once and ignores event contents", async t => {
  const batches = desktop(t);
  const stop = installActivity();
  assert.equal(installActivity(), stop);
  for (const name of ["error", "unhandledrejection", "keydown"]) {
    const event = new Event(name);
    for (const property of ["reason", "error", "message", "key"]) {
      Object.defineProperty(event, property, { get() { throw new Error("private"); } });
    }
    window.dispatchEvent(event);
  }
  document.visibilityState = "hidden";
  document.dispatchEvent(new Event("visibilitychange"));
  stop();
  window.dispatchEvent(new Event("error"));
  assert.equal(await flushActivity(), true);
  assert.deepEqual(batches.flat().map(row => [row.module, row.event, row.outcome]), [
    ["ui", "visible", "info"], ["ui", "ui_error", "error"],
    ["ui", "unhandled_rejection", "error"], ["ui", "hidden", "info"],
  ]);
  assert.match(read("../main.jsx"), /installActivity\(\)[\s\S]*restoreDesktopTheme\(\)/);
  assert.match(read("../App.jsx"), /usePageActivity\(isDashboard \? "dashboard" : isSetup \? "setup" : view\)/);
});

test("plain browser without a Tauri runtime does not dispatch activity", async () => {
  const stop = installActivity();
  recordActivity({ module: "ui", event: "gallery", outcome: "info" });
  assert.equal(await flushActivity(), true);
  stop();
});
