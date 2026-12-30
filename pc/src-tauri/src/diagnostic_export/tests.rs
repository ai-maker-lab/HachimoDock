use super::*;
use std::io::Read;
fn snapshot() -> Snapshot {
    Snapshot {
        connection: "usb".into(),
        firmware: "0.7.179-p4-r393-wifi6".into(),
        usb_stalled: false,
        generation_steps: Vec::new(),
        inspection_failures: Vec::new(),
        runtime: Value::Null,
        activity_incomplete: false,
        inspection_incomplete: false,
    }
}
fn read(dir: &Path, name: &str) -> String {
    let mut archive = zip::ZipArchive::new(File::open(dir.join("test.zip")).unwrap()).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}
fn fixtures(root: &Path) -> Vec<Log> {
    let d = Some(root.to_owned());
    sources(d.clone(), d.clone(), d.clone(), d)
}
#[test]
fn support_bundle_includes_rotated_logs_and_correlates_voice_without_content() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let base = json!({"timestampMs":1740000000123u64, "event":"device_voice_timing","sessionId":"do-not-export", "details":{"stage":"composer_failed","ok":false,"elapsedMs":329,"errorKind":"codex_window_missing","text":"do-not-export","requestId":"do-not-export","url":"do-not-export"}});
    fs::write(
        p.join("realtime-chat.previous.jsonl"),
        format!("\u{feff}{base}\r\n"),
    )
    .unwrap();
    let mut next = base.clone();
    next["details"] = json!({"stage":"draft_written","ok":true,"version":"do-not-export","reason":"privatevalue","apiKey":"do-not-export"});
    fs::write(p.join("realtime-chat.jsonl"), format!("{next}\n{{bad\n")).unwrap();
    fs::write(p.join("usb-transfer.jsonl"),r#"{"scope":"widget","event":"serial_write_failed","timestampMs":1740000000124,"details":{"bytes":512,"phase":"do-not-export","sessionId":"do-not-export","ack":{"ok":false,"payload":"do-not-export"}}}"#).unwrap();
    fs::write(p.join("connection-diagnostics.previous.jsonl"),r#"{"at":1740000000,"operation":"read","reason":"proxy-auth","url":"do-not-export","attempt":2,"retry":false}"#).unwrap();
    fs::write(p.join("generation-http.jsonl"),r#"{"timestampMs":1740000000123,"stage":"video_submit","phase":"request_wait","outcome":"timeout","localId":"do-not-export","status":503}"#).unwrap();
    for name in [
        "voice-service.log",
        "status-bridge.error.log",
        "status-bridge.log",
    ] {
        fs::write(
            p.join(name),
            "2026-01-02T02:03:04Z EPIPE C:\\Users\\do-not-export\\test token=do-not-export",
        )
        .unwrap();
    }
    fs::write(p.join("password.txt"), "do-not-export").unwrap();
    let result = save(&p.join("test.zip"), &fixtures(p), &snapshot()).unwrap();
    assert!(result.partial);
    assert_eq!(result.records, 8);
    let summary = read(p, "README.txt");
    assert!(summary.contains("codex_window_missing") && summary.contains("draft_written"));
    assert_eq!(summary.matches("#1 ").count(), 2);
    assert!(summary.contains("serial_write_failed") && summary.contains("512"));
    let manifest: Value = serde_json::from_str(&read(p, "manifest.json")).unwrap();
    assert_eq!(manifest["firmware"], "0.7.179-p4-r393-wifi6");
    assert!(manifest["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["skipped"] == 1));
    assert!(read(p, "logs/usb-transfer.jsonl").contains("512"));
    assert!(read(p, "logs/status-bridge.log.jsonl").contains("epipe"));
    let archive = zip::ZipArchive::new(File::open(p.join("test.zip")).unwrap()).unwrap();
    assert_eq!(archive.len(), 11);
    for name in archive.file_names() {
        let text = read(p, &name.unwrap());
        assert!(!text.contains("do-not-export") && !text.contains("privatevalue"));
    }
}

#[test]
fn empty_or_broken_journal_still_yields_a_manifest_without_overwriting_files() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::write(p.join("realtime-chat.previous.jsonl"), [0xfd, 0xfe]).unwrap();
    fs::write(p.join("usb-transfer.jsonl"), []).unwrap();
    let path = p.join("test");
    let mut snapshot = snapshot();
    snapshot.connection = "private".into();
    snapshot.firmware = "private".into();
    let result = save(&path, &fixtures(p), &snapshot).unwrap();
    assert!(result.partial && result.records == 0);
    let manifest = read(p, "manifest.json");
    for state in ["invalid", "missing", "empty"] {
        assert!(manifest.contains(state));
    }
    assert!(!manifest.contains("private"));
    assert!(save(&path, &fixtures(p), &snapshot).is_err());
    assert_eq!(manifest, read(p, "manifest.json"));
    assert!(save(&p.join("test.log"), &fixtures(p), &snapshot).is_err());
}

#[test]
fn cap_keeps_whole_tail_rows_and_refuses_links() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::write(p.join("data"), "abcdef\n1234\n").unwrap();
    assert_eq!(read_log(p, "data", 6).unwrap(), (b"1234\n".to_vec(), true));
    assert_eq!(read_log(p, "data", 5).unwrap(), (b"1234\n".to_vec(), true));
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(p.join("data"), p.join("status-bridge.log")).unwrap();
        assert!(read_log(p, "status-bridge.log", 100).is_err());
        let result = save(&p.join("test.zip"), &fixtures(p), &snapshot()).unwrap();
        assert!(result.partial && result.records == 0);
        assert!(read(p, "manifest.json").contains("unreadable"));
    }
}

#[test]
fn separate_log_roots_keep_stage_and_failure_codes_without_tracking_ids() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let [local, http, shared, community] = ["本地 日志", "形象", "共享", "社区"].map(|name| {
        let path = p.join(name);
        fs::create_dir(&path).unwrap();
        path
    });
    let steps = ["resolve_window", "compile_native", "focus"].map(|stage| {
        json!({
        "timestampMs":1,"event":"workbuddy_voice_startup","details":{"stage":stage,"elapsedMs":329}
    }).to_string()
    });
    fs::write(local.join("realtime-chat.previous.jsonl"), steps.join("\n")).unwrap();
    fs::write(local.join("usb-transfer.jsonl"),json!({"timestampMs":1,"scope":"widget","event":"serial_write_failed","details":{"transferId":"private","ack":{"sha256":"private","ok":false}}}).to_string()).unwrap();
    fs::write(http.join("generation-http.jsonl"),json!({"timestampMs":1,"stage":"video_submit","phase":"prepare","outcome":"configuration_error"}).to_string()).unwrap();
    fs::write(shared.join("voice-service.error.log"), "epipe private").unwrap();
    fs::write(
        community.join("connection-diagnostics.jsonl"),
        json!({"at":1,"operation":"read","reason":"http-503","retry":true}).to_string(),
    )
    .unwrap();
    let mut s = snapshot();
    s.generation_steps = vec![
        json!({"timestampMs":1,"phase":"stage","outcome":"stage","stage":"processing","localId":"private"}),
        json!({"timestampMs":2,"phase":"parse","outcome":"invalid_output","stage":"trial_review","requestId":"private"}),
    ];
    let result = save(
        &p.join("test.zip"),
        &sources(Some(local), Some(http), Some(shared), Some(community)),
        &s,
    )
    .unwrap();
    assert_eq!(result.records, 9);
    assert!(!result.partial);
    let ui = read(p, "logs/generation-ui.jsonl");
    assert!(ui.contains("processing") && ui.contains("invalid_output") && !ui.contains("private"));
    assert!(read(p, "logs/connection-diagnostics.jsonl").contains("http-503"));
    let voice = read(p, "logs/realtime-chat.previous.jsonl");
    assert!(
        voice.contains("workbuddy_voice_startup")
            && voice.contains("resolve_window")
            && !voice.contains("other")
    );
    let usb = read(p, "logs/usb-transfer.jsonl");
    assert!(!usb.contains("Token") && !usb.contains("private") && usb.contains("false"));
}

