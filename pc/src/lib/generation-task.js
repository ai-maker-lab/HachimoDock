/**
 * [Input] Wizard hands off `{ imageFile, providerConfig, ... }`; UI subscribes to state.
 * [Output] Module-level singleton that owns the current custom avatar-generation run so it
 *   survives navigation, snapshots reference images before cloud work, distinguishes moderation and skipped actions,
 *   identifies unavailable models by request stage and actual model ID,
 *   replaces conversion progress with a truthful terminal summary, and guards
 *   local conversion recovery, per-action version conflicts and terminal-result acknowledgement by completion epoch. Paid motion repairs
 *   must match the confirmed task and exact set of rejected actions. Only new,
 *   explicitly opted-in automatic jobs can prepare images during the trial.
 *          Local activity records use bounded failure categories and track concurrent action stages separately.
 *          Recovery prioritizes local writes and requires the same credential revisions for automatic receipt reads.
 * [Pos] lib node in pc/src/lib
 * [Sync] If this file changes, update this header and any UI component subscribing
 *   via `subscribeGenerationTask` (currently App.jsx + AppearanceGallery.jsx).
 */

import { CUSTOM_GENERATION_FAMILIES } from "./avatar-pipeline/families.js";
import { buildImagePayload } from "./avatar-pipeline/image.js";
import { normalizeGenerationErrorMessage } from "./generation-issue.js";
export { normalizeGenerationErrorMessage };
import { getAppearance, replaceFamilyVideo, saveAppearance, prepareSavedAppearance } from "./appearance-store.js";
import { reserveAppearance } from "./appearance-jobs.js";
import { motionRepairFamilies, reserveClipRepair } from "./avatar-pipeline/motion-recovery.js";
import { recordDiagnostic } from "./avatar-pipeline/diagnostics.js";
import { createGenerationActivity } from "./generation-activity.js";
import { generationAccount, hasLocalWriteback, loadGenerationSession, saveGenerationSession, beginGenerationSession, publicGenerationConfig, resumeGenerationImageEdit, rejectedStartFrames, unknownStartFrames, generationSessionNeedsProtection, summarizeGenerationSession, canAutoResume } from "./avatar-pipeline/session.js";
import { loadProviderConfig, loadArkImageConfig } from "./avatar-pipeline/provider-config.js";

/**
 * @typedef {"idle" | "running" | "paused" | "completed" | "failed"} TaskStatus
 *
 * @typedef {{
 *   status: TaskStatus,
 *   appearanceName: string,
 *   appearanceId: string,
 *   progress: object | null,
 *   error: string,
 *   startedAt: number,
 *   // Bumped each time we transition into a terminal state so UI can tell
 *   // a fresh completion apart from a lingering already-shown one.
 *   completionEpoch: number,
 * }} GenerationTaskState
 */

/** @type {GenerationTaskState} */
let state = {
  status: "idle",
  appearanceName: "",
  appearanceId: "",
  progress: null,
  error: "",
  startedAt: 0,
  stageStartedAt: 0,
  recoveryReadError: "",
  completionEpoch: 0,
};

/** @type {AbortController | null} */
let activeController = null;
let gateResolve = null;
let initialization = null;
let resumeTimer = null;
// Reserve checkpoint transitions before their first await, including writes.
let sessionTransitionPending = false;
// Never restart unsubmitted work just because the WebView was recreated.
// A pending receipt can predate the network retry flag (e.g. a crash after POST).
function hasStartupWork(session) {
  if (!session.id) return false;
  if (session.appearanceId && session.phase === "converting") return true;
  if (hasLocalWriteback(session)) return true;
  return session.referenceApproved && session.reference?.bytes?.byteLength &&
    session.manifest?.entries?.some(({ family }) => {
      const action = session.actions?.[family];
      return action?.taskId && !action.failed && !action.videoBytes?.byteLength;
    });
}

function scheduleResume(session, startupRecovery = false) {
  clearTimeout(resumeTimer);
  if (!canAutoResume(session) || (startupRecovery && !hasStartupWork(session))) return;
  const id=session.id;
  resumeTimer=setTimeout(async()=>{
    try {
      await resumeGenerationTask("current", { automaticResume: true, startupRecovery, expectedId: id });
    }catch(error){console.warn('generation automatic recovery stopped',error.message);}
  },30000*Math.pow(2,session.autoResumes||0));
}

