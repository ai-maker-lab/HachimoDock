// The factory catalog owns the desktop order. Firmware-only and optional
// packages must never re-enter a desktop build through an old staging tree.
import assert from 'node:assert/strict';
import {lstatSync, readFileSync, readdirSync} from 'node:fs';
import {join} from 'node:path';

export function desktopComponentIds(repositoryRoot) {
  const {components} = JSON.parse(readFileSync(join(repositoryRoot, 'firmware/factory-config.json')));
  const ids = components.ids.filter(id => !components.firmwareOnlyIds?.includes(id));
  assert.ok(ids.length && ids.every(id => /^[a-z][a-z0-9_-]{0,43}$/.test(id)), 'invalid desktop catalog');
  assert.equal(new Set(ids).size, ids.length, 'duplicate desktop component id');
  return ids;
}

export function checkDesktopComponents(directory, ids) {
  const entries = readdirSync(directory, {withFileTypes: true});
  assert.ok(entries.every(entry => entry.isDirectory()), 'unexpected file or symlink in bundled component root');
  assert.deepEqual(entries.map(entry => entry.name).sort(), [...ids].sort(),
    'bundled component list differs from the factory catalog');
  for (const id of ids) {
    const root = join(directory, id);
    const manifest = JSON.parse(readFileSync(join(root, 'component.json')));
    assert.equal(manifest.id, id, `component identity mismatch: ${id}`);
    assert.ok(lstatSync(join(root, 'runtime/widget.json'), {throwIfNoEntry: false})?.isFile(),
      `missing bundled runtime: ${id}`);
  }
}
