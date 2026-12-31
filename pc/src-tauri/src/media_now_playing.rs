//! Opt-in read-only projection of the current Windows media session.
use crate::widget_data::{bounded_text, DataRow, DataSnapshot};
use serde::{Deserialize, Serialize};
use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::OnceLock,
};
use tauri::Manager;

const SETTINGS_FILE: &str = "media-now-playing-settings.json";
static SETTINGS_DIR: OnceLock<PathBuf> = OnceLock::new();

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Settings {
    schema_version: u8,
    enabled: bool,
}

pub fn configure(data_dir: PathBuf) {
    let _ = SETTINGS_DIR.set(data_dir);
}

fn settings_path(dir: &Path) -> PathBuf {
    dir.join(SETTINGS_FILE)
}

fn read_enabled(dir: &Path) -> Result<bool, String> {
    let file = match std::fs::File::open(settings_path(dir)) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err("无法读取正在播放设置".into()),
    };
    let mut bytes = Vec::new();
    file.take(1025)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取正在播放设置")?;
    if bytes.len() > 1024 {
        return Err("正在播放设置损坏".into());
    }
    let settings: Settings = serde_json::from_slice(&bytes).map_err(|_| "正在播放设置损坏")?;
    if settings.schema_version != 1 {
        return Err("正在播放设置版本不受支持".into());
    }
    Ok(settings.enabled)
}

fn write_enabled(dir: &Path, enabled: bool) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|_| "无法保存正在播放设置")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| "无法保存正在播放设置")?;
    let bytes = serde_json::to_vec(&Settings {
        schema_version: 1,
        enabled,
    })
    .map_err(|_| "正在播放设置无效")?;
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "无法保存正在播放设置")?;
    file.persist(settings_path(dir))
        .map_err(|_| "无法保存正在播放设置")?;
    Ok(())
}

#[tauri::command]
pub fn media_now_playing_enabled(app: tauri::AppHandle) -> Result<bool, String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "配置目录不可用")?;
    read_enabled(&dir)
}

#[tauri::command]
pub fn media_now_playing_set_enabled(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let dir = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "配置目录不可用")?;
    write_enabled(&dir, enabled)
}

fn row(id: &str, label: &str, value: &str, detail: &str, meta: &str) -> DataRow {
    DataRow {
        id: id.into(),
        label: bounded_text(label, 24),
        value: bounded_text(value, 24),
        detail: bounded_text(detail, 24),
        meta: bounded_text(meta, 63),
        tone: 0,
    }
}

fn empty(status: &str, message: &str) -> DataSnapshot {
    DataSnapshot {
        schema: 1,
        date: chrono::Local::now().format("%Y-%m-%d").to_string(),
        source: "media.now_playing".into(),
        ttl_ms: 5_000,
        status: status.into(),
        message: message.into(),
        rows: Vec::new(),
    }
}

pub fn snapshot() -> DataSnapshot {
    let Some(dir) = SETTINGS_DIR.get() else {
        return empty("disabled", "未启用读取系统正在播放");
    };
    match read_enabled(dir) {
        Ok(false) => empty("empty", "未启用读取系统正在播放"),
        Ok(true) => platform_snapshot(),
        Err(error) => empty("error", &error),
    }
}

#[cfg(windows)]
fn platform_snapshot() -> DataSnapshot {
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };

    let result = (|| -> Result<Option<NowPlaying>, String> {
        let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .map_err(|error| error.to_string())?
            .get()
            .map_err(|error| error.to_string())?;
        let sessions = manager.GetSessions().map_err(|error| error.to_string())?;
        if sessions.Size().map_err(|error| error.to_string())? == 0 {
            return Ok(None);
        }
        let session = match manager.GetCurrentSession() {
            Ok(session) => session,
            Err(_) => sessions.GetAt(0).map_err(|error| error.to_string())?,
        };
        let playback = session
            .GetPlaybackInfo()
            .map_err(|error| error.to_string())?;
        let state = match playback
            .PlaybackStatus()
            .map_err(|error| error.to_string())?
        {
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing => "正在播放",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused => "已暂停",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped => "已停止",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed => "已关闭",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Opened => "已打开",
            GlobalSystemMediaTransportControlsSessionPlaybackStatus::Changing => "切换中",
            _ => "未知",
        };
        let properties = session
            .TryGetMediaPropertiesAsync()
            .and_then(|operation| operation.get());
        let (title, artist, album) = match properties {
            Ok(properties) => (
                properties
                    .Title()
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                properties
                    .Artist()
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
                properties
                    .AlbumTitle()
                    .map(|value| value.to_string())
                    .unwrap_or_default(),
            ),
            Err(_) => (String::new(), String::new(), String::new()),
        };
        let source = session
            .SourceAppUserModelId()
            .map(|value| value.to_string())
            .unwrap_or_default();
        Ok(Some(NowPlaying {
            state,
            title,
            artist,
            album,
            source,
        }))
    })();

    match result {
        Ok(Some(now_playing)) => {
            let mut data = empty("ok", "");
            let source = if now_playing.source.is_empty() {
                "未知应用"
            } else {
                &now_playing.source
            };
            data.rows = vec![
                row("state", "状态", now_playing.state, source, "Windows SMTC"),
                row(
                    "title",
                    "歌曲",
                    if now_playing.title.is_empty() {
                        "—"
                    } else {
                        &now_playing.title
                    },
                    if now_playing.artist.is_empty() {
                        "—"
                    } else {
                        &now_playing.artist
                    },
                    &bounded_text(
                        &format!("{} · {}", now_playing.title, now_playing.artist),
                        63,
                    ),
                ),
                row(
                    "album",
                    "专辑",
                    if now_playing.album.is_empty() {
                        "—"
                    } else {
                        &now_playing.album
                    },
                    "",
                    "来自系统媒体会话",
                ),
            ];
            data
        }
        Ok(None) => empty("empty", "没有正在播放的媒体会话"),
        Err(error) => empty("error", &error),
    }
}

#[cfg(not(windows))]
fn platform_snapshot() -> DataSnapshot {
    empty("empty", "仅 Windows 支持读取系统媒体会话")
}

#[cfg(windows)]
struct NowPlaying {
    state: &'static str,
    title: String,
    artist: String,
    album: String,
    source: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_access_is_disabled_until_explicitly_enabled() {
        let root = tempfile::tempdir().unwrap();
        assert!(!read_enabled(root.path()).unwrap());
        write_enabled(root.path(), true).unwrap();
        assert!(read_enabled(root.path()).unwrap());
        write_enabled(root.path(), false).unwrap();
        assert!(!read_enabled(root.path()).unwrap());
    }

    #[test]
    fn damaged_media_settings_never_silently_enable_access() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(settings_path(root.path()), "{").unwrap();
        assert!(read_enabled(root.path()).is_err());
    }
}
