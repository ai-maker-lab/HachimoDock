/* Normal (bS 1–3) horizontal luma edges, H.264 §8.7.2.3.1.
 * The ESP-H264 1.5.0 P4 vector loads faulted on the first frame of a built-in
 * animation. Use the same in-loop filter for contiguous and split rows. */
#include <string.h>
static inline int h264_luma_abs(int value) {
  return value < 0 ? -value : value;
}

/* Four beta comparisons per eligible pixel share one bias and bound. For a
 * positive beta, map [1 - beta, beta - 1] to [0, 2 * beta - 2] using unsigned
 * arithmetic. Keep the single alpha gate separate to limit register pressure. */
static inline __attribute__((always_inline)) bool h264_luma_within_beta(int diff, int beta) {
  return beta > 0 && (unsigned)diff + ((unsigned)beta - 1u) < 2u * (unsigned)beta - 1u;
}

static inline int h264_luma_clip(int value, int low, int high) {
  return value < low ? low : value > high ? high : value;
}

typedef struct { int p1, p0, q0, q1; } h264_luma_samples_t;

static inline __attribute__((always_inline)) bool h264_luma_edge_eligible(
    h264_luma_samples_t s, int alpha, int beta) {
  return h264_luma_abs(s.p0 - s.q0) < alpha && h264_luma_within_beta(s.p1 - s.p0, beta) &&
    h264_luma_within_beta(s.q1 - s.q0, beta);
}

static inline __attribute__((always_inline)) h264_luma_samples_t h264_filter_luma_samples(
    h264_luma_samples_t source, int p2, int q2, int beta, int tc0) {
  const int p0 = source.p0, q0 = source.q0, p1 = source.p1, q1 = source.q1;
  const int adjust_p1 = h264_luma_within_beta(p2 - p0, beta);
  const int adjust_q1 = h264_luma_within_beta(q2 - q0, beta);
  const int mean = (p0 + q0 + 1) >> 1;
  if (adjust_p1) source.p1 = (uint8_t)(p1 + h264_luma_clip((p2 + mean - 2 * p1) >> 1, -tc0, tc0));
  if (adjust_q1) source.q1 = (uint8_t)(q1 + h264_luma_clip((q2 + mean - 2 * q1) >> 1, -tc0, tc0));
  const int tc = tc0 + adjust_p1 + adjust_q1;
  const int delta = h264_luma_clip((4 * (q0 - p0) + p1 - q1 + 4) >> 3, -tc, tc);
  source.p0 = h264_luma_clip(p0 + delta, 0, 255);
  source.q0 = h264_luma_clip(q0 - delta, 0, 255);
  return source;
}

static inline __attribute__((always_inline)) void h264_filter_luma_column(
    uint8_t *p, uint8_t *q, int alpha, int beta, int tc0, ptrdiff_t stride) {
  h264_luma_samples_t source = {p[-stride], p[0], q[0], q[stride]};
  if (!h264_luma_edge_eligible(source, alpha, beta)) return;
  source = h264_filter_luma_samples(source, p[-2 * stride], q[2 * stride], beta, tc0);
  p[-stride] = source.p1;
  p[0] = source.p0;
  q[0] = source.q0;
  q[stride] = source.q1;
}

static inline __attribute__((always_inline)) uint32_t h264_luma_word(const uint8_t *address) {
  uint32_t value;
  memcpy(&value, __builtin_assume_aligned(address, 4), sizeof(value));
  return value;
}

static inline __attribute__((always_inline)) void h264_write_luma_word(
    uint8_t *address, uint32_t before, uint32_t after) {
  if (before != after)
    memcpy(__builtin_assume_aligned(address, 4), &after, sizeof(after));
}

