//! Select a route before sending a request, including a non-replayable POST.
//! Only the fixed community origin may recover from a stopped local proxy.
mod platform;
use super::super::ORIGIN;
use hyper_util::client::proxy::matcher::Matcher;
use reqwest::blocking::Client;
use std::{
    hash::{BuildHasher, RandomState},
    io,
    net::{SocketAddr, TcpStream},
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

// Keep the exact configuration selected for a pool, including credentials.
// Never re-read proxy settings during client construction or format them.
#[derive(Clone)]
struct ManagedProxy {
    key: u64,
    proxy: reqwest::Proxy,
}
impl PartialEq for ManagedProxy {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}
impl Eq for ManagedProxy {}
impl std::fmt::Debug for ManagedProxy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ManagedProxy")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Route {
    System,
    Managed(ManagedProxy),
    Invalid,
    Local(SocketAddr),
    Stopped(SocketAddr),
}

struct Pool {
    route: Route,
    created: Instant,
    client: Client,
}

static POOL: Mutex<Option<Pool>> = Mutex::new(None);

fn configured(matcher: &Matcher, explicit: bool) -> Route {
    let Some(proxy) = matcher.intercept(&ORIGIN.parse().expect("fixed community URI")) else {
        return Route::System;
    };
    // Numeric loopback only. Never resolve or probe a hostname or a LAN address.
    if !explicit
        && proxy.uri().scheme_str() == Some("http")
        && proxy.basic_auth().is_none()
        && proxy.raw_auth().is_none()
    {
        if let Some(addr) = proxy
            .uri()
            .authority()
            .and_then(|a| a.as_str().parse::<SocketAddr>().ok())
        {
            if addr.ip().is_loopback() && addr.port() != 0 {
                return Route::Local(addr);
            }
        }
    }
    // Partition pools on proxy changes without logging addresses or credentials.
    static KEY: LazyLock<RandomState> = LazyLock::new(RandomState::new);
    let key = KEY.hash_one((proxy.uri(), proxy.basic_auth(), proxy.raw_auth()));
    let Ok(mut bound) = reqwest::Proxy::https(proxy.uri().to_string()) else {
        return Route::Invalid;
    };
    if let Some(header) = proxy.basic_auth() {
        bound = bound.custom_http_auth(header.clone());
    } else if let Some((username, password)) = proxy.raw_auth() {
        bound = bound.basic_auth(username, password);
    }
    Route::Managed(ManagedProxy { key, proxy: bound })
}

fn resolve(proxy: &str, bypass: &str, explicit: bool) -> Route {
    // Matcher checks IP destinations against CIDRs only. "*" applies to
    // numeric origins too, including when accompanied by other entries.
    if bypass.split(',').any(|value| value.trim() == "*") {
        return Route::System;
    }
    let selected = configured(
        &Matcher::builder().https(proxy).no(bypass).build(),
        explicit,
    );
    if selected == Route::System
        && Matcher::builder()
            .https(proxy)
            .build()
            .intercept(&ORIGIN.parse().expect("fixed community URI"))
            .is_none()
    {
        return Route::Invalid;
    }
    selected
}

#[cfg(test)]
pub(super) fn fixture_proxy(url: &str) -> reqwest::Proxy {
    let Route::Managed(selected) = resolve(url, "", true) else {
        panic!("expected an explicit proxy")
    };
    selected.proxy
}

fn system_route() -> Route {
    let env = |names: &[&str]| {
        names
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.trim().is_empty())
    };
    let bypass = env(&["NO_PROXY", "no_proxy"]).unwrap_or_default();
    if let Some(proxy) = env(&["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]) {
        return resolve(proxy.trim(), &bypass, true);
    }
    if let Some((proxy, exceptions)) = platform::system_proxy() {
        return resolve(&proxy, &format!("{bypass},{exceptions}"), false);
    }
    if bypass.split(',').any(|value| value.trim() == "*") {
        return Route::System;
    }
    configured(&Matcher::from_system(), false)
}

fn check_listener(addr: SocketAddr) -> io::Result<()> {
    // No CONNECT, application data or credentials. Timeouts and policy errors
    // are inconclusive and must leave the normal proxy in effect.
    // Windows may retry a loopback SYN before reporting a refused connection.
    // Allow that same probe to finish. A timeout still cannot authorize direct access.
    #[cfg(windows)]
    let budget = Duration::from_secs(4);
    #[cfg(not(windows))]
    let budget = Duration::from_millis(250);
    #[cfg(test)]
    let started = Instant::now();
    let result = TcpStream::connect_timeout(&addr, budget).map(drop);
    #[cfg(test)]
    if let Err(err) = &result {
        eprintln!(
            "loopback listener probe {:?}, OS code {:?}, elapsed {:?}",
            err.kind(),
            err.raw_os_error(),
            started.elapsed()
        );
    }
    result
}

