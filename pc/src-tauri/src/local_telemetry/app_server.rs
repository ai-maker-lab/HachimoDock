//! Read-only quota RPC through the documented Codex app-server API.
//! No threads/turns, raw HTTP endpoints, caller-selected programs or token RPCs.
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            // A trusted npm launcher may have a native child holding stdio.
            libc::kill(-(self.0.id() as i32), libc::SIGKILL);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Parse only the Codex bucket. Missing windows remain missing, never 100%.
pub(super) fn normalize(account: &Value, response: &Value, email: &str) -> Result<Value, String> {
    if account["type"] != "chatgpt" || account["email"].as_str() != Some(email) {
        return Err("账号身份不匹配".into());
    }
    let limits = if let Some(map) = response.get("rateLimitsByLimitId").filter(|v| !v.is_null()) {
        map.get("codex").ok_or("未返回 Codex 额度")?
    } else {
        &response["rateLimits"]
    };
    if !limits.is_object()
        || limits
            .get("limitId")
            .is_some_and(|v| !v.is_null() && v != "codex")
    {
        return Err("未返回 Codex 额度".into());
    }
    let plan = account.get("planType").and_then(Value::as_str).map(|p| {
        if !p.is_empty()
            && p.len() <= 32
            && p.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            p
        } else {
            "unknown"
        }
    });
    let mut result = json!({"limit_id":"codex", "plan_type":plan});
    for key in ["primary", "secondary"] {
        let w = &limits[key];
        result[key] = json!({"used_percent":w["usedPercent"],
            "window_minutes":w["windowDurationMins"], "resets_at":w["resetsAt"]});
    }
    Ok(result)
}

fn write(child: &mut Child, message: Value) -> Result<(), String> {
    let input = child.stdin.as_mut().ok_or("额度工具已退出")?;
    input
        .write_all(
            serde_json::to_string(&message)
                .map_err(|_| "额度请求无效")?
                .as_bytes(),
        )
        .and_then(|_| input.write_all(b"\n"))
        .and_then(|_| input.flush())
        .map_err(|_| "额度工具已退出".into())
}

// Never return server text, addresses or account details. JSON-RPC errors
// are only classified using their status, method and fixed transport markers.
fn rpc_failure(id: u64, error: &Value) -> &'static str {
    let status = error["data"]["statusCode"]
        .as_u64()
        .or_else(|| error["data"]["status"].as_u64())
        .or_else(|| error["code"].as_u64());
    let msg = error["message"].as_str().unwrap_or("").to_ascii_lowercase();
    if status == Some(429) || msg.contains("too many requests") || msg.contains("status 429") {
        return "Codex 查询受限";
    }
    if matches!(status, Some(401 | 403))
        || msg.contains("unauthorized")
        || msg.contains("forbidden")
    {
        return "Codex 未授权额度查询";
    }
    if matches!(status, Some(500 | 502 | 503 | 504))
        || [
            "timed out",
            "connection reset",
            "error sending request",
            "service unavailable",
        ]
        .iter()
        .any(|part| msg.contains(part))
    {
        return "Codex 额度服务暂时不可用";
    }
    match (id, error["code"].as_i64()) {
        (_, Some(-32601)) => "本机 Codex 不支持额度接口",
        (1, _) => "Codex 额度服务初始化失败",
        (2 | 4, _) => "Codex 账号查询未完成",
        _ => "Codex 额度接口未返回结果",
    }
}

fn receive(rx: &mpsc::Receiver<Value>, id: u64, deadline: Instant) -> Result<Value, String> {
    for _ in 0..128 {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or("额度查询超时")?;
        let value = rx.recv_timeout(remaining).map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => "额度查询超时",
            mpsc::RecvTimeoutError::Disconnected => "额度工具已退出",
        })?;
        if id >= 3 && value["method"] == "account/updated" {
            return Err("账号更新通知".into());
        }
        if value["id"] == id {
            // Upstream errors may contain sensitive diagnostics; never forward them.
            if let Some(error) = value.get("error").filter(|v| !v.is_null()) {
                return Err(rpc_failure(id, error).into());
            }
            return value.get("result").cloned().ok_or("额度响应无效".into());
        }
    }
    Err("额度工具输出过多".into())
}

