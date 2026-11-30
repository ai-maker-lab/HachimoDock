const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const http = require('node:http');
const { createCapability } = require('../packages/agent-session-bus/src/local-capability');
const { HookHttpServer } = require('../packages/clawd-backend-service/src/headless-mqtt');

test('a new Magpie request clears the previous terminal state in the same session', () => {
  const { SessionMetricsTracker } = require('../packages/clawd-backend-service/src/status-metrics');
  const tracker = new SessionMetricsTracker();
  for (const [state, event] of [['working', 'MagpieRequest'], ['done', 'MagpieResponseFinished'], ['working', 'MagpieRequest'], ['error', 'MagpieRequestFailed'], ['working', 'MagpieRequest']]) {
    const snapshot = tracker.apply({ source: 'magpie', sessionId: 'same-session', state, event }, Date.now());
    assert.equal(snapshot.state, state);
  }
});

test('Magpie sends local gateway states through the authenticated bridge', async (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'magpie-dock-'));
  t.mock.method(os, 'homedir', () => dir);
  const capability = createCapability();
  const received = [];
  const bridge = new HookHttpServer({ capability, onState: payload => received.push(payload) });
  const server = http.createServer((req, res) => bridge.handleRequest(req, res));
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  t.after(async () => {
    await new Promise(resolve => server.close(resolve));
    fs.rmSync(dir, { recursive: true, force: true });
  });
  capability.publish({ hookPort: server.address().port });
  const { onRequest, onResponse } = await import('../hooks/hachimodock-magpie/hooks.mjs');
  const ctx = { session: 'sample', origin: 'local' };
  await onRequest({}, ctx);
  await onResponse({ stop_reason: 'tool_use' }, ctx);
  await onResponse({ stop_reason: 'end_turn' }, ctx);
  await onResponse({}, { ...ctx, success: false });
  await onRequest({}, { ...ctx, origin: 'remote' });
  assert.deepEqual(received.map(p => p.state), ['working', 'done', 'error']);
  assert.ok(received.every(p => p.agent_id === 'magpie' && p.session_id === 'sample'));
});
