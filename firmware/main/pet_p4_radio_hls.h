#pragma once

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <strings.h>
#include "pet_p4_radio_http.h"
#include "pet_p4_wifi_endpoint.h"

#define PET_HLS_PLAYLIST_MAX (16u * 1024u)
#define PET_HLS_SEGMENT_MAX_BYTES (2u * 1024u * 1024u)
#define PET_HLS_MAX_SEGMENTS 16u
#define PET_HLS_ID3_MAX_BYTES (64u * 1024u)
#define PET_TS_PACKET_SIZE 188u

typedef enum {
  PET_HLS_PARSE_OK,
  PET_HLS_PARSE_INVALID,
  PET_HLS_PARSE_UNSUPPORTED,
} pet_hls_parse_t;

typedef struct {
  bool is_master;
  bool endlist;
  bool has_more;
  unsigned target_duration;
  uint64_t media_sequence;
  uint64_t first_seq;
  unsigned count;
  pet_wifi_endpoint_t master_variant;
  pet_wifi_endpoint_t segments[PET_HLS_MAX_SEGMENTS];
} pet_hls_playlist_t;

/* Resolve an HLS playlist/segment URI strictly onto a public HTTPS endpoint.
 * Plaintext http:// and protocol-relative // URIs are upgraded to https:// and
 * verified over TLS 443; no plaintext HTTP connections are ever opened. */
static inline bool pet_hls_resolve_uri(const pet_wifi_endpoint_t *base, const char *uri,
                                       pet_wifi_endpoint_t *out) {
  if (!base || !base->host[0] || !uri || !uri[0]) return false;
  char full[sizeof(out->host) + sizeof(out->path) + 16];
  int len = -1;
  if (!strncmp(uri, "https://", 8)) {
    return pet_wifi_endpoint_parse(uri, out);
  }
  if (!strncmp(uri, "http://", 7)) {
    len = snprintf(full, sizeof(full), "https://%s", uri + 7);
  } else if (uri[0] == '/' && uri[1] == '/') {
    len = snprintf(full, sizeof(full), "https:%s", uri);
  } else if (uri[0] == '/') {
    len = snprintf(full, sizeof(full), "https://%s%s", base->host, uri);
  } else {
    for (const char *p = uri; *p && *p != '/' && *p != '?'; ++p) {
      if (*p == ':') return false;
    }
    const char *q = strchr(base->path, '?');
    size_t path_len = q ? (size_t)(q - base->path) : strlen(base->path);
    size_t dir_len = 0;
    for (size_t i = path_len; i > 0; --i) {
      if (base->path[i - 1] == '/') {
        dir_len = i;
        break;
      }
    }
    if (dir_len == 0) {
      len = snprintf(full, sizeof(full), "https://%s/%s", base->host, uri);
    } else {
      len = snprintf(full, sizeof(full), "https://%s%.*s%s",
                     base->host, (int)dir_len, base->path, uri);
    }
  }
  if (len <= 0 || (size_t)len >= sizeof(full)) return false;
  return pet_wifi_endpoint_parse(full, out);
}

static inline bool pet_hls_parse_u64(const char *s, uint64_t *out) {
  if (!s || *s < '0' || *s > '9') return false;
  uint64_t v = 0;
  for (; *s >= '0' && *s <= '9'; ++s) {
    unsigned d = (unsigned)(*s - '0');
    if (v > (UINT64_MAX - d) / 10u) return false;
    v = v * 10u + d;
  }
  *out = v;
  return true;
}

static inline bool pet_hls_parse_bandwidth(const char *line, uint64_t *bw) {
  const char *p = strstr(line, "BANDWIDTH=");
  if (!p) return false;
  return pet_hls_parse_u64(p + 10, bw);
}

static inline bool pet_hls_line_is_encrypted_key(const char *line) {
  if (strncmp(line, "#EXT-X-KEY:", 11)) return false;
  const char *method = strstr(line + 11, "METHOD=");
  if (!method) return true;
  method += 7;
  return strncasecmp(method, "NONE", 4) != 0 ||
         (method[4] != 0 && method[4] != ',' && method[4] != ' ' && method[4] != '\t');
}

