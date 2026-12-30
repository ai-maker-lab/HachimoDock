/** Offline state-machine regression. Storage is injected; no generation or user data. */
import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { reserveAppearance, assertNoActiveAction } from "./appearance-jobs.js";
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
  loadGenerationTaskFixture(context, "\nglobalThis.api={abortGenerationTask,startGenerationTask,dismissGenerationSession,resumeGenerationTask,getGenerationTask};");
  return context.api;
}
const image = new Uint8Array([1]);
const credentialVersion = crypto.randomUUID();
const account = JSON.stringify(["volcengine", credentialVersion, credentialVersion]);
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
  const api = harness({loadGenerationSession: async () => ({id: "old", account: JSON.stringify(["volcengine", credentialVersion, ""]), original: { bytes: image }, config: {provider: "volcengine"}, skipProcessing:true}),
    saveGenerationSession: () => new Promise(() => {}),
    loadProviderConfig: () => ({credentialVersion}), loadArkImageConfig: () => ({}), resumeGenerationImageEdit: () => ({})});
  await api.resumeGenerationTask();
  assert.equal(api.getGenerationTask().status, "running");
});

test("a partial task with an unknown first frame only resumes after explicit consent", async () => {
  const session = {
    id: "existing", account, phase: "partial", appearanceId: "saved", distinctStartFrames: true, automatic: true,
    original: { bytes: image },
    config: { provider: "volcengine" },
    actions: { welcome: { videoBytes: new Uint8Array([1]) }, done: { failed: true, startFrameIntent: true } },
    manifest: { entries: [{ family: "welcome" }, { family: "done" }] },
  };
  const before = structuredClone(session);
  const prompts = [];
  const api = harness({
    loadGenerationSession: async () => session,
    loadProviderConfig: () => ({credentialVersion}), loadArkImageConfig: () => ({}), resumeGenerationImageEdit: () => ({}),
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

test("paid clip repair requires the confirmed job and exact families, then reserves only those clips", async () => {
  const session = {
    id:"current-job", account, phase:"partial", appearanceId:"saved-repair", automatic:true, trialApproved:true, distinctStartFrames:true,
    config:{provider:"volcengine"}, original:{bytes:image}, referenceApproved:true,
    reference:{bytes:image,dataUrl:"approved"}, manifest:{entries:[{family:"welcome"},{family:"working"},{family:"done"}]},
    actions:{welcome:{videoBytes:image,validated:true},working:{videoBytes:image,taskId:"known",reviewMotion:true,
      motionQuality:{pass:false,issues:["静止"]}},done:{intent:true}},
  };
  const reserved=deferred();
  const api=harness({
    loadGenerationSession:async()=>session,loadProviderConfig:()=>({credentialVersion}),loadArkImageConfig:()=>({}),
    resumeGenerationImageEdit:()=>({}),saveGenerationSession:async s=>{reserved.resolve(s);await new Promise(()=>{});},
  });
  const before=structuredClone(session);
  const consent={repairMotion:true,expectedId:session.id,expectedMotionFamilies:["working"]};
  for(const wrong of [{expectedId:"other"},{expectedMotionFamilies:[]},{expectedMotionFamilies:["welcome"]},
    {expectedMotionFamilies:["working","done"]},{regenerateRejected:true}]){
    await assert.rejects(api.resumeGenerationTask("current",{...consent,...wrong}),/任务已变更|待补做的动作已变化/);
  }
  await api.resumeGenerationTask("current",{...consent,automaticResume:true});
  assert.deepEqual(session,before);
  await api.resumeGenerationTask("current",consent);
  const snap=await reserved.promise;
  assert.deepEqual([...snap.frameRepair.families],["working"]);
  assert.equal(snap.actions.working.rejectedClip.taskId,"known");
  assert.equal(snap.actions.working.motionAttempt,1);
  assert.deepEqual(snap.actions.welcome,before.actions.welcome);
  assert.deepEqual(snap.actions.done,before.actions.done);
});

test("partial appearance stays protected across navigation and cancellation until the writer settles", async () => {
  const first = deferred(), writer = deferred();
  const api = harness({
    beginGenerationSession: async () => {},
    resolveThinkingModelName: () => "",
    saveAppearance: async ({ appearanceId }) => ({ id: appearanceId }),
    runAvatarPipeline: async ({ session, onFamilyDone, signal }) => {
      const family = { family: "welcome", videoBytes: image };
      await onFamilyDone({ family, manifest: { entries: [family] } });
      first.resolve(session.appearanceId);
      await writer.promise;
      signal.throwIfAborted();
    },
  });
  api.startGenerationTask(input);
  const id = await first.promise;
  assert.ok(id);
  assert.equal(api.getGenerationTask().appearanceId, id);
  assert.throws(() => assertNoActiveAction(id), /整套/);
  api.abortGenerationTask();
  assert.throws(() => reserveAppearance(id, "delete"), /整套/);
  writer.resolve();
  await new Promise(resolve => setImmediate(resolve));
  assertNoActiveAction(id);
});

test("resume cannot write during a delete even if the session ID differs from the appearance", () => {
  const api = harness();
  const lease = reserveAppearance("on-disk", "delete");
  assert.throws(() => api.startGenerationTask({ ...input, session: { id: "job", appearanceId: "on-disk" } }), /删除/);
  assert.equal(api.getGenerationTask().status, "idle");
  lease.release();
});
