/* End-to-end TLS remains on the board. Each socket uses a loopback listener
 * for one SDK client and one outstanding request on the physical USB route. */
#include "pet_component_usb_tunnel.h"
#include "esp_timer.h"
#include "esp_netif.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include <arpa/inet.h>
#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>

enum { CHUNK = 1024, MAX_STREAMS = 3 };
typedef struct {
  int listener;
  unsigned id, seq, remote_port;
  char authority[96], session[33];
  pet_tunnel_send_fn send;
  void *ctx, *owner;
  uint32_t generation;
  pet_tunnel_current_fn current;
  bool waiting, failed;
  size_t received;
  uint8_t input[CHUNK], output[CHUNK];
  char line[2*CHUNK+256];
} tunnel_t;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static tunnel_t *streams[MAX_STREAMS];
static unsigned next_id;
static char session[33];
static pet_tunnel_send_fn route;
static void *route_ctx;

bool pet_tunnel_available(void) {
  pthread_mutex_lock(&lock);
  bool available = route != NULL;
  pthread_mutex_unlock(&lock);
  return available;
}

static int nibble(char c) {
  if (c >= '0' && c <= '9') return c-'0';
  return c >= 'a' && c <= 'f' ? c-'a'+10 : -1;
}
void pet_tunnel_bind(pet_tunnel_send_fn send, void *ctx, const char *token) {
  bool valid = token && strlen(token)==32;
  for (unsigned i=0;valid && i<32;++i) valid=nibble(token[i])>=0;
  pthread_mutex_lock(&lock);
  if (route!=send || route_ctx!=ctx || !valid || strcmp(session,token)) {
    for (unsigned i=0;i<MAX_STREAMS;++i) if (streams[i]) streams[i]->failed=true;
    route=valid?send:NULL;
    route_ctx=valid?ctx:NULL;
    snprintf(session,sizeof session,"%s",valid?token:"");
  }
  pthread_mutex_unlock(&lock);
}
void pet_tunnel_reply(pet_tunnel_send_fn send, void *ctx, const cJSON *p) {
  const char *token=cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(p,"session"));
  double id=cJSON_GetNumberValue(cJSON_GetObjectItemCaseSensitive(p,"id"));
  double seq=cJSON_GetNumberValue(cJSON_GetObjectItemCaseSensitive(p,"seq"));
  const char *hex=cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(p,"data"));
  pthread_mutex_lock(&lock);
  if (token && send==route && ctx==route_ctx && !strcmp(session,token))
    for (unsigned i=0;i<MAX_STREAMS;++i) {
      tunnel_t *s=streams[i];
      if (!s || !s->waiting || s->failed || id!=s->id || seq!=s->seq) continue;
      size_t n=hex?strnlen(hex,CHUNK*2+1):0;
      if (!hex || n>CHUNK*2 || n%2 || !cJSON_IsTrue(cJSON_GetObjectItemCaseSensitive(p,"ok"))) s->failed=true;
      for (size_t b=0;!s->failed && b<n/2;++b) {
        int hi=nibble(hex[2*b]),lo=nibble(hex[2*b+1]);
        if (hi<0 || lo<0) s->failed=true;
        else s->input[b]=(uint8_t)((hi<<4)|lo);
      }
      s->received=n/2;
      s->waiting=false;
      break;
    }
  pthread_mutex_unlock(&lock);
}
static bool live(tunnel_t *s) {
  pthread_mutex_lock(&lock);
  bool ok=!s->failed;
  pthread_mutex_unlock(&lock);
  return ok && s->current(s->owner,s->generation);
}
static bool request(tunnel_t *s,const char *op,size_t n) {
  const char digits[]="0123456789abcdef";
  int offset=snprintf(s->line,sizeof s->line,
    "{\"topic\":\"component/net\",\"payload\":{\"session\":\"%s\",\"id\":%u,\"seq\":%u,"
    "\"op\":\"%s\",\"host\":\"%s\",\"port\":%u,\"data\":\"",s->session,s->id,s->seq,op,s->authority,s->remote_port);
  if (offset<0 || (size_t)offset+2*n+4>sizeof s->line) return false;
  for (size_t i=0;i<n;++i) {
    s->line[offset++]=digits[s->output[i]>>4];
    s->line[offset++]=digits[s->output[i]&15];
  }
  memcpy(s->line+offset,"\"}}",4);
  pthread_mutex_lock(&lock);
  s->waiting=true;
  s->received=0;
  pthread_mutex_unlock(&lock);
  s->send(s->line,s->ctx);
  if (!strcmp(op,"close")) return true;
  int64_t deadline=esp_timer_get_time()+5000000;
  while (live(s) && esp_timer_get_time()<deadline) {
    pthread_mutex_lock(&lock);
    bool done=!s->waiting && !s->failed;
    pthread_mutex_unlock(&lock);
    if (done) return true;
    vTaskDelay(1);
  }
  return false;
}
static void dispose(tunnel_t *s) {
  pthread_mutex_lock(&lock);
  for (unsigned i=0;i<MAX_STREAMS;++i) if (streams[i]==s) streams[i]=NULL;
  pthread_mutex_unlock(&lock);
  close(s->listener);
  free(s);
}
static void pump(void *arg) {
  tunnel_t *s=arg;
  struct timeval timeout={.tv_sec=4};
  int client=-1;
  if (setsockopt(s->listener,SOL_SOCKET,SO_RCVTIMEO,&timeout,sizeof timeout)==0)
    client=accept(s->listener,NULL,NULL);
  if (client>=0 && live(s) && request(s,"open",0)) {
    timeout=(struct timeval){.tv_usec=25000};
    bool ready=setsockopt(client,SOL_SOCKET,SO_RCVTIMEO,&timeout,sizeof timeout)==0;
    timeout=(struct timeval){.tv_sec=2};
    ready=ready && setsockopt(client,SOL_SOCKET,SO_SNDTIMEO,&timeout,sizeof timeout)==0;
    unsigned idle=0;
    while (ready && live(s) && s->seq<UINT32_MAX) {
      int n=recv(client,s->output,CHUNK,0);
      if (!n || (n<0 && errno!=EAGAIN && errno!=EWOULDBLOCK && errno!=ETIMEDOUT)) break;
      ++s->seq;
      if (!request(s,"exchange",n>0?(unsigned)n:0) || !live(s)) break;
      unsigned prior=idle;
      idle=n>0 || s->received ? 0 : (idle<4 ? idle+1 : idle);
      if ((prior==4)!=(idle==4)) {
        timeout=(struct timeval){.tv_usec=idle==4 ? 200000 : 25000};
        if (setsockopt(client,SOL_SOCKET,SO_RCVTIMEO,&timeout,sizeof timeout)) break;
      }
      size_t wrote=0;
      while (wrote<s->received) {
        int bytes=send(client,s->input+wrote,s->received-wrote,0);
        if (bytes<=0) {ready=false;break;}
        wrote+=(size_t)bytes;
      }
    }
  }
  if (client>=0) {
    request(s,"close",0);
    close(client);
  }
  dispose(s);
  vTaskDelete(NULL);
}
int pet_tunnel_listen(const char *name,unsigned port,void *owner,uint32_t generation,pet_tunnel_current_fn current) {
  if (!name || !*name || strlen(name)>=96 || strspn(name,"abcdefghijklmnopqrstuvwxyz0123456789.-")!=strlen(name)
      || !current || !current(owner,generation)) return -1;
  struct sockaddr_in addr={.sin_family=AF_INET,.sin_addr.s_addr=htonl(INADDR_LOOPBACK)};
  socklen_t len=sizeof addr;
  if (esp_netif_init()!=ESP_OK) return -1;
  int listener=socket(AF_INET,SOCK_STREAM,0);
  if (listener<0) return -1;
  if (bind(listener,(struct sockaddr *)&addr,len) || listen(listener,1) || getsockname(listener,(struct sockaddr *)&addr,&len)) {
    close(listener);return -1;
  }
  int port_local=ntohs(addr.sin_port);
  tunnel_t *s=calloc(1,sizeof *s);
  if (!s) {close(listener);return -1;}
  s->listener=listener; s->owner=owner; s->generation=generation; s->current=current;
  s->remote_port=port; snprintf(s->authority,sizeof s->authority,"%s",name);
  pthread_mutex_lock(&lock);
  unsigned i=0;
  while(i<MAX_STREAMS && streams[i]) ++i;
  if (route && i<MAX_STREAMS && next_id<UINT32_MAX) {
    s->id=++next_id; s->send=route; s->ctx=route_ctx;
    memcpy(s->session,session,sizeof session);
    streams[i]=s;
  }
  pthread_mutex_unlock(&lock);
  if (!s->id || xTaskCreate(pump,"usb_net",4096,s,3,NULL)!=pdPASS) {dispose(s);return -1;}
  return port_local;
}
