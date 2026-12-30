/* Included once by pet_p4_main.c. Only the protocol worker selects a route.
 * Epoch reads never block an audio callback. Payload, LF and an optional
 * control header share the normal transport mutex and are never broadcast. */
static atomic_uint g_ptt_epoch[2];
static atomic_uint g_ptt_tx_lines, g_ptt_tx_short, g_ptt_tx_failed;
static bool g_ptt_need_lf[2];

uint32_t pet_p4_ptt_epoch(pet_p4_send_line_fn send, void *ctx) {
  if (send != transport_send_line || (ctx != &g_uart_route && ctx != &g_usb_serial_jtag_route)
      || !pet_control_session_framed(ctx)) return 0;
  return atomic_load(&g_ptt_epoch[ctx == &g_usb_serial_jtag_route]);
}

void pet_p4_ptt_bind(pet_p4_send_line_fn send, void *ctx, bool opt_in, bool changed) {
  static unsigned generation, serial_epoch;
  bool jtag = ctx == &g_usb_serial_jtag_route;
  bool enabled = opt_in && send == transport_send_line && (jtag || ctx == &g_uart_route)
    && pet_control_session_framed(ctx);
  unsigned current = pet_control_session_epoch(ctx);
  /* A legacy ACK, native takeover, or a different control nonce retires
   * the old recording even if the same physical UART remains attached. */
  if (enabled && !changed && current == serial_epoch && atomic_load(&g_ptt_epoch[jtag])) return;
  if (!g_transport_mutex || xSemaphoreTake(g_transport_mutex, portMAX_DELAY) != pdTRUE) return;
  atomic_store(&g_ptt_epoch[!jtag], 0);
  if (enabled && !++generation) ++generation;
  serial_epoch = current;
  atomic_store(&g_ptt_epoch[jtag], enabled ? generation : 0);
  xSemaphoreGive(g_transport_mutex);
}

static bool ptt_queue(bool jtag, const char *data, size_t len, unsigned *short_writes) {
  if (!jtag) return uart_audio_write(data, len, short_writes) == len;
  /* JTAG's SDK byte buffer either takes the complete item or times out. */
  pet_transport_write_observation_t result;
  usb_queue_all(data, len, &result);
  if (result.accepted && result.accepted < len) ++*short_writes;
  return result.accepted == len && !result.invalid_return;
}

bool pet_p4_ptt_send(pet_p4_send_line_fn send, void *ctx, uint32_t epoch, const char *line) {
  if (!epoch || !line || !g_transport_mutex || pet_p4_ptt_epoch(send,ctx) != epoch) return false;
  char header[PET_CONTROL_PREFIX_BYTES + 1];
  bool metadata = line[0] == '{';
  size_t bytes = 0;
  if (metadata) {
    if (!pet_control_prefix(header, line, &bytes)) return false;
  } else {
    if (strncmp(line, "!P2:", 4)) return false;
    bytes = strnlen(line, 1325);
    if (bytes <= 4 || bytes > 1324) return false;
  }
  if (xSemaphoreTake(g_transport_mutex, portMAX_DELAY) != pdTRUE) return false;
  bool ok = false;
  if (pet_p4_ptt_epoch(send,ctx) == epoch) {
    bool jtag = ctx == &g_usb_serial_jtag_route;
    unsigned short_writes = 0;
    if (g_transport_audit.armed || g_transport_audit.prepared) pet_transport_audit_disarm(&g_transport_audit);
    if (g_transport_reply_audit.armed || g_transport_reply_audit.prepared) pet_transport_audit_disarm(&g_transport_reply_audit);
    ok = (!g_ptt_need_lf[jtag] || ptt_queue(jtag, "\n", 1, &short_writes))
      && (!metadata || ptt_queue(jtag, header, PET_CONTROL_PREFIX_BYTES, &short_writes))
      && ptt_queue(jtag, line, bytes, &short_writes);
    /* Never append the next binary frame to an unterminated partial write.
     * A short/failed queue is observable and recoverable by host sequence. */
    g_ptt_need_lf[jtag] = !ptt_queue(jtag, "\n", 1, &short_writes);
    ok = ok && !g_ptt_need_lf[jtag];
    atomic_fetch_add(&g_ptt_tx_lines, 1);
    if (short_writes) atomic_fetch_add(&g_ptt_tx_short, short_writes);
    if (!ok) atomic_fetch_add(&g_ptt_tx_failed, 1);
  }
  xSemaphoreGive(g_transport_mutex);
  return ok;
}

void pet_p4_ptt_tx_diagnostics(cJSON *payload) {
  cJSON_AddNumberToObject(payload, "pttTxLines", atomic_load(&g_ptt_tx_lines));
  cJSON_AddNumberToObject(payload, "pttTxShortWrites", atomic_load(&g_ptt_tx_short));
  cJSON_AddNumberToObject(payload, "pttTxFailures", atomic_load(&g_ptt_tx_failed));
}
