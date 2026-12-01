"""Removing a component with "clear device save" must also clear its WASM save.

WASM saves live in the NVS namespace "hachiwasm", separate from the app store
that pet_app_store_forget_with_lease clears. The worker also caches the active
component's save in RAM, so a reinstall under the same id reused the old save.
"""
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MINIAPP = (ROOT / 'main/pet_p4_miniapp.c').read_text()
TRIAL = (ROOT / 'main/pet_p4_wasm_trial.c').read_text()
HEADER = (ROOT / 'main/pet_p4_wasm_trial.h').read_text()


def body(source, signature):
    start = source.index(signature)
    depth = 0
    for i in range(source.index('{', start), len(source)):
        depth += {'{': 1, '}': -1}.get(source[i], 0)
        if depth == 0:
            return source[start:i + 1]
    raise AssertionError(signature)


def test_remove_without_preserve_clears_wasm_save_after_app_store():
    remove = body(MINIAPP, 'static bool remove_component(const char *widget_id, char *error, size_t error_size, bool preserve_save) {')
    app_store = remove.index('if (!preserve_save&&!pet_app_store_forget_with_lease(widget_id,g_storage_resource_lease))')
    wasm = remove.index('if (!preserve_save&&!pet_p4_wasm_forget_save(widget_id))')
    assert app_store < wasm
    assert 'WASM save could not be cleared' in remove[wasm:wasm + 200]
    assert 'bool pet_p4_wasm_forget_save(const char *id);' in HEADER


def test_erase_only_removes_a_record_owned_by_the_id():
    erase = body(TRIAL, 'static bool erase_save(const char *id) {')
    assert 'nvs_open("hachiwasm",NVS_READWRITE,&handle)' in erase
    assert 'read_save(handle,key,id,&record)' in erase
    assert re.search(r'nvs_erase_key\(handle,key\)==ESP_OK && nvs_commit\(handle\)==ESP_OK', erase)
    assert 'ESP_ERR_NVS_NOT_FOUND' in erase


def test_worker_drops_cached_save_so_reinstall_loads_empty():
    worker = body(TRIAL, 'static void *worker(void *arg) {')
    assert worker.count('xQueueReceive(save_forgets,') == 2  # recovery loop and main loop
    drop = worker[worker.index('forget->ok=erase_save(forget->id);\n      /* Drop'):]
    assert 'if(forget->ok&&!strcmp(active_id,forget->id)){' in drop
    for line in ('active_id[0]=0;', 'memset(&saves,0,sizeof(saves));', 'memset(&persisted,0,sizeof(persisted));'):
        assert line in drop[:400]


def test_forget_without_worker_erases_directly():
    forget = body(TRIAL, 'bool pet_p4_wasm_forget_save(const char *id) {')
    assert 'if (!ensure_started(false)) return erase_save(id);' in forget
    assert 'save_forgets = xQueueCreate(1, sizeof(save_forget_t *));' in TRIAL
