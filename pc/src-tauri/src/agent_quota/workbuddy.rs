//! WorkBuddy desktop quota provider. No renderer, browser or accessibility
//! dependency. The local capability authenticates one short, mutually verified
//! connection; WorkBuddy owns the logged-in account and all network traffic.
mod billing;
mod ipc;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{connect, discovery, endpoint_file};
#[cfg(windows)]
pub(super) use windows::{current, Host};

#[cfg(target_os = "macos")]
use objc2_app_kit::NSRunningApplication;
#[cfg(target_os = "macos")]
use objc2_foundation::NSString;
use serde::Deserialize;
use serde_json::Value;
#[cfg(target_os = "macos")]
use std::{
    fs,
    os::unix::{
        fs::{FileTypeExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
};
use std::{io::Read, time::Duration};
#[cfg(target_os = "macos")]
use tokio::net::UnixStream;
use tokio::time::{timeout_at, Instant};
use zeroize::{Zeroize, Zeroizing};

const SOURCE: &str = "WorkBuddy · 客户端积分";
const LIMIT: u64 = 4096;

#[derive(Debug, PartialEq)]
enum Error {
    Offline,
    #[cfg(any(windows, test))]
    EndpointUnavailable,
    #[cfg(any(windows, test))]
    AmbiguousHost,
    Authentication,
    ServiceDenied,
    Timeout,
    Protocol,
    Busy,
    DetailUnavailable,
    NoPlan,
}
type Result<T> = std::result::Result<T, Error>;
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::Offline
    }
}

#[derive(Deserialize)]
struct Discovery {
    endpoint: String,
    ticket: String,
}
impl Drop for Discovery {
    fn drop(&mut self) {
        self.ticket.zeroize();
    }
}

fn parse_discovery(file: impl Read) -> Result<Discovery> {
    let mut buf = Zeroizing::new(Vec::new());
    file.take(LIMIT + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > LIMIT {
        return Err(Error::Protocol);
    }
    let info: Discovery = serde_json::from_slice(&buf).map_err(|_| Error::Protocol)?;
    if info.ticket.is_empty() || info.ticket.len() > 1024 {
        return Err(Error::Authentication);
    }
    Ok(info)
}

// Key a cache entry by host lifetime, never by a secret or user identifier.
#[cfg(target_os = "macos")]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Host {
    pid: libc::pid_t,
    dev: u64,
    inode: u64,
    modified: (i64, i64),
}
#[cfg(target_os = "macos")]
impl Host {
    fn from_meta(pid: libc::pid_t, m: &fs::Metadata) -> Option<Self> {
        (super::claude::safe_file(m) && m.len() <= LIMIT).then_some(Self {
            pid,
            dev: m.dev(),
            inode: m.ino(),
            modified: (m.mtime(), m.mtime_nsec()),
        })
    }
}
#[cfg(target_os = "macos")]
fn endpoint_file() -> Option<PathBuf> {
    let root = crate::workbuddy_config_dir(&crate::get_home_dir().ok()?).ok()?;
    let dir = root.join("wbipc");
    for path in [&root, &dir] {
        let m = fs::symlink_metadata(path).ok()?;
        if !path.is_absolute()
            || !m.is_dir()
            || m.mode() & 0o022 != 0
            || m.uid() != unsafe { libc::geteuid() }
        {
            return None;
        }
    }
    Some(dir.join("endpoint.json"))
}
pub(super) fn watch_dir() -> Option<std::path::PathBuf> {
    Some(endpoint_file()?.parent()?.to_path_buf())
}
#[cfg(target_os = "macos")]
pub(super) fn current() -> Option<Host> {
    let meta = fs::symlink_metadata(endpoint_file()?).ok()?;
    objc2::rc::autoreleasepool(|_| {
        let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(
            &NSString::from_str("com.tencent.workbuddy.mac"),
        );
        if apps.count() != 1 {
            return None;
        }
        let app = apps.objectAtIndex(0);
        let pid = app.processIdentifier();
        if pid <= 1 || app.isTerminated() {
            return None;
        }
        Host::from_meta(pid, &meta)
    })
}
#[cfg(target_os = "macos")]
fn discovery(path: &Path, host: Host) -> Result<Discovery> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if Host::from_meta(host.pid, &file.metadata()?) != Some(host) {
        return Err(Error::Authentication);
    }
    let info = parse_discovery(file)?;
    let addr = Path::new(&info.endpoint);
    if !addr.is_absolute() || info.endpoint.len() > 103 {
        return Err(Error::Authentication);
    }
    let m = fs::symlink_metadata(addr)?;
    if !m.file_type().is_socket() || m.uid() != unsafe { libc::geteuid() } {
        return Err(Error::Authentication);
    }
    Ok(info)
}

// WorkBuddy 5.13 hosts WBIPC in a direct child running the same executable.
// Never trust a sibling, another copy, or an unrelated Electron process.
#[cfg(target_os = "macos")]
fn process_path(pid: libc::pid_t) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let mut bytes = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer has the advertised capacity and is read only on success.
    if unsafe { libc::proc_pidpath(pid, bytes.as_mut_ptr().cast(), bytes.len() as u32) } <= 0 {
        return None;
    }
    let end = bytes.iter().position(|b| *b == 0)?;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&bytes[..end])))
}
#[cfg(target_os = "macos")]
fn service_process(main: libc::pid_t, peer: libc::pid_t) -> bool {
    if main <= 1 || peer <= 1 {
        return false;
    }
    let Some(path) = process_path(main) else {
        return false;
    };
    if ![
        "WorkBuddy.app/Contents/MacOS/Electron",
        "WorkBuddy.app/Contents/MacOS/WorkBuddy",
        "WorkBuddy-app.app/Contents/MacOS/WorkBuddy-app",
    ]
    .iter()
    .any(|suffix| path.ends_with(suffix))
    {
        return false;
    }
    if main == peer {
        return true;
    }
    let mut buf = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // SAFETY: proc_pidinfo fills a proc_bsdinfo, verified by the returned size.
    unsafe {
        if libc::proc_pidinfo(
            peer,
            libc::PROC_PIDTBSDINFO,
            0,
            buf.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return false;
        }
        let info = buf.assume_init();
        info.pbi_pid == peer as u32
            && info.pbi_ppid == main as u32
            && info.pbi_uid == libc::geteuid()
            && process_path(peer).as_ref() == Some(&path)
    }
}

