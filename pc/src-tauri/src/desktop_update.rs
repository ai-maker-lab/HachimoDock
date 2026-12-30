//! Signed desktop releases only. No webview-supplied URL, local file or shell command.
use crate::{community::ORIGIN, desktop_window};
use hachimi_core::update::{check_manifest, stream_package, Release, MAX_MANIFEST};
use reqwest::{
    blocking::{Client, Response},
    StatusCode,
};
use serde::Serialize;
use std::{
    io::Read,
    path::Path,
    sync::atomic::{AtomicU8, Ordering},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

// Readers cover startup through publication into desktop_window::activity,
// or the entire transfer if no persistent activity record exists. The installer
// must take the exclusive side *before* its final idle check. Neither the USB
// reader nor the update worker waits for the other side.
type Admission = tokio::sync::RwLock<()>;
static ADMISSION: Admission = Admission::const_new(());
const RESTARTING: &str = "客户端正在安装更新，请在重启后再试。";

pub(crate) fn begin_work() -> Result<tokio::sync::RwLockReadGuard<'static, ()>, String> {
    let permit = ADMISSION.try_read().map_err(|_| RESTARTING)?;
    // A successful installation releases the lock just before the event
    // loop exits. HANDOFF remains closed even in that last interval.
    if handing_off() { return Err(RESTARTING.into()); }
    Ok(permit)
}

const TRUST_ROOT: &str = include_str!("../desktop-update.pub");
const PREFIX: &str = "/api/v1/desktop-updates";
const BUSY: &str = "请先完成设备传输、录音和播放，并保存未完成的操作";
const NETWORK: &str = "无法连接社区更新服务，请稍后重试";
const VERSION: &str = env!("CARGO_PKG_VERSION");
const IDLE: u8 = 0;
const PREPARING: u8 = 1;
const DOWNLOADING: u8 = 2;
const CANCELLED: u8 = 3;
const APPLYING: u8 = 4;
const HANDOFF: u8 = 5;
static INSTALLING: AtomicU8 = AtomicU8::new(IDLE);
pub(crate) fn handing_off() -> bool {
    INSTALLING.load(Ordering::Acquire) == HANDOFF
}
pub(crate) fn busy() -> bool {
    INSTALLING.load(Ordering::Acquire) != IDLE
}
fn transition(from: u8, to: u8) -> bool {
    INSTALLING
        .compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}
