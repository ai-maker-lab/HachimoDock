"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");
const { syncWorkBuddyHooks, EVENTS } = require("../hooks/workbuddy-install");
const { workbuddyPaths } = require("../hooks/workbuddy-paths");
const { stateForHook } = require("../hooks/workbuddy-pet-manager-hook");
const { displayText, readCurrentReply, readSessionTitle } = require("../hooks/workbuddy-display");
const { createAgentSessionBus, WorkBuddyAdapter } = require("../packages/agent-session-bus/src");
const { LocalStatePublisher, publishClawdState, workBuddyInWindowsSession, reconcileWorkBuddyDesktopExit } = require("../packages/clawd-backend-service/src/headless-mqtt");
const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");

test("WorkBuddy lifecycle reaches the device with bounded current-turn prose only", () => {
  for (const event of EVENTS) {
    const payload = stateForHook({ hook_event_name: event, session_id: "s", prompt: "PRIVATE_SENTINEL" });
    let received;
    publishClawdState({ publisher: { publishSource(value) { received = value; } } }, payload);
    assert.equal(received.source, "workbuddy");
    assert.equal(received.sessionId, "s");
    assert.ok(received.display.title);
    assert.ok(received.display.content);
    assert.equal(received.display.status, received.state);
    if (event === "UserPromptSubmit") assert.equal(received.display.content, "PRIVATE_SENTINEL");
    else assert.doesNotMatch(JSON.stringify(received), /PRIVATE_SENTINEL/);
  }
});

test("WorkBuddy emits the thinking bubble before the state and does not replay stale progress", () => {
  const calls = [];
  const config = { metricsTracker: new SessionMetricsTracker(), publisher: {
    publishSource: () => calls.push("state"),
    publishSpeech: (agent, value) => calls.push([agent, value.status, value.displayContent]),
  } };
  const hook = event => publishClawdState(config,
    stateForHook({ hook_event_name: event, session_id: "test", generation_id: "one" }));
  hook("UserPromptSubmit");
  hook("Stop");
  hook("PostToolUse");
  publishClawdState(config, { agent_id: "workbuddy", state: "working", event: "PreToolUse" });
  assert.deepEqual(calls, [
    ["workbuddy", "working", "正在思考"], "state",
    ["workbuddy", "done", "已完成"], "state", "state", "state",
  ]);
});

test("WorkBuddy tool retries count errors without ending the turn or overwriting a real failure", () => {
  const published = [], speech = [];
  const metricsTracker = new SessionMetricsTracker();
  const config = { metricsTracker, publisher: {
    publishSource: value => published.push(value),
    publishSpeech: (_, value) => speech.push(value),
  } };
  const hook = (event, override = {}) => publishClawdState(config, { ...stateForHook({
    hook_event_name: event, session_id: "retry", generation_id: "one", prompt: "整理文档",
  }), ...override });
  hook("UserPromptSubmit");
  hook("PreToolUse");
  hook("PostToolUseFailure", { state: "error" }); // older installed hook
  assert.equal(published.at(-1).metrics.toolErrors, 1);
  assert.equal(published.at(-1).taskCorrelation.turnActive, true);
  hook("PermissionRequest");
  hook("PreToolUse");
  hook("PostToolUse");
  hook("Stop");
  assert.deepEqual(published.map(v => v.state),
    ["working", "working", "working", "waiting_user", "working", "working", "done"]);
  assert.equal(published.at(-1).metrics.toolErrors, 1);
  assert.equal(speech[2].displayContent, "整理文档");
  assert.equal(speech.at(-1).status, "done");
  hook("UserPromptSubmit");
  hook("StopFailure");
  hook("PostToolUseFailure");
  assert.equal(speech.at(-1).event, "StopFailure");
  assert.equal(metricsTracker.sessionStatuses("workbuddy")[0].state, "error");
});

