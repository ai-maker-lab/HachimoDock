#include "pet_p4_font_bitmap.h"
#include "pet_p4_font_native32.h"
#if PET_FONT_BITMAP_PACKED
#include "esp_attr.h"
#include "miniz.h"
#include <stddef.h>
#include <string.h>
extern const unsigned char font_packed[] asm("_binary_pet_cn_16_deflate_start");
extern const unsigned char font_packed_end[] asm("_binary_pet_cn_16_deflate_end");
EXT_RAM_BSS_ATTR uint8_t pet_font_bitmap[PET_FONT_BITMAP_BYTES];
static EXT_RAM_BSS_ATTR tinfl_decompressor inflater;
static bool attempted, ready;
#if PET_INSTRUMENT_TONE_PACKED
#include "pet_p4_instrument_tone_table.h"
#include "pet_p4_instrument_tone_packed.h"
/* Same symbol/indexing as the default flash table. Prepared once before audio
 * starts, using the existing boot inflater; no work in the sample loop. */
EXT_RAM_BSS_ATTR int16_t pet_instrument_tone_pcm[PET_INSTRUMENT_TONE_SAMPLES];
_Static_assert(sizeof(pet_instrument_tone_pcm)==PET_INSTRUMENT_TONE_RAW_BYTES,"exact tone output bound");
static bool prepare_instrument_tone(void){
  uint8_t *bytes=(uint8_t*)pet_instrument_tone_pcm;
  size_t consumed=sizeof(pet_instrument_tone_packed),decoded=sizeof(pet_instrument_tone_pcm);
  tinfl_init(&inflater);
  tinfl_status status=tinfl_decompress(&inflater,pet_instrument_tone_packed,&consumed,bytes,bytes,&decoded,
    TINFL_FLAG_PARSE_ZLIB_HEADER|TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
  if(status!=TINFL_STATUS_DONE||consumed!=sizeof(pet_instrument_tone_packed)
      ||decoded!=sizeof(pet_instrument_tone_pcm)||tinfl_get_adler32(&inflater)!=PET_INSTRUMENT_TONE_DELTA_ADLER)return false;
  /* Unsigned sums wrap naturally. Only the low 16 bits of each restored
   * sample are significant. Hash the canonical LE bytes in the same pass. */
  uint32_t third = 0, second = 0, first = 0, sample = 0;
  uint32_t hash = UINT32_C(2166136261);
  for (size_t i = 0; i < PET_INSTRUMENT_TONE_SAMPLES; ++i) {
    uint16_t delta;
    memcpy(&delta, &pet_instrument_tone_pcm[i], sizeof(delta));
#if defined(__BYTE_ORDER__) && __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    delta = (uint16_t)((delta >> 8) | (delta << 8));
#endif
    third += delta;
    second += third;
    first += second;
    sample += first;
    uint16_t bits = (uint16_t)sample;
    memcpy(&pet_instrument_tone_pcm[i], &bits, sizeof(bits));
    hash = (hash ^ (uint8_t)bits) * UINT32_C(16777619);
    hash = (hash ^ (bits >> 8)) * UINT32_C(16777619);
  }
  return hash == PET_INSTRUMENT_TONE_FNV;
}
#endif
#if PET_FONT_METRICS_PACKED
#if !PET_FONT_NATIVE_32
extern const unsigned char metrics_packed[] asm("_binary_pet_cn_metrics_deflate_start");
extern const unsigned char metrics_packed_end[] asm("_binary_pet_cn_metrics_deflate_end");
#endif
EXT_RAM_BSS_ATTR lv_font_fmt_txt_glyph_dsc_t pet_font_metrics[PET_FONT_METRIC_RECORDS];
#include "pet_p4_font_kerning_sparse.h"
EXT_RAM_BSS_ATTR uint8_t pet_font_kern_left[PET_FONT_METRIC_RECORDS];
EXT_RAM_BSS_ATTR uint8_t pet_font_kern_right[PET_FONT_METRIC_RECORDS];
_Static_assert(PET_FONT_METRIC_RECORDS==PET_FONT_KERN_RECORDS,"complete kerning index space");
static bool prepare_kerning(void){
  memset(pet_font_kern_left,0,sizeof(pet_font_kern_left));
  memset(pet_font_kern_right,0,sizeof(pet_font_kern_right));
  unsigned previous=0;
  for(size_t i=0;i<sizeof(pet_font_kern_pairs)/sizeof(pet_font_kern_pairs[0]);i++){
    const pet_font_kern_pair_t *p=&pet_font_kern_pairs[i];
    if(p->index>=PET_FONT_KERN_RECORDS||(i&&p->index<=previous)||p->left>55||p->right>46)return false;
    pet_font_kern_left[p->index]=p->left;pet_font_kern_right[p->index]=p->right;previous=p->index;
  }
  uint32_t hash=UINT32_C(2166136261);
  for(size_t i=0;i<PET_FONT_KERN_RECORDS;i++)hash=(hash^pet_font_kern_left[i])*UINT32_C(16777619);
  for(size_t i=0;i<PET_FONT_KERN_RECORDS;i++)hash=(hash^pet_font_kern_right[i])*UINT32_C(16777619);
  return hash==PET_FONT_KERN_FNV;
}

_Static_assert(sizeof(pet_font_metrics)==PET_FONT_METRIC_BYTES,"exact metric output bound");
#if !PET_FONT_NATIVE_32
static bool prepare_metrics(void){
  size_t consumed=(size_t)(metrics_packed_end-metrics_packed),decoded=sizeof(pet_font_metrics);
  if(consumed!=PET_FONT_METRIC_PACKED_BYTES)return false;
  uint8_t *bytes=(uint8_t*)pet_font_metrics;
  tinfl_init(&inflater);
  tinfl_status status=tinfl_decompress(&inflater,metrics_packed,&consumed,bytes,bytes,&decoded,
    TINFL_FLAG_PARSE_ZLIB_HEADER|TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
  if(status!=TINFL_STATUS_DONE||consumed!=PET_FONT_METRIC_PACKED_BYTES
      ||decoded!=sizeof(pet_font_metrics)||tinfl_get_adler32(&inflater)!=PET_FONT_METRIC_ADLER)return false;
  /* Decode canonical fields explicitly rather than deserialize C bitfields.
   * Read the whole source record before replacing this same fixed-size cell. */
  for(size_t i=0;i<PET_FONT_METRIC_RECORDS;i++){
    const uint8_t *p=bytes+i*8;
    uint32_t word=(uint32_t)p[0]|((uint32_t)p[1]<<8)|((uint32_t)p[2]<<16)|((uint32_t)p[3]<<24);
    uint32_t index=word&UINT32_C(0xfffff);uint8_t width=p[4],height=p[5];int8_t ox,oy;
    memcpy(&ox,p+6,1);memcpy(&oy,p+7,1);
    uint32_t length=((uint32_t)width*height+7)/8;
    if(index>=PET_FONT_BITMAP_BYTES||length>PET_FONT_BITMAP_BYTES-index)return false;
    pet_font_metrics[i]=(lv_font_fmt_txt_glyph_dsc_t){.bitmap_index=index,.adv_w=word>>20,
      .box_w=width,.box_h=height,.ofs_x=ox,.ofs_y=oy};
  }
  return true;
}
#endif /* legacy metrics */
#if PET_FONT_NATIVE_32
#include "prepare_metrics_columns.inc.h"
#endif
#endif
/* app_main calls before audio/tasks/render. Failure is latched: never retry
 * a decode over a live glyph buffer. No font or decoder pointer leaves C. */
#if PET_FONT_NATIVE_32
#include "pet_p4_font_glyph_columns_size.h"
#ifdef PET_FONT_PICO_PREDICTIVE
#include "pet_p4_font_predictive.h"
#include "esp_heap_caps.h"
extern const uint8_t predictive_start[] asm("_binary_pet_cn_16_predictive_bin_start");
extern const uint8_t predictive_end[] asm("_binary_pet_cn_16_predictive_bin_end");
static bool prepare_bitmap_after_columns(void) {
  size_t contexts = PET_FONT_PIXEL_CONTEXTS + PET_FONT_DISTANCE_CONTEXTS;
  pet_font_probability_t *scratch = heap_caps_malloc(contexts * sizeof(*scratch), MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
  if (!scratch) return false;
  bool ok = pet_font_decode_predictive(predictive_start, predictive_end - predictive_start,
      pet_font_metrics, PET_FONT_METRIC_RECORDS, pet_font_bitmap, sizeof(pet_font_bitmap), scratch,
      pet_font_kern_left, pet_font_kern_right);
  heap_caps_free(scratch);
  if (!ok) return false;
  uint32_t hash = UINT32_C(2166136261);
  for (size_t i = 0; i < sizeof(pet_font_bitmap); ++i) hash = (hash ^ pet_font_bitmap[i]) * UINT32_C(16777619);
  return hash == PET_FONT_GLYPH_COLUMNS_RESTORED_FNV;
}
#else
extern const unsigned char font_glyph_columns_packed[] asm("_binary_pet_cn_16_glyph_columns_deflate_start");
extern const unsigned char font_glyph_columns_packed_end[] asm("_binary_pet_cn_16_glyph_columns_deflate_end");
static bool restore_bitmap_glyphs(void){
  /* Metrics are validated before this boot-only pass. Bound them again before
   * every access; preserve padding bits and verify the entire canonical output. */
  for(size_t id=0;id<PET_FONT_METRIC_RECORDS;id++){
    const lv_font_fmt_txt_glyph_dsc_t *g=&pet_font_metrics[id];
    const size_t offset = g->bitmap_index, width = g->box_w, height = g->box_h;
    const size_t size = (width * height + 7) / 8;
    uint8_t columns[34];  /* Maximum packed glyph size in the canonical A1 font. */
    if (offset > sizeof(pet_font_bitmap) || size > sizeof(pet_font_bitmap) - offset
        || size > sizeof(columns)) return false;
    if (!size) continue;
    uint8_t *glyph = pet_font_bitmap + offset;
    memcpy(columns, glyph, size);
    size_t source = 0;
    for (size_t left = 0; left < width; left += PET_FONT_GLYPH_STRIP_WIDTH) {
      const size_t remaining = width - left;
      const size_t strip = remaining < PET_FONT_GLYPH_STRIP_WIDTH ? remaining : PET_FONT_GLYPH_STRIP_WIDTH;
      for (size_t row = 0; row < height; row++) {
        size_t destination = row * width + left;
        for (size_t x = 0; x < strip; x++, source++, destination++) {
          const unsigned bit = (columns[source / 8] >> (7 - source % 8)) & 1U;
          const unsigned shift = 7 - destination % 8;
          glyph[destination / 8] = (glyph[destination / 8] & ~(1U << shift)) | (bit << shift);
        }
      }
    }
  }
  uint32_t hash=UINT32_C(2166136261);
  for(size_t i=0;i<sizeof(pet_font_bitmap);i++)hash=(hash^pet_font_bitmap[i])*UINT32_C(16777619);
  return hash==PET_FONT_GLYPH_COLUMNS_RESTORED_FNV;
}
static bool prepare_bitmap_after_columns(void){
  size_t consumed=(size_t)(font_glyph_columns_packed_end-font_glyph_columns_packed),decoded=sizeof(pet_font_bitmap);
  if(consumed!=PET_FONT_GLYPH_COLUMNS_PACKED_BYTES)return false;
  tinfl_init(&inflater);
  tinfl_status status=tinfl_decompress(&inflater,font_glyph_columns_packed,&consumed,pet_font_bitmap,
    pet_font_bitmap,&decoded,TINFL_FLAG_PARSE_ZLIB_HEADER|TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
  bool bitmap_ok=status==TINFL_STATUS_DONE&&consumed==PET_FONT_GLYPH_COLUMNS_PACKED_BYTES
    &&decoded==sizeof(pet_font_bitmap)&&tinfl_get_adler32(&inflater)==PET_FONT_GLYPH_COLUMNS_ADLER
    &&restore_bitmap_glyphs();
  return bitmap_ok;
}
#endif /* Pico predictive asset */
#endif
bool pet_p4_font_bitmap_init(void){
  if(attempted)return ready;
  attempted=true;
#if PET_FONT_NATIVE_32
  /* Columns borrow the existing bitmap output only before bitmap decode. */
  ready=prepare_metrics_columns()&&prepare_bitmap_after_columns()&&prepare_kerning()
    &&pet_p4_font_native32_prepare(&inflater);
#else
  size_t consumed=(size_t)(font_packed_end-font_packed),decoded=sizeof(pet_font_bitmap);
  if(consumed!=PET_FONT_BITMAP_PACKED_BYTES)return false;
  tinfl_init(&inflater);
  tinfl_status status=tinfl_decompress(&inflater,font_packed,&consumed,pet_font_bitmap,
    pet_font_bitmap,&decoded,TINFL_FLAG_PARSE_ZLIB_HEADER|TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF);
  bool bitmap_ok=status==TINFL_STATUS_DONE&&consumed==PET_FONT_BITMAP_PACKED_BYTES
    &&decoded==sizeof(pet_font_bitmap)&&tinfl_get_adler32(&inflater)==PET_FONT_BITMAP_ADLER;
#if PET_FONT_METRICS_PACKED
  ready=bitmap_ok&&prepare_metrics()&&prepare_kerning();
#else
  ready=bitmap_ok;
#endif
#endif /* native32/default-off ordering */
#if PET_INSTRUMENT_TONE_PACKED
  ready=ready&&prepare_instrument_tone();
#endif
  if(!ready){
#if PET_FONT_NATIVE_32
    pet_p4_font_native32_clear();
#endif
#if PET_INSTRUMENT_TONE_PACKED
    memset(pet_instrument_tone_pcm,0,sizeof(pet_instrument_tone_pcm));
#endif
    memset(pet_font_bitmap,0,sizeof(pet_font_bitmap));
#if PET_FONT_METRICS_PACKED
    memset(pet_font_metrics,0,sizeof(pet_font_metrics));
    memset(pet_font_kern_left,0,sizeof(pet_font_kern_left));
    memset(pet_font_kern_right,0,sizeof(pet_font_kern_right));
#endif
  }
  return ready;
}
#else
bool pet_p4_font_bitmap_init(void){return true;}
#endif
