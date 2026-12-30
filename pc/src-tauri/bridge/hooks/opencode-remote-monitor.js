#!/usr/bin/env node
"use strict";
/**
 * [Input] OpenCode V2 HTTP/SSE event stream (`OPENCODE_SERVER_URL` or `--url`, default `http://127.0.0.1:4096/event`).
 * [Output] Best-effort POSTs to the local or SSH-tunneled HachimiDock bridge `/state` endpoint with `agent_id: "opencode"`.
 * [Pos] Standalone zero-dependency status follower for local or remote Linux OpenCode V2 instances.
 */

const http = require("node:http");
const https = require("node:https");
const { postStateToRunningServer, readHostPrefix } = require("./remote-bridge-config");

const DEFAULT_OPENCODE_URL = "http://127.0.0.1:4096/event";
const MIN_RECONNECT_MS = 1000;
const MAX_RECONNECT_MS = 30000;

function compactText(value, maxLength) {
  if (typeof value !== "string") return "";
  const text = value.replace(/\s+/g, " ").trim();
  if (!text) return "";
  return text.length > maxLength ? `${text.slice(0, Math.max(0, maxLength - 3))}...` : text;
}

function resolveOpenCodeUrl(raw = process.env.OPENCODE_SERVER_URL || DEFAULT_OPENCODE_URL) {
  const trimmed = String(raw || DEFAULT_OPENCODE_URL).trim();
  const parsed = new URL(trimmed);
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new Error(`Unsupported OpenCode URL scheme: ${parsed.protocol}`);
  }
  if (!parsed.pathname || parsed.pathname === "/") {
    parsed.pathname = "/event";
  }
  return parsed;
}

function extractSessionId(props) {
  if (!props || typeof props !== "object") return "default";
  const candidates = [
    props.sessionID,
    props.sessionId,
    props.session_id,
    props.info && props.info.sessionID,
    props.info && props.info.sessionId,
    props.info && props.info.id,
    props.part && props.part.sessionID,
    props.part && props.part.sessionId,
    props.session && props.session.id,
  ];
  for (const value of candidates) {
    if (typeof value === "string" && value.trim()) return value.trim().slice(0, 128);
  }
  return "default";
}

function extractSessionTitle(props) {
  if (!props || typeof props !== "object") return "";
  const candidates = [
    props.title,
    props.info && props.info.title,
    props.session && props.session.title,
  ];
  for (const value of candidates) {
    const text = compactText(value, 160);
    if (text) return text;
  }
  return "";
}

function mapOpenCodeEvent(rawEvent) {
  if (!rawEvent || typeof rawEvent !== "object") return null;
  const type = typeof rawEvent.type === "string" ? rawEvent.type.trim() : "";
  if (!type) return null;
  const props = rawEvent.properties && typeof rawEvent.properties === "object"
    ? rawEvent.properties
    : rawEvent;
  const sessionId = extractSessionId(props);
  const sessionTitle = extractSessionTitle(props);
  let state = null;
  let displayContent = "";
  let tokenUsage = null;

  if (type === "session.created") {
    state = "idle";
  } else if (type === "session.idle") {
    state = "attention";
  } else if (type === "session.error") {
    state = "error";
    displayContent = compactText(props.error?.message || props.message || "", 240);
  } else if (type === "session.compacted") {
    state = "sweeping";
  } else if (type === "session.status") {
    const statusType = String(props.status?.type || props.status || "").toLowerCase();
    if (statusType === "busy" || statusType === "retry" || statusType === "running") {
      state = "working";
    } else if (statusType === "idle") {
      state = "attention";
    } else if (statusType === "error") {
      state = "error";
    }
  } else if (type === "permission.updated" || type === "permission.asked") {
    state = "notification";
    displayContent = compactText(props.title || props.message || props.tool || "等待授权确认", 240);
  } else if (type === "permission.replied") {
    state = "working";
  } else if (type === "message.updated") {
    const info = props.info && typeof props.info === "object" ? props.info : props;
    const role = String(info.role || "").toLowerCase();
    if (role === "user") {
      state = "working";
    } else if (role === "assistant") {
      if (info.error) {
        state = "error";
        displayContent = compactText(info.error.message || "", 240);
      } else if (info.tokens && typeof info.tokens === "object") {
        tokenUsage = info.tokens;
        state = info.finish ? "attention" : "speaking";
      }
    }
  } else if (type === "message.part.updated") {
    const part = props.part && typeof props.part === "object" ? props.part : props;
    const partType = String(part.type || "").toLowerCase();
    if (partType === "subtask" || partType === "agent") {
      state = "juggling";
      displayContent = compactText(part.description || part.prompt || "", 240);
    } else if (partType === "tool" || partType === "tool-invocation") {
      const toolState = String(part.state?.status || part.status || "").toLowerCase();
      if (toolState === "error" || toolState === "failed") {
        state = "error";
        displayContent = compactText(part.state?.error || part.tool || "", 240);
      } else {
        state = "working";
        displayContent = compactText(part.tool || part.state?.title || "", 120);
      }
    } else if (partType === "text" || partType === "reasoning") {
      state = "speaking";
      displayContent = compactText(part.text || props.delta || "", 240);
    }
  }

  if (!state) return null;
  const payload = {
    agent_id: "opencode",
    state,
    session_id: sessionId,
    event: type,
  };
  if (sessionTitle) payload.session_title = sessionTitle;
  if (displayContent) payload.display_content = displayContent;
  if (tokenUsage) payload.token_usage = tokenUsage;
  return payload;
}

