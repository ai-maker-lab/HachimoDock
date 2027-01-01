#include "hachi_runtime.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#if HACHI_STACK_ENABLED && defined(ESP_PLATFORM)
#include "esp_heap_caps.h"
#include "esp_timer.h"
#include <stdatomic.h>
static atomic_uint world_us[3];

uint32_t pet_world_tick_us(void) {
    return (uint32_t)esp_timer_get_time();
}

bool hachi_world_last_us(uint32_t timing[3]) {
    for (size_t i = 0; i < 3; ++i) timing[i] = atomic_load_explicit(&world_us[i], memory_order_relaxed);
    return timing[0] != 0;
}

void *pet_stack_alloc(size_t size, size_t alignment) {
    const uint32_t caps = MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT;
    return alignment <= sizeof(void *) ? heap_caps_malloc(size, caps) :
        heap_caps_aligned_alloc(alignment, size, caps);
}

void pet_stack_free(void *pointer) {
    heap_caps_free(pointer);
}
#endif

#if !defined(ESP_PLATFORM) || (defined(PET_P4_COMPONENT_NETWORK) && PET_P4_COMPONENT_NETWORK)
#define HACHI_NETWORK_ENABLED 1
#else
#define HACHI_NETWORK_ENABLED 0
#endif

static bool read_u32(const uint8_t **position, const uint8_t *end, uint32_t *value) {
    *value = 0;
    for (unsigned shift = 0; shift <= 28 && *position < end; shift += 7) {
        unsigned byte = *(*position)++;
        if (shift == 28 && byte > 15) return false;
        *value |= (byte & 127) << shift;
        if (!(byte & 128)) return true;
    }
    return false;
}

static const uint8_t *read_name(const uint8_t **p, const uint8_t *end, uint32_t *length) {
    if (!read_u32(p, end, length) || *length > (size_t)(end - *p)) return NULL;
    const uint8_t *name = *p;
    *p += *length;
    return name;
}

static bool module_profiles(const uint8_t *bytes, size_t size, bool *native_canvas,
    bool *host_services, bool *audio, bool *network, bool *frame_continuation, bool *sprite_stack, bool *terrain, bool *world, bool *half_resolution_world, bool *scene, bool *credentials, uint8_t *desktop, bool *data_rows) {
    static const uint8_t header[] = {0, 'a', 's', 'm', 1, 0, 0, 0};
    if (size < sizeof(header) || size > HACHI_MAX_MODULE ||
        memcmp(bytes, header, sizeof(header)) != 0) return false;
    const uint8_t *p = bytes + sizeof(header);
    const uint8_t *end = bytes + size;
    uint8_t input = 0;
    bool has_memory = false, has_imports = false, continuation = false, stack = false, field = false, canvas = false;
    bool half_resolution = false, expanded_scene = false;
    unsigned imports_seen = 0;
    bool saw_data = false;
    static const char *const names[] = {
        "canvas640", "text", "rect", "blit", "sprite", "tone", "load", "save", "media_cmd",
        "clock_read", "uv_read", "random_u32",
        "sample",
        "credential_write", "credential_read", "credential_erase",
#if HACHI_NETWORK_ENABLED
        "service_submit", "service_poll", "service_read", "service_release",
#endif
        "data_read",
#if HACHI_STACK_ENABLED
        "stack_draw", "terrain_draw", "world_draw", "scene_draw",
#endif
    };
    while (p < end) {
        unsigned id = *p++;
        uint32_t length;
        if (!read_u32(&p, end, &length) || length > (size_t)(end - p) || id == 8)
            return false;
        const uint8_t *section_end = p + length;
        if (id == 0) {
            const uint8_t *name = read_name(&p, section_end, &length);
            if (!name) return false;
            if (length == sizeof("hachi-input-v1") - 1 &&
                !memcmp(name, "hachi-input-v1", length)) {
                if (input || section_end - p != 1 || !*p || *p > 3) return false;
                input = *p;
            }
            if (length == sizeof(HACHI_FRAME_CONTINUATION_PROFILE) - 1 &&
                memcmp(name, HACHI_FRAME_CONTINUATION_PROFILE, length) == 0) {
                if (continuation || p != section_end) return false;
                continuation = true;
            }
#if HACHI_STACK_ENABLED
            if (length == sizeof(HACHI_WORLD_160_PROFILE) - 1 &&
                memcmp(name, HACHI_WORLD_160_PROFILE, length) == 0) {
                if (half_resolution || p != section_end) return false;
                half_resolution = true;
            }
#endif
        }
        if (id == 2) {
            uint32_t count;
            if (has_imports || !read_u32(&p, section_end, &count) || count > sizeof(names) / sizeof(names[0])) return false;
            has_imports = true;
            for (uint32_t i = 0; i < count; ++i) {
                uint32_t length, type;
                const uint8_t *name = read_name(&p, section_end, &length);
                if (!name || length != 5 || memcmp(name, "hachi", 5)) return false;
                name = read_name(&p, section_end, &length);
                if (!name) return false;
                bool allowed = false;
                for (unsigned j = 0; j < sizeof(names) / sizeof(names[0]); ++j) {
                    if (j==12 && !HACHI_AUDIO_ENABLED) continue;
                    if (length != strlen(names[j]) || memcmp(name, names[j], length)) continue;
                    if (imports_seen & (1u << j)) return false;
                    imports_seen |= 1u << j;
                    if (!strcmp(names[j], "data_read")) saw_data = true;
#if HACHI_STACK_ENABLED
                    if (j == sizeof(names) / sizeof(names[0]) - 4) stack = true;
                    if (j == sizeof(names) / sizeof(names[0]) - 3) field = true;
                    if (j == sizeof(names) / sizeof(names[0]) - 2) canvas = true;
                    if (j == sizeof(names) / sizeof(names[0]) - 1) expanded_scene = true;
#endif
                    allowed = true;
                    break;
                }
                if (!allowed || p == section_end || *p++ != 0 ||
                    !read_u32(&p, section_end, &type)) return false;
            }
            if (p != section_end) return false;
        }
        if (id == 5) {
            uint32_t count, flags, initial, maximum;
            if (has_memory || !read_u32(&p, section_end, &count) || count != 1 ||
                !read_u32(&p, section_end, &flags) || flags != 1 ||
                !read_u32(&p, section_end, &initial) ||
                (initial != 2 && initial != HACHI_MAX_MEMORY_PAGES) ||
                !read_u32(&p, section_end, &maximum) || maximum != initial ||
                p != section_end) return false;
            has_memory = true;
        }
        p = section_end;
    }
    bool native = (imports_seen & 1u) != 0;
    bool has_audio = (imports_seen & (1u << 12)) != 0;
    if (!has_memory || !native || (half_resolution && !canvas)) return false;
    if (native_canvas) *native_canvas = native;
    if (credentials) *credentials = ((imports_seen >> 13) & 7u) != 0;
    if (host_services) *host_services = ((imports_seen >> 9) & 7u) != 0;
    if (audio) *audio = has_audio;
    if (network) *network = HACHI_NETWORK_ENABLED && ((imports_seen >> 16) & 15u) != 0;
    if (desktop) *desktop = input;
    if (frame_continuation) *frame_continuation = continuation;
    if (sprite_stack) *sprite_stack = stack;
    if (terrain) *terrain = field;
    if (world) *world = canvas;
    if (scene) *scene = expanded_scene;
    if (half_resolution_world) *half_resolution_world = half_resolution;
    if (data_rows) *data_rows = saw_data;
    return true;
}