pub(super) fn read(home: &Path, email: &str) -> Result<Value, String> {
    let binary = super::manager::executable()?;
    query(&binary, Some(home), Some(email), Duration::from_secs(20))
}

pub(super) fn query_panel(binary: &Path, managed: Option<&Path>) -> Result<Value, String> {
    if !binary.is_absolute() {
        return Err("Codex 工具不可用".into());
    }
    query_panel_with_retry(|remaining| query(binary, managed, None, remaining))
}

// A local app-server sometimes exits or emits an account change during
// startup. A retry starts a new server, reads the current owner from scratch
// and checks it again after the limits response. Never reuse the first reply.
fn query_panel_with_retry(
    mut attempt: impl FnMut(Duration) -> Result<Value, String>,
) -> Result<Value, String> {
    let budget = Duration::from_secs(12);
    let started = Instant::now();
    let first = attempt(budget);
    if matches!(
        first.as_ref().err().map(String::as_str),
        Some("额度工具已退出" | "Codex 额度服务暂时不可用" | "账号更新通知")
    ) && started.elapsed() < Duration::from_secs(6)
    {
        std::thread::sleep(Duration::from_millis(200));
        if let Some(remaining) = budget.checked_sub(started.elapsed()) {
            return attempt(remaining);
        }
    }
    first
}

