"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const { SessionMetricsTracker } = require("../packages/clawd-backend-service/src/status-metrics");

function record(tracker, source, id, state) {
  tracker.apply({ source, sessionId: id, state });
}

test("waiting deliveries preserve source, deduplication and cursor order", async () => {
  const t = new SessionMetricsTracker();
  const first = t.sessionEvents("codex");
  const options = { cursor: first.cursor, streamId: first.streamId, limit: 1, waitMs: 500 };
  const result = t.waitForSessionEvents("codex", options);
  record(t, "other", "a", "working");
  assert.equal(t.sessionEventWaiters.size, 1);
  record(t, "codex", "b", "working");
  record(t, "codex", "b", "working");
  record(t, "codex", "b", "done");
  const active = await result;
  assert.equal(t.sessionEventWaiters.size, 0);
  assert.deepEqual(active.events.map(e => e.state), ["working"]);
  const terminal = t.waitForSessionEvents("codex", { ...options, cursor: active.cursor });
  assert.deepEqual(terminal.events.map(e => e.state), ["done"]);
});

test("close, timeout, cold start, expired cursor and stream replacement release each waiter", async () => {
  const t = new SessionMetricsTracker({sessionEventLimit: 1});
  const ctl = new AbortController();
  const base = {cursor: 0, streamId: t.sessionEventStreamId, waitMs: 2000};
  assert.ok(Array.isArray(t.waitForSessionEvents("codex", {waitMs: 2000}).events));
  const disconnect = t.waitForSessionEvents("codex", {...base, signal: ctl.signal});
  ctl.abort();
  assert.deepEqual((await disconnect).events, []);
  assert.equal(t.sessionEventWaiters.size, 0);
  const timeout = await t.waitForSessionEvents("codex", {...base, waitMs: 10});
  assert.equal(timeout.cursor, 0);
  assert.equal(t.sessionEventWaiters.size, 0);
  record(t,"codex","a","working");
  record(t,"other","b","working");
  assert.equal(t.waitForSessionEvents("codex", base).reset, true);
  assert.equal(t.waitForSessionEvents("codex", {...base, cursor: 2, streamId: "old"}).reset,true);
});

test("the number of outstanding waits stays bounded", async () => {
  const t = new SessionMetricsTracker(), ctl = new AbortController();
  const pending = [];
  for(let i=0;i<32;i++) pending.push(t.waitForSessionEvents("codex",{cursor:0,waitMs:30}));
  assert.equal(t.sessionEventWaiters.size,32);
  assert.deepEqual(t.waitForSessionEvents("codex",{cursor:0,waitMs:30,signal:ctl.signal}).events,[]);
  await Promise.all(pending);
  assert.equal(t.sessionEventWaiters.size,0);
});
