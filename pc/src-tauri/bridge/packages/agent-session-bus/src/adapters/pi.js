"use strict";

const { installed, sessionsRoot } = require("../../../../agents/pi-monitor");
const { BaseAdapter } = require("./base");

// Live sessions are supplied by the Rust log monitor via the status tracker.
// Never launch a CLI or fall back to an unrelated writable adapter.
class PiAdapter extends BaseAdapter {
  constructor({ log, env, home } = {}) {
    super({ agentId: "pi", supportsDirectInject: false, log });
    this.root = sessionsRoot(env, home);
  }
  async isAvailable() {
    const ready = installed(this.root);
    return { ready, reason: ready ? "Pi 仅支持状态跟随与今日用量统计" : "未找到 Pi 会话目录" };
  }
  async listSessions() { return []; }
  async openNew() { throw new Error("请在 Pi 中新建会话"); }
  async *inject() {
    yield { kind: "error", code: "AGENT_INPUT_UNSUPPORTED", message: "Pi 暂不支持语音输入或发送设备指令。" };
  }
}
module.exports = { PiAdapter };
