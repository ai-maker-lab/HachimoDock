#!/usr/bin/env python3
"""Opt-in acoustic load probe. Obtain user consent before --allow-audio.

Generates quiet test tones in memory, checks then discards microphone PCM,
and persists bounded sanitized diagnostics only. Not an echo-quality or real PC test.

Add --conversation-video to the normal --allow-audio invocation on an idle pet
home screen for a fixed 32 s run. HUD playback starts at 15 s. Compare confirmed
LCD frames in the 2–14 s and 18–30 s windows in report.videoWindows.
"""
import argparse
import base64
import json
import math
import os
import re
import select
from pathlib import Path
import struct
import subprocess
import sys
import threading
import time
import uuid

from preserving_ota import Link as OtaLink
from runtime_memory_probe import sanitize

FNV_OFFSET = 0xcbf29ce484222325


FIELDS = ('active', 'conversation', 'audioAec', 'audioAecPreparing', 'playbackActive',
          'dspFrames', 'dspLastUs', 'dspMaxUs', 'dspP95Us', 'dspP99Us',
          'dspWindowSamples', 'dspOver20msFrames', 'dspAecUs', 'dspNsUs', 'dspVadUs',
          'internalFreeBytes', 'internalLargestBytes', 'captureTxLastUs',
          'captureTxMaxUs', 'uartAudioFailures', 'captureStackMinBytes', 'streamUnderruns', 'streamBufferedMs')


def write_known_progress(raw, write, stats, clock=time.monotonic, sleep=time.sleep):
    """Bound a nonblocking write, resuming only its confirmed unwritten suffix.

    pyserial's POSIX timed write waits for *next* writability even after os.write
    accepted bytes. A timeout then loses that count. Do not replay that call.
    This probe uses the nonblocking fd directly, without changing the OTA tool.
    """
    start, offset = clock(), 0
    stats.update(frameBytes=len(raw), writtenBytes=0, blockedCalls=0)
    try:
        while offset < len(raw):
            if clock() - start >= 3:
                raise TimeoutError('Bounded probe write deadline')
            part = raw[offset:offset+64]
            try:
                count = write(part)
            except (BlockingIOError, InterruptedError):
                stats['blockedCalls'] += 1
                sleep(.001)
                continue
            if type(count) is not int or not 0 < count <= len(part):
                raise OSError('Invalid probe write progress')
            offset += count
            stats['writtenBytes'] = offset
            if offset < len(raw):
                sleep(.0005)
    finally:
        stats['elapsedMs'] = round((clock() - start) * 1000, 3)


class Link(OtaLink):
    """Probe-only macOS backend; no driver drains or uncertain write retries."""
    def __init__(self, port):
        super().__init__(port)
        self.write_stats = {}
        self.known_progress = sys.platform == 'darwin'
        if self.known_progress:
            import fcntl
            if not fcntl.fcntl(self.s.fileno(), fcntl.F_GETFL) & os.O_NONBLOCK:
                self.s.close()
                raise RuntimeError('Probe requires a nonblocking descriptor')

    def send(self, topic, payload):
        if not self.known_progress:
            return super().send(topic, payload)
        raw = (json.dumps(dict(topic=topic, payload=payload), separators=(',', ':')) + '\n').encode()
        write_known_progress(raw, lambda part: os.write(self.s.fileno(), part), self.write_stats)

    def resync_before_stop(self):
        # A failed frame may be partial. Terminate it before a fresh STOP;
        # never replay its audio bytes or purge incoming stop confirmation.
        if self.known_progress:
            write_known_progress(b'\n', lambda part: os.write(self.s.fileno(), part), {})
        else:
            self.s.write(b'\n')


class ProbeFault(RuntimeError):
    """Only caller-defined constant codes; never device text or PCM."""


