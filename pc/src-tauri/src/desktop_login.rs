//! User-requested desktop startup. The registered item itself is the preference.
//! Reading it must never create directories, launch the app, or repair settings.
#[derive(serde::Serialize)]
pub(crate) struct Status {
    enabled: bool,
    available: bool,
    message: &'static str,
}

impl Status {
    #[cfg(any(windows, target_os = "macos"))]
    pub(super) fn ready(enabled: bool, message: &'static str) -> Self {
        Self {
            enabled,
            available: true,
            message,
        }
    }

    pub(super) fn blocked(message: &'static str) -> Self {
        Self {
            enabled: false,
            available: false,
            message,
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
pub(super) const CONFLICT: &str = "同名登录项不属于当前安装，已保留原设置。";
#[cfg(any(target_os = "macos", windows))]
pub(super) const UNAVAILABLE: &str = "无法访问当前用户的登录项，请检查目录权限后重试。";

async fn request(change: Option<bool>) -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || {
        #[cfg(windows)]
        {
            // Serialize with bridge startup and unbind cleanup, including the
            // final ownership check before any change to the Startup folder.
            let _guard = crate::bridge_runtime_lifecycle_lock()
                .lock()
                .map_err(|_| "暂时无法读取登录设置。")?;
            crate::windows_login::configure(change)
        }
        #[cfg(target_os = "macos")]
        {
            static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
            let _guard = LOCK.lock().map_err(|_| "暂时无法读取登录设置。")?;
            mac::configure(change)
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            let _ = change;
            Ok(Status::blocked(
                "登录时后台运行仅适用于 macOS 和 Windows 安装版。",
            ))
        }
    })
    .await
    .map_err(|_| "登录设置任务未完成，请重新读取。")?
}

#[tauri::command]
pub(crate) async fn desktop_login_status() -> Result<Status, String> {
    request(None).await
}

#[tauri::command]
pub(crate) async fn set_desktop_login(enabled: bool) -> Result<Status, String> {
    request(Some(enabled)).await
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Status, CONFLICT, UNAVAILABLE};
    use plist::{Dictionary, Value};
    use std::{
        fs,
        io::{self, Write},
        os::unix::fs::MetadataExt,
        path::Path,
        process::Command,
    };

    const LABEL: &str = "com.petmanager.desktop.login";
    const INSTALL: &str = "请先将正式签名的 Hachimodock 安装到「应用程序」目录。";

