#pragma once

#include <stdbool.h>
#include <stdint.h>
#include "cJSON.h"

typedef void (*pet_tunnel_send_fn)(const char *, void *);
/* Only the protocol worker supplies a verified physical route here. */
bool pet_tunnel_available(void);
void pet_tunnel_bind(pet_tunnel_send_fn send, void *ctx, const char *session);
void pet_tunnel_reply(pet_tunnel_send_fn send, void *ctx, const cJSON *payload);
typedef bool (*pet_tunnel_current_fn)(void *, uint32_t);
int pet_tunnel_listen(const char *authority, unsigned port, void *owner, uint32_t generation,
                      pet_tunnel_current_fn current);
