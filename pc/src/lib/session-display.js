/**
 * [Input] Ordered Agent lifecycle events plus periodic snapshots.
 * [Output] Explicit-transition active/terminal device-card visibility that tolerates incomplete snapshots and preserves independent prompts while deduplicating same-state display mirrors.
 * [Pos] shared dashboard configuration helper in pc/src/lib
 * [Sync] If this file changes, update `pc/src/.folder.md`.
 */

export const DEVICE_SESSION_TERMINAL_HOLD_MS = 60_000;
export const DEVICE_SESSION_SNAPSHOT_MISSING_GRACE_MS = 15_000;
export const ACTIVE_DEVICE_SESSION_STATES = Object.freeze([
  "working",
  "thinking",
  "tool_running",
  "speaking",
  "waiting_user",
]);
export const TERMINAL_DEVICE_SESSION_STATES = Object.freeze(["done", "reply_complete", "error", "stopped"]);

const DEVICE_SESSION_TERMINAL_UNTIL_KEY = "__p4TerminalUntilMs";
const DEVICE_SESSION_TRANSITION_REVISION_KEY = "__p4TransitionRevision";
const DEVICE_SESSION_SNAPSHOT_MISSING_SINCE_KEY = "__p4SnapshotMissingSinceMs";
const MAX_DEVICE_SESSION_TRANSITION_REVISION = Number.MAX_SAFE_INTEGER;
const ACTIVE_DEVICE_SESSION_STATE_SET = new Set(ACTIVE_DEVICE_SESSION_STATES);
const TERMINAL_DEVICE_SESSION_STATE_SET = new Set(TERMINAL_DEVICE_SESSION_STATES);
const IMPLICIT_TERMINAL_DEVICE_SESSION_STATE_SET = new Set(["idle", "sleeping"]);

const normalizedSessionState = (session) => typeof session?.state === "string"
  ? session.state.trim().toLowerCase()
  : "";

const normalizedSessionText = (value) => typeof value === "string"
  ? value.replace(/\s+/g, " ").trim()
  : "";

export function hasVerifiedUnknownActivity(session) {
  return normalizedSessionState(session) === "unknown" && session?.active === true
    && session?.status === "running" && session?.activitySource === "live-agent-status"
    && session?.stateDetailUnknown === true;
}

export function isActiveDeviceSession(session) {
  return hasVerifiedUnknownActivity(session)
    || ACTIVE_DEVICE_SESSION_STATE_SET.has(normalizedSessionState(session));
}

export function isTerminalDeviceSession(session) {
  const state = normalizedSessionState(session);
  return TERMINAL_DEVICE_SESSION_STATE_SET.has(state)
    || ["complete", "completed", "failed"].includes(state);
}

export function filterActiveDeviceSessions(sessions) {
  return (Array.isArray(sessions) ? sessions : []).filter(isActiveDeviceSession);
}

function canonicalTerminalState(session) {
  const state = normalizedSessionState(session);
  if (state === "stopped" || state === "reply_complete") return state;
  return ["error", "failed"].includes(state) ? "error" : "done";
}

export function isImplicitTerminalDeviceSession(session) {
  // Registry inactivity is independent of lifecycle completion for DSH.
  return session?.activitySource !== "live-agent-status"
    && IMPLICIT_TERMINAL_DEVICE_SESSION_STATE_SET.has(normalizedSessionState(session));
}

function normalizedSessionId(session) {
  return typeof session?.id === "string" ? session.id.trim() : "";
}

function deviceSessionVisualIdentity(session) {
  const title = [session?.name, session?.displayTitle, session?.summary]
    .map(normalizedSessionText)
    .find((value) => value && !value.startsWith("<recommended_plugins>")) || "";
  const summary = normalizedSessionText(session?.summary);
  const content = normalizedSessionText(session?.displayContent)
    || (summary && summary !== title && !summary.startsWith("<recommended_plugins>")
      ? summary
      : normalizedSessionState(session));
  // Each waiting card is independently actionable, even with identical text.
  const state = normalizedSessionState(session);
  if (!title || state === "waiting_user") return "";
  // Match the identity the device actually renders. Event and snapshot feeds
  // can temporarily describe one Agent Session with different ids, cwd values,
  // or transcript paths; none of those fields are visible on the board. When
  // there is no body text the renderer falls back to the lifecycle state, so
  // use that same fallback here instead of disabling deduplication.
  return JSON.stringify([state, title, content]);
}

function deviceSessionSourceFreshness(session) {
  return Math.max(
    Number(session?.statusUpdatedAt || 0),
    Number(session?.lastModified || 0),
  );
}

