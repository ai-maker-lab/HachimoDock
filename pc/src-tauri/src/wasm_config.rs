//! Generic bounded PC-detail configuration schema & storage for WASM components.
//! Device-first autonomy stays primary: wasmConfig is an optional convenience layer
//! mapping declared fields (text / select / multi_select / toggle) onto the component's
//! existing `component-vault-v1` slots (0..7, <= 512 UTF-8 bytes each).
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) const ENGINE: &str = "p4-wasm-config-v1";
pub(crate) const PATH: &str = "pc/wasm-config.json";
pub(crate) const MAX_SLOTS: usize = 8;
pub(crate) const MAX_SLOT_BYTES: usize = 512;

fn short_text(v: Option<&Value>, max_bytes: usize) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| {
        !s.trim().is_empty()
            && s.len() <= max_bytes
            && !s.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    })
}

pub(crate) fn validate_package(
    files: &std::collections::HashMap<String, Vec<u8>>,
    widget: &Value,
    has_wasm: bool,
) -> Result<(), String> {
    if widget.get("wasmTouch").is_some() {
        return Err("wasmTouch 请放在 component.json，不要写入 runtime/widget.json（设备固件会拒收未知顶层字段）".into());
    }
    if widget.get("wasmConfig").is_some() {
        return Err("wasmConfig 请放在 pc/wasm-config.json，不要写入 runtime/widget.json（设备固件会拒收未知顶层字段）".into());
    }
    let Some(bytes) = files.get(PATH) else {
        return Ok(());
    };
    let cfg: Value = serde_json::from_slice(bytes)
        .map_err(|e| format!("{PATH} JSON 解析失败: {e}"))?;
    validate_schema(&cfg, widget, has_wasm)
}

