#include "pet_p4_radio.h"

#if PET_P4_SYSTEM_WIFI
#include "pet_p4_device_wifi.h"
#include "pet_p4_live_tls.h"
#include "pet_p4_radio_decode.h"
#include "pet_p4_radio_hls.h"
#include "pet_p4_radio_http.h"
#include "esp_aac_dec.h"
#include "esp_heap_caps.h"
#include "esp_timer.h"
#include "esp_tls.h"
#include "esp_tls_errors.h"
#include "freertos/FreeRTOS.h"
#include "freertos/queue.h"
#include "freertos/task.h"
#include <stdio.h>
#include <time.h>

#define RADIO_HOST "lhttp.qingting.fm"
#define RADIO_CONNECT_MS 4500
#define RADIO_PROGRESS_MS 4500
#define RADIO_STABLE_SAMPLES (60u * PET_RADIO_PCM_RATE)
#define RADIO_WIFI_RECOVERY_MS 30000
#define RADIO_FINITE_MAX_BYTES (256u * 1024u * 1024u)
#define RADIO_RECEIVE_BYTES (32 * 1024)
#define RADIO_INPUT_BYTES 8192
#define RADIO_DECODE_LOOKAHEAD 2048
#define RADIO_DECODED_SAMPLES 8192
#define RADIO_INVALID_BYTES (64u * 1024u)

#define MINIMP3_ONLY_MP3
#define MINIMP3_NO_SIMD
#define MINIMP3_IMPLEMENTATION
#include "radio_vendor/minimp3.h"

static const uint8_t radio_root_ca[] = {
#include "pet_p4_radio_root.inc"
};
static const pet_network_audio_endpoint_t qingting = {
  RADIO_HOST, radio_root_ca, sizeof(radio_root_ca),
};

static const pet_radio_station_t stations[] = {
#include "pet_p4_radio_catalog.inc"
};

const pet_radio_station_t *pet_radio_station_at(unsigned index) {
  return index < sizeof(stations) / sizeof(stations[0]) ? &stations[index] : NULL;
}

const pet_radio_station_t *pet_radio_station_find(const char *id) {
  for (unsigned i = 0; i < sizeof(stations) / sizeof(stations[0]); ++i)
    if (!strcmp(stations[i].id, id)) return &stations[i];
  return NULL;
}

typedef struct {
  const pet_network_audio_endpoint_t *endpoint;
  pet_wifi_endpoint_t public_endpoint;
  char path[160];
  uint32_t generation;
  bool live_stream;
} radio_job_t;

typedef struct {
  esp_tls_t *tls;
  uint32_t generation;
  pet_radio_error_t failure;
  pet_radio_error_t seg_error;
  int64_t deadline;
  bool chunked, chunk_crlf, received_http, io_interrupted;
  bool bounded, body_complete, delivered, wifi_lost;
  bool mp3_ready;
  uint32_t remaining, body_bytes, body_limit, delivered_samples;
  unsigned chunk_remaining;
  pet_network_audio_format_t format;
  size_t pos, received;
  bool receive_ended;
  int receive_error;
  uint8_t receive[RADIO_RECEIVE_BYTES];
  char line[PET_RADIO_HEADER_MAX];
  uint8_t input[RADIO_INPUT_BYTES];
  size_t aac_buf_len, aac_invalid;
  uint32_t aac_id3_skip;
  size_t mp3_buf_len, mp3_invalid;
  void *aac;
  mp3dec_t decoder;
  int16_t decoded[RADIO_DECODED_SAMPLES];
  int16_t pcm[PET_RADIO_PCM_MAX];
  pet_radio_resampler_t resampler;
  char hls_buf[PET_HLS_PLAYLIST_MAX + 1];
  pet_hls_playlist_t hls_playlist;
  pet_ts_demux_t ts_demux;
  char hls_last_path[sizeof(((pet_wifi_endpoint_t *)0)->path)];
} radio_stream_t;

static QueueHandle_t jobs;

static int64_t now_ms(void) {
  return esp_timer_get_time() / 1000;
}

static bool live(radio_stream_t *s) {
  if (!pet_device_wifi_online()) s->wifi_lost = true;
  return !s->wifi_lost && pet_p4_media_radio_current(s->generation);
}

static bool live_connection(void *context) {
  return live(context);
}

static void poll_delay(void) {
  vTaskDelay(pdMS_TO_TICKS(10) + 1);
}

static bool waitable(ssize_t result) {
  return result == ESP_TLS_ERR_SSL_WANT_READ || result == ESP_TLS_ERR_SSL_WANT_WRITE;
}

static void reset_http_connection(radio_stream_t *s) {
  if (s->tls) {
    esp_tls_conn_destroy(s->tls);
    s->tls = NULL;
  }
  s->chunked = s->chunk_crlf = s->received_http = false;
  s->bounded = s->body_complete = s->receive_ended = false;
  s->remaining = s->body_bytes = s->body_limit = 0;
  s->chunk_remaining = 0;
  s->format = PET_NETWORK_AUDIO_UNKNOWN;
  s->pos = s->received = 0;
  s->receive_error = 0;
}

static void aac_close(radio_stream_t *s) {
  if (s->aac) {
    esp_aac_dec_close(s->aac);
    s->aac = NULL;
  }
}

static bool aac_open(radio_stream_t *s) {
  if (s->aac) return true;
  esp_aac_dec_cfg_t cfg = ESP_AAC_DEC_CONFIG_DEFAULT();
  cfg.aac_plus_enable = true;
  if (esp_aac_dec_open(&cfg, sizeof(cfg), &s->aac) != ESP_AUDIO_ERR_OK || !s->aac) {
    s->aac = NULL;
    return false;
  }
  return true;
}

/* Retain unread HTTP bytes while the PCM output is full. The stream lives
 * in PSRAM and only the radio worker reads or writes it. */
