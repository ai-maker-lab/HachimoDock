//! Only the worker may probe the board or read the profile. The tray checks
//! the last verified scope and requests a probe without blocking the event loop.
use super::{
    current_timestamp_ms, display, lan_agent, p4_session_update_gate, Lease, UsbSerialManager,
    LATEST,
};
use crate::{
    agent_session_feed::{native_snapshot, renderer_present},
    P4SessionBinding,
};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

static USB: OnceLock<UsbSerialManager> = OnceLock::new();
static CLOCK: super::wake::Clock = super::wake::Clock::new();
static INPUT: AtomicBool = AtomicBool::new(false);
static INHERITED: AtomicBool = AtomicBool::new(false);
static REQUESTED: Mutex<Option<Instant>> = Mutex::new(None);
static OWNER: Mutex<Option<Owner>> = Mutex::new(None);
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);
const GRACE: Duration = Duration::from_secs(12);
const VERIFIED: Duration = Duration::from_secs(6);
pub(super) const MANUAL_MS: u64 = 300_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Route {
    pub(super) board: String,
    pub(super) boot: String,
    pub(super) connection: Option<u64>,
    pub(super) pairing: u64,
}

impl Route {
    pub(super) fn current(usb: &UsbSerialManager) -> Result<Option<Self>, ()> {
        let link = usb.link_status();
        if link.connected {
            return Self::direct(link).map(Some).ok_or(());
        }
        let pairing = lan_agent::component_events::pairing_revision();
        Ok(usb.paired_wifi_identity().map(|(board, boot)| Self {
            board,
            boot,
            connection: None,
            pairing,
        }))
    }

    pub(super) fn same(&self, lease: &Lease) -> bool {
        self.board == lease.board
            && self.boot == lease.boot
            && self.connection == lease.connection
            && self.pairing == lease.pairing
    }

    fn input_origin(&self, payload: &Value) -> bool {
        let Some(id) = self.connection else {
            return false;
        };
        if self.board.is_empty()
            || self.boot.is_empty()
            || payload["boardDeviceId"] != self.board
            || payload.get("bootId").is_some_and(|boot| boot != &self.boot)
        {
            return false;
        }
        let generation = id.to_string();
        if self.is_ble() {
            // P4 session buttons omit bootId on the wire. The authenticated
            // BLE generation and the matching lease pin this connection's boot.
            return payload.get("_nativeUsbScope").is_none()
                && payload["_nativeBleGeneration"].as_str() == Some(generation.as_str());
        }
        let scope = &payload["_nativeUsbScope"];
        payload.get("_nativeBleGeneration").is_none()
            && scope["boardDeviceId"] == self.board
            && scope["bootId"] == self.boot
            && scope["connectionId"].as_str() == Some(generation.as_str())
    }

    pub(super) fn selected(&self) -> Option<String> {
        if self.is_ble() && !display::configured_ble_target(&self.board) {
            return None;
        }
        match self.connection {
            Some(_) => super::bound_agent(&self.board),
            None => super::paired_agent(&self.board),
        }
    }

    fn confirms(&self, receipt: &Value, agent: &str) -> bool {
        receipt["ok"] == true
            && receipt["boardDeviceId"] == self.board
            && receipt["bootId"] == self.boot
            && receipt["runtime"]["currentSessionAgent"] == agent
    }

    pub(super) fn proof(&self, usb: &UsbSerialManager, agent: &str) -> Option<()> {
        let receipt = match self.connection {
            Some(id) => usb.follow_observation(&self.board, id).ok()?,
            None => lan_agent::observe_follow(usb, &self.board, &self.boot).ok()?,
        };
        self.confirms(&receipt, agent).then_some(())
    }

    // BLE reads the existing renderer selection for filtering only.
    fn exact_target(&self) -> Option<P4SessionBinding> {
        let binding = if self.connection.is_some() {
            crate::p4_session_binding().lock().ok()?.clone()
        } else {
            lan_agent::voice_target(&self.board, &self.boot)?
        };
        (binding.board_device_id == self.board && !binding.session_id.is_empty()).then_some(binding)
    }

