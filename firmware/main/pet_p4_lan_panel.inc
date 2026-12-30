/* Fixed operations for the authenticated desktop panel. These run on the
 * existing protocol owner and never dispatch an arbitrary protocol topic. */
#include "pet_p4_audio.h"
#include "pet_p4_audio_volume.h"
#include "pet_p4_input.h"
#include "pet_p4_lan_bubble.inc"
#ifdef ESP_PLATFORM
static pet_font_route_t lan_panel_font_route(void);
#endif

__attribute__((optimize("Oz"), noinline))
static bool lan_panel_valid_input(const cJSON *request) {
  const cJSON *bindings = cJSON_GetObjectItemCaseSensitive(request, "bindings");
  const int count = cJSON_GetArraySize(bindings);
  if (!cJSON_IsObject(request) || cJSON_GetArraySize(request) != 1 || !cJSON_IsArray(bindings)
      || count < 1 || count > PET_P4_INPUT_MAX_BINDINGS) return false;
  const cJSON *row;
  cJSON_ArrayForEach(row, bindings) {
    const cJSON *event = cJSON_GetObjectItemCaseSensitive(row, "event");
    const cJSON *action = cJSON_GetObjectItemCaseSensitive(row, "action");
    const cJSON *value = cJSON_GetObjectItemCaseSensitive(row, "value");
    if (!cJSON_IsObject(row) || !cJSON_IsString(event) || !event->valuestring[0]
        || !cJSON_IsString(action) || !action->valuestring[0] || (value && !cJSON_IsString(value))
        || cJSON_GetArraySize(row) != (value ? 3 : 2)) return false;
    for (const cJSON *previous = bindings->child; previous != row; previous = previous->next) {
      const cJSON *prior_event = cJSON_GetObjectItemCaseSensitive(previous, "event");
      if (!strcmp(event->valuestring, prior_event->valuestring)) return false;
    }
  }
  return true;
}

__attribute__((optimize("Oz"), noinline))
static bool lan_panel_remove_valid(const cJSON *request) {
  const cJSON *id = cJSON_GetObjectItemCaseSensitive(request, "componentId");
  return cJSON_IsObject(request) && cJSON_GetArraySize(request) == 2
    && cJSON_IsString(id) && id->valuestring[0]
    && strlen(id->valuestring) < PET_P4_MINIAPP_WIDGET_ID_MAX
    && cJSON_IsBool(cJSON_GetObjectItemCaseSensitive(request, "preserveSave"));
}

