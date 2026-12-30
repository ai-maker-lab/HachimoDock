#!/usr/bin/env node
"use strict";

/*
 * [Input] Local agent state monitors, cumulative/per-turn token metadata, bridge profile env, and local Agent injection requests.
 * [Output] Parent-bound Bridge lifecycle with session-stable and current-day Agent token usage, hook/plugin-enriched Claude and MiMoCode session cards, atomically committed USB-forwarder state files, and agent-session injections with fresh-session recovery for stale Codex metadata.
 * [Pos] Headless status bridge for the Tauri Pet Manager runtime, including immediate WorkBuddy progress bubbles.
 * [Sync] If state-file, follow-source, or voice-injection recovery semantics change, update `pc/.folder.md`.
 */

const crypto = require("crypto");
const { createCapability, readManagedBootstrap } = require("../../agent-session-bus/src/local-capability");
const fs = require("fs");
const http = require("http");
const os = require("os");
const path = require("path");
const { Worker } = require("worker_threads");
const process = require("process");

const {
  CLAWD_SERVER_HEADER,
  CLAWD_SERVER_ID,
  DEFAULT_SERVER_PORT,
  clearRuntimeConfig,
  getPortCandidates,
  readRuntimePort,
  writeRuntimeConfig,
} = require("../../../hooks/server-config");
const { isDshFollowEnabled } = require("../../../agents/dsh-follow-config");
const { SessionMetricsTracker } = require("./status-metrics");
const { validMembership, createMonitorSet } = require("./follow-membership");

const APP_NAME = "clawd-status-bridge";
const APP_VERSION = "0.1.0";
const PROTOCOL_VERSION_FALLBACK = 3;
const SPEECH_EXPIRES_MS = 30000;
const ED25519_SPKI_PREFIX = Buffer.from("302a300506032b6570032100", "hex");
const STATUS_VALUES = new Set(["idle", "working", "speaking", "done", "reply_complete", "error", "waiting_user", "sleeping"]);
const LEGACY_WORKING_STATUS_VALUES = new Set(["thinking", "tool_running"]);
const KNOWN_AGENT_SOURCES = ["codex", "claude-code", "openclaw", "mimocode", "minimax", "orca", "workbuddy", "devin", "deepseek-harness"];

function getEnv(name, fallback = "") {
  const value = process.env[name];
  return typeof value === "string" && value.trim().length > 0 ? value.trim() : fallback;
}

function getEnvInt(name, fallback) {
  const raw = process.env[name];
  if (typeof raw !== "string" || raw.trim().length === 0) {
    return fallback;
  }
  const value = Number.parseInt(raw, 10);
  return Number.isFinite(value) ? value : fallback;
}

function getEnvBool(name, fallback) {
  const raw = process.env[name];
  if (typeof raw !== "string" || raw.trim().length === 0) {
    return fallback;
  }
  const normalized = raw.trim().toLowerCase();
  if (["1", "true", "yes", "on"].includes(normalized)) return true;
  if (["0", "false", "no", "off"].includes(normalized)) return false;
  return fallback;
}

function parseCsvEnv(name, fallback = []) {
  const raw = process.env[name];
  if (typeof raw !== "string" || raw.trim().length === 0) {
    return fallback;
  }
  return raw.split(",").map((v) => v.trim()).filter(Boolean);
}

function nowIso() {
  return new Date().toISOString();
}

function log(level, message, details) {
  const payload = {
    ts: nowIso(),
    level,
    message,
    ...(details && typeof details === "object" ? details : {}),
  };
  const line = JSON.stringify(payload);
  if (level === "error") console.error(line);
  else console.log(line);
}

function normalizeTopicPart(value, fallback) {
  const normalized = (value || "")
    .toString()
    .trim()
    .replaceAll(/[^a-zA-Z0-9._-]/g, "-")
    .replaceAll(/-+/g, "-")
    .replace(/^-+|-+$/g, "");
  return normalized.length > 0 ? normalized : fallback;
}

function normalizeStatus(value) {
  if (typeof value !== "string") return "";
  const normalized = value.trim().toLowerCase();
  if (LEGACY_WORKING_STATUS_VALUES.has(normalized)) return "working";
  return STATUS_VALUES.has(normalized) ? normalized : "";
}

function mapCodexStateToStatus(state, event, completedWork) {
  if (state === "attention" && completedWork !== true) return "reply_complete";
  return mapClawdStateToStatus(state, event) || "idle";
}

function normalizeAgentId(value) {
  if (typeof value !== "string" || !value.trim()) return "claude-code";
  const normalized = normalizeTopicPart(value.trim().toLowerCase(), "claude-code");
  if (normalized === "cursor" || normalized === "cursor-agent") return "cursor-agent";
  if (normalized === "qoder" || normalized === "qoder-cn" || normalized === "qodercli" || normalized === "qoderclicn") {
    return "qoder";
  }
  return normalized;
}

function mapClawdStateToStatus(state, event) {
  const safe = typeof state === "string" ? state.trim().toLowerCase() : "";
  const hookEvent = typeof event === "string" ? event.trim() : "";

  if (hookEvent === "AssistantMessage" || hookEvent === "AssistantOutput") return "speaking";
  if (hookEvent === "PermissionRequest" || hookEvent === "Elicitation") return "waiting_user";
  if (safe === "codex-permission") return "waiting_user";
  if (safe === "notification") return "waiting_user";
  if (safe === "error") return "error";
  if (safe === "speaking") return "speaking";
  if (safe === "attention") return "done";

  if (
    [
      "working",
      "tool_running",
      "thinking",
      "juggling",
      "sweeping",
      "carrying",
      "waking",
      "mini-enter",
      "mini-crabwalk",
    ].includes(safe)
  ) return "working";

  if (
    [
      "idle",
      "sleeping",
      "yawning",
      "dozing",
      "collapsing",
      "mini-idle",
      "mini-sleep",
      "mini-enter-sleep",
      "mini-peek",
    ].includes(safe)
  ) {
    return "idle";
  }

  if (safe === "mini-alert") return "waiting_user";
  if (safe === "mini-happy") return "done";

  return "";
}

function toLowerAscii(input) {
  return input.replace(/[A-Z]/g, (char) => String.fromCharCode(char.charCodeAt(0) + 32));
}

function normalizeDeviceMetadataForAuth(value) {
  if (typeof value !== "string") return "";
  const trimmed = value.trim();
  if (!trimmed) return "";
  return toLowerAscii(trimmed);
}

function base64UrlEncode(buffer) {
  return buffer.toString("base64").replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/g, "");
}

function derivePublicKeyRaw(publicKeyPem) {
  const key = crypto.createPublicKey(publicKeyPem);
  const spki = key.export({ type: "spki", format: "der" });
  if (
    spki.length === ED25519_SPKI_PREFIX.length + 32
    && spki.subarray(0, ED25519_SPKI_PREFIX.length).equals(ED25519_SPKI_PREFIX)
  ) {
    return spki.subarray(ED25519_SPKI_PREFIX.length);
  }
  return spki;
}

function fingerprintPublicKey(publicKeyPem) {
  return crypto.createHash("sha256").update(derivePublicKeyRaw(publicKeyPem)).digest("hex");
}

function publicKeyRawBase64UrlFromPem(publicKeyPem) {
  return base64UrlEncode(derivePublicKeyRaw(publicKeyPem));
}

function signDevicePayload(privateKeyPem, payload) {
  const key = crypto.createPrivateKey(privateKeyPem);
  const signature = crypto.sign(null, Buffer.from(payload, "utf8"), key);
  return base64UrlEncode(signature);
}

function buildDeviceAuthPayloadV3(params) {
  const scopes = Array.isArray(params.scopes) ? params.scopes.join(",") : "";
  const token = params.token ?? "";
  const platform = normalizeDeviceMetadataForAuth(params.platform);
  const deviceFamily = normalizeDeviceMetadataForAuth(params.deviceFamily);
  return [
    "v3",
    params.deviceId,
    params.clientId,
    params.clientMode,
    params.role,
    scopes,
    String(params.signedAtMs),
    token,
    params.nonce,
    platform,
    deviceFamily,
  ].join("|");
}

function ensureParentDir(filePath) {
  fs.mkdirSync(path.dirname(filePath), { recursive: true });
}

function fsyncDirectoryBestEffort(directory) {
  let descriptor;
  try {
    descriptor = fs.openSync(directory, fs.constants.O_RDONLY);
    fs.fsyncSync(descriptor);
  } catch {
  } finally {
    if (descriptor !== undefined) {
      try { fs.closeSync(descriptor); } catch {}
    }
  }
}

function isEphemeralTempPath(targetPath) {
  if (typeof targetPath !== "string" || !targetPath) return false;
  const resolved = path.resolve(targetPath);
  const tmpRoot = path.resolve(os.tmpdir());
  return resolved === tmpRoot || resolved.startsWith(`${tmpRoot}${path.sep}`);
}

function writeSnapshotAtomicSync(filePath, content, options = {}) {
  ensureParentDir(filePath);
  const durable = options.durable !== false;
  const tempPath = path.join(
    path.dirname(filePath),
    `.${path.basename(filePath)}.${process.pid}.${crypto.randomBytes(6).toString("hex")}.tmp`,
  );
  let descriptor;
  try {
    descriptor = fs.openSync(tempPath, "wx", 0o600);
    fs.writeFileSync(descriptor, content, { encoding: "utf8" });
    if (durable) fs.fsyncSync(descriptor);
    fs.closeSync(descriptor);
    descriptor = undefined;
    fs.renameSync(tempPath, filePath);
    if (durable) fsyncDirectoryBestEffort(path.dirname(filePath));
  } catch (error) {
    if (descriptor !== undefined) {
      try { fs.closeSync(descriptor); } catch {}
    }
    try { fs.unlinkSync(tempPath); } catch {}
    throw error;
  }
}

function loadOrCreateDeviceIdentity(identityPath) {
  try {
    if (fs.existsSync(identityPath)) {
      const raw = fs.readFileSync(identityPath, "utf8");
      const parsed = JSON.parse(raw);
      if (
        parsed
        && parsed.version === 1
        && typeof parsed.deviceId === "string"
        && typeof parsed.publicKeyPem === "string"
        && typeof parsed.privateKeyPem === "string"
      ) {
        const derivedId = fingerprintPublicKey(parsed.publicKeyPem);
        if (derivedId !== parsed.deviceId) {
          const next = { ...parsed, deviceId: derivedId };
          fs.writeFileSync(identityPath, `${JSON.stringify(next, null, 2)}\n`, { mode: 0o600 });
          try { fs.chmodSync(identityPath, 0o600); } catch {}
        }
        return {
          deviceId: derivedId,
          publicKeyPem: parsed.publicKeyPem,
          privateKeyPem: parsed.privateKeyPem,
        };
      }
    }
  } catch {}

  const keypair = crypto.generateKeyPairSync("ed25519");
  const publicKeyPem = keypair.publicKey.export({ type: "spki", format: "pem" }).toString();
  const privateKeyPem = keypair.privateKey.export({ type: "pkcs8", format: "pem" }).toString();
  const deviceId = fingerprintPublicKey(publicKeyPem);
  const stored = {
    version: 1,
    deviceId,
    publicKeyPem,
    privateKeyPem,
    createdAtMs: Date.now(),
  };
  ensureParentDir(identityPath);
  fs.writeFileSync(identityPath, `${JSON.stringify(stored, null, 2)}\n`, { mode: 0o600 });
  try { fs.chmodSync(identityPath, 0o600); } catch {}
  return { deviceId, publicKeyPem, privateKeyPem };
}

function pickToolName(data) {
  if (!data || typeof data !== "object") return null;
  const candidates = [
    data.tool,
    data.toolName,
    data.name,
    data.command,
    data.call && typeof data.call === "object" ? data.call.name : null,
  ];
  for (const value of candidates) {
    if (typeof value === "string" && value.trim().length > 0) {
      return value.trim();
    }
  }
  return null;
}

function readFiniteNumber(...values) {
  for (const value of values) {
    if (typeof value !== "number") continue;
    if (Number.isFinite(value)) return value;
  }
  return undefined;
}

function normalizeTokenUsage(raw) {
  if (!raw || typeof raw !== "object") return null;

  const out = {
    inputTokens: readFiniteNumber(raw.inputTokens, raw.input_tokens, raw.promptTokens, raw.prompt_tokens),
    outputTokens: readFiniteNumber(
      raw.outputTokens,
      raw.output_tokens,
      raw.completionTokens,
      raw.completion_tokens
    ),
    cachedInputTokens: readFiniteNumber(
      raw.cachedInputTokens,
      raw.cached_input_tokens,
      raw.cacheReadInputTokens,
      raw.cache_read_input_tokens
    ),
    cacheCreationInputTokens: readFiniteNumber(
      raw.cacheCreationInputTokens,
      raw.cache_creation_input_tokens
    ),
    reasoningOutputTokens: readFiniteNumber(
      raw.reasoningOutputTokens,
      raw.reasoning_output_tokens,
      raw.reasoningTokens,
      raw.reasoning_tokens
    ),
    totalTokens: readFiniteNumber(raw.totalTokens, raw.total_tokens),
    lastInputTokens: readFiniteNumber(raw.lastInputTokens, raw.last_input_tokens),
    lastOutputTokens: readFiniteNumber(raw.lastOutputTokens, raw.last_output_tokens),
    lastCachedInputTokens: readFiniteNumber(raw.lastCachedInputTokens, raw.last_cached_input_tokens),
    lastTotalTokens: readFiniteNumber(raw.lastTotalTokens, raw.last_total_tokens),
    currentContextTokens: readFiniteNumber(raw.currentContextTokens, raw.current_context_tokens),
    contextUsedTokens: readFiniteNumber(raw.contextUsedTokens, raw.context_used_tokens),
    modelContextWindow: readFiniteNumber(raw.modelContextWindow, raw.model_context_window),
    contextTokens: readFiniteNumber(raw.contextTokens, raw.context_tokens),
    estimatedCostUsd: readFiniteNumber(raw.estimatedCostUsd, raw.estimated_cost_usd, raw.costUsd, raw.cost_usd),
  };

  if (out.totalTokens == null) {
    const derived = (out.inputTokens || 0)
      + (out.cachedInputTokens || 0)
      + (out.cacheCreationInputTokens || 0)
      + (out.outputTokens || 0);
    if (derived > 0) out.totalTokens = derived;
  }

  const hasAny = Object.values(out).some((value) => Number.isFinite(value));
  return hasAny ? out : null;
}

