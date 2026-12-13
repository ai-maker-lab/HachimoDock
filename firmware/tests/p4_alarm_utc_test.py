"""Production UTC accessor, alarm core, parked cancellation/checkpoint lifecycle."""
from pathlib import Path
import subprocess
ROOT=Path(__file__).resolve().parents[1]

# Legacy adapter tests have no catalog/NVS fixture. The local grant suite
# passes the real included implementation and injects only its storage boundary.
NO_LOCAL_GRANT_PROCESS = r"""
enum { PET_ALARM_COUNT=2 };
static struct { bool pending; } local_job;
static bool local_alarm_foreground(const char *id,unsigned i,pet_cev_alarm_t *a) {
  (void)id;(void)i;(void)a;return true;
}
static unsigned local_alarm_mode(const char *id) { (void)id; return 0; }
static bool local_alarm_offer(const char *id,const char *title,unsigned i,const pet_cev_alarm_t *alarm) {
  (void)id;(void)title;(void)i;(void)alarm;return false;
}
"""
NO_LOCAL_GRANTS = NO_LOCAL_GRANT_PROCESS + r"""
static void local_alarm_cancel_job(const char *id,const char *alarm) { (void)id;(void)alarm; }
"""

def _run_utc_test(tmp_path, extra_prefix='', extra_body='', extra_main='', extra_sources=(),
                  local_grants=False):
    source=(ROOT/'main/pet_p4_miniapp_ext.inc').read_text()
    if not local_grants:
        source=source.replace('#include "pet_p4_local_alarm.inc"', NO_LOCAL_GRANTS)
    from p4_render_trace_test import function
    checkpoint=function((ROOT/'main/pet_p4_miniapp.c').read_text(),'pet_p4_miniapp_checkpoint')
    top=source[source.index('#if PET_P4_CAPABILITY_EXT'):source.index('static int ext_find_int_var')]+'\n#endif\n'
    a=source.index('#if PET_P4_EVENTS\n/* Alarm bookkeeping');process=source[a:source.index('static pet_cext_publish_ticket_t *g_ext_pending_publish',a)]
    a=source.index('#if PET_P4_EVENTS\n/* Storage-owner checkpoint');save=source[a:source.index('#if PET_P4_EVENTS\n#include "pet_p4_miniapp_alarm_boot.inc"',a)]
    main=(ROOT/'main/pet_p4_miniapp.c').read_text();a=main.index('static bool g_wall_valid;');clock=main[a:main.index('static bool g_input_visible;',a)]
    (tmp_path/'freertos').mkdir()
    (tmp_path/'freertos/semphr.h').write_text('''#pragma once
#include <pthread.h>
#include <stdlib.h>
typedef pthread_mutex_t *SemaphoreHandle_t;
static inline SemaphoreHandle_t xSemaphoreCreateMutex(void){SemaphoreHandle_t p=malloc(sizeof(*p));if(p)pthread_mutex_init(p,NULL);return p;}
static inline int xSemaphoreTake(SemaphoreHandle_t p,unsigned t){(void)t;return pthread_mutex_lock(p)==0;}
static inline int xSemaphoreGive(SemaphoreHandle_t p){return pthread_mutex_unlock(p)==0;}
static inline void vSemaphoreDelete(SemaphoreHandle_t p){pthread_mutex_destroy(p);free(p);}
#define pdTRUE 1
#define portMAX_DELAY 0
''')
    harness=r'''
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <pthread.h>
#define PET_P4_EVENTS 1
#include "pet_p4_component_ext.h"
#ifdef __clang__
/* GCC's per-function optimization attribute does not affect host semantics. */
#pragma clang diagnostic ignored "-Wunknown-attributes"
#endif
#define EXT_RAM_BSS_ATTR
#define PET_P4_MINIAPP_ACTION_MAX 48
#define MINIAPP_VAR_INT 1
#define PET_APP_SAVE_BYTES 2304
#define MALLOC_CAP_SPIRAM 1
#define MALLOC_CAP_8BIT 2
typedef pthread_mutex_t portMUX_TYPE;
#define portMUX_INITIALIZER_UNLOCKED PTHREAD_MUTEX_INITIALIZER
#define portENTER_CRITICAL(m) pthread_mutex_lock(m)
#define portEXIT_CRITICAL(m) pthread_mutex_unlock(m)
typedef struct {int type;int32_t int_value;} var_t;
typedef struct {bool active;char widget_id[48];struct{char title[64];}view;pet_cext_runtime_t cext;unsigned var_count,save_version;var_t vars[4];} miniapp_runtime_t;
static miniapp_runtime_t g_runtime;
static pthread_mutex_t model=PTHREAD_MUTEX_INITIALIZER;
static unsigned model_depth,state_depth,dispatches,live_alloc,updates;static bool oom,fail_update;
static char saved[PET_APP_SAVE_BYTES],durable[PET_APP_SAVE_BYTES];
static uint64_t mono;
static int64_t esp_timer_get_time(void){return (int64_t)mono*1000;}
static void miniapp_runtime_lock(void){pthread_mutex_lock(&model);model_depth++;}
static void miniapp_runtime_unlock(void){assert(model_depth);model_depth--;pthread_mutex_unlock(&model);}
static void copy_utf8(char*out,size_t n,const char*s){snprintf(out,n,"%s",s);}
static void *heap_caps_calloc(size_t n,size_t s,int caps){assert(!model_depth&&!state_depth&&caps==3);if(oom)return NULL;void*p=calloc(n,s);if(p)live_alloc++;return p;}
static void heap_caps_free(void*p){assert(!model_depth&&!state_depth);if(p){assert(live_alloc);live_alloc--;}free(p);}
static bool pet_form_source_valid(const char*s){return s&&s[0]=='{';}
static bool pet_app_store_read_cached(const char*id,char*out){assert(!model_depth&&!strncmp(id,"parked",6));strcpy(out,saved);return saved[0];}
static bool pet_app_store_update(const char*id,const char*json){assert(!model_depth&&!strncmp(id,"parked",6));updates++;if(fail_update)return false;assert(strlen(json)<sizeof saved);strcpy(saved,json);return true;}
static bool pet_p4_miniapp_dispatch_action(const char*a,uint64_t now){(void)a;(void)now;dispatches++;return true;}
static bool pet_cmedia_collect_try(void){return true;}
''' +extra_prefix+clock+top+process+save+"\nstatic bool save_app_runtime(void){return miniapp_ext_hidden_checkpoint();}\n"+checkpoint+extra_body+r'''
static void sync_clock(uint64_t utc,int offset,uint64_t now){
 char json[128];snprintf(json,sizeof json,"{\"unixSeconds\":%llu,\"utcOffsetMinutes\":%d}",(unsigned long long)utc,offset);
 cJSON*j=cJSON_Parse(json);assert(j&&pet_p4_miniapp_clock_sync(j,now));cJSON_Delete(j);mono=now;
}
static pet_cev_alarm_set_t configuration(void){pet_cev_alarm_set_t s={0};s.count=1;strcpy(s.items[0].id,"timer");strcpy(s.items[0].action,"ring");strcpy(s.items[0].text,"wake");s.items[0].at_var=0;s.items[0].background=true;return s;}
static void core_deadlines(void){
 pet_cev_clock_snapshot_t c={.valid=true,.utc_ms=1700000000000ULL,.calibration_generation=1},unknown={0};
 pet_cev_alarm_set_t s=configuration();pet_cev_alarms_observe_var_clock(&s,0,60000,100,&c);
 assert(s.items[0].utc_deadline_ms==1700000060000ULL&&!s.items[0].waiting_for_clock);
 char text[PET_CEV_SAVE_TEXT_MAX];assert(pet_cev_alarms_serialize_clock(&s,100,&c,text,sizeof text));assert(strstr(text,":u:v60000"));
 pet_cev_alarm_set_t restored=configuration();assert(pet_cev_alarms_restore_clock(&restored,text,0,&unknown));
 assert(restored.items[0].waiting_for_clock&&!pet_cev_alarms_tick_clock(&restored,900000,&unknown));assert(!pet_cev_alarms_take_pending(&restored));
 c.utc_ms=1700000059999ULL;c.calibration_generation=2;assert(!pet_cev_alarms_tick_clock(&restored,900000,&c));
 c.utc_ms=1700000060000ULL;assert(pet_cev_alarms_tick_clock(&restored,900001,&c)==1);assert(pet_cev_alarms_take_pending(&restored)==1);assert(!pet_cev_alarms_tick_clock(&restored,900002,&c));
 /* Saving already-due before tick preserves pending, but does not deliver until calibrated. */
 assert(pet_cev_alarms_serialize_clock(&s,100,&c,text,sizeof text));assert(strstr(text,":p"));restored=configuration();assert(pet_cev_alarms_restore_clock(&restored,text,0,&unknown));assert(restored.items[0].pending&&!pet_cev_alarms_take_pending(&restored));pet_cev_alarms_tick_clock(&restored,1,&c);assert(pet_cev_alarms_take_pending(&restored)==1);
 /* Bad suffix/duplicate id is transactional, including clock metadata. */
 pet_cev_alarm_set_t kept=restored;assert(!pet_cev_alarms_restore_clock(&restored,"timer:1700000060000:u:v60000;timer:1",0,&unknown));assert(!memcmp(&kept,&restored,sizeof kept));assert(!pet_cev_alarms_restore_clock(&restored,"timer:1:u:u",0,&unknown));assert(!memcmp(&kept,&restored,sizeof kept));
 /* Legacy saves keep a relative duration; new unknown-clock arms wait explicitly. */
 restored=configuration();assert(pet_cev_alarms_restore_clock(&restored,"timer:60000:v60000",0,&unknown));assert(restored.items[0].waiting_for_clock);c.utc_ms=1700001000000ULL;assert(!pet_cev_alarms_tick_clock(&restored,500000,&c));assert(restored.items[0].utc_deadline_ms==c.utc_ms+60000);
 s=configuration();pet_cev_alarms_observe_var_clock(&s,0,60000,0,&unknown);assert(s.items[0].waiting_for_clock);assert(pet_cev_alarms_serialize_clock(&s,999999,&unknown,text,sizeof text)&&strstr(text,":w"));
 pet_cev_alarms_cancel(&s,0);assert(pet_cev_alarms_serialize_clock(&s,0,&unknown,text,sizeof text)&&strstr(text,":c"));restored=configuration();assert(pet_cev_alarms_restore_clock(&restored,text,0,&c));pet_cev_alarms_observe_var_clock(&restored,0,60000,0,&c);assert(!pet_cev_alarms_tick_clock(&restored,999999,&c));
 /* Periodic catch-up remains O(1), preserves its UTC phase and only one pending delivery. */
 s=configuration();s.items[0].at_var=-1;s.items[0].every_ms=60000;pet_cev_alarms_start_clock(&s,0,&c);c.utc_ms+=60000ULL*1000000+5;assert(pet_cev_alarms_tick_clock(&s,1,&c)==1);assert(s.items[0].utc_deadline_ms==c.utc_ms+59995);
}
static void maximum_save_budget(void){
 pet_cev_alarm_set_t s={0};s.count=4;pet_cev_clock_snapshot_t c={0};
 for(unsigned i=0;i<4;i++){pet_cev_alarm_t*a=&s.items[i];snprintf(a->id,sizeof a->id,"alarm_name_%04u",i);a->at_var=(int8_t)i;a->last_var=INT32_MIN;a->armed=true;a->pending=true;a->utc_deadline=true;a->utc_deadline_ms=4103049599000ULL;}
 char text[PET_CEV_SAVE_TEXT_MAX];size_t n=pet_cev_alarms_serialize_clock(&s,0,&c,text,sizeof text);assert(n&&n<256&&n+12<=268);
 for(size_t cap=2;cap<=n;cap++){char tiny[PET_CEV_SAVE_TEXT_MAX];memset(tiny,0xa5,sizeof tiny);assert(!pet_cev_alarms_serialize_clock(&s,0,&c,tiny,cap)&&!tiny[0]);}
 pet_cev_alarm_set_t old=s;assert(!pet_cev_alarms_restore_clock(&s,"alarm_name_0000:18446744073709551616:u",0,&c)&&!memcmp(&s,&old,sizeof s));
}
static void lifecycle(void){
 sync_clock(1700000000,480,1000);pet_cev_clock_snapshot_t c=miniapp_utc_snapshot(2000);assert(c.valid&&c.utc_ms==1700000001000ULL&&c.monotonic_at_sync==1000&&c.calibration_generation==1);assert(local_wall_seconds(2000)==1700028801);
 sync_clock(1700000001,-300,2000);pet_cev_clock_snapshot_t same=miniapp_utc_snapshot(2000);assert(same.utc_ms==c.utc_ms&&same.calibration_generation==2);assert(!miniapp_utc_snapshot(1999).valid);
 ext_alarm_entry_t*e=ext_alarm_entry("parked",true);strcpy(e->title,"Parked");e->alarms=configuration();pet_cev_alarms_observe_var_clock(&e->alarms,0,60000,mono,&same);
 char alarms[PET_CEV_SAVE_TEXT_MAX];assert(pet_cev_alarms_serialize_clock(&e->alarms,mono,&same,alarms,sizeof alarms));
 snprintf(saved,sizeof saved,"{\"version\":1,\"state\":\"ready\",\"vars\":{\"keep\":42},\"alarms\":\"%s\"}",alarms);strcpy(durable,saved);
 oom=true;assert(pet_p4_miniapp_alarm_cancel("parked","timer"));assert(e->dirty&&e->alarms.items[0].cancelled&&!strcmp(saved,durable)&&!live_alloc);oom=false;
 fail_update=true;assert(!miniapp_ext_hidden_checkpoint()&&e->dirty&&!live_alloc);fail_update=false;assert(miniapp_ext_hidden_checkpoint()&&!e->dirty&&!live_alloc);
 cJSON*j=cJSON_Parse(saved);assert(j&&cJSON_GetObjectItemCaseSensitive(cJSON_GetObjectItemCaseSensitive(j,"vars"),"keep")->valueint==42);assert(!strcmp(cJSON_GetObjectItemCaseSensitive(j,"state")->valuestring,"ready"));assert(strstr(cJSON_GetObjectItemCaseSensitive(j,"alarms")->valuestring,":c"));cJSON_Delete(j);
 strcpy(durable,saved); /* existing A/B worker's accepted immutable checkpoint */
 miniapp_runtime_t next={0};next.cext.alarms=configuration();j=cJSON_Parse(durable);assert(miniapp_ext_restore_text(&next,cJSON_GetObjectItemCaseSensitive(j,"alarms")));cJSON_Delete(j);assert(next.cext.alarms.items[0].cancelled);
 pet_p4_miniapp_alarm_policy(true);mono+=1000000;miniapp_ext_process(mono,false);char title[64],notice[PET_CEV_ALARM_TEXT_MAX];assert(!pet_p4_miniapp_alarm_notification(title,notice)&&!dispatches);
 assert(updates==2);
 for(unsigned i=1;i<=6;i++){
   char id[20];snprintf(id,sizeof id,"parked%u",i);
   ext_alarm_entry_t *item=ext_alarm_entry(id,true);assert(item);item->alarms=e->alarms;item->dirty=true;
 }
 bool pinned=true;ext_alarm_entry_t *last=ext_alarm_entry("parked6",false);
 assert(miniapp_ext_hidden_checkpoint_for("parked6")&&last->retiring&&!last->dirty&&updates==3);
 assert(!pet_p4_miniapp_alarm_cancel("parked6","timer")&&!last->dirty);
 miniapp_ext_hidden_release(&pinned);assert(!last->retiring);
 assert(!pet_p4_miniapp_checkpoint()&&miniapp_ext_hidden_pending()&&updates==7);
 fail_update=true;assert(!pet_p4_miniapp_checkpoint()&&miniapp_ext_hidden_pending());
 fail_update=false;assert(pet_p4_miniapp_checkpoint()&&!miniapp_ext_hidden_pending()&&updates==9);
 pthread_mutex_destroy(atomic_load(&g_ext_lock));free(atomic_load(&g_ext_lock));
}
int main(void){char unused[256];(void)miniapp_ext_save_text(unused,sizeof unused);core_deadlines();maximum_save_budget();EXTRA_MAIN lifecycle();puts("UTC, timezone, reboot waiting, cancellation checkpoint and no hidden dispatch OK");}
'''.replace('EXTRA_MAIN',extra_main)
    (tmp_path/'utc.c').write_text(harness)
    binary=tmp_path/'utc'
    subprocess.run(['cc','-std=c11','-DPET_P4_EVENTS=1','-pthread','-Wall','-Wextra','-Werror','-Wno-misleading-indentation',
                    '-Wno-error=deprecated-declarations','-fsanitize=address,undefined','-I',str(tmp_path),
                    '-I',str(ROOT/'main'),'-I',str(ROOT/'tests/vendor/cjson'),str(tmp_path/'utc.c'),
                    str(ROOT/'main/pet_p4_component_events.c'),str(ROOT/'tests/vendor/cjson/cJSON.c'),
                    *map(str,extra_sources),'-lm','-o',str(binary)],check=True)
    run=subprocess.run([str(binary)],capture_output=True,text=True,timeout=10)
    assert run.returncode==0 and not run.stderr,(run.returncode,run.stdout,run.stderr)
    assert 'no hidden dispatch OK' in run.stdout

