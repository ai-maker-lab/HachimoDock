//! Only today's totals are retained. No key codes, input content, pointer
//! coordinates, event times or per-application history enter the snapshot.
use super::{CLICKS, HEATMAP, KEY_COUNT, MOVEMENT, SHORTCUTS};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const WIDTH: usize = 15;
const HEIGHT: usize = 8;
const OPERATIONS: [&str; 5] = ["复制", "粘贴", "全选", "剪切", "撤销"];
const ENABLE: &str = "等待本机活动统计启动";

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Totals {
    day: i32,
    keys: u32,
    clicks: u32,
    move_px: u32,
    shortcuts: [u32; 5],
    // Fixed dimensions on disk and in RAM, including after deserialization.
    heat: [[u32; WIDTH]; HEIGHT],
}

fn valid_day(day: i32) -> bool {
    (10000101..=99991231).contains(&day)
        && chrono::NaiveDate::from_ymd_opt(
            day / 10000,
            (day / 100 % 100) as u32,
            (day % 100) as u32,
        )
        .is_some()
}

fn count_label(n: Option<u32>) -> String {
    match n {
        None => "—".into(),
        Some(n) if n < 1_000_000 => n.to_string(),
        Some(n) if n < 100_000_000 => format!("{}万", n / 10_000),
        Some(n) => format!("{}.{}亿", n / 100_000_000, n / 10_000_000 % 10),
    }
}

fn movement(px: Option<u32>) -> String {
    match px {
        None => "移动 —".into(),
        Some(n) if n < 1000 => format!("移动约 {n} 像素"),
        Some(n) => {
            let tenths = (u64::from(n) + 50) / 100;
            if tenths < 10_000 && tenths % 10 != 0 {
                format!("移动约 {}.{} 千像素", tenths / 10, tenths % 10)
            } else {
                format!("移动约 {} 千像素", (u64::from(n) + 500) / 1000)
            }
        }
    }
}

impl Totals {
    // A heatmap grant only accumulates occupied buckets. It need not also
    // enable the independent click-total field (and vice versa).
    pub(super) fn record(
        &mut self,
        day: i32,
        keys: u32,
        clicks: u32,
        cell: Option<(usize, u32)>,
        distance_px: u32,
        shortcuts: [u32; 5],
    ) -> bool {
        if !valid_day(day) {
            return false;
        }
        let mut changed = false;
        if self.day != day {
            changed = self.day != 0;
            *self = Self {
                day,
                ..Self::default()
            };
        }
        let mut add = |total: &mut u32, n| {
            let next = total.saturating_add(n);
            changed |= *total != next;
            *total = next;
        };
        add(&mut self.keys, keys);
        add(&mut self.clicks, clicks);
        add(&mut self.move_px, distance_px);
        if let Some((index, n)) = cell.filter(|&(i, _)| i < WIDTH * HEIGHT) {
            add(&mut self.heat[index / WIDTH][index % WIDTH], n);
        }
        for (total, delta) in self.shortcuts.iter_mut().zip(shortcuts) {
            add(total, delta);
        }
        changed
    }

