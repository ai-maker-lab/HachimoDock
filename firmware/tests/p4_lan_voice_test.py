import subprocess
from pathlib import Path


def test_physical_hold_owns_wireless_dictation_and_confirmation(tmp_path):
    main = Path(__file__).resolve().parents[1] / "main"
    harness = tmp_path / "voice.c"
    harness.write_text(r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdatomic.h>
#include <string.h>

typedef int portMUX_TYPE;
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(x) ((void)(x))
#define portEXIT_CRITICAL(x) ((void)(x))
#define pdTRUE 1
#define pdMS_TO_TICKS(ms) (ms)
static int lock = 1, last_take_timeout = -1;
static bool paired = true, online = true;
static atomic_bool forget_pending, usb_client_active;
static atomic_bool control_trusted = true;
static uint32_t generation = 8;
static uint64_t now = 1000;
static uint64_t clock_ms(void) { return now; }
static int xSemaphoreTake(int l, int t) { (void)l; last_take_timeout = t; return 1; }
static void xSemaphoreGive(int l) { (void)l; }
static bool pet_device_wifi_online(void) { return online; }
static void ota_wire_put_u32(uint8_t *p, uint32_t n) {
  for (unsigned i = 0; i < 4; ++i) p[i] = n >> (24 - i * 8);
}
#define PET_P4_AGENT_MAX 64
#define PET_P4_SESSION_QUEUE_ID_MAX 128
#define portMAX_DELAY 100
#define LAN_LEASE_MS 10000
static uint64_t client_seen_ms = 900;
typedef struct { unsigned session_queue_count; char current_session_agent[64], current_session_id[128]; } pet_p4_runtime_state_t;
#include "pet_p4_lan_voice.inc"

int main(void) {
  pet_p4_runtime_state_t state = {0};
  strcpy(state.current_session_agent, "workbuddy"); strcpy(state.current_session_id, "work-1");
  pet_p4_lan_select_session(&state, -1);
  assert(manual_selection.sequence == 1 && manual_selection.direction == -1);
  assert(!strcmp(manual_selection.agent, "workbuddy"));
  atomic_store(&usb_client_active, true);
  pet_p4_lan_select_session(&state, 1);
  assert(manual_selection.sequence == 1);
  atomic_store(&usb_client_active, false);
  bool empty = false;
  uint8_t reply[8] = {0};
  assert(!pet_p4_lan_voice_press(&state, 1, now));
  assert(!lan_voice_claim(1, generation, &empty));
  pet_p4_lan_voice_button(1, true);
  assert(pet_p4_lan_voice_press(&state, 1, now));
  assert(last_take_timeout == pdMS_TO_TICKS(10) && lan_voice_held());
  assert(!strcmp(pressed_selection.agent, "workbuddy") && !strcmp(pressed_selection.session, "work-1"));
  lan_voice_status(generation, reply);
  assert(reply[3] == 1 && !reply[7]);
  assert(!lan_voice_claim(1, generation + 1, &empty));
  assert(lan_voice_claim(1, generation, &empty) && empty);
  assert(!lan_voice_claim(1, generation, &empty));
  atomic_store(&voice_mic_token, 1);
  assert(pet_p4_lan_voice_mic_allowed());
  atomic_store(&usb_client_active, true);
  assert(!pet_p4_lan_voice_mic_allowed());
  atomic_store(&usb_client_active, false);
  pet_p4_lan_voice_button(2, false);
  assert(pet_p4_lan_voice_mic_allowed());
  uint64_t released_at = now;
  pet_p4_lan_voice_button(1, false);
  assert(!lan_voice_held() && !pet_p4_lan_voice_mic_allowed() && lan_voice_released(1));
  assert(!pet_p4_lan_voice_confirm(released_at, now + 1));
  assert(!pet_p4_lan_voice_confirm(released_at - 1, now + 1));
  ++now;
  assert(pet_p4_lan_voice_confirm(now, now));
  assert(!pet_p4_lan_voice_confirm(now + 1, now + 1));
  memset(reply, 0, sizeof(reply));
  lan_voice_status(generation, reply);
  assert(!reply[3] && reply[7] == 1);
  now += LAN_VOICE_PEEK_MS + 500;
  memset(reply, 0, sizeof(reply));
  lan_voice_status(generation, reply);
  assert(reply[7] == 1);
  now += LAN_VOICE_CONFIRM_MS;
  memset(reply, 0, sizeof(reply));
  lan_voice_status(generation, reply);
  assert(!reply[7]);
  pet_p4_lan_voice_button(1, true);
  assert(pet_p4_lan_voice_press(&state, 1, ++now));
  assert(lan_voice_held() && !lan_voice_released(1));
  now += LAN_VOICE_PEEK_MS;
  assert(!lan_voice_claim(2, generation, &empty));
  pet_p4_lan_voice_button(1, false);
  assert(!lan_voice_held() && !lan_voice_released(2) && !pet_p4_lan_voice_confirm(now + 1, now + 1));
  pet_p4_lan_voice_button(1, true);
  assert(pet_p4_lan_voice_press(&state, 1, ++now) && lan_voice_held());
  pet_p4_lan_voice_cancel();
  assert(!lan_voice_held());
}
''')
    binary = tmp_path / "voice"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Werror", "-I", str(main),
                    str(harness), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)


def test_wifi_voice_confirm_enforces_context_gesture_and_connection_guards(tmp_path):
    root = Path(__file__).resolve().parents[1]
    input_src = (root / "main/pet_p4_input.c").read_text()
    start = input_src.index("static bool usb_voice_confirm_allowed(")
    emit = input_src[start:input_src.index("/* Run after the input queue", start)]
    harness = tmp_path / "wifi_confirm.c"
    harness.write_text(r'''
#include "pet_p4_protocol.h"
#include "cJSON.h"
#include <assert.h>
#include <stdatomic.h>
#include <string.h>

#define PET_P4_INPUT_CONFIG_VERSION 1
typedef struct { unsigned control; int delta; uint64_t ts_ms; } pet_p4_input_event_t;
typedef struct { char action[20], value[20]; } pet_p4_input_binding_t;
static unsigned g_event_sequence, g_input_config_epoch, confirms, sent_lines;
static uint64_t last_press_ms, last_now_ms;
static atomic_uint g_dropped_events;
static bool queue_full;
static bool pet_p4_input_try_decision(pet_p4_send_line_fn send,void *ctx,const char *line){
  if(queue_full)return false;
  send(line,ctx);return true;
}
static bool ota_active, audio_conv_active, state_conv_active, usb_connected;
const char *pet_p4_boot_identity(void) { return "0123456789abcdef"; }
static uint64_t now = 500;
static uint64_t esp_timer_get_time(void) { return now * 1000; }
static const char *control_name(unsigned control) { return control ? "encoder" : "sw1"; }
static bool pet_p4_ota_transfer_active(void) { return ota_active; }
static bool pet_p4_audio_conversation_active(void) { return audio_conv_active; }
static bool pet_p4_conversation_active(const pet_p4_runtime_state_t *s) { (void)s; return state_conv_active; }
bool pet_p4_state_usb_client_connected(const pet_p4_runtime_state_t *s, unsigned long long t) { (void)s; (void)t; return usb_connected; }
static bool pet_p4_lan_voice_confirm(uint64_t press_ms, uint64_t n) {
  last_press_ms = press_ms; last_now_ms = n; confirms++; return true;
}
static bool pet_p4_lan_realtime_press(const pet_p4_runtime_state_t *s, uint64_t p, uint64_t n) {
  (void)s; (void)p; (void)n; return false;
}
static void sink(const char *line, void *ctx) { (void)line; (void)ctx; sent_lines++; }
''' + emit + r'''
static void trigger(pet_p4_runtime_state_t *s, const char *gesture, uint64_t ts) {
  pet_p4_input_event_t ev = {.control = 0, .ts_ms = ts};
  send_input_event(s, sink, NULL, &ev, "button.sw1.short_press", gesture, NULL, "page_enter", false);
}

int main(void) {
  pet_p4_runtime_state_t s = {.screen_page = "main", .board_device_id = "test", .lan_client_connected = true};
  trigger(&s, "long_press", 450); assert(confirms == 0 && sent_lines == 1);
  strcpy(s.screen_page, "app"); trigger(&s, "short_press", 450); assert(confirms == 0);
  strcpy(s.screen_page, "main");
  s.session_voice_active = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  s.session_voice_active = false;
  s.approval_active = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  s.approval_active = false;
  s.asset_transfer_active = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  s.asset_transfer_active = false;
  ota_active = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  ota_active = false;
  state_conv_active = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  state_conv_active = false;
  audio_conv_active = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  audio_conv_active = false;
  s.lan_client_connected = false; trigger(&s, "short_press", 450); assert(confirms == 0);
  s.lan_client_connected = true;
  usb_connected = true; trigger(&s, "short_press", 450); assert(confirms == 0);
  usb_connected = false;
  unsigned before = sent_lines;
  trigger(&s, "short_press", 455);
  assert(confirms == 1 && last_press_ms == 455 && last_now_ms == 500 && sent_lines == before);
  return 0;
}
''')
    cjson = root / "tests/vendor/cjson"
    binary = tmp_path / "wifi_confirm"
    subprocess.run(["cc", "-std=c11", "-DPET_P4_SYSTEM_WIFI=1", "-Wall", "-Wextra", "-Werror",
                    "-Wno-deprecated-declarations", "-I", str(root / "main"), "-I", str(cjson),
                    str(root / "main/pet_p4_voice_feedback.c"), str(cjson / "cJSON.c"),
                    str(harness), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)


def test_audio_wifi_start_preempts_music_instrument_fruit_sfx_and_rejects_conflicts(tmp_path):
    root = Path(__file__).resolve().parents[1]
    audio_src = (root / "main/pet_p4_audio.c").read_text()
    block = audio_src[audio_src.index("static bool audio_wifi_conflict_locked(void) {"):audio_src.index("esp_err_t pet_p4_audio_wifi_start(")]
    harness = tmp_path / "wifi_audio_start.c"
    harness.write_text(r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stddef.h>

typedef int esp_err_t;
typedef uint32_t pet_p4_audio_wifi_session_t;
typedef void (*pet_p4_audio_wifi_capture_fn)(void *, pet_p4_audio_wifi_session_t, uint64_t, const uint8_t *, bool);
#define ESP_OK 0
#define ESP_ERR_INVALID_ARG 1
#define ESP_ERR_INVALID_STATE 2
#define ESP_ERR_NO_MEM 3
#define portENTER_CRITICAL(x) ((void)(x))
#define portEXIT_CRITICAL(x) ((void)(x))
static int g_meter_lock, g_stream_lock = 1, g_playback_queue = 1, g_wifi_audio_tap_lock = 1;
static struct { bool running; } g_meter;
static atomic_bool g_capture_requested, g_capture_active, g_conversation, g_conversation_starting;
static atomic_bool g_stream_active, g_stream_playing, g_music, g_fruit_enabled, g_instrument_enabled, g_instrument_hit;
static atomic_uint g_fruit_pending, g_instrument_pending, g_sfx_pending, g_wasm_tone, g_playback_generation, g_wifi_audio_owner, g_wifi_audio_drained_turn;
static atomic_bool g_wifi_audio_fault;
static unsigned g_wasm_remaining, g_wifi_audio_generation, g_wifi_audio_turn, g_wifi_audio_drain_writes;
static bool g_wifi_audio_ptt, g_wifi_audio_play_open, ready = true, enabled = true, playback_ready = true;
static pet_p4_audio_wifi_capture_fn g_wifi_audio_tap;
static void *g_wifi_audio_ctx;
static int g_instrument_core, g_sfx_core;
static const char wifi_ptt_label[] = "wifi-ptt", wifi_capture_label[] = "wifi-cap";
static unsigned flushes, queue_resets, instr_resets, sfx_resets, cext_resets, wasm_preempts, captures, convs;
static bool pet_p4_audio_ready(void) { return ready; }
static bool pet_p4_audio_enabled(void) { return enabled; }
static bool pet_p4_audio_playback_ready(void) { return playback_ready; }
static bool pet_p4_audio_active(void) { return atomic_load(&g_capture_active); }
static bool pet_p4_audio_conversation_active(void) { return atomic_load(&g_conversation); }
static bool pet_p4_audio_stream_playing(void) { return atomic_load(&g_stream_playing); }
static bool pet_p4_audio_music_active(void) { return atomic_load(&g_music); }
static bool audio_wired_lock(void) { return !atomic_load(&g_wifi_audio_owner); }
static void audio_wired_unlock(void) {}
static int xSemaphoreCreateMutex(void) { return 1; }
static void pet_instrument_reset(int *c) { (void)c; instr_resets++; }
static void pet_sfx_reset(int *c) { (void)c; sfx_resets++; }
static bool cext_mix_step(void *p, bool blocked) { assert(!p && blocked); cext_resets++; return false; }
static void wasm_speech_preempt_locked(void) { wasm_preempts++; }
static void xQueueReset(int q) { assert(q); queue_resets++; }
static void audio_stream_flush_locked(void) { atomic_store(&g_music, false); atomic_store(&g_stream_active, false); flushes++; }
static esp_err_t audio_capture_start(bool qe, const char *owner, bool conv, uint32_t tok, void *sel) {
  (void)qe; (void)owner; (void)conv; (void)tok; (void)sel; captures++; return ESP_OK;
}
static esp_err_t audio_conversation_set(bool en, bool hd, const char *sid, const char *owner) {
  (void)en; (void)hd; (void)sid; (void)owner; convs++; return ESP_OK;
}
static esp_err_t pet_p4_audio_wifi_stop(pet_p4_audio_wifi_session_t s) { (void)s; atomic_store(&g_wifi_audio_owner, 0); return ESP_OK; }
static void dummy_tap(void *c, pet_p4_audio_wifi_session_t s, uint64_t n, const uint8_t *p, bool sp) { (void)c;(void)s;(void)n;(void)p;(void)sp; }
''' + block + r'''
int main(void) {
  pet_p4_audio_wifi_session_t s = 0;
  /* Preemptible audio (music, instrument, fruit, SFX, queued cues) succeeds cleanly. */
  atomic_store(&g_music, true); atomic_store(&g_stream_active, true); atomic_store(&g_stream_playing, true);
  atomic_store(&g_instrument_enabled, true); atomic_store(&g_fruit_enabled, true);
  atomic_store(&g_sfx_pending, 1); g_wasm_remaining = 32;
  assert(audio_wifi_start(dummy_tap, NULL, true, true, &s) == ESP_OK && s == 1);
  assert(flushes == 1 && !atomic_load(&g_music) && !atomic_load(&g_instrument_enabled) && !atomic_load(&g_fruit_enabled));
  assert(instr_resets == 1 && sfx_resets == 1 && cext_resets == 1 && wasm_preempts == 1 && queue_resets == 1 && captures == 1);
  /* Active Wi-Fi owner rejects second start. */
  assert(audio_wifi_start(dummy_tap, NULL, false, false, &s) == ESP_ERR_INVALID_STATE && s == 0);
  atomic_store(&g_wifi_audio_owner, 0);
  /* Non-preemptible conflicts reject without flushing. */
  atomic_store(&g_stream_active, true); atomic_store(&g_music, false);
  assert(audio_wifi_start(dummy_tap, NULL, false, false, &s) == ESP_ERR_INVALID_STATE);
  atomic_store(&g_stream_active, false); atomic_store(&g_stream_playing, false);
  g_meter.running = true;
  assert(audio_wifi_start(dummy_tap, NULL, true, false, &s) == ESP_ERR_INVALID_STATE);
  g_meter.running = false;
  atomic_store(&g_capture_active, true);
  assert(audio_wifi_start(dummy_tap, NULL, false, false, &s) == ESP_ERR_INVALID_STATE);
  atomic_store(&g_capture_active, false);
  atomic_store(&g_conversation, true);
  assert(audio_wifi_start(dummy_tap, NULL, true, false, &s) == ESP_ERR_INVALID_STATE);
  atomic_store(&g_conversation, false);
  /* Realtime conversation succeeds over music. */
  atomic_store(&g_music, true); atomic_store(&g_stream_active, true);
  assert(audio_wifi_start(dummy_tap, NULL, false, false, &s) == ESP_OK && s == 2 && flushes == 2 && convs == 1);
  return 0;
}
''')
    binary = tmp_path / "wifi_audio_start"
    subprocess.run(["cc", "-std=c11", "-DPET_P4_WASM_AUDIO=1", "-Wall", "-Wextra", "-Werror",
                    str(harness), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)
    main_src = (root / "main/pet_p4_main.c").read_text()
    inst = main_src[main_src.index("pet_p4_audio_instrument_set("):main_src.index("pet_bubble_pixels_maintain(", main_src.index("pet_p4_audio_instrument_set("))]
    assert "!pet_p4_conversation_active(&g_state)" in inst
