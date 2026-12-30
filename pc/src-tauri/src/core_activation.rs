//! macOS activation only. The USB journal owns the exclusive instance lock.
//! No arguments, URLs, file names, or authority are transferred to the core.
use sha2::{Digest, Sha256};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, Metadata},
    io::{self, ErrorKind, Read, Write},
    net::Shutdown,
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, FileTypeExt, MetadataExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

const PING: &[u8; 4] = b"HC1?";
const SHOW: &[u8; 4] = b"HC1!";
const ACK: &[u8; 4] = b"HC1+";
const TIMEOUT: Duration = Duration::from_millis(350);

fn uid() -> libc::uid_t {
    unsafe { libc::geteuid() }
}

fn directory() -> io::Result<PathBuf> {
    // Darwin's sun_path is only 104 bytes. Separate test profiles and users
    // without relying on inherited TMPDIR or putting HOME in the socket name.
    let home = crate::user_home::current().ok_or(ErrorKind::NotFound)?;
    if !home.is_absolute() || fs::symlink_metadata(&home)?.file_type().is_symlink() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let home = fs::canonicalize(home)?;
    let meta = fs::metadata(&home)?;
    if !meta.is_dir() || meta.uid() != uid() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let digest = format!("{:x}", Sha256::digest(home.as_os_str().as_bytes()));
    Ok(Path::new("/private/tmp").join(format!(".hachimi-{}-{}", uid(), &digest[..24])))
}

fn private(path: &Path, create: bool) -> io::Result<()> {
    if create {
        if let Err(e) = DirBuilder::new().mode(0o700).create(path) {
            if e.kind() != ErrorKind::AlreadyExists {
                return Err(e);
            }
        }
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.uid() != uid() || meta.mode() & 0o7777 != 0o700 {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(())
}

fn owned_socket(path: &Path) -> Option<Metadata> {
    let m = fs::symlink_metadata(path).ok()?;
    (m.file_type().is_socket() && m.uid() == uid() && m.nlink() == 1 && m.mode() & 0o022 == 0)
        .then_some(m)
}

fn executable(pid: libc::pid_t) -> Option<OsString> {
    let mut buf = [0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let size = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if size <= 0 {
        return None;
    }
    let end = buf.iter().position(|&b| b == 0)?;
    Some(
        Path::new(OsStr::from_bytes(&buf[..end]))
            .file_name()?
            .to_owned(),
    )
}

fn peer(stream: &UnixStream, expected: Option<libc::pid_t>) -> io::Result<()> {
    let fd = stream.as_raw_fd();
    let (mut user, mut group) = (0, 0);
    // These credentials come from the kernel, never from the incoming frame.
    if unsafe { libc::getpeereid(fd, &mut user, &mut group) } != 0 || user != uid() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    if let Some(expected) = expected {
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of_val(&pid) as libc::socklen_t;
        let result = unsafe {
            libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&mut pid as *mut libc::pid_t).cast(),
                &mut len,
            )
        };
        if result != 0 || len as usize != std::mem::size_of_val(&pid) || pid != expected {
            return Err(ErrorKind::PermissionDenied.into());
        }
    }
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))
}

fn endpoint(name: &OsStr) -> Option<libc::pid_t> {
    let (pid, nonce) = name.to_str()?.strip_prefix("ui1-")?.split_once('-')?;
    let id = pid.parse::<libc::pid_t>().ok()?;
    (id > 1
        && id.to_string() == pid
        && nonce.len() == 16
        && nonce.bytes().all(|b| b.is_ascii_hexdigit()))
    .then_some(id)
}

fn notify(path: &Path, pid: libc::pid_t, show: bool, binary: &OsStr) -> io::Result<bool> {
    let mut client = UnixStream::connect(path)?;
    peer(&client, Some(pid))?;
    if executable(pid).as_deref() != Some(binary) {
        return Ok(false);
    }
    client.write_all(if show { SHOW } else { PING })?;
    client.shutdown(Shutdown::Write)?;
    let mut ack = [0; 4];
    client.read_exact(&mut ack)?;
    Ok(&ack == ACK)
}

