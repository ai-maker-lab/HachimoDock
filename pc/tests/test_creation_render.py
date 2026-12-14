"""Vector compiler, native budget scheduler and end-to-end P4 interpreter checks."""
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

PETUI = Path(__file__).resolve().parents[1] / "skills/petui"
COMPILER = PETUI / "scripts/prepare_art.py"
SPEC = importlib.util.spec_from_file_location("prepare_art", COMPILER)
art = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(art)

BADGE = {
    "name": "badge", "width": 64, "height": 48,
    "layers": [
        {"fill": "#12cd98", "path": [
            ["M", 0, 0], ["L", 64, 0], ["L", 64, 16],
            ["C", 64, 32, 40, 44, 32, 48], ["C", 24, 44, 0, 32, 0, 16], ["Z"],
            ["M", 16, 8], ["L", 48, 8], ["Q", 32, 48, 16, 8], ["Z"]]},
        {"fill": "#f66a99", "path": [
            ["M", 0, 0], ["L", 64, 0], ["L", 64, 4], ["L", 0, 4], ["Z"]]},
    ],
}


def test_art_limits_and_output(tmp_path):
    for override in [{"name": "bad\n#define X"}, {"name": "int"}, {"name": "hachi_save"},
                     {"width": True}, {"height": 481}, {"layers": []}, {"layers": [None]},
                     {"layers": BADGE["layers"] * 17}, {"external": "asset"}]:
        with pytest.raises(ValueError):
            art.compile_art({**BADGE, **override})
    for path in [[["M", 0, 0], ["L", 2, 4]], [["Z"]], [["M", 0, 0], ["Z"]],
                 [["M", float("nan"), 0], ["Z"]], [["M", 0, 0], ["M", 0, 0], ["Z"]],
                 [["M", 0, 0], ["Q", 4, 2], ["Z"]], [["M", 0, 0], ["L", 4097, 5], ["Z"]],
                 [["M", 0, 0]] + [["C", 0, 4096, 4, -4096, 0, 0]] * 32 + [["Z"]]]:
        with pytest.raises(ValueError):
            art.compile_art({**BADGE, "layers": [{"fill": "#123456", "path": path}]})
    with pytest.raises(ValueError, match="64 KiB"):
        art.encode(bytearray([1, 2] * 65536), 127, [0])
    src, header = tmp_path / "art.json", tmp_path / "art.h"
    run = [sys.executable, COMPILER, src, header]
    for data in ['{"width":1,"width":2}', " " * (art.MAX_JSON + 1)]:
        src.write_text(data)
        assert subprocess.run(run, capture_output=True, timeout=5).returncode
        assert not header.exists()
    src.write_text(json.dumps(BADGE))
    result = json.loads(subprocess.check_output(run, timeout=5))
    assert result["name"] == "badge" and result["spriteBytes"] <= 512
    assert header.read_text() == art.make_header(*art.compile_art(BADGE))
    header.write_text("existing")
    assert subprocess.run(run, capture_output=True, timeout=5).returncode
    assert header.read_text() == "existing"


