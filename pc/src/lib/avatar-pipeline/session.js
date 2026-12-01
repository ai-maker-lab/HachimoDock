/** Durable generation checkpoint, private to this app origin. No credentials.
 * IDB transactions atomically commit source/reference images, prompts and cloud IDs.
 * A submission intent without an ID is deliberately not replayable. */
import { CUSTOM_GENERATION_FAMILIES } from "./families.js";
import { QUALITY_REVIEW_VERSION } from "./quality.js";
import { DEFAULT_VOLCANO_IMAGE_MODEL } from "./providers/volcano-image.js";

// Reconstruct display state from durable evidence, never from an absent UI progress object.
// No raw provider errors, titles, URLs or media are exposed by this summary.
export function localVideoInspectionNotice(session) {
  const failed=Object.values(session?.actions||{}).some(action=>action?.videoBytes?.byteLength>0 && (
    action.inspectionFailure || (action.failed && !action.inspection && !action.validated && !action.qualityIntent)));
  return failed ? "视频已生成并保存，本地视频检查未通过。恢复将复用已有视频，不会重新生成该片段。" : "";
}

export function rejectedStartFrames(session) {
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
        action.startFrameQualityVersion === QUALITY_REVIEW_VERSION) rejected++;
    else if (action.startFrameIntent && !action.startFrameResult && !action.startFrameRaw && !action.startFrame) unknown++;
    else return "";
  }
  return [
    rejected && `${rejected} 个动作的首帧未通过检查，可在形象详情中单独重做。`,
    unknown && `${unknown} 个动作的首帧请求结果未知，原请求可能已计费。`,
  ].filter(Boolean).join(" ");
}

export function summarizeGenerationSession(session) {
  const ids = session.manifest?.entries?.map(e => e.family) || CUSTOM_GENERATION_FAMILIES.map(e => e.family);
  const actions = session.actions || {};
  const hasResult = id => actions[id]?.videoBytes?.byteLength > 0 ||
    (session.finished === true && actions[id]?.videoArchived === true);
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
  const families = Object.fromEntries(ids.map(id => [id, { status: hasResult(id) ? "done" : actions[id]?.failed ? "failed" : actions[id]?.taskId ? "polling" : "pending" }]));
  const localInspectionNotice=localVideoInspectionNotice(session);
  if(status==="failed" && localInspectionNotice)label="视频已保存，本地检查未通过";
  const manualNotice = manualActionNotice(session, ids, actions);
  if (manualNotice) label = "部分已保存，剩余动作需单独处理";
  return { sessionId: session.id, status, label, completed, total, failed, families, localInspectionNotice, manualNotice, unknownFrames: unknownStartFrames(session), rejectedFrames: rejectedStartFrames(session) };
}

export function canAutoResume(session) {
  if(!session?.automatic || session.finished || session.dismissed || session.pausedByUser || (session.autoResumes||0)>=3)return false;
  if(['failed','conversion_failed'].includes(session.phase))return false;
  if(session.imageIntent&&!session.reference&&!session.imageResult || session.thinkingIntent&&!session.manifest || session.referenceQualityIntent&&!session.referenceQuality)return false;
  if(session.referenceQuality?.pass===false)return false;
  return !Object.values(session.actions||{}).some(a=>a.failed || a.quality?.pass===false || a.qualityIntent&&!a.quality || a.intent&&!a.taskId&&!a.videoBytes
    || a.startFrameIntent&&!a.startFrameRaw&&!a.startFrameResult || a.startFrameQuality?.pass===false || a.startFrameQualityIntent&&!a.startFrameQuality);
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
  if (action?.taskId && provider === "volcengine") return;
  if (action?.intent) throw new Error("此动作曾提交，但无法确认云端结果；不会自动重复收费。请先在服务控制台核对，再决定单独重做。");
}

// A new, explicit user request may replace pre-video work. Never discard an
// accepted/unknown video submission or a partially saved appearance implicitly.
export function generationSessionNeedsProtection(session) {
  if (!session || session.finished || session.dismissed) return false;
  if (session.appearanceId || session.reference || session.imageResult) return true;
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

export async function loadGenerationSession(key = "current") {
  const db = await database();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readonly");
      const request = tx.objectStore("jobs").get(key);
      tx.oncomplete = () => resolve(request.result || null);
      tx.onabort = () => reject(new Error("读取生成任务失败"));
    });
  } finally { db.close(); }
}

export async function listGenerationHistory() {
  const db = await database();
  try {
    return await new Promise((resolve, reject) => {
      const tx = db.transaction("jobs", "readonly");
      const store = tx.objectStore("jobs");
      let currentId;
      const rows = [];
      const cursor = store.openCursor();
      cursor.onsuccess = () => {
        const entry = cursor.result;
        if (!entry) return;
        if (entry.key === "current" || String(entry.key).startsWith("archive:")) {
          const s = entry.value;
          const summary = summarizeGenerationSession(s);
          if (entry.key === "current") currentId = s.id;
          if (entry.key !== "current" || summary.manualNotice) rows.push({ appearanceId: s.appearanceId, key: entry.key, id: s.id, appearanceName: s.appearanceName,
            createdAt: s.createdAt, finished: !!s.finished, dismissed: !!s.dismissed,
            ...summary });
        }
        entry.continue();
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
    if (!action?.videoBytes?.byteLength) continue;
    const { videoBytes, videoUrl, ...metadata } = action;
    actions ??= { ...session.actions };
    actions[id] = { ...metadata, videoArchived: true };
  }
  return actions ? { ...session, actions } : session;
}

function writeTransaction(db, update) {
  return new Promise((resolve, reject) => {
    const tx = db.transaction("jobs", "readwrite");
    let requestError;
    tx.onerror = event => { requestError ??= event.target.error; };
    tx.onabort = () => reject(requestError || tx.error || new Error("事务已中止"));
    tx.oncomplete = resolve;
    update(tx.objectStore("jobs"));
  });
}

function compactOldArchives(store) {
  const request = store.openCursor(IDBKeyRange.bound("archive:", "archive;"));
  request.onsuccess = () => {
    const cursor = request.result;
    if (!cursor) return;
    const previous = cursor.value;
    const compact = compactFinishedSession(previous);
    if (compact !== previous) cursor.update(compact);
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
      await writeTransaction(db, update);
    }
  } catch (error) {
    const reason = error?.name === "QuotaExceededError"
      ? "本地任务存储配额不足。" : "本地任务记录写入失败。";
    throw new Error(message + reason, { cause: error });
  } finally { db.close(); }
}

export function saveGenerationSession(session) {
  return writeJournal(store => store.put(compactFinishedSession(session), "current"),
    "保存生成任务失败，后续付费请求已停止。");
}

// Archive the previous task and replace it in the same transaction.
export function beginGenerationSession(session) {
  return writeJournal(store => {
    const request = store.get("current");
    request.onsuccess = () => {
      const previous = request.result;
      if (previous && previous.id !== session.id) {
        store.put(compactFinishedSession(previous), `archive:${previous.id || crypto.randomUUID()}`);
      }
      store.put(compactFinishedSession(session), "current");
    };
  }, "无法保留任务记录，新任务尚未提交。");
}
