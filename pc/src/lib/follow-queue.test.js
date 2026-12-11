import test from "node:test";
import assert from "node:assert/strict";
import { updateFollowQueue } from "./follow-queue.js";

test("adding selects the new Agent, the three slots cycle in insertion order and stale directions are ignored", () => {
  const initial = { enabledAgents: new Set(["workbuddy"]), activeAgentId: "workbuddy" };
  const two = updateFollowQueue(initial, "enable", "cursor-agent");
  const three = updateFollowQueue(two, "enable", "codex");
  assert.equal(two.activeAgentId, "cursor-agent");
  assert.equal(three.activeAgentId, "codex");
  assert.equal(updateFollowQueue(three, "enable", "cursor-agent"), three);
  assert.equal(updateFollowQueue(three, "remove", "cursor-agent").activeAgentId, "codex");
  assert.deepEqual([...three.enabledAgents], ["workbuddy", "cursor-agent", "codex"]);
  assert.throws(() => updateFollowQueue(three, "enable", "mimocode"), /最多/);
  const cycle = (state, origin, direction) => updateFollowQueue(state, "select", "", {origin, direction});
  const prev = cycle(three, "codex", -1);
  assert.equal(prev.activeAgentId, "cursor-agent");
  assert.equal(cycle(prev, "workbuddy", -1), prev);
  assert.equal(cycle(prev, "cursor-agent", 1).activeAgentId, "codex");
  assert.equal(updateFollowQueue(prev, "select", "mimocode"), prev);
  assert.equal(updateFollowQueue(three, "remove", "codex").activeAgentId, "workbuddy");
  assert.throws(() => updateFollowQueue(initial, "remove", "workbuddy"), /至少/);
  assert.equal(cycle(initial, "workbuddy", 1), initial);
});

test("recovering a failed focus probe is non-forced and membership changes reload monitors", async () => {
  const { ensureFollowQueueRuntime } = await import("./follow-queue.js");
  const calls = [];
  const ensure = async force => { calls.push(force); return { running: true }; };
  await ensureFollowQueueRuntime("select", async () => { throw new Error("offline"); }, ensure);
  for (const operation of ["enable", "remove"]) {
    await ensureFollowQueueRuntime(operation, () => assert.fail("unexpected probe"), ensure);
  }
  assert.deepEqual(calls, [false, true, true]);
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
