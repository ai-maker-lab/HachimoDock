//! Keep the original per-user Startup item (and Windows' enable/disable
//! preference for its filename). Login and a normal launch share one owner.
use std::{fs, io, io::Write, path::Path};

fn login_command(exe: &str) -> String {
    // Batch expansion of % is active inside quotes. Delayed ! expansion must
    // also be disabled before reading the line containing the executable.
    format!("@echo off\r\nsetlocal DisableDelayedExpansion\r\nchcp 65001 >nul\r\nstart \"\" \"{}\" --bridge-login\r\n", exe.replace('%', "%%"))
}

fn legacy_command(launcher: &Path) -> String {
    format!("@echo off\r\nstart \"\" /min powershell.exe -NoProfile -ExecutionPolicy Bypass -WindowStyle Hidden -File \"{}\"\r\n", launcher.display())
}

fn plain_file(meta: &fs::Metadata, limit: u64) -> bool {
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(meta) & 0x400 != 0 {
        return false;
    }
    meta.is_file() && meta.len() <= limit
}

// All installs share the legacy script path, so its filename alone cannot
// identify the owner. Apply the same check as installer/windows/remove-login.ps1.
fn legacy_owned(launcher: &Path, exe: &str) -> io::Result<bool> {
    let Some((install, _)) = exe.rsplit_once('\\') else {
        return Ok(false);
    };
    match fs::symlink_metadata(launcher) {
        Ok(meta) if plain_file(&meta, 262_144) => (),
        Ok(_) => return Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    let needle = format!(
        r"$nodePath = '{}\bridge\runtime\node.exe'",
        install.replace('\'', "''")
    );
    let text = fs::read_to_string(launcher)?;
    Ok(text.lines().any(|line| line.eq_ignore_ascii_case(&needle))
        && text
            .lines()
            .any(|line| line == "$env:PET_MANAGER_MANAGED_BRIDGE = '1'"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Missing,
    Current,
    Legacy,
    Conflict,
}

fn plain_parents(path: &Path) -> io::Result<bool> {
    for parent in path.ancestors().skip(1) {
        let meta = match fs::symlink_metadata(parent) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
            Ok(meta) => meta,
        };
        if !meta.is_dir() {
            return Ok(false);
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

fn inspect(path: &Path, exe: &str, launcher: &Path) -> io::Result<Item> {
    if !path.is_absolute() || !plain_parents(path)? {
        return Ok(Item::Conflict);
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if plain_file(&meta, 32_768) => (),
        Ok(_) => return Ok(Item::Conflict),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Item::Missing),
        Err(e) => return Err(e),
    }
    let actual = fs::read(path)?;
    if actual == login_command(exe).as_bytes() {
        Ok(Item::Current)
    } else if actual == legacy_command(launcher).as_bytes()
        && plain_parents(launcher)?
        && legacy_owned(launcher, exe)?
    {
        Ok(Item::Legacy)
    } else {
        Ok(Item::Conflict)
    }
}

fn update_item(
    path: &Path,
    exe: &str,
    launcher: &Path,
    enable: bool,
    explicit: bool,
) -> io::Result<bool> {
    let current = inspect(path, exe, launcher)?;
    match current {
        Item::Conflict => return Ok(false),
        // A missing item is also an explicit opt-out. Never recreate it as
        // a side effect of reconnecting a device or restarting the bridge.
        Item::Missing if !explicit || !enable => return Ok(false),
        Item::Current if enable => return Ok(true),
        _ => {}
    }
    if !enable {
        if inspect(path, exe, launcher)? == current {
            fs::remove_file(path)?;
        }
        return Ok(false);
    }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    staged.write_all(login_command(exe).as_bytes())?;
    staged.as_file().sync_all()?;
    if current == Item::Legacy {
        if inspect(path, exe, launcher)? != Item::Legacy {
            return Ok(false);
        }
        staged.persist(path)?;
    } else {
        staged.persist_noclobber(path)?;
    }
    Ok(true)
}

#[cfg(windows)]
pub(super) fn update(paths: &super::BridgeRuntimePaths, enable: bool) -> Result<bool, String> {
    let Some(item) = &paths.launch_agent_path else {
        return Ok(false);
    };
    let exe = super::child_process_path(&std::env::current_exe().map_err(|e| e.to_string())?);
    update_item(
        item,
        exe.to_str().ok_or("应用路径无效")?,
        &super::windows_bridge_launch_script_path(paths),
        enable,
        false,
    )
    .map_err(|_| "无法更新登录启动项".to_owned())
}

#[cfg(windows)]
fn registered_install(exe: &Path) -> bool {
    use winreg::{
        enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WOW64_64KEY},
        RegKey,
    };
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\com.petmanager.desktop",
        KEY_READ | KEY_WOW64_64KEY,
    ) else {
        return false;
    };
    let Ok(dir): Result<String, _> = key.get_value("InstallLocation") else {
        return false;
    };
    let root = Path::new(&dir);
    root.is_absolute()
        && !dir.chars().any(|c| c.is_control() || c == '"')
        && plain_parents(exe).unwrap_or(false)
        && fs::symlink_metadata(exe).is_ok_and(|m| plain_file(&m, u64::MAX))
        && fs::canonicalize(exe).is_ok_and(|actual| {
            fs::canonicalize(root.join("Hachimodock.exe"))
                .is_ok_and(|installed| actual == installed)
        })
}

#[cfg(windows)]
pub(super) fn configure(change: Option<bool>) -> Result<super::desktop_login::Status, String> {
    use super::desktop_login::{Status, CONFLICT, UNAVAILABLE};
    let path = super::resolve_launch_agent_path()?.ok_or(UNAVAILABLE)?;
    let config = super::get_bridge_profile_path()?;
    let launcher = config
        .parent()
        .ok_or(UNAVAILABLE)?
        .join(super::BRIDGE_WINDOWS_LAUNCH_SCRIPT_FILE_NAME);
    let exe = super::child_process_path(&std::env::current_exe().map_err(|_| UNAVAILABLE)?);
    let name = exe.to_str().ok_or(UNAVAILABLE)?;
    let read = || inspect(&path, name, &launcher).map_err(|_| UNAVAILABLE);
    let current = read()?;
    if current == Item::Conflict {
        return Ok(Status::blocked(CONFLICT));
    }
    if change == Some(true) || (current == Item::Missing && change.is_none()) {
        if !registered_install(&exe) {
            return Ok(Status::blocked(
                "请在已安装的 Hachimodock 客户端中开启此选项。",
            ));
        }
        if !has_device()? {
            return Ok(Status::blocked(
                "请先绑定或配对设备，再开启登录时后台运行。",
            ));
        }
    }
    if let Some(enabled) = change {
        update_item(&path, name, &launcher, enabled, true).map_err(|_| UNAVAILABLE)?;
    }
    match read()? {
        Item::Conflict => Ok(Status::blocked(CONFLICT)),
        Item::Missing => Ok(Status::ready(
            false,
            "未添加登录项。重新连接设备不会自动开启。",
        )),
        Item::Current | Item::Legacy => Ok(Status::ready(
            true,
            "已添加登录项。需保留设备绑定，并在 Windows 启动应用中允许此项。",
        )),
    }
}

#[cfg(windows)]
pub(super) fn has_device() -> Result<bool, String> {
    let bindings = super::load_device_bindings_inner(&super::device_bindings_path()?)?;
    Ok(bindings
        .iter()
        .any(|b| !super::is_preview_board_device_id(&b.board_device_id))
        || super::lan_agent::has_pairing_record()?)
}

#[cfg(windows)]
pub(super) fn retire_if_unbound() -> Result<(), String> {
    let _guard = super::bridge_runtime_lifecycle_lock()
        .lock()
        .map_err(|_| "Bridge 生命周期锁异常")?;
    if !has_device()? {
        update(
            &super::resolve_bridge_runtime_paths(&super::get_bridge_profile_path()?)?,
            false,
        )?;
    }
    Ok(())
}

#[cfg(windows)]
pub(super) mod instance {
    use sha2::{Digest, Sha256};
    use std::{
        io,
        os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    };
    use windows_sys::Win32::{
        Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_OBJECT_0},
        System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE},
    };

    pub(crate) fn storage_error() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let title = wide("Hachimodock 启动未完成");
        let body = wide("无法独占设备传输记录。请检查托盘中是否已有应用在运行，以及当前用户的数据目录是否可写。");
        // Setup has no running Tauri event loop for a blocking plugin dialog.
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                body.as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }

    // All releases share the first event and the device journal. Only a matching
    // build may be activated silently. Older releases have no build marker.
    pub(crate) struct Owner {
        _build: OwnedHandle,
        show: OwnedHandle,
    }

    impl Owner {
        fn wait_for_show(&self) -> bool {
            unsafe { WaitForSingleObject(self.show.as_raw_handle(), INFINITE) == WAIT_OBJECT_0 }
        }
    }

    pub(crate) fn claim(background: bool) -> io::Result<Option<Owner>> {
        let home = super::super::get_home_dir().map_err(io::Error::other)?;
        let digest = Sha256::digest(home.to_string_lossy().to_lowercase().as_bytes());
        let name = format!(r"Local\com.petmanager.desktop.show.{digest:x}");
        open(&name, background, retry_conflict)
    }

    fn retry_conflict() -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            MessageBoxW, IDRETRY, MB_ICONINFORMATION, MB_RETRYCANCEL,
        };
        let title = wide("HachimoDock 已在运行");
        let message = wide(concat!(
            "已有其他版本的 HachimoDock 正在运行。要启动 v",
            env!("CARGO_PKG_VERSION"),
            "，请先在任务栏右下角的系统托盘中退出 HachimoDock，再点击「重试」。关闭窗口后应用仍会在后台运行。"
        ));
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                message.as_ptr(),
                title.as_ptr(),
                MB_RETRYCANCEL | MB_ICONINFORMATION,
            ) == IDRETRY
        }
    }

    fn wide(name: &str) -> Vec<u16> {
        name.encode_utf16().chain(Some(0)).collect()
    }

    fn create_event(name: &[u16]) -> io::Result<(OwnedHandle, bool)> {
        let raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        Ok((unsafe { OwnedHandle::from_raw_handle(raw) }, existing))
    }

    fn same_build(name: &[u16]) -> bool {
        // A near-simultaneous second launch may see the owner before it has
        // created the marker. Never manufacture a marker on another app's behalf.
        use windows_sys::Win32::System::Threading::{OpenEventW, EVENT_MODIFY_STATE};
        for attempt in 0..=3 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            let raw = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
            if !raw.is_null() {
                drop(unsafe { OwnedHandle::from_raw_handle(raw) });
                return true;
            }
        }
        false
    }

    fn open(
        name: &str,
        background: bool,
        mut retry: impl FnMut() -> bool,
    ) -> io::Result<Option<Owner>> {
        let build = wide(&format!("{name}.build.{}", env!("PET_MANAGER_BUILD_ID")));
        let name = wide(name);
        loop {
            let (show, existing) = create_event(&name)?;
            if !existing {
                let (marker, _) = create_event(&build)?;
                return Ok(Some(Owner {
                    _build: marker,
                    show,
                }));
            }
            if background {
                return Ok(None);
            }
            if same_build(&build) {
                if unsafe { SetEvent(show.as_raw_handle()) } == 0 {
                    return Err(io::Error::last_os_error());
                }
                return Ok(None);
            }
            // Release our handle before waiting for the user. Otherwise we would
            // keep the other installation's named event alive after it exits.
            drop(show);
            if !retry() {
                return Ok(None);
            }
        }
    }

    pub(crate) fn listen(app: tauri::AppHandle, owner: Owner) -> io::Result<()> {
        std::thread::Builder::new()
            .name("desktop-restore".into())
            .spawn(move || {
                while owner.wait_for_show() {
                    let handle = app.clone();
                    if app
                        .run_on_main_thread(move || crate::desktop_window::show_main(&handle))
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(())
    }

    #[test]
    fn login_does_not_reopen_a_hidden_owner_but_a_user_launch_does() {
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
        let name = format!(r"Local\com.petmanager.desktop.test.{}", std::process::id());
        let first = open(&name, true, || panic!("background")).unwrap().unwrap();
        assert!(open(&name, true, || panic!("background"))
            .unwrap()
            .is_none());
        assert_eq!(
            unsafe { WaitForSingleObject(first.show.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        assert!(open(&name, false, || panic!("same build"))
            .unwrap()
            .is_none());
        assert_eq!(
            unsafe { WaitForSingleObject(first.show.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
        assert_eq!(
            unsafe { WaitForSingleObject(first.show.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        drop(first);
        assert!(open(&name, false, || panic!("same build"))
            .unwrap()
            .is_some());
    }
    #[test]
    fn old_owner_is_never_activated_and_retry_can_take_over_after_it_exits() {
        use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
        let name = format!(
            r"Local\com.petmanager.desktop.legacy-test.{}",
            std::process::id()
        );
        let (legacy, existed) = create_event(&wide(&name)).unwrap();
        assert!(!existed);
        assert!(open(&name, true, || panic!("login must remain silent"))
            .unwrap()
            .is_none());
        let mut prompted = false;
        assert!(open(&name, false, || {
            prompted = true;
            false
        })
        .unwrap()
        .is_none());
        assert!(prompted);
        assert_eq!(
            unsafe { WaitForSingleObject(legacy.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        let mut old = Some(legacy);
        let new = open(&name, false, || {
            drop(old.take().expect("only one retry"));
            true
        })
        .unwrap()
        .unwrap();
        assert!(old.is_none());
        assert!(open(&name, false, || panic!("same build"))
            .unwrap()
            .is_none());
        assert_eq!(
            unsafe { WaitForSingleObject(new.show.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_maintenance_never_enables_login_without_an_existing_item() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        let path = dir.join("Startup/Pet Manager Status Bridge.cmd");
        let launcher = dir.join("run-status-bridge.ps1");
        let exe = r"C:\Apps\Hachimodock.exe";
        assert_eq!(inspect(&path, exe, &launcher).unwrap(), Item::Missing);
        assert!(!update_item(&path, exe, &launcher, true, false).unwrap());
        assert!(!path.parent().unwrap().exists());
        assert!(update_item(&path, exe, &launcher, true, true).unwrap());
        assert!(update_item(&path, exe, &launcher, true, false).unwrap());
        assert!(!update_item(&path, exe, &launcher, false, true).unwrap());
        assert!(!update_item(&path, exe, &launcher, true, false).unwrap());
        assert!(!path.exists());
        assert!(update_item(&path, exe, &launcher, true, true).unwrap());
        assert!(!update_item(&path, exe, &launcher, false, false).unwrap());
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn redirected_startup_folder_cannot_change_another_item() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        let redirected = dir.join("Startup");
        std::os::unix::fs::symlink(&dir, &redirected).unwrap();
        let path = redirected.join("login.cmd");
        let launcher = dir.join("run-status-bridge.ps1");
        let exe = r"C:\Apps\Hachimodock.exe";
        fs::write(&path, login_command(exe)).unwrap();
        assert_eq!(inspect(&path, exe, &launcher).unwrap(), Item::Conflict);
        assert!(!update_item(&path, exe, &launcher, false, true).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), login_command(exe));
    }

    #[test]
    fn migrate_login_without_persisting_credentials_and_preserve_unknown_items() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().canonicalize().unwrap();
        let path = dir.join("Startup").join("Pet Manager Status Bridge.cmd");
        let launcher = dir.join("run-status-bridge.ps1");
        let exe = r"C:\测试 空格\100% ! &\Hachimodock.exe";
        assert!(update_item(&path, exe, &launcher, true, true).unwrap());
        let owned = fs::read_to_string(&path).unwrap();
        assert!(
            owned.contains(r#"start "" "C:\测试 空格\100%% ! &\Hachimodock.exe" --bridge-login"#)
        );
        assert!(!owned.contains("MQTT"));
        assert!(update_item(&path, exe, &launcher, true, true).unwrap());
        fs::write(&path, legacy_command(&launcher)).unwrap();
        assert!(!update_item(&path, exe, &launcher, true, true).unwrap());
        let old = "$env:PET_MANAGER_MANAGED_BRIDGE = '1'\r\n$nodePath = 'C:\\测试 空格\\100% ! &\\bridge\\runtime\\node.exe'\r\n";
        fs::write(&launcher, old.replace("测试", "其他")).unwrap();
        assert!(!update_item(&path, exe, &launcher, true, true).unwrap());
        assert!(!update_item(&path, exe, &launcher, false, true).unwrap());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            legacy_command(&launcher)
        );
        fs::write(&launcher, old).unwrap();
        assert!(update_item(&path, exe, &launcher, true, true).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), owned);
        assert!(!update_item(&path, exe, &launcher, false, true).unwrap());
        assert!(!path.exists());
        for custom in [
            "user script".to_owned(),
            login_command(r"C:\Other\Hachimodock.exe"),
            legacy_command(Path::new("custom.ps1")),
        ] {
            fs::write(&path, &custom).unwrap();
            for enable in [false, true] {
                assert!(!update_item(&path, exe, &launcher, enable, true).unwrap());
                assert_eq!(fs::read_to_string(&path).unwrap(), custom);
            }
        }
    }
}
