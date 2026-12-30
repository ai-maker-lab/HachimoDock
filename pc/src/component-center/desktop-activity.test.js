import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { buildSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { activitySummary, hasDesktopActivity, observeActivity } from "./desktop-activity.js";

const data = {
  componentId: "sample-a", mode: "smart", idleDays: 7, phase: "running",
  running: true, keySupport: true, mouseSupport: true, shortcutsSupported: true,
  snapshot: { copyLabel: "5", pasteLabel: "0", clicksLabel: "点击 12", keysLabel: "按键 45",
    distanceLabel: "移动约 1.5 千像素" },
};
const off = { ...data, running: false, mode: "off", phase: "off" };
const waiting = { ...data, running: false, phase: "waiting" };
const sleeping = { ...waiting, phase: "sleeping" };
const tick = () => new Promise(resolve => setImmediate(resolve));

test("the modal offers activity only for a declared desktop.activity telemetry source", () => {
  const declaration = { kind: "local-telemetry", source: "desktop.activity" };
  const component = sources => ({ pcApplication: { content: [{ sources }] } });
  assert.ok(hasDesktopActivity(component({ any: null, another: declaration })));
  for (const sources of [null, [declaration], { old: { kind: "python" } },
    { other: { ...declaration, source: "codex.accounts" } },
    { constant: { ...declaration, kind: "constant" } }]) {
    assert.equal(hasDesktopActivity(component(sources)), false);
  }
  assert.equal(hasDesktopActivity(), false);
  assert.equal(hasDesktopActivity({ pcApplication: { content: [{}, { sources: { later: declaration } }] } }), false);
  const modal = readFileSync(new URL("./ComponentPreviewModal.jsx", import.meta.url), "utf8");
  assert.match(modal, /!isDeviceOnly && component\.valid !== false && hasDesktopActivity\(component\) && \(\s*<DesktopActivityPanel active=\{active\} componentId=\{component\.id\}/);
});

test("the summary preserves zero and units, and masks unavailable metrics", () => {
  const values = overrides => activitySummary({ ...data, ...overrides }).metrics.map(([, value]) => value);
  assert.deepEqual(values(), ["5", "0", "12", "45", "约 1.5 千像素"]);
  assert.deepEqual(values({ shortcutsSupported: false }), ["—", "—", "12", "45", "约 1.5 千像素"]);
  assert.deepEqual(values({ mouseSupport: false, keySupport: false }), ["5", "0", "—", "—", "—"]);
  assert.deepEqual(values({ running: false }), Array(5).fill("—"));
  assert.deepEqual(values({ snapshot: null }), Array(5).fill("—"));
});

test("the brief uses only the component's declared metrics, including heatmap-only users", () => {
  const keys = activitySummary({ ...data, shortcutsSupported: false, mouseSupport: false, metrics: ["keys"] });
  assert.deepEqual(keys.metrics, [["按键", "45"]]);
  assert.equal(keys.unsupported, "");
  assert.equal(keys.available, true);
  const heat = activitySummary({ ...data, metrics: ["heatmap"], snapshot: { ...data.snapshot, heatStatus: "点击鼠标" } });
  assert.deepEqual(heat.metrics, [["鼠标热区", "点击鼠标"]]);
  const movement = activitySummary({ ...data, metrics: ["movement"], mouseSupport: false });
  assert.equal(movement.available, false);
  assert.equal(movement.unsupported, "鼠标");
  assert.deepEqual(movement.metrics, [["鼠标移动", "—"]]);
  const disabled = activitySummary({ ...data, serviceEnabled: false, metrics: ["shortcuts"] });
  assert.equal(disabled.available, false);
  assert.deepEqual(disabled.metrics, [["复制", "—"], ["粘贴", "—"]]);
});

test("only user actions change host state; closing cancels polling without stopping the host", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [], views = [];
  let running = false;
  const panel = observeActivity(async (command, args) => {
    calls.push([command, args]);
    if (args.action !== "status") running = args.action === "start";
    return running ? data : off;
  }, data.componentId, view => views.push(view));
  await tick();
  assert.equal(views.at(-1).data.running, false);
  await Promise.all([panel.toggle(off), panel.toggle(off)]);
  await panel.toggle(off);
  assert.equal(views.at(-1).data.running, true);
  t.mock.timers.tick(2000);
  await tick();
  await panel.toggle(data);
  assert.equal(views.at(-1).data.running, false);
  await panel.toggle(off);
  panel.close();
  t.mock.timers.tick(10000);
  await tick();
  const start = { action: "start", mode: "smart", idleDays: 7 };
  assert.deepEqual(calls, [{ action: "status" }, start, { action: "status" }, { action: "stop" }, start]
    .map(args => ["component_activity_control", { componentId: data.componentId, ...args }]));
  assert.equal(running, true);
});

test("late status replies cannot undo a stop or update a closed panel", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const views = [];
  let resolve;
  const panel = observeActivity((_, { action }) => action === "stop"
    ? off : new Promise(done => { resolve = done; }), data.componentId, view => views.push(view));
  resolve(data);
  await tick();
  t.mock.timers.tick(2000);
  await panel.toggle(data);
  resolve(data);
  await tick();
  assert.equal(views.at(-1).data.running, false);
  t.mock.timers.tick(2000);
  const count = views.length;
  panel.close();
  resolve(data);
  await tick();
  assert.equal(views.length, count);
});

