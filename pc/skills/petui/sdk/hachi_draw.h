#ifndef HACHI_DRAW_H
#define HACHI_DRAW_H

#include "hachi.h"

/* Native canvas only. Use one context per hachi_frame, including all layers.
 * Helpers return 1 on success (also for an empty intersection) and 0 on
 * invalid input or insufficient host budget. A rejected shape draws nothing. */
enum {
    HACHI_DRAW_OPS = 128,
    HACHI_DRAW_AREA = 4 * HACHI_WIDTH * HACHI_HEIGHT,
    HACHI_DRAW_RADIUS = 63,
    HACHI_DRAW_BANDS = 64,
    HACHI_DRAW_PLOT_PIXELS = 4096,
};

typedef struct {
    int left, top, right, bottom; /* Half-open clip, in screen pixels. */
    unsigned ops, area;           /* Already consumed or reserved. */
} hachi_draw_t;

static inline hachi_draw_t hachi_draw_begin(void) {
    hachi_draw_t d = {0, 0, HACHI_WIDTH, HACHI_HEIGHT, 0, 0};
    return d;
}

/* Account for direct graphics calls sharing the same host counter. */
static inline int hachi_draw_reserve(hachi_draw_t *d, unsigned ops, unsigned area) {
    if (!d || ops > HACHI_DRAW_OPS || area > HACHI_DRAW_AREA ||
        d->ops > HACHI_DRAW_OPS - ops || d->area > HACHI_DRAW_AREA - area) return 0;
    d->ops += ops;
    d->area += area;
    return 1;
}

static inline int hachi_draw_bound(int64_t value, int lo, int hi) {
    return value < lo ? lo : value > hi ? hi : (int)value;
}

/* Replaces the old clip. An invalid size leaves an empty clip. */
static inline int hachi_draw_clip(hachi_draw_t *d, int x, int y, int w, int h) {
    if (!d) return 0;
    d->left = hachi_draw_bound(x, 0, HACHI_WIDTH);
    d->top = hachi_draw_bound(y, 0, HACHI_HEIGHT);
    d->right = hachi_draw_bound((int64_t)x + w, d->left, HACHI_WIDTH);
    d->bottom = hachi_draw_bound((int64_t)y + h, d->top, HACHI_HEIGHT);
    return w > 0 && h > 0;
}

static inline int hachi_draw_fill_(hachi_draw_t *d, int64_t x, int64_t y, int w, int h,
                                   unsigned rgb, int emit) {
    int left = hachi_draw_bound(x, d->left, d->right);
    int top = hachi_draw_bound(y, d->top, d->bottom);
    int width = hachi_draw_bound((int64_t)x + w, left, d->right) - left;
    int height = hachi_draw_bound((int64_t)y + h, top, d->bottom) - top;
    if (!width || !height) return 1;
    if (!hachi_draw_reserve(d, 1, (unsigned)(width * height))) return 0;
    if (emit) hachi_rect(left, top, width, height, rgb & 0xffffffu);
    return 1;
}

static inline int hachi_draw_rect(hachi_draw_t *d, int x, int y, int w, int h, unsigned rgb) {
    return d && w > 0 && h > 0 && hachi_draw_fill_(d, x, y, w, h, rgb, 1);
}

/* Signed 16-bit endpoints. Scan along the longer axis. Each run of equal
 * minor coordinates is one rect, regardless of major-axis length. */
