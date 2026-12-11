"use strict";
const { execFile } = require("node:child_process");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { createUiFallbackCloseTracker } = require("./ui-fallback-close");

const VALID_STATES = new Set(["working", "speaking", "waiting_user", "done", "idle", "error"]);
const ACTIVE_STATES = new Set(["working", "speaking", "waiting_user"]);
const EVENT_BY_STATE = Object.freeze({
  working: "UserPromptSubmit",
  speaking: "AssistantOutput",
  waiting_user: "PermissionRequest",
  done: "Stop",
  error: "StopFailure",
});
const DB_ACTIVE_POLL_MS = 350;
const DB_IDLE_POLL_MS = 900;
const DB_RECENT_SESSION_MS = 10 * 60 * 1000;
const GENERIC_SESSION_TITLES = new Set(["千问办公", "qwenworkcn", "qwenwork", "新任务", "new task", ""]);

function sanitizeQianwenText(value, limit = 240) {
  if (typeof value !== "string") return "";
  const text = value
    .slice(0, 32000)
    .replace(/<host_context\b[^>]*>[\s\S]*?(?:<\/host_context>|$)/gi, " ")
    .replace(/<\/?host_context\b[^>]*>/gi, " ")
    .replace(/<workspace_context\b[^>]*>[\s\S]*?(?:<\/workspace_context>|$)/gi, " ")
    .replace(/<pages-host-context\b[^>]*>[\s\S]*?(?:<\/pages-host-context>|$)/gi, " ")
    .replace(/<system-reminder>[\s\S]*?(?:<\/system-reminder>|$)/gi, " ")
    .replace(/<(think|thinking|analysis)>[\s\S]*?(?:<\/\1>|$)/gi, " ")
    .replace(/```[\s\S]*?(?:```|$)/g, "[代码省略]")
    .replace(/-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/g, "[敏感信息已隐藏]")
    .replace(/\b(?:sk-|ark-)[a-zA-Z0-9_-]{12,}/g, "[密钥已隐藏]")
    .replace(/\b(Bearer)\s+\S+/gi, "$1 [已隐藏]")
    .replace(
      /\b(api[_-]?key|access[_-]?token|refresh[_-]?token|password|secret)\b["']?\s*[:=]\s*(?:"(?:\\[\s\S]|[^"\\])*(?:"|$)|'(?:\\[\s\S]|[^'\\])*(?:'|$)|[^\s,"'}]+)/gi,
      "$1=[已隐藏]"
    )
    .replace(/(?:\/Users\/|\/home\/|[A-Z]:\\Users\\)[^\s"'<>，。；]+/gi, "[本地路径]")
    .replace(/[\u0000-\u001f\u007f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  const chars = Array.from(text);
  return chars.length > limit ? chars.slice(0, limit - 1).join("") + "…" : text;
}

function defaultQianwenDbPaths(env = process.env) {
  const home = env.HOME || env.USERPROFILE || os.homedir();
  return [
    path.join(home, ".qwenworkcn", ".harness", "flash-cli", "qwenwork", "qwenwork.db"),
    path.join(home, ".qwenwork", ".harness", "flash-cli", "qwenwork", "qwenwork.db"),
  ];
}

function parseJsonSafe(raw) {
  if (typeof raw !== "string" || !raw) return null;
  try {
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? parsed : null;
  } catch {
    return null;
  }
}

function cleanQianwenTitle(raw) {
  const cleaned = sanitizeQianwenText(raw, 80)
    .replace(/\s*[-—–]\s*(千问办公|QwenWorkCN|QwenWork)\s*$/i, "")
    .trim();
  if (!cleaned) return "";
  if (/^New session\b/i.test(cleaned)) return "";
  return GENERIC_SESSION_TITLES.has(cleaned.toLowerCase()) ? "" : cleaned;
}

function readQianwenWorkDbSnapshots(db, { nowMs = Date.now(), recentMs = DB_RECENT_SESSION_MS, titleCache = new Map() } = {}) {
  const cutoff = nowMs - recentMs;
  const sessions = db.prepare(`
    SELECT id, title, directory, time_created, time_updated
    FROM session
    WHERE parent_id IS NULL AND time_archived IS NULL AND time_updated >= ?
    ORDER BY time_updated DESC
    LIMIT 16
  `).all(cutoff);
  if (!sessions.length) return [];

  const readMessages = db.prepare(`
    SELECT id, time_created, time_updated, data
    FROM message
    WHERE session_id = ?
    ORDER BY time_created DESC, id DESC
    LIMIT 4
  `);
  const readParts = db.prepare(`
    SELECT id, time_created, time_updated, data
    FROM part
    WHERE message_id = ?
    ORDER BY time_created ASC, id ASC
  `);
  const readFirstUserParts = db.prepare(`
    SELECT p.data
    FROM message AS m
    JOIN part AS p ON p.message_id = m.id
    WHERE m.session_id = ?
      AND json_extract(m.data, '$.role') = 'user'
      AND json_extract(p.data, '$.type') = 'text'
    ORDER BY m.time_created ASC, p.time_created ASC
    LIMIT 6
  `);

  const snapshots = [];
  for (const session of sessions) {
    const sessionId = typeof session.id === "string" ? session.id.trim() : "";
    if (!/^[a-zA-Z0-9_-]{1,128}$/.test(sessionId)) continue;

    const messages = readMessages.all(sessionId);
    if (!messages.length) continue;

    const latest = messages[0];
    const msgData = parseJsonSafe(latest.data);
    if (!msgData) continue;

    const role = String(msgData.role || "").toLowerCase();
    const parts = readParts.all(latest.id).map((row) => ({
      row,
      data: parseJsonSafe(row.data),
    })).filter((entry) => entry.data);

    let sessionTitle = cleanQianwenTitle(session.title);
    if (!sessionTitle) {
      if (titleCache.has(sessionId)) {
        sessionTitle = titleCache.get(sessionId);
      } else {
        sessionTitle = "";
        for (const firstUserRow of readFirstUserParts.all(sessionId)) {
          const firstUserData = parseJsonSafe(firstUserRow.data);
          if (!firstUserData || firstUserData.ignored || firstUserData.synthetic) continue;
          const candidate = sanitizeQianwenText(firstUserData.text || "", 48);
          if (candidate) {
            sessionTitle = candidate;
            break;
          }
        }
        titleCache.set(sessionId, sessionTitle);
      }
    }

    const updatedAt = Math.max(Number(latest.time_updated || 0), Number(session.time_updated || 0));

    if (role === "user") {
      const userText = sanitizeQianwenText(
        parts
          .filter((entry) => entry.data.type === "text" && !entry.data.ignored && !entry.data.synthetic)
          .map((entry) => String(entry.data.text || ""))
          .join("\n"),
        240
      );
      snapshots.push({
        sessionId,
        sessionTitle,
        state: "working",
        event: "UserPromptSubmit",
        content: userText || "正在思考",
        toolName: "",
        updatedAt,
      });
      continue;
    }

    if (role !== "assistant") continue;

    const completed = Number(msgData?.time?.completed) > 0;
    const finish = String(msgData?.finish || "").toLowerCase();
    const errorObj = msgData?.error;

    const textChunks = [];
    let lastToolName = "";
    let waitingTool = null;
    let hasStepFinishStop = false;

    for (const { data } of parts) {
      if (data.type === "text" && !data.ignored && !data.synthetic && typeof data.text === "string" && data.text.trim()) {
        textChunks.push(data.text);
      } else if (data.type === "tool") {
        const toolName = sanitizeQianwenText(String(data.tool || data.name || ""), 80);
        const toolStatus = String(data.state?.status || "").toLowerCase();
        if (toolName) lastToolName = toolName;
        // OpenCode/Flash-CLI inserts every normal tool call in `pending` while
        // streaming arguments before execution. Never emit `waiting_user` for
        // ordinary pending tools (P4 plays its attention/error cue on waiting_user);
        // only explicit approval statuses or interactive ask/permission tools qualify.
        if (
          toolStatus === "waiting"
          || toolStatus === "awaiting_approval"
          || ((toolStatus === "pending" || toolStatus === "running" || !toolStatus)
            && /ask|question|confirm|permission|approval/i.test(toolName))
        ) {
          waitingTool = {
            toolName,
            text: sanitizeQianwenText(
              String(data.state?.title || data.state?.input?.question || data.state?.input?.prompt || ""),
              240
            ),
          };
        }
      } else if (data.type === "step-finish" && String(data.reason || "").toLowerCase() === "stop") {
        hasStepFinishStop = true;
      }
    }

    const assistantText = sanitizeQianwenText(textChunks.join("\n"), 240);
    let state = "working";
    let event = lastToolName ? "PreToolUse" : "UserPromptSubmit";
    let content = lastToolName ? `正在执行 ${lastToolName}` : "正在思考";
    let toolName = lastToolName;

    if (errorObj || finish === "error") {
      const errText = sanitizeQianwenText(
        typeof errorObj === "string"
          ? errorObj
          : String(errorObj?.message || errorObj?.data?.message || ""),
        240
      );
      state = "error";
      event = "StopFailure";
      content = errText || assistantText || "执行失败";
      toolName = "";
    } else if (waitingTool) {
      state = "waiting_user";
      event = "PermissionRequest";
      content = waitingTool.text || waitingTool.toolName || "等待确认";
      toolName = waitingTool.toolName;
    } else if (
      (completed && finish !== "tool-calls")
      || (!completed && hasStepFinishStop && assistantText && (nowMs - updatedAt > 2500))
    ) {
      state = "done";
      event = "Stop";
      content = assistantText || "已完成";
      toolName = "";
    } else if (assistantText) {
      state = "speaking";
      event = "AssistantOutput";
      content = assistantText;
      toolName = "";
    }

    snapshots.push({
      sessionId,
      sessionTitle,
      state,
      event,
      content,
      toolName,
      updatedAt,
    });
  }

  // Emit oldest-to-newest so the most recently updated session lands last in qianwen-work.json.
  snapshots.sort((a, b) => a.updatedAt - b.updatedAt);
  return snapshots;
}

function normalizeQianwenWorkSnapshot(snapshot) {
  if (!snapshot || typeof snapshot !== "object") return null;
  if (typeof snapshot.sessionId !== "string" || !/^[a-zA-Z0-9_-]{1,128}$/.test(snapshot.sessionId)) {
    return null;
  }
  if (typeof snapshot.state !== "string" || !VALID_STATES.has(snapshot.state)) {
    return null;
  }
  const content = String(snapshot.content || "").trim().slice(0, 240);
  const sessionTitle = typeof snapshot.sessionTitle === "string"
    ? snapshot.sessionTitle.trim().slice(0, 120)
    : "";
  return {
    sessionId: snapshot.sessionId,
    sessionTitle,
    state: snapshot.state,
    content,
  };
}

function createQianwenWorkStateTracker() {
  let previousKey = "";
  const activeSessions = new Set();
  const lastDoneContent = new Map();

  return {
    consume(rawSnapshot) {
      const snapshot = normalizeQianwenWorkSnapshot(rawSnapshot);
      if (!snapshot) return null;

      let effectiveState = snapshot.state;
      let content = snapshot.content;

      if (effectiveState === "idle") {
        // Ignore the empty home/new-task screen before any turn runs.
        // If an active turn finishes and the message container was not matched,
        // emit done once so completion is never lost.
        if (!activeSessions.has(snapshot.sessionId)) return null;
        activeSessions.delete(snapshot.sessionId);
        effectiveState = "done";
      } else if (effectiveState === "done" || effectiveState === "error") {
        activeSessions.delete(snapshot.sessionId);
        if (effectiveState === "done" && content) lastDoneContent.set(snapshot.sessionId, content);
      } else if (ACTIVE_STATES.has(effectiveState)) {
        activeSessions.add(snapshot.sessionId);
        // Guard multi-turn chats: when a new turn starts before the new
        // assistant node mounts, do not re-emit the previous turn's completed
        // reply as fresh speaking output.
        if (
          effectiveState === "speaking"
          && content
          && lastDoneContent.get(snapshot.sessionId) === content
        ) {
          effectiveState = "working";
          content = "";
        }
      }

      const key = JSON.stringify([snapshot.sessionId, snapshot.sessionTitle, effectiveState, content]);
      if (key === previousKey) return null;
      previousKey = key;
      const agentPid = Number(rawSnapshot.pid);

      return {
        agent_id: "qianwen-work",
        session_id: snapshot.sessionId,
        ...(snapshot.sessionTitle ? { session_title: snapshot.sessionTitle } : {}),
        state: effectiveState,
        event: EVENT_BY_STATE[effectiveState],
        display_content: content,
        completed_work: effectiveState === "done",
        ...(Number.isSafeInteger(agentPid) && agentPid > 0 ? { agent_pid: agentPid } : {}),
      };
    },
    // Forget dedupe/turn state after the UI fallback cleared a stale turn, so
    // the same chat re-emits when it becomes visible again.
    reset() {
      previousKey = "";
      activeSessions.clear();
    },
  };
}

function pickNewestDbFile(candidates) {
  let best = null;
  for (const candidate of candidates) {
    const stat = fs.statSync(candidate, { throwIfNoEntry: false });
    if (!stat?.isFile()) continue;
    const walStat = fs.statSync(`${candidate}-wal`, { throwIfNoEntry: false });
    const mtimeMs = Math.max(stat.mtimeMs, walStat?.isFile() ? walStat.mtimeMs : 0);
    if (!best || mtimeMs > best.mtimeMs) {
      best = { filePath: candidate, identity: `${stat.dev}:${stat.ino}`, mtimeMs };
    }
  }
  return best;
}

function startQianwenWorkMonitor({
  enabled,
  onState,
  platform = process.platform,
  interval = 1600,
  dbPaths = defaultQianwenDbPaths(),
  dbActivePollMs = DB_ACTIVE_POLL_MS,
  dbIdlePollMs = DB_IDLE_POLL_MS,
  recentMs = DB_RECENT_SESSION_MS,
  now = () => Date.now(),
  enableUiFallback = true,
}) {
  if (!enabled || !["darwin", "win32"].includes(platform)) return { stop() {}, pollNow() {} };

  let DatabaseSync = null;
  try {
    ({ DatabaseSync } = require("node:sqlite"));
  } catch {
    DatabaseSync = null;
  }

  const windows = platform === "win32";
  const file = path.join(__dirname, windows ? "qianwen-work-windows.ps1" : "qianwen-work-macos.jxa");
  const binary = windows ? "powershell.exe" : "/usr/bin/osascript";
  const args = windows ? ["-NoProfile", "-NonInteractive", "-File", file] : ["-l", "JavaScript", file];
  const tracker = createQianwenWorkStateTracker();
  const closeTracker = createUiFallbackCloseTracker({ agentId: "qianwen-work" });

  let db = null;
  let dbPath = "";
  let dbIdentity = "";
  let readVersion = null;
  let lastVersion;
  let lastWalSig = "";
  let lastSnapshotAt = 0;
  const emittedBySession = new Map();
  const titleCache = new Map();

  let child = null;
  let timer = null;
  let stopped = false;
  let delay = interval;

  function closeDb() {
    try { db?.close(); } catch {}
    db = null;
    dbPath = "";
    dbIdentity = "";
    readVersion = null;
    lastVersion = undefined;
    lastWalSig = "";
  }

  function pollDb() {
    if (!DatabaseSync || !Array.isArray(dbPaths) || !dbPaths.length) return { active: false, hasActiveTurn: false };
    const found = pickNewestDbFile(dbPaths);
    if (!found) {
      if (db) {
        closeDb();
        emittedBySession.clear();
        titleCache.clear();
      }
      return { active: false, hasActiveTurn: false };
    }

    try {
      if (db && (dbPath !== found.filePath || dbIdentity !== found.identity)) {
        closeDb();
        emittedBySession.clear();
        titleCache.clear();
      }
      if (!db) {
        db = new DatabaseSync(found.filePath, { readOnly: true });
        db.exec("PRAGMA busy_timeout=25");
        dbPath = found.filePath;
        dbIdentity = found.identity;
        readVersion = db.prepare("PRAGMA data_version");
      }

      const walStat = fs.statSync(`${found.filePath}-wal`, { throwIfNoEntry: false });
      const walSig = walStat?.isFile() ? `${walStat.size}:${walStat.mtimeMs}` : "";
      const version = readVersion.get()?.data_version;
      const changed = version !== lastVersion || walSig !== lastWalSig;
      // A turn finished by `step-finish` without `time.completed` only flips to done
      // once 2.5 s have passed; QwenWork may not write again, so re-read active turns.
      const activeBefore = Array.from(emittedBySession.values()).some((sig) =>
        sig.includes(',"working",') || sig.includes(',"speaking",') || sig.includes(',"waiting_user",')
      );
      const reevaluate = changed || (activeBefore && now() - lastSnapshotAt >= 1000);

      if (reevaluate) {
        lastSnapshotAt = now();
        lastVersion = version;
        lastWalSig = walSig;
        const snapshots = readQianwenWorkDbSnapshots(db, { nowMs: now(), recentMs, titleCache });
        const seen = new Set();
        let hasActiveTurn = false;
        for (const snap of snapshots) {
          seen.add(snap.sessionId);
          if (ACTIVE_STATES.has(snap.state)) hasActiveTurn = true;
          const sig = JSON.stringify([snap.sessionId, snap.sessionTitle, snap.state, snap.event, snap.toolName, snap.content]);
          if (emittedBySession.get(snap.sessionId) === sig) continue;
          emittedBySession.set(snap.sessionId, sig);
          onState({
            agent_id: "qianwen-work",
            session_id: snap.sessionId,
            ...(snap.sessionTitle ? { session_title: snap.sessionTitle } : {}),
            state: snap.state,
            event: snap.event,
            ...(snap.toolName ? { tool_name: snap.toolName } : {}),
            display_content: snap.content,
            completed_work: snap.state === "done",
          });
        }
        for (const id of emittedBySession.keys()) {
          if (!seen.has(id)) emittedBySession.delete(id);
        }
        return { active: true, hasActiveTurn };
      }

      return { active: true, hasActiveTurn: activeBefore };
    } catch {
      closeDb();
      return { active: false, hasActiveTurn: false };
    }
  }

  function scheduleNext(ms) {
    if (stopped) return;
    clearTimeout(timer);
    timer = setTimeout(poll, ms);
    timer.unref?.();
  }

  function poll() {
    if (stopped) return;
    const dbStatus = pollDb();
    if (dbStatus.active) {
      if (child) {
        child.kill();
        child = null;
      }
      delay = interval;
      scheduleNext(dbStatus.hasActiveTurn ? dbActivePollMs : dbIdlePollMs);
      return;
    }

    if (!enableUiFallback) {
      scheduleNext(dbIdlePollMs);
      return;
    }

    child = execFile(binary, args, { windowsHide: true, timeout: 6000, maxBuffer: 16384 }, (error, stdout) => {
      child = null;
      if (stopped) return;
      let snapshot;
      try { if (!error) snapshot = JSON.parse(stdout); } catch {}
      const normalized = normalizeQianwenWorkSnapshot(snapshot);
      if (normalized) {
        delay = interval;
        closeTracker.noteSnapshot({ ...normalized, pid: snapshot.pid });
        const payload = tracker.consume({ ...normalized, pid: snapshot.pid });
        if (payload) onState(payload);
      } else {
        // A failed/timed-out script run says nothing about the app; only count
        // real empty/closed snapshots towards clearing a stale active turn.
        if (!error) {
          const cleared = closeTracker.noteEmpty(snapshot);
          if (cleared) {
            tracker.reset();
            onState(cleared);
          }
        }
        // Back off moderately when the app is closed or no window is visible,
        // while staying responsive when a new chat opens.
        delay = Math.min(delay * 2, interval * 3);
      }
      scheduleNext(delay);
    });
  }

  function pollNow() {
    if (stopped) return;
    pollDb();
  }

  poll();
  return {
    pollNow,
    stop() {
      stopped = true;
      clearTimeout(timer);
      if (child) child.kill();
      closeDb();
    },
  };
}

module.exports = {
  cleanQianwenTitle,
  createQianwenWorkStateTracker,
  defaultQianwenDbPaths,
  normalizeQianwenWorkSnapshot,
  readQianwenWorkDbSnapshots,
  sanitizeQianwenText,
  startQianwenWorkMonitor,
};
