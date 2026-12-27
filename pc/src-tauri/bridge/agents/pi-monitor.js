"use strict";
/**
 * [Input] Pi coding-agent session logs (`~/.pi/agent/sessions/<project>/<session>.jsonl`, one JSON object per line).
 * [Output] `onState` payloads with `agent_id: "pi"` for the headless bridge.
 * [Pos] Read-only status monitor started by clawd-backend-service/headless-mqtt.js when Pi is followed.
 *
 * Pi has no hook API for external programs; each session appends its entries
 * (session header, messages, compaction) to its own JSONL file. This monitor
 * tails the session files written today, derives one pet state from the
 * newest message, and forwards the token counters of today. Only the state
 * label and counters leave this module; message text is never read out.
 */

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const pollIntervalMs = 1000;
const recentSessionSeconds = 300;
const reportEverySeconds = 25;
const maxFiles = 64;
const maxReadBytes = 1024 * 1024;
const maxLineBytes = 256 * 1024;
const usageKeys = ["totalTokens", "inputTokens", "outputTokens", "cachedInputTokens", "cacheCreationInputTokens"];

/** Directory holding Pi session files, honouring the agent-dir override. */
function sessionsRoot(env = process.env, home = os.homedir()) {
  const override = typeof env.PI_CODING_AGENT_DIR === "string" ? env.PI_CODING_AGENT_DIR.trim() : "";
  return path.join(override || path.join(home, ".pi", "agent"), "sessions");
}