static inline __attribute__((always_inline)) void h264_filter_luma_lane(
    uint32_t *p1, uint32_t *p0, uint32_t *q0, uint32_t *q1,
    uint32_t p2, uint32_t q2, int alpha, int beta, int tc0, unsigned shift) {
  h264_luma_samples_t sample = {
    (uint8_t)(*p1 >> shift), (uint8_t)(*p0 >> shift),
    (uint8_t)(*q0 >> shift), (uint8_t)(*q1 >> shift)
  };
  if (!h264_luma_edge_eligible(sample, alpha, beta)) return;
  sample = h264_filter_luma_samples(sample, (uint8_t)(p2 >> shift),
    (uint8_t)(q2 >> shift), beta, tc0);
  const uint32_t keep = ~(UINT32_C(0xff) << shift);
  *p1 = (*p1 & keep) | ((uint32_t)sample.p1 << shift);
  *p0 = (*p0 & keep) | ((uint32_t)sample.p0 << shift);
  *q0 = (*q0 & keep) | ((uint32_t)sample.q0 << shift);
  *q1 = (*q1 & keep) | ((uint32_t)sample.q1 << shift);
}

static void IRAM_ATTR h264_filter_horizontal_luma(uint8_t *p, uint8_t *q,
    int alpha, int beta, int tc0, ptrdiff_t stride, unsigned columns) {
  if (alpha <= 0 || beta <= 0) return;
  // A flat column through all six samples has a zero filter delta.
  // Group four columns on naturally aligned paths without changing any pixels.
  if (!(((uintptr_t)p | (uintptr_t)q | (uintptr_t)stride) & 3U)) {
    for (; columns >= 4; columns -= 4, p += 4, q += 4) {
      const uint32_t p0 = h264_luma_word(p), q0 = h264_luma_word(q);
      const uint32_t p1 = h264_luma_word(p - stride), q1 = h264_luma_word(q + stride);
      const bool equal_center = p0 == q0 && p0 == p1 && p0 == q1;
      if (equal_center && !tc0) continue;
      const uint32_t p2 = h264_luma_word(p - 2 * stride), q2 = h264_luma_word(q + 2 * stride);
      if (equal_center && p0 == p2 && p0 == q2) continue;
      uint32_t out_p1 = p1, out_p0 = p0, out_q0 = q0, out_q1 = q1;
      // Constant lane offsets let the compiler use immediate shifts and masks.
      h264_filter_luma_lane(&out_p1, &out_p0, &out_q0, &out_q1, p2, q2, alpha, beta, tc0, 0);
      h264_filter_luma_lane(&out_p1, &out_p0, &out_q0, &out_q1, p2, q2, alpha, beta, tc0, 8);
      h264_filter_luma_lane(&out_p1, &out_p0, &out_q0, &out_q1, p2, q2, alpha, beta, tc0, 16);
      h264_filter_luma_lane(&out_p1, &out_p0, &out_q0, &out_q1, p2, q2, alpha, beta, tc0, 24);
      h264_write_luma_word(p - stride, p1, out_p1);
      h264_write_luma_word(p, p0, out_p0);
      h264_write_luma_word(q, q0, out_q0);
      h264_write_luma_word(q + stride, q1, out_q1);
    }
  }
  for (; columns; --columns, ++p, ++q)
    h264_filter_luma_column(p, q, alpha, beta, tc0, stride);
}

/* tinyh264 passes addresses of 32-bit alpha and beta values and a byte tc0. */
void IRAM_ATTR __wrap_espFilterHorLuma_bS123(uint8_t *q, uint32_t *alpha, uint32_t *beta,
                                           uint32_t tc0, uint32_t stride) {
  h264_filter_horizontal_luma(q - stride, q, *alpha, *beta, tc0, stride, 16);
}

void IRAM_ATTR __wrap_espFilterHorLumaEdge(uint8_t *q, uint32_t *alpha, uint32_t *beta,
                                        uint32_t tc0, uint32_t stride) {
  h264_filter_horizontal_luma(q - stride, q, *alpha, *beta, tc0, stride, 4);
}

void IRAM_ATTR __wrap_espFilterHorLumaCross_bS123(uint8_t *q, uint8_t *p,
    uint32_t *alpha, uint32_t *beta, uint32_t tc0, uint32_t stride) {
  h264_filter_horizontal_luma(p, q, *alpha, *beta, tc0, stride, 16);
}

void IRAM_ATTR __wrap_espFilterHorLumaEdgeCross(uint8_t *q, uint8_t *p,
    uint32_t *alpha, uint32_t *beta, uint32_t tc0, uint32_t stride) {
  h264_filter_horizontal_luma(p, q, *alpha, *beta, tc0, stride, 4);
}
