/* Included once by pet_p4_audio.c. Only button PTT on an opted-in wired
 * route uses this stream. All PCM remains 16 kHz mono s16le, 20 ms/frame.
 * One owner (audio_task) publishes, seals and frees the PSRAM ring. The
 * protocol lane copies one frame under the mux, then releases it before
 * encoding or touching the transport. Never wait for a retry on the mic. */
#define PTT_RETAIN_FRAMES 256U
#define PTT_END_GRACE_MS 3000U
#define PTT_LINE_CAP (4U + 2U * (12U + PET_P4_AUDIO_FRAME_BYTES + 8U) + 1U)
_Static_assert(PET_P4_AUDIO_FRAME_BYTES == 640, "!P2 requires 20 ms PCM16");

typedef struct {
  pet_p4_send_line_fn send;
  void *ctx;
  uint32_t epoch;
  uint64_t stream;
} ptt_route_t;

typedef struct {
  ptt_route_t route;
  char id[17];
  uint32_t next;
  uint32_t errors, retries, misses;
  int64_t expires_us;
  char terminal[640];
  char line[PTT_LINE_CAP];
  uint8_t pcm[PTT_RETAIN_FRAMES][PET_P4_AUDIO_FRAME_BYTES];
} ptt_cache_t;

static ptt_cache_t *g_ptt;
static portMUX_TYPE g_ptt_mux = portMUX_INITIALIZER_UNLOCKED;
static atomic_flag g_ptt_retry_busy = ATOMIC_FLAG_INIT;
static atomic_uint g_ptt_end_retries;

static bool ptt_open(void) {
  portENTER_CRITICAL(&g_send_lock);
  pet_p4_send_line_fn send = g_send_line;
  void *ctx = g_send_ctx;
  portEXIT_CRITICAL(&g_send_lock);
  uint32_t epoch = pet_p4_ptt_epoch(send, ctx);
  if (!epoch) return false;
  uint64_t stream;
  esp_fill_random(&stream, sizeof(stream));
  if (!stream) return false;
  ptt_cache_t *p = heap_caps_malloc(sizeof(*p), MALLOC_CAP_SPIRAM | MALLOC_CAP_8BIT);
  if (!p) return false; /* Legacy for the entire utterance, never switch mid-frame. */
  memset(p, 0, offsetof(ptt_cache_t, pcm));
  p->route = (ptt_route_t){send, ctx, epoch, stream};
  snprintf(p->id, sizeof(p->id), "%016llx", (unsigned long long)stream);
  portENTER_CRITICAL(&g_ptt_mux);
  g_ptt = p;
  portEXIT_CRITICAL(&g_ptt_mux);
  return true;
}

static void ptt_retire(void) {
  portENTER_CRITICAL(&g_ptt_mux);
  ptt_cache_t *p = g_ptt;
  g_ptt = NULL;
  portEXIT_CRITICAL(&g_ptt_mux);
  if (p) {
    memset(p, 0, sizeof(*p));
    heap_caps_free(p);
  }
}

/* The unescaped body is LE64(stream), LE32(seq), PCM, LE64(FNV of
 * everything preceding it). Never send a raw line break or JSON opener.
 * The UART owns the single trailing LF. */
static char *ptt_escape(char *out, const uint8_t *src, size_t len) {
  static const uint8_t code[127] = {[0]=1, ['\n']=2, ['\r']=3, ['{']=4, ['[']=5, ['~']=6};
  for (size_t i = 0; i < len; ++i) {
    uint8_t value = src[i];
    if (value < sizeof(code) && code[value]) {
      *out++ = '~';
      value = code[value];
    }
    *out++ = (char)value;
  }
  return out;
}

static void ptt_encode(char *line, uint64_t stream, uint32_t seq, const uint8_t *pcm) {
  uint8_t header[12], tail[8];
  for (unsigned i = 0; i < 8; ++i) header[i] = (uint8_t)(stream >> (8*i));
  for (unsigned i = 0; i < 4; ++i) header[8+i] = (uint8_t)(seq >> (8*i));
  uint64_t sum = fnv1a64_update(0xcbf29ce484222325ULL, header, sizeof(header));
  sum = fnv1a64_update(sum, pcm, PET_P4_AUDIO_FRAME_BYTES);
  for (unsigned i = 0; i < 8; ++i) tail[i] = (uint8_t)(sum >> (8*i));
  memcpy(line, "!P2:", 4);
  char *out = ptt_escape(line + 4, header, sizeof(header));
  out = ptt_escape(out, pcm, PET_P4_AUDIO_FRAME_BYTES);
  *ptt_escape(out, tail, sizeof(tail)) = 0;
}

