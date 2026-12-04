from pathlib import Path
import subprocess


def test_rgb_and_chroma_crop_fit_the_output(tmp_path):
    program = tmp_path / 'layout.c'
    program.write_text(r'''
#include <assert.h>
#include "pet_p4_asset_layout.h"
int main(void) {
  pet_asset_layout_t a;
  for (int w = 2; w <= 1920; w += 2) {
    for (int h = 2; h <= 1080; h += 2) {
      if (!pet_asset_layout(w,h,640,480,&a)) {
        int step = 640*16/w < 480*16/h ? 640*16/w : 480*16/h;
        assert(w*step < 16 || h*step < 16);
        continue;
      }
      assert(a.x >= 0 && a.y >= 0 && !(a.x & 1) && !(a.y & 1));
      assert(a.x+a.width <= w && a.y+a.height <= h);
      assert(a.dst_x >= 0 && a.dst_y >= 0);
      assert(a.dst_x+a.dst_w <= 640 && a.dst_y+a.dst_h <= 480);
    }
  }
  assert(pet_asset_layout(448,336,640,480,&a) && a.dst_w >= 638 && a.dst_h >= 477);
  assert(pet_asset_layout(640,480,640,480,&a) && a.width==640 && a.height==480);
  assert(pet_asset_layout(640,360,640,480,&a) && a.height==360 && a.dst_y==60);
  return 0;
}
''')
    exe = tmp_path / 'layout'
    subprocess.run(['cc','-std=c11','-Wall','-Werror','-O2','-I',
                    str(Path(__file__).resolve().parents[1]/'main'),program,'-o',exe], check=True)
    subprocess.run([exe], check=True)
