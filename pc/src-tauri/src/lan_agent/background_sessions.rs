//! The UI and native publisher share a display slot, not an authorization.
//! A display projection may never grant new voice ownership or acknowledge
//! unread hardware input. A pairing change always supersedes the projection.
use super::{
    component_events, known_board_for_peer, load_peer, query_status, read_local_selection,
    require_no_usb, session_payload, widget_data, Peer, SessionSnapshot, FOLLOW, PAIRING_MUTATION,
    SESSIONS, SNAPSHOT_MAX_AGE,
};
use crate::{agent_session_feed::renderer_present, usb_serial::UsbSerialManager, P4SessionBinding};
use serde_json::Value;
use std::time::Instant;

// The board repeats its latest selection for up to 10s. Remember what the
// foreground consumed even after replacing its display-only payload. This
// marker cannot be sent to the board or used to mint a voice authorization.
fn seen_selection(
    snapshot: &SessionSnapshot,
    board: &str,
    boot: &str,
    agent: &str,
    revision: u64,
) -> Option<(u64, u32)> {
    let receipt = snapshot.seen_selection?;
    (receipt.0 == revision
        && snapshot.boot_id == boot
        && snapshot.voice_target.board_device_id == board
        && snapshot.voice_target.agent_id == agent)
        .then_some(receipt)
}

pub(super) fn check_selection(usb: &UsbSerialManager, peer: &Peer, revision: u64) {
    let Some((board, boot)) = usb.paired_wifi_identity() else {
        return;
    };
    if known_board_for_peer(peer).as_deref() != Some(board.as_str())
        || usb.transfer_in_progress()
        || crate::firmware_rollback::update_in_progress()
    {
        return;
    }
    // Selector 4 is a peek. Only the foreground selection pipeline can ACK.
    if let Ok(row) = read_local_selection(peer, &boot, 4) {
        if row.sequence != 0
            && !super::navigation::consumed(&board, &boot, revision, row.sequence)
            && !renderer_present()
            && component_events::pairing_revision() == revision
            && require_no_usb(usb).is_ok()
            && !SESSIONS.lock().is_ok_and(|slot| {
                slot.as_ref().is_some_and(|s| {
                    seen_selection(s, &board, &boot, &row.agent_id, revision)
                        == Some((revision, row.sequence))
                })
            })
        {
            crate::session_lease::require_renderer_for_input();
        }
    }
}

fn same_voice(old: &P4SessionBinding, verified: &P4SessionBinding) -> bool {
    !old.session_id.is_empty()
        && old.session_id != "auto"
        && old.board_device_id == verified.board_device_id
        && old.agent_id == verified.agent_id
        && old.session_id == verified.session_id
        && old.session_title == verified.session_title
        && old.session_cwd == verified.session_cwd
        && old.auto_follow == verified.auto_follow
        && old.session_title_unique == verified.session_title_unique
}

pub(crate) fn publish_background_sessions(
    usb: &UsbSerialManager,
    board: &str,
    boot: &str,
    agent: &str,
    input: &Value,
    verified: Option<&P4SessionBinding>,
) -> Option<()> {
    if renderer_present()
        || board.is_empty()
        || boot.is_empty()
        || input["agentId"] != agent
        || crate::resolve_usb_inject_agent_id() != agent
        || usb.transfer_in_progress()
    {
        return None;
    }
    let mut value = session_payload(input, agent).ok()?;
    value["selectionSequence"] = Value::Null;
    require_no_usb(usb).ok()?;
    let peer = load_peer()?;
    let revision = component_events::pairing_revision();
    let status = query_status(&peer).ok()?;
    if !status.wifi_connected
        || !status.control_trusted
        || status.usb_active()
        || status.board_device_id != board
        || status.boot_id != boot
    {
        return None;
    }
    let _follow = FOLLOW.try_lock().ok()?;
    let _pair = PAIRING_MUTATION.try_lock().ok()?;
    require_no_usb(usb).ok()?;
    if revision != component_events::pairing_revision()
        || !widget_data::same_peer(&peer, &load_peer()?)
        || usb.paired_wifi_identity()? != (board.to_owned(), boot.to_owned())
    {
        return None;
    }
    let mut slot = SESSIONS.lock().ok()?;
    if renderer_present() {
        return None;
    }
    let now = Instant::now();
    let (voice_target, voice_observed) = if let Some(verified) = verified {
        let old = slot.as_ref()?;
        if old.boot_id != boot
            || old.voice_target.board_device_id != board
            || old.voice_target.agent_id != agent
            || value["sessionId"] != old.voice_target.session_id
            || !same_voice(&old.voice_target, verified)
            || old.voice_observed?.elapsed() > SNAPSHOT_MAX_AGE
        {
            return None;
        }
        (old.voice_target.clone(), Some(now))
    } else {
        if slot.as_ref().is_some_and(|old| {
            old.boot_id == boot
                && old.voice_target.board_device_id == board
                && old.voice_target.agent_id == agent
                && !old.voice_target.session_id.is_empty()
                && old
                    .voice_observed
                    .is_some_and(|at| at.elapsed() <= SNAPSHOT_MAX_AGE)
        }) {
            return None;
        }
        (
            P4SessionBinding {
                board_device_id: board.into(),
                agent_id: agent.into(),
                ..Default::default()
            },
            None,
        )
    };
    let seen_selection = slot
        .as_ref()
        .and_then(|s| seen_selection(s, board, boot, agent, revision));
    *slot = Some(SessionSnapshot {
        seen_selection,
        value,
        observed: now,
        voice_observed,
        voice_target,
        boot_id: boot.into(),
    });
    drop(slot);
    crate::agent_session_feed::bridge_changes::binding_changed();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshing_display_retains_a_local_receipt_only_within_its_route() {
        let snapshot = SessionSnapshot {
            seen_selection: Some((3, 17)),
            value: serde_json::json!({"selectionSequence": null}),
            observed: Instant::now(),
            voice_target: P4SessionBinding {
                board_device_id: "board".into(),
                agent_id: "codex".into(),
                ..Default::default()
            },
            boot_id: "boot".into(),
            voice_observed: None,
        };
        assert_eq!(
            seen_selection(&snapshot, "board", "boot", "codex", 3),
            Some((3, 17))
        );
        for (board, boot, agent, revision) in [
            ("other", "boot", "codex", 3),
            ("board", "new", "codex", 3),
            ("board", "boot", "other", 3),
            ("board", "boot", "codex", 4),
        ] {
            assert!(seen_selection(&snapshot, board, boot, agent, revision).is_none());
        }
        assert!(snapshot.value["selectionSequence"].is_null());
    }

    #[test]
    fn a_title_match_alone_cannot_renew_voice() {
        let old = P4SessionBinding {
            board_device_id: "p4-123".into(),
            agent_id: "codex".into(),
            session_id: "one".into(),
            session_title: "same title".into(),
            session_cwd: "work".into(),
            ..Default::default()
        };
        assert!(same_voice(&old, &old));
        for changed in [
            P4SessionBinding {
                session_id: "two".into(),
                ..old.clone()
            },
            P4SessionBinding {
                session_cwd: "other".into(),
                ..old.clone()
            },
            P4SessionBinding {
                board_device_id: "p4-456".into(),
                ..old.clone()
            },
            P4SessionBinding {
                agent_id: "other".into(),
                ..old.clone()
            },
            P4SessionBinding {
                auto_follow: true,
                ..old.clone()
            },
        ] {
            assert!(!same_voice(&old, &changed));
        }
        assert!(!same_voice(&Default::default(), &Default::default()));
    }
}
