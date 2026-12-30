/**
 * [Input] Volcano Ark Responses API thinking-model request builder.
 * [Output] Node regression coverage for partial prompt receipts, model refusal handling and multimodal/text-only payloads.
 * [Pos] test node in pc/src/lib/avatar-pipeline
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import {
  DEFAULT_THINKING_MODEL,
  buildThinkingModelRequest,
  callThinkingModel,
  parseThinkingModelResponse,
} from "./thinking-model.js";

test("analysis access failures retain the actual requested model ID", async () => {
  const originalFetch = globalThis.fetch;
  let calls = 0;
  globalThis.fetch = async () => {
    calls++;
    return Response.json({ error: { code: "ModelNotOpen", message: "model is not activated" } }, { status: 404 });
  };
  try {
    await assert.rejects(callThinkingModel({ thinking: { apiKey: "fixture-only", model: "ep-analysis-fixture" }, image: {} }), error => {
      assert.match(error.message, /thinking model \(ep-analysis-fixture\) HTTP 404/);
      assert.equal(error.status, 404);
      return true;
    });
    assert.equal(calls, 1);
  } finally { globalThis.fetch = originalFetch; }
});

test('prompt JSON is constrained, persisted before parse and replayed locally without billing',async()=>{
  assert.equal(buildThinkingModelRequest({thinking:{},image:{}}).body.text.format.type,'json_object');
  const old=globalThis.fetch;let calls=0,saved;
  globalThis.fetch=async()=>{calls++;return Response.json({output_text:'{persona: {}}'});};
  try {
    const args={thinking:{apiKey:'fixture'},image:{},onResponse:async value=>{saved=value;}};
    await assert.rejects(callThinkingModel(args),e=>e.code==='PROMPT_OUTPUT_INVALID');assert.equal(calls,1);assert.equal(saved.output_text,'{persona: {}}');
    await assert.rejects(callThinkingModel({...args,cachedResponse:saved}));assert.equal(calls,1);
    const valid=await callThinkingModel({...args,cachedResponse:{output_text:'{"persona":{},"prompts":[]}'}});assert.deepEqual(valid.prompts,[]);assert.equal(calls,1);
  }finally{globalThis.fetch=old;}
});

test("explicit partial recovery uses the same local result before and after a restart without another POST", async () => {
  const persona = {identity_summary: "A brown dog with a blue collar"};
  const prompts = [{family: "done", prompt: "Lift in delight"}, {family: "done", prompt: "Another take"}];
  const text = JSON.stringify({persona, prompts});
  const args = {thinking:{apiKey:"fixture"}, image:{}, families:["welcome", "done"], repairPartialPrompts:true};
  const old = globalThis.fetch;
  let requests = 0, receipt;
  globalThis.fetch = async () => {
    requests++;
    return Response.json({status:"completed", output:[{type:"message", content:[{type:"output_text", text}]}]});
  };
  try {
    const fresh = await callThinkingModel({...args, onResponse: async raw => {receipt = raw;}});
    assert.equal(receipt.output_text, text);
    const cached = await callThinkingModel({...args, cachedResponse:receipt});
    assert.deepEqual(cached.prompts, fresh.prompts);
    assert.deepEqual(parseThinkingModelResponse(receipt, args).prompts, fresh.prompts);
    assert.deepEqual(cached.persona, persona);
    assert.deepEqual(cached.prompts.map(item => item.family), args.families);
    assert.deepEqual(cached.prompts[1], prompts[0]);
    const strict = await callThinkingModel({...args, repairPartialPrompts:false, cachedResponse:receipt});
    assert.deepEqual(strict.prompts, prompts);
    assert.equal(requests, 1);
  } finally { globalThis.fetch = old; }
});

test("refusals survive a checkpoint and block even a usable-looking partial response", async () => {
  const opts = {thinking:{apiKey:"fixture"}, image:{}, families:["welcome", "done"], repairPartialPrompts:true};
  const partial = {persona:{identity_summary:"A teal robot"},prompts:[{family:"done",prompt:"Lift up"}]};
  const output_text = JSON.stringify(partial);
  const blocked = error => error.code === "PROMPT_RESPONSE_BLOCKED";
  for (const raw of [
    {status:"incomplete"}, {status:"failed"}, {status:"in_progress"}, {truncated:true}, {error:{code:"blocked"}},
    {output:[{content:[{type:"refusal"}]}]}, {choices:[{finish_reason:"content_filter"}]},
    {output_text:JSON.stringify({...partial, refusal:"declined"})},
    {output_text:JSON.stringify({...partial, prompts:[...partial.prompts,{family:"welcome", refusal:"declined"}]})},
  ]) assert.throws(() => parseThinkingModelResponse({output_text, ...raw}, opts), blocked);
  for (const text of ["", "{broken", "[]", "{}", JSON.stringify({...partial, prompts:[]}), output_text+" more"]) {
    assert.throws(() => parseThinkingModelResponse({output_text:text}, opts), {code:"PROMPT_OUTPUT_INVALID"});
  }
  const old = globalThis.fetch;
  let requests = 0, receipt;
  globalThis.fetch = async () => {
    requests++;
    return Response.json({status:"completed",output_text,output:[{type:"message",content:[{type:"refusal",refusal:"declined"}]}]});
  };
  try {
    await assert.rejects(callThinkingModel({...opts,onResponse:async value => {receipt=value;}}), blocked);
    assert.equal(receipt.blocked, true);
    assert.equal(receipt.output_text, "");
    await assert.rejects(callThinkingModel({...opts,cachedResponse:receipt}), blocked);
    assert.equal(requests, 1);
  } finally { globalThis.fetch = old; }
});

test("default Doubao 2.0 thinking request uses Ark Responses API with image input", () => {
  const request = buildThinkingModelRequest({
    thinking: { apiKey: "test-key" },
    image: { dataUrl: "data:image/png;base64,abc123" },
    appearanceName: "小狗",
    personality: "活泼",
  });

  assert.equal(request.apiUrl, "https://ark.cn-beijing.volces.com/api/v3/responses");
  assert.equal(DEFAULT_THINKING_MODEL, "doubao-seed-2-1-lite-260915");
  assert.equal(request.body.model, DEFAULT_THINKING_MODEL);
  assert.deepEqual(request.body.thinking, {type:"disabled"});
  assert.equal(request.body.input.length, 1);
  assert.equal(request.body.input[0].role, "user");
  assert.deepEqual(
    request.body.input[0].content.map((part) => part.type),
    ["input_image", "input_text"],
  );
  assert.equal(request.body.input[0].content[0].image_url, "data:image/png;base64,abc123");
  assert.match(request.body.input[0].content[1].text, /小狗/);
  assert.doesNotMatch(request.body.input[0].content[1].text, /纯文本模型，不支持图片输入/);
  assert.equal("messages" in request.body, false);
});

test("text-only DeepSeek thinking models omit input_image", () => {
  const request = buildThinkingModelRequest({
    thinking: { apiKey: "test-key", model: "deepseek-v3-2-251201" },
    image: { dataUrl: "data:image/png;base64,abc123" },
  });

  assert.deepEqual(
    request.body.input[0].content.map((part) => part.type),
    ["input_text"],
  );
  assert.equal(
    request.body.input[0].content.some((part) => "image_url" in part),
    false,
  );
  assert.match(request.body.input[0].content[0].text, /纯文本模型，不支持图片输入/);
  assert.equal(request.body.thinking, undefined);
});

test("explicit reasoning is retained and unknown endpoints receive no guessed thinking switch", () => {
  const base = {image:{dataUrl:"data:image/png;base64,abc"}};
  assert.deepEqual(buildThinkingModelRequest({...base,thinking:{reasoningEffort:"high"}}).body.thinking,{type:"enabled"});
  assert.equal(buildThinkingModelRequest({...base,thinking:{model:"ep-private-endpoint"}}).body.thinking,undefined);
  assert.equal(buildThinkingModelRequest({...base,thinking:{baseUrl:"https://custom.example.test"}}).body.thinking,undefined);
});

test("thinking request prompt uses the caller-provided family list", () => {
  const request = buildThinkingModelRequest({
    thinking: { apiKey: "test-key" },
    image: { dataUrl: "data:image/png;base64,abc123" },
    families: [
      {
        family: "working",
        label: "working",
        playback: "loop_state",
        motion_brief: "desk work",
        prop_policy: "Required small marker prop: one tiny keyboard.",
      },
    ],
  });

  const text = request.body.input[0].content.find((part) => part.type === "input_text").text;
  assert.match(text, /"family": "working"/);
  assert.doesNotMatch(text, /touch\.right/);
  assert.doesNotMatch(text, /touch\.left/);
});
