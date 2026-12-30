//! Reliable USB button recordings. One receiver lives for one admitted USB
//! connection. RTC, component capture and legacy JSON audio do not use this path.
//! Only contiguous, checksum-verified PCM reaches the existing audio relay.

use super::SerialMessage;
use crate::usb_audio::{fnv1a64_update, FNV1A64_OFFSET};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

pub(super) const PREFIX: &[u8] = b"!P2:";
const ESCAPED: [u8; 6] = [0, 10, 13, b'{', b'[', b'~'];
const PCM_BYTES: usize = 640; // 20 ms, 16 kHz mono s16le
const HEADER: usize = 8 + 4;
const BODY: usize = HEADER + PCM_BYTES;
const PACKET: usize = BODY + 8;
const MAX_FRAMES: u32 = 30 * 50;
const WINDOW: u32 = 256;
const RETRY_INTERVAL: Duration = Duration::from_millis(80);
const END_IDLE: Duration = Duration::from_millis(180);
// Leave room for scheduling jitter before the device's 3 s post-capture expiry.
const STALLED: Duration = Duration::from_millis(1600);
const DEADLINE: Duration = Duration::from_secs(33);

/// Decode only canonical escape pairs. Never turn a malformed line into a
/// sequence hint: a later intact frame or End proves the actual gap.
fn decode(line: &[u8]) -> Option<[u8; PACKET]> {
    let data = line.strip_prefix(PREFIX)?;
    if !(PACKET..=PACKET * 2).contains(&data.len()) {
        return None;
    }
    let mut src = data.iter().copied();
    let mut packet = [0; PACKET];
    for b in &mut packet {
        *b = match src.next()? {
            b'~' => *ESCAPED.get(usize::from(src.next()?.checked_sub(1)?))?,
            raw if ESCAPED.contains(&raw) => return None,
            raw => raw,
        };
    }
    if src.next().is_some()
        || fnv1a64_update(FNV1A64_OFFSET, &packet[..BODY]).to_le_bytes() != packet[BODY..]
    {
        return None;
    }
    Some(packet)
}

fn stream_id(payload: &Value) -> Option<u64> {
    let text = payload["pttStream"].as_str()?;
    if text.len() != 16
        || !text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    u64::from_str_radix(text, 16).ok().filter(|n| *n != 0)
}

#[derive(Default)]
pub(super) struct Receiver {
    active: Option<Capture>,
    retired: VecDeque<u64>,
    report: Option<Value>,
}

#[derive(Default)]
struct Stats {
    missing: u32,
    recovered: u32,
    rejected: u32,
    duplicates: u32,
    peak_buffered: usize,
    retries: u32,
    end_retries: u32,
}

struct Capture {
    stream: u64,
    session: String,
    board: String,
    next: u32,
    high: u32, // Exclusive upper bound proved by a valid frame or End.
    checksum: u64,
    pending: BTreeMap<u32, Box<[u8; PCM_BYTES]>>,
    end: Option<SerialMessage>,
    bad_end: Option<&'static str>,
    started: Instant,
    progress: Instant,
    retried: Option<Instant>,
    stats: Stats,
}

impl Capture {
    fn begin(payload: &Value, now: Instant) -> Option<Self> {
        let stream = stream_id(payload)?;
        let board = payload["boardDeviceId"].as_str()?;
        let session = payload["sessionId"].as_str()?;
        if payload["pttBinary"] != 1
            || !payload["voiceFeedbackToken"]
                .as_u64()
                .is_some_and(|n| (1..=u32::MAX as u64).contains(&n))
            || payload["captureOwner"] != ""
            || payload["conversation"] != false
            || payload["conversationSessionId"] != ""
            || payload["transport"] != "usb-jsonl-pcm-v1"
            || payload["format"] != "pcm_s16le"
            || payload["sampleRate"] != 16000
            || payload["bitsPerSample"] != 16
            || payload["channels"] != 1
            || payload["frameMs"] != 20
            || board.is_empty()
            || board.len() > 128
            || session.is_empty()
            || session.len() > 128
        {
            return None;
        }
        Some(Self {
            stream,
            session: session.into(),
            board: board.into(),
            next: 0,
            high: 0,
            checksum: FNV1A64_OFFSET,
            pending: BTreeMap::new(),
            end: None,
            bad_end: None,
            started: now,
            progress: now,
            retried: None,
            stats: Stats::default(),
        })
    }

