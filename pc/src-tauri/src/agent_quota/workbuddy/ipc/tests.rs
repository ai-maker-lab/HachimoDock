// No filesystem endpoints, live credentials, or external hosts.
use super::*;
use std::{future::Future, time::Duration};
use tokio::io::{duplex, DuplexStream};

const TEST_TICKET: &str = "test-ticket-data-for-fake-wbipc-only";
const ENDPOINT: &str = "/synthetic/测试.sock";
const NONCE: &str = "AAECAwQFBgcICQoLDA0ODw";

fn run(test: impl Future<Output = ()>) {
    tauri::async_runtime::block_on(async {
        tokio::time::timeout(Duration::from_secs(8), test)
            .await
            .expect("mock IPC stalled");
    });
}

fn pair() -> (DuplexStream, Discovery, Host) {
    let (client, server) = duplex(8192);
    let discovery = Discovery {
        ticket: TEST_TICKET.into(),
        endpoint: ENDPOINT.into(),
    };
    (client, discovery, Host(BufStream::new(server)))
}

// Calculate the expected MAC using the v1 specification, not the client's
// transcript routine. The UTF-8 endpoint checks byte lengths.
fn proof(role: &str, nonce: &str) -> String {
    proof_at(ENDPOINT, role, nonce)
}

fn proof_at(endpoint: &str, role: &str, nonce: &str) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, TEST_TICKET.as_bytes());
    let mut ctx = hmac::Context::with_key(&key);
    for field in [role, "1", endpoint, nonce, NONCE] {
        ctx.update(&(field.len() as u32).to_be_bytes());
        ctx.update(field.as_bytes());
    }
    URL_SAFE_NO_PAD.encode(ctx.sign().as_ref())
}

struct Host(BufStream<DuplexStream>);

impl Host {
    async fn request(&mut self) -> Value {
        let mut line = String::new();
        self.0.read_line(&mut line).await.unwrap();
        assert!(line.ends_with('\n') && !line.contains(TEST_TICKET));
        serde_json::from_str(&line).unwrap()
    }
    async fn reply(&mut self, v: Value) {
        self.0.write_all(format!("{v}\n").as_bytes()).await.unwrap();
        self.0.flush().await.unwrap();
    }
    async fn closed(&mut self) {
        let mut byte = [0u8];
        assert_eq!(
            self.0.read(&mut byte).await.unwrap(),
            0,
            "unexpected follow-up"
        );
    }
    async fn hello(&mut self) -> String {
        let hello = self.request().await;
        let nonce = hello["client_nonce"].as_str().unwrap();
        assert_eq!(URL_SAFE_NO_PAD.decode(nonce).unwrap().len(), 16);
        assert_eq!(
            hello,
            json!({"type":"session_hello","protocol_min":1,"protocol_max":1,
            "ticket_id":"914062be26cdf0e0","client_nonce":nonce,
            "client":{"id":"hachimodock","kind":"app","version":env!("CARGO_PKG_VERSION")}})
        );
        nonce.into()
    }
    async fn authenticate(&mut self, accept: bool) {
        let nonce = self.hello().await;
        self.reply(json!({"type":"session_challenge","server_nonce":NONCE,"server_proof":proof("wbipc-s",&nonce)})).await;
        assert_eq!(
            self.request().await,
            json!({"type":"session_prove","client_proof":proof("wbipc-c",&nonce)})
        );
        let kind = if accept {
            "session_hello_ack"
        } else {
            "session_hello_error"
        };
        self.reply(json!({"type":kind})).await;
    }
    async fn bind(&mut self, reply: Value) {
        self.authenticate(true).await;
        assert_eq!(
            self.request().await,
            json!({"jsonrpc":"2.0","id":1,"method":"broker/GetPipe","params":{"pipe":"wb.request"}})
        );
        self.reply(reply).await;
    }
    async fn ready(&mut self) {
        self.bind(json!({"jsonrpc":"2.0","id":1,"result":{"methods":["http.fetch"],"channel":"assigned"}})).await;
    }
    async fn expect_query(&mut self, id: u32, path: &str, body: Value) {
        let req = self.request().await;
        assert_eq!(
            req,
            json!({"jsonrpc":"2.0","id":id,"method":"assigned/http.fetch","mode":"call",
            "params":{"method":"POST","path":path,"headers":{"accept":"application/json","content-type":"application/json"},
            "body_b64":STANDARD.encode(serde_json::to_vec(&body).unwrap())}})
        );
    }
}