test("status errors retry without exposing a native error or issuing a command", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [], views = [];
  const panel = observeActivity((_, { action }) => {
    calls.push(action);
    if (calls.length === 1) throw Error("native-detail");
    return { ...waiting, phase: "unsupported", keySupport: false, shortcutsSupported: false, mouseSupport: false };
  }, data.componentId, view => views.push(view));
  await tick();
  assert.match(views.at(-1).error, /重试/);
  assert.doesNotMatch(views.at(-1).error, /native-detail/);
  t.mock.timers.tick(2000);
  await tick();
  assert.equal(views.at(-1).error, undefined);
  await panel.toggle(views.at(-1).data);
  await panel.configure(views.at(-1).data, "always", 7);
  panel.close();
  assert.deepEqual(calls, ["status", "status"]);
});

test("an unconfirmed start reconciles through status before accepting another user action", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [], views = [];
  const panel = observeActivity((_, { action }) => {
    calls.push(action);
    if (action === "start") throw Error("reply lost");
    return calls.length > 1 ? data : waiting;
  }, data.componentId, view => views.push(view));
  await tick();
  await panel.toggle(waiting);
  assert.match(views.at(-1).error, /未能确认/);
  assert.equal(views.at(-1).data, null);
  await panel.toggle(waiting);
  t.mock.timers.tick(2000);
  await tick();
  assert.equal(views.at(-1).data.running, true);
  assert.deepEqual(calls, ["status", "start", "status"]);
  panel.close();
});

test("missing access or a disabled component service blocks activation but permits a persistent stop", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  for (const state of [
    { ...waiting, phase: "off", serviceEnabled: false },
    { ...waiting, phase: "unsupported", serviceEnabled: true, metrics: ["shortcuts"], shortcutsSupported: false },
  ]) {
    const calls = [];
    const panel = observeActivity((_, args) => {
      calls.push(args);
      return args.action === "status" ? state : off;
    }, data.componentId, () => {});
    await tick();
    await panel.toggle(state);
    await panel.configure(state, "always", 7);
    await panel.configure(state, "smart", 3);
    await panel.configure(state, "off", 7);
    assert.deepEqual(calls, [
      { componentId: state.componentId, action: "status" },
      { componentId: state.componentId, action: "configure", mode: "off", idleDays: 7 },
    ]);
    panel.close();
  }
});

test("preview and repeated polls only observe the target, never starting or extending a session", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [], views = [];
  const panel = observeActivity((_, args) => {
    calls.push(args);
    return [waiting, data, sleeping, data][calls.length - 1];
  }, data.componentId, view => views.push(view));
  await tick();
  for (const phase of ["running", "sleeping", "running"]) {
    t.mock.timers.tick(2000);
    await tick();
    assert.equal(views.at(-1).data.phase, phase);
  }
  panel.close();
  assert.deepEqual(calls, Array(4).fill({ componentId: data.componentId, action: "status" }));
});

