#pragma once
#include <stdbool.h>
#include <stddef.h>

/* A persistent preference, independent of the last-opened component and
 * the navigation cursor. An empty component ID selects the pet. */
bool pet_boot_target_load(void);
void pet_boot_target_get(char *out, size_t capacity);
bool pet_boot_target_save(const char *component_id);
bool pet_boot_target_open(void);
bool pet_boot_target_removed(const char *component_id);
