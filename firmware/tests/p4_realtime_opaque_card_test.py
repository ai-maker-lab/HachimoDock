"""The opaque live caption must match the original four painted layers exactly."""
from pathlib import Path
import subprocess

from p4_render_trace_test import function

ROOT = Path(__file__).resolve().parents[1]


def test_realtime_opaque_card_exact_pixels_and_disjoint_spans(tmp_path):
    source = (ROOT / 'main/pet_p4_renderer.c').read_text()
    assert 'draw_realtime_opaque_card(x, y, selection)' in function(source, 'draw_bubble')
    code = r'''
#include <assert.h>
#include <stdbool.h>
#include "pet_p4_rgb565_span.h"
'''
    code += '\n'.join(line for line in source.splitlines()
                      if line.startswith(('#define PET_P4_UI_', '#define PET_P4_SESSION_CARD_')))
    code += r'''
enum { N = PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT };
static uint16_t original[N + 2], optimized[N + 2], *g_framebuffer;
static struct { bool active; int x,y,right,bottom; } g_app_clip;
static unsigned writes;
'''
    for name in ('rgb565', 'app_clip_contains', 'put_px', 'fill_rect', 'fill_ellipse', 'fill_round_rect'):
        code += function(source, name) + '\n'
    code += r'''
static void counted_fill(int x, int y, int w, int h, uint16_t color) {
  assert(w > 0 && h > 0);
  writes += (unsigned)(w * h);
  fill_rect(x, y, w, h, color);
}
'''
    code += function(source, 'draw_realtime_opaque_card').replace('fill_rect(', 'counted_fill(')
    code += r'''
int main(void) {
  const int w = PET_P4_SESSION_CARD_WIDTH, h = PET_P4_SESSION_CARD_HEIGHT;
  const int r = PET_P4_SESSION_CARD_RADIUS;
  for (unsigned t = 0; t < 80; ++t) {
    int x = t < 2 ? PET_P4_SESSION_CARD_X : (int)(t * 137 % 770) - 290;
    int y = t < 2 ? PET_P4_SESSION_CARD_BOTTOM - h : (int)(t * 97 % 570) - 70;
    uint16_t selection = t ? (uint16_t)(t * 7919) : rgb565(42, 119, 225);
    g_app_clip.active = t % 3 == 1;
    g_app_clip.x = (int)(t * 37 % 300);
    g_app_clip.y = (int)(t * 67 % 360);
    g_app_clip.right = g_app_clip.x + 236;
    g_app_clip.bottom = g_app_clip.y + 102;
    for (unsigned i = 0; i < N + 2; ++i)
      original[i] = optimized[i] = (uint16_t)(i * 3119 + t * 71);
    g_framebuffer = original + 1;
    fill_round_rect(x - 2, y - 2, w + 4, h + 4, r + 2, rgb565(170, 205, 250));
    fill_round_rect(x + 2, y + 5, w, h, r, rgb565(46, 50, 48));
    fill_round_rect(x, y, w, h, r, selection);
    fill_round_rect(x + 4, y + 4, w - 8, h - 8, r - 4, rgb565(237, 249, 242));
    g_framebuffer = optimized + 1;
    writes = 0;
    draw_realtime_opaque_card(x, y, selection);
    assert(writes == 70811);  // Union of the four unclipped shapes, counted before clipping.
    assert(!memcmp(original, optimized, sizeof(original)));
  }
  return 0;
}
'''
    test = tmp_path / 'rtc_opaque.c'
    test.write_text(code)
    binary = tmp_path / 'rtc_opaque'
    for span_fill in (0, 1):
        subprocess.run(['cc', '-std=c11', '-O2', '-Wall', '-Wextra', '-Werror',
                        '-fsanitize=address,undefined', f'-DPET_P4_RENDER_SPAN_FILL={span_fill}',
                        '-I', str(ROOT / 'main'), str(test), '-o', str(binary)], check=True)
        subprocess.run([str(binary)], check=True, timeout=30)
