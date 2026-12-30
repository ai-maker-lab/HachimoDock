"use strict";

/*
 * [Input] Agent adapters, session-status providers, and HTTP inject/list requests.
 * [Output] Loopback/Host/origin-validated Session snapshots, cursor events and streamed Agent injections with cleanup.
 * [Pos] HTTP boundary for Agent Session Bus.
 */

const crypto = require("crypto");
const { createCapability } = require("./local-capability");
const http = require("http");
const { validateLocalRequest, isLoopback } = require("./http-boundary");
const { isInternalCodexSession } = require("./util/codex-session-filter");

const {
  openSseStream,
  writeSseEvent,
  endSseStream,
  startSseHeartbeat,
} = require("./sse");

const MAX_REQUEST_BYTES = 64 * 1024;
const ACTIVE_SESSION_STATES = new Set([
  "working",
  "thinking",
  "tool_running",
  "speaking",
  "waiting_user",
]);
const ACTIVE_ONLY_DISPLAY_CONTENT = /^(正在处理|正在思考|正在执行|正在回复)/;

function normalizeSessionDisplayContent(agentId, state, status) {
  const value = status.displayContent;
  const content = typeof value === "string" ? value.trim() : "";
  // MiniMax and Orca write a fresh, turn-bound display for every lifecycle event.
  if ((agentId === "minimax" || agentId === "orca") && state === "done") return content;
  // MiCo GUI always supplies a fresh final reply or a terminal fallback.
  if (agentId === "mico" && state === "done" && /^gui-[a-f0-9]{24}$/.test(status.id)) return content;
  // A final MiMo Desktop answer can legitimately start with 正在处理….
  if (agentId === "mimocode" && state === "done" && status.mimoDesktopReply === true) return content;
  if (!content || ACTIVE_SESSION_STATES.has(state) || !ACTIVE_ONLY_DISPLAY_CONTENT.test(content)) {
    return content;
  }
  if (state === "done") return "已完成";
  if (state === "error") return "执行失败";
  return "";
}

