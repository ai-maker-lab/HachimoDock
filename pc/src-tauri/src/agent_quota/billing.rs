//! Numeric projections from first-party billing pages or Doubao desktop cards.
//! No imported browser profiles, account names, raw account responses or tokens.
use serde_json::{json, Value};

// Windows must not include a legacy website provider, even indirectly through
// the Doubao desktop card parser. Its WorkBuddy source is WBIPC exclusively.
#[cfg(any(not(windows), test))]
pub(super) fn project(id: &str, payload: &Value, now: u64) -> Option<Value> {
    let mut value = match id {
        "workbuddy" => credits(payload)?,
        "doubao-work" => windows(payload, now, "豆包工作 · 官方用量")?,
        _ => return None,
    };
    value["observedAt"] = now.into();
    Some(value)
}

#[cfg(any(windows, test))]
pub(super) fn doubao_desktop(payload: &Value, now: u64) -> Option<Value> {
    let mut value = windows(payload, now, "豆包工作 · 客户端")?;
    value["observedAt"] = now.into();
    Some(value)
}

// Capacity values may be JSON numbers or decimal strings. Don't treat
// whitespace, signs, exponent notation, empty fields, or negative values as 0.
#[cfg(any(not(windows), test))]
fn amount(v: &Value) -> Option<f64> {
    let value = if let Some(s) = v.as_str() {
        let parts = s.split_once('.').map_or((s, None), |(l, r)| (l, Some(r)));
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if s.len() > 32 || !digits(parts.0) || parts.1.is_some_and(|f| !digits(f)) {
            return None;
        }
        s.parse().ok()?
    } else {
        v.as_f64()?
    };
    (0.0..=1_000_000_000_000.0)
        .contains(&value)
        .then_some(value)
}

// Tencent's CycleRemainCapacity already counts benefits. Never separately add
// CreditGroups, purchased add-ons, or reserved credits to the summary total.
#[cfg(any(not(windows), test))]
fn credits(payload: &Value) -> Option<Value> {
    let rows = payload["packages"].as_array()?;
    if !(1..=100).contains(&rows.len()) {
        return None;
    }
    let (mut total, mut remaining, mut frozen) = (0.0, 0.0, 0.0);
    for row in rows {
        total += amount(&row["total"])?;
        remaining += amount(&row["remaining"])?;
        if let Some(n) = row.get("frozen") {
            frozen += amount(n)?;
        }
    }
    let mut detail = format!("剩余 {remaining:.2} 积分");
    if frozen > 0.0 {
        detail.push_str(&format!("，其中冻结 {frozen:.2} 积分"));
    }
    if total == 0.0 {
        detail.push_str("，未提供正数套餐总额");
        return Some(
            json!({"status":"balance","source":"WorkBuddy · 官方用量","detail":detail,"windows":[]}),
        );
    }
    // Carried credits can exceed the published allowance. The website counts
    // that case as zero used; keep its actual remaining amount in the detail.
    let used = (total - remaining).max(0.0);
    Some(
        json!({"status":"ok","source":"WorkBuddy · 官方用量","detail":detail,
        "windows":[{"label":"本期积分","usedPercent":(used/total)*100.0,
        "used":used,"total":total,"unit":"积分"}]}),
    )
}

