"""Drive the firmware's presentation engine with synthetic keyboard usages."""

from pathlib import Path
import subprocess


MAIN = Path(__file__).resolve().parents[1] / "main"


def test_profile_bounds_reused_caps_and_portrait_pixels(tmp_path):
    unit = tmp_path / "keyboard_view.c"
    unit.write_text(r'''
#include <assert.h>
#include "pet_p4_keyboard_view.h"

enum { SCREEN_PIXELS = PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT };
static uint16_t panel[SCREEN_PIXELS + 2];
static uint16_t *display = panel + 1;
static pet_keyboard_view_layout_t layout;
static pet_keyboard_view_flash_t active[PET_KEYBOARD_VIEW_MAX_ACTIVE];
static pet_keyboard_view_rect_t rects[PET_KEYBOARD_VIEW_MAX_ACTIVE];
static const uint8_t profile[] =
    "\x00" "asm\x01\x00\x00\x00\x00\x57" "\x16" PET_KEYBOARD_VIEW_PROFILE
    "\x02\x03\x64\x00"
    "\x2c\x00\xfd\x01\xca\x01\x83\x00\x16\x00\xff\x07" "\0\0\0\0\0\0\0\0"
    "\x1e\x01\x28\x00\x50\x01\x18\x00\x10\x00\xe0\x07" "1\0\0\0\0\0\0\0"
    "\x3a\x02\x28\x00\x50\x01\x18\x00\x10\x00\xe0\x07" "F1\0\0\0\0\0\0";

static uint16_t pixel(unsigned x, unsigned y) {
    return display[x * PET_DISPLAY_EFFECT_HEIGHT + PET_DISPLAY_EFFECT_HEIGHT - 1 - y];
}

static const uint8_t *fake_glyph(char c) {
    static const uint8_t strokes[] = {1, 0, 0, 0, 0};
    assert(c == '1' || c == 'F');
    return strokes;
}

int main(void) {
    enum { PROFILE_SIZE = sizeof profile - 1, ROWS = 10 + 1 + 22 + 4 };
    uint8_t candidate[2 * PROFILE_SIZE];
    assert(pet_keyboard_view_parse(&layout, profile, PROFILE_SIZE));
    assert(layout.count == 3 && layout.ttl_ms == 100);
    assert(!pet_keyboard_view_parse(&layout, profile, PROFILE_SIZE - 1));
    assert(!layout.count);
    memcpy(candidate, profile, PROFILE_SIZE);
    memcpy(candidate + PROFILE_SIZE, profile + 8, PROFILE_SIZE - 8);
    assert(!pet_keyboard_view_parse(&layout, candidate, 2 * PROFILE_SIZE - 8));
    const unsigned offsets[] = {ROWS + 20, ROWS + 21, ROWS + 22, ROWS + 28, ROWS + 32, ROWS + 33};
    const unsigned values[] = {44, 9, 255, 2, 31, 1};
    for (unsigned i = 0; i < sizeof offsets / sizeof offsets[0]; ++i) {
        memcpy(candidate, profile, PROFILE_SIZE);
        candidate[offsets[i]] = values[i];
        if (i == 2) candidate[offsets[i] + 1] = 255;
        assert(!pet_keyboard_view_parse(&layout, candidate, PROFILE_SIZE));
        assert(!layout.count);
    }
    assert(pet_keyboard_view_parse(&layout, profile, PROFILE_SIZE));
    assert(!pet_keyboard_view_flash(&layout, active, 255, 0));
    assert(!pet_keyboard_view_flash(&layout, active, 4, 0));
    assert(pet_keyboard_view_flash(&layout, active, 44, 0));
    assert(pet_keyboard_view_flash(&layout, active, 30, 2));
    assert(pet_keyboard_view_flash(&layout, active, 58, 3));
    assert(pet_keyboard_view_snapshot(&layout, active, 3, rects) == 2);
    assert(rects[1].label_size == 2 && !memcmp(rects[1].label, "F1", 2));
    panel[0] = panel[SCREEN_PIXELS + 1] = 0xbeef;
    pet_keyboard_view_paint_portrait(display, rects, 2, fake_glyph);
    assert(pixel(639, 479) == 0x07ff && pixel(510, 459) == 0x07ff);
    assert(pixel(530, 465) == 0 && pixel(508, 458) == 0);
    assert(pixel(40, 336) == 0x07e0 && pixel(63, 351) == 0x07e0);
    assert(pixel(46, 340) == 0 && pixel(45, 340) == 0x07e0);
    assert(panel[0] == 0xbeef && panel[SCREEN_PIXELS + 1] == 0xbeef);
    assert(pet_keyboard_view_snapshot(&layout, active, 100, rects) == 1);
    assert(!pet_keyboard_view_snapshot(&layout, active, 104, rects));
    assert(pet_keyboard_view_flash(&layout, active, 44, UINT32_MAX - 31));
    assert(pet_keyboard_view_snapshot(&layout, active, 67, rects) == 1);
    assert(!pet_keyboard_view_snapshot(&layout, active, 68, rects));
}
''')
    binary = unit.with_suffix("")
    subprocess.run(
        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
         "-I", str(MAIN), str(unit), "-o", str(binary)],
        check=True,
        timeout=30,
    )
    subprocess.run([str(binary)], check=True, timeout=5)