bool hachi_module_host_profile(const uint8_t *bytes,size_t size,bool *native,bool *host,bool *audio){return module_profiles(bytes,size,native,host,audio,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL, NULL, NULL);}
bool hachi_module_network_profile(const uint8_t *bytes,size_t size,bool *network){return module_profiles(bytes,size,NULL,NULL,NULL,network,NULL,NULL,NULL,NULL,NULL,NULL,NULL, NULL, NULL);}
bool hachi_module_credentials_profile(const uint8_t *module, size_t size, bool *uses) {
    return module_profiles(module, size, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, uses, NULL, NULL);
}
bool hachi_module_data_profile(const uint8_t *bytes, size_t size, bool *uses) {
    return module_profiles(bytes, size, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, uses);
}
bool hachi_module_stack_profile(const uint8_t *bytes, size_t size, bool *stack, bool *terrain, bool *world, bool *scene) {
    return module_profiles(bytes, size, NULL, NULL, NULL, NULL, NULL, stack, terrain, world, NULL, scene, NULL, NULL, NULL);
}
bool hachi_module_profile(const uint8_t *bytes, size_t size, bool *native_canvas) {
    return hachi_module_host_profile(bytes, size, native_canvas, NULL, NULL);
}

bool hachi_valid_profile(const uint8_t *bytes, size_t size) {
    return hachi_module_profile(bytes, size, NULL);
}

typedef struct { int left, top, right, bottom; } region_t;

static void clear_screen(hachi_runtime_t *rt) {
    memset(rt->screen, 0, (size_t)rt->width * rt->height * sizeof(*rt->screen));
}

static bool region(hachi_runtime_t *rt, wasm_exec_env_t env, int x, int y,
                   int w, int h, region_t *box) {
    if (rt->inbox_callback) return false;
    if (++rt->operations > 128) {
        wasm_runtime_set_exception(wasm_runtime_get_module_inst(env), "drawing operation limit");
        return false;
    }
    if (w < 1 || h < 1 || w > rt->width || h > rt->height ||
        x < -rt->width || x >= rt->width || y < -rt->height || y >= rt->height)
        return false;
    *box = (region_t){x < 0 ? 0 : x, y < 0 ? 0 : y,
                      x + w > rt->width ? rt->width : x + w,
                      y + h > rt->height ? rt->height : y + h};
    if (box->right <= box->left || box->bottom <= box->top) return false;
    const unsigned area = (unsigned)((box->right - box->left) * (box->bottom - box->top));
    rt->area += area;
    if (rt->area > (unsigned)(rt->width * rt->height) * 4u) {
        wasm_runtime_set_exception(wasm_runtime_get_module_inst(env), "drawing area limit");
        return false;
    }
    // Continuations that do not draw leave the displayed frame intact.
    if (rt->frame_continuation && rt->drawing_frame && rt->area == area)
        clear_screen(rt);
    return true;
}

static void rect(wasm_exec_env_t env, int32_t x, int32_t y,
                 int32_t w, int32_t h, int32_t rgb) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    region_t box;
    if (!region(rt, env, x, y, w, h, &box)) return;
    unsigned color = (unsigned)rgb;
    uint16_t pixel = (uint16_t)(((color >> 8) & 0xf800) | ((color >> 5) & 0x7e0) |
                                ((color >> 3) & 0x1f));
    for (int row = box.top; row < box.bottom; ++row) {
        for (int column = box.left; column < box.right; ++column)
            rt->screen[row * rt->width + column] = pixel;
    }
}

#if HACHI_STACK_ENABLED
_Static_assert(sizeof(hachi_stack_scene_t) == 48, "Sprite Stack wire layout");
_Static_assert(sizeof(hachi_stack_instance_t) == 60, "Sprite Stack instance wire layout");
_Static_assert(sizeof(hachi_terrain_scene_t) == 56, "Terrain wire layout");
_Static_assert(sizeof(hachi_world_scene_t) == 64, "World wire layout");
_Static_assert(sizeof(hachi_scene_t) == 124, "Scene wire layout");
_Static_assert(sizeof(hachi_billboard_t) == 24, "Billboard wire layout");

static const void *stack_memory(wasm_module_inst_t module, uint32_t offset, uint32_t length) {
    return wasm_runtime_validate_app_addr(module, offset, length) ?
        wasm_runtime_addr_app_to_native(module, offset) : NULL;
}

