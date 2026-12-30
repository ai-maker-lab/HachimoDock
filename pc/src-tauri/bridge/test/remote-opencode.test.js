"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { EventEmitter } = require("node:events");

const remoteBridgeConfig = require("../hooks/remote-bridge-config");
const {
  createSseParser,
  mapOpenCodeEvent,
  resolveOpenCodeUrl,
  runMonitor,
} = require("../hooks/opencode-remote-monitor");
const { OpenCodeAdapter } = require("../packages/agent-session-bus/src");
const { shouldPublishHookState } = require("../packages/clawd-backend-service/src/headless-mqtt");

test("remote-bridge-config prioritizes CLAWD_BRIDGE_PORT and hook capability port without modifying server-config", () => {
  const preferred = remoteBridgeConfig.resolveRemotePreferredPorts({
    envPort: 23335,
    capabilityPort: 23334,
  });
  const split = remoteBridgeConfig.splitPortCandidates(preferred, { runtimePort: null });
  assert.deepEqual(split.direct, [23335, 23334]);
  assert.deepEqual(split.fallback, [23333, 23336, 23337]);
  assert.equal(remoteBridgeConfig.readHostPrefix({ CLAWD_HOST_PREFIX: "  linux-box\n" }), "linux-box");
  assert.equal(remoteBridgeConfig.readEnvPort({ CLAWD_BRIDGE_PORT: "23336" }), 23336);
  assert.equal(remoteBridgeConfig.readEnvPort({ CLAWD_BRIDGE_PORT: "9999" }), null);
});

test("opencode-remote-monitor maps OpenCode V2 lifecycle events and parses SSE chunks", () => {
  assert.equal(resolveOpenCodeUrl("http://127.0.0.1:4096").pathname, "/event");
  assert.throws(() => resolveOpenCodeUrl("file:///etc/passwd"), /Unsupported OpenCode URL scheme/);

  assert.deepEqual(
    mapOpenCodeEvent({ type: "session.created", properties: { info: { id: "s1", title: "Fix bug" } } }),
    { agent_id: "opencode", state: "idle", session_id: "s1", event: "session.created", session_title: "Fix bug" },
  );
  assert.equal(
    mapOpenCodeEvent({ type: "session.status", properties: { sessionID: "s1", status: { type: "busy" } } }).state,
    "working",
  );
  assert.equal(
    mapOpenCodeEvent({ type: "message.part.updated", properties: { part: { sessionID: "s1", type: "text", text: "Hello" } } }).state,
    "speaking",
  );
  assert.equal(
    mapOpenCodeEvent({ type: "message.part.updated", properties: { part: { sessionID: "s1", type: "tool", state: { status: "error", error: "boom" } } } }).state,
    "error",
  );
  assert.equal(
    mapOpenCodeEvent({ type: "message.part.updated", properties: { part: { sessionID: "s1", type: "subtask", description: "sub" } } }).state,
    "juggling",
  );
  assert.equal(
    mapOpenCodeEvent({ type: "permission.updated", properties: { sessionID: "s1", title: "Allow bash?" } }).state,
    "notification",
  );
  assert.equal(
    mapOpenCodeEvent({ type: "session.compacted", properties: { sessionID: "s1" } }).state,
    "sweeping",
  );
  assert.equal(
    mapOpenCodeEvent({ type: "session.status", properties: { sessionID: "s1", status: { type: "idle" } } }).state,
    "attention",
  );

  const seen = [];
  const parser = createSseParser((ev) => seen.push(ev));
  parser.push(': keepalive\n\ndata: {"type":"session.created","properties":{"sessionID":"s2"}}\n\n');
  parser.push('data: {"type":"session.idle",');
  parser.push('"properties":{"sessionID":"s2"}}\n\ndata: [DONE]\n\n');
  parser.end();
  assert.equal(seen.length, 2);
  assert.equal(seen[0].type, "session.created");
  assert.equal(seen[1].type, "session.idle");
});

test("OpenCodeAdapter reports availability and keeps voice input unsupported", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "opencode-test-"));
  try {
    const empty = new OpenCodeAdapter({ home, env: {} });
    assert.equal((await empty.isAvailable()).ready, false);
    const remote = new OpenCodeAdapter({ home, env: { OPENCODE_SERVER_URL: "http://127.0.0.1:4096" } });
    assert.equal((await remote.isAvailable()).ready, true);
    const events = [];
    for await (const ev of remote.inject("s1", "hello")) events.push(ev);
    assert.equal(events[0].code, "AGENT_INPUT_UNSUPPORTED");
    assert.equal(shouldPublishHookState({ http: { syncHooks: false } }, "opencode"), true);
  } finally {
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("opencode-remote-monitor schedules only one reconnect when mid-stream end/error/close all fire", async () => {
  const requests = [];
  const client = {
    request(_url, _opts, onResponse) {
      const req = new EventEmitter();
      req.end = () => {
        const res = new EventEmitter();
        res.statusCode = 200;
        res.setEncoding = () => {};
        res.resume = () => {};
        req.res = res;
        onResponse(res);
      };
      req.destroy = () => {
        req.destroyed = true;
      };
      requests.push(req);
      return req;
    },
  };

  const stop = runMonitor({
    url: "http://127.0.0.1:4096/event",
    client,
    minReconnectMs: 25,
    maxReconnectMs: 50,
    postState: (_body, _opts, cb) => cb?.(),
  });
  try {
    assert.equal(requests.length, 1);
    const first = requests[0];
    // Simulate a messy mid-stream drop firing end + error + close + req error.
    first.res.emit("end");
    first.res.emit("error", new Error("ECONNRESET"));
    first.res.emit("close");
    first.emit("error", new Error("socket hang up"));

    await new Promise((resolve) => setTimeout(resolve, 65));
    // Must reconnect once (not 2x/4x duplicate loops).
    assert.equal(requests.length, 2);

    // Late close on the first request must not interfere with the second request.
    first.res.emit("close");
    await new Promise((resolve) => setTimeout(resolve, 40));
    assert.equal(requests.length, 2);
  } finally {
    stop();
  }
});

test("the documented remote file list boots both entry points in isolation", t => {
  const { execFileSync } = require("node:child_process");
  const docs = fs.readFileSync(path.join(__dirname, "../../../docs/agent-integration-audit.md"), "utf8");
  const files = docs.match(/^tar -cf - (.+) \| ssh user@linux-host /m)[1].split(" ");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-remote-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  for (const file of files) {
    assert.match(file, /^(?:hooks|packages)\/[a-z0-9/-]+\.js$/);
    const dest = path.join(dir, file);
    fs.mkdirSync(path.dirname(dest), { recursive: true });
    fs.copyFileSync(path.join(__dirname, "..", file), dest);
  }
  // No descriptor, credentials, or running server. Resolve both scripts from
  // the copied tree, never from the developer's bridge or NODE_PATH.
  const options = { cwd: dir, timeout: 5000, input: "{}", env: {
    HOME: dir, USERPROFILE: dir, CLAWD_REMOTE: "1",
    HACHIMODOCK_BRIDGE_CAPABILITY_DIR: dir,
  }};
  execFileSync(process.execPath, ["-e", "require('./hooks/opencode-remote-monitor')"], options);
  execFileSync(process.execPath, ["hooks/clawd-hook.js", "UnknownEvent"], options);
});