    fn matches(&self, payload: &Value) -> bool {
        payload["sessionId"] == self.session && payload["boardDeviceId"] == self.board
    }

    /// This is the existing in-process relay contract. The serial wire never
    /// carries the Base64 representation in binary mode.
    fn emit(&mut self, pcm: &[u8], now: Instant) -> SerialMessage {
        let payload = json!({
            "sessionId": self.session, "boardDeviceId": self.board,
            "seq": self.next, "bytes": PCM_BYTES,
            "checksum": format!("{:016x}", fnv1a64_update(FNV1A64_OFFSET, pcm)),
            "data": STANDARD.encode(pcm), "aec": false, "conversationSessionId": "",
        });
        self.checksum = fnv1a64_update(self.checksum, pcm);
        self.next += 1;
        self.progress = now;
        SerialMessage {
            topic: "audio/chunk".into(),
            payload,
        }
    }

    fn retry(&mut self, now: Instant) -> Option<Value> {
        if self
            .retried
            .is_some_and(|t| now.saturating_duration_since(t) < RETRY_INTERVAL)
        {
            return None;
        }
        let (seq, count) = if self.next < self.high {
            let stop = self.pending.keys().next().copied().unwrap_or(self.high);
            (self.next, (stop - self.next).min(8))
        } else if self.bad_end.is_some() || now.saturating_duration_since(self.progress) >= END_IDLE
        {
            // The last frame and End can both disappear. Ask for the receipt
            // first, then use its count to identify any missing tail.
            self.stats.end_retries += 1;
            (0, 0)
        } else {
            return None;
        };
        self.retried = Some(now);
        self.stats.retries += 1;
        Some(json!({
            "boardDeviceId": self.board, "pttStream": format!("{:016x}", self.stream),
            "seq": seq, "count": count, "end": count == 0,
        }))
    }

    fn report(&self, now: Instant, reason: &'static str) -> Value {
        let mut report = json!({
            "stage":"usb_ptt_recovery", "reason":reason, "ok":reason == "ok",
            "elapsedMs":now.saturating_duration_since(self.started).as_millis() as u64,
            "frames":self.next, "bytes":self.next as usize * PCM_BYTES,
            "rejectedFrames":self.stats.rejected, "retries":self.stats.retries,
            "missingFrames":self.stats.missing, "recoveredFrames":self.stats.recovered,
            "duplicates":self.stats.duplicates, "endRetries":self.stats.end_retries,
            "maxBufferedFrames":self.stats.peak_buffered,
        });
        if let Some(end) = &self.end {
            for key in [
                "pttSendErrors",
                "pttRetries",
                "pttRetryMisses",
                "pttEndRetries",
                "pttTxLines",
                "pttTxShortWrites",
                "pttTxFailures",
            ] {
                if let Some(n) = end.payload[key].as_u64() {
                    report[key] = n.into();
                }
            }
        }
        report
    }
}

impl Receiver {
    pub(super) fn active(&self) -> bool {
        self.active.is_some()
    }

    pub(super) fn take_report(&mut self) -> Option<Value> {
        self.report.take()
    }

    fn retire(&mut self, now: Instant, reason: &'static str) -> Capture {
        let capture = self.active.take().expect("active USB PTT recording");
        self.retired.push_front(capture.stream);
        self.retired.truncate(8);
        self.report = Some(capture.report(now, reason));
        capture
    }

    fn failure(&mut self, now: Instant, reason: &'static str) -> SerialMessage {
        let capture = self.retire(now, reason);
        SerialMessage {
            topic: "audio/error".into(),
            payload: json!({
                "sessionId": capture.session, "boardDeviceId": capture.board,
                "code":"ptt_transport",
                "error":format!("USB PTT transport interrupted: {reason}"),
            }),
        }
    }

    /// Delay End until every missing middle or tail frame has been replayed.
    /// The relay independently verifies these counts and the original hash.
    fn completion(&mut self, now: Instant) -> Option<SerialMessage> {
        let capture = self.active.as_mut()?;
        let end = capture.end.as_ref()?;
        if capture.next != capture.high {
            return None;
        }
        if end.payload["checksum"] != format!("{:016x}", capture.checksum) {
            capture.bad_end = Some("stream_checksum");
            capture.end = None;
            return None;
        }
        self.retire(now, "ok").end
    }

