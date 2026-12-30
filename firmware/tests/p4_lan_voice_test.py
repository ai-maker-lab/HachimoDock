import subprocess
from pathlib import Path


def test_physical_hold_owns_wireless_dictation_and_confirmation(tmp_path):
    main = Path(__file__).resolve().parents[1] / "main"
    harness = tmp_path / "voice.c"
    wire = (main / "pet_p4_lan_realtime.inc").read_text()
    begin = wire.index("static void rtc_wire_ptt(")
    (tmp_path / "ptt.inc").write_text(wire[begin:wire.index("static void rtc_wire_task(", begin)])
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
typedef struct { unsigned session_queue_count; char current_session_agent[64], current_session_id[128], screen_page[24]; bool approval_active; } pet_p4_runtime_state_t;
static bool microphone_enabled = true;
static bool pet_p4_audio_enabled(void) { return microphone_enabled; }
#include "pet_p4_lan_voice.inc"

/* Execute the production transport loop. One queued frame remains after
 * the final mic check, before a single authenticated CLOSE. */
#include <sys/select.h>
typedef int mbedtls_gcm_context;
typedef int pet_p4_audio_wifi_session_t;
enum { PET_LAN_RTC_KEEPALIVE=1, LAN_RTC_PTT_READY, PET_LAN_RTC_AUDIO, PET_LAN_RTC_CLOSE,
       PET_LAN_RTC_PCM=4, ESP_OK=0 };
static struct { unsigned ptt; atomic_bool ptt_overrun; } rtc_wire;
enum { TIME_LIMIT, LATE_UP, DISCONNECT, OVERRUN, CANCEL, CANCEL_DRAIN, FAILED_STOP };
static int scenario, pending, sent, closed;
static bool stopped;
#define rtc_wire_receive_start(...) PET_LAN_RTC_KEEPALIVE
#define rtc_wire_trusted(gen) (online && (gen)==generation)
#define pet_device_wifi_suspend_power_save() 1
#define pet_device_wifi_restore_power_save(ps) assert((ps)==1)
#define pet_p4_audio_wifi_ptt_start(tap,empty,session) ((void)(empty), *(session)=1,ESP_OK)
#define pet_p4_audio_wifi_live(session) ((session)==1)
#define pet_p4_audio_wifi_stop(session) (stopped=true,scenario==FAILED_STOP ? -1 : ESP_OK)
#define select(n,r,w,e,t) ((void)(t),0)
static void advance_time(void);
#define vTaskDelay(t) advance_time()
#define EXT_RAM_BSS_ATTR
#define mbedtls_platform_zeroize(f,n) memset(f,0,n)
#define LAN_RTC_CAPTURE_SLOTS 8
#define pdPASS 1
static void (*run_task)(void *);
static void *task_arg;
#define xTaskCreate(f,n,s,arg,p,h) (run_task=(f),task_arg=(arg),pdPASS)
#define vTaskDelete(x) ((void)0)
#include "pet_p4_lan_voice_buffer.inc"
#define rtc_wire_send(fd,g,w,tx,k,turn,b,sz) wire_send_test(k)
static bool wire_send_test(unsigned kind) {
  if (kind==PET_LAN_RTC_AUDIO) {
    if (!sent++) {
      now += LAN_VOICE_CAPTURE_MS - 1;
      assert(pet_p4_lan_voice_mic_allowed());
      ++now;
      if (scenario==LATE_UP) { now+=20; pet_p4_lan_voice_button(1,false); }
      if (scenario==DISCONNECT) online=false;
      if (scenario==OVERRUN) atomic_store(&rtc_wire.ptt_overrun,true);
      if (scenario==CANCEL) pet_p4_lan_voice_cancel();
    } else {
      assert(stopped);
      if (scenario==CANCEL_DRAIN) pet_p4_lan_voice_cancel();
    }
  }
  if (kind==PET_LAN_RTC_CLOSE) { assert(stopped && sent==2 && !pending); ++closed; }
  return true;
}
static bool rtc_wire_take(uint8_t *b,bool wait) {
  (void)b; assert(!wait);
  if (!pending) return false;
  --pending; return true;
}
#include "ptt.inc"

