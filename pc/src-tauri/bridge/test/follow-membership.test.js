"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");
const { createMonitorSet } = require("../packages/clawd-backend-service/src/follow-membership");

function fixture() {
  let now = 100000;
  const timers = new Set(), workers = [], hooks = [], events = [];
  const clock = {
    now: () => now,
    setTimeout(fn, ms) { const job = { fn, at: now + ms }; timers.add(job); return job; },
    clearTimeout(job) { timers.delete(job); },
    advance(ms) {
      now += ms;
      for (const job of [...timers]) if (job.at <= now && timers.delete(job)) job.fn();
    },
  };
  const set = createMonitorSet({
    antigravity(guard) {
      guard.waitForReady();
      const worker = { guard, onState: guard(value => events.push(value)), stop() { this.stopped = true; } };
      workers.push(worker);
      return worker;
    },
  }, flags => {
    const worker = Object.assign(new EventEmitter(), { flags, terminate: async () => {} });
    hooks.push(worker);
    return worker;
  }, () => {}, clock);
  return { set, workers, hooks, events, timers, clock };
}
const plan = { monitors: { antigravity: true }, hooks: { syncWorkBuddy: true, syncTrae: true } };

test("failed WorkBuddy setup and failed log worker retry only themselves, once per attempt", () => {
  const { set, workers, hooks, events, timers, clock } = fixture();
  assert.equal(set.apply(plan).ready, false);
  hooks[0].emit("message", [{ name: "workbuddy", error: "locked" }, { name: "trae", result: {} }]);
  hooks[0].emit("exit", 0);
  workers[0].guard.ready();
  workers[0].guard.failed();
  workers[0].guard.failed();
  assert.equal(timers.size, 2);
  assert.throws(() => set.apply(plan), /unavailable/);
  clock.advance(250);
  assert.equal(workers.length, 2);
  assert.equal(hooks.length, 2);
  assert.deepEqual(Object.keys(hooks[1].flags).filter(key => hooks[1].flags[key]), ["syncWorkBuddy"]);
  assert.equal(workers[0].stopped, true);
  hooks[1].emit("message", [{ name: "workbuddy", result: {} }]);
  workers[1].guard.ready();
  workers[0].guard.failed();
  workers[0].onState("retired");
  workers[1].onState("current");
  assert.deepEqual(events, ["current"]);
  assert.equal(set.apply(plan).ready, true);
  assert.equal(timers.size, 0);
  assert.equal(set.health().entries.find(item => item.agentId === "workbuddy").lastHealthyAt, 100250);
  set.stop();
});

test("removal, re-add and shutdown invalidate old installer and delayed restart callbacks", () => {
  const { set, workers, hooks, timers, clock } = fixture();
  set.apply(plan);
  workers[0].guard.failed();
  set.apply({ monitors: {}, hooks: {} });
  assert.equal(timers.size, 0);
  set.apply(plan);
  hooks[0].emit("error", new Error("old installer"));
  workers[0].guard.ready();
  assert.ok(set.health().entries.every(item => item.phase === "starting"));
  workers[1].guard.failed();
  set.stop();
  clock.advance(30000);
  assert.equal(workers.length, 2);
  assert.equal(timers.size, 0);
});

test("hung startup and repeated failure have a bounded retry budget", () => {
  const { set, workers, timers, clock } = fixture();
  set.apply({ ...plan, hooks: {} });
  clock.advance(25000);
  for (const delay of [250, 1000, 4000, 15000]) {
    clock.advance(delay);
    workers.at(-1).guard.failed();
  }
  assert.equal(set.health().entries[0].phase, "failed");
  assert.equal(timers.size, 0);
  assert.equal(workers.length, 5);
  clock.advance(60000);
  set.apply({ ...plan, hooks: {} });
  assert.equal(workers.length, 6);
  set.stop();
});

test("unchanged Kiro hooks are healthy, unavailable WorkBuddy hooks are not", () => {
  const { set, hooks } = fixture();
  set.apply({ monitors: {}, hooks: { syncKiro: true, syncWorkBuddy: true } });
  hooks[0].emit("message", [
    { name: "kiro", result: { written: false, skipped: true } },
    { name: "workbuddy", result: { skipped: true, reason: "client unavailable" } },
  ]);
  const entries = set.health().entries;
  assert.equal(entries.find(item => item.agentId === "kiro").phase, "healthy");
  assert.equal(entries.find(item => item.agentId === "workbuddy").phase, "retrying");
  set.stop();
});
