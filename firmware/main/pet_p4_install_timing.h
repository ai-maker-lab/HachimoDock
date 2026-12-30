#pragma once
#if PET_P4_INSTALL_TIMING
#include "cJSON.h"
#include <stdbool.h>
typedef enum {
  INSTALL_PREPARE, INSTALL_CONFIG, INSTALL_CENTER, INSTALL_SPRITES,
  INSTALL_WASM, INSTALL_MEDIA, INSTALL_SPEECH, INSTALL_READBACK,
  INSTALL_ACTIVATE, INSTALL_CATALOG, INSTALL_PUBLISH, INSTALL_PHASES
} pet_install_phase_t;
typedef struct { bool active, ok; } pet_install_scope_t;
pet_install_scope_t pet_install_begin(void);
void pet_install_end(pet_install_scope_t *scope);
void pet_install_mark(pet_install_phase_t phase);
void pet_install_diagnostics(cJSON *payload);
#endif
