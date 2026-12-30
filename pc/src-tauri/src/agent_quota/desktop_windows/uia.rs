//! Read-only UI Automation, isolated on one short-lived COM MTA thread.
//! All pointers and UIA objects stay on that thread. Only a projection of
//! numeric quota fields is returned to the broker.
use super::{doubao, doubao_page, fields, mimo, sidebar, Agent};
use serde_json::Value;
use std::time::Instant;
use windows::Win32::{
    Foundation::HWND as ComWindow,
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_NO_MORE_FILES, HWND, INVALID_HANDLE_VALUE, LPARAM,
    },
    System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    },
};
type Element = IUIAutomationElement;

#[derive(Default)]
struct Search {
    processes: Vec<(u32, u32)>,
    windows: Vec<(HWND, u32)>,
}

impl Search {
    fn unique_window(&self) -> Option<(HWND, u32)> {
        match self.windows.as_slice() {
            [only] => Some(*only),
            _ => None,
        }
    }

    fn hint(&self) -> (u32, usize) {
        match self.unique_window() {
            Some((hwnd, pid)) => (pid, hwnd as usize),
            None => (super::background_pid(&self.processes), 0),
        }
    }
}

#[test]
fn process_presence_and_visible_window_ownership_stay_distinct() {
    let mut search = Search::default();
    assert_eq!(search.hint(), (0, 0));
    search.processes.extend([(32, 1), (9, 32)]);
    assert_eq!(search.hint(), (32, 0));
    assert!(search.unique_window().is_none());
    search.windows.push((11usize as HWND, 32));
    assert_eq!(search.hint(), (32, 11));
    search.windows.push((12usize as HWND, 32));
    assert_eq!(search.hint(), (32, 0));
    assert!(search.unique_window().is_none());
    search.windows.remove(0);
    assert_eq!(search.hint(), (32, 12));
}

unsafe extern "system" fn collect(hwnd: HWND, ctx: LPARAM) -> i32 {
    // EnumWindows is synchronous; ctx refers to the live Search in scan().
    let search = unsafe { &mut *(ctx as *mut Search) };
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut pid);
        if search.processes.iter().any(|&(id, _)| id == pid)
            && IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
        {
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
            if n > 0
                && String::from_utf16_lossy(&class[..n as usize]).starts_with("Chrome_WidgetWin_")
            {
                search.windows.push((hwnd, pid));
            }
        }
    }
    1
}

fn scan(agent: Agent) -> Option<Search> {
    let mut search = Search::default();
    let image = agent.image();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry);
        let started = found != 0;
        while found != 0 {
            let end = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            // All supported image names are ASCII. Avoid allocating a string
            // for every unrelated process on each lifecycle check.
            if end == image.len()
                && entry.szExeFile[..end]
                    .iter()
                    .zip(image.bytes())
                    .all(|(&a, b)| a <= 127 && (a as u8).eq_ignore_ascii_case(&b))
            {
                search
                    .processes
                    .push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            found = Process32NextW(snapshot, &mut entry);
        }
        // A partial process snapshot cannot establish absence or uniqueness.
        let complete = started && GetLastError() == ERROR_NO_MORE_FILES;
        CloseHandle(snapshot);
        if !complete
            || (!search.processes.is_empty()
                && EnumWindows(Some(collect), &mut search as *mut Search as LPARAM) == 0)
        {
            return None;
        }
    }
    Some(search)
}

pub(super) fn lifecycle(agent: Agent) -> Option<(u32, usize)> {
    Some(scan(agent)?.hint())
}

