//! Quota commands are never constructed from renderer strings. Ignore PATH,
//! workspace executables and shell scripts supplied by a working directory.
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Stdio,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub(super) fn resolve_cli(name: &str) -> Option<PathBuf> {
    if !matches!(name, "codex" | "openclaw" | "agy") {
        return None;
    }
    let home = crate::get_home_dir().ok()?;
    candidates(name, &home).into_iter().find(|p| {
        if !p.is_absolute() || !p.is_file() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if !p
                .metadata()
                .is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
            {
                return false;
            }
        }
        true
    })
}

// Keep the search within the installed desktop client. Do not run a
// shell shim, a user-supplied command line or a repository-local codex.
#[cfg(any(windows, test))]
fn windows_codex_candidates(local: &Path) -> Vec<PathBuf> {
    let mut result = Vec::new();
    if !local.is_absolute() {
        return result;
    }
    for bin in [
        local.join("OpenAI/Codex/bin"),
        local.join("Packages/OpenAI.Codex_2p2nqsd0c76g0/LocalCache/Local/OpenAI/Codex/bin"),
    ] {
        result.push(bin.join("codex.exe"));
        let Ok(entries) = std::fs::read_dir(&bin) else {
            continue;
        };
        let mut versions: Vec<_> = entries
            .flatten()
            .filter(|entry| entry.file_type().is_ok_and(|ty| ty.is_dir()))
            .filter_map(|entry| {
                let file = entry.path().join("codex.exe");
                let meta = file.symlink_metadata().ok()?;
                meta.is_file().then(|| (meta.modified().ok(), file))
            })
            .collect();
        versions.sort_unstable_by(|a, b| b.cmp(a));
        result.extend(versions.into_iter().map(|(_, path)| path));
    }
    result
}

fn candidates(name: &str, home: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    if name == "codex" {
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            paths.extend(windows_codex_candidates(&local));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if name == "codex" {
            for dir in [PathBuf::from("/Applications"), home.join("Applications")] {
                for relative in [
                    "ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
                    "ChatGPT.app/Contents/Resources/codex",
                    "Codex.app/Contents/Resources/codex",
                ] {
                    paths.push(dir.join(relative));
                }
            }
        }
    }
    let exe = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    };
    paths.push(home.join(".local/bin").join(&exe));
    // Mirror detect_antigravity's per-user install path, without trusting PATH.
    if name == "agy" {
        paths.push(home.join(".gemini/antigravity/bin").join(exe));
        #[cfg(unix)]
        paths.push(home.join(".antigravity/bin/agy"));
    }
    #[cfg(unix)]
    {
        for dir in [".npm-global/bin", ".volta/bin", ".bun/bin"] {
            paths.push(home.join(dir).join(name));
        }
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            paths.push(PathBuf::from(dir).join(name));
        }
    }
    #[cfg(windows)]
    {
        let binary = format!("{name}.exe");
        if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            if name == "agy" {
                paths.push(local.join("agy/bin/agy.exe"));
            }
            for base in [
                "Microsoft/WindowsApps",
                "Microsoft/WinGet/Links",
                "Programs",
            ] {
                paths.push(local.join(base).join(&binary));
            }
            paths.push(local.join("Programs").join(name).join(&binary));
        }
        if let Some(root) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
            paths.push(root.join(name).join(binary));
        }
    }
    paths
}

const MAX_RESPONSE: u64 = 512 * 1024;

#[derive(Debug, PartialEq)]
pub(super) enum CliError {
    Failed,
    Timeout,
}

fn timeout_for(name: &str, args: &[&str]) -> Duration {
    // A cold usage fetch can take substantially longer than a version probe.
    if name == "agy" && args == ["usage", "--json"] {
        Duration::from_secs(40)
    } else {
        Duration::from_secs(10)
    }
}

