#ifndef HACHI_LAYOUT_H
#define HACHI_LAYOUT_H

#include "hachi_input.h"
#include "hachi_data.h"

/* Native pixels. Layout bounds are on-screen, with exclusive right and bottom. */
typedef struct { int x, y, w, h; } hachi_box_t;

static inline int hachi_box_valid(hachi_box_t b) {
    return b.w > 0 && b.h > 0 && b.x >= 0 && b.y >= 0 &&
           b.x <= HACHI_WIDTH - b.w && b.y <= HACHI_HEIGHT - b.h;
}

static inline int hachi_box_hit(hachi_box_t b, int x, int y) {
    return hachi_input_hit(x, y, b.x, b.y, b.w, b.h);
}

/* Split by cumulative boundaries, so indivisible remainders never leave a gap. */
static inline int hachi_grid(hachi_box_t b, int cols, int rows, int gap,
                             int index, hachi_box_t *out) {
    if (!out || !hachi_box_valid(b) || cols < 1 || rows < 1 || cols > b.w ||
        rows > b.h || gap < 0 || gap > HACHI_WIDTH || index < 0 || index >= rows * cols)
        return 0;
    int w = b.w - (cols - 1) * gap, h = b.h - (rows - 1) * gap;
    if (w < cols || h < rows) return 0;
    int i = index % cols, j = index / cols;
    int x = i * w / cols, y = j * h / rows;
    *out = (hachi_box_t){b.x + x + i * gap, b.y + y + j * gap,
                         (i + 1) * w / cols - x, (j + 1) * h / rows - y};
    return 1;
}

typedef struct { uint16_t min_px, grow; } hachi_track_t;
enum { HACHI_ROW = 0, HACHI_COLUMN = 1, HACHI_CONTROLS_MAX = 32 };

/* One output per track. Allocate the minima first and distribute the remainder
 * by integer weights. All-fixed tracks stay anchored to the leading edge. */
static inline int hachi_flex(hachi_box_t b, int axis, int gap,
                             const hachi_track_t *tracks, int count, hachi_box_t *out) {
    if (!tracks || !out || !hachi_box_valid(b) || (unsigned)axis > 1 ||
        count < 1 || count > HACHI_CONTROLS_MAX || gap < 0 || gap > HACHI_WIDTH) return 0;
    int space = (axis ? b.h : b.w) - (count - 1) * gap;
    unsigned total = 0;
    for (int i = 0; i < count; ++i) {
        if (!tracks[i].min_px) return 0;
        space -= tracks[i].min_px;
        total += tracks[i].grow;
    }
    if (space < 0) return 0;
    unsigned bias = 0;
    for (int i = 0; i < count; ++i) {
        bias += tracks[i].grow * (unsigned)space;
        int size = tracks[i].min_px + (total ? (int)(bias / total) : 0);
        if (total) bias %= total;
        out[i] = b;
        if (axis) { out[i].h = size; b.y += size + gap; }
        else { out[i].w = size; b.x += size + gap; }
    }
    return 1;
}

/* Advances for draw_wasm_text: glyph_width() uses the font16 metrics, even
 * with native32 ink. The exceptions below are rounded per pair, not after
 * scaling a complete string. Tests compare every entry with pet_p4_font_cn.c.
 * Index 95 denotes the fullwidth comma, the only non-ASCII kerning partner. */
