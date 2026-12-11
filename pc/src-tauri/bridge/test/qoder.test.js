"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { spawnSync } = require("node:child_process");

const { stateForHook } = require("../hooks/qoder-hook");
const {
  HOOK_MARKER_ARG,
  HOOK_NAME,
  QODER_HOOK_EVENTS,
  registerQoderHooks,
} = require("../hooks/qoder-install");
const { syncAllHooks } = require("../hooks/sync-all");
const { startQoderLogMonitor } = require("../agents/qoder-log-monitor");
const {
  LocalStatePublisher,
  publishClawdState,
  shouldPublishHookState,
} = require("../packages/clawd-backend-service/src/headless-mqtt");
const {
  createAgentSessionBus,
  createDefaultAdapters,
  DesktopComposerAdapter,
} = require("../packages/agent-session-bus/src");

function makeTempDir(prefix) {
  return fs.mkdtempSync(path.join(os.tmpdir(), prefix));
}

function writeSegment(root, projectKey, sessionId, fileName, records) {
  const dir = path.join(root, projectKey, sessionId, "segments");
  fs.mkdirSync(dir, { recursive: true });
  const filePath = path.join(dir, fileName);
  const content = records.map((item) => JSON.stringify(item)).join("\n") + "\n";
  fs.writeFileSync(filePath, content, "utf8");
  return filePath;
}

test("Qoder hook maps lifecycle events with bounded content and validates session ids", () => {
  const promptEvent = stateForHook({
    session_id: "sess-qoder-1",
    hook_event_name: "UserPromptSubmit",
    prompt: "a".repeat(600),
    cwd: "/workspace/demo",
    transcript_path: "/workspace/demo/transcript.jsonl",
  });
  assert.equal(promptEvent.agent_id, "qoder");
  assert.equal(promptEvent.session_id, "sess-qoder-1");
  assert.equal(promptEvent.state, "working");
  assert.equal(promptEvent.event, "UserPromptSubmit");
  assert.equal(promptEvent.display_content.length, 480);
  assert.equal(promptEvent.cwd, "/workspace/demo");
  assert.equal(promptEvent.transcript_path, "/workspace/demo/transcript.jsonl");

  const toolEvent = stateForHook({
    session_id: "sess-qoder-1",
    hook_event_name: "PreToolUse",
    tool_name: "Bash",
  });
  assert.equal(toolEvent.state, "working");
  assert.equal(toolEvent.tool_name, "Bash");
  assert.equal(toolEvent.display_content, "Bash");

  const permEvent = stateForHook({
    session_id: "sess-qoder-1",
    hook_event_name: "PermissionRequest",
    tool_name: "Edit",
  });
  assert.equal(permEvent.state, "notification");
  assert.equal(permEvent.tool_name, "Edit");

  assert.equal(
    stateForHook({
      session_id: "sess-qoder-1",
      hook_event_name: "Notification",
      notification_type: "permission_prompt",
      message: "Need approval",
    }).state,
    "notification"
  );
  assert.equal(
    stateForHook({
      session_id: "sess-qoder-1",
      hook_event_name: "Notification",
      notification_type: "idle_prompt",
    }).state,
    "idle"
  );
  assert.equal(
    stateForHook({
      session_id: "sess-qoder-1",
      hook_event_name: "Notification",
      notification_type: "auth_success",
    }),
    null
  );

  const stopEvent = stateForHook({
    session_id: "sess-qoder-1",
    hook_event_name: "Stop",
    last_assistant_message: "All tasks finished.",
  });
  assert.equal(stopEvent.state, "attention");
  assert.equal(stopEvent.completed_work, true);
  assert.equal(stopEvent.display_content, "All tasks finished.");

  const failEvent = stateForHook({
    session_id: "sess-qoder-1",
    hook_event_name: "StopFailure",
    error: "Upstream timeout",
  });
  assert.equal(failEvent.state, "error");
  assert.equal(failEvent.display_content, "Upstream timeout");

  assert.equal(stateForHook({ session_id: "sess-qoder-1", hook_event_name: "SessionStart" }).state, "idle");
  assert.equal(stateForHook({ session_id: "sess-qoder-1", hook_event_name: "SessionEnd" }).state, "sleeping");
  assert.equal(stateForHook({ session_id: "", hook_event_name: "Stop" }), null);
  assert.equal(stateForHook({ session_id: "sess-qoder-1", hook_event_name: "UnknownEvent" }), null);
});

