//! MiniMax Code: query personal membership with the desktop session. The
//! subscription endpoints use opposite conventions for used vs remaining.
//! See MiniMax-AI/minimax-code, local-runtime-v2/service/subscription-quota.
mod session;
mod windows;
#[cfg(any(target_os = "macos", windows))]
pub(super) use session::{revision, watch_dir, Revision};

use reqwest::{
    header::{HeaderValue, ACCEPT, AUTHORIZATION, CONTENT_TYPE},
    Method, Request,
};
use serde_json::{json, Value};
use session::{Region, Session};

enum Query<'a> {
    Workspaces,
    Membership(&'a Value),
    Plan(&'a str),
    Percent,
}

fn request(s: &Session, q: Query<'_>) -> Option<Request> {
    let (agent, platform, api) = match s.region {
        Region::China => (
            "https://agent.minimax.cn",
            "https://www.minimaxi.com",
            "https://api.minimaxi.com",
        ),
        Region::Global => (
            "https://agent.minimax.io",
            "https://platform.minimax.io",
            "https://api.minimax.io",
        ),
    };
    let (url,body)=match q {
        Query::Workspaces=>(format!("{agent}/matrix/api/v1/user/get_user_extra_info"),Some(json!({}))),
        Query::Membership(id)=>(format!("{agent}/matrix/api/v1/commerce/get_membership_info"),Some(json!({"workspace_id":id}))),
        Query::Plan(_)=>(format!("{platform}/v1/api/openplatform/coding_plan/remains?business=Agent&device_platform=desktop"),None),
        Query::Percent=>(format!("{api}/backend/account/token_plan/remains_percent"),None)
    };
    let mut req = Request::new(
        if body.is_some() {
            Method::POST
        } else {
            Method::GET
        },
        url.parse().ok()?,
    );
    req.headers_mut().insert(AUTHORIZATION, s.auth.clone());
    req.headers_mut()
        .insert(ACCEPT, HeaderValue::from_static("application/json"));
    if let Some(body) = body {
        req.headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        *req.body_mut() = Some(body.to_string().into());
    }
    if let Query::Plan(group) = q {
        if !identifier(group) {
            return None;
        }
        let mut h = HeaderValue::from_str(group).ok()?;
        h.set_sensitive(true);
        req.headers_mut().insert("x-group-id", h);
    }
    Some(req)
}
fn identifier(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn data(body: &Value) -> Option<&Value> {
    let row = body.get("data").unwrap_or(body);
    if !body["error"].is_null()
        || body.get("base_resp").is_some_and(|b| b["status_code"] != 0)
        || row.get("base_resp").or_else(|| body.get("base_resp"))?["status_code"] != 0
    {
        return None;
    }
    Some(row)
}
fn personal(body: &Value) -> Option<&Value> {
    let mut accounts = data(body)?["workspaces"]
        .as_array()?
        .iter()
        .filter(|x| x["workspace_type"] == 0);
    let user = accounts.next()?;
    let id = &user["workspace_id"];
    (accounts.next().is_none() && (id.is_u64() || id.as_str().is_some_and(identifier)))
        .then_some(user)
}

fn credit(v: &Value) -> Option<String> {
    let raw = v.as_str()?;
    if !raw.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return None;
    }
    let formatted = super::native::amount(raw)?;
    Some(
        formatted
            .strip_suffix(".00")
            .unwrap_or(&formatted)
            .to_string(),
    )
}
fn balance(m: &Value) -> Option<String> {
    // Migrated users can have both legacy fields set to 0 and a positive
    // credit summary. Never interpret missing data as an empty wallet.
    let summary = &m["op_credit_summary"];
    let total = credit(&summary["total_remaining_amount"])?;
    let mut text = format!("剩余 {total} 积分");
    if let Some(free) = credit(&summary["free_remaining_amount"]).filter(|a| a != "0") {
        text.push_str(&format!(" · 其中赠送 {free}"));
    }
    Some(text)
}
fn snapshot(s: &Session, mut send: impl FnMut(Request) -> Option<Value>) -> Option<Value> {
    let mut query = |q| send(request(s, q)?);
    let workspaces = query(Query::Workspaces)?;
    let personal = personal(&workspaces)?;
    let membership = query(Query::Membership(&personal["workspace_id"]))?;
    let info = data(&membership)?;
    let observed = crate::current_timestamp_ms;
    let credit = balance(info);
    let flags = [
        info["has_token_plan"].as_bool(),
        personal["has_token_plan"].as_bool(),
    ];
    let subscribed = flags.contains(&Some(true));
    if subscribed || !flags.contains(&Some(false)) {
        let group = personal["op_group_id"]
            .as_str()
            .or_else(|| info["op_group_id"].as_str());
        let plan = group
            .and_then(|g| query(Query::Plan(g)))
            .and_then(|body| windows::parse_platform(&body, observed()))
            .or_else(|| query(Query::Percent).and_then(|body| windows::parse(&body, observed())));
        if let Some(mut plan) = plan {
            if let Some(detail) = credit {
                plan["detail"] = detail.into();
            }
            return Some(plan);
        }
    }
    let mut detail = credit?;
    if subscribed {
        detail.push_str(" · 套餐用量暂不可用");
    }
    Some(
        json!({"status":"balance","source":"MiniMax Code","observedAt":observed(),"windows":[],"detail":detail}),
    )
}

pub(super) fn read() -> Value {
    let Some(s) = session::current() else {
        return super::unavailable("MiniMax Code", "等待桌面端更新登录状态，稍后自动重试。");
    };
    let mut limited = false;
    let value = snapshot(&s, |req| {
        if session::current().as_ref() != Some(&s) {
            return None;
        }
        let bytes = tauri::async_runtime::block_on(super::api::fetch(req))
            .inspect_err(|error| limited |= super::api::provider_limited(error)).ok()?;
        serde_json::from_slice(&bytes).ok()
    });
    value
        .filter(|_| session::current().as_ref() == Some(&s))
        .unwrap_or_else(|| {
            let mut row = super::unavailable("MiniMax Code", "暂未取得个人套餐或积分，稍后自动重试。");
            if limited {
                row["providerCooldown"] = json!(true);
            }
            row
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_fixed_regional_destinations_and_protected_auth_headers() {
        for (region, agent, platform, api) in [
            (
                Region::China,
                "agent.minimax.cn",
                "www.minimaxi.com",
                "api.minimaxi.com",
            ),
            (
                Region::Global,
                "agent.minimax.io",
                "platform.minimax.io",
                "api.minimax.io",
            ),
        ] {
            let s = session::fixture(region);
            for (kind, host, method) in [
                (Query::Workspaces, agent, Method::POST),
                (Query::Membership(&json!(42)), agent, Method::POST),
                (Query::Plan("test-group"), platform, Method::GET),
                (Query::Percent, api, Method::GET),
            ] {
                let r = request(&s, kind).unwrap();
                assert_eq!(r.url().scheme(), "https");
                assert_eq!(r.url().host_str(), Some(host));
                assert_eq!(r.method(), method);
                assert!(r.headers()[AUTHORIZATION].is_sensitive());
                assert!(!format!("{r:?}").contains("test-only"));
            }
            assert!(request(&s, Query::Plan("bad\r\nHeader")).is_none());
        }
    }
    fn workspaces(active: bool) -> Value {
        json!({"base_resp":{"status_code":0},"workspaces":[
         {"workspace_type":1,"workspace_id":1,"has_token_plan":true},
         {"workspace_type":0,"workspace_id":42,"has_token_plan":active,"op_group_id":"test-group"}]})
    }
    fn credits() -> Value {
        json!({"base_resp":{"status_code":0},"total_remains_credit":0,"opcredit_balance":0,
         "op_credit_summary":{"total_remaining_amount":"123.125","free_remaining_amount":"23"},
         "workspace_name":"not-for-ui","has_token_plan":false})
    }
    #[test]
    fn migrated_balance_is_not_a_percentage_or_legacy_zero() {
        let mut calls = 0;
        let v = snapshot(&session::fixture(Region::China), |req| {
            calls += 1;
            match calls {
                1 => Some(workspaces(false)),
                2 => {
                    assert_eq!(
                        serde_json::from_slice::<Value>(req.body().unwrap().as_bytes().unwrap())
                            .unwrap(),
                        json!({"workspace_id":42})
                    );
                    Some(credits())
                }
                _ => panic!("no plan requests for a credits account"),
            }
        })
        .unwrap();
        assert_eq!(v["status"], "balance");
        assert_eq!(v["windows"], json!([]));
        assert_eq!(v["detail"], "剩余 123.125 积分 · 其中赠送 23");
        assert!(!v.to_string().contains("not-for-ui"));
        assert!(balance(&json!({"opcredit_balance":0})).is_none());
        assert!(
            balance(&json!({"op_credit_summary":{"total_remaining_amount":"<private>"}})).is_none()
        );
        assert_eq!(
            balance(&json!({"op_credit_summary":{"total_remaining_amount":"0"}})).as_deref(),
            Some("剩余 0 积分")
        );
    }
    #[test]
    fn subscription_is_resolved_for_the_personal_workspace_only() {
        let mut ambiguous = workspaces(true);
        ambiguous["workspaces"][0]["workspace_type"] = json!(0);
        assert!(personal(&ambiguous).is_none());
        let mut answers=[workspaces(true),credits(),json!({"base_resp":{"status_code":0},"model_remains":[{"model_name":"general","current_interval_remaining_percent":75}]})].into_iter();
        let plan = snapshot(&session::fixture(Region::Global), |req| {
            if req.url().path().ends_with("/remains") {
                assert_eq!(req.headers()["x-group-id"], "test-group");
            }
            answers.next()
        })
        .unwrap();
        assert_eq!(plan["windows"][0]["usedPercent"], json!(25.0));
        assert_eq!(plan["status"], "ok");
        assert!(plan["detail"].as_str().unwrap().contains("积分"));
    }

    #[test]
    #[ignore = "Read current MiniMax account quota only"]
    fn minimax_live_quota() {
        assert!(session::current().is_some(), "No active desktop session");
        let v = read();
        assert!(matches!(v["status"].as_str(), Some("ok" | "balance")));
        eprintln!(
            "status={} windows={} detail={}",
            v["status"],
            v["windows"].as_array().unwrap().len(),
            v["detail"]
        );
    }
}
