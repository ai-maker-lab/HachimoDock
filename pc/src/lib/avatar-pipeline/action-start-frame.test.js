import test from 'node:test';
import assert from 'node:assert/strict';
import {ACTION_START_POSES,buildActionStartPrompt,ensureActionStartFrame} from './action-start-frame.js';
import {CUSTOM_GENERATION_FAMILIES} from './families.js';
import {buildVolcanoTaskPayload,runVolcanoFamily} from './providers/volcano.js';
import {canAutoResume} from './session.js';
import {SUBJECT_MOTION_POLICY_EN} from './motion-semantics.js';

test('all eleven actions have different pose designs; start frames are not used as locked ending frames',()=>{
 assert.equal(Object.keys(ACTION_START_POSES).length,11);assert.equal(new Set(Object.values(ACTION_START_POSES)).size,11);
 for(const f of CUSTOM_GENERATION_FAMILIES)assert.match(buildActionStartPrompt(f.family),/不能简单复制参考图的站姿/);
 for(const model of ['doubao-seedance-2-0-fast-260128','doubao-seedance-1-5-pro-251215']){
  const payload=buildVolcanoTaskPayload({model,prompt:'move',imageDataUrl:'data:image/png;base64,AQ==',firstFrameOnly:true});
  assert.deepEqual(payload.content.filter(c=>c.type==='image_url').map(c=>c.role),['first_frame']);
 }
});

test('raw action frame and review survive recovery; duplicate clicks/recovery do not buy another image',async()=>{
 const old=globalThis.fetch;let posts=0,reviews=0;const owner={},actions={welcome:owner};
 globalThis.fetch=async()=>{reviews++;return Response.json({output_text:'{"pass":true,"issues":[]}'});};
 const options={owner,actions,family:'welcome',reference:{bytes:new Uint8Array([1]),dataUrl:'data:image/png;base64,AQ==',master:{bytes:new Uint8Array([3]),mime:'image/png'}},cloudBackground:{apiKey:'fixture'},thinking:{apiKey:'fixture'},commit:async()=>{},generate:async args=>{assert.equal(args.imageDataUrl,'data:image/png;base64,Aw==');posts++;return {bytes:new Uint8Array([2]),mime:'image/png'};},normalize:async raw=>raw.bytes};
 try{
  const result=await ensureActionStartFrame(options);assert.equal(posts,1);assert.equal(reviews,1);assert.equal(owner.startFrameRaw.bytes[0],2);
  assert.equal(await ensureActionStartFrame(options),result);assert.equal(posts,1);assert.equal(reviews,1);
  delete owner.startFrame;delete owner.startFrameApproved;
  await ensureActionStartFrame(options);assert.equal(posts,1);assert.equal(reviews,1);
 }finally{globalThis.fetch=old;}
});

test('unknown image submissions, rejected checks and repeated poses stop before video without automatic charging',async()=>{
 let posts=0;const opts={actions:{},family:'done',reference:{bytes:new Uint8Array([1]),dataUrl:'data:image/png;base64,AQ=='},cloudBackground:{apiKey:'fixture'},thinking:{apiKey:'fixture'},commit:async()=>{},generate:async()=>{posts++;return {bytes:new Uint8Array([1]),mime:'image/png'};},normalize:async r=>r.bytes};
 await assert.rejects(ensureActionStartFrame({...opts,owner:{startFrameIntent:true}}),/结果未知/);assert.equal(posts,0);
 const owner={};await assert.rejects(ensureActionStartFrame({...opts,owner}),/完全重复/);assert.equal(posts,1);
 await assert.rejects(ensureActionStartFrame({...opts,owner}),/完全重复/);assert.equal(posts,1);
 for(const action of [{startFrameIntent:true},{startFrameQualityIntent:true,startFrameRaw:{}},{startFrameQuality:{pass:false}}])
  assert.equal(canAutoResume({automatic:true,actions:{done:action}}),false);
});

test("only explicit image consent can replace an unknown request and the intent survives failure", async () => {
  const owner = { startFrameIntent: true };
  const session = { automatic: true, actions: { done: owner } };
  let posts = 0;
  let checkpoints = 0;
  const options = {
    owner, actions: session.actions, family: "done", retryReview: true,
    reference: { bytes: new Uint8Array([1]), dataUrl: "data:image/png;base64,AQ==" },
    cloudBackground: { apiKey: "fixture" },
    thinking: { apiKey: "fixture" },
    normalize: raw => raw.bytes,
    commit: async () => {
      if (!owner.startFrameRaw) assert.equal(canAutoResume(structuredClone(session)), false);
      checkpoints++;
    },
    generate: async () => { posts++; throw Error("connection ended without a receipt"); },
  };
  await assert.rejects(ensureActionStartFrame(options), /结果未知/);
  const confirmed = { ...options, retryUnknownStartFrame: true };
  await assert.rejects(ensureActionStartFrame({ ...confirmed, cloudBackground: {} }), /配置的图片处理服务/);
  await assert.rejects(ensureActionStartFrame({
    ...confirmed, commit: async () => { throw Error("storage unavailable"); },
  }), /storage unavailable/);
  assert.equal(posts, 0);
  assert.equal(checkpoints, 0);
  await assert.rejects(ensureActionStartFrame(confirmed), /without a receipt/);
  await assert.rejects(ensureActionStartFrame(options), /结果未知/);
  assert.equal(posts, 1);
  assert.equal(checkpoints, 1);

  const oldFetch = globalThis.fetch;
  globalThis.fetch = async () => Response.json({ output_text: '{"pass":true,"issues":[]}' });
  try {
    await ensureActionStartFrame({
      ...confirmed, generate: async () => { posts++; return { bytes: new Uint8Array([2]), mime: "image/png" }; },
    });
    assert.equal(owner.startFrameApproved, true);
    await ensureActionStartFrame(options);
    assert.equal(posts, 2);
  } finally { globalThis.fetch = oldFetch; }
});