static inline int hachi_layout_advance_(unsigned cp, unsigned next) {
    if ((cp < 32 || cp > 126) && cp != 0xff0c) {
        if (cp == 0x301d || cp == 0x301e) return 8;
        if (cp == 0xfe0f || cp == 0x200d) return 0;
        return cp >= 0x2300 ? 16 : 10;
    }
    static const uint8_t base[] = {
        5, 4, 6, 11, 9, 13, 12, 3, 5, 5, 7, 10, 4, 7, 4, 7,
        10, 7, 9, 10, 10, 10, 10, 9, 10, 10, 4, 4, 10, 10, 10, 8,
        13, 11, 11, 11, 12, 10, 9, 12, 12, 4, 8, 11, 9, 14, 12, 13,
        10, 13, 10, 10, 10, 11, 11, 16, 11, 10, 10, 6, 6, 6, 7, 7,
        4, 9, 10, 9, 10, 9, 6, 10, 9, 4, 4, 8, 4, 14, 9, 9,
        10, 10, 6, 8, 6, 9, 8, 13, 8, 8, 8, 6, 4, 6, 9, 16,
    };
    static const uint8_t right[] = {
        0, 0, 1, 0, 0, 0, 2, 1, 0, 0, 0, 0, 3, 4, 3, 5,
        6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0, 0, 0, 0, 0, 16,
        17, 18, 0, 19, 0, 0, 0, 19, 0, 0, 20, 0, 0, 0, 0, 19,
        0, 19, 0, 21, 22, 23, 24, 25, 26, 27, 28, 0, 0, 29, 0, 30,
        0, 31, 32, 33, 33, 33, 34, 35, 32, 36, 37, 32, 38, 39, 39, 33,
        39, 33, 39, 40, 41, 42, 43, 44, 45, 43, 46, 0, 0, 0, 0, 3,
    };
    static const uint16_t offset[] = {
        0, 0, 0, 2, 2, 2, 2, 8, 10, 11, 11, 11, 11, 13, 13, 16,
        18, 19, 19, 19, 25, 34, 40, 53, 72, 72, 84, 84, 84, 84, 84, 84,
        86, 86, 98, 104, 104, 110, 113, 117, 121, 121, 121, 122, 144, 156, 156, 156,
        168, 172, 180, 180, 181, 204, 204, 219, 231, 256, 275, 281, 281, 281, 281, 281,
        282, 282, 292, 308, 323, 323, 331, 340, 344, 347, 347, 347, 350, 353, 357, 360,
        365, 381, 385, 390, 400, 402, 405, 408, 415, 418, 422, 430, 430, 430, 430, 430,
        433,
    };
    static const uint16_t pairs[] = {
        164, 197, 123, 155, 171, 203, 218, 251, 162, 194, 598, 115, 243, 115, 163, 242,
        165, 198, 441, 57, 137, 249, 265, 425, 441, 25, 121, 153, 217, 249, 265, 361,
        393, 441, 57, 121, 217, 265, 393, 425, 25, 57, 121, 217, 249, 265, 360, 392,
        425, 440, 697, 729, 745, 39, 54, 72, 87, 104, 167, 199, 232, 295, 327, 503,
        535, 552, 567, 632, 648, 680, 728, 744, 41, 56, 89, 169, 201, 233, 297, 328,
        425, 441, 505, 537, 167, 199, 25, 74, 122, 250, 266, 314, 362, 394, 410, 442,
        698, 714, 26, 266, 362, 394, 426, 442, 59, 299, 331, 363, 427, 443, 41, 697,
        713, 56, 296, 328, 504, 59, 363, 395, 443, 327, 42, 73, 106, 122, 170, 250,
        266, 314, 330, 346, 378, 506, 538, 554, 570, 618, 634, 650, 666, 682, 698, 714,
        24, 58, 72, 120, 247, 264, 359, 392, 408, 439, 696, 712, 28, 60, 268, 300,
        332, 364, 396, 412, 428, 444, 460, 748, 57, 297, 329, 715, 300, 332, 364, 396,
        412, 428, 444, 460, 441, 41, 56, 73, 105, 168, 201, 233, 296, 313, 328, 504,
        521, 536, 553, 568, 632, 648, 665, 681, 696, 712, 728, 744, 42, 57, 74, 170,
        202, 298, 329, 506, 522, 538, 570, 634, 650, 682, 730, 47, 63, 175, 303, 335,
        511, 543, 575, 639, 655, 687, 735, 42, 73, 122, 154, 170, 186, 202, 250, 266,
        282, 314, 330, 346, 362, 378, 506, 538, 554, 570, 618, 650, 666, 682, 698, 714,
        41, 56, 73, 105, 169, 201, 297, 328, 505, 521, 537, 569, 633, 649, 681, 697,
        713, 729, 745, 41, 73, 169, 313, 681, 713, 601, 24, 120, 216, 248, 264, 359,
        391, 408, 424, 439, 25, 57, 217, 249, 265, 297, 329, 345, 360, 392, 409, 425,
        440, 457, 713, 729, 24, 264, 296, 344, 359, 392, 408, 424, 439, 504, 536, 584,
        616, 696, 728, 24, 216, 264, 359, 392, 408, 424, 440, 37, 53, 165, 293, 325,
        501, 533, 565, 645, 360, 392, 409, 441, 360, 392, 440, 57, 359, 439, 53, 355,
        435, 364, 397, 413, 445, 360, 392, 440, 264, 359, 392, 408, 440, 25, 57, 217,
        249, 265, 297, 329, 345, 360, 392, 409, 425, 440, 457, 713, 729, 360, 393, 409,
        441, 53, 165, 293, 325, 357, 23, 119, 215, 263, 358, 391, 407, 423, 438, 727,
        357, 437, 360, 440, 602, 55, 327, 359, 60, 300, 332, 363, 396, 428, 444, 359,
        391, 439, 55, 327, 359, 697, 39, 167, 199, 215, 358, 391, 407, 439, 127, 175,
        254,
    };
    unsigned i = cp == 0xff0c ? 95 : cp - 32;
    if (offset[i] != offset[i + 1] && ((next >= 32 && next <= 126) || next == 0xff0c)) {
        unsigned key = right[next == 0xff0c ? 95 : next - 32];
        unsigned low = offset[i], high = offset[i + 1];
        while (low < high) {
            unsigned mid = (low + high) / 2, k = pairs[mid] >> 4;
            if (k == key) return pairs[mid] & 15;
            if (k < key) low = mid + 1;
            else high = mid;
        }
    }
    return base[i];
}

