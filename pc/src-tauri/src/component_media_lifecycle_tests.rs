use super::*;
use std::cell::RefCell;

fn known_status() -> Value { json!({"ok":true,"state":"buffering","bufferedMs":0}) }

pub(super) fn pending_radio(board: &str) -> PendingRadio {
    let scope = owner::Scope::new(board, "0123456789abcdef").unwrap();
    let connection = "19".to_owned();
    let permit = acquire_media(board, &connection, &scope.boot, "pc.city-radio",
        crate::component_audio::next_media_operation()).unwrap();
    PendingRadio {
        station: None, since: Instant::now(),
        preparation: RadioPreparation {
            binding: RadioConnectionBinding {scope, connection},
            view: Some((42, 1)), permit,
        },
    }
}

#[test]
fn radio_install_gate_tracks_a_real_pending_operation_and_rejects_its_late_callback() {
    use crate::usb_serial::component_install_audio::reserve;
    let board = "radio-install-memory";
    let boot = "0123456789abcdef";
    let root = tempfile::tempdir().unwrap();
    let extension = crate::component_extension::parse(
        include_bytes!("../../builtin-clawpkgs/city-radio/pc/extension.json")
    ).unwrap();
    let service = create_service("city-radio".into(), "test".into(), extension,
        root.path().into(), UsbSerialManager::new());
    let install = || reserve(board, boot, Some("19"));
    let blocked = || install().err().expect("an admitted radio operation must block installation");

    // Initializing the service and loading a catalog never reserves audio.
    service.discovering.store(true, Ordering::Release);
    drop(install().unwrap());
    assert!(service.session.lock().unwrap().is_empty());
    *service.pending_auto.lock().unwrap() = Some(pending_radio(board));
    let first = blocked();
    assert_eq!(first["reason"], "preparing");
    assert_eq!(first["source"], "pc.city-radio");
    assert_eq!(first["owner"], "pc");
    assert_ne!(first["operation"], 0);
    // A stale view cannot authorize the delayed catalog result.
    *service.visibility.lock().unwrap() = (42, 2, false, Instant::now());
    service.cancel_old_view();
    assert!(!service.has_pending_auto());
    let installation = install().unwrap();
    service.maybe_auto();
    assert!(acquire_media(board, "19", boot, "pc.city-radio", 405).is_err());
    drop(installation);

    // A replacement job must not be released by the old worker's cleanup.
    let old = pending_radio(board);
    old.preparation.permit.started();
    assert_eq!(blocked()["reason"], "occupied");
    *service.pending_auto.lock().unwrap() = Some(pending_radio(board));
    drop(old);
    let next = blocked();
    assert_eq!(next["reason"], "preparing");
    assert_ne!(next["operation"], first["operation"]);
    service.stop("idle", "cancelled");
    drop(install().unwrap());
}

#[test]
fn radio_requires_reader_provenance_and_an_unexpired_visible_instance() {
    let mut event = json!({"source":"pc.city-radio", "boot":7, "epoch":3, "visible":true});
    assert!(usb_event_binding(&event).is_none());
    event["_nativeUsbScope"] = json!({"runtime":"esp-p4", "boardDeviceId":"radio-origin",
        "connectionId":"12", "bootId":"0123456789abcdef"});
    let first = usb_event_binding(&event).unwrap();
    event["_nativeUsbScope"]["connectionId"] = "13".into();
    assert_ne!(usb_event_binding(&event).unwrap(), first);
    event["_nativeUsbScope"]["bootId"] = "".into();
    assert!(usb_event_binding(&event).is_none());
    let now = Instant::now();
    assert_eq!(live_view((7, 3, true, now)), Some((7, 3)));
    assert!(live_view((7, 3, false, now)).is_none());
    assert!(live_view((7, 3, true, now - Duration::from_secs(7))).is_none());
    assert!(live_view((0, 3, true, now)).is_none());
}

#[test]
fn source_disconnect_reconnects_only_after_confirmed_cleanup() {
    let state=RadioDeviceState::default();let trace=RefCell::new(Vec::new());
    let result=run_radio_attempts(|n| {
        state.request(|| {trace.borrow_mut().push((n,"begin"));Ok(known_status())})?;
        let outcome=if n==0 {Err(RadioPlaybackError::Source("source EOF".into()))} else {Ok(())};
        state.finish(outcome,|| {trace.borrow_mut().push((n,"stop"));Ok(())})
    });
    assert!(result.is_ok());assert_eq!(*trace.borrow(),[(0,"begin"),(0,"stop"),(1,"begin"),(1,"stop")]);
}

