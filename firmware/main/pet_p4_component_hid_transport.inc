// The input task is the sole producer, TinyUSB is the sole consumer.
// The mailbox stays occupied through report dispatch. Never retry a stale tap.
static _Atomic uint32_t g_hid_epoch;
static _Atomic(const pet_component_hid_action_t *) g_hid_mailbox;
static uint32_t g_hid_target, g_hid_requested_ms;

static void component_hid_invalidate(void) {
  uint32_t epoch = atomic_load(&g_hid_epoch);
  if (epoch != UINT32_MAX) atomic_store(&g_hid_epoch, epoch + 1);
}

uint32_t pet_component_hid_connection(void) {
  uint32_t epoch = atomic_load(&g_hid_epoch);
  return atomic_load(&g_keyboard_online) && epoch != UINT32_MAX ? epoch : 0;
}

bool pet_component_hid_submit(const char *name, uint32_t connection) {
  const pet_component_hid_action_t *action = pet_component_hid_action(name);
  if (!action || !connection || connection != pet_component_hid_connection() ||
      atomic_load(&g_hid_mailbox)) return false;
  g_hid_target = connection;
  g_hid_requested_ms = (uint32_t)native_now_ms();
  atomic_store(&g_hid_mailbox, action);
  return true;
}

static void component_hid_poll(void) {
  const pet_component_hid_action_t *a = atomic_load(&g_hid_mailbox);
  if (!a) return;
  const uint64_t now = native_now_ms();
  if (g_hid_target == pet_component_hid_connection() &&
      (uint32_t)now - g_hid_requested_ms <= 100) {
    if (a->key) {
      if (g_keyboard_release_at || atomic_load(&g_voice_key_pending) || !tud_hid_ready()) return;
      uint8_t keys[6] = {a->key};
      if (tud_hid_keyboard_report(0, 0, keys)) g_keyboard_release_at = now + 45;
    } else {
      if (!tud_hid_n_ready(1)) return;
      (void)tud_hid_n_mouse_report(1, 0, 0, a->x, a->y, a->wheel, 0);
    }
  }
  atomic_store(&g_hid_mailbox, NULL);
}
