//! Only source identifiers are persistent. No keys, usernames or quota values.
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

pub(super) const AGENTS: &[&str] = &[
    "workbuddy",
    "codex",
    "deepseek-harness",
    "mimocode",
    "minimax",
    "antigravity",
    "claude-code",
    "doubao-work",
    "qianwen-work",
    "trae",
    "qoder",
    "cursor-agent",
    "openclaw",
    "hermes",
    "devin",
    "kiro",
    "opencode",
    "mico",
    "orca", // Orca sessions may use different providers.
    "pi", // token counts only, no subscription provider
];
pub(super) type Choices = BTreeMap<String, String>;

// The single first-party route for each supported product. There is no
// executable discovery or provider fallback based on renderer-supplied text.
fn provider(id: &str) -> Option<(&'static str, &'static str, &'static str)> {
    provider_for(id, std::env::consts::OS)
}

// Keep platform selection testable even when compiling on a different host.
fn provider_for(id: &str, platform: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match id {
        "codex" => (
            "native",
            "ChatGPT（Codex）",
            if platform == "windows" {
                "通过本机 Codex 查询当前账号的套餐额度。"
            } else {
                "读取看板已选账号或当前 Codex 账号的套餐额度。"
            },
        ),
        "claude-code" => (
            "native",
            "Claude",
            "读取本机最近一次 Claude Code 状态栏上报。",
        ),
        "workbuddy" if matches!(platform, "windows" | "macos") => (
            "native",
            "WorkBuddy 客户端",
            "通过运行中的 WorkBuddy 自动查询基础积分和奖励，无需打开套餐页或授权辅助功能。",
        ),
        #[cfg(any(not(windows), test))]
        "workbuddy" => (
            "official",
            "WorkBuddy",
            "在官方套餐页确认账号后，只读取积分用量。",
        ),
        "doubao-work" if platform == "windows" => (
            "native",
            "豆包工作客户端",
            "只读取本机客户端已显示的通用额度，未提供数据时自动重试。",
        ),
        #[cfg(any(not(windows), test))]
        "doubao-work" => (
            "official",
            "豆包工作",
            "在官方额度页确认账号后，分别读取当前时段和 7 天用量。",
        ),
        "antigravity" => (
            "cli",
            "Antigravity",
            "通过 Antigravity 自身的 usage 命令查询当前账号的模型额度。",
        ),
        "openclaw" => (
            "cli",
            "OpenClaw",
            "通过 OpenClaw 自身的状态命令查询默认配置的服务商。",
        ),
        "mimocode" if platform == "windows" => (
            "native",
            "MiMo Desktop 客户端",
            "读取当前桌面客户端提供的每周使用限额，与独立 Token Plan 分开。",
        ),
        "mimocode" => (
            "api",
            "MiMo Desktop / MiMoCode",
            "使用已有的 MiMo 个人版套餐授权查询本期积分。",
        ),
        "opencode" => (
            "api",
            "OpenCode",
            "使用已有的 OpenCode Go 账号授权查询套餐。",
        ),
        "minimax" if matches!(platform, "macos" | "windows") => (
            "native",
            "MiniMax Code 个人账号",
            "使用桌面端当前登录状态查询个人套餐与积分。仅有积分时显示余额。",
        ),
        "deepseek-harness" => (
            "native",
            "DeepSeek Harness 登录账号",
            "由已登录的客户端读取充值余额与赠金。余额没有套餐百分比。",
        ),
        _ => return None,
    })
}

pub(super) fn options(id: &str) -> Vec<Value> {
    let Some((source, label, note)) = provider(id) else {
        return vec![];
    };
    let mut available = vec![json!({"value":source,"label":label,"note":note})];
    if id == "mimocode" && source == "native" {
        available.push(json!({"value":"api","label":"MiMo Token Plan","note":"仅查询已有的个人版 API 套餐，可能与桌面端订阅不同。"}));
    }
    if id == "deepseek-harness" {
        available.push(json!({"value":"api","label":"DeepSeek API 余额","note":"仅查询单独配置的 API 账号，该账号可能与 Harness 登录账号不同。"}));
    }
    available.push(
        json!({"value":"off","label":"关闭查询","note":"停止后续查询并清除本应用的内存读数。"}),
    );
    available
}