def test_utc_deadline_reboot_unknown_clock_and_hidden_cancel_checkpoint(tmp_path):
    _run_utc_test(tmp_path)


def test_wifi_clock_calibrates_without_desktop_and_yields_to_fresh_heartbeat(tmp_path):
    _run_utc_test(tmp_path, extra_prefix=r'''
#define PET_P4_SYSTEM_WIFI 1
enum { PET_WIFI_TZ_AUTO = 841 };
static int32_t pet_wifi_clock_timezone(void) { return PET_WIFI_TZ_AUTO; }
static uint64_t network_sync_at;
static uint64_t retained_age;
static int32_t saved_offset;
static void pet_wifi_clock_note_offset(int32_t offset) { saved_offset = offset; }
static bool pet_wifi_clock_read(uint64_t now, uint64_t *utc, int32_t *offset, uint64_t *age) {
    if (!network_sync_at || now < network_sync_at) return false;
    *age = now - network_sync_at + retained_age;
    *utc = 1700000050000ULL + now - network_sync_at;
    *offset = saved_offset;
    return true;
}
''', extra_body=r'''
static void sync_clock(uint64_t utc, int offset, uint64_t now);

static void check_wifi_clock(void) {
    uint64_t utc;
    uint32_t age;
    int32_t offset;
    assert(!pet_p4_miniapp_clock_snapshot(500, &utc, &offset, &age));
    network_sync_at = 500;
    assert(pet_p4_miniapp_clock_snapshot(900, &utc, &offset, &age));
    assert(utc == 1700000050400ULL && age == 400 && offset == 0);
    assert(miniapp_utc_snapshot(900).utc_ms == utc);
    retained_age = 60000;
    assert(miniapp_utc_snapshot(900).monotonic_at_sync == 0);
    retained_age = 0;

    sync_clock(1700000000, 480, 1000);
    assert(pet_p4_miniapp_clock_snapshot(11000, &utc, &offset, &age));
    assert(utc == 1700000010000ULL && age == 10000 && offset == 480);
    assert(pet_p4_miniapp_clock_snapshot(11001, &utc, &offset, &age));
    assert(utc == 1700000060501ULL && age == 10501 && offset == 480);
    assert(miniapp_utc_snapshot(11001).utc_ms == utc);

    /* The shared alarm lifecycle exercise starts with a fresh boot. */
    network_sync_at = 0;
    g_wall_valid = false;
    g_clock_generation = 0;
}
''', extra_main='check_wifi_clock();')
