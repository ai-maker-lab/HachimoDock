//! MiniMax TipTap readback. AXValue may have a paragraph terminator that
//! isn't part of the editable range. Never trim user whitespace to guess it.
//! This module contains no OS calls and can be tested with synthetic AX reads.
pub(super) const CARET: &str = "MiniMax Code 无法确认末尾光标，未继续追加";
pub(super) const CHANGED: &str = "MiniMax Code 原稿已变化，已保留原稿";
pub(super) const FOCUS: &str = "MiniMax Code 对话或输入焦点已变化，已停止追加";
pub(super) const UNCONFIRMED: &str =
    "MiniMax Code 草稿写入未确认，可能已追加部分文字，请先核对输入框，未自动重试";

pub(super) struct Reading {
    pub raw: String,
    pub value: String,
    pub units: Option<usize>,
    pub placeholder: bool,
    pub selection: Option<(isize, isize)>,
}

impl Reading {
    // MiniMax exposes its CSS-generated hint as both AXDescription and
    // AXValue, including it in AXNumberOfCharacters. Only an explicitly
    // empty TipTap paragraph can disambiguate this from identical user text.
    pub fn from_editor(
        raw: String,
        units: Option<usize>,
        selection: Option<(isize, isize)>,
        description: Option<&str>,
        empty_paragraph: bool,
        native_hint: Option<&str>,
    ) -> Self {
        let normalized = raw.replace("\r\n", "\n");
        let body = normalized.strip_suffix('\n').unwrap_or(&normalized);
        let placeholder = !body.is_empty()
            && ((empty_paragraph && description == Some(body))
                || (units == Some(0) && native_hint == Some(raw.as_str())));
        let value = if placeholder
            || (normalized == "\n" && selection != Some((raw.encode_utf16().count() as isize, 0)))
        {
            String::new()
        } else {
            // Do not pass real MiniMax text through other agents' hint filters.
            normalized
                .trim_start_matches('\u{feff}')
                .replace('\u{200b}', "")
        };
        Self {
            raw,
            units,
            selection,
            placeholder,
            value,
        }
    }

    // A pristine TipTap field sometimes lacks AXSelectedTextRange entirely.
    // A confirmed empty field has only one possible insertion point. Do not
    // infer emptiness from a trimmed AXValue, or from a missing range alone.
    fn zero_length(&self) -> bool {
        self.value.is_empty()
            && ((self.raw.is_empty() && self.units.unwrap_or(0) == 0)
                || (self.units == Some(0)
                    && (self.placeholder || matches!(self.raw.as_str(), "\n" | "\r\n"))))
    }

    pub fn caret(&self) -> Option<usize> {
        if self.selection.is_none() && self.zero_length() {
            return Some(0);
        }
        let (at, len) = self.selection?;
        (len == 0).then(|| usize::try_from(at).ok()).flatten()
    }

    // AX counts UTF-16, not bytes or scalar values. An empty editor can
    // expose a single paragraph terminator with a caret at zero.
    pub fn full_end(&self) -> usize {
        if self.placeholder
            || self.zero_length()
            || (self.value.is_empty() && matches!(self.raw.as_str(), "\n" | "\r\n"))
        {
            return 0;
        }
        self.raw.encode_utf16().count()
    }

    // The return value is the text *before* the editable end. A genuine
    // trailing line break with a caret after it remains in the draft.
    pub fn editable(&self, clamped: bool) -> Option<&str> {
        let at = self.caret()?;
        if at == self.full_end() {
            return Some(&self.value);
        }
        let body = self
            .raw
            .strip_suffix("\r\n")
            .or_else(|| self.raw.strip_suffix('\n'))?;
        if body.encode_utf16().count() != at || (self.units != Some(at) && !clamped) {
            return None;
        }
        self.value.strip_suffix('\n')
    }
}

fn canonical(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\u{a0}', " ")
}

