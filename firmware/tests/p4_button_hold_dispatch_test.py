"""Exercise production debounce -> queue ordering -> SW1 dispatch, not UI actions."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_physical_hold_owns_depression_without_legacy_ptt_or_release_replay(tmp_path):
    source = (ROOT / "main/pet_p4_input.c").read_text()
    controls = source[source.index("typedef enum {\n  PET_P4_INPUT_CONTROL_SW1"):]
    controls = controls[:controls.index("typedef struct {\n  gpio_num_t")]
    priority = source[source.index("static const pet_p4_input_binding_t *active_global_priority_binding("):]
    priority = priority[:priority.index("static bool dispatch_component_binding_event(")]
    process = source[source.index("#define DEVICE_DOUBLE_PRESS_MS"):]
    process = process[:process.index("void pet_p4_input_process(")]
    queue = source[source.index("static void queue_button_flags("):]
    queue = queue[:queue.index("static bool read_joystick_axes(")]
    dispatch = source[source.index("void pet_p4_input_process("):]
    envelope = dispatch[dispatch.index("    if (event.control == PET_P4_INPUT_CONTROL_SW1) {"):
                        dispatch.index("    if (event.control == PET_P4_INPUT_CONTROL_SW1 &&")]
    harness = r'''
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include "pet_p4_input_core.h"
#include "pet_p4_voice_feedback.h"
#include "pet_p4_component_card.h"
#define PET_P4_INPUT_EVENT_MAX 64
#define PET_P4_PAGE_MAX 24
typedef struct { char screen_page[24]; pet_component_card_t component_card; unsigned long long last_update_ms; bool approval_active, session_voice_active; pet_voice_feedback_t voice_feedback; } pet_p4_runtime_state_t;
#include "pet_p4_center_layout.h"
static pet_center_filter_t pet_p4_miniapp_center_filter(void) {return PET_CENTER_ALL;}
static bool pet_p4_miniapp_center_set_filter(pet_center_filter_t f) {(void)f;return true;}
typedef struct { char action[40]; } pet_p4_input_binding_t;
typedef void (*pet_p4_send_line_fn)(const char *,void *);
''' + controls + r'''
static pet_p4_runtime_state_t state={.screen_page="app"};
static pet_p4_input_binding_t hold={"voice_ptt"}, short_binding={"disabled"}, long_binding={"disabled"}, double_binding={"disabled"};
static bool conversation, motion=true, press, accept=true;
static int starts, releases, cancels, dispatched, voice_events, realtime_events;
static unsigned long long now;
static unsigned int g_input_config_epoch;
static unsigned doubles;
static uint64_t pet_p4_miniapp_input_context(void){return 1;}
static void copy_text(char *out,size_t size,const char *text){snprintf(out,size,"%s",text);}
static const char *button_event_prefix(pet_p4_input_control_t c){return c==PET_P4_INPUT_CONTROL_SW1?"button.sw1":"button.sw2";}
static const pet_p4_input_binding_t *active_binding(const char *e){
  if(!strcmp(e,"button.sw1.hold"))return &hold;
  if(!strcmp(e,"button.sw1.short_press"))return &short_binding;
  if(!strcmp(e,"button.sw1.long_press"))return &long_binding;
  if(!strcmp(e,"button.sw1.double_press"))return &double_binding;
  return NULL;
}
static bool pet_p4_conversation_active(const pet_p4_runtime_state_t *s){(void)s;return conversation;}
static bool pet_p4_miniapp_hold_input(const char *e){return motion&&!strcmp(e,"button.sw1.short_press");}
static bool pet_p4_miniapp_input_policy(const char *e,bool down){(void)e;(void)down;return press;}
static bool pet_p4_miniapp_has_input(const char *e){(void)e;return false;}
static bool pet_p4_miniapp_resolve_input(const char *e,char *a,size_t n){(void)e;snprintf(a,n,"jump.charge");return true;}
static bool pet_p4_miniapp_hold_event(const char *a,int phase,unsigned owner,unsigned long long t){
  (void)a;(void)owner;(void)t;
  if(!phase){if(accept)starts++;return accept;}
  if(phase==1)releases++;else cancels++;
  return true;
}
static void dispatch_binding_event(pet_p4_runtime_state_t *s,pet_p4_send_line_fn f,void *c,const pet_p4_input_event_t *e,const char *n,const char *g){
  (void)s;(void)f;(void)c;(void)e;dispatched++;
  if(!strcmp(g,"double_press"))doubles++;
  const pet_p4_input_binding_t *b=active_binding(n);
  if(b&&!strcmp(b->action,"voice_ptt"))voice_events++;
  if(b&&!strcmp(b->action,"realtime_chat"))realtime_events++;
}
''' + priority + process + r'''
static unsigned replies;
static bool pet_p4_envelope_allowed(const pet_p4_runtime_state_t *s,unsigned long long t){
  (void)t;return !s->approval_active && !s->session_voice_active && !conversation;
}
static bool pet_net_device_quick_reply(unsigned ticket){assert(ticket);replies++;return true;}
static bool envelope_consumes(pet_p4_runtime_state_t *state,pet_p4_input_event_t event){
  static unsigned envelope_press;
  do {
''' + envelope + r'''
    return false;
  } while(false);
  return true;
}
static void queue_event(pet_p4_input_control_t c,pet_p4_input_gesture_t g,int d){
  pet_p4_input_event_t e={.control=c,.gesture=g,.delta=d,.ts_ms=now};
  if(envelope_consumes(&state,e))return;
  if(g==PET_P4_INPUT_GESTURE_LONG_PRESS)g_pending_clicks[c].waiting=false;
  finish_pending_clicks(&state,NULL,NULL,now);
  process_button_event(&state,NULL,NULL,&e);
}
''' + queue + r'''
static void samples(pet_p4_button_decoder_t *d,bool down,int ms){
  for(int i=0;i<ms;i+=5){now+=5;queue_button_flags(PET_P4_INPUT_CONTROL_SW1,pet_p4_button_decoder_update(d,down,5));}
}
static void stroke(int ms){
  pet_p4_button_decoder_t d;pet_p4_button_decoder_init(&d,false,25,700);
  samples(&d,true,ms);samples(&d,false,50);
}
static void reset(void){starts=releases=cancels=dispatched=voice_events=realtime_events=0;}
int main(void){
  // Enter through the debounce sampler while an independent envelope is visible.
  strcpy(state.screen_page,"main");
  state.component_card=(pet_component_card_t){.reply_ticket=1,.until_ms=now+10000};
  stroke(140);assert(replies==1 && !voice_events && !dispatched);
  state.component_card=(pet_component_card_t){.reply_ticket=2,.until_ms=now+10000};
  stroke(950);assert(replies==1 && voice_events==2);
  reset();state.component_card.until_ms=0;strcpy(state.screen_page,"app");
  // Default persisted legacy PTT must not block an app's explicit hold action.
  stroke(500);assert(starts==1&&releases==1&&dispatched==0&&voice_events==0);
  reset();stroke(1400);assert(starts==1&&releases==1&&dispatched==0&&voice_events==0);
  // An airborne/rejected charge must consume this depression, not charge on release.
  reset();accept=false;stroke(500);assert(starts==0&&releases==0&&dispatched==0);accept=true;
  // Rapid repeated presses each have exactly one complete lifecycle.
  reset();for(int i=0;i<12;i++)stroke(60);assert(starts==12&&releases==12&&dispatched==0);
  // Navigation while held cancels rather than launching into another page.
  reset();pet_p4_button_decoder_t d;pet_p4_button_decoder_init(&d,false,25,700);
  samples(&d,true,500);strcpy(state.screen_page,"main");samples(&d,false,50);
  assert(starts==1&&cancels==1&&releases==0);strcpy(state.screen_page,"app");
  // Only Back overrides component input. Realtime is a home action.
  reset();strcpy(short_binding.action,"page_back");stroke(500);assert(starts==0&&dispatched==1);strcpy(short_binding.action,"disabled");
  reset();strcpy(long_binding.action,"realtime_chat");stroke(900);assert(starts==1&&releases==1&&!dispatched);strcpy(long_binding.action,"disabled");
  reset();strcpy(hold.action,"realtime_chat");stroke(900);assert(starts==1&&releases==1&&!dispatched);
  // Legacy hold mapping toggles once, even when also bound to long_press.
  strcpy(state.screen_page,"main");reset();stroke(900);assert(realtime_events==1);
  strcpy(long_binding.action,"realtime_chat");reset();stroke(900);assert(realtime_events==1);
  strcpy(state.screen_page,"app");strcpy(long_binding.action,"disabled");
  // Other explicit hold bindings are not silently stolen.
  reset();strcpy(hold.action,"custom_action");stroke(900);assert(starts==0&&dispatched>0);
  // The legacy PTT still works on the pet page and during conversations.
  strcpy(hold.action,"voice_ptt");strcpy(state.screen_page,"main");reset();stroke(900);assert(starts==0&&voice_events==2);
  strcpy(state.screen_page,"app");conversation=true;reset();stroke(900);assert(starts==0&&voice_events==2);conversation=false;
  // Immediate gameplay actions own the press with the default home PTT, too.
  motion=false;press=true;reset();stroke(500);assert(starts==0&&dispatched==1);
  reset();stroke(950);assert(starts==0&&dispatched==1&&!voice_events);
  strcpy(hold.action,"disabled");reset();stroke(500);assert(dispatched==1&&starts==0);
  motion=true;press=false;reset();stroke(500);assert(starts==1&&releases==1&&dispatched==0);

  strcpy(state.screen_page,"main"); motion=false; reset();
  stroke(50); assert(dispatched==1); // No mapping, no latency.
  strcpy(double_binding.action,"agent_prompt");reset();
  stroke(50); assert(dispatched==0);
  stroke(50); assert(dispatched==1&&doubles==1);
  reset();stroke(50);
  finish_pending_clicks(&state,NULL,NULL,now+280);
  assert(dispatched==1&&doubles==1);
  reset();stroke(50);++g_input_config_epoch;
  finish_pending_clicks(&state,NULL,NULL,now+280);
  assert(dispatched==0);
  reset();stroke(50);strcpy(state.screen_page,"components");
  finish_pending_clicks(&state,NULL,NULL,now+280);
  assert(dispatched==0);
}
'''
    file = tmp_path / "button-hold.c"
    file.write_text(harness)
    binary = tmp_path / "button-hold"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", str(ROOT / "main"), str(file), str(ROOT / "main/pet_p4_input_core.c"), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)
