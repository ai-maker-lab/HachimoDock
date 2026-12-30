//! Foreground component input. The activity source exposes a single aggregate
//! count. Text is a separate, explicit panel submission and is never replayed.
use crate::lan_agent::widget_data::{Route, Target};
use crate::usb_serial::UsbSerialManager;
use serde_json::{json, Value};
use std::{
    sync::{Mutex, TryLockError},
    thread,
    time::{Duration, Instant},
};

#[cfg(any(windows, test))]
pub(crate) mod windows_activity;
pub(crate) mod keyboard_view;

#[cfg(windows)]
fn system_counter() -> bool {
    windows_activity::available()
}
#[cfg(not(windows))]
fn system_counter() -> bool {
    cfg!(target_os = "macos")
}

const STALE: &str = "组件或连接已变化，请在设备上打开对应组件后刷新状态";
const BUSY: &str = "请连接设备，并等待当前的设备传输完成后刷新状态";
const HEARTBEAT: Duration = Duration::from_secs(2);
const EXPIRE: Duration = Duration::from_secs(7);
const DISCOVERY: Duration = Duration::from_millis(900);
// Focused main-window events use a reserved prefix in the existing
// R355 text mailbox. No background activity is ever converted to key names.
const KEY_TAG: &str = "\tHACHI-KEY/1\t";

fn valid_key(name: &str) -> bool {
    let mut code = name;
    for modifier in ["ctrl+", "alt+", "shift+", "meta+"] {
        code = code.strip_prefix(modifier).unwrap_or(code);
    }
    let one_digit = |s: &str| s.len() == 1 && s.as_bytes()[0].is_ascii_digit();
    code.strip_prefix("Key")
        .is_some_and(|s| s.len() == 1 && s.as_bytes()[0].is_ascii_uppercase())
        || code.strip_prefix("Digit").is_some_and(one_digit)
        || code.strip_prefix("Numpad").is_some_and(one_digit)
        || matches!(
            code,
            "ArrowUp"
                | "ArrowDown"
                | "ArrowLeft"
                | "ArrowRight"
                | "Enter"
                | "Space"
                | "Backspace"
                | "Delete"
                | "Home"
                | "End"
                | "PageUp"
                | "PageDown"
                | "Insert"
                | "F1"
                | "F2"
                | "F3"
                | "F4"
                | "F5"
                | "F6"
                | "F7"
                | "F8"
                | "F9"
                | "F10"
                | "F11"
                | "F12"
                | "NumpadAdd"
                | "NumpadSubtract"
                | "NumpadMultiply"
                | "NumpadDivide"
                | "NumpadDecimal"
                | "NumpadEnter"
                | "Minus"
                | "Equal"
                | "BracketLeft"
                | "BracketRight"
                | "Backslash"
                | "Semicolon"
                | "Quote"
                | "Comma"
                | "Period"
                | "Slash"
                | "Backquote"
        )
}

#[derive(Clone, PartialEq, Eq)]
struct Binding {
    route: Route,
    widget: String,
    session: u32,
    flags: u8,
}

impl Binding {
    fn automatic(&self) -> bool {
        self.flags & 1 != 0
    }

    fn board(&self) -> &str {
        match &self.route {
            Route::Usb { board, .. } | Route::Wifi { board, .. } => board,
        }
    }

    fn matches(&self, widget: &str, board: &str) -> bool {
        self.widget == widget && (board.is_empty() || self.board() == board)
    }

