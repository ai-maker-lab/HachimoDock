#ifndef HACHI_RUNTIME_H
#define HACHI_RUNTIME_H

#include "hachi_sprite_stack.h"

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include "wasm_export.h"

#define HACHI_AUDIO_PROFILE "hachi-audio-v2"
#if !defined(ESP_PLATFORM) || (defined(PET_P4_WASM_AUDIO) && PET_P4_WASM_AUDIO)
#define HACHI_AUDIO_ENABLED 1
#else
#define HACHI_AUDIO_ENABLED 0
#endif
enum { HACHI_SAMPLE_NONE = -2, HACHI_SAMPLE_STOP = -1, HACHI_SAMPLE_MAX = 64,
       HACHI_MUSIC_FIRST = 64, HACHI_MUSIC_STOP = 128 };

enum { HACHI_NATIVE_W = 640, HACHI_NATIVE_H = 480 };
enum { HACHI_MAX_MODULE = 192 * 1024, HACHI_MAX_MEMORY_PAGES = 4, HACHI_MAX_SPRITE = 64 * 1024 };
enum { HACHI_POOL_BYTES = 768 * 1024 };
enum { HACHI_TEXT_LIMIT = 40, HACHI_TEXT_BYTES = 127, HACHI_TEXT_WORK = 240000 };

typedef struct {
    uint16_t x, y, px, color;
    char utf8[HACHI_TEXT_BYTES + 1];
} hachi_text_t;

typedef struct {
    unsigned count;
    hachi_text_t items[HACHI_TEXT_LIMIT];
} hachi_text_layer_t;

typedef struct {
    int32_t values[8];
    uint8_t present;
} hachi_saves_t;

typedef struct {
    int hz, ms, volume;
} hachi_tone_t;

typedef struct {
    uint64_t time_ms;
    int32_t value;
    uint32_t age_ms;
} hachi_snapshot_t;

enum { HACHI_HOST_LOCAL, HACHI_HOST_MONOTONIC, HACHI_HOST_UV, HACHI_HOST_AGENT_USAGE, HACHI_HOST_WEATHER };
enum { HACHI_HOST_UNAVAILABLE, HACHI_HOST_READY, HACHI_HOST_STALE };
#define HACHI_HOST_PROFILE "hachi-host-v1"
#define HACHI_DATA_PROFILE "p4-wasm-data-v1"
#define HACHI_FRAME_CONTINUATION_PROFILE "hachi-frame-continuation-v1"
enum { HACHI_FRAME_CONTINUATION_FLAG = 1 << 16 };
typedef int (*hachi_host_read_fn)(int kind, hachi_snapshot_t *out);

typedef int (*hachi_service_fn)(void *,unsigned,const void *,unsigned,void *,unsigned);

#define HACHI_CREDENTIALS_PROFILE "component-vault-v1"
enum { HACHI_CREDENTIAL_SLOTS = 8, HACHI_CREDENTIAL_BYTES = 512, HACHI_CREDENTIAL_CALLS = 8 };
typedef enum { HACHI_CREDENTIAL_WRITE, HACHI_CREDENTIAL_READ, HACHI_CREDENTIAL_ERASE } hachi_credential_op_t;
typedef int (*hachi_credential_fn)(void *context, hachi_credential_op_t op, unsigned slot,
                                   void *buffer, size_t size);

typedef struct {
    hachi_credential_fn credential;
    void *credential_context;
    struct hachi_preview_vault *preview_vault;
    unsigned credential_calls;
    hachi_service_fn service;
    void *service_context;
    unsigned service_calls;
    int (*data_read)(void *context, unsigned index, void *buffer, size_t size);
    void *data_context;
    uint32_t data_bytes;
    hachi_host_read_fn host_read;
    uint32_t (*host_random)(void);
    uint16_t *screen;
    int width, height;
    hachi_text_layer_t text;
    unsigned text_work;
    bool drawing_frame, inbox_callback;
    uint8_t desktop_input; /* bit 0: activity, bit 1: committed UTF-8 */
    bool frame_continuation;
    bool frame_pending;
#if HACHI_STACK_ENABLED
    void *stack_context, *terrain_context;
    bool stack_drawn, terrain_drawn;
#endif
    hachi_saves_t *saves;
    hachi_tone_t tones[8];
    unsigned tone_count;
    unsigned writes;
    unsigned operations;
    unsigned area;
    bool media_allowed;
    int media_command;
    int sample_index, music_index;
    bool sample_event;
    wasm_module_t module;
    wasm_module_inst_t instance;
    wasm_exec_env_t env;
    wasm_function_inst_t init, event, frame;
} hachi_runtime_t;

bool hachi_module_profile(const uint8_t *bytes, size_t size, bool *native_canvas);
bool hachi_module_host_profile(const uint8_t *bytes, size_t size, bool *native_canvas,
                               bool *host_services, bool *audio);
bool hachi_valid_profile(const uint8_t *bytes, size_t size);
const char *hachi_sprite_error(const uint8_t *bytes, size_t size, int width, int height);
bool hachi_runtime_init(void *pool, uint32_t size);
bool hachi_open(hachi_runtime_t *runtime, uint8_t *wasm, uint32_t size,
                uint16_t *screen, size_t screen_pixels, hachi_saves_t *saves, char *error, size_t error_size);
bool hachi_open_host(hachi_runtime_t *runtime, uint8_t *wasm, uint32_t size,
                     uint16_t *screen, size_t screen_pixels, hachi_saves_t *saves,
                     hachi_host_read_fn read, uint32_t (*random)(void), char *error, size_t error_size);
bool hachi_open_services(hachi_runtime_t *,uint8_t *,uint32_t,uint16_t *,size_t,hachi_saves_t *,
                        hachi_host_read_fn,uint32_t (*)(void),hachi_service_fn,void *,char *,size_t);
bool hachi_open_bound(hachi_runtime_t *,uint8_t *,uint32_t,uint16_t *,size_t,hachi_saves_t *,
                      hachi_host_read_fn,uint32_t (*)(void),hachi_service_fn,void *,
                      hachi_credential_fn,void *,char *,size_t);
bool hachi_module_credentials_profile(const uint8_t *module, size_t size, bool *uses);
bool hachi_module_data_profile(const uint8_t *bytes, size_t size, bool *uses);
bool hachi_module_network_profile(const uint8_t *,size_t,bool *);
bool hachi_module_stack_profile(const uint8_t *, size_t, bool *, bool *, bool *, bool *);
#if HACHI_STACK_ENABLED && defined(ESP_PLATFORM)
bool hachi_world_last_us(uint32_t timing[3]);
#endif
bool hachi_event_run(hachi_runtime_t *runtime, int type, int a, int b);
bool hachi_frame_run(hachi_runtime_t *runtime, int elapsed_ms);
void hachi_set_data_reader(hachi_runtime_t *runtime,
                           int (*read)(void *context, unsigned index, void *buffer, size_t size),
                           void *context, uint32_t bytes);
void hachi_close(hachi_runtime_t *runtime);
uint32_t hachi_screen_hash(const uint16_t *screen);

#endif
