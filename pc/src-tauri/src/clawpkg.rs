/*
 * [Input] .clawpkg zip/directory files, dashboard safe content/visual slots, bounded PNG sprite sheets, and per-component buttons.json records.
 * [Output] Shared package validation/preview plus game/tool kind and COMPONENT_DASHBOARD_V1 payload rendering,
 *          including v3/v4 runtimes, modern scene shapes, animated sprites, P4 vars compatibility,
 *          four-effect rules, button count, label-byte, allowed-event, and overlap guards.
 * [Pos] .clawpkg contract node in pc/src-tauri/src
 * [Sync] If this file changes, update `pc/.folder.md` and the mirrored frontend contract.
 */

use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::io::Read;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClawpkgManifestPreview {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub dashboard: HashMap<String, String>,
    pub sync_requirements: ComponentSyncRequirements,
}

pub(crate) const LEGACY_AUDIO_SYNC_BLOCK: &str =
    "此包使用已停用的 audio.player。请按 PetUI 本地媒体服务桥（local-media）重新创作和打包。";

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentSyncRequirements {
    pub(crate) blocked_reason: Option<&'static str>,
    usb_capabilities: BTreeMap<&'static str, &'static str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    minimum_limits: BTreeMap<&'static str, usize>,
}

impl ComponentSyncRequirements {
    pub(crate) fn from_runtime(runtime: &serde_json::Value) -> Self {
        let mut result = Self::default();
        if runtime.get("accessory").is_some() {
            result.usb_capabilities.insert("widgetBleAccessory", "p4-ble-read-v1");
        }
        if runtime.get("hardware").is_some() {
            result.usb_capabilities.insert("widgetMicLevel", "microphone-level-v1");
        }
        if runtime["media"]["source"] == "audio.player" {
            result.blocked_reason = Some(LEGACY_AUDIO_SYNC_BLOCK);
        }
        if runtime.get("hachiCredentials").is_some() {
            result.usb_capabilities.insert("widgetCredentialStore", HACHI_CREDENTIAL_STORE);
        }
        if runtime.get("hachiNetwork").is_some() {
            result.usb_capabilities.insert("widgetWasmNetwork", crate::component_network::PROFILE);
            if runtime["hachiNetwork"]["backgroundInbox"] == true {
                result.usb_capabilities.insert("widgetBackgroundInbox", "component-inbox-v1");
            }
            if runtime["hachiNetwork"]["sealedMessages"] == true {
                result.usb_capabilities.insert("widgetSealedMessages", "component-box-v1");
            }
            if runtime["hachiNetwork"].get("localCredentials").is_some() {
                result.usb_capabilities.insert("widgetLocalCredentials", crate::component_network::LOCAL_CREDENTIAL_PROFILE);
            }
            if runtime["hachiNetwork"].get("sessionCredentials").is_some() {
                result.usb_capabilities.insert("widgetSessionCredentials", "component-credentials-boot-v1");
            }
            if runtime["hachiNetwork"].get("wss").is_some() {
                result.usb_capabilities.insert("widgetWasmWss", crate::component_network::WSS_PROFILE);
            }
            if runtime["hachiNetwork"].get("credentials").is_some() {
                result.usb_capabilities.insert("widgetComponentCredentials", crate::component_network::CREDENTIAL_PROFILE);
            }
        }
        if runtime.get("hachiWasm").is_some() {result.usb_capabilities.insert("widgetWasm","hachi-wasm-v1");}
        if runtime["hachiCanvas"] == HACHI_NATIVE_CANVAS {result.usb_capabilities.insert("widgetWasmCanvas",HACHI_NATIVE_CANVAS);}
        for profile in HACHI_RENDER_PROFILES {
            if runtime[profile.declaration] == profile.version {
                result.usb_capabilities.insert(profile.capability, profile.version);
                result.usb_capabilities.insert("widgetWasmRaster", HACHI_NATIVE_CANVAS);
            }
        }
        if runtime["hachiAudio"] == crate::wasm_audio::PROFILE {
            result.usb_capabilities.insert("widgetWasmAudio", crate::wasm_audio::PROFILE);
        }
        if runtime["hachiHost"] == HACHI_HOST_PROFILE {result.usb_capabilities.insert("widgetWasmHost",HACHI_HOST_PROFILE);}
        if runtime["hachiData"] == HACHI_DATA_PROFILE {result.usb_capabilities.insert("widgetWasmData",HACHI_DATA_PROFILE);}
        if runtime["data"]["source"] == "wifi.feed" {
            result.usb_capabilities.insert("widgetWifiFeed", "p4-wifi-feed-v1");
            if runtime["data"].get("connection").is_some() {
                let kind = runtime["data"]["connection"]["type"].as_str();
                if kind != Some("mqtt-public") {
                    result.usb_capabilities.insert("widgetPrivateFeed", private_feed::CAPABILITY);
                }
                if matches!(kind, Some("https-submit" | "mqtt-publish")) {
                    result.usb_capabilities.insert("widgetScopedWrite", "p4-scoped-write-v1");
                } else if kind == Some("mqtt-public") {
                    result.usb_capabilities.insert("widgetPublicMqtt", "p4-public-mqtt-v1");
                }
            }
            if runtime["data"].get("response_map").is_some() {
                result.usb_capabilities.insert(wifi_feed_map::CAPABILITY, wifi_feed_map::VERSION);
            }
        }
        if runtime["data"]["source"] == "wifi.feed" && runtime["data"].get("http").is_some() {
            result.usb_capabilities.insert("widgetWifiFeedHttp", "p4-wifi-feed-http-v1");
        }
        if runtime["media"]["source"] == "wifi.audio" {
            result.usb_capabilities.insert("widgetWifiAudio", "p4-wifi-audio-v1");
            if wifi_audio_manifest::playlist_uses_hls_or_aac(&runtime["media"]["playlist"]) {
                result.usb_capabilities.insert("widgetWifiAudioHls", "p4-wifi-audio-hls-v1");
            }
        }
        let surface = &runtime["surface"];
        if surface["services"] == crate::service_bridge::surface::DEVICE_ENGINE {
            result.usb_capabilities.extend([
                ("widgetServiceBridge", crate::service_bridge::surface::DEVICE_ENGINE),
                ("widgetAppSurface", "p4-app-surface-v1"),
                ("widgetAppGraphics", "p4-app-graphics-v1"),
                ("widgetVariableBindings", "p4-variable-bindings-v1"),
                ("widgetAppHost", "p4-app-host-v1"),
                ("widgetHostContext", "p4-host-context-v1"),
                ("widgetInput", "p4-input-v1"),
            ]);
        }
        if surface.get("collection_view").is_some() {
            result.usb_capabilities.insert("widgetHostCollection", crate::app_host_collection::ENGINE);
        }
        result
    }

    pub(crate) fn check_usb(&self, capabilities: &serde_json::Value) -> Result<(), String> {
        if let Some(reason) = self.blocked_reason {
            return Err(reason.into());
        }
        for (&key, &needed) in &self.minimum_limits {
            if let Some(limit) = capabilities.get(key) {
                if limit.as_u64().unwrap_or(0) < needed as u64 {
                    return Err(format!("组件需要 {key} 至少为 {needed}，当前设备报告 {limit}。"));
                }
            }
        }
        let missing = self.usb_capabilities.iter()
            .filter_map(|(&key, &version)| {
                (capabilities[key].as_str() != Some(version)).then(|| format!("{key}={version}"))
            })
            .collect::<Vec<_>>();
        if missing.is_empty() {
            Ok(())
        } else {
            let missing_storage = ["widgetCredentialStore", "widgetLocalCredentials", "widgetComponentCredentials", "widgetSessionCredentials"]
                .iter().any(|&key| self.usb_capabilities.get(key).is_some_and(|&v| capabilities[key] != v));
            let hint = if missing_storage { "请升级设备固件。" } else { "请检查实际固件版本和设备握手。" };
            Err(format!("当前设备未声明组件所需能力：{}。{hint}", missing.join("、")))
        }
    }

    pub(crate) fn requires_usb_capabilities(&self) -> bool {
        !self.usb_capabilities.is_empty()
    }

    pub(crate) fn check_unnegotiated_transport(&self) -> Result<(), String> {
        if let Some(reason) = self.blocked_reason {
            return Err(reason.into());
        }
        if self.requires_usb_capabilities() {
            return Err("此组件需要通过 USB 握手确认服务能力。请连接 USB 设备后同步。".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateClawpkgResult {
    pub ok: bool,
    pub manifest: Option<ClawpkgManifestPreview>,
    pub errors: Vec<String>,
}

const REQUIRED_FILES: &[&str] = &[
    "component.json",
    "negative-screen.json",
    "buttons.json",
    "runtime/widget.json",
    "share.json",
];
const REQUIRED_DIRS: &[&str] = &["runtime/", "assets/"];
pub(crate) const CLAWPKG_MAX_ARCHIVE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const CLAWPKG_MAX_ENTRIES: usize = 128;
pub(crate) const CLAWPKG_MAX_ENTRY_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const CLAWPKG_MAX_EXPANDED_BYTES: u64 = 16 * 1024 * 1024;
const P4_WIDGET_JSON_MAX_BYTES: usize = 4095;
const P4_BUTTONS_JSON_MAX_BYTES: usize = 2047;
const P4_WIDGET_MAX_EFFECTS: usize = 4;
const P4_RUNTIME_ENGINE_V3: &str = "p4-bounded-runtime-v3";
pub(crate) const P4_RUNTIME_ENGINE_V4: &str = "p4-bounded-runtime-v4";
const P4_RUNTIME_ENGINES: &[&str] = &[P4_RUNTIME_ENGINE_V3, P4_RUNTIME_ENGINE_V4];
const P4_SCENE_MAX_ENTITIES: usize = 12;
const P4_SCENE_MAX_RULES: usize = 20;
const P4_SCENE_MAX_OPS: usize = 4;
const P4_SCENE_SHAPES: &[&str] = &[
    "rect",
    "player-ship",
    "enemy-ship",
    "bullet",
    "star",
    "paddle",
    "ball",
    "circle",
    "capsule",
    "triangle",
    "diamond",
    "heart",
    "cloud",
    "coin",
    "character",
];
#[allow(dead_code)]
const P4_SCENE_MAX_SPRITES: usize = 4;
const P4_SCENE_MAX_SPRITE_FRAMES: i64 = 8;
#[allow(dead_code)]
const P4_SCENE_MAX_SPRITE_PIXELS: i64 = 4096;
const P4_SCENE_SPRITE_MIN_DIMENSION: i64 = 8;
const P4_SCENE_SPRITE_MAX_DIMENSION: i64 = 64;
const P4_SCENE_SPRITE_MIN_FPS: i64 = 1;
const P4_SCENE_SPRITE_MAX_FPS: i64 = 20;
const P4_SCENE_SPRITE_MAX_SOURCE_BYTES: usize = 128 * 1024;
const P4_WIDGET_MAX_VARS: usize = 8;
const P4_QUOTA_ENGINE: &str = "p4-quota-v2";
/// p4-quota-v2 ceilings; every other package keeps the v1 numbers.
fn p4_quota_v2(widget: &serde_json::Value) -> bool { widget["quota"] == P4_QUOTA_ENGINE }
fn p4_quota_v3(widget: &serde_json::Value) -> bool { widget["quota"] == "p4-quota-v3" }
const P4_WIDGET_VAR_NAME_MAX_BYTES: usize = 31;
const P4_WIDGET_STRING_VAR_MAX_BYTES: usize = 63;
const P4_WIDGET_INT_MIN: i64 = -1_000_000_000;
const P4_WIDGET_INT_MAX: i64 = 1_000_000_000;
const COMPONENT_BUTTON_MAX_BINDINGS: usize = 8;
const COMPONENT_BUTTON_LABEL_MAX_BYTES: usize = 30;
pub(crate) const COMPONENT_BUTTON_EVENTS: &[&str] = &[
    "screen.region.tap",
    "screen.region.long_press",
    "button.sw1.short_press",
    "button.sw2.short_press",
    "button.sw3.short_press",
    "button.sw1.double_press",
    "button.sw2.double_press",
    "button.sw3.double_press",
    "button.encoder.short_press",
    "button.encoder.long_press",
    "knob.rotate_cw",
    "knob.rotate_ccw",
    "joystick.up",
    "joystick.down",
    /* Backward-compatible alias used by older packages. New packages should
    declare the two directions separately so each action stays editable. */
    "knob.rotate_cw / knob.rotate_ccw",
];

fn valid_component_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty()
        && bytes.len() < 48
        && bytes[0].is_ascii_lowercase()
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-' || *byte == b'_'
        })
}

/// (slot_id, max_utf8_bytes). MUST mirror pc/src/lib/clawpkg-contract.js.
pub const COMPONENT_DASHBOARD_V1_SLOTS: &[(&str, usize)] = &[
    ("title", 60),
    ("eyebrow", 90),
    ("headline", 156),
    ("metricLabel", 90),
    ("metricValue", 60),
    ("metricUnit", 30),
    ("badge", 12),
    ("note", 156),
    ("footer", 156),
    /* progress: serialized as "<0-100>:<label>" by validator (negative-screen.json
    carries it as {value, label} object that gets flattened on read). */
    ("progress", 64),
    ("visualStyle", 16),
    ("visualPalette", 16),
    ("visualLayout", 16),
    ("visualSprite", 16),
];

fn component_visual_slot_values(slot: &str) -> Option<&'static [&'static str]> {
    match slot {
        "visualStyle" => Some(&["classic", "pixel", "clean"]),
        "visualPalette" => Some(&[
            "candy", "sunset", "mint", "arcade", "ocean", "forest", "ember", "mono",
        ]),
        "visualLayout" => Some(&["arcade", "scoreboard", "tool"]),
        "visualSprite" => Some(&[
            "music",
            "target",
            "trophy",
            "star",
            "bolt",
            "coffee",
            "timer",
            "droplet",
            "gauge",
            "blocks",
            "snake",
            "flappy",
            "mole-ready",
            "mole-left",
            "mole-center",
            "mole-right",
        ]),
        _ => None,
    }
}

fn validate_component_buttons(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(button_bytes) = files.get("buttons.json") else {
        return;
    };
    let value: serde_json::Value = match serde_json::from_slice(button_bytes) {
        Ok(value) => value,
        Err(error) => {
            errors.push(format!("buttons.json 解析失败: {}", error));
            return;
        }
    };
    let Some(bindings) = value.as_array() else {
        errors.push("buttons.json 必须是数组".to_string());
        return;
    };
    if bindings.len() > COMPONENT_BUTTON_MAX_BINDINGS {
        errors.push(format!(
            "buttons.json 最多允许 {} 个按钮动作",
            COMPONENT_BUTTON_MAX_BINDINGS
        ));
    }
    let mut events = HashSet::new();
    let mut actions = HashSet::new();
    let is_media = files.get("runtime/widget.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .is_some_and(|runtime| runtime["media"]["source"] == "audio.player");
    for (index, binding) in bindings.iter().enumerate() {
        let Some(object) = binding.as_object() else {
            errors.push(format!("buttons.json 第 {} 项必须是对象", index + 1));
            continue;
        };
        for field in ["action", "control", "event", "label"] {
            if object
                .get(field)
                .and_then(|item| item.as_str())
                .map(str::trim)
                .unwrap_or("")
                .is_empty()
            {
                errors.push(format!(
                    "buttons.json 第 {} 项缺少非空字段 {}",
                    index + 1,
                    field
                ));
            }
        }
        let event = object
            .get("event")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .unwrap_or("");
        let action = object
            .get("action")
            .and_then(|item| item.as_str())
            .map(str::trim)
            .unwrap_or("");
        // Packages can propose a fixed navigation step, never a keycode or macro.
        if action.starts_with("usb-hid.") && (!matches!(event,
            "button.sw1.short_press" | "button.sw2.short_press" | "button.sw3.short_press")
            || !matches!(action,
                "usb-hid.page-up" | "usb-hid.page-down" | "usb-hid.left" | "usb-hid.right" |
                "usb-hid.up" | "usb-hid.down" | "usb-hid.scroll-up" | "usb-hid.scroll-down" |
                "usb-hid.move-left" | "usb-hid.move-right" | "usb-hid.move-up" | "usb-hid.move-down")
            || object["event"] != event || object["action"] != action)
        {
            errors.push(format!("buttons.json 第 {} 项只允许实体按键短按请求单次 USB 导航", index + 1));
        }
        if !action.is_empty() && !actions.insert(action.to_string()) {
            errors.push(format!("buttons.json 动作 {} 重复，无法独立换键", action));
        }
        if !event.is_empty() {
            if !COMPONENT_BUTTON_EVENTS.contains(&event)
                && !(is_media && event == "button.sw1.long_press" && action == "media.lyrics") {
                errors.push(format!(
                    "buttons.json 第 {} 项含未知事件 {}",
                    index + 1,
                    event
                ));
            }
            let event_slots = if event == "knob.rotate_cw / knob.rotate_ccw" {
                vec!["knob.rotate_cw", "knob.rotate_ccw"]
            } else {
                vec![event]
            };
            if event_slots.iter().any(|slot| events.contains(*slot)) {
                errors.push(format!("buttons.json 事件 {} 与已有绑定冲突", event));
            }
            events.extend(event_slots.into_iter().map(str::to_string));
        }
        let label = object
            .get("label")
            .and_then(|item| item.as_str())
            .unwrap_or("");
        if label.len() > COMPONENT_BUTTON_LABEL_MAX_BYTES {
            errors.push(format!(
                "buttons.json 第 {} 项标签超出 {} 字节上限",
                index + 1,
                COMPONENT_BUTTON_LABEL_MAX_BYTES
            ));
        }
    }
}

#[cfg(test)]
#[path = "../../scripts/fixtures/device-json-tests.rs"]
mod device_json_tests;

fn validate_p4_compact_json_sizes(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    for (path, max_bytes) in [
        ("runtime/widget.json", P4_WIDGET_JSON_MAX_BYTES),
        ("buttons.json", P4_BUTTONS_JSON_MAX_BYTES),
    ] {
        let Some(bytes) = files.get(path) else {
            continue;
        };
        let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(bytes) else {
            continue;
        };
        if path == "runtime/widget.json" {
            if let Some(widget) = value.as_object_mut() {
                complete_p4_runtime_containers(widget);
            }
        }
        let Ok(compact) = serde_json::to_vec(&value) else {
            continue;
        };
        let max_bytes=if path=="runtime/widget.json"&&p4_quota_v3(&value){12287}else if path=="runtime/widget.json"&&(value["surface"]["graphics"]=="p4-app-graphics-v1"||p4_quota_v2(&value)){8191}else{max_bytes};
        if compact.len() > max_bytes {
            errors.push(format!(
                "{} 压缩后为 {} 字节，超过 P4 {} 字节上限",
                path,
                compact.len(),
                max_bytes
            ));
        }
    }
}

fn validate_p4_device_json_strings(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    // Private PC documents and binary assets are NOT C-string device inputs.
    for path in ["component.json", "negative-screen.json", "buttons.json", "runtime/widget.json"] {
        let Some(bytes) = files.get(path) else { continue; };
        let value: serde_json::Value = match serde_json::from_slice(bytes) {
            Ok(value) => value,
            Err(_) => {
                errors.push(format!("{} 不是有效 UTF-8 JSON，或超过解析上限", path));
                continue;
            }
        };
        if !p4_json_depth_within(&value) {
            errors.push(format!("{} 的设备 JSON 嵌套层级超过 32", path));
        } else if !p4_json_strings_no_nul(&value) {
            errors.push(format!("{} 的设备字符串不能包含 NUL", path));
        }
    }
}

pub(crate) fn p4_json_depth_within(value: &serde_json::Value) -> bool {
    fn visit(value: &serde_json::Value, depth: usize) -> bool {
        match value {
            serde_json::Value::Array(items) => depth < 32 && items.iter().all(|v| visit(v, depth + 1)),
            serde_json::Value::Object(items) => depth < 32 && items.values().all(|v| visit(v, depth + 1)),
            _ => true,
        }
    }
    visit(value, 0)
}

fn valid_p4_var_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= P4_WIDGET_VAR_NAME_MAX_BYTES
        && bytes.iter().all(|byte| {
            byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-' || *byte == b'.'
        })
}

// Values here have already passed serde_json's UTF-8/syntax/depth checks.
// Inspect keys as well as values before any cJSON C-string boundary can lose
// their lengths. No coercion, truncation or mutation of the original data.
pub(crate) fn p4_json_strings_no_nul(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(s) => !s.contains('\0'),
        serde_json::Value::Array(a) => a.iter().all(p4_json_strings_no_nul),
        serde_json::Value::Object(o) => o.iter().all(|(k,v)| !k.contains('\0') && p4_json_strings_no_nul(v)),
        _ => true,
    }
}

pub(crate) fn validate_p4_vars_object(
    vars: &serde_json::Map<String, serde_json::Value>,
) -> Result<(), String> {
    validate_p4_vars_object_capped(vars, P4_WIDGET_MAX_VARS)
}

/// Explicit profile ceilings: v1/v2 use 63-byte strings; the negotiated v3
/// ceiling of 32 variables permits 127 bytes. Callers must negotiate the profile.
pub(crate) fn validate_p4_vars_object_capped(
    vars: &serde_json::Map<String, serde_json::Value>,
    max_vars: usize,
) -> Result<(), String> {
    let max_string_bytes=if max_vars==32 {127}else{P4_WIDGET_STRING_VAR_MAX_BYTES};
    if vars.len() > max_vars {
        return Err(format!(
            "runtime/widget.json.vars 最多允许 {} 个变量",
            max_vars
        ));
    }
    for (name, declaration) in vars {
        if name.contains('\0') || !p4_json_strings_no_nul(declaration) {
            return Err("runtime/widget.json.vars 的设备字符串不能包含 NUL".into());
        }
        let label = format!("runtime/widget.json.vars.{}", name);
        if !valid_p4_var_name(name) {
            return Err(format!("{} 的变量名无效", label));
        }
        let declaration = declaration
            .as_object()
            .ok_or_else(|| format!("{} 必须是对象", label))?;
        if let Some(field) = declaration
            .keys()
            .find(|field| !matches!(field.as_str(), "type" | "init"))
        {
            return Err(format!(
                "{} 含固件不支持的字段 {}；只允许 type 和 init",
                label, field
            ));
        }
        let var_type = declaration
            .get("type")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !matches!(var_type, "int" | "string") {
            return Err(format!("{}.type 只能是 int 或 string", label));
        }
        let Some(init) = declaration.get("init") else {
            continue;
        };
        if var_type == "int" {
            let Some(value) = init.as_i64() else {
                return Err(format!(
                    "{}.init 必须是 {}..{} 的整数",
                    label, P4_WIDGET_INT_MIN, P4_WIDGET_INT_MAX
                ));
            };
            if !(P4_WIDGET_INT_MIN..=P4_WIDGET_INT_MAX).contains(&value) {
                return Err(format!(
                    "{}.init 必须是 {}..{} 的整数",
                    label, P4_WIDGET_INT_MIN, P4_WIDGET_INT_MAX
                ));
            }
        } else if !init
            .as_str()
            .is_some_and(|value| value.len() <= max_string_bytes)
        {
            return Err(format!(
                "{}.init 必须是最多 {} 个 UTF-8 字节的字符串",
                label, max_string_bytes
            ));
        }
    }
    Ok(())
}

