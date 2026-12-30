#include "pet_p4_wasm_trial.h"
#include "pet_p4_audio_patch.h"
#include "pet_p4_audio.h"
#include "pet_p4_ptt_transport.h"
#include "pet_p4_conversation_video.h"
#include "pet_p4_conversation.h"
#if PET_P4_SYSTEM_WIFI
#include "pet_p4_lan.h"
#include "pet_p4_component_av.h"
#endif
#include "pet_p4_wdt_deadlock.h"
#include "pet_p4_audio_volume.h"
#include "pet_p4_fs_activity.h"
#include "pet_p4_instrument_core.h"
#include "pet_p4_audio_frontend.h"
#include "pet_p4_system_cues.h"
#include "pet_p4_completion_cue_guard.h"
#include "pet_p4_component_features.h"
#include "pet_p4_media_codec.h"

#include <stdatomic.h>
#include <stdio.h>
#include <string.h>

#include "bsp/esp-bsp.h"
#include "cJSON.h"
#include "driver/i2c_master.h"
#include "esp_codec_dev.h"
#include "esp_app_desc.h"
#include "esp_heap_caps.h"
#include "esp_log.h"
#include "esp_timer.h"
#include "esp_random.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "pet_p4_resources_device.h"
#include "mbedtls/base64.h"
#if PET_P4_SYSTEM_WIFI
#include "mbedtls/platform_util.h"
#endif

#include "pet_p4_behavior.h"

#define PET_P4_AUDIO_FRAME_BYTES \
  (PET_P4_AUDIO_SAMPLE_RATE * PET_P4_AUDIO_CHANNELS * (PET_P4_AUDIO_BITS_PER_SAMPLE / 8) \
   * PET_P4_AUDIO_FRAME_MS / 1000)
#define PET_P4_AUDIO_MAX_CAPTURE_MS 30000ULL
#define PET_P4_ES7210_I2C_ADDRESS 0x40
#define PET_P4_ES8311_I2C_ADDRESS 0x18
/* Largest streaming write is 1920 bytes (20 ms at 48 kHz mono).
 * A 2 KiB scratch buffer keeps that cadence unchanged and leaves 2 KiB more
 * stack for codec/status calls; standalone WAV cancellation is checked sooner. */
#define PET_P4_AUDIO_PLAYBACK_BUFFER_BYTES 2048
_Static_assert(PET_P4_AUDIO_PLAYBACK_BUFFER_BYTES >= 1920, "music write scratch capacity");
#define PET_P4_AUDIO_PLAYBACK_MAX_PCM_BYTES (1024 * 1024)
/* Codec's documented full-scale output: 100 = 0 dB (60 was -20 dB). */
#define PET_P4_AUDIO_PLAYBACK_VOLUME 100

typedef struct {
  char family[PET_P4_ASSET_FAMILY_MAX];
  char logical_path[PET_P4_ASSET_PATH_MAX];
  bool audio_custom;
  bool completion_guarded;
  unsigned int generation;
} pet_p4_audio_playback_request_t;

static const char *TAG = "pet-p4-audio";
static esp_codec_dev_handle_t g_microphone;
static esp_codec_dev_handle_t g_speaker;
static TaskHandle_t g_audio_task;
static TaskHandle_t g_playback_task;
static QueueHandle_t g_playback_queue;
static SemaphoreHandle_t g_stream_lock;
/* Lock order: stream -> ingress. Ingress never waits on codec, TX, or stream.
 * It serializes producers with begin/flush; the consumer retains its existing
 * acquire/release SPSC ring and physical codec ownership under stream. */
static SemaphoreHandle_t g_stream_ingress_lock;
static pet_p4_send_line_fn g_send_line;
static void *g_send_ctx;
static portMUX_TYPE g_send_lock = portMUX_INITIALIZER_UNLOCKED;

#define PET_USB_CAPTURE_TX_DEPTH 24
typedef struct {
  char *line;
  pet_p4_send_line_fn send;
  void *context;
} pet_usb_capture_tx_frame_t;
static QueueHandle_t g_usb_capture_tx_queue;
static atomic_uint g_usb_capture_tx_pending;

static void usb_capture_tx_task(void *context) {
  (void)context;
  pet_usb_capture_tx_frame_t frame;
  while (xQueueReceive(g_usb_capture_tx_queue, &frame, portMAX_DELAY) == pdTRUE) {
    frame.send(frame.line, frame.context);
    cJSON_free(frame.line);
    atomic_fetch_sub(&g_usb_capture_tx_pending, 1);
  }
  vTaskDelete(NULL);
}

static void usb_capture_tx_init(void) {
  g_usb_capture_tx_queue = xQueueCreate(PET_USB_CAPTURE_TX_DEPTH, sizeof(pet_usb_capture_tx_frame_t));
  if (g_usb_capture_tx_queue && xTaskCreatePinnedToCore(usb_capture_tx_task, "pet_usb_audio_tx",
      4096, NULL, 17, NULL, 0) != pdPASS) {
    vQueueDelete(g_usb_capture_tx_queue);
    g_usb_capture_tx_queue = NULL;
  }
}

void pet_p4_audio_set_transport(pet_p4_send_line_fn send_line, void *ctx) {
  if (!send_line) return;
  portENTER_CRITICAL(&g_send_lock);
  g_send_line = send_line; g_send_ctx = ctx;
  portEXIT_CRITICAL(&g_send_lock);
}
static char g_board_device_id[PET_P4_DEVICE_ID_MAX];
static const char *g_microphone_codec = "unavailable";
static atomic_bool g_ready;
static atomic_bool g_enabled;
static atomic_bool g_capture_requested;
static atomic_bool g_capture_active;
#if PET_P4_CONVERSATION_VIDEO
static atomic_bool g_ptt_pcm_ready;
#endif
static atomic_bool g_capture_session_queue_empty;
static atomic_bool g_playback_ready;
static atomic_bool g_playback_active;
static atomic_uint g_session_sequence;
static atomic_uint g_playback_generation;
static pet_p4_behavior_t g_playback_behavior;
static char g_playback_family[PET_P4_ASSET_FAMILY_MAX];
static unsigned int g_playback_asset_revision;
static char g_playback_session_key[PET_P4_SESSION_QUEUE_ID_MAX];
static unsigned long long g_playback_session_revision;

/* Status cues only. The protocol owner publishes defer BEFORE claim/IO
 * admission, and clears it only after known owner/operation retirement.
 * Lock order: state owner -> cue admission mux -> resource broker mux.
 * No filesystem, codec, queue wait or DSP runs under this mux. */
static portMUX_TYPE g_status_cue_mux = portMUX_INITIALIZER_UNLOCKED;
static atomic_bool g_status_cue_deferred;
static atomic_bool g_status_cue_recheck;
static atomic_uint g_status_cue_generation, g_status_cue_started_generation;
#ifdef ESP_PLATFORM
#include "esp_attr.h"
#elif !defined(EXT_RAM_BSS_ATTR)
#define EXT_RAM_BSS_ATTR
#endif
static EXT_RAM_BSS_ATTR pet_completion_cue_guard_t g_completion_cues;
static atomic_uint g_completion_cue_queued, g_completion_cue_started, g_completion_cue_suppressed;
void pet_p4_audio_status_cues_defer(bool busy) {
  portENTER_CRITICAL(&g_status_cue_mux);
  bool previous=atomic_exchange_explicit(&g_status_cue_deferred,busy,memory_order_acq_rel);
  if(busy||previous)atomic_store_explicit(&g_status_cue_recheck,true,memory_order_release);
  portEXIT_CRITICAL(&g_status_cue_mux);
}
static bool status_cue_deferred(void) {
  return atomic_load_explicit(&g_status_cue_deferred,memory_order_acquire);
}
static pet_resource_result_t status_cue_realtime_begin(pet_resource_realtime_t *ticket, const pet_p4_audio_playback_request_t *request) {
  portENTER_CRITICAL(&g_status_cue_mux);
  pet_resource_result_t result;
  bool guarded=request&&request->completion_guarded;
  if(guarded&&!pet_completion_pending(&g_completion_cues,request->generation)) {
    result=PET_RESOURCE_PROTECTED;
  } else if(atomic_load_explicit(&g_status_cue_deferred,memory_order_acquire)) {
    if(guarded)pet_completion_cancel(&g_completion_cues,request->generation);
    atomic_store_explicit(&g_status_cue_recheck,true,memory_order_release);
    result=PET_RESOURCE_PROTECTED;
  } else {
    result=pet_resources_device_realtime_begin(ticket);
    if(guarded) {
      if(result==PET_RESOURCE_OK) {
        if(pet_completion_started(&g_completion_cues,request->generation))atomic_fetch_add(&g_completion_cue_started,1U);
        else result=PET_RESOURCE_PROTECTED;
      } else {
        pet_completion_cancel(&g_completion_cues,request->generation);
        atomic_store_explicit(&g_status_cue_recheck,true,memory_order_release);
      }
    }
  }
  if (result == PET_RESOURCE_OK && request
      && request->generation == atomic_load(&g_status_cue_generation)) {
    atomic_store(&g_status_cue_started_generation, request->generation);
  }
  portEXIT_CRITICAL(&g_status_cue_mux);
  return result;
}
static void completion_cue_cancel_pending(const pet_p4_audio_playback_request_t *request, bool retry) {
  if(!request->completion_guarded)return;
  portENTER_CRITICAL(&g_status_cue_mux);
  if(pet_completion_cancel(&g_completion_cues,request->generation)&&retry)
    atomic_store_explicit(&g_status_cue_recheck,true,memory_order_release);
  portEXIT_CRITICAL(&g_status_cue_mux);
}
static bool status_cue_enqueue(const pet_p4_audio_playback_request_t *request) {
  if(status_cue_deferred()) {
    atomic_store_explicit(&g_status_cue_recheck,true,memory_order_release);
    return false;
  }
  /* A concurrent defer can leave private queue metadata, never a new realtime
   * grant: the consumer's admission is serialized with defer publication. */
  return xQueueOverwrite(g_playback_queue,request)==pdPASS;
}

/* ---- 实时对话：持续采集 + 流式播放 ---- */
#define PET_P4_AUDIO_STREAM_RING_BYTES (96 * 1024)  /* 3 s @ 16 kHz s16 mono */
#define PET_P4_AUDIO_STREAM_START_BYTES 6400          /* 200 ms 起播水位 */
#define PET_P4_AUDIO_STREAM_WRITE_BYTES 640           /* 20 ms; AEC reference follows codec cadence */
#define PET_P4_AUDIO_WIFI_START_BYTES (22 * PET_P4_AUDIO_STREAM_WRITE_BYTES)
#define PET_P4_AUDIO_WIFI_MAX_BYTES (50 * PET_P4_AUDIO_STREAM_WRITE_BYTES)
#define PET_P4_AUDIO_HALF_DUPLEX_TAIL_MS 250ULL
static atomic_bool g_conversation;
static atomic_bool g_conversation_half_duplex;
static atomic_bool g_conversation_starting;
static portMUX_TYPE g_conversation_lock = portMUX_INITIALIZER_UNLOCKED;
static char g_conversation_session[64];
static char g_capture_owner[64];
typedef struct {
  char agent[PET_P4_AGENT_MAX];
  char id[PET_P4_SESSION_QUEUE_ID_MAX];
  uint32_t hold_id;
} voice_selection_t;
static voice_selection_t g_capture_selection;
#if PET_P4_SYSTEM_WIFI
/* Published under g_stream_lock. The atomic owner also permits the worker
 * to identify a revoked LAN capture without taking the codec mutex. */
static atomic_uint g_wifi_audio_owner;
static atomic_bool g_wifi_audio_fault;
static pet_p4_audio_wifi_session_t g_wifi_audio_generation;
static SemaphoreHandle_t g_wifi_audio_tap_lock;
static pet_p4_audio_wifi_capture_fn g_wifi_audio_tap;
static void *g_wifi_audio_ctx;
static uint32_t g_wifi_audio_turn;
static atomic_uint g_wifi_audio_drained_turn;
static unsigned g_wifi_audio_drain_writes;
static bool g_wifi_audio_play_open;
static const char wifi_capture_label[] = "\001wifi-rtc";
static bool g_wifi_audio_ptt;
static const char wifi_ptt_label[] = "\001wifi-ptt";
static void audio_stream_flush_locked(void);
_Static_assert(PET_P4_AUDIO_FRAME_BYTES == PET_P4_AUDIO_WIFI_FRAME_BYTES, "Wi-Fi audio frame size");
#endif

/* Pending requests and physical workers own different exact reservations.
 * Stop may release a pending request, never the worker's in-flight ticket.
 * Lock order: stream mutex -> capture resource mux -> resource broker mux. */
static portMUX_TYPE g_capture_resource_lock = portMUX_INITIALIZER_UNLOCKED;
static pet_resource_realtime_t g_capture_pending;
static uint64_t g_capture_request_serial;
static pet_resource_realtime_t g_stream_realtime, g_music_realtime, g_conversation_realtime;
#define PET_AUDIO_REALTIME_SCOPE(name) \
  pet_resource_realtime_t name __attribute__((cleanup(pet_resources_device_realtime_end))) = {0}
static void capture_request_cancel(void) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  atomic_store_explicit(&g_capture_requested, false, memory_order_release);
  g_capture_request_serial = 0;
  pet_resources_device_realtime_end(&g_capture_pending);
  portEXIT_CRITICAL(&g_capture_resource_lock);
}
static uint32_t g_capture_feedback_token;
/* A released button can still own a physical read and its final USB packet.
 * Keep that ownership separate from a newly queued recording. */
static bool g_button_capture_pending, g_button_capture_running;
static atomic_bool g_button_capture_cancelled;
static portMUX_TYPE g_voice_meter_lock = portMUX_INITIALIZER_UNLOCKED;
static pet_voice_meter_t g_voice_meter;

static bool capture_request_publish(pet_resource_realtime_t *reservation,
    bool queue_empty, const char *owner, uint32_t feedback_token, const voice_selection_t *selection) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  bool expected = false;
  bool admitted = reservation->serial && !g_capture_pending.serial
    && (!selection || (!atomic_load(&g_conversation) && !atomic_load(&g_conversation_starting)))
    && atomic_compare_exchange_strong_explicit(&g_capture_requested, &expected, true,
      memory_order_acq_rel, memory_order_acquire);
  if (admitted) {
    g_capture_pending = *reservation;
    g_capture_request_serial = reservation->serial;
    memset(reservation, 0, sizeof(*reservation));
    atomic_store_explicit(&g_capture_session_queue_empty, queue_empty, memory_order_release);
    memcpy(g_capture_owner, owner, strlen(owner) + 1);
    g_capture_selection = selection ? *selection : (voice_selection_t){0};
    g_button_capture_pending = selection != NULL;
    g_capture_feedback_token = feedback_token;
  }
  portEXIT_CRITICAL(&g_capture_resource_lock);
  return admitted;
}
static bool capture_worker_take(pet_resource_realtime_t *reservation, bool *queue_empty,
    char *owner, uint32_t *feedback_token, voice_selection_t *selection) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  *reservation = g_capture_pending;
  memset(&g_capture_pending, 0, sizeof(g_capture_pending));
  bool run = reservation->serial && reservation->serial == g_capture_request_serial
    && atomic_load_explicit(&g_capture_requested, memory_order_acquire)
    && atomic_load_explicit(&g_enabled, memory_order_acquire);
  if (run) {
    g_button_capture_running = g_button_capture_pending;
    atomic_store(&g_button_capture_cancelled, false);
    atomic_store_explicit(&g_capture_active, true, memory_order_release);
    if (queue_empty) *queue_empty = atomic_load_explicit(&g_capture_session_queue_empty, memory_order_acquire);
    /* The admitted request owns this label even if stop/start or conversation
     * replaces the global owner before this worker publishes its begin. */
    if (selection) *selection = g_capture_selection;
    if (owner) memcpy(owner, g_capture_owner, sizeof(g_capture_owner));
    if (feedback_token) *feedback_token = g_capture_feedback_token;
  }
  portEXIT_CRITICAL(&g_capture_resource_lock);
  return run;
}
/* A stop/start can restore the bool before an old read returns. The exact
 * request serial, not that bool, owns every worker boundary and terminal error. */
static bool capture_worker_current(pet_resource_realtime_t reservation) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  bool current = reservation.serial && reservation.serial == g_capture_request_serial
    && atomic_load_explicit(&g_capture_requested, memory_order_acquire)
    && atomic_load_explicit(&g_enabled, memory_order_acquire);
  portEXIT_CRITICAL(&g_capture_resource_lock);
  return current;
}
static void capture_worker_cancel(pet_resource_realtime_t reservation) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  if (reservation.serial && reservation.serial == g_capture_request_serial) {
    atomic_store_explicit(&g_capture_requested, false, memory_order_release);
    g_capture_request_serial = 0;
  }
  portEXIT_CRITICAL(&g_capture_resource_lock);
}
static void capture_worker_done(void) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  g_button_capture_running = false;
  atomic_store_explicit(&g_capture_active, false, memory_order_release);
  if (!atomic_load_explicit(&g_capture_requested, memory_order_acquire))
    pet_resources_device_realtime_end(&g_capture_pending);
  portEXIT_CRITICAL(&g_capture_resource_lock);
}
/* Serialize both RTC start and stale RTC stop against button admission,
 * including microphone-only boards without a playback mutex. */
static bool conversation_claim_transition(void) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  bool admitted = !atomic_load(&g_conversation_starting) && !g_button_capture_running
    && !(g_button_capture_pending && atomic_load(&g_capture_requested));
  if (admitted) atomic_store(&g_conversation_starting, true);
  portEXIT_CRITICAL(&g_capture_resource_lock);
  return admitted;
}
static void conversation_session_copy(char session[64]) {
  portENTER_CRITICAL(&g_conversation_lock);
  memcpy(session, g_conversation_session, sizeof(g_conversation_session));
  portEXIT_CRITICAL(&g_conversation_lock);
}
static atomic_uint g_capture_tx_last_us, g_capture_tx_max_us;

