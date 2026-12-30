//! Agent state selection, speech delivery, and the independent USB heartbeat.
//! Policy decisions remain scoped to the verified device and original session.
use super::*;

fn enabled_usb_filter_signature(enabled_agents: &HashSet<String>) -> String {
    let mut sources: Vec<&str> = enabled_agents.iter().map(String::as_str).collect();
    sources.sort_unstable();
    sources.join(",")
}

pub(super) fn disabled_usb_sources_for_filter(
    previous_enabled_agents: &HashSet<String>,
    next_enabled_agents: &HashSet<String>,
) -> HashSet<String> {
    let mut disabled_sources = HashSet::new();
    if next_enabled_agents.is_empty() {
        return disabled_sources;
    }

    for source in previous_enabled_agents.difference(next_enabled_agents) {
        disabled_sources.insert(source.clone());
    }
    for source in KNOWN_USB_STATE_SOURCES {
        if !next_enabled_agents.contains(source) {
            disabled_sources.insert(source.to_string());
        }
    }

    disabled_sources
}

// On P4, state/name selects that Agent, even when the payload says idle.
// Only older devices use individual per-source clearing frames.
fn disabled_for_link(runtime: &str, previous: &HashSet<String>, next: &HashSet<String>) -> HashSet<String> {
    if runtime.eq_ignore_ascii_case("esp-p4") {
        HashSet::new()
    } else {
        disabled_usb_sources_for_filter(previous, next)
    }
}

fn initial_idle_source<'a>(runtime: &str, selected: Option<&'a str>, enabled: &HashSet<String>) -> Option<&'a str> {
    selected.filter(|agent| runtime.eq_ignore_ascii_case("esp-p4") && enabled.contains(*agent))
}

pub(super) fn recent_bridge_json_paths(
    directory: &Path,
    now_ms: u64,
    source: &str,
) -> Vec<PathBuf> {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut candidates = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }

        let modified_ms = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|modified| modified.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64);
        if modified_ms
            .is_some_and(|modified| now_ms.saturating_sub(modified) > USB_STATE_MAX_AGE_MS)
        {
            let _ = fs::remove_file(&path);
            continue;
        }
        // Apply the budget to the selected Agent. A busy unrelated adapter
        // must not evict the selected session during reconnect or reconciliation.
        if path
            .file_stem()
            .and_then(|v| v.to_str())
            .is_some_and(|key| usb_state_source_from_file_stem(key) == source)
        {
            candidates.push((modified_ms.unwrap_or(0), path));
        }
    }

    candidates.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    candidates.truncate(USB_BRIDGE_SCAN_MAX_FILES);
    candidates.into_iter().map(|(_, path)| path).collect()
}

pub(super) fn usb_state_payload_is_fresh(
    path: &Path,
    payload: &serde_json::Value,
    now_ms: u64,
) -> bool {
    if let Some(ts_ms) = payload
        .get("tsMs")
        .and_then(|value| value.as_u64())
        .filter(|value| *value > 0)
    {
        return now_ms.saturating_sub(ts_ms) <= USB_STATE_MAX_AGE_MS;
    }

    let modified = match fs::metadata(path).and_then(|metadata| metadata.modified()) {
        Ok(value) => value,
        Err(_) => return false,
    };

    match SystemTime::now().duration_since(modified) {
        Ok(age) => age.as_millis() <= u128::from(USB_STATE_MAX_AGE_MS),
        Err(_) => true,
    }
}

pub(super) fn retain_fresh_usb_state_payload(
    path: &Path,
    payload: &serde_json::Value,
    now_ms: u64,
) -> bool {
    if usb_state_payload_is_fresh(path, payload, now_ms) {
        return true;
    }
    let _ = fs::remove_file(path);
    false
}

pub(super) fn usb_state_source_from_file_stem(raw_source: &str) -> String {
    let source = raw_source.split("--session-").next().unwrap_or(raw_source);
    normalize_agent_id(source).unwrap_or_else(|| source.to_string())
}

pub(super) fn usb_source_allowed_by_follow(source: &str, selected_agent: &Option<String>) -> bool {
    selected_agent.as_deref() == Some(source)
}

fn score_usb_state(state: &str) -> i32 {
    match state {
        "error" => 60,
        "waiting_user" => 55,
        "working" | "tool_running" | "thinking" => 50,
        "speaking" => 40,
        "done" => 15,
        "idle" | "sleeping" => 10,
        _ => 5,
    }
}

fn score_usb_state_with_age(state: &str, ts_ms: u64, now_ms: u64) -> i32 {
    let age_ms = if ts_ms > 0 {
        now_ms.saturating_sub(ts_ms)
    } else {
        0
    };
    match state {
        "error" if age_ms > 20_000 => 12,
        "done" if age_ms > 15_000 => 10,
        _ => score_usb_state(state),
    }
}