    fn from_receipt(route: &Route, widget: &str, reply: &Value) -> Result<Self, String> {
        let flags = reply["flags"]
            .as_u64()
            .filter(|n| (1..=3).contains(n))
            .ok_or(STALE)? as u8;
        let session = reply["session"]
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n != 0)
            .ok_or(STALE)?;
        if reply["ok"] != true {
            return Err(STALE.into());
        }
        Ok(Self {
            route: route.clone(),
            widget: widget.into(),
            flags,
            session,
        })
    }

    fn message(&self, input: Input<'_>) -> Result<Value, String> {
        let mut data = envelope(&self.widget);
        data["session"] = self.session.into();
        match input {
            Input::Pulse(count) if self.flags & 1 != 0 && count <= 8 => {
                data["kind"] = "activity".into();
                data["count"] = count.into();
            }
            Input::Key(name) if self.flags & 2 != 0 && valid_key(name) => {
                data["kind"] = "text".into();
                data["text"] = format!("{KEY_TAG}{name}").into();
            }
            Input::Text(text) if self.flags & 2 != 0 => {
                if text.starts_with(KEY_TAG) {
                    return Err("文字开头与键位标识冲突，请修改后发送".into());
                }
                if text.is_empty()
                    || text.len() > 192
                    || text
                        .bytes()
                        .any(|b| (b < 32 && b != b'\t' && b != b'\n') || b == 127)
                {
                    return Err("请输入 1 至 192 字节的有效文字，可包含换行和制表符".into());
                }
                data["kind"] = "text".into();
                data["text"] = text.into();
            }
            _ => return Err("当前组件未开放此类输入".into()),
        }
        Ok(data)
    }

    fn send(
        &self,
        usb: &UsbSerialManager,
        target: &Target,
        input: Input<'_>,
    ) -> Result<(), String> {
        if target.route != self.route {
            return Err(STALE.into());
        }
        let reply = target.desktop_input(usb, &self.message(input)?)?;
        self.confirm(&reply)
    }

    fn confirm(&self, reply: &Value) -> Result<(), String> {
        if reply["ok"] != true && reply["flags"].as_u64().unwrap_or(0) > 0 {
            return Err("组件尚未处理完上次输入，请稍后刷新再试".into());
        }
        if Self::from_receipt(&self.route, &self.widget, reply)? != *self {
            return Err(STALE.into());
        }
        Ok(())
    }
}

fn envelope(widget: &str) -> Value {
    json!({"requestId":uuid::Uuid::new_v4().simple().to_string(),"widgetId":widget})
}

fn probe(
    route: &Route,
    widget: &str,
    send: impl FnOnce(&Value) -> Result<Value, String>,
) -> Result<Binding, String> {
    let mut data = envelope(widget);
    data["kind"] = "probe".into();
    Binding::from_receipt(route, widget, &send(&data)?)
}

// Bind only an activity-capable foreground guest. A probe alone never lights the
// connected badge: the same session must also accept a silent heartbeat.
fn discover(
    route: &Route,
    widget: &str,
    mut send: impl FnMut(&Value) -> Result<Value, String>,
) -> Result<Binding, String> {
    if !crate::component_extension::valid_id(widget) {
        return Err(STALE.into());
    }
    let link = probe(route, widget, &mut send)?;
    if !link.automatic() {
        return Err(STALE.into());
    }
    link.confirm(&send(&link.message(Input::Pulse(0))?)?)?;
    Ok(link)
}

