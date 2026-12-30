/* Included once by pet_p4_protocol.c. The paired panel calls the same codec. */
#include "pet_p4_boot_target_wire.h"
#include "pet_p4_boot_target.h"
#include <string.h>

/* Same alphabet and capacity as safe_widget_id(). Only an explicit empty
 * string requests the pet, never a missing or malformed componentId. */
static bool boot_target_id_valid(const char *id) {
  if (!id) return false;
  if (!id[0]) return true;
  if (id[0] < 'a' || id[0] > 'z' || strlen(id) >= PET_P4_MINIAPP_WIDGET_ID_MAX) return false;
  return id[strspn(id, "abcdefghijklmnopqrstuvwxyz0123456789_-")] == '\0';
}

void pet_boot_target_add_capabilities(cJSON *caps) {
  char id[PET_P4_MINIAPP_WIDGET_ID_MAX] = {0};
  pet_boot_target_get(id, sizeof(id));
  if (!boot_target_id_valid(id)) return;
  cJSON *value = cJSON_AddObjectToObject(caps, "bootTargetValue");
  if (value && (!cJSON_AddStringToObject(value, "componentId", id) ||
                !cJSON_AddStringToObject(caps, "bootTarget", "p4-boot-target-v1")))
    cJSON_DeleteItemFromObjectCaseSensitive(caps, "bootTargetValue");
}

cJSON *pet_boot_target_reply(const cJSON *request, const char *board, const char *boot,
                             bool usb, bool writable) {
  const cJSON *rid = cJSON_GetObjectItemCaseSensitive(request, "requestId");
  const cJSON *target = cJSON_GetObjectItemCaseSensitive(request, "componentId");
  const bool has_id = cJSON_IsString(rid) && rid->valuestring[0] && strlen(rid->valuestring) <= 64;
  cJSON *reply = cJSON_CreateObject();
  if (!reply || !cJSON_AddStringToObject(reply, "boardDeviceId", board) ||
      !cJSON_AddStringToObject(reply, "bootId", boot) ||
      (usb && (!cJSON_AddStringToObject(reply, "requestTopic", PET_BOOT_TARGET_TOPIC) ||
               (has_id && !cJSON_AddStringToObject(reply, "requestId", rid->valuestring))))) {
    cJSON_Delete(reply);
    return NULL;
  }
  const char *code = "invalid_boot_target";
  const char *error = "invalid boot target";
  if (cJSON_IsObject(request) && cJSON_GetArraySize(request) == (usb ? 2 : 1) &&
      (!usb || has_id) && cJSON_IsString(target) && boot_target_id_valid(target->valuestring)) {
    code = "device_busy";
    error = "device busy; boot target was not changed";
    if (writable && board[0] && strlen(boot) == 16) {
      /* Reserve every field before asking the catalog to validate and persist. */
      if (!cJSON_AddStringToObject(reply, "componentId", target->valuestring) ||
          !cJSON_AddBoolToObject(reply, "ok", true) ||
          !cJSON_AddBoolToObject(reply, "persisted", true)) {
        cJSON_Delete(reply);
        return NULL;
      }
      if (pet_boot_target_save(target->valuestring)) return reply;
      cJSON_DeleteItemFromObjectCaseSensitive(reply, "componentId");
      cJSON_DeleteItemFromObjectCaseSensitive(reply, "ok");
      cJSON_DeleteItemFromObjectCaseSensitive(reply, "persisted");
      code = "boot_target_rejected";
      error = "component unavailable or boot target could not be saved";
    }
  }
  cJSON_AddBoolToObject(reply, "ok", false);
  cJSON_AddBoolToObject(reply, "persisted", false);
  cJSON_AddStringToObject(reply, "code", code);
  cJSON_AddStringToObject(reply, usb ? "error" : "message", error);
  return reply;
}
