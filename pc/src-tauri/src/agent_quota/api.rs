//! Explicitly enabled, environment-only quota lookups on the quota worker.
//! No agent configuration, keychain discovery, alternate hosts or model calls.
use reqwest::{
    header::{HeaderValue, ACCEPT, AUTHORIZATION},
    Method, Request,
};
use serde_json::{json, Value};
use std::time::Duration;

const MAX_BODY: usize = 32 * 1024;
pub(super) const NETWORK: &str = "未能连接官方额度服务，请稍后重试";
const DENIED: &str = "官方服务未授权，请检查密钥与套餐权限";
const LIMITED: &str = "额度查询过于频繁，请稍后再试";
const INVALID: &str = "官方服务未返回可用的额度数据";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy)]
enum Provider {
    MiMo,
    DeepSeek,
    OpenCode,
}

impl Provider {
    fn source(self) -> &'static str {
        match self {
            Self::MiMo => "MiMo Token Plan",
            Self::DeepSeek => "DeepSeek API",
            Self::OpenCode => "OpenCode Go",
        }
    }

    fn endpoint(self) -> &'static str {
        match self {
            Self::MiMo => "https://token-plan-cn.xiaomimimo.com/v1/platform/token_plan",
            Self::DeepSeek => "https://api.deepseek.com/user/balance",
            Self::OpenCode => "https://opencode.ai/inference/go/v1/usage",
        }
    }

    fn request(self, mut env: impl FnMut(&str) -> Option<String>) -> Result<Request> {
        let (key, message) = match self {
            Self::MiMo => (
                env("XIAOMI_TOKEN_PLAN_API_KEY").or_else(|| env("MIMO_API_KEY")),
                "未检测到本机已有的 MiMo 个人版 Token Plan 授权",
            ),
            Self::DeepSeek => (
                env("DEEPSEEK_API_KEY"),
                "未检测到本机已有的 DeepSeek API 授权",
            ),
            Self::OpenCode => (
                env("OPENCODE_GO_API_KEY"),
                "本机未提供可用于查询的 OpenCode Go 授权",
            ),
        };
        let key = key
            .filter(|s| !s.is_empty() && s.len() <= 1024 && s.bytes().all(|b| b.is_ascii_graphic()))
            .ok_or(message)?;
        // Personal Token Plan keys are distinct from team and pay-as-you-go keys.
        if matches!(self, Self::MiMo) && !(key.starts_with("tp-") && key.len() > 3) {
            return Err("当前授权不适用于 MiMo 个人版 Token Plan");
        }
        let mut request = Request::new(Method::GET, self.endpoint().parse().map_err(|_| NETWORK)?);
        let mut value = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| message)?;
        value.set_sensitive(true);
        request.headers_mut().insert(AUTHORIZATION, value);
        request
            .headers_mut()
            .insert(ACCEPT, HeaderValue::from_static("application/json"));
        Ok(request)
    }

    fn parse(self, bytes: &[u8]) -> Result<Value> {
        if bytes.len() > MAX_BODY {
            return Err(INVALID);
        }
        let body: Value = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if !body["error"].is_null() {
            return Err(INVALID);
        }
        let mut snapshot = match self {
            Self::MiMo => mimo(&body),
            Self::DeepSeek => deepseek(&body),
            Self::OpenCode => opencode(&body),
        }
        .ok_or(INVALID)?;
        snapshot["source"] = self.source().into();
        Ok(snapshot)
    }
}

pub(super) fn read(agent_id: &str) -> Value {
    query(
        agent_id,
        |name| std::env::var(name).ok(),
        |request| tauri::async_runtime::block_on(fetch(request)),
    )
}

fn query(
    agent_id: &str,
    env: impl FnMut(&str) -> Option<String>,
    send: impl FnOnce(Request) -> Result<Vec<u8>>,
) -> Value {
    let provider = match agent_id {
        "mimocode" => Provider::MiMo,
        "deepseek-harness" => Provider::DeepSeek,
        "opencode" => Provider::OpenCode,
        _ => return super::unavailable("API", "此客户端暂不支持额度查询"),
    };
    provider
        .request(env)
        .and_then(send)
        .and_then(|bytes| provider.parse(&bytes))
        .unwrap_or_else(|message| {
            let mut row = super::unavailable(provider.source(), message);
            if provider_limited(message) {
                row["providerCooldown"] = json!(true);
            }
            row
        })
}