test("settings are scoped, validate the offered durations, and do not explicitly wake a sleeping component", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [];
  let view;
  const panel = observeActivity((_, args) => {
    calls.push(args);
    if (args.action === "status") return sleeping;
    const { mode, idleDays } = args;
    return { ...sleeping, mode, idleDays };
  }, data.componentId, value => { view = value; });
  await tick();
  for (const days of [0, 2, "7", NaN, 31]) await panel.configure(view.data, "smart", days);
  await panel.configure(view.data, "invalid", 7);
  await panel.configure(view.data, "smart", 7);
  for (const days of [1, 3, 7, 14, 30]) await panel.configure(view.data, "smart", days);
  await panel.configure(sleeping, "always", 7);
  assert.deepEqual(calls.slice(1), [1, 3, 7, 14, 30].map(idleDays =>
    ({ componentId: data.componentId, action: "configure", mode: "smart", idleDays })));
  assert.equal(view.data.phase, "sleeping");
  panel.close();
});

test("foreground waits for the device, always and off are explicit and reopening cannot undo a stop", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [];
  let stored = waiting, view;
  function open() {
    return observeActivity((_, args) => {
      calls.push(args);
      if (args.action === "configure") {
        stored = { ...({ always: data, foreground: waiting, off })[args.mode], mode: args.mode };
      }
      return stored;
    }, data.componentId, next => { view = next; });
  }
  const panel = open();
  await tick();
  await panel.configure(view.data, "foreground", 7);
  await panel.toggle(view.data);
  await panel.configure(view.data, "always", 7);
  assert.equal(view.data.running, true);
  await panel.configure(view.data, "off", 7);
  panel.close();
  const reopened = open();
  await tick();
  assert.equal(view.data.phase, "off");
  reopened.close();
  assert.deepEqual(calls, [
    { action: "status" },
    ...["foreground", "always", "off"].map(mode => ({ action: "configure", mode, idleDays: 7 })),
    { action: "status" },
  ].map(args => ({ componentId: data.componentId, ...args })));
});

test("component switching discards late commands and mismatched replies, including live summaries", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [], views = [];
  let finish;
  const first = observeActivity((_, args) => {
    calls.push(args);
    return args.action === "status" ? data : new Promise(resolve => { finish = resolve; });
  }, data.componentId, value => views.push(value));
  await tick();
  const saving = first.configure(data, "smart", 3);
  assert.equal(views.at(-1).pending, "configure");
  await first.toggle(data);
  first.close();
  const second = observeActivity((_, args) => {
    calls.push(args);
    return calls.length === 3 ? data : { ...off, componentId: args.componentId };
  }, "sample-b", value => views.push(value));
  await tick();
  assert.equal(views.at(-1).data, null);
  assert.match(views.at(-1).error, /重试/);
  t.mock.timers.tick(2000);
  await tick();
  finish({ ...data, idleDays: 3 });
  await saving;
  assert.equal(views.at(-1).data.componentId, "sample-b");
  assert.equal(views.at(-1).data.running, false);
  assert.deepEqual(calls.map(x => [x.componentId, x.action]), [
    ["sample-a", "status"], ["sample-a", "configure"], ["sample-b", "status"], ["sample-b", "status"],
  ]);
  second.close();
});

test("invalid identity never invokes a global control, and malformed replies cannot enable actions", async t => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const calls = [];
  let view;
  const malformed = [
    { ...waiting, componentId: undefined }, { ...waiting, mode: "unexpected" },
    { ...waiting, phase: "running" }, { ...waiting, idleDays: 2 },
  ];
  const request = (_, args) => {
    calls.push(args);
    return malformed[calls.length - 1] ?? waiting;
  };
  const receive = next => { view = next; };
  observeActivity(request, "", receive).close();
  assert.deepEqual(calls, []);
  const panel = observeActivity(request, data.componentId, receive);
  for (let i = 0; i < malformed.length; i++) {
    await tick();
    assert.equal(view.data, null);
    await panel.toggle(view.data);
    t.mock.timers.tick(2000);
  }
  await tick();
  assert.equal(view.data.phase, "waiting");
  assert.ok(calls.every(args => args.action === "status" && args.componentId === data.componentId));
  panel.close();
});

