export const BUBBLE_OPACITY_STORAGE_KEY = "hachimidock.bubbleOpacity";
export const BUBBLE_OPACITY_CAPABILITY = "p4-bubble-opacity-v1";
export const DEFAULT_BUBBLE_OPACITY = 70;
export const MIN_BUBBLE_OPACITY = 40;
export const MAX_BUBBLE_OPACITY = 100;

export const BUBBLE_OPACITY_PRESETS = [
  { value: 100, label: "100% 实心" },
  { value: 85, label: "85%" },
  { value: 70, label: "70%（默认）" },
  { value: 55, label: "55%" },
  { value: 40, label: "40%" },
];

export function normalizeBubbleOpacity(value) {
  const num = Number(value);
  if (!Number.isFinite(num)) return DEFAULT_BUBBLE_OPACITY;
  const rounded = Math.round(num);
  if (rounded < MIN_BUBBLE_OPACITY || rounded > MAX_BUBBLE_OPACITY) {
    return DEFAULT_BUBBLE_OPACITY;
  }
  return rounded;
}

export function nearestBubbleOpacityPreset(value) {
  const normalized = normalizeBubbleOpacity(value);
  let best = BUBBLE_OPACITY_PRESETS[0].value;
  let bestDist = Math.abs(normalized - best);
  for (const preset of BUBBLE_OPACITY_PRESETS) {
    const dist = Math.abs(normalized - preset.value);
    if (dist < bestDist) {
      best = preset.value;
      bestDist = dist;
    }
  }
  return best;
}

export function loadBubbleOpacity(storage = globalThis.localStorage) {
  try {
    const raw = storage?.getItem?.(BUBBLE_OPACITY_STORAGE_KEY);
    if (raw == null || raw === "") return DEFAULT_BUBBLE_OPACITY;
    return nearestBubbleOpacityPreset(raw);
  } catch {
    return DEFAULT_BUBBLE_OPACITY;
  }
}

export function saveBubbleOpacity(value, storage = globalThis.localStorage) {
  const normalized = nearestBubbleOpacityPreset(value);
  try {
    storage?.setItem?.(BUBBLE_OPACITY_STORAGE_KEY, String(normalized));
  } catch {
    // ignore storage quota errors
  }
  return normalized;
}

export function deviceSupportsBubbleOpacity(usb, wifi, wifiControlReady = false) {
  if (usb?.connected && usb.transport !== "ble" && usb.capabilities?.bubbleOpacity === BUBBLE_OPACITY_CAPABILITY) {
    return true;
  }
  if (!usb?.connected && wifiControlReady
      && wifi?.componentTarget?.capabilities?.bubbleOpacity === BUBBLE_OPACITY_CAPABILITY) {
    return true;
  }
  return false;
}

export function deviceReportedBubbleOpacity(usb, wifi, wifiControlReady = false) {
  const raw = usb?.connected
    ? usb.capabilities?.bubbleOpacityValue
    : (wifiControlReady ? wifi?.componentTarget?.capabilities?.bubbleOpacityValue : undefined);
  const num = Number(raw);
  if (!Number.isFinite(num)) return null;
  const rounded = Math.round(num);
  if (rounded < MIN_BUBBLE_OPACITY || rounded > MAX_BUBBLE_OPACITY) return null;
  return nearestBubbleOpacityPreset(rounded);
}
