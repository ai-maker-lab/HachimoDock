"""R133 gap-peak context: main-loop wait/held/component maxima retained for the lifetime gap peak."""
from pathlib import Path
import configparser
import subprocess

ROOT=Path(__file__).resolve().parents[1]
FLAGS=['-DPET_P4_GAP_PEAK_CONTEXT=1','-DPET_P4_FRAME_IO_OVERLAP=1','-DPET_P4_RETAIN_PEAK_PHASES=1','-DPET_P4_APP_PHASE_TRACE=1','-DPET_P4_APP_NODE_TRACE=1']


def checked_gap_loop(main, flags):
    start = main.rindex('  while (true) {', 0, main.index('    bool render_frame = false;'))
    end = main.index('#endif', main.index('pet_p4_renderer_note_loop(', start))
    loop = main[start:end + len('#endif')] + '\n'
    # Input and audio can run past a frame deadline. Only an initialized
    # conversation on the pet page refreshes the clock before scheduling.
    model = 'unsigned long long now_ms = (unsigned long long) (esp_timer_get_time() / 1000ULL);'
    ready = 'const bool rtc_ready = main_page && conversation && pet_p4_audio_conversation_video_ready();'
    refresh = 'if (rtc_ready) now_ms = (uint64_t)esp_timer_get_time() / 1000ULL;'
    tick = 'pet_p4_renderer_conversation_tick(rtc_ready, (uint32_t)now_ms)'
    def samples(code):
        return [line.strip() for line in code.splitlines() if 'esp_timer_get_time' in line]

    assert samples(loop) == [model, refresh]
    assert loop.index('xSemaphoreTake(g_state_mutex, portMAX_DELAY);') < loop.index(model) < loop.index('pet_p4_diagnostics_process(')
    assert loop.index('pet_p4_audio_process(') < loop.index(ready) < loop.index(refresh) < loop.index(tick) < loop.index('const uint64_t since_render')
    # Check the compiled paths for both video settings, including diagnostic
    # reads before the lock and after unlock. Disabled instrumentation is free.
    for video in (0, 1):
        for diagnostics in (False, True):
            options = flags if diagnostics else []
            code = subprocess.run(['cc', '-E', '-P', '-x', 'c', *options,
                                   f'-DPET_P4_CONVERSATION_VIDEO={video}', '-'],
                                  input=loop, text=True, capture_output=True, check=True).stdout
            expected = [model, refresh] if video else [model]
            assert [s.split() for s in samples(code)] == [s.split() for s in expected]
            assert code.count('pet_p4_gap_clock_us') == (7 if diagnostics else 0)
            holds = diagnostics and '-DPET_P4_GAP_PEAK_HOLDER=1' in flags
            assert code.count('xSemaphoreGetMutexHolder') == int(holds)
    return loop