    fn requires_exact_voice(&self, agent: &str, cards: bool) -> bool {
        // Wi-Fi PTT verifies the selector even for an empty queue. USB can
        // also use a current-composer-only adapter without an exact target.
        !self.is_ble()
            && (self.connection.is_none()
                || (cards && !crate::agent_uses_current_composer_only(agent)))
            && crate::voice_engine::authorized(
                &self.board,
                &self.boot,
                &self.connection.map(|id| id.to_string()).unwrap_or_default(),
                agent,
            )
    }
}

struct Owner {
    route: Route,
    agent: String,
    since: Instant,
    checked: Option<Instant>,
    follow: Option<Instant>,
    verified: Option<Arc<Lease>>,
}

impl Owner {
    fn lost_evidence(&mut self) {
        if self.route.is_ble() || self.agent == "antigravity" {
            self.checked = None;
            self.verified = None;
        }
    }
}

struct Pending {
    route: Route,
    agent: String,
    id: String,
    at: u64,
}

pub(super) fn invalidate() {
    if let Ok(mut slot) = OWNER.lock() {
        if slot.take().is_some() && !renderer_present() {
            crate::agent_session_feed::lease_changed();
        }
    }
    if let Ok(mut slot) = PENDING.lock() {
        *slot = None;
    }
}

pub(super) fn agent() -> Option<String> {
    OWNER.lock().ok()?.as_ref().map(|s| s.agent.clone())
}

// The feed only previews a projection in memory. No disk, transport or
// permission lookup here. The worker repeats all admission checks after wake.
// False means the matching snapshot or its post-scan cursor is not ready.
pub(crate) fn notify_change(agent: &str) -> bool {
    if renderer_present() || INPUT.load(Ordering::Acquire) || agent == "antigravity" {
        return true;
    }
    let Some(route) = OWNER.try_lock().ok().and_then(|s| {
        s.as_ref()
            .filter(|s| {
                s.agent == agent
                    && s.follow
                        .is_some_and(|at| at.elapsed() < Duration::from_secs(12))
            })
            .map(|s| s.route.clone())
    }) else {
        return true;
    };
    let Some(snapshot) = native_snapshot(agent) else {
        return false;
    };
    if snapshot.rows.is_empty() {
        return false;
    }
    let prior = latest().filter(|l| route.same(l) && l.agent == agent);
    let exact = route.exact_target();
    let Some(next) = super::presentation::project(
        &route,
        agent,
        &snapshot,
        prior.as_deref(),
        exact.as_ref(),
        current_timestamp_ms(),
    ) else {
        return false;
    };
    if super::wake::changed(prior.as_ref().map(|l| &l.payload), &next.payload) {
        CLOCK.notify();
    }
    true
}

pub(crate) fn require_renderer_for_input() {
    if !renderer_present() {
        INPUT.store(true, Ordering::Release);
    }
}

pub(crate) fn renderer_gone() {
    INHERITED.store(true, Ordering::Release);
    if let Ok(mut owner) = OWNER.lock() {
        if let Some(s) = owner.as_mut() {
            s.since = Instant::now();
        }
    }
    CLOCK.notify();
}

pub(crate) fn renderer_ready() {
    INPUT.store(false, Ordering::Release);
    if let Ok(mut requested) = REQUESTED.lock() {
        *requested = None;
    }
}

pub(super) fn renderer_bound() {
    if let Ok(mut pending) = PENDING.lock() {
        *pending = None;
    }
    INHERITED.store(false, Ordering::Release);
}

pub(super) fn awaiting_usb_handoff() -> bool {
    !renderer_present() || INHERITED.load(Ordering::Acquire)
}

pub(super) fn latest() -> Option<Arc<Lease>> {
    LATEST.lock().ok()?.clone()
}