pub(crate) fn validate_schema(cfg: &Value, widget: &Value, has_wasm: bool) -> Result<(), String> {
    if !has_wasm {
        return Err("pc/wasm-config.json 仅适用于 WASM 组件".into());
    }
    if widget["hachiCredentials"] != crate::clawpkg::HACHI_CREDENTIAL_STORE {
        return Err("pc/wasm-config.json 需要同时在 runtime/widget.json 声明 hachiCredentials=\"component-vault-v1\"".into());
    }
    let obj = cfg
        .as_object()
        .ok_or("wasmConfig 必须是 JSON 对象")?;
    if obj.get("engine").and_then(Value::as_str) != Some(ENGINE) {
        return Err("wasmConfig.engine 必须为 p4-wasm-config-v1".into());
    }
    if obj.contains_key("title") && !short_text(obj.get("title"), 80) {
        return Err("wasmConfig.title 须为不超过 80 字节的非空文本".into());
    }
    if obj.contains_key("note") && !short_text(obj.get("note"), 300) {
        return Err("wasmConfig.note 须为不超过 300 字节的非空文本".into());
    }
    let fields = obj
        .get("fields")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty() && a.len() <= MAX_SLOTS)
        .ok_or("wasmConfig.fields 须包含 1–8 个配置项")?;

    let mut seen_ids = HashSet::new();
    let mut seen_slots = HashSet::new();
    for (idx, field) in fields.iter().enumerate() {
        let f = field
            .as_object()
            .ok_or_else(|| format!("wasmConfig.fields[{idx}] 必须是对象"))?;
        let id = f
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| {
                !s.is_empty()
                    && s.len() <= 32
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
            })
            .ok_or_else(|| format!("wasmConfig.fields[{idx}].id 格式无效"))?;
        if !seen_ids.insert(id) {
            return Err(format!("wasmConfig.fields 存在重复 id: {id}"));
        }
        let slot = f
            .get("slot")
            .and_then(Value::as_u64)
            .filter(|s| (*s as usize) < MAX_SLOTS)
            .ok_or_else(|| format!("wasmConfig.fields[{idx}].slot 须为 0–7 的整数"))?;
        if !seen_slots.insert(slot) {
            return Err(format!("wasmConfig.fields 存在重复 slot: {slot}"));
        }
        if !short_text(f.get("label"), 80) {
            return Err(format!("wasmConfig.fields[{idx}].label 须为不超过 80 字节的非空文本"));
        }
        let kind = f
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("wasmConfig.fields[{idx}] 缺少 type"))?;
        match kind {
            "text" => {
                if let Some(max) = f.get("maxBytes") {
                    if !max.as_u64().is_some_and(|n| (1..=MAX_SLOT_BYTES as u64).contains(&n)) {
                        return Err(format!("wasmConfig.fields[{idx}].maxBytes 须在 1–{MAX_SLOT_BYTES} 之间"));
                    }
                }
                if f.contains_key("placeholder") && !short_text(f.get("placeholder"), 160) {
                    return Err(format!("wasmConfig.fields[{idx}].placeholder 越界"));
                }
            }
            "select" | "multi_select" => {
                let opts = f
                    .get("options")
                    .and_then(Value::as_array)
                    .filter(|a| !a.is_empty() && a.len() <= 64)
                    .ok_or_else(|| format!("wasmConfig.fields[{idx}].options 须包含 1–64 个选项"))?;
                let mut seen_vals = HashSet::new();
                for (oi, opt) in opts.iter().enumerate() {
                    let o = opt
                        .as_object()
                        .ok_or_else(|| format!("wasmConfig.fields[{idx}].options[{oi}] 必须是对象"))?;
                    let val = o
                        .get("value")
                        .and_then(Value::as_str)
                        .filter(|s| {
                            !s.is_empty()
                                && s.len() <= 64
                                && !s.contains(',')
                                && !s.chars().any(char::is_control)
                        })
                        .ok_or_else(|| format!("wasmConfig.fields[{idx}].options[{oi}].value 无效"))?;
                    if !seen_vals.insert(val) {
                        return Err(format!("wasmConfig.fields[{idx}] 存在重复选项值: {val}"));
                    }
                    if !short_text(o.get("label"), 80) {
                        return Err(format!("wasmConfig.fields[{idx}].options[{oi}].label 无效"));
                    }
                }
                if kind == "multi_select" {
                    let min_s = f.get("minSelect").and_then(Value::as_u64).unwrap_or(0);
                    let max_s = f
                        .get("maxSelect")
                        .and_then(Value::as_u64)
                        .unwrap_or(opts.len() as u64);
                    if min_s > max_s || max_s as usize > opts.len() {
                        return Err(format!("wasmConfig.fields[{idx}] minSelect/maxSelect 范围无效"));
                    }
                }
            }
            "toggle" => {}
            _ => {
                return Err(format!(
                    "wasmConfig.fields[{idx}].type 不受支持: {kind}（支持 text / select / multi_select / toggle）"
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_slot_map(slots: &BTreeMap<String, String>) -> Result<Vec<(u8, String)>, String> {
    if slots.len() > MAX_SLOTS {
        return Err("配置槽位数量超出上限".into());
    }
    let mut parsed = Vec::with_capacity(slots.len());
    for (k, v) in slots {
        let slot: u8 = k
            .parse()
            .ok()
            .filter(|n: &u8| (*n as usize) < MAX_SLOTS)
            .ok_or_else(|| format!("无效配置槽位: {k}"))?;
        if v.len() > MAX_SLOT_BYTES {
            return Err(format!("槽位 {slot} 内容超过 {MAX_SLOT_BYTES} 字节上限"));
        }
        if v.bytes().any(|b| b == 0) {
            return Err(format!("槽位 {slot} 不允许包含空字节"));
        }
        parsed.push((slot, v.clone()));
    }
    Ok(parsed)
}

fn config_file_path(home: &Path, widget_id: &str) -> Result<PathBuf, String> {
    if !crate::component_extension::valid_id(widget_id) {
        return Err("组件 ID 无效".into());
    }
    Ok(home
        .join(".claw-pet")
        .join("components")
        .join("config")
        .join(format!("{widget_id}.json")))
}

// Keep the original slot map readable. After a layout-aware save, don't load
// a different version's slots if a component has reassigned their meanings.
fn scoped_path(path: PathBuf, layout: Option<&str>, writing: bool) -> Result<PathBuf, String> {
    use sha2::{Digest, Sha256};
    let Some(layout) = layout else { return Ok(path) };
    let dir = path.with_extension("layouts");
    if !writing && !dir.try_exists().map_err(|e| format!("检查本机组件配置失败：{e}"))? {
        return Ok(path);
    }
    Ok(dir.join(format!("{:x}.json", Sha256::digest(layout.as_bytes()))))
}

pub(crate) fn load_local(home: &Path, widget_id: &str, layout: Option<&str>) -> Result<BTreeMap<String, String>, String> {
    let path = scoped_path(config_file_path(home, widget_id)?, layout, false)?;
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(format!("读取本机组件配置失败：{error}")),
    };
    let slots = serde_json::from_slice(&bytes).map_err(|_| "本机组件配置损坏，请先备份并恢复配置文件")?;
    validate_slot_map(&slots)?;
    Ok(slots)
}

pub(crate) fn save_local(
    home: &Path,
    widget_id: &str,
    slots: &BTreeMap<String, String>,
    layout: Option<&str>,
) -> Result<(), String> {
    validate_slot_map(slots)?;
    let path = scoped_path(config_file_path(home, widget_id)?, layout, true)?;
    // Empty strings explicitly clear a device value. Missing keys leave it intact.
    crate::component_app::atomic(&path, slots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offline_configuration_roundtrips_and_reports_damaged_files() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let id = "test-config";
        assert!(load_local(home, id, None).unwrap().is_empty());
        let slots = BTreeMap::from([("1".into(), "本机".into()), ("0".into(), String::new())]);
        save_local(home, id, &slots, None).unwrap();
        assert_eq!(load_local(home, id, None).unwrap(), slots);
        assert_eq!(load_local(home, id, Some("original")).unwrap(), slots);
        save_local(home, id, &slots, Some("original")).unwrap();
        assert_eq!(load_local(home, id, Some("original")).unwrap(), slots);
        assert!(load_local(home, id, Some("reassigned")).unwrap().is_empty());
        let path = config_file_path(home, id).unwrap();
        fs::write(&path, b"{").unwrap();
        assert!(load_local(home, id, None).is_err());
        assert_eq!(fs::read(path).unwrap(), b"{");
    }

    #[test]
    fn validates_generic_wasm_config_and_rejects_bad_slots() {
        let mut files = std::collections::HashMap::new();
        let mut w = json!({
            "hachiCredentials": "component-vault-v1"
        });
        let mut cfg = json!({
            "engine": "p4-wasm-config-v1",
            "title": "信箱个性化设置",
            "fields": [
                {"id": "nickname", "slot": 0, "type": "text", "label": "我的昵称", "maxBytes": 30},
                {"id": "phrases", "slot": 1, "type": "multi_select", "label": "问候语", "minSelect": 1, "maxSelect": 2,
                 "options": [{"value": "0", "label": "想你了"}, {"value": "1", "label": "戳一下"}]},
                {"id": "quiet", "slot": 2, "type": "toggle", "label": "勿扰"}
            ]
        });
        files.insert(PATH.to_string(), serde_json::to_vec(&cfg).unwrap());
        assert!(validate_package(&files, &w, true).is_ok());
        assert!(validate_package(&files, &w, false).is_err());

        w["hachiCredentials"] = Value::Null;
        assert!(validate_package(&files, &w, true).is_err());

        w["hachiCredentials"] = json!("component-vault-v1");
        cfg["fields"][1]["slot"] = json!(0);
        files.insert(PATH.to_string(), serde_json::to_vec(&cfg).unwrap());
        assert!(validate_package(&files, &w, true).is_err());

        files.clear();
        w["wasmConfig"] = json!({"engine": "p4-wasm-config-v1", "fields": []});
        assert!(validate_package(&files, &w, true).is_err());
    }
}
