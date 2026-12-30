/* The main task owns the same state mutex used for bind/ACK negotiation.
 * The UART bridge is the only transport with a host-controlled reset line.
 * Never send the UART nonce over JTAG, native USB, BLE or LAN. */
void pet_sleep_schedule_notify(pet_sleep_schedule_t plan, uint64_t wake_utc_ms) {
#if PET_P4_SERIAL_CONTROL_NEGOTIATED
  pet_control_session_snapshot_t session;
  if (!g_transport_mutex || !plan.enabled ||
      !pet_control_session_snapshot(&g_uart_route, &session) ||
      !session.supported || !session.framed) return;

  /* The board and boot IDs are generated locally. The negotiation parser
   * admits only a 32-character lower-case hexadecimal nonce. */
  const char *board = g_state.board_device_id;
  const char *boot = pet_p4_boot_identity();
  const char *hex = "0123456789abcdef";
  if (strncmp(board, "p4-", 3) || strlen(board) != 15 || strspn(board + 3, hex) != 12 ||
      strlen(boot) != 16 || strspn(boot, hex) != 16) return;

  char wire[320], prefix[PET_CONTROL_PREFIX_BYTES + 1];
  char *body = wire + PET_CONTROL_PREFIX_BYTES;
  const size_t capacity = sizeof(wire) - PET_CONTROL_PREFIX_BYTES;
  int n = snprintf(body, capacity,
      "{\"topic\":\"system/sleeping\",\"payload\":{\"boardDeviceId\":\"%s\","
      "\"bootId\":\"%s\",\"serialControlNonce\":\"%s\",\"wakeUtcMs\":%llu,"
      "\"enabled\":true,\"repeat\":\"%s\",\"wakeMinute\":%u,\"sleepMinute\":%u}}",
      board, boot, session.nonce, (unsigned long long)wake_utc_ms,
      plan.weekdays ? "weekdays" : "daily", (unsigned)plan.wake_minute,
      (unsigned)plan.sleep_minute);
  size_t bytes;
  if (n <= 0 || (size_t)n >= capacity ||
      !pet_control_prefix(prefix, body, &bytes) || bytes != (size_t)n) return;
  memcpy(wire, prefix, PET_CONTROL_PREFIX_BYTES);
  body[bytes] = '\n';

  /* Keep the transport sealed through esp_deep_sleep_start(). The caller
   * cannot unwind from this point. All ordinary UART writers take this lock.
   * Never wait for a host ACK or retry an ambiguous write. Pre-drain and
   * reserve ample room in the 4096-byte TX ring while the sole writer owns it.
   * uart_write_all keeps the normal bounded, drained 256-byte control bursts. */
  if (xSemaphoreTake(g_transport_mutex, pdMS_TO_TICKS(20) + 1) != pdTRUE) return;
  atomic_store(&g_sleep_uart_terminal, true);
  size_t space;
  if (uart_wait_tx_done(PET_P4_UART_NUM, pdMS_TO_TICKS(20) + 1) != ESP_OK ||
      uart_get_tx_buffer_free_size(PET_P4_UART_NUM, &space) != ESP_OK ||
      space < sizeof(wire) * 2) return;
  uart_write_all(wire, PET_CONTROL_PREFIX_BYTES + bytes + 1, NULL);
#else
  (void)plan;
  (void)wake_utc_ms;
#endif
}
