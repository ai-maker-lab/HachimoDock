import test from "node:test";
import assert from "node:assert/strict";
import { createGenerationScheduler } from "./generation-scheduler.js";

const slots = Array.from({ length: 10 }, (_, i) => i);
const turn = () => new Promise(resolve => setImmediate(resolve));

async function waves(provider, { pressure, fresh = true } = {}) {
  const scheduler = createGenerationScheduler(provider);
  const active = [];
  const history = [];
  const run = scheduler.run(slots, () => new Promise(resolve => active.push(resolve)), () => false);
  if (pressure) scheduler.pressure(pressure);
  while (active.length) {
    history.push(active.length);
    active.splice(0).forEach(finish => finish(fresh));
    await turn();
  }
  await run;
  return history;
}

test("ten remaining fresh actions use three healthy waves, cached work cannot open a slot", async () => {
  assert.deepEqual(await waves("volcengine"), [3, 4, 3]);
  for (const provider of ["kling", "custom"]) assert.deepEqual(await waves(provider), [3, 3, 3, 1]);
  assert.deepEqual(await waves("volcengine", { fresh: false }), [3, 3, 3, 1]);
});

test("pressure reduces new work without cancelling running jobs, recovery is gradual", async () => {
  assert.deepEqual(await waves("volcengine", { pressure: "rate_limited" }), [3, 1, 1, 2, 3]);
  for (const pressure of ["overloaded", "retrying"]) {
    assert.deepEqual(await waves("volcengine", { pressure }), [3, 2, 3, 2]);
  }
  assert.deepEqual(await waves("custom", { pressure: "rate_limited" }), [3, 3, 3, 1]);
});

test("a rejected POST delays later submissions without replaying the failed index", async () => {
  for (const status of [429, 503]) {
    const starts = [];
    let clock = 0;
    const scheduler = createGenerationScheduler("volcengine", {
      now: () => clock, wait: async ms => { clock += ms; },
    });
    await scheduler.run([0, 1, 2], async i => {
      starts.push([i, clock]);
      if (!i) scheduler.failed({ status });
      return i > 0;
    }, () => false);
    assert.deepEqual(starts, [[0, 0], [1, status === 429 ? 15000 : 10000], [2, status === 429 ? 15000 : 10000]]);
  }
});

test("a failed write stops dispatch and drains siblings before propagating the error", async () => {
  const scheduler = createGenerationScheduler("volcengine");
  const started = [], drained = [];
  await assert.rejects(scheduler.run(slots, async index => {
    started.push(index);
    if (!index) throw Error("journal error");
    await turn();
    drained.push(index);
  }, () => false), /journal error/);
  assert.deepEqual(started, [0, 1, 2]);
  assert.deepEqual(drained, [1, 2]);
});

test("workers preparing images respect an intervening video throttle, including cancellation", async () => {
  const controller = new AbortController();
  let clock = 0;
  const scheduler = createGenerationScheduler("volcengine", {
    signal: controller.signal, now: () => clock,
    wait: async (ms, signal) => { signal.throwIfAborted(); clock += ms; },
  });
  assert.equal(scheduler.cooling, false);
  scheduler.pressure("rate_limited", 15_000);
  assert.ok(scheduler.cooling);
  await scheduler.waitForCooldown();
  assert.equal(clock, 15_000);
  assert.equal(scheduler.cooling, false);
  scheduler.failed({ diagnostic: { status: 503 } });
  controller.abort();
  await assert.rejects(scheduler.waitForCooldown(), { name: "AbortError" });
});
