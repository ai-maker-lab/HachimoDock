"use strict";

const fs = require("node:fs");
const path = require("node:path");
const { miniMaxDataDir, miniMaxRuntimePaths } = require("./minimax-paths");
const { displayText } = require("../hooks/workbuddy-display");

// MiniMax-AI/minimax-code: packages/local-runtime-v2/src/infra/db/schema/{turn,sessions,messages}.ts
// and service/session-system/messages/history/{history-store,session-history-paths}.ts.
// Select no input, working directory, thinking, draft, tool payload or credential columns.
const TURNS = `
  SELECT t.turn_id AS turn, t.session_id AS session, t.status, t.accepted_at_ms AS started,
         t.completed_at_ms AS ended, s.updated_at_ms AS updated, s.created_at_ms AS created,
         s.history_relative_dir AS folder, substr(s.title,1,512) AS title,
         count(*) OVER (PARTITION BY t.session_id,t.accepted_at_ms) AS at_start,
         CASE WHEN ? AND t.status='accepted' AND length(trim(s.title)) BETWEEN 1 AND 512
           AND length(s.title)<=512 THEN NOT EXISTS (
             SELECT 1 FROM local_runtime_sessions other WHERE other.session_id<>s.session_id
             AND other.archived=0 AND other.visibility='visible' AND trim(other.title)=trim(s.title)
           ) END AS uniqueTitle
    FROM (SELECT rowid AS seq,turn_id,session_id,status,source,accepted_at_ms,completed_at_ms
            FROM local_runtime_turn_ingress ORDER BY rowid DESC LIMIT 96) AS t
    JOIN local_runtime_sessions s ON s.session_id=t.session_id
   WHERE t.source IN ('turn','send','dispatcher') AND s.archived=0 AND s.visibility='visible'
     AND s.session_kind IN ('conversation','task','unknown') AND nullif(s.parent_session_id,'') IS NULL
     AND EXISTS (SELECT 1 FROM local_runtime_message_rows m
       WHERE m.session_id=t.session_id AND m.turn_id=t.turn_id AND m.role='user'
         AND coalesce(m.source,'api') IN ('api','desktop'))
   ORDER BY t.accepted_at_ms DESC, t.seq DESC`;

// AskUser v2 blocks only on sync questions. Older requests can remain pending
// after the turn completed. Read timestamps only, never questions or answers.
function preparePendingQuestion(db) {
  const cols = new Set(db.prepare("PRAGMA table_info(questionnaire_requests)").all().map(c => c.name));
  if (!["session_id", "status", "created_at"].every(name => cols.has(name))) return;
  return db.prepare(`SELECT created_at FROM questionnaire_requests
    WHERE session_id=? AND status='pending' AND created_at BETWEEN ? AND ?
      ${cols.has("response_mode") ? "AND (response_mode IS NULL OR response_mode='sync')" : ""}
    ORDER BY created_at DESC LIMIT 1`);
}
// Some profiles have only the display projection, with no v2/sessions tree.
// Filter the most recent row *after* limiting to this turn. Never search past
// an internal/tool step for an older, apparently final answer.
const ANSWER = `
  WITH latest AS (
    SELECT CASE WHEN json_valid(data_json) THEN data_json END AS msg, source
      FROM local_runtime_message_rows WHERE session_id=? AND turn_id=? AND role='assistant'
     ORDER BY id DESC LIMIT 1
  ), visible AS (
    SELECT msg, coalesce(json_extract(msg,'$.finish_reason'),'') AS finish,
           coalesce(json_extract(msg,'$.msg_content_source'),'') AS origin,
           coalesce(json_array_length(msg,'$.tool_calls'),0) AS calls
      FROM latest
     WHERE coalesce(source,'api') IN ('api','desktop')
       AND coalesce(json_extract(msg,'$.kind'),'')=''
       AND coalesce(json_extract(msg,'$.displayKind'),'')=''
       AND coalesce(json_extract(msg,'$.hidden'),0)=0
       AND coalesce(json_extract(msg,'$.synthetic'),0)=0
  )
  SELECT calls>0 OR finish='tool_calls' AS tools,
         CASE WHEN calls=0 AND finish NOT IN ('tool_calls','error','aborted')
           AND origin IN ('','send_to_user') AND json_type(msg,'$.msg_content')='text'
           AND (? OR origin='send_to_user' OR finish IN ('stop','length'))
           THEN substr(json_extract(msg,'$.msg_content'),1,24000) END AS text
    FROM visible`;
const ACTIVE_MS = 5 * 60_000;
const HEARTBEAT_MS = 20_000;
const CHECK_MS = 10_000;
const MAX_BYTES = 256 * 1024;
// Keep session IDs identical to the desktop lease and the P4's 128-byte
// NUL-terminated slot. "auto" is reserved for the follow selector.
const SESSION = /^(?!auto$)[a-zA-Z0-9_.:-]{1,127}$/;
const ARTIFACT = /^\d{4}\/\d{2}\/\d{2}\/\d\d-\d\d-\d\d-\d{3}-session_([\w-]{1,180})\/messages\.jsonl$/;

