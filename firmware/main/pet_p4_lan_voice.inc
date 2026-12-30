/* A press is issued locally and claimable once by its paired desktop.
 * Mode 20 is the small control exchange. Mode 13 carries PCM. */
enum {
  LAN_VOICE_MODE = 20,
  LAN_VOICE_PEEK_MS = 1800,
  LAN_VOICE_CAPTURE_MS = 29000,
  LAN_VOICE_CONFIRM_MS = 20000,
  LAN_VOICE_STATUS_BYTES = 8,
  LAN_VOICE_OFFER_BYTES = 20,
};

static portMUX_TYPE voice_mux = portMUX_INITIALIZER_UNLOCKED;
static struct {
  uint32_t token, generation;
  uint64_t pressed, released, confirmed;
  bool held, claimed, queue_empty, confirm_revoked, buffered;
  uint64_t poll_until;
  uint8_t button, physical_holds;
} lan_voice;
static atomic_uint voice_mic_token;
/* A buffered offer owns the audio tap until either the worker adopts it
 * or the bounded local preparation expires. All three fields use voice_mux. */
static uint32_t preparing_token;
static bool preparing_adopted, preparing_ready;
static void lan_voice_prepare(uint32_t token);

typedef struct {
  char agent[PET_P4_AGENT_MAX];
  char session[PET_P4_SESSION_QUEUE_ID_MAX];
  uint32_t sequence, generation;
  int direction;
  uint64_t issued_at;
} lan_selection_t;
static lan_selection_t manual_selection, pressed_selection;
/* UI task only. Bound a local encoder selection until the PC acknowledges it. */
static uint64_t selection_pending_until;

static void capture_selection(lan_selection_t *target, const pet_p4_runtime_state_t *state) {
  memcpy(target->agent, state->current_session_agent, sizeof(target->agent));
  memcpy(target->session, state->current_session_id, sizeof(target->session));
  target->generation = generation;
}

void pet_p4_lan_select_session(const pet_p4_runtime_state_t *state, int direction) {
  if (!lock || atomic_load(&usb_client_active)) return;
  xSemaphoreTake(lock, portMAX_DELAY);
  if (paired && atomic_load(&control_trusted) && client_seen_ms &&
      clock_ms() - client_seen_ms < LAN_LEASE_MS) {
    /* Keep the release receipt for the PCM tail, but revoke the shortcut
     * before the new selection can become visible to the client. */
    portENTER_CRITICAL(&voice_mux);
    lan_voice.confirm_revoked = true;
    lan_voice.confirmed = 0;
    portEXIT_CRITICAL(&voice_mux);
    capture_selection(&manual_selection, state);
    manual_selection.issued_at = clock_ms();
    manual_selection.direction = direction;
    manual_selection.sequence++;
    selection_pending_until = clock_ms() + LAN_LEASE_MS;
  }
  xSemaphoreGive(lock);
}


bool pet_p4_lan_voice_press(const pet_p4_runtime_state_t *state, uint8_t button, uint64_t now) {
  if (!state || strcmp(state->screen_page, "main") || state->approval_active) return false;
  if (!lock || xSemaphoreTake(lock, pdMS_TO_TICKS(10)) != pdTRUE) return false;
  bool allowed = paired && !atomic_load(&forget_pending) &&
    atomic_load(&control_trusted) && !atomic_load(&usb_client_active) &&
    pet_device_wifi_online();
  uint32_t prepare = 0;
  const bool enabled = pet_p4_audio_enabled();
  portENTER_CRITICAL(&voice_mux);
  allowed = allowed && (lan_voice.physical_holds & (1u << button)) && !lan_voice.held;
  if (allowed) {
    if (!++lan_voice.token) ++lan_voice.token;
    lan_voice.generation = generation;
    capture_selection(&pressed_selection, state);
    pressed_selection.sequence = lan_voice.token;
    lan_voice.button = button;
    lan_voice.pressed = now;
    lan_voice.released = lan_voice.confirmed = 0;
    lan_voice.held = true;
    lan_voice.claimed = false;
    lan_voice.confirm_revoked = false;
    lan_voice.queue_empty = state->session_queue_count == 0;
    lan_voice.buffered = enabled && now < lan_voice.poll_until && !preparing_token &&
      !atomic_load(&voice_mic_token);
    if (lan_voice.buffered) {
      prepare = preparing_token = lan_voice.token;
      preparing_adopted = preparing_ready = false;
      atomic_store(&voice_mic_token, prepare);
    }
  }
  portEXIT_CRITICAL(&voice_mux);
  xSemaphoreGive(lock);
  if (prepare) lan_voice_prepare(prepare);
  return allowed;
}

/* Under voice_mux. The sampler and PCM worker can reach the limit in either
 * order. A late physical release must not restart the confirmation window. */
