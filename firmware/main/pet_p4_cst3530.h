#pragma once
#include "pet_p4_cst328.h"
#define PET_CST3530_ADDRESS 0x58
/* Separate 32-bit command protocol. Never reset GPIO or program controller flash. */
esp_err_t pet_cst3530_init(i2c_master_bus_handle_t bus, uint8_t address, pet_cst328_info_t *info);
esp_err_t pet_cst3530_read(pet_cst328_sample_t *sample);
void pet_cst3530_deinit(void);
