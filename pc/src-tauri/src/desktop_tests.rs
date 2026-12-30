#[test]
fn keyboard_conditional_wire_is_exact_and_fits_existing_lan_frame() {
    use serde_json::{from_value, json};
    for wire in [
        json!({"slot":19,"setChord":65535,"expectedChord":65535}),
        json!({"slot":0,"setChord":0,"expectedChord":0}),
        json!({"setEnabled":true,"expectedEnabled":false}),
    ] {
        let update = from_value(wire.clone()).unwrap();
        let payload = super::bluetooth_keyboard_payload(None, None, None, Some(update)).unwrap();
        assert_eq!(payload, wire);
        assert!(payload.to_string().len() <= 64);
        assert!(payload.get("enabled").is_none() && payload.get("chord").is_none());
    }
    for malformed in [
        json!({"slot":0,"setChord":4}),
        json!({"setEnabled":false}),
        json!({"setEnabled":true,"expectedEnabled":0}),
        json!({"slot":0,"setChord":4,"expectedChord":0,"enabled":false}),
    ] {
        assert!(from_value::<super::ConditionalKeyboardUpdate>(malformed).is_err());
    }
    let mode = from_value(json!({"setEnabled":false,"expectedEnabled":true})).unwrap();
    assert!(super::bluetooth_keyboard_payload(Some(false), None, None, Some(mode)).is_err());
    let invalid = from_value(json!({"slot":20,"setChord":0,"expectedChord":0})).unwrap();
    assert!(super::bluetooth_keyboard_payload(None, None, None, Some(invalid)).is_err());
    for (mode, slot, chord, wire) in [
        (None, None, None, json!({})),
        (Some(false), None, None, json!({"enabled":false})),
        (None, Some(4), Some(0), json!({"slot":4,"chord":0})),
    ] {
        assert_eq!(
            super::bluetooth_keyboard_payload(mode, slot, chord, None).unwrap(),
            wire
        );
    }
}

#[test]
fn keyboard_conditional_ack_cannot_be_satisfied_by_an_old_read_or_legacy_write() {
    use serde_json::json;
    let old = json!({"ok":true});
    assert!(super::verify_keyboard_update(old.clone(), false).is_ok());
    assert!(super::verify_keyboard_update(old, true).is_err());
    assert!(super::verify_keyboard_update(
        json!({"ok":true,"conditionalUpdate":"keyboard-cas-v1"}),
        true
    )
    .is_err());
    assert!(super::verify_keyboard_update(
        json!({"ok":false,"conditionalApplied":true,"conditionalUpdate":"keyboard-cas-v1"}),
        true
    )
    .is_err());
    assert!(super::verify_keyboard_update(
        json!({"ok":true,"conditionalApplied":true,"conditionalUpdate":"keyboard-cas-v1"}),
        true
    )
    .is_ok());
}

#[test]
fn accepts_legacy_and_current_agent_bus_health_without_accepting_unrelated_services() {
    for body in [
        r#"{"ok": true, "service": "agent-session-bus"}"#,
        r#"{"ok":true,"adapters":[],"activeRuns":0}"#,
    ] {
        assert!(agent_bus_health_matches(&format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{body}"
        )));
    }
    assert!(!agent_bus_health_matches(
        "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true,\"service\":\"other\",\"adapters\":[]}"
    ));
    assert!(!agent_bus_health_matches(
        "HTTP/1.1 503 Service Unavailable\r\n\r\n{\"ok\":true,\"service\":\"agent-session-bus\"}"
    ));
    assert!(!agent_bus_health_matches(
        "HTTP/1.1 200 OK\r\n\r\n{\"ok\":true}"
    ));
}

#[test]
fn visible_composer_lookup_failure_is_not_a_target_switch_receipt() {
    for error in [
        "No writable visible semantic composer was found",
        "NoTarget",
        "No writable semantic composer",
        "Visible Agent composer unavailable",
        "DESKTOP_TASK_TARGET_CHANGEDISH",
        "lookup failed: target changed label",
    ] {
        assert!(
            !super::visible_composer_startup_is_target_changed(error),
            "{error}"
        );
    }
    assert!(super::visible_composer_startup_is_target_changed(
        "DESKTOP_TASK_TARGET_CHANGED"
    ));
    assert!(super::visible_composer_startup_is_target_changed(
        "DESKTOP_TASK_TARGET_CHANGED: exact owner changed"
    ));
}

#[test]
fn startup_delivery_cause_survives_early_final_and_late_cancel_without_fake_release() {
    use super::device_voice_lifecycle::{
        DeviceVoiceLifecycle, ReleaseRole, StopReason, WriterState,
    };
    let lifecycle = std::sync::Arc::new(DeviceVoiceLifecycle::new());
    let permit = lifecycle.begin_startup().unwrap();
    let final_handled = std::sync::atomic::AtomicBool::new(true);
    assert!(final_handled.load(std::sync::atomic::Ordering::SeqCst));
    // Startup uses first-stop, never the already claimed Final flag.
    let reason = StopReason::DeliveryError("No writable semantic composer".into());
    assert!(lifecycle.stop_once(reason.clone()).unwrap());
    assert!(!lifecycle
        .stop_once(StopReason::Cancelled("preparing target".into()))
        .unwrap());
    assert_eq!(lifecycle.stop_reason().unwrap(), Some(reason));
    assert_eq!(lifecycle.release_result().unwrap(), None);
    assert!(!permit.finish_startup(WriterState::NoWriter).unwrap());
    if let ReleaseRole::Owner(mut release) = lifecycle.release().unwrap() {
        assert_eq!(
            release.wait_startup(std::time::Duration::ZERO).unwrap(),
            WriterState::NoWriter
        );
        release.finish(Ok(())).unwrap();
    } else {
        panic!("first actual release owns completion");
    }
    assert_eq!(lifecycle.release_result().unwrap(), Some(Ok(())));
}
use super::*;

#[test]
fn voice_draft_detaches_only_when_its_original_usb_scope_is_gone() {
    let mut current = usb_serial::UsbSerialManager::new().status();
    assert!(usb_voice_scope_detached("old", "7", "boot", &current));
    assert!(!usb_voice_scope_detached("old", "", "boot", &current));
    current.connected = true;
    current.board_device_id = "old".into();
    current.connection_id = "7".into();
    current.boot_id = "boot".into();
    assert!(!usb_voice_scope_detached("old", "7", "boot", &current));
    assert!(usb_voice_scope_detached("old", "6", "boot", &current));
    assert!(usb_voice_scope_detached("old", "7", "previous", &current));
    current.board_device_id = "new".into();
    assert!(usb_voice_scope_detached("old", "7", "boot", &current));
}

#[test]
fn desktop_task_only_releases_completed_same_board_voice_ownership() {
    assert!(completed_voice_can_yield_to_task(true, true, true, false));
    assert!(!completed_voice_can_yield_to_task(false, true, true, false));
    assert!(!completed_voice_can_yield_to_task(true, false, true, false));
    assert!(!completed_voice_can_yield_to_task(true, true, false, false));
    assert!(!completed_voice_can_yield_to_task(true, true, true, true));
    let claimed = AtomicBool::new(false);
    assert!(claimed
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok());
    // Confirm and release cannot both own the pending draft.
    assert!(claimed.swap(true, Ordering::SeqCst));
    assert!(claimed
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err());
}

#[cfg(windows)]
#[test]
fn windows_bridge_stop_kills_windowless_node_without_the_soft_wait() {
    assert!(process_exists(std::process::id()));
    assert!(!process_exists(0));
    // A windowless console child ignores taskkill without /F, like the Bridge.
    let mut child = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Start-Sleep -Seconds 30",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let pid = managed_runtime::remember(child).unwrap();
    assert!(process_exists(pid));
    let started = Instant::now();
    assert!(stop_process(pid));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "{:?}",
        started.elapsed()
    );
    assert!(!process_exists(pid));
}

#[test]
fn unsupported_mimo_voice_is_rejected_before_asr_without_disabling_other_agents() {
    for platform in ["macos", "windows", "linux"] {
        assert!(device_voice_platform_block_reason("hermes", platform).is_some());
    }
    assert!(device_voice_platform_block_reason("mimocode", "windows").is_none());
    assert!(device_voice_platform_block_reason("mimocode", "macos").is_none());
    for platform in ["linux", "other"] {
        assert!(device_voice_platform_block_reason("mimocode", platform).is_some());
    }
    assert!(device_voice_platform_block_reason("devin", "macos").is_some());
    assert!(device_voice_platform_block_reason("devin", "linux").is_some());
    for id in ["codex", "claude-code", "openclaw", "workbuddy", "devin"] {
        assert!(device_voice_platform_block_reason(id, "windows").is_none());
    }
    let source = include_str!("lib.rs");
    let function = |name: &str| {
        source
            .split_once(&format!("\nfn {name}("))
            .unwrap_or_else(|| panic!("missing voice function {name}"))
            .1
            .split("\nfn ")
            .next()
            .unwrap()
    };
    // Initial admission and promotion of a buffered recording must both
    // reach the same platform guard before the ASR worker can start.
    for entry in ["start_device_voice_context", "finish_device_voice_draft"] {
        let body = function(entry);
        assert!(body.contains("start_admitted_voice_writer("), "{entry}");
        assert!(
            !body.contains("continue_device_voice_context_start("),
            "{entry}"
        );
        assert!(!body.contains("StreamingSpeechRecognizer::start"), "{entry}");
    }
    let startup = function("start_admitted_voice_writer");
    let guard = startup.find("device_voice_platform_block_reason").unwrap();
    assert!(guard < startup.find("thread::Builder::new()").unwrap());
    assert!(
        guard
            < startup
                .find("continue_device_voice_context_start(")
                .unwrap()
    );
    let continuation = function("continue_device_voice_context_start");
    assert!(continuation.contains("pc_audio::StreamingSpeechRecognizer::start"));
}

#[test]
fn mimo_desktop_voice_uses_only_the_current_editor_and_only_on_windows() {
    assert_eq!(visible_composer_agent_label("mimocode"), "MiMo Desktop");
    assert!(agent_uses_current_composer_only("mimocode"));
    assert_eq!(agent_uses_visible_composer("mimocode"), cfg!(windows));
    assert!(!should_locate_desktop_session(true, "mimocode"));
    for session_id in ["", "display-session"] {
        let target = P4SessionBinding {
            agent_id: "mimocode".into(),
            session_id: session_id.into(),
            session_title: "Task".into(),
            session_title_unique: true,
            ..Default::default()
        };
        for empty in [true, false] {
            assert!(!device_voice_bound_target_is_addressable(empty, &target));
            for wireless in [true, false] {
                for frontmost in [true, false] {
                    assert_eq!(voice_needs_current_composer(&target, frontmost, empty, wireless), cfg!(windows));
                }
                for token in [None, Some(0), Some(1)] {
                    assert!(!voice_streams_editor_updates("mimocode", token, wireless));
                }
            }
        }
    }
}

#[test]
fn mimo_windows_voice_distinguishes_display_updates_from_explicit_session_changes() {
    let new_task = P4SessionBinding {
        agent_id: "mimocode".into(),
        board_device_id: "board".into(),
        ..Default::default()
    };
    let automatic = P4SessionBinding {
        auto_follow: true, session_id: "one".into(), generation: 2, ..new_task.clone()
    };
    let selected = P4SessionBinding { auto_follow: false, ..automatic.clone() };
    assert!(mimo_voice_selection_matches(&new_task, None));
    assert!(mimo_voice_selection_matches(&new_task, Some(&automatic)));
    assert!(mimo_voice_selection_matches(&selected, Some(&selected)));
    assert!(!mimo_voice_selection_matches(&automatic, Some(&selected)));
    assert!(!mimo_voice_selection_matches(&selected, Some(&automatic)));
    assert!(!mimo_voice_selection_matches(&selected, None));
    for changed in [
        P4SessionBinding { session_id: "two".into(), ..selected.clone() },
        P4SessionBinding { generation: 4, ..selected.clone() },
        P4SessionBinding { agent_id: "codex".into(), ..selected.clone() },
        P4SessionBinding { board_device_id: "other".into(), ..selected.clone() },
    ] {
        assert!(!mimo_voice_selection_matches(&selected, Some(&changed)));
    }
}

#[test]
fn workbuddy_channel_has_isolated_current_visible_composer() {
    assert_eq!(
        normalize_agent_id("WorkBuddy").as_deref(),
        Some("workbuddy")
    );
    assert_eq!(
        normalize_agent_id("work-buddy").as_deref(),
        Some("workbuddy")
    );
    assert_eq!(selected_agent_to_channel_id("workbuddy"), "workbuddy");
    assert_eq!(normalize_pet_channel_id("WorkBuddy".into()), "workbuddy");
    assert_eq!(usb_source_display_name("workbuddy"), "WorkBuddy");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"workbuddy"));
    assert!(agent_uses_visible_composer("workbuddy"));
    assert!(should_use_current_visible_session(
        false,
        false,
        "workbuddy"
    ));
    assert!(!should_locate_desktop_session(true, "workbuddy"));
    assert!(!device_voice_bound_target_is_addressable(
        false,
        &P4SessionBinding {
            agent_id: "workbuddy".into(),
            session_id: "id".into(),
            session_title: "title".into(),
            session_title_unique: true,
            ..P4SessionBinding::default()
        }
    ));
    let detected = detect_workbuddy();
    assert_eq!(detected.id, "workbuddy");
    assert_eq!(detected.label, "WorkBuddy");
    assert!(detected.config_path.ends_with("settings.json"));
}

#[test]
fn kiro_channel_uses_the_hook_id_and_stays_state_only() {
    assert_eq!(normalize_agent_id("Kiro").as_deref(), Some("kiro"));
    assert_eq!(normalize_agent_id("kiro-cli").as_deref(), Some("kiro"));
    assert_eq!(selected_agent_to_channel_id("kiro"), "kiro");
    assert_eq!(normalize_pet_channel_id("Kiro".into()), "kiro");
    assert_eq!(usb_source_display_name("kiro"), "Kiro");
    assert_eq!(usb_state_source_from_file_stem("kiro--session-abc"), "kiro");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"kiro"));
    assert!(!agent_uses_visible_composer("kiro"));
    for platform in ["macos", "windows", "linux"] {
        assert!(device_voice_platform_block_reason("kiro", platform).is_some());
    }
    let (detected, ready, status, _) = classify_kiro_detection(false, false);
    assert!(!detected);
    assert!(!ready);
    assert_eq!(status, "not_found");
    let (detected, ready, status, detail) = classify_kiro_detection(true, false);
    assert!(detected);
    assert!(!ready);
    assert_eq!(status, "needs_hook");
    assert!(detail.contains("~/.kiro/hooks"));
    let (detected, ready, status, _) = classify_kiro_detection(true, true);
    assert!(detected);
    assert!(ready);
    assert_eq!(status, "ready");
    let detected = detect_kiro();
    assert_eq!(detected.id, "kiro");
    assert_eq!(detected.label, "Kiro");
}

