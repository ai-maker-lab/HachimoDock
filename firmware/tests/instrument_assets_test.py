"""Exact decoded pixels and bounded renderer cache, not visual-quality guesses."""
from pathlib import Path
import struct
import subprocess
import sys
import zlib

ROOT = Path(__file__).resolve().parents[1]

def test_instrument_assets_lossless_and_space_saved():
    subprocess.run([sys.executable, str(ROOT / "tools/compress_instrument_assets.py"), "--check"], check=True)
    original = packed = 0
    for name, dimensions in [("body", (320, 244)), ("mallet", (160, 163))]:
        stem = ROOT / f"assets/instruments/wooden_fish_{name}"
        raw, compressed = stem.with_suffix(".bin").read_bytes(), stem.with_suffix(".deflate").read_bytes()
        assert zlib.decompress(compressed) == raw
        assert struct.unpack("<HH", raw[:4]) == dimensions
        assert len(raw) == 4 + dimensions[0] * dimensions[1] * 3
        original += len(raw)
        packed += len(compressed)
    assert original - packed > 250000
    renderer = (ROOT / "main/pet_p4_renderer.c").read_text()
    assert "tinfl_decompressor *inflater=heap_caps_calloc" in renderer
    assert "consumed!=size||decoded!=expected" in renderer
    assert 'if(strcmp(page,"app"))instrument_release();' in renderer
    assert 'if (!app || !app->active) {\n    instrument_release();' in renderer
    assert 'if (!app->instrument) instrument_release();' in renderer


def test_layer_sampling_and_blending_match_integer_coordinates(tmp_path):
    """Compare the production row walker with direct sampling, including clipped edges."""
    renderer = (ROOT / "main/pet_p4_renderer.c").read_text()
    start = renderer.index("static void instrument_layer(")
    layer = renderer[start:renderer.index("\n}", start) + 2]
    harness = tmp_path / "layer.c"
    harness.write_text(r"""
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#define PET_P4_UI_WIDTH 640
#define PET_P4_UI_HEIGHT 480
static uint16_t g_framebuffer[640*480];
""" + layer + r"""
static uint8_t image[4 + 320*244*3];
int main(int argc, char **argv) {
  for (int layer = 1; layer < argc; layer++) {
    FILE *input = fopen(argv[layer], "rb");
    assert(input);
    size_t size = fread(image, 1, sizeof(image), input);
    fclose(input);
    int w = image[0] | (image[1] << 8), h = image[2] | (image[3] << 8);
    assert(size == 4 + w*h*3);
    const int heights[] = {1, 91, 163, 214, 244, 289, 292, 297, 301};
    for (unsigned i = 0; i < sizeof(heights)/sizeof(heights[0]); ++i) {
      int height = heights[i], width = w*height/h;
      int x = i%3 == 0 ? -32 : i%3 == 1 ? 525 : 110;
      int y = i%3 == 0 ? 364 : i%3 == 1 ? -40 : 120;
      for (int j = 0; j < 640*480; ++j) g_framebuffer[j] = (uint16_t)(j * 197);
      instrument_layer(image, x, y, height);
      for (int j = 0; j < 640*480; ++j) {
        int dx = j%640 - x, dy = j/640 - y;
        unsigned bg = (uint16_t)(j * 197);
        unsigned expected = bg;
        if (dx >= 0 && dx < width && dy >= 0 && dy < height) {
          const uint8_t *p = image + 4 + (dy*h/height*w + dx*w/width)*3;
          unsigned fg = p[0] | (p[1] << 8), a = p[2];
          expected = 0;
          for (int shift = 0; shift < 16; shift += shift == 5 ? 6 : 5) {
            unsigned mask = shift == 5 ? 63 : 31;
            unsigned sum = ((fg >> shift) & mask)*a + ((bg >> shift) & mask)*(255-a);
            expected |= (sum/255) << shift;
          }
        }
        assert(g_framebuffer[j] == expected);
      }
    }
  }
}
""")
    exe = tmp_path / "layer"
    subprocess.run(["cc", "-std=c11", "-O2", str(harness), "-o", str(exe)], check=True)
    subprocess.run([str(exe), *(str(ROOT / f"assets/instruments/wooden_fish_{name}.bin")
                                for name in ("body", "mallet"))], check=True)
