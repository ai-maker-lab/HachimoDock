//! Bind only the native Chat prompt in Orca's main Electron renderer.
//! A terminal, search field or embedded web page must never receive dictation.
use super::*;

pub(super) const DRAFT_ONLY: &str = "Orca 只支持向当前 Chat 追加语音草稿，请在 Orca 内确认发送。";
const TARGET: &str = "请打开 Orca 的 Chat 对话并将焦点放在消息输入框。";
const CHANGED: &str = "Orca 对话、窗口或焦点已变化，已停止追加。";
const USED: &str = "Orca 本次语音已处理，未重复写入。";

pub(super) struct Binding {
    page: AXUIElement,
    title: String,
}

fn main_document(raw: &str) -> bool {
    // Orca 1.4.290 loads this exact file. Reject the mobile web app, popout,
    // plugin and preview documents even when an editor looks identical.
    raw.starts_with("file:///")
        && !raw.contains(['\\', '?', '#'])
        && !raw.chars().any(char::is_control)
        && !raw.split('/').any(|part| matches!(part, "." | ".."))
        && !raw.to_ascii_lowercase().contains("%2e")
        && raw.ends_with("/Orca.app/Contents/Resources/app.asar/out/renderer/index.html")
}

fn document(editor: &AXUIElement) -> Option<AXUIElement> {
    let page = composer_page::owner(editor)?;
    if composer_page::owner(&page).is_some()
        || !composer_page::web_url(&page).is_some_and(|raw| main_document(&raw))
    {
        return None;
    }
    Some(page)
}

fn chat_label(value: &str) -> bool {
    matches!(
        value.trim(),
        "Ask anything, @ to mention files, / for commands"
            | "随心输入，@ 引用文件，/ 使用命令"
            | "隨心輸入，@ 引用檔案，/ 使用命令"
    )
}

// Only control metadata can identify the editor, never AXValue or draft text.
fn is_chat(role: &str, dom: &[String], labels: &[String], in_composer: bool) -> bool {
    let has = |token: &str| dom.iter().flat_map(|s| s.split_whitespace()).any(|s| s == token);
    role == "AXTextArea"
        && in_composer
        && !has("xterm-helper-textarea")
        && has("tiptap")
        && has("ProseMirror")
        && labels.iter().any(|s| chat_label(s))
}

fn chat_page(editor: &AXUIElement, window: &CodexWindow) -> Option<AXUIElement> {
    if element_role(editor) != "AXTextArea"
        || !element_is_enabled(editor)
        || !is_composer_element(editor)
        || !composer_is_visible(editor, window)
        || ax_element_attribute(editor, "AXWindow").as_ref() != Some(&window.window)
    {
        return None;
    }
    let in_composer = composer_page::container(editor, "group/suggestion").is_some()
        || composer_page::container(editor, "group/composer").is_some();
    if !is_chat(
        "AXTextArea",
        &composer_dom_metadata(editor),
        &composer_metadata(editor),
        in_composer,
    ) {
        return None;
    }
    document(editor)
}

fn focused(window: &CodexWindow) -> Option<AXUIElement> {
    ax_element_attribute(&window.app, "AXFocusedUIElement")
}

fn current_window(window: &CodexWindow) -> bool {
    ax_element_attribute(&AXUIElement::system_wide(), "AXFocusedApplication").as_ref() == Some(&window.app)
        && ax_element_attribute(&window.app, "AXFocusedWindow").as_ref() == Some(&window.window)
        && !task_window_is_blocked(&window.window)
}

fn resolve(window: &CodexWindow) -> Result<AXUIElement, String> {
    let focus = focused(window).ok_or(TARGET)?;
    if chat_page(&focus, window).is_some() {
        return Ok(focus);
    }
    // An unrelated focused editor (including terminal, search, browser or
    // Monaco) always vetoes fallback. A neutral main document may focus its
    // sole Chat if no terminal pane is present.
    if !matches!(
        element_role(&focus).as_str(),
        "AXWindow" | "AXWebArea" | "AXGroup"
    ) || (focus != window.window
        && document(&focus).is_none()
        && !composer_page::web_url(&focus).is_some_and(|raw| main_document(&raw)))
    {
        return Err(TARGET.into());
    }
    let mut candidates = walk_elements(&window.window, |editor| {
        element_role(editor) == "AXTextArea"
            && (composer_page::has_class(editor, "xterm-helper-textarea")
                || chat_page(editor, window).is_some())
    });
    if candidates.len() != 1
        || focused(window).as_ref() != Some(&focus)
        || chat_page(&candidates[0], window).is_none()
    {
        return Err(TARGET.into());
    }
    Ok(candidates.remove(0))
}

pub(super) fn locate(window: &CodexWindow) -> Result<(AXUIElement, String), String> {
    Ok((resolve(window)?, String::new()))
}

