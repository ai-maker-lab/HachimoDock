/**
 * [Input] An appearanceId persisted by `lib/appearance-store.js` plus centralized API-settings navigation.
 * [Output] Preview-first wide appearance workspace, unified sticky current-state inspector, full-width state rail, contextual details drawer,
 *          global WAV cue controls shared by every appearance, persisted video generation parameters and direct per-state MP4 replacement and shared reference-file previews,
 *          Ark-background single-state image+prompt regeneration with read-only provider credential readiness, inline progress, cancellable exact-board USB/Wi-Fi appearance transfer, and full known-state rail.
 *          Single actions journal image and video intent, receipts and pending local writes under the same per-appearance reservation.
 * [Pos] component node in pc/src
 * [Sync] If this file changes, update this header and `pc/src/.folder.md`.
 */

import { refreshGenerationFields, generationEndpointIssue } from "./lib/avatar-pipeline/provider-draft.js";
import { formatModelIssue } from "./lib/model-issue.js";
import { normalizeGenerationErrorMessage } from "./lib/generation-issue.js";
import { appearanceStateLabel } from "./lib/appearance-state-label.js";
import React, { useCallback, useContext, useEffect, useMemo, useRef, useState } from "react";
import { hasUnconfirmedRequest, markUnconfirmedRequest, claimAction, currentAction, publishAction, observeActions, reserveAppearance, assertNoActiveAction } from "./lib/appearance-jobs.js";
import { getGenerationTask } from "./lib/generation-task.js";
import { setExitReason, useExitProtection } from "./lib/exit-protection.js";
import {
  ArrowLeft,
  Trash2,
  AlertCircle,
  Loader,
  Upload,
  UploadCloud,
  ImageUp,
  X,
} from "lucide-react";
import {
  deleteAppearance,
  getAppearance,
  replaceFamilyVideo,
  readAppearanceSourceImage,
} from "./lib/appearance-store.js";
import { DeviceContext } from "./shell/DeviceContext.jsx";
import { appearanceMediaVersion } from "./lib/appearance-delivery.js";
import { useAppearanceDelivery } from "./lib/use-appearance-delivery.js";
import GlobalAudioCuesPanel from "./GlobalAudioCuesPanel.jsx";
import AppearancePreview from "./AppearancePreview.jsx";
import { mediaFromFamily, mediaFromSourceImage, mediaFromSourcePreview } from "./lib/appearance-preview.js";
import { FAMILIES } from "./lib/avatar-pipeline/families.js";
import { chooseSingleAction, openSingleActionJournal } from "./lib/avatar-pipeline/session.js";
import { runSingleFamilyVideo } from "./lib/avatar-pipeline/run.js";
import {
  DEFAULT_ADVANCED,
  defaultGenerationProvider,
  VIDEO_PROVIDERS,
  VOLCENGINE_BASE_URL,
  VOLCENGINE_THINKING_MODEL,
  loadArkImageConfig,
  loadProviderConfig,
  saveProviderConfig,
} from "./lib/avatar-pipeline/provider-config.js";
import {
  API_CONFIGURATION_UPDATED_EVENT, emitApiConfigurationUpdated,
  providerCredentialsConfigured,
} from "./lib/api-configuration.js";
import { AvatarWizardStep1, AvatarWizardStep2 } from "./CustomAvatarWizard.jsx";
import { APPEARANCE_SYNC_CANCELLED_MESSAGE } from "./lib/desktop-pet-assignment.js";
import { listBuiltinAppearances } from "./lib/builtin-appearances.js";
import { useDialogFocus } from "./component-center/use-dialog-focus.js";
import Button from "./shell/Button.jsx";

function appearanceSourceLabel(record) {
  if (record.type === "builtin") return "内置形象";
  if (record.type === "codex-import") return "codex pet";
  return "自定义形象";
}

