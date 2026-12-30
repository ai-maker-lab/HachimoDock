"use strict";

const { isMainThread, parentPort, workerData } = require("worker_threads");

if (isMainThread || !parentPort) {
  throw new Error("log-monitor-worker must run in a worker thread");
}

const definitions = {
  codex: "./codex-log-monitor",
  claude: "./claude-log-monitor",
  antigravity: "./antigravity-log-monitor",
};
const kind = String(workerData?.kind || "");
if (!Object.hasOwn(definitions, kind)) throw new Error("unsupported log monitor kind");
const LogMonitor = require(definitions[kind]);
const makeMonitor = () => new LogMonitor(workerData?.config ?? {}, (sessionId, state, event, extra) => {
  if (!stopped) parentPort.postMessage({ type: "state", sessionId, state, event, extra });
});

let stopped = false;
let active;
let pending;
let nextId = 0;
function relay(request) {
  return new Promise((resolve, reject) => {
    const id = ++nextId;
    const timer = setTimeout(() => {
      if (pending?.id === id) pending = null;
      reject(Error("native log request timed out"));
    }, 17000);
    pending = { id, resolve, timer };
    parentPort.postMessage({ type: "native-log-request", id, request });
  });
}
parentPort.on("message", message => {
  if (message?.type === "native-log-response" && pending && pending.id === message.id) {
    clearTimeout(pending.timer);
    pending.resolve(message.response);
    pending = null;
  } else if (message?.type === "stop") {
    stopped = true;
    active?.stop();
    if (pending) {
      clearTimeout(pending.timer);
      pending.resolve(null);
      pending = null;
    }
    parentPort.close();
  }
});

function startLocal() {
  if (stopped) return;
  active?.stop();
  active = makeMonitor();
  active.start();
}

async function start() {
  // Worker threads don't inherit the main thread's process properties.
  const native = process[Symbol.for("hachimi.nativeLog")] || (workerData?.nativeLog ? relay : null);
  if (typeof native === "function") {
    const { NativeLogSource } = require("./native-log-source");
    active = new NativeLogSource(kind, makeMonitor(), native, startLocal);
    try {
      await active.start();
    } catch {
      // A legacy desktop or lost pipe falls back to the independent monitor.
      // Never log request content, filenames or raw parser diagnostics.
      startLocal();
    }
  } else {
    startLocal();
  }
  if (!stopped) parentPort.postMessage({ type: "ready", kind });
}
void start();
