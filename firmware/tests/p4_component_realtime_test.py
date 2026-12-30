"""Execute production input dispatch with platform stubs; no physical-key claims."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def test_realtime_shortcuts_are_home_only_and_active_conversation_can_exit(tmp_path):
    source = (ROOT / "main/pet_p4_input.c").read_text()
    def function(name):
        start = source.index(name)
        return source[start:source.index("\n}\n", start) + 3]
    controls = source[source.index("typedef enum {\n  PET_P4_INPUT_CONTROL_SW1"):
                      source.index("typedef struct {\n  gpio_num_t")]
    code = r'''
#include <assert.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "pet_p4_slice_core.h"
#include "pet_p4_voice_feedback.h"
#define PET_P4_MINIAPP_ACTION_MAX 64
#define ESP_OK 0
typedef struct {char event[64],action[64],value[64];} pet_p4_input_binding_t;
typedef struct {char screen_page[24],conversation_id[64];unsigned session_voice_lan_button;bool approval_active,ble_only_desktop,session_voice_active;pet_voice_feedback_t voice_feedback;int session_queue_count;uint64_t last_update_ms;pet_p4_slice_t touch_test;uint64_t touch_test_until_ms;} pet_p4_runtime_state_t;
''' + controls + r'''
#define PET_P4_HAS_BLE 1
#define pdTRUE 1
static atomic_uint g_rtc_home, g_rtc_exit, g_dropped_events;
static atomic_uint g_held[PET_P4_INPUT_CONTROL_ENCODER_PRESS + 1];
static atomic_uint g_lost_hold[PET_P4_INPUT_CONTROL_ENCODER_PRESS + 1];
static bool full;
static unsigned capture_hold, g_voice_hold_id;
static const int g_event_queue=1;
static pet_p4_input_event_t queued;
static int xQueueSend(int q,const pet_p4_input_event_t *e,int wait){
  assert(q && !wait);if(full)return 0;queued=*e;return pdTRUE;
}
static int notices;
static void pet_p4_renderer_voice_usb_notice(uint64_t now){(void)now;notices++;}
static unsigned g_input_config_epoch, g_voice_button, g_voice_home, g_button_feedback_token;
static bool wired;
static pet_p4_input_binding_t tap = {.action="page_enter"};
typedef void (*pet_p4_send_line_fn)(const char*,void*);
static pet_p4_input_binding_t configured;
static bool conversation, package_claims;
static int package_calls, moved, emitted;
static char emitted_action[64];
static void copy_text(char *out,size_t n,const char *in){snprintf(out,n,"%s",in);}
static const pet_p4_input_binding_t *active_binding(const char *event){
  if (wired && !strcmp(event, "button.sw1.short_press")) return &tap;
  return !strcmp(event,configured.event)?&configured:NULL;
}
static bool pet_p4_conversation_active(const pet_p4_runtime_state_t *s){(void)s;return conversation;}
static void pet_p4_conversation_move(pet_p4_runtime_state_t *s,int d,uint64_t t){(void)s;(void)t;moved+=d;}
static bool apply_local_action(pet_p4_runtime_state_t *s,const pet_p4_input_binding_t *b,uint64_t t,char *a,size_t n){(void)s;(void)b;(void)t;(void)a;(void)n;return false;}
static void send_input_event(pet_p4_runtime_state_t *s,pet_p4_send_line_fn f,void *c,const pet_p4_input_event_t *e,const char *n,const char *g,const pet_p4_input_binding_t *b,const char *a,bool h){(void)s;(void)f;(void)c;(void)e;(void)n;(void)g;(void)a;(void)h;emitted++;copy_text(emitted_action,sizeof(emitted_action),b?b->action:"");}
static bool pet_p4_miniapp_hid_button(const char *n, uint64_t t){(void)n;(void)t;return false;}
static bool pet_p4_miniapp_resolve_input(const char *n,char *out,size_t size){
  (void)n;package_calls++;copy_text(out,size,"jump");return package_claims;
}
static bool pet_p4_native_voice_key_tap(const char *value){(void)value;assert(!"unexpected native voice shortcut");return false;}
static uint64_t esp_timer_get_time(void){return 1000000;}
static bool pet_p4_state_usb_client_connected(const pet_p4_runtime_state_t *s,uint64_t t){(void)s;(void)t;return wired;}
static unsigned starts,stops,cancels;
static int pet_p4_audio_capture_start_button(const pet_p4_runtime_state_t *b,uint32_t token,uint32_t hold_id){
  assert(hold_id);capture_hold=hold_id;
  assert(!strcmp(b->screen_page,"main") && ((token != 0) == wired));starts++;return 0;
}
static int pet_p4_audio_capture_stop(void){stops++;return 0;}
static void pet_p4_audio_capture_drop_hold(uint32_t id){
  if (id && id==capture_hold) {capture_hold=0;cancels++;}
}
#if PET_P4_SYSTEM_WIFI
static unsigned offers,withdrawals;
static bool pet_p4_lan_voice_press(const pet_p4_runtime_state_t *s,unsigned button,uint64_t now){
  assert(!strcmp(s->screen_page,"main") && button==0 && now);offers++;return true;
}
static void pet_p4_lan_voice_cancel(void){withdrawals++;}
#define PET_SETTINGS_ACTION "settings"
#define pet_settings_active(s) false
#define pet_settings_open(...) false
#define pet_settings_input(...) ((void)0)
#endif
static void pet_p4_media_stop_background(pet_p4_send_line_fn f,void *ctx){(void)f;(void)ctx;assert(false);}
''' + "".join(function(name) for name in [
        "static void publish_realtime_home(", "static bool realtime_start_allowed(",
        "static bool reconcile_voice_hold(", "static void queue_event(", "static bool component_system_action(",
        "static const pet_p4_input_binding_t *active_global_priority_binding(",
        "static bool dispatch_component_binding_event(", "static void send_ignored_component_event(",
        "static void dispatch_binding_event(",
    ]) + r'''
static void check_event(pet_p4_runtime_state_t *state, const pet_p4_input_event_t *event,
                        const char *action) {
  emitted=0;
  dispatch_binding_event(state,NULL,NULL,event,configured.event,"long_press");
  assert(emitted==1 && !strcmp(emitted_action,action));
}
int main(void){
  pet_p4_runtime_state_t state={.screen_page="app"};pet_p4_input_event_t event={0};
  const char *keys[]={"button.sw2.long_press","button.sw1.long_press","button.sw1.short_press",
                      "button.sw2.hold","joystick.up","knob.rotate_cw"};
  const char *pages[]={"components","touch_test","settings","other"};
  strcpy(configured.action,"realtime_chat");
  for(unsigned i=0;i<sizeof(keys)/sizeof(keys[0]);i++) {
    strcpy(configured.event,keys[i]);
    strcpy(state.screen_page,"app");
    publish_realtime_home(&state,false);
    package_calls=0;package_claims=true;
    check_event(&state,&event,"miniapp_action");
    package_claims=false;check_event(&state,&event,"disabled");assert(package_calls==2);
    state.ble_only_desktop=true;package_claims=true;
    check_event(&state,&event,"miniapp_action");assert(package_calls==3);
    for(unsigned j=0;j<sizeof(pages)/sizeof(pages[0]);j++){
      strcpy(state.screen_page,pages[j]);
      if(!strcmp(pages[j],"touch_test")&&!strcmp(keys[i],"button.sw1.short_press")){
        emitted=0;
        dispatch_binding_event(&state,NULL,NULL,&event,keys[i],"short_press");
        assert(!emitted && state.touch_test.running);
      } else check_event(&state,&event,"disabled");
      assert(!strcmp(state.screen_page,pages[j]));
    }
    assert(notices==(int)i);
    conversation=true;
    check_event(&state,&event,"realtime_chat");assert(!moved);
    conversation=false;
    strcpy(state.screen_page,"main");publish_realtime_home(&state,false);
    queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_DOWN,0);
    queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_LONG_PRESS,0);
    check_event(&state,&queued,"disabled");assert(notices==(int)i+1);
    state.ble_only_desktop=false;
    check_event(&state,&queued,"realtime_chat");
    queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_UP,0);
  }
  conversation=true;
  strcpy(state.conversation_id, "rtc-first");
  publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_DOWN,0);
  unsigned first_exit = queued.rtc_exit;
  assert(first_exit);
  strcpy(state.conversation_id, "rtc-second");
  publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_LONG_PRESS,0);
  assert(queued.rtc_exit == first_exit && queued.rtc_exit != atomic_load(&g_rtc_exit));
  queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_UP,0);
  conversation=false;
  // A down sampled in a component must not start a call on return to home.
  strcpy(configured.event,"button.sw2.long_press");
  strcpy(state.screen_page,"app");publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_DOWN,0);
  strcpy(state.screen_page,"main");publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_LONG_PRESS,0);
  check_event(&state,&queued,"disabled");
  queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_UP,0);
  // A queued start expires even on a same-page return or a binding change.
  for(int change=0;change<4;change++) {
    queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_DOWN,0);
    queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_LONG_PRESS,0);
    pet_p4_input_event_t stale=queued;
    queue_event(PET_P4_INPUT_CONTROL_SW2,PET_P4_INPUT_GESTURE_UP,0);
    if(change==0)strcpy(state.screen_page,"components");
    if(change==1)g_input_config_epoch++;
    if(change==2)state.approval_active=true;
    publish_realtime_home(&state,change==3);
    strcpy(state.screen_page,"main");state.approval_active=false;publish_realtime_home(&state,false);
    check_event(&state,&stale,"disabled");
  }
  strcpy(configured.action,"page_back");package_calls=0;
  strcpy(state.screen_page,"app");check_event(&state,&event,"page_back");assert(!package_calls);
  conversation=true;check_event(&state,&event,"realtime_chat");conversation=false;
  strcpy(state.screen_page,"touch_test");
  copy_text(configured.event,sizeof(configured.event),"button.sw1.short_press");
  copy_text(configured.action,sizeof(configured.action),"page_back");
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"short_press");
  assert(!strcmp(state.screen_page,"main")&&!strcmp(emitted_action,"page_back"));
  copy_text(state.screen_page,sizeof(state.screen_page),"touch_test");
  copy_text(configured.action,sizeof(configured.action),"disabled");
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"short_press");
  assert(state.touch_test.running && state.touch_test_until_ms==120000);

  /* Only the matching SW1 voice hold followed by a configured send tap arms it. */
  wired=true;package_claims=false;
  state=(pet_p4_runtime_state_t){.screen_page="main"};
  copy_text(configured.event,sizeof(configured.event),"button.sw1.hold");
  copy_text(configured.action,sizeof(configured.action),"voice_ptt");
  publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  event=queued;
  event.ts_ms=1000;
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
  assert(state.session_voice_active && !state.voice_feedback.released_ms);
  event.ts_ms=1850;
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_end");
  assert(!state.session_voice_active && state.voice_feedback.released_ms == 1850);
  assert(state.voice_feedback.phase == PET_VOICE_FINALIZING);
  copy_text(tap.action,sizeof(tap.action),"disabled");
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
  event.ts_ms=2250;
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_end");
  assert(!state.session_voice_active && !state.voice_feedback.released_ms);
  assert(starts==2 && stops==2 && !cancels);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_UP,0);

  // An app owns the switch even with BLE-only desktop and an old home token.
  int last_notices=notices;
  for(unsigned ble=0;ble<2;ble++){
    state.ble_only_desktop=ble;
    strcpy(state.screen_page,"app");publish_realtime_home(&state,false);
    package_claims=true;
    dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
    assert(!strcmp(emitted_action,"miniapp_action") && notices==last_notices);
    package_claims=false;
    dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
    assert(!strcmp(emitted_action,"disabled") && notices==last_notices);
    for(unsigned p=0;p<sizeof(pages)/sizeof(pages[0]);++p) {
      strcpy(state.screen_page,pages[p]);publish_realtime_home(&state,false);
      dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
      assert(!strcmp(emitted_action,"disabled") && notices==last_notices);
    }
    assert(starts==2 && stops==2 && !state.session_voice_active);
  }
  state.ble_only_desktop=false;
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  strcpy(state.screen_page,"main");publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_start");
  assert(!strcmp(emitted_action,"disabled") && starts==2);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_UP,0);

  // Leaving during capture must clean it up before a package, HID or modal
  // claims the release. A different switch cannot release this recording.
  strcpy(tap.action,"page_enter");
  for(unsigned cause=0;cause<6;cause++) {
    strcpy(state.screen_page,"main");state.approval_active=false;
    publish_realtime_home(&state,false);
    queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
    assert(!reconcile_voice_hold(&state,&queued));
    queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
    dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_start");
    assert(state.session_voice_active && starts==3+cause);
    pet_p4_input_event_t other=queued;
    other.control=PET_P4_INPUT_CONTROL_SW2;other.gesture=PET_P4_INPUT_GESTURE_HOLD_END;
    assert(!reconcile_voice_hold(&state,&other));
    dispatch_binding_event(&state,NULL,NULL,&other,configured.event,"hold_end");
    assert(state.session_voice_active && stops==2 && !strcmp(emitted_action,"disabled"));
    if(cause==0)strcpy(state.screen_page,"app");
    if(cause==1)state.approval_active=true;
    if(cause==2)g_input_config_epoch++;
    if(cause==3)strcpy(state.screen_page,"components");
    if(cause==4)pet_voice_feedback_clear(&state.voice_feedback);
    publish_realtime_home(&state,cause==5);
    if(cause!=0)assert(!reconcile_voice_hold(&state,NULL));
    queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_END,0);
    assert(reconcile_voice_hold(&state,&queued));
    queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_UP,0);
    assert(reconcile_voice_hold(&state,&queued));
    assert(!state.session_voice_active && !state.voice_feedback.released_ms);
    assert(!state.voice_feedback.token && !state.voice_feedback.pending_press_ms);
    assert(cancels==1+cause && stops==2);
  }
#if PET_P4_SYSTEM_WIFI
  wired=false;
  strcpy(state.screen_page,"app");publish_realtime_home(&state,false);
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
  assert(!offers && !withdrawals);
  strcpy(state.screen_page,"main");publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_start");
  assert(offers==1 && state.session_voice_lan_button==1 && state.session_voice_active);
  strcpy(state.screen_page,"app");publish_realtime_home(&state,false);
  assert(!reconcile_voice_hold(&state,NULL));
  assert(withdrawals==1 && !state.session_voice_lan_button && !state.session_voice_active);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_END,0);
  assert(reconcile_voice_hold(&state,&queued) && stops==2 && cancels==6);
#endif
  wired=true;state=(pet_p4_runtime_state_t){.screen_page="main"};
  publish_realtime_home(&state,false);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  reconcile_voice_hold(&state,&queued);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  event=queued;
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
  assert(state.session_voice_active && capture_hold==event.hold_id);
  /* Both release edges lost: capture must stop before the UI gets CPU. */
  full=true;
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_END,0);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_UP,0);
  assert(!capture_hold && cancels==7 && atomic_load(&g_dropped_events)==2);
  full=false;
  assert(!reconcile_voice_hold(&state,NULL));
  assert(!state.session_voice_active && !state.voice_feedback.token && !g_voice_button);
  /* A late start after the physical release must not reopen the microphone. */
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_start");
  assert(!capture_hold && !state.session_voice_active);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  reconcile_voice_hold(&state,&queued);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_start");
  dispatch_binding_event(&state,NULL,NULL,&event,configured.event,"hold_end");
  reconcile_voice_hold(&state,NULL);
  assert(state.session_voice_active && capture_hold==queued.hold_id && stops==2);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_END,0);
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_end");
  assert(!state.session_voice_active && stops==3);
  /* Same key: lose A's END/UP and B's DOWN while full. The new HOLD_START
   * must retire A's cancellation even though no DOWN reached the UI. */
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  assert(!reconcile_voice_hold(&state,&queued));
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  assert(!reconcile_voice_hold(&state,&queued));
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_start");
  assert(state.session_voice_active && capture_hold==queued.hold_id);
  full=true;
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_END,0);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_UP,0);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_DOWN,0);
  assert(!capture_hold && cancels==8 && atomic_load(&g_dropped_events)==5);
  full=false;
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_START,0);
  assert(!reconcile_voice_hold(&state,&queued) && !state.session_voice_active);
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_start");
  assert(state.session_voice_active && capture_hold==queued.hold_id);
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_HOLD_END,0);
  assert(!reconcile_voice_hold(&state,&queued));
  dispatch_binding_event(&state,NULL,NULL,&queued,configured.event,"hold_end");
  queue_event(PET_P4_INPUT_CONTROL_SW1,PET_P4_INPUT_GESTURE_UP,0);
  assert(!reconcile_voice_hold(&state,&queued));
  assert(!state.session_voice_active && cancels==8 && stops==4);
}
'''
    harness = tmp_path / "input.c"; harness.write_text(code)
    exe = tmp_path / "input"
    for wifi in (0, 1):
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", f"-DPET_P4_SYSTEM_WIFI={wifi}",
                        "-I", str(ROOT/'main'), str(ROOT/'main/pet_p4_slice_core.c'),
                        str(ROOT/'main/pet_p4_voice_feedback.c'), str(harness), "-o", str(exe)], check=True)
        subprocess.run([str(exe)], check=True)