export function confirmGenerationStage() { gateResolve?.(); }

async function awaitPreview(kind, bytes, mime, message, signal) {
  if (signal.aborted) throw new DOMException("aborted", "AbortError");
  const url = URL.createObjectURL(new Blob([bytes], { type: mime }));
  setState({ awaiting: { kind, url, message } });
  try {
    await new Promise((resolve, reject) => {
      const aborted = () => { gateResolve = null; reject(new DOMException("aborted", "AbortError")); };
      gateResolve = () => { signal.removeEventListener("abort", aborted); gateResolve = null; resolve(); };
      signal.addEventListener("abort", aborted, { once: true });
    });
  } finally { URL.revokeObjectURL(url); setState({ awaiting: null }); }
}

export function initializeGenerationRecovery() {
  if (initialization) return initialization;
  const retryingRead = Boolean(state.recoveryReadError);
  initialization = loadGenerationSession("current", { metadataOnly: true }).then(session => {
    if (state.recoveryReadError) setState({ recoveryReadError: "" });
    if (session && !session.finished && !session.dismissed && state.status === "idle") {
      const summary = summarizeGenerationSession(session);
      if (summary.manualNotice && !session.conflictFamily && session.phase !== "conversion_failed") return;
      setState({ status: summary.status, recoveryLabel: summary.label, resumable: true,
        automatic: session.automatic === true,
        appearanceName: session.appearanceName, startedAt: session.createdAt || 0,
        appearanceId: session.appearanceId || "", error: session.conversionError || "",
        progress: { ...summary, stage: session.phase || "paused", message: summary.providerNotice || `${summary.localInspectionNotice || summary.label}。已保存 ${summary.completed}/${summary.total} 段。恢复复用原参考图及已有结果，不会自动重发结果未知的请求。${session.skipProcessing ? "此旧任务使用原图，恢复不会重新去背景；需要清理背景请另建任务，已有视频保留。" : ""}` } });
      // A read retry only restores the card. The user can explicitly resume
      // even if the original task had enabled automatic generation.
      if (!retryingRead) scheduleResume(session, true);
    }
  }).catch(error => {
    initialization = null;
    if (state.status === "idle") {
      setState({ recoveryReadError: error?.message || "暂时无法读取本地任务记录" });
    }
  });
  return initialization;
}

