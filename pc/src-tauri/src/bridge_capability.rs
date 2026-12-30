//! Owner-only local capability bootstrap shared by approval and voice callers.
//! Credentials are never obtained from HTTP, URLs, redirects, or diagnostics.
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct Capability {
    pub base_url: String,

    pub token: String,
    pub epoch: String,
}

pub(crate) mod managed {
    use super::Capability;
    use rand::{rngs::OsRng, RngCore};
    use serde::Serialize;
    use std::sync::{Mutex, OnceLock};

    #[derive(Serialize, Clone)]
    struct Tokens {
        read: String,
        control: String,
        hook: String,
    }

    #[derive(Serialize, Clone)]
    pub(crate) struct Bootstrap {
        epoch: String,
        tokens: Tokens,
    }

    impl Bootstrap {
        pub(crate) fn epoch(&self) -> &str {
            &self.epoch
        }

        pub(crate) fn permits(&self, role: &str, header: &[u8]) -> bool {
            use subtle::ConstantTimeEq;
            let expected = match role {
                "hook" => &self.tokens.hook,
                "read" => &self.tokens.read,
                "control" => &self.tokens.control,
                _ => return false,
            };
            header.strip_prefix(b"Bearer ")
                .is_some_and(|token| bool::from(token.ct_eq(expected.as_bytes())))
        }
    }

    fn active() -> &'static Mutex<Option<(u32, Bootstrap)>> {
        static ACTIVE: OnceLock<Mutex<Option<(u32, Bootstrap)>>> = OnceLock::new();
        ACTIVE.get_or_init(|| Mutex::new(None))
    }

    pub(crate) fn fresh() -> Result<Bootstrap, String> {
        fn secret() -> Result<String, String> {
            let mut bytes = [0u8; 32];
            OsRng.try_fill_bytes(&mut bytes).map_err(|_| "bridge random source unavailable")?;
            Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
        }
        Ok(Bootstrap {
            epoch: secret()?,
            tokens: Tokens { read: secret()?, control: secret()?, hook: secret()? },
        })
    }

    pub(crate) fn set(pid: u32, bootstrap: Bootstrap) -> Result<(), String> {
        *active().lock().map_err(|_| "bridge capability state unavailable")? = Some((pid, bootstrap));
        Ok(())
    }

    pub(crate) fn clear() {
        if let Ok(mut current) = active().lock() {
            current.take();
        }
    }

    pub(crate) fn load(role: &str, instance: crate::bridge_runtime::Instance) -> Option<Capability> {
        let current = active().lock().ok()?;
        let (pid, bootstrap) = current.as_ref()?;
        if instance.pid != *pid { return None; }
        let port = instance.ports.for_role(role)?;
        let token = match role {
            "read" => &bootstrap.tokens.read,
            "control" => &bootstrap.tokens.control,
            "hook" => &bootstrap.tokens.hook,
            _ => return None,
        };
        Some(Capability {
            base_url: format!("http://127.0.0.1:{port}"),
            token: token.clone(),
            epoch: bootstrap.epoch.clone(),
        })
    }
}