#[cfg(target_os = "macos")]
fn check_peer(sock: &UnixStream, pid: libc::pid_t) -> Result<()> {
    let fd = sock.as_raw_fd();
    let (mut uid, mut gid) = (0, 0);
    let mut peer: libc::pid_t = 0;
    let mut len = std::mem::size_of_val(&peer) as libc::socklen_t;
    // SAFETY: sock owns the fd during both calls, with correctly sized outputs.
    let ok = unsafe {
        libc::getpeereid(fd, &mut uid, &mut gid) == 0
            && uid == libc::geteuid()
            && libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&mut peer as *mut libc::pid_t).cast(),
                &mut len,
            ) == 0
    };
    if !ok || len as usize != std::mem::size_of_val(&peer) || !service_process(pid, peer) {
        return Err(Error::Authentication);
    }
    Ok(())
}

#[cfg(target_os = "macos")]
async fn connect(host: Host, endpoint: &str) -> Result<UnixStream> {
    let sock = UnixStream::connect(endpoint).await?;
    check_peer(&sock, host.pid)?;
    Ok(sock)
}

async fn collect(host: Host, info: Discovery) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let (session, summary) = timeout_at(deadline, async {
        let sock = connect(host, &info.endpoint).await?;
        let mut session = ipc::Session::bind(sock, info).await?;
        let summary = session.summary().await?;
        Ok::<_, Error>((session, summary))
    })
    .await
    .map_err(|_| Error::Timeout)??;
    with_optional_dates(session, summary, deadline).await
}

// Keep the verified base amount when optional package dates exceed the same
// ten-second budget. Do not start another request after a timed-out frame.
async fn with_optional_dates<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut session: ipc::Session<S>,
    summary: Value,
    deadline: Instant,
) -> Result<Value> {
    let now = crate::current_timestamp_ms();
    let (mut free, mut paid) = (None, None);
    for (is_paid, params) in billing::detail_requests(&summary, now) {
        // Dates are optional. A revoked or untrusted session invalidates
        // everything, whereas a delayed package list can omit the date.
        let begin = Instant::now();
        if begin >= deadline {
            break;
        }
        let until = deadline.min(begin + Duration::from_secs(2));
        match timeout_at(until, session.details(is_paid, params)).await {
            Ok(Ok(data)) => {
                if is_paid {
                    paid = Some(data)
                } else {
                    free = Some(data)
                }
            }
            Err(_) | Ok(Err(Error::DetailUnavailable | Error::Busy)) => break,
            Ok(Err(e)) => return Err(e),
        }
    }
    billing::project(&summary, free.as_ref(), paid.as_ref(), now).ok_or(Error::NoPlan)
}

fn fetch() -> Result<Value> {
    #[cfg(windows)]
    let host = windows::probe_host()?;
    #[cfg(target_os = "macos")]
    let host = current().ok_or(Error::Offline)?;
    let info = discovery(&endpoint_file().ok_or(Error::Offline)?, host)?;
    let value = tauri::async_runtime::block_on(collect(host, info))?;
    if current() != Some(host) {
        return Err(Error::Offline);
    }
    Ok(value)
}
pub(super) fn read() -> Value {
    fetch().unwrap_or_else(unavailable)
}

fn unavailable(err: Error) -> Value {
    // Only static categories reach the UI. Never forward endpoint names,
    // the provider response, a user name, or a raw OS error.
    let why = match err {
        Error::Offline => "暂未连接到 WorkBuddy，客户端运行后会自动重试。",
        #[cfg(any(windows, test))]
        Error::EndpointUnavailable => "暂时无法读取 WorkBuddy 本地接口信息，稍后自动重试。",
        #[cfg(any(windows, test))]
        Error::AmbiguousHost => "检测到多个 WorkBuddy 实例，暂时无法确认积分来源。",
        Error::Authentication => "WorkBuddy 本地连接暂未通过验证，稍后自动重试。",
        Error::ServiceDenied => "WorkBuddy 积分服务拒绝了本次查询，稍后自动重试。",
        Error::Timeout => "WorkBuddy 积分查询超时，稍后自动重试。",
        Error::Busy => "WorkBuddy 查询繁忙，稍后自动重试。",
        Error::NoPlan => "当前账号暂无可核实的基础积分额度。",
        Error::DetailUnavailable | Error::Protocol => {
            "WorkBuddy 暂未提供可用的积分数据，稍后自动重试。"
        }
    };
    let mut row = super::unavailable(SOURCE, why);
    if matches!(err, Error::Authentication | Error::ServiceDenied | Error::Busy | Error::NoPlan) {
        row["providerCooldown"] = Value::Bool(true);
    }
    row
}

#[cfg(any(windows, test))]
mod pipe_policy;
#[cfg(test)]
mod tests;
