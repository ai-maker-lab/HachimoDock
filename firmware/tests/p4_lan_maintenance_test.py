from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def test_scoped_maintenance_dispatch(tmp_path):
    vendor = ROOT / "tests/vendor/cjson"
    binary = tmp_path / "maintenance"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                    "-Wno-deprecated-declarations", "-fsanitize=address,undefined", "-I", str(vendor),
                    str(ROOT / "tests/p4_lan_maintenance_test.c"), str(vendor / "cJSON.c"),
                    "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=10)

def test_resource_stream_dispatch_keeps_repair_scope(tmp_path):
    from p4_render_trace_test import function
    production = (ROOT / "main/pet_p4_lan_component.inc").read_text()
    unit = tmp_path / "repair.c"
    header = (ROOT / "main/pet_p4_miniapp.h").read_text()
    commit_constants = "\n".join(line for line in header.splitlines() if line.startswith("#define PET_P4_WIDGET_COMMIT_"))
    wire = (ROOT / "main/pet_p4_lan_component_wire.inc").read_text()
    unit.write_text(commit_constants + "\n" + r'''
#include "cJSON.h"
#include <stdbool.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <string.h>
#define PET_P4_MINIAPP_WIDGET_ID_MAX 48
#define PET_P4_WIDGET_TRANSFER_PROTOCOL "fixture"
#define PET_P4_WIDGET_CHUNK_BYTES 1024
#define WIDGET_TRANSFER_FILES_MAX 16
#define PET_CENTER_THUMB_BYTES 1568
#define MALLOC_CAP_SPIRAM 0
#define MALLOC_CAP_8BIT 0
#define heap_caps_malloc(n,caps) malloc(n)
typedef struct {cJSON *manifest;const uint8_t *record;size_t size;uint32_t sequence,generation,association;bool repair_only;uint8_t commit_reason;} bundle_job_t;
typedef struct {char widget_id[48];uint8_t resource_state;struct {char version[64];} package_metadata;} pet_p4_miniapp_catalog_entry_t;
static unsigned state, begins,chunks,commits,aborts;static bool current=true;
static bool component_socket_live(void *ignored){return current;}
static bool repair_route_current(const bundle_job_t *job){return current;}
static uint32_t esp_random(void){return 9;}
static void trust_hex(char *out,const uint8_t *p,size_t n){memset(out,'a',64);out[64]=0;}
static size_t pet_p4_miniapp_catalog_count(void){return 1;}
static bool pet_p4_miniapp_catalog_get(size_t i,pet_p4_miniapp_catalog_entry_t *item){
  assert(i==0);strcpy(item->widget_id,"demo");item->resource_state=state;return true;
}
static size_t pet_p4_miniapp_catalog_capacity(void){return 2;}
static bool pet_p4_miniapp_catalog_recovery_blocked(void){return false;}
static bool pet_p4_miniapp_lan_install_idle(void){return true;}
static bool pet_p4_miniapp_lan_new_id(const char *id){return false;}
static bool pet_p4_miniapp_lan_bundle_begin(cJSON *m,char *e,size_t cap){
  assert(cJSON_IsTrue(cJSON_GetObjectItem(m,"repairResources")));
  assert(!cJSON_HasObjectItem(m,"thumbOnly"));begins++;return true;
}
static bool component_chunk(const char *transfer,const char *path,const uint8_t *data,size_t len,uint32_t index,
 uint32_t offset,uint32_t bytes,uint32_t seq,char *scratch,size_t capacity,char *e,size_t cap){
  assert(!strcmp(path,"runtime/images/dog.p4i"));chunks++;return true;
}
static bool component_publish(void *ctx){return current;}
static void pet_p4_miniapp_lan_abort(cJSON *m){aborts++;}
static const char *failure;
static bool pet_p4_miniapp_lan_commit(cJSON *m,bool (*live)(void *),void *ctx,char *error,size_t cap){
  assert(live(ctx));commits++;if(failure) snprintf(error,cap,"%s",failure);return !failure;
}
''' + '\n'.join(function(production, n) for n in ("bundle_u32","bundle_begin","bundle_commit_reason","bundle_step")) + "\n" + function(wire, "bundle_wire_status") + r'''
int main(void){
 uint8_t record[128]={7,4,3};record[6]=32;memcpy(record+39,"demo",4);
 bundle_job_t job={.repair_only=true,.record=record,.size=43};
 for(state=0;state<=1;state++) assert(!bundle_step(&job,true));
 state=3;record[39]='x';assert(!bundle_step(&job,true));record[39]='d';
 for(int op=0;op<=6;op++){record[0]=op;assert(!bundle_step(&job,true));}
 record[0]=7;assert(!bundle_step(&job,false));assert(bundle_step(&job,true));assert(begins==1);
 assert(!bundle_step(&job,true));const char *paths[]={"runtime/center-thumb.match","runtime/speech.hab","runtime/app.wasm","runtime/images/dog.p4i"};
 for(int i=0;i<4;i++){record[0]=2;record[10]=strlen(paths[i]);memcpy(record+11,paths[i],record[10]);job.size=12+record[10];
   assert(bundle_step(&job,true)==(i==3));}
 assert(chunks==1 && job.sequence==1);
 record[0]=3;job.size=1;current=false;assert(!bundle_step(&job,true));current=true;
 assert(!bundle_step(&job,false));assert(bundle_step(&job,true));assert(commits==1);
 // The existing mode-26 lane and malformed/unbound mode-14 requests cannot opt in.
 record[1]=1;job.size=2;job.association=7;assert(!bundle_step(&job,true));assert(commits==1);
 job.repair_only=false;job.association=0;assert(!bundle_step(&job,true));assert(commits==1);
 job.association=7;record[1]=2;assert(!bundle_step(&job,true));assert(commits==1);
 record[1]=1;current=false;assert(!bundle_step(&job,true));current=true;assert(commits==1);
 assert(!bundle_step(&job,false));assert(commits==1);
 failure=PET_P4_WIDGET_COMMIT_AUDIO_BUSY;
 job.size=1;assert(!bundle_step(&job,true));assert(bundle_wire_status(0,&job)==0); // legacy client
 job.size=2;
 struct {const char *error;uint8_t code;} cases[]={
   {PET_P4_WIDGET_COMMIT_STORAGE_DEFERRED,16},{PET_P4_WIDGET_COMMIT_AUDIO_BUSY,17},
   {PET_P4_WIDGET_COMMIT_STORAGE_INTERRUPTED,18},{"component directories need recovery; stored packages were preserved",19},
   {"private-id: WASM first frame: private guest data",26},
   {"component commit failed: open /private/file errno=123",27},{"private unrecognized string",0},
   {"component commit failed: catalog readback failed; completion unknown",2},
   {"component catalog outcome unknown; inspect only, do not replay",2},
 };
 for(size_t i=0;i<sizeof(cases)/sizeof(cases[0]);i++){
   failure=cases[i].error;assert(!bundle_step(&job,true));
   assert(bundle_wire_status(0,&job)==cases[i].code);
   assert(bundle_wire_status(2,&job)==2); // publication already started
 }
 failure=NULL;assert(bundle_step(&job,true));assert(bundle_wire_status(1,&job)==1);
 job.record=NULL;assert(bundle_step(&job,false));assert(aborts==1);cJSON_Delete(job.manifest);return 0;
}
''')
    vendor = ROOT / 'tests/vendor/cjson'
    exe = tmp_path / 'repair'
    subprocess.run(['cc','-std=c11','-fsanitize=address,undefined','-Wno-deprecated-declarations',
                    '-I',str(vendor),str(unit),str(vendor/'cJSON.c'),'-o',str(exe)],check=True)
    subprocess.run([str(exe)],check=True,timeout=10)