def video_snapshot(runtime):
    """Project counters only. Never copy captions, request IDs or arbitrary subtrees."""
    def counters(obj, *keys):
        if not isinstance(obj, dict):
            return {}
        return {k: obj[k] for k in keys if type(obj.get(k)) is int and 0 <= obj[k] < 2**63}

    perf = counters(runtime, 'uptimeMs', 'renderSubmittedFrames', 'renderUnchangedFrames',
                    'renderLastUs', 'renderP95Us', 'renderDecodeUs')
    # Existing memory evidence also records these top-level rendering counters.
    # Reject invalid types before sanitize() can retain text inside numeric fields.
    if any(type(v) is not int for k, v in runtime.items() if k.startswith('render')
           and k in ('renderTargetIntervalMs', 'renderLastUs', 'renderP95Us', 'renderDecodeUs',
                     'renderWindowSamples', 'renderMaxUs', 'renderSubmittedFrames', 'renderUnchangedFrames')):
        raise ProbeFault('invalid_render_counter')
    if runtime.get('screenPage') != 'main' or type(runtime.get('audioPlaybackActive')) is not bool:
        raise ProbeFault('invalid_video_context')
    video = runtime.get('conversationVideo')
    if not isinstance(video, dict) or type(video.get('active')) is not bool:
        raise ProbeFault('missing_conversation_video')
    perf['conversationVideo'] = dict(counters(video, 'frames', 'elapsedMs', 'fpsX10', 'peakGapMs',
        'firstFrameMs', 'stallsOver100Ms', 'intervalMs', 'throttledMs', 'dspOver20msFrames', 'streamUnderruns'),
        active=video['active'])
    perf['nativePrefetch'] = counters(runtime.get('nativePrefetch'), 'decodedFrames', 'presentedFrames',
        'completedClips', 'lastClipDurationMs', 'lastClipExpectedMs', 'lastClipSourceFrames',
        'lastClipPresentedFrames', 'lastLoopGapMs', 'lastWorkerUs', 'lastDecodeUs', 'lastOfferUs',
        'lastDecodeCore', 'lastSourceBytes', 'lastQueueUs', 'lastTakeUs', 'lastReadyWaitUs', 'lastRestartUs')
    life = runtime.get('renderLifetime')
    if isinstance(life, dict):
        # The lifetime peak may predate this session. Retain timestamps for attribution.
        peak = counters(life, 'peakFrame', 'peakStartUs', 'peakEndUs', 'maxUs')
        peak['workerPack'] = counters(life.get('workerPack'), 'lastUs', 'frames', 'fallbacks')
        peak['sameFramePhases'] = counters(life.get('sameFramePhases'), 'assetUs', 'decodeUs',
            'packUs', 'convertUs', 'overlayUs', 'rotateUs', 'lcdUs', 'contentUs', 'commonUs',
            'resolveUs', 'cacheUs', 'scaleUs', 'appDrawUs')
        perf['renderLifetime'] = peak
    return perf


def verify_video(report):
    """Run after stop so the final HUD receipt and all audio frames have drained."""
    hud = report['hud']
    if (len(hud) != 4 or not 0 <= hud[1] - hud[0] <= 1000
            or not 14500 <= hud[2] - hud[1] <= 15500
            or not 31500 <= hud[3] - hud[1] <= 33500):
        raise ProbeFault('invalid_hud_timeline')
    samples = {}
    previous = None
    # Ignore the startup sample. A panel can still show the frozen prior session.
    for entry in report['memory']:
        t = round(entry['hostElapsed'])
        if t == 0:
            continue
        runtime, perf = entry['runtime'], entry['perf']
        rtc = perf['conversationVideo']
        now = perf.get('uptimeMs')
        if (t in samples or t not in range(2, 31, 2) or now is None or not hud[1] < now < hud[3]
                or (now >= hud[2]) != (t >= 16) or runtime.get('screenPage') != 'main'
                or runtime.get('audioPlaybackActive') is not (t >= 16) or not rtc['active']):
            raise ProbeFault('unexpected_conversation_phase')
        if (rtc.get('dspOver20msFrames') != 0 or rtc.get('streamUnderruns') != 0
                or 'stallsOver100Ms' not in rtc or 'peakGapMs' not in rtc):
            raise ProbeFault('missing_video_counters_or_audio_deadline')
        current = (now, rtc.get('elapsedMs'), rtc.get('frames'))
        if (None in current or min(current) <= 0 or abs(now - hud[1] - current[1]) > 1500
                or (previous and any(a <= b for a, b in zip(current, previous)))):
            raise ProbeFault('lcd_not_advancing')
        samples[t] = current
        previous = current
    if len(samples) != 15:
        raise ProbeFault('missing_video_samples')
    windows = {}
    for phase, start, end in [('listening', 2, 14), ('speaking', 18, 30)]:
        elapsed = samples[end][0] - samples[start][0]
        frames = samples[end][2] - samples[start][2]
        windows[phase] = dict(elapsedMs=elapsed, lcdFrames=frames, lcdFps=round(frames * 1000 / elapsed, 3))
    return windows