static inline pet_hls_parse_t pet_hls_parse_playlist(const char *text, size_t len,
                                                     const pet_wifi_endpoint_t *base,
                                                     uint64_t min_seq,
                                                     pet_hls_playlist_t *out) {
  if (!text || !len || !base || !out) return PET_HLS_PARSE_INVALID;
  memset(out, 0, sizeof(*out));
  out->target_duration = 6;

  /* Skip optional UTF-8 BOM. */
  size_t off = 0;
  if (len >= 3 && (unsigned char)text[0] == 0xEF &&
      (unsigned char)text[1] == 0xBB && (unsigned char)text[2] == 0xBF) {
    off = 3;
  }

  /* Pass 1: validate #EXTM3U header, reject DRM/fMP4, detect master vs endlist. */
  bool saw_header = false;
  bool is_master = false;
  bool is_endlist = false;
  uint64_t media_seq = 0;
  unsigned target_dur = 6;
  size_t pos = off;
  while (pos < len) {
    size_t start = pos;
    while (pos < len && text[pos] != '\n' && text[pos] != '\r') ++pos;
    size_t end = pos;
    while (pos < len && (text[pos] == '\n' || text[pos] == '\r')) ++pos;
    while (start < end && (text[start] == ' ' || text[start] == '\t')) ++start;
    while (end > start && (text[end - 1] == ' ' || text[end - 1] == '\t')) --end;
    if (start == end) continue;
    size_t n = end - start;
    char line[512];
    if (n >= sizeof(line)) n = sizeof(line) - 1;
    memcpy(line, text + start, n);
    line[n] = 0;
    if (!saw_header) {
      if (strcmp(line, "#EXTM3U") != 0) return PET_HLS_PARSE_INVALID;
      saw_header = true;
      continue;
    }
    if (pet_hls_line_is_encrypted_key(line)) return PET_HLS_PARSE_UNSUPPORTED;
    if (!strncmp(line, "#EXT-X-MAP:", 11)) return PET_HLS_PARSE_UNSUPPORTED;
    if (!strncmp(line, "#EXT-X-STREAM-INF:", 18)) {
      is_master = true;
    } else if (!strcmp(line, "#EXT-X-ENDLIST")) {
      is_endlist = true;
    } else if (!strncmp(line, "#EXT-X-MEDIA-SEQUENCE:", 22)) {
      uint64_t v = 0;
      if (pet_hls_parse_u64(line + 22, &v)) media_seq = v;
    } else if (!strncmp(line, "#EXT-X-TARGETDURATION:", 22)) {
      uint64_t v = 0;
      if (pet_hls_parse_u64(line + 22, &v) && v > 0) {
        target_dur = v > 30 ? 30u : (unsigned)v;
      }
    }
  }
  if (!saw_header) return PET_HLS_PARSE_INVALID;
  out->is_master = is_master;
  out->endlist = is_endlist;
  out->media_sequence = media_seq;
  out->target_duration = target_dur;

  /* Pass 2: collect best variant (master) or bounded segment window (media). */
  pos = off;
  bool expect_variant = false;
  uint64_t pending_bw = UINT64_MAX;
  bool pending_audio_only = false;
  bool has_variant = false;
  uint64_t best_bw = UINT64_MAX;
  bool best_audio_only = false;
  uint64_t seq = media_seq;

  while (pos < len) {
    size_t start = pos;
    while (pos < len && text[pos] != '\n' && text[pos] != '\r') ++pos;
    size_t end = pos;
    while (pos < len && (text[pos] == '\n' || text[pos] == '\r')) ++pos;
    while (start < end && (text[start] == ' ' || text[start] == '\t')) ++start;
    while (end > start && (text[end - 1] == ' ' || text[end - 1] == '\t')) --end;
    if (start == end) continue;
    size_t n = end - start;
    if (text[start] == '#') {
      if (is_master && n >= 18 && !strncmp(text + start, "#EXT-X-STREAM-INF:", 18)) {
        char tag[512];
        size_t tn = n < sizeof(tag) - 1 ? n : sizeof(tag) - 1;
        memcpy(tag, text + start, tn);
        tag[tn] = 0;
        expect_variant = true;
        pending_bw = UINT64_MAX;
        pet_hls_parse_bandwidth(tag, &pending_bw);
        pending_audio_only = strstr(tag, "mp4a") != NULL &&
                             strstr(tag, "avc1") == NULL &&
                             strstr(tag, "hvc1") == NULL &&
                             strstr(tag, "hev1") == NULL;
      }
      continue;
    }
    char uri[384];
    if (n >= sizeof(uri)) {
      if (is_master) expect_variant = false;
      else ++seq;
      continue;
    }
    memcpy(uri, text + start, n);
    uri[n] = 0;

    if (is_master) {
      if (!expect_variant) continue;
      expect_variant = false;
      pet_wifi_endpoint_t ep;
      if (!pet_hls_resolve_uri(base, uri, &ep)) continue;
      bool better = !has_variant ||
                    (pending_audio_only && !best_audio_only) ||
                    (pending_audio_only == best_audio_only && pending_bw < best_bw);
      if (better) {
        out->master_variant = ep;
        best_bw = pending_bw;
        best_audio_only = pending_audio_only;
        has_variant = true;
      }
    } else {
      uint64_t cur_seq = seq++;
      if (cur_seq < min_seq) continue;
      pet_wifi_endpoint_t ep;
      if (!pet_hls_resolve_uri(base, uri, &ep)) return PET_HLS_PARSE_INVALID;
      if (is_endlist) {
        if (out->count < PET_HLS_MAX_SEGMENTS) {
          if (out->count == 0) out->first_seq = cur_seq;
          out->segments[out->count++] = ep;
        } else {
          out->has_more = true;
        }
      } else {
        if (out->count < PET_HLS_MAX_SEGMENTS) {
          if (out->count == 0) out->first_seq = cur_seq;
          out->segments[out->count++] = ep;
        } else {
          memmove(&out->segments[0], &out->segments[1],
                  (PET_HLS_MAX_SEGMENTS - 1u) * sizeof(out->segments[0]));
          out->segments[PET_HLS_MAX_SEGMENTS - 1u] = ep;
          out->first_seq++;
        }
      }
    }
  }

  if (is_master) return has_variant ? PET_HLS_PARSE_OK : PET_HLS_PARSE_INVALID;
  return PET_HLS_PARSE_OK;
}

