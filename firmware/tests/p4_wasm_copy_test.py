"""Exercise the production WASM frame handoff on the host, with no hardware access."""
from pathlib import Path
import shutil
import subprocess

import pytest


MAIN = Path(__file__).resolve().parents[1] / "main"


def function(source, signature):
    start = source.index(signature)
    return source[start:source.index("\n}", start) + 2]


def compile_host(tmp_path, name, code, enabled):
    cc = shutil.which("cc") or shutil.which("clang")
    if not cc:
        pytest.skip("needs a native C compiler")
    src = tmp_path / (name + ".c")
    src.write_text(code)
    exe = src.with_suffix("")
    subprocess.run([cc, "-std=c11", "-Wall", "-Wextra", "-Werror", "-O2",
                    f"-DPET_P4_APP_PPA_COPY={enabled}", "-I", MAIN, src, "-o", exe],
                   check=True, timeout=30)
    return exe


@pytest.mark.parametrize("enabled", [0, 1])
def test_frame_handoff(tmp_path, enabled):
    render = (MAIN / "pet_p4_renderer.c").read_text()
    worker = (MAIN / "pet_p4_wasm_trial.c").read_text()
    helper = function(render, "static void app_frame_copy_ppa(void *to,const void *from,size_t bytes){")
    policy = render[render.index('#if PET_P4_APP_PPA_COPY\n#include "pet_p4_wasm_copy.h"'):
                    render.index("static __attribute__((noinline)) bool render_wasm_trial(")]
    assert "g_framebuffer, draw_wasm_text, wasm_frame_copy," in render
    assert "&g_wasm_keyboard_view_tracks)" in render
    draw = function(worker, "pet_wasm_draw_state_t pet_p4_wasm_trial_draw(")
    cache = function((MAIN / "pet_p4_app_cache.h").read_text(), "static inline void pet_app_frame_copy(")
    counter = function((MAIN / "pet_p4_render_lifetime.h").read_text(),
                       "static inline void pet_render_counter_increment(")
    src = r'''
#include <assert.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>
enum { FRAME_PIXELS = 640 * 480, BYTES = FRAME_PIXELS * 2 };
enum { PET_WASM_DRAW_NONE, PET_WASM_DRAW_PENDING, PET_WASM_DRAW_READY, PET_WASM_DRAW_FAILED };
typedef int pet_wasm_draw_state_t;
typedef struct { int n; } hachi_text_t;
static struct { unsigned count; hachi_text_t items[2]; } shown_text, render_text;
static _Alignas(64) uint16_t buffers[2][FRAME_PIXELS + 32], frame[FRAME_PIXELS + 32];
static uint16_t *shown;
static atomic_uint requested = 1, requested_revision = 9, failed_session;
static atomic_bool worker_failed;
static unsigned shown_session = 1, shown_revision = 9;
static bool shown_tracks = true;
enum { frame_lock = 17, portMAX_DELAY = -1 };
static bool locked, denied;
static int ntext, mode, attempts;
static bool xSemaphoreTake(int lock, int timeout) {
    assert(lock == frame_lock && timeout == portMAX_DELAY && !locked);
    return locked = !denied;
}
static void xSemaphoreGive(int lock) {
    assert(lock == frame_lock && locked);
    locked = false;
    if (shown_session == 1 && shown_revision == 9) {
        assert(!memcmp(frame, shown, BYTES));
        /* Producer may reuse the entire surface as soon as we unlock. */
        memset(shown, 0, BYTES);
        shown_text.items[0].n = -1;
    }
}
static void text(const hachi_text_t *t) {
    assert(!locked && t->n == 42);
    ++ntext;
}
#if PET_P4_APP_PPA_COPY
static bool g_ppa_copy_disabled, g_framebuffer_ppa_compatible = true, g_ppa_srm_client = true;
static uint32_t g_ppa_copies, g_ppa_copy_fallbacks, g_ppa_copy_mismatches;
enum { PET_PPA_TRACE_SCALE = 3, PPA_SRM_COLOR_MODE_RGB565 = 5,
       PPA_SRM_ROTATION_ANGLE_0 = 12, PPA_TRANS_MODE_BLOCKING = 10, ESP_OK = 0 };
typedef struct {
    struct { const void *buffer; int pic_w,pic_h,block_w,block_h,block_offset_x,block_offset_y,srm_cm; } in;
    struct { void *buffer; int buffer_size,pic_w,pic_h,block_offset_x,block_offset_y,srm_cm; } out;
    int rotation_angle, mode;
    float scale_x, scale_y;
    bool rgb_swap, byte_swap;
} ppa_srm_oper_config_t;
static int clocks, last_attempts;
static int64_t esp_timer_get_time(void) {
    assert(locked);
    if (!(clocks++ & 1)) { last_attempts = attempts; return 200; }
    if (mode == 6) return 200;
    if (mode == 7) return 199;
    if (mode == 8) return 1000201;
    if (last_attempts == attempts) return 210;
    return mode == 1 ? 210 : mode == 2 ? 215 : 205;
}
static int ppa_trace_srm(int kind, ppa_srm_oper_config_t *p) {
    assert(locked && kind == PET_PPA_TRACE_SCALE && p->mode == PPA_TRANS_MODE_BLOCKING);
    assert(p->in.buffer == shown && p->out.buffer == frame && p->out.buffer_size == BYTES);
    assert(p->in.pic_w == 640 && p->in.pic_h == 480 && p->in.block_w == 640 && p->in.block_h == 480);
    assert(p->out.pic_w == 640 && p->out.pic_h == 480);
    assert(!p->in.block_offset_x && !p->in.block_offset_y && !p->out.block_offset_x && !p->out.block_offset_y);
    assert(p->in.srm_cm == PPA_SRM_COLOR_MODE_RGB565 && p->out.srm_cm == PPA_SRM_COLOR_MODE_RGB565);
    assert(p->rotation_angle == PPA_SRM_ROTATION_ANGLE_0 && p->scale_x == 1 && p->scale_y == 1);
    assert(!p->rgb_swap && !p->byte_swap);
    ++attempts;
    memcpy(frame, shown, BYTES);
    if (mode == 3 || (mode == 9 && attempts == 5)) {
        memset(frame, 0xee, BYTES / 2);
        return -1;
    }
    if (mode == 4) frame[159 * 640 + 7] ^= 0x10; /* existing row self-check */
    if (mode == 5) frame[225 * 640 + 1] ^= 1;    /* new full-frame self-check */
    return ESP_OK;
}
''' + cache + counter + helper + '\n#endif\n' + policy + draw + r'''
static int paint(unsigned revision) {
    bool tracks = true;
    const int result = pet_p4_wasm_trial_draw("probe",revision,frame,text,wasm_frame_copy,&tracks);
    assert(tracks == (result == PET_WASM_DRAW_READY && shown_tracks));
    return result;
}
int main(int argc, char **argv) {
    assert(argc == 2);
    mode = atoi(argv[1]);
    shown = buffers[0];
    assert(paint(0) == PET_WASM_DRAW_NONE && paint(8) == PET_WASM_DRAW_PENDING);
    worker_failed = true;
    assert(paint(9) == PET_WASM_DRAW_FAILED);
    worker_failed = false;
    denied = true;
    assert(paint(9) == PET_WASM_DRAW_PENDING);
    denied = false;
    shown_session = 2;
    assert(paint(9) == PET_WASM_DRAW_PENDING);
    failed_session = 1;
    assert(paint(9) == PET_WASM_DRAW_FAILED);
    failed_session = 0;
    shown_session = 1;
    shown_revision = 8;
    assert(paint(9) == PET_WASM_DRAW_PENDING);
    shown_revision = 9;
    assert(!locked && !attempts && !ntext);
#if PET_P4_APP_PPA_COPY
    /* Never calibrate or submit unsafe pointers, incomplete frames or incompatible outputs. */
    memset(shown, 0x5a, sizeof(buffers[0]));
    wasm_frame_copy(frame, shown, 64);
    assert(frame[31] == 0x5a5a && !frame[32]);
    wasm_frame_copy(frame, shown + 1, BYTES);
    assert(!memcmp(frame, shown + 1, BYTES));
    wasm_frame_copy(frame + 1, shown, BYTES);
    assert(!memcmp(frame + 1, shown, BYTES));
    g_ppa_srm_client = false;
    wasm_frame_copy(frame, shown, BYTES);
    g_ppa_srm_client = true;
    g_framebuffer_ppa_compatible = false;
    wasm_frame_copy(frame, shown, BYTES);
    g_framebuffer_ppa_compatible = true;
    assert(!attempts && !clocks);
#endif
    for (int i = 0; i < 10; ++i) {
        shown = buffers[i % 2];
        for (int j = 0; j < FRAME_PIXELS; ++j) shown[j] = (uint16_t)(j * 173 + i);
        shown_text.count = 1;
        shown_text.items[0].n = 42;
        frame[FRAME_PIXELS] = 0xcafe;
        assert(paint(9) == PET_WASM_DRAW_READY);
        assert(!locked && ntext == i + 1 && frame[FRAME_PIXELS] == 0xcafe);
        assert(frame[85] == (uint16_t)(85 * 173 + i));
#if PET_P4_APP_PPA_COPY
        if (mode <= 2 && i < 8) assert(attempts == (i + 1) / 2);
#endif
    }
#if PET_P4_APP_PPA_COPY
    assert(attempts == (mode == 0 ? 6 : mode <= 2 ? 4 : mode <= 5 ? 1 : mode <= 8 ? 0 : 5));
    assert(g_ppa_copy_fallbacks == (unsigned)(mode == 3 || mode == 9));
    assert(g_ppa_copy_mismatches == (unsigned)(mode == 4 || mode == 5));
    assert(g_ppa_copies + g_ppa_copy_fallbacks == (unsigned)attempts);
    assert(g_ppa_copy_disabled == ((mode >= 3 && mode <= 5) || mode == 9));
    if (mode <= 2) assert(clocks == 16);
#else
    assert(!attempts);
#endif
    return 0;
}
'''
    exe = compile_host(tmp_path, "copy", src, enabled)
    # Each process owns its own renderer boot policy.
    for mode in range(10 if enabled else 1):
        subprocess.run([exe, str(mode)], check=True, timeout=10)