fn validate_p4_widget_vars_shape(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files
        .get("runtime/widget.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
    else {
        return;
    };
    let Some(object) = widget.as_object() else {
        errors.push("runtime/widget.json 必须是 JSON 对象".to_string());
        return;
    };
    let Some(vars) = object.get("vars") else {
        // The P4 transfer compiler losslessly upgrades legacy omissions to {}.
        return;
    };
    if let Some(vars) = vars.as_object() {
        if let Err(error) = validate_p4_vars_object_capped(vars, if p4_quota_v3(&widget) {32} else if p4_quota_v2(&widget) {16} else {P4_WIDGET_MAX_VARS}) {
            errors.push(error);
        }
        return;
    }
    if vars.as_array().is_some_and(Vec::is_empty) {
        return;
    }
    errors.push(
        "runtime/widget.json 的 vars 必须是以变量名为键的 JSON 对象；无变量时请使用 {}".to_string(),
    );
}

/// The device parser expects these containers even when gameplay is entirely WASM.
pub(crate) fn complete_p4_runtime_containers(
    widget: &mut serde_json::Map<String, serde_json::Value>,
) {
    for field in ["transitions", "tick"] {
        widget.entry(field.to_owned()).or_insert_with(|| serde_json::json!([]));
    }
    let vars = widget.entry("vars".to_owned()).or_insert_with(|| serde_json::json!({}));
    if vars.as_array().is_some_and(Vec::is_empty) {
        *vars = serde_json::json!({});
    }
}

/// Only synthesize the static preview of a named-binding host surface. Its
/// dynamic display belongs to the surface and is never saved in an archive.
pub(crate) fn initial_host_preview(
    widget: &serde_json::Value, existing: Option<&[u8]>,
) -> Result<Option<Vec<u8>>, String> {
    use serde_json::{json, Value};
    if widget["host"] != true || widget["surface"]["engine"] != "p4-app-surface-v1"
        || widget["surface"]["bindings"] != "p4-variable-bindings-v1"
        || widget.get("hachiWasm").is_some()
    {
        return Ok(None);
    }
    let dashboard = &widget["dashboard"];
    if !dashboard.as_object().is_some_and(|values| !values.is_empty() && values.values().all(Value::is_string)) {
        return Ok(None);
    }
    let mut preview = existing.map(serde_json::from_slice::<Value>).transpose()
        .map_err(|_| "negative-screen.json 不是有效 JSON")?.unwrap_or_else(|| json!({}));
    let preview = preview.as_object_mut().ok_or("negative-screen.json 必须是对象")?;
    if preview.get("dashboard") == Some(dashboard) {
        return Ok(None);
    }
    preview.insert("dashboard".into(), dashboard.clone());
    serde_json::to_vec(preview).map(Some).map_err(|error| error.to_string())
}

pub(crate) fn validate_p4_runtime_shell(widget: &serde_json::Value) -> Result<(), String> {
    let invalid = |field: &str, requirement: &str| {
        format!("runtime/widget.json.{field} {requirement}")
    };
    if widget["schema_version"].as_f64() != Some(1.0) {
        return Err(invalid("schema_version", "必须为 1"));
    }
    if let Some(accessory) = widget.get("accessory") {
        let shell = ["schema_version", "engine", "accessory", "vars", "states", "initial_state", "transitions", "tick", "dashboard"];
        if widget["engine"] != "p4-bounded-runtime-v4"
            || !matches!(accessory.as_str(), Some("battery-level" | "ambient-temperature"))
            || !widget.as_object().is_some_and(|fields| object_has_only_keys(fields, &shell))
            || widget.get("vars").is_some_and(|v| !v.as_object().is_some_and(|m| m.is_empty()))
            || ["transitions", "tick"].iter().any(|key| widget.get(*key).is_some_and(|v| !v.as_array().is_some_and(|a| a.is_empty()))) {
            return Err(invalid("accessory", "需要独立的前台蓝牙电量或温度面板"));
        }
    }
    if let Some(hardware) = widget.get("hardware") {
        let shell = ["schema_version", "engine", "hardware", "vars", "states", "initial_state", "transitions", "tick", "dashboard", "fetchers", "readers"];
        if widget["engine"] != "p4-bounded-runtime-v4" || !widget.as_object().is_some_and(|m| object_has_only_keys(m, &shell))
            || !hardware.as_object().is_some_and(|m| object_has_only_keys(m, &["service", "quiet_below"]))
            || hardware["service"] != "microphone-level-v1"
            || hardware.get("quiet_below").is_some_and(|v| !v.as_u64().is_some_and(|n| (1..=100).contains(&n))) {
            return Err(invalid("hardware", "需要独立的 v4 前台麦克风电平声明，安静阈值取 1–100 整数"));
        }
    }
    if !widget["dashboard"].is_object() {
        return Err(invalid("dashboard", "必须为对象"));
    }
    for field in ["transitions", "tick"] {
        // An omitted array is supplied by the packer and USB compiler.
        if widget.get(field).is_some_and(|value| !value.is_array()) {
            return Err(invalid(field, "必须为数组，空规则请使用 []"));
        }
    }
    for (field, initial) in [("states", "initial_state"), ("pages", "initial_page")] {
        if field == "pages" && widget.get(field).is_none() {
            continue;
        }
        let entries = widget[field].as_array().filter(|entries| !entries.is_empty())
            .ok_or_else(|| invalid(field, "必须为非空数组"))?;
        let mut ids = std::collections::HashSet::new();
        for (index, entry) in entries.iter().enumerate() {
            let id = if field == "pages" { entry["id"].as_str() } else { entry.as_str() };
            let id = id.filter(|id| !id.is_empty() && id.len() < 24 &&
                id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte)))
                .ok_or_else(|| invalid(&format!("{field}[{index}]"), "ID 无效"))?;
            if !ids.insert(id) {
                return Err(invalid(&format!("{field}[{index}]"), "ID 重复"));
            }
        }
        if !widget[initial].as_str().is_some_and(|id| ids.contains(id)) {
            return Err(invalid(initial, &format!("必须引用已声明的 {field} ID")));
        }
    }
    validate_p4_transition_sources(widget)?;
    for (index, rule) in widget["transitions"].as_array().into_iter().flatten().enumerate() {
        // The firmware parses this shell even when the drawing/gameplay is WASM.
        // Empty optional references are treated as absent by json_string in C.
        let safe = |s: &str, max: usize| !s.is_empty() && s.len() < max && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b));
        if !rule["on"].as_str().is_some_and(|on| safe(on,48) || on.strip_prefix("event:").is_some_and(|name| safe(name,16))) {
            return Err(invalid(&format!("transitions[{index}].on"), "必须是设备支持的动作名称"));
        }
        for branch in [Some(rule), rule.get("else")].into_iter().flatten() {
            if let Some(target) = branch["to"].as_str().filter(|s| !s.is_empty()) {
                if !widget["states"].as_array().is_some_and(|states| states.iter().any(|s| s.as_str()==Some(target))) {
                    return Err(invalid(&format!("transitions[{index}].to"), "必须引用已声明的目标状态"));
                }
            }
            if let Some(page) = branch["page"].as_str().filter(|s| !s.is_empty()) {
                if !matches!(page, "next" | "prev") && !widget["pages"].as_array().is_some_and(|pages| pages.iter().any(|p| p["id"].as_str()==Some(page))) {
                    return Err(invalid(&format!("transitions[{index}].page"), "必须引用已声明的页面或 next/prev"));
                }
            }
        }
    }
    Ok(())
}

/// Check the source state before packaging or transmitting a device runtime.
pub(crate) fn validate_p4_transition_sources(widget: &serde_json::Value) -> Result<(), String> {
    let Some(transitions) = widget.get("transitions") else { return Ok(()); };
    let transitions = transitions.as_array()
        .ok_or("runtime/widget.json.transitions 必须是数组")?;
    let states = widget["states"].as_array();
    for (index, transition) in transitions.iter().enumerate() {
        let source = transition["from"].as_str().filter(|name| !name.is_empty());
        if source == Some("*") || source.is_some_and(|name| {
            states.is_some_and(|states| states.iter().any(|state| state.as_str() == Some(name)))
        }) {
            continue;
        }
        return Err(format!(
            "runtime/widget.json.transitions[{index}].from 必须是已声明的状态或 '*'"
        ));
    }
    Ok(())
}

/// Mirror firmware `parse_dashboard`/`parse_value` (pet_p4_miniapp.c) so a package the
/// device would reject at commit with "dashboard value rule is unsupported" fails on the
/// PC first. Leaves are a literal, {var}, {fmt_mmss} or {fmt_hms} (extra keys are ignored
/// exactly like the device); switch branches are leaves; progress takes {pct_of, of_max, label}.
fn validate_p4_runtime_dashboard_rules(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files
        .get("runtime/widget.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
    else {
        return;
    };
    if !widget
        .get("engine")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|engine| engine.starts_with("p4-bounded-runtime-"))
    {
        return;
    }
    let Some(dashboard) = widget.get("dashboard").and_then(serde_json::Value::as_object) else {
        return;
    };
    let vars = widget.get("vars").and_then(serde_json::Value::as_object);
    let var_type = |name: &str| {
        vars.and_then(|v| v.get(name))
            .and_then(|declaration| declaration.get("type"))
            .and_then(serde_json::Value::as_str)
    };
    let states: Vec<&str> = widget
        .get("states")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(serde_json::Value::as_str).collect())
        .unwrap_or_default();
    let pages: Vec<&str> = widget
        .get("pages")
        .and_then(serde_json::Value::as_array)
        .map(|list| list.iter().filter_map(|page| page.get("id").and_then(serde_json::Value::as_str)).collect())
        .unwrap_or_default();
    let hint = "设备只接受字符串、{var}、{fmt_mmss}、{fmt_hms}、顶层 switch_state/switch_page（分支不能再嵌套）以及 progress 专用 {pct_of,of_max,label}";
    let leaf = |item: &serde_json::Value, location: &str, errors: &mut Vec<String>| {
        if item.is_string() {
            return;
        }
        let Some(object) = item.as_object() else {
            errors.push(format!("{location} 必须是字符串或值规则对象；{hint}"));
            return;
        };
        if let Some(index)=object.get("text_at") {
            if object.len()!=1 {errors.push(format!("{location} text_at 不能混用其他值规则"));return;}
            if let Err(error)=crate::component_extension::app_texts::validate_reference(index,&widget){errors.push(format!("{location}: {error}"));}
            return;
        }
        let rule = ["var", "fmt_mmss", "fmt_hms"].into_iter().find_map(|key| {
            object
                .get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|name| !name.is_empty())
                .map(|name| (key, name))
        });
        let Some((key, name)) = rule else {
            errors.push(format!(
                "{location} 不是设备支持的值规则（设备会以 dashboard value rule is unsupported 拒绝）；{hint}"
            ));
            return;
        };
        match var_type(name) {
            None => errors.push(format!("{location} 引用了未知变量 {name}")),
            Some(kind) if key != "var" && kind != "int" => {
                errors.push(format!("{location} 的 {key} 需要 int 变量，{name} 不是"))
            }
            _ => {}
        }
    };
    for (slot, value) in dashboard {
        let location = format!("runtime/widget.json.dashboard.{slot}");
        if !COMPONENT_DASHBOARD_V1_SLOTS.iter().any(|(known, _)| known == slot) {
            errors.push(format!("{location} 不是设备支持的槽位"));
            continue;
        }
        if slot == "progress" && value.get("pct_of").is_some() {
            for key in ["pct_of", "of_max"] {
                if !matches!(
                    value.get(key).and_then(serde_json::Value::as_str).map(var_type),
                    Some(Some("int"))
                ) {
                    errors.push(format!("{location}.{key} 需要已声明的 int 变量"));
                }
            }
            continue;
        }
        let switch = ["switch_state", "switch_page"]
            .into_iter()
            .find_map(|key| value.get(key).map(|map| (key, map)));
        if let Some((key, map)) = switch {
            let Some(choices) = map.as_object() else {
                errors.push(format!("{location}.{key} 必须是对象"));
                continue;
            };
            let max_choices: usize = if p4_quota_v3(&widget) {12} else if p4_quota_v2(&widget) {8} else {6};
            if choices.len() > max_choices {
                errors.push(format!("{location}.{key} 最多 {max_choices} 个分支"));
            }
            let (selectors, kind) = if key == "switch_state" { (&states, "state") } else { (&pages, "page") };
            for (selector, choice) in choices {
                if !selectors.iter().any(|known| *known == selector.as_str()) {
                    errors.push(format!("{location}.{key} 引用了未知 {kind} {selector}"));
                }
                if choice.get("switch_state").is_some()
                    || choice.get("switch_page").is_some()
                    || choice.get("pct_of").is_some()
                {
                    errors.push(format!(
                        "{location}.{key}.{selector} 不能再嵌套 switch 或 progress 规则（设备会以 dashboard value rule is unsupported 拒绝）"
                    ));
                    continue;
                }
                leaf(choice, &format!("{location}.{key}.{selector}"), errors);
            }
            continue;
        }
        leaf(value, &location, errors);
    }
}

#[path = "clawpkg/wifi_endpoint.rs"]
mod wifi_endpoint;
#[path = "clawpkg/private_feed.rs"]
pub(crate) mod private_feed;
#[path = "clawpkg/wifi_feed_map.rs"]
mod wifi_feed_map;
#[path = "wifi_audio_manifest.rs"]
mod wifi_audio_manifest;

fn validate_widget_data(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files.get("runtime/widget.json").and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok()) else { return; };
    let Some(data) = widget.get("data") else { return; };
    let source = data.get("source").and_then(|v| v.as_str()).unwrap_or("");
    let page = data.get("page_var").and_then(|v| v.as_str()).unwrap_or("");
    let wifi_feed = source == "wifi.feed";
    let private = data.get("connection").is_some();
    if !data.as_object().is_some_and(|v| v.keys().all(|k| ["source", "page_var","select_var","filters","refresh_action","url","response_map","http","connection"].contains(&k.as_str())))
        || source.starts_with("wifi.feed.")
        || (private && private_feed::parse(data).is_err())
        || (wifi_feed && !private && !data["url"].as_str().is_some_and(wifi_endpoint::valid))
        || (!wifi_feed && data.get("url").is_some())
        || source.is_empty() || source.len() > 47 || !source.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
        || widget.get("engine").and_then(|v| v.as_str()) != Some("p4-bounded-runtime-v4")
        || widget.get("scene").is_some() || widget.get("game").is_some()
        || widget.get("vars").and_then(|v| v.get(page)).and_then(|v| v.get("type")).and_then(|v| v.as_str()) != Some("int") {
        errors.push("runtime/widget.json.data 需要受控 source 和整数 page_var；仅用于 v4 列表工具，不能混用 scene/game".into());
    }
    if data.get("response_map").is_some_and(|map| !wifi_feed || !wifi_feed_map::valid(map)) {
        errors.push("data.response_map 需要 wifi.feed 和有界字段路径".into());
    }
    if let Err(error)=crate::app_data_rows::config(data,Some(&widget)).and_then(|_|crate::app_data_rows::validate(&widget)){errors.push(error);}
}

