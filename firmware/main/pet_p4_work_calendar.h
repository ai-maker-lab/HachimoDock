#pragma once
#include <stdbool.h>
#include <stdint.h>

/* Mainland China holiday and make-up workday notices, General Office of
 * the State Council. Each range uses the device's local civil date.
 * 2025 https://www.gov.cn/zhengce/zhengceku/202411/content_6986383.htm
 * 2026 https://www.gov.cn/zhengce/zhengceku/202511/content_7047091.htm
 * 2027 https://www.gov.cn/zhengce/zhengceku/202611/content_7085102.htm
 *
 * first is the number of days since 1970-01-01. Keep ranges sorted and
 * disjoint. The host test checks every day against Gregorian dates. */
static inline bool pet_work_calendar_is_workday(uint32_t day) {
  static const struct {
    uint16_t first;
    uint8_t length;
    bool work;
  } ranges[] = {
    {20089, 1, false}, /* 2025-01-01 */
    {20114, 1, true},  /* 2025-01-26 */
    {20116, 8, false}, /* 2025-01-28 through 2025-02-04 */
    {20127, 1, true},  /* 2025-02-08 */
    {20182, 3, false}, /* 2025-04-04 through 2025-04-06 */
    {20205, 1, true},  /* 2025-04-27 */
    {20209, 5, false}, /* 2025-05-01 through 2025-05-05 */
    {20239, 3, false}, /* 2025-05-31 through 2025-06-02 */
    {20359, 1, true},  /* 2025-09-28 */
    {20362, 8, false}, /* 2025-10-01 through 2025-10-08 */
    {20372, 1, true},  /* 2025-10-11 */

    {20454, 3, false}, /* 2026-01-01 through 2026-01-03 */
    {20457, 1, true},  /* 2026-01-04 */
    {20498, 1, true},  /* 2026-02-14 */
    {20499, 9, false}, /* 2026-02-15 through 2026-02-23 */
    {20512, 1, true},  /* 2026-02-28 */
    {20547, 3, false}, /* 2026-04-04 through 2026-04-06 */
    {20574, 5, false}, /* 2026-05-01 through 2026-05-05 */
    {20582, 1, true},  /* 2026-05-09 */
    {20623, 3, false}, /* 2026-06-19 through 2026-06-21 */
    {20716, 1, true},  /* 2026-09-20 */
    {20721, 3, false}, /* 2026-09-25 through 2026-09-27 */
    {20727, 7, false}, /* 2026-10-01 through 2026-10-07 */
    {20736, 1, true},  /* 2026-10-10 */

    {20819, 3, false}, /* 2027-01-01 through 2027-01-03 */
    {20849, 1, true},  /* 2027-01-31 */
    {20854, 9, false}, /* 2027-02-05 through 2027-02-13 */
    {20863, 1, true},  /* 2027-02-14 */
    {20911, 3, false}, /* 2027-04-03 through 2027-04-05 */
    {20939, 5, false}, /* 2027-05-01 through 2027-05-05 */
    {20946, 1, true},  /* 2027-05-08 */
    {20978, 1, false}, /* 2027-06-09 */
    {21076, 1, false}, /* 2027-09-15 */
    {21087, 1, true},  /* 2027-09-26 */
    {21092, 7, false}, /* 2027-10-01 through 2027-10-07 */
    {21100, 1, true},  /* 2027-10-09 */
  };
  for (unsigned i = 0; i < sizeof(ranges) / sizeof(ranges[0]); ++i) {
    if (day < ranges[i].first) break;
    if (day - ranges[i].first < ranges[i].length) return ranges[i].work;
  }
  /* Unlisted days and years follow Monday through Friday. Epoch was Thursday. */
  return (day + 3) % 7 < 5;
}