test("Qoder hook script exits cleanly on invalid or empty stdin", () => {
  const hookScript = path.join(__dirname, "../hooks/qoder-hook.js");
  const bad = spawnSync(process.execPath, [hookScript], { input: "{not json", encoding: "utf8" });
  assert.equal(bad.status, 0);
  const empty = spawnSync(process.execPath, [hookScript], { input: "", encoding: "utf8" });
  assert.equal(empty.status, 0);
});

test("Qoder hook installer supports .qoder-cn and .qoder, preserves plugins and other hooks, and upgrades cleanly", (t) => {
  const home = makeTempDir("qoder-install-");
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));

  // Missing directories are never fabricated.
  assert.deepEqual(registerQoderHooks({ home, nodeBin: "/opt/node" }), { added: 0, updatedPaths: [] });
  assert.equal(fs.existsSync(path.join(home, ".qoder-cn")), false);
  assert.equal(fs.existsSync(path.join(home, ".qoder")), false);

  const cnDir = path.join(home, ".qoder-cn");
  const intlDir = path.join(home, ".qoder");
  fs.mkdirSync(cnDir);
  fs.mkdirSync(intlDir);

  const cnSettings = path.join(cnDir, "settings.json");
  const existingHook = { hooks: [{ type: "command", command: "third-party-hook" }] };
  fs.writeFileSync(
    cnSettings,
    JSON.stringify({
      enabledPlugins: { "qoder-memory@qoderapp-bundler": true },
      hooks: { Stop: [existingHook] },
    })
  );

  const first = registerQoderHooks({
    home,
    nodeBin: "/old/bin/node",
    hookScript: "/app/hooks/qoder-hook.js",
  });
  assert.equal(first.added, QODER_HOOK_EVENTS.length * 2);
  assert.equal(first.updatedPaths.length, 2);

  const second = registerQoderHooks({
    home,
    nodeBin: "/old/bin/node",
    hookScript: "/app/hooks/qoder-hook.js",
  });
  assert.equal(second.added, 0);

  const upgraded = registerQoderHooks({
    home,
    nodeBin: "/new/bin/node",
    hookScript: "/app/hooks/qoder-hook.js",
  });
  assert.equal(upgraded.added, QODER_HOOK_EVENTS.length * 2);

  const parsedCn = JSON.parse(fs.readFileSync(cnSettings, "utf8"));
  assert.deepEqual(parsedCn.enabledPlugins, { "qoder-memory@qoderapp-bundler": true });
  assert.equal(parsedCn.hooks.Stop.length, 2);
  assert.deepEqual(parsedCn.hooks.Stop[0], existingHook);
  assert.deepEqual(parsedCn.hooks.Stop[1], {
    hooks: [
      {
        name: HOOK_NAME,
        type: "command",
        command: "/new/bin/node",
        args: ["/app/hooks/qoder-hook.js", HOOK_MARKER_ARG],
        timeout: 5,
      },
    ],
  });

  const parsedIntl = JSON.parse(fs.readFileSync(path.join(intlDir, "settings.json"), "utf8"));
  assert.equal(parsedIntl.hooks.UserPromptSubmit.length, 1);
  assert.equal(parsedIntl.hooks.UserPromptSubmit[0].hooks[0].command, "/new/bin/node");
});

