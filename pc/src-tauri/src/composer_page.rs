//! Scope AX text controls to the document that owns them. A browser embedded
//! beside an Electron chat shares the PID and AXWindow with the editor.
use super::{
    ax_string_attribute, composer_dom_metadata, composer_metadata, editor_web_area, element_role,
    is_composer_element, valid_antigravity_conversation_url, MacosAgent,
};
use accessibility::{AXAttribute, AXUIElement, AXUIElementAttributes};
use core_foundation::{base::CFType, string::CFString, url::CFURL};

pub(super) fn web_url(page: &AXUIElement) -> Option<String> {
    let url = page
        .attribute(&AXAttribute::new(&CFString::new("AXURL")))
        .ok()
        .and_then(|value: CFType| {
            value
                .downcast::<CFURL>()
                .map(|url| url.get_string().to_string())
                .or_else(|| value.downcast::<CFString>().map(|url| url.to_string()))
        });
    url.filter(|s| !s.is_empty()).or_else(|| {
        let document = ax_string_attribute(page, "AXDocument");
        (!document.is_empty()).then_some(document)
    })
}

pub(super) fn owner(element: &AXUIElement) -> Option<AXUIElement> {
    editor_web_area(element, |node| node.parent().ok(), element_role)
}

// Restrict MiMo to its own task renderer. Neither the address bar in that
// renderer nor another AXWebArea with identical editor markup is a composer.
pub(super) fn mimo_main(url: &str) -> bool {
    url.split(['?', '#']).next() == Some("app://-/renderer/static/index.html")
}

// The desktop editor is the focusable TipTap surface, not a field inside
// the browser preview. Draft text and localized placeholder strings are
// deliberately not part of the identity.
fn minimax_classes(dom: &[String]) -> bool {
    ["tiptap", "ProseMirror", "rich-text-editor"].iter().all(|required| {
        dom.iter().flat_map(|s| s.split_whitespace()).any(|class| class == *required)
    })
}

fn minimax_page(raw: Option<&str>, only_document: bool) -> bool {
    let Some(raw) = raw else { return only_document };
    // The desktop shell serves its main editor via a custom Electron URL.
    // Compare the whole route, before parsing or normalizing any path segments.
    if let Some(route) = raw.strip_prefix("app://./archon") {
        return matches!(route.strip_prefix('/').unwrap_or(route), "" | "?view=chat" | "#/project");
    }
    if raw.contains(['?', '#', '\\']) || raw.chars().any(char::is_control)
        || raw.contains("/../") || raw.contains("/./")
        || ["%2f","%2e","%5c","%25","%00"].iter().any(|s| raw.to_ascii_lowercase().contains(s)) {
        return false;
    }
    let Ok(url) = reqwest::Url::parse(raw) else { return false };
    if url.scheme() != "file" || url.host_str().is_some() { return false; }
    let Ok(path) = url.to_file_path() else { return false };
    let Some(path) = path.to_str() else { return false };
    // The packaged webview host, previews and login are separate index pages.
    ["MiniMax Code", "MiniMax Agent"].iter().any(|name| {
        let base = format!("/{name}.app/Contents/Resources/app.asar/out");
        path.ends_with(&format!("{base}/index.html"))
            || path.ends_with(&format!("{base}/archon/index.html"))
    })
}

fn permits(agent: MacosAgent, url: Option<&str>) -> bool {
    use MacosAgent::*;
    match agent {
        MimoDesktop => return url.is_some_and(mimo_main),
        MiniMax => return minimax_page(url, false),
        Antigravity => return url.is_some_and(valid_antigravity_conversation_url),
        _ => {}
    }
    // Native controls and older providers may not expose a document URL.
    let Some(raw) = url else { return true };
    let Ok(url) = reqwest::Url::parse(raw) else {
        return false;
    };
    match url.scheme() {
        "about" | "data" | "javascript" | "blob" | "ftp" | "devtools" => false,
        // Desktop shells have their own local schemes. Only accept public web
        // pages from an agent's own hosted chat, never by a substring match.
        "http" | "https" => {
            if url.scheme() != "https"
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return false;
            }
            let host = url.host_str().unwrap_or_default();
            match agent {
                Claude => host == "claude.ai",
                Codex => host == "chatgpt.com",
                WorkBuddy => matches!(host, "workbuddy.cn" | "www.workbuddy.cn"),
                DoubaoWork => matches!(host, "doubao.com" | "www.doubao.com"),
                QianwenWork => matches!(host, "qianwen.com" | "www.qianwen.com" | "www.tongyi.com"),
                _ => false,
            }
        }
        _ => true,
    }
}

