"""Actual native adapter/lifetime/pixel regressions; no RTOS, USB or sound."""
from pathlib import Path
import subprocess
from p4_render_trace_test import function
ROOT=Path(__file__).resolve().parents[1]

def compile_run(tmp_path,code,name):
    source=tmp_path/(name+'.c');source.write_text(code);exe=tmp_path/name
    subprocess.run(['cc','-std=c11','-O2','-Wall','-Wextra','-Werror','-Wno-misleading-indentation',
      '-fsanitize=address,undefined','-I',str(ROOT/'main'),str(source),
      *([str(ROOT/'main/pet_p4_resources.c')] if name=='adapter' else []),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True,timeout=35)

def test_automatic_video_switch_waits_for_the_last_displayed_frame(tmp_path):
    assets = (ROOT / 'main/pet_p4_assets.c').read_text()
    catalog = '\n'.join(function(assets, name) for name in (
        'pet_p4_asset_catalog_find_exact', 'pet_p4_asset_catalog_count_prefix',
        'pet_p4_asset_catalog_nth_prefix',
    ))
    compile_run(tmp_path, r'''
#include <assert.h>
#include "pet_p4_behavior.c"
''' + catalog + r'''
static pet_p4_asset_catalog_t catalog = {.count = 6, .entries = {
    {.family = "idle.wandering", .frames = 75, .duration_ms = 5000},
    {.family = "idle.default", .frames = 75, .duration_ms = 5000},
    {.family = "touch.what", .frames = 75, .duration_ms = 5000},
    {.family = "working", .frames = 75, .duration_ms = 5000},
    {.family = "working.thinking", .frames = 75, .duration_ms = 5000},
    {.family = "welcome", .frames = 150, .duration_ms = 10000},
}};

int main(void) {
    pet_p4_behavior_t view;
    pet_p4_behavior_init(&view);
    catalog.count = 5;
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 100, true) == 0);
    assert(view.play_video_once);
    pet_p4_behavior_presented_video_frame(&view, 0, 250);
    pet_p4_behavior_presented_video_frame(&view, 47, 5050);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 5100, true) == 0);
    assert(pet_p4_behavior_video_target_frame(&view, 75, 5000, 5100) == 48);
    pet_p4_behavior_presented_video_frame(&view, 73, 6500);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 6600, true) == 0);
    pet_p4_behavior_presented_video_frame(&view, 74, 6650);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 6700, true) == 1);
    assert(view.selected_since_ms == 6700 && view.presented_video_frame == -1);

    /* A stalled decoder or a repeated restart cannot keep a clip selected. */
    pet_p4_behavior_presented_video_frame(&view, 0, 6750);
    pet_p4_behavior_presented_video_frame(&view, 1, 6850);
    pet_p4_behavior_presented_video_frame(&view, 0, 11650);
    pet_p4_behavior_presented_video_frame(&view, 1, 11700);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 11700, true) == 0);
    assert(pet_p4_behavior_select_video(&view, &catalog, "touch.what", 2, 11800, true) == 2);
    pet_p4_behavior_presented_video_frame(&view, 0, 12000);
    pet_p4_behavior_presented_video_frame(&view, 59, 16800);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 16800, true) == 2);
    assert(pet_p4_behavior_select_video(&view, &catalog, "working", 2, 16850, true) == 3);
    assert(view.play_video_once);

    assert(pet_p4_behavior_select_video(&view, &catalog, "touch.what", 2, 16900, true) == 2);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 16950, false) == 0);

    catalog.count = 6;
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 4, 17000, true) == 5);
    pet_p4_behavior_presented_video_frame(&view, 0, 17200);
    pet_p4_behavior_presented_video_frame(&view, 149, 26950);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 4, 27000, true) == 5);
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 4, 27200, true) == 0);
    assert(pet_p4_behavior_select_video(&view, &catalog, "welcome", 4, 27250, false) == 5);
    assert(!view.play_video_once);

    /* The existing cue selector still observes elapsed lifecycle time. */
    pet_p4_behavior_t cues;
    pet_p4_behavior_init(&cues);
    catalog.count = 5;
    assert(pet_p4_behavior_select(&cues, &catalog, "idle", 2, 100) == 0);
    assert(pet_p4_behavior_select(&cues, &catalog, "idle", 2, 5100) == 1);

    /* A single looping clip also reaches the tail before restarting. */
    pet_p4_behavior_init(&view);
    catalog.count = 1;
    assert(pet_p4_behavior_select_video(&view, &catalog, "idle", 2, 100, true) == 0);
    assert(!view.play_video_once);
    assert(pet_p4_behavior_video_target_frame(&view, 75, 5000, 250) == 0);
    pet_p4_behavior_presented_video_frame(&view, 0, 250);
    assert(pet_p4_behavior_video_target_frame(&view, 75, 5000, 5200) == 1);
    pet_p4_behavior_presented_video_frame(&view, 73, 6550);
    assert(pet_p4_behavior_video_target_frame(&view, 75, 5000, 6600) == 74);
    pet_p4_behavior_presented_video_frame(&view, 74, 6610);
    assert(pet_p4_behavior_video_target_frame(&view, 75, 5000, 6650) == 0);
    pet_p4_behavior_presented_video_frame(&view, 0, 6660);
    assert(view.first_video_frame_ms == 6660);
    assert(pet_p4_behavior_video_target_frame(&view, 75, 5000, 6710) == 0);
    return 0;
}
''', 'video_sequence')

def test_exact_prefetch_lifetime_cannot_retire_active_workers_consumers_or_newer_jobs(tmp_path):
    compile_run(tmp_path,r'''
#include "pet_p4_prefetch_lifetime.h"
#include <assert.h>
#include <string.h>
int main(void){
 pet_prefetch_lifetime_t p={0};pet_prefetch_ticket_t t={0};assert(pet_prefetch_init(&p));
 assert(!pet_prefetch_init(&p));assert(!pet_prefetch_offer(&p,0,&t));
 assert(pet_prefetch_offer(&p,1,&t));pet_prefetch_lifetime_t copy=p;
 assert(!pet_prefetch_exact((pet_prefetch_ticket_t){&copy,t.serial}));
 assert(!pet_prefetch_retire(&p));assert(!pet_prefetch_take(t,1));assert(!pet_prefetch_release(t));
 bool execute=false;assert(pet_prefetch_claim(t,&execute)&&execute);assert(!pet_prefetch_retire(&p));
 assert(pet_prefetch_cancel(t));assert(!pet_prefetch_retire(&p));assert(!pet_prefetch_take(t,1));
 assert(pet_prefetch_complete(t,true));assert(p.phase==PET_PREFETCH_DISCARDED);assert(!pet_prefetch_take(t,1));
 assert(pet_prefetch_retire(&p));pet_prefetch_ticket_t next={0};assert(pet_prefetch_offer(&p,2,&next));
 assert(!pet_prefetch_cancel(t)&&!pet_prefetch_complete(t,true));
 assert(pet_prefetch_claim(next,&execute)&&execute);assert(pet_prefetch_complete(next,true));
 assert(!pet_prefetch_take(next,1));assert(pet_prefetch_take(next,2));
 assert(pet_prefetch_cancel(next));assert(!pet_prefetch_retire(&p));assert(pet_prefetch_release(next));
 assert(p.phase==PET_PREFETCH_DISCARDED&&pet_prefetch_retire(&p));
 for(unsigned i=0;i<100000;i++){
   t=(pet_prefetch_ticket_t){0};assert(pet_prefetch_offer(&p,(uint64_t)i+3,&t));
   if(i%3==0)assert(pet_prefetch_cancel(t));
   assert(pet_prefetch_claim(t,&execute));assert(execute==(i%3!=0));
   assert(pet_prefetch_complete(t,execute));
   if(execute){assert(pet_prefetch_take(t,(uint64_t)i+3));assert(!pet_prefetch_retire(&p));assert(pet_prefetch_release(t));}
   assert(pet_prefetch_retire(&p));
 }
 p.serial=UINT64_MAX;t=(pet_prefetch_ticket_t){0};assert(!pet_prefetch_offer(&p,1,&t));
 return 0;
}
''','lifetime')

def test_actual_packed_fallback_matches_original_i420_full_pixels_padding_alignment_and_scaling(tmp_path):
    text=(ROOT/'main/pet_p4_renderer.c').read_text()
    native=(ROOT/'main/pet_p4_h264_prefetch.inc').read_text()
    code=r'''
#include "pet_p4_h264_packed.h"
#include "pet_p4_h264_pack_word.h"
#include <assert.h>
#include <stdlib.h>
#include <string.h>
#define PET_P4_UI_WIDTH 640
#define PET_P4_UI_HEIGHT 480
typedef struct {const uint8_t *plane_y,*plane_u,*plane_v;uint8_t *packed;size_t packed_stride;int src_w,src_stride,row_begin,row_end;}pet_p4_h264_pack_job_t;
static uint16_t framebuffer[640*480],reference[640*480];static uint16_t *g_framebuffer=framebuffer;
#include "pet_p4_asset_layout.h"
static uint16_t rgb565(uint8_t r,uint8_t g,uint8_t b){return (uint16_t)(((r&248U)<<8)|((g&252U)<<3)|(b>>3));}
'''+function(text,'clamp_u8')+function(text,'pack_h264_i420_rows')+function(text,'scale_h264_frame_cpu')+function(native,'scale_h264_packed_cpu')+r'''
int main(void){
 unsigned random=9284127;const int widths[]={2,6,16,30,62,318,640},heights[]={2,6,14,48,240,480};
 for(unsigned i=0;i<7;i++)for(unsigned j=0;j<6;j++)for(unsigned alignment=0;alignment<4;alignment++)for(int padding=0;padding<3;padding++){
  int w=widths[i],h=heights[j],stride=w+padding*2,storage_h=h+padding*2;
  size_t source_size=(size_t)stride*storage_h*3/2,packed_stride=(size_t)w*3/2+padding,packed_size=packed_stride*storage_h;
  uint8_t *source=malloc(source_size+8),*packed=malloc(packed_size+16);assert(source&&packed);
  memset(packed,0xa5,packed_size+16);
  for(size_t n=0;n<source_size+8;n++){random=random*1664525U+1013904223U;source[n]=(uint8_t)(random>>24);}
  uint8_t *original=malloc(source_size+8);assert(original);memcpy(original,source,source_size+8);
  uint8_t *in=source+alignment,*out=packed+8;
  pet_p4_h264_pack_job_t job={in,in+(size_t)stride*storage_h,in+(size_t)stride*storage_h*5/4,out,packed_stride,w,stride,0,storage_h/2};
  pack_h264_i420_rows(&job);job.row_begin=storage_h/2;job.row_end=storage_h;pack_h264_i420_rows(&job);
  pet_h264_packed_view_t view={0};assert(pet_h264_packed_view_init(&view,out,packed_size,packed_stride,w,h,storage_h));
  scale_h264_frame_cpu(in,w,h,stride,storage_h);memcpy(reference,framebuffer,sizeof(reference));
  memset(framebuffer,0xff,sizeof(framebuffer));scale_h264_packed_cpu(&view);
  assert(!memcmp(reference,framebuffer,sizeof(reference)));assert(!memcmp(original,source,source_size+8));
  for(unsigned n=0;n<8;n++)assert(packed[n]==0xa5&&packed[packed_size+8+n]==0xa5);
  for(int row=0;row<storage_h;row++)for(size_t n=(size_t)w*3/2;n<packed_stride;n++)assert(out[(size_t)row*packed_stride+n]==0xa5);
  pet_h264_packed_view_t previous=view;
  assert(!pet_h264_packed_view_init(&view,out,packed_size-1,packed_stride,w,h,storage_h));assert(!memcmp(&view,&previous,sizeof(view)));
  assert(!pet_h264_packed_view_init(&view,out,SIZE_MAX,SIZE_MAX,w,h,storage_h));
  free(original);free(source);free(packed);
 }
 return 0;
}
'''
    compile_run(tmp_path,code,'pixels')

def test_actual_adapter_pins_native_readers_cancels_safely_and_never_shows_future_frames(tmp_path):
    source=(ROOT/'main/pet_p4_renderer.c').read_text()
    declarations=source[source.index('static esp_h264_dec_handle_t g_h264_decoder;'):source.index('static uint8_t *g_h264_ppa_input;')]
    declarations+='\nstatic uint8_t *g_h264_ppa_input;static size_t g_h264_ppa_input_capacity;static char g_h264_fs_path[80];\n'
    declarations+=source[source.index('typedef struct {\n  uint8_t *bytes;'):source.index('static bool h264_stream_has_single_slice_access_units(')]
    functions='\n'.join(function(source,name) for name in (
        'asset_prepare_audio_busy','asset_prepare_current','asset_cache_release','pet_p4_renderer_cancel_asset_preparation',
        'pet_p4_renderer_set_asset_preparation_suspended','reset_h264_decoder','reset_h264_decoder_traced',
        'start_h264_decoder_role','decode_next_h264_frame_role'))
    code=(ROOT/'tests/p4_h264_prefetch_adapter_test.c').read_text().replace('/* ACTUAL_DECLARATIONS */',declarations).replace('/* ACTUAL_FUNCTIONS */',functions)
    # The role helpers use the original measured-reset entry only in the
    # legacy wrapper, which is covered by the unchanged replay/trace tests.
    compile_run(tmp_path,code,'adapter')


def test_diagnostics_poll_does_not_force_repeat_of_pending_video(tmp_path):
    protocol = (ROOT/'main/pet_p4_protocol.c').read_text()
    update = protocol.split('} else if (pet_p4_diagnostics_handle_topic_with_reply(', 1)[1]
    update = update.split(')) {', 1)[1].split('} else if (pet_p4_ota_handle_topic(', 1)[0]
    main = (ROOT/'main/pet_p4_main.c').read_text()
    schedule = main[main.index('    const bool defer_repeat = main_page'):].split(
        '    if (lcd_err == ESP_OK && transfer_active', 1)[0]
    compile_run(tmp_path, r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
typedef struct { uint64_t last_update_ms; } state_t;
static state_t g_state = {40};
static void received(state_t *state, const char *topic) {
    (void) topic;
''' + update + r'''
}
#define pet_p4_renderer_appearance_frame_pending() pending
#define pet_p4_renderer_appearance_frame_due(now) ready
#define pet_p4_state_touch_feedback_active(state, now) touch
static bool due(uint64_t since_render, bool pending, bool ready, bool touch, bool timed_overlay) {
    const uint64_t last_rendered_update_ms = 40, render_interval = 33;
    const bool main_page = true;
''' + schedule + r'''
    return render_due;
}
int main(void) {
    received(&g_state, "diagnostics/query");
    assert(!due(50,true,false,false,false));
    assert(due(51,true,true,false,false));    // completed decode
    assert(due(51,false,false,false,false));  // cancelled decode
    assert(due(51,true,false,true,false));    // real touch
    assert(due(66,true,false,false,true));    // timed overlay
    assert(due(120,true,false,false,false));  // bounded fallback
    received(&g_state, "diagnostics/touch-test");
    assert(!due(32,true,false,false,false));
    assert(due(33,true,false,false,false));   // mutating diagnostics
    return 0;
}
''','poll')


def test_real_conversation_overlap_retains_front_through_retry_and_wrap(tmp_path):
    from p4_h264_early_offer_test import _program
    from p4_main_frame_test import CHAIN
    source = (ROOT/'main/pet_p4_renderer.c').read_text()
    # Reuse the interleaving seam that runs the next job during conversion,
    # with the shipping staged-offer path, not the global early-offer switch.
    harness = _program(True).split('static bool harness_frame(', 1)[0]
    harness = harness.replace('static bool pet_p4_audio_conversation_active(void){return false;}', r'''
static bool ready;
static bool pet_p4_audio_conversation_active(void){return playback_busy;}
static bool pet_p4_audio_conversation_video_ready(void){return ready;}
static bool pet_p4_audio_ptt_video_ready(void){return false;}
#define g_jpeg_output_dma_compatible true
#define app_frame_copy_ppa(...) assert(!"packed front must not need an RGB cache copy")
#define pet_p4_lcd_video_worker(active) ((void)(active))
''')
    code = harness + r'''
typedef struct {bool realtime_conversation;} pet_p4_view_model_t;
''' + function(source,'appearance_overlap_allowed') + r'''
static const pet_p4_view_model_t conversation={true},normal={false};
static bool step_overlap(bool overlap){
  pet_p4_asset_selection_t asset={.width=16,.height=16,.frames=3};
  h264_frame_offer_begin();
  bool ok=render_h264_asset_frame_async(&asset,"cached",&g_asset_cache[0],126,overlap);
  if(!ok && overlap && ready) {
    // Dispatch the first decode before the compositor and LCD work.
    assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_QUEUED);
    assert(!g_h264_frame_offer.pending && g_asset_cache[0].decoder_readers==1);
  }
  h264_frame_offer_end(true);
  return ok;
}
static bool step(bool selected){
  return step_overlap(appearance_overlap_allowed(selected,&conversation));
}
int main(void){
  g_asset_prepare_task=1;g_h264_pack_task=2;g_h264_pack_done=(void*)&g_h264_pack_done;
  fresh_source();
  assert(appearance_overlap_allowed(true,&normal) && !appearance_overlap_allowed(false,&normal));
  assert(!appearance_overlap_allowed(true,&conversation) && !appearance_overlap_allowed(false,&conversation));
  pet_resource_realtime_t audio={0};
  assert(pet_resources_realtime_begin(&broker,&audio)==PET_RESOURCE_OK);
  ready=playback_busy=true;
  assert(pet_resources_realtime_video_ready(&broker,audio,true));
  assert(appearance_overlap_allowed(true,&conversation) && appearance_overlap_allowed(false,&conversation));
  ready=false;
  assert(!step_overlap(true) && !pet_p4_renderer_appearance_frame_pending());
  assert(!g_asset_cache[0].decoder_readers && g_h264_prefetch_lifetime.phase==PET_PREFETCH_EMPTY);
  ready=true;
  assert(!step(true) && pet_p4_renderer_appearance_frame_pending());
  assert(!step(true) && pet_p4_renderer_appearance_frame_pending());
  assert(h264_prefetch_worker());
  // No timeline exists yet. Do not defer frame zero until the 120 ms watchdog.
  assert(!pet_p4_renderer_appearance_frame_pending() && !g_h264_first_presented_ms);
  assert(step(true) && overlapped_jobs==1 && g_h264_presented_frame==0);
  assert(queued_during_render && !g_h264_rgb_cached && !g_asset_cache[0].decoder_readers);
  const uint8_t *front=g_h264_packed_current.data;
  assert(front!=g_h264_prefetch_job.packed && g_h264_prefetch_job.frame==1);
  uint64_t start=g_h264_first_presented_ms;
  now_us=(start+42)*1000;
  // Frame zero failed scanout. Even if the requested action becomes a fallback,
  // the ready frame must wait until the old front has been retried successfully.
  assert(step(false) && g_h264_packed_current.data==front && g_h264_presented_frame==0);
  assert(overlapped_jobs==1 && !pet_p4_renderer_appearance_frame_due(start+42));
  g_h264_playback_last_frame=0;
  assert(pet_p4_renderer_appearance_frame_pending());
  assert(!pet_p4_renderer_appearance_frame_due(start+41) && pet_p4_renderer_appearance_frame_due(start+42));
  assert(step(false) && g_h264_presented_frame==1 && g_h264_packed_current.data!=front);
  g_h264_playback_last_frame=1;
  now_us=(start+84)*1000;
  assert(step(false) && g_h264_presented_frame==2 && g_h264_prefetch_job.frame==0);
  now_us=(start+126)*1000;
  assert(step(false) && g_h264_presented_frame==2);
  g_h264_playback_last_frame=2;g_h264_tail_confirmed=true;
  assert(step(false) && g_h264_presented_frame==0 && !g_h264_tail_confirmed);
  assert(overlapped_jobs==4 && !g_h264_rgb_cached && !g_asset_cache[0].decoder_readers);
  // Audio readiness can change between choosing overlap and publishing frame 2.
  g_h264_playback_last_frame=0;
  start=g_h264_first_presented_ms;
  now_us=(start+42)*1000;
  bool overlap=appearance_overlap_allowed(true,&conversation);
  ready=false;
  assert(overlap && step_overlap(overlap) && g_h264_presented_frame==1);
  g_h264_playback_last_frame=1;
  assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_EMPTY && !g_asset_cache[0].decoder_readers);
  assert(!pet_p4_renderer_appearance_frame_pending() && overlapped_jobs==4);
  // Retry the same next frame without waiting for the 120 ms repeat timeout.
  ready=true;
  now_us=(start+75)*1000;
  assert(step(true) && g_h264_presented_frame==1 && overlapped_jobs==5);
  assert(pet_p4_renderer_appearance_frame_pending() && g_h264_prefetch_job.frame==2);
  assert(!pet_p4_renderer_appearance_frame_due(start+83) && pet_p4_renderer_appearance_frame_due(start+84));
  pet_p4_renderer_cancel_asset_preparation();
  assert(!pet_p4_renderer_appearance_frame_pending() && !pet_p4_renderer_appearance_frame_due(start+84));
  ready=playback_busy=false;
  assert(pet_resources_realtime_finish(&broker,audio));
  fresh_source();asset_cache_release(&g_asset_cache[0]);free(g_h264_work_stream);
  return 0;
}
'''
    flags = [*CHAIN,'PET_P4_H264_PREFETCH','PET_P4_H264_WORKER_PACK','PET_P4_SYSTEM_WIFI',
             'PET_P4_CONVERSATION_VIDEO','PET_P4_H264_SERIAL_DECODE']
    compile_run(tmp_path,''.join(f'#define {flag} 1\n' for flag in flags)+code,'adapter')


def test_first_ready_call_bypasses_only_the_previous_page_interval(tmp_path):
    main = (ROOT / 'main/pet_p4_main.c').read_text()
    start = main.rindex('const bool main_page =', 0, main.index('const uint64_t since_render ='))
    gate = main[start:main.index('bool test_notice =', start)]
    compile_run(tmp_path, r'''
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#define PET_P4_CONVERSATION_VIDEO 1
#define PET_P4_MAIN_RENDER_INTERVAL_MS 50
#define ESP_OK 0
#define pet_p4_miniapp_slicing_active() false
#define pet_p4_miniapp_media_surface_animated() false
#define pet_p4_conversation_active(state) true
#define pet_p4_renderer_appearance_animating() true
#define pet_p4_renderer_appearance_frame_pending() pending
#define pet_p4_renderer_appearance_frame_due(t) false
#define pet_p4_state_approval_pending(state,t) false
#define pet_component_card_visible(card,t) false
#define pet_p4_test_message_visible(state,t) false
#define pet_p4_state_touch_feedback_active(state,t) false
#define pet_p4_audio_conversation_video_ready() ready
#define pet_p4_renderer_conversation_tick(active,t) interval
#define snapshot_render_state_locked(active) assert(active)
static bool rtc_render_seen;
static uint64_t elapsed_in_input;
#define esp_timer_get_time() ((now_ms + elapsed_in_input) * 1000ULL)
static bool tick(bool ready, bool pending, unsigned interval, bool transfer_active, uint64_t elapsed) {
    uint64_t now_ms = 9000 + elapsed;
    const uint64_t last_render_ms = 9000, last_rendered_update_ms = 0;
    const struct { const char *screen_page; uint64_t last_update_ms; } g_state = {"main", 0};
    const int lcd_err = 0;
    const bool preserve_slot_frame = false;
    bool render_transfer_frame = false;
    uint64_t last_transfer_render_ms = 0;
''' + gate + r'''
      return true;
    }
    assert(render_transfer_frame == transfer_active);
    return false;
}
int main(void) {
    assert(!tick(false, false, 33, false, 1));
    assert(!tick(true, false, 33, true, 1));
    assert(!tick(true, true, 33, false, 1));
    assert(!tick(true, false, 50, false, 1));
    assert(tick(true, false, 33, false, 1));
    assert(!tick(true, false, 33, false, 32));
    elapsed_in_input = 2;
    assert(tick(true, false, 33, false, 32));
    assert(!tick(true, false, 50, false, 32));
    elapsed_in_input = 0;
    assert(tick(true, false, 33, false, 33));
    assert(!tick(true, true, 33, false, 45));
    assert(!tick(false, false, 33, false, 1));
    assert(tick(true, false, 33, false, 1));
}
''', 'call-start')