fn select(
    lookup: impl Fn() -> Route,
    cached_live: Option<SocketAddr>,
    probe: impl FnOnce(SocketAddr) -> io::Result<()>,
) -> Route {
    let route = lookup();
    let Route::Local(addr) = route else {
        return route;
    };
    if cached_live == Some(addr) {
        return Route::Local(addr);
    }
    if probe(addr).is_err_and(|e| e.kind() == io::ErrorKind::ConnectionRefused) {
        // Re-read the OS configuration in case it changed during the check.
        let confirmed = lookup();
        return if confirmed == route {
            Route::Stopped(addr)
        } else {
            confirmed
        };
    }
    Route::Local(addr)
}

fn build(route: Route) -> Result<Client, String> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(100))
        .retry(reqwest::retry::never())
        .pool_idle_timeout(Duration::from_secs(45))
        .pool_max_idle_per_host(4)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("HachimoDock/", env!("CARGO_PKG_VERSION")));
    builder = match route {
        Route::Managed(selected) => builder.proxy(selected.proxy),
        Route::Invalid => return Err("社区代理配置无效，请检查代理地址和协议。".into()),
        // Bind to the exact authority selected for this pool.
        Route::Local(addr) => builder.proxy(
            reqwest::Proxy::https(format!("http://{addr}")).map_err(|_| "系统代理配置无效")?,
        ),
        Route::System | Route::Stopped(_) => builder.no_proxy(),
    };
    builder.build().map_err(|_| "无法初始化社区连接".into())
}

pub(super) fn client(refresh: bool, write: bool) -> Result<Client, String> {
    pooled_client(&POOL, refresh, write, system_route)
}

