//! MIoCo cloud protocol adapted from Xiaomi miloco-miot 2026.8.6 (cloud.py/const.py).
//! Copyright (C) 2025 Xiaomi Corporation. See licenses/Xiaomi-Miloco-LICENSE.md.
//! Native implementation: no Python runtime, localhost server, camera library or credentials bundled.
use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use base64::{engine::general_purpose::STANDARD, Engine};
use rand::{rngs::OsRng, RngCore};
#[path = "miot_public_rsa.rs"]
mod public_rsa;
use serde_json::Value;
use std::time::Duration;

pub const CLIENT_ID: &str = "2882303761520431603";
pub const REDIRECT: &str = "https://mico.api.mijia.tech/login_redirect";
pub const HOST: &str = "https://mico.api.mijia.tech";
const PUBLIC_KEY: &str = "-----BEGIN PUBLIC KEY-----\nMIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAzH220YGgZOlXJ4eSleFb\nBeylq4qHsVNzhPTUTy/caDb4a3GzqH6SX4GiYRilZZZrjjU2ckkr8GM66muaIuJw\nr8ZB9SSY3Hqwo32tPowpyxobTN1brmqGK146X6JcFWK/QiUYVXZlcHZuMgXLlWyn\nzTMVl2fq7wPbzZwOYFxnSRh8YEnXz6edHAqJqLEqZMP00bNFBGP+yc9xmc7ySSyw\nOgW/muVzfD09P2iWhl3x8N+fBBWpuI5HjvyQuiX8CZg3xpEeCV8weaprxMxR0epM\n3l7T6rJuPXR1D7yhHaEQj2+dyrZTeJO8D8SnOgzV5j4bp1dTunlzBXGYVjqDsRhZ\nqQIDAQAB\n-----END PUBLIC KEY-----";