class Evidence:
    def __init__(self, board, session, before, seconds, conversation_video=False):
        self.board, self.session, self.before = board, session, before
        self.sequence = None
        self.capture_id = None
        self.stream_hash = FNV_OFFSET
        self.ready_seen = False
        self.origin = time.monotonic()
        self.lock = threading.RLock()
        self.report = dict(complete=False, durationSeconds=seconds, cloudUsed=False,
                           pcmSaved=False, frames=0, sequenceGaps=0, rawFrames=0,
                           integrityChecked=0, integrityFailures=0,
                           integrityFailureCounts={}, integrityDetails=[],
                           captureStream=dict(beginSeen=False, endSeen=False, firstSeq=None,
                               lastSeq=None, decodedBytes=0, declaredChunks=None, declaredBytes=None,
                               checksumMatches=None, issues={}, verified=False),
                           playChunks=0, audio=[], memory=[], stopped=False,
                           before=before, acousticQualityTested=False,
                           normalPcLoadTested=False,
                           gapDetails=[], receive=dict(bytes=0, lines=0, nonJsonLines=0,
                               malformedJsonLines=0, malformedAudioLines=0,
                               maxReadBytes=0, maxPartialBytes=0, malformedDetails=[]))
        if conversation_video:
            self.report['hud'] = []

    def observe_read(self, count, partial):
        with self.lock:
            r = self.report['receive']
            r['bytes'] += count
            r['maxReadBytes'] = max(r['maxReadBytes'], count)
            r['maxPartialBytes'] = max(r['maxPartialBytes'], partial)

    def observe_line(self, line, error=None):
        # Only structural counts/offsets, never line bytes, strings or payloads.
        with self.lock:
            r = self.report['receive']
            r['lines'] += 1
            if error is None:
                return
            if b'{' not in line:
                r['nonJsonLines'] += 1
                return
            r['malformedJsonLines'] += 1
            audio = line.count(b'"topic":"audio/chunk"')
            r['malformedAudioLines'] += int(audio > 0)
            if len(r['malformedDetails']) < 32:
                r['malformedDetails'].append(dict(
                    elapsedMs=round((time.monotonic()-self.origin)*1000),
                    lineBytes=len(line), audioMarkers=audio,
                    topicMarkers=line.count(b'"topic":'),
                    controlBytes=sum(b < 32 and b not in (9, 13) for b in line),
                    errorOffset=getattr(error, 'pos', getattr(error, 'start', -1)),
                    structure=damaged_structure(line, error)))

    def consume(self, message):
        with self.lock:
            self._consume(message)

    def _current_aec_fault(self, payload):
        # Preparing a new DSP timeline can still report the retired timeline's
        # diagnostic until the capture worker finishes recreating its handles.
        return (payload.get('conversationSessionId') == self.session
                and payload.get('audioAecPreparing') is not True
                and payload.get('aecReason') not in (None, 'none'))

    def _issue(self, code):
        # Only fixed local names. Never expose a session, wire value, PCM or checksum.
        counts = self.report['captureStream']['issues']
        counts[code] = counts.get(code, 0) + 1

    def _capture_packet(self, topic, p):
        """Bind the control session at Begin. End only echoes the capture ID."""
        stream = self.report['captureStream']
        capture = p.get('sessionId')
        current = self.capture_id is not None and capture == self.capture_id
        if p.get('conversationSessionId') != self.session:
            if not current:
                return False  # A retired or unrelated recording.
            if topic != 'audio/end' or 'conversationSessionId' in p:
                self._issue('conversation_mismatch')
                return False
        legacy_chunk = topic == 'audio/chunk' and self.capture_id is None and 'boardDeviceId' not in p
        if not legacy_chunk and p.get('boardDeviceId') != self.board:
            self._issue('board_mismatch')
            return False
        if topic == 'audio/begin':
            if self.capture_id is not None:
                self._issue('duplicate_begin')
            elif not isinstance(capture, str) or not 0 < len(capture) < 64:
                self._issue('capture_id_invalid')
            else:
                self.capture_id = capture
                stream['beginSeen'] = True
            return False
        if self.capture_id is None:
            self._issue('before_begin')
            # Retain legacy per-frame diagnostics when the opening receipt was lost.
            # This cannot satisfy the final end-to-end check.
            return topic == 'audio/chunk'
        if not current:
            self._issue('capture_mismatch')
            return False
        if stream['endSeen']:
            self._issue('duplicate_end' if topic == 'audio/end' else 'frame_after_end')
            return False
        if topic == 'audio/chunk':
            return True
        stream['endSeen'] = True
        if 'reason' in p and p['reason'] not in ('released', 'disabled'):
            self._issue('end_reason')
        for key, output in [('chunks', 'declaredChunks'), ('bytes', 'declaredBytes')]:
            value = p.get(key)
            if type(value) is int and 0 <= value < 2**32:
                stream[output] = value
        checksum = p.get('checksum')
        if not _checksum_format(checksum):
            self._issue('end_checksum_format')
        elif self.stream_hash is not None:
            stream['checksumMatches'] = checksum == f'{self.stream_hash:016x}'
            if not stream['checksumMatches']:
                self._issue('end_checksum_mismatch')
        if stream['declaredChunks'] != self.report['frames']:
            self._issue('end_chunks_mismatch')
        if stream['declaredBytes'] != stream['decodedBytes']:
            self._issue('end_bytes_mismatch')
        if self.sequence is None or stream['declaredChunks'] != self.sequence + 1:
            self._issue('end_sequence_mismatch')
        return False

    def finish_capture(self):
        """Call once, after draining the receiver, even on a failed probe."""
        with self.lock:
            r = self.report
            stream = r['captureStream']
            if not stream['beginSeen']:
                self._issue('missing_begin')
            if not stream['endSeen']:
                self._issue('missing_end')
            stream['verified'] = (stream['checksumMatches'] is True and not stream['issues']
                and not r['integrityFailures'] and not r['sequenceGaps']
                and r['integrityChecked'] == r['frames'] and not r['rawFrames']
                and not r['receive']['malformedAudioLines'] and stream['firstSeq'] == 0)
            return stream['verified']

    def _check_frame(self, p, seq):
        r = self.report
        reason, pcm = _inspect_pcm(p)
        r['integrityChecked'] += 1
        if pcm is None:
            self.stream_hash = None  # A partial digest can never prove the full stream.
        else:
            r['captureStream']['decodedBytes'] += len(pcm)
            if self.stream_hash is not None:
                self.stream_hash = _fnv_update(self.stream_hash, pcm)
        if not reason:
            return
        r['integrityFailures'] += 1
        counts = r['integrityFailureCounts']
        counts[reason] = counts.get(reason, 0) + 1
        if len(r['integrityDetails']) < 32:
            declared, encoded = p.get('bytes'), p.get('data')
            r['integrityDetails'].append(dict(seq=seq, reason=reason,
                elapsedMs=round((time.monotonic()-self.origin)*1000),
                playChunks=r['playChunks'], declaredBytes=declared if type(declared) is int
                and 0 <= declared < 2**32 else None,
                encodedChars=len(encoded) if isinstance(encoded, str) else None,
                decodedBytes=len(pcm) if pcm is not None else None))

    def _consume(self, message):
        if not isinstance(message, dict) or not isinstance(message.get('payload'), dict):
            return
        p, topic = message['payload'], message.get('topic')
        if ('hud' in self.report and topic == 'audio/diagnostic'
                and p.get('event') == 'conversation_state' and p.get('sessionId') == self.session):
            stamp = p.get('uptimeMs')
            if (p.get('ok') is not True or type(stamp) is not int or not 0 <= stamp < 2**63
                    or len(self.report['hud']) >= 4):
                raise ProbeFault('invalid_hud_receipt')
            self.report['hud'].append(stamp)
        if topic in ('audio/begin', 'audio/chunk', 'audio/end'):
            if not self._capture_packet(topic, p):
                return
            if 'hud' in self.report and not self.report['frames']:
                self.report['firstAudioMs'] = round(1000 * (time.monotonic() - self.origin))
            seq = p.get('seq')
            if type(seq) is not int or not 0 <= seq < 2**32:
                self._issue('sequence_invalid')
                raise RuntimeError('Invalid microphone frame sequence')
            if self.sequence is None:
                self.report['captureStream']['firstSeq'] = seq
                if seq:
                    self._issue('first_sequence_nonzero')
            self.report['captureStream']['lastSeq'] = seq
            self.report['frames'] += 1
            self._check_frame(p, seq)
            self.report['rawFrames'] += int(p.get('aec') is not True)
            if self.sequence is not None and seq != self.sequence + 1:
                self.report['sequenceGaps'] += 1
                if len(self.report['gapDetails']) < 32:
                    self.report['gapDetails'].append(dict(previous=self.sequence, current=seq,
                        elapsedMs=round((time.monotonic()-self.origin)*1000),
                        malformedAudioLines=self.report['receive']['malformedAudioLines']))
            self.sequence = seq  # Neither the encoded nor decoded PCM is retained.
        elif topic == 'audio/status':
            if p.get('boardDeviceId') != self.board:
                raise RuntimeError('Unexpected audio device')
            # Cleanup still needs the current device state after history fills.
            self.report['stopped'] = all(p.get(k) is False for k in
                                        ('active', 'conversation', 'playbackActive'))
            # The board emits a small bounded set of status messages per query.
            if len(self.report['audio']) >= 4096:
                raise RuntimeError('Audio status budget exceeded')
            self.report['audio'].append({k: p[k] for k in FIELDS
                                         if type(p.get(k)) in (bool, int, float)})
            if self._current_aec_fault(p):
                raise RuntimeError('AEC fault reported')
            if p.get('active') is True:
                ready = p.get('audioAec') is True and p.get('audioAecPreparing') is False
                if self.ready_seen and not ready:
                    raise RuntimeError('AEC readiness lost after warmup')
                self.ready_seen = self.ready_seen or ready
        elif topic == 'diagnostics/status' and p.get('requestId', '').startswith(self.session + '-query-'):
            value = sanitize(p)
            if (p.get('boardDeviceId') != self.board
                    or any(value[k] != self.before[k] for k in ('bootCount', 'faultResetCount'))
                    or value['runtime'].get('buildId') != self.before['runtime'].get('buildId')):
                raise RuntimeError('Device identity or boot changed during test')
            if len(self.report['memory']) >= 1024:
                raise RuntimeError('Memory status budget exceeded')
            if 'hud' in self.report:
                value.update(perf=video_snapshot(p['runtime']), capture=self.report['frames'],
                             hostElapsed=round(time.monotonic() - self.origin, 3))
            self.report['memory'].append(value)
        elif topic in ('audio/error', 'protocol/error'):
            raise ProbeFault('device_' + topic.replace('/', '_'))
        elif topic == 'protocol/ack' and p.get('ok') is False:
            raise ProbeFault('device_protocol_rejected')
        elif topic == 'audio/diagnostic' and p.get('conversationSessionId') == self.session:
            if self._current_aec_fault(p) or p.get('ok') is False:
                raise ProbeFault('device_audio_diagnostic_failed')

    def verify(self):
        with self.lock:
            self._verify()

    def _verify(self):
        r = self.report
        # A 20-ms capture stream should deliver 50 frames/second. Allow startup
        # time, not a partial run or an absent diagnostic field masquerading as 0.
        if (r['frames'] < (r['durationSeconds'] - 5) * 45
                or r['sequenceGaps'] or r['rawFrames']):
            raise RuntimeError('Capture coverage or continuity failed')
        if r['receive']['malformedAudioLines']:
            raise RuntimeError('Malformed audio JSON line received')
        if r['integrityChecked'] != r['frames'] or r['integrityFailures']:
            raise RuntimeError('Capture integrity incomplete or failed')
        ready_at = next((i for i, s in enumerate(r['audio'])
                         if s.get('active') is True and s.get('audioAec') is True
                         and s.get('audioAecPreparing') is False), None)
        # Preparation before the first ready status is expected, but a later
        # restart/preparation is not silently excluded from acceptance.
        active = [] if ready_at is None else [s for s in r['audio'][ready_at:] if s.get('active') is True]
        if (not active or not any(s.get('dspWindowSamples') == 128 for s in active)
                or any(s.get('audioAec') is not True or s.get('audioAecPreparing') is not False for s in active)):
            raise RuntimeError('AEC coverage incomplete')
        for key in ('streamUnderruns', 'dspOver20msFrames'):
            # stream_begin resets its counter; preparation can legitimately
            # expose the previous stopped stream's count. Never exclude any
            # active playback sample, nor DSP samples during preparation.
            samples = [s for s in active if s.get('playbackActive') is True] if key == 'streamUnderruns' else active
            if not samples:
                raise RuntimeError('Playback coverage incomplete')
            values = [s.get(key) for s in samples]
            if any(type(v) is not int or v != 0 for v in values):
                raise RuntimeError('Audio deadline failure or missing counter')
        if len(r['memory']) < r['durationSeconds'] // 10:
            raise RuntimeError('Memory coverage incomplete')
        for sample in r['memory']:
            for key in ('budgetRejected', 'allocationFailures', 'queueFull'):
                value = sample['protocolMemory'].get(key)
                baseline = self.before['protocolMemory'].get(key)
                if type(value) is not int or type(baseline) is not int or value != baseline:
                    raise RuntimeError('Protocol counter changed or missing')


