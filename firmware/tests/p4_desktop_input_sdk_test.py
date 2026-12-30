"""Compile a real input guest, then verify delivery and capability gating in WAMR."""
from pathlib import Path
import os
import subprocess
import sys

import pytest


@pytest.mark.parametrize("flags", [0, 1, 2, 3])
def test_desktop_input_guest(tmp_path, flags):
    tools = [os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("configure the PetUI compiler, linker and native checker")
    sdk = Path(__file__).resolve().parents[2] / "pc/skills/petui"
    path = tmp_path / "input.c"
    path.write_text((f"#define HACHI_DESKTOP_INPUT {flags}\n" if flags else "") + r'''
#include "hachi.h"
static hachi_input_text_t line;
static int taps, beats, complete;
void hachi_init(void) { hachi_canvas640(); }
void hachi_event(int type, int a, int b) {
    if (type == HACHI_DESKTOP_ACTIVITY) { taps += a; beats += a == 0; }
    if (type == HACHI_DESKTOP_TEXT && hachi_input_text_push(&line, a, b)) ++complete;
}
void hachi_frame(int dt) {
    (void)dt;
    hachi_rect(0, 0, 2, 2, 0);
    if (beats == 1 && taps == 5) hachi_text(20, 20, 16, 0xffffff, "five", 4);
    if (complete == 1) hachi_text(20, 50, 16, 0xffffff, line.utf8, line.size);
}
''', encoding="utf8")
    module = tmp_path / "app.wasm"
    subprocess.run([sys.executable, sdk / "scripts/compile_wasm.py", path, sdk / "sdk",
                    *tools[:2], module], check=True, timeout=30)
    trace = tmp_path / "input.trace"

    def verify(events, accept):
        trace.write_text("frame 20\n" + events, encoding="utf8")
        result = subprocess.run([tools[2], module, trace], capture_output=True, timeout=10)
        assert (result.returncode == 0) == bool(accept), result.stderr

    verify("desktop-activity 0\ndesktop-activity 5\nframe 33\ntext five\n", flags & 1)
    verify("desktop-text 猫🐾abc\nframe 33\ntext 猫🐾abc\n", flags & 2)
    verify("desktop-activity 9\n", False)
    verify("desktop-text " + "猫" * 65 + "\n", False)
    if flags:
        # A duplicate declaration must fail before guest initialization.
        raw = module.read_bytes()
        i = raw.index(b"hachi-input-v1")
        module.write_bytes(raw + b"\x00\x10\x0e" + raw[i:i+15])
        verify("frame 20\n", False)
