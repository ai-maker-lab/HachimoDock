#include "pet_p4_voice_feedback.h"

#include <assert.h>
#include <string.h>

static void release_then_confirm(void) {
  pet_voice_feedback_t view = {0};
  pet_voice_feedback_release(&view, 50, 0);
  assert(!view.released_ms && !pet_voice_feedback_latch(&view, 51, 52, 0));
  uint32_t token = pet_voice_feedback_begin(&view, 100);
  assert(!pet_voice_feedback_latch(&view, 150, 151, 0));
  pet_voice_feedback_release(&view, 99, 0);
  assert(!view.released_ms);
  pet_voice_feedback_release(&view, 200, 0);
  assert(view.phase == PET_VOICE_FINALIZING && !view.ended && !view.capture_id[0]);
  assert(view.released_ms == 200 && !view.release_epoch);
  assert(!pet_voice_feedback_latch(&view, 199, 201, 0));
  assert(!pet_voice_feedback_latch(&view, 200, 201, 0));
  assert(!pet_voice_feedback_latch(&view, 202, 201, 0));
  assert(!pet_voice_feedback_latch(&view, 201, 202, 1));
  assert(pet_voice_feedback_latch(&view, 201, 202, 0));
  pet_voice_feedback_release(&view, 203, 1);
  assert(view.released_ms == 200 && !view.release_epoch);
  assert(!pet_voice_feedback_latch(&view, 204, 205, 0) && view.pending_press_ms == 201);
  assert(!pet_voice_feedback_pending_ready(&view, 206));

  pet_voice_meter_t meter = {.token = token};
  memset(meter.capture_id, 'x', sizeof(meter.capture_id));
  assert(!pet_voice_feedback_sync(&view, &meter, 206) && !view.capture_id[0]);
  strcpy(meter.capture_id, "capture-first");
  assert(!pet_voice_feedback_sync(&view, &meter, 207));
  assert(!pet_voice_feedback_update(&view, token, meter.capture_id, 1, "partial", "临时", false, 208));
  assert(!pet_voice_feedback_update(&view, token, meter.capture_id, 2, "draft_ready", "过早", true, 209));
  meter.ended = true;
  assert(pet_voice_feedback_sync(&view, &meter, 210));
  assert(!pet_voice_feedback_pending_ready(&view, 211));
  strcpy(meter.capture_id, "other");
  assert(!pet_voice_feedback_sync(&view, &meter, 211) && !strcmp(view.capture_id, "capture-first"));
  assert(!pet_voice_feedback_update(&view, token, "other", 3, "draft_ready", "错误", true, 212));
  strcpy(meter.capture_id, "capture-first");
  assert(pet_voice_feedback_update(&view, token, meter.capture_id, 3, "draft_ready", "草稿", true, 213));
  assert(!pet_voice_feedback_pending_ready(&view, 214));
  view.presented_ms = 220;
  assert(!pet_voice_feedback_pending_ready(&view, 219));
  assert(pet_voice_feedback_pending_ready(&view, 220));
  assert(!pet_voice_feedback_can_confirm(&view, 201, 221));
  assert(pet_voice_feedback_pending_ready(&view, 222) && view.pending_press_ms == 201);
  pet_voice_feedback_confirmed(&view, 223);
  assert(!view.pending_press_ms && !pet_voice_feedback_pending_ready(&view, 224));
  assert(!pet_voice_feedback_latch(&view, 225, 226, 0));
}

