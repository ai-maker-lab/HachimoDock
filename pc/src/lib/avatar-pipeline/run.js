

import { normalizeGenerationErrorMessage } from "../generation-issue.js";
import { CUSTOM_GENERATION_FAMILIES, FAMILIES } from "./families.js";
import { buildImagePayload, bytesToDataUrl, uint8ToBase64 } from "./image.js";
import { processImageForPipeline } from "./image-processing.js";
import { resolveGenerationSpeedConfig, THINKING_IMAGE_DIMENSION } from "./pipeline-defaults.js";
import { requireAvailableVideoModel } from "./video-models.js";
import { buildDryRunResponse, buildReferencePromptResponse, normalizeFamilies, normalizePromptResponse } from "./prompts.js";
import { callThinkingModel, parseThinkingModelResponse, DEFAULT_THINKING_MODEL } from "./thinking-model.js";
import { getVolcanoInputImageRejection, runVolcanoFamily } from "./providers/volcano.js";
import { DEFAULT_VOLCANO_IMAGE_MODEL } from "./providers/volcano-image.js";
import { runKlingFamily } from "./providers/kling.js";
import { runCustomFamily } from "./providers/custom.js";
import { assertResumableAction, canSaveCachedClip, serialQueue } from "./session.js";
import { inspectReference, inspectVideo, videoInspectionFailure, checkpointedReview, isRecoverableQueryError } from "./quality.js";
import { ensureActionStartFrame } from "./action-start-frame.js";
import { actionMotionGoal, buildMotionRecoveryPrompt, continueActionPose } from "./action-motion.js";
import { canDriveFromReference, canRepairClip, reserveClipRepair } from "./motion-recovery.js";
import {withSubjectMotionPolicy} from './motion-semantics.js';

function isVolcanoVideoModelName(model) {
  const normalized = String(model || "").trim().toLowerCase();
  return normalized.includes("seedance") || normalized.includes("video");
}

export function resolveThinkingModelName(providerConfig = {}) {
  const model = String(providerConfig.model || "").trim();
  const thinkingModel = String(providerConfig.thinkingModel || "").trim();
  if (providerConfig.provider === "volcengine") {
    if (!thinkingModel || thinkingModel === model || isVolcanoVideoModelName(thinkingModel)) {
      return DEFAULT_THINKING_MODEL;
    }
  }
  return thinkingModel || model || DEFAULT_THINKING_MODEL;
}

function resolveFamilyDefinition(family) {
  if (family && typeof family === "object") return normalizeFamilies([family])[0];
  const familyId = String(family || "").trim();
  const known = FAMILIES.find((item) => item.family === familyId);
  if (!known) throw new Error(`unknown family: ${familyId || "(empty)"}`);
  return normalizeFamilies([known])[0];
}

export function resolveArkBackgroundConfig(providerConfig = {}) {
  const independentConfig = providerConfig.imageEdit || {};
  const selectedProviderKey = providerConfig.provider === "volcengine" ? providerConfig.apiKey : "";
  const apiKey = String(independentConfig.apiKey || selectedProviderKey || "").trim();
  if (!apiKey) return null;
  return {
    apiKey,
    baseUrl: independentConfig.baseUrl || providerConfig.baseUrl,
    model: independentConfig.model || providerConfig.imageModel || DEFAULT_VOLCANO_IMAGE_MODEL,
  };
}

export function buildSingleFamilyManifest({ family, prompt }) {
  const familyDef = resolveFamilyDefinition(family);
  const normalizedPrompt = String(prompt || "").trim();
  if (!normalizedPrompt) throw new Error("单状态重生成需要填写 prompt");
  return {
    manifest_version: 1,
    mode: "single_family_video",
    persona: {},
    entries: [
      {
        ...familyDef,
        prompt: normalizedPrompt,
        variation_notes: "user supplied single-state prompt",
      },
    ],
  };
}

async function buildRuntimeImagePayload({
  imageFile,
  runtimeConfig,
  signal,
  onProgress,
  skipProcessing,
  dryRun,
}) {
  const originalImagePayload = await buildImagePayload(imageFile);
  if (skipProcessing || dryRun) return originalImagePayload;

  const processed = await processImageForPipeline(imageFile, {
    maxDimension: runtimeConfig.imageMaxDimension,
    cloudBackground: resolveArkBackgroundConfig(runtimeConfig.providerConfig),
    signal,
    onProgress,
  });
  const processedMime = "image/png";
  const processedBase64 = uint8ToBase64(processed.processedBytes);
  return {
    bytes: processed.processedBytes,
    mime: processedMime,
    base64: processedBase64,
    dataUrl: `data:${processedMime};base64,${processedBase64}`,
    filename: originalImagePayload.filename,
  };
}

