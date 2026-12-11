"""Exercise the real radio HTTP, MP3, AAC, HLS, MPEG-TS and PCM pipeline with an in-memory TLS peer."""
import json
from pathlib import Path
import re
import shutil
import subprocess

import pytest

ROOT = Path(__file__).resolve().parents[1]


def test_radio_allowlist_matches_bundled_multi_cdn_catalog():
    path = ROOT.parent / "pc/builtin-clawpkgs/city-radio/pc/catalog.json"
    stations = sorted(json.loads(path.read_text()), key=lambda item: -item["rank"])
    expected = []
    for station in stations:
        if not station["available"]:
            continue
        url = station["url"]
        m = re.fullmatch(r"https?://live\.xmcdn\.com/live/(\d{1,12})/64\.m3u8", url)
        if m:
            expected.append([station["id"], station["name"], m[1], "PET_RADIO_CDN_XMCDN"])
            continue
        m = re.fullmatch(r"https?://ls\.qingting\.fm/live/(\d{1,12})\.m3u8", url)
        if m:
            expected.append([station["id"], station["name"], m[1], "PET_RADIO_CDN_LS_QT"])
            continue
        m = re.fullmatch(r"https://lhttp\.qingting\.fm/live/(\d{1,12})/64k\.mp3", url)
        if m and not station["hls"]:
            expected.append([station["id"], station["name"], m[1], "PET_RADIO_CDN_LHTTP_QT"])
    expected = expected[:140]
    source = (ROOT / "main/pet_p4_radio_catalog.inc").read_text()
    actual = []
    for line in source.splitlines():
        if not line.startswith("  {"):
            continue
        body = line.strip()[1:-2]
        head, cdn = body.rsplit(",", 1)
        row = json.loads("[" + head + "]")
        row.append(cdn.strip())
        actual.append(row)
    assert actual == expected
    assert len(actual) >= 12
    # Top 12 offline presets must not depend solely on one CDN.
    assert len({row[3] for row in actual[:12]}) >= 2


