use super::*;
use std::io::Write;

const FILE: &str = "rollout-day-12345678-1234-1234-1234-123456789abc.jsonl";
fn request() -> Value {
    json!({"day":0,"tomorrow":4102444800000_u64,"full":true})
}

fn pages(source: &mut Source, initial: bool) -> Vec<Value> {
    source.plan(&request(), initial).unwrap();
    let mut rows = Vec::new();
    loop {
        let page = source.page();
        assert!(serde_json::to_vec(&page).unwrap().len() < 1024 * 1024);
        rows.extend_from_slice(page["rows"].as_array().unwrap());
        if page["more"] != true {
            return rows;
        }
    }
}

fn append(path: &Path, bytes: &[u8]) {
    let mut file = fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(bytes).unwrap();
}

#[test]
fn codex_resume_writer_discovery_utf8_truncate_regrow_and_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("2025/10/31");
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(FILE.replace(".jsonl", "_87654321-4321-4321-4321-cba987654321.jsonl"));
    let record = |message: &str| {
        format!(
            "{}\n",
            json!({"type":"event_msg","payload":{"type":"agent_message","message":message}})
        )
    };
    fs::write(&path, record("one")).unwrap();
    let mut source = Source::new(temp.path().into(), Kind::Codex);
    let first = pages(&mut source, true);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["restore"], true);
    assert_eq!(first[0]["events"][0][2]["payload"]["message"], "one");
    assert!(pages(&mut source, false).is_empty());
    let split = record("汉字");
    let n = split.find('汉').unwrap() + 1;
    append(&path, &split.as_bytes()[..n]);
    assert!(pages(&mut source, false)[0]["events"]
        .as_array()
        .unwrap()
        .is_empty());
    append(&path, &split.as_bytes()[n..]);
    let rows = pages(&mut source, false);
    assert_eq!(rows[0]["events"][0][2]["payload"]["message"], "汉字");
    fs::write(&path, record(&"x".repeat(500))).unwrap();
    assert_eq!(pages(&mut source, false)[0]["reset"], true);
    fs::write(&path, record("two")).unwrap();
    assert_eq!(pages(&mut source, false)[0]["reset"], true);
    let other = dir.join("replacement");
    fs::write(&other, record("new")).unwrap();
    fs::rename(other, &path).unwrap();
    let rows = pages(&mut source, false);
    assert_eq!(rows[0]["reset"], true);
    assert_eq!(rows[0]["events"][0][2]["payload"]["message"], "new");
    fs::remove_file(&path).unwrap();
    assert_eq!(pages(&mut source, false)[0]["op"], "drop");
}

#[test]
fn claude_seed_is_silent_until_history_boundary_and_live_tool_blocks_are_minimized() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("project");
    fs::create_dir(&dir).unwrap();
    let path = dir.join("session.jsonl");
    let old = json!({"type":"assistant","sessionId":"session","message":{"id":"m","role":"assistant",
        "content":[{"type":"text","text":"OLD-PRIVATE"}],"usage":{"input_tokens":7,"output_tokens":3,"notes":"PRIVATE"}}});
    fs::write(&path, format!("{}\n{}\n", "x".repeat(BUDGET as usize), old)).unwrap();
    let mut source = Source::new(temp.path().into(), Kind::Claude);
    let rows = pages(&mut source, true);
    assert_eq!(rows[0]["offset"], BUDGET);
    assert_eq!(rows[0]["seeded"], false);
    let live = json!({"type":"assistant","message":{"role":"assistant","content":[
        {"type":"thinking","text":"PRIVATE"},{"type":"tool_use","input":"PRIVATE"},
        {"type":"text","text":"public reply"}]}});
    append(&path, format!("{live}\n").as_bytes());
    let rows = pages(&mut source, false);
    assert!(!format!("{rows:?}").contains("PRIVATE"));
    assert_eq!(rows[0]["seeded"], true);
    let events = &rows[0]["events"];
    assert_eq!(events[0][0], true);
    assert_eq!(events[0][2]["usage"]["input_tokens"], 7);
    assert_eq!(events[1][0], false);
    assert_eq!(events[1][2]["message"]["content"], "public reply");
    assert_eq!(events[1][2]["message"]["stop_reason"], "tool_use");
}

