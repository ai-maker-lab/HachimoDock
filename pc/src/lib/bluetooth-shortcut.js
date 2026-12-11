// Standard keyboard-page HID usages shared with the WiFi6 shortcut firmware.
const keyGroups = [
  [0x04, [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ"]],
  [0x1e, [..."1234567890"]],
  [0x28, ["Enter", "Esc", "Backspace", "Tab", "Space", "-", "=", "[", "]", "\\", "非美式 #", ";", "'", "`", ",", ".", "/"]],
  [0x3a, Array.from({ length: 12 }, (_, index) => `F${index + 1}`)],
  [0x46, ["Print Screen", "Scroll Lock", "Pause", "Insert", "Home", "Page Up", "Delete", "End", "Page Down", "→", "←", "↓", "↑"]],
  [0x65, ["Menu"]],
];
export const BLUETOOTH_SHORTCUT_KEYS = keyGroups.flatMap(([base, labels]) =>
  labels.map((label, index) => ({ usage: base + index, label })));

export const BLUETOOTH_SHORTCUT_MODIFIERS = [
  { mask: 1, label: "Ctrl" },
  { mask: 2, label: "Shift" },
  { mask: 4, label: "Alt / Option" },
  { mask: 8, label: "Win / Command" },
];

// These modifiers are the eight bits defined by HID keyboard reports.
// Existing saved Ctrl/Shift/Alt/Command chords already use the left-hand bits.
export const BLUETOOTH_KEYBOARD_MODIFIERS = [
  { mask: 1, label: "左 Ctrl" },
  { mask: 16, label: "右 Ctrl" },
  { mask: 2, label: "Shift" },
  { mask: 32, label: "右 Shift" },
  { mask: 4, label: "左 Alt / Option" },
  { mask: 64, label: "右 Alt / Option" },
  { mask: 8, label: "Win / Command" },
  { mask: 128, label: "右 Win / Command" },
];
const extraKeys = [
  [0x39, "Caps Lock"],
  [0x53, "Num Lock"],
  ...["Divide", "Multiply", "Subtract", "Add", "Enter", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Decimal"]
    .map((name, index) => [0x54 + index, `数字键盘 ${name}`]),
  [0x64, "非美式 \\"],
];
export const BLUETOOTH_KEYBOARD_KEYS = [
  ...BLUETOOTH_SHORTCUT_KEYS,
  ...extraKeys.map(([usage, label]) => ({ usage, label })),
].sort((a, b) => a.usage - b.usage);

export function isKeyboardChordSupported(chord, extended) {
  if (!Number.isInteger(chord) || chord < 0 || chord > 0xffff) return false;
  if (chord === 0) return true; // Clear the mapping.
  const mask = chord >> 8;
  const usage = chord & 0xff;
  if (!extended) return Boolean(encodeBluetoothShortcut(mask, usage));
  return usage === 0 || BLUETOOTH_KEYBOARD_KEYS.some(key => key.usage === usage);
}

// keyboard/config-state returns the full device map after reading or writing NVS.
export function verifiedKeyboardState(state, board, change = {}) {
  if (!board || state?.ok !== true || state.boardDeviceId !== board ||
      [state.enabled, state.connected, state.paired, state.pairing].some(value => typeof value !== "boolean") ||
      !Number.isInteger(state.radioState) || !Array.isArray(state.keys) || state.keys.length !== 20 ||
      !state.keys.every(key => Number.isInteger(key) && key >= 0 && key <= 0xffff)) {
    throw new Error("设备未返回完整的蓝牙键盘配置，请重新读取。");
  }
  if (("slot" in change && state.keys[change.slot] !== change.chord) ||
      ("enabled" in change && state.enabled !== change.enabled)) {
    throw new Error("设备回读与本次修改不同，请核对后再保存。");
  }
  return state;
}

const keyboardSnapshotKey = "hachimidock.bluetooth-keyboard.last-config";

export function readKeyboardSnapshot(board) {
  try {
    const snapshot = JSON.parse(globalThis.localStorage.getItem(keyboardSnapshotKey));
    return board && snapshot?.board === board && Array.isArray(snapshot.keys)
      ? snapshot
      : null;
  } catch {
    return null;
  }
}

export function storeKeyboardSnapshot(board, keys) {
  if (!board || !Array.isArray(keys)) return;
  try {
    const value = JSON.stringify({ board, keys });
    if (globalThis.localStorage.getItem(keyboardSnapshotKey) !== value) {
      globalThis.localStorage.setItem(keyboardSnapshotKey, value);
    }
  } catch {
    // The live configuration is usable when local storage is unavailable.
  }
}

export const DEFAULT_CUSTOM_VOICE_SHORTCUT = "hid-05-07";

export function isDangerousVoiceShortcutChord(mask, usage) {
  return (mask === 0x05 && usage === 0x4c) /* Ctrl+Alt+Del */
    || (mask === 0x0c && usage === 0x29)   /* Cmd+Option+Esc */
    || (mask === 0x04 && usage === 0x3d)   /* Alt+F4 */
    || (mask === 0x08 && usage === 0x14);  /* Cmd+Q */
}

export function encodeBluetoothShortcut(mask, usage) {
  if (!Number.isInteger(mask) || mask < 1 || mask > 15 ||
      !BLUETOOTH_SHORTCUT_KEYS.some(key => key.usage === usage)) return "";
  return `hid-0${mask.toString(16)}-${usage.toString(16).padStart(2, "0")}`;
}

export function decodeBluetoothShortcut(value) {
  const match = /^hid-0([1-9a-f])-([0-9a-f]{2})$/.exec(value ?? "");
  if (!match) return null;
  const mask = parseInt(match[1], 16);
  const usage = parseInt(match[2], 16);
  return encodeBluetoothShortcut(mask, usage) ? { mask, usage } : null;
}

export function formatBluetoothShortcut(value) {
  const decoded = decodeBluetoothShortcut(value);
  if (!decoded) return "";
  const mods = BLUETOOTH_SHORTCUT_MODIFIERS
    .filter(modifier => Boolean(decoded.mask & modifier.mask))
    .map(modifier => modifier.label);
  const key = BLUETOOTH_SHORTCUT_KEYS.find(item => item.usage === decoded.usage)?.label || "";
  return key ? [...mods, key].join(" + ") : "";
}

export function bluetoothShortcutBindings(bindings, rows, row = null, value = "") {
  const oldEvents = new Set(bindings
    .filter(binding => binding.action === "voice_key_forward")
    .map(binding => binding.event));
  // Omitted bindings return to the board's defaults in input/config.
  for (const option of rows) {
    if (oldEvents.has(option.event) && option.holdEvent) oldEvents.add(option.holdEvent);
  }
  const next = bindings.filter(binding => !oldEvents.has(binding.event) &&
    binding.event !== row?.event && binding.event !== row?.holdEvent);
  if (row) {
    next.push({ event: row.event, action: "voice_key_forward", value });
    if (row.holdEvent) next.push({ event: row.holdEvent, action: "disabled" });
  }
  return next;
}