function createSseParser(onEvent) {
  let buffer = "";
  let dataLines = [];
  const flush = () => {
    if (!dataLines.length) return;
    const raw = dataLines.join("\n").trim();
    dataLines = [];
    if (!raw || raw === "[DONE]") return;
    try {
      onEvent(JSON.parse(raw));
    } catch {
      // Ignore malformed or non-JSON keepalive comments.
    }
  };
  return {
    push(chunk) {
      buffer += String(chunk || "");
      if (buffer.length > 256 * 1024) {
        buffer = "";
        dataLines = [];
        return;
      }
      let idx;
      while ((idx = buffer.indexOf("\n")) >= 0) {
        const line = buffer.slice(0, idx).replace(/\r$/, "");
        buffer = buffer.slice(idx + 1);
        if (!line) {
          flush();
        } else if (line.startsWith("data:")) {
          dataLines.push(line.slice(5).trimStart());
        }
      }
    },
    end() {
      if (buffer) {
        const line = buffer.replace(/\r$/, "");
        buffer = "";
        if (line.startsWith("data:")) dataLines.push(line.slice(5).trimStart());
      }
      flush();
    },
  };
}

function parseCliArgs(argv) {
  let url = process.env.OPENCODE_SERVER_URL || DEFAULT_OPENCODE_URL;
  let port = null;
  let once = false;
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--once") once = true;
    else if (arg === "--url" && argv[i + 1]) url = argv[++i];
    else if (arg.startsWith("--url=")) url = arg.slice(6);
    else if (arg === "--port" && argv[i + 1]) port = Number(argv[++i]);
    else if (arg.startsWith("--port=")) port = Number(arg.slice(7));
  }
  return { url, port, once };
}

function runMonitor(options = {}) {
  const targetUrl = resolveOpenCodeUrl(options.url);
  const preferredPort = Number.isInteger(options.port) ? options.port : undefined;
  const once = Boolean(options.once);
  const remote = Boolean(process.env.CLAWD_REMOTE);
  const host = remote ? readHostPrefix() : "";
  const client = options.client || (targetUrl.protocol === "https:" ? https : http);
  const minReconnectMs = Number.isFinite(options.minReconnectMs) ? options.minReconnectMs : MIN_RECONNECT_MS;
  const maxReconnectMs = Number.isFinite(options.maxReconnectMs) ? options.maxReconnectMs : MAX_RECONNECT_MS;
  const postState = typeof options.postState === "function"
    ? options.postState
    : (body, postOpts, cb) => postStateToRunningServer(body, postOpts, cb);
  let backoffMs = minReconnectMs;
  let stopped = false;
  let activeReq = null;
  let reconnectTimer = null;

  const scheduleReconnect = () => {
    if (stopped || once || reconnectTimer) return;
    const delay = backoffMs;
    backoffMs = Math.min(maxReconnectMs, backoffMs * 2);
    reconnectTimer = setTimeout(connect, delay);
  };

  const connect = () => {
    reconnectTimer = null;
    if (stopped) return;
    let settled = false;
    const parser = createSseParser((event) => {
      const mapped = mapOpenCodeEvent(event);
      if (!mapped) return;
      if (host) mapped.host = host;
      postState(
        JSON.stringify(mapped),
        { preferredPort, timeoutMs: remote ? 300 : 150 },
        () => {
          if (once) {
            stopped = true;
            if (activeReq) activeReq.destroy();
          }
        },
      );
    });

    let req = null;
    const finish = (flushParser) => {
      if (settled) return;
      settled = true;
      if (activeReq === req) activeReq = null;
      if (flushParser) parser.end();
      scheduleReconnect();
    };

    req = client.request(
      targetUrl,
      {
        method: "GET",
        headers: { Accept: "text/event-stream", "Cache-Control": "no-cache" },
      },
      (res) => {
        if (settled || stopped) {
          res.resume();
          return;
        }
        if (res.statusCode && res.statusCode >= 200 && res.statusCode < 300) {
          backoffMs = minReconnectMs;
          res.setEncoding("utf8");
          res.on("data", (chunk) => {
            if (!settled && !stopped) parser.push(chunk);
          });
          res.on("end", () => finish(true));
          res.on("error", () => finish(false));
          res.on("close", () => finish(false));
        } else {
          res.on("error", () => finish(false));
          res.resume();
          finish(false);
        }
      },
    );

    activeReq = req;
    req.on("error", () => finish(false));
    req.end();
  };

  connect();
  return () => {
    stopped = true;
    if (reconnectTimer) {
      clearTimeout(reconnectTimer);
      reconnectTimer = null;
    }
    if (activeReq) {
      activeReq.destroy();
      activeReq = null;
    }
  };
}

if (require.main === module) {
  const stop = runMonitor(parseCliArgs(process.argv.slice(2)));
  process.on("SIGINT", () => { stop(); process.exit(0); });
  process.on("SIGTERM", () => { stop(); process.exit(0); });
}

module.exports = {
  DEFAULT_OPENCODE_URL,
  createSseParser,
  mapOpenCodeEvent,
  parseCliArgs,
  resolveOpenCodeUrl,
  runMonitor,
};
