/**
 * [Input] pipeline output or direct uploaded video bytes plus per-family manifest metadata.
 * [Output] cached local filesystem persistence, synchronous cached list reads, staged local MP4 imports,
 *          built-in appearance fallback/override merging, immediate P4-ready preparation after media mutations,
 *          source-preview/audio cue asset URLs, blob URL readers, and the per-appearance 人设与声音 document
 *          (`persona-voice.json`, normalized onto every record as `personaVoice`; new appearances are
 *          marked "persona setup pending" until saved). Successful saves refresh device-context
 *          consumers immediately and queue the saved persona/voice for an active conversation.
 *          Saved community profiles supply the local title and introduction. New documents omit volume; realtime volume is persisted globally by the native layer.
 *          Only reserved upload names are written. Permission failures omit the user's local path.
 *          Local deletion requires the same reservation that protected device reset.
 * [Pos] lib node in pc/src/lib
 * [Sync] If this file changes, update this header and any UI components that consume the appearance manifest shape.
 */

import { requireDeletion } from "./appearance-jobs.js";
import {saveGlobalAudioCue,removeGlobalAudioCue} from "./global-audio-cues.js";
import {
  BaseDirectory,
  exists,
  mkdir,
  readFile,
  readTextFile,
  remove,
  writeFile,
  writeTextFile,
} from "@tauri-apps/plugin-fs";
export { readFile as readAppearanceFile };
import { appLocalDataDir, join } from "@tauri-apps/api/path";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { createAsyncCache } from "./client-cache.js";
import { extensionFromMime } from "./avatar-pipeline/image.js";
import { FAMILIES } from "./avatar-pipeline/families.js";
import {
  BUILTIN_TERRIER_APPEARANCE_ID,
  createBuiltinTerrierAppearance,
  defaultAudioCueSrcForFamily,
} from "./builtin-appearances.js";
import {
  PERSONA_VOICE_FILE,
  PERSONA_VOICE_SCHEMA_VERSION,
  clearPersonaSetupPending,
  markPersonaSetupPending,
  normalizePersonaVoice,
  withAppearancePersona,
  emitPersonaVoiceUpdated,
} from "./persona-voice.js";

const ROOT_DIR = "custom-appearances";
const MANIFEST_FILE = "manifest.json";
const VIDEO_DIR = "videos";
const BUILTIN_AUDIO_OVERRIDE_FILE = "audio-overrides.json";
const APPEARANCE_LIST_CACHE_TTL_MS = 30_000;
const appearanceListCache = createAsyncCache({ ttlMs: APPEARANCE_LIST_CACHE_TTL_MS });

