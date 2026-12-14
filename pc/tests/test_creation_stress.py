"""Replay eight composable SDK headers in one P4 WASM module, without installing it."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

TESTS = Path(__file__).resolve().parent
PETUI = TESTS.parent / "skills/petui"
FIXTURES = TESTS / "fixtures"


def sustained_trace(cycles):
    # Direct checker invocations need the numeric code for lab.a. The packaged
    # replay uses the physical binding, letting the authoring CLI resolve it.
    base = (FIXTURES / "creation_stress.trace").read_text(encoding="utf8")
    yield base.replace("input button.sw1.short_press", "event 4 5 0")
    for i in range(1, cycles + 1):
        # Move by seven rows, briefly preview an offset in the opposite direction
        # and cancel it. Only a key press can commit this cycle's new selection.
        first = 7 + i * 7
        yield f"""event 1 64 420
event 2 64 247
frame 16
event 3 64 70
frame 33
text 观测项目 {first + 7}
event 1 64 220
event 2 64 313
frame 80
event 6 64 313
frame 1
text 焦点 {first}
event 4 5 0
frame 16
text 选中 {first}
text 确认 {i + 2}
"""


def test_creation_combined_load(tmp_path):
    tools = [os.getenv(name) for name in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("requires the PetUI WASM toolchain")
    clang, linker, checker = tools
    source = tmp_path / "app.c"
    wasm = tmp_path / "stress.wasm"
    trace = tmp_path / "stress.trace"
    shutil.copyfile(FIXTURES / "creation_stress.c", source)
    art = json.loads(subprocess.check_output([
        sys.executable, PETUI / "scripts/prepare_art.py", FIXTURES / "creation_badge.json",
        tmp_path / "badge.h"], timeout=20))
    assert art["name"] == "badge" and art["width"] == art["height"] == 32
    assert 0 < art["spriteBytes"] < 512
    subprocess.run([sys.executable, PETUI / "scripts/compile_wasm.py", source, PETUI / "sdk",
                    clang, linker, wasm], timeout=120, check=True)
    subprocess.run([checker, wasm], check=True, timeout=20)
    cycles = 240
    trace.write_text("".join(sustained_trace(cycles)), encoding="utf8")
    subprocess.run([checker, wasm, trace], check=True, timeout=45)
    if os.getenv("PETUI_TEST_PROFILE") == "1":
        result = json.loads(subprocess.check_output([checker, "--profile", wasm, trace], timeout=45))
        assert result["frames"] == 7 + 5 * cycles
        assert result["events"] == 11 + 7 * cycles
        assert result["pendingFrames"] == 0
        peaks = result["peaks"]
        assert peaks["saveWrites"]["used"] == 5
        assert peaks["textLines"]["used"] == 12
        assert 40 <= peaks["drawCalls"]["used"] <= 50
        assert 500000 < peaks["drawPixels"]["used"] < 600000
        assert peaks["textWork"]["used"] > 30000
        assert all(peak["used"] <= peak["limit"] for peak in peaks.values())
