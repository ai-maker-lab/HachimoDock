//! Warnings for authored device text, using the same official coverage as PetUI and the desktop preview.
use serde::Deserialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Coverage {
    ranges: Vec<[u32; 2]>,
    app_symbols: Vec<u32>,
    fields: Vec<String>,
}

pub(super) const DOCUMENTS: [&str; 4] = ["negative-screen.json", "runtime/widget.json", "buttons.json", "pc/application.json"];

pub(super) fn warnings(files: &HashMap<String, Vec<u8>>) -> Vec<String> {
    let coverage: Coverage = serde_json::from_str(include_str!("../../skills/petui/contracts/device-text-coverage.json"))
        .expect("compiled device font contract");
    let mut warnings = Vec::new();
    for name in DOCUMENTS {
        if let Some(doc) = files.get(name).and_then(|b| serde_json::from_slice(b).ok()) {
            visit(&doc, name, false, &coverage, &mut warnings);
        }
    }
    warnings
}

fn visit(value: &Value, path: &str, text: bool, coverage: &Coverage, warnings: &mut Vec<String>) {
    if warnings.len() >= 20 { return; }
    match value {
        Value::Object(fields) => {
            for (key, child) in fields {
                let visible = key == "texts" || coverage.fields.contains(key);
                visit(child, &format!("{path}.{key}"), visible, coverage, warnings);
            }
        }
        Value::Array(items) => {
            for (i, child) in items.iter().enumerate() {
                visit(child, &format!("{path}[{i}]"), text, coverage, warnings);
            }
        }
        Value::String(s) if text => {
            let mut seen = HashSet::new();
            let missing: Vec<_> = s.chars().filter(|c| {
                let n = *c as u32;
                !matches!(c, '\n' | '\t' | '\r') && !coverage.app_symbols.contains(&n)
                    && !coverage.ranges.iter().any(|[lo, hi]| *lo <= n && n <= *hi)
                    && seen.insert(*c)
            }).take(8).map(|c| format!("{c} (U+{:04X})", c as u32)).collect();
            if !missing.is_empty() {
                warnings.push(format!("{path} 含设备字库缺少的字符：{}", missing.join("、")));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn warns_about_device_text_tables_and_ignores_desktop_descriptions() {
        let files = HashMap::from([("runtime/widget.json".into(),
            r#"{"texts":["1. 确认","⇧TAB"],"description":"①"}"#.as_bytes().to_vec())]);
        let result = warnings(&files);
        assert_eq!(result.len(), 1);
        assert!(result[0].contains("texts[1]") && result[0].contains("U+21E7"));
    }
}
