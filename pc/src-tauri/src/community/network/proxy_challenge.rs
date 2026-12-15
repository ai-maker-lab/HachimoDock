//! Exercise both forms of a proxy challenge through the real HTTP client.
use super::{classify, send_with, Kind};
use base64::Engine;
use reqwest::{blocking::Client, header::HeaderMap};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

const LIMIT: Duration = Duration::from_secs(4);

fn accept(listener: TcpListener) -> TcpStream {
    listener.set_nonblocking(true).unwrap();
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(LIMIT)).unwrap();
                stream.set_write_timeout(Some(LIMIT)).unwrap();
                stream.set_nodelay(true).unwrap();
                return stream;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && start.elapsed() < LIMIT => {
                thread::sleep(Duration::from_millis(2));
            }
            Err(e) => panic!("loopback accept failed: {e}"),
        }
    }
}

fn check_request(stream: &mut TcpStream, tunnel: bool, write: bool) {
    let mut reader = BufReader::new(stream).take(16 * 1024);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut headers).unwrap() > 0);
    }
    let method = headers.split_whitespace().next().unwrap();
    if tunnel {
        assert_eq!(method, "CONNECT");
        assert!(headers
            .to_ascii_lowercase()
            .contains("proxy-authorization: basic "));
        assert!(!headers.contains("fixture-origin"));
        assert!(!headers.contains("fixture-query"));
    } else {
        assert_eq!(method, if write { "POST" } else { "GET" });
        assert!(headers.contains("fixture-origin") && headers.contains("fixture-query"));
        if write {
            let length = headers
                .lines()
                .find_map(|line| {
                    let (key, value) = line.split_once(':')?;
                    key.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap();
            assert!(length < 1024);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({"test":"fixture-body"})
            );
        }
    }
}

fn exercise(write: bool, tunnel_version: Option<&'static str>, status: u16) {
    let home = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let proxy_auth = format!("fixture-user:fixture-{}", addr.port());
    let mut builder = Client::builder()
        .no_proxy()
        .retry(reqwest::retry::never())
        .connect_timeout(LIMIT)
        .redirect(reqwest::redirect::Policy::none());
    let scheme = if tunnel_version.is_some() {
        let proxy = super::route::fixture_proxy(&format!("http://{proxy_auth}@{addr}"));
        builder = builder.proxy(proxy);
        "https"
    } else {
        "http"
    };
    let client = builder.build().unwrap();
    let task = thread::spawn(move || {
        let mut stream = accept(listener);
        check_request(&mut stream, tunnel_version.is_some(), write);
        if let Some(version) = tunnel_version {
            // Reproduce a short initial read and cuts inside both the code and headers.
            stream.write_all(b"HTTP/1.").unwrap();
            thread::sleep(Duration::from_millis(35));
            let tail = format!(
                "{version} 407 Proxy Authentication Required\r\n\
                Proxy-Authenticate: Basic realm=\"fixture-realm\"\r\nContent-Length: 0\r\n\r\n"
            );
            for byte in tail.bytes() {
                stream.write_all(&[byte]).unwrap();
                thread::sleep(Duration::from_millis(1));
            }
        } else {
            let body = r#"{"error":"fixture-response"}"#;
            let response = format!(
                "HTTP/1.1 {status} Test\r\nConnection: close\r\n\
                Content-Length: {}\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    let mut headers = HeaderMap::new();
    headers.insert("x-test", "fixture-origin".parse().unwrap());
    let mut attempts = 0;
    let result = send_with(
        home.path(),
        &format!("{scheme}://{addr}/api/v1/health?q=fixture-query"),
        write.then(|| json!({"test":"fixture-body"})),
        headers,
        |refresh| {
            attempts += 1;
            assert!(!refresh, "unexpected retry for {status}");
            Ok(client.clone())
        },
        Duration::ZERO,
    );
    task.join().unwrap();
    assert_eq!(attempts, 1);
    if status != 407 {
        assert_eq!(result.unwrap().status().as_u16(), status);
        return;
    }
    let public = json!(result.unwrap_err());
    assert!(
        public
            .as_str()
            .is_some_and(|s| s.contains(Kind::ProxyAuth.message())),
        "proxy authentication must be non-transient"
    );
    let log =
        fs::read_to_string(super::super::root(home.path()).join("connection-diagnostics.jsonl"))
            .unwrap();
    assert_eq!(log.lines().count(), 1);
    let event: Value = serde_json::from_str(&log).unwrap();
    assert_eq!(event["reason"], Kind::ProxyAuth.code());
    assert_eq!(event["operation"], if write { "write" } else { "read" });
    assert_eq!(event["attempt"], 1);
    assert_eq!(event["retry"], false);
    let encoded = base64::engine::general_purpose::STANDARD.encode(&proxy_auth);
    for private in ["fixture-", "127.0.0.1", encoded.as_str()] {
        assert!(!log.contains(private) && !public.as_str().unwrap().contains(private));
    }
}

#[test]
fn fragmented_connect_challenges_are_terminal_for_reads_and_writes() {
    for minor in ["0", "1"] {
        for write in [false, true] {
            exercise(write, Some(minor), 407);
        }
    }
}

#[test]
fn http_proxy_challenges_are_sanitized_but_origin_auth_statuses_are_preserved() {
    for status in [407, 401, 403] {
        for write in [false, true] {
            exercise(write, None, status);
        }
    }
}

#[test]
fn a_proxy_port_is_not_an_authentication_challenge() {
    for port in [4070, 1407, 14070] {
        let text = format!("proxy error: connection refused at 127.0.0.1:{port}");
        assert_eq!(classify(&text, false, true), Kind::Proxy);
    }
}
