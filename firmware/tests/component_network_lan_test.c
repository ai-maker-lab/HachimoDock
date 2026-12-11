/* Exercise the actual post-AEAD dispatcher with deterministic session and backend state. */
#include "cJSON.h"
#include <assert.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static unsigned generation=41, association=3, writes, queries;
static bool paired=true, online=true, trusted=true, forgetting=false, wired, ota, rebooting, locked;
#define usb_client_active wired
#define control_trusted trusted
#define atomic_load(p) (*(p))
#define PET_NET_DENIED (-2)
#define xSemaphoreTake(l,t) do { assert(!locked); locked=true; } while(0)
#define xSemaphoreGive(l) do { assert(locked); locked=false; } while(0)
static bool volume_available(void) { return paired && online && !forgetting; }
static const char *pet_p4_boot_identity(void) { return "aabbccdd11223344"; }
static unsigned pet_device_wifi_association(void) { return association; }
static bool pet_p4_ota_active(void) { return ota; }
static bool pet_p4_diagnostics_reboot_pending(void) { return rebooting; }
static uint32_t bundle_u32(const uint8_t *b) {
  return (uint32_t)b[0]<<24 | (uint32_t)b[1]<<16 | (uint32_t)b[2]<<8 | b[3];
}
static void mbedtls_platform_zeroize(void *p,size_t n) { memset(p,0,n); }
static cJSON *pet_net_device_status(void) {
  assert(locked); queries++; return cJSON_Parse("{\"ok\":true,\"active\":true}");
}
static int pet_net_device_provision_target(const char *owner,const char *name,const char *value,const char *target) {
  assert(locked && !strcmp(owner,"test-app") && !strcmp(name,"session") && *value);
  assert(!target || !strcmp(target,"https://api.example.org")); writes++; return 79;
}
#define PET_VAULT_SLOTS 8
#define PET_VAULT_BYTES 512
#define PET_VAULT_MISSING (-2)
static char fake_vault[PET_VAULT_SLOTS][PET_VAULT_BYTES + 1];
static int pet_component_vault_read(const char *owner, int slot, void *value, size_t capacity) {
  assert(locked && owner && *owner && slot >= 0 && slot < PET_VAULT_SLOTS);
  size_t len = strlen(fake_vault[slot]);
  if (!len) return PET_VAULT_MISSING;
  if (len > capacity) return -1;
  memcpy(value, fake_vault[slot], len);
  return (int)len;
}
static int pet_component_vault_write(const char *owner, int slot, const void *value, size_t size) {
  assert(locked && owner && *owner && slot >= 0 && slot < PET_VAULT_SLOTS && size <= PET_VAULT_BYTES);
  memcpy(fake_vault[slot], value, size);
  fake_vault[slot][size] = '\0';
  return 0;
}
static int pet_component_vault_erase(const char *owner, int slot) {
  assert(locked && owner && *owner && slot >= 0 && slot < PET_VAULT_SLOTS);
  fake_vault[slot][0] = '\0';
  return 0;
}
#include "../main/pet_p4_lan_component_network.inc"
static uint8_t buffer[LAN_NET_MAX+2];
static size_t frame(unsigned op) {
  memset(buffer,0,sizeof buffer); memcpy(buffer,pet_p4_boot_identity(),16);
  buffer[19]=3; buffer[20]=op;
  if(op!=LAN_NET_SET) return LAN_NET_PREFIX;
  const char data[]="test-app\0session\0https://api.example.org\0SYNTHETIC-SENSITIVE-MARKER";
  memcpy(buffer+LAN_NET_PREFIX,data,sizeof data);
  return LAN_NET_PREFIX+sizeof data;
}
static size_t vault_set_frame(const char *owner, uint8_t slot, const char *val) {
  memset(buffer, 0, sizeof buffer); memcpy(buffer, pet_p4_boot_identity(), 16);
  buffer[19] = 3; buffer[20] = LAN_NET_VAULT_SET;
  size_t pos = LAN_NET_PREFIX;
  size_t olen = strlen(owner) + 1; memcpy(buffer + pos, owner, olen); pos += olen;
  buffer[pos++] = slot;
  size_t vlen = strlen(val) + 1; memcpy(buffer + pos, val, vlen); pos += vlen;
  return pos;
}
static size_t vault_get_frame(const char *owner, uint8_t mask) {
  memset(buffer, 0, sizeof buffer); memcpy(buffer, pet_p4_boot_identity(), 16);
  buffer[19] = 3; buffer[20] = LAN_NET_VAULT_GET;
  size_t pos = LAN_NET_PREFIX;
  size_t olen = strlen(owner) + 1; memcpy(buffer + pos, owner, olen); pos += olen;
  buffer[pos++] = mask;
  return pos;
}
static void check(size_t n,unsigned gen,bool accepted) {
  size_t len=lan_component_net_request(buffer,n,gen);
  assert(len<LAN_NET_REPLY && len==strlen((char*)buffer));
  cJSON *r=cJSON_Parse((char*)buffer);
  assert(r && cJSON_IsTrue(cJSON_GetObjectItem(r,"ok"))==accepted);
  assert(!strstr((char*)buffer,"session") && !strstr((char*)buffer,"MARKER"));
  for(size_t i=len+1;i<n;i++) assert(buffer[i]==0);
  cJSON_Delete(r);
}
int main(void) {
  check(frame(LAN_NET_STATUS),generation,true); check(frame(LAN_NET_SET),generation,true);
  size_t n=frame(LAN_NET_SET);
  buffer[n++]=1; check(n,generation,false);
  n=frame(LAN_NET_SET); check(n-1,generation,false);
  n=frame(LAN_NET_STATUS); check(n+1,generation,false);
  check(frame(3),generation,false);
  for(unsigned i=0;i<21;i++){frame(LAN_NET_SET);check(i,generation,false);}
  frame(LAN_NET_SET);check(LAN_NET_MAX+1,generation,false);
  for(unsigned op=1;op<=2;op++){
    n=frame(op);buffer[0]^=1;check(n,generation,false);
    n=frame(op);buffer[19]++;check(n,generation,false);
    check(frame(op),generation+1,false);
    bool *off[]={&paired,&trusted,&online};
    for(unsigned j=0;j<3;j++){*off[j]=false;check(frame(op),generation,false);*off[j]=true;}
    forgetting=true;check(frame(op),generation,false);forgetting=false;
  }
  bool *block[]={&wired,&ota,&rebooting};
  for(unsigned i=0;i<3;i++){*block[i]=true;check(frame(LAN_NET_SET),generation,false);*block[i]=false;}
  /* Verify LAN_NET_VAULT_SET / LAN_NET_VAULT_GET / erase and gate rejections. */
  check(vault_set_frame("xindong-mailbox", 0, "小橘子"), generation, true);
  check(vault_set_frame("xindong-mailbox", 1, "0,1,2,3,4,5"), generation, true);
  check(vault_set_frame("xindong-mailbox", 8, "bad"), generation, false);
  for(unsigned i=0;i<3;i++){*block[i]=true;check(vault_set_frame("xindong-mailbox",0,"nope"),generation,false);*block[i]=false;}
  size_t vn = lan_component_net_request(buffer, vault_get_frame("xindong-mailbox", 0x03), generation);
  assert(vn < LAN_VAULT_REPLY && vn == strlen((char*)buffer));
  cJSON *vr = cJSON_Parse((char*)buffer);
  assert(vr && cJSON_IsTrue(cJSON_GetObjectItem(vr, "ok")));
  cJSON *vs = cJSON_GetObjectItem(vr, "slots");
  assert(vs && !strcmp(cJSON_GetStringValue(cJSON_GetObjectItem(vs, "0")), "小橘子"));
  assert(!strcmp(cJSON_GetStringValue(cJSON_GetObjectItem(vs, "1")), "0,1,2,3,4,5"));
  cJSON_Delete(vr);
  check(vault_set_frame("xindong-mailbox", 0, ""), generation, true);
  vn = lan_component_net_request(buffer, vault_get_frame("xindong-mailbox", 0x03), generation);
  vr = cJSON_Parse((char*)buffer);
  assert(vr && cJSON_IsTrue(cJSON_GetObjectItem(vr, "ok")));
  vs = cJSON_GetObjectItem(vr, "slots");
  assert(vs && !cJSON_GetObjectItem(vs, "0") && !strcmp(cJSON_GetStringValue(cJSON_GetObjectItem(vs, "1")), "0,1,2,3,4,5"));
  cJSON_Delete(vr);
  assert(writes==1 && queries==1 && !locked);
}
