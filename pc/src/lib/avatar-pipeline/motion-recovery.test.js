/** Exercises real orchestration with an in-memory journal, synthetic decoder and stub HTTP only. */
import assert from "node:assert/strict";
import test from "node:test";
import { runAvatarPipeline } from "./run.js";
import { CUSTOM_GENERATION_FAMILIES } from "./families.js";
import { ACTION_REVIEW_VERSION } from "./quality.js";
import { summarizeGenerationSession, canAutoResume, assertResumableAction } from "./session.js";
import { motionRepairFamilies, reserveClipRepair } from "./motion-recovery.js";

const image = value => ({bytes: new Uint8Array([value]), mime: "image/png",
  dataUrl: "data:image/png;base64," + Buffer.from([value]).toString("base64")});
const denied = {pass:false, motionOnly:true, issues:["准备姿态与参考图相似"]};
const accepted = {pass:true, motionOnly:false, issues:[]};
function job(ids = ["welcome"]) {
  return {
    config:{provider:"volcengine"}, automatic:true, referenceApproved:true, referenceQuality:accepted,
    reference:{...image(1),master:image(2)}, distinctStartFrames:true, autoCorrectStartFrames:true,
    manifest:{entries:ids.map(family=>({family,prompt:"Keep the same character."}))},
    actions:Object.fromEntries(ids.map(family=>[family,{
      startFrame:image(3),startFrameQuality:{pass:false,issues:["未体现迎接起势"]},
      startFrameQualityVersion:6,startFrameQualityIntent:true,frameRedrawUsed:true,failed:true,
    }])),
  };
}
function harness(t, {session=job(), reviews=[], checkpoint, onVideo, decoder=[]}={}) {
  let mode, presentedAt = 0;
  class Media extends EventTarget {
    style={}; duration=5; videoWidth=384; videoHeight=288;
    constructor(){
      super();
      mode=decoder.shift();
      if(mode==="still"){
        this.requestVideoFrameCallback=cb=>{this.present=cb;return 1;};
        this.cancelVideoFrameCallback=()=>{};
      }
    }
    setAttribute(){} pause(){} remove(){} removeAttribute(){this.src="";}
    notify(kind){queueMicrotask(()=>{
      this.dispatchEvent(new Event(kind));
      this.present?.(0,{mediaTime:presentedAt++});
    });}
    load(){if(this.src)this.notify(mode==="error"?"error":"loadeddata");}
    set currentTime(_){this.notify("seeked");}
  }
  const ctx={drawImage(){},getImageData:()=>({data:mode==="still"
    ? new Uint8ClampedArray(384*288*4).fill(255) : new Uint8Array(4).fill(mode==="black"?0:255)})};
  const before={fetch:globalThis.fetch,document:globalThis.document,Image:globalThis.Image};
  const saved=[], submissions=[], checks=[], polls=[], journal=[];
  t.after(()=>Object.assign(globalThis,before));
  globalThis.Image=class {naturalWidth=384;naturalHeight=288;set src(_){queueMicrotask(()=>this.onload?.());}};
  globalThis.document={body:{appendChild(){}},createElement:type=>type==="video"?new Media():
    {getContext:()=>ctx,toDataURL:()=>image(4).dataUrl}};
  globalThis.fetch=async (url,init={})=>{
    if(url.endsWith("/responses")){
      const content=JSON.parse(init.body).input[0].content;
      const pictures=content.filter(c=>c.type==="input_image");
      checks.push(pictures.length);
      const verdict=reviews.shift() || (pictures.length===2 ? denied : accepted);
      return Response.json({output_text:typeof verdict==="string"?verdict:JSON.stringify(verdict)});
    }
    if(url.endsWith("/contents/generations/tasks") && init.method==="POST"){
      const body=JSON.parse(init.body);
      submissions.push(body);
      if(onVideo)await onVideo(body,submissions.length);
      return Response.json({id:"video-"+submissions.length});
    }
    if(url.includes("/tasks/") && init.method!=="POST"){
      polls.push(url.split("/").pop());
      return Response.json({status:"succeeded",content:{video_url:"https://fixture.invalid/clip.mp4"}});
    }
    if(url==="https://fixture.invalid/clip.mp4")return new Response(new Uint8Array([5,6,7]));
    throw Error("Unexpected provider request");
  };
  const run=(options={})=>runAvatarPipeline({
    imageFile:new File(["x"],"test.png",{type:"image/png"}),
    providerConfig:{provider:"volcengine",apiKey:"fixture",model:"doubao-seedance-2-0-fast-260128"},
    familyIds:session.manifest.entries.map(e=>e.family), session, automatic:true,
    distinctStartFrames:true, retryReview:true,
    checkpoint:async s=>{journal.push(structuredClone(s));await checkpoint?.(s);},
    onFamilyDone:async ({family})=>saved.push(family.family), ...options,
  });
  return {session,submissions,checks,polls,saved,journal,run};
}

