"""Windows recovery for a known, unchanged ESP32-P4 partition layout.

Write one selected application only. Never replace bootloader, partition table,
OTA metadata or user data. Normal upgrades should use the transactional updater.
"""
import argparse
import binascii
import hashlib
from pathlib import Path
import struct

from p4_image_compat import image_revision_range, verified_application_version
from prepare_18m_layout import parse_table, read_input

# This is the only supported geometry for direct recovery. Even two equal
# tables are insufficient when their layout is unknown or retired.
CURRENT_LAYOUT = {
    'nvs': (1, 2, 0x9000, 0x6000, 0),
    'phy_init': (1, 1, 0xf000, 0x1000, 0),
    'ota_0': (0, 0x10, 0x10000, 0x300000, 0),
    'ota_1': (0, 0x11, 0x310000, 0x300000, 0),
    'otadata': (1, 0, 0x610000, 0x2000, 0),
    'storage': (1, 0x82, 0x620000, 0x8e0000, 0),
    'appearance0': (1, 0x40, 0xf00000, 0x880000, 0),
    'appearance1': (1, 0x41, 0x1780000, 0x880000, 0),
}


def selected_app(metadata):
    """Only settled, checksummed boot decisions. Never guess after a failed OTA."""
    if len(metadata) != 0x2000:
        raise ValueError('Incomplete OTA metadata')
    sequences = []
    for sector in (metadata[:4096], metadata[4096:]):
        if sector == b'\xff' * 4096:
            continue
        seq, state, crc = struct.unpack_from('<I20xII', sector)
        if (not 0 < seq < 0xffffffff or state != 2  # ESP_OTA_IMG_VALID
                or crc != binascii.crc32(sector[:4], 0xffffffff)):
            raise ValueError('Unsettled or invalid OTA metadata. Inspect boot state before recovery.')
        sequences.append(seq)
    if not sequences or len(sequences) != len(set(sequences)):
        raise ValueError('No unambiguous validated boot slot')
    return 'ota_' + str((max(sequences) - 1) % 2)


def recover(device, write, table, image, board, revision):
    if type(revision) is not int:
        raise ValueError('ROM chip revision unavailable')
    verified_application_version(image, board, revision)
    target = parse_table(table, CURRENT_LAYOUT, 'build')
    actual = parse_table(device.read_flash(0x8000, 4096), CURRENT_LAYOUT, 'device')
    if actual['entries'] != target['entries'] or actual['md5'] != target['md5']:
        raise ValueError('Partition layouts differ. Back up and migrate separately.')
    metadata = actual['entries']['otadata']
    slot = selected_app(device.read_flash(metadata['offset'], metadata['size']))
    app = actual['entries'][slot]
    if len(image) + 128 * 1024 > app['size']:
        raise ValueError('Insufficient OTA headroom')
    write(device, [(app['offset'], image)], compress=True)
    if device.flash_md5sum(app['offset'], len(image)) != hashlib.md5(image).hexdigest():
        raise RuntimeError('Application readback mismatch')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--port', required=True)
    parser.add_argument('--build-dir', required=True, type=Path)
    args = parser.parse_args()
    table = read_input(args.build_dir / 'partitions.bin', (0xc00, 0x1000))
    parse_table(table, CURRENT_LAYOUT, 'build')
    image = read_input(args.build_dir / 'firmware.bin', range(320, 0x300001 - 128 * 1024))
    revisions = image_revision_range(image)
    import esptool
    from esptool.cmds import run_stub, write_flash
    import flash_checked as guard
    if esptool.__version__ != '5.4.0':
        parser.error('Recovery requires esptool==5.4.0')
    observed = guard.application_identity(args.port)
    if not observed or not observed.board_id:
        parser.error('Device identity unavailable. No write performed.')
    board = observed.model or guard.ask_physical_board()
    verified_application_version(image, board, observed.chip_revision)
    sleep = guard.check_running_display(args.port, observed, board, observed.board_id, 'auto', revisions)
    with esptool.detect_chip(args.port, baud=115200, connect_mode='default-reset') as rom:
        if rom.CHIP_NAME != 'ESP32-P4' or 'p4-' + bytes(rom.read_mac()).hex() != observed.board_id:
            raise ValueError('Connected device changed')
        revision = rom.get_chip_revision()
        if observed.chip_revision is not None and observed.chip_revision != revision:
            raise ValueError('Chip revision changed')
        verified_application_version(image, board, revision)
        if sleep and (board, revision) in guard.PANEL_RAM_MODULES:
            guard.confirm_panel_sleep(rom, board, revision, nv_reported=True)
        device = run_stub(rom)
        try:
            guard.configure_factory_flash(device)
            recover(device, write_flash, table, image, board, revision)
        finally:
            device.hard_reset()


if __name__ == '__main__':
    main()
