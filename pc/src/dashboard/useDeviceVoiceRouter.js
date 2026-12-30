/**
 * [Input] Tauri audio, transcript, and Agent-delivery events for USB and Wi-Fi PTT utterances.
 * [Output] One monotonic, utterance-scoped draft-then-confirm voice flow with current-to-exact guarded route resolution plus audio relay activity callbacks.
 * [Pos] Dashboard device-voice routing state machine and event-listener boundary.
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md` and `pc/src/.folder.md`.
 */

import { voiceAgentLabel } from "../lib/agent-voice-capabilities.js";
import { speechModelMessage } from "../lib/realtime-feedback.js";
import { useEffect, useReducer, useRef } from "react";
import { createDeviceSubscriptions } from "./device-subscriptions.js";

const MAX_RETIRED_UTTERANCES = 8;
const TERMINAL_PHASES = new Set(["done", "error", "draft_unknown", "draft_inserted", "draft_posted", "draft_expired", "previous_draft", "submit_unknown", "cancelled"]);
const PHASE_RANK = Object.freeze({
  idle: 0,
  listening: 1,
  partial: 2,
  recognizing: 3,
  finalizing: 3,
  draft_ready: 4,
  injecting: 4,
  submitting: 4,
  waiting_reply: 5,
  submitted: 6,
  done: 7,
  error: 7,
  draft_unknown: 7,
  draft_posted: 7,
  draft_inserted: 7,
  draft_expired: 7,
  previous_draft: 7,
  submit_unknown: 7,
  cancelled: 7,
});

export const DEVICE_VOICE_FLOW_INITIAL_STATE = Object.freeze({
  phase: "idle",
  failureStage: "",
  utteranceId: "",
  captureId: "",
  captureOrder: 0,
  boardDeviceId: "",
  connectionId: "",
  bootId: "",
  revision: 0,
  text: "",
  message: "",
  reply: "",
  ok: null,
  agentId: "",
  sessionId: "",
  isFinal: false,
  composerMode: "",
  composerError: "",
  updatedAt: 0,
});

export const DEVICE_VOICE_ROUTER_INITIAL_STATE = Object.freeze({
  flow: DEVICE_VOICE_FLOW_INITIAL_STATE,
  activeUtteranceId: "",
  retiredUtteranceIds: Object.freeze([]),
  retiredCaptureIds: Object.freeze([]),
  deliveryHandled: false,
});

function normalizeText(value) {
  return typeof value === "string" ? value.trim() : "";
}

function captureMeta(payload, relay = false) {
  const captureId = typeof payload.captureId === "number" && Number.isSafeInteger(payload.captureId)
    ? String(payload.captureId) : normalizeText(payload.captureId);
  return {
    captureId,
    captureOrder: captureOrder(payload),
    utteranceId: normalizeText(payload.utteranceId || payload.voiceUtteranceId || (relay ? payload.sessionId : "")),
    boardDeviceId: normalizeText(payload.boardDeviceId),
    connectionId: normalizeText(payload.connectionId),
    bootId: normalizeText(payload.bootId),
  };
}

function captureOrder(event) {
  return Number.isSafeInteger(event.captureOrder) && event.captureOrder > 0 ? event.captureOrder : 0;
}

function captureForFlow(flow, action) {
  const scope = Object.fromEntries(["captureId", "boardDeviceId", "connectionId", "bootId"]
    .map(key => [key, normalizeText(action[key]) || flow[key] || ""]));
  return { ...scope, captureOrder: captureOrder(action) || captureOrder(flow) };
}

// Both native events can be the first terminal result. Older builds only
// supplied an Antigravity diagnostic alongside a generic draft failure.
function draftWriteUnconfirmed(action) {
  if (action.code === "VISIBLE_COMPOSER_DRAFT_UNCONFIRMED") return true;
  if (action.ok === true) return false;
  if (action.code && action.code !== "VISIBLE_COMPOSER_DRAFT_FAILED") return false;
  return [action.composerError, action.message].some(value =>
    /^Antigravity\s*草稿(?:写入未确认|未变化)/i.test(normalizeText(value)));
}

