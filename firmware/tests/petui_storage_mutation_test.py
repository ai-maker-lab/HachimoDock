"""Execute production install/delete with phase fault and concurrent input hooks.

No device, audio, user files or packages are used. Flash adapters assert that
the real mutation handler has released the state lane before calling them.
"""
from pathlib import Path
import subprocess
from p4_render_trace_test import function

ROOT = Path(__file__).resolve().parents[1]


def test_real_mutations_publish_after_durability_and_restore_all_error_locks(tmp_path):
    _run_real_mutations(tmp_path,False)

def test_optin_unchanged_commit_preserves_all_original_mutation_cases_and_live_state(tmp_path):
    _run_real_mutations(tmp_path,True)

def _mutation_source(unchanged):
    code = (ROOT / 'main/pet_p4_miniapp.c').read_text()
    commit_errors = '\n'.join(
        line for line in (ROOT/'main/pet_p4_miniapp.h').read_text().splitlines()
        if line.startswith('#define PET_P4_WIDGET_COMMIT_')
    )
    install = '\n' + commit_errors + '\ntypedef bool (*widget_commit_live_fn)(void *);\n' + '\n'.join(
        function(code, name) for name in (
            'catalog_id_visible', 'catalog_item_visible', 'catalog_removal_replacement', 'catalog_visible_count', 'catalog_has_room_for',
            'widget_commit_audio_busy', 'widget_release_media', 'install_commit_fenced', 'pet_p4_miniapp_install_commit',
        )
    )
    remove = function(code, 'remove_component')
    source = r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "cJSON.h"
#include "pet_p4_component_metadata.h"
static void pet_net_device_retire(const char *id){assert(id && *id);}