pub(crate) fn load(role: &str) -> Result<Capability, String> {
    #[cfg(not(windows))]
    if let Some(child) = crate::bridge_runtime::current() {
        if crate::bridge_http::is_native(child) {
            let ready = crate::bridge_runtime::ready().filter(|c| *c == child)
                .ok_or("bridge not ready")?;
            return managed::load(role, ready).ok_or_else(|| "bridge not ready".to_string());
        }
    }
    #[cfg(windows)]
    let endpoint = {
        // Never route a request to the previous installation while our new
        // child is starting. Both listeners were verified before publication.
        let child = crate::bridge_runtime::ready().ok_or("bridge not ready")?;
        if let Some(capability) = managed::load(role, child) {
            return Ok(capability);
        }
        // The PowerShell launcher uses a protected descriptor instead of stdin.
        child.ports.for_role(role).ok_or("invalid bridge role")?
    };
    let name = if role == "hook" { "hook.json" } else { "client.json" };
    let file = std::env::var_os("HACHIMODOCK_BRIDGE_CAPABILITY_DIR")
        .map(|p| PathBuf::from(p).join(name))
        .or_else(|| {
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|h| PathBuf::from(h).join(".claw-pet").join("bridge-runtime").join(name))
        })
        .ok_or("bridge capability unavailable")?;
    let dir = file.parent().ok_or("bridge capability unavailable")?;
    let dm = std::fs::symlink_metadata(dir).map_err(|_| "bridge unpaired")?;
    if !dm.is_dir() || dm.file_type().is_symlink() {
        return Err("unsafe bridge capability directory".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        if dm.uid() != unsafe { libc::geteuid() } || dm.mode() & 0o077 != 0 {
            return Err("unsafe bridge capability permissions".into());
        }
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        if dm.file_attributes() & 0x400 != 0 {
            return Err("unsafe bridge reparse directory".into());
        }
        crate::dsh_windows_acl::verify_file(&file)?;
        // Open the reparse entry itself rather than following it, and prohibit
        // sharing writes/deletes while the protected descriptor is being read.
        options.custom_flags(0x00200000).share_mode(1);
    }
    #[cfg(not(any(unix, windows)))]
    {
        return Err("bridge capability ACL verification unavailable on this platform".into());
    }
    #[cfg(any(unix, windows))]
    {
        let mut f = options.open(&file).map_err(|_| "bridge unpaired")?;
        let m = f.metadata().map_err(|_| "bridge unpaired")?;
        if !m.is_file() || m.len() > 4096 {
            return Err("unsafe bridge capability file".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
                return Err("unsafe bridge capability file".into());
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err("unsafe bridge reparse file".into());
            }
            crate::dsh_windows_acl::verify_file(&file)?;
        }
        let mut raw = String::new();
        f.by_ref()
            .take(4097)
            .read_to_string(&mut raw)
            .map_err(|_| "bridge unpaired")?;
        let v: Value = serde_json::from_str(&raw).map_err(|_| "invalid bridge capability")?;
        let port_key = if matches!(role, "control" | "hook") { "hookPort" } else if role == "read" { "busPort" } else { return Err("invalid bridge role".into()); };
        let port = v[port_key].as_u64().filter(|p| *p > 0 && *p <= 65535).ok_or("bridge endpoint unavailable")?;
        #[cfg(windows)]
        if port != u64::from(endpoint) { return Err("bridge descriptor is stale".into()); }
        if v["version"] != 1 { return Err("invalid bridge descriptor".into()); }
        let epoch = v["epoch"].as_str().ok_or("invalid bridge epoch")?;
        let token = v["tokens"][role]
            .as_str()
            .ok_or("invalid bridge capability role")?;
        if ![epoch, token]
            .iter()
            .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("invalid bridge capability".into());
        }
        Ok(Capability {
            base_url: format!("http://127.0.0.1:{port}"),
            token: token.into(),
            epoch: epoch.into(),
        })
    }
}

pub(crate) fn load_hook() -> Result<Capability, String> {
    load("hook")
}

// Renderer accepts only these local routes; it never receives a credential or
// chooses an origin. Do not add authentication to generic http_request_text.
fn operation(route: &str, body: &Option<Value>) -> Result<(&'static str, reqwest::Url), String> {
    if route.len() > 4096 || !route.starts_with('/') || route.starts_with("//") {
        return Err("invalid bridge operation".into());
    }
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{route}")).map_err(|_| "invalid bridge route")?;
    if url.fragment().is_some() || url.host_str() != Some("127.0.0.1") { return Err("invalid bridge route".into()); }
    match url.path() {
        "/agent/status" | "/agent/sessions" | "/agent/session-events" if body.is_none() => {
            if url.query_pairs().any(|(k,v)| if k == "waitMs" {
                url.path() != "/agent/session-events" || !v.parse::<u16>().is_ok_and(|ms| ms <= 2000)
            } else { !["agentId","limit","cursor","streamId"].contains(&k.as_ref()) || v.len() > 1024 }) {
                return Err("invalid bridge query".into());
            }
            Ok(("read", url))
        }
        "/mock-button-inject" if url.query().is_none() && body.as_ref().is_some_and(|v| v.is_object() && v.to_string().len() <= 65536) => Ok(("control", url)),
        _ => Err("invalid bridge operation".into()),
    }
}

// One bridge process owns one read endpoint. Keep only the current pool and
// never put an authorization header, capability descriptor or token in it.
struct ReadPool {
    epoch: String,
    origin: String,
    client: Arc<reqwest::Client>,
}

static READ_POOL: Mutex<Option<ReadPool>> = Mutex::new(None);

fn client_for(
    pool: &Mutex<Option<ReadPool>>,
    role: &str,
    cap: &Capability,
) -> Result<Arc<reqwest::Client>, String> {
    let build = |max_idle| {
        reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .pool_max_idle_per_host(max_idle)
            .pool_idle_timeout(Duration::from_secs(4))
            .build()
            .map(Arc::new)
            .map_err(|_| "bridge unavailable".to_owned())
    };
    match role {
        "control" => return build(0),
        "read" => {}
        _ => return Err("invalid bridge role".into()),
    }
    let mut active = pool.lock().map_err(|_| "bridge unavailable")?;
    if let Some(entry) = active.as_ref() {
        if entry.epoch == cap.epoch && entry.origin == cap.base_url {
            return Ok(Arc::clone(&entry.client));
        }
    }
    let client = build(4)?;
    *active = Some(ReadPool {
        epoch: cap.epoch.clone(),
        origin: cap.base_url.clone(),
        client: Arc::clone(&client),
    });
    Ok(client)
}

