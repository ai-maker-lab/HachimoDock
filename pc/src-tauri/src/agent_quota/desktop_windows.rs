//! Windows client-owned quota surfaces. No browser login, account store,
//! simulated gestures, or automatic launch of the monitored application.
use regex::Regex;
use serde_json::{json, Value};
use std::sync::LazyLock;

#[cfg(windows)]
mod uia;

// The same card data and decimal rules are used on both desktops.
#[path = "desktop_macos/fields.rs"]
mod fields;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Agent {
    Mimo,
    Dsh,
    Doubao,
}

impl Agent {
    fn identify(id: &str) -> Option<Self> {
        match id {
            "mimocode" => Some(Self::Mimo),
            "deepseek-harness" => Some(Self::Dsh),
            "doubao-work" => Some(Self::Doubao),
            _ => None,
        }
    }

    fn image(self) -> &'static str {
        match self {
            Self::Mimo => "Xiaomi MiMo.exe",
            Self::Dsh => "DeepSeek Harness.exe",
            Self::Doubao => "DoubaoWork.exe",
        }
    }
}

// A wake-up hint only. The UIA reader independently verifies its window and
// document before and after reading. A hidden client may still serve local IPC.
#[cfg(windows)]
pub(super) fn lifecycle(id: &str) -> Option<(u32, usize)> {
    uia::lifecycle(Agent::identify(id)?)
}

// Chromium helpers share their parent's image and can restart independently.
// Prefer a root PID, with a deterministic fallback for recycled parent IDs.
fn background_pid(processes: &[(u32, u32)]) -> u32 {
    processes
        .iter()
        .filter(|(_, parent)| !processes.iter().any(|(pid, _)| pid == parent))
        .map(|&(pid, _)| pid)
        .min()
        .or_else(|| processes.iter().map(|&(pid, _)| pid).min())
        .unwrap_or(0)
}

#[cfg(windows)]
pub(super) fn read(id: &str) -> Option<Value> {
    use std::{
        sync::{mpsc, Mutex},
        thread,
        time::{Duration, Instant},
    };
    // A broken third-party UIA provider can ignore its COM timeouts. Do not
    // retain a quota worker or queue another UIA traversal if that happens.
    static READERS: [Mutex<()>; 3] = [const { Mutex::new(()) }; 3];
    let agent = Agent::identify(id)?;
    let lane = &READERS[agent as usize];
    let (send, recv) = mpsc::sync_channel(1);
    let budget = Duration::from_millis(2200);
    let deadline = Instant::now() + budget;
    thread::Builder::new()
        .name("quota-uia".into())
        .spawn(move || {
            let Ok(_guard) = lane.try_lock() else { return };
            let result = uia::probe(agent, deadline);
            let _ = send.send(result);
        })
        .ok()?;
    recv.recv_timeout(budget).ok()?
}

// Xiaomi MiMo desktop 26.1218 exposes its own rounded *remaining*
// percentage on the permanent usage-meter button in the left rail. This
// is independent of the platform API account's Token Plan credits.
fn mimo(label: &str, now: u64) -> Option<Value> {
    static METER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^(?:(?:每周限额：剩余|每週限額：剩餘)\s*(100|[1-9]?[0-9])%|Weekly limit:\s*(100|[1-9]?[0-9])% left)$"
    ).unwrap()
    });
    let fields = METER.captures(label)?;
    let remaining = fields
        .get(1)
        .or_else(|| fields.get(2))?
        .as_str()
        .parse::<u8>()
        .ok()?;
    Some(
        json!({"status":"ok", "observedAt":now, "source":"MiMo Desktop · 客户端",
        "detail":format!("客户端显示本周剩余 {remaining}%"),
        "windows":[{"label":"每周限额","usedPercent":100 - remaining}]}),
    )
}

fn sidebar(window: [i32; 4], button: [i32; 4]) -> bool {
    let [x, y, right, bottom] = window.map(i64::from);
    let [bx, by, br, bb] = button.map(i64::from);
    let (w, h) = (right - x, bottom - y);
    // Do not consider the composer, reply content or right-hand browser.
    w > 0
        && h > 0
        && bx >= x
        && by > y + h / 2
        && bb <= bottom
        && br <= x + w / 5
        && br > bx
        && bb > by
        && br - bx <= 2 * (bb - by)
        && bb - by <= 2 * (br - bx)
}

fn doubao_page(raw: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https"
        && url.host_str() == Some("www.doubao.com")
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path().trim_end_matches('/') == "/member/quota-management"
        && url
            .query_pairs()
            .filter(|(name, _)| name == "is_work")
            .map(|(_, v)| v)
            .eq(["1"])
}

