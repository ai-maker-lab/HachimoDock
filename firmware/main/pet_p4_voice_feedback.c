#include "pet_p4_voice_feedback.h"

#include <string.h>

#define PET_VOICE_DRAFT_MS 12000
#define PET_VOICE_PROCESSING_MS 20000
#define PET_VOICE_RESULT_MS 3500

void pet_voice_feedback_clear(pet_voice_feedback_t *view) {
  uint32_t sequence = view->sequence;
  const bool blocks_unscoped_confirm = view->blocks_unscoped_confirm;
  memset(view, 0, sizeof(*view));
  view->sequence = sequence;
  view->blocks_unscoped_confirm = blocks_unscoped_confirm;
}

uint32_t pet_voice_feedback_begin(pet_voice_feedback_t *view, uint64_t now) {
  pet_voice_feedback_clear(view);
  if (++view->sequence == 0) ++view->sequence;
  view->token = view->sequence;
  view->blocks_unscoped_confirm = true;
  view->phase = PET_VOICE_LISTENING;
  view->started_ms = now;
  view->since_ms = now;
  return view->token;
}

/* Read a subset of the existing little-endian PCM without mutating the frame. */
uint8_t pet_voice_pcm_level(const uint8_t *pcm, size_t bytes) {
  unsigned sum = 0, samples = 0;
  for (size_t i = 0; i + 1 < bytes; i += 8) {
    int sample = pcm[i] | (pcm[i + 1] << 8);
    if (sample >= 32768) sample -= 65536;
    sum += sample < 0 ? -sample : sample;
    ++samples;
  }
  unsigned level = samples ? sum / samples / 24 : 0;
  return level > 100 ? 100 : level;
}

static bool expired(const pet_voice_feedback_t *view, uint64_t now) {
  uint64_t since = view->phase == PET_VOICE_DRAFT && view->presented_ms
    ? view->presented_ms : view->since_ms;
  /* The main loop can sample now before waiting for the protocol state lock. */
  if (now < since) return false;
  uint64_t elapsed = now - since;
  if (view->phase >= PET_VOICE_SUBMITTED) return elapsed >= PET_VOICE_RESULT_MS;
  if (view->phase == PET_VOICE_DRAFT) return elapsed >= PET_VOICE_DRAFT_MS;
  if (view->phase >= PET_VOICE_FINALIZING || !view->capture_id[0])
    return elapsed >= PET_VOICE_PROCESSING_MS;
  return false;
}

void pet_voice_feedback_release(pet_voice_feedback_t *view, uint64_t release_ms, unsigned int epoch) {
  /* A partial transcript may advance since_ms while hold_end is queued. */
  if (!view->token || !release_ms || view->released_ms || view->confirmed
      || view->phase < PET_VOICE_LISTENING || view->phase > PET_VOICE_FINALIZING
      || release_ms < view->started_ms || expired(view, release_ms)) return;
  view->released_ms = release_ms;
  view->release_epoch = epoch;
  view->phase = PET_VOICE_FINALIZING;
  view->since_ms = release_ms;
  /* The meter still owns ended, capture identity and capture failure. */
}

bool pet_voice_feedback_latch(pet_voice_feedback_t *view, uint64_t press_ms, uint64_t now,
                              unsigned int epoch) {
  if (!view->token || view->confirmed || view->pending_press_ms || !view->released_ms
      || epoch != view->release_epoch || press_ms <= view->released_ms || press_ms > now
      || (view->phase != PET_VOICE_FINALIZING && view->phase != PET_VOICE_DRAFT)
      || expired(view, now)) return false;
  /* The intention shares this round's lifetime. Do not lose it while the
   * final transcript is pending or the outgoing decision queue is full. */
  view->pending_press_ms = press_ms;
  return true;
}

bool pet_voice_feedback_pending_ready(const pet_voice_feedback_t *view, uint64_t now) {
  return view->phase == PET_VOICE_DRAFT && !view->confirmed && view->ended && view->token
    && view->capture_id[0] && view->text[0] && view->presented_ms && view->presented_ms <= now
    && view->released_ms && view->pending_press_ms > view->released_ms
    && view->pending_press_ms <= now && !expired(view, now);
}