#[test]
fn bubble_opacity_validation_enforces_firmware_bounds() {
    for invalid in [0u8, 10, 39, 101, 255] {
        assert!(validate_bubble_opacity(invalid).is_err());
    }
    for valid in [40u8, 55, 70, 85, 100] {
        assert_eq!(validate_bubble_opacity(valid).unwrap(), valid);
    }
}

#[test]
#[cfg(windows)]
fn mico_button_voice_never_routes_through_a_bubble_or_generic_inject() {
    assert!(!should_locate_desktop_session(true, "mico"));
    for id in ["", "gui-123456789012345678901234", "issue-local-task"] {
        let target = P4SessionBinding {
            agent_id: "mico".into(),
            session_id: id.into(),
            session_title: "旅行".into(),
            session_title_unique: true,
            ..Default::default()
        };
        for empty in [true, false] {
            assert!(!device_voice_bound_target_is_addressable(empty, &target));
            for wireless in [true, false] {
                for frontmost in [true, false] {
                    assert!(voice_needs_current_composer(&target, frontmost, empty, wireless));
                }
                for token in [None, Some(0), Some(1)] {
                    assert!(!voice_streams_editor_updates("mico", token, wireless));
                }
            }
        }
    }
}

#[test]
fn mico_follows_local_logs_and_uses_only_the_current_windows_voice_editor() {
    assert_eq!(normalize_agent_id("MiCO").as_deref(), Some("mico"));
    assert_eq!(selected_agent_to_channel_id("mico"), "mico");
    assert_eq!(normalize_pet_channel_id("MiCO".into()), "mico");
    assert_eq!(usb_source_display_name("mico"), "MiCO");
    assert_eq!(usb_state_source_from_file_stem("mico--session-abc"), "mico");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"mico"));
    assert_eq!(agent_uses_visible_composer("mico"), cfg!(windows));
    assert_eq!(agent_uses_current_composer_only("mico"), cfg!(windows));
    assert_eq!(visible_composer_agent_label("mico"), "MiCo");
    assert!(!voice_streams_editor_updates("mico", Some(1), false));
    assert!(!voice_streams_editor_updates("mico", None, true));
    assert!(device_voice_platform_block_reason("mico", "windows").is_none());
    for platform in ["macos", "linux", "other"] {
        assert!(device_voice_platform_block_reason("mico", platform).is_some());
    }
    let home = tempfile::tempdir().unwrap();
    let profile = home.path().join("profiles/desk");
    fs::create_dir_all(profile.join("daemon.log")).unwrap();
    assert!(mico_daemon_log(home.path()).is_none());
    let other = home.path().join("profiles/work");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("daemon.log"), b"{}\n").unwrap();
    assert_eq!(mico_daemon_log(home.path()), Some(other.join("daemon.log")));
    let logged = mico_detection(Some(home.path()), None);
    assert!(logged.detected && logged.ready && !logged.can_sync_hook);
    assert_eq!(logged.status, "ready");
    assert_eq!(std::path::PathBuf::from(logged.activity_path), other.join("daemon.log"));
    assert!(logged.command_path.is_empty());
}

#[test]
fn mico_windows_installation_is_detected_before_the_daemon_creates_a_profile() {
    let home = tempfile::tempdir().unwrap();
    let programs = home.path().join("Programs");
    let install = programs.join("@micodesktop");
    let desktop = install.join("MiCo.exe");
    let runtime = install.join("resources/bin/mico.exe");
    fs::create_dir_all(runtime.parent().unwrap()).unwrap();
    fs::write(&desktop, b"desktop").unwrap();
    assert_eq!(mico_desktop_in(&programs), None);
    let missing = mico_detection(Some(home.path()), None);
    assert!(!missing.detected && !missing.ready && !missing.can_sync_hook);
    assert_eq!(missing.status, "not_found");
    fs::write(&runtime, b"runtime").unwrap();
    let app = mico_desktop_in(&programs);
    assert_eq!(app.as_ref(), Some(&desktop));
    let installed = mico_detection(Some(home.path()), app.clone());
    assert!(installed.detected && !installed.ready && !installed.can_sync_hook);
    assert_eq!(installed.status, "runtime_unavailable");
    assert!(installed.detail.contains("后台服务尚未就绪"));
    assert_eq!(installed.command_path, desktop.to_string_lossy());
    assert!(installed.activity_path.is_empty());
    let custom = home.path().join("custom-mico-home");
    fs::create_dir_all(custom.join("profiles/desk")).unwrap();
    let log = custom.join("profiles/desk/daemon.log");
    fs::write(&log, b"{}\n").unwrap();
    let logged = mico_detection(Some(&custom), app);
    assert!(logged.detected && logged.ready && !logged.can_sync_hook);
    assert_eq!(logged.status, "ready");
    assert_eq!(logged.command_path, desktop.to_string_lossy());
    assert_eq!(std::path::PathBuf::from(logged.activity_path), log);
}

#[test]
fn mico_rejects_directories_in_place_of_binaries() {
    let home = tempfile::tempdir().unwrap();
    for (name, invalid) in [("MiCo", "MiCo.exe"), ("MiCo Desktop", "resources/bin/mico.exe")] {
        let dir = home.path().join(name);
        fs::create_dir_all(dir.join("resources/bin")).unwrap();
        for path in ["MiCo.exe", "resources/bin/mico.exe"] {
            if path == invalid {
                fs::create_dir(dir.join(path)).unwrap();
            } else {
                fs::write(dir.join(path), b"binary").unwrap();
            }
        }
    }
    assert_eq!(mico_desktop_in(home.path()), None);
}

#[test]
fn pi_channel_is_read_only_on_all_platforms() {
    assert_eq!(normalize_agent_id("Pi").as_deref(), Some("pi"));
    assert_eq!(selected_agent_to_channel_id("pi"), "pi");
    assert_eq!(normalize_pet_channel_id("PI".into()), "pi");
    assert_eq!(usb_source_display_name("pi"), "Pi");
    assert_eq!(usb_state_source_from_file_stem("pi--session-abc"), "pi");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"pi"));
    assert!(!agent_uses_visible_composer("pi"));
    for platform in ["macos", "windows", "linux"] {
        assert!(device_voice_platform_block_reason("pi", platform).is_some());
    }
}

#[test]
fn opencode_channel_stays_state_only_and_is_registered() {
    assert_eq!(normalize_agent_id("OpenCode").as_deref(), Some("opencode"));
    assert_eq!(normalize_agent_id("open-code").as_deref(), Some("opencode"));
    assert_eq!(
        normalize_agent_id("opencode-cli").as_deref(),
        Some("opencode")
    );
    assert_eq!(selected_agent_to_channel_id("opencode"), "opencode");
    assert_eq!(normalize_pet_channel_id("OpenCode".into()), "opencode");
    assert_eq!(usb_source_display_name("opencode"), "OpenCode");
    assert_eq!(
        usb_state_source_from_file_stem("opencode--session-abc"),
        "opencode"
    );
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"opencode"));
    assert!(!agent_uses_visible_composer("opencode"));
    for platform in ["macos", "windows", "linux"] {
        assert!(device_voice_platform_block_reason("opencode", platform).is_some());
    }
    let detected = detect_opencode();
    assert_eq!(detected.id, "opencode");
    assert_eq!(detected.label, "OpenCode");
}

#[test]
fn cursor_agent_uses_the_hook_id_and_cli_inject_path() {
    assert_eq!(
        normalize_agent_id("Cursor").as_deref(),
        Some("cursor-agent")
    );
    assert_eq!(
        normalize_agent_id("cursor-agent").as_deref(),
        Some("cursor-agent")
    );
    assert_eq!(
        normalize_agent_id("Cursor Agent").as_deref(),
        Some("cursor-agent")
    );
    assert_eq!(selected_agent_to_channel_id("cursor-agent"), "cursor-agent");
    assert_eq!(normalize_pet_channel_id("cursor".into()), "cursor-agent");
    assert_eq!(usb_source_display_name("cursor-agent"), "Cursor");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"cursor-agent"));
    assert!(!agent_uses_visible_composer("cursor-agent"));
    let (detected, ready, status, detail) = classify_cursor_detection(None, false, false);
    assert!(!detected);
    assert!(!ready);
    assert_eq!(status, "not_found");
    assert!(detail.contains("hooks.json"));
    let (detected, ready, status, detail) =
        classify_cursor_detection(Some("cursor-agent"), true, true);
    assert!(detected);
    assert!(ready);
    assert_eq!(status, "ready");
    assert!(detail.contains("CLI"));
    let (detected, ready, status, _) = classify_cursor_detection(None, true, true);
    assert!(detected);
    assert!(!ready);
    assert_eq!(status, "state_only");
    let (_, ready, status, _) = classify_cursor_detection(Some("cursor-agent"), true, false);
    assert!(!ready);
    assert_eq!(status, "needs_hook");
    let payload =
        serde_json::json!({"view":"voice_input","state":"测试","type":"voice_ptt_streaming_stt"});
    let input = extract_usb_agent_input("input/action", &payload).unwrap();
    for session in ["", "auto", "default", "new"] {
        assert!(
            forward_usb_agent_input_to_bridge(&payload, &input, "cursor-agent", session)
                .unwrap_err()
                .contains("目标会话")
        );
    }
    let detected = detect_cursor();
    assert_eq!(detected.id, "cursor-agent");
    assert_eq!(detected.label, "Cursor");
}

#[test]
fn devin_channel_uses_current_visible_composer_and_cloud_source_identity() {
    assert_eq!(normalize_agent_id("Devin").as_deref(), Some("devin"));
    assert_eq!(
        normalize_agent_id("Devin Desktop").as_deref(),
        Some("devin")
    );
    assert_eq!(selected_agent_to_channel_id("devin"), "devin");
    assert_eq!(normalize_pet_channel_id("Devin".into()), "devin");
    assert_eq!(usb_source_display_name("devin"), "Devin");
    assert_eq!(usb_state_display_text("sleeping"), Some("已暂停"));
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"devin"));
    assert!(agent_uses_visible_composer("devin"));
    assert!(should_use_current_visible_session(false, false, "devin"));
    assert!(!should_locate_desktop_session(true, "devin"));
    assert!(!agent_streams_voice_draft("devin"));
    assert!(!device_voice_bound_target_is_addressable(
        false,
        &P4SessionBinding {
            agent_id: "devin".into(),
            session_id: "id".into(),
            session_title: "title".into(),
            session_title_unique: true,
            ..P4SessionBinding::default()
        }
    ));
    assert_eq!(codex_composer::DEVIN_DESKTOP_EXE_NAME, "devin.exe");
}

#[test]
fn deepseek_harness_aliases_preserve_bus_identity_and_final_only_visible_composer() {
    assert_eq!(
        normalize_agent_id("DeepSeek-Harness").as_deref(),
        Some("deepseek-harness")
    );
    assert_eq!(
        normalize_agent_id("deepseek").as_deref(),
        Some("deepseek-harness")
    );
    assert_eq!(
        normalize_agent_id("DSH").as_deref(),
        Some("deepseek-harness")
    );
    assert_eq!(
        selected_agent_to_channel_id("deepseek-harness"),
        "deepseek-harness"
    );
    assert_eq!(normalize_pet_channel_id("DSH".into()), "deepseek-harness");
    assert_eq!(
        usb_source_display_name("deepseek-harness"),
        "DeepSeek Harness"
    );
    assert_eq!(usb_source_display_name("dsh"), "DeepSeek Harness");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"deepseek-harness"));
    // State/session routing keeps the DSH bus identity; voice uses its
    // owned semantic composer and inserts one final draft, not partials.
    assert!(agent_uses_visible_composer("deepseek-harness"));
    assert!(!agent_streams_voice_draft("deepseek-harness"));
    assert!(!should_locate_desktop_session(true, "deepseek-harness"));
    assert!(device_voice_platform_block_reason("deepseek-harness", "windows").is_none());
    assert!(device_voice_platform_block_reason("deepseek-harness", "macos").is_none());
}

#[test]
fn minimax_voice_only_uses_the_current_desktop_conversation() {
    for alias in ["minimax", "MiniMax Agent", "MiniMax Code", "minimax-code"] {
        assert_eq!(usb_source_display_name(alias), "MiniMax Code");
    }
    assert!(should_use_current_visible_session(false, false, "minimax"));
    assert!(!should_locate_desktop_session(true, "minimax"));
    assert!(!device_voice_bound_target_is_addressable(false, &P4SessionBinding {
        agent_id: "minimax".into(),
        session_id: "not-a-desktop-link".into(),
        session_title: "task".into(),
        session_title_unique: true,
        ..P4SessionBinding::default()
    }));
    for platform in ["macos", "windows"] {
        assert!(device_voice_platform_block_reason("minimax", platform).is_none());
    }
}

#[test]
fn qianwen_work_channel_uses_current_visible_composer_and_aliases() {
    assert_eq!(
        normalize_agent_id("qianwen-work").as_deref(),
        Some("qianwen-work")
    );
    assert_eq!(
        normalize_agent_id("QwenWorkCN").as_deref(),
        Some("qianwen-work")
    );
    assert_eq!(
        normalize_agent_id("qwen-work").as_deref(),
        Some("qianwen-work")
    );
    assert_eq!(selected_agent_to_channel_id("qianwen-work"), "qianwen-work");
    assert_eq!(
        normalize_pet_channel_id("QwenWorkCN".into()),
        "qianwen-work"
    );
    assert_eq!(usb_source_display_name("qianwen-work"), "千问办公");
    assert_eq!(visible_composer_agent_label("qianwen-work"), "千问办公");
    assert!(KNOWN_USB_STATE_SOURCES.contains(&"qianwen-work"));
    assert!(agent_uses_visible_composer("qianwen-work"));
    assert!(!agent_streams_voice_draft("qianwen-work"));
    assert!(should_use_current_visible_session(
        false,
        false,
        "qianwen-work"
    ));
    assert!(!should_locate_desktop_session(true, "qianwen-work"));
    assert!(!device_voice_bound_target_is_addressable(
        false,
        &P4SessionBinding {
            agent_id: "qianwen-work".into(),
            session_id: "id".into(),
            session_title: "title".into(),
            session_title_unique: true,
            ..P4SessionBinding::default()
        }
    ));
    assert!(device_voice_platform_block_reason("qianwen-work", "windows").is_none());
    assert!(device_voice_platform_block_reason("qianwen-work", "macos").is_none());
    let detected =
        detect_desktop_work_agent("qianwen-work", "千问办公", &["QwenWorkCN", "QwenWork"]);
    assert_eq!(detected.id, "qianwen-work");
    assert_eq!(detected.label, "千问办公");
    assert!(!detected.can_sync_hook);
}

