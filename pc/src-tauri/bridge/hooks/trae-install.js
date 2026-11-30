"use strict";
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const { states } = require("./trae-hook");
function registerTraeHooks({ home = os.homedir(), nodeBin = process.execPath, platform = process.platform } = {}) {
  const quote = arg => "'" + arg.replace(/'/g, platform === "win32" ? "''" : "'\\''") + "'";
  const script = path.join(__dirname, "trae-hook.js");
  const command = (platform === "win32" ? "& " : "") + quote(nodeBin) + " " + quote(script) + " --hachimodock-trae-status-v1";
  let added = 0;
  for (const dir of [".trae-cn", ".trae"]) {
    const root = path.join(home, dir);
    if (!fs.existsSync(root) || !fs.lstatSync(root).isDirectory()) continue;
    const file = path.join(root, "hooks.json");
    let original = null;
    if (fs.existsSync(file)) {
      if (!fs.lstatSync(file).isFile()) throw new Error("TRAE Hook 配置不是常规文件");
      original = fs.readFileSync(file, "utf8");
    }
    const config = original === null ? {version: 1, hooks: {}} : JSON.parse(original);
    if ((config.version ?? 1) !== 1 || !config.hooks || typeof config.hooks !== "object" || Array.isArray(config.hooks))
      throw new Error("无法识别现有 TRAE Hook 配置");
    let changed = 0;
    for (const event of [...Object.keys(states), "Notification"]) {
      const groups = config.hooks[event] ?? [];
      if (!Array.isArray(groups)) throw new Error("无法识别现有 TRAE Hook 事件");
      if (groups.some(group => group?.hooks?.some(h => h.type === "command" && h.command === command))) continue;
      const ownGroup = g => Object.keys(g || {}).length === 1 && g.hooks?.length === 1
        && g.hooks[0]?.type === "command" && /[\\/]hooks[\\/]trae-hook\.js' --hachimodock-trae-status-v1$/.test(g.hooks[0].command);
      config.hooks[event] = [...groups.filter(g => !ownGroup(g)), {hooks: [{type: "command", command, timeout: 5}]}];
      changed++;
    }
    if (!changed) continue;
    const temp = path.join(root, "." + randomUUID() + ".tmp");
    try {
      fs.writeFileSync(temp, JSON.stringify(config, null, 2) + "\n", {flag: "wx", mode: 0o600});
      if (original !== (fs.existsSync(file) ? fs.readFileSync(file, "utf8") : null))
        throw new Error("TRAE Hook 配置刚有修改，请重试");
      fs.renameSync(temp, file);
    } finally { fs.rmSync(temp, {force:true}); }
    added += changed;
  }
  return {added};
}
module.exports = { registerTraeHooks };
