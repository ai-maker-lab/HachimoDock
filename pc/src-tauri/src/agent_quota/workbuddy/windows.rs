//! Windows transport for the same WBIPC account and billing protocol as macOS.
//! No shell, browser or login flow. Only the verified local client answers.
use super::{parse_discovery, pipe_policy, Discovery, Error, Result, LIMIT};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
};
use tokio::net::windows::named_pipe::NamedPipeClient;
use windows_sys::Win32::{
    Foundation::{
        LocalFree, ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, FILETIME, HANDLE, INVALID_HANDLE_VALUE,
        STILL_ACTIVE,
    },
    Security::{
        Authorization::{GetSecurityInfo, SE_FILE_OBJECT},
        GetLengthSid, GetTokenInformation, TokenSessionId, TokenUser, OWNER_SECURITY_INFORMATION,
        PSID, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER,
    },
    Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES, FILE_READ_DATA,
        FILE_SHARE_READ, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA, SECURITY_IDENTIFICATION,
        SYNCHRONIZE,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Pipes::GetNamedPipeServerProcessId,
        Threading::{
            GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, OpenProcess, OpenProcessToken,
            QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Host {
    pid: u32,
    created: u64,
    endpoint: FileIdentity,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileIdentity {
    volume: u32,
    index: u64,
    written: u64,
    size: u32,
}

fn ticks(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

// Only compare owner/session locally. No SID is retained in the quota cache.
#[derive(PartialEq)]
struct User {
    sid: Vec<u8>,
    session: u32,
}

// SAFETY: the caller keeps the OS-supplied token or descriptor alive.
unsafe fn sid_bytes(sid: PSID) -> Option<Vec<u8>> {
    if sid.is_null() {
        return None;
    }
    let len = unsafe { GetLengthSid(sid) };
    if !(1..=SECURITY_MAX_SID_SIZE).contains(&len) {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), len as usize) }.to_vec())
}

fn user(process: HANDLE) -> Option<User> {
    let mut token = null_mut();
    // SAFETY: process is a current pseudo-handle or a live queried process.
    // Both outputs are fixed size and aligned. TOKEN_USER points into buf.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let owned = OwnedHandle::from_raw_handle(token);
        let mut buf = [0usize; 32];
        let mut session = 0u32;
        let mut n = 0;
        if GetTokenInformation(
            owned.as_raw_handle(),
            TokenUser,
            buf.as_mut_ptr().cast(),
            std::mem::size_of_val(&buf) as u32,
            &mut n,
        ) == 0
            || n < size_of::<TOKEN_USER>() as u32
            || GetTokenInformation(
                owned.as_raw_handle(),
                TokenSessionId,
                (&mut session as *mut u32).cast(),
                size_of::<u32>() as u32,
                &mut n,
            ) == 0
            || n != size_of::<u32>() as u32
        {
            return None;
        }
        let sid = sid_bytes((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid)?;
        Some(User { sid, session })
    }
}

fn file_owner(file: &File) -> Option<Vec<u8>> {
    let mut owner = null_mut();
    let mut descriptor = null_mut();
    // SAFETY: owner is part of the returned descriptor. Copy before LocalFree.
    unsafe {
        if GetSecurityInfo(
            file.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        ) != 0
        {
            return None;
        }
        let result = sid_bytes(owner);
        LocalFree(descriptor);
        result
    }
}

pub(super) fn endpoint_file() -> Option<PathBuf> {
    let root = crate::workbuddy_config_dir(&crate::get_home_dir().ok()?).ok()?;
    let dir = root.join("wbipc");
    // Never resolve an environment override to a UNC share or a device path.
    if !root.is_absolute()
        || !matches!(root.components().next(),
        Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
    {
        return None;
    }
    for path in [&root, &dir] {
        let m = fs::symlink_metadata(path).ok()?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    Some(dir.join("endpoint.json"))
}

fn open_file(path: &Path, owner: &User) -> Option<(File, FileIdentity)> {
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    let m = file.metadata().ok()?;
    let mut details = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: details is writable, and file holds the opened handle.
    if !super::super::claude::safe_file(&m)
        || m.len() == 0
        || m.len() > LIMIT
        || unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut details) } == 0
        || details.nNumberOfLinks != 1
        || file_owner(&file)? != owner.sid
    {
        return None;
    }
    Some((
        file,
        FileIdentity {
            volume: details.dwVolumeSerialNumber,
            index: (details.nFileIndexHigh as u64) << 32 | details.nFileIndexLow as u64,
            written: ticks(details.ftLastWriteTime),
            size: m.len() as u32,
        },
    ))
}

// Only inspect executable names and parent IDs. No command lines or memory.
fn processes() -> Option<Vec<(u32, u32)>> {
    // SAFETY: snapshot ownership is transferred once. dwSize covers the whole
    // PROCESSENTRY32W. szExeFile is read only within its fixed capacity.
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw == INVALID_HANDLE_VALUE {
            return None;
        }
        let snap = OwnedHandle::from_raw_handle(raw);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap.as_raw_handle(), &mut entry);
        let mut rows = Vec::new();
        while ok != 0 {
            let n = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            // Both allowed filenames are ASCII. Avoid allocating strings for
            // unrelated processes on every heartbeat.
            if crate::workbuddy_paths::WINDOWS_IMAGES.iter().any(|image| {
                n == image.len()
                    && entry.szExeFile[..n]
                        .iter()
                        .zip(image.bytes())
                        .all(|(&a, b)| a <= 127 && (a as u8).eq_ignore_ascii_case(&b))
            }) {
                rows.push((entry.th32ProcessID, entry.th32ParentProcessID));
            }
            ok = Process32NextW(snap.as_raw_handle(), &mut entry);
        }
        Some(rows)
    }
}