static void lan_voice_end_locked(uint64_t now) {
  if (lan_voice.claimed || (lan_voice.buffered && now - lan_voice.pressed < LAN_VOICE_PEEK_MS)) {
    const uint64_t deadline = lan_voice.pressed + LAN_VOICE_CAPTURE_MS;
    lan_voice.released = now < deadline ? now : deadline;
  }
  lan_voice.held = false;
}

/* Runs at the physical button sampler, even when the UI input queue is full. */
void pet_p4_lan_voice_button(uint8_t button, bool held) {
  const uint64_t now = clock_ms();
  portENTER_CRITICAL(&voice_mux);
  if (held) {
    lan_voice.physical_holds |= 1u << button;
  } else {
    lan_voice.physical_holds &= ~(1u << button);
    if (lan_voice.held && lan_voice.button == button) lan_voice_end_locked(now);
  }
  portEXIT_CRITICAL(&voice_mux);
}

void pet_p4_lan_voice_cancel(void) {
  portENTER_CRITICAL(&voice_mux);
  lan_voice.held = false;
  lan_voice.poll_until = 0;
  lan_voice.released = lan_voice.confirmed = 0;
  portEXIT_CRITICAL(&voice_mux);
}

static bool lan_voice_held(void) {
  portENTER_CRITICAL(&voice_mux);
  const bool held = lan_voice.held;
  portEXIT_CRITICAL(&voice_mux);
  return held;
}

bool pet_p4_lan_voice_confirm(uint64_t press_ms, uint64_t now) {
  portENTER_CRITICAL(&voice_mux);
  const bool confirm = lan_voice.released && !lan_voice.confirmed && !lan_voice.confirm_revoked &&
    press_ms > lan_voice.released &&
    now >= lan_voice.released && now - lan_voice.released < LAN_VOICE_CONFIRM_MS;
  if (confirm) lan_voice.confirmed = now;
  portEXIT_CRITICAL(&voice_mux);
  return confirm;
}

/* Called only after a trusted mode-20 poll for this boot. Never open a
 * microphone for an absent desktop or merely because a peer polled. */
static void lan_voice_poll(void) {
  const uint64_t until = clock_ms() + LAN_VOICE_PEEK_MS;
  portENTER_CRITICAL(&voice_mux);
  lan_voice.poll_until = until;
  portEXIT_CRITICAL(&voice_mux);
}

static bool lan_voice_offer_locked(uint64_t now) {
  return !lan_voice.claimed && now - lan_voice.pressed < LAN_VOICE_PEEK_MS &&
    (lan_voice.held || (lan_voice.buffered && lan_voice.released)) &&
    (!lan_voice.buffered || preparing_ready);
}

static bool lan_voice_claim(uint32_t token, uint32_t pair_generation, bool *empty) {
  const uint64_t now = clock_ms();
  portENTER_CRITICAL(&voice_mux);
  const bool allowed = token && token == lan_voice.token && lan_voice_offer_locked(now) &&
    lan_voice.generation == pair_generation;
  if (allowed) {
    lan_voice.claimed = true;
    if (lan_voice.buffered) preparing_adopted = true;
    *empty = lan_voice.queue_empty;
  }
  portEXIT_CRITICAL(&voice_mux);
  return allowed;
}

bool pet_p4_lan_voice_mic_allowed(void) {
  const uint32_t token = atomic_load(&voice_mic_token);
  if (!token || atomic_load(&usb_client_active) || atomic_load(&forget_pending) ||
      !atomic_load(&control_trusted) || !pet_device_wifi_online()) return false;
  const uint64_t now = clock_ms();
  portENTER_CRITICAL(&voice_mux);
  const bool current = token == lan_voice.token && lan_voice.held &&
    (lan_voice.claimed || (lan_voice.buffered && now - lan_voice.pressed < LAN_VOICE_PEEK_MS));
  if (current && now >= lan_voice.pressed + LAN_VOICE_CAPTURE_MS) lan_voice_end_locked(now);
  const bool held = current && lan_voice.held;
  portEXIT_CRITICAL(&voice_mux);
  return held;
}

static bool lan_voice_released(uint32_t token) {
  portENTER_CRITICAL(&voice_mux);
  const bool released = token == lan_voice.token && lan_voice.released != 0;
  portEXIT_CRITICAL(&voice_mux);
  return released;
}

static void lan_voice_status(uint32_t pair_generation, uint8_t reply[LAN_VOICE_STATUS_BYTES]) {
  const uint64_t now = clock_ms();
  portENTER_CRITICAL(&voice_mux);
  if (lan_voice.generation == pair_generation) {
    if (lan_voice_offer_locked(now))
      ota_wire_put_u32(reply, lan_voice.token);
    if (lan_voice.claimed && lan_voice.confirmed && now - lan_voice.released < LAN_VOICE_CONFIRM_MS)
      ota_wire_put_u32(reply + 4, lan_voice.token);
  }
  portEXIT_CRITICAL(&voice_mux);
}