fn usb_state_owner_process_alive(
    payload: &serde_json::Value,
    state: &str,
    ts_ms: u64,
    now_ms: u64,
) -> bool {
    if !matches!(
        state,
        "working" | "tool_running" | "thinking" | "waiting_user"
    ) {
        return true;
    }
    if ts_ms > 0 && now_ms.saturating_sub(ts_ms) < 5_000 {
        return true;
    }
    if payload
        .get("host")
        .and_then(|v| v.as_str())
        .is_some_and(|h| !h.trim().is_empty())
    {
        return true;
    }
    let pid = ["agentPid", "agent_pid", "sourcePid", "source_pid"]
        .into_iter()
        .find_map(|key| payload.get(key).and_then(|v| v.as_u64()))
        .filter(|pid| *pid > 1 && *pid <= i32::MAX as u64);
    let Some(pid) = pid else {
        return true;
    };
    #[cfg(unix)]
    {
        let rc = unsafe { libc::kill(pid as i32, 0) };
        if rc == 0 {
            return true;
        }
        let err = std::io::Error::last_os_error().raw_os_error();
        err == Some(libc::EPERM)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

// The source file is the adapter's authoritative auto-follow decision.
// Session-only records are for an exact card binding, never a competing source.
pub(super) fn state_scope_matches(key: &str, exact_session: bool) -> bool {
    exact_session || !key.contains("--session-")
}

fn usb_state_matches(board: &str, source: &str, key: &str, payload: &serde_json::Value) -> bool {
    usb_session_binding_allows(board, source, payload)
        // A source-only frame has no session ID. If it is admissible there is
        // no exact binding. This includes BLE's independent display-only lease.
        && (state_scope_matches(key, false)
            || !usb_session_binding_allows(board, source, &serde_json::Value::Null))
}

pub(super) const BRIDGE_STATUS_MAX_AGE_MS: u64 = 30_000;

fn live_state_score(payload: &serde_json::Value, ts_ms: u64, now_ms: u64) -> Option<i32> {
    if ts_ms == 0 || now_ms.checked_sub(ts_ms)? > BRIDGE_STATUS_MAX_AGE_MS {
        return None;
    }
    let state = payload["state"].as_str().unwrap_or_default().to_ascii_lowercase();
    usb_state_owner_process_alive(payload, &state, ts_ms, now_ms)
        .then(|| score_usb_state_with_age(&state, ts_ms, now_ms))
}

pub(super) fn score_usb_source(source: &str) -> i32 {
    match source {
        // Codex keeps the long-standing top slot. DeepSeek Harness is a
        // first-class local agent routed through the same session bus, so it
        // sits just below Codex and above the other integrations; this only
        // breaks exact state/ts ties between sources.
        "codex" => 30,
        "deepseek-harness" => 25,
        "claude-code" => 20,
        "cursor-agent" => 18,
        "kiro" => 16,
        "opencode" => 14,
        "mimocode" => 15,
        "workbuddy" => 15,
        "openclaw" => 10,
        "antigravity" => 5,
        _ => 0,
    }
}

pub(super) fn should_replace_usb_source_state(
    existing: Option<(i32, u64)>,
    candidate_state_score: i32,
    candidate_ts_ms: u64,
) -> bool {
    match existing {
        Some((state_score, ts_ms)) => {
            candidate_state_score > state_score
                || (candidate_state_score == state_score && candidate_ts_ms > ts_ms)
        }
        None => true,
    }
}

pub(super) fn first_non_empty_string_field(
    payload: &serde_json::Value,
    keys: &[&str],
) -> Option<String> {
    keys.iter()
        .find_map(|key| payload.get(key).and_then(|value| value.as_str()))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.to_string())
}

#[allow(dead_code)]
pub(super) fn usb_source_display_name(source: &str) -> String {
    match source.trim().to_ascii_lowercase().as_str() {
        "codex" => "ChatGPT（Codex）".to_string(),
        "claude" | "claude-code" => "Claude".to_string(),
        "openclaw" => "OpenClaw".to_string(),
        "mimo" | "mimo-code" | "mimocode" => "MiMoCode".to_string(),
        "deepseek-harness" | "deepseek" | "dsh" => "DeepSeek Harness".to_string(),
        "workbuddy" | "work-buddy" => "WorkBuddy".to_string(),
        "devin" | "devin-desktop" | "devin desktop" => "Devin".to_string(),
        "hermes" => "Hermes Agent".to_string(),
        "antigravity" => "Antigravity".to_string(),
        "cursor" | "cursor-agent" | "cursor agent" => "Cursor".to_string(),
        "doubao-work" => "豆包工作".into(),
        "minimax" | "minimax code" | "minimax-code" | "minimax agent" | "minimax-agent" => "MiniMax Code".into(),
        "qianwen-work" | "qianwen" | "qwenwork" | "qwenworkcn" | "qwen-work" => "千问办公".into(),
        "trae" => "TRAE".into(),
        "qoder" | "qoder-cn" | "qoder cn" | "qodercli" | "qoderclicn" => "Qoder".into(),
        "kiro" | "kiro-ide" | "kiro-cli" => "Kiro".to_string(),
        "mico" => "MiCO".to_string(),
        "orca" => "Orca".to_string(),
        "pi" => "Pi".to_string(),
        "opencode" | "open-code" | "open code" | "opencode-cli" | "opencode-v2" => {
            "OpenCode".to_string()
        }
        other if !other.is_empty() => other.to_string(),
        _ => "桌宠".to_string(),
    }
}

pub(super) fn usb_state_display_text(state: &str) -> Option<&'static str> {
    match state {
        "idle" => Some("休息中"),
        "working" | "thinking" | "tool_running" => Some("工作中"),
        "speaking" => Some("回复中"),
        "waiting_user" => Some("等待操作"),
        "done" => Some("已完成"),
        "error" => Some("出错了"),
        "sleeping" => Some("已暂停"),
        _ => None,
    }
}

pub(super) fn build_usb_restore_speech_text(
    source: &str,
    payload: &serde_json::Value,
) -> Option<String> {
    if let Some(text) = first_non_empty_string_field(
        payload,
        &[
            "displayText",
            "display_text",
            "speechText",
            "speech_text",
            "displayContent",
            "display_content",
            "content",
            "text",
            "message",
        ],
    ) {
        return Some(text);
    }

    // "openclaw" is gateway-level fallback state; avoid overriding device text with
    // generic idle text when restoring from test speech.
    if source.eq_ignore_ascii_case("openclaw") {
        return None;
    }

    let state = payload
        .get("state")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let state_text = usb_state_display_text(&state)?;
    Some(state_text.to_string())
}

fn build_usb_speech_payload_from_state(
    _source: &str,
    _payload: &serde_json::Value,
) -> Option<serde_json::Value> {
    None
}

pub(super) fn build_usb_active_speech_text(
    _source: &str,
    _payload: &serde_json::Value,
) -> Option<String> {
    None
}

