#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>

#include "pet_p4_display_effect.h"

#define PET_KEYBOARD_VIEW_PROFILE "hachi-keyboard-view-v1"

enum {
    PET_KEYBOARD_VIEW_MAX_KEYS = 128,
    PET_KEYBOARD_VIEW_MAX_ACTIVE = 8,
    PET_KEYBOARD_VIEW_MIN_MS = 40,
    PET_KEYBOARD_VIEW_MAX_MS = 300,
    PET_KEYBOARD_VIEW_MAX_LABEL = 8,
    PET_KEYBOARD_VIEW_MAX_LABELED_PIXELS = 8192,
    PET_KEYBOARD_VIEW_MAX_SPRITES = 4,
    PET_KEYBOARD_VIEW_MAX_BANKS = 8,
    PET_KEYBOARD_VIEW_SPRITE_WIDTH = 64,
    PET_KEYBOARD_VIEW_SPRITE_HEIGHT = 48,
    PET_KEYBOARD_VIEW_MAX_SAMPLE = 63,
};

typedef struct {
    uint16_t x, y, w, h, color;
    uint8_t label_size;
    char label[PET_KEYBOARD_VIEW_MAX_LABEL];
    uint16_t sprite_x, sprite_y;
    uint8_t sprite, track, highlight_asset;
} pet_keyboard_view_rect_t;

typedef struct { uint8_t first, count; } pet_keyboard_view_bank_t;

typedef struct {
    unsigned count, ttl_ms;
    uint8_t index_by_usage[256]; /* one-based; zero means no effect */
    pet_keyboard_view_rect_t rects[PET_KEYBOARD_VIEW_MAX_KEYS];
    unsigned version, sprite_count, bank_count, theme_slot, track_count;
    pet_display_effect_asset_t sprites[PET_DISPLAY_EFFECT_MAX_ASSETS];
    pet_keyboard_view_bank_t banks[PET_KEYBOARD_VIEW_MAX_BANKS];
    pet_display_effect_track_t tracks[PET_DISPLAY_EFFECT_MAX_TRACKS];
} pet_keyboard_view_layout_t;

typedef struct {
    uint32_t deadline_ms;
    uint8_t index;
} pet_keyboard_view_flash_t;

static inline bool pet_keyboard_view_usage(unsigned usage) {
    return (usage >= 0x04 && usage <= 0xa4) ||
        (usage >= 0xb0 && usage <= 0xdd) ||
        (usage >= 0xe0 && usage <= 0xe7);
}

static inline uint32_t pet_keyboard_view_u32(const uint8_t *p) {
    return pet_display_effect_u16(p) | ((uint32_t)pet_display_effect_u16(p + 2) << 16);
}

static inline bool pet_keyboard_view_leb(
    const uint8_t **p, const uint8_t *end, uint32_t *out
) {
    *out = 0;
    for (unsigned shift = 0; shift <= 28 && *p < end; shift += 7) {
        unsigned byte = *(*p)++;
        if (shift == 28 && byte > 15) return false;
        *out |= (byte & 127U) << shift;
        if (!(byte & 128U)) return true;
    }
    return false;
}

