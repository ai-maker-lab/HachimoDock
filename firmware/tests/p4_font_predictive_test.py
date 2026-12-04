"""Decode the exact Pico boot asset with the firmware's C decoder."""
from pathlib import Path
import subprocess
import sys

FIRMWARE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(FIRMWARE / 'tools'))
from compress_pico_font import glyph_records


def test_all_glyphs_and_damaged_streams(tmp_path):
    records = tmp_path / 'glyphs.bin'
    records.write_bytes(b''.join(bytes((w, h)) + pixels for w, h, pixels in glyph_records()))
    executable = tmp_path / 'decode'
    subprocess.run(['cc', '-std=c11', '-O2', '-I', str(FIRMWARE / 'main'),
                    str(Path(__file__).with_suffix('.c')), '-o', str(executable)], check=True)
    subprocess.run([executable, FIRMWARE / 'assets/fonts/pet_cn_16_predictive.bin', records], check=True)