fn validate_widget_instrument(files:&HashMap<String,Vec<u8>>,errors:&mut Vec<String>) {
    let Some(widget)=files.get("runtime/widget.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()) else {return};
    let Some(instrument)=widget.get("instrument") else {return};
    let tool=files.get("component.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()).is_some_and(|v|v["kind"]=="tool");
    let valid=tool && widget["engine"]=="p4-bounded-runtime-v4"
        && instrument.as_object().is_some_and(|v|v.len()==3)
        && instrument["source"]=="percussion.wooden-fish"
        && ["effect_volume","ambience_volume"].iter().all(|k|instrument[*k].as_u64().is_some_and(|v|v<=100))
        && widget["vars"].as_object().is_some_and(|v|v.is_empty())
        && widget.get("tick").is_none_or(|v|v.as_array().is_some_and(|a|a.is_empty()))
        && ["scene","game","data","media","pages"].iter().all(|k|widget.get(*k).is_none())
        && widget["transitions"]==serde_json::json!([{"on":"instrument.strike","from":"*"}]);
    if !valid {errors.push("instrument 仅支持 v4 tool 的 percussion.wooden-fish，音量为 0–100 整数且只接受 instrument.strike".into());}
}
fn validate_widget_media(files:&HashMap<String,Vec<u8>>,errors:&mut Vec<String>) {
    let Some(widget)=files.get("runtime/widget.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()) else {return};
    let Some(media)=widget.get("media") else {return};
    if widget["vars"].as_object().is_none_or(|v|!v.is_empty()) || widget["tick"].as_array().is_some_and(|v|!v.is_empty()) || widget.get("pages").is_some() {errors.push("media 不使用自定义变量、tick 或 pages；状态由真实音频服务提供".into());}
    let kind=files.get("component.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok());
    if kind.as_ref().and_then(|v|v["kind"].as_str())!=Some("tool") {errors.push("media 仅用于 tool 组件".into());}
    let extension=media["source"].as_str().and_then(|s|s.strip_prefix("pc.")).filter(|s|crate::component_extension::valid_id(s));
    let generic=extension.is_some()&&media["mode"]=="live"&&media.as_object().is_some_and(|m|m.len()==2);
    let wifi_audio = media["source"] == "wifi.audio";
    if wifi_audio {
        if !media.as_object().is_some_and(|value| value.len() == 2 && value.contains_key("playlist")) {
            errors.push("wifi.audio 仅接受 source 和 playlist".into());
        }
        if let Err(error) = wifi_audio_manifest::validate_playlist(&media["playlist"]) {
            errors.push(error);
        }
        if let Err(error) = crate::component_extension::validate_surface(&widget["surface"]) {
            errors.push(error);
        }
    }
    let legacy=media["source"]=="audio.player"&&media.as_object().is_some_and(|m|m.len()==1);
    if !(generic||legacy||wifi_audio) || widget["engine"]!="p4-bounded-runtime-v4"
       || ["data","scene","game"].iter().any(|k|widget.get(k).is_some()) {
        errors.push("media 需要受控 PC 扩展或兼容播放器，不能混用 data/scene/game".into());
    }
    if let Some(id)=extension {
        if kind.as_ref().and_then(|k|k["id"].as_str())!=Some(id){errors.push("PC 媒体源必须属于当前组件".into());}
        match files.get("pc/extension.json").ok_or("缺少 pc/extension.json".to_string()).and_then(|b|crate::component_extension::parse(b)) {Ok(_)=>{},Err(e)=>errors.push(e)}
        if let Err(e)=crate::component_extension::validate_surface(&widget["surface"]){errors.push(e);}
    }
    let allowed=["media.toggle","media.queue","media.previous","media.next","media.up","media.down","media.select","media.lyrics"];
    if let Some(rules)=widget["transitions"].as_array() {for rule in rules {
        if (generic || wifi_audio) && rule["on"]=="media.lyrics" {errors.push("直播不支持歌词或进度跳转".into());}
        if !allowed.contains(&rule["on"].as_str().unwrap_or("")) || rule["from"]!="*" || rule.as_object().is_none_or(|r|r.len()!=2) {errors.push("media transition 只能声明受控 on 动作和 from=*，不接受变量或附加效果".into());}
    }}
}

const P4_LOGIC_ENGINE: &str = "p4-logic-v1";
const P4_CONDITION_OPS: &[&str] = &["lte", "lt", "gte", "gt", "eq", "ne"];

fn p4_int_var(widget: &serde_json::Value, name: Option<&serde_json::Value>) -> bool {
    name.and_then(serde_json::Value::as_str)
        .is_some_and(|n| widget["vars"][n]["type"] == "int")
}

fn validate_p4_condition(widget: &serde_json::Value, when: &serde_json::Value, label: &str, legacy_only: bool, max_items: usize, errors: &mut Vec<String>) {
    let Some(object) = when.as_object() else { errors.push(format!("{} 必须是对象", label)); return; };
    if let Some(all) = object.get("all") {
        let items = all.as_array();
        if legacy_only || object.len() != 1 || !items.is_some_and(|a| (1..=max_items).contains(&a.len())) {
            errors.push(format!("{}.all 需要 logic={} 且 1-{} 个条件", label, P4_LOGIC_ENGINE, max_items));
            return;
        }
        for (i, item) in items.unwrap().iter().enumerate() {
            validate_p4_condition(widget, item, &format!("{}.all[{}]", label, i), true, 1, errors);
        }
        return;
    }
    if !object_has_only_keys(object, &["var", "lte", "op", "value"]) || !p4_int_var(widget, object.get("var")) {
        errors.push(format!("{} 条件需要 int var 与 lte 或 op/value", label));
        return;
    }
    if let Some(lte) = object.get("lte") {
        if object.contains_key("op") || object.contains_key("value") || !json_int_between(Some(lte), -1_000_000_000, 1_000_000_000) {
            errors.push(format!("{}.lte 必须是单独的有界整数阈值", label));
        }
        return;
    }
    if legacy_only && max_items != 1 {
        errors.push(format!("{} 使用 op/value 需要声明 logic={}", label, P4_LOGIC_ENGINE));
        return;
    }
    if !object.get("op").and_then(serde_json::Value::as_str).is_some_and(|op| P4_CONDITION_OPS.contains(&op)) {
        errors.push(format!("{}.op 只接受 lte/lt/gte/gt/eq/ne", label));
    }
    match object.get("value") {
        Some(serde_json::Value::Object(source)) => {
            if source.len() != 1 || !p4_int_var(widget, source.get("var")) {
                errors.push(format!("{}.value 的 {{var}} 必须引用 int 变量", label));
            }
        }
        other => {
            if !json_int_between(other, -1_000_000_000, 1_000_000_000) {
                errors.push(format!("{}.value 必须是有界整数或 {{var}}", label));
            }
        }
    }
}

/// p4-logic-v1: guards, else branches and {var} increments are accepted only when the
/// package names the profile; the installer separately checks the device capability.
fn validate_p4_widget_logic(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files.get("runtime/widget.json").and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok()) else { return; };
    let declared = widget.get("logic").is_some();
    let active = widget["logic"] == P4_LOGIC_ENGINE;
    if declared {
        if !active || widget["engine"] != P4_RUNTIME_ENGINE_V4 {
            errors.push(format!("runtime/widget.json.logic 只接受 {} 且需要 {}", P4_LOGIC_ENGINE, P4_RUNTIME_ENGINE_V4));
        }
        // Native game presets may carry logic: their var mirror is inert, guards and tick conditions work.
        if ["local", "media", "instrument", "host", "program"].iter().any(|k| widget.get(*k).is_some()) {
            errors.push("logic 不与 local/media/instrument/host/program 混用".into());
        }
    }
    let app = widget["surface"]["engine"] == "p4-app-surface-v1";
    let check_sources = |rule: &serde_json::Value, label: &str, errors: &mut Vec<String>| {
        for op in ["set", "inc"] {
            if let Some(map) = rule.get(op).and_then(serde_json::Value::as_object) {
                for (name, value) in map {
                    if let Some(source) = value.as_object() {
                        if op == "inc" && !active {
                            errors.push(format!("{}.inc.{} 使用 {{var}} 需要声明 logic={}", label, name, P4_LOGIC_ENGINE));
                        } else if op == "set" && !active && !app {
                            errors.push(format!("{}.set.{} 使用 {{var}} 需要应用界面或 logic={}", label, name, P4_LOGIC_ENGINE));
                        } else if source.len() != 1 || !p4_int_var(&widget, source.get("var")) || widget["vars"][name]["type"] != "int" {
                            errors.push(format!("{}.{}.{} 的 {{var}} 必须在整数变量之间复制", label, op, name));
                        }
                    }
                }
            }
        }
    };
    let states: Vec<&str> = widget["states"].as_array().map(|a| a.iter().filter_map(serde_json::Value::as_str).collect()).unwrap_or_default();
    let pages: Vec<&str> = widget["pages"].as_array().map(|a| a.iter().filter_map(|p| p["id"].as_str()).collect()).unwrap_or_default();
    for (index, transition) in widget["transitions"].as_array().into_iter().flatten().enumerate() {
        let label = format!("transitions[{}]", index);
        check_sources(transition, &label, errors);
        let guarded = transition.get("when").is_some() || transition.get("else").is_some();
        if guarded && !active {
            errors.push(format!("{} 的 when/else 需要声明 logic={}", label, P4_LOGIC_ENGINE));
            continue;
        }
        if let Some(when) = transition.get("when") {
            validate_p4_condition(&widget, when, &format!("{}.when", label), false, 2, errors);
        }
        if let Some(otherwise) = transition.get("else") {
            let Some(object) = otherwise.as_object() else { errors.push(format!("{}.else 必须是对象", label)); continue; };
            if transition.get("when").is_none() || !object_has_only_keys(object, &["to", "page", "set", "inc"]) {
                errors.push(format!("{}.else 需要 when，且只接受 to/page/set/inc", label));
                continue;
            }
            if object.get("to").is_some_and(|t| !t.as_str().is_some_and(|t| states.contains(&t))) {
                errors.push(format!("{}.else.to 引用了未知 state", label));
            }
            if object.get("page").is_some_and(|p| !p.as_str().is_some_and(|p| p == "next" || p == "prev" || pages.contains(&p))) {
                errors.push(format!("{}.else.page 引用了未知 page", label));
            }
            if object.get("to").is_none() && object.get("page").is_none() && p4_widget_effect_count(otherwise) == 0 {
                errors.push(format!("{}.else 必须改变状态、页面或变量", label));
            }
            check_sources(otherwise, &format!("{}.else", label), errors);
            if p4_widget_effect_count(transition) + p4_widget_effect_count(otherwise) > P4_WIDGET_MAX_EFFECTS {
                errors.push(format!("{} 主分支与 else 的 set+inc 合计超过 {} 项", label, P4_WIDGET_MAX_EFFECTS));
            }
        }
    }
    for (index, tick) in widget["tick"].as_array().into_iter().flatten().enumerate() {
        let label = format!("tick[{}]", index);
        check_sources(tick, &label, errors);
        if let Some(then) = tick.get("then") { check_sources(then, &format!("{}.then", label), errors); }
        if let Some(when) = tick.get("when") {
            validate_p4_condition(&widget, when, &format!("{}.when", label), !active, 2, errors);
        }
    }
    for (index, rule) in widget["scene"]["rules"].as_array().into_iter().flatten().enumerate() {
        let label = format!("scene.rules[{}]", index);
        if let Some(when) = rule.get("when") {
            if !active { errors.push(format!("{}.when 需要声明 logic={}", label, P4_LOGIC_ENGINE)); }
            else {
                validate_p4_condition(&widget, when, &format!("{}.when", label), false, 1, errors);
                // Scene mirrors use declaration slots, including string slots;
                // negotiated app quotas do not expand this separate eight-slot ABI.
                let conditions = when["all"].as_array().map(|a| a.as_slice()).unwrap_or_else(|| std::slice::from_ref(when));
                for condition in conditions {
                    for name in [condition.get("var"), condition["value"].get("var")].into_iter().flatten() {
                        let index_ok = widget["vars"].as_object().and_then(|v| v.keys().position(|k| Some(k.as_str()) == name.as_str())).is_some_and(|i| i < 8);
                        if !index_ok { errors.push(format!("{}.when 必须引用前 8 个声明里的 int 变量", label)); }
                    }
                }
            }
        }
        for (i, op) in rule["do"].as_array().into_iter().flatten().enumerate() {
            if op["op"] == "var" {
                let index_ok = widget["vars"].as_object().and_then(|v| v.keys().position(|k| Some(k.as_str()) == op["name"].as_str())).is_some_and(|i| i < 8);
                if !active { errors.push(format!("{}.do[{}] var 需要声明 logic={}", label, i, P4_LOGIC_ENGINE)); }
                else if !p4_int_var(&widget, op.get("name")) || !index_ok { errors.push(format!("{}.do[{}] var 必须引用前 8 个声明里的 int 变量", label, i)); }
            }
        }
    }
}

/// Negotiated quota v2/v3: array ceilings are negotiated per package; v1 packages keep every original number.
fn validate_p4_widget_quota(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files.get("runtime/widget.json").and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok()) else { return; };
    let declared = widget.get("quota").is_some();
    let v2 = p4_quota_v2(&widget);
    let v3 = p4_quota_v3(&widget);
    if declared && (!(v2||v3) || widget["engine"] != P4_RUNTIME_ENGINE_V4 || widget.get("game").is_some()) {
        errors.push(format!("runtime/widget.json.quota 只接受 {} / p4-quota-v3 且需要 {}，不与旧版 game 混用", P4_QUOTA_ENGINE, P4_RUNTIME_ENGINE_V4));
    }
    let cap = |v1: usize, v2cap: usize, v3cap: usize| if v3 {v3cap} else if v2 {v2cap} else {v1};
    let count = |key: &str| widget[key].as_array().map_or(0, |a| a.len());
    if count("states") > cap(6, 8, 16) { errors.push(format!("runtime/widget.json.states 最多 {} 个", cap(6, 8, 16))); }
    if count("pages") > cap(4, 6, 12) { errors.push(format!("runtime/widget.json.pages 最多 {} 个", cap(4, 6, 12))); }
    let input_v1 = widget["input"]["engine"] == "p4-input-v1";
    let transitions_cap = if input_v1 { cap(24, 32, 48) } else { 12 };
    if count("transitions") > transitions_cap { errors.push(format!("runtime/widget.json.transitions 最多 {} 条", transitions_cap)); }
    if count("tick") > cap(8, 12, 16) { errors.push(format!("runtime/widget.json.tick 最多 {} 条", cap(8, 12, 16))); }
    let nodes = widget["surface"]["elements"].as_array().map_or(0, |a| a.len());
    if nodes > cap(32, 48, 64) { errors.push(format!("surface.elements 最多 {} 个节点", cap(32, 48, 64))); }
    let saved = widget["persist"]["vars"].as_array().map_or(0, |a| a.len());
    if saved > cap(8, 16, 32) { errors.push(format!("persist.vars 最多 {} 个", cap(8, 16, 32))); }
    for group in widget["local"]["groups"].as_array().into_iter().flatten() {
        if group["items"].as_array().map_or(0, |a| a.len()) > cap(16, 24, 64) { errors.push(format!("local 内容池每组最多 {} 项", cap(16, 24, 64))); }
    }
}

const P4_SFX_ENGINE: &str = "p4-sfx-v1";
const P4_SFX_PRESETS: &[&str] = &["tap", "beep", "chirp", "low", "water", "page"];
fn p4_sfx_cues(widget: &serde_json::Value) -> Vec<String> {
    if widget["sfx"]["engine"] != P4_SFX_ENGINE { return vec![]; }
    widget["sfx"]["cues"].as_array().into_iter().flatten().filter_map(|c| c["id"].as_str().map(str::to_string)).collect()
}
/// p4-sfx-v1: fixed presets, 1-8 named cues, references only to declared cues.
fn validate_p4_widget_sfx(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files.get("runtime/widget.json").and_then(|b| serde_json::from_slice::<serde_json::Value>(b).ok()) else { return; };
    let cues = p4_sfx_cues(&widget);
    if let Some(sfx) = widget.get("sfx") {
        let valid = sfx.as_object().is_some_and(|o| object_has_only_keys(o, &["engine", "volume", "cues"]))
            && sfx["engine"] == P4_SFX_ENGINE && widget["engine"] == P4_RUNTIME_ENGINE_V4
            && json_int_between(sfx.get("volume"), 0, 100)
            && sfx["cues"].as_array().is_some_and(|c| (1..=8).contains(&c.len()) && c.iter().all(|cue| cue.as_object().is_some_and(|o| object_has_only_keys(o, &["id", "preset"]))
                && cue["id"].as_str().is_some_and(|id| valid_scene_id(id, 15)) && cue["preset"].as_str().is_some_and(|p| P4_SFX_PRESETS.contains(&p))))
            && cues.iter().collect::<std::collections::HashSet<_>>().len() == cues.len();
        if !valid { errors.push("runtime/widget.json.sfx 需要 engine=p4-sfx-v1、volume 0-100 与 1-8 个唯一 cue（预设 tap/beep/chirp/low/water/page）".into()); }
        if ["instrument", "media", "local", "program"].iter().any(|k| widget.get(*k).is_some()) { errors.push("sfx 不与 instrument/media/local/program 混用".into()); }
    }
    for (i, t) in widget["transitions"].as_array().into_iter().flatten().enumerate() {
        if t.get("sfx").is_some() && !t["sfx"].as_str().is_some_and(|c| cues.iter().any(|k| k == c)) { errors.push(format!("transitions[{}].sfx 需要声明 sfx 并引用已声明 cue", i)); }
    }
    for (i, t) in widget["tick"].as_array().into_iter().flatten().enumerate() {
        if t["then"].get("sfx").is_some() && !t["then"]["sfx"].as_str().is_some_and(|c| cues.iter().any(|k| k == c)) { errors.push(format!("tick[{}].then.sfx 需要声明 sfx 并引用已声明 cue", i)); }
    }
    for (i, rule) in widget["scene"]["rules"].as_array().into_iter().flatten().enumerate() {
        for (j, op) in rule["do"].as_array().into_iter().flatten().enumerate() {
            if op["op"] == "sfx" && !op["cue"].as_str().is_some_and(|c| cues.iter().any(|k| k == c)) { errors.push(format!("scene.rules[{}].do[{}] sfx 需要声明 sfx 并引用已声明 cue", i, j)); }
        }
    }
}

fn p4_widget_effect_count(rule: &serde_json::Value) -> usize {
    ["set", "inc"]
        .into_iter()
        .map(|key| {
            rule.get(key)
                .and_then(|value| value.as_object())
                .map(|object| object.len())
                .unwrap_or(0)
        })
        .sum()
}

fn validate_p4_widget_effect_bounds(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget) = files
        .get("runtime/widget.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
    else {
        return;
    };
    for (field, nested) in [("transitions", false), ("tick", false), ("tick.then", true)] {
        let source_field = if nested { "tick" } else { field };
        let Some(rules) = widget.get(source_field).and_then(|value| value.as_array()) else {
            continue;
        };
        for (index, rule) in rules.iter().enumerate() {
            let target = if nested { rule.get("then") } else { Some(rule) };
            let count = target.map(p4_widget_effect_count).unwrap_or(0);
            if count > P4_WIDGET_MAX_EFFECTS {
                errors.push(format!(
                    "runtime/widget.json {}[{}] 的 set+inc 共 {} 项，超过 P4 {} 项上限",
                    field, index, count, P4_WIDGET_MAX_EFFECTS
                ));
            }
        }
    }
}

fn json_int_between(value: Option<&serde_json::Value>, minimum: i64, maximum: i64) -> bool {
    value
        .and_then(serde_json::Value::as_i64)
        .is_some_and(|number| (minimum..=maximum).contains(&number))
}

fn object_has_only_keys(
    object: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> bool {
    object.keys().all(|key| allowed.contains(&key.as_str()))
}

fn valid_scene_id(value: &str, max_len: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_len
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn valid_scene_sprite_asset(value: &str) -> bool {
    let Some(name) = value.strip_prefix("assets/") else {
        return false;
    };
    !name.is_empty()
        && !name.contains('/')
        && name.ends_with(".png")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
}

fn valid_scene_coordinate(value: Option<&serde_json::Value>) -> bool {
    let Some(value) = value else {
        return false;
    };
    if value
        .as_i64()
        .is_some_and(|number| (0..=15).contains(&number))
    {
        return true;
    }
    let Some(range) = value.as_array() else {
        return false;
    };
    if range.len() != 2 {
        return false;
    }
    let Some(minimum) = range[0].as_i64() else {
        return false;
    };
    let Some(maximum) = range[1].as_i64() else {
        return false;
    };
    (0..=15).contains(&minimum) && (minimum..=15).contains(&maximum)
}

fn scene_entity_known(
    operation: &serde_json::Map<String, serde_json::Value>,
    field: &str,
    entity_ids: &HashSet<String>,
) -> bool {
    operation
        .get(field)
        .and_then(serde_json::Value::as_str)
        .is_some_and(|id| entity_ids.contains(id))
}

fn validate_scene_op(
    value: &serde_json::Value,
    entity_ids: &HashSet<String>,
    label: &str,
    errors: &mut Vec<String>,
) {
    let Some(operation) = value.as_object() else {
        errors.push(format!("{} 必须是含 op 的对象", label));
        return;
    };
    let name = operation
        .get("op")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let entity_known = scene_entity_known(operation, "entity", entity_ids);
    match name {
        "impulse" => {
            if operation.len()!=4 || !object_has_only_keys(operation,&["op","entity","dx","dy"]) || !entity_known
                || !json_int_between(operation.get("dx"),-64,64) || !json_int_between(operation.get("dy"),-64,64)
                || (operation.get("dx").and_then(|v|v.as_i64())==Some(0)&&operation.get("dy").and_then(|v|v.as_i64())==Some(0)) {
                errors.push(format!("{} impulse 刚体引用或向量无效",label));
            }
        }
        "move" => {
            if !object_has_only_keys(operation, &["op", "entity", "dx", "dy"])
                || !entity_known
                || !json_int_between(operation.get("dx"), -4, 4)
                || !json_int_between(operation.get("dy"), -4, 4)
                || (operation.get("dx").and_then(|v| v.as_i64()) == Some(0)
                    && operation.get("dy").and_then(|v| v.as_i64()) == Some(0))
            {
                errors.push(format!("{} move 需要实体及 -4..4 的非零 dx/dy", label));
            }
        }
        "velocity" | "accelerate" => {
            if !object_has_only_keys(operation, &["op", "entity", "vx", "vy"])
                || !entity_known
                || !json_int_between(operation.get("vx"), -4, 4)
                || !json_int_between(operation.get("vy"), -4, 4)
            {
                errors.push(format!("{} {} 需要实体及 -4..4 的 vx/vy", label, name));
            }
        }
        "place" => {
            let source_valid = operation.get("source").is_none()
                || scene_entity_known(operation, "source", entity_ids);
            let coordinates_valid = ["x", "y"].into_iter().all(|field| {
                operation.get(field).is_none() || valid_scene_coordinate(operation.get(field))
            });
            let offsets_valid = ["dx", "dy"].into_iter().all(|field| {
                operation.get(field).is_none() || json_int_between(operation.get(field), -4, 4)
            });
            let has_position = ["source", "x", "y"]
                .into_iter()
                .any(|field| operation.contains_key(field));
            if !object_has_only_keys(operation, &["op", "entity", "source", "x", "y", "dx", "dy"])
                || !entity_known
                || !source_valid
                || !coordinates_valid
                || !offsets_valid
                || !has_position
            {
                errors.push(format!("{} place 需要合法实体、坐标范围或 source", label));
            }
        }
        "show" | "hide" | "charge" => {
            if !object_has_only_keys(operation, &["op", "entity"]) || !entity_known {
                errors.push(format!("{} {} 需要一个已声明实体", label, name));
            }
        }
        "score" => {
            let has_add = operation.contains_key("add");
            let has_set = operation.contains_key("set");
            let score = if has_add {
                operation.get("add")
            } else {
                operation.get("set")
            };
            if !object_has_only_keys(operation, &["op", "add", "set"])
                || has_add == has_set
                || !json_int_between(score, -10000, 10000)
            {
                errors.push(format!(
                    "{} score 必须且只能含一个 -10000..10000 的 add/set",
                    label
                ));
            }
        }
        "run" | "stop" | "restart" => {
            if !object_has_only_keys(operation, &["op"]) {
                errors.push(format!("{} {} 不接受其他字段", label, name));
            }
        }
        "bounce" => {
            let axis = operation
                .get("axis")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            if !object_has_only_keys(operation, &["op", "entity", "axis"])
                || !entity_known
                || !matches!(axis, "x" | "y" | "both")
            {
                errors.push(format!("{} bounce 需要实体及 x/y/both 轴", label));
            }
        }
        "tone" => {
            if !object_has_only_keys(operation, &["op", "entity", "tone"])
                || !entity_known
                || !json_int_between(operation.get("tone"), 1, 4)
            {
                errors.push(format!("{} tone 需要实体及 1..4 色阶", label));
            }
        }
        "sfx" => {
            if !object_has_only_keys(operation, &["op", "cue"]) || operation.get("cue").and_then(serde_json::Value::as_str).is_none() {
                errors.push(format!("{} sfx 需要 cue", label));
            }
        }
        "var" => {
            // p4-logic-v1 scene var write; the logic profile itself is checked in validate_p4_widget_logic.
            let has_set = operation.contains_key("set");
            let has_inc = operation.contains_key("inc");
            let value = if has_set { operation.get("set") } else { operation.get("inc") };
            if !object_has_only_keys(operation, &["op", "name", "set", "inc"])
                || has_set == has_inc
                || !json_int_between(value, -10000, 10000)
                || operation.get("name").and_then(serde_json::Value::as_str).is_none()
            {
                errors.push(format!("{} var 需要 name 与一个 -10000..10000 的 set/inc", label));
            }
        }
        _ => errors.push(format!("{}.op 不支持 {}", label, name)),
    }
}

fn validate_component_scene(
    widget: &serde_json::Value,
    files: &HashMap<String, Vec<u8>>,
    errors: &mut Vec<String>,
) {
    let Some(scene_value) = widget.get("scene") else {
        return;
    };
    let runtime_engine = widget
        .get("engine")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !P4_RUNTIME_ENGINES.contains(&runtime_engine) {
        errors.push("runtime/widget.json scene 需要受支持的 engine".to_string());
    }
    let Some(scene) = scene_value.as_object() else {
        errors.push("runtime/widget.json scene 必须是对象".to_string());
        return;
    };
    if scene.get("engine").and_then(|v|v.as_str())==Some(crate::side_scene::ENGINE){
        if let Err(e)=crate::side_scene::validate_runtime(widget){errors.push(e);}
        match files.get("buttons.json").and_then(|bytes|serde_json::from_slice::<serde_json::Value>(bytes).ok()){
            Some(buttons)=>if let Err(e)=crate::side_scene::validate_buttons(widget,&buttons){errors.push(e);},
            None=>errors.push("横版场景缺少按键声明".into()),
        }
        return;
    }
    let slicing = scene.get("engine").and_then(|v|v.as_str()) == Some("p4-touch-slice-v1");
    if !object_has_only_keys(
        scene,
        if slicing { &["engine","duration_sec","lives","sound_volume","sprites","revision"][..] } else { &[
            "tick_ms",
            "active_state",
            "result_state",
            "score_var",
            "auto_start",
            "grid",
            "sprites",
            "entities",
            "rules",
            "motion", "bodies", "gravity",
        ][..] },
    ) {
        errors.push("runtime/widget.json scene 含未知字段".to_string());
    }

    let sprites = scene.get("sprites").and_then(|value| value.as_array());
    let mut sprite_ids = HashSet::new();
    let mut sprite_pixels = 0_i64;
    // p4-graphics-v2 raises the sheet/pixel ceilings only for packages naming the profile.
    let sprite_limits = crate::app_graphics::limits(Some(widget));
    if scene.contains_key("sprites")
        && !sprites.is_some_and(|items| items.len() <= sprite_limits.scene_sprites)
    {
        errors.push(format!(
            "runtime/widget.json scene.sprites 最多允许 {} 项",
            sprite_limits.scene_sprites
        ));
    }
    if sprites.is_some_and(|items| !items.is_empty()) && runtime_engine != P4_RUNTIME_ENGINE_V4 {
        errors.push(
            "runtime/widget.json scene.sprites 需要 engine=p4-bounded-runtime-v4".to_string(),
        );
    }
    for (index, sprite) in sprites.into_iter().flatten().enumerate() {
        let label = format!("runtime/widget.json scene.sprites[{}]", index);
        let Some(sprite) = sprite.as_object() else {
            errors.push(format!("{} 必须是对象", label));
            continue;
        };
        if !object_has_only_keys(
            sprite,
            &[
                "id",
                "asset",
                "frame_width",
                "frame_height",
                "frames",
                "fps",
            ],
        ) {
            errors.push(format!("{} 含未知字段", label));
        }
        let id = sprite
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if !valid_scene_id(id, 15) || !sprite_ids.insert(id.to_string()) {
            errors.push(format!("{}.id 无效或重复", label));
        }
        let asset = sprite
            .get("asset")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if !valid_scene_sprite_asset(asset) {
            errors.push(format!("{}.asset 必须是 assets/ 下的安全 PNG 路径", label));
        }
        let frame_width = sprite
            .get("frame_width")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        let frame_height = sprite
            .get("frame_height")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        let frames = sprite
            .get("frames")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        let fps = sprite
            .get("fps")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        let dimensions_valid = (P4_SCENE_SPRITE_MIN_DIMENSION..=P4_SCENE_SPRITE_MAX_DIMENSION)
            .contains(&frame_width)
            && (P4_SCENE_SPRITE_MIN_DIMENSION..=P4_SCENE_SPRITE_MAX_DIMENSION)
                .contains(&frame_height)
            && (1..=P4_SCENE_MAX_SPRITE_FRAMES).contains(&frames)
            && (P4_SCENE_SPRITE_MIN_FPS..=P4_SCENE_SPRITE_MAX_FPS).contains(&fps);
        if !dimensions_valid {
            errors.push(format!("{} 的帧尺寸、帧数或 fps 超出 P4 上限", label));
            continue;
        }
        sprite_pixels += frame_width * frame_height * frames;
        match files.get(asset) {
            Some(bytes) if bytes.len() > P4_SCENE_SPRITE_MAX_SOURCE_BYTES => errors.push(format!(
                "{} PNG 源文件超过 {} KiB 上限",
                label,
                P4_SCENE_SPRITE_MAX_SOURCE_BYTES / 1024
            )),
            Some(bytes) => {
                match image::load_from_memory_with_format(bytes, image::ImageFormat::Png) {
                    Ok(image)
                        if image.width() == (frame_width * frames) as u32
                            && image.height() == frame_height as u32 => {}
                    Ok(image) => errors.push(format!(
                        "{} PNG 尺寸应为 {}x{}，实际为 {}x{}",
                        label,
                        frame_width * frames,
                        frame_height,
                        image.width(),
                        image.height()
                    )),
                    Err(error) => errors.push(format!("{} 不是有效 PNG: {}", label, error)),
                }
            }
            None => errors.push(format!("{} 引用的素材不存在: {}", label, asset)),
        }
    }
    if sprite_pixels > sprite_limits.sprite_pixels {
        errors.push(format!(
            "runtime/widget.json scene.sprites 总像素超过 {}",
            sprite_limits.sprite_pixels
        ));
    }
    if slicing {
        let actions=widget["transitions"].as_array();
        let bindings=files.get("buttons.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok());
        let valid=runtime_engine==P4_RUNTIME_ENGINE_V4
            && (!scene.contains_key("revision") || json_int_between(scene.get("revision"),1,2))
            && bindings.as_ref().and_then(|b|b.as_array()).is_some_and(|b|b.len()==2 && ["slice.restart","slice.pause"].iter().all(|a|b.iter().any(|v|v["action"]==*a)))
            && json_int_between(scene.get("duration_sec"),30,120)
            && json_int_between(scene.get("lives"),1,5)
            && json_int_between(scene.get("sound_volume"),0,100)
            && sprites.is_some_and(|v|v.len()==4 && v.iter().all(|s|s["frames"]==1))
            && widget["vars"]==serde_json::json!({}) && widget["states"]==serde_json::json!(["idle"])
            && widget["initial_state"]=="idle" && widget["tick"]==serde_json::json!([])
            && ["data","media","instrument","game","pages"].iter().all(|k|widget.get(*k).is_none())
            && actions.is_some_and(|v|v.len()==2 && ["slice.restart","slice.pause"].iter().all(|a|v.iter().any(|t|t==&serde_json::json!({"on":a,"from":"*"}))));
        let game_kind=files.get("component.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()).is_some_and(|v|v["kind"]=="game");
        if !valid || !game_kind {errors.push("触控切果需要 v4 game、四张精灵、受限参数及开始/暂停动作".into());}
        return;
    }
    if !json_int_between(scene.get("tick_ms"), if scene.contains_key("bodies"){20}else if scene.contains_key("motion"){16}else{100}, if scene.contains_key("bodies"){200}else if scene.contains_key("motion"){40}else{2000}) {
        errors.push("runtime/widget.json scene.tick_ms 必须在 100-2000".to_string());
    }
    let state_ids: HashSet<&str> = widget
        .get("states")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str())
        .collect();
    let active_state = scene
        .get("active_state")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !state_ids.contains(active_state) {
        errors.push("runtime/widget.json scene.active_state 必须引用 states".to_string());
    }
    if let Some(result_state) = scene.get("result_state") {
        if !result_state
            .as_str()
            .is_some_and(|state| state_ids.contains(state))
        {
            errors.push("runtime/widget.json scene.result_state 必须引用 states".to_string());
        }
    }
    if let Some(score_var) = scene.get("score_var") {
        let valid = score_var.as_str().is_some_and(|name| {
            widget
                .get("vars")
                .and_then(|vars| vars.get(name))
                .and_then(|spec| spec.get("type"))
                .and_then(|kind| kind.as_str())
                == Some("int")
        });
        if !valid {
            errors.push("runtime/widget.json scene.score_var 必须引用 int 变量".to_string());
        }
    }
    if let Some(auto_start) = scene.get("auto_start") {
        if !auto_start.is_boolean() {
            errors.push("runtime/widget.json scene.auto_start 必须是布尔值".to_string());
        } else if auto_start == &serde_json::Value::Bool(true)
            && widget.get("initial_state").and_then(|value| value.as_str()) != Some(active_state)
        {
            errors.push(
                "runtime/widget.json scene.auto_start 要求 initial_state 等于 active_state"
                    .to_string(),
            );
        }
    }

    let grid = scene.get("grid").and_then(|value| value.as_object());
    let mut grid_width = 0_i64;
    let mut grid_height = 0_i64;
    if let Some(grid) = grid {
        grid_width = grid
            .get("width")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        grid_height = grid
            .get("height")
            .and_then(|value| value.as_i64())
            .unwrap_or(0);
        if !object_has_only_keys(grid, &["width", "height", "rows", "solid_tones"])
            || !(4..=16).contains(&grid_width)
            || !(4..=16).contains(&grid_height)
        {
            errors.push("runtime/widget.json scene.grid 需要 4..16 的 width/height".to_string());
        }
        if let Some(rows) = grid.get("rows") {
            let valid = rows.as_array().is_some_and(|rows| {
                rows.len() == grid_height as usize
                    && rows.iter().all(|row| {
                        row.as_str().is_some_and(|row| {
                            row.len() == grid_width as usize
                                && row.bytes().all(|tone| (b'0'..=b'4').contains(&tone))
                        })
                    })
            });
            if !valid {
                errors.push(
                    "runtime/widget.json scene.grid.rows 必须按高度/宽度使用 0..4 色阶".to_string(),
                );
            }
        }
        if let Some(solid_tones) = grid.get("solid_tones") {
            let mut seen = HashSet::new();
            let valid = solid_tones.as_array().is_some_and(|tones| {
                tones.len() <= 4
                    && tones.iter().all(|tone| {
                        tone.as_i64()
                            .is_some_and(|tone| (1..=4).contains(&tone) && seen.insert(tone))
                    })
            });
            if !valid {
                errors.push(
                    "runtime/widget.json scene.grid.solid_tones 必须是唯一的 1..4 色阶".to_string(),
                );
            }
        }
    } else {
        errors.push("runtime/widget.json scene.grid 需要 4..16 的 width/height".to_string());
    }

    let entities = scene.get("entities").and_then(|value| value.as_array());
    let mut entity_ids = HashSet::new();
    if !entities.is_some_and(|items| (1..=P4_SCENE_MAX_ENTITIES).contains(&items.len())) {
        errors.push(format!(
            "runtime/widget.json scene.entities 必须为 1-{} 项",
            P4_SCENE_MAX_ENTITIES
        ));
    }
    for (index, entity) in entities.into_iter().flatten().enumerate() {
        let label = format!("runtime/widget.json scene.entities[{}]", index);
        let Some(entity) = entity.as_object() else {
            errors.push(format!("{} 必须是对象", label));
            continue;
        };
        if !object_has_only_keys(
            entity,
            &[
                "id",
                "x",
                "y",
                "width",
                "height",
                "tone",
                "vx",
                "vy",
                "bounds",
                "shape",
                "sprite",
                "active",
                "collidable",
            ],
        ) {
            errors.push(format!("{} 含未知字段", label));
        }
        let id = entity
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if !valid_scene_id(id, 15) || !entity_ids.insert(id.to_string()) {
            errors.push(format!("{}.id 无效或重复", label));
        }
        let x = entity
            .get("x")
            .and_then(|value| value.as_i64())
            .unwrap_or(-1);
        let y = entity
            .get("y")
            .and_then(|value| value.as_i64())
            .unwrap_or(-1);
        let width = entity
            .get("width")
            .and_then(|value| value.as_i64())
            .unwrap_or(1);
        let height = entity
            .get("height")
            .and_then(|value| value.as_i64())
            .unwrap_or(1);
        if !(0..=15).contains(&x)
            || !(0..=15).contains(&y)
            || !(1..=8).contains(&width)
            || !(1..=8).contains(&height)
            || (grid_width > 0 && x + width > grid_width)
            || (grid_height > 0 && y + height > grid_height)
            || (entity.contains_key("tone") && !json_int_between(entity.get("tone"), 1, 4))
            || (entity.contains_key("vx") && !json_int_between(entity.get("vx"), -4, 4))
            || (entity.contains_key("vy") && !json_int_between(entity.get("vy"), -4, 4))
        {
            errors.push(format!("{} 的位置、尺寸、色阶或速度越界", label));
        }
        if entity.get("bounds").is_some_and(|bounds| {
            !matches!(
                bounds.as_str().unwrap_or(""),
                "clamp" | "wrap" | "bounce" | "hide" | "stop"
            )
        }) {
            errors.push(format!("{}.bounds 不受支持", label));
        }
        if entity.get("shape").is_some_and(|shape| {
            !shape
                .as_str()
                .is_some_and(|shape| P4_SCENE_SHAPES.contains(&shape))
        }) {
            errors.push(format!("{}.shape 不受支持", label));
        }
        if entity.get("sprite").is_some_and(|sprite| {
            !sprite
                .as_str()
                .is_some_and(|sprite| sprite_ids.contains(sprite))
        }) {
            errors.push(format!("{}.sprite 引用了未知精灵", label));
        }
        if ["active", "collidable"]
            .into_iter()
            .any(|field| entity.get(field).is_some_and(|value| !value.is_boolean()))
        {
            errors.push(format!("{} active/collidable 必须是布尔值", label));
        }
    }

    let transition_actions: HashSet<&str> = widget
        .get("transitions")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|value| value.get("on").and_then(|action| action.as_str()))
        .collect();
    let buttons_value = files
        .get("buttons.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .unwrap_or(serde_json::Value::Null);
    let button_actions: HashSet<&str> = buttons_value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| value.get("action").and_then(|action| action.as_str()))
        .collect();
    let rules = scene.get("rules").and_then(|value| value.as_array());
    if !rules.is_some_and(|items| (1..=P4_SCENE_MAX_RULES).contains(&items.len())) {
        errors.push(format!(
            "runtime/widget.json scene.rules 必须为 1-{} 项",
            P4_SCENE_MAX_RULES
        ));
    }
    for (index, rule) in rules.into_iter().flatten().enumerate() {
        let label = format!("runtime/widget.json scene.rules[{}]", index);
        let Some(rule) = rule.as_object() else {
            errors.push(format!("{} 必须是对象", label));
            continue;
        };
        if !object_has_only_keys(rule, &["on", "entity", "with", "edge", "do", "when"]) {
            errors.push(format!("{} 含未知字段", label));
        }
        let trigger = rule
            .get("on")
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if matches!(trigger,"collision"|"landed") {
            let entity = rule
                .get("entity")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            let with = rule
                .get("with")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if entity == with || !entity_ids.contains(entity) || !entity_ids.contains(with) {
                errors.push(format!("{} collision 需要两个不同的已声明实体", label));
            }
        } else if matches!(trigger, "edge" | "blocked") {
            let entity = rule
                .get("entity")
                .and_then(|value| value.as_str())
                .unwrap_or("");
            if !entity_ids.contains(entity) {
                errors.push(format!("{} 需要已声明实体", label));
            }
            let edge = rule.get("edge").and_then(|value| value.as_str());
            if trigger == "blocked" && edge.is_some() {
                errors.push(format!("{} blocked 不接受 edge", label));
            } else if edge
                .is_some_and(|edge| !matches!(edge, "any" | "left" | "right" | "top" | "bottom"))
            {
                errors.push(format!("{}.edge 不受支持", label));
            }
        } else if trigger != "tick"
            && (!valid_scene_id(trigger, 47)
                || !transition_actions.contains(trigger)
                || !button_actions.contains(trigger))
        {
            errors.push(format!(
                "{}.on 必须同时匹配 transition 与 button 动作",
                label
            ));
        }
        let operations = rule.get("do").and_then(|value| value.as_array());
        if !operations.is_some_and(|items| (1..=P4_SCENE_MAX_OPS).contains(&items.len())) {
            errors.push(format!("{}.do 必须为 1-{} 项", label, P4_SCENE_MAX_OPS));
        }
        for (op_index, operation) in operations.into_iter().flatten().enumerate() {
            validate_scene_op(
                operation,
                &entity_ids,
                &format!("{}.do[{}]", label, op_index),
                errors,
            );
        }
    }
}

fn validate_component_game(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    let Some(widget_bytes) = files.get("runtime/widget.json") else {
        return;
    };
    let widget: serde_json::Value = match serde_json::from_slice(widget_bytes) {
        Ok(value) => value,
        Err(error) => {
            errors.push(format!("runtime/widget.json 解析失败: {}", error));
            return;
        }
    };
    if widget.get("engine").is_some()
        && !widget
            .get("engine")
            .and_then(|value| value.as_str())
            .is_some_and(|engine| P4_RUNTIME_ENGINES.contains(&engine))
    {
        errors.push(format!(
            "runtime/widget.json engine 只支持 {}",
            P4_RUNTIME_ENGINES.join(" / ")
        ));
    }
    if widget.get("scene").is_some() && widget.get("game").is_some() {
        errors.push("runtime/widget.json scene 与旧版 game 不能同时存在".to_string());
    }
    validate_component_scene(&widget, files, errors);
    let Some(game) = widget.get("game") else {
        return;
    };
    let Some(game) = game.as_object() else {
        errors.push("runtime/widget.json game 必须是对象".to_string());
        return;
    };
    let game_type = game
        .get("type")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !matches!(game_type, "blocks" | "snake" | "flappy" | "gomoku") {
        errors.push(format!(
            "runtime/widget.json game.type 不支持 {}",
            game_type
        ));
        return;
    }
    let allowed_game_keys: HashSet<&str> = [
        "vertical_speed_percent",
        "direction_mode",
        "type",
        "tick_ms",
        "playing_state",
        "result_state",
        "score_var",
        "actions",
    ]
    .into_iter()
    .collect();
    if game
        .keys()
        .any(|key| !allowed_game_keys.contains(key.as_str()))
    {
        errors.push("runtime/widget.json game 含未知字段".to_string());
    }
    let tick_ms = game
        .get("tick_ms")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    if let Some(value)=game.get("vertical_speed_percent"){
        if game_type!="flappy"||!value.as_u64().is_some_and(|n|(25..=100).contains(&n)){
            errors.push("vertical_speed_percent 只支持 flappy 的 25-100 整数".into());
        }
    }
    if !(100..=2000).contains(&tick_ms) {
        errors.push("runtime/widget.json game.tick_ms 必须在 100-2000".to_string());
    }
    let state_ids: HashSet<&str> = widget
        .get("states")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str())
        .collect();
    let playing_state = game
        .get("playing_state")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let result_state = game
        .get("result_state")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    if !state_ids.contains(playing_state) || !state_ids.contains(result_state) {
        errors.push("runtime/widget.json game 引用了未知 playing/result 状态".to_string());
    }
    let score_var = game
        .get("score_var")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let score_var_type = widget
        .get("vars")
        .and_then(|value| value.get(score_var))
        .and_then(|value| value.get("type"))
        .and_then(|value| value.as_str());
    if score_var_type != Some("int") {
        errors.push("runtime/widget.json game.score_var 必须引用 int 变量".to_string());
    }
    let transition_actions: HashSet<&str> = widget
        .get("transitions")
        .and_then(|value| value.as_array())
        .into_iter()
        .flatten()
        .filter_map(|value| value.get("on").and_then(|action| action.as_str()))
        .collect();
    let buttons_value = files
        .get("buttons.json")
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok())
        .unwrap_or(serde_json::Value::Null);
    let button_actions: HashSet<&str> = buttons_value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| value.get("action").and_then(|action| action.as_str()))
        .collect();
    let mut required_actions: Vec<&str> = if game_type == "blocks" {
        vec!["start", "left", "right", "rotate", "drop"]
    } else if game_type == "snake" {
        vec!["start", "left", "right"]
    } else if game_type == "gomoku" {
        // place doubles as start/restart; the cursor needs all four directions.
        vec!["place", "left", "right", "up", "down", "undo"]
    } else {
        vec!["flap"]
    };
    if let Some(mode)=game.get("direction_mode"){
        if game_type!="snake"||mode!="absolute"||widget["input"]["engine"]!="p4-input-v1"{
            errors.push("绝对方向仅支持声明 p4-input-v1 的贪吃蛇".into());
        }
        required_actions.extend(["up","down"]);
    }
    if game.get("actions").is_some_and(|a|a.get("soft_drop").is_some()){
        if game_type!="blocks"||widget["input"]["engine"]!="p4-input-v1"{errors.push("软降仅支持声明 p4-input-v1 的方块".into());}
        required_actions.push("soft_drop");
    }
    let action_keys: HashSet<&str> = game
        .get("actions")
        .and_then(|value| value.as_object())
        .into_iter()
        .flat_map(|object| object.keys().map(String::as_str))
        .collect();
    if action_keys.len() != required_actions.len()
        || action_keys
            .iter()
            .any(|key| !required_actions.contains(key))
    {
        errors.push(format!(
            "runtime/widget.json {} game.actions 字段不完整或含未知动作",
            game_type
        ));
    }
    for key in &required_actions {
        let action = game
            .get("actions")
            .and_then(|value| value.get(*key))
            .and_then(|value| value.as_str())
            .unwrap_or("");
        if action.is_empty()
            || !transition_actions.contains(action)
            || !button_actions.contains(action)
        {
            errors.push(format!(
                "runtime/widget.json game.actions.{} 必须同时匹配 transition 与 button",
                key
            ));
        }
    }
}

pub fn validate_clawpkg_bytes(bytes: &[u8]) -> Result<ValidateClawpkgResult, String> {
    if bytes.len() > CLAWPKG_MAX_ARCHIVE_BYTES {
        return Err(format!(
            "clawpkg 压缩包超过 {} 字节上限",
            CLAWPKG_MAX_ARCHIVE_BYTES
        ));
    }
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    let mut dir_seen: HashMap<String, bool> = HashMap::new();
    let mut expanded_bytes = 0u64;

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|e| format!("not a valid zip: {}", e))?;
    if archive.has_duplicate_names() {
        return Err("clawpkg 含重复路径".into());
    }
    if archive.len() > CLAWPKG_MAX_ENTRIES {
        return Err(format!("clawpkg 文件数超过 {} 个上限", CLAWPKG_MAX_ENTRIES));
    }

    for i in 0..archive.len() {
        let entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let enclosed = entry
            .enclosed_name()
            .ok_or("clawpkg 含不安全路径")?;
        let name = enclosed
            .to_str()
            .ok_or_else(|| "clawpkg 路径必须是 UTF-8".to_string())?
            .replace('\\', "/");
        let base_name = name.rsplit('/').next().unwrap_or(name.as_str());
        if name.starts_with("__MACOSX/") || matches!(base_name, ".DS_Store" | "Thumbs.db") {
            continue;
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(format!("clawpkg 不允许符号链接: {}", name));
        }
        if entry.size() > CLAWPKG_MAX_ENTRY_BYTES {
            return Err(format!("clawpkg 文件 {} 超过单文件大小上限", name));
        }
        let remaining = CLAWPKG_MAX_EXPANDED_BYTES - expanded_bytes;
        if entry.size() > remaining {
            return Err("clawpkg 解压后总大小超过上限".to_string());
        }
        for d in REQUIRED_DIRS {
            if name.starts_with(d) || entry.is_dir() && name == d.trim_end_matches('/') {
                dir_seen.insert((*d).to_string(), true);
            }
        }
        if entry.is_file() {
            let declared = entry.size();
            let mut buf = Vec::new();
            entry
                .take(CLAWPKG_MAX_ENTRY_BYTES.min(remaining) + 1)
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            if buf.len() as u64 > CLAWPKG_MAX_ENTRY_BYTES {
                return Err(format!("clawpkg 文件 {} 超过单文件大小上限", name));
            }
            expanded_bytes = expanded_bytes.checked_add(buf.len() as u64)
                .filter(|n| *n <= CLAWPKG_MAX_EXPANDED_BYTES)
                .ok_or("clawpkg 解压后总大小超过上限")?;
            if buf.len() as u64 != declared {
                return Err(format!("clawpkg 文件 {} 声明长度与实际解压长度不一致", name));
            }
            if files.contains_key(&name) {
                return Err(format!("clawpkg 含重复路径: {}", name));
            }
            files.insert(name, buf);
        }
    }

    // Files-only archives omit empty directories. The importer creates this
    // root after extraction; referenced assets are still checked individually.
    let implicit_assets = !files.contains_key("assets");
    validate_clawpkg_collected(files, |d| {
        (d == "assets/" && implicit_assets) || dir_seen.get(d).copied().unwrap_or(false)
    })
}

