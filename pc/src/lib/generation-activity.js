// Only closed categories and elapsed times may cross the activity boundary.
// Family keys distinguish concurrent workers in memory and never enter events.
import { recordActivity } from "./client-activity.js";

const stages = new Set([
  "validating", "processing", "image_edit", "reference_review", "thinking", "generating",
  "trial_review", "action_review", "start_frame", "video_submit", "video_poll", "download",
  "saving", "converting",
]);
const workerStages = new Map([
  ["preparing_frame", "start_frame"], ["submitting", "video_submit"], ["polling", "video_poll"],
  ["downloading", "download"], ["checking", "action_review"], ["saving", "saving"],
]);
const httpReasons = new Map([
  [401, "auth"], [402, "quota"], [403, "permission"], [404, "not_found"], [407, "auth"],
  [408, "timeout"], [409, "conflict"], [429, "rate_limit"], [504, "timeout"],
]);
const text = value => typeof value === "string" ? value.slice(0, 768) : "";

// The pipeline returns normalized strings for family failures but preserves
// structured request diagnostics on direct failures. Never retain either one.
export function generationFailureReason(error, stage, inspection) {
  try {
    const diagnostic = error?.diagnostic || error?.cause?.diagnostic;
    const code = text(inspection?.code || error?.code);
    const message = text(typeof error === "string" ? error : error?.message);
    const provider = text(error?.providerCode) + " " + message;
    if (error?.name === "AbortError" || code === "VIDEO_INSPECTION_ABORTED" || /^aborted$/i.test(message)) return "cancelled";
    if (code === "APPEARANCE_EDIT_CONFLICT" || error?.cause?.name === "JournalChangedError") return "conflict";
    if (code === "VIDEO_INSPECTION_DECODE_ERROR" || /动画无法解码|参考图无法解码/.test(message)) return "decode";
    if (code.endsWith("_TIMEOUT") || diagnostic?.outcome === "timeout") return "timeout";
    if (code.startsWith("VIDEO_INSPECTION_") || /动画(?:本地检查|含明显黑屏|时长或尺寸|画面比例)/.test(message)) return "inspection";
    if (code === "QUALITY_OUTPUT_INVALID" || code === "PROMPT_OUTPUT_INVALID" || diagnostic?.phase === "parse") return "parse";
    if (diagnostic?.outcome === "configuration_error") return "configuration";
    if (diagnostic?.outcome === "transport_error") return "network";
    if (error?.volcanoImageRejection || /SensitiveContentDetected|未通过(?:版权|人像|内容|服务端内容)审核|内容安全|content[_ ]policy/i.test(provider)) return "safety";
    if (/ModelNotOpen|InvalidEndpointOrModel|模型未开通|模型不可用|模型不存在|模型不支持/.test(provider)) return "model";
    if (/insufficient_quota|quota_exceeded|余额不足|额度耗尽/i.test(provider)) return "quota";
    const status = [error?.status, diagnostic?.status, Number(/\bHTTP(?:\/\d(?:\.\d)?)?\s*[:：]?\s*([45]\d\d)\b/i.exec(message)?.[1])]
      .find(n => Number.isInteger(n) && n >= 400 && n <= 599);
    if (status) return httpReasons.get(status) || (status >= 500 ? "provider" : "invalid");
    if (error?.name === "TimeoutError" || /timed?[_ -]?out|超时/i.test(message)) return "timeout";
    if (error?.name === "QuotaExceededError" || error?.cause?.name === "QuotaExceededError" ||
        /ENOSPC|EDQUOT|disk full|空间不足|本地存储|任务存储|保存生成任务失败/i.test(message)) return "storage";
    if (code === "APPEARANCE_WRITE_DENIED" || /没有形象库的写入权限|未获准写入|permission denied|EACCES/i.test(message)) return "permission";
    if (/NetworkError|fetch failed|failed to fetch|连接失败|连接服务失败|无法连接|网络不可达|传输失败|离线|无法解析服务域名/i.test(message)) return "network";
    if (diagnostic?.outcome === "invalid_output" || /格式异常|无法解析|non-JSON/.test(message)) return "parse";
    if (/检查未通过|不合格|未通过检查|未达标/.test(message)) return "quality";
    if (/请先配置|未配置|核对原生成账号|需要支持图片|缺少.*凭据/.test(message)) return "configuration";
    if (/本地保存失败|写入形象库/.test(message)) return "save";
    if (stage === "converting") return "conversion";
    if (stage === "saving") return "save";
    if (stage === "validating") return "invalid";
    if (["video_submit", "video_poll", "image_edit", "download"].includes(stage)) return "provider";
  } catch { /* Never let a non-standard rejection change task handling. */ }
  return "unknown";
}

