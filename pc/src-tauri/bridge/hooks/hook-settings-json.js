"use strict";

// Shared JSON helpers for the legacy hook installers (Claude Code, CodeBuddy,
// Cursor, Gemini). They must never wipe a user's existing hooks: a config whose
// shape we do not understand is reported as an error instead of rewritten.

const fs = require("fs");

function isPlainObject(value) {
  return Boolean(value) && typeof value === "object" && !Array.isArray(value);
}

/**
 * Read a hook settings JSON file. Missing file -> {}. Strips a UTF-8 BOM
 * (Windows PowerShell / Notepad), and requires both the root and `hooks`
 * (when present) to be plain objects. Always returns settings with a plain
 * object `hooks`.
 */
function readHookSettingsJson(filePath, label = "settings.json") {
  let settings = {};
  try {
    const raw = fs.readFileSync(filePath, "utf-8").replace(/^\uFEFF/, "");
    settings = JSON.parse(raw);
  } catch (err) {
    if (err.code !== "ENOENT") {
      throw new Error(`Failed to read ${label}: ${err.message}`);
    }
  }
  if (!isPlainObject(settings)) {
    throw new Error(`Failed to read ${label}: top-level value must be a JSON object`);
  }
  if (settings.hooks === undefined || settings.hooks === null) {
    settings.hooks = {};
  } else if (!isPlainObject(settings.hooks)) {
    throw new Error(`Failed to read ${label}: "hooks" must be a JSON object`);
  }
  return settings;
}

/** Normalize an event's hook list to an array, keeping a single object entry. */
function normalizeEventHooks(value) {
  if (Array.isArray(value)) return value;
  return isPlainObject(value) ? [value] : [];
}

module.exports = { isPlainObject, normalizeEventHooks, readHookSettingsJson };