static bool ptt_send_frame(uint32_t seq, const uint8_t *pcm) {
  ptt_cache_t *p = g_ptt;
  portENTER_CRITICAL(&g_ptt_mux);
  memcpy(p->pcm[seq % PTT_RETAIN_FRAMES], pcm, PET_P4_AUDIO_FRAME_BYTES);
  p->next = seq + 1;
  portEXIT_CRITICAL(&g_ptt_mux);
  ptt_encode(p->line, p->route.stream, seq, pcm);
  if (!pet_p4_ptt_send(p->route.send, p->route.ctx, p->route.epoch, p->line)) {
    /* The original PCM is already retrievable. Include this frame in the
     * final byte count and digest even on a short/failed physical write. */
    portENTER_CRITICAL(&g_ptt_mux);
    ++p->errors;
    portEXIT_CRITICAL(&g_ptt_mux);
  }
  return true;
}

static void ptt_metadata(cJSON *payload, bool end) {
  ptt_cache_t *p = g_ptt;
  cJSON *root = cJSON_CreateObject();
  if (!root || !payload || !cJSON_AddStringToObject(payload, "pttStream", p->id)
      || !cJSON_AddStringToObject(root, "topic", end ? "audio/end" : "audio/begin")
      || (!end && !cJSON_AddNumberToObject(payload, "pttBinary", 1))
      || (end && !cJSON_AddStringToObject(payload, "boardDeviceId", g_board_device_id))
      || !cJSON_AddItemToObject(root, "payload", payload)) {
    cJSON_Delete(payload);
    cJSON_Delete(root);
    return;
  }
  if (end) {
    portENTER_CRITICAL(&g_ptt_mux);
    uint32_t errors = p->errors, retries = p->retries, misses = p->misses;
    portEXIT_CRITICAL(&g_ptt_mux);
    cJSON_AddNumberToObject(payload, "pttSendErrors", errors);
    cJSON_AddNumberToObject(payload, "pttRetries", retries);
    cJSON_AddNumberToObject(payload, "pttRetryMisses", misses);
    cJSON_AddNumberToObject(payload, "pttEndRetries", atomic_load(&g_ptt_end_retries));
    pet_p4_ptt_tx_diagnostics(payload);
  }
  char *line = cJSON_PrintUnformatted(root);
  cJSON_Delete(root);
  if (!line) return;
  if (end) {
    size_t n = strlen(line) + 1;
    int64_t deadline = esp_timer_get_time() + PTT_END_GRACE_MS * INT64_C(1000);
    portENTER_CRITICAL(&g_ptt_mux);
    if (n <= sizeof(p->terminal)) memcpy(p->terminal, line, n);
    p->expires_us = deadline;
    portEXIT_CRITICAL(&g_ptt_mux);
  }
  /* An isolated damaged boundary must not suppress the entire recording.
   * The host admits each stream once; both lines are byte-identical. */
  for (int i = 0; i < 2; ++i)
    (void)pet_p4_ptt_send(p->route.send, p->route.ctx, p->route.epoch, line);
  cJSON_free(line);
}

bool pet_p4_audio_ptt_retry(pet_p4_send_line_fn send, void *ctx, const char *stream,
                            uint32_t seq, uint32_t count, bool end) {
  if (!send || !stream || strlen(stream) != 16 ||
      (end ? count != 0 : (!count || count > 8 || seq > UINT32_MAX - count))) return false;
  uint32_t epoch = pet_p4_ptt_epoch(send, ctx);
  if (!epoch || atomic_flag_test_and_set(&g_ptt_retry_busy)) return false;
  /* Separate bounded scratch. The worker can release the cache while a UART
   * send is in progress. Never dereference a PSRAM slot outside the mux. */
  static EXT_RAM_BSS_ATTR uint8_t pcm[PET_P4_AUDIO_FRAME_BYTES];
  static EXT_RAM_BSS_ATTR char line[PTT_LINE_CAP];
  bool ok = false;
  for (uint32_t i = 0; i < (end ? 1U : count); ++i) {
    int64_t now = esp_timer_get_time();
    uint32_t index = seq + i;
    portENTER_CRITICAL(&g_ptt_mux);
    ptt_cache_t *p = g_ptt;
    if (!p || p->route.send != send || p->route.ctx != ctx || p->route.epoch != epoch ||
        strcmp(p->id, stream) || (p->expires_us && now >= p->expires_us)) {
      portEXIT_CRITICAL(&g_ptt_mux);
      ok = false;
      break;
    }
    if (end ? !p->terminal[0] : (seq + count > p->next || p->next - index > PTT_RETAIN_FRAMES)) {
      ++p->misses;
      portEXIT_CRITICAL(&g_ptt_mux);
      ok = false;
      break;
    }
    uint64_t id = p->route.stream;
    if (end) memcpy(line, p->terminal, sizeof(p->terminal));
    else {
      memcpy(pcm, p->pcm[index % PTT_RETAIN_FRAMES], sizeof(pcm));
      ++p->retries;
    }
    portEXIT_CRITICAL(&g_ptt_mux);
    if (end) atomic_fetch_add(&g_ptt_end_retries, 1);
    else ptt_encode(line, id, index, pcm);
    ok = pet_p4_ptt_send(send, ctx, epoch, line);
    if (!ok) break;
  }
  memset(pcm, 0, sizeof(pcm));
  memset(line, 0, sizeof(line));
  atomic_flag_clear(&g_ptt_retry_busy);
  return ok;
}
