//! Local support bundle. Only this module selects input files and the native save dialog
//! selects the output. Never copy arbitrary files from log directories or service text.
mod report;
use crate::usb_serial::transfer_log;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Snapshot {
    connection: String,
    firmware: String,
    usb_stalled: bool,
    #[serde(default)]
    generation_steps: Vec<Value>,
    #[serde(default)]
    inspection_failures: Vec<Value>,
    #[serde(default)]
    runtime: Value,
    #[serde(default)]
    activity_incomplete: bool,
    #[serde(default)]
    inspection_incomplete: bool,
}

#[derive(Default, Serialize)]
pub(crate) struct ExportResult {
    records: usize,
    partial: bool,
}

#[derive(Clone, Copy)]
enum Kind {
    Voice,
    Usb,
    Activity,
    Generation,
    Community,
    Service,
}

struct Log {
    dir: Option<PathBuf>,
    name: String,
    kind: Kind,
}

fn sources(
    local: Option<PathBuf>,
    generation: Option<PathBuf>,
    shared: Option<PathBuf>,
    community: Option<PathBuf>,
) -> Vec<Log> {
    let mut logs = Vec::new();
    for (dir, base, kind) in [
        (local.clone(), "realtime-chat", Kind::Voice),
        (local.clone(), "usb-transfer", Kind::Usb),
        (local, "client-activity", Kind::Activity),
        (generation, "generation-http", Kind::Generation),
        (community, "connection-diagnostics", Kind::Community),
    ] {
        // Oldest first, so aliases are stable across a rollover.
        for part in [".previous", ""] {
            logs.push(Log {
                dir: dir.clone(),
                name: format!("{base}{part}.jsonl"),
                kind,
            });
        }
    }
    for name in [
        crate::BRIDGE_LOG_FILE_NAME,
        "status-bridge.error.log",
        crate::VOICE_SERVICE_LOG_FILE_NAME,
        "voice-service.error.log",
    ] {
        logs.push(Log {
            dir: shared.clone(),
            name: name.into(),
            kind: Kind::Service,
        });
    }
    logs
}

fn read_log(dir: &Path, name: &str, cap: u64) -> io::Result<(Vec<u8>, bool)> {
    // Do not open pipes, devices or links. Check on the opened handle as well.
    let file = dir.join(name);
    if !fs::symlink_metadata(dir)?.is_dir() || !fs::symlink_metadata(&file)?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut f = opts.open(&file)?;
    let meta = f.metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()
            & windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
    }
    let start = meta.len().saturating_sub(cap);
    f.seek(SeekFrom::Start(start.saturating_sub(1)))?;
    let mut buf = Vec::new();
    f.take(meta.len().min(cap + 1)).read_to_end(&mut buf)?;
    if start > 0 {
        let skip = buf
            .iter()
            .position(|b| *b == b'\n')
            .map_or(buf.len(), |i| i + 1);
        buf.drain(..skip);
    }
    Ok((buf, start > 0))
}

fn version(value: &str) -> Option<&str> {
    // Only version digits and known release markers. Never accept a device name.
    let (version, suffix) = value.split_once("-p4-r").unwrap_or((value, ""));
    if value.len() > 48 || version.split('.').count() != 3 || !version.split('.').all(number) {
        return None;
    }
    if value != version {
        let (revision, board) = suffix.split_once('-')?;
        if !number(revision) || !matches!(board, "wifi6" | "pico") {
            return None;
        }
    }
    Some(value)
}
fn number(s: &str) -> bool {
    !s.is_empty() && s.len() <= 5 && s.bytes().all(|b| b.is_ascii_digit())
}