test("WorkBuddy reopens only on a fresh start or submission and ignores a late idle during work", () => {
  for (const close of ["SessionEnd", "DesktopExited"]) {
    const states = [];
    const metricsTracker = new SessionMetricsTracker();
    const config = { metricsTracker, publisher: { publishSource: value => states.push(value) } };
    const hook = (event, generation = "prior") => publishClawdState(config, stateForHook({
      hook_event_name: event, session_id: "restored", generation_id: generation, prompt: generation,
    }));
    hook("UserPromptSubmit");
    if (close === "SessionEnd") hook(close);
    else reconcileWorkBuddyDesktopExit(config, false, Date.now() + 1);
    for (const late of ["PostToolUseFailure", "Stop", "PermissionRequest", "PreToolUse"]) hook(late);
    assert.deepEqual(states.map(v => v.state), ["working", "sleeping"]);
    hook("UserPromptSubmit", "current");
    hook("SessionStart");
    hook("PreToolUse", "current");
    hook("PermissionRequest", "current");
    hook("SessionStart");
    assert.deepEqual(states.slice(2).map(v => v.state), ["working", "working", "waiting_user"]);
    assert.equal(states[3].display.content, "current");
    assert.notEqual(states[3].taskCorrelation.userHash, states[0].taskCorrelation.userHash);
    const [status] = metricsTracker.sessionStatuses("workbuddy");
    assert.equal(status.state, "waiting_user");
    assert.equal(status.sessionClosed, false);
    hook("Stop", "current");
    assert.equal(metricsTracker.sessionEvents("workbuddy", { cursor: 0 }).events.at(-1).state, "done");
  }
});

test("WorkBuddy login broadcasts leave historical sessions alone and approval prompts still reach the device", () => {
  for (const session_id of [undefined, "old-1", "old-2", "old-3", "old-4"]) {
    const event = { hook_event_name: "Notification", session_id, notification_type: "auth_success",
      generation_id: "replay-" + session_id, message: "已登录" };
    assert.equal(stateForHook(event), null);
  }
  const prompt = stateForHook({ hook_event_name: "Notification", session_id: "live",
    notification_type: "permission_prompt", message: "允许继续吗？" });
  assert.equal(prompt.state, "waiting_user");
  assert.equal(prompt.display_content, "允许继续吗？");
});

