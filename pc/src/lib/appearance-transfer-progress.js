/**
 * [Input] Raw transfer progress snapshots emitted by desktop-pet-assignment (`currentFile`,
 *   `totalFiles`, `bytesSent`, `bytesTotal`), the Wi-Fi channel (`bytesSent`, `bytesTotal`), and
 *   the outcome of one appearance switch.
 * [Output] Pure, timestamped progress presentation: normalized counters, transmission percentage,
 *   transfer rate, remaining-seconds estimate, dashboard copy, and the success/failure toast payload.
 * [Pos] Pure presentation helper for the appearance sync strip and its result feedback; no IPC, no timers, no React.
 * [Sync] If this file changes, update `pc/src/lib/.folder.md`.
 */

const RATE_WINDOW_MS = 20_000;
// Below this many observed bytes the rate estimate is too noisy to show. A 60 KB/s
// link moves this much in about two seconds, so the estimate appears promptly.
const MIN_RATE_SAMPLE_BYTES = 128 * 1024;
// Very short spans cannot outweigh a single slow round trip; the device reports far
// more often than this, so the floor is reached within the first moments of transfer.
const MIN_RATE_SPAN_MS = 500;
// A very slow USB link (about 60 KB/s) is exactly what the estimate exists for, so
// allow long waits but hide nonsense extrapolations beyond a day.
const MAX_REMAINING_SECONDS = 24 * 60 * 60;
const DEFAULT_DIAGNOSTIC_RETRY = "请检查 USB 连接后重试。";

export function formatDuration(seconds) {
  if (!Number.isFinite(seconds) || seconds <= 0) return "";
  const whole = Math.max(1, Math.round(seconds));
  if (whole < 60) return `${whole} 秒`;
  const minutes = Math.floor(whole / 60);
  const rest = whole % 60;
  if (rest === 0) return `${minutes} 分钟`;
  return `${minutes} 分 ${rest} 秒`;
}

function formatMegabytes(value) {
  const mb = value / (1024 * 1024);
  return `${(mb >= 10 ? mb.toFixed(1) : mb.toFixed(2))} MB`;
}

function nonNegativeInteger(value) {
  const number = Number(value);
  return Number.isSafeInteger(number) && number >= 0 ? number : 0;
}

/**
 * Normalize one raw progress snapshot into transfer counters.
 * Byte counters that are missing or out of range are reported as null so the UI can
 * fall back to an indeterminate state instead of rendering a wrong percentage.
 */
export function normalizeTransferProgress(raw = {}) {
  const currentFile = nonNegativeInteger(raw?.currentFile);
  const totalFiles = nonNegativeInteger(raw?.totalFiles);
  const bytesSent = Number(raw?.bytesSent);
  const bytesTotal = Number(raw?.bytesTotal);
  const files = totalFiles > 0 ? { currentFile: Math.min(currentFile, totalFiles), totalFiles } : null;
  const bytes = Number.isSafeInteger(bytesSent) && Number.isSafeInteger(bytesTotal)
    && bytesTotal > 0 && bytesSent >= 0 && bytesSent <= bytesTotal
    ? { bytesSent, bytesTotal } : null;
  return { files, bytes };
}

/**
 * Keep only strictly increasing byte counters inside the rolling window so a
 * repeated or slightly stale snapshot cannot produce a bogus (or negative) rate.
 */
export function recordTransferSample(history, bytes, at) {
  if (!bytes || !Number.isFinite(at) || at <= 0) return history;
  const last = history[history.length - 1];
  if (last && (at <= last.at || bytes.bytesSent <= last.bytesSent)) return history;
  const next = [...history, { at, bytesSent: bytes.bytesSent }].filter((sample) => sample.at >= at - RATE_WINDOW_MS);
  return next.slice(-240);
}

/**
 * Turn the retained samples into a conservative transfer speed and remaining time.
 *
 * @param {Array<{ at: number, bytesSent: number }>} history oldest-first samples
 * @param {{ bytesSent: number, bytesTotal: number } | null} bytes latest counters
 */