async function runProviderFamily({
  providerConfig,
  prompt,
  imagePayload,
  signal,
  onStage,
}) {
  if (providerConfig.provider === "kling") {
    return runKlingFamily({
      config: providerConfig,
      prompt,
      imageBase64: imagePayload.base64,
      signal,
      onStage,
    });
  }
  if (providerConfig.provider === "custom") {
    return runCustomFamily({
      config: {
        apiKey: providerConfig.apiKey,
        baseUrl: providerConfig.baseUrl,
        model: providerConfig.model,
        advanced: providerConfig.advanced,
      },
      prompt,
      imageDataUrl: imagePayload.dataUrl,
      signal,
      onStage,
    });
  }
  return runVolcanoFamily({
    config: {
      apiKey: providerConfig.apiKey,
      baseUrl: providerConfig.baseUrl,
      model: providerConfig.model,
      duration: providerConfig.duration,
      ratio: providerConfig.ratio,
      resolution: providerConfig.resolution,
      generateAudio: providerConfig.generateAudio,
      watermark: providerConfig.watermark,
      cameraFixed: providerConfig.cameraFixed,
      seed: providerConfig.seed,
    },
    prompt,
    imageDataUrl: imagePayload.dataUrl,
    signal,
    onStage,
  });
}

export async function runSingleFamilyVideo({
  imageFile,
  family,
  prompt,
  providerConfig,
  signal,
  onProgress,
  dryRun = false,
  skipProcessing = false,
}) {
  if (!imageFile) throw new Error("imageFile is required");
  if (!providerConfig) throw new Error("providerConfig is required");
  const manifest = buildSingleFamilyManifest({ family, prompt });
  if (!dryRun) await requireAvailableVideoModel(providerConfig, signal);
  const entry = manifest.entries[0];
  const runtimeConfig = resolveGenerationSpeedConfig(providerConfig);
  const effectiveProviderConfig = runtimeConfig.providerConfig;

  const emit = (patch) => {
    onProgress?.({
      family: entry.family,
      stage: "processing",
      message: "正在使用方舟图片模型处理背景并生成参考帧…",
      ...patch,
    });
  };

  emit({ stage: "processing" });
  const imagePayload = await buildRuntimeImagePayload({
    imageFile,
    runtimeConfig,
    signal,
    skipProcessing,
    dryRun,
    onProgress: (stage, progress) => {
      const labels = {
        cloud_editing: "正在使用方舟图片模型替换背景…",
        cloud_fallback: "方舟背景处理不可用，正在使用原图继续…",
        compositing: "正在生成 4:3 黑底参考图…",
        done: "图片处理完成",
      };
      emit({ stage: "processing", message: labels[stage] || "处理中…", progress });
    },
  });

  emit({ stage: "generating", status: "submitting", message: `正在生成 ${entry.family} 状态视频…` });

  let result;
  if (dryRun) {
    await new Promise((resolve) => setTimeout(resolve, 60));
    result = {
      taskId: `dry-run-${entry.family}`,
      videoBytes: new Uint8Array([0x00, 0x00, 0x00, 0x20, 0x66, 0x74, 0x79, 0x70]),
      videoUrl: "dry-run://placeholder",
      raw: { dry_run: true },
    };
  } else {
    result = await runProviderFamily({
      providerConfig: effectiveProviderConfig,
      prompt: withSubjectMotionPolicy(entry.prompt),
      imagePayload,
      signal,
      onStage: ({ stage, detail }) => {
        const stageLabels = {
          submitting: "正在提交视频生成任务…",
          polling: "正在等待视频生成完成…",
          downloading: "正在下载生成结果…",
          done: "单状态视频生成完成",
        };
        emit({
          stage: "generating",
          status: stage,
          taskId: detail?.taskId,
          message: stageLabels[stage] || "正在生成视频…",
        });
      },
    });
  }

  emit({ stage: "done", status: "done", taskId: result.taskId, message: "单状态视频生成完成" });
  return {
    persona: {},
    manifest,
    imagePayload,
    family: {
      family: entry.family,
      prompt: withSubjectMotionPolicy(entry.prompt),
      ok: true,
      videoBytes: result.videoBytes,
      taskId: result.taskId,
      videoUrl: result.videoUrl,
    },
  };
}

/**
 * @typedef {{
 *   stage: 'processing' | 'thinking' | 'generating' | 'saving' | 'done',
 *   completed: number,
 *   total: number,
 *   families: Record<string, { status: 'pending'|'submitting'|'polling'|'downloading'|'checking'|'saving'|'done'|'failed', error?: string, taskId?: string }>,
 *   message?: string,
 * }} PipelineProgress
 */

function newFamilyState(families) {
  const out = {};
  for (const f of families) out[f.family] = { status: "pending" };
  return out;
}

function setStatus(progress, family, patch) {
  progress.families[family] = { ...progress.families[family], ...patch };
}

function localSaveFailure(error) {
  // Tauri may reject with a string containing the absolute path to the user's library.
  const detail = typeof error === "string" ? error : String(error?.message || "");
  let reason = "暂时无法写入本地形象库";
  if (error?.code === "APPEARANCE_WRITE_DENIED" || /forbidden path/i.test(detail)) reason = "客户端未获准写入动作暂存文件";
  else if (error?.name === "QuotaExceededError" || /\b(?:ENOSPC|EDQUOT)\b|no space left|disk (?:is )?full|not enough space|空间不足/i.test(detail)) {
    reason = "本地存储空间不足，请先释放空间";
  } else if (/\b(?:EACCES|EPERM|EROFS)\b|permission denied|access is denied|operation not permitted|read-only|拒绝访问/i.test(detail)) {
    reason = "客户端没有形象库的写入权限";
  }
  return new Error(`动画已生成但本地保存失败。${reason}。已保留任务缓存，请恢复任务，不要重新生成。`);
}

