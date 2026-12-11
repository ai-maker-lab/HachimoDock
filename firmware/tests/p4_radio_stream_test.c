#include "pet_p4_radio.c"
#include <assert.h>
#include "lwip/dns.h"
#include <arpa/inet.h>

static char response[65536];
static size_t response_len, response_pos, played;
static bool current, stall, reject_certificate, wifi = true;
static int64_t wifi_return_at, cancel_at;
static bool drop_on_pcm, short_connections;
static unsigned reconnects;
static pet_radio_error_t finished;
static radio_job_t next_job;
static const char *expected_host = RADIO_HOST;
static unsigned connections, first_timeout;
static unsigned resume_on_connection, recovery_start;
static size_t payload_start, session_samples;
static bool queued_job, delivery_waiting, stop_early = true;
static radio_job_t submitted_job;
static const radio_job_t station_job = {
  .endpoint = &qingting, .path = "/live/5021381/64k.mp3", .generation = 1, .live_stream = true,
};
static unsigned backpressure, loud;
static size_t prefetched;
static int64_t simulated_ms;

/* Optional multi-route script for HLS master/media/segment integration tests. */
typedef struct {
  const char *host;
  const char *path;
  const uint8_t *body;
  size_t len;
} scripted_route_t;
static scripted_route_t routes[16];
static unsigned route_count;
static unsigned aac_open_count, aac_close_count, aac_frames_decoded;

static const uint32_t adts_rates[13] = {
  96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350
};

esp_audio_err_t esp_aac_dec_open(void *cfg, uint32_t cfg_sz, void **dec_handle) {
  assert(cfg && cfg_sz == sizeof(esp_aac_dec_cfg_t) && dec_handle);
  const esp_aac_dec_cfg_t *c = cfg;
  assert(c->aac_plus_enable && !c->no_adts_header);
  static int dummy;
  *dec_handle = &dummy;
  ++aac_open_count;
  return ESP_AUDIO_ERR_OK;
}

esp_audio_err_t esp_aac_dec_decode(void *dec_handle, esp_audio_dec_in_raw_t *raw,
                                   esp_audio_dec_out_frame_t *frame, esp_audio_dec_info_t *dec_info) {
  assert(dec_handle && raw && frame && dec_info);
  unsigned flen = pet_adts_frame_length(raw->buffer, raw->len);
  if (!flen || flen > raw->len) return ESP_AUDIO_ERR_FAIL;
  unsigned sr_idx = (raw->buffer[2] >> 2) & 0x0Fu;
  unsigned ch = (((unsigned)raw->buffer[2] & 1u) << 2) | ((raw->buffer[3] >> 6) & 3u);
  if (ch == 0 || ch > 2) ch = 2;
  uint32_t rate = sr_idx < 13u ? adts_rates[sr_idx] : 44100u;
  if (rate > PET_RADIO_PCM_RATE) rate = 48000u;
  /* Emit 1024 stereo/mono PCM frames (or 2048 when testing HE-AAC chunking). */
  unsigned out_frames = 1024u;
  uint32_t out_bytes = out_frames * ch * 2u;
  if (frame->len < out_bytes) {
    frame->needed_size = out_bytes;
    return ESP_AUDIO_ERR_BUFF_NOT_ENOUGH;
  }
  int16_t *pcm = (int16_t *)frame->buffer;
  for (unsigned i = 0; i < out_frames * ch; ++i)
    pcm[i] = ((i / ch) & 1u) ? 1200 : -1200;
  raw->consumed = flen;
  frame->decoded_size = out_bytes;
  dec_info->sample_rate = rate;
  dec_info->channel = (uint8_t)ch;
  dec_info->bits_per_sample = 16;
  ++aac_frames_decoded;
  return ESP_AUDIO_ERR_OK;
}

esp_audio_err_t esp_aac_dec_close(void *dec_handle) {
  assert(dec_handle);
  ++aac_close_count;
  return ESP_AUDIO_ERR_OK;
}

