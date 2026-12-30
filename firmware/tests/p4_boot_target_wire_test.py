"""USB and trusted panel use the same boot-target request and ACK logic."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_boot_target_wire(tmp_path):
    main = ROOT / "main"
    unit = tmp_path / "boot-target.c"
    id_capacity = next(line for line in (main / "pet_p4_miniapp.h").read_text().splitlines()
                       if line.startswith("#define PET_P4_MINIAPP_WIDGET_ID_MAX "))
    unit.write_text(id_capacity + r'''
#include <assert.h>
#include <stdio.h>
#include "pet_p4_json_source.h"
#include "pet_p4_boot_target_wire.inc"

static const char board[] = "p4-123456abcdef";
static const char boot[] = "1234abcde1234567";
static char saved[PET_P4_MINIAPP_WIDGET_ID_MAX];
static unsigned attempts;

void pet_boot_target_get(char *out, size_t capacity) {
  assert(capacity >= sizeof(saved));
  strcpy(out, saved);
}
bool pet_boot_target_save(const char *id) {
  ++attempts;
  if (!strcmp(id,"unavailable")) return false;
  assert(strlen(id) < sizeof(saved));
  strcpy(saved,id);
  return true;
}

#define get(o,k) cJSON_GetObjectItemCaseSensitive(o,k)
#define RID "\"requestId\":\"device-request-12345678-1234-4123-8123-123456789abc\""
#define TARGET "\"componentId\":\"focus_timer-2\""

static void caps(void) {
  cJSON *o = cJSON_CreateObject();
  pet_boot_target_add_capabilities(o);
  assert(!strcmp(get(o,"bootTarget")->valuestring, "p4-boot-target-v1"));
  cJSON *value = get(o,"bootTargetValue");
  assert(cJSON_GetArraySize(value) == 1 && !strcmp(get(value,"componentId")->valuestring,saved));
  cJSON_Delete(o);
}
static void check(const char *text, bool usb, bool writable, const char *error) {
  cJSON *q = cJSON_ParseWithOpts(text,NULL,true);
  assert(q);
  cJSON *r = pet_boot_target_reply(q,board,boot,usb,writable);
  assert(r && !strcmp(get(r,"boardDeviceId")->valuestring,board));
  assert(!strcmp(get(r,"bootId")->valuestring,boot));
  if (usb) {
    assert(!strcmp(get(r,"requestTopic")->valuestring,"system/boot-target"));
    if (cJSON_IsString(get(q,"requestId")) && get(q,"requestId")->valuestring[0]
        && strlen(get(q,"requestId")->valuestring) <= 64)
      assert(!strcmp(get(r,"requestId")->valuestring,get(q,"requestId")->valuestring));
    else assert(!get(r,"requestId"));
  } else assert(!get(r,"requestId") && !get(r,"requestTopic"));
  if (error) {
    assert(cJSON_IsFalse(get(r,"ok")) && cJSON_IsFalse(get(r,"persisted")));
    assert(!get(r,"componentId") && !strcmp(get(r,"code")->valuestring,error));
    assert(cJSON_IsString(get(r,usb ? "error" : "message")));
  } else {
    assert(cJSON_IsTrue(get(r,"ok")) && cJSON_IsTrue(get(r,"persisted")));
    assert(!strcmp(saved,get(q,"componentId")->valuestring));
    assert(!strcmp(saved,get(r,"componentId")->valuestring));
  }
  cJSON_Delete(r);
  cJSON_Delete(q);
  caps();
}
int main(void) {
  caps();
  const char *bad = "invalid_boot_target";
  check("{}",false,true,bad);
  check("{" RID "}",true,true,bad);
  check("{" TARGET "}",true,true,bad);
  check("{" RID "," TARGET "}",false,true,bad);
  check("{" TARGET "," TARGET "}",false,true,bad);
  check("{" RID "," TARGET "," TARGET "}",true,true,bad);
  check("{" TARGET ",\"extra\":0}",false,true,bad);
  check("{" TARGET ",\"requestId\":\"\"}",true,true,bad);
  check("{" TARGET ",\"requestId\":3}",true,true,bad);
  check("{" TARGET ",\"requestId\":\"12345678901234567890123456789012345678901234567890123456789012345\"}",true,true,bad);
  check("{\"componentId\":null}",false,true,bad);
  check("{\"componentId\":false}",false,true,bad);
  check("{\"componentId\":[]}",false,true,bad);
  const char *unsafe = "{\"componentId\":\"\\u0000foo\"}";
  assert(!pet_json_source_text_limit_bytes(unsafe,strlen(unsafe),4));
  const char *invalid[] = {"1a","-a","_a","Ab","aB","a.b","../path","a/b","a "," a","中文",
                           "abcdefghijklmnopqrstuvwxyz0123456789012345678901"};
  char input[257];
  for (unsigned i = 0; i < sizeof(invalid)/sizeof(invalid[0]); ++i) {
    snprintf(input,sizeof(input),"{\"componentId\":\"%s\"}",invalid[i]);
    check(input,false,true,bad);
  }
  check("{" RID "," TARGET "}",true,false,"device_busy");
  check("{\"componentId\":\"\"}",false,false,"device_busy");
  assert(attempts == 0 && !saved[0]);
  check("{" RID "," TARGET "}",true,true,NULL);
  check("{\"componentId\":\"unavailable\"}",false,true,"boot_target_rejected");
  assert(attempts == 2 && !strcmp(saved,"focus_timer-2"));
  check("{\"componentId\":\"abcdefghijklmnopqrstuvwxyz012345678901234567890\"}",false,true,NULL);
  assert(strlen(saved) == sizeof(saved)-1);
  check("{\"componentId\":\"\"," RID "}",true,true,NULL);
  assert(attempts == 4 && !saved[0]);
  check("{\"componentId\":\"a\"}",false,true,NULL);
  check("{\"componentId\":\"\"}",false,true,NULL);
  assert(attempts == 6 && !saved[0]);
  return 0;
}
''')
    vendor = ROOT / "tests/vendor/cjson"
    binary = tmp_path / "boot-target"
    subprocess.run(["cc", "-std=c11", "-fsanitize=address,undefined", "-Wall", "-Wextra",
                    "-Werror", "-Wno-deprecated-declarations", "-I", str(vendor), "-I",
                    str(main), str(unit), str(vendor/"cJSON.c"), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=10)
