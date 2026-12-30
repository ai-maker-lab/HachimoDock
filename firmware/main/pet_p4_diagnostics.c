#if PET_P4_INSTALL_TIMING
#include "pet_p4_install_timing.h"
#endif
#include "pet_p4_boot_memory.h"
#include "pet_p4_protocol_budget.h"
/*
 * [Input] diagnostics/recovery topics, runtime state, and persistent boot data.
 * [Output] bounded health/session-retention snapshots including stable queue
 *          IDs, joystick ADC travel, optional sleep schedule readiness and
 *          transfer-safe delayed reboot actions.
 * [Pos] ESP32-P4 diagnostics and recovery node in firmware/main.
 * [Sync] If this file changes, update firmware/protocol.md and .folder.md.
 */

#include "pet_p4_diagnostics.h"
#include "pet_p4_media.h"
#include "pet_p4_restart.h"
#include "pet_p4_widget_data.h"
#include "pet_p4_lcd.h"
#include "pet_p4_device_wifi.h"
#include "bsp/display.h"

#include <stdio.h>
#include <stdatomic.h>
#include <string.h>

#include "esp_app_desc.h"
#include "esp_chip_info.h"
#include "esp_heap_caps.h"
#include "esp_ota_ops.h"
#include "esp_rom_sys.h"
#include "esp_spiffs.h"
#include "esp_system.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "nvs.h"

#include "pet_p4_audio.h"
#include "pet_p4_conversation_video.h"
#include "pet_p4_build_info.h"
#include "pet_p4_input.h"
#include "pet_p4_miniapp.h"
#include "pet_p4_wasm_trial.h"
#include "pet_p4_ota.h"
#include "pet_p4_touch.h"
#include "pet_p4_renderer.h"
#include "pet_p4_worker_locked.h"
#include "pet_p4_storage_policy.h"
#include "pet_p4_spiffs_hint.h"
#include "pet_p4_reset_phase.h"
#include "pet_p4_native_panic.h"
#include "pet_p4_reset_cost.h"
#include "pet_p4_boot_trace.h"
#include "pet_p4_boot_trace_json.h"
#include "pet_p4_boot_dma_json.h"
#include "pet_p4_flash_phase.h"
#include "pet_p4_save_stack_json.h"
#include "pet_p4_storage_snapshot.h"
#include "esp_attr.h"

#define PET_P4_DIAGNOSTICS_NVS_NAMESPACE "pet_diag"
#define PET_P4_DIAGNOSTICS_NVS_KEY "boot"
#define PET_P4_DIAGNOSTICS_VERSION 1
#define PET_P4_DIAGNOSTICS_REBOOT_DELAY_MS 350ULL

typedef struct {
  uint32_t version;
  uint32_t boot_count;
  uint32_t fault_reset_count;
  uint32_t last_reset_reason;
} pet_p4_boot_record_t;

static pet_p4_boot_record_t g_boot_record;
/* SDK's ESP_RST_WDT combines several ROM causes. Read-only numeric evidence,
 * not a register dump or proof of which task/critical section caused a reset. */
static uint32_t g_raw_reset_reason[2];
static unsigned long long g_reboot_at_ms;
static atomic_bool g_reboot_pending;
static SemaphoreHandle_t g_diagnostics_mutex;
#if PET_P4_DIAGNOSTIC_STORAGE_CACHED
static DRAM_ATTR pet_storage_snapshot_t g_storage_snapshot;
static DRAM_ATTR portMUX_TYPE g_storage_snapshot_mux=portMUX_INITIALIZER_UNLOCKED;
#endif

void pet_p4_diagnostics_storage_refresh(void){
#if PET_P4_DIAGNOSTIC_STORAGE_CACHED
  /* Boot runs before the save worker exists; afterwards ONLY that worker
   * calls this function. FS metadata is read outside every platform lock. */
  if(pet_p4_audio_active()||pet_p4_audio_playback_active()
      ||pet_p4_audio_conversation_active()||pet_p4_audio_music_active())return;
  size_t total=0,used=0;
#if PET_P4_RESET_PHASE_TRACE
  PET_RESET_PHASE_SCOPE(storage_info_phase,PET_PHASE_DIAGNOSTIC_FS_INFO);
#endif
  esp_err_t result=esp_spiffs_info("storage",&total,&used);
  int64_t sampled=esp_timer_get_time();
  uint64_t sampled_ms=sampled>=0?(uint64_t)sampled/1000:0;
  portENTER_CRITICAL(&g_storage_snapshot_mux);
  (void)pet_storage_snapshot_publish(&g_storage_snapshot,total,used,
    sampled_ms,sampled>=0?result:ESP_ERR_INVALID_STATE);
  portEXIT_CRITICAL(&g_storage_snapshot_mux);
#endif
}

static portMUX_TYPE g_boot_memory_lock = portMUX_INITIALIZER_UNLOCKED;
static pet_boot_memory_trace_t g_boot_memory;

void pet_p4_boot_memory_checkpoint(pet_boot_stage_t stage) {
  pet_boot_memory_sample_t sample = {
    .uptime_ms = (uint32_t)(esp_timer_get_time() / 1000ULL),
    .free_internal = heap_caps_get_free_size(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT),
    .minimum_internal = heap_caps_get_minimum_free_size(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT),
    .largest_internal = heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT),
    .free_psram = heap_caps_get_free_size(MALLOC_CAP_SPIRAM),
  };
  portENTER_CRITICAL(&g_boot_memory_lock);
  (void)pet_boot_memory_record(&g_boot_memory, stage, sample);
  portEXIT_CRITICAL(&g_boot_memory_lock);
}

static void add_boot_memory(cJSON *payload) {
  static const char *const names[PET_MEMORY_BOOT_STAGE_COUNT] = {
    "entry", "storage", "catalog", "builtins", "manifest", "transport",
    "display", "audio", "first_frame", "rx_tasks", "afe", "ready"
  };
  cJSON *stages = cJSON_AddArrayToObject(payload, "bootMemory");
  if (!stages) return;
  for (unsigned i = 0; i < PET_MEMORY_BOOT_STAGE_COUNT; ++i) {
    portENTER_CRITICAL(&g_boot_memory_lock);
    bool recorded = (g_boot_memory.recorded & (1U << i)) != 0;
    pet_boot_memory_sample_t sample = g_boot_memory.samples[i];
    portEXIT_CRITICAL(&g_boot_memory_lock);
    if (!recorded) continue;
    cJSON *item = cJSON_CreateObject();
    if (!item) break;
    cJSON_AddStringToObject(item, "stage", names[i]);
    cJSON_AddNumberToObject(item, "uptimeMs", sample.uptime_ms);
    cJSON_AddNumberToObject(item, "freeInternalBytes", sample.free_internal);
    cJSON_AddNumberToObject(item, "minimumFreeInternalBytes", sample.minimum_internal);
    cJSON_AddNumberToObject(item, "largestInternalBlockBytes", sample.largest_internal);
    cJSON_AddNumberToObject(item, "freePsramBytes", sample.free_psram);
    cJSON_AddItemToArray(stages, item);
  }
}

static const char *reset_reason_name(esp_reset_reason_t reason) {
  switch (reason) {
    case ESP_RST_POWERON: return "power_on";
    case ESP_RST_EXT: return "external_pin";
    case ESP_RST_SW: return "software";
    case ESP_RST_PANIC: return "panic";
    case ESP_RST_INT_WDT: return "interrupt_watchdog";
    case ESP_RST_TASK_WDT: return "task_watchdog";
    case ESP_RST_WDT: return "watchdog";
    case ESP_RST_DEEPSLEEP: return "deep_sleep";
    case ESP_RST_BROWNOUT: return "brownout";
    case ESP_RST_SDIO: return "sdio";
    case ESP_RST_USB: return "usb";
    case ESP_RST_JTAG: return "jtag";
    case ESP_RST_EFUSE: return "efuse";
    case ESP_RST_PWR_GLITCH: return "power_glitch";
    case ESP_RST_CPU_LOCKUP: return "cpu_lockup";
    default: return "unknown";
  }
}

static bool reset_reason_is_fault(esp_reset_reason_t reason) {
  return reason == ESP_RST_PANIC
    || reason == ESP_RST_INT_WDT
    || reason == ESP_RST_TASK_WDT
    || reason == ESP_RST_WDT
    || reason == ESP_RST_BROWNOUT
    || reason == ESP_RST_PWR_GLITCH
    || reason == ESP_RST_CPU_LOCKUP;
}

static const char *ota_state_name(esp_ota_img_states_t state) {
  switch (state) {
    case ESP_OTA_IMG_NEW: return "new";
    case ESP_OTA_IMG_PENDING_VERIFY: return "pending_verify";
    case ESP_OTA_IMG_VALID: return "valid";
    case ESP_OTA_IMG_INVALID: return "invalid";
    case ESP_OTA_IMG_ABORTED: return "aborted";
    case ESP_OTA_IMG_UNDEFINED:
    default: return "undefined";
  }
}

static char *prepare_topic(
  const char *topic,
  cJSON *payload
) {
  cJSON *root = cJSON_CreateObject();
  if (!root || !payload) {
    cJSON_Delete(root);
    cJSON_Delete(payload);
    return NULL;
  }
  if (!cJSON_AddStringToObject(root, "topic", topic)
      || !cJSON_AddItemToObject(root, "payload", payload)) {
    cJSON_Delete(root);
    cJSON_Delete(payload);
    return NULL;
  }
  char *line = cJSON_PrintUnformatted(root);
  cJSON_Delete(root);
  return line;
}

