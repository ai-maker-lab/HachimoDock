#ifndef PET_COMPONENT_NETWORK_DEVICE_H
#define PET_COMPONENT_NETWORK_DEVICE_H
#include "pet_component_network.h"
#include "pet_p4_component_card.h"
#if PET_P4_COMPONENT_NETWORK
#define PET_COMPONENT_NETWORK_ENABLED 1
#if CONFIG_MBEDTLS_ECP_DP_CURVE25519_ENABLED
void pet_net_device_seed(void);
#else
static inline void pet_net_device_seed(void) {}
#endif
void pet_net_device_envelope(pet_component_card_t *, uint64_t now, bool show);
bool pet_net_device_quick_reply(unsigned ticket);
unsigned pet_net_device_take_reply(const pet_net_lease_t *lease);
bool pet_net_device_storage_ready(void);
bool pet_net_device_activate(const char *, const cJSON *, pet_net_lease_t *);
void pet_net_device_retire(const char *owner);
bool pet_net_device_forget(const char *);
int pet_net_device_provision(const char *, const char *, const char *);
int pet_net_device_provision_target(const char *, const char *, const char *, const char *);
cJSON *pet_net_device_status(void);
#else
#define PET_COMPONENT_NETWORK_ENABLED 0
static inline void pet_net_device_envelope(pet_component_card_t *c,uint64_t now,bool show) {(void)c;(void)now;(void)show;}
static inline bool pet_net_device_quick_reply(unsigned ticket) {(void)ticket;return false;}
static inline unsigned pet_net_device_take_reply(const pet_net_lease_t *l) {(void)l;return 0;}
static inline void pet_net_device_seed(void) {}
static inline bool pet_net_device_storage_ready(void) { return false; }
static inline int pet_net_device_provision(const char *o, const char *k, const char *v) {
  (void)o;
  (void)k;
  (void)v;
  return PET_NET_UNAVAILABLE;
}
static inline int pet_net_device_provision_target(const char *o,const char *k,const char *v,const char *target) {
  (void)target; return pet_net_device_provision(o,k,v);
}
static inline cJSON *pet_net_device_status(void) { return NULL; }
static inline bool pet_net_device_activate(const char *id, const cJSON *policy,
                                           pet_net_lease_t *lease) {
  (void)id;
  (void)policy;
  if (lease)
    *lease = (pet_net_lease_t){0};
  return false;
}
static inline void pet_net_device_retire(const char *owner) { (void)owner; }
static inline bool pet_net_device_forget(const char *id) {
  (void)id;
  return true;
}
#endif
#endif
