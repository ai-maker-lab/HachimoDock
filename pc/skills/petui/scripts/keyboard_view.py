"""Encode and check a bounded, host-only PetUI keyboard effect profile."""
import argparse
from itertools import groupby
import json
from pathlib import Path
import struct


PROFILE = b"hachi-keyboard-view-v1"
WASM_HEADER = b"\0asm\x01\0\0\0"
SECTION_LIMIT = 40 * 1024
MAX_MODULE = 192 * 1024


def leb(value):
    result = bytearray()
    while value >= 128:
        result.append((value & 127) | 128)
        value >>= 7
    result.append(value)
    return bytes(result)


def read_leb(data, offset, end):
    value = 0
    for shift in range(0, 29, 7):
        if offset >= end:
            break
        byte = data[offset]
        offset += 1
        if shift == 28 and byte > 15:
            break
        value |= (byte & 127) << shift
        if byte < 128:
            return value, offset
    raise ValueError("键位显示 WASM 区段长度编码无效")


def wasm_sections(module):
    for kind, start, end in wasm_section_ranges(module):
        yield kind, module[start:end]


def wasm_section_ranges(module):
    if not 8 <= len(module) <= MAX_MODULE or not module.startswith(WASM_HEADER):
        raise ValueError("键位显示需要有效的 WASM，模块上限 192 KiB")
    offset = len(WASM_HEADER)
    while offset < len(module):
        kind = module[offset]
        size, start = read_leb(module, offset + 1, len(module))
        end = start + size
        if end > len(module):
            raise ValueError("键位显示 WASM 区段越界")
        yield kind, start, end
        offset = end


def wasm_data_range(module):
    spans = [(start, end) for kind, start, end in wasm_section_ranges(module) if kind == 11]
    if len(spans) != 1:
        raise ValueError("共用精灵需要唯一的 WASM data 段")
    return spans[0]


def keyboard_view(module):
    profile = None
    for kind, data in wasm_sections(module):
        if kind != 0:
            continue
        length, start = read_leb(data, 0, len(data))
        if length > len(data) - start:
            raise ValueError("键位显示 WASM 区段名称越界")
        if data[start:start + length] == PROFILE:
            if profile is not None:
                raise ValueError("键位显示只允许声明一次")
            profile = data[start + length:]
    return profile


def usage_valid(usage):
    return 0x04 <= usage <= 0xA4 or 0xB0 <= usage <= 0xDD or 0xE0 <= usage <= 0xE7


def validate_runs(w, h, runs, max_width=64, max_height=48):
    if not 1 <= w <= max_width or not 1 <= h <= max_height:
        raise ValueError(f"键位精灵尺寸必须在 1×1 到 {max_width}×{max_height} 范围内")
    pos = 0
    count = 0
    while pos < len(runs):
        if len(runs) - pos < 2:
            raise ValueError("键位精灵数据截断")
        length, flag = runs[pos:pos + 2]
        if not length or flag > 1:
            raise ValueError("键位精灵像素编码无效")
        pos += 2 + 2 * flag
        count += length
        if pos > len(runs) or count > w * h:
            raise ValueError("键位精灵超出尺寸")
    if count != w * h:
        raise ValueError("键位精灵未填满声明尺寸")


def validate_palette_runs(w, h, data):
    if not data or not data[0]:
        raise ValueError("共用精灵缺少颜色表")
    colors = data[0]
    pos = 1 + 2 * colors
    count = 0
    while pos < len(data):
        run = data[pos]
        pos += 1
        length = (run & 127) + 1
        limit = pos + (length if run < 128 else 1)
        count += length
        if limit > len(data) or count > w * h or any(pixel > colors + 1 for pixel in data[pos:limit]):
            raise ValueError("共用精灵像素编码无效")
        pos = limit
    if pos != len(data) or count != w * h:
        raise ValueError("共用精灵尺寸与编码不匹配")