fn tiptap_error(error: String) -> String {
    error.replace("MiniMax Code", "Orca")
}

pub(super) fn begin(current: &dyn Fn() -> bool) -> Result<MacosComposerState, String> {
    if !current() {
        return Err(CHANGED.into());
    }
    let window = primary_or_launch_agent_window(MacosAgent::Orca, current)?;
    if !current() {
        return Err(CHANGED.into());
    }
    focus_window(&window)?;
    let deadline = Instant::now() + COMPOSER_STABILITY_TIMEOUT;
    let mut primed = false;
    let mut original_control = None;
    let editor = loop {
        if !current() {
            return Err(CHANGED.into());
        }
        if current_window(&window) {
            // A transiently unreadable xterm must not become a Chat after a
            // retry. Once a text control has focus it is the only candidate.
            let focus = focused(&window);
            if original_control.is_some() && focus != original_control {
                return Err(CHANGED.into());
            }
            if original_control.is_none() {
                original_control = focus.filter(|editor| {
                    matches!(
                        element_role(editor).as_str(),
                        "AXTextArea" | "AXTextField" | "AXSearchField"
                    )
                });
            }
            if let Ok(found) = resolve(&window) {
                if original_control.as_ref().is_some_and(|control| control != &found) {
                    return Err(CHANGED.into());
                }
                break found;
            }
            if !primed {
                primed = true;
                let _ = enable_agent_accessibility(&window.app);
            }
        }
        if Instant::now() >= deadline {
            return Err(TARGET.into());
        }
        thread::sleep(COMPOSER_STABILITY_DELAY);
    };
    let page = chat_page(&editor, &window).ok_or(CHANGED)?;
    if focused(&window).as_ref() != Some(&editor) {
        if !current() || !current_window(&window) || resolve(&window)? != editor {
            return Err(CHANGED.into());
        }
        editor
            .set_attribute(&AXAttribute::focused(), CFBoolean::true_value())
            .map_err(|_| TARGET.to_owned())?;
    }
    let title = cf_string(window.window.title()).ok_or(CHANGED)?;
    thread::sleep(COMPOSER_STABILITY_DELAY);
    if !current()
        || !current_window(&window)
        || focused(&window).as_ref() != Some(&editor)
        || chat_page(&editor, &window).as_ref() != Some(&page)
    {
        return Err(CHANGED.into());
    }
    let binding = Binding { page, title };
    let value = minimax_read(&editor).map_err(tiptap_error)?.value;
    let draft = crate::voice_draft::VoiceDraft::new(value.clone());
    Ok(MacosComposerState {
        current_task: false,
        orca: Some(binding),
        last_written_value: None,
        antigravity_paste: antigravity_readback::Paste::Ready,
        agent: MacosAgent::Orca,
        session_id: String::new(),
        session_title: String::new(),
        draft,
        current_visible_target: Some(ComposerTarget {
            agent: MacosAgent::Orca,
            app: window.app,
            window: window.window,
            composer: editor,
            value,
        }),
        task_identity: None,
        confirmation_identity: None,
        native_voice_text: String::new(),
    })
}

