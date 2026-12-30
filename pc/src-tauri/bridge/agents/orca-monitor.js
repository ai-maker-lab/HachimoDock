"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createHash } = require("node:crypto");
const { displayText } = require("../hooks/workbuddy-display");

const ACTIVE_MS = 5 * 60_000;
const LINGER_MS = 60_000;
const HEARTBEAT_MS = 20_000;
const CHAT = "agent-session-domain.db";

function orcaDataDir(env = process.env, platform = process.platform) {
  const win = platform === "win32";
  const paths = win ? path.win32 : path.posix;
  const home = (win ? env.USERPROFILE : env.HOME) || os.homedir();
  const base = win ? env.APPDATA || paths.join(home, "AppData", "Roaming")
    : platform === "darwin" ? paths.join(home, "Library", "Application Support")
    : platform === "linux" ? env.XDG_CONFIG_HOME || paths.join(home, ".config") : "";
  if (!paths.isAbsolute(base) || (win && paths.parse(base).root.length <= 1)) return null;
  return paths.join(base, "orca");
}

function orcaLocations(env = process.env, platform = process.platform) {
  const root = orcaDataDir(env, platform);
  const paths = platform === "win32" ? path.win32 : path.posix;
  const candidates = root ? [paths.join(root, CHAT)] : [];
  if (platform === "darwin") {
    candidates.push("/Applications/Orca.app", paths.join(env.HOME || os.homedir(), "Applications", "Orca.app"));
  } else if (platform === "win32") {
    for (const base of [env.LOCALAPPDATA && paths.join(env.LOCALAPPDATA, "Programs"), env.ProgramFiles]) {
      if (base && paths.isAbsolute(base)) candidates.push(paths.join(base, "Orca", "Orca.exe"));
    }
  }
  return candidates;
}

// Orca 1.4 Desktop. Take one root turn per *open* chat in its current epoch.
// Look up its own user opener by ID without selecting the user's prompt. The
// newest visible step determines whether a final answer may be displayed.
const CHATS = `
  WITH opened AS (
    SELECT s.session_id,s.epoch,s.last_activity_at
    FROM (SELECT DISTINCT session_id FROM agent_session_tabs) a
    JOIN journal_chat_state s ON a.session_id=s.session_id
    WHERE s.last_activity_at BETWEEN ? AND ?
    ORDER BY s.last_activity_at DESC LIMIT 32
  )
  SELECT s.session_id AS id,s.epoch,t.item_id AS turn,s.last_activity_at AS updated,
    t.lifecycle_state AS state,t.turn_completed_at AS ended,
    json_extract(t.payload_json,'$.body.outcome') AS outcome,
    CASE WHEN json_valid(r.record_json) THEN substr(json_extract(r.record_json,'$.conversationName'),1,512) END AS title,
    EXISTS (SELECT 1 FROM journal_items w
      WHERE w.session_id=s.session_id AND w.epoch=s.epoch AND w.hidden=0 AND w.root=1 AND w.subagent_row=0
        AND w.turn_item_id=t.item_id AND w.kind IN ('approval','question') AND w.lifecycle_state='pending') AS pending,
    i.kind AS step,i.lifecycle_state AS progress,i.assistant_prose AS prose,
    CASE WHEN t.lifecycle_state='completed' AND t.turn_completed_at>=?
        AND json_extract(t.payload_json,'$.body.outcome')='success'
        AND i.kind='message' AND i.message_role='assistant' AND i.assistant_prose=1 AND i.command_entry=0
        AND length(CAST(i.payload_json AS BLOB))<=262144 AND json_valid(i.payload_json)
      THEN CASE WHEN json_extract(i.payload_json,'$.body.role')='assistant'
        AND coalesce(json_extract(i.payload_json,'$.body.hidden'),0)=0
        AND coalesce(json_extract(i.payload_json,'$.body.synthetic'),0)=0
        AND json_type(i.payload_json,'$.body.blocks')='array'
        AND coalesce(json_extract(i.payload_json,'$.body.internal'),0)=0
        THEN (SELECT group_concat(substr(json_extract(b.value,'$.text'),1,24000),' ')
              FROM json_each(i.payload_json,'$.body.blocks') b
              WHERE b.type='object' AND json_extract(b.value,'$.type')='text'
                AND json_type(b.value,'$.text')='text' AND coalesce(json_extract(b.value,'$.hidden'),0)=0
                AND coalesce(json_extract(b.value,'$.internal'),0)=0)
      END END AS reply
  FROM opened s
  JOIN agent_session_records r ON r.session_id=s.session_id
  JOIN journal_items t ON t.session_id=s.session_id AND t.epoch=s.epoch AND t.item_id=(
    SELECT m.item_id FROM journal_items m WHERE m.session_id=s.session_id AND m.epoch=s.epoch
      AND m.turn_marker=1 AND m.hidden=0 AND m.root=1 AND m.subagent_row=0
    ORDER BY m.sequence DESC,m.sequence_index DESC,m.ordinal DESC LIMIT 1)
  LEFT JOIN journal_items i ON i.session_id=s.session_id AND i.epoch=s.epoch AND i.item_id=(
    SELECT p.item_id FROM journal_items p WHERE p.session_id=s.session_id AND p.epoch=s.epoch
      AND p.turn_item_id=t.item_id AND p.hidden=0 AND p.root=1 AND p.subagent_row=0
    ORDER BY p.ordinal DESC LIMIT 1)
  WHERE t.kind='turn' AND t.context_clear=0 AND t.signed_out=0 AND t.unverified_end=0 AND t.queue_command_turn=0
    AND json_valid(t.payload_json) AND EXISTS (
      SELECT 1 FROM journal_items u WHERE u.session_id=s.session_id AND u.epoch=s.epoch AND u.prompt=1
        AND u.item_id=json_extract(t.payload_json,'$.body.userItemId') AND u.hidden=0 AND u.root=1 AND u.message_role='user')
  ORDER BY s.last_activity_at ASC`;

