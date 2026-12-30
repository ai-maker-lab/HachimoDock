export const ACTIVE_APPEARANCE_KEY = "pet-manager:active-appearance-id";
export const APPEARANCE_CHANGE_USB_REQUIRED_MESSAGE =
  "请先通过 USB 连接设备再同步形象。";
export const CHANNEL_SWITCH_DEVICE_REQUIRED_MESSAGE =
  "切换跟随需要 USB 连接，请连接设备后重试。";
export const APPEARANCE_SYNC_CANCELLED_MESSAGE = "形象素材传输已中断";
export const APPEARANCE_CONFIRMATION_REQUIRED_MESSAGE =
  "暂时无法确认本次切换结果，请核对设备当前状态；请勿重复提交。";
export const APPEARANCE_NOT_SUBMITTED_MESSAGE = "本次切换尚未提交，请检查连接后再试。";
export const FOLLOW_ASSIGNMENT_BUSY_MESSAGE = "已有形象或跟随切换正在处理，请等待本次结果，不要重复提交。";

export function appearanceConfirmationRequired(notSubmitted = false) {
  const error = new Error(notSubmitted ? APPEARANCE_NOT_SUBMITTED_MESSAGE : APPEARANCE_CONFIRMATION_REQUIRED_MESSAGE);
  error.outcome = notSubmitted ? "not_submitted" : "unknown";
  error.code = "appearance-confirmation-required";
  return error;
}

export function createDesktopPetIntentId() {
  const crypto = globalThis.crypto;
  if (typeof crypto?.randomUUID !== "function") {
    throw appearanceConfirmationRequired();
  }
  return crypto.randomUUID();
}

export async function reconcileDesktopPetAppearance({ invoke, boardDeviceId, isCurrent = () => true, usbScope, onProgress,
  wait = (ms) => new Promise(resolve => setTimeout(resolve, ms)),
}) {
  if (!boardDeviceId || !isCurrent()) throw appearanceConfirmationRequired();
  const boot = status => status?.bootId || status?.capabilities?.debugBootId || "";
  let scope = usbScope;
  const started = performance.now();
  const checkScope = async () => {
    if (!isCurrent()) throw appearanceConfirmationRequired();
    const current = await invoke("usb_get_status");
    if (!isCurrent() || !current?.connected || current.boardDeviceId !== boardDeviceId
      || (scope?.connectionId && current.connectionId !== scope.connectionId)
      || (boot(scope) && boot(current) !== boot(scope))) throw appearanceConfirmationRequired();
    scope ||= current;
  };
  // Retry only explicit read-only busy observations, never unknown/malformed
  // results or a mutation. Each query has a fresh nonce and the same USB scope.
  for (let attempt = 0; attempt < 24; attempt += 1) {
  if (attempt || !scope) await checkScope();
  // An observation has its own UUID, distinct from the current follow intent
  // and every old mutation. Never call this as a retry from a mutation catch.
  const userIntentId = createDesktopPetIntentId();
  let result;
  try {
    result = await invoke("usb_reconcile_appearance_unknown", {
      expectedBoardDeviceId: boardDeviceId,
      userIntentId,
    });
  } catch (error) {
    if (!isCurrent()) throw appearanceConfirmationRequired();
    const code = typeof error === "string" ? error : error?.message || "";
    if (code === "appearance_recovery_requires_firmware_update") {
      throw new Error("当前连接未提供安全状态确认能力。若刚完成升级，请等待设备重新连接；仍未恢复时再检查固件版本。");
    }
    if (code === "appearance_raw_stream_quarantined_no_probe") {
      throw new Error("设备连接暂时无法确认。请断开 USB 后重新连接，再到设备页点「确认重启并恢复」。");
    }
    if (code === "appearance_recovery_no_pending") {
      return { observed: false, noPending: true, message: "设备已就绪。" };
    }
    if (["appearance_recovery_busy", "appearance_recovery_waiting_quiescence"].includes(code)) {
      await checkScope();
      if (attempt === 23 || performance.now() - started >= 6_000) {
        throw new Error("设备尚未完成当前操作，本次未切换；连接保持后可再次切换。");
      }
      onProgress?.({ stage: "waiting_quiescence", text: "正在等待设备完成当前操作…", indeterminate: true, followOnly: false });
      // Short slices make user cancellation/connection retirement prompt.
      for (let slice = 0; slice < 3; slice += 1) {
        await wait(50);
        if (!isCurrent()) throw appearanceConfirmationRequired();
      }
      continue;
    }
    if (code === "appearance_recovery_connection_changed") {
      throw new Error("设备连接已变化，本次未切换。请重新选择设备后再试。");
    }
    throw appearanceConfirmationRequired();
  }
  if (!isCurrent() || result?.status !== "observed_current_state_quiescent"
    || result.oldResult !== "unknown" || result.mutationSent !== false || result.requiresFreshUserIntent !== true
    || ![0, 1].includes(result.activeSlot) || typeof result.activePackId !== "string"
    || !result.activePackId || result.activePackId.length > 64 || /[^\x21-\x7e]/.test(result.activePackId)) {
    throw appearanceConfirmationRequired();
  }
  return { observed: true, noPending: false, message: "设备已就绪。" };
  }
}

