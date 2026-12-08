"use strict";
/**
 * [Input] MiCO Desktop daemon log (`~/.mico/profiles/<profile>/daemon.log`, one JSON object per line).
 * [Output] `onState` payloads with `agent_id: "mico"` for the headless bridge.
 * [Pos] Read-only status monitor started by clawd-backend-service/headless-mqtt.js when MiCO is followed.
 *
 * MiCO does not expose a status API or hooks for its managed agents, so this
 * follows the task lifecycle lines its daemon already writes. The log format is
 * not a public contract: only the event names below are recognised, every
 * other line is ignored, and nothing from the log body is forwarded except the
 * lifecycle event, the attempt id and (optionally) the issue title.
 */
const { execFile } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const pollIntervalMs = 1000;
const reportEverySeconds = 25;
const doneLingerMs = 60 * 1000;
const staleWorkingMs = 2 * 60 * 60 * 1000;
const backfillBytes = 512 * 1024;
const maxReadBytes = 1024 * 1024;
const maxLineBytes = 64 * 1024;
const maxTasks = 32;
const maxTitles = 64;
const maxVisible = 8; // the device session queue holds at most 8 cards

const EVENTS = Object.freeze({
  "task.attempt.received": "mico_claimed",
  "task.attempt.claimed": "mico_claimed",
  "task.attempt.delivery_acknowledged": "mico_claimed",
  "task.attempt.running": "mico_running",
  "acp.prompt.started": "mico_running",
  "acp.prompt.finished": "mico_prompt_finished",
  "task.attempt.execution_settled": "mico_settled",
  "provider.process.exited": "mico_exited",
});

function profilesDir(home = os.homedir()) {
  return path.join(process.env.MICO_HOME || path.join(home, ".mico"), "profiles");
}

/** Most recently written `daemon.log` across MiCO profiles, or "" when none exists. */
function findDaemonLog(dir = profilesDir()) {
  let best = "";
  let bestTime = -1;
  let entries = [];
  try { entries = fs.readdirSync(dir, { withFileTypes: true }); } catch { return ""; }
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const file = path.join(dir, entry.name, "daemon.log");
    try {
      const stat = fs.statSync(file);
      if (stat.isFile() && stat.mtimeMs > bestTime) { best = file; bestTime = stat.mtimeMs; }
    } catch {}
  }
  return best;
}

/** `key:value` pairs from the space separated message body. Values never contain spaces here. */
function fields(message) {
  const out = {};
  for (const part of message.split(" ")) {
    const at = part.indexOf(":");
    if (at > 0) out[part.slice(0, at)] = part.slice(at + 1);
  }
  return out;
}

function lineTime(record, fallback) {
  const parsed = typeof record.timestamp === "string" ? Date.parse(record.timestamp.replace(" ", "T")) : NaN;
  return Number.isFinite(parsed) ? parsed : fallback;
}

/**
 * Parse one log line into a lifecycle event or an issue association.
 * Returns null for anything that is not one of the recognised shapes.
 */
function parseLine(line, now = Date.now()) {
  if (line.length > maxLineBytes || !line.includes("\"message\"")) return null;
  const quick = /"message":"(task\.attempt\.[a-z_]+|acp\.prompt\.[a-z_]+|provider\.process\.exited|execenv: )/.exec(line);
  if (!quick) return null;
  let record;
  try { record = JSON.parse(line); } catch { return null; }
  if (!record || typeof record.message !== "string") return null;
  const message = record.message;
  const at = lineTime(record, now);
  if (message.startsWith("execenv: ")) {
    const f = fields(message);
    if (!f.task_id || !f.issue_id) return null;
    return { kind: "issue", attemptId: f.task_id, issueId: f.issue_id, workspaceId: f.workspace_id || "", at };
  }
  const name = message.split(" ", 1)[0];
  const event = EVENTS[name];
  if (!event) return null;
  const f = fields(message);
  const attemptId = f.attempt_id || f.task_id;
  if (!attemptId) return null;
  if (event === "mico_exited") {
    // A provider exit only matters when the attempt was stopped; a normal
    // exit is followed by execution_settled, which carries the outcome.
    if (f.outcome === "cancelled") return { kind: "event", attemptId, event: "mico_cancelled", state: "attention", at };
    if (f.outcome && f.outcome !== "succeeded") return { kind: "event", attemptId, event: "mico_failed", state: "error", at };
    return null;
  }
  if (event === "mico_prompt_finished" || event === "mico_settled") {
    const ok = f.outcome === "succeeded" && (event !== "mico_settled" || f.operation_succeeded !== "false");
    if (f.outcome === "cancelled") return { kind: "event", attemptId, event: "mico_cancelled", state: "attention", at };
    return { kind: "event", attemptId, event: ok ? "mico_done" : "mico_failed", state: ok ? "attention" : "error", at };
  }
  return { kind: "event", attemptId, event, state: "working", at };
}