function canonicalFile(row) {
  const id = Buffer.from(row.session).toString("base64url");
  if (row.folder) return row.folder + "/messages.jsonl";
  if (!Number.isSafeInteger(row.created) || row.created < 0 || row.created > 8.64e15) return "";
  const stamp = new Date(row.created).toISOString();
  return stamp.slice(0, 10).replaceAll("-", "/") + "/" + stamp.slice(11, -1).replace(/[:.]/g, "-")
    + "-session_" + id + "/messages.jsonl";
}

function plainDirectory(dir) {
  return fs.lstatSync(dir, { throwIfNoEntry: false })?.isDirectory();
}

// Only the last complete canonical record of this exact turn is eligible.
// Never look backwards for a more attractive answer in a previous step.
function readArtifact(root, relative, expected) {
  const match = ARTIFACT.exec(relative);
  if (!match) return;
  const session = Buffer.from(match[1], "base64url").toString();
  if (!SESSION.test(session) || Buffer.from(session).toString("base64url") !== match[1]
      || (expected && expected.session !== session)) return;
  let fd;
  try {
    let dir = root;
    if (!plainDirectory(dir)) return;
    for (const part of relative.split("/").slice(0, -1)) {
      dir = path.join(dir, part);
      if (!plainDirectory(dir)) return;
    }
    const file = path.join(dir, "messages.jsonl");
    if (!fs.lstatSync(file, { throwIfNoEntry: false })?.isFile()) return;
    fd = fs.openSync(file, fs.constants.O_RDONLY | (fs.constants.O_NOFOLLOW || 0));
    const stat = fs.fstatSync(fd);
    if (!stat.isFile() || stat.nlink !== 1 || !stat.size) return;
    const bytes = Buffer.allocUnsafe(Math.min(stat.size, MAX_BYTES));
    if (fs.readSync(fd, bytes, 0, bytes.length, stat.size - bytes.length) !== bytes.length) return;
    const lines = bytes.toString("utf8").split("\n");
    if (bytes.length < stat.size) lines.shift();
    if (lines.pop()?.trim()) return; // Incomplete write.
    while (lines.length && !lines.at(-1).trim()) lines.pop();
    if (!lines.length) return;
    const last = JSON.parse(lines.at(-1));
    const turn = last.turn_id;
    const msg = last.message;
    if (typeof turn !== "string" || !turn || turn.length > 180 || typeof last.message_id !== "string" || !last.message_id
        || (expected && expected.turn !== turn) || !Number.isSafeInteger(msg?.timestamp)) return;
    // A missing projection cannot establish visibility. Only an explicitly
    // user-authored turn in this bounded tail may qualify in file-only mode.
    if (!expected) {
      let found = false;
      for (let i = lines.length - 1; i >= 0; i--) {
        const row = JSON.parse(lines[i]);
        if (row.turn_id !== turn || row.parent_session_id || row.message?.parentSessionId
          || row.message?.hidden || row.message?.synthetic) break;
        if (row.message?.role !== "user") continue;
        const source = row.message.source ?? row.source;
        const range = row.message.canonicalTextRange;
        found = source === "api" || source === "desktop" || (!source
          && Number.isSafeInteger(range?.startOffset) && Number.isSafeInteger(range?.endOffset)
          && range.startOffset >= 0 && range.endOffset > range.startOffset);
        break;
      }
      if (!found) return;
    }
    const record = { session, turn, updated: msg.timestamp };
    if (msg.role === "user") return { ...record, state: "working", text: "正在思考" };
    if (msg.role === "toolResult") {
      if (!msg.hidden && !msg.synthetic && msg.details?.waiting_for_user === true) {
        return { ...record, state: "waiting_user", text: "等待确认" };
      }
      return { ...record, state: "working", text: "正在处理工具结果" };
    }
    if (msg.role !== "assistant" || msg.hidden || msg.synthetic || msg.kind || msg.displayKind) return;
    if (msg.stopReason === "aborted") return { ...record, state: "idle", text: "已取消" };
    if (msg.stopReason === "error") return { ...record, state: "error", text: "执行失败" };
    const blocks = Array.isArray(msg.content) ? msg.content : [];
    if (msg.stopReason === "toolUse" || blocks.some(block => block?.type === "toolCall")) {
      return { ...record, state: "working", text: "正在使用工具" };
    }
    if (!["stop", "length"].includes(msg.stopReason)) return;
    const text = displayText(blocks.filter(block => block?.type === "text" && typeof block.text === "string"
      && !block.hidden && !block.synthetic).map(block => block.text).join("\n"));
    return { ...record, state: "done", text };
  } catch { /* Rotated or unsupported artifacts are not responses. */ }
  finally { if (fd !== undefined) fs.closeSync(fd); }
}

