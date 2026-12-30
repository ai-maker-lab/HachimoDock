"use strict";
/**
 * [Input] MiCO daemon lifecycle and the followed Windows chat's public reply.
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
const { createHash } = require("node:crypto");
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
      const stat = fs.lstatSync(file);
      if (stat.isFile() && stat.mtimeMs > bestTime) { best = file; bestTime = stat.mtimeMs; }
    } catch {}
  }
  return best;
}

/** `key:value` pairs from the space separated message body. Values never contain spaces here. */
function fields(message) {
  const out = Object.create(null);
  for (const part of message.split(" ")) {
    const at = part.indexOf(":");
    if (at > 0) out[part.slice(0, at)] = part.slice(at + 1);
  }
  return out;
}

function safeId(value) {
  return typeof value === "string" && /^[a-z0-9][a-z0-9_.-]{0,95}$/i.test(value);
}

function safeTitle(value) {
  return typeof value === "string" ? Array.from(value.replace(/[\x00-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g, " ").trim()).slice(0, 120).join("") : "";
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
  if (typeof line !== "string" || Buffer.byteLength(line) > maxLineBytes) return null;
  const quick = /"message"\s*:\s*"(task\.attempt\.[a-z_]+|acp\.prompt\.[a-z_]+|provider\.process\.exited|execenv: )/.exec(line);
  if (!quick) return null;
  let record;
  try { record = JSON.parse(line); } catch { return null; }
  if (!record || typeof record.message !== "string") return null;
  const message = record.message;
  const at = lineTime(record, now);
  if (at > now + 60000) return null;
  if (message.startsWith("execenv: ")) {
    const f = fields(message);
    if (!safeId(f.task_id) || !safeId(f.issue_id) || (f.workspace_id && !safeId(f.workspace_id))) return null;
    // Only a structured issue title is eligible. Never repurpose message text.
    const title = safeTitle(record.issue_title);
    return { kind: "issue", attemptId: f.task_id, issueId: f.issue_id, workspaceId: f.workspace_id || "", at, ...(title && { title }) };
  }
  const name = message.split(" ", 1)[0];
  const event = EVENTS[name];
  if (!Object.hasOwn(EVENTS, name)) return null;
  const f = fields(message);
  const attemptId = f.attempt_id || f.task_id;
  if (!safeId(attemptId)) return null;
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
      if (tasks.size > maxTasks) {
        // A burst of short tasks must not evict a long running attempt.
        const inactive = [...tasks.values()].find(t => t !== task && (t.state !== "working" || !t.at));
        tasks.delete(inactive?.id ?? tasks.keys().next().value);
      }
    }
    return task;
  }
  return {
    apply(item) {
      if (!item) return;
      const task = touch(item.attemptId);
      if (item.kind === "issue") {
        if (task.issueAt > item.at) return;
        task.issueAt = item.at;
        task.issueId = item.issueId;
        task.workspaceId = item.workspaceId || "";
        task.title = item.title || "";
        return;
      }
      // A late "running" line never reopens an attempt that already finished.
      if (item.state === "working" && task.state !== "working") return;
      if (item.at < task.at) return;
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
        const key = task.issueId
          ? (task.workspaceId ? `issue-${task.workspaceId}-${task.issueId}` : `issue-${task.issueId}`)
          : task.id;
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
        out.push({ id: group.id, title: shown.title, issueId: group.issueId, workspaceId: group.workspaceId, state: running.length ? "working" : shown.state,
          event: running.length ? "mico_running" : shown.event, at: shown.at, round: group.attempts.length });
      }
      return out.sort((a, b) => Number(b.state === "working") - Number(a.state === "working") || b.at - a.at).slice(0, maxVisible);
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
    reset(keepIssues = false) {
      for (const [id, task] of tasks) {
        if (!keepIssues || !task.issueId) tasks.delete(id);
        else Object.assign(task, { at: 0, state: "working" });
      }
    },
    size() { return tasks.size; },
  };
}

/** Optional remote lookup. The daemon log alone never authorizes a CLI launch. */
async function micoCliPath(home = os.homedir(), signal) {
  if (process.env.HACHIMODOCK_MICO_TITLES !== "1") return "";
  try {
    const root = process.env.MICO_HOME || path.join(home, ".mico");
    const base = path.join(root, "desktop-cli");
    const meta = path.join(base, "current.json");
    const stat = await fs.promises.lstat(meta);
    if (!stat.isFile() || stat.size > maxLineBytes) return "";
    const { executableSha256: sha } = JSON.parse(await fs.promises.readFile(meta, { encoding: "utf8", signal }));
    if (typeof sha !== "string" || !/^[0-9a-f]{64}$/.test(sha)) return "";
    const file = path.join(base, "versions", sha, process.platform === "win32" ? "mico.exe" : "mico");
    const info = await fs.promises.lstat(file);
    if (!info.isFile() || info.size > 512 * 1024 * 1024) return "";
    const hash = createHash("sha256");
    for await (const chunk of fs.createReadStream(file, { signal })) hash.update(chunk);
    return hash.digest("hex") === sha ? file : "";
  } catch { return ""; }
}

