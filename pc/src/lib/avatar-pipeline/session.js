/** Durable generation checkpoint, private to this app origin. No credentials.
 * IDB transactions atomically commit source/reference images, prompts and cloud IDs.
 * A submission intent without an ID is deliberately not replayable. */
import { CUSTOM_GENERATION_FAMILIES } from "./families.js";
import { buildImagePayload } from "./image.js";
import { ACTION_REVIEW_VERSION } from "./quality.js";
import { canDriveFromReference, motionRepairFamilies } from "./motion-recovery.js";
import { DEFAULT_VOLCANO_IMAGE_MODEL } from "./providers/volcano-image.js";

// Reconstruct display state from durable evidence, never from an absent UI progress object.
// No raw provider errors, titles, URLs or media are exposed by this summary.
export function localVideoInspectionNotice(session) {
  const failed=Object.values(session?.actions||{}).some(action=>action?.videoBytes?.byteLength>0 && (
    action.inspectionFailure || (action.failed && !action.inspection && !action.validated && !action.qualityIntent && !action.motionQualityIntent && !action.motionQuality)));
  return failed ? "视频已生成并保存，本地视频检查未通过。恢复将复用已有视频，不会重新生成该片段。" : "";
}

export function rejectedStartFrames(session) {
  if (canDriveFromReference(session)) return [];
  if (!session?.distinctStartFrames || !session.appearanceId || !session.trialApproved ||
      !session.referenceApproved || session.config?.provider !== "volcengine") return [];
  return (session.manifest?.entries || []).map(entry => entry.family).filter(id => {
    const action = session.actions?.[id];
    return action?.startFrameQuality?.pass === false && !action.startFrameApproved &&
      !action.videoBytes?.byteLength && !action.taskId && !action.intent;
  });
}

export function unknownStartFrames(session) {
  if (!session.distinctStartFrames || session.config?.provider !== "volcengine" ||
      (session.appearanceId && ["converting", "conversion_failed"].includes(session.phase))) return [];
  return Object.entries(session.actions || {}).filter(([family, action]) =>
    (!session.frameRepair || session.frameRepair.families.includes(family)) &&
    action?.startFrameIntent && !action.startFrameResult && !action.startFrameRaw && !action.startFrame &&
    !action.intent && !action.taskId && !action.videoBytes && !action.videoArchived
  ).map(([family]) => family);
}

// Mirror the replay rules for paid first-frame requests and completed reviews.
function manualActionNotice(session, ids, actions) {
  if (session.phase !== "partial" || !session.appearanceId || !session.distinctStartFrames) return "";
  let rejected = 0, unknown = 0;
  for (const id of ids) {
    const action = actions[id];
    if (action?.videoBytes?.byteLength && !action.failed) continue;
    if (!action?.failed || action.deferred || action.videoBytes?.byteLength || action.taskId) return "";
    if (!action.startFrameApproved && action.startFrameQuality?.pass === false &&
        !canDriveFromReference(session) && action.startFrameQualityVersion === ACTION_REVIEW_VERSION) rejected++;
    else if (action.startFrameIntent && !action.startFrameResult && !action.startFrameRaw && !action.startFrame) unknown++;
    else return "";
  }
  return [
    rejected && `${rejected} 个动作的首帧未通过检查，可在形象详情中单独重做。`,
    unknown && `${unknown} 个动作的首帧请求结果未知，原请求可能已计费。`,
  ].filter(Boolean).join(" ");
}

export function canSaveCachedClip(action, automatic) {
  if (!action?.videoBytes?.byteLength || action.savedToAppearance) return false;
  // Older manual runs did not record a pending flag on a failed write.
  return action.validated === true || (!automatic && !action.reviewMotion && !action.failed);
}

// Only non-secret, provider-assigned UUIDs are permitted in job records.
// The image account can differ from the video account (e.g. Kling + Ark).
export function generationAccount(config, skipProcessing) {
  const revision = value => typeof value === "string" &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(value) ? value : "";
  const video = revision(config?.credentialVersion);
  const image = skipProcessing ? "" : revision(config?.imageEdit?.credentialVersion) ||
    (config?.provider === "volcengine" && !config.imageEdit?.apiKey ? video : "");
  return video && (skipProcessing || image) ? JSON.stringify([config.provider, video, image]) : "";
}

