#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <string.h>

/* Protocol and statistics accept unvalidated input. Keep their existing
 * treatment of incomplete characters and malformed continuation bytes. */
static inline void pet_text_copy_prefix(char *dest, size_t dest_size, const char *src) {
  if (!dest || dest_size == 0) return;
  if (!src) src = "";
  size_t limit = dest_size - 1;
  size_t copied = 0;
  while (copied < limit && src[copied]) {
    unsigned char lead = (unsigned char) src[copied];
    size_t width = lead < 0x80 ? 1 : ((lead & 0xE0) == 0xC0 ? 2 : ((lead & 0xF0) == 0xE0 ? 3 : 4));
    if (copied + width > limit) break;
    bool valid = true;
    for (size_t i = 1; i < width; i += 1) {
      if (!src[copied + i] || (((unsigned char) src[copied + i] & 0xC0) != 0x80)) {
        valid = false;
        break;
      }
    }
    copied += valid ? width : 1;
  }
  memcpy(dest, src, copied);
  dest[copied] = '\0';
}

/* Display strings are already UTF-8. Limit reads to the output capacity. */
static inline void pet_text_copy_utf8(char *dest, size_t dest_size, const char *src) {
  size_t len;
  if (!dest || dest_size == 0) return;
  if (!src) src = "";
  const char *end = memchr(src, 0, dest_size);
  len = end ? (size_t)(end - src) : dest_size - 1;
  if (!end) {
    while (len > 0 && (((unsigned char) src[len] & 0xc0U) == 0x80U)) len -= 1;
  }
  memcpy(dest, src, len);
  dest[len] = '\0';
}