// AXTextArea is also used by Electron diff views and terminal input helpers.
// Check only local control metadata, before reading a draft. A nested code
// block inside the conversation is not an ancestor of the chat editor.
#[derive(Default)]
struct EditorContext {
    rich: bool,
    right_preview: bool,
    unrelated: bool,
    monaco_input: bool,
    monaco: bool,
    ide_chat: bool,
}

impl EditorContext {
    fn observe(&mut self, depth: usize, metadata: &[String]) {
        for part in metadata.iter().flat_map(|s| s.split_ascii_whitespace()) {
            let part = part.to_ascii_lowercase();
            match part.as_str() {
                "prosemirror" if depth == 0 => self.rich = true,
                "inputarea" if depth == 0 => self.monaco_input = true,
                "monaco-editor" => self.monaco = true,
                "chat-input-editor" | "chat-input-container" | "interactive-input-part"
                | "messageinputeditorwrapper" | "chat-input-editor-text" => self.ide_chat = true,
                "monaco-diff-editor" | "diff-editor" | "diff-viewer" | "diff-comment-editor"
                | "xterm-helper-textarea" | "ghostty-helper-textarea" | "cm-content"
                | "cm-editor" | "codemirror" | "ace_text-input" | "ace_editor" => {
                    self.unrelated = true;
                }
                // Actual Codex renderer classes. Keep these distinct from
                // the thread pane's --thread-composer-bottom-inset.
                token if token.starts_with("[--diffs-min-number-column-width:") => {
                    self.unrelated = true;
                }
                "pt-(--right-panel-composer-overlay-top-reserve)"
                | "pb-(--right-panel-composer-overlay-reserve)" => self.right_preview = true,
                _ => {}
            }
        }
    }

    fn allows(&self, agent: MacosAgent) -> bool {
        if self.unrelated || (self.monaco && self.monaco_input && !self.ide_chat) {
            return false;
        }
        // Codex's main ProseMirror can coexist with an unlabelled preview
        // textarea even when AX hit testing cannot classify the latter.
        // A second real editor must still go through normal disambiguation.
        agent != MacosAgent::Codex || !self.right_preview || self.rich
    }
}

pub(super) fn editor_allowed(agent: MacosAgent, editor: &AXUIElement) -> bool {
    let mut context = EditorContext::default();
    let mut node = editor.clone();
    for depth in 0..=6 {
        context.observe(depth, &composer_dom_metadata(&node));
        if context.unrelated || depth == 6 {
            break;
        }
        let Ok(parent) = node.parent() else { break };
        if matches!(element_role(&parent).as_str(), "" | "AXWebArea" | "AXWindow" | "AXApplication") {
            break;
        }
        node = parent;
    }
    context.allows(agent)
}

pub(super) fn allows(agent: MacosAgent, element: &AXUIElement) -> bool {
    if !editor_allowed(agent, element) { return false; }
    if agent == MacosAgent::MiniMax {
        if element_role(element) != "AXTextArea" || !minimax_classes(&composer_dom_metadata(element)) {
            return false;
        }
        let Some(page) = owner(element) else { return false };
        if owner(&page).is_some() { return false; }
        if let Some(url) = web_url(&page) {
            return permits(agent, Some(&url));
        }
        let Some(window) = super::ax_element_attribute(element, "AXWindow") else { return false };
        let pages = super::walk_elements(&window, |e| element_role(e) == "AXWebArea");
        return minimax_page(None, pages.as_slice() == [page]);
    }
    permits(agent, owner(element).as_ref().and_then(web_url).as_deref())
}

pub(super) fn same_document(editor: &AXUIElement, control: &AXUIElement) -> bool {
    owner(editor) == owner(control)
}

pub(super) fn has_class(node: &AXUIElement, marker: &str) -> bool {
    composer_dom_metadata(node)
        .iter()
        .any(|v| v.split_whitespace().any(|class| class == marker))
}

pub(super) fn container(editor: &AXUIElement, marker: &str) -> Option<AXUIElement> {
    let mut node = editor.clone();
    for _ in 0..super::MAX_ANCESTOR_DEPTH {
        node = node.parent().ok()?;
        match element_role(&node).as_str() {
            "AXWebArea" | "AXWindow" | "AXApplication" | "" => return None,
            _ if has_class(&node, marker) => return Some(node),
            _ => {}
        }
    }
    None
}