function chatState(row) {
  const title = displayText(row.title, 60) || "Orca";
  const turn = row.epoch + ":" + row.turn;
  const id = "orca-" + createHash("sha256").update(row.id).digest("hex").slice(0, 24);
  const event = (state, text) => ({ id, turn, title, state, text, ended: row.ended, updated: row.updated });
  if (row.state === "running" || row.state === "pending") {
    if (row.pending) return event("waiting_user", "等待确认");
    if (row.step === "tool-call" && row.progress === "running") return event("working", "正在使用工具");
    return event("working", row.prose ? "正在整理回答" : "正在思考");
  }
  if (row.state === "interrupted" || row.outcome === "cancellation") return null;
  if (row.state === "failed" || row.outcome === "failure") return event("error", "执行失败");
  if (row.state === "completed" && row.outcome === "success") return event("done", displayText(row.reply));
  return null;
}

// Opening a closed WAL database can create sidecars even on a read-only
// SQLite connection. Wait for Orca to open its own WAL and shared memory.
function databaseIdentity(root, file) {
  const stat = name => fs.lstatSync(name, { throwIfNoEntry: false });
  if (!stat(root)?.isDirectory()) return null;
  const db = stat(file);
  if (!db?.isFile()) return null;
  const wal = stat(file + "-wal");
  const shm = stat(file + "-shm");
  if (wal || shm) {
    if (!wal?.isFile() || !shm?.isFile()) return null;
  } else {
    const fd = fs.openSync(file, fs.constants.O_RDONLY | (fs.constants.O_NOFOLLOW || 0));
    try {
      const header = Buffer.alloc(2);
      if (fs.readSync(fd, header, 0, 2, 18) !== 2 || header.includes(2)) return null;
    } finally { fs.closeSync(fd); }
  }
  return { key: [db.dev, db.ino, wal?.ino, shm?.ino].join(":"), target: wal ? file + "-wal" : file };
}