#[test]
fn deepseek_harness_usb_source_ranks_between_codex_and_claude() {
    let dsh_score = score_usb_source("deepseek-harness");
    assert!(dsh_score < score_usb_source("codex"));
    assert!(dsh_score > score_usb_source("claude-code"));
    assert!(dsh_score > score_usb_source("openclaw"));

    let selected = Some("deepseek-harness".to_string());
    assert!(usb_source_allowed_by_follow("deepseek-harness", &selected));
    assert!(!usb_source_allowed_by_follow("codex", &selected));
}

#[test]
fn openclaw_status_bridge_identity_alone_is_not_an_installed_cli() {
    let (detected, status, detail) = openclaw_detection(None, true);
    assert!(!detected);
    assert_eq!(status, "not_found");
    assert!(detail.contains("状态桥身份"));
}

#[test]
fn openclaw_cli_detection_stays_ready_with_or_without_bridge_identity() {
    for has_status_bridge_identity in [true, false] {
        let (detected, status, _) =
            openclaw_detection(Some("/tmp/openclaw"), has_status_bridge_identity);
        assert!(detected);
        assert_eq!(status, "ready");
    }
}

#[test]
fn default_audio_cues_refresh_without_overwriting_uploaded_cues() {
    let temp = tempfile::tempdir().unwrap();
    let appearance = temp.path().join("appearance");
    let clips = temp.path().join("clips");
    fs::create_dir_all(appearance.join("videos")).unwrap();
    fs::create_dir_all(&clips).unwrap();
    fs::write(clips.join("done.wav"), b"new default").unwrap();
    fs::write(appearance.join("videos/done.wav"), b"old default").unwrap();
    let manifest = appearance.join("manifest.json");
    fs::write(&manifest, r#"{"families":[{"family":"done","ok":true}]}"#).unwrap();
    ensure_default_appearance_audio_cues(&appearance, &clips).unwrap();
    assert_eq!(
        fs::read(appearance.join("videos/done.wav")).unwrap(),
        b"new default"
    );
    fs::write(
        &manifest,
        r#"{"families":[{"family":"done","ok":true,"audioPath":"videos/done.wav"}]}"#,
    )
    .unwrap();
    fs::write(appearance.join("videos/done.wav"), b"user uploaded cue").unwrap();
    ensure_default_appearance_audio_cues(&appearance, &clips).unwrap();
    assert_eq!(
        fs::read(appearance.join("videos/done.wav")).unwrap(),
        b"user uploaded cue"
    );
}

#[test]
fn protected_builtin_follow_selects_device_assets_without_audio_dependency() {
    assert!(prefer_device_builtin_for_follow(
        "builtin-terrier",
        true,
        true,
        true
    ));
    assert!(prefer_device_builtin_for_follow(
        "builtin-terrier",
        true,
        false,
        false
    ));
    assert!(!prefer_device_builtin_for_follow(
        "builtin-terrier",
        true,
        true,
        false
    ));
    assert!(!prefer_device_builtin_for_follow(
        "custom-avatar",
        true,
        true,
        true
    ));
    assert!(!prefer_device_builtin_for_follow(
        "builtin-terrier",
        false,
        true,
        true
    ));
}

#[test]
fn builtin_slot_reuse_respects_audio_overrides_and_ignores_stale_prepared_files() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(!builtin_terrier_has_audio_overrides(tmp.path()).unwrap());
    fs::create_dir_all(tmp.path().join("p4-ready")).unwrap();
    assert!(!builtin_terrier_has_audio_overrides(tmp.path()).unwrap());
    let path = tmp.path().join("audio-overrides.json");
    fs::write(&path, r#"{"done":"audio-overrides/done.wav"}"#).unwrap();
    assert!(builtin_terrier_has_audio_overrides(tmp.path()).unwrap());
    fs::write(&path, "{}").unwrap();
    assert!(!builtin_terrier_has_audio_overrides(tmp.path()).unwrap());
    fs::write(&path, "broken").unwrap();
    assert!(builtin_terrier_has_audio_overrides(tmp.path()).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn macos_claude_discovery_prefers_newest_desktop_managed_runtime() {
    let home = tempfile::tempdir().unwrap();
    let runtime_root = home
        .path()
        .join("Library")
        .join("Application Support")
        .join("Claude")
        .join("claude-code");
    for version in ["2.1.9", "2.1.10", "2.2.0"] {
        let executable = runtime_root
            .join(version)
            .join("claude.app")
            .join("Contents")
            .join("MacOS")
            .join("claude");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::write(executable, version).unwrap();
    }

    let candidates = macos_claude_desktop_cli_candidates(Some(home.path()));
    assert_eq!(
        candidates
            .first()
            .and_then(|path| path.ancestors().nth(4))
            .and_then(Path::file_name)
            .and_then(|name| name.to_str()),
        Some("2.2.0")
    );
    assert_eq!(
        find_claude_executable(Some(home.path())).as_deref(),
        candidates.first().and_then(|path| path.to_str())
    );
}

#[cfg(target_os = "macos")]
#[test]
fn macos_agent_discovery_uses_user_and_system_application_directories() {
    let home = tempfile::tempdir().unwrap();
    let app = home.path().join("Applications").join("Claude.app");
    fs::create_dir_all(&app).unwrap();
    let directories = macos_application_directories(Some(home.path()));
    assert!(directories.contains(&home.path().join("Applications")));
    assert!(directories.iter().any(|path| {
        path.parent() == Some(Path::new(std::path::MAIN_SEPARATOR_STR))
            && path.file_name().and_then(|name| name.to_str()) == Some("Applications")
    }));
    assert_eq!(
        find_claude_desktop_install(Some(home.path())).as_deref(),
        app.to_str()
    );
}

#[test]
fn dsh_detection_classifies_present_install() {
    let detection = classify_dsh_detection(
        Some(Path::new("DeepSeek Harness.app")),
        Some(Path::new("dsh-cli")),
        Some(Path::new("profile")),
        Some("0.2.1-rc.5"),
    );
    assert!(detection.detected);
    assert!(detection.ready);
    assert_eq!(detection.status, "ready");
    assert!(detection.detail.contains("DeepSeek Harness"));
    assert!(detection.detail.contains("v0.2.1-rc.5"));
    assert!(detection.detail.contains("dsh-cli"));
}

#[test]
fn dsh_detection_classifies_absent_install() {
    let detection = classify_dsh_detection(None, None, None, None);
    assert!(!detection.detected);
    assert!(!detection.ready);
    assert_eq!(detection.status, "not_found");
    assert!(detection.detail.contains("未检测到 DeepSeek Harness"));
}

#[test]
fn dsh_detection_accepts_cli_or_profile_only_hosts() {
    let cli_only = classify_dsh_detection(None, Some(Path::new("dsh-cli")), None, None);
    assert!(cli_only.detected);
    assert!(cli_only.detail.contains("CLI"));
    assert!(cli_only.detail.contains("dsh-cli"));

    let profile_only = classify_dsh_detection(None, None, Some(Path::new("profile")), None);
    assert!(profile_only.detected);
    assert!(profile_only.detail.contains("配置"));
}

#[test]
fn dsh_bundle_version_is_read_from_text_info_plist() {
    let plist = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
  <dict>
    <key>CFBundleShortVersionString</key>
    <string>0.2.1-rc.5</string>
  </dict>
</plist>"#;
    assert_eq!(
        parse_dsh_plist_version(plist).as_deref(),
        Some("0.2.1-rc.5")
    );
    assert_eq!(
        parse_dsh_plist_version(r#"<plist version="1.0"><dict/></plist>"#),
        None
    );
}

#[test]
fn dsh_bundled_cli_lives_inside_app_bundle_resources() {
    let cli = dsh_bundled_cli_path(Path::new("DeepSeek Harness.app"));
    assert!(cli.ends_with(Path::new("Contents/Resources/runtime/cli/bin/dsh")));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_dsh_detection_uses_app_bundle_cli_and_desktop_profile() {
    let home = tempfile::tempdir().unwrap();
    let app = home
        .path()
        .join("Applications")
        .join("DeepSeek Harness.app");
    let bundled_cli = dsh_bundled_cli_path(&app);
    fs::create_dir_all(bundled_cli.parent().unwrap()).unwrap();
    fs::write(&bundled_cli, b"#!/bin/sh\n").unwrap();
    fs::write(
            app.join("Contents").join("Info.plist"),
            br#"<plist version="1.0"><dict><key>CFBundleShortVersionString</key><string>9.9.9</string></dict></plist>"#,
        )
        .unwrap();
    let profile = home.path().join(".dsh").join("profiles").join("desktop");
    fs::create_dir_all(&profile).unwrap();

    let detected = detect_dsh_with_home(Some(home.path()));
    assert_eq!(detected.id, "deepseek-harness");
    assert_eq!(detected.label, "DeepSeek Harness");
    assert!(detected.detected);
    assert!(detected.ready);
    assert_eq!(
        detected.command_path,
        bundled_cli.to_string_lossy().into_owned()
    );
    assert_eq!(detected.config_path, profile.to_string_lossy().into_owned());
    assert_eq!(detected.activity_path, app.to_string_lossy().into_owned());
    assert!(detected.detail.contains("9.9.9"));
}

#[test]
fn bundled_firmware_version_comparison_is_numeric_and_suffix_tolerant() {
    assert_eq!(
        compare_firmware_versions("0.7.28-p4", "0.7.29-p4").unwrap(),
        VersionOrdering::Less
    );
    assert_eq!(
        compare_firmware_versions("v0.7.29", "0.7.29-p4").unwrap(),
        VersionOrdering::Equal
    );
    assert_eq!(
        compare_firmware_versions("0.8.0-p4", "0.7.29-p4").unwrap(),
        VersionOrdering::Greater
    );
    assert!(compare_firmware_versions("unknown", "0.7.29-p4").is_err());
    // Equal numeric cores are ordered by the -rNNN build revision.
    assert_eq!(parse_firmware_revision("0.7.103-p4-r144"), 144);
    assert_eq!(parse_firmware_revision("0.7.103-p4-r142-framework"), 142);
    assert_eq!(parse_firmware_revision("0.7.34-p4"), 0);
    assert_eq!(
        compare_firmware_versions("0.7.103-p4-r142-framework", "0.7.103-p4-r144").unwrap(),
        VersionOrdering::Less
    );
    assert_eq!(
        compare_firmware_versions("0.7.103-p4-r144", "0.7.103-p4-r144").unwrap(),
        VersionOrdering::Equal
    );
    assert_eq!(
        compare_firmware_versions("0.7.103-p4-r66", "0.7.103-p4-r144").unwrap(),
        VersionOrdering::Less
    );
    assert_eq!(
        compare_firmware_versions("0.7.104-p4-r1", "0.7.103-p4-r144").unwrap(),
        VersionOrdering::Greater
    );
}

fn write_test_clawpkg_dir(path: &Path) {
    fs::create_dir_all(path.join("runtime")).unwrap();
    fs::create_dir_all(path.join("assets")).unwrap();
    fs::write(
        path.join("component.json"),
        br#"{"id":"sync-snapshot","name":"Sync Snapshot","version":"1.0.0"}"#,
    )
    .unwrap();
    fs::write(
        path.join("negative-screen.json"),
        br#"{"dashboard":{"title":"Sync Snapshot"}}"#,
    )
    .unwrap();
    fs::write(path.join("buttons.json"), b"[]").unwrap();
    fs::write(path.join("runtime/widget.json"), br#"{"schema_version":1}"#).unwrap();
    fs::write(path.join("share.json"), br#"{"title":"Sync Snapshot"}"#).unwrap();
    fs::write(path.join("assets/.keep"), b"").unwrap();
}

#[test]
fn audio_begin_queue_state_is_backward_compatible_and_boolean_only() {
    assert!(!audio_begin_session_queue_empty(&serde_json::json!({})));
    assert!(!audio_begin_session_queue_empty(&serde_json::json!({
        "sessionQueueEmpty": "true"
    })));
    assert!(audio_begin_session_queue_empty(&serde_json::json!({
        "sessionQueueEmpty": true
    })));
}

#[test]
fn voice_prefers_the_foreground_agent_and_keeps_empty_queue_fallback() {
    assert!(should_use_current_visible_session(true, false, "codex"));
    assert!(should_use_current_visible_session(
        true,
        false,
        "claude-code"
    ));
    assert!(should_use_current_visible_session(false, true, "codex"));
    assert!(should_use_current_visible_session(
        false,
        true,
        "claude-code"
    ));
    assert!(should_use_current_visible_session(false, false, "codex"));
    assert!(!should_use_current_visible_session(true, true, "openclaw"));

    let stale_target = P4SessionBinding {
        agent_id: "codex".to_string(),
        session_id: "stale-session".to_string(),
        session_title: "stale title".to_string(),
        session_title_unique: true,
        ..P4SessionBinding::default()
    };
    assert!(!device_voice_bound_target_is_addressable(
        true,
        &stale_target
    ));
    assert!(device_voice_bound_target_is_addressable(
        false,
        &stale_target
    ));

    let source = include_str!("lib.rs");
    assert!(source.contains("CodexComposerBridge::is_agent_frontmost"));
    assert!(source.contains("falling back to device session"));
    assert!(source.contains("use_current_visible_session"));
}

#[test]
fn ptt_queues_capture_before_waiting_for_the_desktop_agent() {
    let source = include_str!("lib.rs");
    let start = source
        .split("fn start_device_voice_context(")
        .nth(1)
        .unwrap()
        .split("fn prepare_device_voice_agent(")
        .next()
        .unwrap();
    let publish = start.find("active.replace(context.clone())").unwrap();
    let worker = start.find(".spawn(move ||").unwrap();
    let prepare = start
        .find("prepare_device_voice_agent(&startup_context)")
        .unwrap();
    assert!(publish < worker && worker < prepare);
    assert!(!start.contains("activate_agent("));
    assert!(!start.contains("is_agent_frontmost("));
}

#[test]
fn wifi_voice_with_cards_keeps_the_selected_session_when_codex_is_frontmost() {
    let target = P4SessionBinding {
        agent_id: "codex".into(),
        session_id: "device-card".into(),
        ..Default::default()
    };
    assert!(!voice_needs_current_composer(&target, true, false, true));
    assert!(!voice_needs_current_composer(&target, false, false, true));
    assert!(voice_needs_current_composer(&target, true, true, true));
    assert!(voice_needs_current_composer(&target, true, false, false));

    let claude = P4SessionBinding {
        agent_id: "claude-code".into(),
        session_id: "device-card".into(),
        ..Default::default()
    };
    assert!(!voice_needs_current_composer(&claude, true, false, true));
    assert!(!voice_needs_current_composer(&claude, false, false, true));

    for agent in [
        "workbuddy",
        "devin",
        "deepseek-harness",
        "antigravity",
        "doubao-work",
        "qianwen-work",
        "trae",
        "qoder",
    ] {
        let desktop = P4SessionBinding {
            agent_id: agent.into(),
            session_id: "device-card".into(),
            ..Default::default()
        };
        assert!(
            voice_needs_current_composer(&desktop, true, false, true),
            "{agent} must use current visible composer over Wi-Fi even when cards exist",
        );
        assert!(
            voice_needs_current_composer(&desktop, false, false, true),
            "{agent} must wake current visible composer over Wi-Fi even when cards exist",
        );
    }
}

#[test]
fn queued_display_without_session_id_uses_validated_current_composer() {
    let mut target = P4SessionBinding {
        agent_id: "codex".into(),
        ..Default::default()
    };
    assert!(voice_needs_current_composer(&target, false, false, false));
    assert!(!device_voice_bound_target_is_addressable(false, &target));
    target.session_id = "known-session".into();
    assert!(voice_needs_current_composer(&target, false, false, false));
    assert!(!device_voice_bound_target_is_addressable(false, &target)); // no verified title
    target.agent_id = "openclaw".into();
    target.session_id.clear();
    assert!(!voice_needs_current_composer(&target, false, false, false));
}

#[test]
fn ssh_component_override_accepts_combined_encoder_rotation() {
    assert_eq!(
        canonical_binding_for_control("SW1 长按"),
        Some(("SW1", "button.sw1.long_press"))
    );
    assert_eq!(
        canonical_binding_for_control("旋钮双向旋转"),
        Some(("前方旋钮", "knob.rotate_cw / knob.rotate_ccw"))
    );
    assert_eq!(
        canonical_binding_for_control("摇杆向上"),
        Some(("前方摇杆", "joystick.up"))
    );
}

#[test]
fn widget_delete_targets_reject_path_and_ssh_option_injection() {
    assert!(is_safe_widget_id("token-usage"));
    assert!(!is_safe_widget_id("1-token-usage"));
    assert!(!is_safe_widget_id("-token-usage"));
    assert!(!is_safe_widget_id("../token-usage"));
    assert!(!is_safe_widget_id("Token Usage"));
    assert_eq!(
        normalize_widget_ssh_host("petagent@192.168.1.20").unwrap(),
        Some("petagent@192.168.1.20".to_string())
    );
    assert!(normalize_widget_ssh_host("-oProxyCommand=bad").is_err());
    assert!(normalize_widget_ssh_host("petagent@host;reboot").is_err());
}

#[test]
fn device_widget_inventory_normalizes_the_stable_frontend_contract() {
    let raw = serde_json::json!({
        "ok": true,
        "boardDeviceId": "p4-board-a",
        "runtime": "esp-p4",
        "queriedAtMs": 17,
        "activeWidgetId": "tomato-clock",
        "supportsMultiple": false,
        "maxInstalled": 1,
        "items": [{
            "id": "tomato-clock",
            "name": null,
            "kind": null,
            "version": null,
            "active": true,
            "manifestState": "valid",
            "removable": true
        }],
        "warnings": []
    });

    let inventory =
        normalize_device_widget_inventory(&raw, "usb", "esp-p4", Some("p4-board-a")).unwrap();
    assert!(inventory.ok);
    assert_eq!(inventory.freshness, "live");
    assert_eq!(inventory.transport, "usb");
    assert_eq!(inventory.runtime, "esp-p4");
    assert_eq!(inventory.board_device_id.as_deref(), Some("p4-board-a"));
    assert_eq!(inventory.active_widget_id.as_deref(), Some("tomato-clock"));
    assert!(!inventory.supports_multiple);
    assert_eq!(inventory.max_installed, Some(1));
    assert_eq!(inventory.items.len(), 1);
    assert_eq!(inventory.items[0].name, None);
    assert!(inventory.items[0].active);
}

#[test]
fn device_widget_inventory_rejects_a_different_usb_board_identity() {
    let error = normalize_device_widget_inventory(
        &serde_json::json!({
            "ok": true,
            "boardDeviceId": "board-b",
            "items": []
        }),
        "usb",
        "linux",
        Some("board-a"),
    )
    .unwrap_err();
    assert!(error.contains("身份不匹配"));
}

#[cfg(unix)]
#[test]
fn ssh_inventory_scanner_excludes_previous_and_tombstone_directories() {
    let root = tempfile::tempdir().unwrap();
    let widgets = root.path().join("widgets");
    fs::create_dir_all(widgets.join("active-widget")).unwrap();
    fs::create_dir_all(widgets.join("other-widget")).unwrap();
    fs::create_dir_all(widgets.join("old-widget.previous")).unwrap();
    fs::create_dir_all(widgets.join(".deleting-active-widget")).unwrap();
    fs::write(root.path().join(".active-widget"), "active-widget\n").unwrap();
    fs::write(
        root.path().join("device-config.json"),
        r#"{"boardDeviceId":"board-ssh"}"#,
    )
    .unwrap();
    fs::write(
        widgets.join("active-widget").join("component.json"),
        r#"{"id":"active-widget","name":"Active Widget","kind":"tool","version":"1.2.3"}"#,
    )
    .unwrap();

    let mut command = Command::new("python3");
    command.arg("-").arg(root.path());
    let raw = run_widget_inventory_python(command).unwrap();
    let inventory = normalize_device_widget_inventory(&raw, "ssh", "linux", None).unwrap();

    assert_eq!(inventory.board_device_id.as_deref(), Some("board-ssh"));
    assert_eq!(inventory.active_widget_id.as_deref(), Some("active-widget"));
    assert_eq!(
        inventory
            .items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec!["active-widget", "other-widget"]
    );
    assert_eq!(inventory.items[0].name.as_deref(), Some("Active Widget"));
    assert_eq!(inventory.items[0].kind.as_deref(), Some("tool"));
    assert_eq!(inventory.items[0].version.as_deref(), Some("1.2.3"));
    assert_eq!(inventory.items[1].manifest_state, "missing");
}

#[cfg(unix)]
#[test]
fn ssh_delete_of_an_inactive_widget_preserves_active_marker_and_page() {
    let root = tempfile::tempdir().unwrap();
    let widgets = root.path().join("widgets");
    fs::create_dir_all(widgets.join("active-widget")).unwrap();
    fs::create_dir_all(widgets.join("inactive-widget")).unwrap();
    fs::write(root.path().join(".active-widget"), "active-widget\n").unwrap();
    fs::write(root.path().join(".screen-page"), "stats").unwrap();

    let inactive_script = ssh_widget_delete_inner_script("inactive-widget");
    let status = Command::new("sh")
        .arg("-c")
        .arg(inactive_script)
        .arg("sh")
        .arg(root.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert!(!widgets.join("inactive-widget").exists());
    assert_eq!(
        fs::read_to_string(root.path().join(".active-widget")).unwrap(),
        "active-widget\n"
    );
    assert_eq!(
        fs::read_to_string(root.path().join(".screen-page")).unwrap(),
        "stats"
    );

    let active_script = ssh_widget_delete_inner_script("active-widget");
    let status = Command::new("sh")
        .arg("-c")
        .arg(active_script)
        .arg("sh")
        .arg(root.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert!(!widgets.join("active-widget").exists());
    assert_eq!(
        fs::read_to_string(root.path().join(".active-widget")).unwrap(),
        ""
    );
    assert_eq!(
        fs::read_to_string(root.path().join(".screen-page")).unwrap(),
        "main"
    );
}

#[test]
fn visible_composer_timeout_never_becomes_an_explicit_background_failure() {
    let outcome = classify_visible_composer_submit(Err(
        codex_composer::CodexComposerWaitError::CompletionTimeout,
    ));

    assert!(matches!(
        outcome,
        VisibleComposerSubmitOutcome::Unconfirmed(_)
    ));

    let start_outcome =
        classify_visible_composer_submit(Err(codex_composer::CodexComposerWaitError::StartTimeout));
    assert!(matches!(
        start_outcome,
        VisibleComposerSubmitOutcome::Unconfirmed(_)
    ));
}

#[test]
fn explicit_composer_failure_stays_on_the_foreground_delivery_path() {
    let outcome = classify_visible_composer_submit(Ok(Err("composer rejected".to_string())));

    assert_eq!(
        outcome,
        VisibleComposerSubmitOutcome::ExplicitFailure("composer rejected".to_string())
    );
}

#[test]
fn composer_readback_uncertainty_stays_unconfirmed() {
    let outcome = classify_visible_composer_submit(Ok(Err(
        "ChatGPT（Codex）macOS 提交结果未确认；为避免重复发送".to_string(),
    )));

    assert!(matches!(
        outcome,
        VisibleComposerSubmitOutcome::Unconfirmed(_)
    ));
}

#[test]
fn codex_receipt_absence_is_not_a_definite_send_failure() {
    for error in [
        "CODEX_SUBMIT_UNCONFIRMED: Codex 已尝试提交一次，尚未取得匹配的新消息回执",
        "Codex 已执行一次发送，但尚未取得匹配的新消息回执",
        "Codex 已执行一次发送，回执检查失败：消息回执流已变化",
    ] {
        assert!(matches!(
            classify_visible_composer_submit(Ok(Err(error.into()))),
            VisibleComposerSubmitOutcome::Unconfirmed(_)
        ));
    }
}

#[test]
fn p4_session_display_defaults_on_and_accepts_explicit_off() {
    let base = serde_json::json!({
        "boardDeviceId": "p4-board-a",
        "agentId": "codex",
        "sessionId": "session-a"
    });
    let default_input: SetP4SessionBindingInput = serde_json::from_value(base.clone()).unwrap();
    assert!(default_input.display_enabled);

    let mut disabled = base;
    disabled["displayEnabled"] = serde_json::json!(false);
    let disabled_input: SetP4SessionBindingInput = serde_json::from_value(disabled).unwrap();
    assert!(!disabled_input.display_enabled);
}

#[test]
fn p4_session_transition_metadata_is_backward_compatible_and_bounded() {
    let legacy: P4SessionQueueInput = serde_json::from_value(serde_json::json!({
        "id": "legacy",
        "title": "Legacy",
        "state": "working"
    }))
    .unwrap();
    assert_eq!(legacy.transition_revision, 0);
    assert_eq!(legacy.terminal_remaining_ms, 0);
    assert!(validate_p4_session_transition_metadata("working", 0, 0).is_ok());
    assert!(validate_p4_session_transition_metadata("done", 42, 60_000).is_ok());
    assert!(validate_p4_session_transition_metadata("error", 42, 60_001).is_err());
    assert!(validate_p4_session_transition_metadata("working", 42, 1).is_err());
    assert!(validate_p4_session_transition_metadata("done", 0, 1).is_err());
    assert!(
        validate_p4_session_transition_metadata("done", JSON_SAFE_INTEGER_MAX + 1, 1,).is_err()
    );
}

#[test]
fn desktop_build_identity_includes_version_git_state_and_protocol_schema() {
    let build = desktop_build_info();
    assert_eq!(build["version"], env!("CARGO_PKG_VERSION"));
    assert!(build["buildId"]
        .as_str()
        .is_some_and(|value| value.starts_with(env!("CARGO_PKG_VERSION"))));
    assert!(build["gitSha"]
        .as_str()
        .is_some_and(|value| !value.is_empty()));
    assert!(build["dirty"].is_boolean());
    assert_eq!(build["protocolSchema"], 7);
}

#[test]
fn follow_reset_io_keeps_metadata_readable_and_unknown_does_not_commit() {
    let binding = Mutex::new(P4SessionBinding {
        board_device_id: "test-board".into(),
        agent_id: "workbuddy".into(),
        session_id: "old-session".into(),
        generation: 4,
        ..P4SessionBinding::default()
    });
    let mut attempts = 0;
    let failed = reset_p4_session_binding_after_send(&binding, "test-board", "codex", || {
        attempts += 1;
        assert!(
            binding.try_lock().is_ok(),
            "RX/ASR metadata read must not wait on wire IO"
        );
        Err("unknown serial result".into())
    });
    assert!(failed.is_err());
    assert_eq!(attempts, 1, "unknown send must not replay");
    assert_eq!(binding.lock().unwrap().agent_id, "workbuddy");
    assert_eq!(binding.lock().unwrap().session_id, "old-session");
    assert!(
        reset_p4_session_binding_after_send(&binding, "test-board", "codex", || {
            assert!(binding.try_lock().is_ok());
            Ok(())
        })
        .unwrap()
    );
    assert_eq!(binding.lock().unwrap().agent_id, "codex");
    assert!(binding.lock().unwrap().session_id.is_empty());
    let mut restores = 0;
    assert!(
        !reset_p4_session_binding_after_send(&binding, "test-board", "codex", || {
            restores += 1;
            Ok(())
        })
        .unwrap()
    );
    assert_eq!(
        restores, 1,
        "restoring a saved target must refresh device sessions"
    );
}

#[test]
fn queued_follow_cannot_rebind_to_a_reconnected_generation_of_the_same_board() {
    let mut status = usb_serial::UsbSerialManager::new().status();
    status.connected = true;
    status.runtime = "esp-p4".into();
    status.board_device_id = "test-board".into();
    status.connection_id = "101".into();
    status.boot_id = "0123456789abcdef".into();
    assert_eq!(
        follow_connection_generation(&status, "test-board", "101", "0123456789abcdef"),
        Ok(101)
    );
    status.connection_id = "102".into();
    assert!(
        follow_connection_generation(&status, "test-board", "101", "0123456789abcdef").is_err()
    );
    status.connection_id = "101".into();
    status.boot_id = "ffffffffffffffff".into();
    assert!(
        follow_connection_generation(&status, "test-board", "101", "0123456789abcdef").is_err()
    );
    assert!(follow_connection_generation(&status, "test-board", "", "ffffffffffffffff").is_err());
    assert!(follow_connection_generation(&status, "test-board", "0", "ffffffffffffffff").is_err());
}

#[test]
fn p4_agent_switch_resets_exact_session_and_voice_target() {
    let mut current = P4SessionBinding {
        board_device_id: "p4-board-a".to_string(),
        agent_id: "codex".to_string(),
        session_id: "codex-session-a".to_string(),
        auto_follow: true,
        session_title: "Codex task".to_string(),
        session_cwd: "/tmp/codex".to_string(),
        session_title_unique: true,
        desktop_location: "located".to_string(),
        desktop_location_error: "stale".to_string(),
        generation: 7,
    };

    assert!(reset_p4_session_binding_for_agent(
        &mut current,
        "p4-board-a",
        "claude-code",
    ));
    assert_eq!(current.agent_id, "claude-code");
    assert!(current.session_id.is_empty());
    assert!(!current.auto_follow);
    assert!(current.session_title.is_empty());
    assert!(current.session_cwd.is_empty());
    assert!(!current.session_title_unique);
    assert_eq!(current.desktop_location, "not_requested");
    assert!(current.desktop_location_error.is_empty());
    assert_eq!(current.generation, 8);

    assert!(!reset_p4_session_binding_for_agent(
        &mut current,
        "p4-board-a",
        "claude-code",
    ));
    assert_eq!(current.generation, 8);
}

#[test]
fn p4_session_title_uses_workspace_to_disambiguate_codex_tasks() {
    let sessions = vec![
        P4SessionQueueInput {
            id: "one".to_string(),
            title: "修复语音".to_string(),
            cwd: r"D:\code\one".to_string(),
            content: String::new(),
            state: "working".to_string(),
            transition_revision: 0,
            terminal_remaining_ms: 0,
        },
        P4SessionQueueInput {
            id: "two".to_string(),
            title: "修复语音".to_string(),
            cwd: r"D:\code\two".to_string(),
            content: String::new(),
            state: "idle".to_string(),
            transition_revision: 0,
            terminal_remaining_ms: 0,
        },
    ];

    assert!(p4_session_target_is_unique(
        "修复语音",
        r"D:\code\one",
        &sessions
    ));
    assert!(!p4_session_target_is_unique("修复语音", "", &sessions));
}

#[test]
fn duplicate_codex_titles_in_one_workspace_are_not_safe_to_locate() {
    let sessions = vec![
        P4SessionQueueInput {
            id: "one".to_string(),
            title: "修复语音".to_string(),
            cwd: r"D:\code\one".to_string(),
            content: String::new(),
            state: "working".to_string(),
            transition_revision: 0,
            terminal_remaining_ms: 0,
        },
        P4SessionQueueInput {
            id: "two".to_string(),
            title: "修复语音".to_string(),
            cwd: r"D:\code\one".to_string(),
            content: String::new(),
            state: "idle".to_string(),
            transition_revision: 0,
            terminal_remaining_ms: 0,
        },
    ];

    assert!(!p4_session_target_is_unique(
        "修复语音",
        r"D:\code\one",
        &sessions
    ));
}

#[test]
fn only_explicit_desktop_session_actions_request_navigation() {
    assert!(!should_locate_desktop_session(false, "codex"));
    assert!(!should_locate_desktop_session(false, "claude-code"));
    assert!(should_locate_desktop_session(true, "codex"));
    assert!(should_locate_desktop_session(true, "claude-code"));
    assert!(!should_locate_desktop_session(true, "openclaw"));
}

#[test]
fn auto_voice_keeps_its_starting_target_during_queue_refresh() {
    let target = P4SessionBinding {
        board_device_id: "board-p4".to_string(),
        agent_id: "codex".to_string(),
        session_id: "session-a".to_string(),
        auto_follow: true,
        session_title: "会话 A".to_string(),
        generation: 7,
        ..P4SessionBinding::default()
    };
    let refreshed_auto = P4SessionBinding {
        session_id: "session-b".to_string(),
        session_title: "会话 B".to_string(),
        generation: 8,
        ..target.clone()
    };
    assert!(device_voice_binding_matches(&target, &refreshed_auto));

    let explicit_target = P4SessionBinding {
        session_id: "session-a".to_string(),
        auto_follow: false,
        ..target
    };
    let changed_explicit = P4SessionBinding {
        generation: 8,
        ..explicit_target.clone()
    };
    assert!(!device_voice_binding_matches(
        &explicit_target,
        &changed_explicit
    ));
}

#[test]
fn device_voice_agent_bus_route_uses_the_audio_begin_snapshot() {
    let target = P4SessionBinding {
        board_device_id: "board-p4".to_string(),
        agent_id: "codex".to_string(),
        session_id: "session-at-begin".to_string(),
        auto_follow: true,
        ..P4SessionBinding::default()
    };
    assert_eq!(
        frozen_device_voice_inject_target(
            "utterance-a",
            "board-p4",
            "utterance-a",
            "board-p4",
            &target,
            false,
        ),
        Some(("codex".to_string(), "session-at-begin".to_string()))
    );
    assert_eq!(
        frozen_device_voice_inject_target(
            "utterance-old",
            "board-p4",
            "utterance-a",
            "board-p4",
            &target,
            false,
        ),
        None
    );
    assert_eq!(
        frozen_device_voice_inject_target(
            "utterance-a",
            "board-other",
            "utterance-a",
            "board-p4",
            &target,
            false,
        ),
        None
    );
}

#[test]
fn device_voice_final_recognition_can_only_be_claimed_once() {
    let final_handled = AtomicBool::new(false);
    assert!(claim_device_voice_final(&final_handled));
    assert!(!claim_device_voice_final(&final_handled));
}

#[test]
fn only_unhandled_confirm_for_the_same_board_submits_a_ready_voice_draft() {
    let confirm = serde_json::json!({
        "action": "page_enter",
        "handledLocally": false,
        "boardDeviceId": "board-p4",
    });
    assert!(input_event_matches_device_voice_confirm(
        "input/event",
        &confirm,
        "board-p4",
        true,
        false,
    ));
    assert!(!input_event_matches_device_voice_confirm(
        "input/event",
        &serde_json::json!({ "action": "page_enter", "handledLocally": true, "boardDeviceId": "board-p4" }),
        "board-p4",
        true,
        false,
    ));
    assert!(!input_event_matches_device_voice_confirm(
        "input/event",
        &serde_json::json!({ "action": "page_enter", "handledLocally": false, "boardDeviceId": "other" }),
        "board-p4",
        true,
        false,
    ));
    assert!(!input_event_matches_device_voice_confirm(
        "input/event",
        &serde_json::json!({ "action": "page_enter", "handledLocally": false, "boardDeviceId": "board-p4" }),
        "board-p4",
        false,
        false,
    ));
}

#[test]
fn asr_final_stages_a_draft_and_does_not_call_the_submit_bridge() {
    let source = include_str!("lib.rs");
    let composer = include_str!("codex_composer.rs");
    assert!(source.contains("fn stage_device_voice_final("));
    assert!(source.contains("\"draft_ready\""));
    assert!(source.contains("bridge.confirm(revision, &text)"));
    assert!(!composer.contains("pub fn submit(&self"));
    assert!(source.contains("bridge.update_confirmed(revision, &text)"));
}

#[test]
fn workbuddy_only_receives_final_voice_text() {
    assert!(!agent_streams_voice_draft("workbuddy"));
    assert!(agent_streams_voice_draft("codex"));
    assert!(agent_streams_voice_draft("claude-code"));
    assert!(!agent_streams_voice_draft("mimocode"));
}

#[test]
fn device_voice_starts_asr_without_waiting_for_visible_composer_setup() {
    let source = include_str!("lib.rs");
    let startup_thread = source
        .find("pet-visible-composer-startup")
        .expect("visible composer startup thread");
    let recognizer_start = source
        .find("pc_audio::StreamingSpeechRecognizer::start")
        .expect("streaming recognizer startup");
    assert!(startup_thread < recognizer_start);
    assert!(source.contains("wait_for_visible_composer_startup(&context)"));
    assert!(source.contains("composer_startup_ready: Condvar"));
}

#[test]
fn macos_current_voice_activates_stabilizes_and_rebinds_the_composer() {
    let source = include_str!("codex_composer_macos.rs");
    assert!(source.contains("NSApplicationActivationOptions::ActivateAllWindows"));
    assert!(source.contains("AGENT_FRONTMOST_TIMEOUT"));
    assert!(source.contains("COMPOSER_STABILITY_TIMEOUT"));
    assert!(source.contains("COMPOSER_STABILITY_DELAY"));
    assert!(source.contains("application == target.app"));
    assert!(source.contains("pinned.composer = composer.clone()"));
    assert!(source.contains("let target = find_current_visible_target(agent)"));
    assert!(source.contains("set_attribute(&AXAttribute::value()"));
    assert!(!source.contains("keyboard_fallback"));
    assert!(!source.contains("PMF{}"));
    assert!(!source.contains("verify_empty_composer_probe"));
    assert!(!source.contains("输入框已有用户草稿，已拒绝覆盖"));
    assert!(!source.contains("当前会话或输入框在语音输入期间发生变化"));
}

#[test]
fn unresolved_auto_refresh_preserves_the_last_exact_codex_task() {
    let current = P4SessionBinding {
        board_device_id: "board-p4".to_string(),
        agent_id: "codex".to_string(),
        session_id: "session-a".to_string(),
        auto_follow: true,
        ..P4SessionBinding::default()
    };
    assert!(should_preserve_exact_auto_binding(
        &current, "board-p4", "codex", "", true
    ));
    assert!(!should_preserve_exact_auto_binding(
        &current,
        "board-p4",
        "codex",
        "session-b",
        true
    ));
    assert!(!should_preserve_exact_auto_binding(
        &current, "board-p4", "codex", "", false
    ));
}

#[test]
fn p4_voice_button_accepts_all_three_switches() {
    assert_eq!(
        normalize_voice_button(Some("sw1.hold".into())).unwrap(),
        "sw1.hold"
    );
    assert_eq!(
        normalize_voice_button(Some("button.sw2.hold".into())).unwrap(),
        "sw2.hold"
    );
    assert_eq!(
        normalize_voice_button(Some("sw3".into())).unwrap(),
        "sw3.hold"
    );
}

#[test]
fn normalize_empty_bridge_profile_keeps_unbound_timestamp_zero() {
    let profile = normalize_bridge_profile(BridgeProfileFile::default());

    assert_eq!(profile.updated_at, 0);
}

#[test]
fn normalize_saved_bridge_profile_backfills_timestamp() {
    let profile = normalize_bridge_profile(BridgeProfileFile {
        desktop_device_id: "linux-pet-01".to_string(),
        mqtt_url: "mqtt://broker.openclaw.example:1883".to_string(),
        ..BridgeProfileFile::default()
    });

    assert!(profile.updated_at > 0);
}

#[test]
fn build_usb_restore_speech_text_prefers_explicit_text_fields() {
    let payload = serde_json::json!({
        "state": "tool_running",
        "displayText": "正在执行上一条任务",
    });
    let text = build_usb_restore_speech_text("codex", &payload).unwrap_or_default();
    assert_eq!(text, "正在执行上一条任务");
}

#[test]
fn build_usb_restore_speech_text_falls_back_to_state_label() {
    let payload = serde_json::json!({
        "state": "working",
    });
    let text = build_usb_restore_speech_text("codex", &payload).unwrap_or_default();
    assert_eq!(text, "工作中");
}

#[test]
fn restore_pet_status_ignores_identity_metadata_but_preserves_task_content() {
    for source in ["deepseek-harness", "codex", "workbuddy", "future-agent"] {
        let payload = serde_json::json!({"state":"working", "title":"ProviderIdentity",
                "statusText":"ProviderIdentity", "status_text":"ProviderIdentity"});
        assert_eq!(
            build_usb_restore_speech_text(source, &payload).as_deref(),
            Some("工作中")
        );
        let content = serde_json::json!({"state":"working", "statusText":"metadata", "text":"DeepSeek Harness"});
        assert_eq!(
            build_usb_restore_speech_text(source, &content).as_deref(),
            Some("DeepSeek Harness")
        );
    }
}

#[test]
fn usb_active_speech_text_uses_current_follow_source() {
    let payload = serde_json::json!({
        "source": "codex",
        "state": "working",
    });
    assert!(build_usb_active_speech_text("codex", &payload).is_none());
}

#[test]
fn usb_source_allowed_by_follow_prefers_selected_agent() {
    let selected = Some("claude-code".to_string());
    assert!(!usb_source_allowed_by_follow("codex", &None));

    assert!(usb_source_allowed_by_follow("claude-code", &selected));
    assert!(!usb_source_allowed_by_follow("codex", &selected));
}

#[test]
fn antigravity_requires_explicit_follow_and_can_switch_back() {
    let enabled = HashSet::from(["antigravity".to_string()]);
    let fallback = normalize_bridge_profile(BridgeProfileFile {
        enabled_agents: enabled.iter().cloned().collect(),
        ..BridgeProfileFile::default()
    });
    assert!(fallback.selected_agent_id.is_empty());
    assert!(!usb_source_allowed_by_follow("antigravity", &None));

    let selected = Some("antigravity".to_string());
    assert!(usb_source_allowed_by_follow("antigravity", &selected));
    assert!(!usb_source_allowed_by_follow("codex", &selected));

    let next = Some("codex".to_string());
    assert!(usb_source_allowed_by_follow("codex", &next));
    assert!(!usb_source_allowed_by_follow("antigravity", &next));
    assert!(require_detected_follow_target("codex").is_ok());
    assert!(agent_uses_visible_composer("antigravity"));
    assert!(should_use_current_visible_session(
        false,
        false,
        "antigravity"
    ));
    assert!(!agent_streams_voice_draft("antigravity"));
    assert!(!device_voice_bound_target_is_addressable(
        false,
        &P4SessionBinding {
            agent_id: "antigravity".into(),
            session_id: "stale".into(),
            session_title: "stale".into(),
            session_title_unique: true,
            ..P4SessionBinding::default()
        }
    ));
    assert!(device_voice_platform_block_reason("antigravity", "macos").is_none());
    assert!(device_voice_platform_block_reason("antigravity", "windows").is_some());
}

#[test]
fn usb_source_state_selection_sends_only_the_strongest_candidate() {
    assert!(should_replace_usb_source_state(None, 10, 100));
    assert!(should_replace_usb_source_state(Some((10, 100)), 15, 90));
    assert!(should_replace_usb_source_state(Some((10, 100)), 10, 101));
    assert!(!should_replace_usb_source_state(Some((15, 100)), 10, 200));
    assert!(!should_replace_usb_source_state(Some((10, 100)), 10, 99));
}

#[test]
fn usb_desktop_identity_is_synced_before_auto_connect() {
    let source = include_str!("lib.rs");
    let (_, host) = source.split_once("fn run_host(").expect("native startup");
    let (before_connect, _) = host
        .split_once("start_usb_auto_connect(usb_for_auto,")
        .expect("startup should launch USB auto-connect");
    let (_, setup) = before_connect
        .split_once("let usb_for_auto = usb_manager.clone();")
        .expect("auto-connect should use the shared USB manager");
    assert!(
        setup.contains("sync_usb_desktop_device_id(&usb_for_auto)"),
        "USB identity must be supplied to the shared manager before auto-connect"
    );
    let (_, sync) = source.split_once("fn sync_usb_desktop_device_id(").unwrap();
    let (sync, _) = sync.split_once("\n}").unwrap();
    let (before_ack, _) = sync
        .split_once("usb_manager.set_desktop_device_id(&id);")
        .expect("USB acknowledgements must use the persisted desktop id");
    assert!(before_ack.contains("let id = get_or_create_desktop_device_id_inner()?;"));
}

#[test]
fn replacing_device_recording_is_silent_and_duplicate_begin_is_ignored() {
    let source = include_str!("lib.rs");

    assert!(source.contains("fn supersede_device_voice_context("));
    assert!(source.contains(
        "stop_device_voice_context(context, \"superseded by a new device recording\", false)"
    ));
    assert!(
        source.contains("event.get(\"duplicate\").and_then(|value| value.as_bool()) != Some(true)")
    );
}

#[test]
fn verified_usb_binding_becomes_the_most_recent_device() {
    let mut bindings = vec![
        DeviceBinding {
            board_device_id: "board-current".to_string(),
            desktop_device_id: "desktop-a".to_string(),
            wifi_ssid: "USB(/dev/old)".to_string(),
            bound_at: 1,
        },
        DeviceBinding {
            board_device_id: "board-other".to_string(),
            desktop_device_id: "desktop-a".to_string(),
            wifi_ssid: "USB(/dev/other)".to_string(),
            bound_at: 2,
        },
    ];

    upsert_device_binding(
        &mut bindings,
        DeviceBinding {
            board_device_id: "board-current".to_string(),
            desktop_device_id: "desktop-a".to_string(),
            wifi_ssid: "USB(/dev/current)".to_string(),
            bound_at: 3,
        },
    );

    assert_eq!(bindings.len(), 2);
    let latest = bindings.last().expect("latest binding");
    assert_eq!(latest.board_device_id, "board-current");
    assert_eq!(latest.wifi_ssid, "USB(/dev/current)");
    assert_eq!(latest.bound_at, 3);
}

#[test]
fn usb_auto_connect_refreshes_binding_and_replays_bridge_state() {
    let auto_connect = include_str!("usb_discovery.rs");
    assert!(auto_connect.contains("persist_connected_usb_binding("));
    assert!(auto_connect.contains("forward_current_state_after_usb_connect("));
}

#[test]
fn usb_host_heartbeat_runs_independently_from_state_forwarding() {
    let source = include_str!("lib.rs");
    let delivery = include_str!("agent_delivery.rs");
    let state_forwarder = &delivery[delivery.find("fn start_usb_state_forwarder(").unwrap()..];
    assert!(delivery.contains("fn start_usb_host_heartbeat("));
    assert!(source.contains("start_usb_host_heartbeat(usb_for_auto.clone())"));
    assert!(!state_forwarder.contains("system/heartbeat"));
}

#[test]
fn build_usb_restore_speech_text_returns_none_without_state_or_text() {
    let payload = serde_json::json!({
        "reason": "heartbeat",
    });
    assert!(build_usb_restore_speech_text("codex", &payload).is_none());
}

#[test]
fn build_usb_restore_speech_text_skips_openclaw_fallback_text() {
    let payload = serde_json::json!({
        "state": "idle",
    });
    assert!(build_usb_restore_speech_text("openclaw", &payload).is_none());
}

#[test]
fn p4_agent_enter_event_becomes_safe_continue_injection() {
    let payload = serde_json::json!({
        "event": "button.sw2.short_press",
        "action": "agent_enter",
        "handledLocally": false,
    });
    let input = extract_usb_agent_input("input/event", &payload).unwrap();

    assert_eq!(input.text, "继续当前任务。");
    assert_eq!(input.button_event, "button.sw2.short_press");
    assert_eq!(input.input_type, "hardware-control");
}

#[test]
fn p4_custom_prompt_event_preserves_bounded_value() {
    let payload = serde_json::json!({
        "event": "button.sw3.short_press",
        "action": "agent_prompt",
        "value": "总结当前进度并继续。",
        "handledLocally": false,
    });
    let input = extract_usb_agent_input("input/event", &payload).unwrap();

    assert_eq!(input.text, "总结当前进度并继续。");
    assert_eq!(input.action_type, "agent_prompt");
}

#[test]
fn p4_local_page_events_are_not_forwarded_to_agent() {
    let payload = serde_json::json!({
        "event": "knob.rotate_cw",
        "action": "page_app",
        "handledLocally": true,
    });

    assert!(extract_usb_agent_input("input/event", &payload).is_none());
}

#[test]
fn p4_usb_audio_start_does_not_require_a_lan_address() {
    assert_eq!(
        resolve_audio_bridge_pc_ip("start", None, false).unwrap(),
        None
    );
}

#[test]
fn linux_audio_start_keeps_an_explicit_lan_address() {
    assert_eq!(
        resolve_audio_bridge_pc_ip("start", Some("192.168.1.25".to_string()), true).unwrap(),
        Some("192.168.1.25".to_string())
    );
}

#[test]
fn compact_usb_state_preserves_stats_inputs_for_p4() {
    let payload = serde_json::json!({
        "state": "working",
        "sessionTitle": "pet dev",
        "tokenUsage": {
            "totalTokens": 18432,
            "modelContextWindow": 128000,
        },
        "dailyTokenUsage": {
            "totalTokens": 42000,
            "inputTokens": 30000,
            "outputTokens": 12000,
        },
        "metrics": {
            "latency": {"turnMs": 1234, "firstTokenMs": 400},
            "toolCalls": 3,
            "contextUsagePct": 14.4,
        },
        "tsMs": 1780000000000u64,
    });

    let compact = compact_usb_state_payload("codex", &payload);
    assert_eq!(compact["source"], "codex");
    assert_eq!(compact["tokenUsage"]["totalTokens"], 42000);
    assert_eq!(compact["tokenUsage"]["inputTokens"], 30000);
    assert_eq!(compact["tokenUsagePeriod"], "today");
    assert_eq!(compact["metrics"]["latency"]["turnMs"], 1234);
    assert_eq!(compact["metrics"]["toolCalls"], 3);
}

#[test]
fn compact_usb_daily_stats_is_session_independent() {
    let payload = serde_json::json!({
        "sessionId": "session-device-is-not-showing",
        "dailyTokenUsage": {
            "totalTokens": 42000,
            "inputTokens": 30000,
            "outputTokens": 12000,
        },
        "tokenUsage": {"totalTokens": 99},
        "tsMs": 1780000000000u64,
    });

    let compact = compact_usb_daily_stats_payload("codex", &payload).unwrap();
    assert_eq!(compact["source"], "codex");
    assert_eq!(compact["tokenUsage"]["totalTokens"], 42000);
    assert_eq!(compact["tokenUsage"]["inputTokens"], 30000);
    assert_eq!(compact["tokenUsage"]["outputTokens"], 12000);
    assert_eq!(compact["tokenUsagePeriod"], "today");
    assert!(compact.get("sessionId").is_none());
}

#[test]
fn canonical_input_config_ack_resolves_waiter() {
    let request_id = "test-input-config-ack";
    let receiver = register_button_config_ack_waiter(request_id).unwrap();
    resolve_button_config_ack(
        "input/config-ack",
        &serde_json::json!({"requestId": request_id, "ok": true}),
    );

    assert_eq!(
        receiver.recv_timeout(Duration::from_millis(50)).unwrap()["ok"],
        true
    );
}

#[test]
fn button_config_allows_joystick_session_and_miniapp_proxy_actions() {
    assert!(is_allowed_button_config_event("joystick.up"));
    assert!(is_allowed_button_config_event("joystick.down"));
    assert!(is_allowed_button_config_action("session_next"));
    assert!(is_allowed_button_config_action("session_previous"));
    assert!(is_allowed_button_config_action("session_clear"));
    assert!(is_allowed_button_config_action("dsh_interrupt"));
    assert!(is_allowed_button_config_action("miniapp_screen_tap"));
    assert!(is_allowed_button_config_action("miniapp_screen_long_press"));
    assert!(is_allowed_button_config_action("component_center"));
    assert!(is_allowed_button_config_action("system_settings"));
    assert!(is_allowed_button_config_action("page_toggle"));
    assert!(is_allowed_button_config_action("page_enter"));
    assert!(is_allowed_button_config_action("page_back"));
    assert!(is_allowed_button_config_action("page_app"));
    assert!(!is_allowed_button_config_action("page_stats"));
}

#[test]
fn usb_state_payload_freshness_rejects_stale_payload_timestamps() {
    let payload = serde_json::json!({
        "source": "codex",
        "state": "done",
        "tsMs": 10_000,
    });

    assert!(!usb_state_payload_is_fresh(
        Path::new("/tmp/codex.json"),
        &payload,
        USB_STATE_MAX_AGE_MS + 10_001
    ));
}

#[test]
fn bridge_state_scan_is_bounded_and_ignores_non_json_files() {
    let directory = tempfile::tempdir().unwrap();
    for index in 0..(USB_BRIDGE_SCAN_MAX_FILES + 8) {
        fs::write(
            directory
                .path()
                .join(format!("codex--session-{index:024x}.json")),
            b"{}",
        )
        .unwrap();
    }
    fs::write(directory.path().join("ignored.tmp"), b"{}").unwrap();

    let other = directory.path().join("openclaw.json");
    fs::write(&other, b"{}").unwrap();
    let paths = recent_bridge_json_paths(directory.path(), current_timestamp_ms(), "codex");
    assert!(!paths.contains(&other));
    assert_eq!(
        recent_bridge_json_paths(directory.path(), current_timestamp_ms(), "openclaw"),
        vec![other]
    );

    assert_eq!(paths.len(), USB_BRIDGE_SCAN_MAX_FILES);
    assert!(paths
        .iter()
        .all(|path| { path.extension().and_then(|extension| extension.to_str()) == Some("json") }));
}

#[test]
fn stale_bridge_state_payload_is_removed_after_rejection() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("codex--session-stale.json");
    fs::write(&path, b"{}").unwrap();
    let payload = serde_json::json!({
        "source": "codex",
        "state": "done",
        "tsMs": 10_000,
    });

    assert!(!retain_fresh_usb_state_payload(
        &path,
        &payload,
        USB_STATE_MAX_AGE_MS + 10_001
    ));
    assert!(!path.exists());
}

#[test]
fn disabled_usb_sources_include_known_non_enabled_on_startup() {
    let previous = std::collections::HashSet::new();
    let next = std::collections::HashSet::from(["claude-code".to_string()]);
    let mut disabled: Vec<String> = disabled_usb_sources_for_filter(&previous, &next)
        .into_iter()
        .collect();
    disabled.sort();

    assert_eq!(
        disabled,
        vec![
            "codex".to_string(),
            "cursor-agent".to_string(),
            "deepseek-harness".to_string(),
            "devin".to_string(),
            "doubao-work".to_string(),
            "hermes".to_string(),
            "kiro".to_string(),
            "mico".to_string(),
            "mimocode".to_string(),
            "minimax".to_string(),
            "openclaw".to_string(),
            "opencode".to_string(),
            "orca".to_string(),
            "pi".to_string(),
            "qianwen-work".to_string(),
            "qoder".to_string(),
            "trae".to_string(),
            "workbuddy".to_string()
        ]
    );
}

#[test]
fn qoder_routing_labels_and_composer_capabilities_are_consistent() {
    assert!(agent_uses_visible_composer("qoder"));
    assert!(!agent_streams_voice_draft("qoder"));
    assert_eq!(device_voice_platform_block_reason("qoder", "macos"), None);
    assert_eq!(device_voice_platform_block_reason("qoder", "windows"), None);
    assert_eq!(visible_composer_agent_label("qoder"), "Qoder");
    assert!(should_use_current_visible_session(false, false, "qoder"));
    assert_eq!(normalize_agent_id("qoder-cn").as_deref(), Some("qoder"));
    assert_eq!(normalize_agent_id("Qoder CN").as_deref(), Some("qoder"));
    assert_eq!(usb_source_display_name("qoder"), "Qoder");
    assert_eq!(selected_agent_to_channel_id("qoder"), "qoder");
    assert_eq!(normalize_pet_channel_id("qoder-cn".to_string()), "qoder");
}

#[test]
fn p4_runtime_routes_to_p4_appearance_sync() {
    let p4_status = usb_serial::UsbConnectionStatus {
        connected: true,
        connection_id: String::new(),
        boot_id: String::new(),
        port_name: "COM42".to_string(),
        baud_rate: 4_000_000,
        board_device_id: "board-p4".to_string(),
        transport: "usb".to_string(),
        runtime: "esp-p4".to_string(),
        device_model: "ESP32-P4 + ESP32-C6".to_string(),
        firmware: "0.1.0-p4".to_string(),
        build_id: "0.1.0-p4+test".to_string(),
        git_sha: "test".to_string(),
        build_dirty: false,
        protocol_schema: 4,
        wire_protocol: "pet-usb-jsonl-v2".to_string(),
        capabilities: serde_json::json!({ "assetFormats": ["p4-mjpeg-v1"] }),
        board_wedged: false,
    };
    let p4_asset_format_status = usb_serial::UsbConnectionStatus {
        runtime: String::new(),
        capabilities: serde_json::json!({ "assetFormats": ["p4-mjpeg-v1"] }),
        ..p4_status.clone()
    };
    let linux_status = usb_serial::UsbConnectionStatus {
        runtime: "linux".to_string(),
        capabilities: serde_json::Value::Null,
        ..p4_status.clone()
    };

    assert_eq!(
        usb_appearance_sync_runtime(&p4_status).unwrap(),
        UsbAppearanceSyncRuntime::EspP4
    );
    assert_eq!(
        usb_appearance_sync_runtime(&p4_asset_format_status).unwrap(),
        UsbAppearanceSyncRuntime::EspP4
    );
    assert_eq!(
        usb_appearance_sync_runtime(&linux_status).unwrap(),
        UsbAppearanceSyncRuntime::Linux
    );
}

#[test]
fn appearance_sync_target_is_exact_for_serial_and_required_for_native_only() {
    assert_eq!(
        resolve_appearance_sync_board_device_id(true, "board-a", "").unwrap(),
        "board-a"
    );
    assert_eq!(
        resolve_appearance_sync_board_device_id(true, "board-a", "board-a").unwrap(),
        "board-a"
    );
    assert!(
        resolve_appearance_sync_board_device_id(true, "board-a", "board-b")
            .unwrap_err()
            .contains("目标设备已变化")
    );
    assert!(resolve_appearance_sync_board_device_id(false, "", "")
        .unwrap_err()
        .contains("需要明确的 boardDeviceId"));
    assert_eq!(
        resolve_appearance_sync_board_device_id(false, "", "board-native").unwrap(),
        "board-native"
    );
}

#[test]
fn copy_dir_recursive_counts_files_only() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("src");
    let dst = tmp.path().join("dst");
    std::fs::create_dir_all(src.join("subdir")).unwrap();
    std::fs::write(src.join("a.txt"), "alpha").unwrap();
    std::fs::write(src.join("subdir/b.txt"), "beta").unwrap();
    std::fs::write(src.join("subdir/c.txt"), "gamma").unwrap();
    let count = copy_dir_recursive(&src, &dst).unwrap();
    assert_eq!(count, 3);
    assert!(dst.join("a.txt").exists());
    assert!(dst.join("subdir/b.txt").exists());
    assert!(dst.join("subdir/c.txt").exists());
}

#[test]
fn component_sync_snapshot_survives_source_removal_and_cleans_its_own_root() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("source-widget");
    let cache_root = tmp.path().join("component-sync-cache");
    write_test_clawpkg_dir(&source);

    let snapshot = copy_clawpkg_sync_snapshot(&source, &cache_root).unwrap();
    fs::remove_dir_all(&source).unwrap();

    assert!(snapshot.join("component.json").is_file());
    assert!(
        crate::clawpkg::validate_clawpkg_at_path(&snapshot)
            .unwrap()
            .ok
    );
    assert!(release_clawpkg_sync_snapshot_at_path(&snapshot, &cache_root).unwrap());
    assert!(!snapshot.exists());
}

#[test]
fn component_sync_snapshot_rejects_missing_sources_and_outside_cleanup() {
    let tmp = tempfile::tempdir().unwrap();
    let cache_root = tmp.path().join("component-sync-cache");
    let missing = tmp.path().join("missing-widget");
    let error = copy_clawpkg_sync_snapshot(&missing, &cache_root).unwrap_err();
    assert!(error.contains("组件安装源已不存在"));

    fs::create_dir_all(&cache_root).unwrap();
    let outside = tmp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    let error = release_clawpkg_sync_snapshot_at_path(&outside, &cache_root).unwrap_err();
    assert!(error.contains("拒绝清理组件同步缓存目录之外"));
    assert!(outside.exists());
}

#[test]
fn install_skill_into_agent_creates_skills_subdir() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("source");
    std::fs::create_dir_all(src.join("references")).unwrap();
    std::fs::write(src.join("SKILL.md"), "---\nname: test\n---\nbody").unwrap();
    std::fs::write(src.join("references/notes.md"), "pc").unwrap();

    let agent_home = tmp.path().join(".fake-agent");
    std::fs::create_dir_all(&agent_home).unwrap();

    let snapshot = PetuiSkill::capture(&src).unwrap();
    let entry = install_skill_into_agent(&snapshot, &agent_home, "Fake Agent").unwrap();
    assert_eq!(entry.agent, "Fake Agent");
    assert_eq!(entry.file_count, 2);
    assert!(!entry.overwrote);
    assert!(agent_home.join("skills/petui/SKILL.md").exists());
    assert!(agent_home.join("skills/petui/references/notes.md").exists());
}

#[test]
fn install_skill_into_agent_preserves_unmanaged_and_legacy_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("source");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("SKILL.md"), "new content").unwrap();

    let agent_home = tmp.path().join(".fake-agent");
    let existing_skill = agent_home.join("skills/petui");
    std::fs::create_dir_all(&existing_skill).unwrap();
    std::fs::write(existing_skill.join("stale.md"), "stale").unwrap();
    let legacy_skill = agent_home.join("skills/petAgent-ui-generator");
    std::fs::create_dir_all(&legacy_skill).unwrap();
    std::fs::write(legacy_skill.join("obsolete.md"), "obsolete").unwrap();

    let snapshot = PetuiSkill::capture(&src).unwrap();
    assert!(install_skill_into_agent(&snapshot, &agent_home, "Fake Agent").is_err());
    assert_eq!(fs::read(existing_skill.join("stale.md")).unwrap(), b"stale");
    assert!(!existing_skill.join("SKILL.md").exists());
    assert_eq!(fs::read(legacy_skill.join("obsolete.md")).unwrap(), b"obsolete");
    let hidden_install_artifacts = std::fs::read_dir(agent_home.join("skills"))
        .unwrap()
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with(".petui.install-") || name.starts_with(".petui.backup-"))
        .collect::<Vec<_>>();
    assert!(hidden_install_artifacts.is_empty());
}

#[test]
fn petui_skill_reuses_one_snapshot_for_all_agents_and_never_caches_across_syncs() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("source");
    fs::create_dir_all(src.join("examples/empty")).unwrap();
    fs::write(src.join("SKILL.md"), "AAAA").unwrap();
    fs::write(src.join("examples/demo"), [0, 255, 1]).unwrap();
    let snapshot = PetuiSkill::capture(&src).unwrap();
    // Simulate a concurrent source replacement after the initial capture.
    fs::write(src.join("SKILL.md"), "BBBB").unwrap();
    let next = PetuiSkill::capture(&src).unwrap();
    for label in ["first", "second"] {
        let agent = temp.path().join(label);
        let installed = agent.join("skills/petui");
        let entry = install_skill_into_agent(&snapshot, &agent, label).unwrap();
        assert_eq!(entry.file_count, 2);
        assert_eq!(fs::read(installed.join("SKILL.md")).unwrap(), b"AAAA");
        assert!(installed.join("examples/empty").is_dir());
        assert!(snapshot.matches(&installed).unwrap());
        assert!(!next.matches(&installed).unwrap());
        fs::create_dir(installed.join("__pycache__")).unwrap();
        for name in ["__pycache__/local", ".DS_Store", "examples/module.pyc"] {
            fs::write(installed.join(name), "generated").unwrap();
        }
        let hit = install_skill_into_agent(&snapshot, &agent, label).unwrap();
        assert_eq!(hit.file_count, 0);
        assert!(!hit.overwrote);
        assert!(installed.join("__pycache__/local").is_file());
        assert!(install_skill_into_agent(&next, &agent, label).is_err());
        assert_eq!(fs::read(installed.join("__pycache__/local")).unwrap(), b"generated");
        fs::remove_dir_all(installed.join("__pycache__")).unwrap();
        fs::remove_file(installed.join(".DS_Store")).unwrap();
        fs::remove_file(installed.join("examples/module.pyc")).unwrap();
        let changed = install_skill_into_agent(&next, &agent, label).unwrap();
        assert!(changed.overwrote);
        assert_eq!(fs::read(installed.join("SKILL.md")).unwrap(), b"BBBB");
    }
}

#[test]
fn petui_skill_checks_exact_bytes_and_both_sides_of_the_directory_tree() {
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("source");
    fs::create_dir_all(src.join("empty")).unwrap();
    fs::write(src.join("SKILL.md"), b"old").unwrap();
    let snapshot = PetuiSkill::capture(&src).unwrap();
    let agent = temp.path().join("agent");
    let dst = agent.join("skills/petui");
    let file = dst.join("SKILL.md");
    let sync = || install_skill_into_agent(&snapshot, &agent, "test");
    sync().unwrap();
    let original_time = fs::metadata(&file).unwrap().modified().unwrap();
    fs::write(&file, b"new").unwrap();
    fs::File::options().write(true).open(&file).unwrap().set_modified(original_time).unwrap();
    assert!(!snapshot.matches(&dst).unwrap());
    assert!(sync().is_err());
    assert_eq!(fs::read(&file).unwrap(), b"new");
    fs::write(&file, b"old").unwrap();
    fs::write(dst.join("extra"), b"stale").unwrap();
    assert!(sync().is_err());
    assert_eq!(fs::read(dst.join("extra")).unwrap(), b"stale");
    fs::remove_file(dst.join("extra")).unwrap();
    fs::remove_dir(dst.join("empty")).unwrap();
    assert!(sync().is_err());
    assert!(!dst.join("empty").exists());
    fs::create_dir(dst.join("empty")).unwrap();
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(sync().is_err());
    assert!(file.is_dir());

}

#[cfg(unix)]
#[test]
fn petui_skill_never_traverses_file_directory_or_skills_root_links() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("source");
    fs::create_dir_all(src.join("scripts")).unwrap();
    let tool = src.join("scripts/petui");
    fs::write(&tool, b"executable").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let snapshot = PetuiSkill::capture(&src).unwrap();
    let agent = temp.path().join("agent");
    let dst = agent.join("skills/petui");
    let installed = dst.join("scripts/petui");
    let sync = || install_skill_into_agent(&snapshot, &agent, "test");
    sync().unwrap();
    assert_eq!(fs::metadata(&installed).unwrap().permissions().mode() & 0o777, 0o755);
    fs::remove_file(&installed).unwrap();
    symlink(&tool, &installed).unwrap();
    assert!(!snapshot.matches(&dst).unwrap());
    assert!(PetuiSkill::capture(&dst).is_err());
    assert!(sync().is_err());
    assert!(fs::symlink_metadata(&installed).unwrap().is_symlink());
    fs::remove_dir_all(dst.join("scripts")).unwrap();
    symlink(src.join("scripts"), dst.join("scripts")).unwrap();
    assert!(!snapshot.matches(&dst).unwrap());
    assert!(sync().is_err());
    let link = temp.path().join("source-link");
    symlink(&src, &link).unwrap();
    assert!(PetuiSkill::capture(&link).is_err());
    let other = temp.path().join("other");
    fs::create_dir(&other).unwrap();
    symlink(&src, other.join("skills")).unwrap();
    assert!(install_skill_into_agent(&snapshot, &other, "test").is_err());
    assert!(!src.join("petui").exists());
    assert_eq!(fs::read(&tool).unwrap(), b"executable");
}

