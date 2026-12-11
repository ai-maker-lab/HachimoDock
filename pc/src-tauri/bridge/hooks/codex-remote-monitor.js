#!/usr/bin/env node
// Codex CLI JSONL log monitor — standalone remote version
// Polls ~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl for state changes
// and POSTs them via HTTP to the local Clawd desktop pet (through SSH tunnel).
//
// Zero external dependencies — Node.js built-ins + ./server-config.js only.
//
// Usage:
//   node codex-remote-monitor.js            # run as long-lived daemon
//   node codex-remote-monitor.js --once     # single scan then exit (debug)
//   node codex-remote-monitor.js --port 23334  # custom server port
//
// Designed to keep running even when the SSH tunnel is down — failed POSTs
// are silently ignored, and the monitor resumes syncing as soon as the
// tunnel comes back up.

const fs = require("fs");
const path = require("path");
const os = require("os");
const { postStateToRunningServer, readHostPrefix } = require("./server-config");

// ── Inline config from agents/codex.js (zero-dependency requirement) ──

const SESSION_DIR = path.join(os.homedir(), ".codex", "sessions");
const POLL_INTERVAL_MS = 1500;
const STALE_TIMEOUT_MS = 300000;
const CHUNK_BYTES = 64 * 1024;
const MAX_READ_BYTES = 512 * 1024;
const INITIAL_TAIL_BYTES = 512 * 1024;
const MAX_LINE_BYTES = 2 * 1024 * 1024;
const HEADER_PEEK_BYTES = 8 * 1024;

// JSONL record type[:subtype] → pet state
// ⚠️ Duplicated from agents/codex.js logEventMap (zero-dep requirement) — keep in sync
const LOG_EVENT_MAP = {
  "session_meta": "idle",
  "event_msg:task_started": "working",
  "event_msg:user_message": "working",
  "event_msg:agent_message": "speaking",
  "response_item:function_call": "working",
  "response_item:custom_tool_call": "working",
  "response_item:web_search_call": "working",
  "event_msg:task_complete": "attention",
  "event_msg:context_compacted": "sweeping",
  "event_msg:turn_aborted": "idle",
};

// ── Core polling logic (mirrors agents/codex-log-monitor.js) ──

function getSessionDirs(sessionDir = SESSION_DIR, nowMs = Date.now()) {
  const dirs = [];
  const now = new Date(nowMs);
  for (let daysAgo = 0; daysAgo <= 1; daysAgo++) {
    const d = new Date(now);
    d.setDate(d.getDate() - daysAgo);
    const yyyy = d.getFullYear();
    const mm = String(d.getMonth() + 1).padStart(2, "0");
    const dd = String(d.getDate()).padStart(2, "0");
    dirs.push(path.join(sessionDir, String(yyyy), mm, dd));
  }
  return dirs;
}

function extractSessionId(fileName) {
  // rollout-2026-03-25T15-10-51-019d23d4-f1a9-7633-b9c7-758327137228.jsonl
  const base = fileName.replace(".jsonl", "");
  const parts = base.split("-");
  if (parts.length < 10) return null;
  return parts.slice(-5).join("-");
}

function readNumber(value) {
  return typeof value === "number" && Number.isFinite(value) ? value : undefined;
}

function extractTokenUsage(payload) {
  if (!payload || typeof payload !== "object" || payload.type !== "token_count") return null;
  const info = payload.info && typeof payload.info === "object" ? payload.info : null;
  const total = info && info.total_token_usage && typeof info.total_token_usage === "object"
    ? info.total_token_usage
    : null;
  const last = info && info.last_token_usage && typeof info.last_token_usage === "object"
    ? info.last_token_usage
    : null;
  const out = {
    inputTokens: readNumber(total && total.input_tokens),
    outputTokens: readNumber(total && total.output_tokens),
    cachedInputTokens: readNumber(total && total.cached_input_tokens),
    reasoningOutputTokens: readNumber(total && total.reasoning_output_tokens),
    totalTokens: readNumber(total && total.total_tokens),
    lastInputTokens: readNumber(last && last.input_tokens),
    lastOutputTokens: readNumber(last && last.output_tokens),
    lastCachedInputTokens: readNumber(last && last.cached_input_tokens),
    lastReasoningOutputTokens: readNumber(last && last.reasoning_output_tokens),
    lastTotalTokens: readNumber(last && last.total_tokens),
    modelContextWindow: readNumber(info && info.model_context_window),
  };
  const hasAny = Object.values(out).some((value) => Number.isFinite(value));
  return hasAny ? out : null;
}