/* Return bytes consumed, rejecting invalid scalar values and control bytes. */
static inline int hachi_layout_decode_(const char *s, unsigned n, unsigned *out) {
    if (!n) return 0;
    unsigned lead = (uint8_t)*s;
    if (lead < 0x20 || lead == 0x7f || lead > 0xf4) return 0;
    if (lead < 0x80) { *out = lead; return 1; }
    unsigned size = lead < 0xe0 ? 2 : lead < 0xf0 ? 3 : 4;
    if (lead < 0xc2 || size > n) return 0;
    unsigned cp = lead & (0x7f >> size);
    for (unsigned i = 1; i < size; ++i) {
        unsigned byte = (uint8_t)s[i];
        if ((byte & 0xc0) != 0x80) return 0;
        cp = (cp << 6) | (byte & 63);
    }
    if ((size == 3 && cp < 0x800) || (size == 4 && cp < 0x10000) ||
        (cp >= 0xd800 && cp <= 0xdfff) || cp > 0x10ffff) return 0;
    *out = cp;
    return (int)size;
}

enum { HACHI_LAYOUT_BYTES = 256 };

/* Width rounded up once from the accumulated fractional pen. Invalid = -1. */
static inline int hachi_text_width(const char *src, unsigned bytes, int px) {
    if (!src || px < 12 || px > 48 || bytes > HACHI_LAYOUT_BYTES) return -1;
    int units = 0;
    unsigned prev = 0;
    for (unsigned at = 0; at < bytes;) {
        unsigned cp;
        int size = hachi_layout_decode_(src + at, bytes - at, &cp);
        if (!size) return -1;
        if (prev) units += hachi_layout_advance_(prev, cp);
        prev = cp;
        at += size;
    }
    if (prev) units += hachi_layout_advance_(prev, 0);
    return (units * px + 15) / 16;
}

