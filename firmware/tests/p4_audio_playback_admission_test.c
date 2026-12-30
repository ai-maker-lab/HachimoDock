/* Exercise the production playback entry points with the real broker, no codec or IO. */
#include "pet_p4_resources_device.h"
#include "pet_p4_audio.h"
#include <assert.h>
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#define ESP_OK 0
#define ESP_ERR_INVALID_STATE -2
#define ESP_ERR_INVALID_ARG -3
#define ESP_ERR_NO_MEM -4
#define portMAX_DELAY 0
#define PET_AUDIO_REALTIME_SCOPE(name) \
  pet_resource_realtime_t name __attribute__((cleanup(pet_resources_device_realtime_end))) = {0}

static unsigned depth, g_stream_lock = 1, g_stream_ingress_lock = 2;
static void xSemaphoreTakeRecursive(unsigned lock, int wait) {
  (void)wait; assert(lock == g_stream_lock); depth++;
}
static void xSemaphoreGiveRecursive(unsigned lock) { assert(lock == g_stream_lock && depth); depth--; }
static void xSemaphoreTake(unsigned lock, int wait) { (void)wait; assert(depth && lock == g_stream_ingress_lock); }
static void xSemaphoreGive(unsigned lock) { assert(depth && lock == g_stream_ingress_lock); }

static pet_resource_realtime_t g_conversation_realtime, g_stream_realtime;
static char g_conversation_session[64] = "rtc-ab", g_stream_session[64];
static atomic_bool g_conversation = true, g_conversation_half_duplex, g_conversation_starting;
static atomic_bool g_capture_requested = true, g_capture_active = true, g_music;
static atomic_bool g_stream_playing, g_stream_ended, g_stream_active;
static atomic_uint g_stream_received_bytes, g_stream_played_bytes, g_stream_underruns;
static atomic_size_t g_stream_head, g_stream_tail;
static bool afe_ready = true, allocation_fail;
static uint8_t ring, *g_stream_ring = &ring;
static pet_resource_owner_t probe;
static void blocked(pet_resource_kind_t kind) {
  pet_resource_lease_t lease = {0};
  assert(pet_resources_device_acquire(probe, kind, 1, &lease) == PET_RESOURCE_PROTECTED);
}
static bool stream_ring_ensure(void) {
  assert(depth);
  /* An existing decoder may finish, but the stream is not published yet. */
  blocked(PET_RESOURCE_CACHED_VIDEO);
  blocked(PET_RESOURCE_STORAGE_WORK);
  if (!g_stream_ring && !allocation_fail) g_stream_ring = &ring;
  return g_stream_ring != NULL;
}
bool pet_p4_audio_playback_ready(void) { return true; }
static bool pet_p4_afe_ready(void) { return afe_ready; }
void pet_p4_audio_stream_flush(void) { atomic_store(&g_music, false); }
void pet_p4_audio_diagnostic(const char *event, const char *session, size_t bytes, bool ok) {
  (void)event; (void)session; (void)bytes; assert(ok && depth);
}

#if PET_P4_SYSTEM_WIFI
#define PET_P4_AUDIO_WIFI_MAX_BYTES (50 * PET_P4_AUDIO_WIFI_FRAME_BYTES)
static atomic_uint g_wifi_audio_owner;
static atomic_bool g_wifi_audio_fault;
static uint32_t g_wifi_audio_turn;
static bool g_wifi_audio_play_open;
static void audio_stream_flush_locked(void) { assert(depth); pet_resources_device_realtime_end(&g_stream_realtime); }
static size_t stream_buffered(void) { return 0; }
static esp_err_t audio_stream_push(const uint8_t *pcm, size_t bytes) { (void)pcm; (void)bytes; return ESP_OK; }
static esp_err_t audio_stream_end(void) { return ESP_OK; }
#endif

#include "production_playback_begin.inc"

#define PET_P4_AUDIO_STREAM_RING_BYTES (96 * 1024)
static unsigned attempts;
static bool wifi6 = true;
static size_t largest = 2 * 1024 * 1024 + PET_P4_AUDIO_STREAM_RING_BYTES;
#if PET_P4_SYSTEM_WIFI
#define MALLOC_CAP_SPIRAM 1u
#define MALLOC_CAP_8BIT 2u
bool pet_p4_is_wifi6_hardware(void) { return wifi6; }
static size_t heap_caps_get_largest_free_block(unsigned caps) {
  assert(depth && caps == (MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT));
  return largest;
}
static void *heap_caps_calloc(size_t n, size_t size, unsigned caps) {
  assert(depth && n == 1 && size == PET_P4_AUDIO_STREAM_RING_BYTES);
  assert(caps == (MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT));
  blocked(PET_RESOURCE_CACHED_VIDEO);
  ++attempts;
  return allocation_fail ? NULL : &ring;
}
#endif
static void reserve_after_capture(esp_err_t err, bool half_duplex) {
  (void)err; (void)half_duplex;
  xSemaphoreTakeRecursive(g_stream_lock, portMAX_DELAY);
#include "production_ring_reserve.inc"
  xSemaphoreGiveRecursive(g_stream_lock);
  assert(!depth && !g_stream_active && !g_stream_head && !g_stream_tail);
}

