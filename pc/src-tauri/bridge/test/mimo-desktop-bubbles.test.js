"use strict";

const assert = require("node:assert/strict");
const { mkdtempSync, rmSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { DatabaseSync } = require("node:sqlite");
const { test } = require("node:test");
const { startMimoDesktopMonitor } = require("../agents/mimo-desktop-monitor");
const { publishClawdState } = require("../packages/clawd-backend-service/src/headless-mqtt");
const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");

test("MiMo Desktop bubbles track the current step and replace streaming text without replaying it", t => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 1800000000000 });
  const directory = mkdtempSync(path.join(os.tmpdir(), "mimo-bubbles-"));
  const filename = path.join(directory, "mimocode.db");
  const db = new DatabaseSync(filename);
  let monitor;
  t.after(() => {
    monitor?.stop();
    db.close();
    rmSync(directory, { recursive: true, force: true });
  });
  db.exec(`
    PRAGMA journal_mode=WAL;
    CREATE TABLE session (id TEXT PRIMARY KEY, version TEXT);
    CREATE TABLE inbox (id TEXT PRIMARY KEY, receiver_session_id TEXT, receiver_actor_id TEXT,
      type TEXT, state TEXT, outcome TEXT, input_message_id TEXT, delivery_message_id TEXT,
      created_at INTEGER, time_updated INTEGER);
    CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
    CREATE TABLE part (id TEXT PRIMARY KEY, session_id TEXT, message_id TEXT, time_created INTEGER, data TEXT);
    INSERT INTO session VALUES ('desktop', 'desktop-test'), ('other', 'desktop-test');
  `);
  db.prepare("INSERT INTO inbox VALUES ('turn', 'desktop', 'main', 'user', 'active', NULL, 'input', 'a1', ?, ?)")
    .run(Date.now(), Date.now());
  function assistant(id, finish, parentID = "input", session = "desktop") {
    db.prepare("INSERT INTO message VALUES (?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET data=excluded.data")
      .run(id, session, Date.now(), JSON.stringify({ role: "assistant", parentID, finish }));
  }
  function part(id, message, data, session = "desktop") {
    db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?) ON CONFLICT(id) DO UPDATE SET data=excluded.data")
      .run(id, session, message, Date.now(), JSON.stringify(data));
  }
  const read = status => ({
    type: "tool", tool: "read",
    state: { status, title: "PRIVATE_TITLE", input: { filePath: "PRIVATE_PATH" }, output: "PRIVATE_RESULT" },
  });

  assistant("a1");
  part("reason", "a1", { type: "reasoning", text: "PRIVATE_REASONING" });
  part("hidden", "a1", { type: "text", text: "PRIVATE_HIDDEN", ignored: true });
  part("synthetic", "a1", { type: "text", text: "PRIVATE_SYNTHETIC", synthetic: true });
  assistant("old", "stop", "previous-input");
  part("old-text", "old", { type: "text", text: "PRIVATE_PREVIOUS" });
  assistant("other-answer", "stop", "input", "other");
  part("other-text", "other-answer", { type: "text", text: "PRIVATE_OTHER" }, "other");
  part("foreign", "a1", { type: "text", text: "PRIVATE_FOREIGN_PART" }, "other");

  const raw = [];
  const published = [];
  const metricsTracker = new SessionMetricsTracker();
  const config = { channel: "mimo-desktop", metricsTracker, publisher: { publishSource: p => published.push(p) } };
  monitor = startMimoDesktopMonitor({
    filename, canDisplayReply: () => true,
    onState(payload) {
      raw.push(payload);
      publishClawdState(config, payload);
    },
  });
  const tick = () => t.mock.timers.tick(250);
  const expected = [];
  function expectBubble(state, content) {
    expected.push([state, content]);
    assert.deepEqual(published.map(p => [p.state, p.display.content]), expected);
    assert.deepEqual(metricsTracker.sessionEventLog.map(({ session }) => [session.state, session.displayContent]), expected);
    const sessions = metricsTracker.sessionStatuses("mimocode");
    assert.equal(sessions.length, 1);
    assert.equal(sessions[0].displayContent, content);
  }
  expectBubble("working", "正在思考");
  part("tool1", "a1", read("running"));
  tick();
  expectBubble("working", "正在读取资料");

  part("tool1", "a1", read("completed"));
  assistant("a1", "tool-calls");
  assistant("a2");
  part("stream", "a2", { type: "text", text: "<think>PRIVATE_THINK</think>正在检查配置" });
  tick();
  expectBubble("speaking", "正在检查配置");
  part("stream", "a2", { type: "text", text: "已经定位配置项" });
  tick();
  expectBubble("speaking", "已经定位配置项");
  // Neither a metadata-only change nor an unchanged poll replays this line.
  part("reason", "a1", { type: "reasoning", text: "PRIVATE_CHANGE" });
  tick();
  tick();

  // A tool started by this same message keeps its public progress line.
  part("inline", "a2", read("running"));
  tick();
  expectBubble("working", "已经定位配置项");
  part("inline", "a2", read("completed"));
  assistant("a2", "tool-calls");
  // A new tool-only message must replace that line with a safe action.
  assistant("a3");
  part("tool2", "a3", read("running"));
  tick();
  expectBubble("working", "正在读取资料");
  part("tool2", "a3", read("completed"));
  assistant("a3", "tool-calls");
  assistant("a4", "stop");
  part("final-reason", "a4", { type: "reasoning", text: "PRIVATE_FINAL_REASON" });
  part("final", "a4", { type: "text", text: "配置检查通过。" });
  db.prepare("UPDATE inbox SET state='settled', outcome='success', time_updated=?").run(Date.now());
  tick();
  t.mock.timers.tick(2000);
  expectBubble("done", "配置检查通过。");
  assert.equal(raw.length, expected.length);
  assert.ok(published.every(p => p.sessionId === "desktop" && !p.messages.lastUser && !p.messages.lastAgent));
  assert.doesNotMatch(JSON.stringify([raw, published, metricsTracker.sessionEventLog]), /PRIVATE_/);
});

