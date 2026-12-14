

import { pipelineFetch, readJsonOrThrow, sleep } from "../http.js";
import { downloadTaskVideo, pendingResult, queryVideoTask, videoUrlOrEmpty } from "./provider-transport.js";
import { KLING_BASE_URL, requireKlingVideoModel, klingVideoParameters } from "../kling-models.js";

const POLL_TIMEOUT_MS = 20 * 60 * 1000;

function buildPayload({ model, settings, prompt, imageBase64 }) {
  const contents = [
    { type: "prompt", text: prompt },
    { type: "first_frame", url: imageBase64 },
  ];
  if (settings.endFrame) contents.push({ type: "last_frame", url: imageBase64 });
  return {
    contents,
    settings: {
      duration: settings.duration,
      resolution: settings.resolution,
      ...(model.audio ? { audio: settings.generateAudio ? "native" : "off" } : {}),
      ...(model.multiShot ? { multi_shot: false } : {}),
    },
    options: { watermark_info: { enabled: settings.watermark } },
  };
}

function checkResponse(json, apiKey) {
  if (json?.code != null && String(json.code) !== "0") {
    throw new Error(`可灵 AI 返回错误（${json.code}）：${String(json.message || "").replaceAll(apiKey, "[已隐藏]").slice(0, 200)}`);
  }
}

export async function runKlingFamily({ config, prompt, imageBase64, signal, onStage, resumeTaskId, onSubmitted }) {
  const model = requireKlingVideoModel(config);
  const apiKey = config.apiKey.trim();
  const headers = { Authorization: `Bearer ${apiKey}`, "Content-Type": "application/json" };
  const settings = klingVideoParameters(model, config);
  let submitted = null;
  let taskId = resumeTaskId;
  if (taskId == null) {
    onStage?.({ stage: "submitting" });
    const response = await pipelineFetch(`${KLING_BASE_URL}/image-to-video/${model.id}`, {
      diagnosticStage: "video_submit", method: "POST", headers, signal,
      body: JSON.stringify(buildPayload({ model, settings, prompt, imageBase64 })),
    });
    try {
      submitted = await readJsonOrThrow(response, "可灵 AI");
    } catch (error) {
      error.message = error.message.replaceAll(apiKey, "[已隐藏]");
      throw error;
    }
    checkResponse(submitted, apiKey);
    taskId = submitted?.data?.id;
  }
  if (Number.isSafeInteger(taskId)) taskId = String(taskId);
  if (typeof taskId !== "string" || !taskId.trim()) throw new Error("可灵 AI 提交响应缺少任务 ID，请在控制台核对任务。");
  taskId = taskId.trim();
  if (submitted) await onSubmitted?.(taskId);

  const started = Date.now();
  let attempt = 0;
  const query = () => queryVideoTask({
    url: `${KLING_BASE_URL}/tasks?task_ids=${encodeURIComponent(taskId)}`,
    headers, signal, label: "可灵 AI",
    parse(json) {
      checkResponse(json, apiKey);
      const task = Array.isArray(json.data) && json.data.find(
        item => item?.id === taskId || (Number.isSafeInteger(item?.id) && String(item.id) === taskId),
      );
      if (!task) throw pendingResult("可灵 AI 暂未返回对应任务，请稍后继续查询。");
      const status = String(task.status || "").trim().toLowerCase();
      if (!status) throw pendingResult("可灵 AI 暂未返回任务状态。");
      if (status === "succeeded") {
        const field = settings.watermark ? "watermark_url" : "url";
        const output = Array.isArray(task.outputs) && task.outputs.find(
          item => item?.type === "video" && videoUrlOrEmpty(item[field], true),
        );
        if (!output) throw pendingResult("可灵 AI 任务成功，暂未返回所选视频的下载地址。");
        return { videoUrl: output[field], raw: json };
      }
      if (["submitted", "processing", "queued", "pending", "running"].includes(status)) return null;
      throw new Error(`可灵 AI 任务 ${taskId} 状态 ${status}：${String(task.message || "").replaceAll(apiKey, "[已隐藏]").slice(0, 200)}`);
    },
  });
  async function poll() {
    while (true) {
      if (signal?.aborted) throw new DOMException("aborted", "AbortError");
      const elapsedMs = Date.now() - started;
      if (elapsedMs > POLL_TIMEOUT_MS) throw pendingResult("可灵 AI 任务查询超时，请稍后继续查询。");
      onStage?.({ stage: "polling", detail: { taskId, attempt, elapsedMs } });
      const result = await query();
      if (result) return result;
      await sleep(elapsedMs < 30000 ? 5000 : 10000, signal);
      attempt++;
    }
  }
  const { videoBytes, videoUrl, raw } = await downloadTaskVideo({
    taskId, result: await poll(), refresh: poll, signal, onStage,
  });
  onStage?.({ stage: "done", detail: { taskId } });
  return { taskId, videoBytes, videoUrl, raw: { submit: submitted, poll: raw } };
}