function fixture(t) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "pet-workbuddy-test-"));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const options = { home, env: {}, platform: "linux" };
  return { home, options, ...workbuddyPaths(options) };
}
test("WorkBuddy config remains isolated from CodeBuddy and Windows paths are discovered", () => {
  assert.equal(workbuddyPaths({ home: "/fixture", env: { CODEBUDDY_CONFIG_DIR: "/other" } }).root, path.join("/fixture", ".workbuddy"));
  assert.equal(workbuddyPaths({ home: "/fixture", env: { WORKBUDDY_CONFIG_DIR: "/custom" } }).root, "/custom");
  const env = { WORKBUDDY_INSTALL_DIR: "/custom", LOCALAPPDATA: "/local", ProgramFiles: "/programs" };
  const win = workbuddyPaths({ home: "/fixture", platform: "win32", env });
  assert.deepEqual(win.apps, [
    path.join("/custom", "WorkBuddy.exe"),
    path.join("/custom", "WorkBuddy-app.exe"),
    path.join("/local", "Programs", "WorkBuddy", "WorkBuddy.exe"),
    path.join("/local", "Programs", "WorkBuddy", "WorkBuddy-app.exe"),
    path.join("/programs", "WorkBuddy", "WorkBuddy.exe"),
    path.join("/programs", "WorkBuddy", "WorkBuddy-app.exe"),
  ]);
  assert.deepEqual(workbuddyPaths({ home: "/fixture", platform: "linux", env }).apps, [path.join("/custom", "WorkBuddy")]);
});
test("macOS WorkBuddy discovery covers each bundle in both Applications folders and custom installs", () => {
  const home = "/fixture";
  const defaults = [
    path.join("/Applications", "WorkBuddy.app"), path.join(home, "Applications", "WorkBuddy.app"),
    path.join("/Applications", "WorkBuddy-app.app"), path.join(home, "Applications", "WorkBuddy-app.app"),
  ];
  assert.deepEqual(workbuddyPaths({ home, platform: "darwin", env: {} }).apps, defaults);
  const env = { WORKBUDDY_INSTALL_DIR: "/custom folder" };
  assert.deepEqual(workbuddyPaths({ home, platform: "darwin", env }).apps, [
    path.join("/custom folder", "WorkBuddy"), path.join("/custom folder", "WorkBuddy-app"),
    path.join("/custom folder", "WorkBuddy.app"), path.join("/custom folder", "WorkBuddy-app.app"),
    ...defaults,
  ]);
});
test("WorkBuddy-app installed without a profile is available on Windows", async t => {
  const { home } = fixture(t);
  const adapter = new WorkBuddyAdapter({ home, platform: "win32", env: { WORKBUDDY_INSTALL_DIR: home } });
  fs.writeFileSync(path.join(home, "WorkBuddy-app-helper.exe"), "");
  assert.equal((await adapter.isAvailable()).ready, false);
  fs.writeFileSync(path.join(home, "WorkBuddy-app.exe"), "");
  assert.equal((await adapter.isAvailable()).ready, true);
});
test("WorkBuddy hooks preserve user config, back up, update paths and are idempotent", t => {
  const f = fixture(t); fs.mkdirSync(f.root);
  const original = JSON.stringify({ unrelated: { custom: true }, hooks: { Stop: [{ hooks: [{ type: "command", command: "user-hook" }] }] } });
  fs.writeFileSync(f.settings, original);
  assert.equal(syncWorkBuddyHooks(f.options).updated, true);
  assert.equal(fs.readFileSync(`${f.settings}.pet-manager-backup`, "utf8"), original);
  const installed = fs.readFileSync(f.settings, "utf8");
  const config = JSON.parse(installed);
  assert.equal(config.unrelated.custom, true);
  assert.equal(config.hooks.Stop[0].hooks[0].command, "user-hook");
  for (const event of EVENTS) assert.ok(config.hooks[event].some(e => e.hooks.some(h => h.command.includes("workbuddy-pet-manager-hook.js"))));
  assert.equal(syncWorkBuddyHooks(f.options).updated, false);
  assert.equal(fs.readFileSync(f.settings, "utf8"), installed);
  syncWorkBuddyHooks({ ...f.options, nodeBin: "/new path/node" });
  const updated = JSON.parse(fs.readFileSync(f.settings, "utf8"));
  assert.equal(updated.hooks.Stop.length, 2);
  assert.match(updated.hooks.Stop[1].hooks[0].command, /new path\/node/);
  assert.equal(fs.readFileSync(`${f.settings}.pet-manager-backup`, "utf8"), original);
});
test("missing, invalid and explicitly disabled WorkBuddy config is not overwritten", t => {
  const f = fixture(t);
  assert.equal(syncWorkBuddyHooks(f.options).skipped, true);
  assert.equal(fs.existsSync(f.root), false);
  fs.mkdirSync(f.root);
  for (const bad of ["{", "[]", '{"hooks":{"Stop":{}}}']) {
    fs.writeFileSync(f.settings, bad);
    assert.throws(() => syncWorkBuddyHooks(f.options));
    assert.equal(fs.readFileSync(f.settings, "utf8"), bad);
  }
  const disabled = '{"disableAllHooks":true}';
  fs.writeFileSync(f.settings, disabled);
  assert.equal(syncWorkBuddyHooks(f.options).skipped, true);
  assert.equal(fs.readFileSync(f.settings, "utf8"), disabled);
});
test("WorkBuddy UTF-8 BOM settings install safely and keep the exact first backup", t => {
  const f = fixture(t); fs.mkdirSync(f.root);
  const original = '\ufeff' + JSON.stringify({ custom: { keep: true }, hooks: {
    PreToolUse: [{ hooks: [{ type: "command", command: "user-hook", timeout: 7 }] }],
  } });
  fs.writeFileSync(f.settings, original);
  assert.equal(syncWorkBuddyHooks({ ...f.options, platform: "win32" }).updated, true);
  assert.equal(fs.readFileSync(`${f.settings}.pet-manager-backup`, "utf8"), original);
  const updated = fs.readFileSync(f.settings, "utf8");
  assert.notEqual(updated.charCodeAt(0), 0xfeff);
  const config = JSON.parse(updated);
  assert.equal(config.custom.keep, true);
  assert.equal(config.hooks.PreToolUse[0].hooks[0].command, "user-hook");
  assert.equal(config.hooks.PreToolUse[0].hooks[0].timeout, 7);
  assert.equal(syncWorkBuddyHooks({ ...f.options, platform: "win32" }).updated, false);
});
test("BOM does not override disabled hooks or make malformed settings writable", t => {
  const f = fixture(t); fs.mkdirSync(f.root);
  const disabled = '\ufeff{"disableAllHooks":true}';
  fs.writeFileSync(f.settings, disabled);
  assert.equal(syncWorkBuddyHooks(f.options).skipped, true);
  assert.equal(fs.readFileSync(f.settings, "utf8"), disabled);
  assert.equal(fs.existsSync(`${f.settings}.pet-manager-backup`), false);
  for (const bad of ['\ufeff{', '\ufeff[]', '\ufeff{"hooks":{"Stop":{}}}']) {
    fs.writeFileSync(f.settings, bad);
    assert.throws(() => syncWorkBuddyHooks(f.options));
    assert.equal(fs.readFileSync(f.settings, "utf8"), bad);
  }
});
test("Windows WorkBuddy discovery and installer follow USERPROFILE rather than a shell HOME", t => {
  const f = fixture(t);
  const profile = path.join(f.home, "windows-profile"), shellHome = path.join(f.home, "shell-home");
  for (const home of [profile, shellHome]) fs.mkdirSync(path.join(home, ".workbuddy"), { recursive: true });
  const options = { platform: "win32", env: { USERPROFILE: profile, HOME: shellHome } };
  assert.equal(workbuddyPaths(options).root, path.join(profile, ".workbuddy"));
  assert.equal(workbuddyPaths({ ...options, env: { ...options.env, WORKBUDDY_CONFIG_DIR: "/override" } }).root, "/override");
  assert.equal(workbuddyPaths({ ...options, platform: "darwin" }).root, path.join(shellHome, ".workbuddy"));
  assert.equal(syncWorkBuddyHooks(options).updated, true);
  assert.ok(fs.existsSync(path.join(profile, ".workbuddy", "settings.json")));
  assert.equal(fs.existsSync(path.join(shellHome, ".workbuddy", "settings.json")), false);
});
test("WorkBuddy lifecycle rejects raw secrets, paths and permission decisions", () => {
  for (const [event, state] of Object.entries({ UserPromptSubmit: "working", PreToolUse: "working", PermissionRequest: "waiting_user", Stop: "done", StopFailure: "error" })) {
    const result = stateForHook({ hook_event_name: event, session_id: "session-a", prompt: "用户的问题", api_key: "secret", transcript_path: "/private", tool_input: { command: "secret" } });
    assert.equal(result.state, state); assert.equal(result.agent_id, "workbuddy");
    assert.doesNotMatch(JSON.stringify(result), /secret|private|decision|permissionDecision/);
  }
  assert.equal(stateForHook({ hook_event_name: "SubagentStop", session_id: "a" }), null);
  assert.equal(stateForHook({ hook_event_name: "Stop" }), null);
  assert.equal(stateForHook({ hook_event_name: "__proto__", session_id: "a" }), null);
  const result = spawnSync(process.execPath, [path.join(__dirname, "../hooks/workbuddy-pet-manager-hook.js")], { input: "invalid json", encoding: "utf8", timeout: 2000 });
  assert.equal(result.status, 0); assert.equal(result.stdout.trim(), "{}");
});