export function hasLocalWriteback(session) {
  return session?.manifest?.entries?.some(({family}) => {
    const action = session.actions?.[family];
    return canSaveCachedClip(action, session.automatic) &&
      (action.savedToAppearance === false || !session.appearanceId || action.validated);
  });
}

function supportsSavedProvider(session) {
  return ["volcengine", "kling"].includes(session.config?.provider);
}

export function summarizeGenerationSession(session) {
  const ids = session.manifest?.entries?.map(e => e.family) || CUSTOM_GENERATION_FAMILIES.map(e => e.family);
  const actions = session.actions || {};
  const motionRepairs = motionRepairFamilies(session);
  const motionResume = canDriveFromReference(session) && !session.dismissed && !session.finished &&
    ids.some(id => {
      const a = actions[id];
      return a?.startFrameQuality?.pass === false && !a.startFrameApproved &&
        !a.taskId && !a.intent && !a.videoBytes?.byteLength;
    });
  const hasResult = id => (actions[id]?.videoBytes?.byteLength > 0 && actions[id].savedToAppearance !== false &&
    (!actions[id].reviewMotion || actions[id].validated)) ||
    (session.finished === true && actions[id]?.videoArchived === true);
  const resumeOtherActions = motionRepairs.length > 0 && session.trialApproved === true &&
    ids.some(id => !motionRepairs.includes(id) && !hasResult(id));
  const completed = ids.filter(hasResult).length;
  const failed = ids.filter(id => actions[id]?.failed && !hasResult(id)).length;
  const total = ids.length;
  let status = "paused", label = "任务尚未完成";
  if (session.finished && completed === total) { status = "completed"; label = "生成完成"; }
  else if (session.dismissed) label = "已停止继续";
  else if (session.phase === "converting" || session.phase === "conversion_failed") label = "动画已保存，设备格式待完成";
  else if (session.phase === "waiting_network") label = "等待网络恢复，已提交任务不会重复生成";
  else if (session.terminalFailure || session.phase === "failed") { status = "failed"; label = completed ? "部分已保存，后续生成失败" : "生成失败"; }
  else if (completed > 0 && !session.trialApproved) label = "试片已保存，等待确认";
  else if (session.reference && !session.referenceApproved) label = "参考图已准备，等待确认";
  else if (completed > 0) label = "部分已保存，可继续";
  const families = Object.fromEntries(ids.map(id => {
    const action = actions[id];
    const done = hasResult(id);
    const status = done ? "done" : action?.failed ? "failed" : action?.deferred ? "deferred" : action?.taskId ? "polling"
      : action?.startFrameRaw || action?.startFrameApproved ? "frame_ready" : "pending";
    return [id, { status,
      ...(action?.motionAttempt ? { motionAttempt: action.motionAttempt } : {}),
      ...(done && action.motionQuality?.motionAdvisory ? { warning: action.motionQuality.motionAdvisory } : {}),
    }];
  }));
  const localInspectionNotice=localVideoInspectionNotice(session);
  if(status==="failed" && localInspectionNotice)label="视频已保存，本地检查未通过";
  const manualNotice = manualActionNotice(session, ids, actions);
  if (manualNotice) label = "部分已保存，剩余动作需单独处理";
  if (motionRepairs.length) label = "已保留待改进的动画，可单独补做";
  else if (motionResume) label = "可以复用已有角色图继续生成动作";
  else if (status === "failed" && session.appearanceId && !localInspectionNotice) {
    const pending = ids.filter(id => actions[id]?.savedToAppearance === false &&
      canSaveCachedClip(actions[id], session.automatic)).length;
    if (pending) label = `有 ${pending} 段动画已生成，恢复时会先保存到形象库`;
  }
  const conversionPending = ["conversion_failed", "converting"].includes(session.phase);
  const providerNotice = session.phase === "waiting_network" && !hasLocalWriteback(session) && !supportsSavedProvider(session)
    ? "该接口不支持恢复云端查询，请在原服务核对结果。" : "";
  if (providerNotice) label = providerNotice;
  if (conversionPending) label = session.conversionError || "动画已保存，设备格式待完成";
  if (session.conflictFamily) label = "此动作已手动更新，请选择要保留的视频";
  return { sessionId: session.id, localWriteback: hasLocalWriteback(session), conflictFamily: session.conflictFamily, conversionPending, providerNotice, status, label, completed, total, failed, families, motionRepairs, motionResume, resumeOtherActions, localInspectionNotice, manualNotice, unknownFrames: unknownStartFrames(session), rejectedFrames: rejectedStartFrames(session) };
}

