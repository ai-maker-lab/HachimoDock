"use strict";
const { execFile } = require("node:child_process");
const path = require("node:path");
const { createUiFallbackCloseTracker } = require("./ui-fallback-close");

function startDoubaoWorkMonitor({
  enabled,
  onState,
  platform = process.platform,
  interval = 1600,
  execFile: execFileFn = execFile,
}) {
  if (!enabled || !["darwin","win32"].includes(platform)) return { stop() {} };
  const windows = platform === "win32";
  const file = path.join(__dirname, windows ? "doubao-work-windows.ps1" : "doubao-work-macos.jxa");
  const binary = windows ? "powershell.exe" : "/usr/bin/osascript";
  const args = windows ? ["-NoProfile","-NonInteractive","-File", file] : ["-l","JavaScript",file];
  let child, timer, previous = "", stopped = false;
  let delay = interval;
  let activeSession = null;
  let sawTransientLocal = false;
  const closeTracker = createUiFallbackCloseTracker({ agentId:"doubao-work" });
  function poll() {
    child = execFileFn(binary, args, {windowsHide:true, timeout:6000, maxBuffer:8192}, (error, stdout) => {
      child = null;
      if (stopped) return;
      let snapshot;
      try { if (!error) snapshot = JSON.parse(stdout); } catch {}
      const isTransientLocal = Boolean(snapshot && (
        snapshot.transient === true
        || (typeof snapshot.sessionId === "string" && /^local_/i.test(snapshot.sessionId))
      ));
      if (isTransientLocal) {
        sawTransientLocal = true;
        delay = Math.min(interval, 600);
      } else if (snapshot && /^[a-zA-Z0-9_-]{1,128}$/.test(snapshot.sessionId)
          && ["working","speaking","done"].includes(snapshot.state)) {
        delay = interval;
        closeTracker.noteSnapshot(snapshot);
        const content = String(snapshot.content || "").trim().slice(0,240);
        const sessionTitle = typeof snapshot.sessionTitle === "string"
          ? snapshot.sessionTitle.trim().slice(0,120)
          : "";
        const agentPid = closeTracker.agentPid;
        if (activeSession && activeSession.sessionId !== snapshot.sessionId) {
          onState({
            agent_id: "doubao-work",
            session_id: activeSession.sessionId,
            ...(activeSession.sessionTitle ? { session_title: activeSession.sessionTitle } : {}),
            state: "idle",
            event: "ChatClosed",
            display_content: "",
            completed_work: false,
            ...(agentPid ? { agent_pid: agentPid } : {}),
          });
          activeSession = null;
        }
        const key = JSON.stringify([snapshot.sessionId,sessionTitle,snapshot.state,content]);
        if (key !== previous) {
          if (sawTransientLocal && snapshot.state === "done") {
            onState({
              agent_id: "doubao-work",
              session_id: snapshot.sessionId,
              ...(sessionTitle ? { session_title: sessionTitle } : {}),
              state: "working",
              event: "UserPromptSubmit",
              display_content: "正在处理",
              completed_work: false,
              ...(agentPid ? { agent_pid: agentPid } : {}),
            });
          }
          previous = key;
          onState({ agent_id:"doubao-work", session_id:snapshot.sessionId,
            ...(sessionTitle ? { session_title:sessionTitle } : {}),
            state:snapshot.state,
            event:{working:"UserPromptSubmit",speaking:"AssistantOutput",done:"Stop"}[snapshot.state],
            display_content:content, completed_work:snapshot.state === "done",
            ...(agentPid ? { agent_pid:agentPid } : {}) });
        }
        sawTransientLocal = false;
        activeSession = (snapshot.state === "working" || snapshot.state === "speaking")
          ? { sessionId: snapshot.sessionId, sessionTitle }
          : null;
      } else {
        // A failed/timed-out script run says nothing about the app; only count
        // real empty/closed snapshots towards clearing a stale active turn.
        if (!error) {
          sawTransientLocal = false;
          const cleared = closeTracker.noteEmpty(snapshot);
          if (cleared) {
            previous = "";
            activeSession = null;
            onState(cleared);
          }
        }
        // Back off moderately when the app is closed or no conversation is visible,
        // while staying responsive when a new chat opens.
        delay = Math.min(delay * 2, interval * 3);
      }
      timer = setTimeout(poll, delay);
      timer.unref();
    });
  }
  poll();
  return { stop() { stopped = true; clearTimeout(timer); if (child) child.kill(); } };
}
module.exports = { startDoubaoWorkMonitor };
