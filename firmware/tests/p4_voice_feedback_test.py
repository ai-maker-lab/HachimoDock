"""Run the production feedback state machine on the host."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_voice_capture_and_confirmation_lifecycle(tmp_path):
    executable = tmp_path / "voice-feedback"
    subprocess.run([
        "cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
        "-I", str(ROOT / "main"),
        str(ROOT / "main/pet_p4_voice_feedback.c"),
        str(ROOT / "tests/p4_voice_feedback_test.c"), "-o", str(executable),
    ], check=True)
    subprocess.run([str(executable)], check=True)


def test_physical_confirmation_writes_the_existing_input_event_once(tmp_path):
    source = (ROOT / "main/pet_p4_input.c").read_text()
    start = source.index("static bool usb_voice_confirm_allowed(")
    home = source.index("static bool realtime_start_allowed(")
    emit = source[home:source.index("\n}", home)+2] + "\n" + source[start:source.index("/* R5 DSH approval", start)]
    harness = tmp_path / "voice-input.c"
    harness.write_text(r'''
#include "pet_p4_protocol.h"
#include "cJSON.h"
#include <assert.h>
#include <stdatomic.h>
#include <string.h>

#define PET_P4_INPUT_CONFIG_VERSION 1
typedef struct { unsigned control, rtc_home, rtc_exit; int delta; uint64_t ts_ms; } pet_p4_input_event_t;
typedef struct { char action[20], value[20]; } pet_p4_input_binding_t;
#define PET_P4_INPUT_CONTROL_SW1 0
static unsigned g_event_sequence, g_input_config_epoch, allowed, refused;
static bool online = true;
static uint64_t submitted_at;
static atomic_uint g_dropped_events, g_rtc_home, g_rtc_exit;
static bool queue_full;
static bool pet_p4_input_try_decision(pet_p4_send_line_fn send,void *ctx,const char *line){
  if(queue_full)return false;
  send(line,ctx);return true;
}
const char *pet_p4_boot_identity(void) { return "0123456789abcdef"; }
static uint64_t now;
static uint64_t esp_timer_get_time(void) { return now * 1000; }
static const char *control_name(unsigned control) { return control ? "encoder" : "sw1"; }
static bool pet_p4_ota_transfer_active(void) { return false; }
static bool pet_p4_audio_conversation_active(void) { return false; }
static bool pet_p4_conversation_active(const pet_p4_runtime_state_t *s) { (void)s; return false; }
bool pet_p4_state_usb_client_connected(const pet_p4_runtime_state_t *s, unsigned long long t) {
  return online && s && t;
}

static void inspect(const char *line, void *ctx) {
  (void)ctx;
  cJSON *root = cJSON_Parse(line);
  assert(root && !strcmp(cJSON_GetObjectItem(root, "topic")->valuestring, "input/event"));
  const cJSON *payload = cJSON_GetObjectItem(root, "payload");
  const cJSON *visible = cJSON_GetObjectItem(payload, "voiceDraftVisible");
  const cJSON *capture = cJSON_GetObjectItem(payload, "voiceUtteranceId");
  const cJSON *token = cJSON_GetObjectItem(payload, "voiceFeedbackToken");
  assert(cJSON_IsBool(visible));
  if (cJSON_IsTrue(visible)) {
    assert(capture && !strcmp(capture->valuestring, "p4-audio-123-4"));
    assert(cJSON_IsNumber(token) && token->valueint == 1);
    submitted_at = (uint64_t)cJSON_GetObjectItem(payload, "tsMs")->valuedouble;
    ++allowed;
  } else {
    assert(!capture && !token);
    ++refused;
  }
  cJSON_Delete(root);
}
''' + emit + r'''
static void press(pet_p4_runtime_state_t *state, unsigned control, uint64_t timestamp) {
  pet_p4_input_event_t event = {.control=control, .ts_ms=timestamp};
  send_input_event(state, inspect, NULL, &event, control ? "knob.short_press" : "button.sw1.short_press",
                   "short_press", NULL, "page_enter", false);
}

int main(void) {
  pet_p4_runtime_state_t state = {.screen_page="main", .board_device_id="test"};
  uint32_t token = pet_voice_feedback_begin(&state.voice_feedback, 10);
  pet_voice_meter_t meter = {.token=token, .capture_id="p4-audio-123-4", .ended=true};
  assert(pet_voice_feedback_sync(&state.voice_feedback, &meter, 15));
  assert(pet_voice_feedback_update(&state.voice_feedback, token, meter.capture_id,
    1, "draft_ready", "ready", true, 20));
  now = 40;
  press(&state, 0, 38);  /* No successful render yet. */
  state.voice_feedback.presented_ms = 30;
  press(&state, 0, 29);  /* Old deferred input. */
  pet_p4_runtime_state_t expired = state;
  queue_full=true;press(&state,1,35);
  assert(!allowed&&refused==2&&!memcmp(&state.voice_feedback,&expired.voice_feedback,sizeof state.voice_feedback));
  queue_full=false;
  press(&state, 1, 35);  /* The encoder can confirm this draft once. */
  press(&state, 0, 36);
  assert(allowed == 1 && refused == 3 && state.voice_feedback.phase == PET_VOICE_SUBMITTING);
  now = 12030;
  press(&expired, 0, 12029);
  assert(allowed == 1 && refused == 4);

  /* Physical click arrives while the recorder is still draining PCM. */
  state = (pet_p4_runtime_state_t){.screen_page="main", .board_device_id="test"};
  pet_voice_feedback_t *voice = &state.voice_feedback;
  token = pet_voice_feedback_begin(voice, 100);
  pet_voice_feedback_release(voice, 400, g_input_config_epoch);
  now = 500;
  press(&state, 1, 450); /* encoder still requires a visible draft */
  press(&state, 0, 399); /* queued before release */
  assert(!voice->pending_press_ms && refused == 6);
  press(&state, 0, 470);
  press(&state, 0, 480);
  assert(voice->pending_press_ms == 470 && !voice->ended && !voice->capture_id[0]);
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 1 && refused == 6);
  assert(pet_voice_feedback_sync(voice, &meter, 550));
  assert(pet_voice_feedback_update(voice, token, meter.capture_id, 2, "finalizing", "tail", false, 600));
  now = 1600;
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 1 && refused == 6);
  assert(pet_voice_feedback_update(voice, token, meter.capture_id, 3, "draft_ready", "whole", true, 1700));
  now = 1800;
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 1 && refused == 6);
  voice->presented_ms = 1800;
  pet_p4_runtime_state_t saved = state;
  queue_full = true;
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 1 && voice->pending_press_ms == 470 && !voice->confirmed);
  queue_full = false;
  now = 1900;
  finish_pending_voice_press(&state, inspect, NULL, now);
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 2 && refused == 6 && submitted_at == 470 && voice->confirmed);
  assert(!voice->pending_press_ms && voice->phase == PET_VOICE_SUBMITTING);
  for (unsigned i = 0; i < 6; ++i) {
    state = saved;
    if (i == 0) state.approval_active = true;
    if (i == 1) strcpy(state.screen_page, "app");
    if (i == 2) state.asset_transfer_active = true;
    if (i == 3) online = false;
    if (i == 4) ++g_input_config_epoch;
    if (i == 5) pet_voice_feedback_begin(voice, now);
    finish_pending_voice_press(&state, inspect, NULL, now);
    assert(!voice->pending_press_ms && !voice->confirmed);
    online = true;
    g_input_config_epoch = 0;
  }
  assert(allowed == 2 && refused == 6);
  /* A click awaiting double-click disambiguation can straddle presentation. */
  state = saved;
  voice->pending_press_ms = 0;
  press(&state, 0, 1750);
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 3 && submitted_at == 1750 && !voice->pending_press_ms);
  /* Queue pressure also cannot lose a tap made after the draft is visible. */
  state = saved;
  voice->pending_press_ms = 0;
  queue_full = true;
  press(&state, 0, 1850);
  assert(voice->pending_press_ms == 1850 && !voice->confirmed);
  queue_full = false;
  finish_pending_voice_press(&state, inspect, NULL, now);
  assert(allowed == 4 && submitted_at == 1850 && voice->confirmed);
}
''')
    executable = tmp_path / "voice-input"
    cjson = ROOT / "tests/vendor/cjson"
    subprocess.run([
        "cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-deprecated-declarations",
        "-I", str(ROOT / "main"), "-I", str(cjson),
        str(ROOT / "main/pet_p4_voice_feedback.c"), str(cjson / "cJSON.c"),
        str(harness), "-o", str(executable),
    ], check=True)
    subprocess.run([str(executable)], check=True)


def test_approval_modal_survives_backpressure_and_retries_once(tmp_path):
    from p4_render_trace_test import function
    source = (ROOT / "main/pet_p4_input.c").read_text()
    protocol = (ROOT / "main/pet_p4_protocol.c").read_text()
    harness = tmp_path / "approval.c"
    harness.write_text(r'''
#include "pet_p4_protocol.h"
#include "cJSON.h"
#include <assert.h>
#include <string.h>
#include <stdio.h>
enum {PET_P4_INPUT_GESTURE_SHORT_PRESS,PET_P4_INPUT_GESTURE_HOLD_END};
typedef struct {unsigned gesture,ts_ms;} pet_p4_input_event_t;
static bool full;
static unsigned sent,cues;
static void copy_text(char *out,size_t cap,const char *in){snprintf(out,cap,"%s",in);}
static bool approval_decision_for_event(const pet_p4_input_event_t *e,bool *ok){(void)e;*ok=true;return true;}
static void pet_p4_audio_play_event_cue(const char *name){assert(!strcmp(name,"permission_approved"));cues++;}
static void sink(const char *line,void *ctx){
  pet_p4_runtime_state_t *state=ctx;
  assert(state->approval_active&&!state->approval_last_decided_id[0]&&!cues);
  assert(strstr(line,"\"requestId\":\"test-42\"")&&strstr(line,"\"decision\":\"allow\""));sent++;
}
static bool pet_p4_input_try_decision(pet_p4_send_line_fn send,void *ctx,const char *line){
  if(full)return false;
  send(line,ctx);return true;
}
''' + '\n'.join(function(protocol, name) for name in (
        'pet_p4_state_clear_approval', 'pet_p4_state_approval_pending', 'pet_p4_state_decide_approval')) +
        function(source, 'send_approval_decision') + function(source, 'handle_approval_input') + r'''
int main(void){
  pet_p4_runtime_state_t state={.approval_active=true,.approval_request_id="test-42",.approval_expires_ms=500};
  pet_p4_input_event_t event={.ts_ms=400};
  full=true;assert(handle_approval_input(&state,sink,&state,&event));
  assert(state.approval_active&&!strcmp(state.approval_request_id,"test-42"));
  assert(!sent&&!cues&&!state.approval_last_decided_id[0]);
  full=false;assert(handle_approval_input(&state,sink,&state,&event));
  assert(!state.approval_active&&!strcmp(state.approval_last_decided_id,"test-42"));
  assert(!handle_approval_input(&state,sink,&state,&event)&&sent==1&&cues==1);
}
''')
    executable = tmp_path / 'approval'
    vendor = ROOT / 'tests/vendor/cjson'
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-Wno-deprecated-declarations',
                    '-I', ROOT / 'main', '-I', vendor, vendor / 'cJSON.c', harness, '-o', executable], check=True)
    subprocess.run([executable], check=True)


def test_draft_outcome_wire_scope_and_legacy_fallback(tmp_path):
    from p4_render_trace_test import function
    protocol = (ROOT / "main/pet_p4_protocol.c").read_text()
    start = protocol.index('  if (!strcmp(topic, "ui/voice-feedback")) {')
    handler = protocol[start:protocol.index('\n  }', start) + 4]
    harness = tmp_path / "voice-wire.c"
    harness.write_text(r'''
#include <assert.h>
#include <math.h>
#include <string.h>
#include "pet_p4_protocol.h"
#include "cJSON.h"
static struct { bool ready; char id[17]; } g_boot_identity = {true, "boot"};
static uint64_t esp_timer_get_time(void) { return 350000; }
static void pet_p4_audio_feedback_sync(pet_p4_runtime_state_t *state, uint64_t now) {
  assert(state && now == 350);
}
''' + function(protocol, 'json_string') + function(protocol, 'json_bounded_u64') + r'''
static bool handle(pet_p4_runtime_state_t *state, const char *wire) {
  cJSON *root = cJSON_Parse(wire);
  assert(root);
  const cJSON *payload = root;
  const char *topic = "ui/voice-feedback";
''' + handler + r'''
  return false;
}
static pet_voice_phase_t apply(const char *wire) {
  pet_p4_runtime_state_t state = {.board_device_id="board"};
  pet_voice_meter_t meter = {.capture_id="utterance", .ended=true};
  meter.token = pet_voice_feedback_begin(&state.voice_feedback, 1);
  assert(pet_voice_feedback_sync(&state.voice_feedback, &meter, 10));
  assert(handle(&state, wire));
  return state.voice_feedback.phase;
}
#define PREFIX "{\"token\":1,\"captureId\":\"utterance\",\"revision\":1,"
#define SCOPE PREFIX "\"bootId\":\"boot\",\"boardDeviceId\":\"board\","
#define NEW "\"phase\":\"submit_unknown\",\"draftOutcome\":\"inserted\",\"draftInserted\":true}"
#define LEGACY "\"phase\":\"cancelled\",\"draftInserted\":true,\"text\":\"已写入草稿，未发送\"}"
int main(void) {
  assert(apply(SCOPE NEW) == PET_VOICE_DRAFT_INSERTED);
  assert(apply(SCOPE LEGACY) == PET_VOICE_DRAFT_INSERTED);
  assert(apply(SCOPE "\"draftOutcome\":null," LEGACY) == PET_VOICE_CANCELLED);
  assert(apply(SCOPE "\"phase\":\"submit_unknown\",\"draftOutcome\":1}") == PET_VOICE_UNKNOWN);
  assert(apply(SCOPE "\"phase\":\"submit_unknown\",\"draftOutcome\":\"inserted\"}") == PET_VOICE_DRAFT_UNCONFIRMED);
  assert(apply(PREFIX "\"bootId\":\"other\",\"boardDeviceId\":\"board\"," NEW) == PET_VOICE_FINALIZING);
  assert(apply(PREFIX "\"bootId\":\"boot\",\"boardDeviceId\":\"other\"," NEW) == PET_VOICE_FINALIZING);
}
''')
    executable = tmp_path / "voice-wire"
    vendor = ROOT / "tests/vendor/cjson"
    subprocess.run([
        "cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-deprecated-declarations",
        "-fsanitize=address,undefined", "-I", ROOT / "main", "-I", vendor,
        ROOT / "main/pet_p4_voice_feedback.c", vendor / "cJSON.c", harness, "-o", executable,
    ], check=True)
    subprocess.run([executable], check=True)
