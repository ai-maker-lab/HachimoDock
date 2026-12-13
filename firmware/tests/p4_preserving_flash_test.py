"""Exercise the ROM write boundary with synthetic metadata and no device access."""
import binascii
import csv
import hashlib
from pathlib import Path
import struct
import sys
from unittest.mock import Mock

import pytest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'tools'))
import preserving_flash as recovery
import prepare_18m_layout as legacy


def table(layout):
    rows = b''.join(struct.pack('<HBBII16sI', 0x50aa, *record[:4], key.encode(), record[4])
                    for key, record in layout.items())
    return (rows + legacy.MD5_MARKER + hashlib.md5(rows).digest()).ljust(0xc00, b'\xff')


def ota_state(seq):
    data = struct.pack('<I', seq)
    return struct.pack('<I20xII', seq, 2, binascii.crc32(data, 0xffffffff)).ljust(4096, b'\xff')


def image(model, revision):
    raw = bytearray(288)
    raw[0] = 0xe9
    raw[23] = 1
    struct.pack_into('<H', raw, 12, 18)
    struct.pack_into('<HH', raw, 15, *((1, 199) if revision < 200 else (300, 399)))
    struct.pack_into('<I', raw, 28, 256)
    raw[32:36] = bytes.fromhex('3254cdab')
    struct.pack_into('<32s32s', raw, 48, ('1.2.3-p4-r1-' + model).encode(), b'pet_manager_p4_runtime')
    return bytes(raw) + hashlib.sha256(raw).digest()


def test_recovery_geometry_tracks_source_table():
    rows = [list(map(str.strip, row)) for row in csv.reader((ROOT / 'partitions.csv').read_text().splitlines())
            if row and not row[0].startswith('#')]
    assert {row[0]: (int(row[3], 0), int(row[4], 0)) for row in rows} == {
        k: v[2:4] for k, v in recovery.CURRENT_LAYOUT.items()}


@pytest.mark.parametrize('board,revision', [('wifi6', 103), ('wifi6', 302), ('pico', 103), ('pico', 302)])
def test_recovery_checks_both_tables_before_any_write(board, revision):
    device, writer = Mock(), Mock()
    current = table(recovery.CURRENT_LAYOUT)
    data = image(board, revision)
    device.flash_md5sum.return_value = hashlib.md5(data).hexdigest()
    for stale in (table(legacy.OLD_LAYOUT), table(legacy.NEW_LAYOUT),
                  table(dict(recovery.CURRENT_LAYOUT, nvs=(1, 2, 0x9000, 0x6000, 1))),
                  table(dict(recovery.CURRENT_LAYOUT, nvs=(1, 3, 0x9000, 0x6000, 0))),
                  current[:-1] + b'\x00'):
        for actual, target in ((stale, current), (current, stale), (stale, stale)):
            device.read_flash.side_effect = [actual.ljust(4096, b'\xff'), ota_state(1) + ota_state(2)]
            with pytest.raises(ValueError):
                recovery.recover(device, writer, target, data, board, revision)
    for bad in (b'\xff' * 8192, ota_state(1) + ota_state(1), b'\0' * 8192):
        device.read_flash.side_effect = [current.ljust(4096, b'\xff'), bad]
        with pytest.raises(ValueError):
            recovery.recover(device, writer, current, data, board, revision)
    for bad in (image('wifi6' if board == 'pico' else 'pico', revision),
                image(board, 302 if revision < 200 else 103), data[:-1] + bytes([data[-1] ^ 1])):
        with pytest.raises(ValueError):
            recovery.recover(device, writer, current, bad, board, revision)
    with pytest.raises(ValueError):
        recovery.recover(device, writer, current, data, board, None)
    writer.assert_not_called()
    for seq, offset in ((2, 0x310000), (3, 0x10000)):
        device.read_flash.side_effect = [current.ljust(4096, b'\xff'), ota_state(1) + ota_state(seq)]
        recovery.recover(device, writer, current, data, board, revision)
        writer.assert_called_once_with(device, [(offset, data)], compress=True)
        writer.reset_mock()
