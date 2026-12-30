// Only the physical input dispatcher and the protected touch modal reach
// this gate. Package actions and protocol messages cannot approve reports.
static uint32_t g_hid_connection, g_hid_ticket, g_hid_down;
static bool g_hid_foreground;
static uint64_t g_hid_proposed_at, g_hid_visible_at;
static uint8_t g_hid_input_epoch;
static const char *g_hid_action;

static bool hid_pending(void) { return g_confirm_action[0] == '!'; }
static uint64_t hid_context(void) {
  return ((uint64_t)g_image_revision<<16) | ((uint8_t)g_runtime.current_state<<8) |
         (uint8_t)g_runtime.current_page;
}

static bool hid_current(uint64_t now) {
  return g_hid_foreground && g_input_visible && g_runtime.active && g_hid_input_epoch == g_input_epoch &&
    g_confirm_context == hid_context() && now >= g_hid_proposed_at && now < g_confirm_until &&
    g_hid_connection && g_hid_connection == pet_component_hid_connection();
}

static void hid_decide_locked(bool approve, uint64_t now) {
  const bool fresh = hid_current(now) && (uint64_t)esp_timer_get_time()/1000 < g_confirm_until;
  // No automatic repeats, no acceptance by the gesture that opened the modal.
  if (approve && fresh && (!g_hid_visible_at || now < g_hid_visible_at + 500)) return;
  g_confirm_action[0] = 0;
  ++g_runtime.view.revision;
  if (approve && fresh) (void)pet_component_hid_submit(g_hid_action, g_hid_connection);
}

bool pet_p4_miniapp_hid_button(const char *event, uint64_t now) {
  if (!pet_component_hid_button(event)) return false;
  miniapp_runtime_lock();
  bool consumed = hid_pending();
  if (!consumed && g_hid_foreground && g_runtime.active && g_input_visible && !g_confirm_action[0]) {
    for (int i=0; i<g_runtime.button_count; ++i) {
      if (strcmp(event, g_runtime.buttons[i].event)) continue;
      const pet_component_hid_action_t *a = pet_component_hid_action(g_runtime.buttons[i].action);
      if (!a) break;
      consumed = true;
      g_hid_connection = pet_component_hid_connection();
      if (!++g_hid_ticket) ++g_hid_ticket;
      g_hid_down = 0;
      g_hid_action = a->name;
      g_hid_input_epoch = g_input_epoch;
      g_hid_proposed_at = now;
      g_hid_visible_at = 0;
      g_confirm_until = now + 10000;
      g_confirm_context = hid_context();
      strcpy(g_confirm_action, "!"); // outside the component action alphabet
      if (g_hid_connection)
        snprintf(g_confirm_prompt, sizeof(g_confirm_prompt), "向电脑发送一次「%s」？ 1 确认，2 取消", a->label);
      else
        snprintf(g_confirm_prompt, sizeof(g_confirm_prompt), "请连接原生 USB 口后重试");
#if PET_VARIABLE_OWNERS_ENABLED
      memset(&g_confirm_host_observation,0,sizeof(g_confirm_host_observation));
#endif
      ++g_runtime.view.revision;
      break;
    }
  }
  miniapp_runtime_unlock();
  return consumed;
}

// A tap begun before this proposal must never authorize it.
static bool hid_touch_decision(bool approve, uint64_t down, uint64_t now) {
  miniapp_runtime_lock();
  bool consumed = hid_pending();
  if (consumed && (!approve || (g_hid_visible_at && down >= g_hid_visible_at + 500)))
    hid_decide_locked(approve, now);
  miniapp_runtime_unlock();
  return consumed;
}

static void hid_foreground_locked(bool visible) {
  g_hid_foreground = visible;
  if (!visible && hid_pending()) {
    g_confirm_action[0] = 0;
    ++g_runtime.view.revision;
  }
}

void pet_p4_miniapp_hid_cancel(void) {
  miniapp_runtime_lock();
  if (hid_pending()) {
    g_confirm_action[0] = 0;
    ++g_runtime.view.revision;
  }
  miniapp_runtime_unlock();
}

// Bypass package key remapping, holds and synthetic double-click timestamps.
// The DOWN edge itself must have occurred after the first displayed warning.
bool pet_p4_miniapp_hid_edge(bool first, bool down, bool tap, uint64_t now) {
  miniapp_runtime_lock();
  bool consumed = hid_pending();
  if (consumed) {
    if (down && first)
      g_hid_down = g_hid_visible_at && now >= g_hid_visible_at + 500 ? g_hid_ticket : 0;
    if (tap && (!first || g_hid_down == g_hid_ticket)) hid_decide_locked(first,now);
    if (!down && first) g_hid_down = 0;
  }
  miniapp_runtime_unlock();
  return consumed;
}

uint32_t pet_p4_miniapp_hid_modal(char prompt[121], uint64_t now) {
  miniapp_runtime_lock();
  uint32_t ticket = 0;
  if (hid_pending()) {
    if (!g_hid_foreground || !g_input_visible || !g_runtime.active || now >= g_confirm_until ||
        g_hid_input_epoch != g_input_epoch || g_confirm_context != hid_context() ||
        (g_hid_connection && g_hid_connection != pet_component_hid_connection())) {
      g_confirm_action[0] = 0;
      ++g_runtime.view.revision;
    } else {
      strcpy(prompt, g_confirm_prompt);
      ticket = g_hid_ticket;
    }
  }
  miniapp_runtime_unlock();
  return ticket;
}

void pet_p4_miniapp_hid_presented(uint32_t ticket, uint64_t now) {
  miniapp_runtime_lock();
  if (hid_pending() && ticket == g_hid_ticket && !g_hid_visible_at)
    g_hid_visible_at = now;
  miniapp_runtime_unlock();
}
