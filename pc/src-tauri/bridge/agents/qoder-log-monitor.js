"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { HOOK_MARKER_ARG, HOOK_NAME } = require("../hooks/qoder-install");
const {
  defaultQoderProjectRoots,
  isInternalQoderPrompt,
  readQoderTranscriptMeta,
  resolveQoderTranscriptPath,
} = require("../hooks/qoder-transcript");

const ACTIVE_POLL_MS = 300;
const IDLE_POLL_MS = 900;
const MAX_SCAN_SEGMENTS = 48;
const MAX_READ_BYTES = 256 * 1024;
const HEADER_PEEK_BYTES = 64 * 1024;
const RECENT_SESSION_MS = 6 * 60 * 60 * 1000;
const CANCELLED_REASONS = new Set(["aborted", "cancelled", "canceled", "interrupted"]);
const IGNORED_HOOK_EVENTS = new Set(["PreCompact", "PostCompact", "ConfigChange", "InstructionsLoaded"]);

function compactText(value, limit = 240) {
  if (typeof value !== "string") return "";
  return value.replace(/\s+/g, " ").trim().slice(0, limit);
}

function defaultSessionLogRoots(home = os.homedir()) {
  return [
    path.join(home, ".qoder-cn", "logs", "sessions"),
    path.join(home, ".qoder", "logs", "sessions"),
  ];
}

function isManagedHookRecord(data) {
  if (!data || typeof data !== "object") return false;
  const fields = [data.hook_name, data.display_text, data.command];
  return fields.some(
    (field) => typeof field === "string"
      && (field.includes(HOOK_NAME) || field.includes(HOOK_MARKER_ARG) || field.includes("qoder-hook.js"))
  );
}

