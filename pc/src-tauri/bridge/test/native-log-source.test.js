"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const { Worker } = require("node:worker_threads");
const { once } = require("node:events");
const { createHash } = require("node:crypto");
const path = require("node:path");
const fs = require("node:fs");
const os = require("node:os");

const { NativeLogSource } = require("../agents/native-log-source");
const Codex = require("../agents/codex-log-monitor");
const Claude = require("../agents/claude-log-monitor");

function fixture(t) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "bridge-jsonl-"));
  t.after(() => fs.rmSync(root, { force: true, recursive: true }));
  return root;
}
function page(...rows) {
  return { rows, more: false };
}

const claudeFile = { op: "file", key: "project/local.jsonl", reset: true, last: true, offset: 100 };
const live = [false, false, { type: "assistant", message: { role: "assistant", content: "hello" } }];

test("managed Codex uses one cursor across pages, restores the final active state and accounts once", async t => {
  const dir = fixture(t);
  const states = [], calls = [];
  const monitor = new Codex({ SESSION_DIR: dir, SESSION_INDEX_PATH: "", WATCH_FILES: false },
    (id, state, event, extra) => states.push({ id, state, event, extra }));
  monitor.bootstrapDesktopLogState = () => {};
  monitor.pollDesktopLogState = () => {};
  monitor.desktopTurnCompletedWork = () => false;
  monitor.getIndexedTitle = () => "";
  const key = "rollout-date-12345678-1234-1234-1234-123456789abc.jsonl";
  const row = payload => [false, true, { type: "event_msg", timestamp: new Date().toISOString(), payload }];
  const pages = [
    { more: true, rows: [{
      op: "file", key, reset: true, restore: true, daily: true, modified: Date.now(),
      events: [row({ type: "task_started", turn_id: "t" }), row({ type: "user_message", message: "test" })],
    }] },
    page({
      op: "continue", last: true, offset: 300,
      events: [
        row({ type: "token_count", info: { total_token_usage: { total_tokens: 19, input_tokens: 9, output_tokens: 10 } } }),
        row({ type: "agent_message", message: "reply" }),
      ],
    }),
    page({
      op: "file", key, reset: false, last: true, offset: 400,
      events: [row({ type: "task_complete", turn_id: "t", last_agent_message: "reply" })],
    }),
    page({ op: "drop", key }),
  ];
  const source = new NativeLogSource("codex", monitor, async plan => {
    calls.push(plan);
    return pages.shift();
  });
  t.after(() => source.stop());
  await source.poll(true);
  assert.deepEqual(calls.map(p => p.op), ["start", "more"]);
  assert.equal(calls[0].root, dir);
  assert.deepEqual(states.map(e => e.state), ["speaking", "idle"]);
  assert.equal(states[1].extra.dailyTokenUsage.totalTokens, 19);
  assert.equal(monitor.tracked.get(path.join(dir, key)).offset, 300);
  await source.poll();
  assert.equal(states.at(-1).state, "attention");
  assert.equal(states.at(-1).id, "codex:12345678-1234-1234-1234-123456789abc");
  await source.poll();
  assert.equal(monitor.tracked.size, 0);
  assert.equal(fs.existsSync(path.join(dir, key)), false);
});

test("Codex accepts a full-message receipt only on the managed projection path", t => {
  const monitor = new Codex({ SESSION_DIR: fixture(t), SESSION_INDEX_PATH: "", WATCH_FILES: false });
  const entry = monitor.createEntry("codex:test", 0, false);
  const hash = text => createHash("sha256").update(text).digest("hex");
  const payload = {
    type: "user_message", message: "preview",
    messageHash: hash("preview plus omitted bytes"), browserContextNormalized: true,
  };
  const record = { type: "event_msg", payload };
  monitor.processLine(JSON.stringify(record), entry);
  assert.equal(entry.lastUserHash, hash("preview"));
  assert.equal(entry.browserContextNormalized, false);
  monitor.processRecord(record, entry, true);
  assert.equal(entry.lastUserHash, payload.messageHash);
  assert.equal(entry.browserContextNormalized, true);
});

test("Claude seed only updates counters and an in-flight poll is cancelled on stop", async t => {
  const states = [];
  const monitor = new Claude({ PROJECTS_ROOT: fixture(t) }, (...args) => states.push(args));
  monitor.pollProcessState = () => {};
  const history = [true, false, {
    sessionId: "local", message: { id: "m" }, usage: { input_tokens: 3, output_tokens: 4 },
  }];
  let resolve;
  const source = new NativeLogSource("claude", monitor, async req => req.op === "start"
    ? page({ ...claudeFile, seeded: true, events: [history, history] })
    : new Promise(r => { resolve = r; }));
  await source.poll(true);
  assert.deepEqual(states.map(e => e[2]), ["claude:daily_token_snapshot"]);
  assert.equal(states[0][3].dailyTokenUsage.totalTokens, 7);
  assert.throws(() => source.consume({ ...claudeFile, key: "../outside.jsonl" }, false), /invalid log cursor/);
  const poll = source.poll();
  await source.poll();
  source.stop();
  resolve(page({ ...claudeFile, reset: false, events: [live] }));
  await poll;
  assert.equal(states.length, 1);
});