pub(super) fn checked_ble_owner(route: &Route, agent: &str) -> bool {
    !INPUT.load(Ordering::Acquire)
        && PENDING.try_lock().is_ok_and(|p| p.is_none())
        && OWNER.try_lock().is_ok_and(|owner| {
            owner.as_ref().is_some_and(|s| {
                s.route == *route
                    && s.agent == agent
                    && s.checked.is_some_and(|at| at.elapsed() < VERIFIED)
            })
        })
}

pub(super) fn manager() -> Option<&'static UsbSerialManager> {
    USB.get()
}

pub(crate) fn usb_target_current(board: &str, agent: &str, session: &str) -> bool {
    if !awaiting_usb_handoff() || session.is_empty() {
        return true;
    }
    if INPUT.load(Ordering::Acquire) || !PENDING.lock().is_ok_and(|p| p.is_none()) {
        return false;
    }
    let Some(usb) = USB.get() else { return false };
    let link = usb.status();
    latest().is_some_and(|lease| {
        lease.exact_voice
            && lease.board == board
            && lease.agent == agent
            && lease.payload["sessionId"] == session
            && link.connected
            && link.board_device_id == board
            && link.boot_id == lease.boot
            && lease
                .connection
                .is_some_and(|id| id.to_string() == link.connection_id)
            && current_timestamp_ms()
                .checked_sub(lease.observed_at)
                .is_some_and(|age| age < 8000)
    })
}

// Cache at most one board-confirmed selection during the rebuild. An encoder
// direction alone cannot identify a session, so it never creates a target.
pub(crate) fn usb_input(payload: &Value) {
    if renderer_present() && !INHERITED.load(Ordering::Acquire) {
        return;
    }
    require_renderer_for_input();
    let Some(usb) = USB.get() else { return };
    let Ok(Some(route)) = Route::current(usb) else {
        return;
    };
    let Some(lease) = latest() else { return };
    let now = current_timestamp_ms();
    if !route.same(&lease)
        || !route.input_origin(payload)
        || !route.available(usb)
        || payload.get("agentId").is_some_and(|a| a != &lease.agent)
        || now
            .checked_sub(lease.observed_at)
            .is_none_or(|age| age >= 8000)
    {
        return;
    }
    let id = match payload["action"].as_str() {
        Some("session_clear") => String::new(),
        Some("session_next" | "session_previous") => {
            let Some(id) = payload["sessionId"].as_str() else {
                return;
            };
            if id.is_empty()
                || !lease.payload["sessions"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|r| r["id"] == id))
            {
                return;
            }
            id.into()
        }
        _ => return,
    };
    if let Ok(mut slot) = PENDING.lock() {
        *slot = Some(Pending {
            route,
            agent: lease.agent.clone(),
            id,
            at: now,
        });
    }
}

pub(crate) fn resume(agent: &str) -> Option<Value> {
    let route = Route::current(USB.get()?).ok()??;
    let lease = latest()?;
    if agent != lease.agent || !route.same(&lease) {
        return None;
    }
    let now = current_timestamp_ms();
    let mut cleared = lease.cleared_at;
    let mut selected = if now
        .checked_sub(lease.observed_at)
        .is_some_and(|age| age < 8000)
    {
        lease.selected_at
    } else {
        0
    };
    let mut id = lease.payload["sessionId"].as_str()?;
    let pending = PENDING.lock().ok()?;
    if let Some(input) = pending.as_ref().filter(|p| {
        p.route == route
            && p.agent == agent
            && now.checked_sub(p.at).is_some_and(|age| age < 15_000)
    }) {
        if input.id.is_empty() {
            cleared = input.at;
            selected = 0;
        } else {
            id = &input.id;
            selected = input.at;
        }
    }
    if now.checked_sub(selected).is_none_or(|age| age >= MANUAL_MS) {
        selected = 0;
    }
    if selected == 0 && cleared == 0 {
        return None;
    }
    Some(
        json!({"agentId":agent,"boardDeviceId":route.board,"bootId":route.boot,
        "connectionId":route.connection.map(|n|n.to_string()).unwrap_or_default(),"streamId":lease.stream,
        "sessionId":if selected>0 {id} else {"auto"},"selectedAt":selected,"clearedAt":cleared}),
    )
}