    pub(super) fn observe(&mut self, msg: SerialMessage, now: Instant) -> Vec<SerialMessage> {
        let p = &msg.payload;
        let tagged = p.get("pttStream").is_some() || p.get("pttBinary").is_some();
        if msg.topic == "audio/begin" {
            let new = if tagged {
                let Some(new) = Capture::begin(p, now) else {
                    return vec![];
                };
                if self.retired.contains(&new.stream)
                    || self.active.as_ref().is_some_and(|c| c.stream == new.stream)
                {
                    return vec![];
                }
                Some(new)
            } else {
                None
            };
            if self.active.as_ref().is_some_and(|c| c.matches(p)) {
                return vec![];
            }
            // A new physical press invalidates the previous firmware cache.
            // Retire a stalled capture before admitting any new kind of Begin.
            let mut result = Vec::new();
            if self.active.is_some() {
                result.push(self.failure(now, "superseded"));
            }
            self.active = new;
            result.push(msg);
            return result;
        }
        if !matches!(
            msg.topic.as_str(),
            "audio/chunk" | "audio/end" | "audio/error"
        ) {
            return vec![msg];
        }
        let Some(capture) = self.active.as_mut() else {
            return if tagged { vec![] } else { vec![msg] };
        };
        // Firmware's send_audio_error carries sessionId but no board or stream.
        // Only that terminal event may omit board identity during binary PTT.
        // Never pass through an untagged JSON chunk/end to the same relay.
        let local_error = !tagged
            && msg.topic == "audio/error"
            && p.get("boardDeviceId").is_none()
            && p["sessionId"] == capture.session;
        if (!local_error && !capture.matches(p)) || (tagged && stream_id(p) != Some(capture.stream))
        {
            return vec![];
        }
        if msg.topic == "audio/error" {
            self.retire(
                now,
                if p["code"] == "ptt_cancelled" {
                    "cancelled"
                } else {
                    "device_error"
                },
            );
            return vec![msg];
        }
        // Never mix JSON chunks, or accept an untagged End, for this capture.
        if msg.topic != "audio/end" || !tagged || capture.end.is_some() {
            return vec![];
        }
        // A page change cancels the hold. A protected, scoped cancellation
        // retires the stream immediately, even with a hole awaiting replay.
        // Never publish a successful End or ask for further samples.
        if p["reason"] == "cancelled" {
            let capture = self.retire(now, "cancelled");
            return vec![SerialMessage {
                topic: "audio/error".into(),
                payload: json!({"sessionId":capture.session,"boardDeviceId":capture.board,
                    "code":"ptt_cancelled","error":"录音已取消，原草稿已保留。"}),
            }];
        }
        let chunks = p["chunks"].as_u64().filter(|&n| n <= MAX_FRAMES as u64);
        let Some(total) = chunks.map(|n| n as u32).filter(|&n| {
            n >= capture.high && p["bytes"].as_u64() == Some(n as u64 * PCM_BYTES as u64)
        }) else {
            capture.bad_end = Some("invalid_end");
            return vec![];
        };
        if !matches!(p["reason"].as_str(), Some("released" | "timeout")) {
            return vec![self.failure(now, "device_error")];
        }
        capture.stats.missing += total - capture.high;
        capture.high = total;
        capture.end = Some(msg);
        self.completion(now).into_iter().collect()
    }

    pub(super) fn binary(&mut self, line: &[u8], now: Instant) -> Vec<SerialMessage> {
        let Some(capture) = &mut self.active else {
            return vec![];
        };
        let Some(packet) = decode(line) else {
            capture.stats.rejected += 1;
            return vec![];
        };
        if packet[..8] != capture.stream.to_le_bytes() {
            return vec![];
        }
        let seq = u32::from_le_bytes(packet[8..HEADER].try_into().unwrap());
        if seq >= MAX_FRAMES || seq.saturating_sub(capture.next) >= WINDOW {
            return vec![self.failure(now, "frame_limit")];
        }
        if seq < capture.next || capture.pending.contains_key(&seq) {
            capture.stats.duplicates += 1;
            return vec![];
        }
        if seq < capture.high {
            capture.stats.recovered += 1;
        } else {
            if capture.end.is_some() {
                return vec![self.failure(now, "invalid_end")];
            }
            capture.stats.missing += seq - capture.high;
            capture.high = seq + 1;
        }
        if seq != capture.next {
            capture
                .pending
                .insert(seq, Box::new(packet[HEADER..BODY].try_into().unwrap()));
            capture.stats.peak_buffered = capture.stats.peak_buffered.max(capture.pending.len());
            return vec![];
        }
        let mut result = vec![capture.emit(&packet[HEADER..BODY], now)];
        while let Some(pcm) = capture.pending.remove(&capture.next) {
            result.push(capture.emit(pcm.as_slice(), now));
        }
        result.extend(self.completion(now));
        result
    }

