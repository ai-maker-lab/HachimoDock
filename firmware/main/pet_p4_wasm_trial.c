#include "pet_component_network_device.h"
#include "pet_component_vault.h"
#include "pet_p4_wasm_trial.h"
#include "pet_p4_widget_data.h"

#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <stdio.h>
#include "nvs.h"
#include "mbedtls/sha256.h"
#include <string.h>
#include "esp_heap_caps.h"
#include "esp_random.h"
#include "esp_attr.h"
#include "esp_log.h"
#include "esp_pthread.h"
#include "esp_timer.h"
#include "sdkconfig.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/semphr.h"
#include "hachi_runtime.h"
#include "pet_p4_media.h"
#include "pet_p4_miniapp.h"
#if PET_P4_WASM_AUDIO
#include "pet_p4_audio.h"
#include "pet_p4_component_media.h"
#endif

static int read_data(void *unused, unsigned index, void *buffer, size_t size) {
  char source[48];
  (void)unused;
  if (!buffer || size != sizeof(pet_p4_data_record_t)) return -2;
  if (!pet_p4_miniapp_data_source(source, sizeof(source))) return -1;
  return pet_p4_widget_data_row_at(source, index,
      (uint64_t)(esp_timer_get_time() / 1000), buffer);
}
static const char radio_source[] = "pc.city-radio";
typedef struct { unsigned session; int type, a, b; } input_t;
typedef struct { unsigned session; int action; } command_t;

static atomic_uint requested, requested_revision, failed_session;
static atomic_bool worker_failed;
static atomic_uint dropped_inputs;
static atomic_uint rendered_frames, frame_continuations;
enum { INPUT_QUEUE_SIZE = 24, INPUT_EDGE_RESERVE = 4 };
enum { FRAME_YIELD_MS = 2, MAX_FAST_CONTINUATIONS = 8 };
static QueueHandle_t inputs, commands, install_checks;
static pthread_mutex_t start_lock = PTHREAD_MUTEX_INITIALIZER;
static portMUX_TYPE failure_lock = portMUX_INITIALIZER_UNLOCKED;
static char last_failure_id[48], last_failure_hash[65], last_failure_error[128];

typedef struct {
  SemaphoreHandle_t done;
  atomic_uint owners;
  size_t size;
  hachi_saves_t saves;
  bool radio, ok;
  char error[128];
  uint8_t bytes[];
} install_check_t;

static void release_install_check(install_check_t *check) {
  if (atomic_fetch_sub(&check->owners, 1) != 1) return;
  vSemaphoreDelete(check->done);
  free(check);
}

static void remember_failure(const char *id, const char *hash, const char *error) {
  portENTER_CRITICAL(&failure_lock);
  snprintf(last_failure_id, sizeof(last_failure_id), "%s", id);
  snprintf(last_failure_hash, sizeof(last_failure_hash), "%s", hash);
  snprintf(last_failure_error, sizeof(last_failure_error), "%s", error ? error : "unknown WASM error");
  portEXIT_CRITICAL(&failure_lock);
}

void pet_p4_wasm_trial_diagnostics(cJSON *parent) {
  char id[48], hash[65], error[128];
  portENTER_CRITICAL(&failure_lock);
  memcpy(id, last_failure_id, sizeof(id));
  memcpy(hash, last_failure_hash, sizeof(hash));
  memcpy(error, last_failure_error, sizeof(error));
  portEXIT_CRITICAL(&failure_lock);
  cJSON_AddNumberToObject(parent, "wasmDroppedInputs", atomic_load(&dropped_inputs));
  cJSON_AddNumberToObject(parent, "wasmFramesPublished", atomic_load(&rendered_frames));
#if HACHI_STACK_ENABLED
  uint32_t world_timing[3];
  if (hachi_world_last_us(world_timing)) {
    cJSON_AddNumberToObject(parent, "wasmWorldTerrainUs", world_timing[0]);
    cJSON_AddNumberToObject(parent, "wasmWorldModelsUs", world_timing[1]);
    cJSON_AddNumberToObject(parent, "wasmWorldResolveUs", world_timing[2]);
  }
#endif
  cJSON_AddNumberToObject(parent, "wasmFrameContinuations", atomic_load(&frame_continuations));
  if (!id[0]) return;
  cJSON *failure = cJSON_AddObjectToObject(parent, "wasmLastFailure");
  if (!failure) return;
  cJSON_AddStringToObject(failure, "componentId", id);
  cJSON_AddStringToObject(failure, "wasmSha256", hash);
  cJSON_AddStringToObject(failure, "error", error);
}
static SemaphoreHandle_t frame_lock;
static uint16_t *shown, *drawing;
static unsigned shown_session, shown_revision;
static bool shown_tracks;
static EXT_RAM_BSS_ATTR hachi_text_layer_t shown_text, render_text;
enum { FRAME_PIXELS = HACHI_NATIVE_W * HACHI_NATIVE_H };
static bool started, attempted;
static SemaphoreHandle_t worker_gate;
static bool worker_requested;
static atomic_uint save_request,save_ack;
#include "pet_p4_desktop_input.inc"
void pet_p4_wasm_checkpoint_request(uint32_t serial){
  pthread_mutex_lock(&start_lock);
  if(serial)atomic_store(&save_ack,0);
  atomic_store(&save_request,serial);
  if(!worker_requested)atomic_store(&save_ack,serial);
  pthread_mutex_unlock(&start_lock);
}
void pet_p4_wasm_checkpoint_release(uint32_t serial){
  unsigned expected=serial;
  (void)atomic_compare_exchange_strong(&save_request,&expected,0);
}
bool pet_p4_wasm_checkpoint_ready(uint32_t serial){
  return serial&&atomic_load(&save_ack)==serial;
}
/* Storage lifetime owns the high bit. Controlled restart only acquires
 * its own ticket after observing the storage lane empty under the model lock. */
bool pet_p4_wasm_hold_guests(void){
  static uint32_t sequence;
  uint32_t ticket=UINT32_C(0x80000000)|(++sequence);
  pet_p4_wasm_checkpoint_request(ticket);
  int64_t end=esp_timer_get_time()+900000;
  while(!pet_p4_wasm_checkpoint_ready(ticket)){
    if(esp_timer_get_time()>=end){
      pet_p4_wasm_checkpoint_release(ticket);
      return false;
    }
    vTaskDelay(pdMS_TO_TICKS(10)+1);
  }
  return true;
}
static const char *TAG = "wasm-trial";

