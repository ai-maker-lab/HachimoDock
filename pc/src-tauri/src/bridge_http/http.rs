//! Only the native process listens on TCP. The adapter is never given a
//! listener or an arbitrary forwarding destination.
use super::pipe::{Exchange, Reply};
use base64::{engine::general_purpose::STANDARD, Engine};
use futures_util::stream;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Full, Limited, StreamBody};
use hyper::{
    body::{Bytes, Frame, Incoming},
    header::{HeaderName, HeaderValue},
    server::conn::http1,
    service::service_fn,
    Request, Response,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::{json, Value};
use std::{collections::HashMap, convert::Infallible, io, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore, time::timeout};

type Body = UnsyncBoxBody<Bytes, io::Error>;
type Result<T> = std::result::Result<T, u16>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Service {
    Hook,
    Bus,
}

fn reply(status: u16, value: Value) -> Response<Body> {
    let bytes = if status == 204 {
        Vec::new()
    } else {
        value.to_string().into_bytes()
    };
    Response::builder()
        .status(status)
        .header("content-type", "application/json; charset=utf-8")
        .body(
            Full::new(Bytes::from(bytes))
                .map_err(|never| match never {})
                .boxed_unsync(),
        )
        .unwrap()
}

fn failure(status: u16) -> Response<Body> {
    let code = match status {
        401 => "CAPABILITY_REQUIRED",
        403 => "UNTRUSTED_ORIGIN",
        413 => "BODY_TOO_LARGE",
        429 => "TOO_MANY_REQUESTS",
        404 => "NOT_FOUND",
        400 => "INVALID_REQUEST",
        408 => "TIMEOUT",
        _ => "BRIDGE_UNAVAILABLE",
    };
    reply(status, json!({"ok":false,"code":code}))
}

fn trusted_origin(origin: &str) -> bool {
    matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) || (matches!(origin, "http://localhost:4173" | "http://127.0.0.1:4173")
        && std::env::var_os("PET_MANAGER_ALLOW_DEV_ORIGIN").as_deref()
            == Some(std::ffi::OsStr::new("1")))
}

fn cors(response: &mut Response<Body>, origin: &HeaderValue) {
    let out = response.headers_mut();
    out.insert("access-control-allow-origin", origin.clone());
    for (key, value) in [
        ("vary", "Origin"),
        ("access-control-allow-methods", "GET, POST, OPTIONS"),
        (
            "access-control-allow-headers",
            "content-type, accept, x-requested-with",
        ),
        ("access-control-expose-headers", "content-type"),
        ("access-control-max-age", "600"),
    ] {
        out.insert(key, HeaderValue::from_static(value));
    }
}

fn headers<B>(
    service: Service,
    port: u16,
    req: &Request<B>,
) -> Result<HashMap<&'static str, String>> {
    let uri = req.uri();
    if uri.scheme().is_some()
        || uri.authority().is_some()
        || !uri.path().starts_with('/')
        || uri.path().starts_with("//")
        || uri.path().contains('\\')
        || uri.path_and_query().is_none_or(|v| v.as_str().len() > 8192)
    {
        return Err(403);
    }
    let mut out = HashMap::new();
    for name in [
        "host",
        "authorization",
        "origin",
        "sec-fetch-site",
        "sec-fetch-mode",
        "content-type",
        "accept",
    ] {
        let mut fields = req.headers().get_all(name).iter();
        if let Some(first) = fields.next() {
            if fields.next().is_some() {
                return Err(403);
            }
            out.insert(name, first.to_str().map_err(|_| 403u16)?.to_owned());
        }
    }
    let host = out.get("host").ok_or(403u16)?;
    if !["127.0.0.1", "localhost", "[::1]"].iter().any(|name| {
        host.eq_ignore_ascii_case(&format!("{name}:{port}"))
            || (port == 80 && host.eq_ignore_ascii_case(name))
    }) {
        return Err(403);
    }
    let origin = out.get("origin");
    if origin.is_some_and(|o| service != Service::Bus || !trusted_origin(o))
        || (origin.is_none() && out.get("sec-fetch-site").is_some_and(|v| v != "none"))
        || out.get("sec-fetch-mode").is_some_and(|v| v == "navigate")
    {
        return Err(403);
    }
    Ok(out)
}

