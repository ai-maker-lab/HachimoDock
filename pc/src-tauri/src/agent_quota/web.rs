//! Isolated, short-lived first-party quota pages. No remote capabilities or
//! callbacks into app commands. Only a successful user-initiated connection
//! permits subsequent hidden refreshes in this provider's own WebView store.
//! Entry points run on a blocking worker, never the Tauri event loop.
use serde_json::Value;
use std::{
    collections::HashMap,
    fs,
    io::Write,
    path::PathBuf,
    sync::{mpsc, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tauri::{
    webview::NewWindowResponse, AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder,
};

const DENIED: &str = "请打开官方用量页，在页面内登录并确认套餐";
const EXPIRED: &str = "官方页未返回有效额度，请重新打开用量页确认登录";
const CLOSED: &str = "已关闭官方用量页，未读取到额度";
const UNAVAILABLE: &str = "无法打开官方用量页，请稍后重试";
const INSTALL: &str = include_str!("web/project.js");

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
enum Site {
    Work,
    Doubao,
}

impl Site {
    fn from_id(id: &str) -> Option<Self> {
        match id {
            "workbuddy" => Some(Self::Work),
            "doubao-work" => Some(Self::Doubao),
            _ => None,
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Work => "workbuddy",
            Self::Doubao => "doubao-work",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::Work => "WorkBuddy · 官方用量",
            Self::Doubao => "豆包工作 · 官方用量",
        }
    }
    fn address(self) -> &'static str {
        match self {
            Self::Work => "https://www.workbuddy.cn/profile/plans-usage",
            Self::Doubao => concat!(
                "https://www.doubao.com/member/quota-management?",
                "platform=desktop&is_work=1&is_setting_iframe=1&locale=zh"
            ),
        }
    }
    fn allowed(self, url: &Url, interactive: bool) -> bool {
        if url.scheme() != "https"
            || url.port().is_some()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return false;
        }
        let host = url.host_str().unwrap_or_default();
        let path = url.path().strip_suffix('/').unwrap_or(url.path());
        let (trusted, billing) = match self {
            Self::Work => (
                matches!(host, "www.workbuddy.cn" | "workbuddy.cn"),
                path == "/profile/plans-usage",
            ),
            Self::Doubao => (
                matches!(host, "www.doubao.com" | "doubao.com"),
                path == "/member/quota-management",
            ),
        };
        trusted && (interactive || (host.starts_with("www.") && billing))
    }
    fn marker(self, create: bool) -> Option<PathBuf> {
        let dir = super::claude::directory(&crate::get_home_dir().ok()?, create)?;
        Some(dir.join(format!("{}-official-v1", self.id())))
    }
    fn connected(self) -> bool {
        let Some(file) = self.marker(false) else {
            return false;
        };
        fs::symlink_metadata(&file)
            .is_ok_and(|meta| super::claude::safe_file(&meta) && meta.len() == 1)
            && fs::read(&file).is_ok_and(|b| b == b"1")
    }
    fn save(self) -> Option<()> {
        let file = self.marker(true)?;
        let mut tmp = tempfile::NamedTempFile::new_in(file.parent()?).ok()?;
        tmp.write_all(b"1").ok()?;
        tmp.persist(file).ok()?;
        Some(())
    }
}

// The random label is also the generation token. Cancellation cannot destroy a
// newer window. No webview operation is performed while holding this lock.
struct Active {
    label: String,
    interactive: bool,
}
static ACTIVE: LazyLock<Mutex<HashMap<Site, Active>>> = LazyLock::new(Default::default);