function failureStage(event, previousPhase) {
  const code = event.voiceFailureCode || event.code;
  if (code === "VOICE_RECORDING_INTERRUPTED") return "transport";
  if (code === "VOICE_RECORDING_FAILED") return "recording";
  if (code === "VOICE_RECOGNITION_FAILED") return "recognition";
  if (code === "VOICE_SETUP_FAILED") return "setup";
  if (["VISIBLE_COMPOSER_DRAFT_FAILED", "VISIBLE_COMPOSER_UNAVAILABLE", "VOICE_DRAFT_EMPTY",
    "VOICE_FINALIZE_UNAVAILABLE", "FOCUSED_TEXT_INPUT_FAILED", "FOCUSED_TEXT_INPUT_UNAVAILABLE"].includes(code)) return "draft";
  if (["VISIBLE_COMPOSER_FAILED", "FOCUSED_TEXT_SUBMIT_FAILED"].includes(code)
    || ["injecting", "submitting", "waiting_reply"].includes(previousPhase)) return "submission";
  // Older relays have no typed failure code. A generic error alone does not
  // establish that an Agent received a submission attempt.
  const error = normalizeText(event.error || event.message);
  if (/^\[ASR\]|^语音识别/.test(error)) return "recognition";
  if (/^(?:audio (?:byte count|sequence|frame checksum|chunk total|stream)|missing audio sequence|USB audio transport|设备音频分片|本段录音缺少有效开始帧)/i.test(error)) return "transport";
  return "";
}

function inputFailureMessage(payload) {
  const stage = failureStage(payload);
  const error = normalizeText(payload.error);
  if (stage === "recording") {
    if (/exceeds 30 seconds/.test(error)) return "录音超过 30 秒。请缩短内容后重新录音。";
    return "未收到完整录音。请检查设备麦克风后重新录音。";
  }
  if (stage === "setup" && !/[\u4e00-\u9fff]/.test(error)) return "无法开始录音。请检查设备连接和按键设置。";
  if (stage === "transport") {
    if (/checksum|byte count|audio sequence|chunk total|byte total|分片|校验/.test(error)) {
      return "录音数据不完整，本次未发送。请检查设备连接后重新录音。";
    }
    return "本次未发送。请检查设备连接后重新录音。";
  }
  if (stage === "recognition") {
    if (/未检测到有效语音/.test(error)) return "未检测到有效语音，请重新按住说话。";
    return speechModelMessage(error, "asr") || "未能识别录音，请重新按住说话。";
  }
  return speechModelMessage(error);
}

// Business outcome, not diagnostic presence, determines presentation severity.
export function voiceFlowTone(flow) {
  if (["draft_unknown", "draft_posted", "draft_expired", "submit_unknown"].includes(flow?.phase)) return "warning";
  if (flow?.phase === "done" || flow?.phase === "draft_inserted") return "success";
  if (flow?.phase === "error") return "error";
  return "muted";
}

function retainedDraftMessage(flow) {
  if (flow.pasteOnly) return "本次未发送。已尝试粘贴，请查看 Antigravity 输入框。";
  return flow.composerMode === "agent-bus"
    ? "本次未发送。请查看保留的识别文本。"
    : `本次未发送。原草稿已保留在 ${voiceAgentLabel(flow.agentId)} 的输入框中。`;
}

export function voiceFlowMessage(flow) {
  if (flow?.phase === "draft_expired" || flow?.phase === "previous_draft") {
    return retainedDraftMessage(flow);
  }
  if (flow?.phase === "draft_inserted") return "语音已追加到 Orca Chat 草稿，未发送。";
  if (flow?.phase === "draft_posted") {
    if (flow.agentId === "orca") return "已尝试写入，请在 Orca Chat 中查看草稿。本次未发送。";
    return "已尝试粘贴，请在 Antigravity 中查看草稿。本次未发送，按键确认不可用。";
  }
  if (flow?.phase === "draft_unknown") {
    return `尚未发送。请先查看 ${voiceAgentLabel(flow.agentId)} 的输入框，避免重复粘贴。`;
  }
  const message = normalizeText(flow?.message);
  const error = normalizeText(flow?.composerError);
  if (["recording", "transport", "recognition", "setup"].includes(flow?.failureStage)) return message;
  const failed = flow?.phase === "error" || flow?.ok === false;
  if (!failed || !error || message.includes(error)) return message;
  return [message, `具体原因：${error}`].filter(Boolean).join("\n");
}

function phaseRank(phase) {
  return PHASE_RANK[phase] ?? PHASE_RANK.idle;
}

