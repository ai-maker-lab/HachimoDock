"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");

const { HookHttpServer } = require("../packages/clawd-backend-service/src/headless-mqtt");

test("HookHttpServer.readRequestJson preserves split multi-byte UTF-8 chunks without corruption", () => {
  const server = new HookHttpServer({});
  const req = new EventEmitter();
  const expected = {
    state: "speaking",
    display_content: "正在处理中文任务与表情🎉，确保分片解码无乱码",
  };
  const encoded = Buffer.from(JSON.stringify(expected), "utf8");

  let resultError = null;
  let resultData = null;
  server.readRequestJson(req, 64 * 1024, (err, data) => {
    resultError = err;
    resultData = data;
  });

  // Emit 1 byte at a time so every multi-byte UTF-8 character crosses chunk boundaries.
  for (let i = 0; i < encoded.length; i += 1) {
    req.emit("data", encoded.subarray(i, i + 1));
  }
  req.emit("end");

  assert.equal(resultError, null);
  assert.deepEqual(resultData, expected);
  assert.equal(resultData.display_content.includes("\uFFFD"), false);
});

test("HookHttpServer.readRequestJson handles request errors once and enforces maxBytes", () => {
  const server = new HookHttpServer({});

  const abortedReq = new EventEmitter();
  const calls = [];
  server.readRequestJson(abortedReq, 1024, (err, data) => {
    calls.push({ err, data });
  });
  abortedReq.emit("data", Buffer.from('{"partial":', "utf8"));
  abortedReq.emit("error", new Error("aborted"));
  abortedReq.emit("end");
  assert.equal(calls.length, 1);
  assert.match(calls[0].err.message, /aborted/);

  const bigReq = new EventEmitter();
  const bigCalls = [];
  server.readRequestJson(bigReq, 16, (err, data) => {
    bigCalls.push({ err, data });
  });
  bigReq.emit("data", Buffer.from("a".repeat(20), "utf8"));
  bigReq.emit("end");
  assert.equal(bigCalls.length, 1);
  assert.match(bigCalls[0].err.message, /payload too large/);
});
