#pragma once

/* Package-defined protected display primitives. Accept assets, placements and
 * animation tracks. Trigger sources, ownership and transport are handled by
 * their respective adapters before data reaches this player. */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

enum {
    PET_DISPLAY_EFFECT_WIDTH = 640,
    PET_DISPLAY_EFFECT_HEIGHT = 480,
    PET_DISPLAY_EFFECT_MAX_ASSETS = 64,
    PET_DISPLAY_EFFECT_MAX_TRACKS = 4,
    PET_DISPLAY_EFFECT_MAX_ASSET_BYTES = 40 * 1024,
};

typedef struct {
    uint16_t w, h;
    unsigned size;
    const uint8_t *bytes;
    bool indexed;
} pet_display_effect_asset_t;

typedef struct {
    uint16_t home_x, home_y, anchor_x, anchor_y;
    uint8_t home, brush, attack_ms, hold_ms, release_ms, spacing;
} pet_display_effect_track_t;

typedef struct {
    uint32_t start_ms;
    uint16_t from_x, from_y, target_x, target_y;
    uint8_t asset;
} pet_display_effect_motion_t;

typedef struct { uint16_t x, y; uint8_t asset; } pet_display_effect_pose_t;

static inline unsigned pet_display_effect_u16(const uint8_t *p) {
    return (unsigned)p[0] | ((unsigned)p[1] << 8);
}

static inline bool pet_display_effect_runs(const pet_display_effect_asset_t *sprite) {
    const uint8_t *p = sprite->bytes, *end = p + sprite->size;
    unsigned remaining = (unsigned)sprite->w * sprite->h;
    if (sprite->indexed) {
        if (!sprite->size || !p[0] || sprite->size < 1U + 2U * p[0]) return false;
        const unsigned max_index = *p + 1U;
        p += 1U + 2U * *p;
        while (p < end) {
            const unsigned code = *p++, length = (code & 127U) + 1U;
            const unsigned encoded_count = code < 128 ? length : 1U;
            if (length > remaining || encoded_count > (size_t)(end - p)) return false;
            for (unsigned i = 0; i < encoded_count; ++i)
                if (*p++ > max_index) return false;
            remaining -= length;
        }
        return !remaining;
    }
    while (end - p >= 2) {
        const unsigned length = *p++, flag = *p++;
        if (!length || length > remaining || flag > 1 || (flag && end - p < 2)) return false;
        remaining -= length;
        if (flag) p += 2;
    }
    return !remaining && p == end;
}

static inline bool pet_display_effect_fit(unsigned x, unsigned y, const pet_display_effect_asset_t *asset) {
    return x <= PET_DISPLAY_EFFECT_WIDTH - (unsigned)asset->w &&
           y <= PET_DISPLAY_EFFECT_HEIGHT - (unsigned)asset->h;
}

static inline void pet_display_effect_asset_pixel(uint16_t *panel, int x, int y, uint16_t color) {
    if ((unsigned)x < PET_DISPLAY_EFFECT_WIDTH && (unsigned)y < PET_DISPLAY_EFFECT_HEIGHT)
        panel[x * PET_DISPLAY_EFFECT_HEIGHT + PET_DISPLAY_EFFECT_HEIGHT - 1 - y] = color;
}

static inline void pet_display_effect_paint_asset(
    uint16_t *panel, int left, int top, const pet_display_effect_asset_t *sprite
) {
    const uint8_t *p = sprite->bytes, *end = p + sprite->size;
    if (sprite->indexed) {
        const uint8_t *palette = p + 1;
        p += 1 + 2 * *p;
        uint8_t prior[255] = {0};
        unsigned col = 0, row = 0;
        while (p < end) {
            const unsigned code = *p++, length = (code & 127U) + 1U;
            for (unsigned i = 0; i < length; ++i) {
                const unsigned encoded = p[code < 128 ? i : 0];
                const unsigned index = encoded ? encoded - 1U : prior[col];
                prior[col] = (uint8_t)index;
                if (index)
                    pet_display_effect_asset_pixel(panel, left + (int)col, top + (int)row,
                                                  pet_display_effect_u16(palette + (index - 1) * 2));
                if (++col == sprite->w) { col = 0; ++row; }
            }
            p += code < 128 ? length : 1U;
        }
        return;
    }
    unsigned offset = 0;
    while (p < end) {
        const unsigned length = *p++, opaque = *p++;
        if (opaque) {
            const uint16_t color = pet_display_effect_u16(p);
            p += 2;
            for (unsigned pixel = offset; pixel < offset + length; ++pixel) {
                pet_display_effect_asset_pixel(panel, left + (int)(pixel % sprite->w),
                                              top + (int)(pixel / sprite->w), color);
            }
        }
        offset += length;
    }
}

