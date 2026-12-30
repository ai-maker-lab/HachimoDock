"use strict";
/**
 * [Input] Local Hermes install markers (`~/.hermes`, `~/.hermes/state.db`, `hermes` CLI).
 * [Output] A state-only `hermes` adapter: availability for the agent bus, live sessions from the status tracker, and an explicit "voice input unsupported" reply.
 * [Pos] Hermes channel adapter; status arrives through agents/hermes-monitor.js or POST /state.
 */
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

function hermesPaths(env = process.env, home = os.homedir()) {
  const root = env.HERMES_HOME ? String(env.HERMES_HOME) : path.join(home, ".hermes");
  const clis = [
    path.join(home, ".local", "bin", "hermes"),
    path.join(home, ".hermes", "bin", "hermes"),
  ];
  if (home === os.homedir()) {
    clis.push("/opt/homebrew/bin/hermes", "/usr/local/bin/hermes");
  }
  return { root, stateDb: path.join(root, "state.db"), clis };
}

class HermesAdapter extends BaseAdapter {
  constructor(options = {}) {
    super({ agentId: "hermes", log: options.log, supportsDirectInject: false });
    this.paths = hermesPaths(options.env || process.env, options.home || os.homedir());
  }

  async isAvailable() {
    const installed = fs.existsSync(this.paths.stateDb)
      || fs.existsSync(this.paths.root)
      || this.paths.clis.some((candidate) => fs.existsSync(candidate));
    return {
      ready: installed,
      reason: installed
        ? "支持 Hermes 状态跟随；暂不支持从设备向 Hermes 发送语音"
        : "未检测到 Hermes 本地运行状态或目录",
    };
  }

  async listSessions() { return []; }
  async openNew() { throw new Error("请在 Hermes 中新建会话"); }
  async *inject() {
    yield {
      kind: "error",
      code: "AGENT_INPUT_UNSUPPORTED",
      message: "Hermes 目前只支持状态跟随，暂不支持从设备发送语音或指令；不会转发到其他 Agent。",
    };
  }
}

module.exports = { HermesAdapter, hermesPaths };