static bool read_objects(wasm_module_inst_t module, uint32_t offset, uint32_t count,
                         uint32_t limit, hachi_stack_object_t *objects) {
    if (count > limit) return false;
    if (!count) return true;
    const uint8_t *wire = stack_memory(module, offset, count * sizeof(hachi_stack_instance_t));
    if (!wire) return false;
    for (uint32_t i = 0; i < count; ++i) {
        hachi_stack_instance_t item;
        memcpy(&item, wire + i * sizeof(item), sizeof(item));
        if (!item.model_bytes || item.model_bytes > HACHI_STACK_MODEL_BYTES) return false;
        const uint8_t *model = stack_memory(module, item.model, item.model_bytes);
        if (!model) return false;
        objects[i].model = model;
        objects[i].model_bytes = item.model_bytes;
        memcpy(objects[i].origin_q8, item.origin_q8, sizeof(item.origin_q8));
        memcpy(objects[i].axes_q8, item.axes_q8, sizeof(item.axes_q8));
        objects[i].scale_q8 = item.scale_q8;
    }
    return true;
}

static int32_t stack_draw(wasm_exec_env_t env, uint32_t offset) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (!rt->drawing_frame || rt->width != HACHI_NATIVE_W || rt->stack_drawn) return -2;
    rt->stack_drawn = true;

    wasm_module_inst_t module = wasm_runtime_get_module_inst(env);
    const void *wire = stack_memory(module, offset, sizeof(hachi_stack_scene_t));
    if (!wire) return -1;
    hachi_stack_scene_t scene;
    memcpy(&scene, wire, sizeof(scene));
    if (!scene.count || scene.count > HACHI_STACK_OBJECTS ||
        !scene.pixel_scale || scene.pixel_scale > 4 || !scene.width || !scene.height ||
        scene.width > HACHI_NATIVE_W / scene.pixel_scale || scene.height > HACHI_NATIVE_H / scene.pixel_scale) return -1;

    hachi_stack_object_t objects[HACHI_STACK_OBJECTS];
    if (!read_objects(module, scene.instances, scene.count, HACHI_STACK_OBJECTS, objects)) return -1;
    if (!rt->stack_context) rt->stack_context = pet_stack_create();
    if (!rt->stack_context) return -3;
    region_t box;
    if (!region(rt, env, scene.x, scene.y, scene.width * scene.pixel_scale,
                scene.height * scene.pixel_scale, &box)) return -1;
    return pet_stack_render(rt->stack_context, &scene, objects, rt->screen, rt->width, rt->height);
}
static int32_t terrain_draw(wasm_exec_env_t env, uint32_t offset) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (!rt->drawing_frame || rt->width != HACHI_NATIVE_W || rt->terrain_drawn) return -2;
    rt->terrain_drawn = true;
    wasm_module_inst_t module = wasm_runtime_get_module_inst(env);
    const void *wire = stack_memory(module, offset, sizeof(hachi_terrain_scene_t));
    if (!wire) return -1;
    hachi_terrain_scene_t scene;
    memcpy(&scene, wire, sizeof(scene));
    const uint8_t *planes = stack_memory(module, scene.planes, HACHI_TERRAIN_BYTES);
    const uint8_t *palette = stack_memory(module, scene.palette, HACHI_TERRAIN_COLORS * 3);
    if (!planes || !palette) return -1;
    if (!rt->terrain_context) rt->terrain_context = pet_terrain_create_native();
    if (!rt->terrain_context) return -3;
    region_t box;
    if (!region(rt, env, 0, 0, HACHI_NATIVE_W, HACHI_NATIVE_H, &box)) return -1;
    return pet_terrain_render(rt->terrain_context, &scene, planes, palette, rt->screen);
}

static int32_t world_draw(wasm_exec_env_t env, uint32_t offset) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (!rt->drawing_frame || rt->width != HACHI_NATIVE_W || rt->stack_drawn || rt->terrain_drawn)
        return -2;
    rt->stack_drawn = rt->terrain_drawn = true;
    wasm_module_inst_t module = wasm_runtime_get_module_inst(env);
    const void *wire = stack_memory(module, offset, sizeof(hachi_world_scene_t));
    if (!wire) return -1;
    hachi_world_scene_t scene;
    memcpy(&scene, wire, sizeof(scene));
    const uint8_t *planes = stack_memory(module, scene.terrain.planes, HACHI_TERRAIN_BYTES);
    const uint8_t *palette = stack_memory(module, scene.terrain.palette, HACHI_TERRAIN_COLORS * 3);
    hachi_stack_object_t objects[HACHI_STACK_OBJECTS];
    if (!planes || !palette || !read_objects(module, scene.instances, scene.count, HACHI_STACK_OBJECTS, objects)) return -1;
    if (!rt->terrain_context) rt->terrain_context = pet_terrain_create_native();
    if (!rt->terrain_context) return -3;
    region_t box;
    if (!region(rt, env, 0, 0, HACHI_NATIVE_W, HACHI_NATIVE_H, &box)) return -1;
    uint32_t timing[3];
    int result = pet_world_render(rt->terrain_context, &scene.terrain, planes, palette,
                                  objects, scene.count, rt->screen, timing);
#if defined(ESP_PLATFORM)
    if (result == 0) {
        for (size_t i = 0; i < 3; ++i) atomic_store_explicit(&world_us[i], timing[i], memory_order_relaxed);
    }
#endif
    return result;
}