export async function resumeGenerationTask(key = "current", { automaticResume = false, startupRecovery = false, regenerateRejected = false, repairMotion = false, expectedMotionFamilies, expectedId, confirmUnknownFrames, confirmAccount, conflictChoice } = {}) {
  if (isGenerationRunning() || sessionTransitionPending) return;
  sessionTransitionPending = true;
  let restoredInput;
  try {
    const session = await loadGenerationSession(key);
    if (!session || session.finished || session.dismissed) return;
    if (expectedId && expectedId !== session.id) throw new Error("任务已变更，请刷新后重试。");
    if (automaticResume && (!canAutoResume(session) || (startupRecovery && !hasStartupWork(session)))) return;
    if (conflictChoice || session.conflictFamily) {
      const family = session.conflictFamily;
      if (!family || conflictChoice?.family !== family || !expectedId || automaticResume ||
          !session.actions?.[family]?.videoBytes?.byteLength) throw new Error("动作已变更，请刷新后重新选择。");
      const live = await getAppearance(session.appearanceId);
      const expected = live.families.find(row => row.family === family)?.videoPath;
      if (!expected) throw new Error("当前动作已变更，请刷新后重试。");
      if (conflictChoice.useGenerated && !conflictChoice.confirm?.()) return;
      restoredInput = { conflict: { family, expected, useGenerated: conflictChoice.useGenerated === true } };
    } else if (session.appearanceId && ["converting", "conversion_failed"].includes(session.phase)) {
      restoredInput = { automaticResume, startupRecovery };
    }
    if (!restoredInput && !repairMotion && !regenerateRejected && hasLocalWriteback(session)) {
      restoredInput = { localWritebackOnly: true, automaticResume, startupRecovery, providerConfig: session.config || {} };
    }
    if (restoredInput) {
      // No credentials, provider configuration or image processing are needed for local recovery.
      Object.assign(restoredInput, { session, restoreArchived: key !== "current",
        appearanceName: session.appearanceName, manualReview: !session.automatic });
    } else {
      if (!["volcengine", "kling"].includes(session.config?.provider)) throw new Error("自定义接口任务暂不支持跨重启恢复，避免将旧任务发送到不同服务；请在原服务核对结果。");
      const motionFamilies = repairMotion ? motionRepairFamilies(session) : null;
      if (repairMotion && (automaticResume || regenerateRejected || !expectedId ||
          !motionFamilies.length || !Array.isArray(expectedMotionFamilies) ||
          expectedMotionFamilies.length !== motionFamilies.length ||
          motionFamilies.some((id, index) => id !== expectedMotionFamilies[index]))) {
        throw new Error("待补做的动作已变化，请刷新后重新确认。");
      }
      const repairFamilies = regenerateRejected ? rejectedStartFrames(session) : null;
      if (regenerateRejected && !repairFamilies.length) throw new Error("没有可重做的首帧。");
      const unknownFrames = automaticResume || regenerateRejected || repairMotion ? [] : unknownStartFrames(session);
      if (session.phase === "partial" && !repairMotion && !regenerateRejected && !unknownFrames.length) {
        const { manualNotice } = summarizeGenerationSession(session);
        if (manualNotice) throw new Error(manualNotice);
      }
      const provider = session.config.provider;
      const saved = loadProviderConfig(provider);
      if (saved.storageError) throw new Error("请先重新读取生成配置，再继续任务。");
      const imageEdit = resumeGenerationImageEdit(session, loadArkImageConfig());
      if (unknownFrames.length && !confirmUnknownFrames?.(unknownFrames.length)) return;
      const providerConfig = { ...saved, ...session.config, imageEdit };
      const account = generationAccount(providerConfig, session.skipProcessing);
      if (!account || session.account !== account) {
        const issue = "任务与当前生成账号不一致，或旧记录缺少账号信息。自动恢复已暂停，已有素材及回执均已保留。";
        if (automaticResume) {
          setState({ status: "paused", resumable: true, recoveryLabel: "待核对生成账号",
            progress: { ...state.progress, message: issue } });
          return;
        }
        if (!account) throw new Error("请先在模型配置中保存原生成账号及需要的图片服务凭据。");
        if (!confirmAccount) throw new Error(issue);
        if (!confirmAccount(issue)) return;
        session.account = account;
      }
      const pollPendingOnly = automaticResume || startupRecovery || (session.phase === "waiting_network" && session.trialApproved === true);
      restoredInput = { imageFile: session.imageFile, repairFamilies, motionFamilies, pollPendingOnly, appearanceName: session.appearanceName,
        personality: session.personality, styleDescription: session.styleDescription || '', skipProcessing: session.skipProcessing, session, restoreArchived: key !== "current",
        manualReview: session.automatic !== true,
        retryReview: !automaticResume,
        automaticResume, startupRecovery,
        confirmedUnknownFrames: unknownFrames,
        providerConfig,
      };
    }
  } finally {
    sessionTransitionPending = false;
  }
  // No await between releasing the reservation and claiming the running state.
  if (restoredInput) startGenerationTask(restoredInput);
}

export async function dismissGenerationSession() {
  if (isGenerationRunning() || sessionTransitionPending) return;
  sessionTransitionPending = true;
  clearTimeout(resumeTimer);
  try {
    const session = await loadGenerationSession();
    if (session) { session.dismissed = true; await saveGenerationSession(session); }
    setState({ status: "idle", collapsedStatus: "", resumable: false, progress: null, error: "" });
  } finally {
    sessionTransitionPending = false;
  }
}

/** @type {Set<(s: GenerationTaskState) => void>} */
const listeners = new Set();

function notify() {
  for (const fn of listeners) {
    try {
      fn(state);
    } catch (err) {
      // A subscriber blowing up should not stop the others from updating.
      console.error("generation-task subscriber error:", err);
    }
  }
}

