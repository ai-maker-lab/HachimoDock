// Offline recovery exercises the actual image/video request, poll and journal boundaries.
import assert from "node:assert/strict";
import test from "node:test";
import { runAvatarPipeline, runSingleFamilyVideo } from "./run.js";
import { chooseSingleAction, generationAccount, publicGenerationConfig } from "./session.js";
import { loadProviderConfig, saveProviderConfig } from "./provider-config.js";

const config = { provider:"volcengine", apiKey:"offline-secret", model:"ep-video", credentialVersion:crypto.randomUUID() };
const imageFile = new File(["fixture"], "input.png", {type:"image/png"});
const input = {family:"welcome", imageFile, expectedVideoPath:"old.mp4", prompt:"wave", providerConfig:config, skipProcessing:false};
function offline(t, request) {
  const before = globalThis.fetch;
  globalThis.fetch = request;
  t.after(() => {globalThis.fetch = before;});
}

test("image intent is durable before POST, and the next click must confirm an unknown result", async t => {
  let stored;
  let calls = 0;
  offline(t, async (url, init) => {
    calls++;
    assert.match(url, /images\/generations$/);
    assert.equal(init.method, "POST");
    assert.equal(stored.stage, "image");
    assert.ok(stored.id);
    throw Error("lost response");
  });
  const operation = chooseSingleAction(null, input, assert.fail);
  const checkpoint = async next => {stored=structuredClone(next);};
  await assert.rejects(runSingleFamilyVideo({...input,operation,checkpoint}), /参考图处理失败/);
  let message;
  const retry = chooseSingleAction(stored, input, warning => {message=warning;return false;});
  assert.equal(retry, null);
  assert.match(message, /图片处理请求结果未知.*计费/);
  assert.doesNotMatch(JSON.stringify(stored), /offline-secret|apiKey/);
  await assert.rejects(runSingleFamilyVideo({...input, operation:stored, checkpoint}), /结果未知/);
  assert.equal(calls, 1);
  const confirmed = chooseSingleAction(stored, input, () => true);
  assert.notEqual(confirmed.id, stored.id);
  await assert.rejects(runSingleFamilyVideo({...input, operation:confirmed, checkpoint:async()=>{throw Error("journal unavailable");}}),/journal unavailable/);
  assert.equal(calls, 1);
});

test("an accepted single action recovers by GET only and downloaded bytes need no key", async t => {
  const args = {...input, skipProcessing:true};
  const operation = chooseSingleAction(null,args,assert.fail);
  let stored, posts=0, polls=0;
  offline(t, async (url,init={})=>{
    if (init.method==="POST") {
      posts++;
      assert.equal(stored.stage,"video");
      return Response.json({id:"already-paid"});
    }
    if(url.endsWith("/tasks/already-paid")){
      polls++;
      assert.equal(stored.stage,"accepted");
      assert.equal(stored.taskId,"already-paid");
      if (polls===1) return Response.json({error:"offline"},{status:403});
      return Response.json({status:"succeeded",content:{video_url:"https://fixture.invalid/movie"}});
    }
    assert.equal(url,"https://fixture.invalid/movie");
    return new Response(new Uint8Array([1,2,3]));
  });
  const checkpoint=async next=>{ stored=structuredClone(next); };
  await assert.rejects(runSingleFamilyVideo({...args,operation,checkpoint}));
  const accepted=chooseSingleAction(stored,args,()=>true);
  await runSingleFamilyVideo({family:args.family,providerConfig:config,operation:accepted,checkpoint});
  assert.equal(stored.stage,"downloaded");
  const local = await runSingleFamilyVideo({family:args.family, operation:stored});
  assert.deepEqual([...local.family.videoBytes],[1,2,3]);
  assert.deepEqual({posts,polls},{posts:1,polls:2});
  assert.doesNotMatch(JSON.stringify(stored),/offline-secret|fixture.invalid/);
});

test("opaque account revision stays stable for model edits and rotates on key replacement", () => {
  let raw;
  const storage={getItem:()=>raw,setItem:(_,value)=>{raw=value;}};
  function revision(apiKey,model) {
    saveProviderConfig("volcengine", {apiKey,model},storage);
    return loadProviderConfig("volcengine",storage).credentialVersion;
  }
  const one=revision("fixture-a","a");
  assert.equal(revision("fixture-a","b"),one);
  assert.notEqual(revision("fixture-b","b"),one);
  assert.notEqual(generationAccount(config,false),generationAccount({...config,imageEdit:{credentialVersion:crypto.randomUUID()}},false));
});

function job() {
  return {id:"fixture",account:generationAccount(config,true), automatic:true, config:publicGenerationConfig(config),
    referenceApproved:true,reference:{bytes:new Uint8Array([1]),dataUrl:"data:image/png;base64,AQ=="},
    manifest:{entries:[{family:"welcome", prompt:"wave"}]},actions:{welcome:{intent:true, taskId:"accepted"}}};
}
test("startup cannot query another account or send frames for paid review", async t=>{
  const urls=[];
  offline(t,async(url,init={})=>{
    urls.push(url);
    assert.equal(init.method||"GET","GET");
    assert.equal(init.body,undefined);
    if (url.endsWith("/tasks/accepted")) return Response.json({status:"succeeded",content:{video_url:"https://fixture.invalid/video"}});
    assert.equal(url,"https://fixture.invalid/video");
    return new Response(new Uint8Array([1,2,3]));
  });
  const args={session:job(),providerConfig:config,pollPendingOnly:true,automatic:true,
    familyIds:["welcome"],skipProcessing:true,checkpoint:async()=>{}};
  await assert.rejects(runAvatarPipeline({...args,providerConfig:{...config,apiKey:"another",credentialVersion:crypto.randomUUID()}}), /原生成账号/);
  await assert.rejects(runAvatarPipeline({...args,session:{...job(),account:undefined}}), /原生成账号/);
  assert.deepEqual(urls,[]);
  const result=await runAvatarPipeline(args);
  assert.equal(urls.length,2);
  assert.equal(result.families[0].reviewPending,true);
  assert.equal(args.session.actions.welcome.validated,undefined);
  assert.equal(args.session.trialApproved,undefined);
  assert.ok(args.session.actions.welcome.videoBytes.byteLength);
});

test("approved local writes need no provider or original file and leave pending jobs untouched",async t=>{
  let calls=0;
  offline(t,async()=>{calls++;throw Error("external request");});
  const session={...job(),appearanceId:"local",trialApproved:true};
  delete session.reference;
  session.manifest.entries.push({family:"done",prompt:"sleep"});
  session.actions.done={videoBytes:new Uint8Array([1]),validated:true,savedToAppearance:false};
  const writes=[];
  await runAvatarPipeline({session,automatic:true,onFamilyDone:async({family})=>writes.push(family.family),checkpoint:async()=>{}});
  assert.deepEqual(writes,["done"]);
  assert.equal(session.actions.done.savedToAppearance,true);
  assert.equal(session.actions.welcome.taskId,"accepted");
  assert.equal(calls,0);
});