static int32_t scene_draw(wasm_exec_env_t env, uint32_t offset, uint32_t width, uint32_t height) {
    if (!((width == 160 && height == 120) || (width == 240 && height == 180) ||
          (width == 320 && height == 240) || (width == HACHI_NATIVE_W && height == HACHI_NATIVE_H))) return -1;
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (!rt->drawing_frame || rt->width != HACHI_NATIVE_W || rt->stack_drawn || rt->terrain_drawn)
        return -2;
    rt->stack_drawn = rt->terrain_drawn = true;
    wasm_module_inst_t module = wasm_runtime_get_module_inst(env);
    const void *wire = stack_memory(module, offset, sizeof(hachi_scene_t));
    if (!wire) return -1;
    hachi_scene_t scene;
    memcpy(&scene, wire, sizeof(scene));
    if (scene.mode > HACHI_SCENE_SPACE || scene.art_count > HACHI_SCENE_MAX_ART ||
        scene.billboard_count > HACHI_SCENE_MAX_BILLBOARDS) return -1;

    hachi_scene_assets_t assets = {0};
    if (scene.mode == HACHI_SCENE_HEIGHT_FIELD) {
        assets.planes = stack_memory(module, scene.terrain.planes, HACHI_TERRAIN_BYTES);
        assets.terrain_palette = stack_memory(module, scene.terrain.palette, HACHI_TERRAIN_COLORS * 3);
        if (!assets.planes || !assets.terrain_palette) return -1;
    } else if (scene.mode == HACHI_SCENE_WALLS) {
        if (!scene.map_width || scene.map_width > 32 || !scene.map_height || scene.map_height > 32) return -1;
        assets.map = stack_memory(module, scene.map, scene.map_width * scene.map_height);
        if (!assets.map) return -1;
    }
    assets.palette = stack_memory(module, scene.palette, 16 * 4);
    if (!assets.palette) return -1;
    if (scene.art_count) {
        assets.art = stack_memory(module, scene.art, scene.art_count * 16 * 16);
        if (!assets.art) return -1;
    }
    hachi_billboard_t billboards[HACHI_SCENE_MAX_BILLBOARDS];
    if (scene.billboard_count) {
        uint32_t size = scene.billboard_count * sizeof(*billboards);
        wire = stack_memory(module, scene.billboards, size);
        if (!wire) return -1;
        memcpy(billboards, wire, size);
        assets.billboards = billboards;
    }
    hachi_stack_object_t objects[HACHI_SCENE_MAX_STACKS];
    if (!read_objects(module, scene.instances, scene.count, HACHI_SCENE_MAX_STACKS, objects)) return -1;
    if (!rt->terrain_context) rt->terrain_context = pet_terrain_create_native();
    if (!rt->terrain_context) return -3;
    region_t box;
    if (!region(rt, env, 0, 0, HACHI_NATIVE_W, HACHI_NATIVE_H, &box)) return -1;
    uint32_t timing[3];
    int result = pet_scene_render(rt->terrain_context, &scene, &assets, objects, rt->screen, timing, width);
#if defined(ESP_PLATFORM)
    if (result == 0) {
        for (size_t i = 0; i < 3; ++i) atomic_store_explicit(&world_us[i], timing[i], memory_order_relaxed);
    }
#endif
    return result;
}
#endif

static void blit(wasm_exec_env_t env, int32_t x, int32_t y,
                 int32_t w, int32_t h, uint32_t offset) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    region_t box;
    if (!region(rt, env, x, y, w, h, &box)) return;
    wasm_module_inst_t inst = wasm_runtime_get_module_inst(env);
    if (!wasm_runtime_validate_app_addr(inst, offset, (uint32_t)(w * h * 2))) return;
    const uint8_t *pixels = wasm_runtime_addr_app_to_native(inst, offset);
    for (int row = box.top; row < box.bottom; ++row) {
        for (int col = box.left; col < box.right; ++col) {
            const uint8_t *pixel = pixels + ((row - y) * w + col - x) * 2;
            rt->screen[row * rt->width + col] = pixel[0] | ((uint16_t)pixel[1] << 8);
        }
    }
}

/* Encoded zero repeats the preceding row. Index zero is transparent. */
static const char *decode_sprite(const uint8_t *start, size_t bytes, int w, int h,
                                 hachi_runtime_t *rt, const region_t *box, int x, int y) {
    if (!bytes || bytes > HACHI_MAX_SPRITE || w < 1 || w > HACHI_NATIVE_W
        || h < 1 || h > HACHI_NATIVE_H) return "invalid sprite dimensions or byte count";
    unsigned colors = start[0];
    if (!colors || bytes < 1 + 2 * colors) return "invalid sprite palette";
    const uint8_t *p = start + 1 + 2 * colors, *end = start + bytes;
    uint16_t palette[256];
    for (unsigned i = 1; rt && i <= colors; ++i)
        palette[i] = (uint16_t)(start[2 * i - 1] | (start[2 * i] << 8));
    uint8_t previous[HACHI_NATIVE_W] = {0};
    int row = y, column = x, remaining = w * h;
    while (p < end && remaining) {
        unsigned code = *p++;
        int count = (code & 127) + 1;
        bool literal = code < 128;
        if (count > remaining || end - p < (literal ? count : 1)) return "invalid sprite run length";
        for (int i = 0; i < count; ++i) {
            unsigned encoded = p[literal ? i : 0];
            if (encoded > colors + 1) return "invalid sprite palette index";
            unsigned index = encoded ? encoded - 1 : previous[column - x];
            previous[column - x] = (uint8_t)index;
            if (rt && index && row >= box->top && row < box->bottom
                && column >= box->left && column < box->right)
                rt->screen[row * rt->width + column] = palette[index];
            if (++column == x + w) {
                column = x;
                ++row;
            }
        }
        p += literal ? count : 1;
        remaining -= count;
    }
    return remaining || p != end ? "invalid sprite pixel or byte count" : NULL;
}

const char *hachi_sprite_error(const uint8_t *bytes, size_t size, int width, int height) {
    return decode_sprite(bytes, size, width, height, NULL, NULL, 0, 0);
}

static void sprite(wasm_exec_env_t env, int32_t x, int32_t y,
                   int32_t w, int32_t h, uint32_t offset, uint32_t bytes) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    region_t box;
    if (!region(rt, env, x, y, w, h, &box)) return;
    wasm_module_inst_t inst = wasm_runtime_get_module_inst(env);
    if (!bytes || bytes > HACHI_MAX_SPRITE || !wasm_runtime_validate_app_addr(inst, offset, bytes)) {
        wasm_runtime_set_exception(inst, "invalid sprite address or byte count");
        return;
    }
    const char *error = decode_sprite(wasm_runtime_addr_app_to_native(inst, offset),
                                      bytes, w, h, rt, &box, x, y);
    if (error) wasm_runtime_set_exception(inst, error);
}

