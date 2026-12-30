//! Read-only AX adapters for the one pinned Antigravity message editor.
//! Never inspect the surrounding web area, select text, or use the clipboard.
use super::{
    antigravity_readback::{self, Reading, Source},
    c_void, composer_dom_metadata, composer_metadata, current_composer_selection, element_role,
    kAXErrorSuccess, kAXValueTypeCFRange, AXAttribute, AXUIElement, AXUIElementAttributes,
    AXValueCreate, CFBoolean, CFNumber, CFRange, CFString, CFType, TCFType,
};
use accessibility_sys::{
    kAXAttributedStringForRangeParameterizedAttribute, kAXStringForRangeParameterizedAttribute,
    AXUIElementCopyParameterizedAttributeValue,
};
use core_foundation::attributed_string::{CFAttributedString, CFAttributedStringGetString};

fn units(editor: &AXUIElement) -> Option<usize> {
    let value: CFType = editor
        .attribute(&AXAttribute::new(&CFString::new("AXNumberOfCharacters")))
        .ok()?;
    usize::try_from(value.downcast::<CFNumber>()?.to_i64()?).ok()
}

fn caret(editor: &AXUIElement) -> Option<usize> {
    let (offset, length) = current_composer_selection(editor)?;
    if length != 0 {
        return None;
    }
    usize::try_from(offset).ok()
}

fn hidden(node: &AXUIElement) -> bool {
    node.attribute(&AXAttribute::new(&CFString::new("AXHidden")))
        .ok()
        .and_then(|v: CFType| v.downcast::<CFBoolean>())
        .is_some_and(bool::from)
}

// Query the range of this AXTextArea itself. Do not search its parent
// web area or read the selected text / clipboard to fill missing bytes.
fn marker_text(editor: &AXUIElement) -> Option<String> {
    let parameter = |name: &str, arg: &CFType| {
        let name = CFString::new(name);
        let mut result = std::ptr::null();
        let status = unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                editor.as_concrete_TypeRef(),
                name.as_concrete_TypeRef(),
                arg.as_CFTypeRef(),
                &mut result,
            )
        };
        if status != kAXErrorSuccess || result.is_null() {
            return None;
        }
        Some(unsafe { CFType::wrap_under_create_rule(result) })
    };
    let range = parameter("AXTextMarkerRangeForUIElement", &editor.as_CFType())?;
    let raw = parameter("AXStringForTextMarkerRange", &range)?
        .downcast::<CFString>()?
        .to_string();
    (!raw.is_empty() && raw.len() <= 1_048_576).then_some(raw)
}

fn raw_text(editor: &AXUIElement) -> Option<String> {
    let value = editor.value().ok()?;
    if let Some(text) = value.downcast::<CFString>() {
        return Some(text.to_string());
    }
    let text = value.downcast::<CFAttributedString>()?;
    let plain = unsafe { CFAttributedStringGetString(text.as_concrete_TypeRef()) };
    if plain.is_null() {
        return None;
    }
    Some(unsafe { CFString::wrap_under_get_rule(plain) }.to_string())
}

fn full_range(editor: &AXUIElement, count: usize) -> Option<Reading> {
    // Never query just the expected length: that would accept an expected
    // prefix while dropping a user's suffix. AX indices count UTF-16 units.
    if !(1..=1_048_576).contains(&count) {
        return None;
    }
    let range = CFRange::init(0, isize::try_from(count).ok()?);
    let ptr = unsafe {
        AXValueCreate(
            kAXValueTypeCFRange,
            &range as *const CFRange as *const c_void,
        )
    };
    if ptr.is_null() {
        return None;
    }
    let parameter = unsafe { CFType::wrap_under_create_rule(ptr as _) };
    let mut incomplete = None;
    for (name, source) in [
        (kAXStringForRangeParameterizedAttribute, Source::Range),
        (
            kAXAttributedStringForRangeParameterizedAttribute,
            Source::AttributedRange,
        ),
    ] {
        let name = CFString::new(name);
        let mut result = std::ptr::null();
        let status = unsafe {
            AXUIElementCopyParameterizedAttributeValue(
                editor.as_concrete_TypeRef(),
                name.as_concrete_TypeRef(),
                parameter.as_CFTypeRef(),
                &mut result,
            )
        };
        if status != kAXErrorSuccess || result.is_null() {
            continue;
        }
        let value = unsafe { CFType::wrap_under_create_rule(result) };
        let raw = if source == Source::Range {
            let Some(text) = value.downcast::<CFString>() else {
                continue;
            };
            text.to_string()
        } else {
            let Some(text) = value.downcast::<CFAttributedString>() else {
                continue;
            };
            let string = unsafe { CFAttributedStringGetString(text.as_concrete_TypeRef()) };
            if string.is_null() {
                continue;
            }
            unsafe { CFString::wrap_under_get_rule(string) }.to_string()
        };
        let read = Reading { raw, source };
        if read.raw.encode_utf16().count() == count {
            return Some(read);
        }
        // Still try the attributed variant when Chromium returns an empty
        // or short plain string. An incomplete response alone proves nothing.
        incomplete = Some(read);
    }
    incomplete
}

