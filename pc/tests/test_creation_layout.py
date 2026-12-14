"""Compare the P4 layout SDK with the shipping font, viewport projection and WAMR."""
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import sys

import pytest

ROOT = Path(__file__).resolve().parents[2]
PETUI = ROOT / "pc/skills/petui"
GUIDE = PETUI / "references/creation-layout.md"


def native(tmp_path, source):
    cc = shutil.which("clang") or shutil.which("cc")
    if not cc:
        pytest.skip("requires a C11 compiler")
    exe = tmp_path / "layout"
    subprocess.run([cc, "-std=c11", "-Werror", "-Wall", "-Wextra", "-Wno-attributes", "-O2",
                    "-I", PETUI / "sdk", "-x", "c", "-", "-o", exe],
                   input=source, text=True, encoding="utf8", check=True, timeout=40)
    return subprocess.check_output([exe], timeout=15)


def test_layout_device_metrics(tmp_path):
    # Actual font16 advances with LVGL class kerning applied before rounding.
    font = (ROOT / "firmware/main/pet_p4_font_cn.c").read_text(encoding="utf8")
    assert re.search(r"\.kern_scale\s*=\s*16,", font)
    assert re.search(r"\.right_class_cnt\s*=\s*46,", font)
    widths = list(map(int, re.findall(r"\.adv_w = (\d+)", font)))

    def values(field):
        body = font.split(field + "[] =")[1].split("};")[0]
        return list(map(int, re.findall(r"-?\d+", body)))

    left, right, kern = map(values, ["kern_left_class_mapping", "kern_right_class_mapping",
                                     "kern_class_values"])
    ids = [*range(1, 96), 21119]
    assert all((v + 8) // 16 == (8 if i in (120, 121) else 16)
               for i, v in enumerate(widths) if i >= 97)
    assert all(i in ids for i, (a, b) in enumerate(zip(left, right)) if a or b)
    expected = bytearray()
    for i in ids:
        for j in ids + [0]:
            k = kern[(left[i] - 1) * 46 + right[j] - 1] if left[i] and right[j] else 0
            expected.append((widths[i] + k + 8) // 16)
    observed = native(tmp_path, r"""
#include "hachi_layout.h"
#include <stdio.h>
static unsigned cp(int i) { return i == 96 ? 0 : i == 95 ? 0xff0c : i + 32; }
int main(void) {
    for (int i = 0; i < 96; ++i)
        for (int j = 0; j <= 96; ++j)
            printf("%02x", (unsigned)hachi_layout_advance_(cp(i), cp(j)));
    return 0;
}
""")
    assert observed == expected.hex().encode("ascii")


def test_layout_bounds_and_input(tmp_path):
    native(tmp_path, r"""
#include "hachi_layout.h"
#include <assert.h>
#include <limits.h>
#include <string.h>

int main(void) {
    hachi_box_t screen = {0, 0, 640, 480}, boxes[32] = {{0}};
    hachi_track_t tracks[] = {{20,0}, {60,1}, {60,2}};
    assert(hachi_flex(screen, HACHI_ROW, 4, tracks, 3, boxes));
    assert(boxes[0].w == 20 && boxes[1].x == 24 && boxes[1].w == 224);
    assert(boxes[2].w == 388 && boxes[2].x + boxes[2].w == 640);
    assert(!hachi_flex(screen, HACHI_COLUMN, INT_MAX, tracks, 3, boxes));
    assert(!hachi_flex(screen, HACHI_COLUMN, 200, tracks, 3, boxes));
    assert(!hachi_flex(screen, HACHI_COLUMN, 0, tracks, INT_MIN, boxes));
    assert(boxes[1].x == 24);
    for (int i = 0; i < 32; ++i)
        assert(hachi_grid(screen, 8, 4, 5, i, &boxes[i]));
    assert(boxes[31].x + boxes[31].w == 640 && boxes[31].y + boxes[31].h == 480);
    assert(!hachi_grid(screen, INT_MAX, INT_MAX, INT_MAX, 1, boxes));
    assert(!hachi_grid(screen, 4, 8, 80, 1, boxes));
    assert(!hachi_grid((hachi_box_t){INT_MAX, 0, 10, 10}, 1, 1, 4, 0, boxes));
    assert(hachi_box_hit(boxes[0], 0, 0) && !hachi_box_hit(boxes[0], boxes[0].w, 0));

    hachi_label_t text = {0};
    assert(hachi_text_width("中文", 6, 19) == 38);
    assert(hachi_text_width("中A", 4, 17) == 29);
    assert(hachi_text_width("〝〞", 6, 16) == 16);
    assert(hachi_text_width("a", UINT_MAX, 16) < 0);
    assert(hachi_text_width("a", 1, 11) < 0);
    assert(hachi_text_fit(&text, "任务清单", 12, 16, 64) == 1);
    assert(hachi_text_fit(&text, text.bytes, text.length, 16, 44) == 2);
    assert(!strcmp(text.bytes, "任务...") && text.length == 9);
    assert(!hachi_text_fit(&text, "中", 3, 16, 8));
    assert(!hachi_text_fit(&text, "中\xc0\x80", 5, 16, 60));
    assert(!hachi_text_fit(&text, "中\xed\xa0\x80", 6, 16, 60));
    assert(!hachi_text_fit(&text, "\xf4\x90\x80\x80", 4, 16, 60));
    assert(!hachi_text_fit(&text, "中", 2, 16, 60));
    assert(!hachi_text_fit(&text, "换\n行", 7, 16, 60));
    assert(!strcmp(text.bytes, "任务..."));
    assert(hachi_text_wrap(&text, "你好，世界", 15, 16, 32) == 3 && !strcmp(text.bytes, "你"));
    assert(hachi_text_wrap(&text, "好，世界", 12, 16, 32) == 6 && !strcmp(text.bytes, "好，"));
    assert(hachi_text_wrap(&text, "世界\r\n", 8, 16, 32) == 8 && !strcmp(text.bytes, "世界"));
    assert(hachi_text_wrap(&text, "\n", 1, 16, 32) == 1 && !text.length);
    assert(!hachi_text_wrap(&text, "中", 3, 16, 15));
    char long_text[256];
    memset(long_text, 'i', sizeof(long_text));
    assert(hachi_text_wrap(&text, long_text, 256, 12, 640) == 127);
    assert(hachi_text_fit(&text, long_text, 256, 12, 640) == 2 && text.length == 127);
    assert(!strcmp(text.bytes + 124, "..."));

    hachi_controls_t c = {0};
    assert(hachi_controls_set(&c, 32, 8, UINT32_MAX - 2u));
    assert(hachi_controls_flags(&c, 1) == HACHI_DISABLED);
    assert(!hachi_controls_event(&c, HACHI_TOUCH_DOWN, 5, 5, 3));
    assert(hachi_controls_flags(&c, 2) == HACHI_PRESSED);
    assert(!hachi_controls_event(&c, HACHI_TOUCH_CANCEL, 0, 0, INT_MIN));
    assert(!hachi_controls_event(&c, HACHI_TOUCH_UP, 5, 5, 3));
    assert(!hachi_controls_event(&c, HACHI_KEY_DOWN, HACHI_RIGHT, 0, 0) && c.focus == 2);
    assert(hachi_controls_event(&c, HACHI_KEY_DOWN, HACHI_A, 0, 0) == 3);
    assert(!hachi_controls_event(&c, HACHI_KEY_DOWN, HACHI_DOWN, 0, 0) && c.focus == 10);
    assert(!hachi_controls_event(&c, HACHI_TOUCH_DOWN, 5, 5, 32));
    assert(hachi_controls_event(&c, HACHI_TOUCH_UP, 5, 5, 32) == 32);
    assert(hachi_controls_flags(&c, 31) == HACHI_FOCUSED);
    assert(hachi_controls_set(&c, 32, 8, 0) && c.focus == -1);
    assert(!hachi_controls_event(&c, HACHI_KEY_DOWN, HACHI_A, 0, 0));

    hachi_list_t l = {0};
    hachi_box_t box = {32, 50, 300, 159};
    int begin = -1, end = -1;
    assert(hachi_list_set(&l, box, 40, 65535));
    assert(hachi_list_focus(&l, 65534));
    assert(hachi_list_range(&l, &begin, &end) && begin == 65531 && end == 65535);
    assert(hachi_list_row(&l, begin, boxes) && boxes[0].y == 49);
    assert(!hachi_list_row(&l, begin - 1, boxes));
    assert(!hachi_list_set(&l, box, 1, 65536) && l.count == 65535);
    assert(!hachi_list_focus(&l, -1));
    assert(hachi_list_set(&l, box, 40, 0) && l.focus == -1);
    assert(hachi_list_range(&l, &begin, &end) && !begin && !end);
    assert(!hachi_list_event(&l, HACHI_KEY_DOWN, HACHI_A, 0));
    assert(hachi_list_set(&l, box, 40, 20) && l.focus == 0);
    assert(!hachi_list_event(&l, HACHI_TOUCH_DOWN, 60, 180));
    assert(!hachi_list_event(&l, HACHI_TOUCH_MOVE, 60, 80));
    assert(hachi_list_offset(&l) == 100 && l.offset == 0);
    assert(!hachi_list_event(&l, HACHI_TOUCH_CANCEL, 60, 80) && !hachi_list_offset(&l));
    assert(!hachi_list_event(&l, HACHI_TOUCH_DOWN, 60, 180));
    assert(!hachi_list_event(&l, HACHI_TOUCH_UP, 60, 80) && l.offset == 100 && l.focus == 3);
    assert(!hachi_list_event(&l, HACHI_TOUCH_DOWN, 60, 80));
    assert(hachi_list_set(&l, box, 40, 20));
    assert(!hachi_list_event(&l, HACHI_TOUCH_UP, 60, 80));
    assert(!hachi_list_event(&l, HACHI_TOUCH_DOWN, 60, 80));
    assert(hachi_list_event(&l, HACHI_TOUCH_UP, 60, 80) == 4);
    assert(!hachi_list_event(&l, HACHI_KEY_DOWN, HACHI_RIGHT, 0) && l.focus == 6);
    return 0;
}
""")


def test_layout_declarative_viewport_and_flex(tmp_path, monkeypatch):
    monkeypatch.syspath_prepend(str(PETUI / "scripts"))
    graphics = runpy.run_path(str(PETUI / "scripts/app_surface.py"))
    projection = runpy.run_path(str(PETUI / "scripts/app_viewport.py"))
    guide = GUIDE.read_text(encoding="utf8")
    surface = json.loads(guide.split("```json\n")[1].split("```")[0])
    assert graphics["graphics_errors"](surface) == []
    node = surface["elements"][0]
    assert projection["project"](surface, node, {"scroll": 0}) is None
    assert projection["hit"](surface, node, {"scroll": 48}, 16, 208)
    assert not projection["hit"](surface, node, {"scroll": 48}, 16, 256)
    assert not projection["hit"](surface, node, {"scroll": 48}, 15, 208)
    native(tmp_path, guide.split("```c\n")[2].split("```")[0] + r"""
#include <assert.h>
int main(void) {
    hachi_box_t boxes[6];
    hachi_controls_t c = {0};
    assert(make_buttons(boxes, &c));
    assert(hachi_controls_flags(&c, 2) == HACHI_DISABLED);
    assert(boxes[0].y == 72 && boxes[5].x + boxes[5].w == 624);
    return 0;
}
""")


def test_layout_replay(tmp_path):
    tools = [os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("requires the PetUI WASM toolchain")
    clang, linker, checker = tools
    source = tmp_path / "layout.c"
    wasm = tmp_path / "layout.wasm"
    trace = tmp_path / "layout.trace"
    snippet = GUIDE.read_text(encoding="utf8").split("```c\n")[1].split("```")[0]
    source.write_text(snippet.replace("void hachi_frame(", "static void list_frame(") + r"""
void hachi_frame(int ms) {
    list_frame(ms);
    hachi_label_t label;
    if (hachi_text_fit(&label, "任务清单", 12, 16, 44) != 2) __builtin_trap();
    hachi_text(16, 10, 16, 0xffffff, label.bytes, label.length);
    if (hachi_text_wrap(&label, "设备状态", 12, 20, 40) != 6) __builtin_trap();
    hachi_text(100, 10, 20, 0xffffff, label.bytes, label.length);
}
""", encoding="utf8")
    subprocess.run([sys.executable, PETUI / "scripts/compile_wasm.py", source, PETUI / "sdk",
                    clang, linker, wasm], timeout=120, check=True)
    trace.write_text("""frame 0
text 项目 1
text 任务...
text 设备
observe
event 1 80 200
event 2 80 152
frame 33
appeared 项目 5
event 6 80 152
frame 33
unchanged
event 1 80 200
event 3 80 152
frame 33
appeared 项目 5
observe
event 1 16 208
event 3 16 208
frame 33
appeared 已选 5
observe
event 4 4 0
event 4 5 0
frame 33
appeared 已选 6
""", encoding="utf8")
    for args in ([], [trace]):
        subprocess.run([checker, wasm, *args], check=True, timeout=20)
    if os.getenv("PETUI_TEST_PROFILE") == "1":
        result = json.loads(subprocess.check_output([checker, "--profile", wasm, trace], timeout=20))
        assert result["frames"] == 6 and result["events"] == 9
        assert result["peaks"]["textLines"]["used"] == 7
        assert result["peaks"]["drawCalls"]["used"] == 5