function decodeEventPayload(sessionId, record, tracker) {
  if (!record || typeof record !== "object") return null;
  if (tracker.isInternalSession) return null;

  const type = typeof record.type === "string" ? record.type : "";
  const data = record.data && typeof record.data === "object" ? record.data : {};

  if (type === "session.config.loaded") {
    tracker.hasSessionConfig = true;
    const cwd = compactText(data.target_dir || data.project_root, 512);
    if (cwd) tracker.cwd = cwd;
    return null;
  }

  if (type === "cli.route.entered") {
    if (data.route === "daemon") tracker.isDaemonRoute = true;
    return null;
  }

  if (type === "hook.started" || type === "hook.finished") {
    const hookEvent = typeof data.hook_event_name === "string" ? data.hook_event_name.trim() : "";
    if (!hookEvent || IGNORED_HOOK_EVENTS.has(hookEvent)) return null;

    const managed = isManagedHookRecord(data);
    if (type === "hook.started") {
      if (data.source === "user" || managed) {
        tracker.hasUserHook = true;
        if (managed) tracker.pendingManagedHooks?.add(hookEvent);
      }
    }

    if (type === "hook.finished") {
      const matchedManaged = managed
        || (data.source === "user" && tracker.pendingManagedHooks?.has(hookEvent));
      if (matchedManaged) {
        tracker.pendingManagedHooks?.delete(hookEvent);
        if (data.success === true) {
          tracker.managedHookEvents.add(hookEvent);
        }
        return null;
      }
      return null;
    }

    if (hookEvent === "SessionStart") {
      // Ignore system-only MCP/bootstrap home sessions that have neither
      // session.config.loaded nor user hooks nor a companion project transcript.
      if (
        data.source === "system"
        && !tracker.hasSessionConfig
        && !tracker.hasUserHook
        && !tracker.hasProjectTranscript
      ) {
        return null;
      }
      tracker.isDaemonRoute = false;
      tracker.hasLifecycle = true;
      return {
        agent_id: "qoder",
        session_id: sessionId,
        state: "idle",
        event: "SessionStart",
        completed_work: false,
        hookEvent,
      };
    }

    if (hookEvent === "SessionEnd") {
      if (!tracker.hasLifecycle) return null;
      tracker.hasLifecycle = true;
      return {
        agent_id: "qoder",
        session_id: sessionId,
        state: "sleeping",
        event: "SessionEnd",
        completed_work: false,
        hookEvent,
      };
    }
    return null;
  }

  if (type === "input.prompt.received" || type === "input.prompt.submitted") {
    if (data.is_subagent === true) return null;
    if (isInternalQoderPrompt(data.text_preview)) {
      tracker.isInternalSession = true;
      return null;
    }
    tracker.isDaemonRoute = false;
    tracker.hasLifecycle = true;
    tracker.hasUserTurn = true;
    const preview = compactText(data.text_preview, 240);
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "working",
      event: "UserPromptSubmit",
      completed_work: false,
      ...(preview ? { display_content: preview } : {}),
      hookEvent: "UserPromptSubmit",
    };
  }

  if (type === "turn.started") {
    if (data.is_subagent === true) return null;
    tracker.isDaemonRoute = false;
    tracker.hasLifecycle = true;
    tracker.hasUserTurn = true;
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "working",
      event: "UserPromptSubmit",
      completed_work: false,
      hookEvent: "UserPromptSubmit",
    };
  }

  if (type === "model.request.started" || type === "loop.iteration.started") {
    if (!tracker.hasLifecycle) return null;
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "working",
      event: "ModelRequest",
      completed_work: false,
      hookEvent: "UserPromptSubmit",
    };
  }

  if (type === "tool.requested" || type === "tool.execution.started" || type === "tool.shell.started") {
    tracker.isDaemonRoute = false;
    tracker.hasLifecycle = true;
    const toolName = compactText(data.tool_name, 160);
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "working",
      event: "PreToolUse",
      completed_work: false,
      ...(toolName ? { tool_name: toolName, display_content: toolName } : {}),
      hookEvent: "PreToolUse",
    };
  }

  if (type === "tool.execution.finished" || type === "tool.shell.finished") {
    if (!tracker.hasLifecycle) return null;
    const toolName = compactText(data.tool_name, 160);
    const failed = data.is_error === true || data.status === "error";
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "working",
      event: failed ? "PostToolUseFailure" : "PostToolUse",
      completed_work: false,
      ...(toolName ? { tool_name: toolName, display_content: toolName } : {}),
      hookEvent: failed ? "PostToolUseFailure" : "PostToolUse",
    };
  }

  if (type === "permission.requested") {
    tracker.isDaemonRoute = false;
    tracker.hasLifecycle = true;
    const toolName = compactText(data.tool_name, 160);
    const content = compactText(data.ask_message || toolName, 240);
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "notification",
      event: "PermissionRequest",
      completed_work: false,
      ...(toolName ? { tool_name: toolName } : {}),
      ...(content ? { display_content: content } : {}),
      hookEvent: "PermissionRequest",
    };
  }

  if (type === "permission.resolved") {
    if (!tracker.hasLifecycle) return null;
    const toolName = compactText(data.tool_name, 160);
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "working",
      event: "PermissionResolved",
      completed_work: false,
      ...(toolName ? { tool_name: toolName } : {}),
    };
  }

  if (type === "model.request.failed" || type === "permission.failed") {
    if (!tracker.hasLifecycle) return null;
    const content = compactText(data.body_preview || data.error, 240);
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "error",
      event: "StopFailure",
      completed_work: false,
      ...(content ? { display_content: content } : {}),
      hookEvent: "StopFailure",
    };
  }

  if (type === "turn.finished") {
    if (!tracker.hasLifecycle) return null;
    const reason = typeof data.reason === "string" ? data.reason.trim().toLowerCase() : "";
    if (reason === "error") {
      const errText = compactText(
        typeof data.error === "string" ? data.error : data.error?.message,
        240
      );
      return {
        agent_id: "qoder",
        session_id: sessionId,
        state: "error",
        event: "StopFailure",
        completed_work: false,
        ...(errText ? { display_content: errText } : {}),
        hookEvent: "StopFailure",
      };
    }
    if (CANCELLED_REASONS.has(reason)) {
      return {
        agent_id: "qoder",
        session_id: sessionId,
        state: "idle",
        event: "TurnCancelled",
        completed_work: false,
      };
    }
    return {
      agent_id: "qoder",
      session_id: sessionId,
      state: "attention",
      event: "Stop",
      completed_work: true,
      hookEvent: "Stop",
    };
  }

  return null;
}

function isNewerSegment(candidate, existing) {
  if (!existing) return true;
  if (candidate.mtimeMs !== existing.mtimeMs) return candidate.mtimeMs > existing.mtimeMs;
  const candidateHasProject = candidate.projectKey && candidate.projectKey !== "-";
  const existingHasProject = existing.projectKey && existing.projectKey !== "-";
  if (candidateHasProject !== existingHasProject) return candidateHasProject;
  return candidate.name > existing.name;
}

