"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { setTimeout: delay } = require("node:timers/promises");
const { startPiMonitor, sessionsRoot } = require("../agents/pi-monitor");
const { PiAdapter } = require("../packages/agent-session-bus/src/adapters/pi");
const backend = "../packages/clawd-backend-service/src/";
const { LocalStatePublisher, publishClawdState } = require(backend + "headless-mqtt");
const { SessionMetricsTracker } = require(backend + "status-metrics");

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pi-tests-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

test("Pi: custom agent dir and default installation are both read-only", async t => {
  const home = fixture(t);
  assert.equal(sessionsRoot({}, home), path.join(home, ".pi", "agent", "sessions"));
  assert.equal(sessionsRoot({ PI_CODING_AGENT_DIR: "relative" }, home), "");
  const adapter = new PiAdapter({ env: { PI_CODING_AGENT_DIR: home }, home });
  assert.equal((await adapter.isAvailable()).ready, false);
  fs.mkdirSync(path.join(home, "sessions"));
  assert.equal((await adapter.isAvailable()).ready, true);
  assert.equal(adapter.supportsDirectInject, false);
  assert.deepEqual(await adapter.listSessions(), []);
  await assert.rejects(adapter.openNew(), /Pi/);
  const result = await adapter.inject({ text: "DO NOT SEND" }).next();
  assert.equal(result.value.code, "AGENT_INPUT_UNSUPPORTED");
  assert.ok(!JSON.stringify(result).includes("DO NOT SEND"));
});

test("Pi: paged private snapshots and watch hints update the local ledger once per delta", async t => {
  const root = fixture(t);
  const publisher = new LocalStatePublisher({ enabledSources: ["pi"], localStateDir: root });
  const metricsTracker = new SessionMetricsTracker();
  const requests = [];
  const next = [
    { more: true, rows: [] },
    { more: false, rows: [], usage: { totalTokens: 123 }, baseline: true },
    { more: false, rows: [{ event: "pi_done", state: "done", session_id: "pi-id", extra: "PRIVATE" }],
      usage: { totalTokens: 160 } },
    { more: false, rows: [{ event: "pi_tool_call", state: "working", session_id: "pi-id" }],
      usage: { totalTokens: 160 } },
    { more: false, rows: [{ event: "pi_error", state: "error", session_id: "pi-id" }],
      usage: { totalTokens: 160 } },
    { more: false, rows: [{ event: "pi_idle", state: "idle", session_id: "pi-id" }],
      usage: { totalTokens: 160 } },
  ];
  let notify, closed = false;
  const monitor = startPiMonitor({
    root,
    watch(_root, _opts, fn) {
      notify = fn;
      return Object.assign(new EventEmitter(), { close() { closed = true; } });
    },
    request: async plan => { requests.push(plan); return next.shift(); },
    onUsage: event => publisher.componentUsage.observe(event),
    onState: row => publishClawdState({ publisher, metricsTracker, channel: "pi-local" }, row),
  });
  t.after(() => monitor.stop());
  await delay(0);
  assert.deepEqual(requests.map(p => p.op), ["start", "more"]);
  const ledger = () => JSON.parse(fs.readFileSync(path.join(root, "component-usage/counts.json"), "utf8"));
  assert.equal(ledger().agents.pi.today, 123);
  assert.deepEqual(ledger().windows, {});
  const summary = path.join(root, "pi.json");
  assert.equal(fs.existsSync(summary), false);
  for (const state of ["done", "working", "error", "idle"]) {
    notify("change", "project/session.jsonl");
    for (let i = 0; i < 80 && publisher.getSourceState("pi") !== state; i++) await delay(10);
    assert.deepEqual(requests.at(-1).dirty, ["project/session.jsonl"]);
    assert.equal(publisher.getSourceState("pi"), state);
    const raw = fs.readFileSync(summary, "utf8");
    assert.ok(!/PRIVATE|session\.jsonl/.test(raw));
    assert.equal(JSON.parse(raw).display.title, "Pi");
  }
  assert.deepEqual(metricsTracker.sessionStatuses("pi"), []);
  assert.equal(ledger().agents.pi.today, 160);
  assert.equal(Object.values(ledger().windows).reduce((sum, n) => sum + n, 0), 37);
  monitor.stop();
  assert.ok(closed);
  assert.equal(requests.at(-1).op, "stop");
});

test("Pi: unfollow discards in-flight native results and closes the reader", async () => {
  const events = [], requests = [];
  let resolve;
  const m = startPiMonitor({
    root: "",
    request: p => {
      requests.push(p.op);
      if (p.op === "start") return new Promise(r => { resolve = r; });
    },
    onState: e => events.push(e),
    onUsage: e => events.push(e),
  });
  m.stop();
  resolve({ more: false, rows: [{ state: "working" }], usage: { totalTokens: 360 } });
  await delay(0);
  assert.deepEqual(requests, ["start", "stop"]);
  assert.deepEqual(events, []);
});
