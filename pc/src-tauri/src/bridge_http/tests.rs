//! End-to-end handoff. Only temporary profiles and ephemeral loopback ports.
//! The Node child is prohibited from opening a socket in either mode.
use super::*;
use crate::bridge_capability::managed;
use reqwest::blocking::Client;
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

struct ChildGuard(Child);
impl Drop for ChildGuard {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !condition() {
        assert!(Instant::now() < end, "fixture timeout");
        thread::sleep(Duration::from_millis(15));
    }
}

const FIXTURE: &str = r#"
const path=require('node:path'), fs=require('node:fs');
const { once }=require('node:events');
const root=process.env.FIXTURE_BUS;
const { ManagedHttp, reserveStdout }=require(path.join(root,'managed-http'));
const write=reserveStdout();
const { createAgentSessionBus }=require(root);
const { createCapability }=require(path.join(root,'local-capability'));
(async()=>{
 const channel=new ManagedHttp(process.stdin,write);
 const capability=createCapability(await channel.bootstrap());
 channel.installLogReader();
 const bus=createAgentSessionBus({port:Number(process.env.AGENT_BUS_PORT),capability,log(){},
 adapters:[{ agentId:'fixture',isAvailable:async()=>({ready:true}),listSessions:async()=>[],
 async *inject({signal}){
   const value=await channel.nativeLog({op:'stop',kind:'codex'});
   if(!Array.isArray(value.rows))throw new Error('log response');
   yield {kind:'token',text:'synthetic-token'};
   if(!signal.aborted)await once(signal,'abort');
   fs.writeFileSync('cancelled','ok');
   yield {kind:'error',code:'CANCELLED'};
 }}]});
 await bus.start(channel);
 await channel.start({port:Number(process.env.CLAWD_BRIDGE_PORT),
   handleRequest(_req,res){res.writeHead(200,{});res.end('{"bridge":"clawd-status-bridge"}');}
 },bus,()=>{});
 await bus.stop();
})().catch(()=>process.exit(2));
"#;