// Reuse the writers' field allowlists, then strip identifiers and restrict string values
// to known diagnostic codes. JSONL files on disk can be old, truncated or edited.
fn tag(s: &str) -> &str {
    if CODES.contains(s) {
        s
    } else {
        "other"
    }
}
fn drop_tokens(details: &mut Value) {
    if let Some(fields) = details.as_object_mut() {
        // Legacy log records may still include raw digests or transaction IDs.
        // Discard their hash aliases too, including inside nested acknowledgements.
        fields.retain(|key, _| !key.ends_with("Token"));
        for item in fields.values_mut() {
            drop_tokens(item);
        }
    }
}
fn row(kind: Kind, v: &Value, aliases: &mut HashMap<String, usize>) -> Option<Value> {
    let ts = if matches!(kind, Kind::Community) {
        v["at"].as_u64()?.checked_mul(1000)?
    } else {
        v["timestampMs"].as_u64()?
    };
    if ts > 253402300799999 {
        return None;
    }
    let mut out = json!({"timestampMs":ts});
    match kind {
        Kind::Voice => {
            out["event"] = json!(tag(v["event"].as_str()?));
            if let Some(id) = v["sessionId"]
                .as_str()
                .filter(|s| !s.is_empty() && s.len() <= 96)
            {
                let next = aliases.len() + 1;
                out["sessionId"] = json!(*aliases.entry(id.to_owned()).or_insert(next));
            }
            let mut fields = crate::realtime_chat_log::metadata(v["details"].clone());
            if let Some(fields) = fields.as_object_mut() {
                for key in ["requestId", "trackRef", "requestedTrackRef"] {
                    fields.remove(key);
                }
                for (k, item) in fields.iter_mut() {
                    if let Some(s) = item.as_str() {
                        match k.as_str() {
                            "version" | "firmware" => *item = json!(version(s)),
                            "stage" | "reason" | "state" | "errorKind" => *item = json!(tag(s)),
                            _ => (), // other fields have closed enums in metadata()
                        }
                    }
                }
            }
            out["details"] = fields;
        }
        Kind::Usb => {
            out["event"] = json!(transfer_log::safe_label(v["event"].as_str()?));
            out["scope"] = json!(transfer_log::safe_label(v["scope"].as_str()?));
            out["details"] = transfer_log::diagnostic_details(&v["details"], 0);
            drop_tokens(&mut out["details"]);
        }
        Kind::Generation | Kind::Community => {
            let fields: &[&str] = if matches!(kind, Kind::Generation) {
                &["stage", "phase", "outcome"]
            } else {
                &["operation", "reason"]
            };
            for &k in fields {
                out[k] = json!(tag(v[k].as_str()?));
            }
            if matches!(kind, Kind::Generation)
                && out["stage"] == "download"
                && v["download"].is_object()
            {
                let raw = &v["download"];
                let mut download = json!({});
                for key in ["expectedBytes", "receivedBytes", "limitBytes"] {
                    if let Some(n) = raw[key].as_u64() {
                        download[key] = json!(n);
                    }
                }
                if let Some(b) = raw["overLimit"].as_bool() {
                    download["overLimit"] = json!(b);
                }
                if let Some(media) = raw["media"].as_str().filter(|s| {
                    matches!(
                        *s,
                        "mp4" | "webm" | "json" | "html" | "image" | "video" | "binary" | "unknown"
                    )
                }) {
                    download["media"] = json!(media);
                }
                out["download"] = download;
            }
            for k in ["attempt", "status", "elapsedMs", "timeoutMs"] {
                if let Some(n) = v[k].as_u64() {
                    out[k] = json!(n);
                }
            }
            if let Some(b) = v["retry"].as_bool() {
                out["retry"] = json!(b);
            }
        }
        Kind::Activity => return crate::client_activity::clean(v),
        Kind::Service => return None,
    }
    Some(out)
}

// Node stderr and legacy service logs can contain transcripts, error URLs and credentials.
// Report a line-by-line classification, never a partially redacted free-form message.
fn service_event(line: &str, n: usize) -> Value {
    let lower = line.to_ascii_lowercase();
    let code = [
        "econnrefused",
        "eaddrinuse",
        "econnreset",
        "enoent",
        "eacces",
        "epipe",
        "etimedout",
        "timeout",
        "unavailable",
        "disconnected",
        "error",
        "failed",
        "warning",
        "warn",
        "connected",
        "ready",
        "started",
        "stopped",
    ]
    .into_iter()
    .find(|word| lower.contains(word))
    .unwrap_or("other");
    let mut out = json!({"line":n,"event":code});
    if let Some(ts) = line
        .split_ascii_whitespace()
        .next()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim_matches(['[', ']'])).ok())
    {
        out["timestampMs"] = json!(ts.timestamp_millis());
    }
    out
}

type Archive<'a> = ZipWriter<BufWriter<&'a mut File>>;
fn entry(zip: &mut Archive<'_>, name: &str) -> io::Result<()> {
    zip.start_file(
        name,
        SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .unix_permissions(0o600),
    )
    .map_err(io::Error::other)
}

fn local_time(ts: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ts as i64)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%F %T%.3f")
                .to_string()
        })
        .unwrap_or_default()
}

