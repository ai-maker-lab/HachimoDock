"""Exercise the PetUI header directly, then replay the documented slider on WAMR."""
from pathlib import Path
import os
import shutil
import subprocess
import sys

import pytest

SKILL = Path(__file__).resolve().parents[1] / "skills/petui"


def test_input_boundaries(tmp_path):
    cc = shutil.which("clang") or shutil.which("cc")
    if not cc:
        pytest.skip("needs a host C11 compiler")
    exe = tmp_path / "touch"
    subprocess.run(
        [cc, "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror", "-Wno-attributes",
         "-I", SKILL / "sdk", "-x", "c", "-", "-o", exe], check=True,
        text=True, input=r"""
#include <assert.h>
#include <limits.h>
#include "hachi_input.h"

static hachi_input_t p;

static void start(void) {
    assert(hachi_input_event(&p, HACHI_TOUCH_DOWN, 100, 100, 9) == HACHI_INPUT_PRESS);
    assert(p.active && !p.dragging && p.id == 9 && !p.ms && !p.key && !p.direction);
}

static int up(int x, int y, int hit) {
    int result = hachi_input_event(&p, HACHI_TOUCH_UP, x, y, hit);
    assert(!p.active && !p.dragging);
    assert(hachi_input_event(&p, HACHI_TOUCH_UP, x, y, hit) == HACHI_INPUT_NONE);
    return result;
}

int main(void) {
    assert(sizeof p <= 24);
    assert(hachi_input_hit(0, 0, -5, -5, 6, 6));
    assert(hachi_input_hit(639, 479, 600, 460, 40, 20));
    assert(!hachi_input_hit(640, 479, 600, 460, 50, 20));
    assert(!hachi_input_hit(100, 100, 80, 80, 20, 40));
    assert(!hachi_input_hit(99, 120, 80, 80, 20, 40));
    assert(!hachi_input_hit(0, 0, INT_MIN, 0, INT_MAX, 4));
    assert(!hachi_input_hit(0, 0, 0, 0, -1, 4));
    assert(hachi_input_event(&p, HACHI_TOUCH_DOWN, 10, 10, 0) == HACHI_INPUT_NONE);
    assert(hachi_input_event(&p, HACHI_TOUCH_MOVE, 95, 95, 9) == HACHI_INPUT_NONE);
    assert(up(100, 100, 9) == HACHI_INPUT_NONE);

    start();
    assert(hachi_input_event(&p, HACHI_TOUCH_MOVE, 107, 93, 9) == HACHI_INPUT_NONE);
    hachi_input_tick(&p, HACHI_FRAME_CONTINUATION_FLAG | 499);
    assert(up(107, 93, 9) == HACHI_INPUT_TAP);
    start();
    hachi_input_tick(&p, 500);
    assert(up(100, 100, 9) == HACHI_INPUT_HOLD);
    start();
    hachi_input_tick(&p, -1);
    assert(!p.ms);
    hachi_input_tick(&p, INT_MAX);
    hachi_input_tick(&p, 80);
    assert(p.ms == UINT16_MAX);
    assert(up(100, 100, 4) == HACHI_INPUT_CANCEL);

    start();
    assert(hachi_input_event(&p, HACHI_TOUCH_MOVE, 92, 100, 4) == HACHI_INPUT_DRAG);
    assert(p.id == 9 && p.dx == -8 && p.dy == 0);
    assert(hachi_input_event(&p, HACHI_TOUCH_MOVE, 100, 100, 9) == HACHI_INPUT_DRAG);
    assert(up(100, 100, 9) == HACHI_INPUT_DROP);
    for (int dir = HACHI_LEFT; dir <= HACHI_DOWN; ++dir) {
        int dx = dir == HACHI_LEFT ? -48 : dir == HACHI_RIGHT ? 48 : 32;
        int dy = dir == HACHI_UP ? -48 : dir == HACHI_DOWN ? 48 : 32;
        start();
        hachi_input_tick(&p, 300);
        assert(up(100+dx, 100+dy, 0) == HACHI_INPUT_SWIPE);
        assert(p.direction == dir && p.dx == dx && p.dy == dy && p.id == 9);
    }
    start(); assert(up(148, 133, 9) == HACHI_INPUT_DROP);
    start(); assert(up(147, 100, 9) == HACHI_INPUT_DROP);
    start(); hachi_input_tick(&p, 301);
    assert(up(148, 100, 9) == HACHI_INPUT_DROP);

    start(); assert(hachi_input_cancel(&p) == HACHI_INPUT_CANCEL);
    assert(up(100, 100, 9) == HACHI_INPUT_NONE);
    start(); assert(up(100, 480, 9) == HACHI_INPUT_CANCEL);
    start(); assert(hachi_input_event(&p, HACHI_TOUCH_DOWN, 1, 2, 0) == HACHI_INPUT_CANCEL);
    start(); assert(hachi_input_event(&p, HACHI_TOUCH_DOWN, 1, 2, 10) == HACHI_INPUT_PRESS);
    assert(p.id == 10 && p.x0 == 1 && p.y0 == 2);
    assert(hachi_input_event(&p, HACHI_TOUCH_CANCEL, 0, 0, 0) == HACHI_INPUT_CANCEL);
    for (int key = HACHI_LEFT; key <= HACHI_B; ++key) {
        start();
        assert(hachi_input_event(&p, HACHI_KEY_UP, key, 0, 0) == HACHI_INPUT_NONE);
        assert(hachi_input_event(&p, HACHI_KEY_DOWN, HACHI_SELECT, 0, 0) == HACHI_INPUT_NONE);
        assert(p.active);
        assert(hachi_input_event(&p, HACHI_KEY_DOWN, key, 0, 0) == HACHI_INPUT_KEY);
        assert(!p.active && p.key == key && !p.id);
        assert(up(100, 100, 9) == HACHI_INPUT_NONE);
    }

    assert(hachi_input_value(10, 10, 1, 8, 20) == 8);
    assert(hachi_input_value(15, 10, 11, 10, -5) == 2);
    assert(hachi_input_value(15, 10, 11, -5, 10) == 3);
    assert(hachi_input_value(INT_MAX, INT_MIN, INT_MAX, 8, 20) == 20);
    assert(hachi_input_value(INT_MAX-2, 0, INT_MAX, INT_MIN, INT_MAX) == INT_MAX-2);
    assert(hachi_input_value(INT_MAX-2, 0, INT_MAX, INT_MAX, INT_MIN) == INT_MIN+2);
    assert(hachi_input_step(INT_MIN, -1, INT_MAX, INT_MIN) == INT_MIN);
    assert(hachi_input_step(INT_MAX, 1, INT_MIN, INT_MAX) == INT_MAX);
    assert(hachi_input_scroll(10, -15, 500, 300) == 25);
    assert(hachi_input_scroll(10, INT_MIN, 500, 300) == 200);
    assert(hachi_input_scroll(10, 15, 500, 300) == 0);
    assert(hachi_input_scroll(10, 15, 200, 300) == 0);
    assert(hachi_input_scroll(10, -5, 500, -1) == 0);
}
""", timeout=30)
    subprocess.run([exe], cwd=tmp_path, check=True, timeout=10)


