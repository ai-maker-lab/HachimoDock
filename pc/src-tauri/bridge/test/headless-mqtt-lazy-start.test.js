"use strict";

const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const { createRequire } = require("node:module");
const path = require("node:path");
const { test } = require("node:test");
const vm = require("node:vm");

const entry = require.resolve("../packages/clawd-backend-service/src/headless-mqtt");
const load = createRequire(entry);
const script = new vm.Script(fs.readFileSync(entry, "utf8") + "\nmain", { filename: entry });
const monitors = {
  "doubao-work-monitor": "startDoubaoWorkMonitor",
  "qianwen-work-monitor": "startQianwenWorkMonitor",
  "minimax-monitor": "startMiniMaxMonitor",
  "orca-monitor": "startOrcaMonitor",
  "qoder-log-monitor": "startQoderLogMonitor",
  "dsh-status-monitor": "startDshMonitor",
};

// Exercise main() with real profile resolution and shutdown. Replace all external
// endpoints, workers and timers before running it. No ports or hook installs.
function fixture(env = {}, { platform = "darwin", missingWs = false } = {}) {
  const runtime = Object.assign(new EventEmitter(), {
    argv: [], pid: 123, platform,
    env: {
      CLAWD_SYNC_HOOKS: "false", CLAWD_ENABLE_CODEX_MONITOR: "false",
      CLAWD_ENABLE_CLAUDE_LOG_MONITOR: "false", CLAWD_ENABLE_MIMOCODE: "false",
      OPENCLAW_ENABLE_DEVICE_AUTH: "false", ...env,
    },
  });
  const trace = { loads: [], started: new Map(), stopped: [], workers: [], intervals: new Set(),
    states: [], frames: [], sockets: [], busStarts: 0, busStops: 0, stop: () => runtime.emit("SIGTERM") };
  class Socket extends EventEmitter {
    static OPEN = 1;
    constructor(url) {
      super();
      this.url = url;
      this.readyState = Socket.OPEN;
      trace.sockets.push(this);
    }
    send(data) { trace.frames.push(JSON.parse(data)); }
    close() { this.closed = true; }
  }
  class Worker extends EventEmitter {
    constructor(file, { workerData }) { super(); this.file = file; this.workerData = workerData; trace.workers.push(this); }
    unref() {}
    postMessage() {}
    async terminate() { this.terminated = true; }
  }
  function mockRequire(id) {
    const name = path.basename(id);
    trace.loads.push(name);
    if (Object.hasOwn(monitors, name)) {
      return { [monitors[name]](options) {
        assert.equal(options.enabled, true);
        trace.started.set(name, options);
        return { stop() { trace.stopped.push(name); } };
      } };
    }
    if (id === "ws") {
      if (missingWs) throw new Error("fixture missing ws");
      return Socket;
    }
    if (id === "process") return runtime;
    if (id === "worker_threads") return { Worker };
    if (id === "node:child_process" || id === "fs" || id === "http") return {};
    if (name === "server-config") return { readRuntimePort: () => null, DEFAULT_SERVER_PORT: 23333 };
    if (name === "component-token-usage") return { ComponentTokenUsage: class {} };
    if (name === "local-capability") return { createCapability: () => ({ publish() {}, clear() {} }) };
    if (id.endsWith("/agent-session-bus/src/index.js")) return {
      createDefaultAdapters: load(id).createDefaultAdapters,
      createAgentSessionBus({ adapters, sessionStatusProvider }) {
        trace.adapters = adapters.map(a => a.agentId);
        trace.status = sessionStatusProvider;
        return { start() { trace.busStarts++; return 8181; }, port_: () => 8181, stop() { trace.busStops++; } };
      },
    };
    return load(id);
  }
  const mod = {};
  trace.start = script.runInNewContext({
    module: mod, require: mockRequire, __dirname: path.dirname(entry), Buffer,
    setTimeout: () => ({ unref() {} }), clearTimeout() {},
    setInterval(fn, ms) {
      const timer = { ms, unref() {} };
      trace.intervals.add(timer);
      return timer;
    },
    clearInterval: timer => trace.intervals.delete(timer),
  });
  const { HookHttpServer, LocalStatePublisher } = mod.exports;
  HookHttpServer.prototype.start = function () {
    trace.hook = this.config.onState;
    trace.membership = this.config.onFollowMembership;
    trace.permission = this.config.onPermission;
    trace.publisher = this.config.publisher;
    return this.port = 23333;
  };
  HookHttpServer.prototype.stop = () => {};
  LocalStatePublisher.prototype.publishSource = (payload, options) => trace.states.push({ payload, options });
  LocalStatePublisher.prototype.publishAvailability = () => {};
  LocalStatePublisher.prototype.publishSpeech = () => {};
  return trace;
}

