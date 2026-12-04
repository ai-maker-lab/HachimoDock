/** Offline state-machine regression. Storage is injected; no generation or user data. */
import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { canAutoResume, summarizeGenerationSession, unknownStartFrames } from "./avatar-pipeline/session.js";
import { loadGenerationTaskFixture } from "../../tests/generation-task-fixture.js";

function deferred() {
  let resolve, reject;
  const promise = new Promise((ok, fail) => { resolve = ok; reject = fail; });
  return { promise, resolve, reject };
}
function harness(overrides = {}) {
  const context = vm.createContext({ AbortController, Date, crypto: globalThis.crypto,
    clearTimeout, setTimeout, console, recordDiagnostic() {},
    CUSTOM_GENERATION_FAMILIES: [{ family: "welcome" }],
    loadGenerationSession: async () => ({ id: "old", config: { provider: "volcengine" } }),
    saveGenerationSession: async () => {}, beginGenerationSession: () => new Promise(() => {}),
    publicGenerationConfig: () => ({}), canAutoResume, summarizeGenerationSession, unknownStartFrames, ...overrides });
  loadGenerationTaskFixture(context, "\nglobalThis.api={startGenerationTask,dismissGenerationSession,resumeGenerationTask,getGenerationTask};");
  return context.api;
}
const image = new Uint8Array([1]);
const input = { imageFile: new File([image], "fixture.png"), appearanceName: "new", providerConfig: { provider: "volcengine" } };

test("new generation cannot overtake a pending dismissal read", async () => {
  const read = deferred(), api = harness({ loadGenerationSession: () => read.promise });
  const dismissal = api.dismissGenerationSession();
  assert.throws(() => api.startGenerationTask(input), /任务记录/);
  read.resolve({ id: "old" }); await dismissal;
  api.startGenerationTask(input);
  assert.equal(api.getGenerationTask().status, "running");
});

test("new generation cannot overtake a pending dismissal write", async () => {
  const write = deferred(), entered = deferred();
  const api = harness({ saveGenerationSession: () => { entered.resolve(); return write.promise; } });
  const dismissal = api.dismissGenerationSession(); await entered.promise;
  assert.throws(() => api.startGenerationTask(input), /任务记录/);
  write.resolve(); await dismissal;
  api.startGenerationTask(input);
  assert.equal(api.getGenerationTask().status, "running");
});

test("failed dismissal releases the transition without hiding the failure", async () => {
  const api = harness({ saveGenerationSession: async () => { throw Error("storage failure"); } });
  await assert.rejects(api.dismissGenerationSession(), /storage failure/);
  api.startGenerationTask(input);
  assert.equal(api.getGenerationTask().status, "running");
});

test("dismissal cannot race a resume loading its checkpoint", async () => {
  const read = deferred(); let reads = 0;
  const api = harness({ loadGenerationSession: () => { reads++; return read.promise; } });
  const resume = api.resumeGenerationTask();
  const dismissal = api.dismissGenerationSession();
  const observedReads = reads;
  read.resolve(null); await Promise.all([resume, dismissal]);
  assert.equal(observedReads, 1);
  api.startGenerationTask(input);
  assert.equal(api.getGenerationTask().status, "running");
});

test("resume releases its reservation before starting the restored task", async () => {
  const api = harness({loadGenerationSession: async () => ({id: "old", original: { bytes: image }, config: {provider: "volcengine"}, skipProcessing:true}),
    saveGenerationSession: () => new Promise(() => {}),
    loadProviderConfig: () => ({}), loadArkImageConfig: () => ({}), resumeGenerationImageEdit: () => ({})});
  await api.resumeGenerationTask();
  assert.equal(api.getGenerationTask().status, "running");
});

test("a partial task with an unknown first frame only resumes after explicit consent", async () => {
  const session = {
    id: "existing", phase: "partial", appearanceId: "saved", distinctStartFrames: true, automatic: true,
    original: { bytes: image },
    config: { provider: "volcengine" },
    actions: { welcome: { videoBytes: new Uint8Array([1]) }, done: { failed: true, startFrameIntent: true } },
    manifest: { entries: [{ family: "welcome" }, { family: "done" }] },
  };
  const before = structuredClone(session);
  const prompts = [];
  const api = harness({
    loadGenerationSession: async () => session,
    loadProviderConfig: () => ({}), loadArkImageConfig: () => ({}), resumeGenerationImageEdit: () => ({}),
    saveGenerationSession: () => new Promise(() => {}),
  });
  await api.resumeGenerationTask("current", { automaticResume: true, confirmUnknownFrames: () => assert.fail("automatic prompt") });
  await api.resumeGenerationTask();
  await api.resumeGenerationTask("current", { confirmUnknownFrames: count => { prompts.push(count); return false; } });
  assert.deepEqual(session, before);
  assert.equal(api.getGenerationTask().status, "idle");
  await api.resumeGenerationTask("current", { confirmUnknownFrames: count => { prompts.push(count); return true; } });
  assert.deepEqual(prompts, [1, 1]);
  assert.equal(api.getGenerationTask().status, "running");
  assert.equal(session.actions.done.startFrameIntent, true);
});
