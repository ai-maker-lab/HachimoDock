"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { DatabaseSync } = require("node:sqlite");
const { EventEmitter } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { startMiniMaxMonitor, readArtifact } = require("../agents/minimax-monitor");
const { miniMaxDataDir, miniMaxLocations } = require("../agents/minimax-paths");
const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");
const { publishClawdState } = require("../packages/clawd-backend-service/src/headless-mqtt");

test("MiniMax resolves only the selected data root on macOS and Windows", () => {
  assert.equal(miniMaxDataDir({ HOME: "/test" }, "darwin"), "/test/.minimax");
  assert.equal(miniMaxDataDir({ HOME: "/test", MINIMAX_PROFILE: "work" }, "darwin"), "/test/.minimax-work");
  assert.equal(miniMaxDataDir({ MINIMAX_DATA_DIR: "/one", MAVIS_DATA_DIR: "/two" }, "darwin"), "/one");
  assert.equal(miniMaxDataDir({ MAVIS_DATA_DIR: "/two" }, "darwin"), "/two");
  assert.equal(miniMaxDataDir({ MINIMAX_PROFILE: "../other" }, "darwin"), null);
  assert.equal(miniMaxDataDir({ USERPROFILE: "D:\\test", HOME: "/else" }, "win32"), "D:\\test\\.minimax");
  for (const root of ["relative", "D:relative", "\\runtime"]) {
    assert.equal(miniMaxDataDir({ MINIMAX_DATA_DIR: root }, "win32"), null);
  }
  assert.deepEqual(miniMaxLocations({ MAVIS_DATA_DIR: "D:\\runtime" }, "win32"), [
    "D:\\runtime\\v2\\sessions", "D:\\runtime\\v2\\sqlite\\runtime-state.sqlite",
  ]);
  assert.ok(miniMaxLocations({ HOME: "/test" }, "darwin").includes("/test/.minimax/v2/sqlite/runtime-state.sqlite"));
});

const folder = id => "2026/12/20/01-02-03-004-session_" + Buffer.from(id).toString("base64url");
const artifact = (turn, role, data = {}) => JSON.stringify({
  message_id: "message-" + turn + "-" + role, turn_id: turn,
  message: { timestamp: Date.now(), role, ...data }, turn_config: { system_prompt: "PRIVATE_SYSTEM" },
}) + "\n";
const user = turn => artifact(turn, "user", { source: "api", content: "PRIVATE_USER" });
const reply = (turn, text) => artifact(turn, "assistant", { stopReason: "stop", content: [
  { type: "thinking", thinking: "PRIVATE_THINK" },
  { type: "text", text: "PRIVATE_HIDDEN", hidden: true },
  { type: "text", text },
] });

