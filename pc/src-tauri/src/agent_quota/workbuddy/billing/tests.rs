use super::*;
const NOW: u64 = 1_800_000_000_000;
const FREE: &str = "TCACA_code_008_Test";
const PAID: &str = "TCACA_code_002_Subscription";
const BONUS: &str = "TCACA_code_007_Gift";
const ADDON: &str = "TCACA_code_009_Extra";
const END: &str = "2030-05-31 23:59:59";

fn group(kind: &str, total: u64, left: &str) -> Value {
    json!({"Kind":kind,"CapacityUnit":"credits","CycleTotalCapacity":total,
        "CycleRemainCapacity":left,"CycleFrozenCapacity":"0"})
}
fn pack(code: &str) -> Value {
    json!({"PackageCode":code,"CapacityUnit":"credits"})
}
fn summary() -> Value {
    let mut base = group("plan_base", 500, "454.16000003");
    base["CycleUsedCapacity"] = json!("45.83999997");
    json!({"CreditGroups":[base, group("plan_bonus",1,"1"),group("addon",12,"0.001"),
        group("benefit",5000,"5000"),group("model_exclusive",0,"0")],
        "Packages":[pack(FREE),pack(BONUS),pack(ADDON)],"accountName":"must-not-leak"})
}
fn entry(code: &str, end: &str) -> Value {
    json!({"PackageCode":code,"CycleEndTime":end})
}
fn list(rows: Vec<Value>) -> Value {
    json!({"Accounts":rows})
}

#[test]
fn reconciles_exact_decimals_and_uses_only_base_for_gauge() {
    let doc = summary();
    let free = list(vec![entry(BONUS, "2030-04-30 11:10:00"), entry(FREE, END)]);
    let row = project(&doc, Some(&free), None, NOW).unwrap();
    assert_eq!(row["windows"].as_array().unwrap().len(), 1);
    let w = &row["windows"][0];
    assert_eq!(w["used"], json!(45.83999997));
    assert_eq!(w["total"], json!(500.0));
    assert!((w["usedPercent"].as_f64().unwrap() - 9.167999994).abs() < 1e-10);
    assert_eq!(w["resetsAt"].as_u64(), timestamp("2030-05-31T15:59:59Z"));
    let detail = row["detail"].as_str().unwrap();
    for expected in [
        "基础积分剩余 454.16",
        "平台奖励积分剩余 5000.00",
        "2030/04/30 11:10",
        "套餐赠送积分剩余 1.00",
        "加购积分剩余 <0.01",
    ] {
        assert!(detail.contains(expected));
    }
    assert!(!detail.contains("模型专属"));
    assert!(!row.to_string().contains("must-not-leak"));
    assert!(!row.to_string().contains("TCACA_"));
}
#[test]
fn non_numeric_overflow_frozen_duplicate_and_unknown_fail_closed() {
    for bad in [
        json!(null),
        json!(true),
        json!(-2),
        json!("-1"),
        json!("1e6"),
        json!(" 0"),
        json!("1."),
        json!(".2"),
        json!("0.123456789"),
        json!("NaN"),
        json!("1000000000000"),
        json!("1.2.3"),
    ] {
        assert!(amount(&bad).is_none());
    }
    for (k, bad) in [
        ("CycleRemainCapacity", json!("500.1")),
        ("CycleUsedCapacity", json!("45.84000000")),
        ("CycleUsedCapacity", json!(null)),
        ("CycleFrozenCapacity", json!("0.00000001")),
        ("CycleTotalCapacity", json!(0)),
        ("CapacityUnit", json!("tokens")),
        ("Kind", json!("benefit")),
        ("Kind", json!("new")),
    ] {
        let mut doc = summary();
        doc["CreditGroups"][0][k] = bad;
        assert!(project(&doc, None, None, NOW).is_none());
        assert!(detail_requests(&doc, NOW).is_empty());
    }
    let mut doc = summary();
    doc["CreditGroups"][4] = group("benefit", 1, "1");
    assert!(project(&doc, None, None, NOW).is_none());
    for groups in [
        json!([]),
        json!([group("benefit", 100, "90")]),
        json!([group("plan_base", 0, "0")]),
    ] {
        assert!(project(&json!({"CreditGroups":groups}), None, None, NOW).is_none());
    }
}
#[test]
fn exact_endpoints_survive_missing_optional_fields() {
    for (left, percent) in [("0", 100.0), ("100", 0.0)] {
        let doc = json!({"CreditGroups":[group("plan_base",100,left)]});
        let row = project(&doc, None, None, NOW).unwrap();
        assert_eq!(row["windows"][0]["usedPercent"].as_f64(), Some(percent));
        assert!(row["windows"][0]["resetsAt"].is_null());
    }
}
#[test]
fn request_only_matching_credit_products_from_the_summary() {
    let mut doc = summary();
    doc["Packages"] = json!([pack(FREE),pack(FREE),pack(BONUS),pack(ADDON),pack(PAID),
        pack("TCACA_code_008_?"),pack("unknown"),{"CapacityUnit":"words","PackageCode":"TCACA_code_002_Z"}]);
    let requests = detail_requests(&doc, NOW);
    assert_eq!(requests.len(), 2);
    assert!(!requests[0].0);
    assert_eq!(requests[0].1["PackageCodes"], json!([BONUS, FREE]));
    assert!(requests[0].1["SlicePeriodStartTime"]
        .as_str()
        .unwrap()
        .ends_with(" 00:00:00"));
    assert!(requests[1].0);
    assert_eq!(requests[1].1["PackageCodes"], json!([PAID]));
    assert!(requests[1].1.get("SlicePeriodStartTime").is_none());
}
#[test]
fn add_ons_rewards_and_unconfirmed_free_cycles_cannot_reset_paid_dial() {
    let mut doc = summary();
    doc["Packages"].as_array_mut().unwrap().push(pack(PAID));
    let free = list(vec![entry(FREE, "2030-01-01 00:00:00")]);
    for paid in [
        None,
        Some(list(vec![entry(ADDON, END)])),
        Some(list(vec![
            entry(PAID, END),
            entry(PAID, "2031-01-01 00:00:00"),
        ])),
    ] {
        let row = project(&doc, Some(&free), paid.as_ref(), NOW).unwrap();
        assert!(row["windows"][0]["resetsAt"].is_null());
    }
    let paid = list(vec![entry(ADDON, "2031-01-01 00:00:00"), entry(PAID, END)]);
    let row = project(&doc, Some(&free), Some(&paid), NOW).unwrap();
    assert_eq!(row["windows"][0]["resetsAt"].as_u64(), timestamp(END));
}
#[test]
fn expired_or_conflicting_base_is_not_published() {
    let mut doc = summary();
    let free = list(vec![entry(FREE, END)]);
    assert!(project(&doc, Some(&free), None, timestamp(END).unwrap()).is_none());
    doc["CreditGroups"][0]["CycleEndTime"] = json!("2030-05-30 23:59:59");
    assert!(project(&doc, Some(&free), None, NOW).is_none());
    assert!(project(&doc, None, None, timestamp(END).unwrap()).is_none());
}
