/** All requests terminate in a fake desktop bridge, including signed media GETs. */
import test from "node:test";
import assert from "node:assert/strict";
import { runVolcanoFamily } from "./volcano.js";
import { runKlingFamily } from "./kling.js";
import { runCustomFamily } from "./custom.js";
import { createRenderTiming } from "./provider-transport.js";

const id = "task-a";
const stale = "https://media.invalid/old?token=temporary";
const fresh = "https://media.invalid/new?token=updated";
const bytes = new Uint8Array([0, 0, 0, 24, 102, 116, 121, 112, 105, 115, 111, 109]);
const config = { apiKey: "fixture", baseUrl: "https://tasks.invalid", model: "fixture" };
const providers = {
  volcano: {
    run: options => runVolcanoFamily({ config, ...options }),
    receipt: { data: { id } },
    ready: video_url => ({ status: "succeeded", content: { video_url } }),
  },
  kling: {
    run: options => runKlingFamily({ config: { apiKey: "fixture", model: "kling-4.0", watermark: true }, ...options }),
    receipt: { code: 0, data: { id } },
    ready: watermark_url => ({ code: 0, data: [{ id, status: "succeeded", outputs: [
      { type: "video", url: "https://media.invalid/plain" }, { type: "video", watermark_url },
    ] }] }),
  },
  custom: {
    run: options => runCustomFamily({ config, ...options }),
    receipt: { task_id: id },
    ready: url => ({ status: "completed", data: [{ url }] }),
  },
};

function bridge(t, responses, clock) {
  if (clock) t.mock.method(Date, "now", () => clock.now);
  const calls = [];
  const oldWindow = globalThis.window;
  const oldTimer = globalThis.setTimeout;
  const oldFetch = globalThis.fetch;
  async function invoke(command, args) {
    const download = command === "download_bytes";
    calls.push(download ? args.url : args.method);
    const reply = responses.shift();
    if (reply === undefined) throw Error("unexpected bridge call");
    if (reply.failure) {
      throw Error("PET_HTTP_DIAGNOSTIC:" + JSON.stringify({ diagnostic: {
        stage: download ? "download" : "video_poll", outcome: reply.failure, status: reply.status,
      } }));
    }
    if (download) return reply;
    return { status: reply.http || 200, body: typeof reply === "string" ? reply : JSON.stringify(reply) };
  }
  globalThis.window = { __TAURI_INTERNALS__: { invoke } };
  globalThis.fetch = async () => { throw Error("network disabled"); };
  globalThis.setTimeout = (fn, ms, ...args) => {
    if (clock) clock.now += ms;
    return oldTimer(fn, clock || ms >= 2000 ? 0 : ms, ...args);
  };
  t.after(() => {
    globalThis.window = oldWindow;
    globalThis.fetch = oldFetch;
    globalThis.setTimeout = oldTimer;
  });
  return calls;
}

