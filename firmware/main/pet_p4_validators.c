/* Emit one copy of the common ingress validators in the firmware. Standalone
 * utilities and freestanding component builds use the same bodies inline. */
#define PET_P4_DEFINE_VALIDATORS
#include "pet_p4_app_form_json.h"
#include "pet_p4_wifi_endpoint.h"
