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
    cases = r"""
int main(void){
  const char *id="fish";
  hachi_saves_t s=bind_worker_save(id);assert(!s.present);
  s.values[0]=42;s.present=1;assert(flush_worker_save(id,&s));
  assert(bind_worker_save(id).values[0]==42);
  /* The fake NVS maps every key to one record to exercise hash collisions. */
  assert(pet_p4_wasm_forget_save("other"));assert(load_save(id).values[0]==42);
  read_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));read_error=0;
  open_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));open_error=0;
  erase_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));erase_error=0;
  commit_error=ERR_IO;assert(!pet_p4_wasm_forget_save(id));commit_error=0;
  assert(pet_p4_wasm_forget_save(id));assert(flush_worker_save(id,&s));
  assert(!bytes&&!bind_worker_save(id).present);
  s.values[0]=7;assert(flush_worker_save(id,&s));assert(load_save(id).values[0]==7);
  --bytes;assert(!pet_p4_wasm_forget_save(id));assert(bytes);
  return 0;
}
"""
    cfile = tmp_path / "save.c"
    exe = tmp_path / "save"
    cfile.write_text(fixture + text[start:end] + cases)
    subprocess.run(["cc", "-std=c11", "-pthread", "-Wall", "-Werror", cfile, "-o", exe], check=True)
    subprocess.run([exe], check=True)