/* Return byte length of an ID3v2 tag header at buf[0..len-1], or 0 if none/invalid. */
static inline uint32_t pet_adts_id3v2_size(const uint8_t *buf, size_t len) {
  if (len < 10 || buf[0] != 'I' || buf[1] != 'D' || buf[2] != '3') return 0;
  if (buf[3] == 0xFF || buf[4] == 0xFF) return 0;
  if ((buf[6] | buf[7] | buf[8] | buf[9]) & 0x80u) return 0;
  uint32_t size = ((uint32_t)buf[6] << 21) | ((uint32_t)buf[7] << 14) |
                  ((uint32_t)buf[8] << 7) | (uint32_t)buf[9];
  uint32_t total = 10u + size + ((buf[5] & 0x10u) ? 10u : 0u);
  return total <= PET_HLS_ID3_MAX_BYTES ? total : 0u;
}

/* Validate an ADTS header at buf[0..len-1]. Returns frame byte length (7..8191) or 0. */
static inline unsigned pet_adts_frame_length(const uint8_t *buf, size_t len) {
  if (len < 7) return 0;
  if (buf[0] != 0xFF || (buf[1] & 0xF6u) != 0xF0u) return 0;
  unsigned sr_idx = (buf[2] >> 2) & 0x0Fu;
  if (sr_idx >= 13u) return 0;
  unsigned flen = (((unsigned)buf[3] & 0x03u) << 11) |
                  ((unsigned)buf[4] << 3) |
                  (((unsigned)buf[5] >> 5) & 0x07u);
  if (flen < 7u || flen > 8191u) return 0;
  return flen;
}

/* Streaming 188-byte MPEG-TS audio PES extractor (PAT -> PMT -> AAC/MP3 PID). */
typedef bool (*pet_ts_emit_fn)(void *ctx, const uint8_t *data, size_t len,
                               pet_network_audio_format_t format);

typedef struct {
  uint8_t pkt[PET_TS_PACKET_SIZE];
  size_t pkt_len;
  uint16_t pmt_pid;
  uint16_t audio_pid;
  pet_network_audio_format_t audio_format;
  bool has_pmt;
  bool has_audio;
  bool in_pes;
  unsigned pes_hdr_have;
  uint8_t pes_hdr[9];
  unsigned pes_skip;
} pet_ts_demux_t;

static inline void pet_ts_demux_init(pet_ts_demux_t *d) {
  memset(d, 0, sizeof(*d));
}

static inline void pet_ts_demux_segment_reset(pet_ts_demux_t *d) {
  d->pkt_len = 0;
  d->in_pes = false;
  d->pes_hdr_have = 0;
  d->pes_skip = 0;
}

static inline void pet_ts_parse_pat(pet_ts_demux_t *d, const uint8_t *payload, size_t len) {
  if (len < 1) return;
  size_t ptr = payload[0];
  if (1 + ptr + 12 > len) return;
  const uint8_t *sec = payload + 1 + ptr;
  size_t avail = len - 1 - ptr;
  if (sec[0] != 0x00) return;
  unsigned slen = (((unsigned)sec[1] & 0x0Fu) << 8) | sec[2];
  size_t end = 3 + slen;
  if (end > avail) end = avail;
  if (end < 12) return;
  end -= 4;
  for (size_t p = 8; p + 4 <= end; p += 4) {
    unsigned prog = ((unsigned)sec[p] << 8) | sec[p + 1];
    uint16_t pid = (uint16_t)((((unsigned)sec[p + 2] & 0x1Fu) << 8) | sec[p + 3]);
    if (prog != 0 && pid != 0 && pid != 0x1FFFu) {
      d->pmt_pid = pid;
      d->has_pmt = true;
      return;
    }
  }
}