function dedupeVisuallyIdenticalSessions(sessions, pinnedId) {
  const output = [];
  const identityIndexes = new Map();
  for (const session of sessions) {
    const identity = deviceSessionVisualIdentity(session);
    if (!identity || !identityIndexes.has(identity)) {
      if (identity) identityIndexes.set(identity, output.length);
      output.push(session);
      continue;
    }
    const index = identityIndexes.get(identity);
    const existing = output[index];
    // A newer lookalike can belong to a different working directory. Choose
    // the manual target before ranking slots, regardless of arrival order.
    if (pinnedId && pinnedId !== "auto") {
      if (normalizedSessionId(existing) === pinnedId) continue;
      if (normalizedSessionId(session) === pinnedId) {
        output[index] = session;
        continue;
      }
    }
    const incomingFreshness = deviceSessionSourceFreshness(session);
    const existingFreshness = deviceSessionSourceFreshness(existing);
    const incomingTransition = deviceSessionTransitionRevision(session);
    const existingTransition = deviceSessionTransitionRevision(existing);
    if (
      incomingFreshness > existingFreshness
      || (incomingFreshness === existingFreshness && incomingTransition > existingTransition)
      || (incomingFreshness === existingFreshness
        && incomingTransition === existingTransition
        && isTerminalDeviceSession(session)
        && !isTerminalDeviceSession(existing))
    ) {
      output[index] = session;
    }
  }
  return output;
}

function normalizedTransitionRevision(value) {
  const revision = Number(value);
  if (!Number.isFinite(revision) || revision <= 0) return 0;
  return Math.min(MAX_DEVICE_SESSION_TRANSITION_REVISION, Math.floor(revision));
}

function transitionState(session) {
  return isTerminalDeviceSession(session)
    ? canonicalTerminalState(session)
    : normalizedSessionState(session);
}

export function deviceSessionTransitionRevision(session) {
  return normalizedTransitionRevision(
    session?.[DEVICE_SESSION_TRANSITION_REVISION_KEY] ?? session?.transitionRevision,
  );
}

