// Exercise the shipped firmware UI against a loopback Tauri fixture, without a device.
import assert from "node:assert/strict";
import { chromium } from "playwright";

const base = process.env.PET_TEST_URL || "http://127.0.0.1:4173";
assert.equal(new URL(base).hostname, "127.0.0.1");
const browser = await chromium.launch({ executablePath: process.env.PET_TEST_BROWSER });
try {
  for (const wireless of [false, true]) for (const menu of [false, true]) {
    for (const outcome of ["valid", "font-pending", "rejected"]) {
      const page = await browser.newPage();
      try {
        await page.route("**/*", route => {
          const url = new URL(route.request().url());
          if (url.origin !== base) return route.abort();
          if (url.pathname === "/__ota") return route.fulfill({ contentType: "text/html", body: '<main id="root"></main>' });
          return route.continue();
        });
        await page.goto(base + "/__ota");
        await page.evaluate(async ({ wireless, menu, outcome }) => {
          const refresh = (await import("/@react-refresh")).default;
          refresh.injectIntoGlobalHook(window);
          window.$RefreshReg$ = () => {};
          window.$RefreshSig$ = () => type => type;
          window.__vite_plugin_react_preamble_installed__ = true;
          const React = (await import("/@id/react")).default;
          const { createRoot } = (await import("/@id/react-dom/client")).default;
          const { default: Modal } = await import("/src/dashboard/FirmwareUpdateModal.jsx");
          const { default: Nav } = await import("/src/shell/FirmwareUpdateNavItem.jsx");
          const { ToastProvider, default: ToastStack } = await import("/src/shell/ToastStack.jsx");
          const h = React.createElement, boardDeviceId = "p4-010203040506", bootId = "0000000000000001";
          const firmware = "0.7.1-p4-r301-wifi6", version = "0.7.1-p4-r341-wifi6";
          const usb = wireless ? { connected: false } : { connected: true, runtime: "esp-p4", boardDeviceId, connectionId: "1", firmware };
          const wifi = wireless ? { wifiConnected: true, controlTrusted: true, wirelessOta: true, boardDeviceId, bootId, firmware, bundledFirmwareVersion: version, firmwareDisposition: "update" } : null;
          window.updateCalls = [];
          window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
          window.__TAURI_INTERNALS__ = {
            transformCallback: () => 1, unregisterCallback() {},
            async invoke(command, args) {
              if (command === "plugin:dialog|open") return "firmware.bin";
              if (command === "usb_get_bundled_firmware_info") return { currentVersion: firmware, version, firmwareDisposition: "update", boardModel: "wifi6" };
              if (command === "device_update_firmware") {
                window.updateCalls.push(args);
                if (outcome === "rejected") throw "firmware_image_rolled_back";
                return { version, connectionId: "1", bootId: "0000000000000002", fontSyncPending: outcome === "font-pending" };
              }
              if (/^(usb|lan)_update_/.test(command)) throw Error("unexpected update command");
              return 1;
            },
          };
          createRoot(document.querySelector("#root")).render(h(ToastProvider, null,
            menu ? h(Nav, { usb, wifi }) : h(Modal, { open: true, usb, wifi, expectedBoardDeviceId: boardDeviceId, expectedWifiBootId: wireless ? bootId : undefined }),
            h(ToastStack)));
        }, { wireless, menu, outcome });
        if (!menu) await page.getByRole("button", { name: /选择 firmware.bin/ }).click();
        await page.getByRole("button", { name: menu ? "更新" : "开始升级", exact: true }).click();
        await page.getByText(outcome === "rejected" ? /设备回到了升级前/ : menu ? "设备固件已更新" : "新固件已在设备上确认有效", { exact: outcome !== "rejected" }).waitFor();
        assert.equal(await page.getByText(/气泡字库仍待同步/).count(), Number(outcome === "font-pending"));
        const calls = await page.evaluate(() => window.updateCalls);
        assert.equal(calls.length, 1);
        assert.ok(calls[0].updateId);
        assert.deepEqual(calls[0].target, {
          transport: wireless ? "wifi" : "usb", boardDeviceId: "p4-010203040506",
          bootId: wireless ? "0000000000000001" : "", connectionId: wireless ? "" : "1",
        });
        assert.deepEqual(calls[0].image, menu ? { source: "bundled" } : { source: "file", path: "firmware.bin" });
        console.log(wireless ? "Wi-Fi" : "USB", menu ? "sidebar" : "file picker", outcome, "PASS");
      } finally { await page.close(); }
    }
  }
} finally { await browser.close(); }