/**
 * Run the full pipeline.
 *
 * @param {object} args
 * @param {File} args.imageFile         user-uploaded image File
 * @param {string} [args.appearanceName]
 * @param {string} [args.personality]
 * @param {{
 *   provider: 'volcengine'|'kling'|'custom',
 *   apiKey?: string,
 *   baseUrl?: string,
 *   model?: string,
 *   imageEdit?: { apiKey?: string, baseUrl?: string, model?: string }, independent Ark Seedream image-edit config
 *   thinkingModel?: string,              Ark prompt-generation model name
 *   generateAudio?: boolean,
 *   watermark?: boolean,
 *   advanced?: object,
 * }} args.providerConfig
 * @param {AbortSignal} [args.signal]
 * @param {(progress: PipelineProgress) => void} [args.onProgress]
 * @param {(info: {
 *   persona: object,
 *   manifest: object,
 *   imagePayload: { bytes: Uint8Array, mime: string, filename: string },
 *   family: { family: string, prompt: string, ok: true, videoBytes: Uint8Array, videoUrl?: string, taskId?: string },
 * }) => (void | Promise<void>)} [args.onFamilyDone]
 *   Called as soon as each family finishes successfully (before the overall
 *   promise resolves). Used to persist partial results so a stuck final family
 *   doesn't keep earlier successes trapped in memory.
 * @param {boolean} [args.dryRun]
 * @returns {Promise<{
 *   persona: object,
 *   manifest: object,
 *   imagePayload: { bytes: Uint8Array, mime: string, filename: string },
 *   families: Array<{ family: string, prompt: string, ok: boolean, videoBytes?: Uint8Array, error?: string, taskId?: string, videoUrl?: string }>,
 * }>}
 */
