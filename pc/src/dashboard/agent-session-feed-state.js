// Ordered event projection shared by the dashboard and its host-side tests.
import { isActiveDeviceSession, isImplicitTerminalDeviceSession, isTerminalDeviceSession } from "../lib/session-display.js";
import {
  buildP4ConversationQueue,
  filterDismissedP4Sessions,
  mergeP4SessionEvent,
  mergeP4SessionSnapshot,
} from "../lib/p4-session-service.js";

export const P4_PENDING_EVENT_LIMIT = 100;
export const EMPTY_SESSIONS = Object.freeze([]);

export const AGENT_SESSION_FEED_INITIAL_STATE = Object.freeze({
  sessions: EMPTY_SESSIONS,
  routingSessions: EMPTY_SESSIONS,
  fingerprint: "",
  loaded: false,
  agentId: "",
});

function normalizeText(value) {
  return typeof value === "string" ? value.trim() : "";
}

function needsPromptDispatch(session) {
  return session.sessionClosed === true || isTerminalDeviceSession(session) || isImplicitTerminalDeviceSession(session)
    || session.state === "waiting_user";
}

export function queueSessionEvents(pendingEvents, events, apply) {
  for (const event of events) {
    const session = event?.session;
    const id = normalizeText(session?.id);
    if (!id) continue;
    let priorIndex = pendingEvents.length - 1;
    while (priorIndex >= 0 && pendingEvents[priorIndex].session.id !== id) priorIndex--;
    const prior = pendingEvents[priorIndex]?.session;
    // Fold repeated progress reports only. Preserve state changes, chronology,
    // and sparse metadata (for example, a title present in just one event).
    if (!needsPromptDispatch(session) && isActiveDeviceSession(session)
      && prior?.state === session.state && prior.epoch === session.epoch
      && session.statusUpdatedAt >= prior.statusUpdatedAt) {
      pendingEvents[priorIndex] = { ...event, session: { ...prior, ...session } };
    } else {
      // The bridge respects the requested capacity for cursor pages. Its
      // cold/reset bootstrap returns all active rows even above the limit.
      if (pendingEvents.length >= P4_PENDING_EVENT_LIMIT) apply(pendingEvents.shift());
      pendingEvents.push(event);
    }
  }
}

export function dispatchSessionTurn(pendingEvents, apply) {
  const selected = new Set();
  const batchSize = 8;
  for (const { session } of pendingEvents) {
    if (needsPromptDispatch(session)) selected.add(session.id);
    if (selected.size === batchSize) break;
  }
  const urgent = selected.size > 0;
  if (!urgent) {
    for (const { session } of pendingEvents) {
      selected.add(session.id);
      if (selected.size === batchSize) break;
    }
  }
  for (let i = 0; i < pendingEvents.length && selected.size;) {
    const event = pendingEvents[i];
    if (!selected.has(event.session.id)) {
      i++;
      continue;
    }
    pendingEvents.splice(i, 1);
    apply(event);
    // Advance through ordinary prerequisites up to the first urgent transition.
    // A subsequent turn for the same card gets its own render.
    if (!urgent || needsPromptDispatch(event.session)) selected.delete(event.session.id);
  }
}

function nextSessionFeedState(state, action, routingSessions, authoritativeSnapshot) {
  const agentId = action.agentId || "";
  const sameAgent = state.loaded && state.agentId === agentId;
  const displayEnabled = action.displayEnabled !== false;
  const clearedAt = action.clearedAt || 0;
  const previousQueue = displayEnabled && sameAgent
    ? filterDismissedP4Sessions(state.sessions, clearedAt)
    : [];
  const visibleRoutingSessions = filterDismissedP4Sessions(
    routingSessions,
    clearedAt,
  );
  let overflow = 0;
  const sessions = displayEnabled
    ? buildP4ConversationQueue(
      visibleRoutingSessions,
      previousQueue,
      action.nowMs,
      { authoritativeSnapshot, restoreRecentTerminal: true, pinnedId: action.pinnedId, onOverflow: n => { overflow = n; } },
    )
    : [];
  const fingerprint = JSON.stringify([sessions, routingSessions, overflow]);
  if (sameAgent && fingerprint === state.fingerprint) return state;
  return {
    sessions,
    routingSessions,
    fingerprint,
    overflow,
    loaded: true,
    agentId,
  };
}

export function agentSessionFeedReducer(state, action) {
  switch (action.type) {
    case "replace_snapshot": {
      const agentId = action.agentId || "";
      const sameAgent = state.loaded && state.agentId === agentId;
      let previous = sameAgent ? state.routingSessions : [];
      let concurrentIds = action.concurrentIds;
      if (action.bootstrapEvents?.length) {
        concurrentIds = new Set(concurrentIds);
        for (const { session } of action.bootstrapEvents) {
          previous = mergeP4SessionEvent(previous, session);
          concurrentIds.add(session.id);
        }
      }
      const routingSessions = mergeP4SessionSnapshot(previous, action.value, concurrentIds);
      return nextSessionFeedState(state, action, routingSessions, true);
    }
    case "apply_event": {
      const agentId = action.agentId || "";
      const sameAgent = state.loaded && state.agentId === agentId;
      const routingSessions = mergeP4SessionEvent(
        sameAgent ? state.routingSessions : [],
        action.value,
      );
      return nextSessionFeedState(state, action, routingSessions, false);
    }
    case "tick_terminal": {
      const agentId = action.agentId || "";
      if (!state.loaded || state.agentId !== agentId) return state;
      let overflow = 0;
      const sessions = action.displayEnabled === false
        ? []
        : buildP4ConversationQueue(
          filterDismissedP4Sessions(state.routingSessions, action.clearedAt),
          filterDismissedP4Sessions(state.sessions, action.clearedAt),
          action.nowMs,
          { pinnedId: action.pinnedId, onOverflow: n => { overflow = n; } },
        );
      const fingerprint = JSON.stringify([sessions, state.routingSessions, overflow]);
      if (fingerprint === state.fingerprint) return state;
      return { ...state, sessions, fingerprint, overflow };
    }
    case "reset":
      return AGENT_SESSION_FEED_INITIAL_STATE;
    default:
      return state;
  }
}
