//! A greeting is optional. Before its first packet, use the same listening
//! threshold and pre-roll as a normal first turn. Once playback starts the
//! ordinary echo and transcript checks for interrupting a reply apply.
use super::*;
use sha2::{Digest, Sha256};

pub(super) enum Outcome {
    UserFirst(Vec<Vec<u8>>),
    Played(Option<VerifiedSpeech>),
}

pub(super) async fn listen(
    playback: impl std::future::Future<Output = Result<(), String>>,
    began: &AtomicBool,
    rx: &mut mpsc::Receiver<Input>,
    deferred: &mut VecDeque<Input>,
    vad: &mut Vad,
    duplex: bool,
) -> Result<Outcome, String> {
    if !duplex {
        playback.await?;
        return Ok(Outcome::Played(None));
    }
    tokio::pin!(playback);
    while !began.load(Ordering::Acquire) {
        tokio::select! {
            result = &mut playback => {
                result?;
                return Ok(Outcome::Played(None));
            }
            frame = rx.recv() => {
                let Some(Input::Pcm(pcm, hint)) = frame else {
                    return Err("设备收音通道关闭".into());
                };
                if hint.is_none() || pcm.len() != FRAME_BYTES {
                    return Err("设备 AEC/VAD 音频帧无效".into());
                }
                // A poll of playback can enqueue the first PCM and then yield.
                // Hand this frame to the echo-aware path exactly once.
                if began.load(Ordering::Acquire) {
                    deferred.push_back(Input::Pcm(pcm, hint));
                    break;
                }
                if let VadStep::Start(frames) = vad.step_in_context(&pcm, hint, VadContext::Listening) {
                    return Ok(Outcome::UserFirst(frames));
                }
            }
        }
    }
    listen_with_verified_barge_in(playback, rx, deferred, vad, true)
        .await
        .map(Outcome::Played)
}

// Only completed, unscaled greeting output can be reused. No microphone
// samples, configuration strings or credentials are retained in this slot.
pub(super) type Key = [u8; 32];
const MAX_BYTES: usize = 16_000 * 2 * 15;
const TTL: Duration = Duration::from_secs(15 * 60);
struct Entry {
    key: Key,
    created: Instant,
    audio: Arc<[u8]>,
}
static LAST: Mutex<Option<Entry>> = Mutex::new(None);

pub(super) fn key(
    board: &str,
    appearance: &str,
    greeting: &str,
    voice: &crate::doubao_tts::DoubaoTtsConfig,
) -> Key {
    let mut hash = Sha256::new();
    for part in [
        board,
        appearance,
        greeting,
        &voice.tts_provider,
        &voice.tts_model,
        &voice.tts_voice,
        &voice.tts_base_url,
        &voice.ws_url,
        &voice.speaker,
        &voice.resource_id,
        &voice.model,
        &voice.api_key,
    ] {
        hash.update(part.len().to_le_bytes());
        hash.update(part.as_bytes());
    }
    hash.update(voice.speed.to_bits().to_le_bytes());
    hash.finalize().into()
}

impl Entry {
    fn matches(&self, key: &Key) -> bool {
        &self.key == key && self.created.elapsed() < TTL
    }
}
pub(super) fn lookup(key: &Key) -> Option<Arc<[u8]>> {
    let mut last = LAST.lock().ok()?;
    if last.as_ref().is_some_and(|entry| !entry.matches(key)) {
        *last = None;
    }
    last.as_ref().map(|entry| entry.audio.clone())
}

