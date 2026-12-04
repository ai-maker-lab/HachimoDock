#pragma once
#include <stdbool.h>
#include <stdint.h>

/* PPA quantizes scaling to sixteenths. CPU and PPA use the same source window
 * and destination rectangle. Even crop origins preserve the I420 chroma grid. */
typedef struct {
  int x, y, width, height;
  int dst_x, dst_y, dst_w, dst_h;
  float scale;
} pet_asset_layout_t;

static inline bool pet_asset_layout(int w, int h, int panel_w, int panel_h,
                                    pet_asset_layout_t *out) {
  if (!out || w <= 0 || h <= 0 || panel_w <= 0 || panel_h <= 0 ||
      w > 65535 || h > 65535 || panel_w > 65535 || panel_h > 65535) return false;
  int sx = panel_w * 16 / w, sy = panel_h * 16 / h;
  int step = sx < sy ? sx : sy;
  int crop_w = w, crop_h = h;
  if ((uint32_t)w * panel_h == (uint32_t)h * panel_w && panel_w * 16 % w) {
    ++step;
    if (step > 255) step = 255;
    int limit_w = (panel_w * 16 / step) & ~1;
    int limit_h = (panel_h * 16 / step) & ~1;
    if (limit_w > 0 && limit_w < w) crop_w = limit_w;
    if (limit_h > 0 && limit_h < h) crop_h = limit_h;
  }
  if (step <= 0) return false;
  if (step > 255) step = 255;
  int dw = crop_w * step / 16, dh = crop_h * step / 16;
  if (!dw || !dh || dw > panel_w || dh > panel_h) return false;
  *out = (pet_asset_layout_t){
    .x=((w-crop_w)/2)&~1, .y=((h-crop_h)/2)&~1, .width=crop_w, .height=crop_h,
    .dst_x=(panel_w-dw)/2, .dst_y=(panel_h-dh)/2, .dst_w=dw, .dst_h=dh,
    .scale=(float)step/16.0f
  };
  return true;
}
