use super::*;

#[test]
#[ignore = "requires an already open DeepSeek account settings page and pre-existing AX trust"]
fn deepseek_visible_smoke() {
    assert!(read("deepseek-harness").is_some_and(
        |v| v["status"] == "balance" && v["windows"].as_array().is_some_and(Vec::is_empty)
    ));
}

const NOW: u64 = 1_700_000_000_000;
fn fixture(text: &str) -> Card {
    let mut card = Card::default();
    for part in text.split('|') {
        card.push(part).unwrap();
    }
    card
}

#[test]
fn deepseek_returns_only_labelled_recharge_balance() {
    for card in ["ignored|充值余额 ¥1,005.20 更多", "充值余额|￥|1005.2|更多"] {
        let v = fixture(card).deepseek(NOW).unwrap();
        assert_eq!(v["status"], "balance");
        assert_eq!(v["observedAt"], NOW);
        assert_eq!(v["windows"], serde_json::json!([]));
        assert_eq!(v["detail"], "充值余额 ¥1005.20 CNY");
        assert!(!v.to_string().contains("ignored"));
    }
    assert!(fixture("充值余额 ¥0.00 更多").deepseek(NOW).is_some());
    for invalid in [
        "充值余额 ¥1,00.20 更多",
        "充值余额 ¥-1.00 更多",
        "余额 ¥1.00 更多",
        "赠金余额 ¥1.00 更多",
        "充值余额 ¥1.01 更多|充值余额 ¥2.00 更多",
        "充值余额 $10 更多",
        "充值余额 ¥-- 更多",
        "充值余额 10 更多",
        "充值余额 ¥100.123 更多",
        "充值余额 ¥100/200 更多",
    ] {
        assert!(fixture(invalid).deepseek(NOW).is_none());
    }
}

#[test]
fn reject_other_agents_before_accessibility_lookup() {
    assert!(read("other").is_none());
}

#[test]
fn electron_must_be_the_matching_bundles_main_executable() {
    let dsh = "/Applications/DeepSeek Harness.app";
    for exe in ["DeepSeek Harness", "Electron"] {
        assert!(executable(dsh, &format!("{dsh}/Contents/MacOS/{exe}")));
    }
    for (bundle, exe) in [
        (dsh, "/Applications/Other.app/Contents/MacOS/Electron"),
        (
            "/Applications/Other.app",
            "/Applications/Other.app/Contents/MacOS/Electron",
        ),
        (
            dsh,
            "/Applications/DeepSeek Harness.app/Contents/MacOS/Electron Helper",
        ),
        (
            dsh,
            "/Applications/DeepSeek Harness.app/Contents/Resources/MacOS/Electron",
        ),
        (
            "DeepSeek Harness.app",
            "DeepSeek Harness.app/Contents/MacOS/Electron",
        ),
    ] {
        assert!(!executable(bundle, exe));
    }
}
