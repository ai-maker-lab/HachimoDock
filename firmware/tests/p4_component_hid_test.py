"""Execute the shipping grant and HID mailbox with fake TinyUSB endpoints."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_confirmed_navigation(tmp_path):
    source = tmp_path / "consent.c"
    source.write_text(r'''
#include <assert.h>
#include <stdio.h>
#include <stdatomic.h>
#include "pet_p4_component_hid.h"
static bool g_input_visible, ready;
static uint8_t g_input_epoch;
static uint64_t g_confirm_until,g_confirm_context,g_keyboard_release_at,clock_ms;
static uint32_t g_image_revision;
static char g_confirm_action[48],g_confirm_prompt[121];
static _Atomic bool g_keyboard_online;
static _Atomic int g_voice_key_pending;
static int sent, key, scroll, dx;
static uint64_t realtime;
static uint64_t esp_timer_get_time(void) {return realtime*1000;}
static bool tud_hid_ready(void) {return ready;}
static bool tud_hid_n_ready(int instance){assert(instance==1);return ready;}
static bool tud_hid_keyboard_report(int id,int mods,uint8_t *keys) {
  assert(!id&&!mods);++sent;key=keys[0];return true;
}
static bool tud_hid_n_mouse_report(int inst,int id,int buttons,int x,int y,int wheel,int pan){
  assert(inst==1 && !id && !buttons && !pan && !y); ++sent;scroll=wheel;dx=x;return true;
}
static uint64_t native_now_ms(void){return clock_ms;}
static void miniapp_runtime_lock(void){}
static void miniapp_runtime_unlock(void){}
static struct {
  bool active; int button_count,current_state,current_page;
  struct {const char *event,*action;} buttons[2];
  struct {unsigned revision;} view;
} g_runtime;
#include "pet_p4_component_hid_transport.inc"
#include "pet_p4_component_hid_consent.inc"
int main(void) {
  const char *yes="button.sw1.short_press";
  g_runtime.active=true;
  g_runtime.button_count=1;
  g_runtime.buttons[0].event=yes;
  g_runtime.buttons[0].action="usb-hid.page-down";
  component_hid_invalidate(); g_keyboard_online=ready=true;
  assert(!pet_p4_miniapp_hid_button(yes,100));
  g_input_visible=true; hid_foreground_locked(true);
  assert(!pet_p4_miniapp_hid_button("button.sw1.long_press",100));
  assert(!pet_p4_miniapp_hid_button("screen.region.tap",100));
  assert(!pet_component_hid_submit("usb-hid.enter",pet_component_hid_connection()));
  strcpy(g_confirm_action,"host.save");
  assert(!pet_p4_miniapp_hid_button(yes,100));g_confirm_action[0]=0;
  assert(pet_p4_miniapp_hid_button(yes,200));
  assert(pet_p4_miniapp_hid_button(yes,900)); // not rendered
  char prompt[121];
  uint32_t ticket=pet_p4_miniapp_hid_modal(prompt,900);
  assert(ticket && strstr(prompt,"USB")==NULL);
  pet_p4_miniapp_hid_presented(ticket+1,900);assert(!g_hid_visible_at);
  pet_p4_miniapp_hid_presented(ticket,900);
  assert(pet_p4_miniapp_hid_edge(true,true,false,950));
  assert(pet_p4_miniapp_hid_edge(true,false,true,1700)); // late release, early DOWN
  assert(hid_touch_decision(true,850,1100)); // stale touch
  assert(pet_p4_miniapp_hid_edge(false,false,true,2000));
  component_hid_poll();assert(!sent&&!hid_pending());
  for(int i=0;i<9;i++){
    g_input_visible=true; hid_foreground_locked(true);realtime=3000;
    assert(pet_p4_miniapp_hid_button(yes,3000));pet_p4_miniapp_hid_presented(pet_p4_miniapp_hid_modal(prompt,3100),3100);
    assert(pet_p4_miniapp_hid_edge(true,true,false,3700));
    if(i==0)++g_image_revision;
    if(i==1)++g_input_epoch;
    if(i==2)++g_runtime.current_page;
    if(i==3)component_hid_invalidate();
    if(i==4)g_input_visible=false;
    if(i==6)realtime=14000; // event waited in queue past expiry
    if(i==7)hid_foreground_locked(false);
    if(i==8)pet_p4_miniapp_hid_cancel(); // incoming card after DOWN
    pet_p4_miniapp_hid_edge(true,false,true,i==5?13000:3800);
    component_hid_poll();assert(!sent&&!hid_pending());
  }
  hid_foreground_locked(true);realtime=4000;
  assert(pet_p4_miniapp_hid_button(yes,4000));
  pet_p4_miniapp_hid_presented(pet_p4_miniapp_hid_modal(prompt,4000),4000);
  assert(pet_p4_miniapp_hid_edge(true,true,false,4550));assert(pet_p4_miniapp_hid_edge(true,false,true,4600));clock_ms=10;
  component_hid_poll();component_hid_poll();
  assert(sent==1 && key==0x4e && g_keyboard_release_at==55);
  g_runtime.buttons[0].action="usb-hid.scroll-up";
  assert(pet_p4_miniapp_hid_button(yes,5000));pet_p4_miniapp_hid_presented(pet_p4_miniapp_hid_modal(prompt,5100),5100);
  assert(hid_touch_decision(true,5700,5800));
  assert(!hid_touch_decision(true,5700,5801));
  component_hid_poll();assert(sent==2 && scroll==1 && !dx);
  uint32_t epoch=pet_component_hid_connection();
  assert(pet_component_hid_submit("usb-hid.move-left",epoch));
  assert(!pet_component_hid_submit("usb-hid.move-left",epoch));
  ready=false;component_hid_poll();clock_ms+=101;ready=true;component_hid_poll();
  assert(sent==2);
  assert(pet_component_hid_submit("usb-hid.move-left",epoch));
  component_hid_invalidate();component_hid_poll();assert(sent==2);
  assert(pet_component_hid_submit("usb-hid.move-left",pet_component_hid_connection()));
  component_hid_poll();assert(sent==3 && dx==-12);
  g_keyboard_online=false;
  assert(!pet_component_hid_submit("usb-hid.left",pet_component_hid_connection()));
}
''')
    binary = tmp_path / "hid"
    subprocess.run(["cc", "-std=c11", "-Werror", "-Wall", "-Wextra",
                    "-fsanitize=address,undefined", "-I", ROOT / "main", source, "-o", binary], check=True)
    subprocess.run([binary], check=True)