#[tauri::command]
pub(crate) fn cancel_desktop_update(window: tauri::WebviewWindow) -> bool {
    window.label() == "main" && transition(DOWNLOADING, CANCELLED)
}
struct InstallGuard;
impl InstallGuard {
    fn acquire() -> Result<Self, String> {
        transition(IDLE, PREPARING)
            .then_some(())
            .map(|_| Self)
            .ok_or_else(|| "正在处理客户端更新".into())
    }
}
impl Drop for InstallGuard {
    fn drop(&mut self) {
        if !handing_off() {
            INSTALLING.store(IDLE, Ordering::Release);
        }
    }
}
fn target() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => Ok("darwin-aarch64"),
        ("macos", "x86_64") => Ok("darwin-x86_64"),
        ("linux", "x86_64") => Ok("linux-x86_64"),
        ("windows", "x86_64") => Ok("windows-x86_64"),
        _ => Err("当前平台暂不支持客户端自升级".into()),
    }
}
fn client() -> Result<Client, String> {
    Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .no_gzip()
        .build()
        .map_err(|_| NETWORK.into())
}
fn fetch(client: &Client, path: &str, seconds: u64) -> Result<Response, String> {
    client
        .get(format!("{ORIGIN}{PREFIX}/{path}"))
        .timeout(Duration::from_secs(seconds))
        .send()
        .map_err(|_| NETWORK.into())
}
// Keep each read below the gateway's per-request write deadline. A partial
// response is never appended without verifying its byte interval and total.
const BLOCK: u64 = 4 << 20;
struct PackageReader<'a> {
    client: &'a Client,
    url: String,
    size: u64,
    offset: u64,
    end: u64,
    body: Option<Response>,
    deadline: std::time::Instant,
}
fn valid_range(
    status: StatusCode,
    length: Option<u64>,
    range: Option<&str>,
    start: u64,
    end: u64,
    size: u64,
) -> bool {
    start < end
        && end <= size
        && status == StatusCode::PARTIAL_CONTENT
        && length == Some(end - start)
        && range == Some(format!("bytes {start}-{}/{size}", end - 1).as_str())
}
impl Read for PackageReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        use reqwest::header::{CONTENT_RANGE, RANGE};
        use std::io::{Error, ErrorKind};
        if self.offset == self.size || buf.is_empty() {
            return Ok(0);
        }
        if INSTALLING.load(Ordering::Acquire) == CANCELLED {
            return Err(Error::other("download cancelled"));
        }
        if std::time::Instant::now() >= self.deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        if self.offset == self.end {
            let start = self.offset;
            let end = self.size.min(start + BLOCK);
            let response = self
                .client
                .get(&self.url)
                .header(RANGE, format!("bytes={start}-{}", end - 1))
                .timeout(Duration::from_secs(120))
                .send()
                .map_err(Error::other)?;
            if !valid_range(
                response.status(),
                response.content_length(),
                response
                    .headers()
                    .get(CONTENT_RANGE)
                    .and_then(|v| v.to_str().ok()),
                start,
                end,
                self.size,
            ) {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "unexpected update byte range",
                ));
            }
            self.body = Some(response);
            self.end = end;
        }
        let n = buf.len().min((self.end - self.offset) as usize);
        let n = self
            .body
            .as_mut()
            .ok_or_else(|| Error::other("missing range"))?
            .read(&mut buf[..n])?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        self.offset += n as u64;
        Ok(n)
    }
}
fn latest(client: &Client) -> Result<Option<Release>, String> {
    let platform = target()?;
    let response = fetch(client, &format!("stable/{platform}.json"), 20)?;
    if response.status() == StatusCode::NO_CONTENT {
        return Ok(None);
    }
    if response.status() != StatusCode::OK {
        return Err("社区更新清单暂不可用".into());
    }
    let mut buf = Vec::new();
    response
        .take((MAX_MANIFEST + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|_| NETWORK)?;
    Ok(check_manifest(&buf, TRUST_ROOT, platform, VERSION)?)
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Check {
    current_version: &'static str,
    release: Option<Release>,
}

#[tauri::command]
pub(crate) async fn check_desktop_update(window: tauri::WebviewWindow) -> Result<Check, String> {
    if window.label() != "main" {
        return Err("请从主窗口检查更新".into());
    }
    tauri::async_runtime::spawn_blocking(|| {
        Ok(Check {
            current_version: VERSION,
            release: latest(&client()?)?,
        })
    })
    .await
    .map_err(|_| "检查更新失败")?
}

#[tauri::command]
pub(crate) async fn install_desktop_update(
    window: tauri::WebviewWindow,
    expected: Release,
) -> Result<(), String> {
    if window.label() != "main" || cfg!(feature = "composer-diagnostic") {
        return Err("请从主窗口安装更新".into());
    }
    let app = window.app_handle().clone();
    tauri::async_runtime::spawn_blocking(move || install(&app, expected))
        .await
        .map_err(|_| "客户端更新失败")?
}
fn idle(app: &AppHandle) -> Result<(), String> {
    let mut activity = desktop_window::activity(app);
    // Our own download lock must not prevent the final preflight.
    activity.updating = false;
    if activity.can_interrupt() {
        Ok(())
    } else {
        Err(BUSY.into())
    }
}
fn install(app: &AppHandle, expected: Release) -> Result<(), String> {
    let _guard = InstallGuard::acquire()?;
    idle(app)?;
    let http = client()?;
    let release = latest(&http)?
        .filter(|r| r == &expected)
        .ok_or("可用版本已变化，请重新检查更新")?;
    let permission = if cfg!(target_os = "linux") {
        "安装 DEB 包时需要系统授权。"
    } else {
        ""
    };
    if !app
        .dialog()
        .message(format!(
            "从哈基米社区下载并安装 {}（{:.1} MB）？完成后将退出当前客户端。{permission}",
            release.version,
            release.size as f64 / 1_000_000.0
        ))
        .title("安装客户端更新")
        .buttons(MessageDialogButtons::OkCancelCustom(
            "下载并安装".into(),
            "取消".into(),
        ))
        .blocking_show()
    {
        return Err("已取消更新".into());
    }
    let response = PackageReader {
        client: &http,
        url: format!("{ORIGIN}{PREFIX}/packages/{}", release.file_name()),
        size: release.size,
        offset: 0,
        end: 0,
        body: None,
        deadline: std::time::Instant::now() + Duration::from_secs(1800),
    };
    let temp = tempfile::Builder::new()
        .prefix("hachimi-desktop-update-")
        .tempdir()
        .map_err(|_| "无法创建临时目录")?;
    let path = temp.path().join(release.file_name());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700))
            .map_err(|_| "无法保护更新目录")?;
    }
    let mut file = std::fs::File::create_new(&path).map_err(|_| "无法创建更新文件")?;
    INSTALLING.store(DOWNLOADING, Ordering::Release);
    let _ = app.emit_to("main", "desktop-update-progress", 0u64);
    let mut previous = Some(0);
    let downloaded = stream_package(response, &mut file, &release, |n| {
        let percent = 100 * n / release.size;
        if previous != Some(percent) {
            previous = Some(percent);
            let _ = app.emit_to("main", "desktop-update-progress", percent);
        }
    });
    // Exactly one of cancel and apply can win, even on the final byte.
    if !transition(DOWNLOADING, APPLYING) {
        return Err("已取消更新".into());
    }
    downloaded?;
    file.sync_all().map_err(|_| "无法保存更新文件")?;
    drop(file);
    let _exclusive = ADMISSION.try_write().map_err(|_| BUSY)?;
    idle(app)?;
    apply_package(app, &path, &release)?;
    // Keep duplicate install attempts out until the event loop exits.
    INSTALLING.store(HANDOFF, Ordering::Release);
    #[cfg(target_os = "linux")]
    app.request_restart();
    #[cfg(any(target_os = "macos", windows))]
    app.exit(0);
    Ok(())
}

