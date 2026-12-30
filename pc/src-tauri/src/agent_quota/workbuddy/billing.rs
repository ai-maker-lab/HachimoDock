//! Account-level credit groups and optional package dates. Never sum the two
//! views of the same credits or copy an account identifier to the dashboard.
use chrono::{DateTime, FixedOffset, NaiveDateTime, TimeZone};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const SCALE: u128 = 100_000_000;
const PAGE: usize = 50;
const KINDS: [(&str, &str); 5] = [
    ("plan_base", "基础积分"),
    ("benefit", "平台奖励积分"),
    ("plan_bonus", "套餐赠送积分"),
    ("addon", "加购积分"),
    ("model_exclusive", "模型专属积分"),
];

// Reconcile the provider's eight-place decimals before rounding for display.
fn amount(value: &Value) -> Option<u128> {
    let number;
    let text = match value {
        Value::String(s) => s.as_str(),
        Value::Number(n) => {
            number = n.to_string();
            &number
        }
        _ => return None,
    };
    if text.is_empty() || text.len() > 21 || text.ends_with('.') {
        return None;
    }
    let (whole, frac) = text.split_once('.').unwrap_or((text, ""));
    if !(1..=12).contains(&whole.len())
        || frac.len() > 8
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some(whole.parse::<u128>().ok()? * SCALE + format!("{frac:0<8}").parse::<u128>().ok()?)
}

fn display(n: u128) -> String {
    if n > 0 && n < SCALE / 100 {
        return "<0.01".into();
    }
    let cents = (n + SCALE / 200) / (SCALE / 100);
    format!("{}.{:02}", cents / 100, cents % 100)
}

fn zone() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).unwrap()
}

fn timestamp(date: &str) -> Option<u64> {
    if date.len() > 35 {
        return None;
    }
    let t = DateTime::parse_from_rfc3339(date).ok().or_else(|| {
        let dt = NaiveDateTime::parse_from_str(date, "%Y-%m-%d %H:%M:%S").ok()?;
        zone().from_local_datetime(&dt).single()
    })?;
    t.timestamp_millis().try_into().ok()
}

struct Group {
    total: u128,
    left: u128,
    end: Option<u64>,
}

fn groups(summary: &Value, now: u64) -> Option<BTreeMap<&str, Group>> {
    let entries = summary["CreditGroups"].as_array()?;
    if !(1..=KINDS.len()).contains(&entries.len()) {
        return None;
    }
    let mut rows = BTreeMap::new();
    for g in entries {
        let name = g["Kind"].as_str()?;
        if !KINDS.iter().any(|(key, _)| *key == name)
            || rows.contains_key(name)
            || g["CapacityUnit"] != "credits"
        {
            return None;
        }
        let total = amount(&g["CycleTotalCapacity"])?;
        let left = amount(&g["CycleRemainCapacity"])?;
        let used = total.checked_sub(left)?;
        if g.get("CycleUsedCapacity")
            .is_some_and(|v| amount(v) != Some(used))
            || g.get("CycleFrozenCapacity")
                .is_some_and(|v| amount(v) != Some(0))
        {
            return None;
        }
        let end = match g.get("CycleEndTime") {
            None | Some(Value::Null) => None,
            Some(v) if v == "" => None,
            Some(v) => Some(timestamp(v.as_str()?)?),
        };
        if total > 0 && end.is_some_and(|t| t <= now) {
            return None;
        }
        rows.insert(name, Group { total, left, end });
    }
    (rows.get("plan_base")?.total > 0).then_some(rows)
}

// Only subscription packages carry the main cycle. In particular a purchased
// pack can come from the paid listing without being a subscription.
#[derive(Clone, Copy, PartialEq)]
enum Package {
    Free,
    Paid,
    Reward,
}

