//! One demand-driven sampler shared by all local-telemetry consumers.
//! No event tap, clipboard access, per-window history, or typed characters.
mod aggregate;
use aggregate::Totals;
use chrono::{Datelike, Local};
use serde_json::{json, Value};
use std::{
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};

pub(crate) const KEY_COUNT: u8 = 1;
pub(crate) const CLICKS: u8 = 2;
pub(crate) const MOVEMENT: u8 = 4;
pub(crate) const HEATMAP: u8 = 8;
pub(crate) const SHORTCUTS: u8 = 16;
const BUTTONS: u8 = CLICKS | HEATMAP;
const MOUSE: u8 = BUTTONS | MOVEMENT;
pub(crate) const ALL: u8 = KEY_COUNT | MOUSE | SHORTCUTS;

const FAST: Duration = Duration::from_millis(32);
const SAVE_INTERVAL: Duration = Duration::from_secs(15);
const MAINTENANCE: Duration = Duration::from_secs(30);
const PERMISSION_CHECK: Duration = Duration::from_secs(2);
const UNAVAILABLE: &str = "暂时无法启动活动统计";

// Cumulative sources do not need edge polling. A report can read the latest
// value between checkpoints without disturbing the next scheduled save.
fn interval(mask: u8, windows: bool) -> Duration {
    // Even on a cumulative button source a heatmap needs the click location.
    if mask & (SHORTCUTS | MOVEMENT | HEATMAP) != 0 || (windows && mask & CLICKS != 0) {
        FAST
    } else {
        SAVE_INTERVAL
    }
}

fn day() -> i32 {
    let date = Local::now().date_naive();
    date.year() * 10000 + date.month() as i32 * 100 + date.day() as i32
}

#[derive(Default, Clone, Copy)]
struct Pointer {
    x: f64,
    y: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
}
impl Pointer {
    fn cell(self) -> Option<usize> {
        let x = (self.x - self.left) / self.width;
        let y = (self.y - self.top) / self.height;
        if !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        Some((x * 15.) as usize + 15 * (y * 8.) as usize)
    }
}

#[derive(Clone, Copy, Default)]
struct Sample {
    keys: u32,
    clicks: u32,
    mouse_buttons: u8,
    pointer: Option<Pointer>,
    commands: [bool; 5],
}
impl Sample {
    // Event counters can wrap or reset at sign-out. Reject resets while
    // allowing longer intervals between reads for count-only consumers.
    fn delta(current: u32, before: u32, elapsed: Duration) -> u32 {
        let n = current.wrapping_sub(before);
        let limit = 128 * (1 + elapsed.as_secs().min(20));
        if u64::from(n) <= limit {
            n
        } else {
            0
        }
    }

    fn record(
        &self,
        before: &Self,
        totals: &mut Totals,
        date: i32,
        mask: u8,
        elapsed: Duration,
    ) -> bool {
        let edges = elapsed < Duration::from_secs(1);
        let clicks = Self::delta(self.clicks, before.clicks, elapsed)
            + if edges {
                (self.mouse_buttons & !before.mouse_buttons).count_ones()
            } else {
                0
            };
        let keys = if mask & KEY_COUNT != 0 {
            Self::delta(self.keys, before.keys, elapsed)
        } else {
            0
        };
        let commands = if edges && mask & SHORTCUTS != 0 {
            std::array::from_fn(|i| u32::from(self.commands[i] && !before.commands[i]))
        } else {
            [0; 5]
        };
        let distance = if edges && mask & MOVEMENT != 0 {
            self.pointer.zip(before.pointer).map_or(0, |(p, q)| {
                (p.x - q.x).hypot(p.y - q.y).round().min(32768.) as u32
            })
        } else {
            0
        };
        let cell = if edges && mask & HEATMAP != 0 && clicks != 0 {
            self.pointer.and_then(Pointer::cell).map(|i| (i, clicks))
        } else {
            None
        };
        totals.record(
            date,
            keys,
            if mask & CLICKS != 0 { clicks } else { 0 },
            cell,
            distance,
            commands,
        )
    }

