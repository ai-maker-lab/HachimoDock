/**
 * [Input] Tauri `ensure_bridge_runtime` plus repeated callers from setup, polling, and voice recovery.
 * [Output] One shared Bridge readiness gate. Serialize every requested restart, share checks
 *          and only cache a ready result from the latest operation.
 * [Pos] local runtime lifecycle helper in pc/src/lib
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

import { invoke } from "@tauri-apps/api/core";

export const BRIDGE_READY_CACHE_MS = 5000;

export function createBridgeRuntimeEnsurer({
  invokeCommand = invoke,
  now = () => Date.now(),
  readyCacheMs = BRIDGE_READY_CACHE_MS,
} = {}) {
  let inFlight = null;
  let lastReadyResult = null;
  let lastReadyAt = 0;
  function readiness(request) {
    request.ready ??= request.operation.then(
      result => inFlight ? readiness(inFlight) : result,
      error => { if (inFlight) return readiness(inFlight); throw error; },
    );
    return request.ready;
  }

  return function ensureBridgeRuntime({ forceRestart = false, fresh = false } = {}) {
    const requestedAt = now();
    if (!forceRestart && inFlight) return readiness(inFlight);
    if (
      !forceRestart && !fresh
      && lastReadyResult?.running
      && requestedAt - lastReadyAt < readyCacheMs
    ) {
      return Promise.resolve(lastReadyResult);
    }

    // A membership update must run even if another restart was already queued
    // or failed. Ordinary checks waiting on the old process follow its successor.
    const previous = inFlight;
    const request = {};
    inFlight = request;
    lastReadyResult = null;
    request.operation = (previous ? previous.operation.catch(() => {}) : Promise.resolve())
      .then(() => invokeCommand("ensure_bridge_runtime", {
        input: { forceRestart },
      }))
      .then((result) => {
        if (inFlight === request && result?.running) {
          lastReadyResult = result;
          lastReadyAt = now();
        }
        return result;
      })
      .finally(() => {
        if (inFlight === request) inFlight = null;
      });

    // A forced caller needs the result of its own update, even when superseded.
    return forceRestart ? request.operation : readiness(request);
  };
}

export const ensureBridgeRuntime = createBridgeRuntimeEnsurer();