fn bundle(file: &mut File, logs: &[Log], snapshot: &Snapshot) -> io::Result<ExportResult> {
    let mut zip = ZipWriter::new(BufWriter::new(file));
    let mut result = ExportResult::default();
    result.partial = snapshot.activity_incomplete || snapshot.inspection_incomplete;
    let mut report = report::Report::new();
    let mut manifest = Vec::new();
    let mut aliases = HashMap::new();
    let mut voice = Vec::new();
    let mut usb = std::collections::VecDeque::new();
    for log in logs {
        let mut summary = json!({"source":log.name,"state":"missing"});
        let cap = if matches!(log.kind, Kind::Service) {
            2 * 1024 * 1024
        } else {
            5 * 1024 * 1024
        };
        let read = log
            .dir
            .as_deref()
            .ok_or(io::ErrorKind::InvalidInput.into())
            .and_then(|dir| read_log(dir, &log.name, cap));
        let (bytes, truncated) = match read {
            Ok(input) => input,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    summary["state"] = json!("unreadable");
                    result.partial = true;
                }
                manifest.push(summary);
                continue;
            }
        };
        let service = matches!(log.kind, Kind::Service);
        let path = if service {
            format!("logs/{}.jsonl", log.name)
        } else {
            format!("logs/{}", log.name)
        };
        entry(&mut zip, &path)?;
        let (mut count, mut skipped, mut limited) = (0usize, 0usize, truncated);
        let (mut first, mut last) = (None::<u64>, None::<u64>);
        let text = String::from_utf8_lossy(&bytes);
        let skip = text.lines().count().saturating_sub(65536);
        limited |= skip != 0;
        for (i, line) in text.lines().enumerate().skip(skip) {
            if line.trim().is_empty() {
                continue;
            }
            if line.len() > 64 * 1024 {
                skipped += 1;
                continue;
            }
            let item = if service {
                Some(service_event(line, i + 1))
            } else {
                serde_json::from_str::<Value>(line.trim_start_matches('\u{feff}'))
                    .ok()
                    .and_then(|v| row(log.kind, &v, &mut aliases))
            };
            let Some(item) = item else {
                skipped += 1;
                continue;
            };
            result.partial |= item["event"] == "diagnostic_dropped";
            report.observe(log.kind, &item);
            if let Some(ts) = item["timestampMs"].as_u64() {
                first = Some(first.map_or(ts, |old| old.min(ts)));
                last = Some(last.map_or(ts, |old| old.max(ts)));
                if matches!(log.kind, Kind::Usb)
                    && matches!(
                        item["event"].as_str(),
                        Some(
                            "inventory_read"
                                | "control_integrity_rejected"
                                | "serial_read_ended"
                                | "serial_write_failed"
                                | "live_write_failed"
                                | "verified"
                        )
                    )
                {
                    // Use only the already filtered details, never the original log line.
                    usb.push_back(format!(
                        "{}  {}  {}",
                        local_time(ts),
                        item["event"].as_str().unwrap(),
                        item["details"]
                    ));
                    if usb.len() > 100 {
                        usb.pop_front();
                    }
                }
                if item["event"] == "device_voice_timing" {
                    let d = &item["details"];
                    let time = local_time(ts);
                    let line = format!(
                        "{}  #{}  {}  {}  {}  {}",
                        time,
                        item["sessionId"]
                            .as_u64()
                            .map_or_else(|| "-".into(), |n| n.to_string()),
                        d["stage"].as_str().unwrap_or("-"),
                        d["ok"]
                            .as_bool()
                            .map_or("-", |x| if x { "OK" } else { "FAIL" }),
                        d["elapsedMs"]
                            .as_u64()
                            .map_or_else(|| "-".into(), |n| format!("{n}ms")),
                        d["errorKind"].as_str().unwrap_or("")
                    );
                    voice.push(line);
                    if voice.len() > 100 {
                        voice.remove(0);
                    }
                }
            }
            serde_json::to_writer(&mut zip, &item)?;
            zip.write_all(b"\n")?;
            count += 1;
        }
        result.records += count;
        result.partial |= limited || skipped > 0;
        manifest.push(json!({"source":log.name,"entry":path,"state":if count==0 && skipped>0 {"invalid"} else if count==0 {"empty"} else {"ok"},
            "records":count,"skipped":skipped,"truncated":limited,"fromMs":first,"toMs":last,"classifiedOnly":service}));
    }
    // Generation stage timings and parse failures exist only in the UI.
    // Apply the same field and value policy even for these in-memory rows.
    if !snapshot.generation_steps.is_empty() {
        let path = "logs/generation-ui.jsonl";
        entry(&mut zip, path)?;
        let skip = snapshot.generation_steps.len().saturating_sub(100);
        let mut count = 0;
        let (mut first, mut last) = (None::<u64>, None::<u64>);
        for value in &snapshot.generation_steps[skip..] {
            if !matches!(value["phase"].as_str(), Some("stage" | "parse")) {
                continue;
            }
            let Some(item) = row(Kind::Generation, value, &mut aliases) else {
                continue;
            };
            report.observe(Kind::Generation, &item);
            let ts = item["timestampMs"].as_u64().unwrap();
            first = Some(first.map_or(ts, |old| old.min(ts)));
            last = Some(last.map_or(ts, |old| old.max(ts)));
            serde_json::to_writer(&mut zip, &item)?;
            zip.write_all(b"\n")?;
            count += 1;
        }
        let skipped = snapshot.generation_steps.len() - skip - count;
        result.partial |= skipped > 0 || skip > 0;
        result.records += count;
        manifest.push(json!({"source":"generation-ui","entry":path,"state":if count==0 {"invalid"} else {"ok"},
            "records":count,"skipped":skipped,"truncated":skip>0,"fromMs":first,"toMs":last}));
    }
    let mut clips: Vec<_> = snapshot
        .inspection_failures
        .iter()
        .take(100)
        .filter_map(report::inspection)
        .collect();
    clips.sort_by_key(|v| std::cmp::Reverse(v["timestampMs"].as_u64().unwrap_or_default()));
    if !snapshot.inspection_failures.is_empty() || snapshot.inspection_incomplete {
        let path = "logs/generation-inspection.jsonl";
        entry(&mut zip, path)?;
        for item in &clips {
            serde_json::to_writer(&mut zip, &item)?;
            zip.write_all(b"\n")?;
        }
        let skipped = snapshot.inspection_failures.len() - clips.len();
        result.partial |= skipped > 0;
        result.records += clips.len();
        let times = clips
            .iter()
            .filter_map(|v| v["timestampMs"].as_u64())
            .filter(|t| *t != 0);
        manifest.push(json!({"source":"generation-inspection","entry":path,
            "state":if snapshot.inspection_incomplete {"incomplete"} else if clips.is_empty() {"invalid"} else {"ok"},
            "records":clips.len(),"skipped":skipped,"truncated":snapshot.inspection_failures.len()>100,
            "fromMs":times.clone().min(),"toMs":times.max()}));
    }
    entry(&mut zip, "generation-report.txt")?;
    report.write(&mut zip, &clips, result.partial)?;
    let connection = match snapshot.connection.as_str() {
        "usb" | "wifi" | "ble" | "offline" => snapshot.connection.as_str(),
        _ => "unknown",
    };
    let now = chrono::Local::now();
    let firmware = version(&snapshot.firmware);
    let info = json!({"formatVersion":2,
        "runtime":report::runtime(&snapshot.runtime),
        "activityIncomplete":snapshot.activity_incomplete,"inspectionIncomplete":snapshot.inspection_incomplete,
        "activityByModule":report.modules.iter().map(|(m,[n,e])|(m.clone(),json!({"events":n,"errors":e}))).collect::<serde_json::Map<_,_>>(),"createdAt":now.to_rfc3339(),"version":env!("CARGO_PKG_VERSION"),
        "os":std::env::consts::OS,"arch":std::env::consts::ARCH,"connection":connection,
        "firmware":firmware,"usbStalled":snapshot.usb_stalled,"records":result.records,"partial":result.partial,"files":manifest});
    entry(&mut zip, "manifest.json")?;
    serde_json::to_writer_pretty(&mut zip, &info)?;
    entry(&mut zip, "README.txt")?;
    writeln!(zip,"HachimoDock {}  {}  {}\n导出时间 {}\n连接 {}   固件 {}\n共 {} 条诊断记录。文件列表、时间范围、缺失、截断和损坏行数见 manifest.json。\n形象生成失败请先看 generation-report.txt。客户端操作见 logs/client-activity*.jsonl，模块统计见 manifest.json 的 activityByModule。\n操作日志保留当前及上一份，每份约 1 MiB。高频成功操作按秒合并计数，零条表示当前日志没有记录该模块的活动。设备性能数据只使用同一设备最近一次有效诊断。\n日志时间戳为 Unix 毫秒（旧任务中的 0 表示时间未记录）。会话序号仅在本包内使用。服务文本只保留事件分类。\n\n最近的按键语音事件（本地时间）\n{}",
        env!("CARGO_PKG_VERSION"),std::env::consts::OS,std::env::consts::ARCH,now.to_rfc3339(),connection,firmware.unwrap_or("未知"),result.records,
        if voice.is_empty() {"未找到按键语音事件".to_string()} else {voice.join("\n")})?;
    writeln!(zip, "\n最近的 USB 连接、组件清单及传输异常（本地时间）")?;
    if usb.is_empty() {
        writeln!(zip, "未找到相关 USB 事件")?;
    }
    for line in usb {
        writeln!(zip, "{line}")?;
    }
    zip.finish().map_err(io::Error::other)?.flush()?;
    Ok(result)
}