bool pet_p4_miniapp_clock_snapshot(uint64_t now, uint64_t *utc, int32_t *offset, uint32_t *age) {
  *utc = 1704067200000ULL + now;
  *offset = 0;
  *age = 0;
  return true;
}
int64_t esp_timer_get_time(void) { return simulated_ms * 1000; }
void vTaskDelay(int ticks) { simulated_ms += ticks; }
bool pet_device_wifi_online(void) {
  return wifi || (wifi_return_at && simulated_ms >= wifi_return_at);
}
void pet_device_wifi_note_https(pet_wifi_https_stage_t stage, int error) {
  (void)stage;
  (void)error;
}
bool pet_p4_media_radio_current(uint32_t generation) {
  return current && generation == 1 && (!cancel_at || simulated_ms < cancel_at);
}
bool pet_p4_media_radio_has_pc_fallback(uint32_t generation) {
  (void)generation;
  return false;
}
bool pet_p4_media_radio_reconnecting(uint32_t generation) {
  if (!pet_p4_media_radio_current(generation)) return false;
  ++reconnects;
  return true;
}
void pet_p4_media_radio_finished(uint32_t generation, pet_radio_error_t error) {
  assert(generation == 1);
  finished = error;
}
pet_radio_write_t pet_p4_media_radio_write(uint32_t generation, const int16_t *pcm, size_t samples) {
  assert(generation == 1 && samples <= PET_RADIO_PCM_MAX);
  if (backpressure) {
    --backpressure;
    delivery_waiting = true;
    return PET_RADIO_BACKPRESSURE;
  }
  delivery_waiting = false;
  for (size_t i = 0; i < samples; ++i) {
    if (pcm[i] > 500 || pcm[i] < -500) ++loud;
  }
  played += samples;
  if (recovery_start) {
    session_samples += samples;
    unsigned session = connections - recovery_start;
    if (session == 3) current = false;
    else if (session == 1 || short_connections || session_samples >= RADIO_STABLE_SAMPLES) {
      wifi = false;
      wifi_return_at = now_ms() + 1500;
    }
  }
  if (drop_on_pcm) {
    drop_on_pcm = false;
    wifi = false;
    wifi_return_at = now_ms() + 1500;
  }
  if (stop_early && played >= 48000) current = false;
  return PET_RADIO_WRITTEN;
}

QueueHandle_t xQueueCreate(int depth, size_t size) { (void)depth; (void)size; return NULL; }
int xQueueReceive(QueueHandle_t q, void *data, int ticks) {
  (void)q;
  (void)ticks;
  if (!queued_job) return 0;
  queued_job = false;
  *(radio_job_t *)data = next_job;
  return pdTRUE;
}
int xQueueOverwrite(QueueHandle_t q, const void *data) {
  assert(q);
  submitted_job = *(const radio_job_t *)data;
  return pdTRUE;
}
void vQueueDelete(QueueHandle_t q) { (void)q; }
int xTaskCreate(void (*fn)(void *), const char *name, int stack, void *arg, int priority, void *handle) {
  (void)fn; (void)name; (void)stack; (void)arg; (void)priority; (void)handle;
  return 0;
}
void vTaskDelete(void *task) { (void)task; }

