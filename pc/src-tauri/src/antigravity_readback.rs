//! A macOS Antigravity paste has no native receipt. This module may only read
//! the pinned editor. It has no access to the clipboard or keyboard.
use std::time::Duration;

pub(super) const BUDGET: Duration = Duration::from_millis(1800);

fn rich_text(raw: &str) -> String {
    // Do not trim spaces, normalize punctuation, remove embedded characters,
    // or match a substring. The original draft must still be present in full.
    raw.trim_matches(['\u{feff}', '\u{200b}'])
        .replace("\r\n", "\n")
        .replace('\u{a0}', " ")
}

fn matches_draft(raw: &str, expected: &str) -> bool {
    let normalized = rich_text(raw);
    let expected = rich_text(expected);
    !expected.is_empty()
        && (normalized == expected || normalized.strip_suffix('\n') == Some(expected.as_str()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Source {
    Value,
    Range,
    AttributedRange,
    Children,
    Marker,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Paste {
    Ready,
    ReadyWithoutBaseline,
    Attempted,
    Posted,
    PostedWithoutBaseline,
    Verified(Source),
    Retired,
}

impl Paste {
    // Mark the attempt before posting a key. An error may occur after key-down.
    pub(super) fn begin(&mut self) -> bool {
        if !matches!(self, Self::Ready | Self::ReadyWithoutBaseline) {
            return false;
        }
        *self = Self::Attempted;
        true
    }

    // Posting the native key is the end of dictation. This state does
    // not authorize a submit, even if a caller supplies a matching string.
    pub(super) fn posted(&mut self, known: bool) {
        if *self == Self::Attempted {
            *self = if known {
                Self::Posted
            } else {
                Self::PostedWithoutBaseline
            };
        }
    }

    // AXValue can catch up between the paste receipt and explicit Confirm.
    // Both fresh reads still have to match the original bytes exactly. Keep
    // the stronger post-submit evidence if either read needed a fallback.
    pub(super) fn submit_evidence(
        self,
        reading: &Reading,
        acknowledged: &str,
        task: bool,
    ) -> Option<Source> {
        if reading.raw != acknowledged || acknowledged.is_empty() {
            return None;
        }
        match self {
            Self::Verified(source) => Some(match (source, reading.source) {
                (Source::Children, _) | (_, Source::Children) => Source::Children,
                (first, Source::Value) => first,
                (_, latest) => latest,
            }),
            // A handoff replaces the full draft outside the dictation path.
            Self::Ready if task => Some(reading.source),
            _ => None,
        }
    }
}

impl Source {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Range => "range",
            Self::AttributedRange => "attributed_range",
            Self::Children => "children",
            Self::Marker => "editor_marker",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Reading {
    pub raw: String,
    pub source: Source,
}

pub(super) struct Receipt {
    pub reading: Reading,
    pub kind: &'static str,
}

// Chromium may keep returning the *old* AXValue indefinitely. An independent
// full range or complete text subtree may supersede this one known stale value,
// but never supersede an unrelated manual edit. All lengths are UTF-16 units.
pub(super) fn resolve(
    value: Option<String>,
    units: Option<usize>,
    range: Option<Reading>,
    children: Option<String>,
    caret: Option<usize>,
    before: Option<&str>,
) -> Option<Reading> {
    let stale = |text: &str| text.is_empty() || Some(text) == before;
    let old_size = before.map(|s| s.encode_utf16().count());
    let stale_count = |n: usize| n == 0 || Some(n) == old_size;
    let fits = |n: usize| caret.is_none_or(|end| end <= n);
    let children = children.filter(|s| !stale(s));
    let range = range.filter(|r| !stale(&r.raw));

    // Preserve the original AXValue path when Chromium provides the full
    // draft. Optional range APIs may be absent, empty or one update behind.
    // Reject conflicting text or a count/caret indicating an unseen suffix.
    if let Some(raw) = value.as_deref().filter(|s| !stale(s)) {
        let size = raw.encode_utf16().count();
        if !fits(size) || children.as_deref().is_some_and(|s| s != raw) {
            return None;
        }
        if let Some(r) = &range {
            if Some(r.raw.encode_utf16().count()) != units
                || !(matches_draft(&r.raw, raw) || matches_draft(raw, &r.raw))
            {
                return None;
            }
        } else if units.is_some_and(|n| n > size || (n < size && !stale_count(n))) {
            return None;
        }
        return Some(Reading {
            raw: value.unwrap(),
            source: Source::Value,
        });
    }

    if let Some(read) = range {
        let size = read.raw.encode_utf16().count();
        if units != Some(size) || !fits(size) || children.is_some_and(|s| s != read.raw) {
            return None;
        }
        return Some(read);
    }

    if let Some(raw) = children {
        let size = raw.encode_utf16().count();
        // Some Chromium versions expose the same stale zero for count
        // and AXValue. Require an independent end caret in that case.
        if !fits(size)
            || (units != Some(size)
                && (caret != Some(size) || units.is_some_and(|n| n > size || !stale_count(n))))
        {
            return None;
        }
        return Some(Reading {
            raw,
            source: Source::Children,
        });
    }

    // No positive new content. Missing AXValue can represent an empty
    // editor only when there is a separate zero character count.
    let raw = value.or_else(|| (units == Some(0)).then(String::new))?;
    let size = raw.encode_utf16().count();
    (fits(size) && units.is_none_or(|n| n == size)).then_some(Reading {
        raw,
        source: Source::Value,
    })
}

// AXValue can include a synthetic paragraph terminator. Use the actual
// range representation for indexing only if the COMPLETE native range and
// character count agree. Never strip whitespace from an authored draft.
fn compatible_surface(raw: &str, full: &str) -> bool {
    raw == full || matches_draft(raw, full) || matches_draft(full, raw)
}

// Chromium can freeze AXValue, AXNumberOfCharacters and AXStringForRange
// together at the previous insertion. After leaving the Agent, there is no
// trusted "before" from that turn. The *whole* live subtree plus a collapsed
// end caret can still establish the current draft. Never construct a draft
// from a prefix or from the last transcript. An older surface is admissible
// only if every unit of it agrees with the start of the live subtree.
fn live_children(
    value: Option<&str>,
    units: Option<usize>,
    range: Option<&Reading>,
    children: Option<&str>,
    caret: Option<usize>,
) -> Option<Reading> {
    let text = children.filter(|s| !s.is_empty())?;
    let size = text.encode_utf16().count();
    let count = units?;
    if caret != Some(size) || size > 1_048_576 || count > size {
        return None;
    }
    let mut count_backed = count == size || count == 0;
    for old in [value, range.map(|r| r.raw.as_str())].into_iter().flatten() {
        if old.is_empty() {
            continue;
        }
        // Do not mask a same-length edit, a different suffix or a nonempty
        // range that disagrees with the static text.
        if !text.starts_with(old) && !compatible_surface(old, text) {
            return None;
        }
        count_backed |= old.encode_utf16().count() == count;
    }
    count_backed.then(|| Reading {
        raw: text.to_owned(),
        source: Source::Children,
    })
}

// For dictation only. Do not replace a newer edit with the expected transcript
// or persist a previous turn's text as the next turn's baseline.
pub(super) fn resolve_input(
    value: Option<String>,
    units: Option<usize>,
    range: Option<Reading>,
    children: Option<String>,
    caret: Option<usize>,
    before: Option<&str>,
    marker: impl FnOnce() -> Option<String>,
) -> Option<Reading> {
    let current = |s: &str| !s.is_empty() && Some(s) != before;
    if let Some(r) = &range {
        let n = r.raw.encode_utf16().count();
        if current(&r.raw)
            && units == Some(n)
            && caret.is_none_or(|c| c <= n)
            && value.as_deref().is_some_and(|v| {
                current(v)
                    && v != r.raw
                    && v.encode_utf16().count() != n
                    && compatible_surface(v, &r.raw)
            })
            && children
                .as_deref()
                .is_none_or(|s| !current(s) || compatible_surface(s, &r.raw))
        {
            return range;
        }
    }
    // In some Chromium editors one representation has a paragraph break
    // absent from the other. Preserve the count-backed bytes and caret.
    if let (Some(raw), Some(child)) = (value.as_deref(), children.as_deref()) {
        if current(raw)
            && current(child)
            && raw != child
            && compatible_surface(raw, child)
            && range
                .as_ref()
                .is_none_or(|r| !current(&r.raw) || compatible_surface(&r.raw, raw))
        {
            if let Some(n) = units.filter(|n| *n > 0 && caret == Some(*n)) {
                if raw.encode_utf16().count() == n {
                    return Some(Reading {
                        raw: raw.into(),
                        source: Source::Value,
                    });
                }
                if child.encode_utf16().count() == n {
                    return Some(Reading {
                        raw: child.into(),
                        source: Source::Children,
                    });
                }
            }
        }
    }
    if let Some(reading) = resolve(
        value.clone(),
        units,
        range.clone(),
        children.clone(),
        caret,
        before,
    ) {
        return Some(reading);
    }

    if let Some(reading) = live_children(
        value.as_deref(),
        units,
        range.as_ref(),
        children.as_deref(),
        caret,
    ) {
        return Some(reading);
    }

    // A full range owned by this editor is independent of AXValue. Only
    // consult it for conflicting/incomplete native observations. A marker
    // is not proof of a blank editor and cannot overrule a different edit.
    let full = marker()?;
    let n = full.encode_utf16().count();
    if !current(&full)
        || n > 1_048_576
        || caret.is_some_and(|end| end > n)
        || (units != Some(n) && (caret != Some(n) || units.is_some_and(|count| count > n)))
        || [
            value.as_deref(),
            children.as_deref(),
            range.as_ref().map(|r| r.raw.as_str()),
        ]
        .into_iter()
        .flatten()
        .any(|s| current(s) && !compatible_surface(s, &full))
    {
        return None;
    }
    Some(Reading {
        raw: full,
        source: Source::Marker,
    })
}

// An old empty AXValue cannot acknowledge a submit when the preceding text
// was visible only in the range or in the editor's own children.
pub(super) fn cleared(
    value: Option<&str>,
    units: Option<usize>,
    empty_children: bool,
    source: Source,
    caret: Option<usize>,
) -> bool {
    if units.is_some_and(|n| n != 0)
        || value.is_some_and(|v| !v.is_empty())
        || caret.is_some_and(|end| end != 0)
    {
        return false;
    }
    match source {
        Source::Value => value == Some(""),
        Source::Range | Source::AttributedRange => units == Some(0),
        Source::Children => empty_children && caret == Some(0),
        Source::Marker => units == Some(0) && empty_children && caret == Some(0),
    }
}

/// None is a transient unreadable value. An error means the original target
/// is no longer provable and ends verification without looking for another.
pub(super) fn verify(
    before: &str,
    desired: &str,
    mut read: impl FnMut() -> Result<Option<Reading>, ()>,
    mut wait: impl FnMut() -> bool,
) -> Result<Receipt, &'static str> {
    let mut previous = None;
    let mut changed = false;
    loop {
        let current = read().map_err(|_| "target_changed")?;
        let reason = match current.as_ref().map(|r| r.raw.as_str()) {
            None => "unreadable",
            Some(text) if text == before => "unchanged",
            Some(text) if text == desired || matches_draft(text, desired) => {
                if previous == current {
                    let kind = if text == desired {
                        "exact"
                    } else {
                        "rich_text"
                    };
                    return Ok(Receipt {
                        reading: current.unwrap(),
                        kind,
                    });
                }
                "unstable"
            }
            Some(_) => {
                changed = true;
                "different"
            }
        };
        previous = if reason == "unstable" { current } else { None };
        if !wait() {
            return Err(if changed && reason == "unchanged" {
                "different"
            } else {
                reason
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn val(raw: &str) -> Reading {
        Reading {
            raw: raw.into(),
            source: Source::Value,
        }
    }

    fn range(raw: &str, source: Source) -> Reading {
        Reading {
            raw: raw.into(),
            source,
        }
    }

    #[test]
    fn dispatch_is_once_even_without_readback_and_is_never_a_submit_receipt() {
        for (mut state, known) in [(Paste::Ready, true), (Paste::ReadyWithoutBaseline, false)] {
            assert!(state.begin());
            assert!(!state.begin());
            state.posted(known);
            assert!(!state.begin());
            assert!(state
                .submit_evidence(&val("新内容"), "新内容", false)
                .is_none());
            assert_eq!(
                state,
                if known {
                    Paste::Posted
                } else {
                    Paste::PostedWithoutBaseline
                }
            );
        }
    }

    #[test]
    fn two_consecutive_turns_use_the_full_editor_range_for_the_next_append_offset() {
        for (prior, suffix) in [
            ("橙色九号。", "再来一次。"),
            ("旧🙂", "补充"),
            ("保留换行\n", "尾巴"),
        ] {
            let n = prior.encode_utf16().count();
            let baseline = resolve_input(
                Some(format!("{prior}\n")),
                Some(n),
                Some(range(prior, Source::Range)),
                None,
                Some(n),
                None,
                || None,
            )
            .unwrap();
            assert_eq!(baseline.raw, prior);
            let next = format!("{}{suffix}", baseline.raw);
            let end = next.encode_utf16().count();
            let mut tries = 0;
            let receipt = verify(
                prior,
                &next,
                || {
                    Ok(resolve_input(
                        Some(next.clone()),
                        Some(end),
                        None,
                        Some(format!("{next}\n")),
                        Some(end),
                        Some(prior),
                        || None,
                    ))
                },
                || {
                    tries += 1;
                    tries < 2
                },
            )
            .unwrap();
            assert_eq!(receipt.reading.raw, next);
        }
    }

    #[test]
    fn switching_back_cannot_reuse_a_frozen_count_as_the_append_offset() {
        let stale = "原有草稿。 第一次追加";
        let full = format!("{stale} 第二次追加🙂");
        let n = stale.encode_utf16().count();
        assert_eq!(n, 11);
        let end = full.encode_utf16().count();
        let read = |value: &str, count, cursor, subtree: &str| {
            resolve_input(
                Some(value.into()),
                Some(count),
                Some(range(stale, Source::Range)),
                Some(subtree.into()),
                cursor,
                None,
                || None,
            )
        };
        for count in [n, end] {
            let baseline = read(stale, count, Some(end), &full).unwrap();
            assert_eq!(baseline, range(&full, Source::Children));
            let next = format!("{full} 再说一次");
            let reread = || Ok(read(stale, count, Some(next.encode_utf16().count()), &next));
            let mut attempts = 0;
            // Only a full-length, byte-identical double receipt acknowledges the paste.
            if count == n {
                let receipt = verify(&full, &next, reread, || {
                    attempts += 1;
                    attempts < 2
                })
                .unwrap();
                assert_eq!(receipt.reading.raw, next);
            }
        }
        for cursor in [None, Some(n), Some(end - 1), Some(end + 1)] {
            assert!(read(stale, n, cursor, &full).is_none());
        }
        assert!(read("用户修改", n, Some(end), &full).is_none());
        assert!(read(stale, n + 1, Some(end), &full).is_none());
        assert!(read(stale, end + 1, Some(end), &full).is_none());
        assert!(read(stale, n, Some(end), stale).is_none());
        assert!(read(stale, n, Some(end), &format!("更改{}", &full[3..])).is_none());
    }

    #[test]
    fn marker_read_needs_an_independent_length_and_no_conflicting_edit() {
        let full = "原稿🙂";
        let read = |value: &str, n, caret| {
            resolve_input(Some(value.into()), n, None, None, caret, None, || {
                Some(full.into())
            })
        };
        assert_eq!(
            read("", Some(4), Some(4)),
            Some(range(full, Source::Marker))
        );
        assert_eq!(
            read("", Some(0), Some(4)),
            Some(range(full, Source::Marker))
        );
        assert!(read("", Some(5), Some(4)).is_none());
        assert!(read("手改", Some(4), Some(4)).is_none());
        assert!(read("", Some(4), Some(6)).is_none());
        assert!(resolve_input(
            Some("手改".into()),
            Some(4),
            Some(range(full, Source::Range)),
            None,
            Some(4),
            None,
            || Some(full.into())
        )
        .is_none());
        assert!(!cleared(Some(""), None, true, Source::Marker, Some(0)));
    }

    #[test]
    fn inconsistent_editor_contents_cannot_be_accepted_by_trimming_or_prefix_matching() {
        for other in ["原稿 ", " 原稿", "原稿\n\n", "原稿后缀", "另稿"] {
            assert!(resolve_input(
                Some(other.into()),
                Some(2),
                Some(range("原稿", Source::Range)),
                None,
                Some(2),
                None,
                || Some("原稿".into())
            )
            .is_none());
        }
    }

    #[test]
    fn original_axvalue_survives_unavailable_empty_or_lagging_range() {
        let text = "旧 你好🙂";
        for (n, old) in [
            (None, None),
            (Some(0), None),
            (Some(6), Some("")),
            (Some(1), Some("旧")),
            (Some(6), Some(text)),
        ] {
            let read = resolve(
                Some(text.into()),
                n,
                old.map(|s| range(s, Source::Range)),
                None,
                Some(6),
                Some("旧"),
            );
            assert_eq!(read, Some(val(text)));
        }
        assert!(resolve(Some(text.into()), Some(7), None, None, Some(6), Some("旧")).is_none());
    }

    #[test]
    fn stale_or_missing_axvalue_can_be_verified_by_two_utf16_range_reads() {
        let before = "旧草稿";
        let desired = "旧草稿 你好🙂";
        let size = desired.encode_utf16().count();
        assert_ne!(size, desired.chars().count());
        for source in [Source::Range, Source::AttributedRange] {
            for old in [Some(""), Some(before), None] {
                let mut remaining = 2;
                let receipt = verify(
                    before,
                    desired,
                    || {
                        Ok(resolve(
                            old.map(str::to_owned),
                            Some(size),
                            Some(range(desired, source)),
                            None,
                            Some(size),
                            Some(before),
                        ))
                    },
                    || {
                        remaining -= 1;
                        remaining > 0
                    },
                )
                .unwrap();
                assert_eq!(receipt.reading, range(desired, source));
                assert_eq!(receipt.kind, "exact");
            }
        }
    }

    #[test]
    fn truncated_ranges_conflicts_and_offsets_cannot_acknowledge_a_paste() {
        for (value, units, raw, end) in [
            ("", 3, "你好", 2),
            ("", 1, "🙂", 1),
            ("", 2, "你好", 3),
            ("手改", 2, "你好", 2),
            ("", 2, "", 2),
        ] {
            assert!(resolve(
                Some(value.into()),
                Some(units),
                Some(range(raw, Source::Range)),
                None,
                Some(end),
                Some("")
            )
            .is_none());
        }
        for units in [Some(2), Some(0), None] {
            assert!(resolve(None, units, None, None, Some(2), Some("")).is_none());
        }
    }

    #[test]
    fn editor_children_need_full_text_with_count_or_an_independent_end_caret() {
        let read = |count, cursor, text: &str| {
            resolve(
                Some("".into()),
                count,
                None,
                Some(text.into()),
                cursor,
                Some(""),
            )
        };
        let full = "你好🙂";
        for (n, end) in [(Some(4), None), (Some(0), Some(4)), (None, Some(4))] {
            assert_eq!(read(n, end, full), Some(range(full, Source::Children)));
        }
        assert!(read(Some(0), Some(0), full).is_none());
        assert!(read(Some(3), Some(4), full).is_none());
        assert!(read(None, Some(4), "你好").is_none());
        assert!(read(Some(4), Some(5), full).is_none());
        assert!(read(None, None, full).is_none());
        assert!(resolve(
            Some("手改".into()),
            Some(4),
            None,
            Some(full.into()),
            Some(4),
            Some("")
        )
        .is_none());
        assert_eq!(
            resolve(
                Some("".into()),
                Some(4),
                Some(range("", Source::Range)),
                Some(full.into()),
                Some(4),
                Some("")
            ),
            Some(range(full, Source::Children))
        );
        let mut remaining = 2;
        let result = verify(
            "",
            full,
            || Ok(read(Some(4), Some(4), "错误🙂")),
            || {
                remaining -= 1;
                remaining > 0
            },
        );
        assert_eq!(result.err(), Some("different"));
    }

    #[test]
    fn transitions_between_sources_must_settle_and_confirmation_keeps_exact_bytes() {
        let mut frames = [val("你好"), range("你好", Source::Range)].into_iter();
        let mut remaining = 2;
        let result = verify(
            "",
            "你好",
            || Ok(frames.next()),
            || {
                remaining -= 1;
                remaining > 0
            },
        );
        assert_eq!(result.err(), Some("unstable"));
        let mut paste = Paste::Ready;
        assert!(paste.begin());
        assert!(!paste.begin());
        assert!(paste.submit_evidence(&val("你好"), "你好", false).is_none());
        paste = Paste::Verified(Source::Range);
        assert!(!paste.begin());
        assert_eq!(
            paste.submit_evidence(&range("你好", Source::Range), "你好", false),
            Some(Source::Range)
        );
        assert!(paste
            .submit_evidence(&range("你好\n", Source::Range), "你好", false)
            .is_none());
        assert_eq!(
            paste.submit_evidence(&val("你好"), "你好", false),
            Some(Source::Range)
        );
        assert_eq!(
            paste.submit_evidence(&range("你好", Source::Children), "你好", false),
            Some(Source::Children)
        );
        assert!(paste.submit_evidence(&val("手改"), "你好", false).is_none());
        paste = Paste::Retired;
        assert!(!paste.begin());
        assert!(paste
            .submit_evidence(&range("你好", Source::Range), "你好", true)
            .is_none());
    }

    #[test]
    fn stale_empty_value_is_not_submit_evidence_for_range_or_children() {
        for source in [Source::Range, Source::AttributedRange, Source::Children] {
            assert!(!cleared(Some(""), Some(2), false, source, Some(2)));
            assert!(!cleared(Some(""), None, false, source, None));
            assert!(!cleared(Some("手改"), Some(0), true, source, Some(0)));
            assert!(cleared(Some(""), Some(0), true, source, Some(0)));
        }
        assert!(!cleared(
            Some(""),
            Some(0),
            false,
            Source::Children,
            Some(0)
        ));
        assert!(!cleared(Some(""), Some(0), true, Source::Children, None));
        assert!(!cleared(None, Some(0), true, Source::Value, Some(0)));
        assert!(cleared(Some(""), None, false, Source::Value, None));
    }

    fn check(
        before: &str,
        expected: &str,
        samples: &[Option<&str>],
    ) -> Result<String, &'static str> {
        let mut values = samples.iter();
        let mut remaining = samples.len();
        verify(
            before,
            expected,
            || Ok(values.next().unwrap().map(val)),
            || {
                remaining -= 1;
                remaining > 0
            },
        )
        .map(|receipt| receipt.reading.raw)
    }

    #[test]
    fn delayed_and_partial_values_need_two_complete_reads() {
        let mut frames = vec![Some(""); 24];
        frames.extend([
            Some("你"),
            None,
            Some("你好"),
            Some("你"),
            Some("你好"),
            Some("你好"),
        ]);
        assert_eq!(check("", "你好", &frames).unwrap(), "你好");
        assert!(check("", "你好", &[Some("你"), Some("你好")]).is_err());
    }

    #[test]
    fn keeps_exact_raw_receipt_for_the_later_confirm() {
        let raw = "\u{feff}旧段\r\n正文\u{a0}测试🙂\n\u{200b}";
        assert_eq!(
            check("旧段\n正文", "旧段\n正文 测试🙂", &[Some(raw); 2]).unwrap(),
            raw
        );
        for unsafe_text in [
            "正文 测试🙂",
            "旧段\n正文 测试🙂 ",
            "旧段\n正文 测试🙂 测试🙂",
            "旧段\n正文 测试🙂\n\n",
            "旧段\n正\u{200b}文 测试🙂",
            "旧段\n正文  测试🙂",
        ] {
            assert_eq!(
                check("旧段\n正文", "旧段\n正文 测试🙂", &[Some(unsafe_text); 2]),
                Err("different")
            );
        }
    }

    #[test]
    fn no_ack_for_stale_values_or_user_edits() {
        assert_eq!(
            check("原文", "原文 原文", &[Some("原文"); 4]),
            Err("unchanged")
        );
        assert_eq!(check("", "你好", &[None; 2]), Err("unreadable"));
        assert_eq!(
            check("", "你好", &[Some("你好"), Some("手动编辑")]),
            Err("different")
        );
        assert_eq!(
            check("", "你好", &[Some("你好"), Some("你好\n")]),
            Err("unstable")
        );
        assert!(check("原文", "原文 原文", &[Some("原文 原文"); 2]).is_ok());
    }

    #[test]
    fn invalidated_pin_stops_before_another_editor_can_ack() {
        let mut frames = [Ok(Some(val("你好"))), Err(()), Ok(Some(val("你好")))].into_iter();
        let result = verify("", "你好", || frames.next().unwrap(), || true);
        assert_eq!(result.err(), Some("target_changed"));
        assert_eq!(frames.len(), 1);
    }
}