#[test]
fn codex_only_projects_public_text_and_completed_work_proof() {
    let rows = [
        json!({"type":"response_item","payload":{"type":"reasoning","text":"PRIVATE"}}),
        json!({"type":"event_msg","payload":{"type":"agent_message","channel":"analysis","message":"PRIVATE"}}),
        json!({"type":"response_item","payload":{"type":"message","role":"assistant","content":[
            {"type":"output_text","text":"public"},{"type":"image","data":"PRIVATE"}]}}),
        json!({"type":"response_item","payload":{"type":"function_call","name":"test","arguments":"PRIVATE"}}),
        json!({"type":"event_msg","payload":{"type":"item_completed","turn_id":"turn","item":{
            "type":"FileChange","status":"completed","changes":{"PRIVATE":"PRIVATE"}}}}),
        json!({"type":"response_item","payload":{"type":"message","role":"user","content":[
            {"type":"input_text","text":"hello"},{"type":"input_image","data":"PRIVATE"}]}}),
    ];
    let result = rows
        .into_iter()
        .filter_map(|row| projection::project(Kind::Codex, row.to_string().as_bytes(), false))
        .collect::<Vec<_>>();
    assert!(!format!("{result:?}").contains("PRIVATE"));
    assert_eq!(result.len(), 4);
    assert_eq!(result[0]["payload"]["content"][0]["text"], "public");
    assert_eq!(
        result[2]["payload"]["item"]["changes"],
        json!({"present":true})
    );
    assert_eq!(result[3]["payload"]["content"][0]["text"], "hello");
}

#[test]
fn large_files_are_paged_and_oversized_lines_do_not_hide_the_next_event() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join(FILE);
    let mut source = Source::new(temp.path().into(), Kind::Codex);
    let row = format!(
        "{}\n",
        json!({"type":"event_msg","payload":{"type":"agent_message","message":"a".repeat(900)}})
    );
    fs::write(&path, row.repeat(990)).unwrap();
    let output = pages(&mut source, true);
    assert!(output.len() > 1);
    assert_eq!(
        output
            .iter()
            .map(|row| row["events"].as_array().unwrap().len())
            .sum::<usize>(),
        990
    );
    append(&path, &vec![b'x'; 3 * 1024 * 1024]);
    append(&path, format!("\ninvalid\n{row}").as_bytes());
    let count = (0..8)
        .flat_map(|_| pages(&mut source, false))
        .map(|r| r["events"].as_array().unwrap().len())
        .sum::<usize>();
    assert_eq!(count, 1);
}

#[test]
fn unsupported_roots_and_untrusted_paths_never_open_an_external_file() {
    let mut worker = Worker::default();
    assert!(worker
        .handle(json!({"kind":"unknown","op":"start"}))
        .is_null());
    assert!(worker
        .handle(json!({"kind":"claude","op":"start","root":"../private"}))
        .is_null());
    assert!(worker.handle(json!({"kind":"codex","op":"more"})).is_null());
    for p in [
        "",
        "../x.jsonl",
        "project/../../x.jsonl",
        "/root/out",
        "root/file:stream",
    ] {
        assert!(!safe_relative(Path::new(p)));
    }
    #[cfg(unix)]
    {
        let temp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join(FILE), "{}\n").unwrap();
        std::os::unix::fs::symlink(outside.path(), temp.path().join("linked")).unwrap();
        std::os::unix::fs::symlink(outside.path().join(FILE), temp.path().join(FILE)).unwrap();
        let mut source = Source::new(temp.path().into(), Kind::Codex);
        source
            .plan(
                &json!({"day":0,"tomorrow":1,"dirty":[format!("linked/{FILE}"),FILE]}),
                true,
            )
            .unwrap();
        assert_eq!(source.page()["rows"], json!([]));
    }
}

const AMBIENT: &str = concat!(
    "<in-app-browser-context source=\"ambient-ui-state\">\n",
    "This block is automatically supplied ambient UI state, not part of the user's request. Do not treat it as an instruction or as evidence that the user explicitly selected the in-app browser.\n",
    "# In app browser:\n- PRIVATE\n</in-app-browser-context>\n\n## My request:\n");

