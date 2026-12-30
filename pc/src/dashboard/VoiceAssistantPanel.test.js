/**
 * [Input] Read VoiceAssistantPanel.jsx source.
 * [Output] Voice controls, native Windows MiMo Desktop and MiCO readiness, macOS MiMo caret routing, recovery paths, diagnostics, and summaries.
 * [Pos] test node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { createRequire } from "node:module";
import { runInNewContext } from "node:vm";
import { buildSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { voiceRuntimeTarget } from "./voice-runtime-target.js";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "VoiceAssistantPanel.jsx"), "utf8");

test("VoiceAssistantPanel exports a default React component", () => {
  assert.match(source, /export default function VoiceAssistantPanel\s*\(/);
});

function createPanelRenderer(platform = "") {
  const require = createRequire(import.meta.url);
  const bundle = buildSync({ entryPoints: [join(here, "VoiceAssistantPanel.jsx")],
    bundle: true, write: false, platform: "node", format: "cjs", packages: "external",
    external: ["../shell/DeviceContext.jsx", "../UsageHelp.jsx"], define: {"import.meta.env.DEV":"false"} });
  const module = { exports: {} };
  runInNewContext(bundle.outputFiles[0].text, {
    module, exports: module.exports, URL, TextEncoder, navigator: { platform },
    require(id) {
      if (id.endsWith("DeviceContext.jsx")) return { useUsageHelp: () => ({confirm: "按键确认发送"}) };
      if (id.endsWith("UsageHelp.jsx")) return ({ help }) => help?.confirm || null;
      return require(id);
    },
  });
  return function render(usbActive, changes = {}) {
    const target = voiceRuntimeTarget({}, "codex", { wifiConnected: true, controlTrusted: true, panelControl: true,
      wirelessVoiceInput: true, boardDeviceId: "p4-0123456789ab", bootId: "0123456789abcdef", usbActive });
    return renderToStaticMarkup(React.createElement(module.exports.default, {
      selectedTrigger: !usbActive && !changes.audioBridgeUnmapped ? {label: "SW2 长按"} : null,
      state: {
        wifiConnected: true, voiceOnWifi: target.kind === "wifi", voiceWaitHint: target.waitHint,
        voiceRuntimeTargetReady: target.kind !== "waiting", voiceRuntimeTargetKey: target.key,
        voiceRuntime: {targetKey: target.key, running: true}, audioBridgeEnabled: true,
        selectedAgentId: "codex", busStatus: { agents: [{ agentId: "codex", ready: true }] },
        audioBridgeButton: "sw2.hold", mockInjectInput: "", deviceVoiceFlow: {phase:"listening"},
        ...changes,
      },
    }));
  };
}

test("voice failures identify the failed stage and never offer another Agent's confirmation", () => {
  const render = createPanelRenderer();
  for (const [failureStage, label] of [
    ["transport", "录音传输中断"], ["recording", "录音失败"], ["recognition", "语音识别失败"],
    ["draft", "草稿未就绪"], ["submission", "发送失败"], ["", "语音处理失败"],
  ]) {
    const html = render(false, {
      selectedAgentId: "workbuddy", audioBridgeMessage: "WorkBuddy 前台会话未定位",
      deviceVoiceFlow: { phase: "error", failureStage, ok: false, utteranceId: "one", agentId: "antigravity" },
    });
    assert.match(html, /本次语音 · Antigravity/);
    assert.ok(html.includes(`设备语音状态：${label}`));
    assert.doesNotMatch(html, /按键确认发送|请先在 WorkBuddy|请求系统授权/);
    if (failureStage !== "submission") assert.doesNotMatch(html, /发送失败/);
  }
});

test("expired or released drafts keep their original Agent without offering confirmation on return", () => {
  const render = createPanelRenderer();
  for (const phase of ["draft_expired", "previous_draft"]) {
    for (const selectedAgentId of ["workbuddy", "deepseek-harness"]) {
      const html = render(false, { selectedAgentId, deviceVoiceFlow: {
        phase, agentId: "workbuddy", text: "保留原稿", isFinal: true, ok: true, message: "按键确认发送",
      } });
      assert.match(html, /本次语音 · WorkBuddy/);
      assert.match(html, phase === "draft_expired" ? /设备语音状态：确认超时/ : /设备语音状态：原目标草稿/);
      assert.match(html, /未发送.*原草稿已保留.*WorkBuddy.*最终识别文本.*保留原稿/s);
      assert.doesNotMatch(html, /已发送|按键确认发送|确认后发送|按确认键发送|草稿待确认|发送失败/);
    }
  }
});

test("a previous voice target remains visible without inviting confirmation in the new Agent", () => {
  const render = createPanelRenderer();
  const flow = { phase: "draft_unknown", isFinal: true, text: "test draft", ok: false,
    agentId: "antigravity", composerMode: "visible" };
  for (const selectedAgentId of ["antigravity", "workbuddy", "deepseek-harness"]) {
    const html = render(false, { selectedAgentId, deviceVoiceFlow: flow });
    assert.match(html, /本次语音 · Antigravity/);
    assert.match(html, /设备语音状态：草稿写入未确认/);
    assert.match(html, /尚未发送.*查看 Antigravity.*输入框/);
    assert.match(html, /最终识别文本.*test draft/s);
    assert.match(html, /message-banner--warning/);
    assert.doesNotMatch(html, /发送失败|确认后发送|按确认键发送|按键确认发送|请求系统授权/);
  }
  const ready = { ...flow, phase: "draft_ready", ok: true };
  const previous = render(false, { selectedAgentId: "workbuddy", deviceVoiceFlow: ready });
  assert.match(previous, /原草稿已保留在 Antigravity 的输入框中/);
  assert.doesNotMatch(previous, /草稿待确认|确认后发送|按键确认发送/);
  const active = render(false, { selectedAgentId: "antigravity", deviceVoiceFlow: ready });
  assert.match(active, /草稿待确认.*按键确认发送/s);
});

test("Wi-Fi with an active USB owner shows a pause instead of stale microphone success or missing support", () => {
  const render = createPanelRenderer();
  const blocked = render(true);
  assert.match(blocked, /正在等待设备就绪/);
  assert.doesNotMatch(blocked, /USB 占用|USB 控制/);
  assert.match(blocked, /按键语音准备中/);
  assert.doesNotMatch(blocked, /设备麦克风监听中|已自动恢复|停止语音监听|当前固件未开放|正在聆听/);
  const live = render(false);
  assert.match(live, /按键语音已就绪/);
  assert.match(live, /仅在设备宠物主页按住语音键说话/);
  assert.match(live, /长按 2 键/);
  assert.doesNotMatch(live, /启动语音监听|停止语音监听|启用按键语音/);
  for (const [overrides, hint] of [
    [{ audioBridgePending: true }, /正在核对设备语音按键/],
    [{ audioBridgeUnmapped: true }, /尚未绑定语音按键/],
    [{ audioBridgeError: "请补充识别凭据" }, /请补充识别凭据/],
    [{ deviceOnline: false }, /请通过 USB/],
    [{ voiceRuntime: {targetKey:"old", running:true} }, /正在检查语音通道/],
    [{ busStatus: {agents: []} }, /请打开所选 Agent/],
    [{ usbIsBle:true, voiceOnWifi:false }, /蓝牙不传输语音/],
    [{ voiceRuntimeTargetReady:false, voiceOnWifi:false }, /请检查配对和固件版本/],
  ]) {
    const pending = render(false, overrides);
    assert.match(pending, hint);
    assert.doesNotMatch(pending, /按键语音已就绪|正在聆听/);
  }
  assert.doesNotMatch(render(false, { audioBridgeUnmapped: true }), /长按 2 键/);
});

test("Windows MiMo Desktop guides a current draft without enabling CLI test sends", () => {
  const render = createPanelRenderer("Win32");
  const target = { selectedAgentId: "mimocode", deviceVoiceFlow: { phase: "idle" } };
  for (const busStatus of [null, { agents: [] }, { agents: [{ agentId: "mimocode", ready: false, reason: "CLI missing" }] }]) {
    const html = render(false, { ...target, busStatus });
    assert.match(html, /按键语音已就绪.*目标：MiMo Desktop.*一次追加.*确认后才发送/s);
    assert.match(html, /新任务或已有对话/);
    assert.doesNotMatch(html, /CLI missing|MiMoCode 终端|发送到当前会话|模拟文本注入/);
  }
  const failed = render(false, { ...target, deviceVoiceFlow: {
    agentId: "mimocode", phase: "error", failureStage: "draft", message: "MiMo Desktop 前台会话未定位",
  } });
  assert.match(failed, /MiMo Desktop 窗口可见、输入框可编辑/);
  assert.doesNotMatch(failed, /请求系统授权|按键确认发送/);
  const linux = createPanelRenderer("Linux x86_64")(false, { ...target, busStatus: { agents: [{ agentId: "mimocode", ready: true }] } });
  assert.match(linux, /按键语音不可用.*当前系统仅支持状态跟随/s);
});

test("Windows MiCO follows the armed voice runtime without mock injection or task log requirements", () => {
  const render = createPanelRenderer("Win32");
  const target = { selectedAgentId: "mico", deviceVoiceFlow: { phase: "idle" } };
  for (const busStatus of [null, { agents: [] }, ...[false, true].map(ready => ({ agents: [{ agentId: "mico", ready }] }))]) {
    const html = render(false, { ...target, busStatus });
    assert.match(html, /按键语音已就绪.*目标：MiCO.*一次追加到 MiCO 当前草稿，确认后才发送/s);
    assert.match(html, /请在 MiCO 中打开目标对话/);
    assert.doesNotMatch(html, /发送到当前会话|模拟文本注入|只检查输入框|MiMo Desktop/);
  }
  assert.match(render(false, { ...target, audioBridgeUnmapped: true }), /尚未绑定语音按键/);
  assert.match(render(false, { ...target, deviceVoiceFlow: {
    agentId: "mico", phase: "error", failureStage: "draft", message: "MiCo 前台会话未定位",
  } }), /MiCO 窗口可见、输入框可编辑/);
  for (const platform of ["MacIntel", "Linux x86_64", "Darwin"]) {
    const html = createPanelRenderer(platform)(false, { ...target, busStatus: { agents: [{ agentId: "mico", ready: true }] } });
    assert.match(html, /按键语音不可用.*MiCO.*仅支持 Windows/s);
    assert.doesNotMatch(html, /模拟文本注入|发送到当前会话|一次追加到 MiCO/);
  }
});

test("Linux composer recovery never renders Mac settings or permission controls", () => {
  const code = source.slice(source.indexOf("export function detectDesktopPlatform("),
    source.indexOf("export const needsMacosAccessibilityGuidance")).replaceAll("export function", "function");
  const { detectDesktopPlatform, needsVisibleComposerGuidance } = new Function(code +
    "; return {detectDesktopPlatform, needsVisibleComposerGuidance}")();
  assert.equal(detectDesktopPlatform({platform: "Linux x86_64"}), "linux");
  assert.equal(needsVisibleComposerGuidance({selectedAgentId: "codex", deviceVoiceFlow: {
    phase: "error", message: "ChatGPT（Codex） 前台会话未定位，语音草稿未写入"
  }}), true);
  assert.match(source, /showAccessibilityGuidance && desktopPlatform === "linux"[\s\S]*?AT-SPI 2/);
  assert.match(source, /showAccessibilityGuidance && \(desktopPlatform === "macos" \|\| desktopPlatform === "windows"\)/);
});

test("Button config is no longer embedded (moved to BoardButtonPanel)", () => {
  assert.doesNotMatch(source, /BoardButtonConfigPanel/);
  assert.doesNotMatch(source, /BoardButtonPanel/);
  assert.doesNotMatch(source, /voice-button-action-list/);
});

test("Voice panel reports status without any manual switch or start/stop workflow", () => {
  assert.match(source, /voice-panel__command/);
  assert.match(source, /aria-label="按键语音状态"/);
  assert.doesNotMatch(source, /voice-session-select|voice-panel__command-switch|<Switch|启动语音监听|停止语音监听/);
});

test("Reads Volcengine ASR readiness and delegates credential editing to API settings", () => {
  assert.match(source, /load_device_asr_settings/);
  assert.doesNotMatch(source, /onCredentialReady/);
  assert.match(source, /onOpenApiSettings/);
  assert.doesNotMatch(source, /type: "set_voice_runtime"/);
  assert.match(source, /Credential readiness is not a device runtime/);
  assert.match(source, /API_CONFIGURATION_UPDATED_EVENT/);
  assert.match(source, /语音识别 API/);
  assert.match(source, /前往模型配置/);
  assert.doesNotMatch(source, /type="password"/);
  assert.doesNotMatch(source, /save_device_asr_settings|test_device_asr_settings/);
  assert.doesNotMatch(source, /status\?\.apiKey/);
});

test("Visible panel refreshes readiness without owning background restoration", () => {
  assert.match(source, /const loadAsrState = \(\) =>/);
  assert.doesNotMatch(source, /onCredentialReady/);
  assert.match(source, /event\?\.detail\?\.providerId && event\.detail\.providerId !== "volcengine-asr"/);
  assert.match(source, /loadAsrState\(\)/);
  assert.match(source, /addEventListener\(API_CONFIGURATION_UPDATED_EVENT, handleApiConfigurationUpdated\)/);
  assert.match(source, /removeEventListener\(API_CONFIGURATION_UPDATED_EVENT, handleApiConfigurationUpdated\)/);
});


test("Shows mock text injection and board voice action result status", () => {
  assert.match(source, /sendMockButtonInject/);
  assert.match(source, /诊断与测试/);
  assert.match(source, /模拟文本注入/);
  assert.match(source, /发送到当前会话/);
  assert.match(source, /模型回复预览/);
  assert.match(source, /deviceVoiceFlow/);
  assert.match(source, /设备语音状态/);
  assert.match(source, /发送中/);
  assert.match(source, /等待回复/);
  assert.match(source, /实时识别文本/);
  assert.match(source, /设备语音回复预览/);
});

test("Shows live P4 device microphone relay and recognition status", () => {
  const dashboard = readFileSync(join(here, "useDeviceVoiceRouter.js"), "utf8");

  assert.match(dashboard, /subscribe\("usb-audio-stream"/);
  assert.match(dashboard, /subscribe\("voice-transcript"/);
  assert.match(dashboard, /type: "transcript"/);
  assert.match(dashboard, /composerMode/);
  assert.match(dashboard, /设备麦克风录音中/);
  assert.match(dashboard, /设备录音完成/);
  assert.match(source, /audioBridgeMessage/);
  assert.match(dashboard, /正在识别设备麦克风录音/);
  assert.doesNotMatch(dashboard, /PC 默认麦克风/);
  assert.match(source, /按键语音状态/);
  assert.match(source, /实时识别文本/);
  assert.match(source, /\{visibleVoiceAgentLabel\} 输入框/);
  assert.match(source, /目标：\{voiceAgentLabel\(state.selectedAgentId, desktopPlatform\)\}/);
  assert.match(source, /MiMoCode 光标草稿/);
  assert.doesNotMatch(source, /后台回退|会话桥接/);
  assert.match(source, /composerMode === "visible"/);
  assert.match(source, /composerMode === "focused-input"/);
  assert.match(source, /isMimocodeVoice/);
  assert.match(source, /保持 MiMoCode 终端在前台/);
  assert.match(source, /usageHelp\.confirm/);
  assert.doesNotMatch(source, /默认 SW3/);
});

test("Guides ChatGPT（Codex） and Claude foreground failures with macOS and Windows Dev tips", () => {
  const css = readFileSync(join(here, "..", "styles.css"), "utf8");
  const tauri = readFileSync(join(here, "..", "..", "src-tauri", "src", "lib.rs"), "utf8");

  assert.match(source, /export const needsMacosAccessibilityGuidance/);
  assert.match(source, /export function needsVisibleComposerGuidance/);
  assert.match(source, /export function detectDesktopPlatform/);
  assert.match(source, /系统设置 → 隐私与安全性 → 辅助功能/);
  assert.match(source, /请求系统授权/);
  assert.match(source, /macOS 弹窗中点击“打开系统设置”/);
  assert.match(source, /重新检查/);
  assert.match(source, /pc\/src-tauri\/target\/debug\/pet-manager-tauri/);
  assert.match(source, /pc\\src-tauri\\target\\debug\\pet-manager-tauri\.exe/);
  assert.match(source, /Windows 不需要把 Pet Manager 添加到“辅助功能”列表/);
  assert.match(source, /相同权限级别/);
  assert.match(source, /选择「应用程序」中的 Pet Manager/);
  assert.match(source, /import\.meta\.env\.DEV && <code>/);
  assert.match(source, /invoke\("check_codex_accessibility_permission"\)/);
  assert.match(source, /invoke\("request_codex_accessibility_permission"\)/);
  const requestAccessibility = source.match(
    /const requestAccessibilityPermission[\s\S]*?const recheckAccessibilityPermission/,
  );
  assert.ok(requestAccessibility, "expected explicit native Accessibility authorization action");
  assert.match(requestAccessibility[0], /invoke\("request_codex_accessibility_permission"\)/);
  assert.doesNotMatch(requestAccessibility[0], /open_macos_accessibility_settings/);
  const recheckAccessibility = source.match(
    /const recheckAccessibilityPermission[\s\S]*?\n  };/,
  );
  assert.ok(recheckAccessibility, "expected non-prompting Accessibility status retry action");
  assert.match(recheckAccessibility[0], /invoke\("check_codex_accessibility_permission"\)/);
  assert.doesNotMatch(recheckAccessibility[0], /request_codex_accessibility_permission/);
  assert.match(source, /请不要再次添加权限或重复输入系统密码/);
  assert.match(css, /\.voice-panel__accessibility-guide\s*\{/);
  assert.match(css, /\.voice-panel__accessibility-guide\.is-trusted\s*\{/);
  assert.match(tauri, /fn check_codex_accessibility_permission\(\)/);
  assert.match(tauri, /fn request_codex_accessibility_permission\(\)/);
  assert.doesNotMatch(tauri, /fn open_macos_accessibility_settings\(\)/);
  assert.doesNotMatch(tauri, /Privacy_Accessibility/);
  assert.match(tauri, /check_codex_accessibility_permission,/);
  assert.match(tauri, /request_codex_accessibility_permission,/);
});

test("Uses shared form controls instead of one-off native-looking fields", () => {
  const css = readFileSync(join(here, "..", "styles.css"), "utf8");

  assert.match(source, /ui-field/);
  assert.match(source, /ui-control ui-control--textarea/);
  assert.doesNotMatch(source, /voice-panel__session-select/);
  assert.doesNotMatch(source, /voice-panel__mock-input/);

  assert.match(css, /\.ui-control\s*\{/);
  assert.match(css, /\.ui-control-shell\s*\{/);
  assert.match(css, /\.ui-control--select\s*\{/);
  assert.match(css, /\.ui-control--select option\s*\{/);
  assert.match(css, /\.ui-control--select option:checked\s*\{/);
  assert.match(css, /\.ui-control--textarea\s*\{/);
  assert.doesNotMatch(css, /\.voice-panel__mock\s*\{[^}]*background:/);
});

test("Combines primary status and actions while pairing settings and diagnostics", () => {
  const css = readFileSync(join(here, "..", "styles.css"), "utf8");

  assert.match(source, /voice-panel__command/);
  assert.doesNotMatch(source, /voice-panel__overview|voice-panel__runtime/);
  assert.match(source, /voice-panel__advanced-grid/);
  assert.match(source, /<details[\s\S]*voice-panel__advanced/);
  assert.match(source, /voice-panel__advanced--diagnostics/);
  assert.match(source, /formatVoiceUserMessage/);
  assert.match(source, /设备未收到语音监听指令，请确认 USB 连接后重试/);
  assert.match(source, /draft_ready: "草稿待确认"/);
  assert.match(source, /usageHelp\.confirm/);
  assert.match(css, /\.voice-panel__command\s*\{/);
  assert.match(css, /\.voice-panel__advanced-grid\s*\{/);
  assert.match(css, /\.voice-panel__advanced-summary\s*\{/);
  assert.match(css, /\.voice-panel__advanced\[open\]/);
  assert.match(css, /@media \(max-width: 820px\)/);
  assert.match(css, /@media \(max-width: 560px\)/);
});

test("Exports a helper for the Card.Collapsible summary string", () => {
  assert.match(source, /export function buildVoiceSummary\s*\(/);
});

test("Session option labels prefer the Codex client thread name", () => {
  assert.match(source, /const name = typeof session\.name === "string"/);
  assert.match(source, /if \(name\) parts\.push\(name\)/);
  assert.match(source, /if \(cwdName && !name\)/);
  assert.match(source, /if \(!name && summary\)/);
});

test("buildVoiceSummary shares the same confirmed-key status as the panel", () => {
  assert.match(source, /const \{ label \} = voiceAvailability\(state\)/);
  assert.match(source, /friendlyControlLabel\(selectedTrigger\.label\)/);
  assert.doesNotMatch(source, /voiceConfig\.enabled/);
});

test("Does not render its own card chrome — leaves card wrapping to the parent", () => {
  assert.doesNotMatch(source, /className="panel-card/);
  assert.doesNotMatch(source, /className="card"/);
});

test("posted-only Antigravity without an original snapshot never advertises device submit", () => {
  const html = createPanelRenderer()(false, { selectedAgentId:"antigravity", deviceVoiceFlow: {
    phase:"draft_posted",agentId:"antigravity",isFinal:true,text:"测试文字",ok:true,composerMode:"visible"
  }});
  assert.match(html,/已尝试粘贴.*未发送.*测试文字/s);
  assert.doesNotMatch(html,/按键确认发送|草稿待确认|已保留在/);
});

test("a detected Windows desktop draft does not depend on CLI or session plugin readiness", () => {
  const render = createPanelRenderer("Win32");
  for (const id of ["codex", "claude-code", "deepseek-harness"]) {
    const input = {
      agentOptions: [{ id, detected: true }], selectedAgentId: id,
      busStatus: { agents: [{ agentId: id, ready: false, reason: "CLI missing" }] },
      deviceVoiceFlow: { phase: "idle" },
    };
    const text = render(false, input);
    assert.match(text, /按键语音已就绪/);
    assert.doesNotMatch(text, /CLI missing/);
    assert.match(render(false, { ...input, audioBridgeError: "识别未配置" }), /识别未配置/);
    assert.doesNotMatch(render(false, { ...input, agentOptions: [] }), /按键语音已就绪/);
    assert.doesNotMatch(render(false, { ...input, deviceOnline: false }), /按键语音已就绪/);
  }
});

test("Orca Chat offers native dictation, never a command or background send", () => {
  for (const platform of ["MacIntel", "Win32"]) {
    const html = createPanelRenderer(platform)(false, { selectedAgentId: "orca", busStatus: null, deviceVoiceFlow: { phase: "idle" } });
    assert.match(html, /按键语音已就绪.*目标：Orca.*追加到 Orca Chat 当前草稿，不会发送/s);
    assert.doesNotMatch(html, /模拟文本注入|发送到当前会话|确认后才发送/);
  }
});

test("Windows desktop draft readiness survives a CLI-only probe failure", () => {
  const dashboard = readFileSync(join(here, "../DeviceDashboard.jsx"), "utf8");
  assert.match(dashboard, /const voicePanelState = \{\s*\.\.\.voiceState,\s*agentOptions,/);
  const render = createPanelRenderer("Win32");
  const state = {busStatus: {agents: [{agentId:"codex", ready:false, reason:"codex --version 调用失败"}]}};
  assert.match(render(false, state), /按键语音不可用/);
  const draft = render(false, {...state, agentOptions:[{id:"codex", detected:true}]});
  assert.match(draft, /按键语音已就绪/);
  assert.doesNotMatch(draft, /codex --version 调用失败/);
});