fn prepare_request(
    pool: &Mutex<Option<ReadPool>>,
    role: &str,
    path: reqwest::Url,
    body: Option<Value>,
    load_capability: impl FnOnce(&str) -> Result<Capability, String>,
) -> Result<reqwest::RequestBuilder, String> {
    // Even a cache hit must check ownership/ACLs and receive the latest token.
    let cap = load_capability(role)?;
    let mut url = reqwest::Url::parse(&cap.base_url).map_err(|_| "invalid bridge endpoint")?;
    let port = url.port_or_known_default().ok_or("invalid bridge endpoint")?;
    if port == 0 || cap.base_url != format!("http://127.0.0.1:{port}") {
        return Err("invalid bridge endpoint".into());
    }
    url.set_path(path.path());
    url.set_query(path.query());
    let client = client_for(pool, role, &cap)?;
    let request = match (role, body) {
        ("read", None) => client.get(url).timeout(Duration::from_secs(3)),
        ("control", Some(body)) => client.post(url).json(&body).timeout(Duration::from_secs(150)),
        _ => return Err("invalid bridge operation".into()),
    };
    Ok(request.bearer_auth(&cap.token))
}

pub(crate) async fn request(route: String, body: Option<Value>) -> Result<Value, String> {
    let (role, path) = operation(&route, &body)?;
    if let Some(reply) = crate::bridge_http::request(role, &path, body.as_ref()).await {
        return reply;
    }
    // ACL validation may invoke the bundled Windows helper. Neither it nor
    // constructing the pool blocks the UI executor. No lock spans network I/O.
    let req = tokio::task::spawn_blocking(move || {
        prepare_request(&READ_POOL, role, path, body, load)
    }).await.map_err(|_| "bridge unavailable")??;
    send(req).await
}

// Desktop-only control, deliberately absent from both the renderer operation
// list and the native TCP proxy. Never discover a standalone bridge by port.
pub(super) async fn set_follow_membership(
    instance: crate::bridge_runtime::Instance,
    body: &Value,
) -> Result<Value, String> {
    use crate::{bridge_http, bridge_runtime};
    let path = reqwest::Url::parse("http://127.0.0.1/follow-membership")
        .map_err(|_| "invalid bridge route")?;
    if let Some(reply) = bridge_http::request_for(instance, "control", &path, Some(body)).await {
        return reply;
    }
    // The script fallback owns its loopback listeners. Recheck the descriptor
    // against the retained, published child on both sides of any ACL checks.
    let body = body.clone();
    let req = tokio::task::spawn_blocking(move || {
        prepare_request(&READ_POOL, "control", path, Some(body), |role| {
            if bridge_runtime::ready() != Some(instance) || bridge_http::is_native(instance) {
                return Err("bridge changed".into());
            }
            let cap = load(role)?;
            if cap.base_url != format!("http://127.0.0.1:{}", instance.ports.hook)
                || !instance.owns_listeners()
            {
                return Err("bridge descriptor is stale".into());
            }
            Ok(cap)
        })
    }).await.map_err(|_| "bridge unavailable")??;
    if bridge_http::exiting() || bridge_runtime::ready() != Some(instance) || bridge_http::is_native(instance) {
        return Err("bridge changed".into());
    }
    send(req.timeout(Duration::from_secs(3))).await
}

async fn send(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let mut response = req.send().await.map_err(|_| "bridge request failed; not resent")?;
    if !response.status().is_success() { return Err(format!("bridge rejected request (HTTP {})", response.status().as_u16())); }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "bridge response unavailable")? {
        if bytes.len() + chunk.len() > 1024 * 1024 { return Err("bridge response too large".into()); }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| "invalid bridge response".into())
}

#[cfg(test)]
mod pool_tests;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits_renderer_to_fixed_operations() {
        for route in ["http://example.test/agent/status", "//example.test/agent/status", "/agent/inject", "/agent/status#fragment", "/agent/status?token=secret", "/mock-button-inject?url=x"] {
            assert!(operation(route, &None).is_err());
        }
        assert!(operation("/agent/sessions?agentId=codex&limit=20", &None).is_ok());
        assert!(operation("/agent/session-events?agentId=codex&cursor=7&waitMs=2000", &None).is_ok());
        assert!(operation("/agent/session-events?waitMs=2001", &None).is_err());
        assert!(operation("/agent/status?waitMs=100", &None).is_err());
        assert!(operation("/mock-button-inject", &Some(serde_json::json!({"text":"test"}))).is_ok());
        assert!(operation("/follow-membership", &Some(serde_json::json!({"enabledAgents":["codex"],"selectedAgentId":"codex"}))).is_err());
        assert!(operation("/agent/status", &Some(serde_json::json!({}))).is_err());
        assert!(operation("/mock-button-inject", &Some(Value::String("x".repeat(65537)))).is_err());
    }
}

pub(crate) fn blocking_client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(timeout).build().map_err(|_| "bridge unavailable".into())
}
