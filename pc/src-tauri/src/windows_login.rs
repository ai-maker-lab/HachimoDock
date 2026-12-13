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

fn update_item(path: &Path, exe: &str, launcher: &Path, enable: bool) -> io::Result<bool> {
    let expected = login_command(exe);
    let exists = match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !plain_file(&meta, 32_768) {
                return Ok(false);
            }
            let actual = fs::read(path)?;
            if actual == expected.as_bytes() {
                if enable {
                    return Ok(true);
                }
            } else if actual != legacy_command(launcher).as_bytes() || !legacy_owned(launcher, exe)?
            {
                // A custom command or a different installation owns this path.
                return Ok(false);
            }
            true
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    if !enable {
        if exists {
            fs::remove_file(path)?;
        }
        return Ok(false);
    }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(dir)?;
    let mut staged = tempfile::NamedTempFile::new_in(dir)?;
    staged.write_all(expected.as_bytes())?;
    staged.as_file().sync_all()?;
    if exists {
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
    )
    .map_err(|_| "无法更新登录启动项".to_owned())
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

    // An auto-reset event carries only "show the window". It cannot inject
    // arguments, command a service, or grant access to another process.
    pub(crate) fn claim(background: bool) -> io::Result<Option<OwnedHandle>> {
        let home = super::super::get_home_dir().map_err(io::Error::other)?;
        let digest = Sha256::digest(home.to_string_lossy().to_lowercase().as_bytes());
        open(
            &format!(r"Local\com.petmanager.desktop.show.{digest:x}"),
            background,
        )
    }

    fn open(name: &str, background: bool) -> io::Result<Option<OwnedHandle>> {
        let name: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        // No inheritable handle or manually managed lifetime. The named event
        // disappears when its last open handle is released by Windows.
        let raw = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let event = unsafe { OwnedHandle::from_raw_handle(raw) };
        if !existing {
            return Ok(Some(event));
        }
        if !background && unsafe { SetEvent(event.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(None)
    }

    pub(crate) fn listen(app: tauri::AppHandle, event: OwnedHandle) -> io::Result<()> {
        std::thread::Builder::new()
            .name("desktop-restore".into())
            .spawn(move || {
                while unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) }
                    == WAIT_OBJECT_0
                {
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
        let first = open(&name, true).unwrap().unwrap();
        assert!(open(&name, true).unwrap().is_none());
        assert_eq!(
            unsafe { WaitForSingleObject(first.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        assert!(open(&name, false).unwrap().is_none());
        assert_eq!(
            unsafe { WaitForSingleObject(first.as_raw_handle(), 0) },
            WAIT_OBJECT_0
        );
        assert_eq!(
            unsafe { WaitForSingleObject(first.as_raw_handle(), 0) },
            WAIT_TIMEOUT
        );
        drop(first);
        assert!(open(&name, false).unwrap().is_some());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrate_login_without_persisting_credentials_and_preserve_unknown_items() {
        let root = tempfile::tempdir().unwrap();
        let path = root
            .path()
            .join("Startup")
            .join("Pet Manager Status Bridge.cmd");
        let launcher = root.path().join("run-status-bridge.ps1");
        let exe = r"C:\测试 空格\100% ! &\Hachimodock.exe";
        assert!(update_item(&path, exe, &launcher, true).unwrap());
        let owned = fs::read_to_string(&path).unwrap();
        assert!(
            owned.contains(r#"start "" "C:\测试 空格\100%% ! &\Hachimodock.exe" --bridge-login"#)
        );
        assert!(!owned.contains("MQTT"));
        assert!(update_item(&path, exe, &launcher, true).unwrap());
        fs::write(&path, legacy_command(&launcher)).unwrap();
        assert!(!update_item(&path, exe, &launcher, true).unwrap());
        let old = "$env:PET_MANAGER_MANAGED_BRIDGE = '1'\r\n$nodePath = 'C:\\测试 空格\\100% ! &\\bridge\\runtime\\node.exe'\r\n";
        fs::write(&launcher, old.replace("测试", "其他")).unwrap();
        assert!(!update_item(&path, exe, &launcher, true).unwrap());
        assert!(!update_item(&path, exe, &launcher, false).unwrap());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            legacy_command(&launcher)
        );
        fs::write(&launcher, old).unwrap();
        assert!(update_item(&path, exe, &launcher, true).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), owned);
        assert!(!update_item(&path, exe, &launcher, false).unwrap());
        assert!(!path.exists());
        for custom in [
            "user script".to_owned(),
            login_command(r"C:\Other\Hachimodock.exe"),
            legacy_command(Path::new("custom.ps1")),
        ] {
            fs::write(&path, &custom).unwrap();
            for enable in [false, true] {
                assert!(!update_item(&path, exe, &launcher, enable).unwrap());
                assert_eq!(fs::read_to_string(&path).unwrap(), custom);
            }
        }
    }
}