def test_lan_control_audio_idle_separation_and_semaphore_wakeup(tmp_path):
    from p4_render_trace_test import function
    comp = (ROOT / "main/pet_p4_lan_component.inc").read_text()
    panel = (ROOT / "main/pet_p4_lan_panel.inc").read_text()
    protocol = (ROOT / "main/pet_p4_protocol.c").read_text()
    lan_h = (ROOT / "main/pet_p4_lan.h").read_text()
    enums = lan_h[lan_h.index("typedef enum {"):lan_h.index("#include \"pet_p4_font_delivery.h\"")]
    unit = tmp_path / "control_audio_gate.c"
    unit.write_text(r'''
#include "cJSON.h"
#include <assert.h>
#include <math.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PET_P4_INPUT_MAX_BINDINGS 16
#include "pet_p4_sleep_schedule_wire.h"
#define PET_P4_MINIAPP_WIDGET_ID_MAX 48
#define PET_P4_WIDGET_TRANSFER_PROTOCOL "fixture"
#define PET_P4_WIDGET_CHUNK_BYTES 1024
#define WIDGET_TRANSFER_FILES_MAX 16
#define PET_CENTER_THUMB_BYTES 1568
#define PET_AUDIO_MASTER_VOLUME_ENGINE "fixture"
#define PET_P4_BUBBLE_OPACITY_MIN 40
#define PET_P4_BUBBLE_OPACITY_MAX 100
#define LAN_MAINTENANCE_MODE 26
#define LAN_RUNTIME_EVENTS_MODE 24
#define LAN_WIDGET_BOARD_BYTES 15
#define LAN_APP_HEADER 5
#define LAN_APPEARANCE_REPLY_MAX 128
#define PET_RUNTIME_EVENT_REPLY_MAX 256
#define MALLOC_CAP_SPIRAM 0
#define MALLOC_CAP_8BIT 0
#define heap_caps_malloc(n,c) malloc(n)
#define ESP_OK 0
#define pdTRUE 1
#define portMAX_DELAY -1
#define pdMS_TO_TICKS(ms) (ms)
enum { APP_POLL, APP_VALIDATE, APP_SNAPSHOT, APP_IMAGE };
typedef int esp_err_t;
typedef int *SemaphoreHandle_t;
typedef struct {
  char board_device_id[16];
  char screen_page[16];
  bool asset_transfer_active;
  uint64_t last_update_ms;
  int stats;
} pet_p4_runtime_state_t;
typedef struct { uint8_t volume; bool confirmed, persisted, save_pending; } pet_audio_volume_status_t;
typedef struct { char widget_id[48]; uint8_t resource_state; struct { char version[64]; } package_metadata; } pet_p4_miniapp_catalog_entry_t;
''' + enums + r'''
static int lock_mem, done_mem;
static SemaphoreHandle_t lock = &lock_mem;
static uint32_t generation = 5;
static atomic_bool control_trusted = true, usb_client_active;
static unsigned sem_creates, sem_gives, sem_takes, delays, appearance_calls, bundle_admitted_calls;
static unsigned kb_calls, maint_starts, app_calls, wd_calls, rt_calls, reboot_calls, input_writes, input_resets, removes, opacity_writes, mic_enables, mic_disables, comp_begins;
static bool complete_on_wait;
static void complete_scheduled_op(void);
static SemaphoreHandle_t xSemaphoreCreateBinary(void) { sem_creates++; return &done_mem; }
static int xSemaphoreTake(SemaphoreHandle_t s, int wait) {
  if (s == &done_mem) {
    sem_takes++;
    if (wait > 0 && complete_on_wait) {
      complete_on_wait = false;
      complete_scheduled_op();
    }
    if (done_mem) { done_mem = 0; return pdTRUE; }
    return 0;
  }
  return pdTRUE;
}
static void xSemaphoreGive(SemaphoreHandle_t s) {
  if (s == &done_mem) { sem_gives++; done_mem = 1; }
}
static void vTaskDelay(int t) { (void)t; delays++; }
static uint64_t clock_ms(void) { return 1000; }
static int64_t esp_timer_get_time(void) { return 1000000; }
static uint32_t esp_random(void) { return 7; }
static bool volume_available(void) { return true; }
static bool pet_device_wifi_online(void) { return true; }
static uint32_t pet_device_wifi_association(void) { return 9; }
static bool pet_p4_ota_active(void) { return false; }
static bool pet_p4_diagnostics_reboot_pending(void) { return false; }
static bool pet_p4_appearance_active(void) { return false; }
static bool pet_p4_appearance_mutation_blocked(void) { return false; }
static bool pet_p4_state_usb_client_connected(const pet_p4_runtime_state_t *s, uint64_t n) { (void)s;(void)n; return false; }
static const char *pet_p4_boot_identity(void) { return "0123456789abcdef"; }
static bool component_socket_live(void *u) { (void)u; return true; }
static bool pet_p4_lan_appearance_current(void *r) { (void)r; return true; }
static void pet_p4_handle_lan_appearance(pet_p4_runtime_state_t *s, unsigned a, const cJSON *p, void *r) {
  (void)s;(void)a;(void)p;(void)r; appearance_calls++;
}
static bool install_idle = true;
static bool pet_p4_miniapp_lan_install_idle(void) { return install_idle; }
static bool pet_p4_miniapp_lan_new_id(const char *id) { (void)id; return true; }
static size_t pet_p4_miniapp_catalog_count(void) { return 0; }
static size_t pet_p4_miniapp_catalog_capacity(void) { return 4; }
static bool pet_p4_miniapp_transfer_begin(const cJSON *p, char *e, size_t n) { (void)p;(void)e;(void)n; comp_begins++; return false; }
static bool pet_p4_miniapp_lan_commit(const cJSON *p, bool (*pub)(void *), void *c, char *e, size_t n) { (void)p;(void)pub;(void)c;(void)e;(void)n; return true; }
static void pet_p4_miniapp_lan_abort(const cJSON *p) { (void)p; }
static void pet_p4_miniapp_sync_stats(int *s) { (void)s; }
static bool pet_p4_miniapp_transfer_chunk(const cJSON *p, char *e, size_t n) { (void)p;(void)e;(void)n; return true; }
static bool pet_p4_miniapp_lan_bundle_chunk(const cJSON *p, char *e, size_t n) { (void)p;(void)e;(void)n; return true; }
static bool pet_p4_miniapp_background_start_paired(const char *id, const uint32_t *c, uint64_t *r, char *e, size_t n, bool (*pin)(void), void (*unpin)(void)) {
  (void)id;(void)c;(void)r;(void)e;(void)n;(void)pin;(void)unpin; maint_starts++; return true;
}
static cJSON *pet_p4_widget_inventory(const pet_p4_runtime_state_t *s, const char *rid) {
  (void)s;(void)rid; cJSON *r = cJSON_CreateObject(); cJSON_AddArrayToObject(r, "items"); return r;
}
static cJSON *pet_p4_background_program_reply(pet_p4_runtime_state_t *s, const char *topic, const cJSON *q,
    bool (*start_fn)(const char *, const uint32_t *, uint64_t *, char *, size_t)) {
  (void)s;(void)q;
  if (!strcmp(topic, "widget/program-start")) { uint64_t reg = 0; char err[16] = {0}; start_fn("w", NULL, &reg, err, sizeof(err)); }
  cJSON *r = cJSON_CreateObject(); cJSON_AddBoolToObject(r, "ok", true); return r;
}
static cJSON *pet_p4_keyboard_config(const cJSON *q, const char *board) {
  (void)q;(void)board; kb_calls++; cJSON *r = cJSON_CreateObject(); cJSON_AddBoolToObject(r, "ok", true); return r;
}
static cJSON *lan_bubble_run(const cJSON *q, pet_p4_runtime_state_t *s, bool admitted) {
  (void)q;(void)s; cJSON *r = cJSON_CreateObject(); cJSON_AddBoolToObject(r, "ok", admitted); return r;
}
static bool pet_p4_input_handle_config(const cJSON *q, bool d, void *e, void *n) { (void)q;(void)d;(void)e;(void)n; input_writes++; return true; }
static cJSON *pet_p4_input_config_state(const char *id, const char *board) { (void)id;(void)board; cJSON *r = cJSON_CreateObject(); cJSON_AddBoolToObject(r, "ok", true); return r; }
static esp_err_t pet_p4_input_reset_config(void) { input_resets++; return ESP_OK; }
static esp_err_t pet_p4_audio_wifi_ptt_enable(bool en) { if (en) mic_enables++; else mic_disables++; return ESP_OK; }
static void pet_p4_lan_voice_cancel(void) {}
static esp_err_t pet_audio_volume_get(pet_audio_volume_status_t *v) { *v = (pet_audio_volume_status_t){50, true, true, false}; return ESP_OK; }
static cJSON *pet_p4_diagnostics_lan_snapshot(const pet_p4_runtime_state_t *s) { (void)s; cJSON *r = cJSON_CreateObject(); cJSON_AddBoolToObject(r, "ok", true); cJSON_AddObjectToObject(r, "runtime"); return r; }
static bool pet_p4_bubble_opacity_set(pet_p4_runtime_state_t *s, uint8_t op) { (void)s;(void)op; opacity_writes++; return true; }
static uint8_t pet_p4_bubble_opacity_get(void) { return 80; }
static int schedule_writes;
static pet_setting_gate_t audio_gate, diagnostic_gate, write_gate;
pet_setting_gate_t pet_setting_audio_gate(void) { return audio_gate; }
void pet_sleep_schedule_add_readiness(cJSON *runtime, const char *board, const char *boot, pet_setting_gate_t gate) {
  assert(runtime && !strcmp(board,"p4-010203040506") && !strcmp(boot,"0123456789abcdef"));
  diagnostic_gate = gate;
}
cJSON *pet_sleep_schedule_reply(const cJSON *request, const char *board, const char *boot, bool usb, pet_setting_gate_t gate) {
  assert(request && !usb && !strcmp(board, "p4-010203040506") && !strcmp(boot, "0123456789abcdef"));
  write_gate = gate;
  bool writable = gate == PET_SETTING_READY;
  if (writable) schedule_writes++;
  cJSON *reply = cJSON_CreateObject();
  cJSON_AddBoolToObject(reply, "ok", writable);
  return reply;
}
static int boot_target_writes;
static cJSON *pet_boot_target_reply(const cJSON *request, const char *board, const char *boot, bool usb, bool writable) {
  assert(request && !usb && !strcmp(board, "p4-010203040506") && !strcmp(boot, "0123456789abcdef"));
  if (writable) boot_target_writes++;
  cJSON *reply = cJSON_CreateObject();
  cJSON_AddBoolToObject(reply, "ok", writable);
  return reply;
}
static bool pet_p4_miniapp_remove(const char *id, char *e, size_t n) { (void)id;(void)e;(void)n; removes++; return true; }
static bool pet_p4_miniapp_remove_preserving_save(const char *id, char *e, size_t n) { (void)id;(void)e;(void)n; removes++; return true; }
static size_t runtime_event_exchange(pet_p4_runtime_state_t *s, const uint8_t *p, const cJSON *q, uint8_t *out, uint64_t now) {
  (void)s;(void)p;(void)q;(void)now; rt_calls++; out[0] = 1; return 1;
}
static bool app_exchange(const uint8_t *p, const cJSON *q, uint8_t *reply, const char *b, uint64_t now) {
  (void)p;(void)q;(void)b;(void)now; app_calls++; reply[0] = 1; return true;
}
static bool pet_p4_widget_data_apply_lan(const cJSON *q, uint64_t now) { (void)q;(void)now; wd_calls++; return true; }
static unsigned desktop_calls;
static cJSON *pet_p4_desktop_input_reply(const pet_p4_runtime_state_t *s, const cJSON *q) {
  (void)s; assert(q); desktop_calls++; return cJSON_CreateObject();
}
static bool pet_p4_diagnostics_schedule_reboot(const pet_p4_runtime_state_t *s) { (void)s; reboot_calls++; return true; }
static bool component_chunk(const char *t, const char *p, const uint8_t *d, size_t s, uint32_t fi, uint32_t o, uint32_t fb, uint32_t sq, char *sc, size_t cap, char *e, size_t es) {
  (void)t;(void)p;(void)d;(void)s;(void)fi;(void)o;(void)fb;(void)sq;(void)sc;(void)cap;(void)e;(void)es; return true;
}
static bool component_publish(void *u) { (void)u; return true; }
typedef struct { cJSON *manifest; const uint8_t *record; size_t size; uint32_t sequence, generation, association; bool repair_only; uint8_t commit_reason; } bundle_job_t;
static bool bundle_step(bundle_job_t *j, bool admitted) { (void)j; if (admitted) bundle_admitted_calls++; return admitted; }
enum component_phase { COMPONENT_EMPTY, COMPONENT_QUEUED, COMPONENT_RUNNING, COMPONENT_DONE };
typedef struct {
  enum component_phase phase; uint8_t operation; uint32_t token;
  char id[33], digest[65]; const uint8_t *files[2]; size_t sizes[2];
  int fd; int64_t until; uint8_t result; bool publication_started;
  bundle_job_t *bundle; unsigned action; const cJSON *keyboard_request;
  cJSON **keyboard_reply; uint32_t paired_generation; char *appearance_reply;
  const uint8_t *target_prefix;
} delivery_t;
static delivery_t delivery;
static uint32_t next_component_token;
static SemaphoreHandle_t control_done_sem;
static const char *const component_paths[] = {"buttons.json", "runtime/widget.json"};
static pet_p4_runtime_state_t g_state = {.board_device_id = "p4-010203040506", .screen_page = "app"};
static uint32_t scheduled_token;
static bool pet_p4_lan_schedule_control(uint32_t token) { scheduled_token = token; return true; }
''' + function(protocol, "pet_setting_asset_gate") + "\n" + function(comp, "bundle_u32") + "\n" + function(comp, "maintenance_pin") + "\n" + function(comp, "maintenance_unpin") + "\n" + function(comp, "maintenance_start") + "\n" + function(panel, "lan_panel_run") + "\n" + function(comp, "pet_p4_lan_control_run") + "\n" + function(comp, "queue_delivery") + r'''
static uint8_t run_op(uint8_t op, unsigned action, const cJSON *req, cJSON **reply, char *app_reply, const uint8_t *prefix, bundle_job_t *bundle, bool admitted, bool audio_idle) {
  delivery = (delivery_t){
    .phase = COMPONENT_QUEUED, .operation = op, .token = ++next_component_token,
    .action = action, .keyboard_request = req, .keyboard_reply = reply,
    .paired_generation = generation, .appearance_reply = app_reply,
    .target_prefix = prefix, .bundle = bundle
  };
  pet_p4_lan_control_run(&g_state, delivery.token, admitted ? PET_SETTING_READY : PET_SETTING_STORAGE, audio_idle);
  assert(delivery.phase == COMPONENT_DONE);
  delivery.phase = COMPONENT_EMPTY;
  return delivery.result;
}
static void complete_scheduled_op(void) {
  pet_p4_lan_control_run(&g_state, scheduled_token, PET_SETTING_READY, false);
}
int main(void) {
  uint8_t prefix[36] = {0};
  memcpy(prefix, "0123456789abcdefp4-010203040506", 31);
  prefix[34] = 9;
  cJSON *empty = cJSON_Parse("{}");
  cJSON *reply = NULL;
  char buf[64] = {0};

  /* While audio is busy (audio_idle == false), RAM-only LAN control modes stay admitted! */
  assert(run_op(PET_LAN_CONTROL_APP_HOST, APP_POLL, NULL, NULL, buf, prefix, NULL, true, false) == 1 && app_calls == 1);
  assert(run_op(PET_LAN_CONTROL_WIDGET_DATA, 0, empty, NULL, NULL, prefix, NULL, true, false) == 1 && wd_calls == 1);
  assert(run_op(LAN_RUNTIME_EVENTS_MODE, 0, NULL, NULL, buf, prefix, NULL, true, false) == 1 && rt_calls == 1);
  assert(run_op(PET_LAN_CONTROL_DESKTOP_INPUT, 0, empty, &reply, NULL, prefix, NULL, true, false) == 1);
  cJSON_Delete(reply); reply = NULL;
  assert(run_op(PET_LAN_CONTROL_DESKTOP_INPUT, 0, empty, &reply, NULL, prefix, NULL, false, true) == 0);
  prefix[30] ^= 1;
  assert(run_op(PET_LAN_CONTROL_DESKTOP_INPUT, 0, empty, &reply, NULL, prefix, NULL, true, false) == 0);
  prefix[30] ^= 1;
  atomic_store(&usb_client_active, true);
  assert(run_op(PET_LAN_CONTROL_DESKTOP_INPUT, 0, empty, &reply, NULL, prefix, NULL, true, false) == 0);
  atomic_store(&usb_client_active, false);
  assert(!reply && desktop_calls == 1);
  for (unsigned op = 0; op < 5; op++) {
    prefix[35] = op;
    reply = NULL;
    uint8_t res = run_op(LAN_MAINTENANCE_MODE, 0, empty, &reply, NULL, prefix, NULL, true, false);
    assert(res == (op != 3 ? 1 : 0));
    cJSON_Delete(reply);
  }
  assert(maint_starts == 0);
  prefix[35] = 3; reply = NULL;
  assert(run_op(LAN_MAINTENANCE_MODE, 0, empty, &reply, NULL, prefix, NULL, true, true) == 1 && maint_starts == 1);
  cJSON_Delete(reply);

  /* Keyboard read works with audio_idle == false; keyboard write requires audio_idle == true. */
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_KEYBOARD, 0, empty, &reply, NULL, NULL, NULL, true, false) == 1 && kb_calls == 1);
  cJSON_Delete(reply);
  cJSON *kb_write = cJSON_Parse("{\"enabled\":true}");
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_KEYBOARD, 0, kb_write, &reply, NULL, NULL, NULL, true, false) == 0 && kb_calls == 1);
  assert(run_op(PET_LAN_CONTROL_KEYBOARD, 0, kb_write, &reply, NULL, NULL, NULL, true, true) == 1 && kb_calls == 2);
  cJSON_Delete(reply); cJSON_Delete(kb_write);

  /* Panel RAM-only / read-only ops work while audio is busy; flash/NVS panel writes require audio_idle. */
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_RETURN_HOME, NULL, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsTrue(cJSON_GetObjectItem(reply, "ok")) && !strcmp(g_state.screen_page, "main"));
  cJSON_Delete(reply);
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_DISABLE_MICROPHONE, NULL, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsTrue(cJSON_GetObjectItem(reply, "ok")) && mic_disables == 1);
  cJSON_Delete(reply);
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BUBBLE_OPACITY, empty, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsTrue(cJSON_GetObjectItem(reply, "ok")) && opacity_writes == 0);
  cJSON_Delete(reply);
  cJSON *op_write = cJSON_Parse("{\"opacity\":70}");
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BUBBLE_OPACITY, op_write, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && opacity_writes == 0);
  cJSON_Delete(reply);
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BUBBLE_OPACITY, op_write, &reply, NULL, NULL, NULL, true, true) == 1);
  assert(cJSON_IsTrue(cJSON_GetObjectItem(reply, "ok")) && opacity_writes == 1);
  cJSON_Delete(reply); cJSON_Delete(op_write);
  assert(PET_LAN_PANEL_SLEEP_SCHEDULE == 15);
  reply = NULL;
  atomic_store(&control_trusted, false);
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_SLEEP_SCHEDULE, empty, &reply, NULL, NULL, NULL, true, true) == 0);
  assert(!reply && schedule_writes == 0);
  atomic_store(&control_trusted, true);
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_SLEEP_SCHEDULE, empty, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && schedule_writes == 0);
  assert(write_gate == PET_SETTING_AUDIO_BUSY);
  cJSON_Delete(reply); reply = NULL;
  for (int i=0; i<4; ++i) {
    bool admitted = i!=0, audio_idle = i==3;
    g_state.asset_transfer_active = i==1;
    audio_gate = PET_SETTING_MUSIC;
    const pet_setting_gate_t expect[] = {PET_SETTING_STORAGE, PET_SETTING_ASSET_TRANSFER,
                                         PET_SETTING_MUSIC, PET_SETTING_READY};
    assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_READ_DIAGNOSTICS, NULL, &reply, NULL, NULL, NULL, admitted, audio_idle) == 1);
    assert(diagnostic_gate == expect[i] && !schedule_writes);
    cJSON_Delete(reply); reply = NULL;
    if (!audio_idle) {
      assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_SLEEP_SCHEDULE, empty, &reply, NULL, NULL, NULL, admitted, audio_idle) == 1);
      assert(write_gate == diagnostic_gate && !schedule_writes);
      cJSON_Delete(reply); reply = NULL;
    }
  }
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_SLEEP_SCHEDULE, empty, &reply, NULL, NULL, NULL, true, true) == 1);
  assert(cJSON_IsTrue(cJSON_GetObjectItem(reply, "ok")) && schedule_writes == 1);
  cJSON_Delete(reply);
  assert(PET_LAN_PANEL_BOOT_TARGET == 16);
  cJSON *target = cJSON_Parse("{\"componentId\":\"focus_timer\"}");
  reply = NULL;
  atomic_store(&control_trusted, false);
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BOOT_TARGET, target, &reply, NULL, NULL, NULL, true, true) == 0);
  assert(!reply && boot_target_writes == 0);
  atomic_store(&control_trusted, true);
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BOOT_TARGET, target, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && boot_target_writes == 0);
  cJSON_Delete(reply); reply = NULL;
  install_idle = false;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BOOT_TARGET, target, &reply, NULL, NULL, NULL, true, true) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && boot_target_writes == 0);
  cJSON_Delete(reply); reply = NULL;
  install_idle = true;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_BOOT_TARGET, target, &reply, NULL, NULL, NULL, true, true) == 1);
  assert(cJSON_IsTrue(cJSON_GetObjectItem(reply, "ok")) && boot_target_writes == 1);
  cJSON_Delete(reply); cJSON_Delete(target);
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_WRITE_INPUT, empty, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && input_writes == 0);
  cJSON_Delete(reply);
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_RESET_INPUT, NULL, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && input_resets == 0);
  cJSON_Delete(reply);
  cJSON *rm = cJSON_Parse("{\"componentId\":\"demo\",\"preserveSave\":false}");
  reply = NULL;
  assert(run_op(PET_LAN_CONTROL_PANEL, PET_LAN_PANEL_REMOVE_COMPONENT, rm, &reply, NULL, NULL, NULL, true, false) == 1);
  assert(cJSON_IsFalse(cJSON_GetObjectItem(reply, "ok")) && removes == 0);
  cJSON_Delete(reply); cJSON_Delete(rm);

  /* Appearance, bundle, and component installs require audio_idle. */
  memset(buf, 0, sizeof(buf));
  assert(run_op(PET_LAN_CONTROL_APPEARANCE, 0, empty, NULL, buf, NULL, NULL, true, false) == 1 && buf[0] == 2 && appearance_calls == 0);
  bundle_job_t bjob = {0};
  assert(run_op(14, 0, NULL, NULL, NULL, NULL, &bjob, true, false) == 0 && bundle_admitted_calls == 0);
  assert(run_op(14, 0, NULL, NULL, NULL, NULL, &bjob, true, true) == 1 && bundle_admitted_calls == 1);
  assert(run_op(PET_LAN_CONTROL_COMPONENT, 0, NULL, NULL, NULL, NULL, NULL, true, false) == 0 && comp_begins == 0);
  assert(run_op(PET_LAN_CONTROL_COMPONENT, 0, NULL, NULL, NULL, NULL, NULL, true, true) == 0 && comp_begins == 1);

  /* queue_delivery lazily creates control_done_sem, waits on it, and wakes without vTaskDelay. */
  delivery = (delivery_t){ .operation = PET_LAN_CONTROL_WIDGET_DATA, .keyboard_request = empty, .target_prefix = prefix };
  complete_on_wait = true;
  unsigned wd_before = wd_calls;
  assert(queue_delivery(false) == 1);
  assert(wd_calls == wd_before + 1 && sem_creates == 1 && sem_gives >= 1 && sem_takes >= 2 && delays == 0);
  cJSON_Delete(empty);
  return 0;
}
''')
    vendor = ROOT / 'tests/vendor/cjson'
    exe = tmp_path / 'control_audio_gate'
    subprocess.run(['cc', '-std=c11', '-fsanitize=address,undefined', '-Wall', '-Wextra', '-Werror',
                    '-Wno-unused-function', '-Wno-deprecated-declarations', '-I', str(vendor), '-I', str(ROOT / "main"),
                    str(unit), str(vendor / 'cJSON.c'), '-o', str(exe)], check=True)
    subprocess.run([str(exe)], check=True, timeout=10)

    # Also verify LAN worker select(), listen backlog 8, offline worker start, and lease refresh hooks.
    lan_c = (ROOT / "main/pet_p4_lan.c").read_text()
    assert "listen(fd, 8)" in lan_c
    assert "select(max_fd + 1, &readable, NULL, NULL, &timeout)" in lan_c
    start_fn = function(lan_c, "pet_p4_lan_start")
    assert "pet_device_wifi_online()" not in start_fn
    assert "lan_touch_client_seen(request_generation);" in (ROOT / "main/pet_p4_lan_component_wire.inc").read_text()
    assert "lan_touch_client_seen(request_generation);" in (ROOT / "main/pet_p4_lan_ota.inc").read_text()
    handle_peer = function(lan_c, "handle_peer")
    assert "LAN_COMPONENT_AV_MODE" in handle_peer.split("client_seen_ms = clock_ms();")[0].split("const bool usb_active")[1]
    assert "state->session_voice_lan_button && !lan_voice_held()" in function(lan_c, "pet_p4_lan_process")