function fixture(t, withDatabase) {
  t.mock.timers.enable({ apis: ["Date", "setTimeout", "setInterval"], now: 1800000000000 });
  const dataDir = fs.mkdtempSync(path.join(os.tmpdir(), "minimax-test-"));
  const sessions = path.join(dataDir, "v2", "sessions");
  const dir = path.join(dataDir, "v2", "sqlite");
  fs.mkdirSync(dir, { recursive: true });
  fs.mkdirSync(sessions, { recursive: true });
  function write(id, body) {
    const rel = folder(id) + "/messages.jsonl";
    fs.mkdirSync(path.join(sessions, folder(id)), { recursive: true });
    fs.writeFileSync(path.join(sessions, rel), body);
    return rel;
  }
  let watcher, monitor, db;
  const events = [], speech = [], states = [];
  const metrics = new SessionMetricsTracker();
  const config = { channel: "minimax-local", metricsTracker: metrics,
    publisher: { publishSource: payload => states.push(payload), publishSpeech: (source, payload) => speech.push(payload) } };
  function start(options = {}) {
    monitor = startMiniMaxMonitor({ dataDir, enabled: true, ...options, onState(payload) {
      events.push([payload.state, payload.display_content]);
      publishClawdState(config, payload);
    }, onUnavailable() { throw new Error("unexpected monitor failure"); },
    watch(target, options, onChange) {
      assert.equal(target, withDatabase ? path.join(dir, "runtime-state.sqlite-wal") : sessions);
      assert.equal(options.recursive, !withDatabase);
      watcher = new EventEmitter();
      watcher.on("change", onChange);
      watcher.close = () => { watcher.closed = true; };
      return watcher;
    } });
  }
  t.after(() => {
    monitor?.stop();
    db?.close();
    fs.rmSync(dataDir, { recursive: true, force: true });
  });
  if (withDatabase) {
    db = new DatabaseSync(path.join(dir, "runtime-state.sqlite"));
    db.exec(`
      PRAGMA journal_mode=WAL;
      CREATE TABLE local_runtime_sessions(session_id TEXT PRIMARY KEY,title TEXT,archived INTEGER,
        visibility TEXT, session_kind TEXT,parent_session_id TEXT,created_at_ms INTEGER,
        updated_at_ms INTEGER,history_relative_dir TEXT);
      CREATE TABLE local_runtime_turn_ingress(turn_id TEXT PRIMARY KEY,session_id TEXT,source TEXT,
        accepted_at_ms INTEGER, completed_at_ms INTEGER, status TEXT);
      CREATE TABLE local_runtime_message_rows(id INTEGER PRIMARY KEY,session_id TEXT,turn_id TEXT,
        role TEXT, source TEXT, data_json TEXT);
    `);
  }
  function begin(id, turn, { parent = null, source = "api", visibility = "visible", status = "accepted", time = Date.now() } = {}) {
    db.prepare("INSERT OR REPLACE INTO local_runtime_sessions VALUES (?, '任务', 0, ?, 'conversation', ?, ?, ?, ?)")
      .run(id, visibility, parent, time, time, folder(id));
    db.prepare("INSERT INTO local_runtime_turn_ingress VALUES (?,?, 'turn',?,?,?)")
      .run(turn, id, time, status === "accepted" ? null : time, status);
    db.prepare("INSERT INTO local_runtime_message_rows VALUES (NULL,?,?,'user',?,'PRIVATE_INPUT')")
      .run(id, turn, source);
  }
  return { start, db, events, speech, metrics, states, begin, write, sessions,
    tick(ms = 110) { t.mock.timers.tick(ms); },
    changed(relative = "runtime-state.sqlite-wal") { watcher.emit("change", "change", relative); },
    stop() { monitor.stop(); assert.ok(watcher.closed); } };
}

function desktop(f) {
  const windows = [];
  let followed = true;
  f.start({ canDisplayReply: () => followed, openStream(keys, receive) {
    const child = new EventEmitter();
    child.kill = () => { child.killed = true; child.emit("close"); };
    child.write = (text, key = keys[0]) => { receive({ key, text }); f.tick(120); };
    windows.push(child);
    return child;
  } });
  return { windows, unfollow() { followed = false; f.changed(); f.tick(); } };
}

test("MiniMax pauses the window reader for a blocking question and discards the old preview", t => {
  const f = fixture(t, true);
  f.db.exec("CREATE TABLE questionnaire_requests(session_id TEXT, status TEXT, created_at INTEGER, response_mode TEXT)");
  f.begin("s", "active");
  const { windows } = desktop(f);
  const previous = windows[0];
  previous.write("正在回复的内容");
  assert.deepEqual(f.events.at(-1), ["speaking", "正在回复的内容"]);
  f.db.prepare("INSERT INTO questionnaire_requests VALUES ('s','pending',?,'sync')").run(Date.now());
  f.changed(); f.tick();
  assert.ok(previous.killed);
  previous.write("PRIVATE_LATE");
  assert.deepEqual(f.events.at(-1), ["waiting_user", "等待确认"]);
  f.db.exec("UPDATE questionnaire_requests SET status='answered'");
  f.changed(); f.tick();
  assert.deepEqual(f.events.at(-1), ["working", "正在思考"]);
  windows[1].write("确认后的新回复");
  assert.deepEqual(f.events.at(-1), ["speaking", "确认后的新回复"]);
  assert.doesNotMatch(JSON.stringify(f.events), /PRIVATE_LATE/);
});