    pub(super) fn poll(&mut self, now: Instant) -> (Vec<SerialMessage>, Option<Value>) {
        let Some(capture) = &mut self.active else {
            return (vec![], None);
        };
        let failure = if now.saturating_duration_since(capture.started) >= DEADLINE {
            "recording_limit"
        } else if now.saturating_duration_since(capture.progress) >= STALLED {
            if capture.next < capture.high {
                "missing_frames"
            } else {
                capture.bad_end.unwrap_or("missing_end")
            }
        } else {
            return (vec![], capture.retry(now));
        };
        (vec![self.failure(now, failure)], None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb_audio::UsbAudioRelay;

    const STREAM: u64 = 0xff007e5b7b0d0a11;
    const BOARD: &str = "p4-test";
    const BOOT: &str = "0123456789abcdef";

    fn begin(id: u64) -> SerialMessage {
        SerialMessage {
            topic: "audio/begin".into(),
            payload: json!({
                "sessionId": format!("ptt-{id}"), "boardDeviceId":BOARD,
                "pttStream":format!("{id:016x}"), "pttBinary":1, "voiceFeedbackToken":9,
                "captureOwner":"", "conversation":false, "conversationSessionId":"",
                "transport":"usb-jsonl-pcm-v1", "format":"pcm_s16le", "sampleRate":16000,
                "bitsPerSample":16, "channels":1, "frameMs":20
            }),
        }
    }

    fn samples(seq: u32) -> [u8; PCM_BYTES] {
        std::array::from_fn(|i| (seq.wrapping_mul(37) + i as u32) as u8)
    }

    fn end(id: u64, frames: u32) -> SerialMessage {
        let checksum = (0..frames).fold(FNV1A64_OFFSET, |hash, seq| {
            fnv1a64_update(hash, &samples(seq))
        });
        SerialMessage {
            topic: "audio/end".into(),
            payload: json!({
                "sessionId":format!("ptt-{id}"), "boardDeviceId":BOARD,
                "pttStream":format!("{id:016x}"), "chunks":frames, "bytes":frames as usize * PCM_BYTES,
                "durationMs":frames * 20, "checksum":format!("{checksum:016x}"),
                "reason":if frames==MAX_FRAMES {"timeout"} else {"released"}
            }),
        }
    }

    fn line(id: u64, seq: u32) -> Vec<u8> {
        let mut raw = id.to_le_bytes().to_vec();
        raw.extend(seq.to_le_bytes());
        raw.extend(samples(seq));
        raw.extend(fnv1a64_update(FNV1A64_OFFSET, &raw).to_le_bytes());
        let mut wire = b"!P2:".to_vec();
        for b in raw {
            match b {
                0 => wire.extend([126, 1]),
                10 => wire.extend([126, 2]),
                13 => wire.extend([126, 3]),
                123 => wire.extend([126, 4]),
                91 => wire.extend([126, 5]),
                126 => wire.extend([126, 6]),
                b => wire.push(b),
            }
        }
        wire
    }

    #[test]
    fn wire_requires_exact_escape_length_and_frame_hash() {
        let original = line(STREAM, 18);
        assert!(!original.iter().any(|&b| [0, 10, 13, 123, 91].contains(&b)));
        assert_eq!(decode(&original).unwrap()[HEADER..BODY], samples(18));
        for i in 0..original.len() {
            let mut bad = original.clone();
            bad.remove(i);
            assert!(decode(&bad).is_none(), "missing byte at {i}");
            bad = original.clone();
            bad[i] ^= 1;
            assert!(decode(&bad).is_none(), "corrupt byte at {i}");
        }
        let mut bad = original.clone();
        bad.push(b'X');
        assert!(decode(&bad).is_none());
        let at = original.iter().position(|b| *b == b'~').unwrap();
        for value in [0, 7, 255] {
            let mut bad = original.clone();
            bad[at + 1] = value;
            assert!(decode(&bad).is_none());
        }
        // Even a semantically valid packet must not contain a raw delimiter.
        let mut raw_lf = original.clone();
        raw_lf.splice(at..at + 2, [10]);
        assert!(decode(&raw_lf).is_none());
    }

    fn relay(relay: &mut UsbAudioRelay, messages: Vec<SerialMessage>, delivered: &mut u32) {
        for msg in messages {
            let status = relay.handle_scoped(&msg.topic, &msg.payload, BOARD, "1", BOOT);
            assert!(status.as_ref().is_none_or(|e| e["ok"] == true));
            if msg.topic == "audio/chunk" {
                let checked = relay.take_validated_chunk().unwrap();
                assert_eq!(checked.sequence, u64::from(*delivered));
                assert_eq!(checked.pcm, samples(*delivered));
                *delivered += 1;
            }
        }
    }

    #[test]
    fn thirty_seconds_with_six_usb_blocks_lost_at_seq_18_replays_exact_pcm_once() {
        let mut rx = Receiver::default();
        let mut dst = UsbAudioRelay::default();
        dst.configure_scoped(true, 50001, false, BOARD, "1", BOOT);
        let mut n = 0;
        let t = Instant::now();
        relay(&mut dst, rx.observe(begin(STREAM), t), &mut n);
        assert!(rx.active());
        for seq in 0..MAX_FRAMES {
            let now = t + Duration::from_millis(u64::from(seq) * 20);
            let mut packet = line(STREAM, seq);
            if seq == 18 {
                // A 384-byte deletion exceeds the old frame's repair capacity.
                packet.drain(100..484);
            }
            relay(&mut dst, rx.binary(&packet, now), &mut n);
            let (events, request) = rx.poll(now);
            assert!(events.is_empty());
            if seq == 19 {
                assert_eq!(n, 18);
                assert_eq!(
                    request.unwrap(),
                    json!({"seq":18,"count":1,"end":false,
                    "boardDeviceId":BOARD,"pttStream":format!("{STREAM:016x}")})
                );
                assert!(rx.binary(&packet, now).is_empty());
                assert!(rx.poll(now).1.is_none());
                relay(&mut dst, rx.binary(&line(STREAM, 18), now), &mut n);
                assert_eq!(n, 20);
                assert!(rx.binary(&line(STREAM, 18), now).is_empty());
            } else {
                assert!(request.is_none());
            }
        }
        assert!(dst.take_completed().is_none());
        let now = t + Duration::from_secs(30);
        relay(&mut dst, rx.observe(end(STREAM, MAX_FRAMES), now), &mut n);
        assert_eq!(n, 1500);
        assert_eq!(dst.take_completed().unwrap().total_bytes, 960000);
        assert!(!rx.active());
        let report = rx.take_report().unwrap();
        assert_eq!(report["ok"], true);
        assert_eq!(report["missingFrames"], 1);
        assert_eq!(report["recoveredFrames"], 1);
        assert_eq!(report["rejectedFrames"], 1);
        assert_eq!(report["duplicates"], 2);
        assert_eq!(report["maxBufferedFrames"], 1);
        assert!(rx.take_report().is_none());
    }

    #[test]
    fn lost_end_and_last_frames_are_recovered_with_bounded_repeat_requests() {
        let mut rx = Receiver::default();
        let start = Instant::now();
        assert_eq!(rx.observe(begin(STREAM), start).len(), 1);
        rx.binary(&line(STREAM, 0), start);
        assert!(rx
            .poll(start + END_IDLE - Duration::from_millis(1))
            .1
            .is_none());
        let t = start + END_IDLE;
        let request = rx.poll(t).1.unwrap();
        assert_eq!(request["end"], true);
        assert_eq!(request["count"], 0);
        let t = t + RETRY_INTERVAL;
        assert_eq!(rx.poll(t).1.unwrap()["end"], true);
        let mut receipt = end(STREAM, 11);
        receipt.payload["pttRetries"] = json!(8);
        receipt.payload["unknown"] = json!("not logged");
        assert!(rx.observe(receipt.clone(), t).is_empty());
        assert!(rx.observe(receipt, t).is_empty());
        assert!(rx.poll(t).1.is_none());
        let t = t + RETRY_INTERVAL;
        let request = rx.poll(t).1.unwrap();
        assert_eq!(request["seq"], 1);
        assert_eq!(request["count"], 8);
        assert_eq!(request["end"], false);
        for seq in (2..9).rev() {
            assert!(rx.binary(&line(STREAM, seq), t).is_empty());
        }
        assert_eq!(rx.binary(&line(STREAM, 1), t).len(), 8);
        let t = t + RETRY_INTERVAL;
        let request = rx.poll(t).1.unwrap();
        assert_eq!(request["seq"], 9);
        assert_eq!(request["count"], 2);
        assert_eq!(rx.binary(&line(STREAM, 9), t).len(), 1);
        let output = rx.binary(&line(STREAM, 10), t);
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].topic, "audio/chunk");
        assert_eq!(output[1].topic, "audio/end");
        assert!(rx.observe(end(STREAM, 11), t).is_empty());
        assert!(rx.observe(begin(STREAM), t).is_empty());
        assert!(rx.poll(t + STALLED).0.is_empty());
        let report = rx.take_report().unwrap();
        assert_eq!(report["pttRetries"], 8);
        assert_eq!(report["recoveredFrames"], 10);
        assert_eq!(report["endRetries"], 2);
        for secret in ["not logged", BOARD, "sessionId", "pttStream", "data"] {
            assert!(!report.to_string().contains(secret));
        }
    }

