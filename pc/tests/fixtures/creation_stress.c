/* Offline integration fixture. Strict invariants deliberately trap on regressions. */
#include "hachi_data.h"
#include "hachi_draw.h"
#include "hachi_input.h"
#include "hachi_layout.h"
#include "hachi_motion.h"
#include "hachi_render.h"
#include "hachi_source.h"
#include "hachi_state.h"
#include "badge.h"

static hachi_list_t list;
static hachi_timeline_t clock_line;
static hachi_series_t samples;
static hachi_source_t uptime;
static hachi_state_t selection;
static uint16_t pixels[96 * 24];

static void check(int ok) {
    if (!ok) __builtin_trap();
}

void hachi_init(void) {
    hachi_canvas640();
    check(hachi_list_set(&list, (hachi_box_t){20, 36, 350, 400}, 50, 65535));
    hachi_timeline_start(&clock_line, 160, HACHI_MOTION_PINGPONG);
    for (int i = 0; i < HACHI_SERIES_CAPACITY; ++i)
        hachi_series_push(&samples, i & 1 ? 127 : 0);
    int status = hachi_state_read(&selection);
    if (status != HACHI_STATE_EMPTY) {
        check(status > 0 && selection.version == 1 && selection.a > 0 &&
              selection.a <= list.count && selection.b > 0);
        check(hachi_list_focus(&list, selection.a - 1));
    }
}

void hachi_event(int type, int a, int b) {
    int id = hachi_list_event(&list, type, a, b);
    if (!id) return;
    int presses = hachi_input_step(selection.b, 1, 0, INT32_MAX);
    check(hachi_state_commit(1, id, presses));
    check(hachi_state_read(&selection) == HACHI_STATE_OK && selection.version == 1 &&
          selection.a == id && selection.b == presses);
}

static void number(int x, int y, const char *prefix, unsigned bytes, int value) {
    hachi_label_t entry = {0};
    check(hachi_label_append(&entry, prefix, bytes));
    check(hachi_label_fixed(&entry, value, 0));
    hachi_text(x, y, 20, 0xffffff, entry.bytes, entry.length);
}

void hachi_frame(int ms) {
    hachi_input_tick(&list.input, ms);
    uint32_t t = hachi_timeline_advance(&clock_line, hachi_motion_elapsed(ms));
    check(hachi_source_poll(&uptime, HACHI_SOURCE_UPTIME, 0) == HACHI_READY &&
          uptime.has_value && uptime.unit == HACHI_UNIT_MS && !uptime.offline);
    int phase = (int)(uptime.value & 127);
    hachi_series_push(&samples, phase);
    int16_t points[HACHI_SERIES_CAPACITY];
    int n = hachi_series_plot(&samples, points, HACHI_SERIES_CAPACITY);
    check(n == HACHI_SERIES_CAPACITY);
    hachi_draw_t d = hachi_draw_begin();
    check(hachi_draw_gradient(&d, 0, 0, 640, 480, 0x132340, 0x24436e, 16));
    check(hachi_draw_round_rect(&d, 400, 36, 208, 400, 12, 0x141f34));
    check(hachi_draw_sparkline(&d, 448, 136, 96, 24, points, n, pixels, 96 * 24, 0x08dfaf, 0));
    hachi_render_job_t jobs[] = {
        {&badge, 0, 420, 48, HACHI_RENDER_DECOR},
        {&badge, 0, hachi_lerp(420, 548, t), 48, HACHI_RENDER_REQUIRED}
    };
    hachi_render_stats_t plan;
    check(hachi_render_batch(&d, jobs, 2, 1024, &plan));
    check(plan.full == 2 && plan.skipped == 1 && plan.decoded == 1024);
    number(420, 196, "选中 ", 7, selection.a);
    number(420, 236, "确认 ", 7, selection.b);
    number(420, 276, "焦点 ", 7, list.focus + 1);
    number(420, 316, "采样 ", 7, phase);

    hachi_box_t v = list.view;
    check(hachi_draw_clip(&d, v.x, v.y, v.w, v.h));
    int first, end;
    check(hachi_list_range(&list, &first, &end) && end - first <= 9);
    for (int i = first; i < end; ++i) {
        hachi_box_t row;
        check(hachi_list_row(&list, i, &row));
        check(hachi_draw_rect(&d, row.x, row.y, row.w, 48, list.focus == i ? 0x0a8467 : 0x203154));
        if (row.y >= v.y && row.y + row.h <= v.y + v.h)
            number(row.x + 16, row.y + 12, "观测项目 ", 13, i + 1);
    }
}