function uuid() {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
    return crypto.randomUUID();
  }
  return `app-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
}

async function prepareP4Appearance(appearanceId) {
  return invoke("prepare_p4_appearance", { appearanceId });
}
export async function prepareSavedAppearance(appearanceId) {
  const result=await prepareP4Appearance(appearanceId);
  invalidateAppearanceCache();return result;
}

async function ensureRoot() {
  const has = await exists(ROOT_DIR, { baseDir: BaseDirectory.AppLocalData });
  if (!has) await mkdir(ROOT_DIR, { baseDir: BaseDirectory.AppLocalData, recursive: true });
}

async function ensureAppearanceDir(appearanceId) {
  await ensureRoot();
  const dir = `${ROOT_DIR}/${appearanceId}`;
  const has = await exists(dir, { baseDir: BaseDirectory.AppLocalData });
  if (!has) await mkdir(dir, { baseDir: BaseDirectory.AppLocalData, recursive: true });
  const videosDir = `${dir}/${VIDEO_DIR}`;
  const hasVideos = await exists(videosDir, { baseDir: BaseDirectory.AppLocalData });
  if (!hasVideos) await mkdir(videosDir, { baseDir: BaseDirectory.AppLocalData, recursive: true });
  return dir;
}


async function absolutePathFor(relative) {
  return join(await getRoot(), relative);
}

let cachedRoot = null;
async function getRoot() {
  if (cachedRoot) return cachedRoot;
  cachedRoot = await appLocalDataDir();
  return cachedRoot;
}

async function readBuiltinAudioOverrides() {
  const rel = `${ROOT_DIR}/${BUILTIN_TERRIER_APPEARANCE_ID}/${BUILTIN_AUDIO_OVERRIDE_FILE}`;
  try {
    const raw = await readTextFile(rel, { baseDir: BaseDirectory.AppLocalData });
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : {};
  } catch {
    return {};
  }
}


async function readPersonaVoiceDocument(appearanceId) {
  const rel = `${ROOT_DIR}/${appearanceId}/${PERSONA_VOICE_FILE}`;
  try {
    const raw = await readTextFile(rel, { baseDir: BaseDirectory.AppLocalData });
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : null;
  } catch {
    return null;
  }
}

function attachPersonaVoice(record, document) {
  const personaVoice = normalizePersonaVoice(document, {
    name: record.name, description: record.description, isBuiltin: record.type === "builtin",
  });
  return withAppearancePersona(record, personaVoice, Boolean(document?.updated_at));
}

/** Read the normalized 人设与声音 of one appearance (defaults when nothing is saved yet). */
export async function readPersonaVoice(appearanceId) {
  const record = await getAppearance(appearanceId);
  return record.personaVoice;
}

/**
 * Persist the 人设与声音 document for one appearance (built-in Terrier included: the
 * document lives beside its audio overrides and survives manifest regeneration).
 */
export async function savePersonaVoice(appearanceId, input) {
  if (!appearanceId) throw new Error("missing appearance id");
  const isBuiltin = appearanceId === BUILTIN_TERRIER_APPEARANCE_ID;
  const normalized = normalizePersonaVoice(input, { isBuiltin });
  const { volume: _legacyVolume, ...appearanceVoice } = normalized.voice;
  const document = {
    schema_version: PERSONA_VOICE_SCHEMA_VERSION,
    persona: normalized.persona,
    voice: appearanceVoice,
    updated_at: new Date().toISOString(),
  };
  await ensureRoot();
  const dir = `${ROOT_DIR}/${appearanceId}`;
  const has = await exists(dir, { baseDir: BaseDirectory.AppLocalData });
  if (!has) await mkdir(dir, { baseDir: BaseDirectory.AppLocalData, recursive: true });
  await writeTextFile(`${dir}/${PERSONA_VOICE_FILE}`, JSON.stringify(document, null, 2), {
    baseDir: BaseDirectory.AppLocalData,
  });
  clearPersonaSetupPending(appearanceId);
  invalidateAppearanceCache();
  const saved = { ...normalized, configured: true };
  emitPersonaVoiceUpdated(appearanceId, saved);
  try {
    await invoke("realtime_chat_update_persona", {
      input: { boardDeviceId: "", appearanceId },
    });
  } catch (error) {
    const failure = new Error("人设和音色已保存，当前对话未能应用。重新开始对话即可使用新设置。", { cause: error });
    failure.personaSaved = true;
    throw failure;
  }
  return saved;
}

function appLocalAudioSrc(audioPath, root) {
  if (!audioPath || !root) return "";
  try {
    return convertFileSrc(joinPosix(root, audioPath));
  } catch {
    return "";
  }
}

async function getBuiltinTerrierAppearance() {
  const [overrides, root, persona] = await Promise.all([
    readBuiltinAudioOverrides(), getRoot().catch(() => ""), readPersonaVoiceDocument(BUILTIN_TERRIER_APPEARANCE_ID),
  ]);
  return builtinTerrierRecord(overrides, root, persona);
}

function builtinTerrierRecord(overrides, root, persona) {
  const record = createBuiltinTerrierAppearance();
  record.families = record.families.map((familyRecord) => {
    const overridePath = overrides[familyRecord.family];
    if (!overridePath) return familyRecord;
    return {
      ...familyRecord,
      audioPath: overridePath,
      audioSrc: appLocalAudioSrc(overridePath, root),
      audioDefault: false,
    };
  });
  return attachPersonaVoice(record, persona);
}

function withDefaultAudioCues(record) {
  return {
    ...record,
    families: (record.families || []).map((familyRecord) => {
      if (!familyRecord.ok || familyRecord.audioPath || familyRecord.audioSrc) return familyRecord;
      const audioSrc = defaultAudioCueSrcForFamily(familyRecord.family);
      if (!audioSrc) return familyRecord;
      return {
        ...familyRecord,
        audioSrc,
        audioDefault: true,
      };
    }),
  };
}

function buildUploadedVideoFamilies(selectedFamily, videoRel, originalFilename = "") {
  return FAMILIES.map((definition) => {
    const prompt = `用户上传的 ${definition.family} 状态视频`;
    if (definition.family === selectedFamily) {
      return {
        family: definition.family,
        ok: definition.family === selectedFamily,
        prompt,
        videoPath: videoRel,
        taskId: `local-upload-${Date.now().toString(36)}`,
        videoUrl: originalFilename || "",
      };
    }
    return {
      family: definition.family,
      ok: definition.family === selectedFamily,
      prompt,
      error: "尚未上传状态视频",
    };
  });
}

/**
 * Persist a freshly generated appearance.
 *
 * @param {{
 *   appearanceName?: string,
 *   personality?: string,
 *   provider: string,
 *   model?: string,
 *   baseUrl?: string,
 *   thinkingModel?: string,
 *   persona: object,
 *   imagePayload: { bytes: Uint8Array, mime: string, filename: string },
 *   families: Array<{ family: string, prompt: string, ok: boolean, videoBytes?: Uint8Array, error?: string, taskId?: string, videoUrl?: string }>,
 * }} input
 * @returns {Promise<AppearanceRecord>}
 */
export async function saveAppearance(input) {
  const id = input.appearanceId || uuid();
  if (!/^[a-zA-Z0-9-]+$/.test(id)) throw new Error("invalid appearance id");
  const dir = await ensureAppearanceDir(id);

  const ext = extensionFromMime(input.imagePayload.mime);
  const sourceRel = `${dir}/source${ext}`;
  await writeFile(sourceRel, input.imagePayload.bytes, { baseDir: BaseDirectory.AppLocalData });
  if (input.originalImagePayload) {
    await writeFile(`${dir}/original${extensionFromMime(input.originalImagePayload.mime)}`, input.originalImagePayload.bytes, { baseDir: BaseDirectory.AppLocalData });
  }

  const familiesOut = [];
  for (const f of input.families) {
    if (f.ok && f.videoBytes) {
      const videoRel = `${dir}/${VIDEO_DIR}/${f.family}.mp4`;
      await writeFile(videoRel, f.videoBytes, { baseDir: BaseDirectory.AppLocalData });
      familiesOut.push({
        family: f.family,
        ok: true,
        prompt: f.prompt,
        videoPath: videoRel,
        taskId: f.taskId,
        videoUrl: f.videoUrl,
      });
    } else {
      familiesOut.push({
        family: f.family,
        ok: false,
        prompt: f.prompt,
        error: f.error,
      });
    }
  }

  const manifest = {
    schema_version: 1,
    id,
    type: "custom",
    name: input.appearanceName?.trim() || "未命名形象",
    description: input.personality?.trim() || "",
    provider: input.provider,
    model: input.model || "",
    base_url: input.baseUrl || "",
    thinking_model: input.thinkingModel || "",
    persona: input.persona || {},
    source_image: sourceRel,
    source_mime: input.imagePayload.mime,
    families: familiesOut,
    created_at: new Date().toISOString(),
  };

  await writeTextFile(`${dir}/${MANIFEST_FILE}`, JSON.stringify(manifest, null, 2), {
    baseDir: BaseDirectory.AppLocalData,
  });
  if(!input.deferPreparation)await prepareP4Appearance(id);

  invalidateAppearanceCache();
  markPersonaSetupPending(id);
  return attachPersonaVoice(toRecord(manifest, await absolutePathFor(dir), await getRoot()), null);
}

/**
 * Persist a user-uploaded MP4 as a custom appearance. The selected family gets
 * the uploaded video immediately; the other known state slots stay present so
 * the detail page can add or replace them one by one.
 *
 * @param {{
 *   appearanceName?: string,
 *   description?: string,
 *   family?: string,
 *   videoBytes: Uint8Array,
 *   originalFilename?: string,
 * }} input
 * @returns {Promise<AppearanceRecord>}
 */
export async function saveUploadedVideoAppearance(input) {
  if (!input?.videoBytes?.byteLength) throw new Error("请先选择一个 MP4 状态视频。");
  const selectedFamily = input.family || FAMILIES[0]?.family || "working";
  if (!FAMILIES.some(item => item.family === selectedFamily)) throw new Error("请选择有效的动作。");
  const id = uuid();
  const dir = `${ROOT_DIR}/${id}`;
  const videoRel = `${dir}/${VIDEO_DIR}/${selectedFamily}.mp4`;

  const manifest = {
    schema_version: 1,
    id,
    type: "custom",
    name: input.appearanceName?.trim() || input.originalFilename?.replace(/\.mp4$/i, "") || "上传视频形象",
    description: input.description?.trim() || "自定义上传视频形象",
    provider: "local-upload",
    model: "uploaded-mp4",
    base_url: "",
    thinking_model: "",
    persona: {},
    source_image: "",
    source_mime: "",
    families: buildUploadedVideoFamilies(selectedFamily, videoRel, input.originalFilename),
    created_at: new Date().toISOString(),
  };

  const options = { baseDir: BaseDirectory.AppLocalData };
  await ensureRoot();
  // A non-recursive mkdir reserves only this import. Never clean up a
  // pre-existing appearance or a committed import whose IPC reply was lost.
  await mkdir(dir, options);
  try {
    await mkdir(`${dir}/${VIDEO_DIR}`, options);
    await writeFile(videoRel, input.videoBytes, { baseDir: BaseDirectory.AppLocalData });
    await writeTextFile(`${dir}/pending-upload.json`, JSON.stringify(manifest, null, 2), options);
    await prepareP4Appearance(id);
  } catch (error) {
    const published = await exists(`${dir}/${MANIFEST_FILE}`, options).catch(() => null);
    if (published === false) await remove(dir, { ...options, recursive: true }).catch(() => {});
    if (!published) throw error;
  }

  invalidateAppearanceCache();
  markPersonaSetupPending(id);
  return attachPersonaVoice(toRecord(manifest, await absolutePathFor(dir), await getRoot()), null);
}

/**
 * Read all stored appearances from disk.
 *
 * @returns {Promise<AppearanceRecord[]>}
 */
async function readAppearanceRecords() {
  let snapshot;
  try {
    snapshot = await invoke("list_appearance_sources");
    if (!Array.isArray(snapshot?.sources)) throw new Error("形象清单无效");
  } catch (err) {
    console.warn("Failed to read app-local appearances; using built-ins only:", err);
    return [await getBuiltinTerrierAppearance()];
  }
  const results = [];
  for (const { manifest, absoluteDir, persona } of snapshot.sources) {
    try {
      results.push(attachPersonaVoice(toRecord(manifest, absoluteDir, snapshot.root), persona));
    } catch (err) {
      console.warn("Failed to load appearance manifest:", absoluteDir, err);
    }
  }
  results.sort((a, b) => String(b.created_at || "").localeCompare(String(a.created_at || "")) ||
    String(a.id || "").localeCompare(String(b.id || "")));
  const builtin = builtinTerrierRecord(snapshot.builtinAudio || {}, snapshot.root, snapshot.builtinPersona);
  if (results[0]?.communityId) return [results[0], builtin, ...results.slice(1)];
  return [builtin, ...results];
}

/**
 * Read all stored appearances through a short-lived client cache.
 *
 * @param {{ force?: boolean }} options
 * @returns {Promise<AppearanceRecord[]>}
 */
export async function listAppearances({ force = false } = {}) {
  return appearanceListCache.get(readAppearanceRecords, { force });
}

export function getCachedAppearances() {
  return appearanceListCache.peek();
}

export function invalidateAppearanceCache() {
  appearanceListCache.invalidate();
}

export async function getAppearance(id) {
  if (id === BUILTIN_TERRIER_APPEARANCE_ID) {
    return getBuiltinTerrierAppearance();
  }
  const dir = `${ROOT_DIR}/${id}`;
  const text = await readTextFile(`${dir}/${MANIFEST_FILE}`, { baseDir: BaseDirectory.AppLocalData });
  const manifest = JSON.parse(text);
  const absDir = await absolutePathFor(dir);
  return attachPersonaVoice(toRecord(manifest, absDir, await getRoot()), await readPersonaVoiceDocument(id));
}


export async function deleteAppearance(id, lease) {
  requireDeletion(id, lease);
  const dir = `${ROOT_DIR}/${id}`;
  await remove(dir, { baseDir: BaseDirectory.AppLocalData, recursive: true });
  clearPersonaSetupPending(id);
  invalidateAppearanceCache();
}

/**
 * Read an app-local media file back into a Blob URL so UI previews can render
 * even when convertFileSrc() is unavailable or a packaged asset URL fails.
 */
export async function readAppearanceFileAsBlobUrl(filePath, mime = "application/octet-stream") {
  const bytes = await readFile(filePath, { baseDir: BaseDirectory.AppLocalData });
  const blob = new Blob([bytes], { type: mime });
  return URL.createObjectURL(blob);
}

/**
 * Read a video file back into a Blob URL so a <video> element can play it.
 * Useful when convertFileSrc() falls back to about:blank (e.g. dev:web mode).
 */
export async function readVideoAsBlobUrl(videoPath) {
  return readAppearanceFileAsBlobUrl(videoPath, "video/mp4");
}

export async function readAudioAsBlobUrl(audioPath) {
  return readAppearanceFileAsBlobUrl(audioPath, "audio/wav");
}

/**
 * Read the source image bytes back into memory (used by retry flow).
 */
export async function readAppearanceSourceImage(appearanceId) {
  const manifest = JSON.parse(
    await readTextFile(`${ROOT_DIR}/${appearanceId}/${MANIFEST_FILE}`, {
      baseDir: BaseDirectory.AppLocalData,
    }),
  );
  const bytes = await readFile(manifest.source_image, { baseDir: BaseDirectory.AppLocalData });
  return { bytes, mime: manifest.source_mime || "image/png" };
}

/**
 * Replace a single family's video (e.g. after a retry).
 */
export async function replaceFamilyVideo({ appearanceId, family, videoBytes, taskId, videoUrl, prompt, deferPreparation = false, expectedVideoPath }) {
  const dir = `${ROOT_DIR}/${appearanceId}`;
  const candidateId = crypto.randomUUID();
  const staging = `${dir}/${VIDEO_DIR}/.upload-${candidateId}`;
  const options = { baseDir: BaseDirectory.AppLocalData, createNew: true };
  await invoke("reserve_appearance_upload", { appearanceId, candidateId });
  let manifest;
  try {
    await writeFile(staging, videoBytes, options);
    manifest = await invoke("replace_appearance_family", {
      edit: { appearanceId, family, candidateId, prompt, taskId, videoUrl, deferPreparation, expectedVideoPath },
    });
  } catch (error) {
    await invoke("abandon_appearance_upload", { appearanceId, candidateId }).catch(() => {});
    if (String(error?.message || error).includes("此动作已被其他操作更新")) {
      throw Object.assign(new Error("此动作已被其他操作更新，已保留现有视频。"), { code: "APPEARANCE_EDIT_CONFLICT" });
    }
    if (/forbidden path/i.test(String(error?.message || error))) {
      const denied = new Error("客户端未获准写入动作暂存文件，原有视频已保留。");
      denied.code = "APPEARANCE_WRITE_DENIED";
      throw denied;
    }
    throw error;
  }
  invalidateAppearanceCache();
  return attachPersonaVoice(toRecord(manifest, await absolutePathFor(dir), await getRoot()), await readPersonaVoiceDocument(appearanceId));
}

// Compatibility callers also save global cues; these operations never prepare
// or modify a video's manifest or ready pack.
export async function replaceFamilyAudioCue({ appearanceId, family, audioBytes }) {
  await saveGlobalAudioCue(family,audioBytes);
  return getAppearance(appearanceId);
}
export async function removeFamilyAudioCue({ appearanceId, family }) {
  await removeGlobalAudioCue(family);
  return getAppearance(appearanceId);
}

/**
 * @typedef {{
 *   id: string,
 *   type: 'custom' | 'codex-import' | 'builtin',
 *   name: string,
 *   description: string,
 *   provider: string,
 *   model: string,
 *   thinking_model: string,
 *   persona: object,
 *   source_image?: string,
 *   source_image_src?: string,
 *   source_mime?: string,
 *   source_preview?: string,
 *   source_preview_src?: string,
 *   source_preview_mime?: string,
 *   families: Array<{ family: string, ok: boolean, prompt: string, videoPath?: string, videoSrc?: string, audioPath?: string, audioSrc?: string, error?: string, taskId?: string, videoUrl?: string }>,
 *   created_at: string,
 *   absolute_dir: string,
 * }} AppearanceRecord
 */

function joinPosix(a, b) {
  if (!a) return b;
  if (!b) return a;
  const left = a.replace(/[\\/]+$/, "");
  const right = b.replace(/^[\\/]+/, "");
  return `${left}/${right}`;
}

function toRecord(manifest, absDir, root) {
  const record = {
    ...manifest,
    absolute_dir: absDir,
  };
  // Pre-compute convertFileSrc URLs (only valid in Tauri runtime; in web preview these will be empty
  // strings and the UI will fall back to readVideoAsBlobUrl).
  try {
    if (manifest.source_image && root) {
      record.source_image_src = convertFileSrc(joinPosix(root, manifest.source_image));
    }
    if (manifest.source_preview && root) {
      record.source_preview_src = convertFileSrc(joinPosix(root, manifest.source_preview));
    }
    record.families = manifest.families.map((f) => {
      const next = { ...f };
      if (f.videoPath && root) {
        next.videoSrc = convertFileSrc(joinPosix(root, f.videoPath));
      }
      if (f.audioPath && root) {
        next.audioSrc = convertFileSrc(joinPosix(root, f.audioPath));
      }
      return next;
    });
  } catch {
    // convertFileSrc is unavailable in plain web context; UI will use readVideoAsBlobUrl instead.
  }
  return withDefaultAudioCues(record);
}
