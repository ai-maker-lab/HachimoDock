/* Native RGB565 renderer boundary for the installed NV3049F panel. */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

static inline bool pet_nv3049_blit_rgb565(uint8_t *dst, int x, int y, int w, int h,
                                        const uint16_t *src) {
  if (!dst || !src || x < 0 || y < 0 || w <= 0 || h <= 0 || w > 480 || h > 640 ||
      x > 480 - w || y > 640 - h) return false;

  /* R5 scanout reverses both native axes for either NV3049F assembly.
   * Stream destination rows and pixels forward for sequential PSRAM writes. */
  const int dst_col_start = 479 - x - w + 1;
  for (int src_row = h - 1; src_row >= 0; --src_row) {
    const int dst_row = 639 - y - src_row;
    const uint16_t *in = src + (size_t)src_row * (size_t)w + (size_t)w;
    uint8_t *out = dst + ((size_t)dst_row * 480U + (size_t)dst_col_start) * 3U;
    for (int col = 0; col < w; ++col) {
      const uint16_t c = *--in;
      const unsigned r = (c >> 11) & 31U, g = (c >> 5) & 63U, b = c & 31U;
      out[0] = (uint8_t)((b << 3) | (b >> 2));
      out[1] = (uint8_t)((g << 2) | (g >> 4));
      out[2] = (uint8_t)((r << 3) | (r >> 2));
      out += 3;
    }
  }
  return true;
}