function startMiniMaxMonitor({ enabled, onState, dataDir = miniMaxDataDir(), onUnavailable = () => {}, watch = fs.watch,
  canDisplayReply = () => false, openStream }) {
  if (!enabled || !dataDir) return { stop() {} };
  const { root, sqlite, sessions, file } = miniMaxRuntimePaths(dataDir);
  const started = Date.now();
  const reported = new Map();
  const changes = new Set();
  const stream = (openStream || (process.platform === "win32" && dataDir === miniMaxDataDir()))
    ? require("./minimax-chat-monitor").createMiniMaxStream(canDisplayReply, () => schedule(30), openStream)
    : null;
  let db, identity, query, answer, pendingQuestion, version, generation, watcher, watched, timer, interval;
  let stopped = false, warned = false;
  let recent = [];

  function publish(row, state, text, now) {
    const previous = reported.get(row.session);
    const same = previous?.turn === row.turn;
    if (same && previous.terminal) return;
    const title = displayText(row.title, 60) || "MiniMax Code";
    if (same && previous.state === state && previous.text === text && previous.title === title
        && now - previous.sent < HEARTBEAT_MS) {
      previous.updated = Math.max(previous.updated, row.updated);
      previous.settled = row.status === "completed";
      return;
    }
    const terminal = state !== "working" && state !== "speaking" && state !== "waiting_user";
    onState({ agent_id: "minimax", state, event: !same && !terminal ? "session.pre" : "minimax." + state,
      session_id: row.session, session_title: title, display_content: text });
    reported.set(row.session, { turn: row.turn, state, terminal, text, sent: now,
      updated: row.updated, title, settled: row.status === "completed" });
    if (reported.size > 128) reported.delete(reported.keys().next().value);
  }

  function project(now) {
    const revision = version.get().data_version;
    if (generation !== revision) {
      // Cap distinct sessions, not turns. A busy conversation must not hide
      // another active session from the device switcher.
      const seen = new Set();
      recent = [];
      // Only a Windows chat reader needs to check titles across other sessions.
      for (const row of query.all(stream ? 1 : 0)) {
        if (typeof row.session !== "string" || !SESSION.test(row.session) || seen.has(row.session) || !row.turn) continue;
        seen.add(row.session);
        if (pendingQuestion && (row.status === "accepted" || row.status === "completed")) {
          const end = row.status === "completed" ? row.ended : now;
          // No turn ID on questionnaire rows. Never guess between coincident starts.
          if (row.at_start === 1 && Number.isSafeInteger(row.started) && Number.isSafeInteger(end)
              && end >= now - ACTIVE_MS && end <= now + 5000) {
            row.pending = pendingQuestion.get(row.session, row.started, end)?.created_at;
          }
        }
        recent.push(row);
        if (recent.length >= 32) break;
      }
      generation = revision;
    }
    const active = [];
    for (const row of recent) {
      const previous = reported.get(row.session);
      if (previous?.turn === row.turn && previous.terminal) continue;
      if (row.pending >= now - ACTIVE_MS) {
        publish({ ...row, updated: Math.max(row.updated, row.pending) }, "waiting_user", "等待确认", now);
        continue;
      }
      if (row.pending) continue; // An expired question is not a completion.
      if (row.status === "completed" && previous?.turn === row.turn && previous.settled && previous.state === "waiting_user") {
        // An answered/dismissed question from a settled turn isn't a new reply.
        publish(row, "idle", "等待任务", now);
        continue;
      }
      if (row.status !== "accepted" && !(row.ended >= started)) continue;
      if (row.status === "failed") publish(row, "error", "执行失败", now);
      else if (row.status === "aborted") publish(row, "idle", "已取消", now);
      else if (row.status === "accepted" || row.status === "completed") {
        const artifact = readArtifact(sessions, canonicalFile(row), row);
        const completed = row.status === "completed";
        if (!pendingQuestion && artifact?.state === "waiting_user" && artifact.updated >= now - ACTIVE_MS) {
          publish({ ...row, updated: Math.max(row.updated, artifact.updated) }, artifact.state, artifact.text, now);
          continue;
        }
        const reply = artifact?.state === "done" ? artifact.text : "";
        const projected = !reply && (completed || !artifact || artifact.state === "working")
          ? answer.get(row.session, row.turn, completed ? 1 : 0) : undefined;
        const preview = reply || displayText(projected?.text);
        if (row.status === "accepted") {
          // MiniMax leaves sessions.updated_at_ms unchanged during long
          // runs. Same-turn tool receipts and visible output are activity.
          const live = row.uniqueTitle && stream?.preview(row);
          const updated = Math.max(row.updated, live?.at || 0,
            artifact?.updated <= now + 5000 ? artifact.updated : 0);
          if (updated < now - ACTIVE_MS) continue;
          if (!preview) active.push(row);
          const content = preview || live?.text;
          publish({ ...row, updated }, content ? "speaking" : "working", content ||
            (artifact?.state === "working" && artifact.text) ||
            (projected?.tools ? "正在使用工具" : "正在思考"), now);
        } else {
          // Receipts and final content may commit separately. Don't replay an earlier answer.
          if (!preview && now - row.ended < 1500) { schedule(350); continue; }
          publish(row, "done", preview || "已完成", now);
        }
      }
    }
    stream?.sync(active, now);
  }

  function closeDatabase() {
    stream?.stop();
    db?.close();
    db = identity = generation = pendingQuestion = undefined;
    recent = [];
  }

  function schedule(ms = 110) {
    if (stopped || timer) return;
    timer = setTimeout(() => { timer = undefined; refresh(); }, ms);
    timer.unref();
  }

  function subscribe(target) {
    if (watched === target) return;
    watcher?.close();
    watched = undefined;
    if (!target) return;
    const current = watch(target, { persistent: false, recursive: target === sessions }, (event, filename) => {
      if (stopped || watcher !== current) return;
      if (target === sessions) {
        const relative = String(filename || "").replaceAll("\\", "/");
        if (!ARTIFACT.test(relative) || changes.size >= 32) return;
        changes.add(relative);
      } else if (event === "rename") {
        current.close();
        watched = undefined;
      }
      schedule();
    });
    watcher = current;
    watched = target;
    // A commit made in the same event-loop turn as fs.watch() can precede
    // activation of the native file watch. Recheck data_version once after
    // subscribing, including when the WAL is replaced.
    if (target !== sessions) schedule();
    current.on("error", () => {
      if (watcher === current) { current.close(); watched = undefined; }
    });
  }

  function refresh() {
    if (stopped) return;
    const now = Date.now();
    try {
      const exists = plainDirectory(root);
      const stat = exists && plainDirectory(sqlite) ? fs.lstatSync(file, { throwIfNoEntry: false }) : undefined;
      if (stat?.isFile()) {
        const key = stat.dev + ":" + stat.ino;
        if (key !== identity) {
          closeDatabase();
          const { DatabaseSync } = require("node:sqlite");
          db = new DatabaseSync(file, { readOnly: true });
          db.exec("PRAGMA busy_timeout=20; PRAGMA query_only=ON; PRAGMA trusted_schema=OFF");
          query = db.prepare(TURNS);
          answer = db.prepare(ANSWER);
          pendingQuestion = preparePendingQuestion(db);
          version = db.prepare("PRAGMA data_version");
          identity = key;
        }
        changes.clear();
        // On macOS watching the directory misses in-place writes to an
        // already open WAL. Watch its inode, then rebind after rotation.
        try {
          subscribe(fs.lstatSync(file + "-wal", { throwIfNoEntry: false })?.isFile() ? file + "-wal" : file);
        } catch { /* The periodic read remains available while a watch cannot be bound. */ }
        project(now);
      } else {
        closeDatabase();
        subscribe(exists && plainDirectory(sessions) ? sessions : undefined);
        for (const relative of changes) {
          const row = readArtifact(sessions, relative);
          if (!row || row.updated < started || row.updated > now + 5000) continue;
          if ((reported.get(row.session)?.updated || 0) > row.updated) continue;
          publish(row, row.state, row.text || "已完成", now);
        }
        changes.clear();
      }
      warned = false;
    } catch {
      closeDatabase();
      if (!warned) onUnavailable();
      warned = true;
    }
    for (const [session, row] of reported) {
      if (!row.terminal && row.updated < now - ACTIVE_MS) {
        publish({ ...row, session }, "idle", "等待任务", now);
        // A quiet period is not a terminal receipt. An eventual same-turn
        // completion after a long tool run must still be accepted.
        reported.delete(session);
      }
    }
  }

  refresh();
  // The Windows WAL watch can miss in-place commits. Poll its inexpensive
  // revision counter until the next full check rather than rereading files.
  let lastCheck = Date.now();
  interval = setInterval(() => {
    if (stream && db && Date.now() - lastCheck < CHECK_MS) {
      try { if (generation === version.get().data_version) return; } catch { /* reopen below */ }
    }
    lastCheck = Date.now();
    refresh();
  }, stream ? 600 : CHECK_MS);
  interval.unref();
  return { stop() {
    stopped = true;
    clearInterval(interval);
    clearTimeout(timer);
    watcher?.close();
    changes.clear();
    reported.clear();
    closeDatabase();
  } };
}

module.exports = { startMiniMaxMonitor, readArtifact };
