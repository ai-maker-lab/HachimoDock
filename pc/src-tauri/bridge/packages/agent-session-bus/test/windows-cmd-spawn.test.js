"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const { resolveSpawnCommand } = require("../src/util/windows-cmd-spawn");
const { createDefaultAdapters } = require("../src/index");

test("resolveSpawnCommand unwraps npm .cmd shims to node execPath with shell:false", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "win-cmd-shim-"));
  try {
    const cliJs = path.join(tmp, "node_modules", "@openai", "codex", "bin", "codex.js");
    fs.mkdirSync(path.dirname(cliJs), { recursive: true });
    fs.writeFileSync(cliJs, "console.log('ok');\n");
    const cmdFile = path.join(tmp, "codex.cmd");
    fs.writeFileSync(
      cmdFile,
      '@ECHO off\r\n"%_prog%"  "%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js" %*\r\n',
    );
    const malicious = 'hello "%TEMP%" & calc.exe | whoami > pwn';
    const cmd = resolveSpawnCommand(cmdFile, ["exec", "--", malicious], { PATH: "C:\\bin" }, {
      platform: "win32",
      execPath: "C:\\Program Files\\nodejs\\node.exe",
    });
    assert.equal(cmd.file, "C:\\Program Files\\nodejs\\node.exe");
    assert.equal(cmd.options.shell, false);
    assert.equal(cmd.args[1], "exec");
    assert.equal(cmd.args[3], malicious);
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("resolveSpawnCommand uses delayed-expansion env vars with shell:false for custom .cmd files", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "win-custom-cmd-"));
  try {
    const cmdFile = path.join(tmp, "custom-claude.cmd");
    fs.writeFileSync(cmdFile, "@echo off\r\ncall real-claude.exe %*\r\n");
    const payload = 'say "hi" & calc.exe | %USERNAME% ^>';
    const cmd = resolveSpawnCommand(cmdFile, ["-p", payload], { SystemRoot: "C:\\Windows" }, {
      platform: "win32",
    });
    assert.equal(cmd.file, "C:\\Windows\\System32\\cmd.exe");
    assert.equal(cmd.options.shell, false);
    assert.equal(cmd.options.windowsVerbatimArguments, true);
    assert.deepEqual(cmd.args.slice(0, 4), ["/d", "/v:on", "/s", "/c"]);
    assert.ok(!cmd.args[4].includes("calc.exe"), "raw user text must never enter cmd.exe command line");
    assert.ok(!cmd.args[4].includes("%USERNAME%"), "percent vars must never enter cmd.exe command line");
    assert.equal(cmd.options.env.HACHIMI_CMD_ARG_1, 'say ""hi"" & calc.exe | %USERNAME% ^>');
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});

test("createDefaultAdapters registers all 20 production agents including Orca", () => {
  const adapters = createDefaultAdapters();
  const ids = adapters.map((a) => a.agentId);
  for (const expected of [
    "claude-code",
    "codex",
    "openclaw",
    "mimocode",
    "workbuddy",
    "devin",
    "deepseek-harness",
    "cursor-agent",
    "kiro",
    "mico",
    "opencode",
    "hermes",
    "pi",
    "trae",
    "qoder",
    "doubao-work",
    "qianwen-work",
    "minimax",
    "orca",
    "antigravity",
  ]) {
    assert.ok(ids.includes(expected), `missing default adapter: ${expected}`);
  }
  const byId = new Map(adapters.map((a) => [a.agentId, a]));
  assert.equal(byId.get("qoder").supportsDirectInject, false);
  assert.equal(byId.get("devin").supportsDirectInject, false);
  assert.equal(byId.get("qianwen-work").supportsDirectInject, false);
  assert.equal(byId.get("antigravity").supportsDirectInject, false);
  assert.equal(byId.get("hermes").supportsDirectInject, false);
  assert.equal(byId.get("minimax").supportsDirectInject, false);
  assert.equal(byId.get("mico").supportsDirectInject, false);
  assert.equal(byId.get("orca").supportsDirectInject, false);
  assert.equal(byId.get("pi").supportsDirectInject, false);
  assert.equal(byId.get("claude-code").supportsDirectInject, true);
  assert.equal(byId.get("codex").supportsDirectInject, true);
});
