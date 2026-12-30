"use strict";

const { statSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { displayText } = require("../hooks/workbuddy-display");

const ACTIVE_POLL_MS = 250;
const IDLE_POLL_MS = 1000;
// A short turn still needs to survive the device forwarder's 800 ms poll.
const PHASE_MS = 1000;
const HEARTBEAT_MS = 20000;
const FINAL_GRACE_MS = 2000;
const RECENT_MS = 5 * 60 * 1000;

function databasePath(env = process.env) {
  const home = env.HOME || env.USERPROFILE || os.homedir();
  const data = env.MIMOCODE_HOME
    ? path.join(env.MIMOCODE_HOME, "data")
    : env.XDG_DATA_HOME || path.join(home, ".local", "share");
  return path.join(data, "mimocode", "mimocode.db");
}

// The default lifecycle monitor returns metadata only. Only a followed
// Desktop session can opt into a separate, bounded display query.
const READ_TURNS = `
  SELECT i.id, i.receiver_session_id AS sessionId, i.state, i.outcome, i.time_updated AS updatedAt,
    CASE WHEN ? THEN 0 ELSE EXISTS (
      SELECT 1 FROM message AS m
      JOIN part AS p ON p.message_id = m.id
      WHERE m.session_id = i.receiver_session_id AND m.time_created >= i.created_at - 1000
        AND json_valid(m.data) AND json_valid(p.data)
        AND json_extract(m.data, '$.role') = 'assistant'
        AND json_extract(m.data, '$.parentID') = i.input_message_id
        AND json_extract(p.data, '$.type') = 'text'
        AND NOT coalesce(json_extract(p.data, '$.ignored'), 0)
        AND NOT coalesce(json_extract(p.data, '$.synthetic'), 0)
        AND length(trim(json_extract(p.data, '$.text'))) > 0
    ) END AS hasReply
  FROM inbox AS i JOIN session AS s ON s.id = i.receiver_session_id
  WHERE i.type = 'user' AND i.receiver_actor_id = 'main' AND s.version GLOB 'desktop-*'
    AND i.time_updated >= ? AND (i.state <> 'settled' OR i.time_updated >= ?)
  ORDER BY i.created_at DESC, i.id DESC LIMIT 32
`;

// delivery_message_id can point to the first tool call. Select the latest
// assistant message for this input before looking at any of its parts.
function prepareTurnDisplay(db, terminal) {
  const columns = new Set(db.prepare("PRAGMA table_info(part)").all().map(row => row.name));
  const sameSession = columns.has("session_id") ? "AND p.session_id = reply.session_id" : "";
  const direction = terminal ? "ASC" : "DESC";
  const order = columns.has("time_created") && columns.has("id")
    ? `p.time_created ${direction}, p.id ${direction}` : `p.rowid ${direction}`;
  const query = db.prepare(`
    WITH reply AS (
      SELECT m.id, m.session_id, json_extract(m.data, '$.finish') AS finish,
             json_extract(m.data, '$.error') AS error
      FROM inbox AS i JOIN session AS s ON s.id = i.receiver_session_id
      JOIN message AS m ON m.session_id = i.receiver_session_id
      WHERE i.id = ? AND i.receiver_session_id = ? AND i.receiver_actor_id = 'main'
        AND i.type = 'user' AND ${terminal ? "i.state = 'settled' AND i.outcome = 'success'" : "i.state <> 'settled'"}
        AND s.version GLOB 'desktop-*' AND m.time_created >= i.created_at - 1000
        AND json_valid(m.data) AND json_extract(m.data, '$.role') = 'assistant'
        AND json_extract(m.data, '$.parentID') = i.input_message_id
      ORDER BY m.time_created DESC, m.id DESC LIMIT 1
    )
    SELECT reply.finish, json_extract(p.data, '$.type') AS kind,
      CASE WHEN json_extract(p.data, '$.type') = 'text' AND json_type(p.data, '$.text') = 'text'
        THEN substr(json_extract(p.data, '$.text'), 1, 4096) END AS text,
      CASE WHEN json_extract(p.data, '$.type') = 'tool'
        THEN lower(substr(json_extract(p.data, '$.tool'), 1, 80)) END AS tool
    FROM reply JOIN part AS p ON p.message_id = reply.id ${sameSession}
    WHERE reply.error IS NULL AND json_valid(p.data)
      AND ${terminal ? "coalesce(reply.finish, 'stop') IN ('stop','end_turn','length') AND json_extract(p.data, '$.type') = 'text'"
        : "json_extract(p.data, '$.type') IN ('text','tool')"}
      AND NOT coalesce(json_extract(p.data, '$.ignored'), 0)
      AND NOT coalesce(json_extract(p.data, '$.synthetic'), 0)
    ORDER BY ${order} LIMIT 8
  `);
  return turn => {
    const parts = query.all(turn.id, turn.sessionId);
    const latest = parts[0];
    if (!terminal) parts.reverse();
    const prose = parts.filter(part => part.text).map(part => part.text).join("\n");
    if (terminal) {
      const preview = displayText(prose, 320);
      // The hook caps UTF-16 units. Don't split an emoji.
      return preview.length <= 320 ? preview : preview.slice(0, 319).replace(/[\uD800-\uDBFF]$/, "") + "…";
    }
    const runningTool = latest?.kind === "tool" || latest?.finish === "tool-calls";
    // Sanitize before selecting the moving window, so a cropped opening tag
    // or secret prefix cannot expose its contents on the device.
    const visible = Array.from(displayText(prose, 24000));
    const preview = visible.length > 110 ? "…" + visible.slice(-109).join("") : visible.join("");
    return {
      state: preview && !runningTool ? "speaking" : "working",
      preview: preview || (runningTool ? toolAction(latest.tool) : "正在思考"),
    };
  };
}

// Never put raw tool names, arguments, results or reasoning into a bubble.
function toolAction(tool) {
  if (/search|glob|grep|webfetch|browser/.test(tool)) return "正在搜索资料";
  if (/edit|patch|write_file|^write$/.test(tool)) return "正在修改代码";
  if (/read|resource|^list$/.test(tool)) return "正在读取资料";
  if (/bash|shell|exec|command/.test(tool)) return "正在运行命令";
  if (/image/.test(tool)) return "正在查看图片";
  if (/^task$|todowrite/.test(tool)) return "正在处理子任务";
  return "正在执行工具";
}

function prepareFinalReply(db) {
  return prepareTurnDisplay(db, true);
}

function startMimoDesktopMonitor({
  onState, filename = databasePath(), onUnavailable = () => {}, canDisplayReply = () => false,
}) {
  const { DatabaseSync } = require("node:sqlite");
  let db;
  let identity;
  let readTurns;
  let readReply;
  let readActive;
  let readVersion;
  let lastVersion;
  let lastFollowed;
  let rows = [];
  let expiresAt = 0;
  let timer;
  let stopped = false;
  let warned = false;
  let startedAt = Date.now();
  const reported = new Map();

  function close() {
    db?.close();
    db = null;
    readTurns = null;
    readActive = null;
    readReply = null;
    readVersion = null;
    lastVersion = undefined;
    rows = [];
  }

  function poll() {
    try {
      const file = statSync(filename, { throwIfNoEntry: false });
      if (!file?.isFile()) {
        if (db) {
          close();
          reported.clear();
          startedAt = Date.now();
        }
        return;
      }
      const currentIdentity = `${file.dev}:${file.ino}`;
      if (identity !== undefined && identity !== currentIdentity) {
        close();
        reported.clear();
        startedAt = Date.now();
      }
      if (!db) {
        db = new DatabaseSync(filename, { readOnly: true });
        db.exec("PRAGMA busy_timeout=25");
        identity = currentIdentity;
      }
      readTurns ??= db.prepare(READ_TURNS);

      const now = Date.now();
      readVersion ??= db.prepare("PRAGMA data_version");
      const version = readVersion.get().data_version;
      const followed = Boolean(canDisplayReply());
      if (version !== lastVersion || now >= expiresAt || followed !== lastFollowed) {
        // A followed turn reads just its current step below. Skip the more
        // expensive historical EXISTS scan used by metadata-only clients.
        rows = readTurns.all(Number(followed), now - RECENT_MS, startedAt);
        lastFollowed = followed;
        lastVersion = version;
        expiresAt = rows.reduce((earliest, row) =>
          Math.min(earliest, Number(row.updatedAt) + RECENT_MS + 1), Infinity);
      }
      const seenSessions = new Set();
      for (const turn of rows) {
        if (seenSessions.has(turn.sessionId)) continue;
        seenSessions.add(turn.sessionId);
        const previous = reported.get(turn.sessionId);
        if (previous?.id === turn.id && previous.terminal) continue;

        const sameTurn = previous?.id === turn.id;
        let checkedVersion;
        let state = "working";
        let preview = "";
        if (followed && turn.state !== "settled") {
          if (sameTurn && previous.checkedVersion === version) {
            state = previous.state;
            preview = previous.preview;
            checkedVersion = version;
          } else {
            preview = "正在思考";
            try {
              readActive ??= prepareTurnDisplay(db, false);
              ({ state, preview } = readActive(turn));
              checkedVersion = version;
            } catch {
              readActive = null;
            }
          }
        } else if (followed && !sameTurn) {
          // Reset a previous terminal session before a fast new turn's answer.
          preview = "正在思考";
        } else if (sameTurn) {
          if (!followed && now - previous.since < PHASE_MS) continue;
          if (turn.hasReply) state = "speaking";
          if (turn.state === "settled" && (followed || !turn.hasReply || previous.state === "speaking")) {
            state = turn.outcome === "success" ? "done"
              : turn.outcome === "assistant_error" ? "error" : "idle";
          }
        }
        if (state === "done" && followed) {
          // The inbox and answer can commit separately. Emit a single done,
          // never substituting an earlier tool update for a missing answer.
          if (previous.finalVersion !== version) {
            try {
              readReply ??= prepareFinalReply(db);
              preview = readReply(turn);
              previous.finalVersion = version;
            } catch {
              readReply = null;
            }
          }
          previous.replyDeadline ??= now + FINAL_GRACE_MS;
          if (!preview && now < previous.replyDeadline) continue;
        }
        if (sameTurn && state === previous.state && preview === previous.preview
            && now - previous.sentAt < HEARTBEAT_MS) {
          previous.checkedVersion = checkedVersion;
          continue;
        }

        onState({
          agent_id: "mimocode",
          state,
          event: sameTurn ? `mimo-desktop.${state}` : "session.pre",
          session_id: turn.sessionId,
          display_title: "MiMo Desktop",
          ...(preview ? { display_content: preview } : {}),
        });
        reported.set(turn.sessionId, {
          id: turn.id,
          state, preview, checkedVersion,
          since: sameTurn && state === previous.state ? previous.since : now,
          sentAt: now,
          terminal: state === "done" || state === "error" || state === "idle",
        });
      }
      for (const sessionId of reported.keys()) {
        if (!seenSessions.has(sessionId)) reported.delete(sessionId);
      }
      warned = false;
    } catch {
      if (!warned) onUnavailable();
      warned = true;
    }
  }

  function tick() {
    poll();
    if (stopped) return;
    const active = Array.from(reported.values()).some(turn => !turn.terminal);
    timer = setTimeout(tick, active ? ACTIVE_POLL_MS : IDLE_POLL_MS);
    timer.unref();
  }
  tick();
  return { stop() { stopped = true; clearTimeout(timer); close(); } };
}

module.exports = { databasePath, startMimoDesktopMonitor, prepareFinalReply };
