import { installDesktopFixture } from "./desktop-ipc-fixture.mjs";
// Run against npm run dev:web. The dashboard, session owners and panel effects are real.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.PET_TEST_URL || "http://127.0.0.1:4173";
assert.equal(new URL(base).hostname, "127.0.0.1");
const browser = await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  for (const runtime of ["esp-p4", "linux"]) {
    const page = await browser.newPage({ userAgent: "Mozilla/5.0 (Macintosh; Intel Mac OS X)" });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    await page.route("**/*", route => {
      const url = new URL(route.request().url());
      if (url.origin !== base) return route.abort();
      if (url.pathname === "/__folded") return route.fulfill({ contentType: "text/html", body: '<div id="root"></div>' });
      return route.continue();
    });
    await page.goto(base + "/__folded");
    await page.clock.install();
    await page.evaluate(installDesktopFixture);
    await page.evaluate(async runtime => {
      Object.defineProperty(navigator, "platform", { value: "MacIntel" });
      Object.defineProperty(navigator, "userAgentData", { value: { platform: "macOS" } });
      const refresh = (await import("/@react-refresh")).default;
      refresh.injectIntoGlobalHook(window);
      window.$RefreshReg$ = () => {};
      window.$RefreshSig$ = () => type => type;
      window.__vite_plugin_react_preamble_installed__ = true;
      const { API_CONFIGURATION_UPDATED_EVENT } = await import("/src/lib/api-configuration.js");
      const board = "p4-123456789abc";
      const callbacks = new Map(), listeners = new Map();
      let id = 0;
      const chat = { active: true, state: "listening" };
      const calls = [];
      const feed = window.fixtureAgentFeed({ onFrame: frame => calls.push("frame:" + frame.kind) });
      window.fixture = {
        calls,
        controls: [],
        writes: [],
        legacyChecks: [],
        asrConfigured: true,
        armed: false,
        signal(event, payload) {
          for (const listener of listeners.values()) {
            if (listener.event === event) callbacks.get(listener.handler)({ payload });
          }
        },
        updateChat() {
          Object.assign(chat, { state: "speaking", reply: "Reply received while folded" });
          this.signal("realtime-chat-state", chat);
        },
        refreshSettings() {
          window.dispatchEvent(new Event("focus"));
          window.dispatchEvent(new CustomEvent(API_CONFIGURATION_UPDATED_EVENT, {
            detail: { providerId: "volcengine-asr", configured: this.asrConfigured },
          }));
        },
      };
      localStorage.setItem("pet-manager.device-guide-seen", "1");
      window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: (_, id) => listeners.delete(id) };
      window.__TAURI_INTERNALS__ = {
        transformCallback(fn) { callbacks.set(++id, fn); return id; },
        unregisterCallback(id) { callbacks.delete(id); },
        async invoke(command, args) {
          if (command === "button_config_signal" || command === "usb_reset_input_config") fixture.writes.push(command);
          if (command === "ensure_voice_runtime") fixture.legacyChecks.push(args.input);
          if (command === "ensure_device_voice_runtime") {
            const { control, interactive } = args.input;
            calls.push(command + ":" + (control?.action || "status"));
            fixture.controls.push({ interactive, control: control || null });
            if (control) {
              fixture.armed = fixture.asrConfigured;
              return { ok: fixture.armed, running: fixture.armed, voiceButton: "sw2.hold",
                message: fixture.armed ? "" : "请配置语音识别凭据" };
            }
            return { configured: fixture.asrConfigured, running: fixture.asrConfigured,
              armed: fixture.armed, selectedAgentId: "codex", voiceButton: "sw2.hold",
              message: fixture.asrConfigured ? "语音识别已配置" : "请配置语音识别凭据" };
          }
          calls.push(command === "local_bridge_request" ? args.route.split("?")[0] : command);
          switch (command) {
            case "plugin:event|listen": listeners.set(++id, args); return id;
            case "device_connection_snapshot": return window.fixtureDeviceSnapshot(
              await window.__TAURI_INTERNALS__.invoke("usb_get_status"), args.refreshWifi ? { address:null, status:null } : undefined);
            case "subscribe_agent_session_feed": return feed.subscribe(args);
            case "unsubscribe_agent_session_feed": return feed.unsubscribe(args);
            case "usb_get_status": return { connected: true, runtime, boardDeviceId: board, bootId: "1111111111111111", connectionId: "1" };
            case "usb_get_button_config": return { ok: true, boardDeviceId: board,
              config: { bindings: [{ event: runtime === "linux" ? "button.encoder.long_press" : "button.sw2.hold", action: "voice_ptt" }] } };
            case "audio_bridge_signal":
              fixture.controls.push(args);
              return { ok: true, usbSent: true, boardDeviceId: board };
            case "load_device_asr_settings": return { configured: fixture.asrConfigured,
              message: fixture.asrConfigured ? "语音识别已配置" : "请配置语音识别凭据" };
            case "load_device_bindings": return [{ boardDeviceId: board }];
            case "list_appearances": return [];
            case "detect_local_agents": return { agents: [{ id: "codex", detected: true }] };
            case "load_bridge_profile": return { enabledAgents: ["codex"], selectedAgentId: "codex" };
            case "realtime_chat_status": return { ...chat };
            case "local_bridge_request": return { ok: true, agents: [{ agentId: "codex", ready: true }], events: [], sessions: [], cursor: 0 };
            case "ensure_voice_runtime":
            case "ensure_bridge_runtime": return { running: true };
            default: return {};
          }
        },
      };
      const { mount } = await import("/scripts/tray-benchmark-fixture.jsx");
      mount("usb-dashboard", board);
    }, runtime);

    const toggle = name => page.locator("button[data-card-surface][aria-expanded]").filter({ hasText: name });
    const voice = toggle("语音输入"), chat = toggle("实时对话");
    const click = locator => locator.evaluate(el => el.click());
    const calls = () => page.evaluate(() => fixture.calls.slice());
    const reset = () => page.evaluate(() => { fixture.calls.length = 0; });
    const p4 = runtime === "esp-p4";
    const runtimeCommand = p4 ? "ensure_device_voice_runtime:status" : "ensure_voice_runtime";
    const restore = action => ({ interactive: false, control: {
      action, boardDeviceId: "p4-123456789abc", bootId: "1111111111111111", connectionId: "1",
      agentId: "codex", voiceButton: "",
    } });
    const panel = page.locator(".voice-panel");
    const status = panel.getByRole("status", { name: "按键语音状态" });
    const assertAutomatic = async () => {
      await status.getByText("按键语音已就绪", { exact: true }).waitFor();
      assert.match(await status.innerText(), p4 ? /长按 2 键/ : /长按前方旋钮/);
      assert.equal(await panel.locator('[role="switch"], input[type=checkbox], .voice-panel__listen-btn').count(), 0);
      assert.doesNotMatch(await panel.innerText(), /启动语音监听|停止语音监听|启用按键语音|请核对本台设备/);
      assert.equal(await panel.getByRole("button", { name: "启用", exact: true }).count(), 0);
    };
    await page.waitForFunction(cmd => fixture.calls.includes(cmd), runtimeCommand);
    // Assert physical mapping and an automatic restore before the first click.
    await assertAutomatic();
    const controls = () => page.evaluate(() => fixture.controls.slice());
    const starts = () => controls().then(items => items.filter(item => item.control !== null));
    assert.deepEqual(await starts(), p4 ? [restore("restore")] : [{
      action: "start", boardDeviceId: "p4-123456789abc", expectedConnectionId: "1", voiceButton: "encoder_button.hold",
    }]);
    if (p4) {
      await page.evaluate(() => { fixture.asrConfigured = false; fixture.armed = false; });
      await page.clock.runFor(5100);
      await status.getByText("请配置语音识别凭据", { exact: true }).waitFor();
      assert.match(await status.innerText(), /按键语音不可用/);
    }
    await click(page.locator(".voice-panel__advanced--diagnostics summary"));
    await page.locator("#voice-mock-inject-input").fill("draft before folding");
    await click(voice);
    await click(chat);
    assert.equal(await voice.getAttribute("aria-expanded"), "false");
    assert.equal(await chat.getAttribute("aria-expanded"), "false");
    assert.equal(await voice.count(), 1);
    assert.equal(await chat.count(), 1);
    assert.equal(await status.isVisible(), false);
    await reset();
    await page.evaluate(() => {
      fixture.asrConfigured = true;
      fixture.updateChat();
      fixture.signal("voice-transcript", {
        phase: "error", text: "PTT while folded", utteranceId: "fold-test", revision: 1,
        ok: false, agentId: "codex", composerError: "macOS 辅助功能",
      });
      fixture.refreshSettings();
    });
    await page.clock.runFor(11000);
    const folded = await calls();
    for (const cmd of ["load_device_asr_settings", "load_voice_chat_settings", "check_codex_accessibility_permission",
      "realtime_chat_start", "realtime_chat_stop", "audio_bridge_signal", "/agent/status", "ensure_device_voice_runtime:status", "ensure_device_voice_runtime:restore"]) {
      assert.ok(!folded.includes(cmd), runtime + " folded: " + cmd);
    }
    assert.equal(folded.filter(cmd => cmd === "ensure_device_voice_runtime:retry").length, p4 ? 1 : 0);
    assert.ok(folded.includes("frame:events"));
    assert.ok(folded.includes("frame:snapshot"));
    assert.ok(!folded.includes("/agent/session-events"));
    assert.ok(folded.includes("realtime_chat_status"));
    if (runtime === "linux") assert.ok(folded.includes("ensure_voice_runtime"));

    await reset();
    await click(voice);
    await page.waitForFunction(() => fixture.calls.includes("load_device_asr_settings") && fixture.calls.includes("/agent/status"));
    await panel.getByText("语音识别已配置", { exact: true }).waitFor();
    await assertAutomatic();
    assert.ok((await calls()).includes("check_codex_accessibility_permission"));
    if (runtime === "esp-p4") assert.ok((await calls()).includes(runtimeCommand));
    assert.ok(!(await calls()).includes("load_voice_chat_settings"));
    assert.equal(await page.locator(".voice-panel__advanced--diagnostics").evaluate(el => el.open), true);
    assert.equal(await page.locator("#voice-mock-inject-input").inputValue(), "draft before folding");
    await page.getByText("PTT while folded", { exact: true }).waitFor();
    await reset();
    await click(chat);
    await page.waitForFunction(() => fixture.calls.includes("load_voice_chat_settings") && fixture.calls.includes("load_device_asr_settings"));
    await page.getByRole("button", { name: "结束聊天" }).waitFor();
    await page.getByText("Reply received while folded", { exact: false }).last().waitFor();
    assert.deepEqual(await page.evaluate(() => fixture.writes), []);
    const legacyChecks = await page.evaluate(() => fixture.legacyChecks);
    if (p4) {
      assert.deepEqual(legacyChecks, []);
      assert.deepEqual(await starts(), [restore("restore"), restore("retry")]);
      assert.ok((await controls()).every(item => item.interactive === false));
    } else {
      assert.ok(legacyChecks.length >= 2 && legacyChecks.every(input => input?.statusOnly === true));
      assert.equal((await starts()).length, 1);
    }
    assert.deepEqual(errors, []);
    await page.close();
    console.log("PASS folded panels, session updates and reopen refresh (" + runtime + ")");
  }
} finally {
  await browser.close();
}