static void check_turn(const char *session, bool retain) {
  pet_resource_owner_t owner = {0};
  pet_resource_lease_t video = {0};
  assert(pet_resources_device_owner_open(PET_RESOURCE_MASK(PET_RESOURCE_CACHED_VIDEO), &owner) == PET_RESOURCE_OK);
  assert(pet_resources_device_acquire(owner, PET_RESOURCE_CACHED_VIDEO, 1, &video) == PET_RESOURCE_OK);
  esp_err_t result;
#if PET_P4_SYSTEM_WIFI
  if (atomic_load(&g_wifi_audio_owner)) {
    assert(pet_p4_audio_stream_begin(session) == ESP_ERR_INVALID_STATE);
    assert(pet_p4_audio_wifi_play(6, 1, PET_P4_AUDIO_WIFI_PLAY_BEGIN, NULL, 0) == ESP_ERR_INVALID_STATE);
    assert(!depth && pet_resources_device_current(video));
    result = pet_p4_audio_wifi_play(7, g_wifi_audio_turn + 1, PET_P4_AUDIO_WIFI_PLAY_BEGIN, NULL, 0);
  } else
#endif
    result = pet_p4_audio_stream_begin(session);
  assert(!depth && result == (allocation_fail ? ESP_ERR_NO_MEM : ESP_OK));
  assert(pet_resources_device_current(video) == retain);
  pet_resource_usage_t usage;
  pet_resources_device_usage(&usage);
  assert(usage.realtime_reservations == (allocation_fail ? 2 : 3));
  assert(usage.leases[PET_RESOURCE_CACHED_VIDEO] == 1);
  blocked(PET_RESOURCE_STORAGE_WORK);
  blocked(PET_RESOURCE_ASSET_PREPARE);
  assert(pet_resources_device_finish(video) == (retain ? PET_RESOURCE_FINISH_CURRENT : PET_RESOURCE_FINISH_REVOKED));
  pet_resources_device_revoke(owner);
  pet_resources_device_realtime_end(&g_stream_realtime);
}

int main(void) {
  pet_resource_realtime_t capture = {0};
  assert(pet_resources_device_owner_open(PET_RESOURCE_ALL_MASK, &probe) == PET_RESOURCE_OK);
  assert(pet_resources_device_realtime_begin(&g_conversation_realtime) == PET_RESOURCE_OK);
  assert(pet_resources_device_realtime_begin(&capture) == PET_RESOURCE_OK);
  assert(pet_resources_device_realtime_video_ready(capture, true));
  const char *turn = "rtc-ab-1234";
  g_stream_ring = NULL;
  reserve_after_capture(ESP_ERR_INVALID_STATE, false);
  reserve_after_capture(ESP_OK, true);
  wifi6 = false; reserve_after_capture(ESP_OK, false); wifi6 = true;
  --largest; reserve_after_capture(ESP_OK, false); ++largest;
  g_capture_requested = false; reserve_after_capture(ESP_OK, false); g_capture_requested = true;
  assert(!attempts && !g_stream_ring);
  allocation_fail = true; reserve_after_capture(ESP_OK, false); allocation_fail = false;
  assert(!g_stream_ring && attempts == PET_P4_SYSTEM_WIFI);
  reserve_after_capture(ESP_OK, false);
  reserve_after_capture(ESP_OK, false);
  assert(attempts == 2 * PET_P4_SYSTEM_WIFI);
  assert((g_stream_ring != NULL) == PET_P4_SYSTEM_WIFI);
  assert(pet_resources_device_realtime_video_ready(g_conversation_realtime, true));
  check_turn(turn, PET_P4_SYSTEM_WIFI);
  /* An unreserved ring retains the conservative allocation and revocation path. */
  g_stream_ring = NULL;
  allocation_fail = true; check_turn(turn, false);
  allocation_fail = false; check_turn(turn, false);
  check_turn(turn, true);
  check_turn("rtc-ab-greeting", true);
  check_turn("rtc-abc-1234", false);
  check_turn("rtc-ab", false);
  check_turn("rtc-ab-", false);
  check_turn("rtc-ab-012345678901234567890123456789012345678901234567890123456789", false);
  check_turn("other", false);
  check_turn(NULL, false);
  g_music = true; check_turn(turn, false); assert(!g_music);
  g_conversation = false; check_turn(turn, false); g_conversation = true;
  g_capture_requested = false; check_turn(turn, false); g_capture_requested = true;
  g_capture_active = false; check_turn(turn, false); g_capture_active = true;
  g_conversation_starting = true; check_turn(turn, false); g_conversation_starting = false;
  afe_ready = false; check_turn(turn, false);
  g_conversation_half_duplex = true; check_turn(turn, true);
#if PET_P4_SYSTEM_WIFI
  g_wifi_audio_owner = 7;
  check_turn("wifi-realtime", false);
  strcpy(g_conversation_session, "wifi-realtime");
  check_turn("wifi-realtime", true);
#endif
  pet_resources_device_realtime_end(&capture);
  pet_resources_device_realtime_end(&g_conversation_realtime);
  pet_resources_device_revoke(probe);
  pet_resource_usage_t usage;
  pet_resources_device_usage(&usage);
  assert(!usage.live_owners && !usage.revoked_owners && !usage.realtime_reservations);
  return 0;
}