    fn need_cell(&self, before: Option<&Self>, mask: u8) -> bool {
        mask & HEATMAP != 0
            && before.is_some_and(|prev| {
                prev.clicks != self.clicks || self.mouse_buttons & !prev.mouse_buttons != 0
            })
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{Pointer, Sample, BUTTONS, KEY_COUNT, MOVEMENT, SHORTCUTS};
    use std::ffi::c_void;
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    struct Bounds {
        origin: Point,
        size: Point,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceCounterForEventType(source: i32, kind: u32) -> u32;
        fn CGEventSourceFlagsState(source: i32) -> u64;
        fn CGPreflightListenEventAccess() -> bool;
        fn CGEventSourceKeyState(source: i32, code: u16) -> bool;
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> Point;
        fn CGDisplayBounds(display: u32) -> Bounds;
        fn CGGetDisplaysWithPoint(point: Point, limit: u32, list: *mut u32, n: *mut u32) -> i32;
    }
    fn pointer(bounds: bool) -> Option<Pointer> {
        unsafe {
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return None;
            }
            let p = CGEventGetLocation(event);
            core_foundation::base::CFRelease(event);
            if !bounds {
                return Some(Pointer {
                    x: p.x,
                    y: p.y,
                    ..Pointer::default()
                });
            }
            let (mut display, mut count) = (0, 0);
            if CGGetDisplaysWithPoint(p, 1, &mut display, &mut count) != 0 || count == 0 {
                return None;
            }
            let b = CGDisplayBounds(display);
            Some(Pointer {
                x: p.x,
                y: p.y,
                left: b.origin.x,
                top: b.origin.y,
                width: b.size.x,
                height: b.size.y,
            })
        }
    }
    pub(super) fn shortcuts() -> bool {
        unsafe { CGPreflightListenEventAccess() }
    }
    // Only while the shortcut modifier is down, and only these five operations.
    // No mechanism for a package to request key codes or inspect a key state.
    fn operations() -> [bool; 5] {
        const COMMAND: u64 = 1 << 20;
        const CONTROL: u64 = 1 << 18;
        const SHIFT_OPTION: u64 = (1 << 17) | (1 << 19);
        let flags = unsafe { CGEventSourceFlagsState(0) };
        if flags & SHIFT_OPTION != 0 || !matches!(flags & (COMMAND | CONTROL), COMMAND | CONTROL) {
            return [false; 5];
        }
        [8, 9, 0, 7, 6].map(|code| unsafe { CGEventSourceKeyState(0, code) })
    }
    pub(super) fn sample(mask: u8, prior: Option<&Sample>) -> Sample {
        let mut value = Sample::default();
        if mask & KEY_COUNT != 0 {
            value.keys = crate::component_desktop_input::counter();
        }
        if mask & BUTTONS != 0 {
            value.clicks = [1, 3, 25].into_iter().fold(0u32, |sum, kind| {
                sum.wrapping_add(unsafe { CGEventSourceCounterForEventType(0, kind) })
            });
        }
        if mask & SHORTCUTS != 0 {
            value.commands = operations();
        }
        let cell = value.need_cell(prior, mask);
        if cell || mask & MOVEMENT != 0 {
            value.pointer = pointer(cell);
        }
        value
    }
}

#[cfg(windows)]
mod platform {
    use super::{Pointer, Sample, BUTTONS, KEY_COUNT, MOVEMENT, SHORTCUTS};
    use windows_sys::Win32::{
        Foundation::POINT,
        UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };
    pub(super) fn shortcuts() -> bool {
        true
    }
    pub(super) fn sample(mask: u8, prior: Option<&Sample>) -> Sample {
        let down = |v: u16| unsafe { GetAsyncKeyState(v.into()) < 0 };
        let mut value = Sample::default();
        if mask & KEY_COUNT != 0 {
            value.keys = crate::component_desktop_input::counter();
        }
        if mask & SHORTCUTS != 0 && down(VK_CONTROL) && !down(VK_MENU) && !down(VK_SHIFT) {
            value.commands = [VK_C, VK_V, VK_A, VK_X, VK_Z].map(down);
        }
        if mask & BUTTONS != 0 {
            value.mouse_buttons = u8::from(down(VK_LBUTTON))
                | (u8::from(down(VK_RBUTTON)) << 1)
                | (u8::from(down(VK_MBUTTON)) << 2);
        }
        let cell = value.need_cell(prior, mask);
        if cell || mask & MOVEMENT != 0 {
            let mut p = POINT { x: 0, y: 0 };
            unsafe {
                if GetCursorPos(&mut p) != 0 {
                    let mut pointer = Pointer {
                        x: p.x as f64,
                        y: p.y as f64,
                        ..Pointer::default()
                    };
                    if cell {
                        pointer.left = GetSystemMetrics(SM_XVIRTUALSCREEN) as f64;
                        pointer.top = GetSystemMetrics(SM_YVIRTUALSCREEN) as f64;
                        pointer.width = GetSystemMetrics(SM_CXVIRTUALSCREEN) as f64;
                        pointer.height = GetSystemMetrics(SM_CYVIRTUALSCREEN) as f64;
                    }
                    value.pointer = Some(pointer);
                }
            }
        }
        value
    }
}
#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    pub(super) fn shortcuts() -> bool {
        false
    }
    pub(super) fn sample(_: u8, _: Option<&super::Sample>) -> super::Sample {
        super::Sample::default()
    }
}