/// Build the manifest preview from the collected file map. Mutates `errors` with
/// any structural problems (missing fields, unknown slots, byte overflow). Returns
/// `Some(preview)` only when nothing was pushed to `errors` during this call.
fn build_manifest_preview(
    files: &HashMap<String, Vec<u8>>,
    errors: &mut Vec<String>,
) -> Option<ClawpkgManifestPreview> {
    let meta_bytes = files.get("component.json")?;
    let v: serde_json::Value = match serde_json::from_slice(meta_bytes) {
        Ok(v) => v,
        Err(e) => {
            errors.push(format!("component.json 解析失败: {}", e));
            return None;
        }
    };
    let id = v.get("id").and_then(|x| x.as_str()).unwrap_or("");
    let name = v.get("name").and_then(|x| x.as_str()).unwrap_or("");
    let version = v.get("version").and_then(|x| x.as_str()).unwrap_or("");
    let kind = v.get("kind").and_then(|x| x.as_str());
    let had_errors_before = errors.len();
    validate_p4_device_json_strings(files, errors);
    if id.is_empty() || name.is_empty() || version.is_empty() {
        errors.push("component.json 必须含 id、name、version".to_string());
    }
    if !id.is_empty() && !valid_component_id(id) {
        errors.push(
            "component.json id 必须为 1-47 位小写 ASCII 标识（字母开头，仅 a-z、0-9、-、_）"
                .to_string(),
        );
    }
    if v.get("kind").is_some() && !matches!(kind, Some("game" | "tool")) {
        errors.push("component.json kind 只支持 game/tool".to_string());
    }
    validate_component_buttons(files, errors);
    validate_p4_compact_json_sizes(files, errors);
    validate_p4_widget_vars_shape(files, errors);
    validate_p4_runtime_dashboard_rules(files, errors);
    validate_widget_data(files, errors);
    validate_widget_media(files, errors);
    let mut python_declared = false;
    if let Some(runtime)=files.get("runtime/widget.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()){
        // Track C extensions (sequence/samples/clip/big_images/events) are validated by their own
        // module; the unchanged validators see the base declaration.
        let is_device_runtime = runtime.get("hachiWasm").is_some()
            || runtime["engine"].as_str().is_some_and(|name| name.starts_with("p4-bounded-runtime-"));
        let shape = if is_device_runtime {
            validate_p4_runtime_shell(&runtime)
        } else {
            validate_p4_transition_sources(&runtime)
        };
        if let Err(error) = shape {
            errors.push(error);
        }
        if runtime.get("accessory").is_some() && files.get("buttons.json").is_some_and(|bytes|
            serde_json::from_slice::<serde_json::Value>(bytes).ok() != Some(serde_json::json!([]))) {
            errors.push("蓝牙配件面板须使用空按键声明".into());
        }
        let source_runtime = runtime;
        let runtime=crate::component_capability_ext::strip(&source_runtime);
        if let Err(e)=crate::component_extension::validate_app_runtime(&runtime){errors.push(e);}
        if runtime.get("form").is_some(){
            let buttons=files.get("buttons.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()).unwrap_or_default();
            if let Err(e)=crate::component_extension::app_form::validate_bindings(&runtime,&buttons){errors.push(e);}
        }
        if let Some(hold)=runtime["input"]["hold"].as_str(){
            let b=files.get("buttons.json").and_then(|v|serde_json::from_slice::<serde_json::Value>(v).ok());
            if !b.as_ref().and_then(|v|v.as_array()).is_some_and(|a|a.iter().any(|b|b["action"]==hold&&b["event"]=="button.sw1.short_press")){errors.push("蓄力动作必须绑定 SW1 短按以捕获按住和松开".into());}
        }
        if runtime.get("host").is_some()||files.contains_key("pc/application.json"){
            match files.get("pc/application.json").ok_or("缺少 PC 应用声明".to_string()).and_then(|b|crate::app_services::parse(b,&runtime)){
                Ok(declaration)=>{python_declared=crate::component_composition::python_spec(&declaration).is_some();},Err(e)=>errors.push(e)
            }
            let mut images:HashSet<String>=runtime["surface"]["images"].as_array().into_iter().flatten().filter_map(|v|v["asset"].as_str().map(str::to_owned)).collect();
            if let (Some((frames,_)),Some(asset))=(crate::app_graphics::keyframes(&runtime["surface"]),runtime["surface"]["images"][0]["asset"].as_str()){for k in 2..=frames{images.insert(crate::app_graphics::keyframe_asset(asset,k));}}
            for path in files.keys(){
                let notice=path=="LICENSE.txt"||path=="THIRD_PARTY_NOTICES.txt"||path.eq_ignore_ascii_case("README.md")||path.eq_ignore_ascii_case("README.txt")||path.starts_with("licenses/");
                let media=crate::component_capability_ext::media_assets(&source_runtime).iter().any(|(p,_)|p==path);
                if !REQUIRED_FILES.contains(&path.as_str())&&!matches!(path.as_str(),"hachiapp.json"|HACHI_COVER_PATH|"pc/application.json"|"assets/.keep")&&!(python_declared&&path==crate::component_python::PATH)&&!images.contains(path.as_str())&&!media&&!notice{errors.push("PC 应用包含额外文件".into());}
            }
        }
        if runtime.get("surface").is_some()&&runtime.get("media").is_none(){
            let game_surface=runtime["surface"].get("game_view").is_some();
            let data_surface=runtime["surface"].get("data_view").is_some();
            let scene_surface=runtime["surface"].get("scene_view").is_some();
            let side_surface=runtime["scene"]["engine"]==crate::side_scene::ENGINE;
            if runtime["engine"]!="p4-bounded-runtime-v4"||((game_surface||side_surface)&&kind!=Some("game"))||(data_surface&&kind!=Some("tool"))||(!game_surface&&!data_surface&&!scene_surface&&!side_surface&&(kind!=Some("tool")||["scene","game","instrument","data"].iter().any(|k|runtime.get(*k).is_some()))){
                errors.push("通用应用布局仅支持 v4 tool，不能混用原生场景".into());
            }
            if let Err(e)=crate::component_extension::validate_app_surface(&runtime["surface"],Some(&runtime)){errors.push(e);}
            for (index,im) in runtime["surface"]["images"].as_array().into_iter().flatten().enumerate(){
                let frames=if index==0{crate::app_graphics::keyframes(&runtime["surface"]).map_or(1,|(f,_)|f)}else{1};
                for frame in 1..=frames{
                    match im["asset"].as_str().map(|p|crate::app_graphics::keyframe_asset(p,frame)).and_then(|p|files.get(&p)){
                        Some(bytes)=>{if let Err(e)=crate::component_extension::decode_surface_image(im,bytes){errors.push(e);}},
                        None=>errors.push("通用应用图片缺失".into())
                    }
                }
            }
        }
    }
    if files.contains_key("pc/extension.json") {
        let source=files.get("runtime/widget.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()).and_then(|v|v["media"]["source"].as_str().map(str::to_owned));
        if source.as_deref()!=Some(format!("pc.{id}").as_str()){errors.push("PC 扩展必须与组件 ID、媒体源绑定".into());}
        let runtime:serde_json::Value=files.get("runtime/widget.json").and_then(|b|serde_json::from_slice(b).ok()).unwrap_or_default();
        let surface = &runtime["surface"];
        let mut allowed: HashSet<String> = crate::component_capability_ext::media_assets(&runtime)
            .into_iter().map(|(path, _)| path).collect();
        for (index, image) in surface["images"].as_array().into_iter().flatten().enumerate() {
            let Some(asset) = image["asset"].as_str() else { continue };
            let frames = if index == 0 {
                crate::app_graphics::keyframes(surface).map_or(1, |(count, _)| count)
            } else { 1 };
            for frame in 1..=frames {
                let path = crate::app_graphics::keyframe_asset(asset, frame);
                match files.get(&path) {
                    Some(bytes) => {
                        if let Err(error) = crate::component_extension::decode_surface_image(image, bytes) {
                            errors.push(error);
                        }
                    }
                    None => errors.push(format!("缺少图片: {path}"))
                }
                allowed.insert(path);
            }
        }
        // Legal notices stay in the PC resource package; the USB transaction
        // excludes them. Match the server/PetUI gate without allowing scripts
        // or general-purpose files under the licenses directory.
        let license_path=regex::Regex::new(r"^licenses/[A-Za-z0-9_.-]+\.(?:txt|md)$").expect("static license path");
        let catalog_path=crate::component_extension::CATALOG_PATH;
        if files.keys().any(|p|!REQUIRED_FILES.contains(&p.as_str())&&!matches!(p.as_str(),"hachiapp.json"|"runtime/app.wasm"|"pc/cover.png"|"pc/extension.json")&&p!=catalog_path&&p!="assets/.keep"&&p!="LICENSE.txt"&&p!="THIRD_PARTY_NOTICES.txt"&&!p.eq_ignore_ascii_case("README.md")&&!p.eq_ignore_ascii_case("README.txt")&&!license_path.is_match(p)&&!allowed.contains(p.as_str())){errors.push("声明式媒体包不能携带用户数据、凭据或额外文件".into());}
        // A bundled catalog must be declared, present, and bounded; never one without the other.
        let declared=files.get("pc/extension.json").and_then(|b|serde_json::from_slice::<serde_json::Value>(b).ok()).and_then(|v|v["search"]["catalog"].as_str().map(str::to_owned));
        match (declared.as_deref(),files.get(catalog_path)) {
            (Some(path),Some(bytes)) if path==catalog_path => { if let Err(e)=crate::component_extension::Extension::validate_catalog_bytes(bytes){errors.push(e);} }
            (Some(_),_) => errors.push("PC 扩展声明了包内电台目录，但缺少 pc/catalog.json".into()),
            (None,Some(_)) => errors.push("pc/catalog.json 必须由 pc/extension.json 的 search.catalog 声明".into()),
            (None,None) => {}
        }
    }
    validate_widget_instrument(files, errors);
    validate_p4_widget_effect_bounds(files, errors);
    validate_p4_widget_logic(files, errors);
    validate_p4_widget_quota(files, errors);
    validate_p4_widget_sfx(files, errors);
    crate::component_capability_ext::validate(files, errors);
    validate_component_game(files, errors);
    match (python_declared, files.get(crate::component_python::PATH)) {
        (true, Some(source)) => {
            if let Err(error) = crate::component_python::validate_source(source) { errors.push(error); }
        }
        (true, None) => errors.push("Python 声明缺少 pc/plugin.py".into()),
        (false, Some(_)) => errors.push("pc/plugin.py 需要唯一的 Python 数据源声明".into()),
        _ => (),
    }
    /* Read dashboard. Most slots are flat strings; `progress` may be an object
    {value, label} which we flatten to "<value>:<label>" so it serializes as
    a normal slot for the device parser. */
    let mut dashboard_map: HashMap<String, String> = HashMap::new();
    if let Some(dash_val) = files
        .get("negative-screen.json")
        .and_then(|d| serde_json::from_slice::<serde_json::Value>(d).ok())
        .and_then(|v| v.get("dashboard").cloned())
    {
        if let Some(obj) = dash_val.as_object() {
            for (k, v) in obj {
                if k == "progress" && v.is_object() {
                    let value = v
                        .get("value")
                        .and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
                        .unwrap_or(0);
                    let label = v.get("label").and_then(|x| x.as_str()).unwrap_or("");
                    dashboard_map.insert("progress".to_string(), format!("{}:{}", value, label));
                } else if let Some(s) = v.as_str() {
                    dashboard_map.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    for (slot, value) in &dashboard_map {
        let known = COMPONENT_DASHBOARD_V1_SLOTS.iter().find(|(k, _)| k == slot);
        match known {
            None => errors.push(format!("negative-screen.json 含未知槽位 {}", slot)),
            Some((_, max_bytes)) => {
                if value.len() > *max_bytes {
                    errors.push(format!("槽位 {} 超出 {} 字节上限", slot, max_bytes));
                } else if component_visual_slot_values(slot)
                    .is_some_and(|allowed| !allowed.contains(&value.as_str()))
                {
                    errors.push(format!("槽位 {} 含未知视觉预置 {}", slot, value));
                }
            }
        }
    }
    if errors.len() == had_errors_before {
        Some(ClawpkgManifestPreview {
            id: id.to_string(),
            name: name.to_string(),
            version: version.to_string(),
            kind: kind.map(str::to_string),
            dashboard: dashboard_map,
            sync_requirements: files.get("runtime/widget.json")
                .and_then(|bytes| serde_json::from_slice(bytes).ok())
                .map(|runtime| {
                    let mut requirements = ComponentSyncRequirements::from_runtime(&runtime);
                    if let Some(module) = files.get("runtime/app.wasm") {
                        requirements.minimum_limits.insert("widgetWasmMaxBytes", module.len());
                        if let Some((_, _, pages, _, _)) = wasm_profile_details(module) {
                            requirements.minimum_limits.insert("widgetWasmMemoryPages", usize::from(pages));
                        }
                    }
                    if let Some(bank) = files.get(crate::wasm_audio::ASSET) {
                        requirements.minimum_limits.insert("widgetWasmAudioMaxBytes", bank.len());
                    }
                    requirements
                })
                .unwrap_or_default(),
        })
    } else {
        None
    }
}

pub(crate) fn collect_clawpkg_directory_files(
    root: &std::path::Path,
) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut files = HashMap::new();
    let mut pending = VecDeque::from([root.to_path_buf()]);
    let mut entry_count = 0usize;
    let mut expanded_bytes = 0u64;

    while let Some(directory) = pending.pop_front() {
        let remaining = CLAWPKG_MAX_ENTRIES - entry_count;
        let mut entries = std::fs::read_dir(&directory)
            .map_err(|error| format!("read directory {}: {}", directory.display(), error))?
            .take(remaining + 1)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("read directory {}: {}", directory.display(), error))?;
        if entries.len() > remaining {
            return Err(format!("clawpkg 文件数超过 {} 个上限", CLAWPKG_MAX_ENTRIES));
        }
        entry_count += entries.len();
        entries.sort_by_key(std::fs::DirEntry::file_name);

        for entry in entries {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|_| format!("clawpkg 含不安全路径: {}", path.display()))?;
            let name = relative
                .to_str()
                .ok_or_else(|| "clawpkg 路径必须是 UTF-8".to_string())?;
            if name.contains(':') || (cfg!(unix) && name.contains('\\')) {
                return Err(format!("clawpkg 含不安全的平台路径: {name}"));
            }
            let name = name.replace('\\', "/");
            let file_type = entry
                .file_type()
                .map_err(|error| format!("stat {}: {}", path.display(), error))?;
            if file_type.is_symlink() {
                return Err(format!("clawpkg 不允许符号链接: {}", name));
            }
            if file_type.is_dir() {
                pending.push_back(path);
                continue;
            }
            if !file_type.is_file() {
                return Err(format!("clawpkg 不允许特殊文件: {}", name));
            }

            let size = entry
                .metadata()
                .map_err(|error| format!("stat {}: {}", path.display(), error))?
                .len();
            if size > CLAWPKG_MAX_ENTRY_BYTES {
                return Err(format!("clawpkg 文件 {} 超过单文件大小上限", name));
            }
            let remaining = CLAWPKG_MAX_EXPANDED_BYTES - expanded_bytes;
            if size > remaining {
                return Err("clawpkg 解压后总大小超过上限".to_string());
            }

            let bytes = read_clawpkg_source_file(&path, CLAWPKG_MAX_ENTRY_BYTES.min(remaining))?;
            expanded_bytes = expanded_bytes.checked_add(bytes.len() as u64)
                .filter(|n| *n <= CLAWPKG_MAX_EXPANDED_BYTES)
                .ok_or("clawpkg 解压后总大小超过上限")?;
            if files.insert(name.clone(), bytes).is_some() {
                return Err(format!("clawpkg 含重复路径: {}", name));
            }
        }
    }

    Ok(files)
}

/// Read an explicit local source, never a FIFO/device or a followed final symlink.
/// Bound actual bytes and recheck the opened descriptor, not only path metadata.
pub(crate) fn read_clawpkg_source_file(path: &std::path::Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let before = std::fs::symlink_metadata(path).map_err(|_| "clawpkg 源文件不可读")?;
    if !before.file_type().is_file() || before.len() > max_bytes {
        return Err("clawpkg 源必须为大小受限的普通文件".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000).share_mode(1);
    }
    let mut file = options.open(path).map_err(|_| "clawpkg 源文件不可读")?;
    let opened = file.metadata().map_err(|_| "clawpkg 源文件不可读")?;
    if !opened.is_file() || opened.len() > max_bytes {
        return Err("clawpkg 源必须为大小受限的普通文件".into());
    }
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != opened.dev() || before.ino() != opened.ino() {
            return Err("clawpkg 源文件已变化".into());
        }
    }
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if opened.file_attributes() & 0x400 != 0 {
            return Err("clawpkg 源不允许重解析点".into());
        }
    }
    let limit = max_bytes.checked_add(1).ok_or("clawpkg 读取限额无效")?;
    let mut bytes = Vec::new();
    (&mut file).take(limit).read_to_end(&mut bytes).map_err(|_| "clawpkg 源文件读取失败")?;
    if bytes.len() as u64 > max_bytes {
        return Err("clawpkg 源文件超过大小上限".into());
    }
    if bytes.len() as u64 != opened.len()
        || file.metadata().map_err(|_| "clawpkg 源文件不可读")?.len() != opened.len() {
        return Err("clawpkg 源文件读取期间变化".into());
    }
    Ok(bytes)
}

pub fn validate_clawpkg_at_path(path: &std::path::Path) -> Result<ValidateClawpkgResult, String> {
    /* Skill-generated drafts land as directories (the agent's working copy);
    distributed clawpkgs land as .zip / .clawpkg files. Dispatch on metadata
    so both shapes feed the same validator. */
    let meta =
        std::fs::symlink_metadata(path).map_err(|e| format!("stat {}: {}", path.display(), e))?;
    if meta.file_type().is_symlink() {
        return Err(format!("clawpkg 不允许符号链接: {}", path.display()));
    }
    if meta.is_dir() {
        let files = collect_clawpkg_directory_files(path)?;
        validate_clawpkg_collected(files, |dir| path.join(dir).is_dir())
    } else {
        if meta.len() > CLAWPKG_MAX_ARCHIVE_BYTES as u64 {
            return Err(format!(
                "clawpkg 压缩包超过 {} 字节上限",
                CLAWPKG_MAX_ARCHIVE_BYTES
            ));
        }
        let bytes = read_clawpkg_source_file(path, CLAWPKG_MAX_ARCHIVE_BYTES as u64)?;
        validate_clawpkg_bytes(&bytes)
    }
}

/// Shared core: validate a manifest after files are collected (from zip or fs walk).
/// `dir_exists` reports whether REQUIRED_DIRS are present in the source.
fn validate_clawpkg_collected(
    files: HashMap<String, Vec<u8>>,
    dir_exists: impl Fn(&str) -> bool,
) -> Result<ValidateClawpkgResult, String> {
    let mut errors: Vec<String> = Vec::new();
    for f in REQUIRED_FILES {
        if !files.contains_key(*f) {
            errors.push(format!("缺少 {}", f));
        }
    }
    for d in REQUIRED_DIRS {
        if !dir_exists(d) {
            errors.push(format!("缺少 {}", d));
        }
    }
    validate_hachiapp_files(&files, &mut errors);
    let preview = build_manifest_preview(&files, &mut errors);
    Ok(ValidateClawpkgResult {
        ok: errors.is_empty(),
        manifest: preview,
        errors,
    })
}

pub(crate) const HACHI_MAX_MODULE_BYTES: usize = 192 * 1024;
pub(crate) const HACHI_NATIVE_CANVAS: &str = "640x480-v1";
pub(crate) const HACHI_CREDENTIAL_STORE: &str = "component-vault-v1";
const VAULT_IMPORTS: [&[u8]; 3] = [b"credential_write", b"credential_read", b"credential_erase"];
pub(crate) const HACHI_HOST_PROFILE: &str = "hachi-host-v1";
pub(crate) const HACHI_DATA_PROFILE: &str = "p4-wasm-data-v1";
#[derive(Clone, Copy)]
pub(crate) struct WasmRenderProfile {
    import: &'static [u8],
    pub(crate) declaration: &'static str,
    capability: &'static str,
    pub(crate) version: &'static str,
}

const HACHI_RENDER_PROFILES: [WasmRenderProfile; 4] = [
    WasmRenderProfile { import: b"stack_draw", declaration: "hachiStack",
        capability: "widgetWasmSpriteStack", version: "mirui-sprite-stack-v1" },
    WasmRenderProfile { import: b"terrain_draw", declaration: "hachiTerrain",
        capability: "widgetWasmStackTerrain", version: "mirui-height-field-v1" },
    WasmRenderProfile { import: b"world_draw", declaration: "hachiWorld",
        capability: "widgetWasmStackWorld", version: "mirui-world-canvas-v1" },
    WasmRenderProfile { import: b"scene_draw", declaration: "hachiScene",
        capability: "widgetWasmScene", version: "mirui-scene-v1" },
];

pub(crate) fn has_wasm_render_declaration(widget: &serde_json::Map<String, serde_json::Value>) -> bool {
    HACHI_RENDER_PROFILES.iter().any(|profile| widget.get(profile.declaration).is_some())
}

fn wasm_u32(bytes: &mut &[u8]) -> Option<u32> {
    let mut value = 0;
    for shift in (0..=28).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        if shift == 28 && byte > 15 { return None; }
        value |= u32::from(byte & 127) << shift;
        if byte < 128 { return Some(value); }
    }
    None
}

