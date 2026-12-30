/**
 * [Input] Tauri community_request IPC, convertFileSrc, and AppLocalData fs reads for public community preview clips.
 * [Output] Single-slot prioritized community preview cache with instant disk hydration, hover preemption, background prefetch, and bounded blob fallback.
 * [Pos] library node in pc/src/lib
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import { convertFileSrc } from "@tauri-apps/api/core";
import { appearanceRequest, readPreviewFile } from "./community-appearance.js";

const HASH_PATTERN = /^[a-f0-9]{64}$/;
const DEFAULT_PREFETCH_DELAY_MS = 550;
const DEFAULT_PREFETCH_RESUME_MS = 80;
const DEFAULT_MAX_BLOB_FALLBACKS = 10;
const MAX_HYDRATE_HASHES = 64;

function isValidHash(hash) {
  return typeof hash === "string" && HASH_PATTERN.test(hash);
}

function safeConvertFileSrc(filePath) {
  if (!filePath || typeof filePath !== "string") return "";
  try {
    const url = convertFileSrc(filePath);
    if (!url || url === "about:blank" || url.startsWith("about:")) return "";
    return url;
  } catch {
    return "";
  }
}

function decodeBase64ToBlobUrl(encoded, createObjectUrl) {
  if (!encoded || typeof encoded !== "string") return "";
  try {
    const bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
    if (!bytes.length) return "";
    return createObjectUrl(new Blob([bytes], { type: "video/mp4" }));
  } catch {
    return "";
  }
}

export function createCommunityPreviewManager(overrides = {}) {
  const request = overrides.request || appearanceRequest;
  const toAssetUrl = overrides.toAssetUrl || safeConvertFileSrc;
  const readFileBytes = overrides.readFileBytes || readPreviewFile;
  const createObjectUrl = overrides.createObjectUrl || ((blob) => URL.createObjectURL(blob));
  const revokeObjectUrl = overrides.revokeObjectUrl || ((url) => URL.revokeObjectURL(url));
  const prefetchDelayMs = overrides.prefetchDelayMs ?? DEFAULT_PREFETCH_DELAY_MS;
  const prefetchResumeMs = overrides.prefetchResumeMs ?? DEFAULT_PREFETCH_RESUME_MS;
  const maxBlobFallbacks = overrides.maxBlobFallbacks ?? DEFAULT_MAX_BLOB_FALLBACKS;
  const scheduleTimer = overrides.setTimeout || ((fn, ms) => setTimeout(fn, ms));
  const clearTimer = overrides.clearTimeout || ((id) => clearTimeout(id));

  const resolved = new Map(); // hash -> { path, relativePath, assetUrl }
  const blobFallbacks = new Map(); // hash -> blobUrl (LRU bounded)
  const blobInflight = new Map(); // hash -> Promise<string>
  const listeners = new Set();

  let inflight = null; // { hash, priority, promise }
  let activeHoverHash = "";
  let prefetchQueue = [];
  let prefetchTimer = null;
  let prefetchGeneration = 0;
  let pumping = false;

  function emit() {
    for (const listener of listeners) {
      try {
        listener();
      } catch {}
    }
  }

  function subscribe(listener) {
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  function clearPrefetchTimer() {
    if (prefetchTimer != null) {
      clearTimer(prefetchTimer);
      prefetchTimer = null;
    }
  }

  function getResolved(hash) {
    return isValidHash(hash) ? resolved.get(hash) || null : null;
  }

  function getBlobFallback(hash) {
    if (!isValidHash(hash) || !blobFallbacks.has(hash)) return "";
    const url = blobFallbacks.get(hash);
    blobFallbacks.delete(hash);
    blobFallbacks.set(hash, url);
    return url;
  }

  function storeBlobFallback(hash, url) {
    if (!isValidHash(hash) || !url) return "";
    if (blobFallbacks.has(hash)) {
      const prev = blobFallbacks.get(hash);
      if (prev && prev !== url) revokeObjectUrl(prev);
      blobFallbacks.delete(hash);
    }
    blobFallbacks.set(hash, url);
    while (blobFallbacks.size > maxBlobFallbacks) {
      const oldest = blobFallbacks.keys().next().value;
      if (oldest === hash && blobFallbacks.size === 1) break;
      const evictedUrl = blobFallbacks.get(oldest);
      blobFallbacks.delete(oldest);
      if (oldest === hash) {
        blobFallbacks.set(oldest, evictedUrl);
        break;
      }
      if (evictedUrl) revokeObjectUrl(evictedUrl);
      const entry = resolved.get(oldest);
      if (entry && !entry.path && !entry.assetUrl) resolved.delete(oldest);
    }
    return url;
  }

  function dropCachedEntry(hash) {
    if (!isValidHash(hash)) return;
    resolved.delete(hash);
    if (blobFallbacks.has(hash)) {
      const prev = blobFallbacks.get(hash);
      blobFallbacks.delete(hash);
      if (prev) revokeObjectUrl(prev);
    }
  }

  function recordResolved(hash, path, relativePath) {
    if (!isValidHash(hash) || !path) return null;
    const entry = {
      path,
      relativePath: relativePath || "",
      assetUrl: toAssetUrl(path),
    };
    resolved.set(hash, entry);
    emit();
    return entry;
  }

  async function hydrate(hashes = []) {
    const missing = [];
    const seen = new Set();
    for (const hash of hashes) {
      if (!isValidHash(hash) || seen.has(hash) || resolved.has(hash)) continue;
      seen.add(hash);
      missing.push(hash);
      if (missing.length >= MAX_HYDRATE_HASHES) break;
    }
    if (!missing.length) return resolved;
    try {
      const response = await request("appearancePreviewCacheStatus", { hashes: missing });
      const cached = response?.cached;
      let changed = false;
      if (cached && typeof cached === "object") {
        for (const [hash, info] of Object.entries(cached)) {
          if (!isValidHash(hash) || !info?.path) continue;
          resolved.set(hash, {
            path: info.path,
            relativePath: info.relativePath || "",
            assetUrl: toAssetUrl(info.path),
          });
          changed = true;
        }
      }
      if (changed) emit();
    } catch {
      // Ignore cache status failures; on-demand hover fetch still handles playback.
    }
    return resolved;
  }

  function schedulePrefetchPump(gen, delayMs) {
    clearPrefetchTimer();
    if (gen !== prefetchGeneration || !prefetchQueue.length) return;
    prefetchTimer = scheduleTimer(() => {
      prefetchTimer = null;
      void pumpPrefetch(gen);
    }, delayMs);
  }

  function startFetch(hash, priority, forceRefresh = false) {
    const token = { hash, priority, promise: null };
    const payload = { id: hash, priority };
    if (forceRefresh) payload.forceRefresh = true;

    let rawRequest;
    try {
      rawRequest = Promise.resolve(request("appearancePreviewFetch", payload));
    } catch (error) {
      rawRequest = Promise.reject(error);
    }

    const promise = rawRequest
      .then((res) => {
        if (res?.cancelled) return { cancelled: true, hash };
        if (res?.path) {
          return recordResolved(hash, res.path, res.relativePath);
        }
        if (res?.base64) {
          const url = decodeBase64ToBlobUrl(res.base64, createObjectUrl);
          if (url) {
            storeBlobFallback(hash, url);
            const entry = { path: "", relativePath: "", assetUrl: "" };
            resolved.set(hash, entry);
            emit();
            return entry;
          }
        }
        return null;
      })
      .catch(() => null)
      .finally(() => {
        if (inflight === token) {
          inflight = null;
          if ((!activeHoverHash || resolved.has(activeHoverHash)) && prefetchQueue.length) {
            schedulePrefetchPump(prefetchGeneration, prefetchResumeMs);
          }
        }
      });

    token.promise = promise;
    inflight = token;
    return promise;
  }

  async function pumpPrefetch(gen) {
    if (pumping || gen !== prefetchGeneration) return;
    pumping = true;
    try {
      while (gen === prefetchGeneration) {
        if (activeHoverHash && !resolved.has(activeHoverHash)) break;
        if (inflight) break;
        let nextHash = "";
        while (prefetchQueue.length) {
          const candidate = prefetchQueue.shift();
          if (isValidHash(candidate) && !resolved.has(candidate)) {
            nextHash = candidate;
            break;
          }
        }
        if (!nextHash) break;
        const outcome = await startFetch(nextHash, "prefetch", false);
        if (gen !== prefetchGeneration) break;
        if (outcome?.cancelled) {
          if (!resolved.has(nextHash)) prefetchQueue.unshift(nextHash);
          break;
        }
      }
    } finally {
      pumping = false;
    }
  }

  function requestHover(hash, { forceRefresh = false } = {}) {
    if (!isValidHash(hash)) return Promise.resolve(null);
    activeHoverHash = hash;
    clearPrefetchTimer();
    if (forceRefresh) {
      dropCachedEntry(hash);
    } else if (resolved.has(hash)) {
      return Promise.resolve(resolved.get(hash));
    }
    if (!forceRefresh && inflight && inflight.hash === hash) {
      inflight.priority = "hover";
      return inflight.promise;
    }
    return startFetch(hash, "hover", forceRefresh);
  }

  function clearHover(hash) {
    if (activeHoverHash !== hash) return;
    activeHoverHash = "";
    if (!inflight && prefetchQueue.length) {
      schedulePrefetchPump(prefetchGeneration, prefetchResumeMs);
    }
  }

  function schedulePrefetch(hashes = []) {
    const gen = ++prefetchGeneration;
    clearPrefetchTimer();
    const next = [];
    const seen = new Set();
    for (const hash of hashes) {
      if (!isValidHash(hash) || seen.has(hash) || resolved.has(hash)) continue;
      seen.add(hash);
      next.push(hash);
    }
    prefetchQueue = next;
    if (prefetchQueue.length && (!activeHoverHash || resolved.has(activeHoverHash)) && !inflight) {
      schedulePrefetchPump(gen, prefetchDelayMs);
    }
  }

  function cancelAll() {
    prefetchGeneration += 1;
    clearPrefetchTimer();
    prefetchQueue = [];
    activeHoverHash = "";
    Promise.resolve()
      .then(() => request("appearancePreviewCancel", {}))
      .catch(() => {});
  }

  function loadBlobFallback(hash, relativePath) {
    if (!isValidHash(hash)) return Promise.resolve("");
    const existing = getBlobFallback(hash);
    if (existing) return Promise.resolve(existing);
    if (!relativePath) return Promise.resolve("");
    if (blobInflight.has(hash)) return blobInflight.get(hash);
    const promise = Promise.resolve()
      .then(() => readFileBytes(relativePath))
      .then((bytes) => {
        if (!bytes || !bytes.length) return "";
        const url = createObjectUrl(new Blob([bytes], { type: "video/mp4" }));
        return storeBlobFallback(hash, url);
      })
      .catch(() => "")
      .finally(() => {
        blobInflight.delete(hash);
      });
    blobInflight.set(hash, promise);
    return promise;
  }

  return {
    subscribe,
    getResolved,
    getBlobFallback,
    hydrate,
    requestHover,
    clearHover,
    schedulePrefetch,
    cancelAll,
    loadBlobFallback,
    dropCachedEntry,
  };
}

export const communityPreviewManager = createCommunityPreviewManager();
