"use strict";

const assert = require("node:assert/strict");
const { spawn } = require("node:child_process");
const { EventEmitter, once } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createInterface } = require("node:readline");
const { PassThrough } = require("node:stream");
const { setImmediate: tick } = require("node:timers/promises");
const { test } = require("node:test");
const { createAgentSessionBus } = require("../src");
const { createCapability } = require("../src/local-capability");
const { ManagedHttp } = require("../src/managed-http");
const { HookHttpServer, injectViaAgentBus } = require("../../clawd-backend-service/src/headless-mqtt");

const bootstrap = {
  epoch: "a".repeat(64),
  tokens: { read: "b".repeat(64), control: "c".repeat(64), hook: "d".repeat(64) },
};
const line = object => JSON.stringify(object) + "\n";
const post = { agentId: "fixture", sessionId: "fixed", text: "测试" };
const request = (id, url, role, payload, headers = {}) => {
  const service = url.startsWith("/agent/") ? "bus" : "hook";
  return {
    type: "request", id, service, method: payload === undefined ? "GET" : "POST", url,
    headers: {
      host: "127.0.0.1:" + (service === "bus" ? 8181 : 23333),
      ...(role ? { authorization: "Bearer " + bootstrap.tokens[role] } : {}),
      ...headers,
    },
    body: payload === undefined ? "" : Buffer.from(JSON.stringify(payload)).toString("base64"),
  };
};
function response(frames, id) {
  const rows = frames.filter(row => row.id === id);
  const data = rows.filter(row => row.type === "data").map(row => Buffer.from(row.body, "base64"));
  return { ...rows[0], text: Buffer.concat(data).toString(), last: rows.at(-1)?.type };
}

async function fixture(t, { adapter = {}, events, stalled = false } = {}) {
  const input = new PassThrough();
  const frames = [];
  const channel = new ManagedHttp(input, (data, done) => {
    frames.push(JSON.parse(data));
    if (!stalled) done();
  });
  const first = line(bootstrap);
  input.write(first.slice(0, 45));
  input.write(first.slice(45));
  const capability = createCapability(await channel.bootstrap());
  const bus = createAgentSessionBus({
    port: 8181, capability, log() {}, sessionEventProvider: events,
    adapters: [{
      agentId: "fixture", isAvailable: async () => ({ ready: true }), listSessions: async () => [],
      async *inject() { yield { kind: "token", text: "你好" }; yield { kind: "done" }; },
      ...adapter,
    }],
  });
  const actions = [];
  const hook = new HookHttpServer({
    capability, onState: () => actions.push("state"), onPermission: () => { actions.push("permission"); },
    onMockButtonInject: body => injectViaAgentBus(bus, body),
  });
  hook.port = 23333; // No runtime.json access in unit tests.
  await bus.start(channel);
  const shutdown = [];
  const done = channel.start(hook, bus, reason => shutdown.push(reason));
  t.after(async () => {
    input.end();
    await done;
    await bus.stop();
  });
  const send = async (...records) => {
    input.write(records.map(line).join(""));
    await tick();
  };
  return { channel, frames, bus, actions, send, input, done, shutdown, reply: id => response(frames, id) };
}

test("managed handlers retain host, origin, port and separate read/hook/control gates", async t => {
  const { actions, frames, send, reply } = await fixture(t);
  await send(
    request(1, "/state"), request(2, "/agent/health"),
    request(3, "/agent/status", "read", undefined, { host: "127.0.0.1:23333" }),
    request(4, "/agent/status", "read", undefined, { origin: "https://foreign.invalid" }),
    request(5, "/agent/status", "read", undefined, { "sec-fetch-site": "cross-site" }),
    request(6, "/agent/status", "hook"), request(7, "/agent/status?token=ignored"),
    request(8, "/agent/inject", "read", post), request(9, "/agent/cancel", "hook", {}),
    request(10, "/state", "control", {}), request(11, "/permission", "read", {}),
    request(12, "/mock-button-inject", "hook", post),
    request(13, "/state", "hook", {}), request(14, "/permission", "hook", { value: "s".repeat(65536) }),
    request(15, "/state", "hook", { value: "s".repeat(65536) }),
    request(16, "/agent/inject", "control", { ...post, text: "s".repeat(65536) }),
    request(17, "/agent/status", "read", undefined, { origin: "tauri://localhost" }),
    { ...request(18, "/agent/status", undefined, undefined, { origin: "tauri://localhost" }), method: "OPTIONS" },
    request(19, "/mock-button-inject", "control", post),
  );
  assert.equal(frames[0].type, "ready");
  assert.equal(reply(1).headers["x-clawd-server"], "clawd-on-desk");
  assert.equal(JSON.parse(reply(1).text).port, 23333);
  assert.deepEqual(Array.from({ length: 19 }, (_, i) => reply(i + 1).status),
    [200, 200, 403, 403, 403, 401, 401, 401, 401, 401, 401, 401, 200, 200, 400, 413, 200, 204, 200]);
  assert.deepEqual(actions, ["state", "permission"]);
  assert.equal(reply(17).headers["Access-Control-Allow-Origin"], "tauri://localhost");
  assert.equal(JSON.parse(reply(19).text).tokenPreview, "你好");
});

