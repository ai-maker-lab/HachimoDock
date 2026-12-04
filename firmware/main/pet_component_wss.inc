/* Owned by the network worker. The wrapper connects the verified public IP
 * while preserving the declared DNS name for both TLS and the HTTP Host field. */
#include "esp_transport_ssl.h"
#include "esp_transport_ws.h"

static struct {
  esp_transport_handle_t tls, pinned, stream;
  char ip[INET_ADDRSTRLEN], origin[104];
  const char *authority;
  int port, connect_port;
  uint32_t generation, association;
  uint8_t *bearer, *message;
  size_t bearer_size, used;
  int kind;
  int64_t fragment_deadline;
} wss[LANE_COUNT];

static bool wss_current(void) {
  return pet_net_generation(host[lane]) == wss[lane].generation &&
         pet_device_wifi_association() == wss[lane].association;
}
static int pinned_connect(esp_transport_handle_t t, const char *name, int port, int ms) {
  (void)t;
  return wss_current() && !strcmp(name, wss[lane].authority) && port == wss[lane].port
             ? esp_transport_connect(wss[lane].tls, wss[lane].ip, wss[lane].connect_port, ms) : -1;
}
static int pinned_read(esp_transport_handle_t t, char *buf, int len, int ms) {
  (void)t;
  return wss_current() ? esp_transport_read(wss[lane].tls, buf, len, ms) : -1;
}
static int pinned_write(esp_transport_handle_t t, const char *buf, int len, int ms) {
  (void)t;
  if (!wss_current()) return -1;
  if (!wss[lane].bearer) return esp_transport_write(wss[lane].tls, buf, len, ms);
  /* Insert the bound credential below the SDK layer which logs upgrade errors. */
  if (len < 4 || memcmp(buf + len - 4, "\r\n\r\n", 4)) return -1;
  const char field_name[] = "Authorization: Bearer ";
  size_t total = len + sizeof(field_name) - 1 + wss[lane].bearer_size + 2;
  char *header = pet_net_alloc(total + 1);
  if (!header) return -1;
  memcpy(header, buf, len - 2);
  snprintf(header + len - 2, total + 1 - (len - 2), "%s%s\r\n\r\n", field_name, wss[lane].bearer);
  int sent = esp_transport_write(wss[lane].tls, header, total, ms);
  pet_net_zero_free(header, total + 1);
  pet_net_zero_free(wss[lane].bearer, wss[lane].bearer_size + 1);
  wss[lane].bearer = NULL;
  return sent == (int)total ? len : -1;
}
static int pinned_close(esp_transport_handle_t t) {
  (void)t;
  return esp_transport_close(wss[lane].tls);
}
static int pinned_readable(esp_transport_handle_t t, int ms) {
  (void)t;
  return wss_current() ? esp_transport_poll_read(wss[lane].tls, ms) : -1;
}
static int pinned_writable(esp_transport_handle_t t, int ms) {
  (void)t;
  return wss_current() ? esp_transport_poll_write(wss[lane].tls, ms) : -1;
}
static void wss_drop(void) {
  atomic_store(&wss_ready[lane], false);
  if (wss[lane].stream) esp_transport_destroy(wss[lane].stream);
  if (wss[lane].pinned) esp_transport_destroy(wss[lane].pinned);
  if (wss[lane].tls) {
    esp_transport_close(wss[lane].tls);
    esp_transport_destroy(wss[lane].tls);
  }
  pet_net_zero_free(wss[lane].bearer, wss[lane].bearer_size + 1);
  pet_net_zero_free(wss[lane].message, wss[lane].used);
  memset(&wss[lane], 0, sizeof wss[lane]);
}
static int wss_open(const pet_net_job_t *job, const cJSON *r) {
  if (wss[lane].stream) return PET_NET_BUSY;
  const char *origin = field(r, "origin"), *name = origin + 6;
  wss[lane].generation = job->generation;
  wss[lane].association = pet_device_wifi_association();

  snprintf(wss[lane].origin, sizeof wss[lane].origin, "%s", origin);
  bool community = community_origin(name);
  wss[lane].authority = community ? PET_COMMUNITY_HOST : wss[lane].origin + 6;
  wss[lane].port = community ? PET_COMMUNITY_PORT : 443;
  wss[lane].connect_port=connection_target(job,wss[lane].association,wss[lane].authority,wss[lane].port,wss[lane].ip);
  if (wss[lane].connect_port<0) return wss[lane].connect_port;
  if (!wss_current()) return PET_NET_STALE;
  const char *key = field(r, "bearerCredential");
  if (key) {
    int status = transport_credential(job, key, origin, &wss[lane].bearer, &wss[lane].bearer_size);
    if (status != 200) return PET_NET_STORAGE;
    for (size_t i = 0; i < wss[lane].bearer_size; ++i)
      if (wss[lane].bearer[i] <= 32 || wss[lane].bearer[i] >= 127) return PET_NET_INVALID;
  }
  wss[lane].tls = esp_transport_ssl_init();
  wss[lane].pinned = esp_transport_init();
  if (!wss[lane].tls || !wss[lane].pinned) return PET_NET_BUSY;
#ifdef PET_COMMUNITY_CA_PEM
  if (community) esp_transport_ssl_set_cert_data(wss[lane].tls, PET_COMMUNITY_CA_PEM, sizeof(PET_COMMUNITY_CA_PEM));
  else
#endif
    esp_transport_ssl_crt_bundle_attach(wss[lane].tls, esp_crt_bundle_attach);
  esp_transport_ssl_set_common_name(wss[lane].tls, wss[lane].authority);
  if (esp_transport_set_func(wss[lane].pinned, pinned_connect, pinned_read, pinned_write,
      pinned_close, pinned_readable, pinned_writable, NULL) != ESP_OK) return PET_NET_TRANSPORT;
  wss[lane].stream = esp_transport_ws_init(wss[lane].pinned);
  const esp_transport_ws_config_t config = {.ws_path = field(r, "path"), .propagate_control_frames = true};
  if (!wss[lane].stream || esp_transport_ws_set_config(wss[lane].stream, &config) != ESP_OK) return PET_NET_BUSY;
  if (esp_transport_connect(wss[lane].stream, wss[lane].authority, wss[lane].port, 4000) != 0 ||
      esp_transport_ws_get_upgrade_request_status(wss[lane].stream) != 101) return PET_NET_TRANSPORT;
  return wss_current() ? 0 : PET_NET_STALE;
}
static int wss_request(const pet_net_job_t *job, const cJSON *r) {
  const char *op = field(r, "op");
  if (!strcmp(op, "wss.open")) {
    if (wss[lane].stream && !wss_current()) wss_drop();
    if (wss[lane].stream) return PET_NET_BUSY;
    int result = wss_open(job, r);
    if (result < 0) wss_drop();
    else atomic_store(&wss_ready[lane], true);
    return result;
  }
  if (!wss[lane].stream || strcmp(wss[lane].origin, field(r, "origin")) || !wss_current())
    return PET_NET_STALE;
  if (!strcmp(op, "wss.close")) {
    esp_transport_ws_send_raw(wss[lane].stream, WS_TRANSPORT_OPCODES_FIN | WS_TRANSPORT_OPCODES_CLOSE, NULL, 0, 500);
    wss_drop();
    return 0;
  }
  const char *payload = field(r, "payload");
  int size = strlen(payload);
  if (esp_transport_ws_send_raw(wss[lane].stream, WS_TRANSPORT_OPCODES_FIN | WS_TRANSPORT_OPCODES_TEXT,
                                payload, size, 1500) == size && wss_current()) return 0;
  wss_drop();
  return PET_NET_TRANSPORT;
}
/* Process at most one frame per scheduling turn, with a bounded deadline for
 * the entire fragmented message. Control frames can arrive between fragments. */
