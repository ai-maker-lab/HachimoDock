"""PET_P4_H264_EARLY_OFFER publishes the next decode as soon as a finished frame is taken.
The real prefetch adapter runs with the flag on. While the render thread converts the taken
frame, the worker decodes the next one into the other packed buffer and never touches the
buffer being converted. Cancellation, retirement and the frame/tail contracts are exercised
by the unchanged full scenarios in p4_main_frame_test.py (flag off)."""
from pathlib import Path
import subprocess

from p4_main_frame_test import CHAIN, FLAG, pack_handoff
from p4_render_trace_test import function

ROOT = Path(__file__).resolve().parents[1]

SCENARIO = r'''
static unsigned overlapped_jobs;
static bool queued_during_render;
static const uint8_t *converting;
int main(void){
 g_asset_prepare_task=1;g_h264_pack_task=2;g_h264_pack_done=(void*)&g_h264_pack_done;
 pet_p4_asset_selection_t asset={.frames=40,.width=16,.height=16};fresh_source();
 /* First frame: nothing is decoded yet, the first job is published right away. */
 assert(!harness_frame(&asset,"a",&g_asset_cache[0],4000)&&g_asset_cache_pending);
 assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_QUEUED&&g_asset_cache[0].decoder_readers==1);
 assert(h264_prefetch_worker());
 assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_READY&&g_h264_prefetch_job.packed_ok);
 for(unsigned n=0;n<8;n++){
  now_us=(g_h264_first_presented_ms?g_h264_first_presented_ms+100u*n:now_us/1000)*1000;
  bool rendered=harness_frame(&asset,"a",&g_asset_cache[0],4000);assert(rendered);
  assert(g_h264_presented_frame==(int)n);
  /* The next job was queued during the call and ran over the converted buffer. */
  assert(overlapped_jobs==n+1);
  assert(g_h264_prefetch_lifetime.phase==PET_PREFETCH_READY&&g_h264_prefetch_job.frame==(int)n+1);
  assert(g_h264_prefetch_job.packed!=g_h264_packed_current.data);
  assert(g_asset_cache[0].decoder_readers==0);
 }
 assert(queued_during_render);
 /* A cancellation after the early publish still ends every pin and buffer. */
 pet_p4_renderer_cancel_asset_preparation();
 (void)h264_prefetch_worker();
 for(unsigned i=0;i<10&&!h264_prefetch_reset();i++)(void)h264_prefetch_worker();
 assert(!g_h264_decoder&&g_h264_prefetch_lifetime.phase==PET_PREFETCH_EMPTY&&!g_asset_cache[0].decoder_readers);
 fresh_source();asset_cache_release(&g_asset_cache[0]);
 pet_resource_usage_t usage;pet_resources_usage(&broker,&usage);
 assert(!usage.live_owners&&!usage.revoked_owners&&!usage.leases[PET_RESOURCE_ASSET_BUFFER]&&!usage.leases[PET_RESOURCE_ASSET_PREPARE]);
 free(g_h264_work_stream);return 0;
}
'''


