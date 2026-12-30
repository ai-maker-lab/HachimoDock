"""Exercise the actual Wi-Fi and LAN settings pages with fake radio and pairing state."""
from pathlib import Path
import subprocess


def test_local_wifi_settings_keyboard_and_navigation(tmp_path):
    firmware = Path(__file__).resolve().parents[1]
    tests = firmware / "tests"
    executable = tmp_path / "system-settings-test"
    (tmp_path / "mbedtls").mkdir()
    (tmp_path / "mbedtls/platform_util.h").write_text("#include <stddef.h>\nvoid mbedtls_platform_zeroize(void *, size_t);\n")
    subprocess.run(
        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-DPET_P4_SYSTEM_WIFI=1", "-DCONFIG_BT_NIMBLE_ENABLED=1", "-DPET_P4_SCOPED_WRITE=1",
         "-I", str(tmp_path), "-I", str(firmware / "main"), "-I", str(tests / "audio_volume_stubs"),
         "-I", str(tests / "vendor/cjson"),
         str(firmware / "main/pet_p4_system_settings.c"),
         str(tests / "p4_system_settings_test.c"), "-o", str(executable)],
        check=True,
    )
    subprocess.run([str(executable)], check=True)


def test_local_settings_worker_ownership(tmp_path):
    main = (Path(__file__).resolve().parents[1] / "main/pet_p4_main.c").read_text()
    worker = main[main.index("static bool settings_av_in_flight;"):main.index("bool pet_community_schedule(")]
    wireless_start = main.index("static void run_wireless_control(")
    wireless = main[wireless_start:main.index("\n}\n", wireless_start) + 3]
    idle = main[main.index("static bool sleep_hardware_idle("):main.index('#include "pet_p4_restart.inc"')]
    harness = tmp_path / "av.c"
    harness.write_text(r"""
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#define PET_P4_SYSTEM_WIFI 1
#define configASSERT assert
#include "pet_p4_sleep_schedule_wire.h"
typedef int esp_err_t;
enum {ESP_OK,portMAX_DELAY,PET_VOICE_FINALIZING,PET_VOICE_SUBMITTING};
static int g_state_mutex,locked,sets,gets,saves,finishes,shown,level=50,light=30,draftvol,draftlight;
static bool active=true,stale,storage,reported,panel_ok=true,codec=true;
static bool frozen,g_protocol_storage_command_entered,lane,accepted;
static int replies;
static struct {
  bool approval_active,asset_transfer_active,asset_slot_read_only,session_voice_active;
  struct {int phase;} voice_feedback;
} g_state;
static void xSemaphoreTake(int m,int delay) {(void)m;(void)delay;assert(!locked++);}
static void xSemaphoreGive(int m) {(void)m;assert(locked--==1);}
static bool pet_restart_frozen(void) {assert(locked);return frozen;}
static bool pet_p4_miniapp_storage_lane_enter(void) {assert(locked && !lane);lane=true;return true;}
static bool pet_p4_miniapp_storage_lane_leave(void) {assert(locked && lane);lane=false;return true;}
static void pet_community_run(void *job,bool ok) {assert(locked && job==&g_state);++replies;accepted=ok;}
static void pet_p4_lan_control_run(void *s,uint32_t token,pet_setting_gate_t gate,bool audio_idle) {
  assert(s==&g_state && locked && token==7 && audio_idle);
  assert(gate==(frozen?PET_SETTING_CHECKPOINT:PET_SETTING_READY));
  ++replies;accepted=gate==PET_SETTING_READY;
}
static bool pet_p4_ota_active(void) {return false;}
static bool pet_p4_appearance_active(void) {return false;}
static bool pet_p4_raw_asset_chunk_active(void) {return false;}
static bool pet_p4_media_install_pending(void) {return false;}
static bool pet_p4_audio_active(void) {return false;}
static bool pet_p4_state_approval_pending(void *s,uint64_t ms) {assert(s==&g_state && ms);return g_state.approval_active;}
static bool pet_fs_activity_idle_epoch(uint64_t *epoch) {*epoch=0;return true;}
static bool sleep_hardware_idle(uint64_t);
/* Interleave a main-loop admission check while the worker is off-lock. */
static bool may_sleep(void) {
  xSemaphoreTake(g_state_mutex,portMAX_DELAY);
  bool idle=sleep_hardware_idle(1);
  xSemaphoreGive(g_state_mutex);
  return idle;
}
static bool pet_settings_active(void *s) {return s==&g_state && active;}
static bool pet_settings_av_claim(uint32_t t,int *v,int *b) {assert(locked && t==1);*v=draftvol;*b=draftlight;return !stale;}
static bool brightness_committed;
static void settings_volume_receipt(void) {assert(locked);}
static void pet_settings_av_finish(uint32_t t,int v,int b,bool ok,bool saved) {brightness_committed=saved;assert(locked && t==1 && b==light);shown=v;reported=ok;++finishes;}
static bool pet_p4_ota_transfer_active(void) {return false;}
static bool pet_p4_diagnostics_reboot_pending(void) {return false;}
static bool pet_p4_miniapp_storage_busy(void) {return storage;}
static bool pet_p4_conversation_active(void *s) {(void)s;return false;}
static bool pet_p4_audio_master_idle(void) {return true;}
static bool pet_p4_audio_playback_ready(void) {return codec;}
typedef struct {int volume;bool confirmed;} pet_audio_volume_status_t;
static esp_err_t pet_audio_volume_get(pet_audio_volume_status_t *r) {assert(!locked && !may_sleep());++gets;r->volume=level;r->confirmed=true;return ESP_OK;}
static esp_err_t pet_audio_volume_set(unsigned v,uint64_t t,pet_audio_volume_status_t *r) {
  assert(!locked && t==1 && !may_sleep());++sets;level=v;r->volume=level;r->confirmed=true;return ESP_OK;
}
static int64_t esp_timer_get_time(void) {return 1000;}
static int pet_p4_lcd_brightness(void) {return light;}
static bool pet_p4_lcd_save_brightness(int v) {assert(!locked && !may_sleep());++saves;if(panel_ok) light=v;return panel_ok;}
""" + worker + wireless + idle + r"""
int main(void) {
  draftvol=draftlight=-1;settings_av_worker(1);assert(gets==1 && !sets && !saves && shown==50 && reported);
  draftvol=90; draftlight=40;settings_av_worker(1);assert(sets==1 && saves==1 && shown==90 && light==40 && reported && brightness_committed);
  assert(may_sleep());
  stale=true;settings_av_worker(1);assert(finishes==2 && sets==1 && saves==1);
  stale=false;storage=true;settings_av_worker(1);assert(finishes==3 && !reported && sets==1 && saves==1);
  storage=false;g_state.approval_active=true;settings_av_worker(1);assert(finishes==4 && !reported && sets==1);
  g_state.approval_active=false;codec=false;panel_ok=false;draftlight=60;settings_av_worker(1);
  assert(shown==-1 && !reported && light==40 && saves==2 && sets==1 && !brightness_committed);
  assert(may_sleep());
  /* A queued request can reach the protocol worker after restart_step froze
   * the device. Complete the ticket without changing the panel or schedule. */
  codec=panel_ok=frozen=true;
  settings_av_worker(1);
  assert(finishes==6 && !reported && saves==2 && sets==1 && light==40 && may_sleep());
  run_wireless_control(7,0);
  assert(replies==1 && !accepted && !lane && !g_protocol_storage_command_entered && !locked);
  run_wireless_control(0,&g_state);
  assert(replies==2 && !accepted && !lane && !locked);
  frozen=false;
  run_wireless_control(7,0);
  assert(replies==3 && accepted && !lane && !g_protocol_storage_command_entered && !locked);
  run_wireless_control(0,&g_state);
  assert(replies==4 && accepted && !lane && !locked);
  settings_av_worker(1);
  assert(finishes==7 && reported && light==60 && may_sleep());
}
""")
    executable = tmp_path / "av"
    root = Path(__file__).resolve().parents[1]
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                    "-I", str(root / "main"), "-I", str(root / "tests/vendor/cjson"),
                    str(harness), "-o", str(executable)], check=True)
    subprocess.run([str(executable)], check=True)
