"use strict";
const { createHash } = require("node:crypto");
const { spawn } = require("node:child_process");
const path = require("node:path");
const { displayText } = require("../hooks/workbuddy-display");

function openWindowsStream(keys, receive) {
  const exe = path.join(process.env.SystemRoot || "C:\\Windows", "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  const script = path.join(__dirname, "minimax-chat-windows.ps1");
  const child = spawn(exe, ["-NoProfile", "-NonInteractive", "-File", script, "-ParentId", String(process.pid),
    "-Keys", keys.join(",")], { windowsHide: true, stdio: ["ignore", "pipe", "ignore"] });
  let buffer = "";
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", chunk => {
    buffer += chunk;
    if (buffer.length > 320000) { buffer = ""; child.kill(); return; }
    for (let i; (i = buffer.indexOf("\n")) >= 0;) {
      const line = buffer.slice(0, i);
      buffer = buffer.slice(i + 1);
      try { receive(JSON.parse(line)); } catch { /* Never log raw window content. */ }
    }
  });
  child.on("error", () => {});
  return child;
}

// Session IDs do not appear in the MiniMax window. Only allow a title
// unique across visible sessions, and scope each reader to exact turn IDs.
// A late callback from a previous turn must never advance its replacement.
function createMiniMaxStream(canDisplayReply, onChange, open = openWindowsStream) {
  let current, nextAttempt = 0;
  const samples = new Map();

  function stop() {
    const old = current;
    current = undefined;
    samples.clear();
    old?.child?.kill();
  }

  function sync(rows, now) {
    const targets = new Map();
    if (canDisplayReply()) {
      for (const row of rows) {
        if (!row.uniqueTitle || !row.title?.trim()) continue;
        const key = createHash("sha256").update(row.title.trim()).digest("hex");
        targets.set(key, targets.has(key) ? null : row);
      }
    }
    for (const [key, row] of targets) if (!row) targets.delete(key);
    const identity = JSON.stringify(Array.from(targets, ([key, row]) => [key, row.session, row.turn]));
    if (current?.identity === identity && now - current.seen < 15000) return;
    stop();
    if (!targets.size || now < nextAttempt) return;
    const reader = current = { identity, seen: now };
    reader.child = open([...targets.keys()], sample => {
      if (reader !== current || !canDisplayReply()) return;
      reader.seen = Date.now();
      const row = targets.get(sample?.key);
      if (!row || typeof sample.text !== "string" || sample.text.length > 24000) return;
      const safe = displayText(sample.text.replace(/[\x80-\x9f\u202a-\u202e\u2066-\u2069]/g, ""), 24000);
      if (!safe) return;
      const chars = Array.from(safe);
      const text = chars.length > 110 ? "…" + chars.slice(-109).join("") : safe;
      if (samples.get(row.session)?.text === text) return;
      samples.set(row.session, { text, title: row.title, turn: row.turn, at: reader.seen });
      onChange();
    });
    reader.child.once("close", () => {
      if (current !== reader) return;
      current = undefined;
      samples.clear();
      nextAttempt = Date.now() + 5000;
    });
  }

  function preview(row) {
    const sample = samples.get(row.session);
    return sample?.turn === row.turn && sample.title === row.title && canDisplayReply() ? sample : undefined;
  }

  return { sync, preview, stop };
}

module.exports = { createMiniMaxStream };