fn wasm_name<'a>(bytes: &mut &'a [u8]) -> Option<&'a [u8]> {
    let length = wasm_u32(bytes)? as usize;
    let name = bytes.get(..length)?;
    *bytes = &bytes[length..];
    Some(name)
}

pub(crate) fn wasm_data_profile(bytes: &[u8]) -> bool {
    wasm_imports(bytes).is_some_and(|(_, names)| names.contains(b"data_read".as_slice()))
}

pub(crate) fn wasm_profile(bytes: &[u8]) -> Option<(bool, bool, u8)> {
    wasm_profile_details(bytes).map(|(native,services,pages,_,_)|(native,services,pages))
}
pub(crate) fn wasm_profile_details(bytes: &[u8]) -> Option<(bool, bool, u8, bool, bool)> {
    let (pages, imports) = wasm_imports(bytes)?;
    let native = imports.contains(b"canvas640".as_slice());
    let services = [b"clock_read".as_slice(), b"uv_read", b"random_u32"]
        .iter().any(|name| imports.contains(name));
    Some((native, services, pages, imports.contains(b"media_cmd".as_slice()),
          imports.contains(b"sample".as_slice())))
}

// Vault imports accept only the published i32 signatures. Resolve their actual
// type indices so an unused or differently typed import cannot impersonate the ABI.
fn vault_signature(mut types: &[u8], index: u32, name: &[u8]) -> Option<()> {
    if index >= wasm_u32(&mut types)? { return None; }
    for entry in 0..=index {
        types = types.strip_prefix(&[0x60])?;
        let params = wasm_name(&mut types)?;
        let results = wasm_name(&mut types)?;
        if entry == index {
            let expected: &[u8] = if name == b"credential_erase" { &[0x7f] } else { &[0x7f; 3] };
            return (params == expected && results == [0x7f]).then_some(());
        }
    }
    None
}

