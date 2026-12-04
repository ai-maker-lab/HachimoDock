#pragma once
int xTaskCreate(void (*entry)(void *),const char *,int,void *arg,int,void *);
void vTaskDelay(int);
void vTaskDelete(void *);
