"use strict";

function preview(text, limit) {
  if (typeof text !== "string") return "";
  let result = "";
  let bytes = 0;
  for (const char of text.replace(/\s+/g, " ").trim()) {
    bytes += Buffer.byteLength(char);
    if (bytes > limit) break;
    result += char;
  }
  return result;
}

const tools = new Map([
  ["run_command", "运行命令"],
  ["view_file", "读取文件"],
  ["write_to_file", "写入文件"],
  ["replace_file_content", "编辑文件"],
  ["multi_replace_file_content", "编辑文件"],
  ["grep_search", "搜索文件"],
]);

const artifactTools = new Set([
  "write_file",
  "edit_file",
  "write_to_file",
  "replace_file_content",
  "multi_replace_file_content",
]);

function requestsArtifactFeedback(toolCall) {
  if (!toolCall || typeof toolCall !== "object" || !artifactTools.has(toolCall.name)) {
    return false;
  }
  let meta = toolCall.args?.ArtifactMetadata;
  if (typeof meta === "string") {
    try {
      meta = JSON.parse(meta);
    } catch {
      return false;
    }
  }
  return Boolean(meta && typeof meta === "object" && meta.RequestFeedback === true);
}

// Only the user-facing title and response leave the parser. Raw tool results,
// private reasoning, and tool argument contents are never emitted as text or
// metadata; only the boolean `ArtifactMetadata.RequestFeedback === true` gate
// is inspected internally to classify user-approval turns as `waiting_user`.
function parseAntigravityStep(line, previous = {}) {
  let row;
  try {
    row = JSON.parse(line);
  } catch {
    return null;
  }
  return parseAntigravityRecord(row, previous);
}

function parseAntigravityRecord(row, previous = {}, projected = false) {
  if (!row || typeof row !== "object") return null;

  const title = previous.title || "Antigravity";
  const phase = (state, event, content, meta = {}) => ({
    state,
    event: `antigravity:${event}`,
    title,
    content,
    ...meta,
  });
  if (row.status === "ERROR" || row.type === "ERROR_MESSAGE") {
    return phase("error", "error", "执行失败");
  }

  switch (row.type) {
    case "USER_INPUT": {
      const text = typeof row.content === "string" ? row.content : "";
      const request = projected ? text : text.match(/<USER_REQUEST>([\s\S]*?)<\/USER_REQUEST>/)?.[1];
      return {
        ...phase("working", "user_input", "正在思考"),
        title: preview(request ?? text, 84) || title,
      };
    }
    case "PLANNER_RESPONSE": {
      if (Array.isArray(row.tool_calls) && row.tool_calls.length) {
        const previousApproval = Boolean(previous.confirmedFeedback || previous.pendingFeedback);
        const pendingCalls = row.tool_calls.map(call => ({
          id: call?.id ?? call?.tool_call_id,
          name: call?.name,
          feedback: projected ? artifactTools.has(call.name) && call.feedback === true
            : requestsArtifactFeedback(call),
        }));
        const asking = pendingCalls.some(call => call.name === "ask_question");
        return phase(asking ? "waiting_user" : "working", asking ? "waiting_user" : "tool_call",
          asking ? "等你选择" : tools.get(pendingCalls[0]?.name) || "正在使用工具", {
            pendingCalls, confirmedFeedback: previousApproval,
            pendingFeedback: previousApproval || pendingCalls.some(call => call.feedback),
          });
      }
      const response = preview(row.content, 383);
      const awaitingFeedback = Boolean(previous.pendingFeedback);
      if (response) {
        if (row.status === "DONE" || !row.status) {
          return awaitingFeedback
            ? phase("waiting_user", "waiting_user", response)
            : phase("done", "response", response);
        }
        return phase(
          "speaking",
          "response",
          response,
          awaitingFeedback ? { pendingFeedback: true } : {},
        );
      }
      if (row.status === "DONE" && previous.state === "speaking") {
        return awaitingFeedback
          ? phase("waiting_user", "waiting_user", previous.content || "等待确认")
          : phase("done", "completed", previous.content);
      }
      const thinking = projected ? row.thinking === true : typeof row.thinking === "string" && row.thinking.trim();
      if (thinking || (row.status && row.status !== "DONE")) {
        return phase(
          "working",
          "thinking",
          "正在思考",
          awaitingFeedback ? { pendingFeedback: true } : {},
        );
      }
      return awaitingFeedback
        ? phase("waiting_user", "waiting_user", "等待确认")
        : phase("done", "completed", "已完成");
    }
    case "GENERIC": {
      if (!["working", "waiting_user"].includes(previous.state) || row.status === "RUNNING") return null;
      const calls = [...(previous.pendingCalls || [])];
      const resultId = row.tool_call_id ?? row.tool_result?.tool_call_id;
      const resultName = row.tool_name ?? row.tool_result?.name;
      const index = resultId != null ? calls.findIndex(call => call.id === resultId)
        : resultName ? calls.findIndex(call => call.name === resultName) : 0;
      if (calls.length && index < 0) return null;
      const ambiguous = resultId == null && !resultName && calls.some(call => call.feedback)
        && calls.some(call => !call.feedback);
      const [completed] = calls.splice(index, 1);
      // Anonymous parallel results cannot prove which call failed. Keep the
      // approval unless the transcript identifies the failed artifact write.
      const confirmedFeedback = Boolean(previous.confirmedFeedback || ambiguous ||
        (completed?.feedback && !["FAILED", "CANCELED"].includes(row.status)));
      const stillAsking = previous.state === "waiting_user" && calls.length > 0;
      if (!completed && previous.state === "waiting_user") return null;
      return phase(stillAsking ? "waiting_user" : "working", stillAsking ? "waiting_user" : "tool_result",
        stillAsking ? previous.content : "正在处理工具结果", {
          pendingCalls: calls, confirmedFeedback,
          pendingFeedback: confirmedFeedback || calls.some(call => call.feedback),
        });
    }
    default:
      return null;
  }
}

module.exports = { parseAntigravityStep, parseAntigravityRecord };
