/** Offline trial + first-frame sequencing with a synthetic decoder and stub HTTP. */
import test from "node:test";
import assert from "node:assert/strict";
import { runAvatarPipeline } from "./run.js";
import { summarizeGenerationSession, unknownStartFrames } from "./session.js";
import { CUSTOM_GENERATION_FAMILIES } from "./families.js";

const ids = ["welcome", "working", "waiting_user", "done"];
const reference = { bytes: new Uint8Array([1]), dataUrl: "data:image/png;base64,AQ==", mime: "image/png" };
const valid = { pass: true, motionOnly: false, issues: [] };
const defect = { pass: false, issues: ["角色缺失"], motionOnly: false, motionAssessment: "defect",
  first_frame: "角色", middle_frame: "缺失", last_frame: "缺失", endpoint_comparison: "角色消失" };

function fixture(t, { states = ["queued", "running"], optedIn = true, failImage = false,
  rejectTrial = false, checkpoint, onProgress, onImage, simulateBatch = false } = {}) {
  const families = simulateBatch ? CUSTOM_GENERATION_FAMILIES.map(item => item.family) : ids;
  const session = {
    config: { provider: "volcengine" }, automatic: true, referenceApproved: true, reference,
    distinctStartFrames: true, motionReviewEnabled: true, autoRepairMotion: false, prepareDuringTrial: optedIn,
    actions: {}, manifest: { entries: families.map(family => ({ family, prompt: "Action " + family })) },
  };
  const events = [], progress = [], saved = [], unexpected = [];
  const before = { fetch: globalThis.fetch, Image: globalThis.Image, document: globalThis.document };
  t.after(() => Object.assign(globalThis, before));
  t.mock.method(console, "error", () => {});
  // Keep media timeouts intact and eliminate only simulated poll sleeps.
  const timer = globalThis.setTimeout;
  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));
  if (simulateBatch) t.mock.timers.enable({ apis: ["Date", "setTimeout", "setInterval"], now: 1000 });
  else t.mock.method(globalThis, "setTimeout", (fn, ms, ...args) => timer(fn, [5000, 6000].includes(ms) ? 0 : ms, ...args));
  class Clip extends EventTarget {
    style = {}; duration = 5; videoWidth = 400; videoHeight = 300;
    setAttribute() {} pause() {} remove() {} removeAttribute() { this.src = ""; }
    load() { if (this.src) queueMicrotask(() => this.dispatchEvent(new Event("loadeddata"))); }
    set currentTime(_) { queueMicrotask(() => this.dispatchEvent(new Event("seeked"))); }
  }
  let encoded = 8, videoCount = 0;
  globalThis.Image = class {
    naturalWidth = 400; naturalHeight = 300;
    set src(_) { queueMicrotask(() => this.onload?.()); }
  };
  const canvas = { clearRect() {}, fillRect() {}, drawImage() {}, putImageData() {},
    getImageData: () => ({ data: new Uint8Array(4).fill(255) }) };
  globalThis.document = { body: { appendChild() {} }, createElement: type => type === "video" ? new Clip() : {
    getContext: () => canvas, toDataURL: () => reference.dataUrl,
    toBlob: cb => cb(new Blob([new Uint8Array([++encoded])])),
  }};
  let durable = {};
  const submitted = new Map();
  globalThis.fetch = async (url, init = {}) => {
    const event = { approved: !!durable.trialApproved, receipt: durable.actions?.welcome?.taskId };
    if (url.endsWith("/images/generations")) {
      const family = families.find(id => JSON.parse(init.body).prompt.includes("当前动作：" + id + "。"));
      events.push({ ...event, type: "image", family, reserved: durable.actions[family]?.startFrameIntent });
      if (failImage && family === "working") throw Error("lost receipt");
      if (simulateBatch) await pause(16_000);
      const override = await onImage?.(family, event);
      if (override) return override;
      return Response.json({ data: [{ b64_json: "Ag==" }] });
    }
    if (url.endsWith("/responses")) {
      const video = JSON.parse(init.body).input[0].content.filter(c => c.type === "input_image").length === 4;
      events.push({ ...event, type: video ? "video_review" : "image_review" });
      if (simulateBatch) await pause(video ? 6000 : 4000);
      return Response.json({ output_text: JSON.stringify(video && !event.approved && rejectTrial ? defect : valid) });
    }
    if (init.method === "POST" && url.endsWith("/contents/generations/tasks")) {
      events.push({ ...event, type: "video" });
      const id = "video-" + (++videoCount);
      submitted.set(id, Date.now());
      return Response.json({ id });
    }
    if (url.includes("/tasks/")) {
      if (simulateBatch) {
        events.push({ type: "poll" });
        const startedAt = submitted.get(url.split("/").pop());
        if (Date.now() - startedAt < 107_000) return Response.json({ status: "running" });
      } else if (url.endsWith("/video-1") && states.length) {
        const status = states.shift();
        events.push({ type: status });
        return Response.json({ status });
      }
      return Response.json({ status: "succeeded", content: { video_url: "https://fixture.invalid/test.mp4" } });
    }
    if (url === "https://fixture.invalid/test.mp4") return new Response(new Uint8Array([1,2,3]));
    unexpected.push("unexpected call");
    throw Error("Unexpected request");
  };
  t.after(() => assert.deepEqual(unexpected, []));
  const run = (options = {}) => runAvatarPipeline({
    imageFile: new File(["x"], "test.png", { type: "image/png" }), session, familyIds: families,
    automatic: true, distinctStartFrames: true,
    providerConfig: { provider: "volcengine", apiKey: "fixture", model: "doubao-seedance-2-0-fast-260128" },
    checkpoint: async current => { await checkpoint?.(current); durable = structuredClone(current); },
    onFamilyDone: async ({ family }) => saved.push(family.family),
    onProgress: p => { progress.push(p); onProgress?.(p); }, ...options,
  });
  return { session, run, events, saved, progress, images: () => events.filter(e => e.type === "image"),
    videos: () => events.filter(e => e.type === "video") };
}