typedef struct { char id[48]; hachi_saves_t slots; } save_record_t;

static void save_key(const char *id, char key[16]) {
  uint64_t hash=0xcbf29ce484222325ULL;
  for(;*id;++id)hash=(hash^(unsigned char)*id)*0x100000001b3ULL;
  snprintf(key,16,"%015llx",(unsigned long long)(hash&0xfffffffffffffffULL));
}

static bool read_save(nvs_handle_t handle, const char *key, const char *id, save_record_t *record) {
  size_t length=sizeof(*record);
  return nvs_get_blob(handle,key,record,&length)==ESP_OK && length==sizeof(*record)
      && memchr(record->id,0,sizeof(record->id)) && !strcmp(record->id,id);
}

/* Only NOT_FOUND means empty. Never run a writable guest on an unknown base. */
static bool load_save(const char *id, hachi_saves_t *out) {
  nvs_handle_t handle;
  char key[16];
  save_key(id,key);
  *out=(hachi_saves_t){0};
  esp_err_t err=nvs_open("hachiwasm",NVS_READONLY,&handle);
  if(err!=ESP_OK)return err==ESP_ERR_NVS_NOT_FOUND;
  save_record_t record={0};
  size_t n=sizeof(record);
  err=nvs_get_blob(handle,key,&record,&n);
  nvs_close(handle);
  if(err==ESP_ERR_NVS_NOT_FOUND)return true;
  if(err!=ESP_OK || n!=sizeof(record) || !memchr(record.id,0,sizeof(record.id))
      || strcmp(record.id,id))return false;
  *out=record.slots;
  return true;
}

static bool write_save(const char *id, const hachi_saves_t *slots) {
  nvs_handle_t handle;
  if(nvs_open("hachiwasm",NVS_READWRITE,&handle)!=ESP_OK)return false;
  char key[16];
  save_key(id,key);
  save_record_t record={0};
  size_t size=0;
  esp_err_t existing=nvs_get_blob(handle,key,NULL,&size);
  bool owned=existing==ESP_ERR_NVS_NOT_FOUND || (existing==ESP_OK && read_save(handle,key,id,&record));
  snprintf(record.id,sizeof(record.id),"%s",id);
  record.slots=*slots;
  bool saved=owned&&nvs_set_blob(handle,key,&record,sizeof(record))==ESP_OK&&nvs_commit(handle)==ESP_OK;
  nvs_close(handle);
  return saved;
}

/* Only the active worker owns dirty slots. Serialize its final flush with
 * uninstall so that an old session cannot recreate an erased record. */
static pthread_mutex_t save_lock = PTHREAD_MUTEX_INITIALIZER;
static char receiver_save_owner[48];
static char save_owner[sizeof(((save_record_t *)0)->id)];

/* Reserve the handoff slot before a guest starts. A failed write can stop
 * admission of another guest, never the running inbox or the entire worker.
 * The save generation is unique even when a package ID/revision is reused. */
enum { SAVE_HANDOFF_COUNT=6, SAVE_MAX_RETRIES=3 };
typedef struct {
  save_record_t record;
  unsigned revision;
  uint64_t generation;
  unsigned retries;
  bool dirty, bound;
} save_handoff_t;
typedef struct { unsigned index, revision; uint64_t generation; } save_binding_t;
static save_handoff_t handoffs[SAVE_HANDOFF_COUNT];
static uint64_t next_save_generation;

static bool persist_handoff(save_handoff_t *h) {
  if(!h->dirty)return true;
  if(!write_save(h->record.id,&h->record.slots))return false;
  h->dirty=false;
  if(!h->bound)memset(h,0,sizeof(*h));
  return true;
}

static bool save_retry_pending(bool force) {
  pthread_mutex_lock(&save_lock);
  bool ready=true;
  for(unsigned i=0;i<SAVE_HANDOFF_COUNT;i++){
    save_handoff_t *h=&handoffs[i];
    if(!h->dirty||h->bound)continue;
    if(!force && h->retries>=SAVE_MAX_RETRIES){ready=false;continue;}
    if(!force)++h->retries;
    if(!persist_handoff(h))ready=false;
    if(!force)break;
  }
  pthread_mutex_unlock(&save_lock);
  return ready;
}

static bool bind_worker_save(const char *id,bool receiver,unsigned revision,
                             save_binding_t *binding,hachi_saves_t *out) {
  pthread_mutex_lock(&save_lock);
  save_handoff_t *slot=NULL;
  bool ok=false;
  for(unsigned i=0;i<SAVE_HANDOFF_COUNT;i++){
    save_handoff_t *h=&handoffs[i];
    if(!strcmp(h->record.id,id)){
      if(h->bound||!persist_handoff(h))goto done;
      slot=h;break;
    }
    if(!slot&&!h->record.id[0])slot=h;
  }
  if(!slot||next_save_generation==UINT64_MAX||!load_save(id,out))goto done;
  *slot=(save_handoff_t){.revision=revision,.generation=++next_save_generation,.bound=true};
  slot->record.slots=*out;
  snprintf(slot->record.id,sizeof slot->record.id,"%s",id);
  *binding=(save_binding_t){(unsigned)(slot-handoffs),revision,slot->generation};
  snprintf(receiver ? receiver_save_owner : save_owner,sizeof save_owner,"%s",id);
  ok=true;
done:
  pthread_mutex_unlock(&save_lock);
  return ok;
}

static bool flush_worker_save(const char *id,save_binding_t binding,
                              const hachi_saves_t *slots,bool release) {
  pthread_mutex_lock(&save_lock);
  bool ok=true;
  save_handoff_t *h=&handoffs[binding.index];
  if(h->bound&&h->revision==binding.revision&&h->generation==binding.generation&&
      !strcmp(h->record.id,id)){
    /* The same record holds the last confirmed value or the newest pending
     * value. A failed commit may already have changed NVS. While dirty even
     * reverting to the original value must write and confirm it again. */
    if(slots&&(h->dirty||memcmp(slots,&h->record.slots,sizeof(*slots)))){
      h->record.slots=*slots;
      h->dirty=true;
      h->retries=0;
      ok=persist_handoff(h);
    }
    if(release){
      h->bound=false;
      if(!h->dirty)memset(h,0,sizeof(*h));
    }
  }
  pthread_mutex_unlock(&save_lock);
  return ok;
}

