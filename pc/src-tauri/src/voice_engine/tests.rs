use super::*;

const BOARD: &str = "p4-0123456789ab";
const BOOT: &str = "0123456789abcdef";

#[test]
fn background_health_checks_cannot_reverse_an_explicit_legacy_stop() {
    let paused = AtomicBool::new(true);
    for _ in 0..3 {
        assert!(legacy_policy(&paused, false).is_err());
    }
    assert!(legacy_policy(&paused, true).is_ok());
    assert!(legacy_policy(&paused, false).is_ok());
}

fn target() -> Target {
    Target {
        link: Link {
            board: BOARD.into(),
            boot: BOOT.into(),
            transport: Transport::Usb("9007199254740993".into()),
        },
        agent: "codex".into(),
        button: "sw1.hold".into(),
    }
}
fn map() -> Value {
    json!({"ok":true,"boardDeviceId":BOARD,"bootId":BOOT,"bindingCount":2,"config":{"bindings":[
        {"event":"button.sw1.hold","action":"voice_ptt"},
        {"event":"button.sw2.long_press","action":"agent_prompt","value":"private text"}
    ]}})
}

#[test]
fn renderer_cannot_reuse_an_old_route_or_pass_an_unsafe_generation() {
    let usb = target().link;
    let mut command = Control {
        board_device_id: BOARD.into(),
        boot_id: BOOT.into(),
        connection_id: "9007199254740993".into(),
        agent_id: "codex".into(),
        _voice_button: "sw1.hold".into(),
        action: Action::Restore,
    };
    assert!(usb.matches(&command));
    command.connection_id = "9007199254740992".into();
    assert!(!usb.matches(&command));
    let wifi = Link {
        transport: Transport::Wifi(3),
        ..usb.clone()
    };
    assert!(!wifi.matches(&command));
    command.connection_id.clear();
    assert!(wifi.matches(&command));
    assert!(!usb.matches(&command));
    command.boot_id = "1111111111111111".into();
    assert!(!wifi.matches(&command));
    command.boot_id = BOOT.into();
    command.board_device_id = "p4-111111111111".into();
    assert!(!wifi.matches(&command));
}

#[test]
fn first_run_and_restart_need_only_the_current_physical_hold() {
    for link in [
        Transport::Usb("5".into()),
        Transport::Usb("6".into()),
        Transport::Wifi(1),
    ] {
        let state = State::default();
        let mut key = target();
        key.link.transport = link;
        let mut raw = map();
        raw["config"]["voiceEnabled"] = json!(true);
        raw["config"]["voiceButton"] = json!("button.sw1.hold");
        key.button = verify_buttons(&raw, BOARD, BOOT).unwrap().unwrap();
        assert_eq!(key.button, "sw1.hold");
        assert!(state.can_release(&key.link));
        assert!(state.prior(&key, Action::Restore, 0).is_none());
    }
}

#[test]
fn changing_other_shortcuts_or_row_order_keeps_the_live_relay() {
    let key = target();
    let mut state = State::default();
    state.armed = Some(key.clone());
    state.attempted = Some((key.clone(), Ok(())));
    let mut changed = map();
    changed["config"]["bindings"][1]["action"] = json!("disabled");
    changed["config"]["bindings"][1]["value"] = json!("unrelated");
    changed["config"]["bindings"]
        .as_array_mut()
        .unwrap()
        .reverse();
    let mut read = key.clone();
    read.button = verify_buttons(&changed, BOARD, BOOT).unwrap().unwrap();
    let result = state.prior(&read, Action::Restore, 0).unwrap().unwrap();
    assert_eq!(result["running"], true);
    assert_eq!(result["voiceButton"], "sw1.hold");
    assert!(!result.to_string().contains("unrelated"));
    for field in 0..5 {
        let mut other = read.clone();
        match field {
            0 => other.link.boot = "9876543210123456".into(),
            1 => other.link.board = "p4-111111111111".into(),
            2 => other.link.transport = Transport::Usb("8".into()),
            3 => other.agent = "other".into(),
            _ => other.button = "sw2.hold".into(),
        }
        assert!(state.prior(&other, Action::Restore, 0).is_none());
    }
}

#[test]
fn unset_or_disabled_ptt_never_falls_back_to_sw1() {
    let mut raw = map();
    raw["config"]["bindings"][0]["action"] = json!("disabled");
    assert_eq!(verify_buttons(&raw, BOARD, BOOT), Ok(None));
    raw = map();
    raw["config"]["voiceEnabled"] = json!(false);
    assert_eq!(verify_buttons(&raw, BOARD, BOOT), Ok(None));
    let mut state = State::default();
    let key = target();
    state.attempted = Some((key.clone(), Ok(())));
    state.armed = Some(key.clone());
    assert!(state.disarm(&key.link));
    assert!(!state.disarm(&key.link));
    assert!(state.prior(&key, Action::Restore, 0).is_none());
}