test("syncAllHooks runs qoder hook sync only when syncQoder is true", (t) => {
  const home = makeTempDir("qoder-sync-all-");
  const prevHome = process.env.HOME;
  const prevUserProfile = process.env.USERPROFILE;
  t.after(() => {
    if (prevHome === undefined) delete process.env.HOME;
    else process.env.HOME = prevHome;
    if (prevUserProfile === undefined) delete process.env.USERPROFILE;
    else process.env.USERPROFILE = prevUserProfile;
    fs.rmSync(home, { recursive: true, force: true });
  });
  fs.mkdirSync(path.join(home, ".qoder-cn"));
  process.env.HOME = home;
  process.env.USERPROFILE = home;

  const skipped = syncAllHooks({ syncLegacyHooks: false });
  assert.ok(!skipped.some((item) => item.name === "qoder"));

  const synced = syncAllHooks({ syncLegacyHooks: false, syncQoder: true });
  const outcome = synced.find((item) => item.name === "qoder");
  assert.ok(outcome);
  assert.equal(outcome.error, undefined);
  assert.equal(outcome.result.added, QODER_HOOK_EVENTS.length);
  assert.equal(fs.existsSync(path.join(home, ".qoder-cn", "settings.json")), true);
});

test("Qoder log monitor picks up live sessions, skips daemon/closed probes, and tracks full turn lifecycle", (t) => {
  const root = makeTempDir("qoder-logs-");
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  // 1. Daemon-only bootstrap log should be ignored.
  writeSegment(root, "-", "daemon-1", "2026-12-08T14-25-43.jsonl", [
    { type: "session.config.loaded", data: { project_root: "/workspace", target_dir: "/workspace" } },
    { type: "cli.route.entered", data: { route: "daemon", mode: "daemon" } },
  ]);

  // 2. Closed probe session (SessionStart + SessionEnd) should not emit on startup.
  writeSegment(root, "-workspace", "closed-probe-1", "2026-12-08T14-25-44.jsonl", [
    { type: "hook.started", data: { hook_event_name: "SessionStart", source: "system" } },
    { type: "hook.started", data: { hook_event_name: "SessionEnd", source: "system" } },
  ]);

  // 3. Active live session with SessionStart only should emit immediately on bootstrap.
  const liveFile = writeSegment(root, "-workspace-app", "live-sess-1", "2026-12-08T14-25-45.jsonl", [
    { type: "session.config.loaded", data: { project_root: "/workspace/app", target_dir: "/workspace/app" } },
    { type: "hook.started", data: { hook_event_name: "SessionStart", source: "system" } },
  ]);

  const events = [];
  const monitor = startQoderLogMonitor({
    enabled: true,
    roots: [root],
    onState: (payload) => events.push(payload),
    activePollMs: 60000,
    idlePollMs: 60000,
  });
  t.after(() => monitor.stop());

  assert.equal(events.length, 1);
  assert.deepEqual(events[0], {
    agent_id: "qoder",
    session_id: "live-sess-1",
    state: "idle",
    event: "SessionStart",
    completed_work: false,
    cwd: "/workspace/app",
  });

  // Append prompt submission, tool execution, permission request, resolution, and turn completion.
  const append = (records) => {
    fs.appendFileSync(liveFile, records.map((item) => JSON.stringify(item)).join("\n") + "\n", "utf8");
    monitor.pollNow();
  };

  append([
    { type: "input.prompt.submitted", data: { text_preview: "Fix the build error" } },
    { type: "turn.started", data: { is_subagent: false } },
  ]);
  assert.equal(events[1].state, "working");
  assert.equal(events[1].event, "UserPromptSubmit");
  assert.equal(events[1].display_content, "Fix the build error");

  append([{ type: "tool.execution.started", data: { tool_name: "Bash" } }]);
  assert.equal(events[events.length - 1].state, "working");
  assert.equal(events[events.length - 1].event, "PreToolUse");
  assert.equal(events[events.length - 1].tool_name, "Bash");

  append([{ type: "permission.requested", data: { tool_name: "Write", ask_message: "Allow writing file?" } }]);
  assert.equal(events[events.length - 1].state, "notification");
  assert.equal(events[events.length - 1].event, "PermissionRequest");
  assert.equal(events[events.length - 1].display_content, "Allow writing file?");

  append([{ type: "permission.resolved", data: { tool_name: "Write", allowed: true } }]);
  assert.equal(events[events.length - 1].state, "working");
  assert.equal(events[events.length - 1].event, "PermissionResolved");

  append([{ type: "turn.finished", data: { reason: "completed" } }]);
  assert.equal(events[events.length - 1].state, "attention");
  assert.equal(events[events.length - 1].event, "Stop");
  assert.equal(events[events.length - 1].completed_work, true);

  // Error and cancelled turns map accurately.
  append([
    { type: "turn.started", data: { is_subagent: false } },
    { type: "turn.finished", data: { reason: "error", error: "Rate limited" } },
  ]);
  assert.equal(events[events.length - 1].state, "error");
  assert.equal(events[events.length - 1].display_content, "Rate limited");

  append([
    { type: "turn.started", data: { is_subagent: false } },
    { type: "turn.finished", data: { reason: "aborted" } },
  ]);
  assert.equal(events[events.length - 1].state, "idle");
  assert.equal(events[events.length - 1].event, "TurnCancelled");

  append([{ type: "hook.started", data: { hook_event_name: "SessionEnd", source: "system" } }]);
  assert.equal(events[events.length - 1].state, "sleeping");
  assert.equal(events[events.length - 1].event, "SessionEnd");
});