#[cfg(target_os = "macos")]
fn apply_package(app: &AppHandle, archive: &Path, release: &Release) -> Result<(), String> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt, process::Command};
    const BAD: &str = "新版本签名、架构或应用标识不匹配，已保留原客户端";
    let current = std::env::current_exe().map_err(|_| BAD)?;
    let live = current
        .ancestors()
        .nth(3)
        .filter(|p| p.extension().is_some_and(|ext| ext == "app"))
        .ok_or("请先将正式签名的应用安装到应用程序目录")?;
    let parent = live.parent().ok_or(BAD)?;
    let stage = tempfile::Builder::new()
        .prefix(".hachimi-update-")
        .tempdir_in(parent)
        .map_err(|_| "没有客户端安装目录的写入权限，请检查应用位置")?;
    let candidate = stage.path().join("Hachimodock.app");
    // The signed digest covers the exact notarized DMG from release-manifest.json.
    let mount = stage.path().join("volume");
    std::fs::create_dir(&mount).map_err(|_| "无法创建安装卷挂载目录")?;
    if !Command::new("/usr/bin/hdiutil")
        .args([
            "attach",
            "-readonly",
            "-nobrowse",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(archive)
        .stdin(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("无法挂载更新包，原客户端未更改".into());
    }
    let copied = (|| -> Result<(), String> {
        let mut apps = std::fs::read_dir(&mount)
            .map_err(|_| BAD)?
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.file_type().is_ok_and(|t| t.is_dir())
                    && entry.path().extension().is_some_and(|e| e == "app")
            });
        let bundle = apps.next().ok_or(BAD)?;
        if apps.next().is_some() {
            return Err(BAD.into());
        }
        let status = Command::new("/usr/bin/ditto")
            .arg(bundle.path())
            .arg(&candidate)
            .status();
        if !status.is_ok_and(|s| s.success())
            || !candidate.symlink_metadata().is_ok_and(|m| m.is_dir())
        {
            return Err("更新包解压失败，已保留原客户端".into());
        }
        Ok(())
    })();
    if !Command::new("/usr/bin/hdiutil")
        .arg("detach")
        .arg(&mount)
        .status()
        .is_ok_and(|s| s.success())
    {
        // Do not traverse a volume which macOS still owns.
        let _ = stage.keep();
        return Err("无法卸载更新卷，请在访达中推出后重试".into());
    }
    copied?;
    let plist = candidate.join("Contents/Info.plist");
    let read = |name: &str| -> Result<String, String> {
        let output = Command::new("/usr/bin/plutil")
            .args(["-extract", name, "raw", "-o", "-"])
            .arg(&plist)
            .output()
            .map_err(|_| BAD)?;
        if !output.status.success() {
            return Err(BAD.into());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    };
    if read("CFBundleIdentifier")? != app.config().identifier
        || read("CFBundleShortVersionString")? != release.version
        || current.file_name().and_then(|s| s.to_str())
            != Some(read("CFBundleExecutable")?.as_str())
    {
        return Err(BAD.into());
    }
    // Our signed feed contains separate thin arm64 and x86_64 bundles.
    // Check the executable too, without assuming Xcode/lipo is installed.
    let executable = candidate
        .join("Contents/MacOS")
        .join(current.file_name().ok_or(BAD)?);
    let mut header = [0u8; 8];
    std::fs::File::open(executable)
        .and_then(|mut f| f.read_exact(&mut header))
        .map_err(|_| BAD)?;
    let cpu = match release.target.as_str() {
        "darwin-aarch64" => 0x0100000cu32,
        "darwin-x86_64" => 0x01000007u32,
        _ => return Err(BAD.into()),
    };
    if header[..4] != 0xfeedfacfu32.to_le_bytes() || header[4..] != cpu.to_le_bytes() {
        return Err(BAD.into());
    }
    let info = Command::new("/usr/bin/codesign")
        .args(["-d", "-r-"])
        .arg(live)
        .output()
        .map_err(|_| BAD)?;
    let report = format!(
        "{}\n{}",
        String::from_utf8_lossy(&info.stdout),
        String::from_utf8_lossy(&info.stderr)
    );
    let requirement = report
        .lines()
        .find_map(|s| s.strip_prefix("designated => "))
        .filter(|r| {
            r.contains("anchor apple generic")
                && r.contains("certificate")
                && r.contains(&app.config().identifier)
        })
        .ok_or(BAD)?;
    if !info.status.success()
        || !Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict", "-R"])
            .arg(format!("={requirement}"))
            .arg(&candidate)
            .status()
            .is_ok_and(|s| s.success())
    {
        return Err(BAD.into());
    }
    idle(app)?;
    let a = CString::new(candidate.as_os_str().as_bytes()).map_err(|_| BAD)?;
    let b = CString::new(live.as_os_str().as_bytes()).map_err(|_| BAD)?;
    // Both paths are NUL-terminated and on the installation volume. Failure
    // leaves the old bundle in place. Never delete it before the exchange.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err("无法原子替换应用，原客户端未被移除".into());
    }
    // Launch the validated bundle by its installed path. The new process waits
    // for the old journal lock to be released before running normal startup.
    let started = match Command::new(&current)
        .arg("--after-desktop-update")
        .arg(std::process::id().to_string())
        .spawn()
    {
        Err(_) => false,
        Ok(mut child) => {
            // A valid successor must still be waiting for this process at
            // this point. Catch loader failures that occur *after* exec.
            // Installation runs on a blocking worker, never the UI thread.
            std::thread::sleep(std::time::Duration::from_secs(1));
            match child.try_wait() {
                Ok(Some(_)) => false,
                Ok(None) => true,
                Err(_) => {
                    // Do not swap the files underneath an unobservable child.
                    let backup = stage.keep();
                    return Err(format!("无法确认新进程状态，旧版备份保留在 {}", backup.display()));
                }
            }
        }
    };
    if !started {
        if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
            let backup = stage.keep();
            return Err(format!("自动启动失败，旧版备份保留在 {}", backup.display()));
        }
        return Err("无法启动新版本，已恢复原客户端".into());
    }
    Ok(())
}