bool pet_p4_wasm_forget_save(const char *id) {
  if (!id || !*id || strlen(id) >= sizeof(save_owner)) return false;
  pthread_mutex_lock(&save_lock);
  for(unsigned i=0;i<SAVE_HANDOFF_COUNT;i++)
    if(!strcmp(handoffs[i].record.id,id))memset(&handoffs[i],0,sizeof(handoffs[i]));
  if (!strcmp(receiver_save_owner,id)) receiver_save_owner[0] = 0;
  if (strcmp(save_owner, id) == 0) save_owner[0] = 0;

  nvs_handle_t handle;
  esp_err_t result = nvs_open("hachiwasm", NVS_READWRITE, &handle);
  bool ok = false;
  if (result == ESP_OK) {
    char key[16];
    save_key(id, key);
    save_record_t record;
    size_t length = sizeof(record);
    result = nvs_get_blob(handle, key, &record, &length);
    if (result == ESP_ERR_NVS_NOT_FOUND) {
      ok = nvs_commit(handle) == ESP_OK;
    } else if (result == ESP_OK && length == sizeof(record) && record.id[0] &&
               memchr(record.id, 0, sizeof(record.id))) {
      /* A hash collision belongs to another component. */
      ok = strcmp(record.id, id) != 0 ||
           (nvs_erase_key(handle, key) == ESP_OK && nvs_commit(handle) == ESP_OK);
    }
    nvs_close(handle);
  }
  pthread_mutex_unlock(&save_lock);
  return ok;
}

#if PET_P4_WASM_AUDIO
static void apply_sample(int index, unsigned session, unsigned revision, bool music) {
  if (atomic_load(&requested) != session || atomic_load(&requested_revision) != revision) return;
  if (index == HACHI_SAMPLE_STOP) {
    pet_p4_audio_wasm_channel_stop(session, music);
  } else if (index >= 0) {
    uint32_t generation = pet_p4_wasm_speech_generation(revision);
    pet_cmedia_speech_lease_t cue = {0};
    if (pet_cmedia_speech_pin_try_at((unsigned)index, generation, &cue)) {
      if (atomic_load(&requested) == session && atomic_load(&requested_revision) == revision &&
          pet_p4_wasm_speech_generation(revision) == generation)
        (void)pet_p4_audio_wasm_channel_play(session, cue.data, cue.bytes, music ? 30 : 70, music);
      (void)pet_cmedia_unpin_deferred(cue.token);
    }
  }
}
#endif

void pet_p4_wasm_keyboard_view_draw(unsigned revision, bool frame_tracks, uint16_t *panel,
                                    const uint8_t *(*glyph)(char)) {
  unsigned session = 0;
  const int sample = desktop_draw_view(revision, frame_tracks, panel, glyph, &session);
  // Audio pins and mixer locks belong on the worker, never in LCD scanout.
  desktop_offer_shown_sample(session, sample);
}

static void apply_effects(const hachi_runtime_t *runtime, unsigned session) {
  if (atomic_load(&requested) != session) return;
  if (runtime->tone_count) {
    hachi_tone_t tone = runtime->tones[runtime->tone_count - 1];
    pet_p4_wasm_trial_tone(tone.hz, tone.ms, tone.volume);
  }
  if (runtime->media_command) {
    command_t command = {session, runtime->media_command};
    xQueueSend(commands, &command, 0);
  }
}

static portMUX_TYPE host_lock = portMUX_INITIALIZER_UNLOCKED;
static unsigned host_session, uv_session;
static uint64_t uv_requested_at;
static uint32_t uv_sample_seconds;
static int32_t uv_index;
static unsigned weather_session;
static uint64_t weather_demand_ms, weather_received_ms;
static hachi_snapshot_t weather;
static bool weather_active(uint64_t now) {
  return weather_session && weather_session == atomic_load(&requested) && atomic_load(&requested_revision)
      && now >= weather_demand_ms && now - weather_demand_ms <= 8000;
}
bool pet_p4_weather_requested(uint64_t now) {
  portENTER_CRITICAL(&host_lock);
  bool active = weather_active(now);
  portEXIT_CRITICAL(&host_lock);
  return active;
}
static bool weather_field(const cJSON *item, const char *name, int min, int max, int *out) {
  const cJSON *v = cJSON_GetObjectItemCaseSensitive(item, name);
  if (!cJSON_IsNumber(v) || v->valuedouble != v->valueint || v->valueint < min || v->valueint > max) return false;
  *out = v->valueint;
  return true;
}
void pet_p4_weather_update(const cJSON *value, uint64_t now) {
  hachi_snapshot_t next = {0};
  int temp, condition, wind;
  const cJSON *at = cJSON_GetObjectItemCaseSensitive(value, "at");
  if (cJSON_IsNumber(at) && at->valuedouble >= 1577836800.0 && at->valuedouble <= 4102444799.0
      && at->valuedouble == (double)(uint32_t)at->valuedouble
      && weather_field(value, "temp", -10000, 7000, &temp)
      && weather_field(value, "condition", 0, 7, &condition)
      && weather_field(value, "wind", 0, 65535, &wind) && (wind <= 1500 || wind == 65535)) {
    next.time_ms = (uint64_t)at->valuedouble * 1000;
    next.value = temp;
    next.age_ms = (uint32_t)wind | ((uint32_t)condition << 16);
  }
  portENTER_CRITICAL(&host_lock);
  if (weather_active(now)) { weather = next; weather_received_ms = now; }
  portEXIT_CRITICAL(&host_lock);
}
enum { UV_FRESH_MS = 30 * 60 * 1000, UV_STALE_MS = 60 * 60 * 1000 };

__attribute__((optimize("Os")))
bool pet_p4_wasm_uv_requested(uint64_t now_ms) {
  portENTER_CRITICAL(&host_lock);
  bool active = uv_session && uv_session == atomic_load(&requested)
    && atomic_load(&requested_revision) && (now_ms < uv_requested_at || now_ms - uv_requested_at < 6000);
  portEXIT_CRITICAL(&host_lock);
  return active;
}

