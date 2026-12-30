/**
 * [Input] `useDeviceContext()` realtime chat status, the current on-device appearance (with its
 *         `personaVoice`), Wi-Fi or USB connectivity, and the start/stop helpers.
 * [Output] The 实时对话 card on the device dashboard: which persona will talk, whether the board
 *          key is bound, live state (listening / thinking / speaking), the last transcript and
 *          reply, public search sources, errors, prerequisite checks and actionable setup links, plus PC-side
 *          开始/结束聊天 buttons, scoped stop verification and explicit local-only dismissal.
 * [Pos] dashboard node in pc/src/dashboard, rendered by DeviceDashboard.jsx.
 * [Sync] If this file changes, update this header and `pc/src/dashboard/.folder.md`.
 */

import React, { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { AudioLines, Loader, Mic, Square } from "lucide-react";
import { useDeviceContext } from "../shell/DeviceContext.jsx";
import { personaSummaryLabel } from "../lib/persona-voice.js";
import { realtimeReadiness } from "../lib/usage-help.js";
import { API_CONFIGURATION_UPDATED_EVENT } from "../lib/api-configuration.js";
import UsageHelp from "../UsageHelp.jsx";
import DisclosurePanel from "../shell/DisclosurePanel.jsx";
import { formatModelIssue } from "../lib/model-issue.js";
import { isRecoveringAsr, realtimeErrorMessage, speechModelMessage } from "../lib/realtime-feedback.js";

export const REALTIME_STATE_LABELS = Object.freeze({
  idle: "未开始",
  preparing: "准备中",
  listening: "在听",
  thinking: "在想",
  synthesizing: "正在合成语音",
  speaking: "在说",
  stopping: "正在结束",
  stop_unconfirmed: "设备停止未确认",
  ended: "已结束",
});

export function realtimeStateLabel(state) {
  return REALTIME_STATE_LABELS[state] || String(state || "未开始");
}

export default function RealtimeChatPanel({ panelOpen = true, keyBound = false, onOpenApiSettings, onOpenGallery, onOpenPersona }) {
  const { realtimeChat, startRealtimeChat, stopRealtimeChat, currentDisplay, usb, realtimeWifiReady } = useDeviceContext();
  const [busy, setBusy] = useState(false);
  const [localError, setLocalError] = useState("");
  const appearance = currentDisplay?.appearance || null;
  const personaReady = Boolean(appearance?.personaVoice?.configured);
  const active = Boolean(realtimeChat?.active);
  const releasedLocally = realtimeChat?.deviceStopState === "user_dismissed_unconfirmed";
  const state = active ? realtimeChat.state : releasedLocally ? "stop_unconfirmed" : "idle";
  const sessionId = realtimeChat?.sessionId;
  const [dismissTarget, setDismissTarget] = useState("");
  const pendingStop = state === "stop_unconfirmed" && active;
  useEffect(() => { setDismissTarget(""); }, [sessionId, pendingStop]);
  const error = localError || realtimeErrorMessage(realtimeChat);
  const recovering = !localError && isRecoveringAsr(realtimeChat);
  const [check, setCheck] = useState({ loading: true });
  const [checkRevision, setCheckRevision] = useState(0);

  useEffect(() => {
    if (!panelOpen) return;
    let cancelled = false;
    let sequence = 0;
    const load = async () => {
      const request = ++sequence;
      setCheck(current => ({ ...current, loading: true }));
      try {
        const [settings, speech] = await Promise.all([invoke("load_voice_chat_settings"), invoke("load_device_asr_settings")]);
        if (!cancelled && request === sequence) setCheck({ loading: false, settings: { ...settings, asrConfigured: speech?.configured === true } });
      } catch (error) {
        if (!cancelled && request === sequence) setCheck({ loading: false, failed: true, readError: formatModelIssue("storage", "本机对话配置", error) });
      }
    };
    load();
    window.addEventListener(API_CONFIGURATION_UPDATED_EVENT, load);
    window.addEventListener("focus", load);
    return () => { cancelled = true; window.removeEventListener(API_CONFIGURATION_UPDATED_EVENT, load); window.removeEventListener("focus", load); };
  }, [panelOpen, checkRevision]);
  const readiness = realtimeReadiness({ deviceOnline: (usb.connected && usb.transport !== "ble") || realtimeWifiReady, appearance, personaReady, ...check });
  const nextAction = readiness?.action === "api" ? onOpenApiSettings
    : readiness?.action === "persona" ? onOpenPersona
    : readiness?.action === "appearance" ? onOpenGallery
    : readiness?.action === "retry" ? () => setCheckRevision(value => value + 1) : null;

  const handleStart = useCallback(async () => {
    setBusy(true);
    setLocalError("");
    try {
      await startRealtimeChat();
    } catch (err) {
      setLocalError(speechModelMessage(err));
    } finally {
      setBusy(false);
    }
  }, [startRealtimeChat]);

  const handleStop = useCallback(async (reason) => {
    setBusy(true);
    setLocalError("");
    setDismissTarget("");
    try {
      await stopRealtimeChat(reason, sessionId);
    } catch (err) {
      setLocalError(speechModelMessage(err));
    } finally {
      setBusy(false);
    }
  }, [stopRealtimeChat, sessionId]);

  return (
    <div className="realtime-chat-panel">
      <div className="realtime-chat-panel__row">
        <div className="realtime-chat-panel__persona">
          <Mic size={14} />
          <strong>{appearance ? appearance.name : "设备上还没有形象"}</strong>
          <span className={"muted small" + (personaReady ? "" : " realtime-chat-panel__warn")}>
            {appearance ? personaSummaryLabel(appearance.personaVoice, check.loading ? null : check.settings) : "先在画廊里应用一个形象"}
          </span>
        </div>
        <span className={`realtime-chat-panel__state is-${state}`}>
          {active && state !== "ended" ? <AudioLines size={13} /> : null}
          {realtimeStateLabel(state)}
        </span>
      </div>
      <UsageHelp onOpenApiSettings={onOpenApiSettings} />
      {!keyBound && <p className="muted small">未绑定快捷键时，请先回到设备宠物主页，再点击下方「开始聊天」。</p>}
      {!active && readiness && <div className="usage-help" role="status">
        <p>{readiness.message} {readiness.action === "retry" && check.readError}</p>
        {nextAction && <button type="button" className="btn-secondary btn-sm" onClick={nextAction}>
          {readiness.action === "persona" ? "设置人设与声音" : readiness.action === "appearance" ? "去形象画廊" : readiness.action === "retry" ? "重新检查" : "去配置"}
        </button>}
      </div>}
      {appearance?.personaVoice?.voiceMigrationNotice && <p className="muted small">{appearance.personaVoice.voiceMigrationNotice}</p>}
      {(realtimeChat?.transcript || realtimeChat?.reply) && (
        <div className="realtime-chat-panel__dialog">
          {realtimeChat.transcript && <div><span className="muted small">你：</span>{realtimeChat.transcript}</div>}
          {realtimeChat.reply && <div><span className="muted small">{realtimeChat.displayName || "它"}：</span>{realtimeChat.reply}</div>}
        </div>
      )}
      {realtimeChat?.searchState === "searching" && <p className="muted small" role="status">正在联网检索…</p>}
      {realtimeChat?.searchState === "failed" && realtimeChat.searchError !== realtimeChat.error && <p className="muted small" role="status">{realtimeChat.searchError}</p>}
      {realtimeChat?.searchSources?.length > 0 && (
        <DisclosurePanel summary={`联网来源（${realtimeChat.searchSources.length}）${realtimeChat.searchProvider ? ` · ${realtimeChat.searchProvider}` : ""}`}>
          <ul>
            {realtimeChat.searchSources.map(source => (
              <li key={source.url}>
                <a href={source.url} target="_blank" rel="noopener noreferrer">{source.title}</a>
                {source.publishedAt && <span className="muted small"> · {source.publishedAt.slice(0, 10)}</span>}
              </li>
            ))}
          </ul>
          {realtimeChat.searchRetrievedAt && <p className="muted small">查询时间 {new Date(realtimeChat.searchRetrievedAt).toLocaleString()}</p>}
        </DisclosurePanel>
      )}
      {(pendingStop || releasedLocally) && <p className="usage-help" role="alert">
        {releasedLocally ? "已释放本地会话，设备停止仍未确认。" : "尚未收到完整的停止确认。"}
        请检查设备是否仍在收音。如仍在收音，请断电重启设备。
        {pendingStop && "释放本地会话只解除客户端占用，无法确认设备已停麦。"}
      </p>}
      {error && error !== "设备停止尚未确认。" && <div role={recovering ? "status" : "alert"} className={recovering ? "usage-help" : "message-banner message-banner--error"}>{recovering ? "" : "实时对话失败："}{error}</div>}
      <DisclosurePanel summary="问题排查与日志"><p>遇到问题时，可提供报错信息及诊断日志。日志位于应用数据目录 / logs / realtime-chat.jsonl，不记录录音与完整对话。</p></DisclosurePanel>
      {!active && realtimeChat?.reason && realtimeChat.reason !== "ui" && (
        <div className="muted small">上次结束：{realtimeChat.reason === "idle" ? "60 秒无人说话" : realtimeChat.reason === "key" ? "按键结束" : realtimeChat.reason}</div>
      )}
      <div className="realtime-chat-panel__actions">
        {pendingStop ? <>
          <button type="button" className="btn-secondary btn-sm" disabled={busy}
            onClick={() => handleStop("recheck_stop")}>{busy ? "处理中…" : "重新检查"}</button>
          {sessionId && (dismissTarget === sessionId ? <>
            <button type="button" className="btn-secondary btn-sm" disabled={busy}
              onClick={() => setDismissTarget("")}>取消</button>
            <button type="button" className="btn-secondary btn-sm" disabled={busy}
              onClick={() => handleStop("dismiss_unconfirmed")}>确认仅释放本地会话</button>
          </> : <button type="button" className="btn-secondary btn-sm" disabled={busy}
            onClick={() => setDismissTarget(sessionId)}>释放本地会话</button>)}
        </> : active ? (
          <button type="button" className="btn-secondary btn-sm" onClick={() => handleStop("ui")} disabled={busy || state === "stopping"}>
            {busy ? <Loader size={14} className="spin" /> : <Square size={14} />} 结束聊天
          </button>
        ) : (
          <button
            type="button"
            className="btn-primary btn-sm"
            onClick={handleStart}
            disabled={busy || Boolean(readiness)}
            title={readiness?.message || "请先回到设备宠物主页，再开始聊天"}
          >
            {busy ? <Loader size={14} className="spin" /> : <Mic size={14} />} 开始聊天
          </button>
        )}
      </div>
    </div>
  );
}
