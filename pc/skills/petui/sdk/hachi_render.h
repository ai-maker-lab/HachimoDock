#ifndef HACHI_RENDER_H
#define HACHI_RENDER_H

#include "hachi_draw.h"

/* Trusted, precompiled native sprites. Keep generated arrays and the
 * descriptors together. The host validates the encoded palette and runs. */
typedef struct {
    unsigned width, height, bytes;
    const uint8_t *data;
} hachi_art_t;

enum { HACHI_RENDER_REQUIRED, HACHI_RENDER_NORMAL, HACHI_RENDER_DECOR };
enum { HACHI_RENDER_MAX = 16 };

typedef struct {
    const hachi_art_t *art, *lite;
    int x, y; /* top left of either variant */
    unsigned priority;
} hachi_render_job_t;

typedef struct {
    unsigned full, reduced, skipped; /* bit i refers to job i */
    unsigned decoded; /* number of sprite pixels, including transparent and clipped pixels */
} hachi_render_stats_t;

typedef struct { unsigned area, decode; } hachi_render_cost_t;

/* Entirely hidden sprites cost nothing. Native sprites only support canvas
 * clipping. Never draw outside a narrower user clip or silently ignore it. */
static inline int hachi_render_cost_(const hachi_draw_t *d, int x, int y,
                                     const hachi_art_t *a, hachi_render_cost_t *cost) {
    if (!d || !a || !a->data || !a->width || a->width > HACHI_WIDTH ||
        !a->height || a->height > HACHI_HEIGHT || a->bytes < 5 || a->bytes > 65536) return 0;
    *cost = (hachi_render_cost_t){0};
    int w = (int)a->width, h = (int)a->height;
    if (x <= -w || x >= HACHI_WIDTH || y <= -h || y >= HACHI_HEIGHT) return 1;
    int l = x < 0 ? 0 : x, t = y < 0 ? 0 : y;
    int r = x + w > HACHI_WIDTH ? HACHI_WIDTH : x + w;
    int b = y + h > HACHI_HEIGHT ? HACHI_HEIGHT : y + h;
    if (r <= d->left || l >= d->right || b <= d->top || t >= d->bottom ||
        d->left >= d->right || d->top >= d->bottom) return 1;
    if (l < d->left || r > d->right || t < d->top || b > d->bottom) return 0;
    cost->area = (unsigned)((r - l) * (b - t));
    cost->decode = a->width * a->height;
    return 1;
}

static inline int hachi_render_art(hachi_draw_t *d, int x, int y, const hachi_art_t *art) {
    hachi_render_cost_t c;
    if (!hachi_render_cost_(d, x, y, art, &c)) return 0;
    if (!c.area) return 1;
    if (!hachi_draw_reserve(d, 1, c.area)) return 0;
    hachi_sprite(x, y, (int)art->width, (int)art->height, art->data, art->bytes);
    return 1;
}

/* Preflight required base images, then upgrades, then optional jobs.
 * Emit in original layer order. On a planning failure submit nothing and
 * leave both the draw context and stats untouched. "decode_limit" is an
 * additional per-batch quality policy, not a replacement for host quotas. */
static inline int hachi_render_batch(hachi_draw_t *d, const hachi_render_job_t *jobs,
                                     unsigned count, unsigned decode_limit,
                                     hachi_render_stats_t *stats) {
    if (!d || count > HACHI_RENDER_MAX || (count && !jobs)) return 0;
    hachi_render_cost_t full[HACHI_RENDER_MAX], lite[HACHI_RENDER_MAX];
    hachi_draw_t plan = *d;
    hachi_render_stats_t s = {0};
    for (unsigned i = 0; i < count; ++i) {
        const hachi_render_job_t *j = jobs + i;
        if (j->priority > HACHI_RENDER_DECOR ||
            !hachi_render_cost_(d, j->x, j->y, j->art, &full[i])) return 0;
        lite[i] = (hachi_render_cost_t){0};
        if (j->lite && (!hachi_render_cost_(d, j->x, j->y, j->lite, &lite[i]) ||
                        j->lite->width > j->art->width ||
                        j->lite->height > j->art->height)) return 0;
        unsigned bit = 1u << i;
        if (!full[i].area) {
            s.skipped |= bit;
        } else if (j->priority == HACHI_RENDER_REQUIRED) {
            hachi_render_cost_t base = lite[i].area ? lite[i] : full[i];
            if (base.decode > decode_limit - s.decoded ||
                !hachi_draw_reserve(&plan, 1, base.area)) return 0;
            s.decoded += base.decode;
            if (lite[i].area) s.reduced |= bit;
            else s.full |= bit;
        }
    }
    for (unsigned priority = HACHI_RENDER_REQUIRED; priority <= HACHI_RENDER_DECOR; ++priority) {
        for (unsigned i = 0; i < count; ++i) {
            unsigned bit = 1u << i;
            if (jobs[i].priority != priority || ((s.full | s.skipped) & bit)) continue;
            int upgrade = (s.reduced & bit) != 0;
            unsigned extra = full[i].decode - (upgrade ? lite[i].decode : 0);
            unsigned area = full[i].area - (upgrade ? lite[i].area : 0);
            if (extra <= decode_limit - s.decoded && hachi_draw_reserve(&plan, !upgrade, area)) {
                s.decoded += extra;
                s.full |= bit;
                s.reduced &= ~bit;
            } else if (!upgrade) {
                if (lite[i].area && lite[i].decode <= decode_limit - s.decoded &&
                    hachi_draw_reserve(&plan, 1, lite[i].area)) {
                    s.decoded += lite[i].decode;
                    s.reduced |= bit;
                } else s.skipped |= bit;
            }
        }
    }
    *d = plan;
    for (unsigned i = 0; i < count; ++i) {
        unsigned bit = 1u << i;
        if (s.skipped & bit) continue;
        const hachi_render_job_t *j = jobs + i;
        const hachi_art_t *a = (s.full & bit) ? j->art : j->lite;
        hachi_sprite(j->x, j->y, (int)a->width, (int)a->height, a->data, a->bytes);
    }
    if (stats) *stats = s;
    return 1;
}

#endif