#include "pet_p4_storage_lane.h"
#include "pet_p4_resources.h"
#include "pet_p4_catalog_profile.h"
#define PET_P4_MINIAPP_WIDGET_ID_MAX 48
#define MINIAPP_DELETE_TARGETS 18
#include <errno.h>
#include <sys/stat.h>
#include "pet_p4_file_exact.h"
#define PET_CENTER_THUMB_BYTES 1568U
#define PET_CENTER_TITLE_MASK_MAX 256
#define PET_FILE_CLEANUP_MAX_TARGETS 24
#define ESP_LOGI(...) ((void)0)
#define ESP_LOGW(...) ((void)0)
#define PET_WIDGET_TRACE_SCOPE(name,kind) int name=0
#define pet_widget_trace_scope_end(name) ((void)(name))
static unsigned held=1,critical,unlocks,locks,io_calls,commits,cleanups,forgets;
static bool fail_final_capture,audio,fail_load,fail_save,fail_schema,forget_fail,requires_touch;
static bool realtime_audio;
static bool work_current=true,revoke_restore,revoke_commit;
static int fail_io, revoke_io;
static bool keep_audio;
static uintptr_t task=1;
#define hardware_leave_locked() assert(critical) /* retire under the publication lock */
#define miniapp_runtime_lock() do{assert(held&&!critical);critical=1;}while(0)
#define miniapp_runtime_unlock() do{assert(critical);critical=0;}while(0)
typedef struct {uint8_t count;size_t data_length,wasm_size;uint8_t pixels[1024];} sprites_t;
typedef struct {bool active,repair_resources;char widget_id[48],transfer_id[64],widget_json[512],buttons_json[512];struct {unsigned file_count,total_bytes;} files;bool thumb_match_present,thumb_only;uint8_t thumb_match[33],center_thumb[1569];size_t center_thumb_len,widget_len,buttons_len,wasm_len,center_title_len;uint8_t wasm_bytes[64],center_title[256];sprites_t sprites;pet_p4_component_metadata_t package_metadata;} staging_t;
typedef struct {char widget_id[48],title[64];uint8_t slot,package_generation;uint32_t widget_checksum,buttons_checksum,sprites_checksum,center_title_checksum,center_thumb_checksum;uint8_t center_thumb_generation,resource_state,center_category;pet_p4_component_metadata_t package_metadata;} miniapp_catalog_item_t;
typedef struct {bool active,slicing;char widget_id[48];struct{char title[64];}view;unsigned state_count,var_count,transition_count,tick_count,center_category;int counter,button_count;struct {char action[48];}buttons[16];} miniapp_runtime_t;
typedef struct {uint8_t generation;uint32_t sequence;} miniapp_catalog_commit_t;
typedef struct {char path[48];} pet_file_cleanup_target_t;
typedef struct {uint32_t sequence;} pet_file_cleanup_plan_t;
static staging_t g_staging;
static miniapp_runtime_t g_runtime;
static miniapp_catalog_item_t g_catalog[PET_P4_MINIAPP_CATALOG_MAX];
static size_t g_catalog_count,g_catalog_selected;
static uint32_t g_catalog_sequence,g_image_revision;
static int g_catalog_file_generation;
static bool g_catalog_recovery_blocked,g_builtin_sync_in_progress,g_catalog_seed_pending,g_lan_bundle_owned;
static void reap_lan_bundle(void) {}
static char g_storage_failure[128],g_image_id[16];
static size_t g_image_used;static uint32_t g_image_next;
static pet_storage_lane_t g_storage_lane;
static int saved_counter,prepared_counter;
static uintptr_t owner(void *ctx){(void)ctx;return task;}
static void unlock(void *ctx){(void)ctx;assert(held&&!critical);held=0;unlocks++;}
static void lock(void *ctx){(void)ctx;assert(!held&&!critical);held=1;locks++;}
static void storage_scope_finish(pet_storage_scope_t *scope){if(scope->active)assert(pet_storage_scope_finish(scope));}
static bool storage_scope_begin(pet_storage_scope_t *scope,bool activation_job){(void)activation_job;return pet_storage_scope_begin(&g_storage_lane,scope);}
static bool storage_work_current(void){return work_current;}
typedef struct {uint32_t center_thumb_checksum,center_title_checksum;uint8_t center_thumb_generation,center_title_slot,center_title_generation;} pet_p4_miniapp_catalog_entry_t;
static bool fail_wasm;
static bool pet_p4_wasm_validate_install(const char *id,const uint8_t *bytes,size_t len,bool radio,char *error,size_t size){
 assert(!held && !critical && g_storage_lane.occupied && id[0] && bytes && len && !radio);
 if (fail_wasm) snprintf(error,size,"WASM validation rejected");
 return !fail_wasm;
}
static bool pet_center_title_mask_valid(const uint8_t *data,size_t len){(void)data;return len>0;}
static void center_title_scratch_free(uint8_t **p){free(*p);}
static size_t pet_p4_miniapp_center_read_title(const pet_p4_miniapp_catalog_entry_t *entry,uint8_t *out,size_t n){
 (void)entry;(void)out;(void)n;return 0;
}
static bool io(void);
static bool write_center_title(unsigned slot,uint8_t generation,const uint8_t *data,size_t len){
 (void)slot;(void)generation;assert(data&&len);return io();
}
static void catalog_scratch_free(miniapp_catalog_item_t **p){free(*p);}
static bool storage_audio_busy(void){return audio;}
static bool media_pinned;
static bool pet_p4_media_install_hold(bool committing){
 assert(!media_pinned);
 if (!committing) return !audio&&!realtime_audio;
 return media_pinned=!audio&&!realtime_audio;
}
static void pet_p4_media_install_release(void){assert(media_pinned);media_pinned=false;}
static void pet_resources_device_usage(pet_resource_usage_t *usage){
 *usage=(pet_resource_usage_t){.realtime_reservations=realtime_audio?1:0};
}
static bool pet_p4_audio_active(void){return audio;}
static bool pet_p4_audio_playback_active(void){return false;}
static bool pet_p4_audio_conversation_active(void){return false;}
static bool pet_p4_audio_music_active(void){return false;}
static void set_error(char *e,size_t n,const char *s){if(e&&n)snprintf(e,n,"%s",s);}
static void copy_utf8(char *out,size_t n,const char *s){snprintf(out,n,"%s",s);}
static const char *json_string(const cJSON *p,const char *k){const cJSON *v=cJSON_GetObjectItemCaseSensitive(p,k);return cJSON_IsString(v)?v->valuestring:"";}
static bool safe_widget_id(const char *id){return id&&id[0]&&strlen(id)<48;}
static bool transfer_matches(const cJSON *p){return g_staging.active&&!strcmp(json_string(p,"transferId"),g_staging.transfer_id);}
static int catalog_find(const miniapp_catalog_item_t *items,size_t count,const char *id){for(size_t i=0;i<count;i++)if(!strcmp(items[i].widget_id,id))return (int)i;return -1;}
static int catalog_first_free_slot(const miniapp_catalog_item_t *items,size_t count){(void)items;return (int)count;}
static bool hot_update_save_compatible(miniapp_runtime_t *next){(void)next;assert(!held);return !fail_schema;}
static bool pet_p4_builtin_is_bootstrap(const char *id,uint32_t sum){(void)id;(void)sum;return false;}
static uint32_t miniapp_checksum(const char *s,size_t n){(void)s;return (uint32_t)n;}
static uint32_t sprite_pack_checksum(const sprites_t *p){return p->count?100:0;}
static bool resource_repair_package_matches(const miniapp_catalog_item_t *i,uint32_t w,uint32_t s){return i&&i->widget_checksum==w&&i->sprites_checksum==s;}
static void catalog_slot_path(size_t slot,uint8_t gen,bool buttons,bool tmp,char *out,size_t n){snprintf(out,n,"%zu-%u-%u-%u",slot,gen,buttons,tmp);}
static bool io(void){
 assert(!held&&!critical&&g_storage_lane.occupied);io_calls++;
 pet_storage_scope_t competing={0};assert(!pet_storage_scope_begin(&g_storage_lane,&competing));
 /* The main lane can still render/accept input while flash is in progress. */
 g_runtime.counter++;
 if(revoke_io && (unsigned)revoke_io==io_calls){
   work_current=false;realtime_audio=keep_audio;return false;
 }
 return !fail_io||(unsigned)fail_io!=io_calls;
}
static bool write_file_atomic(const char *tmp,const char *path,const char *data,size_t size){
 if(!io())return false;
 FILE *f=fopen(tmp,"wb");if(!f)return false;
 bool ok=fwrite(data,1,size,f)==size;return fclose(f)==0&&ok&&rename(tmp,path)==0;
}
static bool remove_file_if_present(const char *path){return remove(path)==0 || errno==ENOENT;}
static bool read_binary_file(const char *path,uint8_t *out,size_t cap,size_t *bytes){
 FILE*f=fopen(path,"rb");if(!f)return false;*bytes=fread(out,1,cap,f);
 bool ok=fgetc(f)==EOF&&!ferror(f);return fclose(f)==0&&ok;
}
/* Deterministic hash adapter for the storage fault harness. The wire tests
 * independently hash the PC compiler output with real SHA-256. */
