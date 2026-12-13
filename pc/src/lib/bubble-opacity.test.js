import assert from "node:assert/strict";
import test from "node:test";
import {
  BUBBLE_OPACITY_CAPABILITY,
  BUBBLE_OPACITY_PRESETS,
  BUBBLE_OPACITY_STORAGE_KEY,
  DEFAULT_BUBBLE_OPACITY,
  deviceReportedBubbleOpacity,
  deviceSupportsBubbleOpacity,
  loadBubbleOpacity,
  nearestBubbleOpacityPreset,
  normalizeBubbleOpacity,
  saveBubbleOpacity,
} from "./bubble-opacity.js";

function memoryStorage(initial = {}) {
  const map = new Map(Object.entries(initial));
  return {
    getItem: (key) => (map.has(key) ? map.get(key) : null),
    setItem: (key, value) => map.set(key, String(value)),
  };
}

test("normalizeBubbleOpacity defaults to 70 and rejects out-of-range inputs", () => {
  assert.equal(normalizeBubbleOpacity(undefined), DEFAULT_BUBBLE_OPACITY);
  assert.equal(DEFAULT_BUBBLE_OPACITY, 70);
  assert.equal(normalizeBubbleOpacity("abc"), 70);
  assert.equal(normalizeBubbleOpacity(39), 70);
  assert.equal(normalizeBubbleOpacity(101), 70);
  assert.equal(normalizeBubbleOpacity(40), 40);
  assert.equal(normalizeBubbleOpacity(55), 55);
  assert.equal(normalizeBubbleOpacity("100"), 100);
  assert.equal(BUBBLE_OPACITY_PRESETS.map((p) => p.value).join(","), "100,85,70,55,40");
});

test("nearestBubbleOpacityPreset snaps arbitrary valid values to the 5 menu presets", () => {
  assert.equal(nearestBubbleOpacityPreset(100), 100);
  assert.equal(nearestBubbleOpacityPreset(88), 85);
  assert.equal(nearestBubbleOpacityPreset(72), 70);
  assert.equal(nearestBubbleOpacityPreset(52), 55);
  assert.equal(nearestBubbleOpacityPreset(45), 40);
  assert.equal(nearestBubbleOpacityPreset(40), 40);
});

test("loadBubbleOpacity and saveBubbleOpacity round-trip safely", () => {
  const storage = memoryStorage();
  assert.equal(loadBubbleOpacity(storage), 70);
  assert.equal(saveBubbleOpacity(55, storage), 55);
  assert.equal(storage.getItem(BUBBLE_OPACITY_STORAGE_KEY), "55");
  assert.equal(loadBubbleOpacity(storage), 55);
});

test("capability detection stays hidden for legacy firmware and detects USB and paired Wi-Fi", () => {
  assert.equal(deviceSupportsBubbleOpacity({ connected: true, capabilities: {} }, null, false), false);
  assert.equal(
    deviceSupportsBubbleOpacity({ connected: true, capabilities: { bubbleOpacity: BUBBLE_OPACITY_CAPABILITY, bubbleOpacityValue: 70 } }, null, false),
    true,
  );
  assert.equal(
    deviceReportedBubbleOpacity({ connected: true, capabilities: { bubbleOpacity: BUBBLE_OPACITY_CAPABILITY, bubbleOpacityValue: 70 } }, null, false),
    70,
  );
  const wifi = { componentTarget: { capabilities: { bubbleOpacity: BUBBLE_OPACITY_CAPABILITY, bubbleOpacityValue: 55 } } };
  assert.equal(deviceSupportsBubbleOpacity({ connected: false }, wifi, false), false);
  assert.equal(deviceSupportsBubbleOpacity({ connected: false }, wifi, true), true);
  assert.equal(deviceReportedBubbleOpacity({ connected: false }, wifi, true), 55);
});

test("BLE hello capabilities cannot grant an unsupported transmission", () => {
  const usb = { connected: true, capabilities: { bubbleOpacity: BUBBLE_OPACITY_CAPABILITY } };
  assert.equal(deviceSupportsBubbleOpacity(usb), true);
  assert.equal(deviceSupportsBubbleOpacity({ ...usb, transport: "ble" }), false);
});
