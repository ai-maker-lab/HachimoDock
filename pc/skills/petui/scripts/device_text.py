"""Font coverage of text rendered by the official device (never package prose)."""
from bisect import bisect_right
import json
from pathlib import Path

CONTRACT = json.loads((Path(__file__).resolve().parents[1] / "contracts/device-text-coverage.json").read_text())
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
    for name in ("negative-screen.json", "runtime/widget.json", "buttons.json", "pc/application.json"):
        try:
            obj = json.loads((root / name).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        for path, text in visible_text(obj, name):
            missing = list(dict.fromkeys(ch for ch in text if not supported(ch)))
            if missing:
                chars = "、".join(f"{ch} (U+{ord(ch):04X})" for ch in missing[:8])
                warnings.append(f"{path} 含设备字库缺少的字符：{chars}")
                if len(warnings) == 20:
                    return warnings
    return warnings