/* One line, atomic on error. Track the longest prefix that still fits with
 * three dots, including kerning against the first dot. 1 = full, 2 = elided. */
static inline int hachi_text_fit(hachi_label_t *out, const char *src, unsigned bytes,
                                 int px, int width) {
    if (!out || !src || !bytes || bytes > HACHI_LAYOUT_BYTES ||
        px < 12 || px > 48 || width < 1 || width > HACHI_WIDTH) return 0;
    int limit = width * 16 / px, units = 0;
    int dots = 2 * hachi_layout_advance_('.', '.') + hachi_layout_advance_('.', 0);
    unsigned prev = 0, prefix = 0;
    for (unsigned at = 0; at < bytes;) {
        unsigned cp;
        int size = hachi_layout_decode_(src + at, bytes - at, &cp);
        if (!size) return 0;
        if (prev) units += hachi_layout_advance_(prev, cp);
        prev = cp;
        at += size;
        if (at <= HACHI_LABEL_BYTES - 3 && units + hachi_layout_advance_(cp, '.') + dots <= limit)
            prefix = at;
    }
    int full = bytes <= HACHI_LABEL_BYTES && units + hachi_layout_advance_(prev, 0) <= limit;
    if (!full && dots > limit) return 0;
    unsigned n = full ? bytes : prefix;
    __builtin_memmove(out->bytes, src, n);
    if (!full) {
        out->bytes[n++] = '.';
        out->bytes[n++] = '.';
        out->bytes[n++] = '.';
    }
    out->bytes[n] = 0;
    out->length = (uint8_t)n;
    return full ? 1 : 2;
}

/* Consume one line. LF and CRLF are consumed but never sent to hachi_text.
 * A positive return may yield an empty line. Zero indicates bad input or no fit.
 * No scan beyond the next line break or the host's per-line byte limit. */
static inline int hachi_text_wrap(hachi_label_t *out, const char *src, unsigned bytes,
                                  int px, int width) {
    if (!out || !src || !bytes || px < 12 || px > 48 || width < 1 || width > HACHI_WIDTH)
        return 0;
    int limit = width * 16 / px, units = 0;
    unsigned prev = 0, n = 0, newline = 0, prior = 0;
    while (n < bytes) {
        if (src[n] == '\n') { newline = 1; break; }
        if (src[n] == '\r' && n + 1 < bytes && src[n+1] == '\n') { newline = 2; break; }
        unsigned cp;
        int size = hachi_layout_decode_(src + n, bytes - n, &cp);
        if (!size) return 0;
        if (prev) units += hachi_layout_advance_(prev, cp);
        if (n + size > HACHI_LABEL_BYTES || units + hachi_layout_advance_(cp, 0) > limit) {
            /* Keep common CJK closing punctuation with the preceding character
             * when both can fit on the next line. */
            if (prior && (cp == 0x3002 || cp == 0x3001 || cp == 0xff0c || cp == 0xff1f ||
                          cp == 0xff01 || cp == 0xff09 || cp == 0x300b) &&
                hachi_layout_advance_(prev, cp) + hachi_layout_advance_(cp, 0) <= limit)
                n = prior;
            break;
        }
        prior = n;
        n += size;
        prev = cp;
    }
    if (!n && !newline) return 0;
    __builtin_memmove(out->bytes, src, n);
    out->bytes[n] = 0;
    out->length = (uint8_t)n;
    return (int)(n + newline);
}

/* Group of buttons, tabs or toggles. Keep business values in the caller.
 * IDs used in hit tests and activation are 1..count. Focus is zero-based. */
typedef struct {
    hachi_input_t input;
    uint32_t enabled;
    int count, cols, focus;
} hachi_controls_t;
enum { HACHI_DISABLED = 1, HACHI_FOCUSED = 2, HACHI_PRESSED = 4 };

