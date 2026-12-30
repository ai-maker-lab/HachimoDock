"""Replay the complete 30 s wired PTT stream against an independent decoder."""
import json
from pathlib import Path
import struct
import subprocess

ROOT = Path(__file__).resolve().parents[1]
CJSON = ROOT / 'tests/vendor/cjson'


def fnv(data, h=0xcbf29ce484222325):
    for b in data:
        h = (h ^ b) * 0x100000001b3 & 0xffffffffffffffff
    return h


def packet(line):
    assert line.startswith(b'!P2:') and len(line) <= 1324
    body = bytearray()
    it = iter(line[4:])
    reserved = bytes([0, 10, 13, 123, 91, 126])
    for v in it:
        if v == 126:
            index = next(it)
            assert 1 <= index <= len(reserved)
            v = reserved[index - 1]
        else:
            assert v not in reserved
        body.append(v)
    assert len(body) == 660
    stream, seq, pcm, digest = struct.unpack('<QI640sQ', body)
    assert stream == 0xaab07e5b7b0a0d00 and fnv(body[:652]) == digest
    return seq, pcm


def test_long_binary_ptt_exact_replay_and_ownership(tmp_path):
    audio = (ROOT / 'main/pet_p4_audio.c').read_text()
    sections = [
        ('static uint64_t fnv1a64_update(', 'static bool send_topic_to_transport('),
        ('#include "pet_p4_ptt_audio.inc"', 'static bool send_audio_chunk('),
        ('static void send_audio_end(', 'static uint16_t read_le16('),
    ]
    (tmp_path / 'ptt_production.inc').write_text('\n'.join(
        audio[audio.index(start):audio.index(end)] for start, end in sections))
    exe = tmp_path / 'ptt'
    subprocess.run(['cc', '-std=c11', '-Wall', '-Wextra', '-Werror', '-Wno-deprecated-declarations',
                    '-fsanitize=address,undefined', '-I', tmp_path, '-I', ROOT / 'main', '-I', CJSON,
                    ROOT / 'tests/p4_ptt_binary_audio_test.c', CJSON / 'cJSON.c', '-lm', '-o', exe], check=True)
    lines = subprocess.check_output([exe], timeout=15).split(b'\n')
    assert lines[0] == lines[1] and lines[-5] == lines[-4] == lines[-2] and not lines[-1]
    begin = json.loads(lines[0])['payload']
    end = json.loads(lines[-2])['payload']
    assert begin['pttStream'] == end['pttStream'] == 'aab07e5b7b0a0d00'
    assert begin['pttBinary'] == 1 and begin['targetSessionId'] == 'original'
    assert begin['boardDeviceId'] == end['boardDeviceId'] == 'p4-123456abcdef'
    assert begin['sessionId'] == end['sessionId'] and begin['voiceFeedbackToken'] == 7
    assert end['pttSendErrors'] == 2 and end['pttRetries'] == 9 and end['pttRetryMisses'] == 3
    assert end['bytes'] == 960000 and end['chunks'] == 1500 and end['durationMs'] == 30000
    frames = {}
    for line in lines[2:-5] + [lines[-3]]:
        seq, pcm = packet(line)
        assert frames.setdefault(seq, pcm) == pcm
    assert len(frames) == 1500
    original = bytes(640) + bytes((i + seq) & 255 for seq in range(1, 1500) for i in range(640))
    assert b''.join(frames[seq] for seq in range(1500)) == original
    assert end['checksum'] == f'{fnv(original):016x}'


