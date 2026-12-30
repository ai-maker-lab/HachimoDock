/**
 * [Input] Tauri core API and the local diagnostic recorder.
 * [Output] Unchanged core exports with timed application invokes.
 * [Pos] Vite routes application imports here. The raw import bypasses this wrapper.
 */
import { invoke as nativeInvoke } from "@tauri-apps/api/core";
import { recordActivity } from "./client-activity.js";
export * from "@tauri-apps/api/core";

// Rust commands may reject with a string. Match only known categories in memory.
// Do not access properties of rejection objects or copy text into the log.
function rejectionKind(error) {
  if (typeof error !== "string") return "unknown";
  const text = error.slice(0, 512);
  if (/cancel(?:led|ed)|已取消/i.test(text)) return "cancelled";
  if (/aborted|已中止/i.test(text)) return "aborted";
  if (/timed?[\s_-]*out|超时/i.test(text)) return "timeout";
  if (/permission|access denied|权限|拒绝访问/i.test(text)) return "permission";
  if (/unauthorized|authentication|鉴权|未授权/i.test(text)) return "auth";
  if (/rate.limit|请求过于频繁|限流/i.test(text)) return "rate_limit";
  if (/not[ _]found|找不到|未找到|不存在/i.test(text)) return "not_found";
  if (/busy|in use|占用|繁忙/i.test(text)) return "busy";
  if (/no space|disk full|空间不足/i.test(text)) return "storage";
  if (/network|connect|offline|网络|离线/i.test(text)) return "network";
  if (/serial port|transport|串口|传输/i.test(text)) return "transport";
  if (/invalid|无效/i.test(text)) return "invalid";
  return "unknown";
}

export async function invoke(cmd, args, options) {
  const start = performance.now();
  let reason;
  try {
    return await nativeInvoke(cmd, args, options);
  } catch (error) {
    reason = rejectionKind(error);
    throw error;
  } finally {
    const cancelled = reason === "cancelled" || reason === "aborted";
    recordActivity({
      module: "command", event: cmd, outcome: cancelled ? "cancelled" : reason ? "error" : "ok",
      elapsedMs: performance.now() - start, reason,
    });
  }
}
