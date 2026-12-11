import test from "node:test";
import assert from "node:assert/strict";
import { deviceVoicePlatformWarning, deviceVoiceTransportReady } from "./agent-voice-capabilities.js";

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
