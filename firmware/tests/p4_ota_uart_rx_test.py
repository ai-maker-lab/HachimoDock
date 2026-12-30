"""Run the UART OTA reader and actual line parser over a deterministic byte queue."""
import os
from pathlib import Path
import subprocess

from p4_render_trace_test import function


ROOT = Path(__file__).resolve().parents[1]


def test_uart_ota_tail_and_route(tmp_path):
    main = (ROOT / 'main/pet_p4_main.c').read_text()
    protocol = (ROOT / 'main/pet_p4_protocol.c').read_text()
    task = function(main, 'uart_rx_task')
    assert 'uart_read_protocol(buf, sizeof(buf), raw_mode)' in task
    assert 'if (len >= 0) mark_rx_healthy(false);' in task
    assert 'pet_p4_wdt_deadlock_feed(PET_DEADLOCK_UART_RX)' in task
    assert 'uart_read_protocol' not in function(main, 'usb_rx_task')
    # With a configured SDK, use its actual read-until-full loop and supply
    # the RTOS primitives only. The synthetic short-read contract also runs
    # in standalone host CI without installing an embedded SDK.
    core = Path(os.environ.get('PLATFORMIO_CORE_DIR', Path.home() / '.platformio'))
    sdk = core / 'packages/framework-espidf/components/esp_driver_uart/src/uart.c'
    read = function(sdk.read_text(), 'uart_read_bytes') if sdk.is_file() else r'''
static int uart_read_bytes(int port, void *buf, uint32_t n, TickType_t wait) {
  assert(port == 0);
  if (!xSemaphoreTake(0, wait)) return -1;
  size_t got = 0;
  while (n) {
    size_t count;
    uint8_t *data = xRingbufferReceiveUpTo(0, &count, wait, n);
    if (!data) break;
    memcpy((uint8_t *)buf + got, data, count);
    n -= count;
    got += count;
  }
  return (int)got;
}
'''
    code = r'''
#include <stdint.h>
#include <stdbool.h>
#include <assert.h>
#include <string.h>
#include "pet_p4_appearance_session.h"
typedef unsigned TickType_t;
typedef int uart_port_t;
typedef void (*pet_p4_send_line_fn)(const char *, void *);
#define pdMS_TO_TICKS(ms) (ms)
#define pdTRUE 1
#define PET_P4_UART_NUM 0
#define UART_NUM_MAX 1
#define ESP_RETURN_ON_FALSE(ok, ret, ...) do { if (!(ok)) return ret; } while (0)
#define UART_ENTER_CRITICAL(...) ((void)0)
#define UART_EXIT_CRITICAL(...) ((void)0)
#define uart_pattern_queue_update(...) ((void)0)
#define vRingbufferReturnItem(...) ((void)0)
#define portMAX_DELAY 9999
#define uart_check_buf_full(...) false
static struct { int rx_mux, rx_ring_buf; size_t rx_buffered_len; } driver;
enum { PET_APPEARANCE_SERIAL = 1, PET_APPEARANCE_NATIVE = 2, g_state_mutex = 3 };
static pet_appearance_session_t g_appearance_session;
static struct { bool active; char transfer_id[64]; } g_raw_asset_chunk;
static int g_uart_route;
static unsigned attempts, fail_at, waited, yielded, position, available, queued;
static bool active, locked, busy, paced, grant_on_wake;
static uint8_t input[16384];
static int xSemaphoreTake(int mutex, TickType_t wait) {
  assert(!locked);
  if (mutex == g_state_mutex) {
    assert(!wait);
    if (busy) return 0;
    locked = true;
    return pdTRUE;
  }
  assert(!mutex && (wait == 0 || wait == 20));
  return ++attempts != fail_at;
}
static void xSemaphoreGive(int mutex) {
  if (mutex == g_state_mutex) {
    assert(locked);
    locked = false;
  } else assert(!mutex && !locked);
}
static uint8_t *xRingbufferReceiveUpTo(int ring, size_t *size, TickType_t wait, size_t max) {
  assert(!locked && !ring && max && position <= available);
  if (position == available) { waited += wait; return NULL; }
  if (grant_on_wake) {
    /* A queued header was accepted while we waited for the first byte. */
    g_raw_asset_chunk.active = true;
    grant_on_wake = false;
  }
  if (paced && !wait && position && !(position % 64)) return NULL;
  *size = available - position;
  if (paced && *size > 64 - position % 64) *size = 64 - position % 64;
  if (*size > 32) *size = 32; /* split even a full driver read */
  if (*size > max) *size = max;
  uint8_t *p = input + position;
  position += *size;
  return p;
}
static void vTaskDelay(unsigned n) { yielded += n; }
static bool pet_p4_ota_uart_active(void) { return active; }
static void transport_send_line(const char *line, void *ctx) { (void)line; (void)ctx; }
static void foreign(const char *line, void *ctx) { (void)line; (void)ctx; }
static bool enqueue_protocol_line(const char *line, pet_p4_send_line_fn send, void *ctx, void *unused) {
  assert(send == transport_send_line && ctx == &g_uart_route && !unused);
  assert(strlen(line) == available - 1 && !memcmp(line, input, available - 1));
  ++queued;
  return true;
}
''' + ('static __typeof__(driver) *p_uart_obj[] = {&driver};\n' if sdk.is_file() else '')
    code += '\n'.join(function(protocol, name) for name in (
        'pet_p4_serial_appearance_on_route', 'pet_p4_appearance_mutation_blocked',
        'pet_p4_appearance_owned', 'pet_p4_raw_asset_chunk_active_for_route')) + '\n'
    code += read + '\n' + '\n'.join(function(main, name) for name in
                                 ('pet_p4_ota_uart_route', 'uart_read_protocol', 'consume_byte'))
    code += r'''
static uint8_t buf[2048];
static char frame[10000];
static void check_header(bool previous_raw, unsigned idle_ms) {
  position = waited = 0;
  available = driver.rx_buffered_len = 126;
  assert(uart_read_protocol(buf, sizeof(buf), previous_raw) == 126);
  assert(!locked && waited == idle_ms);
}
static void check_appearance(void) {
  active = false;
  pet_appearance_session_t *s = &g_appearance_session;
  assert(pet_appearance_claim(s, transport_send_line, &g_uart_route, "upload", PET_APPEARANCE_SERIAL));
  strcpy(g_raw_asset_chunk.transfer_id, "upload");
  check_header(false, 0);
  busy = true;
  check_header(false, 20); /* busy model must not block RX or be unlocked by RX */
  check_header(true, 20);
  busy = false;
  for (unsigned block = 8192; block <= 16384; block *= 2) {
    position = waited = 0;
    available = driver.rx_buffered_len = block;
    paced = grant_on_wake = true;
    for (unsigned offset = 0; offset < block; offset += sizeof(buf)) {
      busy = offset == sizeof(buf);
      assert(uart_read_protocol(buf, sizeof(buf), offset != 0) == (int)sizeof(buf));
      assert(!locked && !memcmp(buf, input + offset, sizeof(buf)));
    }
    busy = false;
    assert(!waited && position == block && !grant_on_wake);
    paced = g_raw_asset_chunk.active = false;
    check_header(true, 0); /* raw_mode may still describe the previous body */
  }
  assert(pet_appearance_release(s, transport_send_line, &g_uart_route, "upload", PET_APPEARANCE_SERIAL));
  check_header(true, 20);
  assert(pet_appearance_claim(s, transport_send_line, &driver, "upload", PET_APPEARANCE_SERIAL));
  check_header(false, 20);
  assert(pet_appearance_release(s, transport_send_line, &driver, "upload", PET_APPEARANCE_SERIAL));
  assert(pet_appearance_claim(s, foreign, &g_uart_route, "upload", PET_APPEARANCE_SERIAL));
  check_header(false, 20);
  assert(pet_appearance_release(s, foreign, &g_uart_route, "upload", PET_APPEARANCE_SERIAL));
  assert(pet_appearance_claim(s, transport_send_line, &g_uart_route, "upload", PET_APPEARANCE_NATIVE));
  check_header(false, 20);
  assert(pet_appearance_release(s, transport_send_line, &g_uart_route, "upload", PET_APPEARANCE_NATIVE));
}
static void stream(unsigned length, unsigned step) {
  position = 0;
  driver.rx_buffered_len = length;
  for (unsigned i = 0; i < length - 1; ++i) input[i] = 0x80 | (i % 128);
  input[length - 1] = '\n';
  size_t used = 0;
  unsigned submitted = queued;
  while (position < length) {
    available = position + step < length ? position + step : length;
    int n = uart_read_protocol(buf, sizeof(buf), false);
    assert(n > 0 && (size_t)n <= sizeof(buf));
    for (int i = 0; i < n; ++i)
      consume_byte((char)buf[i], frame, &used, sizeof(frame), (void *)&g_uart_route);
  }
  assert(!used && queued == submitted + 1);
}
int main(void) {
  assert(pet_p4_ota_uart_route(transport_send_line, (void *)&g_uart_route));
  assert(!pet_p4_ota_uart_route(transport_send_line, NULL));
  assert(!pet_p4_ota_uart_route(transport_send_line, &driver));
  assert(!pet_p4_ota_uart_route(foreign, (void *)&g_uart_route));
  /* One short final read per stop-and-wait line. Time is simulated. */
  for (unsigned fast = 0; fast <= 1; ++fast) {
    active = fast;
    waited = 0;
    for (unsigned seq = 0; seq < 724; ++seq)
      stream(seq == 723 ? 4103 : seq < 10 ? 5593 : seq < 100 ? 5594 : 5595, sizeof(input));
    assert(waited == (fast ? 0 : 724 * 20));
  }
  stream(4096, 64);
  stream(2049, 1);
  stream(8264, 247);
  assert(!waited);
  /* Idle blocks once. Raw retains the normal wait even if OTA was active. */
  unsigned before = attempts;
  assert(uart_read_protocol(buf, sizeof(buf), false) == 0 && waited == 20);
  assert(attempts == before + 1);
  position = 0; available = driver.rx_buffered_len = 2;
  assert(uart_read_protocol(buf, sizeof(buf), true) == 2 && waited == 40);
  /* A driver failure while draining cannot consume or lose a byte. */
  position = 0; driver.rx_buffered_len = 2;
  fail_at = attempts + 1;
  assert(uart_read_protocol(buf, sizeof(buf), false) < 0 && yielded == 1 && !position);
  fail_at = attempts + 2;
  assert(uart_read_protocol(buf, sizeof(buf), false) == 1 && buf[0] == input[0] && position == 1);
  assert(uart_read_protocol(buf, sizeof(buf), false) == 1 && buf[0] == input[1] && position == 2);
  assert(waited == 40);
  check_appearance();
  return 0;
}
'''
    source, binary = tmp_path / 'uart.c', tmp_path / 'uart'
    source.write_text(code)
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror',
                    '-fsanitize=address,undefined', '-I', ROOT / 'main', str(source), '-o', str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=10)