static void send_topic(
  pet_p4_send_line_fn send_line,
  void *ctx,
  const char *topic,
  cJSON *payload
) {
  char *line = prepare_topic(topic, payload);
  if (line && send_line) send_line(line, ctx);
  cJSON_free(line);
}

static void add_request_id(cJSON *response, const cJSON *request) {
  const cJSON *request_id = request
    ? cJSON_GetObjectItemCaseSensitive(request, "requestId")
    : NULL;
  if (!response || !request_id) return;
  cJSON *copy = cJSON_Duplicate(request_id, true);
  if (copy) cJSON_AddItemToObject(response, "requestId", copy);
}

__attribute__((optimize("Oz"), noinline))
static void add_retained_reset_details(cJSON *payload) {
  (void)payload;
#if PET_P4_RESET_PHASE_TRACE
  pet_reset_record_snapshot_t retained_snapshot={0};uint32_t retained_errors=0;
  bool retained_available=pet_reset_phase_previous(&retained_snapshot,&retained_errors);
#if PET_P4_FLASH_PHASE_TRACE
  cJSON_AddNumberToObject(payload,"nativeErasePhaseCoverage",pet_flash_phase_coverage());
#endif
  cJSON *retained_trace=cJSON_AddObjectToObject(payload,"previousResetTrace");
  if(retained_trace){
    cJSON_AddBoolToObject(retained_trace,"available",retained_available);
    cJSON_AddBoolToObject(retained_trace,"lastValidOnly",true);
    cJSON_AddBoolToObject(retained_trace,"authentication",false);
    cJSON_AddNumberToObject(retained_trace,"storageBytes",sizeof(pet_reset_record_storage_t));
    cJSON_AddBoolToObject(retained_trace,"headerValid",retained_snapshot.header_valid);
    cJSON_AddBoolToObject(retained_trace,"sameBuild",retained_snapshot.same_build);
    cJSON_AddNumberToObject(retained_trace,"validMask",retained_snapshot.valid_mask);
    cJSON_AddNumberToObject(retained_trace,"saturatedMask",retained_snapshot.saturated_mask);
    cJSON_AddNumberToObject(retained_trace,"currentErrors",retained_errors);
    cJSON *records=cJSON_AddArrayToObject(retained_trace,"actors");
    if(records)for(unsigned actor=0;actor<PET_RESET_ACTORS;actor++){
      if(!(retained_snapshot.valid_mask&(1U<<actor)))continue;
      const pet_reset_phase_record_t *r=&retained_snapshot.records[actor];
      cJSON *item=cJSON_CreateObject();if(!item)break;
      cJSON_AddNumberToObject(item,"actor",actor);
      cJSON_AddNumberToObject(item,"phase",r->phase_core&255U);
      cJSON_AddNumberToObject(item,"core",(r->phase_core>>8)&255U);
      cJSON_AddNumberToObject(item,"cycles",r->cycles);
      cJSON_AddNumberToObject(item,"sequence",r->sequence);
      if(!cJSON_AddItemToArray(records,item)){cJSON_Delete(item);break;}
    }
  }
#endif
#if PET_P4_NATIVE_PANIC_TRACE
  pet_native_panic_snapshot_t native_snapshot={0};
  bool native_available=pet_native_panic_previous(&native_snapshot);
  cJSON *native_trace=cJSON_AddObjectToObject(payload,"previousNativePanic");
  if(native_trace){
    cJSON_AddBoolToObject(native_trace,"available",native_available);
    cJSON_AddBoolToObject(native_trace,"sameBuild",native_snapshot.same_build);
    cJSON_AddBoolToObject(native_trace,"authentication",false);
    cJSON_AddNumberToObject(native_trace,"validMask",native_snapshot.valid_mask);
    cJSON_AddNumberToObject(native_trace,"storageBytes",PET_NATIVE_PANIC_STORAGE_BYTES);
    cJSON *sites=cJSON_AddArrayToObject(native_trace,"sites");
    if(sites)for(unsigned core=0;core<2;core++){
      if(!(native_snapshot.valid_mask&(1U<<core)))continue;
      const pet_native_panic_site_t *site=&native_snapshot.sites[core];
      cJSON *item=cJSON_CreateObject();if(!item)break;
      cJSON_AddNumberToObject(item,"core",site->core);
      cJSON_AddNumberToObject(item,"pc",site->pc);
      cJSON_AddNumberToObject(item,"returnPc",site->return_pc);
      cJSON_AddNumberToObject(item,"cause",site->cause);
      cJSON_AddNumberToObject(item,"exception",site->exception);
      cJSON_AddNumberToObject(item,"flags",site->flags);
#if PET_P4_H264_PANIC_TRACE
      const pet_native_panic_h264_t *decode = &site->h264;
      cJSON *h264 = decode->stream_bytes ? cJSON_AddObjectToObject(item, "h264Decode") : NULL;
      if (h264) {
        cJSON_AddNumberToObject(h264, "streamCrc32", decode->stream_crc32);
        cJSON_AddNumberToObject(h264, "streamBytes", decode->stream_bytes);
        cJSON_AddNumberToObject(h264, "streamOffset", decode->stream_offset);
        cJSON_AddNumberToObject(h264, "nextFrame", decode->next_frame);
        cJSON_AddNumberToObject(h264, "width", decode->width);
        cJSON_AddNumberToObject(h264, "height", decode->height);
        cJSON_AddNumberToObject(h264, "trapValue", decode->trap_value);
        cJSON_AddNumberToObject(h264, "a0", decode->register_a0);
      }
#endif
      if(!cJSON_AddItemToArray(sites,item)){cJSON_Delete(item);break;}
    }
  }
#endif
}

#if PET_P4_SYSTEM_WIFI
__attribute__((optimize("Oz"), noinline))
static void add_lcd_scanout(cJSON *runtime) {
  const int lcd_brightness = pet_p4_lcd_brightness();
  if (lcd_brightness >= 0) cJSON_AddNumberToObject(runtime, "lcdBrightnessPercent", lcd_brightness);
  cJSON *value = cJSON_AddObjectToObject(runtime, "lcdScanout");
  if (!value) return;
  const pet_lcd_underrun_t event = pet_p4_lcd_underrun();
  cJSON_AddNumberToObject(value, "underruns", event.count);
  cJSON_AddNumberToObject(value, "tickHz", configTICK_RATE_HZ);
  if (event.count) {
    cJSON_AddNumberToObject(value, "lastTick", event.last_tick);
    cJSON_AddNumberToObject(value, "lastPhase", event.last_phase);
    cJSON_AddBoolToObject(value, "videoWorkerActive", event.video_worker);
  }
}
#endif
static void add_widget_data_snapshot(cJSON *payload) {
  cJSON *streams = pet_p4_widget_data_diagnostics(esp_timer_get_time() / 1000ULL);
  if (streams && !cJSON_AddItemToObject(payload, "widgetData", streams)) cJSON_Delete(streams);
}

__attribute__((optimize("Oz")))
static char *prepare_status(
  const cJSON *request,
  const pet_p4_runtime_state_t *state
) {
#if PET_P4_RESET_PHASE_TRACE
  PET_RESET_PHASE_SCOPE(diagnostic_alloc_phase,PET_PHASE_DIAGNOSTIC_ALLOC);
#endif
  size_t storage_total = 0;
  size_t storage_used = 0;
  const esp_partition_t *running = esp_ota_get_running_partition();
  const esp_app_desc_t *app = esp_app_get_description();
  esp_ota_img_states_t image_state = ESP_OTA_IMG_UNDEFINED;
#if PET_P4_RESET_PHASE_TRACE
  pet_reset_phase_set(PET_PHASE_DIAGNOSTIC_IMAGE_STATE);
#endif
#if PET_P4_OTA_METADATA_CACHED
  esp_err_t image_state_err=pet_p4_ota_observed_image_state(&image_state);
#else
  esp_err_t image_state_err = running
    ? esp_ota_get_state_partition(running, &image_state)
    : ESP_ERR_NOT_FOUND;
#endif
#if PET_P4_RESET_PHASE_TRACE
  pet_reset_phase_set(PET_PHASE_DIAGNOSTIC_ALLOC);
#endif
  cJSON *payload = cJSON_CreateObject();
  cJSON *memory = cJSON_CreateObject();
  cJSON *storage = cJSON_CreateObject();
  cJSON *runtime = cJSON_CreateObject();
  if (!payload || !memory || !storage || !runtime) {
    cJSON_Delete(payload);
    cJSON_Delete(memory);
    cJSON_Delete(storage);
    cJSON_Delete(runtime);
    return NULL;
  }

#if PET_P4_DIAGNOSTIC_STORAGE_CACHED
  pet_storage_snapshot_t copied;
  portENTER_CRITICAL(&g_storage_snapshot_mux);copied=g_storage_snapshot;portEXIT_CRITICAL(&g_storage_snapshot_mux);
  int64_t observed_us=esp_timer_get_time();
  pet_storage_snapshot_view_t storage_view=pet_storage_snapshot_observe(copied,observed_us>=0?(uint64_t)observed_us/1000:0);
  storage_total=copied.total;storage_used=copied.used;
#else
  {
#if PET_P4_RESET_PHASE_TRACE
    PET_RESET_PHASE_SCOPE(storage_info_phase,PET_PHASE_DIAGNOSTIC_FS_INFO);
#endif
    (void) esp_spiffs_info("storage", &storage_total, &storage_used);
  }
#endif
  add_request_id(payload, request);
  cJSON_AddBoolToObject(payload, "ok", true);
  cJSON_AddStringToObject(payload, "boardDeviceId", state ? state->board_device_id : "");
  cJSON_AddNumberToObject(payload, "bootCount", g_boot_record.boot_count);
  cJSON_AddNumberToObject(payload, "faultResetCount", g_boot_record.fault_reset_count);
  pet_p4_wasm_trial_diagnostics(payload);
  cJSON_AddNumberToObject(payload, "lastResetReasonCode", g_boot_record.last_reset_reason);
  cJSON_AddNumberToObject(payload, "lastResetRawReasonCpu0", g_raw_reset_reason[0]);
  cJSON_AddNumberToObject(payload, "lastResetRawReasonCpu1", g_raw_reset_reason[1]);
#if PET_P4_INSTALL_TIMING
  if (cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(request, "includeInstallTiming")))
    pet_install_diagnostics(payload);
