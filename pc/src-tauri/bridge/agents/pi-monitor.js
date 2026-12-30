"use strict";
// Pi JSONL parsing, path checks, cursors and daily aggregation live in Rust.
// The managed bridge contributes only file-change hints and local event fanout.
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

function sessionsRoot(env = process.env, home = os.homedir()) {
  const dir = env.PI_CODING_AGENT_DIR?.trim() || path.join(home, ".pi", "agent");
  return path.isAbsolute(dir) ? path.join(dir, "sessions") : "";
}

function installed(root) {
  try {
    return !!root && fs.lstatSync(path.dirname(root)).isDirectory() && fs.lstatSync(root).isDirectory();
  } catch { return false; }
}

function startPiMonitor({
  onState, onUsage, onUnavailable = () => {}, root = sessionsRoot(),
  request = process[Symbol.for("hachimi.nativeLog")], watch = fs.watch,
} = {}) {
  if (typeof request !== "function") {
    onUnavailable();
    return { stop() {} };
  }
  let starting = true, stopped = false, pending = false, full = true, warned = false;
  let watcher, timer, refreshAt = 0;
  let dirty = new Set();

  function schedule(delay) {
    if (stopped || pending) return;
    clearTimeout(timer);
    timer = setTimeout(poll, delay);
    timer.unref?.();
  }

  function refreshWatcher() {
    if (!installed(root)) {
      watcher?.close();
      watcher = null;
      return;
    }
    if (watcher) return;
    try {
      watcher = watch(root, { persistent: false, recursive: true }, (_event, name) => {
        if (stopped) return;
        const first = !full && !dirty.size;
        if (typeof name !== "string" || name.length > 512 || dirty.size >= 128) full = true;
        else if (name.endsWith(".jsonl")) dirty.add(name);
        else return;
        // Coalesce bursts without postponing a continuously written session.
        if (first) schedule(60);
      });
      watcher.on("error", () => {
        watcher?.close();
        watcher = null;
        full = true;
        schedule(1000);
      });
    } catch { watcher = null; }
  }

  async function poll() {
    if (stopped || pending) return;
    pending = true;
    try {
      const scan = full || !watcher || Date.now() >= refreshAt;
      if (scan) {
        refreshWatcher();
        refreshAt = Date.now() + 30_000;
      }
      let plan = { kind: "pi", op: starting ? "start" : "poll", full: scan, dirty: scan ? [] : [...dirty] };
      full = false;
      dirty = new Set();
      let result;
      do {
        result = await request(plan);
        if (stopped) return;
        if (!Array.isArray(result?.rows) || typeof result.more !== "boolean") throw Error("invalid Pi projection");
        plan = { kind: "pi", op: "more" };
      } while (result.more);
      starting = false;
      warned = false;
      const dailyTokenUsage = result.usage;
      if (Number.isSafeInteger(dailyTokenUsage?.totalTokens)) {
        // Seed the ledger even when today's sessions have already gone idle.
        // This is cumulative, so the state publication cannot double-count.
        try {
          onUsage?.({ source: "pi", event: result.baseline ? "pi_daily_snapshot" : "pi_usage", dailyTokenUsage });
        } catch { /* Telemetry storage must not block status. */ }
      }
      for (const row of result.rows) {
        onState({ agent_id: "pi", state: row.state, event: row.event,
          session_id: row.session_id, session_title: "Pi", headless: true, dailyTokenUsage });
      }
    } catch {
      if (!stopped && !warned) onUnavailable();
      warned = true;
      starting = true;
    } finally {
      pending = false;
      if (!stopped) schedule(full || dirty.size ? 60 : starting || !watcher ? 2000 : 10_000);
    }
  }

  void poll();
  return {
    stop() {
      if (stopped) return;
      stopped = true;
      clearTimeout(timer);
      watcher?.close();
      void Promise.resolve(request({ kind: "pi", op: "stop" })).catch(() => {});
    },
  };
}

module.exports = { startPiMonitor, sessionsRoot, installed };
