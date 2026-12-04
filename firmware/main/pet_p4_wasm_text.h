/* Included by the device renderer after the font helpers are defined. */
#include "pet_p4_text_alpha.h"

static void draw_wasm_text(const hachi_text_t *text) {
  const char *cursor = text->utf8;
  float pen = text->x;
  while (*cursor && pen < PET_P4_UI_WIDTH) {
    const uint32_t cp = utf8_next(&cursor), next = utf8_peek(cursor);
    const int advance = glyph_width(cp, next);
    if (!advance) continue;
    lv_font_glyph_dsc_t glyph = {0};
    int em, baseline;
    const uint8_t *mask = component_glyph_bitmap(cp, next, text->px, &glyph, &em, &baseline);
    const float origin = pen;
    pen += advance * (text->px / 16.0f);
    if (mask && glyph.box_w && glyph.box_h) {
      const float scale = (float)text->px / em;
      const float left = origin + glyph.ofs_x * scale;
      const float top = text->y + (baseline - glyph.box_h - glyph.ofs_y) * scale;
      const int x0 = fmaxf(0, floorf(left) - 1), y0 = fmaxf(0, floorf(top) - 1);
      const int x1 = fminf(PET_P4_UI_WIDTH, ceilf(left + glyph.box_w * scale) + 1);
      const int y1 = fminf(PET_P4_UI_HEIGHT, ceilf(top + glyph.box_h * scale) + 1);
      const float inverse = 1.0f / scale;
      for (int y = y0; y < y1; ++y) {
        const float sy = (y + 0.5f - top) * inverse - 0.5f;
        const int iy = (int)floorf(sy);
        const float fy = sy - iy;
        for (int x = x0; x < x1; ++x) {
          const float sx = (x + 0.5f - left) * inverse - 0.5f;
          const int ix = (int)floorf(sx);
          const float fx = sx - ix;
          const float a = app_glyph_sample(mask, &glyph, ix, iy) * (1 - fx)
                        + app_glyph_sample(mask, &glyph, ix + 1, iy) * fx;
          const float b = app_glyph_sample(mask, &glyph, ix, iy + 1) * (1 - fx)
                        + app_glyph_sample(mask, &glyph, ix + 1, iy + 1) * fx;
          const unsigned coverage = (unsigned)((a * (1 - fy) + b * fy) / 17.0f + 0.5f);
          if (coverage) {
            uint16_t *pixel = g_framebuffer + y * PET_P4_UI_WIDTH + x;
            *pixel = pet_text_alpha_blend565(*pixel, text->color, coverage);
          }
        }
      }
    }
    if (glyph.resolved_font) lv_font_glyph_release_draw_data(&glyph);
  }
}
