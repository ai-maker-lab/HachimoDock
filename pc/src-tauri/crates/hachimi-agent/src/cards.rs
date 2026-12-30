//! Device card admission must not change an exact voice selection. A prompt
//! is an independent decision, even if another prompt has identical text.
use serde_json::Value;
pub const HOLD_MS: u64 = 60_000;
pub const SLOTS: usize = 8;

pub fn terminal_remaining(now: u64, changed: u64, prior: Option<u64>, elapsed: u64) -> u64 {
    let from_source = HOLD_MS.saturating_sub(now.saturating_sub(changed));
    prior.map_or(from_source, |p| from_source.min(p.saturating_sub(elapsed)))
}

pub fn push_distinct(cards: &mut Vec<Value>, card: Value, pinned: Option<&str>) {
    if card["state"] != "waiting_user" {
        if let Some(existing) = cards.iter_mut().find(|c| {
            c["state"] == card["state"]
                && c["title"] == card["title"]
                && c["content"] == card["content"]
        }) {
            // Slot priority cannot recover a target discarded during deduplication.
            if pinned.is_some_and(|id| id != "auto" && card["id"] == id) {
                *existing = card;
            }
            return;
        }
    }
    cards.push(card);
}

/// Select by priority then restore presentation order, keeping encoder order stable.
pub fn limit(cards: &mut Vec<Value>, pinned: Option<&str>, active: impl Fn(&Value) -> bool) {
    if cards.len() <= SLOTS {
        return;
    }
    let mut indices: Vec<_> = (0..cards.len()).collect();
    indices.sort_by_key(|&i| {
        let c = &cards[i];
        if pinned.is_some_and(|id| id != "auto" && c["id"] == id) {
            0
        } else if c["state"] == "waiting_user" {
            1
        } else if active(c) {
            2
        } else {
            3
        }
    });
    let mut index = 0;
    cards.retain(|_| {
        let keep = indices[..SLOTS].contains(&index);
        index += 1;
        keep
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn stable_order_pinned_and_independent_prompts_survive_pressure() {
        let mut cards: Vec<Value> = (1..=8)
            .map(|n| json!({"id":n.to_string(),"state":"working"}))
            .collect();
        for id in ["ask1", "ask2"] {
            push_distinct(
                &mut cards,
                json!({"id":id,"state":"waiting_user","title":"same"}),
                Some("8"),
            );
        }
        limit(&mut cards, Some("8"), |_| true);
        assert_eq!(
            cards
                .iter()
                .map(|v| v["id"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["1", "2", "3", "4", "5", "8", "ask1", "ask2"]
        );
    }
    #[test]
    fn stale_completions_and_replayed_updates_never_renew() {
        assert_eq!(terminal_remaining(120_000, 15_000, None, 0), 0);
        assert_eq!(terminal_remaining(120_000, 100_000, None, 0), 40_000);
        assert_eq!(terminal_remaining(120_000, 119_000, Some(4000), 1000), 3000);
    }
}