fn wasm_imports(bytes: &[u8]) -> Option<(u8, std::collections::HashSet<&[u8]>)> {
    wasm_sections(bytes).map(|(pages, names, _)| (pages, names))
}

pub(crate) fn desktop_input_profile(bytes: &[u8]) -> Option<(u8, bool)> {
    wasm_sections(bytes).map(|(_, _, profile)| profile)
}

fn wasm_sections(bytes: &[u8]) -> Option<(u8, std::collections::HashSet<&[u8]>, (u8, bool))> {
    let mut desktop = 0;
    let mut focused_keys = false;
    if bytes.len() > HACHI_MAX_MODULE_BYTES { return None; }
    let mut cursor = bytes.strip_prefix(b"\0asm\x01\0\0\0")?;
    let mut pages = None;
    let mut saw_imports = false;
    let mut types = &[][..];
    let mut imports = std::collections::HashSet::new();
    while let Some((&id, rest)) = cursor.split_first() {
        cursor = rest;
        let size = wasm_u32(&mut cursor)? as usize;
        let mut section = cursor.get(..size)?;
        cursor = &cursor[size..];
        match id {
            0 => {
                let name = wasm_name(&mut section)?;
                if name == b"hachi-keys-v1" {
                    if focused_keys || section != [1] { return None; }
                    focused_keys = true;
                } else if name == b"hachi-input-v1" {
                    if desktop != 0 || section.len() != 1 || !(1..=3).contains(&section[0]) {
                        return None;
                    }
                    desktop = section[0];
                }
            }
            1 => types = section,
            8 => return None,
            2 => {
                let count = wasm_u32(&mut section)?;
                if saw_imports || count > 22 + VAULT_IMPORTS.len() as u32 { return None; }
                saw_imports = true;
                for _ in 0..count {
                    if wasm_name(&mut section)? != b"hachi" { return None; }
                    let name = wasm_name(&mut section)?;
                    if !matches!(name, b"canvas640" | b"text" | b"rect" | b"blit" | b"sprite" |
                        b"tone" | b"load" | b"save" | b"media_cmd" | b"clock_read" | b"uv_read" | b"random_u32" | b"sample" | b"data_read" | b"service_submit" | b"service_poll" | b"service_read" | b"service_release")
                        && !VAULT_IMPORTS.contains(&name)
                        && !HACHI_RENDER_PROFILES.iter().any(|profile| profile.import == name)
                    {
                        return None;
                    }
                    if !imports.insert(name) {
                        return None;
                    }
                    section = section.strip_prefix(&[0])?;
                    let type_index = wasm_u32(&mut section)?;
                    if VAULT_IMPORTS.contains(&name) { vault_signature(types, type_index, name)?; }
                }
                if !section.is_empty() { return None; }
            }
            5 => {
                if pages.is_some() { return None; }
                pages = match section {
                    [1, 1, 2, 2] => Some(2),
                    [1, 1, 4, 4] => Some(4),
                    _ => return None,
                };
            }
            _ => {}
        }
    }
    if !imports.contains(b"canvas640".as_slice()) {
        return None;
    }
    // Focused key names share the text mailbox on R355.
    if focused_keys && desktop & 2 == 0 { return None; }
    Some((pages?, imports, (desktop, focused_keys)))
}

pub(crate) fn wasm_render_profiles(bytes: &[u8]) -> Option<impl Iterator<Item = (WasmRenderProfile, bool)> + '_> {
    let (_, imports) = wasm_imports(bytes)?;
    Some(HACHI_RENDER_PROFILES.into_iter().map(move |profile| (profile, imports.contains(profile.import))))
}

pub(crate) fn validate_wasm_render_declarations(widget: &serde_json::Value, module: Option<&[u8]>) -> Result<(), String> {
    let imports = module.and_then(wasm_imports).map(|(_, imports)| imports).unwrap_or_default();
    for profile in HACHI_RENDER_PROFILES {
        match (imports.contains(profile.import), widget.get(profile.declaration)) {
            (false, None) => {}
            (true, Some(value)) if value == profile.version => {}
            _ => return Err(format!("WASM {} 声明与模块不匹配", profile.declaration)),
        }
    }
    Ok(())
}

pub(crate) fn validate_component_services(widget: &serde_json::Value, module: Option<&[u8]>) -> Result<(), String> {
    let has_wasm = module.is_some() || widget.get("hachiWasm").is_some();
    crate::component_vault::validate(widget, has_wasm)?;
    if widget.get("wasmConfig").is_some() {
        return Err("wasmConfig 请放在 pc/wasm-config.json，不要写入 runtime/widget.json（设备固件会拒收未知顶层字段）".into());
    }
    let declared = widget.get("hachiCredentials");
    if declared.is_some_and(|profile| profile != HACHI_CREDENTIAL_STORE) {
        return Err("hachiCredentials 必须是 component-vault-v1".into());
    }
    let imports = module.map(|bytes| wasm_imports(bytes).map(|(_, names)| names)
        .ok_or("WASM 模块或导入无效")).transpose()?.unwrap_or_default();
    if module.is_some() && declared.is_some() != VAULT_IMPORTS.iter().any(|name| imports.contains(name)) {
        return Err("WASM 凭据接口与 hachiCredentials 声明不匹配".into());
    }
    let used = [b"service_submit".as_slice(), b"service_poll", b"service_read", b"service_release"]
        .iter().any(|name| imports.contains(name));
    let uses_data = imports.contains(b"data_read".as_slice());
    match (uses_data, widget.get("hachiData")) {
        (false, None) => {}
        (true, Some(value)) if value == HACHI_DATA_PROFILE => {}
        _ => return Err("WASM 数据读取声明与模块不匹配".into()),
    }
    match (used, widget.get("hachiNetwork")) {
        (false, None) => Ok(()),
        (true, Some(policy)) => crate::component_network::validate(policy),
        _ => Err("WASM 网络能力声明与模块不匹配".into()),
    }
}

pub(crate) const HACHI_COVER_PATH: &str = "pc/cover.png";
pub(crate) const HACHI_COVER_MAX: u64 = 256 * 1024;

fn decode_hachi_cover(bytes: &[u8]) -> Option<image::DynamicImage> {
    use image::ImageDecoder;
    if bytes.len() as u64 > HACHI_COVER_MAX { return None; }
    let decoder = image::codecs::png::PngDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    if !matches!(decoder.dimensions(), (320, 240) | (640, 480)) { return None; }
    image::DynamicImage::from_decoder(decoder).ok()
}

pub(crate) fn require_publication_cover(bytes: Option<&[u8]>) -> Result<(), String> {
    let image = decode_hachi_cover(bytes.ok_or("交付包缺少封面 pc/cover.png，请添加实际组件画面")?)
        .ok_or("封面需为可解码的 640×480 PNG，且不超过 256 KiB")?;
    if image.width() != 640 || image.height() != 480 {
        return Err("请从组件原生画面导出 640×480 PNG 封面".into());
    }
    let tile = crate::usb_serial::center_thumb::encode(&image);
    let color = |index:u8| &tile[usize::from(index)*2..usize::from(index)*2+2];
    let first = color(tile[32] >> 4);
    if tile[32..].iter().any(|pair| color(pair >> 4) != first || color(pair & 15) != first) { return Ok(()); }
    Err("封面缩至 64×48 后为空白或纯色，请截取有代表性的组件画面".into())
}

fn validate_hachiapp_files(files: &HashMap<String, Vec<u8>>, errors: &mut Vec<String>) {
    use sha2::{Digest, Sha256};
    let read_json = |name: &str| files.get(name).and_then(|raw| serde_json::from_slice::<serde_json::Value>(raw).ok());
    let component = read_json("component.json").unwrap_or_default();
    let widget = read_json("runtime/widget.json").unwrap_or_default();
    let canonical = files.contains_key("hachiapp.json");
    let valid_manifest = read_json("hachiapp.json").is_some_and(|m|
        m["format"] == "hachiapp/1" && m["id"].as_str().is_some() && m["id"] == component["id"]);
    if canonical && !valid_manifest {
        errors.push(".hachiapp 清单或组件 ID 无效".into());
    }
    if let Some(cover) = files.get(HACHI_COVER_PATH) {
        if !valid_manifest || decode_hachi_cover(cover).is_none() {
            errors.push("封面必须是 .hachiapp 的 320×240 或 640×480 PNG，且不超过 256 KiB".into());
        }
    }
    match (widget.get("hachiWasm"), files.get("runtime/app.wasm")) {
        (None, None) if widget.get("hachiCanvas").is_none() && widget.get("hachiHost").is_none() => {},
        (None, Some(_)) => errors.push("运行时清单缺少 hachiWasm 模块摘要".into()),
        (_, None) => errors.push("组件缺少 WASM 文件 runtime/app.wasm".into()),
        (Some(_), Some(_)) if !valid_manifest => {
            if !canonical {
                errors.push("WASM 组件缺少 hachiapp.json 清单".into());
            }
        },
        (Some(hash), Some(bytes)) => {
            if component["id"] != "city-radio" && wasm_profile_details(bytes).is_some_and(|(_,_,_,media,_)|media) {
                errors.push("media_cmd 仅用于旧电台兼容；自定义音乐组件请使用 local-media 服务桥".into());
            }
            if !hash.as_str().is_some_and(|h| h == format!("{:x}", Sha256::digest(bytes))) {
                errors.push("WASM 文件与清单的 SHA-256 不一致，请重新构建并打包".into());
            }
            if let Some((native, services, _)) = wasm_profile(bytes) {
                let canvas_matches = if native { widget["hachiCanvas"] == HACHI_NATIVE_CANVAS }
                    else { widget.get("hachiCanvas").is_none() };
                let host_matches = if services { widget["hachiHost"] == HACHI_HOST_PROFILE }
                    else { widget.get("hachiHost").is_none() };
                if !canvas_matches || !host_matches {
                    errors.push("WASM 画布或宿主能力声明与模块不匹配".into());
                }
            } else {
                errors.push("WASM 须使用 640×480 原生画布、固定内存及支持的接口，请用当前 PetUI 重新构建".into());
            }
        },
    }
    if let Err(error) = validate_component_services(&widget, files.get("runtime/app.wasm").map(Vec::as_slice)) {
        errors.push(error);
    }
    if let Err(error) = crate::wasm_config::validate_package(files, &widget, files.contains_key("runtime/app.wasm") || widget.get("hachiWasm").is_some()) {
        errors.push(error);
    }
    if let Err(error) = validate_wasm_render_declarations(&widget, files.get("runtime/app.wasm").map(Vec::as_slice)) {
        errors.push(error);
    }
    use crate::wasm_audio;
    let uses_audio = files.get("runtime/app.wasm").and_then(|b| wasm_profile_details(b)).is_some_and(|p| p.4);
    let declares_audio = widget["hachiAudio"] == wasm_audio::PROFILE;
    if uses_audio != declares_audio || (!declares_audio && widget.get("hachiAudio").is_some()) {
        errors.push("WASM 音频声明与模块不匹配".into());
    }
    match (declares_audio, widget.get("hachiAudioSha256"), files.get(wasm_audio::ASSET)) {
        (false, None, None) => {},
        (true, Some(hash), Some(bank))
            if hash.as_str().is_some_and(|h| h == format!("{:x}", Sha256::digest(bank))) => {
                if let Err(error) = wasm_audio::validate(bank) {
                    errors.push(error);
                }
                if ["instrument", "media", "local", "program", "host", "sequence", "samples", "sfx"]
                    .into_iter().any(|key| widget.get(key).is_some())
                    || widget["surface"].get("big_images").is_some()
                    || widget["surface"]["nodes"].as_array().is_some_and(|nodes|
                        nodes.iter().any(|node| node["type"] == "clip"))
                {
                    errors.push("WASM 离线语音不能与其他组件音频、媒体或宿主服务混用".into());
                }
            }
        _ => errors.push("WASM 语音资源与运行清单不匹配".into()),
    }
    if files.contains_key(wasm_audio::DEVICE_PATH) {
        errors.push("包内 WASM 语音资源必须使用 assets/speech.hab".into());
    }
    if files.contains_key("runtime/app.wasm") {
        let buttons = read_json("buttons.json").unwrap_or_default();
        if let Err(error) = crate::wasm_input_contract::bindings(component["id"].as_str().unwrap_or_default(), &buttons) {
            errors.push(error);
        }
    }
    if files.keys().any(|name| name.to_ascii_lowercase().ends_with(".wasm") && name != "runtime/app.wasm") {
        errors.push("只允许 runtime/app.wasm".into());
    }
}