test("MiniMax shows a live paragraph over a tool receipt, keeps the latest text and ignores late frames", t => {
  const f = fixture(t, true);
  f.begin("s", "active");
  f.write("s", user("active") + artifact("active", "toolResult", { content: "PRIVATE_RESULT" }));
  const { windows } = desktop(f);
  assert.deepEqual(f.events, [["working", "正在处理工具结果"]]);
  const win = windows[0];
  win.write("PRIVATE_OTHER_CHAT", "other");
  win.write("第一段<think>PRIVATE_REASON</think>");
  win.write("第一段");
  assert.equal(f.events.length, 2);
  assert.deepEqual(f.events.at(-1), ["speaking", "第一段"]);
  const long = "新".repeat(120) + "🪐最新一段";
  win.write(long);
  assert.equal(Array.from(f.speech.at(-1).displayContent).length, 110);
  assert.ok(f.speech.at(-1).displayContent.endsWith("🪐最新一段"));
  f.write("s", artifact("active", "assistant", { stopReason: "toolUse",
    content: [{ type: "text", text: "PRIVATE_INTERNAL" }] }));
  f.changed(); f.tick();
  assert.equal(f.events.at(-1)[0], "speaking");
  f.db.prepare("UPDATE local_runtime_turn_ingress SET status='completed',completed_at_ms=?").run(Date.now());
  f.write("s", reply("active", "最终答复"));
  f.changed(); f.tick();
  assert.ok(win.killed);
  win.write("PRIVATE_LATE");
  assert.deepEqual(f.events.at(-1), ["done", "最终答复"]);
  f.begin("s", "next");
  f.tick(600); // lost WAL notification on Windows
  win.write("PRIVATE_OLD");
  assert.deepEqual(f.events.at(-1), ["working", "正在思考"]);
  windows[1].write("下一轮");
  assert.deepEqual(f.events.at(-1), ["speaking", "下一轮"]);
  assert.doesNotMatch(JSON.stringify([f.events, f.speech]), /PRIVATE_/);
});

test("MiniMax bounds preview to unique followed sessions, recent tools keep a long turn alive", t => {
  const f = fixture(t, true);
  f.begin("s", "task", { time: Date.now() - 360000 });
  f.write("s", artifact("task", "toolResult"));
  f.begin("t", "duplicate", { status: "completed", time: Date.now() - 100 });
  const d = desktop(f);
  assert.deepEqual(f.events, [["working", "正在处理工具结果"]]);
  assert.equal(d.windows.length, 0);
  f.db.exec("UPDATE local_runtime_sessions SET title='另一个' WHERE session_id='t'");
  f.changed(); f.tick();
  d.windows[0].write("长任务更新");
  assert.deepEqual(f.events.at(-1), ["speaking", "长任务更新"]);
  d.unfollow();
  assert.ok(d.windows[0].killed);
  d.windows[0].write("PRIVATE_LATE");
  assert.doesNotMatch(JSON.stringify(f.events), /PRIVATE_/);
});