pub(super) fn pick_best_usb_bridge_state(
    exclude_speaking: bool,
    board_device_id: &str,
) -> Option<(String, serde_json::Value)> {
    pick_best_bridge_state(exclude_speaking, |source, key, payload| {
        usb_state_matches(board_device_id, source, key, payload)
    })
}
pub(super) fn pick_best_bridge_state(
    exclude_speaking: bool,
    allows: impl Fn(&str, &str, &serde_json::Value) -> bool,
) -> Option<(String, serde_json::Value)> {
    let tmp = env::var("TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    let state_dir = tmp.join("pet-manager-bridge-state");
    let selected_agent = normalize_agent_id(&resolve_usb_inject_agent_id());
    selected_agent.as_ref()?;
    let now_ms = current_timestamp_ms();
    let paths = agent_session_feed::bridge_changes::snapshots(
        agent_session_feed::bridge_changes::Kind::State,
        &state_dir,
        selected_agent.as_deref()?,
        now_ms,
    );

    let mut best_source = String::new();
    let mut best_payload: Option<serde_json::Value> = None;
    let mut best_state_score = i32::MIN;
    let mut best_source_score = i32::MIN;
    let mut best_ts_ms = 0u64;

    for row in paths {
        let source = usb_state_source_from_file_stem(&row.key);
        if !usb_source_allowed_by_follow(&source, &selected_agent) {
            continue;
        }
        let payload = &row.value;
        if !allows(&source, &row.key, payload) {
            continue;
        }

        let state = payload
            .get("state")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if exclude_speaking && state == "speaking" {
            continue;
        }
        let ts_ms = payload
            .get("tsMs")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        let Some(current_state_score) = live_state_score(payload, ts_ms, now_ms) else {
            continue;
        };
        let current_source_score = score_usb_source(&source);

        let is_better = current_state_score > best_state_score
            || (current_state_score == best_state_score && ts_ms > best_ts_ms)
            || (current_state_score == best_state_score
                && ts_ms == best_ts_ms
                && current_source_score > best_source_score);
        if is_better {
            best_source = source.clone();
            best_payload = Some(compact_usb_state_payload(&source, payload));
            best_state_score = current_state_score;
            best_source_score = current_source_score;
            best_ts_ms = ts_ms;
        }
    }

    best_payload.map(|payload| (best_source, payload))
}

fn pick_usb_bridge_state_for_source(
    expected_source: &str,
    exclude_speaking: bool,
    board_device_id: &str,
) -> Option<(String, serde_json::Value)> {
    let expected = normalize_agent_id(expected_source)
        .unwrap_or_else(|| expected_source.trim().to_ascii_lowercase());
    if expected.is_empty() {
        return None;
    }

    let tmp = env::var("TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| env::temp_dir());
    let state_dir = tmp.join("pet-manager-bridge-state");
    let now_ms = current_timestamp_ms();
    let paths = recent_bridge_json_paths(&state_dir, now_ms, &expected);

    let mut best_payload: Option<serde_json::Value> = None;
    let mut best_ts_ms = 0u64;

    for path in paths {
        let raw_source = match path.file_stem().and_then(|s| s.to_str()) {
            Some(s) => s,
            None => continue,
        };
        let normalized_source = usb_state_source_from_file_stem(raw_source);
        if normalized_source != expected {
            continue;
        }

        let Some(row) = agent_session_feed::bridge_changes::read_record(&path, raw_source) else {
            continue;
        };
        let payload = row.value;
        if !retain_fresh_usb_state_payload(&path, &payload, now_ms) {
            continue;
        }
        if !usb_state_matches(board_device_id, &normalized_source, raw_source, &payload) {
            continue;
        }
        let state = payload
            .get("state")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if exclude_speaking && state == "speaking" {
            continue;
        }
        let ts_ms = payload
            .get("tsMs")
            .and_then(|value| value.as_u64())
            .unwrap_or(0);
        if live_state_score(&payload, ts_ms, now_ms).is_none() {
            continue;
        }
        if best_payload.is_none() || ts_ms >= best_ts_ms {
            best_ts_ms = ts_ms;
            best_payload = Some(compact_usb_state_payload(&normalized_source, &payload));
        }
    }

    best_payload.map(|payload| (expected, payload))
}

pub(super) fn replay_usb_active_state(
    usb_manager: &usb_serial::UsbSerialManager,
    owner: &usb_serial::UsbConnectionStatus,
    generation: u64,
) -> Result<(), String> {
    if !usb_replay::same_connection(&usb_manager.link_status(), owner) {
        return Ok(());
    }
    let board_device_id = &owner.board_device_id;
    let selected_agent = resolve_usb_inject_agent_id();
    if selected_agent.is_empty() {
        return Ok(());
    }
    let cached = usb_replay::load(owner).filter(|(source, payload)| {
        source == &selected_agent
            && live_state_score(payload, payload["tsMs"].as_u64().unwrap_or_default(), current_timestamp_ms()).is_some()
            && (!owner.runtime.eq_ignore_ascii_case("esp-p4")
                || usb_manager.session_follow_target_is_current(
                    board_device_id,
                    &owner.connection_id,
                    source,
                ))
            && usb_session_binding_allows(board_device_id, source, payload)
    });
    let same_source_non_speaking = cached
        .as_ref()
        .and_then(|(source, _)| pick_usb_bridge_state_for_source(source, true, &board_device_id));
    let same_source_any = cached
        .as_ref()
        .and_then(|(source, _)| pick_usb_bridge_state_for_source(source, false, &board_device_id));

    let (source, payload) = match same_source_non_speaking
        .or(same_source_any)
        .or(cached)
        .or_else(|| pick_best_usb_bridge_state(true, &board_device_id))
        .or_else(|| pick_best_usb_bridge_state(false, &board_device_id))
    {
        Some(pair) => pair,
        None => return Ok(()),
    };

    usb_manager.send_approval_bound(
        board_device_id,
        generation,
        &format!("state/{source}"),
        &payload,
    )?;

    if !owner.runtime.eq_ignore_ascii_case("esp-p4") {
        let mut active_payload = payload.clone();
        if let Some(object) = active_payload.as_object_mut() {
            object.insert("activeTopic".to_string(), serde_json::json!(true));
            object.insert("source".to_string(), serde_json::json!(source.clone()));
        }
        usb_manager.send_approval_bound(
            board_device_id,
            generation,
            "state/active",
            &active_payload,
        )?;
    }
    if let Some(restore_text) = build_usb_restore_speech_text(&source, &payload) {
        let speech = serde_json::json!({"text":restore_text, "source":source, "sessionId":payload["sessionId"]});
        usb_manager.send_approval_bound(board_device_id, generation, "speech/text", &speech)?;
    }
    usb_replay::store(owner, &source, &payload);
    eprintln!(
        "[usb-forwarder] replayed state/active(source={}) after speech",
        source
    );
    Ok(())
}

pub(super) fn forward_current_state_after_usb_connect(
    usb_manager: &usb_serial::UsbSerialManager,
) -> Result<(), String> {
    agent_session_feed::bridge_changes::binding_changed();
    let status = usb_manager.link_status();
    if !status.connected
        || status.board_device_id.trim().is_empty()
        || !device_bindings::background_allowed(&status.board_device_id)
    {
        return Ok(());
    }
    let Some((source, payload)) = pick_best_usb_bridge_state(true, &status.board_device_id)
        .or_else(|| pick_best_usb_bridge_state(false, &status.board_device_id))
    else {
        return Ok(());
    };

    usb_manager.send_state(&source, &payload)?;
    if !status.runtime.eq_ignore_ascii_case("esp-p4") {
        let mut active_payload = payload.clone();
        if let Some(object) = active_payload.as_object_mut() {
            object.insert("activeTopic".to_string(), serde_json::json!(true));
            object.insert("source".to_string(), serde_json::json!(source.clone()));
        }
        usb_manager.send_state("active", &active_payload)?;
    }
    usb_replay::store(&status, &source, &payload);
    eprintln!(
        "[usb-auto] replayed current state/{} and state/active after connect",
        source
    );
    Ok(())
}

fn forward_usb_speech_updates(
    usb_manager: &usb_serial::UsbSerialManager,
    speech_dir: &Path,
    board_device_id: &str,
    selected_agent: &Option<String>,
    last_speech_signatures: &mut std::collections::HashMap<String, String>,
    now_ms: u64,
) {
    let mut seen_sources: std::collections::HashSet<String> = std::collections::HashSet::new();
    for row in agent_session_feed::bridge_changes::snapshots(
        agent_session_feed::bridge_changes::Kind::Speech,
        speech_dir,
        selected_agent.as_deref().unwrap_or_default(),
        now_ms,
    ) {
        let source = usb_state_source_from_file_stem(&row.key);
        if !usb_source_allowed_by_follow(&source, selected_agent) {
            continue;
        }
        seen_sources.insert(source.clone());
        let payload = &row.value;
        if !usb_session_binding_allows(board_device_id, &source, payload) {
            continue;
        }

        if let Some(expires_at_ms) = payload.get("expiresAtMs").and_then(|value| value.as_u64()) {
            if expires_at_ms > 0 && expires_at_ms < now_ms {
                continue;
            }
        }

        let signature = serde_json::to_string(payload).unwrap_or_default();
        if last_speech_signatures.get(&source).map(|s| s.as_str()) == Some(signature.as_str()) {
            continue;
        }

        match usb_manager.send("speech/text", payload) {
            Ok(_) => {
                last_speech_signatures.insert(source.clone(), signature);
            }
            Err(e) => eprintln!("[usb-forwarder] send_speech error: {}", e),
        }
    }

    last_speech_signatures.retain(|source, _| seen_sources.contains(source));
}

/// Keep the board's host lease alive independently from state and speech scans.
pub(super) fn start_usb_host_heartbeat(usb_manager: usb_serial::UsbSerialManager) {
    thread::spawn(move || {
        let mut fail_streak = 0u64;
        let mut generation = String::new();
        loop {
            thread::sleep(Duration::from_secs(2));
            if usb_manager.is_shutting_down() { break; }
            let voice = active_device_voice_context()
                .try_lock()
                .ok()
                .and_then(|active| active.clone());
            if let Some(context) = &voice {
                retire_changed_device_voice_transport(context, &usb_manager);
            }
            let status = usb_manager.link_status();
            ble_transport::set_macos_app_nap_suppressed(status.connected || lan_agent::paired());
            let is_usb = status.transport == "usb";
            if status.connection_id != generation {
                generation = status.connection_id.clone();
                fail_streak = 0;
            }
            if !status.connected || (is_usb && usb_manager.board_wedged()) {
                fail_streak = 0;
                continue;
            }
            let services_idle = is_usb && voice.is_none()
                && !component_media::is_playing() && !component_audio::active_for_exit();
            match usb_manager.send_host_heartbeat(&status, current_timestamp_ms(), services_idle) {
                Ok(()) => {
                    fail_streak = 0;
                }
                Err(error) => {
                    // Rejected operations (e.g. an exclusive transfer) are not failed serial writes.
                    if !error.starts_with("Live serial write failed:") {
                        fail_streak = 0;
                        continue;
                    }
                    fail_streak += 1;
                    // A board can continue sending telemetry into a dead host
                    // transmitter. Recheck real TX progress under the wire lock.
                    let rx_age_ms =
                        current_timestamp_ms().saturating_sub(usb_manager.last_rx_activity_ms());
                    if is_usb
                        && fail_streak >= 5
                        && services_idle
                        && ((rx_age_ms >= 30_000
                            && usb_manager.retire_silent_heartbeat_generation(&generation, 30_000))
                            || usb_manager.retire_stalled_transmitter(&generation))
                    {
                        eprintln!(
                            "[usb-heartbeat] board wedged: {} consecutive failed heartbeats, RX age {}ms; retired connection for rescan",
                            fail_streak, rx_age_ms
                        );
                    } else {
                        eprintln!("[usb-heartbeat] send failed: {}", error);
                    }
                }
            }
        }
    });
}

// The event-driven feed can wake repeatedly during a single 20 ms PCM
// frame. Coalesce background work for this USB push-to-talk capture only.
// Never hold the voice mutex while consulting the connection or sending.
fn pause_agent_delivery_for_ptt(status: &usb_serial::UsbConnectionStatus) -> bool {
    if status.transport != "usb" || status.runtime != "esp-p4" {
        return false;
    }
    let Ok(active) = active_device_voice_context().try_lock() else {
        // Retry on the next tick instead of blocking a capture transition.
        return true;
    };
    active.as_ref().is_some_and(|voice| {
        voice.wireless_route.is_none()
            && voice.board_device_id == status.board_device_id
            && voice.connection_id == status.connection_id
            && voice.boot_id == status.boot_id
            && !voice.final_requested.load(Ordering::Acquire)
            && !voice.cancelled.load(Ordering::Acquire)
            && !voice.final_handled.load(Ordering::Acquire)
            && voice.started_at.elapsed() < Duration::from_secs(32)
    })
}

/// Wake on Bridge commits, with periodic reconciliation for legacy writers.
pub(super) fn start_usb_state_forwarder(usb_manager: usb_serial::UsbSerialManager) {
    thread::spawn(move || {
        // macOS: os.tmpdir() in Node uses $TMPDIR (user-specific), not /tmp
        let tmp = env::var("TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| env::temp_dir());
        let state_dir = tmp.join("pet-manager-bridge-state");
        let speech_dir = tmp.join("pet-manager-bridge-speech");
        let mut last_enabled_refresh_ms: u64 = 0;
        let mut enabled_agents: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        let mut selected_agent: Option<String> = None;
        let mut last_source_signatures: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut last_speech_signatures: std::collections::HashMap<String, String> =
            std::collections::HashMap::new();
        let mut last_active_signature = String::new();
        let mut last_active_speech_text = String::new();
        let mut last_stats_signature = String::new();
        let mut last_disabled_filter_signature = String::new();
        let mut last_ssh_fallback_signature = String::new();
        let mut last_ssh_fallback_attempt_ms: u64 = 0;
        let mut last_ssh_fallback_error_ms: u64 = 0;
        let mut last_connection_id = String::new();
        let mut changes = agent_session_feed::bridge_changes::Listener::default();
        loop {
            changes.wait();

            let now_ms = current_timestamp_ms();
            #[cfg(target_os = "macos")]
            ensure_ble_bind_when_usb_idle(&usb_manager, now_ms);

            let status = usb_manager.link_status();
            if !status.connected {
                if !last_connection_id.is_empty() {
                    last_source_signatures.clear();
                    last_speech_signatures.clear();
                    last_active_signature.clear();
                    last_active_speech_text.clear();
                    last_stats_signature.clear();
                    last_disabled_filter_signature.clear();
                    last_ssh_fallback_signature.clear();
                    last_ssh_fallback_attempt_ms = 0;
                    last_connection_id.clear();
                }
                let ssh = resolve_ssh_state_fallback_target().is_some();
                #[cfg(target_os = "macos")]
                let ble = BLE_TRANSPORT.get().is_some();
                #[cfg(not(target_os = "macos"))]
                let ble = false;
                if !ssh && !ble {
                    changes.no_target();
                }
                if ssh && changes.scan_due(false) {
                    if let Some((source, payload)) = pick_best_usb_bridge_state(true, "")
                        .or_else(|| pick_best_usb_bridge_state(false, ""))
                    {
                        let signature = format!(
                            "{}|{}",
                            source,
                            serde_json::to_string(&payload).unwrap_or_default()
                        );
                        let retry_due = now_ms.saturating_sub(last_ssh_fallback_attempt_ms)
                            >= SSH_STATE_FALLBACK_RETRY_MS;
                        if signature != last_ssh_fallback_signature || retry_due {
                            last_ssh_fallback_signature = signature;
                            last_ssh_fallback_attempt_ms = now_ms;
                            match send_state_via_ssh_fallback(&source, &payload) {
                                Ok(()) => {
                                    eprintln!(
                                        "[state-forwarder] ssh fallback sent source={} -> {:?}",
                                        source,
                                        payload.get("state")
                                    );
                                }
                                Err(error) => {
                                    if now_ms.saturating_sub(last_ssh_fallback_error_ms)
                                        > SSH_STATE_FALLBACK_ERROR_LOG_MS
                                    {
                                        eprintln!(
                                            "[state-forwarder] ssh fallback skipped: {}",
                                            error
                                        );
                                        last_ssh_fallback_error_ms = now_ms;
                                    }
                                }
                            }
                        }
                    }
                }
                continue;
            }
            if !device_bindings::background_allowed(&status.board_device_id) {
                last_connection_id.clear();
                continue;
            }
            // Leave signatures and revision untouched. On release, select
            // fresh records after checking the current binding and expiry.
            // Heartbeats, approval and voice feedback have independent paths.
            if pause_agent_delivery_for_ptt(&status) {
                changes.defer_scan();
                continue;
            }
            let initialize_link = last_connection_id != status.connection_id;
            let mut force_replay = initialize_link;
            if force_replay {
                // Never initialize a new connection with the last link's cached target.
                last_enabled_refresh_ms = 0;
                last_source_signatures.clear();
                last_speech_signatures.clear();
                last_active_signature.clear();
                last_active_speech_text.clear();
                last_stats_signature.clear();
                last_disabled_filter_signature.clear();
                last_ssh_fallback_signature.clear();
                last_ssh_fallback_attempt_ms = 0;
                last_connection_id = status.connection_id.clone();
            }

            if now_ms.saturating_sub(last_enabled_refresh_ms) > 2500 {
                let previous_enabled_agents = enabled_agents.clone();
                let mut next_enabled_agents: std::collections::HashSet<String> =
                    std::collections::HashSet::new();
                let mut next_selected_agent: Option<String> = None;
                if let Ok(config_path) = get_bridge_profile_path() {
                    if let Ok(Some(profile)) = read_bridge_profile(&config_path) {
                        let normalized =
                            apply_bridge_profile_defaults(normalize_bridge_profile(profile));
                        if normalized.pending_follow.is_some() {
                            last_enabled_refresh_ms = 0;
                            continue;
                        }
                        next_selected_agent = normalize_agent_id(&normalized.selected_agent_id);
                        next_enabled_agents = normalized
                            .enabled_agents
                            .into_iter()
                            .filter_map(|id| normalize_agent_id(&id))
                            .collect();
                    }
                }
                let next_filter_signature = enabled_usb_filter_signature(&next_enabled_agents);
                if next_filter_signature != last_disabled_filter_signature
                    || selected_agent != next_selected_agent
                {
                    force_replay = true;
                    last_source_signatures.clear();
                    last_speech_signatures.clear();
                    last_active_signature.clear();
                    last_active_speech_text.clear();
                    last_stats_signature.clear();
                }
                if !next_enabled_agents.is_empty()
                    && next_filter_signature != last_disabled_filter_signature
                {
                    for source in disabled_for_link(
                        &status.runtime,
                        &previous_enabled_agents,
                        &next_enabled_agents,
                    ) {
                        let disabled_payload = build_disabled_usb_state_payload(&source);
                        match usb_manager.send_state(&source, &disabled_payload) {
                            Ok(_) => {
                                last_source_signatures.remove(&source);
                                last_speech_signatures.remove(&source);
                                eprintln!("[usb-forwarder] cleared disabled state/{}", source);
                            }
                            Err(e) => {
                                eprintln!("[usb-forwarder] clear disabled state error: {}", e)
                            }
                        }
                    }
                    last_disabled_filter_signature = next_filter_signature;
                } else if next_enabled_agents.is_empty() {
                    last_disabled_filter_signature.clear();
                }
                enabled_agents = next_enabled_agents;
                selected_agent = next_selected_agent;
                last_enabled_refresh_ms = now_ms;
            }

            if selected_agent.as_deref().is_some_and(|agent| {
                !usb_manager.session_follow_target_is_current(
                    &status.board_device_id,
                    &status.connection_id,
                    agent,
                )
            }) {
                last_enabled_refresh_ms = 0;
                continue;
            }

            // A changed binding or filter always forces the first replay.
            if !changes.scan_due(force_replay) {
                continue;
            }
            forward_usb_speech_updates(
                &usb_manager,
                &speech_dir,
                &status.board_device_id,
                &selected_agent,
                &mut last_speech_signatures,
                now_ms,
            );

            let mut seen_sources: std::collections::HashSet<String> =
                std::collections::HashSet::new();
            let mut best_payload_by_source: std::collections::HashMap<
                String,
                (serde_json::Value, String, i32, u64),
            > = std::collections::HashMap::new();
            let mut best_state_score = i32::MIN;
            let mut best_source_score = i32::MIN;
            let mut best_ts_ms = 0u64;
            let mut best_source = String::new();
            let mut best_payload: Option<serde_json::Value> = None;
            let mut best_signature = String::new();
            let mut best_stats_payload: Option<serde_json::Value> = None;
            let mut best_stats_ts_ms = 0u64;

            for row in agent_session_feed::bridge_changes::snapshots(
                agent_session_feed::bridge_changes::Kind::State,
                &state_dir,
                selected_agent.as_deref().unwrap_or_default(),
                now_ms,
            ) {
                let source = usb_state_source_from_file_stem(&row.key);
                if !usb_source_allowed_by_follow(&source, &selected_agent) {
                    continue;
                }
                let payload = &row.value;
                let ts_ms = payload
                    .get("tsMs")
                    .and_then(|value| value.as_u64())
                    .unwrap_or(0);
                if ts_ms >= best_stats_ts_ms {
                    if let Some(stats_payload) = compact_usb_daily_stats_payload(&source, payload) {
                        best_stats_payload = Some(stats_payload);
                        best_stats_ts_ms = ts_ms;
                    }
                }
                if !usb_state_matches(&status.board_device_id, &source, &row.key, payload) {
                    continue;
                }
                let Some(current_state_score) = live_state_score(payload, ts_ms, current_timestamp_ms()) else {
                    continue;
                };

                let compact_payload = compact_usb_state_payload(&source, payload);
                let compact_signature = serde_json::to_string(&compact_payload).unwrap_or_default();

                let current_source_score = score_usb_source(&source);
                let existing_source_score = best_payload_by_source
                    .get(&source)
                    .map(|(_, _, state_score, state_ts_ms)| (*state_score, *state_ts_ms));
                let replace_source_payload = should_replace_usb_source_state(
                    existing_source_score,
                    current_state_score,
                    ts_ms,
                );
                if replace_source_payload {
                    best_payload_by_source.insert(
                        source.clone(),
                        (
                            compact_payload.clone(),
                            compact_signature.clone(),
                            current_state_score,
                            ts_ms,
                        ),
                    );
                }

                let is_better = current_state_score > best_state_score
                    || (current_state_score == best_state_score && ts_ms > best_ts_ms)
                    || (current_state_score == best_state_score
                        && ts_ms == best_ts_ms
                        && current_source_score > best_source_score);
                if is_better {
                    best_source = source.clone();
                    best_payload = Some(compact_payload);
                    best_state_score = current_state_score;
                    best_source_score = current_source_score;
                    best_ts_ms = ts_ms;
                    best_signature = compact_signature;
                }
            }

            // Snapshot collection can span the start of a new recording.
            if pause_agent_delivery_for_ptt(&status) {
                changes.defer_scan();
                continue;
            }
            if let Some(stats_payload) = best_stats_payload {
                let stats_signature = serde_json::to_string(&stats_payload).unwrap_or_default();
                if stats_signature != last_stats_signature {
                    match usb_manager.send("runtime/stats", &stats_payload) {
                        Ok(_) => {
                            last_stats_signature = stats_signature;
                            eprintln!(
                                "[usb-forwarder] sent runtime/stats(source={})",
                                stats_payload
                                    .get("source")
                                    .and_then(|value| value.as_str())
                                    .unwrap_or("")
                            );
                        }
                        Err(error) => {
                            eprintln!("[usb-forwarder] send runtime/stats error: {}", error)
                        }
                    }
                }
            }

            for (source, (compact_payload, compact_signature, _, _)) in best_payload_by_source {
                seen_sources.insert(source.clone());
                if last_source_signatures.get(&source).map(|s| s.as_str())
                    == Some(compact_signature.as_str())
                {
                    continue;
                }
                match usb_manager.send_state(&source, &compact_payload) {
                    Ok(_) => {
                        last_source_signatures.insert(source.clone(), compact_signature);
                        eprintln!(
                            "[usb-forwarder] sent state/{} -> {:?}",
                            source,
                            compact_payload.get("state")
                        );
                        if let Some(speech_payload) =
                            build_usb_speech_payload_from_state(&source, &compact_payload)
                        {
                            let speech_signature =
                                serde_json::to_string(&speech_payload).unwrap_or_default();
                            if last_speech_signatures.get(&source).map(|s| s.as_str())
                                != Some(speech_signature.as_str())
                            {
                                match usb_manager.send("speech/text", &speech_payload) {
                                    Ok(_) => {
                                        last_speech_signatures
                                            .insert(source.clone(), speech_signature);
                                    }
                                    Err(e) => {
                                        eprintln!("[usb-forwarder] send_speech error: {}", e)
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => eprintln!("[usb-forwarder] send_state error: {}", e),
                }
            }

            last_source_signatures.retain(|source, _| seen_sources.contains(source));

            let base_payload = match best_payload {
                Some(payload) => payload,
                None => {
                    // Initialize only on a fresh connection. A membership edit
                    // must not clear a current bubble or an exact session.
                    if initialize_link {
                        if let Some(source) = initial_idle_source(
                            &status.runtime, selected_agent.as_deref(), &enabled_agents,
                        ) {
                            let idle = lan_agent::initial_follow_status(source, None);
                            if usb_session_binding_allows(&status.board_device_id, source, &idle) {
                                if let Ok(generation) = status.connection_id.parse::<u64>() {
                                    let _ = usb_manager.send_follow_change_for_connection(
                                        &status.board_device_id, generation, &format!("state/{source}"), &idle,
                                    );
                                }
                            }
                        }
                    }
                    continue;
                }
            };
            let mut active_payload = base_payload.clone();
            if let Some(object) = active_payload.as_object_mut() {
                object.insert("activeTopic".to_string(), serde_json::json!(true));
                object.insert("source".to_string(), serde_json::json!(best_source.clone()));
            }

            let active_signature = format!("{}|{}", best_source, best_signature);
            if active_signature == last_active_signature {
                continue;
            }

            // P4 interprets state/<name> as a real agent. Its named frame
            // already went out above; the legacy alias would rename it "active".
            if status.runtime.eq_ignore_ascii_case("esp-p4") {
                if last_source_signatures.get(&best_source) == Some(&best_signature) {
                    last_active_signature = active_signature;
                    usb_replay::store(&status, &best_source, &base_payload);
                }
                continue;
            }
            match usb_manager.send_state("active", &active_payload) {
                Ok(_) => {
                    last_active_signature = active_signature;
                    usb_replay::store(&status, &best_source, &base_payload);
                    if let Some(speech_text) =
                        build_usb_active_speech_text(&best_source, &base_payload)
                    {
                        if speech_text != last_active_speech_text {
                            match usb_manager.send_speech(&speech_text) {
                                Ok(_) => {
                                    last_active_speech_text = speech_text.clone();
                                    eprintln!(
                                        "[usb-forwarder] sent speech(active source={})",
                                        best_source
                                    );
                                }
                                Err(error) => {
                                    eprintln!("[usb-forwarder] send active speech error: {}", error)
                                }
                            }
                        }
                    }
                    eprintln!(
                        "[usb-forwarder] sent state/active(source={}) -> {:?}",
                        best_source,
                        active_payload.get("state")
                    );
                }
                Err(e) => eprintln!("[usb-forwarder] send_state error: {}", e),
            }
        }
    });
}

#[cfg(test)]
mod follow_delivery_tests {
    use super::*;

    #[test]
    fn minimax_bridge_states_and_reply_follow_only_the_selected_p4_session() {
        use crate::usb_serial::{BleLinkBackend, UsbConnectionStatus, UsbSerialManager};
        use serde_json::{json, Value};
        use std::sync::{Arc, Mutex};

        // Exercise the shared follow scope and wire format without opening a port,
        // reading the user's bridge files, or changing the real queue.
        const BOARD: &str = "p4-aabbccddeeff";
        const GEN: u64 = crate::ble_transport::BLE_GENERATION_BIT | 7;
        const SESSION: &str = "12345678-abcd-4321-abcd-123456789012";
        #[derive(Default)]
        struct Link(Mutex<Vec<Value>>);
        impl BleLinkBackend for Link {
            fn status(&self) -> UsbConnectionStatus {
                UsbSerialManager::ble_status_from_hello(
                    GEN,
                    &json!({"boardDeviceId": BOARD, "runtime": "esp-p4",
                        "capabilities": {"debugBootId": "1234567890abcdef"}}),
                )
            }
            fn verify_current_board(&self, board: &str, generation: u64) -> Result<(), String> {
                assert_eq!((board, generation), (BOARD, GEN));
                Ok(())
            }
            fn send_line_bound(&self, generation: u64, line: &str) -> Result<(), String> {
                assert_eq!(generation, GEN);
                self.0
                    .lock()
                    .unwrap()
                    .push(serde_json::from_str(line).unwrap());
                Ok(())
            }
        }

        let selected = normalize_agent_id("MiniMax Agent");
        let enabled = HashSet::from(["mimocode".into(), "codex".into(), "minimax".into()]);
        let key = "minimax--session-0123456789abcdef01234567";
        let source = usb_state_source_from_file_stem(key);
        assert_eq!(source, "minimax");
        assert!(KNOWN_USB_STATE_SOURCES.contains(&source.as_str()));
        assert_eq!(selected_agent_to_channel_id(&source), "minimax");
        assert_eq!(usb_source_display_name(&source), "MiniMax Code");
        assert_eq!(
            initial_idle_source("esp-p4", selected.as_deref(), &enabled),
            Some("minimax")
        );
        assert!(usb_source_allowed_by_follow(&source, &selected));
        assert!(!usb_source_allowed_by_follow("mimocode", &selected));
        assert!(state_scope_matches(key, true));
        assert!(!state_scope_matches(key, false));

        let manager = UsbSerialManager::new();
        let link = Arc::new(Link::default());
        manager.set_ble_backend(link.clone());
        manager
            .send_follow_change_for_connection(
                BOARD,
                GEN,
                "control/remote-cli-binding",
                &json!({"enabled":true, "targetSource":source}),
            )
            .unwrap();
        manager
            .send_session_current_for_connection(
                BOARD,
                GEN,
                &json!({"agentId":source, "sessionId":SESSION}),
            )
            .unwrap();
        for (state, event, content) in [
            ("working", "session.pre", "正在处理"),
            ("waiting_user", "minimax.waiting_user", "等待确认"),
            ("working", "minimax.working", "正在使用工具"),
            ("speaking", "minimax.speaking", "正在回复"),
            ("done", "minimax.done", "这是完整答复"),
        ] {
            let raw = json!({"channel":"minimax-local", "source":source, "sessionId":SESSION,
                "state":state, "event":event, "tsMs":40000,
                "display":{"title":"测试会话", "content":content}});
            assert!(live_state_score(&raw, 40_000, 40_001).is_some());
            let payload = compact_usb_state_payload(&source, &raw);
            manager.send_state(&source, &payload).unwrap();
            let frames = link.0.lock().unwrap();
            let wire = frames.last().unwrap();
            assert_eq!(wire["topic"], "state/minimax");
            assert_eq!(wire["payload"]["source"], "minimax");
            assert_eq!(wire["payload"]["sessionId"], SESSION);
            assert_eq!(wire["payload"]["state"], state);
            assert_eq!(wire["payload"]["displayContent"], content);
        }
        let reply = json!({"source":source, "sessionId":SESSION, "status":"done",
            "displayTitle":"测试会话", "displayContent":"这是完整答复"});
        manager.send("speech/text", &reply).unwrap();
        assert!(manager.send_state("mimocode", &reply).is_err());
        let mut stale = reply.clone();
        stale["sessionId"] = json!("other");
        assert!(manager.send("speech/text", &stale).is_err());
        {
            let frames = link.0.lock().unwrap();
            assert_eq!(frames.len(), 8);
            assert_eq!(frames[7]["topic"], "speech/text");
            assert_eq!(frames[7]["payload"]["displayContent"], "这是完整答复");
        }
        // A waiting card in a different session cannot steal the selected
        // session's bubble, even when the user switches back immediately.
        let waiting = json!({"source":source, "sessionId":"other", "status":"waiting_user",
            "displayTitle":"测试会话二", "displayContent":"等待确认"});
        for (id, current, other) in [("other", &waiting, &reply), (SESSION, &reply, &waiting)] {
            manager
                .send_session_current_for_connection(
                    BOARD,
                    GEN,
                    &json!({"agentId":source, "sessionId":id}),
                )
                .unwrap();
            assert!(manager.send("speech/text", other).is_err());
            manager.send("speech/text", current).unwrap();
            let frames = link.0.lock().unwrap();
            assert_eq!(frames.last().unwrap()["payload"]["sessionId"], id);
        }
    }

    #[test]
    fn p4_initial_and_reconnected_links_only_initialize_the_active_agent() {
        let next = HashSet::from(["workbuddy".to_owned()]);
        for old in [HashSet::new(), HashSet::from(["codex".to_owned()])] {
            assert!(disabled_for_link("esp-p4", &old, &next).is_empty());
            assert!(disabled_for_link("legacy", &old, &next).contains("codex"));
        }
        assert_eq!(initial_idle_source("esp-p4", Some("workbuddy"), &next), Some("workbuddy"));
        assert_eq!(initial_idle_source("esp-p4", Some("codex"), &next), None);
        assert_eq!(initial_idle_source("esp-p4", None, &next), None);
        assert_eq!(initial_idle_source("legacy", Some("workbuddy"), &next), None);
    }

    #[test]
    fn session_only_errors_cannot_steal_the_auto_source_or_outlive_status_ttl() {
        let error = serde_json::json!({"state":"error","sessionId":"A"});
        let working = serde_json::json!({"state":"working","sessionId":"B"});
        let key = "deepseek-harness--session-aaaaaaaaaaaaaaaaaaaaaaaa";
        assert!(!state_scope_matches(key, false));
        assert!(state_scope_matches(key, true));
        assert!(state_scope_matches("deepseek-harness", false));
        assert!(live_state_score(&working, 49_000, 50_000) > live_state_score(&error, 25_000, 50_000));
        assert_eq!(live_state_score(&error, 19_999, 50_000), None);
        assert_eq!(live_state_score(&working, 50_001, 50_000), None);
    }
}