async fn body(mut response: reqwest::Response) -> Result<Vec<u8>, String> {
    if !response.status().is_success() {
        return Err(format!(
            "家居服务返回 HTTP {}，请检查网络或重新授权",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "家居服务响应中断")? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return Err("家居服务响应超出安全上限".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub async fn token(data: Value) -> Result<Value, String> {
    let response = crate::llm_network::client(Duration::from_secs(25))?
        .get(format!("{HOST}/app/v2/mico/oauth/get_token"))
        .query(&[("data", data.to_string())])
        .send()
        .await
        .map_err(|_| "账号授权请求失败，请检查网络后重新授权")?;
    let value: Value =
        serde_json::from_slice(&body(response).await?).map_err(|_| "授权响应格式错误")?;
    if value["code"] != 0
        || value["result"]["access_token"]
            .as_str()
            .unwrap_or("")
            .is_empty()
        || value["result"]["refresh_token"]
            .as_str()
            .unwrap_or("")
            .is_empty()
    {
        return Err("授权未完成或已失效，请重新连接账号".into());
    }
    Ok(value["result"].clone())
}

pub async fn post(access_token: &str, path: &str, data: Value) -> Result<Value, String> {
    post_checked(access_token, path, data, || Ok(())).await
}

pub(crate) async fn post_checked(
    access_token: &str, path: &str, data: Value, before_send: impl FnOnce() -> Result<(), String>,
) -> Result<Value, String> {
    let mut key = [0_u8; 16];
    OsRng.fill_bytes(&mut key);
    let secret = public_rsa::wrap_session_key(PUBLIC_KEY, &key, &mut OsRng)?;
    let encrypted = cbc::Encryptor::<aes::Aes128>::new((&key).into(), (&key).into())
        .encrypt_padded_vec_mut::<Pkcs7>(data.to_string().as_bytes());
    let request = crate::llm_network::client(Duration::from_secs(25))?
        .post(format!("{HOST}{path}"))
        .header("Content-Type", "text/plain")
        .header("User-Agent", "mico/docker")
        .header("X-Client-BizId", "micoapi")
        .header("X-Encrypt-Type", "1")
        .header("X-Client-AppId", CLIENT_ID)
        .header("X-Client-Secret", STANDARD.encode(secret))
        .header("Authorization", format!("Bearer{access_token}"))
        .body(STANDARD.encode(encrypted));
    before_send()?;
    let response = request.send()
        .await
        .map_err(|_| "家居请求未取得结果，请检查设备状态；控制操作不会自动重试")?;
    let bytes = body(response).await?;
    let cipher = STANDARD.decode(bytes).map_err(|_| "家居服务响应校验失败")?;
    let plain = cbc::Decryptor::<aes::Aes128>::new((&key).into(), (&key).into())
        .decrypt_padded_vec_mut::<Pkcs7>(&cipher)
        .map_err(|_| "家居服务响应校验失败")?;
    let result: Value = serde_json::from_slice(&plain).map_err(|_| "家居服务响应格式错误")?;
    if result["code"] != 0 {
        return Err(format!(
            "家居服务拒绝请求（代码 {}）",
            result["code"].as_i64().unwrap_or(-1)
        ));
    }
    result
        .get("result")
        .cloned()
        .ok_or_else(|| "家居服务缺少执行结果".into())
}

pub async fn spec(urn: &str) -> Result<Value, String> {
    if !urn.starts_with("urn:miot-spec-v2:device:") || urn.len() > 512 {
        return Err("设备尚未提供可用的标准能力描述".into());
    }
    let response = crate::llm_network::client(Duration::from_secs(20))?
        .get("https://miot-spec.org/miot-spec-v2/instance")
        .query(&[("type", urn)])
        .send()
        .await
        .map_err(|_| "无法获取设备能力，请稍后刷新")?;
    let result: Value =
        serde_json::from_slice(&body(response).await?).map_err(|_| "设备能力格式错误")?;
    if !result["services"].is_array() {
        return Err("该设备暂未开放标准控制能力".into());
    }
    Ok(result)
}

/// Chinese names for a spec's services/properties/actions/value-lists, keyed like
/// `service:002:property:001` (public MIoT catalog). Best effort: an unreachable
/// catalog leaves the English spec descriptions in place.
pub async fn spec_names_zh(urn: &str) -> std::collections::HashMap<String, String> {
    let mut names = std::collections::HashMap::new();
    if !urn.starts_with("urn:miot-spec-v2:device:") || urn.len() > 512 {
        return names;
    }
    let Ok(client) = crate::llm_network::client(Duration::from_secs(10)) else { return names; };
    let Ok(response) = client
        .get("https://miot-spec.org/instance/v2/multiLanguage")
        .query(&[("urn", urn)])
        .send()
        .await
    else {
        return names;
    };
    let Ok(bytes) = body(response).await else { return names; };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else { return names; };
    for (key, text) in value["data"]["zh_cn"].as_object().into_iter().flatten() {
        if let Some(text) = text.as_str().map(str::trim).filter(|t| !t.is_empty() && t.len() <= 128) {
            names.insert(key.clone(), text.to_string());
        }
    }
    names
}

pub async fn urn_by_model(model: &str) -> Result<String, String> {
    if model.is_empty()
        || model.len() > 160
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err("设备型号无法解析".into());
    }
    // Public MIOT catalog endpoint also used by upstream; not a company intranet interface.
    let response = crate::llm_network::client(Duration::from_secs(20))?
        .get("https://miot-spec.org/internal/urn-by-model-version")
        .query(&[("model", model), ("version", "0")])
        .send()
        .await
        .map_err(|_| "无法查询此型号的设备能力")?;
    let value: Value =
        serde_json::from_slice(&body(response).await?).map_err(|_| "设备型号响应无效")?;
    value["urn"]
        .as_str()
        .filter(|s| s.starts_with("urn:miot-spec-v2:device:"))
        .map(str::to_string)
        .ok_or("此型号暂未开放标准设备能力".into())
}

pub fn auth_url(device_id: &str, state: &str) -> String {
    let mut url = reqwest::Url::parse("https://account.xiaomi.com/oauth2/authorize").unwrap();
    url.query_pairs_mut().extend_pairs(&[
        ("client_id", CLIENT_ID),
        ("redirect_uri", REDIRECT),
        ("response_type", "code"),
        ("device_id", device_id),
        ("state", state),
        ("skip_confirm", "false"),
    ]);
    url.to_string()
}

pub(crate) const OFFLINE_RECEIPT: &str = "米家显示设备离线，请检查设备的电源和网络。";
pub(crate) const TIMEOUT_RECEIPT: &str = "米家等设备回应超时了，还不能确定是否执行。";
pub(crate) const UNSUPPORTED_RECEIPT: &str = "米家报告设备不支持这项操作。";
pub(crate) const DEVICE_STATE_RECEIPT: &str = "米家报告设备在当前状态下不能执行这项操作。";
pub(crate) const INVALID_ARGS_RECEIPT: &str = "设备没有接受这次操作的参数。";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteReceipt {
    Acknowledged,
    Pending,
}

// Only a device's set/action response may acknowledge an asynchronous write.
// The enclosing cloud response, reads and conditions still require code zero.
pub(crate) fn check_write_result(result: &Value) -> Result<WriteReceipt, String> {
    let rows = result.as_array().map_or(std::slice::from_ref(result), Vec::as_slice);
    if rows.is_empty() {
        return Err("设备未返回结果，状态尚未确认".into());
    }
    let mut receipt = WriteReceipt::Acknowledged;
    for row in rows {
        let reason = match row["code"].as_i64() {
            Some(0) => continue,
            Some(1) => {
                receipt = WriteReceipt::Pending;
                continue; // A later failure in the same result must still win.
            }
            Some(-704042011) => OFFLINE_RECEIPT,
            Some(-704053036 | -704083036) => TIMEOUT_RECEIPT,
            Some(-704040005 | -704030023) => UNSUPPORTED_RECEIPT,
            Some(-704053100) => DEVICE_STATE_RECEIPT,
            Some(-704220025 | -704220035 | -704220043) => INVALID_ARGS_RECEIPT,
            code => return Err(format!(
                "设备未完成操作（代码 {}），请在米家确认状态",
                code.unwrap_or(-1)
            )),
        };
        return Err(reason.into());
    }
    Ok(receipt)
}

pub fn check_result(result: &Value) -> Result<(), String> {
    match check_write_result(result)? {
        WriteReceipt::Acknowledged => Ok(()),
        WriteReceipt::Pending => Err("设备尚未返回当前状态，请稍后重试".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn protocol_key_is_public_and_valid() {
        assert!(public_rsa::parse_public_key(PUBLIC_KEY).is_ok());
    }
    #[test]
    fn business_failure_is_not_success() {
        assert!(check_result(&json!([{"code":0}])).is_ok());
        assert_eq!(check_result(&json!({"code":-704042011})).unwrap_err(), OFFLINE_RECEIPT);
        for value in [json!([]), json!({}), json!([{"code":-704042011}])] {
            assert!(check_result(&value).is_err());
        }
    }
    #[test]
    fn async_acknowledgement_is_write_only_and_does_not_hide_failures() {
        assert_eq!(check_write_result(&json!({"code":0})), Ok(WriteReceipt::Acknowledged));
        for value in [json!({"code":1}), json!([{"code":0},{"code":1},{"code":0}])] {
            assert_eq!(check_write_result(&value), Ok(WriteReceipt::Pending));
            assert!(check_result(&value).is_err());
        }
        assert_eq!(check_write_result(&json!([{"code":1},{"code":-704042011}])).unwrap_err(), OFFLINE_RECEIPT);
        for value in [json!([]), json!(null), json!({"code":"1"}), json!({"code":2}), json!([{"code":1},{}])] {
            assert!(check_write_result(&value).is_err());
        }
    }
}
