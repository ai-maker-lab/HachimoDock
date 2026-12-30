"""Offline RTC HUD regression. The port, receiver, audio and clock are all simulated."""
import base64
import json
from pathlib import Path
import sys
from types import SimpleNamespace

import pytest

sys.path.insert(0, str(Path(__file__).parents[1] / 'tools'))
import duplex_memory_probe as probe


@pytest.mark.parametrize('flags,seconds', [
    ([], 120), (['--seconds', '30'], 30), (['--conversation-video'], 32),
    (['--conversation-video', '--seconds', '32'], 32),
    (['--conversation-video', '--seconds', '31'], None),
    (['--conversation-video', '--seconds', '33'], None),
    (['--conversation-video', 'no-consent'], None),
    (['--conversation-video', 'busy'], None),
])
def test_cli_preserves_default_and_guards(monkeypatch, tmp_path, flags, seconds):
    args = ['probe', '--port', 'mock', '--output', str(tmp_path/'new.json'),
            '--board', 'board', '--version', 'version']
    if 'no-consent' not in flags:
        args.append('--allow-audio')
    monkeypatch.setattr(sys, 'argv', args + [v for v in flags if v not in ('busy', 'no-consent')])
    monkeypatch.setattr(probe.subprocess, 'run',
                        lambda *a, **kw: SimpleNamespace(returncode=0 if 'busy' in flags else 1, stderr=''))
    calls = []
    monkeypatch.setattr(probe, 'run', calls.append)
    if seconds is None:
        with pytest.raises(SystemExit):
            probe.main()
        assert not calls
    else:
        probe.main()
        assert calls[0].seconds == seconds
        assert calls[0].conversation_video is ('--conversation-video' in flags)


def test_snapshot_is_a_strict_numeric_projection():
    runtime = dict(screenPage='main', audioPlaybackActive=False, conversationVideo=dict(active=True, frames=17, peakGapMs=False, note='PRIVATE'),
                   nativePrefetch=dict(lastWorkerUs=200, lastDecodeUs=-2, lastDecodeCore=1, lastSourceBytes=81234, metadata=7),
                   renderLifetime=dict(peakFrame=3, peakStartUs=2**67, workerPack=dict(lastUs='PRIVATE'),
                                       sameFramePhases=dict(rotateUs=11, overlayUs=22, text='PRIVATE')),
                   unapprovedUs='PRIVATE')
    assert probe.video_snapshot(runtime) == dict(
        conversationVideo=dict(active=True, frames=17), nativePrefetch=dict(lastWorkerUs=200, lastDecodeCore=1, lastSourceBytes=81234),
        renderLifetime=dict(peakFrame=3, workerPack={}, sameFramePhases=dict(rotateUs=11, overlayUs=22)))

    with pytest.raises(probe.ProbeFault):
        probe.video_snapshot(dict(runtime, renderLastUs='PRIVATE'))