@pytest.mark.parametrize("enabled", [0, 1])
def test_worker_memory_pressure(tmp_path, enabled):
    worker = (MAIN / "pet_p4_wasm_trial.c").read_text()
    start = worker.index("const unsigned flags =", worker.index("static void *worker("))
    alloc = worker[start:worker.index("remember_failure(", start)]
    # Substitute a bounded retry for waiting on the installation queue.
    src = r'''
#include <assert.h>
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdatomic.h>
enum { MALLOC_CAP_SPIRAM = 1, MALLOC_CAP_8BIT = 2, FRAME_PIXELS = 640 * 480,
       HACHI_POOL_BYTES = 0x50000, HACHI_MAX_MODULE = 0x30000 };
static atomic_bool worker_failed;
static uint16_t *drawing, *shown;
static unsigned failures, calls, live, retries, runtime_fail;
static _Alignas(64) uint8_t tokens[4][64];
static bool held[4], aligned[4];
static void *allocate(size_t alignment, size_t bytes, unsigned flags) {
    assert(flags == 3 && ++calls <= 12);
    if (alignment) assert(alignment == 64 && bytes == FRAME_PIXELS * 2);
    if (failures & (1u << (calls - 1))) return NULL;
    /* Only pool, module and two surfaces may be live, including while retrying. */
    assert(live < 4);
    for (int i = 0; i < 4; ++i) if (!held[i]) {
        held[i] = true;
        aligned[i] = alignment != 0;
        ++live;
        return tokens[i];
    }
    return NULL;
}
#define heap_caps_malloc(bytes, flags) allocate(0,bytes,flags)
#define heap_caps_aligned_alloc(align,bytes,flags) allocate(align,bytes,flags)
static void release(void *token) {
    if (!token) return;
    int i = 0;
    while (i < 4 && tokens[i] != token) ++i;
    assert(i < 4 && held[i] && live);
    held[i] = false;
    --live;
}
static bool hachi_runtime_init(void *pool, size_t n) {
    assert(n == 2 * HACHI_POOL_BYTES && live == 4 && pool == tokens[0]);
    assert((void *)drawing == tokens[2] && (void *)shown == tokens[3]);
    assert(aligned[2] == aligned[3]);
    if (runtime_fail) { --runtime_fail; return false; }
    return true;
}
static void attempt(unsigned mask, unsigned runtime_errors, unsigned expected_retries,
                    unsigned expected_calls, bool expected_aligned) {
    assert(!live);
    drawing = shown = NULL;
    calls = retries = 0;
    failures = mask;
    runtime_fail = runtime_errors;
    worker_failed = false;
#define free release
''' + alloc + r'''
        assert(!pool && !binary && !drawing && !shown && !live && worker_failed);
        assert(++retries < 2);
    }
#undef free
    assert(live == 4 && retries == expected_retries && calls == expected_calls);
    assert(aligned[2] == expected_aligned && aligned[3] == expected_aligned);
    release(pool); release(binary); release(drawing); release(shown);
    assert(!live);
}
int main(void) {
    const bool ppa = PET_P4_APP_PPA_COPY;
    attempt(0, 0, 0, 4, ppa);
    attempt(0, 1, 1, 8, ppa); /* runtime initialization fails with four live allocations */
    attempt(1, 0, 1, 8, ppa);
    attempt(2, 0, 1, 8, ppa);
    if (ppa) {
        attempt(4, 0, 0, 6, false); /* first aligned buffer unavailable */
        attempt(8, 0, 0, 6, false); /* second aligned buffer unavailable */
        attempt(12, 0, 0, 6, false);
        attempt(4 | 16, 0, 1, 10, true); /* fallback itself fails, then recovers */
        attempt(8 | 32, 0, 1, 10, true);
    } else {
        attempt(4, 0, 1, 8, false);
        attempt(8, 0, 1, 8, false);
    }
    return 0;
}
'''
    subprocess.run([compile_host(tmp_path, "alloc", src, enabled)], check=True, timeout=10)
