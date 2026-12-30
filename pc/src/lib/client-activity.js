/**
 * [Input] Local application command allowlist, fixed UI and generation events.
 * [Output] Bounded batches of enum and numeric diagnostics for the local desktop log.
 * [Pos] Raw Tauri transport, intentionally outside the Vite invoke wrapper.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import permissions from "../../src-tauri/permissions/local-app-commands.json" with { type: "json" };

const UPLOAD = "record_client_activity";
const events = new Map([
  ["command", new Set(permissions.permission.find(p => p.identifier === "local-app-commands").commands.allow)],
  ["ui", new Set([
    "loading", "dashboard", "setup", "gallery", "wizard", "detail", "components", "home", "api",
    "keyboard", "settings", "ui_error", "unhandled_rejection", "visible", "hidden",
  ])],
  ["generation", new Set([
    "task", "processing", "generating", "saving", "validating", "converting", "trial_review",
    "reference_review", "download", "thinking", "image_edit", "video_submit", "video_poll",
    "start_frame", "action_review",
  ])],
]);
const outcomes = new Set(["ok", "error", "cancelled", "start", "warning", "info"]);
const reasons = new Set([
  "timeout", "network", "permission", "auth", "not_found", "busy", "storage", "invalid",
  "unknown", "rate_limit", "provider", "model", "safety", "decode", "inspection", "quality",
  "configuration", "conversion", "save", "cancelled", "aborted", "conflict", "transport",
  "rejected", "parse", "quota",
]);

// Coalesce only streaming and polling successes. Repeated writes and retries
// remain individually visible, including recovery immediately after a failure.
const frequentCommands = new Set([
  "tick_wasm_preview", "component_desktop_input", "component_keyboard_view",
  "usb_send_bubble_pixels", "device_connection_snapshot", "usb_get_status",
  "lan_connection_snapshot", "local_widget_snapshot",
]);
const WINDOW_MS = 1000;
const BATCH_SIZE = 24;
const QUEUE_LIMIT = 192;
const pending = [];
let timer;
let inFlight;
let requested = 0;
let incomplete = false;
let uninstall;

function isFrequent(item) {
  return item.module === "command" && frequentCommands.has(item.event);
}

export function recordActivity({ module, event, outcome, elapsedMs, reason, count }) {
  if (!isTauri() || event === UPLOAD || !events.get(module)?.has(event) || !outcomes.has(outcome)) return;
  // Construct fresh objects. Never spread caller data, even for trusted modules.
  const item = { timestampMs: Date.now(), module, event, outcome };
  if (Number.isFinite(elapsedMs)) item.elapsedMs = Math.min(86400000, Math.max(0, Math.round(elapsedMs)));
  if (Number.isFinite(count)) item.count = Math.min(65535, Math.max(1, Math.round(count)));
  if (reasons.has(reason)) item.reason = reason;

  const streamSuccess = isFrequent(item) && outcome === "ok";
  if (streamSuccess) {
    for (let i = pending.length - 1; i >= 0; i--) {
      const earlier = pending[i];
      if (earlier.event !== event) continue;
      const age = item.timestampMs - earlier.timestampMs;
      if (earlier.outcome !== "ok" || age < 0 || age >= WINDOW_MS) break;
      earlier.count = Math.min(65535, (earlier.count ?? 1) + (item.count ?? 1));
      earlier.elapsedMs = Math.max(earlier.elapsedMs ?? 0, item.elapsedMs ?? 0);
      return;
    }
  }
  if (pending.length >= QUEUE_LIMIT) {
    incomplete = true;
    if (streamSuccess) return;
    let replace = pending.findIndex(p => isFrequent(p) && p.outcome === "ok");
    if (replace < 0) replace = pending.findIndex(isFrequent);
    if (replace < 0) replace = pending.findIndex(p => p.outcome === "ok");
    pending.splice(Math.max(0, replace), 1);
  }
  pending.push(item);
  schedule();
}

function schedule() {
  if (pending.length && !timer && !inFlight) timer = setTimeout(drain, WINDOW_MS);
}

// Only one local write at a time. A slow or unavailable logger must never hold up
// the original invoke, recursively log its own failures, or accumulate IPC calls.
function drain() {
  // Capture a boundary so new preview ticks cannot keep an export waiting.
  // A flush during an ongoing write can extend the boundary to the latest event.
  requested = pending.length;
  if (inFlight) return inFlight;
  clearTimeout(timer);
  timer = undefined;
  if (!pending.length) return Promise.resolve(true);
  inFlight = (async () => {
    let ok = true;
    while (requested) {
      const batch = pending.splice(0, Math.min(requested, BATCH_SIZE));
      requested -= batch.length;
      try {
        if (await invoke(UPLOAD, { events: batch }) !== true) ok = false;
      } catch {
        ok = false;
      }
    }
    incomplete ||= !ok;
    inFlight = undefined;
    schedule();
    return ok;
  })();
  return inFlight;
}

export async function flushActivity(timeoutMs = 750) {
  let deadline;
  try {
    const written = await Promise.race([
      drain(),
      new Promise(resolve => { deadline = setTimeout(() => resolve(false), timeoutMs); }),
    ]);
    // A previous background drain may already have dropped records. Report
    // that gap on the next export even when there is no pending batch.
    const complete = written && !incomplete;
    incomplete = false;
    return complete;
  } finally {
    clearTimeout(deadline);
  }
}

export function installActivity() {
  if (!isTauri() || typeof window === "undefined" || typeof document === "undefined") return () => {};
  if (uninstall) return uninstall;
  const onError = () => recordActivity({ module: "ui", event: "ui_error", outcome: "error" });
  const onRejection = () => recordActivity({ module: "ui", event: "unhandled_rejection", outcome: "error" });
  const onVisibility = () => {
    const hidden = document.visibilityState === "hidden";
    recordActivity({ module: "ui", event: hidden ? "hidden" : "visible", outcome: "info" });
    if (hidden) void drain();
  };
  window.addEventListener("error", onError);
  window.addEventListener("unhandledrejection", onRejection);
  document.addEventListener("visibilitychange", onVisibility);
  onVisibility();
  uninstall = () => {
    window.removeEventListener("error", onError);
    window.removeEventListener("unhandledrejection", onRejection);
    document.removeEventListener("visibilitychange", onVisibility);
    uninstall = undefined;
  };
  return uninstall;
}
