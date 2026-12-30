#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

// Deliberately no text, modifiers, mouse buttons, press-and-hold or scripts.
// Only a physical button can propose one of these fixed reports.
typedef struct {
  const char *name, *label;
  uint8_t key;
  int8_t x, y, wheel;
} pet_component_hid_action_t;

static inline const pet_component_hid_action_t *pet_component_hid_action(const char *name) {
  static const pet_component_hid_action_t actions[] = {
    {"usb-hid.page-up", "上一页", 0x4b, 0, 0, 0},
    {"usb-hid.page-down", "下一页", 0x4e, 0, 0, 0},
    {"usb-hid.left", "左方向键", 0x50, 0, 0, 0},
    {"usb-hid.right", "右方向键", 0x4f, 0, 0, 0},
    {"usb-hid.up", "上方向键", 0x52, 0, 0, 0},
    {"usb-hid.down", "下方向键", 0x51, 0, 0, 0},
    {"usb-hid.scroll-up", "滚轮向上", 0, 0, 0, 1},
    {"usb-hid.scroll-down", "滚轮向下", 0, 0, 0, -1},
    {"usb-hid.move-left", "鼠标左移", 0, -12, 0, 0},
    {"usb-hid.move-right", "鼠标右移", 0, 12, 0, 0},
    {"usb-hid.move-up", "鼠标上移", 0, 0, -12, 0},
    {"usb-hid.move-down", "鼠标下移", 0, 0, 12, 0},
  };
  if (name && !strncmp(name, "usb-hid.", 8))
    for (unsigned i = 0; i < sizeof(actions)/sizeof(actions[0]); ++i)
      if (!strcmp(actions[i].name, name)) return &actions[i];
  return NULL;
}

static inline bool pet_component_hid_button(const char *event) {
  return event && (!strcmp(event,"button.sw1.short_press") ||
    !strcmp(event,"button.sw2.short_press") || !strcmp(event,"button.sw3.short_press"));
}

// A nonzero epoch identifies exactly one uninterrupted native USB session.
uint32_t pet_component_hid_connection(void);
bool pet_component_hid_submit(const char *name, uint32_t connection);