function createCodexRemoteMonitor(options = {}) {
  const sessionDir = options.sessionDir || SESSION_DIR;
  const preferredPort = options.preferredPort;
  const hostPrefix = options.hostPrefix !== undefined ? options.hostPrefix : readHostPrefix();
  const now = typeof options.now === "function" ? options.now : () => Date.now();
  const staleTimeoutMs = Number.isFinite(options.staleTimeoutMs) ? options.staleTimeoutMs : STALE_TIMEOUT_MS;
  const initialTailBytes = Number.isFinite(options.initialTailBytes) ? options.initialTailBytes : INITIAL_TAIL_BYTES;
  const maxReadBytes = Number.isFinite(options.maxReadBytes) ? options.maxReadBytes : MAX_READ_BYTES;
  const maxLineBytes = Number.isFinite(options.maxLineBytes) ? options.maxLineBytes : MAX_LINE_BYTES;
  const fsImpl = options.fs || fs;

  const postState = typeof options.postState === "function"
    ? options.postState
    : (sessionId, state, event, cwd, tokenUsage) => {
        const body = JSON.stringify({
          state,
          session_id: sessionId,
          event,
          agent_id: "codex",
          cwd: cwd || "",
          token_usage: tokenUsage || undefined,
          host: hostPrefix,
        });
        postStateToRunningServer(
          body,
          { timeoutMs: 750, preferredPort },
          () => {} // fire and forget — tunnel may be down
        );
      };

  // Map<filePath, { offset, fileId, sessionId, cwd, lastEventTime, lastState, partial, dropFirstLine, isNew, staleNotified, tokenUsage }>
  const tracked = new Map();

  function peekInitialCwd(fd) {
    try {
      const header = Buffer.allocUnsafe(HEADER_PEEK_BYTES);
      const n = fsImpl.readSync(fd, header, 0, header.length, 0);
      if (!n) return "";
      const slice = header.subarray(0, n);
      const nl = slice.indexOf(0x0a);
      const firstLine = (nl >= 0 ? slice.subarray(0, nl) : slice).toString("utf8").trim();
      if (!firstLine) return "";
      const obj = JSON.parse(firstLine);
      if (obj && obj.type === "session_meta" && obj.payload && typeof obj.payload.cwd === "string") {
        return obj.payload.cwd;
      }
    } catch {}
    return "";
  }

  function processLine(line, entry) {
    let obj;
    try {
      obj = JSON.parse(line);
    } catch {
      return;
    }

    const type = obj.type;
    const payload = obj.payload;
    const subtype =
      payload && typeof payload === "object" ? payload.type || "" : "";
    const key = subtype ? type + ":" + subtype : type;

    // Extract CWD from session_meta
    if (type === "session_meta" && payload) {
      entry.cwd = payload.cwd || "";
    }

    if (key === "event_msg:token_count") {
      const tokenUsage = extractTokenUsage(payload);
      if (!tokenUsage) return;
      entry.tokenUsage = tokenUsage;
      entry.lastEventTime = now();
      entry.staleNotified = false;
      postState(entry.sessionId, entry.lastState || "idle", key, entry.cwd, entry.tokenUsage);
      return;
    }

    const state = LOG_EVENT_MAP[key];
    if (state === undefined || state === null) return;

    // Avoid spamming same state
    if (state === entry.lastState && (state === "working" || state === "speaking")) return;
    entry.lastState = state;
    entry.lastEventTime = now();
    entry.staleNotified = false;

    postState(entry.sessionId, state, key, entry.cwd, entry.tokenUsage);
  }

  function pollFile(filePath, fileName) {
    let stat;
    try {
      stat = fsImpl.statSync(filePath);
    } catch {
      return;
    }

    let entry = tracked.get(filePath);
    if (!entry) {
      const sessionId = extractSessionId(fileName);
      if (!sessionId) return;
      entry = {
        offset: 0,
        fileId: "",
        sessionId: "codex:" + sessionId,
        cwd: "",
        lastEventTime: now(),
        lastState: null,
        partial: null,
        dropFirstLine: false,
        isNew: true,
        staleNotified: false,
        tokenUsage: null,
      };
      tracked.set(filePath, entry);
    }

    const fileId = `${stat.dev}:${stat.ino}`;
    const replaced = Boolean(entry.fileId && (entry.fileId !== fileId || stat.size < entry.offset));
    if (!entry.isNew && !replaced && stat.size <= entry.offset) return;

    const lines = [];
    let fd;
    try {
      fd = fsImpl.openSync(filePath, "r");
      const liveStat = typeof fsImpl.fstatSync === "function" ? fsImpl.fstatSync(fd) : stat;
      const liveId = `${liveStat.dev}:${liveStat.ino}`;
      if (entry.fileId && (entry.fileId !== liveId || liveStat.size < entry.offset)) {
        entry.offset = 0;
        entry.partial = null;
        entry.dropFirstLine = false;
        entry.staleNotified = false;
      }
      entry.fileId = liveId;

      if (entry.isNew) {
        entry.isNew = false;
        if (liveStat.size > initialTailBytes) {
          if (!entry.cwd) entry.cwd = peekInitialCwd(fd);
          entry.offset = liveStat.size - initialTailBytes;
          entry.dropFirstLine = true;
          entry.partial = null;
        }
      }

      if (liveStat.size <= entry.offset) return;

      const endOffset = Math.min(liveStat.size, entry.offset + maxReadBytes);
      const scratch = Buffer.allocUnsafe(Math.min(CHUNK_BYTES, endOffset - entry.offset));
      while (entry.offset < endOffset) {
        const toRead = Math.min(scratch.length, endOffset - entry.offset);
        const bytesRead = fsImpl.readSync(fd, scratch, 0, toRead, entry.offset);
        if (!bytesRead) break;
        entry.offset += bytesRead;
        const chunk = scratch.subarray(0, bytesRead);
        let start = 0;
        while (start < bytesRead) {
          const nl = chunk.indexOf(0x0a, start);
          const stop = nl < 0 ? bytesRead : nl;
          const part = chunk.subarray(start, stop);
          const prevLen = entry.partial ? entry.partial.length : 0;
          if (!entry.dropFirstLine && prevLen + part.length > maxLineBytes) {
            entry.dropFirstLine = true;
            entry.partial = null;
          }
          if (nl < 0) {
            if (!entry.dropFirstLine && part.length > 0) {
              entry.partial = entry.partial
                ? Buffer.concat([entry.partial, Buffer.from(part)])
                : Buffer.from(part);
            }
            break;
          }
          if (!entry.dropFirstLine) {
            const full = entry.partial ? Buffer.concat([entry.partial, part]) : part;
            const text = full.toString("utf8").trim();
            if (text) lines.push(text);
          }
          entry.dropFirstLine = false;
          entry.partial = null;
          start = nl + 1;
        }
      }
    } catch {
      return;
    } finally {
      if (fd !== undefined) {
        try { fsImpl.closeSync(fd); } catch {}
      }
    }

    for (const line of lines) {
      processLine(line, entry);
    }
  }

  function cleanStaleFiles() {
    const currentNow = now();
    for (const [filePath, entry] of tracked) {
      let exists = true;
      try {
        fsImpl.statSync(filePath);
      } catch (err) {
        if (err && err.code === "ENOENT") exists = false;
      }
      if (!exists) {
        if (!entry.staleNotified) {
          postState(entry.sessionId, "sleeping", "stale-cleanup", entry.cwd, entry.tokenUsage);
        }
        tracked.delete(filePath);
        continue;
      }
      if (!entry.staleNotified && currentNow - entry.lastEventTime > staleTimeoutMs) {
        // Emit "sleeping" once without deleting the tracked offset so resumed
        // sessions never re-read 100 MB+ rollout history from byte 0.
        postState(entry.sessionId, "sleeping", "stale-cleanup", entry.cwd, entry.tokenUsage);
        entry.staleNotified = true;
        entry.lastState = "sleeping";
      }
    }
  }

  function poll() {
    const currentNow = now();
    const dirs = getSessionDirs(sessionDir, currentNow);
    for (const dir of dirs) {
      let files;
      try {
        files = fsImpl.readdirSync(dir);
      } catch {
        continue;
      }
      for (const file of files) {
        if (!file.startsWith("rollout-") || !file.endsWith(".jsonl")) continue;
        const filePath = path.join(dir, file);
        if (!tracked.has(filePath)) {
          try {
            const mtime = fsImpl.statSync(filePath).mtimeMs;
            if (currentNow - mtime > 120000) continue;
          } catch { continue; }
        }
        pollFile(filePath, file);
      }
    }
    cleanStaleFiles();
  }

  return {
    tracked,
    poll,
    pollFile,
    cleanStaleFiles,
  };
}

