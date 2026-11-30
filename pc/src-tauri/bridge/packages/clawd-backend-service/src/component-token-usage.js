"use strict";
const crypto = require("node:crypto");
const fs = require("node:fs");
const path = require("node:path");

function localDay(ms) {
  const d = new Date(ms);
  return [d.getFullYear(), String(d.getMonth()+1).padStart(2, "0"), String(d.getDate()).padStart(2, "0")].join("-");
}

class ComponentTokenUsage {
  constructor(dir, write) {
    this.file = path.join(dir, "component-usage", "counts.json");
    this.snapshot = path.join(path.dirname(this.file), "snapshot.json");
    this.write = write;
    this.dirty = false;
    try { this.data = JSON.parse(fs.readFileSync(this.file, "utf8")); } catch { this.data = null; }
    this.seeded = new Set();
  }

  observe(event, now = Date.now()) {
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
    // The desktop publishes only sum(today) and the rolling sum, never baselines.
    this.write(this.file, JSON.stringify(this.data));
    const today = Object.values(this.data.agents).reduce((sum, agent) => sum + agent.today, 0);
    this.write(this.snapshot, JSON.stringify({day: this.data.day, today, windows: this.data.windows}));
    this.dirty = false;
  }
}
module.exports = {ComponentTokenUsage, localDay};