function monotonicPhase(currentPhase, incomingPhase) {
  const current = normalizeText(currentPhase).toLowerCase() || "idle";
  const incoming = normalizeText(incomingPhase).toLowerCase() || current;
  if (TERMINAL_PHASES.has(current) && !TERMINAL_PHASES.has(incoming)) return current;
  return phaseRank(incoming) < phaseRank(current) ? current : incoming;
}

function nextRouteValue(currentValue, incomingValue, allowAutoResolution = false) {
  const current = normalizeText(currentValue);
  const incoming = normalizeText(incomingValue);
  if (!current) return incoming;
  if (
    allowAutoResolution
    && ["auto", "current"].includes(current)
    && incoming
    && !["auto", "current"].includes(incoming)
  ) {
    return incoming;
  }
  return current;
}

function routeForFlow(flow, action) {
  return {
    agentId: nextRouteValue(flow.agentId, action.agentId),
    sessionId: nextRouteValue(flow.sessionId, action.sessionId, true),
  };
}

function startUtterance(state, utteranceId) {
  const retiredUtteranceIds = state.activeUtteranceId
    ? [
      state.activeUtteranceId,
      ...state.retiredUtteranceIds.filter((id) => id !== state.activeUtteranceId),
    ].slice(0, MAX_RETIRED_UTTERANCES)
    : state.retiredUtteranceIds;
  return {
    ...state,
    flow: DEVICE_VOICE_FLOW_INITIAL_STATE,
    activeUtteranceId: utteranceId,
    pendingConfirmation: null,
    retiredUtteranceIds,
    retiredCaptureIds: state.flow.captureId
      ? [state.flow.captureId, ...(state.retiredCaptureIds || []).filter(id => id !== state.flow.captureId)]
        .slice(0, MAX_RETIRED_UTTERANCES)
      : state.retiredCaptureIds || [],
    deliveryHandled: false,
  };
}

function selectUtteranceState(state, action) {
  const utteranceId = normalizeText(action.utteranceId);
  const captureId = normalizeText(action.captureId);
  const phase = normalizeText(action.phase).toLowerCase();
  if (action.staleCapture || action.terminalAlreadyReported) {
    return { state, utteranceId, accepted: false };
  }
  if (captureId && (state.retiredCaptureIds || []).includes(captureId)) {
    return { state, utteranceId, accepted: false };
  }
  const order = captureOrder(action);
  const previous = captureOrder(state.flow);
  if (order && previous && (order < previous || (order === previous && captureId !== state.flow.captureId))) {
    return { state, utteranceId, accepted: false };
  }
  if (captureId && state.flow.captureId && captureId !== state.flow.captureId) {
    // Wi-Fi can fail before its first listening event. A new native order
    // may replace a completed flow, never a live write or a submission.
    const sameScope = action.boardDeviceId && action.bootId
      && action.boardDeviceId === state.flow.boardDeviceId && action.bootId === state.flow.bootId
      && (action.connectionId || "") === (state.flow.connectionId || "");
    const legacySetup = !previous && !order && action.code === "VOICE_SETUP_FAILED"
      && !action.connectionId && utteranceId === captureId;
    if (action.type === "transcript" && phase === "error" && action.ok === false
      && utteranceId && !state.retiredUtteranceIds.includes(utteranceId) && sameScope
      && (TERMINAL_PHASES.has(state.flow.phase) || state.flow.phase === "draft_ready")
      && (order > previous || legacySetup)) {
      return { state: startUtterance(state, utteranceId), utteranceId, accepted: true };
    }
    // Other terminal events and deliveries cannot open a new capture.
    if (phase !== "listening" || action.terminalAlreadyReported) return { state, utteranceId, accepted: false };
    return { state: startUtterance(state, utteranceId), utteranceId, accepted: true };
  }
  for (const key of ["boardDeviceId", "connectionId", "bootId"]) {
    if (state.flow[key] && action[key] && state.flow[key] !== action[key]) {
      // A reused firmware utterance ID is not evidence of the same capture.
      if (!captureId || captureId === state.flow.captureId) return { state, utteranceId, accepted: false };
    }
  }
  if (state.flow.captureId && (!utteranceId || (!captureId && state.retiredUtteranceIds.includes(utteranceId)))) {
    return { state, utteranceId, accepted: false };
  }
  if (captureId && captureId === state.flow.captureId && utteranceId && state.activeUtteranceId
    && utteranceId !== state.activeUtteranceId) return { state, utteranceId, accepted: false };
  if (captureId && phase === "listening" && utteranceId && utteranceId !== state.activeUtteranceId) {
    return { state: startUtterance(state, utteranceId), utteranceId, accepted: true };
  }
  if (state.flow.agentId && action.agentId && state.flow.agentId !== action.agentId
    && (action.type === "delivery" || TERMINAL_PHASES.has(phase) || phase === "draft_ready" || phase === "draft_released")) {
    return { state, utteranceId, accepted: false };
  }
  if (!utteranceId || utteranceId === state.activeUtteranceId) {
    return { state, utteranceId: utteranceId || state.activeUtteranceId, accepted: true };
  }
  if (state.retiredUtteranceIds.includes(utteranceId)) {
    return { state, utteranceId, accepted: false };
  }
  const incomingPhase = normalizeText(action.phase).toLowerCase();
  if (state.activeUtteranceId && incomingPhase !== "listening") {
    return { state, utteranceId, accepted: false };
  }
  return { state: startUtterance(state, utteranceId), utteranceId, accepted: true };
}

