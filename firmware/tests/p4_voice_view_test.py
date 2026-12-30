"""Compile the real view model and guard Session-independent recording rendering."""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def test_voice_view_lifecycle():
    with tempfile.TemporaryDirectory() as tmp:
        binary = Path(tmp) / "p4-voice-view-test"
        subprocess.run([
            "cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
            "-I", str(ROOT / "main"),
            str(ROOT / "main/pet_p4_view.c"),
            str(ROOT / "main/pet_p4_conversation.c"),
            str(ROOT / "tests/p4_voice_view_test.c"), "-o", str(binary),
        ], check=True)
        subprocess.run([str(binary)], check=True)


def test_queue_reset_does_not_end_physical_voice_hold():
    protocol = (ROOT / "main/pet_p4_protocol.c").read_text()
    reset = protocol.split("static void restore_idle_session_view(", 1)[1].split(
        "static void mark_current_session_terminal(", 1)[0]
    assert "session_voice_active = false" not in reset
    source = (ROOT / "main/pet_p4_input.c").read_text()
    clear = source.split('strcmp(binding->action, "session_clear") == 0', 1)[1].split(
        'strcmp(binding->action, "session_next")', 1)[0]
    assert "session_voice_active = false" not in clear
    assert 'strcmp(gesture, "hold_end") == 0' in source
    assert "state->session_voice_active = false" in source


def test_conversation_captions_follow_audio_and_isolate_agent_state():
    with tempfile.TemporaryDirectory() as tmp:
        binary = Path(tmp) / "p4-conversation-test"
        subprocess.run([
            "cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
            "-I", str(ROOT / "main"),
            str(ROOT / "main/pet_p4_view.c"),
            str(ROOT / "main/pet_p4_conversation.c"),
            str(ROOT / "tests/p4_conversation_test.c"), "-o", str(binary),
        ], check=True)
        subprocess.run([str(binary)], check=True)


def test_realtime_renderer_and_input_never_use_agent_queue():
    renderer = (ROOT / "main/pet_p4_renderer.c").read_text()
    assert "show_session_queue = !realtime && state && state->session_queue_count > 0" in renderer
    assert "if (!realtime) draw_session_queue(state, now_ms);" in renderer
    assert "realtime ? rgb565(42, 119, 225)" in renderer
    inputs = (ROOT / "main/pet_p4_input.c").read_text()
    dispatch = inputs.split("static void dispatch_binding_event(", 1)[1]
    assert dispatch.index("pet_p4_conversation_active(state)") < dispatch.index("active_global_priority_binding(state, event_name)")
    touch = (ROOT / "main/pet_p4_touch.c").read_text()
    assert "pet_p4_conversation_move(state" in touch
    main = (ROOT / "main/pet_p4_main.c").read_text()
    view_log = main.split('"view page=', 1)[1].split("last_logged_update =", 1)[0]
    assert "view.title" not in view_log
    assert "view.body" not in view_log


def test_recording_row_is_shared_without_duplicate_idle_bubble():
    source = (ROOT / "main/pet_p4_renderer.c").read_text()
    assert "draw_standalone_voice_overlay(&state->voice_feedback);" in source
    assert "if (!show_session_queue) draw_bubble(state, view, now_ms);" in source
    assert "draw_voice_input_row(x, y + 18)" in source
    assert "draw_voice_input_row(x, y + 62)" in source
    assert source.count('draw_text_line_vcenter("LISTENING"') == 1


