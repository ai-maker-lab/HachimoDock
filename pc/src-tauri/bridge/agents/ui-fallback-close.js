"use strict";

// Shared by the DoubaoWork / QianwenWork accessibility (UI) fallbacks.
// The UI scripts print a full snapshot while a chat is visible, a closed marker
// ({ appRunning: true, pid }) when the app runs but no chat is readable, and
// null when the app is not running. After an active turn, a few consecutive
// empty polls must clear the published state instead of leaving it "working".

const ACTIVE_STATES = new Set(["working", "speaking", "waiting_user"]);
const SESSION_ID_RE = /^[a-zA-Z0-9_-]{1,128}$/;

function validPid(value) {
  const pid = Number(value);
  return Number.isSafeInteger(pid) && pid > 0 ? pid : 0;
}

function createUiFallbackCloseTracker({ agentId, threshold = 2 } = {}) {
  let active = null;
  let pid = 0;
  let emptyPolls = 0;

  return {
    get agentPid() {
      return pid;
    },
    // Call with every valid chat snapshot.
    noteSnapshot(snapshot) {
      emptyPolls = 0;
      if (!snapshot || typeof snapshot !== "object") return;
      const snapshotPid = validPid(snapshot.pid);
      if (snapshotPid) pid = snapshotPid;
      if (ACTIVE_STATES.has(snapshot.state) && SESSION_ID_RE.test(String(snapshot.sessionId || ""))) {
        active = {
          sessionId: snapshot.sessionId,
          sessionTitle: typeof snapshot.sessionTitle === "string" ? snapshot.sessionTitle : "",
        };
      } else {
        active = null;
      }
    },
    // Call with the parsed output of a poll that had no readable chat
    // (null when the app is gone, { appRunning: true } when only the chat closed).
    // Returns a clearing payload once the threshold is reached, otherwise null.
    noteEmpty(raw) {
      const appRunning = Boolean(raw && typeof raw === "object" && raw.appRunning === true);
      const rawPid = appRunning ? validPid(raw.pid) : 0;
      if (rawPid) pid = rawPid;
      if (!active) {
        if (!appRunning) pid = 0;
        return null;
      }
      emptyPolls += 1;
      if (emptyPolls < threshold) return null;
      const state = appRunning ? "idle" : "sleeping";
      const payload = {
        agent_id: agentId,
        session_id: active.sessionId,
        ...(active.sessionTitle ? { session_title: active.sessionTitle } : {}),
        state,
        event: appRunning ? "ChatClosed" : "SessionEnd",
        display_content: "",
        completed_work: false,
        ...(pid ? { agent_pid: pid } : {}),
      };
      active = null;
      emptyPolls = 0;
      if (!appRunning) pid = 0;
      return payload;
    },
  };
}

module.exports = { createUiFallbackCloseTracker };
