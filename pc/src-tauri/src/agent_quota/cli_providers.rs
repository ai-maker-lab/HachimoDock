//! Only the two documented, non-chat CLI routes are invoked. stdout may
//! contain user and session details. Only project bounded numeric values and
//! locally assigned labels, never forward command output or errors.
use super::commands::CliError;
use serde_json::{json, Value};

#[cfg(test)]
mod tests;

const AGY: &str = "Antigravity · 官方用量";
const OPENCLAW: &str = "OpenClaw · 官方用量";
const MAX_WINDOWS: usize = 8;

pub(super) fn read(agent_id: &str) -> Value {
    query(agent_id, super::run_cli)
}

fn query(agent_id: &str, mut run: impl FnMut(&str, &[&str]) -> Result<Vec<u8>, CliError>) -> Value {
    match agent_id {
        "antigravity" => {
            // https://antigravity.google/docs/cli/commands/usage/
            // Older builds may treat an unknown subcommand as a prompt.
            let Ok(version) = run("agy", &["--version"]) else {
                return super::unavailable(AGY, "当前 Antigravity 未提供可用的官方额度命令");
            };
            if !supports_agy_usage(&version) {
                return super::unavailable(AGY, "此版本的 Antigravity 不支持独立查询额度");
            }
            match run("agy", &["usage", "--json"]) {
                Ok(bytes) => agy(&bytes).unwrap_or_else(|| {
                    super::unavailable(
                        AGY,
                        "Antigravity 未返回可用的模型额度，API 密钥模式不提供此查询",
                    )
                }),
                Err(CliError::Timeout) => {
                    super::unavailable(AGY, "Antigravity 查询超时，稍后自动重试")
                }
                Err(CliError::Failed) => {
                    super::unavailable(AGY, "Antigravity 额度查询失败，请检查网络和账号状态")
                }
            }
        }
        "openclaw" => {
            // https://docs.openclaw.ai/cli/status
            // Only read the default agent scope. Never guess a profile, start
            // a gateway, request a deep health probe or execute a repair.
            run("openclaw", &["status", "--usage", "--json"])
                .ok()
                .and_then(|bytes| openclaw(&bytes))
                .unwrap_or_else(|| {
                    super::unavailable(
                        OPENCLAW,
                        "未取得服务商额度，请检查 OpenClaw 默认智能体和服务商授权",
                    )
                })
        }
        // https://kiro.dev/docs/cli/reference/slash-commands/
        // https://github.com/kirodotdev/Kiro/issues/8477
        // Even the non-interactive slash command enters the chat host.
        "kiro" => unsupported(
            "Kiro CLI",
            "请在 Kiro 中输入 /usage 查看额度。客户端不会启动聊天会话",
        ),
        // https://docs.qoder.com/cli/sdk/cost-usage
        // getUsageInfo() requires a live SDK session. No public standalone
        // command or documented one-shot stdin protocol. Never run a prompt.
        "qoder" => unsupported(
            "Qoder",
            "自动查询需要 Qoder SDK 会话，请在 Qoder 中查看积分",
        ),
        _ => unsupported("CLI", "暂不支持此客户端的额度查询"),
    }
}

fn unsupported(source: &'static str, detail: &'static str) -> Value {
    json!({"status":"unsupported", "source":source, "detail":detail, "windows":[]})
}

fn supports_agy_usage(bytes: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return false;
    };
    // Do not mistake an update advertisement for the installed version.
    let first = text.lines().next().unwrap_or_default().trim();
    let raw = ["Antigravity CLI ", "agy version ", "agy "]
        .into_iter()
        .find_map(|prefix| first.strip_prefix(prefix))
        .unwrap_or(first);
    let version = raw.split_ascii_whitespace().next().unwrap_or_default();
    semver::Version::parse(version.strip_prefix('v').unwrap_or(version))
        .is_ok_and(|v| v >= semver::Version::new(1, 5, 22))
}

fn millis(timestamp: u64) -> Option<u64> {
    // Reject seconds, epoch (unused bucket) and unrenderable dates.
    (946_684_800_000..=4_102_444_800_000)
        .contains(&timestamp)
        .then_some(timestamp)
}

fn window(label: String, used: f64, reset: Option<u64>) -> Value {
    // Leave rounding to the dashboard. Tiny nonzero use must stay nonzero.
    json!({"label":label, "usedPercent":used, "resetsAt":reset})
}

