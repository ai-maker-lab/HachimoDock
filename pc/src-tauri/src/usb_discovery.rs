//! Own scheduling and backoff for USB discovery independently of Agent delivery.
//! Adapter hints affect ordering only. Binding still requires a verified handshake.
use super::{
    device_bindings, forward_current_state_after_usb_connect, handle_incoming_usb_message,
    load_device_bindings, persist_connected_usb_binding, program_autostart, set_usb_scan_state,
    usb_serial,
};
#[cfg(windows)]
use tauri::Manager;
use std::{
    collections::{HashMap, HashSet},
    thread,
    time::{Duration, Instant, SystemTime},
};

const USB_AUTO_RETRY_MIN_SECS: u64 = 5;
const USB_AUTO_RETRY_MAX_SECS: u64 = 60;

fn usb_auto_probe_key(device: &usb_serial::UsbDeviceInfo) -> String {
    let key = format!(
        "{}|{:04x}|{:04x}|{}",
        device.port_name.to_ascii_lowercase(),
        device.vid,
        device.pid,
        device.serial_number.trim().to_ascii_lowercase()
    );
    // A WCH callout path and adapter serial can survive a rapid unplug/replug.
    // Use the devfs entry only to discard scheduling delays, never as identity.
    #[cfg(target_os = "macos")]
    if device.port_name.starts_with("/dev/") {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = std::fs::metadata(&device.port_name) {
            return format!("{key}|{}|{:?}", meta.ino(), meta.created().ok());
        }
    }
    key
}

fn usb_auto_wait(failed: &mut HashMap<String, (u32, Instant)>) {
    // Instant can pause across system sleep on macOS. Measure only the idle
    // interval, so a normal 40s P4 cold boot cannot erase its own backoff.
    let start = SystemTime::now();
    thread::sleep(Duration::from_secs(3));
    if start
        .elapsed()
        .is_ok_and(|elapsed| elapsed >= Duration::from_secs(15))
    {
        failed.clear();
    }
}

fn usb_auto_retry_delay(failure_count: u32) -> Duration {
    let exponent = failure_count.saturating_sub(1).min(6);
    let seconds = USB_AUTO_RETRY_MIN_SECS
        .saturating_mul(1u64 << exponent)
        .min(USB_AUTO_RETRY_MAX_SECS);
    Duration::from_secs(seconds)
}

fn prioritize_usb_port(
    devices: &mut [usb_serial::UsbDeviceInfo],
    preferred_port: Option<&str>,
    failed: &HashMap<String, (u32, Instant)>,
) {
    // A port name is only a scheduling hint. Every candidate must still complete the handshake.
    devices.sort_by_cached_key(|device| {
        (
            failed.get(&usb_auto_probe_key(device)).map(|(_, due)| *due),
            !preferred_port.is_some_and(|port| device.port_name.eq_ignore_ascii_case(port)),
        )
    });
}