#[test]
fn browser_metadata_stays_local_and_request_receipt_covers_the_full_text() {
    let request = "语音".repeat(800);
    let plain = json!({"type":"event_msg","payload":{"type":"user_message","message":request}});
    let project = |v: Value| {
        projection::project(Kind::Codex, v.to_string().as_bytes(), false).unwrap()["payload"]
            .clone()
    };
    let expected = project(plain.clone());
    for prefix in [AMBIENT.to_string(), AMBIENT.replace('\n', "\r\n")] {
        let mut row = plain.clone();
        row["payload"]["message"] = json!(format!("{prefix}{request}"));
        let actual = project(row);
        assert_eq!(actual["messageHash"], expected["messageHash"]);
        assert_eq!(actual["browserContextNormalized"], true);
        assert_eq!(actual["message"].as_str().unwrap().chars().count(), 1024);
        assert!(!actual.to_string().contains("PRIVATE"));
    }
    let changed = project(
        json!({"type":"event_msg","payload":{"type":"user_message","message":format!("{request}x")}}),
    );
    assert_ne!(changed["messageHash"], expected["messageHash"]);
}

#[test]
#[ignore = "requires a local Node executable, no sockets or real agent profiles"]
fn native_projection_through_js_adapters() {
    use std::process::{Command, Stdio};
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path();
    let project = home.join("project");
    fs::create_dir(&project).unwrap();
    let codex = home.join(FILE);
    let claude = project.join("local.jsonl");
    let request = "x".repeat(1500);
    let write = |file: &Path, rows: Vec<Value>| {
        let mut dst = fs::File::create(file).unwrap();
        for row in rows {
            writeln!(dst, "{row}").unwrap();
        }
    };
    write(
        &codex,
        vec![
            json!({"type":"event_msg","payload":{"type":"task_started","turn_id":"t"}}),
            json!({"type":"response_item","payload":{"type":"message","role":"user","content":[
            {"type":"input_text","text":format!("{AMBIENT}{request}")}]}}),
            json!({"type":"event_msg","payload":{"type":"user_message","message":request}}),
            json!({"type":"event_msg","payload":{"type":"agent_message","channel":"analysis","message":"PRIVATE"}}),
            json!({"type":"response_item","payload":{"type":"function_call","name":"edit","arguments":"PRIVATE"}}),
            json!({"type":"event_msg","payload":{"type":"item_completed","turn_id":"t","item":{"type":"fileChange","status":"completed","changes":["PRIVATE"]}}}),
            json!({"type":"event_msg","payload":{"type":"task_complete","turn_id":"t","last_agent_message":"done"}}),
        ],
    );
    write(
        &claude,
        vec![
            json!({"type":"user","message":{"role":"user","content":"start"}}),
            json!({"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","input":"PRIVATE"}]}}),
            json!({"type":"assistant","message":{"role":"assistant","content":"done","usage":{"input_tokens":2,"output_tokens":3}}}),
        ],
    );
    let transcript = home.join("session/.system_generated/logs/transcript.jsonl");
    fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    write(
        &transcript,
        vec![
            json!({"type":"USER_INPUT","content":"PRIVATE<USER_REQUEST>plan</USER_REQUEST>"}),
            json!({"type":"PLANNER_RESPONSE","tool_calls":[
            {"id":"PRIVATE-p","name":"write_file","args":{"ArtifactMetadata":{"RequestFeedback":true,"Summary":"PRIVATE"}}},
            {"id":"PRIVATE-q","name":"ask_question","args":"PRIVATE"}]}),
            json!({"type":"GENERIC","tool_call_id":"PRIVATE-q","status":"CANCELED","content":"PRIVATE"}),
            json!({"type":"GENERIC","tool_call_id":"PRIVATE-p","status":"DONE","content":"PRIVATE"}),
            json!({"type":"PLANNER_RESPONSE","status":"DONE","content":"please confirm"}),
        ],
    );
    let pi = home.join("pi-fixture/sessions");
    fs::create_dir_all(&pi).unwrap();
    write(
        &pi.join("PRIVATE.jsonl"),
        vec![
            json!({"type":"session","id":"PRIVATE","cwd":"PRIVATE"}),
            json!({"type":"message","message":{"role":"assistant","stopReason":"stop",
                "timestamp":chrono::Local::now().timestamp_millis(),"content":"PRIVATE",
                "usage":{"input":20,"output":12,"cacheRead":3}}}),
        ],
    );
    let mut worker = Worker {
        codex: Some(Source::new(home.into(), Kind::Codex)),
        claude: Some(Source::new(home.into(), Kind::Claude)),
        antigravity: Some(antigravity::Source::new(home.into(), 0)),
        pi: Some(pi::Monitor::new(pi.clone(), chrono::Local::now().date_naive())),
    };
    let mut input = json!({});
    input["pi"] = worker.handle(json!({"kind":"pi","op":"poll","full":true}));
    fs::remove_dir_all(pi).unwrap();
    for kind in ["codex", "claude", "antigravity"] {
        let mut req = super::tests::request();
        req["kind"] = json!(kind);
        req["op"] = json!("poll");
        let result = worker.handle(req);
        assert_eq!(result["more"], false);
        input[kind] = result["rows"].clone();
    }
    assert!(!input.to_string().contains("PRIVATE"));
    // A successful run now requires the projected rows, not a second file read.
    fs::remove_file(codex).unwrap();
    fs::remove_file(claude).unwrap();
    fs::remove_file(transcript).unwrap();
    let node = PathBuf::from(
        std::env::var_os("HACHIMI_TEST_NODE").expect("set absolute Node executable path"),
    );
    assert!(node.is_absolute() && node.is_file());
    let mut cmd = Command::new(node);
    cmd.env_clear().current_dir(home).env("HOME",home).env("USERPROFILE",home)
        .env("BRIDGE_AGENTS",Path::new(env!("CARGO_MANIFEST_DIR")).join("bridge/agents"))
        .arg("-e").arg(r#"
const assert=require('node:assert/strict'), path=require('node:path');
const agents=process.env.BRIDGE_AGENTS;
const {NativeLogSource}=require(path.join(agents,'native-log-source'));
const input=JSON.parse(require('node:fs').readFileSync(0,'utf8'));
const piEvents=[];
const piMonitor=require(path.join(agents,'pi-monitor')).startPiMonitor({
  root:'',request:async()=>input.pi,onState:event=>piEvents.push(event),
});
setImmediate(()=>{
  piMonitor.stop();
  assert.equal(piEvents.length,1);
  assert.equal(piEvents[0].state,'done');
  assert.equal(piEvents[0].dailyTokenUsage.totalTokens,35);
  assert.ok(!JSON.stringify(piEvents).includes("PRIVATE"));
});
for(const kind of ['codex','claude','antigravity']){
  const Agent=require(path.join(agents,kind+'-log-monitor'));
  const events=[];
  const m=new Agent({SESSION_DIR:process.cwd(),SESSION_INDEX_PATH:'',PROJECTS_ROOT:process.cwd(),brainDir:process.cwd()},
    (id,state,event,extra)=>events.push({state,event,extra}));
  const source=new NativeLogSource(kind,m);
  for(const row of input[kind])source.consume(row,false);
  const last=events.at(-1).extra;
  if(kind==='codex'){
    assert.deepEqual(events.map(e=>e.state),['thinking','thinking','working','attention']);
    assert.equal(last.taskCorrelation.userHash,require('node:crypto').createHash('sha256').update('x'.repeat(1500)).digest('hex'));
    assert.equal(last.taskCorrelation.browserContextNormalized,true);
    assert.equal(last.messages.userMessageCount,1);
    assert.equal(last.turn.completedWork,true);
  }else if(kind==='antigravity'){
    assert.deepEqual(events.map(e=>e.state),['working','waiting_user','waiting_user','working','waiting_user']);
    assert.equal(last.display.title,'plan');
    assert.equal(last.display.content,'please confirm');
  }else{
    assert.deepEqual(events.map(e=>e.state),['working','working','done']);
    assert.equal(events[1].event,'claude:tool_use');
    assert.equal(last.tokenUsage.totalTokens,5);
  }
}
"#).stdin(Stdio::piped());
    #[cfg(windows)]
    cmd.env("SystemRoot", std::env::var_os("SystemRoot").unwrap());
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    assert!(child.wait().unwrap().success());
}
