"""Compile the actual LCD preference routines with a simulated panel and NVS."""
from pathlib import Path
import subprocess


def test_brightness_apply_persist_rollback_and_fixed_panel(tmp_path):
    source = (Path(__file__).parents[1] / "main/pet_p4_lcd.c").read_text()
    start = source.index("int pet_p4_lcd_brightness(")
    end = source.index("esp_err_t pet_p4_lcd_reveal(", start)
    routines = source[start:source.rindex("#endif", start, end)]
    harness = tmp_path / "brightness.c"
    harness.write_text(r"""
#include <stdint.h>
#include <string.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <assert.h>
#define BSP_LCD_PANEL_AUTO 1
typedef int esp_err_t, nvs_handle_t;
enum { ESP_OK, NVS_READONLY, NVS_READWRITE };
typedef enum { PET_LCD_PANEL_ST7701=1, PET_LCD_PANEL_NV3049, PET_LCD_PANEL_ST7102 } pet_lcd_panel_model_t;
static pet_lcd_panel_model_t model = PET_LCD_PANEL_NV3049;
static pet_lcd_panel_model_t pet_p4_lcd_panel_model(void) { return model; }
static int panel;
static void *g_panel_handle = &panel;
static atomic_int panel_brightness=-1;
static int current, saved, saved_st=-1, pending, fail_open, fail_set, fail_commit, fail_panel, opens;
static int *pending_slot;
static int writes;
static int *slot(const char *key) {
  if (model==PET_LCD_PANEL_ST7102) {
    assert(!strcmp(key,"st7102_bl"));
    return &saved_st;
  }
  assert(model==PET_LCD_PANEL_NV3049 && !strcmp(key,"brightness"));
  return &saved;
}
static int nvs_open(const char *ns,int mode,int *out) {
  assert(!strcmp(ns,"pet_lcd")); (void)mode; ++opens; *out=1; pending_slot=NULL; return fail_open;
}
static int nvs_get_u8(int h,const char *key,uint8_t *v) {
  assert(h==1);
  int stored=*slot(key);
  if (stored<0) return 1;
  *v=(uint8_t)stored; return ESP_OK;
}
static int nvs_set_u8(int h,const char *key,uint8_t v) {
  assert(h==1); pending_slot=slot(key); pending=v; return fail_set;
}
static int nvs_commit(int h) {assert(h==1 && pending_slot); if(fail_commit)return 1; *pending_slot=pending; return 0;}
static void nvs_close(int h) {assert(h==1);}
static int apply(int v) {++writes; if(fail_panel==v)return 1; current=v; return 0;}
static int bsp_display_brightness_set(int v) {
  assert(model==PET_LCD_PANEL_NV3049);
  return apply(v);
}
static int bsp_st7102_set_brightness(void *handle,int v) {
  assert(model==PET_LCD_PANEL_ST7102 && handle==&panel);
  assert(v>=10 && v<=100 && v%10==0);
  return apply(v);
}
""" + routines + r"""
int main(void) {
  assert(!pet_p4_lcd_save_brightness(40) && !opens);
  fail_open=1; assert(load_brightness()==50); fail_open=0;
  saved=255; assert(load_brightness()==50);
  saved=60; assert(load_brightness()==60); current=panel_brightness=60;
  assert(!pet_p4_lcd_save_brightness(9) && !pet_p4_lcd_save_brightness(101));
  assert(pet_p4_lcd_save_brightness(30) && saved==30 && current==30 && panel_brightness==30);
  int before=opens; assert(pet_p4_lcd_save_brightness(30) && opens==before);
  fail_panel=40; assert(!pet_p4_lcd_save_brightness(40) && current==30 && saved==30);
  fail_commit=1; assert(!pet_p4_lcd_save_brightness(50) && current==30 && panel_brightness==30);
  fail_panel=30; assert(!pet_p4_lcd_save_brightness(50) && panel_brightness==-1);

  // A previously used NV3049 must not set the first ST7102 boot brightness.
  fail_panel=fail_commit=0;
  model=PET_LCD_PANEL_ST7102;
  assert(saved==30 && saved_st==-1 && load_brightness()==100);
  fail_open=1; assert(load_brightness()==100); fail_open=0;
  saved_st=255; assert(load_brightness()==100);
  saved_st=15; assert(load_brightness()==100);
  saved_st=-1; current=panel_brightness=(int)load_brightness();
  int before_writes=writes;
  before=opens;
  for (int v=0; v<=101; ++v) {
    if (v>=10 && v%10==0) continue;
    assert(!pet_p4_lcd_save_brightness(v));
  }
  assert(opens==before && writes==before_writes && saved_st==-1);
  for (int v=10; v<=100; v+=10) {
    assert(pet_p4_lcd_save_brightness(v));
    assert(current==v && pet_p4_lcd_brightness()==v);
    assert(saved_st==v && load_brightness()==(unsigned)v && saved==30);
  }
  assert(writes==before_writes+10);
  assert(pet_p4_lcd_save_brightness(70));
  before_writes=writes;
  before=opens;
  assert(pet_p4_lcd_save_brightness(70) && writes==before_writes && opens==before);
  fail_open=1;
  assert(!pet_p4_lcd_save_brightness(80) && writes==before_writes);
  fail_open=0; fail_panel=80;
  assert(!pet_p4_lcd_save_brightness(80) && current==70 && panel_brightness==70 && saved_st==70);
  fail_panel=0; fail_set=1;
  assert(!pet_p4_lcd_save_brightness(80) && current==70 && panel_brightness==70 && saved_st==70);
  fail_set=0; fail_commit=1;
  assert(!pet_p4_lcd_save_brightness(80) && current==70 && panel_brightness==70 && saved_st==70);
  fail_panel=70;
  assert(!pet_p4_lcd_save_brightness(80) && panel_brightness==-1 && saved_st==70);
  fail_panel=fail_commit=0;
  assert(load_brightness()==70);
  model=PET_LCD_PANEL_NV3049;
  assert(load_brightness()==30);

  model=PET_LCD_PANEL_ST7701;
  before=opens; before_writes=writes;
  assert(!pet_p4_lcd_save_brightness(40));
  assert(opens==before && writes==before_writes && saved==30 && saved_st==70);
}
""")
    binary = tmp_path / "brightness"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Werror", str(harness), "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)