function extractTokenUsageFromPayload(payload) {
  if (!payload || typeof payload !== "object") return null;
  const objects = [
    payload,
    payload.tokenUsage,
    payload.token_usage,
    payload.usage,
    payload.metrics,
    payload.session,
    payload.snapshot,
    payload.data,
    payload.message,
    payload.message?.usage,
    payload.data && typeof payload.data === "object" ? payload.data.usage : null,
    payload.session && typeof payload.session === "object" ? payload.session.usage : null,
  ];

  for (const candidate of objects) {
    const usage = normalizeTokenUsage(candidate);
    if (usage) return usage;
  }
  return null;
}

function mapAgentEvent(payload) {
  if (!payload || typeof payload !== "object") return null;
  const stream = typeof payload.stream === "string" ? payload.stream : "";
  const data = payload.data && typeof payload.data === "object" ? payload.data : {};
  const phase = typeof data.phase === "string" ? data.phase : "";
  const runId = typeof payload.runId === "string" ? payload.runId : null;
  const sessionKey = typeof payload.sessionKey === "string" ? payload.sessionKey : null;
  const tokenUsage = extractTokenUsageFromPayload(payload);

  if (stream === "assistant") {
    return { state: "speaking", runId, sessionKey, reason: "agent.assistant", tokenUsage };
  }

  if (stream === "tool") {
    const toolName = pickToolName(data);
    if (phase === "error") {
      return {
        state: "error",
        runId,
        sessionKey,
        reason: "agent.tool.error",
        detail: toolName ? { tool: toolName } : undefined,
        tokenUsage,
      };
    }
    if (phase === "end") {
      return {
        state: "working",
        runId,
        sessionKey,
        reason: "agent.tool.end",
        detail: toolName ? { tool: toolName } : undefined,
        tokenUsage,
      };
    }
    return {
      state: "working",
      runId,
      sessionKey,
      reason: "agent.tool",
      detail: toolName ? { tool: toolName } : undefined,
      tokenUsage,
    };
  }

  if (stream === "lifecycle") {
    if (phase === "start") {
      return { state: "working", runId, sessionKey, reason: "agent.lifecycle.start", tokenUsage };
    }
    if (phase === "end") {
      return { state: "done", runId, sessionKey, reason: "agent.lifecycle.end", tokenUsage };
    }
    if (phase === "error") {
      return { state: "error", runId, sessionKey, reason: "agent.lifecycle.error", tokenUsage };
    }
  }

  if (stream === "error") {
    return { state: "error", runId, sessionKey, reason: "agent.error", tokenUsage };
  }

  return null;
}

function mapSessionToolEvent(payload) {
  if (!payload || typeof payload !== "object") return null;
  const data = payload.data && typeof payload.data === "object" ? payload.data : {};
  const phase = typeof data.phase === "string" ? data.phase : "";
  const runId = typeof payload.runId === "string" ? payload.runId : null;
  const sessionKey = typeof payload.sessionKey === "string" ? payload.sessionKey : null;
  const toolName = pickToolName(data);
  const tokenUsage = extractTokenUsageFromPayload(payload);

  if (phase === "error") {
    return {
      state: "error",
      runId,
      sessionKey,
      reason: "session.tool.error",
      detail: toolName ? { tool: toolName } : undefined,
      tokenUsage,
    };
  }
  if (phase === "end") {
    return {
      state: "working",
      runId,
      sessionKey,
      reason: "session.tool.end",
      detail: toolName ? { tool: toolName } : undefined,
      tokenUsage,
    };
  }
  return {
    state: "working",
    runId,
    sessionKey,
    reason: "session.tool",
    detail: toolName ? { tool: toolName } : undefined,
    tokenUsage,
  };
}

function mapChatEvent(payload) {
  if (!payload || typeof payload !== "object") return null;
  const state = typeof payload.state === "string" ? payload.state : "";
  const runId = typeof payload.runId === "string" ? payload.runId : null;
  const sessionKey = typeof payload.sessionKey === "string" ? payload.sessionKey : null;
  const tokenUsage = extractTokenUsageFromPayload(payload);

  if (state === "delta") {
    return { state: "speaking", runId, sessionKey, reason: "chat.delta", tokenUsage };
  }
  if (state === "final") {
    return { state: "done", runId, sessionKey, reason: "chat.final", tokenUsage };
  }
  if (state === "aborted") {
    return { state: "waiting_user", runId, sessionKey, reason: "chat.aborted", tokenUsage };
  }
  if (state === "error") {
    return { state: "error", runId, sessionKey, reason: "chat.error", tokenUsage };
  }
  return null;
}

function mapSessionsChangedEvent(payload) {
  if (!payload || typeof payload !== "object") return null;
  const phase = typeof payload.phase === "string" ? payload.phase : "";
  const runId = typeof payload.runId === "string" ? payload.runId : null;
  const sessionKey = typeof payload.sessionKey === "string" ? payload.sessionKey : null;
  const tokenUsage = extractTokenUsageFromPayload(payload);

  if (phase === "start" || phase === "send" || phase === "steer") {
    return { state: "working", runId, sessionKey, reason: `sessions.changed.${phase}`, tokenUsage };
  }
  if (phase === "end") {
    return { state: "done", runId, sessionKey, reason: "sessions.changed.end", tokenUsage };
  }
  if (phase === "error") {
    return { state: "error", runId, sessionKey, reason: "sessions.changed.error", tokenUsage };
  }
  return null;
}

function mapGatewayEvent(event, payload) {
  if (event === "agent") return mapAgentEvent(payload);
  if (event === "session.tool") return mapSessionToolEvent(payload);
  if (event === "chat") return mapChatEvent(payload);
  if (event === "sessions.changed") return mapSessionsChangedEvent(payload);
  return null;
}

function enrichPayloadMetrics(metricsTracker, payload, workbuddyContent) {
  if (!metricsTracker || !payload || typeof payload !== "object") return payload;
  const nowMs = Number.isFinite(payload.tsMs) ? payload.tsMs : Date.now();
  return metricsTracker.apply(payload, nowMs, workbuddyContent);
}

const {ComponentTokenUsage} = require("./component-token-usage");

class LocalStatePublisher {
  constructor(config) {
    this.config = config;
    this.latestStateBySource = new Map();
    this.enabledSources = new Set(
      (Array.isArray(config.enabledSources) ? config.enabledSources : [])
        .map((source) => normalizeAgentId(source))
        .filter(Boolean)
    );
    this.selectedSource = typeof config.selectedSource === "string" && config.selectedSource.trim()
      ? normalizeAgentId(config.selectedSource)
      : "";
    this.localStateDir = typeof config.localStateDir === "string" && config.localStateDir.trim()
      ? config.localStateDir.trim()
      : path.join(os.tmpdir(), "pet-manager-bridge-state");
    this._durableState = !isEphemeralTempPath(this.localStateDir);
    this.componentUsage = new ComponentTokenUsage(
      this.localStateDir,
      (targetPath, content) => writeSnapshotAtomicSync(targetPath, content, { durable: this._durableState }),
      { nativeSummary: process.env.PET_MANAGER_MANAGED_BRIDGE === "1"
          && process.env.PET_MANAGER_NATIVE_USAGE === "1" && path.isAbsolute(this.localStateDir) },
    );
  }

  start() {}

  getPreferredSource() {
    if (this.selectedSource) return this.selectedSource;
    for (const source of this.enabledSources.values()) {
      if (source) return source;
    }
    return "";
  }

  getSourceState(sourceId) {
    return this.latestStateBySource.get(normalizeAgentId(sourceId || "")) || "";
  }

  publishSource(payload, { sessionOnly = false, sourceOnly = false, usageEvent = payload } = {}) {
    try { this.componentUsage.observe(usageEvent); } catch { /* Status delivery remains independent of telemetry storage. */ }
    if (sessionOnly) {
      try {
        fs.mkdirSync(this.localStateDir, { recursive: true });
        const stem = this._writeLocalSessionPayload(normalizeAgentId(payload.source), payload, this.localStateDir);
        if (stem) this.config.onCommit?.("state", [stem]);
      } catch { /* Same best-effort atomic session publication as the source path. */ }
      return;
    }
    const source = normalizeAgentId(payload.source || "unknown");
    this.latestStateBySource.set(source, normalizeStatus(payload.state) || "");
    this._writeLocalState(source, payload, sourceOnly);
  }

  publishSpeech(sourceId, payload, { sourceOnly = false } = {}) {
    const source = normalizeAgentId(sourceId || payload?.source || "unknown");
    if (this.enabledSources.size ? !this.enabledSources.has(source)
      : this.selectedSource && source !== this.selectedSource) return;
    const speechPayload = {
      source,
      ...(payload && typeof payload === "object" ? payload : {}),
    };
    this._writeLocalSpeech(source, speechPayload, sourceOnly);
  }

  _writeLocalState(source, payload, sourceOnly) {
    try {
      fs.mkdirSync(this.localStateDir, { recursive: true });
      const filePath = path.join(this.localStateDir, `${source}.json`);
      writeSnapshotAtomicSync(filePath, JSON.stringify(payload) + "\n", { durable: this._durableState });
      const session = !sourceOnly && this._writeLocalSessionPayload(source, payload, this.localStateDir, this._durableState);
      this.config.onCommit?.("state", session ? [source, session] : [source]);
    } catch (e) {
      // Best-effort: the USB poller will use the next complete snapshot.
    }
  }

  _writeLocalSessionPayload(source, payload, directory, durable = !isEphemeralTempPath(directory)) {
    const sessionId = typeof payload?.sessionId === "string" ? payload.sessionId.trim() : "";
    if (!sessionId) return;
    const sessionKey = crypto.createHash("sha256").update(sessionId).digest("hex").slice(0, 24);
    const filePath = path.join(directory, `${source}--session-${sessionKey}.json`);
    writeSnapshotAtomicSync(filePath, JSON.stringify(payload) + "\n", { durable });
    return path.basename(filePath, ".json");
  }

  _writeLocalSpeech(source, payload, sourceOnly) {
    try {
      if (!this._localSpeechDir) {
        this._localSpeechDir = path.join(os.tmpdir(), "pet-manager-bridge-speech");
        fs.mkdirSync(this._localSpeechDir, { recursive: true });
      }
      const filePath = path.join(this._localSpeechDir, `${source}.json`);
      writeSnapshotAtomicSync(filePath, JSON.stringify(payload) + "\n", { durable: false });
      const session = !sourceOnly && this._writeLocalSessionPayload(source, payload, this._localSpeechDir, false);
      this.config.onCommit?.("speech", session ? [source, session] : [source]);
    } catch (e) {
      // Best-effort: the USB poller will use the next complete snapshot.
    }
  }

  publishActive() {}
  publishAvailability() {}
  stop() {}
}

class OpenClawStatusController {
  constructor(config) {
    this.config = config;
    this.publisher = config.publisher;
    this.includeRaw = config.includeRaw;
    this.metricsTracker = config.metricsTracker || null;

    this.state = "idle";
    this.reason = "startup";
    this.runId = null;
    this.sessionKey = null;
    this.detail = undefined;
    this.tokenUsage = undefined;
    this.raw = undefined;
    this.gatewayConnected = false;
    this.lastFingerprint = "";
    this.lastActivityAt = 0;
    this.displayUpdatedAtMs = 0;

    this.idleTimer = null;
    this.heartbeatTimer = null;
  }

  start() {
    this.startIdleWatch();
    this.startHeartbeat();
    this.publishCurrent(true, { reason: "startup" });
  }

  stop() {
    if (this.idleTimer) clearInterval(this.idleTimer);
    if (this.heartbeatTimer) clearInterval(this.heartbeatTimer);
    this.idleTimer = null;
    this.heartbeatTimer = null;
  }

  setGatewayConnected(connected) {
    if (this.gatewayConnected === connected) return;
    this.gatewayConnected = connected;
    this.publisher.publishAvailability("openclaw", connected);
    if (!connected) {
      this.transition({ state: "idle", reason: "gateway.disconnected" });
      return;
    }
    this.publishCurrent(true, { reason: "gateway.connected" });
  }

  consumeEvent(event, payload) {
    const mapped = mapGatewayEvent(event, payload);
    if (!mapped) return;
    this.transition({
      ...mapped,
      raw: this.includeRaw ? payload : undefined,
    });
  }

  transition(update) {
    const nextState = normalizeStatus(update.state) || this.state;
    this.lastActivityAt = Date.now();
    this.state = nextState;
    this.reason = typeof update.reason === "string" && update.reason ? update.reason : this.reason;
    if (this.runId !== (update.runId || null) || this.sessionKey !== (update.sessionKey || null)) {
      this.tokenUsage = undefined;
    }
    this.runId = typeof update.runId === "string" && update.runId ? update.runId : null;
    this.sessionKey = typeof update.sessionKey === "string" && update.sessionKey ? update.sessionKey : null;
    this.detail = update.detail && typeof update.detail === "object" ? update.detail : undefined;
    if (update.tokenUsage && typeof update.tokenUsage === "object") {
      this.tokenUsage = update.tokenUsage;
    }
    this.raw = update.raw;
    this.displayUpdatedAtMs = this.lastActivityAt;

    this.publishCurrent(false);
  }

  startIdleWatch() {
    if (this.idleTimer) clearInterval(this.idleTimer);
    const tickMs = Math.max(500, Math.floor(this.config.idleWatchTickMs));
    this.idleTimer = setInterval(() => {
      if (!this.lastActivityAt) return;
      if (this.state === "idle" || this.state === "done" || this.state === "error") return;
      const idleForMs = Date.now() - this.lastActivityAt;
      if (idleForMs < this.config.idleTimeoutMs) return;
      this.transition({ state: "idle", reason: "idle.timeout" });
    }, tickMs);
    this.idleTimer.unref?.();
  }

  startHeartbeat() {
    if (this.heartbeatTimer) clearInterval(this.heartbeatTimer);
    if (!Number.isFinite(this.config.heartbeatMs) || this.config.heartbeatMs <= 0) return;
    this.heartbeatTimer = setInterval(() => {
      if (this.state === "done" || this.state === "error") return;
      this.publishCurrent(true, { reason: "heartbeat", silent: true });
    }, this.config.heartbeatMs);
    this.heartbeatTimer.unref?.();
  }