static inline int hachi_draw_line(hachi_draw_t *d, int x0, int y0, int x1, int y1,
                                  unsigned rgb) {
    if (!d || x0 < -32768 || x0 > 32767 || x1 < -32768 || x1 > 32767 ||
        y0 < -32768 || y0 > 32767 || y1 < -32768 || y1 > 32767) return 0;
    if (d->left >= d->right || d->top >= d->bottom) return 1;
    int dx = x1 >= x0 ? x1 - x0 : x0 - x1;
    int dy = y1 >= y0 ? y1 - y0 : y0 - y1;
    if (!dx || !dy)
        return hachi_draw_rect(d, x0 < x1 ? x0 : x1, y0 < y1 ? y0 : y1,
                               dx + 1, dy + 1, rgb);
    int steep = dy > dx;
    int a = steep ? y0 : x0, b = steep ? x0 : y0;
    int c = steep ? y1 : x1, z = steep ? x1 : y1;
    if (a > c) {
        int tmp = a; a = c; c = tmp;
        tmp = b; b = z; z = tmp;
    }
    int sign = z > b ? 1 : -1;
    unsigned length = (unsigned)(c - a), rise = (unsigned)(sign * (z - b));
    int lo = steep ? d->left : d->top, hi = (steep ? d->right : d->bottom) - 1;
    int first = (steep ? d->top : d->left) - a;
    int last = (steep ? d->bottom : d->right) - 1 - a;
    if (first < 0) first = 0;
    if (last > (int)length) last = (int)length;
    if (first > last) return 1;

    /* k(i) = floor((i * rise + length/2) / length). Invert to jump
     * directly to the first visible run. Products fit in uint32_t. */
    int k0 = (int)(((unsigned)first * rise + length / 2) / length);
    int k1 = (int)(((unsigned)last * rise + length / 2) / length);
    int min_k = sign > 0 ? lo - b : b - hi;
    int max_k = sign > 0 ? hi - b : b - lo;
    if (k0 > max_k || k1 < min_k) return 1;
    if (k0 < min_k) {
        k0 = min_k;
        first = (int)(((unsigned)k0 * length - length / 2 + rise - 1) / rise);
    }
    if (k1 > max_k) {
        k1 = max_k;
        last = (int)(((unsigned)(k1 + 1) * length - length / 2 - 1) / rise);
    }
    if (!hachi_draw_reserve(d, (unsigned)(k1 - k0 + 1), (unsigned)(last - first + 1))) return 0;
    for (int k = k0; k <= k1; ++k) {
        int end = k == k1 ? last + 1 :
            (int)(((unsigned)(k + 1) * length - length / 2 + rise - 1) / rise);
        int pos = b + sign * k;
        if (steep) hachi_rect(pos, a + first, 1, end - first, rgb & 0xffffffu);
        else hachi_rect(a + first, pos, end - first, 1, rgb & 0xffffffu);
        first = end;
    }
    return 1;
}

/* Integer circle at each corner. Group adjacent equal-width runs and
 * preflight the clipped shapes before the first host call. */
static inline int hachi_draw_round_rect(hachi_draw_t *d, int x, int y, int w, int h,
                                        int radius, unsigned rgb) {
    if (!d || radius < 0 || radius > HACHI_DRAW_RADIUS ||
        w <= radius * 2 || h <= radius * 2) return 0;
    if ((int64_t)x + w <= d->left || (int64_t)y + h <= d->top ||
        x >= d->right || y >= d->bottom) return 1;
    hachi_draw_t check = *d;
    for (int emit = 0; emit <= 1; ++emit) {
        hachi_draw_t *target = emit ? d : &check;
        int start = 0, inset = radius;
        for (int i = 1; i <= radius; ++i) {
            int next = inset, dy = radius - i;
            while (next && (radius - next + 1) * (radius - next + 1) + dy * dy <= radius * radius)
                --next;
            if (next == inset) continue;
            if (!hachi_draw_fill_(target, x + inset, y + start, w - 2 * inset, i - start, rgb, emit) ||
                !hachi_draw_fill_(target, x + inset, (int64_t)y + h - i, w - 2 * inset, i - start, rgb, emit))
                return 0;
            inset = next;
            start = i;
        }
        if (!hachi_draw_fill_(target, x, y + start, w, h - 2 * start, rgb, emit)) return 0;
    }
    return 1;
}

static inline int hachi_draw_disk(hachi_draw_t *d, int cx, int cy, int radius, unsigned rgb) {
    if (radius < 0 || radius > HACHI_DRAW_RADIUS || !d) return 0;
    if (cx < -radius || cy < -radius || cx >= HACHI_WIDTH + radius ||
        cy >= HACHI_HEIGHT + radius) return 1;
    int size = radius * 2 + 1;
    return hachi_draw_round_rect(d, cx - radius, cy - radius, size, size, radius, rgb);
}

static inline unsigned hachi_draw_mix_(unsigned top, unsigned bottom, unsigned i, unsigned n) {
    unsigned color = 0;
    for (unsigned shift = 0; shift <= 16; shift += 8) {
        unsigned a = (top >> shift) & 255u, b = (bottom >> shift) & 255u;
        color |= ((a * (n - i) + b * i + n / 2) / n) << shift;
    }
    return color;
}