static inline void pet_ts_parse_pmt(pet_ts_demux_t *d, const uint8_t *payload, size_t len) {
  if (len < 1) return;
  size_t ptr = payload[0];
  if (1 + ptr + 16 > len) return;
  const uint8_t *sec = payload + 1 + ptr;
  size_t avail = len - 1 - ptr;
  if (sec[0] != 0x02) return;
  unsigned slen = (((unsigned)sec[1] & 0x0Fu) << 8) | sec[2];
  size_t end = 3 + slen;
  if (end > avail) end = avail;
  if (end < 16) return;
  end -= 4;
  unsigned pil = (((unsigned)sec[10] & 0x0Fu) << 8) | sec[11];
  size_t p = 12 + pil;
  while (p + 5 <= end) {
    uint8_t stype = sec[p];
    uint16_t epid = (uint16_t)((((unsigned)sec[p + 1] & 0x1Fu) << 8) | sec[p + 2]);
    unsigned eil = (((unsigned)sec[p + 3] & 0x0Fu) << 8) | sec[p + 4];
    if (stype == 0x0Fu) {
      d->audio_pid = epid;
      d->audio_format = PET_NETWORK_AUDIO_AAC;
      d->has_audio = true;
      return;
    }
    if ((stype == 0x03u || stype == 0x04u) && !d->has_audio) {
      d->audio_pid = epid;
      d->audio_format = PET_NETWORK_AUDIO_MP3;
      d->has_audio = true;
    }
    p += 5 + eil;
  }
}

static inline bool pet_ts_process_packet(pet_ts_demux_t *d, const uint8_t pkt[PET_TS_PACKET_SIZE],
                                         pet_ts_emit_fn emit, void *ctx) {
  if (pkt[0] != 0x47u) return true;
  if (pkt[1] & 0x80u) return true; /* transport_error_indicator */
  bool pusi = (pkt[1] & 0x40u) != 0;
  uint16_t pid = (uint16_t)((((unsigned)pkt[1] & 0x1Fu) << 8) | pkt[2]);
  unsigned afc = (pkt[3] >> 4) & 0x03u;
  if ((afc & 0x01u) == 0) return true; /* no payload */
  size_t off = 4;
  if (afc == 3u) {
    off += 1u + pkt[4];
    if (off >= PET_TS_PACKET_SIZE) return true;
  }
  const uint8_t *payload = pkt + off;
  size_t plen = PET_TS_PACKET_SIZE - off;
  if (pid == 0x0000u && pusi) {
    pet_ts_parse_pat(d, payload, plen);
    return true;
  }
  if (d->has_pmt && pid == d->pmt_pid && pusi) {
    pet_ts_parse_pmt(d, payload, plen);
    return true;
  }
  if (!d->has_audio || pid != d->audio_pid) return true;

  if (pusi) {
    d->in_pes = true;
    d->pes_hdr_have = 0;
    d->pes_skip = 0;
  }
  if (!d->in_pes) return true;

  size_t idx = 0;
  if (d->pes_hdr_have < 9u) {
    size_t need = 9u - d->pes_hdr_have;
    size_t take = plen < need ? plen : need;
    memcpy(d->pes_hdr + d->pes_hdr_have, payload, take);
    d->pes_hdr_have += (unsigned)take;
    idx += take;
    if (d->pes_hdr_have < 9u) return true;
    if (d->pes_hdr[0] != 0x00u || d->pes_hdr[1] != 0x00u || d->pes_hdr[2] != 0x01u) {
      d->in_pes = false;
      return true;
    }
    d->pes_skip = d->pes_hdr[8];
  }
  if (d->pes_skip > 0) {
    size_t rem = plen - idx;
    size_t drop = rem < d->pes_skip ? rem : d->pes_skip;
    idx += drop;
    d->pes_skip -= (unsigned)drop;
  }
  if (idx < plen) {
    return emit(ctx, payload + idx, plen - idx, d->audio_format);
  }
  return true;
}

static inline bool pet_ts_demux_feed(pet_ts_demux_t *d, const uint8_t *data, size_t len,
                                     pet_ts_emit_fn emit, void *ctx) {
  size_t i = 0;
  while (i < len) {
    if (d->pkt_len == 0) {
      while (i < len && data[i] != 0x47u) ++i;
      if (i >= len) break;
    }
    size_t need = PET_TS_PACKET_SIZE - d->pkt_len;
    size_t take = (len - i) < need ? (len - i) : need;
    memcpy(d->pkt + d->pkt_len, data + i, take);
    d->pkt_len += take;
    i += take;
    if (d->pkt_len == PET_TS_PACKET_SIZE) {
      d->pkt_len = 0;
      if (!pet_ts_process_packet(d, d->pkt, emit, ctx)) return false;
    }
  }
  return true;
}
