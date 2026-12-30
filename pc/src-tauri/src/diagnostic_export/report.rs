// Export data can come from an old journal, edited JSONL files or a WebView.
// Copy only fixed labels and bounded numbers into either human or machine output.
use super::{local_time, Kind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Write};

pub(super) fn runtime(raw: &Value) -> Value {
    let mut out = json!({});
    for k in [
        "wifiClockSynchronized",
        "wifiControlTrusted",
        "agentBusReady",
        "followReady",
        "realtimeActive",
    ] {
        if let Some(b) = raw[k].as_bool() {
            out[k] = json!(b);
        }
    }
    for k in [
        "deviceSampledAtMs",
        "bootCount",
        "faultResetCount",
        "lcdUnderruns",
        "videoElapsedMs",
        "fpsX10",
        "stallsOver100Ms",
        "peakGapMs",
        "streamUnderruns",
        "dspOver20msFrames",
        "throttledMs",
        "wasmDroppedInputs",
        "inputDroppedEvents",
        "touchPollErrors",
        "minimumFreeHeapBytes",
        "minimumFreePsramBytes",
        "storageFreeBytes",
        "completionCueSuppressed",
        "usbBaudRate",
        "protocolSchema",
        "followMonitors",
        "followFailed",
        "followRetrying",
        "agentsDetected",
        "realtimeTurns",
    ] {
        let max = if k == "deviceSampledAtMs" {
            253402300799999
        } else {
            u32::MAX as u64
        };
        if let Some(n) = raw[k].as_u64().filter(|n| *n <= max) {
            out[k] = json!(n);
        }
    }
    out
}

pub(super) fn inspection(raw: &Value) -> Option<Value> {
    let ts = raw["timestampMs"]
        .as_u64()
        .filter(|n| *n <= 253402300799999)?;
    let stage = raw["stage"].as_str()?;
    if !matches!(
        stage,
        "input" | "load" | "seek" | "frame" | "canvas" | "validate" | "inspection"
    ) {
        return None;
    }
    let code = raw["code"].as_str()?;
    explanation(code)?;
    let mut out = json!({"timestampMs":ts,"stage":stage,"code":code});
    for (k, allowed) in [
        ("family","welcome idle.playing idle.wandering working waiting_user done error touch.lick touch.what idle.default idle.jumping touch.right touch.left"),
        ("source","media_error load_exception seek_exception frame_callback_exception other"),
        ("container","mp4 webm html json"),
        ("structure","complete truncated missing_boxes"),
        ("codec","h264 hevc av1 vp9"),
    ] {
        out[k]=json!(raw[k].as_str().filter(|s|allowed.split_ascii_whitespace().any(|x| x==*s)).unwrap_or("unknown"));
    }
    for (k, min, max) in [
        ("mediaErrorCode", 1, 4),
        ("readyState", 0, 4),
        ("networkState", 0, 3),
        ("bytes", 0, 104857600),
        ("durationMs", 0, 86400000),
        ("width", 0, 65535),
        ("height", 0, 65535),
    ] {
        if let Some(n) = raw[k].as_u64().filter(|n| (min..=max).contains(n)) {
            out[k] = json!(n);
        }
    }
    Some(out)
}

fn explanation(code: &str) -> Option<&'static str> {
    Some(match code {
        "VIDEO_INSPECTION_INPUT_INVALID" => "视频为空、数据类型无效或超过 100 MiB 检查上限",
        "VIDEO_INSPECTION_EVENT_TIMEOUT" => "等待视频加载或定位超时",
        "VIDEO_INSPECTION_FRAME_TIMEOUT" => "等待采样帧超时",
        "VIDEO_INSPECTION_DECODE_ERROR" => "本地播放器无法读取或呈现视频",
        "VIDEO_INSPECTION_CALLBACK_UNAVAILABLE" => "无法取得画面回调",
        "VIDEO_INSPECTION_DIMENSIONS_INVALID" => {
            "时长或尺寸不符合要求（1–30 秒，宽高均至少 128 像素）"
        }
        "VIDEO_INSPECTION_ASPECT_INVALID" => "视频画面比例异常",
        "VIDEO_INSPECTION_BLACK_FRAME" => "采样检测到黑屏",
        "VIDEO_INSPECTION_LOCAL_ERROR" => "本地视频检查出错",
        _ => return None,
    })
}

