// Local inspection failures only. No provider payloads, task identifiers, paths or messages.
import { FAMILIES } from "./families.js";
import { probeClip } from "./clip-diagnostic.js";

const SLOT = "pet-avatar-inspection-diagnostics-v1";
const LIMIT = 100;
const families = new Set(FAMILIES.map(({ family }) => family));
const sources = new Set(["media_error", "load_exception", "seek_exception", "frame_callback_exception", "other"]);
const containers = new Set(["mp4", "webm", "html", "json"]);
const structures = new Set(["complete", "truncated", "missing_boxes"]);
const codecs = new Set(["h264", "hevc", "av1", "vp9"]);
const stages = new Set(["input", "load", "seek", "frame", "canvas", "validate", "inspection"]);
const codes = new Set([
  "VIDEO_INSPECTION_INPUT_INVALID", "VIDEO_INSPECTION_EVENT_TIMEOUT", "VIDEO_INSPECTION_FRAME_TIMEOUT",
  "VIDEO_INSPECTION_DECODE_ERROR", "VIDEO_INSPECTION_CALLBACK_UNAVAILABLE",
  "VIDEO_INSPECTION_DIMENSIONS_INVALID", "VIDEO_INSPECTION_ASPECT_INVALID",
  "VIDEO_INSPECTION_BLACK_FRAME", "VIDEO_INSPECTION_LOCAL_ERROR",
]);
const integer = (value, max, min = 0) =>
  Number.isSafeInteger(value) && value >= min && value <= max ? value : null;

export function isInspectionFailure(stage, code) {
  return stages.has(stage) && codes.has(code);
}

function sanitize(value, family = value?.family, bytes = value?.bytes) {
  if (!isInspectionFailure(value?.stage, value?.code)) return null;
  return {
    // A legacy job's creation date is not the time its inspection failed.
    timestampMs: integer(value.timestampMs, Number.MAX_SAFE_INTEGER) ?? 0,
    family: families.has(family) ? family : "unknown",
    stage: value.stage,
    code: value.code,
    source: sources.has(value.source) ? value.source : "unknown",
    container: containers.has(value.container) ? value.container : "unknown",
    structure: structures.has(value.structure) ? value.structure : "unknown",
    codec: codecs.has(value.codec) ? value.codec : "unknown",
    mediaErrorCode: integer(value.mediaErrorCode, 4, 1),
    readyState: integer(value.readyState, 4),
    networkState: integer(value.networkState, 3),
    bytes: integer(bytes, 100 * 1024 * 1024),
    durationMs: integer(value.durationMs, 86400000),
    width: integer(value.width, 65535),
    height: integer(value.height, 65535),
  };
}

let recent;
function recentFailures() {
  if (!recent) {
    recent = [];
    try {
      const raw = globalThis.localStorage?.getItem(SLOT);
      const stored = raw && raw.length <= 65536 && JSON.parse(raw);
      if (Array.isArray(stored)) recent = stored.slice(-LIMIT).map(row => sanitize(row)).filter(Boolean);
    } catch { /* Private browsing and damaged caches must not interrupt generation. */ }
  }
  return recent;
}

// Snapshot before removeAttribute/load resets MediaError and dimensions. An
// unavailable property must not hide the other evidence or alter the verdict.
function read(get) {
  try { return get(); } catch { return null; }
}
export function recordInspectionFailure({ stage, code, family, source }, video, payload) {
  const seconds = read(() => video?.duration);
  const row = sanitize({
    ...read(() => probeClip(payload)),
    timestampMs: Date.now(), stage, code, family, source, bytes: payload?.byteLength,
    mediaErrorCode: read(() => video?.error?.code),
    readyState: read(() => video?.readyState),
    networkState: read(() => video?.networkState),
    durationMs: Number.isFinite(seconds) && seconds >= 0 ? Math.round(seconds * 1000) : null,
    width: read(() => video?.videoWidth),
    height: read(() => video?.videoHeight),
  });
  if (!row) return null;
  recent = [...recentFailures(), row].slice(-LIMIT);
  try { globalThis.localStorage?.setItem(SLOT, JSON.stringify(recent)); } catch { /* Keep the in-memory ring. */ }
  return { ...row };
}

