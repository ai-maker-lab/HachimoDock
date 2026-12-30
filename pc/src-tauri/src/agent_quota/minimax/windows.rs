//! MiniMax M Plan and Token Plan share the general quota pool.
//! https://platform.minimaxi.com/docs/m-plan/usage-rules
use serde_json::{json, Value};

const FIVE_HOURS: u64 = 5 * 3_600_000;
const WEEK: u64 = 7 * 86_400_000;

fn percent(value: &Value) -> Option<f64> {
    let n = if let Some(text) = value.as_str() {
        let text = text.trim();
        let digits = text.strip_suffix('%').unwrap_or(text).trim_end();
        if !digits.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
            return None;
        }
        digits.parse::<f64>().ok()?
    } else {
        value.as_f64()?
    };
    (n.is_finite() && n >= 0.0).then_some(n)
}

fn window(row: &Value, weekly: bool, now: u64) -> Option<Value> {
    let (label, prefix, end, remains, duration) = if weekly {
        (
            "每周",
            "current_weekly",
            "weekly_end_time",
            "weekly_remains_time",
            WEEK,
        )
    } else {
        (
            "5 小时",
            "current_interval",
            "end_time",
            "remains_time",
            FIVE_HOURS,
        )
    };
    let field = |name: &str| row.get(format!("{prefix}_{name}"));
    let used = match field("status")?.as_u64()? {
        1 => {
            // Boosts can raise the denominator above 100%. The count fields
            // may be -1 and session token totals have no part in this ratio.
            let total = match field("total_percent") {
                Some(value) => percent(value)?,
                None => 100.0,
            };
            let used = percent(field("used_percent")?)?;
            if total <= 0.0 || used > total {
                return None;
            }
            used / total * 100.0
        }
        2 => 100.0,       // Exhausted, even when the displayed percentage lags.
        _ => return None, // 3 denotes a plan without this limit.
    };

    // All times on remains_percent are milliseconds. Prefer the server's
    // absolute deadline and never extend an expired window using a countdown.
    let left = match row.get(remains) {
        Some(v) if !v.is_null() => Some(v.as_u64().filter(|ms| *ms <= duration + 300_000)?),
        _ => None,
    };
    let reset = match row.get(end) {
        Some(v) if !v.is_null() => Some(v.as_u64()?),
        _ => match left {
            Some(ms) => Some(now.checked_add(ms)?),
            None => None,
        },
    };
    if reset.is_some_and(|ms| ms <= now || ms - now > duration + 300_000) {
        return None;
    }
    // The server returns a rolling placeholder deadline before first use.
    let unstarted = used == 0.0 && left.is_some_and(|ms| ms >= duration - 60_000);
    let reset = reset.filter(|_| !unstarted);
    Some(json!({"label":label, "usedPercent":used, "resetsAt":reset}))
}

pub(super) fn parse(body: &Value, now: u64) -> Option<Value> {
    let data = body.get("data").unwrap_or(body);
    let base = data.get("base_resp").or_else(|| body.get("base_resp"))?;
    if base["status_code"].as_u64() != Some(0)
        || body
            .get("base_resp")
            .is_some_and(|b| b["status_code"].as_u64() != Some(0))
    {
        return None;
    }
    let mut general = data["model_remains"]
        .as_array()?
        .iter()
        .filter(|row| row["model_name"] == "general");
    let row = general.next()?;
    if general.next().is_some() {
        return None;
    }
    summary([window(row, false, now), window(row, true, now)], now)
}

// MiniMax Code's coding_plan/remains endpoint reports REMAINING shares.
// See packages/local-runtime-v2/src/service/subscription-quota/projection.ts.
fn platform_window(row: &Value, weekly: bool, now: u64) -> Option<Value> {
    let (label, prefix, countdown, duration) = if weekly {
        ("每周", "current_weekly", "weekly_remains_time", WEEK)
    } else {
        ("5 小时", "current_interval", "remains_time", FIVE_HOURS)
    };
    let field = |name: &str| row.get(format!("{prefix}_{name}"));
    if let Some(status) = field("status") {
        if status.as_u64()? == 3 {
            return None;
        }
    }
    let remaining = match field("remaining_percent") {
        Some(value) => value.as_f64()?,
        None => {
            // Legacy usage_count is what is LEFT in the provider's window.
            // Only use it when the explicit percentage is absent.
            let total = field("total_count")?.as_f64()?;
            let left = field("usage_count")?.as_f64()?;
            if total <= 0.0 || !(0.0..=total).contains(&left) {
                return None;
            }
            left / total * 100.0
        }
    };
    if !(0.0..=100.0).contains(&remaining) {
        return None;
    }
    let used = 100.0 - remaining;
    let reset = match row[countdown].as_u64() {
        Some(ms) if ms == 0 || ms > duration + 300_000 => return None,
        Some(ms) if used == 0.0 && ms >= duration - 60_000 => None,
        Some(ms) => Some(now.checked_add(ms)?),
        None => None,
    };
    Some(json!({"label":label,"usedPercent":used,"resetsAt":reset}))
}