#[test]
fn partial_bridge_profile_update_preserves_saved_mqtt_credentials() {
    let existing = BridgeProfileFile {
        mqtt_url: "mqtt://broker.example:1883".to_string(),
        mqtt_namespace: "desk".to_string(),
        mqtt_username: "device".to_string(),
        mqtt_password: "saved-secret".to_string(),
        desktop_device_id: "desktop-old".to_string(),
        pet_channel_id: "codex".to_string(),
        enabled_agents: vec!["codex".to_string()],
        selected_agent_id: "codex".to_string(),
        ..BridgeProfileFile::default()
    };
    let merged = merge_bridge_profile_input(
        existing,
        BridgeProfileInput {
            desktop_device_id: "desktop-new".to_string(),
            mqtt_url: None,
            mqtt_namespace: None,
            mqtt_username: None,
            mqtt_password: None,
            pet_channel_id: None,
            enabled_agents: Some(vec!["codex".to_string(), "claude-code".to_string()]),
            selected_agent_id: Some("claude-code".to_string()),
        },
    );

    assert_eq!(merged.mqtt_url, "mqtt://broker.example:1883");
    assert_eq!(merged.mqtt_username, "device");
    assert_eq!(merged.mqtt_password, "saved-secret");
    assert_eq!(merged.mqtt_namespace, "desk");
    assert_eq!(merged.pet_channel_id, "claude");
}