/// Render slot map to COMPONENT_DASHBOARD_V1 text payload understood by device.
/// Format: first line = magic, subsequent lines = "key=value" for non-empty values
/// in canonical slot order. Empty slots are omitted.
pub fn render_component_dashboard_payload(dashboard: &HashMap<String, String>) -> String {
    let mut out = String::from("COMPONENT_DASHBOARD_V1\n");
    for (slot, _max_bytes) in COMPONENT_DASHBOARD_V1_SLOTS {
        if let Some(value) = dashboard.get(*slot) {
            if !value.is_empty() {
                out.push_str(slot);
                out.push('=');
                out.push_str(value);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
#[test]
fn credential_vault_requires_exact_declaration_and_independent_capability() {
    use serde_json::json;
    let declaration = json!({"hachiCredentials": HACHI_CREDENTIAL_STORE});
    let req = ComponentSyncRequirements::from_runtime(&declaration);
    req.check_usb(&json!({"widgetCredentialStore": HACHI_CREDENTIAL_STORE})).unwrap();
    assert!(req.check_usb(&json!({"widgetLocalCredentials":"component-credentials-local-v1"})).is_err());
    assert!(req.check_unnegotiated_transport().is_err());
    validate_component_services(&declaration, None).unwrap();
    for value in [json!(null), json!(true), json!("component-network-v1")] {
        assert!(validate_component_services(&json!({"hachiCredentials":value}), None).is_err());
    }
    let canvas = wasm_profile_fixture(&[b"canvas640"], 2);
    assert!(validate_component_services(&declaration, Some(&canvas)).is_err());
    for name in VAULT_IMPORTS {
        let mut module = wasm_profile_fixture(&[b"canvas640", name], 2);
        let index = module.windows(name.len()).position(|s| s == name).unwrap() + name.len() + 1;
        module[index] = 1;
        // () -> () for canvas, the credential import references type 1.
        let argc = if name == b"credential_erase" { 1 } else { 3 };
        let mut types = vec![1, 8 + argc, 2, 0x60, 0, 0, 0x60, argc];
        types.extend(std::iter::repeat_n(0x7f, usize::from(argc)));
        types.extend([1, 0x7f]);
        module.splice(8..14, types);
        validate_component_services(&declaration, Some(&module)).unwrap();
        assert!(validate_component_services(&json!({}), Some(&module)).is_err());
        module[8 + 9 + usize::from(argc)] = 0x7e; // wrong result type
        assert!(wasm_profile(&module).is_none());
    }
}

#[cfg(test)]
#[test]
fn wasm_data_read_requires_its_own_capability() {
    use serde_json::json;
    let module = wasm_profile_fixture(&[b"canvas640", b"data_read"], 2);
    assert!(wasm_profile(&module).is_some());
    assert!(wasm_profile(&wasm_profile_fixture(&[b"canvas640", b"quote_read"], 2)).is_none());
    assert!(validate_component_services(&json!({}), Some(&module)).is_err());
    let declared = json!({"hachiData": HACHI_DATA_PROFILE});
    validate_component_services(&declared, Some(&module)).unwrap();
    assert!(validate_component_services(&declared, Some(&wasm_profile_fixture(&[b"canvas640"], 2))).is_err());
    let requirements = ComponentSyncRequirements::from_runtime(&declared);
    assert!(requirements.check_usb(&json!({"widgetWasmHost": HACHI_HOST_PROFILE})).is_err());
    requirements.check_usb(&json!({"widgetWasmData": HACHI_DATA_PROFILE})).unwrap();
}

#[cfg(test)]
pub(crate) fn wasm_profile_fixture(names: &[&[u8]], pages: u8) -> Vec<u8> {
    let mut imports = vec![names.len() as u8];
    for name in names {
        imports.extend_from_slice(b"\x05hachi");
        imports.push(name.len() as u8);
        imports.extend_from_slice(name);
        imports.extend_from_slice(&[0, 0]);
    }
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    module.extend_from_slice(&[1, 4, 1, 0x60, 0, 0]); // Function type for the imports.
    module.extend_from_slice(&[2, imports.len() as u8]);
    module.extend(imports);
    module.extend_from_slice(&[5, 4, 1, 1, pages, pages]);
    module
}

#[cfg(test)]
mod tests {
    #[test]
    fn usb_hid_requires_physical_navigation_and_matches_device_table() {
        let validate = |event: &str, action: &str| {
            let list = serde_json::json!([{"event":event,"action":action,"label":"翻页","control":"SW1"}]);
            let files = HashMap::from([("buttons.json".into(), list.to_string().into_bytes())]);
            let mut errors = Vec::new();
            validate_component_buttons(&files, &mut errors);
            errors.is_empty()
        };
        let buttons = ["button.sw1.short_press","button.sw2.short_press","button.sw3.short_press"];
        for button in buttons {
            assert!(validate(button, "usb-hid.page-up"));
            assert!(validate(button, "usb-hid.scroll-down"));
            for forbidden in ["usb-hid.enter", "usb-hid.shell", "usb-hid.click", "usb-hid.up "] {
                assert!(!validate(button, forbidden));
            }
        }
        for other in ["screen.region.tap","button.sw1.double_press","knob.rotate_cw","joystick.up"] {
            assert!(!validate(other, "usb-hid.up"));
        }
    }

    #[test]
    fn mirui_imports_require_canvas_and_exact_manifest_and_device_profiles() {
        use serde_json::json;
        use super::{validate_wasm_render_declarations, wasm_render_profiles, HACHI_RENDER_PROFILES};

        let module_with = |names: &[&[u8]]| super::wasm_profile_fixture(names, 2);

        assert!(wasm_render_profiles(&module_with(&[b"text"])).is_none());
        assert!(wasm_render_profiles(&module_with(&[b"text", b"canvas640"])).is_some());
        assert!(wasm_render_profiles(&module_with(&[b"rect"])).is_none());

        for profile in HACHI_RENDER_PROFILES {
            assert!(wasm_render_profiles(&module_with(&[profile.import])).is_none());
            let module = module_with(&[b"canvas640", profile.import]);
            assert!(validate_wasm_render_declarations(&json!({}), Some(&module)).is_err());
            let mut widget = json!({});
            widget[profile.declaration] = json!(profile.version);
            validate_wasm_render_declarations(&widget, Some(&module)).unwrap();
            assert!(validate_wasm_render_declarations(&widget, None).is_err());
            let requirements = ComponentSyncRequirements::from_runtime(&widget);
            assert!(requirements.check_unnegotiated_transport().is_err());
            let mut capabilities = json!({});
            capabilities[profile.capability] = json!("wrong-profile");
            assert!(requirements.check_usb(&capabilities).is_err());
            capabilities[profile.capability] = json!(profile.version);
            assert!(requirements.check_usb(&capabilities).is_err());
            capabilities["widgetWasmRaster"] = json!(super::HACHI_NATIVE_CANVAS);
            requirements.check_usb(&capabilities).unwrap();
        }
    }

    #[test]
    fn accessory_panels_require_individual_device_capability() {
        use serde_json::json;
        for example in [
            include_str!("../../skills/petui/examples/ble-accessory-battery/runtime/widget.json"),
            include_str!("../../skills/petui/examples/ble-room-temperature/runtime/widget.json"),
        ] {
            let mut runtime: serde_json::Value = serde_json::from_str(example).unwrap();
            super::validate_p4_runtime_shell(&runtime).unwrap();
            let req = ComponentSyncRequirements::from_runtime(&runtime);
            assert!(req.check_unnegotiated_transport().is_err());
            assert!(req.check_usb(&json!({"bluetoothKeyboardConfig":true})).is_err());
            req.check_usb(&json!({"widgetBleAccessory":"p4-ble-read-v1"})).unwrap();
            runtime["peer"] = json!("package-selected");
            assert!(super::validate_p4_runtime_shell(&runtime).is_err());
        }
    }

    #[test]
    fn wifi_feed_http_options_are_bounded_and_negotiated() {
        use serde_json::json;
        let mut runtime = json!({"data": {"source": "wifi.feed", "page_var": "page", "http": {
            "accept": "application/geo+json", "revalidate": true, "cache": "last-good"
        }}});
        assert!(crate::app_data_rows::config(&runtime["data"], None).is_ok());
        let requirements = ComponentSyncRequirements::from_runtime(&runtime);
        let mut caps = json!({"widgetWifiFeed": "p4-wifi-feed-v1"});
        assert!(requirements.check_usb(&caps).unwrap_err().contains("widgetWifiFeedHttp"));
        caps["widgetWifiFeedHttp"] = json!("p4-wifi-feed-http-v1");
        assert!(requirements.check_usb(&caps).is_ok());
        for invalid in [json!(null), json!({}), json!({"method": "POST"}),
            json!({"authorization": "key"}), json!({"revalidate": 1}),
            json!({"accept": "text/html"}), json!({"cache": true})] {
            runtime["data"]["http"] = invalid;
            assert!(crate::app_data_rows::config(&runtime["data"], None).is_err());
        }
    }

    #[test]
    fn wifi_feed_mapping_validates_manifest_and_requires_explicit_capability() {
        use serde_json::json;
        let mut runtime = json!({
            "engine": "p4-bounded-runtime-v4",
            "vars": {"page":{"type":"int"}},
            "data": {"source":"wifi.feed","page_var":"page","url":"https://feeds.example.org/today.json"}
        });
        let mut caps = json!({"widgetWifiFeed":"p4-wifi-feed-v1"});
        assert!(ComponentSyncRequirements::from_runtime(&runtime).check_usb(&caps).is_ok());
        runtime["data"]["response_map"] = json!({"rows":"data.items","id":"record.id","label":"name"});
        let validate = |runtime: &serde_json::Value| {
            let files = std::collections::HashMap::from([
                ("runtime/widget.json".to_string(), serde_json::to_vec(runtime).unwrap())
            ]);
            let mut errors = Vec::new();
            super::validate_widget_data(&files, &mut errors);
            errors
        };
        assert!(validate(&runtime).is_empty());
        let requirements = ComponentSyncRequirements::from_runtime(&runtime);
        assert!(requirements.check_usb(&caps).unwrap_err().contains("widgetWifiFeedMap=p4-wifi-feed-map-v1"));
        caps["widgetWifiFeedMap"] = json!("p4-wifi-feed-map-v1");
        assert!(requirements.check_usb(&caps).is_ok());
        runtime["data"]["response_map"]["rows"] = json!("items[0]");
        assert!(!validate(&runtime).is_empty());
    }

    #[test]
    fn wifi_audio_hls_requires_explicit_capability_without_breaking_mp3_packages() {
        use serde_json::json;
        let mp3_runtime = json!({
            "engine": "p4-bounded-runtime-v4",
            "media": {"source": "wifi.audio", "playlist": [
                {"title": "Song", "url": "https://audio.example.org/song.mp3"}
            ]}
        });
        let base_caps = json!({"widgetWifiAudio": "p4-wifi-audio-v1"});
        assert!(ComponentSyncRequirements::from_runtime(&mp3_runtime).check_usb(&base_caps).is_ok());

        for url in [
            "https://live.example.org/radio/64.m3u8?v=1",
            "https://audio.example.org/clip.aac",
        ] {
            let hls_runtime = json!({
                "engine": "p4-bounded-runtime-v4",
                "media": {"source": "wifi.audio", "playlist": [
                    {"title": "Stream", "url": url, "live": true}
                ]}
            });
            let req = ComponentSyncRequirements::from_runtime(&hls_runtime);
            assert!(req.check_usb(&base_caps).unwrap_err().contains("widgetWifiAudioHls=p4-wifi-audio-hls-v1"));
            let mut full_caps = base_caps.clone();
            full_caps["widgetWifiAudioHls"] = json!("p4-wifi-audio-hls-v1");
            assert!(req.check_usb(&full_caps).is_ok());
        }
    }

    #[test]
    fn media_sync_requires_only_declared_live_capabilities() {
        use serde_json::json;
        let legacy = ComponentSyncRequirements::from_runtime(&json!({"media":{"source":"audio.player"}}));
        assert_eq!(legacy.check_usb(&json!({})).unwrap_err(), LEGACY_AUDIO_SYNC_BLOCK);
        assert_eq!(legacy.check_unnegotiated_transport().unwrap_err(), LEGACY_AUDIO_SYNC_BLOCK);

        let bridge = ComponentSyncRequirements::from_runtime(&json!({
            "surface":{"services":"p4-service-bridge-v1","collection_view":{}}
        }));
        let mut capabilities = json!(bridge.usb_capabilities);
        assert!(bridge.check_usb(&capabilities).is_ok());
        capabilities["widgetServiceBridge"] = json!(true);
        capabilities.as_object_mut().unwrap().remove("widgetHostCollection");
        let error = bridge.check_usb(&capabilities).unwrap_err();
        assert!(error.contains("widgetServiceBridge=p4-service-bridge-v1"));
        assert!(error.contains("widgetHostCollection=p4-host-collection-v1"));
        assert!(bridge.check_unnegotiated_transport().unwrap_err().contains("USB"));
        let ordinary = ComponentSyncRequirements::from_runtime(&json!({}));
        assert!(ordinary.check_usb(&json!({})).is_ok());
        assert!(ordinary.check_unnegotiated_transport().is_ok());
    }

    #[test]
    fn scene_guards_respect_first_eight_declared_slots() {
        let suite: serde_json::Value = serde_json::from_str(include_str!("../../skills/petui/contracts/pc-contract-regressions-v1.json")).unwrap();
        for case in suite["sceneGuards"].as_array().unwrap() {
            let runtime = &case["runtime"];
            let names = runtime["vars"].as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>();
            assert_eq!(&names[..3], &["zulu", "alpha", "caption"]);
            assert_eq!(&names[7..], &["eighth", "ninth"]);
            let mut files = std::collections::HashMap::new();
            files.insert("runtime/widget.json".to_string(), serde_json::to_vec(runtime).unwrap());
            let mut errors = Vec::new();
            super::validate_p4_widget_logic(&files, &mut errors);
            assert_eq!(errors.is_empty(), case["expectedOk"] == true, "{}: {:?}", case["name"], errors);
        }
    }
    #[test]
    fn logic_profile_vectors_are_accepted_and_rejections_refused() {
        // Shared p4-logic-v1 vectors: every semantic case must validate, every rejection must not.
        let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/petui/contracts/logic-v1.json");
        let suite:serde_json::Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(suite["profile"],"p4-logic-v1");
        for item in suite["cases"].as_array().unwrap(){
            let mut files=std::collections::HashMap::new();
            files.insert("runtime/widget.json".to_string(),serde_json::to_vec(&item["runtime"]).unwrap());
            let mut errors=Vec::new();super::validate_p4_widget_logic(&files,&mut errors);
            assert!(errors.is_empty(),"{}: {:?}",item["name"],errors);
        }
        for item in suite["rejections"].as_array().unwrap(){
            let mut files=std::collections::HashMap::new();
            files.insert("runtime/widget.json".to_string(),serde_json::to_vec(&item["runtime"]).unwrap());
            let mut errors=Vec::new();super::validate_p4_widget_logic(&files,&mut errors);
            assert!(!errors.is_empty(),"{} must be refused",item["name"]);
        }
    }
    #[test]
    fn quota_profile_vectors_match_shared_contract() {
        let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/petui/contracts/quota-v2.json");
        let suite:serde_json::Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(suite["profile"],"p4-quota-v2");
        for item in suite["vectors"].as_array().unwrap(){
            let runtime=&item["runtime"];
            let mut files=std::collections::HashMap::new();
            files.insert("runtime/widget.json".to_string(),serde_json::to_vec(runtime).unwrap());
            let mut errors=Vec::new();
            super::validate_p4_widget_quota(&files,&mut errors);
            if let Some(vars)=runtime["vars"].as_object(){
                if let Err(e)=super::validate_p4_vars_object_capped(vars,if super::p4_quota_v2(runtime){16}else{super::P4_WIDGET_MAX_VARS}){errors.push(e);}
            }
            assert_eq!(errors.is_empty(),item["ok"]==true,"{}: {:?}",item["name"],errors);
        }
    }
    #[test]
    fn quota_v3_vectors_pass_through_the_complete_package_import() {
        let suite:serde_json::Value=serde_json::from_str(include_str!("../../skills/petui/contracts/quota-v3.json")).unwrap();
        for case in suite["vectors"].as_array().unwrap(){
            let mut owned=valid_files();
            owned.retain(|(name,_)|*name!="runtime/widget.json");
            owned.push(("runtime/widget.json",serde_json::to_vec(&case["runtime"]).unwrap()));
            let files=owned.iter().map(|(n,b)|(*n,b.as_slice())).collect::<Vec<_>>();
            let result=super::validate_clawpkg_bytes(&make_zip(&files)).unwrap();
            assert_eq!(result.ok,case["ok"]==true,"{}: {:?}",case["name"],result.errors);
        }
    }
    #[test]
    fn quota_v3_compact_size_is_negotiated_without_raising_legacy_limits() {
        for (profile,limit) in [("p4-quota-v3",12287usize),("p4-quota-v2",8191)] {
            let mut runtime=serde_json::json!({"engine":"p4-bounded-runtime-v4","quota":profile,"padding":""});
            super::complete_p4_runtime_containers(runtime.as_object_mut().unwrap());
            let base=serde_json::to_vec(&runtime).unwrap().len();
            runtime["padding"]=serde_json::Value::String("x".repeat(limit-base));
            let mut files=std::collections::HashMap::new();
            files.insert("runtime/widget.json".into(),serde_json::to_vec(&runtime).unwrap());
            let mut errors=vec![];super::validate_p4_compact_json_sizes(&files,&mut errors);assert!(errors.is_empty());
            runtime["padding"]=serde_json::Value::String("x".repeat(limit-base+1));
            files.insert("runtime/widget.json".into(),serde_json::to_vec(&runtime).unwrap());
            super::validate_p4_compact_json_sizes(&files,&mut errors);assert_eq!(errors.len(),1);
        }
    }
    #[test]
    fn sfx_profile_vectors_match_shared_contract() {
        // p4-sfx-v1: cue declarations and references validate exactly like the Python mirror.
        let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/petui/contracts/sfx-v1.json");
        let suite:serde_json::Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        assert_eq!(suite["profile"],"p4-sfx-v1");
        assert_eq!(suite["presets"].as_array().unwrap().iter().map(|p|p.as_str().unwrap()).collect::<Vec<_>>(),super::P4_SFX_PRESETS);
        for item in suite["vectors"].as_array().unwrap(){
            let mut files=std::collections::HashMap::new();
            files.insert("runtime/widget.json".to_string(),serde_json::to_vec(&item["runtime"]).unwrap());
            let mut errors=Vec::new();
            super::validate_p4_widget_sfx(&files,&mut errors);
            assert_eq!(errors.is_empty(),item["ok"]==true,"{}: {:?}",item["name"],errors);
        }
    }
    #[test]
    fn authored_touch_package_and_strict_scene_boundary() {
        let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs/fresh-fruit-slice");
        let names=["component.json","buttons.json","negative-screen.json","share.json","runtime/widget.json",
            "assets/apple.png","assets/orange.png","assets/lime.png","assets/melon.png"];
        let mut files: std::collections::HashMap<String,Vec<u8>>=names.iter().map(|n|(n.to_string(),std::fs::read(root.join(n)).unwrap())).collect();
        let refs=files.iter().map(|(n,b)|(n.as_str(),b.as_slice())).collect::<Vec<_>>();
        let good=super::validate_clawpkg_bytes(&make_zip(&refs)).unwrap();
        assert!(good.ok,"{:?}",good.errors);
        let original:serde_json::Value=serde_json::from_slice(&files["runtime/widget.json"]).unwrap();
        for (field,value) in [("duration_sec",serde_json::json!(121)),("sound_volume",serde_json::json!(-1)),("script",serde_json::json!("evil()"))] {
            let mut runtime=original.clone();runtime["scene"][field]=value;
            files.insert("runtime/widget.json".into(),serde_json::to_vec(&runtime).unwrap());
            let refs=files.iter().map(|(n,b)|(n.as_str(),b.as_slice())).collect::<Vec<_>>();
            assert!(!super::validate_clawpkg_bytes(&make_zip(&refs)).unwrap().ok);
        }
    }
    use super::*;
    use std::io::Write;

    fn make_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            for (name, data) in files {
                zw.start_file(*name, zip::write::SimpleFileOptions::default())
                    .unwrap();
                zw.write_all(data).unwrap();
            }
            zw.finish().unwrap();
        }
        buf
    }

    fn valid_files() -> Vec<(&'static str, Vec<u8>)> {
        vec![
            (
                "component.json",
                br#"{"id":"x","name":"X","version":"1.0.0"}"#.to_vec(),
            ),
            (
                "negative-screen.json",
                b"{\"dashboard\":{\"title\":\"X\",\"headline\":\"\xe4\xbd\xa0\xe5\xa5\xbd\"}}"
                    .to_vec(),
            ),
            ("buttons.json", b"[]".to_vec()),
            ("runtime/widget.json", br#"{"schema_version":1}"#.to_vec()),
            ("assets/.keep", b"".to_vec()),
            ("share.json", br#"{"title":"X"}"#.to_vec()),
        ]
    }

    #[test]
    fn validates_complete_clawpkg() {
        let files_owned = valid_files();
        let files: Vec<(&str, &[u8])> = files_owned
            .iter()
            .map(|(n, d)| (*n, d.as_slice()))
            .collect();
        let zip_bytes = make_zip(&files);
        let result = validate_clawpkg_bytes(&zip_bytes).expect("validate should run");
        assert!(result.ok, "expected valid; errors={:?}", result.errors);
        assert_eq!(result.manifest.as_ref().unwrap().id, "x");
        assert_eq!(result.manifest.as_ref().unwrap().kind, None);
    }

    #[test]
    fn runtime_shell_rejects_invalid_references_before_device_install() {
        use serde_json::json;
        let base=json!({"schema_version":1,"engine":"p4-bounded-runtime-v4","states":["play"],"initial_state":"play","dashboard":{},"pages":[{"id":"home"}],"initial_page":"home"});
        assert!(super::validate_p4_runtime_shell(&base).is_ok());
        for rule in [json!({"from":"play","on":"key1","to":"missing"}),json!({"from":"*","on":"key1","page":"missing"}),json!({"from":"play","on":"key1","else":{"to":"missing"}}),json!({"from":"play","event":"key1"})] {
            let mut runtime=base.clone();runtime["transitions"]=json!([rule]);
            assert!(super::validate_p4_runtime_shell(&runtime).is_err(),"{runtime}");
        }
        for rule in [json!({"from":"*","on":"key1","to":"play","page":"home"}),json!({"from":"play","on":"event:done","page":"next"}),json!({"from":"play","on":"key1","to":"","page":""})] {
            let mut runtime=base.clone();runtime["transitions"]=json!([rule]);
            assert!(super::validate_p4_runtime_shell(&runtime).is_ok(),"{runtime}");
        }
    }

    #[test]
    fn runtime_dashboard_rules_match_firmware_parse_value() {
        use serde_json::json;
        let validate = |dashboard: serde_json::Value| {
            let runtime = json!({"schema_version":1,"engine":"p4-bounded-runtime-v4","states":["idle","run"],
                "initial_state":"idle","pages":[{"id":"home"},{"id":"garden"}],"initial_page":"home",
                "vars":{"n":{"type":"int","init":3},"s":{"type":"string","init":"x"}},"transitions":[],"tick":[],
                "dashboard":dashboard});
            let mut files_owned = valid_files();
            files_owned.retain(|(name, _)| *name != "runtime/widget.json");
            files_owned.push(("runtime/widget.json", serde_json::to_vec(&runtime).unwrap()));
            let files: Vec<(&str, &[u8])> = files_owned.iter().map(|(n, d)| (*n, d.as_slice())).collect();
            let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
            result.errors.into_iter().filter(|e| e.contains("runtime/widget.json.dashboard")).collect::<Vec<_>>()
        };
        // Accepted by the device: literal, var/fmt leaves, flat switch, pct_of progress.
        assert!(validate(json!({"title":"T","metricValue":{"var":"n"},"note":{"fmt_mmss":"n"},
            "headline":{"switch_page":{"home":"A","garden":{"var":"n"}}},
            "badge":{"switch_state":{"idle":{"fmt_hms":"n"},"run":"B"}},
            "progress":{"pct_of":"n","of_max":"n","label":"p"}})).is_empty());
        // Extra keys are ignored by the device parser; the PC install gate stays as lenient.
        assert!(validate(json!({"metricValue":{"var":"n","suffix":"个"}})).is_empty());
        // Rejected by the device with "dashboard value rule is unsupported".
        for bad in [
            json!({"headline":{"switch_page":{"home":{"switch_state":{"idle":"A"}}}}}),
            json!({"metricValue":{"text":"x"}}),
            json!({"note":{}}),
            json!({"progress":{"value":0,"label":"p"}}),
            json!({"metricValue":{"var":""}}),
        ] {
            let errors = validate(bad.clone());
            assert!(errors.iter().any(|e| e.contains("dashboard value rule is unsupported")), "{bad} -> {errors:?}");
        }
        assert!(validate(json!({"metricValue":{"var":"missing"}})).iter().any(|e| e.contains("未知变量")));
        assert!(validate(json!({"metricValue":{"fmt_mmss":"s"}})).iter().any(|e| e.contains("需要 int 变量")));
        assert!(validate(json!({"progress":{"pct_of":"s","of_max":"n"}})).iter().any(|e| e.contains("需要已声明的 int 变量")));
        assert!(validate(json!({"note":{"switch_state":{"nope":"A"}}})).iter().any(|e| e.contains("未知 state")));
        assert!(validate(json!({"headline":{"switch_page":{"nope":"A"}}})).iter().any(|e| e.contains("未知 page")));
        assert!(validate(json!({"mood":"x"})).iter().any(|e| e.contains("不是设备支持的槽位")));
    }

    #[test]
    fn app_form_package_import_checks_fields_and_physical_paths_with_or_without_png() {
        use serde_json::json;
        for with_png in [false,true] {
            let (mut runtime,buttons)=crate::component_extension::app_form::fixture();
            let mut files=valid_files();
            if with_png {
                runtime["surface"]["images"]=json!([{"id":"tiny","asset":"assets/tiny.png","frame_width":8,"frame_height":8,"frames":1,"fps":1}]);
                runtime["surface"]["elements"].as_array_mut().unwrap().push(json!({"type":"image","x":250,"y":20,"w":8,"h":8,"color":65535,"image":"tiny"}));
                let image=image::RgbaImage::from_pixel(8,8,image::Rgba([20,40,60,255]));
                let mut bytes=std::io::Cursor::new(Vec::new());
                image::DynamicImage::ImageRgba8(image).write_to(&mut bytes,image::ImageFormat::Png).unwrap();
                files.push(("assets/tiny.png",bytes.into_inner()));
            }
            for (path,bytes) in &mut files {
                *bytes=match *path {
                    "component.json"=>serde_json::to_vec(&json!({"id":"x","name":"Form","version":"1.0.0","kind":"tool","description":"Edit bounded local values"})).unwrap(),
                    "runtime/widget.json"=>serde_json::to_vec(&runtime).unwrap(),
                    "buttons.json"=>serde_json::to_vec(&buttons).unwrap(),
                    _=>continue,
                };
            }
            let refs=files.iter().map(|(path,bytes)|(*path,bytes.as_slice())).collect::<Vec<_>>();
            let report=validate_clawpkg_bytes(&make_zip(&refs)).unwrap();
            assert!(report.ok,"{with_png}: {:?}",report.errors);
            let mut bad_buttons=buttons.clone();bad_buttons.as_array_mut().unwrap().pop();
            *files.iter_mut().find(|(path,_)|*path=="buttons.json").unwrap()=("buttons.json",serde_json::to_vec(&bad_buttons).unwrap());
            let refs=files.iter().map(|(path,bytes)|(*path,bytes.as_slice())).collect::<Vec<_>>();
            assert!(!validate_clawpkg_bytes(&make_zip(&refs)).unwrap().ok);
        }
    }

    #[test]
    fn rejects_parent_traversal_paths() {
        let zip_bytes = make_zip(&[("../escape.txt", b"escape")]);
        let error = validate_clawpkg_bytes(&zip_bytes).unwrap_err();
        assert!(error.contains("不安全路径"), "unexpected error: {error}");
    }

    #[test]
    fn zip_writer_rejects_duplicate_paths() {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file("component.json", options).unwrap();
        assert!(archive.start_file("component.json", options).is_err());
    }

    #[test]
    fn directory_entry_budget_includes_empty_directories_across_levels() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        for i in 1..CLAWPKG_MAX_ENTRIES {
            std::fs::write(root.path().join(format!("{i}.txt")), []).unwrap();
        }
        assert_eq!(collect_clawpkg_directory_files(root.path()).unwrap().len(), CLAWPKG_MAX_ENTRIES-1);
        std::fs::create_dir(nested.join("overflow")).unwrap();
        assert!(collect_clawpkg_directory_files(root.path()).unwrap_err().contains("文件数超过"));
    }

    #[test]
    fn rejects_excessive_entry_count() {
        let names = (0..=CLAWPKG_MAX_ENTRIES)
            .map(|index| format!("assets/{index}.txt"))
            .collect::<Vec<_>>();
        let files = names
            .iter()
            .map(|name| (name.as_str(), b"x".as_slice()))
            .collect::<Vec<_>>();
        let zip_bytes = make_zip(&files);
        let error = validate_clawpkg_bytes(&zip_bytes).unwrap_err();
        assert!(error.contains("文件数超过"), "unexpected error: {error}");
    }

    #[test]
    fn rejects_oversized_expanded_entry() {
        let payload = vec![0u8; CLAWPKG_MAX_ENTRY_BYTES as usize + 1];
        let zip_bytes = make_zip(&[("assets/large.bin", payload.as_slice())]);
        let error = validate_clawpkg_bytes(&zip_bytes).unwrap_err();
        assert!(
            error.contains("单文件大小上限"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn rejects_component_ids_that_cannot_be_removed_cross_runtime() {
        let invalid_ids = vec![
            "Uppercase".to_string(),
            "has.dot".to_string(),
            format!("a{}", "b".repeat(47)),
        ];
        for invalid_id in invalid_ids {
            let mut files_owned = valid_files();
            files_owned.retain(|(name, _)| *name != "component.json");
            files_owned.push((
                "component.json",
                format!(r#"{{"id":"{}","name":"X","version":"1.0.0"}}"#, invalid_id).into_bytes(),
            ));
            let files = files_owned
                .iter()
                .map(|(name, data)| (*name, data.as_slice()))
                .collect::<Vec<_>>();
            let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
            assert!(!result.ok);
            assert!(result
                .errors
                .iter()
                .any(|error| error.contains("1-47 位小写 ASCII 标识")));
        }
    }

    #[test]
    fn validates_optional_component_kind() {
        for kind in ["game", "tool"] {
            let mut files_owned = valid_files();
            files_owned.retain(|(name, _)| *name != "component.json");
            files_owned.push((
                "component.json",
                format!(
                    r#"{{"id":"x","name":"X","version":"1.0.0","kind":"{}"}}"#,
                    kind
                )
                .into_bytes(),
            ));
            let files = files_owned
                .iter()
                .map(|(name, data)| (*name, data.as_slice()))
                .collect::<Vec<_>>();
            let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
            assert!(
                result.ok,
                "expected {kind} to validate: {:?}",
                result.errors
            );
            assert_eq!(result.manifest.unwrap().kind.as_deref(), Some(kind));
        }

        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "component.json");
        files_owned.push((
            "component.json",
            br#"{"id":"x","name":"X","version":"1.0.0","kind":"dashboard"}"#.to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();
        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("game/tool")));
    }

    #[test]
    fn validates_p4_json_size_after_whitespace_compaction() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            format!(
                "{{{}\"schema_version\": 1}}",
                "\n ".repeat(P4_WIDGET_JSON_MAX_BYTES)
            )
            .into_bytes(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(
            result.ok,
            "whitespace should compact away: {:?}",
            result.errors
        );
    }

    #[test]
    fn rejects_widget_content_beyond_p4_compacted_size_bound() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            serde_json::to_vec(&serde_json::json!({
                "schema_version": 1,
                "oversized": "x".repeat(P4_WIDGET_JSON_MAX_BYTES),
            }))
            .unwrap(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("压缩后") && error.contains("4095")));
    }

    #[test]
    fn rejects_nonempty_array_widget_vars_before_staging() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            br#"{
              "schema_version":1,
              "vars":[{"name":"count","type":"int","init":0}]
            }"#
            .to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("vars 必须是以变量名为键的 JSON 对象")));
    }

    #[test]
    fn rejects_unsupported_var_declaration_fields_before_staging() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            br#"{
              "schema_version":1,
              "vars":{"score":{"type":"int","init":0,"min":0}}
            }"#
            .to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result.errors.iter().any(|error| {
            error.contains("runtime/widget.json.vars.score")
                && error.contains("min")
                && error.contains("type")
                && error.contains("init")
        }));
    }

    #[test]
    fn accepts_legacy_empty_array_widget_vars_for_lossless_p4_normalization() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            br#"{"schema_version":1,"vars":[]}"#.to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(
            result.ok,
            "expected compatible legacy vars; {:?}",
            result.errors
        );
    }

    #[test]
    fn rejects_transition_and_tick_rules_beyond_p4_effect_bound() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            br#"{
              "schema_version":1,
              "transitions":[{
                "from":"*",
                "on":"game.restart",
                "set":{"a":0,"b":0,"c":0},
                "inc":{"d":1,"e":1}
              }],
              "tick":[{
                "every_ms":1000,
                "set":{"a":0,"b":0,"c":0,"d":0,"e":0},
                "then":{"set":{"a":0,"b":0,"c":0},"inc":{"d":1,"e":1}}
              }]
            }"#
            .to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("transitions[0]") && error.contains("P4 4")));
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("tick[0]") && error.contains("P4 4")));
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("tick.then[0]") && error.contains("P4 4")));
    }

    #[test]
    fn rejects_missing_component_json() {
        let files: Vec<(&str, &[u8])> = vec![
            ("negative-screen.json", br#"{"dashboard":{}}"#.as_slice()),
            ("buttons.json", b"[]".as_slice()),
            ("runtime/widget.json", br#"{"schema_version":1}"#.as_slice()),
        ];
        let zip_bytes = make_zip(&files);
        let result = validate_clawpkg_bytes(&zip_bytes).unwrap();
        assert!(!result.ok);
        assert!(result.errors.iter().any(|e| e.contains("component.json")));
    }

    #[test]
    fn rejects_missing_runtime_widget_json() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push(("runtime/.keep", b"".to_vec()));
        let files: Vec<(&str, &[u8])> = files_owned
            .iter()
            .map(|(n, d)| (*n, d.as_slice()))
            .collect();
        let zip_bytes = make_zip(&files);
        let result = validate_clawpkg_bytes(&zip_bytes).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|e| e.contains("runtime/widget.json")));
    }

    #[test]
    fn renders_component_dashboard_v1_payload() {
        let mut dashboard = HashMap::new();
        dashboard.insert("title".to_string(), "摸鱼倒计时".to_string());
        dashboard.insert("eyebrow".to_string(), "距离今天下班".to_string());
        dashboard.insert("headline".to_string(), "还有 2 小时 13 分".to_string());
        dashboard.insert("metricLabel".to_string(), "下班时间".to_string());
        dashboard.insert("metricValue".to_string(), "18:00".to_string());
        dashboard.insert("badge".to_string(), "5".to_string());
        dashboard.insert("note".to_string(), "本周已坚持 5 天".to_string());
        dashboard.insert("footer".to_string(), "红钮 切显示".to_string());
        let payload = render_component_dashboard_payload(&dashboard);
        let lines: Vec<&str> = payload.lines().collect();
        assert_eq!(lines[0], "COMPONENT_DASHBOARD_V1");
        assert!(lines.iter().any(|l| *l == "title=摸鱼倒计时"));
        assert!(lines.iter().any(|l| *l == "headline=还有 2 小时 13 分"));
        assert!(lines.iter().any(|l| *l == "footer=红钮 切显示"));
        // metricUnit not present in input - must be omitted from output
        assert!(!lines.iter().any(|l| l.starts_with("metricUnit=")));
    }

    #[test]
    fn payload_omits_empty_slots() {
        let dashboard = HashMap::new();
        let payload = render_component_dashboard_payload(&dashboard);
        assert_eq!(payload, "COMPONENT_DASHBOARD_V1\n");
    }

    #[test]
    fn validate_at_path_handles_directory_drafts() {
        /* Skill-generated drafts arrive as directories (no zip). The validator
        must walk the 6-file contract from disk and produce the same manifest
        preview as the zip path. */
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("meeting-timer");
        std::fs::create_dir_all(dir.join("runtime")).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(
            dir.join("component.json"),
            r#"{"id":"meeting-timer","name":"会议计时","version":"1.0.0"}"#.as_bytes(),
        )
        .unwrap();
        std::fs::write(
            dir.join("negative-screen.json"),
            r#"{"dashboard":{"title":"会议","headline":"还有 12 分"}}"#.as_bytes(),
        )
        .unwrap();
        std::fs::write(dir.join("buttons.json"), b"[]").unwrap();
        std::fs::write(dir.join("share.json"), r#"{"title":"会议计时"}"#.as_bytes()).unwrap();
        std::fs::write(dir.join("runtime/widget.json"), br#"{"schema_version":1}"#).unwrap();
        std::fs::write(dir.join("assets/.keep"), b"").unwrap();

        let result = validate_clawpkg_at_path(&dir).expect("validate should run");
        assert!(result.ok, "expected valid; errors={:?}", result.errors);
        let manifest = result.manifest.expect("manifest should be built");
        assert_eq!(manifest.id, "meeting-timer");
        assert_eq!(manifest.name, "会议计时");
        assert_eq!(
            manifest.dashboard.get("title").map(String::as_str),
            Some("会议")
        );
    }

    #[test]
    fn validate_at_path_loads_png_sprite_assets_from_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("sprite-widget");
        std::fs::create_dir_all(dir.join("runtime")).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(
            dir.join("component.json"),
            br#"{"id":"sprite-widget","name":"Sprite Widget","version":"1.0.0","kind":"game"}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("negative-screen.json"),
            br#"{"dashboard":{"title":"Sprite Widget"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("buttons.json"),
            br#"[{"action":"play.start","control":"SW1","event":"button.sw1.short_press","label":"Start"}]"#,
        )
        .unwrap();
        std::fs::write(dir.join("share.json"), br#"{"title":"Sprite Widget"}"#).unwrap();
        std::fs::write(
            dir.join("runtime/widget.json"),
            br#"{
              "schema_version":1,
              "engine":"p4-bounded-runtime-v4",
              "vars":{},
              "states":["ready","playing"],
              "initial_state":"ready",
              "transitions":[{"from":"ready","on":"play.start","to":"playing"}],
              "tick":[],
              "dashboard":{"title":"Sprite Widget"},
              "scene":{
                "tick_ms":200,
                "active_state":"playing",
                "grid":{"width":4,"height":4},
                "sprites":[{"id":"hero","asset":"assets/hero.png","frame_width":8,"frame_height":8,"frames":2,"fps":8}],
                "entities":[{"id":"hero","x":0,"y":0,"width":1,"height":1,"sprite":"hero"}],
                "rules":[{"on":"play.start","do":[{"op":"run"}]}]
              }
            }"#,
        )
        .unwrap();
        let sprite = image::RgbaImage::from_pixel(16, 8, image::Rgba([255, 128, 32, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(sprite)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        std::fs::write(dir.join("assets/hero.png"), png.into_inner()).unwrap();

        let result = validate_clawpkg_at_path(&dir).expect("validate should run");
        assert!(result.ok, "expected valid; errors={:?}", result.errors);
    }

    #[cfg(unix)]
    #[test]
    fn validate_at_path_rejects_symlinked_directory_assets() {
        use std::os::unix::fs::symlink;

        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("symlink-widget");
        std::fs::create_dir_all(dir.join("runtime")).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/real.png"), b"not important").unwrap();
        symlink(dir.join("assets/real.png"), dir.join("assets/linked.png")).unwrap();

        let error = validate_clawpkg_at_path(&dir).unwrap_err();
        assert!(error.contains("符号链接"), "unexpected error: {error}");
    }

    #[test]
    fn validate_at_path_directory_missing_required_file_errors() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("incomplete");
        std::fs::create_dir_all(dir.join("runtime")).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(
            dir.join("component.json"),
            br#"{"id":"x","name":"X","version":"1.0.0"}"#,
        )
        .unwrap();
        // missing negative-screen.json, buttons.json, share.json

        let result = validate_clawpkg_at_path(&dir).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|e| e.contains("negative-screen.json")));
        assert!(result.errors.iter().any(|e| e.contains("buttons.json")));
        assert!(result.errors.iter().any(|e| e.contains("share.json")));
    }

    #[test]
    fn rejects_slot_over_max_bytes() {
        let big_badge: String = "A".repeat(20); /* badge maxBytes 12 */
        let neg_screen = format!(r#"{{"dashboard":{{"badge":"{}"}}}}"#, big_badge);
        let files: Vec<(&str, &[u8])> = vec![
            (
                "component.json",
                br#"{"id":"x","name":"X","version":"1.0.0"}"#.as_slice(),
            ),
            ("negative-screen.json", neg_screen.as_bytes()),
            ("buttons.json", b"[]".as_slice()),
            ("runtime/widget.json", br#"{"schema_version":1}"#.as_slice()),
            ("assets/.keep", b"".as_slice()),
            ("share.json", br#"{"title":"X"}"#.as_slice()),
        ];
        let zip_bytes = make_zip(&files);
        let result = validate_clawpkg_bytes(&zip_bytes).unwrap();
        assert!(!result.ok);
        assert!(result.errors.iter().any(|e| e.contains("badge")));
    }

    #[test]
    fn accepts_bounded_pixel_game_visual_presets() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "negative-screen.json");
        files_owned.push((
            "negative-screen.json",
            br#"{"dashboard":{"title":"Whack A Mole","visualStyle":"pixel","visualPalette":"candy","visualLayout":"arcade","visualSprite":"mole-center"}}"#.to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(result.ok, "expected valid; errors={:?}", result.errors);
        let dashboard = &result.manifest.unwrap().dashboard;
        assert_eq!(
            dashboard.get("visualStyle").map(String::as_str),
            Some("pixel")
        );
        assert_eq!(
            dashboard.get("visualSprite").map(String::as_str),
            Some("mole-center")
        );
    }

    #[test]
    fn validates_bounded_native_game_shape_and_action_alignment() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "buttons.json" && *name != "runtime/widget.json");
        files_owned.push((
            "buttons.json",
            br#"[
              {"action":"snake.start","control":"\u524d\u65b9\u65cb\u94ae","event":"button.encoder.short_press","label":"\u5f00\u59cb"},
              {"action":"snake.left","control":"\u524d\u65b9\u65cb\u94ae","event":"knob.rotate_ccw","label":"\u5de6\u8f6c"},
              {"action":"snake.right","control":"\u524d\u65b9\u65cb\u94ae","event":"knob.rotate_cw","label":"\u53f3\u8f6c"}
            ]"#
            .to_vec(),
        ));
        files_owned.push((
            "runtime/widget.json",
            br#"{
              "schema_version":1,
              "vars":{"score":{"type":"int","init":0}},
              "states":["ready","playing","result"],
              "initial_state":"ready",
              "transitions":[
                {"from":"ready","on":"snake.start","to":"playing"},
                {"from":"playing","on":"snake.left"},
                {"from":"playing","on":"snake.right"}
              ],
              "game":{
                "type":"snake",
                "tick_ms":220,
                "playing_state":"playing",
                "result_state":"result",
                "score_var":"score",
                "actions":{"start":"snake.start","left":"snake.left","right":"snake.right"}
              },
              "dashboard":{}
            }"#
            .to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();
        let valid = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(valid.ok, "expected valid game; errors={:?}", valid.errors);

        files_owned.retain(|(name, _)| *name != "runtime/widget.json");
        files_owned.push((
            "runtime/widget.json",
            br#"{
              "schema_version":1,
              "vars":{"score":{"type":"int","init":0}},
              "states":["ready","playing","result"],
              "initial_state":"ready",
              "transitions":[
                {"from":"ready","on":"snake.start","to":"playing"},
                {"from":"playing","on":"snake.left"},
                {"from":"playing","on":"snake.right"}
              ],
              "game":{
                "type":"snake",
                "tick_ms":20,
                "playing_state":"playing",
                "result_state":"result",
                "score_var":"score",
                "actions":{"start":"snake.start","left":"snake.left","right":"snake.missing"}
              },
              "dashboard":{}
            }"#
            .to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();
        let invalid = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!invalid.ok);
        assert!(invalid.errors.iter().any(|error| error.contains("tick_ms")));
        assert!(invalid
            .errors
            .iter()
            .any(|error| error.contains("actions.right")));
    }

    #[test]
    fn validates_native_flappy_game_shape() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "buttons.json" && *name != "runtime/widget.json");
        files_owned.push((
            "buttons.json",
            br#"[{"action":"flappy.flap","control":"SW1","event":"button.sw1.short_press","label":"\u62cd\u7fc5"}]"#
                .to_vec(),
        ));
        files_owned.push((
            "runtime/widget.json",
            br#"{
              "schema_version":1,
              "vars":{"score":{"type":"int","init":0}},
              "states":["ready","playing","result"],
              "initial_state":"ready",
              "transitions":[{"from":"*","on":"flappy.flap","to":"playing"}],
              "game":{
                "type":"flappy",
                "tick_ms":100,
                "playing_state":"playing",
                "result_state":"result",
                "score_var":"score",
                "actions":{"flap":"flappy.flap"}
              },
              "dashboard":{}
            }"#
            .to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();
        let valid = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(
            valid.ok,
            "expected valid flappy game; errors={:?}",
            valid.errors
        );
    }

    #[test]
    fn rejects_package_authored_visual_modes() {
        let mut files_owned = valid_files();
        files_owned.retain(|(name, _)| *name != "negative-screen.json");
        files_owned.push((
            "negative-screen.json",
            br#"{"dashboard":{"title":"Tap Challenge","visualStyle":"custom-css"}}"#.to_vec(),
        ));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result.errors.iter().any(|e| e.contains("未知视觉预置")));
    }

    #[test]
    fn rejects_more_than_eight_component_button_bindings() {
        let mut files_owned = valid_files();
        let buttons = (0..9)
            .map(|index| {
                serde_json::json!({
                    "action": format!("game.action_{}", index),
                    "control": "SW1",
                    "event": "button.sw1.short_press",
                    "label": format!("动作{}", index),
                })
            })
            .collect::<Vec<_>>();
        let encoded = serde_json::to_vec(&buttons).unwrap();
        files_owned.retain(|(name, _)| *name != "buttons.json");
        files_owned.push(("buttons.json", encoded));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("最多允许 8")));
    }

    #[test]
    fn rejects_duplicate_or_unknown_component_button_events() {
        let mut files_owned = valid_files();
        let buttons = br#"[
          {"action":"game.start","control":"SW1","event":"button.sw1.short_press","label":"\u5f00\u59cb"},
          {"action":"game.retry","control":"SW1","event":"button.sw1.short_press","label":"\u91cd\u8bd5"},
          {"action":"game.cheat","control":"\u79d8\u5bc6\u952e","event":"button.secret","label":"\u4f5c\u5f0a"}
        ]"#;
        files_owned.retain(|(name, _)| *name != "buttons.json");
        files_owned.push(("buttons.json", buttons.to_vec()));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("与已有绑定冲突")));
        assert!(result.errors.iter().any(|error| error.contains("未知事件")));
    }

    #[test]
    fn accepts_four_direction_joystick_component_events() {
        let mut files_owned = valid_files();
        let buttons = br#"[
          {"action":"game.up","control":"joystick","event":"joystick.up","label":"up"},
          {"action":"game.down","control":"joystick","event":"joystick.down","label":"down"},
          {"action":"game.left","control":"joystick","event":"knob.rotate_ccw","label":"left"},
          {"action":"game.right","control":"joystick","event":"knob.rotate_cw","label":"right"}
        ]"#;
        files_owned.retain(|(name, _)| *name != "buttons.json");
        files_owned.push(("buttons.json", buttons.to_vec()));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(result.ok, "unexpected errors: {:?}", result.errors);
    }

    #[test]
    fn rejects_duplicate_component_button_actions_that_cannot_remap_independently() {
        let mut files_owned = valid_files();
        let buttons = br#"[
          {"action":"game.score","control":"SW1","event":"button.sw1.short_press","label":"left"},
          {"action":"game.score","control":"SW2","event":"button.sw2.short_press","label":"middle"}
        ]"#;
        files_owned.retain(|(name, _)| *name != "buttons.json");
        files_owned.push(("buttons.json", buttons.to_vec()));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("无法独立换键")));
    }

    #[test]
    fn rejects_overlapping_combined_knob_binding() {
        let mut files_owned = valid_files();
        let buttons = br#"[
          {"action":"game.adjust","control":"encoder","event":"knob.rotate_cw / knob.rotate_ccw","label":"adjust"},
          {"action":"game.next","control":"encoder","event":"knob.rotate_cw","label":"next"}
        ]"#;
        files_owned.retain(|(name, _)| *name != "buttons.json");
        files_owned.push(("buttons.json", buttons.to_vec()));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result
            .errors
            .iter()
            .any(|error| error.contains("与已有绑定冲突")));
    }

    #[test]
    fn rejects_crowded_component_button_labels() {
        let mut files_owned = valid_files();
        let buttons = br#"[
          {"action":"game.start","control":"SW1","event":"button.sw1.short_press","label":"\u8fd9\u662f\u4e00\u4e2a\u660e\u663e\u8d85\u8fc7\u5341\u4e2a\u6c49\u5b57\u7684\u6309\u94ae\u63d0\u793a"}
        ]"#;
        files_owned.retain(|(name, _)| *name != "buttons.json");
        files_owned.push(("buttons.json", buttons.to_vec()));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(!result.ok);
        assert!(result.errors.iter().any(|error| error.contains("30 字节")));
    }

    #[test]
    fn validates_generic_scene_without_a_legacy_game_preset() {
        let mut files_owned = valid_files();
        let buttons = br#"[
          {"action":"catch.start","control":"encoder","event":"button.encoder.short_press","label":"start"},
          {"action":"catch.left","control":"encoder","event":"knob.rotate_ccw","label":"left"},
          {"action":"catch.right","control":"encoder","event":"knob.rotate_cw","label":"right"}
        ]"#;
        let widget = br#"{
          "schema_version":1,
          "engine":"p4-bounded-runtime-v3",
          "vars":{"score":{"type":"int","init":0}},
          "states":["ready","playing","result"],
          "initial_state":"ready",
          "transitions":[
            {"from":"*","on":"catch.start","to":"playing"},
            {"from":"playing","on":"catch.left"},
            {"from":"playing","on":"catch.right"}
          ],
          "tick":[],
          "scene":{
            "tick_ms":140,
            "active_state":"playing",
            "result_state":"result",
            "score_var":"score",
            "grid":{"width":12,"height":8},
            "entities":[
              {"id":"player","x":5,"y":7,"width":2,"tone":3,"shape":"paddle"},
              {"id":"star","x":5,"y":0,"tone":2,"vy":1,"bounds":"hide","shape":"star"}
            ],
            "rules":[
              {"on":"catch.start","do":[{"op":"restart"}]},
              {"on":"catch.left","do":[{"op":"move","entity":"player","dx":-1,"dy":0}]},
              {"on":"catch.right","do":[{"op":"move","entity":"player","dx":1,"dy":0}]},
              {"on":"collision","entity":"player","with":"star","do":[
                {"op":"score","add":1},
                {"op":"place","entity":"star","x":[0,11],"y":0}
              ]}
            ]
          },
          "dashboard":{}
        }"#;
        files_owned.retain(|(name, _)| !matches!(*name, "buttons.json" | "runtime/widget.json"));
        files_owned.push(("buttons.json", buttons.to_vec()));
        files_owned.push(("runtime/widget.json", widget.to_vec()));
        let files = files_owned
            .iter()
            .map(|(name, data)| (*name, data.as_slice()))
            .collect::<Vec<_>>();

        let result = validate_clawpkg_bytes(&make_zip(&files)).unwrap();
        assert!(result.ok, "generic scene errors: {:?}", result.errors);
    }
}