#endif
/* Opt-in immutable early-boot metadata. No runtime MMIO, reset or NVS IO. */
  if(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(request,"includeBootDma"))){
    pet_boot_dma_snapshot_t boot_dma={0};bool observed=pet_boot_dma_observe(&boot_dma);
    (void)pet_boot_dma_add_json(payload,&boot_dma,observed);
  }
#if PET_P4_BOOT_TRACE_ENABLE
  if(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(request,"includeBootTrace"))){
    pet_boot_trace_t boot={0};bool observed=pet_boot_trace_observe(&boot);
    (void)pet_boot_trace_add_json(payload,&boot,observed);
  }
#endif
#if PET_P4_RESET_PHASE_BENCHMARK
  /* Explicit private request only: ordinary polling performs no allocation
   * or sampling here. The immutable result was measured once at native boot. */
  if(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(request,"includeRecorderCost"))){
    pet_reset_cost_t cost={0};bool available=pet_reset_cost_observe(&cost);
    cJSON *object=cJSON_AddObjectToObject(payload,"resetRecorderCost");
    if(object){
      cJSON_AddBoolToObject(object,"available",available);
      cJSON_AddBoolToObject(object,"valid",cost.valid);
      cJSON_AddNumberToObject(object,"samples",cost.samples);
      cJSON_AddNumberToObject(object,"clockHz",cost.clock_hz);
      cJSON_AddNumberToObject(object,"totalCycles",(double)cost.total_cycles);
      cJSON_AddNumberToObject(object,"minCycles",cost.min_cycles);
      cJSON_AddNumberToObject(object,"maxCycles",cost.max_cycles);
      cJSON_AddNumberToObject(object,"totalWallUs",(double)cost.total_wall_us);
      cJSON_AddNumberToObject(object,"minWallUs",cost.min_wall_us);
      cJSON_AddNumberToObject(object,"maxWallUs",cost.max_wall_us);
      cJSON_AddBoolToObject(object,"includesPreemption",true);
    }
  }
#endif
  add_retained_reset_details(payload);
  cJSON_AddStringToObject(
    payload,
    "lastResetReason",
    reset_reason_name((esp_reset_reason_t) g_boot_record.last_reset_reason)
  );
  cJSON_AddBoolToObject(
    payload,
    "lastResetWasFault",
    reset_reason_is_fault((esp_reset_reason_t) g_boot_record.last_reset_reason)
  );

  const pet_render_cache_memory_t cache_before = pet_p4_renderer_cache_memory();
  cJSON_AddNumberToObject(memory, "freeHeapBytes", esp_get_free_heap_size());
  cJSON_AddNumberToObject(memory, "minimumFreeHeapBytes", esp_get_minimum_free_heap_size());
  cJSON_AddNumberToObject(memory, "freePsramBytes", heap_caps_get_free_size(MALLOC_CAP_SPIRAM));
  cJSON_AddNumberToObject(memory, "freeInternalBytes", heap_caps_get_free_size(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT));
  cJSON_AddNumberToObject(memory, "largestInternalBlockBytes", heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT));
  cJSON_AddNumberToObject(memory, "minimumFreeInternalBytes", heap_caps_get_minimum_free_size(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT));
  cJSON_AddNumberToObject(memory, "freeDmaBytes", heap_caps_get_free_size(MALLOC_CAP_DMA | MALLOC_CAP_INTERNAL));
  cJSON_AddNumberToObject(memory, "largestDmaBlockBytes", heap_caps_get_largest_free_block(MALLOC_CAP_DMA | MALLOC_CAP_INTERNAL));
  cJSON_AddNumberToObject(memory, "largestPsramBlockBytes", heap_caps_get_largest_free_block(MALLOC_CAP_SPIRAM));
  cJSON_AddNumberToObject(
    memory,
    "minimumFreePsramBytes",
    heap_caps_get_minimum_free_size(MALLOC_CAP_SPIRAM)
  );
  const pet_render_cache_memory_t cache_after = pet_p4_renderer_cache_memory();
  cJSON_AddItemToObject(payload, "memory", memory);
  cJSON *cache = cJSON_AddObjectToObject(payload, "renderCache");
  cJSON_AddNumberToObject(cache, "streamBytes", cache_after.stream_bytes);
  cJSON_AddNumberToObject(cache, "workStreamBytes", cache_after.work_stream_bytes);
  cJSON_AddNumberToObject(cache, "streamSlots", cache_after.stream_slots);
  cJSON_AddNumberToObject(cache, "generation", cache_after.generation);
  cJSON_AddBoolToObject(cache, "stableDuringMemorySample",
    pet_render_cache_memory_stable(cache_before, cache_after));

  if (request && cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(request, "includeBootMemory")))
    add_boot_memory(payload);
  pet_protocol_budget_t budget = pet_p4_protocol_budget_snapshot();
  cJSON *protocol_memory = cJSON_AddObjectToObject(payload, "protocolMemory");
  if (protocol_memory) {
    cJSON_AddNumberToObject(protocol_memory, "pendingBytes", budget.bytes);
    cJSON_AddNumberToObject(protocol_memory, "peakPendingBytes", budget.peak_bytes);
    cJSON_AddNumberToObject(protocol_memory, "limitBytes", PET_PROTOCOL_PENDING_BYTES);
    cJSON_AddNumberToObject(protocol_memory, "smallRequestReserveBytes", PET_PROTOCOL_SMALL_RESERVE);
    cJSON_AddNumberToObject(protocol_memory, "budgetRejected", budget.rejected);
    cJSON_AddNumberToObject(protocol_memory, "allocationFailures", budget.allocation_failures);
    cJSON_AddNumberToObject(protocol_memory, "queueFull", budget.queue_full);
    cJSON_AddNumberToObject(protocol_memory, "maxQueueWaitUs", budget.max_wait_us);
    cJSON_AddNumberToObject(protocol_memory, "maxHandleUs", budget.max_handle_us);
  }

  cJSON_AddNumberToObject(storage, "totalBytes", (double) storage_total);
  cJSON_AddNumberToObject(storage, "usedBytes", (double) storage_used);
#if PET_P4_DIAGNOSTIC_STORAGE_CACHED
  cJSON_AddBoolToObject(storage,"statisticsCached",true);
  cJSON_AddBoolToObject(storage,"statisticsAvailable",copied.available);
  cJSON_AddBoolToObject(storage,"statisticsStale",storage_view.stale);
  cJSON_AddBoolToObject(storage,"statisticsClockInvalid",storage_view.clock_invalid||observed_us<0);
  cJSON_AddNumberToObject(storage,"statisticsAgeMs",(double)storage_view.age_ms);
  cJSON_AddNumberToObject(storage,"statisticsRefreshError",copied.last_error);
#endif
  cJSON_AddNumberToObject(storage, "spiffsMaxFiles", PET_P4_SPIFFS_MAX_FILES);
#if PET_P4_SPIFFS_HINT_ENABLE
  pet_spiffs_hint_stats_t hint;pet_spiffs_hint_stats(&hint);
  cJSON *lookup=cJSON_CreateObject();
  if(lookup){
    cJSON_AddBoolToObject(lookup,"applying",PET_P4_SPIFFS_HINT_APPLY);
    cJSON_AddNumberToObject(lookup,"calls",hint.calls);
    cJSON_AddNumberToObject(lookup,"candidates",hint.candidates);
    cJSON_AddNumberToObject(lookup,"applied",hint.applied);
    cJSON_AddNumberToObject(lookup,"positives",hint.positives);
    cJSON_AddNumberToObject(lookup,"negatives",hint.negatives);
    cJSON_AddNumberToObject(lookup,"errors",hint.errors);
    cJSON_AddNumberToObject(lookup,"positiveWallUs",(double)hint.positive_us);
    cJSON_AddNumberToObject(lookup,"negativeWallUs",(double)hint.negative_us);
    cJSON_AddNumberToObject(lookup,"errorWallUs",(double)hint.error_us);
    cJSON_AddNumberToObject(lookup,"maximumWallUs",hint.maximum_us);
    cJSON_AddNumberToObject(lookup,"catalogPrimeWallUs",hint.catalog_prime_us);
    cJSON_AddItemToObject(storage,"lookupHint",lookup);
  }
#endif
  cJSON_AddNumberToObject(storage, "activeAppearanceSlot", pet_p4_asset_active_slot());
  cJSON_AddItemToObject(payload, "storage", storage);

  cJSON_AddNumberToObject(
    runtime,
    "uptimeMs",
    (double) ((unsigned long long) esp_timer_get_time() / 1000ULL)
  );
  cJSON_AddNumberToObject(runtime, "taskCount", uxTaskGetNumberOfTasks());
