/**
 * [Input] Device voice transcript/progress/delivery state-machine actions.
 * [Output] Behavioral coverage for frozen/current-fallback routes, draft-ready confirmation, monotonic revisions, stale utterances, and one terminal delivery.
 * [Pos] Test node for the dashboard device-voice router.
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync as readPresentationSource } from "node:fs";
import {
  DEVICE_VOICE_ROUTER_INITIAL_STATE,
  createDeviceAudioActivityGate,
  deviceVoiceRouterReducer,
  transcriptMessage,
  voiceFlowMessage,
  voiceFlowTone,
} from "./useDeviceVoiceRouter.js";

test("Failed visible composer delivery keeps the actual cause beside its summary", () => {
  for (const composerMode of ["visible", "focused-input", ""]) {
    const state = deviceVoiceRouterReducer(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
      type: "delivery", ok: false, composerMode,
      message: "WorkBuddy 前台会话未定位，语音草稿未写入",
      composerError: "WorkBuddy 输入框未就绪（节点=12，可读=0，可写=0）",
    });
    assert.match(state.flow.composerError, /节点=12/);
    assert.match(voiceFlowMessage(state.flow), /前台会话未定位.*\n具体原因：.*节点=12/s);
  }
});

test("Voice failure details are not duplicated or displayed after success", () => {
  assert.equal(voiceFlowMessage({ phase: "error", message: "失败：原因", composerError: "原因" }), "失败：原因");
  assert.equal(voiceFlowMessage({ phase: "done", ok: true, message: "已发送", composerError: "旧错误" }), "已发送");
  assert.equal(voiceFlowMessage({ phase: "error", composerError: "原因" }), "具体原因：原因");
  assert.equal(voiceFlowMessage({ phase: "error", message: "发送失败" }), "发送失败");
  assert.equal(voiceFlowMessage(null), "");
  const state = deviceVoiceRouterReducer({
    ...DEVICE_VOICE_ROUTER_INITIAL_STATE,
    flow: { ...DEVICE_VOICE_ROUTER_INITIAL_STATE.flow, composerError: "旧错误" },
  }, { type: "delivery", ok: true, composerMode: "visible" });
  assert.equal(state.flow.composerError, "");
});

test("WorkBuddy describes final-only append without promising streaming editor writes", () => {
  assert.match(transcriptMessage({ agentId: "workbuddy" }, "listening", "visible"), /松开后.*一次追加/);
  assert.match(transcriptMessage({ agentId: "workbuddy" }, "partial", "visible"), /松开后一次写入/);
  assert.match(transcriptMessage({ agentId: "workbuddy" }, "draft_ready", "visible"), /已追加到 WorkBuddy/);
  assert.match(transcriptMessage({ agentId: "devin" }, "listening", "visible"), /一次追加到 Devin 输入框/);
  assert.match(transcriptMessage({ agentId: "devin" }, "partial", "visible"), /一次写入 Devin/);
  assert.match(transcriptMessage({ agentId: "qianwen-work" }, "listening", "visible"), /一次追加到 千问办公 输入框/);
  assert.match(transcriptMessage({ agentId: "qianwen-work" }, "partial", "visible"), /一次写入 千问办公/);
  assert.match(transcriptMessage({ agentId: "qianwen-work" }, "draft_ready", "visible"), /已追加到 千问办公/);
  assert.match(transcriptMessage({ agentId: "qianwen-work" }, "submitted", "visible"), /千问办公/);
  assert.match(transcriptMessage({ agentId: "minimax" }, "listening", "visible"), /一次追加到 MiniMax Code 输入框/);
  assert.match(transcriptMessage({ agentId: "minimax" }, "draft_ready", "visible"), /已追加到 MiniMax Code/);
  assert.match(transcriptMessage({ agentId: "qoder" }, "listening", "visible"), /一次追加到 Qoder 输入框/);
  assert.match(transcriptMessage({ agentId: "qoder" }, "partial", "visible"), /一次写入 Qoder/);
  assert.match(transcriptMessage({ agentId: "qoder" }, "draft_ready", "visible"), /已追加到 Qoder/);
  assert.match(transcriptMessage({ agentId: "codex" }, "partial", "visible"), /实时识别并同步/);
});

test("MiCO appends final text to a visible draft and sends only on confirmation", () => {
  const payload = { agentId: "mico", finalAppend: true };
  assert.match(transcriptMessage(payload, "listening", ""), /松开后.*一次追加到 MiCO.*不自动发送/);
  assert.match(transcriptMessage(payload, "partial", "visible"), /一次写入 MiCO/);
  assert.match(transcriptMessage(payload, "draft_ready", "visible"), /已追加到 MiCO 输入框.*不会自动发送/);
  assert.match(transcriptMessage(payload, "submitting", "visible"), /已收到确认键.*MiCO/);
  assert.match(transcriptMessage(payload, "submitted", "visible"), /已通过 MiCO 可见输入框发送/);
});

test("voice instructions follow the native editor's insertion mode while it is still being prepared", () => {
  for (const agentId of ["doubao-work", "trae", "antigravity"]) {
    const payload = { agentId, finalAppend: true };
    assert.match(transcriptMessage(payload, "listening", "unavailable"), /松开后.*一次追加/);
    assert.match(transcriptMessage(payload, "partial", "visible"), /松开后一次写入/);
  }
  assert.match(transcriptMessage({ agentId: "codex", finalAppend: false }, "partial", "visible"), /实时识别并同步/);
});

function transcript(state, value) {
  return deviceVoiceRouterReducer(state, {
    type: "transcript",
    nowMs: 1000,
    ok: true,
    ...value,
  });
}

test("an interrupted recording and an ASR rejection keep their own cause in either event order", () => {
  for (const [code, error, stage, hint] of [
    ["VOICE_RECORDING_INTERRUPTED", "audio byte count mismatch", "transport", /录音数据不完整/],
    ["VOICE_RECORDING_INTERRUPTED", "audio frame checksum mismatch", "transport", /录音数据不完整/],
    ["VOICE_RECORDING_FAILED", "device microphone recording exceeds 30 seconds", "recording", /超过 30 秒/],
    ["VOICE_RECOGNITION_FAILED", "[ASR] 未检测到有效语音，请重新说一次", "recognition", /未检测到有效语音/],
  ]) {
    const id = { utteranceId: "one", captureId: "turn-a", agentId: "antigravity" };
    const initial = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, { ...id, phase: "listening" });
    const start = transcript(initial, { ...id, phase: "partial", revision: 1,
      composerError: "WorkBuddy 前台会话未定位", text: "partial" });
    const result = { ...id, code, type: "transcript", phase: "error", ok: false, error };
    const terminal = deviceVoiceRouterReducer(start, { ...result,
      message: transcriptMessage(result, "error", "") });
    assert.equal(terminal.flow.failureStage, stage);
    assert.equal(terminal.flow.ok, false);
    assert.match(voiceFlowMessage(terminal.flow), hint);
    assert.doesNotMatch(voiceFlowMessage(terminal.flow), /发送失败|WorkBuddy|mismatch/);
    assert.strictEqual(transcript(terminal, { ...result, code: "", revision: 2 }), terminal);
    const gate = createDeviceAudioActivityGate();
    gate({ ...id, ok: true, phase: "begin" });
    if (stage === "recognition") gate({ ...id, ok: true, phase: "end" });
    const first = stage === "recognition" ? result : { ...result, voiceFailureCode: code, code: "firmware" };
    assert.match(gate(first).message, hint);
    assert.equal(gate({ ...id, ok: true, phase: "end" }), null);
  }
});

test("only a failed submission is labelled as such, with stale Agent results rejected", () => {
  const id = { utteranceId: "shared", captureId: "one", agentId: "workbuddy" };
  const current = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, { ...id, phase: "listening" });
  for (const [code, stage] of [
    ["VISIBLE_COMPOSER_DRAFT_FAILED", "draft"],
    ["VISIBLE_COMPOSER_UNAVAILABLE", "draft"],
    ["VISIBLE_COMPOSER_FAILED", "submission"],
    ["VOICE_SETUP_FAILED", "setup"],
  ]) {
    const result = { ...id, code, ok: false };
    const stream = { ...result, type: "transcript", phase: "error" };
    const delivery = { ...result, type: "delivery" };
    for (const [first, second] of [[stream, delivery], [delivery, stream]]) {
      const terminal = deviceVoiceRouterReducer(current, first);
      assert.equal(terminal.flow.failureStage, stage);
      assert.strictEqual(deviceVoiceRouterReducer(terminal, second), terminal);
      const fresh = transcript(terminal, { ...id, captureId: "two", agentId: "antigravity", phase: "listening" });
      assert.equal(fresh.flow.failureStage, "");
      assert.equal(fresh.flow.agentId, "antigravity");
      assert.strictEqual(deviceVoiceRouterReducer(fresh, second), fresh);
      assert.strictEqual(deviceVoiceRouterReducer(current, { ...second, agentId: "antigravity" }), current);
    }
  }
});

test("unconfirmed Antigravity drafts stay unsent regardless of native event order", () => {
  const id = { utteranceId: "draft-a", agentId: "antigravity" };
  const final = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    ...id, phase: "finalizing", revision: 3, isFinal: true, text: "test draft",
  });
  for (const result of [
    { code: "VISIBLE_COMPOSER_DRAFT_UNCONFIRMED" },
    { composerError: "Antigravity 草稿写入未确认，未重复粘贴。" },
    { composerError: "Antigravity 草稿未变化。" },
  ]) {
    const notice = { ...id, ...result, type: "transcript", phase: "error", revision: 3, ok: false, text: "" };
    const delivery = { ...id, code: "VISIBLE_COMPOSER_DRAFT_FAILED", ...result,
      type: "delivery", ok: false, message: "Antigravity 语音草稿写入失败" };
    for (const [first, second] of [[notice, delivery], [delivery, notice]]) {
      const unknown = deviceVoiceRouterReducer(final, first);
      assert.equal(unknown.flow.phase, "draft_unknown");
      assert.equal(unknown.flow.ok, false);
      assert.equal(unknown.flow.isFinal, true);
      assert.equal(unknown.flow.text, "test draft");
      assert.equal(voiceFlowTone(unknown.flow), "warning");
      assert.match(voiceFlowMessage(unknown.flow), /尚未发送.*查看 Antigravity.*输入框.*避免重复粘贴/);
      assert.doesNotMatch(voiceFlowMessage(unknown.flow), /发送失败|写入失败|已发送/);
      assert.strictEqual(deviceVoiceRouterReducer(unknown, second), unknown);
      assert.strictEqual(deviceVoiceRouterReducer(unknown, { ...id, type: "delivery", ok: true }), unknown);
      assert.strictEqual(transcript(unknown, { ...id, phase: "draft_ready", revision: 4 }), unknown);
      const next = transcript(unknown, { utteranceId: "draft-b", agentId: "workbuddy", phase: "listening" });
      assert.equal(next.flow.agentId, "workbuddy");
      assert.equal(next.flow.text, "");
      assert.strictEqual(deviceVoiceRouterReducer(next, second), next);
    }
  }
});

test("draft uncertainty has its own terminal phase, distinct from a rejected draft or an attempted submit", () => {
  const event = { type: "delivery", utteranceId: "draft-c", agentId: "antigravity",
    ok: true, code: "VISIBLE_COMPOSER_DRAFT_UNCONFIRMED", text: "test draft" };
  const reduce = changes => deviceVoiceRouterReducer(DEVICE_VOICE_ROUTER_INITIAL_STATE, { ...event, ...changes }).flow;
  const unknown = reduce({});
  assert.equal(unknown.phase, "draft_unknown");
  assert.equal(unknown.ok, false);
  assert.equal(unknown.isFinal, true);
  assert.equal(reduce({ ok: false, code: "VISIBLE_COMPOSER_DRAFT_FAILED",
    composerError: "Antigravity 输入框已变化，语音草稿未追加。" }).phase, "error");
  assert.equal(reduce({ ok: false, code: "VISIBLE_COMPOSER_UNCONFIRMED",
    composerError: "Antigravity 草稿未变化。" }).phase, "submit_unknown");
  assert.equal(reduce({ code: "", composerError: "Antigravity 草稿未变化。" }).phase, "done");
});

test("a native expiry or release preserves the unsent draft and closes confirmation in either event order", () => {
  const id = { utteranceId: "turn", captureId: "capture-1", boardDeviceId: "board",
    connectionId: "21", bootId: "boot", agentId: "antigravity", revision: 4, isFinal: true };
  const ready = { ...id, phase: "draft_ready", text: "saved draft", message: "按确认键发送" };
  const showing = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, ready);
  for (const phase of ["draft_expired", "draft_released"]) {
    const end = { ...id, phase, text: "saved draft" };
    const ended = transcript(showing, { ...end, text: "" });
    assert.equal(ended.flow.phase, phase === "draft_expired" ? "draft_expired" : "previous_draft");
    assert.equal(ended.flow.text, "saved draft");
    assert.ok(ended.flow.isFinal);
    assert.notEqual(voiceFlowTone(ended.flow), "success");
    assert.match(voiceFlowMessage(ended.flow), /未发送.*原草稿已保留.*Antigravity/);
    assert.doesNotMatch(ended.flow.message, /按确认键发送/);
    assert.strictEqual(transcript(ended, ready), ended);
    assert.strictEqual(deviceVoiceRouterReducer(ended, { ...id, type: "delivery", ok: true }), ended);
    const rebuilt = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, end);
    assert.equal(rebuilt.flow.phase, ended.flow.phase);
    assert.strictEqual(transcript(rebuilt, ready), rebuilt);
    for (const stale of [{ captureId: "" }, { agentId: "workbuddy" }, { revision: 3 }, { bootId: "old" }]) {
      assert.strictEqual(transcript(showing, { ...end, ...stale }), showing);
    }
    const sending = transcript(showing, { ...id, phase: "submitting" });
    assert.strictEqual(transcript(sending, end), sending);
    const next = transcript(ended, { ...id, captureId: "capture-2", phase: "listening",
      agentId: "workbuddy", isFinal: false, revision: 0 });
    assert.equal(next.flow.phase, "listening");
    assert.equal(next.flow.text, "");
    assert.strictEqual(transcript(next, end), next);
  }
});

test("switching away retires confirmation even when the original Agent is selected again", () => {
  const initial = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "ready-a", agentId: "antigravity", phase: "draft_ready", text: "first", isFinal: true,
  });
  const change = { type: "retire_draft", flow: initial.flow, selectedAgentId: "workbuddy" };
  const retired = deviceVoiceRouterReducer(initial, change);
  assert.equal(retired.flow.phase, "previous_draft");
  assert.equal(retired.flow.text, "first");
  assert.strictEqual(deviceVoiceRouterReducer(retired,
    { ...change, flow: retired.flow, selectedAgentId: "antigravity" }), retired);
  assert.strictEqual(transcript(retired, { utteranceId: "ready-a", phase: "draft_ready" }), retired);
  const next = transcript(retired, { utteranceId: "ready-b", agentId: "antigravity", phase: "listening" });
  const fresh = transcript(next, { utteranceId: "ready-b", phase: "draft_ready", text: "second" });
  assert.strictEqual(deviceVoiceRouterReducer(fresh, change), fresh);
  assert.equal(fresh.flow.phase, "draft_ready");
});

test("device voice route freezes on listening while revisions and phases stay monotonic", () => {
  const listening = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "utterance-a",
    phase: "listening",
    revision: 0,
    agentId: "codex",
    sessionId: "session-a",
  });
  const partial = transcript(listening, {
    utteranceId: "utterance-a",
    phase: "partial",
    revision: 2,
    text: "hello",
    agentId: "claude-code",
    sessionId: "session-b",
  });

  assert.equal(partial.flow.phase, "partial");
  assert.equal(partial.flow.agentId, "codex");
  assert.equal(partial.flow.sessionId, "session-a");
  assert.strictEqual(transcript(partial, {
    utteranceId: "utterance-a",
    phase: "listening",
    revision: 1,
  }), partial);

  const draftReady = transcript(partial, {
    utteranceId: "utterance-a",
    phase: "draft_ready",
    revision: 3,
    isFinal: true,
    text: "final text",
    message: "已追加到输入框",
  });
  assert.equal(draftReady.flow.phase, "draft_ready");

  const delayedPartial = transcript(draftReady, {
    utteranceId: "utterance-a",
    phase: "partial",
    revision: 4,
    text: "stale partial",
    message: "正在识别",
  });
  assert.strictEqual(delayedPartial, draftReady);
  assert.equal(delayedPartial.flow.phase, "draft_ready");
  assert.equal(delayedPartial.flow.text, "final text");
  assert.equal(delayedPartial.flow.isFinal, true);
  assert.equal(delayedPartial.flow.message, "已追加到输入框");

  const submitting = transcript(delayedPartial, {
    utteranceId: "utterance-a",
    phase: "submitting",
    revision: 4,
  });
  assert.equal(submitting.flow.phase, "submitting");
});

test("a new listening utterance retires the old id and rejects delayed old results", () => {
  const first = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "utterance-a",
    phase: "listening",
    agentId: "codex",
    sessionId: "session-a",
  });
  const second = transcript(first, {
    utteranceId: "utterance-b",
    phase: "listening",
    agentId: "codex",
    sessionId: "session-b",
  });
  assert.deepEqual(second.retiredUtteranceIds, ["utterance-a"]);

  const delayed = deviceVoiceRouterReducer(second, {
    type: "delivery",
    utteranceId: "utterance-a",
    ok: true,
    text: "old",
    message: "old result",
  });
  assert.strictEqual(delayed, second);
  assert.equal(delayed.flow.sessionId, "session-b");
});

test("one utterance accepts only one terminal delivery while auto may resolve once", () => {
  const listening = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "utterance-a",
    phase: "listening",
    agentId: "openclaw",
    sessionId: "auto",
  });
  const pending = deviceVoiceRouterReducer(listening, {
    type: "delivery",
    utteranceId: "utterance-a",
    pending: true,
    ok: true,
    sessionId: "session-resolved",
    message: "waiting",
  });
  assert.equal(pending.flow.phase, "waiting_reply");
  assert.equal(pending.flow.sessionId, "session-resolved");

  const done = deviceVoiceRouterReducer(pending, {
    type: "delivery",
    utteranceId: "utterance-a",
    ok: true,
    sessionId: "session-other",
    message: "sent",
    reply: "reply",
  });
  assert.equal(done.flow.phase, "done");
  assert.equal(done.flow.sessionId, "session-resolved");
  assert.equal(done.flow.reply, "reply");

  assert.strictEqual(deviceVoiceRouterReducer(done, {
    type: "delivery",
    utteranceId: "utterance-a",
    ok: false,
    message: "duplicate",
  }), done);
});

test("foreground-current route may resolve to the exact device session after guarded fallback", () => {
  const listening = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "utterance-current",
    phase: "listening",
    agentId: "codex",
    sessionId: "current",
  });
  const fallback = transcript(listening, {
    utteranceId: "utterance-current",
    phase: "partial",
    revision: 1,
    text: "hello",
    agentId: "codex",
    sessionId: "session-from-device",
  });

  assert.equal(fallback.flow.agentId, "codex");
  assert.equal(fallback.flow.sessionId, "session-from-device");
});


test("DeepSeek dictation identifies its actual final-only composer without promising live writes", () => {
  for (const phase of ["listening", "partial", "draft_ready", "submitting", "submitted"]) {
    const message = transcriptMessage({ agentId: "deepseek-harness" }, phase, "visible");
    assert.match(message, /DeepSeek Harness/);
    assert.doesNotMatch(message, /ChatGPT|WorkBuddy|实时同步|实时识别并同步/);
  }
  assert.match(transcriptMessage({ agentId: "deepseek-harness" }, "partial", "visible"), /松开后一次写入/);
});


test("uncertain submit is terminal unknown, never sent or a known rejection", () => {
  const ready = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "presentation-a", phase: "draft_ready", revision: 2,
    text: "synthetic draft", composerMode: "visible", composerError: "",
  });
  const unknown = deviceVoiceRouterReducer(ready, {
    type: "delivery", utteranceId: "presentation-a", ok: false,
    code: "VISIBLE_COMPOSER_UNCONFIRMED", composerMode: "visible",
    message: "synthetic result unknown", composerError: "synthetic readback changed",
  });
  assert.equal(unknown.flow.phase, "submit_unknown");
  assert.equal(unknown.flow.ok, false);
  assert.equal(unknown.flow.text, "synthetic draft");
  assert.equal(unknown.deliveryHandled, true);
  assert.strictEqual(deviceVoiceRouterReducer(unknown, {
    type: "delivery", utteranceId: "presentation-a", ok: true,
    composerMode: "visible", message: "late success without new proof",
  }), unknown);
  assert.strictEqual(transcript(unknown, {
    utteranceId: "presentation-a", phase: "submitted", revision: 3,
  }), unknown);
  const next = transcript(unknown, {
    utteranceId: "presentation-b", phase: "listening", revision: 0,
  });
  assert.equal(next.flow.phase, "listening");
  assert.equal(next.flow.composerError, "");
  assert.match(transcriptMessage({}, "submit_unknown", "visible"), /结果未确认/);
});

test("unknown transcript cannot be changed into success by its later result event", () => {
  const unknown = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "presentation-c", phase: "submit_unknown", revision: 3,
    isFinal: true, ok: false, composerError: "synthetic unknown",
  });
  assert.equal(unknown.flow.phase, "submit_unknown");
  assert.strictEqual(deviceVoiceRouterReducer(unknown, {
    type: "delivery", utteranceId: "presentation-c", ok: true, composerMode: "visible",
  }), unknown);
});

test("explicit healthy empty composer diagnostic clears stale text; absent field preserves it", () => {
  const partial = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "presentation-d", phase: "partial", revision: 1,
    composerError: "synthetic stale diagnostic",
  });
  const absent = transcript(partial, {
    utteranceId: "presentation-d", phase: "draft_ready", revision: 2,
  });
  assert.equal(absent.flow.composerError, "synthetic stale diagnostic");
  const submitted = transcript(absent, {
    utteranceId: "presentation-d", phase: "submitted", revision: 3,
    composerMode: "visible", composerError: "",
  });
  assert.equal(submitted.flow.composerError, "");
  const done = deviceVoiceRouterReducer(submitted, {
    type: "delivery", utteranceId: "presentation-d", ok: true,
    composerMode: "agent-bus", composerError: "",
  });
  assert.equal(done.flow.phase, "done");
  assert.equal(done.flow.composerError, "");
});


test("typed unknown dominates contradictory ok and never becomes known delivery", () => {
  const delivery = deviceVoiceRouterReducer(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    type: "delivery", utteranceId: "presentation-e", ok: true,
    code: "VISIBLE_COMPOSER_UNCONFIRMED", composerMode: "visible",
  });
  assert.equal(delivery.flow.phase, "submit_unknown");
  assert.equal(delivery.flow.ok, false);
  const notice = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {
    utteranceId: "presentation-f", phase: "submit_unknown", ok: true,
  });
  assert.equal(notice.flow.ok, false);
});


test("delivery-domain cleanup never labels a completed capture as failed microphone audio", () => {
  const gate = createDeviceAudioActivityGate();
  const scope = { captureId: "presentation-capture", utteranceId: "presentation-g", sessionId: "presentation-g",
    boardDeviceId: "synthetic-board", connectionId: "synthetic-connection", bootId: "synthetic-boot" };
  assert.ok(gate({ ...scope, phase: "begin", ok: true }));
  assert.ok(gate({ ...scope, phase: "end", ok: true, durationMs: 1000 }));
  assert.equal(gate({ ...scope, phase: "error", ok: false, failureDomain: "delivery", error: "synthetic submit unknown" }), null);
  // Real ASR/audio failures are still admitted as the actual first audio cause.
  const audioFailure = gate({ ...scope, phase: "error", ok: false, error: "synthetic recognition failure" });
  assert.ok(audioFailure);
  assert.equal(audioFailure.ok, false);
});


test("unknown remains amber despite false ok and diagnostics; render uses that exact helper", () => {
  assert.equal(voiceFlowTone({ phase: "submit_unknown", ok: false, composerError: "synthetic readback uncertainty" }), "warning");
  assert.equal(voiceFlowTone({ phase: "error", ok: false }), "error");
  assert.equal(voiceFlowTone({ phase: "done", ok: true, composerError: "old diagnostic" }), "success");
  assert.equal(voiceFlowTone({ phase: "listening" }), "muted");
  const panel = readPresentationSource(new URL("./VoiceAssistantPanel.jsx", import.meta.url), "utf8");
  assert.ok(panel.includes('message-banner--${voiceFlowTone(state.deviceVoiceFlow)}'));
  const css = readPresentationSource(new URL("../styles.css", import.meta.url), "utf8");
  const warning = css.split(".message-banner--warning {")[1].split("}")[0];
  assert.match(warning, /background: var\(--warning-soft\)/);
  assert.match(warning, /color: var\(--warning\)/);
  assert.doesNotMatch(warning, /danger/);
});

test("native classifier accepts generic typed unknown and keeps CODEX compatibility", () => {
  const native = readPresentationSource(new URL("../../src-tauri/src/lib.rs", import.meta.url), "utf8");
  const classifier = native.split("fn classify_visible_composer_submit(")[1].split("fn pc_audio_board_binding")[0];
  assert.ok(classifier.includes('error.starts_with("COMPOSER_SUBMIT_UNCONFIRMED:")'));
  assert.ok(classifier.includes('error.starts_with("CODEX_SUBMIT_UNCONFIRMED:")'));
  assert.ok(classifier.includes('VisibleComposerSubmitOutcome::Unconfirmed(error)'));
});

test("Antigravity native dictation reports one directed paste without claiming a receipt", () => {
  const target = {agentId:"antigravity",finalAppend:true};
  const message = transcriptMessage(target, "draft_ready", "visible");
  assert.match(message,/一次粘贴.*未发送/);
  assert.doesNotMatch(message,/已追加到|已发送/);
  assert.match(transcriptMessage(target, "partial", "visible"),/松开后一次写入/);
});

test("transport completion exposes recognition without accepting a stale capture or losing the partial", () => {
  const scope = {captureId:"capture",utteranceId:"round",agentId:"antigravity"};
  const start = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, {...scope, phase:"listening"});
  const partial = transcript(start, {...scope, phase:"partial",text:"原文",revision:3});
  const pending = transcript(partial, {...scope, phase:"recognizing"});
  assert.equal(pending.flow.phase,"recognizing");
  assert.equal(pending.flow.text,"原文");
  assert.equal(pending.flow.isFinal,false);
  assert.strictEqual(transcript(partial,{...scope,phase:"recognizing",captureId:"other"}),partial);
  const done = transcript(pending,{...scope,phase:"draft_ready",revision:4,isFinal:true});
  assert.strictEqual(transcript(done,{...scope,phase:"recognizing"}),done);
});

test("a delayed recognizer cannot restore recording instructions after release", () => {
  const id = {utteranceId:"round", captureId:"release", agentId:"antigravity"};
  const start = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE,{...id,phase:"listening"});
  const closed = transcript(start,{...id,phase:"recognizing",message:"录音已结束"});
  const late = transcript(closed,{...id,phase:"listening",message:"正在聆听",revision:0});
  assert.strictEqual(late,closed);
  const partial = transcript(late,{...id,phase:"partial",text:"最新片段",message:"请松开",revision:1});
  assert.equal(partial.flow.message,"录音已结束");
  assert.equal(partial.flow.text,"最新片段");
  const ready = transcript(partial,{...id,phase:"draft_ready",isFinal:true,revision:2,pasteOnly:true});
  const expired = transcript(ready,{...id,phase:"draft_expired",isFinal:true,revision:2});
  assert.match(voiceFlowMessage(expired.flow), /已尝试粘贴/);
  assert.doesNotMatch(voiceFlowMessage(expired.flow), /已保留/);
});

test("manual review is terminal even if an obsolete ready notification arrives", () => {
  const id = {utteranceId:"round", captureId:"manual", agentId:"antigravity"};
  const start = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE,{...id,phase:"listening"});
  const posted = transcript(start,{...id,phase:"draft_posted",text:"草稿",revision:2,isFinal:true});
  assert.strictEqual(transcript(posted,{...id,phase:"draft_ready",revision:3}),posted);
  assert.match(voiceFlowMessage(posted.flow),/已尝试粘贴/);
});

test("manual DeepSeek confirmations have independent results and stale replies cannot replace them", () => {
  const receipt = (order, pending, ok, connectionId = "usb-a") => ({
    type: "manual_confirmation", agentId: "deepseek-harness", pending, ok,
    manualConfirmation: { boardDeviceId: "board", connectionId, bootId: "boot", seq: order, order },
    message: ok ? "提交成功" : "保持前台",
  });
  for (const first of [true, false]) {
    let state = DEVICE_VOICE_ROUTER_INITIAL_STATE;
    for (const order of [1, 2]) {
      const ok = order === 1 ? first : !first;
      state = deviceVoiceRouterReducer(state, receipt(order, true));
      assert.equal(state.flow.phase, "submitting");
      assert.equal(deviceVoiceRouterReducer(state, receipt(order, false, !ok, "usb-other")), state);
      state = deviceVoiceRouterReducer(state, receipt(order, false, ok));
      assert.equal(state.flow.phase, ok ? "done" : "error");
      assert.equal(state.flow.message, ok ? "提交成功" : "保持前台");
      assert.equal(deviceVoiceRouterReducer(state, receipt(order, false, !ok)), state);
      assert.equal(deviceVoiceRouterReducer(state, receipt(order, true)), state);
    }
    state = deviceVoiceRouterReducer(state, receipt(3, true));
    state = deviceVoiceRouterReducer(state, receipt(4, true));
    assert.equal(deviceVoiceRouterReducer(state, receipt(3, false, true)), state);
    state = deviceVoiceRouterReducer(state, {
      type: "capture", phase: "listening", captureId: "live", utteranceId: "mic",
    });
    assert.equal(state.flow.phase, "listening");
    assert.equal(deviceVoiceRouterReducer(state, receipt(4, false, true)), state);
    assert.equal(deviceVoiceRouterReducer(state, receipt(5, true)), state);
  }
});

test("a scoped new setup failure can precede listening without reviving a previous draft", () => {
  const previous = { utteranceId: "first", captureId: "one", boardDeviceId: "board",
    bootId: "0123456789abcdef", captureOrder: 1, agentId: "codex" };
  const next = { ...previous, utteranceId: "second", captureId: "two", captureOrder: 2,
    phase: "error", ok: false, code: "VOICE_SETUP_FAILED", message: "录音未就绪，本次未发送。" };
  const active = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, { ...previous, phase: "listening" });
  assert.strictEqual(transcript(active, next), active);
  for (const phase of ["draft_ready", "draft_expired", "done"]) {
    const old = transcript(active, { ...previous, phase, text: "原稿" });
    for (const patch of [{ captureOrder: 0 }, { captureOrder: 1 }, { boardDeviceId: "foreign" },
      { bootId: "new-boot" }, { connectionId: "37" }, { staleCapture: true }, { terminalAlreadyReported: true }]) {
      assert.strictEqual(transcript(old, { ...next, ...patch }), old);
    }
    const failed = transcript(old, next);
    assert.equal(failed.flow.phase, "error");
    assert.equal(failed.flow.captureOrder, 2);
    assert.equal(failed.flow.failureStage, "setup");
    assert.equal(failed.flow.message, next.message);
    assert.equal(failed.flow.text, "");
    assert.strictEqual(transcript(failed, next), failed);
    assert.strictEqual(transcript(failed, { ...previous, phase: "listening" }), failed);
    const fresh = transcript(failed, { ...previous, captureId: "third", utteranceId: "third", captureOrder: 3, phase: "listening" });
    assert.equal(fresh.flow.phase, "listening");
    assert.strictEqual(transcript(fresh, next), fresh);
  }
  const gate = createDeviceAudioActivityGate();
  gate({ ...previous, phase: "listening", ok: true });
  gate({ ...previous, phase: "draft_ready", ok: true });
  assert.equal(gate({ ...next, error: next.message }).ok, false);
  assert.equal(gate(next), null);
});

test("Orca Chat keeps a successful draft terminal even when Confirm arrives late", () => {
  const id = { utteranceId: "orca", captureId: "chat", agentId: "orca" };
  const started = transcript(DEVICE_VOICE_ROUTER_INITIAL_STATE, { ...id, phase: "listening" });
  const inserted = transcript(started, { ...id, phase: "draft_inserted", revision: 2, isFinal: true, text: "草稿" });
  assert.equal(voiceFlowTone(inserted.flow), "success");
  assert.match(voiceFlowMessage(inserted.flow), /Orca Chat.*未发送/);
  assert.strictEqual(transcript(inserted, { ...id, phase: "draft_ready", revision: 3 }), inserted);
  assert.doesNotMatch(voiceFlowMessage({ ...id, phase: "draft_posted" }), /Antigravity/);
});
