"""Compile bounded, filled JSON paths to a native PetUI sprite. Python stdlib only."""
import argparse
import json
import math
from pathlib import Path
import re

MAX_JSON = 128 * 1024
MAX_SPRITE = 64 * 1024
MAX_EDGES = 4096
KEYWORDS = set(("auto break case char const continue default do double else enum extern "
                "float for goto if inline int long register restrict return short signed "
                "sizeof static struct switch typedef union unsigned void volatile while "
                "bool false true alignas alignof nullptr constexpr static_assert main").split())


def fields(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON field")
    return result


def flatten(path, remaining):
    """Flatten absolute Beziers to chords with <= 1/4 px error per axis."""
    if type(path) is not list or not path:
        raise ValueError("expected a nonempty path")
    edges = []
    start = here = None
    lengths = {"M": 3, "L": 3, "Q": 5, "C": 7, "Z": 1}
    for item in path:
        if (type(item) is not list or not item or type(item[0]) is not str
                or lengths.get(item[0]) != len(item)):
            raise ValueError("expected M, L, Q, C or Z with absolute coordinates")
        op = item[0]
        if any(type(n) not in (int, float) or not -4096 <= n <= 4096 for n in item[1:]):
            raise ValueError("coordinates must be finite and within +/-4096")
        if op == "M":
            if start is not None:
                raise ValueError("close each contour with Z before M")
            here = start = tuple(item[1:])
            continue
        if here is None:
            raise ValueError("begin each contour with M")
        if op == "Z":
            edges.append((here, start))
            start = here = None
        elif op == "L":
            dest = tuple(item[1:])
            edges.append((here, dest))
            here = dest
        else:
            points = [here, *zip(item[1::2], item[2::2])]
            degree = len(points) - 1
            second = max(abs(a - 2 * b + c) for axis in zip(*points)
                         for a, b, c in zip(axis, axis[1:], axis[2:]))
            # Linear interpolation error <= max |f''| / (8 * steps**2).
            steps = max(1, math.ceil(math.sqrt(degree * (degree - 1) * second / 2)))
            for step in range(1, steps + 1):
                t = step / steps
                row = points
                while len(row) > 1:
                    row = [tuple((1 - t) * a + t * b for a, b in zip(p, q))
                           for p, q in zip(row, row[1:])]
                edges.append((here, row[0]))
                here = row[0]
        if len(edges) > remaining:
            raise ValueError("more than 4096 flattened edges")
    if start is not None:
        raise ValueError("unclosed path")
    return edges


def paint(pixels, width, height, edges, color):
    # Pixel-center samples, even/odd fill. Half-open Y avoids double counting vertices.
    for row in range(height):
        y = row + 0.5
        crossings = sorted(x0 + (x1 - x0) * (y - y0) / (y1 - y0)
                           for (x0, y0), (x1, y1) in edges if (y0 > y) != (y1 > y))
        for left, right in zip(crossings[::2], crossings[1::2]):
            a, b = max(0, math.ceil(left - 0.5)), min(width, math.ceil(right - 0.5))
            if b > a:
                pixels[row * width + a:row * width + b] = bytes([color]) * (b - a)


def encode(pixels, width, palette):
    data = bytearray([len(palette)])
    for color in palette:
        data.extend(color.to_bytes(2, "little"))
    # 0 repeats the previous row, 1 is transparent, 2..255 index the palette.
    for i in range(len(pixels) - 1, -1, -1):
        if pixels[i] == (pixels[i - width] if i >= width else 1):
            pixels[i] = 0
    pos = 0
    while pos < len(pixels):
        end = pos + 1
        stop = min(pos + 128, len(pixels))
        while end < stop and pixels[end] == pixels[pos]:
            end += 1
        if end - pos >= 3:
            data.extend((128 + end - pos - 1, pixels[pos]))
        else:
            while end < stop and not (end + 2 < len(pixels)
                                      and pixels[end] == pixels[end + 1] == pixels[end + 2]):
                end += 1
            data.append(end - pos - 1)
            data.extend(pixels[pos:end])
        pos = end
    if len(data) > MAX_SPRITE:
        raise ValueError("sprite exceeds 64 KiB, split the artwork")
    return data


def compile_art(spec):
    if type(spec) is not dict or spec.keys() != {"name", "width", "height", "layers"}:
        raise ValueError("expected name, width, height and layers")
    name, w, h, layers = (spec[key] for key in ("name", "width", "height", "layers"))
    if (type(name) is not str or not re.fullmatch("[a-z][a-z0-9_]{0,39}", name)
            or name in KEYWORDS or name.startswith("hachi_")):
        raise ValueError("invalid asset identifier")
    if type(w) is not int or type(h) is not int or not (1 <= w <= 640 and 1 <= h <= 480):
        raise ValueError("width must be 1..640, height 1..480")
    if type(layers) is not list or not 1 <= len(layers) <= 32:
        raise ValueError("expected 1..32 layers")
    pixels = bytearray([1]) * (w * h)
    palette = {}
    remaining = MAX_EDGES
    for layer in layers:
        if (type(layer) is not dict or layer.keys() != {"fill", "path"}
                or type(layer["fill"]) is not str or not re.fullmatch("#[0-9a-fA-F]{6}", layer["fill"])):
            raise ValueError("each layer needs a #RRGGBB fill and a path")
        rgb = int(layer["fill"][1:], 16)
        color = ((rgb >> 8) & 0xf800) | ((rgb >> 5) & 0x7e0) | ((rgb >> 3) & 31)
        index = palette.setdefault(color, len(palette) + 2)
        edges = flatten(layer["path"], remaining)
        remaining -= len(edges)
        paint(pixels, w, h, edges, index)
    if max(pixels) == 1:
        raise ValueError("artwork is entirely transparent")
    return name, w, h, encode(pixels, w, palette)


def make_header(name, width, height, data):
    lines = [f"#ifndef PETUI_ART_{name.upper()}_H", f"#define PETUI_ART_{name.upper()}_H",
             '#include "hachi_render.h"', f"static const uint8_t hachi_art_bytes_{name}[] = {{"]
    for i in range(0, len(data), 20):
        lines.append("    " + ",".join(str(n) for n in data[i:i + 20]) + ",")
    lines += ["};", f"static const hachi_art_t {name} = {{",
              f"    {width}, {height}, sizeof hachi_art_bytes_{name}, hachi_art_bytes_{name}",
              "};", "#endif", ""]
    return "\n".join(lines)


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("source", type=Path)
    cli.add_argument("header", type=Path)
    args = cli.parse_args()
    try:
        if args.header.suffix.lower() != ".h" or not args.source.is_file():
            raise ValueError("expected an input JSON file and an output .h file")
        with args.source.open("rb") as src:
            raw = src.read(MAX_JSON + 1)
        if len(raw) > MAX_JSON:
            raise ValueError("source exceeds 128 KiB")
        spec = json.loads(raw.decode("utf8"), object_pairs_hook=fields)
        name, width, height, data = compile_art(spec)
        # Exclude existing files and symlinks, including hand-written project headers.
        with args.header.open("x", encoding="ascii", newline="\n") as dst:
            dst.write(make_header(name, width, height, data))
        print(json.dumps(dict(name=name, width=width, height=height, spriteBytes=len(data))))
    except (OSError, ValueError, RecursionError) as err:
        cli.error(str(err))


if __name__ == "__main__":
    main()
