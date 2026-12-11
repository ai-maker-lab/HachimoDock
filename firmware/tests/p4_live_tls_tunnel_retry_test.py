"""USB-tunnel live TLS retries must dial a fresh single-accept loopback listener."""
from pathlib import Path
import subprocess

MAIN = Path(__file__).resolve().parents[1] / "main"


def test_tunnel_retry_opens_a_new_listener_per_attempt(tmp_path):
    source = (MAIN / "pet_p4_live_tls.c").read_text()
    start = source.index("esp_tls_t *pet_live_tls_connect_public_port")
    logic = source[start:source.rindex("#endif")]
    fixture = tmp_path / "tunnel_retry.c"
    fixture.write_text(r'''
#include <arpa/inet.h>
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>
#define PET_P4_COMPONENT_NETWORK 1
#define pdMS_TO_TICKS(ms) (ms)
typedef enum { PET_WIFI_HTTPS_DNS = 1 } pet_wifi_https_stage_t;
typedef struct {
  const char *common_name; bool skip_common_name;
  const unsigned char *cacert_buf; unsigned cacert_bytes;
  int (*crt_bundle_attach)(void *); int timeout_ms;
} esp_tls_cfg_t;
typedef struct { uint16_t port; } esp_tls_t;
typedef bool (*pet_live_tls_current_fn)(void *);
typedef bool (*pet_tunnel_current_fn)(void *, uint32_t);
static int esp_crt_bundle_attach(void *conf) { (void)conf; return 0; }
static bool online, retryable = true;
static unsigned listeners, attempts, delays;
static int next_port = 40000, closed_port;
static int64_t now_ms;
static esp_tls_t session;
static int64_t esp_timer_get_time(void) { return now_ms * 1000; }
static bool pet_device_wifi_online(void) { return online; }
static bool pet_tunnel_available(void) { return true; }
static bool feed_usb_current(void *unused, uint32_t generation) { (void)unused; (void)generation; return !online; }
static int pet_tunnel_listen(const char *host, unsigned port, void *owner, uint32_t generation,
                             pet_tunnel_current_fn current) {
  assert(!strcmp(host, "feed.example.org") && port == 443 && !owner && !generation);
  assert(current == feed_usb_current);
  ++listeners;
  return next_port++;
}
static void vTaskDelay(unsigned ticks) { now_ms += ticks; ++delays; }
static void pet_device_wifi_note_https(pet_wifi_https_stage_t stage, int error) { (void)stage; (void)error; }
static bool public_dns_resolve(const char *host, int64_t deadline, pet_live_tls_current_fn current,
                               void *context, char *ip) {
  (void)host; (void)deadline; (void)current; (void)context; (void)ip; return false;
}
static esp_tls_t *pet_live_tls_connect_port(const char *host, uint16_t port, const esp_tls_cfg_t *config,
                                            int64_t limit, pet_live_tls_current_fn current, void *context) {
  (void)host; (void)port; (void)config; (void)limit; (void)current; (void)context; return NULL;
}
static esp_tls_t *pet_live_tls_connect_once(const char *host, uint16_t port, const esp_tls_cfg_t *config,
                                            int64_t limit, pet_live_tls_current_fn current, void *context,
                                            bool *retry) {
  (void)config; (void)limit; (void)current; (void)context;
  assert(!strcmp(host, "127.0.0.1"));
  assert(port != closed_port); /* The pump closed the previous listener. */
  if (attempts++ == 0) { closed_port = port; *retry = retryable; return NULL; }
  *retry = false;
  session.port = port;
  return &session;
}
static bool current(void *unused) { (void)unused; return true; }
''' + logic + r'''
int main(void) {
  esp_tls_cfg_t config = { .timeout_ms = 3000 };
  esp_tls_t *tls = pet_live_tls_connect_public_port("feed.example.org", 443, &config, 10000, current, NULL);
  assert(tls == &session && listeners == 2 && attempts == 2 && delays == 1);
  assert(session.port == 40001);
  listeners = attempts = delays = 0; closed_port = 0; retryable = false;
  assert(!pet_live_tls_connect_public_port("feed.example.org", 443, &config, 10000, current, NULL));
  assert(listeners == 1 && attempts == 1 && delays == 0);
  /* Expired deadline never opens an orphaned single-accept listener. */
  listeners = attempts = delays = 0; closed_port = 0; retryable = true; now_ms = 10000;
  assert(!pet_live_tls_connect_public_port("feed.example.org", 443, &config, 10000, current, NULL));
  assert(listeners == 0 && attempts == 0 && delays == 0);
  return 0;
}
''')
    exe = tmp_path / "tunnel_retry"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
                    str(fixture), "-o", str(exe)], check=True)
    subprocess.run([str(exe)], check=True, timeout=5)