static bool receive_available(radio_stream_t *s) {
  if (s->receive_ended) return false;
  if (s->pos == s->received || s->pos >= sizeof(s->receive) / 2) {
    s->received -= s->pos;
    memmove(s->receive, s->receive + s->pos, s->received);
    s->pos = 0;
  }
  if (s->received == sizeof(s->receive)) return false;

  ssize_t n = esp_tls_conn_read(s->tls, s->receive + s->received,
                                sizeof(s->receive) - s->received);
  if (n > 0) {
    if (!s->received_http) {
      s->received_http = true;
      pet_device_wifi_note_https(PET_WIFI_HTTPS_READY, 0);
    }
    s->received += (size_t)n;
    return true;
  }
  if (!waitable(n)) {
    s->receive_ended = true;
    s->receive_error = (int)n;
  }
  return false;
}

static bool fill(radio_stream_t *s) {
  if (s->pos < s->received) return true;
  while (!s->receive_ended && now_ms() < s->deadline && live(s)) {
    if (receive_available(s)) return true;
    if (s->receive_ended) break;
    poll_delay();
  }
  if (live(s) && !(s->receive_ended && s->receive_error == 0 && !s->bounded && !s->chunked)) {
    s->io_interrupted = true;
    pet_device_wifi_note_https(PET_WIFI_HTTPS_IO, s->receive_error);
  }
  return false;
}

static int read_byte(radio_stream_t *s) {
  return fill(s) ? s->receive[s->pos++] : -1;
}