for (const [name, { run, receipt, ready }] of Object.entries(providers)) {
  test(name + " recovers transport loss, malformed JSON and late links using only GETs", async t => {
    const calls = bridge(t, [receipt, { failure: "transport_error" }, "{", ready(), ready(fresh), bytes]);
    const result = await run();
    assert.equal(result.taskId, id);
    assert.deepEqual(result.videoBytes, bytes);
    assert.deepEqual(calls, ["POST", "GET", "GET", "GET", "GET", fresh]);
  });

  test(name + " replaces an expired signed URL from the same task exactly once", async t => {
    const calls = bridge(t, [receipt, ready(stale), { failure: "http_error", status: 403 }, ready(fresh), bytes]);
    const result = await run();
    assert.equal(result.videoUrl, fresh);
    assert.deepEqual(calls, ["POST", "GET", stale, "GET", fresh]);
  });

  test(name + " stops if the refreshed URL is still expired", async t => {
    const calls = bridge(t, [receipt, ready(stale), { failure: "http_error", status: 410 }, ready(stale)]);
    await assert.rejects(run(), e => e.recoverableQuery && !e.message.includes("temporary"));
    assert.deepEqual(calls, ["POST", "GET", stale, "GET"]);
  });

  test(name + " does not retry authentication failure or expose the query body", async t => {
    const calls = bridge(t, [receipt, { http: 401, message: "private-content" }]);
    await assert.rejects(run(), e => /HTTP 401/.test(e.message) && !e.message.includes("private-content"));
    assert.deepEqual(calls, ["POST", "GET"]);
  });

  test(name + " rejects an oversized download without refreshing or retrying it", async t => {
    const calls = bridge(t, [receipt, ready(fresh), { failure: "invalid_output", status: 200 }]);
    await assert.rejects(run(), e => e.diagnostic?.outcome === "invalid_output" && !e.recoverableQuery);
    assert.deepEqual(calls, ["POST", "GET", fresh]);
  });

  test(name + " never resubmits after an ambiguous create response", async t => {
    const calls = bridge(t, [{ http: 503 }]);
    await assert.rejects(run(), e => e.status === 503 && /HTTP 503/.test(e.message));
    assert.deepEqual(calls, ["POST"]);
  });

  if (name === "custom") continue;
  test(name + " saves the task before polling and resumes it without another POST", async t => {
    const calls = bridge(t, [receipt, ready(fresh), bytes]);
    let saved;
    await assert.rejects(run({ onSubmitted: async value => {
      await Promise.resolve();
      saved = value;
      throw Error("checkpoint");
    } }), /checkpoint/);
    assert.equal(saved, id);
    assert.deepEqual(calls, ["POST"]);
    const result = await run({ resumeTaskId: saved, onSubmitted: () => assert.fail("duplicate receipt") });
    assert.equal(result.raw.submit, null);
    assert.deepEqual(calls, ["POST", "GET", fresh]);
  });
}

test("Volcano ignores echoed input and preview links while selecting a video", async t => {
  const calls = bridge(t, [{ status: "succeeded", input: { url: stale }, thumbnail_url: stale,
    content: [{ type: "image", url: stale }, { type: "video", video_url: { url: fresh } }] }, bytes]);
  await providers.volcano.run({ resumeTaskId: id });
  assert.deepEqual(calls, ["GET", fresh]);
});

test("Kling waits for the requested task and never downloads a different task's output", async t => {
  const other = providers.kling.ready(stale);
  other.data[0].id = "other";
  const calls = bridge(t, [other, providers.kling.ready(fresh), bytes]);
  await providers.kling.run({ resumeTaskId: id });
  assert.deepEqual(calls, ["GET", "GET", fresh]);
});

test("custom preview URLs are ignored until rendering is complete", async t => {
  const { run, receipt, ready } = providers.custom;
  const calls = bridge(t, [receipt, { ...ready(stale), status: "processing" }, ready(fresh), bytes]);
  await run();
  assert.deepEqual(calls, ["POST", "GET", "GET", fresh]);
});

test("a synchronous custom provider has no receipt to query, even on a failed download", async t => {
  const calls = bridge(t, [providers.custom.ready(stale), { failure: "http_error", status: 403 }]);
  await assert.rejects(providers.custom.run());
  assert.deepEqual(calls, ["POST", stale]);
});

for (const [label, data] of Object.entries({
  empty: new Uint8Array(), zeroes: new Uint8Array(128), text: new TextEncoder().encode("下载地址已过期"),
  html: new TextEncoder().encode("  <!DOCTYPE html>expired"),
  json: new TextEncoder().encode('{"error":"temporary"}'), jpeg: new Uint8Array([255, 216, 255, 224]),
})) {
  test("HTTP 200 " + label + " is not a successful video", async t => {
    const { run, ready } = providers.volcano;
    const calls = bridge(t, [ready(stale), data, ready(fresh), data]);
    const stages = [];
    await assert.rejects(run({ resumeTaskId: id, onStage: event => stages.push(event.stage) }),
      e => e.recoverableQuery && !e.message.includes("temporary"));
    assert.ok(!stages.includes("done"));
    assert.deepEqual(calls, ["GET", stale, "GET", fresh]);
  });
}

