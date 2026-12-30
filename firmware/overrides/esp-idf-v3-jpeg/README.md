# ESP32-P4 v3 JPEG decoder backport

WiFi6 v3 and Pico v3 use ESP-IDF v5.5.4. These files contain Espressif's
[decoder correction](https://github.com/espressif/esp-idf/commit/82c5c2dad45313786fb7e973059bc9094d95c3b2)
for [CVE-2026-55687](https://github.com/espressif/esp-idf/security/advisories/GHSA-v6r2-f6p2-88cj)
applied to that revision. The decoder keeps the v5.5.4 DMA API and configuration.

To reproduce the source bytes in a clean ESP-IDF v5.5.4 checkout, apply the
upstream commit's diff for the following three files under
`components/esp_driver_jpeg` with `git apply`.

- `jpeg_decode.c` and `jpeg_private.h` are stored here.
- `jpeg_parse_marker.c` matches the v1 backport byte for byte and is shared.

The CMake checks bind each backport to the original driver it replaces. The
test in `firmware/tests/p4_jpeg_v1_security_test.py` checks the resulting files.
Review the source checks and remove the override when moving to a fixed SDK.