static void delayed_press_and_separate_deadlines(void) {
  pet_voice_feedback_t view = {0};
  uint32_t token = pet_voice_feedback_begin(&view, 10);
  pet_voice_meter_t meter = {.token = token, .capture_id = "long-asr"};
  assert(!pet_voice_feedback_sync(&view, &meter, 20));
  /* The partial arrived while the physical release was queued. */
  assert(pet_voice_feedback_update(&view, token, meter.capture_id, 1, "partial", "临时", false, 105));
  pet_voice_feedback_release(&view, 9, 7);
  assert(!view.released_ms);
  pet_voice_feedback_release(&view, 100, 7);
  assert(view.phase == PET_VOICE_FINALIZING && view.released_ms == 100);
  meter.ended = true;
  assert(pet_voice_feedback_sync(&view, &meter, 120));
  assert(pet_voice_feedback_update(&view, token, meter.capture_id, 2, "draft_ready", "草稿", false, 200));
  pet_voice_feedback_t rendering = view;
  assert(pet_voice_feedback_latch(&rendering, 205, 206, 7));
  assert(!pet_voice_feedback_pending_ready(&rendering, 209));
  rendering.presented_ms = 210;
  assert(pet_voice_feedback_pending_ready(&rendering, 210));
  meter.failed = true;
  assert(pet_voice_feedback_sync(&rendering, &meter, 211));
  assert(rendering.phase == PET_VOICE_ERROR && !rendering.pending_press_ms);
  meter.failed = false;
  view.presented_ms = 210;
  pet_voice_feedback_t visible = view;
  assert(pet_voice_feedback_latch(&visible, 211, 212, 7));
  assert(pet_voice_feedback_pending_ready(&visible, 212));
  assert(pet_voice_feedback_can_confirm(&view, 211, 212));
  assert(pet_voice_feedback_latch(&view, 150, 430, 7)); /* Delayed double-click arbitration. */
  assert(pet_voice_feedback_pending_ready(&view, 12209));
  assert(!pet_voice_feedback_pending_ready(&view, 12210));
  assert(!pet_voice_feedback_sync(&view, &meter, 12210) && !view.pending_press_ms);

  token = pet_voice_feedback_begin(&view, 20000);
  pet_voice_feedback_release(&view, 20100, 7);
  assert(pet_voice_feedback_latch(&view, 20200, 20200, 7));
  assert(!pet_voice_feedback_sync(&view, &meter, 20099) && view.pending_press_ms == 20200);
  meter.token = token;
  assert(pet_voice_feedback_sync(&view, &meter, 32100) && view.pending_press_ms == 20200);
  pet_voice_feedback_t timed_out = view;
  assert(!pet_voice_feedback_sync(&timed_out, &meter, 40100) && !timed_out.token && !timed_out.pending_press_ms);
  assert(!pet_voice_feedback_update(&timed_out, token, meter.capture_id, 1, "draft_ready", "迟到", false, 40101));
  assert(pet_voice_feedback_update(&view, token, meter.capture_id, 1, "draft_ready", "完整", false, 32200));
  view.presented_ms = 32220;
  assert(pet_voice_feedback_pending_ready(&view, 32230));
}

static void pending_press_is_capture_scoped(void) {
  pet_voice_feedback_t view = {0};
  for (int i = 0; i < 5; ++i) {
    uint32_t token = pet_voice_feedback_begin(&view, 10);
    assert(!view.pending_press_ms && !view.released_ms && !view.release_epoch);
    pet_voice_feedback_release(&view, 100, 3);
    assert(pet_voice_feedback_latch(&view, 101, 102, 3));
    pet_voice_meter_t meter = {.token = token, .capture_id = "capture", .ended = true};
    if (i == 0) continue; /* New recording supersedes the pending one. */
    if (i == 1) {
      pet_voice_feedback_clear(&view); /* USB disconnect, rebind, or page exit. */
    } else if (i == 2) {
      meter.failed = true;
      assert(pet_voice_feedback_sync(&view, &meter, 110) && view.phase == PET_VOICE_ERROR);
      assert(!pet_voice_feedback_sync(&view, &meter, 111) && view.since_ms == 110);
    } else {
      assert(pet_voice_feedback_sync(&view, &meter, 110));
      assert(pet_voice_feedback_update(&view, token, meter.capture_id, 1,
          i == 3 ? "error" : "cancelled", "", false, 120));
    }
    assert(!view.pending_press_ms && !pet_voice_feedback_pending_ready(&view, 121));
    assert(!pet_voice_feedback_latch(&view, 122, 123, 3));
    assert(!pet_voice_feedback_update(&view, token, meter.capture_id, 2, "draft_ready", "旧稿", true, 130));
  }
}

