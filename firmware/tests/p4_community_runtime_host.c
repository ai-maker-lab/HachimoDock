/* Compiled twice. The linker drops unreachable firmware and flash code. A
 * declared local action reaching a host/media peripheral fails the probe. */
#ifdef COMMUNITY_RUNTIME_ADAPTERS
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#define UNEXPECTED(name) int name(void) { abort(); }
UNEXPECTED(hachi_module_host_profile)
UNEXPECTED(hachi_module_network_profile)
UNEXPECTED(hachi_module_credentials_profile)
bool hachi_module_stack_profile(const uint8_t *module,size_t size,bool *stack,bool *terrain,
                                bool *world,bool *scene) {
  (void)module; (void)size; (void)stack; (void)terrain; (void)world; (void)scene;
  abort();
}
UNEXPECTED(pet_host_render_variable)
UNEXPECTED(pet_host_render_enabled)
UNEXPECTED(pet_app_host_view)
UNEXPECTED(pet_app_host_action)
UNEXPECTED(pet_app_host_confirmed_action)
UNEXPECTED(pet_app_host_context)
UNEXPECTED(pet_app_host_enabled)
UNEXPECTED(pet_app_host_observation_current)
UNEXPECTED(pet_app_host_observed_action)
UNEXPECTED(pet_p4_audio_instrument_strike)
UNEXPECTED(pet_p4_media_action)
UNEXPECTED(pet_p4_media_live_action)
UNEXPECTED(pet_p4_touch_ready)
UNEXPECTED(pet_p4_widget_data_paging)
bool pet_p4_wasm_trial_action(const char *action,bool *accepted) {
  (void)action; (void)accepted;
  return false;
}
int xPortCanYield(void) { return 1; }
int xPortInIsrContext(void) { return 0; }
int xSemaphoreGiveRecursive(void *owner) { return !!owner; }
int xSemaphoreTakeRecursive(void *owner,uint32_t ticks) { return owner && ticks; }
uint32_t esp_random(void) { return 1; }
int64_t esp_timer_get_time(void) { return 1234567; }
#else
#include <assert.h>
#include <stdlib.h>
#include "pet_p4_widget_trace.h"
/* Host Clang disallows crossing a cleanup-scoped trace variable in unrelated
 * device-only activation code. Tracing is disabled in this single-thread run. */
#undef PET_WIDGET_TRACE_SCOPE
#define PET_WIDGET_TRACE_SCOPE(name,stage) pet_widget_trace_scope_t name={0}
#define ESP_ERR_INVALID_SIZE 0x108
#define ESP_ERR_INVALID_RESPONSE 0x109
#define MALLOC_CAP_SPIRAM 0
#define MALLOC_CAP_8BIT 0
#define heap_caps_calloc(n,s,c) calloc(n,s)
#define heap_caps_malloc(n,c) malloc(n)
#define heap_caps_free(p) free(p)
#define portMAX_DELAY UINT32_MAX
typedef int StaticSemaphore_t;
#include "pet_p4_miniapp.c"

/* A temporary directory substitutes for flash. Save serialization and restore
 * validation run in firmware, with separate processes for each app launch. */
bool pet_app_store_update(const char *id,const char *json) {
  FILE *f=fopen(id,"wb");
  if (!f) return false;
  bool ok=fwrite(json,1,strlen(json),f)==strlen(json);
  return fclose(f)==0 && ok;
}
bool pet_app_store_read(const char *id,char out[PET_APP_SAVE_BYTES]) {
  FILE *f=fopen(id,"rb");
  if (!f) return false;
  size_t n=fread(out,1,PET_APP_SAVE_BYTES,f);
  assert(!ferror(f) && n<PET_APP_SAVE_BYTES);
  fclose(f);
  out[n]=0;
  return true;
}
bool pet_app_store_read_cached(const char *id,char out[PET_APP_SAVE_BYTES]) {
  return pet_app_store_read(id,out);
}

/* Single-slot fake checks that validation and UI queries never touch storage. */
static unsigned vault_calls;
static unsigned char stored[PET_VAULT_BYTES];
static size_t stored_size;
static bool unavailable;
static void vault_call(const char *owner,int slot) {
  assert(!strcmp(owner,"vault-demo") && slot==7);
  ++vault_calls;
}
int pet_component_vault_write(const char *owner,int slot,const void *bytes,size_t size) {
  vault_call(owner,slot);
  assert(size && size<=sizeof(stored));
  memcpy(stored,bytes,size);
  stored_size=size;
  return 0;
}
int pet_component_vault_read(const char *owner,int slot,void *bytes,size_t capacity) {
  vault_call(owner,slot);
  if (unavailable) return PET_VAULT_ERROR;
  if (!stored_size) return PET_VAULT_MISSING;
  if (stored_size>capacity) return PET_VAULT_INVALID;
  memcpy(bytes,stored,stored_size);
  return (int)stored_size;
}
int pet_component_vault_erase(const char *owner,int slot) {
  vault_call(owner,slot);
  stored_size=0;
  return 0;
}

void pet_p4_widget_data_view(const char *source,int32_t page,uint64_t now,pet_p4_data_view_t *out) {
  (void)page; (void)now; (void)out; assert(!source[0]);
}

