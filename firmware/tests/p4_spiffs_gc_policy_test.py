"""Exercise the pinned ESP-IDF GC candidate chooser, using a RAM-only lookup table."""
from pathlib import Path
import shutil
import subprocess

from p4_catalog_zero_rewrite_test import sdk_source
from p4_render_trace_test import function


MAIN = Path(__file__).resolve().parents[1] / 'main'


def test_gc_candidates(tmp_path):
    sdk = sdk_source()
    original = (sdk / 'spiffs_gc.c').read_bytes()
    cmake = (MAIN / 'CMakeLists.txt').read_text()
    policy = cmake[cmake.index('idf_component_get_property(pet_spiffs_lib '):
                   cmake.index('# Pin the SDK restart implementation')]
    header = MAIN / 'pet_p4_spiffs_gc_policy.h'
    shutil.copy(header, tmp_path)
    (tmp_path / 'sdkconfig.h').write_text('''#pragma once
#define CONFIG_SPIFFS_MAX_PARTITIONS 3
#define CONFIG_SPIFFS_CACHE 1
#define CONFIG_SPIFFS_CACHE_WR 1
#define CONFIG_SPIFFS_PAGE_CHECK 1
#define CONFIG_SPIFFS_GC_MAX_RUNS 64
#define CONFIG_SPIFFS_PAGE_SIZE 512
#define CONFIG_SPIFFS_OBJ_NAME_LEN 32
#define CONFIG_SPIFFS_USE_MAGIC 1
#define CONFIG_SPIFFS_USE_MAGIC_LENGTH 1
#define CONFIG_SPIFFS_META_LENGTH 4
#define CONFIG_SPIFFS_USE_MTIME 1
''')
    (tmp_path / 'esp_log.h').write_text('#pragma once\n#define ESP_LOGD(...) ((void)0)\n'
                                        '#define ESP_LOGE(...) ((void)0)\n#define ESP_LOGV(...) ((void)0)\n')
    (tmp_path / 'esp_assert.h').write_text('#pragma once\n#define ESP_STATIC_ASSERT(c,m) _Static_assert(c,m)\n')
    (tmp_path / 'CMakeLists.txt').write_text(f'''cmake_minimum_required(VERSION 3.20)
project(gc C)
add_library(collector STATIC "{sdk}/spiffs_gc.c")
target_include_directories(collector PRIVATE "{sdk}" "{sdk.parents[1]}/include" "{tmp_path}")
function(idf_component_get_property out component key)
  if(key STREQUAL "COMPONENT_LIB")
    set(${{out}} collector PARENT_SCOPE)
  else()
    set(${{out}} "{sdk.parents[1]}" PARENT_SCOPE)
  endif()
endfunction()
''' + policy + '''
get_target_property(selected collector SOURCES)
file(WRITE "${CMAKE_BINARY_DIR}/selected" "${selected}")
''')
    build = tmp_path / 'build'
    subprocess.run(['cmake', '-S', tmp_path, '-B', build], check=True, timeout=30)
    subprocess.run(['cmake', '--build', build], check=True, timeout=30)
    selected = Path((build / 'selected').read_text())
    assert selected.parent == build and (sdk / 'spiffs_gc.c').read_bytes() == original
    source = selected.read_text()
    assert source.splitlines()[0] == f'#include "{tmp_path / header.name}"'
    assert source.split('\n', 1)[1] == original.decode().replace(
        'res == SPIFFS_OK /*&& deleted_pages_in_block > 0*/',
        'res == SPIFFS_OK && deleted_pages_in_block > 0')
    for filtered, body in enumerate([original.decode(), source]):
        # The weight-only control must reproduce the empty-block selection bug.
        code = HOST.replace('/* CHOOSE */', function(body, 'spiffs_gc_find_candidate'))
        (tmp_path / 'gc.c').write_text(code)
        subprocess.run(['cc', '-std=gnu11', '-O1', '-Wall', '-Wextra', '-Werror',
                        '-fsanitize=address,undefined', '-fno-omit-frame-pointer',
                        '-I', tmp_path, '-I', sdk, '-I', sdk.parents[1] / 'include', f'-DFILTERED={filtered}',
                        tmp_path / 'gc.c', '-o', tmp_path / 'gc'], check=True, timeout=30)
        subprocess.run([tmp_path / 'gc'], check=True, timeout=10)


HOST = r'''
#include <assert.h>
#include <string.h>
#include "pet_p4_spiffs_gc_policy.h"
#include "spiffs_nucleus.h"
_Static_assert(SPIFFS_GC_MAX_RUNS == 64, "keep SDK retry budget");
_Static_assert(SPIFFS_GC_HEUR_W_DELET == 5*65536 && SPIFFS_GC_HEUR_W_USED == -65536 &&
               SPIFFS_GC_HEUR_W_ERASE_AGE == 1, "reclamation before erase age");
static spiffs fs;
static _Alignas(8) u8_t work[512], lookup[512];
static spiffs_obj_id image[4][2048];
static int fault;
static s32_t read_page(u32_t addr, u32_t len, u8_t *data) {
  assert(addr+len<=sizeof(image));
  if (fault && addr==4096) return -1234;
  memcpy(data,(u8_t *)image+addr,len);
  return SPIFFS_OK;
}
#undef _spiffs_rd
#define _spiffs_rd(fs,op,fh,addr,len,p) read_page(addr,len,p)
/* CHOOSE */
static void block(int i,int deleted,int used,spiffs_obj_id stamp) {
  assert(deleted+used<=7);
  memset(image[i],255,sizeof(image[i]));
  for(int j=0;j<deleted;j++) image[i][j]=SPIFFS_OBJ_ID_DELETED;
  for(int j=0;j<used;j++) image[i][j+deleted]=1;
  image[i][255]=stamp;
}
static void choose(int crammed,int entries,int first) {
  int n=-1;
  spiffs_block_ix *chosen=NULL;
  s32_t rc=spiffs_gc_find_candidate(&fs,&chosen,&n,crammed);
  if(fault) { assert(rc==-1234); return; }
  assert(rc==SPIFFS_OK && n==entries);
  if(n) assert(chosen[0]==first);
}
int main(void) {
  fs.block_count=4; fs.cfg.log_page_size=512; fs.cfg.log_block_size=4096;
  fs.max_erase_count=100; fs.work=work; fs.lu_work=lookup;
  for(int full=0;full<=1;full++) {
    block(0,0,0,1); block(1,0,7,1); block(2,0,4,1); block(3,0,7,1);
    choose(full,FILTERED?0:4,0);
    block(2,1,6,99);
    choose(full,FILTERED?1:4,FILTERED?2:0);
    block(3,7,0,99);
    choose(full,FILTERED?2:4,3);
    block(0,0,0,100); block(1,6,1,100);
    choose(full,FILTERED?3:4,3);
    block(1,7,0,99); block(3,7,0,90);
    choose(full,FILTERED?3:4,full?1:3);
    fault=1; choose(full,0,0); fault=0;
  }
  return 0;
}
'''