#[test]
fn legacy_broker_values_stay_on_disk_across_a_renderer_round_trip() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("profile.json");
    let legacy = serde_json::json!({
        "desktopDeviceId": "desktop-old",
        "mqttUrl": "mqtt://legacy-user:legacy-pass@broker.invalid:1883",
        "mqttNamespace": "board-routing",
        "mqttUsername": "legacy-user",
        "mqttPassword": " legacy-pass ",
        "selectedAgentId": "codex",
    });
    std::fs::write(&path, legacy.to_string()).unwrap();
    let saved = read_bridge_profile(&path).unwrap().unwrap();
    let public = build_bridge_profile_response(
        &path, apply_bridge_profile_defaults(normalize_bridge_profile(saved.clone())),
    );
    let mut response = serde_json::to_value(public).unwrap();
    assert_eq!(response["mqttNamespace"], "board-routing");
    assert_eq!(response["topicBase"], "board-routing/desktop-old");
    for name in ["mqttUrl", "mqttUsername", "mqttPassword"] {
        assert!(response.get(name).is_none());
    }
    assert!(!response.to_string().contains("legacy-pass"));
    for blank_fields in [false, true] {
        response["desktopDeviceId"] = "desktop-new".into();
        if blank_fields {
            response["mqttUrl"] = "".into();
            response["mqttUsername"] = " ".into();
            response["mqttPassword"] = serde_json::Value::Null;
        }
        let input: BridgeProfileInput = serde_json::from_value(response.clone()).unwrap();
        let updated = merge_bridge_profile_input(saved.clone(), input);
        device_bindings::write_json(&path, &updated).unwrap();
        let stored = read_bridge_profile(&path).unwrap().unwrap();
        assert_eq!(stored.desktop_device_id, "desktop-new");
        assert_eq!(stored.mqtt_url, saved.mqtt_url);
        assert_eq!(stored.mqtt_namespace, saved.mqtt_namespace);
        assert_eq!(stored.mqtt_username, saved.mqtt_username);
        assert_eq!(stored.mqtt_password, saved.mqtt_password);
    }
}