function discoverRecentSegments(roots, nowMs = Date.now(), maxAgeMs = RECENT_SESSION_MS) {
  // Qoder can write segments for the exact same sessionId under both its real
  // project slug and the generic "-" directory when resuming. Deduplicate by
  // sessionId globally so pollNow never ping-pongs between two files of the
  // same session and replays historical events.
  const bySession = new Map();
  for (const root of roots) {
    let projects;
    try {
      projects = fs.readdirSync(root, { withFileTypes: true });
    } catch {
      continue;
    }
    for (const project of projects) {
      if (!project.isDirectory()) continue;
      const projectDir = path.join(root, project.name);
      let sessions;
      try {
        sessions = fs.readdirSync(projectDir, { withFileTypes: true });
      } catch {
        continue;
      }
      for (const session of sessions) {
        if (!session.isDirectory()) continue;
        const sessionId = session.name;
        if (!/^[A-Za-z0-9_-]{1,128}$/.test(sessionId)) continue;
        const segmentsDir = path.join(projectDir, sessionId, "segments");
        let files;
        try {
          files = fs.readdirSync(segmentsDir, { withFileTypes: true });
        } catch {
          continue;
        }
        for (const file of files) {
          if (!file.isFile() || !file.name.endsWith(".jsonl")) continue;
          const filePath = path.join(segmentsDir, file.name);
          let stat;
          try {
            stat = fs.statSync(filePath);
          } catch {
            continue;
          }
          if (nowMs - stat.mtimeMs > maxAgeMs) continue;
          const candidate = {
            filePath,
            name: file.name,
            sessionId,
            projectKey: project.name,
            mtimeMs: stat.mtimeMs,
            size: stat.size,
            identity: `${stat.dev}:${stat.ino}`,
          };
          if (isNewerSegment(candidate, bySession.get(sessionId))) {
            bySession.set(sessionId, candidate);
          }
        }
      }
    }
  }
  const candidates = Array.from(bySession.values());
  candidates.sort((a, b) => b.mtimeMs - a.mtimeMs);
  return candidates.slice(0, MAX_SCAN_SEGMENTS);
}

function primeTrackerFromHeader(fd, tracker, startOffset = 0, maxBytes = HEADER_PEEK_BYTES, prefix = "") {
  const readBytes = Math.min(HEADER_PEEK_BYTES, Math.max(0, maxBytes));
  if (readBytes <= 0) return;
  const buffer = Buffer.alloc(readBytes);
  const bytesRead = fs.readSync(fd, buffer, 0, readBytes, startOffset);
  if (bytesRead <= 0) return;
  const lines = (prefix + buffer.subarray(0, bytesRead).toString("utf8")).split("\n");
  lines.pop();
  for (const rawLine of lines) {
    const line = rawLine.trim();
    if (!line) continue;
    try {
      // Only the tracker flag side effects matter; header events are stale.
      decodeEventPayload(tracker.sessionId, JSON.parse(line), tracker);
    } catch {}
  }
}

function readNewLines(filePath, tracker) {
  let stat;
  try {
    stat = fs.statSync(filePath);
  } catch {
    return [];
  }
  const identity = `${stat.dev}:${stat.ino}`;
  if (tracker.identity !== identity || stat.size < tracker.offset) {
    tracker.identity = identity;
    tracker.offset = 0;
    tracker.remainder = "";
  }
  if (stat.size <= tracker.offset) return [];

  const startOffset = tracker.offset;
  const prevRemainder = tracker.remainder;
  const available = stat.size - startOffset;
  let readStart = startOffset;
  let readLength = available;
  let skipped = false;
  if (available > MAX_READ_BYTES) {
    // Large burst: only read the tail, starting one byte early so we can tell
    // whether the tail begins on a line boundary.
    skipped = true;
    readStart = stat.size - MAX_READ_BYTES - 1;
    readLength = MAX_READ_BYTES + 1;
    tracker.remainder = "";
  }

  let fd;
  try {
    fd = fs.openSync(filePath, "r");
    const buffer = Buffer.alloc(readLength);
    const bytesRead = fs.readSync(fd, buffer, 0, readLength, readStart);
    tracker.offset = readStart + bytesRead;
    let data = buffer.subarray(0, bytesRead);
    if (skipped) {
      // Drop the partial first line (or the boundary newline itself).
      const newline = data.indexOf(0x0a);
      const headerEnd = newline < 0 ? readStart : readStart + newline + 1;
      if (startOffset === 0 || !tracker.hasLifecycle) {
        // Skipped prefix may contain session config/route/turn start; replay
        // its lifecycle flags up to the exact line boundary before the tail.
        primeTrackerFromHeader(fd, tracker, startOffset, headerEnd - startOffset, prevRemainder);
      }
      data = newline < 0 ? data.subarray(data.length) : data.subarray(newline + 1);
    }
    const chunk = data.toString("utf8");
    const combined = tracker.remainder + chunk;
    const lines = combined.split("\n");
    tracker.remainder = lines.pop() || "";
    return lines;
  } catch {
    return [];
  } finally {
    if (fd !== undefined) {
      try {
        fs.closeSync(fd);
      } catch {}
    }
  }
}

