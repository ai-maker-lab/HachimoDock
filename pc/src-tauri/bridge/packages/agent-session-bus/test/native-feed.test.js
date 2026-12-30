"use strict";

const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { setTimeout: delay } = require("node:timers/promises");
const { createAgentSessionBus, createDefaultAdapters } = require("../src/index");
const { LocalStatePublisher } = require("../../clawd-backend-service/src/headless-mqtt");

test("managed adapters are loaded on demand and disposal leaves unused adapters cold", () => {
  const file = require.resolve("../src/adapters/hermes");
  assert.equal(require.cache[file], undefined);
  const lazy = createDefaultAdapters({ lazy: true });
  const desktop = require.resolve("../src/adapters/desktop-composer");
  const ids = lazy.map(adapter => adapter.agentId);
  assert.equal(ids.length, 20);
  assert.ok(ids.includes("orca"));
  assert.ok(ids.includes("pi"));
  assert.equal(new Set(ids).size, ids.length);
  assert.ok(ids.includes("minimax"));
  lazy.forEach(adapter => adapter.dispose());
  assert.equal(require.cache[desktop], undefined);
  assert.equal(require.cache[file], undefined);
  const target = lazy.find(adapter => adapter.agentId === "hermes");
  assert.equal(target.supportsDirectInject, false);
  assert.ok(require.cache[file]);
  assert.deepEqual(lazy.map(a => a.agentId), createDefaultAdapters().map(a => a.agentId));
});

test("read-authenticated wake follows the state or speech commit, without carrying task text", async t => {
  const state = fs.mkdtempSync(path.join(os.tmpdir(), "hachi-state-wake-"));
  const probes = [];
  const adapters = ["codex", "hermes"].map(agentId => ({
    agentId,
    async isAvailable() { probes.push(agentId); return { ready: true }; },
  }));
  const bus = createAgentSessionBus({ port: 0, adapters, log() {} });
  const port = await bus.start();
  t.after(async () => {
    await bus.stop();
    fs.rmSync(state, { recursive: true, force: true });
  });
  const url = `http://127.0.0.1:${port}/agent`;
  const headers = bus.authorizationHeaders("read");
  const read = async (route, signal) => {
    const response = await fetch(url + route, { headers, signal });
    assert.equal(response.status, 200);
    return response.json();
  };
  assert.equal((await fetch(url + "/state-revision")).status, 401);
  await read("/status?agentId=codex");
  assert.deepEqual(probes, ["codex"]);
  assert.deepEqual(await read("/state-revision"), { revision: 0 });
  const publisher = new LocalStatePublisher({ localStateDir: state, onCommit: (...hint) => bus.stateChanged(...hint) });
  publisher._localSpeechDir = state;
  const waiting = read("/state-revision?after=0", AbortSignal.timeout(3000));
  for (let i = 0; i < 100 && !bus._stateWaiters.size; i++) await delay(10);
  assert.equal(bus._stateWaiters.size, 1);
  publisher.publishSource({ source: "codex", sessionId: "a", state: "working" });
  assert.deepEqual(await waiting, { revision: 1 });
  assert.equal(JSON.parse(fs.readFileSync(path.join(state, "codex.json"))).state, "working");
  publisher.publishSpeech("codex", { displayContent: "fixture" });
  assert.deepEqual(await read("/state-revision?after=1"), { revision: 2 });
  assert.equal(JSON.parse(fs.readFileSync(path.join(state, "codex.json"))).displayContent, "fixture");
  const delta = await read("/state-revision?keys=1&after=0");
  assert.equal(delta.revision, 2);
  assert.equal(delta.changes.length, 2);
  assert.equal(delta.changes[0].kind, "state");
  assert.equal(delta.changes[0].keys[0], "codex");
  assert.match(delta.changes[0].keys[1], /^codex--session-[a-f0-9]{24}$/);
  assert.deepEqual(delta.changes[1], { kind:"speech", keys:["codex"] });
  assert.doesNotMatch(JSON.stringify(delta), /fixture|working|sessionId|displayContent/);
  assert.deepEqual(await read("/state-revision?keys=1"), { revision:2, changes:null });
  const ctl = new AbortController();
  const cancelled = read("/state-revision?after=2", ctl.signal);
  for (let i = 0; i < 100 && !bus._stateWaiters.size; i++) await delay(10);
  ctl.abort();
  await assert.rejects(cancelled, { name: "AbortError" });
  for (let i = 0; i < 100 && bus._stateWaiters.size; i++) await delay(10);
  assert.equal(bus._stateWaiters.size, 0);
  bus.stateChanged("state", ["../escape"]);
  assert.deepEqual(await read("/state-revision?keys=1&after=2"), { revision:3, changes:null });
  for (let i=0;i<65;i++) bus.stateChanged("state", ["codex"]);
  assert.deepEqual(await read("/state-revision?keys=1&after=3"), { revision:68, changes:null });
});
