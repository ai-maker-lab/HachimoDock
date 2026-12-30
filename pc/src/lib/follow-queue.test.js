import test from "node:test";
import assert from "node:assert/strict";
import { freshNavigation, listenUsbNavigation, updateFollowQueue } from "./follow-queue.js";

test("only the first addition selects an Agent, other edits preserve focus and cycle order", () => {
  const initial = updateFollowQueue({ enabledAgents: new Set(), activeAgentId: "" }, "enable", "workbuddy");
  assert.equal(initial.activeAgentId, "workbuddy");
  const two = updateFollowQueue(initial, "enable", "cursor-agent");
  const three = updateFollowQueue(two, "enable", "codex");
  assert.equal(two.activeAgentId, "workbuddy");
  assert.equal(three.activeAgentId, "workbuddy");
  assert.equal(updateFollowQueue(three, "enable", "cursor-agent"), three);
  assert.equal(updateFollowQueue(three, "remove", "cursor-agent").activeAgentId, "workbuddy");
  assert.equal(updateFollowQueue(three, "remove", "workbuddy").activeAgentId, "cursor-agent");
  assert.deepEqual([...three.enabledAgents], ["workbuddy", "cursor-agent", "codex"]);
  assert.throws(() => updateFollowQueue(three, "enable", "mimocode"), /最多/);
  const cycle = (state, origin, direction) => updateFollowQueue(state, "select", "", {origin, direction});
  const focused = updateFollowQueue(three, "select", "codex");
  assert.equal(focused.activeAgentId, "codex");
  const prev = cycle(focused, "codex", -1);
  assert.equal(prev.activeAgentId, "cursor-agent");
  assert.equal(cycle(prev, "workbuddy", -1), prev);
  assert.equal(cycle(prev, "cursor-agent", 1).activeAgentId, "codex");
  assert.equal(updateFollowQueue(prev, "select", "mimocode"), prev);
  assert.equal(updateFollowQueue(three, "remove", "codex").activeAgentId, "workbuddy");
  assert.throws(() => updateFollowQueue(initial, "remove", "workbuddy"), /至少/);
  assert.equal(cycle(initial, "workbuddy", 1), initial);
});

test("a target change never restarts a healthy bridge and recovers an offline one", async () => {
  const { ensureFollowQueueRuntime } = await import("./follow-queue.js");
  const calls = [];
  const ensure = async (...args) => { calls.push(args); return { running: true }; };
  await ensureFollowQueueRuntime(async () => ({ ok: true }), ensure);
  assert.deepEqual(calls, []);
  await ensureFollowQueueRuntime(async () => { throw new Error("offline"); }, ensure);
  await ensureFollowQueueRuntime(async () => ({ ok: false }), ensure);
  assert.deepEqual(calls, [[], []]);
});

test("USB navigation with no session label uses only the current native connection", async () => {
  const { usbNavigationOrigin } = await import("./follow-queue.js");
  const scope = { boardDeviceId: "board", bootId: "boot", connectionId: "9" };
  const usb = { ...scope, connected: true };
  const row = { ...scope, _nativeUsbScope: scope };
  assert.equal(usbNavigationOrigin(row, usb, "workbuddy"), "workbuddy");
  assert.equal(usbNavigationOrigin({ ...row, agentId: "codex" }, usb, "workbuddy"), "codex");
  for (const field of Object.keys(scope)) {
    assert.equal(usbNavigationOrigin(row, { ...usb, [field]: "old" }, "workbuddy"), null);
  }
  assert.equal(usbNavigationOrigin({ ...row, _nativeUsbScope: null }, usb, "workbuddy"), null);
});

const turn = () => new Promise(resolve => setImmediate(resolve));
const scope = { boardDeviceId: "p4-0123456789ab", bootId: "0123456789abcdef", connectionId: "9007199254740993" };
function inputFixture({ ready = async () => {}, take, selected = "codex" } = {}) {
  const observedAt = Date.now();
  const row = { scope, seq: 41, direction: 1, origin: "codex", observedAt, expiresAt: observedAt + 8000 };
  const state = {
    usb: { ...scope, transport: "usb", runtime: "esp-p4", connected: true },
    sources: { activeAgentId: selected, enabledAgents: new Set(["codex", "claude-code"]) },
  };
  const calls = [], navigations = [];
  let listener;
  const dispose = listenUsbNavigation({
    listen: async (topic, handler) => { listener = handler; return () => { listener = null; }; },
    invoke: async (...args) => {
      calls.push(args);
      return take ? take(row, state) : calls.length === 1 ? row : null;
    },
    navigate: (...args) => navigations.push(args),
    ready, current: () => state,
  });
  const emit = overrides => listener?.({ payload: { topic: "input/event", payload: {
    ...scope, _nativeUsbScope: { ...scope, runtime: "esp-p4" }, context: "main", action: "nav_right", agentId: "codex", seq: 41, ...overrides,
  } } });
  return { calls, navigations, dispose, emit, state, row };
}