// Shape and disabled-bucket behavior:
// https://github.com/pingdotgg/t3code/issues/48279
// https://github.com/google-antigravity/antigravity-cli/issues/1045
fn agy(bytes: &[u8]) -> Option<Value> {
    let body: Value = serde_json::from_slice(bytes).ok()?;
    // Some versions emit the command envelope, some emit the payload
    // directly. Never fall back to payload fields on a failed command.
    if !body["error"].is_null() || body.get("status").is_some_and(|v| v != "SUCCESS") {
        return None;
    }
    let groups = if let Some(command) = body.get("command") {
        if body["status"] != "SUCCESS" || command["name"] != "usage" || !command["error"].is_null()
        {
            return None;
        }
        command["data"]["groups"].as_array()?
    } else {
        body["groups"].as_array()?
    };
    let mut windows = Vec::new();
    for (index, group) in groups.iter().enumerate() {
        let Some(buckets) = group["buckets"].as_array() else {
            continue;
        };
        for bucket in buckets {
            if windows.len() == MAX_WINDOWS {
                break;
            }
            if ["disabled", "is_disabled", "isDisabled"]
                .iter()
                .any(|k| bucket.get(*k).is_some_and(|v| v.as_bool() != Some(false)))
            {
                continue;
            }
            if bucket
                .get("remaining_fraction")
                .is_some_and(|left| bucket.get("remainingFraction").is_some_and(|v| v != left))
            {
                continue;
            }
            let Some(left) = bucket
                .get("remaining_fraction")
                .or_else(|| bucket.get("remainingFraction"))
                .and_then(Value::as_f64)
                .filter(|v| (0.0..=1.0).contains(v))
            else {
                continue;
            };
            let id = bucket["id"].as_str().unwrap_or_default();
            let family = match id {
                "gemini-5h" | "gemini-weekly" => "Gemini".to_owned(),
                "3p-5h" | "3p-weekly" => "Claude/GPT".to_owned(),
                _ => match group["name"].as_str() {
                    Some("Gemini Models") => "Gemini".to_owned(),
                    Some("Claude and GPT models") => "Claude/GPT".to_owned(),
                    _ => format!("模型组 {}", index + 1),
                },
            };
            let period = match bucket["window"].as_str() {
                Some("5h") => "5 小时",
                Some("weekly") => "每周",
                Some("daily") => "每日",
                _ => "额度",
            };
            let reset = bucket
                .get("reset_time")
                .or_else(|| bucket.get("resetTime"))
                .and_then(Value::as_str)
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .and_then(|t| u64::try_from(t.timestamp_millis()).ok())
                .and_then(millis);
            windows.push(window(
                format!("{family} {period}"),
                (1.0 - left) * 100.0,
                reset,
            ));
        }
    }
    if windows.is_empty() {
        return None;
    }
    Some(json!({"status":"ok", "source":AGY, "windows":windows,
                "detail":"不同模型组分别计量，已停用的额度窗口不显示"}))
}

// https://github.com/openclaw/openclaw/blob/main/src/infra/provider-usage.shared.ts
fn provider_label(provider: &str, index: usize) -> String {
    match provider {
        "openai" | "openai-codex" => "OpenAI",
        "anthropic" => "Claude",
        "github-copilot" => "Copilot",
        "google-gemini-cli" | "google" => "Gemini",
        "minimax" => "MiniMax",
        "clawrouter" => "ClawRouter",
        "deepseek" => "DeepSeek",
        "openrouter" => "OpenRouter",
        "venice" => "Venice",
        "xai" => "xAI",
        "xiaomi" | "xiaomi-token-plan" => "MiMo",
        "zai" => "智谱",
        _ => return format!("服务商 {}", index + 1),
    }
    .to_owned()
}

fn period_label(label: &str, index: usize) -> String {
    match label.to_ascii_lowercase().as_str() {
        "1h" => "1 小时",
        "3h" => "3 小时",
        "5h" => "5 小时",
        "24h" => "24 小时",
        "day" | "daily" => "每日",
        "week" | "weekly" | "7d" => "每周",
        "month" | "monthly" => "每月",
        "session" => "会话",
        "premium" => "高级请求",
        _ => return format!("额度 {}", index + 1),
    }
    .to_owned()
}

// https://github.com/openclaw/openclaw/blob/main/src/infra/provider-usage.types.ts
// https://github.com/openclaw/openclaw/issues/178872
// JSON usedPercent is already USED. The CLI's text mode instead renders % left.
fn openclaw(bytes: &[u8]) -> Option<Value> {
    let body: Value = serde_json::from_slice(bytes).ok()?;
    let usage = &body["usage"];
    let providers = usage["providers"].as_array()?;
    let mut windows = Vec::new();
    for (index, provider) in providers.iter().enumerate() {
        if windows.len() == MAX_WINDOWS {
            break;
        }
        if !provider["error"].is_null() {
            continue;
        }
        let Some(id) = provider["provider"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        let Some(entries) = provider["windows"].as_array() else {
            continue;
        };
        let family = provider_label(id, index);
        for (slot, entry) in entries.iter().enumerate() {
            if windows.len() == MAX_WINDOWS {
                break;
            }
            let Some(used) = entry["usedPercent"]
                .as_f64()
                .filter(|v| (0.0..=100.0).contains(v))
            else {
                continue;
            };
            let label = period_label(entry["label"].as_str().unwrap_or_default(), slot);
            windows.push(window(
                format!("{family} {label}"),
                used,
                entry["resetAt"].as_u64().and_then(millis),
            ));
        }
    }
    if windows.is_empty() {
        return None;
    }
    let refreshing = usage["refreshing"] == true;
    let mut data = json!({
        "status":if refreshing { "stale" } else { "ok" },
        "source":OPENCLAW, "windows":windows,
        "detail":"来自 OpenClaw 默认智能体的服务商额度，各窗口单独计量"
    });
    if let Some(at) = usage["updatedAt"]
        .as_u64()
        .and_then(millis)
        .filter(|at| *at <= crate::current_timestamp_ms().saturating_add(60_000))
    {
        data["observedAt"] = at.into();
    }
    Some(data)
}