static inline int pet_display_effect_tween(int start, int end, unsigned elapsed, unsigned duration) {
    if (elapsed >= duration) return end;
    const int left = (int)(duration - elapsed);
    return end + (start - end) * left * left / (int)(duration * duration);
}

static inline pet_display_effect_pose_t pet_display_effect_pose(
    const pet_display_effect_track_t *track, const pet_display_effect_motion_t *motion, uint32_t now_ms
) {
    const pet_display_effect_pose_t home = {track->home_x, track->home_y, track->home};
    if (!motion->asset) return home;
    const unsigned elapsed = now_ms - motion->start_ms;
    const unsigned release_start = (unsigned)track->attack_ms + track->hold_ms;
    if (elapsed >= release_start + track->release_ms) return home;
    pet_display_effect_pose_t pose = {motion->target_x, motion->target_y, motion->asset};
    if (elapsed < track->attack_ms) {
        pose.x = pet_display_effect_tween(motion->from_x, motion->target_x, elapsed, track->attack_ms);
        pose.y = pet_display_effect_tween(motion->from_y, motion->target_y, elapsed, track->attack_ms);
    } else if (elapsed >= release_start) {
        const unsigned t = elapsed - release_start;
        pose.x = pet_display_effect_tween(motion->target_x, track->home_x, t, track->release_ms);
        pose.y = pet_display_effect_tween(motion->target_y, track->home_y, t, track->release_ms);
        if (t >= track->release_ms / 2U) pose.asset = track->home;
    }
    return pose;
}

static inline void pet_display_effect_paint_track_brush(
    uint16_t *panel, const pet_display_effect_track_t *track, const pet_display_effect_pose_t *pose,
    const pet_display_effect_asset_t *assets
) {
    if (!track->brush) return;
    const pet_display_effect_asset_t *brush = &assets[track->brush - 1];
    const pet_display_effect_asset_t *tip = &assets[pose->asset - 1];
    const int dx = (int)pose->x + tip->w / 2 - track->anchor_x;
    const int dy = (int)pose->y + tip->h / 2 - track->anchor_y;
    const unsigned distance = (unsigned)((dx < 0 ? -dx : dx) + (dy < 0 ? -dy : dy));
    unsigned steps = 1 + distance / track->spacing;
    if (steps > 24) steps = 24;
    for (unsigned i = 0; i <= steps; ++i) {
        const int x = track->anchor_x + dx * (int)i / (int)steps - brush->w / 2;
        const int y = track->anchor_y + dy * (int)i / (int)steps - brush->h / 2;
        pet_display_effect_paint_asset(panel, x, y, brush);
    }
}


/* A newer request replaces the pose on the same track. Interpolate from
 * the path's present position without drawing or retaining its prior pose. */
static inline void pet_display_effect_retarget(
    const pet_display_effect_track_t *track, pet_display_effect_motion_t *motion,
    pet_display_effect_pose_t target, uint32_t now_ms
) {
    const pet_display_effect_pose_t before = pet_display_effect_pose(track, motion, now_ms);
    *motion = (pet_display_effect_motion_t){
        now_ms, before.x, before.y, target.x, target.y, target.asset};
}

static inline void pet_display_effect_compose(
    uint16_t *panel, const pet_display_effect_asset_t *assets,
    const pet_display_effect_pose_t *overlays, unsigned overlay_count,
    const pet_display_effect_track_t *tracks, const pet_display_effect_pose_t *poses,
    unsigned pose_count
) {
    for (unsigned i = 0; i < overlay_count; ++i)
        pet_display_effect_paint_asset(panel, overlays[i].x, overlays[i].y, &assets[overlays[i].asset - 1]);
    for (unsigned i = 0; i < pose_count; ++i)
        pet_display_effect_paint_track_brush(panel, &tracks[i], &poses[i], assets);
    for (unsigned i = 0; i < pose_count; ++i)
        pet_display_effect_paint_asset(panel, poses[i].x, poses[i].y, &assets[poses[i].asset - 1]);
}