function setState(patch) {
  const now = Date.now();
  const oldStage = state.progress?.stage;
  const nextStage = patch.progress?.stage;
  if (state.status === "running" && oldStage && ((nextStage && nextStage !== oldStage) || (patch.status && patch.status !== "running"))) {
    recordDiagnostic({ timestampMs: now, stage: oldStage, phase: "stage", elapsedMs: now - state.stageStartedAt, outcome: patch.status === "failed" ? "failed" : "stage" });
  }
  if (nextStage && (nextStage !== oldStage || patch.status === "running")) patch = { ...patch, stageStartedAt: now };
  state = { ...state, ...patch };
  notify();
}

export function getGenerationTask() {
  return state;
}

export function subscribeGenerationTask(fn) {
  listeners.add(fn);
  fn(state);
  return () => listeners.delete(fn);
}

export function isGenerationRunning() {
  return state.status === "running";
}

export function abortGenerationTask() {
  if (activeController) activeController.abort();
}

/**
 * Clear a terminal (completed / failed) state back to idle. Safe to call from
 * a toast dismiss handler. No-op while a run is still in progress.
 */
export function showSavedGenerationTask() {
  if (state.status !== "idle" || !state.collapsedStatus) return;
  setState({ status: state.collapsedStatus, collapsedStatus: "" });
}

export function acknowledgeGenerationTask(expectedCompletionEpoch = null) {
  const matchesExpectedRun =
    expectedCompletionEpoch === null || state.completionEpoch === expectedCompletionEpoch;
  if (matchesExpectedRun && ["completed", "failed", "paused"].includes(state.status)) {
    setState({
      status: "idle",
      collapsedStatus: state.resumable ? state.status : "",
      progress: state.resumable ? state.progress : null,
      error: state.resumable ? state.error : "",
      // Keep appearanceId for the toast's "查看" handler that fires right after
      // ack; that handler reads it before the next state mutation clobbers it.
    });
  }
}

/**
 * Kick off a generation run. Returns immediately; observe progress / completion
 * through `subscribeGenerationTask`.
 *
 * Throws synchronously if a run is already in progress — single-task model.
 */
export function startGenerationTask(input) {
  if (state.status === "running") {
    throw new Error("已有生成任务在进行中，请等待完成后再开始新的生成。");
  }

  if (sessionTransitionPending) {
    throw new Error("任务记录正在更新，请稍候再开始新的生成。");
  }
  const runId = input.session?.id || crypto.randomUUID();
  const lease = reserveAppearance(input.session?.appearanceId || runId, "generation");
  activeController = new AbortController();
  const activity = createGenerationActivity();
  clearTimeout(resumeTimer);
  setState({
    status: "running",
    recoveryReadError: "",
    appearanceName: input.appearanceName?.trim() || "未命名形象",
    appearanceId: input.session?.appearanceId || "",
    collapsedStatus: "",
    error: "",
    resumable: false,
    recoveryLabel: "",
    automatic: input.manualReview !== true,
    startedAt: Date.now(),
    progress: {
      stage: "validating",
      completed: 0,
      total: CUSTOM_GENERATION_FAMILIES.length,
      families: Object.fromEntries(CUSTOM_GENERATION_FAMILIES.map((f) => [f.family, { status: "pending" }])),
      message: "正在检查模型配置…",
    },
  });

  // Don't `await` — fire-and-forget. Errors are funneled into state.
  void runTask(input, runId, activity).catch((err) => {
    activity.finish({ error: err, cancelled: activeController?.signal.aborted });
    activeController = null;
    const cancelled = err?.name === "AbortError";
    setState({
      status: "failed",
      progress: null,
      error: cancelled ? "生成已停止。" : normalizeGenerationErrorMessage(err),
      completionEpoch: state.completionEpoch + 1,
    });
  }).finally(() => { activity.finish(); lease.release(); });
}

function compactText(value) {
  return String(value || "").replace(/[ \t]+/g, " ").replace(/\n{3,}/g, "\n\n").trim();
}

function truncateMessage(message, limit = 700) {
  const text = compactText(message);
  return text.length > limit ? `${text.slice(0, limit)}...` : text;
}

function diagnosticLine(message) {
  const text = String(message || "");
  const summary = text.split("\nVolcano payload summary:")[1];
  if (summary) return `诊断摘要：${truncateMessage(summary, 500)}`;
  return "";
}

