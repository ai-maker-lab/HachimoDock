#pragma once

#include <stdbool.h>
#include <stdint.h>

/* Internal callers must validate the timestamp and offset before publishing. */
bool pet_p4_miniapp_clock_set(uint64_t ms, uint64_t utc_ms, int32_t offset_min);
bool pet_p4_miniapp_clock_snapshot(uint64_t now_ms, uint64_t *utc_ms,
                                  int32_t *offset, uint32_t *age_ms);