class Board:
    """Synchronous fixture for the real sequencing and evidence code."""
    now = 0
    session = ''
    playing = False
    seq = 0

    def __init__(self, fault):
        self.fault = fault
        self.sent = []
        self.s = self
        checksum = 0xcbf29ce484222325
        for _ in range(640):
            checksum = checksum * 0x100000001b3 & 0xffffffffffffffff
        self.frame = dict(aec=True, bytes=640, checksum=f'{checksum:016x}',
                          sessionId='PRIVATE-CAPTURE', boardDeviceId='board',
                          data=base64.b64encode(bytes(640)).decode())

    def feed(self, topic, **fields):
        self.evidence.consume(dict(topic=topic, payload=fields))

    def advance(self, dt):
        self.now += round(dt * 1000)
        while self.session and self.seq < self.now // 20:
            self.feed('audio/chunk', conversationSessionId=self.session, seq=self.seq, **self.frame)
            self.seq += 1

    def request(self, *args):
        rtc = dict(active=bool(self.session) or self.fault == 'occupied',
                   elapsedMs=self.now, frames=self.now // 50, stallsOver100Ms=0,
                   peakGapMs=52, streamUnderruns=0, dspOver20msFrames=0)
        if self.fault == 'frozen' and self.now >= 18000:
            rtc['frames'] = 360
        if self.fault == 'stale' and self.now == 12000:
            rtc['active'] = False
        if self.fault == 'no-counter':
            del rtc['frames']
        playback = self.playing and self.fault != 'silent'
        return dict(ok=True, boardDeviceId='board', bootCount=3, faultResetCount=0,
                    runtime=dict(firmware='version', buildId='build', uptimeMs=10000+self.now,
                                 audioPlaybackActive=playback, screenPage='main', conversationVideo=rtc,
                                 nativePrefetch=dict(presentedFrames=self.now//20, label='PRIVATE')),
                    memory=dict.fromkeys(('freeInternalBytes', 'minimumFreeInternalBytes',
                                          'largestInternalBlockBytes', 'freeDmaBytes', 'freePsramBytes'), 100),
                    protocolMemory=dict(budgetRejected=0, allocationFailures=0, queueFull=0))

    def send(self, topic, payload):
        self.sent.append((topic, payload.get('state'), self.now))
        if topic == 'ui/conversation':
            if self.fault == 'lost-end' and payload['state'] == 'ended':
                return
            if self.fault == 'write-failed' and payload['state'] == 'speaking':
                raise OSError('simulated failure')
            sid = 'stale-session' if self.fault == 'wrong-session' else payload['sessionId']
            self.feed('audio/diagnostic', event='conversation_state', sessionId=sid,
                      uptimeMs=10000+self.now, ok=True, note='PRIVATE')
        elif topic == 'audio/conversation':
            self.session = payload['sessionId'] if payload['enabled'] else ''
            if self.session:
                self.feed('audio/begin', conversationSessionId=self.session,
                          boardDeviceId='board', sessionId='PRIVATE-CAPTURE')
            elif self.fault != 'lost-capture-end':
                digest = 0xcbf29ce484222325 * pow(0x100000001b3, 640*self.seq, 2**64) % 2**64
                if self.fault == 'stream-corruption':
                    digest ^= 1
                self.feed('audio/end', boardDeviceId='board', sessionId='PRIVATE-CAPTURE',
                          chunks=self.seq, bytes=640*self.seq, checksum=f'{digest:016x}')
        elif topic == 'audio/query':
            self.feed('audio/status', boardDeviceId='board', active=bool(self.session),
                      conversation=bool(self.session), playbackActive=self.playing,
                      audioAec=True, audioAecPreparing=False, dspWindowSamples=128,
                      streamUnderruns=0, dspOver20msFrames=0)
        elif topic == 'diagnostics/query':
            self.feed('diagnostics/status', requestId=payload['requestId'], **self.request())
        elif topic == 'audio/play_begin':
            self.playing = True
        elif topic == 'audio/play_flush':
            self.playing = False
            if self.fault == 'late-audio':
                self.feed('audio/chunk', conversationSessionId=self.session, seq=self.seq,
                          **dict(self.frame, data='PRIVATE'))

    def close(self):
        self.sent.append(('closed', None, self.now))


def simulate(monkeypatch, tmp_path, fault='', video=True):
    board = Board(fault)
    def receiver(port, evidence, backend):
        port.evidence = evidence
        return SimpleNamespace(start=lambda: None, close=lambda: None, check=lambda: None, failure=None)
    monkeypatch.setattr(probe, 'DuplexReceiver', receiver)
    monkeypatch.setattr(probe, 'Link', lambda _: board)
    monkeypatch.setattr(probe, 'time', SimpleNamespace(monotonic=lambda: board.now/1000, sleep=board.advance))
    output = tmp_path / 'probe.json'
    opts = SimpleNamespace(port='mock', board='board', version='version', seconds=32,
                           conversation_video=video, output=output)
    if fault:
        with pytest.raises((RuntimeError, OSError)):
            probe.run(opts)
    else:
        probe.run(opts)
    raw = output.read_text()
    assert 'PRIVATE' not in raw and 'duplex-probe-' not in raw and board.frame['data'] not in raw
    result = json.loads(raw)
    assert result['portReleased'] and board.sent[-1][0] == 'closed'
    assert result['complete'] is (not fault)
    return board.sent, result


def test_video_run_and_default_are_distinct(monkeypatch, tmp_path):
    sent, result = simulate(monkeypatch, tmp_path)
    assert [s for t,s,_ in sent if t == 'ui/conversation'] == ['preparing', 'listening', 'speaking', 'ended']
    assert next(ms for t,_,ms in sent if t == 'audio/play_begin') == 15000
    assert result['hud'] == [10000, 10000, 25000, 42000]
    assert result['stopped'] and result['integrityChecked'] == result['frames'] == 1600
    assert result['captureStream']['verified']
    assert result['captureStream']['declaredBytes'] == 1600 * 640
    for phase in ('listening', 'speaking'):
        assert result['videoWindows'][phase] == dict(elapsedMs=12000, lcdFrames=240, lcdFps=20)
    assert len(result['memory']) == sum(t == 'system/heartbeat' for t,_,_ in sent) == 16


def test_default_never_sends_hud_or_records_video(monkeypatch, tmp_path):
    sent, result = simulate(monkeypatch, tmp_path, video=False)
    assert not any(t in ('ui/conversation', 'system/heartbeat') for t,_,_ in sent)
    assert next(ms for t,_,ms in sent if t == 'audio/play_begin') == 5000
    assert 'hud' not in result and 'videoWindows' not in result
    assert len(result['memory']) == 7 and not any('perf' in row for row in result['memory'])


@pytest.mark.parametrize('fault', ['frozen', 'stale', 'silent', 'no-counter', 'wrong-session',
                                   'lost-end', 'write-failed', 'late-audio',
                                   'lost-capture-end', 'stream-corruption'])
def test_faults_fail_closed_but_still_stop_audio_and_exit_hud(monkeypatch, tmp_path, fault):
    sent, result = simulate(monkeypatch, tmp_path, fault)
    assert [t for t,_,_ in sent[-5:]] == [
        'audio/play_flush', 'audio/conversation', 'ui/conversation', 'audio/query', 'closed']
    assert sent[-3][1] == 'ended' and result['stopped']
    assert 'videoWindows' not in result


@pytest.mark.parametrize('fault', ['lost-capture-end', 'stream-corruption', 'late-audio'])
def test_non_video_probe_also_checks_the_final_audio_receipt(monkeypatch, tmp_path, fault):
    _, result = simulate(monkeypatch, tmp_path, fault, video=False)
    assert result['captureFailure'] == 'stream_integrity_failed'
    assert not result['captureStream']['verified']
    assert result['stopped']


def test_existing_conversation_is_never_taken_over(monkeypatch, tmp_path):
    sent, _ = simulate(monkeypatch, tmp_path, 'occupied')
    assert [t for t,_,_ in sent] == ['closed']