export function summarizeFamilyFailures(families) {
  const failedFamilies = families.filter((family) => !family.ok && family.error);
  if (!failedFamilies.length) return "";

  const groups = new Map();
  for (const family of failedFamilies) {
    const message = normalizeGenerationErrorMessage(family.error);
    const key = message.replace(/Request id:\s*\S+/gi, "Request id:<redacted>");
    const current = groups.get(key) || { message, families: [], diagnostic: "" };
    current.families.push(family.family);
    if (!current.diagnostic) current.diagnostic = diagnosticLine(family.error);
    groups.set(key, current);
  }

  const unique = Array.from(groups.values());
  if (unique.length === 1) {
    const [item] = unique;
    const lines = [`失败原因：${item.message}`, `影响动作：${item.families.join("、")}`];
    const skipped = failedFamilies.filter((family) => family.skipped).length;
    if (skipped) lines.push(`已停止提交剩余 ${skipped} 个动作（共用参考图未通过审核）；已完成的结果保留。`);
    if (item.diagnostic) lines.push(item.diagnostic);
    return `\n${lines.join("\n")}`;
  }

  const failures = unique.slice(0, 3).map((item) => {
    const familyLabel = item.families.slice(0, 3).join("、");
    return `${familyLabel}: ${truncateMessage(item.message, 420)}`;
  });
  return failures.length ? `\n失败详情：\n${failures.join("\n")}` : "";
}

export function buildAllFamiliesFailedMessage(families) {
  return `生成失败：所有动作都没有生成成功。${summarizeFamilyFailures(families)}`;
}

function moveManualResultToHistory(session) {
  if (!summarizeGenerationSession(session).manualNotice) return false;
  setState({ status: "idle", resumable: false, progress: null, error: "",
    appearanceId: session.appearanceId, completionEpoch: state.completionEpoch + 1 });
  return true;
}

