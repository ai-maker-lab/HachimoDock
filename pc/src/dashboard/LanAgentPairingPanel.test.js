import assert from "node:assert/strict";
import test from "node:test";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { buildSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

const require = createRequire(import.meta.url);
const bundle = buildSync({
  entryPoints: [fileURLToPath(new URL("./LanAgentPairingPanel.jsx", import.meta.url))],
  bundle: true, write: false, platform: "node", format: "cjs", packages: "external",
  external: ["../shell/DeviceContext.jsx"], loader: { ".css": "empty" },
});

function renderPanel(overrides, usb = {}) {
  const pairedStatus = {
    address: "fixture", boardDeviceId: "board", bootId: "boot", controlTrusted: true,
    wirelessOta: true, firmwareDisposition: "update", firmware: "0.7.148-p4-r348-wifi6",
    bundledFirmwareVersion: "0.7.148-p4-r349-wifi6", ...overrides,
  };
  const useDeviceContext = () => ({ wifiPairing: pairedStatus.address, pairedStatus });
  const module = { exports: {} };
  runInNewContext(bundle.outputFiles[0].text, {
    module, exports: module.exports,
    require(id) {
      if (id.endsWith("DeviceContext.jsx")) return { useDeviceContext };
      // Static rendering has no layout phase or native effects.
      if (id === "react") return { ...React, useLayoutEffect: React.useEffect };
      return require(id);
    },
  });
  return renderToStaticMarkup(React.createElement(module.exports.default, { usb }));
}

test("wireless maintenance only offers a confirmed newer bundle and keeps manual refresh", () => {
  assert.match(renderPanel({}), /无线更新固件/);
  for (const fields of [
    { firmwareDisposition: "latest", firmware: "0.7.148-p4-r349-wifi6", buildId: "other" },
    { firmwareDisposition: "latest", firmware: "0.7.148-p4-r350-wifi6" },
    { firmwareDisposition: "unknown", firmware: "unknown" },
    { firmwareDisposition: undefined, bundledFirmwareVersion: undefined },
    { firmwareDisposition: "unknown", bundledFirmwareVersion: "" },
    { firmwareDisposition: "blocked" }, { bundledFirmwareRollbackBlocked: true },
    { firmwareDisposition: "needsTrust" }, { firmwareDisposition: "needsUsb" },
    { firmwareDisposition: "usbBusy" }, { usbActive: true },
    { wirelessOta: false }, { controlTrusted: false },
  ]) {
    const html = renderPanel(fields);
    assert.doesNotMatch(html, /无线更新固件/);
    assert.match(html, /刷新状态/);
  }
  assert.doesNotMatch(renderPanel({}, { connected: true }), /无线更新固件/);
});
