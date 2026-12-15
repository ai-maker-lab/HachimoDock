#pragma once
/* One independently framed UART data chunk. The line reader has consumed LF.
 * Quoting JSON structural bytes prevents a dropped prefix from turning payload
 * bytes into a command. CRC protects the header and decoded body together. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include "esp_rom_crc.h"

#define PET_OTA_BINARY_NAME "p4-bin1"
#define PET_OTA_BINARY_PREFIX "~P4B1:"
#define PET_OTA_BINARY_MAX 4092U
#define PET_OTA_BINARY_ID 45U
#define PET_OTA_BINARY_HEADER 75U

/* These audited SDKs use the esp_ota_begin length only for the initial
 * erase. Unreviewed combinations keep IDF's sequential erase policy. */
#ifdef ESP_PLATFORM
#include "sdkconfig.h"
#endif
#if defined(CONFIG_IDF_TARGET_ESP32P4)
#include "esp_idf_version.h"
#if !CONFIG_SECURE_ENABLE_TEE && !CONFIG_SPI_FLASH_BYPASS_BLOCK_ERASE && ( \
    (ESP_IDF_VERSION == ESP_IDF_VERSION_VAL(5,5,1) && CONFIG_ESP_REV_MIN_FULL == 1 && CONFIG_ESP_REV_MAX_FULL == 199) || \
    (ESP_IDF_VERSION == ESP_IDF_VERSION_VAL(5,5,4) && CONFIG_ESP_REV_MIN_FULL == 300 && CONFIG_ESP_REV_MAX_FULL == 399))
#define PET_OTA_WINDOW_BYTES 65536U
#endif
#endif

typedef struct {
  char id[PET_OTA_BINARY_ID + 1];
  uint32_t seq, size, crc;
} pet_ota_binary_frame_t;

static inline bool pet_ota_hex_digit(char c) {
  return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
}

static inline bool pet_ota_binary_id_valid(const char *id) {
  if (!id || strlen(id) != PET_OTA_BINARY_ID || memcmp(id, "firmware-", 9)) return false;
  for (size_t i = 9; i < PET_OTA_BINARY_ID; ++i) {
    bool dash = i == 17 || i == 22 || i == 27 || i == 32;
    if (dash ? id[i] != '-' : !pet_ota_hex_digit(id[i])) return false;
  }
  return true;
}

static inline bool pet_ota_hex_field(const char *s, size_t digits, uint32_t *out) {
  uint32_t value = 0;
  for (size_t i = 0; i < digits; ++i) {
    if (!pet_ota_hex_digit(s[i])) return false;
    value = (value << 4) | (uint32_t)(s[i] <= '9' ? s[i] - '0' : s[i] - 'a' + 10);
  }
  *out = value;
  return s[digits] == ':';
}

static inline bool pet_ota_binary_header(const char *line, size_t length,
                                        pet_ota_binary_frame_t *out) {
  if (length < PET_OTA_BINARY_HEADER || length > PET_OTA_BINARY_HEADER + 2 * PET_OTA_BINARY_MAX
      || memcmp(line, PET_OTA_BINARY_PREFIX, 6) || line[51] != ':') return false;
  memcpy(out->id, line + 6, PET_OTA_BINARY_ID);
  out->id[PET_OTA_BINARY_ID] = 0;
  return pet_ota_binary_id_valid(out->id)
    && pet_ota_hex_field(line + 52, 8, &out->seq)
    && pet_ota_hex_field(line + 61, 4, &out->size)
    && pet_ota_hex_field(line + 66, 8, &out->crc)
    && out->size && out->size <= PET_OTA_BINARY_MAX;
}

static inline bool pet_ota_quoted(uint8_t byte) {
  return byte == 0 || byte == '\r' || byte == '\n' || byte == 0x1b
      || byte == '{' || byte == '}' || byte == '"' || byte == 0x11 || byte == 0x13;
}

static inline bool pet_ota_binary_decode(const char *line, size_t length,
    const pet_ota_binary_frame_t *frame, uint8_t out[PET_OTA_BINARY_MAX]) {
  if (length < PET_OTA_BINARY_HEADER || !frame->size || frame->size > PET_OTA_BINARY_MAX) return false;
  size_t used = 0;
  for (size_t i = PET_OTA_BINARY_HEADER; i < length; ++i) {
    uint8_t byte = (uint8_t)line[i];
    if (used >= frame->size) return false;
    if (byte == 0x1b) {
      if (++i == length) return false;
      byte = (uint8_t)line[i] ^ 0x40;
      if (!pet_ota_quoted(byte)) return false;
    } else if (pet_ota_quoted(byte)) {
      return false;
    }
    out[used++] = byte;
  }
  if (used != frame->size) return false;
  uint32_t crc = esp_rom_crc32_le(0, (const uint8_t *)line, 66);
  return esp_rom_crc32_le(crc, out, used) == frame->crc;
}