static void canvas640(wasm_exec_env_t env) { (void)env; }

/* Decode only scalar UTF-8 and single-line printable text. Count the actual glyph budget. */
static unsigned text_length(const uint8_t *bytes, unsigned length) {
    unsigned glyphs = 0;
    for (unsigned i = 0; i < length; ++glyphs) {
        unsigned lead = bytes[i++];
        if (lead < 0x80) {
            if (lead < 0x20 || lead == 0x7f) return 0;
            continue;
        }
        unsigned extra = lead < 0xe0 ? 1 : lead < 0xf0 ? 2 : 3;
        if (lead < 0xc2 || lead > 0xf4 || extra > length - i) return 0;
        unsigned cp = lead & (0x7f >> (extra + 1));
        for (unsigned j = 0; j < extra; ++j) {
            unsigned tail = bytes[i++];
            if ((tail & 0xc0) != 0x80) return 0;
            cp = (cp << 6) | (tail & 63);
        }
        if (cp < (extra == 1 ? 0x80u : extra == 2 ? 0x800u : 0x10000u) ||
            (cp >= 0xd800 && cp <= 0xdfff) || cp > 0x10ffff) return 0;
    }
    return glyphs;
}

static void text(wasm_exec_env_t env, int32_t x, int32_t y, int32_t px,
                 int32_t rgb, uint32_t address, uint32_t length) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    wasm_module_inst_t inst = wasm_runtime_get_module_inst(env);
    if (!rt->drawing_frame || px < 12 || px > 48 ||
        x < 0 || x >= HACHI_NATIVE_W || y < 0 || y >= HACHI_NATIVE_H ||
        !length || length > HACHI_TEXT_BYTES ||
        !wasm_runtime_validate_app_addr(inst, address, length)) goto invalid;
    const uint8_t *source = wasm_runtime_addr_app_to_native(inst, address);
    unsigned glyphs = text_length(source, length);
    if (!glyphs) goto invalid;
    unsigned work = glyphs * (unsigned)(px * px);
    if (rt->text.count >= HACHI_TEXT_LIMIT || work > HACHI_TEXT_WORK - rt->text_work) goto invalid;
    rt->text_work += work;
    hachi_text_t *item = &rt->text.items[rt->text.count++];
    item->x = (uint16_t)x;
    item->y = (uint16_t)y;
    item->px = (uint16_t)px;
    unsigned color = (unsigned)rgb;
    item->color = (uint16_t)(((color >> 8) & 0xf800) | ((color >> 5) & 0x7e0) | ((color >> 3) & 31));
    memcpy(item->utf8, source, length);
    item->utf8[length] = 0;
    return;
invalid:
    wasm_runtime_set_exception(inst, "invalid text or text budget exceeded");
}

static void tone(wasm_exec_env_t env, int32_t hz, int32_t ms, int32_t volume) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (hz < 40 || hz > 8000 || ms < 1 || ms > 2000 || volume < 0 || volume > 100) return;
    if (rt->tone_count >= 8) {
        wasm_runtime_set_exception(wasm_runtime_get_module_inst(env), "audio event limit");
        return;
    }
    rt->tones[rt->tone_count++] = (hachi_tone_t){hz, ms, volume};
}

#if HACHI_AUDIO_ENABLED
static void sample(wasm_exec_env_t env, int32_t index) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    bool music = index >= HACHI_MUSIC_FIRST;
    int *request = music ? &rt->music_index : &rt->sample_index;
    if (!rt->sample_event || *request != HACHI_SAMPLE_NONE ||
        index < HACHI_SAMPLE_STOP || index > HACHI_MUSIC_STOP) {
        wasm_runtime_set_exception(wasm_runtime_get_module_inst(env), "invalid sample call");
        return;
    }
    *request = music ? (index == HACHI_MUSIC_STOP ? HACHI_SAMPLE_STOP : index - HACHI_MUSIC_FIRST) : index;
}
#endif

static int32_t load(wasm_exec_env_t env, int32_t slot, int32_t fallback) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (slot < 0 || slot >= 8 || !(rt->saves->present & (1u << slot))) return fallback;
    return rt->saves->values[slot];
}

static void save(wasm_exec_env_t env, int32_t slot, int32_t value) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (slot < 0 || slot >= 8) return;
    if (++rt->writes > 8) {
        wasm_runtime_set_exception(wasm_runtime_get_module_inst(env), "save write limit");
        return;
    }
    rt->saves->values[slot] = value;
    rt->saves->present |= 1u << slot;
}

static void media_cmd(wasm_exec_env_t env, int32_t command) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (rt->media_allowed && command >= 1 && command <= 7) rt->media_command = command;
}

static int32_t read_snapshot(wasm_exec_env_t env, int kind, uint32_t offset) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    wasm_module_inst_t inst = wasm_runtime_get_module_inst(env);
    hachi_snapshot_t snapshot = {0};
    _Static_assert(sizeof(snapshot) == 16, "WASM host snapshot layout");
    if (!rt->drawing_frame || !wasm_runtime_validate_app_addr(inst, offset, sizeof(snapshot))) {
        wasm_runtime_set_exception(inst, "invalid host snapshot call");
        return HACHI_HOST_UNAVAILABLE;
    }
    int status = rt->host_read && kind >= HACHI_HOST_LOCAL && kind <= HACHI_HOST_WEATHER
        ? rt->host_read(kind, &snapshot) : HACHI_HOST_UNAVAILABLE;
    memcpy(wasm_runtime_addr_app_to_native(inst, offset), &snapshot, sizeof(snapshot));
    return status;
}

