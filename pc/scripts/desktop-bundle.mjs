import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { validateBundledP4Firmware } from './desktop-firmware-batch.mjs';

const repository = fileURLToPath(new URL('../../', import.meta.url));

function launchTauri(args) {
  const cli = fileURLToPath(import.meta.resolve('@tauri-apps/cli/tauri.js'));
  const result = spawnSync(process.execPath, [cli, ...args], { stdio: 'inherit' });
  if (result.error) throw result.error;
  return result.status ?? 1;
}

export function buildDesktopBundle(args, {
  root = repository, manifest = process.env.PET_MANAGER_OTA_MANIFEST, run = launchTauri,
} = {}) {
  const tauri = join(root, 'pc/src-tauri');
  const { bundle } = JSON.parse(readFileSync(join(tauri, 'tauri.conf.json'), 'utf8'));
  const snapshot = mkdtempSync(join(tauri, 'firmware/.staging-bundle-'));
  try {
    const resources = {};
    for (const [source, destination] of Object.entries(bundle.resources)) {
      if (!source.startsWith('firmware/esp32-p4/')) continue;
      const name = basename(source);
      copyFileSync(join(tauri, source), join(snapshot, name));
      // Tauri uses JSON Merge Patch. Delete the shared input and keep its
      // install path, including when another build stages firmware mid-bundle.
      resources[source] = null;
      resources[`firmware/${basename(snapshot)}/${name}`] = destination;
    }
    validateBundledP4Firmware(root, snapshot, { manifest });
    const separator = args.indexOf('--');
    const options = separator === -1 ? args : args.slice(0, separator);
    const runnerArgs = separator === -1 ? [] : args.slice(separator);
    return run(['build', ...options, '--config', JSON.stringify({ bundle: { resources } }), ...runnerArgs]);
  } finally {
    rmSync(snapshot, { recursive: true, force: true });
  }
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exitCode = buildDesktopBundle(process.argv.slice(2));
}
