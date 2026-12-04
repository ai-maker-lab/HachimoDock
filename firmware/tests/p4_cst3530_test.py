from pathlib import Path
from p4_nv3049_test import compile_and_run
ROOT = Path(__file__).resolve().parents[1]

def test_cst3530_protocol(tmp_path):
    for header in ('esp_err.h', 'driver/i2c_master.h'):
        path = tmp_path / 'mock' / header
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text('#include "cst328_host_stubs.h"\n')
    compile_and_run(tmp_path / 'cst3530',
                    ['tests/cst3530_driver_test.c', 'main/pet_p4_cst3530.c'],
                    [ROOT / 'main', ROOT / 'tests', tmp_path / 'mock'])

def test_display_does_not_skip_new_touch_protocol():
    lcd = (ROOT / 'main/pet_p4_lcd.c').read_text()
    main = (ROOT / 'main/pet_p4_main.c').read_text()
    assert lcd.index('bsp_display_new(') < lcd.index('if (pet_p4_touch_try_cst3530())')
    assert 'atomic_store_explicit(&g_no_touch_profile, !has_cst3530' in lcd
    assert '!pet_p4_lcd_no_touch_profile()' in main
    assert 'config.nv3049 && !has_cst328' in lcd
