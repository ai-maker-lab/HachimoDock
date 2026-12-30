"use strict";
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

function localDay(ms) {
  const d = new Date(ms);
  return [d.getFullYear(), String(d.getMonth()+1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
}

function readUsageFile(file, maxBytes) {
  const meta = fs.lstatSync(file, {throwIfNoEntry:false});
  if (!meta) return null;
  if (!meta.isFile() || meta.nlink !== 1 || meta.size > maxBytes
    || (typeof process.geteuid === "function" && meta.uid !== process.geteuid())) {
    throw new Error("Invalid usage file");
  }
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

function ownDirectory(dir) {
  const meta = fs.lstatSync(dir, {throwIfNoEntry:false});
  return !meta || (meta.isDirectory() && (typeof process.geteuid !== "function"
    || (meta.uid === process.geteuid() && !(meta.mode & 0o022))));
}

function isPublicSummary(value) {
  return value && typeof value.day === "string" && /^\d{4}-\d{2}-\d{2}$/.test(value.day)
    && Number.isSafeInteger(value.today) && value.today >= 0
    && value.windows && typeof value.windows === "object" && !Array.isArray(value.windows)
    && Object.entries(value.windows).every(([time, count]) =>
      /^\d+$/.test(time) && Number.isSafeInteger(count) && count >= 0)
    && Object.keys(value).length === 3;
}

class ComponentTokenUsage {
  constructor(dir, write, { nativeSummary = false } = {}) {
    this.file = path.join(dir, "component-usage", "counts.json");
    this.snapshot = path.join(path.dirname(this.file), "snapshot.json");
    this.write = write;
    this.nativeSummary = nativeSummary;
    this.retiredSnapshot = false;
    this.dirty = false;
    try {
      this.blocked = !ownDirectory(dir) || !ownDirectory(path.dirname(this.file));
      if (!this.blocked) this.data = readUsageFile(this.file, 16 * 1024 * 1024);
    } catch {
      // Never replace an untrusted or oversized ledger with partial totals.
      this.blocked = true;
    }
    this.seeded = new Set();
    // An unchanged first observation may be a replay. Reconcile a mode
    // switch on startup instead of waiting for the next billable turn.
    if (this.data?.agents && this.data?.windows) {
      try { this.publishSummary(true); } catch { this.dirty = true; }
    }
  }

  observe(event, now = Date.now()) {
    if (this.blocked) return;
    if (this.dirty) this.persist();
    if (event.reason === "heartbeat") return;
    const daily = event.dailyTokenUsage?.totalTokens;
    const count = daily ?? event.tokenUsage?.totalTokens;
    const source = event.source;
    if (!Number.isSafeInteger(count) || count < 0 || typeof source !== "string" || !/^[a-z][a-z0-9-]{0,46}$/.test(source)) return;
    const day = localDay(now);
    if (this.data?.day !== day) {
      // Carry cumulative baselines across midnight, so the first new-day
      // observation cannot count a replayed turn or lose its incremental use.
      const agents = {};
      for (const [name, old] of Object.entries(this.data?.agents || {})) {
        const retained = Object.fromEntries(Object.entries(old.baselines || {}).filter(
          ([, sample]) => sample.day === this.data.day
        ));
        if (Object.keys(retained).length) agents[name] = {today: 0, baselines: retained};
      }
      this.data = {day, agents, windows: this.data?.windows || {}};
      this.dirty = true;
      this.seeded.clear();
    }
    if (Object.hasOwn(Object.prototype, source)) return;
    const state = this.data.agents[source] ??= {today: 0, baselines: {}};
    let increase = 0;
    if (daily != null) {
      const first = !this.seeded.has(source);
      this.seeded.add(source);
      const total = Math.max(state.hasDaily ? state.today : 0, count);
      increase = first || /daily.*snapshot/.test(event.event || "") ? 0 : Math.max(0, total - state.today);
      if (state.hasDaily && state.today === total) return;
      state.today = total;
      state.hasDaily = true;
      state.baselines = {};
    } else {
      if (state.hasDaily) return;
      const id = event.runId || event.sessionId || event.sessionKey;
      if (!id) return;
      const key = crypto.createHash("sha256").update(String(id)).digest("hex");
      const sample = state.baselines[key];
      const prior = sample?.count;
      if (prior === count) { if (this.dirty) this.persist(); return; }
      // A first cumulative sample can include use before today. Only an
      // explicitly identified new turn can be counted from zero.
      increase = prior == null ? (event.runId ? count : 0) : Math.max(0, count - prior);
      if (prior != null && count < prior) return;
      if (prior == null && Object.keys(state.baselines).length >= 4096) return;
      state.baselines[key] = {count, day};
      state.today += increase;
    }
    const second = Math.floor(now / 1000);
    for (const time of Object.keys(this.data.windows)) if (+time <= second-60) delete this.data.windows[time];
    if (increase) this.data.windows[second] = (this.data.windows[second] || 0) + increase;
    this.dirty = true;
    this.persist();
  }

  persist() {
    fs.mkdirSync(path.dirname(this.file), {recursive:true, mode:0o700});
    this.write(this.file, JSON.stringify(this.data));
    this.publishSummary(false);
    this.dirty = false;
  }

  publishSummary(restoring) {
    if (this.nativeSummary) {
      // The desktop projects the committed ledger on demand. Never delete
      // a snapshot-only installation, or follow a link to an unknown file.
      if (!this.retiredSnapshot) {
        try {
          const old = readUsageFile(this.snapshot, 4096);
          if (isPublicSummary(old)) fs.unlinkSync(this.snapshot);
        } catch { /* Unknown files do not block the authoritative ledger. */ }
        this.retiredSnapshot = true;
      }
      return;
    }
    const today = Object.values(this.data.agents).reduce((sum, agent) => sum + agent.today, 0);
    const summary = {day: this.data.day, today, windows: this.data.windows};
    if (!isPublicSummary(summary)) return;
    const encoded = JSON.stringify(summary);
    if (restoring && JSON.stringify(readUsageFile(this.snapshot, 4096)) === encoded) return;
    this.write(this.snapshot, encoded);
  }
}
module.exports = {ComponentTokenUsage, localDay};
