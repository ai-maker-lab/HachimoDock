import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { validateBundledP4Firmware } from './desktop-firmware-batch.mjs';
import { syncRuntimeMirrors } from './sync-local-tools.mjs';

function temporary(t) {
  const root = mkdtempSync(join(tmpdir(), 'hachimo-batch-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  return root;
}

test('all four installed images must match their receipt, source profiles and common build', t => {
  const root = temporary(t);
  mkdirSync(join(root, 'firmware'));
  const manifest = join(root, 'manifest.json');
  const records = [];
  const profiles = [];
  const commit = 'f'.repeat(12);
  for (const [board, prefix] of [['wifi6', 'esp32_p4_wifi6_system_settings'], ['pico', 'esp32_p4_pico']]) {
    for (const family of ['v1', 'v3']) {
      const file = board === 'wifi6' ? (family === 'v1' ? 'firmware.bin' : 'firmware-v3.bin') : 'firmware-pico-' + family + '.bin';
      const version = '0.7.143-p4-r341-' + board;
      profiles.push('[env:' + prefix + '_' + family + ']\ncustom_p4_project_version = ' + version);
      const data = Buffer.alloc(400);
      data[0] = 0xe9;
      data.writeUInt16LE(18, 12);
      data.writeUInt16LE(family === 'v1' ? 1 : 300, 15);
      data.writeUInt16LE(family === 'v1' ? 199 : 399, 17);
      data.writeUInt32LE(0xabcd5432, 32);
      data.write(version, 48);
      data.write('pet_manager_p4_runtime', 80);
      data.write(version + '+' + commit, 200);
      writeFileSync(join(root, file), data);
      records.push({ file, version, bytes: data.length, sha256: createHash('sha256').update(data).digest('hex') });
    }
  }
  writeFileSync(join(root, 'firmware/platformio.ini'), profiles.join('\n'));
  writeFileSync(manifest, JSON.stringify(records));
  const check = () => validateBundledP4Firmware(root, root, { manifest });
  assert.equal(check().length, 4);
  const last = records.at(-1);
  const data = readFileSync(join(root, last.file));
  data[data.indexOf(commit)] = 'a'.charCodeAt(0);
  writeFileSync(join(root, last.file), data);
  assert.throws(check, /batch digest/);
  last.sha256 = createHash('sha256').update(data).digest('hex');
  writeFileSync(manifest, JSON.stringify(records));
  assert.throws(check, /Mixed firmware build/);
  writeFileSync(manifest, JSON.stringify(records.slice(0, 3)));
  assert.throws(check, /four OTA/);
});

test('mirror check reports missing and stale resources without changing them', t => {
  const repository = temporary(t);
  const dir = sub => join(repository, 'pc', sub);
  mkdirSync(dir('src/component-center'), { recursive: true });
  mkdirSync(dir('skills/petui/scripts'), { recursive: true });
  const target = dir('skills/petui/scripts/app-form.mjs');
  writeFileSync(dir('src/component-center/app-form.js'), "import { f } from './device-json.js';\n");
  const options = { repository, selected: ['app-form'] };
  assert.throws(() => syncRuntimeMirrors(options), /app-form.mjs/);
  syncRuntimeMirrors({ ...options, check: false });
  assert.match(readFileSync(target, 'utf8'), /device-json\.mjs/);
  assert.equal(syncRuntimeMirrors(options), 1);
  writeFileSync(target, 'stale');
  assert.throws(() => syncRuntimeMirrors(options), /app-form.mjs/);
  assert.equal(readFileSync(target, 'utf8'), 'stale');
});
