/* Compile with the PetUI SDK, then pass the WASM to petui-wasm-check. */
#define HACHI_NATIVE_CANVAS 1
#include <stdbool.h>
#include "hachi.h"

static const unsigned char palette[16 * 4] = {0};
static hachi_scene_t scene;
static unsigned frame;

void hachi_init(void) {
    hachi_canvas640();
    scene.mode = HACHI_SCENE_SPACE;
    scene.palette = HACHI_STACK_OFFSET(palette);
    scene.sky_rgb = 0x59758e;
    scene.terrain.scale_q8 = 256;
    scene.terrain.center_x_q8 = 160 * 256;
    scene.terrain.center_y_q8 = 120 * 256;
    scene.terrain.cos_yaw_q12 = 4096;
}

void hachi_event(int type, int x, int y) {
    (void)type;
    (void)x;
    (void)y;
}

void hachi_frame(int elapsed) {
    (void)elapsed;
    static const unsigned widths[] = {160, 240, 320, 160, 320, 240};
    const unsigned width = widths[frame % 6];
    const bool roll = frame++ % 6 >= 3;
    scene.terrain.sin_roll_q12 = roll ? 2048 : 0;
    scene.terrain.cos_roll_q12 = roll ? 3547 : 4096;
    if (hachi_scene_draw(&scene, 240, 120) != -1 ||
        hachi_scene_draw(&scene, width, width * 3 / 4) != 0 ||
        hachi_scene_draw(&scene, 160, 120) != -2)
        __builtin_trap();
}