esp_tls_t *esp_tls_init(void) {
  static esp_tls_t tls;
  if (++connections == resume_on_connection) {
    stall = false;
    response_pos = 0;
  }
  if (recovery_start) {
    response_pos = session_samples = 0;
    wifi = true;
    wifi_return_at = 0;
  }
  return &tls;
}
esp_err_t esp_tls_get_error_handle(esp_tls_t *tls, esp_tls_error_handle_t *handle) {
  assert(tls);
  static int error = ESP_ERR_ESP_TLS_CONNECTION_TIMEOUT;
  *handle = &error;
  return ESP_OK;
}
esp_err_t esp_tls_get_and_clear_last_error(esp_tls_error_handle_t handle, int *code, int *flags) {
  (void)code;
  *flags = reject_certificate ? 1 : 0;
  return *handle;
}
int esp_tls_conn_new_async(const char *host, int length, int port,
                          const esp_tls_cfg_t *cfg, esp_tls_t *tls) {
  assert(tls && length == (int)strlen(host) && port == 443 && cfg->non_block);
  if (route_count > 0) {
    assert(!strcmp(host, "8.8.4.4") && cfg->common_name && !cfg->skip_common_name &&
           !cfg->cacert_buf && cfg->crt_bundle_attach);
  } else if (!strcmp(expected_host, RADIO_HOST)) {
    assert(!strcmp(host, RADIO_HOST) && cfg->cacert_buf && cfg->cacert_bytes == 914);
  } else {
    assert(!strcmp(host, "8.8.4.4") && !strcmp(cfg->common_name, expected_host));
    assert(!cfg->skip_common_name && !cfg->cacert_buf && cfg->crt_bundle_attach);
  }
  if (reject_certificate) return -1;
  if (connections == first_timeout) return 0;
  return 1;
}
ssize_t esp_tls_conn_read(esp_tls_t *tls, void *out, size_t max) {
  assert(tls);
  if (stall) return ESP_TLS_ERR_SSL_WANT_READ;
  if (recovery_start && response_pos == response_len) response_pos = payload_start;
  size_t n = response_len - response_pos;
  if (n > max) n = max;
  if (route_count == 0 && n > 17) n = 17;
  if (delivery_waiting) prefetched += n;
  memcpy(out, response + response_pos, n);
  response_pos += n;
  return n;
}
ssize_t esp_tls_conn_write(esp_tls_t *tls, const void *data, size_t bytes) {
  assert(tls && bytes && strstr(data, "User-Agent: HachimoDock-Radio/1.0\r\n") &&
         strstr(data, "Icy-MetaData: 0\r\n"));
  if (route_count > 0) {
    bool matched = false;
    for (unsigned i = 0; i < route_count; ++i) {
      char req_line[300], host_line[160];
      snprintf(req_line, sizeof(req_line), "GET %s HTTP/1.1\r\n", routes[i].path);
      snprintf(host_line, sizeof(host_line), "Host: %s\r\n", routes[i].host);
      if (strstr(data, req_line) && strstr(data, host_line)) {
        assert(routes[i].len <= sizeof(response));
        memcpy(response, routes[i].body, routes[i].len);
        response_len = routes[i].len;
        response_pos = 0;
        matched = true;
        break;
      }
    }
    if (!matched) {
      const char *nf = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
      response_len = strlen(nf);
      memcpy(response, nf, response_len);
      response_pos = 0;
    }
    return bytes;
  }
  char header[150];
  snprintf(header, sizeof(header), "Host: %s\r\n", expected_host);
  assert(strstr(data, header));
  return bytes;
}
void esp_tls_conn_destroy(esp_tls_t *tls) { assert(tls); }

static const char *dns_address = "8.8.4.4";
int tcpip_try_callback(void (*fn)(void *), void *context) { fn(context); return ERR_OK; }
err_t dns_gethostbyname_addrtype(const char *host, ip_addr_t *address,
    void (*done)(const char *,const ip_addr_t *,void *), void *context, unsigned type) {
  (void)done; (void)context;
  if (route_count == 0) assert(!strcmp(host, expected_host));
  assert(type == LWIP_DNS_ADDRTYPE_IPV4);
  assert(inet_pton(AF_INET, dns_address, address) == 1);
  return ERR_OK;
}
esp_err_t esp_crt_bundle_attach(void *cfg) { assert(cfg); return ESP_OK; }
esp_err_t esp_tls_get_conn_state(esp_tls_t *tls, esp_tls_conn_state_t *state) {
  assert(tls);
  *state = ESP_TLS_CONNECTING;
  return ESP_OK;
}

static radio_stream_t *open_response(const char *headers) {
  radio_stream_t *s = calloc(1, sizeof(*s));
  assert(s);
  s->generation = 1;
  current = true;
  response_len = strlen(headers);
  memcpy(response, headers, response_len);
  response_pos = 0;
  assert(connect_stream(s, &station_job));
  return s;
}

static size_t read_file_bytes(const char *path, uint8_t *buf, size_t max) {
  FILE *file = fopen(path, "rb");
  assert(file && fseek(file, 0, SEEK_END) == 0);
  long length = ftell(file);
  assert(length > 0 && (size_t)length <= max && fseek(file, 0, SEEK_SET) == 0);
  assert(fread(buf, 1, (size_t)length, file) == (size_t)length);
  fclose(file);
  return (size_t)length;
}

static size_t build_http_response(uint8_t *out, size_t cap, const char *ct,
                                  const uint8_t *body, size_t body_len) {
  int hlen = snprintf((char *)out, cap,
                      "HTTP/1.1 200 OK\r\nContent-Type: %s\r\nContent-Length: %zu\r\n\r\n",
                      ct, body_len);
  assert(hlen > 0 && (size_t)hlen + body_len <= cap);
  memcpy(out + hlen, body, body_len);
  return (size_t)hlen + body_len;
}