#if PET_APP_SAVE_OWNED_PENDING_ENABLED
  cJSON *save_stack=pet_app_save_stack_json();
  if(save_stack&&!cJSON_AddItemToObject(runtime,"saveWorkerStack",save_stack))cJSON_Delete(save_stack);
#endif
  pet_p4_render_metrics_t render = pet_p4_renderer_metrics();
#if BSP_LCD_PANEL_AUTO
  pet_lcd_panel_model_t panel = pet_p4_lcd_panel_model();
  const bool nv3049 = panel == PET_LCD_PANEL_NV3049;
  const bool identified = panel != PET_LCD_PANEL_UNKNOWN;
  pet_lcd_profile_t configured = pet_p4_lcd_configured_profile();
  const bool st7102 = panel == PET_LCD_PANEL_ST7102;
  cJSON_AddStringToObject(runtime, "lcdProfile", configured == PET_LCD_PROFILE_ST7102 ? "st7102" :
    configured == PET_LCD_PROFILE_NV3049 ? "nv3049" : "auto");
  cJSON_AddStringToObject(runtime, "lcdSelection", pet_p4_lcd_selection());
  cJSON_AddStringToObject(runtime, "lcdPanel", pet_p4_lcd_panel_name());
  if (nv3049) {
    cJSON_AddStringToObject(runtime, "lcdRgb888Converter",
      pet_p4_renderer_nv3049_ppa_direct_active() ? "ppa-direct" : "cpu");
    cJSON_AddNumberToObject(runtime, "lcdRefreshMaxGapMs",
      pet_p4_lcd_nv3049_max_refresh_gap() * portTICK_PERIOD_MS);
  }
  cJSON_AddNumberToObject(runtime, "lcdDsiLanes",
    !identified ? 0 : st7102 ? BSP_LCD_ST7102_LANES : nv3049 ? BSP_LCD_NV3049_LANES : BSP_LCD_MIPI_DSI_LANE_NUM);
  cJSON_AddNumberToObject(runtime, "lcdDsiLaneMbps",
    !identified ? 0 : st7102 ? BSP_LCD_ST7102_LANE_MBPS : nv3049 ? BSP_LCD_NV3049_LANE_MBPS : BSP_LCD_MIPI_DSI_LANE_BITRATE_MBPS);
  cJSON_AddNumberToObject(runtime, "lcdPixelClockMHz",
    !identified ? 0 : st7102 ? BSP_LCD_ST7102_CLOCK_MHZ : nv3049 ? BSP_LCD_NV3049_CLOCK_MHZ : BSP_LCD_DPI_CLOCK_MHZ);
#else
  cJSON_AddNumberToObject(runtime, "lcdDsiLanes", BSP_LCD_MIPI_DSI_LANE_NUM);
  cJSON_AddNumberToObject(runtime, "lcdDsiLaneMbps", BSP_LCD_MIPI_DSI_LANE_BITRATE_MBPS);
  cJSON_AddNumberToObject(runtime, "lcdPixelClockMHz", BSP_LCD_DPI_CLOCK_MHZ);
#endif
#if PET_P4_SYSTEM_WIFI
  add_lcd_scanout(runtime);
#endif
  cJSON_AddNumberToObject(runtime, "renderTargetIntervalMs", CONFIG_PET_P4_MAIN_RENDER_INTERVAL_MS);
  cJSON_AddNumberToObject(runtime, "renderLastUs", render.last_us);
  cJSON_AddNumberToObject(runtime, "renderP95Us", render.p95_us);
  cJSON_AddNumberToObject(runtime, "renderMaxUs", render.max_us);
  cJSON_AddNumberToObject(runtime, "renderDecodeUs", render.last_decode_us);
  cJSON_AddNumberToObject(runtime, "renderWindowSamples", render.window_samples);
  cJSON_AddNumberToObject(runtime, "renderSubmittedFrames", render.submitted_frames);
  cJSON_AddNumberToObject(runtime, "renderUnchangedFrames", render.unchanged_frames);
#if PET_P4_H264_PREFETCH
#if PET_P4_CONVERSATION_VIDEO
  cJSON *rtc = cJSON_AddObjectToObject(runtime, "conversationVideo");
  if (rtc) {
    const pet_rtc_video_t v = pet_p4_renderer_conversation_snapshot();
    cJSON_AddBoolToObject(rtc, "active", v.active);
    cJSON_AddNumberToObject(rtc, "elapsedMs", v.elapsed);
    cJSON_AddNumberToObject(rtc, "frames", v.frames);
    cJSON_AddNumberToObject(rtc, "fpsX10", v.elapsed ? (v.frames * 10000ULL + v.elapsed / 2) / v.elapsed : 0);
    cJSON_AddNumberToObject(rtc, "peakGapMs", v.peak_gap);
    cJSON_AddNumberToObject(rtc, "firstFrameMs", v.first_frame_ms);
    cJSON_AddNumberToObject(rtc, "stallsOver100Ms", v.stalls);
    cJSON_AddNumberToObject(rtc, "intervalMs", v.interval);
    cJSON_AddNumberToObject(rtc, "throttledMs", v.limited_ms);
    cJSON_AddNumberToObject(rtc, "dspOver20msFrames", v.late);
    cJSON_AddNumberToObject(rtc, "streamUnderruns", v.underruns);
  }
#endif
  cJSON *prefetch=cJSON_AddObjectToObject(runtime,"nativePrefetch");
  if(prefetch){
    cJSON_AddNumberToObject(prefetch,"jobs",render.prefetch.jobs);
    cJSON_AddNumberToObject(prefetch,"completed",render.prefetch.completed);
    cJSON_AddNumberToObject(prefetch,"cancelled",render.prefetch.cancelled);
    cJSON_AddNumberToObject(prefetch,"decodedFrames",render.prefetch.decoded_frames);
    cJSON_AddNumberToObject(prefetch,"presentedFrames",render.prefetch.presented_frames);
    cJSON_AddNumberToObject(prefetch,"completedClips",render.prefetch.completed_clips);
    cJSON_AddNumberToObject(prefetch,"lastClipDurationMs",render.prefetch.last_clip_duration_ms);
    cJSON_AddNumberToObject(prefetch,"lastLoopGapMs",render.prefetch.last_loop_gap_ms);
    cJSON_AddNumberToObject(prefetch,"lastClipExpectedMs",render.prefetch.last_clip_expected_ms);
    cJSON_AddNumberToObject(prefetch,"lastClipSourceFrames",render.prefetch.last_clip_source_frames);
    cJSON_AddNumberToObject(prefetch,"lastClipPresentedFrames",render.prefetch.last_clip_presented_frames);
    if (render.prefetch.decoded_frames) {
      cJSON_AddNumberToObject(prefetch,"lastDecodeCore",render.prefetch.last_decode_core);
      cJSON_AddNumberToObject(prefetch,"lastSourceBytes",render.prefetch.last_source_bytes);
      cJSON_AddNumberToObject(prefetch,"lastQueueUs",render.prefetch.last_queue_us);
      cJSON_AddNumberToObject(prefetch,"lastTakeUs",render.prefetch.last_take_us);
      cJSON_AddNumberToObject(prefetch,"lastReadyWaitUs",render.prefetch.last_ready_wait_us);
      cJSON_AddNumberToObject(prefetch,"lastRestartUs",render.prefetch.last_restart_us);
    }
    cJSON_AddNumberToObject(prefetch,"lastWorkerUs",render.prefetch.last_worker_us);
    cJSON_AddNumberToObject(prefetch,"maxWorkerUs",render.prefetch.max_worker_us);
    cJSON_AddNumberToObject(prefetch,"lastDecodeUs",render.prefetch.last_decode_us);
    cJSON_AddNumberToObject(prefetch,"maxDecodeUs",render.prefetch.max_decode_us);
#if PET_P4_H264_WORKER_PACK
    cJSON_AddNumberToObject(prefetch,"lastOfferUs",render.prefetch.last_offer_us);
    cJSON_AddNumberToObject(prefetch,"maxOfferUs",render.prefetch.max_offer_us);
#endif
    cJSON_AddNumberToObject(prefetch,"maxReadyLatencyUs",render.prefetch.max_ready_latency_us);
    cJSON_AddNumberToObject(prefetch,"minWorkerFreeBytes",render.prefetch.min_worker_free_bytes);
  }
