"""Keep shipping flags independent of experimental PlatformIO inheritance."""
import configparser
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]


def test_four_board_profiles_use_a_common_runtime_and_only_their_own_features():
    cfg = configparser.ConfigParser(interpolation=None)
    cfg.read(ROOT / "platformio.ini")
    runtime = cfg["shipping_runtime"]
    # Resolve the retired chain as a compatibility reference. Never inherit it.
    def expand(section, field):
        def nested(m):
            return expand(*m.groups())
        return re.sub(r"\$\{([^}]+)\.([a-z0-9_]+)\}", nested, cfg[section][field])

    candidate = "env:esp32_p4_program_public_candidate"
    def instrumented(profile):
        # Only the four shipping targets link commit timing and the GC wrapper.
        original = expand(profile, "build_flags").split()
        i = original.index("-Wl,--wrap=spiffs_api_read")
        return original[:i] + ["-DPET_P4_INSTALL_TIMING=1", "-Wl,--wrap=spiffs_gc_check"] + original[i:]

    assert runtime["base"].split() == instrumented(candidate)
    versions = set()
    for board, target in (("pico", "pico"), ("wifi6", "wifi6_system_settings")):
        for rev in ("v1", "v3"):
            key = f"env:esp32_p4_{target}_{rev}"
            env = cfg[key]
            version, suffix = env["custom_p4_project_version"].rsplit("-", 1)
            versions.add(version)
            assert suffix == board
            assert env["build_unflags"].strip() == "${shipping_lean_flags.build_unflags}"
            flags = expand(key, "build_flags").split()
            shared = instrumented(candidate + ("_v3" if rev == "v3" else ""))
            assert flags == shared + expand("shipping_runtime", board).split() + cfg["shipping_lean_flags"]["build_flags"].split()
            assert ("-DPET_P4_BOARD_PICO=1" in flags) == (board == "pico")
            assert ("-DPET_P4_SYSTEM_WIFI=1" in flags) == (board == "wifi6")
            assert ("-Wl,--wrap=dl_esp32p4_sr_memcpy" in flags) == (rev == "v3")
            assert "-DPET_P4_HIL_PROBES=0" in flags
            for switch in ("PET_PRIVATE_PARENT_CAPACITY_ACCEPTANCE", "PET_COMPONENT_PROGRAM_RAM_RESUME",
                           "PET_VARIABLE_OWNERS_ENABLED", "PET_P4_UART_PACED_REFERENCE"):
                assert flags.index("-D" + switch + "=1") < flags.index("-U" + switch)
    assert len(versions) == 1
