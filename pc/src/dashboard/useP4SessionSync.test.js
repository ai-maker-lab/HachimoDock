

import test from "node:test";
import assert from "node:assert/strict";
import { createElement } from "react";
import { renderToString } from "react-dom/server";
import { createDeviceSubscriptions } from "./device-subscriptions.js";
import {
  P4_SESSION_LEASE_REFRESH_MS,
  cycleVoiceSessionId,
  createMissingSessionNoticeGate,
  formatDeviceSessionContent,
  formatDeviceSessionTitle,
  isDeviceSessionTargetUnique,
  useP4SessionSync,
} from "./useP4SessionSync.js";

test("late session and voice registrations are inert and independently released after cleanup", async () => {
  let handled = 0, cleaned = 0;
  const pending = new Map();
  const owner = createDeviceSubscriptions((name, callback) =>
    new Promise((resolve, reject) => pending.set(name, { resolve, reject, callback })));
  const usb = owner.subscribe("usb-message", () => handled++);
  const voice = owner.subscribe("voice-transcript", () => handled++);
  assert.equal(pending.size, 2);
  owner.dispose();
  pending.get("usb-message").callback();
  pending.get("usb-message").resolve(() => cleaned++);
  pending.get("voice-transcript").reject(Error("retired"));
  await Promise.all([usb, voice]);
  assert.equal(handled, 0);
  assert.equal(cleaned, 1);
});

test("a failed listener retries without interrupting the working listener", async () => {
  let attempts = 0, cleaned = 0, handled = 0;
  let recovered;
  const ready = new Promise(resolve => { recovered = resolve; });
  const owner = createDeviceSubscriptions(async (name, callback) => {
    if (name === "voice" && ++attempts === 1) throw Error("transient");
    callback();
    if (name === "voice") recovered();
    return () => cleaned++;
  });
  await owner.subscribe("voice", () => handled++, 1);
  await owner.subscribe("usb", () => handled++);
  await ready;
  owner.dispose();
  await Promise.resolve();
  assert.equal(attempts, 2);
  assert.equal(handled, 2);
  assert.equal(cleaned, 2);
});

function renderSelection(options) {
  let selection;
  function Probe() {
    selection = useP4SessionSync({
      agentId: "workbuddy",
      boardDeviceId: "board",
      displayEnabled: true,
      sessionsLoaded: true,
      ...options,
    });
    return null;
  }
  renderToString(createElement(Probe));
  return selection;
}

test("auto routing skips dismissed cards in both fallback lists", () => {
  const closed = { id: "closed", name: "Old task", state: "done", statusUpdatedAt: 100 };
  const clearedAt = 150;
  const late = { ...closed, state: "working", statusUpdatedAt: 140, displayContent: "late" };
  const hidden = { ...late, id: "hidden" };
  for (const routingSessions of [[late, hidden], []]) {
    const selection = renderSelection({ sessions: [closed], routingSessions, clearedAt });
    assert.deepEqual(selection.selectableSessions, []);
    assert.equal(selection.selectedRoutingSession, null);
  }
});

test("new activity restores a dismissed card and its exact voice route", () => {
  const closed = { id: "task", name: "Build", state: "done", statusUpdatedAt: 100 };
  const active = { ...closed, state: "working", statusUpdatedAt: 200 };
  const clearedAt = 150;
  const selection = renderSelection({ sessions: [active], routingSessions: [active], clearedAt });
  assert.deepEqual(selection.selectableSessions, [active]);
  assert.equal(selection.selectedRoutingSession, active);
});

test("auto routing still targets a live approval and can route without visible cards", () => {
  const closed = { id: "closed", state: "done", statusUpdatedAt: 100 };
  const approval = { id: "approval", name: "Review", state: "waiting_user", statusUpdatedAt: 200 };
  const clearedAt = 150;
  for (const displayEnabled of [true, false]) {
    const selection = renderSelection({
      displayEnabled, sessions: [closed, approval], routingSessions: [closed, approval], clearedAt,
    });
    assert.deepEqual(selection.selectableSessions, displayEnabled ? [approval] : []);
    assert.equal(selection.selectedRoutingSession, approval);
  }
});