static inline bool pet_keyboard_view_effects(
    pet_keyboard_view_layout_t *out, const uint8_t *p, const uint8_t *end, unsigned count,
    unsigned version, const uint8_t *module, const uint8_t *data, size_t data_size
) {
    if (end - p < (ptrdiff_t)(4 + count * 6) || end - p > PET_DISPLAY_EFFECT_MAX_ASSET_BYTES)
        return false;
    const bool animated = version == 4;
    const unsigned sprites = p[0], theme = p[1], banks = p[2], tracks = p[3];
    if (sprites > (animated ? PET_DISPLAY_EFFECT_MAX_ASSETS : PET_KEYBOARD_VIEW_MAX_SPRITES) ||
        theme >= 8 || banks > PET_KEYBOARD_VIEW_MAX_BANKS || (!sprites && !banks) ||
        (animated ? tracks > PET_DISPLAY_EFFECT_MAX_TRACKS : tracks != 0)) return false;
    p += 4;
    for (unsigned i = 0; i < count; ++i, p += 6) {
        const unsigned sprite = p[0], track = p[1];
        const unsigned x = pet_display_effect_u16(p + 2), y = pet_display_effect_u16(p + 4);
        if (sprite > sprites || track > tracks || (!sprite && (track || x || y)) ||
            (animated && sprite && !track)) return false;
        out->rects[i].sprite = sprite;
        out->rects[i].track = track;
        out->rects[i].sprite_x = x;
        out->rects[i].sprite_y = y;
    }
    if (end - p < (ptrdiff_t)(banks * 2)) return false;
    for (unsigned i = 0; i < banks; ++i, p += 2) {
        const unsigned first = p[0], variants = p[1];
        if (first == 255 ? variants != 0 :
            (!variants || variants > 4 || first + variants - 1 > PET_KEYBOARD_VIEW_MAX_SAMPLE)) return false;
        out->banks[i] = (pet_keyboard_view_bank_t){first, variants};
    }
    unsigned total_bytes = 0;
    for (unsigned i = 0; i < sprites; ++i) {
        if (end - p < 4) return false;
        const unsigned w = p[0], h = p[1];
        unsigned bytes = pet_display_effect_u16(p + 2);
        p += 4;
        if (!w || (!animated && w > PET_KEYBOARD_VIEW_SPRITE_WIDTH) ||
            !h || h > (animated ? 64 : PET_KEYBOARD_VIEW_SPRITE_HEIGHT)) return false;
        const bool indexed = animated && !bytes;
        const uint8_t *asset = p;
        if (indexed) {
            if (!data || end - p < 6) return false;
            const size_t offset = pet_keyboard_view_u32(p), begin = (size_t)(data - module);
            bytes = pet_display_effect_u16(p + 4);
            if (offset < begin || offset - begin > data_size || bytes > data_size - (offset - begin)) return false;
            asset = module + offset;
            p += 6;
        } else {
            if (bytes > (size_t)(end - p)) return false;
            p += bytes;
        }
        if (bytes > PET_DISPLAY_EFFECT_MAX_ASSET_BYTES - total_bytes) return false;
        total_bytes += bytes;
        out->sprites[i] = (pet_display_effect_asset_t){w, h, bytes, asset, indexed};
        if (!pet_display_effect_runs(&out->sprites[i])) return false;
    }
    if (end - p < (ptrdiff_t)(14 * tracks)) return false;
    for (unsigned i = 0; i < tracks; ++i, p += 14) {
        const unsigned home = p[0], brush = p[1], attack = p[2], hold = p[3], release = p[4], spacing = p[5];
        if (!home || home > sprites || brush > sprites || attack < 20 || attack > 120 ||
            hold > 160 || release < 20 || release > 150 || attack + hold + release > 300 ||
            (brush ? spacing < 4 || spacing > 16 : spacing != 0)) return false;
        const pet_display_effect_asset_t *asset = &out->sprites[home - 1];
        const unsigned home_x = pet_display_effect_u16(p + 6), home_y = pet_display_effect_u16(p + 8);
        const unsigned anchor_x = pet_display_effect_u16(p + 10), anchor_y = pet_display_effect_u16(p + 12);
        if (asset->w > 64 || asset->h > 56 || !pet_display_effect_fit(home_x, home_y, asset) ||
            anchor_x >= PET_DISPLAY_EFFECT_WIDTH || anchor_y >= PET_DISPLAY_EFFECT_HEIGHT) return false;
        if (brush && (out->sprites[brush - 1].w > 48 || out->sprites[brush - 1].h > 48)) return false;
        out->tracks[i] = (pet_display_effect_track_t){
            home_x, home_y, anchor_x, anchor_y, home, brush, attack, hold, release, spacing};
    }
    if (p != end) return false;
    for (unsigned i = 0; i < count; ++i) {
        const pet_keyboard_view_rect_t *r = &out->rects[i];
        if (animated) {
            if (!r->highlight_asset || r->highlight_asset > sprites) return false;
            const pet_display_effect_asset_t *highlight = &out->sprites[r->highlight_asset - 1];
            if (highlight->w != r->w || highlight->h != r->h) return false;
        }
        if (r->sprite) {
            const pet_display_effect_asset_t *sprite = &out->sprites[r->sprite - 1];
            if ((animated && (sprite->w > 64 || sprite->h > 56)) ||
                !pet_display_effect_fit(r->sprite_x, r->sprite_y, sprite)) return false;
        }
    }
    out->sprite_count = sprites;
    out->bank_count = banks;
    out->theme_slot = theme;
    out->track_count = tracks;
    return true;
}