    #[test]
    fn stalled_missing_or_corrupt_audio_fails_once_and_cannot_finalize() {
        for reason in [
            "missing_end",
            "missing_frames",
            "stream_checksum",
            "invalid_end",
        ] {
            let mut rx = Receiver::default();
            let mut dst = UsbAudioRelay::default();
            dst.configure_scoped(true, 50001, false, BOARD, "1", BOOT);
            let mut n = 0;
            let t = Instant::now();
            relay(&mut dst, rx.observe(begin(STREAM), t), &mut n);
            relay(&mut dst, rx.binary(&line(STREAM, 0), t), &mut n);
            if reason != "missing_end" {
                let mut end = end(STREAM, if reason == "missing_frames" { 2 } else { 1 });
                if reason == "stream_checksum" {
                    end.payload["checksum"] = json!("0000000000000000");
                }
                if reason == "invalid_end" {
                    end.payload["bytes"] = json!(0);
                }
                assert!(rx.observe(end, t).is_empty());
            }
            assert!(rx.poll(t + END_IDLE).1.is_some());
            let (failed, request) = rx.poll(t + STALLED);
            assert!(request.is_none());
            assert_eq!(failed.len(), 1);
            assert_eq!(failed[0].topic, "audio/error");
            let event = dst
                .handle_scoped(&failed[0].topic, &failed[0].payload, BOARD, "1", BOOT)
                .unwrap();
            assert_eq!(event["ok"], false);
            assert_eq!(event["code"], "ptt_transport");
            assert!(dst.take_completed().is_none());
            assert_eq!(rx.take_report().unwrap()["reason"], reason);
            assert!(rx.poll(t + STALLED).0.is_empty());
            assert!(rx.observe(end(STREAM, 1), t + STALLED).is_empty());
        }
    }

