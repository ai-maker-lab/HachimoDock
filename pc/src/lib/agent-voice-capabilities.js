import { channelLabelForId, FIXED_AGENT_OPTIONS } from "./agent-appearance-config.js";

export function voiceAgentLabel(agentId) {
  if (agentId === "mimocode") return "MiMoCode";
  return channelLabelForId(FIXED_AGENT_OPTIONS, agentId) || "当前工具";
}

export function deviceVoicePlatformWarning(agentId, platform) {
  if (agentId === "hermes") return "Hermes 目前只支持状态与气泡跟随，暂不支持按键语音输入。";
  if (agentId === "mico") return "MiCO 目前只支持任务状态跟随，暂不支持按键语音输入。";
  if (agentId === "pi") return "Pi 目前只支持状态跟随，暂不支持按键语音输入。";
  if (agentId === "kiro") return "Kiro 目前只支持状态与气泡跟随，暂不支持按键语音输入。";
  if (agentId === "opencode") return "OpenCode 目前只支持状态与气泡跟随，暂不支持按键语音输入。";
  if (agentId === "antigravity" && platform !== "macos") return "Antigravity 按键语音输入目前支持 macOS 桌面版。";
  if (agentId === "mimocode" && platform !== "macos") {
    return "MiMoCode 的按键语音输入目前仅支持 macOS 终端；当前系统可使用状态跟随与设备实时对话。";
  }
  if (agentId === "devin" && platform !== "windows") {
    return "Devin 的按键语音输入目前仅支持 Windows Devin Desktop；macOS 暂不支持。";
  }
  return "";
}
export function deviceVoiceTransportReady(agentId, platform, cliReady) {
  // macOS Codex drafts use the native desktop input path. CLI readiness
  // describes a different transport; native permission/window checks run at use.
  if (deviceVoicePlatformWarning(agentId, platform)) return false;
  if (agentId === "devin") return true;
  return (platform === "macos" && agentId === "codex")
    || cliReady === true;
}
