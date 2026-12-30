#pragma once
#include "cJSON.h"
#include "hachi_runtime.h"

#include <stdbool.h>
#include <stdint.h>
#include <stddef.h>
#include "pet_p4_touch_core.h"
#include "pet_p4_keyboard_view.h"

unsigned pet_p4_wasm_package(void *bytes, size_t capacity, size_t *size,
                            unsigned expected, char id[48], bool *radio);
/* A nonzero result belongs to this exact active component runtime revision. */
uint32_t pet_p4_wasm_speech_generation(unsigned revision);
bool pet_p4_wasm_network_policy(unsigned revision, cJSON **policy);

bool pet_p4_wasm_forget_save(const char *id);
bool pet_p4_wasm_validate_install(const char *id, const uint8_t *module, size_t size,
                                  bool radio, char *error, size_t error_size);
void pet_p4_wasm_trial_diagnostics(cJSON *parent);
void pet_p4_wasm_reserve_worker(void);
void pet_p4_wasm_checkpoint_request(uint32_t serial);
void pet_p4_wasm_checkpoint_release(uint32_t serial);
bool pet_p4_wasm_hold_guests(void);
bool pet_p4_wasm_checkpoint_ready(uint32_t serial);
void pet_p4_wasm_trial_tick(bool visible);
cJSON *pet_p4_wasm_desktop_input(const cJSON *payload);
bool pet_p4_wasm_keyboard_view_active(unsigned revision, bool frame_tracks);
void pet_p4_wasm_keyboard_view_draw(unsigned revision, bool frame_tracks, uint16_t *panel,
                                    const uint8_t *(*glyph)(char));
bool pet_p4_wasm_trial_pointer_active(void);
bool pet_p4_wasm_trial_pointer(const pet_p4_pointer_event_t *event);
unsigned pet_p4_wasm_action_key(const char *action, bool media);
bool pet_p4_wasm_trial_action(const char *action, bool *accepted);
typedef enum {
  PET_WASM_DRAW_NONE,
  PET_WASM_DRAW_PENDING,
  PET_WASM_DRAW_READY,
  PET_WASM_DRAW_FAILED
} pet_wasm_draw_state_t;
pet_wasm_draw_state_t pet_p4_wasm_trial_draw(
    const char *id, unsigned revision, uint16_t *frame, void (*draw_text)(const hachi_text_t *),
    void (*copy_frame)(void *, const void *, size_t), bool *frame_tracks);
void pet_p4_wasm_trial_tone(int hz, int ms, int volume);

/* Queried and updated on the protocol thread. */
bool pet_p4_weather_requested(uint64_t now_ms);
void pet_p4_weather_update(const cJSON *value, uint64_t now_ms);
bool pet_p4_wasm_uv_requested(uint64_t now_ms);
void pet_p4_wasm_uv_update(const cJSON *value);
