//! Rust callers use the same request/response envelopes and JS role checks,
//! without taking a loop through the TCP stack. Renderer operations are
//! allowlisted separately from the desktop's private monitor update.
use super::pipe::{Exchange, Reply};
use crate::bridge_capability::Capability;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};

impl Exchange {
    pub(super) async fn json_reply(
        self: &Arc<Self>,
        frame: Value,
        limit: usize,
        deadline: Duration,
    ) -> Result<Value, String> {
        tokio::time::timeout(deadline, async {
            let mut pending = self.dispatch(frame).ok_or("bridge unavailable")?;
            match pending.replies.recv().await {
                Some(Reply::Head(200..=299, _)) => (),
                Some(Reply::Head(status, _)) => {
                    return Err(format!("bridge rejected request (HTTP {status})"))
                }
                _ => return Err("bridge request failed; not resent".into()),
            }
            let mut bytes = Vec::new();
            loop {
                match pending.replies.recv().await {
                    Some(Reply::Data(chunk, _)) if bytes.len() + chunk.len() <= limit => {
                        bytes.extend_from_slice(&chunk)
                    }
                    Some(Reply::Data(..)) => return Err("bridge response too large".into()),
                    Some(Reply::End) => break,
                    _ => return Err("bridge response unavailable".into()),
                }
            }
            serde_json::from_slice(&bytes).map_err(|_| "invalid bridge response".into())
        })
        .await
        .map_err(|_| "bridge request timed out; not resent".to_string())?
    }

    pub(super) async fn local(
        self: &Arc<Self>,
        role: &str,
        cap: &Capability,
        port: u16,
        path: &reqwest::Url,
        body: Option<&Value>,
    ) -> Result<Value, String> {
        let (method, service, timeout, data) = match (role, body) {
            ("read", None) => ("GET", "bus", 3, String::new()),
            ("control", Some(v)) => ("POST", "hook", 150, STANDARD.encode(v.to_string())),
            _ => return Err("invalid bridge operation".into()),
        };
        let authorization = format!("Bearer {}", cap.token);
        let host = format!("127.0.0.1:{port}");
        if self.auth.epoch() != cap.epoch
            || cap.base_url != format!("http://{host}")
            || !self.auth.permits(role, authorization.as_bytes())
        {
            return Err("bridge changed; not resent".into());
        }
        let mut route = path.path().to_owned();
        if let Some(query) = path.query() {
            route.push('?');
            route.push_str(query);
        }
        self.json_reply(
            json!({"type":"request","service":service,"method":method,"url":route,
            "headers":{"host":host,"authorization":authorization,"content-type":"application/json"},
            "body":data}),
            1024 * 1024,
            Duration::from_secs(timeout),
        )
        .await
    }
}

pub(crate) async fn request(
    role: &str,
    path: &reqwest::Url,
    body: Option<&Value>,
) -> Option<Result<Value, String>> {
    let instance = crate::bridge_runtime::current()?;
    request_for(instance, role, path, body).await
}

pub(crate) async fn request_for(
    instance: crate::bridge_runtime::Instance,
    role: &str,
    path: &reqwest::Url,
    body: Option<&Value>,
) -> Option<Result<Value, String>> {
    let ex = super::lookup(instance)?;
    // Once a managed instance was selected, any change fails this call. Never
    // fall through to a second transport after a failed write.
    let endpoint = instance.ports.for_role(role);
    let cap = crate::bridge_capability::managed::load(role, instance);
    match (endpoint, cap) {
        (Some(port), Some(cap)) if Some(instance) == crate::bridge_runtime::ready() => {
            Some(ex.local(role, &cap, port, path, body).await)
        }
        _ => Some(Err("bridge not ready".into())),
    }
}
