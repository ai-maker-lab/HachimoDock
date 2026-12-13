

import test from "node:test";
import assert from "node:assert/strict";
import {
  AGENT_SESSION_FEED_INITIAL_STATE,
  agentSessionFeedReducer,
  P4_PENDING_EVENT_LIMIT,
  dispatchSessionTurn,
  queueSessionEvents,
} from "./agent-session-feed-state.js";
import { deviceSessionTerminalUntilMs } from "../lib/session-display.js";
import { createSessionHealth } from "./useAgentSessionFeed.js";

test("stale device data waits for a complete scan, isolated from bridge liveness and Agent changes", () => {
  let now = 0;
  const health = createSessionHealth("codex", () => now);
  assert.equal(health.fresh(), false);
  health.activity();
  assert.equal(health.fresh(), true);
  const generation = health.generation;
  now = 8999;
  assert.equal(health.fresh(), true);
  now++;
  assert.equal(health.fresh(), false);
  health.activity();
  assert.equal(health.fresh(), false);
  health.snapshot();
  assert.equal(health.fresh(), true);
  assert.notEqual(health.generation, generation);
  assert.equal(createSessionHealth("codex", () => now).fresh(), false);
  now = 0;
  assert.equal(health.fresh(), false);
});

test("DSH cards require a successful DSH scan even while the event stream remains healthy", () => {
  let now = 0;
  const health = createSessionHealth("deepseek-harness", () => now);
  health.activity();
  assert.equal(health.fresh(), false);
  health.snapshot();
  for (now = 1000; now <= 10000; now += 1000) health.activity();
  assert.equal(health.fresh(), false);
  health.snapshot();
  assert.equal(health.fresh(), true);
});

function reduce(state, action) {
  return agentSessionFeedReducer(state, {
    agentId: "codex",
    displayEnabled: true,
    clearedAt: 0,
    ...action,
  });
}

test("a tail completion and user attention bypass unrelated events, preserving their prerequisites", () => {
  const pending = [], applied = [];
  const event = (id, state, statusUpdatedAt) => ({ session: { id, state, name: id, statusUpdatedAt } });
  const events = Array.from({length: 96}, (_, i) => event(String(i), "thinking", 1));
  let state = AGENT_SESSION_FEED_INITIAL_STATE;
  const apply = item => {
    applied.push([item.session.id, item.session.state, item.session.statusUpdatedAt]);
    state = reduce(state, {type: "apply_event", value: item.session, nowMs: item.session.statusUpdatedAt});
  };
  queueSessionEvents(pending, [...events.slice(1), event("a","working",1), event("a","working",2),
    event("b","working",1), event("b","waiting_user",2), event("a","done",3), event("a","working",4)], apply);
  dispatchSessionTurn(pending, apply);
  assert.deepEqual(applied, [["a","working",2],["b","working",1],["b","waiting_user",2],["a","done",3]]);
  assert.equal(pending.length, 96);
  assert.equal(deviceSessionTerminalUntilMs(state.sessions.find(s => s.id === "a")), 60003);
  while (pending.length) dispatchSessionTurn(pending, apply);
  assert.equal(applied.findLast(([id]) => id === "a")[1], "working");
});

test("sustained saturation bounds retained events and preserves distinct and implicit transitions", () => {
  const pending = [], applied = [];
  const apply = item => applied.push(item.session.id);
  for (let i = 0; i < 800; i++) {
    queueSessionEvents(pending, [{session:{id:String(i),state:"working"}}], apply);
    assert.ok(pending.length <= P4_PENDING_EVENT_LIMIT);
  }
  queueSessionEvents(pending, [{session:{id:"799",state:"idle"}}], apply);
  dispatchSessionTurn(pending, apply);
  assert.deepEqual(applied.slice(-2), ["799","799"]);
  pending.forEach(apply);
  assert.equal(new Set(applied).size,800);
  assert.equal(applied.length,801);
});

test("a racing snapshot retains concurrent events and accepts a strictly newer lifecycle", () => {
  let state = AGENT_SESSION_FEED_INITIAL_STATE;
  for (const id of ["omitted", "newer", "older", "previous"]) {
    state = reduce(state,{type:"apply_event",value:{id,name:id,state:"working",statusUpdatedAt:20},nowMs:20});
  }
  const result = reduce(state,{type:"replace_snapshot",concurrentIds:new Set(["omitted","newer","older"]),
    value:[{id:"newer",state:"done",statusUpdatedAt:25},{id:"older",name:"snapshot title",state:"idle",statusUpdatedAt:10,cwd:"/fixture"}],nowMs:30});
  assert.deepEqual(Object.fromEntries(result.routingSessions.map(s=>[s.id,s.state])),
    {omitted:"working",newer:"done",older:"working"});
  assert.equal(result.routingSessions.find(s=>s.id==="older").cwd,"/fixture");
  assert.equal(result.routingSessions.find(s=>s.id==="older").name,"snapshot title");
});