def test_batch_policy(tmp_path):
    cc = shutil.which("clang") or shutil.which("cc")
    if not cc:
        pytest.skip("requires a native C compiler")
    src = tmp_path / "batch.c"
    src.write_text(r'''
#include "hachi_render.h"
#include <assert.h>
#include <limits.h>
static unsigned calls;
static int order[16], widths[16];
void hachi_sprite(int x, int y, int w, int h, const uint8_t *data, unsigned bytes) {
    (void)y; (void)h;
    assert(data && bytes && calls < 16);
    order[calls] = x;
    widths[calls++] = w;
}
int main(void) {
    const uint8_t stub[5] = {1, 0, 0, 0, 2};
    const hachi_art_t art = {16, 16, 5, stub}, lite = {8, 8, 5, stub};
    hachi_render_job_t jobs[] = {
        {&art, &lite, 1, 1, HACHI_RENDER_DECOR},
        {&art, &lite, 2, 2, HACHI_RENDER_NORMAL},
        {&art, &lite, 3, 3, HACHI_RENDER_REQUIRED},
        {&art, &lite, 4, 4, HACHI_RENDER_REQUIRED}
    };
    hachi_render_stats_t stats = {0,0,0,11};
    hachi_draw_t d = hachi_draw_begin();
    assert(!hachi_render_batch(&d, jobs, 17, 0, &stats));
    assert(!hachi_render_batch(&d, jobs, 4, 127, &stats));
    assert(!calls && !d.ops && !d.area && stats.decoded == 11);
    assert(hachi_render_batch(&d, jobs, 4, 320, &stats));
    assert(stats.full == 4 && stats.reduced == 8 && stats.skipped == 3);
    assert(stats.decoded == 320 && d.area == 320 && calls == 2);
    assert(order[0] == 3 && widths[0] == 16 && order[1] == 4 && widths[1] == 8);
    calls = 0;
    d.ops = 125;
    assert(hachi_render_batch(&d, jobs, 4, 1024, &stats));
    assert(stats.full == 14 && stats.skipped == 1 && !stats.reduced);
    assert(order[0] == 2 && order[1] == 3 && order[2] == 4);
    assert(calls == 3 && d.ops == 128 && d.area == 1088);
    assert(!hachi_render_batch(&d, jobs, 4, 1024, &stats) && calls == 3);
    d = hachi_draw_begin();
    d.area = HACHI_DRAW_AREA - 127;
    assert(!hachi_render_batch(&d, jobs, 4, UINT_MAX, &stats));
    assert(!d.ops && d.area == HACHI_DRAW_AREA - 127 && calls == 3);
    d.area = HACHI_DRAW_AREA - 128;
    assert(hachi_render_batch(&d, jobs, 4, UINT_MAX, &stats));
    assert(stats.reduced == 12 && stats.skipped == 3 && d.area == HACHI_DRAW_AREA);
    d = hachi_draw_begin();
    calls = 0;
    assert(hachi_render_art(&d, INT_MIN, INT_MAX, &art));
    assert(hachi_render_art(&d, INT_MAX, INT_MIN, &art));
    assert(!calls && !d.ops && !d.area);
    jobs[2].x = -12;
    assert(!hachi_render_batch(&d, &jobs[2], 1, 255, &stats));
    assert(hachi_render_batch(&d, &jobs[2], 1, 256, &stats));
    assert(stats.decoded == 256 && d.area == 64 && calls == 1);
    hachi_draw_clip(&d, 4, 4, 16, 16);
    assert(!hachi_render_art(&d, 3, 4, &art) && calls == 1);
    assert(!hachi_render_batch(&d, jobs, 4, UINT_MAX, &stats));
    assert(hachi_render_art(&d, 20, 4, &art) && calls == 1);
    assert(hachi_render_art(&d, 4, 4, &art) && calls == 2);
    assert(!hachi_render_art(&d, 4, 4, &(hachi_art_t){1,1,4,stub}));
    assert(!hachi_render_art(&d, 4, 4, &(hachi_art_t){1,1,65537,stub}));
    assert(!hachi_render_art(&d, 4, 4, &(hachi_art_t){UINT_MAX,1,1,stub}));
    assert(!hachi_render_art(&d, 4, 4, &(hachi_art_t){1,1,1,0}));
    return 0;
}
''')
    exe = tmp_path / "batch"
    subprocess.run([cc, "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-attributes",
                    "-I", PETUI / "sdk", src, "-o", exe], check=True)
    subprocess.run([exe], check=True, timeout=10)


