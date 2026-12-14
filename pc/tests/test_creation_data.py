"""Ring buffers and native text, including real WAMR replay with the other headers."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

TESTS = Path(__file__).resolve().parent
SKILL = TESTS.parent / "skills/petui"


def test_series_and_labels(tmp_path):
    cc = shutil.which("clang") or shutil.which("cc")
    if not cc:
        pytest.skip("requires C11 compiler")
    exe = tmp_path / "data"
    subprocess.run([cc, "-Wno-attributes", "-Wall", "-Wextra", "-Werror", "-std=c11", "-O2",
                    "-I", SKILL / "sdk", "-x", "c", "-", "-o", exe], encoding="utf8", check=True, input=r"""
#include "hachi_data.h"
#include <assert.h>
#include <string.h>
int main(void) {
    hachi_series_t s = {0};
    hachi_stats_t r;
    int32_t v;
    int16_t chart[64];
    assert(!hachi_series_stats(&s, 12, &r));
    assert(!hachi_series_get(&s, 0, &v));
    assert(!hachi_series_plot(&s, chart, 64));
    for (int i = 0; i < 400; ++i) {
        hachi_series_push(&s, i);
        unsigned n = i < 64 ? (unsigned)i + 1 : 64;
        assert(hachi_series_stats(&s, 64, &r) && s.count == n);
        assert(r.max == i && r.min == i + 1 - (int)n);
        assert(r.sum == (int64_t)(r.min + r.max) * n / 2 && r.change == n - 1);
        for (unsigned j = 0; j < n; ++j)
            assert(hachi_series_get(&s, j, &v) && v == r.min + (int)j);
        assert(!hachi_series_get(&s, n, &v));
    }
    assert(hachi_series_stats(&s, 3, &r) && r.mean == 398);
    hachi_series_clear(&s);
    assert(!hachi_series_stats(&s, 1, &r));
    for (unsigned i = 0; i < 64; ++i) hachi_series_push(&s, INT32_MAX);
    assert(hachi_series_stats(&s, 256, &r) && r.sum == 64LL * INT32_MAX);
    assert(hachi_series_plot(&s, chart, 64) == 64 && !chart[63]);
    hachi_series_push(&s, INT32_MIN);
    assert(hachi_series_stats(&s, 2, &r) && r.change == -4294967295LL && r.mean == 0);
    chart[2] = 123;
    assert(hachi_series_plot(&s, chart, 2) == 2 && chart[0] == 32767 && !chart[1] && chart[2] == 123);
    assert(!hachi_series_plot(&s, chart, 0));
    hachi_label_t line = {0};
    assert(!hachi_label_append(&line, "", 0));
    assert(hachi_label_fixed(&line, INT64_MIN, 9));
    assert(!strcmp(line.bytes, "-9223372036.854775808"));
    assert(hachi_label_append(&line, " 元 ", 5));
    assert(hachi_label_fixed(&line, -6, 2));
    assert(!strcmp(line.bytes, "-9223372036.854775808 元 -0.06"));
    assert(!hachi_label_fixed(&line, 1, 10));
    assert(!hachi_label_append(&line, "中", 2));
    assert(!hachi_label_append(&line, "a\nb", 3));
    assert(!hachi_label_append(&line, "\xC0\x80", 2));
    assert(!hachi_label_append(&line, "\xED\xA0\x80", 3));
    assert(!hachi_label_append(&line, "\xF4\x90\x80\x80", 4));
    assert(!hachi_label_append(&line, "a", UINT32_MAX));
    assert(!strcmp(line.bytes, "-9223372036.854775808 元 -0.06"));
    line = (hachi_label_t){0};
    assert(hachi_label_fixed(&line, 0, 0));
    for (int i = 0; i < 42; ++i) assert(hachi_label_append(&line, "界", 3));
    assert(!hachi_label_append(&line, "a", 1));
    assert(line.length == 127 && !line.bytes[127]);
    return 0;
}
""")
    subprocess.run([exe], check=True)


def test_creation_replay_and_profile(tmp_path):
    clang, ld, checker = (os.getenv(key) for key in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK"))
    if not all((clang, ld, checker)):
        pytest.skip("requires the PetUI compiler, linker and checker")
    wasm = tmp_path / "probe.wasm"
    trace = tmp_path / "probe.trace"
    source = TESTS / "fixtures/creation_probe.c"
    # The CLI integration test separately resolves the physical input through buttons.json.
    trace.write_text(source.with_suffix(".trace").read_text(encoding="utf8").replace(
        "input button.sw1.short_press", "event 4 5 0"), encoding="utf8")
    subprocess.run([sys.executable, SKILL / "scripts/compile_wasm.py", source, SKILL / "sdk",
                    clang, ld, wasm], check=True, timeout=100)
    for args in [[], [trace]]:
        subprocess.run([checker, wasm, *args], check=True, timeout=15)
    if os.getenv("PETUI_TEST_PROFILE") == "1":
        def run(*args):
            return json.loads(subprocess.check_output([checker, "--profile", wasm, *args], timeout=15))
        assert run()["frames"] == 132
        result = run(trace)
        assert result["events"] == 12 and result["frames"] == 16
        assert result["peaks"]["textWork"]["used"] == 2000
        assert result["peaks"]["drawCalls"]["used"] <= 40
        assert result["peaks"]["saveWrites"] == {"used": 1, "limit": 8, "callback": 6}
        trace.write_text("frame 10\ntext wrong\n", encoding="ascii")
        fail = subprocess.run([checker, "--profile", wasm, trace], capture_output=True, timeout=15)
        assert fail.returncode and not fail.stdout and b"expected visible text" in fail.stderr
        trace.write_text("# No callbacks\n", encoding="ascii")
        fail = subprocess.run([checker, "--profile", wasm, trace], capture_output=True, timeout=15)
        assert fail.returncode and not fail.stdout and b"at least one frame or event" in fail.stderr