  publishCurrent(force = false, opts = {}) {
    const fingerprintObj = {
      state: this.state,
      reason: this.reason,
      runId: this.runId,
      sessionKey: this.sessionKey,
      gatewayConnected: this.gatewayConnected,
      detail: this.detail,
      tokenUsage: this.tokenUsage,
    };
    const fingerprint = JSON.stringify(fingerprintObj);
    if (!force && fingerprint === this.lastFingerprint) return;
    this.lastFingerprint = fingerprint;

    const payload = {
      source: "openclaw",
      channel: "openclaw-gateway",
      bridge: APP_NAME,
      bridgeVersion: APP_VERSION,
      state: this.state,
      reason: this.reason,
      runId: this.runId,
      sessionKey: this.sessionKey,
      gatewayConnected: this.gatewayConnected,
      detail: this.detail,
      tokenUsage: this.tokenUsage,
      ts: nowIso(),
      tsMs: Date.now(),
      display: this.sessionKey && ["working", "speaking", "waiting_user", "done", "error"].includes(this.state)
        ? {
            title: "OpenClaw",
            content: { working: "正在处理", speaking: "正在回复", waiting_user: "等待确认", done: "已完成", error: "执行失败" }[this.state],
            status: this.state,
            event: this.reason,
            // Heartbeats must not extend a completed bubble's lifetime.
            updatedAtMs: this.displayUpdatedAtMs,
          }
        : undefined,
      ...(this.includeRaw && this.raw ? { raw: this.raw } : {}),
    };

    const enriched = enrichPayloadMetrics(this.metricsTracker, payload);
    this.publisher.publishSource(enriched);

    if (!opts.silent) {
      log("info", "openclaw status published", {
        state: enriched.state,
        reason: enriched.reason,
        runId: enriched.runId,
        sessionKey: enriched.sessionKey,
      });
    }
  }
}

class OpenClawGatewayBridge {
  constructor(config, WebSocket) {
    this.config = config;
    this.WebSocket = WebSocket;
    this.ws = null;
    this.closed = false;
    this.backoffMs = Math.max(500, config.reconnectMinMs);
    this.reconnectTimer = null;
    this.challengeTimer = null;
    this.pending = new Map();
    this.deviceIdentity = null;

    if (this.config.enableDeviceAuth) {
      try {
        this.deviceIdentity = loadOrCreateDeviceIdentity(this.config.deviceIdentityPath);
        log("info", "openclaw device identity ready", {
          deviceId: this.deviceIdentity.deviceId,
          identityPath: this.config.deviceIdentityPath,
        });
      } catch (error) {
        this.deviceIdentity = null;
        log("warn", "failed to initialize openclaw device identity", {
          error: String(error),
          identityPath: this.config.deviceIdentityPath,
        });
      }
    }
  }

  start() {
    this.closed = false;
    this.connect();
  }

  stop() {
    this.closed = true;
    if (this.reconnectTimer) clearTimeout(this.reconnectTimer);
    if (this.challengeTimer) clearTimeout(this.challengeTimer);
    this.reconnectTimer = null;
    this.challengeTimer = null;

    if (this.ws) {
      try { this.ws.close(); } catch {}
    }
    this.flushPending(new Error("bridge stopped"));
  }

  connect() {
    if (this.closed) return;

    const ws = new this.WebSocket(this.config.gatewayUrl, {
      maxPayload: 25 * 1024 * 1024,
    });
    this.ws = ws;

    ws.on("open", () => {
      if (this.ws !== ws) return;
      log("info", "openclaw socket opened", { url: this.config.gatewayUrl });
      this.config.onConnectionState(true);
      this.scheduleChallengeTimeout();
    });

    ws.on("message", (raw) => {
      if (this.ws !== ws) return;
      this.handleRawMessage(raw.toString());
    });

    ws.on("close", (code, reasonBuffer) => {
      if (this.ws === ws) this.ws = null;
      const reason = Buffer.isBuffer(reasonBuffer) ? reasonBuffer.toString("utf8") : String(reasonBuffer || "");
      log("warn", "openclaw socket closed", { code, reason });
      this.config.onConnectionState(false);
      this.flushPending(new Error(`gateway closed (${code}) ${reason}`));
      this.clearChallengeTimer();
      this.scheduleReconnect();
    });

    ws.on("error", (error) => {
      log("error", "openclaw socket error", { error: String(error) });
    });
  }

  scheduleChallengeTimeout() {
    this.clearChallengeTimer();
    this.challengeTimer = setTimeout(() => {
      this.challengeTimer = null;
      const hasPendingConnect = Array.from(this.pending.values()).some((entry) => entry.method === "connect");
      if (hasPendingConnect) return;
      log("error", "connect.challenge timeout", { timeoutMs: this.config.challengeTimeoutMs });
      if (this.ws) this.ws.close(1008, "connect challenge timeout");
    }, this.config.challengeTimeoutMs);
    this.challengeTimer.unref?.();
  }

  clearChallengeTimer() {
    if (!this.challengeTimer) return;
    clearTimeout(this.challengeTimer);
    this.challengeTimer = null;
  }

  async handleConnectChallenge(payload) {
    const nonce = payload && typeof payload.nonce === "string" ? payload.nonce.trim() : "";
    if (!nonce) {
      log("error", "connect.challenge missing nonce");
      if (this.ws) this.ws.close(1008, "connect.challenge missing nonce");
      return;
    }

    const auth = {};
    if (this.config.token) auth.token = this.config.token;
    if (this.config.password) auth.password = this.config.password;
    if (this.config.deviceToken) auth.deviceToken = this.config.deviceToken;

    let device;
    if (this.deviceIdentity) {
      const signedAtMs = Date.now();
      const signatureToken = this.config.token || this.config.deviceToken || "";
      const signedPayload = buildDeviceAuthPayloadV3({
        deviceId: this.deviceIdentity.deviceId,
        clientId: this.config.clientId,
        clientMode: this.config.clientMode,
        role: "operator",
        scopes: this.config.scopes,
        signedAtMs,
        token: signatureToken,
        nonce,
        platform: this.config.platform,
        deviceFamily: this.config.deviceFamily,
      });
      device = {
        id: this.deviceIdentity.deviceId,
        publicKey: publicKeyRawBase64UrlFromPem(this.deviceIdentity.publicKeyPem),
        signature: signDevicePayload(this.deviceIdentity.privateKeyPem, signedPayload),
        signedAt: signedAtMs,
        nonce,
      };
    }

    const params = {
      minProtocol: this.config.protocolVersion,
      maxProtocol: this.config.protocolVersion,
      client: {
        id: this.config.clientId,
        version: APP_VERSION,
        platform: this.config.platform,
        deviceFamily: this.config.deviceFamily,
        mode: this.config.clientMode,
        instanceId: this.config.instanceId,
      },
      role: "operator",
      scopes: this.config.scopes,
      caps: [],
      commands: [],
      permissions: {},
      auth: Object.keys(auth).length > 0 ? auth : undefined,
      device,
      userAgent: `${APP_NAME}/${APP_VERSION}`,
      locale: this.config.locale,
    };

    try {
      const payloadRes = await this.sendRequest("connect", params, this.config.connectTimeoutMs);
      if (!payloadRes || payloadRes.type !== "hello-ok") {
        throw new Error("gateway connect did not return hello-ok payload");
      }
      this.clearChallengeTimer();
      this.backoffMs = this.config.reconnectMinMs;
      log("info", "openclaw handshake complete", {
        protocol: payloadRes.protocol,
        scopes: this.config.scopes,
      });
      await this.subscribeEvents();
    } catch (error) {
      log("error", "openclaw connect failed", { error: String(error) });
      if (this.ws) this.ws.close(1008, "connect failed");
    }
  }

  async subscribeEvents() {
    if (!this.config.subscribeSessions) return;
    try {
      const result = await this.sendRequest("sessions.subscribe", undefined, this.config.requestTimeoutMs);
      log("info", "openclaw sessions.subscribe complete", { result });
    } catch (error) {
      log("warn", "openclaw sessions.subscribe failed", { error: String(error) });
    }
  }

  sendRequest(method, params, timeoutMs) {
    if (!this.ws || this.ws.readyState !== this.WebSocket.OPEN) {
      throw new Error(`socket not open for method ${method}`);
    }

    const id = crypto.randomUUID();
    const frame = {
      type: "req",
      id,
      method,
      ...(params !== undefined ? { params } : {}),
    };

    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`request timeout: ${method}`));
      }, timeoutMs);
      timer.unref?.();

      this.pending.set(id, { method, resolve, reject, timer });

      try {
        this.ws.send(JSON.stringify(frame));
      } catch (error) {
        clearTimeout(timer);
        this.pending.delete(id);
        reject(error instanceof Error ? error : new Error(String(error)));
      }
    });
  }

  handleRawMessage(raw) {
    let frame;
    try {
      frame = JSON.parse(raw);
    } catch (error) {
      log("warn", "discard invalid openclaw frame", { error: String(error) });
      return;
    }

    if (!frame || typeof frame !== "object") return;

    if (frame.type === "event") {
      const event = typeof frame.event === "string" ? frame.event : "";
      if (!event) return;
      if (event === "connect.challenge") {
        void this.handleConnectChallenge(frame.payload);
        return;
      }
      this.config.onEvent(event, frame.payload);
      return;
    }

    if (frame.type === "res") {
      const id = typeof frame.id === "string" ? frame.id : "";
      if (!id || !this.pending.has(id)) return;

      const pending = this.pending.get(id);
      this.pending.delete(id);
      if (pending.timer) clearTimeout(pending.timer);

      if (frame.ok) {
        pending.resolve(frame.payload);
        return;
      }

      const code = frame?.error?.code;
      const detailsCode = frame?.error?.details?.code;
      const message = frame?.error?.message || "gateway request failed";
      const error = new Error(`${pending.method} failed: ${message}`);
      error.code = code;
      error.detailsCode = detailsCode;

      if (detailsCode === "DEVICE_IDENTITY_REQUIRED" && (!this.config.enableDeviceAuth || !this.deviceIdentity)) {
        log("warn", "openclaw requires device identity", {
          hint: "set OPENCLAW_ENABLE_DEVICE_AUTH=true and ensure identity path is writable",
        });
      }
      if (detailsCode === "NOT_PAIRED" || code === "NOT_PAIRED") {
        log("warn", "openclaw reports device not paired", {
          hint: "approve pairing in OpenClaw before reconnecting",
        });
      }

      pending.reject(error);
    }
  }

  flushPending(error) {
    for (const [id, pending] of this.pending.entries()) {
      if (pending.timer) clearTimeout(pending.timer);
      pending.reject(error);
      this.pending.delete(id);
    }
  }

  scheduleReconnect() {
    if (this.closed) return;
    if (this.reconnectTimer) return;

    const jitterMs = Math.floor(Math.random() * 250);
    const delayMs = Math.min(this.backoffMs + jitterMs, this.config.reconnectMaxMs);
    log("info", "schedule openclaw reconnect", { delayMs });

    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null;
      this.connect();
    }, delayMs);
    this.reconnectTimer.unref?.();

    this.backoffMs = Math.min(this.backoffMs * 2, this.config.reconnectMaxMs);
  }
}

class HookHttpServer {
  constructor(config) {
    this.config = config;
    this.capability = config.capability || createCapability();
    this.server = null;
    this.port = null;
  }

  start(transport) {
    if (transport) {
      this.port = this.config.port;
      writeRuntimeConfig(this.port);
      return Promise.resolve(this.port);
    }
    return new Promise((resolve, reject) => {
      const preferredPort = Number.isInteger(this.config.port) ? this.config.port : readRuntimePort() || DEFAULT_SERVER_PORT;
      const candidates = this.config.strictPort
        ? [preferredPort]
        : getPortCandidates(preferredPort);

      this.server = http.createServer((req, res) => this.handleRequest(req, res));

      const tryListen = (index) => {
        if (index >= candidates.length) {
          reject(new Error(`unable to bind http server to any candidate port: ${candidates.join(",")}`));
          return;
        }

        const candidate = candidates[index];
        const onError = (error) => {
          this.server.removeListener("listening", onListening);
          if (error && error.code === "EADDRINUSE") {
            tryListen(index + 1);
            return;
          }
          reject(error);
        };

        const onListening = () => {
          this.server.removeListener("error", onError);
          this.port = candidate;
          writeRuntimeConfig(candidate);
          resolve(candidate);
        };

        this.server.once("error", onError);
        this.server.once("listening", onListening);
        this.server.listen(candidate, "127.0.0.1");
      };

      tryListen(0);
    });
  }

  stop() {
    if (this.port && readRuntimePort() === this.port) clearRuntimeConfig();
    if (!this.server) return;
    try { this.server.close(); } catch {}
    this.server = null;
  }

  sendJson(res, statusCode, body) {
    if (!res || res.writableEnded || res.destroyed) return;
    const payload = JSON.stringify(body);
    res.writeHead(statusCode, {
      "Content-Type": "application/json",
      [CLAWD_SERVER_HEADER]: CLAWD_SERVER_ID,
    });
    res.end(payload);
  }

  readRequestJson(req, maxBytes, callback) {
    const chunks = [];
    let bodySize = 0;
    let tooLarge = false;
    let settled = false;

    const finish = (error, data) => {
      if (settled) return;
      settled = true;
      callback(error, data);
    };

    req.once("error", (error) => {
      finish(error);
    });

    req.on("data", (chunk) => {
      if (settled || tooLarge) return;
      const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(String(chunk), "utf8");
      bodySize += buf.length;
      if (bodySize > maxBytes) {
        tooLarge = true;
        chunks.length = 0;
        return;
      }
      chunks.push(buf);
    });

    req.on("end", () => {
      if (settled) return;
      if (tooLarge) {
        finish(new Error("payload too large"));
        return;
      }

      if (chunks.length === 0) {
        finish(null, {});
        return;
      }

      const body = Buffer.concat(chunks, bodySize).toString("utf8");
      if (!body) {
        finish(null, {});
        return;
      }

      try {
        const data = JSON.parse(body);
        if (!data || typeof data !== "object") {
          finish(new Error("payload must be an object"));
          return;
        }
        finish(null, data);
      } catch (error) {
        finish(error);
      }
    });
  }