static inline int hachi_controls_set(hachi_controls_t *s, int count, int cols, uint32_t enabled) {
    if (!s || count < 0 || count > HACHI_CONTROLS_MAX || cols < 1 || cols > HACHI_CONTROLS_MAX)
        return 0;
    hachi_input_cancel(&s->input);
    s->count = count;
    s->cols = cols;
    s->enabled = count == 32 ? enabled : enabled & ((1u << count) - 1);
    if (s->focus < 0 || s->focus >= count || !(s->enabled & (1u << s->focus))) {
        s->focus = -1;
        for (int i = 0; i < count; ++i) {
            if (s->enabled & (1u << i)) { s->focus = i; break; }
        }
    }
    return 1;
}

static inline int hachi_controls_flags(const hachi_controls_t *s, int index) {
    if (!s || index < 0 || index >= s->count || index >= HACHI_CONTROLS_MAX ||
        !(s->enabled & (1u << index))) return HACHI_DISABLED;
    int flags = s->focus == index ? HACHI_FOCUSED : 0;
    if (s->input.active && !s->input.dragging && s->input.id == index + 1)
        flags |= HACHI_PRESSED;
    return flags;
}

/* Pass the topmost hit ID, or zero for the background. Direction keys skip
 * disabled cells on the same axis and never cross a horizontal row boundary. */
static inline int hachi_controls_event(hachi_controls_t *s, int type, int a, int b, int hit) {
    if (!s || s->cols < 1 || s->cols > HACHI_CONTROLS_MAX ||
        s->count < 1 || s->count > HACHI_CONTROLS_MAX) return 0;
    if (hit <= 0 || hachi_controls_flags(s, hit - 1) == HACHI_DISABLED) hit = 0;
    int action = hachi_input_event(&s->input, type, a, b, hit);
    if (action == HACHI_INPUT_TAP) {
        s->focus = s->input.id - 1;
        return s->input.id;
    }
    if (action != HACHI_INPUT_KEY || s->focus < 0 || s->focus >= s->count) return 0;
    if (a == HACHI_A) return (s->enabled & (1u << s->focus)) ? s->focus + 1 : 0;
    int step = a == HACHI_LEFT ? -1 : a == HACHI_RIGHT ? 1 :
               a == HACHI_UP ? -s->cols : a == HACHI_DOWN ? s->cols : 0;
    if (!step) return 0;
    for (int i = s->focus + step; i >= 0 && i < s->count; i += step) {
        if ((a == HACHI_LEFT || a == HACHI_RIGHT) && i / s->cols != s->focus / s->cols) break;
        if (s->enabled & (1u << i)) { s->focus = i; break; }
    }
    return 0;
}

/* Fixed-height virtual list. Only the viewport and selection are retained.
 * Pass a zero-initialized object to set(). Rebind before a data reorder.
 * The preview derives from the current touch, so cancel never commits a drag. */
typedef struct {
    hachi_input_t input;
    hachi_box_t view;
    int row_h, count, focus, offset;
} hachi_list_t;

static inline int hachi_list_valid_(const hachi_list_t *s) {
    return s && hachi_box_valid(s->view) && s->row_h > 0 && s->row_h <= s->view.h &&
           (unsigned)s->count <= 65535;
}

static inline int hachi_list_focus(hachi_list_t *s, int index) {
    if (!hachi_list_valid_(s) || index < 0 || index >= s->count) return 0;
    hachi_input_cancel(&s->input);
    s->focus = index;
    int top = index * s->row_h, bottom = top + s->row_h;
    int pos = hachi_input_scroll(s->offset, 0, s->count * s->row_h, s->view.h);
    s->offset = top < pos ? top : bottom > pos + s->view.h ? bottom - s->view.h : pos;
    return 1;
}

