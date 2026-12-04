"""Exercise device WASM persistence and worker ownership across an uninstall."""
from pathlib import Path
import subprocess


def test_remove_then_reinstall_and_storage_failures(tmp_path):
    text = (Path(__file__).resolve().parents[1] / "main/pet_p4_wasm_trial.c").read_text()
    start = text.index("typedef struct { char id[48]; hachi_saves_t slots; } save_record_t;")
    end = text.index("#if PET_P4_WASM_AUDIO", start)
    fixture = r"""
#include <assert.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdint.h>
#include <string.h>
#include <pthread.h>
typedef struct { int32_t values[8]; uint8_t present; } hachi_saves_t;
typedef int nvs_handle_t;
typedef int esp_err_t;
enum { ESP_OK, ESP_ERR_NVS_NOT_FOUND, ERR_IO, NVS_READONLY, NVS_READWRITE };
static unsigned char blob[128];
static size_t bytes;
static int open_error, read_error, erase_error, commit_error;
static int nvs_open(const char *ns,int mode,int *h){(void)mode;assert(!strcmp(ns,"hachiwasm"));*h=1;return open_error;}
static void nvs_close(int h){assert(h==1);}
static int nvs_get_blob(int h,const char*k,void *out,size_t *size){
  assert(h==1 && strlen(k)==15);
  if(read_error)return read_error;
  if(!bytes)return ESP_ERR_NVS_NOT_FOUND;
  if(out){if(*size<bytes)return ERR_IO;memcpy(out,blob,bytes);}
  *size=bytes;return ESP_OK;
}
static int nvs_set_blob(int h,const char*k,const void*src,size_t n){
  assert(h==1&&strlen(k)==15&&n<=sizeof(blob));memcpy(blob,src,n);bytes=n;return ESP_OK;
}
static int nvs_erase_key(int h,const char*k){
  assert(h==1&&strlen(k)==15);if(erase_error)return erase_error;bytes=0;return ESP_OK;
}
static int nvs_commit(int h){assert(h==1);return commit_error;}
"""
    worker_call = text[text.index("static int guest_credential("):text.index("static bool checkpoint_guest(")]
    vault_fixture = r"""
#include "pet_component_network.h"
#include "pet_component_vault.h"
#include <stdatomic.h>
#include <errno.h>
#define PET_COMPONENT_NETWORK_ENABLED 1
typedef enum { HACHI_CREDENTIAL_WRITE, HACHI_CREDENTIAL_READ, HACHI_CREDENTIAL_ERASE } hachi_credential_op_t;
typedef struct { char id[48]; unsigned session, revision; bool resident; pet_net_lease_t lease; } wasm_guest_t;
static atomic_uint requested = 2, requested_revision = 5;
static unsigned current_revision = 5;
static unsigned pet_p4_wasm_package(void *b,size_t n,size_t *size,unsigned rev,char *id,bool *radio){
  (void)b;(void)n;(void)size;(void)id;(void)radio;
  return rev == current_revision ? rev : 0;
}
static pet_net_host_t host = {.mutex=PTHREAD_MUTEX_INITIALIZER, .active=true, .generation=3};
static bool resident_io;
static void check_vault_lock(const char *id, int slot) {
  assert(!strcmp(id, "fish") && slot == 4);
  assert(pthread_mutex_trylock(&save_lock) == EBUSY);
  if (resident_io) assert(pthread_mutex_trylock(&host.mutex) == EBUSY);
}
int pet_component_vault_write(const char *id,int slot,const void *v,size_t n){
  check_vault_lock(id,slot);assert(v && n == 1);return 0;
}
int pet_component_vault_read(const char *id,int slot,void *v,size_t n){
  check_vault_lock(id,slot);assert(v && n == 1);return 1;
}
int pet_component_vault_erase(const char *id,int slot){check_vault_lock(id,slot);return 0;}
"""
    cases = r"""
int main(void){
  const char *id="fish";
  hachi_saves_t s=bind_worker_save(id,false);assert(!s.present);
  s.values[0]=42;s.present=1;assert(flush_worker_save(id,&s));
  assert(bind_worker_save(id,false).values[0]==42);
  /* The fake NVS maps every key to one record to exercise hash collisions. */
  assert(pet_p4_wasm_forget_save("other"));assert(load_save(id).values[0]==42);
  read_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));read_error=0;
  open_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));open_error=0;
  erase_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));erase_error=0;
  commit_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));commit_error=0;
  assert(pet_p4_wasm_forget_save(id));assert(flush_worker_save(id,&s));
  assert(!bytes&&!bind_worker_save(id,false).present);
  s.values[0]=7;assert(flush_worker_save(id,&s));assert(load_save(id).values[0]==7);
  --bytes;assert(!pet_p4_wasm_forget_save(id));assert(bytes);
  wasm_guest_t g = {.id="fish", .session=2, .revision=5, .lease={&host,3}};
  bind_worker_save(id,false);
  char value = 1;
  assert(guest_credential(&g,HACHI_CREDENTIAL_WRITE,4,&value,1) == 0);
  ++current_revision;
  assert(guest_credential(&g,HACHI_CREDENTIAL_WRITE,4,&value,1) == -3);
  --current_revision;
  ++requested;
  assert(guest_credential(&g,HACHI_CREDENTIAL_ERASE,4,NULL,0) == -3);
  g.resident=resident_io=true;
  assert(guest_credential(&g,HACHI_CREDENTIAL_READ,4,&value,1) == -3);
  bind_worker_save(id,true);
  assert(guest_credential(&g,HACHI_CREDENTIAL_READ,4,&value,1) == 1);
  ++host.generation;
  assert(guest_credential(&g,HACHI_CREDENTIAL_ERASE,4,NULL,0) == -3);
  --host.generation;
  assert(guest_credential(&g,HACHI_CREDENTIAL_ERASE,4,NULL,0) == 0);
  bytes=0;assert(pet_p4_wasm_forget_save(id));
  assert(guest_credential(&g,HACHI_CREDENTIAL_WRITE,4,&value,1) == -3);
  g.resident=resident_io=false;--requested;
  assert(guest_credential(&g,HACHI_CREDENTIAL_WRITE,4,&value,1) == -3);
  return 0;
}
"""
    cfile = tmp_path / "save.c"
    exe = tmp_path / "save"
    cfile.write_text(fixture + text[start:end] + vault_fixture + worker_call + cases)
    firmware = Path(__file__).resolve().parents[1]
    subprocess.run(["cc", "-I", firmware / "main", "-I", firmware / "tests/vendor/cjson", "-std=c11", "-pthread", "-Wall", "-Werror", cfile, "-o", exe], check=True)
    subprocess.run([exe], check=True)