    #[test]
    fn changing_page_cancels_incomplete_stream_without_repair_or_asr_final() {
        for binary in [true, false] {
            let mut rx = Receiver::default();
            let mut dst = UsbAudioRelay::default();
            dst.configure_scoped(true, 50001, false, BOARD, "1", BOOT);
            let t = Instant::now();
            let mut delivered = 0;
            relay(&mut dst, rx.observe(begin(STREAM), t), &mut delivered);
            relay(&mut dst, rx.binary(&line(STREAM, 0), t), &mut delivered);
            assert!(rx.binary(&line(STREAM, 2), t).is_empty());
            let mut cancel = end(STREAM, 3);
            cancel.payload["reason"] = json!("cancelled");
            if !binary {
                cancel.topic = "audio/error".into();
                cancel.payload =
                    json!({"sessionId":format!("ptt-{STREAM}"),"code":"ptt_cancelled"});
            }
            let result = rx.observe(cancel, t);
            assert_eq!(result.len(), 1);
            assert_eq!(result[0].topic, "audio/error");
            let event = dst
                .handle_scoped("audio/error", &result[0].payload, BOARD, "1", BOOT)
                .unwrap();
            assert_eq!(event["code"], "ptt_cancelled");
            assert_eq!(event["phase"], "cancelled");
            assert!(dst.take_completed().is_none());
            assert_eq!(rx.take_report().unwrap()["reason"], "cancelled");
            assert!(!rx.active());
            assert!(rx.binary(&line(STREAM, 1), t).is_empty());
            assert!(rx.observe(end(STREAM, 3), t).is_empty());
            assert!(rx.poll(t + STALLED).1.is_none());
        }
    }