function startOrcaMonitor({ enabled, dataDir = orcaDataDir(), onState, onUnavailable = () => {},
  watch = fs.watch, clock = Date.now }) {
  if (!enabled || !dataDir) return { stop() {} };
  const file = path.join(dataDir, CHAT);
  const started = clock();
  const reported = new Map();
  // A tab closed and reopened during the display interval must not replay its completion.
  const completed = new Map();
  let db, query, version, generation, identity, watcher, timer;
  let stopped = false, warned = false;
  let recent = [];

  function schedule() {
    if (!stopped && !timer) {
      timer = setTimeout(() => { timer = undefined; refresh(); }, 100);
      timer.unref();
    }
  }

  function close() {
    watcher?.close();
    db?.close();
    db = query = version = generation = identity = watcher = undefined;
    recent = [];
  }

  function read(now) {
    const next = databaseIdentity(dataDir, file);
    if (!next) { close(); return; }
    if (identity !== next.key) {
      close();
      const { DatabaseSync } = require("node:sqlite");
      db = new DatabaseSync(file, { readOnly: true });
      db.exec("PRAGMA busy_timeout=15; PRAGMA query_only=ON; PRAGMA trusted_schema=OFF");
      query = db.prepare(CHATS);
      version = db.prepare("PRAGMA data_version");
      identity = next.key;
    }
    if (!watcher) {
      try {
        const current = watch(next.target, { persistent: false }, schedule);
        current.on("error", () => {
          if (watcher === current) { current.close(); watcher = undefined; }
        });
        watcher = current;
      } catch { /* data_version polling also covers missed WAL changes. */ }
    }
    const revision = version.get().data_version;
    if (revision === generation) return;
    recent = query.all(now - ACTIVE_MS, now + 5000, started).map(chatState).filter(Boolean);
    generation = revision;
  }

  function emit(row, event, state, text) {
    onState({ agent_id: "orca", event, state, session_id: row.id, session_title: row.title, display_content: text });
  }

  function refresh() {
    if (stopped) return;
    const now = clock();
    try {
      read(now);
      warned = false;
    } catch {
      close();
      if (!warned) onUnavailable();
      warned = true;
      // Brief WAL locks are recoverable. Do not let a permanently invalid
      // schema keep the last card alive past its normal expiry.
      if ([...reported.values()].every(row => now < row.expiresAt)) return;
    }

    for (const [id, done] of completed) {
      if (now >= done.expiresAt) completed.delete(id);
    }
    const visible = new Set();
    for (const row of recent) {
      const previous = reported.get(row.id);
      const same = previous?.turn === row.turn;
      const finished = row.state === "done" || row.state === "error";
      const expiresAt = finished ? row.ended + LINGER_MS : row.updated + ACTIVE_MS;
      if (finished) {
        if (!Number.isSafeInteger(row.ended) || row.ended < started || now >= expiresAt || row.ended > now + 5000) continue;
        if (completed.get(row.id)?.turn === row.turn) {
          if (same) visible.add(row.id);
          continue;
        }
        if (row.state === "done" && !row.text && now - row.ended < 1500) {
          // A completion marker and its final assistant text can commit separately.
          if (same) visible.add(row.id);
          continue;
        }
      } else if (now >= expiresAt) continue;
      visible.add(row.id);
      if (same && previous.finished) continue;
      const text = row.text || "已完成";
      if (same && previous.state === row.state && previous.text === text && previous.title === row.title
          && now - previous.sent < HEARTBEAT_MS) continue;
      emit(row, !same && !finished ? "session.pre" : "orca." + row.state, row.state, text);
      if (finished) completed.set(row.id, { turn: row.turn, expiresAt });
      reported.set(row.id, { id: row.id, title: row.title, turn: row.turn, state: row.state, finished, text, sent: now, expiresAt });
    }
    for (const [id, row] of reported) {
      if (visible.has(id)) continue;
      emit(row, "orca.idle", "idle", "等待任务");
      reported.delete(id);
    }
  }

  refresh();
  const interval = setInterval(refresh, 1500);
  interval.unref();
  return { poll: refresh, stop() {
    stopped = true;
    clearInterval(interval);
    clearTimeout(timer);
    close();
    reported.clear();
    completed.clear();
  } };
}

module.exports = { startOrcaMonitor, orcaLocations, orcaDataDir };
