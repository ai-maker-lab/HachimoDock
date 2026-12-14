#ifndef HACHI_MOTION_H
#define HACHI_MOTION_H

/* Optional PetUI WASM helpers. No imports beyond hachi.h, heap, or frame storage. */
#include "hachi.h"

enum { HACHI_MOTION_ONE = 65536, HACHI_MOTION_MAX_KEYS = 32 };
enum { HACHI_MOTION_ONCE, HACHI_MOTION_LOOP, HACHI_MOTION_PINGPONG };
enum { HACHI_EASE_LINEAR, HACHI_EASE_IN, HACHI_EASE_OUT, HACHI_EASE_SMOOTH, HACHI_EASE_STEP };

/* Decode the frame argument exactly once. Raw timer deltas do not carry flags. */
static inline uint32_t hachi_motion_elapsed(int frame_ms) {
    return frame_ms > 0 ? (uint32_t)frame_ms & ~(uint32_t)HACHI_FRAME_CONTINUATION_FLAG : 0;
}

/* Q16: both endpoints are representable. A duration of zero snaps to the end. */
static inline uint32_t hachi_motion_ratio(uint32_t time_ms, uint32_t duration_ms) {
    if (time_ms >= duration_ms) return HACHI_MOTION_ONE;
    return (uint32_t)(((uint64_t)time_ms << 16) / duration_ms);
}

static inline uint32_t hachi_ease(unsigned curve, uint32_t t) {
    if (t >= HACHI_MOTION_ONE) return HACHI_MOTION_ONE;
    switch (curve) {
    case HACHI_EASE_IN: return (uint32_t)(((uint64_t)t * t + 32768) >> 16);
    case HACHI_EASE_OUT: {
        uint32_t left = HACHI_MOTION_ONE - t;
        return HACHI_MOTION_ONE - (uint32_t)(((uint64_t)left * left + 32768) >> 16);
    }
    case HACHI_EASE_SMOOTH: /* 3t^2 - 2t^3, rounded only at the end. */
        return (uint32_t)(((uint64_t)t * t * (3 * HACHI_MOTION_ONE - 2 * t)
                           + (UINT64_C(1) << 31)) >> 32);
    case HACHI_EASE_STEP: return 0;
    default: return t;
    }
}

static inline int32_t hachi_lerp(int32_t a, int32_t b, uint32_t t) {
    if (t >= HACHI_MOTION_ONE) return b;
    /* Widen before multiplying. Even INT32_MIN to INT32_MAX is safe. */
    int64_t sum = (int64_t)a * (HACHI_MOTION_ONE - t) + (int64_t)b * t;
    return (int32_t)((sum + (sum < 0 ? -32768 : 32768)) / HACHI_MOTION_ONE);
}

static inline uint32_t hachi_lerp_rgb(uint32_t a, uint32_t b, uint32_t t) {
    uint32_t result = 0;
    if (t > HACHI_MOTION_ONE) t = HACHI_MOTION_ONE;
    for (unsigned shift = 0; shift < 24; shift += 8) {
        uint32_t x = (a >> shift) & 255, y = (b >> shift) & 255;
        result |= ((x * (HACHI_MOTION_ONE - t) + y * t + 32768) >> 16) << shift;
    }
    return result;
}

typedef struct {
    uint32_t time_ms, duration_ms;
    uint8_t mode, reversed, paused;
} hachi_timeline_t;

static inline void hachi_timeline_start(hachi_timeline_t *line, uint32_t duration_ms, unsigned mode) {
    line->time_ms = 0;
    line->duration_ms = duration_ms;
    line->mode = mode <= HACHI_MOTION_PINGPONG ? (uint8_t)mode : (uint8_t)HACHI_MOTION_ONCE;
    line->reversed = 0;
    line->paused = 0;
}

static inline void hachi_timeline_seek(hachi_timeline_t *line, uint32_t time_ms) {
    line->time_ms = time_ms < line->duration_ms ? time_ms : line->duration_ms;
}

static inline void hachi_timeline_pause(hachi_timeline_t *line, int paused) {
    line->paused = paused != 0;
}

