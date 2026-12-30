//! Directory events shorten a wait, never authorize an account read. One
//! sleeping worker per followed local provider, no timers per webview.
use super::{revision, wake, Revision, CACHE, HB, KEY};
use crate::directory_watch::Watch;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    thread,
    time::Duration,
};

static ACTIVE: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

fn directory(id: &str) -> Option<PathBuf> {
    let dir = match id {
        "deepseek-harness" => crate::dsh_auth::capability_path()?.parent()?.to_owned(),
        "workbuddy" => super::super::workbuddy::watch_dir()?,
        "minimax" => super::super::minimax::watch_dir()?,
        _ => return None,
    };
    safe_directory(&dir).then_some(dir)
}

fn safe_directory(path: &Path) -> bool {
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(std::path::Component::Prefix(p))
        if matches!(p.kind(), std::path::Prefix::Disk(_)))
    {
        return false;
    }
    if !path.is_absolute() {
        return false;
    }
    let Ok(m) = path.symlink_metadata() else {
        return false;
    };
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
        return false;
    }
    m.is_dir()
}

fn current(id: &str) -> Option<Revision> {
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    Some(
        cache
            .get(id)
            .filter(|entry| entry.key == KEY)?
            .revision
            .clone(),
    )
}

fn retire(id: &str) {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).remove(id);
}

pub(super) fn sync(keep: &[String]) {
    for id in keep {
        let Some(path) = directory(id) else { continue };
        if !ACTIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone())
        {
            continue;
        }
        let Some(mut watch) = Watch::open(&path) else {
            retire(id);
            continue;
        };
        let name = id.clone();
        let result = thread::Builder::new()
            .name("quota-changes".into())
            .spawn(move || {
                loop {
                    let changed = watch.wait(HB);
                    if changed == Some(true) {
                        // Coalesce temporary file creation and atomic replace.
                        thread::sleep(Duration::from_millis(180));
                    }
                    let Some(previous) = current(&name) else {
                        break;
                    };
                    if changed.is_none() || directory(&name).as_ref() != Some(&path) {
                        retire(&name);
                        wake();
                        return;
                    }
                    if changed == Some(true) && previous != revision(&name) {
                        wake();
                    }
                }
                retire(&name);
            });
        if result.is_err() {
            retire(id);
        }
    }
}
