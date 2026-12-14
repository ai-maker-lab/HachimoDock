#ifndef HACHI_DATA_H
#define HACHI_DATA_H

#include "hachi.h"

/* Per-series storage, oldest first. The caller controls sampling cadence.
 * Never turn an absent or stale sample into a zero. Start a new segment after
 * a gap with hachi_series_clear when a continuous line would mislead. */
enum { HACHI_SERIES_CAPACITY = 64, HACHI_LABEL_BYTES = 127 };

typedef struct {
    int32_t values[HACHI_SERIES_CAPACITY];
    uint8_t start, count;
} hachi_series_t;

typedef struct {
    int32_t min, max, mean;
    int64_t sum, change;
} hachi_stats_t;

static inline void hachi_series_clear(hachi_series_t *s) {
    s->start = s->count = 0;
}

static inline void hachi_series_push(hachi_series_t *s, int32_t value) {
    unsigned slot = (s->start + s->count) % HACHI_SERIES_CAPACITY;
    s->values[slot] = value;
    if (s->count < HACHI_SERIES_CAPACITY) ++s->count;
    else s->start = (s->start + 1) % HACHI_SERIES_CAPACITY;
}

static inline int hachi_series_get(const hachi_series_t *s, unsigned index, int32_t *value) {
    if (!s || !value || index >= s->count || s->count > HACHI_SERIES_CAPACITY) return 0;
    *value = s->values[(s->start + index) % HACHI_SERIES_CAPACITY];
    return 1;
}

/* Last n observations, or all available if fewer. Mean rounds toward zero.
 * Use the full-width sum when computing a fractional result. */
static inline int hachi_series_stats(const hachi_series_t *s, unsigned n, hachi_stats_t *out) {
    if (!s || !out || !n || !s->count || s->count > HACHI_SERIES_CAPACITY) return 0;
    if (n > s->count) n = s->count;
    unsigned offset = s->start + s->count - n;
    int32_t first = s->values[offset % HACHI_SERIES_CAPACITY], value = first;
    hachi_stats_t stats = {first, first, 0, first, 0};
    for (unsigned i = 1; i < n; ++i) {
        value = s->values[(offset + i) % HACHI_SERIES_CAPACITY];
        if (value < stats.min) stats.min = value;
        if (value > stats.max) stats.max = value;
        stats.sum += value;
    }
    stats.mean = (int32_t)(stats.sum / (int64_t)n);
    stats.change = (int64_t)value - first;
    *out = stats;
    return 1;
}

/* Export the newest samples that fit, in time order. Map the visible range
 * to 0..32767 for hachi_draw_sparkline without narrowing the original data. */
static inline int hachi_series_plot(const hachi_series_t *s, int16_t *dst, unsigned capacity) {
    hachi_stats_t stats;
    if (!dst || !hachi_series_stats(s, capacity, &stats)) return 0;
    unsigned n = s->count < capacity ? s->count : capacity;
    unsigned offset = s->start + s->count - n;
    int64_t range = (int64_t)stats.max - stats.min;
    for (unsigned i = 0; i < n; ++i) {
        int64_t value = s->values[(offset + i) % HACHI_SERIES_CAPACITY];
        dst[i] = range ? (int16_t)(((value - stats.min) * 32767 + range / 2) / range) : 0;
    }
    return (int)n;
}

/* One native text submission. Each append is atomic, including UTF-8 and
 * capacity checks; errors leave the previous content and length intact. */
typedef struct {
    char bytes[HACHI_LABEL_BYTES + 1];
    uint8_t length;
} hachi_label_t;

static inline int hachi_label_append(hachi_label_t *label, const char *text, unsigned length) {
    if (!label || !text || !length || label->length > HACHI_LABEL_BYTES ||
        length > (unsigned)(HACHI_LABEL_BYTES - label->length)) return 0;
    for (unsigned i = 0; i < length;) {
        uint8_t head = (uint8_t)text[i++];
        if (head < 0x20 || head == 0x7f) return 0;
        if (head < 0x80) continue;
        if (head < 0xc2 || head > 0xf4) return 0;
        unsigned more = head < 0xe0 ? 1 : head < 0xf0 ? 2 : 3;
        if (more > length - i) return 0;
        uint8_t next = (uint8_t)text[i];
        if ((head == 0xe0 && next < 0xa0) || (head == 0xed && next >= 0xa0) ||
            (head == 0xf0 && next < 0x90) || (head == 0xf4 && next >= 0x90)) return 0;
        for (unsigned j = 0; j < more; ++j)
            if (((uint8_t)text[i++] & 0xc0) != 0x80) return 0;
    }
    __builtin_memmove(label->bytes + label->length, text, length);
    label->length += length;
    label->bytes[label->length] = 0;
    return 1;
}

/* Append a fixed-point number, e.g. -75 with two places becomes "-0.75".
 * No floating point / libc, and no overflow for INT64_MIN. */
static inline int hachi_label_fixed(hachi_label_t *label, int64_t value, unsigned places) {
    if (places > 9) return 0;
    char buf[21];
    unsigned i = sizeof(buf), digits = 0;
    uint64_t magnitude = value < 0 ? (uint64_t)0 - (uint64_t)value : (uint64_t)value;
    do {
        if (places && digits == places) buf[--i] = '.';
        buf[--i] = (char)('0' + magnitude % 10);
        magnitude /= 10;
        ++digits;
    } while (magnitude || digits <= places);
    if (value < 0) buf[--i] = '-';
    return hachi_label_append(label, buf + i, sizeof(buf) - i);
}
#endif