// Read every sibling in document order, including separate inline groups
// Chromium creates for repeated pastes. Never guess a paragraph separator,
// follow an external reference, accept a partial walk or read placeholder text.
fn text_children(editor: &AXUIElement) -> Option<String> {
    fn collect(
        parent: &AXUIElement,
        depth: usize,
        seen: &mut Vec<AXUIElement>,
        text: &mut String,
    ) -> Option<()> {
        if depth >= 8 {
            return None;
        }
        let children = parent.children().ok()?;
        if children.len() > 64 || (depth != 0 && children.is_empty()) {
            return None;
        }
        for node in children.iter().map(|item| item.clone()) {
            if seen.len() >= 96
                || seen.contains(&node)
                || node.parent().ok().as_ref() != Some(parent)
                || hidden(&node)
                || composer_dom_metadata(&node)
                    .iter()
                    .any(|s| s.to_ascii_lowercase().contains("placeholder"))
            {
                return None;
            }
            seen.push(node.clone());
            match element_role(&node).as_str() {
                "AXGroup" => collect(&node, depth + 1, seen, text)?,
                "AXParagraph" if children.len() == 1 => collect(&node, depth + 1, seen, text)?,
                "AXStaticText" => {
                    let part = raw_text(&node)?;
                    if part.is_empty() || text.len().saturating_add(part.len()) > 1_048_576 {
                        return None;
                    }
                    text.push_str(&part);
                }
                _ => return None,
            }
        }
        Some(())
    }
    let mut text = String::new();
    collect(editor, 0, &mut vec![editor.clone()], &mut text)?;
    if !text.is_empty() && composer_metadata(editor).iter().any(|hint| hint == &text) {
        return None;
    }
    Some(text)
}

fn report_snapshot(
    ok: bool,
    count: Option<usize>,
    value: Option<usize>,
    range: Option<usize>,
    children: Option<usize>,
    cursor: Option<usize>,
    marker: Option<usize>,
    changed: bool,
) {
    // Diagnostics contain only lengths, never AX text, URLs or conversation IDs.
    use std::time::{Duration, Instant};
    thread_local! { static LAST: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; }
    if LAST.with(|last| {
        if last
            .get()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(700))
        {
            return true;
        }
        last.set(Some(Instant::now()));
        false
    }) {
        return;
    }
    crate::realtime_chat_log::record(
        "",
        "voice_write_timing",
        serde_json::json!({
            "stage":"antigravity_editor_snapshot", "ok":ok, "count":count, "valueUnits":value,
            "rangeUnits":range, "childUnits":children,"caret":cursor,"markerUnits":marker,"countChanged":changed,
        }),
    );
}

pub(super) fn read(editor: &AXUIElement, before: Option<&str>) -> Option<Reading> {
    let count = units(editor);
    let value = raw_text(editor);
    let range = count.and_then(|n| full_range(editor, n));
    let cursor = caret(editor);
    // Even a range matching AXNumberOfCharacters may have frozen with
    // that count. Inspect the same editor before choosing an append offset.
    let children = text_children(editor);
    let size = |s: &str| s.encode_utf16().count();
    let lengths = (
        value.as_deref().map(size),
        range.as_ref().map(|r| size(&r.raw)),
        children.as_deref().map(size),
    );
    let mut marker_units = None;
    let result =
        antigravity_readback::resolve_input(value, count, range, children, cursor, before, || {
            let text = marker_text(editor)?;
            marker_units = Some(size(&text));
            Some(text)
        });
    let from_children = result
        .as_ref()
        .is_some_and(|r| r.source == Source::Children);
    let changed = units(editor) != count || (from_children && caret(editor) != cursor);
    if changed || result.is_none() || (from_children && lengths.2 != count) {
        report_snapshot(
            !changed && result.is_some(),
            count,
            lengths.0,
            lengths.1,
            lengths.2,
            cursor,
            marker_units,
            changed,
        );
    }
    if changed {
        None
    } else {
        result
    }
}

pub(super) fn draft(editor: &AXUIElement, before: Option<&str>) -> Result<String, String> {
    // Chromium can update count, content and selection in separate AX turns.
    // Never retry a paste or retrieve a different editor on a transient miss.
    for attempt in 0..3 {
        if let Some(r) = read(editor, before) {
            return Ok(r.raw);
        }
        if attempt < 2 {
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
    Err("无法核实 Antigravity 输入框全文，未继续操作。".to_owned())
}

pub(super) fn cleared(editor: &AXUIElement, source: Source) -> bool {
    let count = units(editor);
    if count.is_some_and(|n| n != 0) {
        return false;
    }
    let value = raw_text(editor);
    let children = text_children(editor);
    if children.as_ref().is_some_and(|s| !s.is_empty()) {
        return false;
    }
    let cursor = match current_composer_selection(editor) {
        Some((0, 0)) => Some(0),
        Some(_) => return false,
        None => None,
    };
    units(editor) == count
        && antigravity_readback::cleared(
            value.as_deref(),
            count,
            children.as_deref() == Some(""),
            source,
            cursor,
        )
}
