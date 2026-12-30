use super::*;
use std::io::Write;

fn transcript(dir: &Path, name: &str) -> PathBuf {
    let folder = dir.join(name).join(".system_generated").join("logs");
    fs::create_dir_all(&folder).unwrap();
    folder.join("transcript.jsonl")
}
fn append(path: &Path, bytes: &[u8]) {
    fs::OpenOptions::new()
        .append(true)
        .open(path)
        .unwrap()
        .write_all(bytes)
        .unwrap();
}
fn poll(source: &mut Source, start: bool) -> Vec<Value> {
    source.discover(start);
    let mut rows = vec![];
    loop {
        let page = source.page().unwrap();
        assert!(page.to_string().len() < 1024 * 1024);
        rows.extend_from_slice(page["rows"].as_array().unwrap());
        if page["more"] == false {
            return rows;
        }
    }
}
fn input(s: &str) -> String {
    format!("{}\n", json!({"type":"USER_INPUT","content":s}))
}

#[test]
fn overlap_survives_identical_replies_split_utf8_trim_truncate_and_rotation() {
    let temp = tempfile::tempdir().unwrap();
    let path = transcript(temp.path(), "session");
    let mut source = Source::new(temp.path().into(), 0);
    let reply = format!(
        "{}\n",
        json!({"type":"PLANNER_RESPONSE","status":"DONE","content":"same"})
    );
    fs::write(&path, format!("{}{reply}", input("old"))).unwrap();
    assert_eq!(poll(&mut source, true)[0]["history"], true);
    assert!(poll(&mut source, false).is_empty());
    let next = format!("{}{reply}", input("第二轮"));
    let cut = next.find('二').unwrap() + 1;
    append(&path, &next.as_bytes()[..cut]);
    assert_eq!(poll(&mut source, false)[0]["events"], json!([]));
    append(&path, &next.as_bytes()[cut..]);
    let rows = poll(&mut source, false);
    assert_eq!(rows[0]["events"].as_array().unwrap().len(), 2);
    assert_eq!(rows[0]["events"][0]["content"], "第二轮");
    fs::write(&path, format!("{reply}{}", input("new"))).unwrap();
    let rows = poll(&mut source, false);
    assert_eq!(rows[0]["events"].as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["events"][0]["content"], "new");
    // Force a distinct version on filesystems with coarse timestamps.
    fs::write(&path, format!("{reply}{}", input("alt"))).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000))
        .unwrap();
    assert_eq!(poll(&mut source, false)[0]["events"][0]["content"], "alt");
    fs::write(&path, []).unwrap();
    assert_eq!(poll(&mut source, false)[0]["events"], json!([]));
    fs::remove_file(&path).unwrap();
    assert!(poll(&mut source, false).is_empty());
    fs::write(&path, format!("{}{reply}", input("alt"))).unwrap();
    let rows = poll(&mut source, false);
    assert_eq!(rows[0]["events"].as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["events"][0]["content"], "same");
}

#[test]
fn limited_discovery_keeps_all_bootstrap_pages_silent_and_refuses_symlinks() {
    let temp = tempfile::tempdir().unwrap();
    let mut source = Source::new(temp.path().into(), 0);
    for i in 0..20 {
        fs::write(transcript(temp.path(), &format!("s-{i}")), input("history")).unwrap();
    }
    fs::write(transcript(temp.path(), "bad.name"), input("PRIVATE")).unwrap();
    #[cfg(unix)]
    {
        let linked = transcript(temp.path(), "linked");
        std::os::unix::fs::symlink(transcript(temp.path(), "bad.name"), linked).unwrap();
    }
    let rows = poll(&mut source, true);
    assert_eq!(rows.len(), 16);
    assert!(rows.iter().all(|r| r["history"] == true));
    assert!(!format!("{rows:?}").contains("PRIVATE"));
    assert!(poll(&mut source, false).is_empty());
    assert_eq!(source.tracked.len(), 16);
    let large = format!("{}{}", input("ignored"), input("tail").repeat(260));
    assert_eq!(lines(large.as_bytes(), false).len(), 256);
    assert_eq!(
        lines(b"partial\nsecond\nlast", true),
        [b"second".as_slice()]
    );
}

#[test]
fn projections_keep_approval_and_parallel_matching_without_tool_arguments_or_reasoning() {
    let records = [
        json!({"type":"USER_INPUT","content":"PRIVATE<USER_REQUEST>标题</USER_REQUEST>PRIVATE"}),
        json!({"type":"PLANNER_RESPONSE","thinking":"PRIVATE"}),
        json!({"type":"PLANNER_RESPONSE","content":"PRIVATE","tool_calls":[
            {"id":"PRIVATE-ID","name":"write_file","args":{"ArtifactMetadata":"{\"RequestFeedback\":true,\"Summary\":\"PRIVATE\"}"}},
            {"id":"PRIVATE-Q","name":"ask_question","args":"PRIVATE"}]}),
        json!({"type":"GENERIC","status":"FAILED","tool_result":{"tool_call_id":"PRIVATE-ID","content":"PRIVATE"}}),
        json!({"type":"ERROR_MESSAGE","content":"PRIVATE"}),
        json!({"type":"PLANNER_RESPONSE","status":"DONE","content":"读".repeat(500)}),
    ];
    let out = records
        .iter()
        .map(|r| projection::project(r.to_string().as_bytes()).unwrap())
        .collect::<Vec<_>>();
    assert!(!format!("{out:?}").contains("PRIVATE"));
    assert_eq!(out[0]["content"], "标题");
    assert_eq!(out[1]["thinking"], true);
    assert_eq!(out[2]["tool_calls"][0]["feedback"], true);
    assert_eq!(out[2]["tool_calls"][0]["id"], out[3]["tool_call_id"]);
    assert_ne!(out[2]["tool_calls"][1]["id"], out[3]["tool_call_id"]);
    assert_eq!(out[5]["content"].as_str().unwrap().len(), 381);
}