test("MiMo waits for late final parts and never completes with stale progress or hidden text", t => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 1800000000000 });
  const directory = mkdtempSync(path.join(os.tmpdir(), "mimo-late-"));
  const filename = path.join(directory, "mimocode.db");
  const db = new DatabaseSync(filename);
  const events = [];
  let monitor;
  t.after(() => {
    monitor?.stop();
    db.close();
    rmSync(directory, { recursive: true, force: true });
  });
  db.exec(`
    CREATE TABLE session (id TEXT PRIMARY KEY, version TEXT);
    CREATE TABLE inbox (id TEXT PRIMARY KEY, receiver_session_id TEXT, receiver_actor_id TEXT,
      type TEXT, state TEXT, outcome TEXT, input_message_id TEXT, created_at INTEGER, time_updated INTEGER);
    CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
    CREATE TABLE part (message_id TEXT, data TEXT);
    INSERT INTO session VALUES ('s', 'desktop-test');
  `);
  const begin = id => db.prepare("INSERT INTO inbox VALUES (?, 's', 'main', 'user', 'active', NULL, ?, ?, ?)")
    .run(id, id, Date.now(), Date.now());
  const message = (id, parentID, finish) => db.prepare("INSERT INTO message VALUES (?, 's', ?, ?)")
    .run(id, Date.now(), JSON.stringify({ role: "assistant", parentID, finish }));
  const text = (id, value, extra = {}) => db.prepare("INSERT INTO part VALUES (?, ?)")
    .run(id, JSON.stringify({ type: "text", text: value, ...extra }));
  const settle = (id, outcome = "success") =>
    db.prepare("UPDATE inbox SET state='settled', outcome=?, time_updated=? WHERE id=?")
      .run(outcome, Date.now(), id);

  begin("first");
  message("step1", "first", "tool-calls");
  text("step1", "临时进度");
  monitor = startMimoDesktopMonitor({ filename, canDisplayReply: () => true, onState: e => events.push(e) });
  assert.equal(events.at(-1).display_content, "临时进度");
  settle("first");
  t.mock.timers.tick(250);
  assert.equal(events.length, 1);
  message("answer", "first", "stop");
  text("answer", "PRIVATE", { synthetic: true });
  text("answer", "PRIVATE", { ignored: true });
  text("answer", "正在处理完毕。password=PRIVATE /Users/PRIVATE/file");
  t.mock.timers.tick(250);
  assert.equal(events.at(-1).state, "done");
  assert.match(events.at(-1).display_content, /^正在处理完毕。password=\[已隐藏\] \[本地路径\]$/);
  begin("second");
  t.mock.timers.tick(1000);
  assert.equal(events.at(-1).display_content, "正在思考");
  message("step2", "second", "tool-calls");
  text("step2", "PRIVATE_PROGRESS");
  settle("second");
  t.mock.timers.tick(250);
  t.mock.timers.tick(2250);
  assert.equal(events.at(-1).state, "done");
  assert.equal(events.at(-1).display_content, undefined);
  begin("third");
  settle("third", "assistant_error");
  message("step3", "third", "stop");
  text("step3", "PRIVATE_ERROR");
  t.mock.timers.tick(1000);
  t.mock.timers.tick(250);
  assert.equal(events.at(-1).state, "error");
  assert.doesNotMatch(JSON.stringify(events), /PRIVATE/);
  assert.equal(events.filter(event => event.state === "done").length, 2);
});
