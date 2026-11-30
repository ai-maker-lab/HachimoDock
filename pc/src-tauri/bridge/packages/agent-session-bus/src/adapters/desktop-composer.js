"use strict";
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const { BaseAdapter } = require("./base");

// Live sessions come from the bridge. Voice belongs to the native, pinned editor.
class DesktopComposerAdapter extends BaseAdapter {
  async isAvailable() {
    const home = os.homedir();
    const candidates = this.agentId === "trae"
      ? [path.join(home,".trae-cn"), path.join(home,".trae")]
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