fn signal_in(dir: &Path, show: bool, binary: &OsStr) -> io::Result<bool> {
    private(dir, false)?;
    for item in fs::read_dir(dir)? {
        let item = item?;
        let Some(pid) = endpoint(&item.file_name()) else {
            continue;
        };
        if owned_socket(&item.path()).is_some()
            && executable(pid).as_deref() == Some(binary)
            && notify(&item.path(), pid, show, binary).unwrap_or(false)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn signal(show: bool) -> bool {
    directory()
        .and_then(|dir| signal_in(&dir, show, OsStr::new("hachimi-core")))
        .unwrap_or(false)
}

fn bind(dir: &Path) -> io::Result<UnixListener> {
    private(dir, true)?;
    // Only the journal owner can reap. Never replace an existing filesystem
    // entry to bind. Ambiguous or live endpoints are left untouched.
    for item in fs::read_dir(dir)? {
        let item = item?;
        let Some(pid) = endpoint(&item.file_name()) else {
            continue;
        };
        let path = item.path();
        let Some(before) = owned_socket(&path) else {
            continue;
        };
        if unsafe { libc::kill(pid, 0) } == -1
            && io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
            && UnixStream::connect(&path).is_err_and(|e| e.kind() == ErrorKind::ConnectionRefused)
            && owned_socket(&path)
                .is_some_and(|m| m.dev() == before.dev() && m.ino() == before.ino())
        {
            let _ = fs::remove_file(path);
        }
    }
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let path = dir.join(format!("ui1-{}-{}", std::process::id(), &nonce[..16]));
    let listener = UnixListener::bind(&path)?;
    if owned_socket(&path).is_none() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    Ok(listener)
}

fn receive(mut socket: UnixStream, show: impl FnOnce() -> bool) -> io::Result<()> {
    peer(&socket, None)?;
    let mut frame = [0; 4];
    socket.read_exact(&mut frame)?;
    if socket.read(&mut [0])? != 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    if &frame == PING || (&frame == SHOW && show()) {
        return socket.write_all(ACK);
    }
    Err(ErrorKind::InvalidData.into())
}

pub(crate) fn listen(app: tauri::AppHandle) -> io::Result<()> {
    let listener = bind(&directory()?)?;
    thread::Builder::new()
        .name("core-activation".into())
        .spawn(move || {
            for incoming in listener.incoming() {
                match incoming {
                    Ok(socket) => {
                        let _ = receive(socket, || {
                            let handle = app.clone();
                            app.run_on_main_thread(move || {
                                crate::desktop_window::show_main(&handle)
                            })
                            .is_ok()
                        });
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(_) => thread::sleep(Duration::from_millis(200)),
                }
            }
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::{symlink, PermissionsExt},
        time::Instant,
    };

    fn fixture() -> (tempfile::TempDir, PathBuf) {
        let temp = tempfile::tempdir_in("/private/tmp").unwrap();
        let dir = temp.path().join("core");
        (temp, dir)
    }

    #[test]
    fn real_local_peer_distinguishes_probe_and_activation() {
        let (_temp, dir) = fixture();
        let listener = bind(&dir).unwrap();
        listener.set_nonblocking(true).unwrap();
        let server = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            let mut actions = Vec::new();
            while actions.len() < 2 && Instant::now() < deadline {
                match listener.accept() {
                    Ok((socket, _)) => {
                        socket.set_nonblocking(false).unwrap();
                        let mut shown = false;
                        receive(socket, || {
                            shown = true;
                            true
                        })
                        .unwrap();
                        actions.push(shown);
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2))
                    }
                    Err(e) => panic!("activation fixture: {e}"),
                }
            }
            actions
        });
        let binary = executable(std::process::id() as libc::pid_t).unwrap();
        assert!(!signal_in(&dir, true, OsStr::new("other-binary")).unwrap());
        assert!(signal_in(&dir, false, &binary).unwrap());
        assert!(signal_in(&dir, true, &binary).unwrap());
        assert_eq!(server.join().unwrap(), vec![false, true]);
        assert!(!signal_in(&dir, true, &binary).unwrap());
    }

    #[test]
    fn additional_bytes_and_unknown_frames_cannot_show_the_window() {
        let (_temp, dir) = fixture();
        let listener = bind(&dir).unwrap();
        let path = listener.local_addr().unwrap();
        for data in [
            b"HC1!/path".as_slice(),
            b"HC1!",
            b"HC1",
            b"quit",
            b"HC1?extra",
        ] {
            let mut client = UnixStream::connect(path.as_pathname().unwrap()).unwrap();
            client.write_all(data).unwrap();
            client.shutdown(Shutdown::Write).unwrap();
            let (stream, _) = listener.accept().unwrap();
            let mut invoked = false;
            // Scheduling failure must not produce a successful ACK either.
            assert!(receive(stream, || {
                invoked = true;
                false
            })
            .is_err());
            assert_eq!(invoked, data == SHOW);
        }
    }

    #[test]
    fn stale_socket_never_requires_replacing_an_unrecognized_entry() {
        let (_temp, dir) = fixture();
        private(&dir, true).unwrap();
        let stale = dir.join("ui1-2147483647-aaaaaaaaaaaaaaaa");
        drop(UnixListener::bind(&stale).unwrap());
        let other = dir.join("other.sock");
        drop(UnixListener::bind(&other).unwrap());
        let regular = dir.join("ui1-2147483647-bbbbbbbbbbbbbbbb");
        fs::write(&regular, b"keep").unwrap();
        let alias = dir.join("ui1-2147483647-cccccccccccccccc");
        symlink(&regular, &alias).unwrap();
        let listener = bind(&dir).unwrap();
        assert_ne!(
            listener.local_addr().unwrap().as_pathname(),
            Some(stale.as_path())
        );
        assert!(owned_socket(&other).is_some());
        assert!(fs::symlink_metadata(&alias)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(regular).unwrap(), b"keep");
    }

    #[test]
    fn ambiguous_directories_are_rejected_without_chmod() {
        let (temp, dir) = fixture();
        assert_eq!(
            private(&dir, false).unwrap_err().kind(),
            ErrorKind::NotFound
        );
        let elsewhere = temp.path().join("elsewhere");
        private(&elsewhere, true).unwrap();
        symlink(&elsewhere, &dir).unwrap();
        assert_eq!(bind(&dir).unwrap_err().kind(), ErrorKind::PermissionDenied);
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
        fs::set_permissions(&elsewhere, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            bind(&elsewhere).unwrap_err().kind(),
            ErrorKind::PermissionDenied
        );
        assert_eq!(fs::metadata(elsewhere).unwrap().mode() & 0o777, 0o755);
    }
}