def _fnv_update(value, pcm):
    for byte in pcm:
        value = ((value ^ byte) * 0x100000001b3) & 0xffffffffffffffff
    return value


def _checksum_format(checksum):
    return isinstance(checksum, str) and re.fullmatch('[0-9a-f]{16}', checksum) is not None


def _inspect_pcm(payload):
    """Decode once. The caller consumes PCM immediately for the session digest."""
    encoded, checksum = payload.get('data'), payload.get('checksum')
    if not isinstance(encoded, str):
        return 'data_type', None
    if len(encoded) != 856:
        return 'encoded_length', None
    try:
        pcm = base64.b64decode(encoded, validate=True)
    except ValueError:
        return 'base64_decode', None
    if len(pcm) != 640:
        return 'pcm_length', pcm
    # Python accepts non-zero padding bits even with validate=True. Match Rust.
    if base64.b64encode(pcm).decode('ascii') != encoded:
        return 'base64_noncanonical', pcm
    if type(payload.get('bytes')) is not int or payload['bytes'] != 640:
        return 'declared_bytes', pcm
    if not _checksum_format(checksum):
        return 'checksum_format', pcm
    if f'{_fnv_update(FNV_OFFSET, pcm):016x}' != checksum:
        return 'checksum_mismatch', pcm
    return None, pcm


