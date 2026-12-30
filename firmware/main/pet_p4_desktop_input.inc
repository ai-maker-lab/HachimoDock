/* A single foreground guest owns this mailbox. Producers never enter WAMR,
 * consume touch queue slots, or wait for the renderer. Queue receipt only. */
#include "pet_p4_keyboard_view.h"
#include <pthread.h>

enum { DESKTOP_ACTIVITY = 1, DESKTOP_TEXT = 2, DESKTOP_VISUAL = 4, DESKTOP_MAX_TEXT = 192 };
static portMUX_TYPE desktop_lock = portMUX_INITIALIZER_UNLOCKED;
static struct {
  unsigned session;
  char owner[48], last_request[65];
  uint8_t flags, count, size, offset;
  bool legacy, pulse;
  uint8_t text[DESKTOP_MAX_TEXT];
} desktop;

static struct {
  pet_keyboard_view_layout_t layout;
  pet_keyboard_view_flash_t active[PET_KEYBOARD_VIEW_MAX_ACTIVE];
  pet_display_effect_motion_t motion[PET_DISPLAY_EFFECT_MAX_TRACKS];
  uint64_t deadline_ms;
  unsigned theme, variant;
  int pending_sample, shown_sample;
  bool mode_delivered;
  char last_request[65], last_control[65];
} desktop_view;

enum { DESKTOP_VIEW_LEASE_MS = 4000 };
static pthread_mutex_t desktop_assets_lock = PTHREAD_MUTEX_INITIALIZER;
#ifdef EXT_RAM_BSS_ATTR
static EXT_RAM_BSS_ATTR uint8_t desktop_sprite_bytes[PET_DISPLAY_EFFECT_MAX_ASSET_BYTES];
#else
static uint8_t desktop_sprite_bytes[PET_DISPLAY_EFFECT_MAX_ASSET_BYTES];
#endif
static unsigned desktop_assets_session;
static pet_display_effect_asset_t desktop_sprites[PET_DISPLAY_EFFECT_MAX_ASSETS];
static pet_display_effect_track_t desktop_tracks[PET_DISPLAY_EFFECT_MAX_TRACKS];

static void desktop_view_clear(void) {
  memset(desktop_view.active, 0, sizeof desktop_view.active);
  memset(desktop_view.motion, 0, sizeof desktop_view.motion);
  desktop_view.pending_sample = -1;
  desktop_view.shown_sample = -1;
  desktop_view.deadline_ms = 0;
}

/* Called with the short mailbox lock held. Renewal has no key dependency. */
static bool desktop_view_live(uint64_t now_ms) {
  if (desktop_view.deadline_ms > now_ms) return true;
  if (desktop_view.deadline_ms) desktop_view_clear();
  return false;
}

static void desktop_bind(unsigned session, const char *id, const char *hash, unsigned flags) {
  /* Before the generic ABI this module used two fixed synthetic button events.
   * Match verified bytes, never a mutable package name or untrusted wire code. */
  bool legacy = !flags && hash &&
    !strcmp(hash, "cd715842f4be99be63466b5f2d78c396ff470c3c7209337cfd5cb32959cc3b59");
  size_t n = id ? strlen(id) : 0;
  portENTER_CRITICAL(&desktop_lock);
  memset(&desktop, 0, sizeof desktop);
  memset(&desktop_view, 0, sizeof desktop_view);
  desktop_view_clear();
  if (session && n && n < sizeof desktop.owner) {
    desktop.session = session;
    memcpy(desktop.owner, id, n);
    desktop.flags = legacy ? DESKTOP_ACTIVITY : flags;
    desktop.legacy = legacy;
  }
  portEXIT_CRITICAL(&desktop_lock);
}

static bool desktop_bind_view(unsigned session, const uint8_t *module, size_t size) {
  pet_keyboard_view_layout_t layout;
  if (!pet_keyboard_view_parse(&layout, module, size)) return false;
  pthread_mutex_lock(&desktop_assets_lock);
  unsigned offset = 0;
  memset(desktop_sprites, 0, sizeof desktop_sprites);
  for (unsigned i = 0; i < layout.sprite_count; ++i) {
    pet_display_effect_asset_t sprite = layout.sprites[i];
    memcpy(desktop_sprite_bytes + offset, sprite.bytes, sprite.size);
    sprite.bytes = desktop_sprite_bytes + offset;
    offset += sprite.size;
    desktop_sprites[i] = sprite;
    // The published mailbox layout never borrows the worker's module buffer.
    layout.sprites[i].bytes = NULL;
  }
  memcpy(desktop_tracks, layout.tracks, sizeof desktop_tracks);
  desktop_assets_session = session;
  pthread_mutex_unlock(&desktop_assets_lock);
  portENTER_CRITICAL(&desktop_lock);
  if (desktop.session == session) {
    desktop_view.layout = layout;
    desktop.flags |= DESKTOP_VISUAL;
  }
  portEXIT_CRITICAL(&desktop_lock);
  return layout.bank_count != 0;
}