export function canAutoResume(session) {
  if(!session?.automatic || session.finished || session.dismissed || session.pausedByUser || (session.autoResumes||0)>=3)return false;
  if (session.conflictFamily || ["failed","conversion_failed"].includes(session.phase)) return false;
  // Local conversion only reads the existing appearance, regardless of provider.
  if (session.appearanceId && session.phase === "converting") return true;
  if (!supportsSavedProvider(session)) return false;
  if(session.imageIntent&&!session.reference&&!session.imageResult || session.thinkingIntent&&!session.manifest || session.referenceQualityIntent&&!session.referenceQuality)return false;
  if(session.referenceQuality?.pass===false)return false;
  // Mixed batches can contain both a rejected clip and a paid job that is
  // still running. Only the latter may be polled by this network recovery.
  if (session.phase === "waiting_network" && session.trialApproved && session.referenceApproved &&
      session.reference?.bytes?.byteLength && session.config?.provider === "volcengine" &&
      session.manifest?.entries?.some(({family}) => {
        const a = session.actions?.[family];
        return a?.deferred && a.taskId && !a.videoBytes && !a.failed;
      })) return true;
  return !Object.values(session.actions||{}).some(a=>a.failed || a.quality?.pass===false || a.qualityIntent&&!a.quality || a.intent&&!a.taskId&&!a.videoBytes
    || a.motionQuality?.pass===false || a.motionQualityIntent&&!a.motionQuality&&!a.motionQualityResponse
    || (!a.useReferenceMotion && (a.startFrameIntent&&!a.startFrameRaw&&!a.startFrameResult ||
        a.startFrameQuality?.pass===false || a.startFrameQualityIntent&&!a.startFrameQuality)));
}
export function serialQueue() {
  let tail = Promise.resolve();
  return (operation) => {
    const result = tail.then(operation);
    tail = result.catch(() => {});
    return result;
  };
}

export function publicGenerationConfig(config = {}) {
  const saved = Object.fromEntries(["provider", "model", "thinkingModel", "fastGeneration", "duration", "resolution", "ratio", "generateAudio", "cameraFixed", "watermark", "seed", "endFrame"]
    .filter(key => config[key] !== undefined).map(key => [key, config[key]]));
  // Pin the effective non-secret model, using the same precedence as the runner.
  // Credentials and URL overrides never enter the durable task journal.
  const imageModel = config.imageEdit?.model || config.imageModel || DEFAULT_VOLCANO_IMAGE_MODEL;
  return { ...saved, imageModel: String(imageModel).trim() || DEFAULT_VOLCANO_IMAGE_MODEL };
}

export function resumeGenerationImageEdit(session, current = {}) {
  const model = typeof session?.config?.imageModel === "string" ? session.config.imageModel.trim() : "";
  if (model) return { ...current, model };
  // Legacy journals cannot identify which model produced cached paid results.
  // Conversion-only and explicit original-image tasks make no new image calls.
  const conversionOnly = session?.appearanceId && ["converting", "conversion_failed"].includes(session.phase);
  const originalOnly = session?.skipProcessing === true && session.distinctStartFrames !== true;
  if (conversionOnly || originalOnly) return { ...current };
  throw new Error("旧任务未记录图片模型，已有结果已保留；不会使用当前模型继续生成。请先核对已有结果，再单独重做未完成动作。");
}

export function assertResumableAction(action, provider) {
  if (action?.videoBytes) return;
  if (action?.taskId && (provider === "volcengine" || provider === "kling")) return;
  if (action?.intent) throw new Error("此动作曾提交，但无法确认云端结果；不会自动重复收费。请先在服务控制台核对，再决定单独重做。");
}

// A new, explicit user request may replace pre-video work. Never discard an
// accepted/unknown video submission or a partially saved appearance implicitly.
export function generationSessionNeedsProtection(session) {
  if (!session || session.finished || session.dismissed) return false;
  if (session.appearanceId || session.reference || session.imageIntent || session.imageResult) return true;
  return Object.values(session.actions || {}).some(action =>
    action && (action.intent || action.taskId || action.videoBytes || action.videoUrl || action.startFrameResult));
}

