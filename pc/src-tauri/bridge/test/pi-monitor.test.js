"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { localDay, parseRecord, parseUsage, sessionsRoot, startPiMonitor } = require("../agents/pi-monitor");

const base = Date.now();
const iso = (ms) => new Date(ms).toISOString();

function sessionLine(id, cwd, at) {
  return JSON.stringify({ type: "session", version: 3, id, timestamp: iso(at), cwd }) + "\n";
}
function messageLine(role, at, extra = {}) {
  return JSON.stringify({
    type: "message",
    id: "m-" + at,
    parentId: null,
    timestamp: iso(at),
    message: { role, timestamp: at, ...extra },
  }) + "\n";
}
function usage(total, input, output, cacheRead = 0) {
  return { input, output, cacheRead, cacheWrite: 0, totalTokens: total, cost: { total: 0 } };
}

test("session records map to pet states without reading message text", () => {
  const at = base;
  assert.deepEqual(parseRecord(JSON.parse(sessionLine("s-1", "/work/project", at))), {
    kind: "session", sessionId: "s-1", cwd: "/work/project", at,
  });
  assert.deepEqual(parseRecord({ type: "model_change", timestamp: iso(at) }), null);
  assert.deepEqual(parseRecord({ type: "message", timestamp: iso(at), message: { role: "system", timestamp: at } }), null);
  assert.equal(parseRecord(JSON.parse(messageLine("user", at, { content: [{ type: "text", text: "secret" }] }))).state, "working");
  assert.equal(parseRecord(JSON.parse(messageLine("user", at))).event, "pi_user");
  const toolCall = parseRecord(JSON.parse(messageLine("assistant", at, { stopReason: "toolUse", usage: usage(120, 100, 20) })));
  assert.equal(toolCall.state, "working");
  assert.equal(toolCall.event, "pi_tool_call");
  assert.equal(toolCall.usage.totalTokens, 120);
  assert.equal(parseRecord(JSON.parse(messageLine("toolResult", at, { isError: false }))).event, "pi_tool_result");
  assert.equal(parseRecord(JSON.parse(messageLine("toolResult", at, { isError: true }))).state, "error");
  assert.equal(parseRecord(JSON.parse(messageLine("assistant", at, { stopReason: "stop" }))).event, "pi_done");
  assert.equal(parseRecord(JSON.parse(messageLine("assistant", at, { stopReason: "stop" }))).state, "attention");
  assert.equal(parseRecord(JSON.parse(messageLine("assistant", at, { stopReason: "aborted" }))).event, "pi_aborted");
  const failed = parseRecord(JSON.parse(messageLine("assistant", at, { stopReason: "error", errorMessage: "401: bad key" })));
  assert.equal(failed.state, "error");
  assert.equal(failed.event, "pi_error");
  assert.equal(parseRecord({ type: "compaction", timestamp: iso(at), usage: usage(50, 40, 10) }).state, "sweeping");
  assert.deepEqual(parseUsage({ input: 3, output: 4, totalTokens: 7 }), {
    totalTokens: 7, inputTokens: 3, outputTokens: 4, cachedInputTokens: 0, cacheCreationInputTokens: 0,
  });
  assert.equal(parseUsage({}), null);
});

test("sessionsRoot honours PI_CODING_AGENT_DIR and defaults to ~/.pi/agent/sessions", () => {
  assert.equal(sessionsRoot({}, "/home/u"), path.join("/home/u", ".pi", "agent", "sessions"));
  assert.equal(sessionsRoot({ PI_CODING_AGENT_DIR: "/opt/pi-agent" }, "/home/u"), path.join("/opt/pi-agent", "sessions"));
});

