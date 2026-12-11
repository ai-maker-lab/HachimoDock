"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

const MAX_TAIL_BYTES = 256 * 1024;
const MAX_PROJECT_SCAN_DIRS = 256;
const SESSION_ID_PATTERN = /^[A-Za-z0-9_-]{1,128}$/;

function displayText(value, limit = 320) {
  if (typeof value !== "string") return "";
  const text = value
    .slice(0, 24000)
    .replace(/<(think|thinking|analysis)>[\s\S]*?(?:<\/\1>|$)/gi, " ")
    .replace(/```[\s\S]*?(?:```|$)/g, "[代码省略]")
    .replace(/-----BEGIN [^-]*PRIVATE KEY-----[\s\S]*?(?:-----END [^-]*PRIVATE KEY-----|$)/g, "[敏感信息已隐藏]")
    .replace(/\b(?:sk-|ark-)[a-zA-Z0-9_-]{12,}/g, "[密钥已隐藏]")
    .replace(/\b(Bearer)\s+\S+/gi, "$1 [已隐藏]")
    .replace(
      /\b(api[_-]?key|access[_-]?token|refresh[_-]?token|password|secret)\b["']?\s*[:=]\s*(?:"(?:\\[\s\S]|[^"\\])*(?:"|$)|'(?:\\[\s\S]|[^'\\])*(?:'|$)|[^\s,"'}]+)/gi,
      "$1=[已隐藏]"
    )
    .replace(/(?:\/Users\/|\/home\/|[A-Z]:\\Users\\)[^\s"'<>，。；]+/gi, "[本地路径]")
    .replace(/[\u0000-\u001f\u007f]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
  const chars = Array.from(text);
  return chars.length > limit ? chars.slice(0, limit - 1).join("") + "…" : text;
}

function isInternalQoderPrompt(text) {
  if (typeof text !== "string" || !text.trim()) return false;
  return /^Session title:[\s\S]*\bContext source:\s*Bounded message material\b/i.test(text)
    || /^Context source:\s*Bounded message material\b/i.test(text);
}

function defaultQoderProjectRoots(home = os.homedir()) {
  return [
    path.join(home, ".qoder-cn", "projects"),
    path.join(home, ".qoder", "projects"),
  ];
}

function isPathWithin(rootDir, filePath) {
  try {
    const resolvedRoot = fs.realpathSync(rootDir);
    const resolvedFile = fs.realpathSync(filePath);
    const rel = path.relative(resolvedRoot, resolvedFile);
    return Boolean(rel && !rel.startsWith(".." + path.sep) && rel !== ".." && !path.isAbsolute(rel));
  } catch {
    return false;
  }
}

function resolveQoderTranscriptPath({
  transcriptPath = "",
  sessionId = "",
  projectKey = "",
  home = os.homedir(),
  projectRoots = defaultQoderProjectRoots(home),
} = {}) {
  const id = typeof sessionId === "string" ? sessionId.trim() : "";
  if (!SESSION_ID_PATTERN.test(id)) return "";

  const expectedName = `${id}.jsonl`;

  if (typeof transcriptPath === "string" && transcriptPath.trim()) {
    const candidate = transcriptPath.trim();
    try {
      const resolved = fs.realpathSync(candidate);
      if (path.basename(resolved) === expectedName && projectRoots.some((root) => isPathWithin(root, resolved))) {
        return resolved;
      }
    } catch {}
  }

  if (typeof projectKey === "string" && projectKey.trim() && !projectKey.includes("..") && !projectKey.includes("/") && !projectKey.includes("\\")) {
    for (const root of projectRoots) {
      const candidate = path.join(root, projectKey.trim(), expectedName);
      try {
        const resolved = fs.realpathSync(candidate);
        if (path.basename(resolved) === expectedName && isPathWithin(root, resolved)) {
          return resolved;
        }
      } catch {}
    }
  }

  // Qoder can resume an existing session under the generic "-" log directory
  // or invoke the Stop hook without transcript_path. Scan bounded project dirs
  // under projectRoots so we still locate `<sessionId>.jsonl` safely.
  let bestPath = "";
  let bestMtimeMs = -1;
  for (const root of projectRoots) {
    let entries;
    try {
      entries = fs.readdirSync(root, { withFileTypes: true });
    } catch {
      continue;
    }
    let scanned = 0;
    for (const entry of entries) {
      if (scanned >= MAX_PROJECT_SCAN_DIRS) break;
      if (!entry.isDirectory()) continue;
      scanned += 1;
      const candidate = path.join(root, entry.name, expectedName);
      try {
        const stat = fs.lstatSync(candidate);
        if (!stat.isFile()) continue;
        const resolved = fs.realpathSync(candidate);
        if (path.basename(resolved) !== expectedName || !isPathWithin(root, resolved)) continue;
        if (stat.mtimeMs > bestMtimeMs) {
          bestMtimeMs = stat.mtimeMs;
          bestPath = resolved;
        }
      } catch {}
    }
  }

  return bestPath;
}

function readTailRows(filePath) {
  let fd;
  try {
    const expected = fs.lstatSync(filePath);
    if (!expected.isFile()) return [];
    fd = fs.openSync(
      filePath,
      fs.constants.O_RDONLY | (fs.constants.O_NOFOLLOW || 0) | (fs.constants.O_NONBLOCK || 0)
    );
    const stat = fs.fstatSync(fd);
    if (!stat.isFile() || stat.dev !== expected.dev || stat.ino !== expected.ino) return [];
    const length = Math.min(stat.size, MAX_TAIL_BYTES);
    if (length <= 0) return [];
    const start = stat.size - length;
    const buffer = Buffer.alloc(length);
    const read = fs.readSync(fd, buffer, 0, length, start);
    const lines = buffer.subarray(0, read).toString("utf8").split("\n");
    if (start > 0) {
      const boundary = Buffer.alloc(1);
      if (fs.readSync(fd, boundary, 0, 1, start - 1) !== 1 || boundary[0] !== 0x0a) lines.shift();
    }
    if (read < length) lines.pop();
    const rows = [];
    for (const raw of lines) {
      const line = raw.trim();
      if (!line) continue;
      try {
        const parsed = JSON.parse(line);
        if (parsed && typeof parsed === "object") rows.push(parsed);
      } catch {}
    }
    return rows;
  } catch {
    return [];
  } finally {
    if (fd !== undefined) {
      try { fs.closeSync(fd); } catch {}
    }
  }
}

function extractMessageText(message) {
  if (!message || typeof message !== "object") return "";
  const content = message.content;
  if (typeof content === "string") return content;
  if (!Array.isArray(content)) return "";
  return content
    .filter((block) => block && typeof block === "object" && block.type === "text" && typeof block.text === "string")
    .map((block) => block.text)
    .join("\n");
}

function isUserPromptRow(row) {
  if (!row || row.type !== "user") return false;
  const msg = row.message;
  if (!msg || typeof msg !== "object" || msg.role !== "user") return false;
  if (typeof msg.content === "string") return Boolean(msg.content.trim());
  if (!Array.isArray(msg.content)) return false;
  return msg.content.some(
    (block) => block && typeof block === "object" && block.type === "text" && typeof block.text === "string" && block.text.trim()
  );
}

function readQoderTranscriptMeta(options = {}) {
  const filePath = resolveQoderTranscriptPath(options);
  if (!filePath) return { exists: false, reply: "", title: "" };

  const rows = readTailRows(filePath);
  let reply = "";
  let title = "";
  let hitUserPromptBeforeReply = false;

  for (let i = rows.length - 1; i >= 0; i--) {
    const row = rows[i];
    if (!title && row.type === "last-prompt" && typeof row.lastPrompt === "string") {
      title = displayText(row.lastPrompt, 80);
    }
    if (!reply && !hitUserPromptBeforeReply) {
      if (isUserPromptRow(row)) {
        hitUserPromptBeforeReply = true;
      } else if (row.type === "assistant" && row.message?.role === "assistant") {
        const text = displayText(extractMessageText(row.message), 320);
        if (text) reply = text;
      }
    }
    if (reply && title) break;
  }

  if (!title) {
    for (let i = 0; i < rows.length; i++) {
      const row = rows[i];
      if (!isUserPromptRow(row)) continue;
      const text = displayText(extractMessageText(row.message), 80);
      if (text) {
        title = text;
        break;
      }
    }
  }

  return { exists: true, reply, title };
}

module.exports = {
  defaultQoderProjectRoots,
  displayText,
  isInternalQoderPrompt,
  readQoderTranscriptMeta,
  resolveQoderTranscriptPath,
};