  handleRequest(req, res) {
    const { validateLocalRequest } = require("../../agent-session-bus/src/http-boundary");
    const boundaryError = validateLocalRequest(req);
    if (boundaryError) {
      this.sendJson(res, 403, { ok: false, error: boundaryError });
      return;
    }
    if (req.method === "GET" && req.url === "/state") {
      this.sendJson(res, 200, {
        ok: true,
        app: CLAWD_SERVER_ID,
        bridge: APP_NAME,
        version: APP_VERSION,
        port: this.port,
      });
      return;
    }

    const roles = req.url === "/state" || req.url === "/permission" ? ["hook"] : ["control"];
    if (!this.capability.authorize(req, roles)) {
      this.sendJson(res, 401, { ok: false, code: "CAPABILITY_REQUIRED" });
      return;
    }

    // Only a managed bridge has this callback. Keep control distinct from
    // hook credentials and never accept an executable, path or command here.
    if (req.method === "POST" && req.url === "/follow-membership" && this.config.onFollowMembership) {
      this.readRequestJson(req, 1024, (error, body) => {
        if (res.destroyed) return;
        if (error || !validMembership(body) || body.enabledAgents.some(id => normalizeAgentId(id) !== id)) {
          this.sendJson(res, 400, { ok: false, code: "INVALID_FOLLOW_MEMBERSHIP" });
          return;
        }
        try {
          const health = this.config.onFollowMembership(body);
          if (health) {
            this.sendJson(res, health.ready ? 200 : 202, { ok: health.ready, followHealth: health,
              enabledAgents: body.enabledAgents, selectedAgentId: body.selectedAgentId });
            return;
          }
        } catch {
          this.sendJson(res, 503, { ok: false, code: "FOLLOW_MONITOR_UNAVAILABLE" });
          return;
        }
        this.sendJson(res, 200, { ok: true, enabledAgents: body.enabledAgents, selectedAgentId: body.selectedAgentId });
      });
      return;
    }

    if (req.method === "POST" && req.url === "/state") {
      this.readRequestJson(req, 64 * 1024, (error, payload) => {
        if (res.destroyed) return;
        if (error) {
          this.sendJson(res, 400, { ok: false, error: String(error.message || error) });
          return;
        }

        this.config.onState(payload);
        this.sendJson(res, 200, { ok: true });
      });
      return;
    }

    if (req.method === "POST" && req.url === "/permission") {
      this.readRequestJson(req, 512 * 1024, (error, payload) => {
        if (res.destroyed) return;
        if (error) {
          this.sendJson(res, 400, { ok: false, error: String(error.message || error) });
          return;
        }

        const decision = this.config.onPermission(payload);
        const responseBody = permissionHookResponse(decision);
        this.sendJson(res, 200, responseBody);
      });
      return;
    }

    if (req.method === "POST" && req.url === "/mock-button-inject") {
      this.readRequestJson(req, 64 * 1024, (error, payload) => {
        if (res.destroyed) return;
        if (error) {
          this.sendJson(res, 400, { ok: false, error: String(error.message || error) });
          return;
        }
        if (typeof this.config.onMockButtonInject !== "function") {
          this.sendJson(res, 503, { ok: false, error: "mock button inject is unavailable" });
          return;
        }
        Promise.resolve(this.config.onMockButtonInject(payload))
          .then((result) => {
            this.sendJson(res, 200, {
              ok: true,
              action: "mock-button-inject",
              ...(result && typeof result === "object" ? result : {}),
            });
          })
          .catch((err) => {
            const statusCode = Number.isFinite(err?.statusCode) ? err.statusCode : 500;
            this.sendJson(res, statusCode, {
              ok: false,
              error: String(err?.message || err || "mock button inject failed"),
              code: typeof err?.code === "string" && err.code ? err.code : "MOCK_BUTTON_INJECT_FAILED",
            });
          });
      });
      return;
    }

    this.sendJson(res, 404, { ok: false, error: "not found" });
  }
}

function resolveMockButtonInjectRequest(payload, options = {}) {
  const safePayload = payload && typeof payload === "object" ? payload : {};
  const defaultText = typeof options.defaultText === "string" && options.defaultText.trim()
    ? options.defaultText.trim()
    : "这是设备按钮模拟输入，请继续当前会话并给出下一步。";
  const fallbackAgent = typeof options.defaultAgentId === "string" && options.defaultAgentId.trim()
    ? normalizeAgentId(options.defaultAgentId)
    : "codex";
  const defaultSessionId = typeof options.defaultSessionId === "string" && options.defaultSessionId.trim()
    ? options.defaultSessionId.trim()
    : "auto";

  const agentId = normalizeAgentId(
    typeof safePayload.agentId === "string" && safePayload.agentId.trim()
      ? safePayload.agentId.trim()
      : fallbackAgent
  );
  const sessionId = typeof safePayload.sessionId === "string" && safePayload.sessionId.trim()
    ? safePayload.sessionId.trim()
    : defaultSessionId;
  const text = typeof safePayload.text === "string" && safePayload.text.trim()
    ? safePayload.text.trim()
    : defaultText;
  const buttonEvent = typeof safePayload.buttonEvent === "string" && safePayload.buttonEvent.trim()
    ? safePayload.buttonEvent.trim()
    : "button.primary.short_press";
  const payloadMetadata = safePayload.metadata && typeof safePayload.metadata === "object" && !Array.isArray(safePayload.metadata)
    ? safePayload.metadata
    : {};

  const metadata = {
    ...payloadMetadata,
    source: typeof payloadMetadata.source === "string" && payloadMetadata.source.trim()
      ? payloadMetadata.source.trim()
      : "mock-button",
    inputType: "mock-text",
    trigger: "device-button",
    buttonEvent,
    ts: nowIso(),
  };

  return {
    agentId,
    sessionId,
    text,
    buttonEvent,
    metadata,
    injectBody: {
      agentId,
      sessionId,
      text,
      metadata,
    },
  };
}

function parseSseEventBlock(block) {
  const lines = String(block || "").split(/\r?\n/);
  let eventName = "";
  const dataLines = [];
  for (const line of lines) {
    if (!line || line.startsWith(":")) continue;
    if (line.startsWith("event:")) {
      eventName = line.slice(6).trim();
      continue;
    }
    if (line.startsWith("data:")) {
      dataLines.push(line.slice(5).trimStart());
    }
  }
  if (!eventName) return null;
  const rawData = dataLines.join("\n");
  let data = {};
  if (rawData) {
    try {
      data = JSON.parse(rawData);
    } catch {
      data = { raw: rawData };
    }
  }
  return { event: eventName, data };
}

function isSessionMetadataResumeError(error) {
  const text = [
    error?.message,
    error?.detail,
    error?.code,
  ].filter(Boolean).join("\n").toLowerCase();
  return text.includes("does not start with session metadata");
}

async function injectViaAgentBus(agentBus, injectBody, options = {}) {
  const body = injectBody && typeof injectBody === "object" ? injectBody : {};
  const requestedSessionId = typeof body.sessionId === "string" && body.sessionId.trim()
    ? body.sessionId.trim()
    : "auto";
  const canRetryFresh = options.retryFreshOnSessionMetadataError !== false
    && requestedSessionId === "auto";

  try {
    return await injectViaAgentBusOnce(agentBus, body, options);
  } catch (error) {
    if (!canRetryFresh || !isSessionMetadataResumeError(error)) {
      throw error;
    }
    const retryBody = {
      ...body,
      sessionId: "new",
      metadata: {
        ...(body.metadata && typeof body.metadata === "object" ? body.metadata : {}),
        recoveredFromSessionMetadataError: true,
      },
    };
    const retryResult = await injectViaAgentBusOnce(agentBus, retryBody, {
      ...options,
      retryFreshOnSessionMetadataError: false,
    });
    return {
      ...retryResult,
      recoveredSession: true,
      recoveredFromSessionId: requestedSessionId,
    };
  }
}

function injectViaAgentBusOnce(agentBus, injectBody, options = {}) {
  const timeoutMs = Number.isFinite(options.timeoutMs) && options.timeoutMs >= 2000
    ? Math.floor(options.timeoutMs)
    : 120000;
  const port = agentBus && typeof agentBus.port_ === "function"
    ? agentBus.port_()
    : null;
  if (!Number.isFinite(port) || port <= 0) {
    const error = new Error("agent-session-bus is not listening");
    error.code = "AGENT_BUS_UNAVAILABLE";
    error.statusCode = 503;
    throw error;
  }

  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (error, value) => {
      if (settled) return;
      settled = true;
      if (error) reject(error);
      else resolve(value);
    };

    const onResponse = (res) => {
      const statusCode = Number.isFinite(res.statusCode) ? res.statusCode : 0;
      if (statusCode < 200 || statusCode >= 300) {
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () => {
          const raw = Buffer.concat(chunks).toString("utf8");
          const error = new Error(`agent-session-bus inject failed (${statusCode})`);
          error.code = "AGENT_BUS_INJECT_HTTP_ERROR";
          error.statusCode = 502;
          error.detail = raw;
          finish(error);
        });
        return;
      }

      const summary = {
        ready: null,
        done: null,
        tokenPreview: "",
        tokenChars: 0,
      };
      let streamBuffer = "";

      const pushToken = (text) => {
        const chunk = typeof text === "string" ? text : "";
        summary.tokenChars += chunk.length;
        if (!chunk || summary.tokenPreview.length >= 512) return;
        const remaining = 512 - summary.tokenPreview.length;
        summary.tokenPreview += chunk.slice(0, remaining);
      };

      const consumeBlock = (block) => {
        const parsed = parseSseEventBlock(block);
        if (!parsed) return;
        const data = parsed.data && typeof parsed.data === "object" ? parsed.data : {};
        if (parsed.event === "ready") {
          summary.ready = data;
          return;
        }
        if (parsed.event === "token") {
          pushToken(data.text);
          return;
        }
        if (parsed.event === "error") {
          const error = new Error(
            typeof data.message === "string" && data.message
              ? data.message
              : "agent-session-bus returned error"
          );
          error.code = typeof data.code === "string" && data.code ? data.code : "AGENT_BUS_INJECT_ERROR";
          error.statusCode = 502;
          finish(error);
          return;
        }
        if (parsed.event === "done") {
          summary.done = data;
          finish(null, summary);
        }
      };

      res.on("data", (chunk) => {
        if (settled) return;
        streamBuffer += chunk.toString("utf8");
        let sep = streamBuffer.indexOf("\n\n");
        while (sep >= 0) {
          const block = streamBuffer.slice(0, sep);
          streamBuffer = streamBuffer.slice(sep + 2);
          consumeBlock(block);
          if (settled) return;
          sep = streamBuffer.indexOf("\n\n");
        }
      });

      res.on("end", () => {
        if (settled) return;
        if (summary.done) {
          finish(null, summary);
          return;
        }
        const error = new Error("agent-session-bus stream ended before done event");
        error.code = "AGENT_BUS_STREAM_ENDED";
        error.statusCode = 502;
        finish(error);
      });
    };
    const onError = (error) => {
      const wrapped = error || new Error("agent-session-bus request failed");
      if (!wrapped.code) wrapped.code = "AGENT_BUS_REQUEST_FAILED";
      if (!Number.isFinite(wrapped.statusCode)) wrapped.statusCode = 502;
      finish(wrapped);
    };
    if (agentBus.managed) {
      const { injectLocal } = require("../../agent-session-bus/src/managed-http");
      injectLocal(agentBus, injectBody, timeoutMs, onResponse, onError);
      return;
    }
    const req = http.request({
      host: "127.0.0.1",
      port,
      method: "POST",
      path: "/agent/inject",
      headers: {
        "Content-Type": "application/json; charset=utf-8",
        Accept: "text/event-stream",
        ...agentBus.authorizationHeaders("control"),
      },
    }, onResponse);
    req.on("timeout", () => {
      const error = new Error(`agent-session-bus inject timeout after ${timeoutMs}ms`);
      error.code = "AGENT_BUS_INJECT_TIMEOUT";
      error.statusCode = 504;
      req.destroy(error);
    });
    req.on("error", onError);
    req.setTimeout(timeoutMs);
    req.write(JSON.stringify(injectBody));
    req.end();
  });
}

function permissionHookResponse(decision) {
  return decision && ["allow", "deny"].includes(decision.behavior)
    ? { hookSpecificOutput: { hookEventName: "PermissionRequest", decision } }
    : {};
}

function resolvePermissionDecision(config, payload) {
  const behavior = config.permissionBehavior;
  if (behavior === "deny") {
    return {
      behavior: "deny",
      message: config.permissionDenyMessage,
    };
  }

  if (behavior === "allow") {
    return {
      behavior: "allow",
    };
  }

  // Observing state must not silently approve tool execution. An absent or
  // unknown policy leaves the existing Claude permission dialog in control.
  return null;
}

function compactHookText(value, maxLength) {
  if (typeof value !== "string") return "";
  const text = value.replace(/\s+/g, " ").trim();
  if (!text) return "";
  return text.length > maxLength ? `${text.slice(0, Math.max(0, maxLength - 3))}...` : text;
}

function firstHookLine(value, maxLength = 120) {
  const text = compactHookText(value, maxLength * 2);
  if (!text) return "";
  return compactHookText(text.split(/[。！？!?\n]/)[0] || text, maxLength);
}

function buildClaudeHookDisplay(payload, status, event) {
  const prompt = compactHookText(payload?.prompt, 1200);
  const finalMessage = compactHookText(payload?.last_assistant_message, 2400);
  const notification = compactHookText(payload?.message, 600);
  const explicitTitle = compactHookText(payload?.session_title, 160);
  const title = explicitTitle || firstHookLine(prompt, 120);
  let content = "";

  if (event === "UserPromptSubmit") content = "正在思考";
  else if (event === "PreToolUse") {
    const toolName = compactHookText(payload?.tool_name, 80);
    content = toolName ? `正在执行 ${toolName}` : "正在执行任务";
  } else if (event === "Stop") content = finalMessage || "已完成";
  else if (event === "StopFailure" || event === "PostToolUseFailure") content = notification || "执行失败";
  else if (event === "Notification" || event === "Elicitation" || event === "PermissionRequest") content = notification || "等待确认";
  else if (status === "working") content = "正在处理";
  else if (status === "speaking") content = finalMessage || "正在回复";
  else if (status === "waiting_user") content = "等待确认";
  else if (status === "done") content = finalMessage || "已完成";
  else if (status === "error") content = "执行失败";

  if (!title && !content) return undefined;
  return {
    title: compactHookText(title, 120),
    content: compactHookText(content, 240),
    status,
    event,
    updatedAtMs: Date.now(),
  };
}

function buildMiMoCodeHookDisplay(payload, status, event) {
  const title = compactHookText(payload?.display_title || payload?.session_title, 120) || "MiMoCode";
  let content = compactHookText(payload?.display_content, 320);
  if (!content && status === "working") content = "正在处理";
  else if (!content && status === "speaking") content = "正在回复";
  else if (!content && status === "waiting_user") content = "等待操作";
  else if (!content && status === "done") content = compactHookText(payload?.last_assistant_message, 320) || "已完成";
  else if (!content && status === "error") content = "执行失败";
  if (!title && !content) return undefined;
  return {
    title,
    content: compactHookText(content, 320),
    status,
    event,
    updatedAtMs: Date.now(),
  };
}

