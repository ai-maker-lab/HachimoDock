//! Opt-in macOS keep-awake helper backed by `/usr/bin/caffeinate -imsu -w <pid>`.
//! Default off so system sleep works normally unless explicitly enabled.

#[cfg(target_os = "macos")]
use std::sync::Mutex;

#[cfg(target_os = "macos")]
static GUARD: Mutex<Option<std::process::Child>> = Mutex::new(None);

pub(crate) fn caffeinate_flag(block_sleep: bool) -> Option<&'static str> {
    if block_sleep {
        Some("-imsu")
    } else {
        None
    }
}

pub(crate) fn set_mode(block_sleep: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let mut guard = GUARD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let Some(flag) = caffeinate_flag(block_sleep) else {
            return Ok(());
        };
        let pid = std::process::id().to_string();
        let child = std::process::Command::new("/usr/bin/caffeinate")
            .args([flag, "-w", &pid])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|error| format!("无法启动防睡眠守护进程：{error}"))?;
        *guard = Some(child);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = block_sleep;
        Ok(())
    }
}

pub(crate) fn stop_on_exit() {
    let _ = set_mode(false);
}

#[cfg(test)]
mod tests {
    use super::caffeinate_flag;

    #[test]
    fn keep_awake_off_does_not_block_system_sleep() {
        assert_eq!(caffeinate_flag(false), None);
        assert_eq!(caffeinate_flag(true), Some("-imsu"));
    }
}
