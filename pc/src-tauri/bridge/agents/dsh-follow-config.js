"use strict";

// The bridge reads the profile before deciding whether to load the DSH worker.
const SOURCE = "deepseek-harness";

function isDshFollowEnabled(env = process.env) {
  // An explicit empty/other enabled list wins over a stale selection.
  if (Object.hasOwn(env, "CLAWD_ENABLED_AGENTS")) {
    return String(env.CLAWD_ENABLED_AGENTS).split(",").some(s => s.trim() === SOURCE);
  }
  return env.CLAWD_SELECTED_AGENT_ID?.trim() === SOURCE;
}

module.exports = { SOURCE, isDshFollowEnabled };