test("Qoder log monitor keeps lifecycle across segment rotation and large first reads", (t) => {
  const root = makeTempDir("qoder-rotate-");
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  const first = writeSegment(root, "-workspace", "rot-sess-1", "2026-12-08T10-00-00.jsonl", [
    { type: "session.config.loaded", data: { target_dir: "/workspace" } },
    { type: "input.prompt.submitted", data: { text_preview: "Run tests" } },
    { type: "turn.started", data: { is_subagent: false } },
  ]);
  const past = new Date(Date.now() - 60_000);
  fs.utimesSync(first, past, past);

  const events = [];
  const monitor = startQoderLogMonitor({
    enabled: true,
    roots: [root],
    onState: (payload) => events.push(payload),
    activePollMs: 60000,
    idlePollMs: 60000,
  });
  t.after(() => monitor.stop());
  assert.equal(events[events.length - 1].state, "working");

  // Qoder rotates into a new segment mid-turn; completion lands there.
  writeSegment(root, "-workspace", "rot-sess-1", "2026-12-08T10-05-00.jsonl", [
    { type: "model.request.started", data: {} },
    { type: "turn.finished", data: { reason: "completed" } },
  ]);
  monitor.pollNow();
  assert.equal(events[events.length - 1].session_id, "rot-sess-1");
  assert.equal(events[events.length - 1].event, "Stop");
  assert.equal(events[events.length - 1].completed_work, true);

  // A brand-new session whose first read exceeds the 256 KiB tail window still
  // learns its lifecycle from the header, so the trailing error is not dropped.
  const filler = { type: "model.stream.delta", data: { text: "x".repeat(1000) } };
  writeSegment(root, "-workspace", "big-sess-1", "2026-12-08T10-06-00.jsonl", [
    { type: "session.config.loaded", data: { target_dir: "/workspace" } },
    { type: "turn.started", data: { is_subagent: false } },
    ...Array.from({ length: 400 }, () => filler),
    { type: "model.request.failed", data: { error: "Rate limited" } },
  ]);
  monitor.pollNow();
  const last = events[events.length - 1];
  assert.equal(last.session_id, "big-sess-1");
  assert.equal(last.state, "error");
  assert.equal(last.display_content, "Rate limited");

  // A mid-file >256 KiB burst after an earlier config-only poll also preserves
  // lifecycle learned from the skipped turn.started line.
  const midBurstFile = writeSegment(root, "-workspace", "burst-sess-1", "2026-12-08T10-07-00.jsonl", [
    { type: "session.config.loaded", data: { target_dir: "/workspace" } },
  ]);
  monitor.pollNow();
  fs.appendFileSync(
    midBurstFile,
    `${[
      { type: "turn.started", data: { is_subagent: false } },
      ...Array.from({ length: 300 }, () => filler),
      { type: "turn.finished", data: { reason: "completed" } },
    ].map((r) => JSON.stringify(r)).join("\n")}\n`,
    "utf8",
  );
  monitor.pollNow();
  const burstLast = events[events.length - 1];
  assert.equal(burstLast.session_id, "burst-sess-1");
  assert.equal(burstLast.event, "Stop");
  assert.equal(burstLast.completed_work, true);
});

