//! Admission for declarative component-private credential slots.
use serde_json::Value;
use std::collections::HashSet;

fn items(value: &Value) -> std::slice::Iter<'_, Value> {
    value
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
}

pub(crate) fn validate(runtime: &Value, wasm: bool) -> Result<(), String> {
    let mut private = HashSet::new();
    let transitions = &runtime["transitions"];
    let ticks = &runtime["tick"];
    let branches = items(transitions)
        .map(|r| &r["else"])
        .chain(items(ticks))
        .chain(items(ticks).map(|r| &r["then"]));
    if branches.clone().any(|r| r.get("credential").is_some()) {
        return Err("credential 只能用于主 transition".into());
    }
    let vars = &runtime["vars"];
    let owned = |name: &str| {
        runtime["host"] == true
            && (runtime.get("ownership").is_none()
                || items(&runtime["ownership"]["host"]).any(|v| v == name))
    };
    let form = &runtime["form"];
    let fields = &form["fields"];
    let reserved = |name: &str| {
        form["focus_var"] == name
            || form["active_var"] == name
            || form["keyboard"]
                .as_object()
                .is_some_and(|k| k.iter().any(|(key, v)| key.ends_with("_var") && v == name))
            || items(fields)
                .any(|f| f["kind"] != "text" && (f["var"] == name || f["draft_var"] == name))
            || items(&runtime["program"]["outputs"]).any(|v| v == name)
            || items(&runtime["surface"]["elements"])
                .any(|n| n["type"] == "longtext" && n["count_var"] == name)
    };
    for rule in items(transitions) {
        let Some(action) = rule.get("credential") else {
            continue;
        };
        if wasm || runtime["hachiCredentials"] != crate::clawpkg::HACHI_CREDENTIAL_STORE {
            return Err("credential 动作需要声明式组件声明 hachiCredentials".into());
        }
        let on = rule["on"].as_str().unwrap_or_default();
        if runtime["host"] == true
            && (runtime.get("ownership").is_none() || on.starts_with("host."))
            || ["local", "instrument", "media"]
                .iter()
                .any(|key| runtime.get(*key).is_some())
            || matches!(
                runtime["scene"]["engine"].as_str(),
                Some("p4-side-scene-v1" | "p4-touch-slice-v1")
            )
            || matches!(on, "tab.next" | "tab.prev")
            || form["actions"]
                .as_object()
                .is_some_and(|actions| actions.values().any(|value| value == on))
            || runtime["program"]["actions"].get(on).is_some()
        {
            return Err("请使用单独的本地 transition 操作凭据".into());
        }
        let op = action["op"].as_str();
        let erase = op == Some("erase");
        let count = if erase { 3 } else { 4 };
        if !matches!(op, Some("read" | "write" | "erase"))
            || !action.as_object().is_some_and(|a| a.len() == count)
            || !action["slot"].as_u64().is_some_and(|s| s < 8)
        {
            return Err("credential 操作、字段或槽号无效".into());
        }
        let result = action["result"]
            .as_str()
            .filter(|k| vars[*k]["type"] == "int" && !owned(k) && !reserved(k))
            .ok_or("credential.result 必须引用本地整数变量")?;
        let mut required = 0;
        if !erase {
            let name = action["var"]
                .as_str()
                .filter(|k| vars[*k]["type"] == "string" && !owned(k) && !reserved(k))
                .ok_or("credential.var 必须引用本地字符串变量")?;
            private.insert(name);
            if op == Some("read") {
                required = if runtime["quota"] == "p4-quota-v3" {
                    127
                } else {
                    63
                };
                for field in items(fields).filter(|f| f["var"] == name || f["draft_var"] == name) {
                    if let Some(max) = field["max_bytes"].as_i64() {
                        required = required.min(max);
                    }
                }
            }
        }
        if let Some(limits) = runtime["limits"].get(result) {
            if !limits.as_array().is_some_and(|a| a.len() == 2)
                || !limits[0].as_i64().is_some_and(|v| v <= -3)
                || !limits[1].as_i64().is_some_and(|v| v >= required)
            {
                return Err("credential.result 的 limits 无法容纳返回值".into());
            }
        }
    }
    if private.is_empty() {
        return Ok(());
    }
    for field in items(fields) {
        if let (Some(a), Some(b)) = (field["var"].as_str(), field["draft_var"].as_str()) {
            if private.contains(a) || private.contains(b) {
                private.extend([a, b]);
            }
        }
    }
    for key in private {
        if vars[key].get("init").is_some_and(|v| v != "")
            || items(&runtime["persist"]["vars"]).any(|v| v == key)
            || items(transitions)
                .chain(branches.clone())
                .any(|r| r["set"].get(key).is_some_and(|v| v != ""))
        {
            return Err("凭据字符串须为空初值，不可写入非空字面值或加入 persist.vars".into());
        }
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn credential_vault_declarative_conformance() {
    let vectors: Value = serde_json::from_str(include_str!(
        "../../skills/petui/contracts/component-vault-v1.json"
    ))
    .unwrap();
    let base = &vectors["runtime"];
    validate(base, false).unwrap();
    for case in vectors["cases"].as_array().unwrap() {
        let mut runtime = base.clone();
        for (path, value) in case["patch"].as_object().unwrap() {
            let (parent, key) = path.rsplit_once('/').unwrap();
            runtime.pointer_mut(parent).unwrap()[key] = value.clone();
        }
        let result = validate(&runtime, runtime.get("hachiWasm").is_some());
        assert_eq!(
            result.is_ok(),
            case["valid"] == true,
            "{} {result:?}",
            case["name"]
        );
    }
}
