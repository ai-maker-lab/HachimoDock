/* Daily P4 power schedule. Configuration is durable, the time anchor is not:
 * after loss of power wait for a real host/SNTP clock before switching off. */
#include "pet_p4_sleep_policy.h"
#include "pet_p4_clock_snapshot.h"
#include "pet_p4_lcd.h"
#include "pet_p4_wifi_clock.h"
#include "esp_attr.h"
#include "esp_sleep.h"
#include "esp_timer.h"
#include "nvs.h"
#include <stdatomic.h>

#define SCHEDULE_NS "pet_sleep"
#define SCHEDULE_KEY "plan_v1"

static _Atomic uint32_t current_plan;
static uint64_t next_check_ms;

/* Deep sleep reboots the P4. For USB-only devices retain the timer's absolute
 * deadline so they can run the next daily cycle even without a PC. Never use
 * this as a boot-time timestamp after a power cycle or manual reset. */
static RTC_DATA_ATTR uint64_t timer_utc_ms;
static RTC_DATA_ATTR int32_t timer_offset;

pet_sleep_schedule_t pet_sleep_schedule_get(void) {
  return pet_sleep_unpack(atomic_load(&current_plan));
}

void pet_sleep_schedule_load(void) {
  uint32_t word = 0;
  nvs_handle_t nvs;
  if (nvs_open(SCHEDULE_NS, NVS_READONLY, &nvs) == ESP_OK) {
    if (nvs_get_u32(nvs, SCHEDULE_KEY, &word) != ESP_OK) word = 0;
    nvs_close(nvs);
  }
  atomic_store(&current_plan, word);
  if (esp_sleep_get_wakeup_cause() == ESP_SLEEP_WAKEUP_TIMER &&
      pet_sleep_clock_valid(timer_utc_ms, timer_offset)) {
    /* Anchor at monotonic zero. A subsequent host heartbeat or SNTP calibration
     * supersedes the RTC estimate through the normal device clock path. */
    pet_p4_miniapp_clock_set(0, timer_utc_ms, timer_offset);
  }
  timer_utc_ms = 0;
  next_check_ms = esp_timer_get_time() / 1000ULL + PET_SLEEP_GRACE_MS;
}

bool pet_sleep_schedule_save(pet_sleep_schedule_t plan, uint64_t utc_ms, int32_t offset_min) {
  if (!pet_sleep_valid(plan) || !pet_sleep_clock_valid(utc_ms, offset_min)) return false;
  const uint32_t word = pet_sleep_pack(plan);
  if (word != atomic_load(&current_plan)) {
    nvs_handle_t nvs;
    if (nvs_open(SCHEDULE_NS, NVS_READWRITE, &nvs) != ESP_OK) return false;
    esp_err_t err = nvs_set_u32(nvs, SCHEDULE_KEY, word);
    if (err == ESP_OK) err = nvs_commit(nvs);
    nvs_close(nvs);
    if (err != ESP_OK) return false;
    atomic_store(&current_plan, word);
  }
  const uint64_t now = esp_timer_get_time() / 1000ULL;
  pet_p4_miniapp_clock_set(now, utc_ms, offset_min);
  /* Let the ACK leave and allow recovery if saved during an off interval. */
  next_check_ms = now + PET_SLEEP_GRACE_MS;
  return true;
}

void pet_sleep_schedule_recheck_after_ack(void) {
  /* Leave time for the host to consume the ACK and update its sleep notice
   * binding. The ordinary idle, checkpoint and timer gates still run. */
  next_check_ms = esp_timer_get_time() / 1000ULL + 3000ULL;
}

uint64_t pet_sleep_schedule_due(uint64_t now_ms) {
  if (now_ms < next_check_ms) return 0;
  next_check_ms = now_ms + 1000;
  const pet_sleep_schedule_t plan = pet_sleep_schedule_get();
  uint64_t utc;
  int32_t offset;
  uint32_t age;
  if (!plan.enabled || !pet_p4_miniapp_clock_snapshot(now_ms, &utc, &offset, &age)) return 0;
  return pet_sleep_next_wake(plan, utc, offset);
}

void pet_sleep_schedule_enter(uint64_t wake_utc_ms) {
  const uint64_t now = esp_timer_get_time() / 1000ULL;
  const pet_sleep_schedule_t plan = pet_sleep_schedule_get();
  uint64_t utc;
  int32_t offset;
  uint32_t age;
  if (!pet_p4_miniapp_clock_snapshot(now, &utc, &offset, &age) ||
      wake_utc_ms <= utc + 2000 ||
      wake_utc_ms != pet_sleep_next_wake(plan, utc, offset)) return;
  const uint64_t delay_us = (wake_utc_ms - utc) * 1000ULL;
  /* Never blank the screen unless a timer wake has been accepted by IDF. */
  if (esp_sleep_enable_timer_wakeup(delay_us) != ESP_OK) return;
  timer_utc_ms = wake_utc_ms;
#if PET_P4_SYSTEM_WIFI
  /* A manually selected display zone must not replace the PC's auto offset. */
  timer_offset = pet_wifi_clock_auto_offset();
#else
  timer_offset = offset;
#endif
  pet_p4_lcd_power_down();
  /* No cancellation, retries or other traffic beyond this point. */
  pet_sleep_schedule_notify(plan, wake_utc_ms);
  esp_deep_sleep_start();
}
