"""Exercise the USB and decrypted LAN paths up to the foreground WASM mailbox."""
from pathlib import Path
import subprocess

from p4_render_trace_test import function

ROOT = Path(__file__).resolve().parents[1]


def test_desktop_input_wire(tmp_path):
    main = ROOT / "main"
    usb = (main / "pet_p4_protocol.c").read_text()
    wifi = (main / "pet_p4_lan.c").read_text()
    wasm = (main / "pet_p4_wasm_trial.c").read_text()
    lan_h = (main / "pet_p4_lan.h").read_text()
    enum = lan_h[lan_h.index("typedef enum {"):lan_h.index("} pet_lan_control_op_t;") + len("} pet_lan_control_op_t;")]
    bounds = "\n".join(line for line in wifi.splitlines() if line.startswith((
        "#define LAN_WIDGET_BOARD_BYTES ", "#define LAN_WIDGET_PREFIX_BYTES ", "#define LAN_DESKTOP_INPUT_")))
    assert '"widgetDesktopInput", "hachi-input-v1"' in function(usb, "pet_p4_add_component_capabilities")
    peer = function(wifi, "handle_peer")
    assert peer.index("mbedtls_gcm_auth_decrypt") < peer.index("ok && mode == PET_LAN_CONTROL_DESKTOP_INPUT")
    assert "send_sealed_response" in peer.split("lan_desktop_input(")[1].split("} else")[0]
    dispatcher = function(usb, "pet_p4_handle_line_with_reply")
    branch = dispatcher[dispatcher.index('if (!strcmp(topic, "component/input")'):
                        dispatcher.index(' else if ((!strcmp(topic, "component/config-set")')]
    src = r'''
#include "pet_p4_json_source.h"
#include "cJSON.h"
#include <stdatomic.h>
#include <stdio.h>
#include <assert.h>
#define portMUX_TYPE int
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(p) ((void)(p))
#define portEXIT_CRITICAL(p) ((void)(p))
static int64_t mock_us;
static int64_t esp_timer_get_time(void) { return mock_us; }
typedef struct { unsigned session; int type, a, b; } input_t;
static atomic_uint requested=7, requested_revision=2, failed_session, save_request;
#include "pet_p4_desktop_input.inc"

/* Real foreground tick. Keep unrelated local media and physical queues idle. */
typedef struct { unsigned session; int action; } command_t;
static unsigned package_revision=2;
static const char radio_source[]="fixture";
#define pet_p4_wasm_package(...) package_revision
#define ensure_started(...) true
#define xQueueReset(...) ((void)0)
#define xQueueReceive(...) 0
#define pet_p4_wasm_trial_tone(...) ((void)0)
#define pet_p4_miniapp_media_config(...) false
#define pet_p4_media_live_action(...) ((void)0)
''' + function(wasm, "pet_p4_wasm_trial_tick") + r'''

typedef struct {
  char screen_page[16], desktop_device_id[8];
  bool approval_active, asset_transfer_active;
  uint64_t host_last_seen_ms, usb_client_last_seen_ms;
} pet_p4_runtime_state_t;
static pet_p4_runtime_state_t model = {
  .screen_page="app", .desktop_device_id="test", .host_last_seen_ms=100, .usb_client_last_seen_ms=99
};
static bool ota, reboot, talking, trusted=true;
static atomic_bool control_trusted=true, usb_client_active, rtc_wire_busy;
#define PET_P4_HOST_HEARTBEAT_TIMEOUT_MS 6000
static bool pet_p4_conversation_active(const pet_p4_runtime_state_t *s) { (void)s; return talking; }
static bool pet_p4_ota_active(void) { return ota; }
static bool pet_p4_diagnostics_reboot_pending(void) { return reboot; }
static bool pet_p4_lan_trust_wired(void *send, void *route) { (void)send; (void)route; return trusted; }
static cJSON *receipt;
static unsigned expected_flags=3;
static bool expected_keyboard_view;
#define PET_P4_MUTATION_ACK_DEFERRED 1
typedef void (*pet_p4_send_line_fn)(const char *,void *);
typedef struct { char *line; } pet_p4_query_reply_t;
static pet_p4_query_reply_t *g_deferred_reply;
static void *g_deferred_reply_owner;
#define xTaskGetCurrentTaskHandle() (&model)
''' + enum + "\n" + bounds + "\n" + "\n".join(function(usb, f) for f in (
        "json_string", "pet_p4_state_usb_client_connected", "pet_p4_protocol_source_valid",
        "pet_p4_protocol_set_deferred_reply", "deferrable_topic", "flush_deferred_reply", "send_topic_payload",
        "pet_p4_desktop_input_reply")) + r'''
static void capture(const char *line,void *route) {
  (void)route;
  assert(!g_deferred_reply && !receipt); /* no outbound writes on the state lane */
  cJSON *root=cJSON_ParseWithOpts(line,NULL,true);
  assert(!strcmp(json_string(root,"topic"),"component/input-result"));
  receipt=cJSON_DetachItemFromObjectCaseSensitive(root,"payload");
  cJSON_Delete(root);
}
static bool accepted(const char *request) {
  bool ok = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(receipt, "ok"));
  assert(!cJSON_HasObjectItem(receipt, "text"));
  assert(!cJSON_HasObjectItem(receipt, "preset"));
  if (ok) {
    assert(request && !strcmp(json_string(receipt, "requestId"), request));
    assert(cJSON_GetNumberValue(cJSON_GetObjectItem(receipt, "session")) == 7);
    assert(cJSON_GetNumberValue(cJSON_GetObjectItem(receipt, "flags")) == expected_flags);
    assert(cJSON_IsTrue(cJSON_GetObjectItem(receipt, "keyboardView")) == expected_keyboard_view);
  }
  cJSON_Delete(receipt); receipt=NULL; return ok;
}
static bool usb(const char *line, bool ble_request) {
  if (!pet_p4_protocol_source_valid(line)) return false;
  cJSON *payload = cJSON_ParseWithOpts(line,NULL,true);
  pet_p4_runtime_state_t *state=&model;
  const char *topic="component/input";
  pet_p4_send_line_fn send_line=capture;
  void *ctx=NULL;
  pet_p4_query_reply_t reply={0};
  pet_p4_protocol_set_deferred_reply(&reply);
''' + branch + r'''
  pet_p4_protocol_set_deferred_reply(NULL);
  if (reply.line) { capture(reply.line,NULL); cJSON_free(reply.line); }
  bool ok = accepted(json_string(payload,"requestId"));
  cJSON_Delete(payload);
  return ok;
}
#define mbedtls_platform_zeroize(p,n) memset(p,0,n)
static unsigned queued;
static void control_deliver(int fd, unsigned operation, uint8_t *body, size_t size, uint32_t gen,
                            const cJSON *q, cJSON **reply, char *other) {
  assert(fd==5 && operation==27 && gen==4 && !other);
  assert(size>31 && size<=31+1024 && !memcmp(body, "0123456789abcdefp4-010203040506",31));
  queued++;
  *reply=pet_p4_desktop_input_reply(&model,q);
}
''' + function(wifi, 'lan_desktop_input') + r'''
static bool wifi(const char *payload, size_t length) {
  uint8_t frame[1200]={0};
  memcpy(frame,"0123456789abcdefp4-010203040506",31);
  memcpy(frame+31,payload,length);
  size_t n=lan_desktop_input(5,frame,31+length,4);
  assert(n && n<=256 && n==strlen((char *)frame));
  for (size_t i=n; i<31+length; ++i) assert(frame[i]==0);
  receipt=cJSON_ParseWithOpts((char *)frame,NULL,true);
  assert(receipt);
  cJSON *sent = cJSON_ParseWithLength(payload,length);
  bool ok = accepted(json_string(sent,"requestId"));
  cJSON_Delete(sent);
  return ok;
}
#define BODY "{\"widgetId\":\"test\",\"requestId\":\"case-1\",\"session\":7,\"kind\":\"text\",\"text\":"
static bool activity(const char *rid, const char *owner, unsigned session, const char *count) {
  char body[256];
  snprintf(body,sizeof body,"{\"widgetId\":\"%s\",\"requestId\":\"%s\","
    "\"session\":%u,\"kind\":\"activity\",\"count\":%s}", owner, rid, session, count);
  cJSON *p=cJSON_Parse(body);
  cJSON *r=pet_p4_wasm_desktop_input(p);
  bool ok=cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(r,"ok"));
  if (ok) assert(!strcmp(json_string(r,"requestId"),rid));
  cJSON_Delete(r); cJSON_Delete(p);
  return ok;
}
static void check_legacy(void) {
  const char *digest="cd715842f4be99be63466b5f2d78c396ff470c3c7209337cfd5cb32959cc3b59";
  input_t ev;
  desktop_bind(7,"test","different",0);
  assert(!activity("x","test",7,"1"));
  desktop_bind(7,"test",digest,0);
  assert(!usb(BODY "\"text\"}",false));
  assert(activity("heartbeat","test",7,"0"));
  assert(desktop_next(7,&ev) && ev.type==4 && ev.a==227 && !ev.b);
  assert(!desktop_next(7,&ev));
  assert(!activity("too-many","test",7,"9"));
  assert(!activity("negative","test",7,"-1"));
  assert(!activity("partial","test",7,"0.5"));
  assert(!activity("extra","test",7,"1,\"extra\":1"));
  assert(!activity("duplicate","test",7,"1,\"count\":1"));
  assert(activity("burst","test",7,"8") && activity("burst","test",7,"8"));
  assert(!activity("full","test",7,"1"));
  for(unsigned i=0;i<8;i++) assert(desktop_next(7,&ev) && ev.type==4 && ev.a==137 && !ev.b);
  assert(!desktop_next(7,&ev));
  assert(activity("burst","test",7,"8") && !desktop_next(7,&ev));
}
static void check_lifecycle(void) {
  input_t ev;
  desktop_bind(7,"test",NULL,3);
  save_request=12;
  assert(!activity("blocked","test",7,"1"));
  save_request=0;
  failed_session=7;
  assert(!activity("failed","test",7,"1"));
  failed_session=0;
  assert(usb(BODY "\"12345678\"}",false));
  assert(usb(BODY "\"12345678\"}",false));
  assert(desktop_next(7,&ev) && ev.type==10 && ev.b==(8<<8) && ev.a==0x34333231);
  assert(!usb("{\"widgetId\":\"test\",\"requestId\":\"other\",\"session\":7,"
              "\"kind\":\"text\",\"text\":\"pending\"}",false));
  assert(activity("queued","test",7,"4"));
  pet_p4_wasm_trial_tick(false); /* no worker iteration required to revoke */
  assert(!desktop_next(7,&ev) && !activity("late","test",7,"1"));
  assert(!desktop.size && !desktop.count && !desktop.pulse);
  for(size_t i=0;i<sizeof desktop.text;i++) assert(!desktop.text[i]);
  package_revision=3;
  pet_p4_wasm_trial_tick(true);
  unsigned next=atomic_load(&requested);
  assert(next!=7);
  desktop_bind(next,"another",NULL,3);
  assert(!desktop_next(next,&ev) && !desktop_next(7,&ev));
  assert(!activity("old-id","test",next,"1") && !activity("old-session","another",7,"1"));
  assert(activity("batch","another",next,"8"));
  assert(desktop_next(next,&ev) && ev.type==9 && ev.a==8 && !ev.b && !desktop_next(next,&ev));
}
static void check_visual(void) {
  static const uint8_t layout[] =
    "\x00" "asm\x01\x00\x00\x00\x00\x27"
    "\x16" PET_KEYBOARD_VIEW_PROFILE
    "\x01\x01\x78\x00" /* one key, 120 ms */
    "\x2c\x00\x1e\x00\x78\x01\x90\x00\x14\x00\xf0\x03";
  const char *probe = "{\"widgetId\":\"test\",\"requestId\":\"case-1\",\"kind\":\"probe\"}";
  const char *visual = "{\"widgetId\":\"test\",\"requestId\":\"case-1\","
                       "\"session\":7,\"kind\":\"visual\",\"preset\":44}";
  const char *other = "{\"widgetId\":\"test\",\"requestId\":\"invalid\","
                      "\"session\":7,\"kind\":\"visual\",\"preset\":4}";
  const char *renew = "{\"widgetId\":\"test\",\"requestId\":\"activate\","
                      "\"session\":7,\"kind\":\"visual\",\"preset\":0}";
  const char *stop = "{\"widgetId\":\"test\",\"requestId\":\"stop\","
                     "\"session\":7,\"kind\":\"visual\",\"preset\":1}";
  input_t ev;
  static pet_keyboard_view_rect_t rects[PET_KEYBOARD_VIEW_MAX_ACTIVE];
  desktop_bind(7, "test", NULL, 3);
  assert(!usb(visual,false) && !wifi(visual,strlen(visual)));
  desktop_bind_view(7, layout, sizeof layout - 1);
  expected_flags=3; expected_keyboard_view=true;
  assert(usb(probe,false) && wifi(probe,strlen(probe)));
  assert(!usb(visual,false) && !wifi(visual,strlen(visual)));
  assert(usb(renew,false));
  assert(!usb(other,false) && !wifi(other,strlen(other)));
  assert(!usb(visual,true));
  trusted=false; assert(!usb(visual,false)); trusted=true;
  usb_client_active=true; assert(!wifi(visual,strlen(visual))); usb_client_active=false;
  control_trusted=false; assert(!wifi(visual,strlen(visual))); control_trusted=true;
  model.approval_active=true; assert(!usb(visual,false)); model.approval_active=false;
  ota=true; assert(!usb(visual,false)); ota=false;
  assert(usb(visual,false));
  assert(!desktop_next(7,&ev)); /* no guest delivery */
  /* A desktop that only understands flags 1..3 can still use both unchanged
   * channels with the same active layout. */
  assert(usb(BODY "\"abcd\"}",false));
  assert(desktop_next(7,&ev) && ev.type==10 && ev.a==0x64636261);
  assert(activity("count","test",7,"3"));
  assert(desktop_next(7,&ev) && ev.type==9 && ev.a==3);
  assert(!desktop_next(7,&ev));
  assert(pet_p4_wasm_keyboard_view_snapshot(2,rects)==1);
  assert(rects[0].x==30 && rects[0].y==376 &&
         rects[0].w==144 && rects[0].h==20 && rects[0].color==0x3f0);
  assert(pet_p4_wasm_keyboard_view_snapshot(1,rects)==0);
  mock_us=95000; assert(wifi(visual,strlen(visual))); /* retry is receipt only */
  mock_us=120000; assert(pet_p4_wasm_keyboard_view_snapshot(2,rects)==0);
  mock_us=4000000; assert(!usb(visual,false));
  mock_us=0;
  desktop_bind(7,"test",NULL,0);
  desktop_bind_view(7,layout,sizeof layout - 1);
  expected_flags=0;
  assert(wifi(renew,strlen(renew)) && wifi(visual,strlen(visual)));
  assert(pet_p4_wasm_keyboard_view_snapshot(2,rects)==1 && !desktop_next(7,&ev));
  assert(wifi(stop,strlen(stop)));
  assert(pet_p4_wasm_keyboard_view_snapshot(2,rects)==0 && !wifi(visual,strlen(visual)));
  pet_p4_wasm_trial_tick(false);
  assert(pet_p4_wasm_keyboard_view_snapshot(2,rects)==0);
  assert(!wifi(visual,strlen(visual)));
}
static void check_protected_feedback(void) {
  static const uint8_t layout[] =
    "\x00" "asm\x01\x00\x00\x00\x00\x47" "\x16" PET_KEYBOARD_VIEW_PROFILE
    "\x03\x01\x78\x00"
    "\x2c\x00\x1e\x00\x78\x01\x90\x00\x14\x00\xf0\x03\0\0\0\0\0\0\0\0"
    "\x01\x05\x02\x00" /* sprite count, theme slot, banks, reserved */
    "\x01\x00\x32\x00\x7c\x01" /* sprite x=50 y=380 */
    "\x05\x03\xff\x00" /* three audio variants, and a silent bank */
    "\x02\x02\x06\x00" /* sprite is 2x2 with six RLE bytes */
    "\x01\x00\x03\x01\x34\x12";
  const char *renew = "{\"widgetId\":\"test\",\"requestId\":\"renew\","
                      "\"session\":7,\"kind\":\"visual\",\"preset\":0}";
  const char *key = "{\"widgetId\":\"test\",\"requestId\":\"space\","
                    "\"session\":7,\"kind\":\"visual\",\"preset\":44}";
  const char *again = "{\"widgetId\":\"test\",\"requestId\":\"space2\","
                      "\"session\":7,\"kind\":\"visual\",\"preset\":44}";
  const char *silent = "{\"widgetId\":\"test\",\"requestId\":\"space3\","
                       "\"session\":7,\"kind\":\"visual\",\"preset\":44}";
  static uint16_t panel[PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT];
  static pet_keyboard_view_layout_t bad;
  input_t ev;
  int32_t slots[8] = {0};
  unsigned audio_session = 0;
  mock_us=0;
  atomic_store(&requested,7);
  atomic_store(&requested_revision,2);
  desktop_bind(7,"test",NULL,3);
  assert(desktop_bind_view(7,layout,sizeof layout - 1));
  assert(!pet_keyboard_view_parse(&bad,layout,sizeof layout - 2)); /* truncated sprite */
  expected_flags=3; expected_keyboard_view=true;
  assert(activity("before","test",7,"1"));
  assert(desktop_next(7,&ev) && ev.type==9 && ev.a==1 && ev.b==0);
  assert(wifi(renew,strlen(renew)));
  assert(activity("before-key","test",7,"1"));
  assert(desktop_next(7,&ev) && ev.type==9 && ev.a==1 && ev.b==1);
  assert(usb(key,false) && !desktop_next(7,&ev));
  assert(desktop_draw_view(2,false,panel,NULL,&audio_session)==5 && audio_session==7);
  assert(panel[50 * PET_DISPLAY_EFFECT_HEIGHT + 99]==0); /* transparent pixel */
  assert(panel[51 * PET_DISPLAY_EFFECT_HEIGHT + 99]==0x1234);
  assert(panel[50 * PET_DISPLAY_EFFECT_HEIGHT + 98]==0x1234);
  assert(desktop_draw_view(2,false,panel,NULL,&audio_session)==-1);
  assert(usb(key,false) && desktop_draw_view(2,false,panel,NULL,&audio_session)==-1);
  assert(wifi(again,strlen(again)) && desktop_draw_view(2,false,panel,NULL,&audio_session)==6);
  slots[5]=1;
  desktop_update_theme(7,slots);
  assert(usb(silent,false) && desktop_draw_view(2,false,panel,NULL,&audio_session)==-1);
  mock_us=4000000;
  assert(!usb(key,false));
  assert(activity("expired","test",7,"1"));
  assert(desktop_next(7,&ev) && ev.type==9 && ev.a==1 && ev.b==0);
}
static void check_asset_tracks(const char *file) {
  static uint8_t bytes[192 * 1024];
  static uint16_t panel[PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT];
  FILE *source=fopen(file,"rb"); assert(source);
  size_t count=fread(bytes,1,sizeof bytes,source); assert(count && feof(source));
  assert(fclose(source)==0);
  atomic_store(&requested,7);
  atomic_store(&requested_revision,2);
  mock_us=0;
  desktop_bind(7,"test",NULL,3);
  assert(desktop_bind_view(7,bytes,count));
  expected_flags=3; expected_keyboard_view=true;
  const char *renew="{\"widgetId\":\"test\",\"requestId\":\"renew\",\"session\":7,\"kind\":\"visual\",\"preset\":0}";
  const char *press="{\"widgetId\":\"test\",\"requestId\":\"key\",\"session\":7,\"kind\":\"visual\",\"preset\":44}";
  const char *stop="{\"widgetId\":\"test\",\"requestId\":\"stop\",\"session\":7,\"kind\":\"visual\",\"preset\":1}";
  assert(wifi(renew,strlen(renew)));
  input_t event;
  assert(desktop_next(7,&event) && event.type==9 && event.a==0 && event.b==1);
  assert(desktop_tracks_enabled(7) && !desktop_next(7,&event));
  assert(usb(press,false) && !desktop_next(7,&event)); /* no individual key event */
  unsigned session=0;
  assert(desktop_draw_view(2,false,panel,NULL,&session)==-1 && session==0);
  assert(desktop_draw_view(2,true,panel,NULL,&session)==5 && session==7);
  assert(usb(stop,false));
  assert(desktop_next(7,&event) && event.type==9 && event.a==0 && event.b==0);
  assert(!desktop_tracks_enabled(7) && !desktop_next(7,&event));
  assert(!usb(press,false));
  assert(!pet_p4_wasm_keyboard_view_active(2,false));
}
int main(int argc,char **argv) {
  assert(argc==2);
  const char *text=BODY "\"汉字\\n\\t\\\\\\\"😀\"}";
  const char *invalid=BODY "\"a\\u0000b\"}";
  desktop_bind(7, "test", NULL, 3);
  assert(!usb(invalid,false));
  assert(!usb(text,true));
  trusted=false; assert(!usb(text,false)); trusted=true;
  model.host_last_seen_ms=7000; assert(!usb(text,false)); model.host_last_seen_ms=100;
  model.approval_active=true; assert(!usb(text,false)); model.approval_active=false;
  ota=true; assert(!usb(text,false)); ota=false;
  talking=true; assert(!usb(text,false)); talking=false;
  assert(!desktop.size && usb(text,false));
  assert(desktop.size==strlen("汉字\n\t\\\"😀") && !memcmp(desktop.text,"汉字\n\t\\\"😀",desktop.size));
  desktop_bind(7, "test", NULL, 3);
  assert(!wifi(invalid,strlen(invalid)));
  assert(!wifi(text,strlen(text)+1)); /* raw NUL */
  assert(!wifi(BODY "\"\\ud800\"}",strlen(BODY "\"\\ud800\"}")));
  assert(!wifi("{\"nested\":{}}",13));
  char big[1025]; memset(big, ' ', sizeof big); memcpy(big,text,strlen(text));
  assert(!wifi(big,sizeof big));
  usb_client_active=true; assert(!wifi(text,strlen(text))); usb_client_active=false;
  control_trusted=false; assert(!wifi(text,strlen(text))); control_trusted=true;
  rtc_wire_busy=true; assert(!wifi(text,strlen(text))); rtc_wire_busy=false;
  assert(!queued);
  strcpy(model.screen_page,"main"); assert(!wifi(text,strlen(text))); strcpy(model.screen_page,"app");
  reboot=true; assert(!wifi(text,strlen(text))); reboot=false;
  assert(!desktop.size && wifi(big,1024));
  assert(desktop.size==strlen("汉字\n\t\\\"😀") && !memcmp(desktop.text,"汉字\n\t\\\"😀",desktop.size));
  check_legacy();
  check_visual();
  check_protected_feedback();
  check_asset_tracks(argv[1]);
  atomic_store(&requested,7);
  atomic_store(&requested_revision,2);
  package_revision=2;
  mock_us=0;
  expected_flags=3; expected_keyboard_view=false;
  check_lifecycle();
  return 0;
}
'''
    unit = tmp_path / "input_wire.c"
    unit.write_text(src)
    vendor = ROOT / "tests/vendor/cjson"
    exe = tmp_path / "input_wire"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-unused-function",
                    "-Wno-deprecated-declarations", "-fsanitize=address,undefined",
                    "-I", str(main), "-I", str(vendor), str(unit), str(vendor / "cJSON.c"),
                    "-o", str(exe)], check=True)
    module = ROOT.parent / "pc/builtin-clawpkgs/qiaoqiao-typing-cat/runtime/app.wasm"
    subprocess.run([str(exe),str(module)], check=True, timeout=10)