function publishClawdState(config, payload) {
  const clawdState = typeof payload.state === "string" ? payload.state : "";
  const event = typeof payload.event === "string" ? payload.event : "";
  const source = normalizeAgentId(payload.agent_id || "claude-code");
  // Running WorkBuddy sessions may still invoke the previous hook executable.
  const status = source === "workbuddy" && event === "PostToolUseFailure"
    ? "working" : normalizeStatus(clawdState) || mapClawdStateToStatus(clawdState, event) || "idle";
  const tokenUsage = extractTokenUsageFromPayload(payload);
  const display = source === "claude-code"
    ? buildClaudeHookDisplay(payload, status, event)
    : source === "cursor-agent"
      ? buildCursorHookDisplay(payload, status, event)
    : source === "hermes"
      ? hermesDisplay(status, event)
    : source === "minimax" || source === "orca"
      ? { title: compactHookText(payload.session_title, 120) || (source === "orca" ? "Orca" : "MiniMax Code"),
          status, event, content: compactHookText(payload.display_content, 320), updatedAtMs: Date.now() }
    : source === "trae" || source === "qoder" || source === "doubao-work" || source === "qianwen-work"
      ? { title: compactHookText(payload.session_title || payload.display_title, 120)
            || (source === "trae" ? "TRAE" : source === "qoder" ? "Qoder" : source === "doubao-work" ? "豆包工作" : "千问办公"),
          status, event,
          content: compactHookText(payload.display_content, 240) || ({working:"正在处理", speaking:"正在回复", waiting_user:"等待确认", done:"已完成", error:"出错了", idle:"等待任务", sleeping:"会话已结束"}[status] || ""),
          updatedAtMs: Date.now() }
    : source === "pi"
      ? { title: "Pi", status, event, content: PI_CAPTIONS[event] || "正在处理任务", updatedAtMs: Date.now() }
    : source === "mico"
      ? micoDisplay(payload, status, event)
    : source === "kiro"
      ? buildKiroHookDisplay(payload, status, event)
    : source === "opencode"
      ? { title: compactHookText(payload.session_title, 160) || "OpenCode", status, event,
          content: compactHookText(payload.display_content, 240) || ({working:"正在处理", speaking:"正在回复", waiting_user:"等待确认", done:"已完成", error:"出错了", idle:"等待任务", sleeping:"会话已结束"}[status] || ""),
          updatedAtMs: Date.now() }
    : source === "mimocode"
      ? buildMiMoCodeHookDisplay(payload, status, event)
      : source === "workbuddy"
        ? buildWorkBuddyHookDisplay(payload, status, event)
        : source === "devin"
          ? buildDevinCloudDisplay(payload, status, event)
          : undefined;
  const explicitSessionTitle = compactHookText(payload.session_title, 160);
  const sessionTitle = explicitSessionTitle
    || (display && display.title)
    || undefined;

  const out = {
    source,
    channel: config.channel || (source === "mimocode" ? "mimocode-plugin" : "clawd-hook"),
    bridge: APP_NAME,
    bridgeVersion: APP_VERSION,
    state: status,
    rawState: clawdState || undefined,
    reason: `clawd.${event || clawdState || "unknown"}`,
    taskCorrelation: source === "workbuddy" ? payload.task_correlation : undefined,
    event: event || undefined,
    sessionId: typeof payload.session_id === "string" ? payload.session_id : undefined,
    sessionTitle,
    sessionTitleExplicit: Boolean(explicitSessionTitle) && payload.session_title_explicit !== false,
    cwd: typeof payload.cwd === "string" ? payload.cwd : undefined,
    transcriptPath: typeof payload.transcript_path === "string" ? payload.transcript_path : undefined,
    display,
    session: typeof payload.session_id === "string" ? {
      id: payload.session_id,
      title: sessionTitle || "",
      cwd: typeof payload.cwd === "string" ? payload.cwd : "",
      transcriptPath: typeof payload.transcript_path === "string" ? payload.transcript_path : "",
    } : undefined,
    messages: source === "claude-code" || source === "mimocode" ? {
      lastUser: compactHookText(payload.prompt || payload.last_user_message, 1200),
      lastAgent: compactHookText(payload.last_assistant_message, 2400),
    } : undefined,
    detail: typeof payload.tool_name === "string" ? { toolName: payload.tool_name } : undefined,
    host: typeof payload.host === "string" ? payload.host : undefined,
    headless: payload.headless === true,
    sourcePid: Number.isFinite(payload.source_pid) ? payload.source_pid : undefined,
    agentPid: Number.isFinite(payload.agent_pid) ? payload.agent_pid : undefined,
    dailyTokenUsage: normalizeTokenUsage(payload.dailyTokenUsage || payload.daily_token_usage) || undefined,
    tokenUsage: tokenUsage || undefined,
    ts: nowIso(),
    tsMs: Date.now(),
    ...(config.includeRaw ? { raw: payload } : {}),
  };

  const workbuddyContent = source === "workbuddy"
    && Boolean(require("../../../hooks/workbuddy-display").displayText(payload.display_content));
  const enriched = enrichPayloadMetrics(config.metricsTracker, out, workbuddyContent);
  if (enriched.ignoredLifecycleEvent) return;
  // The display tracker can reuse old counters. Attribute only this hook's
  // actual usage, and use a stable turn identity for per-message counters.
  const messageUsage = normalizeTokenUsage(payload.message?.usage);
  const turnId = messageUsage && typeof payload.message?.id === "string" ? payload.message.id : null;
  // Forward live desktop-work bubble text alongside state snapshots so Rust's
  // USB forwarder delivers `speech/text` (updating the on-device bubble body)
  // in the same 150ms tick as `state/<source>` instead of waiting for a
  // background-throttled WebView session poll after the completion chime plays.
  if (
    typeof config.publisher?.publishSpeech === "function"
    && ["workbuddy", "qianwen-work", "qoder", "doubao-work", "trae", "minimax", "orca"].includes(source)
    // A late progress hook can retain a previous terminal state. Do not
    // replay its answer as a new WorkBuddy bubble or publish unscoped text.
    && (source !== "workbuddy" || (enriched.sessionId?.trim() && enriched.state === status))
    && enriched.display
    && (enriched.display.title || enriched.display.content)
    && enriched.state !== "idle"
    && enriched.state !== "sleeping"
  ) {
    config.publisher.publishSpeech(source, {
      displayTitle: enriched.display.title || "",
      displayContent: enriched.display.content || "",
      status: enriched.state,
      event: enriched.event || undefined,
      sessionId: enriched.sessionId,
      sessionTitle: source === "workbuddy" ? enriched.display.title : enriched.sessionTitle,
      ts: enriched.ts,
      tsMs: enriched.tsMs,
      expiresAtMs: enriched.tsMs + SPEECH_EXPIRES_MS,
    });
  }
  config.publisher.publishSource(enriched, {usageEvent: {
    source, sessionId: out.sessionId, event,
    dailyTokenUsage: out.dailyTokenUsage, runId: turnId,
    tokenUsage: turnId ? messageUsage : out.tokenUsage,
  }});
}

function workBuddyInWindowsSession(output, ownPid = process.pid) {
  const { isWorkBuddyWindowsImage } = require("../../../hooks/workbuddy-paths");
  const rows = output.split(/\r?\n/).map(line => (
    /^"([^"]+)","(\d+)","[^"]*","(\d+)"/.exec(line.trim())
  )).filter(Boolean);
  const ownProcess = rows.find(row => Number(row[2]) === ownPid);
  if (!ownProcess) return null;
  return rows.some(row => row[3] === ownProcess[3] && isWorkBuddyWindowsImage(row[1]));
}

function reconcileWorkBuddyDesktopExit(config, running, checkedAt) {
  if (running !== false) return;
  for (const session of config.metricsTracker.sessionStatuses("workbuddy")) {
    // A fresh hook during the probe may be from a newly launched app.
    if (session.sessionClosed || session.updatedAt >= checkedAt) continue;
    publishClawdState(config, {
      agent_id: "workbuddy",
      event: "DesktopExited",
      state: "sleeping",
      session_id: session.id,
    });
  }
}

function startWorkBuddyWindowsExitMonitor(config) {
  const { execFile } = require("node:child_process");
  const tasklist = path.win32.join(process.env.SystemRoot || "C:\\Windows", "System32", "tasklist.exe");
  let pending = false;
  let stopped = false;
  const timer = setInterval(() => {
    if (pending || !config.metricsTracker.sessionStatuses("workbuddy").some(session => !session.sessionClosed)) return;
    pending = true;
    const checkedAt = Date.now();
    execFile(tasklist, ["/FO", "CSV", "/NH"], {
      windowsHide: true,
      timeout: 2000,
      maxBuffer: 4 * 1024 * 1024,
    }, (error, output) => {
      pending = false;
      if (!stopped && !error) reconcileWorkBuddyDesktopExit(config, workBuddyInWindowsSession(output), checkedAt);
    });
  }, 4000);
  timer.unref();
  return () => {
    stopped = true;
    clearInterval(timer);
  };
}

function buildCursorHookDisplay(payload, status, event) {
  const cwd = typeof payload?.cwd === "string" ? payload.cwd : "";
  const folder = cwd ? path.basename(cwd) : "";
  const title = compactHookText(payload?.session_title, 120) || (folder ? `Cursor · ${folder}` : "Cursor");
  const toolName = compactHookText(payload?.tool_name, 80);
  let content = "";
  if (event === "UserPromptSubmit") content = "正在思考";
  else if (event === "PreToolUse" || event === "PostToolUse") content = toolName ? `正在执行 ${toolName}` : "正在执行任务";
  else if (event === "Stop") content = "已完成";
  else if (event === "StopFailure") content = "执行失败";
  else if (event === "PostToolUseFailure") content = "工具执行失败，继续处理";
  else if (status === "working") content = "正在处理";
  else if (status === "done") content = "已完成";
  else if (status === "error") content = "执行失败";
  else if (status === "idle" || status === "sleeping") content = "等待任务";
  if (!title && !content) return undefined;
  return { title: compactHookText(title, 120), content, status, event, updatedAtMs: Date.now() };
}

const HERMES_CAPTIONS = Object.freeze({
  hermes_user: "正在处理任务", hermes_dispatch: "正在调用工具", hermes_tool: "工具执行完成",
  hermes_tool_failed: "工具执行失败", hermes_clarify: "等待你回答",
  hermes_reply: "正在回复", hermes_assistant: "回复已完成", hermes_session_ended: "会话已结束",
  hermes_delegation: "正在协同执行子任务", hermes_compression: "正在整理上下文",
  hermes_worker: "正在执行后台任务", hermes_idle: "等待任务",
});
function hermesDisplay(status, event) {
  return {title: "Hermes Agent", content: HERMES_CAPTIONS[event] || "正在处理任务",
    status, event, updatedAtMs: Date.now()};
}
const MICO_CAPTIONS = Object.freeze({
  mico_claimed: "已领取任务", mico_task_started: "正在处理任务", mico_running: "正在处理任务", mico_done: "任务已完成",
  mico_failed: "任务执行失败", mico_cancelled: "任务已停止", mico_idle: "等待任务",
});
const PI_CAPTIONS = Object.freeze({
  pi_user: "正在处理任务", pi_tool_call: "正在调用工具", pi_tool_result: "工具执行完成",
  pi_tool_failed: "工具未成功，正在继续处理", pi_compaction: "正在整理上下文",
  pi_error: "执行出错", pi_done: "回复已完成", pi_aborted: "任务已停止",
  pi_reply: "正在回复", pi_idle: "等待任务",
});
function micoDisplay(payload, status, event) {
  if (/^gui-[a-f0-9]{24}$/.test(payload.session_id) && payload.session_title_explicit === true) {
    const reply = (event === "mico_reply" && status === "speaking") || (event === "mico_done" && status === "done");
    // Use the same redaction, title rules and status fallbacks as WorkBuddy.
    return buildWorkBuddyHookDisplay({
      session_id: payload.session_id, session_title_explicit: true,
      session_title: payload.session_title || "MiCo",
      display_content: event === "mico_cancelled" ? "任务已停止" : reply ? payload.display_content : "",
    }, status, event, "MiCo");
  }
  // A MiCO issue can run several attempts back to back; the card shows which round this is.
  const round = Number.isInteger(payload?.round) && payload.round > 1 ? payload.round : 0;
  const content = (event === "mico_running" || event === "mico_task_started") && round ? `正在处理（第 ${round} 次）`
    : event === "mico_done" && round ? "本次已完成" : MICO_CAPTIONS[event] || "正在处理任务";
  return {title: compactHookText(payload?.session_title, 120) || "MiCO",
    content, status, event, updatedAtMs: Date.now()};
}
function buildKiroHookDisplay(payload, status, event) {
  const cwd = typeof payload?.cwd === "string" ? payload.cwd : "";
  const folder = cwd ? path.basename(cwd) : "";
  const title = compactHookText(payload?.session_title, 120) || (folder ? `Kiro · ${folder}` : "Kiro");
  const toolLabel = compactHookText(payload?.tool_label || payload?.tool_name, 60);
  let content = "";
  if (event === "UserPromptSubmit") content = "正在思考";
  else if (event === "PreToolUse" || event === "PostToolUse") content = toolLabel ? `正在执行 ${toolLabel}` : "正在执行任务";
  else if (event === "SubagentStop") content = "子代理已返回，继续处理";
  else if (event === "PreCompact") content = "正在整理上下文";
  else if (event === "Stop") content = "已完成";
  else if (event === "SessionEnd") content = "会话已结束";
  else if (status === "working") content = "正在处理";
  else if (status === "done") content = "已完成";
  else if (status === "error") content = "执行失败";
  else if (status === "idle" || status === "sleeping") content = "等待任务";
  return { title, content, status, event, updatedAtMs: Date.now() };
}
function buildWorkBuddyHookDisplay(payload, status, event, defaultTitle = "WorkBuddy") {
  const { displayText } = require("../../../hooks/workbuddy-display");
  const sessionId = payload?.session_id;
  const title = payload?.session_title_explicit === true
    && typeof sessionId === "string" && sessionId.trim() && sessionId.length <= 256
    ? displayText(payload.session_title, 120)
    : "";
  const content = displayText(payload?.display_content) || {
    working: event === "PreToolUse" ? "正在执行任务" : "正在思考",
    speaking: "正在回复", waiting_user: "等待确认", done: "已完成",
    error: "执行失败", idle: "等待任务", sleeping: "会话已结束",
  }[status] || "正在处理";
  // Sanitized current-turn prose only; status is a fallback when unavailable.
  return { title: title || defaultTitle, content, status, event, updatedAtMs: Date.now() };
}