#endif
  cJSON *render_lifetime=cJSON_AddObjectToObject(runtime,"renderLifetime");
  if(render_lifetime){
    const pet_render_lifetime_t *m=&render.lifetime;
    cJSON_AddNumberToObject(render_lifetime,"samples",m->samples);
    cJSON_AddNumberToObject(render_lifetime,"maxUs",m->max_us);
    cJSON_AddNumberToObject(render_lifetime,"maxGapUs",m->max_gap_us);
    cJSON_AddNumberToObject(render_lifetime,"overBudget",m->over_budget);
    cJSON_AddNumberToObject(render_lifetime,"gapOverBudget",m->gap_over_budget);
    cJSON_AddNumberToObject(render_lifetime,"invalidClock",m->invalid_clock);
    cJSON_AddNumberToObject(render_lifetime,"peakFrame",m->peak_frame);
    cJSON_AddNumberToObject(render_lifetime,"peakPage",m->peak_page);
    cJSON_AddNumberToObject(render_lifetime,"peakStartUs",(double)m->peak_start_us);
    cJSON_AddNumberToObject(render_lifetime,"peakEndUs",(double)m->peak_end_us);
    cJSON_AddNumberToObject(render_lifetime,"gapPeakFrame",m->gap_peak_frame);
    cJSON_AddNumberToObject(render_lifetime,"windowResets",m->window_resets);
    cJSON_AddNumberToObject(render_lifetime,"completedWindows",m->completed_windows);
    cJSON_AddNumberToObject(render_lifetime,"windowEndFrame",m->window_end_frame);
#if PET_P4_APP_CLEAR_OPAQUE_CENTER
    cJSON_AddNumberToObject(render_lifetime,"clearCenterFrames",m->clear_center_frames);
    cJSON_AddNumberToObject(render_lifetime,"clearFullFrames",m->clear_full_frames);
#endif
#if PET_P4_APP_COLD_FAST
    cJSON *cold=cJSON_AddObjectToObject(render_lifetime,"coldFast");
    if(cold){cJSON_AddNumberToObject(cold,"imageNodes",m->cold_fast_image_nodes);cJSON_AddNumberToObject(cold,"panelNodes",m->cold_fast_panel_nodes);cJSON_AddNumberToObject(cold,"clearSkips",m->cold_fast_clear_skips);}
#endif
#if PET_P4_APP_PPA_COPY
    cJSON *ppa=cJSON_AddObjectToObject(render_lifetime,"ppaCopy");
    if(ppa){cJSON_AddNumberToObject(ppa,"copies",m->ppa_copies);cJSON_AddNumberToObject(ppa,"fallbacks",m->ppa_copy_fallbacks);cJSON_AddNumberToObject(ppa,"mismatches",m->ppa_copy_mismatches);}
#endif
#if PET_P4_H264_WORKER_PACK
    cJSON *wp=cJSON_AddObjectToObject(render_lifetime,"workerPack");
    if(wp){cJSON_AddNumberToObject(wp,"frames",m->worker_packs);cJSON_AddNumberToObject(wp,"fallbacks",m->worker_pack_fallbacks);cJSON_AddNumberToObject(wp,"maxUs",m->worker_pack_max_us);cJSON_AddNumberToObject(wp,"lastUs",m->worker_pack_last_us);}
#endif
#if PET_P4_GAP_PEAK_CONTEXT
    cJSON *gap=cJSON_AddObjectToObject(render_lifetime,"gapPeak");
    if(gap){
      const pet_render_gap_context_t *g=&m->gap_peak;
      cJSON_AddNumberToObject(gap,"gapUs",g->gap_us);cJSON_AddNumberToObject(gap,"frame",g->frame);
      cJSON_AddNumberToObject(gap,"waitMaxUs",g->wait_max_us);cJSON_AddNumberToObject(gap,"heldMaxUs",g->held_max_us);
      cJSON_AddNumberToObject(gap,"miniappMaxUs",g->miniapp_max_us);cJSON_AddNumberToObject(gap,"heldTotalUs",g->held_total_us);
      cJSON_AddNumberToObject(gap,"iterations",g->iterations);
      cJSON_AddNumberToObject(gap,"lane0Phase",g->lane0_phase);cJSON_AddNumberToObject(gap,"lane1Phase",g->lane1_phase);
#if PET_P4_GAP_PEAK_HOLDER
      cJSON_AddNumberToObject(gap,"atUs",(double)g->at_us);cJSON_AddStringToObject(gap,"waitHolder",g->wait_holder);
      cJSON_AddNumberToObject(gap,"waitTopicHash",g->wait_topic_hash);
#endif
    }
#endif
#if PET_P4_FRAME_IO_OVERLAP
    cJSON *overlap=cJSON_AddObjectToObject(render_lifetime,"ioOverlap");
    if(overlap){
      cJSON_AddNumberToObject(overlap,"overlapFrames",m->overlap_frames);
      cJSON_AddBoolToObject(overlap,"peakOverlapped",m->peak_overlapped);
      const pet_render_overlap_peak_t *peaks[3]={&m->quiet_peak,&m->overlap_peak,&m->quiet_app_peak};
      const char *names[3]={"quietPeak","overlapPeak","quietAppPeak"};
      for(unsigned i=0;i<3;i++){
        cJSON *peak=cJSON_AddObjectToObject(overlap,names[i]);
        if(!peak)continue;
        cJSON_AddNumberToObject(peak,"maxUs",peaks[i]->max_us);cJSON_AddNumberToObject(peak,"frame",peaks[i]->frame);
        cJSON_AddNumberToObject(peak,"appDrawUs",peaks[i]->app_draw_us);cJSON_AddNumberToObject(peak,"rotateUs",peaks[i]->rotate_us);
        cJSON_AddNumberToObject(peak,"lcdUs",peaks[i]->lcd_us);cJSON_AddNumberToObject(peak,"clearUs",peaks[i]->clear_us);
        cJSON_AddNumberToObject(peak,"nodesUs",peaks[i]->nodes_us);cJSON_AddNumberToObject(peak,"overlayUs",peaks[i]->overlay_us);
      }
    }
#endif
#if PET_P4_RETAIN_PEAK_PHASES
    cJSON *p=cJSON_AddObjectToObject(render_lifetime,"sameFramePhases");
    if(p){
      cJSON_AddNumberToObject(p,"assetUs",m->asset_us);cJSON_AddNumberToObject(p,"decodeUs",m->decode_us);
      cJSON_AddNumberToObject(p,"packUs",m->pack_us);cJSON_AddNumberToObject(p,"convertUs",m->convert_us);
      cJSON_AddNumberToObject(p,"overlayUs",m->overlay_us);cJSON_AddNumberToObject(p,"rotateUs",m->rotate_us);
      cJSON_AddNumberToObject(p,"lcdUs",m->lcd_us);cJSON_AddNumberToObject(p,"contentUs",m->content_us);
      /* Same winning frame; inclusive nested durations are not additive. */
      cJSON *content=cJSON_AddObjectToObject(p,"contentStagesInclusive");
      if(content){
        cJSON_AddNumberToObject(content,"bubbleSelectUs",m->bubble_select_us);
        cJSON_AddNumberToObject(content,"pinnedBlitUs",m->pinned_blit_us);
        cJSON_AddNumberToObject(content,"bubbleDrawUs",m->bubble_draw_us);
        cJSON_AddNumberToObject(content,"sessionCacheFillUs",m->session_cache_fill_us);
        cJSON_AddNumberToObject(content,"sessionCacheDrawUs",m->session_cache_draw_us);
        cJSON_AddNumberToObject(content,"sessionCacheScanUs",m->session_cache_scan_us);
        cJSON_AddNumberToObject(content,"sessionCacheCopyUs",m->session_cache_copy_us);
        cJSON_AddNumberToObject(content,"voiceUs",m->voice_us);
      }
      cJSON_AddNumberToObject(p,"commonUs",m->common_us);cJSON_AddNumberToObject(p,"resolveUs",m->resolve_us);
      cJSON_AddNumberToObject(p,"cacheUs",m->cache_us);cJSON_AddNumberToObject(p,"scaleUs",m->scale_us);
#if PET_P4_LOGICAL_COMPARE
      cJSON_AddNumberToObject(p,"logicalCompareUs",m->logical_compare_us);
#if PET_P4_APP_RETAIN_LOGICAL
      cJSON_AddBoolToObject(p,"logicalRetained",m->logical_retained);
#endif
#endif
#if PET_P4_APP_PHASE_TRACE
      cJSON_AddNumberToObject(p,"appSnapshotUs",m->app_snapshot_us);cJSON_AddNumberToObject(p,"appSnapshotWaitUs",m->app_snapshot_wait_us);
      cJSON_AddNumberToObject(p,"appDrawUs",m->app_draw_us);
#endif
#if PET_P4_APP_NODE_TRACE
      cJSON *nodes=cJSON_AddObjectToObject(p,"appNodes");
      if(nodes){
        const pet_app_draw_trace_t *n=&m->app_nodes;
        cJSON_AddNumberToObject(nodes,"imagesUs",n->images_us);cJSON_AddNumberToObject(nodes,"keyUs",n->key_us);
        cJSON_AddNumberToObject(nodes,"cacheCopyUs",n->cache_copy_us);cJSON_AddNumberToObject(nodes,"prefixUs",n->prefix_us);
        cJSON_AddNumberToObject(nodes,"clearUs",n->clear_us);cJSON_AddNumberToObject(nodes,"rememberUs",n->remember_us);
        cJSON_AddNumberToObject(nodes,"mask",n->nodes_mask);cJSON_AddNumberToObject(nodes,"cacheHit",n->cache_hit);
        /* Keep the legacy number; split words preserve all bits through JSON doubles. */
        cJSON_AddNumberToObject(nodes,"maskLow",(uint32_t)n->nodes_mask);
        cJSON_AddNumberToObject(nodes,"maskHigh",(uint32_t)(n->nodes_mask>>32));
        cJSON_AddNumberToObject(nodes,"cacheDeferred",n->cache_deferred);cJSON_AddNumberToObject(nodes,"invalidClock",n->invalid_clock);
        cJSON *costs=cJSON_AddArrayToObject(nodes,"nodeUs");
        if(costs)for(unsigned i=0;i<PET_APP_TRACE_NODES;i++)cJSON_AddItemToArray(costs,cJSON_CreateNumber(n->nodes_us[i]));
      }
#endif
#if PET_P4_RENDER_LCD_SPLIT_PROBE
      cJSON *lcd=cJSON_AddObjectToObject(p,"lcdObservation");
      if(lcd){
        cJSON_AddNumberToObject(lcd,"compareUs",m->compare_us);cJSON_AddBoolToObject(lcd,"compareValid",m->compare_valid);
        cJSON_AddNumberToObject(lcd,"submitUs",m->lcd_submit_us);cJSON_AddNumberToObject(lcd,"waitUs",m->lcd_wait_us);
        cJSON_AddBoolToObject(lcd,"valid",m->lcd_valid);cJSON_AddBoolToObject(lcd,"submitted",m->lcd_submitted);
        cJSON_AddBoolToObject(lcd,"waited",m->lcd_waited);
      }
#endif
    }
#endif
  }
  pet_p4_input_tx_observe(runtime);
  cJSON_AddNumberToObject(runtime, "inputDroppedEvents", pet_p4_input_dropped_events());