export function deviceVoiceRouterReducer(state, action) {
  switch (action.type) {
    case "retire_draft": {
      // The native owner releases a completed draft on a follow switch.
      // Returning to that Agent cannot re-arm the previous confirmation.
      const { flow } = state;
      if (action.flow !== flow || flow.phase !== "draft_ready" || !flow.agentId
        || !action.selectedAgentId || flow.agentId === action.selectedAgentId) return state;
      return { ...state, flow: { ...flow, phase: "previous_draft", message: retainedDraftMessage(flow) } };
    }
    case "capture": {
      const selected = selectUtteranceState(state, action);
      if (!selected.accepted || TERMINAL_PHASES.has(selected.state.flow.phase)) return state;
      return { ...selected.state, activeUtteranceId: selected.utteranceId,
        flow: { ...selected.state.flow, ...captureForFlow(selected.state.flow, action),
          utteranceId: selected.utteranceId,
          phase: selected.state.flow.phase === "idle" ? "listening" : selected.state.flow.phase } };
    }
    case "transcript": {
      const selected = selectUtteranceState(state, action);
      if (!selected.accepted) return state;
      const baseState = selected.state;
      const flow = baseState.flow;
      if (TERMINAL_PHASES.has(flow.phase)) return state;
      // Native expiry/release can race a switch or a renderer restart. Never
      // apply a partial identity or replace a confirmation already in flight.
      const retiredDraft = action.phase === "draft_expired" || action.phase === "draft_released";
      if (retiredDraft && (!action.utteranceId || !action.captureId || !action.agentId
        || ["injecting", "submitting", "submitted", "waiting_reply"].includes(flow.phase))) return state;
      const phase = action.phase === "draft_released" ? "previous_draft"
        : action.phase === "error" && draftWriteUnconfirmed(action) ? "draft_unknown" : action.phase || "listening";
      const earlier = phaseRank(phase) < phaseRank(flow.phase);
      if (earlier && (flow.isFinal || phase === "listening")) return state;
      const revision = Number(action.revision ?? flow.revision ?? 0);
      if (revision < Number(flow.revision || 0)) return state;
      const route = routeForFlow(flow, action);
      return {
        ...baseState,
        activeUtteranceId: selected.utteranceId,
        flow: {
          ...flow,
          ...captureForFlow(flow, action),
          phase: monotonicPhase(flow.phase, phase),
          failureStage: phase === "error" ? failureStage(action, flow.phase) : "",
          utteranceId: selected.utteranceId,
          revision,
          text: retiredDraft || phase === "draft_unknown" ? action.text || flow.text : action.text ?? flow.text,
          pasteOnly: action.pasteOnly ?? flow.pasteOnly,
          message: retiredDraft ? retainedDraftMessage({ ...route, pasteOnly: action.pasteOnly ?? flow.pasteOnly,
            composerMode: action.composerMode || flow.composerMode })
            : earlier ? flow.message : action.message || flow.message || "",
          reply: "",
          ok: phase === "submit_unknown" || phase === "draft_unknown" ? false : action.ok,
          agentId: route.agentId,
          sessionId: route.sessionId,
          isFinal: flow.isFinal || action.isFinal === true || phase === "draft_unknown" || retiredDraft,
          composerMode: action.composerMode || flow.composerMode || "",
          composerError: typeof action.composerError === "string" ? action.composerError : flow.composerError || "",
          updatedAt: Number(action.nowMs || Date.now()),
        },
      };
    }
    case "progress": {
      const selected = selectUtteranceState(state, action);
      if (!selected.accepted) return state;
      const baseState = selected.state;
      if (TERMINAL_PHASES.has(baseState.flow.phase)) return state;
      const route = routeForFlow(baseState.flow, action);
      return {
        ...baseState,
        activeUtteranceId: selected.utteranceId,
        flow: {
          ...baseState.flow,
          ...captureForFlow(baseState.flow, action),
          phase: monotonicPhase(baseState.flow.phase, action.phase || "injecting"),
          utteranceId: selected.utteranceId,
          text: action.text || baseState.flow.text || "",
          message: action.message || "设备语音识别完成，正在发送到当前会话...",
          reply: "",
          ok: null,
          agentId: route.agentId,
          sessionId: route.sessionId,
          updatedAt: Number(action.nowMs || Date.now()),
        },
      };
    }
    case "manual_confirmation": {
      const { boardDeviceId, connectionId, bootId, seq, order } = action.manualConfirmation || {};
      if (action.agentId !== "deepseek-harness" || action.captureId || action.utteranceId
        || !boardDeviceId || !connectionId || !Number.isSafeInteger(seq) || seq < 0
        || !Number.isSafeInteger(order) || order <= 0) return state;
      const key = JSON.stringify([boardDeviceId, connectionId, bootId, seq]);
      if (action.pending) {
        if (order <= (state.confirmationOrder || 0) || key === state.lastConfirmation
          || (!state.pendingConfirmation && state.flow.phase !== "idle" && !TERMINAL_PHASES.has(state.flow.phase))) return state;
        return { ...startUtterance(state, ""), confirmationOrder: order, lastConfirmation: key,
          pendingConfirmation: key,
          flow: { ...DEVICE_VOICE_FLOW_INITIAL_STATE, agentId: action.agentId,
            phase: "submitting", message: "正在确认 DeepSeek 当前输入框…", updatedAt: Date.now() } };
      }
      if (order !== state.confirmationOrder || key !== state.pendingConfirmation) return state;
      return { ...state, pendingConfirmation: null, deliveryHandled: true,
        flow: { ...state.flow, phase: action.ok ? "done" : "error",
          message: action.message, ok: action.ok, updatedAt: Date.now() } };
    }
    case "delivery": {
      const selected = selectUtteranceState(state, action);
      if (!selected.accepted) return state;
      const baseState = selected.state;
      if (TERMINAL_PHASES.has(baseState.flow.phase)) return state;
      const terminal = action.pending !== true && action.transient !== true;
      if (terminal && baseState.deliveryHandled) return state;
      let phase = action.ok ? "done" : "error";
      if (action.pending) phase = "waiting_reply";
      else if (action.transient) phase = "injecting";
      else if (action.code === "VISIBLE_COMPOSER_UNCONFIRMED") phase = "submit_unknown";
      else if (draftWriteUnconfirmed(action)) phase = "draft_unknown";
      const route = routeForFlow(baseState.flow, action);
      return {
        ...baseState,
        activeUtteranceId: selected.utteranceId,
        deliveryHandled: terminal,
        flow: {
          ...baseState.flow,
          ...captureForFlow(baseState.flow, action),
          phase: monotonicPhase(baseState.flow.phase, phase),
          failureStage: phase === "error" ? failureStage(action, baseState.flow.phase) : "",
          utteranceId: selected.utteranceId,
          text: action.text || baseState.flow.text || "",
          message: action.message || (action.ok ? "已发送到当前会话" : "本次语音未完成。"),
          reply: terminal ? action.reply || "" : "",
          ok: terminal ? phase === "done" : null,
          isFinal: baseState.flow.isFinal || phase === "draft_unknown",
          agentId: route.agentId,
          sessionId: route.sessionId,
          composerMode: action.composerMode || baseState.flow.composerMode || "",
          composerError: terminal && action.ok === true
            && ["visible", "focused-input"].includes(action.composerMode)
            ? ""
            : typeof action.composerError === "string" ? action.composerError : baseState.flow.composerError || "",
          updatedAt: Number(action.nowMs || Date.now()),
        },
      };
    }
    default:
      return state;
  }
}