static void finite_fixture(const char *path, const char *type, int kind) {
  uint8_t body[32768];
  size_t length = read_file_bytes(path, body, sizeof(body));
  char header[160];
  snprintf(header, sizeof(header), "HTTP/1.1 200 OK\r\nContent-Type: %s\r\nContent-Length: %zu\r\n\r\n",
           type, length);
  radio_stream_t *s = open_response(header);
  size_t header_len = response_len;
  assert(header_len + length <= sizeof(response));
  memcpy(response + response_len, body, length);
  response_len += length;
  stop_early = false;
  played = 0;
  pet_radio_error_t error = PET_RADIO_SOURCE_FAILED;
  assert(read_headers(s, false, &error));
  pet_radio_error_t res = kind == 1 ? decode_wav(s)
                        : kind == 2 ? decode_aac(s, false)
                        : decode_mp3(s, false);
  assert(res == PET_RADIO_COMPLETE);
  if (kind == 1) assert(played == 11998);
  else if (kind == 2) assert(played >= 10000 && aac_frames_decoded > 0);
  else assert(played >= 12000 && played <= 16000);
  assert(response_pos == response_len);
  aac_close(s);
  free(s);

  s = open_response(header);
  response_len = header_len + length - 17;
  played = 0;
  assert(read_headers(s, false, &error));
  res = kind == 1 ? decode_wav(s)
      : kind == 2 ? decode_aac(s, false)
      : decode_mp3(s, false);
  assert(res == PET_RADIO_SOURCE_FAILED);
  aac_close(s);
  free(s);
  stop_early = true;
}