enum Input<'a> {
    Pulse(u8),
    Text(&'a str),
    Key(&'a str),
}

// This lock only serializes input, not transfers or the UI. A pending send
// finishes before stop returns, and a stale worker cannot follow a new owner.
struct Controller {
    panel: Option<Binding>,
    following: Option<Binding>,
    generation: u64,
    keys: Option<KeySession>,
}

// A ticket pins an observed foreground mailbox. It never substitutes for
// checking the component's explicit key declaration and installed revision.
struct KeySession {
    ticket: String,
    owner: Binding,
}
static CONTROL: Mutex<Controller> = Mutex::new(Controller {
    panel: None,
    following: None,
    generation: 0,
    keys: None,
});

impl Controller {
    fn bind_keys(&mut self, owner: &Binding) {
        self.keys = (owner.flags & 2 != 0).then(|| KeySession {
            ticket: uuid::Uuid::new_v4().simple().to_string(),
            owner: owner.clone(),
        });
    }

    fn key_status(&self, link: Option<&Binding>, board: &str, running: bool) -> Value {
        let mut result = status(link, running);
        if let Some(keys) = &self.keys {
            if !board.is_empty() && board == keys.owner.board() && Some(&keys.owner) == link {
                result["keySession"] = keys.ticket.as_str().into();
            }
        }
        result
    }

    fn key_owner(&self, widget: &str, board: &str, ticket: &str) -> Result<&Binding, String> {
        let keys = self.keys.as_ref().ok_or(STALE)?;
        if board.is_empty()
            || keys.ticket != ticket
            || !keys.owner.matches(widget, board)
            || (self.following.as_ref() != Some(&keys.owner)
                && self.panel.as_ref() != Some(&keys.owner))
        {
            return Err(STALE.into());
        }
        Ok(&keys.owner)
    }

    fn release_follower(&mut self) {
        if self.keys.as_ref().map(|k| &k.owner) == self.following.as_ref() {
            self.keys = None;
        }
        self.following = None;
    }

    fn adopt(&mut self, ticket: u64, link: Binding) -> Option<u64> {
        if self.generation != ticket || self.following.is_some() || !link.automatic() {
            return None;
        }
        self.generation = ticket.wrapping_add(1);
        self.bind_keys(&link);
        self.following = Some(link);
        Some(self.generation)
    }
}

fn try_discover(usb: &UsbSerialManager) -> Option<u64> {
    let ticket = {
        let ctl = CONTROL.try_lock().ok()?;
        if ctl.following.is_some() {
            return None;
        }
        ctl.generation
    };
    if usb.transfer_in_progress()
        || crate::component_audio::voice_busy()
        || crate::component_audio::active_for_exit()
    {
        return None;
    }
    let target = Target::current(usb).filter(|t| t.desktop_input_supported)?;
    // Do not hold the panel lock during background discovery. A concurrent
    // manual start has priority, even if that session has since been stopped.
    let widget = target.desktop_input_widget(usb)?;
    let link = discover(&target.route, &widget, |data| {
        target.desktop_input(usb, data)
    })
    .ok()?;
    CONTROL.lock().ok()?.adopt(ticket, link)
}

pub(crate) fn start(usb: UsbSerialManager) -> std::io::Result<()> {
    thread::Builder::new()
        .name("component-auto-input".into())
        .spawn(move || loop {
            if let Some(generation) = try_discover(&usb) {
                follow(usb.clone(), generation);
            } else {
                // Paired R355 exposes its foreground candidate via a larger
                // panel response. Only poll while unbound and at half the USB rate.
                thread::sleep(if usb.link_status().connected {
                    DISCOVERY
                } else {
                    DISCOVERY * 2
                });
            }
        })?;
    Ok(())
}

fn status(link: Option<&Binding>, running: bool) -> Value {
    let transport = link.map(|l| match l.route {
        Route::Usb { .. } => "usb",
        Route::Wifi { .. } => "wifi",
    });
    json!({"flags":link.map_or(0,|l|l.flags),"transport":transport.unwrap_or(""),
           "running":running,"systemCounter":system_counter()})
}

// Never wait behind another input or resolve a new owner for a pending key.
// Window getters may synchronously dispatch to the UI thread: call them only
// outside CONTROL and outside all USB / paired-network locks.
pub(crate) fn send_key(
    usb: &UsbSerialManager,
    widget: &str,
    board: &str,
    name: Option<&str>,
    expected_session: Option<&str>,
    focused: impl Fn() -> bool,
) -> Result<Value, String> {
    let ticket = expected_session.ok_or(STALE)?;
    let code = name.filter(|code| valid_key(code)).ok_or(STALE)?;
    if !focused() {
        return Err(STALE.into());
    }
    {
        // The anonymous counter may be writing a pulse. No key went on
        // the wire, so drop this one without tearing down a healthy link.
        let ctl = match CONTROL.try_lock() {
            Ok(ctl) => ctl,
            Err(TryLockError::WouldBlock) => return Ok(json!({"keyBusy":true})),
            Err(TryLockError::Poisoned(_)) => return Err(BUSY.into()),
        };
        ctl.key_owner(widget, board, ticket)?;
    }
    let target = Target::current(usb)
        .filter(|t| t.desktop_input_supported)
        .ok_or(BUSY)?;
    if !focused() {
        return Err(STALE.into());
    }
    let ctl = match CONTROL.try_lock() {
        Ok(ctl) => ctl,
        Err(TryLockError::WouldBlock) => return Ok(json!({"keyBusy":true})),
        Err(TryLockError::Poisoned(_)) => return Err(BUSY.into()),
    };
    let owner = ctl.key_owner(widget, board, ticket)?;
    if keyboard_view::foreground_keys_paused() {
        // The subject is rendered by the firmware's protected path during an
        // active lease. Never mirror the same press into the guest text lane.
        return Ok(json!({"keyBusy":true}));
    }
    owner.send(usb, &target, Input::Key(code))?;
    Ok(ctl.key_status(Some(owner), board, ctl.following.as_ref() == Some(owner)))
}

pub(crate) fn command(
    usb: UsbSerialManager,
    widget: String,
    board: String,
    action: String,
    text: Option<String>,
) -> Result<Value, String> {
    if !crate::component_extension::valid_id(&widget) {
        return Err("组件 ID 无效".into());
    }
    let mut ctl = CONTROL.lock().map_err(|_| BUSY)?;
    let following = ctl
        .following
        .as_ref()
        .filter(|l| l.matches(&widget, &board));
    match action.as_str() {
        "status" => return Ok(ctl.key_status(following, &board, following.is_some())),
        "stop" => {
            if following.is_some() {
                ctl.release_follower();
            }
            if ctl
                .keys
                .as_ref()
                .is_some_and(|k| k.owner.matches(&widget, &board))
            {
                ctl.keys = None;
            }
            return Ok(status(None, false));
        }
        "probe" | "start" | "text" | "tap" if !board.is_empty() => {}
        _ => return Err(STALE.into()),
    }
    let target = Target::current(&usb).ok_or(BUSY)?;
    if !matches!(&target.route, Route::Usb{board: b,..}|Route::Wifi{board: b,..} if b == &board) {
        return Err(STALE.into());
    }
    if action == "probe" {
        ctl.panel = None;
        let link = probe(&target.route, &widget, |data| {
            target.desktop_input(&usb, data)
        })?;
        ctl.bind_keys(&link);
        let result = ctl.key_status(Some(&link), &board, ctl.following.as_ref() == Some(&link));
        ctl.panel = Some(link);
        return Ok(result);
    }
    let link = following
        .filter(|l| l.automatic() && matches!(action.as_str(), "tap" | "text"))
        .or(ctl.panel.as_ref())
        .filter(|l| l.matches(&widget, &board))
        .ok_or(STALE)?
        .clone();
    let input = match action.as_str() {
        "start" => Input::Pulse(0),
        "tap" => Input::Pulse(1),
        "text" => Input::Text(text.as_deref().ok_or("未输入文字")?),
        _ => return Err(STALE.into()),
    };
    link.send(&usb, &target, input)?;
    if action == "start" && ctl.following.as_ref() != Some(&link) {
        let generation = ctl.generation.wrapping_add(1);
        thread::Builder::new()
            .name("component-activity".into())
            .spawn(move || follow(usb, generation))
            .map_err(|_| "无法启动按键计数")?;
        ctl.generation = generation;
        ctl.bind_keys(&link);
        ctl.following = Some(link.clone());
    }
    Ok(status(Some(&link), ctl.following.as_ref() == Some(&link)))
}

// CoreGraphics supplies the cumulative key-down count without key codes,
// modifier state, layout, characters, event taps or accessibility callbacks.
#[cfg(target_os = "macos")]
pub(crate) fn counter() -> u32 {
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    }
    unsafe { CGEventSourceCounterForEventType(0, 10) }
}
#[cfg(windows)]
pub(crate) fn counter() -> u32 {
    windows_activity::total()
}
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn counter() -> u32 {
    0
} // Explicit taps from the focused practice field only.