pub(super) fn parse_platform(body: &Value, now: u64) -> Option<Value> {
    let data = body.get("data").filter(|v| v.is_object()).unwrap_or(body);
    for base in [body.get("base_resp"), data.get("base_resp")]
        .into_iter()
        .flatten()
    {
        if base["status_code"].as_u64() != Some(0) {
            return None;
        }
    }
    // No model was supplied by the caller. Only a unique shared text pool
    // can be attributed to the account, never the first media or model row.
    let mut general = data["model_remains"].as_array()?.iter().filter(|row| {
        row["model_name"]
            .as_str()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("general"))
    });
    let row = general.next()?;
    if general.next().is_some() {
        return None;
    }
    summary(
        [
            platform_window(row, false, now),
            platform_window(row, true, now),
        ],
        now,
    )
}

fn summary(readings: [Option<Value>; 2], now: u64) -> Option<Value> {
    let windows = readings.into_iter().flatten().collect::<Vec<_>>();
    (!windows.is_empty()).then(|| {
        json!({
            "status":"ok", "source":"MiniMax Code", "observedAt":now, "windows":windows
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_796_729_661_813;

    fn sample() -> Value {
        json!({
            "base_resp":{"status_code":0,"status_msg":"private"},
            "model_remains":[
                {"model_name":"video","current_interval_status":2},
                {"model_name":"general",
                 "current_interval_used_percent":"8%", "current_interval_total_percent":"100%",
                 "current_interval_status":1, "end_time":NOW + 1_553_506, "remains_time":1_553_506,
                 "current_weekly_used_percent":"19%", "current_weekly_total_percent":"100%",
                 "current_weekly_status":1, "weekly_end_time":NOW + 544_690_664, "weekly_remains_time":544_690_664}
            ]
        })
    }

    #[test]
    fn returns_only_the_two_general_windows_and_no_raw_fields() {
        let result = parse(&sample(), NOW).unwrap();
        assert_eq!(
            result,
            json!({
                "status":"ok", "source":"MiniMax Code", "observedAt":NOW,
                "windows":[
                    {"label":"5 小时","usedPercent":8.0,"resetsAt":NOW + 1_553_506},
                    {"label":"每周","usedPercent":19.0,"resetsAt":NOW + 544_690_664}
                ]
            })
        );
        assert_eq!(parse(&json!({"data":sample()}), NOW), Some(result));
    }

    #[test]
    fn handles_boosts_exhaustion_and_unlimited_periods() {
        let mut body = sample();
        body["model_remains"][1]["current_interval_status"] = json!(2);
        body["model_remains"][1]["current_weekly_total_percent"] = json!("200%");
        body["model_remains"][1]["current_weekly_used_percent"] = json!(150);
        let result = parse(&body, NOW).unwrap();
        assert_eq!(result["windows"][0]["usedPercent"], 100.0);
        assert_eq!(result["windows"][1]["usedPercent"], 75.0);
        body["model_remains"][1]["current_interval_status"] = json!(3);
        let result = parse(&body, NOW).unwrap();
        assert_eq!(result["windows"].as_array().unwrap().len(), 1);
        assert_eq!(result["windows"][0]["label"], "每周");
        body["model_remains"][1]["current_weekly_status"] = json!(3);
        assert!(parse(&body, NOW).is_none());
    }

    #[test]
    fn suppresses_unstarted_deadlines_and_drops_expired_windows() {
        let mut body = sample();
        let row = &mut body["model_remains"][1];
        row["current_interval_used_percent"] = json!("0%");
        row["end_time"] = json!(NOW + FIVE_HOURS);
        row["remains_time"] = json!(FIVE_HOURS - 4);
        row["weekly_end_time"] = Value::Null;
        let result = parse(&body, NOW).unwrap();
        assert_eq!(result["windows"][0]["usedPercent"], 0.0);
        assert!(result["windows"][0]["resetsAt"].is_null());
        assert_eq!(result["windows"][1]["resetsAt"], NOW + 544_690_664);
        body["model_remains"][1]["weekly_end_time"] = json!(NOW);
        body["model_remains"][1]["end_time"] = json!(NOW - 1);
        assert!(parse(&body, NOW).is_none());
    }

    #[test]
    fn refuses_errors_ambiguous_pools_and_guesses_from_counts() {
        for code in [1003, 1004, 1016, 2062] {
            let mut body = sample();
            body["base_resp"]["status_code"] = json!(code);
            assert!(parse(&body, NOW).is_none());
            body["data"] = sample();
            assert!(parse(&body, NOW).is_none());
        }
        let mut body = sample();
        body["model_remains"][0]["model_name"] = json!("general");
        assert!(parse(&body, NOW).is_none());
        body["model_remains"] = json!([{"model_name":"video","current_interval_status":2}]);
        assert!(parse(&body, NOW).is_none());
        body["model_remains"] = json!([{"model_name":"general","current_interval_status":1,
            "current_interval_usage_count":5,"current_interval_total_count":100}]);
        assert!(parse(&body, NOW).is_none());
        for invalid in [
            json!(-1),
            json!(101),
            json!("1%%"),
            json!("NaN"),
            json!(true),
        ] {
            body["model_remains"][0]["current_interval_used_percent"] = invalid;
            assert!(parse(&body, NOW).is_none());
        }
    }

    #[test]
    fn platform_reads_remaining_shares_and_millisecond_countdowns() {
        let body = json!({
            "base_resp":{"status_code":0},
            "data":{"model_remains":[
                {"model_name":"video","current_interval_remaining_percent":1},
                {"model_name":" General ", "current_interval_remaining_percent":76.5,
                 "current_interval_total_count":100, "current_interval_usage_count":1,
                 "current_weekly_total_count":400, "current_weekly_usage_count":300,
                 "remains_time":1234567, "weekly_remains_time":456789012}
            ]}
        });
        assert_eq!(
            parse_platform(&body, NOW).unwrap(),
            json!({
                "status":"ok","source":"MiniMax Code","observedAt":NOW,
                "windows":[
                    {"label":"5 小时","usedPercent":23.5,"resetsAt":NOW + 1_234_567},
                    {"label":"每周","usedPercent":25.0,"resetsAt":NOW + 456_789_012}
                ]
            })
        );
        assert!(parse_platform(&sample(), NOW).is_none());
        assert!(parse(&body, NOW).is_none());
    }

    #[test]
    fn platform_ignores_unlimited_and_rejects_malformed_explicit_shares() {
        let mut body = json!({"model_remains":[{
            "model_name":"general","current_interval_status":3,"current_interval_remaining_percent":19,
            "current_weekly_total_count":100,"current_weekly_usage_count":75,"current_weekly_remaining_percent":0
        }]});
        let result = parse_platform(&body, NOW).unwrap();
        assert_eq!(
            result["windows"],
            json!([{"label":"每周","usedPercent":100.0,"resetsAt":null}])
        );
        for invalid in [json!(-1), json!(101), json!("25%"), Value::Null] {
            body["model_remains"][0]["current_weekly_remaining_percent"] = invalid;
            assert!(parse_platform(&body, NOW).is_none());
        }
    }

    #[test]
    fn platform_rejects_unknown_pools_errors_and_invalid_legacy_counts() {
        let mut body = json!({"model_remains":[{
            "model_name":"general","current_interval_total_count":10,"current_interval_usage_count":11
        }]});
        assert!(parse_platform(&body, NOW).is_none());
        body["model_remains"][0]["current_interval_usage_count"] = json!(10);
        assert_eq!(
            parse_platform(&body, NOW).unwrap()["windows"][0]["usedPercent"],
            0.0
        );
        assert!(
            parse_platform(&json!({"data":body,"base_resp":{"status_code":2062}}), NOW).is_none()
        );
        let duplicate = body["model_remains"][0].clone();
        body["model_remains"]
            .as_array_mut()
            .unwrap()
            .push(duplicate);
        assert!(parse_platform(&body, NOW).is_none());
        body["model_remains"] =
            json!([{"model_name":"MiniMax-M3","current_interval_remaining_percent":50}]);
        assert!(parse_platform(&body, NOW).is_none());
    }
}
