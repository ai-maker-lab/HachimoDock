//! Physical P4 push-to-talk belongs to the pet home page. Per-reader memory
//! only: never wait for a device query or another thread on the receive path.
use super::SerialMessage;
use crate::{device_voice_feedback, pc_audio};
use serde_json::Value;
use std::time::{Duration, Instant};

const EDGE_WINDOW: Duration = Duration::from_millis(300);
const EARLY_CHUNKS: usize = 12;

#[derive(Default)]
pub(super) struct Gate {
    origin: Value,
    last_seq: Option<u32>,
    press: Option<(Instant, bool)>,
    late_edge: Option<Instant>,
    waiting: Option<(Instant, Vec<SerialMessage>)>,
    blocked: Option<String>,
}

fn same_owner(a: &Value, b: &Value) -> bool {
    a["boardDeviceId"] == b["boardDeviceId"]
        && a["connectionId"] == b["connectionId"]
        && a["bootId"] == b["bootId"]
}

fn valid_origin(p: &Value) -> bool {
    let scope = &p["_nativeUsbScope"];
    scope["boardDeviceId"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s.len() <= 128)
        && scope["boardDeviceId"] == p["boardDeviceId"]
        && scope["connectionId"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .is_some_and(|id| id > 0)
        && scope["bootId"].as_str().is_some_and(|s| {
            s.len() == 16
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        && p.get("bootId").is_none_or(|boot| boot == &scope["bootId"])
}

impl Gate {
    fn input(&mut self, p: &Value, now: Instant, emit: &impl Fn(String, Value)) {
        if !valid_origin(p) {
            return;
        }
        if let Some(seq) = p["seq"].as_u64().and_then(|v| u32::try_from(v).ok()) {
            if self.last_seq.is_some_and(|prev| seq <= prev) {
                return;
            }
            self.last_seq = Some(seq);
        }
        if p["action"] != "voice_ptt" || p["gesture"] != "hold_start" {
            if p["context"] != "main" || p["gesture"] == "hold_end" {
                self.press = None;
                self.waiting = None;
                self.late_edge = None;
            }
            return;
        }
        let allowed =
            p["context"] == "main" && p["handledLocally"] == true && pc_audio::physical_hold(p);
        // A token-bearing Begin can legitimately beat its own input/event.
        // Consume that edge once instead of granting it to the next capture.
        if self
            .late_edge
            .take()
            .is_some_and(|at| now.saturating_duration_since(at) <= EDGE_WINDOW)
        {
            return;
        }
        if let Some((since, buffer)) = self.waiting.take() {
            if allowed && now.saturating_duration_since(since) <= EDGE_WINDOW {
                self.blocked = None;
                for message in buffer {
                    emit(message.topic, message.payload);
                }
            }
        } else {
            self.press = Some((now, allowed));
        }
    }

    pub(super) fn dispatch(
        &mut self,
        topic: String,
        payload: Value,
        now: Instant,
        emit: &impl Fn(String, Value),
    ) {
        if !matches!(
            topic.as_str(),
            "input/event" | "audio/begin" | "audio/chunk" | "audio/end" | "audio/error"
        ) || payload["_nativeUsbScope"]["runtime"] != "esp-p4"
        {
            emit(topic, payload);
            return;
        }
        let scope = &payload["_nativeUsbScope"];
        if !same_owner(&self.origin, scope) {
            *self = Self {
                origin: scope.clone(),
                ..Self::default()
            };
        }
        match topic.as_str() {
            "input/event" => self.input(&payload, now, emit),
            "audio/begin" => {
                let press = self
                    .press
                    .take()
                    .filter(|(at, _)| now.saturating_duration_since(*at) <= EDGE_WINDOW)
                    .map(|(_, allow)| allow);
                self.waiting = None;
                self.late_edge = None;
                self.blocked = None;
                if !payload["captureOwner"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty())
                    && payload["conversation"] != true
                    && !payload["conversationSessionId"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty())
                {
                    let Some(id) = payload["sessionId"]
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 128)
                    else {
                        return;
                    };
                    let feedback = device_voice_feedback::supported(scope);
                    if feedback && press.is_none() {
                        self.late_edge = Some(now);
                    }
                    // Firmware issues a positive token only while on main.
                    // On these boards, missing/zero never downgrades to a
                    // legacy press, even if an earlier input said "main".
                    if !valid_origin(&payload)
                        || press == Some(false)
                        || payload.get("context").is_some_and(|v| v != "main")
                        || (feedback
                            && device_voice_feedback::token(&payload["voiceFeedbackToken"]) == 0)
                    {
                        self.blocked = Some(id.to_owned());
                        return;
                    }
                    if !feedback && press.is_none() {
                        // Old firmware can schedule its microphone worker
                        // before publishing the physical hold_start. Do not
                        // open ASR or an editor speculatively.
                        self.blocked = Some(id.to_owned());
                        self.waiting = Some((now, vec![SerialMessage { topic, payload }]));
                        return;
                    }
                }
            }
            _ if self.blocked.is_some()
                && self.blocked.as_deref() == payload["sessionId"].as_str() =>
            {
                if let Some((since, buffer)) = &mut self.waiting {
                    if topic == "audio/chunk"
                        && buffer.len() <= EARLY_CHUNKS
                        && now.saturating_duration_since(*since) <= EDGE_WINDOW
                    {
                        buffer.push(SerialMessage { topic, payload });
                    } else {
                        self.waiting = None;
                    }
                }
                return;
            }
            _ => {}
        }
        emit(topic, payload);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    fn scoped(mut p: Value, feedback: bool) -> Value {
        p["boardDeviceId"] = "board".into();
        p["_nativeUsbScope"] = json!({"runtime":"esp-p4","boardDeviceId":"board",
            "connectionId":"1","bootId":"0123456789abcdef"});
        if feedback {
            p["_nativeUsbScope"]["voiceFeedback"] = device_voice_feedback::ENGINE.into();
        }
        p
    }
    fn press(context: &str, feedback: bool) -> Value {
        scoped(
            json!({"action":"voice_ptt","gesture":"hold_start","control":"key.1",
            "event":"button.sw1.hold","context":context,"handledLocally":true,"seq":9}),
            feedback,
        )
    }
    fn begin(feedback: bool) -> Value {
        scoped(
            json!({"sessionId":"s","conversation":false,"captureOwner":""}),
            feedback,
        )
    }
    fn seen(gate: &mut Gate, topic: &str, p: Value, t: Instant) -> Vec<String> {
        let result = RefCell::new(vec![]);
        gate.dispatch(topic.into(), p, t, &|topic, _| {
            result.borrow_mut().push(topic)
        });
        result.into_inner()
    }
    #[test]
    fn feedback_requires_token_even_after_a_main_event_and_never_leaks_a_late_edge() {
        let t = Instant::now();
        for bad in [Value::Null, json!(0), json!("7"), json!(4294967296u64)] {
            let mut g = Gate::default();
            seen(&mut g, "input/event", press("main", true), t);
            let mut p = begin(true);
            if !bad.is_null() {
                p["voiceFeedbackToken"] = bad;
            }
            assert!(seen(&mut g, "audio/begin", p, t).is_empty());
            assert!(seen(&mut g, "audio/chunk", begin(false), t).is_empty());
            assert!(seen(&mut g, "audio/end", begin(false), t).is_empty());
        }
        let mut g = Gate::default();
        let mut start = begin(true);
        start["voiceFeedbackToken"] = 7.into();
        assert_eq!(
            seen(&mut g, "audio/begin", start.clone(), t),
            ["audio/begin"]
        );
        assert_eq!(
            seen(&mut g, "input/event", press("main", true), t),
            ["input/event"]
        );
        assert!(g.press.is_none());
        let mut app = press("app", true);
        app["seq"] = 10.into();
        seen(&mut g, "input/event", app, t);
        assert!(seen(&mut g, "audio/begin", start, t).is_empty());
    }
    #[test]
    fn late_or_early_legacy_edge_allows_exactly_one_home_recording() {
        let t = Instant::now();
        for page in ["main", "app", "settings", "wifi", ""] {
            let home = page == "main";
            let mut g = Gate::default();
            seen(&mut g, "input/event", press(page, false), t);
            assert_eq!(
                !seen(&mut g, "audio/begin", begin(false), t).is_empty(),
                home
            );
            assert_eq!(!seen(&mut g, "audio/end", begin(false), t).is_empty(), home);
            assert!(seen(&mut g, "audio/begin", begin(false), t).is_empty());
            assert_eq!(
                seen(&mut g, "input/event", press(page, false), t),
                ["input/event"]
            );
            let mut g = Gate::default();
            assert!(seen(&mut g, "audio/begin", begin(false), t).is_empty());
            assert!(seen(&mut g, "audio/chunk", begin(false), t).is_empty());
            let output = seen(&mut g, "input/event", press(page, false), t);
            if home {
                assert_eq!(output, ["audio/begin", "audio/chunk", "input/event"]);
            } else {
                assert_eq!(output, ["input/event"]);
            }
            assert_eq!(!seen(&mut g, "audio/end", begin(false), t).is_empty(), home);
        }
    }
    #[test]
    fn stale_scopes_timeout_and_buffer_limit_never_release_pcm() {
        let t = Instant::now();
        for (key, value) in [
            ("bootId", "ffffffffffffffff"),
            ("connectionId", "2"),
            ("boardDeviceId", "b"),
        ] {
            let mut g = Gate::default();
            seen(&mut g, "audio/begin", begin(false), t);
            let mut edge = press("main", false);
            edge["_nativeUsbScope"][key] = value.into();
            assert_eq!(seen(&mut g, "input/event", edge, t), ["input/event"]);
        }
        for n in [1, EARLY_CHUNKS + 1] {
            let mut g = Gate::default();
            seen(&mut g, "audio/begin", begin(false), t);
            for _ in 0..n {
                assert!(seen(&mut g, "audio/chunk", begin(false), t).is_empty());
            }
            let at = if n == 1 {
                t + EDGE_WINDOW + Duration::from_millis(1)
            } else {
                t
            };
            assert_eq!(
                seen(&mut g, "input/event", press("main", false), at),
                ["input/event"]
            );
            assert!(seen(&mut g, "audio/end", begin(false), at).is_empty());
        }
    }
    #[test]
    fn notes_realtime_non_p4_and_short_confirm_bypass_the_button_gate() {
        let t = Instant::now();
        let mut g = Gate::default();
        let mut legacy = begin(false);
        legacy["_nativeUsbScope"]["runtime"] = "linux".into();
        let mut notes = begin(true);
        notes["captureOwner"] = "notes".into();
        let mut rtc = begin(true);
        rtc["conversation"] = true.into();
        for p in [legacy, notes, rtc] {
            assert_eq!(seen(&mut g, "audio/begin", p, t), ["audio/begin"]);
            assert_eq!(
                seen(&mut g, "audio/chunk", begin(false), t),
                ["audio/chunk"]
            );
            assert_eq!(seen(&mut g, "audio/end", begin(false), t), ["audio/end"]);
        }
        let confirm = scoped(
            json!({"context":"main","gesture":"short_press","action":"page_enter"}),
            true,
        );
        assert_eq!(seen(&mut g, "input/event", confirm, t), ["input/event"]);
    }
}
