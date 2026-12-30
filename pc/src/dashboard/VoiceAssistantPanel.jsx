/**
 * [Input] state, confirmed physical trigger, dispatch, mock input and API-settings navigation.
 * [Output] Region 4: draft-only long-press recognition, explicit Confirm-key delivery, Windows MiMo Desktop and MiCO guidance without CLI injection, and permission/foreground recovery tips.
 * [Pos] component node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import { formatModelIssue } from "../lib/model-issue.js";
import { retryDshConnection } from "./useDshFollowConnection.js";
import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import {
  Activity,
  CheckCircle2,
  ChevronDown,
  Cloud,
  ExternalLink,
  FlaskConical,
  Loader,
  Mic,
  MicOff,
  RefreshCw,
  Send,
  ShieldAlert,
} from "lucide-react";
import { API_CONFIGURATION_UPDATED_EVENT } from "../lib/api-configuration.js";
import VoiceComposerCheck from "./VoiceComposerCheck.jsx";
import { composerFailureEvidence, withoutComposerEvidence } from "./composer-failure-evidence.js";
import UsageHelp from "../UsageHelp.jsx";
import { useUsageHelp } from "../shell/DeviceContext.jsx";
import { friendlyControlLabel } from "../lib/usage-help.js";
import { deviceVoicePlatformWarning, deviceVoiceTransportReady, usesWindowsDraftOnly, voiceAgentLabel } from "../lib/agent-voice-capabilities.js";
import { voiceFlowMessage, voiceFlowTone } from "./useDeviceVoiceRouter.js";

function voiceRoute(state) {
  const agents = Array.isArray(state.busStatus?.agents) ? state.busStatus.agents : [];
  const selectedAgent = agents.find(agent => agent.agentId === state.selectedAgentId);
  const desktopPlatform = detectDesktopPlatform();
  // A native draft target can be usable without its independent CLI or session plugin.
  // This only affects the microphone status, never the diagnostic send button.
  const nativeDraft = desktopPlatform === "windows"
    && ["codex", "claude-code", "deepseek-harness"].includes(state.selectedAgentId)
    && state.agentOptions?.some(agent => agent.id === state.selectedAgentId && agent.detected);
  return {
    selectedAgent, desktopPlatform, nativeDraft,
    windowsDraftOnly: usesWindowsDraftOnly(state.selectedAgentId, desktopPlatform),
    ready: deviceVoiceTransportReady(state.selectedAgentId, desktopPlatform, selectedAgent?.ready),
    platformWarning: deviceVoicePlatformWarning(state.selectedAgentId, desktopPlatform),
  };
}

function voiceAvailability(state, route = voiceRoute(state)) {
  const unavailable = hint => ({ label: "不可用", hint });
  const preparing = hint => ({ label: "准备中", hint, pending: true });
  if (state.deviceOnline === false) return unavailable("请通过 USB 或已配对的 Wi-Fi 连接设备。");
  if (state.firmwareUpdating) return preparing("固件升级完成后将自动恢复。");
  if (state.voiceWaitHint) return preparing(state.voiceWaitHint);
  if (state.usbIsBle && !state.voiceOnWifi) return unavailable("蓝牙不传输语音，请连接 USB 或已配对的 Wi-Fi。");
  if (state.boardWedged && !state.voiceOnWifi) return unavailable("设备无响应，请重新连接 USB。");
  if (!state.voiceRuntimeTargetReady) {
    if (state.wifiConnected) return unavailable("Wi-Fi 语音通道不可用，请检查配对和固件版本，或使用 USB。");
    return preparing("正在等待设备握手确认");
  }
  if (!state.selectedAgentId) return unavailable("请先在上方列表中跟随并选择一个 Agent。");
  if (route.platformWarning) return unavailable(route.platformWarning);
  const runtime = state.voiceRuntime;
  if (!runtime || runtime.targetKey !== state.voiceRuntimeTargetKey || runtime.mode === "waiting_device"
    || (runtime.agentId && runtime.agentId !== state.selectedAgentId)) return preparing("正在检查语音通道…");
  if (state.audioBridgeUnmapped) {
    return unavailable("尚未绑定语音按键，请到「键盘配置 → 按钮配置」将长按设为「语音输入」并同步到设备。");
  }
  if (state.audioBridgeError) return unavailable(formatVoiceUserMessage(state.audioBridgeError));
  if (!runtime.running || state.audioBridgeDeferred) {
    return unavailable(formatVoiceUserMessage(runtime.message) || "请前往模型配置检查语音识别凭据。");
  }
  if (!state.busStatus && state.selectedAgentId !== "orca" && !route.windowsDraftOnly && !route.nativeDraft) return preparing("正在检查 Agent 连接…");
  if (!route.ready && !route.nativeDraft) return unavailable(route.selectedAgent?.reason || "请打开所选 Agent，检查会话连接。");
  if (state.audioBridgePending || !state.audioBridgeEnabled || !state.audioBridgeButton) {
    return preparing("正在核对设备语音按键…");
  }
  if (route.nativeDraft && !route.ready) {
    return { label: "已就绪", active: true,
      hint: "仅在设备宠物主页按住语音键说话。请保持目标桌面应用的对话输入框可用，松开后只写入草稿。" };
  }
  const delivery = state.selectedAgentId === "orca"
    ? "松开后一次追加到 Orca Chat 当前草稿，不会发送。"
    : route.windowsDraftOnly
    ? "松开后一次追加到 " + voiceAgentLabel(state.selectedAgentId, route.desktopPlatform) + " 当前草稿，确认后才发送。"
    : "松开后写入草稿。";
  return { label: "已就绪", active: true,
    hint: `通过 ${state.voiceOnWifi ? "Wi-Fi" : "USB"} 接收语音。仅在设备宠物主页按住语音键说话，${delivery}` };
}

export function buildVoiceSummary(state, selectedTrigger) {
  const { label } = voiceAvailability(state);
  return selectedTrigger ? `${label} · ${friendlyControlLabel(selectedTrigger.label)}` : label;
}

export function formatVoiceUserMessage(value) {
  const message = typeof value === "string"
    ? withoutComposerEvidence(value).replace(/\bError:\s*/gi, "").trim()
    : "";
  if (!message) return "";
  if (message.includes("Visible conversation identity is unavailable")) {
    return "无法确认当前对话，语音未发送。请打开目标对话。如果输入框里已有这段文字，可以直接手动发送。";
  }
  if (/设备麦克风.*信令.*USB.*送达|未通过 USB 送达/i.test(message)) {
    return "设备未收到语音监听指令，请确认 USB 连接后重试。";
  }
  return message.replace(
    /设备麦克风自动恢复失败[:：]\s*/,
    "语音监听恢复失败：",
  );
}

