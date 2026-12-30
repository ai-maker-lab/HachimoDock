#include "pet_p4_boot_target.h"
#include "pet_p4_miniapp.h"
#include "esp_system.h"
#include "freertos/FreeRTOS.h"
#include "nvs.h"
#include <string.h>

#define BOOT_NS "pet_boot"
#define BOOT_KEY "component_v1"

static char target[PET_P4_MINIAPP_WIDGET_ID_MAX];
static portMUX_TYPE target_lock = portMUX_INITIALIZER_UNLOCKED;

/* HELLO can run outside the model lock. No NVS or catalog work inside the
 * critical section. All writes use the serialized device command lane. */
void pet_boot_target_get(char *out, size_t capacity) {
  if (!out || !capacity) return;
  portENTER_CRITICAL(&target_lock);
  size_t n = strlen(target) + 1;
  if (n <= capacity) memcpy(out, target, n);
  else out[0] = 0;
  portEXIT_CRITICAL(&target_lock);
}

static void publish(const char *id) {
  portENTER_CRITICAL(&target_lock);
  memcpy(target, id, strlen(id) + 1);
  portEXIT_CRITICAL(&target_lock);
}

bool pet_boot_target_load(void) {
  nvs_handle_t nvs;
  char id[sizeof(target)] = {0};
  if (nvs_open(BOOT_NS, NVS_READONLY, &nvs) == ESP_OK) {
    size_t size = sizeof(id);
    esp_err_t result = nvs_get_str(nvs, BOOT_KEY, id, &size);
    nvs_close(nvs);
    if (result != ESP_OK || !size || size > sizeof(id) || id[size-1] ||
        strlen(id) + 1 != size || (id[0] && (id[0] < 'a' || id[0] > 'z' ||
          id[strspn(id, "abcdefghijklmnopqrstuvwxyz0123456789_-")]))) id[0] = 0;
  }
  publish(id);
  /* Permit recovery from a failing component without immediately reopening
   * it. Keep the user's choice for normal resets and scheduled wakes. */
  esp_reset_reason_t reason = esp_reset_reason();
  return id[0] && reason != ESP_RST_PANIC && reason != ESP_RST_INT_WDT &&
    reason != ESP_RST_TASK_WDT && reason != ESP_RST_WDT;
}

static bool store(const char *id) {
  char previous[sizeof(target)];
  pet_boot_target_get(previous, sizeof(previous));
  if (!strcmp(previous, id)) return true;
  nvs_handle_t nvs;
  if (nvs_open(BOOT_NS, NVS_READWRITE, &nvs) != ESP_OK) return false;
  esp_err_t result = nvs_set_str(nvs, BOOT_KEY, id);
  if (result == ESP_OK) result = nvs_commit(nvs);
  nvs_close(nvs);
  if (result != ESP_OK) return false;
  publish(id);
  return true;
}

bool pet_boot_target_save(const char *component_id) {
  if (!component_id || strlen(component_id) >= sizeof(target) || pet_p4_miniapp_storage_busy()) return false;
  if (*component_id && !pet_p4_miniapp_boot_component(component_id, false)) return false;
  return store(component_id);
}

bool pet_boot_target_open(void) {
  char id[sizeof(target)];
  pet_boot_target_get(id, sizeof(id));
  return id[0] && pet_p4_miniapp_boot_component(id, true);
}

bool pet_boot_target_removed(const char *component_id) {
  char id[sizeof(target)];
  pet_boot_target_get(id, sizeof(id));
  return !id[0] || strcmp(id, component_id) || store("");
}