pub(super) fn provider_limited(message: &str) -> bool {
    matches!(message, DENIED | LIMITED)
}

fn check_status(status: u16) -> Result<()> {
    match status {
        200 => Ok(()),
        401 | 403 => Err(DENIED),
        429 => Err(LIMITED),
        _ => Err(NETWORK),
    }
}

pub(super) async fn fetch(request: Request) -> Result<Vec<u8>> {
    let client = reqwest::Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(6))
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .build()
        .map_err(|_| NETWORK)?;
    let mut response = client.execute(request).await.map_err(|_| NETWORK)?;
    check_status(response.status().as_u16())?;
    if response
        .content_length()
        .is_some_and(|n| n > MAX_BODY as u64)
    {
        return Err(INVALID);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        if chunk.len() > MAX_BODY - bytes.len() {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

// https://mimo.mi.com/docs/zh-CN/api/asset/credits-get
// The service reports credits for a billing period, not request or token counts.
// Its timezone-less timestamps are explicitly UTC, even on the China endpoint.
fn mimo(body: &Value) -> Option<Value> {
    if body["object"] != "token_plan" {
        return None;
    }
    let quota = &body["quota"];
    let credits = |key: &str| quota[key].as_u64().filter(|n| *n <= 9_007_199_254_740_991);
    let total = credits("total_credits").filter(|n| *n != 0)?;
    let used = credits("used_credits")?;
    if quota.get("remaining_credits").is_some()
        && credits("remaining_credits")? != total.saturating_sub(used)
    {
        return None;
    }
    let plan = match body["plan_code"].as_str() {
        Some("lite") => "Lite",
        Some("standard") => "Standard",
        Some("pro") => "Pro",
        Some("max") => "Max",
        _ => "Token Plan",
    };
    let end = body["period"]["end_at"]
        .as_str()
        .and_then(|s| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok())
        .map(|t| t.and_utc().timestamp_millis())
        .filter(|t| *t > 0);
    let percent = used.min(total) as f64 * 100.0 / total as f64;
    Some(json!({
        "status":"ok", "plan":plan, "detail":"个人版套餐积分，日期为本计费周期结束时间",
        "windows":[{"label":"本期积分", "unit":"积分", "used":used, "total":total,
                    "usedPercent":percent, "resetsAt":end}]
    }))
}

// https://opencode.ai/docs/console/go/
// The current documented endpoint is under /inference/, not the legacy /zen/ path.
fn opencode(body: &Value) -> Option<Value> {
    let mut windows = Vec::new();
    for (key, label) in [
        ("rolling", "5 小时"),
        ("weekly", "每周"),
        ("monthly", "每月"),
    ] {
        let entry = &body["usage"][key];
        let Some(percent) = entry["percent"].as_u64().filter(|n| *n <= 100) else {
            continue;
        };
        match entry["status"].as_str() {
            Some("ok") => {}
            Some("rate-limited") if percent == 100 => {}
            _ => continue,
        }
        let reset = entry["resetsAt"]
            .as_str()
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|t| t.timestamp_millis())
            .filter(|t| *t > 0);
        windows.push(json!({"label":label,"usedPercent":percent,"resetsAt":reset}));
    }
    (!windows.is_empty()).then(|| {
        json!({
            "status":"ok", "detail":"OpenCode Go 订阅用量，各周期单独计量", "windows":windows
        })
    })
}

// https://api-docs.deepseek.com/zh-cn/api/get-user-balance/
// total_balance already includes granted and topped-up amounts. There is no
// plan denominator. Never combine currencies or invent a usage percentage.
fn deepseek(body: &Value) -> Option<Value> {
    let available = body["is_available"].as_bool()?;
    let mut balances = Vec::new();
    let mut display = Vec::new();
    for item in body["balance_infos"].as_array()? {
        let (currency, unit) = match item["currency"].as_str() {
            Some("CNY") => ("CNY", "元"),
            Some("USD") => ("USD", "美元"),
            _ => continue,
        };
        if balances.iter().any(|b: &Value| b["currency"] == currency) {
            return None;
        }
        let number = item["total_balance"].as_str()?;
        if number.is_empty() || number.len() > 32 {
            return None;
        }
        let unsigned = number.strip_prefix('-').unwrap_or(number);
        let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        if whole.is_empty()
            || number.ends_with('.')
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let amount = number
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && v.abs() < 1e15)?;
        let decimals = fraction.trim_end_matches('0').len().max(2);
        display.push(format!("{amount:.decimals$} {unit}"));
        balances.push(json!({"currency":currency, "amount":amount}));
    }
    if balances.is_empty() {
        return None;
    }
    let title = if available {
        "可用余额"
    } else {
        "余额不足"
    };
    Some(
        json!({"status":"balance", "balances":balances, "windows":[],
                "detail":format!("{title} {}", display.join("，"))}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_hosts_receive_their_own_scoped_authorization() {
        for (id, env, endpoint) in [
            (
                "opencode",
                "OPENCODE_GO_API_KEY",
                "https://opencode.ai/inference/go/v1/usage",
            ),
            (
                "deepseek-harness",
                "DEEPSEEK_API_KEY",
                "https://api.deepseek.com/user/balance",
            ),
            (
                "mimocode",
                "XIAOMI_TOKEN_PLAN_API_KEY",
                "https://token-plan-cn.xiaomimimo.com/v1/platform/token_plan",
            ),
            (
                "mimocode",
                "MIMO_API_KEY",
                "https://token-plan-cn.xiaomimimo.com/v1/platform/token_plan",
            ),
        ] {
            let mut called = false;
            let reply = query(
                id,
                |name| (name == env).then(|| "tp-test-only".to_owned()),
                |request| {
                    called = true;
                    assert_eq!(request.method(), Method::GET);
                    assert_eq!(request.url().as_str(), endpoint);
                    assert!(request.body().is_none());
                    let header = &request.headers()[AUTHORIZATION];
                    assert!(header.is_sensitive());
                    assert_eq!(header, "Bearer tp-test-only");
                    assert!(!format!("{request:?}").contains("tp-test-only"));
                    Ok(br#"{"error":"private-mock"}"#.to_vec())
                },
            );
            assert!(called);
            assert_eq!(reply["status"], "unavailable");
            assert!(!reply.to_string().contains("private-mock"));
            assert!(!reply.to_string().contains("tp-test-only"));
        }
    }

    #[test]
    fn missing_wrong_or_injected_credentials_do_not_send_a_request() {
        for key in ["", "sk-payg", "ttp-team", "tp-", "tp-x\nHost: fake"] {
            let reply = query(
                "mimocode",
                |_| Some(key.into()),
                |_| panic!("unexpected send"),
            );
            assert_eq!(reply["status"], "unavailable");
        }
        let req = Provider::MiMo
            .request(|name| match name {
                "XIAOMI_TOKEN_PLAN_API_KEY" => Some("tp-dedicated".into()),
                "MIMO_API_KEY" => panic!("dedicated key takes precedence"),
                _ => panic!("unrelated environment variable"),
            })
            .unwrap();
        assert_eq!(req.headers()[AUTHORIZATION], "Bearer tp-dedicated");
        for id in ["opencode", "deepseek-harness", "mimocode"] {
            let reply = query(id, |_| None, |_| panic!("unexpected send"));
            assert_eq!(reply["status"], "unavailable");
        }
        query(
            "unknown",
            |_| panic!("unexpected env read"),
            |_| panic!("unexpected send"),
        );
    }

    #[test]
    fn refusals_redirects_oversized_and_invalid_responses_are_not_quota() {
        for code in [201, 301, 302, 307, 308, 401, 403, 429, 500] {
            assert!(check_status(code).is_err());
        }
        assert!(check_status(200).is_ok());
        let oversized = vec![b' '; MAX_BODY + 1];
        for provider in [Provider::MiMo, Provider::DeepSeek, Provider::OpenCode] {
            assert_eq!(provider.parse(&oversized), Err(INVALID));
            assert_eq!(provider.parse(b"{}"), Err(INVALID));
            assert_eq!(provider.parse(b"bad"), Err(INVALID));
        }
    }

    #[test]
    fn mimo_credits_and_utc_period_end_are_not_local_tokens() {
        let mut body = json!({"object":"token_plan","plan_code":"pro","private":"private-mock",
            "quota":{"total_credits":8_000_000_000u64,"used_credits":1_000_000_000,"remaining_credits":7_000_000_000u64},
            "period":{"end_at":"2026-01-01 00:00:00"}});
        let data = Provider::MiMo
            .parse(&serde_json::to_vec(&body).unwrap())
            .unwrap();
        let window = &data["windows"][0];
        assert_eq!(data["plan"], "Pro");
        assert_eq!(window["resetsAt"], 1_767_225_600_000u64);
        assert_eq!(window["usedPercent"], 12.5);
        assert_eq!(window["unit"], "积分");
        assert!(!data.to_string().contains("private-mock"));
        body["quota"]["used_credits"] = 8_100_000_000u64.into();
        assert!(mimo(&body).is_none());
        body["quota"]["remaining_credits"] = 0.into();
        body["plan_code"] = "private-mock".into();
        let data = mimo(&body).unwrap();
        assert_eq!(data["windows"][0]["usedPercent"], 100.0);
        assert_eq!(data["windows"][0]["used"], 8_100_000_000u64);
        assert!(!data.to_string().contains("private-mock"));
        body["quota"]["total_credits"] = 0.into();
        assert!(mimo(&body).is_none());
    }

    #[test]
    fn opencode_preserves_used_percent_and_orders_rolling_week_month() {
        let body = json!({"usage":{
            "monthly":{"status":"ok","percent":42},
            "weekly":{"status":"rate-limited","percent":100},
            "rolling":{"status":"ok","percent":3,"resetsAt":"2026-01-01T08:00:00.000+08:00"},
            "other":{"status":"ok","percent":1}
        }});
        let data = Provider::OpenCode
            .parse(&serde_json::to_vec(&body).unwrap())
            .unwrap();
        let windows = data["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!(windows[0]["usedPercent"], 3);
        assert_eq!(windows[0]["resetsAt"], 1_767_225_600_000u64);
        assert_eq!(windows[1]["usedPercent"], 100);
        assert_eq!(windows[2]["usedPercent"], 42);
        assert!(opencode(&json!({"usage":{
            "weekly":{"status":"denied","percent":55},
            "rolling":{"status":"ok","percent":101}
        }}))
        .is_none());
    }

    #[test]
    fn deepseek_keeps_balances_separate_and_never_invents_usage() {
        let mut body = json!({"is_available":true, "balance_infos":[
            {"currency":"CNY","total_balance":"30.50","granted_balance":"10.50","topped_up_balance":"20.00"},
            {"currency":"USD","total_balance":"0.004"},
            {"currency":"private-mock","total_balance":"42"}
        ]});
        let data = Provider::DeepSeek
            .parse(&serde_json::to_vec(&body).unwrap())
            .unwrap();
        assert_eq!(data["status"], "balance");
        assert_eq!(data["windows"], json!([]));
        assert_eq!(
            data["balances"],
            json!([{"currency":"CNY","amount":30.5},{"currency":"USD","amount":0.004}])
        );
        assert_eq!(data["detail"], "可用余额 30.50 元，0.004 美元");
        body["is_available"] = false.into();
        body["balance_infos"][0]["total_balance"] = "-0.12".into();
        assert!(deepseek(&body).unwrap()["detail"]
            .as_str()
            .unwrap()
            .starts_with("余额不足"));
        for bad in ["Infinity", "NaN", "1.2.3", "1e9", "0\nprivate", ""] {
            body["balance_infos"][0]["total_balance"] = bad.into();
            assert!(deepseek(&body).is_none());
        }
    }
}