export const VISIBLE_COMPOSER_DEV_PATHS = Object.freeze({
  macos: "pc/src-tauri/target/debug/pet-manager-tauri",
  windows: String.raw`pc\src-tauri\target\debug\pet-manager-tauri.exe`,
});

export function detectDesktopPlatform(navigatorLike) {
  const target = navigatorLike
    || (typeof navigator === "undefined" ? null : navigator);
  const descriptor = [
    target?.userAgentData?.platform,
    target?.platform,
    target?.userAgent,
  ].filter(Boolean).join(" ").toLowerCase();
  if (/\bwin(?:dows|32|64)?\b/.test(descriptor)) return "windows";
  if (descriptor.includes("mac")) return "macos";
  if (descriptor.includes("linux")) return "linux";
  return "other";
}

export function needsVisibleComposerGuidance(state) {
  const flow = state?.deviceVoiceFlow || {};
  if (["recording", "transport", "recognition", "setup"].includes(flow.failureStage)) return false;
  const hasDeliveryError = state?.audioBridgeLastResult === "error"
    || flow.phase === "error"
    || flow.ok === false;
  if (!hasDeliveryError) return false;

  const details = [
    !flow.utteranceId && state?.audioBridgeMessage,
    flow.message,
    flow.composerError,
  ].filter((value) => typeof value === "string").join("\n");
  const isVisibleDesktopAgent = ["codex", "claude-code", "workbuddy", "deepseek-harness", "qianwen-work", "minimax", "orca", "qoder"].includes(state?.selectedAgentId)
    || ["codex", "claude-code", "workbuddy", "deepseek-harness", "qianwen-work", "minimax", "orca", "qoder"].includes(flow.agentId)
    || /ChatGPT|Codex|Claude|WorkBuddy|DeepSeek|千问办公|MiniMax(?: Code| Agent)?|Qoder/i.test(details);
  const isMimocode = state?.selectedAgentId === "mimocode"
    || flow.agentId === "mimocode"
    || /\bMiMo(?: Desktop|Code)\b/i.test(details);
  if ((state?.selectedAgentId === "mico" || flow.agentId === "mico") && detectDesktopPlatform() === "windows") {
    return ["draft", "submit"].includes(flow.failureStage) || /MiCO|辅助功能|输入框|输入焦点/i.test(details);
  }
  return (isVisibleDesktopAgent || isMimocode) && (
    /(macOS|Windows).*辅助功能/i.test(details)
    || /(macOS|Windows).*输入焦点无法确认/i.test(details)
    || /(macOS|Windows).*输入框已有用户草稿/i.test(details)
    || /(ChatGPT（Codex）|Codex|Claude|WorkBuddy|DeepSeek(?: Harness)?|千问办公|MiniMax(?: Code| Agent)?|Qoder|Orca|MiMo Desktop) 前台会话未定位/i.test(details)
    || /(ChatGPT（Codex）|Codex|Claude|WorkBuddy|DeepSeek(?: Harness)?|千问办公|MiniMax(?: Code| Agent)?|Qoder|Orca|MiMo Desktop) 前台提交失败/i.test(details)
    || (isMimocode && flow.failureStage === "draft" && /MiMo Desktop|Xiaomi MiMo/i.test(details))
  );
}

