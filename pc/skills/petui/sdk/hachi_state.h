#ifndef HACHI_STATE_H
#define HACHI_STATE_H

#include "hachi.h"

/* Owns all eight normal save slots. Two banks of [tag, a, b, CRC32].
 * One mutation per callback, never mix with raw saves. Loading never writes.
 * Validity in the interpreter does not acknowledge a durable flash flush. */
enum {
    HACHI_STATE_INVALID = -1, HACHI_STATE_EMPTY = 0, HACHI_STATE_OK = 1,
    HACHI_STATE_RECOVERED = 2, HACHI_STATE_MAX_WRITES = 5
};

typedef struct {
    int32_t a, b;
    uint16_t generation;
    uint8_t version;
} hachi_state_t;

static inline uint32_t hachi_state_tag_(const hachi_state_t *s) {
    return 0x48000000u | ((uint32_t)s->version << 16) | s->generation;
}

/* CRC-32/ISO-HDLC, least significant byte first within each slot. */
static inline uint32_t hachi_state_crc_(const hachi_state_t *s) {
    uint32_t crc = UINT32_MAX;
    uint32_t words[] = {hachi_state_tag_(s), (uint32_t)s->a, (uint32_t)s->b};
    for (unsigned i = 0; i < 3; ++i) {
        crc ^= words[i];
        for (unsigned j = 0; j < 32; ++j)
            crc = (crc >> 1) ^ ((0u - (crc & 1u)) & 0xedb88320u);
    }
    return ~crc;
}

static inline int hachi_state_bank_(int bank, hachi_state_t *out) {
    int32_t words[4];
    unsigned present = 0;
    for (int i = 0; i < 4; ++i) {
        int slot = 4 * bank + i;
        words[i] = hachi_load(slot, 0);
        /* Distinguish absent slots from real zeros, even for the CRC. */
        if (words[i] || hachi_load(slot, 1) == 0) ++present;
    }
    if (!present) return HACHI_STATE_EMPTY;
    uint32_t tag = (uint32_t)words[0];
    hachi_state_t s = {words[1], words[2], (uint16_t)tag, (uint8_t)(tag >> 16)};
    if (present != 4 || !s.version || tag != hachi_state_tag_(&s) ||
        (s.generation & 1) != bank || hachi_state_crc_(&s) != (uint32_t)words[3])
        return HACHI_STATE_INVALID;
    *out = s;
    return HACHI_STATE_OK;
}

static inline int hachi_state_pair_(hachi_state_t *current, hachi_state_t *previous) {
    hachi_state_t a = {0}, b = {0};
    int x = hachi_state_bank_(0, &a), y = hachi_state_bank_(1, &b);
    *current = (hachi_state_t){0};
    *previous = (hachi_state_t){0};
    if (x > 0 && y > 0) {
        /* Adjacent generations remain unambiguous across 65535 -> 0. */
        if ((uint16_t)(a.generation + 1) == b.generation) {
            *current = b;
            *previous = a;
        } else if ((uint16_t)(b.generation + 1) == a.generation) {
            *current = a;
            *previous = b;
        } else return HACHI_STATE_INVALID;
        return HACHI_STATE_OK;
    }
    if (x < 1 && y < 1) return x || y ? HACHI_STATE_INVALID : HACHI_STATE_EMPTY;
    *current = x > 0 ? a : b;
    return x < 0 || y < 0 ? HACHI_STATE_RECOVERED : HACHI_STATE_OK;
}

static inline int hachi_state_read(hachi_state_t *out) {
    hachi_state_t previous;
    return out ? hachi_state_pair_(out, &previous) : HACHI_STATE_INVALID;
}

static inline int hachi_state_store_(unsigned version, int32_t a, int32_t b, uint16_t seq) {
    hachi_state_t next = {a, b, seq, (uint8_t)version};
    int slot = (seq & 1) * 4;
    hachi_save(slot, 0); /* Invalidate only the older bank, then publish tag last. */
    hachi_save(slot + 1, a);
    hachi_save(slot + 2, b);
    hachi_save(slot + 3, (int32_t)hachi_state_crc_(&next));
    hachi_save(slot, (int32_t)hachi_state_tag_(&next));
    return 1;
}

/* No implicit schema changes or overwrites of an unrecognized save format. */
static inline int hachi_state_commit(unsigned version, int32_t a, int32_t b) {
    if (!version || version > 255) return 0;
    hachi_state_t current;
    int result = hachi_state_read(&current);
    if (result < 0 || (result && version != current.version)) return 0;
    if (result == HACHI_STATE_OK && current.a == a && current.b == b) return 1;
    return hachi_state_store_(version, a, b, result ? (uint16_t)(current.generation + 1) : 0);
}

/* Caller converts and validates the payload. Refuse stale snapshots. */
static inline int hachi_state_migrate(const hachi_state_t *from, unsigned version, int32_t a, int32_t b) {
    hachi_state_t s;
    if (!from || version <= from->version || version > 255 || hachi_state_read(&s) <= 0 ||
        s.version != from->version || s.generation != from->generation ||
        s.a != from->a || s.b != from->b) return 0;
    return hachi_state_store_(version, a, b, (uint16_t)(s.generation + 1));
}

/* Undo the most recent commit only if both versions match the caller's intent.
 * A zero tag leaves the older bank as the sole valid copy (RECOVERED). */
static inline int hachi_state_rollback(unsigned current_version, unsigned previous_version) {
    hachi_state_t s, older;
    if (!previous_version || hachi_state_pair_(&s, &older) != HACHI_STATE_OK ||
        current_version != s.version || previous_version != older.version) return 0;
    hachi_save(4 * (s.generation & 1), 0);
    return 1;
}

#endif