fn mimo_hint(s: &str) -> bool {
    matches!(
        s.trim(),
        "描述任务，输入/调用技能" | "描述任务，输入 / 调用技能"
    )
}

#[derive(Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Debug)]
pub(super) enum MimoEditor {
    Container,
    Identified,
}

fn rank(main: bool, editable: bool, hint: bool, inside: bool) -> Option<MimoEditor> {
    match (main && editable, hint, inside) {
        (true, true, _) => Some(MimoEditor::Identified),
        (true, false, true) => Some(MimoEditor::Container),
        _ => None,
    }
}

pub(super) fn mimo_editor(element: &AXUIElement) -> Option<MimoEditor> {
    let main = allows(MacosAgent::MimoDesktop, element);
    let editable = element_role(element) == "AXTextArea" && is_composer_element(element);
    if !main || !editable {
        return None;
    }
    let identified = has_class(element, "composer-input")
        || composer_metadata(element).iter().any(|s| mimo_hint(s));
    rank(
        main,
        editable,
        identified,
        !identified && container(element, "composer").is_some(),
    )
}

pub(super) fn choose_mimo<T>(candidates: &[(MimoEditor, T)]) -> Result<usize, &'static str> {
    let best = candidates
        .iter()
        .map(|(rank, _)| *rank)
        .max()
        .ok_or("composer_missing")?;
    let mut indices = candidates
        .iter()
        .enumerate()
        .filter(|(_, (rank, _))| *rank == best);
    super::mimo_voice_target::unique_candidate(indices.clone().count())?;
    indices
        .next()
        .map(|(index, _)| index)
        .ok_or("composer_missing")
}

#[cfg(test)]
mod tests {
    use super::*;
    use MacosAgent::*;

    fn eligible(agent: MacosAgent, classes: &[&str]) -> bool {
        let mut context = EditorContext::default();
        for (depth, metadata) in classes.iter().enumerate() {
            context.observe(depth, &[metadata.to_string()]);
        }
        context.allows(agent)
    }

    #[test]
    fn codex_open_diff_excludes_side_panel_even_as_the_only_or_focused_field() {
        let main = ["ProseMirror", "group/composer", "after:h-(--thread-composer-bottom-inset)"];
        let diff = ["", "[--diffs-min-number-column-width:initial]",
            "pt-(--right-panel-composer-overlay-top-reserve) pb-(--right-panel-composer-overlay-reserve)"];
        assert!(eligible(Codex, &main));
        assert!(!eligible(Codex, &diff));
        assert!(!eligible(Codex, &diff[..2]));
        assert!(!eligible(Codex, &["", diff[2]]));
        assert!(!eligible(Codex, &["ProseMirror", diff[1]]));
        assert!(eligible(Codex, &["ProseMirror", diff[2]]));
        assert!(eligible(Codex, &["", "composer"]));
        assert!(eligible(Codex, &["research-composer", "thread-diff-summary"]));
    }

    #[test]
    fn shared_agent_lookup_excludes_concrete_non_chat_editors_without_blacklisting_ides() {
        for agent in [Codex, Claude, WorkBuddy, DeepSeekHarness, Antigravity, DoubaoWork,
                      QianwenWork, MimoDesktop, MiniMax, Trae, Qoder] {
            for marker in ["monaco-diff-editor", "diff-viewer", "diff-comment-editor",
                           "xterm-helper-textarea", "ghostty-helper-textarea", "cm-content",
                           "CodeMirror", "ace_text-input"] {
                assert!(!eligible(agent, &["", marker]));
            }
            assert!(!eligible(agent, &["inputarea", "monaco-editor"]));
            assert!(eligible(agent, &["inputarea", "monaco-editor", "chat-input-container"]));
            assert!(eligible(agent, &["tiptap ProseMirror rich-text-editor", "editor chat-input"]));
            assert!(eligible(agent, &["", "terminal-help code-example"]));
        }
    }

