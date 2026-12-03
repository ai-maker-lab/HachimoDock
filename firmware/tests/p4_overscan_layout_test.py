"""Overscan fill layout: scale fills the display (no black bars), source is centre-cropped.

The old fit_layout used min(scale_x, scale_y) which left 12 px letter-box bars on
448×336 sources. The new layout uses max(ceiling scale_x, ceiling scale_y) and
centre-crops the source block so the scaled image covers the full 640×480 display.

No RTOS, PPA, or renderer globals.
"""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def compile_run(tmp_path, code, name):
    source = tmp_path / (name + ".c")
    source.write_text(code)
    exe = tmp_path / name
    subprocess.run(
        [
            "cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
            "-Wno-unused-function",
            "-fsanitize=address,undefined",
            "-I", str(ROOT / "main"),
            str(source), "-o", str(exe),
        ],
        check=True,
    )
    subprocess.run([str(exe)], check=True, timeout=35)


LAYOUT_IMPL = r"""
#include <assert.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#define PET_P4_UI_WIDTH  640
#define PET_P4_UI_HEIGHT 480

/* Verbatim copy of the new asset_fit_layout from pet_p4_renderer.c. */
static bool asset_fit_layout(int src_w, int src_h,
    int *dst_x, int *dst_y, int *dst_w, int *dst_h, float *out_scale) {
  if (src_w <= 0 || src_h <= 0 || !dst_x || !dst_y || !dst_w || !dst_h) return false;
  uint32_t scale_x_sixteenths =
    ((uint32_t)PET_P4_UI_WIDTH  * 16U + (uint32_t)src_w - 1U) / (uint32_t)src_w;
  uint32_t scale_y_sixteenths =
    ((uint32_t)PET_P4_UI_HEIGHT * 16U + (uint32_t)src_h - 1U) / (uint32_t)src_h;
  uint32_t scale_sixteenths =
    scale_x_sixteenths > scale_y_sixteenths ? scale_x_sixteenths : scale_y_sixteenths;
  if (scale_sixteenths == 0) return false;
  if (scale_sixteenths > 255U) scale_sixteenths = 255U;
  int blk_w = (int)(((uint32_t)PET_P4_UI_WIDTH  * 16U + scale_sixteenths - 1U) / scale_sixteenths);
  int blk_h = (int)(((uint32_t)PET_P4_UI_HEIGHT * 16U + scale_sixteenths - 1U) / scale_sixteenths);
  if (blk_w > src_w) blk_w = src_w;
  if (blk_h > src_h) blk_h = src_h;
  *dst_x = (int)((uint32_t)src_w - (uint32_t)blk_w) / 2;
  *dst_y = (int)((uint32_t)src_h - (uint32_t)blk_h) / 2;
  *dst_w = blk_w;
  *dst_h = blk_h;
  if (out_scale) *out_scale = (float)scale_sixteenths / 16.0f;
  return true;
}
"""


def test_exact_match_passthrough(tmp_path):
    """640x480 source: no cropping, no scaling artefact."""
    compile_run(tmp_path, LAYOUT_IMPL + r"""
int main(void) {
    int cx, cy, bw, bh; float sc;
    assert(asset_fit_layout(640, 480, &cx, &cy, &bw, &bh, &sc));
    assert(cx == 0 && cy == 0);
    assert(bw == 640 && bh == 480);
    return 0;
}
""", "layout_exact")


def test_448x336_no_black_bars(tmp_path):
    """448x336 previously produced 12-px letter-box bars; now must fill."""
    compile_run(tmp_path, LAYOUT_IMPL + r"""
int main(void) {
    int cx, cy, bw, bh; float sc;
    assert(asset_fit_layout(448, 336, &cx, &cy, &bw, &bh, &sc));
    /* Crop region is within source bounds */
    assert(cx >= 0 && cy >= 0);
    assert(bw > 0 && bh > 0);
    assert(cx + bw <= 448 && cy + bh <= 336);
    /* Centre-crop: left/right offsets equal (or differ by 1 due to int division) */
    int right_margin = 448 - bw - cx;
    assert(cx == right_margin || cx == right_margin + 1 || cx == right_margin - 1);
    /* Scaled block must cover full display (overscan, not letter-box) */
    int scaled_w = (int)((float)bw * sc + 0.5f);
    int scaled_h = (int)((float)bh * sc + 0.5f);
    printf("448x336 -> crop=%dx%d@%d,%d scale=%.4f scaled=%dx%d\n",
           bw, bh, cx, cy, (double)sc, scaled_w, scaled_h);
    assert(scaled_w >= 640);
    assert(scaled_h >= 480);
    return 0;
}
""", "layout_448")


