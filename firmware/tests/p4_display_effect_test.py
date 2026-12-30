"""Exercise component assets without an input adapter or device protocol."""

from pathlib import Path
import subprocess


def test_generic_display_placements_and_track(tmp_path):
    main = Path(__file__).resolve().parents[1] / "main"
    unit = tmp_path / "display_effect.c"
    unit.write_text(r'''
#include <assert.h>
#include <string.h>
#include "pet_p4_display_effect.h"

static uint16_t frame[PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT + 2];
static uint16_t pixel(unsigned x, unsigned y) {
    return frame[1 + x * PET_DISPLAY_EFFECT_HEIGHT + PET_DISPLAY_EFFECT_HEIGHT - 1 - y];
}

int main(void) {
    static const uint8_t blue[] = {4,1,0x1f,0};
    static const uint8_t green[] = {1,0xe0,0x07,0x83,2};
    static const uint8_t bad[] = {1,0xe0,0x07,0x83,3};
    const pet_display_effect_asset_t assets[] = {
        {2,2,sizeof blue,blue,false}, {2,2,sizeof green,green,true},
    };
    const pet_display_effect_asset_t malformed = {2,2,sizeof bad,bad,true};
    assert(pet_display_effect_runs(&assets[0]) && pet_display_effect_runs(&assets[1]));
    assert(!pet_display_effect_runs(&malformed));
    frame[0]=frame[(sizeof frame/sizeof frame[0])-1]=0xbeef;
    const pet_display_effect_track_t track={8,8,0,0,2,0,40,80,60,0};
    pet_display_effect_motion_t motion={0};
    pet_display_effect_pose_t target={50,30,2};
    pet_display_effect_retarget(&track,&motion,target,100);
    const pet_display_effect_pose_t in_flight=pet_display_effect_pose(&track,&motion,120);
    assert(in_flight.x>8 && in_flight.x<50);
    target=(pet_display_effect_pose_t){100,80,2};
    pet_display_effect_retarget(&track,&motion,target,120);
    const pet_display_effect_pose_t same=pet_display_effect_pose(&track,&motion,120);
    assert(same.x==in_flight.x && same.y==in_flight.y);
    const pet_display_effect_pose_t landed=pet_display_effect_pose(&track,&motion,160);
    assert(landed.x==100 && landed.y==80);
    const pet_display_effect_pose_t marker={20,30,1};
    pet_display_effect_compose(frame+1,assets,&marker,1,&track,&landed,1);
    assert(pixel(20,30)==0x001f && pixel(100,80)==0x07e0);
    assert(pixel(50,30)==0 && pixel(8,8)==0);
    memset(frame+1,0,sizeof frame-2*sizeof frame[0]);
    const pet_display_effect_pose_t home=pet_display_effect_pose(&track,&motion,400);
    pet_display_effect_compose(frame+1,assets,NULL,0,&track,&home,1);
    assert(pixel(8,8)==0x07e0 && pixel(100,80)==0 && pixel(20,30)==0);
    assert(frame[0]==0xbeef && frame[(sizeof frame/sizeof frame[0])-1]==0xbeef);
}
''')
    executable = unit.with_suffix("")
    subprocess.run(
        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
         "-I", str(main), str(unit), "-o", str(executable)],
        check=True, timeout=30,
    )
    subprocess.run([str(executable)], check=True, timeout=5)
