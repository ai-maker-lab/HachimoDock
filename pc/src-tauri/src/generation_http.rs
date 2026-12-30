//! Bounded desktop generation text responses. Does not retry or log payloads.
use crate::generation_diagnostics::Record;

pub const IMAGE_EDIT_TOTAL_TIMEOUT_MS: u64 = 600_000;
pub const MAX_RESPONSE_BYTES: usize = 64 * 1024 * 1024;

pub fn request_timeout_ms(supplied: Option<u64>, stage: Option<&str>, method: &str) -> u64 {
    if stage == Some("image_edit") && method.eq_ignore_ascii_case("POST") {
        supplied.unwrap_or(120_000).clamp(1, IMAGE_EDIT_TOTAL_TIMEOUT_MS)
    } else {
        supplied.unwrap_or(120_000).max(1)
    }
}

pub fn bounded_body_size(current: usize, additional: usize) -> Option<usize> {
    current.checked_add(additional).filter(|size| *size <= MAX_RESPONSE_BYTES)
}

fn limit_error(diagnostic: &mut Record) -> String {
    diagnostic.outcome = "invalid_output".into();
    "云服务响应内容超过64 MiB安全上限，结果未接收；请求可能已执行，不会自动重发".into()
}

pub async fn read_text_bounded(mut response: reqwest::Response, diagnostic: &mut Record) -> Result<String, String> {
    if response.content_length().is_some_and(|size| size > MAX_RESPONSE_BYTES as u64) {
        return Err(limit_error(diagnostic));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| diagnostic.transport_error(&error))? {
        if bounded_body_size(bytes.len(), chunk.len()).is_none() { return Err(limit_error(diagnostic)); }
        bytes.extend_from_slice(&chunk);
    }
    // Reuse reqwest's exact charset/BOM handling after the network body has
    // been bounded. This response only wraps local bytes; it makes no request.
    let mut buffered = tauri::http::Response::new(bytes);
    *buffered.headers_mut() = response.headers().clone();
    let text = reqwest::Response::from(buffered).text().await
        .map_err(|error| diagnostic.transport_error(&error))?;
    if text.len() > MAX_RESPONSE_BYTES { return Err(limit_error(diagnostic)); }
    Ok(text)
}

/// Bound both image and video GETs. Only image callers request the short idle
/// timeout. Videos retain the request client's total deadline.
pub async fn read_download_bytes(
    mut response: reqwest::Response,
    diagnostic: &mut Record,
    requested_limit: Option<u64>,
) -> Result<Vec<u8>, String> {
    let limit = requested_limit.unwrap_or(MAX_RESPONSE_BYTES as u64)
        .clamp(1, MAX_RESPONSE_BYTES as u64) as usize;
    if let Some(meta) = &mut diagnostic.download { meta.limit_bytes = Some(limit as u64); }
    let too_large = |diagnostic: &mut Record| {
        if let Some(meta) = &mut diagnostic.download { meta.over_limit = true; }
        diagnostic.outcome = "invalid_output".into();
        format!("素材超过下载字节上限（{limit} 字节），请使用较小的素材。")
    };
    if response.content_length().is_some_and(|size| size > limit as u64) {
        return Err(too_large(diagnostic));
    }
    let mut bytes = Vec::new();
    loop {
        let read = response.chunk();
        let chunk = if requested_limit.is_some() {
            tokio::time::timeout(std::time::Duration::from_secs(10), read).await
                .map_err(|_| {
                    diagnostic.outcome = "timeout".into();
                    "图片下载连续 10 秒无数据，已保留结果链接。".to_owned()
                })?
        } else {
            read.await
        }.map_err(|error| diagnostic.transport_error(&error))?;
        let Some(chunk) = chunk else { break };
        if let Some(meta) = &mut diagnostic.download {
            meta.received_bytes = bytes.len().saturating_add(chunk.len()) as u64;
        }
        if chunk.len() > limit - bytes.len() { return Err(too_large(diagnostic)); }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn image_has_a_finite_total_budget_without_changing_other_stage_defaults() {
        assert_eq!(request_timeout_ms(None,Some("image_edit"),"POST"),120_000);
        assert_eq!(request_timeout_ms(Some(900_000),Some("image_edit"),"POST"),600_000);
        assert_eq!(request_timeout_ms(Some(75),Some("image_edit"),"POST"),75);
        assert_eq!(request_timeout_ms(Some(0),Some("image_edit"),"POST"),1);
        assert_eq!(request_timeout_ms(None,Some("thinking"),"POST"),120_000);
        assert_eq!(request_timeout_ms(None,Some("image_edit"),"GET"),120_000);
        assert_eq!(request_timeout_ms(Some(900_000),Some("video_poll"),"GET"),900_000);
    }
    #[tokio::test]
    async fn download_log_keeps_size_and_type_but_discards_header_and_body_content() {
        for limit in [3, 64] {
            let response: reqwest::Response = tauri::http::Response::builder()
                .header("content-type", "text/html; charset=private-value")
                .body(b"private-body".to_vec()).unwrap().into();
            let mut diagnostic = Record::new("download", 100);
            diagnostic.headers(&response);
            let result = read_download_bytes(response, &mut diagnostic, Some(limit)).await;
            assert_eq!(result.is_err(), limit == 3);
            let meta = diagnostic.download.as_ref().unwrap();
            assert_eq!(meta.media, "html");
            assert_eq!(meta.limit_bytes, Some(limit));
            assert_eq!(meta.over_limit, limit == 3);
            if result.is_ok() { assert_eq!(meta.received_bytes, 12); }
            assert!(!serde_json::to_string(&diagnostic).unwrap().contains("private"));
        }
    }
    #[test]
    fn response_size_is_checked_without_overflow_or_large_allocations() {
        assert_eq!(bounded_body_size(0,MAX_RESPONSE_BYTES),Some(MAX_RESPONSE_BYTES));
        assert_eq!(bounded_body_size(MAX_RESPONSE_BYTES,1),None);
        assert_eq!(bounded_body_size(usize::MAX,1),None);
    }
}
