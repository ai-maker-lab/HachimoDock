/** Read-only video transport. Submission and receipt persistence stay outside all retries. */
import { downloadBinary, pipelineFetch, readJsonOrThrow, sleep, withRetry } from "../http.js";
import { DEFAULT_HTTP_TOTAL_TIMEOUT_MS } from "../request-policy.js";

const statusOf = error => error?.status ?? error?.diagnostic?.status;

function retryableRead(error) {
  if (error?.name === "AbortError") return false;
  const outcome = error?.diagnostic?.outcome;
  if (outcome === "invalid_output" || outcome === "configuration_error") return false;
  const status = statusOf(error);
  if (status >= 400) return [408, 409, 425, 429, 500, 502, 503, 504].includes(status);
  return error?.recoverableQuery === true || outcome === "transport_error" || outcome === "timeout";
}

export function pendingResult(message) {
  return Object.assign(new Error(message), { recoverableQuery: true });
}

// A gateway can return an empty or truncated 2xx body while the job exists.
// Parse within the GET retry boundary, without including the response in errors.
async function readVideoTask({ url, headers, signal, label, parse }, timeoutMs) {
  const response = await pipelineFetch(url, { diagnosticStage: "video_poll", method: "GET", signal, headers, timeoutMs });
  let json;
  try {
    json = await readJsonOrThrow(response, label);
  } catch (error) {
    if (error.name === "AbortError") throw error;
    if (!response.ok) {
      const code = error.providerCode;
      const detail = code?.startsWith("InputImageSensitiveContentDetected")
        ? " " + JSON.stringify({ error: { code } }) : "";
      error.message = `${label} HTTP ${response.status}${detail}`;
      error.status = response.status;
      const retryAfter = response.headers?.get("Retry-After");
      if (retryAfter) {
        const delay = /^\d+$/.test(retryAfter) ? Number(retryAfter) * 1000 : Date.parse(retryAfter) - Date.now();
        if (Number.isFinite(delay) && delay > 0) error.retryAfterMs = delay;
      }
      throw error;
    }
    throw pendingResult("任务查询响应不完整，请稍后继续查询。");
  }
  if (signal?.aborted) throw new DOMException("aborted", "AbortError");
  if (!json || typeof json !== "object") throw pendingResult("任务查询暂未返回有效结果。");
  return parse(json);
}

// Custom endpoints retain their configured interval and original retry policy.
export async function queryVideoTask(options) {
  try {
    return await withRetry(() => readVideoTask(options), {
      retries: 3, signal: options.signal, shouldRetry: retryableRead,
    });
  } catch (error) {
    if (error.name !== "AbortError") error.recoverableQuery = retryableRead(error);
    throw error;
  }
}

const POLL_TIMEOUT_MS = 20 * 60 * 1000;

function normalizedState(status) {
  if (["queued", "pending", "waiting", "submitted"].includes(status)) return "queued";
  if (["running", "processing"].includes(status)) return "running";
  return "unknown";
}

// Only compare clips in this run (same provider, model and duration).
// A rolling median keeps one slow render from dragging out the whole batch.
export function createRenderTiming() {
  const recent = [];
  return {
    record(durationMs) {
      if (durationMs <= 0 || !Number.isFinite(durationMs)) return;
      recent.push(durationMs);
      if (recent.length > 3) recent.shift();
    },
    get expectedMs() {
      const times = [...recent].sort((a, b) => a - b);
      return times[Math.floor((times.length - 1) / 2)];
    },
  };
}

// Start the clock when rendering actually begins. Query more often only
// near the finish time observed on this batch, never throughout the wait.
function pollDelay(state, stateMs, expectedMs) {
  if (state === "running") {
    if (stateMs >= 5_000 && expectedMs && stateMs < 180_000) {
      if (stateMs < expectedMs - 15_000) return 15_000;
      if (stateMs <= expectedMs + 15_000) return 4_000;
    }
    if (stateMs < 30_000) return 5_000;
    if (stateMs < 180_000) return 10_000;
    if (stateMs < 300_000) return 15_000;
  }
  if (stateMs < 30_000) return 6_000;
  if (stateMs < 90_000) return 12_000;
  if (stateMs < 300_000) return 20_000;
  return 30_000;
}

