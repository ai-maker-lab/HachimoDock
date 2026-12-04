#include "pet_component_vault.h"

#include "mbedtls/platform_util.h"
#include "mbedtls/sha256.h"
#include "nvs.h"
#include <pthread.h>
#include <stdint.h>
#include <string.h>

/* A single NVS namespace avoids consuming a namespace for each install.
 * Each blob carries its full owner so a truncated-key collision fails closed. */
static const char vault_namespace[] = "widget_vault";
static pthread_mutex_t vault_lock = PTHREAD_MUTEX_INITIALIZER;
typedef struct {
  char owner[48];
  uint8_t slot;
  uint8_t value[PET_VAULT_BYTES];
} vault_record_t;

static bool make_key(const char *owner, unsigned slot, char key[16]) {
  if (!owner || !*owner || strlen(owner) >= sizeof(((vault_record_t *)0)->owner) ||
      slot >= PET_VAULT_SLOTS) return false;
  unsigned char digest[32];
  if (mbedtls_sha256((const unsigned char *)owner, strlen(owner), digest, 0)) return false;
  static const char hex[] = "0123456789abcdef";
  for (unsigned i = 0; i < 7; ++i) {
    key[2*i] = hex[digest[i] >> 4];
    key[2*i+1] = hex[digest[i] & 15];
  }
  key[14] = '0' + slot;
  key[15] = 0;
  return true;
}

enum vault_op { READ_SLOT, WRITE_SLOT, ERASE_SLOT };

static int access_slot(enum vault_op op, const char *owner, int slot,
                       const void *input, void *output, size_t capacity) {
  char key[16];
  if (!make_key(owner, slot, key)) return PET_VAULT_INVALID;
  pthread_mutex_lock(&vault_lock);
  nvs_handle_t handle;
  esp_err_t err = nvs_open(vault_namespace, op == WRITE_SLOT ? NVS_READWRITE : NVS_READONLY, &handle);
  int result = PET_VAULT_ERROR;
  if (err == ESP_ERR_NVS_NOT_FOUND) {
    if (op == ERASE_SLOT) result = 0;
    if (op == READ_SLOT) result = PET_VAULT_MISSING;
  } else if (err == ESP_OK) {
    vault_record_t record = {0};
    const size_t header = offsetof(vault_record_t, value);
    size_t size = sizeof record;
    err = nvs_get_blob(handle, key, &record, &size);
    bool matches = err == ESP_OK && size > header && size <= sizeof record &&
                   !strncmp(owner, record.owner, sizeof record.owner) && record.slot == slot;
    if (matches || err == ESP_ERR_NVS_NOT_FOUND) {
      if (op == READ_SLOT) {
        if (!matches) result = PET_VAULT_MISSING;
        else if (capacity < size - header) result = PET_VAULT_INVALID;
        else {
          memcpy(output, record.value, size - header);
          result = (int)(size - header);
        }
      } else if (op == WRITE_SLOT) {
        if (!matches || size != header + capacity || memcmp(input, record.value, capacity)) {
          strcpy(record.owner, owner);
          record.slot = (uint8_t)slot;
          memcpy(record.value, input, capacity);
          err = nvs_set_blob(handle, key, &record, header + capacity);
        }
        if (err == ESP_OK && nvs_commit(handle) == ESP_OK) result = 0;
      } else if (!matches) result = 0;
      else {
        /* Reopen for writing only when a record actually needs erasing. */
        nvs_close(handle);
        err = nvs_open(vault_namespace, NVS_READWRITE, &handle);
        if (err == ESP_OK && nvs_erase_key(handle, key) == ESP_OK &&
            nvs_commit(handle) == ESP_OK) result = 0;
        if (err != ESP_OK) {
          mbedtls_platform_zeroize(&record, sizeof record);
          pthread_mutex_unlock(&vault_lock);
          return PET_VAULT_ERROR;
        }
      }
    }
    mbedtls_platform_zeroize(&record, sizeof record);
    nvs_close(handle);
  }
  pthread_mutex_unlock(&vault_lock);
  return result;
}

int pet_component_vault_write(const char *owner, int slot, const void *value, size_t size) {
  if (!value || !size || size > PET_VAULT_BYTES) return PET_VAULT_INVALID;
  return access_slot(WRITE_SLOT, owner, slot, value, NULL, size);
}

int pet_component_vault_read(const char *owner, int slot, void *value, size_t capacity) {
  if (!value || !capacity) return PET_VAULT_INVALID;
  return access_slot(READ_SLOT, owner, slot, NULL, value, capacity);
}

int pet_component_vault_erase(const char *owner, int slot) {
  return access_slot(ERASE_SLOT, owner, slot, NULL, NULL, 0);
}

bool pet_component_vault_forget(const char *owner) {
  for (int slot = 0; slot < PET_VAULT_SLOTS; ++slot) {
    if (pet_component_vault_erase(owner, slot) != 0) return false;
  }
  return true;
}
