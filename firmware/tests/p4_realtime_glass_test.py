"""Compare the live conversation panel with the original per-pixel renderer."""
from p4_raster_exact_test import ROOT, function, run


def test_realtime_glass_equal_runs_and_color_changes(tmp_path):
    run(tmp_path, r'''
#include <assert.h>
#include <string.h>
static unsigned copies;
static void *copy_probe(void *dst, const void *src, size_t n) {
  ++copies;
  return memcpy(dst, src, n);
}
#define memcpy copy_probe
#include "pet_p4_rgb565_blend.h"
#undef memcpy
int main(void) {
  /* Odd stride and both halfword alignments. Runs span rows and rounded
   * corners; neither row padding nor the clipped corners may be touched. */
  enum { W=31, H=13, R=3, STRIDE=35, N=STRIDE*H+2 };
  uint16_t original[N], actual[N], expected[N];
  pet_rgb565_blend_t table;
  for (unsigned a=0; a<256; ++a) {
    pet_rgb565_blend_prepare(&table, 14, 26, 46, a);
    for (unsigned offset=0; offset<=1; ++offset) {
      for (int i=0; i<N; ++i) {
        int row=i/STRIDE;
        original[i]=row<3 ? 0 : row<6 ? 65535 : row<9 ? (i&1) : (uint16_t)((i/5)*719u);
      }
      memcpy(actual,original,sizeof(actual));
      memcpy(expected,original,sizeof(expected));
      for (int y=0; y<H; ++y) {
        int inset=y<R || y>=H-R ? R : 0;
        for (int x=inset; x<W-inset; ++x) {
          int index=offset+y*STRIDE+x;
          expected[index]=pet_rgb565_blend_pixel(&table,original[index]);
        }
      }
      copies=0;
      pet_rgb565_live_panel(actual+offset,STRIDE,W,H,R,&table,NULL,0);
      assert(copies==0);
      assert(!memcmp(actual,expected,sizeof(actual)));
      uint16_t saved[N];
      memcpy(actual,original,sizeof(actual));
      pet_rgb565_live_panel(actual+offset,STRIDE,W,H,R,&table,saved,0);
      assert(copies<=H);
      assert(!memcmp(saved,original+offset,STRIDE*H*sizeof(uint16_t)));
      assert(!memcmp(actual,expected,sizeof(actual)));
    }
  }
  return 0;
}
''')