def valid_pcm_checksum(payload):
    """Keep the legacy boolean API without returning or retaining PCM."""
    return _inspect_pcm(payload)[0] is None


def damaged_structure(line, error):
    """Bounded shape only: no input letters/digits/base64 or arbitrary errors."""
    offset = getattr(error, 'pos', getattr(error, 'start', 0))
    start = line.find(b'{')
    pos = max(0, start) + max(0, offset)
    # Each alphanumeric and base64 symbol becomes the SAME placeholder. This
    # cannot reconstruct PCM or identifiers even when damaged JSON is unparseable.
    punctuation = b'{}[]:,"\\ \r\t'
    shape = ''.join(chr(c) if c in punctuation else 'x'
                    for c in line[max(0, pos-24):pos+24])
    fields = {key: line.find(('"'+key+'":').encode()) for key in
              ('payload', 'sessionId', 'seq', 'bytes', 'checksum', 'data',
               'aec', 'conversationSessionId', 'vadSpeech')}
    return dict(errorShape=shape, fieldOffsets=fields,
                objectStarts=[m.start() for m in re.finditer(b'{', line)][:8],
                noiseSuppressorInitMarker=b'WebRtcNs_Create:' in line,
                logMarkers=len(re.findall(rb'[IWE] \([0-9]+\)', line)))


