#pragma once
#include "pet_p4_protocol.h"
#define PET_P4_MEDIA_COVER_SIZE 192
#define PET_P4_MEDIA_QUEUE_MAX 128
#define PET_P4_MEDIA_LYRIC_MAX 256
#define PET_P4_MEDIA_LYRIC_BYTES 181
#define PET_P4_MEDIA_SOURCE_MAX 52
typedef struct {
  char title[121], artist[91], status[20], message[100];
  uint32_t position_ms, duration_ms;
  uint32_t queue_revision;
  uint8_t volume, page, selected, count;
  bool seeking, cover_ready;
  char source[PET_P4_MEDIA_SOURCE_MAX];
  uint8_t level;
  char queue[PET_P4_MEDIA_QUEUE_MAX][91];
  bool lyrics_ready;
  int lyric_index;
  uint64_t lyric_changed_ms;
  char lyric_lines[5][PET_P4_MEDIA_LYRIC_BYTES];
} pet_p4_media_view_t;
void pet_p4_media_init(void);
/* One snapshot shared by the paired LAN capabilities and BLE diagnostics.
 * The media lock also serializes install admission with all music producers. */
void pet_p4_media_add_resources(cJSON *parent);
bool pet_p4_media_install_hold(bool committing);
bool pet_p4_media_install_pending(void);
void pet_p4_media_install_release(void);
#if PET_P4_SYSTEM_WIFI
#define PET_P4_MEDIA_WIFI_SOURCE "wifi.audio"
#define PET_P4_MEDIA_WIFI_PLAYLIST_MAX 16
#define PET_P4_MEDIA_WIFI_PLAYLIST_BYTES 7168
bool pet_p4_media_wifi_playlist_valid(const cJSON *playlist);
/* Pass one active miniapp snapshot outside its runtime lock. Media copies a
 * new playlist and accepts NULL for repeated visible calls at that revision. */
void pet_p4_media_authorize_live_playlist_revision(const char *widget_id, const char *source,
                                                   bool visible, bool pc_connected, uint32_t revision,
                                                   const cJSON *playlist);
void pet_p4_media_authorize_live(const char *widget_id, const char *source, bool visible, bool pc_connected);
#endif
void pet_p4_media_transport(pet_p4_send_line_fn send,void *ctx);
void pet_p4_media_set_links(bool usb_connected, bool lan_connected);
/* Empty request-owned slot receives one immutable chunk status. Caller sends
 * and frees it on the original route after releasing its state lock. */
bool pet_p4_media_handle_with_reply(const char *topic,const cJSON *payload,
    pet_p4_send_line_fn send,void *ctx,pet_p4_query_reply_t *reply);
bool pet_p4_media_handle(const char *topic,const cJSON *payload,pet_p4_send_line_fn send,void *ctx);
bool pet_p4_media_action(const char *action);
bool pet_p4_media_live_action(const char *source,const char *action);
bool pet_p4_media_touch(const char *source,int index,int volume,uint32_t revision,uint64_t now_ms);
void pet_p4_media_stop_background(pet_p4_send_line_fn send, void *ctx);
void pet_p4_media_tick(uint64_t now_ms);
void pet_p4_media_visibility(const char *source, bool visible, uint64_t now_ms);
void pet_p4_media_view(pet_p4_media_view_t *out);
void pet_p4_media_blit(uint16_t *frame,int stride,int x,int y);