static int32_t clock_read(wasm_exec_env_t env, int32_t kind, uint32_t offset) {
    return read_snapshot(env, kind == HACHI_HOST_LOCAL || kind == HACHI_HOST_MONOTONIC || kind == HACHI_HOST_AGENT_USAGE || kind == HACHI_HOST_WEATHER ? kind : -1,
                         offset);
}

static int32_t uv_read(wasm_exec_env_t env, uint32_t offset) {
    return read_snapshot(env, HACHI_HOST_UV, offset);
}

static uint32_t random_u32(wasm_exec_env_t env) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    return rt->host_random ? rt->host_random() : 0;
}

static bool guest_range(wasm_exec_env_t env, uint32_t offset, uint32_t size) {
    if (!size) return false;
    wasm_module_inst_t instance = wasm_runtime_get_module_inst(env);
    if (wasm_runtime_validate_app_addr(instance, offset, size)) return true;
    /* Let the guest handle the ABI error for an invalid buffer. */
    wasm_runtime_clear_exception(instance);
    return false;
}

static int32_t data_read(wasm_exec_env_t env, uint32_t index, uint32_t offset) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (!rt->data_read || !rt->data_bytes) return -1;
    if (!guest_range(env, offset, rt->data_bytes)) return -3;
    return rt->data_read(rt->data_context, index,
                         wasm_runtime_addr_app_to_native(rt->instance, offset), rt->data_bytes);
}

#if HACHI_NETWORK_ENABLED
static int32_t service_submit(wasm_exec_env_t env,uint32_t offset,uint32_t n){
 hachi_runtime_t *rt=wasm_runtime_get_user_data(env);if(n>8192||!guest_range(env,offset,n)||++rt->service_calls>8)return -3;
 return rt->service?rt->service(rt->service_context,1,wasm_runtime_addr_app_to_native(rt->instance,offset),n,NULL,0):-1;
}
static int32_t service_poll(wasm_exec_env_t env,uint32_t offset,uint32_t n){
 hachi_runtime_t *rt=wasm_runtime_get_user_data(env);if(n>512||!guest_range(env,offset,n)||++rt->service_calls>8)return -3;
 return rt->service?rt->service(rt->service_context,2,NULL,0,wasm_runtime_addr_app_to_native(rt->instance,offset),n):-1;
}
static int32_t service_read(wasm_exec_env_t env,uint32_t handle,uint32_t at,uint32_t offset,uint32_t n){
 hachi_runtime_t *rt=wasm_runtime_get_user_data(env);if(n>4096||!guest_range(env,offset,n)||++rt->service_calls>8)return -3;
 uint32_t input[2]={handle,at};return rt->service?rt->service(rt->service_context,3,input,sizeof input,wasm_runtime_addr_app_to_native(rt->instance,offset),n):-1;
}
static int32_t service_release(wasm_exec_env_t env,uint32_t handle){hachi_runtime_t *rt=wasm_runtime_get_user_data(env);if(++rt->service_calls>8)return -3;return rt->service?rt->service(rt->service_context,4,&handle,sizeof handle,NULL,0):-1;}

#endif

/* Install checks and desktop previews get private scratch slots on first write. */
struct hachi_preview_vault {
    uint16_t lengths[HACHI_CREDENTIAL_SLOTS];
    uint8_t bytes[HACHI_CREDENTIAL_SLOTS][HACHI_CREDENTIAL_BYTES];
};

static void clear_bytes(void *buffer, size_t size) {
    volatile uint8_t *p = buffer;
    while (size--) *p++ = 0;
}

static int preview_credential(hachi_runtime_t *rt, hachi_credential_op_t op, unsigned slot,
                              void *buffer, size_t size) {
    struct hachi_preview_vault *v = rt->preview_vault;
    if (op == HACHI_CREDENTIAL_WRITE && !v) {
        v = rt->preview_vault = calloc(1, sizeof(*v));
        if (!v) return -3;
    }
    if (op == HACHI_CREDENTIAL_READ) {
        if (!v || !v->lengths[slot]) return -1;
        if (size < v->lengths[slot]) return -2;
        memcpy(buffer, v->bytes[slot], v->lengths[slot]);
        return v->lengths[slot];
    }
    if (v) {
        clear_bytes(v->bytes[slot], v->lengths[slot]);
        if (op == HACHI_CREDENTIAL_WRITE) memcpy(v->bytes[slot], buffer, size);
        v->lengths[slot] = (uint16_t)size;
    }
    return 0;
}

static int32_t credential_call(wasm_exec_env_t env, hachi_credential_op_t op, uint32_t slot,
                               uint32_t offset, uint32_t size) {
    hachi_runtime_t *rt = wasm_runtime_get_user_data(env);
    if (rt->credential_calls >= HACHI_CREDENTIAL_CALLS) return -3;
    ++rt->credential_calls;
    if (slot >= HACHI_CREDENTIAL_SLOTS) return -2;
    void *buffer = NULL;
    if (op != HACHI_CREDENTIAL_ERASE) {
        if (size > HACHI_CREDENTIAL_BYTES || !guest_range(env, offset, size)) return -2;
        buffer = wasm_runtime_addr_app_to_native(rt->instance, offset);
    }
    return rt->credential ? rt->credential(rt->credential_context, op, slot, buffer, size) :
                            preview_credential(rt, op, slot, buffer, size);
}

static int32_t credential_write(wasm_exec_env_t env, uint32_t slot, uint32_t offset, uint32_t size) {
    return credential_call(env, HACHI_CREDENTIAL_WRITE, slot, offset, size);
}
static int32_t credential_read(wasm_exec_env_t env, uint32_t slot, uint32_t offset, uint32_t size) {
    return credential_call(env, HACHI_CREDENTIAL_READ, slot, offset, size);
}
static int32_t credential_erase(wasm_exec_env_t env, uint32_t slot) {
    return credential_call(env, HACHI_CREDENTIAL_ERASE, slot, 0, 0);
}

