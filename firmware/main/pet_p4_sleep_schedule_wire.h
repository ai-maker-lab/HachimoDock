#pragma once

#include "cJSON.h"
#include <stdbool.h>

#define PET_SLEEP_SCHEDULE_TOPIC "system/sleep-schedule"

/* Preserve the first failed predicate in the serialized settings lane. */
typedef enum {
  PET_SETTING_READY, PET_SETTING_TRANSPORT, PET_SETTING_IDENTITY, PET_SETTING_STORAGE,
  PET_SETTING_CHECKPOINT, PET_SETTING_REBOOT, PET_SETTING_OTA, PET_SETTING_APPROVAL,
  PET_SETTING_ASSET_TRANSFER, PET_SETTING_APPEARANCE, PET_SETTING_APPEARANCE_LOCKED,
  PET_SETTING_RECORDING, PET_SETTING_CONVERSATION, PET_SETTING_PLAYBACK, PET_SETTING_MUSIC,
  PET_SETTING_AUDIO_BUSY
} pet_setting_gate_t;

pet_setting_gate_t pet_setting_asset_gate(bool transfer);
pet_setting_gate_t pet_setting_audio_gate(void);
void pet_sleep_schedule_add_readiness(cJSON *runtime, const char *board, const char *boot,
                                      pet_setting_gate_t gate);

/* USB hello and authenticated Wi-Fi selector 3 use the same snapshot. */
void pet_sleep_schedule_add_capabilities(cJSON *capabilities);

/* Called in the serialized control lane. The transport owns the reply. */
cJSON *pet_sleep_schedule_reply(const cJSON *request, const char *board, const char *boot,
                                bool usb, pet_setting_gate_t gate);