test("Windows MiniMax reads only the public paragraph between process and tool controls", { skip: process.platform !== "win32" }, () => {
  // Extract the production parser alone. No windows, controls or user data.
  const script = path.join(__dirname, "../agents/minimax-chat-windows.ps1");
  const result = require("node:child_process").spawnSync("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", `
    $ErrorActionPreference = 'Stop'
    Add-Type -AssemblyName UIAutomationTypes
    Add-Type -AssemblyName UIAutomationClient
    $tokens=$null; $errors=$null
    $ast=[Management.Automation.Language.Parser]::ParseFile($env:MM_FIXTURE_SCRIPT, [ref]$tokens, [ref]$errors)
    if ($errors.Count) { throw 'Parse failure' }
    $fn=$ast.EndBlock.Statements | Where-Object Name -eq 'Get-ReplyProse'
    . ([scriptblock]::Create($fn.Extent.Text))
    function Item($type, $class, $value) {
      @{ Cached=@{ ControlType=[Windows.Automation.ControlType]::$type; ClassName=$class; Name=$value } }
    }
    $nodes = @(
      Item Text '' 'status'
      Item Group 'grid grid-cols-1' 'PRIVATE_TOOL_STEP'
      Item Text '' 'abc'
      Item Text '' 'def'
      Item Button 'inline-flex min-w-0 items-center' 'PRIVATE_TOOL'
      Item Text '' 'PRIVATE_STATUS'
    )
    if ((Get-ReplyProse $nodes) -cne 'abcdef') { throw 'Invalid live paragraph' }
    $nodes[4] = Item Group 'grid' 'PRIVATE_ACTIVITY'
    if ((Get-ReplyProse $nodes) -cne 'abcdef') { throw 'Lost last pre-tool paragraph' }
    if (Get-ReplyProse @((Item Text '' 'Ran 1 '), (Item Text '' 'thinking...'))) {
      throw 'Mistook adjacent status labels for a paragraph'
    }
    if (Get-ReplyProse @((Item Text '' 'status'), (Item Group 'grid' 'PRIVATE'), (Item Text '' 'busy'))) {
      throw 'Leaked a status or group'
    }
    if (Get-ReplyProse @((Item Document '' 'PRIVATE'), (Item Button 'group/turn-process' 'PRIVATE'))) {
      throw 'Leaked a code document or a process title'
    }
  `], { windowsHide: true, encoding: "utf8", timeout: 10000, env: { ...process.env, MM_FIXTURE_SCRIPT: script } });
  assert.equal(result.status, 0, result.stderr);
});

test("MiniMax observes primary turns only, bounds display to current visible text and never replays history", t => {
  const f = fixture(t, true);
  f.begin("other", "old", { status: "completed", time: Date.now() - 1000 });
  f.begin("private", "hidden", { visibility: "hidden" });
  f.begin("delegate", "sub", { parent: "main" });
  f.begin("worker", "background", { source: "background-task" });
  f.begin("auto", "reserved");
  f.begin("a".repeat(128), "too-long");
  f.begin("main", "current");
  f.write("main", reply("old", "PRIVATE_OLD"));
  f.start();
  assert.deepEqual(f.events, [["working", "正在思考"]]);
  f.write("main", user("current") + artifact("current", "assistant", { stopReason: "toolUse",
    content: [{ type: "toolCall", arguments: "PRIVATE_TOOL" }, { type: "text", text: "PRIVATE_STEP" }] }));
  f.changed(); f.changed(); f.tick();
  assert.deepEqual(f.events.at(-1), ["working", "正在使用工具"]);
  const text = "最终结果 <think>PRIVATE_REASONING</think> Bearer PRIVATE_TOKEN";
  f.write("main", user("current") + reply("current", text));
  f.changed(); f.tick();
  assert.deepEqual(f.events.at(-1), ["speaking", "最终结果 Bearer [已隐藏]"]);
  f.db.prepare("UPDATE local_runtime_turn_ingress SET status='completed',completed_at_ms=? WHERE turn_id='current'").run(Date.now());
  f.changed(); f.tick();
  f.changed(); f.tick(21000);
  assert.equal(f.events.length, 4);
  assert.deepEqual(f.events.at(-1), ["done", "最终结果 Bearer [已隐藏]"]);
  assert.deepEqual(f.metrics.sessionStatuses("minimax").map(row => row.id), ["main"]);
  assert.equal(f.speech.at(-1).displayContent, "最终结果 Bearer [已隐藏]");
  assert.doesNotMatch(JSON.stringify([f.states, f.speech, f.metrics.sessionEventLog]), /PRIVATE_|messages\.jsonl/);
  f.begin("main", "next");
  f.changed(); f.tick();
  assert.deepEqual(f.events.at(-1), ["working", "正在思考"]);
  assert.equal(f.metrics.sessionStatuses("minimax")[0].state, "working");
  f.stop();
  f.changed(); f.tick(30000);
  assert.equal(f.events.length, 5);
});