test("old double-rejected trial resumes with the approved reference and verifies all eleven motions",async t=>{
  const ids=CUSTOM_GENERATION_FAMILIES.map(f=>f.family);
  const h=harness(t,{session:job(ids)});
  assert.equal(summarizeGenerationSession(h.session).motionResume,true);
  const output=await h.run();
  assert.equal(output.families.filter(f=>f.ok).length,11);
  assert.deepEqual(h.checks.slice(0,2),[2,4]);
  assert.equal(h.checks.filter(n=>n===4).length,11);
  assert.equal(h.submissions.length,11);
  for(const body of h.submissions){
    const refs=body.content.filter(c=>c.type==="image_url");
    assert.deepEqual(refs.map(c=>[c.role,c.image_url.url]),[["first_frame",image(1).dataUrl]]);
  }
  assert.ok(h.journal.some(s=>s.trialApproved && Object.values(s.actions).filter(a=>a.taskId).length===1));
  assert.equal(h.session.actions.welcome.startFrameApproved,undefined);
  assert.equal(h.session.actions.welcome.validated,true);
  assert.equal(h.session.actions.welcome.startFrameQualityVersion,ACTION_REVIEW_VERSION);
  await h.run();
  assert.equal(h.submissions.length,11);
  assert.equal(h.checks.length,22);
});

test("one bounded retry changes the video prompt and only accepts the verified replacement",async t=>{
  const session={...job(),autoRepairMotion:true};
  const h=harness(t,{session,reviews:[accepted,denied,accepted]});
  await h.run();
  assert.deepEqual(h.checks,[2,4,4]);
  assert.equal(h.submissions.length,2);
  assert.notDeepEqual(h.submissions[0].content,h.submissions[1].content);
  assert.deepEqual(h.saved,["welcome"]);
  assert.ok(h.journal.some(s=>s.actions.welcome.rejectedClip?.videoBytes && !s.actions.welcome.intent));
  assert.equal(session.actions.welcome.rejectedClip.taskId,"video-1");
  assert.equal(session.actions.welcome.taskId,"video-2");
  await h.run();
  assert.equal(h.submissions.length,2);
});

test("charged retries remain bounded after restart and failed trial never unlocks siblings",async t=>{
  const session={...job(["welcome","working"]),autoRepairMotion:true};
  const h=harness(t,{session,reviews:[denied,denied,denied]});
  await assert.rejects(h.run(),/视频检查未通过/);
  await assert.rejects(h.run(),/视频检查未通过/);
  assert.equal(h.submissions.length,2);
  assert.deepEqual(h.saved,[]);
  assert.deepEqual(motionRepairFamilies(session),["welcome"]);
  assert.equal(summarizeGenerationSession(session).completed,0);
  assert.equal(canAutoResume(session),false);
  assert.ok(!session.trialApproved);
  session.actions.welcome=reserveClipRepair(session.actions.welcome);
  await h.run();
  assert.deepEqual(h.saved,["welcome","working"]);
  assert.equal(h.submissions.length,4);
});

