/** Read-only video transport. Submission and receipt persistence stay outside all retries. */
import { downloadBinary, pipelineFetch, readJsonOrThrow, sleep, withRetry } from "../http.js";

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
export async function queryVideoTask({ url, headers, signal, label, parse }) {
  try {
    return await withRetry(async () => {
      const response = await pipelineFetch(url, { diagnosticStage: "video_poll", method: "GET", signal, headers });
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
          throw error;
        }
        throw pendingResult("任务查询响应不完整，请稍后继续查询。");
      }
      if (signal?.aborted) throw new DOMException("aborted", "AbortError");
      if (!json || typeof json !== "object") throw pendingResult("任务查询暂未返回有效结果。");
      return parse(json);
    }, { retries: 3, signal, shouldRetry: retryableRead });
  } catch (error) {
    if (error.name !== "AbortError") error.recoverableQuery = retryableRead(error);
    throw error;
  }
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
    onStage?.({ stage: "downloading", detail: { taskId, videoUrl } });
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