fn envelope(doc: Value) -> Value {
    json!({"status":200,"headers":{"x-extra":"discard"},"body_b64":STANDARD.encode(serde_json::to_vec(&doc).unwrap())})
}

#[test]
fn authenticated_session_limits_requests_and_returns_only_data() {
    run(async {
        let (socket, d, mut host) = pair();
        let client = async {
            let mut s = Session::bind(socket, d).await.unwrap();
            assert_eq!(s.summary().await.unwrap(), json!({"n":2}));
            assert_eq!(
                s.details(false, json!({"PageNumber":1})).await.unwrap(),
                json!({"n":3})
            );
            assert_eq!(
                s.details(true, json!({"PageNumber":2})).await.unwrap(),
                json!({"n":4})
            );
        };
        let server = async {
            host.ready().await;
            for (id, path, params, code) in [
                (
                    2,
                    "/billing/meter/get-user-resource-summary",
                    json!({}),
                    json!(0),
                ),
                (
                    3,
                    "/billing/meter/get-user-resource-free-packages",
                    json!({"PageNumber":1}),
                    json!("0"),
                ),
                (
                    4,
                    "/billing/meter/get-user-resource-paid-packages",
                    json!({"PageNumber":2}),
                    json!(200),
                ),
            ] {
                host.expect_query(id, path, params).await;
                let result = envelope(json!({"code":code,"data":{"n":id},"message":"discard"}));
                host.reply(json!({"jsonrpc":"2.0","id":id,"result":result}))
                    .await;
            }
            host.closed().await;
        };
        tokio::join!(client, server);
    })
}

#[test]
fn invalid_server_proof_or_rejected_client_ends_handshake() {
    run(async {
        for reject_client in [false, true] {
            let (socket, d, mut host) = pair();
            let client = async {
                assert!(matches!(
                    Session::bind(socket, d).await,
                    Err(Error::Authentication)
                ));
            };
            let server = async {
                if reject_client {
                    host.authenticate(false).await;
                } else {
                    let nonce = host.hello().await;
                    // Correct length and key, but a client proof cannot authenticate the server.
                    host.reply(json!({"type":"session_challenge","server_nonce":NONCE,"server_proof":proof("wbipc-c",&nonce)})).await;
                }
                host.closed().await;
            };
            tokio::join!(client, server);
        }
    })
}

#[test]
fn rejects_bad_binding_and_mismatched_rpc_envelope() {
    run(async {
        let ok = json!({"methods":["http.fetch"],"channel":"assigned"});
        for reply in [
            json!({"jsonrpc":"2.0","id":2,"result":ok}),
            json!({"jsonrpc":"1.0","id":1,"result":ok}),
            json!({"jsonrpc":"2.0","id":1,"error":{"code":-1},"result":ok}),
            json!({"jsonrpc":"2.0","id":1,"result":[]}),
            json!({"jsonrpc":"2.0","id":1,"result":{"methods":[],"channel":"assigned"}}),
            json!({"jsonrpc":"2.0","id":1,"result":{"methods":["http.fetch"],"channel":"bad/subpath"}}),
            json!({"jsonrpc":"2.0","id":1,"result":{"methods":["http.fetch"],"channel":"bad\ncontrol"}}),
        ] {
            let (socket, d, mut host) = pair();
            let client = async {
                assert!(matches!(
                    Session::bind(socket, d).await,
                    Err(Error::Protocol)
                ));
            };
            let server = async {
                host.bind(reply).await;
                host.closed().await;
            };
            tokio::join!(client, server);
        }
    })
}

#[test]
fn rejects_truncated_oversized_and_invalid_frames() {
    run(async {
        let mut large = vec![b' '; MAX_FRAME as usize];
        large[0] = b'0';
        large.push(b'\n');
        for bytes in [b"{}".to_vec(), b"invalid\n".to_vec(), large] {
            let (socket, _d, mut host) = pair();
            let mut wire = Wire(BufStream::new(socket));
            let sender = async {
                host.0.write_all(&bytes).await.unwrap();
                host.0.shutdown().await.unwrap();
            };
            let (result, ()) = tokio::join!(wire.receive(), sender);
            assert_eq!(result, Err(Error::Protocol));
        }
    })
}

