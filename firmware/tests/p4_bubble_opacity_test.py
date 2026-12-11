"""Host C tests for bubble background opacity state validation and RGB565 panel blending."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_bubble_opacity_bounds_and_translucent_panel_rendering(tmp_path):
    renderer = (ROOT / "main/pet_p4_renderer.c").read_text()
    protocol = (ROOT / "main/pet_p4_protocol.c").read_text()

    proto_start = protocol.index("#if defined(__GNUC__) && !defined(__clang__)\n#define PET_P4_BUBBLE_COLD_SIZE")
    proto_end = protocol.index("void pet_p4_state_init(", proto_start)
    proto_code = protocol[proto_start:proto_end]

    rend_start = renderer.index("#if defined(__GNUC__) && !defined(__clang__)\n#define PET_P4_PANEL_COLD_SIZE")
    rend_end = renderer.index("static unsigned bubble_glyph_coverage(", rend_start)
    rend_code = renderer[rend_start:rend_end]

    code = r'''
#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stddef.h>
#include <string.h>

#define PET_P4_UI_WIDTH 160
#define PET_P4_UI_HEIGHT 120
#define PET_P4_BUBBLE_OPACITY_MIN 40
#define PET_P4_BUBBLE_OPACITY_MAX 100
#define PET_P4_BUBBLE_OPACITY_DEFAULT 70

typedef struct {
  uint8_t bubble_opacity;
  unsigned long long last_update_ms;
} pet_p4_runtime_state_t;

static uint16_t fb[PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT];
static uint16_t *g_framebuffer = fb;

static uint16_t rgb565(uint8_t r, uint8_t g, uint8_t b) {
  return (uint16_t)(((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3));
}
static uint16_t blend_rgb565(uint16_t dst, uint8_t sr, uint8_t sg, uint8_t sb, uint8_t a) {
  uint8_t dr = (uint8_t)(((dst >> 11) & 0x1fu) * 255u / 31u);
  uint8_t dg = (uint8_t)(((dst >> 5) & 0x3fu) * 255u / 63u);
  uint8_t db = (uint8_t)((dst & 0x1fu) * 255u / 31u);
  uint8_t r = (uint8_t)(((unsigned)sr * a + (unsigned)dr * (255u - a) + 127u) / 255u);
  uint8_t g = (uint8_t)(((unsigned)sg * a + (unsigned)dg * (255u - a) + 127u) / 255u);
  uint8_t b = (uint8_t)(((unsigned)sb * a + (unsigned)db * (255u - a) + 127u) / 255u);
  return rgb565(r, g, b);
}
static void put_px(int x, int y, uint16_t color) {
  if (x < 0 || y < 0 || x >= PET_P4_UI_WIDTH || y >= PET_P4_UI_HEIGHT) return;
  g_framebuffer[y * PET_P4_UI_WIDTH + x] = color;
}
static void fill_rect(int x, int y, int w, int h, uint16_t color) {
  for (int yy = y; yy < y + h; yy++) {
    for (int xx = x; xx < x + w; xx++) put_px(xx, yy, color);
  }
}
static void fill_ellipse(int cx, int cy, int rx, int ry, uint16_t color) {
  for (int y = -ry; y <= ry; y++) {
    for (int x = -rx; x <= rx; x++) {
      if ((long long)x * x * ry * ry + (long long)y * y * rx * rx <= (long long)rx * rx * ry * ry) {
        put_px(cx + x, cy + y, color);
      }
    }
  }
}
static void fill_round_rect(int x, int y, int w, int h, int radius, uint16_t color) {
  fill_rect(x + radius, y, w - radius * 2, h, color);
  fill_rect(x, y + radius, w, h - radius * 2, color);
  fill_ellipse(x + radius, y + radius, radius, radius, color);
  fill_ellipse(x + w - radius - 1, y + radius, radius, radius, color);
  fill_ellipse(x + radius, y + h - radius - 1, radius, radius, color);
  fill_ellipse(x + w - radius - 1, y + h - radius - 1, radius, radius, color);
}
static void blend_px(int x, int y, uint8_t r, uint8_t g, uint8_t b, uint8_t a) {
  if (x < 0 || y < 0 || x >= PET_P4_UI_WIDTH || y >= PET_P4_UI_HEIGHT) return;
  if (!a) return;
  uint16_t *px = &g_framebuffer[y * PET_P4_UI_WIDTH + x];
  *px = (a == 255) ? rgb565(r, g, b) : blend_rgb565(*px, r, g, b, a);
}
static void blend_round_rect(int x, int y, int w, int h, int radius, uint8_t r, uint8_t g, uint8_t b, uint8_t alpha) {
  for (int yy = y; yy < y + h; yy++) {
    float dy = fmaxf(0, fabsf(yy + .5f - (y + h * .5f)) - (h * .5f - radius));
    for (int xx = x; xx < x + w; xx++) {
      float dx = fmaxf(0, fabsf(xx + .5f - (x + w * .5f)) - (w * .5f - radius));
      float cov = dx > 0 && dy > 0 ? fminf(1, fmaxf(0, radius + .5f - sqrtf(dx * dx + dy * dy))) : 1;
      uint8_t a = (uint8_t)(alpha * cov);
      if (a) blend_px(xx, yy, r, g, b, a);
    }
  }
}
''' + proto_code + "\n" + rend_code + r'''
static void clear_bg(uint16_t color) {
  for (int i = 0; i < PET_P4_UI_WIDTH * PET_P4_UI_HEIGHT; i++) fb[i] = color;
}

int main(void) {
  pet_p4_runtime_state_t state = { .bubble_opacity = 70, .last_update_ms = 10 };
  assert(pet_p4_bubble_opacity_load() == 70);
  assert(pet_p4_bubble_opacity_get() == 70);
  assert(bubble_opacity_alpha(100) == 255);
  assert(bubble_opacity_alpha(85) == 217);
  assert(bubble_opacity_alpha(70) == 179);
  assert(bubble_opacity_alpha(55) == 140);
  assert(bubble_opacity_alpha(40) == 102);

  // Reject out-of-range values without mutating state.
  assert(!pet_p4_bubble_opacity_set(&state, 0));
  assert(!pet_p4_bubble_opacity_set(&state, 39));
  assert(!pet_p4_bubble_opacity_set(&state, 101));
  assert(!pet_p4_bubble_opacity_set(&state, 255));
  assert(pet_p4_bubble_opacity_get() == 70);
  assert(state.last_update_ms == 10);

  // 100% keeps exact solid white interior and shadow.
  uint16_t bg = rgb565(20, 40, 200);
  uint16_t outline = rgb565(216, 221, 218);
  assert(pet_p4_bubble_opacity_set(&state, 100));
  clear_bg(bg);
  draw_home_white_panel(20, 20, 100, 60, 12, outline);
  assert(fb[50 * PET_P4_UI_WIDTH + 70] == rgb565(255, 255, 255));
  assert(fb[20 * PET_P4_UI_WIDTH + 70] == outline);
  // Shadow pixel below card exists at 100%.
  assert(fb[82 * PET_P4_UI_WIDTH + 70] == rgb565(55, 58, 57));

  // 55% blends live pet background into dark frosted glass with translucent slate-blue border.
  assert(pet_p4_bubble_opacity_set(&state, 55));
  assert(state.bubble_opacity == 55);
  assert(state.last_update_ms == 12);
  clear_bg(bg);
  draw_home_white_panel(20, 20, 100, 60, 12, outline);
  uint16_t expected_center = blend_rgb565(bg, 16, 24, 38, bubble_opacity_alpha(55));
  assert(fb[50 * PET_P4_UI_WIDTH + 70] == expected_center);
  assert(fb[50 * PET_P4_UI_WIDTH + 70] != rgb565(255, 255, 255));
  assert(fb[50 * PET_P4_UI_WIDTH + 70] != bg);
  uint8_t or55, og55, ob55;
  unpack_rgb565(rgb565(94, 120, 156), &or55, &og55, &ob55);
  uint16_t expected_border55 = blend_rgb565(bg, or55, og55, ob55, bubble_border_alpha(bubble_opacity_alpha(55)));
  assert(fb[20 * PET_P4_UI_WIDTH + 70] == expected_border55);
  assert(fb[20 * PET_P4_UI_WIDTH + 70] != rgb565(94, 120, 156));
  // Outside card stays untouched (no opaque shadow smudge).
  assert(fb[82 * PET_P4_UI_WIDTH + 70] == bg);

  // Selected session card at 70% blends dark teal-navy glass and muted sage border & left accent bar.
  assert(pet_p4_bubble_opacity_set(&state, 70));
  clear_bg(bg);
  draw_session_card_panel(20, 20, 100, 60, 12, true, outline);
  uint16_t expected_sel = blend_rgb565(bg, 14, 30, 38, bubble_opacity_alpha(70));
  assert(fb[50 * PET_P4_UI_WIDTH + 70] == expected_sel);
  uint8_t sr70, sg70, sb70;
  unpack_rgb565(rgb565(78, 166, 134), &sr70, &sg70, &sb70);
  uint16_t expected_sel_border = blend_rgb565(bg, sr70, sg70, sb70, bubble_border_alpha(bubble_opacity_alpha(70)));
  assert(fb[20 * PET_P4_UI_WIDTH + 70] == expected_sel_border);
  assert(fb[21 * PET_P4_UI_WIDTH + 70] == expected_sel_border);
  assert(fb[20 * PET_P4_UI_WIDTH + 70] != rgb565(78, 166, 134));
  // Left accent bar blends over card surface at reduced opacity (never opaque neon).
  draw_bubble_accent_bar(32, 34, 4, 32, rgb565(74, 174, 136));
  uint8_t ar70, ag70, ab70;
  unpack_rgb565(rgb565(74, 174, 136), &ar70, &ag70, &ab70);
  uint16_t expected_accent = blend_rgb565(expected_sel, ar70, ag70, ab70, bubble_accent_alpha(bubble_opacity_alpha(70)));
  assert(fb[50 * PET_P4_UI_WIDTH + 34] == expected_accent);
  assert(fb[50 * PET_P4_UI_WIDTH + 34] != rgb565(74, 174, 136));

  // 40% preset produces lighter translucent fill and softer border/icon alphas than 70%.
  assert(pet_p4_bubble_opacity_set(&state, 40));
  assert(bubble_border_alpha(bubble_opacity_alpha(40)) < bubble_border_alpha(bubble_opacity_alpha(70)));
  assert(bubble_icon_bg_alpha(bubble_opacity_alpha(40)) < bubble_icon_bg_alpha(bubble_opacity_alpha(70)));
  assert(bubble_icon_bg_alpha(bubble_opacity_alpha(70)) < bubble_icon_fg_alpha(bubble_opacity_alpha(70)));
  assert(bubble_icon_fg_alpha(bubble_opacity_alpha(40)) < bubble_icon_fg_alpha(bubble_opacity_alpha(70)));
  clear_bg(bg);
  draw_session_card_panel(20, 20, 100, 60, 12, true, outline);
  assert(fb[50 * PET_P4_UI_WIDTH + 70] == blend_rgb565(bg, 14, 30, 38, bubble_opacity_alpha(40)));
  assert(fb[20 * PET_P4_UI_WIDTH + 70] == blend_rgb565(bg, sr70, sg70, sb70, bubble_border_alpha(bubble_opacity_alpha(40))));

  // Disabling blend fallback at 70% keeps dark glass surface opaque (never flashes solid white).
  assert(pet_p4_bubble_opacity_set(&state, 70));
  g_bubble_opacity_allow_blend = false;
  clear_bg(bg);
  draw_home_white_panel(20, 20, 100, 60, 12, outline);
  assert(fb[50 * PET_P4_UI_WIDTH + 70] == rgb565(16, 24, 38));
  assert(fb[50 * PET_P4_UI_WIDTH + 70] != rgb565(255, 255, 255));
  return 0;
}
'''
    src = tmp_path / "bubble_opacity.c"
    exe = tmp_path / "bubble_opacity"
    src.write_text(code)
    subprocess.run(
        ["cc", "-std=c11", "-fsanitize=address,undefined", "-Wall", "-Werror",
         str(src), "-lm", "-o", str(exe)],
        check=True,
    )
    subprocess.run([exe], check=True)