def _program(early):
    source = (ROOT / 'main/pet_p4_renderer.c').read_text()
    declarations = source[source.index('static esp_h264_dec_handle_t g_h264_decoder;'):source.index('static uint8_t *g_h264_ppa_input;')]
    declarations += '\nstatic uint8_t *g_h264_ppa_input;static size_t g_h264_ppa_input_capacity;static char g_h264_fs_path[80];\n'
    declarations += source[source.index('typedef struct {\n  uint8_t *bytes;'):source.index('static bool h264_stream_has_single_slice_access_units(')]
    functions = '\n'.join(function(source, name) for name in (
        'asset_prepare_audio_busy', 'asset_prepare_current', 'asset_cache_release', 'pet_p4_renderer_cancel_asset_preparation',
        'pet_p4_renderer_set_asset_preparation_suspended', 'reset_h264_decoder', 'reset_h264_decoder_traced',
        'start_h264_decoder_role', 'decode_next_h264_frame_role'))
    functions += '\n' + function(source, 'pack_h264_i420_rows').replace('pack_h264_i420_rows(', 'actual_pack_rows(', 1)
    functions += '\n' + pack_handoff(source)
    harness = (ROOT / 'tests/p4_main_frame_adapter_test.c').read_text()
    harness = harness.replace('/* ACTUAL_DECLARATIONS */', declarations).replace('/* ACTUAL_FUNCTIONS */', functions)
    head = harness[:harness.index('int main(void){')]
    if not early:
        return harness
    # Conversion models the PPA: the next job (already published) runs while the taken
    # frame is converted, and must neither write nor free the converted buffer.
    convert = ('/* The next job cannot be claimed during current-frame conversion. */\n'
               ' assert(!h264_prefetch_worker());assert(!memcmp(before,in,sizeof(before)));return false;\n')
    assert head.count(convert) == 1
    head = head.replace(convert, (
        ' converting=in;\n'
        ' if(g_h264_prefetch_lifetime.phase==PET_PREFETCH_QUEUED){\n'
        '  queued_during_render=true;\n'
        '  assert(g_h264_prefetch_job.packed&&g_h264_prefetch_job.packed!=in);\n'
        '  assert(h264_prefetch_worker());overlapped_jobs++;\n'
        ' }\n'
        ' assert(!memcmp(before,in,sizeof(before)));converting=NULL;return false;\n'))
    old = ' assert(g_h264_prefetch_lifetime.phase!=PET_PREFETCH_QUEUED);\n'
    assert head.count(old) == 1
    head = head.replace(old, '')
    # The conversion hook above needs these before the include of the production adapter.
    decl = 'static unsigned overlapped_jobs;static bool queued_during_render;static const uint8_t *converting;\n'
    head = head.replace('/* ACTUAL_DECLARATIONS */', '', 1)
    marker = 'static int64_t esp_timer_get_time(void)'
    assert head.count(marker) == 1
    head = head.replace(marker, decl + marker)
    body = SCENARIO.split('static const uint8_t *converting;\n', 1)[1]
    return head + body


def test_early_offer_overlaps_the_next_decode_with_conversion_without_touching_the_displayed_buffer(tmp_path):
    for early in (False, True):
        src = tmp_path / ('early.c' if early else 'late.c')
        src.write_text(_program(early))
        binary = tmp_path / ('early' if early else 'late')
        flags = [f'-D{d}=1' for d in CHAIN] + ['-DPET_P4_H264_PREFETCH=1', f'-D{FLAG}=1', f'-DPET_P4_H264_EARLY_OFFER={int(early)}']
        subprocess.run(['cc', '-std=c11', '-O2', '-Wall', '-Wextra', '-Werror', '-Wno-misleading-indentation',
                        '-fsanitize=address,undefined', *flags, '-I', str(ROOT / 'main'), str(src),
                        str(ROOT / 'main/pet_p4_resources.c'), '-o', str(binary)], check=True)
        subprocess.run([str(binary)], check=True, timeout=60)


def test_early_offer_is_default_off_and_needs_the_worker_pack():
    policy = (ROOT / 'main/pet_p4_render_policy.h').read_text()
    assert '#ifndef PET_P4_H264_EARLY_OFFER\n#define PET_P4_H264_EARLY_OFFER 0\n#endif' in policy
    assert '#if PET_P4_H264_EARLY_OFFER && !PET_P4_H264_WORKER_PACK\n#error' in policy
    inc = (ROOT / 'main/pet_p4_h264_prefetch.inc').read_text()
    assert '#if PET_P4_H264_WORKER_PACK && !PET_P4_H264_EARLY_OFFER\n  if(g_h264_frame_offer.active)return h264_frame_offer_stage(' in inc


def test_only_the_two_wifi6_targets_enable_it():
    from configparser import ConfigParser
    config = ConfigParser(interpolation=None, strict=False)
    config.read(ROOT / 'platformio.ini')
    enabled = sorted(s for s in config.sections()
                     if '-DPET_P4_H264_EARLY_OFFER=1' in config[s].get('build_flags', '').split())
    assert enabled == ['env:esp32_p4_wifi6_system_settings_v1', 'env:esp32_p4_wifi6_system_settings_v3']