/* Appearance switch cross-fade: pure blend math and transition state machine.
 * No RTOS, heap, PPA or renderer globals: the host tests run this exact code. */
#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

/* Length of the cross-fade, and how much of it the first presented frame of
 * the new clip already counts as elapsed (about one render tick), so the old
 * picture is not simply held for one more tick before the fade starts. */
#ifndef PET_P4_FADE_MS
#define PET_P4_FADE_MS 250U
#endif
#define PET_FADE_LEAD_MS 33U
#define PET_FADE_PATH_MAX 128

/* Weight of the new frame, 0..32. result = (to * w + from * (32 - w)) >> 5 per
 * RGB565 channel, floor. Used by the CPU path and as the host reference. */
#define PET_FADE_STEPS 32U

static inline unsigned pet_fade_alpha5(uint8_t alpha8) {
  return ((unsigned)alpha8 * PET_FADE_STEPS + 127U) / 255U;
}

/* Per-channel reference in native 5/6/5 units. */
static inline uint16_t pet_fade_pixel_ref5(uint16_t from, uint16_t to, unsigned w) {
  unsigned r = (((to >> 11) & 31U) * w + ((from >> 11) & 31U) * (PET_FADE_STEPS - w)) >> 5;
  unsigned g = (((to >> 5) & 63U) * w + ((from >> 5) & 63U) * (PET_FADE_STEPS - w)) >> 5;
  unsigned b = ((to & 31U) * w + (from & 31U) * (PET_FADE_STEPS - w)) >> 5;
  return (uint16_t)((r << 11) | (g << 5) | b);
}

/* Reference for the hardware blender: RGB565 expanded to 8 bit by bit
 * replication, linear 8-bit alpha, truncated back. Only used to sanity-check
 * the PPA result, with a tolerance. */
static inline uint16_t pet_fade_pixel_ref8(uint16_t from, uint16_t to, uint8_t alpha8) {
  unsigned fr = (from >> 11) & 31U, fg = (from >> 5) & 63U, fb = from & 31U;
  unsigned tr = (to >> 11) & 31U, tg = (to >> 5) & 63U, tb = to & 31U;
  fr = (fr << 3) | (fr >> 2); fg = (fg << 2) | (fg >> 4); fb = (fb << 3) | (fb >> 2);
  tr = (tr << 3) | (tr >> 2); tg = (tg << 2) | (tg >> 4); tb = (tb << 3) | (tb >> 2);
  unsigned a = alpha8, ia = 255U - alpha8;
  unsigned r = (tr * a + fr * ia) / 255U, g = (tg * a + fg * ia) / 255U, b = (tb * a + fb * ia) / 255U;
  return (uint16_t)(((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3));
}

static inline bool pet_fade_pixel_close(uint16_t a, uint16_t b, unsigned tolerance) {
  int dr = (int)((a >> 11) & 31U) - (int)((b >> 11) & 31U);
  int dg = (int)((a >> 5) & 63U) - (int)((b >> 5) & 63U);
  int db = (int)(a & 31U) - (int)(b & 31U);
  if (dr < 0) dr = -dr;
  if (dg < 0) dg = -dg;
  if (db < 0) db = -db;
  return (unsigned)dr <= tolerance && (unsigned)dg <= tolerance && (unsigned)db <= tolerance;
}

/* Spread the three channels into one 32-bit word with guard bits (blue 0-4,
 * red 11-15, green 21-26) so a single multiply blends all of them. Each
 * product stays below 1024 per field and cannot leak into its neighbour. */
#define PET_FADE_SPREAD_MASK 0x07E0F81FU
static inline uint16_t pet_fade_pixel(uint16_t from, uint16_t to, unsigned w) {
  uint32_t f = ((uint32_t)from | ((uint32_t)from << 16)) & PET_FADE_SPREAD_MASK;
  uint32_t t = ((uint32_t)to | ((uint32_t)to << 16)) & PET_FADE_SPREAD_MASK;
  uint32_t m = ((t * w + f * (PET_FADE_STEPS - w)) >> 5) & PET_FADE_SPREAD_MASK;
  return (uint16_t)(m | (m >> 16));
}

/* In place: dst holds the new frame on entry and the blend on return. */
static inline void pet_fade_blend_rows(uint16_t *dst, const uint16_t *from, size_t pixels, unsigned w) {
  if (!dst || !from || w >= PET_FADE_STEPS) return;
  if (w == 0) { memcpy(dst, from, pixels * sizeof(*dst)); return; }
  for (size_t i = 0; i < pixels; i++) dst[i] = pet_fade_pixel(from[i], dst[i], w);
}

typedef enum { PET_FADE_IDLE = 0, PET_FADE_ARMED, PET_FADE_RUNNING } pet_fade_phase_t;

typedef struct {
  char path[PET_FADE_PATH_MAX];
  uint64_t selection_ms;
  uint64_t start_ms;
  bool have_key;
  pet_fade_phase_t phase;
} pet_fade_t;

/* Forget everything, including the identity of the clip on screen. */
static inline void pet_fade_reset(pet_fade_t *f) {
  if (f) memset(f, 0, sizeof(*f));
}

/* Drop a transition in progress; the clip identity stays known. */
static inline void pet_fade_cancel(pet_fade_t *f) {
  if (f) f->phase = PET_FADE_IDLE;
}

/* Called every frame with the clip the behavior machine selected, before the
 * frame is drawn. Returns true exactly when the caller must snapshot the
 * picture that is on screen now: a different clip (or a restart of a one-shot
 * clip) was selected while a previous picture is valid. A switch during a
 * running fade snapshots the half-blended picture, so the new fade continues
 * from what the user currently sees. A second switch before the first new
 * frame was drawn keeps the existing snapshot (the screen did not change). */
static inline bool pet_fade_observe(pet_fade_t *f, const char *path, uint64_t selection_ms,
                                    bool play_once, bool previous_valid) {
  if (!f || !path) return false;
  bool switched = f->have_key
    && (strncmp(f->path, path, PET_FADE_PATH_MAX) != 0 || (play_once && f->selection_ms != selection_ms));
  strncpy(f->path, path, PET_FADE_PATH_MAX - 1);
  f->path[PET_FADE_PATH_MAX - 1] = '\0';
  f->selection_ms = selection_ms;
  f->have_key = true;
  if (!switched) return false;
  if (!previous_valid) { f->phase = PET_FADE_IDLE; return false; }
  if (f->phase == PET_FADE_ARMED) return false;
  f->phase = PET_FADE_ARMED;
  return true;
}

/* The first frame of the new clip was drawn: the fade clock starts. */
static inline void pet_fade_presented(pet_fade_t *f, uint64_t now_ms) {
  if (!f || f->phase != PET_FADE_ARMED) return;
  f->phase = PET_FADE_RUNNING;
  f->start_ms = now_ms > PET_FADE_LEAD_MS ? now_ms - PET_FADE_LEAD_MS : 0;
}

/* Weight of the new frame (0..255) for this frame. False when no fade is
 * running or it just finished (the phase returns to IDLE). */
static inline bool pet_fade_weight(pet_fade_t *f, uint64_t now_ms, uint8_t *weight) {
  if (!f || !weight || f->phase != PET_FADE_RUNNING) return false;
  uint64_t elapsed = now_ms > f->start_ms ? now_ms - f->start_ms : 0;
  if (elapsed >= PET_P4_FADE_MS) { f->phase = PET_FADE_IDLE; return false; }
  *weight = (uint8_t)(elapsed * 255U / PET_P4_FADE_MS);
  return true;
}