test("eleven clean actions fit four waves including the trial, with no extra submissions or polling", async t => {
  const h = fixture(t, { simulateBatch: true, optedIn: false });
  const start = Date.now();
  let elapsed;
  const result = h.run().then(value => { elapsed = Date.now() - start; return value; });
  for (let tick = 0; tick < 700 && elapsed == null; tick++) {
    await new Promise(resolve => setImmediate(resolve));
    if (elapsed == null) t.mock.timers.tick(1000);
  }
  // At 16s per pose, 4s per pose review, 107s per render and 6s per
  // video check, the old three-slot pool used 680s and 165 status GETs.
  assert.ok(elapsed <= 560_000);
  assert.equal((await result).families.filter(f => f.ok).length, 11);
  assert.equal(h.images().length, 11);
  assert.equal(h.videos().length, 11);
  assert.equal(h.events.filter(e => e.type.endsWith("_review")).length, 22);
  assert.ok(h.events.filter(e => e.type === "poll").length <= 165);
  assert.ok(h.progress.some(p => p.concurrency === 4));
});

test("only two original images overlap a running, journaled trial and all four are reused", async t => {
  const h = fixture(t);
  const result = await h.run();
  assert.ok(result.families.every(f => f.ok));
  assert.deepEqual(h.images().map(e => e.family), ids);
  assert.ok(h.images().every(e => e.reserved));
  assert.deepEqual(h.images().map(e => e.approved), [false, false, false, true]);
  assert.ok(h.images().slice(1, 3).every(e => e.receipt === "video-1"));
  assert.ok(h.events.findIndex(e => e.type === "running") < h.events.indexOf(h.images()[1]));
  assert.deepEqual(h.videos().map(e => e.approved), [false, true, true, true]);
  assert.equal(h.events.filter(e => e.type === "image_review" && !e.approved).length, 1);
  assert.ok(h.progress.some(p => p.trialFamily === "welcome" && p.families.welcome.providerState === "queued"));
  assert.ok(h.progress.some(p => p.preparing === 1 && p.families.welcome.providerState === "running"));
  assert.ok(h.progress.some(p => p.families.waiting_user.status === "frame_ready" && p.completed === 0));
  assert.ok(!h.progress.some(p => p.completed === 0 && p.families.welcome.status === "done"));
  const calls = h.events.length;
  await h.run({ session: structuredClone(h.session) });
  assert.equal(h.events.length, calls);
});