export async function runAvatarPipeline({
  imageFile,
  appearanceName = "",
  personality = "",
  providerConfig,
  signal,
  onProgress,
  onFamilyDone,
  dryRun = false,
  skipProcessing = false,
  session = null,
  checkpoint,
  confirmReference,
  confirmTrial,
  familyIds,
  automatic = false,
  pollPendingOnly = false,
  retryReview = false,
  confirmedUnknownFrames = [],
  styleDescription = '',
  distinctStartFrames = false,
}) {
  const hasApprovedReference = session?.referenceApproved && session.reference?.bytes?.byteLength > 0;
  if (!imageFile && !hasApprovedReference) throw new Error("imageFile is required");
  if (!providerConfig) throw new Error("providerConfig is required");
  const runtimeConfig = resolveGenerationSpeedConfig(providerConfig);
  const effectiveProviderConfig = runtimeConfig.providerConfig;
  const generationFamilies = familyIds ? familyIds.map(resolveFamilyDefinition) : CUSTOM_GENERATION_FAMILIES;
  if (!generationFamilies.length || new Set(generationFamilies.map(f => f.family)).size !== generationFamilies.length) throw new Error("动作列表为空或重复");
  const commitQueue = serialQueue();
  let persistenceError = null;
  const commit = async (patch) => {
    if (persistenceError) throw persistenceError;
    if (session) Object.assign(session, patch);
    try { await commitQueue(() => checkpoint?.(session)); }
    catch (error) { persistenceError = error; throw error; }
  };
  const saveResult = serialQueue();
  const thinking = { apiKey: effectiveProviderConfig.apiKey || "",
    baseUrl: effectiveProviderConfig.baseUrl, model: resolveThinkingModelName(effectiveProviderConfig), apiUrlOverride: effectiveProviderConfig.thinkingApiUrl };
  let inputInspection;
  if (automatic && !dryRun) {
    if(!session)throw Error("自动生成需要可恢复的任务记录");
    if(effectiveProviderConfig.provider!=="volcengine")throw Error("当前一键自动检查支持火山引擎；其他服务请在高级设置选择逐步确认模式");
    if(!thinking.apiKey||(!skipProcessing&&!resolveArkBackgroundConfig(effectiveProviderConfig)?.apiKey))throw Error("请先配置图片、分析和视频服务，尚未产生生成费用");
    if(/deepseek/i.test(thinking.model))throw Error("自动检查需要支持图片的分析模型，尚未产生生成费用");
    if(!session.referenceApproved)inputInspection=await inspectReference(imageFile,signal);
  }
  if (!dryRun) await requireAvailableVideoModel(providerConfig, signal);

  const total = generationFamilies.length;
  const progress = {
    stage: "processing",
    completed: 0,
    total,
    families: newFamilyState(generationFamilies),
    message: skipProcessing ? "正在准备原图，不调用背景处理模型…" : "正在使用方舟图片模型处理背景…",
  };
  const emit = () => onProgress?.({ ...progress, families: { ...progress.families } });
  emit();

  let originalImagePayload = session?.original;
  if(!originalImagePayload?.bytes?.byteLength) {
    try {originalImagePayload=imageFile ? await buildImagePayload(imageFile) : null;}
    catch(error) {
      // Legacy WebKit File may reference a deleted blob backing file. Approved
      // reference bytes are sufficient for remaining video work; never edit or
      // regenerate them, and never pretend the processed image is the original.
      if(!hasApprovedReference)throw error;
      originalImagePayload=null;
    }
    if(originalImagePayload)await commit({original:originalImagePayload});
    else if(!session?.originalUnavailable)await commit({originalUnavailable:true});
  }

  // Image processing: Ark background edit + local black-frame normalization.
  let imagePayload;
  if (session?.reference) {
    imagePayload = session.reference;
  } else if (skipProcessing || dryRun) {
    imagePayload = originalImagePayload;
  } else {
    if (session?.imageIntent && !session.imageResult) throw new Error("上次图片处理结果未知，不会自动再次调用付费服务；请核对后重新创建。");
    const processed = await processImageForPipeline(imageFile, {
      styleDescription,
      maxDimension: runtimeConfig.imageMaxDimension,
      cloudBackground: resolveArkBackgroundConfig(effectiveProviderConfig),
      signal,
      imageResult: session?.imageResult,
      beforeImageRequest: async () => {
        signal?.throwIfAborted();
        await commit({imageIntent:true});
        if (signal?.aborted) {
          await commit({imageIntent:false});
          signal.throwIfAborted();
        }
      },
      onImageResult: async imageResult => commit({ imageResult }),
      onProgress: (stage, imageProgress, detail) => {
        const labels = {
          cloud_editing: "正在使用方舟图片模型替换背景…",
          cloud_fallback: "方舟背景处理不可用，正在使用原图继续…",
          compositing: "正在生成 4:3 黑底参考图…",
          done: "图片处理完成",
        };
        progress.message = detail || labels[stage] || "处理中…";
        progress.imageProgress = imageProgress;
        emit();
      },
    });
    const processedMime = "image/png";
    const processedBase64 = uint8ToBase64(processed.processedBytes);
    imagePayload = {
      bytes: processed.processedBytes,
      mime: processedMime,
      base64: processedBase64,
      dataUrl: `data:${processedMime};base64,${processedBase64}`,
      filename: originalImagePayload.filename,
      master: processed.masterImage,
    };
  }

  await commit({ reference: imagePayload });
  if (automatic && !dryRun && !session?.referenceApproved) {
    progress.stage='reference_review';progress.message="正在自动检查角色一致性、完整性与背景清理结果…";emit();
    if(!session?.referenceQuality || retryReview){
      await checkpointedReview({owner:session,key:'referenceQuality',commit,retryReview,thinking,images:[inputInspection.dataUrl,imagePayload.dataUrl],kind:'reference',signal,styleDescription});
    }
    if(!session.referenceQuality.pass)throw Error(`参考图自动检查未通过：${session.referenceQuality.issues.join('；')}。原图与已有结果已保留，未继续提交视频。处理结果不合格不等于原图不支持；不会自动重复付费生成。`);
    await commit({referenceApproved:true});
  }
  if (confirmReference && !session?.referenceApproved) {
    await commit({ phase: "reference_review" });
    await confirmReference(imagePayload);
    await commit({ referenceApproved: true });
  }

  // 1) Thinking model
  progress.stage = "thinking";
  await commit({ phase: "thinking" });
  progress.message = effectiveProviderConfig.provider === "kling" ? "正在准备内置动作提示词…" : "正在分析图片并生成 prompt…";
  emit();

  let thinkingResult;
  if (session?.manifest) {
    thinkingResult = { persona: session.manifest.persona, prompts: session.manifest.entries };
  } else if (dryRun) {
    const dryRunResponse = buildDryRunResponse({ families: generationFamilies, sourceImageName: imageFile?.name || session?.reference?.filename || "reference.png" });
    thinkingResult = {
      persona: dryRunResponse.persona,
      prompts: dryRunResponse.prompts,
      raw: { dry_run: true },
    };
  } else if (effectiveProviderConfig.provider === "kling") {
    thinkingResult = buildReferencePromptResponse({ families: generationFamilies, personality });
  } else {
    const repairPartialPrompts = automatic && distinctStartFrames &&
      effectiveProviderConfig.provider === "volcengine" && generationFamilies.length > 1;
    if (retryReview && session?.thinkingResponse) {
      try {
        const raw=session.thinkingResponse;
        const response = parseThinkingModelResponse(raw, { families: generationFamilies, repairPartialPrompts });
        normalizePromptResponse({ response, families: generationFamilies });
      } catch (error) {
        if (error.code === "PROMPT_RESPONSE_BLOCKED") throw error;
        // Only an explicit resume can repeat a completed-but-invalid prompt
        // response. An unknown submission (no response) remains blocked below.
        session.thinkingPreviousResponse=session.thinkingResponse;
        session.thinkingResponse=null;session.thinkingIntent=false;await commit({});
      }
    }
    if (session?.thinkingIntent && !session?.thinkingResponse) throw new Error("上次提示词生成结果未知，已停止自动重发；参考图已保留，请先核对服务端结果。");
    // Vision analysis needs fewer pixels than the final video reference.
    const small = skipProcessing ? null : await processImageForPipeline(new Blob([imagePayload.bytes], { type: imagePayload.mime }), {
      maxDimension: THINKING_IMAGE_DIMENSION, allowOriginalFallback: true, signal,
    });
    signal?.throwIfAborted();
    await commit({ thinkingIntent: true });
    if (signal?.aborted && !session?.thinkingResponse) {
      await commit({ thinkingIntent: false });
      signal.throwIfAborted();
    }
    thinkingResult = await callThinkingModel({
      repairPartialPrompts,
      thinking: {
        apiKey: effectiveProviderConfig.apiKey || "",
        baseUrl: effectiveProviderConfig.baseUrl,
        model: resolveThinkingModelName(effectiveProviderConfig),
        apiUrlOverride: effectiveProviderConfig.thinkingApiUrl,
      },
      image: small ? { ...imagePayload, dataUrl: bytesToDataUrl(small.processedBytes, "image/png") } : imagePayload,
      families: generationFamilies,
      appearanceName,
      personality,
      signal,
      cachedResponse: session?.thinkingResponse,
      onResponse: async thinkingResponse => commit({ thinkingResponse }),
    });
  }

  const manifest = normalizePromptResponse({
    response: thinkingResult,
    families: generationFamilies,
  });
  await commit({ manifest });

  // 2) Submit + poll + download per family with bounded concurrency.
  // Providers (Volcano/Kling) enforce account-level concurrency on their side,
  // so hammering 10 submissions just parks most of them in a server queue.
  // Running ~3 at a time keeps the UI progress honest and avoids wasting
  // polling traffic on jobs that haven't started yet.
  const CONCURRENCY = 3;
  progress.stage = "generating";
  const generatingMessage = `正在生成 ${manifest.entries.length} 个动画 (${runtimeConfig.fastGeneration ? "快速低清" : "标准"} / 并发 ${CONCURRENCY})…`;
  progress.message = generatingMessage;
  emit();

  const unknownFrameAllowance = new Set(confirmedUnknownFrames);
  let sharedImageError = "";
  function needsWriteback(action) {
    if (!onFamilyDone || !session?.appearanceId || !canSaveCachedClip(action, automatic)) return false;
    // Only an explicit pending flag may extend a selective repair or poll-only run.
    return action.savedToAppearance === false || !(session.frameRepair || pollPendingOnly);
  }
  async function runOne(entry) {
    const repair = session?.frameRepair;
    const saved = session?.actions?.[entry.family];
    // A confirmed repair replaces its entry before the run. Ordinary resume
    // (including "continue other actions") must not buy a rejected clip again,
    // even if the app quit between persisting a rejection and reserving repair.
    const rejected = canRepairClip(saved);
    const pendingSave = needsWriteback(saved);
    const excluded = pollPendingOnly
      ? !(saved?.taskId && saved.deferred && !saved.videoBytes && !saved.failed)
      : repair && !repair.families.includes(entry.family);
    if (rejected || (excluded && !pendingSave)) {
      const ok = Boolean(saved?.videoBytes?.byteLength && !saved.failed && saved.savedToAppearance !== false &&
        (!automatic || saved.validated));
      setStatus(progress, entry.family, { status: ok ? "done" : "failed" });
      progress.completed++;
      emit();
      return { family: entry.family, ok, skipped: !ok,
        ...(rejected ? {error: entry.family + " 视频检查未通过，原片段已保留，可单独补做。"} : {}) };
    }
    const alreadySaved = session?.appearanceId && saved?.savedToAppearance && saved.videoBytes?.byteLength &&
      !saved.failed && !saved.deferred && (!automatic || saved.validated);
    if (!alreadySaved) {
      setStatus(progress, entry.family, { status: pendingSave ? "saving" : "submitting" });
      if (pendingSave) progress.message = `正在将已生成的 ${entry.family} 动画保存到本地形象库…`;
      emit();
    }

    try {
      const familyOnStage = ({ stage, detail }) => {
        setStatus(progress, entry.family, { status: stage, taskId: detail?.taskId });
        emit();
      };

      if (!pollPendingOnly && repair && !repair.motion && repair.families.includes(entry.family) && !repair.started[entry.family]) {
        const previous = session.actions[entry.family];
        if (previous?.startFrameQuality?.pass !== false || previous.startFrameApproved ||
            previous.intent || previous.taskId || previous.videoBytes?.byteLength) {
          throw new Error("动作记录已变化，请刷新后重新选择。");
        }
        // Reserve this one paid replacement before the first network operation.
        // Recovery can reuse its receipt, but cannot clear its submission intent twice.
        repair.started[entry.family] = true;
        session.actions[entry.family] = { frameRedrawUsed: true, correctionIssues: previous.startFrameQuality.issues };
        await commit({});
      }
      const prior = session?.actions?.[entry.family];
      assertResumableAction(prior, effectiveProviderConfig.provider);
      const canRecover = automatic && !dryRun && distinctStartFrames &&
        effectiveProviderConfig.provider === "volcengine" && canDriveFromReference(session) &&
        (session.motionReviewEnabled || prior?.reviewMotion || (retryReview && prior?.startFrameQuality?.pass === false));
      if (prior?.useReferenceMotion && !canRecover) {
        throw new Error("角色参考图或审核记录不完整，已保留动作进度。");
      }
      let actionImage=imagePayload;
      if(distinctStartFrames&&!dryRun&&!prior?.taskId&&!prior?.videoBytes&&effectiveProviderConfig.provider==='volcengine'){
        if(!session)throw Error('独立首帧生成需要可恢复的任务记录');
        session.actions ||= {};session.actions[entry.family] ||= {};
        setStatus(progress,entry.family,{status:'checking'});progress.message=`正在生成并检查 ${entry.family} 的独立起始姿势…`;emit();
        const retryUnknownStartFrame = unknownFrameAllowance.delete(entry.family);
        actionImage=await ensureActionStartFrame({owner:session.actions[entry.family],actions:session.actions,family:entry.family,reference:imagePayload,
          cloudBackground:resolveArkBackgroundConfig(effectiveProviderConfig),maxDimension:runtimeConfig.imageMaxDimension,thinking,signal,commit,retryReview,
          retryUnknownStartFrame,
          approvedMotionReference: canRecover,
          onReferenceMotion: () => {
            progress.message = entry.family + " 将从已确认的角色图开始运动，完成后检查动作。";
            emit();
          },
          allowCorrection:!retryUnknownStartFrame && session.autoCorrectStartFrames === true,
          onCorrection:()=>{progress.message=`${entry.family} 首帧未通过，正在按检查意见重新生成…`;emit();}});
      }
      const actionSource = session?.actions?.[entry.family];
      const motionPrompt = actionSource?.useReferenceMotion ? buildMotionRecoveryPrompt({
        family: entry.family, prompt: entry.prompt, attempt: actionSource.motionAttempt || 0,
        issues: actionSource.rejectedClip?.verdict?.issues || actionSource.startFrameQuality?.issues,
      }) : canRecover ? continueActionPose(entry) : null;
      const onSubmitted = async taskId => {
        if (!session) return;
        session.actions[entry.family] = { ...session.actions[entry.family], intent: true, taskId, failed: false, deferred: false };
        await commit({});
      };
      if (session && !dryRun && !prior?.taskId && !prior?.videoBytes) {
        signal?.throwIfAborted();
        session.actions ||= {};
        const reserved = session.actions[entry.family] = {
          ...session.actions[entry.family], intent: true,
          ...(canRecover ? { reviewMotion: true } : {}),
        };
        await commit({});
        // No provider has been entered. This reservation is known to be unused.
        if (signal?.aborted) {
          delete reserved.intent;
          await commit({});
          signal.throwIfAborted();
        }
      }
      let result;
      if (prior?.videoBytes) {
        result = prior;
      } else if (dryRun) {
        // Synthesize a tiny "video" payload so downstream code can write a placeholder MP4.
        // These are the leading bytes of an MP4 ISO-BMFF `ftyp` box; safe inert filler — keeps the rest of the pipeline honest in tests.
        await new Promise((r) => setTimeout(r, 60));
        result = {
          taskId: `dry-run-${entry.family}`,
          videoBytes: new Uint8Array([0x00, 0x00, 0x00, 0x20, 0x66, 0x74, 0x79, 0x70]),
          videoUrl: "dry-run://placeholder",
          raw: { dry_run: true },
        };
      } else if (effectiveProviderConfig.provider === "kling") {
        result = await runKlingFamily({
          resumeTaskId: prior?.taskId, onSubmitted,
          config: effectiveProviderConfig,
          prompt: withSubjectMotionPolicy(entry.prompt),
          imageBase64: imagePayload.base64,
          signal,
          onStage: familyOnStage,
        });
      } else if (effectiveProviderConfig.provider === "custom") {
        result = await runCustomFamily({
          config: {
            apiKey: effectiveProviderConfig.apiKey,
            baseUrl: effectiveProviderConfig.baseUrl,
            model: effectiveProviderConfig.model,
            advanced: effectiveProviderConfig.advanced,
          },
          prompt: withSubjectMotionPolicy(entry.prompt),
          imageDataUrl: imagePayload.dataUrl,
          signal,
          onStage: familyOnStage,
        });
      } else {
        result = await runVolcanoFamily({
          resumeTaskId: prior?.taskId, onSubmitted,
          config: {
            apiKey: effectiveProviderConfig.apiKey,
            baseUrl: effectiveProviderConfig.baseUrl,
            model: effectiveProviderConfig.model,
            duration: effectiveProviderConfig.duration,
            ratio: effectiveProviderConfig.ratio,
            resolution: effectiveProviderConfig.resolution,
            generateAudio: effectiveProviderConfig.generateAudio,
            watermark: effectiveProviderConfig.watermark,
            cameraFixed: effectiveProviderConfig.cameraFixed,
            seed: effectiveProviderConfig.seed,
            firstFrameOnly:distinctStartFrames,
          },
          prompt: motionPrompt || (distinctStartFrames ? 'Start directly from this action-specific first-frame pose and continue the motion naturally. Do not reset to a shared neutral pose. '+entry.prompt : entry.prompt),
          imageDataUrl: actionImage.dataUrl,
          signal,
          onStage: familyOnStage,
        });
      }

      const familyResult = {
        family: entry.family,
        prompt: withSubjectMotionPolicy(motionPrompt || entry.prompt),
        ok: true,
        videoBytes: result.videoBytes,
        videoUrl: result.videoUrl,
        taskId: result.taskId,
      };
      if (session && !alreadySaved) {
        session.actions ||= {};
        // Do not persist signed CDN URLs; the task ID can retrieve a fresh URL.
        session.actions[entry.family] = {
          ...session.actions[entry.family], intent: true, taskId: result.taskId || prior?.taskId,
          videoBytes: result.videoBytes, deferred: false, failed: false,
          ...(onFamilyDone && session.appearanceId && !prior?.savedToAppearance ? { savedToAppearance: false } : {}),
        };
        await commit({});
      }
      if(automatic&&!dryRun&&!session.actions[entry.family].validated){
        setStatus(progress,entry.family,{status:'checking'});progress.message=`正在检查 ${entry.family} 的画面与格式…`;emit();
        const action=session.actions[entry.family];
        let checked, localIssue;
        try {
          checked=await inspectVideo(result.videoBytes,signal,{assessMotion: action.reviewMotion === true});
          if (checked.motion?.static) localIssue = "五个不同时间的画面完全静止";
        } catch(error) {
          if (action.reviewMotion && error.confirmedBlackFrame) {
            localIssue = "两次独立解码都检测到黑屏，请保持主体全程清晰可见";
          } else {
            const failure=videoInspectionFailure(error);
            if(failure){action.inspectionFailure=failure;await commit({});}
            throw error;
          }
        }
        if(action.inspectionFailure){delete action.inspectionFailure;await commit({});}
        const trial = entry.family === manifest.entries[0].family && !session.trialApproved;
        if (action.reviewMotion && !action.validated) {
          if (trial) progress.stage = "trial_review";
          progress.message = "正在核对 " + entry.family + " 的角色、动作和画面完整性…";
          emit();
          if (localIssue) {
            // A different decoder result on resume must never supersede a
            // paid review in flight or trigger another purchase in its place.
            if (action.motionQuality || action.motionQualityIntent || action.motionQualityResponse) {
              throw new Error(localIssue + "。与已有检查记录不一致，已保留视频和检查记录，请重新检查。");
            }
            action.motionQuality = { pass: false, issues: [localIssue] };
            await commit({});
          }
          const verdict = action.motionQuality || await checkpointedReview({
            owner: action, key: "motionQuality", kind: "action_video", thinking,
            images: [imagePayload.dataUrl, ...checked.frames],
            styleDescription: actionMotionGoal(entry.family),
            signal, commit, retryReview,
          });
          if (!verdict.pass) {
            signal?.throwIfAborted();
            if (!pollPendingOnly && !sharedImageError && canRecover && canRepairClip(action) &&
                session.autoRepairMotion === true && !action.motionAttempt) {
              // Reserve the one replacement before issuing any new paid request.
              // A resume sees either the rejected clip or the replacement intent.
              session.actions[entry.family] = reserveClipRepair(action);
              await commit({});
              progress.message = entry.family + " 未达标，正在调整动作并补生成一次…";
              emit();
              return runOne(entry);
            }
            throw new Error(entry.family + " 视频检查未通过：" + verdict.issues.join("；") +
              "。片段已保留，可单独补做此动作。");
          }
          if (action.rejectedClip) {
            // Retain the receipt but release the superseded clip after acceptance.
            delete action.rejectedClip.videoBytes;
          }
        } else if (trial && !action.reviewMotion) {
          progress.stage='trial_review';emit();
          action.inspection=checked;await commit({});
          if(!action.quality || retryReview){
            await checkpointedReview({owner:action,key:'quality',commit,retryReview,thinking,images:[imagePayload.dataUrl,...checked.frames],kind:'trial',signal});
          }
          if(!action.quality.pass)throw Error(`试片自动检查未通过：${action.quality.issues.join('；')}。视频已保留，未提交其余动作。`);
        }
        action.validated=true;
        await commit({});
      }
      // Fire-and-await the incremental-save hook so wizard can persist this
      // family immediately instead of waiting for the slowest sibling.
      if (onFamilyDone && !(session?.appearanceId && session.actions?.[entry.family]?.savedToAppearance)) {
        try {
          await saveResult(() => onFamilyDone({
            persona: manifest.persona,
            manifest,
            imagePayload,
            originalImagePayload,
            family: familyResult,
          }));
          if (session?.appearanceId) {
            session.actions[entry.family].savedToAppearance = true;
            await commit({});
          }
        } catch (hookErr) {
          persistenceError = localSaveFailure(hookErr);
          throw persistenceError;
        }
      }
      setStatus(progress, entry.family, { status: "done", taskId: result.taskId });
      progress.completed += 1;
      emit();
      return familyResult;
    } catch (err) {
      const message = normalizeGenerationErrorMessage(err, effectiveProviderConfig.provider);
      if (session && !persistenceError && !signal?.aborted && err?.name !== "AbortError") {
        session.actions ||= {};
        const action=session.actions[entry.family]||{};
        const deferred=!!action.taskId&&!action.videoBytes&&isRecoverableQueryError(err);
        session.actions[entry.family] = { ...action, failed: !deferred, deferred };
        await commit({});
      }
      if (!["kling", "custom"].includes(effectiveProviderConfig.provider)
        && getVolcanoInputImageRejection(err)) {
        sharedImageError ||= message;
        progress.referenceImageError = getVolcanoInputImageRejection(err).message;
        progress.message = "共用参考图未通过审核，已停止提交后续动作；等待已提交任务结束，保留成功结果。";
      }
      // Log the full error so the UI's condensed `message` (e.g. bare "Type error")
      // can be traced to the actual network call / stack that threw.
      console.error(`[avatar-pipeline] family="${entry.family}" failed:`, err);
      setStatus(progress, entry.family, { status: "failed", error: message });
      progress.completed += 1;
      emit();
      return {
        family: entry.family,
        prompt: withSubjectMotionPolicy(entry.prompt),
        ok: false,
        error: message,
      };
    }
  }

  const familiesResult = new Array(manifest.entries.length);
  let cursor = 0;
  if ((confirmTrial || automatic) && !session?.trialApproved) {
    const first = await runOne(manifest.entries[0]);
    familiesResult[0] = first;
    cursor = 1;
    if (!first.ok) throw new Error(first.error);
    await commit({ phase: "trial_review" });
    if(confirmTrial)await confirmTrial(first, manifest.entries.length - 1);
    await commit({ trialApproved: true });
  }
  await commit({ phase: "generating" });
  progress.stage='generating';emit();
  // A failed write is a barrier for the entire batch. Starting the pool first
  // could purchase a new animation while a cached sibling still cannot be saved.
  for (let idx = cursor; idx < manifest.entries.length; idx++) {
    const entry = manifest.entries[idx];
    if (!needsWriteback(session?.actions?.[entry.family])) continue;
    signal?.throwIfAborted();
    const result = await runOne(entry);
    if (!result.ok) throw persistenceError || new Error(result.error);
    familiesResult[idx] = result;
  }
  progress.message = generatingMessage;
  async function worker() {
    while (true) {
      if (persistenceError) return;
      if (signal?.aborted) return;
      const idx = cursor++;
      if (idx >= manifest.entries.length) return;
      if (familiesResult[idx]) continue;
      const existing = session?.actions?.[manifest.entries[idx].family];
      if (sharedImageError && !existing?.taskId && !existing?.videoBytes) {
        const entry = manifest.entries[idx];
        familiesResult[idx] = {
          family: entry.family, prompt: withSubjectMotionPolicy(entry.prompt), ok: false,
          skipped: true, error: sharedImageError,
        };
        setStatus(progress, entry.family, { status: "failed", skipped: true, error: sharedImageError });
        progress.completed += 1;
        emit();
        continue;
      }
      familiesResult[idx] = await runOne(manifest.entries[idx]);
    }
  }
  const workerCount = Math.min(CONCURRENCY, manifest.entries.length);
  await Promise.all(Array.from({ length: workerCount }, () => worker()));
  if (persistenceError) throw persistenceError;

  // Abort propagation: if user cancelled, raise to caller (so we don't accidentally save).
  if (signal?.aborted) throw new DOMException("aborted", "AbortError");

  // Allow partial success: caller decides if there's at least one to save.
  progress.stage = "saving";
  progress.message = sharedImageError
    ? `${progress.referenceImageError} 已停止提交剩余 ${familiesResult.filter((family) => family.skipped).length} 个动作，成功生成 ${familiesResult.filter((family) => family.ok).length} 个动作；成功结果保留。`
    : "正在写入本地资源…";
  emit();

  return {
    persona: manifest.persona,
    manifest,
    imagePayload,
    originalImagePayload,
    families: familiesResult,
  };
}

