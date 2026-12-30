import { installDesktopFixture } from "./desktop-ipc-fixture.mjs";
// Exercise the dashboard menu, confirmation dialog and setup handoff together.
// Run against built dist with PET_TEST_ENGINE=webkit and again with chromium.
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { chromium, webkit } from "playwright";

const base = process.env.PET_TEST_URL || "http://127.0.0.1:4173";
assert.equal(new URL(base).hostname, "127.0.0.1");
const engine = process.env.PET_TEST_ENGINE || "chromium";
assert.ok(["chromium", "webkit"].includes(engine));
const dist = process.env.PET_TEST_URL ? null :
  fs.realpathSync(process.env.PET_TEST_DIST || fileURLToPath(new URL("../dist", import.meta.url)));
const browser = engine === "webkit" ? await webkit.launch()
  : await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage({ viewport: { width: 900, height: 540 } });
  page.setDefaultTimeout(7000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== new URL(base).origin) return route.abort();
    if (!dist) return route.continue();
    const file = path.resolve(dist, "." + (url.pathname === "/" ? "/index.html" : decodeURIComponent(url.pathname)));
    if (!file.startsWith(dist + path.sep) || !fs.existsSync(file)
        || !fs.realpathSync(file).startsWith(dist + path.sep) || !fs.statSync(file).isFile()) return route.abort();
    return route.fulfill({ path: file });
  });
  await page.addInitScript(installDesktopFixture);
  await page.addInitScript(() => {
    Object.defineProperty(navigator, "platform", { value: "MacIntel" });
    localStorage.setItem("pet-manager.device-guide-seen", "1");
    const binding = { boardDeviceId: "p4-123456789abc", desktopDeviceId: "desktop-test", wifiSsid: "USB(test)" };
    window.actions = [];
    window.commands = [];
    window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      unregisterCallback: () => {},
      invoke: async (cmd, args) => {
        if (cmd === "export_diagnostic_logs") {
          commands.push({ cmd, args });
          return { records: 3, partial: false };
        }
        if (cmd === "load_generation_provider_configs") return {};
        if (cmd === "list_appearance_sources") return { sources: [], root: "" };
        if (cmd === "usb_query_active_appearance") return {
          ...binding, activeSlot: 0, appearanceId: "builtin-terrier", appearanceMatch: "pack",
          activePackId: "test", connectionId: window.connectionId || "7", bootId: "a".repeat(16),
        };
        if (["send_device_test_message", "usb_set_screen_page", "usb_reconcile_appearance_unknown",
          "usb_sync_appearance", "usb_get_diagnostics", "set_keep_awake_mode"].includes(cmd)) {
          commands.push({ cmd, args });
          if (cmd === "usb_reconcile_appearance_unknown") throw Error("appearance_recovery_no_pending");
          if (cmd === "usb_sync_appearance") return { ok: true, reusedSlot: true };
          return {};
        }
        if (cmd === "load_device_bindings") return sessionStorage.getItem("unbound") ? [] : [binding];
        if (cmd === "device_connection_snapshot") return window.fixtureDeviceSnapshot(
          await window.__TAURI_INTERNALS__.invoke("usb_get_status"), args.refreshWifi ? { address:null, status:null } : undefined);
        if (cmd === "usb_get_status") return { connected: true, ...binding, runtime: "esp-p4", portName: "test",
          transport: "usb", capabilities: { testMessageReceipt: true },
          connectionId: window.connectionId || "7", bootId: "a".repeat(16) };
        if (cmd === "plugin:dialog|message") {
          if (!args.message.includes(binding.boardDeviceId)) throw Error("missing confirmation target");
          if (window.switchDuringConfirmation) window.connectionId = "8";
          actions.push("confirm");
          return window.confirmed ? "Yes" : "No";
        }
        if (cmd === "remove_device_binding") {
          if (args.expectedConnectionId !== "7" || args.expectedBootId !== "a".repeat(16)) throw Error("missing binding guard");
          actions.push("remove:" + args.boardDeviceId);
          if (window.failDelete) throw Error("fixture write failed");
          sessionStorage.setItem("unbound", "1");
          return [];
        }
        if (cmd === "get_or_create_desktop_device_id") return binding.desktopDeviceId;
        if (cmd === "save_device_binding") {
          if (args.automatic && sessionStorage.getItem("unbound")) throw Error("device_binding_manual_required");
          actions.push("save:" + args.binding.boardDeviceId);
          sessionStorage.removeItem("unbound");
          return;
        }
        if (cmd.startsWith("plugin:event|")) return 1;
        throw Error("Fixture has no " + cmd);
      },
    };
    Object.defineProperty(navigator, "clipboard", { value: {
      writeText: async text => {
        if (!window.allowCopy) throw Error("denied");
        window.copied = text;
      },
    } });
  });
  await page.goto(base);
  const menu = page.getByRole("button", { name: "设备操作" });
  const list = page.getByRole("menu", { name: "设备操作" });
  const item = name => list.getByRole("menuitem", { name, exact: true });
  const dismiss = async () => {
    const close = page.getByRole("button", { name: "关闭通知" });
    while (await close.count()) await close.first().click();
  };
  const clickAction = async name => {
    await menu.click();
    await item(name).click();
    await list.waitFor({ state: "detached" });
  };
  const getCommands = cmd => page.evaluate(c => commands.filter(row => row.cmd === c).map(row => row.args), cmd);
  const isFocused = locator => locator.evaluate(el => el === document.activeElement);
  await menu.waitFor();
  assert.equal(await menu.evaluate(el => el.closest("main").tabIndex), -1);
  for (const theme of ["classic", "pine", "apricot", "strawberry"]) {
    await page.evaluate(name => { document.documentElement.dataset.desktopTheme = name; }, theme);
    await menu.click();
    await item("重新同步形象").waitFor();
    assert.equal(await list.locator("button").count(), 10);
    assert.equal(await item("导出诊断日志").count(), 1);
    assert.ok(await list.locator("button").evaluateAll(items => items.every(button => {
      const { x, y, width, height } = button.getBoundingClientRect();
      return button.contains(document.elementFromPoint(x + width / 2, y + height / 2));
    })), "no overlay blocks the menu in " + theme);
    await menu.click();
    await list.waitFor({ state: "detached" });
  }

  // WebKit previously focused <main> at mousedown and removed the menu
  // before click. Moving off the item must still cancel rather than dispatch.
  await menu.click();
  await item("解绑设备").hover();
  await page.mouse.down();
  assert.ok(await isFocused(item("解绑设备")));
  await page.mouse.move(8, 8);
  await page.mouse.up();
  assert.deepEqual(await page.evaluate(() => actions), []);
  await page.locator(".page-shell__title").first().click();
  await list.waitFor({ state: "detached" });
  await menu.focus();
  await page.keyboard.press("ArrowUp");
  assert.ok(await isFocused(item("解绑设备")));
  await page.keyboard.press("ArrowDown");
  assert.ok(await isFocused(item("发送测试消息")));
  await page.keyboard.press("Escape");
  assert.ok(await isFocused(menu));
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Tab");
  await list.waitFor({ state: "detached" });
  await page.setViewportSize({ width: 1200, height: 760 });

  await clickAction("导出诊断日志");
  await page.getByText("诊断日志已导出", { exact: true }).waitFor();
  const logExports = await getCommands("export_diagnostic_logs");
  assert.equal(logExports.length, 1);
  assert.equal(logExports[0].snapshot.connection, "usb");
  assert.equal(JSON.stringify(logExports[0]).includes("p4-123456789abc"), false);
  await dismiss();

  await clickAction("发送测试消息");
  assert.deepEqual(await getCommands("send_device_test_message"),
    [{ boardDeviceId: "p4-123456789abc", connectionId: "7", bootId: "a".repeat(16) }]);
  await dismiss();
  await menu.click();
  const toggle = list.getByRole("menuitemcheckbox");
  await toggle.locator(".dashboard-actions-menu__switch").click();
  assert.equal(await toggle.getAttribute("aria-checked"), "true");
  await page.keyboard.press("Space");
  assert.equal(await toggle.getAttribute("aria-checked"), "false");
  assert.deepEqual((await getCommands("set_keep_awake_mode")).slice(-2), [{ blockSleep: true }, { blockSleep: false }]);
  await page.keyboard.press("Escape");

  await clickAction("设备返回主屏");
  assert.deepEqual(await getCommands("usb_set_screen_page"), [{ expectedBoardDeviceId: "p4-123456789abc", page: "main" }]);
  await dismiss();
  await clickAction("核对形象状态");
  await page.getByText("当前待处理记录已核对").waitFor();
  assert.equal((await getCommands("usb_reconcile_appearance_unknown")).length, 1);
  assert.equal((await getCommands("usb_sync_appearance")).length, 0);
  await dismiss();
  await clickAction("重新同步形象");
  const sync = await getCommands("usb_sync_appearance");
  assert.equal(sync.length, 1);
  assert.equal(sync[0].appearanceId, "builtin-terrier");
  assert.equal(sync[0].expectedConnectionId, "7");
  await dismiss();
  for (const [name, title] of [
    ["从文件升级 ESP32-P4 固件", "ESP32-P4 固件升级"], ["ESP32-P4 设备诊断", "ESP32-P4 设备诊断"],
  ]) {
    await clickAction(name);
    const dialog = page.getByRole("dialog", { name: title });
    await dialog.waitFor();
    await dialog.getByRole("button", { name: "关闭", exact: true }).click();
    await dialog.waitFor({ state: "detached" });
  }
  assert.equal((await getCommands("usb_get_diagnostics"))[0].expectedBoardDeviceId, "p4-123456789abc");
  await clickAction("解绑设备");
  await page.waitForFunction(() => actions.includes("confirm"));
  assert.deepEqual(await page.evaluate(() => actions), ["confirm"]);
  await page.evaluate(() => { window.confirmed = true; window.switchDuringConfirmation = true; });
  await clickAction("解绑设备");
  await page.getByText(/确认期间设备连接已改变/).waitFor();
  assert.deepEqual(await page.evaluate(() => actions), ["confirm", "confirm"]);
  await dismiss();
  await page.evaluate(() => {
    window.switchDuringConfirmation = false;
    window.connectionId = "7";
    window.dispatchEvent(new Event("focus"));
    window.failDelete = true;
  });
  await clickAction("解绑设备");
  await page.getByText(/fixture write failed/).waitFor();
  assert.equal(await menu.isVisible(), true);
  await dismiss();

  await clickAction("复制桌面设备 ID");
  await page.getByText("复制失败", { exact: true }).waitFor();
  assert.equal(await page.getByText("已复制桌面设备 ID", { exact: true }).count(), 0);
  await dismiss();
  await page.evaluate(() => { window.allowCopy = true; });
  await menu.focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("ArrowDown");
  assert.ok(await isFocused(item("复制桌面设备 ID")));
  await page.keyboard.press("Enter");
  await page.getByText("已复制桌面设备 ID", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.copied), "desktop-test");
  await dismiss();

  await page.evaluate(() => { window.failDelete = false; });
  await clickAction("解绑设备");
  const scan = page.getByRole("button", { name: "重新扫描" });
  await scan.waitFor();
  assert.deepEqual(await page.evaluate(() => actions),
    ["confirm", "confirm", "confirm", "remove:p4-123456789abc", "confirm", "remove:p4-123456789abc"]);
  await page.reload();
  await scan.waitFor();
  await scan.click();
  await menu.waitFor();
  assert.deepEqual(await page.evaluate(() => actions), ["save:p4-123456789abc"]);
  assert.deepEqual(errors, []);
  console.log("PASS", engine, "all ten device actions including log export, four themes, mouse/keyboard focus, guarded unbinding and rebind.");
} finally {
  await browser.close();
}