pub(super) fn update(
    state: &mut MacosComposerState,
    text: &str,
    current: &dyn Fn() -> bool,
) -> Result<String, String> {
    // Spend this recording before the first native operation. An uncertain
    // delivery must never fall through to a generic paste or replay.
    let binding = state.orca.take().ok_or(USED)?;
    let target = state.current_visible_target.as_ref().ok_or(CHANGED)?;
    let window = CodexWindow {
        app: target.app.clone(),
        window: target.window.clone(),
    };
    let actual = append_tiptap_voice(
        target,
        text,
        current,
        || {
            chat_page(&target.composer, &window).as_ref() == Some(&binding.page)
                && current_window(&window)
                && focused(&window).as_ref() == Some(&target.composer)
                && current()
        },
        || cf_string(target.window.title()).as_deref() == Some(binding.title.as_str()),
    )
    .map_err(tiptap_error)?;
    state.last_written_value = Some(actual.clone());
    state.draft.last = actual.clone();
    Ok(actual)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[test]
    fn orca_only_trusts_the_packaged_main_renderer() {
        let agent = MacosAgent::Orca;
        assert_eq!(agent_bundle_identifiers(agent), &["com.stablyai.orca"]);
        assert_eq!(agent_application_names(agent), &["Orca"]);
        let main = "file:///Applications/Orca.app/Contents/Resources/app.asar/out/renderer/index.html";
        assert!(main_document(main));
        for other in [
            main.replace("file:///", "https://example.org/"),
            main.replace("Orca.app", "Browser.app"),
            main.replace("index.html", "popout.html"),
            main.replace("index.html", "web-index.html"),
            main.replace("Applications", "temp/%2e%2e/Applications"),
            format!("{main}?preview"),
            format!("{main}#settings"),
        ] {
            assert!(!main_document(&other));
        }
    }

    #[test]
    fn orca_chat_editor_is_distinct_from_search_bot_and_terminal_fields() {
        let classes = [
            "tiptap".to_owned(),
            "ProseMirror text-chat-foreground-strong".into(),
        ];
        for prompt in [
            "Ask anything, @ to mention files, / for commands",
            "随心输入，@ 引用文件，/ 使用命令",
            "隨心輸入，@ 引用檔案，/ 使用命令",
        ] {
            let label = [prompt.to_owned()];
            assert!(is_chat("AXTextArea", &classes, &label, true));
            assert!(!is_chat("AXTextArea", &classes, &label, false));
            assert!(!is_chat("AXTextField", &classes, &label, true));
            assert!(!is_chat("AXSearchField", &classes, &label, true));
            assert!(!is_chat("AXTextArea", &["ProseMirror".into()], &label, true));
            assert!(!is_chat(
                "AXTextArea",
                &["tiptap ProseMirror xterm-helper-textarea".into()],
                &label,
                true
            ));
        }
        for other in [
            "Search",
            "搜索",
            "Ask anything, @ to mention bots or files, / for commands",
            "No live terminal",
            "Input is held by another device.",
        ] {
            assert!(!is_chat("AXTextArea", &classes, &[other.to_owned()], true));
        }
    }

    #[test]
    fn orca_chat_rejects_changed_or_selected_draft_before_writing() {
        for (value, selection) in [("草稿已改", (4, 0)), ("草稿", (0, 2))] {
            let result = minimax_append::append(
                "草稿",
                "测试",
                |_| {
                    Ok(minimax_append::Reading::from_editor(
                        value.into(),
                        Some(value.encode_utf16().count()),
                        Some(selection),
                        None,
                        false,
                        None,
                    ))
                },
                |_, _| panic!("must not reposition"),
                |_| panic!("must not type"),
                || {},
            )
            .map_err(tiptap_error);
            assert!(result.unwrap_err().contains("Orca"));
        }
    }

    #[test]
    fn orca_chat_preserves_multiline_draft_and_never_reposts_an_uncertain_chunk() {
        for acknowledge in [true, false] {
            let base = "第一行\n第二行 🐶";
            let editor = RefCell::new(base.to_owned());
            let sent = Cell::new(0);
            let result = minimax_append::append(
                base,
                "绿色测试",
                |_| {
                    let text = editor.borrow().clone();
                    let len = text.encode_utf16().count();
                    Ok(minimax_append::Reading::from_editor(
                        text,
                        Some(len),
                        Some((len as isize, 0)),
                        None,
                        false,
                        None,
                    ))
                },
                |_, _| panic!("already at end"),
                |suffix| {
                    sent.set(sent.get() + 1);
                    if acknowledge {
                        editor.borrow_mut().push_str(suffix);
                    }
                    Ok(())
                },
                || {},
            )
            .map_err(tiptap_error);
            assert_eq!(sent.get(), 1);
            if acknowledge {
                assert_eq!(result.unwrap(), "第一行\n第二行 🐶 绿色测试");
            } else {
                let error = result.unwrap_err();
                assert!(error.contains("Orca") && !error.contains("MiniMax"));
                assert_eq!(editor.borrow().as_str(), base);
            }
        }
    }

    #[test]
    fn orca_chat_confirm_and_cancel_never_submit_or_replace() {
        let mut state = MacosComposerState {
            current_task: false,
            orca: None,
            last_written_value: None,
            antigravity_paste: antigravity_readback::Paste::Ready,
            agent: MacosAgent::Orca,
            session_id: String::new(),
            session_title: String::new(),
            draft: crate::voice_draft::VoiceDraft::new("保留".into()),
            current_visible_target: None,
            task_identity: None,
            confirmation_identity: None,
            native_voice_text: String::new(),
        };
        assert_eq!(confirm_voice(&mut state, "test").unwrap_err(), DRAFT_ONLY);
        assert!(begin_current_task_for(MacosAgent::Orca).is_err());
        cancel_voice(&mut state);
        assert_eq!(state.draft.base, "保留");
        assert_eq!(update_voice(&mut state, "test", &|| true).unwrap_err(), USED);
    }

    #[test]
    #[ignore = "Requires an open Orca Chat. Inspect the target without activating, typing or submitting."]
    fn orca_live_locate_without_writing() {
        let window = current_task_window_for(MacosAgent::Orca).expect("Orca main window");
        let deadline = Instant::now() + COMPOSER_STABILITY_TIMEOUT;
        loop {
            if let Ok((editor, _)) = locate(&window) {
                assert!(chat_page(&editor, &window).is_some());
                return;
            }
            assert!(Instant::now() < deadline, "Chat editor unavailable");
            thread::sleep(COMPOSER_STABILITY_DELAY);
        }
    }
}