static int mbedtls_sha256(const uint8_t *in,size_t n,uint8_t out[32],int mode){
 (void)mode;memset(out,n==2&&!memcmp(in,"{}",2)?1:2,32);return 0;
}
''' + (ROOT/'main/pet_p4_center_thumb.inc').read_text().replace('/spiffs/p4th','p4th') + r'''
static bool save_app_runtime(void){assert(held&&!critical);if(commits&&fail_final_capture)return false;saved_counter=g_runtime.counter;return true;}
static bool parse_runtime(miniapp_runtime_t *r,const char *id,const char *w,const char *b,const sprites_t *s,char *e,size_t n){
 (void)w;(void)b;(void)s;(void)e;(void)n;assert(!held);r->active=true;r->slicing=requires_touch;snprintf(r->widget_id,48,"%s",id);snprintf(r->view.title,64,"Title");return true;
}
static bool write_spare_package_json(size_t slot,uint8_t gen,bool buttons,const char *data,size_t n){
 (void)buttons;(void)data;(void)n;
 for(size_t i=0;i<g_catalog_count;i++)assert(g_catalog[i].slot!=slot||g_catalog[i].package_generation!=gen);
 return io();
}
static bool persist_sprite_pack(size_t slot,uint8_t generation,const sprites_t *pack){(void)slot;(void)generation;(void)pack;return io();}
static bool read_json_file(const char *path,char *out,size_t n){(void)path;if(!io())return false;snprintf(out,n,"{}");return true;}
static bool load_catalog_runtime_item(miniapp_catalog_item_t *i,miniapp_runtime_t *r,bool allow,char *error,size_t n){
 (void)allow;(void)error;(void)n;if(!io()||fail_load)return false;r->active=true;strcpy(r->widget_id,i->widget_id);i->resource_state=1;return true;
}
static bool restore_component_runtime(miniapp_runtime_t *r){assert(!held);prepared_counter=saved_counter;r->counter=prepared_counter;if(revoke_restore)work_current=false;return !fail_save;}
static void merge_live_persistent_runtime(miniapp_runtime_t *r){assert(held);r->counter=saved_counter;}
static bool write_catalog_snapshot_at(const miniapp_catalog_item_t *items,size_t count,const char *id,const char *selected,bool seed_pending,int generation,uint32_t sequence,miniapp_catalog_commit_t *out){
 (void)items;(void)count;(void)id;assert(selected||!count);assert(!seed_pending);assert(sequence==g_catalog_sequence);if(!io())return false;
 commits++;out->generation=generation<0?0:1-generation;center_thumb_catalog(out->generation,items,count,true);out->sequence=sequence+1;if(revoke_commit)work_current=false;return true;
}
static void component_cleanup_targets(uint8_t slot,pet_file_cleanup_target_t *out){(void)slot;memset(out,0,sizeof(*out)*MINIAPP_DELETE_TARGETS);}
static uint32_t cleanup_guard(uint32_t *sequence){return *sequence;}
static bool pet_file_cleanup_prepare(pet_file_cleanup_plan_t *plan,const char *root,pet_file_cleanup_target_t *targets,size_t n,uint32_t seq){(void)root;(void)targets;(void)n;assert(!held&&commits);plan->sequence=seq;return true;}
static bool pet_file_cleanup_remove_at(pet_file_cleanup_plan_t *plan,size_t index){(void)index;assert(!held&&g_storage_lane.occupied&&g_catalog_sequence==plan->sequence);cleanups++;return true;}
#define g_storage_resource_lease 1
enum { RETIRE_REPLACE=1, RETIRE_PRESERVE, RETIRE_ERASE };
static bool pending_retire;
static bool catalog_intent_prepare(unsigned kind,const miniapp_catalog_item_t *item,uint64_t slots){
 assert(!held&&!critical&&!pending_retire&&item&&kind&&!slots);pending_retire=true;return true;
}
static void catalog_intent_abort(void){assert(!held);if(!g_catalog_recovery_blocked)pending_retire=false;}
static bool catalog_intent_clear(void){assert(!held&&pending_retire);pending_retire=false;return true;}
static bool retire_services(unsigned slot,const char *id,const miniapp_catalog_item_t *replacement){
 assert(!held&&pending_retire&&slot<PET_P4_MINIAPP_CATALOG_MAX&&id&&*id);
 (void)replacement;return true;
}
static void pet_app_store_retired(const char *id,int lease){assert(!held&&id&&lease&&!pending_retire);}
static unsigned syncs,fail_sync;
static int durable_counter;
static bool pet_app_store_preserve_with_lease(const char *id,int lease){
 assert(id&&lease==1&&!held&&!critical);if(++syncs==fail_sync)return false;
 durable_counter=saved_counter;return true;
}
static bool wasm_fail,vault_fail;
static unsigned vault_forgets;
static bool pet_component_vault_forget(const char *id){assert(id&&*id&&!held);vault_forgets++;return !vault_fail;}
static bool pet_p4_wasm_forget_save(const char *id){assert(id&&!held);return !wasm_fail;}
static bool pet_app_store_forget_with_lease(const char *id,int lease){(void)id;assert(lease==1&&!held&&commits);forgets++;return !forget_fail;}
''' + function((ROOT/'main/pet_p4_wasm_trial.c').read_text(),'pet_p4_wasm_action_key') + function(code,'widget_install_stage_reset') + install + function(code,'commit_thumb_repair') + remove + r'''
static void reset(void){
 assert(held&&!g_storage_lane.occupied);memset(g_catalog,0,sizeof(g_catalog));memset(&g_runtime,0,sizeof(g_runtime));memset(&g_staging,0,sizeof(g_staging));
 g_catalog_count=2;g_catalog_selected=0;g_catalog_sequence=20;g_catalog_file_generation=0;
 g_catalog[0]=(miniapp_catalog_item_t){.widget_id="garden",.title="Garden",.resource_state=1,.slot=3,.package_generation=0};
 g_catalog[1]=(miniapp_catalog_item_t){.widget_id="book",.title="Book",.resource_state=1,.slot=7,.package_generation=1};
 g_runtime.active=true;strcpy(g_runtime.widget_id,"garden");g_runtime.counter=10;
 g_staging.active=true;strcpy(g_staging.transfer_id,"transfer");strcpy(g_staging.widget_id,"garden");
 strcpy(g_staging.widget_json,"{}");g_staging.widget_len=2;strcpy(g_staging.buttons_json,"{}");g_staging.buttons_len=2;
 pending_retire=false;syncs=fail_sync=0;wasm_fail=vault_fail=fail_final_capture=false;durable_counter=-1;io_calls=commits=cleanups=forgets=vault_forgets=0;audio=fail_load=fail_save=fail_schema=forget_fail=false;g_catalog_seed_pending=false;fail_io=0;g_catalog_recovery_blocked=false;
 work_current=true;revoke_io=0;keep_audio=false;revoke_restore=revoke_commit=false;requires_touch=false;realtime_audio=false;
}
int main(void){
 char error[160];cJSON *p=cJSON_Parse("{\"transferId\":\"transfer\",\"widgetId\":\"garden\"}");assert(p);
 assert(pet_storage_lane_configure(&g_storage_lane,unlock,lock,owner,NULL));
 // Repair only the installed garden thumbnail. Failed catalog publication,
 // repeated repairs and rollback references must never rewrite private state.
 reset();assert(pet_storage_lane_enter(&g_storage_lane));
 FILE *runtime_file=fopen("3-0-0-0","wb");assert(runtime_file);fputs("{}",runtime_file);fclose(runtime_file);
 center_thumb_catalog(0,g_catalog,g_catalog_count,false);center_thumb_catalog(1,g_catalog,g_catalog_count,false);
 g_staging.thumb_match_present=true;g_staging.center_thumb_len=PET_CENTER_THUMB_BYTES;
 g_staging.files.file_count=2;g_staging.files.total_bytes=1600;
 memset(g_staging.center_thumb,0xa1,PET_CENTER_THUMB_BYTES);
 assert(!commit_thumb_repair(p,NULL,NULL,error,sizeof(error))&&!commits&&!io_calls);
 memset(g_staging.thumb_match,1,32);
 staging_t first_thumb=g_staging;
 assert(commit_thumb_repair(p,NULL,NULL,error,sizeof(error))&&commits==1&&saved_counter==0);
 assert(g_catalog[0].package_generation==0&&g_catalog_selected==0&&!forgets&&!cleanups);
 miniapp_catalog_item_t previous=g_catalog[0];
 pet_p4_miniapp_catalog_entry_t old_image={.center_title_slot=3,.center_thumb_generation=previous.center_thumb_generation,.center_thumb_checksum=previous.center_thumb_checksum};
 uint8_t got[PET_CENTER_THUMB_BYTES];assert(pet_p4_miniapp_center_read_thumb(&old_image,got,sizeof(got))&&got[0]==0xa1);
 g_staging=first_thumb;assert(commit_thumb_repair(p,NULL,NULL,error,sizeof(error))&&commits==1);
 g_staging=first_thumb;g_staging.center_thumb[0]=0xa2;
 fail_io=io_calls+2;
 assert(!commit_thumb_repair(p,NULL,NULL,error,sizeof(error))&&commits==1);
 assert(g_catalog[0].center_thumb_generation==old_image.center_thumb_generation&&pet_p4_miniapp_center_read_thumb(&old_image,got,sizeof(got))&&got[0]==0xa1);
 fail_io=0;assert(commit_thumb_repair(p,NULL,NULL,error,sizeof(error))&&commits==2);
 assert(pet_p4_miniapp_center_read_thumb(&old_image,got,sizeof(got))&&got[0]==0xa1);
 // Delete/reuse the same slot: the prior catalog still pins its only image.
 miniapp_catalog_item_t newer=g_catalog[0], fresh={.slot=3};
 center_thumb_catalog(1,NULL,0,true); /* retire first image, keep newer in catalog 0 */
 pet_p4_miniapp_catalog_entry_t backup={.center_title_slot=3,.center_thumb_generation=newer.center_thumb_generation,.center_thumb_checksum=newer.center_thumb_checksum};
 assert(!pet_p4_miniapp_center_read_thumb(&old_image,got,sizeof(got)));
 assert(!pet_p4_miniapp_center_read_thumb(&(pet_p4_miniapp_catalog_entry_t){.center_title_slot=3},got,sizeof(got)));
 assert(pet_p4_miniapp_center_read_thumb(&backup,got,sizeof(got))&&got[0]==0xa2);
 g_staging=first_thumb;g_staging.center_thumb[0]=0xb1;
 pet_storage_scope_t spare={0};assert(storage_scope_begin(&spare,false)&&pet_storage_scope_advance(&spare,PET_STORAGE_PREPARE)&&pet_storage_scope_unlock(&spare));
 assert(stage_center_thumb(&fresh)&&fresh.center_thumb_generation!=newer.center_thumb_generation);
 assert(pet_p4_miniapp_center_read_thumb(&backup,got,sizeof(got))&&got[0]==0xa2);
 assert(pet_storage_scope_finish(&spare));assert(pet_storage_lane_leave(&g_storage_lane));
 // Late commit belongs to an old transfer: preserve all accepted staging.
 reset();staging_t before_staging=g_staging;
 cJSON *late=cJSON_Parse("{\"transferId\":\"old-transfer\",\"widgetId\":\"garden\"}");assert(late);
 assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(late,error,sizeof(error)));
 assert(!memcmp(&before_staging,&g_staging,sizeof(g_staging))&&!io_calls&&!commits&&held);
 assert(pet_storage_lane_leave(&g_storage_lane));cJSON_Delete(late);
 /* Busy admission writes nothing. The very same staging can commit once the owner leaves. */
 reset();before_staging=g_staging;
 assert(pet_storage_lane_enter(&g_storage_lane));task=2;
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(!strcmp(error,PET_P4_WIDGET_COMMIT_STORAGE_DEFERRED));
 assert(!memcmp(&before_staging,&g_staging,sizeof(g_staging))&&!io_calls&&!commits&&held);
 realtime_audio=true;
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(!strcmp(error,PET_P4_WIDGET_COMMIT_AUDIO_BUSY));
 assert(!memcmp(&before_staging,&g_staging,sizeof(g_staging))&&!io_calls&&!commits&&held);
 realtime_audio=false;task=1;
 assert(pet_storage_lane_leave(&g_storage_lane));
 assert(pet_storage_lane_enter(&g_storage_lane));
 assert(pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(commits==1&&!g_staging.active&&held&&!g_storage_lane.occupied);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();assert(pet_storage_lane_enter(&g_storage_lane));
 assert(pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(held&&!g_storage_lane.occupied&&g_catalog_sequence==21&&commits==1);
 assert(g_runtime.counter==15&&saved_counter==15&&prepared_counter<saved_counter);
 assert(pet_storage_lane_leave(&g_storage_lane));
 // A parsed touch component is installable before hardware readiness. No
 // touch-ready stub exists: reintroducing an install read fails compilation.
 reset();requires_touch=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(commits==1&&g_catalog_sequence==21&&!g_staging.active&&held&&!g_storage_lane.occupied);
 assert(pet_storage_lane_leave(&g_storage_lane));
 // The same touch declaration must still fail a real saved-schema conflict.
 reset();requires_touch=true;fail_schema=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error))&&!io_calls&&!commits&&g_staging.active);
 assert(pet_storage_lane_leave(&g_storage_lane));
 // Schema incompatibility must be rejected before touching even the spare
 // package generation, with the transfer and existing private state retained.
 reset();fail_schema=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error))&&!io_calls&&!commits&&g_staging.active&&g_catalog_sequence==20);
 assert(strstr(error,"saved schema")&&pet_storage_lane_leave(&g_storage_lane));
 // A realtime reservation can end before the failed write returns.
 // The old lease stays revoked in both cases. Retain staging until a
 // separate, matching commit gets a fresh storage scope.
 for(int active=0;active<2;active++){
   reset();revoke_io=3;keep_audio=active;error[0]=0;
   assert(pet_storage_lane_enter(&g_storage_lane));
   assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error)));
   assert(!strcmp(error,active?PET_P4_WIDGET_COMMIT_AUDIO_BUSY:PET_P4_WIDGET_COMMIT_STORAGE_INTERRUPTED));
   assert(io_calls==3&&!commits&&g_staging.active&&g_staging.widget_len==2);
   assert(g_catalog_sequence==20&&g_catalog[0].package_generation==0&&held&&!g_storage_lane.occupied);
   assert(pet_storage_lane_leave(&g_storage_lane));
   work_current=true;realtime_audio=false;error[0]=0;
   assert(pet_storage_lane_enter(&g_storage_lane));
   assert(pet_p4_miniapp_install_commit(p,error,sizeof(error)));
   assert(commits==1&&g_catalog_sequence==21&&!g_staging.active);
   assert(pet_storage_lane_leave(&g_storage_lane));
 }
 // Failure of each file, readback or catalog commit never publishes/deletes.
 const char *const failures[]={"widget","buttons","sprites","readback"};
 for(int stage=1;stage<=5;stage++){
   reset();fail_io=stage;error[0]=0;assert(pet_storage_lane_enter(&g_storage_lane));
   assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error)));
   if(stage<=4){
     char expected[128];
     snprintf(expected,sizeof(expected),"component commit failed: %s failed",failures[stage-1]);
     assert(!strcmp(error,expected)&&!g_staging.active);
   }
   assert(held&&!g_storage_lane.occupied&&g_catalog_sequence==20&&commits==0&&g_catalog_count==2);
   assert(pet_storage_lane_leave(&g_storage_lane));
 }
 reset();audio=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error))&&g_staging.active&&io_calls==0);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();fail_save=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error))&&!commits&&g_catalog_sequence==20);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();fail_save=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!remove_component("garden",error,sizeof(error),false)&&!commits&&!forgets&&g_catalog_count==2);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();assert(pet_storage_lane_enter(&g_storage_lane));
 assert(remove_component("garden",error,sizeof(error),true));
 assert(held&&!g_storage_lane.occupied&&commits==1&&cleanups==18&&!forgets);
 assert(!vault_forgets&&syncs==2&&durable_counter==saved_counter&&durable_counter>10);
 assert(g_catalog_count==1&&!strcmp(g_runtime.widget_id,"book")&&g_catalog_sequence==21);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();assert(pet_storage_lane_enter(&g_storage_lane));
 assert(remove_component("book",error,sizeof(error),false));
 assert(g_catalog_count==1&&forgets==1&&vault_forgets==1&&cleanups==18&&!strcmp(g_runtime.widget_id,"garden"));
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();fail_final_capture=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!remove_component("garden",error,sizeof(error),true)&&commits==1&&syncs==1);
 assert(g_catalog_recovery_blocked&&g_catalog_count==2&&!cleanups&&!forgets);
 assert(!strcmp(g_runtime.widget_id,"garden")&&g_runtime.counter>durable_counter);
 assert(held&&!g_storage_lane.occupied&&pet_storage_lane_leave(&g_storage_lane));
 for(unsigned failure=1;failure<=2;failure++){
   reset();fail_sync=failure;assert(pet_storage_lane_enter(&g_storage_lane));
   assert(!remove_component("garden",error,sizeof(error),true));
   assert(syncs==failure&&commits==failure-1&&g_catalog_count==3-failure&&!forgets);
   assert(held&&!g_storage_lane.occupied&&pet_storage_lane_leave(&g_storage_lane));
 }
 reset();wasm_fail=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!remove_component("book",error,sizeof(error),false)&&strstr(error,"private data cleanup"));
 assert(!remove_component("book",error,sizeof(error),false)&&commits==1);
 assert(g_catalog_recovery_blocked&&pending_retire&&!vault_forgets);
 reset();vault_fail=true;
 assert(!remove_component("book",error,sizeof(error),false)&&commits==1&&vault_forgets==1);
 assert(g_catalog_recovery_blocked&&pending_retire);
 vault_fail=false;assert(!remove_component("book",error,sizeof(error),false)&&commits==1&&vault_forgets==1);
 assert(pet_storage_lane_leave(&g_storage_lane));
 // A durable catalog deletion with a failed save-clear intent is partial,
 // never reported as successful clear-save. The retained lease still closes.
 reset();forget_fail=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!remove_component("book",error,sizeof(error),false));
 assert(g_catalog_count==1&&g_catalog_sequence==21&&forgets==1&&strstr(error,"component removed; private save"));
 assert(held&&!g_storage_lane.occupied&&pet_storage_lane_leave(&g_storage_lane));
 for(int stage=1;stage<=2;stage++){
   reset();fail_io=stage;assert(pet_storage_lane_enter(&g_storage_lane));
   assert(!remove_component("garden",error,sizeof(error),false));
   assert(held&&!g_storage_lane.occupied&&g_catalog_count==2&&!cleanups&&!forgets&&!commits);
   assert(pet_storage_lane_leave(&g_storage_lane));
 }
 // Revoked pre-commit jobs abort; successful durable commits still publish.
 reset();revoke_restore=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error))&&!commits&&g_catalog_sequence==20);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();revoke_commit=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(pet_p4_miniapp_install_commit(p,error,sizeof(error))&&commits==1&&g_catalog_sequence==21);
 assert(g_runtime.counter==saved_counter&&pet_storage_lane_leave(&g_storage_lane));
 reset();revoke_restore=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!remove_component("garden",error,sizeof(error),false)&&!commits&&!forgets&&g_catalog_count==2);
 assert(pet_storage_lane_leave(&g_storage_lane));
 reset();revoke_commit=true;assert(pet_storage_lane_enter(&g_storage_lane));
 assert(remove_component("garden",error,sizeof(error),false)&&commits==1&&forgets==1&&!cleanups);
 assert(g_catalog_count==1&&!strcmp(g_runtime.widget_id,"book")&&pet_storage_lane_leave(&g_storage_lane));
 assert(locks==unlocks);cJSON_Delete(p);return 0;
}
'''
    source=source.replace(' assert(locks==unlocks);cJSON_Delete(p);return 0;',r'''
 // A staged WASM failure stops before catalog publication or resource writes.
 reset();fail_wasm=true;g_staging.wasm_len=1;
 assert(pet_storage_lane_enter(&g_storage_lane));
 assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(!commits&&!io_calls&&!cleanups&&g_staging.active&&g_catalog_sequence==20);
 assert(pet_storage_lane_leave(&g_storage_lane));fail_wasm=false;
 assert(locks==unlocks);cJSON_Delete(p);return 0;
