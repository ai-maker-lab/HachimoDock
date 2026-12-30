/*
 * SPDX-FileCopyrightText: 2024 Espressif Systems (Shanghai) CO LTD
 * SPDX-License-Identifier: Apache-2.0
 *
 * Adapted from the supplier BOE 2.83-inch example (main/main.c) and its
 * esp_lcd_st7102_mipi.c. The module uses DCS software reset (reset pin -1).
 */
#include <stdlib.h>
#include "esp_check.h"
#include "esp_lcd_panel_commands.h"
#include "esp_lcd_panel_interface.h"
#include "esp_lcd_panel_io.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "st7102.h"

static const char *TAG = "st7102";

typedef struct {
    esp_lcd_panel_io_handle_t io;
    bool backlight_on;
    uint8_t brightness;
    esp_err_t (*dpi_init)(esp_lcd_panel_t *);
    esp_err_t (*dpi_del)(esp_lcd_panel_t *);
} st7102_panel_t;

static const struct {
    uint8_t command;
    uint8_t size;
    uint8_t delay_ms;
    uint8_t data[48];
} init_commands[] = {
    {0xf0, 1, 0, {0x00}}, // Page 1
    {0x36, 1, 0, {0x00}}, // RGB order
    {0x3a, 1, 0, {0x55}}, // RGB565
    {0x99, 3, 0, {0x71, 0x02, 0xa2}},
    {0x99, 3, 0, {0x71, 0x02, 0xa3}},
    {0x99, 3, 0, {0x71, 0x02, 0xa4}},
    {0x78, 1, 0, {0x21}},
    {0x79, 1, 0, {0xEF}},
    {0xB0, 7, 0, {0x22, 0x43, 0x1E, 0x43, 0x2F, 0x57, 0x57}},
    {0xB7, 2, 0, {0x7D, 0x7D}},
    {0xBF, 2, 0, {0x7A, 0x7A}},
    {0xC8, 37, 0, {
        0x00, 0x00, 0x13, 0x23, 0x3E, 0x00, 0x6A, 0x03, 0xB0, 0x06, 0x11, 0x0F,
        0x07, 0x85, 0x03, 0x21, 0xD5, 0x01, 0x18, 0x00, 0x22, 0x56, 0x0F, 0x98,
        0x0A, 0x32, 0xF8, 0x0D, 0x48, 0x0F, 0xF3, 0x80, 0x0F, 0xAC, 0xC1, 0x03,
        0xC4,
    }},
    {0xC9, 37, 0, {
        0x00, 0x00, 0x13, 0x23, 0x3E, 0x00, 0x6A, 0x03, 0xB0, 0x06, 0x11, 0x0F,
        0x07, 0x85, 0x03, 0x21, 0xD5, 0x01, 0x18, 0x00, 0x22, 0x56, 0x0F, 0x98,
        0x0A, 0x32, 0xF8, 0x0D, 0x48, 0x0F, 0xF3, 0x80, 0x0F, 0xAC, 0xC1, 0x03,
        0xC4,
    }},
    {0xD7, 6, 0, {0x10, 0x0C, 0x02, 0x19, 0x40, 0x40}},
    {0xA3, 32, 0, {
        0x40, 0x03, 0x80, 0xCF, 0x44, 0x00, 0x00, 0x00, 0x02, 0x05, 0x6F, 0x6F,
        0x00, 0x1A, 0x00, 0x45, 0x05, 0x00, 0x00, 0x00, 0x00, 0x46, 0x00, 0x00,
        0x02, 0x20, 0x52, 0x00, 0x05, 0x00, 0x00, 0xFF,
    }},
    {0xA6, 44, 0, {
        0x02, 0x00, 0x24, 0x55, 0x35, 0x00, 0x38, 0x00, 0x97, 0x97, 0x00, 0x24,
        0x55, 0x36, 0x00, 0x37, 0x00, 0x97, 0x97, 0x02, 0xAC, 0x51, 0x3A, 0x00,
        0x00, 0x00, 0x97, 0x97, 0x00, 0xAC, 0x21, 0x00, 0x0B, 0x00, 0x00, 0x97,
        0x97, 0x00, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00,
    }},
    {0xA7, 48, 0, {
        0x19, 0x19, 0x00, 0x64, 0x40, 0x07, 0x16, 0x40, 0x00, 0x04, 0x03, 0x97,
        0x97, 0x00, 0x64, 0x40, 0x25, 0x34, 0x00, 0x00, 0x02, 0x01, 0x97, 0x97,
        0x00, 0x64, 0x40, 0x4B, 0x5A, 0x00, 0x00, 0x02, 0x01, 0x97, 0x97, 0x00,
        0x24, 0x40, 0x69, 0x78, 0x00, 0x00, 0x00, 0x00, 0x97, 0x97, 0x00, 0x44,
    }},
    {0xAC, 37, 0, {
        0x11, 0x08, 0x13, 0x0A, 0x18, 0x1A, 0x1B, 0x00, 0x06, 0x03, 0x19, 0x1B,
        0x1B, 0x1B, 0x18, 0x1B, 0x10, 0x09, 0x12, 0x0B, 0x18, 0x1A, 0x1B, 0x02,
        0x06, 0x01, 0x19, 0x1B, 0x1B, 0x1B, 0x18, 0x1B, 0xFF, 0x67, 0xFF, 0x67,
        0x00,
    }},
    {0xAD, 7, 0, {0xCC, 0x40, 0x46, 0x11, 0x04, 0x6F, 0x6F}},
    {0xE8, 14, 0, {0x30, 0x07, 0x00, 0xB3, 0xB3, 0x9C, 0x00, 0xE2, 0x04, 0x00, 0x00, 0x00, 0x00, 0xEF}},
    {0x75, 2, 0, {0x03, 0x04}},
    {0xE7, 33, 0, {
        0x8B, 0x3C, 0x00, 0x0C, 0xF0, 0x5D, 0x00, 0x5D, 0x00, 0x5D, 0x00, 0x5D,
        0x00, 0xFF, 0x00, 0x08, 0x7B, 0x00, 0x00, 0xC8, 0x6A, 0x5A, 0x08, 0x1A,
        0x3C, 0x00, 0x71, 0x01, 0x8C, 0x01, 0x7F, 0xF0, 0x22,
    }},
    {0xE9, 9, 0, {0x3C, 0x7F, 0x08, 0x07, 0x1A, 0x7A, 0x22, 0x1A, 0x33}},
    {0x99, 3, 0, {0x71, 0x02, 0x00}},
    {0x11, 0, 120, {0}},
    {0x29, 0, 20, {0}},
};

