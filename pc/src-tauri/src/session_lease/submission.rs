//! A confirmed foreground-composer submission can finish while the WebView
//! is absent. Release only the original manual selection. Never copy text or
//! infer a new session from the transcript.
use super::{background, current_timestamp_ms, Lease, LATEST};
use crate::DeviceVoiceContext;
use std::sync::{atomic::Ordering, Arc};

fn release(
    lease: &mut Arc<Lease>,
    route: &background::Route,
    agent: &str,
    started: u64,
    now: u64,
) -> bool {
    if !route.same(lease)
        || route.is_ble()
        || lease.agent != agent
        || lease.selected_at == 0
        || lease.selected_at > started
        || lease.selected_at <= lease.cleared_at
        || now
            .checked_sub(lease.observed_at)
            .is_none_or(|age| age >= 8000)
    {
        return false;
    }
    // This also invalidates the worker's pointer check if it raced the event.
    let selected = Arc::make_mut(lease);
    selected.selected_at = 0;
    selected.exact_voice = false;
    true
}

pub(crate) fn current(context: &DeviceVoiceContext) {
    if !background::awaiting_usb_handoff()
        || context.cancelled.load(Ordering::Acquire)
        || context.utterance_id.is_empty()
    {
        return;
    }
    let Some(usb) = background::manager() else {
        return;
    };
    let Ok(Some(route)) = background::Route::current(usb) else {
        return;
    };
    if route.board != context.board_device_id || route.boot != context.boot_id {
        return;
    }
    match (&context.wireless_route, route.connection) {
        (None, Some(id)) if !route.is_ble() && context.connection_id == id.to_string() => {}
        (Some(wifi), None) if wifi.is_current() => {}
        _ => return,
    }
    let now = current_timestamp_ms();
    let started = now.saturating_sub(context.started_at.elapsed().as_millis() as u64);
    let Ok(mut slot) = LATEST.lock() else { return };
    if slot
        .as_mut()
        .is_some_and(|lease| release(lease, &route, &context.target.agent_id, started, now))
    {
        background::require_renderer_for_input();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_late_submit_cannot_release_newer_or_foreign_manual_selections() {
        let mut route = background::Route {
            board: "b".into(),
            boot: "boot".into(),
            connection: Some(7),
            pairing: 0,
        };
        let mut lease = Arc::new(Lease {
            board: "b".into(),
            boot: "boot".into(),
            connection: Some(7),
            pairing: 0,
            agent: "codex".into(),
            stream: "s".into(),
            cursor: 5,
            observed_at: 1100,
            background_since: Some(500),
            cleared_at: 1,
            selected_at: 1020,
            exact_voice: true,
            exact_ble: false,
            payload: serde_json::json!({"sessionId":"first"}),
        });
        let prior = lease.clone();
        assert!(!release(&mut lease, &route, "codex", 1010, 1200));
        assert!(!release(&mut lease, &route, "other", 1030, 1200));
        assert!(!release(&mut lease, &route, "codex", 1030, 9100));
        route.connection = Some(8);
        assert!(!release(&mut lease, &route, "codex", 1030, 1200));
        route.connection = Some(7);
        assert!(release(&mut lease, &route, "codex", 1030, 1200));
        assert!(!release(&mut lease, &route, "codex", 1030, 1201));
        assert!(!Arc::ptr_eq(&prior, &lease));
        assert!(!lease.exact_voice);
        assert_eq!(lease.cleared_at, 1);
    }
}
