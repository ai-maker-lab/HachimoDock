#pragma once

/* ESP32-P4 A/B update, boot validation, and transfer/restart activity guards. */

#include <stdbool.h>
#include <stdint.h>

#include "cJSON.h"
#include "esp_err.h"
#include "pet_p4_protocol.h"

#ifndef PET_P4_OTA_METADATA_CACHED
#define PET_P4_OTA_METADATA_CACHED 0
#endif
#if PET_P4_OTA_METADATA_CACHED
#include "esp_ota_ops.h"
#endif

#ifdef __cplusplus
extern "C" {
#endif

typedef bool (*pet_p4_ota_io_begin_fn)(void *ctx);
typedef void (*pet_p4_ota_io_end_fn)(void *ctx);

bool pet_p4_ota_io_configure(
  pet_p4_ota_io_begin_fn begin,
  pet_p4_ota_io_end_fn end,
  void *ctx
);
esp_err_t pet_p4_ota_init(
  pet_p4_runtime_state_t *state,
  pet_p4_send_line_fn send_line,
  void *ctx
);
/* Physical UART route from the transport owner, never a wire-supplied value. */
bool pet_p4_ota_uart_route(pet_p4_send_line_fn send_line, void *ctx);
bool pet_p4_ota_uart_active(void);
bool pet_p4_ota_handle_binary(const char *line, pet_p4_send_line_fn send_line, void *ctx);
bool pet_p4_ota_handle_topic(
  const char *topic,
  const cJSON *payload,
  pet_p4_send_line_fn send_line,
  void *ctx
);
void pet_p4_ota_runtime_ready(unsigned long long now_ms);
void pet_p4_ota_runtime_failed(unsigned long long now_ms);
void pet_p4_ota_process(unsigned long long now_ms);
void pet_p4_ota_send_status(pet_p4_send_line_fn send_line, void *ctx);
bool pet_p4_ota_active(void);
bool pet_p4_ota_transfer_active(void);
/* Fallback OTA slot size when the inactive update partition is unavailable. */
#if defined(PET_P4_SYSTEM_WIFI) && PET_P4_SYSTEM_WIFI
#define PET_P4_OTA_FALLBACK_IMAGE_BYTES 0x300000u
#else
#define PET_P4_OTA_FALLBACK_IMAGE_BYTES 0x280000u
#endif
/* Size of the inactive OTA slot that the next image must fit in. */
uint32_t pet_p4_ota_max_image_bytes(void);
#if PET_P4_OTA_METADATA_CACHED
/* Read-only observed native boot/validation result; no flash/MMU access or
 * long OTA mutex wait. An error is unavailable, never invented validity. */
esp_err_t pet_p4_ota_observed_image_state(esp_ota_img_states_t *out);
#endif

#ifdef __cplusplus
}
#endif