test("equal clock times use the sequence from the same lifecycle epoch", () => {
  const session = { id: "dsh-task", name: "task", epoch: "run", statusUpdatedAt: 15, state: "working", sourceSeq: 2 };
  const initial = reduce(AGENT_SESSION_FEED_INITIAL_STATE, { type: "apply_event", value: session, nowMs: 15 });
  const snapshot = sourceSeq => reduce(initial, { type: "replace_snapshot",
    value: [{ ...session, state: "done", sourceSeq }], concurrentIds: new Set([session.id]), nowMs: 16 });
  assert.equal(snapshot(1).routingSessions[0].state, "working");
  assert.equal(snapshot(3).routingSessions[0].state, "done");
});

test("Session feed admits active work and deduplicates an unchanged authoritative snapshot", () => {
  const working = {
    id: "session-a",
    name: "Active task",
    state: "working",
    lastModified: 1000,
    statusUpdatedAt: 1000,
  };
  const loaded = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "replace_snapshot",
    value: [working],
    nowMs: 1000,
  });

  assert.equal(loaded.agentId, "codex");
  assert.equal(loaded.loaded, true);
  assert.deepEqual(loaded.sessions.map((session) => session.id), ["session-a"]);
  assert.strictEqual(reduce(loaded, {
    type: "replace_snapshot",
    value: [working],
    nowMs: 1000,
  }), loaded);
});

test("Session feed preserves an explicit done transition for 60 seconds and then expires it", () => {
  const working = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "apply_event",
    value: {
      id: "session-a",
      name: "Active task",
      state: "working",
      lastModified: 1000,
      statusUpdatedAt: 1000,
    },
    nowMs: 1000,
  });
  const done = reduce(working, {
    type: "apply_event",
    value: {
      id: "session-a",
      state: "done",
      lastModified: 2000,
      statusUpdatedAt: 2000,
    },
    nowMs: 2000,
  });

  assert.equal(done.sessions.length, 1);
  assert.equal(done.sessions[0].state, "done");
  assert.equal(deviceSessionTerminalUntilMs(done.sessions[0]), 62_000);

  const expired = reduce(done, { type: "tick_terminal", nowMs: 62_001 });
  assert.deepEqual(expired.sessions, []);
  assert.equal(expired.routingSessions[0].id, "session-a");
});

test("Session feed treats Claude idle after visible work as a 60-second completion", () => {
  const working = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "replace_snapshot",
    agentId: "claude-code",
    value: [{
      id: "claude-task",
      name: "Claude task",
      state: "working",
      statusUpdatedAt: 10_000,
    }],
    nowMs: 10_000,
  });
  const idle = reduce(working, {
    type: "replace_snapshot",
    agentId: "claude-code",
    value: [{
      id: "claude-task",
      name: "Claude task",
      state: "idle",
      statusUpdatedAt: 11_000,
    }],
    nowMs: 11_000,
  });

  assert.equal(idle.sessions.length, 1);
  assert.equal(idle.sessions[0].state, "done");
  assert.equal(deviceSessionTerminalUntilMs(idle.sessions[0]), 71_000);
});

test("Session feed gates stale Agent state and replaces ownership on the next snapshot", () => {
  const codex = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "replace_snapshot",
    value: [{ id: "codex-a", name: "Codex task", state: "working", statusUpdatedAt: 1000 }],
    nowMs: 1000,
  });
  assert.strictEqual(
    agentSessionFeedReducer(codex, {
      type: "tick_terminal",
      agentId: "claude-code",
      nowMs: 2000,
      displayEnabled: true,
      clearedAt: 0,
    }),
    codex,
  );

  const claude = agentSessionFeedReducer(codex, {
    type: "replace_snapshot",
    agentId: "claude-code",
    value: [{ id: "claude-a", name: "Claude task", state: "working", statusUpdatedAt: 3000 }],
    nowMs: 3000,
    displayEnabled: true,
    clearedAt: 0,
  });
  assert.equal(claude.agentId, "claude-code");
  assert.deepEqual(claude.sessions.map((session) => session.id), ["claude-a"]);
  assert.strictEqual(
    agentSessionFeedReducer(claude, { type: "reset" }),
    AGENT_SESSION_FEED_INITIAL_STATE,
  );
});

