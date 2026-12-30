//! Loopback integration benchmark. This stops before device I/O. Never
//! launch the installed Bridge or access a user's real capability or data.
use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
#[ignore = "Uses the bundled Agent Bus fixtures and a loopback port, run by itself"]
fn native_delivery_window() {
    let scratch = tempfile::Builder::new()
        .prefix("hachimi-relay-")
        .tempdir()
        .unwrap();
    let mut child = Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/fixture-agent-delivery.mjs"))
        .arg(scratch.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut channel = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    channel.read_line(&mut line).unwrap();
    let endpoint: serde_json::Value = serde_json::from_str(&line).expect("missing test endpoint");
    let port = u16::try_from(endpoint["port"].as_u64().unwrap()).unwrap();
    let client = bridge_capability::blocking_client(Duration::from_secs(5)).unwrap();
    let fetch = |after: Option<u64>| {
        let mut req = client
            .get(format!(
                "http://127.0.0.1:{port}/agent/state-revision?keys=1"
            ))
            .header("Authorization", endpoint["authorization"].as_str().unwrap());
        if let Some(n) = after {
            req = req.query(&[("after", n)]);
        }
        read_window(req).expect("invalid test window")
    };
    let mut revision = fetch(None).revision;
    update(true, true, None);
    let load = || {
        snapshots(
            Kind::State,
            scratch.path(),
            "codex",
            crate::current_timestamp_ms(),
        )
    };
    let mut rows = load();
    assert_eq!(rows.len(), 64);
    let mut latencies = Vec::new();
    let mut retained = 0;
    for seq in 1..=40 {
        writeln!(input, "{seq}").unwrap();
        std::thread::sleep(COALESCE);
        let window = fetch(Some(revision));
        let changes = window.continuous(Some(revision)).expect("unexpected reset");
        assert_eq!(changes.len(), 1);
        revision = window.revision;
        update(true, true, Some(changes));
        let next = load();
        let row = next.iter().find(|r| r.key == "codex").unwrap();
        assert_eq!(row.value["displayContent"], format!("fixture-{seq}"));
        let _ = crate::compact_usb_state_payload("codex", &row.value);
        let elapsed =
            crate::current_timestamp_ms().saturating_sub(row.value["tsMs"].as_u64().unwrap());
        latencies.push(elapsed);
        retained += next
            .iter()
            .filter(|n| rows.iter().any(|r| Arc::ptr_eq(n, r)))
            .count();
        rows = next;
    }
    writeln!(input, "exit").unwrap();
    drop(input);
    assert!(child.wait().unwrap().success());
    update(false, true, None);
    latencies.sort();
    println!(
        "relay_results={}",
        serde_json::json!({
            "events":latencies.len(),"records":rows.len(),"p50Ms":latencies[19],"p95Ms":latencies[37],
            "maxMs":latencies.last(),"reusedRecords":retained,"scope":"fixture publish to Rust payload preparation only"
        })
    );
}