test("monitor reports Pi state and today's token total from the session JSONL", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "pi-monitor-"));
  const dir = path.join(root, "--work-project--");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session.jsonl");
  const yesterday = base - 24 * 60 * 60 * 1000;
  fs.writeFileSync(file, [
    sessionLine("s-1", "/work/project", base),
    messageLine("assistant", yesterday, { stopReason: "stop", usage: usage(999, 900, 99) }),
    messageLine("user", base, { content: [{ type: "text", text: "hello" }] }),
    messageLine("assistant", base + 1000, { stopReason: "toolUse", usage: usage(100, 80, 20) }),
  ].join(""));
  const payloads = [];
  const monitor = startPiMonitor({
    root,
    intervalMs: 10,
    now: () => base + 2000,
    onState: (payload) => payloads.push(payload),
  });
  try {
    await until(() => payloads.some((p) => p.state === "working"), 2000);
    const first = payloads.find((p) => p.state === "working");
    assert.equal(first.agent_id, "pi");
    assert.equal(first.event, "pi_tool_call");
    assert.equal(first.session_id, "s-1");
    assert.equal(first.session_title, "project");
    assert.equal(first.dailyTokenUsage.totalTokens, 100, "yesterday's usage must not leak into today");
    assert.equal(first.dailyTokenUsage.inputTokens, 80);
    assert.equal(first.dailyTokenUsage.outputTokens, 20);

    fs.appendFileSync(file, [
      messageLine("toolResult", base + 2000, { isError: false }),
      messageLine("assistant", base + 3000, { stopReason: "stop", usage: usage(250, 200, 50) }),
    ].join(""));
    await until(() => payloads.some((p) => p.state === "attention"), 2000);
    const done = payloads.find((p) => p.state === "attention");
    assert.equal(done.event, "pi_done");
    assert.equal(done.dailyTokenUsage.totalTokens, 350);
    assert.equal(payloads.some((p) => p.state === "speaking"), false, "tool results stay working states");
  } finally {
    monitor.stop();
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("monitor clears to idle after the recent window and ignores stale sessions", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "pi-monitor-stale-"));
  const dir = path.join(root, "--work-project--");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session.jsonl");
  fs.writeFileSync(file, [
    sessionLine("s-2", "/work/project", base),
    messageLine("user", base, { content: [] }),
  ].join(""));
  let now = base + 1000;
  const payloads = [];
  const monitor = startPiMonitor({
    root,
    intervalMs: 10,
    now: () => now,
    onState: (payload) => payloads.push(payload),
  });
  try {
    await until(() => payloads.some((p) => p.state === "working"), 2000);
    now = base + 400 * 1000;
    await until(() => payloads.some((p) => p.state === "idle"), 2000);
    const idle = payloads.find((p) => p.state === "idle");
    assert.equal(idle.event, "pi_idle");
    assert.equal(idle.session_id, "s-2");
    assert.equal(idle.dailyTokenUsage, undefined, "no usage counters means no usage snapshot");
  } finally {
    monitor.stop();
    fs.rmSync(root, { recursive: true, force: true });
  }
  assert.equal(localDay(base), localDay(base));
});

test("monitor ignores files whose mtime predates today", async () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "pi-monitor-old-"));
  const dir = path.join(root, "--work-old--");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session.jsonl");
  fs.writeFileSync(file, sessionLine("s-3", "/work/old", base) + messageLine("user", base, {}));
  const old = new Date(base - 3 * 24 * 60 * 60 * 1000);
  fs.utimesSync(file, old, old);
  const payloads = [];
  const monitor = startPiMonitor({
    root,
    intervalMs: 10,
    now: () => base,
    onState: (payload) => payloads.push(payload),
  });
  try {
    await new Promise((resolve) => setTimeout(resolve, 80));
    assert.deepEqual(payloads, []);
  } finally {
    monitor.stop();
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("missing session logs stay quiet and do not throw", async () => {
  const payloads = [];
  const monitor = startPiMonitor({
    root: path.join(os.tmpdir(), "pi-monitor-does-not-exist-" + process.pid),
    intervalMs: 10,
    now: () => base,
    onState: (payload) => payloads.push(payload),
  });
  await new Promise((resolve) => setTimeout(resolve, 60));
  monitor.stop();
  assert.deepEqual(payloads, []);
});

async function until(predicate, timeoutMs) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (predicate()) return;
    await new Promise((resolve) => setTimeout(resolve, 10));
  }
  throw new Error("condition not met within " + timeoutMs + "ms");
}