export function transcriptMessage(payload, phase, composerMode) {
  const agentId = normalizeText(payload?.agentId).toLowerCase();
  const visibleAgentLabel = voiceAgentLabel(agentId);
  // Older native events only report whether a visible editor was acquired.
  const finalAppend = payload?.finalAppend ?? (composerMode === "visible"
    && Boolean(agentId) && !["codex", "claude-code"].includes(agentId));
  if (phase === "listening") {
    if (finalAppend) {
      return `正在聆听；松开后将完整识别结果一次追加到 ${visibleAgentLabel} 输入框，不自动发送。`;
    }
    if (composerMode === "visible") {
      return `正在聆听，识别文字会实时同步到 ${visibleAgentLabel} 输入框。`;
    }
    if (composerMode === "focused-input") {
      return "正在聆听；松开后只把文字写入 MiMoCode 当前光标。";
    }
    return "正在聆听并实时识别。";
  }
  if (phase === "partial") {
    if (agentId === "antigravity" && finalAppend) {
      return "正在识别，松开后一次写入 Antigravity 输入框，不自动发送。";
    }
    if (finalAppend) {
      return `正在实时识别；松开后一次写入 ${visibleAgentLabel}，写入确认前请保持目标对话在前台。`;
    }
    if (composerMode === "visible") {
      return `正在实时识别并同步到 ${visibleAgentLabel}；松开后保留为草稿，不自动发送。`;
    }
    if (composerMode === "focused-input") {
      return "正在实时识别；松开后保留为草稿，不自动发送。";
    }
    return "正在实时识别；松开后保留为草稿，不自动发送。";
  }
  if (phase === "finalizing" || phase === "recognizing") {
    return "正在把最终识别文字写入输入框...";
  }
  if (phase === "draft_ready") {
    if (agentId === "antigravity" && composerMode === "visible") {
      return "已向 Antigravity 输入框执行一次粘贴，请查看草稿。未发送。";
    }
    if (composerMode === "focused-input") {
      return "语音文字已写入 MiMoCode，不会自动发送。";
    }
    if (composerMode === "agent-bus") {
      return "语音文字已识别为待发送草稿，不会自动发送。";
    }
    return `语音文字已追加到 ${visibleAgentLabel} 输入框，不会自动发送。`;
  }
  if (phase === "submitting") {
    if (composerMode === "visible") return `已收到确认键，正在通过 ${visibleAgentLabel} 输入框发送...`;
    if (composerMode === "focused-input") return "已收到确认键，正在发送 MiMoCode 草稿...";
    return "已收到确认键，正在发送到当前会话...";
  }
  if (phase === "submitted") {
    return composerMode === "focused-input"
      ? "已通过设备确认键发送 MiMoCode 草稿。"
      : `已通过 ${visibleAgentLabel} 可见输入框发送到当前会话。`;
  }
  if (phase === "cancelled") {
    const reason = normalizeText(payload.error);
    return /[\u4e00-\u9fff]/.test(reason) ? reason : "本次语音已取消，请核对当前目标。";
  }
  if (phase === "submit_unknown") {
    return "已尝试提交，发送结果未确认；请核对目标对话，避免重复发送。";
  }
  if (phase === "error") {
    return (payload.failureDomain === "delivery" ? normalizeText(payload.error) : inputFailureMessage(payload)) || "设备语音处理失败。";
  }
  return "";
}

