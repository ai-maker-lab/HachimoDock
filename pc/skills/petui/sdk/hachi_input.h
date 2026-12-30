#ifndef HACHI_INPUT_H
#define HACHI_INPUT_H

#include "hachi.h"

/* desktopWindowKeys: 1 accepts one physical code with optional modifiers on
 * blank areas of My Components or the matching component's detail page in
 * the visible, focused HachimoDock main window. Older clients use a focused
 * key pad. Other applications contribute anonymous activity only.
 * R355+ carries codes in the text mailbox. In mode 3 count only activity. */
#if defined(HACHI_DESKTOP_KEYS) && HACHI_DESKTOP_KEYS
#if !defined(HACHI_DESKTOP_INPUT) || !(HACHI_DESKTOP_INPUT & 2)
#error "HACHI_DESKTOP_KEYS requires HACHI_DESKTOP_INPUT 2 or 3"
#endif
#if defined(__wasm__)
__asm__(".section \".custom_section.hachi-keys-v1\",\"\",@\n"
        ".int8 1\n"
        ".text\n");
#endif
#endif

/* Call only after hachi_input_text_push completes. The result borrows the
 * buffer until the next message. NULL means an ordinary text submission. */
static inline const char *hachi_input_key(const hachi_input_text_t *line) {
#if defined(HACHI_DESKTOP_KEYS) && HACHI_DESKTOP_KEYS
    static const char tag[] = "\tHACHI-KEY/1\t";
    if (!line || line->used != line->size || line->used < sizeof tag ||
        line->used > HACHI_INPUT_TEXT_MAX || line->utf8[line->used] != 0) return 0;
    for (unsigned i = 0; i < sizeof tag - 1; ++i)
        if (line->utf8[i] != tag[i]) return 0;
    return line->utf8 + sizeof tag - 1;
#else
    (void)line;
    return 0;
#endif
}

enum {
    HACHI_MOD_CTRL = 1, HACHI_MOD_ALT = 2, HACHI_MOD_SHIFT = 4, HACHI_MOD_META = 8
};

/* Decode a completed, tagged foreground event. The code borrows line's
 * buffer. Ordinary text and malformed or unknown codes return NULL and
 * clear the optional mask. Modifiers carry no left/right information. */
static inline __attribute__((always_inline)) const char *
hachi_input_key_code(const hachi_input_text_t *line, unsigned *mods) {
    if (mods) *mods = 0;
    const char *code = hachi_input_key(line);
    if (!code) return 0;
    static const char prefixes[] = "ctrl+\0alt+\0shift+\0meta+";
    const char *prefix = prefixes;
    unsigned flags = 0;
    for (unsigned bit = HACHI_MOD_CTRL; bit <= HACHI_MOD_META; bit <<= 1) {
        unsigned i = 0;
        while (prefix[i] && code[i] == prefix[i]) ++i;
        if (!prefix[i]) {
            flags |= bit;
            code += i;
        }
        while (*prefix++) {}
    }

    /* Match the desktop's physical-code vocabulary, not typed characters.
     * Check the full byte length so embedded NULs never hide a suffix. */
    unsigned n = (unsigned)(line->utf8 + line->used - code);
    int valid =
        (n == 4 && code[0] == 'K' && code[1] == 'e' && code[2] == 'y' &&
         code[3] >= 'A' && code[3] <= 'Z') ||
        (n == 6 && code[0] == 'D' && code[1] == 'i' && code[2] == 'g' &&
         code[3] == 'i' && code[4] == 't' && code[5] >= '0' && code[5] <= '9') ||
        (n == 7 && code[0] == 'N' && code[1] == 'u' && code[2] == 'm' &&
         code[3] == 'p' && code[4] == 'a' && code[5] == 'd' && code[6] >= '0' && code[6] <= '9') ||
        (n == 2 && code[0] == 'F' && code[1] >= '1' && code[1] <= '9') ||
        (n == 3 && code[0] == 'F' && code[1] == '1' && code[2] >= '0' && code[2] <= '2');
    static const char names[] =
        "ArrowUp\0ArrowDown\0ArrowLeft\0ArrowRight\0Enter\0Space\0Backspace\0Delete\0"
        "Home\0End\0PageUp\0PageDown\0Insert\0NumpadAdd\0NumpadSubtract\0NumpadMultiply\0"
        "NumpadDivide\0NumpadDecimal\0NumpadEnter\0Minus\0Equal\0BracketLeft\0BracketRight\0"
        "Backslash\0Semicolon\0Quote\0Comma\0Period\0Slash\0Backquote\0";
    for (const char *name = names; !valid && *name;) {
        unsigned i = 0;
        while (name[i] && code[i] == name[i]) ++i;
        valid = !name[i] && i == n;
        while (*name++) {}
    }
    if (!valid) return 0;
    if (mods) *mods = flags;
    return code;
}

/* One zero-initialized link per foreground guest. Use the same monotonically
 * advancing millisecond clock for events and frames. No totals or text here. */
typedef struct {
    uint32_t last_ms;
    uint8_t seen;
} hachi_activity_link_t;

/* -1 = unrelated/invalid, 0 = heartbeat or protected-layer state, 1..8 = new activity.
 * In a protected motion profile b=HACHI_ACTIVITY_HOST_EFFECT asks the guest
 * to leave the declared moving art to the host. b=0 restores guest drawing. */
static inline int hachi_activity_receive(hachi_activity_link_t *link, uint32_t now_ms,
                                         int type, int a, int b) {
    if (!link || type != HACHI_DESKTOP_ACTIVITY || (unsigned)a > 8 ||
        (b != 0 && b != HACHI_ACTIVITY_HOST_EFFECT)) return -1;
    link->last_ms = now_ms;
    link->seen = 1;
    return a;
}

static inline int hachi_activity_connected(hachi_activity_link_t *link, uint32_t now_ms) {
    if (!link || !link->seen) return 0;
    if (now_ms - link->last_ms >= 6500u) link->seen = 0;
    return link->seen;
}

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