function localDay(ms) {
  const d = new Date(ms);
  return [d.getFullYear(), String(d.getMonth() + 1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
}

function startOfLocalDay(ms) {
  const d = new Date(ms);
  d.setHours(0, 0, 0, 0);
  return d.getTime();
}

function finiteOrZero(value) {
  return Number.isFinite(value) && value > 0 ? value : 0;
}

/** Pi usage uses short keys (`input`, `output`, `cacheRead`, `cacheWrite`, `totalTokens`). */
function parseUsage(raw) {
  if (!raw || typeof raw !== "object") return null;
  const hasCounters = ["totalTokens", "input", "output", "cacheRead", "cacheWrite"]
    .some((key) => Number.isFinite(raw[key]));
  if (!hasCounters) return null;
  const totalTokens = Number.isFinite(raw.totalTokens) ? raw.totalTokens : NaN;
  const sum = finiteOrZero(raw.input) + finiteOrZero(raw.output);
  const total = Number.isFinite(totalTokens) ? totalTokens : sum;
  if (!Number.isFinite(total) || total < 0) return null;
  return {
    totalTokens: total,
    inputTokens: finiteOrZero(raw.input),
    outputTokens: finiteOrZero(raw.output),
    cachedInputTokens: finiteOrZero(raw.cacheRead),
    cacheCreationInputTokens: finiteOrZero(raw.cacheWrite),
  };
}

function entryTime(record, message) {
  const direct = message && Number.isFinite(message.timestamp)
    ? message.timestamp
    : Number.isFinite(record.timestamp) ? record.timestamp : NaN;
  if (Number.isFinite(direct)) return direct;
  const parsed = typeof record.timestamp === "string" ? Date.parse(record.timestamp) : NaN;
  return Number.isFinite(parsed) ? parsed : NaN;
}

/**
 * Parse one session record into a header, an activity, or null.
 * Unknown record types and system messages are ignored so future Pi entries
 * cannot invent states here.
 */
function parseRecord(record) {
  if (!record || typeof record !== "object") return null;
  if (record.type === "session") {
    const sessionId = typeof record.id === "string" ? record.id.trim() : "";
    if (!sessionId) return null;
    const at = entryTime(record, null);
    return {
      kind: "session",
      sessionId,
      cwd: typeof record.cwd === "string" ? record.cwd : "",
      at: Number.isFinite(at) ? at : 0,
    };
  }
  if (record.type === "compaction") {
    const at = entryTime(record, null);
    if (!Number.isFinite(at)) return null;
    return { kind: "activity", at, state: "sweeping", event: "pi_compaction", usage: parseUsage(record.usage) };
  }
  if (record.type !== "message") return null;
  const message = record.message;
  if (!message || typeof message !== "object") return null;
  const at = entryTime(record, message);
  if (!Number.isFinite(at)) return null;
  const role = message.role;
  if (role === "user") {
    return { kind: "activity", at, state: "working", event: "pi_user", usage: null };
  }
  if (role === "toolResult") {
    const failed = message.isError === true;
    return {
      kind: "activity",
      at,
      state: failed ? "error" : "working",
      event: failed ? "pi_tool_failed" : "pi_tool_result",
      usage: null,
    };
  }
  if (role === "assistant") {
    const usage = parseUsage(message.usage);
    if (message.errorMessage || message.stopReason === "error") {
      return { kind: "activity", at, state: "error", event: "pi_error", usage };
    }
    if (message.stopReason === "aborted") {
      return { kind: "activity", at, state: "attention", event: "pi_aborted", usage };
    }
    if (message.stopReason === "toolUse") {
      return { kind: "activity", at, state: "working", event: "pi_tool_call", usage };
    }
    if (message.stopReason === "stop" || message.stopReason === "length") {
      return { kind: "activity", at, state: "attention", event: "pi_done", usage };
    }
    return { kind: "activity", at, state: "speaking", event: "pi_reply", usage };
  }
  return null;
}

/** Session JSONL files written at or after `sinceMs`, newest first. */
function listSessionFiles(root, sinceMs, limit = maxFiles) {
  const out = [];
  const pushFile = (file) => {
    try {
      const stat = fs.statSync(file);
      if (stat.isFile() && stat.mtimeMs >= sinceMs) out.push({ file, mtimeMs: stat.mtimeMs });
    } catch { /* the session may be removed while scanning */ }
  };
  let entries = [];
  try {
    entries = fs.readdirSync(root, { withFileTypes: true });
  } catch {
    return [];
  }
  for (const entry of entries) {
    const full = path.join(root, entry.name);
    if (entry.isDirectory()) {
      let children = [];
      try { children = fs.readdirSync(full, { withFileTypes: true }); } catch { continue; }
      for (const child of children) {
        if (child.isFile() && child.name.endsWith(".jsonl")) pushFile(path.join(full, child.name));
      }
    } else if (entry.isFile() && entry.name.endsWith(".jsonl")) {
      pushFile(full);
    }
  }
  return out.sort((a, b) => b.mtimeMs - a.mtimeMs).slice(0, limit);
}

function createFileState() {
  return {
    sessionId: "",
    cwd: "",
    state: "",
    event: "",
    at: 0,
    size: -1,
    offset: 0,
    rest: "",
    usage: new Map(),
  };
}

function addUsage(usage, dayKey, delta) {
  let day = usage.get(dayKey);
  if (!day) {
    day = { totalTokens: 0, inputTokens: 0, outputTokens: 0, cachedInputTokens: 0, cacheCreationInputTokens: 0 };
    usage.set(dayKey, day);
  }
  for (const key of usageKeys) day[key] += delta[key] || 0;
  for (const key of [...usage.keys()]) {
    if (key < dayKey) usage.delete(key);
  }
}

function consume(state, text, todayKey) {
  const lines = (state.rest + text).split("\n");
  state.rest = lines.pop();
  if (state.rest.length > maxLineBytes) state.rest = "";
  for (const line of lines) {
    const trimmed = line.trim();
    if (!trimmed || trimmed.length > maxLineBytes) continue;
    let record;
    try { record = JSON.parse(trimmed); } catch { continue; }
    const item = parseRecord(record);
    if (!item) continue;
    if (item.kind === "session") {
      state.sessionId = item.sessionId;
      state.cwd = item.cwd;
      continue;
    }
    if (item.at >= state.at) {
      state.at = item.at;
      state.state = item.state;
      state.event = item.event;
    }
    if (item.usage && localDay(item.at) === todayKey) addUsage(state.usage, todayKey, item.usage);
  }
}

/** Read appended bytes of one session file since its last offset. */
function readNew(state, file, todayKey) {
  const stat = fs.statSync(file);
  if (state.size >= 0 && (stat.size < state.size || stat.size < state.offset)) {
    // Rewritten or truncated file: restart from the first line.
    state.state = "";
    state.event = "";
    state.at = 0;
    state.rest = "";
    state.usage.clear();
    state.offset = 0;
  }
  state.size = stat.size;
  while (state.offset < stat.size) {
    const length = Math.min(stat.size - state.offset, maxReadBytes);
    const buffer = Buffer.alloc(length);
    const fd = fs.openSync(file, "r");
    try { fs.readSync(fd, buffer, 0, length, state.offset); } finally { fs.closeSync(fd); }
    state.offset += length;
    consume(state, buffer.toString("utf8"), todayKey);
  }
}

function dailyUsage(files, todayKey) {
  let totals = null;
  for (const state of files.values()) {
    const day = state.usage.get(todayKey);
    if (!day) continue;
    if (!totals) totals = { totalTokens: 0, inputTokens: 0, outputTokens: 0, cachedInputTokens: 0, cacheCreationInputTokens: 0 };
    for (const key of usageKeys) totals[key] += day[key] || 0;
  }
  return totals;
}

function startPiMonitor({
  onState,
  root = sessionsRoot(),
  onUnavailable = () => {},
  now: clock = Date.now,
  intervalMs = pollIntervalMs,
  findFiles = listSessionFiles,
} = {}) {
  const files = new Map();
  let reported = { key: "", state: "", sessionId: "", at: 0 };
  let warned = false;

  function report(nowMs, todayKey) {
    let current = null;
    for (const state of files.values()) {
      if (!state.state || !state.at) continue;
      if (nowMs - state.at > recentSessionSeconds * 1000) continue;
      if (!current || state.at > current.at) current = state;
    }
    const usage = dailyUsage(files, todayKey);
    let next;
    if (current) {
      next = { state: current.state, event: current.event, sessionId: current.sessionId, cwd: current.cwd };
    } else if (reported.state && reported.state !== "idle") {
      next = { state: "idle", event: "pi_idle", sessionId: reported.sessionId, cwd: "" };
    } else {
      next = null;
    }
    const key = next ? `${next.state}|${next.event}|${next.sessionId}|${usage ? usage.totalTokens : 0}` : "";
    if (next) {
      if (key === reported.key && nowMs - reported.at < reportEverySeconds * 1000) return;
    } else if (!reported.state || reported.state === "idle") {
      return;
    }
    reported = { key, state: next ? next.state : "idle", sessionId: next ? next.sessionId : reported.sessionId, at: nowMs };
    const project = next && next.cwd ? path.basename(next.cwd) : "";
    const payload = {
      agent_id: "pi",
      state: reported.state,
      event: next ? next.event : "pi_idle",
      session_id: reported.sessionId,
      session_title: project || "Pi",
      session_title_explicit: false,
      headless: true,
    };
    if (usage) payload.dailyTokenUsage = usage;
    onState(payload);
  }

  function poll() {
    try {
      const nowMs = clock();
      const todayKey = localDay(nowMs);
      const since = Math.min(startOfLocalDay(nowMs), nowMs - recentSessionSeconds * 1000);
      const found = findFiles(root, since);
      const seen = new Set();
      for (const entry of found) {
        seen.add(entry.file);
        let state = files.get(entry.file);
        if (!state) {
          state = createFileState();
          files.set(entry.file, state);
        }
        readNew(state, entry.file, todayKey);
      }
      for (const file of [...files.keys()]) {
        if (!seen.has(file)) files.delete(file);
      }
      report(nowMs, todayKey);
      warned = false;
    } catch {
      if (!warned) onUnavailable();
      warned = true;
    }
  }

  poll();
  const timer = setInterval(poll, intervalMs);
  timer.unref?.();
  return { stop() { clearInterval(timer); } };
}

module.exports = { createFileState, dailyUsage, listSessionFiles, localDay, parseRecord, parseUsage, sessionsRoot, startPiMonitor };
