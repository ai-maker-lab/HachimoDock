"""Exercise the device policy without serial I/O, including wrap and recovery."""
import subprocess
from pathlib import Path


def test_audio_first_admission_and_lcd_gaps(tmp_path):
    code = r'''
#include "pet_p4_conversation_video.h"
#include <assert.h>
int main(void) {
  pet_rtc_video_t v = {0};
  pet_rtc_audio_load_t load = {10, 3, UINT32_MAX};
  pet_rtc_sample(&v, 1, false, load);
  pet_rtc_frame(&v, 4);
  assert(!v.frames && !v.active);
  uint32_t start = UINT32_MAX - 50;
  pet_rtc_sample(&v, start, true, load);
  pet_rtc_frame(&v, start+100);
  pet_rtc_frame(&v, start+201);
  assert(v.peak_gap==101 && v.stalls==1 && v.frames==2 && v.first_frame_ms==100);
  load.busy += 2;
  pet_rtc_sample(&v, start+202, true, load);
  assert(v.interval==33 && !v.underruns);
  load.busy += 3;
  pet_rtc_sample(&v, start+402, true, load);
  assert(v.interval==50);
  ++load.underruns;
  pet_rtc_sample(&v, start+602, true, load);
  assert(v.interval==66 && v.underruns==1);
  pet_rtc_sample(&v, start+1402, true, load);
  assert(v.interval==66);
  pet_rtc_sample(&v, start+1602, true, load);
  assert(v.interval==33 && v.limited_ms==1200);
  ++load.late;
  pet_rtc_sample(&v, start+1802, true, load);
  assert(v.interval==50 && v.late==1);
  pet_rtc_sample(&v, start+2002, false, load);
  pet_rtc_frame(&v, start+2100);
  pet_rtc_sample(&v, start+2300, false, load);
  assert(!v.active && v.last_frame==start+201 && v.stalls==2 && v.peak_gap==1801);
  assert(v.frames==2 && v.elapsed==2002 && v.limited_ms==1400);
  pet_rtc_sample(&v, start+2500, true, load);
  assert(v.active && v.interval==33 && !v.underruns && !v.late && !v.frames && !v.first_frame_ms);
}
'''
    exe = tmp_path / "policy"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Werror", "-I", str(Path(__file__).resolve().parents[1]/"main"),
                    "-x", "c", "-", "-o", str(exe)], input=code, text=True, check=True)
    subprocess.run([str(exe)], check=True)
