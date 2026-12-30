// SPDX-License-Identifier: Apache-2.0
#pragma once
#include "esp_lcd_mipi_dsi.h"

esp_err_t bsp_new_st7102_panel(esp_lcd_dsi_bus_handle_t bus, esp_lcd_panel_io_handle_t io,
                               const esp_lcd_dpi_panel_config_t *config, unsigned brightness,
                               esp_lcd_panel_handle_t *panel);

// Scoped access to the host during panel initialization, before DPI starts.
typedef struct {
    uint32_t cmd, packet, channel;
} st7102_boot_bus_t;
void st7102_boot_begin(st7102_boot_bus_t *bus);
void st7102_boot_sample(void);
void st7102_boot_end(const st7102_boot_bus_t *bus);
