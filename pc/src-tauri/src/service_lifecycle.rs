//! Pure policy for locally hosted, shared services. A package can narrow its
//! demand to the foreground. Only a desktop user can request always-on work.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub(crate) const DEFAULT_IDLE_DAYS: u8 = 7;
pub(crate) const CHOICES: [u8; 5] = [1, 3, 7, 14, 30];
const DAY: u64 = 86400;
const MAX_DEVICES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Foreground,
    Smart,
    Always,
    Off,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Policy {
    pub mode: Mode,
    pub idle_days: u8,
    // Only the latest start and last proven visibility per local device.
    // Keys are one-way identifiers, not transport routes or serial numbers.
    seen: BTreeMap<String, u64>,
    manual: Option<u64>,
}

impl Policy {
    pub fn new(mode: Mode) -> Self {
        Self {
            mode,
            idle_days: DEFAULT_IDLE_DAYS,
            seen: BTreeMap::new(),
            manual: None,
        }
    }
    pub fn valid(&self) -> bool {
        CHOICES.contains(&self.idle_days)
            && self.seen.len() <= MAX_DEVICES
            && self
                .seen
                .keys()
                .all(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit()))
    }
    pub fn last(&self) -> Option<u64> {
        self.seen.values().copied().chain(self.manual).max()
    }
    pub fn phase(&self, visible: bool, now: u64) -> &'static str {
        match self.mode {
            Mode::Off => "off",
            Mode::Always => "running",
            _ if visible => "running",
            Mode::Foreground => "waiting",
            Mode::Smart => match self.last() {
                Some(at)
                    if now
                        .checked_sub(at)
                        .is_some_and(|delta| delta < u64::from(self.idle_days) * DAY) =>
                {
                    "running"
                }
                Some(_) => "sleeping",
                None => "waiting",
            },
        }
    }
    pub fn supports_restore(&self, now: u64) -> bool {
        self.phase(false, now) == "running"
    }
    pub fn use_device(&mut self, key: &str, now: u64) {
        if !matches!(self.mode, Mode::Smart | Mode::Always) {
            return;
        }
        if self.seen.len() >= MAX_DEVICES && !self.seen.contains_key(key) {
            if let Some(old) = self
                .seen
                .iter()
                .min_by_key(|(_, v)| **v)
                .map(|(k, _)| k.clone())
            {
                self.seen.remove(&old);
            }
        }
        self.seen.insert(key.into(), now);
        self.manual = None;
    }
    pub fn update(&mut self, mode: Mode, days: u8, start: bool, now: u64) -> Result<(), String> {
        if !CHOICES.contains(&days) || (start && mode != Mode::Smart) {
            return Err("统计运行设置无效".into());
        }
        if matches!(mode, Mode::Off | Mode::Foreground) {
            self.seen.clear();
            self.manual = None;
        }
        self.mode = mode;
        self.idle_days = days;
        if start {
            self.manual = Some(now);
        }
        Ok(())
    }
    pub fn remove_device(&mut self, key: &str) -> bool {
        self.seen.remove(key);
        // Also release a manual start made before the first device entry.
        if self.seen.is_empty() {
            self.manual = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_opened_or_foreground_only_cannot_run_in_background() {
        for mode in [Mode::Foreground, Mode::Smart] {
            let mut p = Policy::new(mode);
            assert_eq!(p.phase(false, 5), "waiting");
            assert!(!p.supports_restore(5));
            p.use_device("a", 8);
            assert_eq!(p.phase(true, 8 + 40 * DAY), "running");
            assert_eq!(p.supports_restore(9), mode == Mode::Smart);
        }
    }
    #[test]
    fn five_exact_expirations_and_fresh_usage_after_sleep() {
        for d in CHOICES {
            let mut p = Policy::new(Mode::Smart);
            p.update(Mode::Smart, d, false, 10).unwrap();
            assert_eq!(p.last(), None);
            p.use_device("a", 10);
            let deadline = 10 + DAY * u64::from(d);
            assert!(p.supports_restore(deadline - 1));
            assert_eq!(p.phase(false, deadline), "sleeping");
            assert!(!p.supports_restore(9));
            p.use_device("a", deadline + 1);
            assert!(p.supports_restore(deadline + 2));
        }
    }
    #[test]
    fn stop_wins_over_new_events_and_user_can_explicitly_resume() {
        let mut p = Policy::new(Mode::Smart);
        assert!(p.update(Mode::Smart, 2, false, 10).is_err());
        p.use_device("a", 10);
        p.update(Mode::Off, 7, false, 11).unwrap();
        p.use_device("a", 12);
        assert_eq!(p.phase(true, 12), "off");
        assert_eq!(p.last(), None);
        p.update(Mode::Smart, 7, true, 13).unwrap();
        assert!(p.supports_restore(13));
        p.update(Mode::Smart, 1, false, 14).unwrap();
        assert_eq!(p.last(), Some(13));
        p.update(Mode::Always, 1, false, 15).unwrap();
        assert!(p.supports_restore(365 * DAY));
    }
    #[test]
    fn detach_is_not_uninstall_and_installations_share_one_policy() {
        let mut p = Policy::new(Mode::Smart);
        p.use_device("a", 1);
        p.use_device("b", 5);
        assert!(p.supports_restore(6));
        assert!(!p.remove_device("a"));
        assert_eq!(p.last(), Some(5));
        assert!(p.remove_device("b"));
        assert_eq!(p.last(), None);
    }
}