    pub(super) fn snapshot(&self, day: i32, requested: u8, supported: u8) -> Value {
        // Apply both gates before deriving even the labels, order or status.
        let running = requested != 0;
        let active = requested & supported;
        let empty = Self::default();
        let t = if self.day == day && valid_day(day) {
            self
        } else {
            &empty
        };
        let keys = (active & KEY_COUNT != 0).then_some(t.keys);
        let clicks = (active & CLICKS != 0).then_some(t.clicks);
        let distance = (active & MOVEMENT != 0).then_some(t.move_px);
        let counts = t.shortcuts.map(|n| (active & SHORTCUTS != 0).then_some(n));
        let mut order = [0usize, 1, 2, 3, 4];
        // Preserve the documented order for ties.
        order.sort_by_key(|&i| std::cmp::Reverse(counts[i]));
        let rank = |i: usize| {
            let index = order[i];
            format!(
                "{:02} {} {}",
                i + 1,
                OPERATIONS[index],
                count_label(counts[index])
            )
        };
        let peak = if active & HEATMAP != 0 {
            t.heat.iter().flatten().copied().max().unwrap_or(0)
        } else {
            0
        };
        // Normalize across the whole surface before splitting the two 60-byte fields.
        let heat: String = t
            .heat
            .iter()
            .flatten()
            .map(|&n| {
                if n == 0 || peak == 0 {
                    'a'
                } else if u64::from(n) * 3 <= u64::from(peak) {
                    'b'
                } else if u64::from(n) * 3 <= u64::from(peak) * 2 {
                    'c'
                } else {
                    'd'
                }
            })
            .collect();
        let (upper, lower) = heat.split_at(WIDTH * HEIGHT / 2);
        let has_shortcuts = counts.iter().flatten().any(|&n| n > 0);
        let seen = has_shortcuts
            || peak != 0
            || [keys, clicks, distance]
                .into_iter()
                .flatten()
                .any(|n| n > 0);
        let status = if !running {
            ENABLE
        } else if active == 0 {
            "当前系统暂无可用统计"
        } else if seen {
            if active == requested {
                "今日累计，仅统计开启时段"
            } else {
                "仅统计开启时段，部分数据不可用"
            }
        } else if active & (CLICKS | HEATMAP) != 0 {
            if keys.is_some() {
                "试试打字或点击"
            } else {
                "试试点击鼠标"
            }
        } else if keys.is_some() {
            "试试打字"
        } else if distance.is_some() {
            "试试移动鼠标"
        } else {
            "试试复制或粘贴"
        };
        let heat_status = if !running {
            ENABLE
        } else if requested & HEATMAP == 0 {
            "未启用热区统计"
        } else if active & HEATMAP == 0 {
            "当前系统暂不支持鼠标统计"
        } else if peak == 0 && clicks.is_some_and(|n| n > 0) {
            "已记录点击，暂无区域数据"
        } else if peak == 0 {
            "点击鼠标，查看常用区域"
        } else {
            "今日点击分布，按区域汇总"
        };
        let top_status = if !running {
            ENABLE
        } else if requested & SHORTCUTS == 0 {
            "未启用快捷键统计"
        } else if active & SHORTCUTS == 0 && cfg!(target_os = "macos") {
            "请在电脑端检查快捷键权限"
        } else if active & SHORTCUTS == 0 {
            "当前系统暂不支持快捷键统计"
        } else if !has_shortcuts {
            "试试复制或粘贴"
        } else {
            "仅统计这五种快捷键操作"
        };
        json!({
            "today": {
                "copy": counts[0], "paste": counts[1], "select_all": counts[2],
                "cut": counts[3], "undo": counts[4],
                "keys": keys, "clicks": clicks, "move_px": distance
            },
            "copyLabel": count_label(counts[0]), "pasteLabel": count_label(counts[1]),
            "clicksLabel": format!("点击 {}", count_label(clicks)),
            "keysLabel": format!("按键 {}", count_label(keys)),
            "distanceLabel": movement(distance), "status": status,
            "heatTop": upper, "heatBottom": lower, "heatStatus": heat_status,
            "top1": rank(0), "top2": rank(1), "top3": rank(2),
            "top4": rank(3), "top5": rank(4), "topStatus": top_status
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_activity::ALL;
    const DAY: i32 = 20261231;
    const NEXT: i32 = 20270101;

    fn all(t: &Totals, day: i32) -> Value {
        t.snapshot(day, ALL, ALL)
    }

    #[test]
    fn sums_deltas_and_ranks_shortcuts_with_stable_ties() {
        let mut t = Totals::default();
        t.record(DAY, 10, 1, Some((0, 1)), 999, [1, 2, 1, 0, 1]);
        t.record(DAY, 4, 2, Some((1, 2)), 501, [2, 1, 0, 1, 4]);
        let snapshot = all(&t, DAY);
        assert_eq!(
            snapshot["today"],
            json!({
                "copy":3,"paste":3,"select_all":1,"cut":1,"undo":5,
                "keys":14,"clicks":3,"move_px":1500
            })
        );
        assert_eq!(snapshot["copyLabel"], "3");
        assert_eq!(snapshot["pasteLabel"], "3");
        assert_eq!(snapshot["distanceLabel"], "移动约 1.5 千像素");
        for (i, text) in [
            "01 撤销 5",
            "02 复制 3",
            "03 粘贴 3",
            "04 全选 1",
            "05 剪切 1",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(snapshot[format!("top{}", i + 1)].as_str(), Some(*text));
        }
    }

    #[test]
    fn heat_is_row_major_normalized_across_halves_and_counts_only_clicks() {
        let mut t = Totals::default();
        for (cell, clicks) in [
            (0, 1),
            (59, 2),
            (60, 4),
            (119, 6),
            (42, 0),
            (120, 5),
            (usize::MAX, 1),
        ] {
            t.record(DAY, 1, clicks, Some((cell, clicks)), 90, [0; 5]);
        }
        t.record(DAY, 0, 3, None, 0, [0; 5]);
        let v = all(&t, DAY);
        assert_eq!(v["today"]["clicks"], 22);
        assert_eq!(v["heatTop"], format!("b{}b", "a".repeat(58)));
        assert_eq!(v["heatBottom"], format!("c{}d", "a".repeat(58)));
    }

    #[test]
    fn pause_and_partial_support_do_not_pass_off_missing_values_as_zero() {
        let mut t = Totals::default();
        t.record(DAY, 14, 3, Some((5, 3)), 23, [4; 5]);
        let off = t.snapshot(DAY, 0, ALL);
        assert!(off["today"]
            .as_object()
            .unwrap()
            .values()
            .all(Value::is_null));
        assert_eq!(off["copyLabel"], "—");
        assert_eq!(off["status"], ENABLE);
        assert_eq!(off["heatTop"], "a".repeat(60));
        let partial = t.snapshot(DAY, ALL, KEY_COUNT);
        assert_eq!(partial["today"]["keys"], 14);
        assert!(partial["today"]["clicks"].is_null() && partial["today"]["move_px"].is_null());
        assert!(partial["today"]["copy"].is_null());
        assert_eq!(partial["top1"], "01 复制 —");
        assert_eq!(partial["heatTop"], "a".repeat(60));
        let other = t.snapshot(DAY, ALL, ALL & !KEY_COUNT);
        assert_eq!(other["today"]["copy"], 4);
        assert!(other["today"]["keys"].is_null());
    }

    #[test]
    fn restored_totals_clear_at_midnight_even_before_new_activity() {
        let mut t = Totals::default();
        t.record(DAY, 2, 3, Some((2, 3)), 4, [1; 5]);
        let mut saved: Totals = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
        assert_eq!(all(&saved, DAY), all(&t, DAY));
        let next = all(&saved, NEXT);
        assert!(next["today"].as_object().unwrap().values().all(|v| v == 0));
        assert_eq!(next["heatTop"], "a".repeat(60));
        assert!(next["status"].as_str().unwrap().contains("试试"));
        saved.record(NEXT, 1, 0, None, 0, [0; 5]);
        assert_eq!(all(&saved, NEXT)["today"]["keys"], 1);
        assert_eq!(all(&saved, NEXT)["today"]["copy"], 0);
        assert_eq!(all(&saved, DAY)["today"]["keys"], 0);
    }

    #[test]
    fn saturates_bad_deltas_and_bounds_all_wire_labels() {
        let mut t = Totals::default();
        for _ in 0..2 {
            t.record(
                DAY,
                u32::MAX,
                u32::MAX,
                Some((119, u32::MAX)),
                u32::MAX,
                [u32::MAX; 5],
            );
        }
        let v = all(&t, DAY);
        assert!(v["today"]
            .as_object()
            .unwrap()
            .values()
            .all(|n| n.as_u64() == Some(u64::from(u32::MAX))));
        assert_eq!(v["heatBottom"], format!("{}d", "a".repeat(59)));
        for label in v.as_object().unwrap().values().filter_map(Value::as_str) {
            assert!(label.len() <= 63, "{label}");
        }
        for n in [0, 999_999, 1_000_000, 99_999_999, 100_000_000, u32::MAX] {
            assert!(count_label(Some(n)).chars().count() <= 6);
        }
        assert_eq!(movement(Some(750)), "移动约 750 像素");
        assert_eq!(movement(Some(12000)), "移动约 12 千像素");
        assert_eq!(movement(Some(1_000_450)), "移动约 1000 千像素");
    }

    #[test]
    fn fixed_size_archive_rejects_missing_or_extra_data_and_ignores_invalid_dates() {
        let mut t = Totals::default();
        t.record(DAY, 1, 2, None, 3, [4; 5]);
        let saved = serde_json::to_value(t).unwrap();
        for (field, invalid) in [
            ("heat", json!([[1]])),
            ("shortcuts", json!([])),
            ("clicks", json!(-1)),
            ("keys", json!(4294967296u64)),
            ("raw", json!(false)),
        ] {
            let mut copy = saved.clone();
            copy[field] = invalid;
            assert!(serde_json::from_value::<Totals>(copy).is_err());
        }
        let mut invalid = saved;
        invalid["day"] = json!(20260229);
        let mut totals: Totals = serde_json::from_value(invalid).unwrap();
        totals.record(20260229, 10, 0, None, 0, [0; 5]);
        assert_eq!(all(&totals, 20260229)["today"]["keys"], 0);
        totals.record(DAY, 2, 0, None, 0, [0; 5]);
        assert_eq!(all(&totals, DAY)["today"]["keys"], 2);
    }
}
