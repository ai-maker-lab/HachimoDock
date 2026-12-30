// Offline lifecycle tests. Replace both the paid runner and transport.
import test from "node:test";
import assert from "node:assert/strict";
import vm from "node:vm";
import { loadGenerationTaskFixture } from "../../tests/generation-task-fixture.js";
import { createGenerationActivity, generationFailureReason } from "./generation-activity.js";
import { flushActivity } from "./client-activity.js";
import { publicGenerationConfig, generationSessionNeedsProtection, summarizeGenerationSession, canAutoResume } from "./avatar-pipeline/session.js";

test("only closed failure categories survive structured and localized errors", () => {
  for (const [error, expected] of [
    [{status:401}, "auth"], [{diagnostic:{status:403}}, "permission"], ["HTTP 429 private", "rate_limit"],
    ["HTTP 502 private", "provider"], ["HTTP 504", "timeout"], ["HTTP 404", "not_found"],
    ["HTTP 400", "invalid"], ["HTTP 402", "quota"], ["HTTP 409", "conflict"],
    [{diagnostic:{outcome:"transport_error"}}, "network"], [{cause:{diagnostic:{outcome:"timeout"}}}, "timeout"],
    [{code:"VIDEO_INSPECTION_DECODE_ERROR"}, "decode"], [{code:"VIDEO_INSPECTION_FRAME_TIMEOUT"}, "timeout"],
    [{code:"VIDEO_INSPECTION_DIMENSIONS_INVALID"}, "inspection"],
    [{code:"QUALITY_OUTPUT_INVALID"}, "parse"], ["试片自动检查未通过", "quality"],
    [{status:400,providerCode:"InputImageSensitiveContentDetected"}, "safety"],
    ["参考图未通过人像审核：private", "safety"], ["模型不可用", "model"],
    [{code:"APPEARANCE_EDIT_CONFLICT"}, "conflict"], ["本地保存失败", "save"],
    ["网络不可达", "network"], [{name:"QuotaExceededError"}, "storage"],
    [{name:"AbortError"}, "cancelled"], ["请先配置图片、分析和视频服务", "configuration"],
    [{get message(){throw Error("private");}}, "unknown"], ["private", "unknown"],
  ]) assert.equal(generationFailureReason(error), expected);
  assert.equal(generationFailureReason("private", "converting"), "conversion");
});

test("concurrent worker failures survive final saving status without exposing family, URL or task ID", () => {
  const rows = [];
  let now = 1;
  const run = createGenerationActivity(row => rows.push(row), () => now++);
  const send = (one, two, stage = "generating") => run.progress({
    stage, families: {private1: {status:one, error:"HTTP 429 private"}, private2:{status:two, taskId:"private-id"}},
  });
  send("submitting", "preparing_frame");
  send("polling", "submitting");
  send("polling", "polling");
  send("downloading", "polling");
  send("failed", "checking");
  send("failed", "done");
  send("failed", "done", "saving");
  run.stage("converting");
  run.finish({ partial:true });
  run.finish({ error:Error("unexpected duplicate") });
  assert.deepEqual(rows.filter(r => r.event === "video_poll").map(r => r.outcome), ["start","start","ok","ok"]);
  assert.deepEqual(rows.filter(r => r.outcome === "error").map(r => [r.event,r.reason]), [["download","rate_limit"]]);
  assert.deepEqual(rows.filter(r => r.event === "action_review").map(r => r.outcome), ["start","ok"]);
  assert.equal(rows.at(-1).outcome, "warning");
  assert.equal(rows.at(-1).reason, "rate_limit");
  assert.ok(rows.every(row => row.outcome === "start" || row.elapsedMs > 0));
  assert.doesNotMatch(JSON.stringify(rows), /private|http/i);
});

test("a cached clip and a receipt lookup do not count as video submissions", () => {
  const rows = [];
  const run = createGenerationActivity(row => rows.push(row));
  const actions = {a:{videoBytes:new Uint8Array([1])}, b:{taskId:"private"}};
  for (const [a,b] of [["submitting","submitting"],["checking","polling"],["saving","downloading"],["done","done"]]) {
    run.progress({stage:"generating",families:{a:{status:a}, b:{status:b}}},actions);
  }
  run.finish();
  assert.equal(rows.some(r => r.event === "video_submit"), false);
  assert.deepEqual(rows.filter(r => r.event === "video_poll").map(r => r.outcome), ["start","ok"]);
  assert.equal(rows.at(-1).outcome, "ok");
});

test("recording through the application allowlist cannot inject event or reason strings", async t => {
  const rows = [];
  globalThis.isTauri = true;
  globalThis.window = {__TAURI_INTERNALS__:{invoke(name, data) {
    assert.equal(name, "record_client_activity");
    rows.push(...data.events);
    return true;
  }}};
  t.after(() => {delete globalThis.window; delete globalThis.isTauri;});
  const run = createGenerationActivity();
  run.progress({stage:"processing", imageStage:"cloud_editing"});
  run.stage("private");
  run.finish({error:{requestStage:"private",message:"https://example.invalid/private",status:403}});
  assert.equal(await flushActivity(),true);
  assert.ok(rows.every(row => row.module === "generation"));
  assert.deepEqual(rows.map(row => [row.event,row.outcome]), [
    ["task","start"],["validating","start"],["validating","ok"],["image_edit","start"],["image_edit","error"],["task","error"],
  ]);
  assert.equal(rows.at(-1).reason,"permission");
  assert.doesNotMatch(JSON.stringify(rows),/private|example|http/i);
});

