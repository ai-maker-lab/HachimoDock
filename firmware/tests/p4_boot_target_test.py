"""Run the device boot preference and catalog gates against a volatile NVS fixture."""
from pathlib import Path
import subprocess

from p4_render_trace_test import function

MAIN = Path(__file__).resolve().parents[1] / "main"


def test_boot_target_persistence_and_catalog(tmp_path):
    capacity = next(line for line in (MAIN / "pet_p4_miniapp.h").read_text().splitlines()
                    if line.startswith("#define PET_P4_MINIAPP_WIDGET_ID_MAX "))
    (tmp_path / "freertos").mkdir()
    for name, declarations in {
        "pet_p4_miniapp.h": capacity + """
bool pet_p4_miniapp_storage_busy(void);
bool pet_p4_miniapp_boot_component(const char *, bool);
""",
        "esp_system.h": """
typedef enum { ESP_RST_POWERON, ESP_RST_SW, ESP_RST_DEEPSLEEP, ESP_RST_PANIC,
               ESP_RST_INT_WDT, ESP_RST_TASK_WDT, ESP_RST_WDT } esp_reset_reason_t;
esp_reset_reason_t esp_reset_reason(void);
""",
        "freertos/FreeRTOS.h": """
#include <assert.h>
typedef int portMUX_TYPE;
#define portMUX_INITIALIZER_UNLOCKED 0
#define portENTER_CRITICAL(p) do { assert(!*(p)); *(p) = 1; } while (0)
#define portEXIT_CRITICAL(p) do { assert(*(p)); *(p) = 0; } while (0)
""",
        "nvs.h": """
typedef int esp_err_t;
typedef unsigned nvs_handle_t;
enum { ESP_OK = 0, NVS_READONLY = 1, NVS_READWRITE = 2 };
esp_err_t nvs_open(const char *, int, nvs_handle_t *);
esp_err_t nvs_get_str(nvs_handle_t, const char *, char *, size_t *);
esp_err_t nvs_set_str(nvs_handle_t, const char *, const char *);
esp_err_t nvs_commit(nvs_handle_t);
void nvs_close(nvs_handle_t);
""",
    }.items():
        (tmp_path / name).write_text(declarations + "\n")

    miniapp = (MAIN / "pet_p4_miniapp.c").read_text()
    gates = "\n".join(function(miniapp, name) for name in (
        "safe_widget_id", "catalog_find", "catalog_id_visible", "catalog_item_visible",
        "catalog_entry_visible", "pet_p4_miniapp_boot_component",
        "pet_p4_miniapp_remove", "pet_p4_miniapp_remove_preserving_save"))
    gates += function(miniapp, "catalog_restore_runtime")
    gates += function((MAIN / "pet_p4_catalog_retire.inc").read_text(), "retire_services")
    # Compile the unmodified translation unit in the fixture directory so the
    # lightweight miniapp header replaces hardware-only includes.
    unit = tmp_path / "target.c"
    unit.write_text((MAIN / "pet_p4_boot_target.c").read_text() + r'''
static esp_reset_reason_t reason;
esp_reset_reason_t esp_reset_reason(void) { return reason; }

static char durable[64], pending[64];
static size_t length;
static unsigned handle, commits;
static bool fail_open, fail_set, fail_commit;
int nvs_open(const char *name, int mode, unsigned *h) {
  assert(!target_lock && !handle && !strcmp(name, "pet_boot"));
  if (fail_open || (!length && mode == NVS_READONLY)) return -1;
  *h = handle = mode;
  return ESP_OK;
}
int nvs_get_str(unsigned h, const char *key, char *out, size_t *size) {
  assert(h == handle && h == NVS_READONLY && !strcmp(key,"component_v1"));
  if (*size < length) { *size = length; return -1; }
  memcpy(out,durable,length);
  *size = length;
  return ESP_OK;
}
int nvs_set_str(unsigned h, const char *key, const char *id) {
  assert(h == handle && h == NVS_READWRITE && !strcmp(key,"component_v1"));
  if (fail_set) return -1;
  assert(strlen(id) < sizeof(pending));
  strcpy(pending,id);
  return ESP_OK;
}
int nvs_commit(unsigned h) {
  assert(h == handle && h == NVS_READWRITE);
  if (fail_commit) return -1;
  length = strlen(pending)+1;
  memcpy(durable,pending,length);
  ++commits;
  return ESP_OK;
}
void nvs_close(unsigned h) {
  assert(handle && h == handle);
  handle = 0;
  pending[0] = 0;
}

typedef struct { char widget_id[PET_P4_MINIAPP_WIDGET_ID_MAX]; int resource_state; } miniapp_catalog_item_t;
static miniapp_catalog_item_t g_catalog[40] = {
  {"notes",1}, {"focus_timer",1}, {"music-player",1}, {"incomplete",0}
};
static size_t g_catalog_count = 4;
static char g_boot_last_opened[PET_P4_MINIAPP_WIDGET_ID_MAX];
static bool g_catalog_recovery_blocked, busy, locked, activate_ok = true;
static struct { bool active; char widget_id[PET_P4_MINIAPP_WIDGET_ID_MAX]; } g_runtime;
static unsigned activations;
bool pet_p4_miniapp_storage_busy(void) { return busy; }
static void miniapp_runtime_lock(void) { assert(!locked); locked = true; }
static void miniapp_runtime_unlock(void) { assert(locked); locked = false; }
static bool activate_catalog_index_in_memory(size_t index) {
  assert(!locked && index < g_catalog_count);
  ++activations;
  if (!activate_ok) return false;
  g_runtime.active = true;
  strcpy(g_runtime.widget_id,g_catalog[index].widget_id);
  return true;
}
static bool remove_ok, last_preserve;
static bool retire_services(unsigned,const char*,const miniapp_catalog_item_t*);
static bool remove_component(const char *id, char *error, size_t size, bool preserve) {
  (void)error; (void)size;
  assert(id && *id);
  last_preserve = preserve;
  return remove_ok && retire_services(0,id,NULL);
}
''' + gates + r'''
static void selected(const char *id) {
  char out[PET_P4_MINIAPP_WIDGET_ID_MAX];
  pet_boot_target_get(out,sizeof(out));
  assert(!strcmp(out,id) && !locked && !target_lock && !handle);
}
static bool boot(esp_reset_reason_t cause) {
  reason = cause;
  memset(&g_runtime,0,sizeof(g_runtime));
  memset(target,0,sizeof(target));
  return pet_boot_target_load() && pet_boot_target_open();
}
int main(void) {
  assert(!boot(ESP_RST_POWERON));
  selected("");
  assert(pet_boot_target_save("") && !commits);
  assert(!pet_boot_target_save(NULL) && !pet_boot_target_save("../notes"));
  assert(!pet_boot_target_save("missing") && !pet_boot_target_save("music-player"));
  assert(!pet_boot_target_save("incomplete"));
  g_catalog_recovery_blocked = true;
  assert(!pet_boot_target_save("notes"));
  g_catalog_recovery_blocked = false;
  busy = true;
  assert(!pet_boot_target_save("notes"));
  busy = false;
  assert(!commits && !activations);

  /* Saving is idempotent and does not navigate. Resolve by ID after reordering. */
  assert(pet_boot_target_save("focus_timer") && pet_boot_target_save("focus_timer"));
  assert(commits == 1 && !activations && !strcmp(durable,"focus_timer"));
  miniapp_catalog_item_t temp = g_catalog[0];
  g_catalog[0] = g_catalog[1]; g_catalog[1] = temp;
  assert(boot(ESP_RST_DEEPSLEEP) && !strcmp(g_runtime.widget_id,"focus_timer"));
  assert(pet_boot_target_open() && activations == 1);
  const esp_reset_reason_t failures[] = { ESP_RST_PANIC, ESP_RST_INT_WDT, ESP_RST_TASK_WDT, ESP_RST_WDT };
  for (unsigned i=0; i<sizeof(failures)/sizeof(*failures); ++i) {
    assert(!boot(failures[i]) && activations == 1);
    selected("focus_timer");
  }
  assert(boot(ESP_RST_SW) && activations == 2 && commits == 1);

  /* No activation of a missing/hidden/incomplete package after a catalog change. */
  g_catalog[0].resource_state = 2;
  assert(!boot(ESP_RST_POWERON));
  g_catalog[0].resource_state = 1;
  strcpy(g_catalog[0].widget_id,"other");
  assert(!boot(ESP_RST_POWERON) && activations == 2);
  strcpy(g_catalog[0].widget_id,"focus_timer");
  activate_ok = false;
  assert(!boot(ESP_RST_POWERON) && !g_runtime.active);
  activate_ok = true;
  assert(boot(ESP_RST_POWERON));

  /* A failed NVS operation cannot acknowledge or publish a new choice. */
  bool *faults[] = {&fail_open,&fail_set,&fail_commit};
  for (unsigned i=0; i<sizeof(faults)/sizeof(*faults); ++i) {
    *faults[i] = true;
    assert(!pet_boot_target_save("notes"));
    *faults[i] = false;
    selected("focus_timer");
    assert(boot(ESP_RST_SW) && !strcmp(g_runtime.widget_id,"focus_timer") && commits == 1);
  }
  assert(pet_boot_target_save("") && !boot(ESP_RST_DEEPSLEEP));
  selected("");

  /* A failed uninstall and uninstalling another app retain the original choice.
   * Both successful uninstall paths clear it, even when save data is retained. */
  assert(pet_boot_target_save("focus_timer"));
  assert(!pet_p4_miniapp_remove_preserving_save("focus_timer",NULL,0) && last_preserve);
  remove_ok = true;
  assert(pet_p4_miniapp_remove("notes",NULL,0) && !last_preserve);
  assert(boot(ESP_RST_SW));
  assert(pet_p4_miniapp_remove_preserving_save("focus_timer",NULL,0) && last_preserve);
  assert(!boot(ESP_RST_SW));
  assert(pet_boot_target_save("notes") && pet_p4_miniapp_remove("notes",NULL,0) && !last_preserve);
  assert(!boot(ESP_RST_SW));

  /* Exercise actual first-activation choice and the final open after builtins.
   * Neither a different last-opened app nor a large catalog adds a load. */
  for (size_t n=20; n<=40; n+=20) {
    g_catalog_count=n;
    strcpy(g_catalog[n-1].widget_id,"target");
    g_catalog[n-1].resource_state=1;
    assert(pet_boot_target_save("target"));
    for (int preferred=0; preferred<(int)n; preferred+=(int)n-1) {
      unsigned before=activations;
      memset(&g_runtime,0,sizeof(g_runtime));
      reason=ESP_RST_DEEPSLEEP;
      assert(catalog_restore_runtime(preferred,pet_boot_target_load()));
      assert(!strcmp(g_boot_last_opened,g_catalog[preferred].widget_id));
      assert(pet_boot_target_open() && activations==before+1 && !strcmp(g_runtime.widget_id,"target"));
    }
    reason=ESP_RST_PANIC;
    assert(catalog_restore_runtime(0,pet_boot_target_load()) && !strcmp(g_runtime.widget_id,"focus_timer"));
    assert(!g_boot_last_opened[0]);
    reason=ESP_RST_POWERON;
    g_catalog[n-1].resource_state=3;
    assert(catalog_restore_runtime(1,pet_boot_target_load()) && !strcmp(g_runtime.widget_id,"notes"));
    g_catalog_count=0;
    unsigned before=activations;
    assert(catalog_restore_runtime(-1,pet_boot_target_load()) && activations==before);
    g_catalog_count=n;
    g_catalog[n-1].resource_state=1;
    assert(retire_services(0,"target",&g_catalog[n-1]));
    selected("target");
    fail_commit=true;
    assert(!retire_services(0,"target",NULL));
    fail_commit=false;
    selected("target");
    assert(retire_services(0,"target",NULL));
    assert(!boot(ESP_RST_POWERON)); /* same ID reinstalled cannot auto-open */
    selected("");
    memset(&g_catalog[n-1],0,sizeof(g_catalog[n-1]));
  }
  /* Corrupt or oversized NVS values never open an app or become a valid prefix. */
  const char *invalid[] = {"1bad","Bad","notes/other","notes.","-broken",
                           "abcdefghijklmnopqrstuvwxyz0123456789012345678901"};
  for (unsigned i=0; i<sizeof(invalid)/sizeof(*invalid); ++i) {
    strcpy(durable,invalid[i]); length = strlen(durable)+1;
    assert(!boot(ESP_RST_POWERON));
    selected("");
  }
  memcpy(durable,"notes\0x",8); length = 8;
  assert(!boot(ESP_RST_POWERON)); selected("");
  length = 5; /* missing terminator */
  assert(!boot(ESP_RST_POWERON)); selected("");
  strcpy(durable,"music-player"); length = strlen(durable)+1;
  assert(!boot(ESP_RST_POWERON));
  return 0;
}
''')
    binary = tmp_path / "target"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-fsanitize=address,undefined",
                    "-I", str(tmp_path), "-I", str(MAIN), str(unit), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True, timeout=10)