async function database() {
  if (!globalThis.indexedDB) throw new Error("本地任务存储不可用，已停止生成，避免无法恢复的付费请求。");
  return new Promise((resolve, reject) => {
    const request = indexedDB.open("pet-avatar-generation", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("jobs");
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(new Error("无法打开本地生成任务存储"));
  });
}

// Keep the v1 object store. The caller treats a downloaded Uint8Array as
// immutable and replaces it on repair. A tag is an identity, never proof of a
// committed write: the transaction checks the small set of durable keys first.
// Separate namespaces let an archive survive edits to a restored current job.
const clipTags = new WeakMap();
const clipPrefix = key => "clip:" + JSON.stringify(key) + ":";

function* clips(session) {
  for (const action of Object.values(session?.actions || {})) {
    if (action) yield action;
    if (action?.rejectedClip) yield action.rejectedClip;
  }
}

function putJournalEntry(store, key, entry, abort) {
  const prefix = clipPrefix(key);
  const payloads = new Map();
  // Detach only the action metadata. Neither the runner nor the quota retry
  // sees the disk representation, and the media bytes themselves are not copied.
  const record = { ...entry };
  if (entry.actions) {
    record.actions = Object.fromEntries(Object.entries(entry.actions).map(([family, action]) => [
      family, action && { ...action, ...(action.rejectedClip && { rejectedClip: { ...action.rejectedClip } }) },
    ]));
  }
  for (const clip of clips(record)) {
    if (clip.videoRef) throw new Error("任务摘要不能覆盖生成记录。");
    const bytes = clip.videoBytes;
    if (!bytes?.byteLength) continue;
    const tag = clipTags.get(bytes) || crypto.randomUUID();
    clipTags.set(bytes, tag);
    payloads.set(prefix + tag, bytes);
    clip.videoRef = { tag, byteLength: bytes.byteLength };
    delete clip.videoBytes;
  }
  store.put(record, key);
  const keys = store.getAllKeys(IDBKeyRange.bound(prefix, prefix + "\uffff"));
  keys.onsuccess = () => {
    try {
      for (const oldKey of keys.result) {
        if (!payloads.delete(oldKey)) store.delete(oldKey);
      }
      for (const [clipKey, bytes] of payloads) store.put(bytes, clipKey);
    } catch (error) { abort(error); }
  };
}

// Only use byte counts for summaries. No marker is exposed to a resumed run.
function summarySource(record) {
  if (!record?.actions) return record;
  const actions = { ...record.actions };
  for (const [family, action] of Object.entries(actions)) {
    if (action?.videoRef) actions[family] = { ...action, videoBytes: { byteLength: action.videoRef.byteLength } };
  }
  return { ...record, actions };
}

export async function loadGenerationSession(key = "current", { metadataOnly = false } = {}) {
  const db = await database();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readonly");
      const store = tx.objectStore("jobs");
      const request = store.get(key);
      let missing = false;
      request.onsuccess = () => {
        if (metadataOnly) return;
        for (const clip of clips(request.result)) {
          const ref = clip.videoRef;
          if (!ref) continue; // legacy inline media
          const media = store.get(clipPrefix(key) + ref.tag);
          media.onsuccess = () => {
            const bytes = media.result;
            if (!bytes?.byteLength || bytes.byteLength !== ref.byteLength) {
              missing = true;
              return;
            }
            clipTags.set(bytes, ref.tag);
            clip.videoBytes = bytes;
            delete clip.videoRef;
          };
        }
      };
      tx.oncomplete = () => missing
        ? reject(new Error("生成任务的视频记录不完整，已保留任务回执，未重新提交。"))
        : resolve((metadataOnly ? summarySource(request.result) : request.result) || null);
      tx.onabort = () => reject(new Error("读取生成任务失败"));
    });
  } finally { db.close(); }
}

function historyRow(record, key) {
  const s = summarySource(record);
  return { appearanceId: s.appearanceId, key, id: s.id, appearanceName: s.appearanceName,
    createdAt: s.createdAt, finished: !!s.finished, dismissed: !!s.dismissed,
    ...summarizeGenerationSession(s) };
}