test("disabled monitors and OpenClaw have no startup imports, workers or timers", async () => {
  const bridge = fixture({ OPENCLAW_ENABLE: "false", CLAWD_ENABLED_AGENTS: "",
    CLAWD_SELECTED_AGENT_ID: "deepseek-harness" }, { platform: "win32", missingWs: true });
  await bridge.start();
  assert.deepEqual(bridge.loads.filter(name => Object.hasOwn(monitors, name)
    || ["ws", "workbuddy-paths", "node:child_process"].includes(name)), []);
  assert.equal(bridge.workers.length, 0);
  assert.equal(bridge.intervals.size, 0);
  assert.ok(bridge.adapters.includes("openclaw") && bridge.adapters.includes("deepseek-harness"));
  bridge.stop();
  assert.deepEqual(bridge.stopped, []);
});

test("selection and enabled sources start only the requested monitors and keep event channels", async () => {
  const bridge = fixture({ OPENCLAW_ENABLE: "0", CLAWD_SELECTED_AGENT_ID: "doubao-work",
    CLAWD_ENABLED_AGENTS: "qianwen-work, minimax, orca, qoder-cn, qodercli, deepseek-harness" });
  await bridge.start();
  assert.deepEqual(bridge.loads.filter(name => Object.hasOwn(monitors, name)), Object.keys(monitors));
  assert.equal(bridge.workers.length, 1);
  assert.equal(bridge.workers[0].workerData.syncQoder, true);
  for (const [name, source, channel] of [["doubao-work-monitor", "doubao-work", "doubao-work"],
    ["qianwen-work-monitor", "qianwen-work", "qianwen-work"], ["minimax-monitor", "minimax", "minimax-local"],
    ["orca-monitor", "orca", "orca-local"], ["qoder-log-monitor", "qoder", "qoder-log"]]) {
    bridge.started.get(name).onState({ agent_id: source, state: "working", session_id: "test" });
    const { payload } = bridge.states.at(-1);
    assert.equal(payload.channel, channel);
    assert.equal(payload.source, source);
  }
  bridge.started.get("dsh-status-monitor").onState({ source: "deepseek-harness", sessionId: "other",
    state: "working" }, { sessionOnly: true });
  assert.equal(bridge.states.at(-1).options.sessionOnly, true);
  bridge.stop();
  assert.deepEqual(bridge.stopped.sort(), Object.keys(monitors).sort());
});

test("DSH accepts a legacy selection only when the explicit list is absent", async () => {
  const bridge = fixture({ OPENCLAW_ENABLE: "false", CLAWD_SELECTED_AGENT_ID: "deepseek-harness",
    AGENT_BUS_DISABLED: "1" });
  await bridge.start();
  assert.deepEqual([...bridge.started.keys()], ["dsh-status-monitor"]);
  assert.equal(bridge.adapters, undefined);
  bridge.stop();
  assert.deepEqual(bridge.stopped, ["dsh-status-monitor"]);
});

