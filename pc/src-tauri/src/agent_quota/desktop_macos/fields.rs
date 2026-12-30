//! Parse only the labelled values on the DeepSeek Harness account card.
//! No account names, page strings, or identifiers cross this boundary.
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

static AMOUNT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:0|[1-9][0-9]{0,11}|[1-9][0-9]{0,2}(?:,[0-9]{3}){1,3})(?:\.[0-9]{1,2})?$")
        .unwrap()
});

// Read amounts in cents to preserve the displayed precision.
fn amount(s: &str) -> Option<u64> {
    if !AMOUNT.is_match(s) {
        return None;
    }
    let (whole, decimals) = s.split_once('.').unwrap_or((s, ""));
    let whole = whole.replace(',', "").parse::<u64>().ok()?;
    let cents = format!("{decimals:0<2}").parse::<u64>().ok()?;
    Some(whole * 100 + cents)
}

fn display(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

// Discard unrelated controls and labels even on a verified billing page.
// Keep a separator for gaps so unrelated numbers can't join across them.
#[derive(Default)]
pub(super) struct Card(String);

impl Card {
    pub(super) fn push(&mut self, text: &str) -> Option<()> {
        static PARTS: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"^(?:[0-9.,:%/¥￥$\s]+|充值余额|更多)+$").unwrap());
        if text.trim().is_empty() {
            return Some(());
        }
        let field = if PARTS.is_match(text) { text } else { "|" };
        self.0.push(' ');
        self.0.push_str(field);
        (self.0.len() <= 4096).then_some(())
    }

    pub(super) fn deepseek(&self, now: u64) -> Option<Value> {
        static BALANCE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"充值余额\s*([¥￥])\s*([0-9.,]+)\s*更多(?:\s|$)").unwrap()
        });
        if self.0.matches("充值余额").count() != 1 {
            return None;
        }
        let balance = BALANCE.captures(&self.0)?;
        let detail = format!("充值余额 ¥{} CNY", display(amount(&balance[2])?));
        Some(
            json!({"status":"balance","source":"DeepSeek Harness · 客户端账号与余额",
            "observedAt":now,"windows":[],"detail":detail}),
        )
    }
}
