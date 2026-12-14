import test from 'node:test';
import assert from 'node:assert/strict';
import {
  ACTION_REVIEW_VERSION, QUALITY_REVIEW_VERSION, checkpointedReview, parseQualityVerdict, reviewVisual,
} from './quality.js';

const images = ['AQ==', 'Ag==', 'Aw==', 'BA=='].map(bytes => 'data:image/png;base64,' + bytes);
const frame = {
  kind:'action_reference', images:images.slice(0, 2), thinking:{apiKey:'fixture'}, styleDescription:'迎接来访者',
};
const video = {...frame, kind:'action_video', images};
const rejected = {pass:false, issues:['首帧和原姿态相似']};
const motion = {...rejected, motionOnly:true};
const response = verdict => ({output_text:JSON.stringify(verdict)});

function mockReview(t, verdict) {
  const requests = [];
  t.mock.method(globalThis, 'fetch', async (_url, init) => {
    requests.push(JSON.parse(init.body));
    return Response.json(response(verdict));
  });
  return requests;
}

test('motion-only classification requires an explicit, consistent rejection and nonempty evidence', () => {
  for (const verdict of [rejected, motion, {...rejected, motionOnly:false}, {pass:true, issues:[], motionOnly:false}]) {
    assert.deepEqual(parseQualityVerdict(response(verdict)), verdict);
  }
  for (const bad of [
    {...motion, motionOnly:'true'}, {...motion, motionOnly:1}, {...motion, motionOnly:null},
    {...motion, pass:true}, {...motion, pass:true, issues:[]}, {...motion, issues:[]}, {...motion, issues:[' ']},
  ]) {
    assert.throws(() => parseQualityVerdict(response(bad)), {code:'QUALITY_OUTPUT_INVALID'});
  }
});

test('action prompts keep single-frame evidence separate from final motion and ordinary reviews', async t => {
  const requests = mockReview(t, {pass:true, issues:[]});
  for (const options of [frame, video, {...frame, kind:'reference'}, {...video, kind:'trial'}]) {
    assert.deepEqual(await reviewVisual(options), {pass:true, issues:[]});
    const {input, text:{format}, store} = requests.at(-1);
    const prompt = input[0].content.map(item => item.text).join('\n');
    assert.deepEqual(input[0].content.filter(c => c.type === 'input_image').map(c => c.image_url), options.images);
    assert.equal(store, false);
    assert.equal(format.strict, true);
    assert.equal(format.schema.additionalProperties, false);
    if (options.kind === 'action_video' || options.kind === 'trial') {
      assert.match(prompt, /各采样帧必须是纯黑背景/);
      assert.doesNotMatch(prompt, /不得出现[^。]*纯黑背景/);
    }
    if (options === frame || options === video) {
      assert.deepEqual(format.schema.properties.motionOnly, {type:'boolean'});
      assert.ok(format.schema.required.includes('motionOnly'));
      assert.match(prompt, /迎接来访者/);
      assert.match(prompt, /画质、身份一致性、完整性.*安全要求全部通过/);
      assert.match(prompt, /混合问题、证据不足或无法判断.*false/);
      assert.match(prompt, /第二角色/);
      if (options === frame) {
        assert.match(prompt, /只评价单帧中可见的证据/);
        assert.match(prompt, /一处静态可见/);
        assert.match(prompt, /不要求仅凭这张图猜中动作名称/);
        assert.doesNotMatch(prompt, /图C|图D|middle_frame|明显表达该动作的起始状态/);
      } else {
        assert.match(prompt, /图 C：从开头和结尾之间选取的动作过程帧，不一定在视频正中时刻/);
        assert.match(prompt, /首、中、尾帧确认实际动作符合目标/);
        assert.match(prompt, /中帧应有可辨认的动作，不能完全静止/);
        assert.match(prompt, /首尾姿势可以不同/);
      }
    } else {
      assert.equal(format.schema.properties.motionOnly, undefined);
      assert.doesNotMatch(prompt, /motionOnly/);
    }
  }
});

test('video review requires target and three frames, and motion insufficiency never passes', async t => {
  const insufficient = {pass:false, issues:['视频中人物几乎静止'], motionOnly:true};
  const requests = mockReview(t, insufficient);
  for (const options of [{...video, images:images.slice(0, 3)}, {...video, styleDescription:' '}]) {
    await assert.rejects(reviewVisual(options), /动作复核需要/);
  }
  assert.equal(requests.length, 0);
  const owner = {videoBytes:new Uint8Array([8])};
  const opts = {...video, owner, key:'motionQuality', commit:async () => {}};
  assert.deepEqual(await checkpointedReview(opts), insufficient);
  assert.equal(owner.motionQualityVersion, ACTION_REVIEW_VERSION);
  delete owner.motionQuality;
  assert.deepEqual(await checkpointedReview({...opts, retryReview:true}), insufficient);
  assert.equal(requests.length, 1);
  assert.equal(owner.videoBytes[0], 8);
});