test("manual-only video correction keeps the clip, while unreadable review JSON never buys another clip",async t=>{
  const session={...job(),autoRepairMotion:false};
  const h=harness(t,{session,reviews:[denied,"{broken",denied]});
  await assert.rejects(h.run(),/格式异常/);
  assert.deepEqual(motionRepairFamilies(session),[]);
  assert.equal(session.actions.welcome.videoBytes.byteLength,3);
  await assert.rejects(h.run(),/视频检查未通过/);
  assert.deepEqual(motionRepairFamilies(session),["welcome"]);
  assert.equal(h.submissions.length,1);
  assert.equal(h.checks.length,3);
});

test("aborting before submit releases only the definitely unused reservation",async t=>{
  const controller=new AbortController();
  const h=harness(t,{checkpoint:s=>{if(s.actions.welcome.intent)controller.abort();}});
  await assert.rejects(h.run({signal:controller.signal}));
  assert.ok(!h.session.actions.welcome.intent);
  assert.equal(h.submissions.length,0);
  await h.run();
  assert.equal(h.submissions.length,1);
});

test("no receipt after a paid replacement cannot trigger another submission",async t=>{
  const h=harness(t,{session:{...job(),autoRepairMotion:true},reviews:[denied,denied],
    onVideo:(_,n)=>{if(n===2)throw Error("unknown request outcome");}});
  await assert.rejects(h.run());
  assert.throws(()=>assertResumableAction(h.session.actions.welcome,"volcengine"),/不会自动/);
  assert.equal(h.session.actions.welcome.rejectedClip.videoBytes.byteLength,3);
  assert.deepEqual(motionRepairFamilies(h.session),[]);
  await assert.rejects(h.run(),/不会自动/);
  assert.equal(h.submissions.length,2);
});