export const APPEARANCE_SYNC_STAGE_TEXT = {
  checking_cache: "正在检查设备是否已缓存该形象…",
  waiting_storage: "正在等待设备完成存储操作…",
  comparing_assets: "正在对比设备已有素材…",
  preparing_slot: "正在准备设备形象存储槽…",
  preparing_storage: "设备正在准备形象存储空间…",
  clearing_slot: "正在清理旧形象文件…",
  erasing_raw: "正在擦除旧视频素材…",
  reclaiming_storage: "正在回收存储空间…",
  verifying_assets: "素材已传完，正在校验并激活…",
  transferring: "正在等待设备确认素材分块…",
};

export function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

export async function applyDesktopPetAssignment({
  invoke,
  listen,
  appearance,
  boardDeviceId,
  currentAppearanceId = "",
  followIntentId = createDesktopPetIntentId(),
  expectedTarget,
  onSubmit,
  onProgress,
  isCurrent = () => true,
}) {
  if (!appearance?.id) {
    throw new Error("请选择形象。");
  }

  const storedAppearanceId = readActiveAppearanceId();
  const activeAppearanceId = currentAppearanceId || storedAppearanceId;
  // Local IDs choose only explanatory USB-required text. Device content/cache
  // confirmation remains native-owned on every explicit follow request.
  const appearanceChanged = activeAppearanceId !== appearance.id;
  const requireCurrent = () => {
    if (!followIntentId || !isCurrent(followIntentId)) throw appearanceConfirmationRequired();
  };

  let usbStatus = null;
  try {
    usbStatus = await invoke("usb_get_status");
  } catch {
    usbStatus = null;
  }
  const shouldSyncOverUsb = Boolean(usbStatus?.connected);
  const targetBoardDeviceId = boardDeviceId || usbStatus?.boardDeviceId || "";

  if (appearanceChanged && !shouldSyncOverUsb) {
    throw new Error(APPEARANCE_CHANGE_USB_REQUIRED_MESSAGE);
  }

  if (!shouldSyncOverUsb) {
    throw new Error(CHANNEL_SWITCH_DEVICE_REQUIRED_MESSAGE);
  }
  requireCurrent();
  const bootId = (status) => status?.bootId || status?.capabilities?.debugBootId || "";
  if (!targetBoardDeviceId || usbStatus.boardDeviceId !== targetBoardDeviceId || !usbStatus.connectionId
      || (expectedTarget && (expectedTarget.connectionId !== usbStatus.connectionId
        || (expectedTarget.bootId || "") !== bootId(usbStatus)))) {
    throw appearanceConfirmationRequired();
  }

  // This explicit follow click owns a NEW intent. First observe any old
  // unresolved transfer without resending it; only then begin this click's
  // normal native sync, which creates its own fresh mutation Attempt UUID.
  onProgress?.({ stage: "confirming", text: "正在确认…", indeterminate: true, followOnly: false });
  await reconcileDesktopPetAppearance({ invoke, boardDeviceId: targetBoardDeviceId, usbScope: usbStatus,
    onProgress, isCurrent: () => isCurrent(followIntentId) });
  requireCurrent();
  const confirmedUsb = await invoke("usb_get_status");
  if (confirmedUsb?.connected !== true || confirmedUsb.boardDeviceId !== targetBoardDeviceId
    || (usbStatus.connectionId && confirmedUsb.connectionId !== usbStatus.connectionId)
    || bootId(confirmedUsb) !== bootId(usbStatus)) {
    throw appearanceConfirmationRequired();
  }
  requireCurrent();

  let notice;
  // One explicit native operation per user request. Native owns fresh content
  // fingerprint/cache selection and metadata ACK; never force an upload or use a
  // local appearance ID as evidence. Any new unknown stops this intent;
  // neither observation nor mutation is automatically repeated from catch.
  {
    const unlisten = listen
      ? await listen("usb-sync-progress", (event) => {
        if (!isCurrent(followIntentId)) return;
        const progress = event.payload || {};
        if (progress.stage) {
          // Pre-transfer steps have no byte progress; name the step instead
          // of showing a frozen 0%.
          if (!Object.hasOwn(APPEARANCE_SYNC_STAGE_TEXT, progress.stage)) return;
          let text = APPEARANCE_SYNC_STAGE_TEXT[progress.stage];
          const erased = progress.erasePercent;
          // This percentage refers to flash erasure only. Never count it as
          // bytes transferred or use it for the upload's speed and ETA.
          if (progress.stage === "erasing_raw" && Number.isInteger(erased) && erased >= 0 && erased <= 100) {
            text = `正在擦除旧视频素材 · 已擦除 ${erased}%`;
          }
          onProgress?.({ type: "info", stage: progress.stage, text, indeterminate: true });
          return;
        }
        const currentFile = Number(progress.currentFile || 0);
        const totalFiles = Number(progress.totalFiles || 0);
        const bytesSent = Number(progress.bytesSent || 0);
        const bytesTotal = Number(progress.bytesTotal || 0);
        if (!Number.isSafeInteger(bytesSent) || !Number.isSafeInteger(bytesTotal)
            || bytesSent <= 0 || bytesSent > bytesTotal) return;
        const percent = Math.round((bytesSent / bytesTotal) * 100);
        const linkLabel = confirmedUsb?.transport === "ble" ? "蓝牙" : "USB";
        onProgress?.({
          type: "info",
          text: `${linkLabel} 传输中… ${currentFile}/${totalFiles} 个素材 (${formatBytes(bytesSent)}/${formatBytes(bytesTotal)}) ${percent}%`,
          currentFile,
          totalFiles,
          bytesSent,
          bytesTotal,
          percent,
        });
      })
      : () => {};
    try {
      requireCurrent();
      onSubmit?.();
      const result = await invoke("usb_sync_appearance", {
        appearanceId: appearance.id,
        boardDeviceId: targetBoardDeviceId,
        requestId: followIntentId,
        expectedConnectionId: confirmedUsb.connectionId,
        expectedBootId: bootId(confirmedUsb),
      });
      if (result?.ok !== true) {
        throw new Error(result?.error || "同步失败");
      }
      notice = result?.reusedSlot
        ? `已确认「${appearance.name}」从设备缓存切换，无需重新传输素材。`
        : `已确认「${appearance.name}」素材，USB 同步 ${result?.fileCount || 0} 个素材 (${formatBytes(result?.byteCount || 0)})`;
    } catch (err) {
      const detail = err?.message || String(err);
      const unknown = detail.startsWith("APPEARANCE_RESULT_UNKNOWN:");
      const notSubmitted = detail.startsWith("APPEARANCE_NOT_SUBMITTED:");
      if (!unknown && detail.includes(APPEARANCE_SYNC_CANCELLED_MESSAGE)) {
        throw new Error(APPEARANCE_SYNC_CANCELLED_MESSAGE);
      }
      if (notSubmitted && /^APPEARANCE_NOT_SUBMITTED:\s*P4 appearance videos require \d{1,12} bytes but the custom slot only has \d{1,12} bytes$/.test(detail)) {
        const error = new Error("形象视频超出设备可用空间，尚未传输。请确认设备分区和形象素材大小。");
        error.code = "appearance-capacity-exceeded";
        error.outcome = "not_submitted";
        throw error;
      }
      if (notSubmitted && /^APPEARANCE_NOT_SUBMITTED:\s*appearance_slot_query_(busy|timeout)$/.test(detail)) {
        const error = appearanceConfirmationRequired(true);
        error.message = detail.endsWith("_busy")
          ? "设备正在处理存储操作，本次切换尚未提交。请稍候再试。"
          : "设备未确认形象槽位，本次切换尚未提交。请保持 USB 连接后再试。";
        throw error;
      }
      // The durable unknown latch may predate this click. Do not claim this
      // request uploaded anything, expose native codes, or infer old image state.
      throw appearanceConfirmationRequired(notSubmitted);
    } finally {
      try { unlisten(); } catch { /* listener cleanup must not replace the device result */ }
    }
  }

  requireCurrent();
  return { notice };
}

export function readActiveAppearanceId() {
  try {
    return localStorage.getItem(ACTIVE_APPEARANCE_KEY) || "";
  } catch {
    return "";
  }
}