test("multiplexed revision and session waits cancel independently without leaking raw metadata", async t => {
  let aborted = 0;
  const { bus, channel, frames, send, reply } = await fixture(t, {
    events: (_, { signal }) => new Promise(resolve => {
      signal.addEventListener("abort", () => { aborted++; resolve({}); }, { once: true });
    }),
  });
  await send(request(1, "/agent/state-revision?after=0&keys=1", "read"),
    request(2, "/agent/session-events?agentId=fixture&cursor=0&waitMs=100", "read"),
    request(3, "/agent/health"));
  assert.equal(channel.active.size, 2);
  assert.equal(reply(3).last, "end");
  await send({ type: "cancel", id: 1 }, { type: "cancel", id: 2 });
  assert.equal(aborted, 1);
  assert.equal(bus._stateWaiters.size, 0);
  assert.equal(channel.active.size, 0);
  assert.equal(reply(1).last, undefined);
  assert.equal(reply(2).last, undefined);
  await send(request(4, "/agent/state-revision?after=0&keys=1", "read"));
  bus.stateChanged("state", ["fixture"]);
  bus.stateChanged("speech", ["../private-id"]);
  assert.deepEqual(JSON.parse(reply(4).text), { revision: 1, changes: [{ kind: "state", keys: ["fixture"] }] });
  assert.deepEqual(frames.filter(f => f.type === "revision"), [
    { type: "revision", kind: "state", keys: ["fixture"] }, { type: "revision", kind: "speech", keys: [] },
  ]);
  assert.doesNotMatch(JSON.stringify(frames), /private-id/);
});

test("SSE supports explicit cancel, disconnect and pipe EOF before and after readiness", async t => {
  const signals = [];
  let release;
  const { bus, channel, send, reply, done, input, shutdown } = await fixture(t, { adapter: {
    isAvailable: () => new Promise(resolve => { release = () => resolve({ ready: true }); }),
    async *inject({ signal }) {
      signals.push(signal);
      yield { kind: "token", text: "one" };
      if (!signal.aborted) await once(signal, "abort");
      yield { kind: "error", code: "CANCELLED" };
    },
  } });
  const inject = id => request(id, "/agent/inject", "control", post);
  await send(inject(1));
  await send({ type: "cancel", id: 1 });
  release();
  await tick();
  assert.equal(signals.length, 0);
  for (const id of [2, 3, 4]) {
    await send(inject(id));
    release();
    await tick();
    assert.match(reply(id).text, /event: ready[\s\S]+event: token/);
    assert.equal(bus._activeRuns.size, 1);
    if (id === 2) {
      const runId = JSON.parse(reply(id).text.split("data: ")[1].split("\n")[0]).runId;
      await send(request(5, "/agent/cancel", "control", { runId }));
      assert.equal(reply(5).status, 200);
      assert.equal(reply(2).last, "end");
    } else if (id === 3) {
      await send({ type: "cancel", id });
      assert.equal(reply(3).last, "data");
    } else {
      input.end();
      await done;
      assert.deepEqual(shutdown, ["pipe-eof"]);
    }
    assert.ok(signals.at(-1).aborted);
    assert.equal(channel.active.size, 0);
    assert.equal(bus._activeRuns.size, 0);
  }
});