test("a managed membership change preserves the current session, workers and bus", async t => {
  const bridge = fixture({ PET_MANAGER_MANAGED_BRIDGE: "1", OPENCLAW_ENABLE: "false",
    CLAWD_SELECTED_AGENT_ID: "doubao-work", CLAWD_ENABLED_AGENTS: "doubao-work,qoder" });
  await bridge.start();
  t.after(bridge.stop);
  const kept = bridge.started.get("doubao-work-monitor");
  const retired = bridge.started.get("qoder-log-monitor");
  const event = { agent_id: "doubao-work", session_id: "fixture", state: "working" };
  kept.onState(event);
  const before = bridge.status("doubao-work");
  assert.equal(before.length, 1);
  const update = enabledAgents => bridge.membership({ enabledAgents, selectedAgentId: "doubao-work", antigravityEnabled: false });
  update(["doubao-work", "deepseek-harness"]);
  const dsh = bridge.started.get("dsh-status-monitor");
  assert.ok(dsh);
  update(["deepseek-harness", "doubao-work"]);
  assert.equal(bridge.started.get("dsh-status-monitor"), dsh);
  assert.equal(bridge.started.get("doubao-work-monitor"), kept);
  assert.deepEqual(bridge.status("doubao-work"), before);
  assert.deepEqual(bridge.stopped, ["qoder-log-monitor"]);
  assert.equal(bridge.workers.length, 1);
  assert.equal(bridge.busStarts, 1);
  assert.equal(bridge.busStops, 0);
  assert.equal(bridge.publisher.getPreferredSource(), "doubao-work");
  assert.deepEqual([...bridge.publisher.enabledSources], ["deepseek-harness", "doubao-work"]);
  const stale = { ...event, agent_id: "qoder" };
  bridge.hook(stale);
  update(["doubao-work", "qoder"]);
  retired.onState(stale);
  dsh.onState({ source: "deepseek-harness", state: "idle" });
  assert.equal(bridge.states.length, 1);
  bridge.started.get("qoder-log-monitor").onState(stale);
  assert.equal(bridge.states.length, 2);
  assert.deepEqual(bridge.stopped, ["qoder-log-monitor", "dsh-status-monitor"]);
});

test("disabled startup flags do not block newly enabled monitors or reinstall retained hooks", async t => {
  const bridge = fixture({ PET_MANAGER_MANAGED_BRIDGE: "1", OPENCLAW_ENABLE: "false",
    CLAWD_ENABLE_ANTIGRAVITY_MONITOR: "false", CLAWD_SELECTED_AGENT_ID: "workbuddy",
    CLAWD_ENABLED_AGENTS: "workbuddy" }, { platform: "win32" });
  await bridge.start();
  t.after(bridge.stop);
  bridge.hook({ agent_id: "workbuddy", state: "working", session_id: "live" });
  assert.equal(bridge.intervals.size, 1);
  const update = (enabledAgents, antigravityEnabled = false) => bridge.membership({
    enabledAgents, selectedAgentId: enabledAgents[0], antigravityEnabled,
  });
  update(["workbuddy", "codex", "antigravity"]);
  assert.deepEqual(bridge.workers.map(w => w.workerData.kind), [undefined, "codex"]);
  update(["workbuddy", "codex", "antigravity"], true);
  update(["workbuddy", "codex", "antigravity"], true);
  assert.deepEqual(bridge.workers.map(w => w.workerData.kind), [undefined, "codex", "antigravity"]);
  update(["codex", "claude-code"]);
  assert.equal(bridge.intervals.size, 0);
  assert.equal(bridge.workers[2].terminated, true);
  assert.equal(bridge.workers[1].terminated, undefined);
  assert.equal(bridge.workers[3].workerData.syncLegacyHooks, true);
  assert.equal(bridge.workers[3].workerData.syncWorkBuddy, false);
  assert.equal(bridge.workers[4].workerData.kind, "claude");
  update(["codex"]);
  assert.equal(bridge.workers[4].terminated, true);
  assert.equal(bridge.permission({}), null);
  bridge.stop();
  assert.equal(bridge.workers[1].terminated, true);
  assert.equal(bridge.busStops, 1);
});

