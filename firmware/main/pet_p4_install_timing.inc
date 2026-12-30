/* Only the installing task writes the live sample. Readers copy the last
 * completed sample under a short lock. No allocation on the storage path. */
#include "pet_p4_install_timing.h"
typedef struct {
  uint32_t seq, us[INSTALL_PHASES], gc_us, gc_calls, reads, gc_reads, writes, erases;
  uint32_t live_pages, deleted_pages, free_blocks, last_deleted, last_free, max_gc_us, erase_us;
  bool ok;
} install_sample_t;
static install_sample_t installing, installed;
static portMUX_TYPE install_mux = portMUX_INITIALIZER_UNLOCKED;
static _Atomic uintptr_t install_owner;
static int64_t install_last;
static pet_install_phase_t install_phase;

static inline bool install_owned(void) {
  uintptr_t task = atomic_load_explicit(&install_owner, memory_order_relaxed);
  return task && task == (uintptr_t)xTaskGetCurrentTaskHandle();
}

pet_install_scope_t pet_install_begin(void) {
  uintptr_t idle = 0;
  if (!atomic_compare_exchange_strong(&install_owner, &idle, (uintptr_t)xTaskGetCurrentTaskHandle()))
    return (pet_install_scope_t){0};
  installing = (install_sample_t){0};
  install_phase = INSTALL_PREPARE;
  install_last = esp_timer_get_time();
  return (pet_install_scope_t){.active=true};
}

void pet_install_mark(pet_install_phase_t phase) {
  if (!install_owned()) return;
  int64_t now = esp_timer_get_time();
  installing.us[install_phase] += (uint32_t)(now - install_last);
  install_last = now;
  install_phase = phase;
}

void pet_install_end(pet_install_scope_t *scope) {
  if (!scope->active) return;
  pet_install_mark(INSTALL_PREPARE);
  installing.ok = scope->ok;
  portENTER_CRITICAL(&install_mux);
  installing.seq = installed.seq + 1;
  installed = installing;
  portEXIT_CRITICAL(&install_mux);
  atomic_store(&install_owner, 0);
}

/* SPIFFS checks space inside writes. This time overlaps the stage times. */
s32_t __real_spiffs_gc_check(spiffs *fs, u32_t len);
s32_t __wrap_spiffs_gc_check(spiffs *fs, u32_t len) {
  if (!install_owned()) return __real_spiffs_gc_check(fs, len);
  int saved = errno;
  /* Sample the SDK's counters while the calling filesystem holds its lock.
   * No extra scan, flash read, or inference from nominal byte capacity. */
  if (!installing.gc_calls) {
    installing.live_pages = fs->stats_p_allocated;
    installing.deleted_pages = fs->stats_p_deleted;
    installing.free_blocks = fs->free_blocks;
  }
  uint32_t reads = installing.reads;
  int64_t start = esp_timer_get_time();
  errno = saved;
  s32_t result = __real_spiffs_gc_check(fs, len);
  saved = errno;
  uint32_t elapsed = (uint32_t)(esp_timer_get_time() - start);
  installing.gc_us += elapsed;
  if (elapsed > installing.max_gc_us) installing.max_gc_us = elapsed;
  installing.last_deleted = fs->stats_p_deleted;
  installing.last_free = fs->free_blocks;
  installing.gc_reads += installing.reads - reads;
  ++installing.gc_calls;
  errno = saved;
  return result;
}

void pet_install_diagnostics(cJSON *payload) {
  static const char *const names[] = {
    "prepareUs","configUs","centerUs","spritesUs","wasmUs","mediaUs",
    "speechUs","readbackUs","activateUs","catalogUs","publishUs"
  };
  _Static_assert(sizeof(names)/sizeof(*names) == INSTALL_PHASES, "missing timing label");
  portENTER_CRITICAL(&install_mux);
  install_sample_t s = installed;
  portEXIT_CRITICAL(&install_mux);
  cJSON *o = cJSON_AddObjectToObject(payload, "installTiming");
  if (!o) return;
  cJSON_AddNumberToObject(o,"seq",s.seq);
  cJSON_AddBoolToObject(o,"ok",s.ok);
  uint32_t total = 0;
  for (unsigned i=0; i<INSTALL_PHASES; ++i) {
    total += s.us[i];
    cJSON_AddNumberToObject(o,names[i],s.us[i]);
  }
  cJSON_AddNumberToObject(o,"totalUs",total);
  cJSON_AddNumberToObject(o,"gcUs",s.gc_us);
  cJSON_AddNumberToObject(o,"gcCalls",s.gc_calls);
  cJSON_AddNumberToObject(o,"reads",s.reads);
  cJSON_AddNumberToObject(o,"gcReads",s.gc_reads);
  cJSON_AddNumberToObject(o,"writes",s.writes);
  cJSON_AddNumberToObject(o,"erases",s.erases);
  cJSON_AddNumberToObject(o,"eraseUs",s.erase_us);
  cJSON_AddNumberToObject(o,"maxGcUs",s.max_gc_us);
  if (s.gc_calls) {
    cJSON_AddNumberToObject(o,"firstLivePages",s.live_pages);
    cJSON_AddNumberToObject(o,"firstDeletedPages",s.deleted_pages);
    cJSON_AddNumberToObject(o,"firstFreeBlocks",s.free_blocks);
    cJSON_AddNumberToObject(o,"lastDeletedPages",s.last_deleted);
    cJSON_AddNumberToObject(o,"lastFreeBlocks",s.last_free);
  }
}
