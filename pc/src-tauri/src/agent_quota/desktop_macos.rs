//! Read only a visible account card in DeepSeek Harness. No fallback to the
//! focused app, text search in chat, or shared account/browser data.
// Smoke diagnostics are fixed markers only, with no AX strings or balances.
macro_rules! stage {
    ($stage:literal) => {{
        #[cfg(test)]
        eprintln!("quota probe: {}", $stage);
    }};
}
mod ax;
mod fields;

use ax::{Node, Probe};
use fields::Card;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use serde_json::Value;

// Only the main executable directly inside the matching bundle qualifies.
fn executable(bundle: &str, path: &str) -> bool {
    let bundle = std::path::Path::new(bundle);
    let path = std::path::Path::new(path);
    bundle.is_absolute()
        && bundle.file_name().and_then(|s| s.to_str()) == Some("DeepSeek Harness.app")
        && path.parent() == Some(bundle.join("Contents/MacOS").as_path())
        && matches!(
            path.file_name().and_then(|s| s.to_str()),
            Some("DeepSeek Harness" | "Electron")
        )
}

fn renderer(window: &Node, probe: &mut Probe) -> Option<Node> {
    let mut area = None;
    probe.walk(window, 8, &mut |node, role| {
        if role == "AXWebArea"
            && node.name().as_deref() == Some("DeepSeek Harness")
            && node.url().as_deref() == Some("dsh-app://app/")
        {
            unique(&mut area, node)?;
        }
        Some(container(role))
    })?;
    area
}

fn container(role: &str) -> bool {
    matches!(
        role,
        "AXGroup" | "AXScrollArea" | "AXSplitGroup" | "AXSheet" | "AXDialog"
    )
}

fn unique(slot: &mut Option<Node>, node: &Node) -> Option<()> {
    slot.replace(node.clone()).is_none().then_some(())
}

fn account_panel(root: &Node, probe: &mut Probe) -> Option<Node> {
    let mut settings = None;
    // Outside settings inspect only the structural labels on top-level groups.
    probe.walk(root, 2, &mut |node, role| {
        if !container(role) {
            return Some(false);
        }
        let name = node.name();
        if name.as_deref() == Some("设置") {
            unique(&mut settings, node)?;
        }
        Some(name.is_none())
    })?;
    let mut account = None;
    let (mut close, mut tab) = (false, false);
    let settings = settings?;
    stage!("account settings");
    probe.walk(&settings, 7, &mut |node, role| {
        if role == "AXButton" {
            match node.name().as_deref() {
                Some("账号与余额") => tab = true,
                Some("关闭") => close = true,
                _ => {}
            }
        }
        if container(role) && node.name().as_deref() == Some("账号与余额") {
            unique(&mut account, node)?;
            return Some(false);
        }
        Some(container(role))
    })?;
    if !close || !tab {
        return None;
    }
    stage!("account controls");
    account
}

fn card(panel: &Node, probe: &mut Probe) -> Option<Value> {
    let mut fields = Card::default();
    let (mut info, mut usage) = (false, false);
    probe.walk(panel, 16, &mut |node, role| {
        match role {
            "AXStaticText" => {
                if let Some(text) = node.static_text() {
                    fields.push(&text)?;
                } else {
                    stage!("missing static field");
                    fields.push("|")?;
                }
            }
            "AXLink" => match node.name().as_deref() {
                Some("更多账号信息") => info = true,
                Some("查询用量") => usage = true,
                _ => {}
            },
            _ => {}
        }
        Some(container(role))
    })?;
    stage!("card fields");
    if !info || !usage || panel.name().as_deref() != Some("账号与余额") {
        return None;
    }
    fields.deepseek(crate::current_timestamp_ms())
}

// A hidden app can still serve its own wallet. No AX grant is needed.
pub(super) fn dsh_process() -> Option<u32> {
    objc2::rc::autoreleasepool(|_| {
        let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str("com.deepseek.dsh"),
        );
        match apps.count() {
            0 => Some(0),
            1 => {
                let app = apps.objectAtIndex(0);
                let pid = app.processIdentifier();
                (pid > 0 && !app.isTerminated()).then_some(pid as u32)
            }
            _ => None,
        }
    })
}

pub(super) fn read(id: &str) -> Option<Value> {
    if id != "deepseek-harness" {
        return None;
    }
    // SAFETY: this form only tests existing trust, with no prompt or options.
    if !unsafe { accessibility_sys::AXIsProcessTrusted() } {
        return None;
    }
    stage!("existing AX trust");
    objc2::rc::autoreleasepool(|_| {
        let mut probe = Probe::new();
        let bundle = NSString::from_str("com.deepseek.dsh");
        let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&bundle);
        if apps.count() != 1 {
            return None;
        }
        let app = apps.objectAtIndex(0);
        let pid = app.processIdentifier();
        stage!("matched exact bundle");
        let path = app.executableURL()?.path()?.to_string();
        let bundle_path = app.bundleURL()?.path()?.to_string();
        if !executable(&bundle_path, &path) {
            return None;
        }
        stage!("verified executable");
        if pid <= 0 || app.isHidden() || app.isTerminated() {
            return None;
        }
        let mut panel = None;
        stage!("unique application");
        for window in Node::app(pid)?.windows()? {
            // DeepSeek's window title can contain the conversation title.
            if window.flag("AXMinimized") {
                continue;
            }
            stage!("eligible window");
            let Some(root) = renderer(&window, &mut probe) else {
                continue;
            };
            stage!("application renderer");
            if let Some(node) = account_panel(&root, &mut probe) {
                unique(&mut panel, &node)?
            }
        }
        let panel = panel?;
        stage!("unique account card");
        if !panel.same_process(pid) {
            return None;
        }
        stage!("confirmed card process");
        if panel.flag("AXElementBusy") || panel.flag("AXHidden") {
            return None;
        }
        stage!("card ready");
        let value = card(&panel, &mut probe)?;
        stage!("verified projection");
        (probe.in_time() && !app.isTerminated() && !app.isHidden()).then_some(value)
    })
}

#[cfg(test)]
mod tests;