// Interpret old IDs on read. Don't transfer another product's authorization,
// start an unrelated provider, or turn an explicit opt-out back on.
pub(super) fn selected(id: &str, stored: &Choices) -> &'static str {
    selected_for(id, stored, std::env::consts::OS)
}

fn selected_for(id: &str, stored: &Choices, platform: &str) -> &'static str {
    let Some((source, _, _)) = provider_for(id, platform) else {
        return "off";
    };
    match stored.get(id).map(String::as_str) {
        None => source,
        Some(value) if value == source => source,
        Some("official") if matches!(id, "workbuddy" | "doubao-work") => source,
        Some("api") if matches!(id, "deepseek-harness" | "mimocode") => "api",
        Some("codexbar")
            if matches!(
                id,
                "codex" | "claude-code" | "workbuddy" | "antigravity" | "mimocode" | "opencode"
            ) =>
        {
            source
        }
        Some("tokei") if id == "doubao-work" => source,
        _ => "off",
    }
}

pub(super) fn load(home: &Path) -> Option<Choices> {
    let Some(root) = super::claude::directory(home, false) else {
        return (!home.join(".claw-pet/agent-quota").exists()).then(Choices::new);
    };
    let file = root.join("sources.json");
    match fs::symlink_metadata(&file) {
        Ok(m) if super::claude::safe_file(&m) && m.len() <= 4096 => {
            serde_json::from_slice(&fs::read(file).ok()?).ok()
        }
        Err(e) if e.kind() == ErrorKind::NotFound => Some(Choices::new()),
        _ => None,
    }
}
pub(super) fn save(home: &Path, id: &str, source: &str) -> Option<()> {
    if !options(id).iter().any(|o| o["value"] == source) {
        return None;
    }
    let root = super::claude::directory(home, true)?;
    let mut prefs = load(home)?;
    prefs.insert(id.into(), source.into());
    let mut f = tempfile::NamedTempFile::new_in(&root).ok()?;
    serde_json::to_writer(f.as_file_mut(), &prefs).ok()?;
    f.persist(root.join("sources.json")).ok()?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowed_sources_only_and_persist_no_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        assert!(save(home, "opencode", "cli").is_none());
        assert!(save(home, "bogus", "api").is_none());
        save(home, "opencode", "api").unwrap();
        save(home, "codex", "off").unwrap();
        let prefs = load(home).unwrap();
        assert_eq!(prefs.len(), 2);
        assert_eq!(selected("opencode", &prefs), "api");
        assert_eq!(selected("codex", &prefs), "off");
        assert_eq!(selected("claude-code", &prefs), "native");
        assert_eq!(selected("openclaw", &prefs), "cli");
    }
    #[test]
    fn native_defaults_and_legacy_settings_do_not_need_a_new_install() {
        let mut stored = Choices::new();
        for (id, legacy, source) in [
            (
                "workbuddy",
                "codexbar",
                if cfg!(any(target_os = "macos", windows)) {
                    "native"
                } else {
                    "official"
                },
            ),
            (
                "doubao-work",
                "tokei",
                if cfg!(windows) { "native" } else { "official" },
            ),
            ("antigravity", "codexbar", "cli"),
            ("claude-code", "codexbar", "native"),
            ("codex", "codexbar", "native"),
            (
                "mimocode",
                "codexbar",
                if cfg!(windows) { "native" } else { "api" },
            ),
            ("opencode", "codexbar", "api"),
        ] {
            assert_eq!(selected(id, &stored), source);
            stored.insert(id.into(), legacy.into());
            assert_eq!(selected(id, &stored), source);
            assert_eq!(options(id)[0]["value"], source);
            assert_eq!(
                options(id).len(),
                if id == "mimocode" && cfg!(windows) {
                    3
                } else {
                    2
                }
            );
            stored.insert(id.into(), "off".into());
            assert_eq!(selected(id, &stored), "off");
        }
    }
    #[test]
    fn minimax_uses_only_its_own_desktop_account_or_explicit_off() {
        // Local per-session token counts do not establish a Token Plan balance.
        let queue = ["minimax", "mimocode", "codex"].map(String::from);
        assert!(super::super::validate(&queue).is_ok());
        assert_eq!(selected_for("minimax", &Choices::new(), "linux"), "off");
        for os in ["macos", "windows"] {
            assert_eq!(selected_for("minimax", &Choices::new(), os), "native");
            for other in ["off", "api", "official", "codexbar", "bogus"] {
                let saved = Choices::from([("minimax".into(), other.into())]);
                assert_eq!(selected_for("minimax", &saved, os), "off");
            }
        }
    }
    #[test]
    fn windows_never_opens_a_separate_login_for_any_agent() {
        for &id in AGENTS {
            for legacy in [
                "official", "codexbar", "tokei", "native", "api", "off", "invalid",
            ] {
                let prefs = Choices::from([(id.into(), legacy.into())]);
                let effective = selected_for(id, &prefs, "windows");
                assert_ne!(effective, "official", "{id}: {legacy}");
                if legacy == "off" || legacy == "invalid" {
                    assert_eq!(effective, "off");
                }
            }
            assert_ne!(selected_for(id, &Choices::new(), "windows"), "official");
        }
        for (id, legacy) in [
            ("workbuddy", "official"),
            ("workbuddy", "codexbar"),
            ("doubao-work", "official"),
            ("doubao-work", "tokei"),
            ("mimocode", "codexbar"),
            ("deepseek-harness", "native"),
        ] {
            let prefs = Choices::from([(id.into(), legacy.into())]);
            assert_eq!(selected_for(id, &prefs, "windows"), "native");
            assert_eq!(selected_for(id, &Choices::new(), "windows"), "native");
        }
        for id in ["mimocode", "deepseek-harness"] {
            let prefs = Choices::from([(id.into(), "api".into())]);
            assert_eq!(selected_for(id, &prefs, "windows"), "api");
        }
        assert_eq!(
            selected_for("workbuddy", &Choices::new(), "macos"),
            "native"
        );
        assert_eq!(
            selected_for("doubao-work", &Choices::new(), "macos"),
            "official"
        );
    }
    #[test]
    fn login_and_api_wallet_are_never_interchangeable() {
        let id = "deepseek-harness";
        assert_eq!(selected(id, &Choices::new()), "native");
        for key in ["api", "off", "native"] {
            assert_eq!(selected(id, &Choices::from([(id.into(), key.into())])), key);
        }
        assert_eq!(options(id).len(), 3);
        assert_eq!(
            selected(
                "workbuddy",
                &Choices::from([("workbuddy".into(), "official".into())])
            ),
            provider("workbuddy").unwrap().0
        );
    }
    #[test]
    fn no_mapping_across_unrelated_accounts() {
        for id in AGENTS {
            let old = Choices::from([(id.to_string(), "tokei".into())]);
            if *id != "doubao-work" {
                assert_eq!(selected(id, &old), "off");
            }
            if provider(id).is_none() {
                assert!(options(id).is_empty());
            }
            for item in options(id) {
                assert!(!matches!(
                    item["value"].as_str(),
                    Some("codexbar" | "tokei")
                ));
            }
        }
        assert_eq!(
            selected(
                "openclaw",
                &Choices::from([("openclaw".into(), "codexbar".into())])
            ),
            "off"
        );
    }
}