static int exercise_private_form(void) {
  finish_component_restore(&g_runtime);
  assert(!vault_calls);
  assert(pet_p4_miniapp_dispatch_action("form.accept",1000));
  for (unsigned i=0;i<7;i++) assert(pet_p4_miniapp_dispatch_action("text.append",1001+i));
  assert(!strcmp(g_runtime.vars[find_var(&g_runtime,"nameDraft")].string_value,"aaaaaaa"));
  pet_surface_t *surface=calloc(1,sizeof *surface);
  assert(surface && app_surface_locked(surface,NULL));
  bool private_field=false;
  for (unsigned i=0;i<surface->count;i++) {
    const pet_surface_node_t *node=&surface->nodes[i];
    if (!strcmp(node->field_bind,"name")) private_field=true;
    assert(!strstr(node->text,"aaaaaaa"));
  }
  assert(private_field && !g_runtime.view.headline[0] && !vault_calls);
  free(surface);
  assert(pet_p4_miniapp_dispatch_action("store",1010));
  assert(vault_calls==1 && stored_size==7 && !memcmp(stored,"aaaaaaa",7));
  assert(!g_runtime.vars[find_var(&g_runtime,"rc")].int_value);
  assert(save_app_runtime());
  return 0;
}

static int exercise_vault(void) {
  miniapp_var_t *token=&g_runtime.vars[find_var(&g_runtime,"token")];
  miniapp_var_t *rc=&g_runtime.vars[find_var(&g_runtime,"rc")];
  miniapp_var_t *value=&g_runtime.vars[find_var(&g_runtime,"value")];
  pet_p4_miniapp_observation_t before,after;
  pet_p4_miniapp_view_t view;
  assert(pet_p4_miniapp_observe(&before,&view));
  assert(!vault_calls && runtime_action_enabled(&g_runtime,"read"));
  assert(!pet_p4_miniapp_dispatch_action("unknown",1000) && !vault_calls);
  strcpy(token->string_value,"unpersisted-密");
  assert(pet_p4_miniapp_dispatch_action("write",1001) && rc->int_value==0 && vault_calls==1);
  token->string_value[0]=0;
  assert(pet_p4_miniapp_dispatch_action("read",1002) && rc->int_value==(int)stored_size);
  assert(!strcmp(token->string_value,"unpersisted-密") && !g_runtime.view.headline[0]);
  assert(pet_p4_miniapp_observe(&after,&view) && !view.headline[0]);
  assert(before.persist_digest==after.persist_digest);
  assert(save_app_runtime() && vault_calls==2);
  value->int_value=1;
  assert(pet_p4_miniapp_dispatch_action("erase",1003) && vault_calls==2 && !value->int_value);
  assert(pet_p4_miniapp_dispatch_action("erase",1004) && !rc->int_value && vault_calls==3);
  assert(pet_p4_miniapp_dispatch_action("read",1005) && rc->int_value==-1 && !token->string_value[0]);
  stored_size=g_runtime.quota_v3 ? 127 : 63;
  memset(stored,'x',stored_size);
  assert(pet_p4_miniapp_dispatch_action("read",1006) && rc->int_value==(int)stored_size);
  assert(strlen(token->string_value)==stored_size);
  stored_size++;
  assert(pet_p4_miniapp_dispatch_action("read",1006) && rc->int_value==-2 && !token->string_value[0]);
  stored_size=2;
  stored[0]=0xc0;
  assert(pet_p4_miniapp_dispatch_action("read",1007) && rc->int_value==-2 && !token->string_value[0]);
  stored[0]=0;
  assert(pet_p4_miniapp_dispatch_action("read",1008) && rc->int_value==-2 && !token->string_value[0]);
  unavailable=true;
  strcpy(token->string_value,"stale");
  assert(pet_p4_miniapp_dispatch_action("read",1010) && rc->int_value==-3 && !token->string_value[0]);
  return 0;
}

int main(int argc,char **argv) {
  if (argc!=4 && argc!=5) return 2;
  char error[160]={0};
  pet_p4_miniapp_sprite_pack_t *sprites=calloc(1,sizeof(*sprites));
  bool ok=sprites && parse_runtime(&g_runtime,argv[1],argv[2],argv[3],sprites,error,sizeof(error));
  free(sprites);
  if (!ok) { fprintf(stderr,"%s\n",error); return 1; }
  g_runtime_mutex=(void *)1;
  if (argc==5 && !strcmp(argv[4],"formvault")) return exercise_private_form();
  if (argc==5 && !strcmp(argv[4],"vault")) return exercise_vault();
  if (argc==5 && !strcmp(argv[4],"restore") && !restore_app_runtime(&g_runtime)) return 1;
  for (unsigned i=0;i<3;i++) {
    printf("%s|%s|%s|%u\n",g_runtime.states[g_runtime.current_state],
      g_runtime.view.metric_value,g_runtime.view.headline,g_runtime.save_version);
    if (i<2 && !pet_p4_miniapp_dispatch_action(g_runtime.buttons[0].action,1000+i*100)) return 1;
  }
  if (argc==5 && !strcmp(argv[4],"save") && !save_app_runtime()) return 1;
  return 0;
}
#endif