static esp_err_t st7102_reset(esp_lcd_panel_t *panel)
{
    st7102_panel_t *st = panel->user_data;
    st->backlight_on = false;
    ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(st->io, LCD_CMD_SWRESET, NULL, 0),
                        TAG, "Software reset failed");
    vTaskDelay(pdMS_TO_TICKS(120));
    return ESP_OK;
}

// The single-FPC BOE module uses ST7102 LEDPWM. The adapter has no
// separate backlight wire to the host GPIO. See ST7102 §§6.2.30, 6.2.32.
static uint8_t st7102_level(unsigned percent)
{
    return (uint8_t)((percent * 255U + 50U) / 100U);
}

static esp_err_t st7102_light_off(st7102_panel_t *st)
{
    const uint8_t ctrl = 0x20; // BCTRL remains enabled, BL off
    st->backlight_on = false;
    return esp_lcd_panel_io_tx_param(st->io, 0x53, &ctrl, 1);
}

static esp_err_t st7102_light_on(st7102_panel_t *st, bool boot)
{
    const uint8_t ctrl = 0x24; // BCTRL | BL, no dimming
    st->backlight_on = false;
    ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(st->io, 0x53, &ctrl, 1),
                        TAG, "Enable ST7102 backlight");
    // Match the successful BOE single-FPC power-up sequence. Start no
    // higher than the saved level, settle twice, then start video. A live
    // settings update never touches the host mode or delays the render loop.
    const uint8_t levels[] = {st->brightness < 0x80 ? st->brightness : 0x80, st->brightness};
    for (unsigned n = boot ? 0 : 1; n < 2; ++n) {
        esp_err_t err = esp_lcd_panel_io_tx_param(st->io, 0x51, &levels[n], 1);
        if (err != ESP_OK) {
            (void)st7102_light_off(st);
            return err;
        }
        if (boot) {
            vTaskDelay(pdMS_TO_TICKS(25));
#if BSP_LCD_PANEL_AUTO
            st7102_boot_sample();
#endif
        }
    }
    st->backlight_on = true;
    return ESP_OK;
}

