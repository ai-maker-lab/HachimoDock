"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const agentsDir = path.join(__dirname, "..", "agents");
const jxaSource = fs.readFileSync(path.join(agentsDir, "qianwen-work-macos.jxa"), "utf8");
const ps1Source = fs.readFileSync(path.join(agentsDir, "qianwen-work-windows.ps1"), "utf8");
const monitorSource = fs.readFileSync(path.join(agentsDir, "qianwen-work-monitor.js"), "utf8");
const {
  createQianwenWorkStateTracker,
  normalizeQianwenWorkSnapshot,
  startQianwenWorkMonitor,
} = require(path.join(agentsDir, "qianwen-work-monitor.js"));
const { DesktopComposerAdapter } = require("../packages/agent-session-bus/src/adapters/desktop-composer");
const { publishClawdState } = require("../packages/clawd-backend-service/src/headless-mqtt");

test("qianwen-work-macos.jxa targets QwenWorkCN and enables AXEnhancedUserInterface", () => {
  assert.match(jxaSource, /cn\.qwenwork\.desktop\.mac/);
  assert.match(jxaSource, /AXUIElementSetAttributeValue/);
  assert.match(jxaSource, /AXManualAccessibility'\),\s*\$\(true\)/);
  assert.match(jxaSource, /AXEnhancedUserInterface'\),\s*\$\(true\)/);
  assert.doesNotMatch(jxaSource, /AXUIElementSetAttributeValue\([^;]*kCFBooleanTrue/);
  assert.match(jxaSource, /AXMainWindow/);
  assert.match(jxaSource, /AXWindows/);
  assert.match(jxaSource, /delay\(0\.15\)/);
  assert.match(jxaSource, /group\/composer/);
  assert.match(jxaSource, /停止生成/);
  assert.match(jxaSource, /发送消息/);
});

test("qianwen-work-windows.ps1 targets QwenWorkCN and inspects composer and approval controls", () => {
  assert.match(ps1Source, /Get-Process -Name QwenWorkCN, QwenWork/);
  assert.match(ps1Source, /ControlViewWalker/);
  assert.match(ps1Source, /group\/composer/);
  assert.match(ps1Source, /停止生成/);
  assert.match(ps1Source, /发送消息/);
  assert.match(ps1Source, /waiting_user/);
});

test("qianwen-work-monitor keeps empty-poll backoff bounded and skips disabled/unsupported platforms", () => {
  assert.match(monitorSource, /interval \* 3/);
  assert.doesNotMatch(monitorSource, /interval \* 8/);
  const disabled = startQianwenWorkMonitor({ enabled: false, onState() {} });
  assert.equal(typeof disabled.stop, "function");
  disabled.stop();
  const linux = startQianwenWorkMonitor({ enabled: true, platform: "linux", onState() {} });
  assert.equal(typeof linux.stop, "function");
  linux.stop();
});

test("normalizeQianwenWorkSnapshot validates sessionId, state, and bounded text", () => {
  assert.equal(normalizeQianwenWorkSnapshot(null), null);
  assert.equal(normalizeQianwenWorkSnapshot({ sessionId: "../bad", state: "working" }), null);
  assert.equal(normalizeQianwenWorkSnapshot({ sessionId: "qw_1234abcd", state: "bogus" }), null);

  const normalized = normalizeQianwenWorkSnapshot({
    sessionId: "qw_1234abcd",
    sessionTitle: `  ${"标题".repeat(80)}  `,
    state: "speaking",
    content: `  ${"回复".repeat(200)}  `,
  });
  assert.equal(normalized.sessionId, "qw_1234abcd");
  assert.equal(normalized.sessionTitle.length, 120);
  assert.equal(normalized.state, "speaking");
  assert.equal(normalized.content.length, 240);
});

test("createQianwenWorkStateTracker follows lifecycle transitions and guards multi-turn stale text", () => {
  const tracker = createQianwenWorkStateTracker();

  // Empty new-task home screen emits nothing before a turn runs.
  assert.equal(tracker.consume({ sessionId: "qianwen-work-active", state: "idle", content: "" }), null);

  const working = tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "working",
    content: "正在思考",
  });
  assert.deepEqual(working, {
    agent_id: "qianwen-work",
    session_id: "qw_01020304",
    session_title: "周报汇总",
    state: "working",
    event: "UserPromptSubmit",
    display_content: "正在思考",
    completed_work: false,
  });

  // Duplicate poll is deduplicated.
  assert.equal(tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "working",
    content: "正在思考",
  }), null);

  const waiting = tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "waiting_user",
    content: "需要你的确认",
  });
  assert.equal(waiting.state, "waiting_user");
  assert.equal(waiting.event, "PermissionRequest");
  assert.equal(waiting.completed_work, false);

  const speaking = tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "speaking",
    content: "第一轮回复内容",
  });
  assert.equal(speaking.state, "speaking");
  assert.equal(speaking.event, "AssistantOutput");
  assert.equal(speaking.display_content, "第一轮回复内容");

  const done = tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "done",
    content: "第一轮回复内容",
  });
  assert.equal(done.state, "done");
  assert.equal(done.event, "Stop");
  assert.equal(done.completed_work, true);

  // Turn 2 starts while Turn 1's completed assistant text is still on screen:
  // must stay working instead of re-emitting Turn 1's reply as fresh speaking.
  const turn2Start = tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "speaking",
    content: "第一轮回复内容",
  });
  assert.equal(turn2Start.state, "working");
  assert.equal(turn2Start.event, "UserPromptSubmit");
  assert.equal(turn2Start.display_content, "");

  // Fallback completion when a running session returns to idle send state.
  const turn2FallbackDone = tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "idle",
    content: "",
  });
  assert.equal(turn2FallbackDone.state, "done");
  assert.equal(turn2FallbackDone.event, "Stop");
  assert.equal(turn2FallbackDone.completed_work, true);

  // Subsequent idle poll stays silent.
  assert.equal(tracker.consume({
    sessionId: "qw_01020304",
    sessionTitle: "周报汇总",
    state: "idle",
    content: "",
  }), null);
});

