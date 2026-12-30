"use strict";
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

// Live sessions come from the bridge. Voice belongs to the native, pinned editor.
class DesktopComposerAdapter extends BaseAdapter {
  constructor(opts = {}) {
    super({ ...opts, supportsDirectInject: false });
  }
  async isAvailable() {
    const home = os.homedir();
    if (this.agentId === "orca") {
      const { orcaLocations } = require("../../../../agents/orca-monitor");
      return { ready: orcaLocations().some(candidate => fs.existsSync(candidate)) };
    }
    if (this.agentId === "minimax") {
      const { miniMaxLocations } = require("../../../../agents/minimax-paths");
      return { ready: miniMaxLocations().some(candidate => fs.existsSync(candidate)) };
    }
    const candidates = this.agentId === "trae"
      ? [path.join(home,".trae-cn"), path.join(home,".trae")]
      : this.agentId === "qoder"
        ? [
            path.join(home, ".qoder-cn"),
            path.join(home, ".qoder"),
            ...(process.platform === "darwin"
              ? [
                  "/Applications/Qoder CN.app",
                  "/Applications/Qoder.app",
                  path.join(home, "Applications", "Qoder CN.app"),
                  path.join(home, "Applications", "Qoder.app"),
                  path.join(home, "Library", "Application Support", "com.qodercn.app.stable"),
                  path.join(home, "Library", "Application Support", "com.qoder.app.stable"),
                ]
              : [process.env.LOCALAPPDATA, process.env.APPDATA].filter(Boolean).flatMap((root) => [
                  path.join(root, "com.qodercn.app.stable"),
                  path.join(root, "com.qoder.app.stable"),
                  path.join(root, "Programs", "Qoder CN"),
                  path.join(root, "Programs", "Qoder"),
                  path.join(root, "Qoder CN"),
                  path.join(root, "Qoder"),
                ])),
          ]
      : this.agentId === "antigravity"
        ? [
            path.join(home, ".gemini", "antigravity"),
            ...(process.platform === "darwin"
              ? ["/Applications/Antigravity.app", path.join(home, "Applications", "Antigravity.app")]
              : []),
          ]
        : this.agentId === "qianwen-work"
          ? process.platform === "darwin"
            ? [
                "/Applications/QwenWorkCN.app",
                path.join(home, "Applications", "QwenWorkCN.app"),
                "/Applications/QwenWork.app",
                path.join(home, "Applications", "QwenWork.app"),
                path.join(home, "Library", "Application Support", "QwenWorkCN"),
                path.join(home, "Library", "Application Support", "QwenWork"),
              ]
            : [process.env.LOCALAPPDATA, process.env.APPDATA, process.env.ProgramFiles]
                .filter(Boolean)
                .flatMap((p) => [
                  path.join(p, "QwenWorkCN"),
                  path.join(p, "Programs", "QwenWorkCN"),
                  path.join(p, "QwenWork"),
                  path.join(p, "Programs", "QwenWork"),
                ])
          : process.platform === "darwin"
            ? ["/Applications/DoubaoWork.app",path.join(home,"Library","Application Support","DoubaoWork")]
            : [process.env.LOCALAPPDATA,process.env.APPDATA].filter(Boolean).map(p => path.join(p,"DoubaoWork"));
    return {ready:candidates.some(p => fs.existsSync(p))};
  }
  async *inject() {
    yield {kind:"error",code:"NATIVE_COMPOSER_REQUIRED",message:"请在桌面客户端中使用当前对话的语音输入。"};
  }
}
module.exports = { DesktopComposerAdapter };
