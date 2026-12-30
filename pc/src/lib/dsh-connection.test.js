import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createDshConnectionController, dshFollowTarget } from './dsh-connection.js';

test('only selecting DeepSeek installs; reselecting after switching agents retries setup', async () => {
  const calls = [];
  const c = createDshConnectionController(async command => { calls.push(command); return { ok: true }; });
  for (const id of ['', 'workbuddy', 'codex', 'mimocode']) await c.select(id);
  assert.equal(calls.length, 0);
  await Promise.all([c.select('deepseek-harness'), c.select('deepseek-harness')]);
  await c.select('deepseek-harness');
  assert.deepEqual(calls, ['connect_dsh_desktop']);
  await c.select('workbuddy');
  await c.select('deepseek-harness');
  assert.equal(calls.length, 2);
});

test('a failed or unconfirmed setup stays silent in the UI and can recover on reselection', async () => {
  let calls = 0;
  const c = createDshConnectionController(async () => {
    calls++;
    if (calls === 1) throw new Error('synthetic-private-value');
    return { ok: calls === 3 };
  });
  for (let i = 0; i < 3; i++) {
    await c.select('deepseek-harness');
    await c.select('codex');
  }
  assert.equal(calls, 3);
});

test('selection changes cannot publish stale status or race two installers', async () => {
  const pending = []; let calls = 0;
  const c = createDshConnectionController(() => { calls++; return new Promise(resolve => pending.push(resolve)); });
  const old = c.select('deepseek-harness'); await Promise.resolve();
  await c.select('workbuddy'); c.select('deepseek-harness');
  assert.equal(calls, 1);
  pending.shift()({ ok: true }); await old; await Promise.resolve();
  assert.equal(calls, 2);
  const current = c.select('deepseek-harness');
  pending.shift()({ ok: true }); await current;
});

test('leaving DeepSeek before the queued invocation starts never installs for another agent', async () => {
  let calls = 0;
  const c = createDshConnectionController(async () => { calls++; return { ok: true }; });
  const pending = c.select('deepseek-harness');
  await c.select('workbuddy');
  await pending;
  assert.equal(calls, 0);
});

test('owner retirement cancels unsubmitted work and ignores late results without notifying an unmounted view', async () => {
  let calls = 0, resolve;
  const c = createDshConnectionController(() => { calls++; return new Promise(r => { resolve = r; }); });
  const pending = c.select('deepseek-harness');
  await Promise.resolve();
  c.retire();
  resolve({ ok: true });
  await pending;
  assert.equal(calls, 1);
  await c.select('codex');
  assert.equal(calls, 1);
});

test('StrictMode setup-cleanup-setup admits only the current queued installer', async () => {
  let calls = 0;
  const c = createDshConnectionController(async () => { calls++; return { ok: true }; });
  const retired = c.select('deepseek-harness');
  c.retire();
  c.select('deepseek-harness');
  await retired;
  await c.select('deepseek-harness');
  assert.equal(calls, 1);
});

test('diagnostic retry is explicit, follows only the selected DSH agent and shares one installation', async () => {
  let attempts = 0;
  const c = createDshConnectionController(async () => ({ ok: ++attempts > 1 }));
  assert.equal(await c.retry(), false);
  assert.equal(await c.select('deepseek-harness'), false);
  assert.deepEqual(await Promise.all([c.retry(), c.retry()]), [true, true]);
  c.retire();
  assert.equal(await c.retry(), false);
  assert.equal(attempts, 2);
});

test('App is the single persistent follow-install owner, including without a dashboard', () => {
  const read = p => readFileSync(new URL(p, import.meta.url), 'utf8');
  const app = read('../App.jsx');
  assert.match(app, /useDshFollowConnection\(hasTauriRuntime\(\) && !pendingFollow\s+\? dshFollowTarget\(selectedAgentId, enabledAgents, agentOptions\) : ""\)/);
  assert.doesNotMatch(app, /LanAgentSessionFeed/);
  assert.match(app, /dashboardBinding && \(\s*<DeviceDashboard/);
  assert.doesNotMatch(app, /DshConnectionPanel|dshFollowConnection\.message/);
  for (const f of ['../DeviceDashboard.jsx', '../dashboard/VoiceAssistantPanel.jsx']) {
    assert.doesNotMatch(read(f), /ensureOptionalDshDesktop|useDshFollowConnection\(/);
  }
  const hook = read('../dashboard/useDshFollowConnection.js');
  assert.match(hook, /return \(\) => owner\.retire\(\)/);
  assert.doesNotMatch(hook, /setInterval|fetchAgentBusStatus|role=|重试连接/);
});

test('detected Harness stays connected across target changes only in the followed three', async () => {
  const id = 'deepseek-harness';
  const found = [{ id, detected: true }];
  const queue = new Set(['codex', id, 'workbuddy']);
  assert.equal(dshFollowTarget(id), id);
  assert.equal(dshFollowTarget('codex', queue, []), '');
  assert.equal(dshFollowTarget('codex', ['a','b','c',id], found), '');
  assert.equal(dshFollowTarget('codex', [], found), '');
  const calls = [];
  const c = createDshConnectionController(async command => { calls.push(command); return { ok: true }; });
  for (const selected of queue) await c.select(dshFollowTarget(selected, queue, found));
  assert.deepEqual(calls, ['connect_dsh_desktop']);
});
