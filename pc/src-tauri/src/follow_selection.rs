//! Classify an edit against the committed profile, under the profile write
//! lock. An old WebView must never turn a list edit into a route change.
use super::{agent_available_on_host, normalize_agent_id, AgentSelectionInput, BridgeProfileFile};

pub(super) fn valid_queue(queue: &[String], target: &str) -> bool {
    (1..=3).contains(&queue.len())
        && queue.iter().any(|id| id == target)
        && queue.iter().enumerate().all(|(i, id)| {
            id.len() <= 64
                && id.starts_with(|c: char| c.is_ascii_alphanumeric())
                && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                && normalize_agent_id(id).as_ref() == Some(id)
                && agent_available_on_host(id)
                && !queue[..i].contains(id)
        })
}

pub(super) fn switches_target(
    old: &BridgeProfileFile,
    edit: &AgentSelectionInput,
) -> Result<bool, String> {
    if old.pending_follow.is_some() {
        return Err(super::follow_transaction::PENDING.into());
    }
    let target = edit.selected_agent_id.as_deref().unwrap_or_default();
    if !valid_queue(&edit.enabled_agents, target) {
        return Err("请选择队列中的 Agent，跟随列表需保留 1 至 3 个不同的 Agent。".into());
    }
    let switching = old.selected_agent_id != target;
    if edit.membership_only
        && (switching || edit.expected_enabled_agents.as_ref() != Some(&old.enabled_agents))
    {
        return Err("跟随目标或名单已变化，请刷新后再调整。".into());
    }
    Ok(switching)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_voice_confirmation::{DraftConfirmation, Press};
    fn saved() -> BridgeProfileFile {
        BridgeProfileFile {
            enabled_agents: vec!["openclaw".into(), "codex".into()],
            selected_agent_id: "codex".into(),
            ..Default::default()
        }
    }
    fn edit(ids: &[&str], selected: &str) -> AgentSelectionInput {
        serde_json::from_value(serde_json::json!({
            "enabledAgents":ids, "selectedAgentId":selected, "membershipOnly":true,
            "expectedEnabledAgents":["openclaw", "codex"]
        }))
        .unwrap()
    }
    #[test]
    fn list_edits_do_not_claim_or_invalidate_ready_draft() {
        for list in [vec!["codex"], vec!["openclaw", "codex", "claude-code"]] {
            let gate = DraftConfirmation::default();
            assert!(!gate.publish_ready());
            if switches_target(&saved(), &edit(&list, "codex")).unwrap() {
                assert!(gate.claim_for_desktop_task());
            }
            assert_eq!(gate.press(false), Press::Submit);
        }
    }
    #[test]
    fn removal_of_current_member_is_a_switch_and_stale_list_edits_fail_closed() {
        let mut intent = edit(&["openclaw"], "openclaw");
        assert!(switches_target(&saved(), &intent).is_err());
        intent.membership_only = false;
        assert!(switches_target(&saved(), &intent).unwrap());
        let mut stale = saved();
        stale.enabled_agents.reverse();
        assert!(switches_target(&stale, &edit(&["codex"], "codex")).is_err());
        stale = saved();
        stale.selected_agent_id = "openclaw".into();
        assert!(switches_target(&stale, &edit(&["codex"], "codex")).is_err());
    }
    #[test]
    fn invalid_edits_cannot_trigger_implicit_target_promotion() {
        for list in [
            vec![],
            vec!["openclaw"],
            vec!["codex", "codex"],
            vec!["codex", " "],
            vec!["codex", "openclaw", "claude-code", "extra"],
        ] {
            assert!(switches_target(&saved(), &edit(&list, "codex")).is_err());
        }
        assert!(switches_target(&saved(), &edit(&["codex"], "")).is_err());
    }
}
