#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#define PET_VOICE_BARS 10
#define PET_VOICE_CAPTURE_BYTES 64
#define PET_VOICE_TEXT_BYTES 385
#define PET_VOICE_METER_INTERVAL_MS 80

typedef enum {
  PET_VOICE_IDLE, PET_VOICE_LISTENING, PET_VOICE_PARTIAL, PET_VOICE_FINALIZING,
  PET_VOICE_DRAFT, PET_VOICE_SUBMITTING, PET_VOICE_SUBMITTED,
  PET_VOICE_QUEUED, PET_VOICE_ERROR, PET_VOICE_UNKNOWN, PET_VOICE_CANCELLED,
  /* Local display results only. None of them can arm a short-press confirmation. */
  PET_VOICE_DRAFT_INSERTED, PET_VOICE_DRAFT_RETAINED, PET_VOICE_DRAFT_POSTED, PET_VOICE_DRAFT_UNCONFIRMED
} pet_voice_phase_t;

typedef struct {
  uint32_t token;
  char capture_id[PET_VOICE_CAPTURE_BYTES];
  uint8_t bars[PET_VOICE_BARS];
  bool ended;
  bool failed;
} pet_voice_meter_t;

typedef struct {
  uint32_t sequence;
  uint32_t token;
  char capture_id[PET_VOICE_CAPTURE_BYTES];
  char text[PET_VOICE_TEXT_BYTES];
  uint8_t bars[PET_VOICE_BARS];
  uint32_t revision;
  uint64_t started_ms;
  uint64_t since_ms;
  uint64_t presented_ms;
  uint64_t released_ms;
  uint64_t pending_press_ms;
  unsigned int release_epoch;
  pet_voice_phase_t phase;
  bool ended;
  bool inserted;
  bool confirmed;
  bool blocks_unscoped_confirm;
} pet_voice_feedback_t;

void pet_voice_feedback_clear(pet_voice_feedback_t *view);
uint32_t pet_voice_feedback_begin(pet_voice_feedback_t *view, uint64_t now);
/* Only the input owner supplies a physical SW1 hold end and the subsequent
 * short press. The release and the original click share a binding epoch. */
void pet_voice_feedback_release(pet_voice_feedback_t *view, uint64_t release_ms, unsigned int epoch);
bool pet_voice_feedback_latch(pet_voice_feedback_t *view, uint64_t press_ms, uint64_t now, unsigned int epoch);
bool pet_voice_feedback_pending_ready(const pet_voice_feedback_t *view, uint64_t now);
uint8_t pet_voice_pcm_level(const uint8_t *pcm, size_t bytes);
bool pet_voice_feedback_sync(pet_voice_feedback_t *view, const pet_voice_meter_t *meter, uint64_t now);
bool pet_voice_feedback_update_outcome(pet_voice_feedback_t *view, uint32_t token, const char *capture,
    uint32_t revision, const char *phase, const char *text, bool inserted, const char *outcome, uint64_t now);
static inline bool pet_voice_feedback_update(pet_voice_feedback_t *view, uint32_t token, const char *capture,
    uint32_t revision, const char *phase, const char *text, bool inserted, uint64_t now) {
  return pet_voice_feedback_update_outcome(view, token, capture, revision, phase, text, inserted, NULL, now);
}
bool pet_voice_feedback_can_confirm(const pet_voice_feedback_t *view, uint64_t press_ms, uint64_t now);
void pet_voice_feedback_confirmed(pet_voice_feedback_t *view, uint64_t now);