static void desktop_update_theme(unsigned session, const int32_t *values) {
  portENTER_CRITICAL(&desktop_lock);
  if (desktop.session == session && desktop_view.layout.bank_count) {
    const unsigned theme = (unsigned)values[desktop_view.layout.theme_slot];
    const unsigned selected = theme < desktop_view.layout.bank_count ? theme : 0;
    if (selected != desktop_view.theme) {
      desktop_view.theme = selected;
      desktop_view.pending_sample = -1;
      desktop_view.shown_sample = -1;
    }
  }
  portEXIT_CRITICAL(&desktop_lock);
}

static void desktop_queue_sample(void) {
  if (!desktop_view.layout.bank_count) return;
  const pet_keyboard_view_bank_t bank = desktop_view.layout.banks[desktop_view.theme];
  if (!bank.count) {
    desktop_view.pending_sample = -1;
    return;
  }
  desktop_view.pending_sample = bank.first + desktop_view.variant++ % bank.count;
}

static void desktop_offer_shown_sample(unsigned session, int sample) {
  if (sample < 0) return;
  const uint64_t now_ms = (uint64_t)(esp_timer_get_time() / 1000);
  portENTER_CRITICAL(&desktop_lock);
  if (desktop.session == session && desktop_view_live(now_ms)) desktop_view.shown_sample = sample;
  portEXIT_CRITICAL(&desktop_lock);
}

static int desktop_take_shown_sample(unsigned session) {
  int sample = -1;
  const uint64_t now_ms = (uint64_t)(esp_timer_get_time() / 1000);
  portENTER_CRITICAL(&desktop_lock);
  if (desktop.session == session && desktop_view_live(now_ms)) {
    sample = desktop_view.shown_sample;
    desktop_view.shown_sample = -1;
  }
  portEXIT_CRITICAL(&desktop_lock);
  return sample;
}

static bool desktop_tracks_enabled(unsigned session) {
  portENTER_CRITICAL(&desktop_lock);
  const bool tracks = desktop.session == session && desktop_view.mode_delivered;
  portEXIT_CRITICAL(&desktop_lock);
  return tracks;
}

static bool desktop_view_relevant(unsigned session, unsigned revision) {
  return session && revision && atomic_load(&requested_revision) == revision &&
      atomic_load(&failed_session) != session && !atomic_load(&save_request);
}

static unsigned pet_p4_wasm_keyboard_view_snapshot(unsigned revision, pet_keyboard_view_rect_t *rects) {
  const unsigned session = atomic_load(&requested);
  if (!desktop_view_relevant(session,revision)) return 0;
  const uint64_t now_ms = (uint64_t)(esp_timer_get_time() / 1000);
  unsigned count = 0;
  portENTER_CRITICAL(&desktop_lock);
  if (desktop.session == session && desktop.flags & DESKTOP_VISUAL && desktop_view_live(now_ms))
    count = pet_keyboard_view_snapshot(&desktop_view.layout, desktop_view.active, now_ms, rects);
  portEXIT_CRITICAL(&desktop_lock);
  return count;
}

bool pet_p4_wasm_keyboard_view_active(unsigned revision, bool frame_tracks) {
  const unsigned session = atomic_load(&requested);
  if (!desktop_view_relevant(session,revision)) return false;
  if (frame_tracks) return true;
  pet_keyboard_view_rect_t scratch[PET_KEYBOARD_VIEW_MAX_ACTIVE];
  return pet_p4_wasm_keyboard_view_snapshot(revision,scratch) != 0;
}

/* Only the LCD renderer calls this. Do not pass the panel buffer to a guest
 * surface, screenshots, remote preview, or recording. */