static NativeSymbol imports[] = {
    {"credential_write", (void *)credential_write, "(iii)i", NULL},
    {"credential_read", (void *)credential_read, "(iii)i", NULL},
    {"credential_erase", (void *)credential_erase, "(i)i", NULL},
    {"canvas640", (void *)canvas640, "()", NULL},
    {"text", (void *)text, "(iiiiii)", NULL},
    {"rect", (void *)rect, "(iiiii)", NULL},
    {"blit", (void *)blit, "(iiiii)", NULL},
    {"sprite", (void *)sprite, "(iiiiii)", NULL},
    {"tone", (void *)tone, "(iii)", NULL},
    {"load", (void *)load, "(ii)i", NULL},
    {"save", (void *)save, "(ii)", NULL},
    {"clock_read", (void *)clock_read, "(ii)i", NULL},
    {"uv_read", (void *)uv_read, "(i)i", NULL},
    {"random_u32", (void *)random_u32, "()i", NULL},
    {"data_read", (void *)data_read, "(ii)i", NULL},
#if HACHI_NETWORK_ENABLED
    {"service_submit",(void *)service_submit,"(ii)i",NULL},
    {"service_poll",(void *)service_poll,"(ii)i",NULL},
    {"service_read",(void *)service_read,"(iiii)i",NULL},
    {"service_release",(void *)service_release,"(i)i",NULL},
#endif
    {"media_cmd", (void *)media_cmd, "(i)", NULL},
#if HACHI_AUDIO_ENABLED
    {"sample", (void *)sample, "(i)", NULL},
#endif
#if HACHI_STACK_ENABLED
    {"stack_draw", (void *)stack_draw, "(i)i", NULL},
    {"terrain_draw", (void *)terrain_draw, "(i)i", NULL},
    {"world_draw", (void *)world_draw, "(i)i", NULL},
    {"scene_draw", (void *)scene_draw, "(iii)i", NULL},
#endif
};

void hachi_set_data_reader(hachi_runtime_t *runtime,
                           int (*read)(void *context, unsigned index, void *buffer, size_t size),
                           void *context, uint32_t bytes) {
    if (!runtime) return;
    runtime->data_read = read;
    runtime->data_context = context;
    runtime->data_bytes = bytes;
}

bool hachi_runtime_init(void *pool, uint32_t size) {
    RuntimeInitArgs args = {0};
    args.mem_alloc_type = Alloc_With_Pool;
    args.mem_alloc_option.pool.heap_buf = pool;
    args.mem_alloc_option.pool.heap_size = size;
    args.native_module_name = "hachi";
    args.native_symbols = imports;
    args.n_native_symbols = sizeof(imports) / sizeof(imports[0]);
    return wasm_runtime_full_init(&args);
}

static bool valid_imports(wasm_module_t module) {
    int32_t count = wasm_runtime_get_import_count(module);
    if (count < 0 || count > (int32_t)(sizeof(imports) / sizeof(imports[0]))) return false;
    for (int32_t i = 0; i < count; ++i) {
        wasm_import_t entry = {0};
        wasm_runtime_get_import_type(module, i, &entry);
        if (entry.kind != WASM_IMPORT_EXPORT_KIND_FUNC || !entry.linked ||
            !entry.module_name || strcmp(entry.module_name, "hachi") != 0 ||
            !entry.name) return false;
        bool allowed = false;
        for (size_t j = 0; j < sizeof(imports) / sizeof(imports[0]); ++j) {
            if (strcmp(entry.name, imports[j].symbol) == 0) { allowed = true; break; }
        }
        if (!allowed) return false;
    }
    return true;
}

static bool valid_exports(wasm_module_t module) {
    if (wasm_runtime_get_export_count(module) != 4) return false;
    unsigned seen = 0;
    for (int32_t i = 0; i < 4; ++i) {
        wasm_export_t item = {0};
        wasm_runtime_get_export_type(module, i, &item);
        if (!item.name) return false;
        if (item.kind == WASM_IMPORT_EXPORT_KIND_MEMORY && strcmp(item.name, "memory") == 0)
            seen |= 1;
        else if (item.kind == WASM_IMPORT_EXPORT_KIND_FUNC && strcmp(item.name, "hachi_init") == 0)
            seen |= 2;
        else if (item.kind == WASM_IMPORT_EXPORT_KIND_FUNC && strcmp(item.name, "hachi_event") == 0)
            seen |= 4;
        else if (item.kind == WASM_IMPORT_EXPORT_KIND_FUNC && strcmp(item.name, "hachi_frame") == 0)
            seen |= 8;
        else
            return false;
    }
    return seen == 15;
}

static wasm_function_inst_t entry(hachi_runtime_t *rt, const char *name, uint32_t argc) {
    wasm_function_inst_t fn = wasm_runtime_lookup_function(rt->instance, name);
    if (!fn || wasm_func_get_param_count(fn, rt->instance) != argc ||
        wasm_func_get_result_count(fn, rt->instance) != 0) return NULL;
    wasm_valkind_t types[3];
    if (argc) wasm_func_get_param_types(fn, rt->instance, types);
    for (uint32_t i = 0; i < argc; ++i) if (types[i] != WASM_I32) return NULL;
    return fn;
}

static bool run(hachi_runtime_t *rt, wasm_function_inst_t fn, uint32_t count, uint32_t *args) {
    hachi_saves_t original = *rt->saves;
    rt->tone_count = rt->operations = rt->area = rt->writes = rt->service_calls = rt->credential_calls = 0;
    rt->media_command = 0;
    rt->sample_index = rt->music_index = HACHI_SAMPLE_NONE;
#if HACHI_STACK_ENABLED
    rt->stack_drawn = rt->terrain_drawn = false;
#endif
    wasm_runtime_set_instruction_count_limit(rt->env, 160000);
    if (wasm_runtime_call_wasm(rt->env, fn, count, args)) return true;
    *rt->saves = original;
    rt->tone_count = 0;
    rt->media_command = 0;
    rt->sample_index = rt->music_index = HACHI_SAMPLE_NONE;
    return false;
}

