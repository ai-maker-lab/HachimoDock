"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { createCodexRemoteMonitor } = require("../hooks/codex-remote-monitor");

function makeRolloutPath(sessionDir, nowMs, suffix = "000000000001") {
  const d = new Date(nowMs);
  const dir = path.join(
    sessionDir,
    String(d.getFullYear()),
    String(d.getMonth() + 1).padStart(2, "0"),
    String(d.getDate()).padStart(2, "0"),
  );
  fs.mkdirSync(dir, { recursive: true });
  return path.join(dir, `rollout-2026-12-09T08-00-00-019d23d4-f1a9-7633-b9c7-${suffix}.jsonl`);
}

test("codex-remote-monitor closes FD in finally when readSync throws", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "codex-remote-fd-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  const nowMs = Date.now();
  const filePath = makeRolloutPath(root, nowMs);
  fs.writeFileSync(
    filePath,
    `${JSON.stringify({ type: "event_msg", payload: { type: "task_started" } })}\n`,
    "utf8",
  );

  const closedFds = [];
  let openedFd = null;
  const wrappedFs = {
    ...fs,
    openSync(...args) {
      openedFd = fs.openSync(...args);
      return openedFd;
    },
    readSync() {
      throw new Error("simulated EIO");
    },
    closeSync(fd) {
      closedFds.push(fd);
      return fs.closeSync(fd);
    },
  };

  const events = [];
  const monitor = createCodexRemoteMonitor({
    sessionDir: root,
    now: () => nowMs,
    fs: wrappedFs,
    postState: (sessionId, state, event) => events.push({ sessionId, state, event }),
  });

  monitor.poll();
  assert.notEqual(openedFd, null);
  assert.deepEqual(closedFds, [openedFd]);
  assert.deepEqual(events, []);
});

test("codex-remote-monitor bounds first-sight tail reads and preserves offset across 300s idle", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "codex-remote-tail-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));

  let clock = Date.now();
  const filePath = makeRolloutPath(root, clock, "000000000002");

  // Build a file significantly larger than initialTailBytes/maxReadBytes (8 KiB in test).
  const lines = [
    JSON.stringify({ type: "session_meta", payload: { cwd: "/srv/project" } }),
    JSON.stringify({ type: "event_msg", payload: { type: "task_started" } }),
  ];
  for (let i = 0; i < 40; i += 1) {
    lines.push(JSON.stringify({ type: "ignored_bulk", payload: { text: "x".repeat(512), i } }));
  }
  lines.push(JSON.stringify({ type: "event_msg", payload: { type: "agent_message" } }));
  fs.writeFileSync(filePath, `${lines.join("\n")}\n`, "utf8");

  const maxChunkSeen = [];
  const wrappedFs = {
    ...fs,
    readSync(fd, buffer, offset, length, position) {
      maxChunkSeen.push(length);
      return fs.readSync(fd, buffer, offset, length, position);
    },
  };

  const events = [];
  const monitor = createCodexRemoteMonitor({
    sessionDir: root,
    now: () => clock,
    fs: wrappedFs,
    initialTailBytes: 4096,
    maxReadBytes: 4096,
    staleTimeoutMs: 300000,
    postState: (sessionId, state, event, cwd) => events.push({ sessionId, state, event, cwd }),
  });

  // First poll: starts at bounded tail, extracts cwd from header, does not replay old task_started.
  monitor.poll();
  assert.ok(maxChunkSeen.every((len) => len <= 8192));
  assert.equal(events.length, 1);
  assert.equal(events[0].state, "speaking");
  assert.equal(events[0].cwd, "/srv/project");
  const offsetAfterFirst = monitor.tracked.get(filePath).offset;
  assert.equal(offsetAfterFirst, fs.statSync(filePath).size);

  // Advance clock past 300s idle: emit "sleeping" once, keep offset in tracked.
  clock += 301000;
  monitor.poll();
  assert.equal(events.length, 2);
  assert.equal(events[1].state, "sleeping");
  assert.equal(events[1].event, "stale-cleanup");
  assert.equal(monitor.tracked.has(filePath), true);
  assert.equal(monitor.tracked.get(filePath).offset, offsetAfterFirst);

  // Another idle poll does NOT emit duplicate "sleeping".
  clock += 10000;
  monitor.poll();
  assert.equal(events.length, 2);

  // Resuming the session appends one event; only new bytes are read (no history replay).
  const resumedLine = `${JSON.stringify({ type: "event_msg", payload: { type: "task_complete" } })}\n`;
  fs.appendFileSync(filePath, resumedLine, "utf8");
  maxChunkSeen.length = 0;
  monitor.poll();
  assert.equal(events.length, 3);
  assert.equal(events[2].state, "attention");
  assert.equal(events[2].event, "event_msg:task_complete");
  assert.equal(maxChunkSeen.reduce((sum, n) => sum + n, 0), Buffer.byteLength(resumedLine, "utf8"));

  // Deleting the file from disk cleans the tracked entry.
  fs.unlinkSync(filePath);
  monitor.poll();
  assert.equal(monitor.tracked.has(filePath), false);
});