fn revision_query(query: Option<&str>) -> (Option<u64>, bool) {
    let mut after = None;
    let mut keys = None;
    for part in query.unwrap_or_default().split('&') {
        if let Some((name, value)) = part.split_once('=') {
            match name {
                "keys" if keys.is_none() => keys = Some(value == "1"),
                "after" if after.is_none() => after = Some(value),
                _ => (),
            }
        }
    }
    let after = after.and_then(|raw| raw.parse::<u64>().ok().filter(|n| n.to_string() == raw));
    (after, keys.unwrap_or(false))
}

async fn dispatch(
    service: Service,
    port: u16,
    ex: Arc<Exchange>,
    req: Request<Incoming>,
    headers: HashMap<&'static str, String>,
) -> Result<Response<Body>> {
    if !ex.active() {
        return Err(503);
    }
    let url = req
        .uri()
        .path_and_query()
        .ok_or(400u16)?
        .as_str()
        .to_owned();
    let method = req.method().as_str();
    let path = req.uri().path();
    if method == "OPTIONS" && service == Service::Bus {
        return Ok(reply(204, Value::Null));
    }
    let hook_health = service == Service::Hook && url == "/state";
    if method == "GET" && (hook_health || service == Service::Bus && path == "/agent/health") {
        // Exercise the adapter too. A bound socket is not enough to claim
        // that the other end of the pipe is responsive. Never send a token
        // on a public health request.
        let service = if hook_health { "hook" } else { "bus" };
        let data = ex
            .json_reply(
                json!({"type":"request","method":"GET","service":service,
            "url":url,"headers":{"host":format!("127.0.0.1:{port}")}}),
                4096,
                Duration::from_millis(450),
            )
            .await
            .map_err(|_| 503u16)?;
        let mut r = reply(200, data);
        if hook_health {
            r.headers_mut()
                .insert("x-clawd-server", HeaderValue::from_static("clawd-on-desk"));
        }
        return Ok(r);
    }
    let auth = headers
        .get("authorization")
        .map(String::as_bytes)
        .unwrap_or_default();
    let allowed = match service {
        Service::Hook if matches!(url.as_str(), "/state" | "/permission") => {
            ex.auth.permits("hook", auth)
        }
        Service::Bus if method == "GET" => {
            ex.auth.permits("read", auth) || ex.auth.permits("control", auth)
        }
        _ => ex.auth.permits("control", auth),
    };
    if !allowed {
        return Err(401);
    }
    match (service, method, path) {
        (Service::Bus, "GET", "/agent/state-revision") => {
            let (after, keys) = revision_query(req.uri().query());
            return Ok(reply(200, ex.revisions.http_window(after, keys).await?));
        }
        (Service::Bus, "GET", "/agent/status" | "/agent/sessions" | "/agent/session-events")
        | (Service::Bus, "POST", "/agent/inject" | "/agent/cancel") => (),
        (Service::Hook, "POST", "/state" | "/permission" | "/mock-button-inject")
            if url == path =>
        {
            ()
        }
        _ => return Err(404),
    }
    let method = method.to_owned();
    let limit = if service == Service::Hook && path == "/permission" {
        512 * 1024
    } else {
        64 * 1024
    };
    let data = timeout(
        Duration::from_secs(10),
        Limited::new(req.into_body(), limit).collect(),
    )
    .await
    .map_err(|_| 408u16)?
    .map_err(|_| 413u16)?
    .to_bytes();
    let name = if service == Service::Hook {
        "hook"
    } else {
        "bus"
    };
    let mut pending = ex
        .dispatch(json!({"type":"request","service":name,"method":method,
        "url":url,"headers":headers,"body":STANDARD.encode(data)}))
        .ok_or(503u16)?;
    let first = timeout(Duration::from_secs(150), pending.replies.recv())
        .await
        .map_err(|_| 504u16)?;
    let Some(Reply::Head(status, fields)) = first else {
        return Err(502);
    };
    if !(200..=599).contains(&status) {
        return Err(502);
    }
    let mut builder = Response::builder().status(status);
    for (key, value) in fields {
        let name = HeaderName::try_from(key).map_err(|_| 502u16)?;
        if matches!(
            name.as_str(),
            "content-type" | "cache-control" | "x-accel-buffering" | "x-clawd-server"
        ) {
            builder = builder.header(name, value.as_str().ok_or(502u16)?);
        }
    }
    // Hyper controls response framing. In particular do not trust a Content-Length
    // from one adapter for bytes from another stream sharing the pipe.
    let frames = stream::try_unfold(pending, |mut pending| async move {
        match timeout(Duration::from_secs(150), pending.replies.recv()).await {
            Ok(Some(Reply::Data(data, _budget))) => Ok(Some((Frame::data(data), pending))),
            Ok(Some(Reply::End)) => Ok(None),
            _ => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "adapter response interrupted",
            )),
        }
    });
    builder
        .body(StreamBody::new(frames).boxed_unsync())
        .map_err(|_| 502)
}

