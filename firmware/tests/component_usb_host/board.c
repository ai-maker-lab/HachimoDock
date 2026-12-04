/* Production tunnel with a pthread-backed RTOS task and a line-oriented wire. */
#include "pet_component_usb_tunnel.h"
#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
static char token[]="00112233445566778899aabbccddeeff";
int64_t esp_timer_get_time(void) {
  struct timespec ts;clock_gettime(CLOCK_MONOTONIC,&ts);
  return ts.tv_sec*1000000LL+ts.tv_nsec/1000;
}
typedef struct {void (*run)(void *);void *arg;} start_t;
static void *run(void *data) {start_t task=*(start_t*)data;free(data);task.run(task.arg);return NULL;}
int xTaskCreate(void (*entry)(void *),const char *name,int stack,void *arg,int prio,void *handle) {
  (void)name;(void)stack;(void)prio;(void)handle;
  start_t *s=malloc(sizeof *s);*s=(start_t){entry,arg};pthread_t id;
  assert(!pthread_create(&id,NULL,run,s));pthread_detach(id);return 1;
}
void vTaskDelay(int ticks) {usleep(1000*ticks);}
void vTaskDelete(void *task) {(void)task;}
static void emit(const char *line,void *ctx) {(void)ctx;puts(line);fflush(stdout);}
static bool current(void *owner,uint32_t gen){return owner==token && gen==7;}
int main(void){
  pet_tunnel_bind(emit,token,token);
  int port=pet_tunnel_listen("fixture.example",443,token,7,current);
  assert(port>0);printf("%d\n",port);fflush(stdout);
  char line[4096];
  while(fgets(line,sizeof line,stdin)) {
    cJSON *p=cJSON_Parse(line);assert(p);pet_tunnel_reply(emit,token,p);cJSON_Delete(p);
  }
}
