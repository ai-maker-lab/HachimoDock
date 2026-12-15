"""Real SPIFFS over RAM NOR. Compare independent boots with/without read combining."""
import os
from pathlib import Path
import subprocess
import pytest

ROOT = Path(__file__).resolve().parents[1]
SDK = Path(os.environ.get("PLATFORMIO_CORE_DIR", Path.home()/".platformio"))/"packages/framework-espidf/components/spiffs"


def test_catalog_stream_physical_reads_and_failure_boundaries(tmp_path):
    if not (SDK/"spiffs/src/spiffs_nucleus.c").is_file():
        pytest.skip("requires the ESP-IDF SPIFFS sources")
    common = ["cc", "-std=c11", "-O1", "-fsanitize=address,undefined", "-fno-omit-frame-pointer",
              "-I", SDK/"spiffs/src", "-I", SDK/"include", "-I", ROOT/"tests/storage_io_stubs",
              "-I", ROOT/"tests/spiffs_hint_stubs", "-I", ROOT/"main", "-I", ROOT/"tests"]
    objects = []
    for name in ("spiffs_cache", "spiffs_check", "spiffs_gc", "spiffs_hydrogen", "spiffs_nucleus"):
        obj = tmp_path/(name+".o")
        subprocess.run([*common, "-fno-sanitize=alignment", "-c", SDK/"spiffs/src"/(name+".c"), "-o", obj], check=True)
        objects.append(obj)
    source = tmp_path/"main.c"
    source.write_text(r"""
#define main ordinary_storage_suite
#include "p4_storage_uniform_sdk_test.c"
#undef main

static uint8_t bytes[193011], output[sizeof(bytes)];
static unsigned cold_boot(bool combine) {
  spiffs_cache_init(&fs);
  uint32_t g=pet_storage_io_begin(5000000);
  assert(g);
  if(combine)pet_storage_io_catalog_stream(g);
  unsigned start=reads;
  spiffs_file f=SPIFFS_open(&fs,"/component",SPIFFS_RDONLY,0);
  assert(f>=0);
  memset(output,0,sizeof(output));
  assert(SPIFFS_read(&fs,f,output,sizeof(output))==sizeof(output));
  assert(!SPIFFS_close(&fs,f));
  assert(!memcmp(bytes,output,sizeof(output)));
  assert(pet_storage_io_stop(g));
  return reads-start;
}
int main(void){
  memset(medium,255,sizeof(medium));
  spiffs_config c=config();
  assert(SPIFFS_mount(&fs,&c,work,fds,sizeof(fds),cache,sizeof(cache),NULL)<0);
  assert(!SPIFFS_format(&fs));
  mount();
  assert(pet_storage_io_register(PET_STORAGE_IO_MAIN,(void*)3));
  assert(pet_storage_io_register(PET_STORAGE_IO_SAVE,(void*)1));
  assert(pet_storage_io_register(PET_STORAGE_IO_PROTOCOL,(void*)2));
  for(size_t i=0;i<sizeof(bytes);i++)bytes[i]=(uint8_t)(i*251U+i/17U);
  spiffs_file f=SPIFFS_open(&fs,"/component",SPIFFS_CREAT|SPIFFS_TRUNC|SPIFFS_RDWR,0);
  assert(f>=0 && SPIFFS_write(&fs,f,bytes,sizeof(bytes))==sizeof(bytes));
  assert(!SPIFFS_close(&fs,f));
  unsigned control=cold_boot(false),stream=cold_boot(true);
  printf("physical reads %u -> %u for %zu bytes\n",control,stream,sizeof(bytes));
  assert(stream<control && cold_boot(false)==control);
  /* Direct HAL calls exercise expiry, failed fills, erase/write invalidation
   * and bypass on the actual SDK geometry. Only touch unused RAM NOR bytes. */
  uint32_t g=pet_storage_io_begin(5000000),addr=sizeof(medium)-4096;
  assert(g);
  pet_storage_io_catalog_stream(g);
  uint8_t b[512],zero=0;
  assert(!__wrap_spiffs_api_read(&fs,addr+512,512,b));
  fail_reads=true;
  unsigned failed_at=reads;
  assert(__wrap_spiffs_api_read(&fs,addr+1024,512,b)==-12345 && errno==EIO);
  assert(reads==failed_at+2); /* The extended range and the requested bytes failed. */
  assert(__wrap_spiffs_api_read(&fs,addr+1536,512,b)==-12345);
  assert(reads==failed_at+3 && !catalog_generation);
  fail_reads=false;
  assert(pet_storage_io_stop(g));
  g=pet_storage_io_begin(5000000);
  assert(g);
  pet_storage_io_catalog_stream(g);
  assert(!__wrap_spiffs_api_read(&fs,addr+1536,512,b));
  assert(!__wrap_spiffs_api_read(&fs,addr+2048,512,b));
  unsigned now=reads;
  assert(!__wrap_spiffs_api_read(&fs,addr+2560,512,b) && now==reads);
  assert(!__wrap_spiffs_api_write(&fs,addr+2560,1,&zero));
  assert(!__wrap_spiffs_api_read(&fs,addr+2560,512,b) && reads==now+1 && !b[0]);
  assert(!__wrap_spiffs_api_erase(&fs,addr,4096));
  assert(!__wrap_spiffs_api_read(&fs,addr+2560,512,b) && b[0]==255);
  pet_storage_physical_scope_t physical={0};
  assert(pet_storage_physical_begin(&physical));
  now=reads;
  assert(!__wrap_spiffs_api_read(&fs,addr+2560,512,b) && reads==now+1);
  assert(pet_storage_physical_finish(&physical));
  clock_us+=5000001;
  now=reads;
  assert(!__wrap_spiffs_api_read(&fs,addr+2560,512,b) && reads==now+1);
  assert(pet_storage_io_stop(g));
  return 0;
}
""")
    flags = ["IO_TRACE_ENABLE", "PAGE_CACHE_ENABLE", "PAGE_CACHE_APPLY", "PAGE_CACHE_STRIDE_HASH",
             "PAGE_CACHE_PARTIAL", "PAGE_CACHE_SPARSE", "CACHE_SCOPE_ENABLED",
             "BOOT_CACHE_SCOPE_ENABLED", "BOOT_CACHE_BATCH_ENABLED", "PRESERVE_UNCHANGED"]
    binary = tmp_path/"catalog"
    subprocess.run([*common, "-Wall", "-Wextra", "-Werror", "-Wno-misleading-indentation",
                    "-DPET_STORAGE_IO_HOST_TEST=1", *[f"-DPET_P4_STORAGE_{key}=1" for key in flags],
                    source, *objects, "-o", binary], check=True)
    subprocess.run([binary], check=True, timeout=30)