pub(crate) fn can_release_renderer() -> bool {
    if INPUT.load(Ordering::Acquire) {
        return false;
    }
    let Some(usb) = USB.get() else { return false };
    let Ok(route) = Route::current(usb) else {
        return false;
    };
    let Some(route) = route else { return true };
    if !route.available(usb) || !crate::device_bindings::background_allowed(&route.board) {
        return false;
    }
    let present = renderer_present();
    if present {
        if let Ok(mut at) = REQUESTED.lock() {
            *at = Some(Instant::now());
        }
    }
    let Ok(owner) = OWNER.lock() else {
        return false;
    };
    let Some(s) = owner.as_ref().filter(|s| s.route == route) else {
        return !present;
    };
    if present {
        if s.agent == "antigravity" {
            return s.checked.is_some_and(|at| at.elapsed() < VERIFIED)
                && display::cardless_current(&route, true);
        }
        return s.checked.is_some_and(|at| at.elapsed() < VERIFIED)
            && latest().is_some_and(|l| {
                route.same(&l)
                    && l.agent == s.agent
                    && l.background_since.is_some()
                    && s.verified.as_ref().is_some_and(|old| {
                        old.stream == l.stream
                            && old.cleared_at == l.cleared_at
                            && old.selected_at == l.selected_at
                            && old.exact_voice == l.exact_voice
                            && old.exact_ble == l.exact_ble
                            && old.payload["sessionId"] == l.payload["sessionId"]
                            && old.payload["title"] == l.payload["title"]
                    })
                    && current_timestamp_ms()
                        .checked_sub(l.observed_at)
                        .is_some_and(|age| age < 7000)
            });
    }
    s.checked
        .map_or_else(|| s.since.elapsed() < GRACE, |at| at.elapsed() < VERIFIED)
}

