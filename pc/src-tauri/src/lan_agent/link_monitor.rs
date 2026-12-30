//! Link health belongs to the paired device, not the selected Agent or WebView.
use super::*;
use std::sync::LazyLock;

struct Observation {
    peer: Peer,
    board: String,
    boot: String,
    at: Instant,
    supports_repair: bool,
}
static LAST: LazyLock<Mutex<Option<Observation>>> = LazyLock::new(Default::default);

pub(super) fn remember(peer: &Peer, status: &LanDeviceStatus) {
    if status.board_device_id.trim().is_empty() {
        return;
    }
    if let Ok(mut slot) = LAST.lock() {
        *slot = Some(Observation {
            peer: peer.clone(),
            board: status.board_device_id.clone(),
            boot: status.boot_id.clone(),
            at: Instant::now(),
            supports_repair: !status.usb_active()
                && status.control_trusted
                && status.wifi_connected
                && status.component_bundle
                && status.rtc_key & 64 != 0,
        });
    }
}

pub(super) fn known_board_for_peer(peer: &Peer) -> Option<String> {
    LAST.lock()
        .ok()?
        .as_ref()
        .filter(|seen| widget_data::same_peer(&seen.peer, peer))
        .map(|seen| seen.board.clone())
}

fn batch(
    mut rows: Vec<(String, SocketAddr)>,
    preferred: Option<&str>,
    start: usize,
) -> Vec<SocketAddr> {
    rows.sort_unstable_by_key(|r| r.1);
    rows.dedup_by_key(|r| r.1);
    let mut result = Vec::new();
    if let Some(i) = rows.iter().position(|r| Some(r.0.as_str()) == preferred) {
        result.push(rows.remove(i).1);
    }
    if !rows.is_empty() {
        let len = rows.len();
        rows.rotate_left(start % len);
    }
    result.extend(rows.into_iter().take(8 - result.len()).map(|r| r.1));
    result
}

pub(super) fn invalidate() {
    if let Ok(mut slot) = LAST.lock() {
        *slot = None;
    }
}

static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn candidates(peer: &Peer, rows: &[Value]) -> impl Iterator<Item = SocketAddr> {
    use std::sync::atomic::Ordering;
    let preferred = known_board_for_peer(peer);
    let addresses = batch(
        rows.iter()
            .filter(|v| v["paired"] != false)
            .filter_map(|v| {
                let addr = parse_address(v["ip"].as_str()?).ok()?;
                (addr != peer.address).then(|| (v["id"].as_str().unwrap_or_default().into(), addr))
            })
            .collect(),
        preferred.as_deref(),
        NEXT.load(Ordering::Relaxed),
    );
    let priority = addresses.first().copied().filter(|a| {
        preferred.is_some()
            && rows.iter().any(|v| {
                v["id"].as_str() == preferred.as_deref()
                    && v["ip"].as_str().and_then(|s| parse_address(s).ok()) == Some(*a)
            })
    });
    // Keep a full handshake budget for slow boards. Advance the cursor only
    // for non-priority addresses actually attempted, even on a busy network.
    let deadline = Instant::now() + IO_TIMEOUT * 2 + Duration::from_millis(150);
    addresses
        .into_iter()
        .take_while(move |_| Instant::now() + IO_TIMEOUT <= deadline)
        .inspect(move |a| {
            if Some(*a) != priority {
                NEXT.fetch_add(1, Ordering::Relaxed);
            }
        })
}

#[derive(Default)]
struct Health {
    failures: u8,
    next: Option<Instant>,
}
impl Health {
    fn discover(&mut self, success: bool, now: Instant) -> bool {
        if success {
            *self = Self::default();
            return false;
        }
        self.failures = self.failures.saturating_add(1);
        if self.failures < 2 || self.next.is_some_and(|at| now < at) {
            return false;
        }
        self.next = Some(now + REDISCOVER_INTERVAL);
        true
    }
}