function audioActivity(payload) {
  if (payload.failureDomain === "delivery") return null;
  const phase = normalizeText(payload.phase).toLowerCase();
  if (!phase || phase === "status") return null;
  const ok = payload.ok !== false;
  const bytes = Number(payload.bytes || 0);
  const durationMs = Number(
    payload.forwardedDurationMs || payload.durationMs || (bytes > 0 ? bytes / 32 : 0),
  );
  let message = "";
  if (phase === "cancelled") {
    message = normalizeText(payload.error) || "设备录音已取消。";
  } else if (!ok) {
    const detail = inputFailureMessage(payload);
    message = detail && detail !== payload.error ? detail : `板端录音处理失败：${detail || "音频流校验失败"}`;
  } else if (phase === "begin") {
    message = `设备麦克风录音中，音频正通过 ${payload.transport === "wifi" ? "Wi-Fi" : "USB"} 转发...`;
  } else if (phase === "streaming") {
    message = `设备麦克风录音中，已转发 ${(durationMs / 1000).toFixed(1)} 秒音频...`;
  } else if (phase === "end") {
    message = `设备录音完成，共 ${(durationMs / 1000).toFixed(1)} 秒。`;
  } else if (phase === "recognizing") {
    message = "正在识别设备麦克风录音...";
  } else if (phase === "recognized") {
    message = "识别完成，正在写入输入框草稿...";
  }
  return message ? { phase, ok, message } : null;
}

