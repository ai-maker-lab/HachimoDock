#pragma once
#include "pet_p4_conversation.h"
#include <stdint.h>
#include <string.h>

/* RTC kind 7, rtcKey bit 2. Fixed fields match the USB conversation limits.
 * The socket and main task share the mailbox under a short critical section.
 * The main task applies its snapshot while holding only the state mutex.
 * The authenticated socket/boot owns the mailbox, never an arbitrary JSON id. */
enum { PET_LAN_HUD_KIND = 7, PET_LAN_HUD_BYTES = 644, PET_LAN_CAPTION_KIND = 9, PET_LAN_CAPTION_BYTES = 8 + 512 };
_Static_assert(PET_P4_SPEECH_MAX == PET_LAN_CAPTION_BYTES - 8, "RTC caption text width");
typedef struct {
  uint8_t body[PET_LAN_HUD_BYTES];
  uint8_t final[PET_LAN_HUD_BYTES];
  uint32_t turn;
  unsigned cue_head, cue_count;
  pet_p4_conversation_cue_t cues[PET_P4_CONVERSATION_CUES_MAX];
  bool live, bound, dirty, final_pending, terminal;
} pet_lan_hud_t;

/* RTC worker and state task serialize these operations under rtc_hud_mux.
 * Reset before changing DAC ownership, so a new byte clock cannot release old text. */
static inline void pet_lan_hud_turn(pet_lan_hud_t *h, uint32_t turn) {
  h->turn = turn;
  h->cue_head = h->cue_count = 0;
}

static inline bool pet_lan_hud_cue(pet_lan_hud_t *h, uint32_t turn, uint32_t offset,
                                   const char *text) {
  const char *end = memchr(text, 0, PET_P4_SPEECH_MAX);
  if (!h->live || !h->bound || !turn || h->turn != turn || (offset & 1) ||
      !end || end == text || h->cue_count == PET_P4_CONVERSATION_CUES_MAX) return false;
  unsigned slot = (h->cue_head + h->cue_count) % PET_P4_CONVERSATION_CUES_MAX;
  if (h->cue_count && offset < h->cues[(slot + PET_P4_CONVERSATION_CUES_MAX - 1)
                                      % PET_P4_CONVERSATION_CUES_MAX].offset_bytes) return false;
  h->cues[slot].offset_bytes = offset;
  memcpy(h->cues[slot].text, text, (size_t)(end - text) + 1);
  ++h->cue_count;
  return true;
}

static inline void pet_lan_hud_begin(pet_lan_hud_t *h) {
  pet_lan_hud_turn(h, 0);
  h->live = true;
  h->bound = h->dirty = h->final_pending = h->terminal = false;
}

static inline bool pet_lan_hud_offer(pet_lan_hud_t *h, const uint8_t *body) {
  if (!h->live || body[0] > 5 || body[1] > 3 || body[2] || body[3]
      || !body[4] || !memchr(body + 4, 0, 64) || !memchr(body + 68, 0, 64)
      || !memchr(body + 132, 0, 512)
      || (!h->bound && body[0] != 0)
      || (h->bound && strcmp((const char *)h->body + 4, (const char *)body + 4))) return false;
  /* Passive preparation heartbeats must not reset caption timing/history. */
  if (!h->bound || memcmp(h->body, body, PET_LAN_HUD_BYTES)) {
    /* Never block the audio socket on a stalled renderer. Keep the newest
     * final caption separately when later progress replaces it. At overload
     * this retains at most two finals (saved + latest), not an unbounded FIFO. */
    if (h->dirty && (h->body[1] & 2)) {
      memcpy(h->final, h->body, PET_LAN_HUD_BYTES);
      h->final_pending = true;
    }
    if (body[0] >= 4) pet_lan_hud_turn(h, 0);
    memcpy(h->body, body, PET_LAN_HUD_BYTES);
    h->dirty = true;
  }
  h->bound = true;
  return true;
}

static inline void pet_lan_hud_end(pet_lan_hud_t *h) {
  pet_lan_hud_turn(h, 0);
  h->live = h->dirty = h->final_pending = h->terminal = false;
}

/* Only an authenticated, still-owned Close may preserve its terminal HUD.
 * Transport failure/revocation uses end instead, discarding pending updates. */