export const needsMacosAccessibilityGuidance = needsVisibleComposerGuidance;

function DshSetupRetry() {
  const [state, setState] = useState("idle");
  async function retry() {
    setState("pending");
    setState(await retryDshConnection() ? "configured" : "failed");
  }
  return <div>
    <button type="button" className="btn-secondary btn-sm" onClick={retry} disabled={state === "pending"}>
      {state === "pending" ? "正在检查本地插件…" : "重新配置 DeepSeek 跟随插件"}
    </button>
    <div role="status" className="muted small">
      {state === "configured" && "本地插件已配置。请打开 DeepSeek Harness，等待会话状态更新。"}
      {state === "failed" && "未能确认插件配置。请检查 DeepSeek Harness 是否已安装并可正常启动，再重试。"}
    </div>
  </div>;
}

export function formatVoiceSessionOption(session) {
  if (!session || typeof session !== "object") return "未知会话";
  const parts = [];
  const name = typeof session.name === "string" ? session.name.trim() : "";
  if (name) parts.push(name);

  const startedAt = Number(session.createdAt) > 0
    ? Number(session.createdAt)
    : Number(session.lastModified);
  const ts = startedAt > 0
    ? new Date(startedAt).toLocaleString()
    : "";
  if (ts) parts.push(ts);

  const cwdName = basenameFromPath(session.cwd);
  if (cwdName && !name) parts.push(cwdName);

  const summary = typeof session.summary === "string" ? session.summary.trim() : "";
  const shortId = typeof session.id === "string" && session.id
    ? session.id.slice(0, 8)
    : "";
  if (!name && summary) {
    parts.push(summary);
  } else if (!name && shortId) {
    parts.push(`会话 ${shortId}`);
  }

  return parts.length ? parts.join(" · ") : "未知会话";
}

function basenameFromPath(value) {
  if (typeof value !== "string") return "";
  const normalized = value.trim().replace(/[\\/]+$/, "");
  if (!normalized) return "";
  const parts = normalized.split(/[\\/]+/);
  return parts[parts.length - 1] || "";
}

function voicePhaseLabel(phase, failureStage) {
  if (phase === "error") {
    return ({
      transport: "录音传输中断",
      recording: "录音失败",
      recognition: "语音识别失败",
      setup: "语音准备失败",
      draft: "草稿未就绪",
      submission: "发送失败",
    })[failureStage] || "语音处理失败";
  }
  return ({
    listening: "正在聆听",
    partial: "实时识别中",
    recognizing: "确认文本中",
    finalizing: "确认文本中",
    draft_ready: "草稿待确认",
    draft_posted: "请查看输入框",
    draft_inserted: "已写入草稿",
    draft_unknown: "草稿写入未确认",
    draft_expired: "确认超时",
    previous_draft: "原目标草稿",
    submitting: "发送中",
    injecting: "发送中",
    waiting_reply: "等待回复",
    submitted: "已提交",
    done: "已发送",
    cancelled: "已取消",
    submit_unknown: "发送结果未确认",
  })[phase] || "处理中";
}

