#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Pico boot-only range decoder. Each half glyph predicts pixels from an
 * earlier glyph of the same dimensions. All residual pixels are encoded.
 * The caller supplies temporary probability tables and validated LVGL metrics. */
enum { PET_FONT_PIXEL_CONTEXTS = 1 << 17, PET_FONT_DISTANCE_CONTEXTS = 15 * 512 };
typedef struct { uint8_t zeros, total; } pet_font_probability_t;
typedef struct {
  const uint8_t *next, *end;
  uint32_t code, range;
  pet_font_probability_t *prob;
  bool failed;
} pet_font_reader_t;

static unsigned pet_font_read_bit(pet_font_reader_t *r, unsigned context) {
  pet_font_probability_t *p = &r->prob[context];
  unsigned zeros = p->zeros + 1, total = p->total + 2;
  uint32_t split = (r->range / total) * zeros;
  unsigned bit = r->code >= split;
  if (bit) {
    r->code -= split;
    r->range -= split;
  } else {
    r->range = split;
  }
  if (total >= 240) {
    total = (total - zeros + 1) / 2 + (zeros + 1) / 2;
    zeros = (zeros + 1) / 2;
  }
  p->total = (uint8_t)(total - 1);
  p->zeros = (uint8_t)(zeros - bit);
  if (r->range < (1u << 24)) {
    if (r->next == r->end) { r->failed = true; return 0; }
    r->code = (r->code << 8) | *r->next++;
    r->range <<= 8;
  }
  return bit;
}

static unsigned pet_font_reference_distance(pet_font_reader_t *r, unsigned half) {
  unsigned prefix = 1;
  for (int shift = 14; shift >= 0; --shift) {
    unsigned context = PET_FONT_PIXEL_CONTEXTS + (unsigned)shift * 512 +
                       half * 256 + (prefix & 255u);
    prefix = (prefix << 1) | pet_font_read_bit(r, context);
  }
  return prefix & 32767u;
}

static bool pet_font_decode_predictive(const uint8_t *src, size_t size,
    const lv_font_fmt_txt_glyph_dsc_t *metrics, size_t count, uint8_t *out,
    size_t capacity, pet_font_probability_t *scratch) {
  if (size < 5 || src[0] != 0 || count >= 32768) return false;
  memset(scratch, 0, (PET_FONT_PIXEL_CONTEXTS + PET_FONT_DISTANCE_CONTEXTS) * sizeof(*scratch));
  pet_font_reader_t r = {.next = src + 5, .end = src + size,
                         .range = UINT32_MAX, .prob = scratch};
  for (unsigned i = 1; i <= 4; ++i) r.code = (r.code << 8) | src[i];
  memset(out, 0, capacity);
  size_t written = 0;
  for (size_t id = 0; id < count && !r.failed; ++id) {
    unsigned w = metrics[id].box_w, h = metrics[id].box_h;
    size_t offset = metrics[id].bitmap_index, bytes = (w * h + 7) / 8;
    if (!bytes) continue;
    if (w > 24 || h > 24 || offset != written || bytes > capacity - written) return false;
    const uint8_t *predict[2] = {NULL, NULL};
    for (unsigned half = (w == 1); half < 2; ++half) {
      unsigned distance = pet_font_reference_distance(&r, half);
      if (r.failed || distance > id) return false;
      if (distance) {
        const lv_font_fmt_txt_glyph_dsc_t *g = &metrics[id - distance];
        if (g->box_w != w || g->box_h != h || g->bitmap_index > offset ||
            bytes > offset - g->bitmap_index) return false;
        predict[half] = out + g->bitmap_index;
      }
    }
    unsigned above = 0, two_above = 0, last_error = 0;
    uint8_t errors[24] = {0};
    for (unsigned y = 0; y < h; ++y) {
      unsigned row = 0;
      for (unsigned x = 0; x < w; ++x) {
        unsigned k = y * w + x, shift = 7 - k % 8;
        const uint8_t *reference = predict[x >= w / 2];
        unsigned predicted = reference ? (reference[k / 8] >> shift) & 1u : 0;
        unsigned context = (row & 7u) | (((above >> (w - x)) & 63u) << 3) |
                           (((two_above >> (w + 1 - x)) & 7u) << 9);
        context = (context << 5) | (predicted << 4) |
                  ((unsigned)(x == 0 || x + 1 == w) << 3) |
                  ((unsigned)(y == 0 || y + 1 == h) << 2) |
                  (last_error << 1) | errors[x];
        unsigned pixel = pet_font_read_bit(&r, context);
        if (r.failed) return false;
        out[offset + k / 8] |= (uint8_t)(pixel << shift);
        row = (row << 1) | pixel;
        errors[x] = last_error = pixel ^ predicted;
      }
      two_above = above;
      above = row << 3;
    }
    written += bytes;
  }
  return !r.failed && r.next == r.end && written == capacity;
}