void pet_p4_audio_feedback_sync(pet_p4_runtime_state_t *state, uint64_t now_ms) {
  if (!state->voice_feedback.token) return;
  if (!pet_p4_state_usb_client_connected(state, now_ms) || state->approval_active
      || state->asset_transfer_active || strcmp(state->screen_page, "main")
      || pet_p4_conversation_active(state) || pet_p4_audio_conversation_active()) {
    pet_p4_audio_capture_cancel_button();
    pet_voice_feedback_clear(&state->voice_feedback);
    return;
  }
  portENTER_CRITICAL(&g_voice_meter_lock);
  pet_voice_meter_t meter = g_voice_meter;
  portEXIT_CRITICAL(&g_voice_meter_lock);
  if (pet_voice_feedback_sync(&state->voice_feedback, &meter, now_ms))
    state->session_voice_active = false;
}
static void add_conversation_metadata(cJSON *payload) {
  char session[64];
  conversation_session_copy(session);
  cJSON_AddStringToObject(payload, "conversationSessionId", session);
  cJSON_AddBoolToObject(payload, "audioAecPreparing", atomic_load(&g_conversation_starting)
    || (pet_p4_audio_conversation_active() && !atomic_load(&g_conversation_half_duplex) && pet_p4_afe_preparing()));
  cJSON_AddStringToObject(payload, "aecReason", pet_p4_afe_failure());
  pet_p4_afe_metrics_t dsp = pet_p4_afe_metrics();
  cJSON_AddNumberToObject(payload, "dspFrames", dsp.frames);
  cJSON_AddNumberToObject(payload, "dspLastUs", dsp.last_us);
  cJSON_AddNumberToObject(payload, "dspMaxUs", dsp.max_us);
  cJSON_AddNumberToObject(payload, "dspP95Us", dsp.p95_us);
  cJSON_AddNumberToObject(payload, "dspP99Us", dsp.p99_us);
  cJSON_AddNumberToObject(payload, "dspWindowSamples", dsp.window_samples);
  cJSON_AddNumberToObject(payload, "dspOver20msFrames", dsp.over_20ms_frames);
  cJSON_AddNumberToObject(payload, "dspAecUs", dsp.aec_us);
  cJSON_AddNumberToObject(payload, "dspNsUs", dsp.ns_us);
  cJSON_AddNumberToObject(payload, "dspVadUs", dsp.vad_us);
  cJSON_AddNumberToObject(payload, "aecReferenceSamples", dsp.reference_samples);
  cJSON_AddNumberToObject(payload, "internalFreeBytes", heap_caps_get_free_size(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT));
  cJSON_AddNumberToObject(payload, "internalLargestBytes", heap_caps_get_largest_free_block(MALLOC_CAP_INTERNAL | MALLOC_CAP_8BIT));
  cJSON_AddBoolToObject(payload, "captureTxAsync", g_usb_capture_tx_queue != NULL);
  cJSON_AddNumberToObject(payload, "captureTxPending", atomic_load(&g_usb_capture_tx_pending));
  cJSON_AddNumberToObject(payload, "captureTxLastUs", atomic_load(&g_capture_tx_last_us));
  cJSON_AddNumberToObject(payload, "uartAudioFailures", pet_p4_audio_uart_failures());
  cJSON_AddNumberToObject(payload, "captureTxMaxUs", atomic_load(&g_capture_tx_max_us));
  if (g_audio_task) cJSON_AddNumberToObject(payload, "captureStackMinBytes", uxTaskGetStackHighWaterMark(g_audio_task));
}
static atomic_bool g_stream_active;
static atomic_bool g_stream_ended;
static atomic_bool g_stream_playing;
static atomic_uint g_stream_played_bytes;
static atomic_bool g_music;
static atomic_bool g_music_paused;
static atomic_bool g_music_pause_requested;
static atomic_uint g_music_volume = 65;
static int32_t g_music_gain = 0;

unsigned int pet_p4_audio_stream_played_bytes(void) { return atomic_load(&g_stream_played_bytes); }
bool pet_p4_audio_stream_playing(void) { return atomic_load(&g_stream_playing); }
static atomic_uint_least64_t g_stream_last_play_ms;
static atomic_size_t g_stream_head;   /* producer writes */
static atomic_size_t g_stream_tail;   /* consumer reads */
/* Prefer PSRAM on demand. A static internal ring starved boot tasks in 0.7.54. */
static uint8_t *g_stream_ring;
static char g_stream_session[64];
static atomic_uint g_diagnostic_sequence;
static atomic_uint g_stream_underruns;
#if PET_P4_CONVERSATION_VIDEO
static atomic_uint g_lifetime_underruns;
pet_rtc_audio_load_t pet_p4_audio_video_load(void) {
  pet_rtc_audio_load_t load;
  pet_p4_afe_video_load(&load.busy, &load.late);
  load.underruns = atomic_load_explicit(&g_lifetime_underruns, memory_order_relaxed);
  return load;
}
#endif
static atomic_size_t g_stream_received_bytes;

static bool conversation_mic_gain(bool duplex) {
  if (!g_microphone || strcmp(g_microphone_codec, "ES8311") != 0) return true;
  /* Leave speaker volume unchanged. Avoid ADC clipping at maximum playback;
   * restore the established 30 dB sensitivity for PTT/half-duplex. */
  int result = esp_codec_dev_set_in_gain(g_microphone, duplex ? 24.0f : 30.0f);
  if (result != ESP_OK) ESP_LOGW(TAG, "microphone mode gain failed: %d", result);
  return result == ESP_OK;
}

static bool stream_ring_ensure(void) {
  if (g_stream_ring) return true;
  g_stream_ring = (uint8_t *) heap_caps_calloc(
    1, PET_P4_AUDIO_STREAM_RING_BYTES, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT
  );
  if (!g_stream_ring) {
    ESP_LOGW(TAG, "stream ring PSRAM allocation failed; trying internal RAM");
    g_stream_ring = (uint8_t *) heap_caps_calloc(1, PET_P4_AUDIO_STREAM_RING_BYTES, MALLOC_CAP_8BIT);
  }
  if (!g_stream_ring) {
    ESP_LOGE(TAG, "stream ring allocation failed (%u bytes)", (unsigned int) PET_P4_AUDIO_STREAM_RING_BYTES);
  }
  return g_stream_ring != NULL;
}

static size_t stream_buffered(void) {
  size_t head = atomic_load_explicit(&g_stream_head, memory_order_acquire);
  size_t tail = atomic_load_explicit(&g_stream_tail, memory_order_acquire);
  return head >= tail ? head - tail : PET_P4_AUDIO_STREAM_RING_BYTES - tail + head;
}

static bool playback_gates_capture(uint64_t now_ms) {
  if (!atomic_load_explicit(&g_conversation, memory_order_acquire)
      || !atomic_load_explicit(&g_conversation_half_duplex, memory_order_acquire)) {
    return false;
  }
  if (atomic_load_explicit(&g_stream_playing, memory_order_acquire)
      || atomic_load_explicit(&g_playback_active, memory_order_acquire)) {
    return true;
  }
  uint64_t last = atomic_load_explicit(&g_stream_last_play_ms, memory_order_acquire);
  return last != 0 && now_ms - last < PET_P4_AUDIO_HALF_DUPLEX_TAIL_MS;
}

static uint64_t fnv1a64_update(uint64_t checksum, const uint8_t *data, size_t len) {
  for (size_t i = 0; i < len; i += 1) {
    checksum ^= data[i];
    checksum *= 0x00000100000001b3ULL;
  }
  return checksum;
}

static bool send_topic_to_transport(const char *topic, cJSON *payload, bool live_capture) {
  cJSON *root = cJSON_CreateObject();
  char *line;
  if (!root || !payload) {
    cJSON_Delete(root);
    cJSON_Delete(payload);
    return false;
  }
  if (!cJSON_GetObjectItemCaseSensitive(payload, "boardDeviceId"))
    cJSON_AddStringToObject(payload, "boardDeviceId", g_board_device_id);
  cJSON_AddStringToObject(root, "topic", topic);
  cJSON_AddItemToObject(root, "payload", payload);
  line = cJSON_PrintUnformatted(root);
  portENTER_CRITICAL(&g_send_lock);
  pet_p4_send_line_fn send_line = g_send_line;
  void *ctx = g_send_ctx;
  portEXIT_CRITICAL(&g_send_lock);
  const bool serialized = line && send_line;
  bool sent = serialized;
  if (serialized && live_capture && g_usb_capture_tx_queue) {
    pet_usb_capture_tx_frame_t frame = {line, send_line, ctx};
    atomic_fetch_add(&g_usb_capture_tx_pending, 1);
    sent = xQueueSend(g_usb_capture_tx_queue, &frame, 0) == pdTRUE;
    if (sent) line = NULL; // The transmitter owns the immutable line now.
    else atomic_fetch_sub(&g_usb_capture_tx_pending, 1);
  } else if (serialized) {
    send_line(line, ctx);
  }
  cJSON_free(line);
  cJSON_Delete(root);
  return sent;
}

static void send_topic(const char *topic, cJSON *payload) {
  (void)send_topic_to_transport(topic, payload, false);
}

void pet_p4_audio_diagnostic(const char *event, const char *session_id, size_t bytes, bool ok) {
  uint32_t seq = atomic_fetch_add_explicit(&g_diagnostic_sequence, 1, memory_order_relaxed);
  ESP_LOGI(TAG, "rtc event=%s session=%s bytes=%u buffered=%u ok=%d seq=%lu", event,
           session_id ? session_id : "", (unsigned int) bytes, (unsigned int) stream_buffered(), ok, (unsigned long) seq);
  cJSON *payload = cJSON_CreateObject();
  if (!payload) return;
  cJSON_AddStringToObject(payload, "event", event);
  cJSON_AddStringToObject(payload, "firmware", esp_app_get_description()->version);
  cJSON_AddStringToObject(payload, "sessionId", session_id ? session_id : "");
  cJSON_AddNumberToObject(payload, "seq", seq);
  cJSON_AddNumberToObject(payload, "bytes", bytes);
  cJSON_AddNumberToObject(payload, "bufferedMs",
    stream_buffered() * 1000ULL / (atomic_load(&g_music) ? 96000ULL : 32000ULL));
  cJSON_AddNumberToObject(payload, "uptimeMs", esp_timer_get_time() / 1000ULL);
  cJSON_AddBoolToObject(payload, "ok", ok);
  add_conversation_metadata(payload);
  send_topic("audio/diagnostic", payload);
}

void pet_p4_audio_add_completion_counters(cJSON *payload) {
  cJSON_AddNumberToObject(payload, "completionCueQueued", atomic_load(&g_completion_cue_queued));
  cJSON_AddNumberToObject(payload, "completionCueAdmitted", atomic_load(&g_completion_cue_started));
  cJSON_AddNumberToObject(payload, "completionCueSuppressed", atomic_load(&g_completion_cue_suppressed));
}

void pet_p4_audio_send_status(void) {
  pet_p4_audio_send_query_status(NULL, NULL);
}

void pet_p4_audio_send_query_status(const char *request_id, const char *session_id) {
  cJSON *payload = cJSON_CreateObject();
  if (request_id && *request_id && strlen(request_id) <= 96 &&
      session_id && *session_id && strlen(session_id) < 64) {
    cJSON_AddStringToObject(payload, "requestId", request_id);
    /* Keep observed conversationSessionId independent of the inquiry. */
    cJSON_AddStringToObject(payload, "querySessionId", session_id);
    cJSON_AddBoolToObject(payload, "capturePending",
      atomic_load(&g_capture_requested) || atomic_load(&g_conversation_starting));
  }
  cJSON_AddBoolToObject(payload, "ready", pet_p4_audio_ready());
  cJSON_AddBoolToObject(payload, "enabled", pet_p4_audio_enabled());
  cJSON_AddBoolToObject(payload, "active", pet_p4_audio_active());
  cJSON_AddBoolToObject(payload, "playbackReady", pet_p4_audio_playback_ready());
  int output_volume = -1;
  if (g_speaker) (void) esp_codec_dev_get_out_vol(g_speaker, &output_volume);
  cJSON_AddNumberToObject(payload, "playbackVolume", output_volume);
  cJSON_AddBoolToObject(payload, "playbackActive", pet_p4_audio_playback_active());
  cJSON_AddStringToObject(payload, "codec", pet_p4_audio_codec_name());
  cJSON_AddStringToObject(
    payload,
    "playbackCodec",
    pet_p4_audio_playback_ready() ? "ES8311" : "unavailable"
  );
  cJSON_AddNumberToObject(payload, "sampleRate", PET_P4_AUDIO_SAMPLE_RATE);
  cJSON_AddNumberToObject(payload, "channels", PET_P4_AUDIO_CHANNELS);
  cJSON_AddNumberToObject(payload, "bitsPerSample", PET_P4_AUDIO_BITS_PER_SAMPLE);
  cJSON_AddNumberToObject(payload, "frameMs", PET_P4_AUDIO_FRAME_MS);
  cJSON_AddBoolToObject(payload, "conversation", pet_p4_audio_conversation_active());
  cJSON_AddBoolToObject(payload, "audioAec", pet_p4_afe_ready());
  cJSON_AddBoolToObject(payload, "audioVad", pet_p4_afe_ready());
  cJSON_AddBoolToObject(payload, "audioFullDuplex", pet_p4_afe_ready());
  add_conversation_metadata(payload);
  cJSON_AddBoolToObject(payload, "streamActive", atomic_load_explicit(&g_stream_active, memory_order_acquire));
  cJSON_AddNumberToObject(payload, "streamBufferedMs", (double)
    (stream_buffered() * 1000ULL / (atomic_load(&g_music) ? 96000ULL : 32000ULL)));
  cJSON_AddNumberToObject(payload, "streamUnderruns", atomic_load(&g_stream_underruns));
  cJSON_AddNumberToObject(payload, "streamReceivedBytes", atomic_load(&g_stream_received_bytes));
  pet_p4_audio_add_completion_counters(payload);
  send_topic("audio/status", payload);
}

#if PET_P4_SYSTEM_WIFI
#include "pet_p4_note_frames.inc"
#endif
static bool capture_frame(const char *owner, const char *topic, cJSON *payload, bool live) {
#if PET_P4_SYSTEM_WIFI
  if (owner && !strncmp(owner, PET_NOTE_PREFIX, sizeof(PET_NOTE_PREFIX)-1))
    return note_publish(owner, topic, payload);
#endif
  return send_topic_to_transport(topic, payload, live);
}

static void send_audio_error(const char *owner, const char *session_id, const char *code, const char *message) {
  pet_p4_audio_diagnostic("capture_error", session_id, 0, false);
  cJSON *payload = cJSON_CreateObject();
  cJSON_AddStringToObject(payload, "sessionId", session_id ? session_id : "");
  cJSON_AddStringToObject(payload, "code", code ? code : "audio_error");
  cJSON_AddStringToObject(payload, "error", message ? message : "audio capture failed");
  add_conversation_metadata(payload);
  capture_frame(owner, "audio/error", payload, false);
}

#include "pet_p4_ptt_audio.inc"

static void send_audio_begin(const char *session_id, bool session_queue_empty, const char *owner,
                             uint32_t feedback_token, const voice_selection_t *selection,
                             bool binary_ptt) {
  pet_p4_audio_diagnostic("capture_started", session_id, 0, true);
  cJSON *payload = cJSON_CreateObject();
  cJSON_AddStringToObject(payload, "sessionId", session_id);
  cJSON_AddStringToObject(payload,"captureOwner",owner);
  cJSON_AddStringToObject(payload, "boardDeviceId", g_board_device_id);
  cJSON_AddBoolToObject(payload, "sessionQueueEmpty", session_queue_empty);
  if (selection->agent[0]) cJSON_AddStringToObject(payload, "targetAgentId", selection->agent);
  if (selection->id[0]) {
    cJSON_AddStringToObject(payload, "targetSessionId", selection->id);
  }
  if (feedback_token) cJSON_AddNumberToObject(payload, "voiceFeedbackToken", feedback_token);
  cJSON_AddStringToObject(payload, "format", "pcm_s16le");
  cJSON_AddNumberToObject(payload, "sampleRate", PET_P4_AUDIO_SAMPLE_RATE);
  cJSON_AddNumberToObject(payload, "channels", PET_P4_AUDIO_CHANNELS);
  cJSON_AddNumberToObject(payload, "bitsPerSample", PET_P4_AUDIO_BITS_PER_SAMPLE);
  cJSON_AddNumberToObject(payload, "frameMs", PET_P4_AUDIO_FRAME_MS);
  cJSON_AddStringToObject(payload, "transport", "usb-jsonl-pcm-v1");
  cJSON_AddBoolToObject(payload, "conversation", pet_p4_audio_conversation_active());
  add_conversation_metadata(payload);
  if (binary_ptt) ptt_metadata(payload, false);
  else capture_frame(owner, "audio/begin", payload, false);
}

static bool send_audio_chunk(
  const char *owner,
  const char *session_id,
  uint32_t sequence,
  const uint8_t *pcm,
  size_t pcm_len,
  bool processed,
  bool speech,
  const char *conversation_session,
  bool usb_button_ptt
) {
  char encoded[((PET_P4_AUDIO_FRAME_BYTES + 2) / 3) * 4 + 1];
  char checksum_hex[17];
  size_t encoded_len = 0;
  uint64_t checksum = fnv1a64_update(0xcbf29ce484222325ULL, pcm, pcm_len);
  if (mbedtls_base64_encode((unsigned char *) encoded, sizeof(encoded), &encoded_len,
                            pcm, pcm_len) != 0) {
    return false;
  }
  encoded[encoded_len] = '\0';
  snprintf(checksum_hex, sizeof(checksum_hex), "%016llx", (unsigned long long) checksum);
  cJSON *payload = cJSON_CreateObject();
  cJSON_AddStringToObject(payload, "sessionId", session_id);
  cJSON_AddNumberToObject(payload, "seq", sequence);
  cJSON_AddNumberToObject(payload, "bytes", pcm_len);
  cJSON_AddStringToObject(payload, "checksum", checksum_hex);
  cJSON *data = cJSON_AddStringToObject(payload, "data", encoded);
  cJSON_AddBoolToObject(payload, "aec", processed);
  /* Bind to the timeline captured BEFORE the codec read, never relabel a
   * queued PTT/previous conversation frame with the latest control session. */
  cJSON_AddStringToObject(payload, "conversationSessionId", conversation_session);
  if (processed) cJSON_AddBoolToObject(payload, "vadSpeech", speech);
  if (usb_button_ptt && owner && !owner[0] && !processed && !conversation_session[0]
      && data && pcm_len == 640 && encoded_len == 856) {
    // R368: XOR columns of the exact Base64 wire text, including both '='.
    // cJSON copied data above, so reuse its encoder scratch. The single
    // capture worker needs just 128 additional bytes, no second line buffer.
    uint8_t parity[128] = {0};
    for (size_t i = 0; i < encoded_len; ++i)
      parity[i % sizeof(parity)] ^= (uint8_t)encoded[i];
    size_t parity_len = 0;
    if (mbedtls_base64_encode((unsigned char *)encoded, sizeof(encoded), &parity_len,
                              parity, sizeof(parity)) == 0 && parity_len == 172) {
      encoded[parity_len] = '\0';
      cJSON_AddStringToObject(payload, "pttXor128", encoded);
    }
  }
  return capture_frame(owner, "audio/chunk", payload, processed && conversation_session[0]);
}

