//! Physical hold-to-dictate, using the paired control channel and the audio codec.
use super::{load_peer, realtime::AudioTarget, Peer};
use crate::{
    incoming_voice_capture, accept_device_voice_confirmation, DeviceVoiceContext, fail_device_voice_stage,
    finish_device_voice_capture, push_device_voice_pcm, start_device_voice_context,
    realtime_chat::lan_audio::{LanAudio, Record, HEADER, PCM},
    usb_serial::UsbSerialManager,
};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::{atomic::{AtomicBool, Ordering}, Arc, Weak},
    thread,
    time::{Duration, Instant},
};
use tauri::Emitter;
use zeroize::Zeroizing;

const CONTROL_MODE: u8 = 20;
const POLL_INTERVAL: Duration = Duration::from_millis(250);
const STATUS_INTERVAL: Duration = Duration::from_secs(5);
const SELECTION_RETRY_INTERVAL: Duration = Duration::from_millis(120);
const IDLE_INTERVAL: Duration = Duration::from_millis(350);
const IDLE_AFTER: Duration = Duration::from_secs(10);
const CONTROL_BUDGET: Duration = Duration::from_millis(480);
const SELECTION_BUDGET: Duration = Duration::from_millis(300);
const CONTROL_RETRY: Duration = Duration::from_millis(40);

fn poll_delay(quiet: Duration, active: bool) -> Duration {
    if !active && quiet >= IDLE_AFTER { IDLE_INTERVAL } else { POLL_INTERVAL }
}

fn selection(peer: &Peer, boot: &str) -> std::io::Result<super::LocalSelection> {
    super::read_selection_until(peer, boot, 5, Some(Instant::now() + SELECTION_BUDGET))
}

// Mode 20 reads tokens for this boot. Retry only this read, never a claim,
// capture, confirmation or write. A slow handshake shares the reply budget.
fn control_poll(peer: &Peer, request: &[u8], length: usize) -> std::io::Result<Vec<u8>> {
    super::exchange_link_bounded(peer, CONTROL_MODE, request, Some(length), CONTROL_BUDGET,
        Some(Instant::now() + CONTROL_BUDGET)).map(|link| link.reply)
}

fn read_controls(
    mut poll: impl FnMut() -> std::io::Result<Vec<u8>>,
    current: impl Fn() -> bool,
) -> Option<Vec<u8>> {
    use std::io::ErrorKind::*;
    match poll() {
        Ok(data) => Some(data),
        Err(e) if matches!(e.kind(), TimedOut | WouldBlock | ConnectionReset | UnexpectedEof | BrokenPipe) => {
            thread::sleep(CONTROL_RETRY);
            if current() { poll().ok() } else { None }
        }
        Err(_) => None,
    }
}
const MAX_CAPTURE: Duration = Duration::from_secs(31);
const MAX_FRAMES: u64 = 1500;

#[derive(Clone)]
pub(crate) struct Route {
    target: AudioTarget,
    usb: UsbSerialManager,
    // Capability is probed again while the route lives: a single timeout must
    // not permanently disable the pressed-card check.
    session_selection: Arc<AtomicBool>,
    navigation_poll: bool,
    uncertain: Arc<AtomicBool>,
    pairing_revision: u64,
    valid: Arc<AtomicBool>,
}

impl Route {
    pub(crate) fn same_owner(&self, other: &Self) -> bool {
        self.pairing_revision == other.pairing_revision
            && Arc::ptr_eq(&self.valid, &other.valid)
            && self.valid.load(Ordering::Acquire)
    }

    fn active_link(&self) -> bool {
        self.valid.load(Ordering::Acquire)
            && !super::link_preempts_board(&self.usb, Some(self.target.board_id()))
            && self.pairing_revision == super::component_events::pairing_revision()
    }

    pub(crate) fn is_current(&self) -> bool {
        self.active_link() && self.target.ensure_current_pair().is_ok()
            && (!self.uncertain.load(Ordering::Acquire) || self.target.verify_voice_boot())
            && self.active_link()
    }

    // A retained press may wait for ASR. Authenticate the original boot
    // again at submission even if the last control poll still looks live.
    pub(crate) fn confirmation_boot_is_current(&self) -> bool {
        self.active_link() && self.target.ensure_current_pair().is_ok()
            && self.target.verify_voice_boot() && self.active_link()
    }