static void draft_receipts_are_display_only(void) {
  const struct {
    const char *phase, *outcome, *text;
    bool inserted;
    pet_voice_phase_t expected;
  } cases[] = {
    {"submit_unknown", "inserted", "", true, PET_VOICE_DRAFT_INSERTED},
    {"submit_unknown", "posted", "已写入草稿，未发送", false, PET_VOICE_DRAFT_POSTED},
    {"submit_unknown", "retained", "", true, PET_VOICE_DRAFT_RETAINED},
    {"submit_unknown", "unconfirmed", "", false, PET_VOICE_DRAFT_UNCONFIRMED},
    {"submit_unknown", "inserted", "", false, PET_VOICE_DRAFT_UNCONFIRMED},
    {"submit_unknown", "retained", "", false, PET_VOICE_DRAFT_UNCONFIRMED},
    {"submit_unknown", "unknown", "已写入草稿，未发送", true, PET_VOICE_UNKNOWN},
    {"submit_unknown", NULL, "已写入草稿，未发送", true, PET_VOICE_UNKNOWN},
    {"cancelled", NULL, "已写入草稿，未发送", true, PET_VOICE_DRAFT_INSERTED},
    {"cancelled", NULL, "已尝试粘贴，请查看电脑", true, PET_VOICE_DRAFT_POSTED},
    {"cancelled", NULL, "草稿已保留，未发送", true, PET_VOICE_DRAFT_RETAINED},
    {"cancelled", NULL, "未发送，请核对电脑草稿", false, PET_VOICE_DRAFT_UNCONFIRMED},
    {"cancelled", NULL, "用户说已写入草稿，未发送", true, PET_VOICE_CANCELLED},
    {"cancelled", NULL, "已写入草稿，未发送。", true, PET_VOICE_CANCELLED},
    {"cancelled", NULL, "", false, PET_VOICE_CANCELLED},
    {"cancelled", "", "已写入草稿，未发送", true, PET_VOICE_CANCELLED},
  };
  for (size_t i=0; i<sizeof(cases)/sizeof(*cases); ++i) {
    pet_voice_feedback_t view = {0};
    uint32_t token = pet_voice_feedback_begin(&view, 10);
    pet_voice_meter_t meter = {.token=token, .capture_id="capture", .ended=true};
    pet_voice_feedback_release(&view, 100, 3);
    assert(pet_voice_feedback_latch(&view, 101, 102, 3));
    assert(pet_voice_feedback_sync(&view, &meter, 110));
    assert(!pet_voice_feedback_update_outcome(&view, token+1, "capture", 2, cases[i].phase,
        cases[i].text, cases[i].inserted, cases[i].outcome, 120));
    assert(view.pending_press_ms);
    assert(pet_voice_feedback_update_outcome(&view, token, "capture", 2, cases[i].phase,
        cases[i].text, cases[i].inserted, cases[i].outcome, 130));
    assert(view.phase == cases[i].expected && view.blocks_unscoped_confirm);
    assert(!view.pending_press_ms && !pet_voice_feedback_pending_ready(&view, 140));
    assert(!pet_voice_feedback_latch(&view, 141, 142, 3));
    assert(!pet_voice_feedback_can_confirm(&view, 141, 142));
    assert(!pet_voice_feedback_update(&view, token, "capture", 3, "draft_ready", "迟到", true, 150));
    assert(!pet_voice_feedback_sync(&view, &meter, 3629) && view.phase == cases[i].expected);
    assert(!pet_voice_feedback_sync(&view, &meter, 3630) && view.phase == PET_VOICE_IDLE);
  }
}

