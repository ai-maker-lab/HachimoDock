#!/usr/bin/env node
"use strict";
const { postStateToRunningServer } = require("./server-config");
const { hookDisplay, readCompletionReceipt, readSessionTitle } = require("./workbuddy-display");
const { createHash } = require("node:crypto");
const STATES = {
  SessionStart: "idle", SessionEnd: "sleeping", UserPromptSubmit: "working",
  // A tool can fail and be retried in the same turn. Only StopFailure ends it in error.
  PreToolUse: "working", PostToolUse: "working", PostToolUseFailure: "working",
  PermissionRequest: "waiting_user", Notification: "waiting_user",
  Stop: "done", StopFailure: "error", PreCompact: "working",
};
function stateForHook(payload, options) {
  if (!payload || typeof payload !== "object") return null;
  const event = payload.hook_event_name;
  const id = payload.session_id;
  if (typeof event !== "string" || !Object.hasOwn(STATES, event) || typeof id !== "string" || !id.trim() || id.length > 256) return null;
  // WorkBuddy replays this app-wide notification with each open session's ID.
  if (event === "Notification" && payload.notification_type === "auth_success") return null;
  // Explicitly allow bounded display text only; never forward the raw hook,
  // reasoning, tool arguments, auth, or transcript filesystem paths.
  const content = hookDisplay(payload, options);
  const sessionTitle = readSessionTitle(payload, options);
  const generation = typeof payload.generation_id === "string" && payload.generation_id.length <= 512 ? payload.generation_id : "";
  const taskCorrelation = {
    userHash: event === "UserPromptSubmit" && typeof payload.prompt === "string" && payload.prompt.trim()
      ? createHash("sha256").update(payload.prompt.trim()).digest("hex") : "",
    turnId: generation ? createHash("sha256").update(generation).digest("hex") : "",
    turnActive: !["Stop", "StopFailure", "SessionStart", "SessionEnd"].includes(event),
  };
  const receipt = readCompletionReceipt(payload, options);
  if (receipt) {
    taskCorrelation.userHash = receipt.userHash;
    taskCorrelation.turnId = taskCorrelation.turnId || receipt.turnId;
    taskCorrelation.receiptSource = receipt.receiptSource;
    taskCorrelation.userTimestamp = receipt.userTimestamp;
  }
  return { agent_id: "workbuddy", session_id: id, event, state: STATES[event],
    session_title: sessionTitle || "WorkBuddy 会话", session_title_explicit: Boolean(sessionTitle),
    task_correlation: taskCorrelation,
    ...((receipt?.reply || content) ? { display_content: receipt?.reply || content } : {}) };
}
// Match only a fresh local prompt submission. Never emit prompt data or open a
// replacement file. The desktop owns the handle, lifetime and final UIA proof.
function acknowledgeVoiceSubmit(body) {
  if (process.platform !== "win32" || !process.env.LOCALAPPDATA ||
      body?.agent_id !== "workbuddy" || body.event !== "UserPromptSubmit" ||
      !body.session_id || !body.task_correlation?.turnId || !body.task_correlation.userHash) return;
  const fs = require("node:fs"), path = require("node:path");
  let fd;
  try {
    const dir = path.join(process.env.LOCALAPPDATA, "com.petmanager.desktop");
    const file = path.join(dir, "workbuddy-voice-v1.pending");
    const before = fs.lstatSync(file);
    if (!before.isFile() || before.nlink !== 1 || ![114, 115].includes(before.size) || fs.lstatSync(dir).isSymbolicLink()) return;
    // Append without O_CREAT. Concurrent matches must not overwrite each
    // other's evidence or create a file after the helper closed this turn.
    fd = fs.openSync(file, fs.constants.O_RDWR | fs.constants.O_APPEND);
    const stat = fs.fstatSync(fd);
    if (stat.ino !== before.ino || stat.dev !== before.dev || stat.nlink !== 1 || ![114, 115].includes(stat.size)) return;
    const buf = Buffer.alloc(114);
    if (fs.readSync(fd, buf, 0, buf.length, 0) !== buf.length) return;
    const m = /^(\d{13})\|([a-f0-9]{32})\|([01])\|([a-f0-9]{64})([01])$/.exec(buf.toString("latin1"));
    if (!m) return;
    const start = Number(m[1]), now = Date.now();
    if (now - start > 3000 || now - start < 0 || now - process.uptime() * 1000 < start) return;
    const session = m[3] === "1" ? body.session_id : "";
    const digest = createHash("sha256").update(m[2]+"|"+session+"|"+body.task_correlation.userHash).digest("hex");
    if (digest !== m[4]) return;
    fs.writeSync(fd, Buffer.from("1"), 0, 1, null);
  } catch { /* Optional local witness. Do not affect normal hooks. */ }
  finally { if (fd !== undefined) { try { fs.closeSync(fd); } catch {} } }
}

function main() {
  let bytes = 0, chunks = [], finished = false;
  const finish = (payload) => {
    if (finished) return;
    finished = true;
    const body = stateForHook(payload);
    acknowledgeVoiceSubmit(body);
    const done = () => { process.stdout.write("{}\n"); process.exit(0); };
    if (body) postStateToRunningServer(JSON.stringify(body), { timeoutMs: 750 }, done);
    else done();
  };
  // Observational hooks: never approve, deny, or wait for a permission choice.
  setTimeout(() => finish(null), 1200);
  process.stdin.on("data", chunk => {
    bytes += chunk.length;
    if (bytes > 1024 * 1024) { finish(null); return; }
    chunks.push(chunk);
  });
  process.stdin.on("error", () => finish(null));
  process.stdin.on("end", () => {
    try { finish(JSON.parse(Buffer.concat(chunks).toString("utf8"))); }
    catch { finish(null); }
  });
}
if (require.main === module) main();
module.exports = { stateForHook };