/** Tracks attempts and picks the one shown on the pet. */
function createTracker() {
  const tasks = new Map();
  function touch(id) {
    let task = tasks.get(id);
    if (!task) {
      task = { id, state: "working", event: "mico_claimed", at: 0, issueId: "", workspaceId: "" };
      tasks.set(id, task);
      if (tasks.size > maxTasks) tasks.delete(tasks.keys().next().value);
    }
    return task;
  }
  return {
    apply(item) {
      if (!item) return;
      const task = touch(item.attemptId);
      if (item.kind === "issue") { task.issueId = item.issueId; task.workspaceId = item.workspaceId || ""; return; }
      // A late "running" line never reopens an attempt that already finished.
      if (item.state === "working" && task.state !== "working") return;
      if (item.at < task.at && item.state === "working") return;
      task.state = item.state; task.event = item.event; task.at = Math.max(task.at, item.at);
    },
    /**
     * Device cards, one per MiCO issue (attempts without a known issue keep their own card).
     * A card is working while any of its attempts runs; otherwise it shows the newest
     * finished attempt while that lingers. `round` is the number of attempts seen for the issue.
     */
    visible(now = Date.now()) {
      const groups = new Map();
      for (const task of tasks.values()) {
        if (!task.at) continue;
        const key = task.issueId ? `issue-${task.issueId}` : task.id;
        let group = groups.get(key);
        if (!group) groups.set(key, group = { id: key, issueId: task.issueId, workspaceId: task.workspaceId, attempts: [] });
        group.attempts.push(task);
      }
      const out = [];
      for (const group of groups.values()) {
        const running = group.attempts.filter((t) => t.state === "working" && now - t.at <= staleWorkingMs);
        const finished = group.attempts.filter((t) => t.state !== "working").sort((a, b) => b.at - a.at)[0];
        const shown = running.length ? running.sort((a, b) => b.at - a.at)[0]
          : finished && now - finished.at <= doneLingerMs ? finished : null;
        if (!shown) continue;
        out.push({ id: group.id, issueId: group.issueId, workspaceId: group.workspaceId, state: running.length ? "working" : shown.state,
          event: running.length ? "mico_running" : shown.event, at: shown.at, round: group.attempts.length });
      }
      return out.sort((a, b) => b.at - a.at).slice(0, maxVisible);
    },
    current(now = Date.now()) {
      let working = null;
      let finished = null;
      for (const task of tasks.values()) {
        if (!task.at) continue;
        if (task.state === "working") {
          if (now - task.at > staleWorkingMs) continue;
          if (!working || task.at > working.at) working = task;
        } else if (now - task.at <= doneLingerMs && (!finished || task.at > finished.at)) {
          finished = task;
        }
      }
      return working || finished;
    },
    size() { return tasks.size; },
  };
}

/** Absolute path of the MiCO CLI recorded by MiCO Desktop, or "" when unknown. */
function micoCliPath(home = os.homedir()) {
  try {
    const root = process.env.MICO_HOME || path.join(home, ".mico");
    const current = JSON.parse(fs.readFileSync(path.join(root, "desktop-cli", "current.json"), "utf8"));
    const sha = typeof current.executableSha256 === "string" && /^[0-9a-f]{64}$/.test(current.executableSha256) ? current.executableSha256 : "";
    if (!sha) return "";
    const file = path.join(root, "desktop-cli", "versions", sha, process.platform === "win32" ? "mico.exe" : "mico");
    return fs.statSync(file).isFile() ? file : "";
  } catch { return ""; }
}