bool hachi_open(hachi_runtime_t *rt, uint8_t *wasm, uint32_t size, uint16_t *screen,
                size_t screen_pixels, hachi_saves_t *saves, char *error, size_t error_size) {
    return hachi_open_host(rt, wasm, size, screen, screen_pixels, saves, NULL, NULL, error, error_size);
}

bool hachi_open_host(hachi_runtime_t *rt, uint8_t *wasm, uint32_t size, uint16_t *screen,
                     size_t screen_pixels, hachi_saves_t *saves, hachi_host_read_fn read,
                     uint32_t (*random)(void), char *error, size_t error_size) {
    return hachi_open_services(rt,wasm,size,screen,screen_pixels,saves,read,random,NULL,NULL,error,error_size);
}

bool hachi_open_services(hachi_runtime_t *rt, uint8_t *wasm, uint32_t size, uint16_t *screen,
                     size_t screen_pixels, hachi_saves_t *saves, hachi_host_read_fn read,
                     uint32_t (*random)(void),hachi_service_fn service,void *context, char *error, size_t error_size) {
    return hachi_open_bound(rt, wasm, size, screen, screen_pixels, saves, read, random,
                            service, context, NULL, NULL, error, error_size);
}

bool hachi_open_bound(hachi_runtime_t *rt, uint8_t *wasm, uint32_t size, uint16_t *screen,
                      size_t screen_pixels, hachi_saves_t *saves, hachi_host_read_fn read,
                      uint32_t (*random)(void), hachi_service_fn service, void *context,
                      hachi_credential_fn credential, void *credential_context,
                      char *error, size_t error_size) {
    *rt = (hachi_runtime_t){.credential=credential,.credential_context=credential_context,.service=service,.service_context=context,.host_read = read, .host_random = random, .screen = screen, .saves = saves};
    if (!module_profiles(wasm, size, NULL, NULL, NULL, NULL, &rt->frame_continuation, NULL, NULL, NULL,
                         NULL, NULL, NULL, &rt->desktop_input, NULL)) {
        snprintf(error, error_size, "invalid module profile");
        return false;
    }
    rt->width = HACHI_NATIVE_W;
    rt->height = HACHI_NATIVE_H;
    if (screen_pixels < (size_t)rt->width * rt->height) {
        snprintf(error, error_size, "framebuffer too small");
        return false;
    }
    rt->module = wasm_runtime_load(wasm, size, error, (uint32_t)error_size);
    if (!rt->module) goto fail;
    if (!valid_imports(rt->module) || !valid_exports(rt->module)) {
        snprintf(error, error_size, "invalid guest imports or exports");
        goto fail;
    }
    rt->instance = wasm_runtime_instantiate(rt->module, 16 * 1024, 0, error, (uint32_t)error_size);
    if (!rt->instance) goto fail;
    rt->env = wasm_runtime_create_exec_env(rt->instance, 16 * 1024);
    if (!rt->env) {
        snprintf(error, error_size, "out of execution stack memory");
        goto fail;
    }
    wasm_runtime_set_user_data(rt->env, rt);
    rt->init = entry(rt, "hachi_init", 0);
    rt->event = entry(rt, "hachi_event", 3);
    rt->frame = entry(rt, "hachi_frame", 1);
    if (!rt->init || !rt->event || !rt->frame) {
        snprintf(error, error_size, "invalid guest exports");
        goto fail;
    }
    memset(screen, 0, (size_t)rt->width * rt->height * sizeof(*screen));
    if (run(rt, rt->init, 0, NULL)) return true;
    snprintf(error, error_size, "%s", wasm_runtime_get_exception(rt->instance));
fail:
    hachi_close(rt);
    return false;
}

bool hachi_event_run(hachi_runtime_t *rt, int type, int a, int b) {
    uint32_t args[] = {(uint32_t)type, (uint32_t)a, (uint32_t)b};
    /* Only completed gestures or explicit presses may request a clip. */
    rt->inbox_callback = type == 7 || type == 8;
    rt->sample_event = type == 1 || type == 3 || type == 4 || (type == 9 && a > 0);
    bool ok = run(rt, rt->event, 3, args);
    rt->sample_event = false;
    rt->inbox_callback = false;
    return ok;
}

bool hachi_frame_run(hachi_runtime_t *rt, int elapsed_ms) {
    uint32_t args[] = {(uint32_t)elapsed_ms};
    if (rt->frame_continuation) args[0] |= HACHI_FRAME_CONTINUATION_FLAG;
    rt->frame_pending = false;
    rt->text.count = rt->text_work = 0;
    if (rt->width == HACHI_NATIVE_W && !rt->frame_continuation) clear_screen(rt);
    rt->drawing_frame = true;
    rt->sample_event = true;
    bool ok = run(rt, rt->frame, 1, args);
    rt->sample_event = false;
    rt->drawing_frame = false;
    if (!ok) rt->text.count = 0;
    else if (rt->frame_continuation && !rt->area) {
        if (rt->text.count) clear_screen(rt);
        else rt->frame_pending = true;
    }
    return ok;
}

void hachi_close(hachi_runtime_t *rt) {
    if (rt->preview_vault) {
        clear_bytes(rt->preview_vault, sizeof(*rt->preview_vault));
        free(rt->preview_vault);
    }
#if HACHI_STACK_ENABLED
    pet_stack_destroy(rt->stack_context);
    pet_terrain_destroy(rt->terrain_context);
#endif
    if (rt->env) wasm_runtime_destroy_exec_env(rt->env);
    if (rt->instance) wasm_runtime_deinstantiate(rt->instance);
    if (rt->module) wasm_runtime_unload(rt->module);
    *rt = (hachi_runtime_t){0};
}

uint32_t hachi_screen_hash(const uint16_t *screen) {
    uint32_t hash = 2166136261u;
    for (int i = 0; i < HACHI_NATIVE_W * HACHI_NATIVE_H; ++i) {
        hash = (hash ^ (screen[i] & 255u)) * 16777619u;
        hash = (hash ^ (screen[i] >> 8)) * 16777619u;
    }
    return hash;
}