#if PET_PROGRAM_PHASE_TRACE
  pet_program_phase_t program_peak={0};
  if(pet_p4_miniapp_program_peak(&program_peak)){
    cJSON *p=cJSON_AddObjectToObject(runtime,"programParentPeak");
    if(p){
      cJSON_AddNumberToObject(p,"startUs",(double)program_peak.start_us);cJSON_AddNumberToObject(p,"endUs",(double)program_peak.end_us);
      cJSON_AddNumberToObject(p,"parentUs",program_peak.parent_us);cJSON_AddNumberToObject(p,"schedulerUs",program_peak.scheduler_us);
      cJSON_AddNumberToObject(p,"registryUs",program_peak.registry_us);
      cJSON_AddNumberToObject(p,"collectUs",program_peak.collect_us);cJSON_AddNumberToObject(p,"captureUs",program_peak.capture_us);
      cJSON_AddNumberToObject(p,"collected",program_peak.collected);cJSON_AddNumberToObject(p,"invalidClock",program_peak.invalid_clock);
#if PET_P4_QUERY_OBSERVATION
      pet_p4_query_observation_t query={0};pet_widget_trace_lane_snapshot_t save={0};
      if(pet_p4_miniapp_program_peak_context(&query,&save)){
        cJSON *q=cJSON_AddObjectToObject(p,"queryAtPeak"),*s=cJSON_AddObjectToObject(p,"saveAtPeak");
        if(q){
          cJSON_AddNumberToObject(q,"sequence",(double)query.sequence);cJSON_AddNumberToObject(q,"beginUs",(double)query.begin_us);
          cJSON_AddNumberToObject(q,"unlockedUs",(double)query.unlocked_us);cJSON_AddNumberToObject(q,"endUs",(double)query.end_us);
          cJSON_AddBoolToObject(q,"active",query.active);cJSON_AddBoolToObject(q,"invalidClock",query.invalid_clock);
          cJSON_AddNumberToObject(q,"nativeKind",query.native_kind);
        }
        if(s){
          cJSON_AddNumberToObject(s,"sequence",(double)save.seq);cJSON_AddNumberToObject(s,"startUs",(double)save.start_us);
          cJSON_AddNumberToObject(s,"completedSequence",(double)save.last_completed_seq);
          cJSON_AddNumberToObject(s,"completedStartUs",(double)save.last_start_us);cJSON_AddNumberToObject(s,"completedEndUs",(double)save.last_end_us);
          cJSON_AddNumberToObject(s,"stage",save.current_stage);cJSON_AddBoolToObject(s,"active",save.active);
        }
      }
#endif
    }
  }
#endif
#if PET_P4_QUERY_REPLY_TRACE
  pet_p4_query_timing_t query_timing = {0};
  if (pet_p4_protocol_query_timing(&query_timing)) {
    cJSON *q = cJSON_AddObjectToObject(runtime, "previousDiagnosticQuery");
    if (q) {
      cJSON_AddNumberToObject(q,"sequence",(double)query_timing.sequence);
      cJSON_AddNumberToObject(q,"beginUs",(double)query_timing.begin_us);
      cJSON_AddNumberToObject(q,"endUs",(double)query_timing.end_us);
      cJSON_AddNumberToObject(q,"lockWaitUs",query_timing.lock_wait_us);
      cJSON_AddNumberToObject(q,"stateHeldUs",query_timing.state_held_us);
      cJSON_AddNumberToObject(q,"postUnlockTxUs",query_timing.post_unlock_tx_us);
      cJSON_AddNumberToObject(q,"maxLockWaitUs",query_timing.max_lock_wait_us);
      cJSON_AddNumberToObject(q,"maxStateHeldUs",query_timing.max_state_held_us);
      cJSON_AddNumberToObject(q,"maxPostUnlockTxUs",query_timing.max_post_unlock_tx_us);
      cJSON_AddBoolToObject(q,"detached",query_timing.detached);
      cJSON_AddBoolToObject(q,"invalidClock",query_timing.invalid_clock);
    }
  }
#endif
  pet_p4_input_joystick_snapshot_t joystick_snapshot = {0};
  pet_p4_input_get_joystick_snapshot(&joystick_snapshot);
  cJSON *joystick = cJSON_CreateObject();
  if (joystick) {
    cJSON_AddBoolToObject(joystick, "ready", joystick_snapshot.ready);
    cJSON_AddNumberToObject(joystick, "centerX", joystick_snapshot.center_x);
    cJSON_AddNumberToObject(joystick, "centerY", joystick_snapshot.center_y);
    cJSON_AddNumberToObject(joystick, "currentX", joystick_snapshot.current_x);
    cJSON_AddNumberToObject(joystick, "currentY", joystick_snapshot.current_y);
    cJSON_AddNumberToObject(joystick, "minimumX", joystick_snapshot.minimum_x);
    cJSON_AddNumberToObject(joystick, "maximumX", joystick_snapshot.maximum_x);
    cJSON_AddNumberToObject(joystick, "minimumY", joystick_snapshot.minimum_y);
    cJSON_AddNumberToObject(joystick, "maximumY", joystick_snapshot.maximum_y);
    cJSON_AddItemToObject(runtime, "joystick", joystick);
  }
  cJSON_AddBoolToObject(runtime, "touchReady", pet_p4_touch_ready());
  cJSON_AddNumberToObject(runtime, "touchDroppedEvents", pet_p4_touch_dropped_events());
  pet_p4_touch_health_t touch_health = {0};
  pet_p4_touch_health(&touch_health);
  cJSON *touch = cJSON_AddObjectToObject(runtime, "touchHealth");
  if (touch) {
    cJSON_AddStringToObject(touch, "stage", touch_health.stage);
    cJSON_AddStringToObject(touch, "controller", pet_p4_touch_controller());
    cJSON_AddNumberToObject(touch, "chipId", touch_health.chip_id);
    cJSON_AddNumberToObject(touch, "vendorId", touch_health.vendor_id);
    cJSON_AddStringToObject(touch, "error", esp_err_to_name(touch_health.error));
    cJSON_AddNumberToObject(touch, "address", touch_health.address);
    cJSON_AddStringToObject(touch, "primaryProbe", esp_err_to_name(touch_health.primary_error));
    cJSON_AddStringToObject(touch, "backupProbe", esp_err_to_name(touch_health.backup_error));
    cJSON_AddStringToObject(touch, "probe0x15", esp_err_to_name(touch_health.probe_15));
    cJSON_AddStringToObject(touch, "probe0x38", esp_err_to_name(touch_health.probe_38));
    cJSON_AddStringToObject(touch, "probe0x10", esp_err_to_name(touch_health.probe_10));
    cJSON_AddStringToObject(touch, "probe0x18", esp_err_to_name(touch_health.probe_18));
    cJSON_AddStringToObject(touch, "probe0x58", esp_err_to_name(touch_health.probe_58));
    cJSON_AddStringToObject(touch, "probe0x1a", esp_err_to_name(touch_health.probe_1a));
    cJSON_AddNumberToObject(touch, "samples", touch_health.samples);
    cJSON_AddNumberToObject(touch, "contacts", touch_health.contacts);
    cJSON_AddNumberToObject(touch, "panelX", touch_health.panel_x);
    cJSON_AddNumberToObject(touch, "panelY", touch_health.panel_y);
    cJSON_AddNumberToObject(touch, "uiX", touch_health.ui_x);
    cJSON_AddNumberToObject(touch, "uiY", touch_health.ui_y);
    cJSON_AddNumberToObject(touch, "pointerAgeMs", touch_health.pointer_age_ms);
    cJSON_AddNumberToObject(touch, "staleEvents", touch_health.stale_events);
    cJSON_AddNumberToObject(touch, "pollErrors", touch_health.poll_errors);
    cJSON_AddNumberToObject(touch, "consecutiveErrors", touch_health.consecutive_errors);
    cJSON_AddNumberToObject(touch, "testScore", state ? state->touch_test.score : 0);
  }
  cJSON_AddStringToObject(runtime, "screenPage", state ? state->screen_page : "");
  cJSON_AddStringToObject(runtime, "agentState", state ? state->current_state : "");
  unsigned int retained_session_count = 0;
  unsigned long long now_ms = (unsigned long long) esp_timer_get_time() / 1000ULL;
  if (state) {
    for (unsigned int i = 0; i < state->session_queue_count; i += 1) {
      if (state->session_queue[i].terminal_until_ms > now_ms) retained_session_count += 1;
    }
  }
  cJSON_AddNumberToObject(
    runtime,
    "sessionQueueCount",
    state ? state->session_queue_count : 0
  );
  cJSON_AddNumberToObject(runtime, "retainedSessionCount", retained_session_count);
  cJSON_AddStringToObject(runtime, "currentSessionId", state ? state->current_session_id : "");
  cJSON *session_queue_ids = cJSON_CreateArray();
  if (session_queue_ids) {
    if (state) {
      for (unsigned int i = 0; i < state->session_queue_count; i += 1) {
        cJSON *session_id = cJSON_CreateString(state->session_queue[i].id);
        if (session_id) cJSON_AddItemToArray(session_queue_ids, session_id);
      }
    }
    cJSON_AddItemToObject(runtime, "sessionQueueIds", session_queue_ids);
  }
  cJSON_AddBoolToObject(runtime, "audioReady", pet_p4_audio_ready());
  cJSON_AddBoolToObject(runtime, "audioPlaybackReady", pet_p4_audio_playback_ready());
  cJSON_AddBoolToObject(runtime, "audioPlaybackActive", pet_p4_audio_playback_active());
  cJSON_AddBoolToObject(runtime, "miniappActive", pet_p4_miniapp_active());
  cJSON_AddStringToObject(runtime, "firmware", app ? app->version : "");
