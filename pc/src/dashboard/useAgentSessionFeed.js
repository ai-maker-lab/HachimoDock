

import { useEffect, useMemo, useReducer, useRef } from "react";
import { isActiveDeviceSession, isTerminalDeviceSession } from "../lib/session-display.js";
import {
  fetchAgentSessionEvents,
  fetchAgentSessions,
} from "../lib/agent-bus-client.js";
import {
  AGENT_SESSION_FEED_INITIAL_STATE,
  EMPTY_SESSIONS,
  P4_PENDING_EVENT_LIMIT,
  agentSessionFeedReducer,
  dispatchSessionTurn,
  queueSessionEvents,
} from "./agent-session-feed-state.js";

export const P4_SESSION_EVENT_POLL_MS = 750;
const TRAY_EVENT_WAIT_MS = 2000;
export const P4_FEED_HEALTH_WINDOW_MS = TRAY_EVENT_WAIT_MS + 2 * P4_SESSION_EVENT_POLL_MS;
export const P4_SESSION_SNAPSHOT_POLL_MS = 5000;
export const P4_SESSION_EVENT_DISPATCH_GAP_MS = 25;

let lastFeedContact = { agentId: "", at: -Infinity };

export function agentSessionFeedFresh(agentId, maxAgeMs = 9000) {
  return lastFeedContact.agentId === agentId && performance.now() - lastFeedContact.at < maxAgeMs;
}

// Bridge liveness above includes empty long-poll replies. Device leases need
// data from the current owner, including after an Agent change or a wake.
// Allow a snapshot interval plus the 3s IPC timeout and one second of jitter.
export function createSessionHealth(agentId, clock = Date.now) {
  let confirmedAt = null;
  let generation = 0;
  let streamId = "", cursor = 0, waitingForSnapshot = false;
  function fresh() {
    if (confirmedAt === null || waitingForSnapshot) return false;
    const age = clock() - confirmedAt;
    return age >= 0 && age < 9000;
  }
  return {
    fresh,
    get confirmed() { return confirmedAt !== null; },
    get generation() { return generation; },
    get checkpoint() { return fresh() && streamId ? { streamId, cursor } : null; },
    acceptStream(result) {
      if (!result.streamId || !Number.isSafeInteger(result.cursor) || result.cursor < 0) return false;
      if (result.reset || (streamId && result.streamId !== streamId)) {
        waitingForSnapshot = true;
        generation++;
      } else if (result.cursor < cursor) return false;
      streamId = result.streamId;
      cursor = result.cursor;
      return true;
    },
    snapshot() {
      if (!fresh()) generation++;
      confirmedAt = clock();
      waitingForSnapshot = false;
    },
    activity() {
      // A delta can start following before a slow first scan, but cannot
      // revalidate other old cards after an outage. DSH owns a strict snapshot.
      if (agentId !== "deepseek-harness" && (confirmedAt === null || fresh())) confirmedAt = clock();
    },
  };
}

