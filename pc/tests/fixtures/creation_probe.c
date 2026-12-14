/* Cross-header WAMR fixture. Inputs are calibrated test points, not a widget template. */
#include "hachi_draw.h"
#include "hachi_input.h"
#include "hachi_motion.h"
#include "hachi_data.h"

static hachi_input_t pointer;
static hachi_series_t series;
static hachi_tween_t transition;
static int value;
static uint16_t scratch[96 * 24];

void hachi_init(void) {
    hachi_canvas640();
    hachi_series_push(&series, -10);
    hachi_series_push(&series, 0);
}

void hachi_event(int type, int x, int y) {
    int hit = hachi_input_hit(x, y, 40, 60, 201, 50);
    int action = hachi_input_event(&pointer, type, x, y, hit);
    if (action == HACHI_INPUT_TAP || action == HACHI_INPUT_HOLD ||
        action == HACHI_INPUT_DROP || action == HACHI_INPUT_SWIPE)
        value = hachi_input_value(pointer.x, 40, 201, 0, 100);
    else if (action == HACHI_INPUT_KEY && pointer.key == HACHI_A)
        value = hachi_input_step(value, 10, 0, 100);
    else return;
    hachi_tween_to(&transition, value, 160, HACHI_EASE_SMOOTH);
    hachi_series_push(&series, value);
    hachi_save(0, value);
}

void hachi_frame(int ms) {
    hachi_input_tick(&pointer, ms);
    int v = hachi_tween_advance(&transition, hachi_motion_elapsed(ms));
    hachi_draw_t d = hachi_draw_begin();
    int16_t points[HACHI_SERIES_CAPACITY];
    int n = hachi_series_plot(&series, points, HACHI_SERIES_CAPACITY);
    if (!hachi_draw_gradient(&d, 0, 0, 640, 480, 0x222244, 0x334455, 8)
        || !hachi_draw_round_rect(&d, 32, 52, 217, 66, 10, 0x20232a)
        || !hachi_draw_disk(&d, 40 + 2 * v, 85, 5, 0xffffff)
        || !hachi_draw_sparkline(&d, 64, 150, 96, 24, points, n, scratch, 96 * 24, 0x00ff00, 0))
        __builtin_trap();
    hachi_label_t label = {0};
    if (!hachi_label_append(&label, "值 ", sizeof("值 ") - 1)
        || !hachi_label_fixed(&label, value, 1))
        __builtin_trap();
    hachi_text(60, 200, 20, 0xffffff, label.bytes, label.length);
}