fn key_support() -> bool {
    #[cfg(windows)]
    return crate::component_desktop_input::windows_activity::available();
    #[cfg(not(windows))]
    cfg!(target_os = "macos")
}

fn supported(shortcuts: bool) -> u8 {
    let mut mask = if cfg!(any(target_os = "macos", windows)) {
        MOUSE
    } else {
        0
    };
    if key_support() {
        mask |= KEY_COUNT;
    }
    if shortcuts {
        mask |= SHORTCUTS;
    }
    mask
}

struct Frame {
    sample: Sample,
    date: i32,
    at: Instant,
}

#[derive(Default)]
struct State {
    worker: bool,
    requested: u8,
    active: u8,
    prior: Option<Frame>,
    permission: Option<(Instant, bool)>,
    path: Option<PathBuf>,
    totals: Totals,
    dirty: bool,
    save_failed: bool,
    // Shares the event-loop counter with foreground pulse delivery. Its
    // reference-counted lease never retires another subscriber's filter.
    #[cfg(windows)]
    keys: Option<crate::component_desktop_input::windows_activity::Subscription>,
}

fn service() -> &'static (Mutex<State>, Condvar) {
    static SERVICE: OnceLock<(Mutex<State>, Condvar)> = OnceLock::new();
    SERVICE.get_or_init(Default::default)
}

impl State {
    fn capabilities(&mut self, now: Instant) -> u8 {
        let shortcuts = match self.permission {
            Some((checked, value)) if now.duration_since(checked) < PERMISSION_CHECK => value,
            _ => {
                let value = platform::shortcuts();
                self.permission = Some((now, value));
                value
            }
        };
        supported(shortcuts)
    }

    fn report(&self, requested: u8, capabilities: u8, date: i32) -> Value {
        let visible = requested & self.requested & ALL;
        let mut snapshot = self
            .totals
            .snapshot(date, visible, capabilities & self.active);
        if self.save_failed && visible != 0 {
            snapshot["status"] = "本次统计暂未保存".into();
        }
        json!({"running":visible & capabilities & self.active != 0, "keySupport":capabilities & KEY_COUNT != 0,
            "mouseSupport":capabilities & MOUSE != 0,
            "shortcutsSupported":capabilities & SHORTCUTS != 0,"snapshot":snapshot})
    }

    fn save(&mut self) {
        if !self.dirty {
            return;
        }
        let Some(path) = self.path.as_deref() else {
            return;
        };
        fn persist(totals: &Totals, path: &Path) -> std::io::Result<()> {
            let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
            std::fs::create_dir_all(parent)?;
            let mut stage = tempfile::NamedTempFile::new_in(parent)?;
            serde_json::to_writer(&mut stage, totals)?;
            stage.persist(path)?;
            Ok(())
        }
        self.save_failed = persist(&self.totals, path).is_err();
        self.dirty = self.save_failed;
    }