#if PET_P4_OTA_METADATA_CACHED
  cJSON_AddBoolToObject(runtime,"imageStateCached",true);
#endif
  cJSON_AddStringToObject(runtime, "buildId", PET_P4_BUILD_ID);
  cJSON_AddStringToObject(runtime, "gitSha", PET_P4_BUILD_GIT_SHA);
  cJSON_AddBoolToObject(runtime, "buildDirty", PET_P4_BUILD_DIRTY != 0);
  cJSON_AddNumberToObject(runtime, "protocolSchema", PET_P4_PROTOCOL_SCHEMA);
  cJSON_AddStringToObject(runtime, "projectName", app ? app->project_name : "");
  cJSON_AddStringToObject(runtime, "idfVersion", esp_get_idf_version());
  esp_chip_info_t chip_info;
  esp_chip_info(&chip_info);
  cJSON_AddNumberToObject(runtime, "chipRevision", chip_info.revision);
  cJSON_AddStringToObject(runtime, "runningPartition", running ? running->label : "");
  cJSON_AddStringToObject(
    runtime,
    "imageState",
    image_state_err == ESP_OK ? ota_state_name(image_state) : "unavailable"
  );
  cJSON_AddBoolToObject(runtime, "rebootCheckpointFailed", pet_restart_failed());
  cJSON_AddBoolToObject(runtime, "rebootPending", g_reboot_at_ms != 0);
#if PET_P4_GAP_PEAK_HOLDER
  {
    const pet_worker_locked_peak_t *w=pet_p4_worker_locked_peak();
    cJSON *locked=cJSON_AddObjectToObject(runtime,"workerLocked");
    if(locked){
      cJSON_AddNumberToObject(locked,"maxUs",w->max_us);cJSON_AddNumberToObject(locked,"topicHash",w->max_topic_hash);
      cJSON_AddNumberToObject(locked,"atUs",(double)w->max_at_us);cJSON_AddNumberToObject(locked,"spans",w->spans);
      cJSON_AddNumberToObject(locked,"overBudgetSpans",w->over_budget_spans);cJSON_AddNumberToObject(locked,"budgetUs",PET_WORKER_LOCKED_BUDGET_US);
    }
  }
#endif
  cJSON_AddItemToObject(payload, "runtime", runtime);

  add_widget_data_snapshot(payload);
  return prepare_topic("diagnostics/status", payload);
}

#if PET_P4_SYSTEM_WIFI
__attribute__((optimize("Oz")))
cJSON *pet_p4_diagnostics_lan_snapshot(const pet_p4_runtime_state_t *state) {
  cJSON *payload = cJSON_CreateObject();
  if (!payload) return NULL;
  cJSON *runtime = cJSON_AddObjectToObject(payload, "runtime");
  cJSON *memory = cJSON_AddObjectToObject(payload, "memory");
  cJSON *audio = cJSON_AddObjectToObject(payload, "audio");
  if (!runtime || !memory || !audio) {
    cJSON_Delete(payload);
    return NULL;
  }
  const esp_app_desc_t *app = esp_app_get_description();
  const esp_partition_t *running = esp_ota_get_running_partition();
  cJSON_AddBoolToObject(payload, "ok", true);
  cJSON_AddStringToObject(payload, "boardDeviceId", state->board_device_id);
  cJSON_AddStringToObject(payload, "bootId", pet_p4_boot_identity());
  cJSON_AddStringToObject(runtime, "currentSessionAgent", state->current_session_agent);
  cJSON_AddNumberToObject(payload, "bootCount", g_boot_record.boot_count);
  cJSON_AddNumberToObject(payload, "faultResetCount", g_boot_record.fault_reset_count);
  cJSON_AddStringToObject(payload, "lastResetReason", reset_reason_name((esp_reset_reason_t)g_boot_record.last_reset_reason));
  cJSON_AddBoolToObject(payload, "lastResetWasFault", reset_reason_is_fault((esp_reset_reason_t)g_boot_record.last_reset_reason));
  cJSON_AddNumberToObject(payload, "lastResetRawReasonCpu0", g_raw_reset_reason[0]);
  cJSON_AddNumberToObject(payload, "lastResetRawReasonCpu1", g_raw_reset_reason[1]);
  add_retained_reset_details(payload);
  cJSON_AddNumberToObject(runtime, "uptimeMs", esp_timer_get_time() / 1000ULL);
  add_lcd_scanout(runtime);
  cJSON_AddNumberToObject(runtime, "protocolSchema", PET_P4_PROTOCOL_SCHEMA);
  cJSON_AddStringToObject(runtime, "firmware", app ? app->version : "");
  cJSON_AddStringToObject(runtime, "runningPartition", running ? running->label : "");
  cJSON_AddStringToObject(runtime, "buildId", PET_P4_BUILD_ID);
  cJSON_AddStringToObject(runtime, "screenPage", state->screen_page);
  cJSON_AddBoolToObject(runtime, "touchReady", pet_p4_touch_ready());
  cJSON_AddNumberToObject(memory, "freeHeapBytes", esp_get_free_heap_size());
  cJSON_AddNumberToObject(memory, "minimumFreeHeapBytes", esp_get_minimum_free_heap_size());
  cJSON_AddNumberToObject(memory, "freePsramBytes", heap_caps_get_free_size(MALLOC_CAP_SPIRAM));
  cJSON_AddNumberToObject(memory, "minimumFreePsramBytes", heap_caps_get_minimum_free_size(MALLOC_CAP_SPIRAM));
  cJSON_AddBoolToObject(audio, "playbackReady", pet_p4_audio_playback_ready());
  cJSON_AddBoolToObject(audio, "playbackActive", pet_p4_audio_playback_active());
  cJSON_AddBoolToObject(audio, "musicActive", pet_p4_audio_music_active());
  cJSON_AddBoolToObject(audio, "conversationActive", pet_p4_audio_conversation_active());
  pet_p4_audio_add_completion_counters(audio);
  add_widget_data_snapshot(payload);
  return payload;
}
#endif

static void send_action(
  const cJSON *request,
  pet_p4_send_line_fn send_line,
  void *ctx,
  const char *action,
  bool ok,
  const char *message
) {
  cJSON *payload = cJSON_CreateObject();
  if (!payload) return;
  add_request_id(payload, request);
  cJSON_AddStringToObject(payload, "action", action);
  cJSON_AddBoolToObject(payload, "ok", ok);
  cJSON_AddStringToObject(payload, "message", message ? message : "");
  cJSON_AddBoolToObject(payload, "preservedAppearanceAssets", true);
  send_topic(send_line, ctx, "diagnostics/action", payload);
}

esp_err_t pet_p4_diagnostics_init(void) {
  g_raw_reset_reason[0] = (uint32_t)esp_rom_get_reset_reason(0);
  g_raw_reset_reason[1] = (uint32_t)esp_rom_get_reset_reason(1);
  nvs_handle_t handle;
  size_t size = sizeof(g_boot_record);
  if (!g_diagnostics_mutex) g_diagnostics_mutex = xSemaphoreCreateMutex();
  if (!g_diagnostics_mutex) return ESP_ERR_NO_MEM;
  pet_p4_diagnostics_storage_refresh();
  memset(&g_boot_record, 0, sizeof(g_boot_record));
  g_boot_record.version = PET_P4_DIAGNOSTICS_VERSION;

  esp_err_t err = nvs_open(PET_P4_DIAGNOSTICS_NVS_NAMESPACE, NVS_READWRITE, &handle);
  if (err != ESP_OK) return err;
  pet_p4_boot_record_t stored;
  memset(&stored, 0, sizeof(stored));
  err = nvs_get_blob(handle, PET_P4_DIAGNOSTICS_NVS_KEY, &stored, &size);
  if (err == ESP_OK && size == sizeof(stored) && stored.version == PET_P4_DIAGNOSTICS_VERSION) {
    g_boot_record = stored;
  } else if (err != ESP_ERR_NVS_NOT_FOUND) {
    memset(&g_boot_record, 0, sizeof(g_boot_record));
    g_boot_record.version = PET_P4_DIAGNOSTICS_VERSION;
    (void) nvs_erase_key(handle, PET_P4_DIAGNOSTICS_NVS_KEY);
  }

  esp_reset_reason_t reason = esp_reset_reason();
  g_boot_record.boot_count += 1;
  if (reset_reason_is_fault(reason)) g_boot_record.fault_reset_count += 1;
  g_boot_record.last_reset_reason = (uint32_t) reason;
  err = nvs_set_blob(handle, PET_P4_DIAGNOSTICS_NVS_KEY, &g_boot_record, sizeof(g_boot_record));
  if (err == ESP_OK) err = nvs_commit(handle);
  nvs_close(handle);
  return err;
}