def test_binary_fragments_recheck_raw_ownership_at_each_line(tmp_path):
    main = (ROOT / 'main/pet_p4_main.c').read_text()
    binary = (ROOT / 'main/pet_p4_ota_binary.h').read_text()
    prefix = next(x for x in binary.splitlines() if x.startswith('#define PET_OTA_BINARY_PREFIX '))
    source = r'''
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <stdbool.h>
#define PET_P4_SERIAL_CONTROL_NEGOTIATED 1
#define portMAX_DELAY 9999
typedef void (*pet_p4_send_line_fn)(const char *, void *);
typedef struct { int begin, end, current, task; } pet_appearance_commit_io_t;
enum { raw_asset_rx_io_begin, raw_asset_rx_io_end, raw_asset_rx_current, g_state_mutex };
#define xTaskGetCurrentTaskHandle() 5
static int g_state, g_uart_route, other;
static bool active, locked, raw_owned, raw_mode;
static unsigned checks, raw_bytes, queued;
static size_t used;
static char line[8300], submitted[8300];
static void *route = &g_uart_route;
static bool pet_p4_ota_uart_active(void) { return active; }
static void transport_send_line(const char *s, void *ctx) { (void)s; (void)ctx; }
static void xSemaphoreTake(int m, int ticks) {
  assert(!locked && m == g_state_mutex && ticks == portMAX_DELAY);
  locked = true;
}
static void xSemaphoreGive(int m) { assert(locked && m == g_state_mutex); locked = false; }
static bool pet_p4_raw_asset_chunk_active_for_route(pet_p4_send_line_fn send, void *r) {
  assert(locked && send == transport_send_line && r == route);
  ++checks;
  return raw_owned;
}
static size_t pet_p4_consume_raw_asset_bytes_scoped(int *s, const uint8_t *data, size_t n,
    pet_p4_send_line_fn send, void *r, pet_appearance_commit_io_t *io) {
  assert(locked && raw_owned && data && n && send == transport_send_line && r == route);
  assert(s == &g_state && io->task == 5);
  raw_bytes += n;
  return n;
}
static bool enqueue_protocol_line(const char *s, pet_p4_send_line_fn send, void *r, void *unused) {
  assert(!locked && send == transport_send_line && r == route && !unused);
  assert(strlen(s) < sizeof(submitted));
  strcpy(submitted, s);
  ++queued;
  return true;
}
''' + prefix + '\n' + '\n'.join(function(main, n) for n in ('consume_byte', 'consume_transport_bytes'))
    source += r'''
static void feed(const char *s, size_t n) {
  consume_transport_bytes((const uint8_t *)s, n, line, &used, sizeof(line), &raw_mode, route);
  assert(!locked);
}
int main(void) {
  char data[8300];
  memset(data, 'x', sizeof(data));
  memcpy(data, PET_OTA_BINARY_PREFIX, sizeof(PET_OTA_BINARY_PREFIX)-1);
  unsigned baseline = 0;
  for (unsigned fast = 0; fast <= 1; ++fast) {
    /* Same aggregate bytes as a 725-chunk transfer, synthetic 32-byte fragments. */
    active = fast;
    checks = queued = 0;
    for (unsigned i = 0; i < 725; ++i) {
      size_t size = 3311303 / 725 + (i < 3311303 % 725);
      data[size - 1] = '\n';
      for (size_t pos = 0; pos < size; pos += 32) feed(data + pos, size - pos < 32 ? size - pos : 32);
      assert(!used && queued == i + 1 && strlen(submitted) == size - 1);
      assert(!memcmp(data, submitted, size - 1));
      data[size - 1] = 'x';
      if (!fast) baseline += (size + 31) / 32;
    }
    assert(checks == (fast ? 725 : baseline));
  }
  printf("synthetic 32-byte fragments, model checks %u -> %u\n", baseline, checks);
  checks = queued = 0;
  feed(data, 3); feed(data+3, 3); feed(data+6, 8);
  assert(checks == 2 && !queued);
  feed("a\r\n{}\n", 6);
  assert(checks == 3 && queued == 2 && !strcmp(submitted, "{}"));
  feed("{", 1); feed("}\n", 2);
  assert(checks == 5 && queued == 3);
  /* OTA ended mid-line. Never carry a previous decision into another route or transfer. */
  feed(data, 12); active = false; feed("x\n", 2);
  assert(checks == 7 && queued == 4);
  active = true; route = &other;
  feed(data, 12); feed("x\n", 2);
  assert(checks == 9 && queued == 5);
  route = &g_uart_route;
  /* Embedded NUL and overflow keep ownership of their suffix until LF. */
  feed(data, 12); feed("\0{}\n", 4);
  assert(queued == 5 && !used);
  feed(data, sizeof(data)); feed("{}\n", 3);
  assert(queued == 5 && !used);
  raw_owned = true;
  feed(data, 12); feed("x\n", 2);
  assert(raw_mode && raw_bytes == 14 && queued == 5 && !used);
  return 0;
}
'''
    host, exe = tmp_path / 'chunks.c', tmp_path / 'chunks'
    host.write_text(source)
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror',
                    '-fsanitize=address,undefined', str(host), '-o', str(exe)], check=True)
    subprocess.run([str(exe)], check=True, timeout=10)


