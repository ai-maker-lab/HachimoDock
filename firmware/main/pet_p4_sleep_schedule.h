#pragma once
#include <stdbool.h>
#include <stdint.h>

typedef struct {
  bool enabled;
  uint16_t sleep_minute;
  uint16_t wake_minute;
  bool weekdays;
} pet_sleep_schedule_t;

void pet_sleep_schedule_load(void);
pet_sleep_schedule_t pet_sleep_schedule_get(void);
/* Save and tick run under the device state mutex. Hello snapshots do not. */
bool pet_sleep_schedule_save(pet_sleep_schedule_t plan, uint64_t utc_ms, int32_t offset_min);
/* Called under the same mutex only after sending a successful applyNow ACK. */
void pet_sleep_schedule_recheck_after_ack(void);
uint64_t pet_sleep_schedule_due(uint64_t now_ms);
void pet_sleep_schedule_enter(uint64_t wake_utc_ms);
/* Final one-way handoff under the state mutex, after the timer is armed. */
void pet_sleep_schedule_notify(pet_sleep_schedule_t plan, uint64_t wake_utc_ms);