__attribute__((optimize("Os")))
void pet_p4_wasm_uv_update(const cJSON *value) {
  uint32_t sample_seconds = 0;
  int32_t index = 0;
  if (cJSON_IsObject(value)) {
    const cJSON *time = cJSON_GetObjectItemCaseSensitive(value, "sampleSeconds");
    const cJSON *uvi = cJSON_GetObjectItemCaseSensitive(value, "indexCenti");
    if (!cJSON_IsNumber(time) || !(time->valuedouble >= 1577836800.0
        && time->valuedouble <= 4102444799.0)
        || time->valuedouble != (double)(uint32_t)time->valuedouble
        || !cJSON_IsNumber(uvi) || uvi->valuedouble != uvi->valueint
        || uvi->valueint < 0 || uvi->valueint > 2500) return;
    sample_seconds = (uint32_t)time->valuedouble;
    index = uvi->valueint;
  } else if (!cJSON_IsNull(value)) return;
  portENTER_CRITICAL(&host_lock);
  uv_sample_seconds = sample_seconds;
  uv_index = index;
  portEXIT_CRITICAL(&host_lock);
}

__attribute__((optimize("Os")))
static int read_host_snapshot(int kind, hachi_snapshot_t *out, bool request_uv) {
  uint64_t now_ms = esp_timer_get_time() / 1000;
  if (kind == HACHI_HOST_WEATHER) {
    if (!request_uv) return HACHI_HOST_UNAVAILABLE;
    portENTER_CRITICAL(&host_lock);
    if (weather_session != host_session) weather.time_ms = 0;
    weather_session = host_session;
    weather_demand_ms = now_ms;
    bool ready = weather.time_ms && now_ms >= weather_received_ms && now_ms - weather_received_ms <= 8000;
    if (ready) *out = weather;
    portEXIT_CRITICAL(&host_lock);
    return ready ? HACHI_HOST_READY : HACHI_HOST_UNAVAILABLE;
  }
  if (kind == HACHI_HOST_AGENT_USAGE) {
    uint64_t counts[2];
    if (!pet_p4_widget_agent_usage(now_ms, &counts[0], &counts[1])) return HACHI_HOST_UNAVAILABLE;
    memcpy(out, counts, sizeof(counts));
    return HACHI_HOST_READY;
  }
  if (kind == HACHI_HOST_MONOTONIC) {
    out->time_ms = now_ms;
    return HACHI_HOST_READY;
  }
  if (kind == HACHI_HOST_LOCAL) {
    return pet_p4_miniapp_clock_snapshot(now_ms, &out->time_ms, &out->value, &out->age_ms)
      ? HACHI_HOST_READY : HACHI_HOST_UNAVAILABLE;
  }
  portENTER_CRITICAL(&host_lock);
  if (request_uv) {
    uv_session = host_session;
    uv_requested_at = now_ms;
  }
  uint32_t seconds = uv_sample_seconds;
  int32_t index = uv_index;
  portEXIT_CRITICAL(&host_lock);
  uint64_t utc_ms;
  int32_t offset;
  uint32_t age;
  if (!seconds || !pet_p4_miniapp_clock_snapshot(now_ms, &utc_ms, &offset, &age))
    return HACHI_HOST_UNAVAILABLE;
  uint64_t sample = (uint64_t)seconds * 1000;
  int64_t delta = (int64_t)utc_ms - (int64_t)sample;
  if (delta < -60000 || delta > UV_STALE_MS) return HACHI_HOST_UNAVAILABLE;
  out->time_ms = sample;
  out->value = index;
  out->age_ms = delta > 0 ? (uint32_t)delta : 0;
  return out->age_ms > UV_FRESH_MS ? HACHI_HOST_STALE : HACHI_HOST_READY;
}

static int read_host(int kind, hachi_snapshot_t *out) {
  return read_host_snapshot(kind, out, true);
}

static int read_install_host(int kind, hachi_snapshot_t *out) {
  return read_host_snapshot(kind, out, false);
}

