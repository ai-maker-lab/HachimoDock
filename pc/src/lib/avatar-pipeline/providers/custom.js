/**
 * [Input] per-family prompt + image bytes + user-defined OpenAI-style API config.
 * [Output] submitted task ID, read-only polling and in-session download recovery.
 * [Pos] provider node in pc/src/lib/avatar-pipeline/providers
 * [Sync] If this file changes, update this header. Supports the M06.3 "custom provider" advanced settings.
 */

import { pipelineFetch, readJsonOrThrow, sleep } from "../http.js";
import { downloadTaskVideo, pendingResult, queryVideoTask, videoUrlOrEmpty } from "./provider-transport.js";

function joinUrl(baseUrl, path) {
  const trimmed = (baseUrl || "").replace(/\/+$/, "");
  return path.startsWith("/") ? `${trimmed}${path}` : `${trimmed}/${path}`;
}

function buildAuthHeaders({ apiKey, advanced }) {
  const headerName = advanced?.authHeader?.trim() || "Authorization";
  const prefix = advanced?.authPrefix?.trim();
  const value = prefix ? `${prefix} ${apiKey}` : apiKey;
  return { [headerName]: value };
}

function pickValueByPath(obj, path) {
  if (!path) return "";
  const parts = path.split(/\.|\[(\d+)\]/).filter(Boolean);
  let cur = obj;
  for (const part of parts) {
    if (cur == null) return "";
    if (/^\d+$/.test(part)) cur = cur[Number(part)];
    else cur = cur[part];
  }
  return cur;
}

function extractTaskId(json) {
  return json?.data?.task_id || json?.id || json?.task_id || json?.data?.id || "";
}

function inferStatus(json) {
  return String(
    json?.data?.status ||
      json?.status ||
      json?.data?.task_status ||
      json?.task_status ||
      "",
  ).trim().toLowerCase();
}

const TERMINAL_OK = new Set(["succeeded", "success", "done", "completed", "complete", "succeed"]);
const TERMINAL_FAIL = new Set(["failed", "error", "cancelled", "canceled", "expired", "rejected"]);

const RUNNING = new Set(["queued", "submitted", "pending", "processing", "running", "waiting", "in_progress"]);

/**
 * Run one family end-to-end on a user-defined OpenAI-style provider.
 *
 * @param {object} args
 * @param {{
 *   apiKey: string,
 *   baseUrl: string,
 *   model: string,
 *   advanced?: {
 *     authHeader?: string,
 *     authPrefix?: string,
 *     createPath?: string,
 *     queryPath?: string,
 *     timeoutMs?: number,
 *     pollingIntervalMs?: number,
 *     resultPath?: string,
 *   }
 * }} args.config
 * @param {string} args.prompt
 * @param {string} args.imageDataUrl
 * @param {AbortSignal} [args.signal]
 * @param {(event: { stage: 'submitting'|'polling'|'downloading'|'done', detail?: any }) => void} [args.onStage]
 */
export async function runCustomFamily({ config, prompt, imageDataUrl, signal, onStage }) {
  if (!config?.apiKey) throw new Error("Custom provider requires apiKey");
  if (!config?.baseUrl) throw new Error("Custom provider requires baseUrl");
  if (!config?.model) throw new Error("Custom provider requires model");

  const advanced = config.advanced || {};
  const createPath = advanced.createPath || "/v1/video/generations";
  const queryPath = advanced.queryPath || "/v1/tasks/{id}";
  const resultPath = advanced.resultPath || "data[0].url";
  const pollIntervalMs = Number(advanced.pollingIntervalMs) || 3000;
  const timeoutMs = Number(advanced.timeoutMs) || 120000;

  const headers = {
    "Content-Type": "application/json",
    ...buildAuthHeaders({ apiKey: config.apiKey, advanced }),
  };

  // Submit
  onStage?.({ stage: "submitting" });
  const submitUrl = joinUrl(config.baseUrl, createPath);
  const payload = {
    model: config.model,
    prompt,
    image: imageDataUrl,
  };
  const response = await pipelineFetch(submitUrl, {
    diagnosticStage: "video_submit", method: "POST", signal, headers, body: JSON.stringify(payload),
  });
  const submitJson = await readJsonOrThrow(response, "custom submit");
  const taskId = extractTaskId(submitJson);
  const started = Date.now();
  let attempt = 0;

  function resultUrl(json) {
    const status = inferStatus(json);
    if (TERMINAL_FAIL.has(status)) throw new Error(`custom task ${status}`);
    // Some services echo a preview or input URL before the video is ready.
    return RUNNING.has(status) ? "" : videoUrlOrEmpty(pickValueByPath(json, resultPath));
  }

  async function poll() {
    const url = joinUrl(config.baseUrl, queryPath.replace("{id}", encodeURIComponent(taskId)));
    while (true) {
      if (signal?.aborted) throw new DOMException("aborted", "AbortError");
      if (Date.now() - started > timeoutMs) throw new Error(`custom provider: timed out after ${timeoutMs}ms waiting for task ${taskId}`);
      const json = await queryVideoTask({
        url, headers, signal, label: "custom query",
        parse(value) {
          const videoUrl = resultUrl(value);
          const status = inferStatus(value);
          if (!videoUrl && TERMINAL_OK.has(status)) throw pendingResult("自定义服务暂未返回视频地址。");
          return { videoUrl, status };
        },
      });
      if (json.videoUrl) return json;
      onStage?.({ stage: "polling", detail: { taskId, status: json.status, attempt } });
      await sleep(pollIntervalMs, signal);
      attempt++;
    }
  }

  // Custom endpoint settings can change across restarts. Only this invocation
  // can refresh a known job, and synchronous responses can only retry the URL.
  let result;
  if (taskId) {
    onStage?.({ stage: "polling", detail: { taskId } });
    result = await poll();
  } else {
    const videoUrl = resultUrl(submitJson);
    if (!videoUrl) throw new Error(`custom submit: missing task id and no direct video URL at ${resultPath}`);
    result = { videoUrl };
  }
  const { videoBytes, videoUrl } = await downloadTaskVideo({
    taskId, result, refresh: taskId ? poll : undefined, signal, onStage,
  });
  onStage?.({ stage: "done", detail: { taskId } });
  return { taskId: taskId || "", videoBytes, videoUrl, raw: { submit: submitJson } };
}
