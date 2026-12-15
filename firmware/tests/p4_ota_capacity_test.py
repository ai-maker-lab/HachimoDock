"""Exercise the actual OTA wire and begin handlers without flash hardware."""
from pathlib import Path
import subprocess

from p4_control_integrity_test import _c_function

ROOT = Path(__file__).resolve().parents[1]


def test_both_transports_keep_headroom_and_capacity_probe_cannot_begin(tmp_path):
    ota = (ROOT / 'main/pet_p4_ota.c').read_text()
    lan = (ROOT / 'main/pet_p4_lan_ota.inc').read_text()
    harness = tmp_path / 'capacity.c'
    exe = tmp_path / 'capacity'
    harness.write_text(r'''
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "pet_p4_wireless_ota.h"
typedef int esp_err_t;
typedef struct { uint32_t address, size; } esp_partition_t;
typedef struct { uint16_t revision; } esp_chip_info_t;
static const esp_partition_t running = {0x10000,0x300000};
static esp_partition_t next = {0x310000,0x300000};
static const esp_partition_t *g_update_partition;
static unsigned long long g_restart_at_ms,g_expected_size,g_received_size,g_next_sequence,g_last_activity_ms;
static unsigned g_ota_handle,g_sha256,begins;
static bool g_pending_verify,g_active,g_sha256_initialized;
static char g_transfer_id[64],g_expected_sha256[65];
static struct {bool asset_transfer_active;} *g_state;
#define ESP_OK 0
#define OTA_WITH_SEQUENTIAL_WRITES 1
#define ESP_MAC_BASE 0
#define ESP_LOGI(...) ((void)0)
#define esp_timer_get_time() 1000
#define mbedtls_sha256_init(...) ((void)0)
#define mbedtls_sha256_starts(...) 0
#define pet_p4_diagnostics_reboot_pending() false
#define sha256_text_valid(s) true
#define esp_chip_info(p) ((p)->revision=302)
#define esp_read_mac(...) (-1)
#define pet_p4_revision_range_valid(...) true
#define esp_err_to_name(n) "error"
static const esp_partition_t *esp_ota_get_running_partition(void) {return &running;}
static const esp_partition_t *esp_ota_get_next_update_partition(void *p) {(void)p;return &next;}
#define esp_ota_begin(...) (++begins, ESP_OK)
#define clear_transfer(abort) ((void)0)
#define ota_publish_state_locked() ((void)0)
#define pet_p4_wireless_ota_boot(...) "unexpected"
#define pet_p4_wireless_ota_begin(...) "unexpected"
#define pet_p4_wireless_ota_chunk(...) "unexpected"
#define pet_p4_wireless_ota_commit(...) "unexpected"
''' + _c_function(ota, 'begin_transfer') + '\n' +
        '\n'.join(_c_function(lan, name) for name in ('ota_wire_u32', 'ota_wire_put_u32', 'ota_wire_request')) +
        r'''
int main(void) {
    for (unsigned i=0; i<2; ++i) {
        next.size = i ? 0x300000 : 0x280000;
        next.address = next.size + 0x10000;
        uint8_t frame[256] = {5};
        assert(ota_wire_request(NULL, frame, 1)==5 && frame[0]==1);
        assert(ota_wire_u32(frame + 1)==next.size && !begins);
        assert(begin_transfer("a","00",next.size+1,true,300,399,true));
        assert(begin_transfer("a","00",next.size-131071,true,300,399,true));
        assert(begin_transfer("a","00",next.size-131071,false,0,0,false));
        assert(!begins);
        assert(!begin_transfer("a","00",next.size-131072,true,300,399,true) && begins==1);
        g_active=false; begins=0;
    }
    next.address=running.address;
    uint8_t frame[256] = {5};
    assert(ota_wire_request(NULL, frame, 1)>1 && frame[0]==0 && !begins);
}
''')
    subprocess.run(['cc', '-std=c11', '-I', ROOT / 'main', harness, '-o', exe], check=True)
    subprocess.run([exe], check=True)