static int wss_receive(void) {
  if (wss[lane].kind && esp_timer_get_time() > wss[lane].fragment_deadline) return PET_NET_TRANSPORT;
  int ready = esp_transport_poll_read(wss[lane].stream, 0);
  if (ready <= 0) return ready < 0 ? PET_NET_TRANSPORT : 0;
  char chunk[512];
  int got = esp_transport_read(wss[lane].stream, chunk, sizeof chunk, 500);
  if (got < 0) return PET_NET_TRANSPORT;
  int opcode = esp_transport_ws_get_read_opcode(wss[lane].stream);
  if (opcode == WS_TRANSPORT_OPCODES_NONE) return 0;
  int size = esp_transport_ws_get_read_payload_len(wss[lane].stream);
  bool fin = esp_transport_ws_get_fin_flag(wss[lane].stream);
  if (size < 0 || got > size || (size && !got)) return PET_NET_TRANSPORT;
  if (opcode >= WS_TRANSPORT_OPCODES_CLOSE) {
    if (!fin || size > 125) return PET_NET_INVALID;
    if (opcode != WS_TRANSPORT_OPCODES_CLOSE && opcode != WS_TRANSPORT_OPCODES_PING &&
        opcode != WS_TRANSPORT_OPCODES_PONG) return PET_NET_INVALID;
    while (got < size) {
      int n = esp_transport_read(wss[lane].stream, chunk + got, size - got, 500);
      if (n <= 0) return PET_NET_TRANSPORT;
      got += n;
    }
    if (opcode == WS_TRANSPORT_OPCODES_PONG) return 0;
    int reply = opcode == WS_TRANSPORT_OPCODES_CLOSE ? opcode : WS_TRANSPORT_OPCODES_PONG;
    if (esp_transport_ws_send_raw(wss[lane].stream, WS_TRANSPORT_OPCODES_FIN | reply, chunk, got, 500) != got)
      return PET_NET_TRANSPORT;
    return opcode == WS_TRANSPORT_OPCODES_CLOSE ? 1 : 0;
  }
  if (opcode == WS_TRANSPORT_OPCODES_CONT) {
    if (!wss[lane].kind) return PET_NET_INVALID;
  } else {
    if (wss[lane].kind || (opcode != WS_TRANSPORT_OPCODES_TEXT && opcode != WS_TRANSPORT_OPCODES_BINARY))
      return PET_NET_INVALID;
    wss[lane].kind = opcode;
    wss[lane].fragment_deadline = esp_timer_get_time() + 5000000;
  }
  if ((size_t)size > PET_NETWORK_MESSAGE_BYTES - wss[lane].used) return PET_NET_LIMIT;
  if (size) {
    /* Reserve once per message, then retain only its actual size in the result queue. */
    if (!wss[lane].message) wss[lane].message = pet_net_alloc(PET_NETWORK_MESSAGE_BYTES);
    if (!wss[lane].message) return PET_NET_BUSY;
    memcpy(wss[lane].message + wss[lane].used, chunk, got);
    while (got < size) {
      if (!wss_current() || esp_timer_get_time() > wss[lane].fragment_deadline) return PET_NET_STALE;
      int n = esp_transport_read(wss[lane].stream, (char *)wss[lane].message + wss[lane].used + got, size - got, 500);
      if (n <= 0) return PET_NET_TRANSPORT;
      got += n;
    }
    wss[lane].used += size;
  }
  if (fin) {
    uint8_t *data = wss[lane].used ? pet_net_alloc(wss[lane].used) : NULL;
    if (wss[lane].used && !data) return PET_NET_BUSY;
    if (data) memcpy(data, wss[lane].message, wss[lane].used);
    atomic_fetch_add(&wss_messages[lane], 1);
    pet_net_complete(host[lane], wss[lane].generation, 0, wss[lane].kind == WS_TRANSPORT_OPCODES_TEXT ?
        "wss.text" : "wss.binary", 0, NULL, data, wss[lane].used);
    pet_net_zero_free(wss[lane].message, wss[lane].used);
    wss[lane].message = NULL;
    wss[lane].used = 0;
    wss[lane].kind = 0;
  }
  return 0;
}
static void wss_maintain(void) {
  if (!wss[lane].stream) return;
  int result = wss_current() ? wss_receive() : PET_NET_STALE;
  if (!result) return;
  pet_net_complete(host[lane], wss[lane].generation, 0, "wss.closed", result < 0 ? result : 0, NULL, NULL, 0);
  wss_drop();
}
