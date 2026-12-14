#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

/* Renderer thread only. Keep both clocks around just the blocking copy.
 * Alternate CPU/PPA on eight real frames, verifying all four PPA frames.
 * A tie, missing progress or failed comparison keeps the CPU path. */
typedef struct {
  uint64_t cpu_us, ppa_us;
  unsigned samples;
  bool disabled;
} pet_wasm_copy_policy_t;

static inline bool pet_wasm_try_ppa(const pet_wasm_copy_policy_t *p) {
  return !p->disabled && (p->samples >= 8 || (p->samples & 1u));
}

static inline void pet_wasm_copy_time(pet_wasm_copy_policy_t *p, int64_t us) {
  if (p->disabled || p->samples >= 8) return;
  if (us <= 0 || us > 1000000) {
    p->disabled = true;
    return;
  }
  if (pet_wasm_try_ppa(p)) p->ppa_us += (uint64_t)us;
  else p->cpu_us += (uint64_t)us;
  if (++p->samples == 8 && p->ppa_us >= p->cpu_us) p->disabled = true;
}

/* Return false only when the in-flight frame needed repair. The caller
 * retains both buffers until this synchronous check and repair complete. */
static inline bool pet_wasm_copy_verify(pet_wasm_copy_policy_t *p, void *out,
                                        const void *in, size_t bytes) {
  if (!memcmp(out, in, bytes)) return true;
  p->disabled = true;
  memcpy(out, in, bytes);
  return false;
}
