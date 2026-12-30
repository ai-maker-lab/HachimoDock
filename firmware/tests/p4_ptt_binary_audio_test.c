/* Production serializers/cache, synthetic microphone and route. */
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>
#include "cJSON.h"

#define EXT_RAM_BSS_ATTR
#define PET_P4_AUDIO_FRAME_BYTES 640U
#define PET_P4_AUDIO_SAMPLE_RATE 16000U
#define PET_P4_AUDIO_CHANNELS 1U
#define PET_P4_AUDIO_BITS_PER_SAMPLE 16U
#define PET_P4_AUDIO_FRAME_MS 20U
#define MALLOC_CAP_SPIRAM 1
#define MALLOC_CAP_8BIT 2
#define portMUX_INITIALIZER_UNLOCKED 0
typedef int portMUX_TYPE;
#define portENTER_CRITICAL(m) do { assert(!*(m)); ++*(m); } while (0)
#define portEXIT_CRITICAL(m) do { assert(*(m)==1); --*(m); } while (0)
typedef void (*pet_p4_send_line_fn)(const char *, void *);
typedef struct { char agent[32], id[32]; } voice_selection_t;
static void send_stub(const char *s, void *ctx) { (void)s; (void)ctx; assert(false); }
static portMUX_TYPE g_send_lock;
static pet_p4_send_line_fn g_send_line = send_stub;
static int uart, other;
static void *g_send_ctx = &uart;
static const char *g_board_device_id = "p4-123456abcdef";
static uint32_t epoch = 11;
static int64_t now_us;
static bool fail_alloc, fail_send, zero_stream;
static size_t allocation;
static int64_t esp_timer_get_time(void) { return now_us; }
static void *heap_caps_malloc(size_t n, int caps) {
  assert(caps == (MALLOC_CAP_SPIRAM|MALLOC_CAP_8BIT));
  assert(!allocation && n < 170000);
  if (fail_alloc) return NULL;
  allocation = n;
  return malloc(n);
}
static void heap_caps_free(void *p) {
  for (size_t i = 0; i < allocation; ++i) assert(!((unsigned char *)p)[i]);
  allocation = 0;
  free(p);
}
static void esp_fill_random(void *out, size_t n) {
  assert(n == 8);
  *(uint64_t *)out = zero_stream ? 0 : UINT64_C(0xaab07e5b7b0a0d00);
}
static uint32_t pet_p4_ptt_epoch(pet_p4_send_line_fn send, void *ctx) {
  return send == send_stub && ctx == &uart ? epoch : 0;
}
static void pet_p4_ptt_tx_diagnostics(cJSON *p) { cJSON_AddNumberToObject(p,"pttTxFailures",1); }
static bool pet_p4_ptt_send(pet_p4_send_line_fn send, void *ctx, uint32_t gen, const char *line);
static void pet_p4_audio_diagnostic(const char *event,const char *id,int v,bool ok) {
  assert(!strcmp(event,"capture_started") && id[0] && !v && ok);
}
static bool pet_p4_audio_conversation_active(void) { return false; }
static void add_conversation_metadata(cJSON *p) { cJSON_AddStringToObject(p,"conversationSessionId",""); }
static bool capture_frame(const char *owner,const char *topic,cJSON *p,bool live) {
  (void)owner; (void)topic; (void)p; (void)live; assert(false); return false;
}
#include "ptt_production.inc"

static bool pet_p4_ptt_send(pet_p4_send_line_fn send, void *ctx, uint32_t gen, const char *line) {
  assert(!g_ptt_mux && !g_send_lock);
  assert(gen && gen == pet_p4_ptt_epoch(send,ctx));
  assert(!strchr(line,'\n') && !strchr(line,'\r'));
  if (fail_send) return false;
  puts(line);
  return true;
}
int main(void) {
  const char *sid="p4-audio-2740192-8", *stream="aab07e5b7b0a0d00";
  uint8_t pcm[PET_P4_AUDIO_FRAME_BYTES];
  uint64_t sum=UINT64_C(0xcbf29ce484222325);
  voice_selection_t voice={"codex","original"};
  epoch=0; assert(!ptt_open() && !allocation);
  epoch=11; fail_alloc=true; assert(!ptt_open() && !allocation);
  fail_alloc=false; zero_stream=true; assert(!ptt_open() && !allocation);
  zero_stream=false; assert(ptt_open());
  send_audio_begin(sid, false, "", 7, &voice, true);
  assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,0,0,true));
  for (unsigned seq=0;seq<1500;seq++) {
    for (unsigned i=0;i<sizeof(pcm);i++) pcm[i]=seq==0 ? 0 : (uint8_t)(i+seq);
    sum=fnv1a64_update(sum,pcm,sizeof(pcm));
    fail_send=(seq==18 || seq==1499);
    assert(ptt_send_frame(seq,pcm)); /* retain a frame even on physical write failure */
    fail_send=false;
    if (seq==19) {
      assert(!pet_p4_audio_ptt_retry(send_stub,&other,stream,18,1,false));
      assert(!pet_p4_audio_ptt_retry(send_stub,&uart,"0000000000000001",18,1,false));
      assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,UINT32_MAX,2,false));
      assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,18,9,false));
      assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,18,0,false));
      assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,18,1,true));
      assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,18,3,false));
      assert(pet_p4_audio_ptt_retry(send_stub,&uart,stream,18,1,false));
    }
    now_us+=20000;
  }
  assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,1243,1,false));
  assert(pet_p4_audio_ptt_retry(send_stub,&uart,stream,1244,8,false));
  send_audio_end("",sid,"timeout",1500,960000,sum,true);
  assert(pet_p4_audio_ptt_retry(send_stub,&uart,stream,1499,1,false));
  ++epoch;
  assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,1499,1,false));
  assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,0,0,true));
  --epoch;
  now_us+=2999999;
  assert(pet_p4_audio_ptt_retry(send_stub,&uart,stream,0,0,true));
  ++now_us;
  assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,1499,1,false));
  assert(!pet_p4_audio_ptt_retry(send_stub,&uart,stream,0,0,true));
  ptt_retire();
  assert(!g_ptt && !allocation && !pet_p4_audio_ptt_retry(send_stub,&uart,stream,0,0,true));
  return 0;
}