static inline bool pet_keyboard_view_parse(
    pet_keyboard_view_layout_t *out, const uint8_t *bytes, size_t size
) {
    static const uint8_t wasm_header[] = {0, 'a', 's', 'm', 1, 0, 0, 0};
    const char profile[] = PET_KEYBOARD_VIEW_PROFILE;
    *out = (pet_keyboard_view_layout_t){0};
    if (!bytes || size < sizeof wasm_header || memcmp(bytes, wasm_header, sizeof wasm_header))
        return false;

    const uint8_t *p = bytes + sizeof wasm_header;
    const uint8_t *end = bytes + size;
    const uint8_t *layout = NULL, *data = NULL;
    uint32_t layout_size = 0, data_size = 0;
    while (p < end) {
        uint8_t section = *p++;
        uint32_t section_size;
        if (!pet_keyboard_view_leb(&p, end, &section_size) || section_size > (size_t)(end - p))
            return false;
        const uint8_t *next = p + section_size;
        if (section == 0) {
            uint32_t name_size;
            if (!pet_keyboard_view_leb(&p, next, &name_size) || name_size > (size_t)(next - p))
                return false;
            if (name_size == sizeof profile - 1 && !memcmp(p, profile, name_size)) {
                if (layout) return false;
                layout = p + name_size;
                layout_size = (uint32_t)(next - layout);
            }
        } else if (section == 11) {
            if (data) return false;
            data = p;
            data_size = section_size;
        }
        p = next;
    }
    if (!layout || layout_size < 4 || !layout[0] || layout[0] > 4) return false;
    const unsigned version = layout[0], row_size = version == 1 ? 12 : 20;
    const unsigned count = layout[1];
    const unsigned ttl_ms = pet_display_effect_u16(layout + 2);
    const unsigned rows_end = 4 + row_size * count;
    if (!count || count > PET_KEYBOARD_VIEW_MAX_KEYS || layout_size < rows_end ||
        (version < 3 && layout_size != rows_end) ||
        ttl_ms < PET_KEYBOARD_VIEW_MIN_MS || ttl_ms > PET_KEYBOARD_VIEW_MAX_MS)
        return false;

    for (unsigned i = 0; i < count; ++i) {
        const uint8_t *row = layout + 4 + i * row_size;
        const unsigned usage = row[0], label_size = row[1];
        const unsigned x = pet_display_effect_u16(row + 2), y = pet_display_effect_u16(row + 4);
        const unsigned w = pet_display_effect_u16(row + 6), h = pet_display_effect_u16(row + 8);
        if (!pet_keyboard_view_usage(usage) || out->index_by_usage[usage] ||
            x >= PET_DISPLAY_EFFECT_WIDTH || y >= PET_DISPLAY_EFFECT_HEIGHT ||
            w < 3 || h < 3 || w > PET_DISPLAY_EFFECT_WIDTH - x || h > PET_DISPLAY_EFFECT_HEIGHT - y)
            return false;
        if ((layout[0] == 1 && label_size) || label_size > PET_KEYBOARD_VIEW_MAX_LABEL ||
            (label_size && (w < 6 * label_size + 3 || h < 11 ||
                           w * h > PET_KEYBOARD_VIEW_MAX_LABELED_PIXELS))) return false;
        if (version >= 2) {
            for (unsigned j = 0; j < PET_KEYBOARD_VIEW_MAX_LABEL; ++j) {
                const unsigned c = row[12 + j];
                if (j < label_size ? (c < 0x20 || c > 0x7e) : c != 0) return false;
            }
        }
        out->index_by_usage[usage] = (uint8_t)(i + 1);
        pet_keyboard_view_rect_t *rect = &out->rects[i];
        const unsigned style = pet_display_effect_u16(row + 10);
        if (version == 4 && style > PET_DISPLAY_EFFECT_MAX_ASSETS) return false;
        *rect = (pet_keyboard_view_rect_t){
            .x = x, .y = y, .w = w, .h = h, .color = version < 4 ? style : 0,
            .highlight_asset = version == 4 ? style : 0,
            .label_size = label_size,
        };
        if (label_size) memcpy(rect->label, row + 12, label_size);
    }
    if (version >= 3 && !pet_keyboard_view_effects(out, layout + rows_end, layout + layout_size,
                                                 count, version, bytes, data, data_size))
        return false;
    out->count = count;
    out->ttl_ms = ttl_ms;
    out->version = version;
    return true;
}

static inline uint32_t pet_keyboard_view_remaining(pet_keyboard_view_flash_t entry, uint32_t now_ms) {
    const uint32_t delta = entry.deadline_ms - now_ms;
    return entry.index && delta <= PET_KEYBOARD_VIEW_MAX_MS ? delta : 0;
}

static inline bool pet_keyboard_view_same_cap(
    const pet_keyboard_view_rect_t *a, const pet_keyboard_view_rect_t *b
) {
    return a->x == b->x && a->y == b->y && a->w == b->w && a->h == b->h;
}