    #[test]
    fn minimax_requires_exact_editor_and_a_trusted_document() {
        assert!(minimax_classes(&["tiptap ProseMirror rich-text-editor".into()]));
        assert!(minimax_classes(&["tiptap".into(), "ProseMirror".into(),
            "rich-text-editor".into(), "ProseMirror-focused".into()]));
        assert!(!minimax_classes(&["tiptap ProseMirror".into()]));
        assert!(!minimax_classes(&["tiptap ProseMirror not-rich-text-editor".into()]));
        assert!(minimax_page(None, true));
        assert!(!minimax_page(None, false));
        let local = "file:///Applications/MiniMax%20Code.app/Contents/Resources/app.asar/out/archon/index.html";
        assert!(permits(MiniMax, Some(local)));
        for raw in ["app://./archon", "app://./archon/", "app://./archon?view=chat", "app://./archon/#/project"] {
            assert!(permits(MiniMax, Some(raw)), "{raw}");
        }
        for raw in ["app://./archon-mini-chat", "app://./archon/webview-host", "app://./archon/../login",
            "app://./archon%2fpreview", "app://./archon#/login", "app://./archon?redirect=https://example.org",
            "app://./archon/#/preview", "app://./archon//", "app://./login?next=app://./archon", "app://other/archon",
            "app://./preview/../archon", "app://./archon?x=\n", "file:///tmp/index.html", "file://host/Applications/MiniMax%20Code.app/Contents/Resources/app.asar/out/index.html",
            "file:///Applications/MiniMax%20Code.app/Contents/Resources/app.asar/dist/webview-host/index.html",
            "file:///Applications/MiniMax%20Code.app/Contents/Resources/app.asar/out/login/index.html",
            "https://agent.minimax.io/chat", "https://example.org/#MiniMax",
            "app://-/renderer/static/index.html", "about:blank", ""] {
            assert!(!minimax_page(Some(raw), true), "{raw}");
        }
    }

    #[test]
    fn mimo_browser_and_overlay_can_never_impersonate_the_task_renderer() {
        for raw in [
            "https://www.baidu.com/s",
            "app://-/renderer/pages/overlay/index.html",
            "app://other/renderer/static/index.html",
            "app://-/renderer/static/index.html.evil",
            "https://example.com/?url=app://-/renderer/static/index.html",
            "about:blank",
            "",
        ] {
            assert!(!permits(MimoDesktop, Some(raw)));
        }
        assert!(!permits(MimoDesktop, None));
        assert!(permits(
            MimoDesktop,
            Some("app://-/renderer/static/index.html#/tasks")
        ));
        assert!(mimo_hint("描述任务，输入/调用技能"));
        assert!(!mimo_hint("输入网址或搜索内容"));
    }

    #[test]
    fn browser_textareas_and_address_bar_do_not_compete_with_an_existing_draft() {
        let editors = [
            rank(true, true, false, true),  // draft hides placeholder
            rank(true, false, false, true), // address/search field
            rank(false, true, true, true),  // webpage with identical markup
            rank(false, true, false, false),
            rank(true, true, false, false), // unrelated panel
        ];
        let candidates: Vec<_> = editors
            .into_iter()
            .enumerate()
            .filter_map(|(id, c)| c.map(|kind| (kind, id)))
            .collect();
        assert_eq!(candidates[choose_mimo(&candidates).unwrap()].1, 0);
        let mut two = vec![(MimoEditor::Container, 0), (MimoEditor::Identified, 1)];
        assert_eq!(choose_mimo(&two), Ok(1));
        two.push((MimoEditor::Identified, 2));
        assert_eq!(choose_mimo(&two), Err("composer_ambiguous"));
        assert_eq!(choose_mimo::<()>(&[]), Err("composer_missing"));
    }

    #[test]
    fn foreign_web_editors_are_filtered_before_focus_or_uniqueness() {
        for agent in [
            Codex,
            Claude,
            WorkBuddy,
            DeepSeekHarness,
            Antigravity,
            DoubaoWork,
            QianwenWork,
            MiniMax,
            Trae,
            Qoder,
            MimoDesktop,
        ] {
            for raw in [
                "https://www.baidu.com/s",
                "https://claude.ai.example.net/chat",
                "https://claude.ai@example.net/",
                "data:text/html,text",
                "about:blank",
            ] {
                assert!(!permits(agent, Some(raw)), "{agent:?} {raw}");
            }
        }
        assert!(permits(Claude, Some("https://claude.ai/chat/abc")));
        assert!(permits(Antigravity, Some("http://127.0.0.1:9000/")));
        assert!(permits(DeepSeekHarness, Some("dsh-app://app/")));
        assert!(permits(WorkBuddy, Some("file:///app/index.html")));
        assert!(permits(Codex, None));
    }
}