test("qianwen-work integrates with DesktopComposerAdapter and publishClawdState", async () => {
  const adapter = new DesktopComposerAdapter({ agentId: "qianwen-work" });
  assert.equal(adapter.agentId, "qianwen-work");
  assert.equal(adapter.supportsDirectInject, false);
  const avail = await adapter.isAvailable();
  assert.equal(typeof avail.ready, "boolean");

  for (const [state, event, expectedContent] of [
    ["working", "UserPromptSubmit", "正在处理"],
    ["speaking", "AssistantOutput", "正在回复"],
    ["waiting_user", "PermissionRequest", "等待确认"],
    ["done", "Stop", "已完成"],
  ]) {
    let published;
    publishClawdState({ publisher: { publishSource(payload) { published = payload; } }, channel: "qianwen-work" }, {
      agent_id: "qianwen-work",
      session_id: "qw_fixture",
      state,
      event,
      display_content: "",
      completed_work: state === "done",
    });
    assert.equal(published.source, "qianwen-work");
    assert.equal(published.channel, "qianwen-work");
    assert.equal(published.sessionId, "qw_fixture");
    assert.equal(published.state, state);
    assert.equal(published.display.title, "千问办公");
    assert.equal(published.display.content, expectedContent);
  }
});

test("qianwen-work-monitor reads qwenwork.db turns across working, speaking, tool, done, and skips subagent sessions", (t) => {
  let DatabaseSync;
  try {
    ({ DatabaseSync } = require("node:sqlite"));
  } catch {
    t.skip("node:sqlite unavailable");
    return;
  }
  const os = require("node:os");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "qianwen-db-"));
  const dbPath = path.join(dir, "qwenwork.db");
  let db, monitor;
  t.after(() => {
    monitor?.stop();
    db?.close();
    fs.rmSync(dir, { recursive: true, force: true });
  });
  db = new DatabaseSync(dbPath);
  db.exec(`
    CREATE TABLE session (
      id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT, title TEXT,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, time_archived INTEGER
    );
    CREATE TABLE message (
      id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
    );
    CREATE TABLE part (
      id TEXT PRIMARY KEY, message_id TEXT NOT NULL, session_id TEXT NOT NULL,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
    );
  `);

  const baseNow = 1_800_000_000_000;
  // Insert a top-level session + a child subagent session (must be ignored).
  db.prepare("INSERT INTO session VALUES (?, ?, ?, ?, ?, ?, NULL)").run(
    "ses_main_1", null, "/tmp/ws", "New session - 2026-12-08T07:38:24Z", baseNow - 5000, baseNow - 1000
  );
  db.prepare("INSERT INTO session VALUES (?, ?, ?, ?, ?, ?, NULL)").run(
    "ses_sub_1", "ses_main_1", "/tmp/ws", "Subagent", baseNow - 4000, baseNow - 500
  );
  db.prepare("INSERT INTO message VALUES (?, ?, ?, ?, ?)").run(
    "msg_u1", "ses_main_1", baseNow - 3000, baseNow - 3000,
    JSON.stringify({ role: "user", time: { created: baseNow - 3000 } })
  );
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_u1", "msg_u1", "ses_main_1", baseNow - 3000, baseNow - 3000,
    JSON.stringify({ type: "text", text: "<system-reminder>\n<user-input-ref value=\"abc\" />\n</system-reminder>\n\n今天天气如何" })
  );
  db.prepare("INSERT INTO message VALUES (?, ?, ?, ?, ?)").run(
    "msg_sub_u1", "ses_sub_1", baseNow - 2000, baseNow - 2000,
    JSON.stringify({ role: "user", time: { created: baseNow - 2000 } })
  );

  const events = [];
  monitor = startQianwenWorkMonitor({
    enabled: true,
    platform: "win32",
    dbPaths: [dbPath],
    now: () => baseNow,
    dbActivePollMs: 60000,
    dbIdlePollMs: 60000,
    enableUiFallback: false,
    onState: (payload) => events.push(payload),
  });

  assert.equal(events.length, 1);
  assert.equal(events[0].session_id, "ses_main_1");
  assert.equal(events[0].session_title, "今天天气如何");
  assert.equal(events[0].state, "working");
  assert.equal(events[0].display_content, "今天天气如何");

  // Assistant starts streaming text.
  db.prepare("INSERT INTO message VALUES (?, ?, ?, ?, ?)").run(
    "msg_a1", "ses_main_1", baseNow - 2000, baseNow - 1500,
    JSON.stringify({ role: "assistant", parentID: "msg_u1", time: { created: baseNow - 2000 } })
  );
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_a1_text", "msg_a1", "ses_main_1", baseNow - 1500, baseNow - 1500,
    JSON.stringify({ type: "text", text: "杭州今天多云，气温 19°C。" })
  );
  db.prepare("UPDATE session SET time_updated = ? WHERE id = ?").run(baseNow - 1000, "ses_main_1");
  monitor.pollNow();

  assert.equal(events.length, 2);
  assert.equal(events[1].state, "speaking");
  assert.equal(events[1].display_content, "杭州今天多云，气温 19°C。");

  // Assistant completes the turn.
  db.prepare("UPDATE message SET time_updated = ?, data = ? WHERE id = ?").run(
    baseNow,
    JSON.stringify({ role: "assistant", parentID: "msg_u1", time: { created: baseNow - 2000, completed: baseNow }, finish: "stop" }),
    "msg_a1"
  );
  db.prepare("UPDATE session SET time_updated = ? WHERE id = ?").run(baseNow, "ses_main_1");
  monitor.pollNow();

  assert.equal(events.length, 3);
  assert.equal(events[2].state, "done");
  assert.equal(events[2].event, "Stop");
  assert.equal(events[2].completed_work, true);
  assert.equal(events[2].display_content, "杭州今天多云，气温 19°C。");
});

