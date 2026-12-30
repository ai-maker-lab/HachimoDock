"use strict";
/**
 * [Input] MiCO Desktop profile logs (`~/.mico/profiles/<profile>/daemon.log`).
 * [Output] A state-only `mico` adapter: availability for the agent bus, live task sessions from the status tracker, and an explicit "voice input unsupported" reply.
 * [Pos] MiCO channel adapter; status arrives through agents/mico-monitor.js, not through this adapter.
 * [Sync] Keep the agent id equal to the monitor `agent_id` ("mico").
 */
const { findDaemonLog } = require("../../../../agents/mico-monitor");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

function micoProfilesDir(env = process.env, home = os.homedir()) {
  return path.join(env.MICO_HOME || path.join(home, ".mico"), "profiles");
}

class MicoAdapter extends BaseAdapter {
  constructor(options = {}) {
    super({ agentId: "mico", log: options.log, supportsDirectInject: false });
    this.profilesDir = micoProfilesDir(options.env || process.env, options.home || os.homedir());
  }
  async isAvailable() {
    const installed = Boolean(findDaemonLog(this.profilesDir));
    return {
      ready: installed,
      reason: installed
        ? (process.platform === "win32" ? "支持 MiCo 气泡跟随和当前对话按键语音输入" : "支持 MiCo 任务状态与气泡跟随")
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
      message: process.platform === "win32"
        ? "MiCo 不支持后台直接发送指令。Windows 按键语音请先打开 MiCo 目标对话。"
        : "当前系统支持 MiCo 任务状态和气泡跟随，暂不支持语音输入或发送指令。",
    };
  }
}
module.exports = { MicoAdapter, micoProfilesDir };
