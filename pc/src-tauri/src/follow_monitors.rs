//! Synchronize the adapter's monitor set from durable desktop preferences.
//! The channel carries notifications only. Even a retry reads the current
//! profile, never an old command, a follow intent, a session or a draft.
use crate::{bridge_capability, bridge_http, bridge_runtime, BridgeProfileFile};
use serde_json::{json, Value};
use std::{future::Future, sync::OnceLock, time::Duration};
use tokio::sync::watch;

/// Called on commit and bridge publication. Safe while the caller still owns
/// the profile gate. A later publication covers commits during child startup.
pub(super) fn refresh() {
    static UPDATES: OnceLock<watch::Sender<()>> = OnceLock::new();
    if bridge_http::exiting() {
        return;
    }
    UPDATES
        .get_or_init(|| {
            let (tx, rx) = watch::channel(());
            tauri::async_runtime::spawn(worker(rx, synchronize));
            tx
        })
        .send_replace(());
}

// Serialize requests, coalesce bursts, and let a new commit skip the backoff.
async fn worker<F: Future<Output = Result<(), ()>>>(
    mut updates: watch::Receiver<()>,
    mut apply: impl FnMut(watch::Receiver<()>) -> F,
) {
    while updates.changed().await.is_ok() {
        let mut delays = RETRY_MS.into_iter();
        while apply(updates.clone()).await.is_err() {
            let Some(ms) = delays.next() else {
                eprintln!(
                    "[bridge-runtime] monitor update deferred until next selection or launch"
                );
                break;
            };
            tokio::select! {
                next = updates.changed() => {
                    if next.is_err() { return; }
                    delays = RETRY_MS.into_iter();
                }
                _ = tokio::time::sleep(Duration::from_millis(ms)) => {}
            }
        }
    }
}

// The log worker may take up to 17s to fall back from native startup.
const RETRY_MS: [u64; 5] = [120, 480, 1500, 5000, 15000];

fn membership(profile: BridgeProfileFile) -> Option<Value> {
    if profile.pending_follow.is_some() {
        return None;
    }
    let profile = crate::normalize_bridge_profile(profile);
    // Empty legacy filters enable all adapters at startup. They are not a
    // request to remove every monitor.
    if !crate::follow_selection::valid_queue(&profile.enabled_agents, &profile.selected_agent_id) {
        return None;
    }
    let antigravity = crate::antigravity_monitor_enabled_env(&profile) == "true";
    Some(json!({
        "enabledAgents": profile.enabled_agents,
        "selectedAgentId": profile.selected_agent_id,
        "antigravityEnabled": antigravity,
    }))
}

fn snapshot() -> Result<Option<(bridge_runtime::Instance, Value)>, ()> {
    let Some(instance) = bridge_runtime::ready() else {
        return Ok(None);
    };
    let path = crate::get_bridge_profile_path().map_err(|_| ())?;
    let profile = {
        let _guard = crate::bridge_profile_write_gate().lock().map_err(|_| ())?;
        crate::read_bridge_profile(&path).map_err(|_| ())?
    };
    // Discovery may inspect the filesystem. Do it outside the profile gate.
    Ok(profile.and_then(membership).map(|body| (instance, body)))
}

fn acknowledged(body: &Value, reply: &Value) -> bool {
    reply["ok"] == true
        && reply.get("followHealth").is_none_or(|health| health["ready"] == true)
        && reply["enabledAgents"] == body["enabledAgents"]
        && reply["selectedAgentId"] == body["selectedAgentId"]
}

async fn synchronize(updates: watch::Receiver<()>) -> Result<(), ()> {
    if bridge_http::exiting() {
        return Ok(());
    }
    let Some((instance, body)) = tokio::task::spawn_blocking(snapshot)
        .await
        .map_err(|_| ())??
    else {
        return Ok(());
    };
    if updates.has_changed().unwrap_or(true) || bridge_http::exiting() {
        return Ok(());
    }
    let request = bridge_capability::set_follow_membership(instance, &body);
    match tokio::time::timeout(Duration::from_secs(3), request).await {
        Ok(Ok(reply)) if acknowledged(&body, &reply) => Ok(()),
        // An older adapter keeps its launch preferences until normal exit.
        Ok(Err(error)) if error == "bridge rejected request (HTTP 404)" => Ok(()),
        _ => Err(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_committed_normalized_filter_leaves_the_desktop() {
        let profile = serde_json::from_value(json!({
            "enabledAgents": [" Codex ", "codex", "claude", "openclaw", "DSH"],
            "selectedAgentId": "deepseek",
            "mqttPassword": "must not be included",
            "desktopDeviceId": "private-board"
        }))
        .unwrap();
        let body = membership(profile).unwrap();
        assert_eq!(
            body,
            json!({
                "enabledAgents": ["codex", "claude-code", "deepseek-harness"],
                "selectedAgentId": "deepseek-harness", "antigravityEnabled": false
            })
        );
        assert!(membership(BridgeProfileFile::default()).is_none());
        assert!(membership(BridgeProfileFile {
            selected_agent_id: "malformed/id".into(),
            ..Default::default()
        })
        .is_none());
        let pending = serde_json::from_value(json!({
            "enabledAgents": ["codex"], "selectedAgentId": "codex",
            "pendingFollow": {
                "requestId":"id", "board":"device", "boot":"boot", "connection": null,
                "agent":"openclaw", "enabled":["openclaw"], "phase":"written"
            }
        }))
        .unwrap();
        assert!(membership(pending).is_none());
    }

    #[test]
    fn acknowledgement_must_echo_the_selection_and_cycle_order() {
        let body = json!({"enabledAgents":["codex","openclaw"],"selectedAgentId":"codex"});
        let mut reply = body.clone();
        reply["ok"] = true.into();
        assert!(acknowledged(&body, &reply));
        for (key, value) in [
            ("ok", json!(false)),
            ("followHealth", json!({"ready":false})),
            ("selectedAgentId", json!("openclaw")),
            ("enabledAgents", json!(["openclaw", "codex"])),
        ] {
            let mut wrong = reply.clone();
            wrong[key] = value;
            assert!(!acknowledged(&body, &wrong));
        }
    }

    #[tokio::test]
    async fn commits_during_a_request_and_a_retry_collapse_to_the_latest() {
        let (tx, rx) = watch::channel(());
        let mut sender = Some(tx);
        sender.as_ref().unwrap().send_replace(());
        let mut calls = 0;
        worker(rx, |signal| {
            calls += 1;
            assert!(!signal.has_changed().unwrap());
            if calls < 3 {
                for _ in 0..10 {
                    sender.as_ref().unwrap().send_replace(());
                }
                assert!(signal.has_changed().unwrap());
            } else {
                drop(sender.take());
            }
            std::future::ready(if calls == 1 { Err(()) } else { Ok(()) })
        })
        .await;
        assert_eq!(calls, 3);
    }

    #[tokio::test]
    async fn transient_failure_retries_without_another_commit() {
        let (tx, rx) = watch::channel(());
        tx.send_replace(());
        let mut sender = Some(tx);
        let mut calls = 0;
        worker(rx, |_| {
            calls += 1;
            if calls == 2 {
                drop(sender.take());
            }
            std::future::ready(if calls == 1 { Err(()) } else { Ok(()) })
        })
        .await;
        assert_eq!(calls, 2);
    }
}