function readJsonBody(req) {
  return new Promise((resolve, reject) => {
    let total = 0;
    const chunks = [];
    req.on("data", (chunk) => {
      total += chunk.length;
      if (total > MAX_REQUEST_BYTES) {
        reject(Object.assign(new Error("payload too large"), { code: "PAYLOAD_TOO_LARGE", statusCode: 413 }));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on("end", () => {
      try {
        const raw = Buffer.concat(chunks).toString("utf8");
        if (!raw.trim()) {
          resolve({});
          return;
        }
        resolve(JSON.parse(raw));
      } catch (error) {
        reject(Object.assign(new Error("invalid JSON body"), { code: "INVALID_JSON", statusCode: 400, cause: error }));
      }
    });
    req.on("error", reject);
  });
}

// Browser pages can send simple requests to loopback even when they cannot
// read the response. Only the app webview and local development UI may attach
// an Origin; native sidecars and CLI clients normally send no Origin.
const ALLOWED_REQUEST_HEADERS = "content-type, accept, x-requested-with";
const ALLOWED_METHODS = "GET, POST, OPTIONS";
const ALLOWED_ORIGINS = new Set([
  "tauri://localhost",
  "http://tauri.localhost",
  "https://tauri.localhost",
  "http://localhost:4173",
  "http://127.0.0.1:4173",
]);
function isTrustedOrigin(req) {
  const origin = req.headers.origin;
  return !origin || ALLOWED_ORIGINS.has(origin);
}
function corsHeaders(req) {
  const origin = req.headers.origin;
  if (!origin || !ALLOWED_ORIGINS.has(origin)) return {};
  return {
    "Access-Control-Allow-Origin": origin,
    Vary: "Origin",
    "Access-Control-Allow-Methods": ALLOWED_METHODS,
    "Access-Control-Allow-Headers": ALLOWED_REQUEST_HEADERS,
    // Expose so EventSource-style readers can see SSE control headers.
    "Access-Control-Expose-Headers": "content-type",
    "Access-Control-Max-Age": "600",
  };
}

function sendJson(req, res, status, body) {
  if (res.headersSent || res.writableEnded) return;
  const payload = Buffer.from(JSON.stringify(body), "utf8");
  res.writeHead(status, {
    "Content-Type": "application/json; charset=utf-8",
    "Content-Length": String(payload.length),
    ...corsHeaders(req),
  });
  res.end(payload);
}

function sendNoContent(req, res, status = 204) {
  if (res.headersSent || res.writableEnded) return;
  res.writeHead(status, corsHeaders(req));
  res.end();
}

class AgentSessionBus {
  /**
   * @param {object} opts
   * @param {number} [opts.port]
   * @param {string} [opts.host]
   * @param {import("./registry").AdapterRegistry} opts.registry
   * @param {() => object} [opts.followHealthProvider]
   * @param {(agentId: string) => Array<object>|Promise<Array<object>>} [opts.sessionStatusProvider]
   * @param {(agentId: string, options: object) => object|Promise<object>} [opts.sessionEventProvider]
   * @param {(level: string, msg: string, details?: object) => void} [opts.log]
   */
  constructor({
    port = 8181,
    host = "127.0.0.1",
    registry,
    capability = createCapability(),
    followHealthProvider,
    sessionStatusProvider,
    sessionEventProvider,
    log,
  } = {}) {
    if (!registry) throw new Error("AgentSessionBus requires a registry");
    if (!isLoopback(host)) throw new Error("AgentSessionBus must bind to loopback");
    this.port = port;
    this.host = host;
    this.registry = registry;
    this.capability = capability;
    this.followHealthProvider = followHealthProvider;
    this.sessionStatusProvider = typeof sessionStatusProvider === "function"
      ? sessionStatusProvider
      : null;
    this.sessionEventProvider = typeof sessionEventProvider === "function"
      ? sessionEventProvider
      : null;
    this.log = log || (() => {});
    this._server = null;
    this._actualPort = null;
    /** @type {Map<string, {abort: () => void, agentId: string, sessionId: string, startedAt: number}>} */
    this._activeRuns = new Map();
    this._stateRevision = 0;
    this._stateChanges = [];
    this._stateWaiters = new Set();
  }

  start(transport) {
    if (this._server || this.managed) {
      throw new Error("AgentSessionBus already started");
    }
    if (transport) {
      this._actualPort = this.port;
      this.managed = transport;
      return Promise.resolve(this.port);
    }
    return new Promise((resolve, reject) => {
      const server = http.createServer((req, res) => this.handleRequest(req, res));
      const onError = (err) => {
        server.removeListener("listening", onListening);
        reject(err);
      };
      const onListening = () => {
        server.removeListener("error", onError);
        const addr = server.address();
        this._actualPort = addr && typeof addr === "object" ? addr.port : this.port;
        this._server = server;
        this.log("info", "bus listening", { host: this.host, port: this._actualPort, adapters: this.registry.ids() });
        resolve(this._actualPort);
      };
      server.once("error", onError);
      server.once("listening", onListening);
      server.listen(this.port, this.host);
    });
  }

  async stop() {
    this.managed = null;
    for (const [, run] of this._activeRuns) {
      try { run.abort(); } catch { /* ignore */ }
    }
    this._activeRuns.clear();
    for (const wake of this._stateWaiters) wake();
    for (const id of this.registry.ids()) this.registry.get(id)?.dispose?.();
    if (!this._server) return;
    const server = this._server;
    this._server = null;
    await new Promise((resolve) => server.close(() => resolve()));
    this.log("info", "bus stopped", {});
  }

  /** @returns {number|null} */
  port_() {
    return this._actualPort;
  }

  authorizationHeaders(role) { return this.capability.headers(role); }

  async handleRequest(req, res) {
    const boundaryError = validateLocalRequest(req, { allowAppOrigin: true });
    if (boundaryError) {
      sendJson(req, res, 403, { ok: false, error: boundaryError, code: "UNTRUSTED_ORIGIN" });
      return;
    }
    const url = new URL(req.url, `http://127.0.0.1:${this._actualPort || this.port}`);
    if (!isTrustedOrigin(req)) {
      sendJson(req, res, 403, { ok: false, error: "untrusted browser origin", code: "UNTRUSTED_ORIGIN" });
      return;
    }
    // Short-circuit CORS preflights before any route dispatch — every fetch
    // from the Tauri webview (`tauri://localhost`) issues an OPTIONS first
    // for non-simple requests (e.g. POST application/json).
    if (req.method === "OPTIONS") {
      sendNoContent(req, res, 204);
      return;
    }
    const route = `${req.method} ${url.pathname}`;
    if (route !== "GET /agent/health" && !this.capability.authorize(req, req.method === "GET" ? ["read", "control"] : ["control"])) {
      sendJson(req, res, 401, { ok: false, code: "CAPABILITY_REQUIRED" });
      return;
    }
    try {
      switch (route) {
        case "GET /agent/health":
          sendJson(req, res, 200, { ok: true, service: "agent-session-bus" });
          return;
        case "GET /agent/state-revision":
          this._handleStateRevision(req, res, url);
          return;
        case "GET /agent/status":
          await this._handleStatus(req, res, url);
          return;
        case "GET /agent/sessions":
          await this._handleSessions(req, res, url);
          return;
        case "GET /agent/session-events":
          await this._handleSessionEvents(req, res, url);
          return;
        case "POST /agent/inject":
          await this._handleInject(req, res, url);
          return;
        case "POST /agent/cancel":
          await this._handleCancel(req, res, url);
          return;
        default:
          sendJson(req, res, 404, { ok: false, error: `no route ${route}` });
          return;
      }
    } catch (error) {
      const status = Number.isFinite(error?.statusCode) ? error.statusCode : 500;
      this.log("error", "request failed", {
        route,
        error: String(error && error.stack ? error.stack : error),
      });
      if (!res.headersSent) {
        sendJson(req, res, status, { ok: false, error: error?.message || "internal error", code: error?.code || "INTERNAL" });
      } else if (!res.writableEnded) {
        try { res.end(); } catch { /* ignore */ }
      }
    }
  }

  // The native monitor can request the bounded list of changed snapshot
  // keys. Never send paths, raw session IDs or message text.
  stateChanged(kind, keys) {
    this._stateRevision++;
    const valid = (kind === "state" || kind === "speech") &&
      Array.isArray(keys) && keys.length >= 1 && keys.length <= 2 &&
      keys.every(key => typeof key === "string" && key.length <= 100 &&
        /^[a-z0-9_-]{1,64}(?:--session-[a-f0-9]{24})?$/.test(key));
    this._stateChanges.push(valid ? {kind, keys: [...keys]} : null);
    if (this._stateChanges.length > 64) this._stateChanges.shift();
    this.managed?.revision(kind, valid ? keys : []);
    for (const wake of [...this._stateWaiters]) wake();
  }

  _stateWindow(url) {
    const revision = this._stateRevision;
    if (url.searchParams.get("keys") !== "1") return { revision };
    const prior = url.searchParams.get("after");
    const pending = revision - Number(prior);
    if (prior === null || !/^(0|[1-9][0-9]*)$/.test(prior) ||
        !Number.isSafeInteger(pending) || pending < 0 || pending > this._stateChanges.length)
      return { revision, changes: null };
    const changes = this._stateChanges.slice(this._stateChanges.length - pending);
    return { revision, changes: changes.includes(null) ? null : changes };
  }

  _handleStateRevision(req, res, url) {
    const send = () => sendJson(req, res, 200, this._stateWindow(url));
    if (url.searchParams.get("after") !== String(this._stateRevision)) return send();
    if (this._stateWaiters.size >= 8) return sendJson(req, res, 429, { ok: false });
    const close = () => {
      this._stateWaiters.delete(wake);
      clearTimeout(timer);
      res.off("close", close);
    };
    const wake = () => {
      close();
      if (!res.destroyed) send();
    };
    const timer = setTimeout(wake, 15000);
    this._stateWaiters.add(wake);
    res.once("close", close);
  }

  async _handleStatus(req, res, url) {
    const id = url.searchParams.get("agentId");
    const adapters = await this.registry.statusAll({ fresh: false, agentId: id });
    const followHealth = this.followHealthProvider?.();
    sendJson(req, res, 200, { ok: true, adapters, ...(followHealth ? { followHealth } : {}) });
  }

  async _handleSessions(req, res, url) {
    const agentId = url.searchParams.get("agentId");
    const limit = Number.parseInt(url.searchParams.get("limit") || "20", 10);
    if (!agentId) {
      sendJson(req, res, 400, { ok: false, error: "agentId is required" });
      return;
    }
    const adapter = this.registry.get(agentId);
    if (!adapter) {
      sendJson(req, res, 404, { ok: false, error: `unknown agentId: ${agentId}` });
      return;
    }
    // DSH readiness itself queries /sessions. A single strict read is newer
    // than the cached probe and distinguishes a real empty list from an outage.
    const strictDsh = agentId === "deepseek-harness";
    const probe = strictDsh ? null : await this.registry.statusOne(agentId);
    let sessions = [];
    const safeLimit = Number.isFinite(limit) && limit > 0 ? limit : 20;
    const agentPrefix = `${agentId}:`;
    const normalizeStatusId = (value) => {
      const id = typeof value === "string" ? value.trim() : "";
      return id.startsWith(agentPrefix) ? id.slice(agentPrefix.length) : id;
    };
    // Codex Desktop history is available without a CLI for launching turns.
    if (strictDsh || probe.ready || agentId === "claude-code" || agentId === "codex") {
      try {
        sessions = await adapter.listSessions(strictDsh ? { limit: safeLimit, strict: true } : { limit: safeLimit });
      } catch (error) {
        this.log("warn", "listSessions failed", { agentId, error: String(error?.message || error) });
        sendJson(req, res, 503, { ok: false, code: "SESSION_SNAPSHOT_INCOMPLETE" });
        return;
      }
    }
    if (this.sessionStatusProvider) {
      try {
        const statuses = await this.sessionStatusProvider(agentId);
        const byId = new Map();
        for (const status of Array.isArray(statuses) ? statuses : []) {
          const rawId = typeof status?.id === "string" ? status.id.trim() : "";
          const id = normalizeStatusId(rawId);
          if (!id) continue;
          byId.set(id, status);
          if (rawId) byId.set(rawId, status);
        }
        const seen = new Set();
        sessions = sessions.map((session) => {
          const rawId = typeof session?.id === "string" ? session.id.trim() : "";
          const id = normalizeStatusId(rawId);
          if (id) seen.add(id);
          const status = byId.get(rawId) || byId.get(id);
          if (status) {
            const state = status.state || "idle";
            const displayContent = normalizeSessionDisplayContent(agentId, state, status);
            return {
              ...session,
              state,
              statusUpdatedAt: status.updatedAt || 0,
              ...(agentId === "workbuddy" ? { sessionClosed: status.sessionClosed === true } : {}),
              ...(typeof status.displayTitle === "string" && status.displayTitle
                ? { displayTitle: status.displayTitle }
                : {}),
              ...(displayContent
                ? { displayContent }
                : {}),
              ...(typeof status.transcriptPath === "string" && status.transcriptPath
                ? { transcriptPath: status.transcriptPath }
                : {}),
            };
          }
          return session;
        });
        if (agentId === "claude-code" || agentId === "codex" || agentId === "mimocode" || agentId === "workbuddy" || agentId === "devin" || agentId === "cursor-agent" || agentId === "kiro" || agentId === "mico" || agentId === "opencode" || agentId === "trae" || agentId === "qoder" || agentId === "doubao-work" || agentId === "qianwen-work" || agentId === "minimax" || agentId === "orca" || agentId === "antigravity" || agentId === "hermes" || agentId === "pi") {
          for (const status of Array.isArray(statuses) ? statuses : []) {
            const id = normalizeStatusId(status?.id);
            if (!id || seen.has(id)) continue;
            const state = status.state || "idle";
            const statusTitle = typeof status.title === "string" ? status.title.trim() : "";
            const displayTitle = typeof status.displayTitle === "string"
              ? status.displayTitle.trim()
              : "";
            const title = agentId === "codex"
              ? [statusTitle, displayTitle].find((value) => value && value !== "Codex 会话") || ""
              : statusTitle || displayTitle || (agentId === "devin" ? "Devin 会话" : agentId === "workbuddy" ? "WorkBuddy 会话" : agentId === "mimocode" ? "MiMoCode 会话" : agentId === "cursor-agent" ? "Cursor 会话" : agentId === "kiro" ? "Kiro 会话" : agentId === "mico" ? "MiCO 任务" : agentId === "opencode" ? "OpenCode 会话" : agentId === "trae" ? "TRAE 会话" : agentId === "qoder" ? "Qoder 会话" : agentId === "doubao-work" ? "豆包工作会话" : agentId === "qianwen-work" ? "千问办公会话" : agentId === "minimax" ? "MiniMax Code 会话" : agentId === "orca" ? "Orca 会话" : agentId === "antigravity" ? "Antigravity 会话" : agentId === "hermes" ? "Hermes 会话" : agentId === "pi" ? "Pi" : "Claude 会话");
            const resolvedDisplayTitle = agentId === "codex" && displayTitle === "Codex 会话"
              ? title
              : displayTitle || title;
            const displayContent = normalizeSessionDisplayContent(agentId, state, status);
            // Codex's durable session scan can briefly omit a live Desktop
            // thread. Keep only titled active tracker records as the bridge;
            // unseen terminal records may be internal turns or old history.
            if (agentId === "codex" && (!ACTIVE_SESSION_STATES.has(state) || !title)) {
              continue;
            }
            if (
              agentId === "claude-code"
              && title === "Claude 会话"
              && !displayContent
            ) {
              continue;
            }
            sessions.push({
              id,
              name: title,
              summary: title,
              cwd: typeof status.cwd === "string" ? status.cwd : undefined,
              lastModified: status.updatedAt || 0,
              statusUpdatedAt: status.updatedAt || 0,
              ...(agentId === "workbuddy" ? { sessionClosed: status.sessionClosed === true } : {}),
              state,
              displayTitle: resolvedDisplayTitle,
              displayContent,
              transcriptPath: status.transcriptPath || undefined,
              surface: "desktop",
            });
            seen.add(id);
          }
        }
      } catch (error) {
        this.log("warn", "session status provider failed", { agentId, error: String(error?.message || error) });
        sendJson(req, res, 503, { ok: false, code: "SESSION_SNAPSHOT_INCOMPLETE" });
        return;
      }
    }
    if (agentId === "codex") {
      sessions = sessions.filter((session) => !isInternalCodexSession(session));
    }
    sessions.sort((a, b) => (b.statusUpdatedAt || b.lastModified || 0) - (a.statusUpdatedAt || a.lastModified || 0));
    if (
      agentId === "claude-code"
      && sessions.some((session) => normalizeStatusId(session?.id) !== "claude:local")
    ) {
      sessions = sessions.filter((session) => normalizeStatusId(session?.id) !== "claude:local");
    }
    // Claude CLI history is broader than the Desktop client's routable Code
    // list. Once Desktop metadata or a Desktop hook identifies that surface,
    // keep the device queue on that surface so previous/next never selects a
    // JSONL that claude://resume cannot open.
    if (
      agentId === "claude-code"
      && sessions.some((session) => session?.surface === "desktop")
    ) {
      sessions = sessions.filter((session) => session?.surface === "desktop");
    }
    sessions = sessions.slice(0, safeLimit);
    const ready = strictDsh || probe.ready || sessions.length > 0;
    sendJson(req, res, 200, {
      ok: true,
      agentId,
      ready,
      reason: ready ? null : probe.reason,
      sessions,
    });
  }

  async _handleSessionEvents(req, res, url) {
    const agentId = url.searchParams.get("agentId");
    if (!agentId) {
      sendJson(req, res, 400, { ok: false, error: "agentId is required" });
      return;
    }
    if (!this.registry.get(agentId)) {
      sendJson(req, res, 404, { ok: false, error: `unknown agentId: ${agentId}` });
      return;
    }

    const hasCursor = url.searchParams.has("cursor");
    const cursorText = url.searchParams.get("cursor");
    const cursor = hasCursor ? Number(cursorText) : undefined;
    if (hasCursor && (!Number.isFinite(cursor) || cursor < 0)) {
      sendJson(req, res, 400, { ok: false, error: "cursor must be a non-negative number" });
      return;
    }
    const requestedLimit = Number.parseInt(url.searchParams.get("limit") || "100", 10);
    const limit = Number.isFinite(requestedLimit) && requestedLimit > 0
      ? Math.min(requestedLimit, 200)
      : 100;
    const streamId = url.searchParams.get("streamId") || "";
    let result = { streamId: "", cursor: 0, reset: false, events: [] };
    if (this.sessionEventProvider) {
      const waitMs = Number(url.searchParams.get("waitMs") || 0);
      const options = { cursor, streamId, limit };
      if (hasCursor && Number.isInteger(waitMs) && waitMs > 0) {
        const ctl = new AbortController();
        const cancel = () => ctl.abort();
        res.once("close", cancel);
        try {
          result = await this.sessionEventProvider(agentId, {
            ...options, waitMs: Math.min(waitMs, 2000), signal: ctl.signal,
          }) || result;
        } finally {
          res.off("close", cancel);
        }
        if (res.destroyed) return;
      } else {
        result = await this.sessionEventProvider(agentId, options) || result;
      }
    }

    const agentPrefix = `${agentId}:`;
    const normalizeStatusId = (value) => {
      const id = typeof value === "string" ? value.trim() : "";
      return id.startsWith(agentPrefix) ? id.slice(agentPrefix.length) : id;
    };
    const events = (Array.isArray(result.events) ? result.events : [])
      .map((event) => {
        const session = event?.session && typeof event.session === "object"
          ? event.session
          : null;
        const id = normalizeStatusId(session?.id);
        if (!session || !id) return null;
        return {
          ...event,
          session: { ...session, id },
        };
      })
      .filter((event) => Boolean(event)
        && !(agentId === "codex" && isInternalCodexSession(event.session)));
    sendJson(req, res, 200, {
      ok: true,
      agentId,
      streamId: typeof result.streamId === "string" ? result.streamId : "",
      cursor: Number.isFinite(Number(result.cursor)) ? Number(result.cursor) : 0,
      reset: result.reset === true,
      events,
    });
  }

  async _handleInject(req, res, _url) {
    let body;
    try {
      body = await readJsonBody(req);
    } catch (error) {
      sendJson(req, res, error?.statusCode || 400, { ok: false, error: error?.message || "bad request", code: error?.code || "BAD_REQUEST" });
      return;
    }

    if (res.destroyed) return;
    const agentId = typeof body.agentId === "string" ? body.agentId.trim() : "";
    const text = typeof body.text === "string" ? body.text : "";
    const sessionIdRaw = typeof body.sessionId === "string" && body.sessionId.trim() !== "" ? body.sessionId.trim() : "auto";
    const metadata = body.metadata && typeof body.metadata === "object" ? body.metadata : {};

    if (!agentId) {
      sendJson(req, res, 400, { ok: false, error: "agentId is required" });
      return;
    }
    if (!text || !text.trim()) {
      sendJson(req, res, 400, { ok: false, error: "text must be a non-empty string" });
      return;
    }

    const adapter = this.registry.get(agentId);
    if (!adapter) {
      sendJson(req, res, 404, { ok: false, error: `unknown agentId: ${agentId}` });
      return;
    }

    const probe = await this.registry.statusOne(agentId, { fresh: true });
    if (res.destroyed) return;
    if (!probe.ready) {
      sendJson(req, res, 503, { ok: false, error: probe.reason || "agent unavailable", code: "AGENT_UNAVAILABLE" });
      return;
    }

    const runId = crypto.randomUUID();
    const ac = new AbortController();
    let resolvedSessionId = sessionIdRaw;
    let opened = false;
    // The cwd that *belongs to* the resolved session, when the adapter can
    // tell us. For Claude Code this is critical: claude indexes session
    // jsonl per-cwd at `~/.claude/projects/<encoded-cwd>/<sid>.jsonl`, so
    // running `claude --resume <sid>` from the wrong cwd makes the CLI
    // exit instantly with `No conversation found with session ID: <sid>`
    // — which used to surface as a SSE that opened, fired `ready`, and
    // then `done` ~250 ms later with no token frames at all (because
    // stream-json mapped the error result frame to `done`). Honor the
    // session's own cwd whenever the request didn't pin one explicitly.
    let resolvedSessionCwd =
      typeof metadata.cwd === "string" && metadata.cwd ? metadata.cwd : "";

    if (adapter.supportsDirectInject === false) {
      resolvedSessionId = sessionIdRaw === "auto" || sessionIdRaw === "new" ? "" : sessionIdRaw;
    } else if (sessionIdRaw === "auto" || sessionIdRaw === "new") {
      // sessionId="new" is the BusLLM voice-session sentinel: skip
      // resolveActive entirely (the user just toggled voice on, or
      // barge-in caused us to invalidate the previous sid) and mint
      // a brand-new agent session. sessionId="auto" keeps the legacy
      // resolve-or-open behaviour for any non-voice caller (REPL,
      // direct curl, future agent UI).
      try {
        let active = null;
        if (sessionIdRaw === "auto") {
          active = await adapter.resolveActive();
          if (res.destroyed) return;
        }
        if (active && active.id) {
          resolvedSessionId = active.id;
          if (!resolvedSessionCwd && typeof active.cwd === "string" && active.cwd) {
            resolvedSessionCwd = active.cwd;
          }
        } else {
          const fresh = await adapter.openNew({
            cwd: resolvedSessionCwd || undefined,
          });
          resolvedSessionId = fresh.id || "";
          if (!resolvedSessionCwd && typeof fresh.cwd === "string" && fresh.cwd) {
            resolvedSessionCwd = fresh.cwd;
          }
          opened = true;
        }
      } catch (error) {
        sendJson(req, res, 500, {
          ok: false,
          error: `failed to resolve session: ${error?.message || error}`,
          code: "SESSION_RESOLVE_FAILED",
        });
        return;
      }
    } else if (!resolvedSessionCwd && agentId === "cursor-agent" && this.sessionStatusProvider) {
      // Cursor transcript directories encode workspace names lossily. The hook
      // reports the real workspace for the exact conversation being resumed.
      const statuses = await this.sessionStatusProvider(agentId);
      const current = Array.isArray(statuses) && statuses.find((row) =>
        row?.id === resolvedSessionId || row?.id === `${agentId}:${resolvedSessionId}`);
      if (typeof current?.cwd === "string") resolvedSessionCwd = current.cwd;
    } else if (!resolvedSessionCwd) {
      // Caller pinned a specific session id but didn't tell us its cwd —
      // walk listSessions to look it up.
      try {
        const all = await adapter.listSessions({ limit: 200 });
        const match = Array.isArray(all)
          ? all.find((s) => s && s.id === resolvedSessionId)
          : null;
        if (match && typeof match.cwd === "string" && match.cwd) {
          resolvedSessionCwd = match.cwd;
        }
      } catch {
        /* not fatal — adapter falls back to its default cwd */
      }
    }

    // A client can disconnect during an asynchronous readiness/session lookup,
    // before a stream close listener exists. Never start a late injection.
    if (res.destroyed) return;
    openSseStream(res, corsHeaders(req));
    writeSseEvent(res, "ready", { runId, agentId, sessionId: resolvedSessionId, opened });
    if (res.destroyed) return;
    const stopHeartbeat = startSseHeartbeat(res);
    this._activeRuns.set(runId, {
      abort: () => ac.abort(),
      agentId,
      sessionId: resolvedSessionId,
      startedAt: Date.now(),
    });

    const cleanup = () => {
      stopHeartbeat();
      this._activeRuns.delete(runId);
    };

    res.once("close", () => {
      ac.abort();
      cleanup();
    });

    let terminalSent = false;
    try {
      const stream = adapter.inject({
        sessionId: resolvedSessionId || "auto",
        text: text.trim(),
        metadata,
        signal: ac.signal,
        cwd: resolvedSessionCwd || undefined,
      });

      for await (const evt of stream) {
        if (res.destroyed) break;
        if (!evt || typeof evt !== "object" || typeof evt.kind !== "string") continue;
        if (terminalSent) continue;
        switch (evt.kind) {
          case "token":
            writeSseEvent(res, "token", { text: typeof evt.text === "string" ? evt.text : "" });
            break;
          case "tool":
            writeSseEvent(res, "tool", {
              name: typeof evt.name === "string" ? evt.name : "unknown",
              phase: evt.phase === "end" ? "end" : "start",
              input: evt.input,
              ok: evt.ok,
            });
            break;
          case "done":
            writeSseEvent(res, "done", {
              sessionId: typeof evt.sessionId === "string" && evt.sessionId ? evt.sessionId : resolvedSessionId,
              tokens: Number.isFinite(evt.tokens) ? evt.tokens : undefined,
              stopReason: typeof evt.stopReason === "string" ? evt.stopReason : undefined,
            });
            terminalSent = true;
            break;
          case "error":
            writeSseEvent(res, "error", {
              code: typeof evt.code === "string" ? evt.code : "ADAPTER_ERROR",
              message: typeof evt.message === "string" ? evt.message : "adapter error",
            });
            terminalSent = true;
            break;
          default:
            this.log("warn", "unknown adapter event kind", { kind: evt.kind, agentId });
        }
      }

      if (!terminalSent) {
        writeSseEvent(res, "done", { sessionId: resolvedSessionId, stopReason: "stream_ended" });
      }
    } catch (error) {
      const message = error?.message || String(error);
      this.log("error", "inject stream failed", { agentId, runId, error: message });
      if (!terminalSent) {
        writeSseEvent(res, "error", {
          code: ac.signal.aborted ? "CANCELLED" : "STREAM_INTERRUPTED",
          message,
        });
      }
    } finally {
      cleanup();
      endSseStream(res);
    }
  }

  async _handleCancel(req, res, _url) {
    let body;
    try {
      body = await readJsonBody(req);
    } catch (error) {
      sendJson(req, res, error?.statusCode || 400, { ok: false, error: error?.message || "bad request" });
      return;
    }
    if (res.destroyed) return;
    const runId = typeof body.runId === "string" ? body.runId.trim() : "";
    if (!runId) {
      sendJson(req, res, 400, { ok: false, error: "runId is required" });
      return;
    }
    const run = this._activeRuns.get(runId);
    if (!run) {
      sendJson(req, res, 404, { ok: false, error: `no active run ${runId}` });
      return;
    }
    try { run.abort(); } catch { /* ignore */ }
    this._activeRuns.delete(runId);
    sendJson(req, res, 200, { ok: true, runId, agentId: run.agentId });
  }
}

module.exports = {
  AgentSessionBus,
};