    #[test]
    fn firmware_error_without_board_retires_only_its_own_binary_capture() {
        let mut rx = Receiver::default();
        let t = Instant::now();
        let start = begin(STREAM);
        let id = start.payload["sessionId"].clone();
        rx.observe(start, t);
        let event = |topic: &str, payload: Value| SerialMessage {
            topic: topic.into(),
            payload,
        };
        for msg in [
            event("audio/chunk", json!({"sessionId":id,"seq":0})),
            event("audio/end", json!({"sessionId":id,"chunks":0})),
            event("audio/error", json!({"sessionId":"old"})),
            event(
                "audio/error",
                json!({"sessionId":id,"boardDeviceId":"other"}),
            ),
            event(
                "audio/error",
                json!({"sessionId":id,"boardDeviceId":BOARD,"pttStream":"0000000000000001"}),
            ),
        ] {
            assert!(rx.observe(msg, t).is_empty());
            assert!(rx.active());
        }
        let error = event(
            "audio/error",
            json!({"sessionId":id,"code":"capture_tx_failed","error":"failed"}),
        );
        let result = rx.observe(error, t);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].payload["code"], "capture_tx_failed");
        assert!(!rx.active());
        assert_eq!(rx.take_report().unwrap()["reason"], "device_error");
        assert!(rx.observe(end(STREAM, 1), t).is_empty());
        assert!(rx.poll(t + STALLED).0.is_empty());
    }

    #[test]
    fn supersession_legacy_rtc_and_repeated_presses_do_not_mix_owners() {
        let mut rx = Receiver::default();
        let t = Instant::now();
        for (k, v) in [
            ("conversation", json!(true)),
            ("voiceFeedbackToken", json!(0)),
            ("captureOwner", json!("notes")),
            ("pttStream", json!("0000000000000000")),
        ] {
            let mut malformed = begin(STREAM);
            malformed.payload[k] = v;
            assert!(rx.observe(malformed, t).is_empty());
            assert!(!rx.active());
        }
        assert_eq!(rx.observe(begin(STREAM), t).len(), 1);
        assert!(rx.observe(begin(STREAM), t).is_empty());
        assert!(rx.binary(&line(STREAM, 1), t).is_empty());
        let mut rtc = begin(STREAM + 1);
        rtc.payload.as_object_mut().unwrap().remove("pttBinary");
        rtc.payload.as_object_mut().unwrap().remove("pttStream");
        rtc.payload["conversation"] = json!(true);
        let output = rx.observe(rtc.clone(), t);
        assert_eq!(output.len(), 2);
        assert_eq!(output[0].topic, "audio/error");
        assert_eq!(output[1].payload, rtc.payload);
        assert!(!rx.active());
        assert_eq!(rx.take_report().unwrap()["reason"], "superseded");
        let legacy = SerialMessage {
            topic: "audio/chunk".into(),
            payload: json!({"seq":4}),
        };
        assert_eq!(rx.observe(legacy.clone(), t)[0].payload, legacy.payload);
        for id in STREAM + 2..STREAM + 40 {
            assert_eq!(rx.observe(begin(id), t).len(), 1);
            if id > STREAM + 2 {
                assert!(rx.observe(begin(id - 1), t).is_empty());
            }
            assert!(rx.observe(end(id - 1, 1), t).is_empty());
            assert!(rx.binary(&line(id - 1, 0), t).is_empty());
            assert_eq!(rx.binary(&line(id, 0), t).len(), 1);
            assert_eq!(rx.observe(end(id, 1), t).len(), 1);
            assert!(rx.poll(t + END_IDLE).1.is_none());
        }
    }
}
