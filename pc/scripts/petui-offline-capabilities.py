"""Refresh offline PetUI profiles from shipped build flags and HELLO declarations."""
import argparse
import configparser
import json
import re
from pathlib import Path

PC = Path(__file__).resolve().parents[1]
FIRMWARE = PC.parent / "firmware"
DEST = PC / "skills/petui/contracts/offline-capabilities.json"
# Only statically enabled contracts belong here. Runtime readiness, permissions
# and device state cannot be established by looking at the build.
FEATURES = {
    "PET_FORM_V2_ENABLED": ["widgetAppFormV2"],
    "PET_FORM_V3_ENABLED": ["widgetAppFormV3"],
    "PET_P4_APP_SHELL": ["widgetAppShell"],
    "PET_P4_DATA_ROWS": ["widgetDataRows"],
    "PET_P4_LONGTEXT": ["widgetLongText"],
    "PET_P4_NOTIFY": ["widgetNotify"],
    "PET_P4_CELLS_V1": ["widgetCells"],
    "PET_P4_TEXT_TABLE": ["widgetTexts"],
    "PET_P4_GRAPHICS_V2": ["widgetGraphicsV2"],
    "PET_P4_PARTICLES": ["widgetParticles"],
    "PET_P4_BODIES": ["widgetBodies"],
    "PET_SERVICE_BRIDGE_ENABLED": ["widgetServiceBridge"],
    "PET_HOST_COLLECTION_ENABLED": ["widgetHostCollection"],
    "PET_P4_COMPONENT_NETWORK": ["widgetWifiFeed", "widgetPrivateFeed", "widgetWifiFeedMap",
                                 "widgetWifiFeedHttp", "widgetPublicMqtt"],
    "PET_P4_SYSTEM_WIFI": ["widgetWifiData", "widgetWifiAudio", "widgetWifiAudioHls"],
    "PET_P4_SCOPED_WRITE": ["widgetScopedWrite"],
}


def generate():
    config = configparser.ConfigParser(interpolation=None, strict=False)
    config.read(FIRMWARE / "platformio.ini", encoding="utf-8")
    main = FIRMWARE / "main"
    hello = (main / "pet_p4_protocol.c").read_text()
    macros = dict(re.findall(r'^#define (PET_\w+) "([^"]+)"', "\n".join(
        header.read_text() for header in sorted(main.glob("pet_p4_*.h"))), re.M))
    literals = re.findall(r'cJSON_AddStringToObject\(capabilities,\s*"(widget\w+)",\s*("[^"]+"|PET_\w+)\)', hello)

    def value(name):
        matches = [v for k, v in literals if k == name]
        if len(matches) != 1:
            raise ValueError(f"Review firmware capability {name} before regenerating")
        item = matches[0]
        return json.loads(item) if item.startswith('"') else macros[item]

    def flags(section, key):
        text = config[section][key]
        return re.sub(r"\$\{([^.}]+)\.(\w+)\}", lambda m: flags(*m.groups()), text)

    profiles = {}
    for family, target in (("wifi6", "wifi6_system_settings"), ("pico", "pico")):
        for revision in ("v1", "v3"):
            env = f"env:esp32_p4_{target}_{revision}"
            enabled = {}
            for op, name, val in re.findall(r"-([DU])(PET_\w+)(?:=(\w+))?", flags(env, "build_flags")):
                enabled[name] = op == "D" and val in ("", "1")
            grants = {key: value(key) for flag, keys in FEATURES.items() if enabled.get(flag) for key in keys}
            if enabled.get("PET_P4_QUOTA_V3"):
                grants["widgetQuota"] = "p4-quota-v3"
            if enabled.get("PET_CANVAS_ENABLED") and enabled.get("PET_P4_CANVAS_V2"):
                grants["widgetCanvas"] = "p4-canvas-v2"
            if all(enabled.get(k) for k in ("PET_COMPONENT_PROGRAM_ENABLED", "PET_COMPONENT_PROGRAM_EXECUTION_REVIEWED", "PET_P4_PROGRAM_V2")):
                grants["widgetProgram"] = macros["PET_COMPONENT_PROGRAM_ENGINE_V2"]
            profiles[f"{family}-{revision}"] = grants
    common = {k: v for k, v in profiles["wifi6-v1"].items() if all(p.get(k) == v for p in profiles.values())}
    return {"common": common, "boards": {name: {k: v for k, v in p.items() if k not in common}
                                         for name, p in profiles.items()}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    result = json.dumps(generate(), indent=2, sort_keys=True) + "\n"
    if parser.parse_args().check:
        if result != DEST.read_text():
            raise SystemExit("Regenerate the PetUI offline capability table")
    else:
        DEST.write_text(result)