for (const [name, decoder] of [["black",["black","black"]],["static",["still"]]]) {
  test(name+" clip is replaced once after local confirmation, never saved as success",async t=>{
    const session={...job(),autoRepairMotion:true};
    const h=harness(t,{session,decoder});
    await h.run();
    assert.deepEqual(h.checks,[2,4]);
    assert.equal(h.submissions.length,2);
    assert.deepEqual(h.saved,["welcome"]);
    assert.match(session.actions.welcome.rejectedClip.verdict.issues[0],/黑屏|完全静止/);
    assert.equal(session.actions.welcome.rejectedClip.verdict.motionOnly,undefined);
  });
}
test("a transient black decode is retried on the same bytes before any purchase",async t=>{
  const h=harness(t,{session:{...job(),autoRepairMotion:true},decoder:["black","ok"]});
  await h.run();
  assert.equal(h.submissions.length,1);
  assert.deepEqual(h.checks,[2,4]);
});
test("a decoder error preserves bytes and permits local reinspection without buying a video",async t=>{
  const h=harness(t,{session:{...job(),autoRepairMotion:true},decoder:["error"]});
  await assert.rejects(h.run());
  assert.equal(h.session.actions.welcome.inspectionFailure.code,"VIDEO_INSPECTION_DECODE_ERROR");
  assert.deepEqual(motionRepairFamilies(h.session),[]);
  await h.run();
  assert.equal(h.submissions.length,1);
  assert.deepEqual(h.saved,["welcome"]);
});
test("local inspection cannot override a paid visual review in progress",async t=>{
  const session={...job(),autoRepairMotion:true};
  session.actions.welcome={reviewMotion:true, taskId:"old",videoBytes:image(2).bytes,motionQualityIntent:true,
    motionQualityResponse:{output_text:JSON.stringify(accepted)}};
  assert.equal(canAutoResume(session),true);
  const h=harness(t,{session,decoder:["still"]});
  await assert.rejects(h.run(),/记录不一致/);
  assert.deepEqual(h.saved,[]);
  await h.run({retryReview:false});
  assert.deepEqual(h.saved,["welcome"]);
  assert.deepEqual(h.checks,[]);
  assert.equal(h.submissions.length,0);
});
test("continue others after a crash at rejection never buys the rejected clip",async t=>{
  const session={...job(["welcome","working","done"]),autoRepairMotion:true,trialApproved:true,appearanceId:"a"};
  session.actions.welcome={savedToAppearance:true, taskId:"a", videoBytes:image(4).bytes, validated:true};
  session.actions.working={reviewMotion:true, taskId:"b",videoBytes:image(2).bytes, motionQuality:denied};
  session.actions.done={reviewMotion:true, taskId:"c", deferred:true};
  assert.equal(summarizeGenerationSession(session).resumeOtherActions,true);
  const h=harness(t,{session});
  const result=await h.run();
  assert.equal(result.families.filter(f=>f.ok).length,2);
  assert.deepEqual(h.polls,["c"]);
  assert.deepEqual(h.saved,["done"]);
  assert.equal(h.submissions.length,0);
  assert.deepEqual(motionRepairFamilies(session),["working"]);
});
test("selective repair also commits validated local bytes after an interrupted save",async t=>{
  const session={...job(["welcome","working","done"]),trialApproved:true,appearanceId:"a"};
  session.actions.welcome={savedToAppearance:true, taskId:"a", videoBytes:image(4).bytes, validated:true};
  session.actions.working=reserveClipRepair({reviewMotion:true, taskId:"b",videoBytes:image(2).bytes, motionQuality:denied});
  session.actions.done={reviewMotion:true,taskId:"c",validated:true,videoBytes:image(2).bytes,savedToAppearance:false};
  session.frameRepair={motion:true,families:["working"]};
  assert.equal(summarizeGenerationSession(session).completed,1);
  const h=harness(t,{session});
  const result=await h.run();
  assert.ok(result.families.every(f=>f.ok));
  assert.deepEqual(h.saved.sort(),["done","working"]);
  assert.equal(h.submissions.length,1);
  assert.equal(session.actions.done.savedToAppearance,true);
  assert.equal(summarizeGenerationSession(session).completed,3);
});
test("resume saves accepted bytes before any new request and never buys work while a write is blocked", async t => {
  const ids = ["welcome", "working", "done", "error"];
  const session = { ...job(ids), trialApproved: true, appearanceId: "local", motionReviewEnabled: true };
  session.actions.welcome = { savedToAppearance: true, taskId: "a", videoBytes: image(4).bytes, validated: true };
  session.actions.working = { startFrameApproved: true, startFrame: image(3), startFrameQuality: accepted };
  for (const family of ["done", "error"]) {
    session.actions[family] = { taskId: family, reviewMotion: true, validated: true,
      videoBytes: image(2).bytes, savedToAppearance: false };
  }
  const events = [];
  const h = harness(t, {session, onVideo: () => events.push("submit")});
  const progress = [];
  await assert.rejects(h.run({
    onProgress: p => progress.push(p),
    onFamilyDone: async ({family}) => {
      events.push(family.family);
      assert.deepEqual(family.videoBytes, image(2).bytes);
      if (family.family === "error") {
        await new Promise(resolve => setImmediate(resolve));
        throw "forbidden path: /private/PRIVATE_DIRECTORY/videos/.upload-test";
      }
    },
  }), error => {
    assert.match(error.message, /本地保存失败.*客户端未获准写入动作暂存文件.*恢复/);
    assert.doesNotMatch(error.message + JSON.stringify(progress), /PRIVATE_DIRECTORY|forbidden path|\.upload-test/);
    return true;
  });
  assert.deepEqual(events, ["done", "error"]);
  assert.ok(progress.some(p => p.families.done.status === "saving"));
  assert.ok(progress.every(p => Object.values(p.families).every(a => a.status !== "submitting")));
  assert.deepEqual([h.submissions, h.polls, h.checks], [[], [], []]);
  const restored = h.journal.at(-1);
  assert.equal(restored.actions.done.savedToAppearance, true);
  assert.equal(restored.actions.error.savedToAppearance, false);
  assert.equal(summarizeGenerationSession(restored).completed, 2);
  const result = await h.run({session: restored, onFamilyDone: async ({family}) => events.push(family.family)});
  assert.deepEqual(events, ["done", "error", "error", "submit", "working"]);
  assert.deepEqual(result.families.map(f => f.family), ids);
  assert.ok(result.families.every(f => f.ok));
  assert.equal(h.submissions.length, 1);
  assert.deepEqual(h.polls, ["video-1"]);
  assert.equal(summarizeGenerationSession(restored).completed, ids.length);
});
test("manual resume recovers an unmarked 0.1.298 write and hides local error details", async t => {
  const session = { ...job(["welcome", "done"]), automatic: false, trialApproved: true, appearanceId: "local" };
  session.actions.welcome = { taskId: "first", videoBytes: image(1).bytes, savedToAppearance: true };
  session.actions.done = { taskId: "second", videoBytes: image(2).bytes };
  const h = harness(t, {session});
  const savedTrial = session.actions.welcome;
  for (const [detail, expected, code] of [
    ["PRIVATE_DIRECTORY", /客户端未获准写入动作暂存文件/, "APPEARANCE_WRITE_DENIED"],
    ["ENOSPC /private/PRIVATE_DIRECTORY", /空间不足/],
    ["EACCES C:\\PRIVATE_DIRECTORY", /写入权限/],
    ["PRIVATE_DIRECTORY opaque failure", /暂时无法写入本地形象库/],
  ]) {
    await assert.rejects(h.run({automatic: false, onFamilyDone: async ({family}) => {
      assert.equal(family.family, "done");
      assert.equal(h.journal.at(-1).actions.done.savedToAppearance, false);
      throw Object.assign(new Error(detail), {code});
    }}), error => {
      assert.match(error.message, /本地保存失败.*恢复/);
      assert.match(error.message, expected);
      assert.doesNotMatch(error.message, /PRIVATE_DIRECTORY|opaque failure/);
      return true;
    });
    assert.equal(summarizeGenerationSession(session).completed, 1);
  }
  await h.run({automatic: false});
  await h.run({automatic: false});
  assert.deepEqual(h.saved, ["done"]);
  assert.equal(session.actions.welcome, savedTrial);
  assert.deepEqual([h.submissions, h.polls, h.checks], [[], [], []]);
  assert.equal(summarizeGenerationSession(session).completed, 2);
});
test("an incomplete negative decision cannot purchase a replacement",async t=>{
  const h=harness(t,{session:{...job(),autoRepairMotion:true},reviews:[denied,{pass:false,issues:[]}]});
  await assert.rejects(h.run(),/格式异常/);
  assert.equal(h.submissions.length,1);
  assert.deepEqual(motionRepairFamilies(h.session),[]);
});