static void check_install(install_check_t *check) {
  uint16_t *scratch = heap_caps_malloc(FRAME_PIXELS * sizeof(*scratch), MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
  if (!scratch) {
    snprintf(check->error, sizeof(check->error), "WASM validation framebuffer unavailable");
  } else {
    hachi_runtime_t candidate = {0};
    if (hachi_open_host(&candidate, check->bytes, check->size, scratch, FRAME_PIXELS, &check->saves,
                        read_install_host, esp_random, check->error, sizeof(check->error))) {
      candidate.media_allowed = check->radio;
      check->ok = hachi_frame_run(&candidate, 33);
      if (!check->ok) {
        const char *error = wasm_runtime_get_exception(candidate.instance);
        snprintf(check->error, sizeof(check->error), "%s", error ? error : "WASM first frame failed");
      }
      hachi_close(&candidate);
    }
    free(scratch);
  }
  xSemaphoreGive(check->done);
  release_install_check(check);
}

static void module_hash(const uint8_t *bytes, size_t size, char hash[65]) {
  uint8_t digest[32];
  hash[0] = 0;
  if (mbedtls_sha256(bytes, size, digest, 0) != 0) return;
  for (unsigned i = 0; i < sizeof(digest); ++i)
    snprintf(hash + i * 2, 3, "%02x", digest[i]);
}

/* The worker serializes both guests. Their backing modules, saves and leases
 * stay at stable addresses for their entire lifetime. */
typedef struct {
  hachi_runtime_t runtime;
  pet_net_lease_t lease;
  hachi_saves_t saves;
  save_binding_t binding;
  char id[48], hash[65];
  uint8_t *module;
  uint64_t last_write_ms;
  unsigned session, revision;
  bool resident,initialized;
} wasm_guest_t;

/* save_lock serializes owner revocation with the entire NVS operation.
 * A hidden receiver also has to hold its original network generation. */
static int guest_credential(void *context, hachi_credential_op_t op, unsigned slot,
                            void *buffer, size_t size) {
  wasm_guest_t *g = context;
  if (!g->resident && (g->session != atomic_load(&requested) ||
      g->revision != atomic_load(&requested_revision) ||
      !pet_p4_wasm_package(NULL, 0, NULL, g->revision, NULL, NULL))) return -3;
  int result = -3;
  pthread_mutex_lock(&save_lock);
  if (!g->id[0] || strcmp(g->resident ? receiver_save_owner : save_owner, g->id)) goto done;
#if PET_COMPONENT_NETWORK_ENABLED
  pet_net_host_t *host = g->resident ? g->lease.host : NULL;
  if (g->resident && !host) goto done;
  if (host) {
    pthread_mutex_lock(&host->mutex);
    if (!host->active || host->generation != g->lease.generation) goto release_host;
  }
#endif
  switch (op) {
    case HACHI_CREDENTIAL_WRITE: result = pet_component_vault_write(g->id, slot, buffer, size); break;
    case HACHI_CREDENTIAL_READ:  result = pet_component_vault_read(g->id, slot, buffer, size); break;
    case HACHI_CREDENTIAL_ERASE: result = pet_component_vault_erase(g->id, slot); break;
  }
#if PET_COMPONENT_NETWORK_ENABLED
release_host:
  if (host) pthread_mutex_unlock(&host->mutex);
#endif
done:
  pthread_mutex_unlock(&save_lock);
  return result;
}

static bool checkpoint_guest(wasm_guest_t *g) {
  if (!g->initialized) return true;
  if (!flush_worker_save(g->id,g->binding,&g->saves,false)) {
    remember_failure(g->id,g->hash,"save persistence failed; retrying");
    return false;
  }
  return true;
}

static void close_guest(wasm_guest_t *g) {
  if(g->id[0]){
    /* A failed guest init must not commit partial writes. */
    if(!flush_worker_save(g->id,g->binding,g->initialized?&g->saves:NULL,true))
      remember_failure(g->id,g->hash,"save pending after exit");
  }
  if (g->lease.generation) pet_net_device_activate(NULL,NULL,&g->lease);
  hachi_close(&g->runtime);
  free(g->module);
  memset(g,0,sizeof *g);
}

static void service_receiver(wasm_guest_t *g,bool hidden,uint64_t now,uint64_t *last) {
#if PET_COMPONENT_NETWORK_ENABLED
  if (!g->runtime.instance) return;
  if (pet_net_generation(g->lease.host)!=g->lease.generation) {
    close_guest(g);
    return;
  }
  unsigned ticket=pet_net_device_take_reply(&g->lease);
  bool ok=!ticket || hachi_event_run(&g->runtime,8,(int)ticket,0);
  if (ok && hidden && now-*last >= 200) {
    uint64_t elapsed = now-*last;
    ok=hachi_event_run(&g->runtime,7,elapsed>60000?60000:(int)elapsed,0);
    *last=now;
  }
  if (!hidden) *last=now;
  if (!ok) {
    remember_failure(g->id,g->hash,"background inbox callback failed");
    close_guest(g);
  } else if (now-g->last_write_ms>=2000) {
    checkpoint_guest(g);
    g->last_write_ms=now;
  }
#else
  (void)g;(void)hidden;(void)now;(void)last;
#endif
}

static void *worker(void *arg) {
  (void)arg;
  xSemaphoreTake(worker_gate, portMAX_DELAY);
  const unsigned flags = MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT;
  uint8_t *pool=NULL,*binary=NULL;
  for (;;) {
    pool = heap_caps_malloc(2 * HACHI_POOL_BYTES, flags);
    binary = heap_caps_malloc(HACHI_MAX_MODULE, flags);
    /* Both buffers rotate into display ownership. Reserve no extra frame
     * and keep the previous allocator as a fallback under fragmentation. */
#if PET_P4_APP_PPA_COPY
    drawing = heap_caps_aligned_alloc(64, FRAME_PIXELS * sizeof(*drawing), flags);
    shown = heap_caps_aligned_alloc(64, FRAME_PIXELS * sizeof(*shown), flags);
    if (!drawing || !shown) {
      free(drawing);
      free(shown);
      drawing = shown = NULL;
    }
#endif
    if (!drawing) drawing = heap_caps_malloc(FRAME_PIXELS * sizeof(*drawing), flags);
    if (!shown) shown = heap_caps_malloc(FRAME_PIXELS * sizeof(*shown), flags);
    if (pool && binary && drawing && shown && hachi_runtime_init(pool,2*HACHI_POOL_BYTES)) break;
    atomic_store(&worker_failed,true);
    free(pool); free(binary); free(drawing); free(shown);
    pool=binary=NULL; drawing=shown=NULL;
    remember_failure("runtime","","runtime memory unavailable; retrying");
    for (unsigned retry=0;retry<20;++retry) {
      install_check_t *check;
      if(xQueueReceive(install_checks,&check,pdMS_TO_TICKS(100))==pdTRUE){
        snprintf(check->error,sizeof(check->error),"WASM runtime recovering");
        xSemaphoreGive(check->done);release_install_check(check);
      }
    }
  }
  atomic_store(&worker_failed,false);

  static EXT_RAM_BSS_ATTR wasm_guest_t foreground, receiver;
  wasm_guest_t *active=&foreground;
  unsigned session=0, loaded_revision=0;
  bool view_audio = false;
  uint64_t prior_ms=0, receiver_ms=0, retry_ms=0;
  uint64_t frame_started_ms = 0;
  unsigned fast_continuations = 0;
  unsigned checked=0;
  while (true) {
    unsigned ticket=atomic_load(&save_request);
    if(ticket){
      if(ticket!=checked){
        checked=ticket;
        if(checkpoint_guest(&foreground)&&checkpoint_guest(&receiver)&&
           ((ticket&UINT32_C(0x80000000))||save_retry_pending(true)))
          atomic_store(&save_ack,ticket);
      }
      vTaskDelay(pdMS_TO_TICKS(10)+1);
      continue;
    }
    install_check_t *check;
    if (xQueueReceive(install_checks, &check, 0) == pdTRUE) check_install(check);
    unsigned target=atomic_load(&requested);
    unsigned revision=atomic_load(&requested_revision);
    unsigned wait_ms = revision ? 30 : 80;
    if(active->runtime.instance && active==&foreground &&
       !pet_p4_wasm_package(NULL,0,NULL,active->revision,NULL,NULL)){
      close_guest(active);
    }
    if (target!=session) {
      desktop_bind(0, NULL, NULL, 0);
      view_audio = false;
      frame_started_ms = 0;
      fast_continuations = 0;
      if(active==&receiver)(void)checkpoint_guest(active);
      close_guest(&foreground);
      active=&foreground;
      session=target;
      loaded_revision=revision;
      char id[48]="", hash[65]="";
      bool radio=false;
      size_t bytes=0;
      if (revision && pet_p4_wasm_package(binary,HACHI_MAX_MODULE,&bytes,revision,id,&radio)) {
        module_hash(binary,bytes,hash);
        cJSON *policy=NULL;
        bool ready=pet_p4_wasm_network_policy(revision,&policy);
        bool resident=ready && cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(policy,"backgroundInbox"));
        if (resident) active=&receiver;
        bool resume=resident && receiver.runtime.instance && !strcmp(id,receiver.id) &&
                    !strcmp(hash,receiver.hash);
#if PET_COMPONENT_NETWORK_ENABLED
        if (resume) resume=pet_net_generation(receiver.lease.host)==receiver.lease.generation;
#endif
        if (!pet_p4_wasm_package(NULL,0,NULL,revision,NULL,NULL)) {
          cJSON_Delete(policy);
          active=&foreground;
          continue;
        }
        host_session=session;
        if (resume) {
          receiver.runtime.screen=drawing;
          atomic_store(&failed_session,0);
        } else {
          close_guest(active);
          if(!bind_worker_save(id,resident,revision,&active->binding,&active->saves)){
            remember_failure(id,hash,"save unavailable; retry after storage recovery");
            atomic_store(&failed_session,session);
            cJSON_Delete(policy);
            continue;
          }
          snprintf(active->id,sizeof active->id,"%s",id);
          snprintf(active->hash,sizeof active->hash,"%s",hash);
          active->resident=resident;
          active->session=session;
          active->revision=revision;
          uint8_t *module=binary;
          if (resident) {
            active->module=heap_caps_malloc(bytes,flags);
            if (active->module) memcpy(active->module,binary,bytes);
            module=active->module;
          }
          if (ready && module && policy) ready=pet_net_device_activate(id,policy,&active->lease);
          // Both bindings must belong to the installed revision when init starts.
          ready = ready && pet_p4_wasm_package(NULL,0,NULL,revision,NULL,NULL);
          hachi_service_fn service=NULL;
#if PET_COMPONENT_NETWORK_ENABLED
          if (active->lease.generation) service=pet_net_call;
#endif
          char error[128]="module or service unavailable";
          if (ready && module && hachi_open_bound(&active->runtime,module,bytes,drawing,FRAME_PIXELS,
              &active->saves,read_host,esp_random,service,&active->lease,guest_credential,active,error,sizeof error)) {
            hachi_set_data_reader(&active->runtime, read_data, NULL, sizeof(pet_p4_data_record_t));
            atomic_store(&failed_session,0);
            active->initialized=true;
            active->runtime.media_allowed=radio;
          } else {
            remember_failure(id,hash,error);
            close_guest(active);
            atomic_store(&failed_session,session);
          }
        }
        if (!radio && active->runtime.instance && atomic_load(&failed_session) != session) {
          desktop_bind(session, id, hash, active->runtime.desktop_input);
          view_audio = desktop_bind_view(session, binary, bytes);
          if (view_audio) desktop_update_theme(session, active->saves.values);
        }
        cJSON_Delete(policy);
      }
      prior_ms=esp_timer_get_time()/1000;
    }
    uint64_t clock_ms=esp_timer_get_time()/1000;
    service_receiver(&receiver,active!=&receiver,clock_ms,&receiver_ms);
    if(clock_ms-retry_ms>=5000){
      retry_ms=clock_ms;
      (void)save_retry_pending(false);
    }
    if (active==&foreground && clock_ms-foreground.last_write_ms>=2000) {
      checkpoint_guest(&foreground);
      foreground.last_write_ms=clock_ms;
    }
    if (active->runtime.instance && loaded_revision == revision) {
      input_t input;
      bool ok = true;
#if PET_P4_WASM_AUDIO
      int sample_index = HACHI_SAMPLE_NONE, music_index = HACHI_SAMPLE_NONE;
#endif
      /* Physical edges win. Spend at most four of the existing per-frame
       * event budget on desktop input, even when a full text is pending. */
      unsigned pc_events = 0;
      for (int i = 0; i < INPUT_QUEUE_SIZE; ++i) {
        if (!xQueueReceive(inputs, &input, 0)) {
          if (pc_events >= 4 || !desktop_next(session, &input)) break;
          ++pc_events;
        }
        if (input.session != session) continue;
        if (!(ok = hachi_event_run(&active->runtime, input.type, input.a, input.b))) break;
        if (view_audio) desktop_update_theme(session, active->saves.values);
        apply_effects(&active->runtime, session);
#if PET_P4_WASM_AUDIO
        if (active->runtime.sample_index != HACHI_SAMPLE_NONE) sample_index = active->runtime.sample_index;
        if (active->runtime.music_index != HACHI_SAMPLE_NONE) music_index = active->runtime.music_index;
#endif
      }
      uint64_t now_ms = esp_timer_get_time() / 1000;
      uint64_t dt = now_ms - prior_ms;
      prior_ms = now_ms;
      if (ok && active->runtime.media_allowed) {
        vTaskDelay(pdMS_TO_TICKS(10));
        continue;
      }
      if (active->runtime.frame_continuation && !frame_started_ms) frame_started_ms = now_ms;
      if (ok && hachi_frame_run(&active->runtime, dt > 80 ? 80 : (int)dt)) {
        if (view_audio) desktop_update_theme(session, active->saves.values);
        apply_effects(&active->runtime, session);
        if (active->runtime.frame_pending) {
          atomic_fetch_add(&frame_continuations, 1);
          if (fast_continuations < MAX_FAST_CONTINUATIONS) {
            ++fast_continuations;
            wait_ms = FRAME_YIELD_MS;
          } else {
            // A package that never completes still pays a periodic full delay.
            fast_continuations = 0;
          }
        } else {
          xSemaphoreTake(frame_lock, portMAX_DELAY);
          uint16_t *old = shown;
          shown = drawing;
          drawing = old;
          shown_text.count = active->runtime.text.count;
          memcpy(shown_text.items, active->runtime.text.items, shown_text.count * sizeof(shown_text.items[0]));
          shown_session = session;
          shown_revision = revision;
          shown_tracks = desktop_tracks_enabled(session);
          xSemaphoreGive(frame_lock);
          active->runtime.screen = drawing;
          atomic_fetch_add(&rendered_frames, 1);
        }
#if PET_P4_WASM_AUDIO
        if (active->runtime.sample_index != HACHI_SAMPLE_NONE) sample_index = active->runtime.sample_index;
        if (active->runtime.music_index != HACHI_SAMPLE_NONE) music_index = active->runtime.music_index;
        apply_sample(music_index, session, loaded_revision, true);
        apply_sample(sample_index, session, loaded_revision, false);
        if (view_audio) {
          const int shown_sample = desktop_take_shown_sample(session);
          if (shown_sample >= 0) apply_sample(shown_sample, session, loaded_revision, false);
        }
#endif
        // For the 33 ms profile, ordinary WASM should meet the same frame
        // period as continuations instead of sleeping 30 ms after each draw.
        if (!active->runtime.frame_pending &&
            (active->runtime.frame_continuation || CONFIG_PET_P4_MAIN_RENDER_INTERVAL_MS == 33)) {
          const uint64_t frame_start = active->runtime.frame_continuation ? frame_started_ms : now_ms;
          const uint64_t work_ms = esp_timer_get_time() / 1000 - frame_start;
          const unsigned period = CONFIG_PET_P4_MAIN_RENDER_INTERVAL_MS;
          wait_ms = work_ms + FRAME_YIELD_MS < period
              ? period - (unsigned)work_ms : FRAME_YIELD_MS;
          frame_started_ms = 0;
          fast_continuations = 0;
        }
      } else {
        const char *error = wasm_runtime_get_exception(active->runtime.instance);
        remember_failure(active->id, active->hash, error);
        ESP_LOGE(TAG, "%s trapped: %s", active->id, error);
#if PET_P4_WASM_AUDIO
        pet_p4_audio_wasm_speech_stop(session);
#endif
        xSemaphoreTake(frame_lock, portMAX_DELAY);
        shown_session = 0;
        atomic_store(&failed_session, session);
        xSemaphoreGive(frame_lock);
        close_guest(active);
      }
    }
    const TickType_t wait_ticks = pdMS_TO_TICKS(wait_ms);
    if (active->runtime.instance && loaded_revision == revision &&
        !active->runtime.frame_pending && !active->runtime.frame_continuation &&
        wait_ticks > 1) {
      vTaskDelay(1);
      input_t pending_input;
      (void)xQueuePeek(inputs, &pending_input, wait_ticks - 1);
    } else {
      vTaskDelay(wait_ticks ? wait_ticks : 1);
    }
  }
}

