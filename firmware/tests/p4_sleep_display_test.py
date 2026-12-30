"""Exercise the production LCD sleep sequence against pad and panel spies."""
import subprocess
from pathlib import Path

LCD = Path(__file__).resolve().parents[1] / "main/pet_p4_lcd.c"


def test_sleep_and_timer_wake(tmp_path):
    src = LCD.read_text()
    cut = src[src.index("static esp_err_t force_lcd_backlight_gpio"):src.index("static bool IRAM_ATTR lcd_refresh_done_callback")]
    test = tmp_path / "sleep.c"
    test.write_text(r"""
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#define RTC_DATA_ATTR
#define ESP_LOGI(...)
#define ESP_LOGW(...)
#define ESP_RETURN_ON_ERROR(x, ...) do { int r=(x); if(r) return r; } while(0)
#define pdMS_TO_TICKS(n) (n)
#define ESP_SLEEP_WAKEUP_TIMER 4
#define BSP_LCD_BACKLIGHT 26
#define LCD_CMD_SLPIN 0x10
#define BSP_LCD_PANEL_AUTO 1
enum {ESP_OK, ESP_ERR_NOT_SUPPORTED, GPIO_MODE_OUTPUT, GPIO_MODE_INPUT_OUTPUT,
      GPIO_PULLDOWN_ENABLE, GPIO_PULLDOWN_ONLY, GPIO_PULLDOWN_DISABLE, GPIO_PULLUP_DISABLE,
      GPIO_INTR_DISABLE, PET_LCD_PANEL_ST7701, PET_LCD_PANEL_ST7102, PET_LCD_PANEL_NV3049};
typedef int esp_err_t, pet_lcd_panel_model_t;
typedef struct { uint64_t pin_bit_mask; int mode, pull_up_en, pull_down_en, intr_type; } gpio_config_t;
static const int LCD_BACKLIGHT_FORCE_LEVEL=1;
static int g_panel_handle=1,g_lcd_io=2,model,g_backlight_status,reason;
static bool g_forced_backlight_logged,g_backlight_revealed;
static int latch, held, pad, phase, sleep_ms, failure;
int pet_p4_lcd_panel_model(void){ return model; }
int esp_sleep_get_wakeup_cause(void){ return reason; }
int gpio_config(const gpio_config_t *c) {
  assert(c->pin_bit_mask==(1ULL<<26) && c->pull_up_en==GPIO_PULLUP_DISABLE);
  if(c->mode==GPIO_MODE_INPUT_OUTPUT){
    assert(phase==1 && !latch && c->pull_down_en==GPIO_PULLDOWN_ENABLE);
    phase=2; return failure&2;
  }
  assert(c->mode==GPIO_MODE_OUTPUT); return 0;
}
int gpio_set_level(int pin,int level){assert(pin==26 && !level);latch=level;return 0;}
int gpio_sleep_set_direction(int pin,int dir){assert(pin==26 && dir==GPIO_MODE_OUTPUT);pad=1;return failure&4;}
int gpio_sleep_set_pull_mode(int pin,int mode){assert(pin==26 && pad==1 && mode==GPIO_PULLDOWN_ONLY);pad++;return 0;}
int gpio_sleep_sel_en(int pin){assert(pin==26 && pad==2); pad++;return 0;}
int gpio_get_level(int pin){assert(pin==26);return (failure&16) || latch;}
int gpio_hold_en(int pin){assert(pin==26 && pad==3 && !latch && !(failure&18));held=!(failure&8);return !held;}
int gpio_hold_dis(int pin){assert(pin==26 && !latch);held=0;return 0;}
int bsp_display_backlight_off(void){assert(!phase);phase=1;return failure&1;}
int esp_lcd_panel_disp_on_off(int panel,bool on) {
  assert(model!=PET_LCD_PANEL_NV3049 && panel==1 && !on && phase==2);
  phase=3;return failure&32;
}
void vTaskDelay(int n){sleep_ms+=n;}
int esp_lcd_panel_disp_sleep(int panel,bool sleep){
  assert(model==PET_LCD_PANEL_ST7701 && panel==1 && sleep && phase==3 && sleep_ms>=50);
  phase=4;return failure&64;
}
int esp_lcd_panel_io_tx_param(int io, int cmd, void *data,int bytes){
  assert(model==PET_LCD_PANEL_ST7102 && io==2 && cmd==0x10 && !data && !bytes && phase==3 && sleep_ms>=50);
  phase=4;return failure&64;
}
int pet_p4_lcd_sleep_for_flash(void){assert(phase==2 && model==PET_LCD_PANEL_NV3049);phase=4;return failure&64;}
""" + cut + r"""
int main(void) {
  for(model=PET_LCD_PANEL_ST7701;model<=PET_LCD_PANEL_NV3049;model++) {
    for(failure=0;failure<128;failure++){
      sleep_ms=phase=pad=0; latch=1;g_backlight_revealed=true;
      pet_p4_lcd_power_down();
      assert(held==!(failure&(2|8|16)) && phase==4);
      if(model!=PET_LCD_PANEL_NV3049) assert(sleep_ms>=170);
      reason=ESP_SLEEP_WAKEUP_TIMER;
      assert(pet_p4_lcd_prepare_boot()==0 && !held && !latch && !g_backlight_revealed);
      int expected=failure;
      if(model==PET_LCD_PANEL_NV3049) expected &= ~32;
      if(failure&18) expected &= ~8;
      assert(pet_p4_lcd_last_sleep_errors()==expected);
      reason=0;
      assert(pet_p4_lcd_prepare_boot()==0 && pet_p4_lcd_last_sleep_errors()==-1);
    }
  }
}
""")
    exe = tmp_path / "sleep"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Werror", str(test), "-o", str(exe)], check=True)
    subprocess.run([str(exe)], check=True)