test("frame and output budgets limit one stalled stream and reject malformed input", async t => {
  const { send, input, done, shutdown, channel, frames, reply } = await fixture(t, {
    stalled: true,
    adapter: { async *inject() {
      const text = "字".repeat(32 * 1024);
      for (let i = 0; i < 100; ++i) yield { kind: "token", text };
    } },
  });
  await send(request(1, "/agent/inject", "control", post));
  assert.equal(reply(1).last, "abort");
  assert.ok(channel.pending <= 8 * 1024 * 1024 + 128 * 1024);
  assert.ok(frames.filter(f => f.type === "data").every(f => Buffer.from(f.body, "base64").length <= 48 * 1024));
  assert.equal(channel.active.size, 0);
  input.write(Buffer.alloc(1024 * 1024 + 1, 65));
  await done;
  assert.deepEqual(shutdown, ["pipe-invalid"]);
});

test("active request limit is independent of the eight native log requests and IDs", async t => {
  const { channel, send, input, done, frames, reply } = await fixture(t, {
    events: (_, { signal }) => new Promise(resolve => {
      signal.addEventListener("abort", () => resolve({}), { once: true });
    }),
  });
  channel.installLogReader();
  const key = Symbol.for("hachimi.nativeLog");
  const read = process[key];
  const logs = Array.from({ length: 8 }, () => read({ kind: "codex", op: "poll" }));
  const results = Promise.allSettled(logs);
  await assert.rejects(read({ kind: "claude" }), /unavailable/);
  assert.equal(frames.filter(f => f.type === "log").length, 8);
  await send(...Array.from({ length: 49 }, (_, i) =>
    request(i + 1, "/agent/session-events?agentId=fixture&cursor=0&waitMs=100", "read")));
  assert.equal(reply(49).last, "abort");
  assert.equal(channel.active.size, 48);
  await send({ type: "log", id: 2, response: null },
    { type: "log", id: 1, response: { rows: ["ok"] } }, { type: "cancel", id: 3 });
  assert.equal(channel.active.size, 47);
  assert.equal(channel.logs.size, 6);
  await assert.rejects(read({ text: "x".repeat(1024 * 1024) }), /failed/);
  input.end();
  await done;
  assert.equal(channel.active.size, 0);
  assert.equal(channel.logs.size, 0);
  assert.equal(process[key], undefined);
  const settled = await results;
  assert.deepEqual(settled[0].value, { rows: ["ok"] });
  assert.ok(settled.slice(1).every(row => row.status === "rejected"));
});

test("abandoned log requests expire and a late reply cannot satisfy the next one", async t => {
  const { channel, send } = await fixture(t);
  const timers = [];
  const schedule = global.setTimeout;
  t.mock.method(global, "setTimeout", (fn, ms, ...args) => {
    if (ms === 15000) timers.push(fn);
    return schedule(fn, ms, ...args);
  });
  const first = channel.nativeLog({ kind: "codex", op: "poll" });
  assert.equal(timers.length, 1);
  timers[0]();
  await assert.rejects(first, /failed/);
  const second = channel.nativeLog({ kind: "claude", op: "poll" });
  await send({ type: "log", id: 1, response: "stale" }, { type: "log", id: 2, response: "fresh" });
  assert.equal(await second, "fresh");
  assert.equal(channel.logs.size, 0);
});

function waitForManagedReplies(child) {
  const lines = createInterface({ input: child.stdout });
  const messages = [];
  const pending = new Set([1, 2]);
  return new Promise((resolve, reject) => {
    child.once("error", reject);
    child.stdin.once("error", reject);
    child.once("exit", (code, signal) => reject(new Error("managed child exited early: " + (signal ?? code))));
    lines.once("error", reject);
    lines.on("line", raw => {
      try {
        const frame = JSON.parse(raw);
        messages.push(frame);
        if (frame.type === "end" && pending.delete(frame.id) && !pending.size) resolve(messages);
      } catch (error) { reject(error); }
    });
  }).finally(() => {
    lines.close();
    child.stdout.resume(); // Keep draining output for the leak checks through close.
  });
}