function buildDevinCloudDisplay(payload, status, event) {
  const title = compactHookText(payload?.session_title, 160) || "Devin 会话";
  const content = compactHookText(payload?.display_content, 320);
  if (!title && !content) return undefined;
  return {
    title,
    content: content || compactHookText(payload?.display_title, 320),
    status,
    event,
    updatedAtMs: Date.now(),
  };
}

function publishPermissionRequest(config, payload) {
  const out = {
    source: "claude-code",
    channel: "clawd-permission",
    bridge: APP_NAME,
    bridgeVersion: APP_VERSION,
    state: "waiting_user",
    rawState: "permission_request",
    reason: "clawd.PermissionRequest",
    event: "PermissionRequest",
    display: buildClaudeHookDisplay({}, "waiting_user", "PermissionRequest"),
    sessionId: typeof payload.session_id === "string" ? payload.session_id : undefined,
    detail: {
      toolName: typeof payload.tool_name === "string" ? payload.tool_name : undefined,
      hasToolInput: payload.tool_input !== undefined,
      hasSuggestions: Array.isArray(payload.permission_suggestions) && payload.permission_suggestions.length > 0,
    },
    ts: nowIso(),
    tsMs: Date.now(),
    ...(config.includeRaw ? { raw: payload } : {}),
  };

  const enriched = enrichPayloadMetrics(config.metricsTracker, out);
  config.publisher.publishSource(enriched);
}

function syncHooks(port, autoStart, options = {}) {
  const workerPath = path.resolve(__dirname, "../../../hooks/sync-all.js");
  const worker = new Worker(workerPath, {
    workerData: {
      port,
      autoStart: Boolean(autoStart),
      syncLegacyHooks: options.syncLegacyHooks !== false,
      syncCursor: options.syncCursor === true,
      syncKiro: options.syncKiro === true,
      syncTrae: options.syncTrae === true,
      syncQoder: options.syncQoder === true,
      syncMiMoCode: options.syncMiMoCode === true,
      syncWorkBuddy: options.syncWorkBuddy === true,
    },
  });
  worker.once("message", logHookSyncOutcomes);
  worker.once("error", (error) => {
    log("warn", "hook sync worker failed", { error: String(error?.message || error) });
  });
  worker.unref();
  return worker;
}

function shouldPublishHookState(config, agentId) {
  // Claude hook sync stays off unless Claude is enabled. Cursor still reports
  // through the same hook endpoint, and that working state has to reach the
  // device even when no other hook-based agent is selected.
  const normalized = normalizeAgentId(agentId);
  if (normalized === "minimax" || normalized === "orca") return false; // Local runtime receipts only.
  return Boolean(
    config?.http?.syncHooks
    || config?.mimocode?.enabled
    || config?.workbuddy?.enabled
    || normalized === "devin"
    || normalized === "cursor-agent"
    || normalized === "trae"
    || normalized === "qoder"
    || normalized === "kiro"
    || normalized === "opencode"
  );
}

function isAgentBusyState(state) {
  return state === "working" || state === "speaking" || state === "waiting_user";
}

function createLatestHardwareInputQueue(options = {}) {
  const retryMs = Math.max(10, Number(options.retryMs) || 500);
  const ttlMs = Math.max(retryMs, Number(options.ttlMs) || 5 * 60 * 1000);
  const pending = new Map();
  const timers = new Map();
  let stopped = false;

  const schedule = (agentId) => {
    if (stopped || timers.has(agentId)) return;
    const timer = setTimeout(() => {
      timers.delete(agentId);
      void drain(agentId);
    }, retryMs);
    timer.unref?.();
    timers.set(agentId, timer);
  };

  const drain = async (agentId) => {
    if (stopped) return;
    const entry = pending.get(agentId);
    if (!entry) return;
    if (Date.now() - entry.queuedAt > ttlMs) {
      pending.delete(agentId);
      options.onExpired?.(agentId, entry.value);
      return;
    }
    if (options.isBusy?.(agentId)) {
      schedule(agentId);
      return;
    }

    pending.delete(agentId);
    try {
      const result = await options.inject(entry.value);
      options.onDelivered?.(agentId, entry.value, result);
    } catch (error) {
      const retryable = error?.code === "AGENT_BUSY" || options.isBusy?.(agentId);
      if (retryable && Date.now() - entry.queuedAt <= ttlMs) {
        if (!pending.has(agentId)) pending.set(agentId, entry);
        schedule(agentId);
        return;
      }
      options.onError?.(agentId, entry.value, error);
    }
  };

  const enqueue = (agentId, value) => {
    const normalizedAgentId = normalizeAgentId(agentId || "codex");
    const replaced = pending.has(normalizedAgentId);
    pending.set(normalizedAgentId, { value, queuedAt: Date.now() });
    schedule(normalizedAgentId);
    return { queued: true, replaced };
  };

  return {
    enqueue,
    async submit(agentId, value) {
      const normalizedAgentId = normalizeAgentId(agentId || "codex");
      if (options.isBusy?.(normalizedAgentId)) return enqueue(normalizedAgentId, value);
      try {
        const result = await options.inject(value);
        return { queued: false, replaced: false, result };
      } catch (error) {
        if (error?.code !== "AGENT_BUSY" && !options.isBusy?.(normalizedAgentId)) throw error;
        return enqueue(normalizedAgentId, value);
      }
    },
    stop() {
      stopped = true;
      for (const timer of timers.values()) clearTimeout(timer);
      timers.clear();
      pending.clear();
    },
  };
}

function startAgentLogMonitorWorker(kind, onState, lifecycle) {
  const workerPath = path.resolve(__dirname, "../../../agents/log-monitor-worker.js");
  const nativeLog = process[Symbol.for("hachimi.nativeLog")];
  const canRead = typeof nativeLog === "function" && ["codex", "claude", "antigravity"].includes(kind);
  const worker = new Worker(workerPath, { workerData: { kind, nativeLog: canRead } });
  lifecycle?.waitForReady();
  let stopped = false;

  worker.on("message", (message) => {
    if (message?.type === "native-log-request" && !stopped && canRead) {
      const { id, request } = message;
      Promise.resolve().then(() => request?.kind === kind ? nativeLog(request) : null)
        .catch(() => null).then(response => {
          if (!stopped) worker.postMessage({ type: "native-log-response", id, response });
        });
      return;
    }
    if (message?.type === "ready") {
      if (stopped) return;
      lifecycle?.ready();
      log("info", `${kind} log monitor ready`, {});
      return;
    }
    if (stopped || message?.type !== "state") return;
    try {
      onState(message.sessionId, message.state, message.event, message.extra);
    } catch (error) {
      log("warn", `${kind} log monitor event failed`, {
        error: String(error?.message || error),
      });
    }
  });
  worker.on("error", (error) => {
    if (!stopped) lifecycle?.failed();
    log("warn", `${kind} log monitor worker failed`, {
      error: String(error?.message || error),
    });
  });
  worker.on("exit", (code) => {
    if (!stopped) {
      lifecycle?.failed();
      log("warn", `${kind} log monitor worker exited`, { code });
    }
  });
  worker.unref();

  return {
    stop() {
      if (stopped) return;
      stopped = true;
      try { worker.postMessage({ type: "stop" }); } catch {}
      worker.terminate().catch(() => {});
    },
  };
}

function logHookSyncOutcomes(outcomes) {
  if (!Array.isArray(outcomes)) return;
  for (const item of outcomes) {
    if (item.error) {
      log("warn", "hook sync failed", { source: item.name, error: item.error });
      continue;
    }
    log("info", "hook sync complete", {
      source: item.name,
      added: item.result?.added,
      updated: item.result?.updated,
      removed: item.result?.removed,
      skipped: item.result?.skipped,
    });
  }
}

function startCodexMonitor(config, lifecycle) {
  let monitor = null;
  const lastSpeechSignatureBySession = new Map();
  const visibleCodexEvents = new Set([
    "event_msg:task_started",
    "event_msg:agent_message",
    "response_item:assistant_message",
    "response_item:function_call",
    "response_item:custom_tool_call",
    "response_item:web_search_call",
    "event_msg:task_complete",
  ]);
  const speechCodexEvents = new Set([
    "event_msg:agent_message",
    "response_item:assistant_message",
    "event_msg:task_complete",
  ]);
  const allowedCodexEvents = new Set([
    ...visibleCodexEvents,
    "event_msg:user_message",
    "event_msg:context_compacted",
    "event_msg:turn_aborted",
    "event_msg:token_count",
    "token_usage:daily_snapshot",
  ]);
  try {
    monitor = startAgentLogMonitorWorker("codex", (sessionId, state, event, extra) => {
      if (!allowedCodexEvents.has(event)) return;
      const isVisibleEvent = visibleCodexEvents.has(event);
      const normalized = mapCodexStateToStatus(state, event, extra?.turn?.completedWork);

      const out = {
        source: "codex",
        channel: "codex-log",
        bridge: APP_NAME,
        bridgeVersion: APP_VERSION,
        state: normalized,
        rawState: state,
        reason: state === "codex-permission" ? "codex.permission" : `codex.${event || state}`,
        event: event || undefined,
        sessionId,
        sessionTitle: extra && typeof extra.sessionTitle === "string" ? extra.sessionTitle : undefined,
        cwd: extra && typeof extra.cwd === "string" ? extra.cwd : undefined,
        display: isVisibleEvent && extra && extra.display && typeof extra.display === "object" ? extra.display : undefined,
        session: extra && extra.session && typeof extra.session === "object" ? extra.session : undefined,
        turn: extra && extra.turn && typeof extra.turn === "object" ? extra.turn : undefined,
        taskCorrelation: extra && extra.taskCorrelation,
        messages: isVisibleEvent && extra && extra.messages && typeof extra.messages === "object" ? extra.messages : undefined,
        tokenUsage: extra && extra.tokenUsage && typeof extra.tokenUsage === "object"
          ? extra.tokenUsage
          : undefined,
        dailyTokenUsage: extra && extra.dailyTokenUsage && typeof extra.dailyTokenUsage === "object"
          ? extra.dailyTokenUsage
          : undefined,
        ts: nowIso(),
        tsMs: Date.now(),
      };

      const enriched = enrichPayloadMetrics(config.metricsTracker, out);
      // A reply ends the turn in the session bus, but the P4 transport only
      // receives a completion state when that turn has evidence of task work.
      const deviceState = enriched.state === "reply_complete" ? "idle" : enriched.state;
      config.publisher.publishSource({ ...enriched, state: deviceState });
      if (speechCodexEvents.has(event) && enriched.display && (enriched.display.title || enriched.display.content)) {
        const speechSignature = JSON.stringify({
          sessionId: sessionId || "",
          title: enriched.display.title || "",
          content: enriched.display.content || "",
          status: deviceState,
        });
        const speechKey = sessionId || "codex:session:auto";
        if (speechSignature !== lastSpeechSignatureBySession.get(speechKey)) {
          if (!lastSpeechSignatureBySession.has(speechKey) && lastSpeechSignatureBySession.size >= 256) {
            lastSpeechSignatureBySession.delete(lastSpeechSignatureBySession.keys().next().value);
          }
          lastSpeechSignatureBySession.set(speechKey, speechSignature);
          config.publisher.publishSpeech("codex", {
            displayTitle: enriched.display.title || "",
            displayContent: enriched.display.content || "",
            status: deviceState,
            event: event || undefined,
            sessionId,
            sessionTitle: enriched.sessionTitle,
            ts: enriched.ts,
            tsMs: enriched.tsMs,
            expiresAtMs: enriched.tsMs + SPEECH_EXPIRES_MS,
          });
        }
      }
    }, lifecycle);

    log("info", "codex log monitor worker started", {});
  } catch (error) {
    log("warn", "codex log monitor not started", { error: String(error.message || error) });
    return null;
  }

  return {
    stop() {
      if (!monitor) return;
      try { monitor.stop(); } catch {}
      monitor = null;
    },
  };
}

function startClaudeLogMonitor(config, lifecycle) {
  let monitor = null;
  const lastSpeechSignatureBySession = new Map();
  const speechClaudeEvents = new Set([
    "claude:assistant_message",
  ]);
  try {
    monitor = startAgentLogMonitorWorker("claude", (sessionId, state, event, extra) => {
      const normalized = mapClawdStateToStatus(state, event) || "idle";
      const out = {
        source: "claude-code",
        channel: "claude-log",
        bridge: APP_NAME,
        bridgeVersion: APP_VERSION,
        state: normalized,
        rawState: state,
        reason: `claude.log.${event || state}`,
        event: event || undefined,
        sessionId,
        sessionTitle: extra && typeof extra.sessionTitle === "string" ? extra.sessionTitle : undefined,
        cwd: extra && typeof extra.cwd === "string" ? extra.cwd : undefined,
        display: extra && extra.display && typeof extra.display === "object" ? extra.display : undefined,
        session: extra && extra.session && typeof extra.session === "object" ? extra.session : undefined,
        messages: extra && extra.messages && typeof extra.messages === "object" ? extra.messages : undefined,
        tokenUsage: extra && extra.tokenUsage && typeof extra.tokenUsage === "object"
          ? extra.tokenUsage
          : undefined,
        dailyTokenUsage: extra && extra.dailyTokenUsage && typeof extra.dailyTokenUsage === "object"
          ? extra.dailyTokenUsage
          : undefined,
        ts: nowIso(),
        tsMs: Date.now(),
        ...(config.includeRaw ? { raw: extra } : {}),
      };

      const enriched = enrichPayloadMetrics(config.metricsTracker, out);
      config.publisher.publishSource(enriched);
      if (speechClaudeEvents.has(event) && enriched.display && (enriched.display.title || enriched.display.content)) {
        const speechSignature = JSON.stringify({
          sessionId: sessionId || "",
          title: enriched.display.title || "",
          content: enriched.display.content || "",
          status: normalized,
        });
        const speechKey = sessionId || "claude:session:auto";
        if (speechSignature !== lastSpeechSignatureBySession.get(speechKey)) {
          if (!lastSpeechSignatureBySession.has(speechKey) && lastSpeechSignatureBySession.size >= 256) {
            lastSpeechSignatureBySession.delete(lastSpeechSignatureBySession.keys().next().value);
          }
          lastSpeechSignatureBySession.set(speechKey, speechSignature);
          config.publisher.publishSpeech("claude-code", {
            displayTitle: enriched.display.title || "",
            displayContent: enriched.display.content || "",
            status: normalized,
            event: event || undefined,
            sessionId,
            sessionTitle: enriched.sessionTitle,
            ts: enriched.ts,
            tsMs: enriched.tsMs,
            expiresAtMs: enriched.tsMs + SPEECH_EXPIRES_MS,
          });
        }
      }
    }, lifecycle);

    log("info", "claude log monitor worker started", {});
  } catch (error) {
    log("warn", "claude log monitor not started", { error: String(error.message || error) });
    return null;
  }

  return {
    stop() {
      if (!monitor) return;
      try { monitor.stop(); } catch {}
      monitor = null;
    },
  };
}