#[test]
fn unknown_begin_or_chunk_never_cleans_up_or_restarts() {
    for failed in ["begin","chunk"] {
        let state=RadioDeviceState::default();let trace=RefCell::new(Vec::new());
        let result=run_radio_attempts(|n| {
            let outcome=(|| {
                for phase in ["begin","chunk"] {
                    state.request(|| {trace.borrow_mut().push((n,phase));
                        if phase==failed {Err("indeterminate device result".into())} else {Ok(known_status())}})?;
                }
                Ok(())
            })();
            state.finish(outcome,|| {trace.borrow_mut().push((n,"stop"));Ok(())})
        });
        assert!(matches!(result,Err(RadioPlaybackError::DeviceUnknown(_))));
        let expected=if failed=="begin" {vec![(0,"begin")]} else {vec![(0,"begin"),(0,"chunk")]};
        assert_eq!(*trace.borrow(),expected);
        assert!(state.request(|| {panic!("late stop/new begin must never be sent");#[allow(unreachable_code)] Ok(())}).is_err());
    }
}

#[test]
fn unknown_cleanup_after_source_failure_prevents_reconnect() {
    let state=RadioDeviceState::default();let trace=RefCell::new(Vec::new());
    let result=run_radio_attempts(|n| {
        state.request(|| {trace.borrow_mut().push((n,"begin"));Ok(())})?;
        state.finish(Err::<(),_>(RadioPlaybackError::Source("source EOF".into())),|| {
            trace.borrow_mut().push((n,"stop"));Err("lost stop receipt".into())
        })
    });
    assert!(matches!(result,Err(RadioPlaybackError::DeviceUnknown(_))));
    assert_eq!(*trace.borrow(),[(0,"begin"),(0,"stop")]);
}

#[test]
fn malformed_status_does_not_authorize_cleanup_or_restart() {
    for ack in [json!({}),json!({"ok":"true","state":"buffering","bufferedMs":0}),
        json!({"ok":true,"state":"unknown","bufferedMs":0}),json!({"ok":true,"state":"buffering"}),
        json!({"ok":true,"state":"buffering","bufferedMs":"0"})] {
        let state=RadioDeviceState::default();let trace=RefCell::new(Vec::new());
        let result=run_radio_attempts(|n| {
            let outcome=(|| {
                let value=state.request(|| {trace.borrow_mut().push((n,"begin"));Ok(ack.clone())})?;
                state.status(&value)?;Ok(())
            })();
            state.finish(outcome,|| {panic!("malformed receipt must not authorize stop");#[allow(unreachable_code)] Ok(())})
        });
        assert!(matches!(result,Err(RadioPlaybackError::DeviceUnknown(_))));
        assert_eq!(*trace.borrow(),[(0,"begin")]);
    }
}

#[test]
fn known_terminal_device_state_is_not_a_source_retry() {
    let state=RadioDeviceState::default();let mut calls=0;
    let result=run_radio_attempts(|_| {
        calls+=1;let ack=json!({"ok":true,"state":"interrupted","bufferedMs":0});
        assert_eq!(state.status(&ack)?.1,"interrupted");
        state.finish(Err::<(),_>(RadioPlaybackError::Stopped("device terminal".into())),|| Ok(()))
    });
    assert!(matches!(result,Err(RadioPlaybackError::Stopped(_))));assert_eq!(calls,1);
}

#[test]
fn source_retry_is_bounded_and_local_setup_failure_does_not_retry() {
    let mut calls=0;
    let result=run_radio_attempts(|_| {calls+=1;Err(RadioPlaybackError::Source("source EOF".into()))});
    assert!(matches!(result,Err(RadioPlaybackError::Source(_))));assert_eq!(calls,4);
    calls=0;let result=run_radio_attempts(|_| {calls+=1;Err("decoder unavailable".into())});
    assert!(matches!(result,Err(RadioPlaybackError::Stopped(_))));assert_eq!(calls,1);
}

#[test]
fn device_unknown_outcome_latches_even_if_created_before_cleanup() {
    let state=RadioDeviceState::default();
    let result=state.finish(Err::<(),_>(RadioPlaybackError::DeviceUnknown("unknown".into())),|| {
        panic!("unknown owner cleanup must never submit");#[allow(unreachable_code)] Ok(())
    });
    assert!(matches!(result,Err(RadioPlaybackError::DeviceUnknown(_))));
    assert!(state.ensure_known().is_err());
}

#[test]
fn disconnected_nonempty_session_stop_preserves_owner_and_suppresses_new_begin() {
    let root=tempfile::tempdir().unwrap();
    let ext=crate::component_extension::parse(&std::fs::read(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs/city-radio/pc/extension.json")
    ).unwrap()).unwrap();
    let service=create_service("offline-stop".into(),"test".into(),ext,root.path().into(),crate::usb_serial::UsbSerialManager::new());
    *service.session.lock().unwrap()="synthetic-prior-session".into();
    *service.pending_auto.lock().unwrap() = Some(pending_radio("test-offline-stop"));
    service.stop("idle","stopped");
    assert_eq!(*service.session.lock().unwrap(),"synthetic-prior-session");
    assert_eq!(service.data.lock().unwrap().state,"error");
    assert!(service.device_state.ensure_known().is_err());
    assert!(!service.has_pending_auto());
    assert!(service.device_state.request(|| {panic!("unknown owner must not begin");#[allow(unreachable_code)]Ok(())}).is_err());
}
