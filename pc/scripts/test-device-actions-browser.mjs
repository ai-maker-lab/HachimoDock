// Exercise the dashboard menu, confirmation dialog and setup handoff together.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.PET_TEST_URL || "http://127.0.0.1:4173";
assert.equal(new URL(base).hostname, "127.0.0.1");
const browser = await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  const page = await browser.newPage();
  page.setDefaultTimeout(7000);
  await page.addInitScript(() => {
    localStorage.setItem("pet-manager.device-guide-seen", "1");
    const binding = { boardDeviceId: "p4-123456789abc", desktopDeviceId: "desktop-test", wifiSsid: "USB(test)" };
    window.actions = [];
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 1,
      unregisterCallback: () => {},
      invoke: async (cmd, args) => {
        if (cmd === "load_device_bindings") return sessionStorage.getItem("unbound") ? [] : [binding];
        if (cmd === "usb_get_status") return { connected: true, ...binding, runtime: "esp-p4", portName: "test",
          transport: "usb", connectionId: window.connectionId || "7", bootId: "a".repeat(16) };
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
  const clickAction = async name => {
    await menu.click();
    await page.getByRole("menuitem", { name, exact: true }).click();
  };
  await clickAction("解绑设备");
  await page.waitForFunction(() => actions.includes("confirm"));
  assert.deepEqual(await page.evaluate(() => actions), ["confirm"]);
  await page.evaluate(() => { window.confirmed = true; window.switchDuringConfirmation = true; });
  await clickAction("解绑设备");
  await page.getByText(/确认期间设备连接已改变/).waitFor();
  assert.deepEqual(await page.evaluate(() => actions), ["confirm", "confirm"]);
  await page.evaluate(() => {
    window.switchDuringConfirmation = false;
    window.connectionId = "7";
    window.dispatchEvent(new Event("focus"));
    window.failDelete = true;
  });
  await clickAction("解绑设备");
  await page.getByText(/fixture write failed/).waitFor();
  assert.equal(await menu.isVisible(), true);

  await clickAction("复制桌面设备 ID");
  await page.getByText("复制失败", { exact: true }).waitFor();
  assert.equal(await page.getByText("已复制桌面设备 ID", { exact: true }).count(), 0);
  await page.evaluate(() => { window.allowCopy = true; });
  await clickAction("复制桌面设备 ID");
  await page.getByText("已复制桌面设备 ID", { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.copied), "desktop-test");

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
  console.log("PASS Cancel, delete failure, clipboard denial/success, single confirmed delete, manual USB rebind after reload.");
} finally {
  await browser.close();
}
