//! Pure bounded event admission. No transport, app handles, credentials or IO.
use std::time::{Duration, Instant};
pub const TTL_MS: u64 = 3000;
pub const REPLY_MAX: usize = 77;
#[derive(Clone, Debug, PartialEq)]
enum Intent { Legacy, Start, Stop(String) }
#[derive(Clone, Debug, PartialEq)]
pub struct Reply { pub seq: u32, pub context: u8, pub ttl: u16, pub ack: u32, intent: Intent }
pub fn decode(bytes: &[u8]) -> Result<Option<Reply>, &'static str> {
    if !matches!(bytes.len(), 12 | REPLY_MAX) { return Err("invalid realtime key reply"); }
    if bytes[0] == 0 { return if bytes.len() == 12 && bytes.iter().all(|b| *b == 0) { Ok(None) } else { Err("invalid denial") }; }
    let seq = u32::from_be_bytes(bytes[4..8].try_into().map_err(|_| "sequence")?);
    let ttl = u16::from_be_bytes([bytes[2], bytes[3]]);
    if bytes[0] != 1 || bytes[1] > 2 || u64::from(ttl) > TTL_MS ||
        (seq == 0 && (ttl != 0 || bytes[1] != 0)) || (seq != 0 && ttl == 0) { return Err("invalid event"); }
    let intent = if bytes.len() == REPLY_MAX {
        let session = &bytes[13..];
        let end = session.iter().position(|b| *b == 0).ok_or("invalid session")?;
        if seq == 0 || session[end..].iter().any(|b| *b != 0) { return Err("invalid key extension"); }
        match bytes[12] {
            1 if end == 0 => Intent::Start,
            2 => Intent::Stop(std::str::from_utf8(&session[..end]).map_err(|_| "session")?.into()),
            _ => return Err("invalid intent"),
        }
    } else { Intent::Legacy };
    Ok(Some(Reply { seq, intent, context: bytes[1], ttl, ack: u32::from_be_bytes(bytes[8..12].try_into().map_err(|_| "ack")?) }))
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token { pub board: String, pub boot: String, pub seq: u32 }
/// Bind the first authenticated offer to its page and session, before async
/// status/appearance lookups. A retry must never reinterpret the same key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action<T> { Start(T), Stop(String), Discard }
impl Action<()> {
    fn for_press(board: &str, context: u8, active: Option<(&str, &str)>) -> Self {
        match active {
            Some((owner, session)) if board == owner && !session.is_empty() => Self::Stop(session.into()),
            None if context == 0 => Self::Start(()),
            // Older firmware also offers app (1) and component list (2) presses.
            // ACK that exact head to free the FIFO without starting a conversation.
            _ => Self::Discard,
        }
    }
}
impl<T> Action<T> {
    pub fn accepts_session(&self, current: Option<&str>) -> bool {
        match self {
            Self::Start(_) => current.is_none(),
            Self::Stop(expected) => current == Some(expected.as_str()),
            Self::Discard => false,
        }
    }
}
#[derive(Default)]
pub struct Admission {
    pub offer: Option<(Token, Instant, Action<()>)>,
    pub claiming: bool,
    pub settled: u32,
    last_session: Option<String>,
    session_changed: Option<Instant>,
}
impl Admission {
    pub fn observe(&mut self, token: Token, reply: Reply, request_started: Instant, active: Option<(&str, &str)>) {
        // Legacy firmware has no intent. Reject a key predating an observed
        // end or replacement, including an exit first peeked after the end.
        let current = active.map(|(_, id)| id);
        if self.last_session.as_deref() != current {
            if self.last_session.is_some() { self.session_changed = Some(request_started); }
            self.last_session = current.map(str::to_owned);
        }
        // Keep an accepted-but-unconfirmed ACK retryable until its ORIGINAL TTL.
        if self.claiming || self.offer.as_ref().is_some_and(|(old, until, _)| old == &token || Instant::now() < *until) { return; }
        if reply.seq != token.seq || reply.seq == 0 || reply.seq <= self.settled { return; }
        let age = Duration::from_millis(TTL_MS.saturating_sub(u64::from(reply.ttl)));
        let action = match reply.intent {
            Intent::Stop(id) if !id.is_empty() && active == Some((&token.board, id.as_str())) => Action::Stop(id),
            Intent::Start if reply.context == 0 && active.is_none() => Action::Start(()),
            Intent::Legacy if self.session_changed.is_none_or(|at| request_started.saturating_duration_since(at) > age) =>
                Action::for_press(&token.board, reply.context, active),
            _ => Action::Discard,
        };
        self.offer = Some((token, request_started + Duration::from_millis(u64::from(reply.ttl)), action));
    }
    pub fn ready(&self, token: &Token, now: Instant) -> bool {
        !self.claiming && self.offer.as_ref().is_some_and(|(old, until, _)| old == token && now < *until && old.seq > self.settled)
    }
    pub fn claim(&mut self, token: &Token, now: Instant) -> bool {
        if !self.ready(token, now) { return false; }
        self.claiming = true; true
    }
    pub fn finish(&mut self, token: &Token, delivered: bool) {
        if self.offer.as_ref().is_some_and(|(old, _, _)| old == token) {
            self.claiming = false;
            if delivered { self.settled = self.settled.max(token.seq); self.offer = None; }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn token(seq:u32)->Token {Token{board:"p4-0123456789ab".into(),boot:"0123456789abcdef".into(),seq}}
    fn reply(seq:u32)->Reply {Reply{seq,context:0,ttl:3000,ack:0,intent:Intent::Legacy}}
    #[test]
    fn two_exits_are_bound_on_the_board_even_if_first_observed_after_an_end() {
        for replacement in [None, Some("rtc-next")] {
            let mut bytes = [0; REPLY_MAX];
            bytes[..13].copy_from_slice(&[1,0,11,184,0,0,0,1,0,0,0,0,2]);
            bytes[13..20].copy_from_slice(b"rtc-old");
            let t = Instant::now();
            let mut s = Admission::default();
            let board = token(1).board;
            s.observe(token(1), decode(&bytes).unwrap().unwrap(), t, Some((&board, "rtc-old")));
            assert_eq!(s.offer.as_ref().unwrap().2, Action::Stop("rtc-old".into()));
            assert!(s.claim(&token(1),t));
            s.finish(&token(1),true);
            bytes[7] = 2;
            bytes[2..4].copy_from_slice(&2200u16.to_be_bytes());
            let later = t + Duration::from_millis(800);
            for mut state in [s, Admission::default()] {
                state.observe(token(2), decode(&bytes).unwrap().unwrap(), later,
                    replacement.map(|id| (board.as_str(), id)));
                assert_eq!(state.offer.as_ref().unwrap().2, Action::Discard);
                assert!(state.claim(&token(2),later));
            }
            bytes[12] = 1;
            assert!(decode(&bytes).is_err());
            bytes[13..].fill(0);
            let mut start = Admission::default();
            start.observe(token(2),decode(&bytes).unwrap().unwrap(),later,Some((&board,"rtc-next")));
            assert_eq!(start.offer.as_ref().unwrap().2, Action::Discard);
        }
    }
    #[test]
    fn legacy_exit_predating_session_change_cannot_toggle() {
        let board=token(1).board;
        for replacement in [None,Some("new")] {
            let mut s=Admission::default();
            let t=Instant::now();
            s.observe(token(1),reply(1),t,Some((&board,"old")));
            assert!(s.claim(&token(1),t));
            s.finish(&token(1),true);
            s.observe(token(2),Reply{ttl:2200,..reply(2)},t+Duration::from_millis(800),
                replacement.map(|id|(board.as_str(),id)));
            assert_eq!(s.offer.as_ref().unwrap().2, Action::Discard);
        }
    }
    #[test]
    fn only_home_can_start_and_only_the_original_session_can_stop() {
        let key = token(1);
        for page in [0, 1, 2] {
            let idle = Action::for_press(&key.board, page, None);
            assert_eq!(idle, if page == 0 { Action::Start(()) } else { Action::Discard });
            let stop = Action::for_press(&key.board, page, Some((&key.board, "first")));
            assert_eq!(stop, Action::Stop("first".into()));
            assert!(!stop.accepts_session(None));
            assert!(!stop.accepts_session(Some("replacement")));
            assert_eq!(Action::for_press(&key.board, page, Some(("other", "first"))), Action::Discard);
        }
    }
    #[test]
    fn other_pages_ack_exact_key_without_consuming_the_next_home_press() {
        for context in [1, 2] {
            let mut s = Admission::default();
            let t = Instant::now();
            let first = decode(&[1, context, 11, 184, 0, 0, 0, 1, 0, 0, 0, 0]).unwrap().unwrap();
            s.observe(token(1), first, t, None);
            assert_eq!(s.offer.as_ref().unwrap().2, Action::Discard);
            assert!(!s.claim(&token(2), t));
            assert!(s.claim(&token(1), t));
            s.finish(&token(1), true);
            assert!(!s.ready(&token(1), t));
            s.observe(token(1), reply(1), t, None);
            assert!(s.offer.is_none());
            s.observe(token(2), reply(2), t, None);
            assert_eq!(s.offer.as_ref().unwrap().2, Action::Start(()));
            assert!(s.claim(&token(2), t));
        }
    }
    #[test]
    fn delayed_discard_never_becomes_start_or_stop_after_ack_loss() {
        let mut s = Admission::default();
        let t = Instant::now();
        s.observe(token(1), Reply { context: 1, ..reply(1) }, t, None);
        assert!(s.claim(&token(1), t));
        s.finish(&token(1), false);
        let later = t + Duration::from_secs(1);
        s.observe(token(1), reply(1), later, Some((&token(1).board, "new")));
        let action = &s.offer.as_ref().unwrap().2;
        assert_eq!(*action, Action::Discard);
        assert!(!action.accepts_session(None) && !action.accepts_session(Some("new")));
        assert!(s.claim(&token(1), later));
        s.finish(&token(1), false);
        assert!(!s.claim(&token(1), t + Duration::from_secs(3)));
    }
    #[test] fn ack_cannot_turn_start_into_stop() {
        let action = Action::Start(());
        assert!(action.accepts_session(None));
        assert!(!action.accepts_session(Some("new-session-during-ack")));
        assert!(!action.clone().accepts_session(Some("new-session-on-ack-retry")));
    }
    #[test] fn ack_cannot_stop_successor_or_restart_ended_session() {
        let action = Action::<()>::Stop("original-session".into());
        assert!(action.accepts_session(Some("original-session")));
        assert!(!action.accepts_session(Some("successor-same-board-and-boot")));
        assert!(!action.accepts_session(None));
        assert!(!action.clone().accepts_session(Some("successor-on-ack-retry")));
    }
    #[test] fn duplicate_claim_and_boot_are_rejected() {
        let mut s=Admission::default();let t=Instant::now();s.observe(token(1),reply(1),t,None);
        let mut wrong=token(1);wrong.boot="other".into();assert!(!s.claim(&wrong,t));
        assert!(s.claim(&token(1),t));assert!(!s.claim(&token(1),t));s.finish(&token(1),true);
        s.observe(token(1),reply(1),t,None);assert!(!s.claim(&token(1),t));
    }
    #[test] fn failed_ack_retries_but_does_not_extend_ttl() {
        let mut s=Admission::default();let t=Instant::now();s.observe(token(2),reply(2),t,None);
        assert!(s.claim(&token(2),t));s.finish(&token(2),false);
        s.observe(token(2),reply(2),t+Duration::from_secs(2),None);
        assert!(s.claim(&token(2),t+Duration::from_secs(2)));s.finish(&token(2),false);
        assert!(!s.claim(&token(2),t+Duration::from_secs(3)));
        s.observe(token(2),reply(2),t+Duration::from_secs(4),None);
        assert!(!s.claim(&token(2),t+Duration::from_secs(4)));
    }
    #[test] fn reply_shapes_fail_closed() {
        assert_eq!(decode(&[0;12]),Ok(None));assert!(decode(&[0;11]).is_err());
        let mut b=[0;12];b[0]=1;assert!(decode(&b).unwrap().is_some());
        b[7]=1;assert!(decode(&b).is_err());b[2]=11;b[3]=184;assert_eq!(decode(&b).unwrap().unwrap().ttl,3000);
        b[3]=185;assert!(decode(&b).is_err());b[3]=184;b[1]=3;assert!(decode(&b).is_err());
    }
    #[test] fn takeover_clears_pending_and_claim() {
        let mut s=Admission::default();let t=Instant::now();s.observe(token(1),reply(1),t,None);s.claim(&token(1),t);
        s=Admission::default();assert!(!s.ready(&token(1),t));s.finish(&token(1),true);assert_eq!(s.settled,0);
    }
}