def tones():
    result = []
    for chunk in range(20):
        data = bytearray()
        for i in range(1600):
            t = chunk * .1 + i / 16000
            envelope = min(1, (t % 1) / .03, (1 - t % 1) / .03)
            frequency = 440 if t < 1 else 660
            data.extend(struct.pack('<h', int(900 * envelope * math.sin(2 * math.pi * frequency * t))))
        result.append(base64.b64encode(data).decode())
    return result


def read_ready_block(fd, wait=select.select, read=os.read):
    """Read currently available bytes, not a one-byte/FIONREAD polling cycle.

    Readiness wait sleeps only while idle. The nonblocking read returns short
    immediately; it does not wait to fill 8192 bytes or drain a driver queue.
    Same block capacity as the client's default Rust BufReader. No retries of
    received data, filtering, or reconstruction of malformed audio frames.
    """
    try:
        ready, _, _ = wait([fd], [], [], .01)
        if not ready:
            return b''
        data = read(fd, 8192)
        if not data:
            raise OSError('Serial read reached EOF')
        return data
    except (BlockingIOError, InterruptedError):
        return b''


class DuplexReceiver:
    """Drain input independently of blocking serial writes; retain no PCM queue.

    Keep draining after a validation fault so stop replies can still arrive.
    Only one sanitized failure code is retained; exceptions/tracebacks could
    otherwise keep raw microphone messages alive through their stack frames.
    """
    def __init__(self, serial_port, evidence, backend='available'):
        self.serial_port, self.evidence = serial_port, evidence
        self.stop_event = threading.Event()
        self.failure = None
        self.fd = None
        if backend not in ('available', 'block'):
            raise ValueError('Unknown receiver backend')
        if backend == 'block':
            if sys.platform != 'darwin' or not hasattr(serial_port, 'fileno'):
                raise RuntimeError('Block comparison requires macOS serial fd')
            import fcntl
            fd = serial_port.fileno()
            if not fcntl.fcntl(fd, fcntl.F_GETFL) & os.O_NONBLOCK:
                raise RuntimeError('Receiver requires nonblocking descriptor')
            self.fd = fd
        evidence.report['readBackend'] = 'macos-ready-block-read' if self.fd is not None else 'pyserial-available-read'
        self.thread = threading.Thread(target=self._run, name='duplex-diagnostics-rx', daemon=True)

    def start(self):
        self.thread.start()

    def check(self):
        if self.failure:
            raise RuntimeError('Receiver failed: ' + self.failure)

    def close(self):
        self.stop_event.set()
        self.thread.join(timeout=2)
        if self.thread.is_alive():
            raise RuntimeError('Receiver did not stop')

    def _run(self):
        buf = b''
        while not self.stop_event.is_set():
            try:
                chunk = (read_ready_block(self.fd) if self.fd is not None else
                         self.serial_port.read(max(1, min(self.serial_port.in_waiting, 65536))))
                buf += chunk
                self.evidence.observe_read(len(chunk), len(buf))
                chunk = b''
                if len(buf) > 131072:
                    buf = b''
                    raise RuntimeError('Receive buffer budget exceeded')
                while b'\n' in buf:
                    line, buf = buf.split(b'\n', 1)
                    try:
                        message = json.loads(line[line.index(b'{'):])
                    except ValueError as exc:
                        self.evidence.observe_line(line, exc)
                        line = b''
                        continue
                    self.evidence.observe_line(line)
                    try:
                        self.evidence.consume(message)
                    except Exception as exc:
                        if self.failure is None:
                            self.failure = str(exc) if isinstance(exc, ProbeFault) else type(exc).__name__
                    finally:
                        # Deliberately do not retain the last decoded mic frame.
                        message = None
                        line = b''
            except Exception as exc:
                if self.failure is None:
                    self.failure = type(exc).__name__
                self.stop_event.wait(.01)


