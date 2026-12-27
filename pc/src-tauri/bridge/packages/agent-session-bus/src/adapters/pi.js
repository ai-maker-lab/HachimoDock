"use strict";

const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

function piPaths(env = process.env, home = os.homedir()) {
  const override = typeof env.PI_CODING_AGENT_DIR === "string" ? env.PI_CODING_AGENT_DIR.trim() : "";
  const root = override || path.join(home, ".pi", "agent");
  const sessions = path.join(root, "sessions");
  const clis = [
    path.join(home, ".local", "bin", "pi"),
    path.join(home, ".npm-global", "bin", "pi"),
    path.join(home, ".bun", "bin", "pi"),
  ];
  if (home === os.homedir()) {
    clis.push("/opt/homebrew/bin/pi", "/usr/local/bin/pi");
  }
  return { root, sessions, clis };
}

class PiAdapter extends BaseAdapter {
  constructor(options = {}) {
    super({ agentId: "pi", log: options.log, supportsDirectInject: false });
    this.paths = piPaths(options.env || process.env, options.home || os.homedir());
  }

  async isAvailable() {
    const installed = fs.existsSync(this.paths.sessions)
      || fs.existsSync(this.paths.root)
      || this.paths.clis.some((candidate) => fs.existsSync(candidate));
    return {
      ready: installed,
      reason: installed
        ? "支持 Pi 状态跟随；暂不支持从设备向 Pi 发送语音"
        : "未检测到 Pi 会话目录（~/.pi/agent）",
    };
  }

  async listSessions() { return []; }
  async openNew() { throw new Error("请在 Pi 中新建会话"); }
  async *inject() {
    yield {
      kind: "error",
      code: "AGENT_INPUT_UNSUPPORTED",
      message: "Pi 目前只支持状态跟随，暂不支持从设备发送语音或指令；不会转发到其他 Agent。",
    };
  }
}

module.exports = { PiAdapter, piPaths };