#[derive(Default)]
pub(super) struct Buffer(Vec<u8>);
impl Buffer {
    pub(super) fn append(buffer: &mut Option<Self>, chunk: &[u8]) {
        if let Some(buf) = buffer.as_mut() {
            if chunk.len() > MAX_BYTES - buf.0.len() {
                *buffer = None;
            } else {
                buf.0.extend_from_slice(chunk);
            }
        }
    }
    fn complete(self, key: Key, written: usize) -> Option<Entry> {
        (written > 0 && written % 2 == 0 && written == self.0.len()).then(|| Entry {
            key,
            created: Instant::now(),
            audio: self.0.into(),
        })
    }
    pub(super) fn save(self, key: Key, written: usize) {
        if let Some(entry) = self.complete(key, written) {
            if let Ok(mut last) = LAST.lock() {
                *last = Some(entry);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(amplitude: i16) -> Vec<u8> {
        amplitude.to_le_bytes().repeat(FRAME_BYTES / 2)
    }

    #[tokio::test]
    async fn quiet_first_words_beat_a_slow_greeting_without_losing_the_trigger_or_next_frame() {
        let (tx, mut rx) = mpsc::channel(16);
        let mut vad = Vad::new();
        let mut deferred = VecDeque::new();
        tx.try_send(Input::Pcm(frame(0), Some(false))).unwrap();
        for _ in 0..LISTENING_SPEECH_START_FRAMES {
            tx.try_send(Input::Pcm(frame(120), Some(true))).unwrap();
        }
        tx.try_send(Input::Pcm(frame(400), Some(true))).unwrap();
        let began = AtomicBool::new(false);
        let slow = async {
            tokio::time::sleep(Duration::from_secs(5)).await;
            began.store(true, Ordering::Release);
            Ok(())
        };
        let result = timeout(
            Duration::from_millis(500),
            listen(slow, &began, &mut rx, &mut deferred, &mut vad, true),
        )
        .await
        .unwrap()
        .unwrap();
        let Outcome::UserFirst(frames) = result else {
            panic!("lost the first turn");
        };
        assert_eq!(frames.len(), LISTENING_SPEECH_START_FRAMES + 1);
        assert_eq!(frames[0], frame(0));
        assert_eq!(frames.last().unwrap(), &frame(120));
        assert!(matches!(rx.try_recv(), Ok(Input::Pcm(p, Some(true))) if p == frame(400)));
        assert!(vad.in_speech && deferred.is_empty() && !began.load(Ordering::Acquire));
    }

    #[tokio::test]
    async fn no_confirmation_or_healthy_capture_is_never_treated_as_speech() {
        let (tx, mut rx) = mpsc::channel(4);
        let mut deferred = VecDeque::new();
        let mut vad = Vad::new();
        let began = AtomicBool::new(false);
        tx.try_send(Input::Pcm(frame(300), None)).unwrap();
        let result = listen(
            std::future::pending(),
            &began,
            &mut rx,
            &mut deferred,
            &mut vad,
            true,
        )
        .await;
        assert!(matches!(result, Err(e) if e.contains("AEC")));
        tx.try_send(Input::Pcm(frame(300), Some(true))).unwrap();
        let result = listen(
            async { Ok(()) },
            &began,
            &mut rx,
            &mut deferred,
            &mut vad,
            false,
        )
        .await;
        assert!(matches!(result, Ok(Outcome::Played(None))));
        assert!(rx.try_recv().is_ok());
        let failed = listen(
            async { Err("[TTS] unavailable".into()) },
            &began,
            &mut rx,
            &mut deferred,
            &mut vad,
            true,
        )
        .await;
        assert!(matches!(failed,Err(e) if e.starts_with("[TTS]")));
    }

    #[test]
    fn only_intact_greetings_with_the_same_scope_and_voice_can_be_reused() {
        let mut cfg = crate::doubao_tts::DoubaoTtsConfig::new("fixture", "voice", "", 1.0, "test");
        let original = key("board", "a", "hello", &cfg);
        let mut entry = Buffer(vec![1, 2]).complete(original, 2).unwrap();
        assert!(entry.matches(&original));
        assert!(!entry.matches(&key("board", "b", "hello", &cfg)));
        assert!(!entry.matches(&key("board", "a", "bye", &cfg)));
        assert!(!entry.matches(&key("other", "a", "hello", &cfg)));
        cfg.speed = 1.5;
        assert!(!entry.matches(&key("board", "a", "hello", &cfg)));
        cfg.speed = 1.0;
        cfg.api_key = "replaced".into();
        assert!(!entry.matches(&key("board", "a", "hello", &cfg)));
        entry.created -= TTL;
        assert!(!entry.matches(&original));
        assert!(Buffer(vec![1, 2]).complete(original, 4).is_none());
        let mut recording = Some(Buffer::default());
        Buffer::append(&mut recording, &vec![0; MAX_BYTES]);
        Buffer::append(&mut recording, &[1, 2]);
        assert!(recording.is_none());
    }
}
