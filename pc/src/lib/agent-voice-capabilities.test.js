import test from "node:test";
import assert from "node:assert/strict";
import { deviceVoicePlatformWarning, deviceVoiceTransportReady, voiceAgentLabel } from "./agent-voice-capabilities.js";

test("voice controls and transcripts use the selected Agent's display name", () => {
  assert.equal(voiceAgentLabel("codex"), "ChatGPT（Codex）");
  assert.equal(voiceAgentLabel("claude-code"), "Claude");
  assert.equal(voiceAgentLabel("mimocode"), "MiMoCode");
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

test("MiMoCode platform limitations are surfaced before starting voice recognition", () => {
  assert.match(deviceVoicePlatformWarning("mimocode", "windows"), /目前仅支持 macOS/);
  assert.match(deviceVoicePlatformWarning("mimocode", "other"), /目前仅支持 macOS/);
  assert.equal(deviceVoicePlatformWarning("mimocode", "macos"), "");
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

test("MiCO never offers input even when another CLI is ready", () => {
  for (const host of ["windows", "macos", "linux"]) {
    assert.match(deviceVoicePlatformWarning("mico", host), /MiCO/);
    assert.equal(deviceVoiceTransportReady("mico", host, true), false);
  }
});

test("Pi stays state-only until a dictation route exists", () => {
  assert.equal(voiceAgentLabel("pi"), "Pi");
  for (const host of ["windows", "macos", "linux"]) {
    assert.match(deviceVoicePlatformWarning("pi", host), /Pi.*状态.*暂不支持按键语音/);
    assert.equal(deviceVoiceTransportReady("pi", host, true), false);
  }
});
