"""Encode the canonical A1 glyphs for WiFi6 and Pico boot.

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


def base_contexts(width, glyph, border):
    """Pixel history and border bits are independent of the reference."""
    context = border.copy()
    above = two_above = 0
    for start in range(0, len(glyph), width):
        row = 0
        for x in range(width):
            neighbours = ((row & 7) | (((above >> (width - x)) & 63) << 3)
                          | (((two_above >> (width + 1 - x)) & 7) << 9))
            context[start + x] |= neighbours << 5
            row = (row << 1) | int(glyph[start + x])
        two_above, above = above, row << 3
    return context


def prediction_contexts(width, pixels, prediction):
    """Build the three bits determined by the prediction and its errors."""
    errors = pixels ^ prediction
    fragment = prediction << 4
    fragment[..., 1:] |= errors[..., :-1] << 1
    fragment[..., width:] |= errors[..., :-width]
    return fragment


def candidate_distances(half, index, popcount):
    """Shorter references can cost less even with more prediction errors."""
    import numpy as np

    # Search nearest first and resolve all ties in that order. Zero always
    # offers an empty predictor, including at the start of each size group.
    distances = [0]
    if index:
        diff = half[index] ^ half[index - 1::-1]
        hamming = popcount[diff].sum(axis=1, dtype=np.uint16)
        first = 0
        for end in (7, 31, 127, 511, 2047, 32767):
            order = np.argsort(hamming[first:end], kind='stable')[:48]
            distances.extend(order + first + 1)
            if end >= index:
                break
            first = end
    return np.asarray(distances)


class ReferenceSearch:
    """Estimate coding costs with the range model at the current glyph boundary."""

    def __init__(self, encoder, count):
        import numpy as np

        # Live views follow each model update. Round costs to 1/256-bit units
        # once so all candidate comparisons use integral scores.
        self.total = np.frombuffer(encoder.total, dtype=np.uint8)
        self.zeros = np.frombuffer(encoder.zeros, dtype=np.uint8)
        counts = np.arange(1, 257, dtype=np.float64)
        self.cost = np.rint(256 * np.log2(counts[:, None] / counts)).astype(np.int16)
        byte_values = np.arange(256, dtype=np.uint8)[:, None]
        self.popcount = np.unpackbits(byte_values, axis=1).sum(axis=1, dtype=np.uint8)
        # These prefixes mirror RangeEncoder.distance for each possible distance.
        distances = np.arange(count, dtype=np.int32)[:, None]
        shifts = np.arange(14, -1, -1, dtype=np.int32)
        self.distance_bits = (distances >> shifts) & 1
        prefix = ((distances | (1 << 15)) >> (shifts + 1)) & 255
        self.distance_context = PIXEL_CONTEXTS + 512 * shifts + prefix

    def price(self, context, bit):
        import numpy as np

        n, z = self.total[context], self.zeros[context]
        return self.cost[n - 1, np.where(bit, n - z, z) - 1]

    def best_pair(self, width, index, glyph, context, second, seam, masked):
        import numpy as np

        # Score each side independently first. A seam pixel depends on both
        # references through the preceding pixel or the previous scanline.
        choices = []
        for side, half in enumerate(masked):
            if width == 1 and side == 0:
                distances = np.array([0])
                score = np.array([0])
            else:
                distances = candidate_distances(half, index, self.popcount)
                prefix = self.distance_context[distances] + side * 256
                score = self.price(prefix, self.distance_bits[distances]).sum(axis=1)
            prediction = np.unpackbits(half[index - distances], axis=1, count=len(glyph))
            prediction[0] = 0
            fragment = prediction_contexts(width, glyph & (second == side), prediction)
            inside = (second == side) & ~seam
            score += self.price(context[inside] | fragment[:, inside], glyph[inside]).sum(axis=1)
            keep = np.argsort(score, kind='stable')[:72]
            choices.append((distances[keep], score[keep], fragment[keep][:, seam]))

        left, left_cost, left_edge = choices[0]
        right, right_cost, right_edge = choices[1]
        # Only bits 4, 1 and 0 depend on the references. Cache the possible
        # seam costs once per pixel, then evaluate up to 72 x 72 pairs.
        variants = np.arange(20, dtype=np.int32)
        lookup = self.price(context[seam, None] | variants, glyph[seam, None])
        edge = left_edge[:, None, :] | right_edge
        score = left_cost[:, None] + right_cost
        score += lookup[np.arange(lookup.shape[0]), edge].sum(axis=2)
        i, j = np.unravel_index(score.argmin(), score.shape)
        return int(score[i, j]), int(left[i]), int(right[j])


def encode(records):
    from itertools import groupby
    import numpy as np

    encoder = RangeEncoder()
    search = ReferenceSearch(encoder, len(records))
    for (width, height), group in groupby(records, key=lambda glyph: glyph[:2]):
        if not width or not height:
            continue
        data = np.array([list(raw) for _, _, raw in group], dtype=np.uint8)
        pixels = np.unpackbits(data, axis=1, count=width * height)
        y, x = np.divmod(np.arange(width * height), width)
        border = ((x == 0) | (x == width - 1)) * 8 + ((y == 0) | (y == height - 1)) * 4
        border = border.astype(np.int32)
        splits = [x >= width // 2]
        if width > 1 and height > 1:
            splits.append(y >= height // 2)
        parts = []
        for second in splits:
            seam = np.zeros_like(second)
            seam[1:] = second[1:] != second[:-1]
            seam[width:] |= second[width:] != second[:-width]
            masked = [data & np.packbits(second == side) for side in range(2)]
            parts.append((second, seam, masked))

        for index, glyph in enumerate(pixels):
            context = base_contexts(width, glyph, border)
            choices = []
            for horizontal, part in enumerate(parts):
                score, left, right = search.best_pair(width, index, glyph, context, *part)
                if len(parts) == 2:
                    score += int(search.price(PIXEL_CONTEXTS, horizontal))
                choices.append((score, horizontal, left, right))
            _, horizontal, left, right = min(choices)
            if len(parts) == 2:
                encoder.emit(PIXEL_CONTEXTS, horizontal)
            if width > 1:
                encoder.distance(0, left)
            encoder.distance(1, right)
            prediction = np.where(splits[horizontal], pixels[index - right] if right else 0,
                                  pixels[index - left] if left else 0)
            context |= prediction_contexts(width, glyph, prediction)
            for c, bit in zip(context.tolist(), glyph.tolist()):
                encoder.emit(c, bit)
    return encoder.finish()


if __name__ == '__main__':
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--check', action='store_true', help='Verify regeneration without writing.')
    args = parser.parse_args()
    # Stable dimension groups shorten reference distances without storing a permutation.
    glyphs = sorted(glyph_records(), key=lambda glyph: glyph[:2])
    packed = encode(glyphs)
    asset = ROOT / 'assets/fonts/pet_cn_16_predictive.bin'
    if args.check:
        if asset.read_bytes() != packed:
            raise SystemExit('Stale predictive font asset. Run tools/compress_pico_font.py.')
    else:
        asset.write_bytes(packed)
    print(f'Encoded {len(glyphs)} glyph records in {len(packed)} bytes.')