static bool start(void) {
  worker_gate = xSemaphoreCreateBinary();
  inputs = xQueueCreate(INPUT_QUEUE_SIZE, sizeof(input_t));
  commands = xQueueCreate(8, sizeof(command_t));
  frame_lock = xSemaphoreCreateMutex();
  install_checks = xQueueCreate(1, sizeof(install_check_t *));
  esp_pthread_cfg_t saved;
  bool had_config = esp_pthread_get_cfg(&saved) == ESP_OK;
  esp_pthread_cfg_t config = esp_pthread_get_default_config();
  // The synchronous Mirui renderer runs below the WAMR interpreter and
  // keeps projection and tile state on this same native stack.
  config.stack_size = HACHI_STACK_ENABLED ? 28672 : 16384;
#if HACHI_STACK_ENABLED && !defined(CONFIG_FREERTOS_UNICORE)
  // Keep long native raster calls off the LCD composition task's core.
#if defined(CONFIG_ESP_MAIN_TASK_AFFINITY_CPU1)
  config.pin_to_core = 0;
#else
  config.pin_to_core = 1;
#endif
#endif
  config.thread_name = "pet_wasm";
  pthread_t thread;
  atomic_store(&worker_failed, false);
  bool ready = worker_gate && inputs && commands && frame_lock && install_checks &&
    esp_pthread_set_cfg(&config) == ESP_OK && pthread_create(&thread, NULL, worker, NULL) == 0;
  esp_pthread_cfg_t defaults = esp_pthread_get_default_config();
  esp_pthread_set_cfg(had_config ? &saved : &defaults);
  if (ready) pthread_detach(thread);
  else {
    if(worker_gate)vSemaphoreDelete(worker_gate);
    worker_gate=NULL;
    if(inputs)vQueueDelete(inputs);if(commands)vQueueDelete(commands);
    if(install_checks)vQueueDelete(install_checks);if(frame_lock)vSemaphoreDelete(frame_lock);
    inputs=commands=install_checks=NULL;frame_lock=NULL;
  }
  return ready;
}