// The optional archive index is committed alongside the paid checkpoint. Keep
// the v1 store and key format readable by existing installations. Older records
// need no eager migration and quota pressure must never evict recoverable work.
export async function listGenerationHistory() {
  const db = await database();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readonly");
      const store = tx.objectStore("jobs");
      const keys = store.getAllKeys();
      const rows = [];
      let currentId;
      keys.onsuccess = () => {
        const present = new Set(keys.result);
        for (const key of present) {
          if (key !== "current" && !String(key).startsWith("archive:")) continue;
          const index = "summary:" + key;
          const indexed = key !== "current" && present.has(index);
          const request = store.get(indexed ? index : key);
          request.onsuccess = () => {
            // An old summary may hide recovery behind the old redraw-only UI.
            // Read the authoritative entry only for those unfinished jobs.
            if (indexed && !request.result?.finished && !request.result?.dismissed &&
                !Array.isArray(request.result?.motionRepairs) &&
                (request.result?.manualNotice || request.result?.rejectedFrames?.length || request.result?.status === "failed")) {
              const job = store.get(key);
              job.onsuccess = () => { if (job.result) rows.push(historyRow(job.result, key)); };
              return;
            }
            const row = indexed ? request.result : historyRow(request.result, key);
            if (key === "current") currentId = row.id;
            if (key !== "current" || row.manualNotice) rows.push(row);
          };
        }
      };
      tx.oncomplete = () => resolve(rows.filter(s => s.key === "current" || s.id !== currentId)
        .sort((a,b) => (b.createdAt || 0) - (a.createdAt || 0)));
      tx.onabort = () => reject(new Error("读取生成历史失败"));
    });
  } finally { db.close(); }
}

// Completed appearances already own their videos. A URL alone is not proof
// that a download succeeded. Keep every recoverable checkpoint intact.
function compactFinishedSession(session) {
  if (!session?.finished || !session.appearanceId || session.phase !== "completed") return session;
  let actions;
  for (const [id, action] of Object.entries(session.actions || {})) {
    if (!action?.videoBytes?.byteLength || action.savedToAppearance === false ||
        (action.reviewMotion && !action.validated)) continue;
    const { videoBytes, videoUrl, ...metadata } = action;
    actions ??= { ...session.actions };
    actions[id] = { ...metadata, videoArchived: true };
  }
  return actions ? { ...session, actions } : session;
}

function withoutPickerFiles(session) {
  const { imageFile, ...entry } = session;
  if (entry.reference && Object.hasOwn(entry.reference, "source")) {
    const { source, ...reference } = entry.reference;
    entry.reference = reference;
  }
  return entry;
}

async function journalEntry(session) {
  const entry = withoutPickerFiles(compactFinishedSession(session));
  // Older checkpoints may only have a picker File whose backing file can disappear.
  if (!entry.finished && !entry.original?.bytes?.byteLength && session.imageFile instanceof Blob) {
    const original = await buildImagePayload(session.imageFile).catch(() => null);
    if (original?.bytes.byteLength) entry.original = original;
    else entry.originalUnavailable = true;
  }
  return entry;
}

function writeTransaction(db, update) {
  return new Promise((resolve, reject) => {
    const tx = db.transaction("jobs", "readwrite");
    let requestError;
    tx.onerror = event => { requestError ??= event.target.error; };
    tx.onabort = () => reject(requestError || tx.error || new Error("事务已中止"));
    tx.oncomplete = resolve;
    const abort = error => {
      requestError ??= error;
      tx.abort();
    };
    try { update(tx.objectStore("jobs"), abort); }
    catch (error) { abort(error); }
  });
}

function compactOldArchives(store) {
  const request = store.openCursor(IDBKeyRange.bound("archive:", "archive;"));
  request.onsuccess = () => {
    const cursor = request.result;
    if (!cursor) return;
    const previous = cursor.value;
    const compact = compactFinishedSession(previous);
    if (compact !== previous) cursor.update(withoutPickerFiles(compact));
    cursor.continue();
  };
}

async function writeJournal(update, message) {
  const db = await database();
  try {
    try {
      await writeTransaction(db, update);
    } catch (error) {
      if (error?.name !== "QuotaExceededError") throw error;
      await writeTransaction(db, compactOldArchives);
      // Spend the remaining quota on the checkpoint, never an optional index.
      await writeTransaction(db, (store, abort) => update(store, abort, false));
    }
  } catch (error) {
    const reasons = {
      QuotaExceededError: "本地任务存储配额不足。",
      JournalChangedError: "任务记录已变更，请重试。",
      DataError: "本地任务中有无法保存的数据。请重新选择参考图，或从已有结果继续。",
    };
    const reason = reasons[error?.name] || "本地任务记录写入失败。";
    throw new Error(message + reason, { cause: error });
  } finally { db.close(); }
}