for (const rawOnly of [false, true]) {
  test(`manual resume rechecks a v6 action rejection once, preserving media and evidence (rawOnly=${rawOnly})`, async t => {
    const requests = mockReview(t, motion);
    const raw = response(rejected);
    const startFrame = {bytes:new Uint8Array([2])};
    const owner = {startFrame, startFrameQualityVersion:6, startFrameQualityIntent:true, startFrameQualityResponse:raw};
    if (!rawOnly) owner.startFrameQuality = rejected;
    const saved = [];
    const opts = {...frame, owner, key:'startFrameQuality', commit:async () => saved.push(structuredClone(owner))};
    assert.equal(QUALITY_REVIEW_VERSION, 6);
    assert.ok(ACTION_REVIEW_VERSION > QUALITY_REVIEW_VERSION);
    if (!rawOnly) assert.equal(await checkpointedReview(opts), rejected);
    assert.equal(requests.length, 0);
    assert.deepEqual(await checkpointedReview({...opts, retryReview:true}), motion);
    assert.equal(owner.startFrame, startFrame);
    assert.equal(owner.startFrameQualityVersion, ACTION_REVIEW_VERSION);
    assert.deepEqual(saved[0].startFrameQualityPrevious, {verdict:rejected, version:6, response:raw});
    assert.equal(saved[0].startFrameQualityResponse, undefined);
    assert.equal(saved[0].startFrameQualityIntent, true);
    assert.deepEqual(await checkpointedReview({...opts, retryReview:true}), motion);
    assert.equal(requests.length, 1);
  });
}

test('local duplicates, current checks, prior approvals and unchanged trial/reference reviews stay cached', async t => {
  const requests = mockReview(t, motion);
  const duplicate = {pass:false, issues:['动作首帧与参考图或已有首帧完全重复，请改变起势。']};
  for (const [options, verdict, intent, version, duplicateStartFrame] of [
    [frame, duplicate, false, 6], [frame, duplicate, true, 6, true], [frame, rejected, true, ACTION_REVIEW_VERSION],
    [frame, {pass:true, issues:[]}, true, 6], [video, rejected, true, 6],
    [{...video, kind:'trial'}, rejected, true, 6], [{...frame, kind:'reference'}, rejected, true, 6],
  ]) {
    const owner = {quality:verdict, qualityIntent:intent, qualityVersion:version, duplicateStartFrame};
    const opts = {...options, owner, key:'quality', commit:async () => assert.fail('unexpected checkpoint')};
    assert.equal(await checkpointedReview({...opts, retryReview:true}), verdict);
  }
  assert.equal(requests.length, 0);
});

test('a refusal alongside a JSON fragment cannot authorize video acceptance or replacement after restart', async t => {
  const owner={};
  let calls=0;
  t.mock.method(globalThis,'fetch',async()=>{
    calls++;
    return Response.json({...response(motion),output:[{type:'message',content:[{type:'refusal'}]}]});
  });
  const options={...video,owner,key:'motionQuality',commit:async()=>{}};
  await assert.rejects(checkpointedReview(options),{code:'QUALITY_OUTPUT_INVALID'});
  assert.equal(owner.motionQualityResponse.blocked,true);
  await assert.rejects(checkpointedReview({...options,owner:structuredClone(owner)}),{code:'QUALITY_OUTPUT_INVALID'});
  assert.equal(calls,1);
  assert.equal(owner.motionQuality,undefined);
  assert.throws(()=>parseQualityVerdict(response({pass:true,issues:['结果不确定'],motionOnly:false})),
    {code:'QUALITY_OUTPUT_INVALID'});
});

test('cancelling during a review reservation does not create a phantom paid request',async t=>{
  const owner={};
  const signal=new AbortController();
  const requests=mockReview(t,motion);
  await assert.rejects(checkpointedReview({...video,owner,key:'motionQuality',signal:signal.signal,
    commit:async()=>signal.abort()}),{name:'AbortError'});
  assert.equal(owner.motionQualityIntent,undefined);
  assert.deepEqual(requests,[]);
});