static void send_audio_end(
  const char *owner,
  const char *session_id,
  const char *reason,
  uint32_t chunks,
  uint64_t total_bytes,
  uint64_t checksum,
  bool binary_ptt
) {
  char checksum_hex[17];
  uint64_t bytes_per_second = PET_P4_AUDIO_SAMPLE_RATE * PET_P4_AUDIO_CHANNELS
    * (PET_P4_AUDIO_BITS_PER_SAMPLE / 8);
  snprintf(checksum_hex, sizeof(checksum_hex), "%016llx", (unsigned long long) checksum);
  cJSON *payload = cJSON_CreateObject();
  cJSON_AddStringToObject(payload, "sessionId", session_id);
  cJSON_AddStringToObject(payload, "reason", reason ? reason : "released");
  cJSON_AddNumberToObject(payload, "chunks", chunks);
  cJSON_AddNumberToObject(payload, "bytes", (double) total_bytes);
  cJSON_AddNumberToObject(payload, "durationMs",
                          bytes_per_second ? (double) (total_bytes * 1000ULL / bytes_per_second) : 0);
  cJSON_AddStringToObject(payload, "checksum", checksum_hex);
  if (binary_ptt) ptt_metadata(payload, true);
  else capture_frame(owner, "audio/end", payload, false);
}

static uint16_t read_le16(const uint8_t *bytes) {
  return (uint16_t) bytes[0] | ((uint16_t) bytes[1] << 8);
}

static uint32_t read_le32(const uint8_t *bytes) {
  return (uint32_t) bytes[0]
    | ((uint32_t) bytes[1] << 8)
    | ((uint32_t) bytes[2] << 16)
    | ((uint32_t) bytes[3] << 24);
}

static bool wav_seek_pcm(FILE *file, uint32_t *pcm_bytes) {
  uint8_t riff[12];
  long file_size;
  bool format_ok = false;
  if (!file || !pcm_bytes) return false;
  if (fseek(file, 0, SEEK_END) != 0) return false;
  file_size = ftell(file);
  if (file_size < 44 || file_size > PET_P4_AUDIO_PLAYBACK_MAX_PCM_BYTES + 4096) return false;
  if (fseek(file, 0, SEEK_SET) != 0 || fread(riff, 1, sizeof(riff), file) != sizeof(riff)) {
    return false;
  }
  if (memcmp(riff, "RIFF", 4) != 0 || memcmp(riff + 8, "WAVE", 4) != 0) return false;

  while (ftell(file) >= 0 && ftell(file) + 8 <= file_size) {
    uint8_t header[8];
    uint32_t chunk_size;
    long data_offset;
    long next_offset;
    if (fread(header, 1, sizeof(header), file) != sizeof(header)) return false;
    chunk_size = read_le32(header + 4);
    data_offset = ftell(file);
    next_offset = data_offset + (long) chunk_size + (long) (chunk_size & 1U);
    if (data_offset < 0 || next_offset < data_offset || next_offset > file_size) return false;

    if (memcmp(header, "fmt ", 4) == 0) {
      uint8_t format[16];
      if (chunk_size < sizeof(format)
          || fread(format, 1, sizeof(format), file) != sizeof(format)) {
        return false;
      }
      format_ok = read_le16(format) == 1
        && read_le16(format + 2) == PET_P4_AUDIO_CHANNELS
        && read_le32(format + 4) == PET_P4_AUDIO_SAMPLE_RATE
        && read_le32(format + 8) == PET_P4_AUDIO_SAMPLE_RATE * 2
        && read_le16(format + 12) == 2
        && read_le16(format + 14) == PET_P4_AUDIO_BITS_PER_SAMPLE;
    } else if (memcmp(header, "data", 4) == 0) {
      if (!format_ok || chunk_size == 0 || (chunk_size & 1U) != 0
          || chunk_size > PET_P4_AUDIO_PLAYBACK_MAX_PCM_BYTES) {
        return false;
      }
      *pcm_bytes = chunk_size;
      return true;
    }
    if (fseek(file, next_offset, SEEK_SET) != 0) return false;
  }
  return false;
}

static void stream_silence_step(uint8_t *pcm, size_t capacity) {
  if (!pet_p4_audio_conversation_active() || atomic_load(&g_conversation_half_duplex)) return;
  size_t bytes = capacity < PET_P4_AUDIO_STREAM_WRITE_BYTES ? capacity : PET_P4_AUDIO_STREAM_WRITE_BYTES;
  memset(pcm, 0, bytes);
  pet_p4_afe_reference((const int16_t *)pcm, bytes / sizeof(int16_t));
  if (esp_codec_dev_write(g_speaker, pcm, (int)bytes) != ESP_OK) {
    pet_p4_afe_reference_abort();
#if PET_P4_SYSTEM_WIFI
    if (atomic_load(&g_wifi_audio_owner)) atomic_store(&g_wifi_audio_fault, true);
#endif
  }
#if PET_P4_SYSTEM_WIFI
  else if (bytes == PET_P4_AUDIO_STREAM_WRITE_BYTES && g_wifi_audio_drain_writes &&
           --g_wifi_audio_drain_writes == 0) {
    atomic_store(&g_wifi_audio_drained_turn, g_wifi_audio_turn);
  }
#endif
}

static void stream_drain_step_locked(uint8_t *pcm, size_t capacity) {
#if PET_P4_SYSTEM_WIFI
  const bool wifi_playback = atomic_load(&g_wifi_audio_owner) != 0;
  if (wifi_playback && atomic_load(&g_wifi_audio_fault)) return;
#endif
  if (atomic_load(&g_music_paused) && atomic_load(&g_music)) return;
  if (!atomic_load_explicit(&g_stream_active, memory_order_acquire) || !g_stream_ring) {
    stream_silence_step(pcm, capacity);
    return;
  }
  size_t buffered = stream_buffered();
  bool ended = atomic_load_explicit(&g_stream_ended, memory_order_acquire);
  bool playing = atomic_load_explicit(&g_stream_playing, memory_order_acquire);
  bool wait_to_start = !playing;
#if PET_P4_SYSTEM_WIFI
  // End can arrive after an underrun has already paused the DAC. A turn with
  // consumed PCM still needs the normal drain receipt in that case.
  if (wifi_playback && ended && !buffered) wait_to_start = false;
#endif
  if (wait_to_start) {
    size_t start_bytes = atomic_load(&g_music) ? 38400 : PET_P4_AUDIO_STREAM_START_BYTES;
#if PET_P4_SYSTEM_WIFI
    if (wifi_playback) start_bytes = PET_P4_AUDIO_WIFI_START_BYTES;
#endif
    if (buffered < start_bytes && !(ended && buffered > 0)) {
      if (ended && buffered == 0) {
        atomic_store_explicit(&g_stream_active, false, memory_order_release);
        pet_resources_device_realtime_end(&g_stream_realtime);
        pet_p4_audio_send_status();
      }
      stream_silence_step(pcm, capacity);
      return;
    }
    atomic_store_explicit(&g_stream_playing, true, memory_order_release);
    atomic_store_explicit(&g_playback_active, true, memory_order_release);
    pet_p4_audio_diagnostic("playback_started", g_stream_session, buffered, true);
    pet_p4_audio_send_status();
    playing = true;
  }
  if (buffered == 0) {
    if (ended) {
      atomic_store_explicit(&g_stream_playing, false, memory_order_release);
      atomic_store_explicit(&g_stream_active, false, memory_order_release);
      atomic_store_explicit(&g_playback_active, false, memory_order_release);
      pet_resources_device_realtime_end(&g_stream_realtime);
      atomic_store_explicit(&g_stream_last_play_ms, (uint64_t) (esp_timer_get_time() / 1000ULL), memory_order_release);
#if PET_P4_SYSTEM_WIFI
      const unsigned played = atomic_load(&g_stream_played_bytes);
      if (wifi_playback && played && played == atomic_load(&g_stream_received_bytes)) {
        /* The Wi-Fi 6 BSP queues 30 ms of I2S DMA. Two accepted 20 ms
         * silence writes advance it past the final PCM descriptor. */
        g_wifi_audio_drain_writes = 2;
      }
#endif
      pet_p4_audio_diagnostic("playback_completed", g_stream_session, atomic_load(&g_stream_received_bytes), true);
      pet_p4_audio_send_status();
    } else {
#if PET_P4_CONVERSATION_VIDEO
      atomic_fetch_add_explicit(&g_lifetime_underruns, 1, memory_order_relaxed);
#endif
      unsigned int n = atomic_fetch_add(&g_stream_underruns, 1);
      if (n == 0 || n % 100 == 0) pet_p4_audio_diagnostic("playback_underrun", g_stream_session, 0, false);
      if (atomic_load(&g_music)
#if PET_P4_SYSTEM_WIFI
          || wifi_playback
#endif
      ) {
        atomic_store(&g_stream_playing, false);
        atomic_store(&g_playback_active, false);
      }
    }
    /* Keep the codec/reference clock continuous, including network gaps. */
    stream_silence_step(pcm, capacity);
    return;
  }
  size_t want = buffered < capacity ? buffered : capacity;
  size_t write_bytes = atomic_load(&g_music) ? 1920 : PET_P4_AUDIO_STREAM_WRITE_BYTES;
  if (want > write_bytes) want = write_bytes;
  size_t tail = atomic_load_explicit(&g_stream_tail, memory_order_acquire);
  const size_t until_wrap = PET_P4_AUDIO_STREAM_RING_BYTES - tail;
  const size_t first = want < until_wrap ? want : until_wrap;
  memcpy(pcm, g_stream_ring + tail, first);
  if (first < want) memcpy(pcm + first, g_stream_ring, want - first);
#if PET_P4_SYSTEM_WIFI
  if (wifi_playback) {
    memset(g_stream_ring + tail, 0, first);
    if (first < want) memset(g_stream_ring, 0, want - first);
  }
#endif
  atomic_store_explicit(&g_stream_tail, (tail + want) % PET_P4_AUDIO_STREAM_RING_BYTES, memory_order_release);
  if (atomic_load(&g_music)) {
    int target = atomic_load(&g_music_pause_requested)?0:(int)atomic_load(&g_music_volume)*256;
    for (size_t i=0;i+1<want;i+=2) {
      int delta=target-g_music_gain;
      g_music_gain+=delta>32?32:delta<-32?-32:delta;
      int16_t value=(int16_t)((uint16_t)pcm[i] | ((uint16_t)pcm[i+1]<<8));
      value=(int16_t)((int32_t)value*g_music_gain/(100*256));
      pcm[i]=(uint8_t)value;pcm[i+1]=(uint8_t)((uint16_t)value>>8);
    }
    if(target==0 && g_music_gain==0 && atomic_load(&g_music_pause_requested))atomic_store(&g_music_paused,true);
  }
  if (pet_p4_audio_conversation_active() && !atomic_load(&g_conversation_half_duplex))
    pet_p4_afe_reference((const int16_t *)pcm, want / sizeof(int16_t));
  if (esp_codec_dev_write(g_speaker, pcm, (int) want) != ESP_OK) {
    pet_p4_afe_reference_abort();
    ESP_LOGW(TAG, "stream playback write failed");
    pet_p4_audio_diagnostic("playback_write_failed", g_stream_session, want, false);
#if PET_P4_SYSTEM_WIFI
    if (atomic_load(&g_wifi_audio_owner)) {
      atomic_store(&g_wifi_audio_fault, true);
      audio_stream_flush_locked();
      return;
    }
#endif
    send_audio_error(NULL, g_stream_session, "speaker_write_failed", "speaker playback failed");
    pet_p4_audio_stream_flush();
    return;
  }
  atomic_fetch_add(&g_stream_played_bytes, want);
  atomic_store_explicit(&g_stream_last_play_ms, (uint64_t) (esp_timer_get_time() / 1000ULL), memory_order_release);
}

static void stream_drain_step(uint8_t *pcm, size_t capacity) {
  if (!g_stream_lock) return;
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  stream_drain_step_locked(pcm, capacity);
  xSemaphoreGiveRecursive(g_stream_lock);
}

static atomic_bool g_instrument_enabled;
static atomic_uint g_instrument_pending, g_instrument_effect, g_instrument_ambience;
static atomic_uint g_instrument_hit_ms;
static atomic_bool g_instrument_hit;
static atomic_int g_instrument_start_y, g_instrument_start_scale;
static pet_instrument_core_t g_instrument_core;
static atomic_bool g_fruit_enabled;
static atomic_uint g_fruit_pending,g_fruit_volume;
void pet_p4_audio_fruit_sound(unsigned events,unsigned volume,bool active) {
  atomic_store(&g_fruit_volume,volume>100?100:volume);
  bool old=atomic_exchange(&g_fruit_enabled,active);
  if(old!=active) {
    atomic_store(&g_fruit_pending,0);
    atomic_fetch_add(&g_playback_generation,1);
    if(g_playback_queue)xQueueReset(g_playback_queue);
  }
  if(active)atomic_fetch_or(&g_fruit_pending,events&7);
}
static bool fruit_drain_step(uint8_t *pcm) {
  static unsigned position,length,kind,phase;
  static uint32_t noise=0x739a42;
  if(!g_stream_lock)return false;
  xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  bool blocked=!atomic_load(&g_fruit_enabled)||atomic_load(&g_capture_requested)||atomic_load(&g_capture_active)
    ||atomic_load(&g_conversation)||atomic_load(&g_stream_active)||atomic_load(&g_music);
  unsigned events=atomic_exchange(&g_fruit_pending,0);
  if(blocked){position=length=0;xSemaphoreGiveRecursive(g_stream_lock);return false;}
  if(events){kind=(events&2)?2:(events&4)?4:1;position=phase=0;length=kind==1?1920:3840;}
  if(position>=length){xSemaphoreGiveRecursive(g_stream_lock);return false;}
  PET_AUDIO_REALTIME_SCOPE(fruit_work);
  if (pet_resources_device_realtime_begin(&fruit_work) != PET_RESOURCE_OK) {
    xSemaphoreGiveRecursive(g_stream_lock); return false;
  }
  unsigned volume=atomic_load(&g_fruit_volume);
  int16_t *samples=(int16_t*)pcm;
  for(unsigned i=0;i<320;i++) {
    if(position>=length){samples[i]=0;continue;}
    noise^=noise<<13;noise^=noise>>17;noise^=noise<<5;
    unsigned hz=kind==2?95:kind==4?(position<1920?660:880):1100-position/3;
    phase=(phase+hz*65536/16000)&65535;
    int triangle=phase<32768?(int)phase-16384:49151-(int)phase;
    int n=(int)(noise&32767)-16384;
    int wave=kind==1?(triangle+2*n)/3:kind==2?(triangle+n)/2:triangle;
    unsigned attack=position<80?position:80;
    samples[i]=(int16_t)((int64_t)wave*(length-position)*attack*volume/((int64_t)length*80*180));
    position++;
  }
  if(esp_codec_dev_write(g_speaker,pcm,640)!=ESP_OK)position=length;
  xSemaphoreGiveRecursive(g_stream_lock);return true;
}

static atomic_bool g_sfx_enabled;
static atomic_uint g_sfx_pending,g_sfx_volume;
static pet_sfx_core_t g_sfx_core;
void pet_p4_audio_sfx_set(bool active,unsigned volume) {
  atomic_store(&g_sfx_volume,volume>100?100:volume);
  bool old=atomic_exchange(&g_sfx_enabled,active);
  if(old!=active) {
    atomic_store(&g_sfx_pending,0);
    atomic_fetch_add(&g_playback_generation,1);
    if(g_playback_queue)xQueueReset(g_playback_queue);
  }
}
bool pet_p4_audio_sfx_trigger(unsigned preset) {
  if(preset>=PET_SFX_PRESETS||!atomic_load(&g_sfx_enabled)||atomic_load(&g_capture_requested)
     ||atomic_load(&g_conversation)||!pet_p4_audio_playback_ready())return false;
  atomic_fetch_or(&g_sfx_pending,1u<<preset);
  return true;
}
#if PET_P4_SEQUENCE || PET_P4_SAMPLES
#include "pet_p4_component_media_clients.h"
/* Track C: sequencer + one-shot samples ride the sfx drain step. Program/PCM copies
 * and the sampler pointers are only touched under g_stream_lock. */
