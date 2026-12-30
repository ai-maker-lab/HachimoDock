"use strict";

const test = require("node:test");
const assert = require("node:assert/strict");
const { EventEmitter } = require("node:events");

const { HookHttpServer } = require("../packages/clawd-backend-service/src/headless-mqtt");

test("managed membership accepts only control-authorized complete normalized snapshots", () => {
  const applied = [];
  const server = new HookHttpServer({
    capability: { authorize(req, roles) { return roles.includes(req.headers.role); } },
    onFollowMembership(data) { applied.push(data); },
  });
  const profile = { enabledAgents: ["codex", "workbuddy"], selectedAgentId: "codex", antigravityEnabled: false };
  function post(payload, role = "control", origin) {
    const req = Object.assign(new EventEmitter(), {
      method: "POST", url: "/follow-membership",
      headers: { host: "127.0.0.1:23333", role, origin },
      socket: { remoteAddress: "127.0.0.1", localPort: 23333 },
    });
    let status, result;
    server.handleRequest(req, {
      writeHead(code) { status = code; },
      end(data) { result = JSON.parse(data); },
    });
    req.emit("data", Buffer.from(JSON.stringify(payload)));
    req.emit("end");
    return { status, result };
  }
  for (const role of ["read", "hook", ""]) assert.equal(post(profile, role).status, 401);
  assert.equal(post(profile, "control", "https://example.org").status, 403);
  for (const invalid of [
    { enabledAgents: [] }, { enabledAgents: ["codex", "codex"] },
    { enabledAgents: ["codex", "cursor"] }, { enabledAgents: ["codex", "../other"] },
    { enabledAgents: ["codex", "workbuddy", "qoder", "kiro"] },
    { selectedAgentId: "work-buddy" }, { antigravityEnabled: "yes" },
    { antigravityEnabled: true }, { extra: true }, { extra: "x".repeat(1024) },
  ]) assert.equal(post({ ...profile, ...invalid }).status, 400);
  assert.equal(applied.length, 0);
  assert.deepEqual(post(profile), { status: 200, result: {
    ok: true, enabledAgents: profile.enabledAgents, selectedAgentId: profile.selectedAgentId,
  } });
  assert.deepEqual(applied, [profile]);
  const followHealth = { ready: false, entries: [{ id: "syncWorkBuddy", phase: "starting" }] };
  server.config.onFollowMembership = () => followHealth;
  assert.deepEqual(post(profile), { status: 202, result: { ok: false, followHealth,
    enabledAgents: profile.enabledAgents, selectedAgentId: profile.selectedAgentId } });
  server.config.onFollowMembership = () => { throw Error("internal details"); };
  assert.deepEqual(post(profile), { status: 503, result: { ok: false, code: "FOLLOW_MONITOR_UNAVAILABLE" } });
  delete server.config.onFollowMembership;
  assert.equal(post(profile).status, 404);
});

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