#[test]
fn checks_status_and_limits_before_accepting_provider_data() {
    run(async {
        for (result, details, expected) in [
            (json!({"status":401}), false, Error::ServiceDenied),
            (json!({"status":403}), true, Error::ServiceDenied),
            (json!({"status":429}), false, Error::Busy),
            (json!({"status":503}), false, Error::Protocol),
            (json!({"status":503}), true, Error::DetailUnavailable),
            (
                json!({"status":200,"body_b64":"!!"}),
                false,
                Error::Protocol,
            ),
            (
                json!({"status":200,"body_b64":STANDARD.encode(b"invalid")}),
                false,
                Error::Protocol,
            ),
            (
                // Valid JSON and Base64, but larger than the 512 KiB encoded limit.
                envelope(json!({"code":0,"data":{},"padding":"a".repeat(384*1024)})),
                false,
                Error::Protocol,
            ),
            (
                envelope(json!({"code":1,"data":{},"message":"do not forward"})),
                false,
                Error::Protocol,
            ),
            (
                envelope(json!({"code":0,"data":[]})),
                false,
                Error::Protocol,
            ),
        ] {
            let (socket, d, mut host) = pair();
            let client = async {
                let mut s = Session::bind(socket, d).await.unwrap();
                let observed = if details {
                    s.details(false, json!({})).await
                } else {
                    s.summary().await
                };
                assert_eq!(observed, Err(expected));
            };
            let server = async {
                host.ready().await;
                let request = host.request().await;
                assert_eq!(request["id"], 2);
                host.reply(json!({"jsonrpc":"2.0","id":2,"result":result}))
                    .await;
                host.closed().await;
            };
            tokio::join!(client, server);
        }
    })
}

#[test]
fn optional_dates_preserve_valid_credit_summary_but_never_revoked_sessions() {
    run(async {
        for status in [None, Some(429), Some(503), Some(403)] {
            let (socket, d, mut host) = pair();
            let client = async {
                let session = Session::bind(socket, d).await.unwrap();
                let summary = json!({
                    "CreditGroups":[{"Kind":"plan_base","CapacityUnit":"credits",
                        "CycleTotalCapacity":100,"CycleRemainCapacity":79}],
                    "Packages":[{"PackageCode":"TCACA_code_008_Test","CapacityUnit":"credits"}]
                });
                let budget = if status.is_some() { 2 } else { 0 };
                let result = super::super::with_optional_dates(
                    session,
                    summary,
                    tokio::time::Instant::now() + Duration::from_secs(budget),
                )
                .await;
                if status == Some(403) {
                    assert_eq!(result, Err(Error::ServiceDenied));
                } else {
                    let row = result.unwrap();
                    assert_eq!(row["source"], "WorkBuddy · 客户端积分");
                    assert_eq!(row["windows"][0]["usedPercent"], 21.0);
                    assert!(row["windows"][0]["resetsAt"].is_null());
                }
            };
            let server = async {
                host.ready().await;
                if let Some(code) = status {
                    let req = host.request().await;
                    assert_eq!(req["params"]["path"], FREE);
                    host.reply(json!({"jsonrpc":"2.0","id":2,"result":{"status":code}}))
                        .await;
                }
                host.closed().await;
            };
            tokio::join!(client, server);
        }
    })
}

#[test]
fn windows_pipe_keeps_original_endpoint_for_mutual_authentication() {
    run(async {
        let endpoint = r"unix:\\.\pipe\wbipc-Desktop_01";
        let pipe = super::super::pipe_policy::local_pipe(endpoint).unwrap();
        assert_eq!(pipe, r"\\.\pipe\wbipc-Desktop_01");
        let (socket, mut d, mut host) = pair();
        d.endpoint = endpoint.to_string();
        let client = async {
            let mut wire = Wire(BufStream::new(socket));
            wire.identify(&d).await.unwrap();
        };
        let server = async {
            let nonce = host.hello().await;
            host.reply(json!({
                "type":"session_challenge","server_nonce":NONCE,
                "server_proof":proof_at(endpoint,"wbipc-s",&nonce)
            }))
            .await;
            assert_eq!(
                host.request().await,
                json!({
                    "type":"session_prove","client_proof":proof_at(endpoint,"wbipc-c",&nonce)
                })
            );
            host.reply(json!({"type":"session_hello_ack"})).await;
            host.closed().await;
        };
        tokio::join!(client, server);
    })
}