def test_release_prompt_and_sw1_owner_follow_actual_draft(tmp_path):
    from p4_render_trace_test import function

    source = (ROOT / "main/pet_p4_renderer.c").read_text()
    harness = tmp_path / "voice-overlay.c"
    harness.write_text(r'''
#include <assert.h>
#include <string.h>
#include "pet_p4_protocol.h"
#define PET_P4_VOICE_BAR_HEIGHT 72
#define PET_P4_SESSION_CARD_X 35
#define PET_P4_SESSION_CARD_BOTTOM 435
#define PET_P4_SESSION_CARD_WIDTH 570
#define PET_P4_SESSION_CARD_RADIUS 16
static bool dark;
#define bubble_dark_glass_style() dark
#define draw_session_card_panel(...) ((void)0)
#define draw_bubble_accent_bar(...) ((void)0)
#define draw_voice_input_row(...) ((void)0)
#define esp_timer_get_time() 0
#define rgb565(r,g,b) ((g) > (r) ? 1 : 0)
#define fill_round_rect(a,b,c,h,...) ((void)(h))
#define draw_text_line_medium_vcenter(value,...) (second=(value))
#define pet_p4_render_trace_add(...) ((void)content_started)
static bool g_voice_bar_drawn, g_voice_draft_drawn;
static const char *title, *hint, *second;
static bool green;
static void draw_text_line_vcenter(const char *text, int x, int y, int h, int w,
                                   uint16_t color, int size, bool bold) {
  (void)x;(void)y;(void)h;(void)w;(void)color;(void)size;(void)bold;
  if (!title) { title = text; green = color == 1; } else hint = text;
}
static bool pet_p4_conversation_active(const pet_p4_runtime_state_t *s) {(void)s;return false;}
static bool pet_p4_ota_transfer_active(void) {return false;}
''' + function(source, 'draw_standalone_voice_overlay') + '\n' +
                       function(source, 'pet_p4_envelope_allowed') + r'''
static void check(pet_p4_runtime_state_t *s, const char *label, const char *prompt, bool draft) {
  title=hint=second=NULL;
  g_voice_draft_drawn=g_voice_bar_drawn=false;
  draw_standalone_voice_overlay(&s->voice_feedback);
  assert(g_voice_bar_drawn && g_voice_draft_drawn == draft && title && !strcmp(title,label));
  assert(prompt ? hint && !strcmp(hint,prompt) : !hint);
  assert(pet_p4_envelope_allowed(s,500) == (s->voice_feedback.phase >= PET_VOICE_SUBMITTED));
}
int main(void) {
  pet_p4_runtime_state_t state={.screen_page="main"};
  assert(pet_p4_envelope_allowed(&state,50));
  pet_voice_feedback_t *v=&state.voice_feedback;
  uint32_t token=pet_voice_feedback_begin(v,100);
  check(&state,"录音中",NULL,false);
  pet_voice_feedback_release(v,300,0);
  check(&state,"待发送","按 1 发送",false);
  assert(pet_voice_feedback_latch(v,330,331,0));
  check(&state,"发送中",NULL,false);
  pet_voice_meter_t m={.token=token,.ended=true,.capture_id="test"};
  assert(pet_voice_feedback_sync(v,&m,350));
  assert(pet_voice_feedback_update(v,token,"test",1,"draft_ready","完整",true,400));
  check(&state,"发送中",NULL,true);
  pet_voice_feedback_confirmed(v,450);
  check(&state,"发送中",NULL,false);
  assert(pet_voice_feedback_update(v,token,"test",2,"submitted","完整",true,520));
  assert(pet_p4_envelope_allowed(&state,550));

  for (int style=0;style<2;style++) {
    dark = style != 0;
    token=pet_voice_feedback_begin(v,600);
    pet_voice_feedback_release(v,700,0);
    m.token=token;
    assert(pet_voice_feedback_sync(v,&m,720));
    assert(pet_voice_feedback_update(v,token,"test",1,"draft_ready","识别内容",true,740));
    check(&state,"已写入草稿","按 1 发送",true);
    assert(green && !strcmp(second,"识别内容"));
    assert(pet_voice_feedback_update(v,token,"test",2,"draft_ready","新内容",false,750));
    check(&state,"待发送","按 1 发送",true);
    assert(!strcmp(second,"新内容"));

    const struct { const char *outcome, *label, *body; bool written; } results[] = {
      {"inserted","已写入草稿","未发送",true},
      {"retained","草稿已保留","未发送",true},
      {"posted","已尝试粘贴","请查看电脑，未发送",false},
      {"unconfirmed","请核对电脑草稿","未发送",false},
    };
    for (unsigned i=0; i<sizeof(results)/sizeof(*results); ++i) {
      pet_p4_runtime_state_t result=state;
      assert(pet_voice_feedback_update_outcome(&result.voice_feedback,token,"test",3,
        "submit_unknown","无关文本",results[i].written,results[i].outcome,780));
      check(&result,results[i].label,NULL,false);
      assert(green == results[i].written && !strcmp(second,results[i].body));
    }
    assert(pet_voice_feedback_update(v,token,"test",3,"cancelled","",false,790));
    check(&state,"已取消",NULL,false);
    assert(!green);
  }
}
''')
    binary = tmp_path / "voice-overlay"
    subprocess.run([
        "cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-I", ROOT / "main",
        ROOT / "main/pet_p4_voice_feedback.c", harness, "-o", binary,
    ], check=True)
    subprocess.run([binary], check=True)