fn pulse(before: u32, now: u32, age: Duration) -> Option<u8> {
    let delta = now.wrapping_sub(before);
    if (1..=128).contains(&delta) {
        Some(delta.min(8) as u8)
    } else if age >= HEARTBEAT {
        Some(0)
    } else {
        None
    }
}

fn follow(usb: UsbSerialManager, generation: u64) {
    #[cfg(windows)]
    let _activity = windows_activity::subscribe();
    let mut last = Instant::now();
    let mut total = counter();
    let interval = Duration::from_millis(if system_counter() { 30 } else { 250 });
    let mut retry = last;
    loop {
        thread::sleep(interval);
        let Ok(mut ctl) = CONTROL.lock() else { return };
        let Some(link) = ctl
            .following
            .as_ref()
            .filter(|_| ctl.generation == generation)
        else {
            return;
        };
        if last.elapsed() >= EXPIRE {
            ctl.release_follower();
            return;
        }
        let current = counter();
        if Instant::now() < retry {
            total = current;
            continue;
        }
        let Some(n) = pulse(total, current, last.elapsed()) else {
            total = current;
            continue;
        };
        // Never replay ambiguous writes or deliver old activity after a route change.
        total = current;
        let Some(target) = Target::current(&usb) else {
            retry = Instant::now() + Duration::from_millis(150);
            continue;
        };
        if !target.desktop_input_supported && link.automatic() {
            ctl.release_follower();
            return;
        }
        match link.send(&usb, &target, Input::Pulse(n)) {
            Ok(()) => last = Instant::now(),
            Err(e) if e == STALE => {
                ctl.release_follower();
                return;
            }
            Err(_) => {
                // Back off on a busy lane; never replay missing counts.
                retry = Instant::now() + Duration::from_millis(150);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn binding(flags: u8) -> Binding {
        Binding {
            route: Route::Usb {
                board: "board".into(),
                connection: 1,
            },
            widget: "demo".into(),
            flags,
            session: 42,
        }
    }

    #[test]
    fn key_tickets_pin_the_observed_mailbox_without_panel_fallback() {
        let mut ctl = Controller {
            panel: None,
            following: None,
            generation: 0,
            keys: None,
        };
        for flags in [1, 2, 3] {
            let owner = binding(flags);
            ctl.panel = Some(owner.clone());
            ctl.bind_keys(&owner);
            let reply = ctl.key_status(Some(&owner), "board", false);
            if flags == 1 {
                assert!(reply.get("keySession").is_none());
                continue;
            }
            let ticket = reply["keySession"].as_str().unwrap();
            assert_eq!(ticket.len(), 32);
            assert!(ctl.key_owner("demo", "board", ticket).is_ok());
            assert!(ctl.key_owner("other", "board", ticket).is_err());
            assert!(ctl.key_owner("demo", "other", ticket).is_err());
            assert!(ctl.key_owner("demo", "", ticket).is_err());
            assert!(ctl.key_owner("demo", "board", "").is_err());
            assert!(ctl
                .key_status(Some(&owner), "", false)
                .get("keySession")
                .is_none());
            for changed in [
                Binding {
                    session: 43,
                    ..owner.clone()
                },
                Binding {
                    flags: 1,
                    ..owner.clone()
                },
                Binding {
                    route: Route::Usb {
                        board: "board".into(),
                        connection: 2,
                    },
                    ..owner.clone()
                },
                Binding {
                    route: Route::Wifi {
                        board: "board".into(),
                        boot: "boot".into(),
                    },
                    ..owner.clone()
                },
            ] {
                ctl.panel = Some(changed.clone());
                assert!(ctl.key_owner("demo", "board", ticket).is_err());
                assert!(ctl
                    .key_status(Some(&changed), "board", false)
                    .get("keySession")
                    .is_none());
            }
        }

        let mut wifi = binding(3);
        wifi.route = Route::Wifi {
            board: "board".into(),
            boot: "a".into(),
        };
        ctl.panel = Some(wifi.clone());
        ctl.adopt(0, wifi.clone()).unwrap();
        let status = ctl.key_status(ctl.following.as_ref(), "board", true);
        let ticket = status["keySession"].as_str().unwrap();
        assert!(ctl.key_owner("demo", "board", ticket).is_ok());
        ctl.release_follower();
        assert!(ctl.key_owner("demo", "board", ticket).is_err());
        wifi.route = Route::Wifi {
            board: "board".into(),
            boot: "b".into(),
        };
        ctl.adopt(1, wifi).unwrap();
        assert!(ctl.key_owner("demo", "board", ticket).is_err());
        assert_ne!(
            ctl.key_status(ctl.following.as_ref(), "board", true)["keySession"],
            ticket
        );
    }

    #[test]
    fn key_delivery_rechecks_window_and_ticket_after_resolution_without_extra_wire_io() {
        use std::cell::Cell;
        let _guard = Target::desktop_input_test_guard();
        let (usb, frames) = UsbSerialManager::desktop_input_test_link(1, 11, 2);
        let board = "p4-001122334455";
        let action = |name: &str| {
            command(
                usb.clone(),
                "demo".into(),
                board.into(),
                name.into(),
                (name == "key").then(|| "KeyA".into()),
            )
        };
        let probe = action("probe").unwrap();
        let ticket = probe["keySession"].as_str().unwrap();
        assert_eq!(probe["running"], false);
        assert!(action("key").is_err());
        let send = |ticket, focused: &dyn Fn() -> bool| {
            send_key(&usb, "demo", board, Some("KeyA"), ticket, focused)
        };
        assert!(send(None, &|| true).is_err());
        assert!(send(Some("expired"), &|| true).is_err());
        assert!(send(Some(ticket), &|| false).is_err());
        {
            let _pulse = CONTROL.lock().unwrap();
            assert_eq!(
                send(Some(ticket), &|| true).unwrap(),
                json!({"keyBusy":true})
            );
        }
        assert_eq!(frames.lock().unwrap().len(), 1);
        let checks = Cell::new(0);
        assert!(send(Some(ticket), &|| {
            assert!(CONTROL.try_lock().is_ok());
            checks.set(checks.get() + 1);
            checks.get() == 1
        })
        .is_err());
        assert_eq!(checks.get(), 2);
        let (next, second_frames) = UsbSerialManager::desktop_input_test_link(2, 11, 2);
        assert!(send_key(&next, "demo", board, Some("KeyA"), Some(ticket), || true).is_err());
        assert!(second_frames.lock().unwrap().is_empty());
        assert_eq!(frames.lock().unwrap().len(), 1);
        let sent = send(Some(ticket), &|| true).unwrap();
        assert_eq!(sent["keySession"], ticket);
        {
            let wire = frames.lock().unwrap();
            assert_eq!(wire.len(), 2);
            assert_eq!(wire[1]["kind"], "text");
            assert_eq!(wire[1]["session"], 11);
            assert_eq!(wire[1]["text"], format!("{KEY_TAG}KeyA"));
            assert!(wire[1].get("keySession").is_none());
        }
        checks.set(0);
        assert!(send(Some(ticket), &|| {
            checks.set(checks.get() + 1);
            if checks.get() == 2 {
                action("stop").unwrap();
            }
            true
        })
        .is_err());
        assert_eq!(checks.get(), 2);
        assert!(send(Some(ticket), &|| true).is_err());
        assert_eq!(frames.lock().unwrap().len(), 2);
        CONTROL.lock().unwrap().panel = None;
    }

    #[test]
    fn automatic_usb_needs_no_panel_but_text_is_explicit_and_sessions_cannot_cross() {
        // This test drives discovery synchronously. No polling worker or real
        // input source is started, and the USB endpoint is always in memory.
        let _guard = Target::desktop_input_test_guard();
        let (text_only, probes) = UsbSerialManager::desktop_input_test_link(1, 11, 2);
        assert!(try_discover(&text_only).is_none());
        let probes = probes.lock().unwrap();
        assert_eq!(probes.len(), 1);
        assert_eq!(probes[0]["kind"], "probe");
        drop(probes);
        let (usb, frames) = UsbSerialManager::desktop_input_test_link(1, 12, 3);
        let board = "p4-001122334455";
        let send = |usb: &UsbSerialManager, widget: &str, action: &str| {
            command(
                usb.clone(),
                widget.into(),
                board.into(),
                action.into(),
                (action == "text").then(|| "explicit".into()),
            )
        };
        usb.with_asset_transfer_guard(|| {
            assert!(try_discover(&usb).is_none());
            Ok(())
        })
        .unwrap();
        assert!(frames.lock().unwrap().is_empty());
        let first = try_discover(&usb).expect("foreground activity");
        assert!(CONTROL.lock().unwrap().panel.is_none());
        assert!(try_discover(&usb).is_none());
        let status = send(&usb, "demo", "status").unwrap();
        assert_eq!(status["running"], true);
        let ticket = status["keySession"].as_str().unwrap();
        assert_eq!(send(&usb, "demo", "status").unwrap()["keySession"], ticket);
        assert!(send(&usb, "other", "status")
            .unwrap()
            .get("keySession")
            .is_none());
        assert_eq!(send(&usb, "other", "status").unwrap()["running"], false);
        assert!(send(&usb, "other", "tap").is_err());
        assert!(send(&usb, "other", "text").is_err());
        assert!(command(
            usb.clone(),
            "demo".into(),
            board.into(),
            "text".into(),
            None
        )
        .is_err());
        assert_eq!(send(&usb, "demo", "tap").unwrap()["transport"], "usb");
        {
            let sent = frames.lock().unwrap();
            assert_eq!(sent.len(), 3);
            assert_eq!(sent[0]["kind"], "probe");
            assert!(sent[0].get("session").is_none());
            assert!(sent[0].get("count").is_none());
            for (count, frame) in sent[1..].iter().enumerate() {
                assert_eq!(frame["kind"], "activity");
                assert_eq!(frame["count"], count);
                assert_eq!(frame["session"], 12);
            }
            assert!(sent
                .iter()
                .all(|v| v["widgetId"] == "demo" && v.get("text").is_none()));
            assert_ne!(sent[0]["requestId"], sent[1]["requestId"]);
            assert_ne!(sent[1]["requestId"], sent[2]["requestId"]);
        }
        send(&usb, "demo", "text").unwrap();
        {
            let sent = frames.lock().unwrap();
            assert_eq!(sent.len(), 4);
            assert_eq!(sent[3]["kind"], "text");
            assert_eq!(sent[3]["text"], "explicit");
            assert_eq!(sent[3]["session"], 12);
            assert!(sent[3].get("count").is_none());
        }

        let (next, after) = UsbSerialManager::desktop_input_test_link(2, 77, 1);
        assert_eq!(send(&next, "demo", "tap").unwrap_err(), STALE);
        assert!(after.lock().unwrap().is_empty());
        send(&next, "demo", "stop").unwrap();
        let second = try_discover(&next).expect("new device session");
        assert_ne!(first, second);
        assert!(send(&next, "demo", "status")
            .unwrap()
            .get("keySession")
            .is_none());
        assert!(send_key(&next, "demo", board, Some("KeyA"), Some(ticket), || true).is_err());
        assert!(send(&next, "demo", "text").is_err());
        send(&next, "demo", "tap").unwrap();
        send(&next, "demo", "stop").unwrap();
        let sent = after.lock().unwrap();
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0]["kind"], "probe");
        assert_eq!(sent[1]["session"], 77);
        assert_eq!(sent[1]["count"], 0);
        assert_eq!(sent[2]["session"], 77);
        assert_eq!(sent[2]["count"], 1);
    }

    #[test]
    fn automatic_wifi_requires_matching_probe_and_heartbeat_without_replays() {
        let route = Route::Wifi {
            board: "p4-001122334455".into(),
            boot: "0123456789abcdef".into(),
        };
        for invalid in ["", "bad id", "../demo"] {
            assert!(discover(&route, invalid, |_| panic!(
                "invalid widget must not be probed"
            ))
            .is_err());
        }
        for flags in [0, 1, 2, 3, 4, 255] {
            let mut sent = Vec::new();
            let result = discover(&route, "demo", |data| {
                sent.push(data.clone());
                Ok(json!({"ok":true,"session":45,"flags":flags}))
            });
            let supported = matches!(flags, 1 | 3);
            assert_eq!(result.is_ok(), supported);
            assert_eq!(sent.len(), if supported { 2 } else { 1 });
            assert!(sent
                .iter()
                .all(|frame| frame["widgetId"] == "demo" && frame.get("text").is_none()));
            if let Ok(link) = result {
                assert!(link.route == route);
                assert_eq!(status(Some(&link), true)["transport"], "wifi");
                assert_eq!(sent[1]["count"], 0);
                assert_eq!(sent[1]["session"], 45);
            }
        }
        for reply in [
            Err("lost".to_string()),
            Ok(json!({"ok":false,"session":45,"flags":1})),
            Ok(json!({"ok":true,"session":44,"flags":1})),
            Ok(json!({"ok":true,"session":45,"flags":3})),
            Ok(json!({"ok":true,"session":0,"flags":1})),
        ] {
            let mut calls = 0;
            let result = discover(&route, "demo", |data| {
                calls += 1;
                match data["kind"].as_str() {
                    Some("probe") => Ok(json!({"ok":true,"session":45,"flags":1})),
                    Some("activity") => reply.clone(),
                    _ => panic!("only a silent heartbeat may follow a probe"),
                }
            });
            assert!(result.is_err());
            assert_eq!(calls, 2);
        }
        let mut calls = 0;
        assert!(discover(&route, "demo", |_| {
            calls += 1;
            Err("probe lost".into())
        })
        .is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn delayed_discovery_cannot_take_over_a_manual_owner_even_after_stop() {
        let mut manual = binding(1);
        manual.widget = "other".into();
        let mut ctl = Controller {
            panel: Some(manual.clone()),
            following: Some(manual.clone()),
            generation: 8,
            keys: None,
        };
        assert!(ctl.adopt(8, binding(1)).is_none());
        assert!(ctl.following.as_ref() == Some(&manual));
        ctl.following = None;
        assert!(ctl.adopt(7, binding(1)).is_none());
        assert!(ctl.adopt(8, binding(2)).is_none());
        assert!(ctl.following.is_none());
        assert_eq!(ctl.adopt(8, binding(3)), Some(9));
        assert!(ctl.panel.as_ref() == Some(&manual));
        assert!(ctl.following.as_ref() == Some(&binding(3)));
    }

    #[test]
    fn activity_is_bounded_aggregate_only() {
        assert_eq!(pulse(2, 2, Duration::ZERO), None);
        assert_eq!(pulse(2, 2, HEARTBEAT), Some(0));
        assert_eq!(pulse(23, 1, Duration::ZERO), None);
        assert_eq!(pulse(u32::MAX, 1, Duration::ZERO), Some(2));
        assert_eq!(pulse(0, 100, Duration::ZERO), Some(8));
        let owner = binding(1);
        for n in 0..=8 {
            let data = owner.message(Input::Pulse(n)).unwrap();
            assert_eq!(data.as_object().unwrap().len(), 5);
            assert_eq!(data["count"], n);
            assert_eq!(data["session"], 42);
            assert!(data.get("text").is_none());
        }
        assert!(owner.message(Input::Pulse(9)).is_err());
        assert!(owner.message(Input::Text("a")).is_err());
        assert!(binding(2).message(Input::Pulse(1)).is_err());
    }

    #[test]
    fn committed_utf8_boundaries_and_identity() {
        let owner = binding(3);
        for bad in ["", "nul\0tail", "\r", "\u{7f}", &"猫".repeat(65)] {
            assert!(owner.message(Input::Text(bad)).is_err());
        }
        for text in ["猫🐾\t一\n二", &"猫".repeat(64)] {
            let msg = owner.message(Input::Text(text)).unwrap();
            assert_eq!(msg["text"], text);
            assert!(msg.get("count").is_none());
        }
        assert!(owner.matches("demo", "board"));
        assert!(!owner.matches("demo", "other"));
        assert!(!owner.matches("other", "board"));
        let reply = json!({"session":42,"ok":true,"flags":3});
        assert!(Binding::from_receipt(&owner.route, "demo", &reply).unwrap() == owner);
        for bad in [
            json!({"ok":true,"session":0,"flags":1}),
            json!({"ok":true,"session":1,"flags":4}),
            json!({"ok":false,"session":42,"flags":3}),
        ] {
            assert!(Binding::from_receipt(&owner.route, "demo", &bad).is_err());
        }
    }

    #[test]
    fn focused_input_has_one_physical_code_and_ordered_modifiers() {
        for code in [
            "KeyC",
            "ctrl+KeyC",
            "ctrl+alt+shift+meta+ArrowDown",
            "F12",
            "Digit0",
            "Numpad8",
            "NumpadMultiply",
            "meta+Backquote",
        ] {
            let wire = binding(2).message(Input::Key(code)).unwrap();
            assert_eq!(wire["kind"], "text");
            assert_eq!(wire["text"], format!("{KEY_TAG}{code}"));
            assert!(wire.get("count").is_none());
            assert!(binding(1).message(Input::Key(code)).is_err());
            assert!(binding(3)
                .message(Input::Text(wire["text"].as_str().unwrap()))
                .is_err());
        }
        for invalid in [
            "",
            "Key",
            "Key1",
            "ctrl+ctrl+KeyC",
            "alt+ctrl+KeyC",
            "F13",
            "Tab",
            "Escape",
            "MetaLeft",
            "KeyQ\n",
            "文字",
            "KeyA+KeyB",
            "Space\0",
        ] {
            assert!(binding(3).message(Input::Key(invalid)).is_err());
        }
    }

    #[test]
    fn physical_names_require_an_explicit_key_section_and_text_mailbox() {
        let mut module = crate::clawpkg::wasm_profile_fixture(&[b"canvas640"], 2);
        let flags = crate::clawpkg::desktop_input_profile;
        let keys = b"\x00\x0f\x0dhachi-keys-v1\x01";
        module.extend(keys);
        let declaration = module.len() - 1;
        assert_eq!(flags(&module), None);
        module.extend(b"\x00\x10\x0ehachi-input-v1\x01");
        assert_eq!(flags(&module), None);
        for mode in [2, 3] {
            *module.last_mut().unwrap() = mode;
            assert_eq!(flags(&module), Some((mode, true)));
        }
        let mut invalid = module.clone();
        invalid[declaration] = 0;
        assert_eq!(flags(&invalid), None);
        module.extend(keys);
        assert_eq!(flags(&module), None);
    }

    #[test]
    fn profile_is_explicit_and_unique() {
        let mut module = crate::clawpkg::wasm_profile_fixture(&[b"canvas640"], 2);
        let flags = crate::clawpkg::desktop_input_profile;
        assert_eq!(flags(&module), Some((0, false)));
        let section = b"\x00\x10\x0ehachi-input-v1\x03";
        module.extend(section);
        assert_eq!(flags(&module), Some((3, false)));
        *module.last_mut().unwrap() = 4;
        assert_eq!(flags(&module), None);
        *module.last_mut().unwrap() = 1;
        module.extend(section);
        assert_eq!(flags(&module), None);
    }
}