test("MiniMax follows the first live SQLite turn without a sessions directory or prior history", t => {
  const f = fixture(t, true);
  fs.rmdirSync(f.sessions);
  f.start();
  assert.deepEqual(f.events, []);
  f.begin("main", "first");
  f.db.exec("UPDATE local_runtime_sessions SET history_relative_dir=NULL");
  // The very first WAL commit can race registration and deliver no callback.
  f.tick();
  assert.deepEqual(f.events, [["working", "正在思考"]]);
  const insert = f.db.prepare("INSERT INTO local_runtime_message_rows VALUES(NULL,'main','first','assistant','api',?)");
  const add = data => { insert.run(JSON.stringify(data)); f.changed(); f.tick(); };
  add({ msg_content: "PRIVATE_DRAFT", thinking_content: "PRIVATE_THINK" });
  add({ msg_content: "PRIVATE_HIDDEN", hidden: true, finish_reason: "stop" });
  assert.equal(f.events.length, 1);
  add({ msg_content: "PRIVATE_STEP", tool_calls: [{ tool_call_args: "PRIVATE_ARGS" }] });
  assert.deepEqual(f.events.at(-1), ["working", "正在使用工具"]);
  add({ msg_content_source: "send_to_user", msg_content: "已处理。", thinking_content: "PRIVATE_THINK" });
  assert.deepEqual(f.events.at(-1), ["speaking", "已处理。"]);
  f.db.prepare("UPDATE local_runtime_turn_ingress SET status='completed',completed_at_ms=?").run(Date.now());
  f.changed(); f.tick();
  f.changed(); f.tick(21000);
  assert.equal(f.events.length, 4);
  assert.deepEqual(f.events.at(-1), ["done", "已处理。"]);
  assert.equal(f.speech.at(-1).displayContent, "已处理。");
  assert.doesNotMatch(JSON.stringify([f.states, f.events, f.speech]), /PRIVATE_/);
  assert.equal(fs.existsSync(f.sessions), false);
});

test("MiniMax SQLite uses only the latest same-millisecond turn and hides its unfinished replacement", t => {
  const f = fixture(t, true);
  fs.rmdirSync(f.sessions);
  f.begin("main", "old", { status: "completed" });
  f.begin("main", "new");
  const insert = f.db.prepare("INSERT INTO local_runtime_message_rows VALUES(NULL,'main',?,'assistant','api',?)");
  insert.run("old", JSON.stringify({ msg_content: "PRIVATE_OLD" }));
  insert.run("new", JSON.stringify({ msg_content: "准备好了。", finish_reason: "stop" }));
  f.start();
  assert.deepEqual(f.events, [["speaking", "准备好了。"]]);
  insert.run("new", "{");
  f.db.prepare("UPDATE local_runtime_turn_ingress SET status='completed',completed_at_ms=? WHERE turn_id='new'").run(Date.now());
  f.changed(); f.tick(1700);
  assert.deepEqual(f.events.at(-1), ["done", "已完成"]);
  assert.doesNotMatch(JSON.stringify(f.states), /PRIVATE_/);
});

test("MiniMax projection waits for final content, ignores tool-only steps, handles abort and failure", t => {
  const f = fixture(t, true);
  f.begin("a", "complete", { status: "completed" });
  f.begin("b", "failed", { status: "failed" });
  f.begin("c", "cancel", { status: "aborted" });
  const add = f.db.prepare("INSERT INTO local_runtime_message_rows VALUES (NULL,'a',?,'assistant','api',?)");
  add.run("old", JSON.stringify({ msg_content: "PRIVATE_OTHER_TURN" }));
  add.run("complete", JSON.stringify({ msg_content: "PRIVATE_PREVIEW", tool_calls: [{ tool_name: "PRIVATE_TOOL" }] }));
  f.start();
  assert.deepEqual(f.events.map(s => s[0]).sort(), ["error", "idle"]);
  add.run("complete", JSON.stringify({ msg_content: "正在处理是状态词。", thinking_content: "PRIVATE_THINK" }));
  f.changed(); f.tick(400);
  assert.deepEqual(f.events.at(-1), ["done", "正在处理是状态词。"]);
  assert.doesNotMatch(JSON.stringify(f.states), /PRIVATE_/);
});

