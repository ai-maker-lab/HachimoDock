/**
 * [Input] Live pipeline progress or a saved generation session summary.
 * [Output] User-facing action names, observed stages and counts for the gallery.
 * [Pos] Presentation only. Never poll a provider or expose its raw messages.
 * [Sync] Keep labels aligned with avatar-pipeline/run.js and session.js.
 */
import { appearanceStateLabel } from "./appearance-state-label.js";

function actionStage(action) {
  switch (action.status) {
    case "preparing_frame": return "准备首帧";
    case "waiting_capacity": return "等待云端恢复后提交";
    case "submitting": return "提交中";
    case "polling":
      if (action.pressure === "rate_limited") return "云端限流，稍后再查";
      if (action.pressure === "overloaded") return "云端繁忙，稍后再查";
      if (action.pressure === "retrying") return "稍后重新查询";
      if (action.providerState === "queued") return "排队中";
      if (action.providerState === "running") return "生成中";
      return "等待云端状态";
    case "downloading": return "下载中";
    case "checking": return "检查中";
    case "saving": return "保存中";
    default: return "";
  }
}

function stageText(progress, automatic, ready) {
  if (progress.referenceImageError) return "参考图未通过审核，已停止提交新动作。";
  switch (progress.stage) {
    case "validating": return "正在检查模型配置";
    case "processing":
      switch (progress.imageStage) {
        case "cloud_editing": return "正在处理参考图背景";
        case "cloud_waiting": return "正在等待参考图处理结果";
        case "cloud_retrying": return "图片服务限流，稍后重试";
        case "cloud_downloading": return "正在下载参考图";
        case "cloud_fallback": return "背景处理不可用，正在使用原图";
        case "compositing": return "正在合成黑底参考图";
        case "done": return "参考图已准备好";
        default: return "正在准备参考图";
      }
    case "reference_review": return "正在检查参考图中的角色和背景";
    case "thinking": return "正在准备动作提示词";
    case "saving": return progress.conversionPending ? "正在准备设备格式" : "正在保存形象";
    case "generating":
    case "trial_review": {
      const { trialFamily, concurrency, preparing } = progress;
      let summary = "正在处理动作";
      if (trialFamily) {
        summary = automatic ? "试片通过检查后，再生成其余动作" : "确认试片后，再生成其余动作";
      } else if (Number.isInteger(concurrency) && concurrency > 0) {
        summary = `新任务并发上限 ${concurrency} 个动作`;
      }
      return [
        summary,
        progress.waitingForCapacity && "云端繁忙，稍后继续提交",
        Number.isInteger(preparing) && preparing > 0 && `正在准备 ${preparing} 个首帧`,
        ready > 0 && `${ready} 个首帧已就绪`,
      ].filter(Boolean).join(" · ");
    }
    default: return "正在准备";
  }
}

export function generationProgress({ status, awaiting, automatic, progress }) {
  const families = Object.entries(progress?.families || {});
  // Live completed counts every settled action, including failures. A saved
  // summary counts only successes. Use the same definition for both views.
  const total = progress?.total ?? families.length;
  let done = families.length ? 0 : progress?.completed ?? 0;
  const live = status === "running" && !awaiting;
  const showActions = live && ["generating", "trial_review"].includes(progress?.stage);
  const active = [], failed = [], skipped = [], deferred = [], warnings = [];
  let ready = 0;
  for (const [id, action] of families) {
    const label = appearanceStateLabel(id);
    const name = label === id ? "未命名动作" : label;
    if (action.status === "done") {
      done++;
      if (action.warning) warnings.push(name);
    } else if (action.status === "deferred") deferred.push(name);
    else if (action.skipped) skipped.push(name);
    else if (action.status === "failed") failed.push(name);
    else if (action.status === "frame_ready") ready++;
    else if (showActions) {
      const stage = actionStage(action);
      if (stage) active.push({
        id, name, trial: progress.trialFamily === id,
        stage: action.motionAttempt > 0 ? `补做 · ${stage}` : stage,
        startedAt: action.startedAt, elapsedMs: action.elapsedMs,
        queries: action.status === "polling" && Number.isInteger(action.attempt) && action.attempt > 0
          ? `已查询云端状态 ${action.attempt} 次` : undefined,
      });
    }
  }
  return {
    total, done, active, failed, skipped, deferred, warnings,
    summary: live ? stageText(progress || {}, automatic, ready) : "",
  };
}
