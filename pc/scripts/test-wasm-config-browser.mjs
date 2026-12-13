// Exercise the real component details dialog with delayed USB/Wi-Fi receipts.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.PET_TEST_URL || "http://127.0.0.1:4173";
assert.equal(new URL(base).hostname, "127.0.0.1");
const browser = await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*", route => new URL(route.request().url()).origin === base ? route.continue() : route.abort());
  await page.route("**/__wasm_config_test", route => route.fulfill({
    contentType: "text/html", body: '<div id="root"></div>',
  }));
  await page.goto(base + "/__wasm_config_test");
  await page.evaluate(async () => {
    const Refresh = (await import("/@react-refresh")).default;
    Refresh.injectIntoGlobalHook(window);
    window.$RefreshReg$ = () => {};
    window.$RefreshSig$ = () => type => type;
    window.__vite_plugin_react_preamble_installed__ = true;
    const React = (await import("/node_modules/.vite/deps/react.js")).default;
    const client = await import("/node_modules/.vite/deps/react-dom_client.js");
    const { default: Modal } = await import("/src/component-center/ComponentPreviewModal.jsx");
    const { featureTarget } = await import("/src/component-center/component-features.js");
    const root = (client.createRoot || client.default.createRoot)(document.getElementById("root"));
    const component = { id: "config-test", name: "测试组件", dashboard: {}, wasmConfig: {
      engine: "p4-wasm-config-v1", fields: [{ type: "text", id: "nickname", label: "昵称", slot: 0 }],
    } };
    window.writes = [];
    window.__TAURI_INTERNALS__ = { invoke: async (command, args) => {
      const board = args.expectedBoardDeviceId;
      if (command === "wasm_component_config_read") {
        if (window.failRead) throw Error("本机配置不可读");
        if (board === "A") await new Promise(resolve => { window.finishA = resolve; });
        return {
          deviceSynced: Boolean(board), deviceSupported: Boolean(board),
          transport: board === "A" ? "usb" : board ? "wifi" : "offline",
          slots: board === "B" ? {} : { 0: board || "本机稿" }, localSlots: { 0: "本机稿" },
        };
      }
      if (command === "wasm_component_config_save") {
        window.writes.push(args);
        return { deviceSynced: Boolean(board) };
      }
      throw Error(command);
    } };
    window.showBoard = board => {
      const usb = { connected: board === "A", boardDeviceId: "A" };
      const wifi = board === "B" ? { controlTrusted: true, wifiConnected: true, boardDeviceId: board } : null;
      root.render(React.createElement(Modal, {
        component, kind: "tool", isLocal: true, usb, capabilityTarget: featureTarget(usb, wifi),
        deviceConnected: Boolean(board), onClose: () => root.render(null),
      }));
    };
    window.showBoard("A");
  });
  await page.waitForFunction(() => typeof window.finishA === "function");
  const input = page.getByLabel("昵称", { exact: false });
  assert.equal(await input.isDisabled(), true);
  await page.evaluate(() => window.showBoard("B"));
  const sync = page.getByRole("button", { name: "保存并同步到设备" });
  await sync.waitFor();
  await page.evaluate(() => window.finishA());
  await page.waitForFunction(() => !document.querySelector("#wasm-cfg-nickname").disabled);
  assert.equal(await input.inputValue(), "");
  await page.getByRole("button", { name: "载入本机配置" }).click();
  assert.equal(await input.inputValue(), "本机稿");
  await sync.click();
  await page.evaluate(() => window.showBoard(null));
  const local = page.getByRole("button", { name: "保存到本机" });
  await local.click();
  assert.deepEqual(await page.evaluate(() => window.writes.map(row => row.expectedBoardDeviceId)), ["B", null]);
  await page.getByRole("button", { name: "恢复设备默认" }).click();
  await page.getByText("已清除本机覆盖项，设备端默认设置尚未确认").waitFor();
  await page.evaluate(() => { window.failRead = true; });
  await page.getByRole("button", { name: "重新读取" }).click();
  await page.getByText("本机配置不可读", { exact: false }).waitFor();
  assert.equal(await local.isDisabled(), true);
  assert.deepEqual(errors, []);
  console.log("PASS late A read after B connection, exact Wi-Fi save target, explicit local draft, offline save/reset, failed-read write guard");
} finally {
  await browser.close();
}
