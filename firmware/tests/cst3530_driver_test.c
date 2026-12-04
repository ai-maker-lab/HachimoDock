#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "cst328_host_stubs.h"
#include "pet_p4_cst3530.h"
static int bus, dev, addr;
static uint8_t info[50], report[32];
static bool fail_info, fail_read, fail_ack;
static unsigned ack, removed;
void vTaskDelay(unsigned ms) { (void)ms; }
esp_err_t i2c_master_bus_add_device(void *b, const i2c_device_config_t *c, void **d) {
 assert(b == &bus && c->device_address == addr && c->scl_speed_hz == 400000);
 *d = &dev; return ESP_OK;
}
esp_err_t i2c_master_bus_rm_device(void *d) { assert(d == &dev); ++removed; return ESP_OK; }
static uint32_t cmd(const uint8_t *p, size_t n) {
 assert(n == 4); return ((uint32_t)p[0]<<24)|((uint32_t)p[1]<<16)|((uint32_t)p[2]<<8)|p[3];
}
esp_err_t i2c_master_transmit(void *d,const uint8_t *p,size_t n,int timeout) {
 assert(d==&dev && timeout==50 && cmd(p,n)==0xD00002AB);
 ++ack; return fail_ack ? ESP_ERR_TIMEOUT : ESP_OK;
}
esp_err_t i2c_master_transmit_receive(void *d,const uint8_t *p,size_t n,uint8_t *out,size_t len,int timeout) {
 assert(d==&dev && timeout==50);
 if(cmd(p,n)==0xD0030000) {assert(len==50); if(fail_info)return ESP_ERR_TIMEOUT;memcpy(out,info,len);}
 else {assert(cmd(p,n)==0xD0070000 && len==32);if(fail_read)return ESP_ERR_TIMEOUT;memcpy(out,report,len);}
 return ESP_OK;
}
static void reset(void) {
 pet_cst3530_deinit(); memset(info,0,sizeof(info));memset(report,0,sizeof(report));
 info[0]=0x30;info[1]=0x35;info[2]=info[3]=0xCA;
 info[28]=240;info[30]=0x40;info[31]=1;info[36]=0x12;info[37]=0x34;
 addr=0x58;ack=removed=0;fail_info=fail_read=fail_ack=false;
}
static void checksum(unsigned n) {
 unsigned sum=0x55;for(unsigned i=0;i<n*5;i++)sum+=report[4+i];report[0]=sum;report[1]=sum>>8;
}
int main(void) {
 pet_cst328_info_t i;pet_cst328_sample_t s;
 reset();assert(pet_cst3530_init(NULL,addr,&i)==ESP_ERR_INVALID_ARG);
 assert(pet_cst3530_init(&bus,0x38,&i)==ESP_ERR_INVALID_ARG);
 info[2]=0;assert(pet_cst3530_init(&bus,addr,&i)==ESP_ERR_INVALID_RESPONSE && ack==0 && removed==1);
 reset();fail_info=true;assert(pet_cst3530_init(&bus,addr,&i)==ESP_ERR_TIMEOUT && ack==0 && removed==1);
 reset();info[28]=0;assert(pet_cst3530_init(&bus,addr,&i)==ESP_ERR_INVALID_SIZE && ack==0);
 reset();fail_ack=true;assert(pet_cst3530_init(&bus,addr,&i)==ESP_ERR_TIMEOUT && removed==1);
 reset();assert(pet_cst3530_init(&bus,addr,&i)==ESP_OK && ack==1);
 assert(i.chip_id==0x3530 && i.project_id==0x3412 && i.x_resolution==240 && i.y_resolution==320);
 assert(pet_cst3530_init(&bus,addr,&i)==ESP_ERR_INVALID_STATE);
 assert(pet_cst3530_read(&s)==ESP_OK && !s.fresh);
 report[2]=0xFF;report[3]=1;report[4]=0xAB;report[5]=0xCD;report[6]=87;report[7]=0x12;report[8]=0x23;checksum(1);
 assert(pet_cst3530_read(&s)==ESP_OK && s.fresh && s.down && s.count==1);
 assert(s.x==0x2AB && s.y==0x1CD && s.id==3 && s.strength==87);
 report[0]^=1;assert(pet_cst3530_read(&s)==ESP_ERR_INVALID_RESPONSE && !s.fresh);
 report[3]=0xF5;assert(pet_cst3530_read(&s)==ESP_ERR_INVALID_RESPONSE);
 report[3]=0x06;assert(pet_cst3530_read(&s)==ESP_ERR_INVALID_RESPONSE);
 report[3]=0;assert(pet_cst3530_read(&s)==ESP_OK && s.fresh && !s.down && !s.count);
 report[3]=1;report[8]=3;checksum(1);assert(pet_cst3530_read(&s)==ESP_OK && !s.down);
 report[3]=0x11;report[9]=42;report[10]=99;report[11]=12;report[12]=0;report[13]=0x14;checksum(2);
 assert(pet_cst3530_read(&s)==ESP_OK && s.down && s.id==4 && s.x==42 && s.y==99);
 unsigned old=ack;fail_read=true;assert(pet_cst3530_read(&s)==ESP_ERR_TIMEOUT && ack==old);
 fail_read=false;fail_ack=true;assert(pet_cst3530_read(&s)==ESP_ERR_TIMEOUT && !s.fresh);
 reset();addr=0x1A;assert(pet_cst3530_init(&bus,addr,&i)==ESP_OK);
 pet_cst3530_deinit();pet_cst3530_deinit();assert(removed==1);
 assert(pet_cst3530_read(&s)==ESP_ERR_INVALID_ARG);
 puts("CST3530 identity, 0x58/0x1a, checksum, contact/release, bounds and I2C failure tests passed");
}
