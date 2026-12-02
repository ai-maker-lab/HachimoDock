//! Local telemetry, todo, shared location and authorized provider snapshots.
use crate::{
    lan_agent::widget_data::{Route, Target},
    widget_data::{DataRow, DataSnapshot},
};
use std::{
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
static COMPUTER: OnceLock<Mutex<Option<(Instant, DataSnapshot)>>> = OnceLock::new();
const COMPUTER_STATUS_TTL_MS: u32 = 30_000;
fn cache() -> &'static Mutex<Option<(Instant, DataSnapshot)>> {
    COMPUTER.get_or_init(Default::default)
}
pub fn computer_status() -> DataSnapshot {
    match cache().lock().ok().and_then(|s| s.clone()) {
        Some((at, mut data)) => {
            if at.elapsed() > Duration::from_millis(COMPUTER_STATUS_TTL_MS.into()) {
                data.status = "error".into();
                data.message = "电脑状态已过期，等待恢复采样".into();
            }
            data
        }
        None => snapshot(vec![], "empty", "正在采样电脑状态"),
    }
}
#[tauri::command]
pub fn local_widget_snapshot(source: String) -> Result<DataSnapshot, String> {
    match source.as_str() {
        "computer.status" => Ok(computer_status()),
        "agent.usage" => Ok(agent_usage()),
        "stocks.watchlist" => crate::stock_quotes::preview_snapshot(),
        "location.current" => Ok(crate::shared_location::snapshot()),
        "todos.upcoming" => Ok(crate::todos::snapshot()),
        other if crate::auth_provider::is_source(other) => crate::auth_provider::snapshot(other),
        _ => Err("不支持的数据源".into()),
    }
}
fn snapshot(rows: Vec<DataRow>, status: &str, message: &str) -> DataSnapshot {
    DataSnapshot {
        schema: 1,
        date: chrono::Local::now().format("%Y-%m-%d").to_string(),
        source: "computer.status".into(),
        ttl_ms: COMPUTER_STATUS_TTL_MS,
        status: status.into(),
        message: message.into(),
        rows,
    }
}
pub(crate) fn agent_usage() -> DataSnapshot {
    let mut data = snapshot(Vec::new(), "empty", "暂无 Agent 用量");
    data.source = "agent.usage".into();
    data.ttl_ms = 10_000;
    let Some((total, recent)) = agent_usage_counts() else { return data };
    data.rows = vec![
        row("today", "今日用量", total.to_string(), String::new(), ""),
        row("last60s", "近60秒", recent.to_string(), String::new(), ""),
    ];
    data.status = "ok".into();
    data.message.clear();
    data
}

pub(crate) fn agent_usage_counts() -> Option<(u64, u64)> {
    use std::io::Read;
    let path = std::env::temp_dir().join("pet-manager-bridge-state/component-usage/snapshot.json");
    let Ok(file) = std::fs::File::open(path) else { return None };
    let Ok(record) = serde_json::from_reader::<_, serde_json::Value>(file.take(4096)) else { return None };
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    if record["day"].as_str() != Some(&date) { return None; }
    let Some(total) = record["today"].as_u64() else { return None };
    let now = chrono::Local::now().timestamp();
    let recent = record["windows"].as_object().into_iter().flatten()
        .filter(|(ts, _)| ts.parse::<i64>().is_ok_and(|s| s > now - 60 && s <= now))
        .filter_map(|(_, v)| v.as_u64()).fold(0u64, u64::saturating_add);
    Some((total, recent))
}

