/**
 * [Input] DeviceDiagnosticsModal.jsx and shared styles.
 * [Output] Coverage for LCD metrics, ACK-gated diagnostics, crash/reset metrics,
 *          explicit confirmations, and asset-preserving recovery copy.
 * [Pos] test node in pc/src/dashboard
 * [Sync] If this file changes, update `pc/src/dashboard/.folder.md`.
 */

import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import { runInNewContext } from "node:vm";
import { buildSync } from "esbuild";
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "DeviceDiagnosticsModal.jsx"), "utf8");
const styles = readFileSync(join(here, "..", "styles.css"), "utf8");

function lcdRenderer() {
  const bundle = buildSync({ entryPoints: [join(here, "DeviceDiagnosticsModal.jsx")],
    bundle: true, write: false, platform: "node", format: "cjs", external: ["react"] });
  const module = { exports: {} };
  runInNewContext(bundle.outputFiles[0].text, { module, exports: module.exports, require: createRequire(import.meta.url) });
  return runtime => renderToStaticMarkup(React.createElement(module.exports.LcdMetrics, { runtime }));
}

test("LCD diagnostics separate the chosen driver and its evidence from the submitted frame count", () => {
  const render = lcdRenderer();
  assert.match(source, /<LcdMetrics runtime=\{runtime\}/);
  const html = render({ lcdPanel: "ST7102", lcdSelection: "verified-panel-id",
    lcdDsiLanes: 2, lcdDsiLaneMbps: 600, lcdPixelClockMHz: 40,
    renderSubmittedFrames: 0, renderUnchangedFrames: 12 });
  for (const text of ["ST7102", "已核对面板 ID", "2 通道", "每通道 600 Mbps", "像素时钟 40 MHz",
    "提交 0 帧", "画面未变跳过 12 帧"]) assert.ok(html.includes(text), text);
  assert.doesNotMatch(html, /已点亮|显示正常/);
  const fallback = render({ lcdPanel: "ST7701S", lcdSelection: "legacy-default" });
  assert.match(fallback, /ST7701S/);
  assert.match(fallback, /回退到默认驱动，未确认屏型/);
  assert.doesNotMatch(fallback, /已核对|DSI 配置|渲染计数/);
  assert.match(render({ lcdSelection: "verified-touch" }), /根据触控模组推断/);
  assert.match(render({ lcdSelection: "configured" }), /已保存的屏型配置/);
});

test("LCD diagnostics tolerate reduced Wi-Fi snapshots, partial DSI values and new firmware codes", () => {
  const render = lcdRenderer();
  assert.equal(render({}), "");
  assert.equal(render({ lcdPanel: {}, lcdSelection: "<bad>", lcdDsiLanes: 0, lcdDsiLaneMbps: -1,
    lcdPixelClockMHz: "40", renderSubmittedFrames: null, renderUnchangedFrames: 1.5 }), "");
  const pending = render({ lcdPanel: "unidentified", lcdSelection: "pending", lcdDsiLanes: 0 });
  assert.match(pending, /未识别/);
  assert.match(pending, /尚未完成识别/);
  assert.doesNotMatch(pending, /通道/);
  const partial = render({ lcdPanel: "NV3049F", lcdSelection: "new-code", lcdPixelClockMHz: 23 });
  assert.match(partial, /未知（new-code）/);
  assert.match(partial, /像素时钟 23 MHz/);
  assert.doesNotMatch(partial, /通道|提交|回退/);
});

test("diagnostics modal uses ACK-gated P4 commands", () => {
  for (const command of ["usb_get_diagnostics", "usb_reset_input_config", "usb_reboot_device"]) {
    assert.match(
      source,
      new RegExp(`invoke\\(\"${command}\",\\s*\\{ expectedBoardDeviceId \\}\\)`),
    );
  }
  assert.match(source, /expectedBoardDeviceId/);
});

test("diagnostics modal exposes reset, memory, storage and input health", () => {
  for (const field of ["lastResetReason", "faultResetCount", "minimumFreeHeapBytes", "freePsramBytes", "activeAppearanceSlot", "inputDroppedEvents", "imageState", "widgetWasm", "widgetWasmCanvas", "widgetWasmHost"]) {
    assert.match(source, new RegExp(field));
  }
});

test("destructive-looking recovery actions require a second click and preserve assets", () => {
  assert.match(source, /再次点击确认/);
  assert.match(source, /保留设备中的形象素材/);
});

test("diagnostics modal has bounded responsive geometry", () => {
  assert.match(styles, /\.device-diagnostics-modal\s*\{[\s\S]*width:\s*min\(620px/);
  assert.match(styles, /\.device-diagnostics-modal__metrics\s*\{[\s\S]*grid-template-columns:/);
});

test("conversation metrics require a measured sample and separate playback from processing", () => {
  assert.match(source, /runtime\.conversationVideo/);
  assert.match(source, /video\?\.elapsedMs > 0 && Number\.isFinite\(video\.fpsX10\)/);
  assert.match(source, /hasVideoSample &&/);
  assert.match(source, /video\.fpsX10 \/ 10/);
  for (const field of ["stallsOver100Ms", "peakGapMs", "streamUnderruns", "dspOver20msFrames", "throttledMs"]) {
    assert.ok(source.includes(`video.${field}`));
  }
});