export function createGenerationActivity(write = recordActivity, now = Date.now) {
  const workers = new Map();
  let closed = false, lastFailure;
  function send(event, outcome, fields) {
    try { write({ module: "generation", event, outcome, ...fields }); }
    catch { /* Telemetry cannot interrupt a generation or trigger a retry. */ }
  }
  function start(event) {
    const at = now();
    send(event, "start");
    return { event, at };
  }
  function end(span, outcome, reason) {
    if (!span) return;
    const elapsedMs = Math.min(86400000, Math.max(0, now() - span.at));
    send(span.event, outcome, reason ? {elapsedMs, reason} : {elapsedMs});
  }
  const task = start("task");
  let current = start("validating");
  function stage(event) {
    if (closed || !stages.has(event) || current.event === event) return;
    end(current, "ok");
    current = start(event);
  }

  function progress(update, actions = {}, conflictFamily) {
    if (closed) return;
    const families = Object.entries(update.families || {});
    // The last "saving" update is emitted even when every worker failed.
    // Only a real save or conversion may replace the last failing phase.
    const trialWorker = update.stage === "trial_review" && update.trialFamily;
    const emptySave = update.stage === "saving" && families.length && !families.some(([, row]) => row.status === "done");
    if (update.stage === "processing" && update.imageStage === "cloud_downloading") stage("download");
    else if (update.stage === "processing" && ["cloud_editing", "cloud_waiting", "cloud_retrying"].includes(update.imageStage)) {
      stage("image_edit");
    } else if (!trialWorker && !emptySave) stage(update.stage);

    for (const [key, row] of families) {
      const before = workers.get(key);
      if (before?.status === row.status || row.status === "pending") continue;
      const action = actions[key];
      let next = workerStages.get(row.status);
      if (row.status === "checking" && key === update.trialFamily) next = "trial_review";
      // The runner initially reports "submitting" even for a local recheck
      // or a receipt lookup. Neither represents a new video submission.
      if (row.status === "submitting" && action?.videoBytes) next = null;
      else if (row.status === "submitting" && action?.taskId) next = "video_poll";
      if (next && next === before?.span?.event) {
        before.status = row.status;
        continue;
      }
      const failed = row.status === "failed" || (row.status === "deferred" && row.error);
      if (failed && !row.skipped) {
        const inspection = before?.status === "checking" ? action?.inspectionFailure : null;
        const reason = key === conflictFamily ? "conflict" : generationFailureReason(row.error, before?.span?.event, inspection);
        end(before?.span, reason === "cancelled" ? "cancelled" : "error", reason);
        lastFailure = reason;
      } else {
        end(before?.span, "ok");
      }
      workers.set(key, {status: row.status, span: next ? start(next) : null});
    }
  }

  function finish(result = {}) {
    if (closed) return;
    closed = true;
    const { error, cancelled, conflict, partial } = result;
    const failed = Object.hasOwn(result, "error");
    let reason = conflict ? "conflict" : undefined;
    if (cancelled) reason = "cancelled";
    else if (failed && !reason) {
      // A request can fail before its first progress notification. Use only
      // explicit request evidence for that additional event, never UI copy.
      let requested;
      try {
        requested = error?.requestStage || error?.cause?.requestStage ||
          error?.diagnostic?.stage || error?.cause?.diagnostic?.stage;
      } catch { /* A foreign rejection object need not expose properties. */ }
      const request = stages.has(requested) ? requested : null;
      reason = generationFailureReason(error, request || current.event);
      if (current.event === "generating" && lastFailure && reason === "unknown") reason = lastFailure;
      if (request && request !== current.event && !lastFailure && reason !== "cancelled") {
        send(request, "error", {reason});
      }
    }
    const outcome = reason === "cancelled" ? "cancelled" : failed ? "error" : partial || conflict || lastFailure ? "warning" : "ok";
    for (const {span} of workers.values()) end(span, reason ? outcome : "ok", reason);
    workers.clear();
    end(current, reason ? outcome : "ok", reason);
    end(task, outcome, reason || lastFailure);
  }
  return {stage, progress, finish};
}