def test_button_and_rtc_never_take_each_others_capture(tmp_path):
    """Exercise the real broker and capture transitions, including the terminal drain."""
    audio = (ROOT / 'main/pet_p4_audio.c').read_text()
    stubs = (ROOT / 'tests/p4_audio_realtime_test.c').read_text().split(
        '#include "production_voice_selection.inc"', 1)[0]
    sections = [
        ('typedef struct {\n  char agent[PET_P4_AGENT_MAX];', '#if PET_P4_SYSTEM_WIFI'),
        ('/* Pending requests and physical workers', 'static atomic_uint g_capture_tx_last_us'),
        ('esp_err_t pet_p4_audio_set_enabled(', 'static esp_err_t audio_stream_begin('),
    ]
    controls = '\n'.join(audio[audio.index(start):audio.index(end, audio.index(start))]
                         for start, end in sections)
    test = tmp_path / 'button_ownership.c'
    test.write_text(stubs + controls + r"""
static bool pet_p4_afe_ready(void) { return true; }
static int64_t capture_test_time(void) { return 0; }
static unsigned flushes;
static void audio_stream_flush_locked(void) { ++flushes; }

static void reject_rtc(void) {
  unsigned count = reservations(), old_resets = resets, old_flushes = flushes;
  uint64_t serial = g_capture_request_serial;
  assert(pet_p4_audio_conversation_set(true, false, "new") == ESP_ERR_INVALID_STATE);
  assert(pet_p4_audio_conversation_set(false, true, "stale") == ESP_ERR_INVALID_STATE);
  assert(!g_conversation_session[0] && !atomic_load(&g_conversation));
  assert(!atomic_load(&g_conversation_starting) && count == reservations());
  assert(resets == old_resets && flushes == old_flushes && serial == g_capture_request_serial);
}

int main(void) {
  pthread_mutexattr_t attr;
  assert(!pthread_mutexattr_init(&attr));
  assert(!pthread_mutexattr_settype(&attr, PTHREAD_MUTEX_RECURSIVE));
  assert(!pthread_mutex_init(&stream_lock, &attr));
  assert(!pthread_mutexattr_destroy(&attr));
  pet_p4_runtime_state_t state = {0};
  pet_resource_realtime_t work = {0};
  assert(pet_p4_audio_capture_start_button(NULL, 7, 41) == ESP_ERR_INVALID_STATE);
  const char *pages[] = {"", "app", "components", "settings", "touch_test"};
  for (unsigned i = 0; i < sizeof(pages) / sizeof(*pages); i++) {
    strcpy(state.screen_page, pages[i]);
    assert(pet_p4_audio_capture_start_button(&state, 0, 41) == ESP_ERR_INVALID_STATE);
    assert(pet_p4_audio_capture_start_button(&state, 7, 41) == ESP_ERR_INVALID_STATE);
  }
  strcpy(state.screen_page, "main");
  state.approval_active = true;
  assert(pet_p4_audio_capture_start_button(&state, 7, 41) == ESP_ERR_INVALID_STATE);
  state.approval_active = false;
  state.asset_transfer_active = true;
  assert(pet_p4_audio_capture_start_button(&state, 7, 41) == ESP_ERR_INVALID_STATE);
  state.asset_transfer_active = false;
  assert(!reservations() && !atomic_load(&g_capture_requested));
  assert(pet_p4_audio_capture_start_button(&state, 6, 41) == ESP_OK);
  pet_p4_audio_capture_cancel_button();
  assert(!capture_worker_take(&work, NULL, NULL, NULL, NULL) && !reservations());
  assert(pet_p4_audio_capture_start_button(&state, 7, 41) == ESP_OK);
  pet_p4_audio_capture_drop_hold(40); /* stale release, new request pending */
  reject_rtc(); /* queued */
  uint32_t token = 0;
  assert(capture_worker_take(&work, NULL, NULL, &token, NULL) && token == 7);
  pet_p4_audio_capture_drop_hold(40); /* stale release, new worker running */
  reject_rtc(); /* recording */
  assert(capture_worker_current(work));
  assert(pet_p4_audio_capture_stop() == ESP_OK);
  reject_rtc(); /* released but the worker is finishing the final frame */
  assert(pet_p4_audio_capture_start_button(&state, 0, 41) == ESP_OK);
  pet_p4_audio_capture_cancel_button();
  assert(!atomic_load(&g_button_capture_cancelled) && reservations() == 1);
  assert(pet_p4_audio_capture_start_button(&state, 8, 41) == ESP_OK);
  reject_rtc(); /* a second recording is queued while the first drains */
  capture_worker_done();
  pet_resources_device_realtime_end(&work);
  reject_rtc();
  assert(capture_worker_take(&work, NULL, NULL, &token, NULL) && token == 8);
  pet_p4_audio_capture_drop_hold(41);
  assert(!capture_worker_current(work) && atomic_load(&g_button_capture_cancelled));
  capture_worker_done();
  pet_resources_device_realtime_end(&work);
  assert(!reservations());

  assert(pet_p4_audio_conversation_set(true, false, "live") == ESP_OK);
  assert(capture_worker_take(&work, NULL, NULL, NULL, NULL));
  pet_p4_audio_capture_cancel_button();
  assert(capture_worker_current(work) && !atomic_load(&g_button_capture_cancelled));
  unsigned old_resets = resets;
  assert(pet_p4_audio_conversation_set(true, false, "live") == ESP_OK);
  assert(old_resets == resets && capture_worker_current(work));
  assert(pet_p4_audio_conversation_set(true, true, "next") == ESP_OK);
  assert(!strcmp(g_conversation_session, "next") && capture_worker_current(work));
  capture_worker_cancel(work); /* RTC remains active while its worker stops */
  assert(pet_p4_audio_capture_start_button(&state, 9, 41) == ESP_ERR_INVALID_STATE);
  assert(pet_p4_audio_conversation_set(false, true, "next") == ESP_OK);
  capture_worker_done();
  pet_resources_device_realtime_end(&work);
  assert(!reservations());

  g_stream_lock = NULL; /* microphone-only board */
  assert(conversation_claim_transition());
  assert(pet_p4_audio_capture_start_button(&state, 10, 41) == ESP_ERR_INVALID_STATE);
  atomic_store(&g_conversation_starting, false);
  assert(pet_p4_audio_capture_start_button(&state, 0, 41) == ESP_OK);
  reject_rtc(); /* non-negotiated legacy button press */
  assert(pet_p4_audio_capture_stop() == ESP_OK && !reservations());
  return 0;
}
""")
    exe = tmp_path / 'button_ownership'
    subprocess.run(['cc', '-std=c11', '-D_POSIX_C_SOURCE=200809L', '-Wall', '-Wextra', '-Werror',
                    '-Wno-unused-function', '-Wno-unused-variable', '-Wno-deprecated-declarations',
                    '-pthread', '-fsanitize=address,undefined', '-I', ROOT / 'main', '-I', CJSON,
                    '-I', ROOT / 'tests/program_probe_stubs', test, ROOT / 'main/pet_p4_resources.c',
                    ROOT / 'main/pet_p4_resources_device.c', '-o', exe], check=True)
    subprocess.run([exe], check=True, timeout=10)
