"use strict";

const { existsSync, statSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const pollIntervalMs = 900;
const recentSessionSeconds = 300;

function databasePath() {
  return path.join(process.env.HERMES_HOME || path.join(os.homedir(), ".hermes"), "state.db");
}

// Cache prepared queries for each schema revision. Older Hermes databases
// may lack activity tables or JSON columns; their basic states still work.
const readers = new WeakMap();

function stateReader(db) {
  const version = db.prepare("PRAGMA schema_version").get().schema_version;
  const cached = readers.get(db);
  if (cached?.version === version) return cached;
  const optional = sql => {
    try { return db.prepare(sql); }
    catch (error) {
      if (/no such (table|column)/i.test(error.message)) return null;
      throw error;
    }
  };
  const columns = new Set(db.prepare("PRAGMA table_info(messages)").all().map(row => row.name));
  const toolFailure = columns.has("content") ? `CASE WHEN recent.role = 'tool' AND length(CAST(recent.content AS BLOB)) <= 262144 AND json_valid(recent.content)
    THEN json_extract(recent.content, '$.is_error') = 1
      OR COALESCE(json_extract(recent.content, '$.error') NOT IN (0, '', 'null'), 0)
      OR (json_type(recent.content, '$.exit_code') = 'integer' AND json_extract(recent.content, '$.exit_code') != 0)
    ELSE 0 END` : "0";
  const reader = {
    version,
    recent: db.prepare(`SELECT recent.session_id, recent.role, recent.finish_reason, recent.timestamp, sessions.ended_at,
      ${columns.has("_compressed_summary") ? "recent._compressed_summary = 1" : "0"} AS compacted,
      ${toolFailure} AS failed,
      ${columns.has("content") ? "length(recent.content) > 0" : "0"} AS has_text
      FROM messages recent JOIN sessions ON sessions.id = recent.session_id
      WHERE recent.role IN ('user','assistant','tool','_compressed_summary') ORDER BY recent.id DESC LIMIT 1`),
    clarify: optional(`SELECT 1 FROM messages m, json_each(CASE WHEN json_valid(m.tool_calls) THEN m.tool_calls ELSE '[]' END) c
      WHERE m.session_id = ? AND m.role = 'assistant' AND c.type = 'object'
      AND json_extract(c.value,'$.function.name') = 'clarify' AND json_extract(c.value,'$.id') IS NOT NULL
      AND m.id >= COALESCE((SELECT MAX(id) FROM messages WHERE session_id=m.session_id AND role='user'),0)
      AND NOT EXISTS (SELECT 1 FROM messages r WHERE r.session_id=m.session_id AND r.role='tool'
        AND r.id>m.id AND r.tool_call_id=json_extract(c.value,'$.id')) LIMIT 1`),
    delegation: optional("SELECT 1 FROM async_delegations WHERE origin_session=? AND completed_at IS NULL AND state NOT IN ('completed','error','failed','cancelled') LIMIT 1"),
    compression: optional("SELECT 1 FROM compression_locks WHERE session_id=? AND (expires_at IS NULL OR expires_at>?) LIMIT 1"),
    worker: optional("SELECT 1 FROM worker_executions WHERE session_id=? AND status NOT IN ('completed','failed','cancelled','error') LIMIT 1"),
  };
  readers.set(db, reader);
  return reader;
}

function readState(db, now) {
  const query = stateReader(db);
  const row = query.recent.get();
  if (!row?.session_id || !Number.isFinite(row.timestamp)) return null;
  const sessionId = row.session_id;
  const result = (state, event) => ({state, event, sessionId});
  const recent = now - row.timestamp <= recentSessionSeconds;
  if (row.failed && recent) return result("error", "hermes_tool_failed");
  if (row.ended_at != null && row.ended_at >= row.timestamp)
    return recent ? result("sleeping", "hermes_session_ended") : null;
  if (query.clarify?.get(sessionId)) return result("notification", "hermes_clarify");
  if (query.delegation?.get(sessionId)) return result("juggling", "hermes_delegation");
  if (query.compression?.get(sessionId, now)) return result("sweeping", "hermes_compression");
  if (query.worker?.get(sessionId)) return result("carrying", "hermes_worker");
  if (!recent) return null;
  if (row.compacted || row.role === "_compressed_summary") return result("sweeping", "hermes_compression");
  if (row.role === "assistant") {
    if (["tool_calls","function_call"].includes(row.finish_reason)) return result("thinking", "hermes_dispatch");
    if (!row.finish_reason && row.has_text) return result("speaking", "hermes_reply");
    if (["stop","length"].includes(row.finish_reason)) return result("attention", "hermes_assistant");
    return result("idle", "hermes_idle");
  }
  return result("working", "hermes_" + row.role);
}

function startHermesMonitor({ onState, filename = databasePath(), onUnavailable = () => {} }) {
  const { DatabaseSync } = require("node:sqlite");
  let db;
  let identity = "";
  let last = null;
  let lastReport = 0;
  let warned = false;
  function poll() {
    try {
      if (!existsSync(filename)) {
        db?.close();
        db = null;
        return;
      }
      const file = statSync(filename);
      if (!file.isFile()) return;
      const currentIdentity = `${file.dev}:${file.ino}`;
      if (db && identity !== currentIdentity) {
        db.close();
        db = null;
      }
      if (!db) {
        db = new DatabaseSync(filename, { readOnly: true, timeout: 500 });
        db.exec("PRAGMA busy_timeout=500");
        identity = currentIdentity;
      }
      const now = Date.now() / 1000;
      const state = readState(db, now);
      if (!state && !last) return;
      const next = state || { state: "idle", event: "hermes_idle", sessionId: last.sessionId };
      const changed = !last || next.state !== last.state || next.event !== last.event || next.sessionId !== last.sessionId;
      if (changed || (state && now - lastReport >= 25)) {
        onState({
          agent_id: "hermes",
          state: next.state,
          event: next.event,
          session_id: next.sessionId,
          session_title: "Hermes Agent",
          session_title_explicit: false,
          headless: true,
        });
        last = state ? next : null;
        lastReport = now;
      }
      warned = false;
    } catch {
      if (!warned) onUnavailable();
      warned = true;
    }
  }
  poll();
  const timer = setInterval(poll, pollIntervalMs);
  timer.unref();
  return { stop() { clearInterval(timer); db?.close(); db = null; } };
}

module.exports = { databasePath, readState, startHermesMonitor };