static unsigned test_mode;
static void advance_time(void) {
  assert(test_mode && preparing_ready);
  uint8_t pcm[4] = {1, 2, 3, 4};
  for (unsigned i = 0; i < 15; ++i) {
    now += 20;
    pcm[0] = i;
    assert(pet_p4_lan_voice_mic_allowed() && ptt_tap(NULL, 1, now, pcm, false));
  }
  pet_p4_lan_voice_button(1, false);
  assert(!pet_p4_lan_voice_mic_allowed());
  now += 50;  // first idle poll comes after release
  uint8_t reply[8] = {0};
  bool empty;
  if (test_mode == 2) pet_p4_lan_voice_cancel();
  if (test_mode == 3) now += LAN_VOICE_PEEK_MS;
  lan_voice_status(generation, reply);
  if (test_mode == 1) {
    assert(reply[3] == lan_voice.token && lan_voice_claim(lan_voice.token, generation, &empty));
    assert(!lan_voice_claim(lan_voice.token, generation, &empty));
  } else {
    assert(!reply[3] && !lan_voice_claim(lan_voice.token, generation, &empty));
  }
}

int main(void) {
  pet_p4_runtime_state_t state = {.screen_page="main"};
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
  strcpy(state.screen_page,"app");
  assert(!pet_p4_lan_voice_press(&state, 1, now));
  strcpy(state.screen_page,"components");
  assert(!pet_p4_lan_voice_press(&state, 1, now));
  strcpy(state.screen_page,"main"); state.approval_active = true;
  assert(!pet_p4_lan_voice_press(&state, 1, now));
  state.approval_active = false;
  assert(!lan_voice_claim(1, generation, &empty));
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
  assert(!lan_voice_held() && !lan_voice_claim(3, generation, &empty));
  assert(pet_p4_lan_voice_press(&state, 1, ++now));
  assert(lan_voice_claim(4, generation, &empty));
  atomic_store(&voice_mic_token, 4);
  assert(pet_p4_lan_voice_mic_allowed());
  pet_p4_lan_voice_cancel();
  pet_p4_lan_voice_button(1, false);
  assert(!pet_p4_lan_voice_mic_allowed() && !lan_voice_released(4));
  assert(!pet_p4_lan_voice_confirm(now+1, now+1));
  atomic_store(&voice_mic_token, 0);
  for (test_mode=1;test_mode<=3;test_mode++) {
    lan_voice_poll();
    pet_p4_lan_voice_button(1,true);
    assert(pet_p4_lan_voice_press(&state,1,++now));
    assert(run_task && !preparing_ready && !lan_voice_claim(lan_voice.token, generation, &empty));
    run_task(task_arg);
    if (test_mode==1) {
      int session;
      uint8_t pcm[4];
      assert(ptt_adopt(lan_voice.token, &session) && session == 1);
      for(unsigned i=0;i<15;i++) assert(ptt_take(pcm) && pcm[0]==i && pcm[3]==4);
      assert(!ptt_take(pcm));
      ptt_retire(lan_voice.token);
    }
    assert(!preparing_token && !atomic_load(&voice_mic_token));
    for (unsigned i=0;i<sizeof(ptt_pcm);i++) assert(!((uint8_t *)ptt_pcm)[i]);
  }
  test_mode=0;
  pet_p4_lan_voice_cancel();
  for (scenario=TIME_LIMIT; scenario<=FAILED_STOP; ++scenario) {
    sent=closed=0; pending=2; stopped=false; online=true;
    atomic_store(&rtc_wire.ptt_overrun,false);
    pet_p4_lan_voice_button(1,true);
    assert(pet_p4_lan_voice_press(&state,1,++now));
    const uint64_t deadline = now + LAN_VOICE_CAPTURE_MS;
    rtc_wire.ptt = lan_voice.token;
    uint8_t body[4];
    rtc_wire_ptt(0,NULL,NULL,body,NULL,NULL,generation);
    assert(stopped && !atomic_load(&voice_mic_token));
    if (scenario==TIME_LIMIT || scenario==LATE_UP) {
      assert(closed==1 && !lan_voice_held() && lan_voice_released(rtc_wire.ptt));
      now += 500;
      pet_p4_lan_voice_button(1,false);
      assert(lan_voice.released==deadline && !lan_voice.confirmed);
      client_seen_ms=now;
      pet_p4_lan_select_session(&state,1);
      assert(!pet_p4_lan_voice_confirm(now+1,now+1) && lan_voice_released(rtc_wire.ptt));
    } else {
      assert(!closed && sent==(scenario==CANCEL_DRAIN ? 2 : 1));
      pet_p4_lan_voice_cancel();
      pet_p4_lan_voice_button(1,false);
    }
  }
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
    home = input_src.index("static bool realtime_start_allowed(")
    emit = input_src[home:input_src.index("\n}", home)+2] + "\n" + input_src[start:input_src.index("/* Run after the input queue", start)]
    harness = tmp_path / "wifi_confirm.c"
    harness.write_text(r'''
#include "pet_p4_protocol.h"
#include "cJSON.h"
#include <assert.h>
#include <stdatomic.h>
#include <string.h>

#define PET_P4_INPUT_CONFIG_VERSION 1
typedef struct { unsigned control, rtc_home, rtc_exit; int delta; uint64_t ts_ms; } pet_p4_input_event_t;
typedef struct { char action[20], value[20]; } pet_p4_input_binding_t;
static unsigned g_event_sequence, g_input_config_epoch, confirms, sent_lines;
static uint64_t last_press_ms, last_now_ms;
static atomic_uint g_dropped_events, g_rtc_home, g_rtc_exit;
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
static bool realtime_over_lan;
static unsigned realtime_attempts, usb_starts, ignored, ptt_events;
static bool pet_p4_lan_realtime_press(const pet_p4_runtime_state_t *s, uint64_t p, uint64_t n) {
  (void)s; (void)p; (void)n; realtime_attempts++; return realtime_over_lan;
}
static void sink(const char *line, void *ctx) {
  (void)ctx; sent_lines++;
  cJSON *message = cJSON_Parse(line);
  const cJSON *payload = cJSON_GetObjectItem(message, "payload");
  const char *action = cJSON_GetStringValue(cJSON_GetObjectItem(payload, "action"));
  assert(action);
  if (!strcmp(action, "realtime_chat")) usb_starts++;
  if (!strcmp(action, "voice_ptt")) ptt_events++;
  if (!strcmp(action, "disabled") && cJSON_IsTrue(cJSON_GetObjectItem(payload, "handledLocally"))) ignored++;
  cJSON_Delete(message);
}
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
  const pet_p4_input_event_t ev = {.ts_ms = 470};
  const pet_p4_input_binding_t rtc = {.action="realtime_chat"};
  const pet_p4_input_binding_t local = {.action="miniapp_action",.value="realtime_chat"};
  const char *key = "button.sw2.long_press";
  strcpy(s.screen_page, "app");
  send_input_event(&s, sink, NULL, &ev, key, "long_press", &rtc, "", false);
  send_input_event(&s, sink, NULL, &ev, key, "long_press", &local, "realtime_chat", true);
  strcpy(s.screen_page, "main");
  send_input_event(&s, sink, NULL, &ev, key, "long_press", &local, "realtime_chat", false);
  assert(ignored==3 && !usb_starts && !realtime_attempts);
  send_input_event(&s, sink, NULL, &ev, key, "long_press", &rtc, "", false);
  assert(usb_starts==1 && realtime_attempts==1);
  realtime_over_lan=true;
  send_input_event(&s, sink, NULL, &ev, key, "long_press", &rtc, "", false);
  assert(usb_starts==1 && realtime_attempts==2);
  strcpy(s.screen_page, "app"); state_conv_active=true;
  send_input_event(&s, sink, NULL, &ev, key, "long_press", &rtc, "", false);
  assert(usb_starts==1 && realtime_attempts==3);
  state_conv_active=false;
  const pet_p4_input_binding_t mic = {.action="voice_ptt"};
  pet_p4_input_event_t capture = {.ts_ms=520, .rtc_home=4};
  atomic_store(&g_rtc_home, 4);
  send_input_event(&s, sink, NULL, &capture, "button.sw1.hold", "hold_start", &mic, "", false);
  strcpy(s.screen_page, "main");
  send_input_event(&s, sink, NULL, &capture, "button.sw1.hold", "hold_start", &local, "voice_ptt", false);
  atomic_store(&g_rtc_home, 5);
  send_input_event(&s, sink, NULL, &capture, "button.sw1.hold", "hold_start", &mic, "", false);
  assert(ignored==6 && !ptt_events);
  capture.rtc_home=5;
  send_input_event(&s, sink, NULL, &capture, "button.sw1.hold", "hold_start", &mic, "", true);
  assert(ptt_events==1);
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
typedef bool (*pet_p4_audio_wifi_capture_fn)(void *, pet_p4_audio_wifi_session_t, uint64_t, const uint8_t *, bool);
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
static bool dummy_tap(void *c, pet_p4_audio_wifi_session_t s, uint64_t n, const uint8_t *p, bool sp) { (void)c;(void)s;(void)n;(void)p;(void)sp; return false; }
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


def test_wifi_ptt_prefetch_tracks_delivered_pcm_and_queue_headroom(tmp_path):
    """Exercise the actual audio dispatch and LAN ring, including byte-for-byte drain."""
    main = Path(__file__).resolve().parents[1] / "main"
    wire = (main / "pet_p4_lan_realtime.inc").read_text()
    audio = (main / "pet_p4_audio.c").read_text()
    header = (main / "pet_p4_audio.h").read_text()
    types = header[header.index("#define PET_P4_AUDIO_WIFI_FRAME_BYTES"):header.index("typedef enum {", header.index("#define PET_P4_AUDIO_WIFI_FRAME_BYTES"))]
    ring = wire[wire.index("enum {"):wire.index("/* LAN status reads")]
    ring += wire[wire.index("static EXT_RAM_BSS_ATTR struct {"):wire.index("static size_t rtc_wire_seal(")]
    wifi = audio.index("      if (wifi_capture) {\n        /* No USB fallback.")
    dispatch = audio[wifi:audio.index("\n#endif\n      uint64_t tx_started_us", wifi)]
    source = tmp_path / "wire_prefetch.c"
    source.write_text(r'''
#include "pet_p4_lan_realtime_audio.h"
#include <assert.h>
#include <stdatomic.h>
#define EXT_RAM_BSS_ATTR
#define LAN_TAG_SIZE 16
#define LAN_KEY_SIZE 32
#define portMAX_DELAY 123
#define pdTRUE 1
#define mbedtls_platform_zeroize(f,n) memset(f,0,n)
typedef int SemaphoreHandle_t;
static bool busy;
static int xSemaphoreTake(int lock, int ticks){(void)ticks;return !(busy && lock==1);}
static void xSemaphoreGive(int lock){(void)lock;}
static uint64_t clock_ms(void){return 700;}
static uint64_t esp_timer_get_time(void){return clock_ms()*1000;}
''' + types + ring + r'''
static atomic_bool g_ptt_pcm_ready, g_wifi_audio_fault;
static atomic_uint g_wifi_audio_owner=5;
static int g_wifi_audio_tap_lock=2;
static pet_p4_audio_wifi_capture_fn g_wifi_audio_tap=rtc_wire_tap;
static void *g_wifi_audio_ctx;
static bool allowed=true;
static bool pet_p4_lan_voice_mic_allowed(void){return allowed;}
static bool capture_worker_current(int work){return work==5;}
static void push(unsigned i,bool wifi_ptt) {
  bool wifi_capture=true, processed=!wifi_ptt, speech=i%2;
  int capture_work=5;
  unsigned wifi_owner=5;
  uint8_t pcm[PET_LAN_RTC_PCM];
  memset(pcm,i,sizeof(pcm));
  do {
''' + dispatch + r'''
  } while (false);
}
int main(void) {
  _Static_assert(PET_LAN_RTC_PCM==640 && PET_P4_AUDIO_WIFI_FRAME_BYTES==640, "20ms PCM");
  rtc_wire.capture_lock=1;
  rtc_wire.ptt=11;
  uint8_t pcm[PET_LAN_RTC_PCM];
  allowed=false;push(22,true);
  assert(!atomic_load(&g_ptt_pcm_ready) && !rtc_wire.count);
  allowed=true;
  for(unsigned i=1;i<=LAN_RTC_CAPTURE_SLOTS;i++){
    push(i,true);
    assert(atomic_load(&g_ptt_pcm_ready)==(i<=LAN_RTC_CAPTURE_SLOTS/2));
    assert(rtc_wire.count==i && !atomic_load(&rtc_wire.ptt_overrun));
  }
  for(unsigned i=1;i<=LAN_RTC_CAPTURE_SLOTS;i++){
    unsigned flags=rtc_wire_take(pcm,false);
    assert(flags==(PET_LAN_RTC_VAD_VALID | ((i%2)?PET_LAN_RTC_SPEECH:0)));
    for(unsigned j=0;j<sizeof(pcm);j++)assert(pcm[j]==i);
  }
  push(9,true);
  assert(atomic_load(&g_ptt_pcm_ready) && rtc_wire.count==1);
  atomic_store(&g_wifi_audio_fault,true);
  push(10,true);assert(!atomic_load(&g_ptt_pcm_ready) && rtc_wire.count==1);
  atomic_store(&g_wifi_audio_fault,false);
  push(11,true);assert(atomic_load(&g_ptt_pcm_ready));
  busy=true;
  push(12,true);assert(!atomic_load(&g_ptt_pcm_ready) && atomic_load(&rtc_wire.ptt_overrun));
  busy=false;
  push(13,true);assert(!atomic_load(&g_ptt_pcm_ready));
  rtc_wire.ptt=0;
  atomic_store(&rtc_wire.ptt_overrun,false);
  push(14,false);assert(!atomic_load(&g_ptt_pcm_ready) && rtc_wire.count==4);
}
''')
    binary = tmp_path / "wire_prefetch"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-DPET_P4_CONVERSATION_VIDEO=1",
                    "-I", str(main), str(source), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)


def test_wifi_ptt_codec_failure_survives_release_and_blocks_partial_close(tmp_path):
    """Run the real read guard, owner teardown and final buffered drain with a fake codec."""
    main = Path(__file__).resolve().parents[1] / "main"
    audio = (main / "pet_p4_audio.c").read_text()
    wire = (main / "pet_p4_lan_realtime.inc").read_text()
    start = audio.index("      int read_result = esp_codec_dev_read(g_microphone, pcm, sizeof(pcm));")
    read = audio[start:audio.index("      if (!capture_worker_current(capture_work))", start)]
    start = audio.index("esp_err_t pet_p4_audio_wifi_stop(")
    stop = audio[start:audio.index("\n}", start) + 2]
    start = wire.index("  atomic_store(&voice_mic_token, 0);", wire.index("static void rtc_wire_ptt("))
    drain = wire[start:wire.index("  if (buffered) ptt_retire(token);", start)]
    c = tmp_path / "codec_failure.c"
    c.write_text(r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stddef.h>
enum { ESP_OK=0, ESP_FAIL=-1, ESP_ERR_INVALID_STATE=-2 };
#define esp_codec_dev_read(m,p,n) result
#if PET_P4_SYSTEM_WIFI
static atomic_bool g_wifi_audio_fault, g_capture_active, ptt_failed;
static atomic_uint g_wifi_audio_owner, voice_mic_token;
static bool g_wifi_audio_ptt;
static unsigned wifi_owner;
#endif
static int capture(int result) {
#if PET_P4_SYSTEM_WIFI
  bool wifi_ptt = g_wifi_audio_ptt;
#endif
''' + read + r'''
  return read_result;
}
#if PET_P4_SYSTEM_WIFI
typedef unsigned pet_p4_audio_wifi_session_t;
typedef int esp_err_t;
enum { PET_LAN_RTC_AUDIO=1, PET_LAN_RTC_CLOSE=2, g_stream_lock=1 };
static void *g_wifi_audio_tap, *g_wifi_audio_ctx;
static unsigned cancelled, conversations, closed, sent, pending;
static bool fail_in_flight;
static struct { atomic_bool ptt_overrun; } rtc_wire;
#define xSemaphoreTakeRecursive(...) ((void)0)
#define xSemaphoreTake(...) ((void)0)
#define xSemaphoreGiveRecursive(...) ((void)0)
#define xSemaphoreGive(...) ((void)0)
#define audio_conversation_set(...) (++conversations,ESP_OK)
#define capture_request_cancel() (++cancelled)
static void vTaskDelay(unsigned ticks) {
  assert(ticks==1 && fail_in_flight && cancelled && !g_wifi_audio_tap);
  assert(capture(ESP_FAIL)==ESP_FAIL);
  atomic_store(&g_capture_active,false);
}
''' + stop + r'''
#define rtc_wire_trusted(g) true
#define lan_voice_released(t) true
#define rtc_wire_take(b,w) false
#define ptt_take(b) (pending && pending--)
#define rtc_wire_send(f,g,w,tx,k,t,b,n) ((k)==PET_LAN_RTC_AUDIO ? ++sent : ++closed)
static void finish(unsigned session) {
  bool buffered=true, ok=true;
''' + drain + r'''
}
static void begin(bool ptt) {
  assert(!atomic_load(&g_wifi_audio_owner));
  g_wifi_audio_ptt=ptt;
  g_wifi_audio_tap=g_wifi_audio_ctx=&wifi_owner;
  atomic_store(&g_wifi_audio_fault,false);
  atomic_store(&g_wifi_audio_owner,++wifi_owner);
  pending=15;
  sent=closed=cancelled=0;
}
int main(void) {
  begin(true);
  assert(capture(ESP_FAIL)==ESP_FAIL);  /* codec failed before the desktop claimed the hold */
  finish(wifi_owner);
  assert(!sent && !closed && cancelled==1 && !atomic_load(&g_wifi_audio_owner));
  begin(true);
  fail_in_flight=true;
  atomic_store(&g_capture_active,true);  /* stop waits for the last physical read */
  finish(wifi_owner);
  assert(!sent && !closed && cancelled==1 && !atomic_load(&g_wifi_audio_owner));
  begin(true);
  unsigned current=wifi_owner;
  --wifi_owner;  /* retired worker cannot poison another owner */
  assert(capture(ESP_FAIL)==ESP_FAIL && !atomic_load(&g_wifi_audio_fault));
  wifi_owner=current;
  assert(capture(ESP_OK)==ESP_OK);
  finish(wifi_owner);
  assert(sent==15 && closed==1 && cancelled==1 && !atomic_load(&g_wifi_audio_owner));
  begin(false);  /* the RTC stream keeps its existing teardown semantics */
  assert(capture(ESP_FAIL)==ESP_FAIL && !atomic_load(&g_wifi_audio_fault));
  atomic_store(&g_wifi_audio_fault,true);
  assert(pet_p4_audio_wifi_stop(wifi_owner)==ESP_OK && conversations==1);
  assert(!atomic_load(&g_wifi_audio_owner));
}
#else
int main(void) {
  assert(capture(ESP_OK)==ESP_OK && capture(ESP_FAIL)==ESP_FAIL);
}
#endif
''')
    for wifi in (0, 1):
        binary = tmp_path / f"codec_failure_{wifi}"
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                        f"-DPET_P4_SYSTEM_WIFI={wifi}", str(c), "-o", str(binary)], check=True)
        subprocess.run([str(binary)], check=True)