fn exercise(synthetic: bool) {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let node = PathBuf::from(
        std::env::var_os("HACHIMI_TEST_NODE").expect("set an absolute Node executable path"),
    );
    assert!(node.is_absolute() && node.is_file());
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("bridge/packages");
    let entry = if synthetic {
        let entry = home.join("fixture.cjs");
        fs::write(&entry, FIXTURE).unwrap();
        entry
    } else {
        packages.join("clawd-backend-service/src/headless-mqtt.js")
    };
    let guard = home.join("guard.cjs");
    fs::write(&guard,"const net=require('node:net');net.Server.prototype.listen=net.Socket.prototype.connect=()=>{throw new Error('unexpected network')};").unwrap();
    let listeners = Listeners::bind(Ports { hook: 0, bus: 0 }).unwrap();
    let hook = listeners.hook.local_addr().unwrap().port();
    let bus = listeners.bus.local_addr().unwrap().port();
    let auth = managed::fresh().unwrap();
    let credentials = serde_json::to_value(&auth).unwrap();
    let token = |role: &str| credentials["tokens"][role].as_str().unwrap().to_owned();
    let mut cmd = Command::new(&node);
    cmd.arg("--require")
        .arg(guard)
        .arg(entry)
        .args(["--managed-stdio-capability", "--managed-http-stdio"])
        .env_clear()
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .env("FIXTURE_BUS", packages.join("agent-session-bus/src"))
        .env("PATH", node.parent().unwrap())
        .env("CLAWD_BRIDGE_PORT", hook.to_string())
        .env("AGENT_BUS_PORT", bus.to_string())
        .env("CLAWD_ENABLED_AGENTS", "opencode")
        .env("CLAWD_SELECTED_AGENT_ID", "opencode")
        .env("PET_MANAGER_MANAGED_BRIDGE", "1")
        .env("PET_MANAGER_NATIVE_USAGE", "1")
        .env("CLAWD_BRIDGE_STRICT_PORT", "1")
        .env("STATUS_BRIDGE_LOCAL_STATE_DIR", home.join("state"))
        .env("HACHIMODOCK_BRIDGE_CAPABILITY_DIR", home.join("caps"));
    for key in [
        "HOME",
        "USERPROFILE",
        "TEMP",
        "TMP",
        "TMPDIR",
        "CFFIXED_USER_HOME",
    ] {
        cmd.env(key, home);
    }
    for key in [
        "OPENCLAW_ENABLE",
        "CLAWD_SYNC_HOOKS",
        "CLAWD_ENABLE_CODEX_MONITOR",
        "CLAWD_ENABLE_CLAUDE_LOG_MONITOR",
        "CLAWD_ENABLE_MIMOCODE",
    ] {
        cmd.env(key, "0");
    }
    #[cfg(windows)]
    cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    let mut child = ChildGuard(cmd.spawn().unwrap());
    let owner = listeners.start(&mut child.0, auth).unwrap();
    until(|| owner.exchange.active());
    let client = Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(6))
        .build()
        .unwrap();
    let address = |port, path: &str| format!("http://127.0.0.1:{port}{path}");
    assert!(crate::probe_bridge_running(hook));
    assert!(crate::probe_agent_bus_running(bus));
    let membership = json!({
        "enabledAgents": ["opencode", "gemini-cli"],
        "selectedAgentId": "opencode",
        "antigravityEnabled": false
    });
    // The internal adapter operation must not be forwarded from either
    // external listener, even with a valid control token.
    for port in [hook, bus] {
        assert_eq!(
            client
                .post(address(port, "/follow-membership"))
                .bearer_auth(token("control"))
                .json(&membership)
                .send()
                .unwrap()
                .status(),
            404
        );
    }
    let revision = address(bus, "/agent/state-revision?keys=1");
    assert_eq!(client.get(&revision).send().unwrap().status(), 401);
    assert_eq!(
        client
            .get(&revision)
            .bearer_auth(token("hook"))
            .send()
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client
            .get(&revision)
            .header("Origin", "https://example.invalid")
            .send()
            .unwrap()
            .status(),
        403
    );
    assert_eq!(
        client
            .post(address(hook, "/state"))
            .bearer_auth(token("read"))
            .send()
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client
            .post(address(hook, "/state"))
            .bearer_auth(token("hook"))
            .body(vec![b'a'; 65537])
            .send()
            .unwrap()
            .status(),
        413
    );
    let started = Instant::now();
    if synthetic {
        let response = client
            .post(address(bus, "/agent/inject"))
            .bearer_auth(token("control"))
            .json(&json!({"agentId":"fixture","sessionId":"fixed","text":"test"}))
            .send()
            .unwrap()
            .error_for_status()
            .unwrap();
        assert!(response.headers()["content-type"]
            .to_str()
            .unwrap()
            .starts_with("text/event-stream"));
        let mut stream = BufReader::new(response);
        let mut line = String::new();
        while !line.contains("synthetic-token") {
            line.clear();
            assert!(stream.read_line(&mut line).unwrap() > 0);
        }
        drop(stream);
        until(|| home.join("cancelled").is_file());
    } else {
        let current: Value = client
            .get(&revision)
            .bearer_auth(token("read"))
            .send()
            .unwrap()
            .json()
            .unwrap();
        let rev = current["revision"].as_u64().unwrap();
        let requester = client.clone();
        let read = token("read");
        let poll = thread::spawn(move || {
            requester
                .get(format!("{revision}&after={rev}"))
                .bearer_auth(read)
                .send()
                .unwrap()
                .error_for_status()
                .unwrap()
                .json::<Value>()
                .unwrap()
        });
        let posted = client
            .post(address(hook, "/state"))
            .bearer_auth(token("hook"))
            .json(&json!({"agent_id":"opencode","session_id":"fixture","state":"working"}))
            .send()
            .unwrap()
            .error_for_status()
            .unwrap();
        assert_eq!(posted.json::<Value>().unwrap()["ok"], true);
        let window = poll.join().unwrap();
        assert!(window["revision"].as_u64().unwrap() > rev);
        assert_eq!(window["changes"][0]["kind"], "state");
        assert!(home.join("state/opencode.json").is_file());
        let native = owner.exchange.revisions.native_window(Some(rev)).unwrap();
        assert!(native.continuous(Some(rev)).is_some());
        let status = client
            .get(address(bus, "/agent/status?agentId=unknown"))
            .bearer_auth(token("read"))
            .send()
            .unwrap()
            .error_for_status()
            .unwrap()
            .json::<Value>()
            .unwrap();
        assert_eq!(status["ok"], true);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut cap = crate::bridge_capability::Capability {
            epoch: owner.exchange.auth.epoch().into(),
            token: token("read"),
            base_url: address(bus, ""),
        };
        let path = reqwest::Url::parse("http://127.0.0.1/agent/status?agentId=unknown").unwrap();
        let local = runtime
            .block_on(owner.exchange.local("read", &cap, bus, &path, None))
            .unwrap();
        assert_eq!(local["ok"], true);
        cap.epoch.push('x');
        assert!(runtime
            .block_on(owner.exchange.local("read", &cap, bus, &path, None))
            .is_err());
        let path = reqwest::Url::parse("http://127.0.0.1/follow-membership").unwrap();
        let mut control = crate::bridge_capability::Capability {
            epoch: owner.exchange.auth.epoch().into(),
            token: token("hook"),
            base_url: address(hook, ""),
        };
        assert!(runtime
            .block_on(
                owner
                    .exchange
                    .local("control", &control, hook, &path, Some(&membership))
            )
            .is_err());
        control.token = token("control");
        let updated = runtime
            .block_on(
                owner
                    .exchange
                    .local("control", &control, hook, &path, Some(&membership)),
            )
            .unwrap();
        assert_eq!(updated["ok"], true);
        assert_eq!(updated["enabledAgents"], membership["enabledAgents"]);
        assert_eq!(updated["selectedAgentId"], membership["selectedAgentId"]);
        let mut samples = Vec::new();
        for index in 0..40 {
            let revision = owner
                .exchange
                .revisions
                .native_window(None)
                .unwrap()
                .revision;
            let start = Instant::now();
            let res = client
                .post(address(hook, "/state"))
                .bearer_auth(token("hook"))
                .json(&json!({
                    "agent_id": "opencode", "session_id": format!("sample-{index}"), "state": "working"
                }))
                .send().unwrap().error_for_status().unwrap().json::<Value>().unwrap();
            assert_eq!(res["ok"], true);
            let after = owner.exchange.revisions.native_window(None).unwrap();
            assert!(after.revision > revision);
            samples.push(start.elapsed().as_micros());
        }
        samples.sort_unstable();
        eprintln!(
            "loopback hook + adapter commit + native journal, n=40 p50={}us p95={}us max={}us",
            samples[19], samples[37], samples[39]
        );
    }
    eprintln!(
        "managed http fixture synthetic={synthetic} elapsedMs={}",
        started.elapsed().as_millis()
    );
    if synthetic {
        // Unexpected adapter loss must also release long polls and listeners.
        // Keep the owner alive until after the reader has observed EOF.
        let mut closed = owner.exchange.subscribe();
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        until(|| *closed.borrow_and_update());
        assert!(!owner.exchange.active());
        until(|| owner.exchange.revisions.native_window(None).is_none());
        assert!(owner.exchange.dispatch(json!({})).is_none());
        drop(owner);
    } else {
        drop(owner);
        until(|| child.0.try_wait().unwrap().is_some());
        assert!(child.0.wait().unwrap().success());
    }
    assert!(Listeners::bind(Ports { hook, bus }).is_ok());
}

#[test]
#[ignore = "requires local Node and isolated loopback"]
fn native_http_real_adapter() {
    exercise(false);
}

#[test]
#[ignore = "requires local Node and isolated loopback"]
fn native_http_stream_disconnect_and_log_multiplex() {
    exercise(true);
}
