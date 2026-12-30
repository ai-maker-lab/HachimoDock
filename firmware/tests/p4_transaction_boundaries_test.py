"""Exercise the actual main/worker and catalog crash boundaries with SDK adapters."""
from pathlib import Path
import subprocess

MAIN = Path(__file__).resolve().parents[1] / "main"


def execute(tmp_path, code):
    source = tmp_path / "case.c"
    binary = tmp_path / "case"
    source.write_text(r'''
#include <assert.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <errno.h>
#include <sys/stat.h>
''' + code)
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
                    "-I", str(MAIN), str(source), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], cwd=tmp_path, check=True, timeout=10)


def test_checkpoint_reboot_and_abort(tmp_path):
    execute(tmp_path, r'''
#include "pet_p4_restart.h"
static unsigned ticket,turns;
static bool busy,broken,drain,sealed,stalled;
static int64_t now=1000;
static int64_t esp_timer_get_time(void){return now;}
static bool pet_p4_miniapp_storage_busy(void){return busy;}
static bool pet_p4_miniapp_checkpoint(void){assert(!busy);return !broken;}
static void pet_p4_wasm_checkpoint_request(unsigned serial){ticket=serial;}
static void pet_p4_wasm_checkpoint_release(unsigned serial){assert(ticket==serial);ticket=0;}
static bool pet_p4_wasm_checkpoint_ready(unsigned serial){return serial==ticket&&turns>2;}
static void pet_app_store_drain(bool yes){drain=yes;if(!yes)sealed=false;}
static bool pet_app_store_seal_if_clean(void){assert(drain&&ticket);return sealed=turns>6;}
#define pdMS_TO_TICKS(x) (x)
static void vTaskDelay(unsigned);
static uint64_t deadline;
static unsigned sleeps;
static bool idle=true;
static uint64_t pet_sleep_schedule_due(uint64_t ms){(void)ms;return deadline;}
static bool sleep_hardware_idle(uint64_t ms){(void)ms;return idle;}
static void pet_sleep_schedule_enter(uint64_t wake){
  assert(sealed&&drain&&ticket&&wake==deadline);sleeps++;
}
#include "pet_p4_restart.inc"
static void vTaskDelay(unsigned n){
  now+=n*1000;turns++;
  if(!stalled)(void)restart_step(now/1000);
}
int main(void){
  assert(!pet_restart_frozen()&&!pet_restart_failed());
  deadline=300000;idle=false;
  assert(!restart_step(1)&&!pet_restart_frozen());
  idle=true;assert(restart_step(2)&&pet_restart_frozen()&&drain&&!sealed&&!sleeps);
  assert(!pet_restart_prepare_ota());
  turns=7;idle=false;
  assert(!restart_step(3)&&!sleeps&&!drain&&!ticket&&!pet_restart_frozen());
  idle=true;
  assert(!restart_step(4)&&sleeps==1&&!drain&&!ticket&&!pet_restart_frozen());
  broken=true;
  assert(restart_step(5)&&!restart_step(2505)&&pet_restart_failed()&&!pet_restart_frozen());
  broken=false;assert(!restart_step(2506)&&sleeps==1);
  assert(!restart_step(62505)&&sleeps==2&&!sealed&&!ticket);
  deadline=0;
  busy=drain=true;ticket=UINT32_C(0x80000010);
  assert(!pet_restart_prepare_ota());assert(pet_restart_failed()&&drain&&ticket==UINT32_C(0x80000010));
  drain=false;ticket=0;
  busy=false;turns=0;assert(pet_restart_prepare_ota());assert(turns==7&&sealed&&drain&&ticket);
  assert(!pet_restart_prepare_ota()&&pet_restart_frozen());
  pet_restart_cancel_ota();assert(!restart_step(now/1000)&&!sealed&&!drain&&!ticket);
  stalled=true;assert(!pet_restart_prepare_ota());assert(!restart_step(now/1000));stalled=false;
  broken=true;assert(pet_restart_diagnostic_poll()==PET_RESTART_WAIT);
  assert(restart_step(1)&&!restart_step(2501));
  assert(pet_restart_diagnostic_poll()==PET_RESTART_ERROR&&!pet_restart_frozen());
  broken=false;assert(pet_restart_diagnostic_poll()==PET_RESTART_WAIT);
  assert(restart_step(2601)&&sealed&&!pet_restart_failed());
  assert(pet_restart_diagnostic_poll()==PET_RESTART_READY);
}
''')


