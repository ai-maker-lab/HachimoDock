//! Synthetic capabilities and built requests only. Never open a connection,
//! change the process environment, or read a real bridge descriptor.
use super::*;

fn fixture(port: u16, epoch: char, token: char) -> Capability {
    Capability {
        base_url: format!("http://127.0.0.1:{port}"),
        epoch: epoch.to_string().repeat(64),
        token: token.to_string().repeat(64),
    }
}

#[test]
fn read_pool_reuses_only_the_same_epoch_and_origin() {
    let slot = Mutex::new(None);
    let first = fixture(8123, 'a', '1');
    let original = client_for(&slot, "read", &first).unwrap();
    let rotated = client_for(&slot, "read", &fixture(8123, 'a', '2')).unwrap();
    assert!(Arc::ptr_eq(&original, &rotated));
    let moved = client_for(&slot, "read", &fixture(8124, 'a', '2')).unwrap();
    assert!(!Arc::ptr_eq(&original, &moved));
    let restarted = client_for(&slot, "read", &fixture(8124, 'b', '2')).unwrap();
    assert!(!Arc::ptr_eq(&moved, &restarted));
    // Returning to an older origin cannot resurrect a discarded pool.
    let current = client_for(&slot, "read", &first).unwrap();
    assert!(!Arc::ptr_eq(&original, &current));
}

#[test]
fn a_hit_still_loads_permissions_and_authenticates_each_request_separately() {
    let slot = Mutex::new(None);
    let (role, path) = operation("/agent/session-events?agentId=codex&waitMs=2000", &None).unwrap();
    for token in ['1', '2'] {
        let cap = fixture(8123, 'a', token);
        let req = prepare_request(&slot, role, path.clone(), None, |requested| {
            assert_eq!(requested, "read");
            Ok(cap.clone())
        })
        .unwrap()
        .build()
        .unwrap();
        assert_eq!(req.method(), reqwest::Method::GET);
        assert_eq!(req.timeout().copied(), Some(Duration::from_secs(3)));
        assert_eq!(
            req.url().as_str(),
            "http://127.0.0.1:8123/agent/session-events?agentId=codex&waitMs=2000"
        );
        let auth = &req.headers()[reqwest::header::AUTHORIZATION];
        assert!(auth.is_sensitive());
        assert_eq!(auth.to_str().unwrap(), format!("Bearer {}", cap.token));
    }
    let denied = prepare_request(&slot, role, path, None, |_| Err("revoked".into()));
    assert!(matches!(denied, Err(error) if error == "revoked"));
}

#[test]
fn control_is_always_a_new_unpooled_client_and_does_not_displace_reads() {
    let slot = Mutex::new(None);
    let cap = fixture(8123, 'a', '1');
    let read = client_for(&slot, "read", &cap).unwrap();
    let a = client_for(&slot, "control", &cap).unwrap();
    let b = client_for(&slot, "control", &cap).unwrap();
    assert!(!Arc::ptr_eq(&read, &a) && !Arc::ptr_eq(&a, &b));
    let body = Some(serde_json::json!({ "text": "demo" }));
    let (role, path) = operation("/mock-button-inject", &body).unwrap();
    let req = prepare_request(&slot, role, path, body, |_| Ok(fixture(8150, 'b', '3')))
        .unwrap()
        .build()
        .unwrap();
    assert_eq!(req.method(), reqwest::Method::POST);
    assert_eq!(req.timeout().copied(), Some(Duration::from_secs(150)));
    assert_eq!(
        req.url().as_str(),
        "http://127.0.0.1:8150/mock-button-inject"
    );
    assert!(Arc::ptr_eq(
        &read,
        &client_for(&slot, "read", &cap).unwrap()
    ));
    assert!(client_for(&slot, "hook", &cap).is_err());
}

#[test]
fn malformed_descriptors_do_not_enter_the_pool() {
    let slot = Mutex::new(None);
    let (role, path) = operation("/agent/status", &None).unwrap();
    for origin in [
        "http://127.0.0.1:0",
        "http://127.0.0.1:8080/path",
        "http://127.0.0.1:8080?query",
        "https://127.0.0.1:8080",
        "http://user@127.0.0.1:8080",
        "http://localhost:8080",
        "http://192.0.2.1:8080",
    ] {
        let mut cap = fixture(8123, 'a', '1');
        cap.base_url = origin.into();
        assert!(prepare_request(&slot, role, path.clone(), None, |_| Ok(cap)).is_err());
        assert!(slot.lock().unwrap().is_none());
    }
}
