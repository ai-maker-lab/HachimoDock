/**
 * [Input] DeepSeek Harness production wiring in Rust discovery/allowlists and the managed bridge sidecar.
 * [Output] Static wiring checks: DSH status uses the managed bus, while voice uses the current visible composer with no bound-history fallback.
 * [Pos] test node in pc/src
 */

import test from "node:test";
import { createRequire } from "node:module";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const read = (relativePath) => readFileSync(new URL(relativePath, import.meta.url), "utf8");

test("managed bridge sidecar registers the DeepSeek Harness adapter", () => {
  const bridge = read("../src-tauri/bridge/packages/clawd-backend-service/src/headless-mqtt.js");
  const busPackage = JSON.parse(read("../src-tauri/bridge/packages/agent-session-bus/package.json"));
  assert.match(bridge, /createDefaultAdapters\(\{ log: busLog, lazy: true \}\)/);
  const require = createRequire(import.meta.url);
  const { createDefaultAdapters } = require("../src-tauri/bridge/packages/agent-session-bus/src/index.js");
  const file = require.resolve("../src-tauri/bridge/packages/agent-session-bus/src/adapters/dsh.js");
  const adapters = createDefaultAdapters({ lazy: true });
  const adapter = adapters.find(item => item.agentId === "deepseek-harness");
  assert.ok(adapter);
  assert.equal(require.cache[file], undefined);
  assert.equal(adapter.supportsDirectInject, true);
  assert.ok(require.cache[file]);
  adapter.dispose();
  assert.equal(busPackage.exports["./adapters/dsh"], "./src/adapters/dsh.js");
});

test("Rust routes DeepSeek voice through the current visible composer, not bound history", () => {
  const rust = read("../src-tauri/src/lib.rs");

  assert.match(rust, /detect_dsh\(\),/);
  assert.match(rust, /KNOWN_USB_STATE_SOURCES:[^=]+=[\s\S]*?"deepseek-harness"/);
  assert.match(
    rust,
    /"deepseek-harness" \| "deepseek" \| "dsh" => Some\("deepseek-harness"\.to_string\(\)\)/,
  );
  assert.match(rust, /"deepseek-harness" => "deepseek-harness"\.to_string\(\)/);
  assert.match(
    read("../src-tauri/src/agent_delivery.rs"),
    /"deepseek-harness" \| "deepseek" \| "dsh" => "DeepSeek Harness"\.to_string\(\)/,
  );
  // These are static native-wiring assertions, not an AX/UIA runtime test.
  const body = (name) => {
    const start = rust.indexOf(`fn ${name}(`);
    assert.notEqual(start, -1, `missing native contract ${name}`);
    const end = rust.indexOf("\n}", start);
    assert.notEqual(end, -1, `missing native contract boundary ${name}`);
    return rust.slice(start, end + 2);
  };
  assert.match(body("agent_uses_current_composer_only"), /"deepseek-harness"/);
  assert.match(body("agent_uses_visible_composer"), /agent_uses_current_composer_only\(agent_id\)/);
  assert.match(body("should_use_current_visible_session"), /\|\| agent_uses_current_composer_only\(agent_id\)/);
  assert.match(body("device_voice_bound_target_is_addressable"), /!agent_uses_current_composer_only\(&target\.agent_id\)/);
  assert.match(body("agent_streams_voice_draft"), /!agent_uses_current_composer_only\(agent_id\)/);
});

test("DSH interrupt action is wired end to end and gated by selected agent", () => {
  const rust = read("../src-tauri/src/lib.rs");
  const dashboard = read("DeviceDashboard.jsx");
  const panel = read("dashboard/BoardButtonPanel.jsx");
  assert.match(rust, /dsh_interrupt/);
  assert.match(rust, /fn interrupt_dsh_session/);
  assert.match(dashboard, /dsh_interrupt/);
  assert.match(panel, /selectedAgentId !== "deepseek-harness"/);
});
