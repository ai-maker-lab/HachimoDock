/** All requests terminate in a fake desktop bridge, including signed media GETs. */
import test from "node:test";
import assert from "node:assert/strict";
import { runVolcanoFamily } from "./volcano.js";
import { runKlingFamily } from "./kling.js";
import { runCustomFamily } from "./custom.js";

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

function bridge(t, responses) {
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
  globalThis.setTimeout = (fn, ms, ...args) => oldTimer(fn, ms >= 2000 ? 0 : ms, ...args);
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
    await assert.rejects(run(), /HTTP 503/);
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
