import assert from "node:assert/strict";
import test from "node:test";
import { bluetoothShortcutBindings, decodeBluetoothShortcut, encodeBluetoothShortcut } from "./bluetooth-shortcut.js";

test("custom shortcut preserves modifiers and the standard HID key usage", () => {
  assert.equal(encodeBluetoothShortcut(3, 0x1c), "hid-03-1c");
  assert.deepEqual(decodeBluetoothShortcut("hid-0f-52"), { mask: 15, usage: 0x52 });
  for (const invalid of ["hid-00-1c", "hid-10-1c", "hid-01-00", "hid-01-e1", "hid-01-1CX"]) {
    assert.equal(decodeBluetoothShortcut(invalid), null);
  }
});

test("moving or unbinding removes prior shortcuts and restores only their associated default gestures", () => {
  const rows = [
    { event: "button.sw1.long_press", holdEvent: "button.sw1.hold" },
    { event: "button.sw2.short_press" },
    { event: "button.sw3.short_press" },
  ];
  const unrelated = { event: rows[2].event, action: "page_back" };
  const saved = [
    { event: rows[0].event, action: "voice_key_forward", value: "mac-ctrl-alt-d" },
    { event: rows[0].holdEvent, action: "disabled" },
    { event: rows[1].event, action: "component_center" },
    unrelated,
  ];
  const moved = bluetoothShortcutBindings(saved, rows, rows[1], "hid-03-1c");
  assert.deepEqual(moved, [unrelated, { event: rows[1].event, action: "voice_key_forward", value: "hid-03-1c" }]);
  assert.deepEqual(bluetoothShortcutBindings(moved, rows), [unrelated]);
  assert.equal(saved.length, 4);
});


test("manual HID chords support modifier-only keys on extended firmware", async () => {
  const { isKeyboardChordSupported } = await import("./bluetooth-shortcut.js");
  assert.equal(isKeyboardChordSupported(0x5000, true), true);
  assert.equal(isKeyboardChordSupported(0x5000, false), false);
  assert.equal(isKeyboardChordSupported(0x0106, false), true);
  assert.equal(isKeyboardChordSupported(0x0004, true), true);
  assert.equal(isKeyboardChordSupported(0x10002, true), false);
});

test("live keyboard state verifies board, complete HID slots, ownership and exact mutation", async () => {
  const { verifiedKeyboardState } = await import("./bluetooth-shortcut.js");
  const state = {ok:true, boardDeviceId:"peer", enabled:true, connected:false, paired:true,
    pairing:false, radioState:1, keys:Array(20).fill(0)};
  state.keys[7]=0x20f;
  assert.equal(verifiedKeyboardState(state,"peer",{slot:7,chord:0x20f}),state);
  assert.throws(()=>verifiedKeyboardState(state,"peer",{slot:7,chord:0}));
  assert.throws(()=>verifiedKeyboardState(state,"peer",{enabled:false}));
  for (const patch of [{keys:[1]}, {keys:Array(20).fill(-1)}, {connected:undefined}, {ok:false}, {boardDeviceId:"other"}]) {
    assert.throws(()=>verifiedKeyboardState({...state,...patch},"peer"));
  }
});

test("voice shortcut helpers format valid chords and block dangerous OS combos", async () => {
  const { formatBluetoothShortcut, isDangerousVoiceShortcutChord, DEFAULT_CUSTOM_VOICE_SHORTCUT } = await import("./bluetooth-shortcut.js");
  assert.equal(formatBluetoothShortcut(DEFAULT_CUSTOM_VOICE_SHORTCUT), "Ctrl + Alt / Option + D");
  assert.equal(formatBluetoothShortcut("hid-0a-06"), "Shift + Win / Command + C");
  assert.equal(formatBluetoothShortcut("invalid"), "");
  assert.equal(isDangerousVoiceShortcutChord(0x05, 0x4c), true);
  assert.equal(isDangerousVoiceShortcutChord(0x0c, 0x29), true);
  assert.equal(isDangerousVoiceShortcutChord(0x04, 0x3d), true);
  assert.equal(isDangerousVoiceShortcutChord(0x08, 0x14), true);
  assert.equal(isDangerousVoiceShortcutChord(0x0a, 0x06), false);
});