test("the rebuilt renderer waits for the profile and drains the first key even with no live event", async () => {
  let release;
  const profile = new Promise(resolve => { release = resolve; });
  const f = inputFixture({ ready: () => profile, selected: "" });
  await turn();
  assert.deepEqual(f.calls, []);
  f.state.sources.activeAgentId = "codex";
  release();
  await turn();
  assert.deepEqual(f.calls, [["take_usb_navigation", { scope }]]);
  const { observedAt, expiresAt } = f.row;
  assert.deepEqual(f.navigations[0].slice(0, 7), ["usb", scope.boardDeviceId, scope.bootId, 41, "codex", 1, scope.connectionId]);
  const timing = f.navigations[0][7];
  assert.equal(timing.observedAt, observedAt);
  assert.equal(timing.expiresAt, expiresAt);
  f.emit();
  await turn();
  assert.equal(f.navigations.length, 1);
  f.dispose();
});

test("empty selection, unrelated events and unscoped events do not consume the native slot", async () => {
  const f = inputFixture({ selected: "" });
  await turn();
  f.state.sources.activeAgentId = "codex";
  f.emit({ context: "list", seq: 40 });
  f.emit({ action: "session_next" });
  f.emit({ _nativeUsbScope: null });
  f.emit({ _nativeUsbScope: { ...scope, connectionId: "9" } });
  await turn();
  assert.deepEqual(f.calls, []);
  f.emit();
  await turn();
  assert.equal(f.navigations.length, 1);
  f.dispose();
});

test("after take, only a newer page exit from the same USB reader cancels queued navigation", async () => {
  const f = inputFixture();
  await turn();
  const intent = { transport: "usb", ...f.navigations[0][7] };
  const leave = { context: "components", action: "page_enter", bootId: undefined, seq: 42 };
  f.emit({ ...leave, seq: 40 });
  f.emit({ ...leave, _nativeUsbScope: { ...scope, runtime: "esp-p4", connectionId: "5" } });
  assert.equal(freshNavigation(intent), true);
  f.emit(leave);
  assert.equal(freshNavigation(intent), false);
  f.dispose();
});

test("USB handoff discards stale or unusable replies without falling back to raw events", async () => {
  for (const take of [
    row => ({ ...row, scope: { ...scope, bootId: "stale" } }),
    row => ({ ...row, origin: "claude-code" }),
    row => ({ ...row, seq: 0 }),
    row => ({ ...row, direction: 2 }),
    row => ({ ...row, observedAt: Date.now() - 9000, expiresAt: Date.now() - 1000 }),
    (row, state) => { state.usb.connectionId = "9"; return row; },
    (row, state) => { state.sources.pendingFollow = {}; return row; },
    (row, state) => { state.realtimeActive = true; return row; },
    () => { throw Error("lost IPC response"); },
  ]) {
    const f = inputFixture({ take });
    await turn();
    f.emit();
    await turn();
    assert.deepEqual(f.navigations, []);
    f.dispose();
  }
  const intent = { transport: "usb", observedAt: 10, expiresAt: 8010 };
  assert.equal(freshNavigation(intent, 9), false);
  assert.equal(freshNavigation(intent, 8009), true);
  assert.equal(freshNavigation(intent, 8010), false);
  assert.equal(freshNavigation({ ...intent, expiresAt: 8011 }, 12), false);
});

test("a live key during initial drain cannot start a parallel take, and disposal invalidates replies", async () => {
  let release;
  const f = inputFixture({ take: row => new Promise(resolve => { release = () => resolve(row); }) });
  await turn();
  f.emit();
  f.emit();
  await turn();
  assert.equal(f.calls.length, 1);
  f.dispose();
  release();
  await turn();
  assert.equal(f.calls.length, 1);
  assert.deepEqual(f.navigations, []);
});

test("the first WorkBuddy switch payload carries the task or the unexpired reply", async () => {
  const { workbuddyFollowSnapshot } = await import("./follow-queue.js");
  const row = { id: "s", name: "音频连接", displayContent: "北京攻略", state: "working", statusUpdatedAt: 1000 };
  const active = workbuddyFollowSnapshot([row], 0, 2000);
  assert.deepEqual(active.activeSessionIds, ["s"]);
  assert.equal(active.sessions[0].content, "北京攻略");
  assert.equal(active.sessions[0].title, "音频连接");
  assert.equal(workbuddyFollowSnapshot([row], 1500, 2000).count, 0);
  const done = { ...row, state: "done", displayContent: "已完成" };
  assert.equal(workbuddyFollowSnapshot([done], 0, 60000).sessions[0].terminalRemainingMs, 1000);
  assert.equal(workbuddyFollowSnapshot([done], 0, 61000).count, 0);

  const { agentFollowSnapshot } = await import("./follow-queue.js");
  const codexReply = { id: "c1", name: "查询今天天气", displayContent: "阴天有雨", state: "reply_complete", statusUpdatedAt: 1000 };
  const codexSnap = agentFollowSnapshot("codex", [codexReply], 0, 31000);
  assert.equal(codexSnap.agentId, "codex");
  assert.equal(codexSnap.count, 1);
  assert.equal(codexSnap.displayEnabled, true);
  assert.equal(codexSnap.sessions[0].terminalRemainingMs, 30000);
  assert.equal(agentFollowSnapshot("codex", [codexReply], 0, 61000).count, 0);
});
