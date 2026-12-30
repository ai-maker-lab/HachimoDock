//! Platform directory change notifications shared by the bridge and quota broker.
pub(crate) use platform::Watch;

#[cfg(target_os = "macos")]
mod platform {
    use std::{
        fs::{File, OpenOptions},
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::fs::OpenOptionsExt,
        },
        path::Path,
        time::Duration,
    };
    pub(crate) struct Watch {
        queue: OwnedFd,
        _directory: File,
    }
    impl Watch {
        pub(crate) fn open(path: &Path) -> Option<Self> {
            let directory = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_EVTONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW)
                .open(path)
                .ok()?;
            let fd = unsafe { libc::kqueue() };
            if fd < 0 {
                return None;
            }
            // SAFETY: the new descriptor is exclusively owned by this Watch.
            let queue = unsafe { OwnedFd::from_raw_fd(fd) };
            if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
                return None;
            }
            let change = libc::kevent {
                ident: directory.as_raw_fd() as _,
                filter: libc::EVFILT_VNODE,
                flags: libc::EV_ADD | libc::EV_CLEAR,
                fflags: libc::NOTE_WRITE
                    | libc::NOTE_RENAME
                    | libc::NOTE_DELETE
                    | libc::NOTE_REVOKE,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            // Both descriptors remain open for the lifetime of the registration.
            if unsafe { libc::kevent(fd, &change, 1, std::ptr::null_mut(), 0, std::ptr::null()) }
                != 0
            {
                return None;
            }
            Some(Self {
                queue,
                _directory: directory,
            })
        }
        pub(crate) fn wait(&mut self, timeout: Duration) -> Option<bool> {
            let timeout = libc::timespec {
                tv_sec: timeout.as_secs() as _,
                tv_nsec: timeout.subsec_nanos() as _,
            };
            let mut event = std::mem::MaybeUninit::<libc::kevent>::uninit();
            match unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    std::ptr::null(),
                    0,
                    event.as_mut_ptr(),
                    1,
                    &timeout,
                )
            } {
                0 => Some(false),
                1 => {
                    // SAFETY: kevent returned one initialized event.
                    let event = unsafe { event.assume_init() };
                    if event.flags & (libc::EV_ERROR | libc::EV_EOF) != 0
                        || event.fflags
                            & (libc::NOTE_RENAME | libc::NOTE_REVOKE | libc::NOTE_DELETE)
                            != 0
                    {
                        return None;
                    }
                    Some(true)
                }
                _ => None,
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use std::{os::windows::ffi::OsStrExt, path::Path, time::Duration};
    use windows_sys::Win32::{
        Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Storage::FileSystem::{
            FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
        },
        System::Threading::WaitForSingleObject,
    };
    pub(crate) struct Watch(HANDLE);
    // SAFETY: the handle is exclusively owned, has no thread affinity and
    // is only waited/rearmed through a mutable reference on one worker.
    unsafe impl Send for Watch {}
    impl Watch {
        pub(crate) fn open(path: &Path) -> Option<Self> {
            let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            let handle = unsafe {
                FindFirstChangeNotificationW(
                    path.as_ptr(),
                    0,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                )
            };
            if handle == INVALID_HANDLE_VALUE || handle.is_null() {
                return None;
            }
            Some(Self(handle))
        }
        pub(crate) fn wait(&mut self, timeout: Duration) -> Option<bool> {
            match unsafe { WaitForSingleObject(self.0, timeout.as_millis() as u32) } {
                WAIT_OBJECT_0 if unsafe { FindNextChangeNotification(self.0) } != 0 => Some(true),
                WAIT_TIMEOUT => Some(false),
                _ => None,
            }
        }
    }
    impl Drop for Watch {
        fn drop(&mut self) {
            unsafe {
                FindCloseChangeNotification(self.0);
            }
        }
    }
}