for (const fallback of [false, true]) {
  const title = fallback ? "worker restarts the independent JS tail on unsupported native RPC"
    : "worker relays private requests and consumes projected records without a local file";
  test(title, { timeout: 6000 }, async t => {
    const root = fixture(t);
    const file = path.join(root, "project", "local.jsonl");
    if (fallback) {
      fs.mkdirSync(path.dirname(file));
      fs.writeFileSync(file, "");
    }
    const worker = new Worker(path.join(__dirname, "../agents/log-monitor-worker.js"), {
      workerData: {
        kind: "claude", nativeLog: true,
        config: { PROJECTS_ROOT: root, POLL_INTERVAL_MS: 40, PROCESS_NAMES_WIN: [], PROCESS_NAMES_UNIX: [] },
      },
      env: { HOME: root, USERPROFILE: root, CLAUDE_HOME: root },
    });
    t.after(() => worker.terminate());
    const requests = [];
    let ready = false;
    const state = await new Promise((resolve, reject) => {
      worker.once("error", reject);
      worker.on("message", message => {
        if (message.type === "native-log-request") {
          const req = message.request;
          requests.push(req);
          const response = fallback ? null : page({
            ...claudeFile, reset: req.op === "start", events: req.op === "start" ? [] : [live],
          });
          worker.postMessage({ type: "native-log-response", id: message.id, response });
        } else if (message.type === "ready") {
          ready = true;
          if (fallback) fs.appendFileSync(file, JSON.stringify(live[2]) + "\n");
        } else if (message.type === "state") resolve(message);
      });
    });
    assert.equal(ready, true);
    assert.equal(state.event, "claude:assistant_message");
    assert.equal(state.sessionId, "local");
    assert.equal(requests[0].kind, "claude");
    assert.equal(requests[0].root, root);
    assert.deepEqual(requests.map(req => req.op), fallback ? ["start"] : ["start", "poll"]);
    const exit = once(worker, "exit");
    worker.postMessage({ type: "stop" });
    assert.deepEqual(await exit, [0]);
  });
}

test("Antigravity projected bootstrap preserves approvals and renews or clears the latest reply on time", async t => {
  const Antigravity = require("../agents/antigravity-log-monitor");
  const dir = fixture(t);
  let now = 1000;
  const states = [];
  const monitor = new Antigravity({ brainDir: dir, now: () => now, idleClearMs: 60000 },
    (id, state, event, extra) => states.push({ id, state, event, ...extra.display }));
  monitor.listTranscripts = () => assert.fail("managed monitor must not reread the transcript");
  const row = (history, ...events) => ({ op: "transcript", id: "session", history, events });
  const replies = [
    { more: true, rows: [row(true, { type: "USER_INPUT", content: "My plan" })] },
    page(row(true, { type: "PLANNER_RESPONSE", tool_calls: [
      { id: "a", name: "write_file", feedback: true }, { id: "b", name: "ask_question", feedback: false },
    ] })),
    page(row(false,
      { type: "GENERIC", tool_call_id: "b", status: "CANCELED" },
      { type: "GENERIC", tool_call_id: "a", status: "DONE" },
      { type: "PLANNER_RESPONSE", content: "Proceed?", status: "DONE" })),
    page(),
    page(row(false, { type: "USER_INPUT", content: "Proceed" },
      { type: "PLANNER_RESPONSE", content: "OK", status: "DONE" })),
    page(),
  ];
  const source = new NativeLogSource("antigravity", monitor, async () => replies.shift());
  t.after(() => source.stop());
  await source.poll(true);
  assert.deepEqual(states.map(s => s.event), ["antigravity:ready"]);
  await source.poll();
  assert.deepEqual(states.slice(1).map(s => s.state), ["waiting_user", "working", "waiting_user"]);
  assert.equal(states.at(-1).title, "My plan");
  now += 90000;
  await source.poll();
  assert.equal(states.at(-1).state, "waiting_user");
  assert.equal(states.at(-1).content, "Proceed?");
  await source.poll();
  assert.equal(states.at(-1).state, "done");
  now += 60000;
  await source.poll();
  assert.equal(states.at(-1).event, "antigravity:idle_clear");
});

test("Antigravity worker consumes managed transcript records without any local files", { timeout: 6000 }, async t => {
  const root = fixture(t);
  const worker = new Worker(path.join(__dirname, "../agents/log-monitor-worker.js"), {
    workerData: { kind: "antigravity", nativeLog: true, config: { brainDir: root } },
    env: { HOME: root, USERPROFILE: root },
  });
  t.after(() => worker.terminate());
  const requests = [];
  const reply = await new Promise((resolve, reject) => {
    worker.once("error", reject);
    worker.on("message", message => {
      if (message.type === "native-log-request") {
        const req = message.request;
        requests.push(req);
        const history = req.op === "start";
        const response = page({ op: "transcript", id: "project", history, events: [history
          ? { type: "USER_INPUT", content: "Task" }
          : { type: "PLANNER_RESPONSE", content: "Finished", status: "DONE" }] });
        worker.postMessage({ type: "native-log-response", id: message.id, response });
      } else if (message.event === "antigravity:response") {
        resolve(message);
      }
    });
  });
  assert.equal(requests[0].root, root);
  assert.deepEqual(requests.map(r => r.op), ["start", "poll"]);
  assert.equal(reply.sessionId, "project");
  assert.equal(reply.extra.display.title, "Task");
  assert.equal(reply.extra.display.content, "Finished");
  const exit = once(worker, "exit");
  worker.postMessage({ type: "stop" });
  assert.deepEqual(await exit, [0]);
});