#[test]
fn managed_bridge_configuration_depends_on_desktop_identity_only() {
    let paths = BridgeRuntimePaths {
        config_dir: PathBuf::new(), log_path: PathBuf::new(), pid_path: PathBuf::new(),
        launch_script_path: PathBuf::new(), launch_agent_path: None,
    };
    let configured = |profile| {
        let profile = apply_bridge_profile_defaults(normalize_bridge_profile(profile));
        build_bridge_runtime_status(&profile, &paths, None, None, false, "inactive", String::new())
            .configured
    };
    let local = apply_bridge_profile_defaults(BridgeProfileFile::default());
    assert!(local.mqtt_url.is_empty() && local.mqtt_username.is_empty() && local.mqtt_password.is_empty());
    assert!(!configured(local));
    assert!(!configured(BridgeProfileFile {
        mqtt_url: "mqtt://legacy.invalid".into(), mqtt_password: "saved-secret".into(),
        ..Default::default()
    }));
    let input = serde_json::from_str(r#"{"desktopDeviceId":"desktop-a"}"#).unwrap();
    assert!(configured(merge_bridge_profile_input(BridgeProfileFile::default(), input)));
}

#[test]
fn managed_workers_remove_inherited_broker_variables_without_touching_agent_settings() {
    // Command::get_envs reports explicit removals as None even if the parent
    // has no such variable. Never change the test runner's own environment.
    let keys = [
        "MQTT_URL", "MQTT_USERNAME", "MQTT_PASSWORD", "PET_CLAW_MQTT_PASSWORD",
        "PET_MANAGER_BUNDLED_MQTT_URL", "PET_MANAGER_BUNDLED_MQTT_USERNAME",
        "PET_MANAGER_BUNDLED_MQTT_PASSWORD", "STATUS_NAMESPACE", "STATUS_DEVICE_ID",
    ];
    let mut command = Command::new("unused-managed-worker");
    command.env("CLAWD_SELECTED_AGENT_ID", "codex");
    for key in keys {
        command.env(key, "inherited-value");
    }
    remove_legacy_bridge_env(&mut command);
    for key in keys {
        assert!(command.get_envs().any(|(name, value)| name == key && value.is_none()), "{key}");
    }
    assert!(command.get_envs().any(|(name, value)| {
        name == "CLAWD_SELECTED_AGENT_ID" && value == Some(std::ffi::OsStr::new("codex"))
    }));
}

fn assert_bridge_script_has_no_broker_config(script: &str) {
    for marker in ["MQTT_", "STATUS_NAMESPACE", "STATUS_DEVICE_ID",
        "mqtt://example.invalid", "desktop-test", "saved-broker-fixture"] {
        assert!(!script.contains(marker), "unexpected broker setting: {marker}");
    }
}

#[cfg(target_os = "windows")]
#[test]
fn powershell_runner_is_written_with_utf8_bom() {
    let tmp = tempfile::tempdir().unwrap();
    let runner = tmp.path().join("run.ps1");

    write_powershell_script_utf8_bom(
        &runner,
        "Set-Location -LiteralPath 'C:\\Users\\TestUser\\.claw-pet'\n",
    )
    .unwrap();

    let bytes = std::fs::read(&runner).unwrap();
    assert_eq!(&bytes[0..3], &[0xEF, 0xBB, 0xBF]);
    assert!(String::from_utf8(bytes[3..].to_vec())
        .unwrap()
        .contains("TestUser"));
}

#[cfg(target_os = "windows")]
#[test]
fn windows_child_process_paths_remove_verbatim_prefixes_without_losing_unicode() {
    assert_eq!(
        child_process_path(Path::new(
            r"\\?\C:\Users\测试用户\AppData\Local\Pet Manager\bridge\runtime\node.exe"
        )),
        PathBuf::from(r"C:\Users\测试用户\AppData\Local\Pet Manager\bridge\runtime\node.exe")
    );
    assert_eq!(
        child_process_path(Path::new(r"\\?\UNC\server\share\Pet Manager\node.exe")),
        PathBuf::from(r"\\server\share\Pet Manager\node.exe")
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_bridge_launcher_quotes_paths_with_spaces_without_model_override() {
    let runtime_paths = BridgeRuntimePaths {
        config_dir: PathBuf::from(r"C:\Users\TestUser\.claw-pet"),
        log_path: PathBuf::from(r"C:\Users\TestUser\.claw-pet\logs\status-bridge.log"),
        pid_path: PathBuf::from(r"C:\Users\TestUser\.claw-pet\status-bridge.pid"),
        launch_script_path: PathBuf::from(r"C:\Users\TestUser\.claw-pet\run-status-bridge.ps1"),
        launch_agent_path: None,
    };
    let profile = BridgeProfileFile {
        mqtt_url: "mqtt://example.invalid:1883".to_string(),
        mqtt_namespace: "desk".to_string(),
        mqtt_username: "device".to_string(),
        mqtt_password: "saved-broker-fixture".to_string(),
        desktop_device_id: "desktop-test".to_string(),
        enabled_agents: vec!["codex".to_string()],
        selected_agent_id: "codex".to_string(),
        ..BridgeProfileFile::default()
    };
    let bridge_assets = ResolvedBridgeAssets {
        resource_root: PathBuf::from(r"\\?\C:\Users\TestUser\AppData\Local\Pet Manager\bridge"),
        workspace_root: PathBuf::from(
            r"\\?\C:\Users\TestUser\AppData\Local\Pet Manager\bridge\packages\clawd-backend-service",
        ),
        entry_path: PathBuf::from(
            r"\\?\C:\Users\TestUser\AppData\Local\Pet Manager\bridge\packages\clawd-backend-service\src\headless-mqtt.js",
        ),
    };
    let script = build_windows_bridge_launcher_script(
        &runtime_paths,
        &profile,
        &bridge_assets,
        Path::new(r"\\?\C:\Users\TestUser\AppData\Local\Pet Manager\bridge\runtime\node.exe"),
        bridge_runtime::Ports::DEFAULT,
    );

    assert_bridge_script_has_no_broker_config(&script);
    assert!(script.contains(r#"$entryArg = '"' + $entryPath + '"'"#));
    assert!(script.contains(
            "$process = Start-Process -PassThru -WindowStyle Hidden -FilePath $nodePath -ArgumentList $entryArg"
        ));
    assert!(script.contains(
            "Set-Content -LiteralPath 'C:\\Users\\TestUser\\.claw-pet\\status-bridge.pid' -Value $process.Id -Encoding ascii"
        ));
    assert!(script.contains(r"C:\Users\TestUser\AppData\Local\Pet Manager\bridge"));
    assert!(script.contains("$env:CLAWD_BRIDGE_PORT = '23333'"));
    assert!(script.contains("$env:CLAWD_BRIDGE_STRICT_PORT = '1'"));
    assert!(!script.contains(r"\\?\C:\Users"));
    assert!(!script.contains("CLAWD_CODEX_MODEL"));
    assert!(!script.contains("--model"));
}

#[test]
fn bridge_launch_script_exports_node_dir_on_path_for_cli_shims() {
    let tmp = tempfile::tempdir().unwrap();
    let script_path = tmp.path().join("run-status-bridge.sh");
    let log_path = tmp.path().join("logs").join("status-bridge.log");
    let bridge_root = tmp.path().join("bridge");
    let workspace_root = bridge_root.join(BRIDGE_WORKSPACE_RELATIVE_PATH);
    let entry_path = bridge_root.join(BRIDGE_ENTRY_RELATIVE_PATH);
    std::fs::create_dir_all(entry_path.parent().unwrap()).unwrap();
    std::fs::write(&entry_path, "console.log('bridge');").unwrap();

    let profile = BridgeProfileFile {
        mqtt_url: "mqtt://example.invalid:1883".to_string(),
        mqtt_namespace: "desk".to_string(),
        mqtt_username: "device".to_string(),
        mqtt_password: "saved-broker-fixture".to_string(),
        desktop_device_id: "desktop-test".to_string(),
        enabled_agents: vec!["codex".to_string()],
        selected_agent_id: "codex".to_string(),
        ..BridgeProfileFile::default()
    };
    let bridge_assets = ResolvedBridgeAssets {
        resource_root: bridge_root,
        workspace_root,
        entry_path,
    };

    write_launch_script(
        &script_path,
        &log_path,
        &profile,
        &bridge_assets,
        Path::new("/opt/pet-manager/runtime/node"),
    )
    .unwrap();

    let script = std::fs::read_to_string(script_path).unwrap();
    assert_bridge_script_has_no_broker_config(&script);
    assert!(script.contains("/opt/pet-manager/runtime"));
    assert!(script
        .contains("export NODE_PATH=\"$BRIDGE_ROOT/packages/clawd-backend-service/node_modules"));
    assert!(!script.contains("${PATH:+:$PATH}"));
    assert!(script.contains("export CLAWD_BRIDGE_PORT='23333'"));
    assert!(script.contains("export CLAWD_BRIDGE_STRICT_PORT=1"));
}

#[test]
fn private_directory_hardening_is_limited_to_claw_pet_trees() {
    assert!(is_managed_claw_pet_directory(Path::new(".claw-pet/logs")));
    assert!(is_managed_claw_pet_directory(Path::new(
        "/home/user/.claw-pet/logs"
    )));
    assert!(!is_managed_claw_pet_directory(Path::new("/tmp")));
    assert!(!is_managed_claw_pet_directory(Path::new(
        "/tmp/shared-config"
    )));
}

#[test]
fn stale_managed_pid_files_are_discarded_before_runtime_reuse() {
    let tmp = tempfile::tempdir().unwrap();
    let pid_path = tmp.path().join("managed.pid");
    std::fs::write(&pid_path, u32::MAX.to_string()).unwrap();

    assert_eq!(read_live_managed_pid(&pid_path), None);
    assert!(!pid_path.exists());
}

#[test]
fn build_windows_wlan_profile_xml_escapes_xml_and_encodes_hex_ssid() {
    let xml = build_windows_wlan_profile_xml("Cafe & <WiFi>", "p@ss<1>&\"2\"'3'").unwrap();
    assert!(xml.contains("<name>Cafe &amp; &lt;WiFi&gt;</name>"));
    assert!(xml.contains("<hex>436166652026203C576946693E</hex>"));
    assert!(xml.contains("<keyMaterial>p@ss&lt;1&gt;&amp;&quot;2&quot;&apos;3&apos;</keyMaterial>"));
    assert!(build_windows_wlan_profile_xml("", "secret").is_err());
    assert!(build_windows_wlan_profile_xml(&"a".repeat(33), "secret").is_err());
    assert!(build_windows_wlan_profile_xml("bad\nssid", "secret").is_err());
    assert!(build_windows_wlan_profile_xml("Cafe", "bad\0pass").is_err());
}

#[test]
fn bridge_cli_resolution_skips_inactive_tools_and_preserves_legacy_filters() {
    let mut profile = BridgeProfileFile::default();
    assert!(bridge_needs_shell(&profile));
    assert!(bridge_cli_path(&profile, "codex", || Some("cli".into())).is_some());
    profile.enabled_agents = vec!["devin".into(), "doubao-work".into()];
    profile.selected_agent_id = "devin".into();
    assert!(!bridge_needs_shell(&profile));
    assert!(bridge_cli_path(&profile, "codex", || panic!("unused CLI")).is_none());
    profile.selected_agent_id = "claude-code".into();
    assert!(bridge_needs_shell(&profile));
    assert!(bridge_cli_path(&profile, "claude-code", || Some("cli".into())).is_some());
    profile.selected_agent_id = "new-adapter".into();
    assert!(bridge_needs_shell(&profile));
}

#[test]
fn antigravity_draft_uncertainty_is_distinct_from_submission_and_other_agents() {
    for e in ["Antigravity 草稿写入未确认，未重复粘贴。", "语音草稿写入结果未确认，请检查输入框"] {
        assert!(super::device_voice_draft_unconfirmed("antigravity", e));
        assert!(!super::device_voice_draft_unconfirmed("workbuddy", e));
    }
    for e in ["COMPOSER_SUBMIT_UNCONFIRMED: Antigravity 提交结果未确认", "输入框已变化，语音草稿未追加。"] {
        assert!(!super::device_voice_draft_unconfirmed("antigravity", e));
    }
}

#[test]
fn usb_voice_frame_errors_are_distinct_from_recording_and_recognition_failures() {
    use super::device_voice_feedback::{display, relay_failure, INTERRUPTED, RECORDING_FAILED};
    for (topic, reason, expected) in [
        ("audio/chunk", "audio byte count mismatch", INTERRUPTED),
        ("audio/chunk", "audio sequence mismatch: expected 2, got 3", INTERRUPTED),
        ("audio/end", "audio stream checksum mismatch", INTERRUPTED),
        ("audio/chunk", "device microphone recording exceeds 30 seconds", RECORDING_FAILED),
        ("audio/error", "microphone unavailable", RECORDING_FAILED),
    ] {
        let code = relay_failure(topic, reason);
        assert_eq!(code, expected);
        let result = display("error", "private draft", code);
        assert_eq!(result.phase, "error");
        assert!(result.draft_outcome.is_none());
        assert!(!result.text.contains("识别失败") && !result.text.contains("发送失败"));
    }
}

#[test]
fn windows_cli_resolution_skips_npm_shell_and_powershell_siblings_in_every_directory() {
    let sandbox = tempfile::tempdir().unwrap();
    let home = sandbox.path().join(".local/bin");
    let npm = sandbox.path().join("Program Files/nodejs");
    let path = sandbox.path().join("other tools");
    for dir in [&home, &npm, &path] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("codex"), b"#!/bin/sh\n").unwrap();
        fs::write(dir.join("codex.ps1"), b"# powershell").unwrap();
    }
    let extra = home.join("codex");
    let search = || find_executable_in(
        "codex", &[extra.to_str().unwrap()], true,
        || Some(npm.clone()), || vec![path.clone()],
    ).map(PathBuf::from);
    assert_eq!(search(), None);
    fs::write(path.join("codex.bat"), b"@echo off").unwrap();
    assert_eq!(search(), Some(path.join("codex.bat")));
    fs::write(npm.join("codex.cmd"), b"@echo off").unwrap();
    fs::write(npm.join("codex.bat"), b"@echo off").unwrap();
    assert_eq!(search(), Some(npm.join("codex.cmd")));
    assert_eq!(resolve_cli_entry(&npm.join("codex.ps1"), true), Some(npm.join("codex.cmd")));
    fs::write(npm.join("codex.exe"), b"fixture").unwrap();
    assert_eq!(search(), Some(npm.join("codex.exe")));
    fs::write(home.join("codex.cmd"), b"@echo off").unwrap();
    assert_eq!(search(), Some(home.join("codex.cmd")));
    assert_eq!(resolve_cli_entry(&npm.join("codex.cmd"), true), Some(npm.join("codex.cmd")));
    assert_eq!(resolve_cli_entry(&extra, false), Some(extra.clone()));
}

#[test]
fn windows_cli_explicit_native_or_batch_entry_keeps_its_original_extension() {
    let sandbox = tempfile::tempdir().unwrap();
    for name in ["node.exe", "claude.CMD", "mimo.bat", "legacy.com"] {
        let path = sandbox.path().join(name);
        fs::write(&path, b"fixture").unwrap();
        let found = find_executable_in(
            name, &[path.to_str().unwrap()], true,
            || panic!("unnecessary npm probe"), || panic!("unnecessary PATH lookup"),
        );
        assert_eq!(found.as_deref(), path.to_str());
    }
}

#[test]
fn windows_codex_composer_failures_only_export_anonymous_categories() {
    for (message, kind) in [
        ("未检测到 Codex 桌面版，请先打开目标对话", "codex_desktop_missing"),
        ("检测到 Codex 进程，但没有可用的桌面窗口", "codex_window_missing"),
        ("检测到多个 Codex 窗口，请将目标对话置于前台再按住说话", "codex_window_ambiguous"),
        ("恢复期间发现多个目标主窗口", "codex_window_ambiguous"),
        ("无法确认 Codex 桌面主窗口", "codex_window_unverified"),
        ("原 Codex 窗口已变化", "codex_window_changed"),
        ("Codex 输入页面与原窗口不一致", "codex_window_changed"),
        ("Codex 对话窗口尚未恢复", "codex_restore_timeout"),
        ("无法激活目标 Agent 窗口", "codex_activate_failed"),
        ("目标 Agent 已失去前台焦点，未写入文字", "lost_foreground"),
        ("Codex 目标对话已离开前台", "lost_foreground"),
        ("原输入框未能保持焦点", "focus_rejected"),
        ("Visible Agent 输入框未就绪（节点=10，可读=5）", "codex_editor_missing"),
        ("unexpected exception", "other"),
    ] {
        let error = format!(r"C:\Users\PRIVATE_USER\PRIVATE_PATH: {message}: PRIVATE_DRAFT");
        let details = composer_startup_failure_metadata("codex", &error, 107);
        assert_eq!(details, serde_json::json!({
            "stage":"composer_failed", "ok":false, "elapsedMs":107, "errorKind":kind,
        }));
        assert!(!device_voice_composer_error_kind("claude", &error).starts_with("codex_"));
    }
}
