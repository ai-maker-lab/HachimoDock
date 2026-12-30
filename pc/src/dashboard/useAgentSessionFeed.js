/**
 * [Input] Followed Agent id, conversation visibility, the scoped clear time, and ordered native Agent Bus frames.
 * [Output] Agent-isolated routing Sessions, scoped native resume state and the device-visible active/terminal queue.
 * [Pos] Native subscription and renderer-side session projection.
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md` and `pc/src/.folder.md`.
 */

import { useEffect, useMemo, useReducer, useRef } from "react";
import { Channel, invoke } from "@tauri-apps/api/core";
import { isTerminalDeviceSession } from "../lib/session-display.js";
import {
  AGENT_SESSION_FEED_INITIAL_STATE,
  EMPTY_SESSIONS,
  agentSessionFeedReducer,
  dispatchSessionTurn,
  queueSessionEvents,
} from "./agent-session-feed-state.js";

export const P4_FEED_HEALTH_WINDOW_MS = 3500;
const TERMINAL_TICK_MS = 750;
const FEED_STALE_MS = 9000;
const MAX_RESUBSCRIBE_MS = 30_000;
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
  let resume = null, snapshotSeen = false;
  function fresh() {
    if (confirmedAt === null || waitingForSnapshot) return false;
    const age = clock() - confirmedAt;
    return age >= 0 && age < FEED_STALE_MS;
  }
  return {
    fresh,
    get confirmed() { return confirmedAt !== null; },
    get generation() { return generation; },
    get resume() { return streamId && resume?.streamId === streamId ? resume : null; },
    get resumePending() { return Boolean(resume && (!streamId || !snapshotSeen)); },
    disconnect() {
      waitingForSnapshot = true;
      snapshotSeen = false;
      streamId = "";
      cursor = 0;
      resume = null;
    },
    acceptResume(value) {
      if (value?.agentId === agentId && value.streamId) resume = value;
    },
    get checkpoint() { return fresh() && streamId ? { streamId, cursor } : null; },
    acceptStream(result) {
      if (!result.streamId || !Number.isSafeInteger(result.cursor) || result.cursor < 0) return false;
      if (result.reset || (streamId && result.streamId !== streamId)) {
        waitingForSnapshot = true;
        resume = null;
        snapshotSeen = false;
        generation++;
      } else if (result.cursor < cursor) return false;
      streamId = result.streamId;
      cursor = result.cursor;
      return true;
    },
    snapshot() {
      snapshotSeen = true;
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

// A delayed channel callback after a suspended WebView must never turn old
// data into a fresh display lease. Native IPC preserves frame order.
export function attachAgentFeed(agentId, receive, {
  call = invoke,
  makeChannel = callback => new Channel(callback),
  clock = Date.now,
  id = () => globalThis.crypto.getRandomValues(new Uint32Array(4)).join("-"),
  visibility = globalThis.document,
  onDisconnect = () => {},
} = {}) {
  let closed = false;
  let subscriptionId = null;
  let timer;
  let deadline = 0;
  let failures = 0;

  function arm(delay) {
    clearTimeout(timer);
    deadline = clock() + delay;
    if (!closed && !visibility?.hidden) timer = setTimeout(check, delay);
  }
  function check() {
    clearTimeout(timer);
    if (closed || visibility?.hidden) return;
    const remaining = deadline - clock();
    if (remaining > 0 && remaining <= MAX_RESUBSCRIBE_MS) {
      timer = setTimeout(check, remaining);
      return;
    }
    if (subscriptionId) {
      retire();
      onDisconnect();
      failures = Math.min(5, failures + 1);
    }
    start();
  }
  function retire() {
    const old = subscriptionId;
    subscriptionId = null;
    if (old) void call("unsubscribe_agent_session_feed", { subscriptionId: old }).catch(() => {});
  }
  function start() {
    const current = subscriptionId = id();
    const channel = makeChannel(frame => {
      const age = clock() - frame?.observedAt;
      if (closed || subscriptionId !== current || frame?.agentId !== agentId
          || !Number.isFinite(age) || age < 0 || age >= 3000) return;
      // Scans can repeatedly start and empty deltas can keep arriving
      // while snapshots fail. Only a complete read renews this deadline.
      if (frame.kind === "snapshot" && frame.data?.agentId === agentId && Array.isArray(frame.data.sessions)) {
        failures = 0;
        arm(FEED_STALE_MS);
      }
      receive(frame);
    });
    arm(Math.min(MAX_RESUBSCRIBE_MS, FEED_STALE_MS * (2 ** failures)));
    call("subscribe_agent_session_feed", { agentId, subscriptionId: current, channel }).catch(() => {
      if (closed || subscriptionId !== current) return;
      retire();
      onDisconnect();
      arm(Math.min(MAX_RESUBSCRIBE_MS, 1500 * (2 ** failures)));
      failures = Math.min(5, failures + 1);
    });
  }
  visibility?.addEventListener("visibilitychange", check);
  start();
  return () => {
    closed = true;
    clearTimeout(timer);
    visibility?.removeEventListener("visibilitychange", check);
    retire();
  };
}

export function useAgentSessionFeed({ agentId, displayEnabled, clearedAt }) {
  const [state, dispatch] = useReducer(
    agentSessionFeedReducer,
    AGENT_SESSION_FEED_INITIAL_STATE,
  );
  const pin = useRef(null);
  const previousAgentIdRef = useRef("");
  const health = useMemo(() => createSessionHealth(agentId), [agentId]);
  const terminalQueuePendingRef = useRef(false);
  const matchesAgent = state.agentId === agentId;
  const sessions = matchesAgent ? state.sessions : EMPTY_SESSIONS;
  const mergedSessions = matchesAgent ? state.routingSessions : EMPTY_SESSIONS;
  const routingSessions = useMemo(() => mergedSessions.filter(session => !session.sessionClosed), [mergedSessions]);
  const loaded = matchesAgent && state.loaded;

  terminalQueuePendingRef.current = sessions.some(isTerminalDeviceSession);

  useEffect(() => {
    if (previousAgentIdRef.current === agentId) return;
    previousAgentIdRef.current = agentId;
    dispatch({ type: "reset" });
  }, [agentId]);

  useEffect(() => {
    if (!agentId) return undefined;

    let cancelled = false;
    let eventStreamId = "";
    let recovering = false;
    let snapshotEvents = null;
    let drainTimer = null;
    let draining = false;
    const pendingEvents = [];

    const pinned = () => pin.current?.agent === agentId ? pin.current.id : undefined;
    const applyEvent = event => {
      snapshotEvents?.add(event.session.id);
      dispatch({
        type: "apply_event", pinnedId: pinned(),
        agentId,
        value: event.session,
        // A queued event may already be older than the terminal hold.
        // Its source stamp belongs to the row, never to the display clock.
        nowMs: Date.now(),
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

    const detach = attachAgentFeed(agentId, ({ kind, data: result }) => {
      if (kind === "scanning") {
        snapshotEvents = new Set(pendingEvents.map(event => event.session.id));
        return;
      }
      if (result?.agentId !== agentId) return;
      if (kind === "resume") {
        // A resume alone never loads the queue or renews a voice target.
        health.acceptResume(result);
      } else if (kind === "snapshot") {
        if (!Array.isArray(result.sessions)) return;
        lastFeedContact = { agentId, at: performance.now() };
        health.snapshot();
        dispatch({
          type: "replace_snapshot", pinnedId: pinned(),
          agentId,
          value: result.sessions,
          bootstrapEvents: recovering ? pendingEvents.splice(0) : undefined,
          concurrentIds: snapshotEvents || new Set(),
          nowMs: Date.now(),
          displayEnabled,
          clearedAt,
        });
        recovering = false;
        snapshotEvents = null;
      } else if (kind === "events") {
        if (!Array.isArray(result.events) || !health.acceptStream(result)) return;
        lastFeedContact = { agentId, at: performance.now() };
        const streamChanged = eventStreamId && eventStreamId !== result.streamId;
        if (result.reset || streamChanged) {
          pendingEvents.length = 0;
          snapshotEvents = null;
        }
        eventStreamId = result.streamId;
        // A replacement channel bootstraps its cursor and a full scan
        // concurrently. Hold one bounded page for the snapshot reducer so
        // a just-started task cannot be lost or authorize an old card.
        if (recovering) {
          queueSessionEvents(pendingEvents, result.events, () => {});
          return;
        }
        if (result.events.some(event => event?.session?.id)) health.activity();
        for (const event of result.events) if (event?.session?.id) snapshotEvents?.add(event.session.id);
        enqueueEvents(result.events);
      }
    }, {
      onDisconnect() {
        recovering = true;
        health.disconnect();
        eventStreamId = "";
        snapshotEvents = null;
        pendingEvents.length = 0;
        clearTimeout(drainTimer);
        draining = false;
      },
    });
    // Terminal cards age locally even if the Bridge is offline.
    const terminalTimer = setInterval(() => {
      if (terminalQueuePendingRef.current) {
        dispatch({ type: "tick_terminal", pinnedId: pinned(), agentId, nowMs: Date.now(), displayEnabled, clearedAt });
      }
    }, TERMINAL_TICK_MS);
    return () => {
      cancelled = true;
      detach();
      pendingEvents.length = 0;
      clearInterval(terminalTimer);
      if (drainTimer) clearTimeout(drainTimer);
    };
  }, [agentId, clearedAt, displayEnabled, health]);

  return { sessions, routingSessions, loaded, health, pin, overflow: matchesAgent ? state.overflow || 0 : 0 };
}
