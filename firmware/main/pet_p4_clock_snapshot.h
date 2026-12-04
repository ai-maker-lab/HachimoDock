#pragma once

#include <stdbool.h>
#include <stdint.h>

bool pet_p4_miniapp_clock_snapshot(uint64_t now_ms, uint64_t *utc_ms,
                                  int32_t *offset, uint32_t *age_ms);