def test_radio_stream_chunked_mp3_aac_hls_ts_timeout_and_format_rejection(tmp_path):
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        pytest.skip("ffmpeg generates the synthetic audio fixtures")
    stubs = {
        "esp_heap_caps.h": """
#include <stdlib.h>
#define MALLOC_CAP_SPIRAM 0
#define MALLOC_CAP_8BIT 0
#define heap_caps_calloc(n,s,c) calloc(n,s)
#define heap_caps_free(p) free(p)
""",
        "esp_aac_dec.h": """
#pragma once
#include <stdbool.h>
#include <stdint.h>
#define ESP_AUDIO_ERR_OK 0
#define ESP_AUDIO_ERR_FAIL -1
#define ESP_AUDIO_ERR_BUFF_NOT_ENOUGH -2
#define ESP_AUDIO_SAMPLE_RATE_48K 48000
#define ESP_AUDIO_MONO 1
#define ESP_AUDIO_BIT16 16
typedef int esp_audio_err_t;
typedef struct {
  int32_t sample_rate;
  uint8_t channel;
  uint8_t bits_per_sample;
  bool no_adts_header;
  bool aac_plus_enable;
} esp_aac_dec_cfg_t;
#define ESP_AAC_DEC_CONFIG_DEFAULT() { .sample_rate = 48000, .channel = 1, .bits_per_sample = 16, .no_adts_header = false, .aac_plus_enable = false }
typedef struct {
  uint8_t *buffer;
  uint32_t len;
  uint32_t consumed;
} esp_audio_dec_in_raw_t;
typedef struct {
  uint8_t *buffer;
  uint32_t len;
  uint32_t needed_size;
  uint32_t decoded_size;
} esp_audio_dec_out_frame_t;
typedef struct {
  uint32_t sample_rate;
  uint8_t bits_per_sample;
  uint8_t channel;
  uint32_t bitrate;
  uint32_t frame_size;
} esp_audio_dec_info_t;
esp_audio_err_t esp_aac_dec_open(void *cfg, uint32_t cfg_sz, void **dec_handle);
esp_audio_err_t esp_aac_dec_decode(void *dec_handle, esp_audio_dec_in_raw_t *raw,
                                   esp_audio_dec_out_frame_t *frame, esp_audio_dec_info_t *dec_info);
esp_audio_err_t esp_aac_dec_close(void *dec_handle);
""",
        "esp_timer.h": "#include <stdint.h>\nint64_t esp_timer_get_time(void);\n",
        "esp_tls.h": """
#pragma once
#include <sys/types.h>
#include <stdbool.h>
#include <stdint.h>
#define ESP_OK 0
typedef int esp_err_t;
typedef int *esp_tls_error_handle_t;
typedef struct { int placeholder; } esp_tls_t;
typedef struct {
  bool non_block; int timeout_ms; const uint8_t *cacert_buf; size_t cacert_bytes;
  const char *common_name; bool skip_common_name; esp_err_t (*crt_bundle_attach)(void *);

} esp_tls_cfg_t;
typedef enum { ESP_TLS_CONNECTING } esp_tls_conn_state_t;
esp_err_t esp_tls_get_conn_state(esp_tls_t *, esp_tls_conn_state_t *);
esp_tls_t *esp_tls_init(void);
esp_err_t esp_tls_get_error_handle(esp_tls_t *, esp_tls_error_handle_t *);
esp_err_t esp_tls_get_and_clear_last_error(esp_tls_error_handle_t, int *, int *);
int esp_tls_conn_new_async(const char *, int, int, const esp_tls_cfg_t *, esp_tls_t *);
ssize_t esp_tls_conn_read(esp_tls_t *, void *, size_t);
ssize_t esp_tls_conn_write(esp_tls_t *, const void *, size_t);
void esp_tls_conn_destroy(esp_tls_t *);
""",
        "lwip/dns.h": """
#pragma once
#include <stdint.h>
typedef uint32_t ip_addr_t;
typedef int err_t;
#define DNS_MAX_HOST_IP 2
#define IP_IS_V4(p) (1)
#define ip_2_ip4(p) (p)
#define ip4_addr_get_u32(p) (*(p))
#define ERR_INPROGRESS 1
#define ERR_OK 0
#define LWIP_DNS_ADDRTYPE_IPV4 0
err_t dns_gethostbyname_addrtype(const char *, ip_addr_t *, void (*)(const char *,const ip_addr_t *,void *), void *, unsigned);
""",
        "lwip/tcpip.h": "int tcpip_try_callback(void (*)(void *),void *);",
        "lwip/sockets.h": "#include <sys/socket.h>",
        "esp_crt_bundle.h": "esp_err_t esp_crt_bundle_attach(void *);\n",
        "lwip/inet.h": "#include <arpa/inet.h>\n",
        "esp_tls_errors.h": """
#define ESP_TLS_ERR_SSL_WANT_READ -1
#define ESP_TLS_ERR_SSL_WANT_WRITE -2
#define ESP_ERR_ESP_TLS_CONNECTION_TIMEOUT 10
#define ESP_ERR_ESP_TLS_FAILED_CONNECT_TO_HOST 11
#define ESP_ERR_ESP_TLS_CANNOT_RESOLVE_HOSTNAME 12
""",
        "freertos/FreeRTOS.h": "#define portMAX_DELAY 0\n#define pdTRUE 1\n#define pdPASS 1\n#define pdMS_TO_TICKS(x) (x)\n",
        "freertos/queue.h": """
typedef void *QueueHandle_t;
QueueHandle_t xQueueCreate(int, size_t);
int xQueueReceive(QueueHandle_t, void *, int);
int xQueueOverwrite(QueueHandle_t, const void *);
void vQueueDelete(QueueHandle_t);
""",
        "freertos/task.h": """
int xTaskCreate(void (*)(void *), const char *, int, void *, int, void *);
void vTaskDelay(int);
void vTaskDelete(void *);
""",
    }
    for name, source in stubs.items():
        path = tmp_path / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(source)
    fixture = tmp_path / "tone.mp3"
    subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                    "sine=frequency=440:sample_rate=44100:duration=2", "-ac", "2", "-b:a", "64k",
                    "-write_xing", "0", "-id3v2_version", "0", str(fixture)], check=True)
    finite_mp3, finite_wav = tmp_path / "finite.mp3", tmp_path / "finite.wav"
    finite_aac, finite_ts = tmp_path / "finite.aac", tmp_path / "finite.ts"
    for target, options in (
        (finite_mp3, ["-b:a", "64k", "-write_xing", "0", "-id3v2_version", "0"]),
        (finite_wav, ["-c:a", "pcm_s16le"]),
        (finite_aac, ["-c:a", "aac", "-b:a", "64k", "-f", "adts"]),
        (finite_ts, ["-c:a", "aac", "-b:a", "64k", "-f", "mpegts"]),
    ):
        subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                        "sine=frequency=440:sample_rate=44100:duration=0.25",
                        "-ac", "2", *options, str(target)], check=True)
    # Re-generate finite_wav at 16kHz to preserve exact existing WAV sample count check.
    subprocess.run([ffmpeg, "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi", "-i",
                    "sine=frequency=440:sample_rate=16000:duration=0.25",
                    "-ac", "2", "-c:a", "pcm_s16le", str(finite_wav)], check=True)
    exe = tmp_path / "radio-stream-test"
    subprocess.run(["cc", "-std=c11", "-O2", "-Wall", "-Wextra", "-Werror",
                    "-DPET_P4_SYSTEM_WIFI=1", "-DESP_PLATFORM", "-D_POSIX_C_SOURCE=200809L", "-I", str(tmp_path), "-I", str(ROOT / "main"),
                    str(ROOT / "tests/p4_radio_stream_test.c"), str(ROOT / "main/pet_p4_live_tls.c"), "-o", str(exe)], check=True)
    subprocess.run([str(exe), str(fixture), str(finite_mp3), str(finite_wav),
                    str(finite_aac), str(finite_ts)], check=True, timeout=10)
