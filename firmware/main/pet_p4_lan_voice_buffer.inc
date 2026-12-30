/* One producer (the existing audio worker) and one authenticated consumer.
 * 1.8 s until claim plus 160 ms of jitter, at the original 20 ms/frame.
 * No allocation or capture outside an admitted physical hold. */
enum { LAN_PTT_SLOTS = LAN_VOICE_PEEK_MS / 20 + LAN_RTC_CAPTURE_SLOTS };
static EXT_RAM_BSS_ATTR uint8_t ptt_pcm[LAN_PTT_SLOTS][PET_LAN_RTC_PCM];
static atomic_uint ptt_written, ptt_read;
static atomic_bool ptt_failed;
static pet_p4_audio_wifi_session_t ptt_session;

static bool ptt_tap(void *ctx, pet_p4_audio_wifi_session_t session, uint64_t now,
                    const uint8_t *pcm, bool speech) {
  (void)ctx; (void)session; (void)now; (void)speech;
  unsigned at = atomic_load(&ptt_written), pending = at - atomic_load(&ptt_read);
  if (pending >= LAN_PTT_SLOTS) {
    atomic_store(&ptt_failed, true);
    return false;
  }
  memcpy(ptt_pcm[at % LAN_PTT_SLOTS], pcm, PET_LAN_RTC_PCM);
  atomic_store(&ptt_written, at + 1);
  return pending + 1 <= LAN_PTT_SLOTS / 2;
}

static bool ptt_take(uint8_t *out) {
  unsigned at = atomic_load(&ptt_read);
  if (at == atomic_load(&ptt_written)) return false;
  uint8_t *frame = ptt_pcm[at % LAN_PTT_SLOTS];
  memcpy(out, frame, PET_LAN_RTC_PCM);
  mbedtls_platform_zeroize(frame, PET_LAN_RTC_PCM);
  atomic_store(&ptt_read, at + 1);
  return true;
}

/* Only called after the tap is detached, either by the preparer on
 * expiry/cancel, or by the one consumer that adopted its session. */
static void ptt_retire(uint32_t token) {
  mbedtls_platform_zeroize(ptt_pcm, sizeof(ptt_pcm));
  atomic_store(&ptt_written, 0);
  atomic_store(&ptt_read, 0);
  atomic_store(&ptt_failed, false);
  portENTER_CRITICAL(&voice_mux);
  if (preparing_token == token) {
    preparing_token = 0;
    preparing_ready = preparing_adopted = false;
    if (atomic_load(&voice_mic_token) == token) atomic_store(&voice_mic_token, 0);
  }
  portEXIT_CRITICAL(&voice_mux);
}

static void ptt_prepare_task(void *arg) {
  uint32_t token = (uint32_t)(uintptr_t)arg;
  portENTER_CRITICAL(&voice_mux);
  bool empty = lan_voice.queue_empty;
  portEXIT_CRITICAL(&voice_mux);
  bool started = pet_p4_lan_voice_mic_allowed() &&
    pet_p4_audio_wifi_ptt_start(ptt_tap, empty, &ptt_session) == ESP_OK;
  for (;;) {
    uint64_t now = clock_ms();
    bool valid = started && !atomic_load(&ptt_failed) && pet_p4_audio_enabled() &&
      !atomic_load(&usb_client_active) && !atomic_load(&forget_pending) &&
      atomic_load(&control_trusted) && pet_device_wifi_online();
    portENTER_CRITICAL(&voice_mux);
    if (preparing_adopted || preparing_token != token) {
      portEXIT_CRITICAL(&voice_mux);
      break;
    }
    valid = valid && token == lan_voice.token && (lan_voice.held || lan_voice.released) &&
      now - lan_voice.pressed < LAN_VOICE_PEEK_MS;
    preparing_ready = valid;
    if (!valid && token == lan_voice.token) {
      lan_voice.held = false;
      lan_voice.released = 0;
    }
    portEXIT_CRITICAL(&voice_mux);
    if (!valid) {
      if (started) (void)pet_p4_audio_wifi_stop(ptt_session);
      ptt_retire(token);
      break;
    }
    vTaskDelay(1);
  }
  vTaskDelete(NULL);
}

static void lan_voice_prepare(uint32_t token) {
  if (xTaskCreate(ptt_prepare_task, "pet_ptt_hold", 4096, (void *)(uintptr_t)token,
                  tskIDLE_PRIORITY + 5, NULL) != pdPASS) {
    /* No task, no samples. Fall back to the held-only path. */
    portENTER_CRITICAL(&voice_mux);
    if (lan_voice.token == token) {
      lan_voice.buffered = false;
      lan_voice.released = 0;
    }
    portEXIT_CRITICAL(&voice_mux);
    ptt_retire(token);
  }
}

static bool ptt_adopt(uint32_t token, pet_p4_audio_wifi_session_t *session) {
  portENTER_CRITICAL(&voice_mux);
  bool adopted = preparing_adopted && token == preparing_token;
  if (adopted) *session = ptt_session;
  portEXIT_CRITICAL(&voice_mux);
  return adopted;
}