static int read_line(radio_stream_t *s, size_t limit) {
  for (size_t i = 0; i < limit; ++i) {
    int byte = read_byte(s);
    if (byte == '\r') {
      if (read_byte(s) != '\n') return -1;
      s->line[i] = 0;
      return (int)i;
    }
    if (byte < 32 && byte != '\t') return -1;
    s->line[i] = (char)byte;
  }
  return -1;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static bool connect_endpoint(radio_stream_t *s, const pet_network_audio_endpoint_t *pinned,
                             const char *pinned_path, const pet_wifi_endpoint_t *pub,
                             bool live_stream) {
  /* TLS uses the system UTC clock set by SNTP. No credentials or redirects. */
  s->failure = PET_RADIO_CLOCK_UNAVAILABLE;
  const int64_t clock_deadline = now_ms() + RADIO_CONNECT_MS;
  while (time(NULL) < 1577836800 && live(s) && now_ms() < clock_deadline) poll_delay();
  if (!live(s) || time(NULL) < 1577836800) return false;
  const esp_tls_cfg_t config = {
    .non_block = true,
    .timeout_ms = RADIO_CONNECT_MS,
    .cacert_buf = pinned ? pinned->ca : NULL,
    .cacert_bytes = pinned ? pinned->ca_bytes : 0,
  };
  s->failure = PET_RADIO_CONNECT_FAILED;
  const int64_t deadline = now_ms() + (pet_p4_media_radio_has_pc_fallback(s->generation)
    ? RADIO_CONNECT_MS : RADIO_CONNECT_MS * 2 + 300);
  const char *host = pinned ? pinned->host : pub->host;
  const char *path = pinned ? pinned_path : pub->path;
  if (pinned) {
    s->tls = pet_live_tls_connect(host, &config, deadline, live_connection, s);
  } else {
#ifdef ESP_PLATFORM
    s->tls = pet_live_tls_connect_public(host, &config, deadline, live_connection, s);
#endif
  }
  if (!s->tls) return false;

  s->failure = PET_RADIO_REQUEST_FAILED;
  char request[640];
  int len = snprintf(request, sizeof(request),
                     "GET %s HTTP/1.1\r\nHost: %s\r\nUser-Agent: HachimoDock-Radio/1.0\r\nAccept: %s\r\n"
                     "Accept-Encoding: identity\r\nIcy-MetaData: 0\r\nConnection: close\r\n\r\n",
                     path, host,
                     live_stream
                       ? "audio/mpeg, audio/aac, audio/x-aac, application/vnd.apple.mpegurl, application/x-mpegurl"
                       : "audio/mpeg, audio/aac, audio/x-aac, application/vnd.apple.mpegurl, application/x-mpegurl, audio/wav, audio/x-wav, video/mp2t, */*;q=0.1");
  if (len < 0 || len >= (int)sizeof(request)) return false;
  s->deadline = now_ms() + RADIO_PROGRESS_MS;
  int sent = 0;
  while (sent < len && now_ms() < s->deadline && live(s)) {
    ssize_t n = esp_tls_conn_write(s->tls, request + sent, len - sent);
    if (n > 0) sent += (int)n;
    else if (waitable(n)) poll_delay();
    else return false;
  }
  return sent == len;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static bool connect_stream(radio_stream_t *s, const radio_job_t *job) {
  return connect_endpoint(s, job->endpoint, job->path, &job->public_endpoint, job->live_stream);
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static bool read_headers_mode(radio_stream_t *s, bool live_stream, bool segment,
                              pet_radio_error_t *error) {
  int n = read_line(s, sizeof(s->line) - 2);
  if (n < 0 || !pet_radio_http_ok_status(s->line)) return false;
  size_t remaining = sizeof(s->line) - (size_t)n - 2;
  pet_radio_http_t headers = {0};
  while (remaining >= 2) {
    n = read_line(s, remaining - 1);
    if (n < 0) return false;
    if (!n) {
      if (headers.chunked && headers.has_length) return false;
      s->chunked = headers.chunked;
      s->bounded = headers.has_length;
      s->remaining = headers.length;
      s->format = headers.format;
      if (segment) {
        s->body_limit = PET_HLS_SEGMENT_MAX_BYTES;
        if (s->bounded && s->remaining > s->body_limit) return false;
        if (!headers.invalid &&
            (headers.format == PET_NETWORK_AUDIO_AAC ||
             headers.format == PET_NETWORK_AUDIO_MP3 ||
             headers.format == PET_NETWORK_AUDIO_TS ||
             headers.format == PET_NETWORK_AUDIO_OCTET))
          return true;
        *error = PET_RADIO_FORMAT_UNSUPPORTED;
        return false;
      }
      if (headers.format == PET_NETWORK_AUDIO_HLS) {
        s->body_limit = PET_HLS_PLAYLIST_MAX;
        if (s->bounded && s->remaining > s->body_limit) return false;
        if (!headers.invalid) return true;
        *error = PET_RADIO_FORMAT_UNSUPPORTED;
        return false;
      }
      s->body_limit = live_stream ? 0 : RADIO_FINITE_MAX_BYTES;
      if (s->body_limit && s->remaining > s->body_limit) return false;
      const bool live_ok = headers.format == PET_NETWORK_AUDIO_MP3 ||
                           headers.format == PET_NETWORK_AUDIO_AAC;
      const bool finite_ok = (live_ok || headers.format == PET_NETWORK_AUDIO_WAV) &&
                             (headers.has_length || headers.chunked);
      if (!headers.invalid && (live_stream ? live_ok : finite_ok))
        return true;
      *error = PET_RADIO_FORMAT_UNSUPPORTED;
      return false;
    }
    remaining -= (size_t)n + 2;
    pet_radio_http_header(&headers, s->line);
  }
  return false;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static bool read_headers(radio_stream_t *s, bool live_stream, pet_radio_error_t *error) {
  return read_headers_mode(s, live_stream, false, error);
}

static size_t read_body(radio_stream_t *s, uint8_t *out, size_t capacity) {
  if (s->body_complete) return 0;
  if (s->bounded && !s->remaining) {
    s->body_complete = true;
    return 0;
  }
  if (s->chunked && !s->chunk_remaining) {
    if (s->chunk_crlf && (read_byte(s) != '\r' || read_byte(s) != '\n')) return 0;
    if (read_line(s, 16) < 0 || !pet_radio_http_chunk_size(s->line, &s->chunk_remaining)) return 0;
    if (!s->chunk_remaining) {
      s->body_complete = read_line(s, 2) == 0;
      return 0;
    }
    s->chunk_crlf = true;
  }
  if (!fill(s)) {
    if (!s->bounded && !s->chunked && s->receive_ended && s->receive_error == 0)
      s->body_complete = true;
    return 0;
  }
  size_t n = s->received - s->pos;
  if (n > capacity) n = capacity;
  if (s->bounded) {
    if (n > s->remaining) n = s->remaining;
    s->remaining -= n;
    s->body_complete = s->remaining == 0;
  }
  if (s->chunked) {
    if (n > s->chunk_remaining) n = s->chunk_remaining;
    s->chunk_remaining -= n;
  }
  if (s->body_limit) {
    if (n > s->body_limit - s->body_bytes) {
      s->body_complete = false;
      return 0;
    }
    s->body_bytes += n;
  }
  memcpy(out, s->receive + s->pos, n);
  s->pos += n;
  return n;
}

static bool deliver(radio_stream_t *s, size_t samples) {
  while (live(s)) {
    pet_radio_write_t result = pet_p4_media_radio_write(s->generation, s->pcm, samples);
    if (result == PET_RADIO_WRITTEN) {
      s->delivered = true;
      if (s->delivered_samples < RADIO_STABLE_SAMPLES)
        s->delivered_samples += (uint32_t)samples;
      s->deadline = now_ms() + RADIO_PROGRESS_MS;
      return true;
    }
    if (result == PET_RADIO_CANCELLED) return false;
    if (now_ms() >= s->deadline) return false;
    receive_available(s);
    poll_delay();
  }
  return false;
}

static bool deliver_resampled(radio_stream_t *s, const int16_t *pcm, int frames,
                              int channels, int rate) {
  if (frames <= 0 || (channels != 1 && channels != 2) ||
      rate < 8000 || rate > PET_RADIO_PCM_RATE)
    return false;
  while (frames > 0) {
    int chunk = frames > 1024 ? 1024 : frames;
    size_t samples = pet_radio_resample(&s->resampler, pcm, chunk, channels, rate, s->pcm);
    if (!samples || !deliver(s, samples)) return false;
    pcm += (size_t)chunk * (size_t)channels;
    frames -= chunk;
  }
  return true;
}

static bool mp3_feed_bytes(radio_stream_t *s, const uint8_t *data, size_t len, bool flush_eof) {
  if (!s->mp3_ready) {
    mp3dec_init(&s->decoder);
    s->mp3_ready = true;
  }
  size_t off = 0;
  for (;;) {
    if (off < len && s->mp3_buf_len < sizeof(s->input)) {
      size_t take = sizeof(s->input) - s->mp3_buf_len;
      if (take > len - off) take = len - off;
      memcpy(s->input + s->mp3_buf_len, data + off, take);
      s->mp3_buf_len += take;
      off += take;
    }
    if (!s->mp3_buf_len) break;
    if (!flush_eof && s->mp3_buf_len < RADIO_DECODE_LOOKAHEAD) {
      if (off < len) continue;
      break;
    }
    mp3dec_frame_info_t info = {0};
    int frames = mp3dec_decode_frame(&s->decoder, s->input, (int)s->mp3_buf_len, s->decoded, &info);
    size_t consumed = info.frame_bytes > 0 && info.frame_offset < info.frame_bytes
      ? (size_t)info.frame_bytes
      : (s->mp3_buf_len < RADIO_DECODE_LOOKAHEAD
         ? s->mp3_buf_len
         : s->mp3_buf_len - RADIO_DECODE_LOOKAHEAD + 512);
    if (frames > 0 && info.layer == 3) {
      if (!deliver_resampled(s, s->decoded, frames, info.channels, info.hz)) {
        s->seg_error = PET_RADIO_SOURCE_FAILED;
        return false;
      }
      s->mp3_invalid = 0;
    } else if ((s->mp3_invalid += consumed) >= RADIO_INVALID_BYTES) {
      s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
      return false;
    }
    s->mp3_buf_len -= consumed;
    memmove(s->input, s->input + consumed, s->mp3_buf_len);
  }
  return true;
}

static pet_radio_error_t decode_mp3(radio_stream_t *s, bool live_stream) {
  s->mp3_buf_len = s->mp3_invalid = 0;
  s->mp3_ready = false;
  s->seg_error = PET_RADIO_SOURCE_FAILED;
  s->deadline = now_ms() + RADIO_PROGRESS_MS;
  uint8_t chunk[2048];
  while (live(s) && now_ms() < s->deadline) {
    size_t bytes = read_body(s, chunk, sizeof(chunk));
    if (!bytes) {
      if (!s->body_complete) return PET_RADIO_SOURCE_FAILED;
      if (!mp3_feed_bytes(s, NULL, 0, true)) return s->seg_error;
      break;
    }
    if (!mp3_feed_bytes(s, chunk, bytes, false)) return s->seg_error;
  }
  return !live_stream && s->body_complete && !s->mp3_buf_len && s->delivered
    ? PET_RADIO_COMPLETE : PET_RADIO_SOURCE_FAILED;
}

static bool aac_feed_bytes(radio_stream_t *s, const uint8_t *data, size_t len, bool flush_eof) {
  if (!aac_open(s)) {
    s->seg_error = PET_RADIO_OUT_OF_MEMORY;
    return false;
  }
  size_t off = 0;
  for (;;) {
    while (off < len && s->aac_id3_skip > 0) {
      size_t drop = len - off < s->aac_id3_skip ? len - off : s->aac_id3_skip;
      off += drop;
      s->aac_id3_skip -= (uint32_t)drop;
    }
    if (off < len && s->aac_buf_len < sizeof(s->input)) {
      size_t take = sizeof(s->input) - s->aac_buf_len;
      if (take > len - off) take = len - off;
      memcpy(s->input + s->aac_buf_len, data + off, take);
      s->aac_buf_len += take;
      off += take;
    }
    bool progressed = false;
    while (s->aac_buf_len >= 7u) {
      if (s->aac_buf_len >= 10u && s->input[0] == 'I' &&
          s->input[1] == 'D' && s->input[2] == '3') {
        uint32_t id3 = pet_adts_id3v2_size(s->input, s->aac_buf_len);
        if (id3 > 0) {
          size_t drop = id3 < s->aac_buf_len ? (size_t)id3 : s->aac_buf_len;
          s->aac_id3_skip = id3 - (uint32_t)drop;
          s->aac_buf_len -= drop;
          memmove(s->input, s->input + drop, s->aac_buf_len);
          progressed = true;
          continue;
        }
      }
      unsigned flen = pet_adts_frame_length(s->input, s->aac_buf_len);
      if (!flen || flen > sizeof(s->input)) {
        size_t skip = 1;
        while (skip < s->aac_buf_len && s->input[skip] != 0xFFu && s->input[skip] != 'I') ++skip;
        s->aac_buf_len -= skip;
        memmove(s->input, s->input + skip, s->aac_buf_len);
        s->aac_invalid += skip;
        if (s->aac_invalid >= RADIO_INVALID_BYTES) {
          s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
          return false;
        }
        progressed = true;
        continue;
      }
      if (s->aac_buf_len < flen) break;

      esp_audio_dec_in_raw_t raw = {.buffer = s->input, .len = flen};
      esp_audio_dec_out_frame_t out = {
        .buffer = (uint8_t *)s->decoded,
        .len = sizeof(s->decoded),
      };
      esp_audio_dec_info_t info = {0};
      esp_audio_err_t ret = esp_aac_dec_decode(s->aac, &raw, &out, &info);
      size_t step = (raw.consumed > 0 && raw.consumed <= flen) ? raw.consumed : flen;
      if (ret == ESP_AUDIO_ERR_OK && out.decoded_size > 0) {
        if (info.bits_per_sample != 16 || (info.channel != 1 && info.channel != 2) ||
            info.sample_rate < 8000 || info.sample_rate > PET_RADIO_PCM_RATE) {
          s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
          return false;
        }
        int frames = (int)(out.decoded_size / ((uint32_t)info.channel * 2u));
        if (!deliver_resampled(s, s->decoded, frames, info.channel, (int)info.sample_rate)) {
          s->seg_error = PET_RADIO_SOURCE_FAILED;
          return false;
        }
        s->aac_invalid = 0;
      } else if (ret == ESP_AUDIO_ERR_BUFF_NOT_ENOUGH) {
        s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
        return false;
      } else {
        s->aac_invalid += step;
        if (s->aac_invalid >= RADIO_INVALID_BYTES) {
          s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
          return false;
        }
      }
      s->aac_buf_len -= step;
      memmove(s->input, s->input + step, s->aac_buf_len);
      progressed = true;
    }
    if (off >= len) {
      if (flush_eof) s->aac_buf_len = 0;
      break;
    }
    if (!progressed && s->aac_buf_len >= sizeof(s->input)) {
      s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
      return false;
    }
  }
  return true;
}

static pet_radio_error_t decode_aac(radio_stream_t *s, bool live_stream) {
  s->aac_buf_len = s->aac_invalid = 0;
  s->aac_id3_skip = 0;
  s->seg_error = PET_RADIO_SOURCE_FAILED;
  s->deadline = now_ms() + RADIO_PROGRESS_MS;
  uint8_t chunk[2048];
  while (live(s) && now_ms() < s->deadline) {
    size_t bytes = read_body(s, chunk, sizeof(chunk));
    if (!bytes) {
      if (!s->body_complete) return PET_RADIO_SOURCE_FAILED;
      if (!aac_feed_bytes(s, NULL, 0, true)) return s->seg_error;
      break;
    }
    if (!aac_feed_bytes(s, chunk, bytes, false)) return s->seg_error;
  }
  return !live_stream && s->body_complete && s->delivered
    ? PET_RADIO_COMPLETE : PET_RADIO_SOURCE_FAILED;
}

static bool hls_ts_emit(void *ctx, const uint8_t *data, size_t len,
                        pet_network_audio_format_t format) {
  radio_stream_t *s = ctx;
  if (format == PET_NETWORK_AUDIO_AAC) return aac_feed_bytes(s, data, len, false);
  if (format == PET_NETWORK_AUDIO_MP3) return mp3_feed_bytes(s, data, len, false);
  s->seg_error = PET_RADIO_FORMAT_UNSUPPORTED;
  return false;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static pet_radio_error_t read_hls_playlist_body(radio_stream_t *s, size_t *out_len) {
  size_t total = 0;
  s->deadline = now_ms() + RADIO_PROGRESS_MS;
  while (live(s) && now_ms() < s->deadline && !s->body_complete) {
    if (total >= PET_HLS_PLAYLIST_MAX) return PET_RADIO_RESPONSE_FAILED;
    size_t n = read_body(s, (uint8_t *)s->hls_buf + total, PET_HLS_PLAYLIST_MAX - total);
    if (!n) break;
    total += n;
  }
  if (!total || !s->body_complete) return PET_RADIO_RESPONSE_FAILED;
  s->hls_buf[total] = 0;
  *out_len = total;
  return PET_RADIO_COMPLETE;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static pet_radio_error_t fetch_hls_playlist(radio_stream_t *s, const pet_wifi_endpoint_t *ep,
                                            uint64_t min_seq) {
  reset_http_connection(s);
  if (!connect_endpoint(s, NULL, NULL, ep, true)) return s->failure;
  pet_radio_error_t err = PET_RADIO_RESPONSE_FAILED;
  if (!read_headers_mode(s, true, false, &err)) {
    reset_http_connection(s);
    return err;
  }
  if (s->format != PET_NETWORK_AUDIO_HLS) {
    reset_http_connection(s);
    return PET_RADIO_FORMAT_UNSUPPORTED;
  }
  size_t plen = 0;
  err = read_hls_playlist_body(s, &plen);
  reset_http_connection(s);
  if (err != PET_RADIO_COMPLETE) return err;
  pet_hls_parse_t parsed = pet_hls_parse_playlist(s->hls_buf, plen, ep, min_seq, &s->hls_playlist);
  if (parsed == PET_HLS_PARSE_UNSUPPORTED) return PET_RADIO_FORMAT_UNSUPPORTED;
  return parsed == PET_HLS_PARSE_OK ? PET_RADIO_COMPLETE : PET_RADIO_RESPONSE_FAILED;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static pet_radio_error_t play_hls_segment(radio_stream_t *s, const pet_wifi_endpoint_t *ep) {
  reset_http_connection(s);
  if (!connect_endpoint(s, NULL, NULL, ep, false)) return s->failure;
  pet_radio_error_t err = PET_RADIO_RESPONSE_FAILED;
  if (!read_headers_mode(s, false, true, &err)) return err;

  s->deadline = now_ms() + RADIO_PROGRESS_MS;
  uint8_t probe[512];
  size_t probe_len = 0;
  while (probe_len < sizeof(probe) && !s->body_complete && live(s) && now_ms() < s->deadline) {
    size_t n = read_body(s, probe + probe_len, sizeof(probe) - probe_len);
    if (!n) break;
    probe_len += n;
  }
  if (!probe_len) return PET_RADIO_SOURCE_FAILED;

  pet_network_audio_format_t kind = PET_NETWORK_AUDIO_UNKNOWN;
  if (s->format == PET_NETWORK_AUDIO_TS ||
      (probe[0] == 0x47u && (probe_len < 189u || probe[188] == 0x47u))) {
    kind = PET_NETWORK_AUDIO_TS;
  } else if (s->format == PET_NETWORK_AUDIO_AAC ||
             pet_adts_frame_length(probe, probe_len) > 0 ||
             pet_adts_id3v2_size(probe, probe_len) > 0) {
    kind = PET_NETWORK_AUDIO_AAC;
  } else if (s->format == PET_NETWORK_AUDIO_MP3 ||
             (probe_len >= 2u && probe[0] == 0xFFu && (probe[1] & 0xE0u) == 0xE0u)) {
    kind = PET_NETWORK_AUDIO_MP3;
  } else {
    return PET_RADIO_FORMAT_UNSUPPORTED;
  }

  s->seg_error = PET_RADIO_SOURCE_FAILED;
  s->aac_buf_len = s->aac_invalid = 0;
  s->aac_id3_skip = 0;
  s->mp3_buf_len = s->mp3_invalid = 0;
  if (kind == PET_NETWORK_AUDIO_TS) {
    pet_ts_demux_segment_reset(&s->ts_demux);
    if (!pet_ts_demux_feed(&s->ts_demux, probe, probe_len, hls_ts_emit, s))
      return s->seg_error;
  } else if (kind == PET_NETWORK_AUDIO_AAC) {
    if (!aac_feed_bytes(s, probe, probe_len, s->body_complete))
      return s->seg_error;
  } else {
    if (!mp3_feed_bytes(s, probe, probe_len, s->body_complete))
      return s->seg_error;
  }

  uint8_t chunk[1024];
  while (!s->body_complete && live(s) && now_ms() < s->deadline) {
    size_t n = read_body(s, chunk, sizeof(chunk));
    if (!n) break;
    bool ok = true;
    if (kind == PET_NETWORK_AUDIO_TS)
      ok = pet_ts_demux_feed(&s->ts_demux, chunk, n, hls_ts_emit, s);
    else if (kind == PET_NETWORK_AUDIO_AAC)
      ok = aac_feed_bytes(s, chunk, n, false);
    else
      ok = mp3_feed_bytes(s, chunk, n, false);
    if (!ok) return s->seg_error;
  }
  if (!s->body_complete) return PET_RADIO_SOURCE_FAILED;
  if (kind == PET_NETWORK_AUDIO_TS) {
    if (!s->ts_demux.has_audio) return PET_RADIO_FORMAT_UNSUPPORTED;
    if (s->ts_demux.audio_format == PET_NETWORK_AUDIO_AAC &&
        !aac_feed_bytes(s, NULL, 0, true))
      return s->seg_error;
    if (s->ts_demux.audio_format == PET_NETWORK_AUDIO_MP3 &&
        !mp3_feed_bytes(s, NULL, 0, true))
      return s->seg_error;
  } else if (kind == PET_NETWORK_AUDIO_AAC) {
    if (!aac_feed_bytes(s, NULL, 0, true)) return s->seg_error;
  } else {
    if (!mp3_feed_bytes(s, NULL, 0, true)) return s->seg_error;
  }
  return PET_RADIO_COMPLETE;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static void hls_sleep_ms(radio_stream_t *s, unsigned ms) {
  int64_t until = now_ms() + (int64_t)ms;
  while (live(s) && now_ms() < until) vTaskDelay(pdMS_TO_TICKS(50) + 1);
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static pet_radio_error_t play_hls(radio_stream_t *s, const radio_job_t *job) {
  pet_wifi_endpoint_t playlist_ep = {0};
  if (job->endpoint) {
    snprintf(playlist_ep.host, sizeof(playlist_ep.host), "%s", job->endpoint->host);
    snprintf(playlist_ep.path, sizeof(playlist_ep.path), "%s", job->path);
  } else {
    playlist_ep = job->public_endpoint;
  }

  size_t plen = 0;
  pet_radio_error_t err = read_hls_playlist_body(s, &plen);
  reset_http_connection(s);
  if (err != PET_RADIO_COMPLETE) return err;

  pet_hls_parse_t parsed = pet_hls_parse_playlist(s->hls_buf, plen, &playlist_ep, 0, &s->hls_playlist);
  if (parsed == PET_HLS_PARSE_UNSUPPORTED) return PET_RADIO_FORMAT_UNSUPPORTED;
  if (parsed != PET_HLS_PARSE_OK) return PET_RADIO_RESPONSE_FAILED;

  if (s->hls_playlist.is_master) {
    playlist_ep = s->hls_playlist.master_variant;
    err = fetch_hls_playlist(s, &playlist_ep, 0);
    if (err != PET_RADIO_COMPLETE) return err;
    if (s->hls_playlist.is_master) return PET_RADIO_FORMAT_UNSUPPORTED;
  }
  if (s->hls_playlist.count == 0) return PET_RADIO_RESPONSE_FAILED;

  pet_ts_demux_init(&s->ts_demux);
  s->hls_last_path[0] = 0;
  bool is_vod = s->hls_playlist.endlist;
  bool have_seq = false;
  uint64_t next_seq = 0;
  unsigned stale = 0;

  while (live(s)) {
    unsigned start = 0;
    unsigned count = s->hls_playlist.count;
    if (!count) {
      start = 0;
    } else if (!have_seq) {
      start = (!is_vod && count > 2u) ? (count - 2u) : 0u;
    } else if (is_vod) {
      start = 0;
    } else {
      uint64_t last_seq = s->hls_playlist.first_seq + count - 1u;
      if (next_seq >= s->hls_playlist.first_seq && next_seq <= last_seq) {
        start = (unsigned)(next_seq - s->hls_playlist.first_seq);
      } else if (s->hls_playlist.first_seq > next_seq || last_seq + 2u < next_seq) {
        start = count > 2u ? count - 2u : 0u;
      } else if (s->hls_last_path[0] &&
                 strcmp(s->hls_playlist.segments[count - 1u].path, s->hls_last_path) != 0) {
        start = count > 2u ? count - 2u : 0u;
        for (unsigned k = count; k > 0; --k) {
          if (!strcmp(s->hls_playlist.segments[k - 1u].path, s->hls_last_path)) {
            start = k;
            break;
          }
        }
      } else {
        start = count;
      }
    }

    unsigned skipped = 0;
    bool played_any = false;
    for (unsigned i = start; i < count && live(s); ++i) {
      pet_radio_error_t seg_err = play_hls_segment(s, &s->hls_playlist.segments[i]);
      reset_http_connection(s);
      if (seg_err == PET_RADIO_COMPLETE) {
        have_seq = true;
        next_seq = s->hls_playlist.first_seq + i + 1u;
        memcpy(s->hls_last_path, s->hls_playlist.segments[i].path, sizeof(s->hls_last_path));
        stale = 0;
        played_any = true;
      } else if (seg_err == PET_RADIO_FORMAT_UNSUPPORTED || seg_err == PET_RADIO_OUT_OF_MEMORY) {
        return seg_err;
      } else if (!live(s)) {
        return PET_RADIO_SOURCE_FAILED;
      } else if (is_vod) {
        return seg_err;
      } else if (!s->delivered && i + 1u < count && skipped < 2u) {
        ++skipped;
      } else {
        if (++stale > 2u) return seg_err;
        break;
      }
    }

    if (!live(s)) return PET_RADIO_SOURCE_FAILED;
    if (is_vod) {
      if (!s->hls_playlist.has_more)
        return s->delivered ? PET_RADIO_COMPLETE : PET_RADIO_SOURCE_FAILED;
      err = fetch_hls_playlist(s, &playlist_ep, next_seq);
      if (err != PET_RADIO_COMPLETE) return err;
      if (s->hls_playlist.is_master || s->hls_playlist.count == 0)
        return s->delivered ? PET_RADIO_COMPLETE : PET_RADIO_RESPONSE_FAILED;
      continue;
    }

    if (!played_any) {
      if (++stale > 6u) return PET_RADIO_SOURCE_FAILED;
      unsigned wait_ms = s->hls_playlist.target_duration * 500u;
      if (wait_ms < 500u) wait_ms = 500u;
      if (wait_ms > 2000u) wait_ms = 2000u;
      hls_sleep_ms(s, wait_ms);
      if (!live(s)) return PET_RADIO_SOURCE_FAILED;
    }

    err = fetch_hls_playlist(s, &playlist_ep, 0);
    if (err != PET_RADIO_COMPLETE) {
      if (err == PET_RADIO_FORMAT_UNSUPPORTED || ++stale > 2u || !live(s)) return err;
      hls_sleep_ms(s, 500u);
      continue;
    }
    if (s->hls_playlist.is_master) return PET_RADIO_FORMAT_UNSUPPORTED;
    is_vod = s->hls_playlist.endlist;
  }
  return PET_RADIO_SOURCE_FAILED;
}

static uint32_t wav_u32(const uint8_t *p) {
  return (uint32_t)p[0] | (uint32_t)p[1] << 8 | (uint32_t)p[2] << 16 | (uint32_t)p[3] << 24;
}

static unsigned wav_u16(const uint8_t *p) {
  return (unsigned)p[0] | (unsigned)p[1] << 8;
}

static bool read_exact(radio_stream_t *s, uint8_t *out, size_t size) {
  while (size && live(s)) {
    size_t n = read_body(s, out, size);
    if (!n) return false;
    out += n;
    size -= n;
  }
  return size == 0;
}

static bool skip_wav_metadata(radio_stream_t *s, uint32_t size) {
  while (size) {
    size_t n = size < sizeof(s->input) ? size : sizeof(s->input);
    if (!read_exact(s, s->input, n)) return false;
    size -= n;
  }
  return true;
}

static pet_radio_error_t decode_wav(radio_stream_t *s) {
  uint8_t header[16];
  if (!read_exact(s, header, 12)) return PET_RADIO_SOURCE_FAILED;
  uint32_t riff_size = wav_u32(header + 4);
  if (memcmp(header, "RIFF", 4) || memcmp(header + 8, "WAVE", 4) || riff_size < 4)
    return PET_RADIO_FORMAT_UNSUPPORTED;
  uint32_t remaining = riff_size - 4, metadata = 0;
  if (s->body_limit && remaining > s->body_limit - 12) return PET_RADIO_FORMAT_UNSUPPORTED;
  if (s->bounded && s->remaining != remaining) return PET_RADIO_SOURCE_FAILED;
  unsigned channels = 0, rate = 0;
  while (remaining >= 8 && !s->delivered) {
    if (!read_exact(s, header, 8)) return PET_RADIO_SOURCE_FAILED;
    remaining -= 8;
    uint32_t size = wav_u32(header + 4);
    if (size > remaining || (size == remaining && (size & 1u)))
      return PET_RADIO_FORMAT_UNSUPPORTED;
    remaining -= size + (size & 1u);
    if (!memcmp(header, "data", 4)) {
      unsigned frame_size = channels * 2;
      if (!frame_size || !size || size % frame_size) return PET_RADIO_FORMAT_UNSUPPORTED;
      while (size) {
        unsigned frames = size / frame_size;
        if (frames > 512) frames = 512;
        unsigned bytes = frames * frame_size;
        if (!read_exact(s, s->input, bytes)) return PET_RADIO_SOURCE_FAILED;
        for (unsigned i = 0; i < frames * channels; ++i)
          s->decoded[i] = (int16_t)wav_u16(s->input + i * 2);
        size_t samples = pet_radio_resample(&s->resampler, s->decoded, frames, channels, rate, s->pcm);
        if (!deliver(s, samples)) return PET_RADIO_SOURCE_FAILED;
        size -= bytes;
      }
      break;
    }
    if (size > 65536 - metadata) return PET_RADIO_FORMAT_UNSUPPORTED;
    metadata += size;
    uint32_t skip = size + (size & 1u);
    if (!memcmp(header, "fmt ", 4)) {
      if (channels || size < sizeof(header)) return PET_RADIO_FORMAT_UNSUPPORTED;
      if (!read_exact(s, header, sizeof(header))) return PET_RADIO_SOURCE_FAILED;
      channels = wav_u16(header + 2);
      rate = wav_u32(header + 4);
      if (wav_u16(header) != 1 || (channels != 1 && channels != 2) ||
          rate < 8000 || rate > PET_RADIO_PCM_RATE || wav_u16(header + 14) != 16 ||
          wav_u16(header + 12) != channels * 2 || wav_u32(header + 8) != rate * channels * 2)
        return PET_RADIO_FORMAT_UNSUPPORTED;
      skip -= sizeof(header);
    }
    if (!skip_wav_metadata(s, skip)) return PET_RADIO_SOURCE_FAILED;
  }
  if (!s->delivered || remaining > 65536 - metadata) return PET_RADIO_FORMAT_UNSUPPORTED;
  if (!skip_wav_metadata(s, remaining)) return PET_RADIO_SOURCE_FAILED;
  return !read_body(s, header, 1) && s->body_complete ? PET_RADIO_COMPLETE : PET_RADIO_SOURCE_FAILED;
}

#if PET_P4_SYSTEM_WIFI && defined(__GNUC__) && !defined(__clang__)
__attribute__((noinline, optimize("Oz")))
#endif
static bool wait_for_wifi(uint32_t generation) {
  const int64_t deadline = now_ms() + RADIO_WIFI_RECOVERY_MS;
  do {
    vTaskDelay(pdMS_TO_TICKS(500) + 1);
    if (!pet_p4_media_radio_current(generation)) return false;
    if (pet_device_wifi_online()) return true;
  } while (now_ms() < deadline);
  return false;
}

static void radio_task(void *arg) {
  (void)arg;
  radio_job_t job;
  while (xQueueReceive(jobs, &job, portMAX_DELAY) == pdTRUE) {
    if (!pet_p4_media_radio_current(job.generation)) continue;
    pet_radio_error_t error = PET_RADIO_OUT_OF_MEMORY;
    radio_stream_t *s = heap_caps_calloc(1, sizeof(*s), MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
    if (s) {
      bool retried = false;
      for (;;) {
        s->generation = job.generation;
        if (!connect_stream(s, &job)) {
          error = s->failure;
        } else {
          error = PET_RADIO_RESPONSE_FAILED;
          if (read_headers(s, job.live_stream, &error)) {
            if (s->format == PET_NETWORK_AUDIO_WAV) error = decode_wav(s);
            else if (s->format == PET_NETWORK_AUDIO_AAC) error = decode_aac(s, job.live_stream);
            else if (s->format == PET_NETWORK_AUDIO_HLS) {
              error = play_hls(s, &job);
              if (s->delivered && error != PET_RADIO_COMPLETE &&
                  error != PET_RADIO_FORMAT_UNSUPPORTED && error != PET_RADIO_OUT_OF_MEMORY)
                s->io_interrupted = true;
            }
            else error = decode_mp3(s, job.live_stream);
          }
        }
        reset_http_connection(s);
        aac_close(s);

        const bool offline = s->wifi_lost || !pet_device_wifi_online();
        const bool interrupted = s->io_interrupted ||
          (job.live_stream && s->delivered && s->body_complete);
        if (error == PET_RADIO_COMPLETE || error == PET_RADIO_FORMAT_UNSUPPORTED) break;
        if (offline) error = PET_RADIO_WIFI_DISCONNECTED;
        // A minute of accepted PCM replenishes one live reconnect. Short-lived
        // connections never replenish it; finite audio cannot replay a prefix.
        if (job.live_stream && s->delivered_samples >= RADIO_STABLE_SAMPLES) retried = false;
        if (retried || (!offline && !interrupted) || (!job.live_stream && (offline || s->delivered)))
          break;
        if (job.live_stream && !pet_p4_media_radio_reconnecting(job.generation)) break;
        if (!wait_for_wifi(job.generation)) {
          if (!pet_device_wifi_online()) error = PET_RADIO_WIFI_DISCONNECTED;
          break;
        }
        retried = true;
        memset(s, 0, sizeof(*s));
      }
      heap_caps_free(s);
    }
    pet_p4_media_radio_finished(job.generation, error);
  }
  vTaskDelete(NULL);
}

/* Called under the media lock. One worker and one replaceable pending request. */
static bool submit(const radio_job_t *job) {
  if (!jobs) {
    jobs = xQueueCreate(1, sizeof(radio_job_t));
    if (!jobs) return false;
    if (xTaskCreate(radio_task, "city_radio", 20 * 1024, NULL, 4, NULL) != pdPASS) {
      vQueueDelete(jobs);
      jobs = NULL;
      return false;
    }
  }
  return xQueueOverwrite(jobs, job) == pdTRUE;
}

bool pet_network_audio_submit(const pet_network_audio_endpoint_t *endpoint, const char *path,
                              bool live_stream, uint32_t generation) {
  radio_job_t job = {.endpoint = endpoint, .generation = generation, .live_stream = live_stream};
  if (!endpoint || !endpoint->host || !endpoint->ca_bytes || !endpoint->ca ||
      !path || path[0] != '/' || path[1] == '/' || !generation) return false;
  size_t length = 0;
  while (path[length]) {
    unsigned char c = path[length];
    if (length >= sizeof(job.path) - 1 || c <= ' ' || c > '~' || c == '#' || c == '\\') return false;
    job.path[length++] = (char)c;
  }
  return submit(&job);
}

bool pet_network_audio_submit_public(const pet_wifi_endpoint_t *endpoint, bool live_stream,
                                     uint32_t generation) {
  if (!endpoint || !endpoint->host[0] || endpoint->path[0] != '/' || !generation) return false;
  radio_job_t job = {.public_endpoint = *endpoint, .generation = generation, .live_stream = live_stream};
  return submit(&job);
}

bool pet_radio_submit(const pet_radio_station_t *station, uint32_t generation) {
  if (!station || !station->channel) return false;
  if (station->cdn == PET_RADIO_CDN_XMCDN) {
    char url[96];
    pet_wifi_endpoint_t ep;
    int len = snprintf(url, sizeof(url), "https://live.xmcdn.com/live/%s/64.m3u8", station->channel);
    return len > 0 && len < (int)sizeof(url) &&
           pet_wifi_endpoint_parse(url, &ep) &&
           pet_network_audio_submit_public(&ep, true, generation);
  }
  if (station->cdn == PET_RADIO_CDN_LS_QT) {
    char url[96];
    pet_wifi_endpoint_t ep;
    int len = snprintf(url, sizeof(url), "https://ls.qingting.fm/live/%s.m3u8", station->channel);
    return len > 0 && len < (int)sizeof(url) &&
           pet_wifi_endpoint_parse(url, &ep) &&
           pet_network_audio_submit_public(&ep, true, generation);
  }
  char path[48];
  int length = snprintf(path, sizeof(path), "/live/%s/64k.mp3", station->channel);
  return length > 0 && length < (int)sizeof(path) && pet_network_audio_submit(&qingting, path, true, generation);
}
#endif