test("WorkBuddy completed answer reaches the exact-session device display", () => {
  const payload = stateForHook({ hook_event_name: "Stop", session_id: "session-a",
    last_assistant_message: "北京今天晴，出门记得带水。", tool_input: { api_key: "DO_NOT_FORWARD" } });
  let received;
  publishClawdState({ publisher: { publishSource(value) { received = value; } } }, payload);
  assert.equal(received.sessionId, "session-a");
  assert.equal(received.display.content, "北京今天晴，出门记得带水。");
  assert.equal(received.state, "done");
  assert.doesNotMatch(JSON.stringify(received), /DO_NOT_FORWARD/);
});

test("WorkBuddy display strips reasoning, code, known credentials and local paths", () => {
  const text = displayText('<think>HIDDEN_THOUGHT</think>回复🙂 ```KEY_CODE``` sk-abcdefghijklmnop {"api_key":"HIDDEN_KEY"} Bearer HIDDEN_TOKEN /Users/example/private.txt');
  assert.match(text, /回复🙂/);
  assert.doesNotMatch(text, /HIDDEN_|KEY_CODE|abcdefghijklmnop|\/Users/);
  assert.equal(Array.from(displayText("🙂".repeat(1000))).length, 320);
});

test("WorkBuddy transcript fallback is session, turn, path and role scoped", t => {
  const f = fixture(t); const dir = path.join(f.root, "projects", "example");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session-a.jsonl");
  const user = { type: "message", role: "user", sessionId: "session-a", content: [{ type: "input_text", text: "QUESTION" }] };
  const answer = { type: "message", role: "assistant", status: "completed", sessionId: "session-a",
    providerData: { conversationRequestId: "turn-a" }, content: [{ type: "output_text", text: "这就是本轮回答。" }, { type: "thinking", text: "HIDDEN" }] };
  const payload = { hook_event_name: "Stop", session_id: "session-a", generation_id: "turn-a", transcript_path: file };
  fs.writeFileSync(file, [user, answer].map(JSON.stringify).join("\n") + "\n");
  assert.equal(readCurrentReply(payload, f.options), "这就是本轮回答。");
  assert.equal(stateForHook(payload, f.options).display_content, "这就是本轮回答。");
  assert.equal(readCurrentReply({ ...payload, generation_id: "turn-b" }, f.options), "");
  assert.equal(readCurrentReply({ ...payload, session_id: "other" }, f.options), "");
  fs.appendFileSync(file, JSON.stringify(user) + "\n");
  assert.equal(readCurrentReply(payload, f.options), "");
  const outside = path.join(f.home, "session-a.jsonl");
  fs.writeFileSync(outside, JSON.stringify(answer));
  assert.equal(readCurrentReply({ ...payload, transcript_path: outside }, f.options), "");
  fs.unlinkSync(file); fs.symlinkSync(outside, file);
  assert.equal(readCurrentReply(payload, f.options), "");
});