test("qianwen-work-monitor keeps pending normal tools in working state and only emits waiting_user for approval/ask tools", (t) => {
  let DatabaseSync;
  try {
    ({ DatabaseSync } = require("node:sqlite"));
  } catch {
    t.skip("node:sqlite unavailable");
    return;
  }
  const os = require("node:os");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "qianwen-tool-pending-"));
  const dbPath = path.join(dir, "qwenwork.db");
  let db, monitor;
  t.after(() => {
    monitor?.stop();
    db?.close();
    fs.rmSync(dir, { recursive: true, force: true });
  });
  db = new DatabaseSync(dbPath);
  db.exec(`
    CREATE TABLE session (
      id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT, title TEXT,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, time_archived INTEGER
    );
    CREATE TABLE message (
      id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
    );
    CREATE TABLE part (
      id TEXT PRIMARY KEY, message_id TEXT NOT NULL, session_id TEXT NOT NULL,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
    );
  `);

  const baseNow = 1_800_000_000_000;
  db.prepare("INSERT INTO session VALUES (?, NULL, ?, ?, ?, ?, NULL)").run(
    "ses_tool_1", "/tmp/ws", "杭州天气", baseNow - 4000, baseNow - 2000
  );
  db.prepare("INSERT INTO message VALUES (?, ?, ?, ?, ?)").run(
    "msg_a_tool", "ses_tool_1", baseNow - 2000, baseNow - 2000,
    JSON.stringify({ role: "assistant", time: { created: baseNow - 2000 } })
  );
  // OpenCode/Flash-CLI inserts every normal tool in `pending` before `running`.
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_search", "msg_a_tool", "ses_tool_1", baseNow - 2000, baseNow - 2000,
    JSON.stringify({ type: "tool", tool: "qw-builtin_qwenwork_web_search", state: { status: "pending", input: {} } })
  );

  const events = [];
  monitor = startQianwenWorkMonitor({
    enabled: true,
    platform: "win32",
    dbPaths: [dbPath],
    now: () => baseNow,
    dbActivePollMs: 60000,
    dbIdlePollMs: 60000,
    enableUiFallback: false,
    onState: (payload) => events.push(payload),
  });

  assert.equal(events.length, 1);
  assert.equal(events[0].state, "working");
  assert.equal(events[0].event, "PreToolUse");
  assert.equal(events[0].tool_name, "qw-builtin_qwenwork_web_search");

  // Explicit approval / interactive ask tool DOES transition to waiting_user.
  db.prepare("UPDATE part SET time_updated = ?, data = ? WHERE id = ?").run(
    baseNow - 1000,
    JSON.stringify({ type: "tool", tool: "ask_user_question", state: { status: "pending", input: { question: "需要确认城市？" } } }),
    "prt_search"
  );
  db.prepare("UPDATE session SET time_updated = ? WHERE id = ?").run(baseNow - 1000, "ses_tool_1");
  monitor.pollNow();

  assert.equal(events.length, 2);
  assert.equal(events[1].state, "waiting_user");
  assert.equal(events[1].event, "PermissionRequest");
  assert.equal(events[1].display_content, "需要确认城市？");
});

