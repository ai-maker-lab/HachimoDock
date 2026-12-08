"use strict";
/**
 * [Input] MiCO Desktop profile logs (`~/.mico/profiles/<profile>/daemon.log`).
 * [Output] A state-only `mico` adapter: availability for the agent bus, live task sessions from the status tracker, and an explicit "voice input unsupported" reply.
 * [Pos] MiCO channel adapter; status arrives through agents/mico-monitor.js, not through this adapter.
 * [Sync] Keep the agent id equal to the monitor `agent_id` ("mico").
 */
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

function micoProfilesDir(env = process.env, home = os.homedir()) {
  return path.join(env.MICO_HOME || path.join(home, ".mico"), "profiles");
}

class MicoAdapter extends BaseAdapter {
  constructor(options = {}) {
    super({ agentId: "mico", log: options.log });
    this.profilesDir = micoProfilesDir(options.env || process.env, options.home || os.homedir());
  }
  async isAvailable() {
    let installed = false;
    try {
      installed = fs.readdirSync(this.profilesDir, { withFileTypes: true })
        .some((entry) => entry.isDirectory() && fs.existsSync(path.join(this.profilesDir, entry.name, "daemon.log")));
    } catch {}
    return {
      ready: installed,
      reason: installed
        ? "支持 MiCO 任务状态与气泡跟随；暂不支持从设备向 MiCO 发送语音"
        : "未检测到 MiCO Desktop 运行日志",
    };
  }
  // Live task sessions come from the monitor through the status tracker.
  async listSessions() { return []; }
  async openNew() { throw new Error("请在 MiCO 中新建任务"); }
  async *inject() {
    yield {
      kind: "error",
      code: "AGENT_INPUT_UNSUPPORTED",
      message: "MiCO 目前只支持任务状态跟随，暂不支持从设备发送语音或指令；不会转发到其他 Agent。",
    };
  }
}
module.exports = { MicoAdapter, micoProfilesDir };