fn rate(bytes: u64, seconds: f64) -> String {
    if seconds <= 0.0 || !seconds.is_finite() {
        return "—".into();
    }
    let kib = bytes as f64 / seconds / 1024.0;
    if kib >= 1024.0 {
        format!("{:.1} MiB/s", kib / 1024.0)
    } else {
        format!("{kib:.1} KiB/s")
    }
}
fn row(id: &str, label: &str, value: String, detail: String, meta: &str) -> DataRow {
    DataRow {
        id: id.into(),
        label: label.into(),
        value: crate::widget_data::bounded_text(&value, 24),
        detail: crate::widget_data::bounded_text(&detail, 24),
        meta: meta.into(),
        tone: 0,
    }
}
fn lan_ipv4() -> String {
    // UDP "connect" only records the default route; no packet is sent.
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("8.8.8.8:80")?;
            socket.local_addr()
        })
        .ok()
        .and_then(|address| match address.ip() {
            std::net::IpAddr::V4(v4) if !v4.is_unspecified() && !v4.is_loopback() => {
                Some(v4.to_string())
            }
            _ => None,
        })
        .unwrap_or_default()
}
fn system_disk<'a>(disks: &'a sysinfo::Disks) -> Option<&'a sysinfo::Disk> {
    let root = if cfg!(windows) {
        std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into())
    } else {
        "/".into()
    };
    let norm = |path: &std::path::Path| {
        path.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_ascii_lowercase()
    };
    let want = norm(std::path::Path::new(&root));
    disks
        .list()
        .iter()
        .find(|disk| norm(disk.mount_point()) == want)
        .or_else(|| disks.list().iter().max_by_key(|disk| disk.total_space()))
}
fn disk_row(disks: &sysinfo::Disks) -> DataRow {
    let Some(disk) = system_disk(disks) else {
        return row("disk", "磁盘", "—".into(), String::new(), "系统盘已用 / 总量");
    };
    let total = disk.total_space();
    let used = total.saturating_sub(disk.available_space());
    let gib = |bytes: u64| bytes as f64 / 1073741824.0;
    let name = disk
        .mount_point()
        .to_string_lossy()
        .trim_end_matches(['\\', '/'])
        .to_string();
    let name = if name.is_empty() { "/".to_string() } else { name };
    let percent = if total > 0 { used as f64 / total as f64 * 100.0 } else { 0.0 };
    row(
        "disk",
        "磁盘",
        format!("{name}: {:.0}G/{:.0}G", gib(used), gib(total)),
        format!("{percent:.0}%"),
        "系统盘已用 / 总量",
    )
}
struct Sampler {
    system: sysinfo::System,
    networks: sysinfo::Networks,
    disks: sysinfo::Disks,
    sampled: Instant,
    peak_cpu: f32,
}
impl Sampler {
    fn new() -> Self {
        let mut system = sysinfo::System::new();
        system.refresh_cpu_usage();
        Self {
            system,
            networks: sysinfo::Networks::new_with_refreshed_list(),
            disks: sysinfo::Disks::new_with_refreshed_list(),
            sampled: Instant::now(),
            peak_cpu: 0.0,
        }
    }
    fn sample(&mut self) -> DataSnapshot {
        let elapsed = self.sampled.elapsed().as_secs_f64();
        self.sampled = Instant::now();
        self.system.refresh_cpu_usage();
        self.system.refresh_memory();
        self.networks.refresh(true);
        self.disks.refresh(false);
        let down = self
            .networks
            .values()
            .fold(0u64, |n, i| n.saturating_add(i.received()));
        let up = self
            .networks
            .values()
            .fold(0u64, |n, i| n.saturating_add(i.transmitted()));
        let total = self.system.total_memory();
        let used = self.system.used_memory();
        let memory = if total > 0 {
            format!("{:.0}%", used as f64 / total as f64 * 100.0)
        } else {
            "—".into()
        };
        let cpu = self.system.global_cpu_usage();
        self.peak_cpu = self.peak_cpu.max(cpu);
        let uptime = sysinfo::System::uptime();
        let gib = |bytes: u64| format!("{:.1} GiB", bytes as f64 / 1073741824.0);
        let rows = vec![
            row(
                "cpu",
                "CPU",
                format!("{cpu:.0}%"),
                String::new(),
                "处理器总占用",
            ),
            row(
                "memory",
                "内存",
                memory,
                format!(
                    "{:.1}/{:.1} GiB",
                    used as f64 / 1073741824.0,
                    total as f64 / 1073741824.0
                ),
                "已用 / 总量",
            ),
            disk_row(&self.disks),
            row(
                "down",
                "网络接收",
                rate(down, elapsed),
                String::new(),
                "全部网络接口合计",
            ),
            row(
                "up",
                "网络发送",
                rate(up, elapsed),
                String::new(),
                "含虚拟接口，非测速",
            ),
            row(
                "ip",
                "IP",
                lan_ipv4(),
                String::new(),
                "本机局域网 IPv4",
            ),
            row(
                "uptime",
                "开机时长",
                format!(
                    "{}h {}m",
                    uptime / 3600,
                    uptime % 3600 / 60
                ),
                String::new(),
                "电脑启动至今",
            ),
            row("available", "可用内存",
                if total > 0 { gib(self.system.available_memory()) } else { "—".into() },
                String::new(), "系统可供分配的内存"),
            row("swap", "交换空间", gib(self.system.used_swap()),
                gib(self.system.total_swap()), "已用 / 总量"),
            row("peak_cpu", "CPU 峰值", format!("{:.0}%", self.peak_cpu),
                String::new(), "客户端本次运行的采样峰值"),
        ];
        snapshot(rows, "ok", "")
    }
}
fn todo_due(last: Option<&(Route, Instant, serde_json::Value)>, route: &Route,
           now: Instant, payload: &serde_json::Value, ttl_ms: u64) -> bool {
    last.is_none_or(|(old_route, sent, old)| {
        old_route != route || old != payload || now.duration_since(*sent) >= Duration::from_millis(ttl_ms / 2)
    })
}

