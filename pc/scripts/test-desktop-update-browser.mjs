// Exercise the production bundle against local Tauri fixtures. No live server,
// user profile, real download, native installation or network access required.
import assert from "node:assert/strict";
import { chromium } from "playwright";
import { resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { existsSync } from "node:fs";
import { installDesktopFixture } from "./desktop-ipc-fixture.mjs";

const root = fileURLToPath(new URL("../dist/", import.meta.url));
const origin = "http://127.0.0.1:4173";
const browser = await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage({ serviceWorkers: "block" });
  page.setDefaultTimeout(6000);
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    const path = resolve(root, url.pathname === "/" ? "index.html" : url.pathname.slice(1));
    if (url.origin !== origin || !path.startsWith(resolve(root) + sep) || !existsSync(path)) return route.abort();
    return route.fulfill({ path });
  });
  await page.addInitScript(installDesktopFixture);
  await page.addInitScript(() => {
    localStorage.setItem("pet-manager.device-guide-seen", "1");
    const handlers = new Map();
    let serial = 0;
    window.attempts = [];
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    window.__TAURI_INTERNALS__ = {
      transformCallback(fn) { handlers.set(++serial,fn); return serial; },
      unregisterCallback(id) { handlers.delete(id); },
      async invoke(cmd, args) {
        if (cmd === "plugin:event|listen" && args.event === "desktop-update-progress") {
          window.progress = handlers.get(args.handler);
          return args.handler;
        }
        if (cmd.startsWith("plugin:event|")) return 1;
        if (cmd === "load_device_bindings") return [];
        if (cmd === "get_or_create_desktop_device_id") return "mock-desktop";
        if (cmd === "device_connection_snapshot") return window.fixtureDeviceSnapshot(
          { connected:false }, args.refreshWifi ? { address:null, status:null } : undefined);
        if (cmd === "check_desktop_update") {
          return { currentVersion:"0.1.329", release:{version:"0.1.330",
            size:12000000, notes:"新版说明 <img src=x> 仅作文本显示", sha256:"a".repeat(64) } };
        }
        if (cmd === "install_desktop_update") {
          window.attempts.push(args);
          if (window.attempts.length === 1) throw "已取消更新";
          window.progress({ payload:42 });
          return new Promise((_, reject) => { window.fail = () => reject("更新包校验失败，已取消安装"); });
        }
        throw Error("Fixture has no " + cmd);
      }
    };
  });
  await page.goto(origin);
  await page.getByRole("button",{name:"其它设置"}).first().click();
  const panel = page.locator("#desktop-update");
  await panel.getByRole("button",{name:"检查更新"}).click();
  await panel.getByText(/新版本 v0\.1\.330/).waitFor();
  assert.equal(await panel.locator("img").count(),0);
  assert.match(await panel.innerText(), /<img src=x>/);
  assert.equal(await page.evaluate(()=>window.attempts.length),0);
  const install=panel.getByRole("button",{name:"下载并安装"});
  await install.click();
  await install.waitFor();
  await install.click();
  await panel.getByText(/正在下载更新 42%/).waitFor();
  await page.evaluate(()=>window.fail());
  await panel.getByText(/更新包校验失败/).waitFor();
  assert.equal(await panel.getByRole("button",{name:"检查更新"}).isEnabled(),true);
  const attempts=await page.evaluate(()=>window.attempts);
  assert.equal(attempts.length,2);
  assert.deepEqual(Object.keys(attempts[0]),["expected"]);
  assert.deepEqual(attempts[0],attempts[1]);
  console.log("Desktop update settings passed offline, including cancellation, progress and integrity failure.");
} finally { await browser.close(); }
