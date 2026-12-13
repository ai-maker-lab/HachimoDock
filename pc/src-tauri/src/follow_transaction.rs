//! One durable follow intent per profile. The session gate serializes mutations.
//! Keep the old preference until the new route is established. A recovery may
//! read the device and replace the local file, but can never resend a command.
use super::{
    agent_available_on_host, bridge_profile_write_gate, current_timestamp_ms, device_bindings,
    follow_connection_generation, get_bridge_profile_path, normalize_agent_id,
    normalize_bridge_profile, p4_session_update_gate, read_bridge_profile,
    require_idle_agent_switch, usb_serial::UsbSerialManager, BridgeProfileFile,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub(super) const PENDING: &str =
    "跟随结果待核对，已暂停会话转发。请保持设备连接并重新扫描 Agent，或明确选择新目标。";
const NOT_SAVED: &str = "跟随指令已发送，本机配置保存失败。请重新扫描 Agent 以核对，无需重复下发。";

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Phase {
    Prepared,
    Written,
    Confirmed,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Intent {
    pub request_id: String,
    pub agent: String,
    enabled: Vec<String>,
    board: String,
    boot: String,
    // None is Wi-Fi. USB and BLE carry the exact native generation.
    connection: Option<String>,
    phase: Phase,
}

fn edit_at(
    path: &PathBuf,
    edit: impl FnOnce(&mut BridgeProfileFile) -> Result<(), String>,
) -> Result<(), String> {
    let _profile = bridge_profile_write_gate().lock().map_err(|_| PENDING)?;
    let mut profile = read_bridge_profile(path)?.unwrap_or_default();
    edit(&mut profile)?;
    device_bindings::write_json(path, &profile)
}

impl Intent {
    fn valid(&self) -> bool {
        !self.board.is_empty()
            && uuid::Uuid::parse_str(&self.request_id).is_ok()
            && self.enabled.len() <= 3
            && self.enabled.contains(&self.agent)
            && self
                .enabled
                .iter()
                .all(|s| normalize_agent_id(s).as_ref() == Some(s) && agent_available_on_host(s))
    }

    pub fn begin(
        board: &str,
        boot: &str,
        connection: Option<String>,
        agent: &str,
        enabled: Vec<String>,
    ) -> Result<Self, String> {
        let intent = Self {
            request_id: uuid::Uuid::new_v4().to_string(),
            agent: agent.to_owned(),
            enabled,
            board: board.to_owned(),
            boot: boot.to_owned(),
            connection,
            phase: Phase::Prepared,
        };
        if !intent.valid() {
            return Err("跟随目标或队列无效，尚未下发。".into());
        }
        edit_at(&get_bridge_profile_path()?, |p| {
            p.pending_follow = Some(intent.clone());
            Ok(())
        })
        .map_err(|_| "无法保存跟随请求，尚未向设备发送。")?;
        crate::session_lease::invalidate();
        Ok(intent)
    }

    fn transition(&mut self, path: &PathBuf, phase: Phase) -> Result<(), String> {
        let mut next = self.clone();
        next.phase = phase;
        edit_at(path, |profile| {
            if profile.pending_follow.as_ref() != Some(&*self) {
                return Err(PENDING.into());
            }
            profile.pending_follow = Some(next.clone());
            Ok(())
        })?;
        *self = next;
        Ok(())
    }

    fn commit_at(&self, path: &PathBuf, legacy: bool) -> Result<(), String> {
        edit_at(path, |profile| {
            if !self.valid()
                || profile.pending_follow.as_ref() != Some(self)
                || !(self.phase == Phase::Confirmed || (legacy && self.phase == Phase::Written))
            {
                return Err(PENDING.into());
            }
            profile.enabled_agents = self.enabled.clone();
            profile.selected_agent_id = self.agent.clone();
            profile.updated_at = current_timestamp_ms();
            profile.pending_follow = None;
            *profile = normalize_bridge_profile(std::mem::take(profile));
            Ok(())
        })
    }

    // Legacy desktops could only observe that all frames had been written.
    // Never interpret a timeout or an explicit mismatch as legacy success.
    fn observed(&self, receipt: &serde_json::Value, legacy: bool) -> Result<bool, String> {
        if receipt["boardDeviceId"] != self.board || receipt["ok"] != true {
            return Err(PENDING.into());
        }
        let runtime = &receipt["runtime"];
        if legacy
            && runtime.get("currentSessionAgent").is_none()
            && runtime["currentSessionId"].is_string()
            && receipt.get("bootId").is_none()
        {
            return Ok(false);
        }
        if receipt["bootId"] != self.boot || runtime["currentSessionAgent"] != self.agent {
            return Err(PENDING.into());
        }
        Ok(true)
    }

    fn usb_proof(&self, usb: &UsbSerialManager, legacy: bool) -> Result<bool, String> {
        let id = self.connection.as_deref().ok_or(PENDING)?;
        let check = || {
            follow_connection_generation(&usb.link_status(), &self.board, id, &self.boot)
                .map_err(|_| PENDING.to_string())
        };
        let receipt = usb
            .follow_observation(&self.board, check()?)
            .map_err(|_| PENDING)?;
        check()?;
        self.observed(&receipt, legacy)
    }

    pub fn finish_usb(&mut self, usb: &UsbSerialManager, p4: bool) -> Result<bool, String> {
        let path = get_bridge_profile_path()?;
        self.transition(&path, Phase::Written)
            .map_err(|_| PENDING)?;
        let confirmed = p4 && self.usb_proof(usb, true)?;
        if confirmed {
            self.transition(&path, Phase::Confirmed)
                .map_err(|_| NOT_SAVED)?;
        }
        self.commit_at(&path, !confirmed).map_err(|_| NOT_SAVED)?;
        Ok(confirmed)
    }

    pub fn finish_wifi(&mut self) -> Result<(), String> {
        let path = get_bridge_profile_path()?;
        // The authenticated SNAPSHOT exchange already returned its receipt.
        self.transition(&path, Phase::Confirmed)
            .map_err(|_| NOT_SAVED)?;
        self.commit_at(&path, false).map_err(|_| NOT_SAVED.into())
    }
}

/// A refresh on launch or after a failed command can finish a missing local
/// commit. Do not acquire the gate on a normal profile read or hold a profile
/// lock while querying the device.
pub(super) fn reconcile(usb: &UsbSerialManager) -> Result<(), String> {
    let path = get_bridge_profile_path()?;
    if !read_bridge_profile(&path)?.is_some_and(|p| p.pending_follow.is_some()) {
        return Ok(());
    }
    let _session = p4_session_update_gate().lock().map_err(|_| PENDING)?;
    let Some(mut intent) = read_bridge_profile(&path)?.and_then(|p| p.pending_follow) else {
        return Ok(());
    };
    if !intent.valid() {
        return Err(PENDING.into());
    }
    if intent.phase != Phase::Confirmed {
        if intent.connection.is_some() {
            intent.usb_proof(usb, false)?;
        } else {
            let receipt = crate::lan_agent::observe_follow(usb, &intent.board, &intent.boot)?;
            intent.observed(&receipt, false)?;
        }
        intent.transition(&path, Phase::Confirmed)?;
    }
    require_idle_agent_switch(None)?;
    intent.commit_at(&path, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Intent {
        Intent {
            request_id: uuid::Uuid::new_v4().to_string(),
            agent: "codex".into(),
            enabled: vec!["codex".into()],
            board: "board-1".into(),
            boot: "0011223344556677".into(),
            connection: Some("17".into()),
            phase: Phase::Prepared,
        }
    }
    #[test]
    fn only_scoped_readback_can_recover_a_written_intent() {
        let intent = sample();
        let proof = serde_json::json!({"ok":true,"boardDeviceId":intent.board,
            "bootId":intent.boot,"runtime":{"currentSessionAgent":"codex"}});
        assert!(intent.observed(&proof, false).unwrap());
        for (key, value) in [("boardDeviceId", "board-2"), ("bootId", "another")] {
            let mut wrong = proof.clone();
            wrong[key] = value.into();
            assert!(intent.observed(&wrong, true).is_err());
        }
        let mut wrong = proof.clone();
        wrong["runtime"]["currentSessionAgent"] = "old".into();
        assert!(intent.observed(&wrong, true).is_err());
        let old = serde_json::json!({"ok":true,"boardDeviceId":"board-1","runtime":{"currentSessionId":"auto"}});
        assert!(!intent.observed(&old, true).unwrap());
        assert!(intent.observed(&old, false).is_err());
    }
    #[test]
    fn interrupted_profile_commit_never_replays_a_write_or_overwrites_a_new_intent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("profile.json");
        let mut tx = sample();
        edit_at(&path, |p| {
            p.selected_agent_id = "claude-code".into();
            p.pending_follow = Some(tx.clone());
            Ok(())
        })
        .unwrap();
        assert!(tx.commit_at(&path, true).is_err());
        tx.transition(&path, Phase::Written).unwrap();
        assert!(tx.commit_at(&path, false).is_err());
        assert_eq!(
            read_bridge_profile(&path)
                .unwrap()
                .unwrap()
                .selected_agent_id,
            "claude-code"
        );
        tx.transition(&path, Phase::Confirmed).unwrap();
        let resumed = read_bridge_profile(&path)
            .unwrap()
            .unwrap()
            .pending_follow
            .unwrap();
        resumed.commit_at(&path, false).unwrap();
        let profile = read_bridge_profile(&path).unwrap().unwrap();
        assert_eq!(profile.selected_agent_id, "codex");
        assert!(profile.pending_follow.is_none());
        edit_at(&path, |p| {
            p.pending_follow = Some(sample());
            Ok(())
        })
        .unwrap();
        assert!(resumed.commit_at(&path, false).is_err());
    }
}