export async function saveGenerationSession(session) {
  const entry = await journalEntry(session);
  entry.journalRevision = crypto.randomUUID();
  return writeJournal((store, abort) => putJournalEntry(store, "current", entry, abort),
    "保存生成任务失败，后续付费请求已停止。");
}

// Archive the previous task and replace it in the same transaction.
export async function beginGenerationSession(session) {
  const [previous, entry] = await Promise.all([loadGenerationSession(), journalEntry(session)]);
  const archive = previous && previous.id !== session.id ? await journalEntry(previous) : null;
  entry.journalRevision = crypto.randomUUID();
  return writeJournal((store, abort, withIndex = true) => {
    const request = store.get("current");
    request.onsuccess = () => {
      const current = request.result || null;
      if (Boolean(current) !== Boolean(previous) ||
          current?.id !== previous?.id || current?.journalRevision !== previous?.journalRevision) {
        const error = new Error("任务记录已变更，请重试。");
        error.name = "JournalChangedError";
        abort(error);
        return;
      }
      try {
        if (archive) {
          const key = "archive:" + (archive.id || crypto.randomUUID());
          putJournalEntry(store, key, archive, abort);
          if (withIndex) store.put(historyRow(archive, key), "summary:" + key);
          else store.delete("summary:" + key);
        }
        putJournalEntry(store, "current", entry, abort);
      } catch (error) { abort(error); }
    };
  }, "无法保留任务记录，新任务尚未提交。");
}


// Single-action receipts live alongside (never inside) the whole-set journal.
// CAS prevents two views from replacing the same pending intent after a read.
export async function openSingleActionJournal({ appearanceId, family }) {
  const key = "single:" + JSON.stringify([appearanceId, family]);
  const previous = await loadGenerationSession(key);
  let revision = previous?.journalRevision;
  async function checkpoint(entry) {
    const next = entry && { ...entry, journalRevision: crypto.randomUUID() };
    await writeJournal((store, abort) => {
      const request = store.get(key);
      request.onsuccess = () => {
        if (request.result?.journalRevision !== revision) {
          const error = new Error("动作记录已变化。");
          error.name = "JournalChangedError";
          abort(error);
          return;
        }
        try {
          if (next) store.put(next, key);
          else store.delete(key);
        } catch (error) { abort(error); }
      };
    }, "无法保存动作进度，已停止后续请求。");
    revision = next?.journalRevision;
  }
  return { previous, checkpoint };
}

export function chooseSingleAction(previous, input, confirm) {
  const { expectedVideoPath, prompt, providerConfig, skipProcessing } = input;
  if (previous?.videoBytes?.byteLength && previous.expectedVideoPath === expectedVideoPath) {
    return confirm("上次视频已下载，尚未写入形象。继续保存原视频吗？不会提交新请求。") ? previous : null;
  }
  const account = generationAccount(providerConfig, input.recoverOnly ? previous?.skipProcessing : skipProcessing);
  if (!account) throw Error("无法确认生成账号。请先在模型配置中保存所需的服务凭据。");
  if (input.recoverOnly && !previous) throw Error("此动作没有可恢复的记录。");
  if (previous) {
    const canRecover = previous.expectedVideoPath === expectedVideoPath && previous.account === account &&
      ["volcengine", "kling"].includes(previous.config.provider);
    if (canRecover && previous.taskId && confirm("已找到上次受理的视频任务。查询并保存原任务的结果吗？不会重复生成。")) return previous;
    if (canRecover && previous.stage === "image_ready" && previous.imageResult &&
        confirm("已找到上次处理的参考图。复用该图片和上次的动作描述继续生成视频吗？视频生成会产生费用。")) return previous;
    const reason = previous.account !== account ? "生成账号或图片配置已变化。" :
      previous.stage === "image" ? "上次图片处理请求结果未知。" :
      previous.stage === "video" ? "上次视频生成请求结果未知。" : "上次生成结果尚未保存到此动作。";
    if (input.recoverOnly) throw Error(reason + "未发起新请求。");
    if (!confirm(reason + "原请求可能已计费，请先核对服务商记录。仍要放弃上次恢复记录并重新提交可能收费的请求吗？")) return null;
  }
  return { id: crypto.randomUUID(), account, config: publicGenerationConfig(providerConfig),
    expectedVideoPath, prompt, skipProcessing, stage: "new" };
}