/** Issue title lookup through the user's own MiCO CLI login; failures are cached as empty. */
function createTitleResolver({ cli = micoCliPath(), run = execFile } = {}) {
  const titles = new Map();
  const pending = new Set();
  return {
    get(issueId, workspaceId = "") {
      if (!issueId || !/^[0-9a-f-]{8,64}$/i.test(issueId)) return "";
      if (titles.has(issueId)) return titles.get(issueId);
      if (!cli || pending.has(issueId)) return "";
      pending.add(issueId);
      // The issue may live in another workspace than the CLI's default one.
      const scope = /^[0-9a-f-]{8,64}$/i.test(workspaceId) ? ["--workspace-id", workspaceId] : [];
      run(cli, [...scope, "issue", "get", issueId, "--output", "json"], { timeout: 8000, maxBuffer: 2 * 1024 * 1024, windowsHide: true }, (error, stdout) => {
        pending.delete(issueId);
        let title = "";
        if (!error) {
          try { const issue = JSON.parse(String(stdout)); title = typeof issue.title === "string" ? issue.title.trim().slice(0, 120) : ""; } catch {}
        }
        titles.set(issueId, title);
        if (titles.size > maxTitles) titles.delete(titles.keys().next().value);
      });
      return "";
    },
  };
}

function startMicoMonitor({
  onState,
  findLog = findDaemonLog,
  titles = createTitleResolver(),
  onUnavailable = () => {},
  now: clock = Date.now,
} = {}) {
  const tracker = createTracker();
  let file = "";
  let identity = "";
  let offset = 0;
  let rest = "";
  let lastLookup = 0;
  let warned = false;

  function consume(text) {
    const lines = (rest + text).split("\n");
    rest = lines.pop();
    if (rest.length > maxLineBytes) rest = "";
    const now = clock();
    for (const line of lines) tracker.apply(parseLine(line, now));
  }

  function open(target, backfill) {
    const stat = fs.statSync(target);
    file = target; identity = `${stat.dev}:${stat.ino}`; rest = "";
    offset = backfill ? Math.max(0, stat.size - backfillBytes) : 0;
    if (backfill && offset > 0) rest = "\0"; // drop the partial first line
  }

  function readNew() {
    const stat = fs.statSync(file);
    if (`${stat.dev}:${stat.ino}` !== identity || stat.size < offset) { open(file, false); }
    if (stat.size <= offset) return;
    const length = Math.min(stat.size - offset, maxReadBytes);
    const buffer = Buffer.alloc(length);
    const fd = fs.openSync(file, "r");
    try { fs.readSync(fd, buffer, 0, length, offset); } finally { fs.closeSync(fd); }
    offset += length;
    let text = buffer.toString("utf8");
    if (rest === "\0") { const nl = text.indexOf("\n"); text = nl >= 0 ? text.slice(nl + 1) : ""; rest = ""; }
    consume(text);
  }

  // One device card per MiCO issue (see tracker.visible). Each card reports on its own session id;
  // a card that leaves the visible set is sent once more as idle, then dropped.
  const shown = new Map();
  function send(task, state, event, title) {
    onState({ agent_id: "mico", state, event, session_id: task.id, round: task.round || 0,
      session_title: title || "MiCO", session_title_explicit: Boolean(title), headless: true });
  }
  function report() {
    const now = clock();
    const visible = tracker.visible(now);
    const ids = new Set();
    for (const task of visible) {
      ids.add(task.id);
      const title = titles.get(task.issueId, task.workspaceId);
      const key = `${task.state}:${task.event}:${task.round}:${title}`;
      const last = shown.get(task.id);
      if (last && last.key === key && now - last.at < reportEverySeconds * 1000) continue;
      // The status tracker keeps a finished card finished unless the next report
      // is a new-turn signal ("task_started"); send one whenever a card resumes work.
      const resumed = task.state === "working" && (!last || last.state !== "working");
      shown.set(task.id, { key, at: now, title, state: task.state });
      send(task, task.state, resumed ? "mico_task_started" : task.event, title);
    }
    for (const [id, last] of shown) {
      if (ids.has(id)) continue;
      shown.delete(id);
      send({ id }, "idle", "mico_idle", last.title);
    }
  }

  function poll() {
    try {
      const now = clock();
      if (!file || now - lastLookup > 30000) {
        lastLookup = now;
        const target = findLog();
        if (!target) { file = ""; report(); return; }
        if (target !== file) open(target, true);
      }
      readNew();
      report();
      warned = false;
    } catch {
      file = "";
      if (!warned) onUnavailable();
      warned = true;
    }
  }
  poll();
  const timer = setInterval(poll, pollIntervalMs);
  timer.unref?.();
  return { stop() { clearInterval(timer); } };
}

module.exports = { createTitleResolver, createTracker, findDaemonLog, micoCliPath, parseLine, startMicoMonitor };