fn process(pid: u32, owner: &User) -> Option<(u64, PathBuf)> {
    if pid < 2 {
        return None;
    }
    // SAFETY: only metadata queries on an owned process handle. Query path is
    // length-bounded and not interpreted as a command.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return None;
        }
        let process = OwnedHandle::from_raw_handle(raw);
        if user(process.as_raw_handle())?.ne(owner) {
            return None;
        }
        let mut code = 0;
        let mut times = [FILETIME::default(); 4];
        let [created, exited, kernel, cpu] = &mut times;
        let mut path = vec![0u16; 32768];
        let mut n = path.len() as u32;
        if GetProcessTimes(process.as_raw_handle(), created, exited, kernel, cpu) == 0
            || GetExitCodeProcess(process.as_raw_handle(), &mut code) == 0
            || code != STILL_ACTIVE as u32
            || QueryFullProcessImageNameW(process.as_raw_handle(), 0, path.as_mut_ptr(), &mut n)
                == 0
        {
            return None;
        }
        let path = PathBuf::from(OsString::from_wide(&path[..n as usize]));
        if !pipe_policy::image_name(path.file_name()?.to_str()?) {
            return None;
        }
        Some((ticks(*created), path))
    }
}

pub(crate) fn current() -> Option<Host> {
    probe_host().ok()
}

pub(super) fn probe_host() -> Result<Host> {
    let path = endpoint_file().ok_or(Error::EndpointUnavailable)?;
    let owner = user(unsafe { GetCurrentProcess() }).ok_or(Error::Authentication)?;
    let rows = processes().ok_or(Error::Offline)?;
    let mut roots = rows.iter().filter_map(|&(pid, parent)| {
        if rows.iter().any(|&(id, _)| id == parent) {
            return None;
        }
        let (created, _) = process(pid, &owner)?;
        Some((pid, created))
    });
    let (pid, created) = roots.next().ok_or(Error::Offline)?;
    if roots.next().is_some() {
        return Err(Error::AmbiguousHost);
    }
    let (_, endpoint) = open_file(&path, &owner).ok_or(Error::EndpointUnavailable)?;
    Ok(Host {
        pid,
        created,
        endpoint,
    })
}

pub(super) fn discovery(path: &Path, host: Host) -> Result<Discovery> {
    let owner = user(unsafe { GetCurrentProcess() }).ok_or(Error::Authentication)?;
    let (file, id) = open_file(path, &owner).ok_or(Error::Authentication)?;
    if id != host.endpoint {
        return Err(Error::Authentication);
    }
    parse_discovery(file)
}

fn verified_server(file: &File, host: Host) -> Option<()> {
    let mut peer = 0;
    // SAFETY: the connected pipe handle is borrowed and peer is writable.
    if unsafe { GetNamedPipeServerProcessId(file.as_raw_handle(), &mut peer) } == 0 {
        return None;
    }
    let owner = user(unsafe { GetCurrentProcess() })?;
    let (created, image) = process(host.pid, &owner)?;
    if created != host.created {
        return None;
    }
    let (started, actual) = process(peer, &owner)?;
    let (_, parent) = processes()?.into_iter().find(|&(pid, _)| pid == peer)?;
    pipe_policy::peer_matches(
        (host.pid, created, &image),
        (peer, started, &actual),
        parent,
    )
    .then_some(())
}

// Match the WorkBuddy SDK access mask. GENERIC_WRITE also requests permission
// to create pipe instances, which the host deliberately denies.
const ACCESS: u32 =
    FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES | SYNCHRONIZE;

pub(super) async fn connect(host: Host, endpoint: &str) -> Result<NamedPipeClient> {
    let path = pipe_policy::local_pipe(endpoint).ok_or(Error::Authentication)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .access_mode(ACCESS)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .open(path)
        .map_err(|e| match e.raw_os_error().map(|v| v as u32) {
            Some(ERROR_ACCESS_DENIED) => Error::Authentication,
            Some(ERROR_PIPE_BUSY) => Error::Busy,
            _ => Error::Offline,
        })?;
    verified_server(&file, host).ok_or(Error::Authentication)?;
    // SAFETY: the unique, overlapped pipe handle is consumed by Tokio.
    Ok(unsafe { NamedPipeClient::from_raw_handle(file.into_raw_handle()) }?)
}
