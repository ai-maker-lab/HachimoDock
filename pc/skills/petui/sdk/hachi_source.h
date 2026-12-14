#ifndef HACHI_SOURCE_H
#define HACHI_SOURCE_H

#include "hachi.h"

/* Poll only inside hachi_frame. One zero-initialized record per field.
 * Authorization, freshness and network access remain with the host. */
enum {
    HACHI_SOURCE_UTC = 1, HACHI_SOURCE_OFFSET, HACHI_SOURCE_UPTIME,
    HACHI_SOURCE_UV, HACHI_SOURCE_TEMPERATURE, HACHI_SOURCE_WIND,
    HACHI_SOURCE_CONDITION, HACHI_SOURCE_USAGE_TODAY, HACHI_SOURCE_USAGE_MINUTE
};
enum {
    HACHI_UNIT_MS = 1, HACHI_UNIT_MINUTE, HACHI_UNIT_UV_INDEX, HACHI_UNIT_CELSIUS,
    HACHI_UNIT_MPS, HACHI_UNIT_CONDITION, HACHI_UNIT_TOKEN
};

typedef struct {
    int64_t value;          /* Fixed point. Divide by 10^decimals to display. */
    uint64_t time_ms;       /* UTC timestamp or forecast time, 0 if not supplied. */
    uint64_t received_ms;   /* Monotonic time at the last successful host read. */
    uint32_t age_ms;        /* Reported sample/sync age at that read, if supplied. */
    uint8_t kind, unit, decimals, status, has_value, offline;
} hachi_source_t;

static inline void hachi_source_forget(hachi_source_t *s) {
    if (s) *s = (hachi_source_t){0};
}

/* Age since sample (UV), sync (clock) or local read (other fields).
 * Invalid or backwards time saturates so the caller cannot infer freshness. */
static inline uint32_t hachi_source_age(const hachi_source_t *s, uint64_t now_ms) {
    if (!s || !s->has_value || now_ms < s->received_ms) return UINT32_MAX;
    uint64_t elapsed = now_ms - s->received_ms;
    if (elapsed >= UINT32_MAX - s->age_ms) return UINT32_MAX;
    return s->age_ms + (uint32_t)elapsed;
}

/* keep_ms = 0 clears the last sample whenever the host returns unavailable.
 * Explicitly retained values are always STALE, marked offline and never renew
 * their own lifetime. Use only where offline display is independently allowed. */
static inline int hachi_source_poll(hachi_source_t *s, int kind, uint32_t keep_ms) {
    if (!s) return HACHI_UNAVAILABLE;
    if (kind < HACHI_SOURCE_UTC || kind > HACHI_SOURCE_USAGE_MINUTE) {
        hachi_source_forget(s);
        return HACHI_UNAVAILABLE;
    }
    hachi_snapshot_t clock = {0};
    if (hachi_clock_read(HACHI_CLOCK_MONOTONIC, &clock) != HACHI_READY) {
        hachi_source_forget(s);
        return HACHI_UNAVAILABLE;
    }
    hachi_source_t next = {0};
    next.kind = (uint8_t)kind;
    next.received_ms = clock.time_ms;
    int status = HACHI_UNAVAILABLE;
    int valid = 1;
    if (kind == HACHI_SOURCE_UPTIME) {
        next.unit = HACHI_UNIT_MS;
        if (clock.time_ms <= INT64_MAX) {
            next.value = (int64_t)clock.time_ms;
            status = HACHI_READY;
        }
    } else if (kind == HACHI_SOURCE_UTC || kind == HACHI_SOURCE_OFFSET || kind == HACHI_SOURCE_UV) {
        hachi_snapshot_t reading = {0};
        if (kind == HACHI_SOURCE_UV) {
            next.unit = HACHI_UNIT_UV_INDEX;
            next.decimals = 2;
            status = hachi_uv_read(&reading);
            if (reading.value < 0 || reading.value > 2500 || reading.age_ms > 3600000u)
                valid = 0;
            else if (status == HACHI_READY && reading.age_ms > 1800000u)
                status = HACHI_STALE;
        } else {
            next.unit = kind == HACHI_SOURCE_UTC ? HACHI_UNIT_MS : HACHI_UNIT_MINUTE;
            status = hachi_clock_read(HACHI_CLOCK_LOCAL, &reading);
            if (reading.value < -840 || reading.value > 840) valid = 0;
        }
        next.time_ms = reading.time_ms;
        next.age_ms = reading.age_ms;
        if (reading.time_ms > INT64_MAX) valid = 0;
        else next.value = kind == HACHI_SOURCE_UTC ? (int64_t)reading.time_ms : reading.value;
    } else if (kind == HACHI_SOURCE_USAGE_TODAY || kind == HACHI_SOURCE_USAGE_MINUTE) {
        hachi_agent_usage_t usage = {0};
        status = hachi_agent_usage_read(&usage);
        next.unit = HACHI_UNIT_TOKEN;
        uint64_t n = kind == HACHI_SOURCE_USAGE_TODAY ? usage.today : usage.last60s;
        if (n > INT64_MAX) valid = 0;
        else next.value = (int64_t)n;
    } else {
        hachi_weather_t w = {0};
        status = hachi_weather_read(&w);
        next.time_ms = w.forecast_ms;
        if (kind == HACHI_SOURCE_TEMPERATURE) {
            next.unit = HACHI_UNIT_CELSIUS;
            next.decimals = 2;
            next.value = w.temperature_centi;
            if (next.value < -10000 || next.value > 7000) valid = 0;
        } else if (kind == HACHI_SOURCE_WIND) {
            next.unit = HACHI_UNIT_MPS;
            next.decimals = 1;
            next.value = w.wind_dmps;
            if (next.value > 1500) valid = 0; /* includes 65535 = missing */
        } else {
            next.unit = HACHI_UNIT_CONDITION;
            next.value = w.condition;
            if (next.value > 7) valid = 0;
        }
    }
    if (valid && (status == HACHI_READY || status == HACHI_STALE)) {
        next.status = (uint8_t)status;
        next.has_value = 1;
    } else if (status == HACHI_UNAVAILABLE && keep_ms && s->has_value && s->kind == kind &&
               clock.time_ms >= s->received_ms &&
               clock.time_ms - s->received_ms <= keep_ms &&
               (kind != HACHI_SOURCE_UV || hachi_source_age(s, clock.time_ms) <= 3600000u)) {
        s->status = HACHI_STALE;
        s->offline = 1;
        return HACHI_STALE;
    } else {
        next.value = 0;
        next.time_ms = next.received_ms = 0;
        next.age_ms = 0;
    }
    *s = next;
    return s->status;
}

#endif
