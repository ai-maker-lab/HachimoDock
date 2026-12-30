"""Replay wire snapshots through the firmware's actual session merge on the host."""
import json
from pathlib import Path
import subprocess

import pytest

from p4_dsh_bubble_integration_test import function

ROOT = Path(__file__).resolve().parents[1]


@pytest.fixture(scope="module")
def replay(tmp_path_factory):
    directory = tmp_path_factory.mktemp("session_dedup")
    code = directory / "replay.c"
    exe = directory / "replay"
    main = ROOT / "main"
    cjson = ROOT / "tests/vendor/cjson"
    protocol = (main / "pet_p4_protocol.c").read_text()
    functions = [
        "copy_text", "lifecycle_is", "lifecycle_is_active", "lifecycle_is_terminal",
        "session_ids_match", "find_session_queue_item", "json_string", "json_u64",
        "json_bounded_u64", "json_session_id_array_contains", "handle_session_current",
    ]
    code.write_text(r'''
#include <assert.h>
#include <math.h>
#include <stdio.h>
#include <string.h>
#include "cJSON.h"
#include "pet_p4_protocol.h"
#define PET_P4_JSON_SAFE_INTEGER_MAX 9007199254740991ULL
#define PET_P4_SESSION_NOTICE_MS 2200ULL
static long long now_us;
static unsigned cues;
static long long esp_timer_get_time(void) { return now_us; }
void pet_p4_test_message_check_view(const pet_p4_runtime_state_t *s) { assert(s); }
static void restore_idle_session_view(pet_p4_runtime_state_t *s,const char *event) {
  assert(s && event);
}
static void pet_p4_audio_play_event_cue(const char *name) {
  assert(!strcmp(name, "session_terminated"));
  ++cues;
}
static char g_last_stopped_cue_session[PET_P4_SESSION_QUEUE_ID_MAX];
static unsigned long long g_last_stopped_cue_revision;
''' + "\n".join(function(protocol, name) for name in functions) + r'''
int main(void) {
  pet_p4_runtime_state_t s = {0};
  char line[16384];
  while (fgets(line, sizeof(line), stdin)) {
    now_us += 1000000;
    cJSON *input = cJSON_Parse(line);
    assert(input);
    handle_session_current(&s, input);
    cJSON_Delete(input);
    assert(s.session_queue_count <= PET_P4_SESSION_QUEUE_MAX);
    assert(s.current_session_count == s.session_queue_count);
    assert(s.current_session_index <= s.session_queue_count);
    cJSON *out = cJSON_CreateObject();
    cJSON_AddStringToObject(out, "agent", s.current_session_agent);
    cJSON_AddStringToObject(out, "binding", s.current_session_id);
    cJSON_AddStringToObject(out, "selected", s.current_session_index
      ? s.session_queue[s.current_session_index - 1].id : "");
    cJSON_AddNumberToObject(out, "cues", cues);
    cJSON *ids = cJSON_AddArrayToObject(out, "ids");
    cJSON *expiry = cJSON_AddArrayToObject(out, "expiry");
    for (unsigned i = 0; i < s.session_queue_count; ++i) {
      cJSON_AddItemToArray(ids, cJSON_CreateString(s.session_queue[i].id));
      cJSON_AddItemToArray(expiry, cJSON_CreateNumber(s.session_queue[i].terminal_until_ms));
    }
    char *wire = cJSON_PrintUnformatted(out);
    puts(wire);
    cJSON_free(wire);
    cJSON_Delete(out);
  }
}
''')
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                    "-include", "pet_p4_text_copy.h", "-I", str(main), "-I", str(cjson),
                    str(code), str(cjson / "cJSON.c"), "-o", str(exe)], check=True)

    def run(*snapshots):
        result = subprocess.run([str(exe)], check=True, text=True, capture_output=True,
                                input="".join(json.dumps(s) + "\n" for s in snapshots))
        return [json.loads(line) for line in result.stdout.splitlines()]

    return run


def card(key, state="working", body="子任务", **fields):
    return dict(id=key, title="Codex 会话", content=body, state=state,
                transitionRevision=1, terminalRemainingMs=60000, **fields)


def frame(*rows, target="auto", agent="codex", **fields):
    return dict(agentId=agent, sessionId=target, sessions=rows, count=len(rows), **fields)


def test_identical_visible_rows_preserve_exact_target_and_stable_order(replay):
    rows = [card("a"), card("other", body="不同内容"), card("b"), card("c")]
    first, again, changed = replay(frame(*rows, target="b"), frame(*rows, target="b"),
                                   frame(*rows, target="c"))
    assert first == again
    for snapshot, key in [(first, "b"), (changed, "c")]:
        assert snapshot["ids"] == [key, "other"]
        assert snapshot["binding"] == snapshot["selected"] == key


def test_old_terminal_cannot_duplicate_a_new_card_or_refresh_its_expiry(replay):
    old, new = card("old", "done"), card("new", "completed")
    a, b, c, d = replay(frame(old), frame(new), frame(new), frame())
    assert a["ids"] == ["old"]
    for snapshot in (b, c, d):
        assert snapshot["ids"] == ["new"]
        assert snapshot["expiry"] == [62000]
        assert snapshot["binding"] == "auto"


def test_prefix_alias_is_one_session_but_nested_ids_are_distinct(replay):
    a, b = replay(frame(card("t", body="before"), card("codex:codex:t"), target="codex:codex:t"),
                  frame(card("codex:t"), card("codex:topic:t", body="thread"),
                        card("codex:other:t", body="other"), target="codex:t"))
    assert a["ids"] == [a["selected"]] == ["codex:codex:t"]
    assert b["ids"] == ["codex:t", "codex:topic:t", "codex:other:t"]
    assert b["binding"] == b["selected"] == "codex:t"


def test_waiting_notifications_and_different_statuses_are_independent(replay):
    rows = [card(str(i), state) for i, state in enumerate(
        ["waiting_user", "waiting_user", "notification", "notification", "done", "working"])]
    result, = replay(frame(*rows, target="3"))
    assert result["ids"] == [r["id"] for r in rows]
    assert result["selected"] == "3"


def test_agent_ownership_and_original_control_binding(replay):
    a, b, mixed = replay(
        frame(card("a", "done"), target="a"),
        frame(card("b", "done"), agent="claude", target="b"),
        frame(card("codex:t", agentId="codex"), card("claude:t", agentId="claude"),
              agent="codex", target="codex:t"))
    assert a["ids"] == ["a"]
    assert b["ids"] == ["b"] and b["agent"] == "claude"
    assert mixed["ids"] == ["codex:t", "claude:t"]
    assert mixed["selected"] == mixed["binding"] == "codex:t"


def test_retained_active_card_and_renderer_body_fallback(replay):
    a, b = replay(frame(card("prev", body=""), target="prev"),
                  frame(card("new", body="working"), activeSessionIds=["prev", "new"],
                        target="new"))
    assert a["ids"] == ["prev"]
    assert b["ids"] == [b["selected"]] == ["new"]


def test_stopped_cue_only_for_final_visible_row(replay):
    packet = frame(card("child", "stopped"), card("root", "stopped"), target="root")
    a, b = replay(packet, packet)
    assert a == b
    assert a["ids"] == ["root"] and a["cues"] == 1
