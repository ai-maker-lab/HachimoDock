// In-memory Tauri replies only. No desktop process or login service is contacted.
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { chromium } from "playwright";

const root = fileURLToPath(new URL("../", import.meta.url));
const { outputFiles } = await build({
  absWorkingDir: root, bundle: true, write: false, format: "iife",
  loader: { ".css": "empty" },
  define: { "process.env.NODE_ENV": '"production"' },
  stdin: { loader: "jsx", resolveDir: root, contents:
    'import React from "react"; import { createRoot } from "react-dom/client"; import Login from "./src/DesktopLogin.jsx"; const root=createRoot(document.querySelector("main")); window.render=active=>root.render(<Login active={active}/>); render(false);' },
});
const browser = await chromium.launch({ headless: true, executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(4000);
  await page.route("**/*", route => route.abort());
  await page.setContent("<main></main>");
  await page.evaluate(() => {
    window.calls = [];
    window.statusReply = { enabled: false, available: true, message: "未添加" };
    window.__TAURI_INTERNALS__ = {
      invoke: async (command, args) => {
        window.calls.push([command, args]);
        if (command === "desktop_login_status") return window.statusReply;
        if (command !== "set_desktop_login") throw Error(command);
        if (window.rejectNext) throw "无法更新设置";
        if (window.hold) await new Promise(resolve => { window.finish = resolve; });
        return window.statusReply = { enabled: args.enabled, available: true, message: args.enabled ? "已添加" : "未添加" };
      },
    };
  });
  await page.addScriptTag({ content: outputFiles[0].text });
  const toggle = page.getByRole("switch", { name: "登录时后台运行" });
  const writes = () => page.evaluate(() => window.calls.filter(([command]) => command === "set_desktop_login").map(([, args]) => args));
  await toggle.waitFor();
  assert.equal(await toggle.isDisabled(), true);
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  await page.evaluate(() => window.render(true));
  await page.getByText("未添加", { exact: true }).waitFor();
  assert.deepEqual(await writes(), []);
  await page.evaluate(() => { window.hold = true; });
  await toggle.click();
  await page.getByText("正在更新登录设置…").waitFor();
  assert.equal(await toggle.isDisabled(), true);
  assert.equal(await toggle.isChecked(), false);
  await page.evaluate(() => {
    window.dispatchEvent(new Event("focus"));
    window.hold = false;
    window.finish();
  });
  await page.getByText("已添加", { exact: true }).waitFor();
  assert.equal(await toggle.isChecked(), true);
  await toggle.click();
  await page.getByText("未添加", { exact: true }).waitFor();
  assert.equal(await toggle.isChecked(), false);
  assert.deepEqual(await writes(), [{ enabled: true }, { enabled: false }]);
  console.log("PASS explicit login opt-in, confirmed state, focus suppression and opt-out");

  await page.evaluate(() => { window.rejectNext = true; });
  await toggle.click();
  await page.getByText("无法更新设置").waitFor();
  assert.equal(await toggle.isChecked(), false);
  assert.equal(await toggle.isDisabled(), true);
  await page.evaluate(() => {
    window.statusReply = { enabled: false, available: false, message: "冲突项已保留" };
  });
  await page.getByRole("button", { name: "重新读取" }).click();
  await page.getByText("冲突项已保留").waitFor();
  assert.equal(await toggle.isDisabled(), true);
  assert.deepEqual(await writes(), [{ enabled: true }, { enabled: false }, { enabled: true }]);
  console.log("PASS failed change stays unconfirmed, manual read never replays and conflicts disable changes");
} finally {
  await browser.close();
}