/**
 * Re-run a single family (used from AppearanceDetail when one family failed previously).
 *
 * @param {object} args
 * @param {Uint8Array} args.imageBytes
 * @param {string} args.imageMime
 * @param {string} args.prompt              the prompt previously generated for this family
 * @param {object} args.providerConfig      same shape as runAvatarPipeline().providerConfig
 * @param {AbortSignal} [args.signal]
 * @param {(event: { stage: string, detail?: any }) => void} [args.onStage]
 */
export async function runSingleFamilyRetry({
  imageBytes,
  imageMime,
  prompt,
  providerConfig,
  signal,
  onStage,
}) {
  if (!providerConfig) throw new Error("providerConfig is required");
  await requireAvailableVideoModel(providerConfig, signal);
  const runtimeConfig = resolveGenerationSpeedConfig(providerConfig);
  const effectiveProviderConfig = runtimeConfig.providerConfig;
  const imageDataUrl = bytesToDataUrl(imageBytes, imageMime || "image/png");
  const imageBase64 = uint8ToBase64(imageBytes);

  if (effectiveProviderConfig.provider === "kling") {
    return runKlingFamily({
      config: effectiveProviderConfig,
      prompt,
      imageBase64,
      signal,
      onStage,
    });
  }
  if (effectiveProviderConfig.provider === "custom") {
    return runCustomFamily({
      config: {
        apiKey: effectiveProviderConfig.apiKey,
        baseUrl: effectiveProviderConfig.baseUrl,
        model: effectiveProviderConfig.model,
        advanced: effectiveProviderConfig.advanced,
      },
      prompt,
      imageDataUrl,
      signal,
      onStage,
    });
  }
  return runVolcanoFamily({
    config: {
      apiKey: effectiveProviderConfig.apiKey,
      baseUrl: effectiveProviderConfig.baseUrl,
      model: effectiveProviderConfig.model,
      duration: effectiveProviderConfig.duration,
      ratio: effectiveProviderConfig.ratio,
      resolution: effectiveProviderConfig.resolution,
      generateAudio: effectiveProviderConfig.generateAudio,
      watermark: effectiveProviderConfig.watermark,
      cameraFixed: effectiveProviderConfig.cameraFixed,
      seed: effectiveProviderConfig.seed,
    },
    prompt,
    imageDataUrl,
    signal,
    onStage,
  });
}
