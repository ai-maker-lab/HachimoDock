/* Run twice in independent processes. Only the simulated NVS files survive. */
#include "nvs.h"
#include "pet_component_vault.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
static int writes;
static int fail_commit;

esp_err_t nvs_open(const char *ns, int mode, nvs_handle_t *handle) {
  assert(!strcmp(ns, "widget_vault"));
  *handle = mode;
  return ESP_OK;
}
void nvs_close(nvs_handle_t h) { (void)h; }
esp_err_t nvs_get_blob(nvs_handle_t h, const char *key, void *dest, size_t *size) {
  (void)h;
  FILE *f = fopen(key, "rb");
  if (!f) return ESP_ERR_NVS_NOT_FOUND;
  size_t bytes = fread(dest, 1, *size, f);
  int eof = fgetc(f);
  fclose(f);
  *size = bytes;
  return eof == EOF ? ESP_OK : 2;
}
esp_err_t nvs_set_blob(nvs_handle_t h, const char *key, const void *value, size_t size) {
  assert(h == NVS_READWRITE);
  FILE *f = fopen(key,"wb");
  assert(f && fwrite(value, 1, size, f) == size && !fclose(f));
  ++writes;
  return ESP_OK;
}
esp_err_t nvs_erase_key(nvs_handle_t h, const char *key) {
  assert(h == NVS_READWRITE);
  return unlink(key) ? 2 : ESP_OK;
}
esp_err_t nvs_commit(nvs_handle_t h) { assert(h == NVS_READWRITE); return fail_commit ? 2 : ESP_OK; }
int mbedtls_sha256(const unsigned char *name, size_t len, unsigned char *out, int variant) {
  (void)len; (void)variant;
  /* Force the same digest for owners sharing an initial to exercise collisions. */
  memset(out, *name, 32);
  return 0;
}
void mbedtls_platform_zeroize(void *p, size_t n) { memset(p, 0, n); }

int main(int argc, char **argv) {
  assert(argc == 2);
  const char *owner = "offline-tool", *other = "different-game";
  unsigned char input[512], out[512];
  for (unsigned i=0; i<sizeof input; ++i) input[i] = (unsigned char)i;
  if (!strcmp(argv[1], "write")) {
    assert(pet_component_vault_read(owner, 0, out, sizeof out) == PET_VAULT_MISSING);
    for (int slot=0; slot<PET_VAULT_SLOTS; ++slot)
      assert(pet_component_vault_write(owner, slot, input, sizeof input) == 0);
    assert(pet_component_vault_write(owner, 0, input, sizeof input) == 0 && writes == 8);
    assert(pet_component_vault_write(owner, 8, input, 1) == PET_VAULT_INVALID);
    assert(pet_component_vault_write(owner, 0, input, 513) == PET_VAULT_INVALID);
    assert(pet_component_vault_write(other, 0, input + 1, 9) == 0);
    fail_commit = 1;
    assert(pet_component_vault_write(other, 1, input, 2) == PET_VAULT_ERROR);
  } else {
    assert(!strcmp(argv[1], "reboot"));
    assert(pet_component_vault_read(owner, 7, out, sizeof out) == 512 && !memcmp(input, out, 512));
    memset(out, 0x55, sizeof out);
    assert(pet_component_vault_read(owner, 0, out, 511) == PET_VAULT_INVALID && out[0] == 0x55);
    assert(pet_component_vault_read("other-owner", 0, out, 512) == PET_VAULT_ERROR && out[0] == 0x55);
    assert(pet_component_vault_write("other-owner", 0, input, 1) == PET_VAULT_ERROR);
    assert(pet_component_vault_erase("other-owner", 0) == PET_VAULT_ERROR);
    assert(pet_component_vault_forget(owner) && pet_component_vault_forget(owner));
    for (int slot=0; slot<PET_VAULT_SLOTS; ++slot)
      assert(pet_component_vault_read(owner, slot, out, sizeof out) == PET_VAULT_MISSING);
    assert(pet_component_vault_read(other, 0, out, sizeof out) == 9 && !memcmp(out, input + 1, 9));
  }
  return 0;
}
