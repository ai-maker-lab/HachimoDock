"use strict";

// The desktop sends a complete, committed selection. An empty list has
// different legacy startup semantics and must never enable every monitor here.
function validMembership(value) {
  if (!value || typeof value !== "object" || Object.keys(value).length !== 3) return false;
  const { enabledAgents, selectedAgentId, antigravityEnabled } = value;
  return Array.isArray(enabledAgents) && enabledAgents.length >= 1 && enabledAgents.length <= 3
    && enabledAgents.every(id => typeof id === "string" && /^[a-z0-9][a-z0-9-]{0,63}$/.test(id))
    && new Set(enabledAgents).size === enabledAgents.length
    && enabledAgents.includes(selectedAgentId)
    && typeof antigravityEnabled === "boolean"
    && (!antigravityEnabled || enabledAgents.includes("antigravity"));
}

// A launch is not proof of readiness. Each attempt owns its callbacks, so a
// delayed exit or hook result can never retire a replacement or a newer plan.
const HOOKS = {
  syncLegacyHooks: "claude", syncWorkBuddy: "workbuddy", syncCursor: "cursor",
  syncKiro: "kiro", syncTrae: "trae", syncQoder: "qoder", syncMiMoCode: "mimocode",
};
const HOOK_AGENT = {
  syncLegacyHooks: "claude-code", syncCursor: "cursor-agent",
};
const RETRY_MS = [250, 1000, 4000, 15000];
const STABLE_MS = 60000;
const START_TIMEOUT_MS = 25000; // Native log startup has a 17s fallback.

function createMonitorSet(start, installHooks, warn, clock = { setTimeout, clearTimeout, now: Date.now }) {
  const owners = new Map();
  let closed = false;
  const current = owner => !closed && owners.get(owner.id) === owner;
  function schedule(owner, delay, action) {
    clock.clearTimeout(owner.timer);
    owner.timer = clock.setTimeout(() => { if (current(owner)) action(); }, delay);
    owner.timer?.unref?.();
  }
  function retire(owner) {
    owners.delete(owner.id);
    clock.clearTimeout(owner.timer);
    try {
      Promise.resolve(owner.monitor?.stop()).catch(() => warn(owner.id));
    } catch {
      warn(owner.id);
    }
  }
  function begin(id, previous) {
    const owner = { id, attempts: previous?.attempts || 0, phase: "starting",
      updatedAt: clock.now(), lastHealthyAt: previous?.lastHealthyAt || 0 };
    owners.set(id, owner);
    return owner;
  }
  function ready(owner) {
    if (!current(owner) || owner.phase !== "starting") return;
    clock.clearTimeout(owner.timer);
    owner.phase = "healthy";
    owner.lastHealthyAt = owner.updatedAt = clock.now();
  }
  function failed(owner) {
    if (!current(owner)) return;
    if (owner.phase === "healthy" && clock.now() - owner.lastHealthyAt >= STABLE_MS) owner.attempts = 0;
    retire(owner);
    warn(owner.id);
    const pending = begin(owner.id, owner);
    const delay = RETRY_MS[pending.attempts++];
    pending.phase = delay === undefined ? "failed" : "retrying";
    if (delay !== undefined) schedule(pending, delay, () => {
      const next = begin(owner.id, pending);
      if (Object.hasOwn(HOOKS, next.id)) launchHooks([next]);
      else launchMonitor(next);
    });
  }
  function launchMonitor(owner, startup = false) {
    const { id } = owner;
    const guard = handler => (...args) => { if (current(owner)) return handler(...args); };
    guard.waitForReady = () => {
      owner.async = true;
      schedule(owner, START_TIMEOUT_MS, () => failed(owner));
    };
    guard.ready = () => ready(owner);
    guard.failed = () => failed(owner);
    try {
      owner.monitor = start[id](guard);
      if (!owner.monitor?.stop) throw new Error("monitor unavailable");
      if (!owner.async) ready(owner);
      return true;
    } catch (error) {
      if (startup && id === "openclaw") throw error;
      failed(owner);
      return false;
    }
  }
  function launchHooks(batch) {
    if (!batch.length) return true;
    // All flags must be explicit: syncHooks defaults legacy hooks to enabled.
    const flags = Object.fromEntries(Object.keys(HOOKS).map(key => [key, batch.some(o => o.id === key)]));
    let worker;
    try {
      worker = installHooks(flags);
    } catch {
      for (const owner of batch) failed(owner);
      return false;
    }
    let done = false;
    const finish = results => {
      if (done) return;
      done = true;
      for (const owner of batch) {
        const result = Array.isArray(results) && results.find(item => item?.name === HOOKS[owner.id]);
        // Kiro also reports skipped=true on an already registered, unchanged hook.
        const unavailable = result?.result?.skipped === true && result.result.reason;
        if (!result || result.error || unavailable) failed(owner);
        else ready(owner);
      }
    };
    worker.once("message", finish);
    worker.once("error", () => finish(null));
    worker.once("exit", () => finish(null));
    for (const owner of batch) schedule(owner, START_TIMEOUT_MS, () => {
      if (done) return;
      finish(null);
      worker.terminate().catch(() => {});
    });
    return true;
  }
  function health() {
    const entries = [...owners.values()].map(({ id, phase, updatedAt, lastHealthyAt }) =>
      ({ id, agentId: HOOK_AGENT[id] || HOOKS[id] || id, phase, updatedAt, lastHealthyAt }));
    return { ready: !closed && entries.every(item => item.phase === "healthy"), entries };
  }
  // After the bounded retries an explicit later refresh can re-arm an
  // exhausted adapter, but repeated profile writes cannot create a hot loop.
  function missing(id) {
    const old = owners.get(id);
    if (old?.phase === "failed" && clock.now() - old.updatedAt >= STABLE_MS) retire(old);
    return !owners.has(id);
  }
  return {
    health,
    apply(plan, startup = false) {
      if (closed) throw new Error("bridge stopped");
      for (const owner of owners.values()) {
        if (!plan.monitors[owner.id] && !plan.hooks[owner.id]) retire(owner);
      }
      const added = Object.keys(HOOKS).filter(id => plan.hooks[id] && missing(id)).map(id => begin(id));
      let failure = !launchHooks(added);
      for (const [id, enabled] of Object.entries(plan.monitors)) {
        if (!enabled) continue;
        if (missing(id)) {
          if (!launchMonitor(begin(id), startup)) failure = true;
        } else if (["retrying", "failed"].includes(owners.get(id).phase)) failure = true;
      }
      if (failure && !startup) throw new Error("follow monitor unavailable");
      return health();
    },
    stop() {
      closed = true;
      for (const owner of owners.values()) retire(owner);
    },
  };
}

module.exports = { validMembership, createMonitorSet };