def validate(body, sample_count=None, module=None):
    """Validate keyboard effects, including v4's bounded immutable sprite references."""
    if not 4 <= len(body) <= SECTION_LIMIT or body[0] not in (1, 2, 3, 4):
        raise ValueError("键位显示区段版本或大小无效")
    version, count, duration = struct.unpack_from("<BBH", body)
    row_size = 12 if version == 1 else 20
    keys_end = 4 + count * row_size
    if not 1 <= count <= 128 or not 40 <= duration <= 300 or len(body) < keys_end:
        raise ValueError("键位数量、持续时间或矩形区段无效")
    seen = set()
    for offset in range(4, keys_end, row_size):
        usage, label_size, x, y, w, h, color = struct.unpack_from("<BB5H", body, offset)
        if usage in seen or not usage_valid(usage) or not (
            w >= 3 and h >= 3 and x + w <= 640 and y + h <= 480
        ):
            raise ValueError("键位编号重复或矩形越界")
        seen.add(usage)
        label = body[offset + 12:offset + row_size]
        if label_size > len(label) or (
            label_size and (w < 6 * label_size + 3 or h < 11 or w * h > 8192)
        ) or any(not 32 <= b <= 126 for b in label[:label_size]) or any(label[label_size:]):
            raise ValueError("键帽标签长度、字符或矩形无效")
        if version == 4 and (label_size or not color):
            raise ValueError("动作图层使用作者提供的高亮精灵，包含标签的外观应制作在素材内")
    if version <= 2:
        if len(body) != keys_end:
            raise ValueError("旧版键位显示区段含多余数据")
        return version
    if len(body) < keys_end + 4:
        raise ValueError("键位反馈区段截断")
    sprites, theme_slot, bank_count, lanes = body[keys_end:keys_end + 4]
    if sprites > (64 if version == 4 else 4) or theme_slot > 7 or bank_count > 8 or not (sprites or bank_count) or (
        lanes != 0 if version == 3 else not 1 <= lanes <= 4
    ):
        raise ValueError("键位反馈资源数量或音色槽无效")
    bindings = keys_end + 4
    banks = bindings + 6 * count
    offset = banks + 2 * bank_count
    if offset > len(body):
        raise ValueError("键位反馈表截断")
    audible = False
    for at in range(banks, offset, 2):
        first, variants = body[at:at + 2]
        if first == 255 and not variants:
            continue
        if not (1 <= variants <= 4 and first + variants <= 64 and
                (sample_count is None or first + variants <= sample_count)):
            raise ValueError("键位音效必须指向包内连续的 1 至 4 个样本")
        audible = True
    if bank_count and not audible:
        raise ValueError("键位音色至少需要一个有效样本")
    sizes = []
    for _ in range(sprites):
        if len(body) - offset < 4:
            raise ValueError("键位精灵头部截断")
        w, h, length = struct.unpack_from("<BBH", body, offset)
        offset += 4
        if not 1 <= w <= (255 if version == 4 else 64) or not 1 <= h <= (64 if version == 4 else 48):
            raise ValueError("键位精灵宽度或高度超限")
        if version == 4 and not length:
            if module is None or offset + 6 > len(body):
                raise ValueError("共用精灵必须引用 WASM data 段中的完整资源")
            start, end = wasm_data_range(module)
            source, size = struct.unpack_from("<IH", body, offset)
            if not size or not start <= source < source + size <= end:
                raise ValueError("共用精灵超出 WASM data 段")
            validate_palette_runs(w, h, module[source:source + size])
            sizes.append((w, h))
            offset += 6
            continue
        if length > len(body) - offset:
            raise ValueError("键位精灵数据截断")
        validate_runs(w, h, body[offset:offset + length], 255 if version == 4 else 64, 64 if version == 4 else 48)
        sizes.append((w, h))
        offset += length
    if len(body) - offset != 14 * lanes:
        raise ValueError("键位反馈图层长度无效")
    for lane_offset in range(offset, len(body), 14):
        home, brush, attack, hold, release, spacing, x, y, ax, ay = struct.unpack_from("<6B4H", body, lane_offset)
        if not 1 <= home <= sprites or brush > sprites:
            raise ValueError("键位反馈图层的精灵编号无效")
        w, h = sizes[home - 1]
        if w > 64 or h > 56 or x + w > 640 or y + h > 480 or ax >= 640 or ay >= 480:
            raise ValueError("键位反馈图层的停靠位置或锚点越界")
        if not 20 <= attack <= 120 or hold > 160 or not 20 <= release <= 150 or attack + hold + release > 300:
            raise ValueError("键位反馈图层的动作时间超限")
        if brush:
            w, h = sizes[brush - 1]
            if w > 48 or h > 48 or not 4 <= spacing <= 16:
                raise ValueError("键位反馈图层笔刷的尺寸或间距无效")
        elif spacing:
            raise ValueError("键位反馈图层无笔刷时不可指定间距")
    for i, offset in enumerate(range(bindings, banks, 6)):
        sprite, lane, x, y = struct.unpack_from("<BBHH", body, offset)
        if version == 4:
            _, _, _, _, key_w, key_h, highlight = struct.unpack_from("<BB5H", body, 4 + 20 * i)
            if highlight > sprites or sizes[highlight - 1] != (key_w, key_h):
                raise ValueError("键位高亮精灵的尺寸必须和键帽区域一致")
        if sprite > sprites or lane > lanes or (not sprite and (lane or x or y)) or (
            sprite and version == 4 and not lane
        ):
            raise ValueError("键位精灵引用无效")
        if sprite:
            w, h = sizes[sprite - 1]
            if w > 64 or h > (56 if version == 4 else 48) or x + w > 640 or y + h > 480:
                raise ValueError("键位精灵放置位置越界")
    return version