async function runTask(input, runId, activity = createGenerationActivity()) {
  const {
    appearanceName,
    personality,
    providerConfig,
    // Forwarded to runAvatarPipeline so the wizard's "remove background"
    // toggle still controls image preprocessing now that the runner lives
    // outside the component.
    skipProcessing,
  } = input;
  const converting = input.session?.appearanceId &&
    (input.conflict || ["converting", "conversion_failed"].includes(input.session.phase));
  let original = input.session?.original;
  let imageFile;
  if (!converting && !input.localWritebackOnly) {
    // Picker files can become unreadable even while the File object remains alive.
    if (!original?.bytes?.byteLength && input.imageFile) {
      original = await buildImagePayload(input.imageFile).catch(() => null);
    }
    activeController.signal.throwIfAborted();
    if (original?.bytes?.byteLength) {
      imageFile = new File([original.bytes], original.filename || "reference.png", { type: original.mime || "image/png" });
    } else if (!input.session?.referenceApproved || !input.session.reference?.bytes?.byteLength) {
      throw new Error(input.session
        ? "旧任务的原始参考图已无法读取，已有结果仍保留。请重新选择图片并新建任务。"
        : "选中的参考图已无法读取，请重新选择图片。此次生成尚未提交付费请求。");
    }
  }

  // Keep recovery, progress and cancellation available at startup. Only load
  // the model runner before a run, before the first checkpoint can be changed.
  const { resolveThinkingModelName, runAvatarPipeline } = converting
    ? {} : await import("./avatar-pipeline/run.js");
  activeController.signal.throwIfAborted();

  // Incremental persistence mirrors the previous in-wizard behaviour: create
  // the appearance record on the first successful family, then append each
  // subsequent one. Keeps earlier successes safe even if the run is aborted
  // or the final family stalls in the provider's queue.
  const session = input.session || {
    id: runId || crypto.randomUUID(),
    // Whole-set generation always begins with a new, empty appearance.
    videoVersions: Object.fromEntries(CUSTOM_GENERATION_FAMILIES.map(({ family }) => [family, ""])),
    config: publicGenerationConfig(providerConfig),
    account: generationAccount(providerConfig, skipProcessing),
    appearanceName, personality, styleDescription: input.styleDescription || '', skipProcessing, actions: {}, createdAt: Date.now(),
    distinctStartFrames: !skipProcessing && providerConfig.provider==='volcengine',
    motionReviewEnabled: !skipProcessing && providerConfig.provider === 'volcengine' && input.manualReview !== true,
    prepareDuringTrial: input.prepareDuringTrial === true && !skipProcessing &&
      providerConfig.provider === 'volcengine' && input.manualReview !== true,
    autoRepairMotion: input.autoRepairMotion === true && !skipProcessing &&
      providerConfig.provider === 'volcengine' && input.manualReview !== true,
    autoCorrectStartFrames: !skipProcessing && providerConfig.provider === 'volcengine' && input.manualReview !== true,
    ...(input.referencePreview?.bytes?.byteLength && !skipProcessing ? {reference:input.referencePreview} : {}),
    automatic: input.manualReview !== true,
  };
  if (original?.bytes?.byteLength) session.original = original;
  if (!converting) delete session.imageFile;
  session.dismissed = false;
  session.pausedByUser = false;
  if (input.automaticResume) session.autoResumes = (session.autoResumes || 0) + 1;
  if (input.retryReview && summarizeGenerationSession(session).motionResume) session.motionReviewEnabled = true;
  if (input.motionFamilies?.length) {
    for (const family of input.motionFamilies) session.actions[family] = reserveClipRepair(session.actions[family]);
    // A failed trial has no siblings yet. Let the normal trial gate launch
    // them after acceptance. Later repairs may only submit the confirmed set.
    if (session.trialApproved) session.frameRepair = { motion: true, families: input.motionFamilies };
    else delete session.frameRepair;
  }
  if (input.repairFamilies) session.frameRepair = { families: input.repairFamilies, started: {} };
  if (input.session && !input.restoreArchived) await saveGenerationSession(session);
  else await beginGenerationSession(session);
  let savedId = session.appearanceId || "";
  session.videoVersions ||= {};
  const rememberVideo = (saved, id) => {
    const path = saved?.families?.find(row => row.family === id)?.videoPath;
    if (path) session.videoVersions[id] = path;
  };
  const onFamilyDone = async ({ persona, manifest, imagePayload, originalImagePayload, family }) => {
    if (!savedId) {
      const initialFamilies = manifest.entries.map((entry) =>
        entry.family === family.family
          ? {
              family: family.family,
              ok: true,
              prompt: family.prompt,
              videoBytes: family.videoBytes,
              taskId: family.taskId,
              videoUrl: family.videoUrl,
            }
          : { family: entry.family, ok: false, prompt: entry.prompt, error: "pending" },
      );
      const saved = await saveAppearance({
        appearanceId: session.id,
        appearanceName,
        personality,
        provider: providerConfig.provider,
        model: providerConfig.model,
        baseUrl: providerConfig.baseUrl,
        thinkingModel: resolveThinkingModelName(providerConfig),
        persona,
        imagePayload,
        originalImagePayload,
        families: initialFamilies,
        deferPreparation: true,
      });
      savedId = saved.id;
      rememberVideo(saved, family.family);
      session.appearanceId = savedId;
      await saveGenerationSession(session);
      setState({ appearanceId: savedId });
    } else {
      const id = family.family;
      try {
        const updated = await replaceFamilyVideo({
          appearanceId: savedId, family: id, videoBytes: family.videoBytes, taskId: family.taskId,
          videoUrl: family.videoUrl, prompt: family.prompt, deferPreparation: true,
          // A legacy session missing its baseline can safely fill only an empty slot.
          expectedVideoPath: session.videoVersions[id] ?? "",
        });
        rememberVideo(updated, id);
      } catch (error) {
        if (error?.code === "APPEARANCE_EDIT_CONFLICT") {
          // Several in-flight actions can finish before the worker pool stops.
          // Preserve each distinct conflict and resolve them in arrival order.
          if (!session.conflictFamily) session.conflictFamily = id;
          else if (session.conflictFamily !== id && !session.remainingConflicts?.includes(id)) {
            (session.remainingConflicts ||= []).push(id);
          }
          session.actions[id].savedToAppearance = false;
        }
        throw error;
      }
    }
  };

  const convert = async () => {
    activity.stage("converting");
    session.phase = "converting";
    delete session.conversionError;
    await saveGenerationSession(session);
    setState({ progress: { ...summarizeGenerationSession(session), stage: "saving", message: "动画已保存，正在准备设备格式…" } });
    await prepareSavedAppearance(savedId);
    const waiting = Object.values(session.actions).some(a => a.deferred && a.taskId && !a.videoBytes);
    session.finished = !waiting && !!session.allVideosReady;
    session.phase = waiting ? "waiting_network" : session.finished ? "completed" : "partial";
    await saveGenerationSession(session);
    activity.finish({ partial: !session.finished });
    if (session.phase === "partial" && moveManualResultToHistory(session)) return;
    const summary = summarizeGenerationSession(session);
    const waitingMessage = summary.providerNotice || (canAutoResume(session)
      ? "已有动画和设备格式已保存，稍后自动查询剩余结果。"
      : "已有动画和设备格式已保存，请手动恢复查询剩余结果。");
    setState({
      status: waiting ? "paused" : "completed", recoveryLabel: summary.providerNotice || (waiting ? "等待网络恢复" : ""),
      progress: { ...summary, stage: waiting ? "waiting_network" : "completed",
        message: session.finished ? "整套动画和设备格式已准备完成。" : waiting ? waitingMessage : "已生成部分和设备格式已保存，可继续恢复剩余动作。" },
      error: "", resumable: !session.finished, appearanceId: savedId, completionEpoch: state.completionEpoch + 1,
    });
    if (waiting) scheduleResume(session, input.startupRecovery);
  };

  try {
    if (input.conflict || input.localWritebackOnly) activity.stage("saving");
    if (input.conflict) {
      const { family, expected, useGenerated } = input.conflict;
      const action = session.actions[family];
      session.videoVersions[family] = expected;
      if (useGenerated) await onFamilyDone({ family: { ...action, family } });
      action.savedToAppearance = true;
      if (session.remainingConflicts?.length) {
        session.conflictFamily = session.remainingConflicts.shift();
        await saveGenerationSession(session);
        const summary = summarizeGenerationSession(session);
        activity.finish({ conflict: true });
        setState({ status: "paused", resumable: true, appearanceId: savedId, error: "",
          recoveryLabel: summary.label, progress: { ...summary, stage: "paused", message: summary.label } });
        return;
      }
      delete session.remainingConflicts;
      delete session.conflictFamily;
      session.allVideosReady = session.manifest.entries.every(row => session.actions[row.family]?.savedToAppearance);
    }
    if (converting) return await convert();
    const result = await runAvatarPipeline({
      styleDescription:session.styleDescription || '',
      distinctStartFrames:session.distinctStartFrames === true,
      imageFile,
      appearanceName,
      personality,
      providerConfig,
      skipProcessing,
      signal: activeController.signal,
      onProgress: (p) => {
        activity.progress(p, session.actions, session.conflictFamily);
        setState({ progress: p });
      },
      onFamilyDone,
      session,
      checkpoint: saveGenerationSession,
      automatic: session.automatic,
      pollPendingOnly: input.pollPendingOnly === true,
      localWritebackOnly: input.localWritebackOnly === true,
      retryReview: input.retryReview === true,
      confirmedUnknownFrames: input.confirmedUnknownFrames,
      confirmReference: session.automatic ? undefined : (reference) => {
        activity.stage("reference_review");
        return awaitPreview("reference", reference.bytes, reference.mime,
          skipProcessing ? "当前直接使用原图，请确认主体、背景和杂物均符合预期。确认后生成提示词和一段试片。"
            : "请确认原人物或角色全身和随身物件完整，主体自身的手脚保留，无关背景、旁人和杂物已移除，背景为纯黑色。不符合时请取消，不继续生成视频。", activeController.signal);
      },
      confirmTrial: session.automatic ? undefined : (family, remaining) => {
        activity.stage("trial_review");
        return awaitPreview("trial", family.videoBytes, "video/mp4",
          `请检查角色、动作和首尾衔接。确认后才继续生成剩余 ${remaining} 段（会产生费用）。`, activeController.signal);
      },
    });
    const successes = result.families.filter((f) => f.ok).length;
    if (!successes && result.families.some(f => f.reviewPending)) {
      session.phase = "pending_review";
      await saveGenerationSession(session);
      activity.finish({ partial: true });
      setState({ status: "paused", resumable: true, recoveryLabel: "已下载，待检查",
        progress: { ...summarizeGenerationSession(session), stage: "paused",
          message: "已按原回执下载视频，尚未发起付费检查。确认恢复后再检查并继续生成。" } });
      return;
    }
    if (successes === 0) {
      throw new Error(buildAllFamiliesFailedMessage(result.families));
    }
    if (!savedId) {
      activity.stage("saving");
      // Fallback path — `onFamilyDone` should already have saved, but keep
      // this so we never silently lose a successful run.
      const saved = await saveAppearance({
        appearanceId: session.id,
        appearanceName,
        personality,
        provider: providerConfig.provider,
        model: providerConfig.model,
        baseUrl: providerConfig.baseUrl,
        thinkingModel: resolveThinkingModelName(providerConfig),
        persona: result.persona,
        imagePayload: result.imagePayload,
        families: result.families,
        deferPreparation: true,
      });
      savedId = saved.id;
      session.appearanceId = savedId;
    }
    session.allVideosReady = result.families.every(f => f.ok);
    // Limit paid repairs to this request. A deferred sibling outside the
    // selection must not lock regular recovery out of polling its own task.
    if (session.frameRepair && !session.frameRepair.families.some(id => session.actions[id]?.deferred)) {
      delete session.frameRepair;
    }
    await convert();
  } catch (err) {
    const isAbort = err?.name === "AbortError" || /aborted/i.test(String(err?.message || ""));
    activity.finish({ error: err, cancelled: isAbort, conflict: !!session.conflictFamily });
    session.pausedByUser=isAbort;
    const deferred=Object.values(session.actions||{}).some(a=>a.deferred);
    if (session.conflictFamily) {
      session.phase = "failed";
      err = new Error("动作已被修改，当前视频和生成结果均已保留。请选择要使用的版本。");
    } else if (!isAbort && session.phase === "converting") {
      session.phase = "conversion_failed";
      session.conversionError = normalizeGenerationErrorMessage(err) || "设备格式转换失败，请重新准备。";
    } else if (!isAbort) session.phase = deferred ? "waiting_network" : "failed";
    const protectedWork = generationSessionNeedsProtection(session);
    if (err?.code === 'PROMPT_OUTPUT_INVALID') err.message += ' 点击恢复可单独重新生成提示词（会产生费用），不重复处理参考图。';
    if (!protectedWork) {
      session.dismissed = true;
      session.terminalFailure = true;
    }
    await saveGenerationSession(session);
    scheduleResume(session, input.startupRecovery);
    setState({ resumable: protectedWork, progress: { ...state.progress,
      ...summarizeGenerationSession(session), message: normalizeGenerationErrorMessage(err) || '生成暂停，已有成果保留' } });
    if (isAbort && savedId) {
      // Partial run that the user cancelled — surface what was persisted.
      setState({
        status: "completed",
        appearanceId: savedId,
        completionEpoch: state.completionEpoch + 1,
      });
      return;
    }
    if (isAbort) {
      // Cancelled before anything saved — just go back to idle.
      setState({ status: "failed", progress: protectedWork ? state.progress : null, error: protectedWork
        ? "生成已停止，已提交任务进度已保留，可恢复。"
        : "生成已停止，尚未提交视频任务，可以直接新建。" });
      return;
    }
    if (session.phase === "waiting_network") {
      const notice = state.progress.providerNotice;
      setState({ status: "paused", recoveryLabel: notice || "等待网络恢复", error: "", appearanceId: savedId,
        progress: { ...state.progress, message: notice || (canAutoResume(session)
          ? "暂时无法取得云端结果，稍后自动继续查询。"
          : "暂时无法取得云端结果，请手动恢复查询。") } });
      return;
    }
    if (savedId) {
      // Pipeline failed late but earlier families landed: surface them.
      setState({
        status: "failed",
        error: normalizeGenerationErrorMessage(err),
        appearanceId: savedId,
        completionEpoch: state.completionEpoch + 1,
      });
      return;
    }
    setState({
      status: "failed",
      error: normalizeGenerationErrorMessage(err),
      completionEpoch: state.completionEpoch + 1,
    });
  } finally {
    activeController = null;
  }
}