// Probe only legacy failures without stored format evidence, one clip at a
// time. Never load every clip from a job or a clip outside its own namespace.
async function appendJob(rows, key, query, budget) {
  const job = await query(store => store.get(key));
  for (const [family, action] of Object.entries(job?.actions || {})) {
    const failure = action?.inspectionFailure;
    if (!failure) continue;
    const ref = action.videoRef;
    const row = sanitize(failure, family, failure.bytes ?? ref?.byteLength ?? action.videoBytes?.byteLength);
    if (!row) continue;
    rows.push(row);
    if (!Object.hasOwn(failure, "container") && row.bytes && row.bytes <= budget.bytes && budget.clips > 0) {
      budget.clips--;
      budget.bytes -= row.bytes;
      try {
        let payload = action.videoBytes;
        if (!payload && typeof ref?.tag === "string" && ref.tag.length <= 128 && ref.byteLength === row.bytes) {
          payload = await query(store => store.get("clip:" + JSON.stringify(key) + ":" + ref.tag));
        }
        if (payload?.byteLength === row.bytes) {
          const { container, structure, codec } = probeClip(payload);
          rows[rows.length - 1] = sanitize({ ...row, container, structure, codec });
        }
      } catch { /* Keep the original failure even when its video is unavailable. */ }
    }
    if (rows.length >= LIMIT) break;
  }
}

// v1 stores videos separately under clip: keys. Query only the current record,
// small archive summaries and selected jobs. Old archives may contain inline
// videos, so read one at a time and cap the number of unindexed records.
async function journalFailures(rows, budget) {
  const factory = globalThis.indexedDB;
  if (!factory) return;
  const name = "pet-avatar-generation";
  if (factory.databases && !(await factory.databases()).some(db => db.name === name)) return;
  if (budget.closed) return;
  const db = await new Promise((resolve, reject) => {
    const request = factory.open(name);
    // No migration or empty database on a fresh installation, including a
    // race with deletion after databases() and engines without that API.
    request.onupgradeneeded = () => request.transaction.abort();
    request.onerror = request.onblocked = () => reject(new Error("Journal unavailable"));
    request.onsuccess = () => {
      if (budget.closed) request.result.close();
      else resolve(request.result);
    };
  });
  budget.db = db;
  db.onversionchange = () => db.close();
  const query = operation => new Promise((resolve, reject) => {
    const tx = db.transaction("jobs", "readonly");
    const req = operation(tx.objectStore("jobs"));
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
    tx.onabort = () => reject(tx.error);
  });
  await appendJob(rows, "current", query, budget);
  const archiveRange = IDBKeyRange.bound("archive:", "archive;", false, true);
  const summaryRange = IDBKeyRange.bound("summary:archive:", "summary:archive;", false, true);
  const [keys, summaries] = await Promise.all([
    query(store => store.getAllKeys(archiveRange, 512)),
    query(store => store.getAll(summaryRange, 512)),
  ]);
  const index = new Map(summaries.map(row => [row?.key, row]));
  const failed = [], legacy = [];
  for (const key of keys) {
    const summary = index.get(key);
    if (!summary) {
      if (legacy.length < 8) legacy.push(key);
    } else if (summary.localInspectionNotice || (!Object.hasOwn(summary, "localInspectionNotice") &&
        !summary.finished && (summary.status === "failed" || summary.failed > 0))) {
      failed.push(key);
    }
  }
  failed.sort((a, b) => (index.get(b).createdAt || 0) - (index.get(a).createdAt || 0));
  for (const key of [...failed.slice(0, LIMIT), ...legacy]) {
    if (rows.length >= LIMIT) break;
    await appendJob(rows, key, query, budget);
  }
}

export async function getAppearanceDiagnostics(onIncomplete = () => {}) {
  const rows = [];
  const budget = { clips: 3, bytes: 64 * 1024 * 1024 };
  let timer;
  try {
    await Promise.race([
      journalFailures(rows, budget),
      new Promise(resolve => { timer = setTimeout(() => { onIncomplete(); resolve(); }, 2000); }),
    ]);
  } catch { onIncomplete(); /* The rest of the export remains available. */ }
  finally {
    clearTimeout(timer);
    budget.closed = true;
    budget.db?.close();
  }
  const unique = new Map();
  for (const row of [...rows, ...recentFailures()]) {
    const safe = sanitize(row);
    if (safe) unique.set(JSON.stringify(safe), safe);
  }
  const ordered = [...unique.values()].sort((a, b) => b.timestampMs - a.timestampMs);
  // Keep the current legacy failure visible even if repeated failures have
  // filled the ring since the task was created. Unknown times sort last.
  if (ordered.length <= LIMIT) return ordered;
  const legacy = ordered.filter(row => !row.timestampMs);
  const dated = ordered.filter(row => row.timestampMs).slice(0, LIMIT - Math.min(10, legacy.length));
  return [...dated, ...legacy].slice(0, LIMIT);
}
