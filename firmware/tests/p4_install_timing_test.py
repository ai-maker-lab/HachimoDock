"""Check owner isolation, failed and successful scopes and nested SPIFFS time."""
from pathlib import Path
import subprocess

MAIN = Path(__file__).resolve().parents[1] / 'main'


def test_install_timing_lifetime_and_nested_gc(tmp_path):
    (tmp_path / 'cJSON.h').write_text(r'''
#pragma once
typedef struct { double value; } cJSON;
static cJSON *cJSON_AddObjectToObject(cJSON *o, const char *key) { (void)key; return o; }
static void cJSON_AddNumberToObject(cJSON *o, const char *key, double v) {
  if (!strcmp(key, "totalUs")) o->value = v;
}
#define cJSON_AddBoolToObject cJSON_AddNumberToObject
''')
    source = tmp_path / 'timing.c'
    source.write_text(r'''
#include <assert.h>
#include <stdatomic.h>
#include <stdint.h>
#include <errno.h>
#include <string.h>
#define PET_P4_INSTALL_TIMING 1
typedef struct {uint32_t stats_p_allocated, stats_p_deleted, free_blocks;} spiffs;
typedef int s32_t, portMUX_TYPE;
typedef uint32_t u32_t;
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(p) assert((*(p))++ == 0)
#define portEXIT_CRITICAL(p) assert((*(p))-- == 1)
static uintptr_t task = 1;
static int64_t now;
static uintptr_t xTaskGetCurrentTaskHandle(void) { return task; }
static int64_t esp_timer_get_time(void) { return now; }
#include "pet_p4_install_timing.inc"
s32_t __real_spiffs_gc_check(spiffs *fs, u32_t len) {
  if (fs) { fs->stats_p_deleted -= 7; ++fs->free_blocks; }
  if (install_owned()) ++installing.reads;
  now += len;
  errno = ENOSPC;
  return -1;
}
static void abandon(void) {
  pet_install_scope_t scope __attribute__((cleanup(pet_install_end))) = pet_install_begin();
  now += 5;
}
int main(void) {
  cJSON j = {0};
  assert(!installed.seq);
  abandon();
  assert(installed.seq == 1 && !installed.ok && installed.us[INSTALL_PREPARE] == 5);
  pet_install_scope_t a = pet_install_begin();
  assert(a.active);
  now += 3;
  pet_install_mark(INSTALL_WASM);
  task = 2;
  pet_install_scope_t b = pet_install_begin();
  assert(!b.active);
  pet_install_mark(INSTALL_READBACK);
  __wrap_spiffs_gc_check(0, 4);
  pet_install_end(&b);
  pet_install_diagnostics(&j);
  assert(j.value == 5);
  task = 1;
  errno = 0;
  spiffs state = {11112, 4760, 2};
  assert(__wrap_spiffs_gc_check(&state, 9) == -1 && errno == ENOSPC);
  now += 2;
  pet_install_mark(INSTALL_CATALOG);
  now += 7;
  a.ok = true;
  pet_install_end(&a);
  assert(installed.seq == 2 && installed.ok && !install_owned());
  assert(installed.gc_calls == 1 && installed.gc_us == 9 && installed.gc_reads == 1);
  assert(installed.live_pages == 11112 && installed.deleted_pages == 4760 && installed.free_blocks == 2);
  assert(installed.last_deleted == 4753 && installed.last_free == 3 && installed.max_gc_us == 9);
  assert(installed.us[INSTALL_PREPARE] == 3 && installed.us[INSTALL_WASM] == 15);
  assert(installed.us[INSTALL_READBACK] == 0 && installed.us[INSTALL_CATALOG] == 7);
  pet_install_diagnostics(&j);
  assert(j.value == 25);
}
''')
    binary = tmp_path / 'timing'
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-I', str(tmp_path),
                    '-I', str(MAIN), str(source), '-o', str(binary)], check=True)
    subprocess.run([binary], check=True)