#[cfg(test)]
mod dir_probe {
    /// The "first 8 declared variables" rule (scene `var` ops, logic mirror) follows the
    /// package's declaration order, and the bytes sent to the device keep that order too:
    /// serde_json must preserve key order (feature `preserve_order`), never sort keys.
    #[test]
    fn widget_json_object_keys_keep_declaration_order() {
        let raw = r#"{"vars":{"fx":{"type":"int","init":0},"bgm":{"type":"int","init":0},"t0":{"type":"int","init":0},"cur":{"type":"int","init":0}}}"#;
        let value: serde_json::Value = serde_json::from_str(raw).unwrap();
        let keys: Vec<&str> = value["vars"].as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(keys, ["fx", "bgm", "t0", "cur"]);
        assert_eq!(serde_json::to_string(&value).unwrap(), raw);
    }

    /// Developer aid: run the production package validator on a component directory.
    /// `PET_VALIDATE_CLAWPKG_DIR=<dir> cargo test --lib dir_probe -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn validate_component_dir_from_env() {
        let Ok(dir) = std::env::var("PET_VALIDATE_CLAWPKG_DIR") else { return };
        for entry in dir.split(':').filter(|d| !d.is_empty()) {
            let result = super::validate_clawpkg_at_path(std::path::Path::new(entry));
            println!("PET_VALIDATE_RESULT {} {}", entry, serde_json::to_string(&result.map(|r| serde_json::to_value(r).unwrap_or_default())).unwrap_or_default());
        }
    }
}

#[cfg(test)]
#[path = "clawpkg_phase2_tests.rs"]
mod phase2_contract_tests;

#[cfg(test)]
#[path = "clawpkg_safety_tests.rs"]
mod safety_boundary_tests;