test("empty-session notices suppress a continuous input burst until five quiet seconds", () => {
  const gate = createMissingSessionNoticeGate();
  assert.equal(gate.allow("board/agent", 0), true);
  for (let now = 140; now <= 60_060; now += 140) {
    assert.equal(gate.allow("board/agent", now), false);
  }
  assert.equal(gate.allow("board/agent", 65_059), false);
  assert.equal(gate.allow("board/agent", 70_059), true);
});

test("empty-session notice gate resets after navigation and separates device/Agent contexts", () => {
  const gate = createMissingSessionNoticeGate();
  assert.equal(gate.allow("board/a", 0), true);
  assert.equal(gate.allow("board/b", 1), true);
  assert.equal(gate.allow("other/b", 2), true);
  assert.equal(gate.allow("other/b", 3), false);
  gate.reset();
  assert.equal(gate.allow("other/b", 4), true);
  assert.equal(createMissingSessionNoticeGate().allow("other/b", 4), true);
});

test("P4 Session lease refreshes safely inside the firmware timeout", () => {
  assert.equal(P4_SESSION_LEASE_REFRESH_MS, 4_000);
  assert.ok(P4_SESSION_LEASE_REFRESH_MS * 5 < 30_000);
});

test("P4 encoder cycling stays inside the exact visible Session list", () => {
  const sessions = [{ id: "a" }, { id: "b" }, { id: "c" }, { id: "b" }];
  assert.equal(cycleVoiceSessionId("auto", sessions, 1), "b");
  assert.equal(cycleVoiceSessionId("a", sessions, -1), "c");
  assert.equal(cycleVoiceSessionId("c", sessions, 1), "a");
  assert.equal(cycleVoiceSessionId("missing", sessions, 1), "a");
  assert.equal(cycleVoiceSessionId("auto", [], 1), "auto");
});

test("P4 Session targeting uses cwd only when duplicate titles require it", () => {
  const selected = { id: "a", name: "Build", cwd: "D:/one" };
  assert.equal(formatDeviceSessionTitle(selected), "Build");
  assert.equal(isDeviceSessionTargetUnique(selected, [selected]), true);
  assert.equal(isDeviceSessionTargetUnique(selected, [
    selected,
    { id: "b", name: "Build", cwd: "D:/two" },
  ]), true);
  assert.equal(isDeviceSessionTargetUnique(selected, [
    selected,
    { id: "b", name: "Build", cwd: "D:/one" },
  ]), false);
});

test("P4 card title accepts event-provided display metadata before ID fallback", () => {
  assert.equal(
    formatDeviceSessionTitle({ id: "codex-new", displayTitle: "Implement routing" }),
    "Implement routing",
  );
  assert.equal(formatDeviceSessionTitle({ id: "session-abcdef" }), "会话 session-");
});

test("P4 card content prefers live text, suppresses plugin payloads, and respects UTF-8 limits", () => {
  assert.equal(
    formatDeviceSessionContent({ displayContent: "正在构建", summary: "old" }, "Build"),
    "正在构建",
  );
  assert.equal(
    formatDeviceSessionContent({ summary: "<recommended_plugins>hidden" }, "Build"),
    "",
  );
  assert.equal(formatDeviceSessionContent({ summary: "Build" }, "Build"), "");
  assert.ok(
    new TextEncoder().encode(formatDeviceSessionContent({ summary: "测".repeat(200) })).length
      <= 383,
  );
});

test("stopped sessions render an explicit stopped body", () => {
  assert.equal(
    formatDeviceSessionContent({ state: "stopped", displayContent: "old reply" }, "Build"),
    "已停止",
  );
});