test("MiniMax file-only mode watches canonical user turns, ignores partial lines, unsupported sources and old answers", t => {
  const f = fixture(t, false);
  const old = f.write("old", user("before") + reply("before", "PRIVATE_OLD"));
  f.tick(1000);
  f.start();
  f.changed(old);
  f.changed(f.write("agent", artifact("auto", "user", { source: "agent" }) + reply("auto", "PRIVATE_CHILD")));
  f.changed(f.write("draft", artifact("u", "draft", { content: "PRIVATE_DRAFT" })));
  f.changed("../messages.jsonl");
  f.tick();
  assert.equal(f.events.length, 0);
  const rel = f.write("visible", user("a"));
  f.changed(rel.replaceAll("/", "\\")); f.tick();
  assert.deepEqual(f.events, [["working", "正在思考"]]);
  const contents = user("a") + reply("a", "蓝色一号");
  f.changed(f.write("visible", contents.slice(0, -1))); f.tick();
  assert.equal(f.events.length, 1);
  f.changed(f.write("visible", contents)); f.tick();
  f.changed(rel); f.tick();
  assert.deepEqual(f.events, [["working", "正在思考"], ["done", "蓝色一号"]]);
  assert.equal(readArtifact(f.sessions, rel, { session: "other", turn: "a" }), undefined);
  assert.equal(readArtifact(f.sessions, rel, { session: "visible", turn: "other" }), undefined);
  assert.equal(readArtifact(f.sessions, "../" + rel), undefined);
});

test("MiniMax ignores invalid implicit user markers and remains able to receive a late result", t => {
  const f = fixture(t, false);
  f.start();
  const record = range => artifact("user", "user", { canonicalTextRange: range, content: "PRIVATE_USER" });
  f.changed(f.write("ambiguous", record({}) + reply("user", "PRIVATE_UNKNOWN")));
  f.changed(f.write("main", record({ startOffset: 0, endOffset: 12 })));
  f.tick();
  assert.deepEqual(f.events, [["working", "正在思考"]]);
  f.tick(311000);
  assert.equal(f.events.at(-1)[0], "idle");
  f.changed(f.write("main", record({ startOffset: 0, endOffset: 12 }) + reply("user", "工具运行结束。")));
  f.tick();
  assert.deepEqual(f.events.at(-1), ["done", "工具运行结束。"]);
});

test("MiniMax observes current blocking questions only, never copies prompt data and resumes the same turn", t => {
  const f = fixture(t, true);
  f.db.exec(`CREATE TABLE questionnaire_requests(session_id TEXT, status TEXT, created_at INTEGER,
    response_mode TEXT, request_json TEXT, reply_payload TEXT)`);
  const ask = (id, mode, status = "pending", time = Date.now()) =>
    f.db.prepare("INSERT INTO questionnaire_requests VALUES (?,?,?,?,'PRIVATE_QUESTION','PRIVATE_REPLY')")
      .run(id, status, time, mode);
  for (const id of ["active", "past", "async", "answered", "dismissed", "next"]) f.begin(id, id);
  ask("active", "sync");
  ask("past", null, "pending", Date.now() - 1);
  ask("async", "async");
  ask("answered", "sync", "answered");
  ask("dismissed", null, "dismissed");
  ask("next", null);
  f.start();
  const current = id => f.metrics.sessionStatuses("minimax").find(s => s.id === id);
  assert.equal(current("active").state, "waiting_user");
  assert.equal(current("active").displayContent, "等待确认");
  for (const id of ["past", "async", "answered", "dismissed"]) assert.equal(current(id).state, "working");
  assert.equal(current("next").state, "waiting_user");
  f.db.exec("UPDATE questionnaire_requests SET status='answered' WHERE session_id='active'");
  f.begin("next", "newer");
  f.changed(); f.tick();
  assert.equal(current("active").state, "working");
  assert.equal(current("next").state, "working");
  ask("active", "sync");
  f.changed(); f.tick();
  assert.equal(current("active").state, "waiting_user");
  f.db.exec("UPDATE questionnaire_requests SET status='dismissed' WHERE session_id='active'");
  f.write("active", user("active") + reply("active", "已核对"));
  f.db.prepare("UPDATE local_runtime_turn_ingress SET status='completed',completed_at_ms=? WHERE turn_id='active'")
    .run(Date.now());
  f.changed(); f.tick();
  assert.equal(current("active").state, "done");
  assert.equal(current("active").displayContent, "已核对");
  assert.doesNotMatch(JSON.stringify([f.states, f.speech, f.metrics.sessionEventLog]), /PRIVATE_/);
});

