/**
 * [Input] Raw provider and per-family generation errors.
 * [Output] Regression coverage for durable reference images, model-specific failures, manual MP4 guidance and skipped-action summaries.
 * [Pos] test node in pc/src/lib
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { loadGenerationTaskFixture } from "../../tests/generation-task-fixture.js";
import { recordDiagnostic } from "./avatar-pipeline/diagnostics.js";
import { publicGenerationConfig, generationSessionNeedsProtection, summarizeGenerationSession, canAutoResume } from "./avatar-pipeline/session.js";
import {
  buildAllFamiliesFailedMessage,
  normalizeGenerationErrorMessage,
} from "./generation-task.js";

const sourceImage = new File([new Uint8Array([1, 2, 3])], "fixture.png", { type: "image/png" });

test('automatic task saves every clip, converts once, and conversion-only recovery makes no model calls',async()=>{
  let stored, runs=0, saves=0, replacements=0, conversions=0, failConversion=true;
  const entries=Array.from({length:11},(_,i)=>({family:`fixture-${i}`,prompt:'fixture'}));
  const context=vm.createContext({recordDiagnostic,publicGenerationConfig,generationSessionNeedsProtection,summarizeGenerationSession,canAutoResume,clearTimeout,setTimeout,
    crypto:{randomUUID:()=> 'auto-fixture'},AbortController,resolveThinkingModelName:()=> 'fixture',
    beginGenerationSession:async s=>{stored=structuredClone(s);},saveGenerationSession:async s=>{stored=structuredClone(s);},
    saveAppearance:async data=>{assert.equal(data.deferPreparation,true);saves++;return {id:'saved'};},
    replaceFamilyVideo:async data=>{assert.equal(data.deferPreparation,true);replacements++;},
    prepareSavedAppearance:async()=>{conversions++;if(failConversion)throw Error('fixture conversion failed');},
    runAvatarPipeline:async options=>{
      runs++;assert.equal(options.automatic,true);assert.equal(options.confirmReference,undefined);assert.equal(options.confirmTrial,undefined);
      assert.equal(options.styleDescription,'水彩风格');assert.equal(options.session.reference.dataUrl,'data:image/png;base64,AQ==');
      assert.equal(options.distinctStartFrames,true);
      const families=entries.map(e=>({...e,ok:true,videoBytes:new Uint8Array([1]),taskId:e.family}));
      options.session.manifest={entries};
      for(const family of families){options.session.actions[family.family]=family;await options.onFamilyDone({persona:{},manifest:{entries},imagePayload:{},family});}
      return {families};
    },
  });
  loadGenerationTaskFixture(context, '\nglobalThis.api={run:async(input)=>{activeController=new AbortController();return runTask(input);},getGenerationTask};');
  const input={imageFile:sourceImage,providerConfig:{provider:'volcengine'},appearanceName:'fixture',styleDescription:'水彩风格',referencePreview:{bytes:new Uint8Array([1]),dataUrl:'data:image/png;base64,AQ=='}};
  await context.api.run(input);
  assert.equal(runs,1);assert.equal(saves,1);assert.equal(replacements,10);assert.equal(conversions,1);
  assert.equal(stored.phase,'conversion_failed');assert.equal(stored.finished,undefined);
  assert.deepEqual(stored.original.bytes, new Uint8Array([1, 2, 3]));
  assert.equal(stored.imageFile, undefined);
  failConversion=false;
  await context.api.run({...input,session:stored});
  assert.equal(runs,1);assert.equal(saves,1);assert.equal(replacements,10);assert.equal(conversions,2);
  assert.equal(stored.finished,true);assert.equal(context.api.getGenerationTask().status,'completed');
  assert.equal(context.api.getGenerationTask().progress.stage,'completed');
  assert.match(context.api.getGenerationTask().progress.message,/整套动画和设备格式已准备完成/);
  assert.doesNotMatch(context.api.getGenerationTask().progress.message,/正在准备/);
  await context.api.run(input);
  assert.equal(runs,2);assert.equal(context.api.getGenerationTask().status,'completed');
  assert.equal(context.api.getGenerationTask().progress.completed,11);
  assert.match(context.api.getGenerationTask().progress.message,/整套动画和设备格式已准备完成/);
});

test("failed preprocessing releases durable task lock and a fresh request reaches the pipeline", async () => {
  let stored={id:'legacy',imageIntent:true,actions:{}}; let runs=0; const archived=[];
  const context=vm.createContext({recordDiagnostic,publicGenerationConfig,generationSessionNeedsProtection,summarizeGenerationSession,canAutoResume,clearTimeout,setTimeout,
    crypto:{randomUUID:()=>`fresh-${runs}`},AbortController,
    loadGenerationSession:async()=>stored,saveGenerationSession:async s=>{stored=structuredClone(s);},
    beginGenerationSession:async s=>{archived.push(structuredClone(stored));stored=structuredClone(s);},
    runAvatarPipeline:async()=>{runs++;throw Error('fixture preprocessing failure');},
  });
  loadGenerationTaskFixture(context, '\nglobalThis.api={run:async(input)=>{activeController=new AbortController();return runTask(input);},getGenerationTask};');
  const input={imageFile:sourceImage,appearanceName:'new',providerConfig:{provider:'volcengine'},skipProcessing:true};
  const missing = { arrayBuffer: async () => { throw new DOMException("internal path", "NotReadableError"); } };
  await assert.rejects(context.api.run({...input,imageFile:missing}), /重新选择图片.*尚未提交付费请求/);
  assert.equal(runs, 0);
  assert.equal(archived.length, 0);
  await context.api.run(input);
  assert.equal(runs,1);assert.equal(stored.dismissed,true);assert.equal(stored.terminalFailure,true);
  assert.equal(context.api.getGenerationTask().resumable,false);
  await context.api.run(input);assert.equal(runs,2);
  stored={actions:{welcome:{intent:true,taskId:'accepted'}}};
  await context.api.run(input);
  assert.equal(runs,3);assert.equal(archived.at(-1).actions.welcome.taskId,'accepted');
  stored={id:'legacy-http-400-or-unknown',actions:{welcome:{intent:true}}};
  await context.api.run(input);
  assert.equal(runs,4);assert.equal(archived.at(-1).actions.welcome.intent,true);
});

test("wizard defaults to full subject cleaning and warns before explicit original-image mode",()=>{
  const source=readFileSync(new URL('../CustomAvatarWizard.jsx',import.meta.url),'utf8');
  assert.match(source,/\[removeBg, setRemoveBg\] = useState\(true\)/);
  assert.match(source,/skipProcessing: !processBackground/);
  assert.match(source,/图片处理费用/);
  assert.match(source,/原图中的手、桌面、人物和杂物可能进入视频/);
  assert.doesNotMatch(source,/云端不可用时会保留原图继续生成/);
});

test("checkpoint read failure is visible and retry shares a single read without resubmission", async () => {
  let reads = 0, resolveRead;
  const context = vm.createContext({recordDiagnostic, summarizeGenerationSession, canAutoResume, clearTimeout,
    setTimeout: () => assert.fail("a read retry must not schedule cloud work"),
    loadGenerationSession: async () => {
      if (++reads === 1) throw Error("temporary read failure");
      return new Promise(resolve => { resolveRead = resolve; });
    },
  });
  const api = loadGenerationTaskFixture(context, "globalThis.api={initializeGenerationRecovery,getGenerationTask};");
  await api.initializeGenerationRecovery();
  assert.equal(api.getGenerationTask().recoveryReadError, "temporary read failure");
  const retry = api.initializeGenerationRecovery();
  assert.equal(retry, api.initializeGenerationRecovery());
  resolveRead({appearanceName:"原任务",automatic:true,actions:{welcome:{videoBytes:new Uint8Array([1])}}});
  await retry;
  assert.equal(api.getGenerationTask().progress.completed, 1);
  assert.equal(api.getGenerationTask().appearanceName, "原任务");
  assert.equal(api.getGenerationTask().recoveryReadError, "");
  await api.initializeGenerationRecovery();
  assert.equal(reads, 2);
});

test("restart restores saved trial progress without fabricating failure or paid work",async()=>{
  const stored={appearanceName:'2',appearanceId:'saved',skipProcessing:true,createdAt:123,
    actions:{welcome:{videoBytes:new Uint8Array([1,2])}}};
  const context=vm.createContext({recordDiagnostic,summarizeGenerationSession,canAutoResume,clearTimeout,setTimeout,loadGenerationSession:async()=>stored});
  loadGenerationTaskFixture(context, '\nglobalThis.api={initializeGenerationRecovery,getGenerationTask,acknowledgeGenerationTask,showSavedGenerationTask};');
  await context.api.initializeGenerationRecovery();
  const state=context.api.getGenerationTask();
  assert.equal(state.status,'paused');assert.equal(state.appearanceId,'saved');
  assert.equal(state.progress.completed,1);assert.equal(state.progress.total,11);
  assert.match(state.progress.message,/等待确认/);assert.match(state.progress.message,/恢复不会重新去背景/);
  assert.equal(state.completionEpoch,0);
  context.api.acknowledgeGenerationTask();assert.equal(context.api.getGenerationTask().status,'idle');
  await context.api.initializeGenerationRecovery();
  assert.equal(context.api.getGenerationTask().collapsedStatus,"paused");
  context.api.showSavedGenerationTask();
  assert.equal(context.api.getGenerationTask().status,"paused");
  assert.equal(context.api.getGenerationTask().progress.completed,1);
});

test("terminal acknowledgement ignores older toasts and running tasks", () => {
  // Exercise the real state machine in isolation; no provider calls or user data.
  const context = vm.createContext({ recordDiagnostic });
  loadGenerationTaskFixture(context, "\nglobalThis.api = { setState, getGenerationTask, acknowledgeGenerationTask };");
  const { setState, getGenerationTask, acknowledgeGenerationTask } = context.api;
  setState({ status: "failed", completionEpoch: 2, error: "test" });
  acknowledgeGenerationTask(1);
  assert.equal(getGenerationTask().status, "failed");
  acknowledgeGenerationTask(2);
  assert.equal(getGenerationTask().status, "idle");
  setState({ status: "running", completionEpoch: 2 });
  acknowledgeGenerationTask(2);
  assert.equal(getGenerationTask().status, "running");
  setState({ status: "completed", completionEpoch: 3 });
  acknowledgeGenerationTask(2);
  assert.equal(getGenerationTask().status, "completed");
  acknowledgeGenerationTask(3);
  assert.equal(getGenerationTask().status, "idle");
});

test("all-family failures collapse repeated ModelNotOpen errors into one actionable cause", () => {
  const families = ["welcome", "idle.playing", "idle.wandering"].map((family, index) => ({
    family,
    ok: false,
    error: [
      "火山引擎模型未开通：当前 Ark 账号还没有开通 doubao-seedance-2-0-260128。",
      "请在 Ark 控制台开通该模型服务，或先在模型下拉中改用 doubao-seedance-1-5-pro-251215。",
      `原始错误：volcano submit HTTP 404: {"error":{"code":"ModelNotOpen","message":"Request id: req-${index}"}}`,
      'Volcano payload summary: {"model":"doubao-seedance-2-0-260128"}',
    ].join("\n"),
  }));

  const message = buildAllFamiliesFailedMessage(families);

  assert.match(message, /生成失败：所有动作都没有生成成功/);
  assert.equal((message.match(/模型未开通或无权限/g) || []).length, 1);
  assert.match(message, /doubao-seedance-2-0-260128/);
  assert.doesNotMatch(message, /Seedance 1.5|doubao-seedance-1-5/);
  assert.match(message, /影响动作：welcome、idle\.playing、idle\.wandering/);
  assert.match(message, /诊断摘要/);
  assert.doesNotMatch(message, /idle\.playing: volcano submit HTTP 404/);
  assert.equal(normalizeGenerationErrorMessage(message), message);
});

test("raw provider errors are translated into product-level guidance", () => {
  assert.match(
    normalizeGenerationErrorMessage(
      'volcano submit HTTP 400: {"error":{"code":"InvalidParameter","message":"expected the height to be at least 300px, but received a 320x240px image instead"}}',
    ),
    /参考图尺寸不满足火山引擎要求/,
  );

  assert.match(
    normalizeGenerationErrorMessage(
      'thinking model HTTP 400: {"error":{"code":"InvalidParameter","message":"Model do not support image input","param":"image_url"}}',
    ),
    /文字分析模型不支持图片输入/,
  );

  assert.match(
    normalizeGenerationErrorMessage('volcano submit HTTP 401: {"error":{"message":"invalid api key"}}'),
    /火山方舟.*视频生成.*HTTP 401.*未接受.*API Key/,
  );
});

test("unavailable model messages name the request model and distinguish generation stages", () => {
  const denied = '{"error":{"code":"ModelNotOpen","message":"model service is not activated"}}';
  for (const [prefix, stage, model] of [
    ["Ark image edit", "图片处理", "doubao-seedream-5-0-flash-260915"],
    ["thinking model", "图像理解 / 提示词", "ep-analysis-fixture"],
    ["参考图检查", "自动检查", "doubao-seed-2-1-lite-260915"],
  ]) {
    const message = normalizeGenerationErrorMessage(`${prefix} (${model}) HTTP 404: ${denied}`);
    assert.match(message, new RegExp(`^${stage}模型未开通或无权限：`));
    assert.ok(message.includes(model));
    assert.doesNotMatch(message, /所选视频模型|Seedance 1.5|API Key 无效/);
    assert.equal(normalizeGenerationErrorMessage(message), message);
  }
  const video = normalizeGenerationErrorMessage('火山引擎模型不可用：doubao-seedance-2-0-260128 已下线、未开通或当前 API Key 无权限。');
  assert.match(video, /^视频生成模型不可用：doubao-seedance-2-0-260128/);
  assert.doesNotMatch(video, /API Key 无效/);
  const unknown = normalizeGenerationErrorMessage(`provider HTTP 404: ${denied}`);
  assert.match(unknown, /模型 ID 未获取/);
  assert.doesNotMatch(unknown, /视频生成|seedream|seedance/i);
  const notFound = normalizeGenerationErrorMessage('Ark image edit (ep-image-fixture) HTTP 404: {"error":{"code":"InvalidEndpointOrModel.NotFound"}}');
  assert.match(notFound, /^图片处理模型不可用：ep-image-fixture/);
});

test("portrait upload alternative survives the all-actions-failed summary", () => {
  const raw = 'volcano submit HTTP 400: {"error":{"code":"InputImageSensitiveContentDetected.PrivacyInformation","message":"input image may contain real person"}}';
  const summary = normalizeGenerationErrorMessage(buildAllFamiliesFailedMessage([
    { family: "welcome", ok: false, error: raw },
    { family: "working", ok: false, skipped: true, error: raw },
  ]));
  assert.match(summary, /参考图未通过人像审核/);
  assert.match(summary, /自行生成动态形象并导出 MP4/);
  assert.match(summary, /形象画廊 → 新建自定义形象 → 自定义上传视频/);
  assert.match(summary, /上传 MP4 替换/);
  assert.equal((summary.match(/自行生成动态形象/g) || []).length, 1);
});

test("image copyright rejection is not misreported as bad parameters or credentials", () => {
  const raw = 'volcano submit HTTP 400: {"error":{"code":"InputImageSensitiveContentDetected.PolicyViolation","message":"The input image content[1] content[2] may be related to copyright restrictions. Request id: test-id","type":"BadRequest"}}';
  const message = normalizeGenerationErrorMessage(raw);
  assert.match(message, /^图生视频失败：/);
  assert.match(message, /参考图未通过版权审核/);
  assert.match(message, /可能涉及版权限制/);
  assert.match(message, /复核/);
  assert.doesNotMatch(message, /请求参数|API Key|模型不可用/);
  const summary = buildAllFamiliesFailedMessage([
    { family: "welcome", ok: false, error: raw },
    { family: "working", ok: false, skipped: true, error: raw },
  ]);
  assert.equal((summary.match(/参考图未通过版权审核/g) || []).length, 1);
  assert.match(summary, /停止提交剩余 1 个动作/);
  assert.match(summary, /已完成的结果保留/);
  assert.match(normalizeGenerationErrorMessage('volcano submit HTTP 400: {"error":{"code":"InvalidParameter","message":"unsupported ratio"}}'), /请求参数不被当前模型接受/);
});

test("Seedream output copyright rejection stays at image editing, including truncated bodies", () => {
  const raw = '参考图处理失败。Ark image edit (doubao-seedream-5-0-flash-260915) HTTP 400: {"error":{"code":"OutputImageSensitiveContentDetected.PolicyViolation","message":"The output image may be related to copyright restrictions. Request id: req-output-test","type":"BadRequest"}}';
  for (const value of [raw, raw.slice(0, -10)]) {
    const message = normalizeGenerationErrorMessage(value);
    assert.match(message, /^参考图处理未通过版权审核/);
    assert.match(message, /处理后的生成结果/);
    assert.match(message, /尚未提交视频任务/);
    assert.match(message, /req-output-test/);
    assert.doesNotMatch(message, /请求参数不被|图生视频失败|输入参考图可能|可重试处理|关闭背景处理/);
    assert.equal(normalizeGenerationErrorMessage(message), message);
  }
});

function pendingClipFixture({ replace, pipeline, convert } = {}) {
  let stored, timer;
  const context = vm.createContext({
    AbortController, recordDiagnostic, publicGenerationConfig, generationSessionNeedsProtection,
    summarizeGenerationSession, canAutoResume, getAppearance: async () => ({
      families: [{ family: "working", videoPath: "videos/manual.mp4" },
        { family: "welcome", videoPath: "videos/hello.mp4" }],
    }),
    clearTimeout: () => { timer = null; },
    setTimeout: (callback, delay) => { timer = { callback, delay }; return timer; },
    loadGenerationSession: async () => structuredClone(stored),
    saveGenerationSession: async s => { stored = structuredClone(s); },
    replaceFamilyVideo: replace ?? (() => assert.fail("unexpected clip write")),
    prepareSavedAppearance: convert ?? (() => {}),
    runAvatarPipeline: pipeline ?? (() => assert.fail("local recovery called a provider")),
  });
  const api = loadGenerationTaskFixture(context, `
    globalThis.api = { getGenerationTask, resumeGenerationTask,
      run: async session => { activeController = new AbortController(); return runTask({ session }); } };
  `);
  const session = { id: "job", appearanceId: "pet", config: { provider: "volcengine" }, automatic: true,
    referenceApproved: true, trialApproved: true, reference: { bytes: new Uint8Array([1]) },
    manifest: { entries: [{ family: "welcome" }, { family: "working" }] },
    phase: "converting", allVideosReady: false, actions: {
      welcome: { savedToAppearance: true, validated: true, videoBytes: new Uint8Array([1]) },
      working: { deferred: true, taskId: "queued" },
    } };
  return { api, session, stored: () => stored, timer: () => timer };
}

test("conversion recovery preserves outstanding jobs through repeated local failures and respects the retry limit", async () => {
  let attempts = 0;
  const f = pendingClipFixture({ convert() { if (++attempts <= 2) throw Error("Disk full"); } });
  for (let i = 0; i < 2; i++) {
    await f.api.run(f.stored() ?? f.session);
    assert.equal(f.stored().phase, "conversion_failed");
    assert.equal(f.api.getGenerationTask().status, "failed");
    assert.match(f.api.getGenerationTask().error, /Disk full|空间/);
    assert.equal(f.timer(), null);
  }
  await f.api.run(f.stored());
  assert.equal(f.stored().phase, "waiting_network");
  assert.equal(f.stored().actions.working.taskId, "queued");
  assert.equal(f.timer().delay, 30000);
  await f.api.run({ ...f.stored(), autoResumes: 3, phase: "conversion_failed" });
  assert.equal(f.timer(), null);
  assert.match(f.api.getGenerationTask().progress.message, /手动恢复/);
});

for (const useGenerated of [false, true]) {
  test("late result preserves manual edit until a local-only choice, useGenerated=" + useGenerated, async () => {
    const writes = [];
    const f = pendingClipFixture({
      replace(input) {
        writes.push(input);
        if (input.expectedVideoPath !== "videos/manual.mp4") {
          throw Object.assign(Error("stale"), { code: "APPEARANCE_EDIT_CONFLICT" });
        }
        return { families: [{ family: "working", videoPath: "videos/new.mp4" }] };
      },
      async pipeline({ session, onFamilyDone }) {
        const action = { taskId: "queued", videoBytes: new Uint8Array([2]), validated: true };
        session.actions.working = action;
        await onFamilyDone({ family: { ...action, family: "working" } });
        assert.fail("stale generation was accepted");
      },
    });
    await f.api.run({ ...f.session, phase: "waiting_network" });
    assert.equal(writes[0].expectedVideoPath, "");
    assert.equal(f.stored().conflictFamily, "working");
    assert.equal(f.stored().actions.working.videoBytes[0], 2);
    assert.equal(f.stored().actions.working.savedToAppearance, false);
    assert.equal(f.timer(), null);
    await f.api.resumeGenerationTask("current", {
      expectedId: "job", conflictChoice: { family: "working", useGenerated, confirm: () => true },
    });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(f.stored().phase, "completed");
    assert.equal(f.stored().conflictFamily, undefined);
    assert.equal(writes.length, useGenerated ? 2 : 1);
    assert.equal(f.stored().videoVersions.working, useGenerated ? "videos/new.mp4" : "videos/manual.mp4");
  });
}

test("local conversion recovery works for every saved provider and only resumable jobs schedule polling", async () => {
  for (const provider of ["volcengine", "kling", "custom", "unknown", undefined]) {
    let attempts = 0;
    const f = pendingClipFixture({ convert() { if (++attempts === 1) throw Error("Disk full"); } });
    const session = { ...f.session, config: { provider } };
    assert.equal(canAutoResume(session), true);
    await f.api.run(session);
    assert.equal(f.stored().phase, "conversion_failed");
    await f.api.resumeGenerationTask("current", { expectedId: "job" });
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(attempts, 2);
    assert.equal(f.stored().phase, "waiting_network");
    const supported = ["volcengine", "kling"].includes(provider);
    assert.equal(Boolean(f.timer()), supported);
    if (!supported) {
      const progress = f.api.getGenerationTask().progress;
      assert.match(progress.message, /原服务核对/);
      assert.doesNotMatch(progress.message, /自动查询|手动恢复/);
      assert.equal(summarizeGenerationSession(f.stored()).providerNotice, progress.message);
    }
  }
});

test("two late actions stay protected until both local choices have been made", async () => {
  let conversions = 0;
  const f = pendingClipFixture({
    convert: () => { conversions++; },
    replace() { throw Object.assign(Error("stale"), {code:"APPEARANCE_EDIT_CONFLICT"}); },
    async pipeline({ session, onFamilyDone }) {
      const results = await Promise.allSettled(["working","welcome"].map(family => {
        const action = {videoBytes:new Uint8Array([3]), validated:true};
        session.actions[family] = action;
        return onFamilyDone({family:{...action,family}});
      }));
      throw results[0].reason;
    },
  });
  await f.api.run({...f.session,phase:"waiting_network"});
  for (const family of ["working","welcome"]) {
    assert.equal(f.stored().conflictFamily, family);
    assert.equal(f.api.getGenerationTask().progress.conflictFamily, family);
    assert.equal(conversions, 0);
    await f.api.resumeGenerationTask("current", {
      expectedId:"job", conflictChoice:{family,useGenerated:false},
    });
    await new Promise(resolve => setImmediate(resolve));
  }
  assert.equal(conversions, 1);
  assert.equal(f.stored().phase, "completed");
  assert.equal(f.stored().conflictFamily, undefined);
  assert.equal(f.stored().remainingConflicts, undefined);
});

test("startup recovers once from a persisted receipt without opening the gallery or buying new work", async () => {
  const app = readFileSync(new URL("../App.jsx", import.meta.url), "utf8");
  assert.match(app, /enterBestAvailableDeviceSurface\(bindings\);[\s\S]*?if \(!configError\) void initializeGenerationRecovery\(\);/);
  const credentialVersion = crypto.randomUUID();
  const stored = { id: "receipt", account: JSON.stringify(["volcengine", credentialVersion, ""]), phase: "generating", automatic: true, skipProcessing: true,
    referenceApproved: true, reference: { bytes: new Uint8Array([1]) }, config: { provider: "volcengine" },
    manifest: { entries: [{ family: "welcome" }, { family: "working" }] },
    actions: { welcome: { intent: true, taskId: "already-paid" } } };
  const timers = [], runs = [];
  const context = vm.createContext({ AbortController, recordDiagnostic, summarizeGenerationSession, canAutoResume,
    clearTimeout: () => {}, setTimeout: fn => timers.push(fn),
    loadGenerationSession: async () => structuredClone(stored),
    saveGenerationSession: async session => Object.assign(stored, structuredClone(session)), generationSessionNeedsProtection,
    loadProviderConfig: () => ({credentialVersion}), loadArkImageConfig: () => ({}), resumeGenerationImageEdit: () => ({}),
    runAvatarPipeline: async opts => {
      runs.push([opts.session.actions.welcome.taskId, opts.pollPendingOnly]);
      opts.session.actions.welcome.deferred = runs.length === 1;
      throw Error("offline");
    },
  });
  const api = loadGenerationTaskFixture(context, "globalThis.api = { initializeGenerationRecovery };");
  await Promise.all([api.initializeGenerationRecovery(), api.initializeGenerationRecovery()]);
  assert.equal(timers.length, 1);
  await timers[0]();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(runs, [["already-paid", true]]);
  assert.equal(timers.length, 2);
  await timers[1]();
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(runs, [["already-paid", true], ["already-paid", true]]);
  assert.equal(timers.length, 2);
});

test("startup leaves paused, unsubmitted and uncertain jobs alone, but schedules local conversion", async () => {
  for (const patch of [{}, { pausedByUser: true }, { dismissed: true }, { automatic: false },
      { actions: { welcome: { intent: true } } }, { actions: {} },
      { phase: "converting", appearanceId: "local", actions: {} }]) {
    const session = { id: "pending", automatic: true, referenceApproved: true, config: { provider: "volcengine" },
      reference: { bytes: new Uint8Array([1]) }, manifest: { entries: [{ family: "welcome" }] },
      actions: { welcome: { taskId: "id" } }, ...patch };
    let scheduled = 0;
    const context = vm.createContext({ recordDiagnostic, summarizeGenerationSession, canAutoResume, clearTimeout,
      setTimeout: () => ++scheduled, loadGenerationSession: async () => session });
    const api = loadGenerationTaskFixture(context, "globalThis.api = { initializeGenerationRecovery };");
    await api.initializeGenerationRecovery();
    assert.equal(scheduled, +(!Object.keys(patch).length || patch.phase === "converting"));
  }
});