pub(super) fn start(app: tauri::AppHandle, usb: crate::usb_serial::UsbSerialManager) {
    std::thread::spawn(move || {
        let mut health = Health::default();
        let mut revision = None;
        let mut next_maintenance = Instant::now();
        loop {
            std::thread::sleep(PROBE_INTERVAL);
            if usb.is_shutting_down() {
                return;
            }
            let current = component_events::pairing_revision();
            if revision != Some(current) {
                health = Health::default();
                revision = Some(current);
                next_maintenance = Instant::now();
            }
            let Some(peer) = load_peer() else { continue };
            let (fresh, repair) = LAST
                .lock()
                .ok()
                .and_then(|guard| {
                    let seen = guard
                        .as_ref()
                        .filter(|s| widget_data::same_peer(&s.peer, &peer))?;
                    Some((
                        seen.at.elapsed() < PROBE_INTERVAL * 2,
                        seen.supports_repair && maintenance::due(&seen.board, &seen.boot),
                    ))
                })
                .unwrap_or_default();
            let known = known_board_for_peer(&peer);
            // Never suppress read-only discovery of an unknown peer merely
            // because another USB board is present. Writes still use require_no_usb.
            if known.is_some() && usb_preempts_board(&usb, known.as_deref()) {
                health = Health::default();
                continue;
            }
            let success =
                fresh || query_status_until(&peer, Some(Instant::now() + IO_TIMEOUT)).is_ok();
            if component_events::pairing_revision() != current {
                continue;
            }
            if health.discover(success, Instant::now()) {
                let _ = recover_pairing(&peer);
                continue;
            }
            if success
                && repair
                && Instant::now() >= next_maintenance
                && !usb.transfer_in_progress()
                && !crate::realtime_chat::status().active
                && !crate::component_audio::voice_busy()
            {
                next_maintenance = Instant::now() + Duration::from_secs(30);
                if let Ok(s) = query_component_status(&peer) {
                    if component_events::pairing_revision() == current {
                        maintenance::observe(&app, &peer, &s);
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rediscovery_does_not_need_agent_activity_or_window_and_backs_off() {
        let mut h = Health::default();
        let start = Instant::now();
        let attempts: Vec<_> = (0..=60)
            .step_by(5)
            .filter(|s| h.discover(false, start + Duration::from_secs(*s)))
            .collect();
        assert_eq!(attempts, [5, 20, 35, 50]);
        assert!(!h.discover(true, start + Duration::from_secs(61)));
        assert!(!h.discover(false, start + Duration::from_secs(62)));
    }
    #[test]
    fn slow_handshakes_advance_by_candidates_tried_not_by_a_fixed_stride() {
        let peer = Peer {
            address: parse_address("192.168.1.254").unwrap(),
            key: Zeroizing::new([0; 16]),
        };
        let mut rows: Vec<_> = (1..=32)
            .map(|n| serde_json::json!({"ip": format!("192.168.1.{n}"), "paired": true}))
            .collect();
        rows.push(serde_json::json!({"ip": "192.168.1.254", "paired": true}));
        rows.push(serde_json::json!({"ip": "192.168.1.200", "paired": false}));
        let mut seen = std::collections::HashSet::new();
        // Only two complete handshakes fit per scan if every board is slow.
        for _ in 0..16 {
            rows.reverse();
            seen.extend(candidates(&peer, &rows).take(2));
        }
        for n in 1..=32 {
            assert!(seen.contains(&parse_address(&format!("192.168.1.{n}")).unwrap()));
        }
        assert_eq!(seen.len(), 32);
    }

    #[test]
    fn every_candidate_is_reached_with_reordered_batches_and_known_board_is_first() {
        let mut rows: Vec<_> = (1..=32)
            .map(|i| {
                (
                    format!("board-{i}"),
                    SocketAddr::from(([192, 168, 1, i], PORT)),
                )
            })
            .collect();
        let expected = rows[31].1;
        let mut seen = std::collections::HashSet::new();
        for i in 0..8 {
            rows.reverse();
            let b = batch(rows.clone(), Some("board-32"), i * 4);
            assert_eq!(b[0], expected);
            assert_eq!(b.len(), 8);
            seen.extend(b);
        }
        assert_eq!(seen.len(), 32);
        assert!(batch(rows, None, 8)
            .iter()
            .any(|a| a.ip() == Ipv4Addr::new(192, 168, 1, 9)));
    }
}