test("managed replies wait for both complete lines and fail on signal exit", async () => {
  const child = () => Object.assign(new EventEmitter(), { stdout: new PassThrough(), stdin: new PassThrough() });
  const first = child();
  const replies = waitForManagedReplies(first);
  first.stdout.write('{"type":"end","id":2');
  await tick();
  first.stdout.write('}\n');
  await tick();
  first.stdout.write('{"type":"end","id":1}\n');
  assert.deepEqual((await replies).map(frame => frame.id), [2, 1]);
  const second = child();
  const interrupted = waitForManagedReplies(second);
  second.emit("exit", null, "SIGTERM");
  await assert.rejects(interrupted, /SIGTERM/);
  assert.equal(second.stdout.listenerCount("data"), 0);
});

test("real managed entry publishes parent ports without a listener and exits on EOF", { timeout: 12000 }, async t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "managed-pipe-"));
  const guard = path.join(home, "guard.cjs");
  fs.writeFileSync(guard, [
    'const net = require("node:net");',
    'net.Server.prototype.listen = net.Socket.prototype.connect = () => { throw new Error("unexpected network"); };',
  ].join("\n"));
  const entry = require.resolve("../../clawd-backend-service/src/headless-mqtt");
  const caps = path.join(home, "caps");
  const child = spawn(process.execPath, ["--require", guard, entry, "--managed-stdio-capability", "--managed-http-stdio"], {
    cwd: home, stdio: ["pipe", "pipe", "pipe"], timeout: 10000, killSignal: "SIGKILL",
    env: {
      HOME: home, USERPROFILE: home, TMPDIR: home, TEMP: home, TMP: home, CFFIXED_USER_HOME: home,
      SystemRoot: process.env.SystemRoot, PATH: process.env.PATH,
      HACHIMODOCK_BRIDGE_CAPABILITY_DIR: caps, STATUS_BRIDGE_LOCAL_STATE_DIR: path.join(home, "state"),
      CLAWD_BRIDGE_PORT: "23333", AGENT_BUS_PORT: "8181", AGENT_BUS_DISABLED: "1",
      CLAWD_ENABLED_AGENTS: "opencode", CLAWD_SELECTED_AGENT_ID: "opencode",
      OPENCLAW_ENABLE: "0", CLAWD_SYNC_HOOKS: "0", CLAWD_ENABLE_CODEX_MONITOR: "0",
      CLAWD_ENABLE_CLAUDE_LOG_MONITOR: "0", CLAWD_ENABLE_MIMOCODE: "0",
    },
  });
  const closed = new Promise(resolve => child.once("close", (code, signal) => resolve([code, signal])));
  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
    await closed;
    fs.rmSync(home, { recursive: true, force: true });
  });
  let stdout = "", stderr = "";
  child.stdout.setEncoding("utf8").on("data", chunk => { stdout += chunk; });
  child.stderr.setEncoding("utf8").on("data", chunk => { stderr += chunk; });
  const replies = waitForManagedReplies(child);
  // A request in the same pipe write as bootstrap cannot be swallowed.
  child.stdin.write(line(bootstrap) + line(request(1, "/agent/health")) +
    line(request(2, "/state", "hook", { agent_id: "opencode", state: "working", session_id: "hidden-session" })));
  const messages = await replies;
  assert.equal(child.exitCode, null);
  assert.equal(child.signalCode, null);
  assert.deepEqual(messages[0], { type: "ready" });
  assert.equal(response(messages, 1).status, 200);
  assert.equal(response(messages, 2).status, 200);
  assert.equal(messages.find(f => f.type === "revision").keys[0], "opencode");
  if (process.platform !== "win32") {
    const client = JSON.parse(fs.readFileSync(path.join(caps, "client.json"), "utf8"));
    assert.equal(client.busPort, 8181);
    assert.equal(client.hookPort, 23333);
    assert.deepEqual(Object.keys(client.tokens).sort(), ["control", "read"]);
    assert.deepEqual(Object.keys(JSON.parse(fs.readFileSync(path.join(caps, "hook.json"), "utf8")).tokens), ["hook"]);
  }
  child.stdin.end();
  assert.deepEqual(await closed, [0, null]);
  assert.doesNotMatch(stdout, /hidden-session/);
  assert.ok(Object.values(bootstrap.tokens).every(token => !(stdout + stderr).includes(token)));
  assert.equal(fs.existsSync(path.join(caps, "client.json")), false);
});
