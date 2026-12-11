#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "pet_p4_nv3049_pixels.h"
#include "pet_p4_touch_core.h"

static void color(const uint8_t *fb, unsigned x, unsigned y, unsigned r, unsigned g, unsigned b) {
  const uint8_t *p=fb+(y*480+x)*3;
  assert(p[0]==b && p[1]==g && p[2]==r);
}

int main(void) {
  uint8_t *fb=malloc(480*640*3);
  assert(fb);
  memset(fb,0xCC,480*640*3);
  const uint16_t colors[]={0x0000,0xF800,0x07E0,0x001F,0xFFFF,0xFFE0,0x07FF,0xF81F};
  const unsigned expected[][3]={{0,0,0},{255,0,0},{0,255,0},{0,0,255},
    {255,255,255},{255,255,0},{0,255,255},{255,0,255}};
  assert(!pet_nv3049_blit_rgb565(fb,-1,0,1,1,colors));
  assert(!pet_nv3049_blit_rgb565(fb,479,639,2,1,colors));
  assert(!pet_nv3049_blit_rgb565(fb,0,0,480,641,colors));
  assert(!pet_nv3049_blit_rgb565(NULL,0,0,1,1,colors));
  assert(pet_nv3049_blit_rgb565(fb,0,0,8,1,colors));
  for (unsigned n=0;n<8;++n) color(fb,479-n,639,expected[n][0],expected[n][1],expected[n][2]);
  color(fb,471,639,0xCC,0xCC,0xCC);
  assert(pet_nv3049_blit_rgb565(fb,479,639,1,1,&colors[2]));
  color(fb,0,0,0,255,0);
  // A partial 2x2 native rect reverses each row and the row order.
  assert(pet_nv3049_blit_rgb565(fb,17,29,2,2,colors+1));
  color(fb,462,610,255,0,0); color(fb,461,610,0,255,0);
  color(fb,462,609,0,0,255); color(fb,461,609,255,255,255);
  color(fb,460,609,0xCC,0xCC,0xCC); color(fb,462,611,0xCC,0xCC,0xCC);
  int x=-1,y=-1;
  assert(pet_p4_touch_cst328_to_ui(0,319,240,320,&x,&y) && x==0 && y==0);
  assert(pet_p4_touch_cst328_to_ui(0,0,240,320,&x,&y) && x==639 && y==0);
  assert(pet_p4_touch_cst328_to_ui(239,0,240,320,&x,&y) && x==639 && y==479);
  assert(pet_p4_touch_cst328_to_ui(239,319,240,320,&x,&y) && x==0 && y==479);
  // The sensor has even dimensions: its two center pixels straddle the center.
  assert(pet_p4_touch_cst328_to_ui(120,160,240,320,&x,&y) && x==318 && y==241);
  assert(pet_p4_touch_cst328_to_ui(119,159,240,320,&x,&y) && x==321 && y==238);
  assert(!pet_p4_touch_cst328_to_ui(240,0,240,320,&x,&y));
  assert(!pet_p4_touch_cst328_to_ui(0,320,240,320,&x,&y));
  assert(!pet_p4_touch_cst328_to_ui(-1,0,240,320,&x,&y));
  assert(!pet_p4_touch_cst328_to_ui(0,0,1,320,&x,&y));
  assert(x==321 && y==238);
  // Verify word-packed forward streaming matches scalar reference across all width remainders
  // and that 270 deg CCW (portrait native) + 180 deg NV3049 blit equals direct 90 deg CCW.
  uint8_t *ref=malloc(480*640*3);
  uint16_t *patch_src=malloc(480*17*sizeof(uint16_t));
  assert(ref && patch_src);
  unsigned seed=0x12345678u;
  const int test_widths[]={1,2,3,4,5,7,8,9,15,16,17,480};
  for (size_t wi=0; wi<sizeof(test_widths)/sizeof(test_widths[0]); ++wi) {
    const int w=test_widths[wi], h=w==480?5:7;
    const int ox=w==480?0:(int)(wi*7)% (480-w+1), oy=(int)(wi*11)%(640-h+1);
    for (int i=0; i<w*h; ++i) {
      seed=seed*1664525u+1013904223u;
      patch_src[i]=(uint16_t)(seed>>16);
    }
    memset(fb,0x3C,480*640*3);
    memset(ref,0x3C,480*640*3);
    assert(pet_nv3049_blit_rgb565(fb,ox,oy,w,h,patch_src));
    for (int row=0; row<h; ++row) {
      const int first=(639-oy-row)*480+(479-ox);
      for (int col=0; col<w; ++col) {
        uint8_t *out=ref+(first-col)*3;
        uint16_t c=patch_src[row*w+col];
        unsigned r=(c>>11)&31u, g=(c>>5)&63u, b=c&31u;
        out[0]=(uint8_t)((b<<3)|(b>>2));
        out[1]=(uint8_t)((g<<2)|(g>>4));
        out[2]=(uint8_t)((r<<3)|(r>>2));
      }
    }
    assert(memcmp(fb,ref,480*640*3)==0);
  }
  // Check 270 CCW + 180 == 90 CCW equivalence across full 640x480 landscape -> 480x640 NV3049.
  uint16_t *landscape=malloc(640*480*sizeof(uint16_t));
  uint16_t *native=malloc(480*640*sizeof(uint16_t));
  assert(landscape && native);
  for (int i=0; i<640*480; ++i) {
    seed=seed*1664525u+1013904223u;
    landscape[i]=(uint16_t)(seed>>16);
  }
  for (int ly=0; ly<480; ++ly)
    for (int lx=0; lx<640; ++lx)
      native[lx*480+(479-ly)]=landscape[ly*640+lx];
  assert(pet_nv3049_blit_rgb565(fb,0,0,480,640,native));
  for (int ly=0; ly<480; ly+=17) {
    for (int lx=0; lx<640; lx+=19) {
      const int out_x=ly, out_y=639-lx;
      const uint16_t c=landscape[ly*640+lx];
      const unsigned r=(c>>11)&31u, g=(c>>5)&63u, b=c&31u;
      color(fb,(unsigned)out_x,(unsigned)out_y,(r<<3)|(r>>2),(g<<2)|(g>>4),(b<<3)|(b>>2));
    }
  }
  free(landscape);
  free(native);
  free(patch_src);
  free(ref);
  free(fb);
  puts("NV3049 colors, orientation, partial writes, bounds and CST328 coordinate fixtures passed");
  return 0;
}