bool pet_voice_feedback_sync(pet_voice_feedback_t *view, const pet_voice_meter_t *meter, uint64_t now) {
  if (!view->token) return false;
  if (expired(view, now)) {
    pet_voice_feedback_clear(view);
    return false;
  }
  if (view->token != meter->token) return false;
  if (meter->failed && view->phase < PET_VOICE_SUBMITTING) {
    view->pending_press_ms = 0;
    view->ended = true;
    view->phase = PET_VOICE_ERROR;
    view->since_ms = now;
    return true;
  }
  if (!meter->capture_id[0] || !memchr(meter->capture_id, 0, sizeof(meter->capture_id))
      || (view->capture_id[0] && strcmp(view->capture_id, meter->capture_id)))
    return false;
  memcpy(view->capture_id, meter->capture_id, sizeof(view->capture_id));
  memcpy(view->bars, meter->bars, sizeof(view->bars));
  if (view->ended || !meter->ended) return false;
  view->ended = true;
  if (view->phase < PET_VOICE_FINALIZING) {
    view->phase = PET_VOICE_FINALIZING;
    view->since_ms = now;
  }
  return true;
}

static pet_voice_phase_t parse_phase(const char *phase) {
  static const char *const names[] = {
    "", "listening", "partial", "finalizing", "draft_ready", "submitting",
    "submitted", "queued", "error", "submit_unknown", "cancelled"
  };
  for (unsigned i = PET_VOICE_LISTENING; i <= PET_VOICE_CANCELLED; ++i)
    if (!strcmp(phase, names[i])) return (pet_voice_phase_t)i;
  return PET_VOICE_IDLE;
}

/* The wire retains a non-confirmable result understood by old firmware.
 * Never classify user transcripts or infer success from the insertion bit
 * alone. 0.1.366 used four exact, fixed notices on the cancelled path. */
static pet_voice_phase_t draft_result(pet_voice_phase_t phase, const char *outcome,
    const char *text, bool inserted) {
  if (phase == PET_VOICE_CANCELLED && !outcome) {
    if (!strcmp(text, "已写入草稿，未发送")) outcome = "inserted";
    else if (!strcmp(text, "已尝试粘贴，请查看电脑")) outcome = "posted";
    else if (!strcmp(text, "草稿已保留，未发送")) outcome = "retained";
    else if (!strcmp(text, "未发送，请核对电脑草稿")) outcome = "unconfirmed";
    else return phase;
  } else if (phase != PET_VOICE_UNKNOWN || !outcome) {
    return phase;
  }
  if (!strcmp(outcome, "inserted")) return inserted ? PET_VOICE_DRAFT_INSERTED : PET_VOICE_DRAFT_UNCONFIRMED;
  if (!strcmp(outcome, "retained")) return inserted ? PET_VOICE_DRAFT_RETAINED : PET_VOICE_DRAFT_UNCONFIRMED;
  if (!strcmp(outcome, "posted")) return PET_VOICE_DRAFT_POSTED;
  if (!strcmp(outcome, "unconfirmed")) return PET_VOICE_DRAFT_UNCONFIRMED;
  return phase;
}

bool pet_voice_feedback_update_outcome(pet_voice_feedback_t *view, uint32_t token, const char *capture,
    uint32_t revision, const char *phase, const char *text, bool inserted, const char *outcome, uint64_t now) {
  pet_voice_phase_t next = parse_phase(phase);
  size_t bytes = strlen(text);
  if (!token || view->token != token || !view->capture_id[0] || strcmp(view->capture_id, capture)
      || expired(view, now) || next == PET_VOICE_IDLE || next < view->phase
      || view->phase >= PET_VOICE_SUBMITTED || revision < view->revision
      || bytes >= sizeof(view->text) || (next == PET_VOICE_DRAFT && (!view->ended || !bytes))
      || ((next == PET_VOICE_SUBMITTING || next == PET_VOICE_SUBMITTED || next == PET_VOICE_QUEUED)
        && view->phase != PET_VOICE_SUBMITTING)) return false;
  /* A real submit receipt (including an unknown one) must stay a submit receipt. */
  if (!view->confirmed) next = draft_result(next, outcome, text, inserted);
  if (view->phase != next) view->since_ms = now;
  view->phase = next;
  view->revision = revision;
  view->inserted = inserted;
  if (next >= PET_VOICE_SUBMITTING) view->pending_press_ms = 0;
  if (next == PET_VOICE_SUBMITTED) view->blocks_unscoped_confirm = false;
  memcpy(view->text, text, bytes + 1);
  return true;
}

bool pet_voice_feedback_can_confirm(const pet_voice_feedback_t *view, uint64_t press_ms, uint64_t now) {
  return view->phase == PET_VOICE_DRAFT && view->ended && view->token
    && view->capture_id[0] && view->presented_ms && press_ms > view->presented_ms
    && press_ms <= now && !expired(view, now);
}

void pet_voice_feedback_confirmed(pet_voice_feedback_t *view, uint64_t now) {
  view->pending_press_ms = 0;
  view->confirmed = true;
  view->phase = PET_VOICE_SUBMITTING;
  view->since_ms = now;
}