test("cancel after committing a paid receipt stops before the first read", async t => {
  const controller = new AbortController();
  const { run, receipt } = providers.kling;
  const calls = bridge(t, [receipt]);
  await assert.rejects(run({ signal: controller.signal, onSubmitted: async () => controller.abort() }),
    { name: "AbortError" });
  assert.deepEqual(calls, ["POST"]);
});

test("a failed refresh cannot restart downloads from a known stale address", async t => {
  const { run, ready } = providers.volcano;
  const calls = bridge(t, [ready(stale), { failure: "http_error", status: 403 }, { http: 401 }]);
  await assert.rejects(run({ resumeTaskId: id }), e => e.recoverableQuery === false && /HTTP 401/.test(e.message));
  assert.deepEqual(calls, ["GET", stale, "GET"]);
});

test("GET retries are bounded and retain the ability to resume a known ID", async t => {
  const calls = bridge(t, Array(4).fill({ failure: "timeout", status: 200 }));
  await assert.rejects(providers.volcano.run({ resumeTaskId: id }), e => e.recoverableQuery === true);
  assert.deepEqual(calls, Array(4).fill("GET"));
});

test("malformed saved task IDs cannot fall through to a new submission", async t => {
  const calls = bridge(t, []);
  for (const provider of [providers.volcano, providers.kling]) {
    await assert.rejects(provider.run({ resumeTaskId: "" }), /任务/);
  }
  assert.deepEqual(calls, []);
});

test("an interrupted download can recover a valid response on the second GET", async t => {
  const { run, ready } = providers.kling;
  const calls = bridge(t, [ready(fresh), { failure: "timeout", status: 200 }, bytes]);
  const result = await run({ resumeTaskId: id });
  assert.deepEqual(result.videoBytes, bytes);
  assert.deepEqual(calls, ["GET", fresh, fresh]);
});

