// Wall-clock benchmark of the built-in authenticated loopback HTTP path.
// Execute each policy in a fresh process to isolate CPU and heap measurements.
import assert from "node:assert/strict";
import { get } from "node:http";
import { setTimeout as delay } from "node:timers/promises";
import { createAgentSessionBus, MockAdapter } from "../src-tauri/bridge/packages/agent-session-bus/src/index.js";
import trackerModule from "../src-tauri/bridge/packages/clawd-backend-service/src/status-metrics.js";

const mode = process.argv[2];
assert.ok(["poll", "wait"].includes(mode));
const tracker = new trackerModule.SessionMetricsTracker({ sessionEventLimit: 1200 });
for (let i = 0; i < 1000; i++) {
  tracker.apply({ source: "other", sessionId: String(i), state: "working" });
}
const bus = createAgentSessionBus({
  port: 0, adapters: [new MockAdapter()], log() {},
  sessionEventProvider: (agent, options) => tracker.waitForSessionEvents(agent, options),
});
const port = await bus.start();
const headers = bus.authorizationHeaders("read");
const base = "http://127.0.0.1:" + port + "/agent/session-events?agentId=mock";
try {
  // The native command creates a fresh HTTP client for each call. Bypass
  // fetch's pooled connections so socket reuse cannot mask IPC call costs.
  const read = (extra = "") => new Promise((resolve, reject) => {
    const req = get(base + extra, { headers, agent: false }, res => {
      const chunks = [];
      res.on("data", chunk => chunks.push(chunk));
      res.once("error", reject);
      res.once("end", () => {
        if (res.statusCode !== 200) return reject(new Error("unexpected status " + res.statusCode));
        try { resolve(JSON.parse(Buffer.concat(chunks))); }
        catch (error) { reject(error); }
      });
    });
    req.once("error", reject);
  });
  // Exclude module loading, JIT/connection warmup and bootstrap snapshots.
  for (let i = 0; i < 30; i++) await read("&cursor=1000");
  let last = await read();
  let count = 0, bytes = 0;
  const start = performance.now(), startedCpu = process.cpuUsage();
  while (performance.now() - start < 8400) {
    await delay(750);
    last = await read("&streamId=" + last.streamId + "&cursor=" + last.cursor +
      (mode === "wait" ? "&waitMs=2000" : ""));
    count++;
    bytes += Buffer.byteLength(JSON.stringify(last));
  }
  const idleElapsedMs = performance.now() - start;
  const cpu = process.cpuUsage(startedCpu);
  const wake = [], samples = [];
  for (const offset of [70, 280, 460, 600]) {
    const requested = performance.now();
    const timer = delay(offset).then(() => {
      const at = performance.now();
      tracker.apply({ source: "mock", sessionId: "test-" + offset, state: "working" });
      return at;
    });
    // Inject while a tray request is outstanding, or in the gap between
    // requests. Alternate offsets cover both windows over the four probes.
    if (offset >= 400) await delay(750);
    const firstRead = performance.now();
    last = await read("&streamId=" + last.streamId + "&cursor=" + last.cursor +
      (mode === "wait" ? "&waitMs=2000" : ""));
    if (!last.events.length) {
      await delay(750);
      last = await read("&streamId=" + last.streamId + "&cursor=" + last.cursor);
    }
    assert.deepEqual(last.events.map(e => e.session.id), ["test-" + offset]);
    const completed = performance.now(), recorded = await timer;
    wake.push(Math.round((completed - recorded) * 10) / 10);
    samples.push({ eventOffsetMs:offset, actualEventOffsetMs:Math.round(recorded-requested),
      firstReadOffsetMs:Math.round(firstRead-requested), roundElapsedMs:Math.round(completed-requested) });
  }
  console.log(JSON.stringify({ mode, node: process.version, retainedEvents: 1000, idleElapsedMs,
    idleRequests: count, idleJsonBytes: bytes, idleCpuMsPerMinute: (cpu.user + cpu.system) * 60 / idleElapsedMs,
    deliveryLatenciesMs: wake, samples }));
} finally { await bus.stop(); }