test("monitor failures leave the live bridge in place and unmanaged launches have no update handler", async t => {
  const bridge = fixture({ PET_MANAGER_MANAGED_BRIDGE: "1", OPENCLAW_ENABLE: "false",
    CLAWD_SELECTED_AGENT_ID: "doubao-work", CLAWD_ENABLED_AGENTS: "doubao-work" }, { missingWs: true });
  await bridge.start();
  t.after(bridge.stop);
  const update = () => bridge.membership({
    enabledAgents: ["doubao-work", "openclaw"], selectedAgentId: "doubao-work", antigravityEnabled: false,
  });
  const kept = bridge.started.get("doubao-work-monitor");
  assert.throws(update, /unavailable/);
  assert.throws(update, /unavailable/);
  assert.equal(bridge.started.get("doubao-work-monitor"), kept);
  assert.equal(bridge.busStops, 0);
  const unmanaged = fixture({ OPENCLAW_ENABLE: "false" });
  await unmanaged.start();
  t.after(unmanaged.stop);
  assert.equal(unmanaged.membership, undefined);
});

test("Windows starts one exit probe on the first accepted WorkBuddy hook, including legacy profiles", async () => {
  const bridge = fixture({ OPENCLAW_ENABLE: "false", CLAWD_SYNC_HOOKS: "true" }, { platform: "win32" });
  await bridge.start();
  bridge.hook({ agent_id: "claude-code", state: "working" });
  assert.equal(bridge.intervals.size, 0);
  for (let i = 0; i < 2; i++) bridge.hook({ agent_id: "workbuddy", state: "working", session_id: "live" });
  assert.deepEqual([...bridge.intervals].map(timer => timer.ms), [4000]);
  bridge.stop();
  assert.equal(bridge.intervals.size, 0);
});

test("default CLI still validates ws before opening servers and subscribes after hello-ok", async () => {
  const missing = fixture({}, { missingWs: true });
  await assert.rejects(missing.start(), /missing dependency "ws" while OPENCLAW_ENABLE=true/);
  assert.equal(missing.hook, undefined);
  const bridge = fixture({ OPENCLAW_GATEWAY_TOKEN: "fixture-token" });
  await bridge.start();
  assert.equal(bridge.loads.filter(name => name === "ws").length, 1);
  const [socket] = bridge.sockets;
  assert.equal(socket.url, "ws://127.0.0.1:18789");
  socket.emit("open");
  socket.emit("message", JSON.stringify({ type: "event", event: "connect.challenge", payload: { nonce: "test" } }));
  const [request] = bridge.frames;
  assert.equal(request.method, "connect");
  assert.equal(request.params.auth.token, "fixture-token");
  socket.emit("message", JSON.stringify({ type: "res", id: request.id, ok: true, payload: { type: "hello-ok" } }));
  await new Promise(setImmediate);
  assert.equal(bridge.frames[1].method, "sessions.subscribe");
  socket.emit("message", JSON.stringify({ type: "res", id: bridge.frames[1].id, ok: true }));
  bridge.stop();
  assert.equal(socket.closed, true);
  assert.equal(bridge.intervals.size, 0);
});

