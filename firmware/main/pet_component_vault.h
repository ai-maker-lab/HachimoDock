#pragma once
#include <stdbool.h>
#include <stddef.h>

enum { PET_VAULT_SLOTS = 8, PET_VAULT_BYTES = 512 };
enum { PET_VAULT_MISSING = -1, PET_VAULT_INVALID = -2, PET_VAULT_ERROR = -3 };

/* owner is supplied by the installed runtime, never by the guest. */
int pet_component_vault_write(const char *owner, int slot, const void *value, size_t size);
int pet_component_vault_read(const char *owner, int slot, void *value, size_t capacity);
int pet_component_vault_erase(const char *owner, int slot);
bool pet_component_vault_forget(const char *owner);
