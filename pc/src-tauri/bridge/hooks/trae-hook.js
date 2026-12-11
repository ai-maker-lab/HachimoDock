"use strict";
const { postStateToRunningServer } = require("./server-config");
const states = {
  SessionStart: "idle", UserPromptSubmit: "working", PreToolUse: "working",
  PostToolUse: "working", Stop: "attention", SessionEnd: "sleeping",
};
function stateForHook(input) {
  const id = input?.session_id;
  const event = input?.hook_event_name;
  const state = event === "Notification" && input.notification_type === "permission_prompt"
    ? "notification" : Object.hasOwn(states, event) ? states[event] : null;
  if (!state || typeof id !== "string" || !id.trim() || id.length > 256) return null;
  const content = event === "UserPromptSubmit" ? input.prompt
    : event === "Stop" ? input.last_assistant_message
    : ["PreToolUse", "PostToolUse"].includes(event) ? input.tool_name : "";
  return { agent_id: "trae", session_id: id, state, event,
    completed_work: event === "Stop",
    ...(typeof content === "string" && content.trim() ? { display_content: content.trim().slice(0, 480) } : {}) };
}
if (require.main === module) {
  const chunks = [];
  let length = 0;
  process.stdin.on("data", bytes => {
    length += bytes.length;
    if (length <= 1024 * 1024) chunks.push(bytes);
  });
  process.stdin.on("end", () => {
    if (length > 1024 * 1024) return;
    try {
      const body = stateForHook(JSON.parse(Buffer.concat(chunks)));
      if (body) postStateToRunningServer(JSON.stringify(body), {timeoutMs: 750}, () => {});
    } catch { /* Status reporting must not change TRAE's tool or approval decision. */ }
  });
}
module.exports = { stateForHook, states };