// Only the general subscription group is accepted by the page projector.
// The current window and seven-day allowance are different limits, not sums.
fn windows(data: &Value, now: u64, source: &str) -> Option<Value> {
    let rows = data["windows"].as_array()?;
    if !(1..=2).contains(&rows.len()) {
        return None;
    }
    let mut slots = [None, None];
    let mut seen = [false; 2];
    for w in rows {
        let (index, label) = match w["window_type"].as_u64()? {
            1 => (0, "当前时段"),
            2 => (1, "7 天"),
            _ => return None,
        };
        if std::mem::replace(&mut seen[index], true) {
            return None;
        }
        let instant = |key: &str| match w.get(key) {
            None => Some(0),
            Some(v) => v
                .as_u64()
                .filter(|n| *n == 0 || (946_684_800_000..=32_503_680_000_000).contains(n)),
        };
        let start = instant("start_time")?;
        let end = instant("end_time")?;
        let p = w["used_percent"]
            .as_f64()
            .filter(|p| (0.0..=100.0).contains(p))?;
        let under = match w.get("less_than_one_percent") {
            None => false,
            Some(v) => v.as_bool()?,
        };
        if (under && p >= 1.0) || start > now || (end != 0 && start >= end) {
            return None;
        }
        if end != 0 && end <= now {
            continue;
        }
        slots[index] = Some(
            json!({"label":label,"usedPercent":p,"lessThanOne":under,"resetsAt":(end>0).then_some(end)}),
        );
    }
    let windows = slots.into_iter().flatten().collect::<Vec<_>>();
    (!windows.is_empty()).then(|| json!({"status":"ok","source":source,"windows":windows}))
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: u64 = 1_800_000_000_000;
    #[test]
    fn only_credits_are_counted_once_without_private_fields() {
        let r=project("workbuddy",&json!({"name":"private","packages":[{"total":"90","remaining":"67.5","frozen":"2.5"},{"total":10,"remaining":"7.50"}],"CreditGroups":[{"total":200}]}),NOW).unwrap();
        assert_eq!(r["windows"][0]["usedPercent"], 25.0);
        assert_eq!(r["windows"][0]["total"], 100.0);
        assert_eq!(r["observedAt"], NOW);
        assert!(r["detail"].as_str().unwrap().contains("2.50"));
        assert!(!r.to_string().contains("private"));
    }
    #[test]
    fn no_total_is_balance_and_rollover_never_goes_negative() {
        for (total, status) in [(0, "balance"), (20, "ok")] {
            let v = project(
                "workbuddy",
                &json!({"packages":[{"total":total,"remaining":"21"}]}),
                NOW,
            )
            .unwrap();
            assert_eq!(v["status"], status);
            if total == 0 {
                assert_eq!(v["windows"], json!([]));
            } else {
                assert_eq!(v["windows"][0]["usedPercent"], 0.0);
            }
        }
    }
    #[test]
    fn malformed_packages_cannot_be_ignored_to_manufacture_a_percentage() {
        for n in [
            json!(""),
            json!(null),
            json!("-1"),
            json!(-1),
            json!("10%"),
            json!(" 1"),
            json!("1e2"),
            json!("NaN"),
            json!({}),
        ] {
            let payload =
                json!({"packages":[{"total":20,"remaining":12},{"total":10,"remaining":n}]});
            assert!(project("workbuddy", &payload, NOW).is_none());
        }
        assert!(project("workbuddy", &json!({"packages":[]}), NOW).is_none());
        assert!(project(
            "other",
            &json!({"packages":[{"total":20,"remaining":0}]}),
            NOW
        )
        .is_none());
    }
    fn usage() -> Value {
        json!({"windows":[{"window_type":2,"used_percent":73.5,"start_time":NOW-10000,"end_time":NOW+10000},
            {"window_type":1,"used_percent":0,"less_than_one_percent":true,"end_time":0,"label":"private"}]})
    }
    #[test]
    fn doubao_separate_windows_reset_independently_and_keep_less_than_one() {
        let v = project("doubao-work", &usage(), NOW).unwrap();
        let desktop = doubao_desktop(&usage(), NOW).unwrap();
        assert_eq!(desktop["source"], "豆包工作 · 客户端");
        assert_eq!(desktop["windows"], v["windows"]);
        assert_eq!(desktop["observedAt"], NOW);
        assert!(doubao_desktop(&json!({"packages":[{"total":20,"remaining":10}]}), NOW).is_none());
        assert_eq!(v["windows"][0]["lessThanOne"], true);
        assert!(v["windows"][0]["resetsAt"].is_null());
        assert_eq!(v["windows"][1]["label"], "7 天");
        assert_eq!(v["windows"][1]["usedPercent"], 73.5);
        assert_eq!(v["windows"][1]["resetsAt"], NOW + 10000);
        assert!(!v.to_string().contains("private"));
        assert_eq!(
            project("doubao-work", &usage(), NOW + 10000).unwrap()["windows"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
    #[test]
    fn malformed_or_duplicate_windows_are_not_a_valid_reading() {
        for (key, value) in [
            ("used_percent", json!(-1)),
            ("window_type", json!(2)),
            ("used_percent", json!(102)),
            ("used_percent", json!(1)),
            ("end_time", json!(1800000000)),
            ("start_time", json!(NOW + 1000)),
            ("less_than_one_percent", json!("0")),
        ] {
            let mut input = usage();
            input["windows"][1][key] = value;
            assert!(project("doubao-work", &input, NOW).is_none());
        }
    }
}