static inline int hachi_list_set(hachi_list_t *s, hachi_box_t view, int row_h, int count) {
    if (!s || !hachi_box_valid(view) || row_h < 1 || row_h > view.h || (unsigned)count > 65535)
        return 0;
    hachi_input_cancel(&s->input);
    s->view = view;
    s->row_h = row_h;
    s->count = count;
    if (!count) { s->focus = -1; s->offset = 0; return 1; }
    return hachi_list_focus(s, hachi_input_step(s->focus, 0, 0, count - 1));
}

static inline int hachi_list_offset(const hachi_list_t *s) {
    if (!hachi_list_valid_(s)) return 0;
    int dy = s->input.active && s->input.dragging ? s->input.dy : 0;
    return hachi_input_scroll(s->offset, dy, s->count * s->row_h, s->view.h);
}

/* Visible rows [first, end), including clipped rows at either edge. */
static inline int hachi_list_range(const hachi_list_t *s, int *first, int *end) {
    if (!first || !end || !hachi_list_valid_(s)) return 0;
    int pos = hachi_list_offset(s);
    int stop = (pos + s->view.h + s->row_h - 1) / s->row_h;
    *first = pos / s->row_h;
    *end = stop < s->count ? stop : s->count;
    return 1;
}

/* Uncut row coordinates. Clip graphics to view. Submit text only when its
 * full ink fits the viewport because host text ignores graphics clipping. */
static inline int hachi_list_row(const hachi_list_t *s, int index, hachi_box_t *out) {
    if (!out || !hachi_list_valid_(s) || index < 0 || index >= s->count) return 0;
    int y = index * s->row_h - hachi_list_offset(s);
    if (y + s->row_h <= 0 || y >= s->view.h) return 0;
    *out = (hachi_box_t){s->view.x, s->view.y + y, s->view.w, s->row_h};
    return 1;
}

/* Tap or A activates a one-based row ID. Up/down move one row, left/right
 * move one viewport. Read UP coordinates even when MOVE events were dropped. */
static inline int hachi_list_event(hachi_list_t *s, int type, int a, int b) {
    if (!hachi_list_valid_(s) || !s->count || (unsigned)s->focus >= (unsigned)s->count) return 0;
    int hit = 0;
    if (hachi_box_hit(s->view, a, b)) {
        int base = hachi_input_scroll(s->offset, 0, s->count * s->row_h, s->view.h);
        int row = (b - s->view.y + base) / s->row_h;
        if (row < s->count) hit = row + 1;
    }
    int action = hachi_input_event(&s->input, type, a, b, hit);
    if (action == HACHI_INPUT_TAP) {
        hachi_list_focus(s, hit - 1);
        return hit;
    }
    if (action == HACHI_INPUT_KEY) {
        if (a == HACHI_A) { hachi_list_focus(s, s->focus); return s->focus + 1; }
        int page = s->view.h / s->row_h;
        int by = a == HACHI_UP ? -1 : a == HACHI_DOWN ? 1 :
                 a == HACHI_LEFT ? -page : a == HACHI_RIGHT ? page : 0;
        if (by) hachi_list_focus(s, hachi_input_step(s->focus, by, 0, s->count - 1));
    } else if (action == HACHI_INPUT_SWIPE || action == HACHI_INPUT_DROP) {
        int pos = hachi_input_scroll(s->offset, s->input.dy, s->count * s->row_h, s->view.h);
        s->offset = pos;
        int first = (pos + s->row_h - 1) / s->row_h;
        int last = (pos + s->view.h) / s->row_h - 1;
        if (first > last) {
            /* No full row fits at this offset. Snap to the nearest row. */
            int nearest = (pos + s->row_h / 2) / s->row_h;
            hachi_list_focus(s, nearest);
        } else {
            s->focus = hachi_input_step(s->focus, 0, first, last);
        }
    }
    return 0;
}

#endif