#[test]
fn voice_key_follows_only_supported_hardware_holds() {
    for (event, key) in [
        ("button.sw1.hold", "sw1.hold"),
        ("button.sw2.hold", "sw2.hold"),
        ("button.sw3.hold", "sw3.hold"),
        ("button.encoder.hold", "encoder_button.hold"),
    ] {
        let mut raw = map();
        raw["config"]["bindings"][0]["event"] = json!(event);
        assert_eq!(verify_buttons(&raw, BOARD, BOOT).unwrap().unwrap(), key);
    }
    let mut raw = map();
    raw["config"]["bindings"][1] = json!({"action":"voice_ptt","event":"button.sw2.hold"});
    raw["config"]["voiceButton"] = json!("button.sw2.hold");
    assert_eq!(
        verify_buttons(&raw, BOARD, BOOT).unwrap().unwrap(),
        "sw2.hold"
    );
    raw["config"]["voiceButton"] = json!("button.sw3.hold");
    assert!(verify_buttons(&raw, BOARD, BOOT).is_err());
    raw["config"]["voiceButton"] = json!("");
    raw["config"]["bindings"][0]["event"] = json!("button.sw1.long_press");
    assert!(verify_buttons(&raw, BOARD, BOOT).is_err());
}

#[test]
fn reject_duplicate_truncated_or_wrong_board_and_boot() {
    let mut wrong = map();
    wrong["bindingCount"] = json!(1);
    let mut dup = map();
    dup["config"]["bindings"][1]["event"] = json!("button.sw1.hold");
    let mut bad = map();
    bad["config"]["bindings"][1]["value"] = json!(1);
    let mut empty = map();
    empty["config"]["bindings"] = json!([]);
    let mut nack = map();
    nack["ok"] = json!(false);
    for raw in [wrong, dup, bad, empty, nack] {
        assert!(verify_buttons(&raw, BOARD, BOOT).is_err());
    }
    assert!(verify_buttons(&map(), "other", BOOT).is_err());
    assert!(verify_buttons(&map(), BOARD, "other").is_err());
}

#[test]
fn credential_refresh_rechecks_settings_but_does_not_replay_uncertain_write() {
    let mut state = State::default();
    let key = target();
    state.credentials = Some((key.clone(), 1, Err("denied".into())));
    assert!(state.prior(&key, Action::Restore, 1).unwrap().is_err());
    assert!(state.prior(&key, Action::Restore, 2).is_none());
    let error = Err("lost ack".to_owned());
    assert_eq!(state.recovery_remaining(&key, 2, 3, &error), 2);
    state.attempted = Some((key.clone(), Err("lost ack".into())));
    state.remember(&key, &error);
    assert_eq!(state.recovery_remaining(&key, 2, 3, &error), 0);
    assert!(!state.can_release(&key.link));
    state.disarm(&key.link);
    for action in [Action::Restore, Action::Retry] {
        assert_eq!(
            state.prior(&key, action, 2).unwrap().unwrap_err(),
            "lost ack"
        );
    }
    state.revoke(BOARD);
    assert!(state.can_release(&key.link));
    assert!(
        state.armed.is_none()
            && state.attempted.is_none()
            && state.credentials.is_none()
            && state.observation.is_none()
    );
}

#[test]
fn transient_busy_before_readback_preserves_only_the_current_ready_target() {
    let key = target();
    let mut s = State::default();
    s.armed = Some(key.clone());
    s.remember(&key, &Ok(json!({"running":true})));
    let mut request = key.clone();
    request.button.clear();
    s.remember(&request, &Err("busy".into()));
    assert_eq!(s.observation.as_ref().unwrap().1["armed"], true);
    assert_eq!(s.observation.as_ref().unwrap().1["voiceButton"], "sw1.hold");
    request.agent = "another".into();
    s.remember(&request, &Err("busy".into()));
    assert_eq!(s.observation.as_ref().unwrap().1["armed"], false);
    s.disarm(&key.link);
    s.remember(&key, &Ok(json!({"unmapped":true})));
    assert_eq!(s.observation.as_ref().unwrap().1["unmapped"], true);
    assert_eq!(s.observation.as_ref().unwrap().1["armed"], false);
}
