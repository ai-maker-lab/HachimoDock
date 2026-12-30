//! Orca Chat uses the desktop editor for dictation. Its local chat journal
//! is separate from terminal hooks, CLI sessions and browser profiles.
use super::{get_home_dir, DetectedAgent};
use std::path::{Path, PathBuf};

fn chat_db(root: &Path) -> Option<PathBuf> {
    let db = root.join("agent-session-domain.db");
    (root.symlink_metadata().ok()?.is_dir() && db.symlink_metadata().ok()?.is_file()).then_some(db)
}

fn discovery(root: Option<&Path>, app: Option<PathBuf>) -> DetectedAgent {
    let journal = root.and_then(chat_db);
    let detected = journal.is_some() || app.is_some();
    let detail = if !detected {
        "尚未检测到 Orca 桌面版或本机 Chat 会话。"
    } else if cfg!(target_os = "linux") {
        "只读跟随 Orca Chat 会话状态和回复。"
    } else {
        "跟随 Orca Chat 会话和回复。长按 1 键向当前聊天框追加草稿，不会发送。"
    };
    DetectedAgent {
        id: "orca".into(),
        label: "Orca".into(),
        detected,
        ready: detected,
        status: if detected { "detected" } else { "missing" }.into(),
        detail: detail.into(),
        command_path: app
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        config_path: root
            .filter(|p| p.is_dir())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        activity_path: journal
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        can_sync_hook: false,
    }
}

pub(super) fn detect() -> DetectedAgent {
    let home = get_home_dir().ok();
    #[cfg(target_os = "macos")]
    let (base, app) = (
        home.as_ref().map(|p| p.join("Library/Application Support")),
        crate::macos_application_directories(home.as_deref())
            .into_iter()
            .map(|p| p.join("Orca.app"))
            .find(|p| p.join("Contents/MacOS/Orca").is_file()),
    );
    #[cfg(windows)]
    let (base, app) = {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let folders = [
            local.as_ref().map(|p| p.join("Programs")),
            local,
            std::env::var_os("ProgramFiles").map(PathBuf::from),
        ];
        (
            std::env::var_os("APPDATA")
                .map(PathBuf::from)
                .or_else(|| home.map(|p| p.join("AppData/Roaming"))),
            folders
                .into_iter()
                .flatten()
                .filter(|p| p.is_absolute())
                .map(|p| p.join("Orca/Orca.exe"))
                .find(|p| p.is_file()),
        )
    };
    #[cfg(target_os = "linux")]
    let (base, app) = (
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| home.map(|p| p.join(".config"))),
        None,
    );
    let root = base.filter(|p| p.is_absolute()).map(|p| p.join("orca"));
    discovery(root.as_deref(), app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orca_discovery_uses_chat_and_ignores_ordinary_terminals() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        std::fs::create_dir(root.join("agent-hooks")).unwrap();
        std::fs::write(root.join("agent-hooks/last-status.db"), []).unwrap();
        assert!(!discovery(Some(root), None).detected);
        let app = discovery(Some(root), Some(root.join("Orca.app")));
        assert!(app.detected && app.ready && !app.can_sync_hook);
        let db = root.join("agent-session-domain.db");
        std::fs::write(&db, []).unwrap();
        let chat = discovery(Some(root), None);
        assert!(chat.detected && chat.ready && !chat.can_sync_hook);
        assert_eq!(Path::new(&chat.activity_path), db);
        #[cfg(unix)]
        {
            std::fs::remove_file(&db).unwrap();
            std::os::unix::fs::symlink(root.join("agent-hooks/last-status.db"), db).unwrap();
            assert!(!discovery(Some(root), None).detected);
        }
    }

    #[test]
    fn orca_follows_usb_and_wifi_without_streaming_or_dispatching_to_a_session() {
        use crate::*;
        assert_eq!(normalize_agent_id("Orca").as_deref(), Some("orca"));
        assert_eq!(normalize_pet_channel_id("ORCA".into()), "orca");
        assert_eq!(selected_agent_to_channel_id("orca"), "orca");
        assert_eq!(usb_source_display_name("orca"), "Orca");
        assert_eq!(
            usb_state_source_from_file_stem("orca--session-1234"),
            "orca"
        );
        assert!(KNOWN_USB_STATE_SOURCES.contains(&"orca"));
        assert!(!should_locate_desktop_session(true, "orca"));
        assert_eq!(visible_composer_agent_label("orca"), "Orca");
        assert!(device_voice_platform_block_reason("orca", "linux").is_some());
        assert!(desktop_agent::Agent::from_id("orca").is_none());
        assert!(device_voice_draft_unconfirmed(
            "orca",
            "Orca 草稿写入未确认"
        ));
        for platform in ["macos", "windows"] {
            assert!(device_voice_platform_block_reason("orca", platform).is_none());
        }
        #[cfg(any(windows, target_os = "macos"))]
        {
            let target = P4SessionBinding {
                agent_id: "orca".into(),
                session_id: "orca-round".into(),
                ..Default::default()
            };
            assert!(agent_uses_visible_composer("orca"));
            for empty in [false, true] {
                assert!(!device_voice_bound_target_is_addressable(empty, &target));
                for wireless in [false, true] {
                    assert!(voice_needs_current_composer(
                        &target, false, empty, wireless
                    ));
                    assert!(!voice_streams_editor_updates("orca", None, wireless));
                    assert!(!voice_streams_editor_updates("orca", Some(1), wireless));
                }
            }
        }
    }
}