function antigravityMonitorEnabled(env = process.env) {
  const enabled = (env.CLAWD_ENABLED_AGENTS || "").split(",").map(id => id.trim()).filter(Boolean);
  return env.CLAWD_ENABLE_ANTIGRAVITY_MONITOR === "true"
    && (enabled.length ? enabled.includes("antigravity") : env.CLAWD_SELECTED_AGENT_ID === "antigravity");
}

function publishAntigravityState(publisher, sessionId, state, event, extra, tsMs = Date.now()) {
  const base = {
    source: "antigravity",
    sessionId,
    sessionTitle: extra.sessionTitle,
    event,
    ts: new Date(tsMs).toISOString(),
    tsMs,
  };
  // One current snapshot per source. Old conversation files must not outrank
  // the newest conversation or reappear as a selectable/voice-target session.
  const sourceOnly = { sourceOnly: true };
  publisher.publishSource({ ...base, channel: "antigravity-log", state, display: extra.display }, sourceOnly);
  publisher.publishSpeech("antigravity", {
    ...base,
    status: state,
    displayTitle: extra.display.title,
    displayContent: extra.display.content,
    expiresAtMs: tsMs + SPEECH_EXPIRES_MS,
  }, sourceOnly);
}

function resolveConfig() {
  const defaultDeviceId = normalizeTopicPart(os.hostname().toLowerCase(), "devbox");
  const stateDirFallback = path.join(os.homedir(), ".status-bridge");

  return {
    includeRaw: getEnvBool("STATUS_INCLUDE_RAW", false),
    localPublisher: {
      enabledSources: parseCsvEnv("CLAWD_ENABLED_AGENTS", []),
      selectedSource: getEnv("CLAWD_SELECTED_AGENT_ID", ""),
      localStateDir: getEnv(
        "STATUS_BRIDGE_LOCAL_STATE_DIR",
        path.join(os.tmpdir(), "pet-manager-bridge-state"),
      ),
    },
    http: {
      port: getEnvInt("CLAWD_BRIDGE_PORT", readRuntimePort() || DEFAULT_SERVER_PORT),
      strictPort: getEnvBool("CLAWD_BRIDGE_STRICT_PORT", false),
      syncHooks: getEnvBool("CLAWD_SYNC_HOOKS", true),
      autoStartHook: getEnvBool("CLAWD_AUTO_START_HOOK", false),
      permissionBehavior: getEnv("CLAWD_PERMISSION_BEHAVIOR", "passthrough").toLowerCase(),
      permissionDenyMessage: getEnv("CLAWD_PERMISSION_DENY_MESSAGE", "Denied by bridge policy"),
      mockButtonDefaultText: getEnv(
        "CLAWD_MOCK_BUTTON_TEXT",
        "这是设备按钮模拟输入，请继续当前会话并给出下一步。",
      ),
      mockButtonDefaultAgentId: getEnv("CLAWD_MOCK_BUTTON_AGENT_ID", ""),
      mockButtonDefaultSessionId: getEnv("CLAWD_MOCK_BUTTON_SESSION_ID", "auto"),
      mockButtonTimeoutMs: Math.max(2000, getEnvInt("CLAWD_MOCK_BUTTON_TIMEOUT_MS", 120000)),
    },
    codex: {
      enabled: getEnvBool("CLAWD_ENABLE_CODEX_MONITOR", true),
    },
    claude: {
      enabledLogMonitor: getEnvBool("CLAWD_ENABLE_CLAUDE_LOG_MONITOR", true),
    },
    openclaw: {
      enabled: getEnvBool("OPENCLAW_ENABLE", true),
      gatewayUrl: getEnv("OPENCLAW_GATEWAY_URL", "ws://127.0.0.1:18789"),
      token: getEnv("OPENCLAW_GATEWAY_TOKEN", ""),
      password: getEnv("OPENCLAW_GATEWAY_PASSWORD", ""),
      deviceToken: getEnv("OPENCLAW_GATEWAY_DEVICE_TOKEN", ""),
      protocolVersion: Math.max(1, getEnvInt("OPENCLAW_PROTOCOL_VERSION", PROTOCOL_VERSION_FALLBACK)),
      challengeTimeoutMs: Math.max(500, getEnvInt("OPENCLAW_CHALLENGE_TIMEOUT_MS", 5000)),
      connectTimeoutMs: Math.max(1000, getEnvInt("OPENCLAW_CONNECT_TIMEOUT_MS", 10000)),
      requestTimeoutMs: Math.max(1000, getEnvInt("OPENCLAW_REQUEST_TIMEOUT_MS", 10000)),
      reconnectMinMs: Math.max(500, getEnvInt("OPENCLAW_RECONNECT_MIN_MS", 1000)),
      reconnectMaxMs: Math.max(1000, getEnvInt("OPENCLAW_RECONNECT_MAX_MS", 30000)),
      subscribeSessions: getEnvBool("OPENCLAW_STATUS_SESSION_SUBSCRIBE", true),
      clientId: getEnv("OPENCLAW_CLIENT_ID", "status-bridge"),
      clientMode: getEnv("OPENCLAW_CLIENT_MODE", "backend"),
      platform: getEnv("OPENCLAW_CLIENT_PLATFORM", process.platform),
      deviceFamily: getEnv("OPENCLAW_DEVICE_FAMILY", "status-bridge"),
      instanceId: getEnv("OPENCLAW_INSTANCE_ID", crypto.randomUUID()),
      locale: getEnv("OPENCLAW_LOCALE", "zh-CN"),
      scopes: parseCsvEnv("OPENCLAW_SCOPES", ["operator.read"]),
      enableDeviceAuth: getEnvBool("OPENCLAW_ENABLE_DEVICE_AUTH", true),
      deviceIdentityPath: getEnv(
        "OPENCLAW_DEVICE_IDENTITY_PATH",
        path.join(getEnv("STATUS_BRIDGE_STATE_DIR", stateDirFallback), "openclaw-device.json"),
      ),
    },
    mimocode: {
      enabled: getEnvBool("CLAWD_ENABLE_MIMOCODE", true),
    },
    antigravity: { enabled: antigravityMonitorEnabled() },
    hermes: {
      enabled: parseCsvEnv("CLAWD_ENABLED_AGENTS", []).includes("hermes")
        || getEnv("CLAWD_SELECTED_AGENT_ID", "") === "hermes",
    },
    pi: {
      enabled: parseCsvEnv("CLAWD_ENABLED_AGENTS", []).includes("pi")
        || getEnv("CLAWD_SELECTED_AGENT_ID", "") === "pi",
    },
    mico: {
      enabled: parseCsvEnv("CLAWD_ENABLED_AGENTS", []).includes("mico")
        || getEnv("CLAWD_SELECTED_AGENT_ID", "") === "mico",
    },
    dsh: {
      enabled: isDshFollowEnabled(process.env),
    },
    workbuddy: {
      // Selected/enabled channel is authoritative in both direct and autostart launches.
      enabled: parseCsvEnv("CLAWD_ENABLED_AGENTS", []).includes("workbuddy")
        || getEnv("CLAWD_SELECTED_AGENT_ID", "") === "workbuddy",
    },
    devin: {
      enabled: getEnv("CLAWD_DEVIN_CLOUD_ENABLED", "false").toLowerCase() === "true"
        || parseCsvEnv("CLAWD_ENABLED_AGENTS", []).includes("devin")
        || getEnv("CLAWD_SELECTED_AGENT_ID", "") === "devin",
    },
    openclawState: {
      idleTimeoutMs: Math.max(1000, getEnvInt("STATUS_IDLE_TIMEOUT_MS", 15000)),
      idleWatchTickMs: Math.max(500, getEnvInt("STATUS_IDLE_WATCH_TICK_MS", 1000)),
      heartbeatMs: Math.max(0, getEnvInt("STATUS_HEARTBEAT_MS", 30000)),
    },
  };
}

// Keep process startup flags for legacy launches. Once the desktop supplies a
// committed selection it replaces those flags, including an initially disabled
// monitor. No process.env changes leak into other adapters or their children.
function monitorPlan(config, initialSources, selection) {
  const ids = selection ? new Set(selection.enabledAgents) : initialSources;
  const wants = (id, initial) => selection ? ids.has(id) : initial;
  const monitors = {
    codex: wants("codex", config.codex.enabled),
    "claude-code": wants("claude-code", config.claude.enabledLogMonitor),
    "doubao-work": ids.has("doubao-work"),
    "qianwen-work": ids.has("qianwen-work"),
    minimax: ids.has("minimax") && Boolean(selection || !config.localPublisher.enabledSources.length
      || config.localPublisher.enabledSources.includes("minimax")),
    orca: ids.has("orca") && Boolean(selection || !config.localPublisher.enabledSources.length
      || config.localPublisher.enabledSources.includes("orca")),
    qoder: ids.has("qoder"),
    mimocode: wants("mimocode", config.mimocode.enabled),
    antigravity: selection ? selection.antigravityEnabled : config.antigravity.enabled,
    hermes: wants("hermes", config.hermes.enabled),
    mico: wants("mico", config.mico.enabled),
    pi: wants("pi", config.pi.enabled),
    "deepseek-harness": wants("deepseek-harness", config.dsh.enabled),
    openclaw: wants("openclaw", config.openclaw.enabled),
  };
  const hooks = {
    ...(selection
      ? { syncLegacyHooks: ids.has("claude-code"), syncWorkBuddy: ids.has("workbuddy") }
      : { syncLegacyHooks: config.http.syncHooks, syncWorkBuddy: config.workbuddy.enabled }),
    syncCursor: ids.has("cursor-agent"),
    syncKiro: ids.has("kiro"),
    syncTrae: ids.has("trae"),
    syncQoder: ids.has("qoder"),
    syncMiMoCode: monitors.mimocode,
  };
  return { monitors, hooks };
}

function loadOpenClawWebSocket(config) {
  if (!config.openclaw.enabled) return null;
  try {
    return require("ws");
  } catch {
    throw new Error('missing dependency "ws" while OPENCLAW_ENABLE=true. run: npm install ws');
  }
}

// Lazy-require the agent-session-bus so a missing/broken sibling package
// doesn't crash the whole bridge — voice will simply be unavailable.
function tryLoadAgentSessionBus() {
  try {
    return require("../../agent-session-bus/src/index.js");
  } catch (error) {
    log("warn", "agent-session-bus failed to load; voice disabled", {
      error: String(error && error.message ? error.message : error),
    });
    return null;
  }
}

function startParentProcessWatchdog(onParentExit) {
  const parentPid = getEnvInt("PET_MANAGER_PARENT_PID", 0);
  if (!Number.isInteger(parentPid) || parentPid <= 0 || parentPid === process.pid) {
    return { stop() {} };
  }

  let stopped = false;
  const timer = setInterval(() => {
    if (stopped) return;
    try {
      process.kill(parentPid, 0);
    } catch {
      stopped = true;
      clearInterval(timer);
      onParentExit(parentPid);
    }
  }, 1000);
  timer.unref?.();

  return {
    stop() {
      if (stopped) return;
      stopped = true;
      clearInterval(timer);
    },
  };
}

