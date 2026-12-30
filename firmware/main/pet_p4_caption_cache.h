#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

/* One visible caption on the renderer lane. Samples retain the blend order
 * (overlapping glyphs included), never the pet's RGB or a receiver pin. */
typedef struct {
  char title[192], body[512];
  uint64_t owner, since_ms, page_tick;
  unsigned count;
  bool valid;
  uint32_t samples[8192];
} pet_caption_cache_t;

/* The same title and body can start on a different page after a history
 * selection. Compare bounded display strings, not just the peer's shorter
 * lookup keys. Theme colours are supplied anew on every replay. */
static inline bool pet_caption_begin(pet_caption_cache_t *cache,
    const char *title, const char *body, uint64_t owner, uint64_t since_ms, uint64_t now_ms) {
  const uint64_t tick = (now_ms >= since_ms ? now_ms - since_ms : 0) / 2800ULL;
  if (cache->valid && cache->owner == owner && cache->since_ms == since_ms &&
      cache->page_tick == tick && !strcmp(cache->title, title) && !strcmp(cache->body, body))
    return true;
  cache->valid = false;
  cache->count = 0;
  cache->owner = owner;
  cache->since_ms = since_ms;
  cache->page_tick = tick;
  memcpy(cache->title, title, strlen(title) + 1);
  memcpy(cache->body, body, strlen(body) + 1);
  return false;
}

/* A miss, an unsupported glyph or a very dense caption continues through
 * normal drawing. The caller never publishes partial coverage. */
static inline bool pet_caption_record(pet_caption_cache_t *cache, int x, int y,
    uint8_t alpha, bool body) {
  if ((unsigned)x >= 1024 || (unsigned)y >= 512 ||
      cache->count >= sizeof(cache->samples) / sizeof(cache->samples[0])) return false;
  cache->samples[cache->count++] = (uint32_t)x | ((uint32_t)y << 10) |
      ((uint32_t)alpha << 19) | ((uint32_t)body << 27);
  return true;
}

static inline void pet_caption_replay(const pet_caption_cache_t *cache,
    uint16_t title, uint16_t body,
    void (*blend)(int, int, uint8_t, uint8_t, uint8_t, uint8_t)) {
  const uint16_t colours[2] = {title, body};
  uint8_t rgb[2][3];
  for (unsigned i = 0; i < 2; ++i) {
    rgb[i][0] = ((colours[i] >> 11) & 31) * 255 / 31;
    rgb[i][1] = ((colours[i] >> 5) & 63) * 255 / 63;
    rgb[i][2] = (colours[i] & 31) * 255 / 31;
  }
  for (unsigned i = 0; i < cache->count; ++i) {
    uint32_t sample = cache->samples[i];
    const uint8_t *c = rgb[sample >> 27];
    blend(sample & 1023, (sample >> 10) & 511, c[0], c[1], c[2], (uint8_t)(sample >> 19));
  }
}