fn pooled_client(
    pool: &Mutex<Option<Pool>>,
    refresh: bool,
    write: bool,
    lookup: impl Fn() -> Route,
) -> Result<Client, String> {
    let fresh = |p: &Pool| !refresh && p.created.elapsed() < Duration::from_secs(60);
    // Only reads may reuse the last live listener. Writes recheck before sending.
    let live = {
        let guard = pool.lock().map_err(|_| "社区连接暂不可用")?;
        guard.as_ref().and_then(|p| match p.route {
            Route::Local(addr) if !write && fresh(p) => Some(addr),
            _ => None,
        })
    };
    // System configuration and loopback probes can block. Never serialize them
    // behind the pool lock, and never reuse a previous decision to go direct.
    let route = select(lookup, live, check_listener);
    let mut pool = pool.lock().map_err(|_| "社区连接暂不可用")?;
    if let Some(p) = pool.as_ref().filter(|p| fresh(p) && p.route == route) {
        return Ok(p.client.clone());
    }
    let client = build(route.clone())?;
    *pool = Some(Pool {
        route,
        created: Instant::now(),
        client: client.clone(),
    });
    Ok(client)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, net::TcpListener};

    #[test]
    fn detect_only_anonymous_os_http_loopback_for_the_actual_origin() {
        let origin = reqwest::Url::parse(ORIGIN).unwrap();
        for value in [
            "127.0.0.1:1234",
            "http://127.0.0.1:1234",
            "http://[::1]:1234",
        ] {
            let matcher = Matcher::builder().https(value).build();
            assert!(
                matches!(configured(&matcher, false), Route::Local(addr) if addr.ip().is_loopback() && addr.port()==1234)
            );
            assert!(matches!(configured(&matcher, true), Route::Managed(_)));
        }
        let http_only = Matcher::builder().http("127.0.0.1:1234").build();
        assert_eq!(configured(&http_only, false), Route::System);
        let excluded = Matcher::builder()
            .https("127.0.0.1:1234")
            .no(origin.host_str().unwrap())
            .build();
        assert_eq!(configured(&excluded, false), Route::System);
        for value in [
            "localhost:1234",
            "proxy.example:1234",
            "10.0.0.1:1234",
            "https://127.0.0.1:1234",
            "http://u:p@127.0.0.1:1234",
            "socks5://127.0.0.1:1234",
            "127.0.0.1:0",
        ] {
            assert!(matches!(
                configured(&Matcher::builder().https(value).build(), false),
                Route::Managed(_)
            ));
        }
    }

    #[test]
    fn pool_identity_changes_when_entering_or_switching_managed_networks() {
        let key = |proxy| configured(&Matcher::builder().https(proxy).build(), false);
        let first = key("proxy.example:8090");
        assert_eq!(key(""), Route::System);
        assert_ne!(first, Route::System);
        assert_eq!(first, key("proxy.example:8090"));
        assert_ne!(first, key("proxy.example:8091"));
        assert_ne!(
            key("http://user:a@proxy.example:8090"),
            key("http://user:b@proxy.example:8090")
        );
    }

    #[test]
    fn bypass_and_explicit_settings_are_applied_to_the_fixed_origin() {
        let endpoint = reqwest::Url::parse(ORIGIN).unwrap();
        let host = endpoint.host_str().unwrap();
        for bypass in ["*", "localhost, *", host, &format!("{host}/32")] {
            assert_eq!(resolve("127.0.0.1:7890", bypass, true), Route::System);
        }
        assert!(matches!(
            resolve("127.0.0.1:7890", "localhost", true),
            Route::Managed(_)
        ));
        assert_eq!(resolve("invalid://bad", "", true), Route::Invalid);
        let socks = resolve("socks5h://test:private@localhost:8080", "", true);
        assert_ne!(
            socks,
            resolve("socks5h://test:other@localhost:8080", "", true)
        );
        assert!(!format!("{socks:?}").contains("private"));
        assert!(build(socks).is_ok());
    }

    #[test]
    fn only_refusal_of_unchanged_local_listener_allows_direct() {
        let addr = "127.0.0.1:1234".parse().unwrap();
        let lookup = || Route::Local(addr);
        let refused = |_| Err(io::ErrorKind::ConnectionRefused.into());
        assert_eq!(
            select(|| Route::System, None, |_| panic!("no local proxy")),
            Route::System
        );
        assert_eq!(select(lookup, None, refused), Route::Stopped(addr));
        assert_eq!(select(lookup, None, |_| Ok(())), Route::Local(addr));
        for error in [
            io::ErrorKind::TimedOut,
            io::ErrorKind::PermissionDenied,
            io::ErrorKind::ConnectionReset,
        ] {
            assert_eq!(
                select(lookup, None, |_| Err(error.into())),
                Route::Local(addr)
            );
        }
        let previous = Cell::new(Route::Local(addr));
        assert_eq!(
            select(|| previous.replace(Route::System), None, refused),
            Route::System
        );
    }

    #[test]
    fn local_proxy_stop_restart_and_writes_recheck_the_listener() {
        let pool = Mutex::new(None);
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = first.local_addr().unwrap();
        let lookup = || {
            assert!(pool.try_lock().is_ok(), "proxy lookup held the pool lock");
            Route::Local(addr)
        };
        drop(first);
        pooled_client(&pool, false, false, lookup).unwrap();
        assert_eq!(
            pool.lock().unwrap().as_ref().unwrap().route,
            Route::Stopped(addr)
        );
        let restored = TcpListener::bind(addr).unwrap();
        pooled_client(&pool, false, false, lookup).unwrap();
        assert_eq!(
            pool.lock().unwrap().as_ref().unwrap().route,
            Route::Local(addr)
        );
        drop(restored);
        pooled_client(&pool, false, true, lookup).unwrap();
        assert_eq!(
            pool.lock().unwrap().as_ref().unwrap().route,
            Route::Stopped(addr)
        );
        pooled_client(&pool, false, false, || Route::System).unwrap();
        assert_eq!(pool.lock().unwrap().as_ref().unwrap().route, Route::System);
    }

    #[test]
    #[ignore = "read-only public HTTPS check with a simulated stopped system proxy"]
    fn public_gallery_with_closed_local_proxy() {
        let addr = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let matcher = Matcher::builder().https(addr.to_string()).build();
        let pool = Mutex::new(None);
        let home = tempfile::tempdir().unwrap();
        let response = super::super::send_with(
            home.path(),
            &format!("{}/api/v1/appearances?offset=0", ORIGIN),
            None,
            Default::default(),
            |refresh| pooled_client(&pool, refresh, false, || configured(&matcher, false)),
            Duration::ZERO,
        )
        .unwrap();
        assert_eq!(
            pool.into_inner().unwrap().unwrap().route,
            Route::Stopped(addr)
        );
        assert_eq!(response.status(), 200);
        let data: serde_json::Value = response.json().unwrap();
        assert!(data["items"].is_array());
    }
}