static void test_hls_unit_and_integration(const char *aac_path, const char *ts_path) {
  /* 1. URI resolution & scheme enforcement */
  pet_wifi_endpoint_t base, out;
  assert(pet_wifi_endpoint_parse("https://live.xmcdn.com/live/93/64.m3u8?v=1", &base));
  assert(pet_hls_resolve_uri(&base, "http://broadcast.tx.xmcdn.com/live/seg1.aac", &out));
  assert(!strcmp(out.host, "broadcast.tx.xmcdn.com") && !strcmp(out.path, "/live/seg1.aac"));
  assert(pet_hls_resolve_uri(&base, "//ls-hw-ot.qtfm.cn/live/1.aac", &out));
  assert(!strcmp(out.host, "ls-hw-ot.qtfm.cn") && !strcmp(out.path, "/live/1.aac"));
  assert(pet_hls_resolve_uri(&base, "/abs/2.ts", &out));
  assert(!strcmp(out.host, "live.xmcdn.com") && !strcmp(out.path, "/abs/2.ts"));
  assert(pet_hls_resolve_uri(&base, "seg3.ts?tx=1", &out));
  assert(!strcmp(out.host, "live.xmcdn.com") && !strcmp(out.path, "/live/93/seg3.ts?tx=1"));
  assert(!pet_hls_resolve_uri(&base, "file:///etc/passwd", &out));
  assert(!pet_hls_resolve_uri(&base, "ftp://example.com/a.aac", &out));
  assert(!pet_hls_resolve_uri(&base, "http://192.168.1.1/seg.aac", &out));

  /* 2. Encrypted HLS (#EXT-X-KEY) and fMP4 (#EXT-X-MAP) rejection */
  pet_hls_playlist_t pl;
  const char *enc_m3u8 = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://a.example/k\"\nseg1.ts\n";
  assert(pet_hls_parse_playlist(enc_m3u8, strlen(enc_m3u8), &base, 0, &pl) == PET_HLS_PARSE_UNSUPPORTED);
  const char *fmp4_m3u8 = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\nseg1.m4s\n";
  assert(pet_hls_parse_playlist(fmp4_m3u8, strlen(fmp4_m3u8), &base, 0, &pl) == PET_HLS_PARSE_UNSUPPORTED);
  const char *none_m3u8 = "#EXTM3U\n#EXT-X-KEY:METHOD=NONE\nseg1.aac\n#EXT-X-ENDLIST\n";
  assert(pet_hls_parse_playlist(none_m3u8, strlen(none_m3u8), &base, 0, &pl) == PET_HLS_PARSE_OK);
  assert(pl.count == 1 && pl.endlist);

  /* 3. Master playlist picks audio-only / lowest-bandwidth variant */
  const char *master =
    "#EXTM3U\n"
    "#EXT-X-STREAM-INF:BANDWIDTH=320000,CODECS=\"avc1.42e01e,mp4a.40.2\"\n"
    "high.m3u8\n"
    "#EXT-X-STREAM-INF:BANDWIDTH=64000,CODECS=\"mp4a.40.5\"\n"
    "low_audio.m3u8\n";
  assert(pet_hls_parse_playlist(master, strlen(master), &base, 0, &pl) == PET_HLS_PARSE_OK);
  assert(pl.is_master && !strcmp(pl.master_variant.path, "/live/93/low_audio.m3u8"));

  /* 4. End-to-end Master -> Media VOD HLS playing ID3v2-prefixed raw ADTS (.aac via octet-stream)
   *    AND MPEG-TS (.ts via video/MP2T) across separate HTTPS CDN hosts! */
  uint8_t raw_aac[32768], raw_ts[65536];
  size_t aac_len = read_file_bytes(aac_path, raw_aac, sizeof(raw_aac));
  size_t ts_len = read_file_bytes(ts_path, raw_ts, sizeof(raw_ts));

  /* Prefix a valid 16-byte ID3v2.3 tag onto the ADTS segment (Apple RFC 8216 packed audio). */
  uint8_t id3_aac[32768 + 16];
  const uint8_t id3_hdr[16] = {'I','D','3', 3, 0, 0, 0, 0, 0, 6, 'P','R','I','V', 0, 0};
  memcpy(id3_aac, id3_hdr, sizeof(id3_hdr));
  memcpy(id3_aac + sizeof(id3_hdr), raw_aac, aac_len);
  size_t id3_aac_len = sizeof(id3_hdr) + aac_len;

  static uint8_t r_master[2048], r_media[2048], r_seg1[40000], r_seg2[65536];
  const char *master_body =
    "#EXTM3U\r\n"
    "#EXT-X-STREAM-INF:BANDWIDTH=64000\r\n"
    "/live/media.m3u8\r\n";
  const char *media_body =
    "#EXTM3U\r\n"
    "#EXT-X-TARGETDURATION:4\r\n"
    "#EXT-X-MEDIA-SEQUENCE:100\r\n"
    "#EXTINF:4.0,\r\n"
    "//cdn.audio.example/seg100.aac\r\n"
    "#EXTINF:4.0,\r\n"
    "http://ts.audio.example/hls/seg101.ts?tok=1\r\n"
    "#EXT-X-ENDLIST\r\n";
  size_t r_master_len = build_http_response(r_master, sizeof(r_master),
    "application/vnd.apple.mpegurl; charset=utf-8", (const uint8_t *)master_body, strlen(master_body));
  size_t r_media_len = build_http_response(r_media, sizeof(r_media),
    "application/x-mpegurl", (const uint8_t *)media_body, strlen(media_body));
  /* Serve seg1 as application/octet-stream (like ls-hw-ot.qtfm.cn!) and seg2 as video/MP2T (like sk.cri.cn!). */
  size_t r_seg1_len = build_http_response(r_seg1, sizeof(r_seg1),
    "application/octet-stream", id3_aac, id3_aac_len);
  size_t r_seg2_len = build_http_response(r_seg2, sizeof(r_seg2),
    "video/MP2T", raw_ts, ts_len);

  routes[0] = (scripted_route_t){"radio.example", "/master.m3u8", r_master, r_master_len};
  routes[1] = (scripted_route_t){"radio.example", "/live/media.m3u8", r_media, r_media_len};
  routes[2] = (scripted_route_t){"cdn.audio.example", "/seg100.aac", r_seg1, r_seg1_len};
  routes[3] = (scripted_route_t){"ts.audio.example", "/hls/seg101.ts?tok=1", r_seg2, r_seg2_len};
  route_count = 4;

  pet_wifi_endpoint_t ep;
  assert(pet_wifi_endpoint_parse("https://radio.example/master.m3u8", &ep));
  assert(pet_network_audio_submit_public(&ep, false, 1));
  next_job = submitted_job;
  stop_early = false;
  played = loud = 0;
  unsigned opens_before = aac_open_count, closes_before = aac_close_count;
  unsigned frames_before = aac_frames_decoded;
  finished = PET_RADIO_SOURCE_FAILED;
  current = queued_job = true;
  radio_task(NULL);
  assert(finished == PET_RADIO_COMPLETE);
  /* Single AAC handle reused across both segments and closed cleanly on exit. */
  assert(aac_open_count == opens_before + 1 && aac_close_count == closes_before + 1);
  assert(aac_frames_decoded >= frames_before + 16 && played >= 20000 && loud > 1000);

  route_count = 0;
  stop_early = true;
}