/// Background thread: auto-connect USB serial on startup and reconnect on disconnect.
pub(super) fn start_usb_auto_connect(
    usb_manager: usb_serial::UsbSerialManager,
    app_handle: tauri::AppHandle,
) {
    thread::spawn(move || {
        #[cfg(windows)]
        usb_manager.configure_sleep_recovery(app_handle.path().app_local_data_dir().ok());
        let mut failed_probes: HashMap<String, (u32, Instant)> = HashMap::new();
        let mut preferred_port = load_device_bindings()
            .unwrap_or_default()
            .iter()
            .rev()
            .find_map(|binding| {
                binding
                    .wifi_ssid
                    .strip_prefix("USB(")?
                    .strip_suffix(')')
                    .map(str::to_owned)
            });
        let mut was_connected = false;
        // Wait for app to initialize
        thread::sleep(Duration::from_secs(2));
        #[cfg(windows)]
        usb_manager.recover_windows_sleep();
        while !usb_manager.is_shutting_down() {
            if usb_manager.sleeping_device().is_some() {
                set_usb_scan_state("sleeping");
                usb_auto_wait(&mut failed_probes);
                continue;
            }
            let status = usb_manager.status();
            if !status.connected {
                let Ok(mut devices) = usb_manager.try_scan_devices() else {
                    set_usb_scan_state("scanFailed");
                    usb_auto_wait(&mut failed_probes);
                    continue;
                };
                // After a timer wake, another connected board must not win a
                // probe merely because the sleeping port already had a deadline.
                devices.retain(|dev| usb_manager.auto_wake_candidate(dev));
                if was_connected {
                    // A failed USB bridge can remain enumerated at the old path.
                    if let Some(previous) = devices
                        .iter()
                        .find(|dev| Some(dev.port_name.as_str()) == preferred_port.as_deref())
                    {
                        failed_probes
                            .entry(usb_auto_probe_key(previous))
                            .or_insert((0, Instant::now()));
                    }
                    was_connected = false;
                }
                prioritize_usb_port(&mut devices, preferred_port.as_deref(), &failed_probes);
                let present_keys: HashSet<String> =
                    devices.iter().map(usb_auto_probe_key).collect();
                failed_probes.retain(|key, _| present_keys.contains(key));
                if devices.is_empty() {
                    set_usb_scan_state("missing");
                }
                for dev in devices {
                    let probe_key = usb_auto_probe_key(&dev);
                    if failed_probes
                        .get(&probe_key)
                        .is_some_and(|(_, due)| Instant::now() < *due)
                    {
                        continue;
                    }
                    if !failed_probes.contains_key(&probe_key) {
                        set_usb_scan_state("probing");
                    }
                    let port_name = dev.port_name.clone();
                    let emitter = app_handle.clone();
                    let result = usb_manager.connect_for_auto(&dev, move |topic, payload| {
                        handle_incoming_usb_message(&emitter, topic, payload);
                    });
                    if usb_manager.is_shutting_down() {
                        return;
                    }
                    match result {
                        Ok(false) => {
                            set_usb_scan_state("deferred");
                            break;
                        }
                        Ok(true) => {
                            set_usb_scan_state("scanning");
                            was_connected = true;
                            preferred_port = Some(port_name.clone());
                            failed_probes.remove(&probe_key);
                            let verified = usb_manager.status();
                            eprintln!(
                                "[usb-auto] connected to {} runtime={} board={}",
                                port_name, verified.runtime, verified.board_device_id
                            );
                            if let Err(error) =
                                persist_connected_usb_binding(&port_name, &verified.board_device_id)
                            {
                                if error != device_bindings::MANUAL_REQUIRED {
                                    eprintln!(
                                        "[usb-auto] failed to refresh binding for {}: {}",
                                        verified.board_device_id, error
                                    );
                                }
                                break;
                            }
                            program_autostart::native::connected(&usb_manager);
                            if let Err(error) =
                                forward_current_state_after_usb_connect(&usb_manager)
                            {
                                eprintln!(
                                    "[usb-auto] failed to replay bridge state after connect: {}",
                                    error
                                );
                            }
                            break;
                        }
                        Err(e) => {
                            let failure_count = failed_probes
                                .get(&probe_key)
                                .map(|(count, _)| count.saturating_add(1))
                                .unwrap_or(1);
                            let retry_delay = usb_auto_retry_delay(failure_count);
                            failed_probes
                                .insert(probe_key, (failure_count, Instant::now() + retry_delay));
                            eprintln!("[usb-auto] rejected {}: {}", port_name, e);
                            set_usb_scan_state(
                                if e.contains("quarantin") || e.contains("journal") {
                                    "deferred"
                                } else if e.starts_with("failed to open ") {
                                    "openFailed"
                                } else {
                                    "unresponsive"
                                },
                            );
                            // Re-enumerate on the next pass instead of probing stale names.
                            break;
                        }
                    }
                }
            } else if !status.port_name.is_empty() && !status.board_device_id.is_empty() {
                was_connected = true;
                preferred_port = Some(status.port_name);
            }
            usb_auto_wait(&mut failed_probes);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn usb_auto_probe_failures_back_off_and_cap() {
        assert_eq!(usb_auto_retry_delay(1), Duration::from_secs(5));
        assert_eq!(usb_auto_retry_delay(2), Duration::from_secs(10));
        assert_eq!(usb_auto_retry_delay(4), Duration::from_secs(40));
        assert_eq!(usb_auto_retry_delay(5), Duration::from_secs(60));
        assert_eq!(usb_auto_retry_delay(20), Duration::from_secs(60));
    }

    #[test]
    fn usb_auto_probe_key_uses_adapter_identity_not_only_com_number() {
        let first = usb_serial::UsbDeviceInfo {
            port_name: "COM5".to_string(),
            vid: 0x1a86,
            pid: 0x55d3,
            serial_number: "board-a".to_string(),
            manufacturer: String::new(),
            product: String::new(),
        };
        let mut second = first.clone();
        second.serial_number = "board-b".to_string();

        assert_ne!(usb_auto_probe_key(&first), usb_auto_probe_key(&second));
        assert!(usb_auto_probe_key(&first).starts_with("com5|1a86|55d3|"));
    }

    #[test]
    fn usb_auto_prioritizes_last_verified_port_and_preserves_fallback_order() {
        let make = |port: &str| usb_serial::UsbDeviceInfo {
            port_name: port.into(),
            vid: 0,
            pid: 0,
            serial_number: String::new(),
            manufacturer: String::new(),
            product: String::new(),
        };
        let mut ports = [make("COM2"), make("COM3"), make("COM5")];
        prioritize_usb_port(&mut ports, Some("com5"), &HashMap::new());
        assert_eq!(
            ports.each_ref().map(|p| p.port_name.as_str()),
            ["COM5", "COM2", "COM3"]
        );
        prioritize_usb_port(&mut ports, Some("unplugged"), &HashMap::new());
        assert_eq!(
            ports.each_ref().map(|p| p.port_name.as_str()),
            ["COM5", "COM2", "COM3"]
        );
        let failed = HashMap::from([(usb_auto_probe_key(&ports[0]), (1, Instant::now()))]);
        prioritize_usb_port(&mut ports, Some("COM5"), &failed);
        assert_eq!(
            ports.each_ref().map(|p| p.port_name.as_str()),
            ["COM2", "COM3", "COM5"]
        );
    }
}
