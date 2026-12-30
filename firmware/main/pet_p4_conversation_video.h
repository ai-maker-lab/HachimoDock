/* [Input] Monotonic device time, successful LCD frames and lifetime audio counters.
 * [Output] Current video cadence and a frozen snapshot of the most recent call.
 * [Pos] Main-task-only scheduling policy. No allocation or changes to audio.
 * [Sync] firmware/.folder.md, protocol.md and p4_conversation_budget_test.py.
 */
#pragma once
#include <stdbool.h>
#include <stdint.h>

typedef struct {
  uint32_t busy, late, underruns;
} pet_rtc_audio_load_t;

typedef struct {
  uint32_t started, sampled, last_frame, elapsed, frames, peak_gap, stalls, first_frame_ms;
  uint32_t limited_ms, last_pressure, late, underruns;
  pet_rtc_audio_load_t previous;
  uint8_t interval;
  bool active;
} pet_rtc_video_t;

static inline void pet_rtc_gap(pet_rtc_video_t *s, uint32_t now) {
  const uint32_t gap = now - s->last_frame;
  if (gap > s->peak_gap) s->peak_gap = gap;
  if (gap > 100) ++s->stalls;
}

static inline void pet_rtc_frame(pet_rtc_video_t *s, uint32_t now) {
  if (!s->active) return;
  if (!s->frames) s->first_frame_ms = now - s->started;
  pet_rtc_gap(s, now);
  s->last_frame = now;
  ++s->frames;
}

/* Every 200 ms, give DSP headroom before its 20 ms deadline. A single
 * late frame or playback underrun takes priority immediately at the poll.
 * Require a full quiet second before returning to the nominal cadence. */
static inline void pet_rtc_sample(pet_rtc_video_t *s, uint32_t now, bool ready,
                                  pet_rtc_audio_load_t load) {
  if (!s->active) {
    if (ready) *s = (pet_rtc_video_t){.started=now, .sampled=now, .last_frame=now,
                                     .previous=load, .interval=33, .active=true};
    return;
  }
  const uint32_t dt = now - s->sampled;
  const uint32_t late = load.late - s->previous.late;
  const uint32_t starved = load.underruns - s->previous.underruns;
  if (s->interval > 33) s->limited_ms += dt;
  if (late || starved || load.busy - s->previous.busy >= 3) {
    s->last_pressure = now;
    if (starved || late >= 2) s->interval = 66;
    else if (s->interval < 50) s->interval = 50;
  } else if (now - s->last_pressure >= 1000) {
    s->interval = 33;
  }
  s->late += late;
  s->underruns += starved;
  s->sampled = now;
  s->elapsed = now - s->started;
  s->previous = load;
  if (!ready) {
    pet_rtc_gap(s, now);
    s->active = false;
  }
}

#if PET_P4_CONVERSATION_VIDEO
pet_rtc_audio_load_t pet_p4_audio_video_load(void);
uint32_t pet_p4_renderer_conversation_tick(bool ready, uint32_t now);
pet_rtc_video_t pet_p4_renderer_conversation_snapshot(void);
#endif
