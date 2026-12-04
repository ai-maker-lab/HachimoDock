#include "pet_p4_runtime_events.h"
#if PET_P4_NOTIFY
const char *pet_p4_apply_component_notice(pet_p4_runtime_state_t *state,const cJSON *payload,uint64_t now) {
  static pet_notify_limiter_t limiter;
  pet_notify_t notice;
  if (!pet_notify_parse(payload,&notice)) return "invalid_notify";
  if (!pet_notify_admit(&limiter,notice.component,now)) return "notify_cooldown";
  char title[sizeof(state->component_card.title)];
  pet_notify_card_title(&notice, title, sizeof(title));
  pet_component_card_show(&state->component_card, title, notice.text, now);
  return NULL;
}
#endif
