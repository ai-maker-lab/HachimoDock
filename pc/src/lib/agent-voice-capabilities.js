// Windows MiMo Desktop and MiCO write to the current visible editor.
// Their draft transport is independent of CLI and task monitoring readiness.
import { channelLabelForId, FIXED_AGENT_OPTIONS } from "./agent-appearance-config.js";

export function voiceAgentLabel(agentId, platform = globalThis.navigator?.platform) {
  if (agentId === "mimocode") return /^win/i.test(platform) ? "MiMo Desktop" : "MiMoCode";
  return channelLabelForId(FIXED_AGENT_OPTIONS, agentId) || "当前工具";
}

export function deviceVoicePlatformWarning(agentId, platform) {
  if (agentId === "orca" && !["macos", "windows"].includes(platform)) {
    return "Orca Chat 按键语音支持 macOS 和 Windows 桌面版。当前系统仅支持状态跟随。";
  }
  if (agentId === "minimax" && !["macos", "windows"].includes(platform)) {
    return "MiniMax Code 按键语音支持 macOS 和 Windows 桌面版。";
  }
  if (agentId === "hermes") return "Hermes 目前只支持状态与气泡跟随，暂不支持按键语音输入。";
  if (agentId === "pi") return "Pi 目前只支持状态跟随，暂不支持按键语音输入。";
  if (agentId === "mico" && platform !== "windows") {
    return "MiCO 按键语音仅支持 Windows 桌面版。当前系统支持状态跟随。";
  }
  if (agentId === "kiro") return "Kiro 目前只支持状态与气泡跟随，暂不支持按键语音输入。";
  if (agentId === "opencode") return "OpenCode 目前只支持状态与气泡跟随，暂不支持按键语音输入。";
  if (agentId === "antigravity" && platform !== "macos") return "Antigravity 按键语音输入目前支持 macOS 桌面版。";
  if (agentId === "mimocode" && platform !== "macos" && platform !== "windows") {
    return "MiMo 按键语音支持 Windows 和 macOS 上的 MiMo Desktop，以及 macOS 上的 MiMoCode 终端。当前系统仅支持状态跟随与设备实时对话。";
  }
  if (agentId === "devin" && platform !== "windows") {
    return "Devin 的按键语音输入目前仅支持 Windows Devin Desktop；macOS 暂不支持。";
  }
  return "";
}
export function usesWindowsDraftOnly(agentId, platform) {
  return platform === "windows" && (agentId === "mimocode" || agentId === "mico");
}

export function deviceVoiceTransportReady(agentId, platform, cliReady) {
  // macOS Codex and Windows drafts use native desktop input. CLI readiness
  // describes a different transport; native permission/window checks run at use.
  if (deviceVoicePlatformWarning(agentId, platform)) return false;
  if (agentId === "devin" || agentId === "orca") return true;
  return (platform === "macos" && agentId === "codex")
    || usesWindowsDraftOnly(agentId, platform)
    || cliReady === true;
}