fn save(path: &Path, logs: &[Log], snapshot: &Snapshot) -> io::Result<ExportResult> {
    if !path.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut file = path.to_path_buf();
    let added = path.extension().is_none();
    if added {
        file.set_extension("zip");
    }
    if !file
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("zip"))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut tmp =
        tempfile::NamedTempFile::new_in(file.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let result = bundle(tmp.as_file_mut(), logs, snapshot)?;
    tmp.as_file().sync_all()?;
    // A suffix added after the dialog was never confirmed for overwrite.
    if added {
        tmp.persist_noclobber(file)
    } else {
        tmp.persist(file)
    }
    .map_err(|e| e.error)?;
    Ok(result)
}

#[tauri::command]
pub(crate) async fn export_diagnostic_logs(
    window: tauri::WebviewWindow,
    snapshot: Snapshot,
) -> Result<Option<ExportResult>, String> {
    static ACTIVE: AtomicBool = AtomicBool::new(false);
    if window.label() != "main" {
        return Err("仅管理界面可以导出日志".into());
    }
    if ACTIVE.swap(true, Ordering::AcqRel) {
        return Err("正在导出日志".into());
    }
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.store(false, Ordering::Release);
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _reset = Reset;
        let title = chrono::Local::now()
            .format("HachimoDock-logs-%Y%m%d-%H%M%S.zip")
            .to_string();
        let Some(dest) = window
            .dialog()
            .file()
            .set_parent(&window)
            .set_title("导出诊断日志（仅保存在本机）")
            .add_filter("ZIP", &["zip"])
            .set_file_name(title)
            .blocking_save_file()
        else {
            return Ok(None);
        };
        let dest = dest.into_path().map_err(|_| "保存位置不可用")?;
        let paths = window.path();
        let logs = sources(
            paths.app_local_data_dir().ok().map(|dir| dir.join("logs")),
            paths.app_log_dir().ok(),
            crate::get_bridge_profile_path()
                .ok()
                .and_then(|p| p.parent().map(|d| d.join("logs"))),
            crate::get_home_dir()
                .ok()
                .map(|p| crate::community::root(&p)),
        );
        let mut snapshot = snapshot;
        snapshot.activity_incomplete |= !crate::client_activity::flush();
        snapshot.activity_incomplete |= !crate::realtime_chat_log::flush_for_export();
        save(&dest, &logs, &snapshot)
            .map(Some)
            .map_err(|_| "日志导出失败".to_string())
    })
    .await
    .map_err(|_| "无法完成日志导出".to_string())?
}