fn target(agent: Agent) -> Option<(HWND, u32)> {
    scan(agent)?.unique_window()
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) fn probe(agent: Agent, deadline: Instant) -> Option<Value> {
    let (hwnd, pid) = target(agent)?;
    // SAFETY: this is a dedicated worker. Its apartment is initialized before
    // creating COM objects and torn down after their final release.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let api: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        api.SetAutoSetFocus(false).ok()?;
        api.SetConnectionTimeout(350).ok()?;
        api.SetTransactionTimeout(400).ok()?;
        let root = api.ElementFromHandle(ComWindow(hwnd)).ok()?;
        if root.CurrentProcessId().ok()? as u32 != pid
            || (agent == Agent::Mimo && name(&root)?.as_str() != "Xiaomi MiMo")
        {
            return None;
        }
        let client = Client { api, deadline };
        let doc = client.document(agent, &root)?;
        let result = match agent {
            Agent::Mimo => client.meter(&doc),
            Agent::Dsh => client.wallet(&doc),
            Agent::Doubao => client.windows(&doc),
        }?;
        // A navigation or process change during the probe invalidates it.
        if Instant::now() >= deadline
            || target(agent)? != (hwnd, pid)
            || !client
                .api
                .CompareElements(&doc, &client.document(agent, &root)?)
                .ok()?
                .as_bool()
        {
            return None;
        }
        Some(result)
    }
}

struct Client {
    api: IUIAutomation2,
    deadline: Instant,
}

fn name(el: &Element) -> Option<String> {
    let text = unsafe { el.CurrentName() }.ok()?;
    (text.len() <= 128).then(|| text.to_string())
}

fn bounds(el: &Element) -> Option<[i32; 4]> {
    let rect = unsafe { el.CurrentBoundingRectangle() }.ok()?;
    Some([rect.left, rect.top, rect.right, rect.bottom])
}

fn url(el: &Element) -> Option<String> {
    unsafe {
        let pattern: IUIAutomationValuePattern = el.GetCurrentPatternAs(UIA_ValuePatternId).ok()?;
        let value = pattern.CurrentValue().ok()?;
        (value.len() <= 1024).then(|| value.to_string())
    }
}