def test_input_fifo_preserves_events_and_route_ownership(tmp_path):
    main = (MAIN / "pet_p4_main.c").read_text()
    loop = main[main.index("    input_tx_begin();"):]
    assert loop.index("pet_p4_input_process") < loop.index("xSemaphoreGive(g_state_mutex)") < loop.index("input_tx_flush();")
    assert main.index("if(input_tx_process_one())wait=0;") < main.index("if (xQueueReceive(g_protocol_queue")
    execute(tmp_path, r'''
#define EXT_RAM_BSS_ATTR
#define PET_P4_HAS_BLE 1
#define PET_P4_SERIAL_CONTROL_NEGOTIATED 1
#define pdTRUE 1
typedef int cJSON,TaskHandle_t;
typedef void (*pet_p4_send_line_fn)(const char *,void *);
typedef struct {bool input_wake;} pet_p4_protocol_request_t;
static int g_protocol_queue,g_uart_route,g_usb_serial_jtag_route,owner;
static unsigned sends,epoch=1,observations,wakes;
static bool full,locked;
static int64_t clock_us=2000;
static int xQueueSend(int q,pet_p4_protocol_request_t *r,int wait){
 assert(!locked&&!q&&r->input_wake&&!wait);wakes++;return !full;
}
static int xTaskGetCurrentTaskHandle(void){return owner;}
static void cJSON_AddNumberToObject(cJSON *obj,const char *key,int value){(void)value;assert(!obj&&key);observations++;}
static int64_t esp_timer_get_time(void){return clock_us;}
static unsigned pet_protocol_duration(uint64_t n){return n;}
static unsigned pet_control_session_epoch(const void *p){assert(p);return epoch;}
static bool usb_protocol_seen(void){return true;}
static void *pet_p4_native_usb_route_snapshot(void){return (void*)(uintptr_t)epoch;}
static bool pet_p4_native_usb_route_current(void *p){return p==pet_p4_native_usb_route_snapshot();}
static bool pet_p4_ble_link_ready(void){return true;}
static unsigned pet_p4_ble_link_epoch(void){return epoch;}
static void transport_send_line(const char *line,void *p){
 assert(!locked&&p);
 if(sends<8)assert(!strcmp(line,sends<4?"press":"release"));
 sends++;clock_us+=2000;
}
static void pet_p4_ble_send_line_epoch(const char *line,unsigned e){assert(e==epoch);transport_send_line(line,&e);}
static void pet_p4_native_usb_send_json_line(const char *line,void *p){transport_send_line(line,p);}
#include "pet_p4_input_tx.inc"
int main(void){
 input_tx_owner=owner=1;
 atomic_store(&input_tx_consumed,UINT32_MAX-3);
 atomic_store(&input_tx_published,UINT32_MAX-3);
 locked=true;input_tx_begin();char x[]="press";input_tx_capture(x,NULL);x[0]='X';input_tx_capture("release",NULL);
 assert(!input_tx_process_one()&&!sends);locked=false;input_tx_flush();assert(!sends&&wakes==1);
 assert(input_tx_process_one()&&sends==4);assert(!input_tx_process_one()&&sends==8);
 assert(input_p99(input_tx_times)==8000);input_frame_start();clock_us+=101000;input_frame_start();
 assert(input_p99(input_frame_times)==-1);
 atomic_store(&input_tx_wake,false);full=true;
 input_tx_begin();input_tx_capture("old",NULL);input_tx_flush();epoch++;
 assert(!input_tx_wake&&!input_tx_process_one()&&sends==8&&input_tx_stale==1);
 input_tx_begin();
 static char touch[7900]="{\"control\":\"screen.touch\"";
 memset(touch+strlen(touch),'x',sizeof(touch)-strlen(touch)-1);
 for(unsigned i=0;i<20;i++)input_tx_capture(touch,NULL);
 unsigned dropped=input_tx_dropped;assert(dropped>0&&dropped<20);
 static char ordinary[INPUT_TX_LINE];memset(ordinary,'z',sizeof ordinary-1);
 unsigned added=0;
 while(input_tx_dropped==dropped){input_tx_capture(ordinary,NULL);added++;}
 assert(added>1);added--;
 assert(pet_p4_input_try_decision(input_tx_capture,NULL,ordinary));
 assert(pet_p4_input_try_decision(input_tx_capture,NULL,ordinary));
 assert(!pet_p4_input_try_decision(input_tx_capture,NULL,ordinary));
 input_tx_flush();while(input_tx_process_one()){}
 assert(input_tx_dropped==dropped+2&&sends==8+4*(22+added-dropped));
 input_tx_begin();assert(pet_p4_input_try_decision(input_tx_capture,NULL,"retry"));input_tx_flush();
 assert(!input_tx_process_one());
 pet_p4_input_tx_observe(NULL);assert(observations==5);
}
''')


