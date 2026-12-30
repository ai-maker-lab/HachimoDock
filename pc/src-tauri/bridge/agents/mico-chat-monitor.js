"use strict";
// MiCo's cloud chats have no task.attempt rows in the local daemon log.
// Only surface the current assistant's public reply while MiCo is followed.
const path = require("node:path");
const { spawn } = require("node:child_process");
const { displayText } = require("../hooks/workbuddy-display");

function replyPreview(value) {
  if (typeof value !== "string") return null;
  // Same window as MiMo Desktop. Redact before clipping to avoid exposing
  // partial credentials or hidden reasoning at the edge of a long response.
  const prose = displayText(value.replace(/[\x80-\x9f\u202a-\u202e\u2066-\u2069]/g, ""), 24000);
  if (!prose) return null;
  const chars = Array.from(prose);
  return { live: chars.length > 110 ? "…" + chars.slice(-109).join("") : prose,
    final: displayText(prose, 320) };
}

function createChatTracker(onState, now = Date.now) {
  // Key by the link's agent + conversation IDs. Titles and React row handles
  // are mutable and can be recycled when the user switches chats.
  const cards = new Map();
  const owners = new Map();
  const validKey = value => typeof value === "string" && /^[a-f0-9]{24}$/.test(value);
  function emit(row, state, event, at, preview = "") {
    row.last = at;
    row.state = state;
    row.displayed = preview;
    onState({ agent_id: "mico", session_id: "gui-" + row.key, session_title: row.title,
      ...(preview && { display_content: preview }),
      session_title_explicit: true, state, event, headless: true });
  }
  function clear(row, at) {
    emit(row, "idle", "mico_idle", at);
    cards.delete(row.key);
  }
  function tick(at = now()) {
    for (const row of cards.values()) {
      if (row.end != null ? at - row.end >= 60_000 : at - row.seen >= 12_000) clear(row, at);
    }
  }
  function update(sample, at, foreground) {
    const { phase, key, anchor } = sample;
    if (!validKey(key)) return;
    let row = cards.get(key);
    const title = foreground && typeof sample.title === "string"
      ? displayText(sample.title.replace(/[\x80-\x9f\u202a-\u202e\u2066-\u2069]/g, ""), 100)
      : row?.title;
    if (!title) return;
    const active = phase === "working";
    const settling = phase === "ready" || phase === "done";
    if (!active && !settling && !["attention", "error", "cancelled"].includes(phase)) return;
    if (anchor && (!validKey(anchor) || (owners.has(anchor) && owners.get(anchor) !== key))) return;
    // A previous completion label alone must never create a bubble. Background
    // status can only advance an existing card and never supplies any text.
    if (!row || row.end != null) {
      if (!foreground || !active) return;
      row = { key, title, seen: at, end: null, stableSince: null };
      cards.set(key, row);
      emit(row, "working", "mico_task_started", at);
    }
    if (row.title !== title) {
      row.title = title;
      row.last = -Infinity;
    }
    if (anchor && row.anchor && anchor !== row.anchor) {
      if (!foreground || !active || owners.has(anchor)) return;
      row = { key, title, seen: at, end: null, stableSince: null };
      cards.set(key, row);
      emit(row, "working", "mico_task_started", at);
    }
    row.seen = at;
    if (phase === "attention") {
      row.reply = null;
      row.stableSince = null;
      if (row.state !== "waiting_user" || at - row.last >= 25_000)
        emit(row, "waiting_user", "PermissionRequest", at);
      return;
    }
    if (active || settling) {
      const preview = foreground && validKey(anchor) && replyPreview(sample.reply);
      if (anchor) {
        row.anchor = anchor;
        if (owners.size >= 512) owners.delete(owners.keys().next().value);
        owners.set(anchor, key);
      }
      if (active) row.stableSince = null;
      if (preview) {
        if (preview.live !== row.reply?.live || preview.final !== row.reply?.final)
          row.stableSince = null;
        row.reply = preview;
      }
      const heartbeat = at - row.last >= 25_000;
      const text = row.reply?.live;
      if (text) {
        if (heartbeat || row.state !== "speaking" || (text !== row.displayed && at - row.last >= 300))
          emit(row, "speaking", "mico_reply", at, text);
      } else if (active && (heartbeat || row.state !== "working")) {
        emit(row, "working", "mico_running", at);
      }
      if (active) return;
      // Sidebar completion can precede the last paragraphs. Delay the one
      // terminal notification until the most recent preview has settled.
      row.stableSince ??= at;
      if (at - row.stableSince < (row.reply ? 1000 : 1800)) return;
    }
    row.end = at;
    if (phase === "error") emit(row, "error", "mico_failed", at);
    else if (phase === "cancelled") emit(row, "attention", "mico_cancelled", at);
    else emit(row, "done", "mico_done", at, row.reply?.final);
    row.reply = null;
  }
  function observe(sample) {
    const at = now();
    tick(at);
    if (!validKey(sample?.key)) return;
    for (const [key, phase] of Object.entries(sample.background || {})) {
      if (key !== sample.key && cards.has(key)) update({ key, phase }, at, false);
    }
    update(sample, at, true);
  }
  return { observe, tick, stop() {
    for (const row of cards.values()) clear(row, now());
    owners.clear();
  }};
}

function startWindowsChat({ onState, canDisplayReply, onUnavailable = () => {} }) {
  const tracker = createChatTracker(onState);
  const script = path.join(__dirname, "mico-chat-windows.ps1");
  const exe = path.join(process.env.SystemRoot || "C:\\Windows", "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  let child, stopped = false, retry = 0, last = 0;
  function start() {
    if (stopped || child || !canDisplayReply()) return;
    last = Date.now();
    const proc = spawn(exe, ["-NoProfile", "-NonInteractive", "-File", script, "-ParentId", String(process.pid)],
      { windowsHide: true, stdio: ["ignore","pipe","ignore"] });
    child = proc;
    let rest = "";
    proc.stdout.setEncoding("utf8");
    proc.stdout.on("data", chunk => {
      if (stopped || child !== proc || !canDisplayReply()) return;
      rest += chunk;
      if (rest.length > 320000) { rest = ""; proc.kill(); return; }
      let pos;
      while ((pos = rest.indexOf("\n")) >= 0) {
        const line = rest.slice(0, pos); rest = rest.slice(pos + 1);
        if (line.length > 150000) continue;
        try {
          const sample = JSON.parse(line);
          last = Date.now();
          tracker.observe(sample);
        } catch { /* No raw UI or child output in logs. */ }
      }
    });
    proc.on("error", () => {});
    proc.on("close", () => {
      if (child !== proc) return;
      child = null;
      retry = Date.now() + 5000;
      if (!stopped && canDisplayReply()) onUnavailable();
    });
  }
  start();
  const timer = setInterval(() => {
    if (!canDisplayReply()) {
      if (child && !child.killed) child.kill();
      tracker.stop();
      return;
    }
    tracker.tick();
    if (!child && Date.now() >= retry) start();
    if (child && Date.now() - last > 15000 && !child.killed) child.kill();
  }, 1000);
  timer.unref();
  return { stop() {
    stopped = true;
    clearInterval(timer);
    child?.kill();
    tracker.stop();
  }};
}

module.exports = { createChatTracker, startWindowsChat };
