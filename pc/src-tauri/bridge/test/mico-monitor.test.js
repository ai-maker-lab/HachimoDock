"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { test } = require("node:test");
const { createTitleResolver, createTracker, findDaemonLog, parseLine, startMicoMonitor } = require("../agents/mico-monitor");

async function pollUntil(monitor, predicate) {
  for (let i = 0; i < 8 && !predicate(); i++) {
    await new Promise(resolve => setImmediate(resolve));
    monitor.poll();
  }
  assert.ok(predicate());
}

const T0 = Date.now() - 60000;
function stamp(ms) {
  const d = new Date(ms);
  const p = (n, w = 2) => String(n).padStart(w, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
}
function line(ms, message) { return JSON.stringify({ timestamp: stamp(ms), level: "INFO", message, podName: "host" }) + "\n"; }
const attempt = (event, id, extra = "") => `${event} task_id:t-${id} mico_task_id:t-${id} attempt_id:a-${id} runtime_id:r ${extra}`.trim();

test("MiCO lifecycle lines map to pet states and ignore everything else", () => {
  assert.equal(parseLine("not json"), null);
  assert.equal(parseLine(line(T0, "draft model unavailable component:daemon task_id:x issue_id:y")), null);
  assert.equal(parseLine(line(T0, "task.attempt.pre_start task_id:t attempt_id:a")), null);
  assert.deepEqual(parseLine(line(T0, attempt("task.attempt.claimed", 1))),
    { kind: "event", attemptId: "a-1", event: "mico_claimed", state: "working", at: T0 });
  assert.equal(parseLine(line(T0, attempt("acp.prompt.started", 1))).event, "mico_running");
  assert.equal(parseLine(line(T0, attempt("acp.prompt.finished", 1, "outcome:succeeded"))).state, "attention");
  assert.equal(parseLine(line(T0, attempt("acp.prompt.finished", 1, "outcome:failed failure_reason:x"))).state, "error");
  assert.equal(parseLine(line(T0, attempt("task.attempt.execution_settled", 1, "outcome:succeeded run_status:finished operation_succeeded:false"))).state, "error");
  assert.equal(parseLine(line(T0, attempt("provider.process.exited", 1, "phase:provider_process outcome:succeeded exit_code:-1"))), null);
  assert.equal(parseLine(line(T0, attempt("provider.process.exited", 1, "phase:provider_process outcome:cancelled exit_code:-1"))).event, "mico_cancelled");
  assert.deepEqual(parseLine(line(T0, "execenv: reusing env component:daemon task_id:a-1 issue_id:abcdef12-0000 user_name:someone workdir:/private")),
    { kind: "issue", attemptId: "a-1", issueId: "abcdef12-0000", workspaceId: "", at: T0 });
});

test("the newest running attempt wins, finished attempts linger then clear", () => {
  const tracker = createTracker();
  tracker.apply(parseLine(line(T0, attempt("task.attempt.running", 1))));
  tracker.apply(parseLine(line(T0 + 1000, attempt("task.attempt.running", 2))));
  assert.equal(tracker.current(T0 + 2000).id, "a-2");
  tracker.apply(parseLine(line(T0 + 3000, attempt("task.attempt.execution_settled", 2, "outcome:succeeded"))));
  assert.equal(tracker.current(T0 + 4000).id, "a-1");
  tracker.apply(parseLine(line(T0 + 5000, attempt("task.attempt.execution_settled", 1, "outcome:succeeded"))));
  tracker.apply(parseLine(line(T0 + 6000, attempt("acp.prompt.started", 1))));
  assert.equal(tracker.current(T0 + 7000).state, "attention");
  assert.equal(tracker.current(T0 + 5000 + 61000), null);
  tracker.apply(parseLine(line(T0, attempt("task.attempt.running", 3))));
  assert.equal(tracker.current(T0 + 3 * 60 * 60 * 1000), null);
});

test("parallel attempts each keep their own device card", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-parallel-"));
  const log = path.join(home, "profiles", "desk", "daemon.log");
  fs.mkdirSync(path.dirname(log), { recursive: true });
  let now = Date.now();
  fs.writeFileSync(log, line(now, attempt("task.attempt.running", 1)) + line(now + 1, attempt("task.attempt.running", 2))
    + line(now + 2, attempt("acp.prompt.started", 3)) + line(now + 3, attempt("provider.process.exited", 3, "outcome:cancelled")));
  const states = [];
  const titles = { get: () => "" };
  const monitor = startMicoMonitor({ onState: s => states.push(s), findLog: () => log, titles, now: () => now });
  const wait = fn => pollUntil(monitor, fn);
  try {
    const latest = () => Object.fromEntries(states.map(s => [s.session_id, s.state]));
    assert.deepEqual(latest(), { "a-1": "working", "a-2": "working", "a-3": "attention" });
    fs.appendFileSync(log, line(now + 4, attempt("task.attempt.execution_settled", 1, "outcome:succeeded")));
    await wait(() => latest()["a-1"] === "attention");
    assert.deepEqual(latest(), { "a-1": "attention", "a-2": "working", "a-3": "attention" });
    now += 120000;
    await wait(() => latest()["a-1"] === "idle" && latest()["a-3"] === "idle");
    assert.deepEqual(latest(), { "a-1": "idle", "a-2": "working", "a-3": "idle" });
  } finally {
    monitor.stop();
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("monitor tails the newest profile log, survives rotation and never forwards log bodies", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-monitor-"));
  const profiles = path.join(home, "profiles");
  const log = path.join(profiles, "desk", "daemon.log");
  fs.mkdirSync(path.dirname(log), { recursive: true });
  fs.mkdirSync(path.join(profiles, "empty"));
  let now = Date.now();
  fs.writeFileSync(log, "partial garbage line\n" + line(now, attempt("task.attempt.running", 1))
    + line(now, "execenv: reusing env component:daemon task_id:a-1 issue_id:0123abcd-1 workdir:/secret/path"));
  assert.equal(findDaemonLog(profiles), log);
  const lookups = [];
  const titles = createTitleResolver({ cli: "/fake/mico", run(cli, args, options, done) { lookups.push(args); setImmediate(() => done(null, JSON.stringify({ title: "修复登录" }))); } });
  const states = [];
  const monitor = startMicoMonitor({ onState: s => states.push(s), findLog: () => findDaemonLog(profiles), titles, now: () => now });
  const wait = fn => pollUntil(monitor, fn);
  try {
    assert.equal(states[0].agent_id, "mico");
    assert.equal(states[0].state, "working");
    assert.equal(states[0].session_id, "issue-0123abcd-1");
    await wait(() => states.some(s => s.session_title === "修复登录"));
    assert.ok(states.some(s => s.session_title === "修复登录" && s.session_title_explicit));
    assert.deepEqual(lookups, [["issue", "get", "0123abcd-1", "--output", "json"]]);
    fs.renameSync(log, log + ".1");
    fs.writeFileSync(log, line(now, attempt("task.attempt.execution_settled", 1, "outcome:succeeded")));
    await wait(() => states.at(-1).state === "attention");
    assert.equal(states.at(-1).event, "mico_done");
    now += 120000;
    await wait(() => states.at(-1).state === "idle");
    assert.equal(states.at(-1).state, "idle");
    assert.doesNotMatch(JSON.stringify(states), /secret|garbage|workdir/);
  } finally {
    monitor.stop();
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("attempts of the same issue share one card that reports the round", async () => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-issue-"));
  const log = path.join(home, "profiles", "desk", "daemon.log");
  fs.mkdirSync(path.dirname(log), { recursive: true });
  let now = Date.now();
  const env = (id, issue) => line(now, `execenv: reusing env component:daemon task_id:a-${id} issue_id:${issue}`);
  fs.writeFileSync(log, env(1, "iss-1") + line(now, attempt("task.attempt.running", 1))
    + line(now + 1, attempt("task.attempt.execution_settled", 1, "outcome:succeeded")));
  const states = [];
  const monitor = startMicoMonitor({ onState: s => states.push(s), findLog: () => log, titles: { get: () => "" }, now: () => now });
  const wait = fn => pollUntil(monitor, fn);
  try {
    assert.deepEqual([states.at(-1).session_id, states.at(-1).state, states.at(-1).round], ["issue-iss-1", "attention", 1]);
    now += 30000;
    fs.appendFileSync(log, env(2, "iss-1") + line(now, attempt("task.attempt.running", 2)));
    await wait(() => states.at(-1).state === "working");
    assert.deepEqual([states.at(-1).session_id, states.at(-1).state, states.at(-1).round], ["issue-iss-1", "working", 2]);
    fs.appendFileSync(log, env(3, "iss-1") + line(now + 5, attempt("task.attempt.running", 3))
      + line(now + 6, attempt("task.attempt.execution_settled", 2, "outcome:succeeded")));
    await wait(() => states.at(-1).round === 3);
    assert.equal(states.at(-1).state, "working");
    assert.deepEqual([...new Set(states.map(s => s.session_id))], ["issue-iss-1"]);
  } finally {
    monitor.stop();
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("a finished issue card resumes working in the real status tracker", async () => {
  const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-resume-"));
  const log = path.join(home, "profiles", "desk", "daemon.log");
  fs.mkdirSync(path.dirname(log), { recursive: true });
  let now = Date.now();
  const env = (id) => line(now, `execenv: reusing env component:daemon task_id:a-${id} issue_id:9abc0000-1 workspace_id:47606642-40f0`);
  fs.writeFileSync(log, env(1) + line(now, attempt("task.attempt.running", 1))
    + line(now + 1, attempt("task.attempt.execution_settled", 1, "outcome:succeeded")));
  const tracker = new SessionMetricsTracker();
  const lookups = [];
  const titles = createTitleResolver({ cli: "/fake/mico", run(cli, args, options, done) { lookups.push(args); setImmediate(() => done(null, "{\"title\":\"H5迁移\"}")); } });
  // publishClawdState maps the hook state to a status before the tracker sees it.
  const status = { attention: "done", working: "working", error: "error", idle: "idle" };
  const toTracker = ({ agent_id, state, event, session_id }) => tracker.apply({ source: agent_id, sessionId: session_id, state: status[state], event });
  const monitor = startMicoMonitor({ onState: toTracker, findLog: () => log, titles, now: () => now });
  const card = () => tracker.sessionStatuses("mico").find((s) => s.id === "issue-47606642-40f0-9abc0000-1");
  const wait = fn => pollUntil(monitor, fn);
  try {
    assert.equal(card().state, "done");
    fs.appendFileSync(log, env(2) + line(now + 2, attempt("task.attempt.running", 2)));
    await wait(() => card().state === "working");
    assert.equal(card().state, "working");
    assert.deepEqual(lookups[0], ["--workspace-id", "47606642-40f0", "issue", "get", "9abc0000-1", "--output", "json"]);
  } finally {
    monitor.stop();
    fs.rmSync(home, { recursive: true, force: true });
  }
});

test("same-file rewrite, partial UTF-8, profile switches and log disappearance clear stale cards", t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-rewrite-"));
  const records = [];
  let now = T0;
  let file = path.join(home, "first");
  fs.writeFileSync(file, line(now, attempt("task.attempt.running", 1)));
  const monitor = startMicoMonitor({findLog: () => file, now: () => now, onState: s => records.push(s)});
  t.after(() => {
    monitor.stop();
    fs.rmSync(home, { recursive: true, force: true });
  });
  const association = Buffer.from(JSON.stringify({
    timestamp: stamp(now), message: "execenv: task_id:a-2 issue_id:issue2", issue_title: "修复窗口",
  }) + "\n");
  const middle = association.indexOf("窗") + 1;
  fs.writeFileSync(file, association.subarray(0, middle));
  monitor.poll();
  assert.equal(records.at(-1).state, "idle");
  fs.appendFileSync(file, association.subarray(middle));
  fs.appendFileSync(file, line(now, attempt("task.attempt.running", 2)));
  monitor.poll();
  assert.equal(records.at(-1).session_title, "修复窗口");
  now += 31000;
  file = path.join(home, "other");
  fs.writeFileSync(file, line(now, attempt("task.attempt.running", 2)));
  monitor.poll();
  assert.equal(records.at(-2).state, "idle");
  assert.equal(records.at(-1).session_title, "MiCO");
  assert.equal(records.at(-1).session_id, "a-2");
  fs.unlinkSync(file);
  monitor.poll();
  assert.equal(records.at(-1).state, "idle");
  const count = records.length;
  monitor.stop();
  fs.writeFileSync(file, line(now, attempt("task.attempt.running", 3)));
  monitor.poll();
  assert.equal(records.length, count);
});

test("long records are discarded in full and stop retires each active card exactly once", t => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-overflow-"));
  const file = path.join(home, "daemon.log");
  const records = [];
  fs.writeFileSync(file, "q".repeat(67000));
  const monitor = startMicoMonitor({findLog: () => file, now: () => T0, onState: s => records.push(s)});
  t.after(() => {
    monitor.stop();
    fs.rmSync(home, { recursive: true, force: true });
  });
  fs.appendFileSync(file, line(T0, attempt("task.attempt.running", 1)) + line(T0, attempt("task.attempt.running", 2)));
  monitor.poll();
  monitor.stop();
  monitor.stop();
  assert.deepEqual(records.map(s => [s.session_id, s.state]), [["a-2", "working"], ["a-2", "idle"]]);
});

test("issue lookups are scoped, bounded, cancelled on stop and never receive private log text", async () => {
  const calls = [];
  const resolver = createTitleResolver({ cli: "/fake/mico", run: (...args) => calls.push(args) });
  for (const workspace of ["abcdef11", "abcdef12", "abcdef13", "../../home"]) resolver.get("abcdef10", workspace);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(calls.length, 2);
  calls[0][3](null, JSON.stringify({title:"first"}));
  assert.equal(resolver.get("abcdef10", "abcdef11"), "first");
  assert.equal(resolver.get("abcdef10", "abcdef12"), "");
  resolver.stop();
  assert.equal(calls[1][2].signal.aborted, true);
  calls[1][3](null, JSON.stringify({ title:"late" }));
  assert.equal(resolver.get("abcdef10", "abcdef12"), "");
  assert.equal(parseLine(line(T0, "task.attempt.running attempt_id:../../etc")), null);
});

test("MiCO is state-only and appears once in the default adapter registry", async () => {
  const { createDefaultAdapters } = require("../packages/agent-session-bus/src");
  const matches = createDefaultAdapters().filter(a => a.agentId === "mico");
  assert.equal(matches.length, 1);
  assert.equal(matches[0].supportsDirectInject, false);
  assert.equal((await matches[0].inject({}).next()).value.code, "AGENT_INPUT_UNSUPPORTED");
});

test("macOS MiCo follows the default local daemon without enabling Windows chat", {
  skip: process.platform !== "darwin",
}, async (t) => {
  const { MicoAdapter } = require("../packages/agent-session-bus/src/adapters/mico");
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "mico-mac-"));
  const oldRoot = process.env.MICO_HOME;
  process.env.MICO_HOME = home;
  t.after(() => {
    if (oldRoot === undefined) delete process.env.MICO_HOME;
    else process.env.MICO_HOME = oldRoot;
    fs.rmSync(home, { recursive: true, force: true });
  });
  const adapter = new MicoAdapter();
  assert.equal((await adapter.isAvailable()).ready, false);
  const log = path.join(home, "profiles", "desk", "daemon.log");
  fs.mkdirSync(path.dirname(log), { recursive: true });
  const now = Date.now();
  fs.writeFileSync(log, line(now, attempt("task.attempt.running", 8, "draft:private")));
  const availability = await adapter.isAvailable();
  assert.equal(availability.ready, true);
  assert.doesNotMatch(availability.reason, /Windows|按键语音/);
  const states = [];
  let visitedWindows = false;
  const monitor = startMicoMonitor({
    onState: state => states.push(state),
    canDisplayReply: () => { visitedWindows = true; return true; },
    titles: { get: () => "" },
  });
  try {
    assert.equal(states.at(-1).state, "working");
    fs.appendFileSync(log, line(now + 1, attempt("task.attempt.execution_settled", 8, "outcome:succeeded")));
    monitor.poll();
    monitor.poll();
    assert.equal(states.at(-1).event, "mico_done");
    assert.equal(states.filter(s => s.event === "mico_done").length, 1);
    assert.equal(new Set(states.map(s => s.session_id)).size, 1);
    assert.equal(visitedWindows, false);
    assert.doesNotMatch(JSON.stringify(states), /private/);
    const { value } = await adapter.inject({}).next();
    assert.equal(value.code, "AGENT_INPUT_UNSUPPORTED");
    assert.doesNotMatch(value.message, /Windows/);
  } finally { monitor.stop(); }
});

test("MiCO publishes one finished card and removes it from real bridge snapshots at expiration", () => {
  const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");
  const { publishClawdState } = require("../packages/clawd-backend-service/src/headless-mqtt");
  const metricsTracker = new SessionMetricsTracker();
  const updates = [];
  const publisher = { publishSource: payload => updates.push(payload) };
  const publish = (event, state) => publishClawdState({ publisher, metricsTracker }, {
    agent_id: "mico", session_id: "task", session_title: "MiCO", state, event, round: 3,
  });
  publish("mico_task_started", "working");
  assert.equal(updates.at(-1).display.content, "正在处理（第 3 次）");
  publish("mico_done", "attention");
  assert.equal(metricsTracker.sessionStatuses("mico")[0].state, "done");
  publish("mico_idle", "idle");
  assert.equal(updates.at(-1).state, "idle");
  assert.deepEqual(metricsTracker.sessionStatuses("mico"), []);
});

test("MiCo GUI updates one bubble with sanitized current prose, lingers and retires", () => {
  const { createChatTracker } = require("../agents/mico-chat-monitor");
  const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");
  const { publishClawdState } = require("../packages/clawd-backend-service/src/headless-mqtt");
  const metricsTracker = new SessionMetricsTracker();
  const updates = [];
  const config = { metricsTracker, publisher: { publishSource: row => updates.push(row) } };
  let now = T0;
  const tracker = createChatTracker(row => publishClawdState(config, row), () => now);
  const sample = (phase, reply) => {
    now += 500;
    tracker.observe({ phase, title: "主对话", reply, key: "a".repeat(24), anchor: "1".repeat(24) });
  };
  sample("done", "old answer");
  assert.equal(updates.length, 0);
  sample("working");
  assert.equal(updates.at(-1).display.content, "正在思考");
  sample("working", "开头<think>hidden</think> api_key=private");
  assert.equal(updates.at(-1).state, "speaking");
  assert.equal(updates.at(-1).display.content, "开头 api_key=[已隐藏]");
  sample("working", "开头<think>hidden</think> api_key=private");
  assert.equal(updates.length, 2);
  const prose = "长回复".repeat(72) + "🌱结尾";
  sample("working", prose);
  const current = metricsTracker.sessionStatuses("mico");
  assert.equal(current.length, 1);
  assert.equal(current[0].state, "speaking");
  assert.ok(current[0].displayContent.startsWith("…"));
  assert.ok(current[0].displayContent.endsWith("🌱结尾"));
  sample("done");
  sample("done", "最终回复");
  sample("done", "最终回复");
  sample("done", "最终回复");
  sample("done", "ignored");
  assert.equal(updates.at(-1).state, "done");
  assert.equal(updates.at(-1).display.content, "最终回复");
  assert.equal(new Set(updates.map(row => row.sessionId)).size, 1);
  assert.equal(updates.filter(row => row.state === "done").length, 1);
  assert.equal(JSON.stringify(updates).includes("private"), false);
  assert.equal(JSON.stringify(updates).includes("hidden"), false);
  tracker.tick(now + 59_499);
  assert.equal(metricsTracker.sessionStatuses("mico")[0].state, "done");
  tracker.tick(now + 59_500);
  assert.deepEqual(metricsTracker.sessionStatuses("mico"), []);
});

test("MiCo GUI never carries prose across reply boundaries, waits, cancellations or errors", () => {
  const { createChatTracker } = require("../agents/mico-chat-monitor");
  const rows = [];
  let now = T0;
  const tracker = createChatTracker(row => rows.push(row), () => now);
  function sample(phase, reply, title = "主对话") {
    now += 600;
    tracker.observe({ phase, title, reply, key: (title === "主对话" ? "a" : "b").repeat(24),
      anchor: (title === "主对话" ? "1" : "2").repeat(24) });
  }
  sample("working", "第一轮");
  sample("done");
  sample("done");
  sample("done");
  assert.equal(rows.at(-1).display_content, "第一轮");
  sample("working");
  assert.equal(rows.at(-1).event, "mico_task_started");
  assert.equal(rows.at(-1).display_content, undefined);
  sample("working", "第二轮");
  sample("attention");
  for (let i = 0; i < 110; i++) sample("attention");
  assert.equal(rows.at(-1).state, "waiting_user");
  sample("working");
  assert.equal(rows.at(-1).state, "working");
  sample("error", "bad");
  assert.equal(rows.at(-1).state, "error");
  sample("working", "第三轮");
  sample("cancelled", "bad");
  assert.equal(rows.at(-1).event, "mico_cancelled");
  sample("working", "第四轮");
  sample("working", undefined, "新对话");
  assert.equal(rows.at(-2).state, "speaking");
  assert.notEqual(rows.at(-2).session_id, rows.at(-1).session_id);
  assert.equal(rows.at(-1).session_title, "新对话");
  for (let i = 0; i < 4; i++) sample("ready", undefined, "新对话");
  assert.equal(rows.at(-1).state, "done");
  assert.ok(rows.every(row => !row.display_content || row.state === "speaking" || row.display_content === "第一轮"));
  tracker.stop();
});

test("MiCo GUI tracks interleaved chats by link and scopes every reply to its user message", () => {
  const { createChatTracker } = require("../agents/mico-chat-monitor");
  let now = T0;
  const events = [];
  const tracker = createChatTracker(row => events.push(row), () => now);
  const main = "1".repeat(24), travel = "2".repeat(24);
  const first = "a".repeat(24), second = "b".repeat(24);
  const sample = (key, anchor, title, reply, phase = "working", background = {}) => {
    now += 500;
    tracker.observe({ key, anchor, title, reply, phase, background });
  };
  sample(main, first, "主对话", "第一段");
  sample(travel, second, "旅行", "行程", "working", { [main]: "working" });
  sample(main, second, "主对话", "串位");
  sample(main, undefined, "主对话", "无归属");
  sample(travel, first, "旅行", "串位");
  sample(travel, second, "旅行计划", "第二天");
  sample(main, first, "主对话", "第三段", "working", { [travel]: "done" });
  sample(main, first, "主对话", "第三段", "working", { [travel]: "done" });
  sample(main, first, "主对话", "第三段", "working", { [travel]: "done" });
  assert.deepEqual(events.filter(e => e.state === "working").map(e => e.session_id), ["gui-" + main, "gui-" + travel]);
  assert.deepEqual(events.filter(e => e.state === "speaking").map(e => [e.session_title, e.display_content]),
    [["主对话", "第一段"], ["旅行", "行程"], ["旅行计划", "第二天"], ["主对话", "第三段"]]);
  assert.equal(events.at(-1).session_id, "gui-" + travel);
  assert.equal(events.at(-1).state, "done");
  assert.equal(events.at(-1).display_content, "第二天");
  assert.ok(!events.some(e => e.state === "idle"));
  tracker.stop();
});

test("MiCo GUI streams after an early sidebar completion, then finishes once prose stops changing", () => {
  const { createChatTracker } = require("../agents/mico-chat-monitor");
  const rows = [];
  let now = T0;
  const tracker = createChatTracker(row => rows.push(row), () => now);
  const sample = (phase, reply) => {
    now += 500;
    tracker.observe({ phase, title: "主对话", reply, key: "1".repeat(24), anchor: "2".repeat(24) });
  };
  sample("working");
  for (let i = 1; i <= 30; i++) sample(i < 4 ? "ready" : "done", "回答" + i);
  assert.equal(rows.filter(r => r.state === "speaking").length, 30);
  assert.equal(rows.at(-1).display_content, "回答30");
  sample("done", "回答30");
  sample("done", "回答30");
  sample("done", "回答30");
  assert.equal(rows.filter(r => r.state === "done").length, 1);
  assert.equal(rows.at(-1).display_content, "回答30");
});

test("Windows MiCo streams nested article text without the timer, reasoning, input, or progress ticker",
  { skip: process.platform !== "win32" }, t => {
  const { spawnSync } = require("node:child_process");
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), "mico-uia-"));
  t.after(() => fs.rmSync(folder, { recursive: true, force: true }));
  const source = fs.readFileSync(path.join(__dirname, "../agents/mico-chat-windows.ps1"), "utf8");
  const start = source.indexOf("$owner = if");
  assert.ok(start > 0);
  const file = path.join(folder, "fixture.ps1");
  // Load definitions only. Exercise the same PowerShell extractor against the
  // two UIA shapes, without opening a window or consulting real conversations.
  fs.writeFileSync(file, source.slice(0, start) + String.raw`
function Node($type, $cls, $text, $kids=@(), $id='') {
  $node = [pscustomobject]@{Current=[pscustomobject]@{
    ControlType=[Windows.Automation.ControlType]::$type;Name=$text;ClassName=$cls;AutomationId=$id
  }; Kids=$kids}
  $node | Add-Member ScriptMethod FindAll {param($scope,$condition)
    if ($condition -eq $group) {return ,@($this.Kids|Where-Object {$_.Current.ControlType -eq [Windows.Automation.ControlType]::Group})}
    return ,$this.Kids
  }
  return $node
}
$hidden=Node 'Group' 'tool' '' @((Node 'Text' '' 'private'))
$trigger=Node 'Button' 'mico-task-execution-process-trigger' 'Execution process'
$textNode=Node 'Text' '' 'public text'
$region=Node 'Group' 'mico-ask-conversation' '' @($trigger,$hidden,$textNode) 'mico-task-execution-history-abc'
$progress=Node 'Group' 'mico-conversation-progress-slot' '' @((Node 'Text' '' 'progress'))
$timer=Node 'Group' 'mico-task-execution-elapsed' '' @((Node 'Text' '' '10s'))
$header=Node 'Button' 'mico-task-execution-live-header-trigger' 'Collapse'
$live=Node 'Group' 'mico-task-thread' '' @($timer,$header,(Node 'Group' '' '' @($region,$progress)))
if ((Get-MiCoReply (Get-ReplyParts $live)) -cne 'public text') {throw 'live reply unavailable'}
$trigger.Current.Name='Collapse'
if (Get-MiCoReply (Get-ReplyParts $live)) {throw 'expanded process exposed'}
$final=Node 'Group' 'mico-task-thread' '' @((Node 'Button' 'mico-task-execution-record-trigger' 'Expand'),$hidden,$textNode)
if ((Get-MiCoReply (Get-ReplyParts $final)) -cne 'public text') {throw 'final reply unavailable'}
$user=Node 'Group' 'mico-task-thread' '' @($textNode,(Node 'Button' 'mico-ui-button' 'Edit'))
if (Get-MiCoReply (Get-ReplyParts $user)) {throw 'user text exposed'}
`);
  const exe = path.join(process.env.SystemRoot, "System32/WindowsPowerShell/v1.0/powershell.exe");
  const result = spawnSync(exe, ["-NoProfile", "-NonInteractive", "-File", file],
    { windowsHide: true, encoding: "utf8", timeout: 12000 });
  assert.equal(result.status, 0, result.stderr);
});