function hasTauriRuntime() {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

function isImageFile(file) {
  if (!file) return false;
  if (/^image\//i.test(file.type || "")) return true;
  return /\.(png|jpe?g|webp|gif)$/i.test(file.name || "");
}

function isMp4VideoFile(file) {
  if (!file) return false;
  if ((file.type || "").toLowerCase() === "video/mp4") return true;
  return /\.mp4$/i.test(file.name || "");
}

async function readFileAsBytes(file) {
  return new Uint8Array(await file.arrayBuffer());
}

function clampPercent(value) {
  if (!Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(100, value));
}

function percentFromUnitProgress(value, min, max) {
  const numeric = Number(value);
  if (!Number.isFinite(numeric)) return min;
  const normalized = numeric > 1 ? numeric / 100 : numeric;
  return Math.round(min + Math.max(0, Math.min(1, normalized)) * (max - min));
}

function singleStateProgressFromPipeline(progress, fallbackFamily) {
  const stage = progress?.stage || "processing";
  const status = progress?.status || "";
  const family = progress?.family || fallbackFamily || "当前状态";
  const message = progress?.message || `正在生成 ${family} 状态素材…`;

  if (stage === "processing") {
    const percent = typeof progress?.progress === "number"
      ? percentFromUnitProgress(progress.progress, 12, 34)
      : message.includes("完成")
        ? 36
        : message.includes("合成")
          ? 30
          : 12;
    return { label: "处理参考图", percent: clampPercent(percent), message, tone: "running" };
  }
  if (stage === "generating") {
    const statusPercent = {
      submitting: 44,
      polling: 64,
      downloading: 84,
      done: 94,
    };
    return {
      label: status === "downloading" ? "下载生成结果" : "生成状态视频",
      percent: clampPercent(statusPercent[status] || 50),
      message,
      tone: "running",
    };
  }
  if (stage === "done") {
    return { label: "写入客户端素材", percent: 94, message, tone: "running" };
  }
  return { label: "生成中", percent: 24, message, tone: "running" };
}

export default function AppearanceDetail({ appearanceId, boardDeviceId = "", wifiConnected = false, onBack, onOpenApiSettings }) {
  const device = useContext(DeviceContext);
  const { available: canDeliver, send: sendAppearance, cancel: cancelAppearance } = useAppearanceDelivery(
    device?.usb, device?.wifi, device?.binding?.boardDeviceId || boardDeviceId, appearanceId, getAppearance,
  );
  const [record, setRecord] = useState(null);
  const [error, setError] = useState("");
  const [activeFamily, setActiveFamily] = useState("");
  const [stateVideoState, setStateVideoState] = useState("idle");
  const [stateVideoMessage, setStateVideoMessage] = useState("");
  const [appearanceCancelPending, setAppearanceCancelPending] = useState(false);
  const deletionProof = useRef();
  const [deleteState, setDeleteState] = useState("idle"); // idle | confirm | deleting
  const [deleteError, setDeleteError] = useState("");
  const [singleStateImageFile, setSingleStateImageFile] = useState(null);
  const [singleStatePrompt, setSingleStatePrompt] = useState("");
  const [singleStateStatus, setSingleStateStatus] = useState("idle"); // idle | generating | success | error | syncing | synced | cancelled
  // Background single-state regeneration job: { appearanceId, family, message, progress }.
  // Only the matching appearance/family may show its progress or result.
  const [singleStateJob, setSingleStateJob] = useState(null);
  const singleStateViewRef = useRef({ appearanceId: "", family: "" });
  // Which card owns the single "替换到板端" action: the MP4 upload or AI regeneration.
  const [boardSyncOwner, setBoardSyncOwner] = useState("regenerate");
  const deliveryPending = useRef(null);
  const uploadPending = useRef(false);
  const [deliveryActive, setDeliveryActive] = useState(false);
  useExitProtection(singleStateStatus === "generating" ? "形象动作仍在生成" : deliveryActive ? "形象资源仍在同步" : stateVideoState === "saving" ? "形象视频仍在保存" : "");
  const [singleStateMessage, setSingleStateMessage] = useState("");
  const [singleStateProgress, setSingleStateProgress] = useState(null);
  const [singleStateDialogOpen, setSingleStateDialogOpen] = useState(false);
  const [singleStateStep, setSingleStateStep] = useState(0);
  const singleStateInputRef = useRef(null);
  const [providerId, setProviderId] = useState(defaultGenerationProvider);
  const provider = useMemo(
    () => VIDEO_PROVIDERS.find((item) => item.id === providerId) || VIDEO_PROVIDERS[0],
    [providerId],
  );
  const isVolcengine = providerId === "volcengine";
  const [apiKey, setApiKey] = useState("");
  const [baseUrl, setBaseUrl] = useState(provider.baseUrl);
  const [model, setModel] = useState(provider.models[0] || "");
  const [thinkingModel, setThinkingModel] = useState("");
  const [imageModel, setImageModel] = useState("");
  const [advancedOpen, setAdvancedOpen] = useState(false);
  const [openaiCompat, setOpenaiCompat] = useState(true);
  const [advanced, setAdvanced] = useState({ ...DEFAULT_ADVANCED });
  const [removeBg, setRemoveBg] = useState(true);
  const [arkImage, setArkImage] = useState(loadArkImageConfig);
  const processBackground = removeBg && (providerId !== "kling" || Boolean(arkImage.apiKey));
  const [fastGeneration, setFastGeneration] = useState(true);
  const [videoParameters, setVideoParameters] = useState({});

  const stateFamilyRecords = useMemo(() => {
    if (!record) return [];
    const stored = new Map((record.families || []).map((family) => [family.family, family]));
    const known = new Set(FAMILIES.map((definition) => definition.family));
    const merged = FAMILIES.map((definition) => (
      stored.get(definition.family) || {
        family: definition.family,
        ok: false,
        prompt: "",
        error: "尚未上传状态视频",
      }
    ));
    for (const family of record.families || []) {
      if (!known.has(family.family)) merged.push(family);
    }
    return merged;
  }, [record]);

  const familyByName = useMemo(() => {
    const map = new Map();
    for (const family of stateFamilyRecords) map.set(family.family, family);
    return map;
  }, [stateFamilyRecords]);

  const activeRecord = familyByName.get(activeFamily);
  singleStateViewRef.current = { appearanceId: record?.id || "", family: activeRecord?.family || "" };
  const singleStateJobIsCurrent = (job) => Boolean(job)
    && singleStateViewRef.current.appearanceId === job.appearanceId
    && singleStateViewRef.current.family === job.family;

  const generatedFamilies = useMemo(
    () => stateFamilyRecords.filter((family) => family.ok),
    [stateFamilyRecords],
  );

  useEffect(() => {
    setSingleStatePrompt(activeRecord?.prompt || "");
    setSingleStateImageFile(null);
    if (deliveryPending.current || uploadPending.current) return;
    // Returning to the action that is still generating restores its progress;
    // any other action starts idle while the background job keeps running.
    const job = currentAction(record?.id);
    const jobHere = Boolean(job) && job.appearanceId === record?.id && job.family === activeRecord?.family;
    setSingleStateMessage(jobHere ? job.message : "");
    setSingleStateProgress(jobHere ? job.progress : null);
    setSingleStateStatus(jobHere ? "generating" : "idle");
    setStateVideoState("idle");
    setStateVideoMessage("");
    setSingleStateDialogOpen(false);
    setSingleStateStep(0);
  }, [activeRecord?.family, record?.id]);

  useEffect(() => {
    if (record?.provider && VIDEO_PROVIDERS.some((item) => item.id === record.provider)) {
      setProviderId(record.provider);
    }
  }, [record?.provider]);

  const previousProvider = useRef(null);
  const refreshProviderConfig = useCallback((event) => {
    const changed = event?.detail?.providerId;
    if (!changed || changed === "volcengine") {
      const next = loadArkImageConfig();
      setArkImage(prev => prev.apiKey === next.apiKey && prev.model === next.model ? prev : next);
    }
    if (changed && changed !== providerId) return;
    const saved = loadProviderConfig(providerId);
    refreshGenerationFields(previousProvider.current, saved, {
      apiKey: setApiKey, baseUrl: setBaseUrl, model: setModel, thinkingModel: setThinkingModel,
      imageModel: setImageModel, fastGeneration: setFastGeneration,
      videoParameters: setVideoParameters, advanced: setAdvanced,
    });
    previousProvider.current = saved;
  }, [providerId]);

  useEffect(() => {
    refreshProviderConfig();
  }, [refreshProviderConfig]);

  useEffect(() => {
    window.addEventListener(API_CONFIGURATION_UPDATED_EVENT, refreshProviderConfig);
    return () => {
      window.removeEventListener(API_CONFIGURATION_UPDATED_EVENT, refreshProviderConfig);
    };
  }, [refreshProviderConfig]);

  const readSequence = useRef(0);
  const reload = useCallback(async () => {
    const sequence = ++readSequence.current;
    setError("");
    try {
      const nextRecord = await getAppearance(appearanceId);
      if (sequence !== readSequence.current) return;
      setRecord(nextRecord);
      const firstOk = nextRecord.families.find((family) => family.ok);
      setActiveFamily(currentAction(appearanceId)?.family || firstOk?.family || nextRecord.families[0]?.family || FAMILIES[0]?.family || "");
    } catch (loadError) {
      if (sequence !== readSequence.current) return;
      setError(loadError?.message || String(loadError));
    }
  }, [appearanceId]);

  useEffect(() => {
    reload();
    return () => { ++readSequence.current; };
  }, [reload]);

  const [hasPendingBoardSync, setHasPendingBoardSync] = useState(false);

  // Reattach on navigation. The publisher owns the mutation, while each view only
  // renders the matching appearance and action, including a late completion.
  useEffect(() => {
    const receive = (job, result) => {
      if (job.appearanceId !== appearanceId) return;
      setSingleStateJob(result ? null : { ...job });
      if (result?.record) {
        ++readSequence.current;
        setRecord(result.record);
        setActiveFamily(value => value || job.family);
        setBoardSyncOwner("regenerate");
        setHasPendingBoardSync(true);
      }
      if (!singleStateJobIsCurrent(job)) return;
      if (!result) {
        setSingleStateStatus("generating");
        setSingleStateMessage(job.message);
        setSingleStateProgress(job.progress);
      } else if (result.error) {
        setSingleStateStatus("error");
        setSingleStateMessage(result.error);
        setSingleStateProgress(null);
      } else {
        const message = "已替换 " + appearanceStateLabel(job.family) + " 状态素材。需要在设备生效时，点击“替换到板端”。";
        setSingleStateStatus("success");
        setSingleStateMessage(message);
        setSingleStateProgress({ label: "客户端素材已替换", percent: 100, message, tone: "success" });
      }
    };
    const job = currentAction(appearanceId);
    if (job) receive(job);
    else setSingleStateJob(null);
    return observeActions(receive);
  }, [appearanceId]);

  useEffect(() => {
    setDeleteState("idle");
    setDeleteError("");
    setHasPendingBoardSync(false);
  }, [appearanceId]);

  const handleDelete = useCallback(async () => {
    if (!record || deleteState === "deleting") return;
    if (deleteState !== "confirm") {
      try {
        assertNoActiveAction(record.id);
      } catch (error) {
        setDeleteError(error.message);
        return;
      }
      setDeleteError("");
      deletionProof.current = device?.currentDisplay?.appearanceProof;
      setDeleteState("confirm");
      return;
    }
    const activeAppearanceId = device?.currentDisplay?.appearance?.id || "";
    const isActiveOnDevice = Boolean(record.id && record.id === activeAppearanceId);
    const canResetActiveDevice = Boolean(
      device?.deviceConnected || (device?.wifi?.appearanceCapacity && device?.wifi?.controlTrusted),
    );
    if (isActiveOnDevice && !canResetActiveDevice) {
      setDeleteError("请先连接当前设备，再删除设备端正在使用的形象。");
      setDeleteState("idle");
      return;
    }
    setDeleteState("deleting");
    setDeleteError("");
    let deletion;
    try {
      deletion = reserveAppearance(record.id, "delete");
      const expectedTarget = await device.verifyAppearanceForDeletion(activeAppearanceId, deletionProof.current);
      if (isActiveOnDevice) {
        const builtinAppearance = listBuiltinAppearances()[0];
        if (!builtinAppearance || !device?.applyDesktopPet) throw new Error("无法恢复内置形象，已保留当前形象。");
        await device.applyDesktopPet(builtinAppearance, {
          expectedTarget,
          initialProgress: {
            text: "正在把设备恢复为内置默认形象…",
            percent: 0,
          },
        });
      }
      await deleteAppearance(record.id, deletion);
      await device?.refreshAppearances?.();
      onBack?.();
    } catch (deleteFailure) {
      console.error(deleteFailure);
      setDeleteError(deleteFailure?.message || String(deleteFailure));
      setDeleteState("idle");
    } finally {
      deletion?.release();
    }
  }, [deleteState, device, record, onBack]);

  const handleStateVideoFileChange = useCallback(async (event) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file || !record || !activeFamily || stateVideoState === "saving") return;
    if (record.type === "builtin") {
      setStateVideoState("error");
      setStateVideoMessage("内置形象不能直接替换状态视频，请先创建自定义形象后再编辑。");
      return;
    }
    if (!isMp4VideoFile(file)) {
      setStateVideoState("error");
      setStateVideoMessage("请上传 MP4 格式的状态视频。");
      return;
    }
    if (currentAction(record.id)?.family === activeFamily || deliveryPending.current || uploadPending.current) return;
    uploadPending.current = true;
    setStateVideoState("saving");
    setStateVideoMessage("正在写入客户端状态视频...");
    let editing;
    try {
      editing = reserveAppearance(record.id, "upload");
      const videoBytes = await readFileAsBytes(file);
      const nextRecord = await replaceFamilyVideo({
        appearanceId: record.id,
        family: activeFamily,
        expectedVideoPath: activeRecord?.videoPath || "",
        videoBytes,
        taskId: `local-upload-${Date.now().toString(36)}`,
        videoUrl: file.name,
        prompt: activeRecord?.prompt || `用户上传的 ${activeFamily} 状态视频`,
      });
      setRecord(nextRecord);
      const message = `已上传并替换 ${activeFamily} 状态视频。需要在设备生效时，点击“替换到板端”。`;
      setStateVideoState("success");
      setStateVideoMessage(message);
      setBoardSyncOwner("upload");
      setHasPendingBoardSync(true);
    } catch (replaceFailure) {
      console.error(replaceFailure);
      setStateVideoState("error");
      setStateVideoMessage(replaceFailure?.message || String(replaceFailure));
    } finally {
      editing?.release();
      uploadPending.current = false;
    }
  }, [activeFamily, activeRecord?.prompt, record, stateVideoState]);

  const singleStateGenerationReadyIssue = useMemo(() => {
    if (providerId === "kling") {
      if (!apiKey.trim()) {
        return "请先在模型配置中保存可灵 AI 的 API Key。";
      }
      if (!model.trim()) return "请先选择可灵视频生成模型。";
      return "";
    }

    if (isVolcengine && (!apiKey.trim() || !model.trim())) {
      return "请先在模型配置中保存火山引擎 API Key，并选择视频生成模型。";
    }
    if (!apiKey.trim()) return "请先在模型配置中保存当前服务的 API Key。";
    if (!baseUrl.trim() || !model.trim()) return "请先填写接口地址和视频生成模型。";
    return generationEndpointIssue(providerId, baseUrl, loadProviderConfig(providerId));
  }, [providerId, apiKey, baseUrl, model, isVolcengine]);

  const persistSingleStateProviderConfig = useCallback(async () => {
    const saved = loadProviderConfig(providerId);
    const issue = generationEndpointIssue(providerId, baseUrl, saved);
    if (issue || saved.apiKey !== apiKey) throw new Error(issue || "凭据已更改，请重新确认生成设置。");
    await saveProviderConfig(providerId, {
      apiKey,
      baseUrl,
      model,
      thinkingModel,
      imageModel: imageModel.trim(),
      fastGeneration,
      videoParameters,
      advanced,
    });
    emitApiConfigurationUpdated({ providerId, source: "avatar" });
  }, [providerId, apiKey, baseUrl, model, thinkingModel, imageModel, fastGeneration, videoParameters, advanced]);

  const handleSingleStateFile = useCallback((file) => {
    if (!file) return;
    if (!isImageFile(file)) {
      setSingleStateStatus("error");
      setSingleStateMessage("请上传 PNG / JPEG / WebP / GIF 图片。");
      setSingleStateProgress(null);
      return;
    }
    setSingleStateImageFile(file);
    setSingleStateStatus("idle");
    setSingleStateMessage("");
    setSingleStateProgress(null);
  }, []);

  const handleSingleStatePickClick = useCallback(() => {
    singleStateInputRef.current?.click();
  }, []);

  const handleOpenSingleStateDialog = useCallback(() => {
    setSingleStateDialogOpen(true);
    setSingleStateStep(0);
  }, []);

  const handleCloseSingleStateDialog = useCallback(() => {
    setSingleStateDialogOpen(false);
  }, []);

  const singleStateDialogRef = useDialogFocus(
    handleCloseSingleStateDialog,
    false,
    singleStateDialogOpen && Boolean(activeRecord),
  );

  const handleSingleStateGenerate = useCallback(async (recoverOnly = false) => {
    recoverOnly = recoverOnly === true;
    if (!record || !activeRecord || currentAction(record.id) || singleStateStatus === "generating") return;
    const full = getGenerationTask();
    if (full.status === "running" && full.appearanceId === record.id) {
      setSingleStateStatus("error");
      setSingleStateMessage("整套生成仍在进行，请完成后再重做动作。");
      return;
    }
    if (record.type === "builtin") {
      setSingleStateStatus("error");
      setSingleStateMessage("内置形象不能直接替换单个状态，请先创建自定义形象后再编辑。");
      return;
    }
    if (!recoverOnly && !singleStateImageFile) {
      setSingleStateStatus("error");
      setSingleStateMessage("请先上传当前状态的参考图片。");
      return;
    }
    const prompt = singleStatePrompt.trim();
    if (!recoverOnly && !prompt) {
      setSingleStateStatus("error");
      setSingleStateMessage("请填写用于生成当前动作的描述。");
      return;
    }
    if (!recoverOnly && singleStateGenerationReadyIssue) {
      setSingleStateStatus("error");
      setSingleStateMessage(singleStateGenerationReadyIssue);
      return;
    }

    const job = { appearanceId: record.id, family: activeRecord.family, message: "", progress: null };
    if (!recoverOnly && hasUnconfirmedRequest(job) && !window.confirm(
      "上次生成这个动作的请求可能已计费，客户端未确认保存成功。请先核对服务商任务记录。仍要重新提交一次可能收费的请求吗？"
    )) return;
    const exitId = "single-generation:" + crypto.randomUUID();
    try {
      assertNoActiveAction(job.appearanceId);
    } catch (error) {
      setSingleStateStatus("error");
      setSingleStateMessage(error.message);
      return;
    }
    if (!claimAction(job)) return;
    setExitReason(exitId, "形象动作仍在生成");
    const updateJob = (message, progress) => {
      if (message !== undefined) job.message = message;
      if (progress !== undefined) job.progress = progress;
      publishAction(job);
    };
    let outcome;
    try {
      const { previous, checkpoint } = await openSingleActionJournal(job);
      if (recoverOnly && !previous) throw Error("此动作没有可恢复的记录。");
      if (!recoverOnly) {
        try { await persistSingleStateProviderConfig(); } catch (error) {
          outcome = { error: formatModelIssue("storage", "本机生成配置", error) };
          return;
        }
      }
      const trimmedModel = model.trim();
      const providerConfig = {
        provider: providerId,
        credentialVersion: loadProviderConfig(providerId).credentialVersion,
        apiKey,
        baseUrl: isVolcengine ? VOLCENGINE_BASE_URL : baseUrl,
        model: trimmedModel,
        imageEdit: loadArkImageConfig(),
        thinkingModel: thinkingModel.trim() || (isVolcengine ? VOLCENGINE_THINKING_MODEL : trimmedModel),
        fastGeneration,
        ...(providerId !== "custom" ? videoParameters : {}),
        advanced:
          providerId === "custom"
            ? {
                ...advanced,
                authHeader: openaiCompat ? "Authorization" : advanced.authHeader,
                authPrefix: openaiCompat ? "Bearer" : advanced.authPrefix,
              }
            : undefined,
      };

      updateJob(`正在生成 ${activeRecord.family} 状态素材…`, {
        label: "准备生成",
        percent: 6,
        message: `正在生成 ${activeRecord.family} 状态素材…`,
        tone: "running",
      });
      const operation = chooseSingleAction(previous, {
        expectedVideoPath: activeRecord.videoPath || "", prompt, providerConfig, skipProcessing: !processBackground, recoverOnly,
      }, message => window.confirm(message));
      if (!operation) { outcome = { error: "已取消，未提交请求。" }; return; }
      const result = await runSingleFamilyVideo({
        operation, checkpoint,
        imageFile: singleStateImageFile,
        family: activeRecord.family,
        prompt,
        providerConfig,
        skipProcessing: !processBackground,
        onProgress: (progress) => {
          updateJob(progress?.message || undefined, singleStateProgressFromPipeline(progress, activeRecord.family));
        },
      });
      updateJob(undefined, {
        label: "写入客户端素材",
        percent: 96,
        message: "正在替换本地状态视频…",
        tone: "running",
      });
      const nextRecord = await replaceFamilyVideo({
        appearanceId: record.id,
        family: activeRecord.family,
        expectedVideoPath: activeRecord.videoPath || "",
        videoBytes: result.family.videoBytes,
        taskId: result.family.taskId,
        videoUrl: result.family.videoUrl,
        prompt: result.family.prompt,
      });
      outcome = { record: nextRecord };
      // The local replacement is committed. Cleanup failure cannot roll it back.
      try { await checkpoint(null); } catch { /* Old path stays guarded by the next operation. */ }
      markUnconfirmedRequest(job, false);
    } catch (error) {
      outcome = { error: normalizeGenerationErrorMessage(error, providerId) || "生成未完成，请先核对服务商任务记录。" };
    } finally {
      publishAction(job, outcome || { error: "动作生成未完成" });
      setExitReason(exitId, "");
    }
  }, [
    activeRecord,
    record,
    singleStateImageFile,
    singleStatePrompt,
    singleStateStatus,
    singleStateGenerationReadyIssue,
    persistSingleStateProviderConfig,
    providerId,
    isVolcengine,
    apiKey,
    baseUrl,
    model,
    thinkingModel,
    fastGeneration,
    videoParameters,
    advanced,
    openaiCompat,
    processBackground,
  ]);

  const handleSyncSingleStateToDevice = useCallback(async () => {
    if (!record || singleStateStatus === "syncing") return;
    if (!hasTauriRuntime()) {
      setSingleStateStatus("error");
      setSingleStateMessage("当前不是桌面客户端运行环境，无法替换到板端。");
      return;
    }
    if (!canDeliver || deliveryPending.current || uploadPending.current) return;
    const operation = { id: record.id, version: appearanceMediaVersion(record) };
    deliveryPending.current = operation;
    setDeliveryActive(true);
    // Report progress only in the card that owns the board-sync action, so the
    // same status never appears twice in the sidebar.
    const onUploadCard = boardSyncOwner === "upload";
    const showSync = (singleMessage, videoState, videoMessage) => {
      setSingleStateMessage(onUploadCard ? "" : singleMessage);
      setStateVideoState(videoState);
      setStateVideoMessage(onUploadCard ? videoMessage : "");
    };

    setSingleStateStatus("syncing");
    showSync("正在通过素材 OTA 通道替换到板端…", "saving", "正在通过素材 OTA 通道替换到板端…");
    setSingleStateProgress(null);
    try {
      const message = await sendAppearance();
      if (message === null) {
        setSingleStateStatus("idle");
        setStateVideoState("idle");
        setSingleStateMessage("");
        setStateVideoMessage("");
        return;
      }
      // The delivery hook re-reads the manifest before releasing the request,
      // board and boot scope. Background jobs can publish another version.
      const live = message.record;
      if (deliveryPending.current !== operation || singleStateViewRef.current.appearanceId !== operation.id) return;
      if (appearanceMediaVersion(live) !== operation.version) {
        setRecord(live);
        setHasPendingBoardSync(true);
        setSingleStateStatus("idle");
        const note = "传输期间本地素材已更新，请重新替换到板端。";
        showSync(note, "idle", note);
        return;
      }
      setSingleStateStatus("synced");
      setHasPendingBoardSync(false);
      showSync(message.notice, "success", message.notice);
    } catch (syncFailure) {
      console.error(syncFailure);
      const message = syncFailure?.message || String(syncFailure);
      const cancelled = message.includes(APPEARANCE_SYNC_CANCELLED_MESSAGE);
      setSingleStateStatus(cancelled ? "cancelled" : "error");
      showSync(
        cancelled ? "传输已中断，本地素材已保留。设备可能已切回内置形象，请核对。" : message,
        cancelled ? "success" : "error",
        cancelled ? "传输已中断，本地素材已保留。请先核对设备当前形象。" : message,
      );
    } finally {
      if (deliveryPending.current === operation) {
        deliveryPending.current = null;
        setDeliveryActive(false);
        setAppearanceCancelPending(false);
      }
    }
  }, [boardSyncOwner, canDeliver, record, sendAppearance, singleStateStatus]);

  const handleCancelAppearanceSync = useCallback(async () => {
    if (appearanceCancelPending) return;
    setAppearanceCancelPending(true);
    try {
      const result = await cancelAppearance();
      if (!result?.requested) {
        setAppearanceCancelPending(false);
      }
    } catch (cancelFailure) {
      console.error(cancelFailure);
      setAppearanceCancelPending(false);
      const message = cancelFailure?.message || String(cancelFailure);
      if (singleStateStatus === "syncing") {
        if (boardSyncOwner === "upload") setStateVideoMessage(`无法中断传输：${message}`);
        else setSingleStateMessage(`无法中断传输：${message}`);
      }
    }
  }, [appearanceCancelPending, boardSyncOwner, cancelAppearance, singleStateStatus]);

  if (error) {
    return (
      <div className="page page-appearance-detail">
        <div className="page-toolbar">
          <button className="btn-ghost" onClick={onBack}>
            <ArrowLeft size={16} />
            返回形象画廊
          </button>
        </div>
        <div className="message-banner message-banner--error">
          <AlertCircle size={14} /> 读取形象失败：{error}
        </div>
      </div>
    );
  }

  if (!record) {
    return (
      <div className="page page-appearance-detail">
        <div className="empty-state">
          <Loader size={20} className="spin" />
          <div>
            <strong>正在加载形象…</strong>
          </div>
        </div>
      </div>
    );
  }

  const activePreviewMedia = activeRecord?.ok
    ? mediaFromFamily(activeRecord, record) ||
      mediaFromSourcePreview(record) ||
      mediaFromSourceImage(record)
    : null;
  const isBuiltin = record.type === "builtin";
  const stateVideoInputId = `state-video-${record.id}-${activeFamily || "none"}`;
  const stateVideoBusy = stateVideoState === "saving";
  const singleStateBusy = singleStateStatus === "generating" || deliveryActive || stateVideoBusy;
  const appearanceSyncing = deliveryActive;
  const canUploadStateVideo = Boolean(activeRecord) && !isBuiltin && !singleStateBusy && !stateVideoBusy;
  // A regeneration job for another action keeps running in the background;
  // block new submissions (and board sync of a half-updated record) until it ends.
  const singleStateJobElsewhere = Boolean(singleStateJob) && !singleStateJobIsCurrent(singleStateJob);
  const singleStateJobLabel = singleStateJob
    ? appearanceStateLabel(singleStateJob.family) || singleStateJob.family
    : "";
  const canRegenerateState = Boolean(activeRecord) && !isBuiltin && !singleStateBusy && !singleStateJob;
  const canSyncSingleState =
    !isBuiltin &&
    (hasPendingBoardSync || ["success", "synced", "cancelled"].includes(singleStateStatus));
  const syncSingleStateDisabled = singleStateBusy || Boolean(singleStateJob) || !canDeliver;
  const syncSingleStateTitle = !canDeliver
    ? "请连接 USB，或连接支持形象同步的受信 Wi-Fi 设备"
    : singleStateJob ? `“${singleStateJobLabel}”仍在生成，完成后再替换到板端` : undefined;
  const singleStateStartIssue = !singleStateImageFile
    ? "请先上传当前状态的参考图片。"
    : !singleStatePrompt.trim()
      ? "请填写用于生成当前动作的描述。"
      : singleStateGenerationReadyIssue;

  return (
    <div className="page page-appearance-detail">
      <header className="detail-page-header">
        <div className="detail-page-header__copy">
          <button className="btn-link detail-page-header__back" onClick={onBack}>
            <ArrowLeft size={16} />
            返回形象画廊
          </button>
          <div className="detail-page-header__title-row">
            <h1>{record.name}</h1>
            <span className="pill pill--accent">{appearanceSourceLabel(record)}</span>
          </div>
          <p>
            管理 {stateFamilyRecords.length} 个动作状态，选择素材后可预览视频、配置提示音或替换内容。
          </p>
        </div>
        <div className="detail-page-header__actions">
          {appearanceSyncing ? (
            <Button
              className="detail-audio-sync-btn"
              variant="danger"
              loading={appearanceCancelPending}
              loadingLabel="正在中断…"
              onClick={handleCancelAppearanceSync}
              aria-label="中断形象传输"
            >
              <X size={14} />
              中断传输
            </Button>
          ) : null}
          {!isBuiltin && deleteState === "confirm" && (
            <button
              className="btn-ghost"
              type="button"
              onClick={() => {
                setDeleteState("idle");
                setDeleteError("");
              }}
            >
              取消
            </button>
          )}
          {!isBuiltin && (
            <button
              className="btn-ghost danger"
              onClick={handleDelete}
              disabled={deleteState === "deleting"}
            >
              {deleteState === "deleting" ? (
                <>
                  <Loader size={14} className="spin" />
                  删除中…
                </>
              ) : deleteState === "confirm" ? (
                <>
                  <Trash2 size={14} />
                  确认删除？
                </>
              ) : (
                <>
                  <Trash2 size={14} />
                  删除形象
                </>
              )}
            </button>
          )}
        </div>
      </header>

      {deleteError && (
        <div className="message-banner message-banner--error">
          <AlertCircle size={14} /> 删除形象失败：{deleteError}
        </div>
      )}

      <div className="detail-workspace">
        <div className="detail-preview-panel">
          <div className="detail-media">
            {activeRecord?.ok && activePreviewMedia ? (
              <AppearancePreview
                media={activePreviewMedia}
                className="detail-media__video"
                emptyClassName="detail-media__video detail-media__video--empty"
                playing
              />
            ) : (
              <div className="detail-media__video detail-media__video--empty-state">
                {generatedFamilies.length === 0 ? (
                  <div className="detail-media__empty-copy">
                    <AlertCircle size={28} />
                    <strong>暂无可用动画素材</strong>
                    <div className="muted small">
                      这个形象还没有可播放的动作。请返回形象画廊重新创建。
                    </div>
                  </div>
                ) : (
                  <div>暂无可预览素材</div>
                )}
              </div>
            )}
            <div className="detail-media__label">
              <span>{appearanceStateLabel(activeRecord?.family) || "—"} · {activeRecord?.ok ? "已生成" : "暂无素材"}</span>
              <span>{record.name}</span>
            </div>
          </div>

          <section className="detail-state-rail-section">
            <div className="detail-section-heading">
              <h4>全部状态</h4>
              <span className="muted small">{generatedFamilies.length}/{stateFamilyRecords.length} 个已有素材</span>
            </div>
            {stateFamilyRecords.length === 0 ? (
              <div className="empty-state">
                <div>
                  <strong>暂无可用素材</strong>
                </div>
                <div className="muted small">暂无可编辑状态。</div>
              </div>
            ) : (
              <div className="detail-state-rail">
                {stateFamilyRecords.map((familyRecord) => {
                  const isActive = activeFamily === familyRecord.family;
                  return (
                    <button
                      key={familyRecord.family}
                      type="button"
                      data-card-surface="" className={`state-card${isActive ? " active" : ""}`}
                      aria-pressed={isActive}
                      onClick={() => setActiveFamily(familyRecord.family)}
                    >
                      <span className="state-card__thumb">
                        <AppearancePreview
                          media={familyRecord.ok ? mediaFromFamily(familyRecord) : null}
                          className="state-card__media"
                          emptyClassName="state-card__media state-card__media--empty"
                        />
                      </span>
                      <span className="state-card__family">{appearanceStateLabel(familyRecord.family)}</span>
                      <span className="state-card__status">
                        {familyRecord.ok ? "已生成" : "可上传替换"}
                      </span>
                      {(familyRecord.audioPath || familyRecord.audioSrc) && (
                        <span className="state-card__sound">提示音</span>
                      )}
                    </button>
                  );
                })}
              </div>
            )}
          </section>
        </div>

        <aside className="detail-control-panel" aria-label="当前状态控制">
          <div className="detail-control-panel__header">
            <span className="muted small">当前状态</span>
            <strong>{appearanceStateLabel(activeRecord?.family) || "—"}</strong>
          </div>
          {activeRecord && (
            <section className="detail-side-section detail-side-section--video region-card">
              <div className="detail-state-video-upload">
                <div className="detail-audio-config__header">
                  <span>
                    <UploadCloud size={15} />
                    状态视频
                  </span>
                  <span className="muted small">{appearanceStateLabel(activeRecord.family)}</span>
                </div>
                <div className="muted small">
                  {isBuiltin ? "可在左侧预览内置动作。" : "上传 MP4 替换这个动作。保存后，点击“替换到板端”同步至设备。"}
                </div>
                {stateVideoMessage && (
                  <div
                    className={`message-banner detail-state-regenerate-entry__message ${
                      stateVideoState === "error"
                        ? "message-banner--error"
                        : stateVideoState === "success"
                          ? "message-banner--success"
                          : "message-banner--muted"
                    }`}
                  >
                    {stateVideoBusy ? <Loader size={14} className="spin" /> : <AlertCircle size={14} />}
                    {stateVideoMessage}
                  </div>
                )}
                <div className="detail-state-video-upload__actions">
                  <input
                    id={stateVideoInputId}
                    className="detail-audio-config__input"
                    type="file"
                    accept="video/mp4,.mp4"
                    onChange={handleStateVideoFileChange}
                    disabled={!canUploadStateVideo}
                  />
                  <label
                    className={`btn-ghost${canUploadStateVideo ? "" : " is-disabled"}`}
                    htmlFor={canUploadStateVideo ? stateVideoInputId : undefined}
                  >
                    {stateVideoBusy ? <Loader size={14} className="spin" /> : <Upload size={14} />}
                    上传 MP4 替换
                  </label>
                  {canSyncSingleState && boardSyncOwner === "upload" && (
                    <button
                      className="btn-primary"
                      type="button"
                      onClick={handleSyncSingleStateToDevice}
                      disabled={syncSingleStateDisabled}
                      title={syncSingleStateTitle}
                    >
                      {singleStateStatus === "syncing" ? <Loader size={14} className="spin" /> : <UploadCloud size={14} />}
                      替换到板端
                    </button>
                  )}
                </div>
                {isBuiltin && (
                  <div className="muted small">
                    内置形象不能直接替换状态视频，请先创建自定义形象后再编辑。
                  </div>
                )}
              </div>
            </section>
          )}
          <GlobalAudioCuesPanel boardDeviceId={boardDeviceId} currentFamily={activeFamily}
            usb={device?.usb} wifi={device?.wifi} wifiConnected={wifiConnected}/>

          {activeRecord && (
            <section className="detail-side-section detail-side-section--regenerate region-card">
              <div className="detail-state-regenerate-entry">
                <div className="detail-state-regenerate-entry__header">
                  <span className="detail-state-regenerate-entry__title">
                    <ImageUp size={15} />
                    单状态重生成
                  </span>
                  <span className="muted small">{appearanceStateLabel(activeRecord.family)}</span>
                </div>
                <div className="muted small">
                  {isBuiltin ? "创建自定义形象后，可以单独生成某个动作。" : "上传参考图并填写动作描述，即可重新生成这个动作。其他动作会保留。"}
                </div>
                <div className="detail-state-regenerate-entry__actions">
                  <button
                    className="detail-state-regenerate-entry__cta"
                    type="button"
                    onClick={handleOpenSingleStateDialog}
                    disabled={!canRegenerateState}
                  >
                    {singleStateBusy || singleStateJobElsewhere ? <Loader size={14} className="spin" /> : <ImageUp size={14} />}
                    <span>{singleStateJobElsewhere ? `“${singleStateJobLabel}”生成中…` : "重新生成当前状态"}</span>
                  </button>
                  <button type="button" className="btn-secondary btn-sm" disabled={!canRegenerateState}
                    onClick={() => handleSingleStateGenerate(true)}>恢复上次结果</button>
                  {canSyncSingleState && boardSyncOwner !== "upload" && (
                    <button
                      className="btn-primary"
                      type="button"
                      onClick={handleSyncSingleStateToDevice}
                      disabled={syncSingleStateDisabled}
                      title={syncSingleStateTitle}
                    >
                      {singleStateStatus === "syncing" ? <Loader size={14} className="spin" /> : <UploadCloud size={14} />}
                      替换到板端
                    </button>
                  )}
                </div>
                {singleStateJobElsewhere && !isBuiltin && (
                  <div className="message-banner detail-state-regenerate-entry__message message-banner--muted">
                    <Loader size={14} className="spin" />
                    “{singleStateJobLabel}”正在后台生成，完成后才能重新生成其他动作。
                  </div>
                )}
                {(singleStateMessage || isBuiltin) && (
                  <div
                    className={`message-banner detail-state-regenerate-entry__message ${
                      singleStateStatus === "error"
                        ? "message-banner--error"
                        : singleStateStatus === "success" || singleStateStatus === "synced"
                          ? "message-banner--success"
                          : "message-banner--muted"
                    }`}
                  >
                    {singleStateStatus === "generating" || singleStateStatus === "syncing" ? (
                      <Loader size={14} className="spin" />
                    ) : (
                      <AlertCircle size={14} />
                    )}
                    {singleStateMessage || "内置形象不能直接替换单个状态，请先创建自定义形象后再编辑。"}
                  </div>
                )}
              </div>
            </section>
          )}
        </aside>
      </div>

      <details className="detail-context-drawer" open>
        <summary>
          <span>形象信息</span>
          <span className="muted small">来源、模型与生成路径</span>
        </summary>
        <section className="detail-summary-card">
          <h2>{record.name}</h2>
          {record.description && <div className="detail-summary-card__description">{record.description}</div>}
          <div className="detail-summary-card__meta">
            <span className="pill pill--accent">
              {appearanceSourceLabel(record)}
            </span>
            <span className="muted small">
              {record.provider || "—"} · {record.model || "—"}
            </span>
            <span className="muted small">
              生成时间：{new Date(record.created_at).toLocaleString()}
            </span>
          </div>
          <div className="path">{record.absolute_dir}</div>
        </section>
      </details>

      {singleStateDialogOpen && activeRecord && (
        <div className="modal-backdrop" onClick={handleCloseSingleStateDialog}>
          <div
            ref={singleStateDialogRef}
            tabIndex={-1}
            className="modal-card modal-card--wide single-state-regenerate-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="single-state-regenerate-title"
            onClick={(event) => event.stopPropagation()}
          >
            <div className="modal-header">
              <div>
                <h3 id="single-state-regenerate-title" className="modal-title">
                  单状态重生成
                </h3>
                <div className="modal-subtitle">
                  当前动作：{appearanceStateLabel(activeRecord.family)}。关闭弹窗不会取消生成，完成后会先替换客户端素材，再由“替换到板端”下发。
                </div>
              </div>
              <button
                className="icon-btn"
                type="button"
                onClick={handleCloseSingleStateDialog}
                aria-label="关闭单状态重生成"
              >
                ×
              </button>
            </div>
            <div className="modal-body">
              <div className="ca-wizard single-state-regenerate-modal__wizard">
                <div className="ca-tabs">
                  {["上传参考图", "生成配置"].map((label, index) => (
                    <div
                      key={label}
                      className={`ca-tab ${singleStateStep === index ? "active" : singleStateStep > index ? "done" : ""}`}
                    >
                      {singleStateStep > index ? "OK" : index + 1} · {label}
                    </div>
                  ))}
                </div>

                {singleStateStep === 0 && (
                  <AvatarWizardStep1
                    file={singleStateImageFile}
                    appearanceName={record.name}
                    personality=""
                    onAppearanceName={() => {}}
                    onPersonality={() => {}}
                    onPickClick={handleSingleStatePickClick}
                    inputRef={singleStateInputRef}
                    onFileChange={handleSingleStateFile}
                    onCancel={handleCloseSingleStateDialog}
                    canAdvance={Boolean(singleStateImageFile) && !isBuiltin}
                    onNext={() => setSingleStateStep(1)}
                    title={`第 1 步 · 上传 ${activeRecord.family} 参考图`}
                    identityFields={false}
                    cancelLabel="关闭"
                    nextLabel="下一步：生成配置"
                  >
                    <div className="field single-state-regenerate-modal__prompt">
                      <button type="button" className="btn-secondary btn-sm" disabled={singleStateBusy} onClick={async () => {
                        try {
                          const source = await readAppearanceSourceImage(record.id);
                          setSingleStateImageFile(new File([source.bytes], "saved-reference.png", { type: source.mime }));
                          setRemoveBg(false);
                          setSingleStateMessage("已复用已保存参考图，不重复调用图片处理。请先检查预览；旧形象的参考图可能是原始图片。");
                        } catch (error) { setSingleStateMessage(formatModelIssue("storage", "", error)); }
                      }}>复用已保存参考图（不重复处理）</button>
                      <label className="field-label">动作描述</label>
                      <textarea
                        className="field-input"
                        value={singleStatePrompt}
                        onChange={(event) => setSingleStatePrompt(event.target.value)}
                        disabled={singleStateBusy}
                        placeholder="描述这个状态要生成的动作，例如：小八猫趴在纸箱里认真写字，保持黑色背景，循环动画。"
                      />
                    </div>
                  </AvatarWizardStep1>
                )}

                {singleStateStep === 1 && (
                  <AvatarWizardStep2
                    apiKey={apiKey}
                    videoParameters={videoParameters}
                    onVideoParameters={setVideoParameters}
                    providerId={providerId}
                    credentialConfigured={providerCredentialsConfigured(providerId, { apiKey })}
                    onOpenApiSettings={onOpenApiSettings}
                    baseUrl={baseUrl}
                    onBaseUrl={setBaseUrl}
                    model={model}
                    onModel={setModel}
                    thinkingModel={thinkingModel}
                    onThinkingModel={setThinkingModel}
                    imageModel={imageModel}
                    onImageModel={setImageModel}
                    advancedOpen={advancedOpen}
                    onAdvancedOpen={setAdvancedOpen}
                    openaiCompat={openaiCompat}
                    onOpenaiCompat={setOpenaiCompat}
                    advanced={advanced}
                    onAdvanced={setAdvanced}
                    onPickProvider={setProviderId}
                    canStart={!singleStateStartIssue && canRegenerateState}
                    generationReadyIssue={singleStateStartIssue}
                    submitError={singleStateStatus === "error" ? singleStateMessage : ""}
                    removeBg={processBackground}
                    onRemoveBg={setRemoveBg}
                    fastGeneration={fastGeneration}
                    onFastGeneration={setFastGeneration}
                    onBack={() => setSingleStateStep(0)}
                    onStart={handleSingleStateGenerate}
                    progress={
                      singleStateStatus !== "error" && singleStateProgress
                        ? singleStateProgress
                        : null
                    }
                    title={`第 2 步 · 生成 ${activeRecord.family}`}
                    startLabel="生成并替换当前状态"
                  />
                )}

                {singleStateStatus !== "error" && singleStateMessage && !singleStateProgress && (
                  <div
                    className={`message-banner single-state-regenerate-modal__message ${
                      singleStateStatus === "success" || singleStateStatus === "synced"
                        ? "message-banner--success"
                        : "message-banner--muted"
                    }`}
                  >
                    {singleStateBusy ? <Loader size={14} className="spin" /> : <AlertCircle size={14} />}
                    {singleStateMessage}
                  </div>
                )}
              </div>
            </div>
            <div className="single-state-regenerate-modal__footer">
              <button
                className="btn-ghost"
                type="button"
                onClick={handleCloseSingleStateDialog}
              >
                关闭
              </button>
              {singleStateStatus === "syncing" ? (
                <Button
                  variant="danger"
                  loading={appearanceCancelPending}
                  loadingLabel="正在中断…"
                  onClick={handleCancelAppearanceSync}
                  aria-label="中断形象传输"
                >
                  <X size={14} />
                  中断传输
                </Button>
              ) : (
                <Button
                  variant="primary"
                  onClick={handleSyncSingleStateToDevice}
                  disabled={!canSyncSingleState || singleStateBusy || !canDeliver}
                  title={!canDeliver ? "请连接 USB，或连接支持形象同步的受信 Wi-Fi 设备" : undefined}
                >
                  <UploadCloud size={14} />
                  替换到板端
                </Button>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
