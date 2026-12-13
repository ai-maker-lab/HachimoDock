#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>

typedef struct { unsigned bitmap_index, box_w, box_h; } lv_font_fmt_txt_glyph_dsc_t;
#include "pet_p4_font_predictive.h"

enum { RECORDS = 21208, BYTES = 554086 };
static lv_font_fmt_txt_glyph_dsc_t metrics[RECORDS];
static uint8_t expected[BYTES], output[BYTES], id_low[RECORDS], id_high[RECORDS];
static pet_font_probability_t scratch[PET_FONT_PIXEL_CONTEXTS + PET_FONT_DISTANCE_CONTEXTS];

int main(int argc, char **argv) {
  assert(argc == 3);
  FILE *asset = fopen(argv[1], "rb");
  assert(asset && fseek(asset, 0, SEEK_END) == 0);
  long size = ftell(asset);
  assert(size > 5);
  rewind(asset);
  uint8_t *packed = malloc((size_t)size);
  assert(packed && fread(packed, 1, size, asset) == (size_t)size);
  fclose(asset);

  FILE *source = fopen(argv[2], "rb");
  assert(source);
  size_t count = 0, offset = 0;
  int width;
  while ((width = fgetc(source)) != EOF) {
    int height = fgetc(source);
    assert(count < RECORDS && height >= 0);
    size_t bytes = (width * height + 7) / 8;
    assert(bytes <= BYTES - offset && fread(expected + offset, 1, bytes, source) == bytes);
    metrics[count++] = (lv_font_fmt_txt_glyph_dsc_t){offset, (unsigned)width, (unsigned)height};
    offset += bytes;
  }
  fclose(source);
  assert(count == RECORDS && offset == BYTES);
  /* Boot uses this buffer for the metric columns before decoding glyphs. */
  memset(output, 0xff, sizeof(output));
  assert(pet_font_decode_predictive(packed, size, metrics, count, output, BYTES, scratch, id_low, id_high));
  assert(memcmp(expected, output, BYTES) == 0);
  assert(!pet_font_decode_predictive(packed, size - 1, metrics, count, output, BYTES, scratch, id_low, id_high));
  assert(!pet_font_decode_predictive(packed, size, metrics, count, output, BYTES - 1, scratch, id_low, id_high));
  /* The packed-row accumulator depends on the validated width bound. */
  lv_font_fmt_txt_glyph_dsc_t oversized = {0, 25, 1};
  assert(!pet_font_decode_predictive(packed, size, &oversized, 1, output, 4, scratch, id_low, id_high));
  packed[0] = 1;
  assert(!pet_font_decode_predictive(packed, size, metrics, count, output, BYTES, scratch, id_low, id_high));
  free(packed);
}
