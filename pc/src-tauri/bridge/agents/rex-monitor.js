const { spawn, execFile } = require('node:child_process');
const { promisify } = require('node:util');
const { createInterface } = require('node:readline');
const { createHash } = require('node:crypto');
const { existsSync } = require('node:fs');
const { homedir } = require('node:os');
const path = require('node:path');
const run = promisify(execFile);
const terminal = 'com.superlogical.terminal';
const states = new Map(Object.entries({ working: 'working', blocked: 'waiting_user', done: 'done', error: 'error', idle: 'idle' }));

// Follow the latest active task. A background completion must not displace it.
// Removing a record or losing the connection clears it without implying success.
function statusIndex(onState) {
  const records = new Map();
  let current, last;
  function render() {
    let next = records.get(current);
    const active = value => value && ['working', 'waiting_user'].includes(value.state);
    if (!next) {
      for (const value of records.values()) {
        if (!next || (active(value) && !active(next)) ||
            (active(value) === active(next) && value.time > next.time)) next = value;
      }
    }
    const sessionKey = next?.key || current;
    const payload = { source: 'rex', channel: 'rex', sessionId: sessionKey && createHash('sha256').update(sessionKey).digest('hex'),
      state: next?.state || 'idle', event: 'RexProgramStatus', sessionTitle: next?.title || 'Rex' };
    current = next?.key;
    const signature = JSON.stringify(payload);
    if (signature !== last) { last = signature; onState(payload); }
  }
  function key(session, block, id) { return JSON.stringify([session, block, id]); }
  return {
    refresh: render,
    set(session, block, id, record) {
      if (!record || !states.has(record.state)) return;
      const k = key(session, block, id);
      const time = Date.parse(record.updated_at) || 0;
      if (time < (records.get(k)?.time || 0)) return;
      const selected = records.get(current);
      const busy = state => state === 'working' || state === 'waiting_user';
      const state = states.get(record.state);
      if (!selected || (time >= selected.time && (busy(state) || !busy(selected.state)))) current = k;
      records.set(k, { key: k, session, block, state: states.get(record.state), time,
        title: String(record.effective_app || record.app || 'Rex').slice(0, 120) });
      render();
    },
    remove(session, block, ids) {
      let changed = false;
      for (const [k, value] of records) {
        if ((!session || session === value.session) && (!block || block === value.block) &&
            (!ids || ids.some(id => key(session, block, id) === k))) { records.delete(k); changed = true; }
      }
      if (changed) render();
    },
  };
}

function startRexMonitor({ enabled, onState, executable }) {
  if (!enabled) return { stop() {} };
  const bundled = path.join(homedir(), 'Library/Application Support/com.superlogical.rex/RexServer/Versions/Current/Rex Server.app/Contents/MacOS/rex');
  const cli = executable || (process.platform === 'darwin' && existsSync(bundled) ? bundled : 'rex');
  const options = ['--autostart=false', '--timeout', '3s'];
  let stopped = false, child, timer, controller;
  const index = statusIndex(onState);
  function connect() {
    controller = new AbortController();
    const signal = controller.signal;
    const touched = new Set();
    let loading = true;
    const stream = spawn(cli, [...options, 'events', '--all', '--json'], { stdio: ['ignore', 'pipe', 'ignore'], windowsHide: true });
    child = stream;
    const lines = createInterface({ input: stream.stdout });
    lines.on('line', line => {
      let event;
      try { event = JSON.parse(line); } catch { return; }
      const data = event.payload, session = data?.session_id;
      if (!session) return;
      if (event.type === 'session_destroyed') {
        if (loading) touched.add(session);
        index.remove(session); return;
      }
      const inner = data.event, block = inner?.payload?.block_id;
      if (!block) return;
      if (inner.type === 'block_closed') {
        if (loading) touched.add(block);
        index.remove(session, block); return;
      }
      const notice = inner.payload;
      if (inner.type !== 'block_event' || notice.creator_name !== terminal) return;
      if (notice.name === 'program_status_changed') {
        const { id, record } = notice.payload;
        if (loading) touched.add(JSON.stringify([block, id]));
        index.set(session, block, id, record);
      } else if (notice.name === 'program_status_removed') {
        const ids = notice.payload.ids;
        if (loading) for (const id of ids) touched.add(JSON.stringify([block, id]));
        index.remove(session, block, ids);
      }
    });
    async function query(args) {
      const result = await run(cli, [...options, ...args], { signal, timeout: 5000, windowsHide: true });
      return JSON.parse(result.stdout);
    }
    stream.once('spawn', async () => {
      try {
        const { sessions } = await query(['ls', '--json']);
        for (const { session_id: session } of sessions) {
          const { blocks } = await query(['block', 'ls', '-s', session, '--json']).catch(() => ({ blocks: [] }));
          for (const { block_id: block, creator_name } of blocks) {
            if (signal.aborted) return;
            if (creator_name !== terminal) continue;
            const { records } = await query(['block', 'call', '-s', session, '-b', block, 'program_status']).catch(() => ({ records: [] }));
            for (const record of records) {
              const id = record.id || '';
              if (!signal.aborted && !touched.has(session) && !touched.has(block) && !touched.has(JSON.stringify([block, id]))) index.set(session, block, id, record);
            }
          }
        }
      } catch { /* Stream events remain authoritative when the initial scan is unavailable. */ }
      finally { loading = false; touched.clear(); if (!signal.aborted) index.refresh(); }
    });
    stream.on('error', () => {}); // close also fires after spawn failure.
    stream.once('close', () => {
      controller.abort(); lines.close(); index.remove();
      if (!stopped) timer = setTimeout(connect, 3000);
    });
  }
  connect();
  return { stop() { stopped = true; clearTimeout(timer); controller.abort(); child.kill(); } };
}
module.exports = { startRexMonitor, statusIndex };