test("Qoder log monitor yields to active managed hooks without clobbering richer hook display", (t) => {
  const root = makeTempDir("qoder-dedup-");
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  const liveFile = writeSegment(root, "-workspace", "hooked-sess-1", "2026-12-08T14-26-00.jsonl", [
    { type: "session.config.loaded", data: { project_root: "/workspace", target_dir: "/workspace" } },
    { type: "hook.started", data: { hook_event_name: "SessionStart", source: "system" } },
  ]);

  const events = [];
  const monitor = startQoderLogMonitor({
    enabled: true,
    roots: [root],
    onState: (payload) => events.push(payload),
    activePollMs: 60000,
    idlePollMs: 60000,
  });
  t.after(() => monitor.stop());
  assert.equal(events.length, 1);

  fs.appendFileSync(
    liveFile,
    [
      {
        type: "hook.finished",
        data: {
          hook_event_name: "Stop",
          hook_name: HOOK_NAME,
          source: "user",
          success: true,
        },
      },
      { type: "turn.finished", data: { reason: "completed" } },
    ]
      .map((item) => JSON.stringify(item))
      .join("\n") + "\n",
    "utf8"
  );
  monitor.pollNow();
  // Because our managed Stop hook succeeded in this segment, turn.finished is suppressed.
  assert.equal(events.length, 1);
});

test("headless-mqtt publishes Qoder state and agent-session-bus exposes Qoder sessions", async (t) => {
  const stateDir = makeTempDir("qoder-state-");
  const speechDir = makeTempDir("qoder-speech-");
  t.after(() => {
    fs.rmSync(stateDir, { recursive: true, force: true });
    fs.rmSync(speechDir, { recursive: true, force: true });
  });

  assert.equal(shouldPublishHookState({ http: { syncHooks: false } }, "qoder"), true);
  assert.equal(shouldPublishHookState({ http: { syncHooks: false } }, "qoder-cn"), true);

  const publisher = new LocalStatePublisher({ enabledSources: ["qoder"], localStateDir: stateDir });
  publisher._localSpeechDir = speechDir;
  publishClawdState(
    { publisher },
    {
      agent_id: "qoder-cn",
      session_id: "sess-qoder-live",
      state: "working",
      event: "UserPromptSubmit",
      display_content: "检查构建日志",
    }
  );
  const written = JSON.parse(fs.readFileSync(path.join(stateDir, "qoder.json"), "utf8"));
  assert.equal(written.source, "qoder");
  assert.equal(written.state, "working");
  assert.equal(written.display.title, "Qoder");
  assert.equal(written.display.content, "检查构建日志");

  publishClawdState(
    { publisher },
    {
      agent_id: "qoder",
      session_id: "sess-qoder-live",
      state: "attention",
      event: "Stop",
      completed_work: true,
    }
  );
  const done = JSON.parse(fs.readFileSync(path.join(stateDir, "qoder.json"), "utf8"));
  assert.equal(done.state, "done");
  assert.equal(done.display.content, "已完成");

  const adapters = createDefaultAdapters();
  const qoderAdapter = adapters.find((item) => item.agentId === "qoder");
  assert.ok(qoderAdapter instanceof DesktopComposerAdapter);

  const bus = createAgentSessionBus({
    adapters: [qoderAdapter],
    sessionStatusProvider: () => [
      { id: "qoder:sess-qoder-live", state: "working", displayContent: "检查构建日志" },
    ],
  });
  let body = "";
  const res = {
    writeHead() {},
    end(chunk) {
      body = String(chunk || "");
    },
  };
  await bus._handleSessions({ headers: {} }, res, new URL("http://127.0.0.1/agent/sessions?agentId=qoder"));
  const response = JSON.parse(body);
  assert.equal(response.ok, true);
  assert.equal(response.agentId, "qoder");
  assert.equal(response.ready, true);
  assert.equal(response.sessions.length, 1);
  assert.equal(response.sessions[0].name, "Qoder 会话");
  assert.equal(response.sessions[0].state, "working");
});