for (const name of ["volcano", "kling"]) {
  const { run, receipt, ready } = providers[name];
  const state = status => name === "volcano" ? { status } : { code: 0, data: [{ id, status }] };

  test(name + " learns from fresh rendering only, polling less until the completion window", async t => {
    const timing = createRenderTiming();
    const clock = { now: 0 };
    const running = state("running");
    const calls = bridge(t, [
      receipt, state("queued"), ...Array(14).fill(running), ready(fresh), bytes,
      receipt, ...Array(10).fill(running), ready(fresh), bytes,
      running, ready(fresh), bytes,
    ], clock);
    await run({ timing });
    assert.equal(timing.expectedMs, 110_000); // no queue time
    const intervals = [];
    await run({ timing, onStage: ({ stage, detail }) => {
      if (stage === "polling" && detail.attempt) intervals.push(detail.nextPollMs);
    } });
    assert.deepEqual(intervals, [5, 15, 15, 15, 15, 15, 15, 4, 4, 4].map(s => s * 1000));
    assert.equal(timing.expectedMs, 107_000);
    await run({ timing, resumeTaskId: id });
    assert.equal(timing.expectedMs, 107_000);
    assert.equal(calls.filter(c => c === "POST").length, 2);
  });

  test(name + " distinguishes a long queue from actual rendering and reports only safe progress", async t => {
    const clock = { now: 0 };
    const calls = bridge(t, [
      receipt, ...Array(6).fill(state(name === "kling" ? "submitted" : "pending")),
      ...Array(7).fill(state("processing")), ready(fresh), bytes,
    ], clock);
    const events = [];
    await run({ onStage: event => events.push(event) });
    const details = events.filter(event => event.stage === "polling").map(event => event.detail);
    assert.deepEqual(details.map(d => d.attempt), Array.from({ length: 14 }, (_, i) => i));
    assert.ok(details.every(d => d.taskId === id));
    assert.equal(details[0].providerState, "unknown");
    assert.equal(details[1].providerState, "queued");
    assert.equal(details[6].elapsedMs, 30_000);
    assert.equal(details[6].pressure, "overloaded");
    assert.equal(details[6].nextPollMs, 12_000);
    assert.equal(details[7].providerState, "running");
    assert.equal(details[7].pressure, undefined);
    assert.equal(details[7].nextPollMs, 5_000);
    assert.equal(details[13].elapsedMs, 72_000);
    assert.equal(details[13].nextPollMs, 10_000);
    assert.equal(clock.now, 82_000);
    assert.doesNotMatch(JSON.stringify(events), /token|media\.invalid|fixture|processing|submitted/);
    assert.deepEqual(calls, ["POST", ...Array(14).fill("GET"), fresh]);
  });

  test(name + " backs off for rate limits and overload on the existing task", async t => {
    const timing = createRenderTiming();
    const calls = bridge(t, [
      state("running"), { http: 429, message: "private-response" }, { http: 503 }, { failure: "timeout" },
      state("running"), ready(fresh), bytes,
    ], { now: 0 });
    const details = [];
    await run({ resumeTaskId: id, timing, onStage: ({ stage, detail }) => {
      if (stage === "polling") details.push(detail);
    } });
    assert.deepEqual(details.map(d => [d.pressure, d.nextPollMs]), [
      [undefined, 0], [undefined, 5_000], ["rate_limited", 15_000],
      ["overloaded", 20_000], ["retrying", 20_000], [undefined, 10_000],
    ]);
    assert.ok(details.slice(1).every(d => d.providerState === "running"));
    assert.equal(timing.expectedMs, undefined);
    assert.doesNotMatch(JSON.stringify(details), /private-response/);
    assert.deepEqual(calls, [...Array(6).fill("GET"), fresh]);
  });

  test(name + " stops at the original 20-minute deadline including retry delays", async t => {
    const clock = { now: 0 };
    const calls = bridge(t, [state("running"), state("running"), { http: 429 }], clock);
    const details = [];
    await assert.rejects(run({ resumeTaskId: id, onStage: ({ stage, detail }) => {
      if (stage !== "polling") return;
      details.push(detail);
      // Simulate suspension of the app and a later resume.
      if (detail.attempt === 1) clock.now = 20 * 60_000 - 40_000;
    } }), e => e.recoverableQuery === true && /超时/.test(e.message));
    assert.equal(details[2].nextPollMs, 30_000);
    assert.equal(details[3].nextPollMs, 5_000);
    assert.equal(clock.now, 20 * 60_000);
    assert.deepEqual(calls, ["GET", "GET", "GET"]);
  });

  test(name + " cancellation during a read retry never starts another request", async t => {
    const controller = new AbortController();
    const calls = bridge(t, [receipt, { http: 429 }]);
    await assert.rejects(run({ signal: controller.signal, onStage: ({ detail }) => {
      if (detail?.pressure === "rate_limited") controller.abort();
    } }), { name: "AbortError" });
    assert.deepEqual(calls, ["POST", "GET"]);
  });
}

test("unrecognized Volcano states never reach progress as raw text", async t => {
  const { run, ready } = providers.volcano;
  const events = [];
  const calls = bridge(t, [{ status: "unknown-private-content" }, ready(fresh), bytes]);
  await run({ resumeTaskId: id, onStage: event => events.push(event) });
  assert.equal(events[1].detail.providerState, "unknown");
  assert.equal(events[1].detail.attempt, 1);
  assert.doesNotMatch(JSON.stringify(events), /unknown-private-content/);
  assert.deepEqual(calls, ["GET", "GET", fresh]);
});

test("terminal query errors do not forward private service messages", async t => {
  const message = "private-response";
  const calls = bridge(t, [
    { status: "failed", error: { message } },
    { code: 1, message }, { code: 0, data: [{ id, status: "failed", message }] },
  ]);
  for (const provider of [providers.volcano, providers.kling, providers.kling]) {
    await assert.rejects(provider.run({ resumeTaskId: id }), e =>
      !e.recoverableQuery && !e.message.includes(message));
  }
  assert.deepEqual(calls, ["GET", "GET", "GET"]);
});
