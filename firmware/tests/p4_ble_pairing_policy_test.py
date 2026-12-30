"""Just Works BLE pairing stays a short, user-opened window with a consistent SM level."""
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
MAIN = ROOT / 'main'


def _compile_and_run(tmp_path, name, code):
    src = tmp_path / f'{name}.c'
    src.write_text(code)
    exe = tmp_path / name
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-fsanitize=address,undefined',
                    '-I', str(MAIN), '-I', str(ROOT / 'tests/vendor/cjson'),
                    str(src), '-o', str(exe)], check=True)
    subprocess.run([str(exe)], check=True, timeout=10)


def test_profile_security_level_matches_just_works_design():
    profile = (ROOT / 'config/wifi6-ble.defaults').read_text()
    levels = re.findall(r'(?m)^CONFIG_BT_NIMBLE_SM(?:_SC)?_LVL=(\d+)$', profile)
    # SM_SC_LVL is the compatibility name that the pinned SDKs rename to SM_LVL.
    assert sorted(re.findall(r'(?m)^(CONFIG_BT_NIMBLE_SM(?:_SC)?_LVL)=', profile)) == [
        'CONFIG_BT_NIMBLE_SM_LVL', 'CONFIG_BT_NIMBLE_SM_SC_LVL']
    assert levels == ['2', '2']  # Level 3 would demand MITM, which NO_IO cannot provide.
    probe = (MAIN / 'ble_budget_probe.c').read_text()
    assert 'ble_hs_cfg.sm_mitm=0;' in probe
    assert 'ble_hs_cfg.sm_io_cap=BLE_SM_IO_CAP_NO_IO;' in probe


def test_pair_window_is_sixty_seconds_and_expires(tmp_path):
    probe = (MAIN / 'ble_budget_probe.c').read_text()
    assert re.search(r'(?m)^#define PAIR_WINDOW_MS 60000$', probe)
    # The window starts closed at boot (zero-initialised static).
    assert re.search(r'static _Atomic uint32_t pair_deadline,', probe)
    begin = probe.index('static bool pairing_open(void)')
    end = probe.index('void pet_ble_shortcut_forget(void)')
    _compile_and_run(tmp_path, 'window', r'''
#include <assert.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#define PAIR_WINDOW_MS 60000
static uint32_t clock_ms = 1000;
static uint32_t now_ms(void) { return clock_ms; }
static _Atomic uint32_t pair_deadline, displayed_code;
static atomic_uint pair_attempt;
''' + probe[begin:end] + r'''
int main(void) {
  assert(!pairing_open());
  pet_ble_shortcut_open_pair();
  clock_ms += 59999; assert(pairing_open());
  clock_ms += 1; assert(!pairing_open());
  pet_ble_shortcut_open_pair(); assert(pairing_open());
  pet_ble_shortcut_close_pair(); assert(!pairing_open());
  return 0;
}
''')


def test_pair_window_opens_only_from_explicit_user_actions():
    callers = {}
    for pattern in ('*.c', '*.inc'):
        for path in MAIN.glob(pattern):
            text = path.read_text()
            count = len(re.findall(r'\bpet_ble_shortcut_open_pair\s*\(', text))
            if count:
                callers[path.name] = count
    # Definition plus input/config enable and desktop data-on in the probe;
    # desktop pairAction "open"; and the on-device Bluetooth settings page.
    assert callers == {'ble_budget_probe.c': 3, 'pet_p4_protocol.c': 1, 'pet_p4_system_settings.c': 1}
    probe = (MAIN / 'ble_budget_probe.c').read_text()
    # pair_deadline is only written in open_pair / close_pair and never on boot.
    assert len(re.findall(r'atomic_store\s*\(\s*&pair_deadline\b', probe)) == 2
    assert 'const bool open=pairing_open() && !atomic_load(&paired);' in probe
    assert 'if (ble_gap_adv_active() && (refresh || adv_open!=open || fast_adv!=fast)) (void)ble_gap_adv_stop();' in probe
    assert 'if (open || bonded_identity_valid) {' in probe
    protocol = (MAIN / 'pet_p4_protocol.c').read_text()
    assert '!strcmp(action, "open") && !pet_ble_shortcut_paired()) pet_ble_shortcut_open_pair();' in protocol
    for token in ('"dataEnabled"', '"bleAppearanceChunks"', '"bleBubbleFont"'):
        assert token in protocol
    settings = (MAIN / 'pet_p4_system_settings.c').read_text()
    assert 'input == PET_SETTINGS_ENTER' in settings[:settings.index('pet_ble_shortcut_open_pair()')][-1200:]


def test_debug_identity_is_rejected_over_ble(tmp_path):
    protocol = (MAIN / 'pet_p4_protocol.c').read_text()
    begin = protocol.index('  if (ble_request && (!strncmp(topic, "firmware/", 9)')
    end = protocol.index('    return false;\n  }\n', begin) + len('    return false;\n  }\n')
    _compile_and_run(tmp_path, 'ble_reject', r'''
#include <assert.h>
#include <stdbool.h>
#include <string.h>
#include "pet_p4_boot_target_wire.h"
#include "pet_p4_sleep_schedule_wire.h"
static const char *code;
static void send_protocol_ack(void *send, void *ctx, const char *topic, void *payload, bool ok,
                              const char *error, const char *message) {
  (void)send; (void)ctx; (void)topic; (void)payload; (void)message; assert(!ok); code = error;
}
void cJSON_Delete(cJSON *root) { (void)root; }
static bool accepted(bool ble_request, const char *topic) {
  void *send_line = 0, *ctx = 0, *payload = 0, *root = 0;
  code = 0;
''' + protocol[begin:end] + r'''
  return true;
}
int main(void) {
  assert(!accepted(true, "debug/identity") && !strcmp(code, "unsupported_over_ble"));
  assert(accepted(false, "debug/identity"));
  assert(accepted(true, "wifi/query") && accepted(true, "miniapp/query"));
  assert(!accepted(true, "firmware/begin"));
  return 0;
}
''')
