#ifndef HACHI_INPUT_H
#define HACHI_INPUT_H

#include "hachi.h"

/* One zero-initialized state per surface. No callbacks, host reads, or heap.
 * id identifies the control captured on DOWN. dx/dy are relative to DOWN,
 * even if the device coalesces MOVE events. Gesture commits occur only on UP. */
typedef struct {
    int id;
    int16_t x, y, x0, y0, dx, dy;
    uint16_t ms;
    uint8_t active, dragging, direction, key;
} hachi_input_t;

typedef enum {
    HACHI_INPUT_NONE, HACHI_INPUT_PRESS, HACHI_INPUT_DRAG, HACHI_INPUT_DROP,
    HACHI_INPUT_SWIPE, HACHI_INPUT_TAP, HACHI_INPUT_HOLD, HACHI_INPUT_CANCEL,
    HACHI_INPUT_KEY
} hachi_input_action_t;

enum {
    HACHI_INPUT_DRAG_PX = 8, HACHI_INPUT_HOLD_MS = 500,
    HACHI_INPUT_SWIPE_PX = 48, HACHI_INPUT_SWIPE_MS = 300
};

/* Half-open rectangles clipped to the native canvas. */
static inline int hachi_input_hit(int x, int y, int left, int top, int width, int height) {
    return (unsigned)x < HACHI_WIDTH && (unsigned)y < HACHI_HEIGHT &&
           x >= left && y >= top && (int64_t)x - left < width && (int64_t)y - top < height;
}

/* Call once per hachi_frame, including continuation callbacks. Elapsed frame
 * time is approximate on the P4. Never finalize gestures from a timer alone. */
static inline void hachi_input_tick(hachi_input_t *s, int elapsed_ms) {
    if (!s->active || elapsed_ms <= 0) return;
    uint32_t ms = s->ms + (uint32_t)(elapsed_ms & ~HACHI_FRAME_CONTINUATION_FLAG);
    s->ms = ms > UINT16_MAX ? UINT16_MAX : (uint16_t)ms;
}

static inline hachi_input_action_t hachi_input_cancel(hachi_input_t *s) {
    if (!s->active) return HACHI_INPUT_NONE;
    s->active = s->dragging = 0;
    return HACHI_INPUT_CANCEL;
}

/* Pass the positive hit ID at this location (0 for empty space). A new DOWN
 * or bound key supersedes any preview. Treat preview values as transient. */
static inline hachi_input_action_t hachi_input_event(hachi_input_t *s,
                                                     int type, int a, int b, int hit) {
    if (type == HACHI_KEY_DOWN && a >= HACHI_LEFT && a <= HACHI_B) {
        hachi_input_t key = {0};
        key.key = (uint8_t)a;
        *s = key;
        return HACHI_INPUT_KEY;
    }
    if (type == HACHI_TOUCH_CANCEL) return hachi_input_cancel(s);
    if (type != HACHI_TOUCH_DOWN && type != HACHI_TOUCH_MOVE && type != HACHI_TOUCH_UP)
        return HACHI_INPUT_NONE;
    if ((unsigned)a >= HACHI_WIDTH || (unsigned)b >= HACHI_HEIGHT)
        return hachi_input_cancel(s);

    if (type == HACHI_TOUCH_DOWN) {
        if (hit <= 0) return hachi_input_cancel(s);
        hachi_input_t press = {0};
        press.active = 1;
        press.id = hit;
        press.x = press.x0 = (int16_t)a;
        press.y = press.y0 = (int16_t)b;
        *s = press;
        return HACHI_INPUT_PRESS;
    }
    if (!s->active) return HACHI_INPUT_NONE;
    s->x = (int16_t)a;
    s->y = (int16_t)b;
    s->dx = (int16_t)(a - s->x0);
    s->dy = (int16_t)(b - s->y0);
    int ax = s->dx < 0 ? -s->dx : s->dx;
    int ay = s->dy < 0 ? -s->dy : s->dy;
    if (ax >= HACHI_INPUT_DRAG_PX || ay >= HACHI_INPUT_DRAG_PX) s->dragging = 1;
    if (type == HACHI_TOUCH_MOVE) return s->dragging ? HACHI_INPUT_DRAG : HACHI_INPUT_NONE;

    s->active = 0;
    if (!s->dragging) {
        if (hit != s->id) return HACHI_INPUT_CANCEL;
        return s->ms >= HACHI_INPUT_HOLD_MS ? HACHI_INPUT_HOLD : HACHI_INPUT_TAP;
    }
    s->dragging = 0;
    if (s->ms <= HACHI_INPUT_SWIPE_MS) {
        if (ax >= HACHI_INPUT_SWIPE_PX && ax * 2 >= ay * 3)
            s->direction = s->dx < 0 ? HACHI_LEFT : HACHI_RIGHT;
        else if (ay >= HACHI_INPUT_SWIPE_PX && ay * 2 >= ax * 3)
            s->direction = s->dy < 0 ? HACHI_UP : HACHI_DOWN;
    }
    return s->direction ? HACHI_INPUT_SWIPE : HACHI_INPUT_DROP;
}

/* Map the first and last visible pixels to the endpoints, in either order.
 * Round to nearest (ties toward last). The largest product plus rounding bias
 * fits signed 64 bits for any wasm32 int arguments. */
static inline int hachi_input_value(int pixel, int origin, int length, int first, int last) {
    if (length <= 1 || pixel <= origin) return first;
    int64_t position = (int64_t)pixel - origin;
    int64_t span = length - 1;
    if (position >= span) return last;
    int64_t delta = (int64_t)last - first;
    int64_t bias = delta < 0 ? -(span / 2) : span / 2;
    return (int)(first + (delta * position + bias) / span);
}

/* Signed increments for keys. Reversed endpoint order also works. */
static inline int hachi_input_step(int value, int by, int first, int last) {
    int lo = first < last ? first : last, hi = first < last ? last : first;
    int64_t result = (int64_t)value + by;
    return result < lo ? lo : result > hi ? hi : (int)result;
}

/* Drag content with the finger. Use the offset at PRESS, never the previous
 * preview. Use dx or dy for the displacement. */
static inline int hachi_input_scroll(int start, int displacement, int content, int viewport) {
    if (viewport <= 0 || content <= viewport) return 0;
    int limit = content - viewport;
    int64_t offset = (int64_t)start - displacement;
    return offset < 0 ? 0 : offset > limit ? limit : (int)offset;
}

#endif