def encode_runs(pixels):
    """Convert RGB565 or None (transparent) pixels to bounded runs."""
    result = bytearray()
    for value, members in groupby(pixels):
        count = sum(1 for _ in members)
        while count:
            length = min(count, 255)
            result.extend((length, int(value is not None)))
            if value is not None:
                result.extend(struct.pack("<H", value))
            count -= length
    return bytes(result)


def sprite_png(path, max_width=64, max_height=48):
    from PIL import Image
    with Image.open(path) as image:
        w, h = image.size
        if not 1 <= w <= max_width or not 1 <= h <= max_height:
            raise ValueError(f"键位精灵 PNG 尺寸必须在 1×1 到 {max_width}×{max_height} 范围内")
        pixels = ((r >> 3) << 11 | (g >> 2) << 5 | (b >> 3) if a >= 128 else None
                  for r, g, b, a in image.convert("RGBA").getdata())
        return w, h, encode_runs(pixels)


def integer(obj, name, upper, default=None):
    n = obj.get(name, default)
    if type(n) is not int or not 0 <= n <= upper:
        raise ValueError(f"键位显示 {name} 必须是 0 到 {upper} 的整数")
    return n


def encode(layout, base=Path("."), *, sprites=None, module=None):
    """Encode authoring JSON. Sprite PNGs are read relative to that file."""
    if not isinstance(layout, dict) or set(layout) - {"durationMs", "keys", "sprites", "audio", "motionLayers"}:
        raise ValueError("键位显示声明含未支持的字段")
    lanes = layout.get("motionLayers", [])
    if not isinstance(lanes, list) or len(lanes) > 4 or ("motionLayers" in layout and not lanes):
        raise ValueError("键位显示须声明 1 至 4 个动作图层")
    keys = layout.get("keys")
    if not isinstance(keys, list) or not 1 <= len(keys) <= 128:
        raise ValueError("键位显示必须声明 1 至 128 个键")
    if sprites is None:
        sprites = []
        paths = layout.get("sprites", [])
        if not isinstance(paths, list) or len(paths) > (64 if lanes else 4):
            raise ValueError("键位显示精灵数量超限")
        for name in paths:
            if isinstance(name, dict) and lanes and set(name) == {"wasmDataOffset", "byteLength", "width", "height"}:
                sprites.append((
                    integer(name, "width", 255), integer(name, "height", 64),
                    (integer(name, "wasmDataOffset", MAX_MODULE), integer(name, "byteLength", 65535)),
                ))
                continue
            if not isinstance(name, str) or not name or "\\" in name or ":" in name:
                raise ValueError("键位精灵必须使用声明文件旁的相对 PNG 路径")
            path = base / name
            if (Path(name).is_absolute() or path.suffix.lower() != ".png" or
                    not path.resolve().is_relative_to(base.resolve())):
                raise ValueError("键位精灵必须使用声明文件旁的相对 PNG 路径")
            sprites.append(sprite_png(path, 255 if lanes else 64, 64 if lanes else 48))
    audio = layout.get("audio", {})
    if not isinstance(audio, dict) or set(audio) - {"slot", "banks"}:
        raise ValueError("键位声音声明只支持 slot 和 banks")
    banks = audio.get("banks", [])
    if not isinstance(banks, list) or len(banks) > 8 or len(sprites) > (64 if lanes else 4):
        raise ValueError("键位反馈资源数量超限")
    version = 4 if lanes else 3 if sprites or banks else 2
    body = bytearray(struct.pack("<BBH", version, len(keys), integer(layout, "durationMs", 300)))
    places = bytearray()
    for key in keys:
        fields={"usage", "x", "y", "w", "h", "sprite"}
        fields.update({"highlightSprite"} if lanes else {"color", "label"})
        if not isinstance(key, dict) or set(key) - fields:
            raise ValueError("键位声明含未支持的字段")
        label = key.get("label", "")
        if not isinstance(label, str) or not label.isascii() or len(label) > 8:
            raise ValueError("键帽标签最多 8 个可打印 ASCII 字符")
        shape = integer(key, "highlightSprite", len(sprites)) if lanes else integer(key, "color", 65535)
        body.extend(struct.pack("<BB5H8s", integer(key, "usage", 255), len(label),
                                *(integer(key, k, 65535) for k in ("x", "y", "w", "h")), shape, label.encode("ascii")))
        sprite = key.get("sprite")
        if sprite is None:
            places.extend(bytes(6))
        elif version >= 3 and isinstance(sprite, dict) and set(sprite) == (
            {"index", "lane", "x", "y"} if lanes else {"index", "x", "y"}
        ):
            places.extend(struct.pack("<BBHH", integer(sprite, "index", len(sprites)), integer(sprite, "lane", len(lanes), 0),
                                      integer(sprite, "x", 639), integer(sprite, "y", 479)))
            if not sprite["index"]:
                raise ValueError("精灵编号从 1 开始")
        else:
            raise ValueError("键位精灵需要 index、x 和 y，动作图层需要 lane")
    if version >= 3:
        body.extend((len(sprites), integer(audio, "slot", 7, 0), len(banks), len(lanes)))
        body.extend(places)
        for bank in banks:
            if bank is None:
                body.extend((255, 0))
            elif isinstance(bank, dict) and set(bank) == {"firstSample", "variants"}:
                body.extend((integer(bank, "firstSample", 63), integer(bank, "variants", 4)))
            else:
                raise ValueError("键位音色需要 firstSample、variants，静音用 null")
        for w, h, runs in sprites:
            if isinstance(runs, tuple) and lanes:
                body.extend(struct.pack("<BBHIH", w, h, 0, *runs))
            else:
                validate_runs(w, h, runs, 255 if lanes else 64, 64 if lanes else 48)
                body.extend(struct.pack("<BBH", w, h, len(runs)))
                body.extend(runs)
        for lane in lanes:
            names = {"homeSprite": len(sprites), "brushSprite": len(sprites), "attackMs": 120, "holdMs": 160, "releaseMs": 150,
                     "brushSpacing": 16, "homeX": 639, "homeY": 479, "anchorX": 639, "anchorY": 479}
            if not isinstance(lane, dict) or set(lane) - names.keys():
                raise ValueError("键位动作图层含未支持的字段")
            body.extend(struct.pack("<6B4H", *(
                integer(lane, field, upper, 0 if field in {"brushSprite", "brushSpacing"} else None)
                for field, upper in names.items()
            )))
    validate(body, module=module)
    return bytes(body)


