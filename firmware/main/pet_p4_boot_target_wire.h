#pragma once

#include "cJSON.h"
#include <stdbool.h>

#define PET_BOOT_TARGET_TOPIC "system/boot-target"

void pet_boot_target_add_capabilities(cJSON *capabilities);

/* The caller owns the state lane, verifies the route and frees the reply. */
cJSON *pet_boot_target_reply(const cJSON *request, const char *board, const char *boot,
                             bool usb, bool writable);