static inline bool pet_keyboard_view_flash(
    const pet_keyboard_view_layout_t *layout, pet_keyboard_view_flash_t *active,
    unsigned usage, uint32_t now_ms
) {
    if (!layout->count || !pet_keyboard_view_usage(usage)) return false;
    const uint8_t index = layout->index_by_usage[usage];
    if (!index) return false;
    unsigned replace = 0;
    uint32_t shortest = UINT32_MAX;
    for (unsigned i = 0; i < PET_KEYBOARD_VIEW_MAX_ACTIVE; ++i) {
        const unsigned prior = active[i].index;
        if (prior && prior <= layout->count &&
            pet_keyboard_view_same_cap(&layout->rects[prior - 1], &layout->rects[index - 1])) {
            replace = i;
            break;
        }
        const uint32_t remaining = pet_keyboard_view_remaining(active[i], now_ms);
        if (remaining < shortest) {
            replace = i;
            shortest = remaining;
        }
    }
    active[replace] = (pet_keyboard_view_flash_t){now_ms + layout->ttl_ms, index};
    return true;
}

static inline unsigned pet_keyboard_view_snapshot(
    const pet_keyboard_view_layout_t *layout, pet_keyboard_view_flash_t *active,
    uint32_t now_ms, pet_keyboard_view_rect_t *out
) {
    unsigned count = 0;
    for (unsigned i = 0; i < PET_KEYBOARD_VIEW_MAX_ACTIVE; ++i) {
        pet_keyboard_view_flash_t entry = active[i];
        if (entry.index && entry.index <= layout->count && pet_keyboard_view_remaining(entry, now_ms))
            out[count++] = layout->rects[entry.index - 1];
        else
            active[i] = (pet_keyboard_view_flash_t){0};
    }
    return count;
}

static inline uint16_t pet_keyboard_view_label_color(uint16_t color) {
    /* Approximate perceived luminance with a bound on both RGB565 endpoints. */
    const unsigned r = (color >> 11) * 2, g = (color >> 5) & 63, b = (color & 31) * 2;
    return 3 * r + 6 * g + b > 300 ? 0x0000 : 0xffff;
}

/* Write directly to the portrait LCD backbuffer after its landscape rotation.
 * No keyboard visuals ever enter the guest or the logical screenshot buffer. */
static inline void pet_keyboard_view_paint_portrait(
    uint16_t *panel, const pet_keyboard_view_rect_t *rects, unsigned count,
    const uint8_t *(*glyph_for)(char)
) {
    for (unsigned i = 0; i < count; ++i) {
        const pet_keyboard_view_rect_t rect = rects[i];
        const unsigned left = PET_DISPLAY_EFFECT_HEIGHT - rect.y - rect.h;
        const unsigned right = PET_DISPLAY_EFFECT_HEIGHT - rect.y;
        const unsigned edge = rect.w >= 5 && rect.h >= 5 ? 2 : 1;
        for (unsigned y = 0; y < rect.w; ++y) {
            uint16_t *row = panel + (rect.x + y) * PET_DISPLAY_EFFECT_HEIGHT;
            unsigned margin = rect.label_size || y < edge || y >= rect.w - edge
                ? right - left : edge;
            for (unsigned j = 0; j < margin; ++j) row[left + j] = rect.color;
            if (margin == edge)
                for (unsigned j = 0; j < edge; ++j) row[right - 1 - j] = rect.color;
        }
        if (rect.label_size) {
            const unsigned x = rect.x + (rect.w - (6 * rect.label_size - 1)) / 2;
            const unsigned y = rect.y + (rect.h - 7) / 2;
            const uint16_t color = pet_keyboard_view_label_color(rect.color);
            for (unsigned ch = 0; ch < rect.label_size; ++ch) {
                const uint8_t *glyph = glyph_for(rect.label[ch]);
                for (unsigned col = 0; col < 5; ++col) {
                    uint16_t *row = panel + (x + ch * 6 + col) * PET_DISPLAY_EFFECT_HEIGHT;
                    for (unsigned bit = 0; bit < 7; ++bit)
                        if (glyph[col] & (1 << bit))
                            row[PET_DISPLAY_EFFECT_HEIGHT - 1 - y - bit] = color;
                }
            }
        }
    }
}


/* Translate an authored trigger into neutral playback commands. The display
 * player receives only asset placements and track targets. */
static inline pet_display_effect_pose_t pet_keyboard_view_highlight(const pet_keyboard_view_rect_t *row) {
    return (pet_display_effect_pose_t){row->x, row->y, row->highlight_asset};
}

static inline void pet_keyboard_view_retarget(
    const pet_keyboard_view_layout_t *layout, pet_display_effect_motion_t *motion,
    unsigned usage, uint32_t now_ms
) {
    const pet_keyboard_view_rect_t *row = &layout->rects[layout->index_by_usage[usage] - 1];
    if (!row->track) return;
    const unsigned track = row->track - 1;
    const pet_display_effect_pose_t target = {row->sprite_x, row->sprite_y, row->sprite};
    pet_display_effect_retarget(&layout->tracks[track], &motion[track], target, now_ms);
}