int main(int argc, char **argv) {
  assert(argc == 6);
  jobs = &submitted_job;
  assert(!pet_network_audio_submit(&qingting, "//unapproved.invalid/track", false, 1));
  assert(!pet_network_audio_submit(&qingting, "/track\r\nHost: unapproved.invalid", false, 1));
  assert(!pet_network_audio_submit(&qingting, "/track#fragment", false, 1));
  assert(!pet_network_audio_submit(&qingting, "/track", false, 0));
  assert(submitted_job.generation == 0);
  char source_path[] = "/track.wav";
  assert(pet_network_audio_submit(&qingting, source_path, false, 1));
  source_path[1] = 'x';
  assert(!strcmp(submitted_job.path, "/track.wav") && submitted_job.endpoint == &qingting);

  /* Preset 0 is now Ximalaya HLS (independent of lhttp.qingting.fm). */
  const pet_radio_station_t *p0 = pet_radio_station_at(0);
  assert(p0 && p0->cdn == PET_RADIO_CDN_XMCDN);
  assert(pet_radio_submit(p0, 2));
  assert(submitted_job.live_stream && submitted_job.generation == 2 &&
         !submitted_job.endpoint &&
         !strcmp(submitted_job.public_endpoint.host, "live.xmcdn.com") &&
         strstr(submitted_job.public_endpoint.path, "/64.m3u8") != NULL);

  /* Verify LS_QT and LHTTP_QT station routing too. */
  const pet_radio_station_t *ls = NULL, *mp3 = NULL;
  for (unsigned i = 0; pet_radio_station_at(i); ++i) {
    const pet_radio_station_t *st = pet_radio_station_at(i);
    if (!ls && st->cdn == PET_RADIO_CDN_LS_QT) ls = st;
    if (!mp3 && st->cdn == PET_RADIO_CDN_LHTTP_QT) mp3 = st;
  }
  assert(ls && mp3);
  assert(pet_radio_submit(ls, 3));
  assert(!submitted_job.endpoint && !strcmp(submitted_job.public_endpoint.host, "ls.qingting.fm"));
  assert(pet_radio_submit(mp3, 4));
  assert(submitted_job.endpoint == &qingting && strstr(submitted_job.path, "/64k.mp3") != NULL);

  finite_fixture(argv[2], "audio/mpeg", 0);
  finite_fixture(argv[3], "audio/wav", 1);
  finite_fixture(argv[4], "audio/aac; charset=binary", 2);
  test_hls_unit_and_integration(argv[4], argv[5]);

  played = loud = 0;
  FILE *file = fopen(argv[1], "rb");
  assert(file);
  radio_stream_t *s = open_response("HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\n"
                                   "Transfer-Encoding: chunked\r\n\r\n");
  payload_start = response_len;
  char chunk[219];
  size_t n;
  while ((n = fread(chunk, 1, sizeof(chunk), file))) {
    assert(response_len + n + 12 < sizeof(response));
    response_len += snprintf(response + response_len, sizeof(response) - response_len, "%zx\r\n", n);
    memcpy(response + response_len, chunk, n);
    response_len += n;
    memcpy(response + response_len, "\r\n", 2);
    response_len += 2;
  }
  fclose(file);
  pet_radio_error_t error = PET_RADIO_SOURCE_FAILED;
  assert(read_headers(s, true, &error) && s->chunked);
  backpressure = 2;
  decode_mp3(s, true);
  assert(played >= 48000 && played <= 49300 && loud > 1000 && !backpressure);
  assert(prefetched > 0);
  free(s);

  // The original connection stalls. The same generation resumes once with
  // a new connection and sends audio without requiring a second user action.
  unsigned resume_start = connections;
  resume_on_connection = resume_start + 2;
  next_job = station_job;
  current = stall = queued_job = true;
  response_pos = played = 0;
  radio_task(NULL);
  assert(connections == resume_start + 2 && played >= 48000);

  // The public transport uses the original HTTP/TLS hostname and the checked
  // numeric address. Recover from a Wi-Fi outage after starting a live stream.
  pet_wifi_endpoint_t endpoint;
  assert(pet_wifi_endpoint_parse("https://audio.example/radio", &endpoint));
  assert(pet_network_audio_submit_public(&endpoint, true, 1));
  next_job = submitted_job;
  expected_host = "audio.example";
  strcpy(endpoint.path, "/changed");
  assert(!strcmp(next_job.public_endpoint.path, "/radio"));
  drop_on_pcm = true;
  unsigned before_recovery = reconnects;
  unsigned before_drop = connections;
  resume_on_connection = before_drop + 2;
  current = queued_job = true;
  response_pos = played = 0;
  radio_task(NULL);
  assert(connections == before_drop + 2 && reconnects == before_recovery + 1 && played >= 48000);

  // Two outages in one session. Only the second connection delivers a full
  // stable window, so exactly one further recovery is admitted.
  recovery_start = connections;
  wifi = true;
  stop_early = false;
  current = queued_job = true;
  radio_task(NULL);
  assert(connections == recovery_start + 3 && played >= RADIO_STABLE_SAMPLES);
  recovery_start = connections;
  short_connections = true;
  current = queued_job = true;
  radio_task(NULL);
  assert(connections == recovery_start + 2 && finished == PET_RADIO_WIFI_DISCONNECTED);
  short_connections = false;
  recovery_start = 0;
  stop_early = true;
  wifi = false;
  wifi_return_at = 0;
  current = queued_job = true;
  cancel_at = now_ms() + 1000;
  unsigned before_cancel = connections;
  radio_task(NULL);
  assert(connections == before_cancel && now_ms() < cancel_at + 501);
  cancel_at = 0;

  current = queued_job = true;
  radio_task(NULL);
  assert(finished == PET_RADIO_WIFI_DISCONNECTED && connections == before_cancel);
  wifi = true;

  dns_address = "192.168.1.1";
  current = queued_job = true;
  radio_task(NULL);
  assert(finished == PET_RADIO_CONNECT_FAILED && connections == before_cancel);
  dns_address = "8.8.4.4";
  expected_host = RADIO_HOST;

  /* Top-level HLS is now accepted; top-level octet-stream, video/mp2t, and audio/ogg are rejected. */
  s = open_response("HTTP/1.1 200 OK\r\nContent-Type: application/vnd.apple.mpegurl\r\n\r\n");
  assert(read_headers(s, true, &error) && s->format == PET_NETWORK_AUDIO_HLS);
  free(s);
  s = open_response("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\r\n");
  assert(!read_headers(s, true, &error) && error == PET_RADIO_FORMAT_UNSUPPORTED);
  free(s);
  s = open_response("HTTP/1.1 200 OK\r\nContent-Type: video/mp2t\r\n\r\n");
  assert(!read_headers(s, true, &error) && error == PET_RADIO_FORMAT_UNSUPPORTED);
  free(s);
  s = open_response("HTTP/1.1 200 OK\r\nContent-Type: audio/ogg\r\n\r\n");
  assert(!read_headers(s, true, &error) && error == PET_RADIO_FORMAT_UNSUPPORTED);
  free(s);
  s = open_response("HTTP/1.1 302 Found\r\nLocation: https://elsewhere.invalid\r\n\r\n");
  assert(!read_headers(s, true, &error));
  free(s);
  s = open_response("HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nicy-metaint: 2048\r\n\r\n");
  assert(!read_headers(s, true, &error) && error == PET_RADIO_FORMAT_UNSUPPORTED);
  free(s);
  s = open_response("HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\n"
                    "Transfer-Encoding: chunked\r\n\r\n20001\r\n");
  assert(read_headers(s, true, &error));
  uint8_t output[128];
  assert(!read_body(s, output, sizeof(output)));
  free(s);

  s = open_response("");
  stall = true;
  int64_t start = now_ms();
  assert(!read_headers(s, true, &error));
  assert(now_ms() - start >= RADIO_PROGRESS_MS && now_ms() - start <= RADIO_PROGRESS_MS + 11);
  free(s);
  stall = false;

  const unsigned before = connections;
  first_timeout = before + 1;
  s = open_response("");
  assert(connections == before + 2);
  free(s);

  reject_certificate = true;
  s = calloc(1, sizeof(*s));
  assert(s);
  s->generation = 1;
  assert(!connect_stream(s, &station_job));
  assert(s->failure == PET_RADIO_CONNECT_FAILED && connections == before + 3);
  free(s);
}