def test_art_wamr_equivalence(tmp_path):
    clang, ld, check = (os.getenv(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK"))
    if not all((clang, ld, check)):
        pytest.skip("requires clang, wasm-ld and the PetUI checker")
    asset = art.compile_art(BADGE)
    (tmp_path / "badge.h").write_text(art.make_header(*asset))
    blob = tmp_path / "badge.bin"
    blob.write_bytes(asset[-1])
    subprocess.run([check, "--sprite", "64", "48", blob], timeout=10, check=True)
    trace = tmp_path / "bench.trace"
    trace.write_text("frame 33\n")
    reports = {}

    def render(name, code):
        src = tmp_path / (name + ".c")
        src.write_text('''#include "hachi.h"
void hachi_init(void) { hachi_canvas640(); }
void hachi_event(int a,int b,int c) { (void)a; (void)b; (void)c; }
''' + code)
        wasm = src.with_suffix(".wasm")
        subprocess.run([sys.executable, PETUI / "scripts/compile_wasm.py", src, PETUI / "sdk",
                        clang, ld, wasm], timeout=100, check=True)
        replies = subprocess.check_output([check, wasm, "--serve"], timeout=15,
                                          input=b"clock 0 0\nframe 33\n").splitlines()
        runs = json.loads(replies[-1])["runs"]
        if os.getenv("PETUI_TEST_PROFILE") == "1":
            raw = json.loads(subprocess.check_output([check, "--profile", wasm, trace], timeout=15))
            reports[name] = {"wasmBytes": wasm.stat().st_size, **{
                k: raw["peaks"][k]["used"] for k in ("drawCalls", "drawPixels")}}
        return runs

    # Slow reference submits one opaque horizontal run at a time, same colors and geometry.
    raw = bytearray([1]) * (64 * 48)
    for n, layer in enumerate(BADGE["layers"], 2):
        art.paint(raw, 64, 48, art.flatten(layer["path"], 4096), n)
    assert raw[1] == 3 and raw[10 * 64 + 32] == 1 and raw[40 * 64 + 32] == 2
    span = []
    for y in range(48):
        x = 0
        while x < 64:
            i = y * 64 + x
            end = x + 1
            while end < 64 and raw[i] == raw[y * 64 + end]:
                end += 1
            if raw[i] != 1:
                span.append(f"{{{x},{y},{end - x},{raw[i]}}}")
            x = end
    expected = render("spans", '''
static const uint8_t rows[][4] = {''' + ",".join(span) + '''};
void hachi_frame(int dt) {
    (void)dt;
    for (unsigned i = 0; i < sizeof(rows) / sizeof(rows[0]); ++i)
        hachi_rect(rows[i][0], rows[i][1], rows[i][2], 1, rows[i][3]==2 ? 0x12cd98 : 0xf66a99);
}
''')
    optimized = render("sprite", '''
#include "badge.h"
void hachi_frame(int dt) {
    (void)dt;
    hachi_draw_t d = hachi_draw_begin();
    if (!hachi_render_art(&d, 0, 0, &badge)) __builtin_trap();
}
''')
    assert sum(expected[::2]) == 640 * 480 and expected == optimized
    assert render("batch", '''
#include "badge.h"
void hachi_frame(int dt) {
    (void)dt;
    hachi_draw_t d = hachi_draw_begin();
    hachi_render_job_t jobs[HACHI_RENDER_MAX];
    hachi_render_stats_t stats;
    for (int i = 0; i < HACHI_RENDER_MAX; ++i)
        jobs[i] = (hachi_render_job_t){&badge, 0, i, i, i ? HACHI_RENDER_NORMAL : HACHI_RENDER_REQUIRED};
    if (!hachi_render_batch(&d, jobs, HACHI_RENDER_MAX, 3072, &stats) ||
        stats.full != 1 || stats.skipped != 65534 || stats.decoded != 3072) __builtin_trap();
}
''') == expected
    clipped = render("clipped", '''
#include "badge.h"
void hachi_frame(int dt) {
    (void)dt;
    hachi_draw_t d = hachi_draw_begin();
    if (!hachi_draw_rect(&d, 0, 0, 640, 480, 0xffffff) ||
        !hachi_render_art(&d, -7, 460, &badge) || d.area != 640 * 480 + 57 * 20) __builtin_trap();
}
''')
    screen = [pixel for count, pixel in zip(clipped[::2], clipped[1::2]) for _ in range(count)]
    assert screen[470 * 640 + 25] == 0xffff  # inner hole preserves the existing background
    assert screen[460 * 640] == 0xf353 and screen[460 * 640 + 57] == 0xffff
    if reports:
        assert reports["spans"]["drawCalls"] == len(span) > 48
        assert reports["sprite"]["drawCalls"] == reports["batch"]["drawCalls"] == 1
        assert reports["sprite"]["drawPixels"] == 3072
        assert reports["spans"]["drawPixels"] == sum(1 for p in raw if p > 1)
        print(json.dumps(reports))
