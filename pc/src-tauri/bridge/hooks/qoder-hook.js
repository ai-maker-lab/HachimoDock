"use strict";

const { postStateToRunningServer } = require("./server-config");
const {
  displayText,
  isInternalQoderPrompt,
  readQoderTranscriptMeta,
} = require("./qoder-transcript");

const HOOK_STATES = {
  SessionStart: "idle",
  UserPromptSubmit: "working",
  PreToolUse: "working",
  PostToolUse: "working",
  PostToolUseFailure: "working",
  PermissionRequest: "notification",
  Stop: "attention",
  StopFailure: "error",
  SessionEnd: "sleeping",
};

function compactText(value, limit = 480) {
  if (typeof value !== "string") return "";
  return value.replace(/\s+/g, " ").trim().slice(0, limit);
}

function stateForHook(input, options = {}) {
  if (!input || typeof input !== "object" || Array.isArray(input)) return null;
  const id = input.session_id;
  const event = input.hook_event_name;
  if (typeof id !== "string" || !id.trim() || id.length > 256) return null;
  if (typeof event !== "string" || !event.trim()) return null;

  let state = null;
  if (event === "Notification") {
    const type = typeof input.notification_type === "string" ? input.notification_type.trim() : "";
    if (type === "permission_prompt" || type === "elicitation_dialog") state = "notification";
    else if (type === "idle_prompt") state = "idle";
  } else if (Object.hasOwn(HOOK_STATES, event)) {
    state = HOOK_STATES[event];
  }
  if (!state) return null;

  if (event === "UserPromptSubmit" && isInternalQoderPrompt(input.prompt)) {
    return null;
  }

  const trimmedId = id.trim();
  const toolName = compactText(input.tool_name, 160);
  const cwd = typeof input.cwd === "string" && input.cwd.trim()
    ? input.cwd.trim().slice(0, 512)
    : "";
  const transcriptPath = typeof input.transcript_path === "string" && input.transcript_path.trim()
    ? input.transcript_path.trim().slice(0, 512)
    : "";

  let content = event === "UserPromptSubmit"
    ? compactText(input.prompt, 480)
    : event === "Stop"
      ? displayText(input.last_assistant_message, 480)
      : event === "StopFailure"
        ? compactText(input.error || input.error_details, 480)
        : event === "Notification"
          ? compactText(input.message || input.title, 480)
          : event === "PermissionRequest"
            ? compactText(input.message || toolName, 480)
            : ["PreToolUse", "PostToolUse", "PostToolUseFailure"].includes(event)
              ? compactText(toolName || input.error, 480)
              : "";

  let sessionTitle = compactText(input.session_title, 120);
  if (event === "Stop" && (!content || !sessionTitle)) {
    const meta = readQoderTranscriptMeta({
      transcriptPath,
      sessionId: trimmedId,
      ...(options.projectRoots ? { projectRoots: options.projectRoots } : {}),
      ...(options.home ? { home: options.home } : {}),
    });
    if (!content && meta.reply) content = meta.reply;
    if (!sessionTitle && meta.title) sessionTitle = meta.title;
  }

  return {
    agent_id: "qoder",
    session_id: trimmedId,
    state,
    event,
    completed_work: event === "Stop",
    ...(sessionTitle ? { session_title: sessionTitle } : {}),
    ...(content ? { display_content: content } : {}),
    ...(event === "Stop" && content ? { last_assistant_message: content } : {}),
    ...(toolName ? { tool_name: toolName } : {}),
    ...(cwd ? { cwd } : {}),
    ...(transcriptPath ? { transcript_path: transcriptPath } : {}),
  };
}

if (require.main === module) {
  const chunks = [];
  let length = 0;
  process.stdin.on("data", (bytes) => {
    length += bytes.length;
    if (length <= 1024 * 1024) chunks.push(bytes);
  });
  process.stdin.on("end", () => {
    if (length > 1024 * 1024) return;
    try {
      const parsed = JSON.parse(Buffer.concat(chunks).toString("utf8"));
      const publish = (body) => {
        if (body) postStateToRunningServer(JSON.stringify(body), { timeoutMs: 750 }, () => {});
      };
      // Qoder can invoke the Stop hook ~20-30ms before the final assistant text row
      // finishes flushing to the project transcript JSONL, and may omit transcript_path.
      // Retry briefly using bounded session-id transcript lookup before publishing.
      const STOP_RETRY_DELAYS_MS = [80, 120, 160];
      const publishWithRetry = (attempt) => {
        const body = stateForHook(parsed);
        if (
          body
          && body.event === "Stop"
          && !body.display_content
          && attempt < STOP_RETRY_DELAYS_MS.length
        ) {
          setTimeout(() => {
            try {
              publishWithRetry(attempt + 1);
            } catch {
              publish(body);
            }
          }, STOP_RETRY_DELAYS_MS[attempt]);
          return;
        }
        publish(body);
      };
      publishWithRetry(0);
    } catch {
      // Status reporting must never block or alter Qoder's tool/approval decisions.
    }
  });
}

module.exports = {
  HOOK_STATES,
  stateForHook,
};