static inline void hachi_timeline_reverse(hachi_timeline_t *line) {
    line->reversed ^= 1;
}

static inline int hachi_timeline_finished(const hachi_timeline_t *line) {
    return !line->duration_ms || (line->mode == HACHI_MOTION_ONCE &&
        (line->reversed ? !line->time_ms : line->time_ms == line->duration_ms));
}

static inline uint32_t hachi_timeline_progress(const hachi_timeline_t *line) {
    return hachi_motion_ratio(line->time_ms, line->duration_ms);
}

/* O(1) even after a long gap. A ping-pong duration is one leg of the trip. */
static inline uint32_t hachi_timeline_advance(hachi_timeline_t *line, uint32_t delta_ms) {
    uint32_t end = line->duration_ms, now = line->time_ms;
    if (end && !line->paused && delta_ms) {
        if (line->mode == HACHI_MOTION_PINGPONG) {
            uint64_t period = (uint64_t)end * 2;
            uint64_t phase = ((line->reversed ? period - now : now) + delta_ms) % period;
            line->reversed = phase >= end;
            line->time_ms = (uint32_t)(line->reversed ? period - phase : phase);
        } else if (line->mode == HACHI_MOTION_LOOP) {
            uint64_t phase = line->reversed ? (uint64_t)now + end - delta_ms % end
                                            : (uint64_t)now + delta_ms;
            line->time_ms = (uint32_t)(phase % end);
        } else if (line->reversed) {
            line->time_ms = delta_ms >= now ? 0 : now - delta_ms;
        } else {
            line->time_ms = delta_ms >= end - now ? end : now + delta_ms;
        }
    }
    return hachi_timeline_progress(line);
}

typedef struct {
    uint32_t time_ms;
    int32_t value;
    uint8_t ease; /* Curve from this key to the next. */
} hachi_keyframe_t;

/* Check every timestamp before writing. Never read past count or allocate a table. */
static inline int hachi_keyframes(const hachi_keyframe_t *keys, unsigned count,
                                  uint32_t time_ms, int32_t *out) {
    if (!keys || !out || !count || count > HACHI_MOTION_MAX_KEYS) return 0;
    unsigned first = 0;
    for (unsigned i = 0; i < count; ++i) {
        if (keys[i].ease > HACHI_EASE_STEP || (i && keys[i].time_ms <= keys[i-1].time_ms)) return 0;
        if (keys[i].time_ms <= time_ms) first = i;
    }
    const hachi_keyframe_t *key = keys + first;
    if (first + 1 == count || time_ms <= key->time_ms) {
        *out = key->value;
    } else {
        uint32_t t = hachi_motion_ratio(time_ms - key->time_ms, key[1].time_ms - key->time_ms);
        *out = hachi_lerp(key->value, key[1].value, hachi_ease(key->ease, t));
    }
    return 1;
}

/* A zero-initialized tween starts at zero. Retarget from the current visible value. */
typedef struct {
    hachi_timeline_t line;
    int32_t from, to;
    uint8_t ease;
} hachi_tween_t;

static inline int32_t hachi_tween_value(const hachi_tween_t *tween) {
    uint32_t t = hachi_ease(tween->ease, hachi_timeline_progress(&tween->line));
    return hachi_lerp(tween->from, tween->to, t);
}

static inline void hachi_tween_to(hachi_tween_t *tween, int32_t target,
                                  uint32_t duration_ms, unsigned ease) {
    if (duration_ms && target == tween->to) return;
    tween->from = duration_ms ? hachi_tween_value(tween) : target;
    tween->to = target;
    tween->ease = ease <= HACHI_EASE_STEP ? (uint8_t)ease : (uint8_t)HACHI_EASE_LINEAR;
    hachi_timeline_start(&tween->line, duration_ms, HACHI_MOTION_ONCE);
}

static inline int32_t hachi_tween_advance(hachi_tween_t *tween, uint32_t delta_ms) {
    uint32_t t = hachi_timeline_advance(&tween->line, delta_ms);
    return hachi_lerp(tween->from, tween->to, hachi_ease(tween->ease, t));
}

#endif
