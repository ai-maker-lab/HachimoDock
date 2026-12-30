/* Explicit opt-in for button recordings on one negotiated serial route.
 * A zero epoch always selects the original transport. No PCM is logged. */
#pragma once
#include <stdbool.h>
#include <stdint.h>
#include "pet_p4_protocol.h"

struct cJSON;
#define PET_P4_PTT_ENGINE "p4-ptt-v2"
#if PET_P4_SERIAL_CONTROL_NEGOTIATED
void pet_p4_ptt_bind(pet_p4_send_line_fn send, void *ctx, bool opt_in, bool changed);
uint32_t pet_p4_ptt_epoch(pet_p4_send_line_fn send, void *ctx);
bool pet_p4_ptt_send(pet_p4_send_line_fn send, void *ctx, uint32_t epoch, const char *line);
void pet_p4_ptt_tx_diagnostics(struct cJSON *payload);
#else
static inline uint32_t pet_p4_ptt_epoch(pet_p4_send_line_fn send, void *ctx) {
  (void)send; (void)ctx; return 0;
}
static inline bool pet_p4_ptt_send(pet_p4_send_line_fn send, void *ctx, uint32_t epoch, const char *line) {
  (void)send; (void)ctx; (void)epoch; (void)line; return false;
}
static inline void pet_p4_ptt_tx_diagnostics(struct cJSON *payload) { (void)payload; }
#endif
