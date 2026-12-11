"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const { HOOK_STATES } = require("./qoder-hook");

const HOOK_NAME = "hachimodock-qoder-status";
const HOOK_MARKER_ARG = "--hachimodock-qoder-status-v1";
const QODER_DOTDIRS = [".qoder-cn", ".qoder"];
const QODER_HOOK_EVENTS = [...Object.keys(HOOK_STATES), "Notification"];

function isManagedHookEntry(entry) {
  if (!entry || typeof entry !== "object" || entry.type !== "command") return false;
  if (entry.name === HOOK_NAME) return true;
  if (Array.isArray(entry.args) && entry.args.includes(HOOK_MARKER_ARG)) return true;
  if (typeof entry.command === "string" && entry.command.includes(HOOK_MARKER_ARG)) return true;
  return false;
}

function isManagedHookGroup(group) {
  if (!group || typeof group !== "object" || Array.isArray(group)) return false;
  const keys = Object.keys(group);
  if (keys.length !== 1 || keys[0] !== "hooks") return false;
  return Array.isArray(group.hooks) && group.hooks.length === 1 && isManagedHookEntry(group.hooks[0]);
}

function matchesDesiredHook(entry, nodeBin, script) {
  return Boolean(
    entry
      && entry.type === "command"
      && entry.name === HOOK_NAME
      && entry.command === nodeBin
      && Array.isArray(entry.args)
      && entry.args.length === 2
      && entry.args[0] === script
      && entry.args[1] === HOOK_MARKER_ARG
      && entry.timeout === 5
  );
}

function registerQoderHooks({
  home = os.homedir(),
  nodeBin = process.execPath,
  hookScript = path.join(__dirname, "qoder-hook.js"),
} = {}) {
  const desiredEntry = {
    name: HOOK_NAME,
    type: "command",
    command: nodeBin,
    args: [hookScript, HOOK_MARKER_ARG],
    timeout: 5,
  };
  let added = 0;
  const updatedPaths = [];

  for (const dir of QODER_DOTDIRS) {
    const root = path.join(home, dir);
    if (!fs.existsSync(root) || !fs.lstatSync(root).isDirectory()) continue;

    const file = path.join(root, "settings.json");
    let original = null;
    if (fs.existsSync(file)) {
      if (!fs.lstatSync(file).isFile()) throw new Error("Qoder settings.json 不是常规文件");
      original = fs.readFileSync(file, "utf8");
    }

    const config = original === null ? {} : JSON.parse(original);
    if (!config || typeof config !== "object" || Array.isArray(config)) {
      throw new Error("无法识别现有 Qoder settings.json 配置");
    }
    if (config.hooks !== undefined && (!config.hooks || typeof config.hooks !== "object" || Array.isArray(config.hooks))) {
      throw new Error("无法识别现有 Qoder Hook 配置");
    }
    const hooks = config.hooks ? { ...config.hooks } : {};

    let changed = 0;
    for (const event of QODER_HOOK_EVENTS) {
      const groups = hooks[event] ?? [];
      if (!Array.isArray(groups)) {
        throw new Error(`无法识别现有 Qoder Hook 事件: ${event}`);
      }
      const alreadyCurrent = groups.some(
        (group) => Array.isArray(group?.hooks)
          && group.hooks.some((entry) => matchesDesiredHook(entry, nodeBin, hookScript))
      );
      const staleManagedCount = groups.filter(
        (group) => isManagedHookGroup(group) && !matchesDesiredHook(group.hooks[0], nodeBin, hookScript)
      ).length;
      if (alreadyCurrent && staleManagedCount === 0) continue;

      const preserved = groups.filter((group) => !isManagedHookGroup(group));
      hooks[event] = [...preserved, { hooks: [desiredEntry] }];
      changed++;
    }

    if (!changed) continue;
    const nextConfig = { ...config, hooks };
    const temp = path.join(root, `.${randomUUID()}.tmp`);
    try {
      fs.writeFileSync(temp, JSON.stringify(nextConfig, null, 2) + "\n", { flag: "wx", mode: 0o600 });
      const current = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : null;
      if (original !== current) {
        throw new Error("Qoder settings.json 刚有修改，请重试");
      }
      fs.renameSync(temp, file);
    } finally {
      fs.rmSync(temp, { force: true });
    }
    added += changed;
    updatedPaths.push(file);
  }

  return { added, updatedPaths };
}

module.exports = {
  HOOK_MARKER_ARG,
  HOOK_NAME,
  QODER_DOTDIRS,
  QODER_HOOK_EVENTS,
  registerQoderHooks,
};
