"""Encode the canonical A1 glyphs for Pico's original OTA partition.

Optional regeneration tool (NumPy). The firmware decoder is compiled and run
against the original glyph bytes in the host suite, independently of this encoder.
"""
import re

from compress_font_asset import ROOT, bitmap_bytes

PIXEL_CONTEXTS = 1 << 17
DISTANCE_CONTEXTS = 15 * 512


class RangeEncoder:
    def __init__(self):
        self.interval = 0xffffffff
        self.low = 0
        self.cache = 0
        self.pending = 1
        self.output = bytearray()
        count = PIXEL_CONTEXTS + DISTANCE_CONTEXTS
        self.total = bytearray([2]) * count
        self.zeros = bytearray([1]) * count

    def shift(self):
        low = self.low & 0xffffffff
        carry = self.low >> 32
        if low < 0xff000000 or carry:
            self.output.append((self.cache + carry) & 255)
            self.output.extend(bytes([(255 + carry) & 255]) * (self.pending - 1))
            self.pending = 0
            self.cache = low >> 24
        self.pending += 1
        self.low = (low << 8) & 0xffffffff

    def emit(self, context, bit):
        total, zeros = self.total[context], self.zeros[context]
        split = (self.interval // total) * zeros
        if bit:
            self.low += split
            self.interval -= split
        else:
            self.interval = split
        if total >= 240:
            total = (total - zeros + 1) // 2 + (zeros + 1) // 2
            zeros = (zeros + 1) // 2
        self.total[context] = total + 1
        self.zeros[context] = zeros + (1 - bit)
        if self.interval < 1 << 24:
            self.interval <<= 8
            self.shift()

    def distance(self, half, distance):
        assert 0 <= distance < 32768
        prefix = 1
        for shift in reversed(range(15)):
            bit = (distance >> shift) & 1
            self.emit(PIXEL_CONTEXTS + shift * 512 + half * 256 + (prefix & 255), bit)
            prefix = prefix * 2 + bit

    def finish(self):
        for _ in range(5):
            self.shift()
        return self.output


def glyph_records():
    text = (ROOT / 'main/pet_p4_font_cn.c').read_text()
    pattern = (r'\.bitmap_index\s*=\s*(\d+),\s*\.adv_w\s*=\s*\d+,'
               r'\s*\.box_w\s*=\s*(\d+),\s*\.box_h\s*=\s*(\d+)')
    raw = bitmap_bytes()
    consumed = 0
    records = []
    for a, b, c in re.findall(pattern, text):
        offset, width, height = map(int, (a, b, c))
        size = (width * height + 7) // 8
        assert not size or offset == consumed
        records.append((width, height, raw[offset:offset + size]))
        consumed += size
    assert consumed == len(raw) and len(records) == 21208
    return records


def references(records):
    """Choose each half's closest earlier glyph, preferring short distances."""
    import numpy as np
    groups = {}
    for idx, (width, height, _) in enumerate(records):
        if width * height:
            groups.setdefault((width, height), []).append(idx)
    output = [[None, None] for _ in records]
    popcount = np.array([bin(i).count("1") for i in range(256)], dtype=np.uint8)
    for (width, height), ids in groups.items():
        data = np.array([list(records[i][2]) for i in ids], dtype=np.uint8)
        for half in range(2):
            xs = np.tile(np.arange(width), height)
            mask = np.packbits((xs >= width // 2) == bool(half))
            part = data & mask
            for j in range(1, len(ids)):
                # Search newest first so equal costs are reproducible.
                distances = popcount[part[j - 1::-1] ^ part[j]].sum(axis=1, dtype=np.int32)
                distances += 5
                distances[127:] += 5
                best = int(distances.argmin())
                if distances[best] < popcount[part[j]].sum():
                    output[ids[j]][half] = ids[j - 1 - best]
    return output


def encode(records, refs):
    encoder = RangeEncoder()
    for idx, ((width, height, raw), previous) in enumerate(zip(records, refs)):
        if not raw:
            continue
        predictors = []
        for half, ref in enumerate(previous):
            if half or width > 1:
                encoder.distance(half, 0 if ref is None else idx - ref)
            predictors.append(records[ref][2] if ref is not None else bytes(len(raw)))
        above = two_above = last_error = 0
        errors = [0] * width
        for y in range(height):
            row = 0
            for x in range(width):
                bit = y * width + x
                shift = 7 - bit % 8
                predicted = (predictors[x >= width // 2][bit // 8] >> shift) & 1
                pixel = (raw[bit // 8] >> shift) & 1
                context = ((row & 7) | (((above >> (width - x)) & 63) << 3) |
                           (((two_above >> (width + 1 - x)) & 7) << 9))
                context = ((context << 5) | (predicted << 4) |
                           ((x == 0 or x + 1 == width) << 3) |
                           ((y == 0 or y + 1 == height) << 2) |
                           (last_error << 1) | errors[x])
                encoder.emit(context, pixel)
                row = (row << 1) | pixel
                errors[x] = last_error = pixel ^ predicted
            two_above, above = above, row << 3
    return encoder.finish()


if __name__ == '__main__':
    glyphs = glyph_records()
    packed = encode(glyphs, references(glyphs))
    (ROOT / 'assets/fonts/pet_cn_16_predictive.bin').write_bytes(packed)
    print(f'Encoded {len(glyphs)} glyph records in {len(packed)} bytes.')