test("the rendered panel distinguishes loading, start, stop, and unsupported actions", () => {
  const bundle = buildSync({
    entryPoints: [fileURLToPath(new URL("./DesktopActivityPanel.jsx", import.meta.url))],
    bundle: true, write: false, platform: "node", format: "cjs", packages: "external", loader: { ".css": "empty" },
  });
  const mod = { exports: {} };
  runInNewContext(bundle.outputFiles[0].text, {
    module: mod, exports: mod.exports, require: createRequire(import.meta.url),
  });
  const render = props => renderToStaticMarkup(React.createElement(mod.exports.ActivityBrief, props));
  assert.match(render({}), /正在读取统计状态/);
  assert.match(render({ data: off }), /已关闭.*开始统计/);
  const live = render({ data });
  assert.match(live, /停止统计/);
  assert.match(live, /约 1.5 千像素/);
  assert.match(live, /USB.*Wi-Fi/);
  assert.match(render({ data, pending: "stop" }), /disabled=.*停止中/);
  const unsupported = { mouseSupport: false, keySupport: false, shortcutsSupported: false };
  const noSupport = render({ data: { ...waiting, ...unsupported, phase: "unsupported" } });
  assert.match(noSupport, /暂不可用.*关闭统计/);
  assert.doesNotMatch(noSupport, /统计中|开始统计/);
  assert.doesNotMatch(render({ data: { ...data, ...unsupported } }), /disabled=/);
  const limited = { ...data, shortcutsSupported: false };
  assert.match(render({ data: limited, isMac: false }), /权限限制了快捷键统计/);
  assert.doesNotMatch(render({ data: limited, isMac: false }), /输入监控/);
  assert.doesNotMatch(render({ data, isMac: true }), /输入监控/);
  const mac = render({ data: limited, isMac: true });
  assert.match(mac, /<details><summary>如何在 macOS/);
  assert.match(mac, /快捷键次数显示「—」。仍可统计按键总次数/);
  assert.match(mac, /系统设置.*隐私与安全.*输入监控.*Hachimodock/);
  const keysOnly = render({ data: { ...limited, metrics: ["keys"] }, isMac: true });
  assert.match(keysOnly, /按键.*45/);
  assert.doesNotMatch(keysOnly, /输入监控|快捷键|复制|粘贴|鼠标/);
  const shortcutsOnly = render({ data: { ...waiting, metrics: ["shortcuts"], shortcutsSupported: false,
    phase: "unsupported" }, isMac: true });
  assert.match(shortcutsOnly, /暂不可用.*关闭统计.*如何在 macOS/);
  assert.doesNotMatch(shortcutsOnly, /仍可统计按键|统计中|开始统计/);
  const disabled = render({ data: { ...waiting, serviceEnabled: false, phase: "off" } });
  assert.match(disabled, /电脑服务已停用.*重新开启服务/);
  assert.doesNotMatch(disabled, /开始统计|运行方式|等待设备打开|自动开始/);
  const idle = render({ data: waiting });
  assert.match(idle, /等待设备打开.*智能.*仅前台.*始终运行.*关闭/);
  assert.match(idle, /1 天.*3 天.*7 天.*14 天.*30 天/);
  assert.match(idle, /连续 7 天未使用则休眠/);
  assert.match(render({ data: { ...sleeping, idleDays: 14 } }), /已休眠.*14 天.*即可恢复/);
  const foreground = render({ data: { ...waiting, mode: "foreground" } });
  assert.match(foreground, /仅在设备前台显示此组件时统计/);
  assert.doesNotMatch(foreground, /开始统计|未使用多久后休眠|今日汇总/);
  assert.match(render({ data: { ...data, mode: "always" } }), /客户端运行时持续统计/);
  const pending = render({ data, pending: "configure" });
  assert.match(pending, /正在保存/);
  assert.equal((pending.match(/disabled=/g) ?? []).length, 3);
});