pub fn start(usb: crate::usb_serial::UsbSerialManager) {
    let providers_usb = usb.clone();
    // Provider HTTP deadlines must not stall the local sampler or expiry updates.
    std::thread::Builder::new()
        .name("widget-providers".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            let Some(target) = Target::current(&providers_usb) else {
                continue;
            };
            for source in crate::auth_provider::push_sources() {
                if let Ok(snapshot) = crate::auth_provider::snapshot(source) {
                    if let Ok(payload) = serde_json::to_value(snapshot) {
                        let _ = target.publish(&providers_usb, &payload);
                    }
                }
            }
        })
        .expect("start widget providers");
    // Sampling runs away from async audio/network workers and never enumerates processes.
    std::thread::Builder::new()
        .name("local-widget-sampler".into())
        .spawn(move || {
            let mut sampler = Sampler::new();
            let mut todo_sent = None;
            let mut usage_sent = None;
            let mut location_sent: Option<(Route, Instant, String)> = None;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let sample = sampler.sample();
                if let Ok(mut data) = cache().lock() {
                    *data = Some((Instant::now(), sample.clone()));
                }
                let Some(target) = Target::current(&usb) else {
                    location_sent = None;
                    todo_sent = None;
                    usage_sent = None;
                    continue;
                };
                if let Ok(payload) = serde_json::to_value(sample) {
                    let _ = target.publish(&usb, &payload);
                }
                let usage = agent_usage();
                if usage.status == "ok" || usage_sent.is_some() {
                    if let Ok(mut payload) = serde_json::to_value(&usage) {
                        payload["clearOnExpire"] = true.into();
                        if todo_due(usage_sent.as_ref(), &target.route, Instant::now(), &payload, usage.ttl_ms.into())
                            && target.publish(&usb, &payload).is_ok() {
                            usage_sent = (usage.status == "ok").then(|| (target.route.clone(), Instant::now(), payload));
                        }
                    }
                }
                let todos = crate::todos::snapshot();
                let ttl_ms = u64::from(todos.ttl_ms);
                if let Ok(payload) = serde_json::to_value(todos) {
                    if todo_due(todo_sent.as_ref(), &target.route, Instant::now(), &payload, ttl_ms) {
                        todo_sent = target.publish(&usb, &payload).ok()
                            .map(|()| (target.route.clone(), Instant::now(), payload));
                    }
                }
                if target.supports_expiry() {
                    let location = crate::shared_location::snapshot();
                    if let Ok(serialized) = serde_json::to_string(&location) {
                        let due = location_sent.as_ref().is_none_or(|(route, at, previous)| {
                            *route != target.route
                                || *previous != serialized
                                || at.elapsed() >= Duration::from_secs(20)
                        });
                        if !due {
                            continue;
                        }
                        if let Ok(mut payload) = serde_json::to_value(&location) {
                            payload["clearOnExpire"] = true.into();
                            if target.publish(&usb, &payload).is_ok() {
                                location_sent = Some((target.route, Instant::now(), serialized));
                            }
                        }
                    }
                }
            }
        })
        .expect("start local widget sampler");
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unchanged_todos_renew_before_expiry_and_new_route_sends_immediately() {
        let route = Route::Usb {board:"test".into(), connection:1};
        let next = Route::Usb {board:"test".into(), connection:2};
        let now = Instant::now();
        let data = serde_json::json!({"status":"ok","rows":[]});
        let last = Some((route.clone(), now, data.clone()));
        assert!(todo_due(None, &route, now, &data, 30_000));
        assert!(!todo_due(last.as_ref(), &route, now + Duration::from_secs(14), &data, 30_000));
        assert!(todo_due(last.as_ref(), &route, now + Duration::from_secs(15), &data, 30_000));
        assert!(todo_due(last.as_ref(), &next, now, &data, 30_000));
        assert!(todo_due(last.as_ref(), &route, now, &serde_json::Value::Null, 30_000));

        let mut sent = None;
        let mut deliveries = 0;
        for tick in 0..=150 {
            let at = now + Duration::from_secs(tick * 2);
            if todo_due(sent.as_ref(), &route, at, &data, 30_000) {
                if let Some((_, previous, _)) = sent.as_ref() {
                    assert!(at.duration_since(*previous) < Duration::from_secs(30));
                }
                deliveries += 1;
                sent = Some((route.clone(), at, data.clone()));
            }
        }
        assert_eq!(deliveries, 19);
    }
    #[test]
    fn rate_uses_measured_interval() {
        assert_eq!(rate(2048, 2.0), "1.0 KiB/s");
        assert_eq!(rate(2097152, 2.0), "1.0 MiB/s");
        assert_eq!(rate(1, 0.0), "—");
    }
    #[test]
    fn local_sample_is_bounded_and_contains_no_identity() {
        let mut sampler = Sampler::new();
        let first = sampler.sample();
        let result = sampler.sample();
        let ids: Vec<_> = result.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["cpu", "memory", "disk", "down", "up", "ip", "uptime", "available", "swap", "peak_cpu"]);
        let percent = |r: &DataRow| r.value.trim_end_matches('%').parse::<u32>().unwrap();
        assert_eq!(percent(&result.rows[9]), percent(&first.rows[0]).max(percent(&result.rows[0])));
        assert_eq!(result.rows[8].value, format!("{:.1} GiB", sampler.system.used_swap() as f64 / 1073741824.0));
        if sampler.system.total_memory() > 0 {
            assert_eq!(result.rows[7].value, format!("{:.1} GiB", sampler.system.available_memory() as f64 / 1073741824.0));
        }
        // "ip" is either empty (no route) or a dotted IPv4, never a hostname.
        let ip = &result.rows[5].value;
        assert!(ip.is_empty() || ip.split('.').count() == 4 && ip.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
        // "disk" is either empty or "<mount>: <used>G/<total>G" within bounds.
        assert!(result.rows[2].value.contains('/') || result.rows[2].value == "—");
        for r in result.rows {
            assert!(
                r.id.len() <= 23
                    && r.label.len() <= 36
                    && r.value.len() <= 24
                    && r.detail.len() <= 24
                    && r.meta.len() <= 63
            );
        }
    }
    #[test]
    fn lan_ipv4_is_empty_or_dotted_quad() {
        let ip = lan_ipv4();
        assert!(ip.is_empty() || ip.split('.').count() == 4);
    }
    #[test]
    fn disk_row_formats_the_system_drive_within_bounds() {
        let disks = sysinfo::Disks::new_with_refreshed_list();
        let row = disk_row(&disks);
        assert_eq!(row.id, "disk");
        assert!(row.value.len() <= 24 && row.detail.len() <= 24);
        if system_disk(&disks).is_some() {
            assert!(row.value.contains('/'));
        }
    }
}