impl Client {
    fn nodes(
        &self,
        root: &Element,
        role: UIA_CONTROLTYPE_ID,
        label: Option<&str>,
        limit: i32,
    ) -> Option<Vec<Element>> {
        if Instant::now() >= self.deadline {
            return None;
        }
        unsafe {
            let mut filter = self
                .api
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &role.0.into())
                .ok()?;
            if let Some(label) = label {
                let named = self
                    .api
                    .CreatePropertyCondition(UIA_NamePropertyId, &label.into())
                    .ok()?;
                filter = self.api.CreateAndCondition(&filter, &named).ok()?;
            }
            let elements = root.FindAll(TreeScope_Descendants, &filter).ok()?;
            let n = elements.Length().ok()?;
            if !(0..=limit).contains(&n) {
                return None;
            }
            let mut result = Vec::new();
            for i in 0..n {
                if Instant::now() >= self.deadline {
                    return None;
                }
                let el = elements.GetElement(i).ok()?;
                if !el.CurrentIsOffscreen().ok()?.as_bool() {
                    result.push(el)
                }
            }
            Some(result)
        }
    }

    fn document(&self, agent: Agent, root: &Element) -> Option<Element> {
        let title = match agent {
            Agent::Mimo => Some("Xiaomi MiMo"),
            Agent::Dsh => Some("DeepSeek Harness"),
            Agent::Doubao => None,
        };
        let docs = self.nodes(root, UIA_DocumentControlTypeId, title, 12)?;
        let mut chosen = None;
        for doc in docs {
            let matches = match agent {
                Agent::Mimo => true,
                Agent::Dsh => url(&doc).as_deref() == Some("dsh-app://app/"),
                Agent::Doubao => url(&doc).as_deref().is_some_and(doubao_page),
            };
            if matches && chosen.replace(doc).is_some() {
                return None;
            }
        }
        chosen
    }

    // Reject controls belonging to an embedded browser or rich-text editor.
    fn belongs(&self, el: &Element, scope: &Element) -> Option<bool> {
        unsafe {
            let walker = self.api.ControlViewWalker().ok()?;
            let mut node = el.clone();
            for _ in 0..20 {
                if Instant::now() >= self.deadline {
                    return None;
                }
                node = walker.GetParentElement(&node).ok()?;
                if self.api.CompareElements(&node, scope).ok()?.as_bool() {
                    return Some(true);
                }
                let role = node.CurrentControlType().ok()?;
                if role == UIA_DocumentControlTypeId || role == UIA_EditControlTypeId {
                    return Some(false);
                }
            }
            Some(false)
        }
    }

    fn meter(&self, doc: &Element) -> Option<Value> {
        let frame = bounds(doc)?;
        let mut chosen = None;
        for button in self.nodes(doc, UIA_ButtonControlTypeId, None, 192)? {
            if Instant::now() >= self.deadline {
                return None;
            }
            if !sidebar(frame, bounds(&button)?) {
                continue;
            }
            let Some(label) = name(&button) else { continue };
            let Some(value) = mimo(&label, crate::current_timestamp_ms()) else {
                continue;
            };
            if self.belongs(&button, doc)? && chosen.replace(value).is_some() {
                return None;
            }
        }
        chosen
    }

    fn unique(&self, root: &Element, role: UIA_CONTROLTYPE_ID, title: &str) -> Option<Element> {
        let mut hits = self.nodes(root, role, Some(title), 4)?;
        if hits.len() != 1 {
            return None;
        }
        let el = hits.pop()?;
        self.belongs(&el, root)?.then_some(el)
    }

    fn wallet(&self, doc: &Element) -> Option<Value> {
        let settings = self.unique(doc, UIA_GroupControlTypeId, "设置")?;
        self.unique(&settings, UIA_ButtonControlTypeId, "关闭")?;
        self.unique(&settings, UIA_ButtonControlTypeId, "账号与余额")?;
        let panel = self.unique(&settings, UIA_GroupControlTypeId, "账号与余额")?;
        self.unique(&panel, UIA_HyperlinkControlTypeId, "更多账号信息")?;
        self.unique(&panel, UIA_HyperlinkControlTypeId, "查询用量")?;
        let mut card = fields::Card::default();
        for node in self.nodes(&panel, UIA_TextControlTypeId, None, 64)? {
            if !self.belongs(&node, &panel)? {
                return None;
            }
            card.push(&name(&node)?)?;
        }
        card.deepseek(crate::current_timestamp_ms())
    }

    fn windows(&self, doc: &Element) -> Option<Value> {
        let walker = unsafe { self.api.ControlViewWalker() }.ok()?;
        let mut cards = Vec::new();
        for node in self.nodes(doc, UIA_TextControlTypeId, None, 120)? {
            if Instant::now() >= self.deadline {
                return None;
            }
            let Some(label) = name(&node) else { continue };
            let label = label.trim();
            if !label.starts_with("当前时段") && !label.starts_with('7') {
                continue;
            }
            if !self.belongs(&node, doc)? {
                return None;
            }
            if doubao([label], 0).is_some() {
                cards.push(label.to_owned());
                continue;
            }
            let mut group = node;
            for _ in 0..3 {
                group = unsafe { walker.GetParentElement(&group) }.ok()?;
                if unsafe { self.api.CompareElements(&group, doc) }
                    .ok()?
                    .as_bool()
                {
                    break;
                }
                let parts = self.nodes(&group, UIA_TextControlTypeId, None, 16)?;
                let mut fields = Vec::new();
                for part in parts {
                    if !self.belongs(&part, &group)? {
                        return None;
                    }
                    fields.push(name(&part)?);
                }
                let joined = fields.join(" ");
                if doubao([joined.as_str()], 0).is_some() {
                    cards.push(joined);
                    break;
                }
            }
        }
        doubao(
            cards.iter().map(String::as_str),
            crate::current_timestamp_ms(),
        )
    }
}