''',1)
    if unchanged:
        # Keep the complete original suite, then exercise the production no-op
        # branch too. State-lane and model-lock are distinct in production;
        # physical verification takes only the latter, never the former.
        source=source.replace('assert(held&&!critical);critical=1;','assert(!critical);critical=1;')
        source=source.replace('bool active,repair_resources;','bool active,repair_resources,preserve_unchanged;')
        source=source.replace('typedef struct {uint8_t count;size_t data_length,wasm_size;uint8_t pixels[1024];} sprites_t;',r'''
typedef struct {uint8_t frame_width,frame_height,frames,fps;unsigned data_offset,data_length;} pet_p4_miniapp_sprite_t;
typedef struct {uint8_t count;size_t data_length,wasm_size;uint8_t pixels[1024];pet_p4_miniapp_sprite_t items[4];} sprites_t;
''')
        physical_adapter=r'''
typedef struct {bool active;} pet_storage_physical_scope_t;
static bool g_install_unchanged,physical;
static bool pet_storage_physical_begin(pet_storage_physical_scope_t*s){assert(!held&&!critical&&!physical);physical=s->active=true;return true;}
static bool pet_storage_physical_finish(pet_storage_physical_scope_t*s){assert(!held&&!critical&&physical&&s->active);physical=s->active=false;return true;}
'''
        source=source.replace('static bool stage_center_thumb(',physical_adapter+'\nstatic bool stage_center_thumb(',1)
        helpers=r'''
