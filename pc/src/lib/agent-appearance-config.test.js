/**
 * [Input] Agent-to-appearance assignment helper.
 * [Output] Node regression coverage for stable ChatGPT（Codex）/Claude labels, default ordering/selection, per-channel appearance binding, and single active desktop-channel behavior.
 * [Pos] test node in pc/src/lib
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import {
  activeDesktopAssignment,
  assignAppearanceToAgent,
  assignedAgentIds,
  dashboardAgents,
  ENABLED_AGENTS_STORAGE_KEY,
  FIXED_AGENT_OPTIONS,
  loadEnabledAgents,
  micoRuntimePending,
  normalizeDetectedAgents,
  pickFirstDetectedAgentId,
  sanitizeAgentAppearanceMap,
  shouldConfirmChannelSwitch,
  toSingleAgentSet,
  toMultiAgentSet,
} from "./agent-appearance-config.js";
import { deviceVoiceTransportReady } from "./agent-voice-capabilities.js";

function installStorage(initial = {}) {
  const values = new Map(Object.entries(initial));
  globalThis.localStorage = {
    getItem: (key) => values.get(key) || null,
    setItem: (key, value) => values.set(key, String(value)),
    removeItem: (key) => values.delete(key),
    clear: () => values.clear(),
  };
  return values;
}

test("the fixed Agent order lists WorkBuddy first and puts Antigravity after MiMo", () => {
  assert.equal(pickFirstDetectedAgentId(normalizeDetectedAgents([{id: "codex", detected: true}, {id: "workbuddy", detected: true}]), "codex"), "codex");
  assert.deepEqual(
    FIXED_AGENT_OPTIONS.map((agent) => agent.id),
    [
      "workbuddy",
      "codex",
      "deepseek-harness",
      "mimocode",
      "antigravity",
      "claude-code",
      "doubao-work",
      "qianwen-work",
      "minimax",
      "trae",
      "qoder",
      "cursor-agent",
      "openclaw",
      "hermes",
      "devin",
      "kiro",
      "opencode",
      "mico",
      "pi",
      "orca",
    ],
  );
  assert.deepEqual(
    FIXED_AGENT_OPTIONS.map((agent) => agent.label),
    [
      "WorkBuddy", "ChatGPT（Codex）", "DeepSeek Harness", "MiMo Desktop / MiMoCode",
      "Antigravity", "Claude", "豆包工作", "千问办公", "MiniMax Code", "TRAE", "Qoder", "Cursor", "OpenClaw", "Hermes Agent", "Devin", "Kiro", "OpenCode", "MiCO", "Pi", "Orca",
    ],
  );
  assert.equal(
    FIXED_AGENT_OPTIONS.find((agent) => agent.id === "devin").detail,
    "跟随 Devin 云端会话状态与气泡，Windows 版可向 Devin Desktop 当前对话追加语音草稿",
  );
});

test("home places Orca then MiCO immediately after Qianwen without changing the follow or scan order", () => {
  const options = Object.freeze(normalizeDetectedAgents([{id: "mico", detected: true}]));
  const ids = options.map(a => a.id);
  const displayed = dashboardAgents(options).map(a => a.id);
  assert.deepEqual(displayed.slice(6, 11), ["doubao-work", "qianwen-work", "orca", "mico", "minimax"]);
  assert.deepEqual(ids, options.map(a => a.id));
  assert.equal(new Set(displayed).size, options.length);
  const others = options.filter(a => a.id !== "qianwen-work");
  assert.deepEqual(dashboardAgents(others), others);
  assert.deepEqual(dashboardAgents([undefined, {id:"mico"}, {id:"qianwen-work"}]).map(a => a.id), ["qianwen-work", "mico"]);
});

test("MiCO without a log supports manual follow and Windows drafts but skips automatic selection", () => {
  const detail = "等待 MiCO 生成任务日志";
  const agents = normalizeDetectedAgents([
    { id: "mico", detected: true, ready: false, status: "runtime_unavailable", detail },
  ]);
  const waiting = agents.find(agent => agent.id === "mico");
  assert.equal(waiting.detail, detail);
  assert.equal(micoRuntimePending(waiting), true);
  assert.equal(micoRuntimePending({ ...waiting, id: "mimocode" }), false);
  assert.equal(micoRuntimePending({ ...waiting, detected: false }), false);
  assert.equal(pickFirstDetectedAgentId(agents, "codex"), "");
  assert.deepEqual([...toMultiAgentSet(["codex", "mico"])], ["codex", "mico"]);
  const ready = { ...waiting, ready: true, status: "ready" };
  assert.equal(micoRuntimePending(ready), false);
  assert.equal(pickFirstDetectedAgentId([ready]), "mico");
  for (const agent of [waiting, ready]) {
    assert.equal(deviceVoiceTransportReady(agent.id, "windows", agent.ready), true);
    assert.equal(deviceVoiceTransportReady(agent.id, "macos", agent.ready), false);
  }
});

test("assignAppearanceToAgent keeps one channel bound to at most one appearance", () => {
  const next = assignAppearanceToAgent(
    {
      codex: "builtin-terrier",
    },
    "codex",
    "custom-cloud",
  );

  assert.deepEqual(next, {
    codex: "custom-cloud",
  });
});

test("assignAppearanceToAgent preserves other channel appearance settings", () => {
  const next = assignAppearanceToAgent(
    {
      codex: "builtin-terrier",
      "claude-code": "custom-cloud",
    },
    "claude-code",
    "builtin-terrier",
  );

  assert.deepEqual(next, {
    codex: "builtin-terrier",
    "claude-code": "builtin-terrier",
  });
});

test("assignAppearanceToAgent clears only the selected channel when no appearance is selected", () => {
  const next = assignAppearanceToAgent(
    {
      codex: "builtin-terrier",
      "claude-code": "custom-cloud",
    },
    "claude-code",
    "",
  );

  assert.deepEqual(next, {
    codex: "builtin-terrier",
  });
});

test("sanitizeAgentAppearanceMap keeps valid per-channel assignments", () => {
  const next = sanitizeAgentAppearanceMap(
    {
      "claude-code": "custom-cloud",
      codex: "builtin-terrier",
    },
    [{ id: "builtin-terrier" }, { id: "custom-cloud" }],
  );

  assert.deepEqual(next, {
    "claude-code": "custom-cloud",
    codex: "builtin-terrier",
  });
});

test("channel switch warnings only appear when changing the current followed channel", () => {
  const map = { codex: "builtin-terrier", "claude-code": "custom-cloud" };

  assert.deepEqual(activeDesktopAssignment(map, new Set(["claude-code"])), {
    agentId: "claude-code",
    appearanceId: "custom-cloud",
  });
  assert.equal(shouldConfirmChannelSwitch(map, "claude-code", new Set(["claude-code"])), false);
  assert.equal(shouldConfirmChannelSwitch(map, "codex", new Set(["claude-code"])), true);
  assert.deepEqual(assignedAgentIds(map, "claude-code"), ["claude-code"]);
  assert.equal(shouldConfirmChannelSwitch({}, "claude-code"), false);
});

test("loadEnabledAgents keeps legacy values to a single active channel", () => {
  installStorage({
    [ENABLED_AGENTS_STORAGE_KEY]: JSON.stringify("claude-code"),
  });

  assert.deepEqual([...loadEnabledAgents()], ["claude-code"]);
});

test("loadEnabledAgents preserves multiple enabled Agents for the PC-only focus queue", () => {
  installStorage({
    [ENABLED_AGENTS_STORAGE_KEY]: JSON.stringify(["codex", "claude-code", "codex"]),
  });

  assert.deepEqual([...loadEnabledAgents()], ["codex", "claude-code"]);
  assert.deepEqual(
    activeDesktopAssignment(
      { codex: "builtin-terrier", "claude-code": "custom-cloud" },
      new Set(["codex", "claude-code"]),
      "claude-code",
    ),
    { agentId: "claude-code", appearanceId: "custom-cloud" },
  );
});

test("normalizeDetectedAgents keeps display order across scans and marks unavailable channels", () => {
  const agents = normalizeDetectedAgents([
    { id: "devin", detected: false },
    { id: "claude-code", label: "Claude Code", detected: true, detail: "installed" },
    { id: "codex", label: "Codex", detected: true, detail: "installed" },
  ]);

  assert.deepEqual(agents.map((agent) => agent.id), FIXED_AGENT_OPTIONS.map((agent) => agent.id));
  assert.equal(agents.find((agent) => agent.id === "codex")?.detected, true);
  assert.equal(agents.find((agent) => agent.id === "codex")?.label, "ChatGPT（Codex）");
  assert.equal(agents.find((agent) => agent.id === "claude-code")?.label, "Claude");
  assert.equal(agents.find((agent) => agent.id === "openclaw")?.detected, false);
  assert.equal(agents.find((agent) => agent.id === "mimocode")?.detected, false);
});

test("toSingleAgentSet respects stored order without preferring any specific agent", () => {
  assert.deepEqual([...toSingleAgentSet(["openclaw", "codex"])], ["openclaw"]);
  assert.deepEqual([...toSingleAgentSet(["claude-code", "codex"])], ["claude-code"]);
  assert.deepEqual([...toSingleAgentSet("openclaw")], ["openclaw"]);
  assert.deepEqual([...toSingleAgentSet([])], []);
});

test("pickFirstDetectedAgentId prefers the currently followed agent when it is detected", () => {
  const agents = [
    { id: "claude-code", detected: true },
    { id: "codex", detected: true },
    { id: "openclaw", detected: true },
  ];

  assert.equal(pickFirstDetectedAgentId(agents, "openclaw"), "openclaw");
  assert.equal(pickFirstDetectedAgentId(agents, "codex"), "codex");
});

test("pickFirstDetectedAgentId falls back to first detected when followed agent is missing or undetected", () => {
  const agents = [
    { id: "claude-code", detected: false },
    { id: "codex", detected: true },
    { id: "openclaw", detected: true },
  ];

  assert.equal(pickFirstDetectedAgentId(agents, "openclaw"), "openclaw");
  assert.equal(pickFirstDetectedAgentId(agents, "claude-code"), "codex");
  assert.equal(pickFirstDetectedAgentId(agents), "codex");
  assert.equal(pickFirstDetectedAgentId([]), "");
});

test("Antigravity is available for explicit follow after detection", () => {
  const agents = normalizeDetectedAgents([{ id: "antigravity", detected: true }]);
  assert.equal(pickFirstDetectedAgentId(agents), "antigravity");
  assert.equal(pickFirstDetectedAgentId(agents, "antigravity"), "antigravity");
  assert.equal(pickFirstDetectedAgentId(normalizeDetectedAgents(), "antigravity"), "");
  assert.deepEqual(assignedAgentIds({}, "workbuddy"), ["workbuddy"]);
  assert.equal(activeDesktopAssignment({ antigravity: "fixture" }).agentId, "");
});

test("Linux excludes unavailable desktop agents and keeps native CLI channels", async () => {
  const { agentAvailableOnPlatform } = await import("./agent-appearance-config.js");
  assert.equal(agentAvailableOnPlatform("workbuddy", "Linux x86_64"), false);
  assert.equal(agentAvailableOnPlatform("qianwen-work", "Linux x86_64"), false);
  assert.equal(agentAvailableOnPlatform("qianwen-work", "MacIntel"), true);
  assert.equal(agentAvailableOnPlatform("qianwen-work", "Win32"), true);
  assert.equal(agentAvailableOnPlatform("minimax", "Linux x86_64"), false);
  assert.equal(agentAvailableOnPlatform("minimax", "MacIntel"), true);
  assert.equal(agentAvailableOnPlatform("minimax", "Win32"), true);
  for (const host of ["Win32", "MacIntel", "Linux x86_64"]) {
    assert.equal(agentAvailableOnPlatform("pi", host), true);
  }
  assert.equal(agentAvailableOnPlatform("workbuddy", "MacIntel"), true);
  assert.equal(agentAvailableOnPlatform("workbuddy", "Win32"), true);
  assert.equal(agentAvailableOnPlatform("mimocode", "Linux x86_64"), true);
});

test("Orca is a distinct Chat follow target and preserves the existing queue", () => {
  const list = normalizeDetectedAgents([{ id: "orca", detected: true, ready: true }]);
  assert.equal(pickFirstDetectedAgentId(list), "orca");
  assert.match(list.find(a => a.id === "orca").detail, /Orca Chat/);
  assert.deepEqual([...toMultiAgentSet(["mico", "codex", "orca", "orca"])], ["mico", "codex", "orca"]);
});
