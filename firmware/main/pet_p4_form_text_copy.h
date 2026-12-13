#pragma once

/* Private to the v2/v3 form cores, including their freestanding WASM preview.
 * Values have a stable 64-byte zero-padded representation. */
static void copy_text(char out[64], const char *text) {
  unsigned i = 0;
  for (; i < 63 && text[i]; ++i) out[i] = text[i];
  out[i] = 0;
  for (++i; i < 64; ++i) out[i] = 0;
}
