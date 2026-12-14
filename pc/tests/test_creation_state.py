"""P4 save journal, frame-only numeric feeds and examples replayed through WAMR."""
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import zlib

import pytest

SKILL = Path(__file__).resolve().parents[1] / "skills/petui"


def native(tmp_path, program):
    cc = shutil.which("clang") or shutil.which("cc")
    if not cc:
        pytest.skip("requires a native C11 compiler")
    exe = tmp_path / "probe"
    subprocess.run([cc, "-std=c11", "-Wno-attributes", "-Wall", "-Wextra", "-Werror", "-O2",
                    "-I", SKILL / "sdk", "-x", "c", "-", "-o", exe],
                   input=program, encoding="utf8", check=True, timeout=30)
    subprocess.run([exe], check=True, timeout=10)


def wasm(tmp_path, topic, program):
    tools = [os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("requires the PetUI compiler, linker and WAMR checker")
    clang, linker, checker = tools
    code, module, trace = (tmp_path / f"probe.{ext}" for ext in ("c", "wasm", "trace"))
    doc = (SKILL / f"references/creation-{topic}.md").read_text(encoding="utf8")
    code.write_text(doc.split("```c\n")[1].split("```")[0] + program, encoding="utf8")
    subprocess.run([sys.executable, SKILL / "scripts/compile_wasm.py", code, SKILL / "sdk",
                    clang, linker, module], check=True, timeout=100)
    subprocess.run([checker, module], check=True, timeout=15)

    def replay(text):
        trace.write_text(text, encoding="utf8")
        subprocess.run([checker, module, trace], check=True, timeout=15)
        if os.getenv("PETUI_TEST_PROFILE") == "1":
            return json.loads(subprocess.check_output(
                [checker, "--profile", module, trace], timeout=15))
    return replay


def test_journal_recovery(tmp_path):
    native(tmp_path, r"""
#include "hachi_state.h"
#include <assert.h>
#include <string.h>

typedef struct { int data[8]; unsigned mask; } flash;
static flash f;
static int writes, cutoff = 5;
int hachi_load(int slot, int fallback) {
    assert(slot >= 0 && slot < 8);
    return f.mask & (1u << slot) ? f.data[slot] : fallback;
}
void hachi_save(int slot, int value) {
    assert(slot >= 0 && slot < 8);
    assert(++writes <= HACHI_STATE_MAX_WRITES);
    if (writes <= cutoff) {
        f.data[slot] = value;
        f.mask |= 1u << slot;
    }
}
int main(void) {
    hachi_state_t s = {0}, old;
    assert(hachi_state_read(&s) == HACHI_STATE_EMPTY);
    assert(!hachi_state_commit(0, 1, 2) && !hachi_state_commit(256, 1, 2));
    f.mask = 1; /* Legacy slot 0 has a real zero. Treat it as occupied. */
    assert(hachi_state_read(&s) < 0 && !hachi_state_commit(1, 1, 2) && !writes);
    for (cutoff = 0; cutoff <= 5; ++cutoff) {
        f = (flash){0}; writes = 0;
        assert(hachi_state_commit(1, 0, 0) && writes == 5);
        int r = hachi_state_read(&s);
        assert(r == (cutoff == 0 ? HACHI_STATE_EMPTY :
                     cutoff == 5 ? HACHI_STATE_OK : HACHI_STATE_INVALID));
    }
    cutoff = 5;
    writes = 0;
    assert(hachi_state_commit(1, 0, 0) && !writes);
    assert(hachi_state_read(&old) == HACHI_STATE_OK);
    assert(!hachi_state_rollback(1, 1));
    assert(!hachi_state_migrate(&old, 1, 2, 3));
    assert(!hachi_state_migrate(&old, 256, 2, 3));
    assert(!hachi_state_commit(2, 3, 4));
    assert(hachi_state_commit(1, INT32_MIN, INT32_MAX));
    assert(hachi_state_read(&s) == HACHI_STATE_OK);
    assert(s.generation == 1 && s.a == INT32_MIN && s.b == INT32_MAX);
    writes = 0;
    assert(!hachi_state_migrate(&old, 2, 7, 4) && !writes);
    flash good = f;
    for (int slot = 0; slot < 8; ++slot) {
        for (int bit = 0; bit <= 32; ++bit) {
            f = good;
            if (bit == 32) f.mask &= ~(1u << slot);
            else f.data[slot] ^= 1u << bit;
            assert(hachi_state_read(&s) == HACHI_STATE_RECOVERED);
            assert(s.generation == (slot < 4 ? 1 : 0));
        }
    }
    f = good;
    f.data[1] ^= 1; f.data[5] ^= 1;
    assert(hachi_state_read(&s) == HACHI_STATE_INVALID);
    assert(!hachi_state_migrate(&old, 2, 0, 0));
    assert(!hachi_state_commit(1, 0, 0) && !writes);
    f = good;
    assert(hachi_state_read(&old) == HACHI_STATE_OK);
    for (cutoff = 0; cutoff <= 5; ++cutoff) {
        f = good; writes = 0;
        assert(hachi_state_migrate(&old, 2, 90, -7));
        assert(hachi_state_read(&s) > 0);
        if (cutoff < 5) assert(s.version == 1 && s.a == INT32_MIN && s.b == INT32_MAX);
        else assert(s.version == 2 && s.a == 90 && s.b == -7);
    }
    cutoff = 5; writes = 0;
    assert(!hachi_state_commit(1, 90, -7));
    assert(!hachi_state_rollback(2, 2) && !hachi_state_rollback(1, 2));
    assert(hachi_state_rollback(2, 1) && writes == 1);
    assert(hachi_state_read(&s) == HACHI_STATE_RECOVERED && s.a == INT32_MIN);
    assert(!hachi_state_rollback(1, 1));
    for (int i = 2; i <= 65537; ++i) {
        writes = 0;
        assert(hachi_state_commit(1, i, -i));
        assert(hachi_state_read(&s) == HACHI_STATE_OK);
        assert(s.generation == (uint16_t)i && s.a == i && s.b == -i);
    }
    flash recent = f;
    writes = 0;
    assert(hachi_state_commit(1, 7, -3));
    writes = 0;
    assert(hachi_state_commit(1, 8, -4));
    memcpy(f.data, recent.data, 4 * sizeof(int));
    assert(hachi_state_read(&s) == HACHI_STATE_INVALID);
    return 0;
}
""")


def test_journal_on_wamr(tmp_path):
    replay = wasm(tmp_path, "state", r"""
void hachi_init(void) { hachi_canvas640(); }
void hachi_event(int ev, int key, int b) {
    (void)b;
    if (ev != HACHI_KEY_DOWN) return;
    if (key == HACHI_A) upgrade_settings();
    if (key == HACHI_B) hachi_state_rollback(2, 1);
    if (key == HACHI_RIGHT) confirm_settings(280, 3);
}
void hachi_frame(int ms) {
    (void)ms;
    hachi_state_t state;
    if (hachi_state_read(&state) > 0)
        hachi_rect(10, 10, 1, 1, state.version == 2 ? 0x00ff00 : 0xff0000);
}
""")
    tag = 0x48010000
    crc = zlib.crc32(struct.pack("<Iii", tag, 21, 3))
    signed = crc if crc <= 0x7fffffff else crc - (1 << 32)
    seed = f"seed-save 0 {tag}\nseed-save 1 21\nseed-save 2 3\nseed-save 3 {signed}\n"
    report = replay(seed + """frame 0
observe
event 4 5 0
frame 16
pixel-changed 10 10 07e0
slot-changed 5 210
observe
event 4 6 0
frame 16
pixel-changed 10 10 f800
slot-changed 4 0
observe
event 4 2 0
frame 16
unchanged
""")
    if report:
        assert report["peaks"]["saveWrites"] == {"used": 5, "limit": 8, "callback": 2}
    report = replay(seed + "seed-save 4 0\nseed-save 5 -7\nframe 0\nobserve\n"
                    "event 4 5 0\nframe 16\npixel-changed 10 10 07e0\n")
    if report:
        assert report["events"] == 1


def test_source_states(tmp_path):
    native(tmp_path, r"""
#include "hachi_source.h"
#include <assert.h>
#include <string.h>

static hachi_snapshot_t mono, clock, uv;
static hachi_agent_usage_t usage;
static hachi_weather_t weather;
static int host_status, monotonic_status = HACHI_READY;
int hachi_uv_read(hachi_snapshot_t *out) { *out = uv; return host_status; }
int hachi_clock_read(int kind, hachi_snapshot_t *out) {
    if (kind == HACHI_CLOCK_MONOTONIC) { *out = mono; return monotonic_status; }
    if (kind == HACHI_CLOCK_LOCAL) *out = clock;
    else if (kind == 3) memcpy(out, &usage, sizeof(usage));
    else if (kind == 4) memcpy(out, &weather, sizeof(weather));
    else assert(0);
    return host_status;
}
int main(void) {
    hachi_source_t s = {0};
    assert(hachi_source_poll(&s, HACHI_SOURCE_UPTIME, 0) == HACHI_READY);
    assert(s.has_value && s.value == 0 && s.unit == HACHI_UNIT_MS);
    assert(!hachi_source_poll(&s, HACHI_SOURCE_UTC, 0) && !s.has_value);
    assert(hachi_source_age(&s, 0) == UINT32_MAX);
    mono.time_ms = 1024;
    clock = (hachi_snapshot_t){1700000000000ULL, -330, 5};
    host_status = HACHI_READY;
    assert(hachi_source_poll(&s, HACHI_SOURCE_UTC, 0) == HACHI_READY);
    assert(s.value == 1700000000000LL && s.time_ms == clock.time_ms && s.received_ms == 1024);
    assert(hachi_source_age(&s, 1036) == 17 && hachi_source_age(&s, 1023) == UINT32_MAX);
    assert(hachi_source_age(&s, UINT64_MAX) == UINT32_MAX);
    assert(hachi_source_poll(&s, HACHI_SOURCE_OFFSET, 0) == HACHI_READY);
    assert(s.value == -330 && s.unit == HACHI_UNIT_MINUTE);
    clock.value = -841;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_OFFSET, 0) && !s.has_value && !s.value);
    uv = (hachi_snapshot_t){1700000000000ULL, 0, 20};
    assert(hachi_source_poll(&s, HACHI_SOURCE_UV, 0) == HACHI_READY);
    assert(s.unit == HACHI_UNIT_UV_INDEX && s.decimals == 2 && s.value == 0 && s.has_value);
    uv.age_ms = 1800001;
    assert(hachi_source_poll(&s, HACHI_SOURCE_UV, 0) == HACHI_STALE);
    uv.age_ms = 3600000;
    assert(hachi_source_poll(&s, HACHI_SOURCE_UV, 0) == HACHI_STALE);
    ++mono.time_ms;
    host_status = HACHI_UNAVAILABLE;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_UV, 1000));
    host_status = HACHI_READY;
    weather = (hachi_weather_t){1700000000000ULL, -275, 0, 4, 0};
    assert(hachi_source_poll(&s, HACHI_SOURCE_TEMPERATURE, 0) == HACHI_READY);
    assert(s.value == -275 && s.unit == HACHI_UNIT_CELSIUS && s.decimals == 2);
    mono.time_ms += 300;
    host_status = HACHI_UNAVAILABLE;
    assert(hachi_source_poll(&s, HACHI_SOURCE_TEMPERATURE, 300) == HACHI_STALE);
    assert(s.offline && s.has_value && s.value == -275 && s.time_ms == weather.forecast_ms);
    assert(hachi_source_age(&s, mono.time_ms) == 300);
    ++mono.time_ms;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_TEMPERATURE, 300));
    assert(!s.offline && !s.has_value && !s.value && !s.time_ms && !s.received_ms);
    host_status = HACHI_READY;
    assert(hachi_source_poll(&s, HACHI_SOURCE_WIND, 0) == HACHI_READY);
    assert(s.unit == HACHI_UNIT_MPS && s.decimals == 1 && !s.value && s.has_value);
    weather.wind_dmps = 65535;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_WIND, 1000) && !s.has_value);
    assert(hachi_source_poll(&s, HACHI_SOURCE_CONDITION, 0) == HACHI_READY);
    assert(s.value == 4 && s.unit == HACHI_UNIT_CONDITION);
    host_status = HACHI_UNAVAILABLE;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_WIND, 5000) && !s.has_value);
    host_status = HACHI_READY;
    usage = (hachi_agent_usage_t){5000000000ULL, 40};
    assert(hachi_source_poll(&s, HACHI_SOURCE_USAGE_TODAY, 0) == HACHI_READY);
    assert(s.value == 5000000000LL && s.unit == HACHI_UNIT_TOKEN && !s.time_ms);
    assert(hachi_source_poll(&s, HACHI_SOURCE_USAGE_MINUTE, 0) == HACHI_READY);
    assert(s.value == 40);
    usage.last60s = UINT64_MAX;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_USAGE_MINUTE, 1000) && !s.has_value);
    assert(hachi_source_poll(&s, HACHI_SOURCE_USAGE_TODAY, 0) == HACHI_READY);
    host_status = HACHI_UNAVAILABLE;
    mono.time_ms = 0;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_USAGE_TODAY, 5000));
    assert(!hachi_source_poll(&s, -1, 0) && !s.kind);
    assert(hachi_source_poll(&s, HACHI_SOURCE_UPTIME, 0) == HACHI_READY);
    monotonic_status = HACHI_UNAVAILABLE;
    assert(!hachi_source_poll(&s, HACHI_SOURCE_UPTIME, 5000) && !s.has_value);
    hachi_source_forget(&s);
    assert(!s.kind && !s.status);
    return 0;
}
""")


def test_sources_on_wamr(tmp_path):
    replay = wasm(tmp_path, "source", r"""
static hachi_source_t uv, retained;
void hachi_init(void) { hachi_canvas640(); }
void hachi_event(int ev, int a, int b) { (void)ev; (void)a; (void)b; }
void hachi_frame(int ms) {
    (void)ms;
    show_temperature();
    int status = hachi_source_poll(&uv, HACHI_SOURCE_UV, 0);
    hachi_rect(10, 10, 1, 1, status == HACHI_READY ? 0x00ff00 : status == HACHI_STALE ? 0xff0000 : 0x0000ff);
    hachi_source_poll(&retained, HACHI_SOURCE_TEMPERATURE, 100);
    hachi_rect(11, 10, 1, 1, retained.offline ? 0xff0000 : retained.has_value ? 0x00ff00 : 0x0000ff);
}
""")
    report = replay("""frame 0
text 暂无实时数据
observe
clock 1700000000000 480
uv 1 0 0
weather 1700000000000 -275 4 0
frame 16
appeared -2.75 °C
pixel-changed 10 10 07e0
pixel-changed 11 10 07e0
observe
uv 2 100 1800001
weather 0 0 0 65535
frame 50
appeared 暂无实时数据
pixel-changed 10 10 f800
pixel-changed 11 10 f800
observe
uv 0 0 0
frame 51
pixel-changed 10 10 001f
pixel-changed 11 10 001f
observe
uv 1 0 0
weather 1700000000000 0 0 65535
frame 16
appeared 0.00 °C
pixel-changed 10 10 07e0
pixel-changed 11 10 07e0
""")
    if report:
        assert report["frames"] == 5 and report["peaks"]["saveWrites"]["used"] == 0
