//! Portable checks for the Windows WBIPC transport. Only the open path drops
//! the optional scheme. The original endpoint remains in the v1 transcript.
use std::path::Path;

pub(super) fn local_pipe(endpoint: &str) -> Option<&str> {
    let pipe = endpoint.strip_prefix("unix:").unwrap_or(endpoint);
    const PREFIX: &str = r"\\.\pipe\wbipc-";
    if !pipe.get(..PREFIX.len())?.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let id = &pipe[PREFIX.len()..];
    (!id.is_empty()
        && pipe.len() < 256
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')))
    .then_some(pipe)
}

pub(super) fn image_name(name: &str) -> bool {
    crate::workbuddy_paths::WINDOWS_IMAGES
        .iter()
        .any(|image| image.eq_ignore_ascii_case(name))
}

pub(super) fn peer_matches(main: (u32, u64, &Path), peer: (u32, u64, &Path), parent: u32) -> bool {
    let (pid, created, image) = main;
    let (other, started, actual) = peer;
    pid > 1
        && other > 1
        && image == actual
        && image
            .file_name()
            .and_then(|v| v.to_str())
            .is_some_and(image_name)
        && if other == pid {
            created == started
        } else {
            parent == pid && started >= created
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_workbuddy_pipe_and_no_path_traversal() {
        let pipe = r"\\.\PIPE\wbipc-B0a5_97-42";
        assert_eq!(local_pipe(pipe), Some(pipe));
        assert_eq!(local_pipe(&format!("unix:{pipe}")), Some(pipe));
        for input in [
            r"\\server\pipe\wbipc-x",
            r"\\?\pipe\wbipc-x",
            r"\\.\pipe\other",
            r"\\.\pipe\wbipc-",
            r"\\.\pipe\wbipc-..\x",
            r"\\.\pipe\wbipc-a/b",
            r"\\.\pipe\wbipc-x:byte",
            "C:/tmp/wbipc-abc",
            "unix:unix:",
            "测试",
            &format!("{pipe}\0"),
            &format!("{pipe}{}", "x".repeat(256)),
        ] {
            assert_eq!(local_pipe(input), None);
        }
    }

    #[test]
    fn windows_peer_must_be_same_instance_or_its_own_child() {
        for name in ["WorkBuddy.exe", "WORKBUDDY-APP.EXE"] {
            let image = Path::new("C:/Programs/WorkBuddy").join(name);
            let main = (50, 600, image.as_path());
            assert!(peer_matches(main, main, 2));
            assert!(peer_matches(main, (55, 700, &image), 50));
            assert!(!peer_matches(main, (55, 700, &image), 57));
            assert!(!peer_matches(main, (55, 599, &image), 50));
            assert!(!peer_matches(main, (50, 650, &image), 50));
            assert!(!peer_matches(
                main,
                (55, 601, Path::new("C:/Other/WorkBuddy.exe")),
                50
            ));
        }
        for name in ["Electron.exe", "WorkBuddy Helper.exe", "WorkBuddy.exe.bak"] {
            let fake = (50, 600, Path::new(name));
            assert!(!peer_matches(fake, fake, 2));
        }
    }
}