test("MiniMax retains a second session through busy traffic and clears a settled legacy question on dismissal", t => {
  const f = fixture(t, true);
  f.db.exec("CREATE TABLE questionnaire_requests(session_id TEXT, status TEXT, created_at INTEGER)");
  f.begin("other", "old", { status: "completed" });
  f.db.prepare("INSERT INTO questionnaire_requests VALUES('other','pending',?)").run(Date.now());
  for (let i = 0; i < 40; i++) f.begin("busy", "tool-" + i);
  f.start();
  const current = id => f.metrics.sessionStatuses("minimax").find(s => s.id === id);
  assert.equal(current("busy").state, "working");
  assert.equal(current("other").state, "waiting_user");
  f.db.exec("UPDATE local_runtime_sessions SET title='后台任务' WHERE session_id='other'");
  f.changed(); f.tick();
  assert.equal(current("other").title, "后台任务");
  f.db.exec("UPDATE questionnaire_requests SET status='dismissed'");
  f.changed(); f.tick();
  assert.equal(current("other").state, "idle");
  f.begin("other", "new");
  f.changed(); f.tick();
  assert.equal(current("other").state, "working");
  assert.equal(current("busy").state, "working");
  assert.equal(f.metrics.sessionStatuses("minimax").length, 2);
});

test("MiniMax file-only wait requires an explicit flag and still admits a later answer", t => {
  const f = fixture(t, false);
  f.start();
  const tool = (details, extra = {}) => user("a") + artifact("a", "toolResult",
    { details, toolName: "ask_user", content: "PRIVATE_QUESTION", ...extra });
  for (const body of [tool({ waiting_for_user: false }), tool({}), tool({ waiting_for_user: true }, { hidden: true })]) {
    f.changed(f.write("main", body)); f.tick();
    assert.equal(f.events.at(-1)[0], "working");
  }
  f.changed(f.write("main", tool({ waiting_for_user: true }))); f.tick();
  assert.deepEqual(f.events.at(-1), ["waiting_user", "等待确认"]);
  f.changed(f.write("main", user("a") + reply("a", "完成。"))); f.tick();
  assert.deepEqual(f.events.at(-1), ["done", "完成。"]);
  assert.doesNotMatch(JSON.stringify([f.states, f.speech]), /PRIVATE_/);
});

test("MiniMax terminal projection never substitutes review cards, hidden rows or fabricated error text", t => {
  const f = fixture(t, true);
  const rows = [{ kind: "review_result" }, { hidden: true }, { synthetic: true },
    { msg_content_source: "system_error" }, { finish_reason: "tool_calls" }, { displayKind: "internal" }];
  for (const [i, extra] of rows.entries()) {
    const id = "session-" + i;
    f.begin(id, id, { status: "completed" });
    f.db.prepare("INSERT INTO local_runtime_message_rows VALUES(NULL,?,?,'assistant','api',?)")
      .run(id, id, JSON.stringify({ ...extra, msg_content: "PRIVATE_DETAIL" }));
  }
  f.start();
  f.tick(1700);
  assert.deepEqual(f.events, rows.map(() => ["done", "已完成"]));
});