    fn installed_bundle<'a>(exe: &'a Path, home: &Path) -> Option<&'a Path> {
        let app = exe.ancestors().nth(3)?;
        let parent = app.parent()?;
        if (parent != Path::new("/Applications") && parent != home.join("Applications"))
            || app.extension()? != "app"
            || exe.parent()? != app.join("Contents/MacOS")
            || fs::canonicalize(exe).ok()? != exe
            || !exe.is_file()
        {
            return None;
        }
        let info = Value::from_file(app.join("Contents/Info.plist")).ok()?;
        let dict = info.as_dictionary()?;
        (dict.get("CFBundleIdentifier")?.as_string()? == "com.petmanager.desktop"
            && dict.get("CFBundleExecutable")?.as_string()? == exe.file_name()?.to_str()?)
        .then_some(app)
    }

    fn signed(app: &Path) -> bool {
        // Match the bundle ID and Developer ID leaf policy used by the macOS
        // packaging script. The command and bundle come exclusively from Rust.
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "-R",
                r#"=identifier "com.petmanager.desktop" and anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"#])
            .arg(app)
            .output()
            .is_ok_and(|output| output.status.success())
    }

    fn item_contents(exe: &Path) -> Result<Vec<u8>, String> {
        let mut dict = Dictionary::new();
        dict.insert("Label".into(), LABEL.into());
        dict.insert(
            "ProgramArguments".into(),
            Value::Array(vec![
                exe.to_str().ok_or(INSTALL)?.into(),
                "--background".into(),
            ]),
        );
        // Run once in the graphical login session. Quitting is permanent for
        // this session. No KeepAlive, bootstrap, shell or service control.
        dict.insert("LimitLoadToSessionType".into(), "Aqua".into());
        dict.insert("RunAtLoad".into(), Value::Boolean(true));
        let mut bytes = Vec::new();
        Value::Dictionary(dict)
            .to_writer_xml(&mut bytes)
            .map_err(|_| UNAVAILABLE)?;
        Ok(bytes)
    }

    fn owned_directory(path: &Path) -> bool {
        fs::symlink_metadata(path).is_ok_and(|meta| {
            meta.is_dir() && meta.uid() == unsafe { libc::geteuid() } && meta.mode() & 0o022 == 0
        })
    }

    fn inspect(path: &Path, expected: &[u8]) -> Result<bool, &'static str> {
        let meta = match fs::symlink_metadata(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(_) => return Err(UNAVAILABLE),
            Ok(meta) => meta,
        };
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.uid() != unsafe { libc::geteuid() }
            || meta.len() != expected.len() as u64
            || fs::read(path).map_err(|_| UNAVAILABLE)? != expected
        {
            return Err(CONFLICT);
        }
        Ok(true)
    }

    fn configure_item(
        library: &Path,
        exe: &Path,
        change: Option<bool>,
        verify: impl FnOnce() -> bool,
    ) -> Result<Status, String> {
        let dir = library.join("LaunchAgents");
        if !owned_directory(library)
            || match fs::symlink_metadata(&dir) {
                Ok(_) => !owned_directory(&dir),
                Err(e) => e.kind() != io::ErrorKind::NotFound,
            }
        {
            return Ok(Status::blocked(UNAVAILABLE));
        }
        let path = dir.join(format!("{LABEL}.plist"));
        let expected = item_contents(exe)?;
        let current = match inspect(&path, &expected) {
            Ok(value) => value,
            Err(CONFLICT) => return Ok(Status::blocked(CONFLICT)),
            Err(error) => return Err(error.into()),
        };
        match change {
            Some(true) if !current => {
                if !verify() {
                    return Err(INSTALL.into());
                }
                if !dir.try_exists().map_err(|_| UNAVAILABLE)? {
                    fs::create_dir(&dir).map_err(|_| UNAVAILABLE)?;
                }
                if !owned_directory(&dir) {
                    return Err(UNAVAILABLE.into());
                }
                let mut stage = tempfile::NamedTempFile::new_in(&dir).map_err(|_| UNAVAILABLE)?;
                stage.write_all(&expected).map_err(|_| UNAVAILABLE)?;
                stage.as_file().sync_all().map_err(|_| UNAVAILABLE)?;
                stage.persist_noclobber(&path).map_err(|_| UNAVAILABLE)?;
            }
            Some(false) if current => {
                if inspect(&path, &expected)? {
                    fs::remove_file(&path).map_err(|_| UNAVAILABLE)?;
                }
            }
            _ => {}
        }
        let enabled = inspect(&path, &expected)?;
        Ok(Status::ready(
            enabled,
            if enabled {
                "已添加登录项。若 macOS 提示授权，请在系统设置的「登录项与扩展」中允许后台运行。"
            } else {
                "未添加登录项。手动打开客户端仍可正常使用。"
            },
        ))
    }

    pub(super) fn configure(change: Option<bool>) -> Result<Status, String> {
        let home = crate::get_home_dir()?;
        let exe = std::env::current_exe().map_err(|_| INSTALL)?;
        let Some(bundle) = installed_bundle(&exe, &home) else {
            return Ok(Status::blocked(INSTALL));
        };
        configure_item(&home.join("Library"), &exe, change, || signed(bundle))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::os::unix::fs::symlink;

        #[test]
        fn only_a_matching_installed_desktop_bundle_can_supply_the_executable() {
            let root = tempfile::tempdir().unwrap();
            let home = root.path().canonicalize().unwrap();
            let app = home.join("Applications/Hachimodock.app");
            let exe = app.join("Contents/MacOS/desktop");
            fs::create_dir_all(exe.parent().unwrap()).unwrap();
            fs::write(&exe, "fixture").unwrap();
            let metadata = |id: &str, binary: &str| {
                let mut dict = Dictionary::new();
                dict.insert("CFBundleIdentifier".into(), id.into());
                dict.insert("CFBundleExecutable".into(), binary.into());
                Value::Dictionary(dict)
                    .to_file_xml(app.join("Contents/Info.plist"))
                    .unwrap();
            };
            metadata("another.app", "desktop");
            assert!(installed_bundle(&exe, &home).is_none());
            metadata("com.petmanager.desktop", "another");
            assert!(installed_bundle(&exe, &home).is_none());
            metadata("com.petmanager.desktop", "desktop");
            assert_eq!(installed_bundle(&exe, &home), Some(app.as_path()));
            assert!(installed_bundle(&exe, &home.join("other")).is_none());
            let copy = home.join("Applications/second.app");
            symlink(&app, &copy).unwrap();
            assert!(installed_bundle(&copy.join("Contents/MacOS/desktop"), &home).is_none());
        }

        #[test]
        fn reading_is_passive_and_only_an_explicit_verified_change_installs() {
            let tmp = tempfile::tempdir().unwrap();
            let library = tmp.path();
            let exe = Path::new("/Applications/a & b.app/Contents/MacOS/demo");
            let dir = library.join("LaunchAgents");
            let item = dir.join(format!("{LABEL}.plist"));
            let passive =
                |change| configure_item(library, exe, change, || panic!("unexpected install"));
            assert!(!passive(None).unwrap().enabled);
            assert!(!passive(Some(false)).unwrap().enabled);
            assert!(configure_item(library, exe, Some(true), || false).is_err());
            assert!(!dir.exists());
            assert!(
                configure_item(library, exe, Some(true), || true)
                    .unwrap()
                    .enabled
            );
            assert!(passive(Some(true)).unwrap().enabled);
            let plist = Value::from_file(&item).unwrap();
            let dict = plist.as_dictionary().unwrap();
            assert_eq!(dict["Label"].as_string(), Some(LABEL));
            let args = dict["ProgramArguments"].as_array().unwrap();
            assert_eq!(args.len(), 2);
            assert_eq!(args[0].as_string(), exe.to_str());
            assert_eq!(args[1].as_string(), Some("--background"));
            assert!(!dict.contains_key("KeepAlive"));
            assert!(!passive(Some(false)).unwrap().enabled);
            assert!(!item.exists());
            assert!(!passive(None).unwrap().enabled);

            fs::write(&item, "another owner").unwrap();
            assert!(!passive(Some(false)).unwrap().available);
            assert!(!passive(Some(true)).unwrap().available);
            assert_eq!(fs::read_to_string(&item).unwrap(), "another owner");
            fs::remove_file(&item).unwrap();
            let other = library.join("unrelated");
            fs::write(&other, item_contents(exe).unwrap()).unwrap();
            symlink(&other, &item).unwrap();
            assert!(!passive(Some(false)).unwrap().available);
            assert!(item.is_symlink() && other.is_file());
        }
    }
}