def test_realtime_glass_every_alpha_and_clipping(tmp_path):
    source = (ROOT / "main/pet_p4_renderer.c").read_text()
    assert "draw_translucent_card_panel(" in function(source, "draw_bubble")
    geometry = source[source.index("#define PET_P4_UI_WIDTH "):
                      source.index("#define PET_P4_COMPACT_TEXT_OPTICAL_Y ")]
    helpers = (
        "rgb565", "blend_rgb565", "app_clip_contains", "put_px", "fill_rect",
        "fill_ellipse", "fill_round_rect", "blend_px", "blend_rect",
        "main_bubble_underlay_capture_band", "main_bubble_underlay_restore", "blend_round_rect",
        "unpack_rgb565", "bubble_border_alpha", "stroke_round_rect",
        "blend_stroke_round_rect", "draw_translucent_card_panel",
    )
    run(tmp_path, r'''
#include <assert.h>
#include <stdbool.h>
#define PET_P4_RASTER_EXACT 1
#define PET_P4_ALPHA_FAST 1
#include "pet_p4_rgb565_blend.h"
#define PET_P4_PANEL_COLD_SIZE
''' + geometry + r'''
static uint16_t reference[PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT + 2];
static uint16_t actual[PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT + 2], *g_framebuffer;
static struct {bool active;int x,y,right,bottom;} g_app_clip;
#define PET_P4_CONVERSATION_VIDEO 1
static bool g_last_realtime_conversation;
static pet_rgb565_blend_t g_blend_lookup;
static uint16_t clean[PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT + 2];
static uint16_t saved[PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT + 2], *g_main_bubble_underlay;
static int g_main_bubble_underlay_top, g_main_bubble_underlay_bottom;
static bool g_main_bubble_underlay_valid, g_main_bubble_underlay_alloc_failed;
static bool g_main_frame_has_clean_pet, g_live_band_pending;
#define heap_caps_malloc(...) NULL
#define ESP_LOGW(...) ((void)0)

static size_t fast_pixels, generic_spans, table_builds;
static void count_live(uint16_t *p, size_t stride, int w, int h, int r,
    const pet_rgb565_blend_t *lut, uint16_t *save, size_t left) {
  fast_pixels += w*h - 4*r*r;
  pet_rgb565_live_panel(p, stride, w, h, r, lut, save, left);
}
#define pet_rgb565_live_panel count_live
#define pet_rgb565_blend_rows(...) (generic_spans++, pet_rgb565_blend_rows(__VA_ARGS__))
#define pet_rgb565_blend_prepare(...) (table_builds++, pet_rgb565_blend_prepare(__VA_ARGS__))
''' + "\n".join(function(source, name) for name in helpers) + r'''
static void check(int x, int y, uint8_t alpha, bool fast) {
  /* Vary the moving pet under every frame, including unrelated pixels at
   * mirrored corners. Compare the full screen, outer border and sentinels. */
  for (size_t i = 0; i < sizeof(actual)/sizeof(actual[0]); ++i)
    actual[i] = reference[i] = (uint16_t)(i * 51827u + alpha * 619u);
  g_last_realtime_conversation = false;
  g_framebuffer = reference + 1;
  draw_translucent_card_panel(x, y, PET_P4_SESSION_CARD_WIDTH, PET_P4_SESSION_CARD_HEIGHT,
    PET_P4_SESSION_CARD_RADIUS, 2, 14, 26, 46, rgb565(82, 136, 206), alpha);
  g_last_realtime_conversation = true;
  g_framebuffer = actual + 1;
  if (fast) assert(generic_spans == 3);
  fast_pixels = generic_spans = table_builds = 0;
  const int top = y-4, bottom = y+PET_P4_SESSION_CARD_HEIGHT+6;
  const bool capture = x == PET_P4_SESSION_CARD_X &&
    y == PET_P4_SESSION_CARD_BOTTOM-PET_P4_SESSION_CARD_HEIGHT && alpha && alpha < 255;
  if (capture) {
    g_main_bubble_underlay = saved+1;
    g_main_frame_has_clean_pet = true;
    g_main_bubble_underlay_valid = false;
    memset(saved,0xab,sizeof(saved));
    memcpy(clean,actual,sizeof(clean));
    main_bubble_underlay_capture_band(top,bottom,true);
    assert(g_live_band_pending == fast && g_main_bubble_underlay_valid == !fast);
    if (fast) assert(saved[1+400*PET_P4_UI_WIDTH]==0xabab);
  }
  draw_translucent_card_panel(x, y, PET_P4_SESSION_CARD_WIDTH, PET_P4_SESSION_CARD_HEIGHT,
    PET_P4_SESSION_CARD_RADIUS, 2, 14, 26, 46, rgb565(82, 136, 206), alpha);
  assert(!memcmp(reference, actual, sizeof(actual)));
  if (capture) {
    assert(!g_live_band_pending && g_main_bubble_underlay_valid);
    assert(g_main_bubble_underlay_top==top && g_main_bubble_underlay_bottom==bottom);
    for (size_t i=0; i<sizeof(saved)/sizeof(*saved); ++i)
      assert(saved[i]==(i>(size_t)top*PET_P4_UI_WIDTH && i<=(size_t)bottom*PET_P4_UI_WIDTH ? clean[i] : 0xabab));
    // No new decode. Erase every row of the band, including the guard rows,
    // and recover the original pet with no AA residue or double blending.
    memset(g_framebuffer+top*PET_P4_UI_WIDTH,0xff,(bottom-top)*PET_P4_UI_WIDTH*sizeof(*actual));
    main_bubble_underlay_restore();
    assert(!memcmp(clean,actual,sizeof(clean)));
  }
  if (fast) assert(!generic_spans && table_builds == 1);
  generic_spans = 0;
  assert(fast_pixels == (fast ? 552u * 116u - 4u * 12u * 12u : 0));
}
static void check_moved_panel(int y) {
  const int top = PET_P4_SESSION_CARD_BOTTOM-PET_P4_SESSION_CARD_HEIGHT-4;
  const int bottom = PET_P4_SESSION_CARD_BOTTOM+6;
  g_main_bubble_underlay_valid = false;
  memset(saved,0xee,sizeof(saved));
  memcpy(clean,actual,sizeof(clean));
  main_bubble_underlay_capture_band(top,bottom,true);
  assert(g_live_band_pending);
  draw_translucent_card_panel(PET_P4_SESSION_CARD_X,y,PET_P4_SESSION_CARD_WIDTH,
    PET_P4_SESSION_CARD_HEIGHT,PET_P4_SESSION_CARD_RADIUS,2,14,26,46,0xffab,179);
  assert(!g_live_band_pending && g_main_bubble_underlay_valid);
  assert(!memcmp(saved+1+top*PET_P4_UI_WIDTH,clean+1+top*PET_P4_UI_WIDTH,
    (bottom-top)*PET_P4_UI_WIDTH*sizeof(*clean)));
  assert(saved[top*PET_P4_UI_WIDTH]==0xeeee && saved[bottom*PET_P4_UI_WIDTH+1]==0xeeee);
}
int main(void) {
  const int x = PET_P4_SESSION_CARD_X;
  const int y = PET_P4_SESSION_CARD_BOTTOM - PET_P4_SESSION_CARD_HEIGHT;
  for (unsigned a = 0; a <= 255; ++a) check(x, y, (uint8_t)a, a != 0 && a != 255);
  check(0, 0, 179, true);
  check(PET_P4_UI_WIDTH - PET_P4_SESSION_CARD_WIDTH,
        PET_P4_UI_HEIGHT - PET_P4_SESSION_CARD_HEIGHT, 102, true);
  check(-7, -9, 179, false);
  check(90, 365, 239, false);
  g_app_clip.active = true;
  g_app_clip.x = 53; g_app_clip.y = 344; g_app_clip.right = 589; g_app_clip.bottom = 457;
  check(x, y, 140, false);
  g_app_clip.active = false;
  check_moved_panel(y-7);
  check_moved_panel(y+9);
  g_framebuffer = NULL;
  draw_translucent_card_panel(x, y, PET_P4_SESSION_CARD_WIDTH, PET_P4_SESSION_CARD_HEIGHT,
    PET_P4_SESSION_CARD_RADIUS, 2, 14, 26, 46, rgb565(82, 136, 206), 179);
  return 0;
}
''')