test("publishClawdState emits speech before state for qianwen-work so reply text lands with the completion chime", () => {
  const order = [];
  let speechPayload = null;
  publishClawdState(
    {
      publisher: {
        publishSpeech(source, payload) {
          order.push(["speech", source]);
          speechPayload = payload;
        },
        publishSource(payload) {
          order.push(["state", payload.source]);
        },
      },
      channel: "qianwen-work",
    },
    {
      agent_id: "qianwen-work",
      session_id: "ses_weather_1",
      session_title: "杭州天气",
      state: "done",
      event: "Stop",
      display_content: "明天杭州阴天有小雨，0°C ~ 6°C。",
      completed_work: true,
    }
  );
  assert.deepEqual(order, [
    ["speech", "qianwen-work"],
    ["state", "qianwen-work"],
  ]);
  assert.equal(speechPayload.sessionId, "ses_weather_1");
  assert.equal(speechPayload.status, "done");
  assert.equal(speechPayload.displayTitle, "杭州天气");
  assert.equal(speechPayload.displayContent, "明天杭州阴天有小雨，0°C ~ 6°C。");
});

test("qianwen-work-monitor strips host_context wrappers and scans past context-only first user parts for title", (t) => {
  let DatabaseSync;
  try {
    ({ DatabaseSync } = require("node:sqlite"));
  } catch {
    t.skip("node:sqlite unavailable");
    return;
  }
  const os = require("node:os");
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "qianwen-hostctx-"));
  const dbPath = path.join(dir, "qwenwork.db");
  let db, monitor;
  t.after(() => {
    monitor?.stop();
    db?.close();
    fs.rmSync(dir, { recursive: true, force: true });
  });
  db = new DatabaseSync(dbPath);
  db.exec(`
    CREATE TABLE session (
      id TEXT PRIMARY KEY, parent_id TEXT, directory TEXT, title TEXT,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, time_archived INTEGER
    );
    CREATE TABLE message (
      id TEXT PRIMARY KEY, session_id TEXT NOT NULL,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
    );
    CREATE TABLE part (
      id TEXT PRIMARY KEY, message_id TEXT NOT NULL, session_id TEXT NOT NULL,
      time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL, data TEXT NOT NULL
    );
  `);

  const baseNow = 1_800_000_000_000;
  // Session 1: inline <host_context> before actual prompt in first part.
  db.prepare("INSERT INTO session VALUES (?, ?, ?, ?, ?, ?, NULL)").run(
    "ses_host_inline", null, "/tmp/ws", "New session - 2026-12-09T12:00:00Z", baseNow - 4000, baseNow - 2000
  );
  db.prepare("INSERT INTO message VALUES (?, ?, ?, ?, ?)").run(
    "msg_hi1", "ses_host_inline", baseNow - 3000, baseNow - 3000,
    JSON.stringify({ role: "user", time: { created: baseNow - 3000 } })
  );
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_hi1", "msg_hi1", "ses_host_inline", baseNow - 3000, baseNow - 3000,
    JSON.stringify({
      type: "text",
      text: "<host_context><workspace_context>ws</workspace_context><system-reminder>rem</system-reminder></host_context>\n\nhello，你好啊",
    })
  );

  // Session 2: part 1 is pure <host_context>, part 2 is synthetic, part 3 is actual user text.
  db.prepare("INSERT INTO session VALUES (?, ?, ?, ?, ?, ?, NULL)").run(
    "ses_host_multi", null, "/tmp/ws", "New session - 2026-12-09T12:01:00Z", baseNow - 3500, baseNow - 1000
  );
  db.prepare("INSERT INTO message VALUES (?, ?, ?, ?, ?)").run(
    "msg_hm1", "ses_host_multi", baseNow - 2500, baseNow - 2500,
    JSON.stringify({ role: "user", time: { created: baseNow - 2500 } })
  );
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_hm1", "msg_hm1", "ses_host_multi", baseNow - 2500, baseNow - 2500,
    JSON.stringify({ type: "text", text: "<pages-host-context>only metadata</pages-host-context>" })
  );
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_hm2", "msg_hm1", "ses_host_multi", baseNow - 2499, baseNow - 2499,
    JSON.stringify({ type: "text", synthetic: true, text: "synthetic prompt" })
  );
  db.prepare("INSERT INTO part VALUES (?, ?, ?, ?, ?, ?)").run(
    "prt_hm3", "msg_hm1", "ses_host_multi", baseNow - 2498, baseNow - 2498,
    JSON.stringify({ type: "text", text: "帮我整理周报" })
  );

  const events = [];
  monitor = startQianwenWorkMonitor({
    enabled: true,
    platform: "win32",
    dbPaths: [dbPath],
    now: () => baseNow,
    dbActivePollMs: 60000,
    dbIdlePollMs: 60000,
    enableUiFallback: false,
    onState: (payload) => events.push(payload),
  });

  const byId = new Map(events.map((e) => [e.session_id, e]));
  assert.equal(byId.get("ses_host_inline")?.session_title, "hello，你好啊");
  assert.equal(byId.get("ses_host_inline")?.display_content, "hello，你好啊");
  assert.equal(byId.get("ses_host_multi")?.session_title, "帮我整理周报");
  assert.equal(byId.get("ses_host_multi")?.display_content, "帮我整理周报");
});
