"""The hot scalar luma deblock must stay bit-identical to the reference per-column filter
that shipped before it was tuned. Random planes, thresholds, strengths and strides."""
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


REFERENCE = r'''
static inline int ref_abs(int v){return v<0?-v:v;}
static inline int ref_clip(int v,int lo,int hi){return v<lo?lo:v>hi?hi:v;}
static void ref_filter(uint8_t *p,uint8_t *q,int alpha,int beta,int tc0,ptrdiff_t stride,unsigned columns){
  for(unsigned column=0;column<columns;++column,++p,++q){
    const int p0=p[0],q0=q[0];const int p1=p[-stride],q1=q[stride];
    if(ref_abs(p0-q0)>=alpha||ref_abs(p1-p0)>=beta||ref_abs(q1-q0)>=beta)continue;
    const int p2=p[-2*stride],q2=q[2*stride];
    const int adjust_p1=ref_abs(p2-p0)<beta;const int adjust_q1=ref_abs(q2-q0)<beta;
    const int mean=(p0+q0+1)>>1;
    if(adjust_p1)p[-stride]=(uint8_t)(p1+ref_clip((p2+mean-2*p1)>>1,-tc0,tc0));
    if(adjust_q1)q[stride]=(uint8_t)(q1+ref_clip((q2+mean-2*q1)>>1,-tc0,tc0));
    const int tc=tc0+adjust_p1+adjust_q1;
    const int delta=ref_clip((4*(q0-p0)+p1-q1+4)>>3,-tc,tc);
    p[0]=(uint8_t)ref_clip(p0+delta,0,255);q[0]=(uint8_t)ref_clip(q0-delta,0,255);
  }
}
'''


def test_tuned_luma_deblock_is_bit_identical_to_the_reference_filter(tmp_path):
    source = tmp_path / 'equiv.c'
    source.write_text(r'''
#include <assert.h>
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#define IRAM_ATTR
#include "pet_p4_h264_deblock.inc"
''' + REFERENCE + r'''
enum { STRIDE = 40, ROWS = 7, COLS = 40 };
static uint32_t rng = 0x9e3779b9u;
static uint32_t next(void) { rng ^= rng << 13; rng ^= rng >> 17; rng ^= rng << 5; return rng; }

int main(void) {
  for (int diff = -255; diff <= 255; ++diff) {
    for (int beta = -1; beta <= 256; ++beta)
      assert(h264_luma_within_beta(diff, beta) == (ref_abs(diff) < beta));
    assert(!h264_luma_within_beta(diff, INT_MIN));
    assert(h264_luma_within_beta(diff, INT_MAX));
  }
  uint8_t a[ROWS * STRIDE], b[ROWS * STRIDE];
  for (unsigned round = 0; round < 400000; ++round) {
    /* Smooth-ish planes pass the gates often; fully random planes exercise the rest. */
    const unsigned smooth = next() & 1u;
    const unsigned base = next() & 255u, spread = 1u + (next() % 40u);
    for (unsigned i = 0; i < sizeof(a); ++i)
      a[i] = smooth ? (uint8_t)((base + (next() % spread)) & 255u) : (uint8_t)next();
    memcpy(b, a, sizeof(a));
    uint32_t alpha = next() % 70u, beta = next() % 25u;
    uint32_t tc0 = next() % 14u;
    const unsigned columns = (next() & 1u) ? 16u : 4u;
    const unsigned x = next() % (COLS - 16u);
    const int mode = (int)(next() % 4u);
    uint8_t *qa = a + 3 * STRIDE + x, *qb = b + 3 * STRIDE + x;
    if (mode == 0) {
      if (columns == 16) { __wrap_espFilterHorLuma_bS123(qa, &alpha, &beta, tc0, STRIDE); ref_filter(qb - STRIDE, qb, (int)alpha, (int)beta, (int)tc0, STRIDE, 16); }
      else { __wrap_espFilterHorLumaEdge(qa, &alpha, &beta, tc0, STRIDE); ref_filter(qb - STRIDE, qb, (int)alpha, (int)beta, (int)tc0, STRIDE, 4); }
    } else {
      uint8_t *pa = a + 2 * STRIDE + x, *pb = b + 2 * STRIDE + x;
      if (columns == 16) { __wrap_espFilterHorLumaCross_bS123(qa, pa, &alpha, &beta, tc0, STRIDE); ref_filter(pb, qb, (int)alpha, (int)beta, (int)tc0, STRIDE, 16); }
      else { __wrap_espFilterHorLumaEdgeCross(qa, pa, &alpha, &beta, tc0, STRIDE); ref_filter(pb, qb, (int)alpha, (int)beta, (int)tc0, STRIDE, 4); }
    }
    assert(!memcmp(a, b, sizeof(a)));
  }
  return 0;
}
''')
    binary = tmp_path / 'equiv'
    subprocess.run(['cc', '-std=c11', '-O2', '-Wall', '-Wextra', '-Werror', '-fsanitize=address,undefined',
                    '-I', str(ROOT / 'main'), str(source), '-o', str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=60)