test("WorkBuddy transcript tail is bounded and ignores malformed/tool records", t => {
  const f = fixture(t); const dir = path.join(f.root, "projects"); fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session-a.jsonl");
  fs.writeFileSync(file, "x".repeat(300000) + "\n" + JSON.stringify({ type: "function_call_result", sessionId: "session-a", output: "PRIVATE_TOOL_RESULT" }) + "\n");
  const payload = { session_id: "session-a", transcript_path: file };
  assert.equal(readCurrentReply(payload, f.options), "");
  fs.appendFileSync(file, JSON.stringify({ type: "message", role: "assistant", status: "completed", sessionId: "session-a", content: [{ type: "output_text", text: "新回复" }] }) + "\n");
  assert.equal(readCurrentReply(payload, f.options), "新回复");
});

test("WorkBuddy AI title uses the newest current-session record from bounded transcript windows", t => {
  const f = fixture(t);
  const dir = path.join(f.root, "projects", "example");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session-a.jsonl");
  const payload = { hook_event_name: "PreToolUse", session_id: "session-a", transcript_path: file };
  const row = (aiTitle, sessionId = "session-a") => JSON.stringify({ type: "ai-title", aiTitle, sessionId }) + "\n";
  const padding = "x".repeat(70 * 1024) + "\n";
  fs.writeFileSync(file, row("合成会话标题") + padding + row("窗口之外") + padding + row("另一个会话", "session-b"));
  assert.equal(readSessionTitle(payload, f.options), "合成会话标题");
  const state = stateForHook(payload, f.options);
  assert.equal(state.session_title, "合成会话标题");
  assert.equal(state.session_title_explicit, true);
  assert.equal(Object.hasOwn(state, "transcript_path"), false);

  const renamed = row("合成重命名");
  fs.appendFileSync(file, renamed + "x".repeat(64 * 1024 - Buffer.byteLength(renamed) - 1) + "\n");
  assert.equal(readSessionTitle(payload, f.options), "合成重命名"); // Exactly at the tail boundary.
  assert.equal(readSessionTitle({ ...payload, session_title: "合成显式名" }, f.options), "合成显式名");
  assert.equal(readSessionTitle({ ...payload, session_title: "默认名", session_title_explicit: false }, f.options), "合成重命名");
});

test("WorkBuddy titles require the current session and redact private title fragments", t => {
  const f = fixture(t);
  const dir = path.join(f.root, "projects");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session-a.jsonl");
  const payload = { hook_event_name: "PreToolUse", session_id: "session-a", transcript_path: file };
  const row = (type, aiTitle, sessionId = "session-a") => JSON.stringify({ type, aiTitle, sessionId });
  fs.writeFileSync(file, [row("ai-title", "外部标题", "session-b"), row("message", "正文不能用作标题")].join("\n"));
  assert.equal(stateForHook(payload, f.options).session_title, "WorkBuddy 会话");
  assert.equal(stateForHook(payload, f.options).session_title_explicit, false);
  fs.writeFileSync(file, row("ai-title", "绑定标题"));
  assert.equal(readSessionTitle({ ...payload, session_id: "session-b" }, f.options), "");
  assert.equal(readSessionTitle({ session_title: "未绑定" }, f.options), "");

  const otherDir = path.join(f.home, "other");
  fs.mkdirSync(otherDir);
  const outside = path.join(otherDir, "session-a.jsonl");
  fs.writeFileSync(outside, row("ai-title", "目录外标题"));
  assert.equal(readSessionTitle({ ...payload, transcript_path: outside }, f.options), "");
  fs.unlinkSync(file);
  fs.symlinkSync(outside, file);
  assert.equal(readSessionTitle(payload, f.options), "");
  fs.unlinkSync(file);
  fs.mkdirSync(file);
  assert.equal(readSessionTitle(payload, f.options), "");

  const session_title = '合成标题\u202e <think>HIDDEN_THOUGHT</think> password="HIDDEN FIRST SECOND" Bearer HIDDEN_TOKEN /Users/example/private.txt';
  const safe = stateForHook({ ...payload, session_title }, f.options);
  assert.equal(safe.session_title_explicit, true);
  assert.equal(safe.session_title, "合成标题 password=[已隐藏] Bearer [已隐藏] [本地路径]");
  assert.equal(Array.from(readSessionTitle({ ...payload, session_title: "测".repeat(128) }, f.options)).length, 120);
});