    fn retire(&self) {
        self.valid.store(false, Ordering::Release);
    }

    pub(crate) fn retired(&self) -> bool {
        !self.valid.load(Ordering::Acquire)
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Controls {
    hold: u32,
    confirm: u32,
}

fn decode_controls(reply: &[u8]) -> Option<Controls> {
    if reply.len() != 8 {
        return None;
    }
    Some(Controls {
        hold: u32::from_be_bytes(reply[..4].try_into().ok()?),
        confirm: u32::from_be_bytes(reply[4..].try_into().ok()?),
    })
}

fn read_record(
    stream: &mut TcpStream, codec: &mut LanAudio,
) -> Option<(Record, Zeroizing<Vec<u8>>)> {
    let mut header = [0; HEADER];
    stream.read_exact(&mut header).ok()?;
    let size = codec.record_size(&header)?;
    let mut wire = Zeroizing::new(vec![0; size]);
    wire[..HEADER].copy_from_slice(&header);
    stream.read_exact(&mut wire[HEADER..]).ok()?;
    let record = codec.open(&mut wire)?;
    Some((record, wire))
}

struct Capture {
    token: u32,
    context: Weak<DeviceVoiceContext>,
    until: Instant,
}

fn capture_selection_matches(
    queue_empty: bool,
    pressed: Option<&super::LocalSelection>,
    target: Option<&crate::P4SessionBinding>,
) -> bool {
    match pressed {
        Some(pressed) => target.is_some_and(|target| {
            target.agent_id == pressed.agent_id
                && (queue_empty
                    || crate::agent_uses_current_composer_only(&target.agent_id)
                    || (!pressed.session_id.is_empty() && target.session_id == pressed.session_id))
        }),
        None => queue_empty,
    }
}

fn capture(
    app: &tauri::AppHandle,
    route: &Route,
    token: u32,
    pressed: Option<super::LocalSelection>,
) -> Option<Capture> {
    let board = route.target.board_id();
    let boot = route.target.boot_id();
    let utterance_id = uuid::Uuid::new_v4().to_string();
    let order = crate::next_device_voice_order();
    let setup = (|| {
        let _peer = load_peer().filter(|peer| route.target.matches_peer(Some(peer)))?;
        let (mut stream, key) = route.target.open_voice(token).ok()?;
        if !route.is_current() { return None; }
        let mut codec = LanAudio::new(key);
        stream.write_all(&codec.seal(Record::Keepalive, &[])?).ok()?;
        let (Record::VoiceReady, ready) = read_record(&mut stream, &mut codec)? else {
            return None;
        };
        let queue_empty = match ready.get(HEADER) {
            Some(0) => false,
            Some(1) => true,
            _ => return None,
        };
        if !route.is_current() { return None; }
        let target = super::voice_target(board, boot);
        capture_selection_matches(queue_empty, pressed.as_ref(), target.as_ref())
            .then_some((stream, codec, queue_empty, target))
    })();
    let Some((mut stream, mut codec, queue_empty, target)) = setup else {
        if route.is_current() {
            let _ = app.emit("voice-transcript", serde_json::json!({
                "phase":"error", "ok":false, "boardDeviceId":board, "bootId":boot,
                "transport":"wifi", "utteranceId":utterance_id, "captureId":utterance_id,
                "captureOrder":order, "code":"VOICE_SETUP_FAILED",
                "error":"Wi-Fi 录音未就绪，本次未发送。请核对设备连接和所选会话后重新按住说话。"
            }));
        }
        return None;
    };
    start_device_voice_context(app, order, board, &utterance_id, &utterance_id, "", boot,
        queue_empty, Some(route.clone()), None, target);
    let context = incoming_voice_capture().filter(|context| context.utterance_id == utterance_id)?;

    let deadline = Instant::now() + MAX_CAPTURE;
    let mut next_pair_check = Instant::now();
    let mut sequence = 0;
    while !context.cancelled.load(Ordering::Acquire)
        && !context.final_handled.load(Ordering::Acquire)
        && Instant::now() < deadline
        && route.active_link()
    {
        if Instant::now() >= next_pair_check {
            if !route.is_current() { break; }
            next_pair_check = Instant::now() + POLL_INTERVAL;
        }
        match read_record(&mut stream, &mut codec) {
            Some((Record::Audio { vad: None }, wire))
                if sequence < MAX_FRAMES && wire.len() == HEADER + PCM =>
            {
                push_device_voice_pcm(&context, sequence, wire[HEADER..].to_vec());
                sequence += 1;
            }
            Some((Record::Close, _)) if route.is_current() => {
                let until = context.draft_confirmation.close_wireless_capture();
                finish_device_voice_capture(&context, sequence > 0);
                return Some(Capture { token, context: Arc::downgrade(&context), until });
            }
            _ => break,
        }
    }
    fail_device_voice_stage(&context, crate::device_voice_feedback::INTERRUPTED,
        "Wi-Fi 录音未完整结束，请重新按住说话。");
    None
}

fn probe(peer: &Peer, usb: &UsbSerialManager, previous: Option<&Route>) -> Option<Route> {
    let pairing_revision = super::component_events::pairing_revision();
    let status = super::query_status_until(peer, Some(Instant::now() + CONTROL_BUDGET)).ok()?;
    // A verified takeover retires the original route even on the same boot.
    // A lost poll alone must not invalidate an existing draft.
    if status.usb_active() {
        if let Some(route) = previous.filter(|r| r.target.matches_peer(Some(peer))
            && r.target.board_id() == status.board_device_id && r.target.boot_matches(&status.boot_id)) {
            route.retire();
        }
        return None;
    }
    if !status.wireless_voice_input
        || super::link_preempts_board(usb, Some(status.board_device_id.as_str()))
        || pairing_revision != super::component_events::pairing_revision() {
        return None;
    }
    // Selector 5 answering proves the device supports pending-card selection.
    // A transient miss stays retryable instead of disabling the check for the
    // lifetime of this route.
    let selection = status.control_trusted.then(|| selection(peer, &status.boot_id).ok()).flatten();
    Some(Route {
        navigation_poll: selection.as_ref().is_some_and(|s| s.navigation_poll),
        session_selection: Arc::new(AtomicBool::new(selection.is_some())),
        target: AudioTarget::from_status(peer.clone(), status, "").ok()?,
        usb: usb.clone(),
        valid: Arc::new(AtomicBool::new(true)),
        uncertain: Arc::new(AtomicBool::new(false)),
        pairing_revision,
    })
}

pub(super) fn start(app: tauri::AppHandle, usb: UsbSerialManager) {
    thread::spawn(move || {
        let mut route: Option<Route> = None;
        let mut completed: Option<Capture> = None;
        let mut last_activity = Instant::now();
        let mut last_navigation = 0;
        let mut last_offer = 0;
        let mut next_probe = Instant::now();
        let mut next_selection_check = Instant::now();
        let mut next_selection_retry = Instant::now();
        loop {
            if route.is_none() && completed.is_none() {
                super::idle_poll::wait(POLL_INTERVAL);
            } else {
                let pending = completed.is_some() || route.as_ref().is_none_or(|r| r.uncertain.load(Ordering::Acquire));
                thread::sleep(poll_delay(last_activity.elapsed(), pending));
            }
            if completed.as_ref().is_some_and(|capture| Instant::now() >= capture.until) {
                completed = None;
            }
            let Some(peer) = load_peer().filter(|peer| {
                let known = super::known_board_for_peer(peer);
                known.is_none() || !super::link_preempts_board(&usb, known.as_deref())
            }) else {
                completed = None;
                if let Some(old) = route.take() {
                    old.retire();
                }
                next_probe = Instant::now();
                next_selection_check = Instant::now();
                continue;
            };
            if route.as_ref().is_some_and(|route| !route.active_link() || !route.target.matches_peer(Some(&peer))) {
                completed = None;
                if let Some(old) = route.take() {
                    old.retire();
                }
                next_probe = Instant::now();
                next_selection_check = Instant::now();
            }
            if route.as_ref().is_none_or(|r| r.uncertain.load(Ordering::Acquire)) {
                if Instant::now() < next_probe { continue; }
                next_probe = Instant::now() + STATUS_INTERVAL;
                last_activity = Instant::now();
                let Some(new) = probe(&peer, &usb, route.as_ref()) else { continue };
                if let Some(old) = route.as_mut().filter(|old| old.active_link()
                    && old.target.board_id() == new.target.board_id()
                    && old.target.boot_matches(new.target.boot_id())) {
                    old.uncertain.store(false, Ordering::Release);
                    old.navigation_poll = new.navigation_poll;
                    if new.session_selection.load(Ordering::Acquire) {
                        old.session_selection.store(true, Ordering::Release);
                    }
                } else {
                    if let Some(old) = route.replace(new) { old.retire(); }
                    completed = None;
                    last_offer = 0;
                    last_navigation = 0;
                }
                next_selection_check = Instant::now() + STATUS_INTERVAL;
            }
            let Some(current) = route.as_ref() else { continue };
            let mut request = current.target.boot_id().as_bytes().to_vec();
            if current.navigation_poll { request.push(1); }
            let length = if current.navigation_poll { 12 } else { 8 };
            let controls = read_controls(
                || control_poll(&peer, &request, length),
                || current.active_link() && current.target.ensure_current_pair().is_ok(),
            )
                .filter(|reply| reply.len() == length).and_then(|reply| {
                    if current.navigation_poll {
                        let sequence = u32::from_be_bytes(reply[8..12].try_into().ok()?);
                        if sequence != 0 && sequence != last_navigation && current.active_link() {
                            last_activity = Instant::now();
                            last_navigation = sequence;
                            let _ = app.emit("lan-navigation-changed", current.target.board_id());
                        }
                    }
                    decode_controls(&reply[..8])
                });
            let Some(controls) = controls.filter(|_| current.active_link()) else {
                current.uncertain.store(true, Ordering::Release);
                next_probe = Instant::now() + POLL_INTERVAL;
                next_selection_check = Instant::now();
                continue;
            };
            if controls.hold != 0 || controls.confirm != 0 {
                last_activity = Instant::now();
            }
            if controls.hold == 0 {
                next_selection_retry = Instant::now();
            }
            let mut freshly_selected = None;
            if !current.session_selection.load(Ordering::Acquire)
                && Instant::now() >= next_selection_check
            {
                if let Ok(row) = selection(&peer, current.target.boot_id()) {
                    freshly_selected = Some(row);
                    current.session_selection.store(true, Ordering::Release);
                }
                next_selection_check = Instant::now() + STATUS_INTERVAL;
            }
            if controls.hold != 0 && controls.hold != last_offer
                && Instant::now() >= next_selection_retry
            {
                let mut start = true;
                let mut pressed = None;
                if current.session_selection.load(Ordering::Acquire) {
                    match freshly_selected.map(Ok).unwrap_or_else(|| selection(&peer, current.target.boot_id())) {
                        Ok(selection) if selection.sequence == controls.hold => {
                            pressed = Some(selection);
                        }
                        Ok(_) => {
                            // The device already moved past this hold; consume
                            // the token instead of retrying it forever.
                            last_offer = controls.hold;
                            start = false;
                        }
                        Err(_) => {
                            // Transient selector failure: keep last_offer so the
                            // same hold retries instead of being dropped.
                            start = false;
                            next_selection_retry = Instant::now() + SELECTION_RETRY_INTERVAL;
                        }
                    }
                }
                if start {
                    last_offer = controls.hold;
                    completed = capture(&app, current, controls.hold, pressed);
                }
            }
            if completed.as_ref().is_some_and(|capture| capture.token == controls.confirm) {
                let Some(capture) = completed.as_ref() else { continue };
                let valid = capture.context.upgrade().filter(|context| {
                    Instant::now() < capture.until && !context.cancelled.load(Ordering::Acquire)
                        && context.wireless_route.as_ref().is_some_and(|route| route.same_owner(current))
                        && context.board_device_id == current.target.board_id()
                        && context.boot_id == current.target.boot_id()
                        && context.final_requested.load(Ordering::Acquire)
                });
                // A buffered second capture has no writer yet. Keep its own
                // token until promotion, never forward it to the first draft.
                match valid {
                    None => completed = None,
                    Some(context) if current.is_current()
                        && accept_device_voice_confirmation(context.clone(), true) => completed = None,
                    _ => {}
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polling_leaves_room_for_a_second_read_inside_the_firmware_offer() {
        assert_eq!(poll_delay(IDLE_AFTER, true), POLL_INTERVAL);
        assert_eq!(poll_delay(Duration::ZERO, false), POLL_INTERVAL);
        assert_eq!(poll_delay(IDLE_AFTER, false), IDLE_INTERVAL);
        assert!(IDLE_INTERVAL > POLL_INTERVAL);
        assert!(IDLE_INTERVAL + CONTROL_BUDGET * 2 + CONTROL_RETRY + SELECTION_BUDGET
            < Duration::from_millis(1800));
    }

    #[test]
    fn transient_control_loss_retries_once_but_usb_takeover_and_invalid_data_do_not() {
        use std::io::ErrorKind;
        for (kind, current, expected) in [
            (ErrorKind::TimedOut, true, 2),
            (ErrorKind::ConnectionReset, false, 1),
            (ErrorKind::InvalidData, true, 1),
        ] {
            let mut n = 0;
            let result = read_controls(|| {
                n += 1;
                if n == 1 { Err(kind.into()) } else { Ok(vec![0; 8]) }
            }, || current);
            assert_eq!(n, expected);
            assert_eq!(result.is_some(), expected == 2);
        }
    }

    #[test]
    fn silent_peer_does_not_consume_the_entire_voice_offer() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = Peer { address: listener.local_addr().unwrap(), key: Zeroizing::new([0; 16]) };
        let started = Instant::now();
        let err = control_poll(&peer, b"0000000000000000", 8).unwrap_err();
        assert!(matches!(err.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock));
        assert!(started.elapsed() < Duration::from_millis(1500));
    }

    #[test]
    fn wireless_capture_with_cards_requires_the_authenticated_selection() {
        let mut pressed = super::super::LocalSelection {
            direction: 0, navigation_poll: true, boot_id: "boot".into(), sequence: 1,
            agent_id: "codex".into(), session_id: "selected".into(),
        };
        let target = crate::P4SessionBinding {
            agent_id: "codex".into(), session_id: "selected".into(), ..Default::default()
        };
        assert!(capture_selection_matches(false, Some(&pressed), Some(&target)));
        assert!(!capture_selection_matches(false, None, Some(&target)));
        assert!(!capture_selection_matches(false, Some(&pressed), None));
        pressed.session_id = "other".into();
        assert!(!capture_selection_matches(false, Some(&pressed), Some(&target)));
        pressed.session_id.clear();
        assert!(!capture_selection_matches(false, Some(&pressed), Some(&target)));
        assert!(capture_selection_matches(true, None, None));
        assert!(capture_selection_matches(true, Some(&pressed), Some(&target)));
        pressed.agent_id = "claude-code".into();
        assert!(!capture_selection_matches(true, Some(&pressed), Some(&target)));

        // Current-composer-only desktop agents still require the authenticated
        // agent match over Wi-Fi, without rejecting when cards exist or rotate.
        let mut desktop_pressed = super::super::LocalSelection {
            direction: 0, navigation_poll: true, boot_id: "boot".into(), sequence: 2,
            agent_id: "workbuddy".into(), session_id: "card-1".into(),
        };
        let desktop_target = crate::P4SessionBinding {
            agent_id: "workbuddy".into(), session_id: "card-2".into(), ..Default::default()
        };
        assert!(capture_selection_matches(false, Some(&desktop_pressed), Some(&desktop_target)));
        desktop_pressed.agent_id = "qoder".into();
        assert!(!capture_selection_matches(false, Some(&desktop_pressed), Some(&desktop_target)));
    }

    #[test]
    fn controls_decode_only_fixed_length_and_separate_the_two_tokens() {
        assert_eq!(decode_controls(&[0, 0, 0, 1, 0, 0, 1, 0]), Some(Controls { hold: 1, confirm: 256 }));
        assert_eq!(decode_controls(&[0; 7]), None);
        assert_eq!(decode_controls(&[0; 9]), None);
    }
}
