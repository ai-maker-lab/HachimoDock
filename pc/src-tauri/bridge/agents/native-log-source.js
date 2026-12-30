"use strict";

// Managed Bridge only. A single request at a time per agent keeps status
// transitions in file order and bounds the amount of material on the pipe.
const path = require("node:path");

class NativeLogSource {
  constructor(kind, monitor, request, onFailure) {
    this.kind = kind;
    this.codex = kind === "codex";
    this.antigravity = kind === "antigravity";
    this.monitor = monitor;
    this.request = request;
    this.onFailure = onFailure;
    this.root = path.resolve(this.antigravity ? monitor.brainDir
      : this.codex ? monitor.config.SESSION_DIR : monitor.projectsRoot());
  }

  async start() {
    if (this.codex) this.monitor.refreshRootWatcher();
    else if (!this.antigravity) this.monitor.watchProjects();
    await this.poll(true);
    if (this.stopped) return;
    this.timer = setInterval(() => {
      if (!this.pending) this.poll(false).catch(this.onFailure);
    }, this.antigravity ? this.monitor.pollIntervalMs : this.monitor.config.POLL_INTERVAL_MS);
    this.timer.unref?.();
  }

  stop() {
    this.stopped = true;
    clearInterval(this.timer);
    this.monitor.stop();
    this.current = null;
  }

  plan(start) {
    const monitor = this.monitor;
    if (this.antigravity) {
      const now = monitor.now();
      return start ? { kind: this.kind, op: "start", root: this.root, now }
        : { kind: this.kind, op: "poll", now };
    }
    const now = new Date();
    const day = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    const tomorrow = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1).getTime();
    const plan = { kind: this.kind, op: start ? "start" : "poll", day, tomorrow };
    if (start) plan.root = this.root;
    if (!this.codex) {
      plan.full = start || !monitor.watcher || !monitor.discovery || now >= monitor.discovery.expires;
      if (plan.full) monitor.discovery = { expires: now.getTime() + 10000 };
      return plan;
    }
    plan.recent = start || now - monitor.lastDiscoveryAt >= monitor.discoveryIntervalMs();
    plan.full = start || (plan.recent && now - monitor.lastTreeDiscoveryAt >= monitor.treeDiscoveryIntervalMs());
    const dirs = monitor.getSessionDirs();
    plan.dirs = (plan.recent ? dirs : dirs.slice(0, 1)).map(dir => path.relative(this.root, dir));
    plan.dirty = [];
    let bytes = 0;
    for (const file of monitor.dirtyFiles) {
      const name = path.relative(this.root, file);
      if ((bytes += Buffer.byteLength(JSON.stringify(name)) + 1) > 256 * 1024) break;
      monitor.dirtyFiles.delete(file);
      plan.dirty.push(name);
    }
    if (plan.full) monitor.lastTreeDiscoveryAt = now.getTime();
    if (plan.recent) monitor.lastDiscoveryAt = now.getTime();
    return plan;
  }

  async poll(start = false) {
    if (this.stopped || this.pending) return;
    this.pending = true;
    try {
      const plan = this.plan(start);
      let request = plan;
      do {
        const result = await this.request(request);
        if (this.stopped) return;
        if (!Array.isArray(result?.rows) || typeof result.more !== "boolean") throw Error("invalid native log response");
        for (const row of result.rows) this.consume(row, start, plan.now);
        if (!result.more) break;
        request = { op: "more", kind: this.kind };
      } while (!this.stopped);
      if (this.current) throw Error("incomplete native log response");
      const monitor = this.monitor;
      if (this.antigravity) {
        monitor.finishPoll(plan.now);
      } else if (this.codex) {
        if (start) {
          if (this.snapshot) monitor.emitDailyTokenSnapshot(this.snapshot.sessionId, this.snapshot.tokenUsage);
          this.snapshot = null;
          monitor.bootstrapDesktopLogState();
        } else {
          monitor.pollDesktopLogState();
        }
        if (plan.recent) {
          monitor.refreshRootWatcher();
          monitor.refreshDirectoryWatchers();
        }
      } else {
        if (start) {
          const seeded = [...monitor.tracked.values()].find(entry => entry.dailyTokenUsage);
          if (seeded) monitor.emitDailyTokenSnapshot(seeded);
        }
        monitor.pollProcessState();
      }
    } finally {
      this.pending = false;
    }
  }

  consume(row, start, now) {
    const m = this.monitor;
    if (this.antigravity) {
      if (row.op !== "transcript" || typeof row.id !== "string" || !/^[A-Za-z0-9_-]{1,127}$/.test(row.id)
          || !Array.isArray(row.events) || typeof row.history !== "boolean") throw Error("invalid transcript");
      m.consumeProjected(row.id, row.events, start || row.history, now ?? m.now());
      return;
    }
    if (row.op === "file" || row.op === "drop") {
      if (this.current || typeof row.key !== "string" || path.isAbsolute(row.key)
          || row.key.split(/[\\/]/).some(part => !part || part === ".." || part === ".")) {
        throw Error("invalid log cursor");
      }
      const file = path.join(this.root, row.key);
      if (row.op === "drop") {
        m.tracked.delete(file);
        return;
      }
      const name = path.basename(file);
      const id = this.codex ? m.extractSessionId(name) : name;
      if (!id) throw Error("invalid log identity");
      const entry = row.reset ? m.createEntry(id, 0, false) : m.tracked.get(file);
      if (!entry) throw Error("missing log cursor");
      if (!row.dailyOnly) m.tracked.set(file, entry);
      if (row.restore) entry.suppressEmit = true;
      this.current = { file, entry, restore: row.restore, dailyOnly: row.dailyOnly,
        modified: row.modified, daily: row.daily ? [] : null };
    } else if (row.op !== "continue" || !this.current) {
      throw Error("unexpected native log page");
    }
    const { file, entry, restore, dailyOnly, modified, daily } = this.current;
    for (const [history, includeDaily, obj] of row.events) {
      if (includeDaily && daily) daily.push(obj);
      if (dailyOnly) continue;
      if (history) m.seedUsageRecord(obj, entry);
      else m.processRecord(obj, entry, true);
    }
    if (!row.last) return;
    entry.offset = row.offset;
    if (restore) {
      entry.suppressEmit = false;
      m.publishRestoredEntry(entry);
    }
    if (daily) {
      const seeded = m.seedDailyRecords(file, entry.sessionId, modified, daily);
      if (!this.snapshot && seeded) this.snapshot = seeded;
    }
    if (row.seeded && !start && entry.dailyTokenUsage) m.emitDailyTokenSnapshot(entry);
    this.current = null;
  }
}

module.exports = { NativeLogSource };