static bool prepare_worker(bool needed, bool wake) {
  pthread_mutex_lock(&start_lock);
  static int64_t last_attempt;
  if (needed && (!attempted || (!started && esp_timer_get_time()-last_attempt>5000000))) {
    attempted = true;
    last_attempt=esp_timer_get_time();
    started = start();
    if (!started) atomic_store(&worker_failed, true);
  }
  if (started && wake && !worker_requested) {
    worker_requested = true;
    xSemaphoreGive(worker_gate);
  }
  bool ready = started && worker_requested;
  pthread_mutex_unlock(&start_lock);
  return ready;
}

void pet_p4_wasm_reserve_worker(void) {
  // Reserve the native worker stack before LCD, catalog and networking fragment
  // internal RAM. Keep the interpreter pool and framebuffers lazy until needed.
  (void)prepare_worker(true, false);
}

static bool ensure_started(bool needed) { return prepare_worker(needed, needed); }

bool pet_p4_wasm_validate_install(const char *id, const uint8_t *module, size_t size,
                                  bool radio, char *error, size_t error_size) {
  if (!size || size > HACHI_MAX_MODULE || !ensure_started(true) || atomic_load(&worker_failed)) {
    snprintf(error, error_size, "WASM validation runtime unavailable; existing package preserved");
    return false;
  }
  install_check_t *check = heap_caps_calloc(1, sizeof(*check) + size, MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
  if (!check) {
    snprintf(error, error_size, "WASM validation memory unavailable; existing package preserved");
    return false;
  }
  check->done = xSemaphoreCreateBinary();
  if (!check->done) {
    free(check);
    snprintf(error, error_size, "WASM validation unavailable; existing package preserved");
    return false;
  }
  atomic_init(&check->owners, 2);
  if(!load_save(id,&check->saves)){
    release_install_check(check);
    release_install_check(check);
    snprintf(error,error_size,"WASM save unavailable; existing package preserved");
    return false;
  }
  check->radio = radio;
  check->size = size;
  memcpy(check->bytes, module, size);
  if (xQueueSend(install_checks, &check, 0) != pdTRUE) {
    release_install_check(check);
    release_install_check(check);
    snprintf(error, error_size, "WASM validation busy; existing package preserved");
    return false;
  }
  bool finished = xSemaphoreTake(check->done, pdMS_TO_TICKS(2000)) == pdTRUE;
  bool ok = finished && check->ok;
  if (!ok) {
    char hash[65];
    module_hash(module, size, hash);
    const char *why = finished ? check->error : "validation timed out";
    remember_failure(id, hash, why);
    snprintf(error, error_size, "%s: WASM first frame: %s; existing package preserved", id, why);
  }
  release_install_check(check);
  return ok;
}

void pet_p4_wasm_trial_tick(bool visible) {
  unsigned revision=visible?pet_p4_wasm_package(NULL,0,NULL,0,NULL,NULL):0;
  if (!ensure_started(revision != 0)) return;
  if (atomic_load(&requested_revision)!=revision) {
    xQueueReset(inputs);
    desktop_bind(0, NULL, NULL, 0);
    pet_p4_wasm_trial_tone(0,0,0);
#if PET_P4_WASM_AUDIO
    unsigned next_session = atomic_load(&requested) + 1;
    pet_p4_audio_wasm_speech_session(revision ? next_session : 0);
#endif
    atomic_store(&requested_revision,revision);
    atomic_fetch_add(&requested,1);
  }
  static const char *const actions[] = {
    NULL, "media.previous", "media.toggle", "media.next", "media.down", "media.up", "media.queue", "media.select"
  };
  command_t cmd;
  for (int i = 0; i < 8 && xQueueReceive(commands, &cmd, 0); ++i) {
    if (cmd.session != atomic_load(&requested) || !revision ||
        cmd.action < 1 || (unsigned)cmd.action >= sizeof(actions) / sizeof(actions[0])) continue;
    char source[48];
    if (pet_p4_miniapp_media_config(source, NULL) && !strcmp(source, radio_source))
      pet_p4_media_live_action(source, actions[cmd.action]);
  }
}

static unsigned active_trial(void) {
  unsigned revision=atomic_load(&requested_revision);
  return revision&&pet_p4_wasm_package(NULL,0,NULL,revision,NULL,NULL)?atomic_load(&requested):0;
}

static bool active_radio(void) {
  char id[48];
  return pet_p4_miniapp_active_id(id,sizeof(id))&&!strcmp(id,"city-radio");
}

static unsigned canvas_session(void) {
  return active_radio()?0:active_trial();
}

bool pet_p4_wasm_trial_pointer_active(void) { return canvas_session() != 0; }

static bool submit(unsigned session, int type, int a, int b) {
  input_t input = {session, type, a, b};
  unsigned reserve = type == 2 ? INPUT_EDGE_RESERVE : (type == 3 || type == 6 ? 0 : 1);
  if (uxQueueSpacesAvailable(inputs) <= reserve ||
      xQueueSend(inputs, &input, 0) != pdTRUE) {
    atomic_fetch_add(&dropped_inputs, 1);
    return false;
  }
  return true;
}

bool pet_p4_wasm_trial_pointer(const pet_p4_pointer_event_t *event) {
  static unsigned last_move_session;
  static int last_move_x = -1, last_move_y = -1;
  unsigned session = canvas_session();
  if (!session) return false;
  int type = event->kind == PET_P4_POINTER_CANCEL ? 6 : 1 + event->kind;
  if (type == 2) {
    if (last_move_session == session && last_move_x == event->x && last_move_y == event->y) {
      return true;
    }
    last_move_session = session;
    last_move_x = event->x;
    last_move_y = event->y;
  } else {
    last_move_session = 0;
    last_move_x = last_move_y = -1;
  }
  (void)submit(session, type, event->x, event->y);
  return true;
}

unsigned pet_p4_wasm_action_key(const char *action, bool media) {
  if (!action) return 0;
  static const char *const local[] = {"lab.left", "lab.right", "lab.up", "lab.down", "lab.a", "lab.b", NULL};
  static const char *const remote[] = {"media.previous", "media.next", "media.up", "media.down", "media.toggle", "media.queue", "media.select"};
  const char *const *map = media ? remote : local;
  for (unsigned i = 0; i < 7; ++i)
    if (map[i] && !strcmp(map[i], action)) return i + 1;
  return 0;
}

bool pet_p4_wasm_trial_action(const char *action, bool *accepted) {
  unsigned session = active_trial();
  if (!session) return false;
  unsigned key = pet_p4_wasm_action_key(action, active_radio());
  if (!key) return false;
  *accepted = submit(session, 4, (int)key, 0);
  return true;
}

pet_wasm_draw_state_t pet_p4_wasm_trial_draw(
    const char *id, unsigned revision, uint16_t *frame, void (*draw_text)(const hachi_text_t *),
    void (*copy_frame)(void *, const void *, size_t), bool *frame_tracks) {
  if (frame_tracks) *frame_tracks = false;
  if (!frame || !revision || !strcmp(id, "city-radio")) return PET_WASM_DRAW_NONE;
  if (atomic_load(&worker_failed)) return PET_WASM_DRAW_FAILED;
  unsigned session = atomic_load(&requested);
  if (!session || atomic_load(&requested_revision) != revision) return PET_WASM_DRAW_PENDING;
  if (!xSemaphoreTake(frame_lock, portMAX_DELAY)) return PET_WASM_DRAW_PENDING;
  bool ready = shown_session == session && shown_revision == revision;
  bool failed = atomic_load(&failed_session) == session;
  render_text.count = 0;
  if (ready) {
    /* Never submit an asynchronous job here. The worker can reuse shown
     * for its next frame immediately after the semaphore is released. */
    if (copy_frame) copy_frame(frame, shown, FRAME_PIXELS * sizeof(*shown));
    else memcpy(frame, shown, FRAME_PIXELS * sizeof(*shown));
    render_text.count = shown_text.count;
    if (frame_tracks) *frame_tracks = shown_tracks;
    memcpy(render_text.items, shown_text.items, render_text.count * sizeof(render_text.items[0]));
  }
  xSemaphoreGive(frame_lock);
  if (draw_text) {
    for (unsigned i = 0; i < render_text.count; ++i) draw_text(&render_text.items[i]);
  }
  if (ready) return PET_WASM_DRAW_READY;
  return failed ? PET_WASM_DRAW_FAILED : PET_WASM_DRAW_PENDING;
}