test("managed membership only reports ready after hook installation and log worker ready", async t => {
  const bridge = fixture({ PET_MANAGER_MANAGED_BRIDGE: "1", OPENCLAW_ENABLE: "false",
    CLAWD_SELECTED_AGENT_ID: "workbuddy", CLAWD_ENABLED_AGENTS: "workbuddy" });
  await bridge.start();
  t.after(bridge.stop);
  const update = () => bridge.membership({ enabledAgents: ["workbuddy", "antigravity"],
    selectedAgentId: "workbuddy", antigravityEnabled: true });
  assert.equal(update().ready, false);
  const [hooks, worker] = bridge.workers;
  worker.emit("message", { type: "ready" });
  assert.equal(update().ready, false);
  hooks.emit("message", [{ name: "workbuddy", result: { updated: true } }]);
  const healthy = update();
  assert.equal(healthy.ready, true);
  assert.ok(healthy.entries.every(item => item.phase === "healthy" && item.lastHealthyAt > 0));
  worker.emit("error", new Error("mock monitor failure"));
  worker.emit("exit", 1);
  assert.throws(update, /unavailable/);
  assert.equal(worker.terminated, true);
  assert.equal(bridge.busStops, 0);
});

test("MiniMax monitoring follows committed membership without installing hooks or accepting a stale event", async t => {
  const bridge = fixture({ PET_MANAGER_MANAGED_BRIDGE: "1", OPENCLAW_ENABLE: "0",
    CLAWD_SELECTED_AGENT_ID: "minimax", CLAWD_ENABLED_AGENTS: "doubao-work" });
  await bridge.start();
  t.after(bridge.stop);
  assert.ok(bridge.adapters.includes("minimax"));
  assert.equal(bridge.started.has("minimax-monitor"), false);
  const set = enabledAgents => bridge.membership({ enabledAgents, selectedAgentId: enabledAgents[0], antigravityEnabled: false });
  set(["minimax", "doubao-work"]);
  const monitor = bridge.started.get("minimax-monitor");
  assert.ok(monitor);
  const payload = { agent_id: "minimax", session_id: "root", state: "working",
    event: "session.pre", display_content: "正在思考" };
  monitor.onState(payload);
  assert.equal(bridge.status("minimax")[0].displayContent, "正在思考");
  set(["doubao-work", "minimax"]);
  assert.equal(bridge.started.get("minimax-monitor"), monitor);
  set(["doubao-work"]);
  assert.deepEqual(bridge.stopped, ["minimax-monitor"]);
  assert.deepEqual(bridge.status("minimax"), []);
  const count = bridge.states.length;
  monitor.onState({ ...payload, state: "done", display_content: "stale" });
  assert.equal(bridge.states.length, count);
  assert.equal(bridge.workers.length, 0);
});

test("Orca Chat monitoring starts once per committed follow and forgets removed sessions", async t => {
  const bridge = fixture({ PET_MANAGER_MANAGED_BRIDGE: "1", OPENCLAW_ENABLE: "0",
    CLAWD_SELECTED_AGENT_ID: "orca", CLAWD_ENABLED_AGENTS: "doubao-work" });
  await bridge.start();
  t.after(bridge.stop);
  assert.ok(bridge.adapters.includes("orca"));
  assert.equal(bridge.started.has("orca-monitor"), false);
  const select = enabledAgents => bridge.membership({ enabledAgents, selectedAgentId: enabledAgents[0], antigravityEnabled: false });
  select(["orca", "doubao-work"]);
  const monitor = bridge.started.get("orca-monitor");
  assert.ok(monitor);
  const event = { agent_id: "orca", session_title: "Orca", state: "working", event: "session.pre", display_content: "正在思考" };
  monitor.onState({ ...event, session_id: "chat" });
  monitor.onState({ ...event, session_id: "chat2" });
  assert.equal(bridge.status("orca").length, 2);
  select(["doubao-work", "orca"]);
  assert.equal(bridge.started.get("orca-monitor"), monitor);
  select(["doubao-work"]);
  assert.deepEqual(bridge.stopped, ["orca-monitor"]);
  assert.deepEqual(bridge.status("orca"), []);
  monitor.onState({ ...event, session_id: "chat2" });
  assert.deepEqual(bridge.status("orca"), []);
  assert.equal(bridge.workers.length, 0);
});