function createTitleResolver({ cli, run = execFile } = {}) {
  const titles = new Map();
  const pending = new Set();
  const controller = new AbortController();
  const { signal } = controller;
  let verified;
  const valid = id => /^[a-f0-9][a-f0-9-]{7,63}$/i.test(id);
  return {
    get(issueId, workspaceId = "") {
      if (!issueId || !valid(issueId) || (workspaceId && !valid(workspaceId)) || signal.aborted) return "";
      const key = workspaceId + ":" + issueId;
      if (titles.has(key)) return titles.get(key);
      if (pending.has(key) || pending.size >= 2) return "";
      pending.add(key);
      function done(error, stdout) {
        pending.delete(key);
        if (signal.aborted) return;
        let title = "";
        if (!error) {
          try { title = safeTitle(JSON.parse(String(stdout)).title); } catch {}
        }
        titles.set(key, title);
        if (titles.size > maxTitles) titles.delete(titles.keys().next().value);
      }
      verified ??= cli === undefined ? micoCliPath(undefined, signal) : Promise.resolve(cli);
      verified.then(file => {
        if (signal.aborted || !file) return done(true);
        const scope = workspaceId ? ["--workspace-id", workspaceId] : [];
        run(file, [...scope, "issue", "get", issueId, "--output", "json"],
          { signal, timeout: 8000, maxBuffer: 512 * 1024, windowsHide: true }, done);
      }).catch(done);
      return "";
    },
    stop() { controller.abort(); titles.clear(); pending.clear(); },
  };
}

function startMicoMonitor({
  onState,
  findLog = findDaemonLog,
  titles = createTitleResolver(),
  onUnavailable = () => {},
  now: clock = Date.now,
  watchChat = process.platform === "win32" && findLog === findDaemonLog,
  canDisplayReply = () => false,
} = {}) {
  const tracker = createTracker();
  const chat = watchChat ? require("./mico-chat-monitor").startWindowsChat({ onState, onUnavailable, canDisplayReply }) : null;
  let file = "";
  let identity = "";
  let offset = 0;
  let rest = Buffer.alloc(0);
  let tail = Buffer.alloc(0);
  let discard = false;
  let lastLookup = -Infinity;
  let warned = false;
  let stopped = false;

  function consume(bytes, now) {
    // Keep raw bytes until a complete record arrives, including split UTF-8.
    let start = 0;
    while (start < bytes.length) {
      const nl = bytes.indexOf(10, start);
      const end = nl < 0 ? bytes.length : nl;
      if (end - start + rest.length > maxLineBytes) discard = true;
      if (!discard) {
        const piece = bytes.subarray(start, end);
        const line = rest.length ? Buffer.concat([rest, piece]) : piece;
        if (nl < 0) rest = Buffer.from(line);
        else tracker.apply(parseLine(line.toString("utf8"), now));
      }
      if (nl < 0) break;
      rest = Buffer.alloc(0);
      discard = false;
      start = nl + 1;
    }
  }

  function readNew(target, now) {
    const stat = fs.lstatSync(target);
    if (!stat.isFile()) throw new Error("MiCO log unavailable");
    const flags = fs.constants.O_RDONLY | (fs.constants.O_NOFOLLOW || 0) | (fs.constants.O_NONBLOCK || 0);
    const fd = fs.openSync(target, flags);
    try {
      const info = fs.fstatSync(fd);
      if (!info.isFile() || info.dev !== stat.dev || info.ino !== stat.ino) throw new Error("MiCO log changed");
      const next = info.dev + ":" + info.ino;
      // A truncate-and-rewrite may have already grown past the previous offset.
      const check = Buffer.alloc(tail.length);
      if (file !== target || identity !== next || info.size < offset ||
          (tail.length && (fs.readSync(fd, check, 0, tail.length, offset - tail.length) !== tail.length || !tail.equals(check)))) {
        tracker.reset(file === target);
        file = target;
        identity = next;
        offset = Math.max(0, info.size - backfillBytes);
        discard = offset > 0;
        rest = tail = Buffer.alloc(0);
      }
      if (info.size <= offset) return;
      const buffer = Buffer.allocUnsafe(Math.min(info.size - offset, maxReadBytes));
      const count = fs.readSync(fd, buffer, 0, buffer.length, offset);
      if (!count) return;
      offset += count;
      const bytes = buffer.subarray(0, count);
      tail = Buffer.from(bytes.subarray(-64));
      consume(bytes, now);
    } finally { fs.closeSync(fd); }
  }

  // One device card per MiCO issue (see tracker.visible). Each card reports on its own session id;
  // a card that leaves the visible set is sent once more as idle, then dropped.
  const shown = new Map();
  function send(task, state, event, title) {
    try {
      onState({ agent_id: "mico", state, event, session_id: task.id, round: task.round || 0,
        session_title: title || "MiCO", session_title_explicit: Boolean(title), headless: true });
    } catch {
      shown.delete(task.id);
      onUnavailable();
    }
  }
  function report() {
    const now = clock();
    const visible = tracker.visible(now);
    const ids = new Set();
    for (const task of visible) {
      ids.add(task.id);
      const title = task.title || titles.get(task.issueId, task.workspaceId);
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
    if (stopped) return;
    const now = clock();
    try {
      let target = file;
      if (!file || now - lastLookup >= 30000) {
        lastLookup = now;
        target = findLog();
      }
      if (target && file && target !== file) { tracker.reset(); report(); }
      if (target) readNew(target, now);
      else { file = ""; tracker.reset(); }
      warned = false;
    } catch {
      file = "";
      tracker.reset();
      if (!warned) onUnavailable();
      warned = true;
    }
    report();
  }
  poll();
  const timer = setInterval(poll, pollIntervalMs);
  timer.unref?.();
  return {
    poll,
    stop() {
      if (stopped) return;
      stopped = true;
      clearInterval(timer);
      chat?.stop();
      titles.stop?.();
      tracker.reset();
      report();
    },
  };
}

module.exports = { createTitleResolver, createTracker, findDaemonLog, micoCliPath, parseLine, startMicoMonitor };