test("WorkBuddy explicit title reaches the shared USB and LAN session card payload for its own session", async t => {
  const f = fixture(t);
  const dir = path.join(f.root, "projects");
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, "session-a.jsonl");
  fs.writeFileSync(file, JSON.stringify({ type: "ai-title", sessionId: "session-a", aiTitle: "合成会话甲" }));
  const metricsTracker = new SessionMetricsTracker();
  const localStateDir = path.join(f.home, "bridge-state");
  const publisher = new LocalStatePublisher({ localStateDir });
  publisher._localSpeechDir = fs.mkdtempSync(path.join(f.home, "speech-"));
  const publish = fields => publishClawdState({ publisher, metricsTracker },
    stateForHook({ hook_event_name: "PreToolUse", ...fields }, f.options));
  publish({ session_id: "session-b" });
  publish({ session_id: "session-a", transcript_path: file });
  const snapshot = JSON.parse(fs.readFileSync(path.join(localStateDir, "workbuddy.json"), "utf8"));
  assert.equal(snapshot.sessionId, "session-a");
  assert.equal(snapshot.sessionTitle, "合成会话甲");
  assert.equal(snapshot.sessionTitleExplicit, true);
  assert.equal(snapshot.display.title, "合成会话甲");
  assert.doesNotMatch(JSON.stringify(snapshot), /session-a\.jsonl|aiTitle/);

  // The next title-less hook must not replace the existing exact-session card title.
  publish({ session_id: "session-a" });
  const titleless = JSON.parse(fs.readFileSync(path.join(localStateDir, "workbuddy.json"), "utf8"));
  assert.equal(titleless.display.title, "合成会话甲");
  const latest = () => JSON.parse(fs.readFileSync(path.join(localStateDir, "workbuddy.json"), "utf8"));
  publish({ session_id: "session-a", hook_event_name: "UserPromptSubmit", generation_id: "one", prompt: "测试音频连接" });
  publish({ session_id: "session-b" });
  assert.notEqual(latest().display.content, "测试音频连接");
  publish({ session_id: "session-a", hook_event_name: "PostToolUse", generation_id: "one" });
  assert.equal(latest().display.content, "测试音频连接");
  publish({ session_id: "session-a", generation_id: "two" });
  assert.notEqual(latest().display.content, "测试音频连接");
  publish({ session_id: "session-a", hook_event_name: "UserPromptSubmit", prompt: "第二个任务" });
  publish({ session_id: "session-a" });
  assert.equal(latest().display.content, "第二个任务");
  publish({ session_id: "session-a", hook_event_name: "Stop", last_assistant_message: "已验证" });
  assert.equal(latest().display.content, "已验证");
  const bus = createAgentSessionBus({
    port: 0, adapters: [new WorkBuddyAdapter(f.options)], log: () => {},
    sessionStatusProvider: agentId => metricsTracker.sessionStatuses(agentId),
  });
  const port = await bus.start();
  try {
    const { sessions } = await (await fetch(`http://127.0.0.1:${port}/agent/sessions?agentId=workbuddy`,
      { headers: bus.authorizationHeaders("read") })).json();
    const { p4SessionDisplayTitle, buildP4DeviceSessionTransportPayload } = await import("../../../src/lib/p4-session-service.js");
    const payload = buildP4DeviceSessionTransportPayload(sessions.map(session => ({
      id: session.id, title: p4SessionDisplayTitle(session), state: session.state,
    })));
    assert.equal(payload.find(session => session.id === "session-a").title, "合成会话甲");
    assert.equal(payload.find(session => session.id === "session-b").title, "WorkBuddy");
  } finally { await bus.stop(); }
});

test("WorkBuddy raw state display uses only a sanitized explicit current-session title", () => {
  const payload = { agent_id: "workbuddy", session_id: "session-a", event: "PreToolUse", state: "working" };
  const rawTitle = fields => {
    let state, speech;
    publishClawdState({ publisher: {
      publishSource(value) { state = value; },
      publishSpeech(_, value) { speech = value; },
    } }, {
      ...payload, session_title: "合成标题 <think>HIDDEN_THOUGHT</think> password=\"HIDDEN FIRST SECOND\"", ...fields,
    });
    if (state.sessionId) {
      assert.equal(speech.sessionTitle, state.display.title);
      assert.doesNotMatch(JSON.stringify(speech), /HIDDEN/);
    }
    return state.display.title;
  };
  assert.equal(rawTitle({ session_title_explicit: true }), "合成标题 password=[已隐藏]");
  assert.equal(rawTitle({ session_title_explicit: false }), "WorkBuddy");
  assert.equal(rawTitle({}), "WorkBuddy");
  assert.equal(rawTitle({ session_title_explicit: true, session_id: "" }), "WorkBuddy");
  assert.equal(rawTitle({ session_title_explicit: true, session_title: "<think>HIDDEN</think>" }), "WorkBuddy");
});

