/*
 * SPDX-License-Identifier: Apache-2.0
 *
 * Locally modified adaptation of Waveshare's ESP32-P4-WIFI6-Touch-LCD-4.3 BSP.
 * See this component's LICENSE and the repository's
 * licenses/DEPENDENCY-LICENSE-NOTICE.md for upstream provenance and notices.
 */
#pragma once
#include "esp_lcd_types.h"
#include "esp_lcd_mipi_dsi.h"
#include "sdkconfig.h"

#define BSP_LCD_ST7102_LANES 2
#define BSP_LCD_ST7102_LANE_MBPS 600
#define BSP_LCD_ST7102_CLOCK_MHZ 40

#if BSP_LCD_PANEL_AUTO
#define BSP_LCD_NV3049_LANES 2
#define BSP_LCD_NV3049_LANE_MBPS 500
#if BSP_LCD_NV3049_DMA_REFRESH
// Request the exact 240 / 10 divider on IDF 5.5.4.
#define BSP_LCD_NV3049_CLOCK_MHZ 24
// This generated v3 SDK function opts one DPI panel into the DMA fence.
void pet_p4_lcd_use_dma_refresh(esp_lcd_panel_handle_t panel);
#else
// IDF 5.5.1 integer division yields the measured 24 MHz.
#define BSP_LCD_NV3049_CLOCK_MHZ 23
#endif
#endif

/* LCD color formats */
#define ESP_LCD_COLOR_FORMAT_RGB565    (1)
#define ESP_LCD_COLOR_FORMAT_RGB888    (2)

/* LCD display color format */
#if CONFIG_BSP_LCD_COLOR_FORMAT_RGB565
#define BSP_LCD_COLOR_FORMAT        (ESP_LCD_COLOR_FORMAT_RGB565)
#define BSP_LCD_PIXEL_FORMAT        LCD_COLOR_PIXEL_FORMAT_RGB565
#define BSP_LCD_BITS_PER_PIXEL      (16)
#else
#define BSP_LCD_COLOR_FORMAT        (ESP_LCD_COLOR_FORMAT_RGB888)
#define BSP_LCD_PIXEL_FORMAT        LCD_COLOR_PIXEL_FORMAT_RGB888
#define BSP_LCD_BITS_PER_PIXEL      (24)
#endif
/* LCD display color bytes endianess */
#define BSP_LCD_BIGENDIAN           (0)
/* LCD display color space */
#define BSP_LCD_COLOR_SPACE         (ESP_LCD_COLOR_SPACE_RGB)

#define BSP_LCD_H_RES              (480)
#define BSP_LCD_V_RES              (640)

#define BSP_LCD_MIPI_DSI_LANE_NUM CONFIG_BSP_LCD_DSI_DATA_LANES
#define BSP_LCD_MIPI_DSI_LANE_BITRATE_MBPS CONFIG_BSP_LCD_DSI_LANE_BITRATE_MBPS

#if CONFIG_ESP32P4_REV_MIN_FULL >= 300
// The exact divider avoids a negative horizontal porch on P4 v3.
#define BSP_LCD_DPI_CLOCK_MHZ 24
#else
#define BSP_LCD_DPI_CLOCK_MHZ 25
#endif

#define BSP_MIPI_DSI_PHY_PWR_LDO_CHAN       (3)  // LDO_VO3 is connected to VDD_MIPI_DPHY
#define BSP_MIPI_DSI_PHY_PWR_LDO_VOLTAGE_MV (2500)

