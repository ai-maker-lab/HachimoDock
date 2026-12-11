use crate::miot_protocol as miot;
use serde_json::Value;

// Speak only facts from native receipts. Never forward device IDs, cloud error
// bodies, action arguments or account records to the speaker.
pub(super) fn home_fact(result: &Value) -> String {
    let rows = result["results"].as_array().map(Vec::as_slice).unwrap_or_default();
    let last = rows.last();
    let error = last.and_then(|r| r["error"].as_str()).or_else(|| result["error"].as_str());
    let speaker = last.is_some_and(|r| r["speaker"] == true);
    let reason = match error {
        Some(miot::OFFLINE_RECEIPT) if speaker => "米家显示音箱离线了，可以看看音箱的电源和网络。",
        Some(miot::OFFLINE_RECEIPT) => miot::OFFLINE_RECEIPT,
        Some(miot::TIMEOUT_RECEIPT) => miot::TIMEOUT_RECEIPT,
        Some(miot::UNSUPPORTED_RECEIPT) => miot::UNSUPPORTED_RECEIPT,
        Some(miot::DEVICE_STATE_RECEIPT) => miot::DEVICE_STATE_RECEIPT,
        Some(miot::INVALID_ARGS_RECEIPT) => miot::INVALID_ARGS_RECEIPT,
        Some("设备当前状态不满足条件，已停止后续步骤") => "设备现在的状态还不满足这一步的条件。",
        Some(e) if e.starts_with("设备未完成操作（代码 ") => "米家返回了错误，这一步没完成，具体原因还不清楚。",
        _ => "我还没拿到这一步的确认，可以在米家看看设备现在的状态。",
    };
    // Accepted is distinct from verified. Do not say earlier steps all succeeded.
    if rows.len() > 1 { format!("任务到了第 {} 步。{reason}", rows.len()) }
    else { reason.to_owned() }
}

pub(super) fn search_fact(error: &str) -> &'static str {
    if error.starts_with("当前模型接口无法联网检索") {
        "我用的这个模型接口无法联网检索。可以在模型配置里选一个能搜索的服务。"
    } else if error.starts_with("请在模型配置填写 DeepSeek 搜索的 API Key") {
        "DeepSeek 搜索还没配好，需要先在模型配置里填好它的密钥。"
    } else if error.starts_with("联网检索已关闭") {
        "联网检索还没打开，可以在模型配置里开启。"
    } else if error.contains("HTTP 401") || error.contains("HTTP 403") {
        "检索服务没有允许这次查询，我还没查到可以核实的信息。"
    } else if error.contains("超时") {
        "这次查询等了太久，还没拿到可以核实的结果。"
    } else { "这次没查到可以核实的最新信息。" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn facts_preserve_offline_timeout_partial_and_unknown_results() {
        let offline = home_fact(&json!({"status":"stopped","results":[{"result":{"status":"accepted"}},
            {"speaker":true,"error":miot::OFFLINE_RECEIPT}]}));
        assert!(offline.contains("第 2 步") && offline.contains("音箱离线"));
        assert!(!offline.contains("完成了"));
        assert_eq!(home_fact(&json!({"results":[{"error":miot::TIMEOUT_RECEIPT}]})), miot::TIMEOUT_RECEIPT);
        let unknown = home_fact(&json!({"status":"unconfirmed","error":"private raw payload"}));
        assert!(unknown.contains("确认") && !unknown.contains("private") && !unknown.contains("离线"));
    }

}