// Accept only unambiguous labelled windows on the official embedded quota
// document. Do not sum windows, derive from local tokens, or guess a reset.
fn doubao<'a>(cards: impl IntoIterator<Item = &'a str>, now: u64) -> Option<Value> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"^(当前时段|7\s*天)(?:额度|用量)?[\s:：]*(?:已用|已使用|已消耗)[\s:：]*(<\s*1|[0-9]+(?:\.[0-9]+)?)\s*%$"
    ).unwrap()
    });
    let mut rows = Vec::new();
    for text in cards {
        let fields = ROW.captures(text)?;
        let pct = &fields[2];
        let under = pct.starts_with('<');
        let used = if under { 0.0 } else { pct.parse::<f64>().ok()? };
        let kind = if &fields[1] == "当前时段" { 1 } else { 2 };
        rows.push(json!({"window_type":kind,"used_percent":used,"less_than_one_percent":under}));
    }
    super::billing::doubao_desktop(&json!({"windows":rows}), now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_client_survives_renderer_churn_and_process_reordering() {
        assert_eq!(background_pid(&[]), 0);
        assert_eq!(background_pid(&[(8, 44), (44, 1), (6, 8)]), 44);
        assert_eq!(background_pid(&[(44, 1), (5, 44)]), 44);
        assert_eq!(background_pid(&[(80, 1), (44, 1), (6, 80)]), 44);
        assert_eq!(background_pid(&[(44, 8), (8, 44)]), 8);
    }

    #[test]
    fn closed_provider_and_process_list() {
        for (id, image) in [
            ("mimocode", "Xiaomi MiMo.exe"),
            ("deepseek-harness", "DeepSeek Harness.exe"),
            ("doubao-work", "DoubaoWork.exe"),
        ] {
            assert_eq!(Agent::identify(id).unwrap().image(), image);
        }
        for raw in [
            "",
            "MiMo",
            "mimo",
            "workbuddy",
            "doubao",
            "browser",
            "deepseek-harness.exe",
        ] {
            assert!(Agent::identify(raw).is_none());
        }
    }

    #[test]
    fn mimo_inverts_only_the_client_meter_and_preserves_explicit_zero() {
        for (label, used) in [
            ("每周限额：剩余 100%", 0),
            ("每周限额：剩余 0%", 100),
            ("每週限額：剩餘 3%", 97),
            ("Weekly limit: 77% left", 23),
        ] {
            let value = mimo(label, 7).unwrap();
            assert_eq!(value["windows"][0]["usedPercent"], used);
            assert_eq!(value["observedAt"], 7);
        }
        for label in [
            "已使用 70%",
            "每周限额：剩余 101%",
            "每周限额：剩余 05%",
            "每周限额：剩余 0.9%",
            "剩余 70%",
            "回复 每周限额：剩余 50%",
            "Weekly limit: 10% left.",
        ] {
            assert!(mimo(label, 1).is_none());
        }
    }

    #[test]
    fn meter_must_be_in_the_left_rail_even_on_another_monitor() {
        let win = [-1500, -300, -300, 500];
        assert!(sidebar(win, [-1490, 379, -1454, 415]));
        for b in [
            [-420, 380, -380, 420],
            [-1490, -290, -1454, -254],
            [-1500, 418, -1499, 418],
            [-1490, 379, -1300, 415],
            [i32::MIN, 100, i32::MAX, 500],
        ] {
            assert!(!sidebar(win, b));
        }
    }

    #[test]
    fn only_the_doubao_work_billing_document_can_project_percentages() {
        let page = "https://www.doubao.com/member/quota-management";
        assert!(doubao_page(&format!(
            "{page}?platform=desktop&is_work=1&is_setting_iframe=1&locale=zh"
        )));
        for url in [
            page,
            "http://www.doubao.com/member/quota-management?is_work=1",
            "https://www.doubao.com/chat?is_work=1",
            "https://www.doubao.com.invalid/member/quota-management?is_work=1",
            "https://www.doubao.com/member/quota-management?is_work=0&is_work=1",
        ] {
            assert!(!doubao_page(url));
        }
        let d = doubao(["7 天额度 已用 35.5 %", "当前时段 已使用 < 1%"], 3).unwrap();
        assert_eq!(d["windows"][0]["lessThanOne"], true);
        assert_eq!(d["windows"][1]["usedPercent"], 35.5);
        assert!(doubao(["7 天 已使用 31%", "7 天 已使用 30%"], 3).is_none());
        for bad in [
            "当前时段 已使用 101%",
            "7 天 剩余 90%",
            "当前时段 已使用 -10%",
            "对话：当前时段 已使用 1%",
        ] {
            assert!(doubao([bad], 3).is_none());
        }
    }

    #[test]
    fn dsh_reuses_only_verified_recharge_fields() {
        let mut card = fields::Card::default();
        for text in ["private", "充值余额", "¥", "1,032.05", "更多"] {
            card.push(text).unwrap();
        }
        let value = card.deepseek(9).unwrap();
        assert_eq!(value["status"], "balance");
        assert_eq!(value["detail"], "充值余额 ¥1032.05 CNY");
        assert_eq!(value["windows"], json!([]));
        assert!(!value.to_string().contains("private"));
    }
}
