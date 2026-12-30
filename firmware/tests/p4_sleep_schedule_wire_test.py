"""Exercise the shared USB + paired Wi-Fi schedule codec against the production cJSON API."""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def test_device_sleep_schedule_wire_contract(tmp_path):
    unit = tmp_path / "sleep_schedule_wire.c"
    unit.write_text(r'''
#include <assert.h>
#include <stdio.h>
#include "pet_p4_sleep_schedule_wire.inc"

static const char board[] = "p4-123456abcdef";
static const char boot[] = "1234abcde1234567";
static pet_sleep_schedule_t current = {.sleep_minute = 1380, .wake_minute = 480};
static unsigned writes;
static bool fail;
static uint64_t clock_ms;
static int32_t clock_offset;

pet_sleep_schedule_t pet_sleep_schedule_get(void) { return current; }
bool pet_sleep_schedule_save(pet_sleep_schedule_t next, uint64_t ms, int32_t offset) {
  ++writes;
  if (fail) return false;
  current = next;
  clock_ms = ms;
  clock_offset = offset;
  return true;
}

#define get(o,k) cJSON_GetObjectItemCaseSensitive(o,k)
#define VALID "\"enabled\":true,\"repeat\":\"weekdays\",\"sleepMinute\":1439,\"wakeMinute\":0," \
              "\"utcMs\":1798440000123,\"utcOffsetMinutes\":-330"
#define RID "\"requestId\":\"device-request-12345678-1234-4123-8123-123456789abc\""
#define APPLY "\"applyNow\":true"

static void check_value(const cJSON *o) {
  assert(cJSON_IsBool(get(o, "enabled")) && cJSON_IsTrue(get(o,"enabled")) == current.enabled);
  assert(!strcmp(get(o,"repeat")->valuestring, current.weekdays ? "weekdays" : "daily"));
  assert(get(o,"sleepMinute")->valuedouble == current.sleep_minute);
  assert(get(o,"wakeMinute")->valuedouble == current.wake_minute);
}
static void check_caps(void) {
  cJSON *caps = cJSON_CreateObject();
  pet_sleep_schedule_add_capabilities(caps);
  assert(!strcmp(get(caps,"sleepSchedule")->valuestring, "p4-sleep-schedule-v1"));
  assert(!strcmp(get(caps,"sleepWorkCalendar")->valuestring, "cn-2025-2027-v1"));
  check_value(get(caps,"sleepScheduleValue"));
  cJSON_Delete(caps);
}
static void check(const char *text, bool usb, bool writable, const char *expected_error) {
  cJSON *request = cJSON_Parse(text);
  assert(request);
  cJSON *reply = pet_sleep_schedule_reply(request, board, boot, usb,
                                          writable ? PET_SETTING_READY : PET_SETTING_RECORDING);
  assert(reply && !strcmp(get(reply, "boardDeviceId")->valuestring, board));
  assert(!strcmp(get(reply, "bootId")->valuestring, boot));
  if (usb) {
    assert(!strcmp(get(reply,"requestTopic")->valuestring, "system/sleep-schedule"));
    if (cJSON_IsString(get(request, "requestId")) && get(request,"requestId")->valuestring[0])
      assert(!strcmp(get(reply, "requestId")->valuestring, get(request, "requestId")->valuestring));
  } else assert(!get(reply, "requestId") && !get(reply,"requestTopic"));
  if (expected_error) {
    assert(!get(reply, "applyNow"));
    assert(cJSON_IsFalse(get(reply,"ok")) && cJSON_IsFalse(get(reply,"persisted")));
    assert(!strcmp(get(reply,"code")->valuestring, expected_error));
    assert(cJSON_IsString(get(reply,usb ? "error" : "message")));
    if (!strcmp(expected_error,"device_busy")) {
      assert(!strcmp(get(reply,"busyReason")->valuestring,"recording"));
      assert(strstr(get(reply,usb ? "error" : "message")->valuestring,"录音"));
    } else assert(!get(reply,"busyReason"));
  } else {
    assert(cJSON_IsTrue(get(reply,"ok")) && cJSON_IsTrue(get(reply,"persisted")));
    if (get(request, "applyNow")) assert(cJSON_IsTrue(get(reply, "applyNow")));
    else assert(!get(reply, "applyNow"));
    assert(!get(reply,"busyReason"));
    check_value(reply);
  }
  cJSON_Delete(reply);
  cJSON_Delete(request);
  check_caps();
}
static void check_busy(int usb, pet_setting_gate_t gate, const char *reason) {
  cJSON *q = cJSON_Parse(usb ? "{" VALID "," RID "}" : "{" VALID "}");
  cJSON *runtime = cJSON_CreateObject();
  const char *identity = gate == PET_SETTING_IDENTITY ? "" : board;
  if (!identity[0]) gate = PET_SETTING_READY;
  pet_sleep_schedule_add_readiness(runtime, identity, boot, gate);
  assert(cJSON_IsFalse(get(runtime,"sleepScheduleReady")));
  assert(!strcmp(get(runtime,"sleepScheduleBusyReason")->valuestring,reason));
  cJSON *r = pet_sleep_schedule_reply(q, identity, boot, usb, gate);
  assert(cJSON_IsFalse(get(r,"ok")) && cJSON_IsFalse(get(r,"persisted")));
  assert(!strcmp(get(r,"code")->valuestring,"device_busy"));
  assert(!strcmp(get(r,"busyReason")->valuestring,reason));
  assert(!get(r,usb ? "message" : "error"));
  assert((unsigned char)get(r,usb ? "error" : "message")->valuestring[0] >= 0xe0);
  char buf[512];
  assert(cJSON_PrintPreallocated(r, buf, sizeof(buf), false));
  cJSON_Delete(q); cJSON_Delete(runtime); cJSON_Delete(r);
}
int main(void) {
  check_caps();
  const char *reasons[] = {NULL,"transport","identity","storage","checkpoint","reboot","ota",
    "approval","asset_transfer","appearance","appearance_locked","recording","conversation",
    "playback","music","audio_busy"};
  for (int i=1; i<=PET_SETTING_AUDIO_BUSY; ++i) {
    check_busy(0, i, reasons[i]);
    check_busy(1, i, reasons[i]);
  }
  cJSON *runtime = cJSON_CreateObject();
  pet_sleep_schedule_add_readiness(runtime,board,boot,PET_SETTING_READY);
  assert(cJSON_IsTrue(get(runtime,"sleepScheduleReady")) && !get(runtime,"sleepScheduleBusyReason"));
  cJSON_Delete(runtime);
  const char *bad = "invalid_sleep_schedule";
  check("{" VALID "," APPLY "}", false, true, bad);
  check("{" VALID "," APPLY "}", true, true, bad);
  check("{" VALID "," RID "," APPLY "," APPLY "}", true, true, bad);
  check("{" VALID "," RID ",\"applyNow\":false}", true, true, bad);
  check("{" VALID "," RID ",\"applyNow\":1}", true, true, bad);
  check("{" VALID "," RID ",\"applyNow\":\"true\"}", true, true, bad);
  check("{" VALID "," RID ",\"applyNow\":null}", true, true, bad);
  check("{" VALID "," RID ",\"other\":true}", true, true, bad);
  check("{\"enabled\":false,\"repeat\":\"daily\",\"sleepMinute\":1380,\"wakeMinute\":480,"
        "\"utcMs\":4102444799999,\"utcOffsetMinutes\":840," RID "," APPLY "}", true, true, bad);
  check("{" VALID "," RID "," APPLY "}", true, false, "device_busy");
  check("{" VALID "}", true, true, bad);
  check("{" VALID ",\"requestId\":1}", true, true, bad);
  check("{" VALID ",\"requestId\":\"\"}", true, true, bad);
  check("{" VALID "," RID "}", false, true, bad);
  check("{" VALID ",\"enabled\":true}", false, true, bad);
  check("{" VALID ",\"wakeup\":true}", false, true, bad);
  check("{\"enabled\":true,\"repeat\":\"weekdays\",\"sleepMinute\":480,\"wakeMinute\":1380,"
        "\"utcMs\":1798440000123,\"utcOffsetMinutes\":480}", false, true, bad);
  check("{" VALID "," RID "}", true, false, "device_busy");
  check("{" VALID "}", false, false, "device_busy");
  const char *invalid[][2] = {
    {"enabled","1"},{"enabled","\"true\""},{"repeat","0"},{"repeat","\"weekend\""},
    {"sleepMinute","-1"},{"sleepMinute","1439.5"},{"wakeMinute","1440"},
    {"wakeMinute","1439"},{"wakeMinute","\"0\""},{"utcMs","1577836799999"},
    {"utcMs","4102444800000"},{"utcMs","1798440000123.5"},
    {"utcOffsetMinutes","-841"},{"utcOffsetMinutes","841"},{"utcOffsetMinutes","5.5"}
  };
  for (unsigned i=0;i<sizeof(invalid)/sizeof(invalid[0]);++i) {
    cJSON *q = cJSON_Parse("{" VALID "}");
    cJSON_DeleteItemFromObjectCaseSensitive(q,invalid[i][0]);
    cJSON *reply = pet_sleep_schedule_reply(q, board, boot, false, PET_SETTING_READY);
    assert(cJSON_IsFalse(get(reply,"ok")));
    cJSON_Delete(reply);
    assert(cJSON_AddItemToObject(q, invalid[i][0], cJSON_Parse(invalid[i][1])));
    char *s = cJSON_PrintUnformatted(q);
    check(s,false,true,bad);
    cJSON_free(s);
    cJSON_Delete(q);
  }
  assert(writes == 0);
  fail = true;
  check("{" VALID "," RID "}", true, true, "persist_failed");
  assert(writes == 1 && !current.enabled && clock_ms == 0);
  fail = false;
  check("{" VALID "," RID "}", true, true, NULL);
  assert(writes == 2 && current.enabled && current.weekdays && current.sleep_minute == 1439 && !current.wake_minute);
  assert(clock_ms == 1798440000123ULL && clock_offset == -330);
  check("{\"enabled\":false,\"repeat\":\"daily\",\"sleepMinute\":1380,\"wakeMinute\":480,"
        "\"utcMs\":4102444799999,\"utcOffsetMinutes\":840}", false, true, NULL);
  assert(writes == 3 && !current.enabled && !current.weekdays && current.sleep_minute == 1380 && current.wake_minute == 480);
  assert(clock_ms == 4102444799999ULL && clock_offset == 840);
  fail = true;
  check("{" VALID "," RID "," APPLY "}", true, true, "persist_failed");
  assert(writes == 4 && !current.enabled);
  fail = false;
  check("{" VALID "," RID "," APPLY "}", true, true, NULL);
  assert(writes == 5 && current.enabled && current.weekdays && current.sleep_minute == 1439);
  assert(clock_ms == 1798440000123ULL && clock_offset == -330);
  return 0;
}
''')
    vendor = ROOT / "tests/vendor/cjson"
    binary = tmp_path / "sleep_schedule_wire"
    subprocess.run(["cc", "-std=c11", "-fsanitize=address,undefined", "-Wall", "-Wextra",
                    "-Werror", "-Wno-deprecated-declarations", "-I", str(vendor), "-I",
                    str(ROOT/"main"), str(unit), str(vendor/"cJSON.c"), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=10)


def test_fast_schedule_waits_for_encoded_ack(tmp_path):
    """Only the successful USB ACK may shorten the post-save adjustment window."""
    from p4_control_integrity_test import _c_function
    protocol = (ROOT / "main/pet_p4_protocol.c").read_text()
    start = protocol.index("typedef struct { pet_p4_send_line_fn send; void *ctx; } sleep_ack_route_t;")
    route = protocol[start:protocol.index("bool pet_p4_handle_line_with_reply(", start)]
    begin = protocol.index("const bool saved =", protocol.index("pet_sleep_schedule_reply(payload,"))
    dispatch = protocol[begin:protocol.index("if (!saved)", begin)]
    unit = tmp_path / "schedule_ack.c"
    unit.write_text(r'''
#include <assert.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include "cJSON.h"
typedef void (*pet_p4_send_line_fn)(const char *, void *);
static unsigned sent, rechecks;
static void pet_sleep_schedule_recheck_after_ack(void) {
  assert(sent == 1 && rechecks == 0);
  ++rechecks;
}
static void capture(const char *line, void *ctx) {
  assert(ctx == &sent && sent == 0 && rechecks == 0);
  assert(strstr(line, "\"topic\":\"protocol/ack\"") && strstr(line, "\"payload\":{"));
  ++sent;
}
''' + _c_function(protocol, "send_topic_payload") + route + r'''
static void dispatch(pet_p4_send_line_fn send_line, void *ctx, cJSON *reply) {
''' + dispatch + r'''
}
static int allowance;
static void *limited(size_t size) {return allowance-- > 0 ? malloc(size) : NULL;}
static cJSON *ok(void) {
  return cJSON_Parse("{\"ok\":true,\"persisted\":true,\"applyNow\":true}");
}
int main(void) {
  dispatch(capture, &sent, ok());
  assert(sent == 1 && rechecks == 1);
  sent = rechecks = 0;
  dispatch(capture, &sent, cJSON_Parse("{\"ok\":true,\"persisted\":true}"));
  assert(sent == 1 && !rechecks);
  sent = 0;
  dispatch(capture, &sent, cJSON_Parse("{\"ok\":false,\"persisted\":false}"));
  assert(sent == 1 && !rechecks);
  sent = 0;
  dispatch(NULL, &sent, ok());
  assert(!sent && !rechecks);
  cJSON_Hooks hooks = {limited, free};
  for (int i = 0; i < 6; ++i) {
    cJSON *reply = ok();
    allowance = i;
    cJSON_InitHooks(&hooks);
    dispatch(capture, &sent, reply);
    cJSON_InitHooks(NULL);
    assert(!sent && !rechecks);
  }
  return 0;
}
''')
    vendor = ROOT / "tests/vendor/cjson"
    binary = tmp_path / "schedule_ack"
    subprocess.run(["cc", "-std=c11", "-fsanitize=address,undefined", "-Wall", "-Wextra",
                    "-Werror", "-Wno-deprecated-declarations", "-I", str(vendor),
                    str(unit), str(vendor/"cJSON.c"), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=10)
