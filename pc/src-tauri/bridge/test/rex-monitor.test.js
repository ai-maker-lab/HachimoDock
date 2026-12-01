const test = require('node:test');
const assert = require('node:assert/strict');
const { statusIndex } = require('../agents/rex-monitor');
const { SessionMetricsTracker } = require('../packages/clawd-backend-service/src/status-metrics');

test('Rex follows ordered program reports across blocks and clears removed tasks', () => {
  const seen = [];
  const tracker = new SessionMetricsTracker();
  const index = statusIndex(payload => seen.push(tracker.apply(payload, Date.now())));
  const report = (block, state, second) => index.set('session', block, '', {
    state, updated_at: `2026-12-01T00:00:0${second}Z`,
  });
  report('first', 'working', 1);
  report('second', 'blocked', 2);
  const secondId = seen.at(-1).sessionId;
  report('first', 'done', 3);
  report('second', 'working', 1); // late initial snapshot
  assert.deepEqual(seen.map(p => p.state), ['working', 'waiting_user']);
  report('second', 'done', 4);
  report('second', 'working', 5);
  report('second', 'error', 6);
  assert.deepEqual(seen.slice(-3).map(p => p.state), ['done', 'working', 'error']);
  assert.equal(seen.at(-1).sessionId, secondId);
  index.remove('session', 'first', ['']);
  index.remove('session', 'second', ['']);
  assert.equal(seen.at(-1).state, 'idle');
});
