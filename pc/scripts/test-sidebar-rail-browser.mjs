// Exercise the built desktop, or use PET_TEST_URL for local Vite development.
// Real React shell, synthetic USB state and no device writes or external network.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, webkit } from "playwright";
import { DESKTOP_THEME_KEY } from "../src/lib/desktop-theme.js";
import { installDesktopFixture } from "./desktop-ipc-fixture.mjs";

const base = new URL(process.env.PET_TEST_URL || "http://127.0.0.1:4173");
assert.equal(base.hostname, "127.0.0.1");
const dist = process.env.PET_TEST_URL ? null :
  fs.realpathSync(process.env.PET_TEST_DIST || fileURLToPath(new URL("../dist", import.meta.url)));
const engine = process.env.PET_TEST_ENGINE || "chromium";
assert.ok(["chromium", "webkit"].includes(engine));
const browser = engine === "webkit" ? await webkit.launch()
  : await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage({ viewport: { width: 1200, height: 760 } });
  page.setDefaultTimeout(7000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== base.origin) return route.abort();
    if (!dist) return route.continue();
    const file = path.resolve(dist, "." + (url.pathname === "/" ? "/index.html" : decodeURIComponent(url.pathname)));
    if (!file.startsWith(dist + path.sep) || !fs.existsSync(file)
        || !fs.realpathSync(file).startsWith(dist + path.sep) || !fs.statSync(file).isFile()) return route.abort();
    return route.fulfill({ path: file });
  });
  await page.addInitScript(installDesktopFixture);
  await page.addInitScript(themeKey => {
    localStorage.setItem("pet-manager.device-guide-seen", "1");
    if (!localStorage.getItem(themeKey)) localStorage.setItem(themeKey, "strawberry");
    const binding = { boardDeviceId: "p4-123456789abc", desktopDeviceId: "desktop-test" };
    const device = { connected: true, ...binding, transport: "usb", runtime: "esp-p4", portName: "test",
      connectionId: "7", bootId: "a".repeat(16), capabilities: {} };
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1, unregisterCallback() {},
      async invoke(cmd, args = {}) {
        switch (cmd) {
          case "load_generation_provider_configs": return {};
          case "load_device_bindings": return [binding];
          case "device_connection_snapshot": return window.fixtureDeviceSnapshot(device,
            args.refreshWifi ? { address: null, status: null } : undefined);
          case "usb_get_status": return device;
          case "usb_get_bundled_firmware_info": return { boardModel: "wifi6", firmwareDisposition: "update" };
          case "device_update_firmware": window.unexpectedUpdate = true; break;
          case "plugin:event|listen": return 1;
          case "plugin:event|unlisten": return;
        }
        throw Error("Unsupported fixture call " + cmd);
      },
    };
  }, DESKTOP_THEME_KEY);
  await page.goto(base.href);
  const rail = page.locator(".app-sidebar");
  const toggle = rail.locator(".sidebar-rail-toggle");
  const theme = rail.locator(".sidebar-theme__toggle");
  const assertWidth = async width => {
    await page.waitForFunction(w => document.querySelector(".app-sidebar")?.offsetWidth === w, width);
    assert.equal(await toggle.getAttribute("aria-expanded"), width === 64 ? "false" : "true");
    assert.equal(await rail.evaluate(node => node.scrollWidth <= node.clientWidth), true);
  };
  await assertWidth(208);
  const original = await page.locator(".app-content").elementHandle();
  await toggle.click();
  await assertWidth(64);
  const gallery = rail.getByRole("button", { name: "形象画廊" });
  await gallery.hover();
  const hint = await gallery.locator(".sidebar-nav-label").boundingBox();
  assert.ok(hint.x >= 64 && hint.width > 40 && hint.y < 760);
  const ota = rail.locator(".sidebar-firmware-update__action");
  await ota.waitFor();
  assert.equal(await ota.innerText(), "更新");
  await rail.locator(".sidebar-firmware-update > svg").click();
  assert.equal(await page.evaluate(() => Boolean(window.unexpectedUpdate)), false);
  for (const name of ["apricot", "pine", "classic", "strawberry"]) {
    await theme.click();
    await rail.locator('input[value="' + name + '"]').click();
    await page.waitForFunction(id => document.documentElement.dataset.desktopTheme === id, name);
    await assertWidth(64);
  }
  await page.keyboard.press("Control+Backslash");
  await assertWidth(208);
  await page.keyboard.press("Meta+Backslash");
  await assertWidth(64);
  assert.equal(await original.evaluate(node => node === document.querySelector(".app-content")), true);
  await page.evaluate(() => document.body.appendChild(document.createElement("textarea")).focus());
  await page.keyboard.press("Control+Backslash");
  await assertWidth(64);
  await page.reload();
  await assertWidth(64);
  await page.setViewportSize({ width: 1080, height: 720 });
  assert.equal(await toggle.isVisible(), false);
  assert.equal(await gallery.isVisible(), true);
  await page.setViewportSize({ width: 600, height: 460 });
  await rail.locator(".compact-nav-toggle").click();
  await gallery.waitFor();
  await page.keyboard.press("Escape");
  await gallery.waitFor({ state: "hidden" });
  await page.keyboard.press("Control+Backslash");
  // WebKit excludes the viewport scrollbar from media-query width.
  await page.setViewportSize({ width: 1100, height: 490 });
  await assertWidth(64);
  await theme.click();
  await rail.locator('input[value="classic"]').click();
  assert.equal(await rail.evaluate(node => node.scrollTop > 0), true);
  await toggle.click();
  await assertWidth(208);
  await page.reload();
  await assertWidth(208);
  assert.deepEqual(errors, []);
  console.log(engine + " sidebar rail passed");
} finally { await browser.close(); }