export default function VoiceAssistantPanel({
  panelOpen = true,
  state,
  dispatch,
  sendMockButtonInject,
  selectedTrigger,
  onOpenApiSettings,
}) {
  const usageHelp = useUsageHelp();
  const dshTarget = state.selectedAgentId === "deepseek-harness";
  const [asrState, setAsrState] = useState({
    loading: true,
    configured: false,
    tone: "muted",
    message: "正在读取云端识别配置...",
  });
  const [accessibilityAction, setAccessibilityAction] = useState({
    pending: "",
    tone: "",
    message: "",
  });
  const [accessibilityPermission, setAccessibilityPermission] = useState({
    loading: false,
    trusted: null,
    error: "",
  });

  useEffect(() => {
    if (!panelOpen) return;
    let cancelled = false;
    const loadAsrState = () => {
      invoke("load_device_asr_settings")
        .then((status) => {
          if (cancelled) return;
          // Credential readiness is not a device runtime/start acknowledgement.
          // Only the target-bound dashboard poller owns voiceRuntime.
          setAsrState({
            loading: false,
            configured: status?.configured === true,
            tone: status?.configured ? "success" : "muted",
            message: status?.message || "请前往模型配置补充语音识别凭据",
          });
        })
        .catch((error) => {
          if (cancelled) return;
          setAsrState({
            loading: false,
            configured: false,
            tone: "error",
            message: formatModelIssue("storage", "本机语音识别配置", error),
          });
        });
    };
    loadAsrState();
    const handleApiConfigurationUpdated = (event) => {
      if (event?.detail?.providerId && event.detail.providerId !== "volcengine-asr") return;
      loadAsrState();
    };
    window.addEventListener(API_CONFIGURATION_UPDATED_EVENT, handleApiConfigurationUpdated);
    return () => {
      cancelled = true;
      window.removeEventListener(API_CONFIGURATION_UPDATED_EVENT, handleApiConfigurationUpdated);
    };
  }, [panelOpen]);

  const route = voiceRoute(state);
  const { desktopPlatform, ready, selectedAgent, windowsDraftOnly } = route;
  const availability = voiceAvailability(state, route);
  const reportedPhase = state.deviceVoiceFlow?.phase || "idle";
  const recordedAgentId = state.deviceVoiceFlow?.agentId;
  const targetChanged = recordedAgentId && recordedAgentId !== state.selectedAgentId;
  const visibleVoiceAgentId = recordedAgentId || state.selectedAgentId;
  const visibleVoiceAgentLabel = voiceAgentLabel(visibleVoiceAgentId, desktopPlatform);
  const voicePhase = targetChanged && reportedPhase === "draft_ready" ? "previous_draft"
    : !availability.active && ["listening", "partial"].includes(reportedPhase) ? "idle" : reportedPhase;
  const hideConfirmation = targetChanged
    || ["error", "cancelled", "submit_unknown", "draft_unknown", "draft_inserted", "draft_posted", "draft_expired", "previous_draft"].includes(voicePhase);
  const composerEvidence = voicePhase === "error"
    && !["recording", "transport", "recognition", "setup"].includes(state.deviceVoiceFlow?.failureStage)
    ? composerFailureEvidence(state.deviceVoiceFlow?.composerError, state.deviceVoiceFlow?.message) : null;
  const showAccessibilityGuidance = !targetChanged && (voicePhase === "error" || !hideConfirmation)
    && needsVisibleComposerGuidance(state);
  const isMimocodeVoice = visibleVoiceAgentId === "mimocode";
  const hasLiveActivity = voicePhase !== "idle"
    || Boolean(state.deviceVoiceFlow?.text)
    || Boolean(state.deviceVoiceFlow?.reply)
    || showAccessibilityGuidance;
  useEffect(() => {
    if (!panelOpen || !showAccessibilityGuidance || desktopPlatform !== "macos") {
      return undefined;
    }
    let cancelled = false;
    setAccessibilityPermission({
      loading: true,
      trusted: null,
      error: "",
    });
    invoke("check_codex_accessibility_permission")
      .then((result) => {
        if (cancelled) return;
        setAccessibilityPermission({
          loading: false,
          trusted: result?.trusted === true,
          error: "",
        });
      })
      .catch((error) => {
        if (cancelled) return;
        setAccessibilityPermission({
          loading: false,
          trusted: null,
          error: formatVoiceUserMessage(String(error)),
        });
      });
    return () => {
      cancelled = true;
    };
  }, [
    panelOpen,
    desktopPlatform,
    showAccessibilityGuidance,
    state.deviceVoiceFlow?.updatedAt,
  ]);

  const requestAccessibilityPermission = async () => {
    setAccessibilityAction({
      pending: "request",
      tone: "",
      message: "",
    });
    try {
      const result = await invoke("request_codex_accessibility_permission");
      const trusted = result?.trusted === true;
      setAccessibilityPermission({
        loading: false,
        trusted,
        error: "",
      });
      setAccessibilityAction({
        pending: "",
        tone: trusted ? "success" : "muted",
        message: trusted
          ? "辅助功能权限已确认，无需再次授权。"
          : "已请求系统授权。请在 macOS 弹窗中点击“打开系统设置”，打开 Pet Manager 开关后返回。",
      });
    } catch (error) {
      setAccessibilityAction({
        pending: "",
        tone: "error",
        message: `无法请求系统授权：${formatVoiceUserMessage(String(error))}`,
      });
    }
  };

  const recheckAccessibilityPermission = async () => {
    setAccessibilityAction({
      pending: "check",
      tone: "",
      message: "",
    });
    try {
      const result = await invoke("check_codex_accessibility_permission");
      const trusted = result?.trusted === true;
      setAccessibilityPermission({
        loading: false,
        trusted,
        error: "",
      });
      setAccessibilityAction({
        pending: "",
        tone: trusted ? "success" : "error",
        message: trusted
          ? isMimocodeVoice
            ? "辅助功能权限已确认。请保持 MiMoCode 终端在前台，并把光标停在可输入位置。"
            : `辅助功能权限已确认，不需要再次添加或输入密码。请继续检查目标 ${visibleVoiceAgentLabel} 会话和空输入框。`
          : "仍未获得权限。请在辅助功能列表中打开 Pet Manager；若已打开，请关闭后重新开启。",
      });
    } catch (error) {
      setAccessibilityAction({
        pending: "",
        tone: "error",
        message: `权限检查失败：${formatVoiceUserMessage(String(error))}`,
      });
    }
  };

  return (
    <div className="voice-panel voice-panel--compact">
      <UsageHelp mode="voice" help={hideConfirmation ? { ...usageHelp, confirm: "" } : usageHelp}
        onOpenApiSettings={onOpenApiSettings} />
      <section
        className={`voice-panel__command${availability.active ? " is-on" : ""}`}
        role="status"
        aria-live="polite"
        aria-label="按键语音状态"
      >
        <span className="voice-panel__command-icon" aria-hidden="true">
          {availability.active ? <Mic size={19} /> : availability.pending
            ? <Loader size={19} className="spin" /> : <MicOff size={19} />}
        </span>
        <div className="voice-panel__command-copy">
          <div className="voice-panel__command-title">
            <strong>按键语音{availability.label}</strong>
            {selectedTrigger && (
              <span className="voice-panel__status-chip">{friendlyControlLabel(selectedTrigger.label)}</span>
            )}
            {state.selectedAgentId && (
              <span className="voice-panel__status-chip">目标：{voiceAgentLabel(state.selectedAgentId, desktopPlatform)}</span>
            )}
          </div>
          <span>{availability.hint}</span>
        </div>
      </section>


      <div className="voice-panel__advanced-grid">
        <button
          type="button"
          data-card-surface="" className="voice-panel__advanced voice-panel__api-settings"
          onClick={onOpenApiSettings}
        >
          <span className="voice-panel__advanced-summary">
            <span className="voice-panel__advanced-icon" aria-hidden="true">
              <Cloud size={17} />
            </span>
            <span className="voice-panel__advanced-copy">
              <strong>语音识别 API</strong>
              <small>{asrState.message}</small>
            </span>
            <span className={`voice-panel__asr-state is-${asrState.tone}`}>
              {asrState.loading ? (
                <Loader size={14} className="spin" aria-hidden="true" />
              ) : (
                <CheckCircle2 size={14} aria-hidden="true" />
              )}
              {asrState.loading ? "读取中" : asrState.configured ? "已配置" : "待配置"}
            </span>
            <span className="voice-panel__api-cta">前往模型配置</span>
          </span>
        </button>

        {state.selectedAgentId === "orca" ? (
          <div className="voice-panel__accessibility-guide-tip">
            <p>请在 Orca 中打开目标 Chat，录音期间保持同一对话。草稿写入后，请在 Orca 内确认发送。</p>
          </div>
        ) : windowsDraftOnly ? (
          <div className="voice-panel__accessibility-guide-tip">
            <p>{state.selectedAgentId === "mico"
              ? "请在 MiCO 中打开目标对话，保留一个可编辑的聊天输入框。写入完成前请勿切换窗口或对话。"
              : "请在 MiMo Desktop 中打开新任务或已有对话，保留一个可编辑的任务输入框。录音期间请勿切换窗口或对话。"}</p>
          </div>
        ) : state.selectedAgentId === "mico" ? null : (
        <details className="voice-panel__advanced voice-panel__advanced--diagnostics">
          <summary className="voice-panel__advanced-summary">
            <span className="voice-panel__advanced-icon" aria-hidden="true">
              <FlaskConical size={17} />
            </span>
            <span className="voice-panel__advanced-copy">
              <strong>诊断与测试</strong>
              <small>{state.selectedAgentId === "workbuddy" ? "测试 WorkBuddy 草稿写入（不发送）" : "绕过麦克风与 ASR，直接验证当前 Agent 会话"}</small>
            </span>
            <span className="voice-panel__advanced-tag">高级</span>
            <ChevronDown
              className="voice-panel__advanced-chevron"
              size={16}
              aria-hidden="true"
            />
          </summary>
          <div className="voice-panel__advanced-body voice-panel__diagnostics-body">
          {dshTarget && selectedAgent?.ready === false && <DshSetupRetry />}
          {desktopPlatform === "macos" && ["codex", "claude-code", "workbuddy", "deepseek-harness"].includes(state.selectedAgentId) &&
            <VoiceComposerCheck agentId={state.selectedAgentId}
              disabled={state.mockInjectPending || ["listening", "partial", "finalizing", "draft_ready"].includes(voicePhase)} />}
          <div className="voice-panel__mock voice-panel__compose">
            <label className="ui-field voice-panel__compose-field" htmlFor="voice-mock-inject-input">
              <span className="ui-field__label">模拟文本注入</span>
              <textarea
                id="voice-mock-inject-input"
                className="ui-control ui-control--textarea voice-panel__mock-textarea"
                value={state.mockInjectInput || ""}
                onChange={(event) => dispatch({
                  type: "set_mock_inject_input",
                  value: event.target.value,
                })}
                placeholder="输入要发送到当前会话的测试文本"
                rows={3}
              />
            </label>
            <div className="voice-panel__mock-actions">
              <button
                type="button"
                className="btn-primary btn-sm"
                disabled={
                  !ready
                  || !state.selectedAgentId
                  || state.mockInjectPending
                  || !(state.mockInjectInput || "").trim()
                }
                onClick={sendMockButtonInject}
              >
                {state.mockInjectPending ? (
                  <>
                    <Loader size={14} className="spin" aria-hidden="true" />
                    {state.selectedAgentId === "workbuddy" ? "写入中..." : "发送中..."}
                  </>
                ) : (
                  <>
                    <Send size={14} aria-hidden="true" />
                    {state.selectedAgentId === "workbuddy" ? "只写入 WorkBuddy 草稿" : "发送到当前会话"}
                  </>
                )}
              </button>
              <button
                type="button"
                className="btn-secondary btn-sm"
                disabled={state.mockInjectPending}
                onClick={() => dispatch({
                  type: "set_mock_inject_input",
                  value: "这是设备按钮模拟输入，请继续当前任务并给出下一步。",
                })}
              >
                填充示例
              </button>
            </div>
          </div>

          {state.mockInjectMessage && (
            <div
              className={`message-banner voice-panel__message ${
                state.mockInjectOk === true
                  ? "message-banner--success"
                  : state.mockInjectOk === false
                    ? "message-banner--error"
                    : "message-banner--muted"
              }`}
            >
              {formatVoiceUserMessage(state.mockInjectMessage)}
            </div>
          )}

          {state.mockInjectReply && (
            <div className="message-banner message-banner--muted voice-panel__flow">
              {`模型回复预览：\n${state.mockInjectReply}`}
            </div>
          )}
          </div>
        </details>
        )}
      </div>

      {hasLiveActivity && (
        <section className="voice-panel__activity" aria-label="本次语音活动">
          <div className="voice-panel__activity-head">
            <Activity size={16} aria-hidden="true" />
            <strong>本次语音{recordedAgentId && ` · ${visibleVoiceAgentLabel}`}</strong>
          </div>
          {voicePhase !== "idle" && (
            <div
              className={`message-banner voice-panel__message message-banner--${voiceFlowTone(state.deviceVoiceFlow)}`}
            >
              {`设备语音状态：${
                voicePhaseLabel(voicePhase, state.deviceVoiceFlow.failureStage)
              }${
                state.deviceVoiceFlow.updatedAt
                  ? `（${new Date(state.deviceVoiceFlow.updatedAt).toLocaleTimeString()}）`
                  : ""
              }\n${formatVoiceUserMessage(voiceFlowMessage({ ...state.deviceVoiceFlow, phase: voicePhase }))}${voicePhase === "draft_ready" ? ` ${usageHelp.confirm}` : ""}`}
            </div>
          )}

          {composerEvidence && <details className="voice-panel__failure-evidence">
            <summary>失败时的定位详情（不含正文，可复制）</summary>
            <p className="muted small">这是本次语音首次遇到多个候选时保留的结构，不是事后重新检查。无需重新录音。</p>
            <textarea aria-label="失败时的输入框结构" readOnly rows={12}
              className="ui-control" style={{width:"100%",fontFamily:"monospace"}}
              value={JSON.stringify(composerEvidence,null,2)} />
          </details>}

          {!hideConfirmation && state.selectedAgentId === "workbuddy" && (
            <p className="muted">
              请先在 WorkBuddy 打开目标对话，并保留一个主窗口。松开语音键后，完整识别结果会一次追加到输入框，确认后发送；写入完成前请保持该对话在前台。设备切换气泡不会自动切换 WorkBuddy 桌面对话。
            </p>
          )}
          {!hideConfirmation && dshTarget && (
            <p className="muted">
              打开 DeepSeek 目标对话，语音会追加到当前输入框，按确认键发送。
            </p>
          )}

          {showAccessibilityGuidance && desktopPlatform === "linux" && (
            <aside className="voice-panel__accessibility-guide" role="status">
              <ShieldAlert size={18} aria-hidden="true" />
              <div className="voice-panel__accessibility-guide-copy">
                <strong>请检查 Linux 前台输入条件</strong>
                <p>让 {visibleVoiceAgentLabel} 的目标对话保持在前台，确认输入框可编辑，再重试。</p>
                <p>若仍无法定位，请确认桌面已启用辅助功能服务，系统 Python 3 能加载 GI 和 AT-SPI 2。</p>
              </div>
            </aside>
          )}
          {showAccessibilityGuidance && (desktopPlatform === "macos" || desktopPlatform === "windows") && (
            <aside
              className={`voice-panel__accessibility-guide${
                accessibilityPermission.trusted === true ? " is-trusted" : ""
              }`}
              aria-labelledby="voice-accessibility-guide-title"
            >
              <span className="voice-panel__accessibility-guide-icon" aria-hidden="true">
                <ShieldAlert size={18} />
              </span>
              <div className="voice-panel__accessibility-guide-copy">
                <strong id="voice-accessibility-guide-title">
                  {desktopPlatform === "windows"
                    ? "请检查 Windows 前台输入条件"
                    : accessibilityPermission.loading
                      ? "正在确认辅助功能权限"
                      : accessibilityPermission.trusted === true
                        ? "辅助功能已确认，无需重复授权"
                        : "请确认 Pet Manager 的辅助功能权限"}
                </strong>
                {desktopPlatform === "windows" ? (
                  <p>
                    Windows 不需要把 Pet Manager 添加到“辅助功能”列表。请让 Pet Manager
                    与 {visibleVoiceAgentLabel} 使用相同权限级别，并保持 {visibleVoiceAgentLabel} 窗口可见、输入框可编辑。
                  </p>
                ) : accessibilityPermission.trusted === true ? (
                  <p>
                    {isMimocodeVoice
                      ? "系统已允许当前 Pet Manager 写入前台终端。此次失败来自当前光标定位，"
                      : `系统已允许当前 Pet Manager 控制 ${visibleVoiceAgentLabel}。此次失败来自目标会话或输入框定位，`}
                    <b>请不要再次添加权限或重复输入系统密码</b>
                    。
                  </p>
                ) : accessibilityPermission.loading ? (
                  <p>正在读取当前进程的真实授权状态，不会弹出系统授权窗口。</p>
                ) : (
                  <p>
                    前往
                    {" "}
                    <b>系统设置 → 隐私与安全性 → 辅助功能</b>
                    ，允许当前 Pet Manager 进程
                    {isMimocodeVoice ? "向前台终端输入文字" : `控制 ${visibleVoiceAgentLabel}`}
                    。
                  </p>
                )}
              </div>
              {desktopPlatform === "macos"
                && !accessibilityPermission.loading
                && accessibilityPermission.trusted !== true && (
                <div className="voice-panel__accessibility-guide-actions">
                  <button
                    type="button"
                    className="btn-secondary btn-sm"
                    onClick={requestAccessibilityPermission}
                    disabled={Boolean(accessibilityAction.pending)}
                  >
                    {accessibilityAction.pending === "request" ? (
                      <Loader size={14} className="spin" aria-hidden="true" />
                    ) : (
                      <ExternalLink size={14} aria-hidden="true" />
                    )}
                    请求系统授权
                  </button>
                  <button
                    type="button"
                    className="btn-ghost btn-sm"
                    onClick={recheckAccessibilityPermission}
                    disabled={Boolean(accessibilityAction.pending)}
                  >
                    <RefreshCw
                      size={14}
                      className={accessibilityAction.pending === "check" ? "spin" : ""}
                      aria-hidden="true"
                    />
                    重新检查
                  </button>
                </div>
              )}
              <div className="voice-panel__accessibility-guide-tip">
                <span>操作提示 · {desktopPlatform === "windows" ? "Windows" : "Mac"}</span>
                {desktopPlatform === "windows" ? (
                  <>
                    <p>
                      请保持 Agent 窗口可见。不要只提升其中一个程序的管理员权限；
                      推荐 Pet Manager 与 {visibleVoiceAgentLabel} 都以普通用户身份运行。
                    </p>
                    {import.meta.env.DEV && <code>{VISIBLE_COMPOSER_DEV_PATHS.windows}</code>}
                  </>
                ) : accessibilityPermission.trusted === true ? (
                  <>
                    {isMimocodeVoice ? (
                      <p>
                        无需再进入系统设置。请保持 MiMoCode 终端在前台，并把光标停在输入位置；
                        识别文字写入目标输入框，不会自动发送。{usageHelp.confirm}
                      </p>
                    ) : (
                      <p>
                        无需再进入系统设置。请打开 {visibleVoiceAgentLabel} 的目标对话，
                        识别文字会追加到输入框，不会自动发送。{usageHelp.confirm}
                      </p>
                    )}
                  </>
                ) : (
                  <>
                    <p>
                      在辅助功能页点“＋”，选择「应用程序」中的 Pet Manager，启用开关后重新打开应用。
                    </p>
                    {import.meta.env.DEV && <code>{VISIBLE_COMPOSER_DEV_PATHS.macos}</code>}
                  </>
                )}
              </div>
              {accessibilityPermission.error && (
                <p className="voice-panel__accessibility-guide-result is-error" role="status">
                  {`读取权限状态失败：${accessibilityPermission.error}`}
                </p>
              )}
              {accessibilityAction.message && (
                <p
                  className={`voice-panel__accessibility-guide-result is-${
                    accessibilityAction.tone || "muted"
                  }`}
                  role="status"
                >
                  {accessibilityAction.message}
                </p>
              )}
            </aside>
          )}

          {state.deviceVoiceFlow?.text && (
            <div className="voice-panel__transcript" aria-live="polite">
              <div className="voice-panel__transcript-head">
                <span>{state.deviceVoiceFlow.isFinal ? "最终识别文本" : "实时识别文本"}</span>
                {state.deviceVoiceFlow.composerMode === "visible" && (
                  <span className="voice-panel__composer-mode is-visible">
                    {visibleVoiceAgentLabel} 输入框
                  </span>
                )}
                {state.deviceVoiceFlow.composerMode === "focused-input" && (
                  <span className="voice-panel__composer-mode is-visible">
                    MiMoCode 光标草稿
                  </span>
                )}
              </div>
              <div className="voice-panel__transcript-text">{state.deviceVoiceFlow.text}</div>
            </div>
          )}

          {state.deviceVoiceFlow?.reply && (
            <div className="message-banner message-banner--muted voice-panel__flow">
              {`设备语音回复预览：\n${state.deviceVoiceFlow.reply}`}
            </div>
          )}
        </section>
      )}
    </div>
  );
}