def test_input_slider_replay(tmp_path):
    tools = [os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("set HACHI_CLANG, HACHI_WASM_LD and HACHI_WASM_CHECK to the PetUI tools")
    clang, linker, check = tools
    code, module, trace = (tmp_path / f"input.{s}" for s in ("c", "wasm", "trace"))
    reference = (SKILL / "references/creation-input.md").read_text(encoding="utf-8")
    snippet = reference.split("```c\n")[1].split("```")[0]
    code.write_text(snippet + """
void hachi_init(void) { hachi_canvas640(); }
void hachi_frame(int dt) { hachi_rect(slider_frame(dt), 0, 1, 1, 0xffffff); }
""", encoding="utf-8")
    subprocess.run([sys.executable, SKILL / "scripts/compile_wasm.py", code, SKILL / "sdk",
                    clang, linker, module], check=True, timeout=100)
    trace.write_text("""frame 0
observe
event 1 140 80
event 3 140 80
frame 16
pixel-changed 50 0 ffff
observe
event 1 140 80
event 2 380 80
frame 16
pixel-changed 100 0 ffff
event 6 0 0
event 3 140 80
frame 16
unchanged
event 1 140 80
event 3 20 80
frame 16
pixel-changed 0 0 ffff
observe
event 4 2 0
frame 16
pixel-changed 1 0 ffff
""", encoding="ascii")
    subprocess.run([check, module], check=True, timeout=30)
    subprocess.run([check, module, trace], check=True, timeout=30)