__attribute__((optimize("Oz"), noinline))
static cJSON *lan_panel_run(unsigned action, const cJSON *request, pet_p4_runtime_state_t *state, pet_setting_gate_t gate, bool audio_idle) {
  const char *error = NULL;
  char storage_error[160] = {0};
  const bool admitted = gate == PET_SETTING_READY;
  const bool storage_admitted = admitted && audio_idle;
  if ((action == PET_LAN_PANEL_SLEEP_SCHEDULE || action == PET_LAN_PANEL_READ_DIAGNOSTICS)
      && admitted && !audio_idle) {
    /* An audio tail or a held mixer lock also denies LAN storage. The detail
     * can refine this rejection, never turn it back into an admission. */
    gate = pet_setting_audio_gate();
    if (gate == PET_SETTING_READY) gate = PET_SETTING_AUDIO_BUSY;
  }
  switch (action) {
#ifdef ESP_PLATFORM
    case PET_LAN_PANEL_TEST_MESSAGE: {
      uint32_t association = pet_device_wifi_association();
      uint64_t route = ((uint64_t)generation << 32) | association;
      return pet_p4_test_message(state, request, route, association && admitted);
    }
    case PET_LAN_PANEL_BUBBLE_FONT: {
      return pet_p4_font_delivery(request, lan_panel_font_route(), state->board_device_id,
          storage_admitted && !state->asset_transfer_active && !pet_p4_ota_active() && !pet_p4_audio_conversation_active());
    }
#endif
    case PET_LAN_PANEL_TEXT_PIXELS:
      return lan_bubble_run(request, state, admitted);
    case PET_LAN_PANEL_WRITE_INPUT:
      if (!storage_admitted) error = "device busy; input configuration was not written";
      else if (!pet_p4_input_handle_config(request, false, NULL, NULL)) error = "device rejected input configuration";
      else return pet_p4_input_config_state(NULL, state->board_device_id);
      break;
    case PET_LAN_PANEL_READ_INPUT:
      return pet_p4_input_config_state(NULL, state->board_device_id);
    case PET_LAN_PANEL_RESET_INPUT:
      if (!storage_admitted) error = "device busy; input configuration was not reset";
      else if (pet_p4_input_reset_config() != ESP_OK) error = "could not restore default input configuration";
      else return pet_p4_input_config_state(NULL, state->board_device_id);
      break;
    case PET_LAN_PANEL_ENABLE_MICROPHONE:
    case PET_LAN_PANEL_DISABLE_MICROPHONE: {
      const bool enable = action == PET_LAN_PANEL_ENABLE_MICROPHONE;
      if (!admitted) error = "device busy; microphone setting was not changed";
      else if (pet_p4_audio_wifi_ptt_enable(enable) != ESP_OK) error = "device microphone unavailable";
      else if (!enable) pet_p4_lan_voice_cancel();
      break;
    }
    case PET_LAN_PANEL_READ_VOLUME: {
      pet_audio_volume_status_t volume;
      if (pet_audio_volume_get(&volume) != ESP_OK || !volume.confirmed) {
        error = "could not read current audio output volume";
        break;
      }
      cJSON *reply = cJSON_CreateObject();
      if (reply) {
        cJSON_AddStringToObject(reply, "boardDeviceId", state->board_device_id);
        cJSON_AddBoolToObject(reply, "ok", true);
        cJSON_AddStringToObject(reply, "engine", PET_AUDIO_MASTER_VOLUME_ENGINE);
        cJSON_AddNumberToObject(reply, "volume", volume.volume);
        cJSON_AddBoolToObject(reply, "persisted", volume.persisted);
        cJSON_AddBoolToObject(reply, "savePending", volume.save_pending);
      }
      return reply;
    }
    case PET_LAN_PANEL_READ_DIAGNOSTICS: {
      cJSON *snapshot = pet_p4_diagnostics_lan_snapshot(state);
      pet_sleep_schedule_add_readiness(cJSON_GetObjectItemCaseSensitive(snapshot, "runtime"),
                                       state->board_device_id, pet_p4_boot_identity(), gate);
      return snapshot;
    }
    case PET_LAN_PANEL_RETURN_HOME:
      if (!admitted) error = "device busy; screen was not changed";
      else {
        snprintf(state->screen_page, sizeof(state->screen_page), "%s", "main");
        ++state->last_update_ms;
      }
      break;
    case PET_LAN_PANEL_SLEEP_SCHEDULE:
      return pet_sleep_schedule_reply(request, state->board_device_id,
                                      pet_p4_boot_identity(), false, gate);
    case PET_LAN_PANEL_BOOT_TARGET:
      return pet_boot_target_reply(request, state->board_device_id, pet_p4_boot_identity(),
                                   false, storage_admitted && pet_p4_miniapp_lan_install_idle());
    case PET_LAN_PANEL_BUBBLE_OPACITY: {
      const cJSON *op = cJSON_GetObjectItemCaseSensitive(request, "opacity");
      if (op) {
        if (!storage_admitted) {
          error = "device busy; bubble opacity was not changed";
          break;
        }
        if (!cJSON_IsNumber(op) || !isfinite(op->valuedouble)
            || op->valuedouble < PET_P4_BUBBLE_OPACITY_MIN
            || op->valuedouble > PET_P4_BUBBLE_OPACITY_MAX
            || op->valuedouble != (double)(int)op->valuedouble) {
          error = "bubble opacity must be an integer between 40 and 100";
          break;
        }
        if (!pet_p4_bubble_opacity_set(state, (uint8_t)(int)op->valuedouble)) {
          error = "could not persist bubble opacity";
          break;
        }
      }
      cJSON *reply = cJSON_CreateObject();
      if (reply) {
        cJSON_AddStringToObject(reply, "boardDeviceId", state->board_device_id);
        cJSON_AddBoolToObject(reply, "ok", true);
        cJSON_AddNumberToObject(reply, "opacity", pet_p4_bubble_opacity_get());
        cJSON_AddBoolToObject(reply, "persisted", true);
      }
      return reply;
    }
    case PET_LAN_PANEL_READ_COMPONENTS:
      return pet_p4_widget_inventory(state, "lan");
    case PET_LAN_PANEL_REMOVE_COMPONENT: {
      if (!storage_admitted) {
        error = "device busy; component was not removed";
        break;
      }
      const char *id = cJSON_GetObjectItemCaseSensitive(request, "componentId")->valuestring;
      const bool preserve = cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(request, "preserveSave"));
      const bool removed = preserve
        ? pet_p4_miniapp_remove_preserving_save(id, storage_error, sizeof(storage_error))
        : pet_p4_miniapp_remove(id, storage_error, sizeof(storage_error));
      if (!removed) error = storage_error[0] ? storage_error : "could not remove component";
      else {
        snprintf(state->screen_page, sizeof(state->screen_page), "%s", "main");
        ++state->last_update_ms;
      }
      break;
    }
    default:
      return NULL;
  }
  cJSON *reply = cJSON_CreateObject();
  if (reply) {
    cJSON_AddStringToObject(reply, "boardDeviceId", state->board_device_id);
    cJSON_AddBoolToObject(reply, "ok", !error);
    if (error) cJSON_AddStringToObject(reply, "message", error);
  }
  return reply;
}
