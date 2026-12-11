"""Font coverage of text rendered by the official device (never package prose)."""
from bisect import bisect_right
import json
from pathlib import Path

CONTRACT = json.loads((Path(__file__).resolve().parents[1] / "contracts/device-text-coverage.json").read_text(encoding="utf-8"))
STARTS = [r[0] for r in CONTRACT["ranges"]]
FIELDS = set(CONTRACT["fields"])


def supported(ch):
    cp = ord(ch)
    i = bisect_right(STARTS, cp) - 1
    return ch in "\n\t\r" or cp in CONTRACT["appSymbols"] or (i >= 0 and cp <= CONTRACT["ranges"][i][1])


def visible_text(obj, path):
    if isinstance(obj, dict):
        for key, value in obj.items():
            if key in FIELDS and isinstance(value, str):
                yield f"{path}.{key}", value
            elif key == "texts" and isinstance(value, list):
                for index, entry in enumerate(value):
                    if isinstance(entry, str):
                        yield f"{path}.texts[{index}]", entry
            elif isinstance(value, (list, dict)):
                yield from visible_text(value, f"{path}.{key}")
    elif isinstance(obj, list):
        for i, item in enumerate(obj):
            yield from visible_text(item, f"{path}[{i}]")


def device_text_warnings(root):
    warnings = []
    fallback = {}
    for name in ("negative-screen.json", "runtime/widget.json", "buttons.json", "pc/application.json"):
        try:
            obj = json.loads((root / name).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        surface = obj.get("surface") if isinstance(obj, dict) else None
        fonts = surface.get("fonts") if isinstance(surface, dict) else None
        authored = set()
        for font in fonts if isinstance(fonts, list) else []:
            if isinstance(font, dict) and isinstance(font.get("chars"), str):
                authored.update(font["chars"])
        for path, text in visible_text(obj, name):
            for ch in text:
                # The shipped 32 px face includes precisely the GB2312 Han set.
                if (len(fallback) < 8 and "\u4e00" <= ch <= "\u9fff" and supported(ch)
                        and not ch.encode("gb2312", errors="ignore")
                        and not (ch in authored and ".surface." in path)):
                    fallback.setdefault(ch, path)
            missing = list(dict.fromkeys(ch for ch in text if not supported(ch)))
            if missing:
                chars = "、".join(f"{ch} (U+{ord(ch):04X})" for ch in missing[:8])
                warnings.append(f"{path} 含设备字库缺少的字符：{chars}")
                if len(warnings) == 20:
                    return warnings
    if fallback:
        examples = "、".join(f"{ch}（{path}）" for ch, path in fallback.items())
        warnings.append(f"这些汉字将使用 16 像素备用字形，放大时清晰度较低：{examples}")
    return warnings
