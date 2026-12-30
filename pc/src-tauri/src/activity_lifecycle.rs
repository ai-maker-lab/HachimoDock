//! Connect validated host app sessions to the shared daily aggregate provider.
//! Neither the composition evaluator nor a PC preview may create a session.
use crate::{
    desktop_activity as sampler,
    service_lifecycle::{Mode, Policy},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
};

const FILE: &str = "component-activity-policy-v1.json";
const MAX_RECORDS: usize = 256;
const MAX_BYTES: u64 = 1024 * 1024;
const INVALID: &str = "活动统计设置无效";
const UNAVAILABLE: &str = "本机活动统计暂不可用";
const FLUSH: u64 = 300;
const METRICS: [(&str, u8); 5] = [
    ("keys", sampler::KEY_COUNT),
    ("clicks", sampler::CLICKS),
    ("movement", sampler::MOVEMENT),
    ("heatmap", sampler::HEATMAP),
    ("shortcuts", sampler::SHORTCUTS),
];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Demand {
    pub mode: Mode,
    pub mask: u8,
}
impl Demand {
    pub fn parse(lifecycle: Option<&Value>, metrics: Option<&Value>) -> Result<Self, String> {
        let mode = match lifecycle {
            None => Mode::Smart,
            Some(Value::String(v)) if v == "smart" => Mode::Smart,
            Some(Value::String(v)) if v == "foreground" => Mode::Foreground,
            _ => return Err("统计源仅支持智能或仅前台运行".into()),
        };
        let Some(metrics) = metrics else {
            return Ok(Self {
                mode,
                mask: sampler::ALL,
            });
        };
        let mut mask = 0;
        for field in metrics
            .as_array()
            .filter(|v| !v.is_empty() && v.len() <= METRICS.len())
            .ok_or(INVALID)?
        {
            let (_, bit) = METRICS
                .into_iter()
                .find(|(name, _)| field.as_str() == Some(*name))
                .ok_or(INVALID)?;
            if mask & bit != 0 {
                return Err("统计指标不得重复".into());
            }
            mask |= bit;
        }
        Ok(Self { mode, mask })
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    version: String,
    policy: Policy,
    configured: bool,
    // Revalidated on every launch. A saved file alone never grants access.
    #[serde(skip)]
    verified: Option<Demand>,
}
impl Record {
    // Never carry an active session or "always" across package replacement.
    // Keep a user's tighter preference even if the new default is broader.
    fn reset_policy(&self, default: Mode) -> Policy {
        let mode = match self.policy.mode {
            Mode::Off => Mode::Off,
            Mode::Foreground if self.configured => Mode::Foreground,
            _ => default,
        };
        let mut next = Policy::new(mode);
        next.idle_days = self.policy.idle_days;
        next
    }
}
struct View {
    id: String,
    generation: u64,
    device: String,
    confirmed: u64,
}
#[derive(Default)]
struct Registry {
    entries: BTreeMap<String, Record>,
    current: Option<View>,
}
fn device_key(board: &str) -> String {
    format!("{:x}", Sha256::digest(board.as_bytes()))
}
fn now() -> u64 {
    chrono::Utc::now().timestamp().max(0) as u64
}
impl Registry {
    fn read(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Ok(m) if m.is_file() && m.len() <= MAX_BYTES => {}
            _ => return Err(INVALID.into()),
        }
        let entries: BTreeMap<String, Record> =
            serde_json::from_slice(&std::fs::read(path).map_err(|_| INVALID)?)
                .map_err(|_| INVALID)?;
        if entries.len() > MAX_RECORDS
            || entries.iter().any(|(id, e)| {
                !crate::component_extension::valid_id(id)
                    || !e.policy.valid()
                    || e.version.len() != 16
                    || !e.version.bytes().all(|b| b.is_ascii_hexdigit())
            })
        {
            return Err(INVALID.into());
        }
        Ok(Self {
            entries,
            current: None,
        })
    }
    fn visible(&self, id: &str) -> bool {
        self.current.as_ref().is_some_and(|v| v.id == id)
    }
    fn record(&mut self, id: &str, version: &str, claim: Demand) -> Result<&mut Record, String> {
        if !self.entries.contains_key(id) && self.entries.len() >= MAX_RECORDS {
            return Err("活动统计设置已满".into());
        }
        let entry = self.entries.entry(id.into()).or_insert_with(|| Record {
            version: version.into(),
            policy: Policy::new(claim.mode),
            configured: false,
            verified: None,
        });
        if entry.version != version {
            entry.policy = entry.reset_policy(claim.mode);
            entry.version = version.into();
        }
        entry.verified = Some(claim);
        Ok(entry)
    }
    fn enter(
        &mut self,
        id: &str,
        version: &str,
        claim: Demand,
        generation: u64,
        board: &str,
        at: u64,
    ) -> Result<bool, String> {
        let key = device_key(board);
        let previous_dirty = self.leave();
        let policy = &mut self.record(id, version, claim)?.policy;
        policy.use_device(&key, at);
        let changed = previous_dirty || matches!(policy.mode, Mode::Smart | Mode::Always);
        self.current = Some(View {
            id: id.into(),
            generation,
            device: key,
            confirmed: at,
        });
        Ok(changed)
    }
    fn configure(
        &mut self,
        id: &str,
        version: &str,
        claim: Demand,
        mode: Mode,
        days: Option<u8>,
        start: bool,
        at: u64,
    ) -> Result<(), String> {
        if days.is_some_and(|d| !crate::service_lifecycle::CHOICES.contains(&d))
            || (start && mode != Mode::Smart)
        {
            return Err(INVALID.into());
        }
        let device = self
            .current
            .as_ref()
            .filter(|v| v.id == id)
            .map(|v| v.device.clone());
        let entry = self.record(id, version, claim)?;
        entry
            .policy
            .update(mode, days.unwrap_or(entry.policy.idle_days), start, at)?;
        entry.configured = true;
        if let Some(device) = device {
            entry.policy.use_device(&device, at);
        }
        Ok(())
    }
    fn revalidate(&mut self, id: &str, hash: &str, claim: Demand, at: u64) {
        if let Some(r) = self
            .entries
            .get_mut(id)
            .filter(|r| r.version == hash && r.policy.supports_restore(at))
        {
            r.verified = Some(claim);
        }
    }
    fn mark(&mut self, at: u64) -> bool {
        let Some(v) = &mut self.current else {
            return false;
        };
        v.confirmed = at;
        let Some(e) = self.entries.get_mut(&v.id) else {
            return false;
        };
        if e.policy.mode != Mode::Smart {
            return false;
        }
        e.policy.use_device(&v.device, at);
        true
    }
    fn leave(&mut self) -> bool {
        let Some(view) = self.current.take() else {
            return false;
        };
        let Some(e) = self.entries.get_mut(&view.id) else {
            return false;
        };
        if e.policy.mode == Mode::Smart {
            // A delayed disconnect, e.g. after computer sleep, is not use.
            e.policy.use_device(&view.device, view.confirmed);
            return true;
        }
        if !e.configured && e.policy.mode == Mode::Foreground {
            self.entries.remove(&view.id);
        }
        false
    }
    fn forget(&mut self, id: &str, board: Option<&str>) -> bool {
        let Some(entry) = self.entries.get_mut(id) else {
            return false;
        };
        let key = board.map(device_key);
        if self
            .current
            .as_ref()
            .is_some_and(|v| v.id == id && key.as_ref().is_some_and(|k| *k != v.device))
            && entry.policy.mode == Mode::Foreground
        {
            return false;
        }
        if self
            .current
            .as_ref()
            .is_some_and(|v| v.id == id && key.as_ref().is_none_or(|k| *k == v.device))
        {
            self.current = None;
        }
        if key
            .as_ref()
            .is_none_or(|key| entry.policy.remove_device(key))
        {
            if entry.configured {
                entry.policy = entry.reset_policy(entry.verified.map_or(Mode::Smart, |d| d.mode));
                entry.verified = None;
            } else {
                self.entries.remove(id);
            }
        }
        true
    }
    fn demand(&self, id: &str, at: u64) -> u8 {
        self.entries
            .get(id)
            .and_then(|r| {
                r.verified
                    .filter(|_| r.policy.phase(self.visible(id), at) == "running")
            })
            .map_or(0, |d| d.mask)
    }
    fn scoped(&self, id: &str, version: Option<&str>, requested: u8, at: u64) -> u8 {
        if self
            .entries
            .get(id)
            .is_some_and(|r| Some(r.version.as_str()) == version)
        {
            self.demand(id, at) & requested
        } else {
            0
        }
    }
    fn union(&self, at: u64) -> u8 {
        self.entries
            .keys()
            .fold(0, |mask, id| mask | self.demand(id, at))
    }
}
struct Host {
    dir: PathBuf,
    registry: Registry,
    mask: u8,
    dirty: bool,
    last_flush: u64,
}
static HOST: OnceLock<Mutex<Host>> = OnceLock::new();
// The reader only invalidates the generation. Storage and shutdown run
// outside the event and transport locks.
static ACTIVE: AtomicU64 = AtomicU64::new(0);
fn host() -> Result<std::sync::MutexGuard<'static, Host>, String> {
    HOST.get()
        .ok_or(UNAVAILABLE)?
        .lock()
        .map_err(|_| UNAVAILABLE.into())
}
impl Host {
    // A stale view stops granting foreground reads before asynchronous cleanup.
    // Reading a status / preview never refreshes a lease or starts a worker.
    fn readable(&self, id: &str, hash: &str, requested: u8, at: u64) -> u8 {
        if self
            .registry
            .current
            .as_ref()
            .is_some_and(|v| v.id == id && ACTIVE.load(Ordering::Acquire) != v.generation)
            && self
                .registry
                .entries
                .get(id)
                .is_some_and(|r| r.policy.mode == Mode::Foreground)
        {
            return 0;
        }
        self.registry.scoped(id, Some(hash), requested, at)
    }
    fn apply(&mut self, at: u64) -> Result<(), String> {
        let mask = self.registry.union(at);
        if self.mask != mask {
            sampler::reconcile(&self.dir, mask)?;
            self.mask = mask;
        }
        Ok(())
    }
    fn save(&mut self, at: u64) -> Result<(), String> {
        if !self.dirty {
            return Ok(());
        }
        let entries: BTreeMap<_, _> = self
            .registry
            .entries
            .iter()
            .filter(|(_, r)| r.configured || r.policy.mode == Mode::Smart)
            .collect();
        crate::component_app::atomic(&self.dir.join(FILE), &entries)?;
        self.dirty = false;
        self.last_flush = at;
        Ok(())
    }
    fn settle(&mut self, at: u64) -> Result<(), String> {
        let result = self.apply(at);
        self.save(at)?;
        result
    }
    fn validate_view(&mut self, at: u64) {
        if let Some(v) = &mut self.registry.current {
            if ACTIVE.load(Ordering::Acquire) != v.generation
                || crate::component_app::activity_board(&v.id, v.generation).is_none()
            {
                self.dirty |= self.registry.leave();
                ACTIVE.store(0, Ordering::Release);
            } else {
                v.confirmed = at;
            }
        }
    }
}
pub(crate) fn init(dir: &Path) {
    // A malformed manifest must never turn a persisted "off" into a default start.
    let Ok(registry) = Registry::read(dir) else {
        eprintln!("[components] activity settings unavailable, automatic collection suspended");
        return;
    };
    let _ = HOST.set(Mutex::new(Host {
        dir: dir.into(),
        registry,
        mask: 0,
        dirty: false,
        last_flush: 0,
    }));
}
fn installed(id: &str) -> Result<(String, Demand), String> {
    if !crate::component_extension::valid_id(id) {
        return Err(INVALID.into());
    }
    let (version, d, _) =
        crate::component_library::latest_application(&crate::get_home_dir()?, id)?;
    let claim =
        crate::component_composition::activity_demand(&d)?.ok_or("组件未声明本机活动统计")?;
    Ok((version, claim))
}
fn enabled(dir: &Path, id: &str) -> bool {
    crate::component_service_settings::enabled(&dir.join("component-apps").join(id))
        .unwrap_or(false)
}
pub(crate) fn restore() {
    let at = now();
    let candidates = {
        let Ok(h) = host() else { return };
        h.registry
            .entries
            .iter()
            .filter(|(_, r)| r.policy.supports_restore(at))
            .map(|(id, r)| (id.clone(), r.version.clone()))
            .collect::<Vec<_>>()
    };
    // Never resolve the library while holding a service or transport lock.
    for (id, expected) in candidates {
        let _scope = crate::component_composition::resolution_scope();
        let Ok((hash, claim)) = installed(&id) else {
            continue;
        };
        if hash != expected {
            continue;
        }
        let Ok(mut h) = host() else { return };
        if crate::component_composition::ensure_library_revision().is_err() || !enabled(&h.dir, &id)
        {
            continue;
        }
        h.registry.revalidate(&id, &hash, claim, now());
    }
    if let Ok(mut h) = host() {
        let _ = h.apply(now());
    }
}
pub(crate) fn observe(id: &str, hash: &str, claim: Demand, generation: u64) {
    let Ok(mut h) = host() else { return };
    let at = now();
    if h.registry
        .current
        .as_ref()
        .is_some_and(|v| v.generation == generation && v.id == id)
        && h.registry
            .entries
            .get(id)
            .is_some_and(|e| e.version == hash && e.verified == Some(claim))
    {
        if let Some(v) = &mut h.registry.current {
            if ACTIVE.load(Ordering::Acquire) == generation {
                v.confirmed = at;
            }
        }
        return;
    }
    let Some(board) = crate::component_app::activity_board(id, generation) else {
        return;
    };
    let Ok(changed) = h.registry.enter(id, hash, claim, generation, &board, at) else {
        return;
    };
    ACTIVE.store(generation, Ordering::Release);
    h.validate_view(at);
    h.dirty |= changed;
    if h.settle(at).is_err() {
        eprintln!("[components] could not persist or start activity service");
    }
}
pub(crate) fn detach(generation: u64) {
    if ACTIVE
        .compare_exchange(generation, 0, Ordering::AcqRel, Ordering::Relaxed)
        .is_ok()
    {
        // A transport callback must not wait for the sampler, storage or news.
        // Coalesce exits while the normal desktop blocking pool is busy.
        if !PENDING.swap(true, Ordering::AcqRel) {
            tauri::async_runtime::spawn_blocking(|| {
                PENDING.store(false, Ordering::Release);
                tick();
            });
        }
    }
}
static PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn tick() {
    let Ok(mut h) = host() else { return };
    let at = now();
    h.validate_view(at);
    if h.registry.current.is_some() && at.abs_diff(h.last_flush) >= FLUSH {
        h.dirty |= h.registry.mark(at);
    }
    let _ = h.settle(at);
}
pub(crate) fn forget(id: &str, board: Option<&str>) {
    let Ok(mut h) = host() else { return };
    if h.registry.forget(id, board) {
        if h.registry.current.is_none() {
            ACTIVE.store(0, Ordering::Release);
        }
        h.dirty = true;
        let _ = h.settle(now());
    }
}
pub(crate) fn snapshot(id: &str, hash: Option<&str>, requested: u8) -> Result<Value, String> {
    let Some(hash) = hash else {
        return sampler::snapshot();
    };
    let Ok(h) = host() else {
        return sampler::snapshot();
    };
    let mask = h.readable(id, hash, requested, now());
    if mask == 0 {
        return sampler::snapshot();
    }
    let mut report = sampler::report(mask)?;
    Ok(report["snapshot"].take())
}
pub(crate) fn control(
    id: &str,
    action: &str,
    mode: Option<Mode>,
    days: Option<u8>,
) -> Result<Value, String> {
    let _scope = crate::component_composition::resolution_scope();
    let (hash, claim) = installed(id)?;
    let mut h = host()?;
    crate::component_composition::ensure_library_revision()?;
    let at = now();
    let allowed = enabled(&h.dir, id);
    if action != "status" {
        h.validate_view(at);
        if !allowed && action != "stop" && mode != Some(Mode::Off) {
            return Err("请先启用此组件的电脑服务".into());
        }
        let next = match action {
            "configure" => mode.ok_or(INVALID)?,
            "start" => Mode::Smart,
            "stop" => Mode::Off,
            _ => return Err(INVALID.into()),
        };
        h.registry
            .configure(id, &hash, claim, next, days, action == "start", at)?;
        h.dirty = true;
        h.settle(at)?;
    }
    let entry = h.registry.entries.get(id);
    let fallback = entry
        .map(|e| e.reset_policy(claim.mode))
        .unwrap_or_else(|| Policy::new(claim.mode));
    let policy = entry
        .filter(|r| r.version == hash)
        .map_or(&fallback, |r| &r.policy);
    let mask = if allowed {
        h.readable(id, &hash, claim.mask, at)
    } else {
        0
    };
    let mut data = sampler::report(mask)?;
    describe(&mut data, id, policy, claim, allowed, at)?;
    Ok(data)
}
fn describe(
    data: &mut Value,
    id: &str,
    policy: &Policy,
    claim: Demand,
    allowed: bool,
    at: u64,
) -> Result<(), String> {
    let supported = (data["keySupport"] == true && claim.mask & sampler::KEY_COUNT != 0)
        || (data["shortcutsSupported"] == true && claim.mask & sampler::SHORTCUTS != 0)
        || (data["mouseSupport"] == true
            && claim.mask & (sampler::MOVEMENT | sampler::CLICKS | sampler::HEATMAP) != 0);
    let phase = if data["running"] == true {
        "running"
    } else if policy.mode == Mode::Off || !allowed {
        "off"
    } else if !supported {
        "unsupported"
    } else if policy.phase(false, at) == "sleeping" {
        "sleeping"
    } else {
        "waiting"
    };
    data["componentId"] = id.into();
    data["serviceEnabled"] = allowed.into();
    data["metrics"] = METRICS
        .into_iter()
        .filter_map(|(name, bit)| (claim.mask & bit != 0).then_some(Value::from(name)))
        .collect();
    data["mode"] = serde_json::to_value(policy.mode).map_err(|_| INVALID)?;
    data["idleDays"] = policy.idle_days.into();
    data["phase"] = phase.into();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const V1: &str = "1111111111111111";
    const V2: &str = "2222222222222222";
    const WEEK: u64 = 7 * 86400;
    const SMART: Demand = Demand {
        mode: Mode::Smart,
        mask: sampler::KEY_COUNT,
    };
    const FRONT: Demand = Demand {
        mode: Mode::Foreground,
        mask: sampler::CLICKS,
    };

    fn isolated(dir: &Path) -> Host {
        Host {
            dir: dir.to_owned(),
            registry: Registry::read(dir).unwrap(),
            mask: 0,
            dirty: false,
            last_flush: 0,
        }
    }

    #[test]
    fn declaration_alone_and_passive_reads_do_not_start_or_write() {
        let dir = tempfile::tempdir().unwrap();
        let mut host = isolated(dir.path());
        let legacy = Demand::parse(None, None).unwrap();
        assert_eq!(
            legacy,
            Demand {
                mode: Mode::Smart,
                mask: sampler::ALL
            }
        );
        let policy = Policy::new(legacy.mode);
        for time in [0, 1, 2 * WEEK] {
            let mut data = json!({"running":false,"keySupport":true});
            describe(&mut data, "daily", &policy, legacy, true, time).unwrap();
            assert_eq!(data["mode"], "smart");
            assert_eq!(data["idleDays"], 7);
            assert_eq!(data["phase"], "waiting");
            assert_eq!(data["metrics"].as_array().unwrap().len(), 5);
            assert_eq!(host.readable("daily", V1, sampler::ALL, time), 0);
            assert!(!host.registry.forget("unrelated", None));
            host.settle(time).unwrap();
        }
        assert_eq!(host.mask, 0);
        assert!(host.registry.entries.is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
    #[test]
    fn foreground_leaves_no_session_and_an_old_view_cannot_read_during_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = isolated(dir.path());
        assert!(!h.registry.enter("live", V1, FRONT, 101, "usb", 1).unwrap());
        assert_eq!(h.registry.union(1), sampler::CLICKS);
        assert_eq!(h.readable("live", V1, sampler::ALL, 1), 0);
        assert!(!h.registry.forget("live", Some("other")));
        assert!(!h.registry.mark(3 * WEEK));
        assert!(!h.registry.leave());
        h.settle(3 * WEEK).unwrap();
        assert!(h.registry.entries.is_empty());
        assert!(!dir.path().join(FILE).exists());
    }
    #[test]
    fn simultaneous_claims_share_work_and_release_metrics_independently() {
        let mut r = Registry::default();
        r.enter("daily", V1, SMART, 1, "board", 10).unwrap();
        r.enter("duplicate", V1, SMART, 2, "board", 20).unwrap();
        r.enter("live", V1, FRONT, 3, "board", 30).unwrap();
        assert_eq!(r.union(31), sampler::KEY_COUNT | sampler::CLICKS);
        assert_eq!(r.scoped("daily", None, sampler::ALL, 31), 0);
        assert_eq!(r.scoped("daily", Some(V2), sampler::ALL, 31), 0);
        assert_eq!(r.scoped("daily", Some(V1), sampler::CLICKS, 31), 0);
        assert_eq!(
            r.scoped("live", Some(V1), sampler::ALL, 31),
            sampler::CLICKS
        );
        r.leave();
        assert_eq!(r.union(WEEK + 10), sampler::KEY_COUNT);
        assert_eq!(r.demand("daily", WEEK + 10), 0);
        assert_eq!(r.union(WEEK + 20), 0);
        r.enter("daily", V1, SMART, 4, "board", WEEK + 21).unwrap();
        assert_eq!(r.union(WEEK + 21), sampler::KEY_COUNT);
        r.forget("daily", None);
        assert_eq!(r.union(WEEK + 21), 0);
    }
    #[test]
    fn only_proven_visibility_extends_smart_not_reads_or_delayed_disconnect() {
        let mut r = Registry::default();
        r.enter("daily", V1, SMART, 1, "usb", 1).unwrap();
        assert!(r.mark(2 * WEEK));
        r.leave();
        for now in [2 * WEEK, 3 * WEEK - 1, 3 * WEEK, 4 * WEEK] {
            assert_eq!(r.demand("daily", now) != 0, now < 3 * WEEK);
            assert_eq!(r.entries["daily"].policy.last(), Some(2 * WEEK));
        }
        r.enter("daily", V1, SMART, 2, "wifi", 4 * WEEK).unwrap();
        assert!(r.forget("daily", Some("usb")));
        assert_eq!(r.union(4 * WEEK + 1), sampler::KEY_COUNT);
        assert!(r.forget("daily", Some("wifi")));
        assert_eq!(r.union(4 * WEEK + 2), 0);
    }
    #[test]
    fn restart_requires_current_version_and_unexpired_session_never_persists_route_or_metrics() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = isolated(dir.path());
        let board = "board-private-route";
        h.dirty = h.registry.enter("daily", V1, SMART, 5, board, 10).unwrap();
        h.save(10).unwrap();
        let raw = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        for forbidden in [board, "generation", "verified", "mask", "current"] {
            assert!(!raw.contains(forbidden));
        }
        let mut reloaded = Registry::read(dir.path()).unwrap();
        assert_eq!(reloaded.union(12), 0);
        reloaded.revalidate("daily", V2, FRONT, 12);
        assert_eq!(reloaded.union(12), 0);
        reloaded.revalidate("daily", V1, SMART, 12);
        assert_eq!(reloaded.union(12), sampler::KEY_COUNT);
        let mut expired = Registry::read(dir.path()).unwrap();
        expired.revalidate("daily", V1, SMART, WEEK + 10);
        assert_eq!(expired.union(WEEK + 10), 0);
        assert!(expired.entries["daily"].verified.is_none());
        assert!(enabled(dir.path(), "daily"));
        crate::component_service_settings::set_enabled(
            &dir.path().join("component-apps/daily"),
            false,
        )
        .unwrap();
        assert!(!enabled(dir.path(), "daily"));
    }
    #[test]
    fn restricted_preferences_survive_stop_upgrade_and_a_fresh_device_session() {
        for mode in [Mode::Off, Mode::Foreground, Mode::Always] {
            let dir = tempfile::tempdir().unwrap();
            let mut h = isolated(dir.path());
            h.registry.enter("daily", V1, SMART, 1, "usb", 1).unwrap();
            h.registry
                .configure("daily", V1, SMART, mode, Some(14), false, 2)
                .unwrap();
            assert_eq!(h.registry.union(2) != 0, mode != Mode::Off);
            h.registry.forget("daily", None);
            h.dirty = true;
            h.save(3).unwrap();
            let mut r = Registry::read(dir.path()).unwrap();
            assert_eq!(r.union(4), 0);
            r.enter("daily", V2, SMART, 2, "wifi", 5).unwrap();
            assert_eq!(r.entries["daily"].policy.idle_days, 14);
            assert_eq!(r.union(5) != 0, mode != Mode::Off);
            r.leave();
            assert_eq!(r.union(6) != 0, mode == Mode::Always);
            assert_ne!(r.entries["daily"].policy.mode, Mode::Always);
        }
    }
    #[test]
    fn configuring_an_interval_is_not_a_start_and_explicit_stop_has_priority() {
        let mut r = Registry::default();
        assert!(r
            .configure("daily", V1, SMART, Mode::Smart, Some(2), false, 1)
            .is_err());
        assert!(r.entries.is_empty());
        r.configure("daily", V1, SMART, Mode::Smart, Some(3), false, 1)
            .unwrap();
        assert_eq!(r.union(1), 0);
        r.configure("daily", V1, SMART, Mode::Smart, None, true, 2)
            .unwrap();
        assert_eq!(r.union(2), sampler::KEY_COUNT);
        assert_eq!(r.union(2 + 3 * 86400), 0);
        r.configure("daily", V1, SMART, Mode::Always, None, false, WEEK)
            .unwrap();
        assert_eq!(r.union(100 * WEEK), sampler::KEY_COUNT);
        r.configure("daily", V1, SMART, Mode::Off, None, false, 101 * WEEK)
            .unwrap();
        r.enter("daily", V1, SMART, 7, "usb", 102 * WEEK).unwrap();
        assert_eq!(r.union(102 * WEEK), 0);
    }
    #[test]
    fn damaged_settings_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        for value in [
            json!(null),
            json!({"daily":{"version":V1,"policy":{"mode":"always","idleDays":2,"seen":{}},"configured":true}}),
            json!({"daily":{"version":V1,"policy":Policy::new(Mode::Smart),"configured":false,"verified":true}}),
        ] {
            std::fs::write(&path, value.to_string()).unwrap();
            assert!(Registry::read(dir.path()).is_err());
        }
        std::fs::File::create(path)
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(Registry::read(dir.path()).is_err());
    }
    #[test]
    fn desktop_panel_only_reports_the_claimed_capabilities() {
        let mut data = json!({"running":false,"keySupport":true,"mouseSupport":true,"shortcutsSupported":false});
        let policy = Policy::new(Mode::Smart);
        let claim = Demand::parse(None, Some(&json!(["shortcuts"]))).unwrap();
        describe(&mut data, "daily", &policy, claim, true, 1).unwrap();
        assert_eq!(data["phase"], "unsupported");
        assert_eq!(data["metrics"], json!(["shortcuts"]));
        describe(&mut data, "daily", &policy, SMART, false, 2).unwrap();
        assert_eq!(data["serviceEnabled"], false);
        assert_eq!(data["phase"], "off");
    }
}
