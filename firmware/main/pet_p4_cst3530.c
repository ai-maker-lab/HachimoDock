// CST3530 command and report layout verified against SensorLib's original driver:
// https://github.com/lewisxhe/SensorLib/blob/master/src/touch/TouchDrvCST3530.cpp
// Implementation for the existing shared ESP-IDF bus; no reset/configuration upload.
#include <string.h>
#include "pet_p4_cst3530.h"
static i2c_master_dev_handle_t device;
static esp_err_t command(uint32_t cmd, uint8_t *out, size_t size) {
    uint8_t bytes[] = {cmd >> 24, cmd >> 16, cmd >> 8, cmd};
    return out ? i2c_master_transmit_receive(device, bytes, 4, out, size, 50)
               : i2c_master_transmit(device, bytes, 4, 50);
}
static uint16_t le16(const uint8_t *p) { return p[0] | ((uint16_t)p[1] << 8); }
void pet_cst3530_deinit(void) {
    if (device && i2c_master_bus_rm_device(device) == ESP_OK) device = NULL;
}
esp_err_t pet_cst3530_init(i2c_master_bus_handle_t bus, uint8_t address, pet_cst328_info_t *info) {
    if (!bus || !info || (address != PET_CST3530_ADDRESS && address != PET_CST328_ADDRESS))
        return ESP_ERR_INVALID_ARG;
    if (device) return ESP_ERR_INVALID_STATE;
    memset(info, 0, sizeof(*info));
    i2c_device_config_t cfg = {.dev_addr_length = I2C_ADDR_BIT_LEN_7,
        .device_address = address, .scl_speed_hz = 400000};
    esp_err_t err = i2c_master_bus_add_device(bus, &cfg, &device);
    if (err != ESP_OK) return err;
    uint8_t data[50] = {0};
    err = command(0xD0030000, data, sizeof(data));
    if (err == ESP_OK && le16(data + 2) != 0xCACA) err = ESP_ERR_INVALID_RESPONSE;
    if (err == ESP_OK) {
        info->chip_id = le16(data);
        info->project_id = le16(data + 36);
        info->x_resolution = le16(data + 28);
        info->y_resolution = le16(data + 30);
        if (info->x_resolution < 100 || info->x_resolution > 4096 ||
            info->y_resolution < 100 || info->y_resolution > 4096) err = ESP_ERR_INVALID_SIZE;
    }
    // ACK only after a positive protocol identity, never on a bare address ACK.
    if (err == ESP_OK) err = command(0xD00002AB, NULL, 0);
    if (err != ESP_OK) pet_cst3530_deinit();
    return err;
}
esp_err_t pet_cst3530_read(pet_cst328_sample_t *sample) {
    if (!device || !sample) return ESP_ERR_INVALID_ARG;
    memset(sample, 0, sizeof(*sample));
    uint8_t data[32] = {0};
    esp_err_t err = command(0xD0070000, data, sizeof(data));
    if (err != ESP_OK) return err;
    err = command(0xD00002AB, NULL, 0);
    if (err != ESP_OK) return err;
    if (data[2] != 0xFF) return ESP_OK;
    unsigned count = data[3] & 15, keys = data[3] >> 4;
    if (count > 5 || keys + count > 5) return ESP_ERR_INVALID_RESPONSE;
    if (count) {
        uint16_t checksum = 0x55;
        for (unsigned i = 0; i < (keys + count) * 5; ++i) checksum += data[4 + i];
        if (checksum != le16(data)) return ESP_ERR_INVALID_RESPONSE;
    }
    sample->fresh = true; sample->count = count;
    if (!count) return ESP_OK;
    unsigned base = 4 + keys * 5;
    sample->down = (data[base + 4] >> 4) != 0;
    sample->id = data[base + 4] & 15;
    sample->x = data[base] | ((uint16_t)(data[base + 3] & 15) << 8);
    sample->y = data[base + 1] | ((uint16_t)(data[base + 3] & 0xF0) << 4);
    sample->strength = data[base + 2];
    return ESP_OK;
}