// Independent of React listener reinstallation and transcript delivery order.
// A valid USB end is only transport completion, not ASR/delivery success: its
// first later recognition error must still be displayed. After an error or
// cancellation, no late end/duplicate may replace that cause.
export function createDeviceAudioActivityGate() {
  let state = DEVICE_VOICE_ROUTER_INITIAL_STATE;
  let endedCapture = "";
  return (payload) => {
    if (payload.failureDomain === "delivery") return null;
    const phase = normalizeText(payload.phase).toLowerCase();
    if (!phase || phase === "status" || phase === "configured") return null;
    const meta = captureMeta(payload, true);
    const failed = payload.ok === false || phase === "cancelled";
    const begin = !failed && ["begin", "listening"].includes(phase);
    const action = {
      ...meta,
      type: begin ? "capture" : "transcript",
      phase: failed ? (phase === "cancelled" ? "cancelled" : "error")
        : ["begin", "streaming"].includes(phase) ? "listening"
          : phase === "end" ? "recognizing" : phase,
      ok: !failed,
      code: normalizeText(payload.voiceFailureCode || payload.code),
      staleCapture: payload.staleCapture === true,
      terminalAlreadyReported: payload.terminalAlreadyReported === true,
      message: failed ? normalizeText(payload.error) || "音频流处理失败" : "",
      isFinal: payload.isFinal === true,
    };
    const next = deviceVoiceRouterReducer(state, action);
    if (next === state) return null;
    state = next;
    const activity = audioActivity(payload);
    if (!activity || (!failed && payload.duplicate === true)) return null;
    const key = state.flow.captureId || state.activeUtteranceId;
    if (phase === "end" && !failed) {
      if (endedCapture === key) return null;
      endedCapture = key;
    }
    return { ...activity, ...captureForFlow(state.flow, meta), utteranceId: state.activeUtteranceId };
  };
}

