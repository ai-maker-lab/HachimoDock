/* RAM only. The caller holds credential_lock, including during erase. */
#ifdef ESP_PLATFORM
#include "esp_attr.h"
#elif !defined(EXT_RAM_BSS_ATTR)
#define EXT_RAM_BSS_ATTR
#endif
typedef struct {
  char owner[48], key[33], target[104];
  char *value;
  size_t bytes;
} session_secret_t;
static EXT_RAM_BSS_ATTR session_secret_t session_secrets[16];

static void session_clear(session_secret_t *s) {
  pet_net_zero_free(s->value, s->bytes + 1);
  memset(s, 0, sizeof *s);
}
static int session_change(const pet_net_job_t *j, const char *key, const char *value,
                          const char *target) {
  unsigned count = 0;
  size_t used = 0;
  session_secret_t *slot = NULL;
  for (unsigned i = 0; i < 16; ++i) {
    session_secret_t *s = &session_secrets[i];
    if (!s->value) {
      if (!slot) slot = s;
    } else if (!strcmp(s->owner, j->owner)) {
      if (!strcmp(s->key, key)) slot = s;
      else { ++count; used += s->bytes; }
    }
  }
  if (!value) {
    if (slot && slot->value) session_clear(slot);
    return 204;
  }
  size_t bytes = strlen(value);
  char bound[104];
  if (!pet_net_credential_target(&j->policy, target, bound)) return PET_NET_DENIED;
  if (!slot || count >= j->policy.records || used + bytes > j->policy.credential_bytes)
    return PET_NET_LIMIT;
  char *copy = pet_net_alloc(bytes + 1);
  if (!copy) return PET_NET_BUSY;
  memcpy(copy, value, bytes + 1);
  session_clear(slot);
  strcpy(slot->owner, j->owner);
  strcpy(slot->key, key);
  strcpy(slot->target, bound);
  slot->value = copy;
  slot->bytes = bytes;
  return 204;
}
static int session_get(const pet_net_job_t *j, const char *key, const char *target,
                       uint8_t **out, size_t *bytes) {
  for (unsigned i = 0; i < 16; ++i) {
    session_secret_t *s = &session_secrets[i];
    if (!s->value || strcmp(s->owner, j->owner) || strcmp(s->key, key)) continue;
    if (!target) return out || bytes ? PET_NET_DENIED : 200;
    if (!out || !bytes || strcmp(s->target, target)) return PET_NET_DENIED;
    *out = pet_net_alloc(s->bytes + 1);
    if (!*out) return PET_NET_BUSY;
    memcpy(*out, s->value, s->bytes + 1);
    *bytes = s->bytes;
    return 200;
  }
  return 404;
}
