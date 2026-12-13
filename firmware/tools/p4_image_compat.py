"""Pure ESP image-header validation shared by factory packaging and flashing."""

import hashlib
import re


def image_application_version(app: bytes) -> str:
    if len(app) < 112 or app[32:36] != bytes.fromhex("3254cdab"):
        raise ValueError("factory application has no valid ESP app descriptor")
    version = app[48:80].split(b"\0", 1)[0].decode("ascii")
    if not re.fullmatch(r"[0-9A-Za-z._-]+", version):
        raise ValueError("invalid factory application version")
    return version


def image_revision_range(data: bytes, offset: int = 0) -> tuple[int, int]:
    header = data[offset:offset + 24]
    if len(header) != 24 or header[0] != 0xe9 or int.from_bytes(header[12:14], "little") != 18:
        raise ValueError("不是有效的 ESP32-P4 镜像")
    minimum = int.from_bytes(header[15:17], "little")
    maximum = int.from_bytes(header[17:19], "little")
    if minimum > maximum or not (maximum < 200 or 300 <= minimum <= maximum < 400):
        raise ValueError("固件必须限定 v1 或 v3 芯片范围，不能跨版本烧录")
    return minimum, maximum


def verified_application_version(image, board, revision):
    version = image_application_version(image)
    lo, hi = image_revision_range(image)
    segment_size = int.from_bytes(image[28:32], 'little')
    if (board not in ('wifi6', 'pico') or not version.endswith('-' + board)
            or (revision is not None and not lo <= revision <= hi)
            or not 256 <= segment_size <= len(image) - 64
            or image[80:112].split(b'\0')[0] != b'pet_manager_p4_runtime'
            or image[23] != 1 or hashlib.sha256(image[:-32]).digest() != image[-32:]):
        raise ValueError('Invalid image, project, board, chip revision or digest')
    return version


def factory_revision_range(data: bytes) -> tuple[int, int]:
    # The board's existing partition layout is deliberately unchanged.
    boot = image_revision_range(data, 0x2000)
    app = image_revision_range(data, 0x10000)
    if boot != app:
        raise ValueError("Bootloader 与应用固件的芯片范围不一致")
    return app