static atomic_bool g_cext_enabled;
static atomic_uint g_cext_sequence_volume,g_cext_sample_volume;
static atomic_bool g_cext_sequence_requested,g_cext_sequence_started;
static pet_seq_program_t g_cext_program;
static pet_seq_state_t g_cext_sequencer;
static pet_sampler_t g_cext_sampler;
static pet_cmedia_sample_lease_t g_cext_sample_queue[PET_SAMPLE_VOICES];
static uint64_t g_cext_voice_tokens[PET_SAMPLE_VOICES];
static unsigned g_cext_sample_queued;
static void cext_samples_reset(void) {
  pet_sampler_reset(&g_cext_sampler);
  for(unsigned i=0;i<PET_SAMPLE_VOICES;i++) {
    (void)pet_cmedia_unpin_deferred(g_cext_voice_tokens[i]); g_cext_voice_tokens[i]=0;
    (void)pet_cmedia_unpin_deferred(g_cext_sample_queue[i].token);
    memset(&g_cext_sample_queue[i],0,sizeof(g_cext_sample_queue[i]));
  }
  g_cext_sample_queued=0;
}
void pet_p4_audio_cext_set(bool active,const pet_seq_program_t *program,bool sequence_playing,unsigned sequence_volume,unsigned sample_volume) {
  atomic_store(&g_cext_sequence_volume,sequence_volume>100?100:sequence_volume);
  atomic_store(&g_cext_sample_volume,sample_volume>100?100:sample_volume);
  if(!g_stream_lock)return;
  xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  if(program&&sequence_playing&&!atomic_load(&g_cext_sequence_requested))g_cext_program=*program;
  atomic_store(&g_cext_sequence_requested,active&&sequence_playing);
  bool old=atomic_exchange(&g_cext_enabled,active);
  if(!active){pet_seq_stop(&g_cext_sequencer);atomic_store(&g_cext_sequence_started,false);cext_samples_reset();}
  if(old!=active){atomic_fetch_add(&g_playback_generation,1);if(g_playback_queue)xQueueReset(g_playback_queue);}
  xSemaphoreGiveRecursive(g_stream_lock);
}
/* Legacy untracked samples fail closed; the caller transfers a tracked lease. */
bool pet_p4_audio_cext_sample(const int16_t *pcm,uint32_t frames) {(void)pcm;(void)frames;return false;}
bool pet_p4_audio_cext_sample_lease(pet_cmedia_sample_lease_t *lease) {
  if(!lease||!lease->token||!lease->pcm||!lease->frames||lease->frames>PET_SAMPLE_MAX_BYTES/2||!atomic_load(&g_cext_enabled)||atomic_load(&g_capture_requested)||atomic_load(&g_conversation)||!pet_p4_audio_playback_ready()||!g_stream_lock)return false;
  /* Caller holds its generation snapshot lock; no media mutex is taken here. */
  xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  if(!atomic_load(&g_cext_enabled)||atomic_load(&g_capture_requested)||atomic_load(&g_conversation)){xSemaphoreGiveRecursive(g_stream_lock);return false;}
  if(g_cext_sample_queued>=PET_SAMPLE_VOICES){(void)pet_cmedia_unpin_deferred(g_cext_sample_queue[0].token);g_cext_sample_queue[0]=g_cext_sample_queue[1];g_cext_sample_queued=1;}
  g_cext_sample_queue[g_cext_sample_queued++]=*lease;memset(lease,0,sizeof(*lease));
  xSemaphoreGiveRecursive(g_stream_lock);return true;
}
/* Under g_stream_lock, after sfx voices were rendered or zeroed into pcm. */
static bool cext_mix_step(int16_t *pcm,bool blocked) {
  if(blocked||!atomic_load(&g_cext_enabled)){pet_seq_stop(&g_cext_sequencer);atomic_store(&g_cext_sequence_started,false);cext_samples_reset();return false;}
  bool want=atomic_load(&g_cext_sequence_requested);
  if(want&&!atomic_load(&g_cext_sequence_started)){pet_seq_start(&g_cext_sequencer,&g_cext_program);atomic_store(&g_cext_sequence_started,true);}
  if(!want){pet_seq_stop(&g_cext_sequencer);atomic_store(&g_cext_sequence_started,false);}
  for(unsigned i=0;i<g_cext_sample_queued;i++) {
    unsigned voice=PET_SAMPLE_VOICES;
    for(unsigned j=0;j<PET_SAMPLE_VOICES;j++) if(!g_cext_sampler.voice[j].active){voice=j;break;}
    if(voice==PET_SAMPLE_VOICES)voice=g_cext_sampler.next%PET_SAMPLE_VOICES;
    (void)pet_cmedia_unpin_deferred(g_cext_voice_tokens[voice]); g_cext_voice_tokens[voice]=0;
    if(pet_sampler_trigger(&g_cext_sampler,g_cext_sample_queue[i].pcm,g_cext_sample_queue[i].frames))g_cext_voice_tokens[voice]=g_cext_sample_queue[i].token;
    else (void)pet_cmedia_unpin_deferred(g_cext_sample_queue[i].token);
    memset(&g_cext_sample_queue[i],0,sizeof(g_cext_sample_queue[i]));
  }
  g_cext_sample_queued=0;
  bool active=pet_seq_active(&g_cext_sequencer)||pet_sampler_active(&g_cext_sampler);
  if(active){
    pet_seq_mix(&g_cext_sequencer,&g_cext_program,pcm,320,atomic_load(&g_cext_sequence_volume));
    pet_sampler_mix(&g_cext_sampler,pcm,320,atomic_load(&g_cext_sample_volume));
    for(unsigned i=0;i<PET_SAMPLE_VOICES;i++) if(!g_cext_sampler.voice[i].active) {
      (void)pet_cmedia_unpin_deferred(g_cext_voice_tokens[i]);g_cext_voice_tokens[i]=0;
    }
  }
  return active;
}
#define CEXT_ENABLED() atomic_load(&g_cext_enabled)
#define CEXT_PENDING() ((atomic_load(&g_cext_sequence_requested)&&!atomic_load(&g_cext_sequence_started))||g_cext_sample_queued||pet_seq_active(&g_cext_sequencer)||pet_sampler_active(&g_cext_sampler))
#else
#define CEXT_ENABLED() false
#define CEXT_PENDING() false
#define cext_mix_step(pcm,blocked) false
#endif

#if PET_P4_WASM_AUDIO
/* WASM speech cancellation must not wait for the codec. The small owner mux
 * protects only the session/generation; the clip is protected by g_stream_lock. */
static portMUX_TYPE g_wasm_speech_owner_mux = portMUX_INITIALIZER_UNLOCKED;
static unsigned g_wasm_speech_session;
static uint64_t g_wasm_speech_epoch;
static atomic_bool g_wasm_speech_active;
typedef struct {
  uint8_t *encoded;
  size_t bytes, offset;
  unsigned volume, session;
  uint64_t epoch;
} wasm_clip_t;
static wasm_clip_t g_wasm_speech, g_wasm_music;
_Static_assert(PET_P4_AUDIO_FRAME_BYTES == 640, "WASM speech frame size");

void pet_p4_audio_wasm_speech_session(unsigned session) {
  portENTER_CRITICAL(&g_wasm_speech_owner_mux);
  if (session != g_wasm_speech_session) {
    g_wasm_speech_session = session;
    ++g_wasm_speech_epoch;
  }
  portEXIT_CRITICAL(&g_wasm_speech_owner_mux);
}

void pet_p4_audio_wasm_speech_stop(unsigned session) {
  portENTER_CRITICAL(&g_wasm_speech_owner_mux);
  if (session && session == g_wasm_speech_session) ++g_wasm_speech_epoch;
  portEXIT_CRITICAL(&g_wasm_speech_owner_mux);
}

static uint64_t wasm_speech_epoch(unsigned session) {
  portENTER_CRITICAL(&g_wasm_speech_owner_mux);
  uint64_t epoch = session && session == g_wasm_speech_session ? g_wasm_speech_epoch : 0;
  portEXIT_CRITICAL(&g_wasm_speech_owner_mux);
  return epoch;
}

static bool wasm_speech_blocked(void) {
  return atomic_load(&g_capture_requested) || atomic_load(&g_capture_active)
    || atomic_load(&g_conversation) || atomic_load(&g_stream_active) || atomic_load(&g_music);
}

static void wasm_speech_clear_locked(void) {
  g_wasm_speech.bytes = g_wasm_music.bytes = 0;
  atomic_store(&g_wasm_speech_active, false);
}

static void wasm_speech_preempt_locked(void) {
  /* Also cancel submissions waiting for the stream mutex. A capture or stream
   * that starts and stops before they take the mutex must not revive them. */
  portENTER_CRITICAL(&g_wasm_speech_owner_mux);
  ++g_wasm_speech_epoch;
  portEXIT_CRITICAL(&g_wasm_speech_owner_mux);
  wasm_speech_clear_locked();
}

void pet_p4_audio_wasm_channel_stop(unsigned session, bool music) {
  if (!g_stream_lock || !wasm_speech_epoch(session)) return;
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  wasm_clip_t *clip = music ? &g_wasm_music : &g_wasm_speech;
  if (clip->session == session) clip->bytes = 0;
  atomic_store(&g_wasm_speech_active, g_wasm_speech.bytes || g_wasm_music.bytes);
  xSemaphoreGiveRecursive(g_stream_lock);
}