def append_keyboard_view(module, layout, base=Path("."), *, sprites=None):
    if keyboard_view(module) is not None:
        raise ValueError("WASM 已含键位显示区段，请从原模块重建")
    body = encode(layout, base, sprites=sprites, module=module)
    custom = leb(len(PROFILE)) + PROFILE + body
    module = module + b"\0" + leb(len(custom)) + custom
    if len(module) > MAX_MODULE:
        raise ValueError("包含键位反馈后 WASM 超过 192 KiB")
    return module


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("module", type=Path, help="original WASM")
    parser.add_argument("declaration", type=Path, help="local keyboard presentation JSON")
    parser.add_argument("output", type=Path, help="WASM with a validated presentation section")
    args = parser.parse_args()
    try:
        if args.module.resolve() == args.output.resolve():
            raise ValueError("请为包含键位反馈的模块使用不同的输出路径")
        if args.module.stat().st_size > MAX_MODULE or args.declaration.stat().st_size > SECTION_LIMIT:
            raise ValueError("键位反馈模块或作者声明超出大小上限")
        layout = json.loads(args.declaration.read_text(encoding="utf-8"))
        module = append_keyboard_view(args.module.read_bytes(), layout, args.declaration.parent)
        args.output.write_bytes(module)
    except (ValueError, OSError) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()