export function useAgentSessionFeed({ agentId, displayEnabled, clearedAt }) {
  const [state, dispatch] = useReducer(
    agentSessionFeedReducer,
    AGENT_SESSION_FEED_INITIAL_STATE,
  );
  const previousAgentIdRef = useRef("");
  const health = useMemo(() => createSessionHealth(agentId), [agentId]);
  const terminalQueuePendingRef = useRef(false);
  const activeSessionRef = useRef(false);
  const matchesAgent = state.agentId === agentId;
  const sessions = matchesAgent ? state.sessions : EMPTY_SESSIONS;
  const mergedSessions = matchesAgent ? state.routingSessions : EMPTY_SESSIONS;
  const routingSessions = useMemo(() => mergedSessions.filter(session => !session.sessionClosed), [mergedSessions]);
  const loaded = matchesAgent && state.loaded;

  activeSessionRef.current = routingSessions.some(isActiveDeviceSession);
  terminalQueuePendingRef.current = sessions.some(isTerminalDeviceSession);

  useEffect(() => {
    if (previousAgentIdRef.current === agentId) return;
    previousAgentIdRef.current = agentId;
    dispatch({ type: "reset" });
  }, [agentId]);

  useEffect(() => {
    if (!agentId) return undefined;

    let cancelled = false;
    let eventCursor;
    let eventStreamId = "";
    let eventsInFlight = false;
    let snapshotInFlight = false;
    let snapshotEvents = null;
    let eventTimer = null;
    let snapshotTimer = null;
    let drainTimer = null;
    let draining = false;
    const pendingEvents = [];
    const ctl = new AbortController();

    const applyEvent = event => {
      snapshotEvents?.add(event.session.id);
      dispatch({
        type: "apply_event",
        agentId,
        value: event.session,
        nowMs: Number(event.updatedAt || event.session.statusUpdatedAt || Date.now()),
        displayEnabled,
        clearedAt,
      });
    };
    const drainEventQueue = () => {
      if (cancelled || !pendingEvents.length) {
        draining = false;
        return;
      }
      dispatchSessionTurn(pendingEvents, applyEvent);
      drainTimer = setTimeout(() => {
        drainTimer = null;
        drainEventQueue();
      }, P4_SESSION_EVENT_DISPATCH_GAP_MS);
    };

    const enqueueEvents = (events) => {
      queueSessionEvents(pendingEvents, events, applyEvent);
      if (draining || pendingEvents.length === 0) return;
      draining = true;
      drainEventQueue();
    };

    const pollEvents = async () => {
      if (cancelled || eventsInFlight) return;
      const available = P4_PENDING_EVENT_LIMIT - pendingEvents.length;
      if (!available) return;
      eventsInFlight = true;
      try {
        const result = await fetchAgentSessionEvents(
          agentId,
          eventCursor,
          eventStreamId,
          ctl.signal,
          available,
          document.visibilityState === "hidden" && !activeSessionRef.current && !pendingEvents.length
            && !terminalQueuePendingRef.current ? TRAY_EVENT_WAIT_MS : 0,
        );
        if (cancelled) return;
        lastFeedContact = { agentId, at: performance.now() };
        const streamChanged = Boolean(
          eventStreamId && result.streamId && eventStreamId !== result.streamId,
        );
        if (result.streamId && !health.acceptStream(result)) return;
        if (result.reset || streamChanged) {
          pendingEvents.length = 0;
          snapshotEvents = null;
          // The replacement stream bootstraps active Sessions immediately.
          // Keep the last rendered queue until those events arrive so a
          // bridge restart cannot flash every device card off and back on.
        }
        eventCursor = result.cursor;
        eventStreamId = result.streamId;
        if (result.events.some(event => event?.session?.id)) health.activity();
        enqueueEvents(result.events);
      } catch {
        // Keep the cursor and retry. A successful response resumes or resets it.
      } finally {
        eventsInFlight = false;
        if (!cancelled && terminalQueuePendingRef.current) {
          dispatch({
            type: "tick_terminal",
            agentId,
            nowMs: Date.now(),
            displayEnabled,
            clearedAt,
          });
        }
      }
    };

    const refreshSnapshot = async () => {
      if (cancelled || snapshotInFlight) return;
      snapshotInFlight = true;
      const concurrentIds = new Set();
      snapshotEvents = concurrentIds;
      try {
        const nextSessions = await fetchAgentSessions(agentId, ctl.signal);
        if (!cancelled && snapshotEvents === concurrentIds) {
          lastFeedContact = { agentId, at: performance.now() };
          health.snapshot();
          dispatch({
            type: "replace_snapshot",
            agentId,
            value: nextSessions,
            concurrentIds,
            nowMs: Date.now(),
            displayEnabled,
            clearedAt,
          });
        }
      } catch {
        // Keep the last confirmed list while event delivery continues.
      } finally {
        snapshotEvents = null;
        snapshotInFlight = false;
      }
    };

    const scheduleEventPoll = () => {
      eventTimer = setTimeout(async () => {
        await pollEvents();
        if (!cancelled) scheduleEventPoll();
      }, P4_SESSION_EVENT_POLL_MS);
    };
    const scheduleSnapshotRefresh = () => {
      snapshotTimer = setTimeout(async () => {
        await refreshSnapshot();
        if (!cancelled) scheduleSnapshotRefresh();
      }, P4_SESSION_SNAPSHOT_POLL_MS);
    };

    void refreshSnapshot().then(() => {
      if (!cancelled) scheduleSnapshotRefresh();
    });
    void pollEvents().then(async () => {
      // Catch up from the initial cursor, independently of metadata scan time.
      await pollEvents();
      if (!cancelled) scheduleEventPoll();
    });

    const resume = () => {
      if (document.visibilityState !== "visible") return;
      // A live long poll already wakes on the next matching event. If between
      // requests, catch up immediately without starting a second timer chain.
      void pollEvents();
      void refreshSnapshot();
    };
    document.addEventListener("visibilitychange", resume);

    return () => {
      cancelled = true;
      document.removeEventListener("visibilitychange", resume);
      ctl.abort();
      pendingEvents.length = 0;
      if (eventTimer) clearTimeout(eventTimer);
      if (snapshotTimer) clearTimeout(snapshotTimer);
      if (drainTimer) clearTimeout(drainTimer);
    };
  }, [agentId, clearedAt, displayEnabled, health]);

  return { sessions, routingSessions, loaded, health };
}
