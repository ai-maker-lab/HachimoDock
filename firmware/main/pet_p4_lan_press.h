#pragma once
/* Volatile, one-desktop realtime key mailbox. Caller serializes all access. */
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#include <limits.h>

#define PET_LAN_PRESS_TTL 3000u
#define PET_LAN_PRESS_LEASE 6000u
#define PET_LAN_PRESS_CAPACITY 4u
typedef struct { uint32_t seq; uint64_t until; uint8_t context; bool stop; char session[64]; } pet_lan_press_event_t;
typedef struct {
  uint8_t owner[16];
  uint64_t lease, since, acknowledged_until;
  uint32_t sequence, acknowledged;
  unsigned count;
  pet_lan_press_event_t events[PET_LAN_PRESS_CAPACITY];
} pet_lan_press_t;

static inline void pet_lan_press_clear(pet_lan_press_t *q) {
  q->lease = q->since = q->acknowledged_until = 0; q->count = 0; q->acknowledged = 0;
  memset(q->owner, 0, sizeof(q->owner));
}
static inline void pet_lan_press_pop(pet_lan_press_t *q) {
  if (q->count) { --q->count; memmove(q->events, q->events + 1, q->count * sizeof(q->events[0])); }
}
static inline void pet_lan_press_refresh(pet_lan_press_t *q, uint64_t now, bool allowed) {
  if (!allowed || now >= q->lease) pet_lan_press_clear(q);
  while (q->count && now >= q->events[0].until) pet_lan_press_pop(q);
}
static inline bool pet_lan_press_push(pet_lan_press_t *q, uint64_t now, uint64_t pressed, uint8_t context) {
  pet_lan_press_refresh(q, now, true);
  if (!q->lease || pressed > now || now - pressed >= PET_LAN_PRESS_TTL || pressed < q->since || context > 2 || q->count == PET_LAN_PRESS_CAPACITY || q->sequence == UINT32_MAX) return false;
  q->events[q->count++] = (pet_lan_press_event_t){.seq=++q->sequence, .until=pressed + PET_LAN_PRESS_TTL, .context=context};
  return true;
}
/* The owner is opaque to v1 boards. A v2 desktop uses a reserved UUIDv8
 * owner tag instead of UUIDv4, retaining the same request and lease sizes. */
static inline bool pet_lan_press_v2(const uint8_t owner[16]) {
  return owner[6] == 0x82 && owner[7] == 0x4b;
}
static inline bool pet_lan_press_push_scoped(pet_lan_press_t *q, uint64_t now,
    uint64_t pressed, uint8_t context, const char *stop_session) {
  if (!pet_lan_press_push(q, now, pressed, context)) return false;
  if (stop_session) {
    pet_lan_press_event_t *event = &q->events[q->count - 1];
    event->stop = true;
    size_t len = strlen(stop_session);
    if (len < sizeof(event->session)) memcpy(event->session, stop_session, len);
  }
  return true;
}

static inline size_t pet_lan_press_reply(const pet_lan_press_t *q, uint64_t now, uint8_t reply[77]) {
  const pet_lan_press_event_t *event = q->count ? &q->events[0] : NULL;
  const uint32_t seq = event ? event->seq : 0;
  const uint16_t ttl = event ? (uint16_t)(event->until - now) : 0;
  reply[0] = 1;
  reply[1] = event ? event->context : 0;
  reply[2] = ttl >> 8; reply[3] = ttl;
  for (unsigned i = 0; i < 4; ++i) {
    reply[4+i] = seq >> (24 - 8*i);
    reply[8+i] = q->acknowledged >> (24 - 8*i);
  }
  if (!event) return 12;
  if (!pet_lan_press_v2(q->owner)) {
    /* Legacy clients may exit from any page, but can only start on page 0. */
    if (event->stop) reply[1] = 1;
    return 12;
  }
  reply[12] = event->stop ? 2 : 1;
  memcpy(reply + 13, event->session, sizeof(event->session));
  return 77;
}

/* Poll (ack=0) only peeks. Only this owner may ACK the exact live head. */
static inline bool pet_lan_press_poll(pet_lan_press_t *q, uint64_t now,
    const uint8_t owner[16], uint32_t ack) {
  uint8_t nonzero = 0;
  for (unsigned i = 0; i < 16; ++i) nonzero |= owner[i];
  pet_lan_press_refresh(q, now, true);
  if (!nonzero || (!q->lease && ack)) return false;
  if (!q->lease) { memcpy(q->owner, owner, 16); q->since = now; }
  if (memcmp(q->owner, owner, 16)) return false;
  if (ack && ack != q->acknowledged) {
    if (!q->count || q->events[0].seq != ack) return false;
    q->acknowledged_until = q->events[0].until;
    q->acknowledged = ack; pet_lan_press_pop(q);
  }
  q->lease = now + PET_LAN_PRESS_LEASE;
  return true;
}

/* An unconfigured key can fail before ACK, or native startup can fail just
 * after ACK. Both share the original physical press expiry. */
static inline bool pet_lan_press_failure_current(const pet_lan_press_t *q, uint64_t now, uint32_t seq) {
  return seq && seq == q->sequence && now < q->lease &&
    ((q->count && q->events[0].seq == seq && now < q->events[0].until) ||
     (q->acknowledged == seq && now < q->acknowledged_until));
}