static int desktop_draw_view(unsigned revision, bool frame_tracks, uint16_t *panel,
                             const uint8_t *(*glyph)(char),
                             unsigned *sound_session) {
  const unsigned session = atomic_load(&requested);
  if (!desktop_view_relevant(session,revision)) return -1;
  const uint64_t now_ms = (uint64_t)(esp_timer_get_time() / 1000);
  pet_keyboard_view_rect_t rects[PET_KEYBOARD_VIEW_MAX_ACTIVE];
  pet_display_effect_pose_t poses[PET_DISPLAY_EFFECT_MAX_TRACKS];
  unsigned count = 0, pose_count = 0, layout_version = 0;
  int sample = -1;
  portENTER_CRITICAL(&desktop_lock);
  if (desktop.session == session && desktop.flags & DESKTOP_VISUAL) {
    const bool view_live = desktop_view_live(now_ms);
    layout_version = desktop_view.layout.version;
    if (frame_tracks) {
      pose_count = desktop_view.layout.track_count;
      for (unsigned i = 0; i < pose_count; ++i)
        poses[i] = pet_display_effect_pose(&desktop_view.layout.tracks[i], &desktop_view.motion[i], now_ms);
    }
    if (view_live && (!desktop_view.layout.track_count || pose_count))
      count = pet_keyboard_view_snapshot(&desktop_view.layout, desktop_view.active, now_ms, rects);
    if (count) sample = desktop_view.pending_sample;
    if (count || !view_live) desktop_view.pending_sample = -1;
  }
  portEXIT_CRITICAL(&desktop_lock);
  if (!count && !pose_count) return -1;
  pthread_mutex_lock(&desktop_assets_lock);
  const bool live = desktop_assets_session == session && atomic_load(&requested) == session &&
      atomic_load(&requested_revision) == revision && atomic_load(&failed_session) != session &&
      !atomic_load(&save_request);
  if (live) {
    if (layout_version == 4) {
      pet_display_effect_pose_t overlays[PET_KEYBOARD_VIEW_MAX_ACTIVE];
      for (unsigned i = 0; i < count; ++i) overlays[i] = pet_keyboard_view_highlight(&rects[i]);
      pet_display_effect_compose(panel, desktop_sprites, overlays, count,
                                 desktop_tracks, poses, pose_count);
    } else {
      pet_keyboard_view_paint_portrait(panel, rects, count, glyph);
      for (unsigned i = 0; i < count; ++i)
        if (rects[i].sprite)
          pet_display_effect_paint_asset(panel, rects[i].sprite_x, rects[i].sprite_y,
                                        &desktop_sprites[rects[i].sprite - 1]);
    }
    *sound_session = session;
  }
  pthread_mutex_unlock(&desktop_assets_lock);
  return live ? sample : -1;
}

static const char *desktop_string(const cJSON *p, const char *key) {
  return cJSON_GetStringValue(cJSON_GetObjectItemCaseSensitive(p, key));
}

