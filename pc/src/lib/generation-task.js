

import { CUSTOM_GENERATION_FAMILIES } from "./avatar-pipeline/families.js";
import { buildImagePayload } from "./avatar-pipeline/image.js";
import { normalizeGenerationErrorMessage } from "./generation-issue.js";
export { normalizeGenerationErrorMessage };
import { replaceFamilyVideo, saveAppearance, prepareSavedAppearance } from "./appearance-store.js";
import { assertNoActiveAction } from "./appearance-jobs.js";
import { motionRepairFamilies, reserveClipRepair } from "./avatar-pipeline/motion-recovery.js";
import { recordDiagnostic } from "./avatar-pipeline/diagnostics.js";
import { loadGenerationSession, saveGenerationSession, beginGenerationSession, publicGenerationConfig, resumeGenerationImageEdit, rejectedStartFrames, unknownStartFrames, generationSessionNeedsProtection, summarizeGenerationSession, canAutoResume } from "./avatar-pipeline/session.js";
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
function scheduleResume(session) {
  clearTimeout(resumeTimer);
  if(!canAutoResume(session))return;
  const id=session.id;
  resumeTimer=setTimeout(async()=>{
    try {
      await resumeGenerationTask("current", { automaticResume: true, expectedId: id });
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
  initialization = loadGenerationSession().then(session => {
    if (state.recoveryReadError) setState({ recoveryReadError: "" });
    if (session && !session.finished && !session.dismissed && state.status === "idle") {
      const summary = summarizeGenerationSession(session);
      if (summary.manualNotice) return;
      setState({ status: summary.status, recoveryLabel: summary.label, resumable: true,
        automatic: session.automatic === true,
        appearanceName: session.appearanceName, startedAt: session.createdAt || 0,
        appearanceId: session.appearanceId || "", error: "",
        progress: { ...summary, stage: session.phase || "paused", message: `${summary.localInspectionNotice || summary.label}。已保存 ${summary.completed}/${summary.total} 段。恢复复用原参考图及已有结果，不会自动重发结果未知的请求。${session.skipProcessing ? "此旧任务使用原图，恢复不会重新去背景；需要清理背景请另建任务，已有视频保留。" : ""}` } });
      // A read retry only restores the card. The user can explicitly resume
      // even if the original task had enabled automatic generation.
      if (!retryingRead) scheduleResume(session);
    }
  }).catch(error => {
    initialization = null;
    if (state.status === "idle") {
      setState({ recoveryReadError: error?.message || "暂时无法读取本地任务记录" });
    }
  });
  return initialization;
}

export async function resumeGenerationTask(key = "current", { automaticResume = false, regenerateRejected = false, repairMotion = false, expectedMotionFamilies, expectedId, confirmUnknownFrames } = {}) {
  if (isGenerationRunning() || sessionTransitionPending) return;
  sessionTransitionPending = true;
  let restoredInput;
  try {
    const session = await loadGenerationSession(key);
    if (!session || session.finished || session.dismissed) return;
    if (!["volcengine", "kling"].includes(session.config.provider)) throw new Error("自定义接口任务暂不支持跨重启恢复，避免将旧任务发送到不同服务；请在原服务核对结果。");
    if (expectedId && expectedId !== session.id) throw new Error("任务已变更，请刷新后重试。");
    if (automaticResume && !canAutoResume(session)) return;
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
    const pollPendingOnly = automaticResume && session.phase === "waiting_network" && session.trialApproved === true;
    restoredInput = { imageFile: session.imageFile, repairFamilies, motionFamilies, pollPendingOnly, appearanceName: session.appearanceName,
      personality: session.personality, styleDescription: session.styleDescription || '', skipProcessing: session.skipProcessing, session, restoreArchived: key !== "current",
      manualReview: session.automatic !== true,
      retryReview: !automaticResume,
      automaticResume,
      confirmedUnknownFrames: unknownFrames,
      providerConfig: { ...saved, ...session.config, imageEdit },
    };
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
  if (input.session?.appearanceId) assertNoActiveAction(input.session.appearanceId);
  activeController = new AbortController();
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
  void runTask(input).catch((err) => {
    activeController = null;
    const cancelled = err?.name === "AbortError";
    setState({
      status: "failed",
      progress: null,
      error: cancelled ? "生成已停止。" : normalizeGenerationErrorMessage(err),
      completionEpoch: state.completionEpoch + 1,
    });
  });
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

async function runTask(input) {
  const {
    appearanceName,
    personality,
    providerConfig,
    // Forwarded to runAvatarPipeline so the wizard's "remove background"
    // toggle still controls image preprocessing now that the runner lives
    // outside the component.
    skipProcessing,
  } = input;
  const converting = input.session?.appearanceId && ["converting", "conversion_failed"].includes(input.session.phase);
  let original = input.session?.original;
  let imageFile;
  if (!converting) {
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
    id: crypto.randomUUID(), config: publicGenerationConfig(providerConfig),
    appearanceName, personality, styleDescription: input.styleDescription || '', skipProcessing, actions: {}, createdAt: Date.now(),
    distinctStartFrames: !skipProcessing && providerConfig.provider==='volcengine',
    motionReviewEnabled: !skipProcessing && providerConfig.provider === 'volcengine' && input.manualReview !== true,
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
      session.appearanceId = savedId;
      await saveGenerationSession(session);
      setState({ appearanceId: savedId });
    } else {
      await replaceFamilyVideo({
        appearanceId: savedId,
        family: family.family,
        videoBytes: family.videoBytes,
        taskId: family.taskId,
        videoUrl: family.videoUrl,
        prompt: family.prompt,
        deferPreparation: true,
      });
    }
  };

  try {
    if(converting){
      setState({progress:{...summarizeGenerationSession(session),stage:'saving',message:'复用已保存动画，正在准备设备格式…'}});
      await prepareSavedAppearance(savedId);
      session.phase=session.allVideosReady?'completed':'partial';session.finished=!!session.allVideosReady;
      await saveGenerationSession(session);
      if (!session.finished && moveManualResultToHistory(session)) return;
      setState({status:'completed',resumable:!session.finished,appearanceId:savedId,
        progress:{...summarizeGenerationSession(session),stage:'completed',message:session.finished?'整套动画和设备格式已准备完成。':'已生成部分和设备格式已保存，可继续恢复剩余动作。'},
        completionEpoch:state.completionEpoch+1});return;
    }
    const result = await runAvatarPipeline({
      styleDescription:session.styleDescription || '',
      distinctStartFrames:session.distinctStartFrames === true,
      imageFile,
      appearanceName,
      personality,
      providerConfig,
      skipProcessing,
      signal: activeController.signal,
      onProgress: (p) => setState({ progress: p }),
      onFamilyDone,
      session,
      checkpoint: saveGenerationSession,
      automatic: session.automatic,
      pollPendingOnly: input.pollPendingOnly === true,
      retryReview: input.retryReview === true,
      confirmedUnknownFrames: input.confirmedUnknownFrames,
      confirmReference: session.automatic ? undefined : (reference) => awaitPreview("reference", reference.bytes, reference.mime,
        skipProcessing ? "当前直接使用原图，请确认主体、背景和杂物均符合预期。确认后生成提示词和一段试片。"
          : "请确认原人物或角色全身和随身物件完整，主体自身的手脚保留，无关背景、旁人和杂物已移除，背景为纯黑色。不符合时请取消，不继续生成视频。", activeController.signal),
      confirmTrial: session.automatic ? undefined : (family, remaining) => awaitPreview("trial", family.videoBytes, "video/mp4",
        `请检查角色、动作和首尾衔接。确认后才继续生成剩余 ${remaining} 段（会产生费用）。`, activeController.signal),
    });
    const successes = result.families.filter((f) => f.ok).length;
    if (successes === 0) {
      throw new Error(buildAllFamiliesFailedMessage(result.families));
    }
    if (!savedId) {
      // Fallback path — `onFamilyDone` should already have saved, but keep
      // this so we never silently lose a successful run.
      const saved = await saveAppearance({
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
    session.phase='converting';await saveGenerationSession(session);
    setState({progress:{...state.progress,stage:'saving',message:'动画已保存，正在准备设备格式…'}});
    await prepareSavedAppearance(savedId);
    session.finished = session.allVideosReady;
    session.phase = session.finished ? "completed" : "partial";
    if(Object.values(session.actions).some(a=>a.deferred))session.phase='waiting_network';
    await saveGenerationSession(session);
    if (session.phase === 'partial' && moveManualResultToHistory(session)) return;
    setState({
      status: session.phase==='waiting_network' ? "paused" : "completed",
      recoveryLabel: session.phase==='waiting_network' ? '等待网络恢复' : '',
      progress: {...summarizeGenerationSession(session),stage:session.phase==='waiting_network'?'waiting_network':'completed',
        message:session.finished?'整套动画和设备格式已准备完成。':session.phase==='waiting_network'?'已有动画和设备格式已保存，等待网络恢复后继续。':'已生成部分和设备格式已保存，可继续恢复剩余动作。'},
      resumable: !session.finished,
      appearanceId: savedId,
      completionEpoch: state.completionEpoch + 1,
    });
    scheduleResume(session);
  } catch (err) {
    const isAbort = err?.name === "AbortError" || /aborted/i.test(String(err?.message || ""));
    session.pausedByUser=isAbort;
    const deferred=Object.values(session.actions||{}).some(a=>a.deferred);
    if (!isAbort) session.phase = session.phase==='converting' ? 'conversion_failed' : deferred ? 'waiting_network' : "failed";
    const protectedWork = generationSessionNeedsProtection(session);
    if (err?.code === 'PROMPT_OUTPUT_INVALID') err.message += ' 点击恢复可单独重新生成提示词（会产生费用），不重复处理参考图。';
    if (!protectedWork) {
      session.dismissed = true;
      session.terminalFailure = true;
    }
    await saveGenerationSession(session);
    scheduleResume(session);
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
    if(deferred){setState({status:'paused',recoveryLabel:'等待网络恢复',error:'',appearanceId:savedId,progress:{...state.progress,message:'暂时无法取得云端结果，稍后自动继续查询；不会重新提交已知任务。'}});return;}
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