int main(void) {
  draft_receipts_are_display_only();
  release_then_confirm();
  delayed_press_and_separate_deadlines();
  pending_press_is_capture_scoped();
  uint8_t silence[640] = {0}, voice[640] = {0}, original[640];
  for (size_t i = 0; i < sizeof(voice); i += 2) voice[i + 1] = 0xe0;
  memcpy(original, voice, sizeof(voice));
  assert(pet_voice_pcm_level(silence, sizeof(silence)) == 0);
  assert(pet_voice_pcm_level(voice, sizeof(voice)) > 0);
  assert(!memcmp(original, voice, sizeof(voice)));

  pet_voice_feedback_t view = {0};
  assert(!view.blocks_unscoped_confirm);
  uint32_t token = pet_voice_feedback_begin(&view, 10);
  assert(view.blocks_unscoped_confirm);
  pet_voice_meter_t meter = {.token = token, .capture_id = "capture-a", .bars = {1, 23}};
  assert(!pet_voice_feedback_sync(&view, &meter, 11));
  assert(view.bars[1] == 23);
  assert(!pet_voice_feedback_update(&view, token, "other", 1, "partial", "你好", false, 12));
  assert(pet_voice_feedback_update(&view, token, "capture-a", 2, "partial", "你好", false, 12));
  assert(!strcmp(view.text, "你好"));
  assert(!pet_voice_feedback_update(&view, token, "capture-a", 1, "partial", "旧", false, 13));
  assert(!pet_voice_feedback_update(&view, token, "capture-a", 3, "draft_ready", "草稿", true, 14));
  meter.ended = true;
  assert(pet_voice_feedback_sync(&view, &meter, 15));
  assert(view.phase == PET_VOICE_FINALIZING);
  assert(!pet_voice_feedback_update(&view, token, "capture-a", 4, "partial", "迟到", false, 16));
  assert(pet_voice_feedback_update(&view, token, "capture-a", 3, "draft_ready", "草稿", true, 17));
  assert(!pet_voice_feedback_can_confirm(&view, 17, 18));
  assert(!pet_voice_feedback_sync(&view, &meter, 16) && view.phase == PET_VOICE_DRAFT);
  view.presented_ms = 20;
  assert(!pet_voice_feedback_can_confirm(&view, 19, 22));
  assert(pet_voice_feedback_can_confirm(&view, 21, 22));
  assert(!pet_voice_feedback_update(&view, token, "capture-a", 3, "submitted", "过早结果", true, 23));
  pet_voice_feedback_confirmed(&view, 23);
  assert(!pet_voice_feedback_can_confirm(&view, 24, 25));
  assert(pet_voice_feedback_update(&view, token, "capture-a", 3, "submit_unknown", "草稿", true, 25));
  assert(!pet_voice_feedback_update(&view, token, "capture-a", 4, "submitted", "迟到结果", true, 26));
  assert(!pet_voice_feedback_sync(&view, &meter, 3525) && view.phase == PET_VOICE_IDLE);
  assert(view.blocks_unscoped_confirm);

  uint32_t next = pet_voice_feedback_begin(&view, 4000);
  assert(next != token && !pet_voice_feedback_sync(&view, &meter, 4001) && !view.capture_id[0]);
  meter.token = next;
  strcpy(meter.capture_id, "capture-b");
  assert(pet_voice_feedback_sync(&view, &meter, 4002));
  assert(!pet_voice_feedback_update(&view, token, "capture-b", 1, "draft_ready", "旧稿", true, 4003));
  assert(pet_voice_feedback_update(&view, next, "capture-b", 2, "draft_ready", "草稿", true, 4004));
  view.presented_ms = 4005;
  assert(pet_voice_feedback_can_confirm(&view, 16004, 16004));
  assert(!pet_voice_feedback_can_confirm(&view, 16004, 16005));
  assert(!pet_voice_feedback_sync(&view, &meter, 16005) && !view.text[0]);
  assert(!pet_voice_feedback_update(&view, next, "capture-b", 3, "draft_ready", "旧稿", true, 16006));

  uint32_t connected = pet_voice_feedback_begin(&view, 17000);
  pet_voice_feedback_clear(&view);  // A fresh USB bind retires the previous capture.
  assert(view.blocks_unscoped_confirm);
  uint32_t newest = pet_voice_feedback_begin(&view, 17001);
  assert(newest != connected);
  meter.token = newest;
  assert(pet_voice_feedback_sync(&view, &meter, 17002));
  assert(pet_voice_feedback_update(&view, newest, "capture-b", 2, "draft_ready", "草稿", true, 17003));
  pet_voice_feedback_confirmed(&view, 17004);
  assert(pet_voice_feedback_update(&view, newest, "capture-b", 2, "submitted", "", true, 17005));
  assert(!pet_voice_feedback_sync(&view, &meter, 20505) && !view.blocks_unscoped_confirm);
  return 0;
}