cJSON *pet_p4_wasm_desktop_input(const cJSON *p) {
  const char *request = desktop_string(p, "requestId");
  const char *id = desktop_string(p, "widgetId"), *kind = desktop_string(p, "kind");
  if (!request || !*request || strlen(request) > 64 ||
      request[strspn(request, "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ._-")] ||
      !id || !*id || strlen(id) >= sizeof desktop.owner || !kind) return NULL;
  bool probe = !strcmp(kind, "probe"), activity = !strcmp(kind, "activity");
  bool visual = !strcmp(kind, "visual");
  const cJSON *count = cJSON_GetObjectItemCaseSensitive(p, "count");
  const cJSON *body = cJSON_GetObjectItemCaseSensitive(p, "text");
  const cJSON *preset = cJSON_GetObjectItemCaseSensitive(p, "preset");
  const char *text = cJSON_GetStringValue(body);
  size_t len = text ? strlen(text) : 0;
  /* Both wire decoders validate the complete UTF-8 JSON before cJSON. */
  bool valid = !strcmp(kind, "text") && !count && !preset && len && len <= DESKTOP_MAX_TEXT;
  for (size_t i = 0; valid && i < len; ++i) {
    uint8_t c = text[i];
    valid = (c >= 32 && c != 127) || c == '\n' || c == '\t';
  }
  if (activity) valid = !body && !preset && cJSON_IsNumber(count) && count->valueint >= 0 &&
      count->valueint <= 8 && count->valuedouble == count->valueint;
  if (probe) valid = !body && !count && !preset;
  if (visual) valid = !body && !count && cJSON_IsNumber(preset) &&
      (preset->valueint == 0 || preset->valueint == 1 ||
       pet_keyboard_view_usage((unsigned)preset->valueint)) && preset->valuedouble == preset->valueint;
  unsigned session = atomic_load(&requested);
  bool live = valid && cJSON_GetArraySize(p) == (probe ? 3 : 5) && session && atomic_load(&requested_revision) &&
    session != atomic_load(&failed_session) && !atomic_load(&save_request) &&
    (probe || cJSON_GetNumberValue(cJSON_GetObjectItemCaseSensitive(p, "session")) == session);
  cJSON *reply = cJSON_CreateObject();
  if (!reply || !cJSON_AddStringToObject(reply, "requestId", request)) {
    cJSON_Delete(reply);
    return NULL;
  }
  bool ok = false;
  unsigned flags = 0;
  const uint64_t now_ms = visual ? (uint64_t)(esp_timer_get_time() / 1000) : 0;
  portENTER_CRITICAL(&desktop_lock);
  if (live && desktop.session == session && desktop.flags && !strcmp(desktop.owner, id)) {
    flags = desktop.flags;
    if (visual) {
      const unsigned value = preset->valueint;
      if ((flags & DESKTOP_VISUAL) && value <= 1) {
        if (strcmp(desktop_view.last_control, request)) {
          if (value == 0) {
            (void)desktop_view_live(now_ms);
            desktop_view.deadline_ms = now_ms + DESKTOP_VIEW_LEASE_MS;
          } else {
            desktop_view_clear();
          }
          strcpy(desktop_view.last_control, request);
        }
        ok = true;
      } else if ((flags & DESKTOP_VISUAL) && desktop_view_live(now_ms)) {
        if (!strcmp(desktop_view.last_request, request)) {
          ok = true;
        } else if (pet_keyboard_view_flash(&desktop_view.layout, desktop_view.active, value, now_ms)) {
          pet_keyboard_view_retarget(&desktop_view.layout, desktop_view.motion, value, now_ms);
          desktop_queue_sample();
          strcpy(desktop_view.last_request, request);
          ok = true;
        }
      }
    } else if (probe || (!visual && !strcmp(desktop.last_request, request))) {
      ok = true;
    } else {
      if (activity && (flags & DESKTOP_ACTIVITY) && desktop.count + count->valueint <= 8) {
        desktop.pulse = true;
        desktop.count += count->valueint;
        ok = true;
      } else if (!activity && (flags & DESKTOP_TEXT) && !desktop.size) {
        memcpy(desktop.text, text, len);
        desktop.size = len;
        ok = true;
      }
      if (ok) strcpy(desktop.last_request, request);
    }
  }
  portEXIT_CRITICAL(&desktop_lock);
  cJSON_AddBoolToObject(reply, "ok", ok);
  cJSON_AddNumberToObject(reply, "session", ok ? session : 0);
  /* Released desktop clients only accept bits 0 and 1. Negotiate the
   * display feature independently so old drivers keep activity and text. */
  cJSON_AddNumberToObject(reply, "flags", flags & (DESKTOP_ACTIVITY | DESKTOP_TEXT));
  if (ok && (flags & DESKTOP_VISUAL)) cJSON_AddBoolToObject(reply, "keyboardView", true);
  return reply;
}

/* One count event per batch. Text uses four little-endian bytes per event.
 * b = (total bytes << 8) | offset; a partial message never crosses a session. */
static bool desktop_next(unsigned session, input_t *out) {
  bool ready = false;
  portENTER_CRITICAL(&desktop_lock);
  if (session && desktop.session == session) {
    const bool protected_view = desktop_view.layout.version >= 3 &&
        desktop_view_live((uint64_t)(esp_timer_get_time() / 1000));
    if (desktop_view.layout.track_count && protected_view != desktop_view.mode_delivered) {
      // The visible-layer owner changes independently of individual presses.
      desktop_view.mode_delivered = protected_view;
      *out = (input_t){session, 9, 0, protected_view};
      ready = true;
    } else if (desktop.pulse) {
      if (desktop.legacy) {
        *out = (input_t){session, 4, desktop.count ? 137 : 227, 0};
        if (desktop.count) --desktop.count;
      } else {
        *out = (input_t){session, 9, desktop.count, protected_view};
        desktop.count = 0;
      }
      desktop.pulse = desktop.count != 0;
      ready = true;
    } else if (desktop.size) {
      uint32_t word = 0;
      int tag = (desktop.size << 8) | desktop.offset;
      for (unsigned i = 0; i < 4 && desktop.offset < desktop.size; ++i) {
        word |= (uint32_t)desktop.text[desktop.offset] << (i * 8);
        desktop.text[desktop.offset++] = 0;
      }
      *out = (input_t){session, 10, (int)word, tag};
      if (desktop.offset == desktop.size) desktop.offset = desktop.size = 0;
      ready = true;
    }
  }
  portEXIT_CRITICAL(&desktop_lock);
  return ready;
}
