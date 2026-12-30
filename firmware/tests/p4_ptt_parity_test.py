"""Run the wired PTT serializer on synthetic PCM, without a device or microphone."""
import base64
import json
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
# Shared with the desktop tests. The 640 bytes are i % 251 in wire order.
EXPECTED = (
    "K09lbC9tCnchWVNyHycDdRRPGHgQem1NVVQGD0IhZEI2QGhRNnp3NQFyOlEaMEBYE3taXxdiZF4Q"
    "f3ICFTo7Wh5sdmMSYFZIF2BjLgk7ZRhzbUsCfE8ICBIkVCs1NwstMwF6fHoWE3B/LC4hejwXI2IOVRNuF3kAbT0RXmZ3OUY="
)


def test_ptt_xor128_wire_compatibility(tmp_path):
    src = (ROOT / "main/pet_p4_audio.c").read_text()
    fnv = src[src.index("static uint64_t fnv1a64_update("):src.index("static bool send_topic_to_transport(")]
    serializer = src[src.index("static bool send_audio_chunk("):src.index("static void send_audio_end(")]
    # Mock the SDK encoder and final transport. Use production cJSON so
    # reusing the encoder scratch tests ownership of the original data too.
    harness = r'''
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdbool.h>
#include <string.h>
#include "cJSON.h"
#define PET_P4_AUDIO_FRAME_BYTES 640
static bool fail_parity;
static int mbedtls_base64_encode(unsigned char *out,size_t capacity,size_t *length,const uint8_t *raw,size_t n) {
  static const char alphabet[]="ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  if ((fail_parity && n == 128) || capacity <= ((n+2)/3)*4) return -1;
  size_t at=0;
  for (size_t i=0;i<n;i+=3) {
    unsigned v=(unsigned)raw[i]<<16;
    if (i+1<n) v|=(unsigned)raw[i+1]<<8;
    if (i+2<n) v|=raw[i+2];
    out[at++]=alphabet[(v>>18)&63]; out[at++]=alphabet[(v>>12)&63];
    out[at++]=i+1<n?alphabet[(v>>6)&63]:'='; out[at++]=i+2<n?alphabet[v&63]:'=';
  }
  *length=at;
  return 0;
}
static bool capture_frame(const char *owner,const char *topic,cJSON *payload,bool live) {
  assert(owner && !strcmp(topic,"audio/chunk"));
  assert(live == cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(payload,"aec")));
  char *line=cJSON_PrintUnformatted(payload);
  assert(line);
  puts(line);
  cJSON_free(line);
  cJSON_Delete(payload);
  return true;
}
''' + fnv + serializer + r'''
int main(void) {
  uint8_t pcm[640];
  for (size_t i=0;i<sizeof(pcm);++i) pcm[i]=(uint8_t)(i%251);
  assert(send_audio_chunk("", "s", 0, pcm, 640, false, false, "", true));
  assert(send_audio_chunk("", "s", 0, pcm, 640, false, false, "", false));
  assert(send_audio_chunk("lan-note-x", "s", 0, pcm, 640, false, false, "", true));
  assert(send_audio_chunk("\001wifi-ptt", "s", 0, pcm, 640, false, false, "", true));
  assert(send_audio_chunk("component", "s", 0, pcm, 640, false, false, "", true));
  assert(send_audio_chunk("", "s", 0, pcm, 640, true, true, "rtc", true));
  assert(send_audio_chunk("", "s", 0, pcm, 640, false, false, "rtc", true));
  assert(send_audio_chunk("", "s", 0, pcm, 638, false, false, "", true));
  fail_parity=true;
  assert(send_audio_chunk("", "s", 0, pcm, 640, false, false, "", true));
  return 0;
}
'''
    fixture = tmp_path / "ptt.c"
    fixture.write_text(harness)
    cjson = ROOT / "tests/vendor/cjson"
    out = tmp_path / "ptt"
    # The vendored cJSON uses sprintf, deprecated in the macOS SDK.
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-Wno-deprecated-declarations",
                    "-fsanitize=address,undefined",
                    "-I", str(cjson), str(fixture), str(cjson / "cJSON.c"), "-lm", "-o", str(out)],
                   check=True, timeout=30)
    lines = subprocess.check_output([str(out)], timeout=10).splitlines()
    rows = [json.loads(line) for line in lines]
    assert len(rows) == 9
    pcm = bytes(i % 251 for i in range(640))
    encoded = base64.b64encode(pcm)
    assert len(encoded) == 856 and encoded.endswith(b"==")
    parity = bytearray(128)
    for i, char in enumerate(encoded):
        parity[i % 128] ^= char
    wire = rows[0].pop("pttXor128")
    assert wire == EXPECTED and base64.b64decode(wire, validate=True) == parity
    assert rows[0] == rows[1] == rows[-1] == {
        "sessionId": "s", "seq": 0, "bytes": 640, "checksum": "b157512e983eff38",
        "data": encoded.decode("ascii"), "aec": False, "conversationSessionId": "",
    }
    assert all("pttXor128" not in row for row in rows)
    assert rows[5]["vadSpeech"] is True and rows[5]["conversationSessionId"] == "rtc"
    assert base64.b64decode(rows[7]["data"], validate=True) == pcm[:638]