test("an unapproved trial keeps prepared images and cannot spend on sibling videos or reviews", async t => {
  const h = fixture(t, { rejectTrial: true });
  await assert.rejects(h.run(), /视频检查未通过/);
  assert.equal(h.videos().length, 1);
  assert.equal(h.images().length, 3);
  assert.equal(summarizeGenerationSession(h.session).families.working.status, "frame_ready");
  const calls = h.events.length;
  await assert.rejects(h.run(), /视频检查未通过/);
  assert.equal(h.events.length, calls);
});

for (const [label, options, args] of [
  ["no opt-in", { optedIn: false }, {}],
  ["queue without running", { states: ["queued"] }, {}],
  ["manual trial confirmation", {}, { automatic: false, confirmTrial: async () => {} }],
  ["review recovery", {}, { retryReview: true }],
]) {
  test(label + " never prepays for a sibling", async t => {
    const h = fixture(t, options);
    await h.run(args);
    assert.deepEqual(h.images().map(e => e.approved), [false, true, true, true]);
  });
}

test("unknown first-frame submission is never reissued by a worker or on restart", async t => {
  const h = fixture(t, { failImage: true });
  const result = await h.run();
  assert.equal(result.families[1].ok, false);
  assert.deepEqual(unknownStartFrames(h.session), ["working"]);
  assert.deepEqual(h.images().filter(e => !e.approved).map(e => e.family), ["welcome", "working"]);
  assert.equal(h.videos().length, 3);
  await h.run({ retryReview: true });
  assert.equal(h.images().filter(e => e.family === "working").length, 1);
  assert.equal(h.videos().length, 3);
});

test("cancelling at the early reservation releases only the unused image intent", async t => {
  const controller = new AbortController();
  const h = fixture(t, { checkpoint(s) { if (s.actions.working?.startFrameIntent) controller.abort(); } });
  await assert.rejects(h.run({ signal: controller.signal }), { name: "AbortError" });
  assert.deepEqual(h.images().map(e => e.family), ["welcome"]);
  assert.equal(h.session.actions.working.startFrameIntent, undefined);
  assert.equal(h.session.actions.welcome.taskId, "video-1");
  assert.equal(h.session.trialApproved, undefined);
  await h.run();
  assert.deepEqual(h.images().map(e => e.approved), [false, true, true, true]);
  assert.equal(h.videos().length, 4);
});

test("a checkpoint error blocks all further purchases and preserves the trial receipt", async t => {
  const h = fixture(t, { checkpoint(s) { if (s.actions.working?.startFrameIntent) throw Error("write failed"); } });
  await assert.rejects(h.run(), /write failed/);
  assert.deepEqual(h.images().map(e => e.family), ["welcome"]);
  assert.equal(h.session.actions.welcome.taskId, "video-1");
  assert.deepEqual(unknownStartFrames(h.session), []);
  assert.equal(h.videos().length, 1);
});

test("a rate rejection cannot restart speculative work after a failed trial", async t => {
  const h = fixture(t, {
    rejectTrial: true,
    onImage(family) {
      if (family === "working") return Response.json({ error: { code: "ServerOverloaded" } }, { status: 429 });
    },
  });
  await assert.rejects(h.run(), /视频检查未通过/);
  assert.deepEqual(h.images().map(e => e.family), ["welcome", "working"]);
  assert.deepEqual(unknownStartFrames(h.session), []);
  assert.equal(h.videos().length, 1);
});

for (const releaseAt of ["queued", "approved"]) {
  test("an in-flight frame is joined once when the trial becomes " + releaseAt, { timeout: 2000 }, async t => {
    let release;
    const held = new Promise(resolve => { release = resolve; });
    const h = fixture(t, {
      states: ["running", "queued"],
      onImage(family) { if (family === "working") return held; },
      onProgress(p) {
        if (releaseAt === "queued" && p.families.welcome.providerState === "queued") release();
        if (releaseAt === "approved" && !p.trialFamily && p.families.waiting_user.status === "preparing_frame") release();
      },
    });
    const result = await h.run();
    assert.ok(result.families.every(f => f.ok));
    assert.deepEqual(h.images().map(e => e.approved), [false, false, true, true]);
    assert.equal(h.images().filter(e => e.family === "working").length, 1);
    assert.equal(h.events.filter(e => e.type === "image_review").length, 4);
    assert.equal(h.videos().length, 4);
  });
}
