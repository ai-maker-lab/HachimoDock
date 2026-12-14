"""Native pixel/charge oracles and real 640×480 WAMR replay for hachi_draw.h."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

PETUI = Path(__file__).resolve().parents[1] / "skills/petui"


def test_draw_pixels_clipping_and_quota(tmp_path):
    cc = shutil.which("cc") or shutil.which("clang")
    if not cc:
        pytest.skip("requires a native C compiler")
    src = tmp_path / "draw.c"
    src.write_text(r'''
#include <assert.h>
#include <limits.h>
#include <string.h>
#include "hachi_draw.h"

static uint16_t canvas[480][640];
static unsigned ops, area;
static void charge(int x, int y, int w, int h) {
    assert(x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= 640 && y + h <= 480);
    ++ops;
    area += w * h;
    assert(ops <= 128 && area <= 4 * 640 * 480);
}
void hachi_rect(int x, int y, int w, int h, int rgb) {
    charge(x, y, w, h);
    for (int i = y; i < y + h; ++i)
        for (int j = x; j < x + w; ++j) canvas[i][j] = hachi_draw_rgb565(rgb);
}
void hachi_blit(int x, int y, int w, int h, const uint16_t *pixels) {
    charge(x, y, w, h);
    for (int i = y; i < y + h; ++i)
        for (int j = x; j < x + w; ++j) canvas[i][j] = *pixels++;
}

static hachi_draw_t fresh(void) {
    ops = area = 0;
    return hachi_draw_begin();
}

/* Per-pixel nearest integer along the major axis, independently of run grouping. */
static void line(int x0, int y0, int x1, int y1) {
    hachi_draw_t d = fresh();
    assert(hachi_draw_clip(&d, 10, 20, 110, 92));
    assert(hachi_draw_line(&d, x0, y0, x1, y1, 0xff0000));
    assert(d.ops == ops && d.area == area);
    int dx = x1 - x0, dy = y1 - y0;
    int steep = (dy < 0 ? -dy : dy) > (dx < 0 ? -dx : dx);
    if (steep ? dy < 0 : dx < 0) {
        x0 = x1; y0 = y1; dx = -dx; dy = -dy;
    }
    int n = steep ? dy : dx, count = 0;
    for (int i = 0; i <= n; ++i) {
        int x = x0, y = y0;
        if (n) {
            x += (int)(((int64_t)i * dx + (dx < 0 ? -n : n) / 2) / n);
            y += (int)(((int64_t)i * dy + (dy < 0 ? -n : n) / 2) / n);
        }
        if (x < 10 || x >= 120 || y < 20 || y >= 112) continue;
        assert(canvas[y][x] == 0xf800);
        canvas[y][x] = 0;
        ++count;
    }
    assert(area == (unsigned)count); /* No misses, overdraw, or pixels outside clip. */
}

int main(void) {
    line(-32768, -32768, 32767, 32767);
    line(32767, -32768, -32768, 32767);
    line(32, 64, 32, 64);
    line(70, -32768, 70, 32767);
    line(32767, 55, -32768, 55);
    unsigned seed = 1;
    for (int i = 0; i < 8000; ++i) {
        int p[4];
        for (int j = 0; j < 4; ++j) {
            seed = seed * 1664525u + 1013904223u;
            p[j] = (int)(seed >> 24) - 64;
        }
        line(p[0], p[1], p[2], p[3]);
    }
    for (int r = 0; r <= 63; ++r) {
        hachi_draw_t d = fresh();
        assert(hachi_draw_disk(&d, 64, 64, r, 0xff00));
        unsigned count = 0;
        for (int i = -64; i <= 64; ++i) for (int j = -64; j <= 64; ++j) {
            int inside = i * i + j * j <= r * r;
            assert(canvas[i+64][j+64] == (inside ? 0x7e0 : 0));
            count += inside;
        }
        assert(d.ops == ops && d.area == area && count == area);
    }
    hachi_draw_t d = fresh();
    assert(hachi_draw_clip(&d, 11, 25, 70, 12));
    assert(hachi_draw_gradient(&d, 0, 20, 120, 20, 0xff0000, 0x0000ff, 3));
    assert(ops == 3 && area == 70 * 12 && d.ops == ops && d.area == area);
    assert(canvas[25][11] == 0xf800 && canvas[27][11] == 0x8010 && canvas[36][80] == 31);
    assert(!hachi_draw_clip(&d, 2, 3, -1, 28));
    assert(hachi_draw_rect(&d, 0, 0, 640, 480, 0) && ops == 3);

    d = fresh();
    assert(hachi_draw_clip(&d, INT_MIN, INT_MIN, INT_MAX, INT_MAX));
    assert(hachi_draw_disk(&d, INT_MIN, INT_MAX, 63, 0));
    assert(hachi_draw_clip(&d, 1, 2, INT_MAX, INT_MAX));
    assert(hachi_draw_round_rect(&d, 30, 30, INT_MAX, INT_MAX, 1, 0));
    assert(hachi_draw_gradient(&d, 20, 20, INT_MAX, INT_MAX, 0, 1, 2));
    assert(!hachi_draw_gradient(&d, 0, 0, 300, 100, 0, 1, 65));
    assert(!hachi_draw_round_rect(&d, 0, 0, 300, 300, INT_MAX, 1));
    assert(!hachi_draw_line(&d, INT_MIN, 10, 20, INT_MAX, 1));

    d = fresh();
    assert(!hachi_draw_line(&d, 0, 0, 128, 128, 1));
    assert(!d.ops && !d.area && !ops);
    assert(hachi_draw_line(&d, 0, 0, 127, 127, 1) && d.ops == 128 && ops == 128);
    assert(!hachi_draw_rect(&d, 0, 0, 1, 1, 1));
    d = fresh();
    assert(hachi_draw_reserve(&d, 126, 0));
    assert(!hachi_draw_disk(&d, 30, 30, 9, 1));
    assert(!hachi_draw_gradient(&d, 0, 0, 40, 12, 0, 1, 3));
    assert(d.ops == 126 && !ops && !d.area);
    d = fresh();
    for (int i = 0; i < 4; ++i) assert(hachi_draw_rect(&d, 0, 0, 640, 480, 0));
    assert(!hachi_draw_rect(&d, 0, 0, 1, 1, 1) && d.ops == 4 && area == d.area);
    assert(!hachi_draw_reserve(&d, UINT_MAX, UINT_MAX));

    d = fresh();
    int16_t data[3] = {INT16_MIN, INT16_MAX, INT16_MIN};
    uint16_t scratch[30] = {0};
    assert(!hachi_draw_sparkline(&d, 0, 0, 6, 5, data, 3, scratch, 29, 1, 0));
    assert(!hachi_draw_sparkline(&d, 0, 0, 6, 5, data, 7, scratch, 30, 1, 0));
    assert(!hachi_draw_sparkline(&d, 0, 0, 256, 17, data, 3, scratch, UINT_MAX, 1, 0));
    assert(!ops && !d.ops && !d.area);
    assert(hachi_draw_sparkline(&d, 0, 0, 6, 5, data, 3, scratch, 30, 0x00ffff, 0x0000ff));
    assert(canvas[4][0] == 0x07ff && canvas[0][3] == 0x07ff && canvas[0][5] == 31);
    assert(ops == 1 && d.area == 30);
    uint16_t clipped[10] = {0};
    assert(hachi_draw_clip(&d, 13, 12, 3, 3));
    assert(hachi_draw_sparkline(&d, 11, 11, 6, 5, data, 3, clipped, 9, 0x00ffff, 0x0000ff));
    for (int i = 12; i < 15; ++i) for (int j = 13; j < 16; ++j)
        assert(canvas[i][j] == canvas[i-11][j-11]);
    assert(!clipped[9] && ops == 2 && area == 39);
    return 0;
}
''')
    exe = tmp_path / "draw"
    subprocess.run([cc, "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-attributes",
                    "-I", PETUI / "sdk", src, "-o", exe], check=True)
    subprocess.run([exe], check=True, timeout=20)


def test_draw_on_wamr(tmp_path):
    tools = [os.environ.get(key) for key in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("requires the PetUI compiler, linker and WAMR checker")
    clang, linker, checker = tools
    source = tmp_path / "draw.c"
    source.write_text(r'''
#include "hachi_draw.h"
static uint16_t pixels[4096];
static int16_t samples[256];
static int mode;
void hachi_init(void) {
    hachi_canvas640();
    for (int i = 0; i < 256; ++i) samples[i] = i % 2 ? INT16_MIN : INT16_MAX;
}
void hachi_event(int type, int a, int b) {
    (void)b;
    if (type == HACHI_KEY_DOWN) mode = a;
}
void hachi_frame(int elapsed) {
    hachi_draw_t d = hachi_draw_begin();
    int ok;
    if (mode == 1) {
        ok = hachi_draw_sparkline(&d, 0, 0, 256, 16, samples, 256, pixels, 4096, 0xff00ff, 0);
    } else if (mode == 2) {
        ok = hachi_draw_sparkline(&d, 0, 0, 32, 128, samples, 32, pixels, 4096, 0xff00ff, 0);
    } else if (mode == 3) {
        ok = hachi_draw_line(&d, -128, -128, 127, 127, 0xff0000) && d.ops == 128;
    } else if (mode == 5) {
        ok = hachi_draw_line(&d, 0, 0, 127, 127, 0xff0000);
        if (elapsed == 17) hachi_rect(0, 0, 1, 1, 0); /* One over the host quota. */
    } else if (mode == 6) {
        ok = 1;
        for (int i = 0; i < 4; ++i)
            ok &= hachi_draw_rect(&d, 0, 0, 640, 480, i);
        if (elapsed == 17) hachi_rect(0, 0, 1, 1, 0);
    } else if (mode == 4) {
        ok = hachi_draw_disk(&d, elapsed + 80, 80, 63, 0xff00);
    } else {
        ok = hachi_draw_gradient(&d, 0, 0, 640, 480, 0x0a2234, 0x123456, 8) &&
             hachi_draw_round_rect(&d, 30, 90, 420, 256, 10, 0xff00ff) &&
             hachi_draw_sparkline(&d, 31, 100, 96, 24, samples, 48, pixels, 4096, 0xffffff, 0) &&
             hachi_draw_line(&d, 56, 4, 500, 55, 0xff0000);
    }
    if (!ok) __builtin_trap();
}
''')
    wasm = tmp_path / "draw.wasm"
    subprocess.run([sys.executable, PETUI / "scripts/compile_wasm.py", source, PETUI / "sdk",
                    clang, linker, wasm], check=True)
    trace = tmp_path / "draw.trace"
    trace.write_text("""frame 30