struct Session<'a> {
    app: &'a AppHandle,
    site: Site,
    label: String,
}
impl Drop for Session<'_> {
    fn drop(&mut self) {
        {
            let mut active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
            if active
                .get(&self.site)
                .is_some_and(|a| a.label == self.label)
            {
                active.remove(&self.site);
            }
        }
        self.destroy();
    }
}
impl Session<'_> {
    fn destroy(&self) {
        if let Some(w) = self.app.get_webview_window(&self.label) {
            let _ = w.destroy();
        }
    }
    fn current(&self) -> bool {
        ACTIVE
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&self.site)
            .is_some_and(|a| a.label == self.label)
    }
    fn query(&self, interactive: bool) -> Result<Value, &'static str> {
        let site = self.site;
        let after = if interactive { 180 } else { 15 };
        let deadline = Instant::now() + Duration::from_secs(after);
        let url = Url::parse(site.address()).map_err(|_| UNAVAILABLE)?;
        let builder = WebviewWindowBuilder::new(self.app, &self.label, WebviewUrl::External(url))
            .title(site.title())
            .inner_size(1024., 760.)
            .center()
            .focused(interactive)
            .visible(interactive)
            .skip_taskbar(!interactive)
            .devtools(false)
            .on_new_window(|_, _| NewWindowResponse::Deny)
            .on_download(|_, _| false)
            .on_navigation(move |url| site.allowed(url, interactive));
        #[cfg(target_os = "macos")]
        let builder = if objc2::available!(macos = 14.0) {
            builder.data_store_identifier(match site {
                Site::Work => *b"HachiQuotaWork01",
                Site::Doubao => *b"HachiQuotaDouB01",
            })
        } else {
            // Older WebKit silently falls back to the application's default
            // store. Only allow an isolated, one-shot interactive read there.
            if !interactive {
                return Err("当前系统仅支持打开官方用量页时读取");
            }
            builder.incognito(true)
        };
        #[cfg(not(target_os = "macos"))]
        let builder = {
            let root = self
                .app
                .path()
                .app_local_data_dir()
                .map_err(|_| UNAVAILABLE)?
                .join("quota-web");
            super::claude::safe_dir(&root, true, true).ok_or(UNAVAILABLE)?;
            let dir = root.join(site.id());
            super::claude::safe_dir(&dir, true, true).ok_or(UNAVAILABLE)?;
            builder.data_directory(dir)
        };
        // A queued worker may outlive its cache entry. Recheck after claiming
        // this generation, outside ACTIVE, before the first navigation.
        if !super::expected_web_request(site.id(), interactive) || !self.current() {
            return Err(CLOSED);
        }
        let window = builder.build().map_err(|_| UNAVAILABLE)?;
        let script = INSTALL
            .replace("__PROVIDER__", site.id())
            // The window label can be visible in platform metadata. Give the
            // page-local poller an independent, per-read slot.
            .replace("__GENERATION__", &uuid::Uuid::new_v4().simple().to_string())
            .replace(
                "__INTERACTIVE__",
                if interactive { "true" } else { "false" },
            );
        while Instant::now() < deadline {
            if !self.current() || self.app.get_webview_window(&self.label).is_none() {
                return Err(CLOSED);
            }
            if window.url().is_ok_and(|url| site.allowed(&url, false)) {
                // WebKit/WebView2 serialize the return value for us. Never
                // bridge arbitrary events, navigation data, or page titles.
                let (tx, rx) = mpsc::sync_channel(1);
                if window
                    .eval_with_callback(&script, move |result| {
                        if result.len() <= 16 * 1024 {
                            let _ = tx.try_send(result);
                        }
                    })
                    .is_ok()
                {
                    if let Ok(raw) = rx.recv_timeout(Duration::from_secs(1)) {
                        if let Some(value) =
                            serde_json::from_str::<Value>(&raw)
                                .ok()
                                .and_then(|payload| {
                                    super::billing::project(
                                        site.id(),
                                        &payload,
                                        crate::current_timestamp_ms(),
                                    )
                                })
                        {
                            if !window.url().is_ok_and(|url| site.allowed(&url, false)) {
                                return Err(CLOSED);
                            }
                            let active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
                            if active.get(&site).is_none_or(|a| a.label != self.label) {
                                return Err(CLOSED);
                            }
                            #[cfg(target_os = "macos")]
                            let persist = interactive && objc2::available!(macos = 14.0);
                            #[cfg(not(target_os = "macos"))]
                            let persist = interactive;
                            if persist {
                                site.save().ok_or("无法保存此账号的额度查询许可")?;
                            }
                            return Ok(value);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(if interactive { 850 } else { 500 }));
        }
        Err(EXPIRED)
    }
}

fn query(app: &AppHandle, site: Site, interactive: bool) -> Result<Value, &'static str> {
    let label = format!("quota-official-{}", uuid::Uuid::new_v4().simple());
    let previous = {
        let mut active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
        if !interactive && !site.connected() {
            return Err(DENIED);
        }
        if active
            .get(&site)
            .is_some_and(|a| a.interactive || !interactive)
        {
            return Err("正在读取官方用量页");
        }
        active.insert(
            site,
            Active {
                label: label.clone(),
                interactive,
            },
        )
    };
    if let Some(old) = previous {
        if let Some(window) = app.get_webview_window(&old.label) {
            let _ = window.destroy();
        }
    }
    Session { app, site, label }.query(interactive)
}
pub(super) fn connect(app: &AppHandle, id: &str) -> Result<Value, String> {
    query(app, Site::from_id(id).ok_or(UNAVAILABLE)?, true).map_err(String::from)
}
pub(super) fn read(app: &AppHandle, id: &str) -> Value {
    let Some(site) = Site::from_id(id) else {
        return super::unavailable("", UNAVAILABLE);
    };
    query(app, site, false).unwrap_or_else(|message| super::unavailable(site.title(), message))
}

fn stop(app: &AppHandle, id: &str, revoke: bool) {
    let Some(site) = Site::from_id(id) else {
        return;
    };
    let item = {
        let mut active = ACTIVE.lock().unwrap_or_else(|p| p.into_inner());
        if revoke {
            if let Some(marker) = site.marker(false) {
                let _ = fs::remove_file(marker);
            }
        }
        active.remove(&site)
    };
    if let Some(window) = item.and_then(|a| app.get_webview_window(&a.label)) {
        let _ = window.destroy();
    }
}
pub(super) fn disable(app: &AppHandle, id: &str) {
    stop(app, id, true)
}
pub(super) fn cancel(app: &AppHandle, id: &str) {
    stop(app, id, false)
}

#[cfg(test)]
mod tests;