test("Qoder hook and log monitor filter internal recap/bootstrap sessions and extract real assistant answers from project transcripts", (t) => {
  const home = makeTempDir("qoder-transcript-");
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));

  const logRoot = path.join(home, ".qoder-cn", "logs", "sessions");
  const projRoot = path.join(home, ".qoder-cn", "projects");
  const projectKey = "-Users-demo-Documents-Qoder-2026-12-08-abc12345";
  const realSessionId = "abc12345-0000-4000-8000-000000000001";
  const recapSessionId = "recap000-0000-4000-8000-000000000002";
  const bootSessionId = "boot0000-0000-4000-8000-000000000003";

  // Companion transcript for the real user session.
  const transcriptDir = path.join(projRoot, projectKey);
  fs.mkdirSync(transcriptDir, { recursive: true });
  const transcriptPath = path.join(transcriptDir, `${realSessionId}.jsonl`);
  fs.writeFileSync(
    transcriptPath,
    [
      { type: "user", message: { role: "user", content: [{ type: "text", text: "今天天气如何" }] } },
      { type: "assistant", message: { role: "assistant", content: [{ type: "thinking", thinking: "hidden" }] } },
      {
        type: "assistant",
        message: {
          role: "assistant",
          stop_reason: "end_turn",
          content: [{ type: "text", text: "北京今天晴，气温 21°C，微风。" }],
        },
      },
      { type: "last-prompt", sessionId: realSessionId, lastPrompt: "今天天气如何" },
    ]
      .map((row) => JSON.stringify(row))
      .join("\n") + "\n",
    "utf8"
  );

  // 1. qoder-hook Stop falls back to transcript_path when last_assistant_message is empty.
  const hookStop = stateForHook(
    {
      session_id: realSessionId,
      hook_event_name: "Stop",
      transcript_path: transcriptPath,
    },
    { home }
  );
  assert.equal(hookStop.state, "attention");
  assert.equal(hookStop.session_title, "今天天气如何");
  assert.equal(hookStop.display_content, "北京今天晴，气温 21°C，微风。");
  assert.equal(hookStop.last_assistant_message, "北京今天晴，气温 21°C，微风。");

  // 2. Internal recap session (no transcript, recap prompt, system hooks only) produces 0 events.
  writeSegment(logRoot, projectKey, recapSessionId, "2026-12-08T14-25-43.jsonl", [
    { type: "hook.started", data: { hook_event_name: "SessionStart", source: "system" } },
    {
      type: "input.prompt.received",
      data: {
        text_preview: "Session title: 天气查询\nContext source: Bounded message material and the previous Recap\nPrevious Recap: (none)",
      },
    },
    { type: "turn.started", data: { is_subagent: false, skip_before_hook: true, skip_initial_user_message: true } },
    { type: "turn.finished", data: { reason: "end_turn" } },
    { type: "hook.started", data: { hook_event_name: "SessionEnd", source: "system" } },
  ]);

  // 3. Empty system-only bootstrap home session produces 0 events.
  writeSegment(logRoot, "-Users-demo", bootSessionId, "2026-12-08T14-25-43.jsonl", [
    { type: "session.phase.started", data: { phase: "mcp_context.refresh" } },
    { type: "hook.started", data: { hook_event_name: "SessionStart", source: "system" } },
  ]);

  // 4. Real user session where Stop hook.started has display_text and hook.finished omits display_text.
  const realSeg = writeSegment(logRoot, projectKey, realSessionId, "2026-12-08T14-25-43.jsonl", [
    { type: "input.prompt.received", data: { text_preview: "今天天气如何" } },
    { type: "turn.started", data: { is_subagent: false, skip_before_hook: true, skip_initial_user_message: true } },
  ]);

  const events = [];
  const monitor = startQoderLogMonitor({
    enabled: true,
    home,
    roots: [logRoot],
    projectRoots: [projRoot],
    onState: (payload) => events.push(payload),
    activePollMs: 60000,
    idlePollMs: 60000,
  });
  t.after(() => monitor.stop());

  assert.equal(events.length, 1);
  assert.equal(events[0].session_id, realSessionId);
  assert.equal(events[0].state, "working");

  fs.appendFileSync(
    realSeg,
    [
      {
        type: "hook.started",
        data: { hook_event_name: "Stop", hook_name: "Stop", source: "user", display_text: "/app/hooks/qoder-hook.js" },
      },
      {
        type: "hook.finished",
        data: { hook_event_name: "Stop", hook_name: "Stop", source: "user", success: true },
      },
      { type: "turn.finished", data: { reason: "end_turn" } },
    ]
      .map((row) => JSON.stringify(row))
      .join("\n") + "\n",
    "utf8"
  );
  monitor.pollNow();

  assert.equal(events.length, 2);
  assert.equal(events[1].session_id, realSessionId);
  assert.equal(events[1].state, "attention");
  assert.equal(events[1].event, "Stop");
  assert.equal(events[1].session_title, "今天天气如何");
  assert.equal(events[1].display_content, "北京今天晴，气温 21°C，微风。");
});

