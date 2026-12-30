#pragma once
#include "pet_p4_sleep_schedule.h"
#include "pet_p4_work_calendar.h"

/* Apply the work calendar to local civil days at the device's current offset. */
#define PET_SLEEP_DAY_MS 86400000ULL
#define PET_SLEEP_TAG 0x53000000U
#define PET_SLEEP_GRACE_MS 60000ULL

static inline bool pet_sleep_valid(pet_sleep_schedule_t plan) {
  return plan.wake_minute < plan.sleep_minute && plan.sleep_minute < 1440;
}

static inline bool pet_sleep_clock_valid(uint64_t utc_ms, int32_t offset_min) {
  return utc_ms >= 1577836800000ULL && utc_ms < 4102444800000ULL &&
    offset_min >= -840 && offset_min <= 840;
}

/* A single versioned NVS value so power loss cannot leave half a time pair. */
static inline uint32_t pet_sleep_pack(pet_sleep_schedule_t plan) {
  return PET_SLEEP_TAG | ((uint32_t)plan.enabled << 23) | ((uint32_t)plan.weekdays << 22) |
    ((uint32_t)plan.sleep_minute << 11) | plan.wake_minute;
}

static inline pet_sleep_schedule_t pet_sleep_unpack(uint32_t word) {
  pet_sleep_schedule_t plan = {
    .enabled = (word >> 23) & 1,
    .weekdays = (word >> 22) & 1,
    .sleep_minute = (word >> 11) & 2047,
    .wake_minute = word & 2047,
  };
  if ((word & 0xff000000U) != PET_SLEEP_TAG || !pet_sleep_valid(plan))
    return (pet_sleep_schedule_t){.enabled = false, .sleep_minute = 20 * 60,
                                  .wake_minute = 9 * 60, .weekdays = true};
  return plan;
}

/* Return an absolute deadline, not a delay measured from the start of a busy
 * operation. If we miss the interval entirely we must remain awake. */
static inline uint64_t pet_sleep_next_wake(pet_sleep_schedule_t plan, uint64_t utc_ms,
                                           int32_t offset_min) {
  if (!plan.enabled || !pet_sleep_valid(plan) || !pet_sleep_clock_valid(utc_ms, offset_min)) return 0;
  const uint64_t local = (uint64_t)((int64_t)utc_ms + (int64_t)offset_min * 60000);
  const uint32_t today_ms = local % PET_SLEEP_DAY_MS;
  const uint32_t wake = plan.wake_minute * 60000U;
  const uint32_t sleep = plan.sleep_minute * 60000U;
  const uint32_t today = local / PET_SLEEP_DAY_MS;
  for (unsigned days = 0; days <= 14; ++days) {
    if (plan.weekdays && !pet_work_calendar_is_workday(today + days)) continue;
    if (days == 0 && today_ms >= wake) {
      if (today_ms < sleep) return 0;
      continue;
    }
    return utc_ms - today_ms + days * PET_SLEEP_DAY_MS + wake;
  }
  /* Fail awake if there is no known opening in the next two weeks. */
  return 0;
}