// Check the entire prior draft and the entire new suffix. Allow at most
// ONE extra terminal LF on the AX side. Do not loosen prefix checks.
pub(super) fn matches_receipt(read: &str, expected: &str) -> bool {
    let actual = canonical(read);
    let expected = canonical(expected);
    actual == expected || actual.strip_suffix('\n') == Some(expected.as_str())
}

pub(super) fn chunk(text: &str) -> (&str, &str) {
    let mut units = 0;
    let i = text
        .char_indices()
        .find_map(|(i, c)| {
            units += c.len_utf16();
            (units > 20).then_some(i)
        })
        .unwrap_or(text.len());
    text.split_at(i)
}

// A failed key post or a late readback must never go back through the
// append loop. Only reads can be retried. All errors after the first
// attempted post require manual review, including a cancelled later chunk.
pub(super) fn append(
    base: &str,
    transcript: &str,
    mut read: impl FnMut(bool) -> Result<Reading, String>,
    mut move_end: impl FnMut(&Reading, bool) -> Result<(), String>,
    mut post: impl FnMut(&str) -> Result<(), String>,
    mut pause: impl FnMut(),
) -> Result<String, String> {
    let text = transcript.trim();
    if text.is_empty() || text.chars().any(char::is_control) {
        return Err("MiniMax Code 无法安全追加本次语音，已保留草稿".into());
    }
    let mut first = read(false)?;
    if first.value != base {
        return Err(CHANGED.into());
    }
    // Allow Chromium to publish a delayed selection without moving the caret.
    for _ in 0..3 {
        if first.selection.is_some() || first.caret().is_some() {
            break;
        }
        pause();
        let next = read(false)?;
        if next.raw != first.raw || next.value != base {
            return Err(CHANGED.into());
        }
        first = next;
    }
    if first.selection.is_some_and(|(_, len)| len != 0) {
        return Err(CARET.into());
    }
    let mut clamped = false;
    // AX can report success for a range change that TipTap never applied.
    // Fall back once to the editor's own MoveToEndOfDocument action. Neither
    // positioning request types text, and both require fresh end evidence.
    for native in [false, true] {
        if first.editable(clamped).is_some() {
            break;
        }
        if !native && first.selection.is_none() {
            continue;
        }
        match move_end(&first, native) {
            Err(e) if !native && e == CARET => continue,
            result => result?,
        }
        let mut previous = None;
        for _ in 0..if native { 8 } else { 4 } {
            pause();
            let next = read(false)?;
            if next.raw != first.raw || next.value != base {
                return Err(CHANGED.into());
            }
            if next.selection.is_some_and(|(_, len)| len != 0) {
                return Err(CARET.into());
            }
            clamped = previous.is_some() && previous == next.caret();
            previous = next.caret();
            first = next;
            if first.editable(clamped).is_some() {
                break;
            }
        }
    }
    let body = first.editable(clamped).ok_or(CARET)?;
    let mut expected = body.to_owned();
    let separator = if body.is_empty() || body.ends_with(char::is_whitespace) {
        ""
    } else {
        " "
    };
    let suffix = format!("{separator}{text}");
    let mut remaining = suffix.as_str();
    let mut last = first;
    let mut posted = false;
    let result = (|| {
        while !remaining.is_empty() {
            let (part, rest) = chunk(remaining);
            let before = read(true)?;
            if before.raw != last.raw
                || before.value != last.value
                || before.placeholder != last.placeholder
            {
                return Err(CHANGED.into());
            }
            if before.caret().is_none() || before.caret() != last.caret() {
                return Err(CARET.into());
            }
            posted = true;
            post(part)?;
            expected.push_str(part);
            // An AX tree may publish the new text before the selection.
            // Only wait for an end caret if another chunk still needs it.
            let mut matched = false;
            for attempt in 0..=30 {
                if attempt > 0 {
                    pause();
                }
                let after = read(false)?;
                if after.placeholder || !matches_receipt(&after.value, &expected) {
                    continue;
                }
                if !rest.is_empty()
                    && !after
                        .editable(true)
                        .is_some_and(|body| canonical(body) == canonical(&expected))
                {
                    continue;
                }
                last = after;
                matched = true;
                break;
            }
            if !matched {
                return Err(UNCONFIRMED.into());
            }
            remaining = rest;
        }
        Ok(last.value)
    })();
    if posted {
        result.map_err(|_| UNCONFIRMED.to_owned())
    } else {
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn read(raw: &str, units: usize, offset: isize) -> Reading {
        Reading {
            raw: raw.to_owned(),
            value: if raw == "\n" && offset == 0 {
                String::new()
            } else {
                raw.replace("\r\n", "\n")
            },
            units: Some(units),
            placeholder: false,
            selection: Some((offset, 0)),
        }
    }

    fn run(
        base: &str,
        text: &str,
        frames: Vec<Reading>,
    ) -> (Result<String, String>, Vec<String>, Vec<usize>) {
        let mut reads = VecDeque::from(frames);
        let mut keys = Vec::new();
        let mut moves = Vec::new();
        let result = append(
            base,
            text,
            |_| reads.pop_front().ok_or_else(|| FOCUS.into()),
            |frame, native| {
                moves.push(if native { usize::MAX } else { frame.full_end() });
                Ok(())
            },
            |part| {
                keys.push(part.to_owned());
                Ok(())
            },
            || {},
        );
        (result, keys, moves)
    }

    #[test]
    fn minimax_counted_hint_is_not_a_thirteen_unit_draft() {
        let hint = "ABCDEFGHIJKL";
        let blank = || {
            Reading::from_editor(
                format!("{hint}\n"),
                Some(13),
                Some((0, 0)),
                Some(hint),
                true,
                None,
            )
        };
        assert!(blank().placeholder);
        let (r, keys, moves) = run("", "第一句", vec![blank(), blank(), read("第一句\n", 4, 3)]);
        assert_eq!(r.unwrap(), "第一句\n");
        assert_eq!(keys, ["第一句"]);
        assert!(moves.is_empty());
        let f = || read("第一句\n", 4, 3);
        let (r, keys, _) = run(
            "第一句\n",
            "第二句",
            vec![f(), f(), f(), f(), read("第一句 第二句\n", 8, 7)],
        );
        assert_eq!(r.unwrap(), "第一句 第二句\n");
        assert_eq!(keys, [" 第二句"]);
    }

    #[test]
    fn hint_text_without_both_empty_marker_and_description_is_preserved() {
        for (s, desc, empty) in [
            ("ABC\n", "ABC", false),
            ("ABC\n", "AB", true),
            ("ABC \n", "ABC", true),
            ("ABC\n\n", "ABC", true),
            ("ABC\n有字", "ABC", true),
        ] {
            let f = Reading::from_editor(
                s.into(),
                Some(s.encode_utf16().count()),
                Some((0, 0)),
                Some(desc),
                empty,
                None,
            );
            assert!(!f.placeholder);
            assert_eq!(f.value, s);
        }
        let blank = Reading::from_editor(
            "ABC\n".into(),
            Some(4),
            Some((0, 0)),
            Some("ABC"),
            true,
            None,
        );
        let typed = Reading::from_editor(
            "ABC\n".into(),
            Some(4),
            Some((3, 0)),
            Some("ABC"),
            false,
            None,
        );
        let (r, keys, _) = run("", "追加", vec![blank, typed]);
        assert_eq!(r.unwrap_err(), CHANGED);
        assert!(keys.is_empty());
    }

    #[test]
    fn consecutive_recordings_preserve_prior_text_with_a_structural_lf() {
        let (first, keys, _) = run(
            "",
            "第一句。",
            vec![read("\n", 1, 0), read("\n", 1, 0), read("第一句。\n", 4, 4)],
        );
        assert_eq!(keys, ["第一句。"]);
        let base = first.unwrap();
        let (second, keys, moves) = run(
            &base,
            "第二句。",
            vec![
                read(&base, 4, 4),
                read(&base, 4, 4),
                read("第一句。 第二句。\n", 9, 9),
            ],
        );
        assert_eq!(keys, [" 第二句。"]);
        assert!(moves.is_empty());
        let base = second.unwrap();
        let (third, keys, _) = run(
            &base,
            "第三句。",
            vec![
                read(&base, 9, 9),
                read(&base, 9, 9),
                read("第一句。 第二句。 第三句。\n", 14, 14),
            ],
        );
        assert_eq!(keys, [" 第三句。"]);
        assert_eq!(third.unwrap(), "第一句。 第二句。 第三句。\n");
    }

    #[test]
    fn full_range_request_can_clamp_only_after_stable_paragraph_end() {
        let f = || read("🙂甲\r\n", 5, 3);
        let mut lag = f();
        lag.selection = None;
        let (r, keys, moves) = run(
            "🙂甲\n",
            "乙",
            vec![f(), lag, f(), f(), f(), read("🙂甲 乙\r\n", 7, 5)],
        );
        assert_eq!(moves, [5]);
        assert_eq!(keys, [" 乙"]);
        assert!(r.is_ok());
    }

    #[test]
    fn real_newlines_spaces_and_blank_paragraphs_are_not_trimmed() {
        for base in ["🙂\n", "甲\n\n", "\n\n", " ", "甲\u{a0}"] {
            let n = base.encode_utf16().count();
            let f = || read(base, n, n as isize);
            let expected = format!("{base}乙");
            let (r, keys, moves) = run(
                base,
                "乙",
                vec![f(), f(), read(&expected, n + 1, n as isize + 1)],
            );
            assert!(moves.is_empty());
            assert_eq!(keys, ["乙"]);
            assert_eq!(r.unwrap(), expected);
        }
    }

    #[test]
    fn stale_position_and_real_selection_never_type_in_the_middle() {
        let mut held = read("甲乙", 2, 1);
        held.selection = Some((0, 2));
        let (r, keys, moves) = run("甲乙", "后", vec![held]);
        assert_eq!(r.unwrap_err(), CARET);
        assert!(keys.is_empty() && moves.is_empty());
        for offset in [0, 1] {
            let (r, keys, _) = run(
                "甲乙",
                "后",
                (0..13).map(|_| read("甲乙", 2, offset)).collect(),
            );
            assert_eq!(r.unwrap_err(), CARET);
            assert!(keys.is_empty());
        }
        let (r, keys, _) = run("甲乙", "后", vec![read("甲乙", 2, 2), read("甲乙", 2, 1)]);
        assert_eq!(r.unwrap_err(), CARET);
        assert!(keys.is_empty());
    }

    #[test]
    fn unavailable_range_can_recover_without_setting_a_selection() {
        let missing = || {
            let mut frame = read("甲", 1, 1);
            frame.selection = None;
            frame
        };
        let (r, keys, moves) = run(
            "甲",
            "乙",
            vec![
                missing(),
                missing(),
                read("甲", 1, 1),
                read("甲", 1, 1),
                read("甲 乙", 3, 3),
            ],
        );
        assert_eq!(r.unwrap(), "甲 乙");
        assert_eq!(keys, [" 乙"]);
        assert!(moves.is_empty());
        let (r, keys, moves) = run("甲", "乙", (0..13).map(|_| missing()).collect());
        assert_eq!(r.unwrap_err(), CARET);
        assert!(keys.is_empty());
        assert_eq!(moves, [usize::MAX]);
    }

    #[test]
    fn empty_editor_without_range_has_a_unique_insertion_point() {
        for raw in ["", "\n", "空白提示"] {
            let f = || Reading {
                raw: raw.into(),
                value: String::new(),
                units: Some(0),
                selection: None,
                placeholder: raw == "空白提示",
            };
            let (r, keys, moves) = run("", "首句", vec![f(), f(), read("首句", 2, 2)]);
            assert_eq!(r.unwrap(), "首句");
            assert_eq!(keys, ["首句"]);
            assert!(moves.is_empty());
            let mut changed = f();
            changed.selection = Some((0, 1));
            let (_, keys, _) = run("", "首句", vec![f(), changed]);
            assert!(keys.is_empty());
            let mut not_empty = f();
            not_empty.units = Some(3);
            assert_eq!(not_empty.caret(), None);
        }
    }

    #[test]
    fn stale_ax_setter_can_recover_via_native_end_without_replacing_text() {
        let mut frames: Vec<_> = (0..5).map(|_| read("原🙂", 3, 1)).collect();
        frames.extend([
            read("原🙂", 3, 3),
            read("原🙂", 3, 3),
            read("原🙂 追加", 6, 6),
        ]);
        let (r, keys, moves) = run("原🙂", "追加", frames);
        assert_eq!(r.unwrap(), "原🙂 追加");
        assert_eq!(keys, [" 追加"]);
        assert_eq!(moves, [3, usize::MAX]);
    }

    #[test]
    fn missing_nonempty_caret_requires_positive_receipt_after_reposition() {
        let missing = || Reading {
            selection: None,
            ..read("原文", 2, 2)
        };
        let mut frames: Vec<_> = (0..4).map(|_| missing()).collect();
        frames.extend([
            read("原文", 2, 2),
            read("原文", 2, 2),
            read("原文 乙", 4, 4),
        ]);
        let (r, keys, moves) = run("原文", "乙", frames);
        assert_eq!(r.unwrap(), "原文 乙");
        assert_eq!(keys, [" 乙"]);
        assert_eq!(moves, [usize::MAX]);
        let (r, keys, moves) = run("原文", "乙", vec![missing(), read("已修改", 3, 3)]);
        assert_eq!(r.unwrap_err(), CHANGED);
        assert!(moves.is_empty() && keys.is_empty());
    }

    #[test]
    fn manual_edit_or_changed_conversation_stops_without_writing() {
        for frames in [
            vec![read("手动", 2, 2)],
            vec![read("原文", 2, 2), read("手动", 2, 2)],
            vec![read("原文", 2, 2)],
        ] {
            let (r, keys, _) = run("原文", "后", frames);
            assert!(matches!(r.unwrap_err().as_str(), CHANGED | FOCUS));
            assert!(keys.is_empty());
        }
    }

    #[test]
    fn next_chunk_uses_real_nbsp_and_lf_receipt_and_waits_for_the_caret() {
        let text = "甲".repeat(18);
        let first = format!("原\u{a0}{text}\n");
        let expected = format!("原\u{a0}{text}🙂尾\n");
        let (r, keys, _) = run(
            "原",
            &format!("{text}🙂尾"),
            vec![
                read("原", 1, 1),
                read("原", 1, 1),
                read("原", 1, 1),
                read(&first, 20, 1),
                read(&first, 20, 20),
                read(&first, 20, 20),
                read(&expected, 23, 23),
            ],
        );
        assert_eq!(keys, [format!(" {text}"), "🙂尾".to_owned()]);
        assert_eq!(r.unwrap(), expected);
    }

    #[test]
    fn post_is_never_replayed_when_receipt_is_late_edited_or_focus_is_lost() {
        let first = "甲".repeat(20);
        let all = format!("{first}乙");
        for mut frames in [
            vec![],
            (0..31).map(|_| read("", 0, 0)).collect(),
            vec![read(&first, 20, 20), read("用户改动", 4, 4)],
            vec![read(&first, 20, 20), read(&first, 20, 4)],
        ] {
            let mut reads = vec![read("", 0, 0), read("", 0, 0)];
            reads.append(&mut frames);
            let (r, keys, _) = run("", &all, reads);
            assert_eq!(r.unwrap_err(), UNCONFIRMED);
            assert_eq!(keys, [first.as_str()]);
        }
    }
}