#[cfg(windows)]
fn apply_package(app: &AppHandle, path: &Path, _: &Release) -> Result<(), String> {
    // The existing per-user NSIS installer verifies its own full resource list
    // and chooses the upgrade directory. No URL, flag or path comes from JS.
    use std::process::Command;
    idle(app)?;
    Command::new(path)
        .spawn()
        .map_err(|_| "无法启动 Windows 安装程序")?;
    Ok(())
}
#[cfg(target_os = "linux")]
fn apply_package(app: &AppHandle, path: &Path, release: &Release) -> Result<(), String> {
    use std::process::Command;
    const INVALID: &str = "此更新仅适用于已安装的 HachimiDock amd64 DEB 版本";
    let installed = Command::new("/usr/bin/dpkg-query")
        .args([
            "--show",
            "--showformat=${Status} ${Version} ${Architecture}",
            "hachimodock",
        ])
        .output()
        .map_err(|_| INVALID)?;
    if !installed.status.success()
        || String::from_utf8_lossy(&installed.stdout)
            != format!("install ok installed {VERSION} amd64")
    {
        return Err(INVALID.into());
    }
    let installed_files = Command::new("/usr/bin/dpkg-query")
        .args(["--listfiles", "hachimodock"])
        .output()
        .map_err(|_| INVALID)?;
    let executable = std::env::current_exe().map_err(|_| INVALID)?;
    if !installed_files.status.success()
        || !String::from_utf8_lossy(&installed_files.stdout)
            .lines()
            .any(|file| Path::new(file) == executable)
    {
        return Err(INVALID.into());
    }
    for (field, expected) in [
        ("Package", "hachimodock"),
        ("Architecture", "amd64"),
        ("Version", release.version.as_str()),
    ] {
        let info = Command::new("/usr/bin/dpkg-deb")
            .arg("--field")
            .arg(path)
            .arg(field)
            .output()
            .map_err(|_| INVALID)?;
        if !info.status.success() || String::from_utf8_lossy(&info.stdout).trim() != expected {
            return Err(INVALID.into());
        }
    }
    idle(app)?;
    if !Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/dpkg", "--install"])
        .arg(path)
        .status()
        .is_ok_and(|s| s.success())
    {
        return Err("系统未完成安装，请检查授权和 DEB 依赖".into());
    }
    Ok(())
}
#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
fn apply_package(_: &AppHandle, _: &Path, _: &Release) -> Result<(), String> {
    Err("暂不支持在此平台安装".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_the_requested_signed_interval() {
        let ok = StatusCode::PARTIAL_CONTENT;
        assert!(valid_range(ok, Some(8), Some("bytes 4-11/12"), 4, 12, 12));
        for (code, size, range) in [
            (ok, Some(7), Some("bytes 4-11/12")),
            (StatusCode::OK, Some(8), Some("bytes 4-11/12")),
            (ok, Some(8), Some("bytes 0-7/12")),
            (ok, Some(8), Some("bytes 4-11/13")),
            (ok, Some(8), None),
        ] {
            assert!(!valid_range(code, size, range, 4, 12, 12));
        }
    }
    #[test]
    fn install_guard_excludes_a_second_caller_and_releases_on_failure() {
        let first = InstallGuard::acquire().unwrap();
        assert!(busy() && InstallGuard::acquire().is_err());
        assert!(!transition(DOWNLOADING, CANCELLED));
        assert!(transition(PREPARING, DOWNLOADING));
        assert!(transition(DOWNLOADING, CANCELLED));
        assert!(!transition(DOWNLOADING, APPLYING));
        drop(first);
        assert!(!busy() && !handing_off());
        let second = InstallGuard::acquire().unwrap();
        assert!(transition(PREPARING, DOWNLOADING));
        assert!(transition(DOWNLOADING, APPLYING));
        assert!(!transition(DOWNLOADING, CANCELLED));
        drop(second);
        assert!(!busy());
    }
}

#[test]
fn installation_admission_is_exclusive_and_recovers_after_apply_failure() {
    let gate = Admission::const_new(());
    let recording = gate.try_read().unwrap();
    let transfer = gate.try_read().unwrap();
    assert!(gate.try_write().is_err());
    drop(recording);
    assert!(gate.try_write().is_err());
    drop(transfer);
    let install = gate.try_write().unwrap();
    assert!(gate.try_read().is_err());
    drop(install);
    assert!(gate.try_read().is_ok());
}
