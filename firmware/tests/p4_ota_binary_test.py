"""Negotiated UART OTA. Exercise the real C dispatch and session epoch with RAM flash."""
from pathlib import Path
import os
import subprocess
import pytest

from p4_control_integrity_test import _c_function

ROOT = Path(__file__).resolve().parents[1]


def test_erase_window_is_only_enabled_on_audited_targets(tmp_path):
    (tmp_path / "esp_rom_crc.h").write_text("")
    (tmp_path / "esp_idf_version.h").write_text("#define ESP_IDF_VERSION_VAL(a,b,c) ((a)*10000+(b)*100+(c))\n")
    for version, lo, hi, tee, bypass, p4, allowed in (
        (50501, 1, 199, 0, 0, True, True),
        (50504, 300, 399, 0, 0, True, True),
        (50504, 1, 199, 0, 0, True, False),
        (50501, 300, 399, 0, 0, True, False),
        (50505, 300, 399, 0, 0, True, False),
        (50504, 300, 399, 1, 0, True, False),
        (50504, 300, 399, 0, 1, True, False),
        (50501, 1, 199, 0, 0, False, False),
    ):
        (tmp_path / "sdkconfig.h").write_text(
            f"#define ESP_IDF_VERSION {version}\n#define CONFIG_ESP_REV_MIN_FULL {lo}\n"
            f"#define CONFIG_ESP_REV_MAX_FULL {hi}\n#define CONFIG_SECURE_ENABLE_TEE {tee}\n"
            f"#define CONFIG_SPI_FLASH_BYPASS_BLOCK_ERASE {bypass}\n"
            + ("#define CONFIG_IDF_TARGET_ESP32P4 1\n" if p4 else ""))
        macros = subprocess.check_output(
            ["cc", "-x", "c", "-DESP_PLATFORM", "-dM", "-E", "-I", tmp_path,
             ROOT / "main/pet_p4_ota_binary.h"], text=True)
        assert ("#define PET_OTA_WINDOW_BYTES 65536U" in macros) == allowed


@pytest.mark.parametrize("wifi,sdk", [(0, None), (1, None), (0, "v1"), (1, "v3")],
                         ids=["pico", "wifi6", "pinned-v1", "pinned-v3"])
def test_uart_ota_binary_and_receipt(tmp_path, wifi, sdk):
    ota = (ROOT / "main/pet_p4_ota.c").read_text()
    # Preserve state, mutex, ACK, real begin/write/commit and fallback code.
    production = (
        ota[ota.index("#define PET_P4_OTA_TRANSFER_ID_MAX"):ota.index("/* Inactive OTA slot size")]
        + ota[ota.index("static const char *json_string("):ota.index("static const char *ota_state_name(")]
        + ota[ota.index("static void send_ack_details("):ota.index("esp_err_t pet_p4_ota_init(")]
        + "\n#if PET_P4_SYSTEM_WIFI\n" + _c_function(ota, "wireless_owner_present") + "\n#endif\n"
        + ota[ota.index("static void send_ota_busy("):ota.index("void pet_p4_ota_send_status(")]
    )
    (tmp_path / "esp_rom_crc.h").write_text("""#include <zlib.h>
static uint32_t esp_rom_crc32_le(uint32_t crc, const uint8_t *data, uint32_t n) {
  return (uint32_t)crc32(crc, data, n);
}
""")
    flags = ["-DCONFIG_IDF_TARGET_ESP32P4=1"]
    if sdk == "v3":
        flags += ["-DCONFIG_ESP_REV_MIN_FULL=300", "-DCONFIG_ESP_REV_MAX_FULL=399"]
    else:
        flags += ["-DCONFIG_ESP_REV_MIN_FULL=1", "-DCONFIG_ESP_REV_MAX_FULL=199"]
    if sdk:
        key = f"PET_{sdk.upper()}_SDK_ROOT"
        if not os.environ.get(key):
            pytest.skip(f"set {key} to also exercise the installed esp_ota_ops.c")
        components = Path(os.environ[key]) / "components"
        ops = (components / "app_update/esp_ota_ops.c").read_text()
        implementations = "\n".join(_c_function(ops, name) for name in ("esp_ota_begin", "esp_ota_write"))
        (tmp_path / "ota_sdk.h").write_text(
            (ROOT / "tests/fixtures/ota_window_sdk.h.in").read_text().replace("/* SDK_OPS */", implementations))
        flags += ["-DTEST_IDF_OPS", "-I", components / "esp_common/include"]
    else:
        (tmp_path / "esp_idf_version.h").write_text(
            "#define ESP_IDF_VERSION_VAL(a,b,c) ((a)*10000+(b)*100+(c))\n#define ESP_IDF_VERSION 50501\n")
    host = tmp_path / "binary.c"
    host.write_text((ROOT / "tests/fixtures/ota_binary.c.in").read_text().replace(
        "/* OTA_PRODUCTION */", production))
    vendor = ROOT / "tests/vendor/cjson"
    exe = tmp_path / "binary"
    subprocess.run([
        "cc", "-std=c11", "-D_POSIX_C_SOURCE=200809L", f"-DPET_P4_SYSTEM_WIFI={wifi}", *flags,
        "-DPET_P4_SERIAL_CONTROL_INTEGRITY=1", "-DPET_P4_SERIAL_CONTROL_NEGOTIATED=1",
        "-DPET_P4_HELLO_ASYNC=1", "-fsanitize=address,undefined", "-Wall", "-Wextra",
        "-Werror", "-Wno-unused-variable", "-Wno-deprecated-declarations",
        "-I", tmp_path, "-I", ROOT / "main", "-I", vendor, host, vendor / "cJSON.c",
        ROOT / "main/pet_p4_control_session.c", "-lz", "-lm", "-o", exe,
    ], check=True)
    subprocess.run([exe], check=True)