#ifdef __cplusplus
extern "C" {
#endif

typedef enum {
    BSP_DISPLAY_ID_UNKNOWN,
    BSP_DISPLAY_ID_NV3049,
    BSP_DISPLAY_ID_ST7102,
    BSP_DISPLAY_ID_ST7701,
} bsp_display_id_t;

/** Probe once before panel creation. Unverified replies, timeouts and builds
 * without panel probing return UNKNOWN. Only NV3049 has a verified signature. */
bsp_display_id_t bsp_probe_display_id(void);

#if BSP_LCD_PANEL_AUTO
bool bsp_probe_nv3049_display(void);
esp_err_t bsp_nv3049_sleep_for_flash(esp_lcd_panel_io_handle_t io, bool keep_command_mode);
#endif

/**
 * @brief BSP display configuration structure
 *
 */
typedef struct {
    bool nv3049;
    bool st7102;
    unsigned st7102_brightness;  /**< Boot percent, zero selects full brightness. */
} bsp_display_config_t;

/** Set an awake ST7102 to 10..100 percent in steps of 10 using DSI. */
esp_err_t bsp_st7102_set_brightness(esp_lcd_panel_handle_t panel, int percent);

/**
 * @brief BSP display return handles
 *
 */
typedef struct {
    esp_lcd_dsi_bus_handle_t    mipi_dsi_bus;  /*!< MIPI DSI bus handle */
    esp_lcd_panel_io_handle_t   io;            /*!< ESP LCD IO handle */
    esp_lcd_panel_handle_t      panel;         /*!< ESP LCD panel (color) handle */
    esp_lcd_panel_handle_t      control;       /*!< ESP LCD panel (control) handle */
} bsp_lcd_handles_t;

/**
 * @brief Create new display panel
 *
 * For maximum flexibility, this function performs only reset and initialization of the display.
 * You must turn on the display explicitly by calling esp_lcd_panel_disp_on_off().
 * The display's backlight is not turned on either. You can use bsp_display_backlight_on/off(),
 * bsp_display_brightness_set() (on supported boards) or implement your own backlight control.
 *
 * If you want to free resources allocated by this function, you can use esp_lcd API, ie.:
 *
 * \code{.c}
 * esp_lcd_panel_del(panel);
 * esp_lcd_panel_io_del(io);
 * esp_lcd_del_dsi_bus(mipi_dsi_bus);
 * \endcode
 *
 * @param[in]  config    display configuration
 * @param[out] ret_panel esp_lcd panel handle
 * @param[out] ret_io    esp_lcd IO handle
 * @return
 *      - ESP_OK         On success
 *      - Else           esp_lcd failure
 */
esp_err_t bsp_display_new(const bsp_display_config_t *config, esp_lcd_panel_handle_t *ret_panel, esp_lcd_panel_io_handle_t *ret_io);

/**
 * @brief Create new display panel
 *
 * For maximum flexibility, this function performs only reset and initialization of the display.
 * You must turn on the display explicitly by calling esp_lcd_panel_disp_on_off().
 * The display's backlight is not turned on either. You can use bsp_display_backlight_on/off(),
 * bsp_display_brightness_set() (on supported boards) or implement your own backlight control.
 *
 * If you want to free resources allocated by this function, you can use esp_lcd API, ie.:
 *
 * \code{.c}
 * esp_lcd_panel_del(panel);
 * esp_lcd_panel_del(control);
 * esp_lcd_panel_io_del(io);
 * esp_lcd_del_dsi_bus(mipi_dsi_bus);
 * \endcode
 *
 * @param[in]  config    display configuration
 * @param[out] ret_handles all esp_lcd handles in one structure
 * @return
 *      - ESP_OK         On success
 *      - Else           esp_lcd failure
 */
esp_err_t bsp_display_new_with_handles(const bsp_display_config_t *config, bsp_lcd_handles_t *ret_handles);

/**
 * @brief Initialize display's brightness
 *
 * Brightness is controlled with PWM signal to a pin controlling backlight.
 *
 * @return
 *      - ESP_OK                On success
 *      - ESP_ERR_INVALID_ARG   Parameter error
 */
esp_err_t bsp_display_brightness_init(void);

/**
 * @brief Set display's brightness
 *
 * Brightness is controlled with PWM signal to a pin controlling backlight.
 * Brightness must be already initialized by calling bsp_display_brightness_init() or bsp_display_new()
 *
 * @param[in] brightness_percent Brightness in [%]
 * @return
 *      - ESP_OK                On success
 *      - ESP_ERR_INVALID_ARG   Parameter error
 */
esp_err_t bsp_display_brightness_set(int brightness_percent);
int bsp_display_brightness_get(void);
/**
 * @brief Turn on display backlight
 *
 * Brightness is controlled with PWM signal to a pin controlling backlight.
 * Brightness must be already initialized by calling bsp_display_brightness_init() or bsp_display_new()
 *
 * @return
 *      - ESP_OK                On success
 *      - ESP_ERR_INVALID_ARG   Parameter error
 */
esp_err_t bsp_display_backlight_on(void);

/**
 * @brief Turn off display backlight
 *
 * Brightness is controlled with PWM signal to a pin controlling backlight.
 * Brightness must be already initialized by calling bsp_display_brightness_init() or bsp_display_new()
 *
 * @return
 *      - ESP_OK                On success
 *      - ESP_ERR_INVALID_ARG   Parameter error
 */
esp_err_t bsp_display_backlight_off(void);

#ifdef __cplusplus
}
#endif
