const test = require("node:test");
const assert = require("node:assert/strict");
const childProcess = require("node:child_process");

const { createUiFallbackCloseTracker } = require("../agents/ui-fallback-close");

test("ui fallback close tracker emits idle when the chat closes after an active turn", () => {
  const tracker = createUiFallbackCloseTracker({ agentId: "qianwen-work" });
  tracker.noteSnapshot({ sessionId: "s1", sessionTitle: "周报", state: "speaking", pid: 4321 });
  assert.equal(tracker.noteEmpty({ appRunning: true, pid: 4321 }), null);
  assert.deepEqual(tracker.noteEmpty({ appRunning: true, pid: 4321 }), {
    agent_id: "qianwen-work",
    session_id: "s1",
    session_title: "周报",
    state: "idle",
    event: "ChatClosed",
    display_content: "",
    completed_work: false,
    agent_pid: 4321,
  });
  // Cleared once; further empty polls stay quiet.
  assert.equal(tracker.noteEmpty({ appRunning: true }), null);
  assert.equal(tracker.noteEmpty({ appRunning: true }), null);
});

test("ui fallback close tracker emits sleeping when the app exits and ignores idle chats", () => {
  const tracker = createUiFallbackCloseTracker({ agentId: "doubao-work" });
  tracker.noteSnapshot({ sessionId: "c1", state: "done", pid: 7 });
  assert.equal(tracker.noteEmpty(null), null);
  assert.equal(tracker.noteEmpty(null), null);

  tracker.noteSnapshot({ sessionId: "c2", state: "working", pid: 7 });
  assert.equal(tracker.noteEmpty(null), null);
  // A visible snapshot in between resets the empty counter.
  tracker.noteSnapshot({ sessionId: "c2", state: "working", pid: 7 });
  assert.equal(tracker.noteEmpty(undefined), null);
  const cleared = tracker.noteEmpty(undefined);
  assert.equal(cleared.state, "sleeping");
  assert.equal(cleared.event, "SessionEnd");
  assert.equal(cleared.session_id, "c2");
  assert.equal(cleared.agent_pid, 7);
  assert.equal(tracker.agentPid, 0);
});

test("doubao-work-monitor clears a stale working turn after the app exits", async () => {
  const outputs = [
    JSON.stringify({ sessionId: "chat1", state: "working", content: "你好", pid: 99 }),
    "null",
    "null",
    JSON.stringify({ sessionId: "chat1", state: "working", content: "你好", pid: 120 }),
  ];
  const originalExecFile = childProcess.execFile;
  const modulePath = require.resolve("../agents/doubao-work-monitor");
  delete require.cache[modulePath];
  childProcess.execFile = (_bin, _args, _opts, callback) => {
    const stdout = outputs.length ? outputs.shift() : "null";
    setImmediate(() => callback(null, stdout));
    return { kill() {} };
  };
  let monitor;
  try {
    const { startDoubaoWorkMonitor } = require(modulePath);
    const states = [];
    await new Promise((resolve) => {
      monitor = startDoubaoWorkMonitor({
        enabled: true,
        platform: "darwin",
        interval: 1,
        onState(payload) {
          states.push(payload);
          if (states.length === 3) resolve();
        },
      });
    });
    assert.deepEqual(states.map((s) => [s.state, s.agent_pid]), [
      ["working", 99],
      ["sleeping", 99],
      ["working", 120],
    ]);
  } finally {
    monitor?.stop();
    childProcess.execFile = originalExecFile;
    delete require.cache[modulePath];
  }
});