    fn load(&mut self, path: PathBuf) {
        debug_assert_eq!(self.requested, 0);
        self.totals = std::fs::symlink_metadata(&path)
            .ok()
            .filter(|m| m.is_file() && m.len() < 4096)
            .and_then(|_| std::fs::read(&path).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        self.dirty = false;
        self.save_failed = false;
        self.path = Some(path);
    }

    // Sample the outgoing and incoming metric sets just once at the boundary.
    // Only the outgoing set accrues a delta. New fields start with a fresh
    // baseline, including after permission recovery or an idle interval.
    fn advance(&mut self, mut sample: Sample, now: Instant, date: i32, next: u8, permitted: u8) {
        let max_age = if interval(self.active, cfg!(windows)) == FAST {
            Duration::from_secs(1)
        } else {
            SAVE_INTERVAL + Duration::from_secs(5)
        };
        if let Some(before) = self
            .prior
            .take()
            .filter(|f| f.date == date && now.duration_since(f.at) < max_age)
        {
            self.dirty |= sample.record(
                &before.sample,
                &mut self.totals,
                date,
                self.active & permitted,
                now.duration_since(before.at),
            );
        } else {
            self.dirty |= self.totals.record(date, 0, 0, None, 0, [0; 5]);
        }
        self.active = next;
        if next != 0 {
            // Keep only the inputs needed to detect the next delta. In
            // particular, a heat-only request never retains a coordinate.
            if next & MOVEMENT == 0 {
                sample.pointer = None;
            }
            if next & SHORTCUTS == 0 {
                sample.commands = [false; 5];
            }
            if next & KEY_COUNT == 0 {
                sample.keys = 0;
            }
            if next & BUTTONS == 0 {
                sample.clicks = 0;
                sample.mouse_buttons = 0;
            }
            self.prior = Some(Frame {
                sample,
                date,
                at: now,
            });
        }
    }

    fn refresh(&mut self, requested: u8, now: Instant) {
        let caps = if (requested | self.active) & SHORTCUTS != 0 {
            self.capabilities(now)
        } else {
            supported(false)
        };
        let next = requested & caps;
        #[cfg(windows)]
        if next & KEY_COUNT != 0 && self.keys.is_none() {
            self.keys = crate::component_desktop_input::windows_activity::subscribe();
        }
        let read = (self.active | next) & caps;
        let sample = if read == 0 {
            Sample::default()
        } else {
            platform::sample(
                read,
                self.prior
                    .as_ref()
                    .filter(|_| self.active & HEATMAP != 0)
                    .map(|f| &f.sample),
            )
        };
        self.advance(sample, now, day(), next, caps);
        self.requested = requested;
        #[cfg(windows)]
        if next & KEY_COUNT == 0 {
            self.keys = None;
        }
    }

    fn next_read(&self, now: Instant) -> Instant {
        let deadline = self.prior.as_ref().map_or(now + SAVE_INTERVAL, |f| {
            f.at + interval(self.active, cfg!(windows))
        });
        if self.requested & SHORTCUTS != 0 {
            if let Some((checked, _)) = self.permission {
                return deadline.min(checked + PERMISSION_CHECK);
            }
        }
        deadline
    }
}

// Callers without a component lease must never observe another worker's data.
pub(crate) fn snapshot() -> Result<Value, String> {
    Ok(Totals::default().snapshot(day(), 0, 0))
}

pub(crate) fn report(mask: u8) -> Result<Value, String> {
    let mut s = service().0.lock().map_err(|_| UNAVAILABLE)?;
    let now = Instant::now();
    let requested = s.requested;
    let caps = s.capabilities(now);
    if mask & requested != 0
        && (s.active != (requested & caps)
            || s.prior
                .as_ref()
                .is_some_and(|f| now.duration_since(f.at) >= FAST))
    {
        s.refresh(requested, now);
    }
    Ok(s.report(mask, caps, day()))
}

pub(crate) fn reconcile(dir: &Path, mask: u8) -> Result<(), String> {
    let (lock, changed) = service();
    let mut s = lock.lock().map_err(|_| UNAVAILABLE)?;
    let mask = if cfg!(any(target_os = "macos", windows)) {
        mask & ALL
    } else {
        0
    };
    let path = dir.join("desktop-activity-today.json");
    if s.requested == mask && (mask == 0 || s.path.as_ref() == Some(&path)) {
        return Ok(());
    }
    if mask == 0 || s.path.as_ref() != Some(&path) {
        if s.requested != 0 {
            s.refresh(0, Instant::now());
            changed.notify_one();
        }
        s.save();
        if mask == 0 {
            return Ok(());
        }
        if s.save_failed {
            return Err("暂时无法保存上一份活动统计".into());
        }
        s.load(path);
    }
    if !s.worker {
        thread::Builder::new()
            .name("local-activity-totals".into())
            .spawn(watch)
            .map_err(|_| UNAVAILABLE)?;
        s.worker = true;
    }
    s.refresh(mask, Instant::now());
    changed.notify_one();
    Ok(())
}

// All leases share one interruptible wait. Dropping the last request wakes
// the worker immediately, including during a count-only checkpoint wait.
fn watch() {
    let (lock, changed) = service();
    let mut checkpoint = Instant::now() + SAVE_INTERVAL;
    let mut maintenance = Instant::now() + MAINTENANCE;
    let Ok(mut s) = lock.lock() else { return };
    loop {
        let requested = s.requested;
        if requested == 0 {
            s.worker = false;
            return;
        }
        let now = Instant::now();
        if now >= maintenance {
            drop(s);
            crate::activity_lifecycle::tick();
            maintenance = Instant::now() + MAINTENANCE;
            let Ok(guard) = lock.lock() else { return };
            s = guard;
            continue;
        }
        if now >= s.next_read(now) || (now >= checkpoint && s.active != 0) {
            s.refresh(requested, now);
        }
        if now >= checkpoint {
            s.save();
            checkpoint = now + SAVE_INTERVAL;
        }
        let deadline = s.next_read(now).min(checkpoint).min(maintenance);
        let Ok((guard, _)) =
            changed.wait_timeout(s, deadline.saturating_duration_since(Instant::now()))
        else {
            return;
        };
        s = guard;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_pulses_locations_and_chords() {
        let mut totals = Totals::default();
        let a = Sample {
            keys: u32::MAX,
            clicks: 3,
            pointer: Some(Pointer {
                x: 10.,
                y: 10.,
                width: 150.,
                height: 80.,
                ..Pointer::default()
            }),
            ..Sample::default()
        };
        let b = Sample {
            keys: 1,
            clicks: 4,
            pointer: Some(Pointer {
                x: 13.,
                y: 14.,
                width: 150.,
                height: 80.,
                ..Pointer::default()
            }),
            commands: [true, false, true, false, false],
            ..Sample::default()
        };
        b.record(&a, &mut totals, 20261215, ALL, FAST);
        b.record(&b, &mut totals, 20261215, ALL, FAST);
        let view = totals.snapshot(20261215, ALL, ALL);
        assert_eq!(view["today"]["copy"], 1);
        assert_eq!(view["today"]["select_all"], 1);
        assert_eq!(view["today"]["keys"], 2);
        assert_eq!(view["today"]["clicks"], 1);
        assert_eq!(view["today"]["move_px"], 5);
        assert_eq!(view["heatTop"].as_str().unwrap().as_bytes()[16], b'd');
        assert_eq!(Pointer::default().cell(), None);
    }
    #[test]
    fn each_metric_accrues_independently_and_only_click_edges_need_display_bounds() {
        let point = Pointer {
            width: 150.,
            height: 80.,
            ..Pointer::default()
        };
        let start = Sample {
            pointer: Some(point),
            ..Sample::default()
        };
        let end = Sample {
            keys: 1,
            mouse_buttons: 1,
            commands: [true; 5],
            pointer: Some(Pointer {
                x: 3.,
                y: 4.,
                ..point
            }),
            ..Sample::default()
        };
        assert!(!end.need_cell(None, HEATMAP));
        assert!(!end.need_cell(Some(&end), HEATMAP));
        for mask in 0..=ALL {
            assert_eq!(end.need_cell(Some(&start), mask), mask & HEATMAP != 0);
            let mut t = Totals::default();
            assert_eq!(end.record(&start, &mut t, 20261215, mask, FAST), mask != 0);
            assert!(!end.record(&end, &mut t, 20261215, mask, FAST));
            let v = t.snapshot(20261215, ALL, ALL);
            for (key, bit, n) in [
                ("keys", KEY_COUNT, 1),
                ("clicks", CLICKS, 1),
                ("move_px", MOVEMENT, 5),
                ("copy", SHORTCUTS, 1),
            ] {
                assert_eq!(v["today"][key], if mask & bit != 0 { n } else { 0 });
            }
            assert_eq!(
                v["heatTop"].as_str().unwrap().starts_with('d'),
                mask & HEATMAP != 0
            );
        }
    }

    #[test]
    fn pause_and_metric_changes_exclude_gaps_but_keep_continuous_counts() {
        let mut s = State::default();
        let start = Instant::now();
        let date = 20261215;
        let mut frame = |step, keys, clicks, active| {
            let current = Sample {
                keys,
                clicks,
                ..Sample::default()
            };
            s.advance(current, start + FAST * step, date, active, ALL);
        };
        frame(0, 100, 0, KEY_COUNT);
        frame(1, 102, 401, KEY_COUNT | CLICKS);
        frame(2, 104, 402, CLICKS);
        frame(3, 155, 404, KEY_COUNT | CLICKS);
        frame(4, 156, 405, 0);
        frame(5, 202, 422, KEY_COUNT | CLICKS);
        frame(6, 203, 423, 0);
        assert!(s.prior.is_none());
        let v = s.totals.snapshot(date, ALL, ALL);
        assert_eq!(v["today"]["keys"], 6);
        assert_eq!(v["today"]["clicks"], 5);
    }

    #[test]
    fn idle_counters_are_batched_without_replaying_sleep_reset_or_midnight() {
        assert_eq!(interval(KEY_COUNT | CLICKS, false), SAVE_INTERVAL);
        assert_eq!(interval(KEY_COUNT, true), SAVE_INTERVAL);
        assert_eq!(interval(CLICKS, true), FAST);
        assert_eq!(interval(HEATMAP, false), FAST);
        assert_eq!(interval(SHORTCUTS, false), FAST);
        let mut s = State::default();
        let mut now = Instant::now();
        for keys in [1000, 1256, 3] {
            s.advance(
                Sample {
                    keys,
                    ..Sample::default()
                },
                now,
                20261215,
                KEY_COUNT,
                ALL,
            );
            assert_eq!(s.next_read(now), now + SAVE_INTERVAL);
            now += SAVE_INTERVAL;
        }
        now += MAINTENANCE;
        s.advance(
            Sample {
                keys: 60,
                ..Sample::default()
            },
            now,
            20261215,
            KEY_COUNT,
            ALL,
        );
        assert_eq!(s.totals.snapshot(20261215, ALL, ALL)["today"]["keys"], 256);
        s.advance(
            Sample {
                keys: 61,
                ..Sample::default()
            },
            now + FAST,
            20261216,
            KEY_COUNT,
            ALL,
        );
        assert_eq!(s.totals.snapshot(20261216, ALL, ALL)["today"]["keys"], 0);
    }

    #[test]
    fn report_masks_and_unbound_snapshot_cannot_reveal_any_other_metric() {
        let mut s = State {
            requested: ALL,
            active: ALL,
            ..State::default()
        };
        s.totals
            .record(day(), 94, 52, Some((71, 52)), 20, [1, 2, 3, 4, 5]);
        for caller in 0..=ALL {
            let r = s.report(caller, ALL, day());
            assert_eq!(r["running"], caller != 0);
            assert_eq!(r["shortcutsSupported"], true);
            let out = &r["snapshot"];
            if caller == 0 {
                assert_eq!(out, &snapshot().unwrap());
            }
            for (key, bit) in [
                ("keys", KEY_COUNT),
                ("clicks", CLICKS),
                ("move_px", MOVEMENT),
                ("copy", SHORTCUTS),
            ] {
                assert_eq!(out["today"][key].is_null(), caller & bit == 0);
            }
            if caller & SHORTCUTS == 0 {
                assert_eq!(out["top1"], "01 复制 —");
            }
            if caller & HEATMAP == 0 {
                assert_eq!(out["heatBottom"], "a".repeat(60));
            }
        }
        let unsupported = s.report(SHORTCUTS, ALL & !SHORTCUTS, day());
        assert_eq!(unsupported["running"], false);
        assert!(unsupported["snapshot"]["today"]["copy"].is_null());
        s.requested = HEATMAP;
        let hidden = s.report(KEY_COUNT, ALL, day());
        assert_eq!(hidden["running"], false);
        assert_eq!(hidden["snapshot"], snapshot().unwrap());
    }

    #[test]
    fn idle_and_directory_changes_do_not_write_or_mix_totals() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.json");
        let b = dir.path().join("b.json");
        let mut s = State::default();
        s.load(a.clone());
        let now = Instant::now();
        s.advance(Sample::default(), now, day(), KEY_COUNT, ALL);
        s.save();
        assert!(!a.exists());
        s.advance(
            Sample {
                keys: 3,
                ..Sample::default()
            },
            now + FAST,
            day(),
            0,
            ALL,
        );
        s.save();
        assert!(!s.dirty);
        s.load(b);
        assert_eq!(s.totals.snapshot(day(), ALL, ALL)["today"]["keys"], 0);
        s.load(a);
        assert_eq!(s.totals.snapshot(day(), ALL, ALL)["today"]["keys"], 3);
    }

    #[test]
    fn local_only_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.json");
        let mut s = State::default();
        s.load(path.clone());
        s.dirty = s
            .totals
            .record(day(), 12, 3, Some((117, 3)), 80, [1, 2, 3, 4, 5]);
        s.save();
        assert!(!s.save_failed);
        let text = std::fs::read_to_string(path).unwrap();
        let t: Totals = serde_json::from_str(&text).unwrap();
        assert_eq!(t.snapshot(day(), ALL, ALL)["today"]["keys"], 12);
        assert!(!text.contains("pointer") && !text.contains("widget") && !text.contains("text"));
    }
}