test("WorkBuddy hook sessions enter the bus without reading private databases or injecting text", async t => {
  const f = fixture(t); fs.mkdirSync(f.root);
  const adapter = new WorkBuddyAdapter(f.options);
  assert.equal((await adapter.isAvailable()).ready, true);
  const bus = createAgentSessionBus({ port: 0, adapters: [adapter], log: () => {}, sessionStatusProvider: id => id === "workbuddy" ? [
    { id: "workbuddy:session-a", state: "working", updatedAt: 20 },
    { id: "workbuddy:session-b", state: "done", updatedAt: 10 },
  ] : [] });
  const port = await bus.start();
  try {
    const data = await (await fetch(`http://127.0.0.1:${port}/agent/sessions?agentId=workbuddy`, { headers: bus.authorizationHeaders("read") })).json();
    assert.deepEqual(data.sessions.map(s => s.id), ["session-a", "session-b"]);
    assert.equal(data.sessions[0].state, "working");
    assert.equal(data.sessions[0].name, "WorkBuddy 会话");
    const events = []; for await (const event of adapter.inject({ text: "hello" })) events.push(event);
    assert.equal(events[0].code, "AGENT_INPUT_UNSUPPORTED");
    await assert.rejects(() => adapter.openNew(), /WorkBuddy/);
  } finally { await bus.stop(); }
});

test("returning from Codex restores the live WorkBuddy card including updates while away", async t => {
  const f = fixture(t);
  fs.mkdirSync(f.root);
  const metrics = new SessionMetricsTracker();
  const bus = createAgentSessionBus({
    port: 0, adapters: [new WorkBuddyAdapter(f.options)], log: () => {},
    sessionStatusProvider: id => metrics.sessionStatuses(id),
  });
  const port = await bus.start();
  t.after(() => bus.stop());
  const read = async route => {
    const response = await fetch(`http://127.0.0.1:${port}/agent/${route}`, { headers: bus.authorizationHeaders("read") });
    assert.equal(response.status, 200);
    return response.json();
  };
  const { ensureFollowQueueRuntime, updateFollowQueue } = await import("../../../src/lib/follow-queue.js");
  const publisher = new LocalStatePublisher({ localStateDir: path.join(f.home, "states") });
  publisher._localSpeechDir = fs.mkdtempSync(path.join(f.home, "speech-"));
  const publish = (event, prompt) => publishClawdState({ publisher, metricsTracker: metrics }, stateForHook({
    session_id: "round-trip", session_title: "行程讨论", hook_event_name: event, prompt,
  }, f.options));
  let queue = { activeAgentId: "workbuddy", enabledAgents: new Set(["codex", "workbuddy"]) };
  const select = async id => {
    queue = updateFollowQueue(queue, "select", id);
    await ensureFollowQueueRuntime(() => read("status"), () => assert.fail("restarted live bridge"));
    assert.equal(queue.activeAgentId, id);
  };
  publish("UserPromptSubmit", "先看周末行程");
  const cards = async () => (await read("sessions?agentId=workbuddy")).sessions;
  const [before] = await cards();
  assert.equal(before.displayContent, "先看周末行程");
  await select("codex");
  publish("UserPromptSubmit", "更新周末行程");
  await select("workbuddy");
  const [after] = await cards();
  assert.equal(after.id, before.id);
  const { p4SessionDisplayTitle } = await import("../../../src/lib/p4-session-service.js");
  assert.equal(p4SessionDisplayTitle(after), "行程讨论");
  assert.equal(after.displayContent, "更新周末行程");
  assert.equal(after.state, "working");
  await select("codex");
  publish("Stop");
  await select("workbuddy");
  assert.equal((await cards())[0].state, "done");
});