test("mixed network recovery polls only pending receipts and never auto-buys a sibling",async t=>{
  const session={...job(["welcome","working","done","error","touch.what"]),phase:"waiting_network",
    autoRepairMotion:true,trialApproved:true,appearanceId:"a"};
  session.actions.welcome={savedToAppearance:true,taskId:"a",videoBytes:image(4).bytes,validated:true};
  session.actions.working={reviewMotion:true,taskId:"b",videoBytes:image(2).bytes,motionQuality:denied,failed:true};
  session.actions.done={reviewMotion:true,taskId:"c",deferred:true};
  session.actions.error={intent:true};
  delete session.actions["touch.what"];
  assert.equal(canAutoResume(session),true);
  assert.equal(canAutoResume({...session,pausedByUser:true}),false);
  assert.equal(canAutoResume({...session,autoResumes:3}),false);
  const h=harness(t,{session,reviews:[denied]});
  const result=await h.run({pollPendingOnly:true,retryReview:false});
  assert.equal(result.families.filter(f=>f.ok).length,1);
  assert.deepEqual(h.polls,["c"]);
  assert.deepEqual(h.saved,[]);
  assert.deepEqual(h.submissions,[]);
  assert.deepEqual(motionRepairFamilies(session),["working","done"]);
  assert.deepEqual(session.actions.error,{intent:true});
  assert.ok(!session.actions["touch.what"]);
});
