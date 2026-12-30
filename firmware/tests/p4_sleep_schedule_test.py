"""Exercise the production schedule with an isolated NVS, RTC, display and clock."""
import ctypes
from datetime import date, timedelta
from pathlib import Path
import subprocess

MAIN = Path(__file__).resolve().parents[1] / "main"


def test_recurring_power_schedule(tmp_path):
    for name, header in {
        "esp_attr.h": "#define RTC_DATA_ATTR",
        "esp_err.h": "typedef int esp_err_t;\n#define ESP_OK 0",
        "esp_timer.h": "int64_t esp_timer_get_time(void);",
        "esp_sleep.h": """
#define ESP_SLEEP_WAKEUP_TIMER 4
int esp_sleep_get_wakeup_cause(void);
int esp_sleep_enable_timer_wakeup(uint64_t);
void esp_deep_sleep_start(void);
""",
        "nvs.h": """
#define NVS_READONLY 0
#define NVS_READWRITE 1
typedef unsigned nvs_handle_t;
int nvs_open(const char *, int, nvs_handle_t *);
void nvs_close(nvs_handle_t);
int nvs_commit(nvs_handle_t);
int nvs_get_u32(nvs_handle_t, const char *, uint32_t *);
int nvs_set_u32(nvs_handle_t, const char *, uint32_t);
""",
    }.items():
        (tmp_path / name).write_text(header + "\n")
    unit = tmp_path / "power.c"
    unit.write_text(r"""
#include <assert.h>
#include <string.h>
#include "pet_p4_sleep_schedule.c"

#define MINUTE 60000ULL
#define HOUR (60 * MINUTE)
#define FRIDAY 1767916800000ULL /* 2026-01-09 UTC, an ordinary Friday */
static uint64_t mono, anchor, anchor_at, armed;
static int32_t zone;
static int wake_reason, off, asleep, commits, notices;
static bool fail_commit, fail_arm;
static uint32_t disk, candidate;

int64_t esp_timer_get_time(void) { return mono * 1000; }
bool pet_p4_miniapp_clock_set(uint64_t at, uint64_t epoch, int32_t offset) {
  anchor = epoch; anchor_at = at; zone = offset; return true;
}
bool pet_p4_miniapp_clock_snapshot(uint64_t at, uint64_t *utc, int32_t *offset, uint32_t *age) {
  if (!anchor) return false;
  *utc = anchor + at - anchor_at; *offset = zone; *age = at - anchor_at; return true;
}
int32_t pet_wifi_clock_auto_offset(void) { return zone; }
int nvs_open(const char *name, int mode, unsigned *h) {
  assert(!strcmp(name,"pet_sleep")); *h = 1; return !disk && !mode;
}
void nvs_close(unsigned h) { assert(h); }
int nvs_get_u32(unsigned h, const char *k, uint32_t *v) {
  assert(h && !strcmp(k,"plan_v1")); *v = disk; return 0;
}
int nvs_set_u32(unsigned h, const char *k, uint32_t v) {
  assert(h && !strcmp(k,"plan_v1")); candidate = v; return 0;
}
int nvs_commit(unsigned h) {
  assert(h); if (fail_commit) return 1;
  disk = candidate; commits++; return 0;
}
int esp_sleep_get_wakeup_cause(void) { return wake_reason; }
int esp_sleep_enable_timer_wakeup(uint64_t us) {
  if (fail_arm) return 1;
  assert(!off && us); armed = us; return 0;
}
void pet_p4_lcd_power_down(void) { assert(armed); off++; }
void pet_sleep_schedule_notify(pet_sleep_schedule_t plan, uint64_t wake) {
  assert(armed && off == 1 && !notices && !asleep);
  assert(plan.enabled && pet_sleep_pack(plan) == disk && wake == timer_utc_ms);
  notices++;
}
void esp_deep_sleep_start(void) { assert(off == 1 && notices == 1); asleep++; }

static void restart(int cause) {
  wake_reason = cause; mono = 0; anchor = 0; off = 0; armed = 0; asleep = notices = 0;
  pet_sleep_schedule_load();
}
int main(void) {
  restart(0);
  pet_sleep_schedule_t p = pet_sleep_schedule_get();
  assert(!p.enabled && p.wake_minute == 540 && p.sleep_minute == 1200 && p.weekdays);
  assert(!disk && !commits);
  assert(!pet_sleep_unpack(UINT32_MAX).enabled);
  assert(!pet_sleep_unpack(PET_SLEEP_TAG | (1u<<23)).enabled);
  /* An existing v1 daily plan, even if it matched the previous defaults,
   * must survive without a migration write. */
  disk = 0x53000000U | (1140U << 11) | 540U;
  restart(0);
  p = pet_sleep_schedule_get();
  assert(!p.enabled && p.wake_minute == 540 && p.sleep_minute == 1140 && !p.weekdays);
  assert(pet_sleep_pack(p) == disk && !commits);
  p.enabled = true;
  /* Sweep each minute of a full week against an independent workday rule. */
  const uint64_t monday = FRIDAY + 3*PET_SLEEP_DAY_MS;
  const int offsets[] = {-840,-330,0,345,480,840};
  for (unsigned i=0; i<sizeof(offsets)/sizeof(offsets[0]); i++) {
    int tz = offsets[i];
    for (int weekly=0; weekly<=1; weekly++) {
      p.weekdays = weekly;
      for (int day=0; day<7; day++) for (int minute=0; minute<1440; minute++) {
        uint64_t local0 = monday + day*PET_SLEEP_DAY_MS - (int64_t)tz*60000;
        uint64_t utc = local0 + minute*MINUTE + 375;
        bool on = (!weekly || day<5) && minute>=540 && minute<1140;
        int next = day + (minute>=540);
        if (weekly && next>=5) next=7;
        uint64_t expected = local0 + (next-day)*PET_SLEEP_DAY_MS + 9*HOUR;
        assert(pet_sleep_next_wake(p,utc,tz)==(on ? 0 : expected));
      }
    }
  }
  p.weekdays = true;
  uint64_t start = FRIDAY + 11*HOUR; /* Friday 19:00 UTC+8 */
  assert(!pet_sleep_schedule_save(p,start,841));
  assert(!pet_sleep_schedule_save(p,0,480));
  assert(pet_sleep_schedule_save(p,start,480));
  assert(pet_sleep_schedule_save(p,start,480) && commits==1);
  assert(!pet_sleep_schedule_due(59999));
  mono = MINUTE;
  uint64_t wake = pet_sleep_schedule_due(mono);
  assert(wake==monday+HOUR);
  fail_arm = true; pet_sleep_schedule_enter(wake);
  assert(!off && !asleep && !armed && !notices);
  fail_arm = false; pet_sleep_schedule_enter(wake);
  assert(armed==(62*HOUR-MINUTE)*1000ULL && off==1 && asleep==1);
  restart(ESP_SLEEP_WAKEUP_TIMER);
  assert(anchor==wake && zone==480 && pet_sleep_schedule_get().weekdays);
  /* Entire next cycle while still disconnected from the desktop. */
  mono=MINUTE; assert(!pet_sleep_schedule_due(mono));
  mono=10*HOUR; wake=pet_sleep_schedule_due(mono);assert(wake==monday+25*HOUR);
  /* Deferred during OTA until after opening, so discard the old request. */
  mono=24*HOUR;pet_sleep_schedule_enter(wake);assert(!off && !asleep && !notices);
  restart(0);mono=MINUTE;assert(!pet_sleep_schedule_due(mono));
  p.enabled=false;fail_commit=true;assert(!pet_sleep_schedule_save(p,start,480));
  assert(pet_sleep_schedule_get().enabled);
  fail_commit=false;assert(pet_sleep_schedule_save(p,start,480));
  restart(0);assert(!pet_sleep_schedule_get().enabled);
  pet_p4_miniapp_clock_set(0,start,480);assert(!pet_sleep_schedule_due(MINUTE));
  p.enabled=true;p.wake_minute=0;p.sleep_minute=1;
  assert(pet_sleep_schedule_save(p,FRIDAY,0));
  assert(pet_sleep_next_wake(p,FRIDAY,0)==0);
  assert(pet_sleep_next_wake(p,FRIDAY+MINUTE,0)==monday);
  p.wake_minute=1;assert(!pet_sleep_schedule_save(p,FRIDAY,0));
  p.wake_minute=2;assert(!pet_sleep_schedule_save(p,FRIDAY,0));
  p.sleep_minute=1440;assert(!pet_sleep_schedule_save(p,FRIDAY,0));
  /* Awake to change the one-minute schedule. The shorter interval starts
   * when the ACK leaves, even if NVS or USB took some time. */
  restart(0);
  p=(pet_sleep_schedule_t){.enabled=true,.wake_minute=1237,.sleep_minute=1238};
  assert(pet_sleep_schedule_save(p,FRIDAY+11*HOUR,0));
  mono=370;pet_sleep_schedule_recheck_after_ack();
  assert(!pet_sleep_schedule_due(3369));
  mono=3370;wake=pet_sleep_schedule_due(mono);
  assert(wake==FRIDAY+1237*MINUTE);
  pet_sleep_schedule_enter(wake);
  assert(asleep==1 && notices==1 && armed==(wake-FRIDAY-11*HOUR-mono)*1000ULL);
  restart(0);
  pet_p4_miniapp_clock_set(0,FRIDAY+11*HOUR,0);
  assert(!pet_sleep_schedule_due(59999));
  /* The current minute is now in the new awake interval. */
  p.wake_minute=540;p.sleep_minute=1140;
  assert(pet_sleep_schedule_save(p,FRIDAY+11*HOUR,0));
  pet_sleep_schedule_recheck_after_ack();
  mono=3000;assert(!pet_sleep_schedule_due(mono));
  pet_sleep_schedule_enter(wake);
  assert(!off && !notices && !asleep);
  /* A later ordinary edit reinstates the full recovery window. */
  assert(pet_sleep_schedule_save(p,FRIDAY+20*HOUR,0));
  assert(!pet_sleep_schedule_due(mono+59999));
  assert(pet_sleep_schedule_due(mono+60000)==FRIDAY+33*HOUR);
  /* Sat 2026-02-14 is a working day. After 20:00 local, one long RTC
   * timer must cover all nine days off and wake Tue 02-24 at 09:00. */
  restart(0);
  p = (pet_sleep_schedule_t){.enabled=true,.weekdays=true,.wake_minute=540,.sleep_minute=1200};
  const uint64_t feb14 = 20498 * PET_SLEEP_DAY_MS;
  start = feb14 + 12 * HOUR;
  assert(pet_sleep_schedule_save(p, start, 480));
  mono = MINUTE;
  wake = pet_sleep_schedule_due(mono);
  assert(wake == feb14 + 10 * PET_SLEEP_DAY_MS + HOUR);
  pet_sleep_schedule_enter(wake);
  assert(armed == (wake - start - mono) * 1000ULL && notices == 1 && asleep == 1);
  restart(ESP_SLEEP_WAKEUP_TIMER);
  assert(anchor == wake && !pet_sleep_schedule_due(MINUTE));
  assert(pet_sleep_schedule_get().weekdays && pet_sleep_schedule_get().sleep_minute == 1200);
  return 0;
}
""")
    exe = tmp_path / "power"
    for wifi in (0, 1):
        subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                        f"-DPET_P4_SYSTEM_WIFI={wifi}", "-I", str(tmp_path),
                        "-I", str(MAIN), str(unit), "-o", str(exe)], check=True)
        subprocess.run([str(exe)], check=True)


