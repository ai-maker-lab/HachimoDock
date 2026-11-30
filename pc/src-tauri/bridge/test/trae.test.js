"use strict";
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { stateForHook } = require("../hooks/trae-hook");
const { registerTraeHooks } = require("../hooks/trae-install");

test("TRAE routes bounded display data only to the reported session", () => {
  const input = { session_id: "session-A", hook_event_name: "UserPromptSubmit", prompt: "x".repeat(600) };
  const event = stateForHook(input);
  assert.equal(event.agent_id, "trae");
  assert.equal(event.session_id, input.session_id);
  assert.equal(event.display_content.length, 480);
  assert.equal(event.state, "working");
  assert.equal(stateForHook({ ...input, session_id: "" }), null);
  assert.equal(stateForHook({ ...input, hook_event_name: "Unknown" }), null);
  assert.equal(stateForHook({ ...input, hook_event_name: "Notification", notification_type: "permission_prompt" }).state, "notification");
  assert.equal(stateForHook({ ...input, hook_event_name: "Stop" }).completed_work, true);
});

test("TRAE upgrades its own hook once and preserves other integrations", (t) => {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "trae-hook-"));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const directory = path.join(home, ".trae-cn");
  fs.mkdirSync(directory);
  const file = path.join(directory, "hooks.json");
  const existing = { hooks: [{ type: "command", command: "another-integration" }] };
  fs.writeFileSync(file, JSON.stringify({ version: 1, hooks: { Stop: [existing] } }));
  assert.ok(registerTraeHooks({ home, nodeBin: "/old path/node" }).added);
  assert.ok(registerTraeHooks({ home, nodeBin: "/new path/node" }).added);
  assert.equal(registerTraeHooks({ home, nodeBin: "/new path/node" }).added, 0);
  const groups = JSON.parse(fs.readFileSync(file, "utf8")).hooks.Stop;
  assert.equal(groups.length, 2);
  assert.deepEqual(groups[0], existing);
  assert.match(groups[1].hooks[0].command, /new path/);
});