def run(opts):
    video = getattr(opts, 'conversation_video', False)
    report = dict(complete=False, cloudUsed=False, pcmSaved=False, stopped=False)
    link, started, evidence, receiver, origin = None, False, None, None, None
    session = 'duplex-probe-' + uuid.uuid4().hex
    play_session = session + '-play'

    try:
        if getattr(opts, 'rust_transport_library', None):
            from rust_serial_probe import RustLink
            link = RustLink(opts.port, opts.rust_transport_library)
        else:
            link = Link(opts.port)
        before = link.request('diagnostics/query', {}, 'diagnostics/status')
        if (before.get('boardDeviceId') != opts.board
                or before.get('runtime', {}).get('firmware') != opts.version
                or before['runtime'].get('audioPlaybackActive') is not False
                or before['runtime'].get('screenPage') != 'main'):
            raise RuntimeError('Unexpected device/version or device not idle')
        if video and (before['runtime'].get('approvalActive')
                      or video_snapshot(before['runtime'])['conversationVideo']['active']):
            raise RuntimeError('Approval or conversation already active')
        evidence = Evidence(opts.board, session, sanitize(before), opts.seconds, video)
        report = evidence.report
        report['writeBackend'] = getattr(link, 'write_backend',
            'macos-nonblocking-known-progress' if getattr(link, 'known_progress', False) else 'pyserial-timed')
        link.s.timeout = .01
        receiver = DuplexReceiver(link.s, evidence, getattr(opts, 'reader_backend', 'available'))
        if getattr(opts, 'rust_transport_library', None):
            report['readBackend'] = 'rust-production-port-python-framing'
        receiver.start()
        link.send('audio/query', {})
        deadline = time.monotonic() + 4
        while not report['audio'] and time.monotonic() < deadline:
            receiver.check()
            time.sleep(.005)
        if not report['stopped']:
            raise RuntimeError('Existing capture/playback or unknown state; not starting')
        pattern = tones()
        started = True  # Always stop even if the start reply is lost.
        report['stopped'] = False
        if video:
            link.send('ui/conversation', dict(sessionId=session, state='preparing', name='本地测试', text=''))
        link.send('audio/conversation', dict(enabled=True, halfDuplex=False, sessionId=session))
        origin = time.monotonic()
        if video:
            evidence.origin = origin
            link.send('ui/conversation', dict(sessionId=session, state='listening', name='本地测试', text='我在听'))
        next_status = next_diag = next_progress = origin
        next_play = None
        while time.monotonic() - origin < opts.seconds:
            receiver.check()
            now = time.monotonic()
            if now >= next_status:
                link.send('audio/query', {})
                if video:
                    link.send('system/heartbeat', {})
                next_status = now + 2
            if now >= next_diag:
                link.send('diagnostics/query', dict(requestId=session + '-query-' + uuid.uuid4().hex))
                next_diag = now + (2 if video else 5)
            if next_play is None and now - origin >= (15 if video else 5):
                if not any(s.get('active') and s.get('audioAec')
                           and not s.get('audioAecPreparing') for s in report['audio']):
                    raise RuntimeError('AEC capture did not become ready')
                if video:
                    link.send('ui/conversation', dict(sessionId=session, state='speaking', name='本地测试',
                                                       text='这是本地实时对话画面和声音同步测试。'))
                link.send('audio/play_begin', dict(sessionId=play_session))
                next_play = now - .2
            if next_play is not None and now >= next_play:
                seq = report['playChunks']
                link.send('audio/play_chunk', dict(sessionId=play_session, seq=seq,
                          bytes=3200, data=pattern[seq % len(pattern)]))
                report['playChunks'] += 1
                next_play += .1
            receiver.check()
            time.sleep(.001)
            if now >= next_progress:
                print(json.dumps(dict(elapsedSeconds=round(now-origin),
                      frames=report['frames'], sequenceGaps=report['sequenceGaps'],
                      rawFrames=report['rawFrames'], playChunks=report['playChunks'])), flush=True)
                next_progress = now + 30
        report['elapsedSeconds'] = time.monotonic() - origin
        receiver.check()
        evidence.verify()
        report['complete'] = True
    except BaseException as exc:
        report['failureType'] = type(exc).__name__
        if origin is not None:
            report['elapsedSeconds'] = time.monotonic() - origin
        if link and hasattr(link, 'write_stats'):
            report['lastWrite'] = dict(link.write_stats)
        raise
    finally:
        try:
            if link and started:
                report['stopped'] = False
                if report.get('failureType') and hasattr(link, 'resync_before_stop'):
                    try:
                        link.resync_before_stop()
                    except Exception:
                        report['stopResyncFailure'] = True
                # Independently attempt both stop commands if one write fails.
                cleanup = [
                    ('audio/play_flush', dict(sessionId=play_session)),
                    ('audio/conversation', dict(enabled=False, sessionId=session)),
                ]
                if video:
                    cleanup.append(('ui/conversation', dict(sessionId=session, state='ended', name='', text='')))
                for topic, payload in cleanup + [('audio/query', {})]:
                    try:
                        link.send(topic, payload)
                    except Exception:
                        report['stopWriteFailure'] = True
                deadline = time.monotonic() + 5
                while time.monotonic() < deadline:
                    capture = report['captureStream']
                    audio_done = not capture['beginSeen'] or capture['endSeen']
                    if report['stopped'] and audio_done and (not video or not report['complete'] or len(report['hud']) == 4):
                        break
                    time.sleep(.01)  # Reader keeps draining even after faults.
        finally:
            if receiver:
                try:
                    receiver.close()
                except Exception:
                    report['receiverStopFailure'] = True
                    report['complete'] = False
                if receiver.failure:
                    report['receiverFailure'] = receiver.failure
                    report['complete'] = False
            if link:
                if hasattr(link, 'write_totals'):
                    report['hostWrite'] = dict(link.write_totals)
            if started and not report['stopped']:
                report['complete'] = False
            if started and not evidence.finish_capture():
                report['captureFailure'] = 'stream_integrity_failed'
                report['complete'] = False
            if report['complete']:
                try:
                    # Include any audio frames still in flight during cleanup.
                    evidence.verify()
                    if report.get('stopWriteFailure'):
                        raise ProbeFault('video_stop_write_failed' if video else 'audio_stop_write_failed')
                    if video:
                        report['videoWindows'] = verify_video(report)
                except RuntimeError as exc:
                    report['videoFailure' if video else 'captureFailure'] = str(exc) if isinstance(exc, ProbeFault) else 'late_audio_fault'
                    report['complete'] = False
            # Preserve sanitized evidence before a potentially blocked driver
            # close. The main report is only written after release succeeds.
            checkpoint = opts.output.with_suffix('.preclose.json')
            with checkpoint.open('x') as file:
                json.dump(dict(report, portReleased=False), file, indent=2, allow_nan=False)
                file.write('\n')
            if link:
                link.s.close()
            report['portReleased'] = True
            with opts.output.open('x') as file:
                json.dump(report, file, indent=2, allow_nan=False)
                file.write('\n')
    if report.get('captureFailure'):
        raise ProbeFault(report['captureFailure'])
    if report.get('videoFailure'):
        raise ProbeFault(report['videoFailure'])
    if not report['complete']:
        raise RuntimeError('Stop not confirmed; inspect device before continuing')
    print('Duplex test complete; stop confirmed and port released', flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--port', required=True)
    parser.add_argument('--board', required=True)
    parser.add_argument('--version', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--seconds', type=int, help='Default 120 s, fixed at 32 s with --conversation-video')
    parser.add_argument('--conversation-video', action='store_true',
                        help='Require RTC diagnostics and verify HUD transitions and confirmed LCD frames')
    parser.add_argument('--reader-backend', choices=('available', 'block'), default='available',
                        help='Explicit comparison only; block reading has NOT fixed WCH frame damage')
    parser.add_argument('--allow-audio', action='store_true')
    parser.add_argument('--rust-transport-library', type=Path,
                        help='Opt-in in-tree serial-probe dylib; not the complete PC UI/service stack')
    opts = parser.parse_args()
    if opts.seconds is None:
        opts.seconds = 32 if opts.conversation_video else 120
    if opts.conversation_video and opts.seconds != 32:
        parser.error('--conversation-video requires exactly 32 seconds')
    if opts.rust_transport_library and (sys.platform != 'darwin'
            or opts.reader_backend != 'available' or not opts.rust_transport_library.is_file()):
        parser.error('Rust comparison requires macOS, existing library and available reader')
    if not opts.allow_audio or not 30 <= opts.seconds <= 1800:
        parser.error('Explicit audio consent flag and 30..1800 seconds required')
    if opts.output.exists() or opts.output.with_suffix('.preclose.json').exists() or not opts.output.parent.is_dir():
        parser.error('Use a new report in an existing directory')
    busy = subprocess.run(['lsof', opts.port], capture_output=True, text=True)
    if busy.returncode != 1 or busy.stderr.strip():
        parser.error('Port occupied or check failed')
    run(opts)


if __name__ == '__main__':
    main()