pub(super) fn run_cli(name: &str, args: &[&str]) -> Result<Vec<u8>, CliError> {
    let exe = resolve_cli(name).ok_or(CliError::Failed)?;
    let cwd = tempfile::tempdir().map_err(|_| CliError::Failed)?;
    let mut cmd = crate::command_for_host(exe);
    for key in [
        "MIMO_API_KEY",
        "XIAOMI_TOKEN_PLAN_API_KEY",
        "DEEPSEEK_API_KEY",
        "OPENCODE_GO_API_KEY",
    ] {
        cmd.env_remove(key);
    }
    cmd.args(args)
        .current_dir(cwd.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("NO_COLOR", "1")
        .env_remove("NODE_OPTIONS");
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
        cmd.env("PATH", "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin");
    }
    let mut child = cmd.spawn().map_err(|_| CliError::Failed)?;
    let stdout = child.stdout.take().ok_or(CliError::Failed)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let started = Instant::now();
    let timeout = timeout_for(name, args);
    let reader = thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let ok = stdout
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut bytes)
            .is_ok()
            && bytes.len() <= MAX_RESPONSE as usize;
        let _ = tx.send(ok.then_some(bytes));
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return Err(CliError::Failed);
                }
                return rx
                    .recv_timeout(timeout.saturating_sub(started.elapsed()))
                    .map_err(|e| match e {
                        mpsc::RecvTimeoutError::Timeout => CliError::Timeout,
                        mpsc::RecvTimeoutError::Disconnected => CliError::Failed,
                    })?
                    .ok_or(CliError::Failed);
            }
            Ok(None) if started.elapsed() < timeout && reader.is_ok() => {
                thread::sleep(Duration::from_millis(50))
            }
            _ => {
                #[cfg(unix)]
                unsafe {
                    // A wrapper may have children holding its output pipe.
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err(if started.elapsed() >= timeout {
                    CliError::Timeout
                } else {
                    CliError::Failed
                });
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn extended_deadline_is_only_for_an_antigravity_usage_read() {
        use super::timeout_for;
        assert_eq!(timeout_for("agy", &["usage", "--json"]).as_secs(), 40);
        assert_eq!(timeout_for("agy", &["--version"]).as_secs(), 10);
        assert_eq!(
            timeout_for("openclaw", &["status", "--usage", "--json"]).as_secs(),
            10
        );
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn includes_user_bundles_and_antigravity_install_without_cross_product_paths() {
        let home = std::path::Path::new("/Users/fixture");
        let agy = super::candidates("agy", home);
        assert_eq!(agy[0], home.join(".local/bin/agy"));
        assert!(agy.contains(&home.join(".gemini/antigravity/bin/agy")));
        let codex = super::candidates("codex", home);
        for prefix in [
            std::path::Path::new("/Applications"),
            &home.join("Applications"),
        ] {
            assert!(codex.contains(&prefix.join(
                "ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
            )));
            assert!(codex.contains(&prefix.join("ChatGPT.app/Contents/Resources/codex")));
            assert!(codex.contains(&prefix.join("Codex.app/Contents/Resources/codex")));
        }
        assert!(codex
            .iter()
            .all(|p| !p.starts_with(home.join(".antigravity"))));
    }
    #[test]
    fn windows_codex_includes_desktop_and_packaged_cli_only() {
        let local = tempfile::tempdir().unwrap();
        let bin = local
            .path()
            .join("Packages/OpenAI.Codex_2p2nqsd0c76g0/LocalCache/Local/OpenAI/Codex/bin");
        for dir in [
            bin.join("1.2.3"),
            local
                .path()
                .join("Packages/OpenAI.Codex_other/LocalCache/Local/OpenAI/Codex/bin"),
        ] {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("codex.exe"), []).unwrap();
        }
        assert_eq!(
            super::windows_codex_candidates(local.path()),
            [
                local.path().join("OpenAI/Codex/bin/codex.exe"),
                bin.join("codex.exe"),
                bin.join("1.2.3/codex.exe")
            ]
        );
        assert!(super::windows_codex_candidates(std::path::Path::new("repo")).is_empty());
    }
    #[test]
    fn arbitrary_executables_are_never_resolved() {
        for name in [
            "",
            "sh",
            "./codex",
            "../codex",
            "codexbar",
            "codex.cmd",
            "--help",
        ] {
            assert!(super::resolve_cli(name).is_none());
        }
    }
}