fn package(code: &str) -> Option<Package> {
    let (id, suffix) = code.strip_prefix("TCACA_code_")?.split_once('_')?;
    if !(1..=32).contains(&suffix.len()) || !suffix.bytes().all(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    match id {
        "001" | "008" | "035" => Some(Package::Free),
        "002" | "003" | "005" | "023" | "026" | "027" | "043" => Some(Package::Paid),
        "007" => Some(Package::Reward),
        _ => None,
    }
}

fn packages(summary: &Value) -> BTreeMap<&str, Package> {
    let mut result = BTreeMap::new();
    if let Some(rows) = summary["Packages"]
        .as_array()
        .filter(|rows| rows.len() <= 100)
    {
        for p in rows.iter().filter(|p| p["CapacityUnit"] == "credits") {
            if let Some(code) = p["PackageCode"].as_str() {
                if let Some(kind) = package(code) {
                    result.insert(code, kind);
                }
            }
        }
    }
    result
}

pub(super) fn detail_requests(summary: &Value, now: u64) -> Vec<(bool, Value)> {
    let Some(groups) = groups(summary, now) else {
        return vec![];
    };
    let Some(day) = i64::try_from(now)
        .ok()
        .and_then(|ms| zone().timestamp_millis_opt(ms).single())
    else {
        return vec![];
    };
    let packages = packages(summary);
    let mut requests = Vec::new();
    for paid in [false, true] {
        let codes: Vec<_> = packages
            .iter()
            .filter(|(_, kind)| (**kind == Package::Paid) == paid)
            .filter(|(_, kind)| {
                **kind != Package::Reward || groups.get("benefit").is_some_and(|g| g.left > 0)
            })
            .map(|(code, _)| *code)
            .collect();
        if codes.is_empty() || codes.len() > 16 {
            continue;
        }
        let mut data = json!({"PageNumber":1,"PageSize":PAGE,"PackageCodes":codes,"Status":[0,3]});
        if !paid {
            data["SlicePeriodStartTime"] = json!(day.format("%Y-%m-%d 00:00:00").to_string());
            data["SlicePeriodEndTime"] = json!(day.format("%Y-%m-%d 23:59:59").to_string());
        }
        requests.push((paid, data));
    }
    requests
}

// Do not let unrelated grants, a partial listing or an ambiguous active
// subscription set bound the lifetime of the primary dial.
fn cycle(list: Option<&Value>, packages: &BTreeMap<&str, Package>, kind: Package) -> Option<u64> {
    let rows = list?["Accounts"].as_array()?;
    if rows.len() >= PAGE {
        return None;
    }
    let mut ends = BTreeSet::new();
    for row in rows {
        if row.get("CapacityUnit").is_some_and(|u| u != "credits")
            || packages.get(row["PackageCode"].as_str().unwrap_or("")) != Some(&kind)
        {
            continue;
        }
        if kind == Package::Reward
            && row
                .get("CycleCapacityRemainPrecise")
                .or_else(|| row.get("CycleCapacityRemain"))
                .is_some_and(|n| amount(n) == Some(0))
        {
            continue;
        }
        ends.insert(timestamp(row["CycleEndTime"].as_str()?)?);
    }
    if ends.len() != 1 && kind != Package::Reward {
        return None;
    }
    ends.first().copied()
}

pub(super) fn project(
    summary: &Value,
    free: Option<&Value>,
    paid: Option<&Value>,
    now: u64,
) -> Option<Value> {
    let groups = groups(summary, now)?;
    let base = groups.get("plan_base")?;
    let packages = packages(summary);
    let paid_plan = packages.values().any(|kind| *kind == Package::Paid);
    let end = if paid_plan {
        cycle(paid, &packages, Package::Paid)
    } else if summary["IsPaidUser"] == true {
        None
    } else {
        cycle(free, &packages, Package::Free)
    };
    if end.is_some() && base.end.is_some() && end != base.end {
        return None;
    }
    let reset = base.end.or(end);
    if reset.is_some_and(|t| t <= now) {
        return None;
    }

    let mut detail = Vec::new();
    for (kind, label) in KINDS {
        if let Some(g) = groups.get(kind).filter(|g| g.total > 0) {
            detail.push(format!("{label}剩余 {}", display(g.left)));
            if kind == "benefit" && g.left > 0 {
                if let Some(t) = g
                    .end
                    .or_else(|| cycle(free, &packages, Package::Reward))
                    .filter(|t| *t > now)
                {
                    let date = zone().timestamp_millis_opt(t.try_into().ok()?).single()?;
                    detail.push(format!(
                        "奖励最近到期 {}（北京时间）",
                        date.format("%Y/%m/%d %H:%M")
                    ));
                }
            }
        }
    }
    let used = base.total - base.left;
    let percent = used as f64 / base.total as f64 * 100.0;
    Some(json!({
        "status":"ok","observedAt":now,"source":"WorkBuddy · 客户端积分","detail":detail.join("，"),
        "windows":[{"label":"套餐基础积分","unit":"积分","used":used as f64/SCALE as f64,
            "total":base.total as f64/SCALE as f64,"usedPercent":percent,"resetsAt":reset}]
    }))
}

#[cfg(test)]
mod tests;