test("Windows WorkBuddy exit checks keep either exact image in the bridge login session", () => {
  const row = (name, pid, session = 1) => `"${name}","${pid}","Console","${session}","128 K"`;
  const own = row("node.exe", 123);
  const check = (...images) => workBuddyInWindowsSession([own, ...images].join("\r\n"), 123);
  const metricsTracker = new SessionMetricsTracker();
  const published = [];
  const config = { metricsTracker, publisher: { publishSource: value => published.push(value) } };
  publishClawdState(config, stateForHook({ hook_event_name: "UserPromptSubmit", session_id: "fixture-app" }));
  const checkedAt = metricsTracker.sessionStatuses("workbuddy")[0].updatedAt + 1;
  for (const name of ["WorkBuddy.exe", "WorkBuddy-app.exe", "WORKBUDDY.EXE", "workbuddy-APP.Exe"]) {
    const running = check(row(name, 456));
    assert.equal(running, true, name);
    reconcileWorkBuddyDesktopExit(config, running, checkedAt);
    assert.equal(check(row(name, 456, 2)), false, name);
  }
  assert.equal(check(row("WorkBuddy.exe", 456), row("WorkBuddy-app.exe", 457)), true);
  assert.equal(check(row("WorkBuddy.exe", 456, 2), row("WorkBuddy-app.exe", 457)), true);
  for (const name of ["WorkBuddy-app-helper.exe", "NotWorkBuddy.exe", "WorkBuddy-app.exe.bak", "WorkBuddy-app"]) {
    assert.equal(check(row(name, 456)), false, name);
  }
  const unknown = workBuddyInWindowsSession(row("WorkBuddy-app.exe", 456), 123);
  assert.equal(unknown, null);
  reconcileWorkBuddyDesktopExit(config, unknown, checkedAt);
  assert.deepEqual(published.map(entry => entry.state), ["working"]);
  assert.equal(metricsTracker.sessionStatuses("workbuddy")[0].sessionClosed, false);
});

test("WorkBuddy exit closes the device session and late progress cannot republish it", () => {
  const metricsTracker = new SessionMetricsTracker();
  const published = [];
  const speech = [];
  const config = { metricsTracker, publisher: {
    publishSource: value => published.push(value),
    publishSpeech: (_, value) => speech.push(value.event),
  } };
  const hook = (event, session = "fixture-a") => publishClawdState(config, stateForHook({
    hook_event_name: event,
    session_id: session,
  }));

  hook("UserPromptSubmit");
  hook("SessionEnd");
  hook("PostToolUse");
  assert.deepEqual(published.map(row => row.state), ["working", "sleeping"]);
  assert.equal(published.at(-1).taskCorrelation, undefined);
  assert.deepEqual(speech, ["UserPromptSubmit"]);
  let statuses = metricsTracker.sessionStatuses("workbuddy");
  assert.equal(statuses[0].sessionClosed, true);
  assert.equal(statuses[0].displayContent, undefined);
  const { events } = metricsTracker.sessionEvents("workbuddy", { cursor: 0 });
  assert.equal(events.at(-1).session.sessionClosed, true);

  hook("SessionStart");
  hook("UserPromptSubmit");
  hook("UserPromptSubmit", "fixture-b");
  statuses = metricsTracker.sessionStatuses("workbuddy");
  const checkedAt = statuses[0].updatedAt + 1;
  let fixtureIndex = 0;
  const processList = [
    '"node.exe","123","Console","1","128 K"',
    '"WorkBuddy.exe","456","Console","2","128 K"',
  ].join("\r\n");
  assert.equal(workBuddyInWindowsSession(processList, 100), null);
  assert.equal(workBuddyInWindowsSession(processList, 123), false);
  assert.equal(workBuddyInWindowsSession(processList.replace('"Console","2"', '"Console","1"'), 123), true);
  for (const status of statuses) {
    if (fixtureIndex++ === 0) continue;
    metricsTracker.apply({
      source: "workbuddy", sessionId: status.id, state: "working", event: "PreToolUse",
    }, checkedAt);
  }
  reconcileWorkBuddyDesktopExit(config, null, checkedAt);
  assert.ok(metricsTracker.sessionStatuses("workbuddy").every(row => !row.sessionClosed));
  reconcileWorkBuddyDesktopExit(config, workBuddyInWindowsSession(processList, 123), checkedAt);
  const byId = Object.fromEntries(metricsTracker.sessionStatuses("workbuddy").map(row => [row.id, row]));
  assert.equal(byId["fixture-a"].sessionClosed, true);
  assert.equal(byId["fixture-b"].sessionClosed, false);
  assert.equal(published.at(-1).event, "DesktopExited");
  hook("PostToolUse");
  assert.equal(published.at(-1).event, "DesktopExited");
  assert.equal(published.at(-1).taskCorrelation, undefined);
  assert.deepEqual(speech, ["UserPromptSubmit", "UserPromptSubmit", "UserPromptSubmit"]);
  hook("SessionStart");
  hook("UserPromptSubmit");
  assert.equal(speech.length, 4);
  assert.equal(published.at(-1).state, "working");
  assert.equal(metricsTracker.sessionStatuses("workbuddy").find(row => row.id === "fixture-a").sessionClosed, false);
});