def test_presentation_stays_out_of_logical_frame_and_wasm():
    renderer = (MAIN / "pet_p4_renderer.c").read_text()
    draw = renderer.split("esp_err_t pet_p4_renderer_render(", 1)[1]
    assert draw.index("rotate_landscape_to_panel()") < draw.index(
        "pet_p4_wasm_keyboard_view_draw(g_wasm_keyboard_view_revision, g_wasm_keyboard_view_tracks,")
    assert "g_native_framebuffer, font5x7" in draw
    assert "!keyboard_view && !g_last_keyboard_view" in draw
    assert "return g_framebuffer;" in renderer.split("pet_p4_renderer_logical_framebuffer(", 1)[1]
    mailbox = (MAIN / "pet_p4_desktop_input.inc").read_text()
    guest = mailbox.split("static bool desktop_next(", 1)[1]
    assert all(token not in guest for token in ("DESKTOP_VISUAL", "preset", "index_by_usage", "pending_sample", ".sprites"))


def test_bundled_cat_uses_the_same_device_parser_with_exact_caps(tmp_path):
    # Test the packaged profile with the actual C compositor, rather than
    # interpreting its coordinates with a separate renderer in the fixture.
    module = MAIN.parents[1] / "pc/builtin-clawpkgs/qiaoqiao-typing-cat/runtime/app.wasm"
    unit = tmp_path / "cat_keyboard_view.c"
    unit.write_text(r'''
#include <assert.h>
#include <stdio.h>
#include "pet_p4_keyboard_view.h"

static uint8_t bytes[192 * 1024];
static pet_keyboard_view_layout_t layout;
static pet_keyboard_view_flash_t active[PET_KEYBOARD_VIEW_MAX_ACTIVE];
static pet_display_effect_motion_t motion[PET_DISPLAY_EFFECT_MAX_TRACKS];
static pet_keyboard_view_rect_t caps[PET_KEYBOARD_VIEW_MAX_ACTIVE];
static pet_display_effect_pose_t poses[PET_DISPLAY_EFFECT_MAX_TRACKS];
static uint16_t guarded[PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT + 2];
static uint16_t expected[PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT];
static uint16_t idle[PET_DISPLAY_EFFECT_WIDTH * PET_DISPLAY_EFFECT_HEIGHT];

static size_t offset(unsigned x, unsigned y) {
    return x * PET_DISPLAY_EFFECT_HEIGHT + PET_DISPLAY_EFFECT_HEIGHT - 1 - y;
}
static void composite(uint32_t at) {
    memset(guarded + 1, 0, sizeof expected);
    const unsigned count = pet_keyboard_view_snapshot(&layout,active,at,caps);
    for (unsigned i = 0; i < layout.track_count; ++i)
        poses[i] = pet_display_effect_pose(&layout.tracks[i],&motion[i],at);
    pet_display_effect_pose_t overlays[PET_KEYBOARD_VIEW_MAX_ACTIVE];
    for (unsigned i=0;i<count;++i) overlays[i]=pet_keyboard_view_highlight(&caps[i]);
    pet_display_effect_compose(guarded + 1,layout.sprites,overlays,count,
                               layout.tracks,poses,layout.track_count);
    assert(guarded[0] == 0xbeef && guarded[sizeof guarded / sizeof guarded[0] - 1] == 0xbeef);
}

static void press(unsigned usage, uint32_t at) {
    assert(pet_keyboard_view_flash(&layout,active,usage,at));
    pet_keyboard_view_retarget(&layout,motion,usage,at);
}

int main(int argc, char **argv) {
    assert(argc == 2);
    FILE *module = fopen(argv[1], "rb");
    assert(module);
    const size_t size = fread(bytes, 1, sizeof bytes, module);
    assert(size && feof(module) && fclose(module) == 0);
    assert(pet_keyboard_view_parse(&layout, bytes, size));
    assert(layout.version == 4 && layout.count == 127 && layout.track_count == 2);
    assert(layout.sprite_count == 43 && layout.bank_count == 6);
    guarded[0] = guarded[sizeof guarded / sizeof guarded[0] - 1] = 0xbeef;
    composite(0);
    memcpy(idle,guarded+1,sizeof idle);
    unsigned checked = 0;
    for (unsigned u = 0; u < 256; ++u) {
        if (!layout.index_by_usage[u]) continue;
        const pet_keyboard_view_rect_t *key = &layout.rects[layout.index_by_usage[u]-1];
        assert(key->track && key->highlight_asset && key->sprite);
        const unsigned track = key->track - 1;
        const pet_display_effect_asset_t *highlight = &layout.sprites[key->highlight_asset - 1];
        const pet_display_effect_asset_t *paw = &layout.sprites[key->sprite - 1];
        assert(highlight->indexed && paw->indexed);
        memset(active,0,sizeof active);
        memset(motion,0,sizeof motion);
        memset(expected,0,sizeof expected);
        press(u,20);
        assert(layout.tracks[track].attack_ms < layout.ttl_ms);
        composite(20+layout.tracks[track].attack_ms);
        assert(poses[track].x==key->sprite_x && poses[track].y==key->sprite_y);
        assert(poses[1-track].asset==layout.tracks[1-track].home);
        assert(key->sprite_x+paw->w/2 >= key->x && key->sprite_x+paw->w/2 < key->x+key->w);
        assert(key->sprite_y+paw->h-1 >= key->y && key->sprite_y+paw->h-1 < key->y+key->h);
        pet_display_effect_paint_asset(expected,key->x,key->y,highlight);
        unsigned visible = 0;
        for (unsigned y=key->y; y<key->y+key->h; ++y)
            for (unsigned x=key->x; x<key->x+key->w; ++x) {
                const size_t i=offset(x,y);
                visible += expected[i] && guarded[1+i]==expected[i] && idle[i]!=expected[i];
            }
        assert(visible >= 20);  /* A visible area remains AFTER the full asset composition. */
        composite(400);
        assert(!memcmp(guarded+1,idle,sizeof idle));
        ++checked;
    }
    assert(checked == 127);

    memset(active,0,sizeof active);
    memset(motion,0,sizeof motion);
    const pet_keyboard_view_rect_t *a=&layout.rects[layout.index_by_usage[4]-1];
    const pet_keyboard_view_rect_t *s=&layout.rects[layout.index_by_usage[22]-1];
    assert(a->track==s->track);
    const unsigned track=a->track-1;
    press(4,100);
    composite(130);
    const pet_display_effect_pose_t before=poses[track];
    press(22,130);
    composite(130);
    assert(poses[track].x==before.x && poses[track].y==before.y);
    press(4,144);
    composite(144+layout.tracks[track].attack_ms);
    assert(poses[track].x==a->sprite_x && poses[track].y==a->sprite_y);
    composite(500);
    assert(!memcmp(guarded+1,idle,sizeof idle));
    puts("127 final composite highlights and contacts; rapid replacement and return clean");
}
''')
    binary = unit.with_suffix("")
    subprocess.run(
        ["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
         "-I", str(MAIN), str(unit), "-o", str(binary)],
        check=True,
        timeout=30,
    )
    subprocess.run([str(binary), str(module)], check=True, timeout=5)