fn query(
    binary: &Path,
    home: Option<&Path>,
    expected_email: Option<&str>,
    timeout: Duration,
) -> Result<Value, String> {
    let mut command = Command::new(binary);
    command.arg("app-server");
    if let Some(home) = home {
        command
            .args(["-c", "cli_auth_credentials_store=\"file\""])
            .env("CODEX_HOME", home);
    }
    // Never let a repository chosen by the parent application's launcher
    // contribute a local project configuration. Hold this dir until child exit.
    let cwd = tempfile::tempdir().map_err(|_| "无法隔离额度查询")?;
    command.current_dir(cwd.path());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    if expected_email.is_none() {
        // A quota read has no threads, plugins, tool calls or remote-control
        // session. Keep these overrides process-local. Never rewrite config.
        for setting in [
            "mcp_servers={}",
            "features.plugins=false",
            "features.plugin_hooks=false",
            "features.hooks=false",
            "features.remote_control=false",
            "analytics.enabled=false",
        ] {
            command.args(["-c", setting]);
        }
        #[cfg(unix)]
        command.env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin");
        command
            .env("CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED", "1")
            .env_remove("CODEX_THREAD_ID")
            .env_remove("CODEX_SHELL")
            .env_remove("LD_PRELOAD")
            .env_remove("DYLD_INSERT_LIBRARIES")
            .env_remove("BASH_ENV")
            .env_remove("ENV");
    }
    command
        .env_remove("OPENAI_API_KEY")
        .env_remove("CODEX_API_KEY")
        .env_remove("NODE_OPTIONS")
        .env_remove("NODE_PATH")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = Process(command.spawn().map_err(|_| "无法启动 Codex 额度工具")?);
    let output = child.0.stdout.take().ok_or("额度工具无输出")?;
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(output);
        // Bound both line length and total messages, including notifications.
        for _ in 0..128 {
            let mut line = Vec::new();
            if !matches!(Read::take(&mut reader, 65537).read_until(b'\n', &mut line), Ok(n) if n>0)
                || line.len() > 65536
            {
                break;
            }
            let Ok(value) = serde_json::from_slice(&line) else {
                continue;
            };
            if tx.send(value).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + timeout;
    write(
        &mut child.0,
        json!({"id":1,"method":"initialize","params":{
        "clientInfo":{"name":"hachimodock-quota","version":env!("CARGO_PKG_VERSION")},
        "capabilities":{"experimentalApi":false}}}),
    )?;
    receive(&rx, 1, deadline)?;
    write(&mut child.0, json!({"method":"initialized"}))?;
    write(
        &mut child.0,
        json!({"id":2,"method":"account/read","params":{"refreshToken":false}}),
    )?;
    let account = receive(&rx, 2, deadline)?;
    let account = &account["account"];
    let email = verified_email(account, expected_email)?;
    write(
        &mut child.0,
        json!({"id":3,"method":"account/rateLimits/read"}),
    )?;
    let response = receive(&rx, 3, deadline)?;
    if expected_email.is_none() {
        write(
            &mut child.0,
            json!({"id":4,"method":"account/read","params":{"refreshToken":false}}),
        )?;
        let after = receive(&rx, 4, deadline)?;
        if &after["account"] != account {
            return Err("账号已变更，请重新查询".into());
        }
    }
    normalize(account, &response, email)
}

fn verified_email<'a>(account: &'a Value, expected: Option<&str>) -> Result<&'a str, String> {
    let email = account["email"]
        .as_str()
        .filter(|v| {
            account["type"] == "chatgpt"
                && !v.trim().is_empty()
                && v.len() <= 320
                && !v.chars().any(char::is_control)
        })
        .ok_or("未确认 ChatGPT 账号")?;
    if expected.is_some_and(|v| v != email) {
        return Err("账号身份不匹配".into());
    }
    Ok(email)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_requires_an_identifiable_chatgpt_login_and_rejects_mid_read_changes() {
        for v in [
            json!(null),
            json!({"type":"apiKey","email":"member@example.test"}),
            json!({"type":"chatgpt","email":null}),
            json!({"type":"chatgpt","email":" "}),
        ] {
            assert!(verified_email(&v, None).is_err());
        }
        assert!(query_panel(Path::new("./codex"), None).is_err());
        let (tx, rx) = mpsc::channel();
        tx.send(json!({"method":"account/updated","params":{"authMode":"chatgpt"}}))
            .unwrap();
        tx.send(json!({"id":3,"result":{"rateLimits":{"limitId":"codex"}}}))
            .unwrap();
        assert!(receive(&rx, 3, Instant::now() + Duration::from_secs(1)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn panel_uses_an_isolated_stdio_only_fixture_and_rechecks_the_returned_owner() {
        use std::os::unix::fs::PermissionsExt;
        let temp = tempfile::tempdir().unwrap();
        let binary = temp.path().join("fake-codex");
        let slot = temp.path().join("slot");
        std::fs::create_dir(&slot).unwrap();
        std::fs::write(slot.join("fixture"), b"").unwrap();
        // No actual executable lookup, network, logins or profile reads.
        let fixture = r#"#!/bin/sh
set -eu
[ "$1" = 'app-server' ] && [ "$CODEX_INTERNAL_APP_SERVER_REMOTE_CONTROL_DISABLED" = '1' ] || exit 3
[ -f "$CODEX_HOME/fixture" ] && [ "$PWD" != "$CODEX_HOME" ] || exit 4
case "$*" in *'cli_auth_credentials_store="file"'*'mcp_servers={}'*'features.plugins=false'*'features.hooks=false'*) ;; *) exit 5;; esac
expect() {
  IFS= read -r line
  case "$line" in *"\"method\":\"$1\""*) ;; *) exit 6;; esac
}
expect 'initialize'
echo '{"id":1,"result":{}}'
expect 'initialized'
expect 'account/read'
echo '{"id":2,"result":{"account":{"type":"chatgpt","email":"PRIVATE@example.test","planType":"plus","workspaceId":"a"}}}'
expect 'account/rateLimits/read'
echo '{"id":3,"result":{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":15,"windowDurationMins":300,"resetsAt":1900000000}}}}}'
expect 'account/read'
echo '{"id":4,"result":{"account":{"type":"chatgpt","email":"PRIVATE@example.test","planType":"plus","workspaceId":"AFTER"}}}'
"#;
        for after in ["a", "b"] {
            std::fs::write(&binary, fixture.replace("AFTER", after)).unwrap();
            std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o700)).unwrap();
            let value = query_panel(&binary, Some(&slot));
            if after == "a" {
                let out = value.unwrap();
                assert_eq!(out["primary"]["used_percent"], 15);
                assert!(!out.to_string().contains("PRIVATE"));
            } else {
                assert_eq!(value.unwrap_err(), "账号已变更，请重新查询");
            }
        }
    }
    #[test]
    fn picks_codex_bucket_and_preserves_zero_missing_and_swapped_windows() {
        let account = json!({"type":"chatgpt","email":"member@example.com","planType":"plus"});
        let v = normalize(
            &account,
            &json!({"rateLimits":{"limitId":"other"},
            "rateLimitsByLimitId":{"codex":{"limitId":"codex","primary":null,
            "secondary":{"usedPercent":100,"windowDurationMins":10080,"resetsAt":1000}}}}),
            "member@example.com",
        )
        .unwrap();
        assert_eq!(v["primary"]["used_percent"], Value::Null);
        assert_eq!(v["secondary"]["used_percent"], 100);
        assert_eq!(v["secondary"]["window_minutes"], 10080);
        assert_eq!(v["plan_type"], "plus");
        assert!(normalize(
            &account,
            &json!({"rateLimitsByLimitId":{"other":{}},"rateLimits":{}}),
            "member@example.com"
        )
        .is_err());
    }
    #[test]
    fn refuses_wrong_account_or_different_quota_bucket() {
        let account = json!({"type":"chatgpt","email":"one@example.com"});
        assert!(normalize(&account, &json!({"rateLimits":{}}), "two@example.com").is_err());
        assert!(normalize(
            &account,
            &json!({"rateLimits":{"limitId":"other"}}),
            "one@example.com"
        )
        .is_err());
        assert!(normalize(
            &json!({"type":"apiKey"}),
            &json!({"rateLimits":{}}),
            "one@example.com"
        )
        .is_err());
    }
    #[test]
    fn retries_a_fresh_snapshot_once_but_never_retries_quota_or_auth_rejections() {
        for reason in ["额度工具已退出", "Codex 额度服务暂时不可用", "账号更新通知"]
        {
            let mut calls = 0;
            let result = query_panel_with_retry(|budget| {
                calls += 1;
                if calls == 1 {
                    return Err(reason.to_owned());
                }
                assert!(budget < Duration::from_secs(12));
                Ok(json!({"limit_id":"codex"}))
            });
            assert_eq!(calls, 2);
            assert!(result.is_ok());
        }
        for reason in [
            "Codex 查询受限",
            "Codex 未授权额度查询",
            "账号已变更，请重新查询",
            "未确认 ChatGPT 账号",
            "额度查询超时",
        ] {
            let mut calls = 0;
            let result = query_panel_with_retry(|_| {
                calls += 1;
                Err(reason.to_owned())
            });
            assert!(result.is_err());
            assert_eq!(calls, 1);
        }
        let mut calls = 0;
        let result = query_panel_with_retry(|_| {
            calls += 1;
            Err("额度工具已退出".to_owned())
        });
        assert!(result.is_err());
        assert_eq!(calls, 2);
    }

    #[test]
    fn safe_rpc_error_classes_and_timeout_are_distinct() {
        for (status, expected) in [
            (403, "Codex 未授权额度查询"),
            (429, "Codex 查询受限"),
            (503, "Codex 额度服务暂时不可用"),
            (400, "Codex 额度接口未返回结果"),
        ] {
            assert_eq!(
                rpc_failure(
                    3,
                    &json!({"message":"PRIVATE","data":{"statusCode":status}})
                ),
                expected
            );
        }
        let (tx, rx) = mpsc::channel();
        assert_eq!(receive(&rx, 3, Instant::now()).unwrap_err(), "额度查询超时");
        drop(tx);
        assert_eq!(
            receive(&rx, 3, Instant::now() + Duration::from_secs(1)).unwrap_err(),
            "额度工具已退出"
        );
    }

    #[test]
    fn upstream_errors_are_redacted_and_notifications_are_bounded() {
        let (tx, rx) = mpsc::channel();
        tx.send(json!({"method":"account/updated"})).unwrap();
        tx.send(json!({"id":2,"error":{"message":"private-token-must-not-escape"}}))
            .unwrap();
        let e = receive(&rx, 2, Instant::now() + Duration::from_secs(1)).unwrap_err();
        assert!(!e.contains("private-token"));
    }
}