def test_retirement_journal_selects_authoritative_generation(tmp_path):
    execute(tmp_path, r'''
#define PET_P4_EVENTS 1
#define PET_COMPONENT_NETWORK_ENABLED 1
#define PET_P4_SCOPED_WRITE 1
#define PET_P4_MINIAPP_CATALOG_MAX 42
#define MINIAPP_CATALOG_JSON_MAX 8192
#define PET_P4_COMMIT_LEAN_IO 1
#define ESP_OK 0
#define ESP_ERR_NVS_NOT_FOUND 1
#define NVS_READWRITE 1
#define NVS_READONLY 2
typedef int esp_err_t,nvs_handle_t,pet_storage_scope_t;
typedef struct {unsigned slot,package_generation,widget_checksum;char widget_id[48];} miniapp_catalog_item_t;
typedef struct {bool parsed;unsigned sequence,file_generation,count;miniapp_catalog_item_t items[2];} miniapp_catalog_snapshot_t;
static bool catalog_guests_held,g_catalog_recovery_blocked,bad_read;
static unsigned g_catalog_sequence=5,g_catalog_file_generation=0,g_storage_resource_lease=1;
static char record[128];static size_t size;
static int nvs_open(const char *n,int mode,int *h){assert(!strcmp(n,"p4_widgets"));*h=mode;return ESP_OK;}
static void nvs_close(int h){assert(h);}
static int nvs_commit(int h){assert(h==1);return ESP_OK;}
static int nvs_get_blob(int h,const char *key,void *data,size_t *n){
 assert(!strcmp(key,"retire")&&h==2&&*n>=size);if(!size)return ESP_ERR_NVS_NOT_FOUND;
 memcpy(data,record,size);*n=size;return ESP_OK;
}
static int nvs_set_blob(int h,const char *key,const void *data,size_t n){
 assert(!strcmp(key,"retire")&&h==1&&n<=sizeof record);memcpy(record,data,n);size=n;return ESP_OK;
}
static int nvs_erase_key(int h,const char *key){assert(!strcmp(key,"retire")&&h==1);size=0;return ESP_OK;}
static bool storage_scope_begin(int *scope,bool job){assert(!job);*scope=1;return true;}
static void storage_scope_finish(int *scope){assert(*scope);}
static bool pet_p4_wasm_hold_guests(void){return true;}
static void copy_utf8(char *p,size_t n,const char *s){snprintf(p,n,"%s",s);}
static bool safe_widget_id(const char *s){return s[0]!=0;}
static int catalog_find(const miniapp_catalog_item_t *p,size_t n,const char *id){
 for(size_t i=0;i<n;i++){if(!strcmp(id,p[i].widget_id))return (int)i;}return -1;
}
static void catalog_snapshot_path(unsigned bank,bool tmp,char *p,size_t n){assert(bank==1&&!tmp);copy_utf8(p,n,"bank");}
static bool read_binary_file(const char *path,uint8_t *data,size_t cap,size_t *length){
 if(bad_read)return false;
 FILE *f=fopen(path,"rb");assert(f);*length=fread(data,1,cap,f);assert(!fclose(f));return true;
}
static bool catalog_check_verify(const char *s,size_t n){return n==2&&!memcmp(s,"{}",n);}
static unsigned failed,calls,effected;
static bool effect(unsigned n){calls++;if(n==failed)return false;effected|=1u<<n;return true;}
static bool local_alarm_retire(unsigned slot,const char *id,const miniapp_catalog_item_t *target){
 assert(slot==3&&!strcmp(id,"garden"));if(target)assert(target->slot==slot);return effect(1);
}
static bool pet_net_device_forget(const char *id){assert(id);return effect(2);}
static bool pet_private_retire_component(const char *id){assert(id);return effect(3);}
static bool pet_app_store_forget_with_lease(const char *id,unsigned lease){assert(id&&lease);return effect(4);}
static bool pet_p4_wasm_forget_save(const char *id){assert(id);return effect(5);}
static bool pet_component_vault_forget(const char *id){assert(id);return effect(6);}
static bool boot_target=true,fail_boot_commit;
static bool pet_boot_target_removed(const char *id) {
  assert(!strcmp(id,"garden"));
  if(fail_boot_commit)return false;
  boot_target=false;return true;
}
#include "pet_p4_catalog_retire.inc"
int main(void){
 miniapp_catalog_snapshot_t old={.parsed=true,.sequence=5,.count=1,.items={{3,1,369,"garden"}}};
 miniapp_catalog_snapshot_t next={.parsed=true,.sequence=6,.file_generation=1};
 miniapp_catalog_item_t *item=old.items;
 assert(catalog_intent_prepare(RETIRE_ERASE,item,0)&&size&&catalog_guests_held);
 catalog_intent_abort();assert(!size&&!calls);
 assert(catalog_intent_prepare(RETIRE_ERASE,item,0));
 next.parsed=false;
 FILE *f=fopen("bank","wb");assert(f);fputs("{}tail",f);assert(!fclose(f));
 assert(!catalog_intent_recover(&old,&next)&&size&&!calls);
 f=fopen("bank","wb");assert(f);fputs("{\"title\":\"}\"",f);assert(!fclose(f));
 bad_read=true;assert(!catalog_intent_recover(&old,&next)&&size&&!calls);
 bad_read=false;assert(catalog_intent_recover(&old,&next)&&!size&&!calls);
 next.parsed=true;
 for(failed=1;failed<=6;){
   assert(catalog_intent_prepare(RETIRE_ERASE,item,0));effected=0;calls=0;
   next.sequence=7;assert(!catalog_intent_recover(&next,&old)&&size&&!calls);
   next.sequence=6;next.count=1;next.items[0]=*item;
   assert(!catalog_intent_recover(&next,&old)&&size&&!calls);
   next.count=0;assert(!catalog_intent_recover(&next,&old)&&size&&calls==failed);
   unsigned step=failed;failed=0;
   assert(catalog_intent_recover(&next,&old)&&!size&&effected==126);
   failed=step+1;
 }
 calls=failed=effected=0;
 assert(catalog_intent_prepare(RETIRE_REPLACE,item,0));next.count=1;next.items[0].widget_checksum++;
 assert(!catalog_intent_recover(&next,&old)&&size&&!calls);
 next.items[0]=*item;assert(catalog_intent_recover(&next,&old)&&effected==2&&!size);
 next.count=0;assert(catalog_intent_prepare(RETIRE_PRESERVE,item,0));
 assert(catalog_intent_recover(&next,&old)&&effected==14&&!size);
 effected=0;boot_target=true;assert(catalog_intent_prepare(RETIRE_BATCH,NULL,8));
 assert(!catalog_intent_recover(&next,NULL)&&!effected&&size&&boot_target);
 fail_boot_commit=true;
 assert(!catalog_intent_recover(&next,&old)&&size&&boot_target);
 fail_boot_commit=false;
 assert(catalog_intent_recover(&next,&old)&&effected==14&&!size&&!boot_target);
}
''')