function startQoderLogMonitor({
  enabled = true,
  onState,
  home = os.homedir(),
  roots = defaultSessionLogRoots(home),
  projectRoots = defaultQoderProjectRoots(home),
  activePollMs = ACTIVE_POLL_MS,
  idlePollMs = IDLE_POLL_MS,
  maxAgeMs = RECENT_SESSION_MS,
  now = () => Date.now(),
} = {}) {
  if (!enabled || typeof onState !== "function") return { stop() {}, pollNow() {} };

  const trackers = new Map();
  let initialized = false;
  let stopped = false;
  let timer = null;

  function enrichWithTranscript(tracker, candidate) {
    if (!candidate || candidate.event !== "Stop") return candidate;
    const meta = readQoderTranscriptMeta({
      sessionId: tracker.sessionId,
      projectKey: tracker.projectKey,
      home,
      projectRoots,
    });
    if (!meta.exists) return candidate;
    tracker.hasProjectTranscript = true;
    return {
      ...candidate,
      ...(meta.title && !candidate.session_title ? { session_title: meta.title } : {}),
      ...(meta.reply && !candidate.display_content ? { display_content: meta.reply, last_assistant_message: meta.reply } : {}),
    };
  }

  function emitIfChanged(tracker, candidate) {
    if (!candidate || tracker.isInternalSession) return;
    const enriched = enrichWithTranscript(tracker, candidate);
    const { hookEvent, ...payload } = enriched;
    if (tracker.cwd && !payload.cwd) payload.cwd = tracker.cwd;
    const signature = JSON.stringify([
      payload.session_id,
      payload.session_title || "",
      payload.state,
      payload.event,
      payload.tool_name || "",
      payload.display_content || "",
    ]);
    if (signature === tracker.lastEmittedSignature) return;
    tracker.lastEmittedSignature = signature;
    tracker.lastState = payload.state;
    onState(payload);
  }

  function pollNow() {
    if (stopped) return;
    const currentNow = now();
    const segments = discoverRecentSegments(roots, currentNow, maxAgeMs);
    const activeIds = new Set();

    for (const seg of segments) {
      activeIds.add(seg.sessionId);
      let tracker = trackers.get(seg.sessionId);
      const isNewTracker = !tracker;
      if (!tracker || tracker.filePath !== seg.filePath) {
        const hasProjectTranscript = Boolean(resolveQoderTranscriptPath({
          sessionId: seg.sessionId,
          projectKey: seg.projectKey,
          home,
          projectRoots,
        }));
        // A new segment of the same session keeps the lifecycle learned from
        // earlier segments; otherwise turn.finished/errors would be dropped.
        // Preserve bounded per-file read cursors so switching back to an
        // earlier segment file never replays historical lines from offset 0.
        const previous = tracker;
        const segmentCursors = previous?.segmentCursors || new Map();
        if (previous?.filePath) {
          segmentCursors.set(previous.filePath, {
            identity: previous.identity,
            offset: previous.offset,
            remainder: previous.remainder,
          });
          while (segmentCursors.size > 8) {
            segmentCursors.delete(segmentCursors.keys().next().value);
          }
        }
        const savedCursor = segmentCursors.get(seg.filePath);
        tracker = {
          sessionId: seg.sessionId,
          projectKey: seg.projectKey,
          filePath: seg.filePath,
          identity: savedCursor?.identity || "",
          offset: savedCursor?.offset || 0,
          remainder: savedCursor?.remainder || "",
          segmentCursors,
          cwd: previous?.cwd || "",
          isDaemonRoute: previous?.isDaemonRoute || false,
          isInternalSession: previous?.isInternalSession || false,
          hasSessionConfig: previous?.hasSessionConfig || false,
          hasUserHook: previous?.hasUserHook || false,
          hasUserTurn: previous?.hasUserTurn || false,
          hasProjectTranscript: hasProjectTranscript || previous?.hasProjectTranscript || false,
          hasLifecycle: previous?.hasLifecycle || false,
          lastState: previous?.lastState || "",
          lastEmittedSignature: previous?.lastEmittedSignature || "",
          managedHookEvents: previous?.managedHookEvents || new Set(),
          pendingManagedHooks: previous?.pendingManagedHooks || new Set(),
        };
        trackers.set(seg.sessionId, tracker);
      } else if (!tracker.hasProjectTranscript) {
        tracker.hasProjectTranscript = Boolean(resolveQoderTranscriptPath({
          sessionId: seg.sessionId,
          projectKey: seg.projectKey,
          home,
          projectRoots,
        }));
      }

      const lines = readNewLines(seg.filePath, tracker);
      if (!lines.length) continue;

      let bootstrapCandidate = null;
      const liveEvents = [];

      for (const rawLine of lines) {
        const line = rawLine.trim();
        if (!line) continue;
        let parsed;
        try {
          parsed = JSON.parse(line);
        } catch {
          continue;
        }
        const decoded = decodeEventPayload(seg.sessionId, parsed, tracker);
        if (!decoded) continue;
        if (!initialized && isNewTracker) {
          bootstrapCandidate = decoded;
        } else {
          liveEvents.push(decoded);
        }
      }

      if (tracker.isInternalSession) {
        continue;
      }

      if (!initialized && isNewTracker) {
        // On startup, surface only genuinely live (non-closed, non-daemon, non-internal) sessions.
        if (
          bootstrapCandidate
          && !tracker.isDaemonRoute
          && tracker.hasLifecycle
          && bootstrapCandidate.state !== "sleeping"
        ) {
          emitIfChanged(tracker, bootstrapCandidate);
        } else if (bootstrapCandidate) {
          tracker.lastState = bootstrapCandidate.state;
        }
      } else {
        for (let i = 0; i < liveEvents.length; i += 1) {
          const item = liveEvents[i];
          if (tracker.isDaemonRoute && !tracker.hasLifecycle) continue;
          // Skip superseded intermediate ModelRequest records when a newer
          // lifecycle event already landed in the exact same read batch, so a
          // completed turn never bounces done -> working -> done.
          if (item.event === "ModelRequest" && i + 1 < liveEvents.length) continue;
          if (item.hookEvent && tracker.managedHookEvents.has(item.hookEvent)) {
            // Even when our managed Stop hook succeeded, Qoder can fire the hook ~25ms
            // before flushing the final assistant answer to the project transcript.
            // Upgrade the Stop state if the transcript now contains the actual answer,
            // while never overwriting a hook Stop with an empty fallback payload.
            if (item.event === "Stop") {
              const enriched = enrichWithTranscript(tracker, item);
              if (enriched.display_content) {
                emitIfChanged(tracker, enriched);
                continue;
              }
            }
            tracker.lastState = item.state;
            continue;
          }
          emitIfChanged(tracker, item);
        }
      }
    }

    for (const sessionId of trackers.keys()) {
      if (!activeIds.has(sessionId)) trackers.delete(sessionId);
    }
    initialized = true;
  }

  function schedule() {
    if (stopped) return;
    const anyActive = Array.from(trackers.values()).some(
      (t) => t.lastState === "working" || t.lastState === "notification"
    );
    timer = setTimeout(() => {
      pollNow();
      schedule();
    }, anyActive ? activePollMs : idlePollMs);
    timer.unref?.();
  }

  pollNow();
  schedule();

  return {
    pollNow,
    stop() {
      stopped = true;
      if (timer) clearTimeout(timer);
      timer = null;
    },
  };
}

module.exports = {
  decodeEventPayload,
  defaultSessionLogRoots,
  discoverRecentSegments,
  startQoderLogMonitor,
};