static esp_err_t st7102_init(esp_lcd_panel_t *panel)
{
    st7102_panel_t *st = panel->user_data;
    for (size_t i = 0; i < sizeof(init_commands) / sizeof(init_commands[0]); ++i) {
        ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(st->io, init_commands[i].command,
                            init_commands[i].data, init_commands[i].size), TAG,
                            "Command 0x%02x failed", init_commands[i].command);
        if (init_commands[i].delay_ms) vTaskDelay(pdMS_TO_TICKS(init_commands[i].delay_ms));
    }
    // The vendor sequence ends with Sleep Out and Display On. Restore the
    // volatile brightness here on every boot, before video or USB startup.
#if BSP_LCD_PANEL_AUTO
    st7102_boot_bus_t bus;
    st7102_boot_begin(&bus);
#endif
    esp_err_t err = st7102_light_on(st, true);
#if BSP_LCD_PANEL_AUTO
    st7102_boot_end(&bus);
#endif
    ESP_RETURN_ON_ERROR(err, TAG, "ST7102 boot backlight");
    err = st->dpi_init(panel);
    if (err != ESP_OK) (void)st7102_light_off(st);
    return err;
}

esp_err_t bsp_st7102_set_brightness(esp_lcd_panel_handle_t panel, int percent)
{
    if (!panel || panel->init != st7102_init || !panel->user_data ||
        percent < 10 || percent > 100 || percent % 10) return ESP_ERR_INVALID_ARG;
    st7102_panel_t *st = panel->user_data;
    if (!st->backlight_on) return ESP_ERR_INVALID_STATE;
    const uint8_t level = st7102_level((unsigned)percent);
    esp_err_t err = esp_lcd_panel_io_tx_param(st->io, 0x51, &level, 1);
    if (err == ESP_OK) st->brightness = level;
    return err;
}

static esp_err_t st7102_disp_on_off(esp_lcd_panel_t *panel, bool on)
{
    st7102_panel_t *st = panel->user_data;
    if (on) {
        ESP_RETURN_ON_ERROR(esp_lcd_panel_io_tx_param(st->io, LCD_CMD_DISPON, NULL, 0),
                            TAG, "ST7102 display on");
        return st->backlight_on ? ESP_OK : st7102_light_on(st, false);
    }
    // Still issue Display Off if the backlight write fails. The caller
    // follows with Sleep In and records any failed panel commands.
    esp_err_t light = st7102_light_off(st);
    esp_err_t display = esp_lcd_panel_io_tx_param(st->io, LCD_CMD_DISPOFF, NULL, 0);
    return light == ESP_OK ? display : light;
}

static esp_err_t st7102_del(esp_lcd_panel_t *panel)
{
    st7102_panel_t *st = panel->user_data;
    if (st->backlight_on) (void)st7102_light_off(st);
    esp_err_t err = st->dpi_del(panel);
    if (err == ESP_OK) free(st);
    return err;
}

esp_err_t bsp_new_st7102_panel(esp_lcd_dsi_bus_handle_t bus, esp_lcd_panel_io_handle_t io,
                               const esp_lcd_dpi_panel_config_t *config, unsigned brightness,
                               esp_lcd_panel_handle_t *panel)
{
    st7102_panel_t *st = calloc(1, sizeof(*st));
    if (!st) return ESP_ERR_NO_MEM;
    esp_err_t err = esp_lcd_new_panel_dpi(bus, config, panel);
    if (err != ESP_OK) {
        free(st);
        return err;
    }
    st->io = io;
    if (brightness < 10 || brightness > 100 || brightness % 10) brightness = 100;
    st->brightness = st7102_level(brightness);
    st->dpi_init = (*panel)->init;
    st->dpi_del = (*panel)->del;
    (*panel)->user_data = st;
    (*panel)->init = st7102_init;
    (*panel)->del = st7102_del;
    (*panel)->reset = st7102_reset;
    (*panel)->disp_on_off = st7102_disp_on_off;
    return ESP_OK;
}