function harness(runAvatarPipeline, prepareSavedAppearance) {
  const rows = [];
  const context = vm.createContext({
    generationActivity:{createGenerationActivity:() => createGenerationActivity(row => rows.push(row))},
    recordDiagnostic:()=>{}, publicGenerationConfig, generationSessionNeedsProtection, summarizeGenerationSession,
    canAutoResume, clearTimeout, setTimeout, AbortController, crypto, runAvatarPipeline, prepareSavedAppearance,
    saveGenerationSession:async()=>{}, beginGenerationSession:async()=>{}, resolveThinkingModelName:()=>"private-model",
    saveAppearance:async()=>({id:"private-id"}),
  });
  const api = loadGenerationTaskFixture(context,
    "globalThis.api={startGenerationTask,abortGenerationTask,subscribeGenerationTask};");
  const start = input => new Promise(resolve => {
    const unsubscribe = api.subscribeGenerationTask(state => {
      if (state.status === "running" || state.status === "idle") return;
      unsubscribe();
      resolve(state);
    });
    api.startGenerationTask({imageFile:new File(["private"],"private.png"), providerConfig:{provider:"volcengine"},
      appearanceName:"private-name", ...input});
  });
  return {api, start, rows};
}

test("the real task records a failed trial inspection before its summary overwrites progress", async () => {
  const h = harness(async ({onProgress, session}) => {
    const progress = {stage:"generating",trialFamily:"welcome"};
    const report = status => onProgress({...progress, families:{welcome:{status, error:"private"}}});
    report("downloading");
    report("checking");
    session.actions.welcome = {inspectionFailure:{code:"VIDEO_INSPECTION_DECODE_ERROR"}, videoBytes:new Uint8Array([1])};
    report("failed");
    progress.stage = "saving";
    report("failed");
    return {families:[{family:"welcome",ok:false,error:"private"}]};
  });
  assert.equal((await h.start()).status, "failed");
  assert.equal(h.rows.some(r => r.event === "saving"), false);
  assert.ok(h.rows.some(r => r.event === "trial_review" && r.outcome === "error" && r.reason === "decode"));
  assert.equal(h.rows.at(-1).reason,"decode");
  assert.doesNotMatch(JSON.stringify(h.rows),/private|welcome/);
});

test("conversion-only recovery records conversion failure without starting a cloud worker", async () => {
  let calls = 0;
  const h = harness(async () => {calls++;}, async () => {throw "private ffmpeg failure";});
  const state = await h.start({session:{id:"recovery",appearanceId:"saved",phase:"conversion_failed",actions:{}}});
  assert.equal(calls,0);
  assert.equal(state.status,"failed");
  assert.deepEqual(h.rows.filter(r => r.outcome === "error").map(r => [r.event,r.reason]),
    [["converting","conversion"],["task","conversion"]]);
});

test("cancellation after a saved clip remains cancelled even when the UI presents a partial success", async () => {
  const h = harness(async ({onProgress,onFamilyDone,signal}) => {
    const family = {family:"welcome",videoBytes:new Uint8Array([1])};
    await onFamilyDone({family,manifest:{entries:[family]}});
    onProgress({stage:"generating", families:{working:{status:"polling"}}});
    h.api.abortGenerationTask();
    signal.throwIfAborted();
  });
  assert.equal((await h.start()).status, "completed");
  assert.deepEqual(h.rows.filter(r => r.outcome === "cancelled").map(r => r.event), ["video_poll","generating","task"]);
  assert.equal(h.rows.some(r => r.outcome === "error"),false);
});

test("early validation and direct provider errors close both phase and task exactly once", async () => {
  const h = harness(async () => assert.fail("no network permitted"));
  const state = await h.start({imageFile:null});
  assert.equal(state.status,"failed");
  assert.deepEqual(h.rows.filter(r => r.outcome === "error").map(r => r.event), ["validating","task"]);
  const rows = [];
  const run = createGenerationActivity(row => rows.push(row));
  run.stage("processing");
  run.finish({error:{cause:{diagnostic:{stage:"download",outcome:"transport_error"}}}});
  assert.ok(rows.some(row => row.event === "download" && row.reason === "network"));
  assert.doesNotThrow(() => {
    const muted = createGenerationActivity(() => {throw Error("unavailable logger");});
    muted.stage("thinking");
    muted.finish({error:Error("private")});
  });
});

test("image wait ticks do not obscure edits and a CDN failure retains the download stage", () => {
  const rows = [];
  const run = createGenerationActivity(row => rows.push(row));
  for (const imageStage of ["cloud_editing","cloud_waiting","cloud_retrying","cloud_waiting","cloud_downloading"]) {
    run.progress({stage:"processing", imageStage});
  }
  run.finish({error: {diagnostic:{stage:"download",outcome:"timeout"}}});
  assert.deepEqual(rows.filter(r => r.event === "image_edit").map(r => r.outcome), ["start","ok"]);
  assert.deepEqual(rows.filter(r => r.outcome === "error").map(r => [r.event,r.reason]),
    [["download","timeout"],["task","timeout"]]);
});
