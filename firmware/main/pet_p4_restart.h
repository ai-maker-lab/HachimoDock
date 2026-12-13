#pragma once
#include <stdbool.h>
#include <stdint.h>

/* OTA commits wait off the state lane. Diagnostics only polls from main. */
bool pet_restart_prepare_ota(void);
void pet_restart_cancel_ota(void);
bool pet_restart_frozen(void);
bool pet_restart_failed(void);
typedef enum { PET_RESTART_WAIT, PET_RESTART_READY, PET_RESTART_ERROR } pet_restart_result_t;
pet_restart_result_t pet_restart_diagnostic_poll(void);