// Only a previously persisted task ID reaches here. The same clock and attempt
// counter cover status retries and a signed-link refresh, never a paid POST.
export function createVideoPoller(options) {
  const { taskId, signal, onStage, timeoutMessage } = options;
  const start = Date.now();
  let attempt = 0;
  let providerState = "unknown";
  let stateSince = start;
  let timing = options.timing;
  const expectedMs = timing?.expectedMs;
  const elapsed = () => Math.max(0, Date.now() - start);
  function report(nextPollMs, pressure) {
    onStage?.({ stage: "polling", detail: {
      taskId, providerState, elapsedMs: elapsed(), attempt, nextPollMs, pressure,
    } });
  }
  return async function poll() {
    if (signal?.aborted) throw new DOMException("aborted", "AbortError");
    report(0);
    let failures = 0;
    while (true) {
      if (signal?.aborted) throw new DOMException("aborted", "AbortError");
      const remaining = POLL_TIMEOUT_MS - elapsed();
      if (remaining <= 0) throw pendingResult(timeoutMessage);
      attempt++;
      let result;
      try {
        result = await readVideoTask(options, Math.min(DEFAULT_HTTP_TOTAL_TIMEOUT_MS, remaining));
      } catch (error) {
        timing = null;
        if (error.name === "AbortError") throw error;
        error.recoverableQuery = retryableRead(error);
        if (!error.recoverableQuery) throw error;
        const status = statusOf(error);
        const pressure = status === 429 ? "rate_limited" : status === 503 ? "overloaded" : "retrying";
        const base = status === 429 ? 15_000 : status === 503 ? 10_000 : 5_000;
        // A transient failure must not make an already slow queue poll faster.
        const floor = providerState === "unknown" ? 0 : pollDelay(providerState, Date.now() - stateSince, expectedMs);
        const delay = Math.max(floor, base * 2 ** failures, error.retryAfterMs || 0);
        failures++;
        const retry = failures <= 3;
        const nextPollMs = retry ? Math.max(0, Math.min(delay, POLL_TIMEOUT_MS - elapsed())) : 0;
        report(nextPollMs, pressure);
        if (!retry) throw error;
        if (!nextPollMs) throw pendingResult(timeoutMessage);
        await sleep(nextPollMs, signal);
        continue;
      }
      if (result.videoUrl) {
        if (providerState === "running") timing?.record(Date.now() - stateSince);
        timing = null; // refreshing an expired download link is not a new render
        return result;
      }
      failures = 0;
      const state = normalizedState(result.status);
      if (state !== providerState) {
        if (providerState === "running") timing = null;
        providerState = state;
        stateSince = Date.now();
      }
      // Keep the Volcano unknown-status guard, without exposing raw values.
      if (state === "unknown" && attempt > 61) throw new Error("视频服务返回了无法识别的任务状态。");
      const stateMs = Date.now() - stateSince;
      const delay = Math.min(pollDelay(state, stateMs, expectedMs), POLL_TIMEOUT_MS - elapsed());
      if (delay <= 0) throw pendingResult(timeoutMessage);
      report(delay, state === "queued" && stateMs >= 30_000 ? "overloaded" : undefined);
      await sleep(delay, signal);
    }
  };
}

export function videoUrlOrEmpty(value, httpsOnly = false) {
  if (typeof value !== "string" || !/^https?:\/\//i.test(value)) return "";
  try {
    const url = new URL(value);
    if (url.username || url.password || (httpsOnly && url.protocol !== "https:")) return "";
    return value;
  } catch { return ""; }
}

// This is a negative check for common CDN error documents and still images.
// The local decoder remains responsible for validating the actual container.
function invalidVideo(bytes) {
  if (!bytes?.byteLength) return true;
  const prefix = bytes.subarray(0, 256);
  if (prefix.length >= 8 && prefix.every(byte => byte === 0)) return true;
  const head = new TextDecoder().decode(prefix).trimStart();
  return !head || /^[<{\[]|^GIF8[79]a|^RIFF....WEBP|^%PDF-|^#EXTM3U|^\uFFFDPNG/.test(head)
    || (bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff)
    || (head.length >= 4 && !/[\x00-\x08\x0b\x0c\x0e-\x1f\uFFFD]/.test(head));
}

// Use one download budget even when a signed URL changes. A refresh can only
// query the existing job. A synchronous custom result has no refresh callback.
export async function downloadTaskVideo({ taskId, result, refresh, signal, onStage }) {
  let refreshed = false;
  for (let attempt = 0; ; attempt++) {
    if (signal?.aborted) throw new DOMException("aborted", "AbortError");
    const { videoUrl } = result;
    onStage?.({ stage: "downloading", detail: { taskId } });
    let failure;
    try {
      const videoBytes = await downloadBinary(videoUrl, signal);
      if (signal?.aborted) throw new DOMException("aborted", "AbortError");
      if (!invalidVideo(videoBytes)) return { ...result, videoBytes };
      failure = pendingResult("下载结果为空或不是视频，请稍后重新获取。");
    } catch (error) {
      if (signal?.aborted || error.name === "AbortError") throw error;
      failure = error;
    }
    const expired = [401, 403, 404, 410].includes(statusOf(failure));
    const badBody = failure.recoverableQuery === true;
    // Browser streams can fail after HTTP 200, without a native diagnostic.
    const interrupted = !failure.diagnostic && !statusOf(failure);
    const canRetry = expired || interrupted || retryableRead(failure);
    failure.recoverableQuery = Boolean(taskId && canRetry);
    if (!canRetry) throw failure;
    if (attempt === 3) throw failure;
    if ((expired || badBody) && refresh && !refreshed) {
      refreshed = true;
      result = await refresh();
      if (result.videoUrl !== videoUrl) continue;
    }
    if (expired || (badBody && attempt > 0)) throw failure;
    await sleep(2000 * 2 ** attempt, signal);
  }
}