test('action-specific first-frame role reaches the actual video submit request',async()=>{
 const old=globalThis.fetch;const bodies=[];
 globalThis.fetch=async(url,init={})=>{
  if(init.method==='POST'){bodies.push(JSON.parse(init.body));return Response.json({id:'fixture-frame-video'});}
  if(url.includes('/tasks/'))return Response.json({status:'succeeded',content:{video_url:'https://fixture.invalid/video'}});
  return new Response(new Uint8Array([1]));
 };
 try{await runVolcanoFamily({config:{apiKey:'fixture',model:'doubao-seedance-2-0-fast-260128',firstFrameOnly:true},prompt:'move',imageDataUrl:'data:image/png;base64,Ag=='});
 assert.equal(bodies.length,1);assert.ok(bodies[0].content.find(c=>c.type==='text').text.includes(SUBJECT_MOTION_POLICY_EN));assert.deepEqual(bodies[0].content.filter(c=>c.type==='image_url').map(c=>c.role),['first_frame']);
 }finally{globalThis.fetch=old;}
});

test('a confirmed rejection gets one new frame carrying review feedback and survives another resume', async () => {
  const oldFetch=globalThis.fetch;
  const issues=['重心与参考图相同'];
  let reviews=0;
  globalThis.fetch = async () => Response.json({output_text: JSON.stringify({pass:++reviews===2, issues:reviews===1?issues:[]})});
  const owner={}, prompts=[];
  const opts={owner,actions:{working:owner},family:'working',reference:{bytes:new Uint8Array([1]),dataUrl:'data:image/png;base64,AQ=='},
    cloudBackground:{apiKey:'fixture'},thinking:{apiKey:'fixture'},commit:async()=>{},allowCorrection:true,normalize:async raw=>raw.bytes,
    generate:async ({prompt})=>{prompts.push(prompt);return {bytes:new Uint8Array([1+prompts.length]),mime:'image/png'};}};
  try {
    await ensureActionStartFrame(opts);
    await ensureActionStartFrame(opts);
    assert.equal(prompts.length,2);assert.equal(reviews,2);assert.match(prompts[1],/重心与参考图相同/);
    assert.equal(owner.frameRedrawUsed,true);assert.equal(owner.startFrameApproved,true);
  } finally { globalThis.fetch=oldFetch; }
});

test('exact duplicates exhaust a single redraw and an ambiguous replacement is never replayed', async () => {
  for(const unknown of [false,true]) {
    let count=0;
    const owner={};
    const options={owner,actions:{working:owner},family:'working',reference:{bytes:new Uint8Array([1]),dataUrl:'data:image/png;base64,AQ=='},
      cloudBackground:{apiKey:'fixture'},thinking:{},commit:async()=>{},allowCorrection:true,normalize:async raw=>raw.bytes,
      generate:async()=>{if(++count===2 && unknown)throw Error('simulated connection loss');return {bytes:new Uint8Array([1]),mime:'image/png'};}};
    await assert.rejects(ensureActionStartFrame(options),unknown?/simulated/:/重复/);
    await assert.rejects(ensureActionStartFrame(options),unknown?/结果未知/:/重复/);
    assert.equal(count,2);assert.equal(owner.frameRedrawUsed,true);
  }
});

test("an abort during the frame reservation only clears a new unused intent",async()=>{
  for(const intent of [false,true]){
    const controller=new AbortController(), owner={startFrameIntent:intent};
    let calls=0;
    await assert.rejects(ensureActionStartFrame({owner,actions:{welcome:owner},family:"welcome",reference:{dataUrl:"original"},
      retryUnknownStartFrame:true,signal:controller.signal,cloudBackground:{apiKey:"fixture"},
      generate:async()=>{calls++;},commit:async()=>controller.abort()}),{name:"AbortError"});
    assert.equal(!!owner.startFrameIntent,intent);
    assert.equal(calls,0);
  }
});
test("duplicate and identity-inconsistent candidates never become video references",async()=>{
  for(const value of [1,2]){
    const reference={bytes:new Uint8Array([1]),dataUrl:"approved"};
    const owner={startFrameRaw:{bytes:new Uint8Array([value])},frameRedrawUsed:true};
    if(value===2) owner.startFrameQuality={pass:false,motionOnly:false,issues:["角色不一致"]};
    let calls=0;
    const options={owner,actions:{welcome:owner},family:"welcome",reference,approvedMotionReference:true,
      normalize:async raw=>raw.bytes,commit:async()=>{},generate:async()=>{calls++;}};
    assert.equal(await ensureActionStartFrame(options),reference);
    assert.equal(await ensureActionStartFrame(options),reference);
    assert.equal(owner.useReferenceMotion,true);
    assert.ok(!owner.startFrameApproved);
    assert.equal(calls,0);
  }
});