fn evidence(row: &Value) -> &'static str {
    match row["container"].as_str() {
        Some("html" | "json") => return "内容开头像网页或 JSON，优先核对下载响应是否为视频",
        Some("mp4") => match row["structure"].as_str() {
            Some("truncated") => return "MP4 区块长度异常，可能截断或文件损坏",
            Some("missing_boxes") => {
                return "未找到完整的 MP4 索引或媒体数据，需核对是否仅为视频分片"
            }
            _ => {}
        },
        _ => {}
    }
    match row["source"].as_str() {
        Some("load_exception") => "播放器设置或加载视频时抛出异常",
        Some("seek_exception") => "定位采样时间时抛出异常",
        Some("frame_callback_exception") => "注册采样帧回调时抛出异常",
        _ => match row["mediaErrorCode"].as_u64() {
            Some(1) => "播放器中止了加载",
            Some(2) => "播放器报告媒体读取错误，无法据此确定云端网络状态",
            Some(3) => "播放器解码失败，需核对视频码流与本机解码支持",
            Some(4) => "播放器无法识别或不支持该媒体，不能仅据此判断缺少解码器",
            _ => "无更多播放器错误记录",
        },
    }
}

fn describe(stage: &str) -> &str {
    match stage {
        "validating" => "检查模型配置",
        "processing" => "处理参考图",
        "thinking" => "生成提示词",
        "image_edit" => "处理图片背景",
        "reference_review" => "参考图审核",
        "trial_review" => "试片审核",
        "start_frame" => "生成首帧",
        "action_review" => "动作审核",
        "generating" => "生成视频",
        "video_submit" => "提交视频任务",
        "video_poll" => "查询生成进度",
        "download" | "download_bytes" => "下载素材",
        "input" => "检查视频输入",
        "load" => "加载视频",
        "seek" => "定位采样帧",
        "frame" => "等待画面",
        "canvas" => "读取画面",
        "validate" => "校验画面",
        "inspection" => "本地检查",
        "saving" => "保存形象",
        "converting" | "prepare_p4_appearance" => "转换设备素材",
        "task" => "形象任务",
        _ => stage,
    }
}

fn direction(reason: &str, status: Option<u64>) -> &'static str {
    match status {
        Some(401 | 403) => return "服务拒绝授权，请检查模型权限或下载链接有效期",
        Some(413) => return "服务拒绝了过大的请求",
        Some(429) => return "服务限制请求，请核对频率和可用额度",
        Some(500..=599) => return "服务或网关错误",
        _ => {}
    }
    match reason {
        "configuration_error" | "configuration" => "配置检查失败",
        "network" | "transport_error" | "transport" => "网络通信异常",
        "invalid_output" | "parse" => "服务结果无法按预期解析",
        "timeout" => "处理超时",
        "auth" | "permission" => "授权或权限异常",
        "storage" => "本地存储异常",
        "quality" => "画面质量未通过",
        "decode" | "inspection" => "请查看上方本地视频检查记录",
        "conversion" => "设备素材转换失败",
        "safety" => "内容检查被拦截",
        "rate_limit" => "请求受限",
        "quota" => "额度不足",
        "model" => "模型异常",
        "save" => "保存失败",
        "provider" => "服务返回异常",
        "rejected" => "检查未通过",
        _ => "",
    }
}