def test_paced_ota_ack_keeps_guarded_bytes_burst_bound_and_route(tmp_path):
    from p4_control_integrity_test import actual_serial_tx_source

    # Reuse the real control writer, framing, mutex and staged-byte fixture.
    # Add negotiated route state and fault injection only to its host adapters.
    mock, production = actual_serial_tx_source().split('static void usb_queue_all(', 1)
    mock = mock.replace('PET_P4_UART_PACED_REFERENCE', 'PET_P4_UART_PACING_ACTIVE')
    mock = mock.replace('PET_P4_UART_PACED_BYTES', 'PET_P4_UART_TX_BURST_BYTES')
    mock = mock.replace('static size_t pending_uart;', r'''
static size_t pending_uart;
static unsigned delays, fail_write, fail_drain, max_write;
static bool active, framed;
static pet_p4_transport_route_t g_uart_route=PET_P4_TRANSPORT_UART,
  g_usb_serial_jtag_route=PET_P4_TRANSPORT_USB_SERIAL_JTAG;
static bool pet_p4_ota_uart_active(void) { return active; }
static bool pet_control_session_framed(const void *r) {
  assert(r == &g_uart_route || r == &g_usb_serial_jtag_route);
  return framed;
}
''').replace('assert(ticks==1);', 'assert(ticks==1); ++delays;')
    mock = mock.replace('writes[route]++;', r'''
 writes[route]++;
 if (!route && writes[route] == fail_write) return 0;
 if (max_write && length > max_write) length = max_write;
''').replace('drains[0]++;return ESP_OK;', 'drains[0]++;return drains[0]==fail_drain?-1:ESP_OK;')
    source = mock + 'static void usb_queue_all(' + production.split('int main(void){', 1)[0]
    source += r'''
static void fresh(void) {
  reset();
  delays = fail_write = fail_drain = max_write = 0;
  framed = active = true;
}
static void check(const char *line, unsigned bursts) {
  char prefix[22], expected[2048]; size_t n = strlen(line);
  assert(pet_control_prefix(prefix, line, &n));
  snprintf(expected, sizeof(expected), "%s%s\n", framed ? prefix : "", line);
  assert(!strcmp(wire[0], expected) && drains[0] == bursts && delays == bursts);
  assert(!pending_uart && !locks && takes == gives && !g_uart_control_prefix_queued);
}
int main(void) {
  char ack[600];
  for (unsigned seq = 0; seq < 725; ++seq) {
    unsigned offset = seq * 4092;
    unsigned chunk = seq == 724 ? 2963984 - offset : 4092;
    snprintf(ack, sizeof(ack),
      "{\"topic\":\"firmware/ack\",\"payload\":{\"transferId\":\"firmware-00000000-0000-0000-0000-000000000000\","
      "\"phase\":\"chunk\",\"ok\":true,\"receivedBytes\":%u,\"expectedBytes\":2963984,\"nextSequence\":%u,"
      "\"seq\":%u,\"chunkBytes\":%u,\"duplicate\":false,\"targetPartition\":\"ota_1\"}}",
      offset + chunk, seq + 1, seq, chunk);
    fresh(); active = false;
    transport_send_line(ack, &g_uart_route); check(ack, 3);
    fresh(); transport_send_line(ack, &g_uart_route); check(ack, 2);
  }
  puts("725 guarded ACKs, identical wire bytes, paced drains 2175 -> 1450");
  fresh(); max_write = 3; transport_send_line(ack, &g_uart_route); check(ack, 2);
  fresh(); framed = false; transport_send_line(ack, &g_uart_route); check(ack, 3);
  fresh(); transport_send_line(ack, &g_usb_serial_jtag_route);
  assert(!used[0] && drains[1] == 2 && !delays);
  fresh(); transport_send_line(ack, NULL); check(ack, 3);
  assert(drains[1] == 2 && native_calls == 1);
  fresh(); transport_send_audio_line(ack, &g_uart_route);
  assert(!drains[0] && used[0] == strlen(ack) + 1);
  fresh(); uint32_t session = pet_transport_audit_prepare(&g_transport_audit);
  assert(pet_transport_audit_arm(&g_transport_audit, session));
  transport_send_line(ack, &g_uart_route); check(ack, 3);
  assert(g_transport_audit.records[0].body_accepted == strlen(ack));
  assert(g_transport_audit.records[0].newline_accepted == 1);
  pet_transport_audit_disarm(&g_transport_audit);
  /* Never retry a partially sent body. A short prefix cannot authorize a body. */
  for (unsigned fail = 1; fail <= 4; ++fail) {
    fresh(); fail_write = fail; transport_send_line(ack, &g_uart_route);
    assert(used[0] < strlen(ack) + 22 && !g_uart_control_prefix_queued);
    assert((wire[0][used[0]-1] == '\n') == (fail != 4));
    if (fail == 1) assert(used[0] == 1);
    if (fail == 2) assert(used[0] == 22);
    if (fail == 3) assert(used[0] == 257);
  }
  fresh(); fail_drain = 1; transport_send_line(ack, &g_uart_route);
  assert(used[0] == 257 && wire[0][256] == '\n');
  /* Last eligible length uses exactly 256 wire bytes including LF. */
  size_t n = strlen(ack);
  memset(ack+n, ' ', sizeof(ack)-n);
  ack[490] = 0;
  fresh(); transport_send_line(ack, &g_uart_route); check(ack, 2);
  ack[490] = ' '; ack[491] = 0;
  fresh(); transport_send_line(ack, &g_uart_route); check(ack, 3);
  ack[n] = 0;
  memcpy(strstr(ack, "\"chunk\""), "\"begin\"", 7);
  fresh(); transport_send_line(ack, &g_uart_route); check(ack, 3);
  return 0;
}
'''
    host, exe = tmp_path / 'ack.c', tmp_path / 'ack'
    host.write_text(source)
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-fsanitize=address,undefined',
                    '-DPET_P4_SERIAL_CONTROL_INTEGRITY=1', '-DPET_P4_SERIAL_CONTROL_NEGOTIATED=1',
                    '-DPET_P4_UART_CONTROL_PACING=1', '-I', ROOT / 'main', host,
                    ROOT / 'main/pet_p4_transport_audit.c', '-o', exe], check=True)
    subprocess.run([str(exe)], check=True, timeout=10)