async fn serve(
    service: Service,
    port: u16,
    ex: Arc<Exchange>,
    req: Request<Incoming>,
) -> std::result::Result<Response<Body>, Infallible> {
    let checked = match headers(service, port, &req) {
        Ok(h) => h,
        Err(status) => return Ok(failure(status)),
    };
    let origin = req.headers().get("origin").cloned();
    let mut response = dispatch(service, port, ex, req, checked)
        .await
        .unwrap_or_else(failure);
    if let Some(origin) = origin {
        cors(&mut response, &origin)
    }
    Ok(response)
}

pub(super) async fn listen(
    service: Service,
    socket: std::net::TcpListener,
    ex: Arc<Exchange>,
) -> io::Result<()> {
    let port = socket.local_addr()?.port();
    let listener = TcpListener::from_std(socket)?;
    let slots = Arc::new(Semaphore::new(64));
    let mut errors = 0u8;
    loop {
        let (client, peer) = match listener.accept().await {
            Ok(accepted) => {
                errors = 0;
                accepted
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                ) =>
            {
                continue
            }
            Err(e) => {
                errors += 1;
                if errors >= 8 {
                    return Err(e);
                }
                tokio::time::sleep(Duration::from_millis(25 << errors.min(5))).await;
                continue;
            }
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let _ = client.set_nodelay(true);
        let owner = ex.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let _ = http1::Builder::new()
                .timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(8))
                .max_headers(64)
                .max_buf_size(32768)
                .serve_connection(
                    TokioIo::new(client),
                    service_fn(move |req| serve(service, port, owner.clone(), req)),
                )
                .await;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_boundary_checks_port_origin_fetch_metadata_and_duplicates() {
        let base = || Request::get("/agent/status").header("host", "127.0.0.1:23333");
        let check = |r| headers(Service::Bus, 23333, &r).is_ok();
        assert!(check(base().body(()).unwrap()));
        assert!(!check(
            base().header("host", "localhost:23333").body(()).unwrap()
        ));
        assert!(!check(
            base()
                .header("authorization", "a")
                .header("authorization", "b")
                .body(())
                .unwrap()
        ));
        assert!(!check(
            base()
                .header("origin", "https://example.invalid")
                .body(())
                .unwrap()
        ));
        assert!(!check(
            base()
                .header("sec-fetch-site", "cross-site")
                .body(())
                .unwrap()
        ));
        assert!(!check(
            base()
                .uri("http://localhost:23333/agent/status")
                .body(())
                .unwrap()
        ));
        assert!(!check(base().uri("//elsewhere").body(()).unwrap()));
        let app = base()
            .header("origin", "tauri://localhost")
            .body(())
            .unwrap();
        assert!(check(app.clone()));
        assert!(headers(Service::Hook, 23333, &app).is_err());
        assert!(headers(Service::Bus, 23334, &app).is_err());
    }

    #[test]
    fn compatible_revision_query_rejects_noncanonical_cursors() {
        assert_eq!(revision_query(Some("after=0&keys=1")), (Some(0), true));
        assert_eq!(revision_query(Some("after=01&keys=1")), (None, true));
        assert_eq!(revision_query(Some("keys=0&after=55")), (Some(55), false));
    }
}