observe
event 4 1 0
frame 30
pixel-changed 0 0 f81f
observe
event 4 2 0
frame 30
pixel-changed 1 127 f81f
observe
event 4 3 0
frame 30
pixel-changed 127 127 f800
observe
event 4 4 0
frame 30
pixel-changed 110 80 07e0
""")
    for args in ([], [trace]):
        subprocess.run([checker, wasm, *args], check=True, timeout=20)

    # An overrun through the raw API must fail even if the SDK's own counters fit.
    for key, name, limit, reason in [(5, "drawCalls", 128, b"drawing operation limit"),
                                      (6, "drawPixels", 1228800, b"drawing area limit")]:
        trace.write_text(f"event 4 {key} 0\nframe 16\n")
        subprocess.run([checker, wasm, trace], check=True, timeout=20)
        profile = os.getenv("PETUI_TEST_PROFILE") == "1"
        if profile:
            report = json.loads(subprocess.check_output([checker, "--profile", wasm, trace], timeout=20))
            assert report["peaks"][name] == {"used": limit, "limit": limit, "callback": 2}
        trace.write_text(f"event 4 {key} 0\nframe 17\n")
        for flags in ([[], ["--profile"]] if profile else [[]]):
            result = subprocess.run([checker, *flags, wasm, trace], capture_output=True, timeout=20)
            assert result.returncode and not result.stdout and reason in result.stderr
