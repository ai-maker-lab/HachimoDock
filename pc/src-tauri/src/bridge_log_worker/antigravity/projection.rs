//! Only preview text and facts needed by antigravity-transcript.js cross IPC.
//! Correlate calls by opaque IDs, including parallel tool outputs.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn preview(s: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in s.chars() {
        if (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}' {
            space = !out.is_empty();
            continue;
        }
        if space {
            if out.len() == limit {
                break;
            }
            out.push(' ');
            space = false;
        }
        if out.len() + c.len_utf8() > limit {
            break;
        }
        out.push(c);
    }
    out
}
fn masked(v: &Value) -> Value {
    if v.is_null() {
        return Value::Null;
    }
    Value::String(format!("{:x}", Sha256::digest(v.to_string().as_bytes())))
}
fn tool(name: &Value) -> Value {
    match name.as_str() {
        Some(
            "ask_question"
            | "run_command"
            | "view_file"
            | "write_to_file"
            | "write_file"
            | "edit_file"
            | "replace_file_content"
            | "multi_replace_file_content"
            | "grep_search",
        ) => name.clone(),
        Some("") => Value::Null,
        _ => masked(name),
    }
}
fn feedback(args: &Value) -> bool {
    let meta = &args["ArtifactMetadata"];
    if let Some(raw) = meta.as_str() {
        serde_json::from_str::<Value>(raw).is_ok_and(|v| v["RequestFeedback"] == true)
    } else {
        meta["RequestFeedback"] == true
    }
}
fn either<'a>(a: &'a Value, b: &'a Value) -> &'a Value {
    if a.is_null() {
        b
    } else {
        a
    }
}
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}
pub(super) fn project(line: &[u8]) -> Option<Value> {
    let row: Value = serde_json::from_slice(line).ok()?;
    if row["status"] == "ERROR" || row["type"] == "ERROR_MESSAGE" {
        return Some(json!({"type":"ERROR_MESSAGE"}));
    }
    let content = row["content"].as_str().unwrap_or_default();
    let status = match row["status"].as_str() {
        Some("DONE" | "RUNNING" | "FAILED" | "CANCELED") => row["status"].clone(),
        _ if truthy(&row["status"]) => json!("OTHER"),
        _ => Value::Null,
    };
    match row["type"].as_str()? {
        "USER_INPUT" => {
            let request = content
                .split_once("<USER_REQUEST>")
                .and_then(|(_, body)| body.split_once("</USER_REQUEST>"))
                .map_or(content, |(text, _)| text);
            Some(json!({"type":"USER_INPUT","content":preview(request,84)}))
        }
        "PLANNER_RESPONSE" => {
            let mut output = json!({"type":"PLANNER_RESPONSE","status":status});
            if let Some(calls) = row["tool_calls"].as_array().filter(|a| !a.is_empty()) {
                let calls = calls
                    .iter()
                    .map(|call| {
                        json!({
                            "id":masked(either(&call["id"],&call["tool_call_id"])),
                            "name":tool(&call["name"]),
                            "feedback":feedback(&call["args"])
                        })
                    })
                    .collect();
                output["tool_calls"] = Value::Array(calls);
            } else {
                output["content"] = json!(preview(content, 383));
                output["thinking"] = json!(row["thinking"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty()));
            }
            Some(output)
        }
        "GENERIC" => {
            let result = &row["tool_result"];
            Some(json!({"type":"GENERIC","status":status,
                "tool_call_id":masked(either(&row["tool_call_id"],&result["tool_call_id"])),
                "tool_name":tool(either(&row["tool_name"],&result["name"]))}))
        }
        _ => None,
    }
}