test("Session feed keeps working lifecycle when a Codex metadata snapshot omits state", () => {
  const event = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "apply_event",
    value: {
      id: "codex-new",
      state: "working",
      displayTitle: "Codex 会话",
      statusUpdatedAt: 1000,
    },
    nowMs: 1000,
  });
  assert.deepEqual(event.sessions, []);

  const snapshot = reduce(event, {
    type: "replace_snapshot",
    value: [{
      id: "codex-new",
      summary: "Refactor the session router",
      lastModified: 2000,
    }],
    nowMs: 2000,
  });
  assert.equal(snapshot.routingSessions[0].state, "working");
  assert.deepEqual(snapshot.sessions.map((session) => session.id), ["codex-new"]);
});

test("WorkBuddy exit clears retained bubbles and outranks a stale snapshot", () => {
  const active = { id: "fixture", name: "测试任务", state: "working", statusUpdatedAt: 1, sessionClosed: false };
  const done = { ...active, state: "done", statusUpdatedAt: 2 };
  const closed = { ...active, state: "sleeping", statusUpdatedAt: 3, sessionClosed: true };
  let state = AGENT_SESSION_FEED_INITIAL_STATE;
  const apply = (t, value, type = "apply_event") => {
    state = reduce(state, { type, value, agentId: "workbuddy", nowMs: t });
  };
  apply(1, active);
  apply(2, done);
  assert.equal(state.sessions.length, 1);
  apply(3, closed);
  assert.equal(state.sessions.length, 0);
  apply(4, [active], "replace_snapshot");
  assert.equal(state.sessions.length, 0);
  assert.equal(state.routingSessions[0].sessionClosed, true);
  apply(5, { ...active, statusUpdatedAt: 5 });
  assert.equal(state.sessions.length, 1);
});

test("switching back to Codex restores unexpired completed bubbles without extending their 60s TTL", () => {
  const completedAt = 100_000;
  const replyComplete = {
    id: "codex-weather",
    name: "查询今天天气",
    displayContent: "阴天有雨，约8–12°C",
    state: "reply_complete",
    lastModified: completedAt,
    statusUpdatedAt: completedAt,
  };
  const expiredOld = {
    id: "codex-old",
    name: "历史任务",
    displayContent: "已完成",
    state: "done",
    lastModified: 1_000,
    statusUpdatedAt: 1_000,
  };
  const restored = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "replace_snapshot",
    agentId: "codex",
    value: [replyComplete, expiredOld],
    nowMs: completedAt + 25_000,
  });
  assert.deepEqual(restored.sessions.map((s) => s.id), ["codex-weather"]);
  assert.equal(restored.sessions[0].state, "reply_complete");
  assert.equal(deviceSessionTerminalUntilMs(restored.sessions[0]), completedAt + 60_000);

  const dismissed = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "replace_snapshot",
    agentId: "codex",
    value: [replyComplete],
    nowMs: completedAt + 25_000,
    clearedAt: completedAt + 5_000,
  });
  assert.deepEqual(dismissed.sessions, []);

  const afterExpiry = reduce(AGENT_SESSION_FEED_INITIAL_STATE, {
    type: "replace_snapshot",
    agentId: "codex",
    value: [replyComplete],
    nowMs: completedAt + 60_000,
  });
  assert.deepEqual(afterExpiry.sessions, []);
});

test("native display checkpoint excludes stale streams, regressions and renderer wake gaps", () => {
  let now = 5000;
  const health = createSessionHealth("codex", () => now);
  health.snapshot();
  assert.equal(health.acceptStream({ streamId: "first", cursor: 7 }), true);
  assert.deepEqual(health.checkpoint, { streamId: "first", cursor: 7 });
  assert.equal(health.acceptStream({ streamId: "first", cursor: 6 }), false);
  assert.equal(health.checkpoint.cursor, 7);
  assert.equal(health.acceptStream({ streamId: "restart", cursor: 0, reset: true }), true);
  health.activity();
  assert.equal(health.checkpoint, null);
  health.snapshot();
  assert.deepEqual(health.checkpoint, { streamId: "restart", cursor: 0 });
  now += 45_000;
  assert.equal(health.checkpoint, null);
  health.snapshot();
  assert.equal(health.checkpoint.streamId, "restart");
});