export function useDeviceVoiceRouter({ onAudioActivity, selectedAgentId } = {}) {
  const [routerState, dispatch] = useReducer(
    deviceVoiceRouterReducer,
    DEVICE_VOICE_ROUTER_INITIAL_STATE,
  );
  const audioActivityGateRef = useRef(null);
  if (!audioActivityGateRef.current) audioActivityGateRef.current = createDeviceAudioActivityGate();

  useEffect(() => {
    if (routerState.flow.phase === "draft_ready" && selectedAgentId
      && routerState.flow.agentId && routerState.flow.agentId !== selectedAgentId) {
      dispatch({ type: "retire_draft", flow: routerState.flow, selectedAgentId });
    }
  }, [routerState.flow, selectedAgentId]);

  useEffect(() => {
    const { subscribe, dispose } = createDeviceSubscriptions();

    void subscribe("usb-message", (event) => {
      const envelope = event?.payload && typeof event.payload === "object" ? event.payload : {};
      if (envelope.topic !== "input/action") return;
      const payload = envelope.payload && typeof envelope.payload === "object"
        ? envelope.payload
        : {};
      if (normalizeText(payload.view).toLowerCase() !== "voice_input") return;
      const text = normalizeText(payload.state);
      if (!text) return;
      dispatch({
        ...captureMeta(payload),
        type: "progress",
        phase: "injecting",
        utteranceId: normalizeText(payload.voiceUtteranceId || payload.utteranceId),
        text,
        message: "已收到确认键，正在发送语音草稿...",
      });
    });

    void subscribe("usb-input-action-result", (event) => {
      const payload = event?.payload && typeof event.payload === "object" ? event.payload : {};
      const view = normalizeText(payload.view).toLowerCase();
      if (view && view !== "voice_input") return;
      const ok = payload.ok === true;
      const transient = payload.transient === true;
      const pending = payload.pending === true;
      const agentId = normalizeText(payload.agentId);
      const sessionId = normalizeText(payload.sessionId);
      const composerMode = normalizeText(payload.composerMode).toLowerCase();
      const reply = normalizeText(
        payload.tokenPreview
        || payload.replyPreview
        || payload.response?.tokenPreview,
      );
      const defaultSuccessMessage = `已发送到 ${agentId || "当前工具"} · 会话 ${sessionId || "auto"}`;
      const baseMessage = normalizeText(payload.message)
        || (!ok ? normalizeText(payload.error) : "")
        || (ok ? defaultSuccessMessage : "本次语音未完成。");
      dispatch({
        ...captureMeta(payload),
        type: payload.manualConfirmation ? "manual_confirmation" : "delivery",
        manualConfirmation: payload.manualConfirmation,
        utteranceId: normalizeText(payload.utteranceId || payload.voiceUtteranceId),
        ok,
        transient,
        pending,
        code: normalizeText(payload.code),
        text: normalizeText(payload.text),
        message: !ok && transient
          ? `桥接连接瞬时抖动，正在确认是否已送达...\n${baseMessage}`
          : baseMessage,
        reply,
        agentId,
        sessionId,
        composerMode,
        composerError: typeof payload.composerError === "string"
          ? normalizeText(payload.composerError)
          : !ok && typeof payload.error === "string" ? normalizeText(payload.error) : undefined,
      });
    });

    void subscribe("usb-audio-stream", (event) => {
      const payload = event?.payload && typeof event.payload === "object" ? event.payload : {};
      if (payload.failureDomain === "delivery") return;
      const meta = captureMeta(payload, true);
      if (payload.phase === "begin" && payload.ok !== false) {
        dispatch({ ...meta, type: "capture", phase: "listening", ok: true,
          staleCapture: payload.staleCapture === true, terminalAlreadyReported: payload.terminalAlreadyReported === true });
      } else if (payload.phase === "end" && payload.ok === true && meta.captureId
        && !payload.staleCapture && !payload.duplicate && !payload.terminalAlreadyReported) {
        // A valid transport close starts the ASR wait. It never confirms a
        // write or a submit, and cannot open a new or retired capture.
        dispatch({ ...meta, type: "transcript", phase: "recognizing", ok: true,
          message: "录音结束，正在等待识别结果。" });
      } else if (payload.ok === false || payload.phase === "cancelled") {
        dispatch({ ...meta, type: "transcript", phase: payload.phase === "cancelled" ? "cancelled" : "error",
          ok: false, code: normalizeText(payload.voiceFailureCode || payload.code), agentId: normalizeText(payload.agentId),
          error: normalizeText(payload.error), message: inputFailureMessage(payload) || "音频流处理失败",
          staleCapture: payload.staleCapture === true, terminalAlreadyReported: payload.terminalAlreadyReported === true });
      }
      const activity = audioActivityGateRef.current(payload);
      if (activity) onAudioActivity?.(activity);
    });

    void subscribe("voice-transcript", (event) => {
      const payload = event?.payload && typeof event.payload === "object" ? event.payload : {};
      const phase = normalizeText(payload.phase).toLowerCase() || "listening";
      const composerMode = normalizeText(payload.composerMode).toLowerCase();
      // Native emits each transcript once. Advance the separate activity
      // timeline here too, including post-capture ASR errors and cancellation.
      const activity = audioActivityGateRef.current(payload);
      if (activity) onAudioActivity?.(activity);
      dispatch({
        ...captureMeta(payload),
        type: "transcript",
        phase,
        code: normalizeText(payload.code),
        error: normalizeText(payload.error),
        utteranceId: normalizeText(payload.utteranceId),
        revision: Number(payload.revision || 0),
        text: normalizeText(payload.text),
        message: transcriptMessage(payload, phase, composerMode),
        pasteOnly: payload.pasteOnly,
        ok: payload.ok !== false,
        agentId: normalizeText(payload.agentId),
        sessionId: normalizeText(payload.sessionId),
        isFinal: payload.isFinal === true,
        composerMode,
        composerError: typeof payload.composerError === "string"
          ? normalizeText(payload.composerError) : undefined,
        staleCapture: payload.staleCapture === true,
        terminalAlreadyReported: payload.terminalAlreadyReported === true,
      });
    });

    return dispose;
  }, [onAudioActivity]);

  return {
    deviceVoiceFlow: routerState.flow,
    activeUtteranceId: routerState.activeUtteranceId,
  };
}
