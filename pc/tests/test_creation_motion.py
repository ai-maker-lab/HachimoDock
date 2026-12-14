"""Run motion edge cases natively and verify pixels with PetUI's bounded WAMR."""
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

PETUI = Path(__file__).resolve().parents[1] / "skills/petui"


def test_integer_motion_and_bounds(tmp_path):
    compiler = shutil.which("cc") or shutil.which("clang")
    if not compiler:
        pytest.skip("requires a C compiler")
    src = tmp_path / "test.c"
    src.write_text(r'''
#include <assert.h>
#include "hachi_motion.h"

int main(void) {
    assert(hachi_motion_elapsed(35 | HACHI_FRAME_CONTINUATION_FLAG) == 35);
    assert(!hachi_motion_elapsed(HACHI_FRAME_CONTINUATION_FLAG));
    assert(!hachi_motion_elapsed(-1));
    assert(hachi_motion_ratio(UINT32_MAX - 1, UINT32_MAX) == 65535);
    assert(hachi_motion_ratio(0, 0) == HACHI_MOTION_ONE);
    assert(hachi_lerp(INT32_MIN, INT32_MAX, 0) == INT32_MIN);
    assert(hachi_lerp(INT32_MIN, INT32_MAX, 32768) == -1);
    assert(hachi_lerp(INT32_MAX, INT32_MIN, UINT32_MAX) == INT32_MIN);
    assert(hachi_lerp_rgb(0xff0000, 0x0000ff, 32768) == 0x800080);
    assert(hachi_lerp_rgb(0x010203, 0x00112233, UINT32_MAX) == 0x112233);
    assert(hachi_ease(HACHI_EASE_IN, 32768) == 16384);
    assert(hachi_ease(HACHI_EASE_OUT, 32768) == 49152);
    assert(hachi_ease(HACHI_EASE_SMOOTH, 16384) == 10240);
    assert(hachi_ease(HACHI_EASE_STEP, 65535) == 0);
    for (unsigned curve = 0; curve <= HACHI_EASE_STEP; ++curve) {
        uint32_t last = hachi_ease(curve, 0);
        assert(last == 0);
        for (uint32_t t = 1; t <= HACHI_MOTION_ONE; ++t) {
            uint32_t p = hachi_ease(curve, t);
            assert(p >= last && p <= HACHI_MOTION_ONE);
            assert(hachi_lerp(INT32_MIN, INT32_MAX, p) >= hachi_lerp(INT32_MIN, INT32_MAX, last));
            last = p;
        }
        assert(last == HACHI_MOTION_ONE);
    }

    hachi_timeline_t line;
    for (unsigned mode = 0; mode <= HACHI_MOTION_PINGPONG; ++mode) {
        hachi_timeline_start(&line, 0, mode);
        assert(hachi_timeline_advance(&line, UINT32_MAX) == HACHI_MOTION_ONE);
        assert(hachi_timeline_finished(&line));
        hachi_timeline_start(&line, 1000, mode);
        hachi_timeline_advance(&line, 250);
        hachi_timeline_pause(&line, 1);
        assert(hachi_timeline_advance(&line, UINT32_MAX) == 16384);
        hachi_timeline_reverse(&line);
        hachi_timeline_pause(&line, 0);
        hachi_timeline_advance(&line, 125);
        assert(line.time_ms == 125);
        hachi_timeline_seek(&line, UINT32_MAX);
        assert(line.time_ms == 1000);
    }
    hachi_timeline_start(&line, 1000, HACHI_MOTION_ONCE);
    assert(hachi_timeline_advance(&line, UINT32_MAX) == HACHI_MOTION_ONE);
    assert(hachi_timeline_finished(&line));
    hachi_timeline_reverse(&line);
    assert(!hachi_timeline_finished(&line));
    assert(hachi_timeline_advance(&line, UINT32_MAX) == 0 && hachi_timeline_finished(&line));

    hachi_timeline_start(&line, 1000, HACHI_MOTION_LOOP);
    assert(!hachi_timeline_advance(&line, 1000));
    hachi_timeline_reverse(&line);
    hachi_timeline_advance(&line, UINT32_MAX);
    assert(line.time_ms == 705);
    hachi_timeline_start(&line, 1000, HACHI_MOTION_PINGPONG);
    hachi_timeline_advance(&line, 3000);
    assert(line.time_ms == 1000 && line.reversed);
    hachi_timeline_advance(&line, 1000);
    assert(!line.time_ms && !line.reversed);
    hachi_timeline_advance(&line, UINT32_MAX);
    assert(line.time_ms == 705 && line.reversed);
    hachi_timeline_start(&line, UINT32_MAX, HACHI_MOTION_PINGPONG);
    hachi_timeline_advance(&line, UINT32_MAX);
    assert(line.time_ms == UINT32_MAX && line.reversed);
    hachi_timeline_advance(&line, UINT32_MAX - 1);
    assert(line.time_ms == 1 && line.reversed);

    hachi_keyframe_t keys[] = {{10,-2,HACHI_EASE_STEP},{20,40,HACHI_EASE_OUT},{40,0,0}};
    int32_t value;
    assert(hachi_keyframes(keys, 3, 0, &value) && value == -2);
    assert(hachi_keyframes(keys, 3, 19, &value) && value == -2);
    assert(hachi_keyframes(keys, 3, 20, &value) && value == 40);
    assert(hachi_keyframes(keys, 3, 30, &value) && value == 10);
    assert(hachi_keyframes(keys, 3, UINT32_MAX, &value) && !value);
    assert(hachi_keyframes(keys, 1, UINT32_MAX, &value) && value == -2);
    assert(!hachi_keyframes(keys, 0, 0, &value));
    assert(!hachi_keyframes(keys, HACHI_MOTION_MAX_KEYS + 1, 0, &value));
    assert(!hachi_keyframes(0, 3, 0, &value));
    assert(!hachi_keyframes(keys, 3, 0, 0));
    keys[2].time_ms = 20;
    assert(!hachi_keyframes(keys, 3, 15, &value));
    keys[2].time_ms = 21;
    keys[2].ease = 255;
    assert(!hachi_keyframes(keys, 3, 15, &value));
    assert(value == -2);

    hachi_tween_t tween = {0};
    hachi_tween_to(&tween, 100, 100, HACHI_EASE_LINEAR);
    assert(hachi_tween_advance(&tween, 50) == 50);
    hachi_tween_to(&tween, 100, 100, HACHI_EASE_LINEAR);
    assert(hachi_tween_advance(&tween, 10) == 60);
    hachi_tween_to(&tween, -40, 100, HACHI_EASE_SMOOTH);
    assert(hachi_tween_value(&tween) == 60);
    assert(hachi_tween_advance(&tween, 50) == 10);
    hachi_tween_to(&tween, -40, 0, HACHI_EASE_LINEAR);
    assert(hachi_tween_value(&tween) == -40);
    return 0;
}
''')
    exe = tmp_path / "motion"
    subprocess.run([compiler, "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-attributes",
                    "-I", PETUI / "sdk", src, "-o", exe], check=True)
    subprocess.run([exe], check=True, timeout=10)