def test_384x288_fills_display(tmp_path):
    """384x288 — another common MJPEG tier must also fill."""
    compile_run(tmp_path, LAYOUT_IMPL + r"""
int main(void) {
    int cx, cy, bw, bh; float sc;
    assert(asset_fit_layout(384, 288, &cx, &cy, &bw, &bh, &sc));
    int scaled_w = (int)((float)bw * sc + 0.5f);
    int scaled_h = (int)((float)bh * sc + 0.5f);
    printf("384x288 -> crop=%dx%d@%d,%d scale=%.4f scaled=%dx%d\n",
           bw, bh, cx, cy, (double)sc, scaled_w, scaled_h);
    assert(scaled_w >= 640);
    assert(scaled_h >= 480);
    return 0;
}
""", "layout_384")


def test_wide_source_crops_height(tmp_path):
    """Wider-than-4:3 source (e.g. 640x360 widescreen) crops top+bottom."""
    compile_run(tmp_path, LAYOUT_IMPL + r"""
int main(void) {
    int cx, cy, bw, bh; float sc;
    assert(asset_fit_layout(640, 360, &cx, &cy, &bw, &bh, &sc));
    /* Horizontal scale wins (wider aspect needs smaller height crop) */
    assert(bw <= 640 && bh <= 360);
    assert(bw > 0 && bh > 0);
    int scaled_w = (int)((float)bw * sc + 0.5f);
    int scaled_h = (int)((float)bh * sc + 0.5f);
    printf("640x360 -> crop=%dx%d@%d,%d scale=%.4f scaled=%dx%d\n",
           bw, bh, cx, cy, (double)sc, scaled_w, scaled_h);
    assert(scaled_w >= 640);
    assert(scaled_h >= 480);
    return 0;
}
""", "layout_wide")


def test_crop_is_centred(tmp_path):
    """Left and right crop margins (and top/bottom) must be symmetric."""
    compile_run(tmp_path, LAYOUT_IMPL + r"""
int main(void) {
    const int sizes[][2] = {{448,336},{384,288},{512,384},{320,240},{640,360}};
    for (int i = 0; i < 5; i++) {
        int src_w = sizes[i][0], src_h = sizes[i][1];
        int cx, cy, bw, bh; float sc;
        assert(asset_fit_layout(src_w, src_h, &cx, &cy, &bw, &bh, &sc));
        int rx = src_w - bw - cx;
        int ry = src_h - bh - cy;
        /* Allow off-by-one from integer halving */
        assert(cx - rx >= -1 && cx - rx <= 1);
        assert(cy - ry >= -1 && cy - ry <= 1);
    }
    return 0;
}
""", "layout_centred")


def test_block_within_source_bounds(tmp_path):
    """block_offset + block_size must never exceed source dimensions."""
    compile_run(tmp_path, LAYOUT_IMPL + r"""
int main(void) {
    const int sizes[][2] = {{448,336},{384,288},{640,480},{320,240},{800,600},{256,192}};
    for (int i = 0; i < 6; i++) {
        int src_w = sizes[i][0], src_h = sizes[i][1];
        int cx, cy, bw, bh; float sc;
        if (!asset_fit_layout(src_w, src_h, &cx, &cy, &bw, &bh, &sc)) continue;
        assert(cx >= 0 && cy >= 0);
        assert(cx + bw <= src_w);
        assert(cy + bh <= src_h);
        (void)sc;
    }
    return 0;
}
""", "layout_bounds")
