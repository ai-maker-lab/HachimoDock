const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const { isAbsoluteNodeBinPath, resolveNodeBin } = require("../hooks/server-config");
const { registerHooks } = require("../hooks/install");
const { registerCodeBuddyHooks } = require("../hooks/codebuddy-install");
const { registerCursorHooks } = require("../hooks/cursor-install");
const { registerGeminiHooks } = require("../hooks/gemini-install");

const versionInfo = { version: "2.1.0", source: "test", status: "known" };

function tempDir(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "legacy-hook-install-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  return dir;
}

const installers = [
  {
    name: "claude",
    file: "settings.json",
    event: "Stop",
    marker: "clawd-hook.js",
    run: (file, nodeBin) => registerHooks({ settingsPath: file, nodeBin, silent: true, claudeVersionInfo: versionInfo }),
  },
  {
    name: "codebuddy",
    file: "settings.json",
    event: "Stop",
    marker: "codebuddy-hook.js",
    run: (file, nodeBin) => registerCodeBuddyHooks({ settingsPath: file, nodeBin, silent: true }),
  },
  {
    name: "cursor",
    file: "hooks.json",
    event: "stop",
    marker: "cursor-hook.js",
    run: (file, nodeBin) => registerCursorHooks({ hooksPath: file, nodeBin, silent: true }),
  },
  {
    name: "gemini",
    file: "settings.json",
    event: "SessionEnd",
    marker: "gemini-hook.js",
    run: (file, nodeBin) => registerGeminiHooks({ settingsPath: file, nodeBin, silent: true }),
  },
];

function hookCommands(entries) {
  const commands = [];
  for (const entry of entries) {
    if (typeof entry.command === "string") commands.push(entry.command);
    for (const hook of Array.isArray(entry.hooks) ? entry.hooks : []) {
      if (typeof hook.command === "string") commands.push(hook.command);
    }
  }
  return commands;
}

for (const installer of installers) {
  test(`${installer.name} installer strips BOM and wraps object-valued event hooks`, (t) => {
    const file = path.join(tempDir(t), installer.file);
    const existing = { matcher: "", hooks: [{ type: "command", command: "third-party-hook" }], command: "third-party-hook" };
    fs.writeFileSync(file, "\uFEFF" + JSON.stringify({ keep: true, hooks: { [installer.event]: existing } }), "utf8");

    installer.run(file, "/opt/node/bin/node");
    const saved = JSON.parse(fs.readFileSync(file, "utf8"));
    assert.equal(saved.keep, true);
    const entries = saved.hooks[installer.event];
    assert.ok(Array.isArray(entries));
    assert.deepEqual(entries[0], existing);
    assert.ok(hookCommands(entries).some((command) => command.includes(installer.marker)));
  });

  test(`${installer.name} installer refuses non-object roots or hooks without rewriting`, (t) => {
    const dir = tempDir(t);
    for (const content of ["[]", "null", JSON.stringify({ hooks: [] }), JSON.stringify({ hooks: "x" })]) {
      const file = path.join(dir, installer.file);
      fs.writeFileSync(file, content, "utf8");
      assert.throws(() => installer.run(file, "/opt/node/bin/node"), /must be a JSON object/);
      assert.equal(fs.readFileSync(file, "utf8"), content);
    }
  });

  test(`${installer.name} installer preserves an existing Windows node path when detection fails`, (t) => {
    const file = path.join(tempDir(t), installer.file);
    const winNode = "C:\\Program Files\\Pet Manager\\bridge\\runtime\\node.exe";
    installer.run(file, winNode);
    installer.run(file, null);
    const saved = JSON.parse(fs.readFileSync(file, "utf8"));
    const commands = hookCommands(saved.hooks[installer.event]).filter((command) => command.includes(installer.marker));
    assert.ok(commands.length > 0);
    for (const command of commands) assert.ok(command.includes(`"${winNode}"`), command);
  });
}

test("resolveNodeBin embeds the running node.exe on Windows outside Electron", () => {
  const execPath = "C:\\Program Files\\Pet Manager\\bridge\\runtime\\node.exe";
  assert.equal(resolveNodeBin({ platform: "win32", isElectron: false, execPath }), execPath);
  assert.equal(resolveNodeBin({ platform: "win32", isElectron: true, execPath }), null);
});

test("isAbsoluteNodeBinPath recognises POSIX, drive and UNC paths", () => {
  for (const value of ["/usr/local/bin/node", "C:\\node\\node.exe", "d:/tools/node.exe", "\\\\server\\share\\node.exe", "//server/share/node.exe"]) {
    assert.equal(isAbsoluteNodeBinPath(value), true, value);
  }
  for (const value of ["node", "C:node.exe", "", null, "\\\\"]) {
    assert.equal(isAbsoluteNodeBinPath(value), false, String(value));
  }
});
