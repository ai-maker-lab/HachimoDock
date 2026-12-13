#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Boot-only range decoder. Each half glyph predicts pixels from an
 * earlier glyph of the same dimensions. All residual pixels are encoded.
 * The caller supplies temporary probability tables and validated LVGL metrics. */
enum { PET_FONT_PIXEL_CONTEXTS = 1 << 17, PET_FONT_DISTANCE_CONTEXTS = 15 * 512 };
typedef union {
  struct { uint8_t zeros, total; };
  uint16_t group_position;
} pet_font_probability_t;
_Static_assert(sizeof(pet_font_probability_t) == 2, "fixed boot scratch budget");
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

/* Build the same stable dimension groups as the offline encoder. The two
 * index bytes borrow the unpublished kerning outputs until bitmap init ends. */
static bool pet_font_index_glyphs(const lv_font_fmt_txt_glyph_dsc_t *metrics, size_t count,
                                  size_t capacity, uint8_t *id_low, uint8_t *id_high,
                                  pet_font_probability_t *positions) {
  enum { DIMENSIONS = 25 };
  /* The probability model is initialized after indexing. */
  memset(positions, 0, DIMENSIONS * DIMENSIONS * sizeof(*positions));
  size_t written = 0;
  for (size_t id = 0; id < count; ++id) {
    unsigned w = metrics[id].box_w, h = metrics[id].box_h;
    if (w >= DIMENSIONS || h >= DIMENSIONS) return false;
    size_t bytes = (w * h + 7) / 8;
    if (bytes && (metrics[id].bitmap_index != written || bytes > capacity - written)) return false;
    written += bytes;
    ++positions[w * DIMENSIONS + h].group_position;
  }
  if (written != capacity) return false;
  unsigned offset = 0;
  for (unsigned i = 0; i < DIMENSIONS * DIMENSIONS; ++i) {
    unsigned group = positions[i].group_position;
    positions[i].group_position = offset;
    offset += group;
  }
  for (size_t id = 0; id < count; ++id) {
    unsigned slot = positions[metrics[id].box_w * DIMENSIONS + metrics[id].box_h].group_position++;
    id_low[slot] = (uint8_t)id;
    id_high[slot] = (uint8_t)(id >> 8);
  }
  return true;
}

static bool pet_font_decode_predictive(const uint8_t *src, size_t size,
    const lv_font_fmt_txt_glyph_dsc_t *metrics, size_t count, uint8_t *out,
    size_t capacity, pet_font_probability_t *scratch, uint8_t *id_low, uint8_t *id_high) {
  if (size < 5 || src[0] != 0 || count >= 32768) return false;
  if (!pet_font_index_glyphs(metrics, count, capacity, id_low, id_high, scratch)) return false;
  memset(scratch, 0, (PET_FONT_PIXEL_CONTEXTS + PET_FONT_DISTANCE_CONTEXTS) * sizeof(*scratch));
  pet_font_reader_t r = {.next = src + 5, .end = src + size,
                         .range = UINT32_MAX, .prob = scratch};
  for (unsigned i = 1; i <= 4; ++i) r.code = (r.code << 8) | src[i];
  for (size_t pos = 0; pos < count && !r.failed; ++pos) {
    unsigned id = id_low[pos] | ((unsigned)id_high[pos] << 8);
    unsigned w = metrics[id].box_w, h = metrics[id].box_h;
    size_t offset = metrics[id].bitmap_index, bytes = (w * h + 7) / 8;
    if (!bytes) continue;
    bool horizontal = w > 1 && h > 1 && pet_font_read_bit(&r, PET_FONT_PIXEL_CONTEXTS);
    const uint8_t *predict[2] = {NULL, NULL};
    for (unsigned half = (w == 1); half < 2; ++half) {
      unsigned distance = pet_font_reference_distance(&r, half);
      if (r.failed || distance > pos) return false;
      if (distance) {
        unsigned slot = pos - distance;
        unsigned ref = id_low[slot] | ((unsigned)id_high[slot] << 8);
        const lv_font_fmt_txt_glyph_dsc_t *g = &metrics[ref];
        if (g->box_w != w || g->box_h != h || g->bitmap_index > offset ||
            bytes > offset - g->bitmap_index) return false;
        predict[half] = out + g->bitmap_index;
      }
    }
    unsigned above = 0, two_above = 0, last_error = 0;
    /* Keep the previous scanline's prediction errors in one register. */
    unsigned previous_errors = 0;
    uint32_t packed = 0;
    unsigned bits = 0;
    uint8_t *dst = out + offset;
    for (unsigned y = 0; y < h; ++y) {
      unsigned row = 0, errors = 0;
      /* A horizontal split selects one predictor for the entire scanline. */
      const uint8_t *left = predict[horizontal && y >= h / 2];
      const uint8_t *right = horizontal ? left : predict[1];
      for (unsigned x = 0; x < w; ++x) {
        unsigned k = y * w + x, shift = 7 - k % 8;
        const uint8_t *reference = x < w / 2 ? left : right;
        unsigned predicted = reference ? (reference[k / 8] >> shift) & 1u : 0;
        unsigned context = (row & 7u) | (((above >> (w - x)) & 63u) << 3) |
                           (((two_above >> (w + 1 - x)) & 7u) << 9);
        context = (context << 5) | (predicted << 4) |
                  ((unsigned)(x == 0 || x + 1 == w) << 3) |
                  ((unsigned)(y == 0 || y + 1 == h) << 2) |
                  (last_error << 1) | ((previous_errors >> (w - 1 - x)) & 1U);
        unsigned pixel = pet_font_read_bit(&r, context);
        if (r.failed) return false;
        row = (row << 1) | pixel;
        last_error = pixel ^ predicted;
        errors = (errors << 1) | last_error;
      }
      previous_errors = errors;
      two_above = above;
      above = row << 3;
      /* At most 7 pending bits plus one validated row of up to 24 bits.
       * Write each PSRAM byte once, including rows spanning byte boundaries. */
      packed = (packed << w) | row;
      bits += w;
      while (bits >= 8) {
        bits -= 8;
        *dst++ = (uint8_t)(packed >> bits);
      }
    }
    if (bits) *dst = (uint8_t)(packed << (8 - bits));
  }
  return !r.failed && r.next == r.end;
}