def test_gap_peak_context_follows_the_lifetime_gap_maximum_only(tmp_path):
    code=r'''
#include <assert.h>
#include <string.h>
#include "pet_p4_render_lifetime.h"
int main(void){
 pet_render_lifetime_t life;memset(&life,0,sizeof(life));
 pet_render_gap_context_t c={.frame=10,.wait_max_us=1000,.held_max_us=2000,.miniapp_max_us=500,.held_total_us=9000,.iterations=40,.lane0_phase=0x10203,.lane1_phase=0};
 pet_render_gap_context_record(&life,45000,&c);pet_render_lifetime_record(&life,12000,45000,10,2,0,12000,66667,100000);
 assert(life.gap_peak.gap_us==45000&&life.gap_peak.frame==10&&life.gap_peak.wait_max_us==1000&&life.gap_peak.lane0_phase==0x10203);
 c.frame=11;c.wait_max_us=30000;c.held_max_us=100;
 pet_render_gap_context_record(&life,40000,&c);pet_render_lifetime_record(&life,12000,40000,11,2,0,12000,66667,100000);
 assert(life.gap_peak.frame==10&&life.gap_peak.wait_max_us==1000);
 pet_render_gap_context_record(&life,83898,&c);pet_render_lifetime_record(&life,12000,83898,11,2,0,12000,66667,100000);
 assert(life.gap_peak.gap_us==83898&&life.gap_peak.frame==11&&life.gap_peak.wait_max_us==30000&&life.max_gap_us==83898);
 return 0;
}
'''
    src=tmp_path/'gap.c';exe=src.with_suffix('');src.write_text(code)
    subprocess.run(['cc','-std=c11','-Wall','-Wextra','-Werror','-fsanitize=address,undefined',*FLAGS,'-I',str(ROOT/'main'),str(src),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True,timeout=60)


def test_main_loop_instrumentation_is_flag_gated_and_env_adds_nothing_else(tmp_path):
    main=(ROOT/'main/pet_p4_main.c').read_text();renderer=(ROOT/'main/pet_p4_renderer.c').read_text()
    loop=checked_gap_loop(main, FLAGS)
    # The checkpoint exits before normal input, without retaining the mutex.
    checkpoint = loop.split('if(restart_step(now_ms)){', 1)[1].split('    }', 1)[0]
    assert checkpoint.count('xSemaphoreGive(g_state_mutex);') == 1
    assert checkpoint.index('xSemaphoreGive(g_state_mutex);') < checkpoint.index('continue;')
    assert loop.count('xSemaphoreTake(g_state_mutex, portMAX_DELAY);')==1
    assert loop.replace(checkpoint, '').count('xSemaphoreGive(g_state_mutex);')==1
    assert loop.index('loop_wait_started_us = pet_p4_gap_clock_us();')<loop.index('xSemaphoreTake(g_state_mutex, portMAX_DELAY);')<loop.index('loop_held_started_us = pet_p4_gap_clock_us();')
    assert loop.index('loop_miniapp_started_us = pet_p4_gap_clock_us();')<loop.index('pet_p4_miniapp_process(now_ms')<loop.index('loop_miniapp_us = (uint32_t)')
    start = 'loop_host_started_us = pet_p4_gap_clock_us();'
    end = 'loop_miniapp_us += (uint32_t)(pet_p4_gap_clock_us() - loop_host_started_us);'
    assert loop.index('pet_p4_input_process(') < loop.index(start) < loop.index('pet_p4_miniapp_host_process(') < loop.index(end)
    assert f'#if PET_P4_GAP_PEAK_CONTEXT\n    int64_t {start}\n#endif' in loop
    assert f'#if PET_P4_GAP_PEAK_CONTEXT\n    {end}\n#endif' in loop
    assert loop.index('xSemaphoreGive(g_state_mutex);')<main.index('pet_p4_renderer_note_loop(loop_wait_us,')<main.index('pet_p4_renderer_render(g_render_state, &render_view, now_ms)')
    assert main.count('#if PET_P4_GAP_PEAK_CONTEXT')==8
    assert renderer.count('pet_render_gap_context_record(&g_metrics.lifetime,g_render_trace.gap_us,&context);')==1
    assert renderer.index('pet_render_gap_context_record(')<renderer.index('pet_render_lifetime_record(&g_metrics.lifetime,total_us,g_render_trace.gap_us,')
    assert renderer.count('memset(&g_loop_context,0,sizeof(g_loop_context));')==1
    config=configparser.ConfigParser(interpolation=None);config.read(ROOT/'platformio.ini')
    for section in config.sections():
        flags=config[section].get('build_flags','')
        if section=='env:esp32_p4_gap_context_parent':
            assert config[section]['extends']=='env:esp32_p4_storage_core_parent' and config[section]['custom_p4_project_version']=='0.7.103-p4-r133-gapctx'
            assert 'PET_P4_GAP_PEAK_CONTEXT=1' in flags and not any(v in flags for v in ('TASK_PRIORITY','F_CPU','BUDGET_US','WATCHDOG','AFFINITY'))
        else:assert 'PET_P4_GAP_PEAK_CONTEXT=1' not in flags
    src=tmp_path/'guard.c';src.write_text('#include "pet_p4_render_lifetime.h"\nint main(void){return 0;}\n')
    result=subprocess.run(['cc','-std=c11','-fsyntax-only','-DPET_P4_GAP_PEAK_CONTEXT=1','-I',str(ROOT/'main'),str(src)],capture_output=True,text=True)
    assert result.returncode!=0 and 'Gap peak context requires' in result.stderr
    assert subprocess.run(['cc','-std=c11','-fsyntax-only','-I',str(ROOT/'main'),str(src)],capture_output=True,text=True).returncode==0
