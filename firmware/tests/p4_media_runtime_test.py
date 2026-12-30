"""Execute the real media protocol and navigation with simulated hardware, not real audio."""
from pathlib import Path
import subprocess

import pytest

ROOT = Path(__file__).resolve().parents[1]

@pytest.mark.parametrize("wifi", [0, 1])
def test_media_sessions_queue_controls_and_watchdog(tmp_path, wifi):
    cjson = ROOT / "tests/vendor/cjson"
    stubs = {
        "esp_err.h": "typedef int esp_err_t;\n#define ESP_OK 0\n#define ESP_ERR_NO_MEM 257\n#define ESP_ERR_INVALID_STATE 259\n",
        "esp_heap_caps.h": "#include <stdlib.h>\n#define MALLOC_CAP_SPIRAM 0\n#define MALLOC_CAP_8BIT 0\n#define heap_caps_malloc(n,c) malloc(n)\n",
        "esp_timer.h": "#include <stdint.h>\nint64_t esp_timer_get_time(void);\n",
        "esp_random.h": "#include <stdint.h>\nstatic inline uint32_t esp_random(void){return 42;}\n",
        "freertos/FreeRTOS.h": "#define portMAX_DELAY 0\n#define pdTRUE 1\n",
        "freertos/semphr.h": "typedef int SemaphoreHandle_t;\nint test_take(int);\nvoid test_give(int);\n#define xSemaphoreCreateMutex() 1\n#define xSemaphoreTake(a,b) test_take(a)\n#define xSemaphoreGive(a) test_give(a)\n",
        "mbedtls/base64.h": "#include <stddef.h>\nint mbedtls_base64_decode(unsigned char*,size_t,size_t*,const unsigned char*,size_t);\n",
    }
    for name, source in stubs.items():
        file = tmp_path / name; file.parent.mkdir(parents=True, exist_ok=True); file.write_text(source)
    # Use the actual worker's unlock/TX/free tail, not a substitute sender.
    main_source = (ROOT / "main/pet_p4_main.c").read_text()
    worker = main_source.split("static void protocol_worker_task(void *arg) {", 1)[1]
    dispatch = worker.split("if (!handled_debug) {", 1)[1]
    tail = dispatch.split("      xSemaphoreGive(g_state_mutex);", 1)[1].split(
        "#if PET_P4_QUERY_REPLY_TRACE\n#if PET_P4_QUERY_OBSERVATION\n      uint64_t query_observed_end", 1)[0]
    (tmp_path / "worker_tx.inc").write_text("xSemaphoreGive(g_state_mutex);" + tail)
    harness = tmp_path / "runtime.c"
    harness.write_text(r'''
#include <assert.h>
#include <stdint.h>
#include <string.h>
#include <stdio.h>
#include <stdatomic.h>
#include "cJSON.h"
#include "pet_p4_media.h"
#include "pet_p4_audio.h"
#include "pet_p4_resources_device.h"
static int media_held, state_held;
static const int g_state_mutex=2;
int test_take(int m){int *held=m==1?&media_held:&state_held;assert(!*held);*held=1;return 1;}
void test_give(int m){int *held=m==1?&media_held:&state_held;assert(*held);*held=0;}
#include "freertos/semphr.h"
static unsigned sends, wrong_sends;
static unsigned component_stops;
static bool expect_unlocked;
static void *expected_ctx;
static atomic_bool active;
static bool paused, ended, busy;
static unsigned int flushes;
static uint32_t played;
static unsigned buffered_ms=200;
static int64_t clock_us=1000000;
static cJSON *reply;
static char current_owner[64];
static bool voice, conversation, playback, starting;
static bool reserve_during_wait;
static unsigned realtime;
bool pet_p4_audio_install_idle(void){
  assert(media_held);
  if(reserve_during_wait)realtime=1;
  return !starting;
}
const char *pet_p4_boot_identity(void){return "0123456789abcdef";}
void pet_resources_device_usage(pet_resource_usage_t *usage){
  memset(usage,0,sizeof(*usage));usage->realtime_reservations=realtime;
}
bool pet_p4_audio_active(void){return voice;}
bool pet_p4_audio_conversation_active(void){return conversation;}
bool pet_p4_audio_playback_active(void){return playback;}
#if PET_P4_SYSTEM_WIFI
#include "pet_p4_radio.h"
static const pet_radio_station_t local[]={
  {"cr-a","Local A","10",PET_RADIO_CDN_XMCDN},
  {"cr-b","Local B","20",PET_RADIO_CDN_XMCDN},
  {"cr-c","Local C","30",PET_RADIO_CDN_LS_QT},
};
static unsigned local_count=2;
static bool online=true;
static uint32_t submitted;
static const pet_radio_station_t *submitted_station;
static bool submitted_live;
static pet_wifi_endpoint_t submitted_endpoint;
bool pet_device_wifi_online(void){return online;}
const pet_radio_station_t *pet_radio_station_at(unsigned i){return i<local_count?&local[i]:NULL;}
const pet_radio_station_t *pet_radio_station_find(const char *id){
  for(unsigned i=0;i<local_count;++i)if(!strcmp(id,local[i].id))return &local[i];
  return NULL;
}
bool pet_radio_submit(const pet_radio_station_t *station,uint32_t generation){
  assert(station==&local[0]||station==&local[1]||station==&local[2]);submitted_station=station;submitted=generation;return true;
}
bool pet_network_audio_submit_public(const pet_wifi_endpoint_t *endpoint,bool live,uint32_t generation){
  submitted_endpoint=*endpoint;submitted_live=live;submitted=generation;return true;
}
#endif
bool pet_p4_audio_stream_matches(const char *id){return active&&!strcmp(id,current_owner);}
static int g_stream_lock=1, stream_lock_depth;
#define g_music active
#define g_stream_active active
#define g_stream_session current_owner
#define portMAX_DELAY 0
#define xSemaphoreTakeRecursive(m,t) do { assert((m) && !(t) && !stream_lock_depth); ++stream_lock_depth; } while(0)
#define xSemaphoreGiveRecursive(m) do { assert((m) && stream_lock_depth==1); --stream_lock_depth; } while(0)
#include "pet_p4_radio_audio.inc"
#if PET_P4_SYSTEM_WIFI
#include "pet_p4_component_av.h"
bool pet_app_host_instance_matches(const char *id,const char *run){
  return !strcmp(id,"test") && !strcmp(run,"a-1");
}
#endif
bool pet_p4_miniapp_host_source(const char *source){return source&&!strcmp(source,"app.test");}
int64_t esp_timer_get_time(void){return clock_us;}
bool pet_p4_audio_music_active(void){return active;}
bool pet_p4_audio_music_paused(void){return paused;}
bool pet_p4_audio_music_ended(void){return ended;}
bool pet_p4_audio_stream_playing(void){return active&&!paused&&!ended;}
uint32_t pet_p4_audio_stream_played_bytes(void){return played;}
unsigned int pet_p4_audio_music_buffered_ms(void){return buffered_ms;}
esp_err_t pet_p4_audio_music_begin(const char *id){(void)id;if(busy)return -1;
#if PET_P4_SYSTEM_WIFI
if(voice)return -1;
#endif
snprintf(current_owner,sizeof(current_owner),"%s",id);
active=true;paused=false;ended=false;played=0;return 0;}
esp_err_t pet_p4_audio_stream_push(const uint8_t *p,size_t n){(void)p;played+=(uint32_t)n;return 0;}
esp_err_t pet_p4_audio_stream_end(void){ended=true;return 0;}
void pet_p4_audio_stream_flush(void){active=false;flushes++;}
void pet_p4_audio_music_pause(bool value){paused=value;}
void pet_p4_audio_music_volume(unsigned int value){(void)value;}
int mbedtls_base64_decode(unsigned char *out,size_t cap,size_t *n,const unsigned char *in,size_t len){
  if(cap<6||len!=8||memcmp(in,"AAAoAAEA",8))return -1;
  const unsigned char data[]={0,0,40,0,1,0};memcpy(out,data,6);*n=6;return 0;
}
static void sent(const char *line,void *ctx){
  assert(ctx==expected_ctx);if(expect_unlocked)assert(!state_held&&!media_held);
  ++sends;cJSON_Delete(reply);reply=cJSON_Parse(line);assert(reply);
  const cJSON *p=cJSON_GetObjectItemCaseSensitive(reply,"payload");
  const cJSON *operation=cJSON_GetObjectItemCaseSensitive(p,"operation");
  if(cJSON_IsString(operation)&&!strcmp(operation->valuestring,"stop")&&!cJSON_HasObjectItem(p,"global"))
    ++component_stops;
}
static void other_route(const char *line,void *ctx){(void)line;assert(ctx==(void*)456);++wrong_sends;}
static void worker_tx(pet_p4_query_reply_t query_reply,void *ctx){
  struct {pet_p4_send_line_fn send_line;void *reply_ctx;} request={sent,ctx};
#include "worker_tx.inc"
}
static cJSON *payload(void){return cJSON_GetObjectItemCaseSensitive(reply,"payload");}
static bool call(const char *topic,const char *json){
  cJSON *p=cJSON_Parse(json);assert(p);unsigned before=sends;
  bool chunk=!strcmp(topic,"media/chunk");
  expected_ctx=chunk?(void*)123:NULL;
  test_take(g_state_mutex);
  pet_p4_query_reply_t detached={0};
  assert(pet_p4_media_handle_with_reply(topic,p,sent,expected_ctx,TEST_DEFERRED?&detached:NULL));
  cJSON_Delete(p); // No request pointers may survive into TX.
  if(TEST_DEFERRED&&chunk){
    assert(sends==before&&detached.line&&!media_held&&state_held&&!detached.diagnostic_query);
    // A competing transport update must not redirect the held ACK.
    pet_p4_media_transport(other_route,(void*)456);
    uint32_t snapshot_played=played;unsigned snapshot_buffered=buffered_ms;
    played+=96000;buffered_ms=987; // TX must not resample mutable audio state.
    expect_unlocked=true;worker_tx(detached,expected_ctx);expect_unlocked=false;
    played=snapshot_played;buffered_ms=snapshot_buffered;
    assert(!wrong_sends);
    // Persistent event transport remains the real callback, never a stack capture.
    assert(pet_p4_media_action("media.next"));assert(wrong_sends==1);wrong_sends=0;
  }else{assert(!detached.line);test_give(g_state_mutex);}
  assert(sends==before+1&&!state_held&&!media_held);
  if(chunk){char *wire=cJSON_PrintUnformatted(reply);puts(wire);cJSON_free(wire);}
  expected_ctx=NULL;pet_p4_media_transport(sent,NULL);
  return cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"ok"));
}
static const char *field(const char *name){return cJSON_GetObjectItemCaseSensitive(payload(),name)->valuestring;}
static void check_resources(const char *kind,bool actual) {
  assert(call("media/query","{}"));
  assert(!strcmp(field("audioResourceState"),kind)&&!strcmp(field("state"),field("displayState")));
  assert(!strcmp(field("bootId"),pet_p4_boot_identity()));
  assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"audioActive"))==actual);
  cJSON *parent=cJSON_CreateObject();
  pet_p4_media_add_resources(parent);
  cJSON *nested=cJSON_GetObjectItemCaseSensitive(parent,"audioResources");
  assert(cJSON_GetArraySize(nested)==11);
  const cJSON *item;
  cJSON_ArrayForEach(item,nested)assert(cJSON_Compare(item,cJSON_GetObjectItemCaseSensitive(payload(),item->string),true));
  cJSON_Delete(parent);
}
int main(void){
  pet_p4_media_init();
  pet_p4_media_transport(sent,NULL);
  pet_p4_media_visibility("pc.test",true,1000);assert(!strcmp(field("operation"),"visibility"));
  assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"visible")));
  int entry_epoch=cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint;
  pet_p4_media_visibility("pc.test",true,4000);assert(cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint==entry_epoch);
  pet_p4_media_visibility("",false,4100);assert(cJSON_IsFalse(cJSON_GetObjectItemCaseSensitive(payload(),"visible")));
  assert(cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint>entry_epoch);
  {cJSON *big=cJSON_CreateObject(),*q=cJSON_AddArrayToObject(big,"queue"),*keys=cJSON_AddArrayToObject(big,"keys");
  for(int i=0;i<128;i++){char text[32];sprintf(text,"station%d",i);cJSON_AddItemToArray(q,cJSON_CreateString(text));cJSON_AddItemToArray(keys,cJSON_CreateString(text));}
  char *big_text=cJSON_PrintUnformatted(big);assert(call("media/library",big_text));cJSON_free(big_text);
  pet_p4_media_view_t big_view;pet_p4_media_view(&big_view);assert(big_view.count==128);
  cJSON_AddItemToArray(q,cJSON_CreateString("overflow"));cJSON_AddItemToArray(keys,cJSON_CreateString("overflow"));
  big_text=cJSON_PrintUnformatted(big);assert(!call("media/library",big_text));cJSON_free(big_text);cJSON_Delete(big);}
  assert(call("media/library","{\"queue\":[\"重复标题\",\"重复标题\"],\"keys\":[\"local:1\",\"local:2\"],\"volume\":25}"));
  assert(pet_p4_media_action("media.queue"));assert(pet_p4_media_action("media.down"));assert(pet_p4_media_action("media.select"));assert(!strcmp(field("key"),"local:2"));
  pet_p4_media_view_t view;pet_p4_media_view(&view);assert(view.selected==1&&view.page==1);
  assert(!call("media/library","{\"queue\":[\"bad\",4],\"keys\":[\"local:3\",\"local:4\"]}"));
  pet_p4_media_view(&view);assert(view.count==2&&view.selected==1);
  const char *begin="{\"sessionId\":\"music-new\",\"sampleRate\":48000,\"format\":\"ima-block-v1\",\"durationMs\":20000,\"offsetMs\":0,\"volume\":25,\"queue\":[\"歌曲\"],\"keys\":[\"local:1\"]}";
  buffered_ms=0;
  pet_p4_media_visibility("pc.demo",true,4150);
  int demo_epoch=cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint;
  char scoped_notice[160];
  snprintf(scoped_notice,sizeof(scoped_notice),"{\"source\":\"pc.demo\",\"state\":\"error\",\"boot\":43,\"epoch\":%d}",demo_epoch);
  assert(call("media/library","{\"source\":\"pc.demo\",\"queue\":[],\"keys\":[]}"));
  assert(call("media/notice",scoped_notice));
  assert(!call("media/notice","{\"source\":\"pc.demo\",\"state\":\"idle\",\"boot\":43}"));
  assert(call("media/notice","{\"source\":\"pc.demo\",\"state\":\"buffering\",\"message\":\"正在连接电台，请稍候\"}"));
  check_resources("idle",false);
  assert(!strcmp(field("state"),"buffering")&&!field("sessionId")[0]&&!field("resourceSource")[0]&&!field("resourceSessionId")[0]);
  assert(cJSON_IsNull(cJSON_GetObjectItemCaseSensitive(payload(),"preparingOwner")));
  pet_p4_media_visibility("",false,4151);
  assert(!call("media/notice","{\"source\":\"pc.demo\",\"state\":\"buffering\"}"));
  check_resources("idle",false);assert(!strcmp(field("state"),"idle"));
  pet_p4_media_visibility("pc.demo",true,4152);
  assert(!call("media/notice",scoped_notice));
  assert(!pet_p4_media_install_pending());
  assert(pet_p4_media_install_hold(false));
  assert(pet_p4_media_install_pending());
  assert(!call("media/begin",begin)&&!active);
  assert(pet_p4_media_install_hold(true));
  clock_us+=16000000;
  assert(!call("media/begin",begin)&&!active);
  assert(pet_p4_media_install_pending());
  pet_p4_media_install_release();
  assert(!pet_p4_media_install_pending());
  voice=true; check_resources("capture",true);assert(!pet_p4_media_install_hold(false));voice=false;
  conversation=true;check_resources("conversation",true);assert(!pet_p4_media_install_hold(false));conversation=false;
  playback=true;check_resources("playback",true);assert(!pet_p4_media_install_hold(false));playback=false;
  realtime=1;check_resources("unknown",false);assert(!pet_p4_media_install_hold(false));realtime=0;
  reserve_during_wait=true;check_resources("unknown",false);realtime=0;
  assert(!pet_p4_media_install_hold(false));realtime=0;
  assert(!pet_p4_media_install_hold(true));realtime=0;reserve_during_wait=false;
  starting=true;check_resources("unknown",false);assert(!pet_p4_media_install_hold(false));starting=false;
  buffered_ms=1;check_resources("unknown",false);assert(!pet_p4_media_install_hold(false));buffered_ms=0;
  assert(pet_p4_media_install_hold(false));
  clock_us+=15000000; // interrupted upload no longer owns the speaker
  assert(call("media/begin",begin));
  check_resources("music",true);
  assert(!strcmp(field("resourceSessionId"),"music-new")&&!strcmp(field("resourceSource"),"audio.player"));
  assert(!pet_p4_media_install_hold(true));
  assert(call("media/control","{\"operation\":\"pause\"}"));
  check_resources("music",true);assert(!pet_p4_media_install_hold(false));
  assert(call("media/stop","{}"));
  check_resources("idle",false);
  assert(!field("sessionId")[0]&&!field("resourceSessionId")[0]&&!field("resourceSource")[0]);
  pet_p4_media_visibility("",false,4200);
  pet_p4_media_install_release();clock_us=1000000;buffered_ms=200;
  busy=true;assert(!call("media/begin",begin));assert(!active);busy=false;assert(call("media/begin",begin));
  assert(!call("media/lyrics","{\"sessionId\":\"music-old\",\"start\":0,\"total\":0,\"lines\":[]}"));
  assert(!call("media/lyrics","{\"sessionId\":\"music-new\",\"start\":0,\"total\":2,\"lines\":[{\"atMs\":5000,\"text\":\"bad\"},{\"atMs\":2000,\"text\":\"bad\"}]}"));
  assert(call("media/lyrics","{\"sessionId\":\"music-new\",\"start\":0,\"total\":2,\"lines\":[{\"atMs\":1000,\"text\":\"测试第一句\"}]}"));
  pet_p4_media_view(&view);assert(!view.lyrics_ready);
  assert(!call("media/lyrics","{\"sessionId\":\"music-new\",\"start\":0,\"total\":2,\"lines\":[{\"atMs\":2000,\"text\":\"重复块\"}]}"));
  assert(call("media/lyrics","{\"sessionId\":\"music-new\",\"start\":1,\"total\":2,\"lines\":[{\"atMs\":2000,\"text\":\"测试第二句\"}]}"));
  assert(pet_p4_media_action("media.lyrics"));played=1500*96;pet_p4_media_view(&view);
  assert(view.page==2&&view.lyric_index==0&&!strcmp(view.lyric_lines[2],"测试第一句"));
  played=2500*96;pet_p4_media_view(&view);assert(view.lyric_index==1&&!strcmp(view.lyric_lines[2],"测试第二句"));
  paused=true;pet_p4_media_view(&view);assert(view.lyric_index==1);paused=false;
  played=500*96;pet_p4_media_view(&view);assert(view.lyric_index==-1);
  assert(pet_p4_media_action("media.lyrics"));pet_p4_media_view(&view);assert(view.page==0);
  assert(pet_p4_media_action("media.lyrics"));assert(call("media/begin",begin));pet_p4_media_view(&view);
  assert(view.page==2&&!view.lyrics_ready&&view.lyric_index==-1&&!view.lyric_lines[2][0]);
  assert(call("media/lyrics","{\"sessionId\":\"music-new\",\"start\":0,\"total\":0,\"lines\":[]}"));
  pet_p4_media_view(&view);assert(view.lyrics_ready&&!view.lyric_lines[2][0]);
  assert(!call("media/chunk","{\"sessionId\":\"music-old\",\"seq\":0,\"data\":\"AAAoAAEA\"}"));
  assert(call("media/chunk","{\"sessionId\":\"music-new\",\"seq\":0,\"data\":\"AAAoAAEA\"}"));
  assert(!call("media/chunk","{\"sessionId\":\"music-new\",\"seq\":0,\"data\":\"AAAoAAEA\"}"));assert(played==2);
  // An occupied reply slot cannot consume a chunk or replace its bytes.
  cJSON *occupied_request=cJSON_Parse("{\"sessionId\":\"music-new\",\"seq\":1,\"data\":\"AAAoAAEA\"}");
  pet_p4_query_reply_t occupied={.line=(char*)"existing"};unsigned prior_sends=sends;
  assert(!pet_p4_media_handle_with_reply("media/chunk",occupied_request,sent,NULL,&occupied));
  assert(played==2&&sends==prior_sends&&!strcmp(occupied.line,"existing"));cJSON_Delete(occupied_request);
  // Long request identity is kept in full, without a fixed ACK buffer.
  char long_chunk[8192],identity[4096];memset(identity,'x',sizeof(identity)-1);identity[sizeof(identity)-1]=0;
  snprintf(long_chunk,sizeof(long_chunk),"{\"requestId\":\"%s\",\"sessionId\":\"music-new\",\"seq\":1,\"data\":\"AAAoAAEA\"}",identity);
  assert(call("media/chunk",long_chunk));assert(!strcmp(field("requestId"),identity)&&played==4);
  assert(call("media/stop","{\"sessionId\":\"music-old\"}"));assert(active);
  assert(call("media/control","{\"operation\":\"pause\"}"));assert(paused&&!strcmp(field("state"),"paused"));
  assert(call("media/control","{\"operation\":\"resume\"}"));assert(!paused);
  assert(!call("media/end","{\"sessionId\":\"music-old\"}"));assert(!ended);
  assert(call("media/end","{\"sessionId\":\"music-new\"}"));assert(ended&&!strcmp(field("state"),"ended"));
  check_resources("music",true);assert(!pet_p4_media_install_hold(false));
  // Back on the pet home page stops locally, preserves the queue and notifies PC.
  assert(call("media/begin",begin));
  assert(pet_p4_media_action("media.lyrics"));assert(active);
  pet_p4_media_stop_background(sent,NULL);assert(!active);
  assert(!strcmp(field("operation"),"stop"));
  pet_p4_media_view(&view);assert(!strcmp(view.status,"idle")&&view.position_ms==0&&view.count==1);
  pet_p4_media_stop_background(sent,NULL);assert(!active);
  assert(!call("media/chunk","{\"sessionId\":\"music-new\",\"seq\":0,\"data\":\"AAAoAAEA\"}"));
  assert(!call("media/query","{\"sessionId\":\"music-new\"}"));
  // Pending preparation also emits a cancellation, without touching voice audio.
  unsigned int music_flushes=flushes;
  pet_p4_media_stop_background(sent,NULL);
  assert(flushes==music_flushes);
  assert(!strcmp(field("operation"),"stop"));
  assert(call("media/begin",begin));
  assert(call("media/control","{\"operation\":\"pause\"}"));
  pet_p4_media_stop_background(sent,NULL);assert(!active);
  pet_p4_media_visibility("audio.player",true,5000);
  assert(call("media/begin",begin));
  pet_p4_media_visibility("audio.player",true,5001);
  assert(active);
  unsigned stops_before_exit=component_stops;
  pet_p4_media_visibility("",false,5002);
  assert(!active&&component_stops==stops_before_exit+1);
  assert(!strcmp(field("source"),"audio.player"));
  assert(!call("media/chunk","{\"sessionId\":\"music-new\",\"seq\":0,\"data\":\"AAAoAAEA\"}"));
  unsigned sends_after_exit=sends;
  pet_p4_media_visibility("",false,5003);
  assert(sends==sends_after_exit);

  // A PC host cannot start a delayed stream for a view that closed.
  cJSON *app_begin=cJSON_Parse(begin);cJSON_AddStringToObject(app_begin,"source","app.test");
  char *app_begin_json=cJSON_PrintUnformatted(app_begin);cJSON_Delete(app_begin);
  assert(!call("media/begin",app_begin_json));
  pet_p4_media_visibility("app.test",true,5004);
#if PET_P4_SYSTEM_WIFI
  // A wireless request never steals the persistent USB status callback.
  unsigned before_lan=sends;
  cJSON *p=cJSON_Parse(app_begin_json);
  assert(!pet_p4_media_lan("media/begin",p,"app.test","old",false));
  cJSON *ack=pet_p4_media_lan("media/begin",p,"app.test","a-1",false);
  assert(ack && cJSON_IsTrue(cJSON_GetObjectItem(ack,"ok")));cJSON_Delete(ack);cJSON_Delete(p);
  p=cJSON_Parse("{\"sessionId\":\"music-new\",\"seq\":0,\"data\":\"AAAoAAEA\"}");
  ack=pet_p4_media_lan("media/chunk",p,"app.test","a-1",false);
  assert(ack && cJSON_IsTrue(cJSON_GetObjectItem(ack,"ok")) && cJSON_GetObjectItem(ack,"nextSeq")->valueint==1);cJSON_Delete(ack);
  ack=pet_p4_media_lan("media/chunk",p,"app.test","a-1",false);
  assert(ack && cJSON_IsFalse(cJSON_GetObjectItem(ack,"ok")));cJSON_Delete(ack);
  strcpy(current_owner,"music-successor");
  cJSON_ReplaceItemInObject(p,"seq",cJSON_CreateNumber(1));
  ack=pet_p4_media_lan("media/chunk",p,"app.test","a-1",false);
  assert(ack && cJSON_IsFalse(cJSON_GetObjectItem(ack,"ok")));cJSON_Delete(ack);
  ack=pet_p4_media_lan("media/stop",p,"app.test","a-1",true);
  assert(ack && active && !strcmp(current_owner,"music-successor"));cJSON_Delete(ack);cJSON_Delete(p);
  assert(before_lan==sends);
  pet_p4_audio_stream_flush();
#endif
  assert(call("media/begin",app_begin_json));
  pet_p4_media_visibility("",false,5005);
  assert(!active&&!call("media/begin",app_begin_json));
  cJSON_free(app_begin_json);

  // A later owner must not be flushed when a previous component exits.
  pet_p4_media_visibility("pc.other",true,5006);
  assert(call("media/begin",begin));
  pet_p4_media_visibility("",false,5007);
  assert(active);
  cJSON *stream_begin=cJSON_Parse(begin);cJSON_AddStringToObject(stream_begin,"source","pc.test");
  char *stream_json=cJSON_PrintUnformatted(stream_begin);cJSON_Delete(stream_begin);
  pet_p4_media_visibility("pc.test",true,5008);
  assert(call("media/begin",stream_json));cJSON_free(stream_json);
  stops_before_exit=component_stops;
  pet_p4_media_visibility("pc.test",false,5009);
  assert(!active&&component_stops==stops_before_exit+1);
  assert(!call("media/query","{\"sessionId\":\"music-new\"}"));
  assert(call("media/begin",begin));clock_us=9000000;
  assert(call("media/library","{\"queue\":[],\"keys\":[]}"));pet_p4_media_tick(9000);assert(!active);
  pet_p4_media_view(&view);assert(!strcmp(view.status,"error"));
  assert(!pet_p4_media_action("media.shell"));
  assert(pet_p4_media_live_action("pc.first","media.queue"));assert(!strcmp(field("source"),"pc.first"));assert(!strcmp(field("operation"),"sync"));
  assert(call("media/library","{\"source\":\"pc.first\",\"queue\":[\"One\",\"Two\"],\"keys\":[\"1\",\"2\"],\"volume\":20}"));
  assert(pet_p4_media_live_action("pc.first","media.down"));assert(pet_p4_media_live_action("pc.first","media.select"));assert(!strcmp(field("key"),"2"));
  assert(pet_p4_media_live_action("pc.first","media.toggle"));assert(!strcmp(field("operation"),"select"));assert(!strcmp(field("key"),"2"));
  assert(pet_p4_media_live_action("pc.first","media.down"));pet_p4_media_view(&view);assert(view.selected==0);
  assert(pet_p4_media_live_action("pc.first","media.up"));pet_p4_media_view(&view);assert(view.selected==1);
  assert(pet_p4_media_live_action("pc.first","media.queue"));pet_p4_media_view(&view);assert(view.page==0);
  assert(pet_p4_media_live_action("pc.first","media.toggle"));assert(!strcmp(field("operation"),"toggle"));
  assert(pet_p4_media_live_action("pc.first","media.next"));assert(!strcmp(field("operation"),"next"));
  assert(pet_p4_media_live_action("pc.first","media.previous"));assert(!strcmp(field("operation"),"previous"));
  assert(!pet_p4_media_live_action("pc.first","media.lyrics"));
  // Touch must use the exact queue generation and identity. Stale/upstream
  // replacement lists and out-of-range slider values cannot trigger commands.
  pet_p4_media_view(&view);uint32_t revision=view.queue_revision;
  assert(!pet_p4_media_touch("pc.foreign",-1,50,revision,10000));
  assert(!pet_p4_media_touch("pc.first",-1,101,revision,10000));
  assert(pet_p4_media_touch("pc.first",-1,55,revision,10000));
  assert(!strcmp(field("operation"),"volume"));
  assert(cJSON_GetObjectItemCaseSensitive(payload(),"volume")->valueint==55);
  assert(pet_p4_media_live_action("pc.first","media.queue"));
  assert(!pet_p4_media_touch("pc.first",2,-1,revision,11000));
  assert(pet_p4_media_touch("pc.first",0,-1,revision,11000));
  assert(!strcmp(field("key"),"1"));
  assert(pet_p4_media_live_action("pc.first","media.queue"));
  assert(!pet_p4_media_touch("pc.first",1,-1,revision,11100));
  assert(pet_p4_media_touch("pc.first",1,-1,revision,11400));
  assert(!strcmp(field("key"),"2"));
  assert(call("media/library","{\"source\":\"pc.first\",\"queue\":[\"Changed\"],\"keys\":[\"new\"]}"));
  assert(pet_p4_media_live_action("pc.first","media.queue"));
  assert(!pet_p4_media_touch("pc.first",0,-1,revision,12000));
  // All 128 real queue identities remain reachable, including wrap across pages.
  assert(pet_p4_media_live_action("pc.navigation","media.queue"));
  cJSON *catalog=cJSON_CreateObject(),*titles=cJSON_AddArrayToObject(catalog,"queue"),*keys=cJSON_AddArrayToObject(catalog,"keys");
  cJSON_AddStringToObject(catalog,"source","pc.navigation");
  for(int i=0;i<128;i++){char item[8];snprintf(item,sizeof(item),"%d",i);cJSON_AddItemToArray(titles,cJSON_CreateString(item));cJSON_AddItemToArray(keys,cJSON_CreateString(item));}
  char *catalog_json=cJSON_PrintUnformatted(catalog);assert(call("media/library",catalog_json));cJSON_free(catalog_json);cJSON_Delete(catalog);
  for(int i=0;i<128;i++){pet_p4_media_view(&view);assert(view.selected==i);assert(pet_p4_media_live_action("pc.navigation","media.select"));char key[8];snprintf(key,sizeof(key),"%d",i);assert(!strcmp(field("key"),key));assert(pet_p4_media_live_action("pc.navigation","media.down"));}
  pet_p4_media_view(&view);assert(view.selected==0);assert(pet_p4_media_live_action("pc.navigation","media.up"));pet_p4_media_view(&view);assert(view.selected==127);
  assert(pet_p4_media_live_action("pc.second","media.toggle"));assert(!strcmp(field("source"),"pc.second"));
  pet_p4_media_view(&view);assert(view.count==0); // no prior component's queue leaks
  assert(call("media/notice","{\"source\":\"pc.second\",\"state\":\"error\",\"message\":\"请先在 PC 启用\"}"));
  pet_p4_media_view(&view);assert(!strcmp(view.status,"error")&&!strcmp(view.message,"请先在 PC 启用"));
  assert(!call("media/notice","{\"source\":\"pc.first\",\"state\":\"error\",\"message\":\"stale\"}"));
  assert(!call("media/notice","{\"source\":\"pc.second\",\"state\":\"playing\",\"message\":\"fake\"}"));
  assert(call("media/begin",begin));
  assert(!call("media/library","{\"source\":\"pc.second\",\"queue\":[],\"keys\":[]}"));
  assert(!call("media/notice","{\"source\":\"pc.second\",\"state\":\"error\",\"message\":\"foreign\"}"));
  cJSON *owned=cJSON_Parse(begin);cJSON_AddStringToObject(owned,"source","pc.second");
  char *owned_json=cJSON_PrintUnformatted(owned);assert(call("media/begin",owned_json));cJSON_free(owned_json);cJSON_Delete(owned);
  assert(call("media/library","{\"source\":\"pc.second\",\"queue\":[],\"keys\":[]}"));
  music_flushes=flushes;
  assert(call("media/notice","{\"source\":\"pc.second\",\"state\":\"error\",\"message\":\"not allowed to interrupt\"}"));
  pet_p4_media_view(&view);assert(active&&flushes==music_flushes&&!strcmp(view.status,"playing"));
  clock_us+=6000000;pet_p4_media_tick(clock_us/1000);assert(!active); // notices do not renew audio lease
#if PET_P4_SYSTEM_WIFI
  pet_p4_media_authorize_live("other",PET_RADIO_SOURCE,true,true);
  assert(!submitted);
  pet_p4_media_authorize_live("city-radio","pc.other",true,true);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,8000);
  assert(!cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")&&!submitted);
  pet_p4_media_visibility("",false,8010);
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,8020);
  assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")));
  pet_p4_media_view(&view);
  assert(view.count==2&&!strcmp(view.title,"Local A")&&!strcmp(view.status,"buffering"));
  uint32_t first=submitted;
  buffered_ms=0;
  check_resources("preparing",false);
  cJSON *preparing=cJSON_GetObjectItemCaseSensitive(payload(),"preparingOwner");
  assert(!field("sessionId")[0]&&!field("resourceSessionId")[0]&&!strcmp(field("resourceSource"),PET_RADIO_SOURCE));
  assert(cJSON_GetObjectItemCaseSensitive(preparing,"generation")->valuedouble==first);
  assert(!strcmp(cJSON_GetObjectItemCaseSensitive(preparing,"bootId")->valuestring,pet_p4_boot_identity()));
  assert(!strcmp(cJSON_GetObjectItemCaseSensitive(preparing,"source")->valuestring,PET_RADIO_SOURCE));
  assert(strlen(cJSON_GetObjectItemCaseSensitive(preparing,"instance")->valuestring)==17);
  assert(!pet_p4_media_install_hold(false));
  buffered_ms=200;
  int16_t pcm[]={-1000,500,300};
  assert(pet_p4_media_radio_current(first));
  assert(pet_p4_media_radio_write(first,pcm,3)==PET_RADIO_WRITTEN);
  check_resources("music",true);
  assert(!field("sessionId")[0]&&field("resourceSessionId")[0]&&!strcmp(field("resourceSource"),PET_RADIO_SOURCE));
  buffered_ms=395;
  assert(pet_p4_media_radio_write(first,pcm,3)==PET_RADIO_WRITTEN); // reach the 400 ms start threshold
  buffered_ms=600;
  assert(pet_p4_media_radio_write(first,pcm,3)==PET_RADIO_BACKPRESSURE);
  buffered_ms=200;
  clock_us+=6000000;pet_p4_media_tick(clock_us/1000);assert(active);
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
  assert(!active&&!pet_p4_media_radio_current(first));
  pet_p4_media_view(&view);assert(!strcmp(view.status,"paused"));
  buffered_ms=0;check_resources("idle",false);
  assert(!field("resourceSessionId")[0]&&!field("resourceSource")[0]);
  assert(pet_p4_media_install_hold(true));
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
  assert(submitted==first&&!active&&pet_p4_media_radio_write(first,pcm,3)==PET_RADIO_CANCELLED);
  pet_p4_media_install_release();buffered_ms=200;
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
  uint32_t resumed=submitted;
  assert(resumed!=first&&pet_p4_media_radio_current(resumed));
  assert(pet_p4_media_radio_write(first,pcm,3)==PET_RADIO_CANCELLED);
  assert(pet_p4_media_radio_write(resumed,pcm,3)==PET_RADIO_WRITTEN);
  voice=true;strcpy(current_owner,"voice-current");music_flushes=flushes;
  assert(pet_p4_media_radio_write(resumed,pcm,3)==PET_RADIO_CANCELLED);
  assert(flushes==music_flushes&&voice); // A stale radio producer cannot flush voice.
  active=false;voice=false;
  pet_p4_media_view(&view);assert(!strcmp(view.status,"interrupted"));
  assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"HLS\"],\"keys\":[\"cr-hls\"]}"));
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.queue"));
  pet_p4_media_view(&view);assert(view.count==3);
  assert(pet_p4_media_touch(PET_RADIO_SOURCE,0,-1,view.queue_revision,10000));
  assert(!strcmp(field("operation"),"select")&&!strcmp(field("key"),"cr-hls"));
  // An unsupported station requested from the PC cannot strand local controls.
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  uint32_t before_next=submitted;
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.next"));
  assert(submitted!=before_next&&pet_p4_media_radio_current(submitted));
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,10100);
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
  uint32_t current=submitted;
  assert(pet_p4_media_radio_current(current));
  pet_p4_media_radio_finished(resumed,PET_RADIO_SOURCE_FAILED);
  assert(pet_p4_media_radio_current(current)); // A stale failure cannot stop a new stream.
  pet_p4_media_radio_finished(current,PET_RADIO_FORMAT_UNSUPPORTED);
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
  assert(!strcmp(field("operation"),"select")&&!strcmp(field("key"),"cr-a"));
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  online=false;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,10500);
  assert(!cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")&&submitted==current);
  online=true;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  assert(submitted!=current && pet_p4_media_radio_current(submitted));
  assert(pet_p4_media_radio_write(submitted,pcm,3)==PET_RADIO_WRITTEN);
  played=96000;
  pet_p4_media_radio_finished(submitted,PET_RADIO_COMPLETE);
  assert(ended && active);
  active=false; // Codec has drained the final samples.
  pet_p4_media_view(&view);
  assert(!strcmp(view.status,"ended") && view.position_ms==1000 && view.duration_ms==1000);
  assert(!pet_p4_media_radio_current(submitted));

  // Offline HLS selection has no local decoder. Reconnecting the PC must
  // let an explicit play reach that exact station instead of swallowing it.
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"HLS\"],\"keys\":[\"cr-hls\"]}"));
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.queue"));
  pet_p4_media_view(&view);
  assert(pet_p4_media_touch(PET_RADIO_SOURCE,0,-1,view.queue_revision,20000));
  unsigned before_hls=sends;
  uint32_t before_hls_submit=submitted;
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
  assert(sends==before_hls && submitted==before_hls_submit); // no PC, no decoder
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
  assert(sends==before_hls && submitted==before_hls_submit); // reconnect is not consent
  assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
  assert(sends==before_hls+1);
  assert(!strcmp(field("operation"),"select")&&!strcmp(field("key"),"cr-hls"));
  assert(submitted==before_hls_submit); // never pass HLS into the local MP3 decoder
  pet_p4_media_authorize_live(NULL,NULL,false,false);

  // Fresh entry may hand off pre-PCM format or transport failures to PC.
  // Non-fallback errors (OOM), user stop, post-PCM, voice active, and no PC must not.
  for (int scenario=0; scenario<6; ++scenario) {
    pet_p4_media_authorize_live(NULL,NULL,false,false);
    pet_p4_media_visibility("",false,30000+scenario*10000);
    active=false;voice=false;online=true;
    assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"Local A\"],\"keys\":[\"cr-a\"]}"));
    pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,scenario!=5);
    uint32_t attempt=submitted;
    pet_p4_media_visibility(PET_RADIO_SOURCE,true,30010+scenario*10000);
    assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")));
    int entry_epoch=cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint;
    if(scenario==3)assert(pet_p4_media_radio_write(attempt,pcm,3)==PET_RADIO_WRITTEN);
    if(scenario==4)voice=true;
    pet_p4_media_radio_finished(attempt,scenario==1?PET_RADIO_OUT_OF_MEMORY:PET_RADIO_FORMAT_UNSUPPORTED);
    pet_p4_media_view(&view);assert(!strcmp(view.status,"error"));
    assert(call("media/notice","{\"source\":\"pc.city-radio\",\"state\":\"idle\",\"message\":\"catalog ready\"}"));
    pet_p4_media_view(&view);assert(!strcmp(view.status,"error")&&strcmp(view.message,"catalog ready"));
    if(scenario==2)pet_p4_media_stop_background(sent,NULL);
    pet_p4_media_visibility(PET_RADIO_SOURCE,true,33010+scenario*10000);
    if(scenario==0){
      assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")));
      assert(!strcmp(field("fallback"),"format_unsupported")&&!strcmp(field("key"),"cr-a"));
      assert(cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint>entry_epoch);
      int fallback_epoch=cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint;
      pet_p4_media_visibility(PET_RADIO_SOURCE,true,36010);
      assert(cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint==fallback_epoch);
      // Disconnect retires the handoff; reconnect is not a new entry.
      pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
      pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
      pet_p4_media_visibility(PET_RADIO_SOURCE,true,39010);
      assert(!cJSON_GetObjectItemCaseSensitive(payload(),"fallback"));
      assert(cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint==fallback_epoch);
    }else{
      assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")));
      assert(!cJSON_GetObjectItemCaseSensitive(payload(),"fallback"));
      assert(cJSON_GetObjectItemCaseSensitive(payload(),"epoch")->valueint==entry_epoch);
    }
    assert(submitted==attempt); // No background restart of the local decoder.
  }
  // Pre-PCM connect/source failures hand off via "device_failed" when PC is paired (including pure Wi-Fi).
  {
    voice=false;active=false;online=true;
    pet_p4_media_authorize_live(NULL,NULL,false,false);
    pet_p4_media_visibility("",false,92000);
    clock_us=92000000LL;
    pet_p4_media_set_links(false,true);
    pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
    uint32_t attempt=submitted;
    assert(pet_p4_media_radio_has_pc_fallback(attempt));
    // Pre-PCM stall with PC ready fails fast instead of reconnecting in a buffering loop.
    assert(!pet_p4_media_radio_reconnecting(attempt));
    pet_p4_media_visibility(PET_RADIO_SOURCE,true,92010);
    cJSON *p1=pet_p4_media_radio_poll(11,1);
    assert(p1);
    int e1=cJSON_GetObjectItemCaseSensitive(cJSON_GetObjectItemCaseSensitive(p1,"event"),"epoch")->valueint;
    cJSON_Delete(p1);
    pet_p4_media_radio_finished(attempt,PET_RADIO_CONNECT_FAILED);
    // Wi-Fi poll immediately promotes fallback epoch without waiting for USB heartbeat.
    cJSON *p2=pet_p4_media_radio_poll(11,1);
    assert(p2);
    cJSON *ev2=cJSON_GetObjectItemCaseSensitive(p2,"event");
    assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(ev2,"deviceDirect")));
    assert(!strcmp(cJSON_GetObjectItemCaseSensitive(ev2,"fallback")->valuestring,"device_failed"));
    assert(!strcmp(cJSON_GetObjectItemCaseSensitive(ev2,"key")->valuestring,"cr-a"));
    assert(cJSON_GetObjectItemCaseSensitive(ev2,"epoch")->valueint>e1);
    cJSON_Delete(p2);
    // Explicit toggle after pre-PCM failure also forwards select to PC.
    assert(pet_p4_media_live_action(PET_RADIO_SOURCE,"media.toggle"));
    cJSON *p3=pet_p4_media_radio_poll(11,1);
    cJSON *ev3=cJSON_GetObjectItemCaseSensitive(p3,"event");
    assert(!strcmp(cJSON_GetObjectItemCaseSensitive(ev3,"operation")->valuestring,"select"));
    assert(!strcmp(cJSON_GetObjectItemCaseSensitive(ev3,"key")->valuestring,"cr-a"));
    cJSON_Delete(p3);
    pet_p4_media_set_links(true,false);
    // Standalone Wi-Fi (no PC): pre-PCM connect failure rotates through distinct presets.
    pet_p4_media_authorize_live(NULL,NULL,false,false);
    pet_p4_media_visibility("",false,95000);
    clock_us=100000000LL; // expire media_listener
    pet_p4_media_set_links(false,false);
    pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
    uint32_t try1=submitted;
    pet_p4_media_radio_finished(try1,PET_RADIO_CONNECT_FAILED);
    uint32_t try2=submitted;
    assert(try2==try1+1);
    pet_p4_media_view(&view);assert(!strcmp(view.title,"Local B")&&!strcmp(view.status,"buffering"));
    pet_p4_media_radio_finished(try2,PET_RADIO_RESPONSE_FAILED);
    assert(submitted==try2); // no 3rd preset in 2-station fixture; stops cleanly without repeating cr-a
    pet_p4_media_view(&view);assert(!strcmp(view.status,"error"));
    pet_p4_media_set_links(true,false);
  }
  voice=false;active=false;
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,100000);
  assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"HLS\"],\"keys\":[\"cr-hls\"]}"));
  uint32_t no_local=submitted;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,100010);
  assert(submitted==no_local && cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")));
  assert(!strcmp(field("fallback"),"format_unsupported")&&!strcmp(field("key"),"cr-hls"));
  cJSON *handoff_begin=cJSON_Parse(begin);
  cJSON_AddStringToObject(handoff_begin,"source",PET_RADIO_SOURCE);
  char *handoff_json=cJSON_PrintUnformatted(handoff_begin);
  busy=true;assert(!call("media/begin",handoff_json));busy=false;
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,103010);
  assert(cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect")));
  assert(call("media/begin",handoff_json));cJSON_free(handoff_json);cJSON_Delete(handoff_begin);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,106010);
  assert(!cJSON_GetObjectItemCaseSensitive(payload(),"deviceDirect"));
  assert(!cJSON_GetObjectItemCaseSensitive(payload(),"fallback"));
  pet_p4_media_stop_background(sent,NULL);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,109010);
  assert(!cJSON_GetObjectItemCaseSensitive(payload(),"fallback"));
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,true);
  assert(submitted==no_local && !active);
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,109500);

  // Wireless-only City Radio (USB unplugged: pc_connected=false, media_listener()=true)
  // must keep PC-relayed playback alive across UI frames and active chunks, and only
  // fall back to local radio once the wireless listener genuinely times out.
  clock_us=120000000LL;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,120000);
  cJSON *poll=pet_p4_media_radio_poll(7,9);
  assert(poll && cJSON_IsTrue(cJSON_GetObjectItem(poll,"ok")));
  char wifi_inst[32];
  snprintf(wifi_inst,sizeof(wifi_inst),"%s",cJSON_GetObjectItem(poll,"instance")->valuestring);
  cJSON_Delete(poll);
  cJSON *wifi_begin=cJSON_Parse(begin);
  cJSON_AddStringToObject(wifi_begin,"source",PET_RADIO_SOURCE);
  ack=pet_p4_media_lan("media/begin",wifi_begin,PET_RADIO_SOURCE,wifi_inst,false);
  assert(ack && cJSON_IsTrue(cJSON_GetObjectItem(ack,"ok")));cJSON_Delete(ack);cJSON_Delete(wifi_begin);
  assert(active);
  // Next UI frame with USB disconnected (pc_connected=false) must NOT flush the Wi-Fi stream.
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  assert(active);
  p=cJSON_Parse("{\"sessionId\":\"music-new\",\"seq\":0,\"data\":\"AAAoAAEA\"}");
  ack=pet_p4_media_lan("media/chunk",p,PET_RADIO_SOURCE,wifi_inst,false);
  assert(ack && cJSON_IsTrue(cJSON_GetObjectItem(ack,"ok")) && cJSON_GetObjectItem(ack,"nextSeq")->valueint==1);cJSON_Delete(ack);
  // Active chunks refresh the wireless listener lease even if media/poll is delayed past 3.5 s.
  clock_us+=2000000LL;
  cJSON_ReplaceItemInObject(p,"seq",cJSON_CreateNumber(1));
  ack=pet_p4_media_lan("media/chunk",p,PET_RADIO_SOURCE,wifi_inst,false);
  assert(ack && cJSON_IsTrue(cJSON_GetObjectItem(ack,"ok")) && cJSON_GetObjectItem(ack,"nextSeq")->valueint==2);cJSON_Delete(ack);
  clock_us+=2000000LL;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  assert(active);
  // After 3.5 s with neither poll nor chunk, the wireless stream is flushed and local radio resumes.
  clock_us+=4000000LL;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  assert(!active);
  buffered_ms=0;
  // An in-flight chunk after session was cleared returns a typed stopped-state JSON proof (not NULL).
  cJSON_ReplaceItemInObject(p,"seq",cJSON_CreateNumber(2));
  ack=pet_p4_media_lan("media/chunk",p,PET_RADIO_SOURCE,wifi_inst,false);
  assert(ack && cJSON_IsFalse(cJSON_GetObjectItem(ack,"ok")) &&
         !strcmp(cJSON_GetObjectItem(ack,"sessionId")->valuestring,"") &&
         cJSON_GetObjectItem(ack,"bufferedMs")->valueint==0);
  cJSON_Delete(ack);
  buffered_ms=200;
  cJSON_Delete(p);
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,129000);

  cJSON *playlist=cJSON_Parse("[{\"title\":\"Station\",\"url\":\"https://AUDIO.example/radio\",\"live\":true},"
                              "{\"title\":\"Track\",\"url\":\"https://audio.example/track.wav\"}]");
  assert(pet_p4_media_wifi_playlist_valid(playlist));
  cJSON *bad=cJSON_Parse("[{\"title\":\"Bad\",\"url\":\"https://user@audio.example/radio\"}]");
  assert(!pet_p4_media_wifi_playlist_valid(bad));cJSON_Delete(bad);
  bad=cJSON_Parse("[{\"title\":\"One\",\"title\":\"Two\",\"url\":\"https://audio.example/radio\"}]");
  assert(!pet_p4_media_wifi_playlist_valid(bad));cJSON_Delete(bad);
  online=false;
  uint32_t prior=submitted;
  pet_p4_media_authorize_live_playlist_revision("music-a",PET_P4_MEDIA_WIFI_SOURCE,true,true,8,playlist);
  pet_p4_media_view(&view);revision=view.queue_revision;
  assert(submitted==prior && view.count==2 && !strcmp(view.title,"Station"));
  assert(pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.toggle"));
  assert(submitted==prior);
  online=true;
  pet_p4_media_authorize_live_playlist_revision("music-a",PET_P4_MEDIA_WIFI_SOURCE,true,true,8,NULL);
  assert(pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.toggle"));
  assert(submitted!=prior && submitted_live && !strcmp(submitted_endpoint.host,"audio.example"));
  assert(!strcmp(submitted_endpoint.path,"/radio"));
  assert(pet_p4_media_radio_write(submitted,pcm,3)==PET_RADIO_WRITTEN);
  online=false;
  pet_p4_media_tick(clock_us/1000);
  assert(pet_p4_media_radio_reconnecting(submitted) && !active);
  pet_p4_media_view(&view);
  assert(!strcmp(view.status,"buffering") && view.queue_revision==revision);
  assert(pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.toggle"));
  assert(!pet_p4_media_radio_current(submitted));
  online=true;
  assert(pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.queue"));
  assert(pet_p4_media_touch(PET_P4_MEDIA_WIFI_SOURCE,1,-1,revision,13000));
  assert(!submitted_live && !strcmp(submitted_endpoint.path,"/track.wav"));
  prior=submitted;
  pet_p4_media_authorize_live_playlist_revision("music-b",PET_P4_MEDIA_WIFI_SOURCE,true,true,8,playlist);
  assert(!pet_p4_media_radio_current(prior));
  pet_p4_media_view(&view);
  assert(view.selected==0 && view.queue_revision!=revision);
  assert(!pet_p4_media_touch(PET_P4_MEDIA_WIFI_SOURCE,-1,30,revision,13000));
  assert(pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.toggle"));
  assert(submitted_live && submitted!=prior);
  pet_p4_media_authorize_live_playlist_revision("music-b",PET_P4_MEDIA_WIFI_SOURCE,true,true,9,playlist);
  assert(!pet_p4_media_radio_current(submitted));
  cJSON_Delete(playlist);
  pet_p4_media_authorize_live_playlist_revision("music-b",PET_P4_MEDIA_WIFI_SOURCE,true,true,9,NULL);
  pet_p4_media_visibility(PET_P4_MEDIA_WIFI_SOURCE,true,110000);
  pet_p4_media_view(&view);assert(view.count==2);
  assert(pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.toggle"));
  uint32_t wifi_playing=submitted;
  assert(pet_p4_media_radio_write(wifi_playing,pcm,3)==PET_RADIO_WRITTEN && active);
  stops_before_exit=component_stops;
  pet_p4_media_authorize_live_playlist_revision("music-b",PET_P4_MEDIA_WIFI_SOURCE,false,false,9,NULL);
  pet_p4_media_visibility(PET_P4_MEDIA_WIFI_SOURCE,false,110010);
  assert(!active&&!pet_p4_media_radio_current(wifi_playing));
  assert(pet_p4_media_radio_write(wifi_playing,pcm,3)==PET_RADIO_CANCELLED);
  assert(component_stops==stops_before_exit); // This Wi-Fi stream had no desktop owner.
  assert(!pet_p4_media_live_action(PET_P4_MEDIA_WIFI_SOURCE,"media.toggle"));

  // Bug #4 regressions: BLE-only / stale send_line must not spam UART or hijack
  // City Radio into radio_remote; pure Wi-Fi LAN entering City Radio before the
  // first media/poll must preserve a selected HLS station for PC fallback.
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,130000);
  assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"HLS Only\"],\"keys\":[\"cr-hls\"]}"));
  // Simulate USB unplugged / BLE-only with stale send_line still registered.
  pet_p4_media_set_links(false,false);
  unsigned ble_sends=sends;
  uint32_t ble_submit=submitted;
  pet_p4_media_stop_background(sent,NULL);
  assert(sends==ble_sends); // stop_background must not emit or poison send_line when USB is unplugged
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,130100);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,133100);
  assert(sends==ble_sends); // no 2s UART visibility spam
  assert(submitted!=ble_submit); // falls back locally (BLE cannot relay HLS)
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,134000);
  assert(sends==ble_sends);

  // Pure Wi-Fi LAN (usb=false, lan=true) before first media/poll preserves selected HLS row.
  assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"HLS Only\"],\"keys\":[\"cr-hls\"]}"));
  pet_p4_media_set_links(false,true);
  clock_us=140000000LL; // prior media_poll_us is expired -> media_listener() == false
  unsigned lan_sends=sends;
  uint32_t lan_submit=submitted;
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  pet_p4_media_visibility(PET_RADIO_SOURCE,true,140000);
  assert(sends==lan_sends); // no UART spam on pure Wi-Fi
  assert(submitted==lan_submit); // did NOT overwrite selected HLS station with preset(0)
  pet_p4_media_view(&view);
  assert(view.selected==0 && !strcmp(view.queue[0],"HLS Only"));
  cJSON *first_poll=pet_p4_media_radio_poll(8,10);
  assert(first_poll && cJSON_IsTrue(cJSON_GetObjectItem(first_poll,"ok")));
  const cJSON *ev=cJSON_GetObjectItemCaseSensitive(first_poll,"event");
  assert(ev && !strcmp(cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(ev,"fallback")),"format_unsupported"));
  assert(!strcmp(cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(ev,"key")),"cr-hls"));
  cJSON_Delete(first_poll);
  // Verify cross-CDN offline auto-probe before restoring USB.
  local_count=3;
  pet_p4_media_set_links(false,false);
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,140500);
  assert(call("media/library","{\"source\":\"pc.city-radio\",\"queue\":[\"Local A\",\"Local B\",\"Local C\"],\"keys\":[\"cr-a\",\"cr-b\",\"cr-c\"]}"));
  pet_p4_media_authorize_live("city-radio",PET_RADIO_SOURCE,true,false);
  assert(submitted_station==&local[0]);
  pet_p4_media_radio_finished(submitted,PET_RADIO_CONNECT_FAILED);
  // Must skip cr-b (same XMCDN) and jump straight to cr-c (independent LS_QT CDN).
  assert(submitted_station==&local[2]);
  local_count=2;

  pet_p4_media_set_links(true,false);
  pet_p4_media_authorize_live(NULL,NULL,false,false);
  pet_p4_media_visibility("",false,141000);
#endif
  // Even on Pico (wifi=0), unplugged USB must stop stale send_line visibility spam.
  pet_p4_media_transport(sent,NULL);
  pet_p4_media_set_links(false,false);
  unsigned unplug_sends=sends;
  pet_p4_media_visibility("pc.test",true,150000);
  pet_p4_media_visibility("pc.test",true,153000);
  pet_p4_media_stop_background(sent,NULL);
  pet_p4_media_visibility("",false,154000);
  assert(sends==unplug_sends);
  cJSON_Delete(reply);puts("PASS media stale sessions, seq, queue identities, atomic validation, controls, lease expiry, source-scoped notices");
}
''')
    exe = tmp_path / "media-test"
    results = []
    for deferred in (0, 1):
        subprocess.run(["cc", "-std=c11", "-fsanitize=address,undefined", f"-DTEST_DEFERRED={deferred}", f"-DPET_P4_SYSTEM_WIFI={wifi}", "-Wall", "-Wextra", "-Werror", *([] if wifi else ["-Wno-unused-parameter"]), "-Wno-misleading-indentation", "-Wno-deprecated-declarations", "-include", str(cjson / "cJSON.h"), "-I", str(tmp_path), "-I", str(ROOT / "main"), "-I", str(cjson), str(ROOT / "main/pet_p4_media.c"), str(ROOT / "main/pet_p4_media_codec.c"), str(cjson / "cJSON.c"), str(harness), "-lm", "-o", str(exe)], check=True)
        results.append(subprocess.run([str(exe)], check=True, capture_output=True, text=True, timeout=20).stdout)
    # Every chunk status must match the legacy path byte-for-byte, including
    # failed/stale/duplicate chunks, while the full navigation/lease suite runs.
    assert results[0] == results[1]


def test_renderer_shows_dashboard_state_pill_on_pure_wifi():
    renderer = (ROOT / "main/pet_p4_renderer.c").read_text()
    pill = renderer[renderer.index("bool show_app_state = state"):renderer.index("if (app->state[0] && show_app_state)")]
    assert "pet_p4_state_host_connected(state, now_ms) || state->lan_client_connected" in pill
