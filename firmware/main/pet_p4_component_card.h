#pragma once

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

/* Presentation lives in the runtime snapshot, separate from the followed agent. */
typedef struct {
  char title[80];
  char text[121];
  unsigned reply_ticket;
  uint64_t until_ms;
} pet_component_card_t;

static inline void pet_component_card_show(pet_component_card_t *card,
                                          const char *title, const char *text,
                                          uint64_t now_ms) {
  snprintf(card->title, sizeof(card->title), "%s", title);
  snprintf(card->text, sizeof(card->text), "%s", text);
  card->reply_ticket = 0;
  card->until_ms = now_ms + 5000;
}

static inline bool pet_component_card_visible(const pet_component_card_t *card, uint64_t now_ms) {
  return card->until_ms > now_ms;
}
