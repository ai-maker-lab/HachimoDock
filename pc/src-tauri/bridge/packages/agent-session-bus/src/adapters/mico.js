"use strict";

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