def test_sleep_work_calendar(tmp_path):
    """Check both edges of each local day and each next deadline across years."""
    unit = tmp_path / "calendar.c"
    unit.write_text(r"""
#include "pet_p4_sleep_policy.h"
uint64_t next_wake(uint64_t utc, int32_t zone, bool weekdays) {
  pet_sleep_schedule_t plan = {
    .enabled=true, .weekdays=weekdays, .wake_minute=540, .sleep_minute=1200
  };
  return pet_sleep_next_wake(plan, utc, zone);
}
""")
    lib = tmp_path / "calendar.so"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fPIC", "-shared",
                    "-I", str(MAIN), str(unit), "-o", str(lib)], check=True)
    next_wake = ctypes.CDLL(str(lib)).next_wake
    next_wake.argtypes = [ctypes.c_uint64, ctypes.c_int32, ctypes.c_bool]
    next_wake.restype = ctypes.c_uint64

    # Inclusive ranges from the annual notices. Dates outside these years
    # exercise the weekday fallback, including both adjacent leap years.
    exceptions = {}
    for year, days_off, work in [
        (2025, "0101 0128-0204 0404-0406 0501-0505 0531-0602 1001-1008",
         "0126 0208 0427 0928 1011"),
        (2026, "0101-0103 0215-0223 0404-0406 0501-0505 0619-0621 0925-0927 1001-1007",
         "0104 0214 0228 0509 0920 1010"),
        (2027, "0101-0103 0205-0213 0403-0405 0501-0505 0609 0915 1001-1007",
         "0131 0214 0508 0926 1009"),
    ]:
        for is_work, dates in [(False, days_off), (True, work)]:
            for span in dates.split():
                bounds = [date(year, int(v[:2]), int(v[2:])) for v in span.split("-")]
                day = bounds[0]
                while day <= bounds[-1]:
                    assert day not in exceptions
                    exceptions[day] = is_work
                    day += timedelta(days=1)

    def working(day):
        return exceptions.get(day, day.weekday() < 5)

    epoch = date(1970, 1, 1)
    one_day = 86_400_000
    opens, closes = 9 * 3_600_000, 20 * 3_600_000
    day = date(2024, 2, 28)
    while day <= date(2028, 3, 1):
        for elapsed in (0, opens - 1, opens, closes - 1, closes, one_day - 1):
            candidate = day if elapsed < opens else day + timedelta(days=1)
            while not working(candidate):
                candidate += timedelta(days=1)
            for offset in (-840, 0, 480, 840):
                midnight = (day - epoch).days * one_day - offset * 60_000
                now = midnight + elapsed
                active = opens <= elapsed < closes
                expected = 0 if active and working(day) else midnight + (candidate - day).days * one_day + opens
                assert next_wake(now, offset, True) == expected, (day, elapsed, offset, candidate)
                daily = 0 if active else midnight + opens + (one_day if elapsed >= closes else 0)
                assert next_wake(now, offset, False) == daily, (day, elapsed, offset)
        day += timedelta(days=1)
