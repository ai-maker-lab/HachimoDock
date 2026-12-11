import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const here = dirname(fileURLToPath(import.meta.url));
const panelSource = readFileSync(join(here, "BubbleOpacityPanel.jsx"), "utf8");
const settingsSource = readFileSync(join(here, "..", "DeviceSettings.jsx"), "utf8");

test("BubbleOpacityPanel renders opacity presets and supports USB + paired Wi-Fi", () => {
  assert.match(panelSource, /export default function BubbleOpacityPanel\s*\(/);
  assert.match(panelSource, /role="radiogroup"/);
  assert.match(panelSource, /role="radio"/);
  assert.match(panelSource, /usb_set_bubble_opacity/);
  assert.match(panelSource, /"setBubbleOpacity"/);
  assert.match(panelSource, /默认 70%/);
});

test("DeviceSettings mounts BubbleOpacityPanel directly below DeviceVolumePanel", () => {
  const volumeIdx = settingsSource.indexOf('id="device-settings-volume"');
  const opacityIdx = settingsSource.indexOf('id="device-settings-bubble-opacity"');
  const locationIdx = settingsSource.indexOf('id="device-settings-location"');
  assert.ok(volumeIdx !== -1, "expected device-settings-volume card");
  assert.ok(opacityIdx !== -1, "expected device-settings-bubble-opacity card");
  assert.ok(locationIdx !== -1, "expected device-settings-location card");
  assert.ok(volumeIdx < opacityIdx && opacityIdx < locationIdx, "bubble opacity card sits right below volume card");
  assert.match(settingsSource, /<BubbleOpacityPanel\b/);
  assert.match(settingsSource, /\["device-settings-bubble-opacity",\s*"气泡透明度"\]/);
});