static bool schedule_reboot_locked(const pet_p4_runtime_state_t *state) {
  if (pet_p4_ota_active() || (state && state->asset_transfer_active)) return false;
  if (!g_reboot_at_ms) {
    atomic_store_explicit(&g_reboot_pending, true, memory_order_release);
    g_reboot_at_ms = (unsigned long long)(esp_timer_get_time() / 1000ULL)
      + PET_P4_DIAGNOSTICS_REBOOT_DELAY_MS;
  }
  return true;
}

bool pet_p4_diagnostics_schedule_reboot(const pet_p4_runtime_state_t *state) {
  if (!g_diagnostics_mutex || xSemaphoreTake(g_diagnostics_mutex, portMAX_DELAY) != pdTRUE)
    return false;
  const bool accepted = schedule_reboot_locked(state);
  xSemaphoreGive(g_diagnostics_mutex);
  return accepted;
}

bool pet_p4_diagnostics_handle_topic_with_reply(
  const char *topic,
  const cJSON *payload,
  pet_p4_runtime_state_t *state,
  pet_p4_send_line_fn send_line,
  void *ctx,
  pet_p4_query_reply_t *reply
) {
  if (!topic || !payload || (reply && reply->line)) return false;
  bool handled = true;
  if (!g_diagnostics_mutex
      || xSemaphoreTake(g_diagnostics_mutex, portMAX_DELAY) != pdTRUE) {
    return false;
  }
  if (strcmp(topic, "diagnostics/query") == 0) {
    if (reply) reply->diagnostic_query = true;
    char *line = NULL;
    bool audio_only=cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload,"audioOnly"));
    if (state && (audio_only || cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload, "followOnly")) ||
                  cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload, "pageOnly")))) {
      // Small read-only receipt. Do not scan storage or build full diagnostics on every switch.
      cJSON *proof = cJSON_CreateObject();
      cJSON *runtime = proof ? cJSON_AddObjectToObject(proof, "runtime") : NULL;
      if (runtime) {
        add_request_id(proof, payload);
        cJSON_AddStringToObject(proof, "boardDeviceId", state->board_device_id);
        cJSON_AddStringToObject(proof, "bootId", pet_p4_boot_identity());
        if (audio_only) {
          cJSON_AddBoolToObject(runtime,"audioPlaybackActive",pet_p4_audio_playback_active());
          pet_p4_media_add_resources(runtime);
          if (cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload, "sleepScheduleOnly")))
            pet_p4_sleep_schedule_probe(runtime, state, send_line, ctx);
        } else {
          cJSON_AddStringToObject(runtime, "currentSessionAgent", state->current_session_agent);
          cJSON_AddStringToObject(runtime, "screenPage", state->screen_page);
        }
        cJSON_AddBoolToObject(proof, "ok", true);
        line = prepare_topic("diagnostics/status", proof);
      } else cJSON_Delete(proof);
    } else line = prepare_status(payload, state);
    /* No mutable state or diagnostics lock escapes with this serialization.
     * Allocation failure preserves old no-response semantics, never retries. */
    xSemaphoreGive(g_diagnostics_mutex);
    if (reply && PET_P4_QUERY_REPLY_DEFERRED) reply->line = line;
    else {
      if (line && send_line) send_line(line, ctx);
      cJSON_free(line);
    }
    return true;
  } else if (strcmp(topic, "diagnostics/touch-test") == 0) {
    const cJSON *op = cJSON_GetObjectItemCaseSensitive(payload, "action");
    bool start = cJSON_IsString(op) && !strcmp(op->valuestring, "start");
    bool stop = cJSON_IsString(op) && !strcmp(op->valuestring, "stop");
    bool available = state && !pet_p4_ota_active() && !state->asset_transfer_active
      && (!state->conversation_state[0] || !strcmp(state->conversation_state, "ended"))
      && pet_p4_touch_ready();
    if (stop && state) {
      if (!strcmp(state->screen_page, "touch_test")) snprintf(state->screen_page, sizeof(state->screen_page), "main");
      state->touch_test_until_ms = 0;
      memset(&state->touch_test, 0, sizeof(state->touch_test));
      send_action(payload, send_line, ctx, "touch-test", true, "touch test stopped");
    } else if (start && available) {
      uint64_t now = esp_timer_get_time() / 1000ULL;
      pet_p4_slice_start(&state->touch_test, now);
      state->touch_test_until_ms = now + 120000;
      snprintf(state->screen_page, sizeof(state->screen_page), "touch_test");
      send_action(payload, send_line, ctx, "touch-test", true, "native touch test started (120s)");
    } else send_action(payload, send_line, ctx, "touch-test", false,
      start ? "touch unavailable or device busy; no test started" : "expected start or stop");
  } else if (strcmp(topic, "system/reset-inputs") == 0) {
    esp_err_t err = pet_p4_input_reset_config();
    send_action(
      payload,
      send_line,
      ctx,
      "reset-inputs",
      err == ESP_OK,
      err == ESP_OK ? "input bindings restored to safe defaults" : esp_err_to_name(err)
    );
#if BSP_LCD_PANEL_AUTO
  } else if (strcmp(topic, "system/prepare-display-flash") == 0) {
    const cJSON *target = cJSON_GetObjectItemCaseSensitive(payload, "boardDeviceId");
    esp_err_t err = ESP_ERR_INVALID_STATE;
    if (state && cJSON_IsString(target) && !strcmp(target->valuestring, state->board_device_id)
        && pet_p4_lcd_panel_model() == PET_LCD_PANEL_NV3049 && !g_reboot_at_ms
        && schedule_reboot_locked(state)) {
      // If the flasher exits without entering ROM, restore the application display.
      g_reboot_at_ms = esp_timer_get_time() / 1000ULL + 15000;
      err = pet_p4_lcd_sleep_for_flash();
    }
    send_action(payload, send_line, ctx, "prepare-display-flash", err == ESP_OK,
                err == ESP_OK ? "panel sleep confirmed" : esp_err_to_name(err));
  } else if (strcmp(topic, "system/lcd-profile") == 0) {
    const cJSON *profile = cJSON_GetObjectItemCaseSensitive(payload, "profile");
    const char *name = cJSON_IsString(profile) ? profile->valuestring : "";
    const bool nv3049 = strcmp(name, "nv3049") == 0;
    const bool st7102 = strcmp(name, "st7102") == 0;
    if (!st7102 && !nv3049 && strcmp(name, "auto") != 0) {
      send_action(payload, send_line, ctx, "lcd-profile", false, "expected auto, st7102 or nv3049");
    } else if (pet_p4_ota_active() || (state && state->asset_transfer_active)) {
      send_action(payload, send_line, ctx, "lcd-profile", false, "device transfer is active");
    } else {
      esp_err_t err = pet_p4_lcd_save_profile(st7102 ? PET_LCD_PROFILE_ST7102 : nv3049 ? PET_LCD_PROFILE_NV3049 : PET_LCD_PROFILE_AUTO);
      send_action(payload, send_line, ctx, "lcd-profile", err == ESP_OK,
        err == ESP_OK ? "LCD profile saved; reboot to apply" : esp_err_to_name(err));
    }
#endif
  } else if (strcmp(topic, "system/reboot") == 0) {
    const bool accepted = schedule_reboot_locked(state);
    send_action(payload, send_line, ctx, "reboot", accepted, accepted
      ? "device reboot scheduled" : "device transfer is active; reboot was not scheduled");
  } else {
    handled = false;
  }
  xSemaphoreGive(g_diagnostics_mutex);
  return handled;
}

bool pet_p4_diagnostics_handle_topic(
  const char *topic, const cJSON *payload, pet_p4_runtime_state_t *state,
  pet_p4_send_line_fn send_line, void *ctx
) {
  return pet_p4_diagnostics_handle_topic_with_reply(topic, payload, state,
    send_line, ctx, NULL);
}

void pet_p4_diagnostics_process(
  unsigned long long now_ms,
  const pet_p4_runtime_state_t *state
) {
  bool restart = false;
  if (!g_diagnostics_mutex
      || xSemaphoreTake(g_diagnostics_mutex, portMAX_DELAY) != pdTRUE) {
    return;
  }
  if (g_reboot_at_ms && now_ms >= g_reboot_at_ms) {
    g_reboot_at_ms = 0;
    restart = true;
  }
  xSemaphoreGive(g_diagnostics_mutex);
  if (!restart) return;
  bool busy=pet_p4_ota_active() || (state && state->asset_transfer_active);
  pet_restart_result_t checkpoint=busy?PET_RESTART_WAIT:pet_restart_diagnostic_poll();
  if(checkpoint==PET_RESTART_ERROR){
    atomic_store_explicit(&g_reboot_pending,false,memory_order_release);
    return;
  }
  if (checkpoint!=PET_RESTART_READY
#if PET_P4_SYSTEM_WIFI
      || !pet_device_wifi_prepare_reboot()
#endif
      ) {
    if (xSemaphoreTake(g_diagnostics_mutex, portMAX_DELAY) == pdTRUE) {
      g_reboot_at_ms = now_ms + PET_P4_DIAGNOSTICS_REBOOT_DELAY_MS;
      xSemaphoreGive(g_diagnostics_mutex);
    }
    return;
  }
  esp_restart();
}

bool pet_p4_diagnostics_reboot_pending(void) {
  return atomic_load_explicit(&g_reboot_pending, memory_order_acquire);
}
