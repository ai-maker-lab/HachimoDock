"use strict";
/**
 * [Input] Local OpenCode V2 install markers or `OPENCODE_SERVER_URL`.
 * [Output] A state-only `opencode` adapter: availability for the agent bus, live sessions from the hook status tracker, and an explicit "voice input unsupported" reply.
 * [Pos] OpenCode V2 channel adapter; status arrives through hooks/opencode-remote-monitor.js or POST /state.
 * [Sync] Keep the agent id equal to the hook `agent_id` ("opencode").
 */
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

function openCodePaths(env = process.env, home = os.homedir()) {
  const dirs = [
    path.join(home, ".config", "opencode"),
    path.join(home, ".local", "share", "opencode"),
  ];
  const clis = [
    path.join(home, ".opencode", "bin", "opencode"),
    path.join(home, ".local", "bin", "opencode"),
    "/opt/homebrew/bin/opencode",
    "/usr/local/bin/opencode",
  ];
  if (env.LOCALAPPDATA) {
    clis.push(path.join(env.LOCALAPPDATA, "Programs", "OpenCode", "opencode.exe"));
  }
  return { dirs, clis, serverUrl: String(env.OPENCODE_SERVER_URL || "").trim() };
}

class OpenCodeAdapter extends BaseAdapter {
  constructor(options = {}) {
    super({ agentId: "opencode", log: options.log, supportsDirectInject: false });
    this.paths = openCodePaths(options.env || process.env, options.home || os.homedir());
  }
  async isAvailable() {
    const installed = Boolean(this.paths.serverUrl)
      || this.paths.dirs.some((candidate) => fs.existsSync(candidate))
      || this.paths.clis.some((candidate) => fs.existsSync(candidate));
    return {
      ready: installed,
      reason: installed
        ? "支持 OpenCode V2 本地或远程状态跟随；暂不支持从设备向 OpenCode 发送语音"
        : "未检测到 OpenCode V2 安装或 OPENCODE_SERVER_URL",
    };
  }
  async listSessions() { return []; }
  async openNew() { throw new Error("请在 OpenCode 中新建会话"); }
  async *inject() {
    yield {
      kind: "error",
      code: "AGENT_INPUT_UNSUPPORTED",
      message: "OpenCode 目前只支持状态跟随，暂不支持从设备发送语音或指令；不会转发到其他 Agent。",
    };
  }
}

module.exports = { OpenCodeAdapter, openCodePaths };
