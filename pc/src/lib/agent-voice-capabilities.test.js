import test from "node:test";
import assert from "node:assert/strict";
import { deviceVoicePlatformWarning, deviceVoiceTransportReady, voiceAgentLabel } from "./agent-voice-capabilities.js";

test("voice controls and transcripts use the selected Agent's display name", () => {
  assert.equal(voiceAgentLabel("codex"), "ChatGPT（Codex）");
  assert.equal(voiceAgentLabel("claude-code"), "Claude");
  assert.equal(voiceAgentLabel("mimocode", "macos"), "MiMoCode");
  assert.equal(voiceAgentLabel("mimocode", "windows"), "MiMo Desktop");
  assert.equal(voiceAgentLabel("mimocode", "Win32"), "MiMo Desktop");
  assert.equal(voiceAgentLabel("minimax"), "MiniMax Code");
  assert.equal(deviceVoiceTransportReady("minimax", "macos", true), true);
  assert.equal(deviceVoiceTransportReady("minimax", "windows", true), true);
  assert.equal(deviceVoiceTransportReady("minimax", "macos", false), false);
  assert.equal(deviceVoiceTransportReady("minimax", "linux", true), false);
  assert.equal(voiceAgentLabel(""), "当前工具");
  assert.equal(voiceAgentLabel("another-agent"), "another-agent");
});

test("state-only Hermes remains available for follow without a dictation route", () => {
  for (const platform of ["macos", "windows", "linux"]) {
    assert.match(deviceVoicePlatformWarning("hermes", platform), /Hermes.*状态.*暂不支持按键语音/);
    assert.equal(deviceVoiceTransportReady("hermes", platform, true), false);
  }
});

test("native Mac Codex draft path does not require the CLI transport", () => {
  assert.equal(deviceVoiceTransportReady("codex", "macos", false), true);
  assert.equal(deviceVoiceTransportReady("codex", "windows", false), false);
  assert.equal(deviceVoiceTransportReady("openclaw", "macos", false), false);
  assert.equal(deviceVoiceTransportReady("openclaw", "macos", true), true);
});

test("Devin uses the Windows visible composer and is unsupported on macOS", () => {
  assert.equal(deviceVoiceTransportReady("devin", "windows", false), true);
  assert.equal(deviceVoiceTransportReady("devin", "macos", true), false);
  assert.match(deviceVoicePlatformWarning("devin", "macos"), /macOS 暂不支持/);
  assert.match(deviceVoicePlatformWarning("devin", "other"), /仅支持 Windows/);
  assert.equal(deviceVoicePlatformWarning("devin", "windows"), "");
});

test("Windows MiMo Desktop accepts a new task without a CLI adapter and Linux stays blocked", () => {
  for (const cliReady of [true, false, undefined]) {
    assert.equal(deviceVoiceTransportReady("mimocode", "windows", cliReady), true);
    for (const platform of ["linux", "other"]) {
      assert.match(deviceVoicePlatformWarning("mimocode", platform), /Windows 和 macOS.*当前系统仅支持状态跟随/);
      assert.equal(deviceVoiceTransportReady("mimocode", platform, cliReady), false);
    }
  }
  assert.equal(deviceVoicePlatformWarning("mimocode", "windows"), "");
  assert.equal(deviceVoicePlatformWarning("mimocode", "macos"), "");
  assert.equal(deviceVoiceTransportReady("mimocode", "macos", true), true);
  for (const id of ["codex", "claude-code", "openclaw", "workbuddy", "doubao-work", "qianwen-work"]) {
    assert.equal(deviceVoicePlatformWarning(id, "windows"), "");
    assert.equal(deviceVoicePlatformWarning(id, "macos"), "");
  }
  assert.equal(deviceVoiceTransportReady("qianwen-work", "macos", true), true);
  assert.equal(deviceVoiceTransportReady("qianwen-work", "windows", true), true);
  assert.equal(deviceVoiceTransportReady("qianwen-work", "macos", false), false);
});

test("Antigravity uses the detected macOS desktop Agent for push-to-talk", () => {
  assert.equal(deviceVoicePlatformWarning("antigravity", "macos"), "");
  assert.equal(deviceVoiceTransportReady("antigravity", "macos", true), true);
  assert.equal(deviceVoiceTransportReady("antigravity", "macos", false), false);
  for (const platform of ["windows", "other"]) {
    assert.equal(deviceVoiceTransportReady("antigravity", platform, true), false);
    assert.match(deviceVoicePlatformWarning("antigravity", platform), /目前支持 macOS/);
  }
});

test("Qoder supports push-to-talk on macOS and Windows when its desktop adapter is ready", () => {
  for (const platform of ["macos", "windows"]) {
    assert.equal(deviceVoicePlatformWarning("qoder", platform), "");
    assert.equal(deviceVoiceTransportReady("qoder", platform, true), true);
    assert.equal(deviceVoiceTransportReady("qoder", platform, false), false);
  }
});

test("MiCO uses only the Windows visible composer, independently of the task monitor", () => {
  assert.equal(voiceAgentLabel("mico", "windows"), "MiCO");
  assert.equal(deviceVoicePlatformWarning("mico", "windows"), "");
  for (const ready of [false, true, undefined]) {
    assert.equal(deviceVoiceTransportReady("mico", "windows", ready), true);
    for (const host of ["macos", "linux", "other", undefined]) {
      assert.match(deviceVoicePlatformWarning("mico", host), /MiCO.*仅支持 Windows/);
      assert.equal(deviceVoiceTransportReady("mico", host, ready), false);
    }
  }
});

test("Pi only follows status even when another input target is ready", () => {
  assert.equal(voiceAgentLabel("pi"), "Pi");
  for (const host of ["windows", "macos", "linux"]) {
    assert.match(deviceVoicePlatformWarning("pi", host), /Pi.*状态.*暂不支持按键语音/);
    assert.equal(deviceVoiceTransportReady("pi", host, true), false);
  }
});

test("Orca Chat accepts native drafts on Mac and Windows without a CLI connection", () => {
  assert.equal(voiceAgentLabel("orca"), "Orca");
  for (const host of ["macos", "windows"]) {
    assert.equal(deviceVoiceTransportReady("orca", host, false), true);
    assert.equal(deviceVoicePlatformWarning("orca", host), "");
  }
  assert.equal(deviceVoiceTransportReady("orca", "linux", true), false);
});