#[cfg(test)]
mod tests;

// Only known labels travel to support. Free-form text supplied in a label is discarded.
static CODES: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
    std::sync::LazyLock::new(|| {
        "
activating active admission aec_fallback antigravity_editor_snapshot antigravity_readback argument_count
asr_audio_submitted asr_confirmed asr_empty asr_final asr_final_wait_failed asr_first_partial asr_ready
asr_recovered asr_round_failed asr_start_failed asr_started assert_and_read audio_base64_invalid
audio_byte_count_mismatch audio_bytes_invalid audio_bytes_missing audio_end audio_mode
audio_sequence_mismatch authentication awaiting_receipt barge_candidate barge_confirmed barge_in
barge_probe_error barge_rejected begin begin_error binding_unavailable blocked body bridge_lifecycle
bridge_timeout broken_pipe cached cancel cancelled cancelling capture capture_buffered capture_duplicate
capture_frame_skipped capture_sequence_gap capture_started caret caret_unconfirmed certificate check
cleanup_spawn_failed clearing_slot client_owned_task_id codex_activate_failed codex_desktop_missing
codex_editor_missing codex_restore_timeout codex_window_ambiguous codex_window_changed
codex_window_missing codex_window_unverified complete completed component_media_event_overflow
component_media_history component_media_retry component_playback composer_changed composer_failed
composer_ready composer_wait_done configuration confirmed confirmed_barge_in connect connecting
connection-interrupted context_started control correlated_terminal_rejection desktop_agent
desktop_arguments_normalized desktop_arguments_rejected desktop_or_verified_cli desktop_receipt device
device_accepted device_error device_reboot_recovered device_transfer_busy device_unknown
device_voice_timing disconnected done done_marker download draft_changed draft_detached draft_expired
draft_failed draft_inserted draft_posted draft_preserved_for_next draft_released draft_unconfirmed
draft_written end ended endpoint_or_model enter erasing_raw error event_service_unavailable exit
exit_code explicit_query external_edit failed fallback final find_target finish finish_reason finished
focus_rejected font frame_limit greeting_cache_hit greeting_skipped headers home_argument_validation
home_capabilities_prepared home_model_round home_tool_result home_tools http_error idle image_edit
insert internal_reply_blocked interrupted invalid_end invalid_event_batch io_error
known_active_rejection launch listening listening_ready llm_first_delta llm_first_sentence llm_started
local_tool_result lock_wait locked logger_ready lost_foreground match media_device_rejected
mimo_voice_target missing_end missing_frames model_decision_timeout model_first_payload
model_http_headers model_request model_stream model_stream_complete model_wait_hint monitor music_error
music_selection music_state music_transport muted native_search_final news_cache news_connection
news_connection_preparation news_finalize news_format news_generation news_playback news_response
news_topic news_voice_cache no_transcript none normalize not_connected not_found notification_claimed
offline ok open orca_caret other parse partial permission_denied playback playback_caption
playback_finished playback_scheduling playback_started playback_tx preflight prepare prepare_timeout
preparing preparing_slot preparing_storage previous_draft protocol_error protocol_rejected proxy-auth
proxy-connect queued radio_ack_invalid radio_auto_play radio_chunk_rejected radio_device_stopped
radio_lifecycle radio_manual_reconciled read read_only_current_scope readback_timeout ready
reclaiming_storage recording recording_limit recovering reference_review rejected reopen reply
reply_first_pcm_queued request request_wait resource_permission response response_body response_headers
restart rtc_usb_key search_answer selected_session_unaddressable serial_read_ended serial_write_failed
service_or_transport slow_ack speaking start started state state_change stop_unconfirmed stopped
stopped_for_restart stream_checksum submit submit_unknown submitted submitting success superseded
switch_lock_recognizing switch_lock_recording switch_lock_released switch_lock_submitting syntax talking
target_changed target_unavailable task_composer thinking timeout tls-connect tls_certificate
transferring transport transport_error trial_review tts tts_failed tts_first_pcm tts_protocol
tts_session_rejected tts_turn_failed turn_completed turn_failed typing unknown update
usb_audio_chunk_recovered usb_audio_chunk_rejected usb_audio_rx usb_ptt_recovery user_match vad_window
verifying_assets video_poll video_submit visibility voice_decision voice_decision_rejected voice_focus
voice_stop voice_volume_updated voice_window_reopen voice_write_timing web_search_result
wifi_audio_transport_ended window_readiness workbuddy_wake working would_block write
write_progress_unknown write_readback write_zero writer_release_unconfirmed
workbuddy_voice_startup workbuddy_voice_write load_ui compile_native ready_runtime resolve_window focus
composer_ambiguous composer_missing window_ambiguous window_missing focus_changed permission_required
modal_open activation_failed aec_ingress_rejected aec_metadata_invalid aec_unavailable dsp_too_slow
capture_connection_changed recovered http-error-after-retry http-502 http-503 http-504 diagnostic_dropped
configuration_error pending stage processing generating saving validating invalid_output tts_resource_mismatch
unexpected_task_id final_wait library_not_ready converting start_frame action_review
prewrite_validate_begin prewrite_validate_end focus_begin focus_end sendinput_begin sendinput_end
readback_first_match readback_stable caret_unavailable clipboard_failed focus_not_editable
foreground_unavailable input_event_failed mimo_target_unavailable prepare_cancelled tree_limit
write_unconfirmed aec_device_reported_failure aec_processing_unavailable aec_unprocessed_frame
init_failed processed_queue_overflow reference_overflow stream_reset_failed unprocessed_audio
".split_ascii_whitespace().collect()
    });
