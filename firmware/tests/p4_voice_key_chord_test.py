"""Host C test for native USB HID voice-key presets and custom hid-XX-YY chords."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_native_usb_voice_key_presets_and_custom_chords(tmp_path):
    native = (ROOT / "main/pet_p4_usb_native.c").read_text()
    start = native.index("enum { VOICE_KEY_NONE = 0 };")
    end = native.index('#include "pet_p4_component_hid_transport.inc"', start)
    prod = native[start:end]

    code = r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stddef.h>
#include <string.h>

#include "pet_p4_bluetooth_keys.h"

#define KEYBOARD_MODIFIER_LEFTCTRL  0x01
#define KEYBOARD_MODIFIER_LEFTSHIFT 0x02
#define KEYBOARD_MODIFIER_LEFTALT   0x04
#define KEYBOARD_MODIFIER_LEFTGUI   0x08
#define HID_KEY_D 0x07
#define HID_KEY_H 0x0b

static uint64_t now_ms = 1000;
static bool hid_ready = true;
static int report_count = 0;
static uint8_t last_modifiers = 0;
static uint8_t last_key0 = 0;

static uint64_t native_now_ms(void) { return now_ms; }
static bool tud_hid_ready(void) { return hid_ready; }
static bool tud_hid_keyboard_report(uint8_t report_id, uint8_t modifiers, uint8_t const keycode[6]) {
  assert(report_id == 0);
  report_count++;
  last_modifiers = modifiers;
  last_key0 = keycode ? keycode[0] : 0;
  return true;
}
''' + prod + r'''
int main(void) {
  // Legacy presets stay valid and map identically.
  assert(pet_p4_native_voice_key_profile_valid("win-ctrl"));
  assert(pet_p4_native_voice_key_profile_valid("win-h"));
  assert(pet_p4_native_voice_key_profile_valid("mac-ctrl-alt-d"));

  // Safe custom HID chords are valid across all modifier masks 0x1..0xf and usages 0x04..0x52, 0x65.
  assert(pet_p4_native_voice_key_profile_valid("hid-0a-06")); // Cmd+Shift+C
  assert(pet_p4_native_voice_key_profile_valid("hid-0f-52")); // Hyper+Up
  assert(pet_p4_native_voice_key_profile_valid("hid-01-65")); // Ctrl+Menu

  // Dangerous OS chords and malformed inputs are rejected.
  assert(!pet_p4_native_voice_key_profile_valid("hid-05-4c")); // Ctrl+Alt+Del
  assert(!pet_p4_native_voice_key_profile_valid("hid-0c-29")); // Cmd+Option+Esc
  assert(!pet_p4_native_voice_key_profile_valid("hid-04-3d")); // Alt+F4
  assert(!pet_p4_native_voice_key_profile_valid("hid-08-14")); // Cmd+Q
  assert(!pet_p4_native_voice_key_profile_valid("hid-00-04"));
  assert(!pet_p4_native_voice_key_profile_valid("hid-10-04"));
  assert(!pet_p4_native_voice_key_profile_valid("hid-01-00"));
  assert(!pet_p4_native_voice_key_profile_valid("hid-01-ff"));
  assert(!pet_p4_native_voice_key_profile_valid(""));
  assert(!pet_p4_native_voice_key_profile_valid(NULL));

  // Offline keyboard does not accept taps.
  atomic_store(&g_keyboard_online, false);
  assert(!pet_p4_native_voice_key_tap("hid-0a-06"));

  // Online keyboard emits exact modifier+key report and releases after 45ms.
  atomic_store(&g_keyboard_online, true);
  assert(pet_p4_native_voice_key_tap("win-ctrl"));
  native_keyboard_poll();
  assert(report_count == 1 && last_modifiers == (KEYBOARD_MODIFIER_LEFTGUI | KEYBOARD_MODIFIER_LEFTCTRL) && last_key0 == 0);
  now_ms += 45;
  native_keyboard_poll();
  assert(report_count == 2 && last_modifiers == 0 && last_key0 == 0);

  assert(pet_p4_native_voice_key_tap("win-h"));
  native_keyboard_poll();
  assert(report_count == 3 && last_modifiers == KEYBOARD_MODIFIER_LEFTGUI && last_key0 == HID_KEY_H);
  now_ms += 45;
  native_keyboard_poll();
  assert(report_count == 4 && last_modifiers == 0 && last_key0 == 0);

  assert(pet_p4_native_voice_key_tap("mac-ctrl-alt-d"));
  native_keyboard_poll();
  assert(report_count == 5 && last_modifiers == (KEYBOARD_MODIFIER_LEFTCTRL | KEYBOARD_MODIFIER_LEFTALT) && last_key0 == HID_KEY_D);
  now_ms += 45;
  native_keyboard_poll();
  assert(report_count == 6 && last_modifiers == 0 && last_key0 == 0);

  assert(pet_p4_native_voice_key_tap("hid-0a-06"));
  native_keyboard_poll();
  assert(report_count == 7 && last_modifiers == 0x0a && last_key0 == 0x06);
  now_ms += 45;
  native_keyboard_poll();
  assert(report_count == 8 && last_modifiers == 0 && last_key0 == 0);

  // Dangerous chord cannot be tapped even when online.
  assert(!pet_p4_native_voice_key_tap("hid-08-14"));
  return 0;
}
'''
    src = tmp_path / "voice_key_chord.c"
    exe = tmp_path / "voice_key_chord"
    src.write_text(code)
    subprocess.run(
        ["cc", "-std=c11", "-fsanitize=address,undefined", "-Wall", "-Werror",
         "-I", str(ROOT / "main"), str(src), "-o", str(exe)],
        check=True,
    )
    subprocess.run([exe], check=True)
