//! A loopback proxy that becomes the TLS origin after each tunnel handshake.
//! The test CA is trusted by the injected clients only. Nothing is forwarded.
use reqwest::{blocking::Client, Certificate};
use std::{
    fs,
    process::{Child, Command},
    thread,
    time::{Duration, Instant},
};

const FIXTURE: &str = r#"
import base64, socket, ssl, subprocess, sys, time
from pathlib import Path

Path('tls.cnf').write_text('''[req]
prompt=no
distinguished_name=dn
[dn]
CN=Community test CA
[root]
basicConstraints=critical,CA:TRUE
keyUsage=critical,keyCertSign
[leaf]
basicConstraints=critical,CA:FALSE
keyUsage=digitalSignature,keyEncipherment
extendedKeyUsage=serverAuth
subjectAltName=DNS:localhost
''')
def openssl(args):
    subprocess.run(['openssl', *args.split()], timeout=8, check=True,
                   stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)

openssl('req -x509 -nodes -newkey rsa:2048 -days 1 -config tls.cnf -extensions root -keyout ca.key -out ca.pem')
openssl('req -new -nodes -newkey rsa:2048 -config tls.cnf -subj /CN=localhost -keyout leaf.key -out leaf.csr')
openssl('x509 -req -days 1 -in leaf.csr -CA ca.pem -CAkey ca.key -set_serial 2 -extfile tls.cnf -extensions leaf -out leaf.pem')
ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
ctx.load_cert_chain('leaf.pem', 'leaf.key')

def headers(stream, first):
    with stream.makefile('rb') as reader:
        assert reader.readline(256) == first + b'\r\n'
        result = {}
        for _ in range(64):
            line = reader.readline(8192)
            if line == b'\r\n':
                return result
            key, value = line.split(b':', 1)
            result[key.lower()] = value.strip()
        raise AssertionError('too many headers')

def tunnel(conn, mode, port):
    if mode == 'direct':
        return
    if mode in ('socks5', 'socks5h'):
        remote = mode == 'socks5h'
        with conn.makefile('rb') as reader:
            method = b'\x02' if remote else b'\x00'
            assert reader.read(3) == b'\x05\x01' + method
            conn.sendall(b'\x05' + method)
            if remote:
                assert reader.read(18) == b'\x01\x07fixture\x08loopback'
                conn.sendall(b'\x01\x00')
            address = b'\x03\x09localhost' if remote else b'\x01\x7f\x00\x00\x01'
            request = b'\x05\x01\x00' + address + port.to_bytes(2, 'big')
            assert reader.read(len(request)) == request
            conn.sendall(b'\x05\x00\x00\x01\x7f\x00\x00\x01' + port.to_bytes(2, 'big'))
        return
    fields = headers(conn, f'CONNECT localhost:{port} HTTP/1.1'.encode())
    assert b'x-origin-only' not in fields
    expected = b'Basic ' + base64.b64encode(b'fixture:loopback') if mode == 'basic' else None
    assert fields.get(b'proxy-authorization') == expected
    if mode == 'split':
        conn.sendall(b'HTTP/1.')
        time.sleep(0.05)
        conn.sendall(b'1 200 OK\r\nX-Test: ')
        time.sleep(0.05)
        conn.sendall(b'yes\r\n\r\n')
    else:
        conn.sendall(b'HTTP/1.1 200 Connection established\r\n\r\n')

with socket.socket() as listener:
    listener.bind(('127.0.0.1', 0))
    listener.listen()
    listener.settimeout(10)
    port = listener.getsockname()[1]
    Path('port.tmp').write_text(str(port))
    Path('port.tmp').rename('port')
    for mode in sys.argv[1:]:
        with listener.accept()[0] as conn:
            conn.settimeout(8)
            conn.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            tunnel(conn, mode, port)
            with ctx.wrap_socket(conn, server_side=True) as tls:
                fields = headers(tls, b'GET /api/v1/health HTTP/1.1')
                assert fields[b'x-origin-only'] == b'yes'
                assert b'proxy-authorization' not in fields
                tls.sendall(b'HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: '
                            + str(len(mode)).encode() + b'\r\n\r\n' + mode.encode())
"#;

struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn verified_https_over_direct_connect_basic_and_socks() {
    let modes = ["direct", "connect", "split", "basic", "socks5", "socks5h"];
    let home = tempfile::tempdir().unwrap();
    let python = if cfg!(windows) { "python" } else { "python3" };
    let mut fixture = Fixture(
        Command::new(python)
            .current_dir(home.path())
            .args(["-I", "-B", "-c", FIXTURE])
            .args(modes)
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    let ready = home.path().join("port");
    while !ready.exists() {
        assert!(fixture.0.try_wait().unwrap().is_none(), "fixture failed");
        assert!(start.elapsed() < Duration::from_secs(27), "fixture timeout");
        thread::sleep(Duration::from_millis(20));
    }
    let port: u16 = fs::read_to_string(ready).unwrap().parse().unwrap();
    let addr = ([127, 0, 0, 1], port).into();
    let ca = Certificate::from_pem(&fs::read(home.path().join("ca.pem")).unwrap()).unwrap();
    let url = format!("https://localhost:{port}/api/v1/health");
    for mode in modes {
        let mut builder = Client::builder()
            .use_native_tls()
            .tls_built_in_root_certs(false)
            .add_root_certificate(ca.clone())
            .resolve("localhost", addr)
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(6))
            .no_proxy();
        if mode != "direct" {
            let scheme = if mode.starts_with("socks") {
                mode
            } else {
                "http"
            };
            let auth = if matches!(mode, "basic" | "socks5h") {
                "fixture:loopback@"
            } else {
                ""
            };
            let proxy = super::route::fixture_proxy(&format!("{scheme}://{auth}{addr}"));
            builder = builder.proxy(proxy);
        }
        let client = builder.build().unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-origin-only", "yes".parse().unwrap());
        let response = super::send_with(
            home.path(),
            &url,
            None,
            headers,
            |refresh| {
                assert!(!refresh, "{mode} unexpectedly retried");
                Ok(client.clone())
            },
            Duration::ZERO,
        )
        .unwrap_or_else(|e| panic!("{mode}: {e:?}"));
        assert_eq!(response.status(), 200, "{mode}");
        assert_eq!(response.text().unwrap(), mode);
    }
}
