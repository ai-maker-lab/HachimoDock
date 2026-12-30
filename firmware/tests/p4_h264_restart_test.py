"""Run the staged RTC codec replacement against the actual adapter and broker."""
from p4_h264_early_offer_test import _program
from p4_h264_prefetch_test import compile_run
from p4_main_frame_test import CHAIN


def test_restart_decodes_frame_zero_in_the_same_worker_visit(tmp_path):
    # The harness runs a queued worker even during conversion, so a failed LCD
    # submission exercises the old front and the new ready frame concurrently.
    harness = _program(True).split('static bool harness_frame(', 1)[0]
    harness = harness.replace('static bool pet_p4_audio_conversation_active(void){return false;}', r'''
static bool pet_p4_audio_conversation_active(void){return playback_busy;}
static bool pet_p4_audio_conversation_video_ready(void){return playback_busy;}
static bool pet_p4_audio_ptt_video_ready(void){return false;}
#define g_jpeg_output_dma_compatible false
#define app_frame_copy_ppa(...) assert(0)
#define pet_p4_lcd_video_worker(active) ((void)(active))
''')
    code = harness + r'''
static bool render(const char *path) {
  pet_p4_asset_selection_t asset={.width=16,.height=16,.frames=3};
  h264_frame_offer_begin();
  bool ok=render_h264_asset_frame_async(&asset,path,&g_asset_cache[0],126,true);
  h264_frame_offer_end(true);
  assert(!g_h264_frame_offer.pending && !g_h264_frame_offer.active);
  return ok;
}
static void queued(const char *path) {
  assert(!render(path) && g_asset_cache_pending);
  assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_QUEUED);
  assert(g_h264_prefetch_job.source==&g_asset_cache[0] && g_asset_cache[0].decoder_readers==1);
  assert(g_h264_prefetch_job.restart && g_h264_prefetch_job.frame==0);
  assert(!strcmp(path,g_h264_prefetch_job.path));
}
int main(void) {
  g_asset_prepare_task=1;g_h264_pack_task=2;g_h264_pack_done=(void*)&g_h264_pack_done;
  fresh_source();
  queued("old");
  assert(h264_prefetch_worker() && g_h264_decoder);
  pet_resource_realtime_t call={0},other={0};
  assert(pet_resources_realtime_begin(&broker,&call)==PET_RESOURCE_OK);
  assert(pet_resources_realtime_video_ready(&broker,call,true));
  playback_busy=true;
  unsigned jobs=g_metrics.prefetch.jobs, calls=codec_calls, frees=codec_frees;
  queued("new");
  assert(g_metrics.prefetch.jobs==jobs+1 && codec_frees==frees);
  now_us+=1200;
  assert(h264_prefetch_worker() && codec_frees==frees+1 && codec_calls==calls+1);
  assert(g_metrics.prefetch.last_queue_us==1200 && g_metrics.prefetch.last_restart_us==3000);
  assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_READY && g_h264_decoded_frame==0);
  assert(!g_asset_cache[0].decoder_readers && !g_h264_first_presented_ms);
  now_us+=1700;
  assert(render("new") && g_h264_presented_frame==0 && g_h264_decoded_frame==1);
  assert(g_metrics.prefetch.last_take_us==5900 && g_metrics.prefetch.last_restart_us==3000);
  assert(g_metrics.prefetch.last_ready_wait_us==1700);
  assert(g_h264_restored_bytes==1 && g_h264_work_stream[0]==0x19 && g_h264_work_stream[1]==0xa5);
  const uint8_t *front=g_h264_packed_current.data;
  now_us=(g_h264_first_presented_ms+42)*1000;
  assert(render("new") && g_h264_packed_current.data==front && !g_h264_presented_frame);
  g_h264_playback_last_frame=0;
  assert(render("new") && g_h264_presented_frame==1 && g_h264_packed_current.data!=front);
  // A competing audio initialization denies both restart and cleanup. The
  // previous codec remains unexposed until the next admitted worker closes it.
  assert(pet_resources_realtime_begin(&broker,&other)==PET_RESOURCE_OK);
  assert(!render("denied") && g_h264_reset_requested && g_h264_decoder);
  assert(!g_asset_cache[0].decoder_readers && !g_h264_packed_current.data);
  assert(!h264_prefetch_worker() && g_h264_prefetch_lifetime.phase==PET_PREFETCH_EMPTY);
  assert(pet_resources_realtime_finish(&broker,other));
  queued("retry");
  // Replacing an already queued job must wait for physical cancellation.
  calls=codec_calls;frees=codec_frees;
  assert(!render("changed") && g_h264_prefetch_lifetime.cancelled);
  assert(g_asset_cache[0].decoder_readers==1 && codec_frees==frees);
  assert(h264_prefetch_worker() && codec_calls==calls && codec_frees==frees+1);
  assert(!g_asset_cache[0].decoder_readers && !g_h264_decoder);
  queued("changed");
  assert(h264_prefetch_worker());
  queued("cancel-inside-decode");
  frees=codec_frees;
  hook=1;
  assert(h264_prefetch_worker() && codec_frees==frees+2 && !g_h264_decoder);
  assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_DISCARDED && !g_asset_cache[0].decoder_readers);
  queued("recover");
  assert(h264_prefetch_worker());
  queued("failure");
  fail_new=true;
  assert(h264_prefetch_worker() && !g_h264_decoder && !g_asset_cache[0].decoder_readers);
  fail_new=false;
  assert(!render("failure") && g_h264_reset_requested);
  queued("failure");
  assert(h264_prefetch_worker());
  // Ordinary appearance changes keep the separate cleanup-only request.
  playback_busy=false;
  assert(pet_resources_realtime_finish(&broker,call));
  assert(!render("normal") && !g_h264_prefetch_job.source && g_h264_prefetch_job.frame==-1);
  assert(h264_prefetch_worker() && !g_h264_decoder);
  fresh_source();asset_cache_release(&g_asset_cache[0]);free(g_h264_work_stream);
  pet_resource_usage_t usage;pet_resources_usage(&broker,&usage);
  assert(!usage.live_owners && !usage.revoked_owners && !usage.realtime_reservations);
  assert(!usage.leases[PET_RESOURCE_CACHED_VIDEO] && !usage.leases[PET_RESOURCE_ASSET_BUFFER]);
  return 0;
}
'''
    flags = [*CHAIN, 'PET_P4_H264_PREFETCH', 'PET_P4_H264_WORKER_PACK', 'PET_P4_SYSTEM_WIFI',
             'PET_P4_CONVERSATION_VIDEO', 'PET_P4_H264_SERIAL_DECODE']
    compile_run(tmp_path, ''.join(f'#define {flag} 1\n' for flag in flags) + code, 'adapter')