bool pet_p4_audio_wasm_channel_play(unsigned session, const uint8_t *encoded,
                                    size_t bytes, unsigned volume, bool music) {
  wasm_clip_t *clip = music ? &g_wasm_music : &g_wasm_speech;
  if (!encoded || !bytes || bytes > PET_P4_WASM_SPEECH_MAX_BYTES
      || bytes % PET_P4_WASM_SPEECH_BLOCK_BYTES || !volume || volume > 100
      || !pet_p4_audio_playback_ready() || !g_stream_lock || wasm_speech_blocked()) return false;
  uint64_t epoch = wasm_speech_epoch(session);
  if (!epoch) return false;
  for (size_t at = 0; at < bytes; at += PET_P4_WASM_SPEECH_BLOCK_BYTES) {
    const uint8_t *block = encoded + at;
    if (block[2] > 88 || block[3] || block[4] != 64 || block[5] != 1
        || (block[PET_P4_WASM_SPEECH_BLOCK_BYTES - 1] & 0xf0)) return false;
  }

  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  bool accepted = false;
  if (epoch == wasm_speech_epoch(session) && !wasm_speech_blocked()) {
    if (!clip->encoded)
      clip->encoded = heap_caps_malloc(PET_P4_WASM_SPEECH_MAX_BYTES,
                                               MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    if (clip->encoded) {
      if (music && clip->bytes == bytes && clip->epoch == epoch &&
          memcmp(clip->encoded, encoded, bytes) == 0) {
        xSemaphoreGiveRecursive(g_stream_lock);
        return true;
      }
      memcpy(clip->encoded, encoded, bytes);
      if (epoch == wasm_speech_epoch(session)) {
        clip->bytes = bytes;
        clip->offset = 0;
        clip->volume = volume;
        clip->session = session;
        clip->epoch = epoch;
        atomic_store(&g_wasm_speech_active, true);
        /* Retire a status cue already in progress before speech owns the codec. */
        atomic_fetch_add(&g_playback_generation, 1);
        accepted = true;
      } else {
        wasm_speech_clear_locked();
      }
    }
  }
  xSemaphoreGiveRecursive(g_stream_lock);
  return accepted;
}

static bool wasm_clip_decode(wasm_clip_t *clip, int16_t *pcm, bool loop) {
  size_t written;
  if (!pet_p4_media_decode(clip->encoded + clip->offset, PET_P4_WASM_SPEECH_BLOCK_BYTES,
                           (uint8_t *)pcm, PET_P4_AUDIO_FRAME_BYTES, &written)
      || written != PET_P4_AUDIO_FRAME_BYTES) {
    clip->bytes = 0;
    return false;
  }
  if (clip->volume < 100) {
    for (size_t i = 0; i < written / 2; ++i)
      pcm[i] = (int16_t)(pcm[i] * (int)clip->volume / 100);
  }
  clip->offset += PET_P4_WASM_SPEECH_BLOCK_BYTES;
  if (clip->offset == clip->bytes) {
    if (loop) clip->offset = 0;
    else clip->bytes = 0;
  }
  return true;
}

static bool wasm_speech_drain_locked(uint8_t *pcm, bool blocked) {
  if (blocked) { wasm_speech_clear_locked(); return false; }
  wasm_clip_t *music = &g_wasm_music, *effect = &g_wasm_speech;
  if (music->epoch != wasm_speech_epoch(music->session)) music->bytes = 0;
  if (effect->epoch != wasm_speech_epoch(effect->session)) effect->bytes = 0;
  if (!music->bytes && !effect->bytes) { wasm_speech_clear_locked(); return false; }
  unsigned session = music->bytes ? music->session : effect->session;
  uint64_t epoch = wasm_speech_epoch(session);
  PET_AUDIO_REALTIME_SCOPE(speech_work);
  if (pet_resources_device_realtime_begin(&speech_work) != PET_RESOURCE_OK) {
    wasm_speech_clear_locked();
    return false;
  }
  int16_t *output = (int16_t *)pcm;
  bool have_music = music->bytes && wasm_clip_decode(music, output, true);
  bool have_effect = false;
  if (effect->bytes) {
    int16_t short_pcm[PET_P4_AUDIO_FRAME_BYTES / 2];
    have_effect = wasm_clip_decode(effect, have_music ? short_pcm : output, false);
    if (have_music && have_effect) {
      for (size_t i = 0; i < PET_P4_AUDIO_FRAME_BYTES / 2; ++i) {
        int mixed = (int)output[i] + short_pcm[i];
        output[i] = (int16_t)(mixed < -32768 ? -32768 : mixed > 32767 ? 32767 : mixed);
      }
    }
  }
  if (!epoch || epoch != wasm_speech_epoch(session) || (!have_music && !have_effect)) {
    wasm_speech_clear_locked();
    return false;
  }
  if (esp_codec_dev_write(g_speaker, pcm, PET_P4_AUDIO_FRAME_BYTES) != ESP_OK)
    wasm_speech_clear_locked();
  atomic_store(&g_wasm_speech_active, music->bytes || effect->bytes);
  return true;
}
#endif

/* One bounded local tone, consumed by the existing playback task at 16 kHz.
 * Capture, conversation and media streaming retain their existing priority. */
static atomic_uint g_wasm_tone;
static uint32_t g_wasm_phase, g_wasm_remaining, g_wasm_length, g_wasm_step, g_wasm_volume;
void pet_p4_wasm_trial_tone(int hz,int ms,int volume) {
  if(hz<0||hz>8000||ms<0||ms>2000||volume<0||volume>100)return;
  atomic_store(&g_wasm_tone,1u|((unsigned)hz<<1)|((unsigned)ms<<14)|((unsigned)volume<<25));
}
static void wasm_tone_render(int16_t *pcm) {
  for(unsigned i=0;i<320&&g_wasm_remaining;i++,g_wasm_remaining--){
    unsigned p=(g_wasm_phase>>8)&0xffffu;
    int wave=p<32768?(int)p-16384:49151-(int)p;
    unsigned age=g_wasm_length-g_wasm_remaining;
    unsigned envelope=age<64?age:64;
    if(g_wasm_remaining<envelope)envelope=g_wasm_remaining;
    int sample=pcm[i]+wave*(int)(envelope*g_wasm_volume)/(64*200);
    pcm[i]=(int16_t)(sample<-32768?-32768:sample>32767?32767:sample);
    g_wasm_phase+=g_wasm_step;
  }
}
static bool sfx_drain_step(uint8_t *pcm) {
  if(!g_stream_lock)return false;
  xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  bool blocked=atomic_load(&g_capture_requested)||atomic_load(&g_capture_active)
    ||atomic_load(&g_conversation)||atomic_load(&g_stream_active)||atomic_load(&g_music);
#if PET_P4_WASM_AUDIO
  if (wasm_speech_drain_locked(pcm, blocked)) {
    atomic_store(&g_wasm_tone, 0);
    atomic_store(&g_sfx_pending, 0);
    g_wasm_remaining = 0;
    pet_sfx_reset(&g_sfx_core);
    xSemaphoreGiveRecursive(g_stream_lock);
    return true;
  }
#endif
  unsigned tone=atomic_exchange(&g_wasm_tone,0);
  if(tone){
    g_wasm_remaining=g_wasm_length=((tone>>14)&2047u)*16;
    g_wasm_step=(((tone>>1)&8191u)*16777216ULL)/16000;
    g_wasm_volume=tone>>25;
    g_wasm_phase=0;
  }
  if(blocked)g_wasm_remaining=0;
  bool enabled=atomic_load(&g_sfx_enabled)||CEXT_ENABLED()||g_wasm_remaining;
  unsigned pending=atomic_exchange(&g_sfx_pending,0);
  if(blocked||!enabled){pet_sfx_reset(&g_sfx_core);(void)cext_mix_step((int16_t*)pcm,true);xSemaphoreGiveRecursive(g_stream_lock);return false;}
  for(unsigned p=0;p<PET_SFX_PRESETS;p++)if(pending&(1u<<p)&&atomic_load(&g_sfx_enabled))pet_sfx_trigger(&g_sfx_core,p);
  if(!pet_sfx_active(&g_sfx_core)&&!CEXT_PENDING()&&!g_wasm_remaining){xSemaphoreGiveRecursive(g_stream_lock);return false;}
  PET_AUDIO_REALTIME_SCOPE(sfx_work);
  if (pet_resources_device_realtime_begin(&sfx_work) != PET_RESOURCE_OK) {
    xSemaphoreGiveRecursive(g_stream_lock); return false;
  }
  pet_sfx_render(&g_sfx_core,(int16_t*)pcm,320,atomic_load(&g_sfx_volume));
  (void)cext_mix_step((int16_t*)pcm,false);
  wasm_tone_render((int16_t*)pcm);
  if(esp_codec_dev_write(g_speaker,pcm,640)!=ESP_OK){
    g_wasm_remaining=0;
    pet_sfx_reset(&g_sfx_core);
  }
  xSemaphoreGiveRecursive(g_stream_lock);
  return true;
}

void pet_p4_audio_instrument_set(bool active,unsigned effect,unsigned ambience) {
  atomic_store(&g_instrument_effect,effect>100?100:effect);
  atomic_store(&g_instrument_ambience,ambience>100?100:ambience);
  bool old=atomic_exchange(&g_instrument_enabled,active);
  if(old!=active) {
    atomic_store(&g_instrument_pending,0);atomic_store(&g_instrument_hit,false);
    atomic_fetch_add(&g_playback_generation,1);
    if(g_playback_queue)xQueueReset(g_playback_queue);
  }
}
bool pet_p4_audio_instrument_strike(uint64_t now_ms) {
  if(!atomic_load(&g_instrument_enabled) || atomic_load(&g_capture_requested)
     || atomic_load(&g_conversation) || !pet_p4_audio_playback_ready())return false;
  unsigned n=atomic_load(&g_instrument_pending);
  do {if(n>=4)return false;} while(!atomic_compare_exchange_weak(&g_instrument_pending,&n,n+1));
  pet_instrument_motion_t current=pet_p4_audio_instrument_motion(now_ms);
  atomic_store(&g_instrument_start_y,(int)(current.mallet_y*1024));
  atomic_store(&g_instrument_start_scale,(int)(current.fish_scale*1024));
  atomic_store(&g_instrument_hit_ms,(uint32_t)now_ms);atomic_store(&g_instrument_hit,true);
  return true;
}
uint32_t pet_p4_audio_instrument_age(uint64_t now_ms) {
  return atomic_load(&g_instrument_hit)?(uint32_t)now_ms-atomic_load(&g_instrument_hit_ms):1000;
}
pet_instrument_motion_t pet_p4_audio_instrument_motion(uint64_t now_ms) {
  return pet_instrument_motion_from(pet_p4_audio_instrument_age(now_ms),
    atomic_load(&g_instrument_start_y)/1024.0f,
    atomic_load(&g_instrument_start_scale)/1024.0f);
}
static bool instrument_drain_step(uint8_t *pcm) {
  if(!g_stream_lock)return false;
  xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  bool blocked=atomic_load(&g_capture_requested)||atomic_load(&g_capture_active)
    ||atomic_load(&g_conversation)||atomic_load(&g_stream_active)||atomic_load(&g_music);
  bool enabled=atomic_load(&g_instrument_enabled);
  bool render=!blocked && (enabled||g_instrument_core.gain>0);
  unsigned hits=atomic_exchange(&g_instrument_pending,0);
  if(blocked)pet_instrument_reset(&g_instrument_core);
  if(render) {
    PET_AUDIO_REALTIME_SCOPE(instrument_work);
    if (pet_resources_device_realtime_begin(&instrument_work) != PET_RESOURCE_OK) {
      xSemaphoreGiveRecursive(g_stream_lock); return false;
    }
    if(enabled)for(unsigned i=0;i<hits;i++)pet_instrument_strike(&g_instrument_core);
    pet_instrument_render(&g_instrument_core,(int16_t*)pcm,320,enabled,
      atomic_load(&g_instrument_effect),atomic_load(&g_instrument_ambience));
    if(esp_codec_dev_write(g_speaker,pcm,640)!=ESP_OK)pet_instrument_reset(&g_instrument_core);
  }
  xSemaphoreGiveRecursive(g_stream_lock);
  return render;
}
static void playback_task(void *arg) {
  (void) arg;
  uint8_t pcm[PET_P4_AUDIO_PLAYBACK_BUFFER_BYTES];
  pet_p4_audio_playback_request_t request;
  pet_instrument_reset(&g_instrument_core);
  while (true) {
    pet_p4_wdt_deadlock_feed(PET_DEADLOCK_PLAYBACK);
    if(fruit_drain_step(pcm)) {vTaskDelay(1);continue;}
    if(sfx_drain_step(pcm)) {vTaskDelay(1);continue;}
    if(instrument_drain_step(pcm)) {vTaskDelay(1);continue;}
    if (xQueueReceive(g_playback_queue, &request,
          atomic_load(&g_stream_active) ? 0 : pdMS_TO_TICKS(10)) != pdTRUE) {
      stream_drain_step(pcm, sizeof(pcm));
      /* Release the stream mutex to lower-priority USB RX between DMA writes.
       * Immediate reacquisition can starve play_chunk even with inheritance. */
      vTaskDelay(1);
      continue;
    }
    if (atomic_load(&g_fruit_enabled) || atomic_load(&g_sfx_enabled) || CEXT_ENABLED() || atomic_load(&g_instrument_enabled) || atomic_load(&g_music) || atomic_load_explicit(&g_stream_active, memory_order_acquire)
        || pet_p4_audio_conversation_active()) {
      /* 实时对话播放中：状态音效让路，不打断形象说话 */
      completion_cue_cancel_pending(&request,true);
      continue;
    }
    if (atomic_load_explicit(&g_playback_generation, memory_order_acquire)
        != request.generation) {
      completion_cue_cancel_pending(&request,false);
      continue;
    }
    PET_AUDIO_REALTIME_SCOPE(file_playback_work);
    if (status_cue_realtime_begin(&file_playback_work,&request) != PET_RESOURCE_OK) {
      TickType_t wait=pdMS_TO_TICKS(10);vTaskDelay(wait?wait:1);
      continue;
    }
    char fs_path[80];
    FILE *file = NULL;
    pet_fs_activity_t file_activity __attribute__((cleanup(pet_fs_activity_end)))={0};
    const uint8_t *shared_pcm = NULL;
    size_t shared_size = 0;
    /* The existing realtime ticket excludes appearance storage IO. Resolve an
     * independently persisted global override, shared by every appearance. */
    file_activity=pet_fs_activity_begin();
    if (pet_p4_asset_audio_override_path(request.family,fs_path,sizeof(fs_path))) {
      file=fopen(fs_path,"rb");
      if(file)request.audio_custom=true;
    }
    /* Status cues use the global bank or immutable system defaults. Video
     * manifests and appearance-local WAV files do not select these sounds. */
    /* Existing packs may still contain shipped defaults. Migrate by content,
     * never by filename: an uploaded custom WAV can use that same filename. */
    if (file && !request.audio_custom && pet_p4_system_cue_family(request.family)) {
      uint64_t checksum = UINT64_C(0xcbf29ce484222325);
      size_t count, total = 0;
      while ((count = fread(pcm, 1, sizeof(pcm), file)) > 0) {
        checksum = fnv1a64_update(checksum, pcm, count);
        total += count;
        if (total > PET_P4_AUDIO_PLAYBACK_MAX_PCM_BYTES + 4096) break;
      }
      if (!ferror(file) && pet_p4_system_cue_legacy(request.family, checksum)) {
        fclose(file); file = NULL;
      } else rewind(file);
    }
    uint32_t remaining = 0;
    if (file && !wav_seek_pcm(file, &remaining)) { fclose(file); file = NULL; }
    if (!file) pet_fs_activity_end(&file_activity);
    if (!file && pet_p4_system_cue_pcm(request.family, &shared_pcm, &shared_size)) {
      remaining = (uint32_t)shared_size;
    }
    if (!file && !shared_pcm) {
      continue;
    }

#if PET_P4_SYSTEM_WIFI
    xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
    if (atomic_load(&g_wifi_audio_owner) || atomic_load(&g_playback_generation) != request.generation) {
      xSemaphoreGiveRecursive(g_stream_lock);
      if (file) fclose(file);
      continue;
    }
#endif
    atomic_store_explicit(&g_playback_active, true, memory_order_release);
#if PET_P4_SYSTEM_WIFI
    xSemaphoreGiveRecursive(g_stream_lock);
#endif
    pet_p4_audio_send_status();
    ESP_LOGI(TAG, "playing P4 audio family=%s bytes=%u", request.family, (unsigned int) remaining);
    bool ok = true;
    while (remaining > 0
           && atomic_load_explicit(&g_playback_generation, memory_order_acquire)
                == request.generation) {
      size_t wanted = remaining < sizeof(pcm) ? remaining : sizeof(pcm);
      size_t count = wanted;
      if (file) count = fread(pcm, 1, wanted, file);
      else { memcpy(pcm, shared_pcm, wanted); shared_pcm += wanted; }
#if PET_P4_SYSTEM_WIFI
      xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
      if (atomic_load(&g_wifi_audio_owner) || atomic_load(&g_playback_generation) != request.generation) {
        xSemaphoreGiveRecursive(g_stream_lock);
        break;
      }
#endif
      bool wrote = count == wanted && esp_codec_dev_write(g_speaker, pcm, (int) count) == ESP_OK;
#if PET_P4_SYSTEM_WIFI
      xSemaphoreGiveRecursive(g_stream_lock);
#endif
      if (!wrote) {
        ok = false;
        break;
      }
      remaining -= (uint32_t) count;
    }
    if (file) fclose(file);
    pet_fs_activity_end(&file_activity);
    atomic_store_explicit(&g_playback_active, false, memory_order_release);
    pet_p4_audio_send_status();
    if (!ok) ESP_LOGW(TAG, "P4 audio playback failed family=%s", request.family);
  }
}

#include "pet_foreground_hardware.h"

static portMUX_TYPE g_meter_lock = portMUX_INITIALIZER_UNLOCKED;
static pet_foreground_hardware_t g_meter;

static bool meter_available(void) {
  return pet_p4_audio_ready() && pet_p4_audio_enabled()
    && !atomic_load(&g_capture_requested) && !atomic_load(&g_capture_active)
    && !atomic_load(&g_conversation) && !atomic_load(&g_conversation_starting)
    && !atomic_load(&g_stream_active) && !pet_p4_audio_stream_playing() && !pet_p4_audio_music_active()
#if PET_P4_SYSTEM_WIFI
    && !atomic_load(&g_wifi_audio_owner)
#endif
    ;
}

void pet_p4_audio_meter_select(uint32_t owner) {
  portENTER_CRITICAL(&g_meter_lock);
  pet_hw_select(&g_meter, owner);
  portEXIT_CRITICAL(&g_meter_lock);
}

void pet_p4_audio_meter_shown(uint32_t owner, uint64_t now_ms) {
  portENTER_CRITICAL(&g_meter_lock);
  if (owner && owner == g_meter.owner) {
    if (!g_meter.shown_ms) g_meter.shown_ms = now_ms;
    g_meter.last_frame_ms = now_ms;
  }
  portEXIT_CRITICAL(&g_meter_lock);
}

void pet_p4_audio_meter_key(uint32_t owner, bool down, bool click, uint64_t event_ms) {
  bool available = meter_available();
  portENTER_CRITICAL(&g_meter_lock);
  bool start = false;
  if (owner && owner == g_meter.owner) {
    bool stopping = g_meter.running;
    if (pet_hw_key(&g_meter, down, click, event_ms, available) && !stopping)
      start = g_meter.running = true;
  }
  portEXIT_CRITICAL(&g_meter_lock);
  if (start) xTaskNotifyGive(g_audio_task);
}

int pet_p4_audio_meter_read(uint32_t owner) {
  portENTER_CRITICAL(&g_meter_lock);
  int value = owner && owner == g_meter.owner && g_meter.running ? (int)g_meter.level
    : owner == g_meter.owner && g_meter.busy ? -2 : -1;
  portEXIT_CRITICAL(&g_meter_lock);
  return value;
}

// Only the existing physical microphone worker reads the codec. A separate stack
// frame keeps these samples out of the voice path even after a failed/short read.
static void meter_work(void) {
  int16_t samples[PET_P4_AUDIO_FRAME_BYTES / sizeof(int16_t)];
  PET_AUDIO_REALTIME_SCOPE(work);
  for (;;) {
    portENTER_CRITICAL(&g_meter_lock);
    if (!g_meter.running) { portEXIT_CRITICAL(&g_meter_lock); return; }
    uint64_t now_ms = (uint64_t)esp_timer_get_time() / 1000;
    if (g_meter.running && now_ms > g_meter.last_frame_ms + 1200) pet_hw_revoke(&g_meter, true);
    bool running = g_meter.running;
    uint32_t generation = g_meter.generation;
    portEXIT_CRITICAL(&g_meter_lock);
    if (!running) return;
    bool admitted = work.serial || pet_resources_device_realtime_begin(&work) == PET_RESOURCE_OK;
    bool ok = admitted && meter_available() && esp_codec_dev_read(g_microphone, samples, sizeof(samples)) == ESP_OK;
    unsigned level = ok ? pet_mic_peak(samples, sizeof(samples) / sizeof(*samples)) : 0;
    volatile int16_t *wipe = samples;
    for (size_t i = 0; i < sizeof(samples) / sizeof(*samples); ++i) wipe[i] = 0;
    ok = ok && meter_available();
    portENTER_CRITICAL(&g_meter_lock);
    if (g_meter.running && generation == g_meter.generation) {
      if (ok) g_meter.level = level;
      else pet_hw_revoke(&g_meter, true);
    }
    portEXIT_CRITICAL(&g_meter_lock);
  }
}

static void audio_task(void *arg) {
  (void) arg;
  uint8_t pcm[PET_P4_AUDIO_FRAME_BYTES];
  bool binary_ptt = false;
  while (true) {
    /* No polling or extra task. The next recording supersedes the prior
     * replay window immediately, otherwise wipe it after a single timeout. */
    unsigned notified = ulTaskNotifyTake(pdTRUE, binary_ptt ? pdMS_TO_TICKS(PTT_END_GRACE_MS) : portMAX_DELAY);
    if (binary_ptt) {
      ptt_retire();
      binary_ptt = false;
    }
    if (!notified) continue;
    meter_work();
    PET_AUDIO_REALTIME_SCOPE(capture_work);
    bool session_queue_empty = false;
    char capture_owner[sizeof(g_capture_owner)];
    voice_selection_t selection;
    uint32_t feedback_token = 0;
    if (!capture_worker_take(&capture_work, &session_queue_empty, capture_owner, &feedback_token, &selection)) {
      continue;
    }

    char session_id[64];
    uint32_t session_sequence = atomic_fetch_add_explicit(
      &g_session_sequence, 1U, memory_order_relaxed
    ) + 1U;
    uint64_t started_ms = (uint64_t) (esp_timer_get_time() / 1000ULL);
    uint64_t stream_checksum = 0xcbf29ce484222325ULL;
    uint64_t total_bytes = 0;
    uint32_t chunks = 0;
    const char *reason = "released";
    snprintf(session_id, sizeof(session_id), "p4-audio-%llu-%u",
             (unsigned long long) started_ms, (unsigned int) session_sequence);
    uint64_t next_meter_ms = started_ms;
    if (feedback_token) {
      portENTER_CRITICAL(&g_voice_meter_lock);
      g_voice_meter = (pet_voice_meter_t){.token = feedback_token};
      memcpy(g_voice_meter.capture_id, session_id, strlen(session_id) + 1);
      portEXIT_CRITICAL(&g_voice_meter_lock);
    }
    atomic_store(&g_capture_tx_last_us, 0);
    atomic_store(&g_capture_tx_max_us, 0);
#if PET_P4_SYSTEM_WIFI
    const bool wifi_ptt = !strcmp(capture_owner, wifi_ptt_label);
    const bool wifi_capture = wifi_ptt || !strcmp(capture_owner, wifi_capture_label);
    const unsigned wifi_owner = wifi_capture ? atomic_load(&g_wifi_audio_owner) : 0;
    if (!wifi_capture)
#endif
    {
      binary_ptt = feedback_token && !capture_owner[0] && !pet_p4_audio_conversation_active() && ptt_open();
      send_audio_begin(session_id, session_queue_empty, capture_owner, feedback_token, &selection, binary_ptt);
    }

    while (capture_worker_current(capture_work)) {
#if PET_P4_SYSTEM_WIFI
      if (wifi_ptt && !pet_p4_lan_voice_mic_allowed()) {
        capture_worker_cancel(capture_work);
        break;
      }
#endif
      uint64_t now_ms = (uint64_t) (esp_timer_get_time() / 1000ULL);
      bool conversation = atomic_load_explicit(&g_conversation, memory_order_acquire);
      if (atomic_load(&g_conversation_starting)) { vTaskDelay(1); continue; }
      char conversation_session[64];
      conversation_session_copy(conversation_session);
      if (conversation && !atomic_load(&g_conversation_half_duplex) && pet_p4_afe_preparing()) {
        (void) pet_p4_afe_prepare();
        pet_p4_audio_send_status();
      }
#if PET_P4_CONVERSATION_VIDEO
      /* The pending/capture actor blocks video through microphone/AEC setup.
       * Only this physical worker may relax its own exact reservation. */
      (void)pet_resources_device_realtime_video_ready(capture_work,
        conversation ? (!atomic_load(&g_conversation_starting)
          &&(atomic_load(&g_conversation_half_duplex)||pet_p4_afe_ready()))
          : pet_p4_audio_ptt_video_ready());
#endif
      if (!conversation && (now_ms - started_ms >= PET_P4_AUDIO_MAX_CAPTURE_MS ||
          (feedback_token && chunks >= PET_P4_AUDIO_MAX_CAPTURE_MS / PET_P4_AUDIO_FRAME_MS))) {
        reason = "timeout";
        capture_worker_cancel(capture_work);
        break;
      }
      int read_result = esp_codec_dev_read(g_microphone, pcm, sizeof(pcm));
#if PET_P4_SYSTEM_WIFI
      /* Release may cancel this worker during a failed codec read. Latch
       * the failure for its exact PTT owner before checking cancellation. */
      if (wifi_ptt && read_result != ESP_OK && wifi_owner &&
          wifi_owner == atomic_load(&g_wifi_audio_owner)) atomic_store(&g_wifi_audio_fault, true);
#endif
      if (!capture_worker_current(capture_work)) break;
      if (read_result != ESP_OK) {
        reason = "read_error";
#if PET_P4_SYSTEM_WIFI
        if (!wifi_capture)
#endif
        send_audio_error(capture_owner, session_id, "codec_read_failed", "device PCM read failed");
        capture_worker_cancel(capture_work);
        break;
      }
      char current_session[64];
      conversation_session_copy(current_session);
      if (atomic_load(&g_conversation_starting)
          || conversation != pet_p4_audio_conversation_active()
          || strcmp(current_session, conversation_session) != 0) continue;
      if (feedback_token && !conversation && now_ms >= next_meter_ms) {
        uint8_t level = pet_voice_pcm_level(pcm, sizeof(pcm));
        portENTER_CRITICAL(&g_voice_meter_lock);
        memmove(g_voice_meter.bars, g_voice_meter.bars + 1, PET_VOICE_BARS - 1);
        g_voice_meter.bars[PET_VOICE_BARS - 1] = level;
        portEXIT_CRITICAL(&g_voice_meter_lock);
        next_meter_ms = now_ms + PET_VOICE_METER_INTERVAL_MS;
      }
      bool processed = conversation && !atomic_load(&g_conversation_half_duplex) && pet_p4_afe_ready();
      if (processed && !pet_p4_afe_feed((const int16_t *)pcm)) processed = false;
      if (!capture_worker_current(capture_work)) break;
      conversation_session_copy(current_session);
      if (atomic_load(&g_conversation_starting)
          || conversation != pet_p4_audio_conversation_active()
          || strcmp(current_session, conversation_session) != 0) continue;
      if (conversation && !processed && !atomic_load(&g_conversation_half_duplex)) {
        atomic_store(&g_conversation_half_duplex, true);
        (void) conversation_mic_gain(false);
#if PET_P4_SYSTEM_WIFI
        if (!wifi_capture)
#endif
        {
          pet_p4_audio_diagnostic("aec_fallback", session_id, 0, false);
          pet_p4_audio_send_status();
        }
        /* Fail closed: do not transmit raw echo even while the PC's stop
         * command is still in flight. A new entry can rebuild DSP once. */
        reason = "aec_unavailable";
        capture_worker_cancel(capture_work);
        break;
      }
      if (playback_gates_capture(now_ms)) {
        /* 半双工：形象说话时麦克风帧只读不发，避免自己听见自己 */
        bool ignored_speech;
        while (processed && pet_p4_afe_take((int16_t *)pcm, &ignored_speech)) {}
        continue;
      }
      bool speech = false;
      if (processed && !pet_p4_afe_take((int16_t *)pcm, &speech)) continue;
      do {
      if (!capture_worker_current(capture_work)) break;
#if PET_P4_SYSTEM_WIFI
      if (wifi_capture) {
        /* No USB fallback. This frame belongs to the worker's original route
         * even when the network closes during a codec read. */
        bool prefetch = false;
        if ((wifi_ptt ? pet_p4_lan_voice_mic_allowed() : processed) &&
            wifi_owner && xSemaphoreTake(g_wifi_audio_tap_lock, 0) == pdTRUE) {
          if (g_wifi_audio_tap && wifi_owner == atomic_load(&g_wifi_audio_owner) &&
              !atomic_load(&g_wifi_audio_fault) && capture_worker_current(capture_work))
            prefetch = g_wifi_audio_tap(g_wifi_audio_ctx, wifi_owner, (uint64_t)esp_timer_get_time() / 1000, pcm, speech);
          xSemaphoreGive(g_wifi_audio_tap_lock);
        }
#if PET_P4_CONVERSATION_VIDEO
        if (wifi_ptt) atomic_store_explicit(&g_ptt_pcm_ready, prefetch, memory_order_release);
#else
        (void)prefetch;
#endif
        continue;
      }
#endif
      uint64_t tx_started_us = esp_timer_get_time();
      // Only a wired main-screen button hold owns a feedback token. Use
      // this capture's snapshot, never the next request's global metadata.
      bool sent = binary_ptt
        ? (!conversation && !processed && !conversation_session[0] && ptt_send_frame(chunks, pcm))
        : send_audio_chunk(capture_owner, session_id, chunks, pcm, sizeof(pcm),
                                   processed, speech, conversation_session,
                                   feedback_token != 0 && !conversation);
      uint64_t tx_elapsed = (uint64_t)esp_timer_get_time() - tx_started_us;
      unsigned tx_us = tx_elapsed > UINT32_MAX ? UINT32_MAX : (unsigned)tx_elapsed;
      atomic_store(&g_capture_tx_last_us, tx_us);
      if (tx_us > atomic_load(&g_capture_tx_max_us)) atomic_store(&g_capture_tx_max_us, tx_us);
      if (!sent) {
        reason = "capture_tx_failed";
        send_audio_error(capture_owner, session_id, "capture_tx_failed", "PCM frame could not be queued for USB");
        capture_worker_cancel(capture_work);
        break;
      }
#if PET_P4_CONVERSATION_VIDEO
      /* Only the live worker that has already emitted PCM may admit a cached
       * animation. Startup, playback and the storage lane stay protected. */
      if (!conversation && !pet_p4_audio_conversation_active()
          && !atomic_load(&g_conversation_starting)) {
        atomic_store_explicit(&g_ptt_pcm_ready, true, memory_order_release);
      }
#endif
      stream_checksum = fnv1a64_update(stream_checksum, pcm, sizeof(pcm));
      total_bytes += sizeof(pcm);
      chunks += 1;
      } while (processed && pet_p4_afe_take((int16_t *)pcm, &speech));
    }
    const bool cancelled_button = atomic_load(&g_button_capture_cancelled);
    if (cancelled_button) reason = "cancelled";
    else if (!atomic_load_explicit(&g_enabled, memory_order_acquire)) reason = "disabled";
    if (feedback_token) {
      portENTER_CRITICAL(&g_voice_meter_lock);
      g_voice_meter.ended = true;
      g_voice_meter.failed = strcmp(reason, "released") && strcmp(reason, "timeout");
      portEXIT_CRITICAL(&g_voice_meter_lock);
    }
#if PET_P4_CONVERSATION_VIDEO
    atomic_store_explicit(&g_ptt_pcm_ready, false, memory_order_release);
#endif
#if PET_P4_SYSTEM_WIFI
    if (wifi_capture) mbedtls_platform_zeroize(pcm, sizeof(pcm));
    else
#endif
    {
      // Do not let the final receipt overtake queued frames, or let the next
      // capture borrow this session's transmitter.
      while (atomic_load(&g_usb_capture_tx_pending)) vTaskDelay(1);
      /* Old JSON receivers accept any checksum-valid End, regardless of
       * reason. Only the negotiated binary receiver rejects cancelled End. */
      if (cancelled_button && !binary_ptt)
        send_audio_error(capture_owner, session_id, "ptt_cancelled", "按键录音已取消");
      else
        send_audio_end(capture_owner, session_id, reason, chunks, total_bytes, stream_checksum, binary_ptt);
    }
    capture_worker_done();
    pet_p4_audio_send_status();
  }
}

esp_err_t pet_p4_audio_init(
  const char *board_device_id,
  pet_p4_send_line_fn send_line,
  void *ctx
) {
  if (pet_p4_audio_ready() || pet_p4_audio_playback_ready()) return ESP_OK;
  pet_p4_audio_set_transport(send_line, ctx);
  snprintf(g_board_device_id, sizeof(g_board_device_id), "%s",
           board_device_id && board_device_id[0] ? board_device_id : "p4-unknown");
  esp_err_t i2c_err = bsp_i2c_init();
  i2c_master_bus_handle_t i2c_bus = bsp_i2c_get_handle();
  if (i2c_err != ESP_OK || !i2c_bus) {
    ESP_LOGW(TAG, "audio I2C bus unavailable: %s", esp_err_to_name(i2c_err));
    return i2c_err == ESP_OK ? ESP_ERR_INVALID_STATE : i2c_err;
  }

  bool initialized = false;
  bool es8311_duplex = false;
  esp_err_t es7210_probe = i2c_master_probe(
    i2c_bus, PET_P4_ES7210_I2C_ADDRESS, 100
  );
  esp_err_t es8311_probe = i2c_master_probe(
    i2c_bus, PET_P4_ES8311_I2C_ADDRESS, 100
  );
  bool es8311_available = es8311_probe == ESP_OK;
  if (es7210_probe == ESP_OK) {
    g_microphone = bsp_audio_codec_microphone_init();
    if (g_microphone) g_microphone_codec = "ES7210";
  } else if (es8311_available) {
    g_microphone = bsp_audio_codec_es8311_duplex_init();
    if (g_microphone) {
      g_speaker = g_microphone;
      g_microphone_codec = "ES8311";
      es8311_duplex = true;
      ESP_LOGI(TAG, "using ES8311 ADC/DAC fallback");
    }
  } else {
    ESP_LOGW(TAG, "ES7210 not detected at I2C address 0x%02X: %s",
             PET_P4_ES7210_I2C_ADDRESS, esp_err_to_name(es7210_probe));
    ESP_LOGW(TAG, "ES8311 not detected at I2C address 0x%02X: %s",
             PET_P4_ES8311_I2C_ADDRESS, esp_err_to_name(es8311_probe));
    ESP_LOGI(TAG, "no supported audio codec detected; audio features disabled");
  }

  esp_codec_dev_sample_info_t format = {
    .sample_rate = PET_P4_AUDIO_SAMPLE_RATE,
    .channel = PET_P4_AUDIO_CHANNELS,
    .bits_per_sample = PET_P4_AUDIO_BITS_PER_SAMPLE,
  };
  if (g_microphone) {
    int gain_result = esp_codec_dev_set_in_gain(g_microphone, 30.0f);
    if (gain_result != ESP_OK) ESP_LOGW(TAG, "microphone gain setup failed: %d", gain_result);
    int open_result = esp_codec_dev_open(g_microphone, &format);
    if (open_result == ESP_OK
        // PCM deadlines must precede H.264 decode/pack (priorities 17/16).
        // Pin floating-point DSP away from the decoder's core-1 worker.
        && xTaskCreatePinnedToCore(audio_task, "pet_p4_audio", 8192, NULL, 18, &g_audio_task, 0) == pdPASS) {
      usb_capture_tx_init();
      atomic_store_explicit(&g_enabled, true, memory_order_release);
      atomic_store_explicit(&g_ready, true, memory_order_release);
      initialized = true;
      ESP_LOGI(TAG, "%s microphone ready: %d Hz, %d-bit mono", g_microphone_codec,
               PET_P4_AUDIO_SAMPLE_RATE, PET_P4_AUDIO_BITS_PER_SAMPLE);
    } else {
      ESP_LOGW(TAG, "%s microphone open/task setup failed: %d", g_microphone_codec,
               open_result);
      if (open_result == ESP_OK) esp_codec_dev_close(g_microphone);
      g_microphone = NULL;
      g_microphone_codec = "unavailable";
    }
  }

  if (!g_speaker && es8311_available) g_speaker = bsp_audio_codec_speaker_init();
  if (g_speaker) {
    unsigned master_boot_volume = pet_audio_volume_boot_load();
    g_stream_lock = xSemaphoreCreateRecursiveMutex();
    g_stream_ingress_lock = xSemaphoreCreateMutex();
    int open_result = esp_codec_dev_open(g_speaker, &format);
    int volume_result = open_result == ESP_OK && g_stream_lock
      ? pet_audio_volume_attach(g_speaker, g_stream_lock, i2c_bus) : ESP_ERR_INVALID_STATE;
    g_playback_queue = open_result == ESP_OK
      ? xQueueCreate(1, sizeof(pet_p4_audio_playback_request_t))
      : NULL;
    if (volume_result == ESP_OK && open_result == ESP_OK && g_playback_queue && g_stream_lock && g_stream_ingress_lock
        && xTaskCreatePinnedToCore(playback_task, "pet_p4_playback", 8192, NULL, 18, &g_playback_task, 0)
          == pdPASS) {
      pet_p4_behavior_init(&g_playback_behavior);
      atomic_store_explicit(&g_playback_ready, true, memory_order_release);
      initialized = true;
      ESP_LOGI(TAG, "ES8311 speaker ready: %d Hz, %d-bit mono volume=%d%s",
               PET_P4_AUDIO_SAMPLE_RATE, PET_P4_AUDIO_BITS_PER_SAMPLE,
               (int)master_boot_volume, es8311_duplex ? " duplex" : "");
    } else {
      ESP_LOGW(TAG, "ES8311 speaker open/task setup failed volume=%d open=%d queue=%d",
               volume_result, open_result, g_playback_queue ? 1 : 0);
      if (g_playback_queue) {
        vQueueDelete(g_playback_queue);
        g_playback_queue = NULL;
      }
      if (open_result == ESP_OK) esp_codec_dev_close(g_speaker);
      g_speaker = NULL;
    }
  }
  return initialized ? ESP_OK : ESP_FAIL;
}

bool pet_p4_audio_ready(void) {
  return atomic_load_explicit(&g_ready, memory_order_acquire);
}

bool pet_p4_audio_enabled(void) {
  return atomic_load_explicit(&g_enabled, memory_order_acquire);
}

bool pet_p4_audio_active(void) {
  return atomic_load_explicit(&g_capture_active, memory_order_acquire);
}

const char *pet_p4_audio_codec_name(void) {
  return pet_p4_audio_ready() ? g_microphone_codec : "unavailable";
}

bool pet_p4_audio_playback_ready(void) {
  return atomic_load_explicit(&g_playback_ready, memory_order_acquire);
}

bool pet_p4_audio_playback_active(void) {
#if PET_P4_WASM_AUDIO
  if (atomic_load(&g_wasm_speech_active)) return true;
#endif
  return atomic_load_explicit(&g_playback_active, memory_order_acquire);
}

static bool audio_activity_pending(void) {
  return atomic_load(&g_capture_requested) || pet_p4_audio_active()
      || atomic_load(&g_conversation_starting) || pet_p4_audio_conversation_active()
      || atomic_load(&g_stream_active) || pet_p4_audio_stream_playing()
      || pet_p4_audio_music_active() || pet_p4_audio_playback_active()
      || atomic_load(&g_fruit_enabled) || atomic_load(&g_instrument_enabled)
      || atomic_load(&g_fruit_pending) || atomic_load(&g_instrument_pending)
      || atomic_load(&g_sfx_pending)
      || (g_playback_queue && uxQueueMessagesWaiting(g_playback_queue));
}

static bool audio_idle_with_timeout(TickType_t wait_ticks) {
  if (!g_stream_lock || audio_activity_pending()
      || xSemaphoreTakeRecursive(g_stream_lock,wait_ticks)!=pdTRUE) return false;
  /* A capture or playback request may have arrived while taking the lock.
   * Inspect the voice tails under the speaker worker's lock, without I/O. */
  bool idle=!audio_activity_pending() && !pet_sfx_active(&g_sfx_core)
      && !CEXT_PENDING() && g_instrument_core.gain<=0;
  xSemaphoreGiveRecursive(g_stream_lock);
  return idle;
}

bool pet_p4_audio_master_idle(void) {
  return audio_idle_with_timeout(0);
}

bool pet_p4_audio_install_idle(void) {
  /* Even an idle speaker polls its queues under this mutex. Allow a short
   * handoff across a tick boundary, but never admit on timeout. */
  return audio_idle_with_timeout(2);
}

static bool completion_active(const char *state) {
  const char *s=pet_p4_canonical_lifecycle(state);
  return !strcmp(s,"working")||!strcmp(s,"speaking")||!strcmp(s,"waiting_user");
}
static pet_task_cue_t completion_outcome(const char *state) {
  const char *lifecycle = pet_p4_canonical_lifecycle(state);
  if (!strcmp(lifecycle, "done")) return PET_TASK_CUE_DONE;
  if (!strcmp(lifecycle, "error")) return PET_TASK_CUE_ERROR;
  return PET_TASK_CUE_NONE;
}
static const char *completion_agent(const pet_p4_runtime_state_t *state) {
  return state->current_session_agent[0]?state->current_session_agent:state->active_agent;
}
static void completion_cue_observe(const pet_p4_runtime_state_t *state,unsigned long long now_ms) {
  const char *agent=completion_agent(state);
  unsigned count=state->session_queue_count<PET_P4_SESSION_QUEUE_MAX?state->session_queue_count:PET_P4_SESSION_QUEUE_MAX;
  portENTER_CRITICAL(&g_status_cue_mux);
  pet_completion_snapshot_begin(&g_completion_cues);
  for(unsigned i=0;i<count;i++)pet_completion_snapshot_present(&g_completion_cues,agent,state->session_queue[i].id);
  if(!count)pet_completion_snapshot_present(&g_completion_cues,agent,state->current_session_id);
  for (unsigned i = 0; i < count; i++) {
    const pet_p4_session_queue_item_t *item = &state->session_queue[i];
    pet_completion_observe(&g_completion_cues, agent, item->id, item->transition_revision,
      completion_active(item->state), completion_outcome(item->state));
  }
  if (!count) {
    const char *lifecycle = pet_p4_state_effective_lifecycle(state, now_ms);
    pet_completion_observe(&g_completion_cues, agent, state->current_session_id, 0,
      completion_active(lifecycle), completion_outcome(lifecycle));
  }
  pet_completion_snapshot_end(&g_completion_cues);
  portEXIT_CRITICAL(&g_status_cue_mux);
}
void pet_p4_audio_process(
  const pet_p4_runtime_state_t *state,
  unsigned long long now_ms
) {
  if (!state) return;
  completion_cue_observe(state,now_ms);
  if(state->asset_transfer_active||pet_p4_appearance_active()||status_cue_deferred()) {
    atomic_store_explicit(&g_status_cue_recheck,true,memory_order_release);
    return;
  }
  if (!pet_p4_audio_playback_ready() || !g_playback_queue) return;
  /* Listening/working animation changes must not play status WAVs into the microphone.
   * Those cues also gate half-duplex capture and can suppress an entire user utterance. */
  if (atomic_load(&g_instrument_enabled) || pet_p4_audio_conversation_active()
      || atomic_load_explicit(&g_stream_active, memory_order_acquire)) return;
  /* Never replace an event cue (for example session_terminated) with an
   * inferred lifecycle cue while the event cue is still playing. */
  if (pet_p4_audio_playback_active()) return;
  const char *lifecycle = pet_p4_canonical_lifecycle(pet_p4_state_effective_lifecycle(state, now_ms));
  if (strcmp(lifecycle, "reply_complete") == 0) return;
  const pet_p4_session_queue_item_t *current_session = NULL;
  for (unsigned i = 0; i < state->session_queue_count && i < PET_P4_SESSION_QUEUE_MAX; i += 1) {
    if (state->current_session_id[0]
        && strcmp(state->session_queue[i].id, state->current_session_id) == 0) {
      current_session = &state->session_queue[i];
      break;
    }
  }
  if (!current_session && state->current_session_index < state->session_queue_count) {
    current_session = &state->session_queue[state->current_session_index];
  }
  const char *session_key = current_session
    ? current_session->id
    : state->current_session_id;
  unsigned long long session_revision = current_session
    ? current_session->transition_revision
    : 0;
  int index = pet_p4_behavior_select(
    &g_playback_behavior,
    &state->asset_catalog,
    lifecycle,
    state->asset_revision,
    now_ms
  );
  const pet_p4_asset_entry_t *entry = index >= 0 && index < state->asset_catalog.count
    ? &state->asset_catalog.entries[index] : NULL;
  const char *family = (pet_p4_system_cue_family(lifecycle) || pet_audio_patch_global_enabled(lifecycle)) ? lifecycle : entry ? entry->family : "";
  /* Status cues do not depend on a matching animation being installed. */
  if (entry && strcmp(entry->family, family)) entry = NULL;
  /* Storage can request a recheck without changing the task result. */
  pet_task_cue_t outcome = completion_outcome(family);
  bool completion_guarded = outcome != PET_TASK_CUE_NONE;
  if(completion_guarded) {
    portENTER_CRITICAL(&g_status_cue_mux);
    bool due=pet_completion_due(&g_completion_cues,completion_agent(state),session_key,outcome,session_revision,
      atomic_load_explicit(&g_playback_generation,memory_order_acquire));
    portEXIT_CRITICAL(&g_status_cue_mux);
    if(!due) {
      atomic_fetch_add(&g_completion_cue_suppressed,1U);
      /* Keep presentation bookkeeping without allocating a new playback generation. */
      snprintf(g_playback_family,sizeof(g_playback_family),"%s",family);
      snprintf(g_playback_session_key,sizeof(g_playback_session_key),"%s",session_key);
      g_playback_session_revision=session_revision;g_playback_asset_revision=state->asset_revision;
      /* A worker can cancel an unstarted pending cue and publish recheck after
       * due was read. Never erase that wake-up on this no-admission path. */
      return;
    }
  }
  if (g_playback_asset_revision == state->asset_revision
      && strcmp(g_playback_family, family) == 0
      && strcmp(g_playback_session_key, session_key) == 0
      && g_playback_session_revision == session_revision
      && (!atomic_load_explicit(&g_status_cue_recheck,memory_order_acquire)
          || (!completion_guarded && atomic_load(&g_status_cue_started_generation)
              == atomic_load(&g_status_cue_generation)))) {
    return;
  }

  atomic_store_explicit(&g_status_cue_recheck,false,memory_order_release);
  snprintf(g_playback_family, sizeof(g_playback_family), "%s", family);
  snprintf(g_playback_session_key, sizeof(g_playback_session_key), "%s", session_key);
  g_playback_session_revision = session_revision;
  g_playback_asset_revision = state->asset_revision;
  unsigned int generation = atomic_fetch_add_explicit(
    &g_playback_generation, 1U, memory_order_acq_rel
  ) + 1U;
  if (!family[0]) return;
  if (!pet_p4_system_cue_family(family) && !pet_audio_patch_global_enabled(family)) return;

  pet_p4_audio_playback_request_t request;
  memset(&request, 0, sizeof(request));
  snprintf(request.family, sizeof(request.family), "%s", family);
  if (entry) {
    snprintf(request.logical_path, sizeof(request.logical_path), "%s", entry->audio_path);
    request.audio_custom = entry->audio_custom;
  }
  request.generation = generation;
  request.completion_guarded=completion_guarded;
  if(completion_guarded) {
    portENTER_CRITICAL(&g_status_cue_mux);
    bool reserved=pet_completion_reserve(&g_completion_cues,completion_agent(state),session_key,outcome,session_revision,generation);
    portEXIT_CRITICAL(&g_status_cue_mux);
    if(!reserved)return;
  }
  atomic_store(&g_status_cue_generation, generation);
  if(status_cue_enqueue(&request)) {
    if(completion_guarded)atomic_fetch_add(&g_completion_cue_queued,1U);
  } else completion_cue_cancel_pending(&request,true);
}

esp_err_t pet_p4_audio_play_event_cue(const char *family) {
  if (!family || !pet_p4_system_cue_family(family)) return ESP_ERR_INVALID_ARG;
#if PET_P4_WASM_AUDIO
  if (atomic_load(&g_wasm_speech_active)) return ESP_ERR_INVALID_STATE;
#endif
  if (!pet_p4_audio_playback_ready() || !g_playback_queue || status_cue_deferred()) return ESP_ERR_INVALID_STATE;
  pet_p4_audio_playback_request_t request;
  memset(&request, 0, sizeof(request));
  snprintf(request.family, sizeof(request.family), "%s", family);
  request.audio_custom = false;
  request.generation = atomic_fetch_add_explicit(
    &g_playback_generation, 1U, memory_order_acq_rel
  ) + 1U;
  return status_cue_enqueue(&request)?ESP_OK:ESP_ERR_INVALID_STATE;
}

esp_err_t pet_p4_audio_set_enabled(bool enabled);
static esp_err_t audio_set_enabled(bool enabled);
#if PET_P4_SYSTEM_WIFI
static bool audio_wired_lock(void);
static void audio_wired_unlock(void);
#endif

esp_err_t pet_p4_audio_set_enabled(bool enabled) {
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#endif
  const esp_err_t result = audio_set_enabled(enabled);
#if PET_P4_SYSTEM_WIFI
  audio_wired_unlock();
#endif
  return result;
}

static void audio_stream_flush_locked(void);

static esp_err_t audio_set_enabled(bool enabled) {
  if (!pet_p4_audio_ready()) return ESP_ERR_INVALID_STATE;
  atomic_store_explicit(&g_enabled, enabled, memory_order_release);
  if (!enabled) capture_request_cancel();
  pet_p4_audio_send_status();
  return ESP_OK;
}

static esp_err_t audio_capture_start(bool session_queue_empty, const char *owner, bool conversation,
                                     uint32_t feedback_token, const voice_selection_t *selection) {
  if(!owner||strlen(owner)>=sizeof(g_capture_owner))return ESP_ERR_INVALID_ARG;
  if(!conversation&&owner[0]&&(atomic_load(&g_capture_active)||pet_p4_audio_conversation_active()))return ESP_ERR_INVALID_STATE;
  if (!pet_p4_audio_ready() || !pet_p4_audio_enabled()) return ESP_ERR_INVALID_STATE;
  PET_AUDIO_REALTIME_SCOPE(request);
  if (pet_resources_device_realtime_begin(&request) != PET_RESOURCE_OK) return ESP_ERR_INVALID_STATE;
  if(g_stream_lock)xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  /* Restore the voice clock before waking the microphone task. */
  if (atomic_load(&g_music)) audio_stream_flush_locked();
  if (!pet_p4_audio_ready()) {
    if(g_stream_lock)xSemaphoreGiveRecursive(g_stream_lock);
    return ESP_ERR_INVALID_STATE;
  }
  if (!capture_request_publish(&request, session_queue_empty, owner, feedback_token, selection)) {
    if(g_stream_lock)xSemaphoreGiveRecursive(g_stream_lock);
    return ESP_ERR_INVALID_STATE;
  }
#if PET_P4_WASM_AUDIO
  if (g_stream_lock) wasm_speech_preempt_locked();
#endif
  if(g_stream_lock)xSemaphoreGiveRecursive(g_stream_lock);
  xTaskNotifyGive(g_audio_task);
  return ESP_OK;
}
#if PET_P4_SYSTEM_WIFI
/* Legacy wired/component entrypoints share the same exclusion boundary. */
static bool audio_wired_lock(void) {
  if (g_stream_lock) xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  if (!atomic_load(&g_wifi_audio_owner)) return true;
  xSemaphoreGiveRecursive(g_stream_lock);
  return false;
}

static void audio_wired_unlock(void) {
  if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
}
#endif

static esp_err_t audio_capture_start_wired(bool queue_empty, const char *owner, uint32_t feedback_token, const voice_selection_t *selection) {
#if PET_P4_SYSTEM_WIFI
  if (owner && owner[0] == wifi_capture_label[0]) return ESP_ERR_INVALID_ARG;
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#endif
  const esp_err_t result = audio_capture_start(queue_empty, owner, false, feedback_token, selection);
#if PET_P4_SYSTEM_WIFI
  audio_wired_unlock();
#endif
  return result;
}

#if PET_P4_SYSTEM_WIFI
esp_err_t pet_p4_note_start(const char *owner) {
  if (!owner || strncmp(owner, PET_NOTE_PREFIX, sizeof(PET_NOTE_PREFIX)-1) ||
      strlen(owner) >= sizeof(note_owner) || !note_reserve(owner)) return ESP_ERR_INVALID_STATE;
  esp_err_t err = pet_p4_audio_set_enabled(true);
  if (err == ESP_OK) err = audio_capture_start_wired(true, owner, 0, NULL);
  if (err != ESP_OK) pet_p4_note_discard(owner);
  return err;
}
#endif

esp_err_t pet_p4_audio_capture_start_owned(bool queue_empty, const char *owner) {
#if PET_P4_SYSTEM_WIFI
  if (owner && !strncmp(owner, PET_NOTE_PREFIX, sizeof(PET_NOTE_PREFIX)-1)) return ESP_ERR_INVALID_ARG;
#endif
  return audio_capture_start_wired(queue_empty, owner, 0, NULL);
}

esp_err_t pet_p4_audio_capture_start(bool session_queue_empty){return pet_p4_audio_capture_start_owned(session_queue_empty,"");}

esp_err_t pet_p4_audio_capture_start_button(const pet_p4_runtime_state_t *state, uint32_t feedback_token, uint32_t hold_id) {
  if (!state || strcmp(state->screen_page, "main") || state->approval_active ||
      state->asset_transfer_active) return ESP_ERR_INVALID_STATE;
  voice_selection_t selection = {.hold_id = hold_id};
  memcpy(selection.agent, state->current_session_agent, sizeof(selection.agent));
  if (state->current_session_index && state->current_session_index <= state->session_queue_count &&
      state->current_session_index <= PET_P4_SESSION_QUEUE_MAX) {
    const pet_p4_session_queue_item_t *item = &state->session_queue[state->current_session_index - 1];
    memcpy(selection.id, item->id, sizeof(selection.id));
  }
  return audio_capture_start_wired(!state->session_queue_count, "", feedback_token, &selection);
}

static void cancel_button_hold(uint32_t hold_id) {
  portENTER_CRITICAL(&g_capture_resource_lock);
  if (g_button_capture_pending && (!hold_id || hold_id == g_capture_selection.hold_id) &&
      atomic_load(&g_capture_requested)) {
    /* A second button press can be pending while a normally released worker
     * drains. Cancel only the current request, never that preceding worker. */
    if (g_button_capture_running && !g_capture_pending.serial)
      atomic_store(&g_button_capture_cancelled, true);
    atomic_store_explicit(&g_capture_requested, false, memory_order_release);
    g_capture_request_serial = 0;
    pet_resources_device_realtime_end(&g_capture_pending);
  }
  portEXIT_CRITICAL(&g_capture_resource_lock);
}
void pet_p4_audio_capture_cancel_button(void) {
  cancel_button_hold(0);
}
void pet_p4_audio_capture_drop_hold(uint32_t hold_id) {
  if (hold_id) cancel_button_hold(hold_id);
}
esp_err_t pet_p4_audio_capture_stop_owned(const char *owner){
  if(!owner||!owner[0])return ESP_ERR_INVALID_ARG;
#if PET_P4_SYSTEM_WIFI
  if (owner[0] == wifi_capture_label[0]) return ESP_ERR_INVALID_ARG;
#endif
  portENTER_CRITICAL(&g_capture_resource_lock);
  bool matches=!strcmp(owner,g_capture_owner)&&!atomic_load(&g_conversation);
  if(matches) {
    atomic_store_explicit(&g_capture_requested,false,memory_order_release);
    g_capture_request_serial = 0;
    pet_resources_device_realtime_end(&g_capture_pending);
  }
  portEXIT_CRITICAL(&g_capture_resource_lock);return matches?ESP_OK:ESP_ERR_INVALID_STATE;
}

esp_err_t pet_p4_audio_capture_stop(void) {
  if (!pet_p4_audio_ready()) return ESP_ERR_INVALID_STATE;
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#endif
  capture_request_cancel();
#if PET_P4_SYSTEM_WIFI
  audio_wired_unlock();
#endif
  return ESP_OK;
}

bool pet_p4_audio_conversation_active(void) {
  return atomic_load_explicit(&g_conversation, memory_order_acquire);
}
#if PET_P4_CONVERSATION_VIDEO
bool pet_p4_audio_ptt_video_ready(void) {
  return atomic_load_explicit(&g_ptt_pcm_ready, memory_order_acquire)
    && pet_p4_audio_active() && !pet_p4_audio_conversation_active()
    && !atomic_load(&g_conversation_starting) && !pet_p4_audio_playback_active()
    && !pet_p4_audio_music_active();
}
#endif

bool pet_p4_audio_conversation_video_ready(void) {
  return pet_p4_audio_conversation_active()&&!atomic_load(&g_conversation_starting)
    &&atomic_load_explicit(&g_capture_active,memory_order_acquire)
    &&(atomic_load(&g_conversation_half_duplex)||pet_p4_afe_ready());
}

static esp_err_t audio_conversation_set(bool enabled, bool half_duplex, const char *session_id,
                                          const char *capture_owner) {
  if (!enabled) {
    if (g_stream_lock) xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
    if (!conversation_claim_transition()) {
      if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
      return ESP_ERR_INVALID_STATE;
    }
    pet_p4_audio_diagnostic("conversation_stopped", "", 0, true);
    atomic_store_explicit(&g_conversation, false, memory_order_release);
    portENTER_CRITICAL(&g_conversation_lock);
    g_conversation_session[0] = '\0';
    portEXIT_CRITICAL(&g_conversation_lock);
    audio_stream_flush_locked();
    if (pet_p4_audio_ready()) capture_request_cancel();
    (void) conversation_mic_gain(false);
    pet_resources_device_realtime_end(&g_conversation_realtime);
    atomic_store(&g_conversation_starting, false);
    if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
    pet_p4_audio_send_status();
    return ESP_OK;
  }
  if (!pet_p4_audio_ready()) return ESP_ERR_INVALID_STATE;
  if (session_id && strlen(session_id) >= sizeof(g_conversation_session)) return ESP_ERR_INVALID_ARG;
  char current_session[64];
  conversation_session_copy(current_session);
  if (pet_p4_audio_conversation_active() && session_id && session_id[0]
      && strcmp(current_session, session_id) == 0) {
    pet_p4_audio_send_status();
    return ESP_OK; /* Duplicate control request must not reset a live filter. */
  }
  PET_AUDIO_REALTIME_SCOPE(conversation_request);
  if (pet_resources_device_realtime_begin(&conversation_request) != PET_RESOURCE_OK) return ESP_ERR_INVALID_STATE;
  if (g_stream_lock) xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  if (!conversation_claim_transition()) {
    if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
    return ESP_ERR_INVALID_STATE;
  }
#if PET_P4_SYSTEM_WIFI
  // A note worker has a private recipient and must drain before a new owner starts.
  portENTER_CRITICAL(&g_capture_resource_lock);
  bool note_worker=!strncmp(g_capture_owner,PET_NOTE_PREFIX,sizeof(PET_NOTE_PREFIX)-1) &&
      (atomic_load(&g_capture_requested)||atomic_load(&g_capture_active));
  portEXIT_CRITICAL(&g_capture_resource_lock);
  if (note_worker) {
    capture_request_cancel();
    atomic_store(&g_conversation_starting, false);
    if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
    return ESP_ERR_INVALID_STATE;
  }
#endif
  if (atomic_load(&g_music)) audio_stream_flush_locked();
  if (!conversation_mic_gain(!half_duplex)) {
    atomic_store(&g_conversation_starting, false);
    if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
    return ESP_FAIL;
  }
  portENTER_CRITICAL(&g_conversation_lock);
  snprintf(g_conversation_session, sizeof(g_conversation_session), "%s", session_id ? session_id : "");
  portEXIT_CRITICAL(&g_conversation_lock);
  portENTER_CRITICAL(&g_capture_resource_lock);
  g_capture_owner[0]=0; /* Conversation takes ownership; stale component stops cannot affect it. */
  portEXIT_CRITICAL(&g_capture_resource_lock);
  pet_p4_afe_reset_stream();
  atomic_store_explicit(&g_conversation_half_duplex, half_duplex, memory_order_release);
  pet_resources_device_realtime_end(&g_conversation_realtime);
  g_conversation_realtime = conversation_request;
  memset(&conversation_request, 0, sizeof(conversation_request));
  atomic_store_explicit(&g_conversation, true, memory_order_release);
  atomic_store(&g_conversation_starting, false);
  atomic_fetch_add_explicit(&g_playback_generation, 1U, memory_order_acq_rel);
  esp_err_t err = audio_set_enabled(true);
  if (err == ESP_OK) {
    err = audio_capture_start(true, capture_owner, true, 0, NULL);
#if PET_P4_CONVERSATION_VIDEO && PET_P4_SYSTEM_WIFI && PET_P4_H264_SERIAL_DECODE && PET_P4_H264_PREFETCH
    /* Capture has been notified. While the conversation ticket still protects
     * startup, reserve the ring once under the stream lock so the first reply
     * can keep an in-flight decode. Leave 2 MiB for AFE and decoder setup.
     * Only play_begin may publish playback or try the internal fallback. */
    if (err == ESP_OK && !half_duplex && g_stream_lock && !g_stream_ring &&
        g_conversation_session[0] && pet_p4_audio_playback_ready() && pet_p4_is_wifi6_hardware() &&
        atomic_load(&g_capture_requested) &&
        heap_caps_get_largest_free_block(MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT) >=
          2U * 1024U * 1024U + PET_P4_AUDIO_STREAM_RING_BYTES) {
      g_stream_ring = heap_caps_calloc(1, PET_P4_AUDIO_STREAM_RING_BYTES, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    }
#endif
    if (!capture_owner[0] && err == ESP_ERR_INVALID_STATE && atomic_load_explicit(&g_capture_active, memory_order_acquire)) {
      err = ESP_OK; /* Reuse the live wired capture only after excluding button owners. */
    }
  }
  if (err != ESP_OK) {
    atomic_store_explicit(&g_conversation, false, memory_order_release);
    pet_resources_device_realtime_end(&g_conversation_realtime);
  }
#if PET_P4_CONVERSATION_VIDEO
  /* capture_start has already reserved a separate, initially protected ticket;
   * it continues to block video until the worker finishes AEC preparation. */
  if(err==ESP_OK)(void)pet_resources_device_realtime_video_ready(g_conversation_realtime,true);
#endif
  if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
  pet_p4_audio_diagnostic("conversation_capture", "", 0, err == ESP_OK);
  pet_p4_audio_send_status();
  return err;
}

esp_err_t pet_p4_audio_conversation_set(bool enabled, bool half_duplex, const char *session_id) {
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#endif
  const esp_err_t result = audio_conversation_set(enabled, half_duplex, session_id, "");
#if PET_P4_SYSTEM_WIFI
  audio_wired_unlock();
#endif
  return result;
}

static esp_err_t audio_stream_begin(const char *session_id) {
  if (!pet_p4_audio_playback_ready()) return ESP_ERR_INVALID_STATE;
  PET_AUDIO_REALTIME_SCOPE(stream_request);
  /* Both callers hold g_stream_lock, as do all writers of the conversation
   * ID, reservation and ring. Only an already initialized turn can keep the
   * one cached frame in flight. The broker independently checks all actors. */
  const pet_resource_realtime_t *parent = NULL;
#if PET_P4_CONVERSATION_VIDEO
  size_t n = strlen(g_conversation_session);
  if (g_stream_ring && n && session_id && strlen(session_id) < sizeof(g_stream_session)
      && !strncmp(session_id, g_conversation_session, n)
      && ((session_id[n] == '-' && session_id[n + 1])
#if PET_P4_SYSTEM_WIFI
          || (!session_id[n] && atomic_load(&g_wifi_audio_owner))
#endif
         )
      && !atomic_load(&g_music) && atomic_load(&g_capture_requested)
      && pet_p4_audio_conversation_video_ready()) parent = &g_conversation_realtime;
#endif
  if (pet_resources_device_playback_begin(&stream_request, parent) != PET_RESOURCE_OK) return ESP_ERR_INVALID_STATE;
  if (atomic_load(&g_music) && (!session_id || strncmp(session_id,"music-",6))) pet_p4_audio_stream_flush();
  if (!stream_ring_ensure()) return ESP_ERR_NO_MEM;
#if PET_P4_WASM_AUDIO
  wasm_speech_preempt_locked();
#endif
  pet_resources_device_realtime_end(&g_stream_realtime);
  g_stream_realtime = stream_request;
  memset(&stream_request, 0, sizeof(stream_request));
  xSemaphoreTake(g_stream_ingress_lock, portMAX_DELAY);
  atomic_store_explicit(&g_stream_playing, false, memory_order_release);
  atomic_store_explicit(&g_stream_head, 0, memory_order_release);
  atomic_store_explicit(&g_stream_tail, 0, memory_order_release);
  atomic_store_explicit(&g_stream_ended, false, memory_order_release);
  snprintf(g_stream_session, sizeof(g_stream_session), "%s", session_id ? session_id : "");
  atomic_store(&g_stream_received_bytes, 0);
  atomic_store(&g_stream_played_bytes, 0);
  atomic_store(&g_stream_underruns, 0);
  atomic_store_explicit(&g_stream_active, true, memory_order_release);
  xSemaphoreGive(g_stream_ingress_lock);
#if PET_P4_CONVERSATION_VIDEO
  /* Ring/codec ownership is published. Other initialization tickets, if any,
   * still protect video independently. Music/file playback never opts in. */
  if(pet_p4_audio_conversation_active()&&!atomic_load(&g_conversation_starting))
    (void)pet_resources_device_realtime_video_ready(g_stream_realtime,true);
#endif
  pet_p4_audio_diagnostic("playback_begin", g_stream_session, 0, true);
  return ESP_OK;
}

static bool stream_session_matches_locked(const char *session_id) {
  return session_id && session_id[0] &&
#if PET_P4_SYSTEM_WIFI
    !atomic_load(&g_wifi_audio_owner) &&
#endif
    atomic_load(&g_stream_active) && strcmp(session_id, g_stream_session) == 0;
}

bool pet_p4_audio_stream_matches(const char *session_id) {
  if (!g_stream_ingress_lock) return false;
  xSemaphoreTake(g_stream_ingress_lock, portMAX_DELAY);
  bool matches = stream_session_matches_locked(session_id);
  xSemaphoreGive(g_stream_ingress_lock);
  return matches;
}

/* Caller owns ingress. No logging/TX here: full ring is bounded backpressure. */
static esp_err_t audio_stream_push_locked(const uint8_t *pcm, size_t length) {
  if (!pcm || length == 0) return ESP_ERR_INVALID_ARG;
  if (!atomic_load_explicit(&g_stream_active, memory_order_acquire) || !g_stream_ring) return ESP_ERR_INVALID_STATE;
  if (length >= PET_P4_AUDIO_STREAM_RING_BYTES - 1 ||
      stream_buffered() >= PET_P4_AUDIO_STREAM_RING_BYTES - 1 - length) return ESP_ERR_NO_MEM;
  size_t head = atomic_load_explicit(&g_stream_head, memory_order_acquire);
  const size_t until_wrap = PET_P4_AUDIO_STREAM_RING_BYTES - head;
  const size_t first = length < until_wrap ? length : until_wrap;
  memcpy(g_stream_ring + head, pcm, first);
  if (first < length) memcpy(g_stream_ring, pcm + first, length - first);
  atomic_store_explicit(&g_stream_head, (head + length) % PET_P4_AUDIO_STREAM_RING_BYTES, memory_order_release);
  atomic_fetch_add(&g_stream_received_bytes, length);
  return ESP_OK;
}

static esp_err_t audio_stream_push(const uint8_t *pcm, size_t length) {
  if (!g_stream_ingress_lock) return ESP_ERR_INVALID_STATE;
  xSemaphoreTake(g_stream_ingress_lock, portMAX_DELAY);
  esp_err_t result = audio_stream_push_locked(pcm, length);
  xSemaphoreGive(g_stream_ingress_lock);
  if (result == ESP_ERR_NO_MEM) {
    ESP_LOGW(TAG, "stream ring full, dropping %u bytes", (unsigned int) length);
    pet_p4_audio_diagnostic("playback_overflow", g_stream_session, length, false);
  }
  return result;
}

esp_err_t pet_p4_audio_stream_push_session(const char *session_id, const uint8_t *pcm, size_t length) {
  if (!g_stream_ingress_lock) return ESP_ERR_INVALID_STATE;
  xSemaphoreTake(g_stream_ingress_lock, portMAX_DELAY);
  /* Recheck under the SAME lock as the copy: cancellation/replacement after
   * the protocol's early stale check cannot append bytes to the new session.
   * Stale wired frames keep their existing successful-ignore semantics. */
  esp_err_t result = stream_session_matches_locked(session_id)
    ? audio_stream_push_locked(pcm, length) : ESP_OK;
  xSemaphoreGive(g_stream_ingress_lock);
  return result;
}

static esp_err_t audio_stream_end(void) {
  if (!atomic_load_explicit(&g_stream_active, memory_order_acquire)) return ESP_ERR_INVALID_STATE;
  atomic_store_explicit(&g_stream_ended, true, memory_order_release);
  pet_p4_audio_diagnostic("playback_input_end", g_stream_session, atomic_load(&g_stream_received_bytes), true);
  return ESP_OK;
}

static void audio_stream_flush_locked(void) {
  /* Wait only for an admitted bounded copy, then close ingress before any
   * zeroing, diagnostic TX or codec restore. Begin is excluded by stream lock. */
  bool was_active;
  if (g_stream_ingress_lock) xSemaphoreTake(g_stream_ingress_lock, portMAX_DELAY);
  was_active = atomic_exchange_explicit(&g_stream_active, false, memory_order_acq_rel);
  if (g_stream_ingress_lock) xSemaphoreGive(g_stream_ingress_lock);
#if PET_P4_SYSTEM_WIFI
  g_wifi_audio_drain_writes = 0;
  atomic_store(&g_wifi_audio_drained_turn, 0);
  if (atomic_load(&g_wifi_audio_owner) && g_stream_ring) {
    const size_t tail = atomic_load(&g_stream_tail);
    const size_t buffered = stream_buffered();
    const size_t until_wrap = PET_P4_AUDIO_STREAM_RING_BYTES - tail;
    const size_t first = buffered < until_wrap ? buffered : until_wrap;
    memset(g_stream_ring + tail, 0, first);
    if (first < buffered) memset(g_stream_ring, 0, buffered - first);
  }
#endif
  atomic_store_explicit(&g_stream_ended, true, memory_order_release);
  atomic_store_explicit(&g_stream_head, 0, memory_order_release);
  atomic_store_explicit(&g_stream_tail, 0, memory_order_release);
  if (was_active) {
    pet_p4_audio_diagnostic("playback_flushed", g_stream_session, atomic_load(&g_stream_received_bytes), true);
    atomic_store_explicit(&g_stream_playing, false, memory_order_release);
    atomic_store_explicit(&g_stream_active, false, memory_order_release);
    atomic_store_explicit(&g_playback_active, false, memory_order_release);
    atomic_store_explicit(&g_stream_last_play_ms, (uint64_t) (esp_timer_get_time() / 1000ULL), memory_order_release);
  }
  g_stream_session[0] = '\0';
  if (atomic_exchange(&g_music, false)) {
    /* Both handles share one I2S bus. Never change only one half's clock. */
    esp_codec_dev_close(g_speaker);
    if (g_microphone && g_microphone != g_speaker) esp_codec_dev_close(g_microphone);
    esp_codec_dev_sample_info_t format = {.sample_rate=16000,.channel=1,.bits_per_sample=16};
    int restored = g_microphone ? esp_codec_dev_open(g_microphone,&format) : ESP_OK;
    if (g_speaker != g_microphone) {
      int r=esp_codec_dev_open(g_speaker,&format); if (r!=ESP_OK) restored=r;
    }
    if (restored != ESP_OK) {
      atomic_store(&g_ready,false);atomic_store(&g_playback_ready,false);
      ESP_LOGE(TAG,"music to voice codec restore failed: %d",restored);
    }
    atomic_store(&g_music_paused,false);
  }
  /* g_stream_lock has waited for any active codec write/restore to return. */
  pet_resources_device_realtime_end(&g_stream_realtime);
  pet_resources_device_realtime_end(&g_music_realtime);
}

esp_err_t pet_p4_audio_stream_begin(const char *session_id) {
  if (!g_stream_lock) return ESP_ERR_INVALID_STATE;
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#else
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
#endif
  const esp_err_t result = audio_stream_begin(session_id);
  xSemaphoreGiveRecursive(g_stream_lock);
  return result;
}

esp_err_t pet_p4_audio_stream_push(const uint8_t *pcm, size_t bytes) {
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#endif
  const esp_err_t result = audio_stream_push(pcm, bytes);
#if PET_P4_SYSTEM_WIFI
  audio_wired_unlock();
#endif
  return result;
}

esp_err_t pet_p4_audio_stream_end(void) {
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return ESP_ERR_INVALID_STATE;
#endif
  const esp_err_t result = audio_stream_end();
#if PET_P4_SYSTEM_WIFI
  audio_wired_unlock();
#endif
  return result;
}

void pet_p4_audio_stream_flush(void) {
#if PET_P4_SYSTEM_WIFI
  if (!audio_wired_lock()) return;
#else
  if (g_stream_lock) xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
#endif
  audio_stream_flush_locked();
  if (g_stream_lock) xSemaphoreGiveRecursive(g_stream_lock);
}

#if PET_P4_SYSTEM_WIFI
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC push_options
#pragma GCC optimize ("Os")
#endif
static bool audio_wifi_conflict_locked(void) {
  if (atomic_load(&g_capture_requested) || pet_p4_audio_active()
      || atomic_load(&g_conversation_starting) || pet_p4_audio_conversation_active())
    return true;
  if ((atomic_load(&g_stream_active) || pet_p4_audio_stream_playing())
      && !pet_p4_audio_music_active())
    return true;
  portENTER_CRITICAL(&g_meter_lock);
  const bool meter_running = g_meter.running;
  portEXIT_CRITICAL(&g_meter_lock);
  return meter_running;
}

static esp_err_t audio_wifi_start(pet_p4_audio_wifi_capture_fn tap, void *ctx, bool ptt,
                                  bool queue_empty, pet_p4_audio_wifi_session_t *session) {
  if (!tap || !session) return ESP_ERR_INVALID_ARG;
  *session = 0;
  if (!g_stream_lock || !pet_p4_audio_ready()
      || (ptt ? !pet_p4_audio_enabled() : !pet_p4_audio_playback_ready()) || !audio_wired_lock())
    return ESP_ERR_INVALID_STATE;
  esp_err_t result = ESP_ERR_INVALID_STATE;
  if (g_wifi_audio_generation != UINT32_MAX && !audio_wifi_conflict_locked()) {
    if (!g_wifi_audio_tap_lock) g_wifi_audio_tap_lock = xSemaphoreCreateMutex();
    if (!g_wifi_audio_tap_lock) {
      audio_wired_unlock();
      return ESP_ERR_NO_MEM;
    }
    /* Preempt non-voice audio cleanly, matching wired capture/conversation priority. */
    atomic_store(&g_fruit_enabled, false);
    atomic_store(&g_fruit_pending, 0);
    atomic_store(&g_instrument_enabled, false);
    atomic_store(&g_instrument_pending, 0);
    atomic_store(&g_instrument_hit, false);
    pet_instrument_reset(&g_instrument_core);
    atomic_store(&g_sfx_pending, 0);
    pet_sfx_reset(&g_sfx_core);
    atomic_store(&g_wasm_tone, 0);
    g_wasm_remaining = 0;
    (void)cext_mix_step(NULL, true);
#if PET_P4_WASM_AUDIO
    wasm_speech_preempt_locked();
#endif
    atomic_fetch_add_explicit(&g_playback_generation, 1U, memory_order_acq_rel);
    if (g_playback_queue) xQueueReset(g_playback_queue);
    if (atomic_load(&g_music)) audio_stream_flush_locked();
    const unsigned owner = ++g_wifi_audio_generation;
    g_wifi_audio_tap = tap;
    g_wifi_audio_ptt = ptt;
    g_wifi_audio_ctx = ctx;
    g_wifi_audio_turn = 0;
    atomic_store(&g_wifi_audio_drained_turn, 0);
    g_wifi_audio_drain_writes = 0;
    g_wifi_audio_play_open = false;
    atomic_store(&g_wifi_audio_fault, false);
    atomic_store(&g_wifi_audio_owner, owner);
    /* The worker snapshots the private route label at admission. The
     * conversation ID is local and cannot identify a wired conversation. */
    result = ptt
      ? audio_capture_start(queue_empty, wifi_ptt_label, false, 0, NULL)
      : audio_conversation_set(true, false, "wifi-realtime", wifi_capture_label);
    if (result == ESP_OK) *session = owner;
    else (void)pet_p4_audio_wifi_stop(owner);
  }
  audio_wired_unlock();
  return result;
}

esp_err_t pet_p4_audio_wifi_start(pet_p4_audio_wifi_capture_fn tap, void *ctx,
                                 pet_p4_audio_wifi_session_t *session) {
  return audio_wifi_start(tap, ctx, false, false, session);
}

esp_err_t pet_p4_audio_wifi_ptt_start(pet_p4_audio_wifi_capture_fn tap, bool queue_empty,
                                     pet_p4_audio_wifi_session_t *session) {
  return audio_wifi_start(tap, NULL, true, queue_empty, session);
}

esp_err_t pet_p4_audio_wifi_ptt_enable(bool enabled) {
  if (!g_stream_lock) return ESP_ERR_INVALID_STATE;
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  // The dictation switch may stop its own capture, never an active SW2 session.
  const unsigned owner = atomic_load(&g_wifi_audio_owner);
  const esp_err_t result = (!owner || (!enabled && g_wifi_audio_ptt))
    ? audio_set_enabled(enabled) : ESP_ERR_INVALID_STATE;
  xSemaphoreGiveRecursive(g_stream_lock);
  return result;
}

bool pet_p4_audio_wifi_live(pet_p4_audio_wifi_session_t session) {
  return session && session == atomic_load(&g_wifi_audio_owner) &&
         atomic_load(&g_capture_requested) && !atomic_load(&g_wifi_audio_fault);
}

esp_err_t pet_p4_audio_wifi_stop(pet_p4_audio_wifi_session_t session) {
  if (!session || !g_stream_lock) return ESP_ERR_INVALID_STATE;
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  esp_err_t result = ESP_ERR_INVALID_STATE;
  if (session == atomic_load(&g_wifi_audio_owner) && g_wifi_audio_tap) {
    xSemaphoreTake(g_wifi_audio_tap_lock, portMAX_DELAY);
    g_wifi_audio_tap = NULL;
    g_wifi_audio_ctx = NULL;
    xSemaphoreGive(g_wifi_audio_tap_lock);
    capture_request_cancel();
    result = g_wifi_audio_ptt ? ESP_OK : audio_conversation_set(false, true, NULL, "");
  }
  xSemaphoreGiveRecursive(g_stream_lock);
  if (result == ESP_OK) {
    /* The cancelled worker may still be inside a codec read. Keep the old
     * owner reserved until that read returns and the worker retires. */
    while (atomic_load(&g_capture_active)) vTaskDelay(1);
    /* Retire even a failed PTT tap, but never certify its partial PCM. */
    if (g_wifi_audio_ptt && atomic_load(&g_wifi_audio_fault)) result = ESP_FAIL;
    atomic_store(&g_wifi_audio_owner, 0);
  }
  return result;
}

uint32_t pet_p4_audio_wifi_take_drained_turn(pet_p4_audio_wifi_session_t session) {
  // The LAN worker owns this session until teardown, so it does not need to
  // acquire the mutex held by the DAC to collect its completion notification.
  return pet_p4_audio_wifi_live(session) ? atomic_exchange(&g_wifi_audio_drained_turn, 0) : 0;
}

esp_err_t pet_p4_audio_wifi_play(pet_p4_audio_wifi_session_t session, uint32_t turn,
                                pet_p4_audio_wifi_play_t op, const uint8_t *pcm, size_t bytes) {
  if (!turn || (op == PET_P4_AUDIO_WIFI_PLAY_FRAME
      ? (!pcm || bytes != PET_P4_AUDIO_WIFI_FRAME_BYTES) : (pcm || bytes)))
    return ESP_ERR_INVALID_ARG;
  if (!g_stream_lock) return ESP_ERR_INVALID_STATE;
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
  esp_err_t result = ESP_ERR_INVALID_STATE;
  if (pet_p4_audio_wifi_live(session)) {
    if (op == PET_P4_AUDIO_WIFI_PLAY_BEGIN && turn > g_wifi_audio_turn) {
      audio_stream_flush_locked();
      result = audio_stream_begin("wifi-realtime");
      g_wifi_audio_turn = turn;
      g_wifi_audio_play_open = result == ESP_OK;
    } else if (turn == g_wifi_audio_turn) {
      if (op == PET_P4_AUDIO_WIFI_PLAY_FRAME && g_wifi_audio_play_open)
        result = stream_buffered() >= PET_P4_AUDIO_WIFI_MAX_BYTES
          ? ESP_ERR_NO_MEM : audio_stream_push(pcm, bytes);
      else if (op == PET_P4_AUDIO_WIFI_PLAY_END && g_wifi_audio_play_open) {
        result = audio_stream_end();
        g_wifi_audio_play_open = false;
      } else if (op == PET_P4_AUDIO_WIFI_PLAY_FLUSH) {
        audio_stream_flush_locked();
        g_wifi_audio_play_open = false;
        result = ESP_OK;
      }
    }
  }
  xSemaphoreGiveRecursive(g_stream_lock);
  return result;
}
#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC pop_options
#endif
#endif

esp_err_t pet_p4_audio_music_begin(const char *session_id) {
  if (!g_stream_lock || !pet_p4_audio_playback_ready()) return ESP_ERR_INVALID_STATE;
  PET_AUDIO_REALTIME_SCOPE(music_request);
  if (pet_resources_device_realtime_begin(&music_request) != PET_RESOURCE_OK) return ESP_ERR_INVALID_STATE;
  xSemaphoreTakeRecursive(g_stream_lock,portMAX_DELAY);
  if (atomic_load(&g_capture_requested) || atomic_load(&g_capture_active) || atomic_load(&g_conversation)) {
    xSemaphoreGiveRecursive(g_stream_lock);return ESP_ERR_INVALID_STATE;
  }
#if PET_P4_WASM_AUDIO
  wasm_speech_preempt_locked();
#endif
  pet_p4_audio_stream_flush();
  atomic_fetch_add(&g_playback_generation,1);
  xQueueReset(g_playback_queue);
  for (int i=0; i<100 && atomic_load(&g_playback_active); i++) vTaskDelay(pdMS_TO_TICKS(5));
  if (atomic_load(&g_playback_active)) {xSemaphoreGiveRecursive(g_stream_lock);return ESP_ERR_INVALID_STATE;}
  esp_codec_dev_close(g_speaker);
  if (g_microphone && g_microphone!=g_speaker) esp_codec_dev_close(g_microphone);
  esp_codec_dev_sample_info_t format={.sample_rate=48000,.channel=1,.bits_per_sample=16};
  int result=g_microphone ? esp_codec_dev_open(g_microphone,&format) : ESP_OK;
  if (result==ESP_OK && g_speaker!=g_microphone) result=esp_codec_dev_open(g_speaker,&format);
  atomic_store(&g_music,true);atomic_store(&g_music_paused,false);atomic_store(&g_music_pause_requested,false);g_music_gain=0;
  g_music_realtime = music_request;
  memset(&music_request, 0, sizeof(music_request));
  if (result==ESP_OK) result=pet_p4_audio_stream_begin(session_id);
  if (result!=ESP_OK) pet_p4_audio_stream_flush();
  xSemaphoreGiveRecursive(g_stream_lock);return result;
}
bool pet_p4_audio_music_active(void) {return atomic_load(&g_music);}
bool pet_p4_audio_music_paused(void) {return atomic_load(&g_music_paused);}
bool pet_p4_audio_music_ended(void) {return atomic_load(&g_music) && !atomic_load(&g_stream_active) && atomic_load(&g_stream_ended);}
void pet_p4_audio_music_pause(bool paused) {
  atomic_store(&g_music_pause_requested,paused);
  if(!paused || !atomic_load(&g_stream_playing))atomic_store(&g_music_paused,paused);
}
void pet_p4_audio_music_volume(unsigned int v) {atomic_store(&g_music_volume,v>100?100:v);}
unsigned int pet_p4_audio_music_buffered_ms(void) {return (unsigned int)(stream_buffered()*1000ULL/96000ULL);}

#include "pet_p4_radio_audio.inc"