test("Qoder monitor deduplicates same sessionId across project and '-' dirs and resolves transcript without transcript_path", (t) => {
  const home = makeTempDir("qoder-multidir-");
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));

  const logRoot = path.join(home, ".qoder-cn", "logs", "sessions");
  const projRoot = path.join(home, ".qoder-cn", "projects");
  const projectKey = "-Users-demo-Documents-Qoder-2026-12-09-f18bf2ec";
  const sessionId = "f18bf2ec-c76f-48e8-ba3d-c2a76bce1f86";

  // Transcript lives under the real project directory.
  const transcriptDir = path.join(projRoot, projectKey);
  fs.mkdirSync(transcriptDir, { recursive: true });
  fs.writeFileSync(
    path.join(transcriptDir, `${sessionId}.jsonl`),
    [
      { type: "user", message: { role: "user", content: [{ type: "text", text: "北京3日游攻略" }] } },
      { type: "assistant", message: { role: "assistant", content: [{ type: "text", text: "给你一份经典的三日路线。" }] } },
      { type: "last-prompt", sessionId, lastPrompt: "北京3日游攻略" },
    ].map((r) => JSON.stringify(r)).join("\n") + "\n",
    "utf8"
  );

  // Older Turn 1 segment under real project dir (with SessionEnd).
  const segOld = writeSegment(logRoot, projectKey, sessionId, "2026-12-08T19-56-17.jsonl", [
    { type: "input.prompt.received", data: { text_preview: "北京3日游攻略" } },
    { type: "hook.started", data: { hook_event_name: "UserPromptSubmit", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
    { type: "hook.finished", data: { hook_event_name: "UserPromptSubmit", source: "user", success: true } },
    { type: "hook.started", data: { hook_event_name: "Stop", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
    { type: "hook.finished", data: { hook_event_name: "Stop", source: "user", success: true } },
    { type: "turn.finished", data: { reason: "end_turn" } },
    { type: "hook.started", data: { hook_event_name: "SessionEnd", source: "system" } },
  ]);
  const past = new Date(Date.now() - 30_000);
  fs.utimesSync(segOld, past, past);

  // Newer resumed segment for the exact same sessionId under "-".
  const segNew = writeSegment(logRoot, "-", sessionId, "2026-12-08T19-56-17.jsonl", [
    { type: "hook.started", data: { hook_event_name: "SessionStart", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
    { type: "hook.finished", data: { hook_event_name: "SessionStart", source: "user", success: true } },
    { type: "input.prompt.received", data: { text_preview: "再补充美食推荐" } },
    { type: "hook.started", data: { hook_event_name: "UserPromptSubmit", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
    { type: "hook.finished", data: { hook_event_name: "UserPromptSubmit", source: "user", success: true } },
    { type: "loop.iteration.started", data: {} },
    { type: "hook.started", data: { hook_event_name: "Stop", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
    { type: "hook.finished", data: { hook_event_name: "Stop", source: "user", success: true } },
    { type: "turn.finished", data: { reason: "end_turn" } },
  ]);

  const events = [];
  const monitor = startQoderLogMonitor({
    enabled: true,
    home,
    roots: [logRoot],
    projectRoots: [projRoot],
    onState: (payload) => events.push(payload),
    activePollMs: 60000,
    idlePollMs: 60000,
  });
  t.after(() => monitor.stop());

  // Bootstrap sees the newer resumed segment once, with the real answer from projects/<projectKey>/<id>.jsonl.
  assert.equal(events.length, 1);
  assert.equal(events[0].state, "attention");
  assert.equal(events[0].display_content, "给你一份经典的三日路线。");
  assert.equal(events[0].session_title, "北京3日游攻略");

  // Repeated polls must emit ZERO events (no ping-pong between segOld and segNew).
  monitor.pollNow();
  monitor.pollNow();
  monitor.pollNow();
  assert.equal(events.length, 1);

  // Turn 3 lands on segNew with managed hooks active: loop.iteration.started must NOT
  // emit a redundant ModelRequest working event; only the upgraded Stop with new reply emits.
  fs.appendFileSync(
    path.join(transcriptDir, `${sessionId}.jsonl`),
    [
      { type: "user", message: { role: "user", content: [{ type: "text", text: "美食呢" }] } },
      { type: "assistant", message: { role: "assistant", content: [{ type: "text", text: "推荐四季民福烤鸭和护国寺小吃。" }] } },
    ].map((r) => JSON.stringify(r)).join("\n") + "\n",
    "utf8"
  );
  fs.appendFileSync(
    segNew,
    [
      { type: "input.prompt.received", data: { text_preview: "美食呢" } },
      { type: "hook.started", data: { hook_event_name: "UserPromptSubmit", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
      { type: "hook.finished", data: { hook_event_name: "UserPromptSubmit", source: "user", success: true } },
      { type: "loop.iteration.started", data: {} },
      { type: "hook.started", data: { hook_event_name: "Stop", source: "user", display_text: "/app/hooks/qoder-hook.js" } },
      { type: "hook.finished", data: { hook_event_name: "Stop", source: "user", success: true } },
      { type: "turn.finished", data: { reason: "end_turn" } },
    ].map((r) => JSON.stringify(r)).join("\n") + "\n",
    "utf8"
  );
  monitor.pollNow();
  assert.equal(events.length, 2);
  assert.equal(events[1].event, "Stop");
  assert.equal(events[1].display_content, "推荐四季民福烤鸭和护国寺小吃。");

  // qoder-hook Stop WITHOUT transcript_path still resolves the real transcript via sessionId fallback.
  const hookStop = stateForHook(
    { session_id: sessionId, hook_event_name: "Stop" },
    { home, projectRoots: [projRoot] }
  );
  assert.equal(hookStop.state, "attention");
  assert.equal(hookStop.session_title, "北京3日游攻略");
  assert.equal(hookStop.display_content, "推荐四季民福烤鸭和护国寺小吃。");
});