def test_wamr_motion_trace(tmp_path):
    tools = [os.environ.get(name) for name in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("configure PetUI clang, wasm-ld and petui-wasm-check")
    clang, linker, checker = tools
    src, wasm, trace = (tmp_path / name for name in ("app.c", "app.wasm", "motion.trace"))
    src.write_text(r'''
#include "hachi_motion.h"

static hachi_timeline_t line;
static hachi_keyframe_t keys[HACHI_MOTION_MAX_KEYS];

void hachi_init(void) {
    hachi_canvas640();
    hachi_timeline_start(&line, 1240, HACHI_MOTION_PINGPONG);
    for (unsigned i = 0; i < HACHI_MOTION_MAX_KEYS; ++i) {
        keys[i] = (hachi_keyframe_t){i * 40, (int)i * 20, HACHI_EASE_SMOOTH};
    }
}
void hachi_event(int type, int key, int b) {
    (void)b;
    if (type != HACHI_KEY_DOWN) return;
    if (key == HACHI_A) hachi_timeline_pause(&line, !line.paused);
    if (key == HACHI_B) hachi_timeline_reverse(&line);
}
void hachi_frame(int elapsed_ms) {
    uint32_t t = hachi_timeline_advance(&line, hachi_motion_elapsed(elapsed_ms));
    int32_t x;
    if (hachi_keyframes(keys, HACHI_MOTION_MAX_KEYS, line.time_ms, &x)) {
        hachi_rect(x, 0, 8, 8, 0xff0000);
        hachi_rect(x, 12, 8, 8, (int)hachi_lerp_rgb(0, 0xffffff, t));
    }
}
''')
    subprocess.run([sys.executable, PETUI / "scripts/compile_wasm.py", src,
                    PETUI / "sdk", clang, linker, wasm], check=True)
    trace.write_text("""frame 0
observe
frame 40
pixel-changed 20 0 f800
event 4 5 0
observe
frame 80
unchanged
event 4 5 0
event 4 6 0
frame 20
pixel-changed 10 0 f800
""")
    for continuation in [False, True]:
        if continuation:
            marker = b"hachi-frame-continuation-v1"
            wasm.write_bytes(wasm.read_bytes() + bytes([0, len(marker)+1, len(marker)]) + marker)
        for args in ([], [trace]):
            subprocess.run([checker, wasm, *args], check=True, timeout=20)