type Lines = VecDeque<(u64, String)>;
pub(super) struct Report {
    pub modules: BTreeMap<String, [u64; 2]>,
    requests: Lines,
    actions: Lines,
    // Preserve failure context even after many subsequent successful polls.
    errors: Lines,
}
impl Report {
    pub fn new() -> Self {
        Self {
            modules: crate::client_activity::MODULES
                .iter()
                .map(|s| (s.to_string(), [0, 0]))
                .collect(),
            requests: Lines::new(),
            actions: Lines::new(),
            errors: Lines::new(),
        }
    }
    // Called only after row() has filtered every field.
    pub fn observe(&mut self, kind: Kind, v: &Value) {
        let activity = matches!(kind, Kind::Activity);
        let text = |key: &str| v[key].as_str().unwrap_or("");
        let outcome = text("outcome");
        if activity {
            if let Some(count) = self.modules.get_mut(text("module")) {
                let n = v["count"].as_u64().unwrap_or(1);
                count[0] += n;
                if outcome == "error" {
                    count[1] += n;
                }
            }
            if text("module") != "generation"
                && !matches!(
                    text("event"),
                    "prepare_p4_appearance" | "replace_appearance_family"
                )
            {
                return;
            }
        } else if !matches!(kind, Kind::Generation) {
            return;
        }
        let ts = v["timestampMs"].as_u64().unwrap_or(0);
        let status = v["status"].as_u64();
        let reason = text("reason");
        let mut line = if activity {
            format!("{}  {}", describe(text("event")), outcome)
        } else {
            format!(
                "{}  {}  {}",
                describe(text("stage")),
                text("phase"),
                outcome
            )
        };
        if let Some(status) = status {
            line.push_str(&format!("  HTTP {status}"));
        }
        if let Some(ms) = v["elapsedMs"].as_u64() {
            line.push_str(&format!("  {ms}ms"));
        }
        if !reason.is_empty() {
            line.push_str(&format!("  {reason}"));
        }
        let failed = matches!(
            outcome,
            "error"
                | "failed"
                | "timeout"
                | "http_error"
                | "transport_error"
                | "configuration_error"
                | "invalid_output"
        ) || status.is_some_and(|n| n >= 400);
        let download = &v["download"];
        if download.is_object() {
            if let Some(media) = download["media"].as_str() {
                line.push_str(&format!("  响应类型 {media}"));
            }
            for (key, label) in [
                ("receivedBytes", "已读"),
                ("expectedBytes", "预计"),
                ("limitBytes", "上限"),
            ] {
                if let Some(n) = download[key].as_u64() {
                    line.push_str(&format!("  {label} {n} 字节"));
                }
            }
            if matches!(download["media"].as_str(), Some("json" | "html")) && !failed {
                line.push_str("  服务器声明返回文档，请核对实际文件格式");
            }
        }
        let bucket = if download["overLimit"] == true {
            line.push_str("  素材超过下载上限");
            &mut self.errors
        } else if failed {
            line.push_str("  ");
            line.push_str(direction(
                if reason.is_empty() { outcome } else { reason },
                status,
            ));
            &mut self.errors
        } else if activity {
            &mut self.actions
        } else {
            &mut self.requests
        };
        bucket.push_back((ts, line));
        if bucket.len() > 150 {
            bucket.pop_front();
        }
    }
    pub fn write(&self, mut out: impl Write, clips: &[Value], partial: bool) -> io::Result<()> {
        writeln!(out,"形象生成诊断（本地时间）\n下列记录可能来自不同任务或重试。按发生时间和动作核对，单次异常不一定是最终失败原因。")?;
        if partial {
            writeln!(out, "部分日志未完整读取，详见 manifest.json。")?;
        }
        writeln!(out, "\n本地视频检查异常（最近在前）")?;
        if clips.is_empty() {
            writeln!(
                out,
                "未找到可用的本地检查异常。旧版本或已移除的任务可能没有记录。"
            )?;
        }
        for row in clips {
            let label = |key: &str| row[key].as_str().unwrap_or("unknown");
            let when = match row["timestampMs"].as_u64() {
                Some(n) if n > 0 => local_time(n),
                _ => "时间未记录".into(),
            };
            writeln!(
                out,
                "{when}  {}  {}  {}  {}",
                label("family"),
                describe(label("stage")),
                label("code"),
                explanation(label("code")).unwrap_or("原因未记录")
            )?;
            writeln!(
                out,
                "  {}。格式 {} / {} / {}，来源 {}",
                evidence(row),
                label("container"),
                label("structure"),
                label("codec"),
                label("source")
            )?;
            for key in [
                "bytes",
                "durationMs",
                "width",
                "height",
                "mediaErrorCode",
                "readyState",
                "networkState",
            ] {
                if let Some(n) = row[key].as_u64() {
                    write!(out, "  {key}={n}")?;
                }
            }
            writeln!(out)?;
        }
        writeln!(
            out,
            "\n生成、审核、下载与保存记录（节选，完整可用记录见 logs 目录）"
        )?;
        let mut lines: Vec<_> = self
            .requests
            .iter()
            .chain(&self.actions)
            .chain(&self.errors)
            .collect();
        lines.sort_by_key(|r| r.0);
        if lines.is_empty() {
            writeln!(out, "未记录相关事件，无法判断原因。")?;
        }
        for (ts, line) in lines {
            writeln!(out, "{}  {line}", local_time(*ts))?;
        }
        Ok(())
    }
}
