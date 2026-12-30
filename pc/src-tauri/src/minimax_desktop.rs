//! MiniMax Code and the earlier MiniMax Agent use one desktop follow channel.
//! Discovery only checks for the V2 store. No login or client settings access.
use std::{
    env,
    path::{Path, PathBuf},
};

pub(super) fn activity_root(home: Option<&Path>) -> Option<PathBuf> {
    let override_dir = ["MINIMAX_DATA_DIR", "MAVIS_DATA_DIR"]
        .into_iter()
        .filter_map(|key| env::var(key).ok())
        .find(|value| !value.trim().is_empty());
    let profile = env::var("MINIMAX_PROFILE").unwrap_or_default();
    let root = data_root(home, override_dir.as_deref(), &profile)?;
    (root.join("v2/sessions").is_dir() || root.join("v2/sqlite/runtime-state.sqlite").is_file())
        .then_some(root)
}

fn data_root(home: Option<&Path>, directory: Option<&str>, profile: &str) -> Option<PathBuf> {
    if let Some(directory) = directory {
        let root = PathBuf::from(directory.trim());
        return root.is_absolute().then_some(root);
    }
    let profile = profile.trim();
    if profile.is_empty() {
        return Some(home?.join(".minimax"));
    }
    if profile.len() > 64
        || !profile
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
    {
        return None;
    }
    Some(home?.join(format!(".minimax-{profile}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn minimax_local_store_paths_are_scoped_and_never_inferred_from_mimo() {
        let base = Path::new("home");
        assert_eq!(data_root(Some(base), None, ""), Some(base.join(".minimax")));
        assert_eq!(
            data_root(Some(base), None, "team_2"),
            Some(base.join(".minimax-team_2"))
        );
        for bad in ["../other", "a/b", "a\\b"] {
            assert_eq!(data_root(Some(base), None, bad), None);
        }
        assert_eq!(data_root(Some(base), Some("relative"), "team"), None);
        let absolute = std::env::temp_dir();
        assert_eq!(data_root(None, absolute.to_str(), "other"), Some(absolute));
    }

    #[test]
    fn minimax_follow_and_voice_never_fall_back_to_the_default_agent() {
        use crate::*;
        for alias in [
            "MiniMax Agent",
            "minimax-code",
            "MINIMAX",
            "MiniMax Code",
            "minimax-agent",
        ] {
            assert_eq!(normalize_agent_id(alias).as_deref(), Some("minimax"));
            assert_eq!(normalize_pet_channel_id(alias.to_owned()), "minimax");
        }
        assert_eq!(selected_agent_to_channel_id("minimax"), "minimax");
        assert_eq!(normalize_agent_id("mimo").as_deref(), Some("mimocode"));
        assert!(KNOWN_USB_STATE_SOURCES.contains(&"minimax"));
        assert!(agent_uses_visible_composer("minimax"));
        assert!(!agent_streams_voice_draft("minimax"));
        assert_eq!(visible_composer_agent_label("minimax"), "MiniMax Code");
        assert!(device_voice_platform_block_reason("minimax", "linux").is_some());
    }
}