fn prepare(usb: &UsbSerialManager, route: &Route) -> Option<()> {
    let agent = route.selected()?;
    let cardless = agent == "antigravity";
    let (probe, verified) = {
        let mut current = OWNER.lock().ok()?;
        if current
            .as_ref()
            .is_none_or(|s| s.route != *route || s.agent != agent)
        {
            if !renderer_present() {
                crate::agent_session_feed::lease_changed();
            }
            *current = Some(Owner {
                route: route.clone(),
                agent: agent.clone(),
                since: Instant::now(),
                checked: None,
                follow: None,
                verified: None,
            });
        }
        let s = current.as_ref()?;
        (
            s.follow
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(12)),
            s.checked.is_some(),
        )
    };
    let present = renderer_present();
    let prior = latest().filter(|l| route.same(l) && l.agent == agent);
    if present && !cardless && prior.as_ref().is_none_or(|l| l.background_since.is_none()) {
        return None;
    }
    if !route.available(usb)
        || usb.transfer_in_progress()
        || usb.is_capture_active()
        || crate::firmware_rollback::update_in_progress()
    {
        return None;
    }
    if probe {
        route.proof(usb, &agent)?;
        let mut guard = OWNER.lock().ok()?;
        let owner = guard
            .as_mut()
            .filter(|s| s.route == *route && s.agent == agent)?;
        owner.follow = Some(Instant::now());
    }
    let _gate = p4_session_update_gate().try_lock().ok()?;
    if present != renderer_present()
        || INPUT.load(Ordering::Acquire)
        || Route::current(usb).ok()?.as_ref() != Some(route)
        || !route.available(usb)
        || route.selected()? != agent
        || usb.transfer_in_progress()
        || usb.is_capture_active()
        || crate::firmware_rollback::update_in_progress()
    {
        return None;
    }
    let current = latest().filter(|l| route.same(l) && l.agent == agent);
    if !matches!((&prior, &current), (None, None))
        && !prior
            .as_ref()
            .zip(current.as_ref())
            .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
    {
        return None;
    }
    let snapshot = native_snapshot(&agent)?;
    if cardless {
        // The Bridge publishes Antigravity at source scope. The native
        // forwarder already owns speech/state; a session write is destructive.
        if !snapshot.rows.is_empty() || !display::cardless_current(route, present || !verified) {
            return None;
        }
        return checked(route, &agent, None);
    }
    let exact = route.exact_target();
    let next = super::presentation::project(
        route,
        &agent,
        &snapshot,
        prior.as_deref(),
        exact.as_ref(),
        current_timestamp_ms(),
    )?;
    if exact.is_none() && route.requires_exact_voice(&agent, next.payload["displayEnabled"] == true)
    {
        require_renderer_for_input();
        return None;
    }
    // Match the normal four-second heartbeat for stable cards. The firmware
    // clears speech bubbles on an empty queue, so USB must not repeat an
    // unchanged empty result just because fresh evidence came in.
    let unchanged = prior
        .as_ref()
        .filter(|p| p.payload == next.payload && p.stream == next.stream);
    let skip = unchanged.is_some_and(|old| {
        (route.connection.is_some() && next.payload["count"] == 0)
            || next.observed_at.saturating_sub(old.observed_at) < 3500
    });
    if !present {
        match route.connection {
            Some(generation) => {
                let tx = usb
                    .check_session_follow_target(
                        &route.board,
                        &agent,
                        &generation.to_string(),
                        &route.boot,
                    )
                    .ok()?;
                if !skip {
                    usb.send_session_current_for_connection(&route.board, tx, &next.payload)
                        .ok()?;
                }
            }
            None if skip => {}
            None => lan_agent::publish_background_sessions(
                usb,
                &route.board,
                &route.boot,
                &agent,
                &next.payload,
                exact.as_ref(),
            )?,
        }
        if renderer_present()
            || (route.is_ble()
                && (!route.available(usb) || Route::current(usb).ok()?.as_ref() != Some(route)))
        {
            return None;
        }
    }
    if !present && (!skip || (route.connection.is_some() && next.payload["count"] == 0)) {
        if renderer_present() || INPUT.load(Ordering::Acquire) {
            return None;
        }
        let mut slot = LATEST.lock().ok()?;
        if slot
            .as_ref()
            .is_some_and(|l| route.same(l) && !prior.as_ref().is_some_and(|p| Arc::ptr_eq(l, p)))
        {
            return None;
        }
        *slot = Some(Arc::new(next));
    }
    checked(route, &agent, if present { prior } else { None })
}

fn checked(route: &Route, agent: &str, prior: Option<Arc<Lease>>) -> Option<()> {
    let mut guard = OWNER.lock().ok()?;
    let owner = guard
        .as_mut()
        .filter(|s| s.route == *route && s.agent == agent)?;
    let first_ble = route.is_ble() && owner.checked.is_none();
    owner.checked = Some(Instant::now());
    owner.verified = prior;
    drop(guard);
    if first_ble && !renderer_present() {
        crate::agent_session_feed::bridge_changes::binding_changed();
    }
    Some(())
}

fn tick(usb: &UsbSerialManager) {
    let present = renderer_present();
    if present {
        let _ = super::refresh(usb);
        if !REQUESTED
            .lock()
            .is_ok_and(|at| at.is_some_and(|t| t.elapsed() < Duration::from_secs(22)))
        {
            return;
        }
    }
    let Ok(Some(route)) = Route::current(usb) else {
        invalidate();
        if !present {
            if let Ok(mut slot) = LATEST.lock() {
                *slot = None;
            }
        }
        return;
    };
    if prepare(usb, &route).is_none() {
        if let Ok(mut owner) = OWNER.lock() {
            if let Some(s) = owner.as_mut().filter(|s| s.route == route) {
                // Do not release on an earlier successful probe after a lost
                // receipt, ownership change or failed BLE write.
                s.lost_evidence();
            }
        }
        if present {
            return;
        }
        // Missing permissions, legacy firmware, or an unconfirmed agent
        // require a renderer. A bootstrapping feed gets a bounded grace.
        if !OWNER
            .lock()
            .is_ok_and(|s| s.as_ref().is_some_and(|o| o.route == route))
        {
            require_renderer_for_input();
        }
    }
}