// ── Main ──

if (require.main === module) {
  const args = process.argv.slice(2);
  const onceMode = args.includes("--once");
  const portIndex = args.indexOf("--port");
  const preferredPort = portIndex >= 0 ? parseInt(args[portIndex + 1], 10) : undefined;
  const monitor = createCodexRemoteMonitor({ preferredPort });

  console.log(`Clawd Codex remote monitor started`);
  console.log(`  Session dir: ${SESSION_DIR}`);
  console.log(`  Poll interval: ${POLL_INTERVAL_MS}ms`);
  if (preferredPort) console.log(`  Preferred port: ${preferredPort}`);
  console.log(`  Press Ctrl+C to stop\n`);

  monitor.poll();

  if (!onceMode) {
    const interval = setInterval(() => monitor.poll(), POLL_INTERVAL_MS);

    process.on("SIGINT", () => {
      clearInterval(interval);
      console.log("\nStopped.");
      process.exit(0);
    });
    process.on("SIGTERM", () => {
      clearInterval(interval);
      process.exit(0);
    });
  }
}

module.exports = {
  CHUNK_BYTES,
  INITIAL_TAIL_BYTES,
  MAX_LINE_BYTES,
  MAX_READ_BYTES,
  STALE_TIMEOUT_MS,
  createCodexRemoteMonitor,
  extractSessionId,
  extractTokenUsage,
  getSessionDirs,
};
