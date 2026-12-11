import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const source = readFileSync(new URL("./BluetoothDataPanel.jsx", import.meta.url), "utf8");

test("Bluetooth data panel scopes snapshots and mutations by device identity only", () => {
  assert.match(source, /const scope = JSON\.stringify\(\[board, connection, Boolean\(wired\)\]\);/);
  assert.doesNotMatch(source, /JSON\.stringify\(\[board, connection, Boolean\(wired\), active\]\)/);
  assert.match(source, /\}, \[scope, active, busy, revision\]\);/);
  assert.match(source, /useEffect\(\(\) => \{ setSaveError\(""\); setError\(""\); \}, \[scope\]\);/);
  assert.match(source, /if \(latest\.current === scope\) await invoke\("desktop_ble_setting", \{ board: board \|\| current\.host\.target, enabled: next \}\);/);
});

test("Bluetooth data panel keeps the last snapshot on transient poll errors", () => {
  assert.doesNotMatch(source, /setState\(null\); setError/);
  assert.match(source, /setState\(prev => prev\?\.scope === scope \? prev : null\); setError\(String\(e\?\.message \|\| e\)\);/);
  assert.match(source, /!current \? \(error \? "读取蓝牙设置失败，正在重试…" : "正在读取蓝牙设置…"\)/);
});
