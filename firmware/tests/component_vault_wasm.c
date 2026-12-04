/* This guest exercises the vault without any component-network imports. */
#include "hachi.h"

static unsigned char record[512], output[512];

static void check(int ok) {
  if (!ok) __builtin_trap();
}

HACHI_EXPORT(hachi_init) void hachi_init(void) {
  hachi_canvas640();
  check(hachi_credential_read(7, output, sizeof output) == -1);
  record[511] = 93;
  check(hachi_credential_write(7, record, sizeof record) == 0);
  check(hachi_credential_read(7, output, 511) == -2 && !output[511]);
  check(hachi_credential_read(7, output, sizeof output) == 512);
  check(!output[0] && output[511] == 93);
  check(hachi_credential_write(0, record, 0) == -2);
  check(hachi_credential_read(7, (void *)(uintptr_t)0xffffffffu, 2) == -2);
  check(hachi_credential_write(8, record, 1) == -2);
  check(hachi_credential_write(0, record, 513) == -2);
  check(hachi_credential_erase(7) == -3);
}

HACHI_EXPORT(hachi_frame) void hachi_frame(int elapsed) {
  (void)elapsed;
  check(hachi_credential_read(7, output, sizeof output) == 512 && output[511] == 93);
  for (int i = 0; i < 7; ++i) check(hachi_credential_erase(0) == 0);
  check(hachi_credential_erase(7) == -3);
}

HACHI_EXPORT(hachi_event) void hachi_event(int type, int a, int b) {
  (void)type; (void)a; (void)b;
  check(hachi_credential_write(0, record + 511, 1) == 0);
  check(hachi_credential_read(0, output, 1) == 1 && output[0] == 93);
  check(hachi_credential_erase(0) == 0);
  check(hachi_credential_read(0, output, 1) == -1 && output[0] == 93);
}