pub(super) fn start(usb: UsbSerialManager) {
    let _ = USB.set(usb.clone());
    std::thread::spawn(move || loop {
        tick(&usb);
        CLOCK.wait();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_an_input_from_the_same_native_link_can_be_recovered() {
        let mut route = Route {
            board: "p4-a".into(),
            boot: "one".into(),
            connection: Some(7),
            pairing: 0,
        };
        let wired = json!({"boardDeviceId":"p4-a","_nativeUsbScope":{
            "boardDeviceId":"p4-a","bootId":"one","connectionId":"7"
        }});
        assert!(route.input_origin(&wired));
        assert!(!route.input_origin(&json!({"boardDeviceId":"p4-a"})));
        for key in ["boardDeviceId", "bootId", "connectionId"] {
            let mut stale = wired.clone();
            stale["_nativeUsbScope"][key] = json!("other");
            assert!(!route.input_origin(&stale));
        }
        let generation = crate::ble_transport::BLE_GENERATION_BIT | 1;
        let mut ble = json!({"boardDeviceId":"p4-a","_nativeBleGeneration":generation.to_string()});
        assert!(!route.input_origin(&ble));
        route.connection = Some(generation);
        assert!(!route.input_origin(&wired));
        assert!(route.input_origin(&ble));
        for (key, value) in [
            ("_nativeUsbScope", wired["_nativeUsbScope"].clone()),
            ("boardDeviceId", json!("p4-b")),
            ("bootId", json!("two")),
            ("_nativeBleGeneration", json!(generation)),
            ("_nativeBleGeneration", Value::Null),
        ] {
            let mut stale = ble.clone();
            stale[key] = value;
            assert!(!route.input_origin(&stale));
        }
        ble["bootId"] = json!("one");
        route.connection = Some(generation + 1);
        assert!(!route.input_origin(&ble));
        route.connection = None;
        assert!(!route.input_origin(&ble));
    }
    #[test]
    fn lost_receipt_invalidates_the_previous_admission() {
        for (connection, agent) in [
            (Some(crate::ble_transport::BLE_GENERATION_BIT | 1), "codex"),
            (Some(8), "antigravity"),
            (None, "antigravity"),
        ] {
            let mut owner = Owner {
                route: Route {
                    board: "p4-a".into(),
                    boot: "one".into(),
                    connection,
                    pairing: 0,
                },
                agent: agent.into(),
                since: Instant::now(),
                checked: Some(Instant::now()),
                follow: None,
                verified: None,
            };
            assert!(!owner.route.confirms(&Value::Null, agent));
            owner.lost_evidence();
            assert!(owner.checked.is_none() && owner.verified.is_none());
        }
    }

    #[test]
    fn follow_receipt_must_confirm_agent_board_and_boot() {
        let route = Route {
            board: "p4-a".into(),
            boot: "one".into(),
            connection: Some(1),
            pairing: 0,
        };
        let valid = json!({"ok":true,"boardDeviceId":"p4-a","bootId":"one","runtime":{"currentSessionAgent":"codex"}});
        assert!(route.confirms(&valid, "codex"));
        assert!(!route.confirms(&valid, "other"));
        for field in ["boardDeviceId", "bootId", "runtime", "ok"] {
            let mut wrong = valid.clone();
            wrong[field] = Value::Null;
            assert!(!route.confirms(&wrong, "codex"));
        }
    }
}
