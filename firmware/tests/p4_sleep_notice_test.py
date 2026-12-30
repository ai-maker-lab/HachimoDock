"""Exercise the terminal sleep frame through the actual UART pacing and nonce negotiation."""
import json
import subprocess
from pathlib import Path

from p4_control_integrity_test import actual_serial_tx_source

ROOT = Path(__file__).resolve().parents[1]


def test_terminal_uart_sleep_frame(tmp_path):
    source = actual_serial_tx_source().split('int main(void){', 1)[0]
    marker = 'static int g_transport_mutex=1;'
    source = source.replace(marker, r'''
#include "pet_p4_control_session.h"
#include "pet_p4_sleep_schedule.h"
#include <stdatomic.h>
static const pet_p4_transport_route_t g_uart_route=PET_P4_TRANSPORT_UART;
static const pet_p4_transport_route_t g_usb_serial_jtag_route=PET_P4_TRANSPORT_USB_SERIAL_JTAG;
static atomic_bool g_sleep_uart_terminal;
static struct {const char *board_device_id;} g_state={"p4-0123456789ab"};
static const char *boot = "0123456789abcdef";
static const char *pet_p4_boot_identity(void) { return boot; }
static bool busy, fail_drain;
static size_t free_space=4096;
''' + marker)
    source = source.replace('assert(mutex==1&&timeout==portMAX_DELAY&&!locks);',
                            'assert(mutex==1&&(timeout==21||timeout==portMAX_DELAY)&&!locks);'
                            'if (busy) {assert(timeout==21);return 0;}')
    source = source.replace('assert(port==0&&timeout==100&&locks==1);',
                            'assert(port==0&&(timeout==21||timeout==100)&&locks==1);'
                            'if(fail_drain){assert(timeout==21);return -1;}')
    source += r'''
static int uart_get_tx_buffer_free_size(int port,size_t *space) {
  assert(!port && locks && g_sleep_uart_terminal);
  *space = free_space;
  return ESP_OK;
}
#include "pet_p4_sleep_notice.inc"
static void next_boot(void) {
  if (locks) {assert(g_sleep_uart_terminal);xSemaphoreGive(g_transport_mutex);}
  assert(!native_calls && !used[1]);
  atomic_store(&g_sleep_uart_terminal,false);
  reset();
}
int main(void) {
  (void)transport_send_audio_line;
  (void)transport_send_line;
  const char *p="0123456789abcdef0123456789abcdef";
  const char *q="1123456789abcdef0123456789abcdef";
  pet_sleep_schedule_t s={.enabled=true,.weekdays=true,.wake_minute=1398,.sleep_minute=1439};
  const uint64_t wake=1798537080000ULL;
  assert(pet_control_sessions_init(&g_uart_route,&g_usb_serial_jtag_route));
  assert(pet_control_session_negotiate(&g_usb_serial_jtag_route,true,PET_CONTROL_INTEGRITY_ENGINE,p));
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && !locks);
  assert(pet_control_session_negotiate(&g_uart_route,true,PET_CONTROL_INTEGRITY_ENGINE,q));
  assert(pet_control_session_negotiate(&g_uart_route,false,NULL,NULL));
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && !locks);
  assert(pet_control_session_negotiate(&g_uart_route,true,PET_CONTROL_INTEGRITY_ENGINE,q));
  s.enabled=false;
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && !locks);
  s.enabled=true;
  g_state.board_device_id="p4-unknown";
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && !locks);
  g_state.board_device_id="p4-0123456789ab";
  boot="";
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && !locks);
  boot="0123456789abcdef";
  busy=true;
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && !locks);
  busy=false;
  fail_drain=true;
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && locks);
  next_boot();
  fail_drain=false;
  free_space=10;
  pet_sleep_schedule_notify(s,wake);
  assert(!used[0] && locks);
  next_boot();
  free_space=4096;
  fail_prefix=true;
  pet_sleep_schedule_notify(s,wake);
  assert(used[0]==7 && locks && !strchr(wire[0],'\n'));
  next_boot();
  pet_sleep_schedule_notify(s,wake);
  assert(locks && g_sleep_uart_terminal && !pending_uart && drains[0]==3);
  assert(used[0]>256 && used[0]<320 && wire[0][used[0]-1]=='\n');
  assert(fwrite(wire[0],1,used[0],stdout)==used[0]);
  next_boot();
  return 0;
}
'''
    unit = tmp_path / 'notice.c'
    unit.write_text(source)
    exe = tmp_path / 'notice'
    vendor = ROOT / 'tests/vendor/cjson'
    common = ['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-fsanitize=address,undefined',
              '-I', str(ROOT / 'main'), '-I', str(vendor)]
    obj = tmp_path / 'cjson.o'
    subprocess.run(common + ['-Wno-deprecated-declarations', '-c', str(vendor/'cJSON.c'),
                             '-o', str(obj)], check=True)
    subprocess.run(common + ['-DPET_P4_SERIAL_CONTROL_INTEGRITY=1',
                             '-DPET_P4_SERIAL_CONTROL_NEGOTIATED=1', '-DPET_P4_HELLO_ASYNC=1',
                             '-DPET_P4_UART_PACED_REFERENCE=1', '-DPET_P4_UART_PACED_BYTES=256',
                             str(unit), str(ROOT/'main/pet_p4_control_session.c'),
                             str(ROOT/'main/pet_p4_transport_audit.c'), str(obj), '-lm', '-o', str(exe)],
                   check=True)
    wire = subprocess.check_output([str(exe)], timeout=5)
    assert wire.count(b'\n') == 1 and wire.endswith(b'\n')
    data = wire[21:-1]
    checksum = 2166136261
    for byte in data:
        checksum = ((checksum ^ byte) * 16777619) & 0xffffffff
    assert wire[:21] == f'!P4C1:{len(data):05}:{checksum:08x}:'.encode()
    assert json.loads(data) == {
        "topic": "system/sleeping",
        "payload": {"boardDeviceId": "p4-0123456789ab", "bootId": "0123456789abcdef",
                    "serialControlNonce": "1123456789abcdef0123456789abcdef",
                    "enabled": True, "repeat": "weekdays", "wakeMinute": 1398,
                    "sleepMinute": 1439, "wakeUtcMs": 1798537080000}
    }


def test_sleep_wake_capability_only_for_negotiated_uart():
    source = (ROOT / 'main/pet_p4_protocol.c').read_text()
    dispatch = source.split('void pet_p4_send_hello_for_board(', 1)[1].split('void pet_p4_send_hello(', 1)[0]
    block = dispatch.split('if (pet_p4_ota_uart_route(send_line, ctx) && pet_control_session_framed(ctx)) {', 1)[1]
    block = block.split('\n  }', 1)[0]
    assert '"sleepWake", "p4-sleep-wake-v1"' in block
    assert '"sleepScheduleApplyNow", "p4-sleep-apply-now-v1"' in block
    assert '"serialControlNonce"' in block and '"sleepSchedule"' in block
    assert source.count('"sleepWake"') == 1
    assert '"sleepWake"' not in (ROOT / 'main/pet_p4_lan.c').read_text()
