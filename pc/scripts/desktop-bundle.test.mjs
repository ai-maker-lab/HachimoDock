import { createHash } from 'node:crypto';
import { mkdtempSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { buildDesktopBundle } from './desktop-bundle.mjs';

function fixture(t) {
  const root = mkdtempSync(join(tmpdir(), 'hachimo-desktop-ota-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const tauri = join(root, 'pc/src-tauri');
  const installed = join(tauri, 'firmware/esp32-p4');
  const manifest = join(root, 'batch.json');
  mkdirSync(installed, { recursive: true });
  mkdirSync(join(root, 'firmware'));
  const rows = [];
  const profiles = [];
  const resources = { 'icons/test.png': 'icons/test.png' };
  for (const board of ['wifi6', 'pico']) {
    for (const family of ['v1', 'v3']) {
      const prefix = board === 'wifi6' ? 'wifi6_system_settings' : 'pico';
      const file = board === 'wifi6' ? (family === 'v1' ? 'firmware.bin' : 'firmware-v3.bin') : `firmware-pico-${family}.bin`;
      const version = '0.7.143-p4-r341-' + board;
      profiles.push(`[env:esp32_p4_${prefix}_${family}]\ncustom_p4_project_version = ${version}`);
      const bytes = Buffer.alloc(320);
      bytes[0] = 0xe9;
      bytes.writeUInt16LE(18, 12);
      bytes.writeUInt16LE(family === 'v1' ? 1 : 300, 15);
      bytes.writeUInt16LE(family === 'v1' ? 199 : 399, 17);
      bytes.writeUInt32LE(0xabcd5432, 32);
      bytes.write(version, 48);
      bytes.write('pet_manager_p4_runtime', 80);
      bytes.write(version + '+123456789abc', 200);
      writeFileSync(join(installed, file), bytes);
      rows.push({ file, version, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') });
      resources['firmware/esp32-p4/' + file] = 'firmware/esp32-p4/' + file;
    }
  }
  writeFileSync(manifest, JSON.stringify(rows));
  writeFileSync(join(root, 'firmware/platformio.ini'), profiles.join('\n'));
  writeFileSync(join(tauri, 'tauri.conf.json'), JSON.stringify({ bundle: { resources } }));
  return { root, tauri, installed, manifest, rows };
}

test('NSIS and MSI read private verified inputs even after another batch replaces the staged files', t => {
  const { root, tauri, installed, manifest, rows } = fixture(t);
  const options = ['--bundles', 'nsis,msi', '--config', 'variant.json'];
  const result = buildDesktopBundle([...options, '--', '--locked'], { root, manifest, run(args) {
    assert.deepEqual(args.slice(0, -4), ['build', ...options]);
    assert.equal(args.at(-4), '--config');
    assert.deepEqual(args.slice(-2), ['--', '--locked']);
    const { bundle: { resources } } = JSON.parse(args.at(-3));
    assert.equal(Object.keys(resources).length, 8);
    for (const { file } of rows) writeFileSync(join(installed, file), 'next batch');
    for (const [source, destination] of Object.entries(resources)) {
      if (source.startsWith('firmware/esp32-p4/')) {
        assert.equal(destination, null);
      } else {
        const { file, sha256 } = rows.find(row => row.file === basename(source));
        assert.equal(destination, 'firmware/esp32-p4/' + file);
        assert.equal(createHash('sha256').update(readFileSync(join(tauri, source))).digest('hex'), sha256);
      }
    }
    return 17;
  } });
  assert.equal(result, 17);
  assert.deepEqual(readdirSync(join(tauri, 'firmware')), ['esp32-p4']);
});

test('a partial replacement fails before Tauri starts and removes its private copy', t => {
  const { root, tauri, installed, manifest } = fixture(t);
  writeFileSync(join(installed, 'firmware-pico-v3.bin'), 'incomplete stage');
  assert.throws(() => buildDesktopBundle([], { root, manifest, run: () => assert.fail('Tauri launched') }),
    /ESP-IDF/);
  assert.deepEqual(readdirSync(join(tauri, 'firmware')), ['esp32-p4']);
});