#define MINIAPP_SPRITE_FILE_HEADER_SIZE 8
static void catalog_sprite_path(size_t s,uint8_t g,unsigned i,bool t,char*out,size_t n){snprintf(out,n,"%zu-%u-%u-%u-s",s,g,i,t);}
'''+function(code,'unchanged_storage_current')+'\n'+function(code,'preserve_unchanged_package')
        source='#define PET_P4_STORAGE_PRESERVE_UNCHANGED 1\n#include "pet_p4_file_exact.h"\n'+source
        source=source.replace(install,helpers+'\n'+install,1)
        cases=r'''
 // Exact active package leaves the complete model/catalog revision untouched.
 reset();g_staging.preserve_unchanged=true;g_catalog[0].resource_state=1;
 strcpy(g_catalog[0].title,"Title");g_catalog[0].widget_checksum=2;g_catalog[0].buttons_checksum=2;
 FILE*f=fopen("3-0-0-0","wb");assert(f&&fwrite("{}",1,2,f)==2&&!fclose(f));
 f=fopen("3-0-1-0","wb");assert(f&&fwrite("{}",1,2,f)==2&&!fclose(f));
 miniapp_runtime_t unchanged_runtime=g_runtime;
 miniapp_catalog_item_t unchanged_catalog[PET_P4_MINIAPP_CATALOG_MAX];memcpy(unchanged_catalog,g_catalog,sizeof(g_catalog));
 uint32_t unchanged_revision=g_image_revision;
 assert(pet_storage_lane_enter(&g_storage_lane));
 assert(pet_p4_miniapp_install_commit(p,error,sizeof(error))&&g_install_unchanged);
 assert(!io_calls&&!commits&&!cleanups&&!physical&&!g_staging.active&&held&&!g_storage_lane.occupied);
 assert(g_catalog_sequence==20&&g_image_revision==unchanged_revision&&g_catalog_selected==0);
 assert(!memcmp(&unchanged_runtime,&g_runtime,sizeof(g_runtime))&&!memcmp(unchanged_catalog,g_catalog,sizeof(g_catalog)));
 assert(pet_storage_lane_leave(&g_storage_lane));
 // A same-length/checksum collision MUST run the original durable transaction.
 reset();g_staging.preserve_unchanged=true;g_catalog[0].resource_state=1;
 strcpy(g_catalog[0].title,"Title");g_catalog[0].widget_checksum=2;g_catalog[0].buttons_checksum=2;
 f=fopen("3-0-0-0","wb");assert(f&&fwrite("[]",1,2,f)==2&&!fclose(f));
 assert(pet_storage_lane_enter(&g_storage_lane));
 assert(pet_p4_miniapp_install_commit(p,error,sizeof(error))&&!g_install_unchanged&&commits==1&&g_catalog_sequence==21);
 assert(!physical&&held&&pet_storage_lane_leave(&g_storage_lane));
'''
        source=source.replace('assert(locks==unlocks);cJSON_Delete(p);return 0;',cases+'\n assert(locks==unlocks);cJSON_Delete(p);return 0;',1)
    return source


def _run_real_mutations(tmp_path,unchanged):
    source = _mutation_source(unchanged)
    src = tmp_path / 'mutation.c'
    src.write_text(source)
    exe = tmp_path / 'mutation'
    vendor = ROOT / 'tests/vendor/cjson'
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-Wno-error=deprecated-declarations',
                    '-fsanitize=address,undefined', '-I', str(ROOT / 'main'),
                    '-I', str(vendor), str(src), str(vendor / 'cJSON.c'),
                    str(ROOT / 'main/pet_p4_storage_lane.c'), '-o', str(exe)], check=True)
    subprocess.run([str(exe)],cwd=tmp_path,check=True)
