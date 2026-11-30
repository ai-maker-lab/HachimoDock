"use strict";
const { execFile } = require("node:child_process");
const path = require("node:path");

function startDoubaoWorkMonitor({ enabled, onState, platform = process.platform, interval = 1600 }) {
  if (!enabled || !["darwin","win32"].includes(platform)) return { stop() {} };
  const windows = platform === "win32";
  const file = path.join(__dirname, windows ? "doubao-work-windows.ps1" : "doubao-work-macos.jxa");
  const binary = windows ? "powershell.exe" : "/usr/bin/osascript";
  const args = windows ? ["-NoProfile","-NonInteractive","-File", file] : ["-l","JavaScript",file];
  let child, timer, previous = "", stopped = false;
  let delay = interval;
  function poll() {
    child = execFile(binary, args, {windowsHide:true, timeout:6000, maxBuffer:8192}, (error, stdout) => {
      child = null;
      if (stopped) return;
      let snapshot;
      try { if (!error) snapshot = JSON.parse(stdout); } catch {}
      if (snapshot && /^[a-zA-Z0-9_-]{1,128}$/.test(snapshot.sessionId)
          && ["working","speaking","done"].includes(snapshot.state)) {
        delay = interval;
        const content = String(snapshot.content || "").trim().slice(0,240);
        const key = JSON.stringify([snapshot.sessionId,snapshot.state,content]);
        if (key !== previous) {
          previous = key;
          onState({ agent_id:"doubao-work", session_id:snapshot.sessionId, state:snapshot.state,
            event:{working:"UserPromptSubmit",speaking:"AssistantOutput",done:"Stop"}[snapshot.state],
            display_content:content, completed_work:snapshot.state === "done" });
        }
      } else {
        // Back off when the app is closed or no conversation is visible.
        delay = Math.min(delay * 2, interval * 8);
      }
      timer = setTimeout(poll, delay);
      timer.unref();
    });
  }
  poll();
  return { stop() { stopped = true; clearTimeout(timer); if (child) child.kill(); } };
}
module.exports = { startDoubaoWorkMonitor };