static inline void pet_lan_hud_close(pet_lan_hud_t *h) {
  if (h->bound && h->body[0] >= 4) {
    h->live = false;
    h->terminal = true;
  } else pet_lan_hud_end(h);
}

static inline bool pet_lan_hud_update(pet_p4_runtime_state_t *s, const uint8_t *body, uint64_t now) {
  static const char *const phases[] = {
    "preparing", "listening", "thinking", "speaking", "ended", "error"
  };
  return pet_p4_conversation_update(s, (const char *)body + 4, phases[body[0]],
      (const char *)body + 68, (const char *)body + 132, body[1] & 1, body[1] & 2, now);
}

/* Owned by the main state task. No multi-kilobyte snapshots on its stack. */
typedef struct {
  uint8_t body[PET_LAN_HUD_BYTES], final[PET_LAN_HUD_BYTES];
  char displayed[64], cue_text[PET_P4_CONVERSATION_CUES_MAX][PET_P4_SPEECH_MAX];
  unsigned cue_count;
  bool bound, dirty, final_pending, keepalive;
} pet_lan_hud_batch_t;

/* Drain pending events in one mailbox transaction. Reading the DAC counter
 * while this transaction owns the turn prevents a changed turn using its clock. */
static inline void pet_lan_hud_take(pet_lan_hud_t *h, pet_lan_hud_batch_t *batch,
                                    const pet_p4_runtime_state_t *s, unsigned played, bool revoke) {
  if (revoke) pet_lan_hud_end(h);
  batch->bound = (h->live || h->terminal) && h->bound;
  batch->dirty = batch->bound && h->dirty;
  batch->cue_count = 0;
  if (batch->dirty) {
    memcpy(batch->body, h->body, sizeof(batch->body));
    batch->final_pending = h->final_pending;
    if (h->final_pending) memcpy(batch->final, h->final, sizeof(batch->final));
    h->dirty = h->final_pending = false;
    /* A successful end retires the mailbox before the socket can offer more
     * frames. A different USB conversation retains ownership. */
    if (h->body[0] == 4 && (!s->conversation_id[0] ||
        !strcmp(s->conversation_id, (const char *)h->body + 4) ||
        !strcmp(s->conversation_id, batch->displayed))) pet_lan_hud_end(h);
  }
  batch->keepalive = h->live || h->terminal;
  if (!h->live || !h->cue_count || (!batch->dirty &&
      strcmp(s->conversation_id, (const char *)h->body + 4))) return;
  while (h->cue_count && played > h->cues[h->cue_head].offset_bytes) {
    const char *text = h->cues[h->cue_head].text;
    memcpy(batch->cue_text[batch->cue_count++], text, strlen(text) + 1);
    h->cue_head = (h->cue_head + 1) % PET_P4_CONVERSATION_CUES_MAX;
    --h->cue_count;
  }
}

static inline void pet_lan_hud_apply(pet_lan_hud_batch_t *batch, pet_p4_runtime_state_t *s, uint64_t now) {
  if (!batch->bound) {
    if (batch->displayed[0] && !strcmp(s->conversation_id, batch->displayed))
      pet_p4_conversation_clear(s);
    batch->displayed[0] = 0;
  } else if (batch->dirty) {
    const char *id = (const char *)batch->body + 4;
    if (batch->displayed[0] && strcmp(batch->displayed, id)) {
      if (!strcmp(s->conversation_id, batch->displayed)) pet_p4_conversation_clear(s);
      batch->displayed[0] = 0;
    }
    if (batch->body[0] != 4 && (!pet_p4_conversation_active(s) || strcmp(s->conversation_id, id)))
      pet_p4_conversation_update(s, id, "preparing", (const char *)batch->body + 68, "", false, false, now);
    if (batch->body[0] != 4 && batch->final_pending) pet_lan_hud_update(s, batch->final, now);
    if (pet_lan_hud_update(s, batch->body, now)) memcpy(batch->displayed, id, sizeof(batch->displayed));
  }
  /* A live paired LAN owner refreshes the generic host clock, never the USB clock. */
  if (batch->keepalive && batch->displayed[0] && !strcmp(s->conversation_id, batch->displayed))
    s->host_last_seen_ms = now;
  for (unsigned i = 0; i < batch->cue_count; ++i)
    pet_p4_conversation_update(s, batch->displayed, "speaking", "", batch->cue_text[i], false, true, now);
}