async function main() {
  let transport = null;
  const privateBootstrap = process.argv.includes("--managed-stdio-capability");
  if (process.argv.includes("--managed-http-stdio")) {
    const { ManagedHttp, reserveStdout } = require("../../agent-session-bus/src/managed-http");
    transport = new ManagedHttp(process.stdin, reserveStdout());
    process.stdout.on("error", () => transport.stop("pipe-write"));
    process.stdout.once("close", () => transport.stop("pipe-closed"));
    if (!privateBootstrap) throw new Error("missing private bootstrap");
    const ports = [process.env.CLAWD_BRIDGE_PORT, process.env.AGENT_BUS_PORT];
    if (ports[0] === ports[1] || !ports.every(p => /^[1-9][0-9]{0,4}$/.test(p) && Number(p) <= 65535)) {
      throw new Error("invalid managed bridge ports");
    }
  }
  const managedBootstrap = transport ? await transport.bootstrap()
    : privateBootstrap ? await readManagedBootstrap(process.stdin) : null;
  transport?.installLogReader();
  const config = resolveConfig();
  const WebSocket = loadOpenClawWebSocket(config);

  const metricsTracker = new SessionMetricsTracker();
  let agentBus = null;
  let publisher = null;
  const activeHardwareInjectAgents = new Set();
  const runResolvedHardwareInject = async (resolved) => {
    activeHardwareInjectAgents.add(resolved.agentId);
    let injected;
    try {
      injected = await injectViaAgentBus(agentBus, resolved.injectBody, {
        timeoutMs: config.http.mockButtonTimeoutMs,
      });
    } finally {
      activeHardwareInjectAgents.delete(resolved.agentId);
    }
    log("info", "hardware input inject completed", {
      agentId: resolved.agentId,
      sessionId: injected?.done?.sessionId || injected?.ready?.sessionId || resolved.sessionId,
      runId: injected?.ready?.runId,
    });
    if (publisher && injected?.tokenPreview) {
      publisher.publishSpeech(resolved.agentId, {
        displayTitle: "Voice Reply",
        displayContent: injected.tokenPreview,
        source: "board-voice-ptt",
        ts: nowIso(),
        tsMs: Date.now(),
      });
    }
    return injected;
  };
  const queuedHardwareInputs = createLatestHardwareInputQueue({
    isBusy: (agentId) => (
      isAgentBusyState(publisher?.getSourceState(agentId))
      || activeHardwareInjectAgents.has(agentId)
    ),
    inject: runResolvedHardwareInject,
    onDelivered: (agentId, resolved) => {
      log("info", "queued hardware input delivered", {
        agentId,
        sessionId: resolved.sessionId,
        chars: resolved.text.length,
      });
    },
    onExpired: (agentId, resolved) => {
      log("warn", "queued hardware input expired", {
        agentId,
        sessionId: resolved.sessionId,
        chars: resolved.text.length,
      });
    },
    onError: (agentId, resolved, error) => {
      log("warn", "queued hardware input failed", {
        agentId,
        sessionId: resolved.sessionId,
        error: String(error?.message || error),
      });
    },
  });

  publisher = new LocalStatePublisher({
    enabledSources: config.localPublisher.enabledSources,
    selectedSource: config.localPublisher.selectedSource,
    localStateDir: config.localPublisher.localStateDir,
    onCommit: (kind, keys) => agentBus?.stateChanged(kind, keys),
  });
  publisher.start();
  let stopWorkBuddyExitMonitor = null;
  let monitors;
  let membership = null;

  function updateFollowMembership(next) {
    if (!monitors) throw new Error("monitor set not ready");
    const plan = monitorPlan(config, null, next);
    for (const id of ["minimax", "pi", "orca"]) {
      if (!plan.monitors[id] && (publisher.enabledSources.has(id) || publisher.selectedSource === id)) {
        metricsTracker.forgetSource(id);
        publisher.latestStateBySource.delete(id);
      }
    }
    membership = new Set(next.enabledAgents);
    publisher.enabledSources = membership;
    publisher.selectedSource = next.selectedAgentId;
    config.http.syncHooks = plan.hooks.syncLegacyHooks;
    config.workbuddy.enabled = plan.hooks.syncWorkBuddy;
    config.mimocode.enabled = plan.monitors.mimocode;
    if (!config.workbuddy.enabled && stopWorkBuddyExitMonitor) {
      stopWorkBuddyExitMonitor();
      stopWorkBuddyExitMonitor = null;
    }
    return monitors.apply(plan);
  }

  const capability = createCapability(managedBootstrap);
  const server = new HookHttpServer({
    capability,
    port: config.http.port,
    strictPort: config.http.strictPort,
    publisher,
    onFollowMembership: managedBootstrap || getEnvBool("PET_MANAGER_MANAGED_BRIDGE", false)
      ? updateFollowMembership : undefined,
    onState: (payload) => {
      if (membership && !membership.has(normalizeAgentId(payload.agent_id))) return;
      if (shouldPublishHookState(config, payload.agent_id)) {
        // Legacy hook profiles can accept WorkBuddy even without an explicit selection.
        if (process.platform === "win32" && !stopWorkBuddyExitMonitor && normalizeAgentId(payload.agent_id) === "workbuddy") {
          stopWorkBuddyExitMonitor = startWorkBuddyWindowsExitMonitor({ publisher, metricsTracker });
        }
        publishClawdState({
          publisher,
          metricsTracker,
          includeRaw: config.includeRaw,
        }, payload);
      }
    },
    onPermission: (payload) => {
      if (!config.http.syncHooks) return null;
      publishPermissionRequest({ publisher, metricsTracker, includeRaw: config.includeRaw }, payload);
      return resolvePermissionDecision(config.http, payload);
    },
    onMockButtonInject: async (payload) => {
      if (!agentBus) {
        const error = new Error("agent-session-bus unavailable");
        error.code = "AGENT_BUS_UNAVAILABLE";
        error.statusCode = 503;
        throw error;
      }
      if (!payload?.agentId && !config.http.mockButtonDefaultAgentId && publisher.enabledSources.size > 1) {
        throw Object.assign(new Error("请选择目标 Agent。"), { statusCode: 400 });
      }
      const resolved = resolveMockButtonInjectRequest(payload, {
        defaultAgentId:
          (typeof config.http.mockButtonDefaultAgentId === "string" && config.http.mockButtonDefaultAgentId.trim())
            ? config.http.mockButtonDefaultAgentId.trim()
            : (publisher.getPreferredSource() || "codex"),
        defaultSessionId: config.http.mockButtonDefaultSessionId,
        defaultText: config.http.mockButtonDefaultText,
      });
      const submission = await queuedHardwareInputs.submit(resolved.agentId, resolved);
      if (submission.queued) {
        log("info", "hardware input queued while agent is busy", {
          agentId: resolved.agentId,
          sessionId: resolved.sessionId,
          replaced: submission.replaced,
          chars: resolved.text.length,
        });
        return {
          queued: true,
          replaced: submission.replaced,
          message: submission.replaced
            ? "当前任务仍在运行，已用最新一条设备语音更新队列。"
            : "当前任务仍在运行，设备语音已排队，将在本轮结束后自动发送。",
          request: {
            agentId: resolved.agentId,
            sessionId: resolved.sessionId,
            buttonEvent: resolved.buttonEvent,
            text: resolved.text,
          },
        };
      }

      const injected = submission.result;
      return {
        request: {
          agentId: resolved.agentId,
          sessionId: resolved.sessionId,
          buttonEvent: resolved.buttonEvent,
          text: resolved.text,
        },
        ready: injected.ready,
        done: injected.done,
        tokenPreview: injected.tokenPreview,
        tokenChars: injected.tokenChars,
      };
    },
  });

  const port = await server.start(transport);
  log("info", "http bridge server started", {
    port,
    statePath: "http://127.0.0.1:" + port + "/state",
    permissionPath: "http://127.0.0.1:" + port + "/permission",
    mockButtonInjectPath: "http://127.0.0.1:" + port + "/mock-button-inject",
  });

  const logConfig = { publisher, metricsTracker, includeRaw: config.includeRaw };
  const state = (guard, channel) => guard(payload => publishClawdState({
    publisher, metricsTracker, includeRaw: false, ...(channel ? { channel } : {}),
  }, payload));
  monitors = createMonitorSet({
    codex: guard => startCodexMonitor(logConfig, guard),
    "claude-code": guard => startClaudeLogMonitor(logConfig, guard),
    "doubao-work": guard => require("../../../agents/doubao-work-monitor").startDoubaoWorkMonitor({
      enabled: true, onState: state(guard, "doubao-work"),
    }),
    "qianwen-work": guard => require("../../../agents/qianwen-work-monitor").startQianwenWorkMonitor({
      enabled: true, onState: state(guard, "qianwen-work"),
    }),
    minimax: guard => require("../../../agents/minimax-monitor").startMiniMaxMonitor({
      enabled: true, onState: state(guard, "minimax-local"),
      canDisplayReply: () => publisher.enabledSources.has("minimax")
        || (!publisher.enabledSources.size && publisher.selectedSource === "minimax"),
      onUnavailable: () => log("warn", "MiniMax Code local session data unavailable"),
    }),
    orca: guard => require("../../../agents/orca-monitor").startOrcaMonitor({
      enabled: true, onState: state(guard, "orca-local"),
      onUnavailable: () => log("warn", "Orca local session data unavailable"),
    }),
    qoder: guard => require("../../../agents/qoder-log-monitor").startQoderLogMonitor({
      enabled: true, onState: state(guard, "qoder-log"),
    }),
    mimocode: guard => require("../../../agents/mimo-desktop-monitor").startMimoDesktopMonitor({
      onState: state(guard, "mimo-desktop"),
      canDisplayReply: () => publisher.enabledSources.has("mimocode")
        || (!publisher.enabledSources.size && publisher.selectedSource === "mimocode"),
      onUnavailable: () => log("warn", "MiMo Desktop lifecycle metadata unavailable"),
    }),
    antigravity: guard => startAgentLogMonitorWorker("antigravity",
      guard((...args) => publishAntigravityState(publisher, ...args)), guard),
    hermes: guard => require("../../../agents/hermes-monitor").startHermesMonitor({
      onState: state(guard),
      onUnavailable: () => log("warn", "Hermes session database unavailable"),
    }),
    pi: guard => require("../../../agents/pi-monitor").startPiMonitor({
      onState: state(guard, "pi-local"),
      onUsage: guard(event => publisher.componentUsage.observe(event)),
      onUnavailable: () => log("warn", "Pi native session reader unavailable"),
    }),
    mico: guard => require("../../../agents/mico-monitor").startMicoMonitor({
      onState: state(guard),
      canDisplayReply: () => publisher.enabledSources.has("mico")
        || (!publisher.enabledSources.size && publisher.selectedSource === "mico"),
      onUnavailable: () => log("warn", "MiCO daemon log unavailable"),
    }),
    "deepseek-harness": guard => require("../../../agents/dsh-status-monitor").startDshMonitor({
      enabled: true,
      onState: guard((payload, options) => publisher.publishSource(enrichPayloadMetrics(metricsTracker, payload), options)),
      onUnavailable: () => log("warn", "DSH follow snapshot unavailable"),
    }),
    openclaw: guard => {
      const socket = WebSocket || loadOpenClawWebSocket({ openclaw: { enabled: true } });
      const status = new OpenClawStatusController({ ...config.openclawState, ...logConfig });
      const bridge = new OpenClawGatewayBridge({
        ...config.openclaw, enabled: true,
        onEvent: guard((event, payload) => status.consumeEvent(event, payload)),
        onConnectionState: guard(connected => status.setGatewayConnected(connected)),
      }, socket);
      const stop = () => { bridge.stop(); status.stop(); };
      try {
        status.start();
        bridge.start();
        return { stop };
      } catch (error) {
        stop();
        throw error;
      }
    },
  }, added => syncHooks(port, config.http.autoStartHook, added),
  id => log("warn", "follow monitor unavailable", { id }));
  const initialSources = new Set([...publisher.enabledSources, publisher.selectedSource].filter(Boolean));
  monitors.apply(monitorPlan(config, initialSources), true);

  // ── Agent Session Bus ────────────────────────────────────────────────
  // Voice service (voice-service-node) connects to the bus over HTTP+SSE
  // at ${VOICE_BUS_URL}/agent/inject and the bus dispatches turns into
  // the user's currently selected coding agent (Claude / Codex / OpenClaw).
  // See docs/voice-architecture.md for the full design.
  if (managedBootstrap || getEnvBool("PET_MANAGER_MANAGED_BRIDGE", false) || process.env.AGENT_BUS_DISABLED !== "1") {
    const busModule = tryLoadAgentSessionBus();
    if (!busModule) {
      throw new Error("agent-session-bus is required but could not be loaded");
    }
    const { createAgentSessionBus, createDefaultAdapters } = busModule;
    const busLog = (level, message, details) => log(level, `bus :: ${message}`, details);
    const adapters = createDefaultAdapters({ log: busLog, lazy: true });
    agentBus = createAgentSessionBus({
      capability,
      adapters,
      // DSH has authoritative live snapshots with epoch/revision. A slower
      // polling cache must never overlay a newer turn or plugin incarnation.
      followHealthProvider: () => monitors.health(),
      sessionStatusProvider: (agentId) => agentId === "deepseek-harness" ? [] : metricsTracker.sessionStatuses(agentId),
      sessionEventProvider: (agentId, options) => metricsTracker.waitForSessionEvents(agentId, options),
      log: busLog,
    });
    try {
      const port = await agentBus.start(transport);
      log("info", "agent-session-bus listening", {
        port,
        adapters: adapters.map((adapter) => adapter.agentId),
      });
    } catch (error) {
      log("error", "agent-session-bus failed to start", {
        error: String(error && error.message ? error.message : error),
      });
      agentBus = null;
      throw error;
    }
  } else {
    log("info", "agent-session-bus disabled", { reason: "AGENT_BUS_DISABLED=1" });
  }

  const capabilityPorts = { hookPort: server.port, busPort: agentBus?.port_() || null };
  let stopCapabilityWorker = () => {};
  if (managedBootstrap && (!transport || process.platform === "win32")) {
    // Desktop credentials arrived over its private pipe. External hooks still
    // require a verified descriptor, but their filesystem must not gate voice.
    stopCapabilityWorker = capability.publishInWorker(capabilityPorts, reason =>
      log("warn", "external bridge capability unavailable", { reason }));
  } else {
    capability.publish(capabilityPorts);
  }

  let shuttingDown = false;
  let parentWatchdog = { stop() {} };
  function shutdown(signal) {
    if (shuttingDown) return;
    shuttingDown = true;
    transport?.stop();
    stopCapabilityWorker();
    capability.clear();
    log("info", "shutdown requested", { signal });
    parentWatchdog.stop();
    stopWorkBuddyExitMonitor?.();
    queuedHardwareInputs.stop();
    if (agentBus) {
      Promise.resolve(agentBus.stop()).catch(() => {});
    }
    monitors.stop();
    server.stop();
    publisher.stop();
    setTimeout(() => process.exit(0), 50).unref?.();
  }

  process.on("SIGINT", () => shutdown("SIGINT"));
  process.on("SIGTERM", () => shutdown("SIGTERM"));
  parentWatchdog = startParentProcessWatchdog((parentPid) => {
    shutdown(`parent-exited:${parentPid}`);
  });

  if (transport) void transport.start(server, agentBus, shutdown);
  log("info", "bridge boot complete", {
    app: APP_NAME,
    version: APP_VERSION,
    codexMonitor: config.codex.enabled,
    claudeLogMonitor: config.claude.enabledLogMonitor,
    antigravityMonitor: config.antigravity.enabled,
    openclawEnabled: config.openclaw.enabled,
    mimocodeEnabled: config.mimocode.enabled,
    dshEnabled: config.dsh.enabled,
    workbuddyEnabled: config.workbuddy.enabled,
    agentBusEnabled: Boolean(agentBus),
  });
}

if (require.main === module) {
  main().catch((error) => {
    log("error", "bridge failed", {
      error: String(error && error.stack ? error.stack : error),
    });
    process.exit(1);
  });
}

module.exports = {
  antigravityMonitorEnabled,
  publishAntigravityState,
  LocalStatePublisher,
  writeSnapshotAtomicSync,
  HookHttpServer,
  startParentProcessWatchdog,
  mapClawdStateToStatus,
  mapCodexStateToStatus,
  normalizeStatus,
  resolveMockButtonInjectRequest,
  injectViaAgentBus,
  isAgentBusyState,
  createLatestHardwareInputQueue,
  buildClaudeHookDisplay,
  buildMiMoCodeHookDisplay,
  buildWorkBuddyHookDisplay,
  workBuddyInWindowsSession,
  reconcileWorkBuddyDesktopExit,
  publishClawdState,
  shouldPublishHookState,
  publishPermissionRequest,
  OpenClawStatusController,
  resolvePermissionDecision,
  permissionHookResponse,
};
