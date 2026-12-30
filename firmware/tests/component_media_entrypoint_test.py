"""Production media publication/snapshot/render entrypoint regressions; no device."""
from pathlib import Path
import subprocess
from p4_render_trace_test import function
ROOT=Path(__file__).resolve().parents[1]

def run(tmp_path,code,name='entry'):
    src=tmp_path/f'{name}.c';exe=tmp_path/name;src.write_text(code)
    subprocess.run(['cc','-std=c11','-Wall','-Wextra','-Werror','-Wno-misleading-indentation','-Wno-unused-function','-Wno-unused-variable','-Wno-unused-parameter','-fsanitize=address,undefined','-I',str(ROOT/'main'),'-I',str(ROOT/'tests/vendor/cjson'),str(src),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True,timeout=15)

def test_production_snapshot_captures_media_generation_before_unlock(tmp_path):
    text=(ROOT/'main/pet_p4_miniapp.c').read_text()
    code=r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#define PET_P4_CAPABILITY_EXT 1
typedef struct{bool enabled;}data_t;
typedef struct{bool active,app_surface,instrument,slicing,media;unsigned surface_page,revision;char data_source[48];int data_page;data_t data;}view_t;
typedef struct{bool app;unsigned count;}surface_t;
typedef struct{view_t view;surface_t surface;int scene,art;bool surface_active,side_active,images_changed,confirmation_active;char media_source[48],confirmation_prompt[121];int8_t mic_mode;uint32_t hardware_owner,image_revision,media_generation,wasm_revision;}pet_p4_miniapp_render_snapshot_t;
typedef struct{int unused;}pet_p4_miniapp_sprite_pack_t;
static uint32_t g_hw_owner=12;
static struct{view_t view;int8_t mic_mode;bool active,app_host,side_enabled,media;surface_t surface;struct{unsigned wasm_size;}sprites;int side,side_art;char media_source[48],widget_id[48];struct{uint32_t media_generation;}cext;}g_runtime;
static int g_render_host,depth;static uint32_t g_image_revision=17;
static void miniapp_runtime_lock(void){assert(!depth);depth=1;}
static void miniapp_runtime_unlock(void){assert(depth);depth=0;g_runtime.cext.media_generation=99;g_runtime.view.revision=99;g_image_revision=99;g_runtime.sprites.wasm_size=0;}
static uint64_t esp_timer_get_time(void){return 1000000;}
static bool confirmation_locked(char*out,uint64_t now){(void)out;(void)now;assert(depth);return false;}
static bool runtime_host_dashboard(void*r){(void)r;return false;}
static void pet_app_host_render_capture(const char*id,int*host,view_t*view,uint64_t now){(void)id;(void)host;(void)view;(void)now;assert(depth);}
static bool app_surface_locked(surface_t*s,int*host){(void)host;assert(depth);*s=g_runtime.surface;return true;}
static bool surface_images_locked(pet_p4_miniapp_sprite_pack_t*s,uint32_t*r){(void)s;(void)r;assert(depth);return false;}
static void pet_p4_widget_data_view(const char*src,int page,uint64_t now,data_t*out){(void)src;(void)page;(void)now;(void)out;assert(!depth);}
'''+function(text,'pet_p4_miniapp_render_snapshot')+r'''
int main(void){pet_p4_miniapp_render_snapshot_t out={0};pet_p4_miniapp_sprite_pack_t images={0};uint32_t rev=0;
 g_runtime.active=true;g_runtime.mic_mode=20;g_runtime.view.active=true;g_runtime.view.revision=17;g_runtime.cext.media_generation=17;g_runtime.surface.app=true;g_runtime.sprites.wasm_size=128;
 assert(pet_p4_miniapp_render_snapshot(&out,&images,&rev));assert(out.hardware_owner==12&&out.mic_mode==20);assert(out.media_generation==17&&out.view.revision==17&&out.wasm_revision==18&&out.surface_active);
 assert(g_runtime.cext.media_generation==99&&g_runtime.view.revision==99&&!depth);
 assert(!pet_p4_miniapp_render_snapshot(NULL,&images,&rev));return 0;}
'''
    run(tmp_path,code,'snapshot')

def test_production_render_media_gate_polls_until_worker_and_decoder_finish(tmp_path):
    text=(ROOT/'main/pet_p4_renderer.c').read_text();ext=(ROOT/'main/pet_p4_renderer_ext.inc').read_text()
    code=r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#define PET_P4_CLIP 1
#define PET_P4_H264_WORKER_PACK 1
#define PET_P4_APP_PPA_COPY 1
#define PET_P4_APP_COLD_FAST 1
#define PET_P4_APP_CLEAR_OPAQUE_CENTER 1
#define PET_P4_APP_DIRTY_CACHE 1
#define PET_P4_H264_PREFETCH 1
#include "pet_p4_surface.h"
#define PET_PREFETCH_EMPTY 0
#define portENTER_CRITICAL(x) ((void)(x))
#define portEXIT_CRITICAL(x) ((void)(x))
typedef struct{struct{bool active,app_surface;unsigned surface_page;}view;bool surface_active;uint32_t media_generation;pet_surface_t surface;}pet_p4_miniapp_render_snapshot_t;
static struct{uint64_t token;uint32_t generation;}g_clip_lease;
static struct{unsigned decoder_readers;struct{unsigned generation;}owner;int buffer_lease;const char*bytes;}g_clip_entry;
static struct{unsigned phase;}g_h264_prefetch_lifetime;
static int g_clip,g_asset_prepare_mux;static bool release_busy;static bool worker_finished;static unsigned resets,releases,revokes,finishes,decoder_starts;static uint32_t captured;
static bool h264_prefetch_reset(void){resets++;return worker_finished;}
static void renderer_ext_media_snapshot(uint32_t g){captured=g;}
static bool pet_cmedia_unpin_deferred(uint64_t t){assert(t==7&&!g_clip_entry.decoder_readers&&!g_h264_prefetch_lifetime.phase);if(release_busy)return false;releases++;return true;}
static void pet_resources_device_revoke(__typeof__(g_clip_entry.owner) o){assert(o.generation);revokes++;}
static bool pet_resources_device_finish(int lease){(void)lease;finishes++;return true;}
'''+''.join(function((ROOT/'main/pet_p4_surface.c').read_text(),n)+'\n' for n in ('pet_surface_node_viewport','pet_surface_clamp_offset','pet_surface_project'))+function(ext,'renderer_ext_clip_retire')+'\n'+function(text,'renderer_component_media_frame')+r'''
int main(void){
 g_clip_lease.token=7;g_clip_lease.generation=42;g_clip_entry.decoder_readers=1;g_clip_entry.bytes="live";g_clip_entry.owner.generation=1;g_h264_prefetch_lifetime.phase=3;
 pet_p4_miniapp_render_snapshot_t s={.view={.active=true,.app_surface=true,.surface_page=0},.surface_active=true,.media_generation=42,.surface={.count=1,.nodes={{.type=PET_SURFACE_NODE_CLIP,.page=4}}}};
 assert(renderer_component_media_frame(&s)&&captured==42&&!resets);
 s.surface.nodes[0].hidden=true;assert(!renderer_component_media_frame(&s)&&captured==42&&resets==1&&g_clip_lease.token&&!releases);
 /* Main/exit frames must keep calling retire, never offer another decoder. */
 for(unsigned frame=0;frame<4;frame++){bool idle=renderer_component_media_frame(NULL);if(idle)decoder_starts++;assert(!idle&&captured==0&&!decoder_starts&&!releases);}
 worker_finished=true;assert(!renderer_component_media_frame(NULL)&&!releases);
 g_clip_entry.decoder_readers=0;assert(!renderer_component_media_frame(NULL)&&!releases);
 g_h264_prefetch_lifetime.phase=PET_PREFETCH_EMPTY;release_busy=true;
 assert(!renderer_component_media_frame(NULL)&&g_clip_lease.token&&g_clip_entry.bytes&&!releases&&!revokes);
 release_busy=false;bool idle=renderer_component_media_frame(NULL);if(idle)decoder_starts++;
 assert(idle&&decoder_starts==1&&releases==1&&revokes==1&&finishes==1&&!g_clip_lease.token&&!g_clip_entry.bytes);
 assert(renderer_component_media_frame(NULL)&&releases==1);
 s.surface.nodes[0].hidden=false;s.surface.nodes[0].page=1;assert(renderer_component_media_frame(&s)&&captured==42);return 0;
}
'''
    run(tmp_path,code,'retire')
    entry=function(text,'pet_p4_renderer_render')
    assert entry.index('renderer_component_media_frame(NULL)')<entry.index('&& render_asset_pet_frame(')
    assert 'if(!component_media_idle)g_asset_cache_pending=true;' in entry
    app=function(text,'render_miniapp_page')
    assert app.index('renderer_component_media_frame(')<app.index('render_package_app(')


def test_real_install_delete_abort_before_catalog_and_stop_on_publish_failure(tmp_path,monkeypatch):
    import petui_storage_mutation_test as mutations
    original=Path.write_text
    def write(path,source,*args,**kwargs):
        if path.name=='mutation.c':
            source='#define PET_P4_EVENTS 1\n#define PET_P4_SEQUENCE 1\n'+source
            source=source.replace('int counter,button_count;','int cext;int counter,button_count;')
            source=source.replace('assert(held&&!critical);critical=1;','assert(!critical);critical=1;')
            marker='static void widget_install_stage_reset('
            at=source.index(marker)
            adapters=r'''
typedef struct{miniapp_runtime_t *next;bool prepared;}pet_cext_publish_ticket_t;
static bool local_alarm_retire(unsigned slot,const char *id,const miniapp_catalog_item_t *replacement){
 assert(!held && !critical && g_storage_lane.occupied && id && id[0] && commits);
 if(replacement) assert(replacement->slot==slot && !strcmp(replacement->widget_id,id));
 return true; /* This media fixture has no scheduled alarms. */
}
static void pet_cmedia_stage_reset(void) {}
static bool media_fail_prepare,media_fail_commit;static unsigned media_prepares,media_commits,media_aborts,media_removed;static pet_cext_publish_ticket_t *pending;
static bool pet_cmedia_stage_matches(const int*r,char*error,size_t n){(void)r;(void)error;(void)n;return true;}
static bool pet_cmedia_persist(size_t s,uint8_t g,const int*r){(void)s;(void)g;(void)r;assert(!held);return true;}
static bool miniapp_ext_prepare(miniapp_runtime_t *next,size_t slot,uint8_t generation,pet_cext_publish_ticket_t*t){
 (void)slot;(void)generation;assert(!held&&!critical&&!pending&&!commits);media_prepares++;
 if(media_fail_prepare)return false;
 t->next=next;
 t->prepared=true;
 pending=t;
 return true;
}
static bool miniapp_ext_commit(pet_cext_publish_ticket_t*t){assert(held&&!critical&&commits==1&&pending==t&&t->prepared);if(media_fail_commit)return false;media_commits++;pending=NULL;t->prepared=false;return true;}
static bool miniapp_ext_abort(pet_cext_publish_ticket_t*t){assert(pending==t&&t->prepared&&!critical);media_aborts++;pending=NULL;t->prepared=false;return true;}
static void miniapp_ext_installed(const miniapp_runtime_t*r){(void)r;assert(commits==1&&!pending);}
static bool miniapp_ext_hidden_checkpoint_for(const char *id){assert(id&&!held);return true;}
static void miniapp_ext_hidden_release(bool *reserved){(void)reserved;}
static void miniapp_ext_removed(const char*id,size_t slot){(void)id;(void)slot;assert(commits==1&&!pending);media_removed++;}
'''
            source=source[:at]+adapters+source[at:]
            source=source.replace("static bool retire_services(", "static bool local_alarm_retire(unsigned,const char*,const miniapp_catalog_item_t*);\nstatic bool retire_services(")
            source=source.replace("(void)replacement;return true;", "return local_alarm_retire(slot,id,replacement);")
            source=source.replace('static void reset(void){','static void reset(void){\n assert(!pending);media_fail_prepare=media_fail_commit=false;media_prepares=media_commits=media_aborts=media_removed=0;')
            cases=r'''
 // Prepare failure is before the irreversible catalog write and preserves runtime.
 for(unsigned deletion=0;deletion<2;deletion++){
  reset();miniapp_runtime_t old=g_runtime;media_fail_prepare=true;assert(pet_storage_lane_enter(&g_storage_lane));
  bool ok=deletion?remove_component("garden",error,sizeof(error),false):pet_p4_miniapp_install_commit(p,error,sizeof(error));
  assert(!ok&&!commits&&!media_commits&&!media_removed&&!pending&&media_prepares==1);
  assert(!strcmp(g_runtime.widget_id,old.widget_id)&&g_catalog_sequence==20&&g_catalog_count==2&&!g_catalog_recovery_blocked);
  assert(pet_storage_lane_leave(&g_storage_lane));
 }
 // A failed durable write aborts the exact prepared ticket and keeps old media.
 reset();fail_io=5;assert(pet_storage_lane_enter(&g_storage_lane));assert(!pet_p4_miniapp_install_commit(p,error,sizeof(error)));
 assert(media_prepares==1&&media_aborts==1&&!pending&&!media_commits&&!commits&&g_catalog_sequence==20);assert(pet_storage_lane_leave(&g_storage_lane));
 reset();fail_io=2;assert(pet_storage_lane_enter(&g_storage_lane));assert(!remove_component("garden",error,sizeof(error),false));
 assert(media_prepares==1&&media_aborts==1&&!pending&&!media_commits&&!commits&&g_catalog_count==2);assert(pet_storage_lane_leave(&g_storage_lane));
 // Defensive commit failure must not continue runtime/catalog publication or cleanup.
 for(unsigned deletion=0;deletion<2;deletion++){
  reset();media_fail_commit=true;assert(pet_storage_lane_enter(&g_storage_lane));
  bool ok=deletion?remove_component("garden",error,sizeof(error),false):pet_p4_miniapp_install_commit(p,error,sizeof(error));
  assert(!ok&&commits==1&&!media_commits&&!pending&&media_aborts==1&&g_catalog_recovery_blocked);
  assert(g_catalog_sequence==20&&g_catalog_count==2&&!cleanups&&!forgets&&!media_removed&&!strcmp(g_runtime.widget_id,"garden"));
  assert(pet_storage_lane_leave(&g_storage_lane));
 }
'''
            source=source.replace(' assert(locks==unlocks);cJSON_Delete(p);return 0;',cases+'\n assert(locks==unlocks);cJSON_Delete(p);return 0;',1)
        return original(path,source,*args,**kwargs)
    monkeypatch.setattr(Path,'write_text',write)
    mutations._run_real_mutations(tmp_path,False)


def test_real_memory_activation_does_not_publish_after_media_failure(tmp_path):
    text=(ROOT/'main/pet_p4_miniapp.c').read_text()
    code=r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#define PET_P4_CAPABILITY_EXT 1
#define ESP_LOGW(...) ((void)0)
#define ESP_LOGI(...) ((void)0)
typedef struct{int version;}miniapp_runtime_t;
typedef struct{miniapp_runtime_t *next;bool ready;}pet_cext_publish_ticket_t;
static miniapp_runtime_t g_runtime={1};static unsigned g_image_revision=1,g_catalog_selected;
static struct{unsigned slot,package_generation;char widget_id[20];}g_catalog[1];
static bool fail_prepare,fail_commit,g_catalog_recovery_blocked;static unsigned aborted,published;
static bool catalog_entry_visible(size_t i){return !i;}
static bool load_catalog_runtime(size_t i,miniapp_runtime_t*n,char*error,size_t size){(void)i;(void)error;(void)size;n->version=2;return true;}
static bool save_app_runtime(void){return true;}
static bool restore_component_runtime(miniapp_runtime_t*n){(void)n;return true;}
static bool miniapp_ext_prepare(miniapp_runtime_t*n,size_t s,uint8_t g,pet_cext_publish_ticket_t*t){(void)s;(void)g;if(fail_prepare)return false;t->next=n;t->ready=true;return true;}
static bool miniapp_ext_commit(pet_cext_publish_ticket_t*t){assert(t->ready&&g_runtime.version==1);if(fail_commit)return false;t->ready=false;published++;return true;}
static bool miniapp_ext_abort(pet_cext_publish_ticket_t*t){assert(t->ready);t->ready=false;aborted++;return true;}
static void hardware_leave_locked(void){assert(g_runtime.version==1);}
static void miniapp_runtime_lock(void){}
static void miniapp_runtime_unlock(void){}
'''+function(text,'activate_catalog_index_in_memory')+r'''
int main(void){fail_prepare=true;assert(!activate_catalog_index_in_memory(0)&&g_runtime.version==1&&g_image_revision==1&&!published);
 fail_prepare=false;fail_commit=true;assert(!activate_catalog_index_in_memory(0)&&g_runtime.version==1&&g_image_revision==1&&aborted==1);
 fail_commit=false;assert(activate_catalog_index_in_memory(0)&&g_runtime.version==2&&g_image_revision==2&&published==1);return 0;}
'''
    run(tmp_path,code,'memory')


def test_real_prepared_activation_aborts_ticket_on_cancel_or_failure(tmp_path,monkeypatch):
    import petui_cold_activation_test as cold
    original=Path.write_text
    def write(path,source,*args,**kwargs):
        if path.name=='cold.c':
            source='#define PET_P4_CAPABILITY_EXT 1\n'+source
            at=source.index('static bool resume_catalog_index(')
            adapters=r'''
typedef struct{miniapp_runtime_t *next;bool prepared;}pet_cext_publish_ticket_t;
static bool media_fail_prepare,media_fail_commit;static unsigned media_prepares,media_commits,media_aborts;static pet_cext_publish_ticket_t *pending;
static bool miniapp_ext_prepare(miniapp_runtime_t*n,size_t slot,uint8_t gen,pet_cext_publish_ticket_t*t){
 (void)slot;(void)gen;assert((boot||!held)&&!critical&&!pending);media_prepares++;
 if(media_fail_prepare)return false;
 t->next=n;
 t->prepared=true;
 pending=t;
 return true;
}
static bool miniapp_ext_commit(pet_cext_publish_ticket_t*t){assert(held&&!critical&&pending==t&&t->prepared);if(media_fail_commit)return false;pending=NULL;t->prepared=false;media_commits++;return true;}
static bool miniapp_ext_abort(pet_cext_publish_ticket_t*t){assert((boot||!held)&&!critical&&pending==t&&t->prepared);pending=NULL;t->prepared=false;media_aborts++;return true;}
'''
            source=source[:at]+adapters+source[at:]
            source=source.replace('static void reset(void){','static void reset(void){\n assert(!pending);media_fail_prepare=media_fail_commit=false;media_prepares=media_commits=media_aborts=0;')
            cases=r'''
 reset();queue();media_fail_prepare=true;assert(run()==PET_MINIAPP_ACTIVATION_FAILED);
 assert(media_prepares==1&&!media_commits&&!pending&&g_image_revision==4&&!strcmp(g_runtime.widget_id,"old-app")&&!writes);
 reset();queue();media_fail_commit=true;assert(run()==PET_MINIAPP_ACTIVATION_FAILED);
 assert(media_prepares==1&&!media_commits&&media_aborts==1&&!pending&&g_image_revision==4&&!strcmp(g_runtime.widget_id,"old-app")&&!writes);
'''
            source=source.replace(' puts("cold activation production paths: all cases passed");',cases+'\n puts("cold activation production paths: all cases passed");')
        return original(path,source,*args,**kwargs)
    monkeypatch.setattr(Path,'write_text',write)
    cold.test_cold_activation_queue_prepare_publish_cancel_and_faults(tmp_path)


def render_entry_fixture():
    text=(ROOT/'main/pet_p4_renderer.c').read_text()
    code=r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#define ESP_OK 0
#define TAG 0
#define PET_P4_NATIVE_OUTPUT_BUFFER_COUNT 2
#define BSP_LCD_H_RES 1
#define BSP_LCD_V_RES 1
#define PET_P4_UI_WIDTH 1
#define PET_P4_UI_HEIGHT 1
#define ESP_LOGI(...) ((void)0)
#define ESP_LOGD(...) ((void)0)
#define ESP_RETURN_ON_ERROR(e,tag,message) do{int err=(e);if(err)return err;}while(0)
typedef int esp_err_t;
#include "pet_p4_component_card.h"
static bool g_last_component_card_visible;
#define pet_p4_envelope_allowed(...) true
#define draw_component_card(...) ((void)0)
typedef struct{pet_component_card_t component_card;unsigned session_queue_count,asset_revision;bool lan_client_connected,approval_active,asset_transfer_active;}pet_p4_runtime_state_t;
#if __has_include("pet_p4_display_effect.h")
#include "pet_p4_display_effect.h"
// The main and components pages in this 1x1 fixture never own a keyboard.
static unsigned g_wasm_keyboard_view_revision;
static bool g_wasm_keyboard_view_tracks, g_last_keyboard_view;
static const uint8_t *font5x7(char ch){return NULL;}
static bool pet_p4_wasm_keyboard_view_active(unsigned revision, bool frame_tracks){
  assert(0 && "unexpected keyboard query");return false;
}
static void pet_p4_wasm_keyboard_view_draw(unsigned revision, bool frame_tracks, uint16_t *panel,
                                           const uint8_t *(*glyph)(char)){
  assert(0 && "unexpected keyboard drawing");
}
#endif
#include "pet_p4_logical_retention.h"
#define pet_p4_state_usb_client_connected(...) false
typedef struct{const char *page;bool realtime_conversation,component_loading,show_voice_overlay,show_bubble,compact_bubble;}pet_p4_view_model_t;
typedef struct{int unused;}pet_widget_trace_snapshot_t;
static struct{uint64_t start_us,previous_end_us,gap_us,content_us,common_overlay_us,end_us;int ppa;}g_render_trace;
static uint16_t outputs[2][1],*g_native_framebuffers[2]={outputs[0],outputs[1]},*g_native_framebuffer=outputs[0];
static unsigned g_native_framebuffer_index,g_render_trace_frame,g_lcd_skipped,g_lcd_submitted;
static int64_t g_previous_render_ended_us;
static bool g_rendering_boot;
static unsigned loading_frames;
static void render_component_loading(void){ ++loading_frames; }
static bool g_main_appearance_ready,g_last_native_valid,g_app_logical_same,g_asset_cache_pending,g_framebuffer_initialized,g_last_realtime_conversation,g_last_approval_visible,g_session_overlay_cache_valid,g_logged_missing_asset;
static unsigned g_last_decode_us,g_last_h264_pack_us,g_last_h264_convert_us;
static char g_last_render_page[32];static bool worker_idle,init_fail,rotate_fail,lcd_fail;
static unsigned retire_polls,decoder_starts,frames_presented;
static int g_behavior;
static bool renderer_component_media_frame(const void*s){assert(!s);retire_polls++;return worker_idle;}
static int pet_p4_renderer_init(void){return init_fail?7:0;}
static int64_t esp_timer_get_time(void){static int64_t t;return ++t;}
static unsigned elapsed_us_clamped(int64_t a,int64_t b){return b-a;}
#define pet_p4_render_trace_begin(...) ((void)0)
#define ppa_trace_frame_begin(...) ((void)0)
#define pet_widget_trace_snapshot(...) ((void)0)
#define pet_p4_render_trace_observe(...) ((void)0)
#define renderer_cancel_inactive_prepares(...) ((void)0)
#define fill_rect(...) ((void)0)
#define rgb565(...) 0
#define center_art_release(...) ((void)0)
#define instrument_release(...) ((void)0)
#define render_component_center_page(...) ((void)0)
#define render_touch_test_page(...) ((void)0)
static bool g_component_font_active;
#define component_font_begin() (g_component_font_active=true)
static uint32_t hid_ticket_pending;
static unsigned hid_draws,hid_presentations,hid_cancels,app_draws;
static uint32_t pet_p4_miniapp_hid_modal(char prompt[121],uint64_t now){
  if(hid_ticket_pending)strcpy(prompt,"Allow navigation?");
  return hid_ticket_pending;
}
static void render_confirmation_panel(const char *prompt){
  assert(!g_component_font_active && !strcmp(prompt,"Allow navigation?"));
  ++hid_draws;
}
static void pet_p4_miniapp_hid_presented(uint32_t ticket,uint64_t now){
  assert(ticket && ticket==hid_ticket_pending && !lcd_fail);
  ++hid_presentations;
}
static void pet_p4_miniapp_hid_cancel(void){hid_ticket_pending=0;++hid_cancels;}
#define render_miniapp_page(...) (++app_draws)
static bool render_asset_pet_frame(const pet_p4_runtime_state_t*s,const pet_p4_view_model_t*v,uint64_t n,int*frame,int*lcd_frame){(void)s;(void)v;(void)n;assert(worker_idle);*lcd_frame=*frame=decoder_starts++;return true;}
static void pet_p4_behavior_presented_video_frame(int*behavior,int frame,uint64_t ms){(void)ms;assert(behavior==&g_behavior&&frame>=0&&!lcd_fail);frames_presented++;}
static bool g_voice_bar_drawn, g_voice_draft_drawn;
static unsigned voice_draws, voice_clears;
#define draw_standalone_voice_overlay(...) (g_voice_bar_drawn=true, voice_draws++, (void)0)
#define clear_standalone_voice_overlay(...) (voice_clears++, (void)0)
#define pet_compact_underlay_forget(...) ((void)0)
#define main_compact_underlay_prepare(...) ((void)0)
// Overlay drawing is outside this media ownership test.
static bool g_main_bubble_underlay_valid, g_main_frame_has_clean_pet, g_bubble_opacity_allow_blend;
static int g_main_bubble_underlay_top, g_main_bubble_underlay_bottom;
#define main_bubble_underlay_forget(...) ((void)0)
#define main_bubble_underlay_restore(...) ((void)0)
#define main_bubble_underlay_capture_band(...) ((void)0)
#define bubble_dark_glass_style() false
#define PET_P4_SESSION_CARD_BOTTOM 460
#define PET_P4_VOICE_BAR_HEIGHT 76
#define PET_P4_SESSION_CARD_HEIGHT 120
#define PET_P4_SESSION_CARD_GAP 8
#define draw_bubble(...) ((void)0)
#define draw_session_queue(...) ((void)0)
#define pet_p4_miniapp_media_active(...) false
#define pet_p4_miniapp_instrument_config(...) false
#define pet_p4_miniapp_slicing_active(...) false
#define draw_touch_feedback(...) ((void)0)
#define draw_page_indicator(...) ((void)0)
#define draw_connection_banner(...) ((void)0)
#define draw_common_connection(...) ((void)0)
#define draw_boot_diagnostic(...) ((void)0)
#define pet_p4_state_approval_pending(...) false
#define draw_approval_overlay(...) ((void)0)
static int rotate_landscape_to_panel(void){return rotate_fail?8:0;}
#define pet_p4_frame_unchanged(...) false
#define pet_p4_lcd_draw_rgb565(...) (lcd_fail?9:0)
#define ppa_trace_frame_snapshot(...) ((void)0)
#define record_render_performance(a,b,c,d,e,f) ((void)(a),(void)(b),(void)(c),(void)(d),(void)(e),(void)(f))
'''
    return code, function(text,'pet_p4_renderer_render')


def test_actual_render_entry_keeps_polling_and_blocks_main_decoder_on_errors(tmp_path):
    prelude, entry = render_entry_fixture()
    code = prelude + entry + r'''
int main(void){pet_p4_runtime_state_t s={0};pet_p4_view_model_t v={.page="main"};
 for(unsigned frame=0;frame<4;frame++){assert(pet_p4_renderer_render(&s,&v,frame)==0);assert(retire_polls==frame+1&&!decoder_starts&&g_asset_cache_pending);}
 rotate_fail=true;assert(pet_p4_renderer_render(&s,&v,10)==8&&retire_polls==5&&!decoder_starts);
 init_fail=true;assert(pet_p4_renderer_render(&s,&v,11)==7&&retire_polls==6&&!decoder_starts);init_fail=rotate_fail=false;
 worker_idle=true;assert(pet_p4_renderer_render(&s,&v,12)==0&&retire_polls==7&&decoder_starts==1&&!g_asset_cache_pending&&frames_presented==1);
 lcd_fail=true;assert(pet_p4_renderer_render(&s,&v,13)==9&&retire_polls==8&&decoder_starts==2&&frames_presented==1);
 lcd_fail=false;v.page="components";worker_idle=false;
 assert(pet_p4_renderer_render(&s,&v,14)==0&&retire_polls==9&&decoder_starts==2&&frames_presented==1);
 v.page="main";worker_idle=true;v.show_voice_overlay=true;
 assert(pet_p4_renderer_render(&s,&v,15)==0&&voice_draws==1&&!voice_clears);
 worker_idle=false;v.show_voice_overlay=false;
 assert(pet_p4_renderer_render(&s,&v,16)==0&&voice_draws==1&&voice_clears==1);
 assert(pet_p4_renderer_render(&s,&v,17)==0&&voice_clears==1);
 return 0;}
'''
    run(tmp_path,code,'render-entry')


def test_component_hid_requires_visible_successful_display_submission(tmp_path):
    prelude, entry = render_entry_fixture()
    code = prelude + r'''
#undef pet_p4_frame_unchanged
static bool skip_lcd;
#define pet_p4_frame_unchanged(...) skip_lcd
#undef pet_p4_state_approval_pending
#define pet_p4_state_approval_pending(s,n) ((s)->approval_active)
''' + entry + r'''
int main(void){
  pet_p4_runtime_state_t s={0};
  pet_p4_view_model_t v={.page="app"};
  hid_ticket_pending=47;
  lcd_fail=true;
  assert(pet_p4_renderer_render(&s,&v,1)==9 && hid_draws==1 && !hid_presentations);
  lcd_fail=false;
  assert(!pet_p4_renderer_render(&s,&v,2) && hid_draws==2 && hid_presentations==1);
  skip_lcd=true;
  assert(!pet_p4_renderer_render(&s,&v,3) && g_lcd_skipped==1 && hid_presentations==1);
  assert(hid_draws==3 && !app_draws && !hid_cancels);
  skip_lcd=false;
  s.component_card.until_ms=5;
  assert(!pet_p4_renderer_render(&s,&v,4) && !hid_ticket_pending && hid_cancels==1);
  s.approval_active=true;
  hid_ticket_pending=48;
  assert(!pet_p4_renderer_render(&s,&v,5) && !hid_ticket_pending && hid_cancels==2);
  s.approval_active=false;
  v.component_loading=true;
  hid_ticket_pending=49;
  assert(!pet_p4_renderer_render(&s,&v,6) && !hid_ticket_pending && hid_cancels==3);
  assert(hid_draws==3 && hid_presentations==1 && app_draws==3);
  return 0;
}
'''
    run(tmp_path,code,'hid-presentation')


def test_cached_appearance_counts_only_lcd_success_without_completing_selected_action(tmp_path):
    prelude, entry = render_entry_fixture()
    source = (ROOT/'main/pet_p4_renderer.c').read_text()
    # Use the production outputs after decode, with the decoder itself stubbed.
    start = source.index('if (track_selected_asset) *presented_frame = frame;')
    result = source[start:source.index('#if PET_P4_CONVERSATION_VIDEO', start)]
    code = prelude + r'''
#define PET_P4_H264_PREFETCH 1
#define PET_H264_OVERLAP_APPEARANCE 1
#define portENTER_CRITICAL(m) ((void)0)
#define portEXIT_CRITICAL(m) ((void)0)
#define pet_render_counter_increment(p) (++*(p))
static struct { struct {
  unsigned last_loop_gap_ms,completed_clips,last_clip_duration_ms,last_clip_expected_ms;
  unsigned last_clip_source_frames,last_clip_presented_frames;
} prefetch; } g_metrics;
static int g_h264_presented_frame,g_h264_playback_last_frame=-1;
static unsigned g_h264_playback_presented,g_h264_playback_frames=2,g_h264_playback_duration_ms=84;
static uint64_t g_h264_first_presented_ms=1,g_h264_tail_lcd_ms;
static bool g_h264_tail_confirmed,track_selected_asset;
static uint8_t g_h264_worker_packed[2][1];
static struct { uint8_t *data; } g_h264_packed_current={g_h264_worker_packed[0]};
static bool decode_h264(int *presented_frame,int *lcd_h264_frame) {
  int frame=g_h264_presented_frame;
''' + result + r'''
  return true;
}
#define render_asset_pet_frame(s,v,n,f,l) decode_h264(f,l)
#undef pet_p4_frame_unchanged
static unsigned comparisons;
#define pet_p4_frame_unchanged(...) (++comparisons,true)
#define esp_timer_get_time() 100000
''' + entry + r'''
int main(void){
  pet_p4_runtime_state_t s={0}; pet_p4_view_model_t v={.page="main",.realtime_conversation=true};
  worker_idle=true;
  rotate_fail=true;
  assert(pet_p4_renderer_render(&s,&v,1)==8 && g_h264_playback_last_frame==-1);
  rotate_fail=false;
  assert(!pet_p4_renderer_render(&s,&v,2) && g_h264_playback_last_frame==0);
  assert(g_h264_playback_presented==1 && !frames_presented && !comparisons);
  assert(!pet_p4_renderer_render(&s,&v,3) && g_h264_playback_presented==1 && comparisons==1);
  g_h264_presented_frame=1; lcd_fail=true;
  assert(pet_p4_renderer_render(&s,&v,4)==9 && g_h264_playback_last_frame==0);
  assert(!g_h264_tail_confirmed && !frames_presented && g_h264_playback_presented==1);
  lcd_fail=false;
  assert(!pet_p4_renderer_render(&s,&v,5) && g_h264_playback_last_frame==1);
  assert(g_h264_tail_confirmed && g_metrics.prefetch.completed_clips==1);
  assert(g_metrics.prefetch.last_clip_presented_frames==2 && comparisons==1 && !frames_presented);
  track_selected_asset=true;
  assert(!pet_p4_renderer_render(&s,&v,6) && frames_presented==1);
  assert(g_h264_playback_presented==2 && g_metrics.prefetch.completed_clips==1);
  return 0;
}
'''
    run(tmp_path,code,'cached-appearance-lcd')


def test_frame_and_periodic_media_calls_do_not_use_blocking_store_entries():
    ext = (ROOT/'main/pet_p4_renderer_ext.inc').read_text()
    mini = (ROOT/'main/pet_p4_miniapp_ext.inc').read_text()
    assert 'pet_cmedia_unpin(' not in ext
    assert 'pet_cmedia_big_meta_at(' not in ext
    assert 'pet_cmedia_big_tile_at(' not in ext
    assert 'pet_cmedia_clip_pin_at(' not in ext
    periodic = function(mini, 'miniapp_ext_process')
    assert 'pet_cmedia_collect_try()' in periodic
    assert 'pet_cmedia_collect()' not in periodic
    prepare = function(mini, 'miniapp_ext_prepare')
    # Slow storage preparation cannot hold the event/notification bus mutex.
    io = prepare.index('pet_cmedia_prepare(')
    assert prepare.rfind('ext_unlock()', 0, io) > prepare.rfind('ext_lock()', 0, io)


def test_publication_never_waits_for_media_or_model_under_ext():
    source = (ROOT/'main/pet_p4_miniapp_ext.inc').read_text()
    for name in ('miniapp_ext_prepare', 'miniapp_ext_abort', 'miniapp_ext_commit'):
        body = function(source, name)
        import re
        for call in re.finditer(r'pet_cmedia_(?:prepare|abort|commit|generation|collect)\s*\(|miniapp_runtime_lock\s*\(|pet_p4_audio_cext_set\s*\(', body):
            before = body[:call.start()]
            assert before.rfind('ext_unlock()') > before.rfind('ext_lock()'), (name, call[0])
    prepare = function(source, 'miniapp_ext_prepare')
    assert 'g_ext_pending_publish == ticket && g_ext_publish_phase == EXT_PUBLISH_PREPARING' in prepare


def test_realtime_transition_keeps_clean_pet_and_captions_without_frames(tmp_path):
    """Exercise the production transition, underlay and repaint gate with marked pixels."""
    text = (ROOT/'main/pet_p4_renderer.c').read_text()
    prelude, entry = render_entry_fixture()
    # Stub only hardware and painted shapes. Track pet, old queue, modal, text and USB separately.
    code = prelude + r'''
#define PET_P4_CONVERSATION_VIDEO 1
#include "pet_p4_h264_packed.h"
#undef PET_P4_UI_HEIGHT
#define PET_P4_UI_HEIGHT 480
static uint16_t g_framebuffer[480], clean[480], saved[480], *g_jpeg_output=clean;
static uint16_t *g_main_bubble_underlay=saved;
static size_t g_jpeg_output_capacity=sizeof(clean);
static bool g_h264_rgb_cached=true,g_main_bubble_underlay_alloc_failed,dark;
static unsigned rgb_copies,conversions,captions;
static int g_h264_presented_frame=0,slot=1;
static const char *g_h264_presented_path="pet";
static pet_h264_packed_view_t g_h264_packed_current;
static struct {bool valid;unsigned revision;int source_slot;uint64_t storage_epoch,cancel_epoch;const char *fs_path;}
  g_conversation_animation;
static bool g_asset_prepare_suspended,ready;
static uint64_t g_asset_prepare_storage_epoch=1,g_asset_prepare_cancel_epoch=1;
#define portENTER_CRITICAL(m) ((void)0)
#define portEXIT_CRITICAL(m) ((void)0)
#define pet_p4_asset_active_slot() slot
#define h264_frame_supports_ppa_yuv420(...) false
#define scale_h264_frame_ppa(...) false
#define scale_h264_packed_cpu(front) (conversions++,memcpy(g_framebuffer,clean,sizeof(clean)))
#define copy_appearance_rgb565(to,from,size) (rgb_copies++,memcpy(to,from,size))
#define heap_caps_malloc(...) (assert(0),NULL)
#define ESP_LOGW(...) ((void)0)
#undef main_bubble_underlay_forget
#undef main_bubble_underlay_restore
#undef main_bubble_underlay_capture_band
#undef bubble_dark_glass_style
#define bubble_dark_glass_style() dark
#undef fill_rect
#define fill_rect(...) memset(g_framebuffer,0,sizeof(g_framebuffer))
#undef draw_common_connection
#define draw_common_connection(...) (g_framebuffer[0]=42)
#undef draw_session_queue
#define draw_session_queue(s,n) do {if ((s)->session_queue_count) g_framebuffer[150]=77;} while(0)
#undef draw_bubble
#define draw_bubble(s,v,n) do {if ((v)->realtime_conversation && (v)->show_bubble) { \
  assert(g_framebuffer[150]!=77 && g_framebuffer[100]!=99); \
  assert(g_main_appearance_ready || !g_bubble_opacity_allow_blend); \
  g_framebuffer[400]=++captions+100;}} while(0)
#undef pet_p4_state_approval_pending
#define pet_p4_state_approval_pending(s,n) ((s)->approval_active)
#undef draw_approval_overlay
#define draw_approval_overlay(s,n) do {if ((s)->approval_active) g_framebuffer[100]=99;} while(0)
static bool decode(const pet_p4_runtime_state_t *s,int *frame) {
  if (!ready) {g_asset_cache_pending=true;return false;}
  *frame=decoder_starts++;
  g_conversation_animation.valid=true;
  g_conversation_animation.revision=s->asset_revision;
  g_conversation_animation.source_slot=slot;
  g_conversation_animation.storage_epoch=g_asset_prepare_storage_epoch;
  g_conversation_animation.cancel_epoch=g_asset_prepare_cancel_epoch;
  g_conversation_animation.fs_path="pet";
  g_h264_packed_current.data=(const uint8_t*)clean;
  memcpy(g_framebuffer,clean,sizeof(clean));
  return true;
}
#define render_asset_pet_frame(s,v,n,f,t) decode(s,f)
'''
    code += '\n'.join(function(text,n) for n in (
        'main_bubble_underlay_forget', 'main_bubble_underlay_restore',
        'main_bubble_underlay_capture_band', 'conversation_pet_current', 'restore_conversation_pet'))
    code += '\n' + entry + r'''
static unsigned tick;
static pet_p4_runtime_state_t s={.asset_revision=3};
static pet_p4_view_model_t v={.page="main"};
static void frame(void){
  unsigned old=captions;
  assert(pet_p4_renderer_render(&s,&v,++tick*66)==0);
  assert(g_framebuffer[0]==42);
  if(v.realtime_conversation)assert(captions==old+1 && g_framebuffer[400]==captions+100);
}
int main(void){
  worker_idle=true;
  for(unsigned i=0;i<480;i++)clean[i]=11;
  for(unsigned pass=0;pass<2;pass++){
    dark=pass;ready=true;g_h264_rgb_cached=!pass;
    v.realtime_conversation=false;v.show_bubble=false;
    s.session_queue_count=3;s.approval_active=!pass;
    frame();assert(g_framebuffer[150]==77 && (pass || g_framebuffer[100]==99));
    s.approval_active=false;ready=false;v.realtime_conversation=v.show_bubble=true;
    unsigned submitted=frames_presented;
    frame();
    assert(g_framebuffer[150]==11 && g_framebuffer[100]==11 && g_framebuffer[200]==11);
    g_h264_packed_current.data=NULL; /* decoder retires the old stream */
    for(unsigned n=0;n<150;n++){
      frame();
      assert(g_main_appearance_ready && g_framebuffer[200]==11 && g_framebuffer[150]==11);
    }
    assert(rgb_copies==1 && conversions==pass && frames_presented==submitted);
    v.realtime_conversation=v.show_bubble=false;s.session_queue_count=0;
    frame();assert(g_framebuffer[400]==11 && g_framebuffer[150]==11);
    ready=true;frame();assert(frames_presented==submitted+1);
  }
  dark=false;
  for(unsigned change=0;change<7;change++){
    ready=true;v.realtime_conversation=v.show_bubble=false;frame();
    if(change==0)s.asset_revision++;
    if(change==1)slot++;
    if(change==2)g_asset_prepare_storage_epoch++;
    if(change==3)g_asset_prepare_cancel_epoch++;
    if(change==4)g_asset_prepare_suspended=true;
    if(change==5)s.asset_transfer_active=true;
    if(change==6)g_conversation_animation.valid=false;
    ready=false;v.realtime_conversation=v.show_bubble=true;
    frame();frame();
    assert(!g_main_appearance_ready && g_framebuffer[200]==0);
    g_asset_prepare_suspended=false;s.asset_transfer_active=false;
  }
  ready=true;frame();assert(g_main_appearance_ready && g_framebuffer[200]==11);
  return 0;
}
'''
    run(tmp_path,code,'conversation-handoff')


def test_component_startup_shows_loading_before_catalog_is_readable(tmp_path):
    prelude, entry = render_entry_fixture()
    code = prelude + entry + r'''
int main(void){
  pet_p4_runtime_state_t s={0};
  pet_p4_view_model_t v={.page="main",.component_loading=true};
  g_rendering_boot=true;
  assert(!pet_p4_renderer_render(&s,&v,1));
  assert(loading_frames==1 && !decoder_starts);
  return 0;
}
'''
    run(tmp_path, code)
