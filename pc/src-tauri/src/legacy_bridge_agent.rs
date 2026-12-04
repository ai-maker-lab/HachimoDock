//! Retire the macOS login item installed by older desktop clients.
use std::{fs, io, path::Path, process::Command};

const LABEL: &str = "com.petmanager.status-bridge";

pub(super) fn retire(home: &Path, profile: &Path) -> Result<(), &'static str> {
    let path = home
        .join("Library/LaunchAgents")
        .join(format!("{LABEL}.plist"));
    let default_dir = home.join(".claw-pet");
    let config_dir = profile.parent().unwrap_or(&default_dir);
    retire_item(&path, &default_dir, config_dir, |file| unload(file, LABEL))
}

fn retire_item(
    path: &Path,
    default_dir: &Path,
    config_dir: &Path,
    unload: impl FnOnce(&Path) -> Result<(), &'static str>,
) -> Result<(), &'static str> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(_) => return Err("cannot inspect login item"),
    }
    let item = plist::Value::from_file(path).map_err(|_| "unrecognized login item")?;
    let dict = item.as_dictionary().ok_or("unrecognized login item")?;
    let args = dict
        .get("ProgramArguments")
        .and_then(plist::Value::as_array);
    let Some([arg]) = args.map(Vec::as_slice) else {
        return Ok(());
    };
    let owned = [default_dir, config_dir].iter().any(|dir| {
        arg.as_string().map(Path::new)
            == Some(dir.join(super::BRIDGE_LAUNCH_SCRIPT_FILE_NAME).as_path())
    });
    if !owned
        || dict.contains_key("Program")
        || dict.get("Label").and_then(plist::Value::as_string) != Some(LABEL)
    {
        return Ok(());
    }
    // Keep the file on failure so a subsequent startup can retry the unload.
    unload(path)?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("cannot remove old login item"),
    }
}

fn unload(path: &Path, label: &str) -> Result<(), &'static str> {
    let domain = format!("gui/{}", unsafe { libc::getuid() });
    let service = format!("{domain}/{label}");
    let inspect = || {
        Command::new("/bin/launchctl")
            .args(["print", &service])
            .output()
            .map_err(|_| "cannot inspect login service")
    };
    let current = inspect()?;
    // launchctl print returns 113 for an unknown service (including an already unloaded item).
    if current.status.code() == Some(113) {
        return Ok(());
    }
    if !current.status.success() {
        return Err("cannot inspect login service");
    }
    let listing = String::from_utf8_lossy(&current.stdout);
    let registered_path = listing
        .lines()
        .find_map(|line| line.trim().strip_prefix("path = "));
    let expected = fs::canonicalize(path).map_err(|_| "cannot resolve login item")?;
    if registered_path
        .and_then(|p| fs::canonicalize(p).ok())
        .as_ref()
        != Some(&expected)
    {
        return Err("registered service has a different origin");
    }
    let result = Command::new("/bin/launchctl")
        .args(["bootout", &domain])
        .arg(path)
        .output()
        .map_err(|_| "cannot unload login service")?;
    if result.status.success() || inspect()?.status.code() == Some(113) {
        Ok(())
    } else {
        Err("cannot unload login service")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn write_item(path: &Path, label: &str, program: &Path) {
        let mut dict = plist::Dictionary::new();
        dict.insert("Label".into(), label.into());
        dict.insert(
            "ProgramArguments".into(),
            plist::Value::Array(vec![program.to_str().unwrap().into()]),
        );
        plist::Value::Dictionary(dict).to_file_xml(path).unwrap();
    }

    #[test]
    fn migration_is_scoped_retryable_and_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let item = dir.join("legacy.plist");
        let script = dir.join(super::super::BRIDGE_LAUNCH_SCRIPT_FILE_NAME);
        fn untouched(_: &Path) -> Result<(), &'static str> {
            panic!("attempted to unload an unrelated job")
        }
        retire_item(&item, dir, dir, untouched).unwrap();
        write_item(&item, LABEL, Path::new("/bin/true"));
        retire_item(&item, dir, dir, untouched).unwrap();
        write_item(&item, "another.job", &script);
        retire_item(&item, dir, dir, untouched).unwrap();
        let link = dir.join("link.plist");
        symlink(&item, &link).unwrap();
        retire_item(&link, dir, dir, untouched).unwrap();
        write_item(&item, LABEL, &script);
        assert!(retire_item(&item, dir, dir, |_| Err("busy")).is_err());
        assert!(item.is_file());
        retire_item(&item, dir, dir, |_| Ok(())).unwrap();
        assert!(!item.exists());
        retire_item(&item, dir, dir, untouched).unwrap();
    }

    #[test]
    #[ignore = "requires a logged-in macOS GUI session"]
    fn unloads_an_isolated_launchd_job() {
        let tmp = tempfile::tempdir().unwrap();
        let item = tmp.path().join("fixture.plist");
        let label = format!("com.petmanager.test.bridge.{}", std::process::id());
        write_item(&item, &label, Path::new("/usr/bin/true"));
        let domain = format!("gui/{}", unsafe { libc::getuid() });
        assert!(Command::new("/bin/launchctl")
            .args(["bootstrap", &domain])
            .arg(&item)
            .status()
            .unwrap()
            .success());
        let result = unload(&item, &label);
        let status = Command::new("/bin/launchctl")
            .args(["print", &format!("{domain}/{label}")])
            .output()
            .unwrap()
            .status;
        if status.success() {
            Command::new("/bin/launchctl")
                .args(["bootout", &domain])
                .arg(&item)
                .status()
                .unwrap();
        }
        result.unwrap();
        assert_eq!(status.code(), Some(113));
        unload(&item, &label).unwrap();
    }
}