#[test]
fn report_links_local_failures_to_diagnostics_without_exporting_content() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    fs::write(p.join("client-activity.previous.jsonl"),
        r#"{"timestampMs":123,"module":"command","event":"usb_sync_appearance","outcome":"ok","count":4,"data":"sensitive"}"#).unwrap();
    fs::write(p.join("client-activity.jsonl"),concat!(
        r#"{"timestampMs":312,"module":"generation","event":"trial_review","outcome":"error","reason":"parse","prompt":"sensitive"}"#,"\n",
        r#"{"timestampMs":332,"module":"ui","event":"sensitive","outcome":"error"}"#,"\n")).unwrap();
    fs::write(p.join("generation-http.jsonl"),r#"{"timestampMs":223,"stage":"download","phase":"complete","outcome":"http_error","status":403,"url":"sensitive","download":{"media":"html","expectedBytes":256,"receivedBytes":0,"header":"sensitive"}}"#).unwrap();
    let mut snapshot = snapshot();
    snapshot.runtime = json!({"agentsDetected":4,"usbBaudRate":4000000,"followReady":true,"storageFreeBytes":-1,
        "deviceSampledAtMs":1700000000000u64,"agentBusReady":"sensitive","ssid":"sensitive","realtimeTurns":1234567890123u64});
    snapshot.inspection_failures = vec![
        json!({"family":"sensitive","timestampMs":0,"code":"VIDEO_INSPECTION_DECODE_ERROR","stage":"seek","source":"sensitive","codec":"sensitive"}),
        json!({"family":"welcome","timestampMs":333,"code":"VIDEO_INSPECTION_DECODE_ERROR","stage":"load","source":"media_error",
            "container":"mp4","structure":"truncated","codec":"h264","mediaErrorCode":4,"bytes":8,"raw":"sensitive","width":90000,"height":"sensitive"}),
        json!({"code":"sensitive","timestampMs":11,"stage":"seek"}),
    ];
    let result = save(&p.join("test.zip"), &fixtures(p), &snapshot).unwrap();
    assert!(result.partial && result.records == 5);
    let report = read(p, "generation-report.txt");
    assert!(
        report.contains("时间未记录")
            && report.contains("可能截断")
            && report.contains("mediaErrorCode=4")
    );
    assert!(
        report.contains("加载视频")
            && report.find("HTTP 403").unwrap() < report.find("试片审核").unwrap()
    );
    let manifest: Value = serde_json::from_str(&read(p, "manifest.json")).unwrap();
    assert!(report.contains("响应类型 html") && report.contains("预计 256 字节"));
    assert_eq!(manifest["activityByModule"]["appearance"]["events"], 4);
    assert_eq!(manifest["activityByModule"]["generation"]["errors"], 1);
    assert_eq!(
        manifest["runtime"],
        json!({"agentsDetected":4,"usbBaudRate":4000000,"followReady":true,"deviceSampledAtMs":1700000000000u64})
    );
    let clips = read(p, "logs/generation-inspection.jsonl");
    assert_eq!(clips.lines().count(), 2);
    assert!(!clips.contains("width"));
    let archive = zip::ZipArchive::new(File::open(p.join("test.zip")).unwrap()).unwrap();
    for name in archive.file_names() {
        assert!(!read(p, &name.unwrap()).contains("sensitive"));
    }
}

#[test]
fn media_error_alone_does_not_diagnose_a_missing_decoder() {
    for (code, expected) in [(1, "中止"), (2, "读取错误"), (3, "码流"), (4, "无法识别")]
    {
        let mut snapshot = snapshot();
        let dir = tempfile::tempdir().unwrap();
        snapshot.inspection_failures.push(json!({"code":"VIDEO_INSPECTION_DECODE_ERROR","timestampMs":0,"stage":"load","mediaErrorCode":code}));
        snapshot.inspection_incomplete = true;
        assert!(
            save(&dir.path().join("test.zip"), &[], &snapshot)
                .unwrap()
                .partial
        );
        let report = read(dir.path(), "generation-report.txt");
        assert!(
            report.contains(expected)
                && report.contains("部分日志")
                && !report.contains("可能截断")
        );
    }
}