/* Vertical gradient. Clipping keeps the phase of the original bands. */
static inline int hachi_draw_gradient(hachi_draw_t *d, int x, int y, int w, int h,
                                      unsigned top, unsigned bottom, int bands) {
    if (!d || bands < 2 || bands > HACHI_DRAW_BANDS || w <= 0 || h < bands) return 0;
    int left = hachi_draw_bound(x, d->left, d->right);
    int right = hachi_draw_bound((int64_t)x + w, left, d->right);
    int first = hachi_draw_bound(y, d->top, d->bottom);
    int end = hachi_draw_bound((int64_t)y + h, first, d->bottom);
    if (left == right || first == end) return 1;
    int i = (int)(((int64_t)first - y) * bands / h);
    int last = (int)(((int64_t)end - 1 - y) * bands / h);
    if (!hachi_draw_reserve(d, (unsigned)(last - i + 1), (unsigned)((right - left) * (end - first))))
        return 0;
    for (; i <= last; ++i) {
        int next = i == last ? end : y + (int)(((int64_t)(i + 1) * h + bands - 1) / bands);
        hachi_rect(left, first, right - left, next - first, hachi_draw_mix_(top, bottom, i, bands - 1));
        first = next;
    }
    return 1;
}

static inline uint16_t hachi_draw_rgb565(unsigned rgb) {
    return (uint16_t)(((rgb >> 8) & 0xf800u) | ((rgb >> 5) & 0x7e0u) | ((rgb >> 3) & 31u));
}

/* Dense trace on an opaque panel, in one blit. Scratch is owned by the
 * caller, capacity in uint16_t pixels. Do not overlap scratch and values. */
static inline int hachi_draw_sparkline(hachi_draw_t *d, int x, int y, int w, int h,
                                       const int16_t *values, int count,
                                       uint16_t *scratch, unsigned capacity,
                                       unsigned fg, unsigned bg) {
    if (!d || !values || !scratch || w < 2 || w > 256 || h < 2 || h > 128 ||
        w * h > HACHI_DRAW_PLOT_PIXELS || count < 2 || count > w) return 0;
    int left = hachi_draw_bound(x, d->left, d->right);
    int top = hachi_draw_bound(y, d->top, d->bottom);
    int width = hachi_draw_bound((int64_t)x + w, left, d->right) - left;
    int height = hachi_draw_bound((int64_t)y + h, top, d->bottom) - top;
    if (!width || !height) return 1;
    unsigned area = (unsigned)(width * height);
    if (area > capacity || !hachi_draw_reserve(d, 1, area)) return 0;
    int low = values[0], high = low;
    for (int i = 1; i < count; ++i) {
        if (values[i] < low) low = values[i];
        if (values[i] > high) high = values[i];
    }
    int range = high - low;
    uint16_t ink = hachi_draw_rgb565(fg), paper = hachi_draw_rgb565(bg);
    /* Round each vertex to a distinct column. Interpolate between vertices
     * rather than resampling the series, so a narrow peak is never dropped. */
    int previous = 0, x0 = 0, y0 = 0, column = 0;
    for (int i = 0; i < count; ++i) {
        int x1 = (i * (w - 1) + (count - 1) / 2) / (count - 1);
        int y1 = range ? ((high - values[i]) * (h - 1) + range / 2) / range : h / 2;
        for (; column <= x1; ++column) {
            int row = column == x1 ? y1 :
                (y0 * (x1 - column) + y1 * (column - x0) + (x1 - x0) / 2) / (x1 - x0);
            if (!column) previous = row;
            int start = previous < row ? previous + 1 : row;
            int end = previous > row ? previous : row + 1;
            previous = row;
            int index = x + column - left;
            if ((unsigned)index >= (unsigned)width) continue;
            start = hachi_draw_bound(y + start - top, 0, height);
            end = hachi_draw_bound(y + end - top, 0, height);
            int k = 0;
            for (; k < start; ++k, index += width) scratch[index] = paper;
            for (; k < end; ++k, index += width) scratch[index] = ink;
            for (; k < height; ++k, index += width) scratch[index] = paper;
        }
        x0 = x1;
        y0 = y1;
    }
    hachi_blit(left, top, width, height, scratch);
    return 1;
}
#endif
