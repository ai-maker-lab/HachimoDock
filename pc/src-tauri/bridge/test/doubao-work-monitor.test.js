const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const agentsDir = path.join(__dirname, "..", "agents");
const jxaSource = fs.readFileSync(path.join(agentsDir, "doubao-work-macos.jxa"), "utf8");
const ps1Source = fs.readFileSync(path.join(agentsDir, "doubao-work-windows.ps1"), "utf8");
const monitorSource = fs.readFileSync(path.join(agentsDir, "doubao-work-monitor.js"), "utf8");

const { startDoubaoWorkMonitor } = require("../agents/doubao-work-monitor");

test("doubao-work-macos.jxa enables AXEnhancedUserInterface for Chromium AXWebArea activation and skips local_ routes", () => {
  assert.match(jxaSource, /AXUIElementSetAttributeValue/);
  assert.match(jxaSource, /AXManualAccessibility'\),\s*\$\(true\)/);
  assert.match(jxaSource, /AXEnhancedUserInterface'\),\s*\$\(true\)/);
  assert.doesNotMatch(jxaSource, /AXUIElementSetAttributeValue\([^;]*kCFBooleanTrue/);
  assert.match(jxaSource, /AXMainWindow/);
  assert.match(jxaSource, /AXWindows/);
  assert.match(jxaSource, /delay\(0\.15\)/);
  assert.match(jxaSource, /local_/);
  assert.match(jxaSource, /transient:true/);
});

test("doubao-work-windows.ps1 uses native COM UIA RawViewWalker, Chromium -25 wakeup, skips floating ball and local_ routes", () => {
  assert.doesNotMatch(ps1Source, /Windows\.Automation\.LegacyIAccessiblePattern/);
  assert.match(ps1Source, /GetRawViewWalker\(\)/);
  assert.match(ps1Source, /new IntPtr\(-25\)/);
  assert.match(ps1Source, /chat-route-main/);
  assert.match(ps1Source, /IsIconic/);
  assert.match(ps1Source, /sessionTitle/);
  assert.match(ps1Source, /StartsWith\("local_"/);
  assert.match(ps1Source, /Transient = true/);
});

test("doubao-work-monitor keeps empty-poll backoff bounded and forwards sessionTitle", () => {
  assert.match(monitorSource, /interval \* 3/);
  assert.doesNotMatch(monitorSource, /interval \* 8/);
  assert.match(monitorSource, /session_title:\s*sessionTitle/);
  assert.match(monitorSource, /JSON\.stringify\(\[snapshot\.sessionId,sessionTitle,snapshot\.state,content\]\)/);
});

function runScriptedMonitor(snapshots) {
  return new Promise((resolve) => {
    const events = [];
    let index = 0;
    let monitor;
    monitor = startDoubaoWorkMonitor({
      enabled: true,
      platform: "win32",
      interval: 10,
      onState: (event) => events.push(event),
      execFile: (_bin, _args, _opts, cb) => {
        const next = snapshots[index++];
        setImmediate(() => {
          if (next === undefined) {
            monitor.stop();
            resolve(events);
            return;
          }
          cb(null, JSON.stringify(next));
        });
        return { kill() {} };
      },
    });
  });
}

test("doubao-work-monitor ignores local_ transient routes and emits working before fast done", async () => {
  const events = await runScriptedMonitor([
    { appRunning: true, transient: true, pid: 1001 },
    { sessionId: "local_1972452091291323", state: "working", content: "今天天气如何", pid: 1001 },
    { sessionId: "38459454523531010", sessionTitle: "天气询问", state: "done", content: "晴 24℃", pid: 1001 },
  ]);
  assert.equal(events.some((e) => /^local_/i.test(e.session_id)), false);
  assert.deepEqual(
    events.map((e) => [e.session_id, e.state, e.event, e.completed_work]),
    [
      ["38459454523531010", "working", "UserPromptSubmit", false],
      ["38459454523531010", "done", "Stop", true],
    ],
  );
});

test("doubao-work-monitor closes prior active session when switching to a different real session", async () => {
  const events = await runScriptedMonitor([
    { sessionId: "10001", sessionTitle: "任务A", state: "working", content: "思考中", pid: 1002 },
    { sessionId: "10002", sessionTitle: "任务B", state: "speaking", content: "正在回复", pid: 1002 },
    { sessionId: "10002", sessionTitle: "任务B", state: "done", content: "已完成", pid: 1002 },
  ]);
  assert.deepEqual(
    events.map((e) => [e.session_id, e.state, e.event]),
    [
      ["10001", "working", "UserPromptSubmit"],
      ["10001", "idle", "ChatClosed"],
      ["10002", "speaking", "AssistantOutput"],
      ["10002", "done", "Stop"],
    ],
  );
});

test("doubao-work-monitor does not emit synthetic working if transient returns to unchanged done chat", async () => {
  const events = await runScriptedMonitor([
    { sessionId: "20001", sessionTitle: "旧会话", state: "done", content: "旧回复", pid: 1003 },
    { appRunning: true, transient: true, pid: 1003 },
    { sessionId: "20001", sessionTitle: "旧会话", state: "done", content: "旧回复", pid: 1003 },
  ]);
  assert.deepEqual(
    events.map((e) => [e.session_id, e.state, e.event]),
    [
      ["20001", "done", "Stop"],
    ],
  );
});
