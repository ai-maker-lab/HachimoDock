// Run the production guest with deterministic transport completions. Physical
// input and the real relay are exercised separately.
import assert from 'node:assert/strict';
import fs from 'node:fs';
const module = await WebAssembly.compile(fs.readFileSync(process.argv[2]));
for (const quiet of [false, true]) {
  let wasm, next = 1, card, sealed, draws = 0, delivered = false;
  const events = [], handles = new Map(), sends = [];
  const utf8 = new TextEncoder(), reader = new TextDecoder();
  const view = (at, n) => new Uint8Array(wasm.exports.memory.buffer, at, n);
  const pair = 'a'.repeat(32), incoming = 'b'.repeat(32), key = 'p'.repeat(44);
  const host = {
    canvas640() {}, rect() { draws++; }, text() { draws++; },
    load(slot, fallback) { return slot === 3 ? Number(quiet) : fallback; },
    save() {}, random_u32() { return 123; },
    service_submit(at, n) {
      const r = JSON.parse(reader.decode(view(at, n)));
      const id = next++;
      let data = '', status = 200;
      if (r.op === 'inbox.notice') {
        card = { ...r, id };
        return id;
      }
      if (r.op === 'box.public') data = key;
      else if (r.op === 'box.open') data = '04/PEER';
      else if (r.op === 'box.seal') { sealed = r; data = 'sealed'; }
      else if (r.op === 'wss.open') status = 0;
      else if (r.op === 'http') {
        const body = JSON.parse(r.body);
        if (r.path.endsWith('/poll')) {
          data = JSON.stringify({paired: true, pair, peerKey: key, lastSentId: null,
            message: delivered ? null : { id: incoming, envelope: 'received' }});
        } else if (r.path.endsWith('/ack')) {
          assert.equal(body.id, incoming);
          delivered = true;
        } else if (r.path.endsWith('/send')) {
          sends.push(body);
          data = '{"accepted":true}';
        } else throw Error(r.path);
      } else throw Error(r.op);
      handles.set(id, utf8.encode(data));
      events.push({ request: id, handle: id, type: r.op, status });
      return id;
    },
    service_poll(at, n) {
      if (!events.length) return 0;
      const bytes = utf8.encode(JSON.stringify(events.shift()));
      view(at, n).set(bytes);
      return bytes.length;
    },
    service_read(id, offset, at, n) {
      const bytes = handles.get(id).subarray(offset, offset+n);
      view(at,n).set(bytes); return bytes.length;
    },
    service_release(id) { handles.delete(id); }
  };
  const imports = {};
  for (const { module: namespace, name } of WebAssembly.Module.imports(module)) {
    const fn = host[name] ?? (name.startsWith('text') ? host.text : undefined);
    assert.ok(fn, name);
    (imports[namespace] ??= {})[name] = fn;
  }
  wasm = await WebAssembly.instantiate(module, imports);
  wasm.exports.hachi_init();
  const tick = () => wasm.exports.hachi_event(7, 250, 0);
  for (let i=0; i<35 && !delivered; i++) tick();
  assert.ok(delivered);
  if (quiet) { assert.equal(card,undefined); continue; }
  assert.equal(card.title,'PEER'); assert.equal(card.text,'早点休息');
  wasm.exports.hachi_event(8,card.id+1,0); // stale
  wasm.exports.hachi_event(8,card.id,0);   // valid while ACK is in flight
  wasm.exports.hachi_event(8,card.id,0);   // duplicate
  for (let i=0; i<100; i++) tick();
  assert.equal(sealed.text,'05/PET'); assert.equal(sealed.pair,pair);
  assert.equal(sends.length,1); assert.equal(sends[0].id,sealed.id);
  assert.notEqual(sealed.id,incoming); assert.equal(draws,0);
}
