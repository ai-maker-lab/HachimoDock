#pragma once
#include <stdbool.h>

typedef enum {
  PET_COMPONENT_OFFLINE,
  PET_COMPONENT_USB_HOST,
  PET_COMPONENT_DIRECT_WIFI,
} pet_component_route_t;

/* Select an upstream for a new operation. Callers keep in-flight writes on
 * their original transport, even if connectivity changes before the reply. */
static inline pet_component_route_t pet_component_route(bool wifi_online, bool usb_client_online) {
  if (wifi_online) return PET_COMPONENT_DIRECT_WIFI;
  return usb_client_online ? PET_COMPONENT_USB_HOST : PET_COMPONENT_OFFLINE;
}
