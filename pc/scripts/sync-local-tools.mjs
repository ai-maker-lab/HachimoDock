// The browser owns the preview runtime. The independently shipped authoring SDK
// uses .mjs for sibling imports and carries its own compiled WASM resources.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../../', import.meta.url));
const adapters = [
  'app-form', 'app-navigation', 'app-runtime', 'app-transitions', 'app-viewport', 'app-writers',
  'bodies-core', 'bodies-schema', 'canvas-core', 'classic-core', 'collection-core', 'component-program',
  'credential-vault', 'd-surface', 'device-json', 'form-v1-core', 'form-v2-core', 'form-v3-core',
  'fruit-core', 'input-policy', 'local-tools', 'program-core', 'scene-core', 'service-bridge',
  'side-core', 'store-budget', 'texts-schema', 'variable-owners',
];
const generated = [
  'collection-bytes.mjs', 'form-v1-bytes.mjs', 'form-v2-bytes.mjs', 'form-v3-bytes.mjs',
  'navigation-bytes.mjs', 'program-bytes.mjs', 'program-bytes-v2.mjs',
  'canvas-core.wasm', 'classic-core.wasm', 'collection-core.wasm', 'form-v1-core.wasm',
  'form-v2-core.wasm', 'form-v3-core.wasm', 'fruit-core.wasm', 'navigation-core.wasm',
  'program-core.wasm', 'program-core-v2.wasm', 'side-core.wasm',
];
const preview = 'pc/src/component-center/';
const sdk = 'pc/skills/petui/scripts/';
const files = new Map([
  ...adapters.map(name => [name, [preview + name + '.js', sdk + name + '.mjs']]),
  ...generated.map(name => [name, [preview + name, sdk + name]]),
  ['windows-acl', ['pc/src-tauri/bridge/packages/agent-session-bus/src/adapters/windows-acl.js',
    'integrations/dsh-hachimodock/windows-acl.js']],
]);

export function syncRuntimeMirrors({ repository = root, check = true, selected = [...files.keys()] } = {}) {
  for (const name of selected) {
    if (!files.has(name)) throw new Error('Unknown shared runtime mirror: ' + name);
  }
  const stale = [];
  for (const name of selected) {
    const [source, target] = files.get(name);
    let expected = readFileSync(join(repository, source));
    if (adapters.includes(name)) {
      expected = Buffer.from(expected.toString('utf8').replace(/(from\s+['"]\.\/[\w-]+)\.js(?=['"])/g, '$1.mjs'));
    }
    const destination = join(repository, target);
    if (existsSync(destination) && expected.equals(readFileSync(destination))) continue;
    if (check) stale.push(target);
    else writeFileSync(destination, expected);
  }
  if (stale.length) throw new Error('Regenerate shared runtime mirrors with npm run sync:mirrors\n' + stale.join('\n'));
  return selected.length;
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const selected = args.filter(name => name !== '--check');
  const count = syncRuntimeMirrors({ check: args.includes('--check'), ...(selected.length ? { selected } : {}) });
  console.log(count + ' shared runtime files match their source.');
}