export function deviceSessionTerminalUntilMs(session) {
  if (!isTerminalDeviceSession(session)) return 0;
  const value = Number(session?.[DEVICE_SESSION_TERMINAL_UNTIL_KEY] || 0);
  return Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

export function deviceSessionTerminalRemainingMs(session, nowMs = Date.now()) {
  const terminalUntil = deviceSessionTerminalUntilMs(session);
  const now = Number(nowMs);
  if (!terminalUntil || !Number.isFinite(now)) return 0;
  return Math.min(
    DEVICE_SESSION_TERMINAL_HOLD_MS,
    Math.max(0, Math.floor(terminalUntil - now)),
  );
}

function deviceSessionSnapshotMissingSinceMs(session) {
  const value = Number(session?.[DEVICE_SESSION_SNAPSHOT_MISSING_SINCE_KEY] || 0);
  return Number.isFinite(value) && value > 0 ? Math.floor(value) : 0;
}

function nextTransitionRevision(previous, current, currentTime) {
  const previousRevision = deviceSessionTransitionRevision(previous);
  const incomingRevision = normalizedTransitionRevision(current?.transitionRevision);
  const statusRevision = normalizedTransitionRevision(current?.statusUpdatedAt);
  const timeRevision = normalizedTransitionRevision(currentTime);
  return Math.min(
    MAX_DEVICE_SESSION_TRANSITION_REVISION,
    Math.max(previousRevision + 1, incomingRevision, statusRevision, timeRevision, 1),
  );
}

function withTransitionMetadata(previous, current, currentTime, terminalUntil = 0) {
  const previousRevision = deviceSessionTransitionRevision(previous);
  const suppliedRevision = normalizedTransitionRevision(current?.transitionRevision);
  const sameTransition = previous
    && transitionState(previous) === transitionState(current);
  const revision = sameTransition && previousRevision > 0
    ? Math.max(previousRevision, suppliedRevision)
    : nextTransitionRevision(previous, current, currentTime);
  return {
    ...current,
    [DEVICE_SESSION_TRANSITION_REVISION_KEY]: revision,
    [DEVICE_SESSION_TERMINAL_UNTIL_KEY]: terminalUntil,
  };
}

// A delayed snapshot has already spent part (or all) of the hold. Only use
// observation time if the provider did not supply a usable transition time.
function terminalDeadline(row, now, allowObserved = true) {
  // File writes after a stop do not move the lifecycle transition. Only
  // legacy stopped rows with no lifecycle stamp use the file timestamp.
  const stamp = Number(row.statusUpdatedAt
    ?? (normalizedSessionState(row) === "stopped" ? row.lastModified : undefined));
  if (Number.isSafeInteger(stamp) && stamp > 0 && stamp <= now) {
    return stamp + DEVICE_SESSION_TERMINAL_HOLD_MS;
  }
  return allowObserved ? now + DEVICE_SESSION_TERMINAL_HOLD_MS : 0;
}

export function reconcileDeviceSessionQueue(
  previousSessions,
  incomingSessions,
  nowMs = Date.now(),
  limit = 8,
  { authoritativeSnapshot = false, restoreRecentTerminal = false, pinnedId, onOverflow } = {},
) {
  const now = Number(nowMs);
  const currentTime = Number.isFinite(now) ? now : Date.now();
  const queueLimit = Math.max(0, Math.floor(Number(limit) || 0));
  if (queueLimit === 0) return [];

  const incoming = Array.isArray(incomingSessions) ? incomingSessions : [];
  const incomingById = new Map();
  for (const session of incoming) {
    const id = normalizedSessionId(session);
    if (id && !incomingById.has(id)) incomingById.set(id, session);
  }

  const candidates = [];
  const addedIds = new Set();
  const append = (session) => {
    const id = normalizedSessionId(session);
    if (!id || addedIds.has(id)) return;
    addedIds.add(id);
    candidates.push(session);
  };

  for (const previous of Array.isArray(previousSessions) ? previousSessions : []) {
    const id = normalizedSessionId(previous);
    if (!id) continue;
    const current = incomingById.get(id);
    if (current?.sessionClosed === true) continue;
    if (isActiveDeviceSession(current)) {
      append(withTransitionMetadata(previous, current, currentTime));
      continue;
    }

    if (isActiveDeviceSession(previous) && isTerminalDeviceSession(current)) {
      const until = terminalDeadline(current, currentTime);
      if (until <= currentTime) continue;
      append(withTransitionMetadata(
        previous,
        {
          ...current,
          state: canonicalTerminalState(current),
        },
        currentTime,
        until,
      ));
      continue;
    }

    // Claude Desktop can close a turn with only an idle snapshot instead of a
    // durable done event. It is still a real terminal transition when the card
    // was already visible as active, so retain it exactly like explicit done.
    if (isActiveDeviceSession(previous) && isImplicitTerminalDeviceSession(current)) {
      const until = terminalDeadline(current, currentTime);
      if (until <= currentTime) continue;
      append(withTransitionMetadata(
        previous,
        {
          ...previous,
          ...current,
          state: "done",
        },
        currentTime,
        until,
      ));
      continue;
    }

    // Ordered events omit unrelated live Sessions. Full scans can also miss a
    // freshly-created transcript for a few passes, so require continuous
    // absence before removing an otherwise active card.
    if (isActiveDeviceSession(previous) && !current) {
      if (!authoritativeSnapshot) {
        append(previous);
        continue;
      }
      const missingSince = deviceSessionSnapshotMissingSinceMs(previous) || currentTime;
      if (currentTime - missingSince < DEVICE_SESSION_SNAPSHOT_MISSING_GRACE_MS) {
        append({
          ...previous,
          [DEVICE_SESSION_SNAPSHOT_MISSING_SINCE_KEY]: missingSince,
        });
      } else if (previous?.activitySource !== "live-agent-status") {
        // Some Agent surfaces remove a completed Session from their snapshot
        // without ever exposing done/error. Count the hold from its first
        // absence so a transient scan miss does not restart or extend the TTL.
        const terminalUntil = missingSince + DEVICE_SESSION_TERMINAL_HOLD_MS;
        if (terminalUntil > currentTime) {
          append(withTransitionMetadata(
            previous,
            {
              ...previous,
              state: "done",
            },
            currentTime,
            terminalUntil,
          ));
        }
      }
      continue;
    }

    if (isTerminalDeviceSession(previous)) {
      const priorDeadline = deviceSessionTerminalUntilMs(previous);
      const terminalUntil = isTerminalDeviceSession(current)
        ? Math.min(priorDeadline, terminalDeadline(current, currentTime))
        : priorDeadline;
      if (terminalUntil <= currentTime) {
        // Do not readmit an expired card through cold restoration below.
        addedIds.add(id);
        continue;
      }
      const source = isTerminalDeviceSession(current) ? current : previous;
      append(withTransitionMetadata(
        previous,
        {
          ...source,
          state: canonicalTerminalState(source),
        },
        currentTime,
        terminalUntil,
      ));
    }
  }

  for (const session of incoming) {
    if (session?.sessionClosed === true) continue;
    if (isActiveDeviceSession(session)) {
      append(withTransitionMetadata(null, session, currentTime));
      continue;
    }
    const stopped = normalizedSessionState(session) === "stopped";
    if (stopped || (restoreRecentTerminal && isTerminalDeviceSession(session))) {
      // Reopening a hook-only feed must not start a new completion timer.
      const terminalUntil = terminalDeadline(session, currentTime, false);
      if (terminalUntil <= currentTime) continue;
      append(withTransitionMetadata(null, { ...session, state: canonicalTerminalState(session) },
        currentTime, terminalUntil));
    }
  }

  const dedupedCandidates = dedupeVisuallyIdenticalSessions(candidates, pinnedId);
  if (dedupedCandidates.length <= queueLimit) return dedupedCandidates;
  onOverflow?.(dedupedCandidates.length - queueLimit);
  // Mirror hachimi_agent::cards::limit. Change membership, never reorder
  // the surviving cards or silently evict the manually selected voice target.
  const rank = session => {
    if (pinnedId && pinnedId !== "auto" && normalizedSessionId(session) === pinnedId) return 0;
    if (normalizedSessionState(session) === "waiting_user") return 1;
    return isActiveDeviceSession(session) ? 2 : 3;
  };
  const selectedIds = new Set([...dedupedCandidates].sort((a,b) => rank(a)-rank(b))
    .slice(0,queueLimit).map(normalizedSessionId));
  return dedupedCandidates.filter((session) => selectedIds.has(normalizedSessionId(session)));
}