export function estimateTransferRate(history, bytes) {
  if (!bytes || bytes.bytesTotal <= bytes.bytesSent) return null;
  const samples = Array.isArray(history) ? history : [];
  if (samples.length < 2) return null;
  const first = samples[0];
  const last = samples[samples.length - 1];
  const elapsedMs = last.at - first.at;
  const deltaBytes = last.bytesSent - first.bytesSent;
  if (elapsedMs < MIN_RATE_SPAN_MS || deltaBytes < MIN_RATE_SAMPLE_BYTES) return null;
  const bytesPerSecond = deltaBytes / (elapsedMs / 1000);
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond <= 0) return null;
  const remainingBytes = bytes.bytesTotal - bytes.bytesSent;
  const remainingSeconds = Math.ceil(remainingBytes / bytesPerSecond);
  if (!Number.isFinite(remainingSeconds) || remainingSeconds <= 0 || remainingSeconds > MAX_REMAINING_SECONDS) return null;
  return { bytesPerSecond, remainingBytes, remainingSeconds };
}

/**
 * Presentation model for the dashboard sync strip.
 *
 * @param {object} raw current `appearanceSync.progress` entry
 * @param {{ text?: string, indeterminate?: boolean, followOnly?: boolean, percent?: number|null }} [fallback]
 *        the progress entry's own copy, used while no byte counters exist yet
 * @param {{ bytesPerSecond?: number, remainingSeconds?: number } | null} [rate] estimate
 */
export function describeTransferProgress(raw, fallback = {}, rate = null) {
  const fallbackText = typeof fallback.text === "string" ? fallback.text : "";
  const followOnly = fallback.followOnly === true;
  if (followOnly) {
    return {
      text: fallbackText || "正在切换跟随…",
      percent: null,
      indeterminate: true,
      files: null,
      bytes: null,
      remainingText: "",
      rateText: "",
    };
  }
  const { files, bytes } = normalizeTransferProgress(raw);
  if (!bytes) {
    return {
      text: fallbackText || "正在准备形象素材…",
      percent: null,
      indeterminate: fallback.indeterminate !== false,
      files,
      bytes: null,
      remainingText: "",
      rateText: "",
    };
  }
  const percent = Number.isFinite(fallback.percent)
    ? Math.min(100, Math.max(0, fallback.percent))
    : Math.floor((bytes.bytesSent / bytes.bytesTotal) * 100);
  const complete = bytes.bytesSent >= bytes.bytesTotal;
  const parts = [];
  if (files) parts.push(`已传 ${files.currentFile}/${files.totalFiles} 个文件`);
  parts.push(`${formatMegabytes(bytes.bytesSent)} / ${formatMegabytes(bytes.bytesTotal)}`);
  const remainingText = !complete && rate?.remainingSeconds > 0
    ? `约剩余 ${formatDuration(rate.remainingSeconds)}` : "";
  const rateText = !complete && rate?.bytesPerSecond > 0
    ? `${formatMegabytes(rate.bytesPerSecond)}/秒` : "";
  const text = complete
    ? `${parts.join(" · ")} · 素材已传完，正在校验并激活…`
    : [...parts, remainingText].filter(Boolean).join(" · ");
  return {
    text,
    percent: complete ? 100 : percent,
    indeterminate: complete,
    files,
    bytes,
    remainingText,
    rateText,
  };
}

/**
 * Decide whether a dashboard unmount may show the result toast.
 * Only a switch that reached the device (success or an explicit failure) notifies;
 * a cancelled or superseded transfer keeps the existing inline strip semantics.
 */
export function shouldToastSettledAppearance(result) {
  if (!result || result.userCancelled === true || result.superseded === true) return false;
  return true;
}

/** Classify a settled appearance switch into the toast the dashboard shows. */
export function describeAppearanceOutcome(result = {}) {
  const name = result.appearanceName || "所选形象";
  if (result.ok === true) {
    return {
      tone: "success",
      title: `已切换形象：${name}`,
      message: result.notice || "设备已确认新形象生效",
      action: null,
    };
  }
  const message = result.errorMessage || DEFAULT_DIAGNOSTIC_RETRY;
  const tone = result.tone === "warning" ? "warning" : "error";
  return {
    tone,
    title: `更换形象失败：${name}`,
    message,
    action: typeof result.retry === "function" ? { label: "重试", onClick: result.retry } : null,
  };
}
