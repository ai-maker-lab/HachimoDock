use super::*;
use chrono::{Duration, TimeZone};
use std::io::Write;

fn noon() -> DateTime<Local> {
    Local
        .from_local_datetime(&Local::now().date_naive().and_hms_opt(12, 0, 0).unwrap())
        .earliest()
        .unwrap()
}

fn pass(m: &mut Monitor, now: DateTime<Local>, request: Value) -> Value {
    m.plan(&request, &now).unwrap();
    for _ in 0..100 {
        let out = m.page(&now).unwrap();
        assert!(!out.to_string().contains("PRIVATE"));
        if out["more"] == false {
            return out;
        }
        assert_eq!(out["rows"], json!([]));
    }
    panic!("unbounded Pi scan")
}

fn header(id: &str) -> String {
    format!(
        "{}\n",
        json!({"type":"session","id":id,"cwd":"PRIVATE directory"})
    )
}

fn message(at: DateTime<Local>, role: &str, stop: &str, usage: Value) -> String {
    format!(
        "{}\n",
        json!({"type":"message","timestamp":at.to_rfc3339(),"message":{
            "role":role,"stopReason":stop,"usage":usage,"content":"PRIVATE 文字","details":{"key":"PRIVATE"}
        }})
    )
}

#[test]
fn pi_state_is_private_works_incrementally_and_retires_once() {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("PRIVATE project");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("PRIVATE.jsonl");
    let now = noon();
    let mut m = Monitor::new(home.path().into(), now.date_naive());
    let dirty = json!({"dirty":["PRIVATE project/PRIVATE.jsonl"]});
    let user = message(now, "user", "", json!({"totalTokens":900}));
    let mut log = fs::File::create(&path).unwrap();
    log.write_all(header("PRIVATE identity").as_bytes())
        .unwrap();
    let split = user.find('文').unwrap() + 1;
    log.write_all(&user.as_bytes()[..split]).unwrap();
    let first = pass(&mut m, now, json!({}));
    assert_eq!(first["baseline"], true);
    assert_eq!(first["rows"], json!([]));
    log.write_all(&user.as_bytes()[split..]).unwrap();
    let start = pass(&mut m, now, dirty.clone());
    assert_eq!(start["rows"][0]["state"], "working");
    assert_eq!(start["usage"]["totalTokens"], 0);
    let id = start["rows"][0]["session_id"].as_str().unwrap();
    assert!(id.starts_with("pi-"));
    let tool = message(
        now,
        "assistant",
        "toolUse",
        json!({"input":11,"output":12,"cacheRead":3,"cacheWrite":4}),
    );
    log.write_all(tool.as_bytes()).unwrap();
    let progress = pass(&mut m, now, dirty.clone());
    assert_eq!(progress["rows"][0]["session_id"], id);
    assert_eq!(progress["rows"][0]["event"], "pi_tool_call");
    assert_eq!(progress["usage"]["totalTokens"], 30);
    assert_eq!(progress["usage"]["cachedInputTokens"], 3);
    assert_eq!(progress["usage"]["cacheCreationInputTokens"], 4);
    assert_eq!(pass(&mut m, now, dirty.clone())["rows"], json!([]));
    let done = message(
        now,
        "assistant",
        "stop",
        json!({"totalTokens":100,"input":4,"output":5}),
    );
    log.write_all(done.as_bytes()).unwrap();
    let finished = pass(&mut m, now, dirty.clone());
    assert_eq!(finished["rows"][0]["state"], "done");
    assert_eq!(finished["usage"]["totalTokens"], 130);
    assert_eq!(
        pass(&mut m, now + Duration::seconds(30), dirty.clone())["rows"],
        json!([])
    );
    let retired = pass(&mut m, now + Duration::seconds(60), dirty.clone());
    assert_eq!(retired["rows"][0]["state"], "idle");
    assert_eq!(
        pass(&mut m, now + Duration::seconds(70), dirty)["rows"],
        json!([])
    );
}

#[test]
fn pi_tokens_count_all_sessions_once_and_reset_at_local_midnight() {
    let home = tempfile::tempdir().unwrap();
    let now = noon();
    let mut m = Monitor::new(home.path().into(), now.date_naive());
    let prior = message(
        now - Duration::days(1),
        "assistant",
        "stop",
        json!({"totalTokens":99}),
    );
    let stale = message(
        now - Duration::hours(1),
        "assistant",
        "stop",
        json!({"totalTokens":20}),
    );
    for (name, id) in [
        ("a", "PRIVATE alpha"),
        ("copy", "PRIVATE alpha"),
        ("b", "PRIVATE beta"),
    ] {
        let text = header(id) + &prior + &stale;
        fs::write(home.path().join(format!("{name}.jsonl")), text).unwrap();
    }
    let current = pass(&mut m, now, json!({}));
    assert_eq!(current["usage"]["totalTokens"], 40);
    assert_eq!(current["rows"], json!([]));
    let tomorrow = now + Duration::days(1);
    let file = home.path().join("a.jsonl");
    fs::write(
        &file,
        header("PRIVATE alpha") + &message(tomorrow, "assistant", "stop", json!({"totalTokens":4})),
    )
    .unwrap();
    fs::File::options()
        .write(true)
        .open(file)
        .unwrap()
        .set_modified(tomorrow.into())
        .unwrap();
    let next = pass(&mut m, tomorrow, json!({}));
    assert_eq!(next["baseline"], true);
    assert_eq!(next["usage"]["totalTokens"], 4);
    assert_eq!(next["rows"][0]["state"], "done");
}

#[test]
fn pi_pages_and_rotation_do_not_double_count_or_leak_text() {
    let dir = tempfile::tempdir().unwrap();
    let now = noon();
    let mut m = Monitor::new(dir.path().into(), now.date_naive());
    let file = dir.path().join("test.jsonl");
    let first = header("PRIVATE") + &message(now, "assistant", "stop", json!({"totalTokens":11}));
    fs::write(
        &file,
        format!(
            "{}{}\n{}",
            first,
            "x".repeat(BUDGET as usize),
            message(now, "assistant", "error", json!({"totalTokens":7}))
        ),
    )
    .unwrap();
    m.plan(&json!({}), &now).unwrap();
    assert_eq!(m.page(&now).unwrap()["more"], true);
    let finish = m.page(&now).unwrap();
    assert_eq!(finish["rows"][0]["state"], "error");
    assert_eq!(finish["usage"]["totalTokens"], 18);
    fs::write(
        &file,
        header("PRIVATE") + &message(now, "user", "", Value::Null),
    )
    .unwrap();
    let changed = pass(&mut m, now, json!({"full":true}));
    assert_eq!(changed["usage"]["totalTokens"], 0);
    assert_eq!(changed["rows"][0]["state"], "working");
    fs::remove_file(file).unwrap();
    assert_eq!(
        pass(&mut m, now, json!({"full":true}))["rows"][0]["state"],
        "idle"
    );
}

#[test]
fn pi_errors_and_invalid_entries_are_not_prompts_or_tokens() {
    let tool_error = json!({"type":"message","message":{"timestamp":123,"role":"toolResult","isError":true,"details":"PRIVATE"}});
    assert_eq!(project(&tool_error).unwrap()["state"], "working");
    let aborted = json!({"type":"message","message":{"timestamp":234,"role":"assistant","stopReason":"aborted","errorMessage":"PRIVATE"}});
    assert_eq!(project(&aborted).unwrap()["state"], "idle");
    assert!(
        project(&json!({"type":"message","message":{"timestamp":123,"role":"system"}})).is_none()
    );
    assert!(project(&json!({"type":"message","message":{"role":"user"}})).is_none());
    assert!(tokens(&json!({"input":-1})).is_none());
    assert!(tokens(&json!({"totalTokens":crate::JSON_SAFE_INTEGER_MAX+1})).is_none());
}

#[test]
fn pi_rejects_untrusted_dirty_paths_and_symlinks() {
    let home = tempfile::tempdir().unwrap();
    let now = noon();
    let dir = home.path().join("sessions");
    fs::create_dir_all(dir.join("project/nested")).unwrap();
    let outside = home.path().join("outside.jsonl");
    fs::write(
        &outside,
        header("PRIVATE") + &message(now, "assistant", "stop", json!({"totalTokens":11})),
    )
    .unwrap();
    fs::copy(&outside, dir.join("project/nested/log.jsonl")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside, dir.join("link.jsonl")).unwrap();
        std::os::unix::fs::symlink(home.path(), dir.join("linked")).unwrap();
    }
    let mut m = Monitor::new(dir, now.date_naive());
    assert_eq!(pass(&mut m, now, json!({}))["rows"], json!([]));
    let test = pass(
        &mut m,
        now,
        json!({"dirty":[outside,"../outside.jsonl","link.jsonl","project/nested/log.jsonl","linked/outside.jsonl"]}),
    );
    assert_eq!(test["usage"]["totalTokens"], 0);
    assert_eq!(test["rows"], json!([]));
}

#[test]
fn pi_newest_session_retires_the_previous_card() {
    let home = tempfile::tempdir().unwrap();
    let now = noon();
    let mut monitor = Monitor::new(home.path().into(), now.date_naive());
    fs::write(
        home.path().join("a.jsonl"),
        header("PRIVATE A") + &message(now, "user", "", Value::Null),
    )
    .unwrap();
    let first = pass(&mut monitor, now, json!({}));
    let later = now + Duration::seconds(1);
    fs::write(
        home.path().join("b.jsonl"),
        header("PRIVATE B") + &message(later, "user", "", Value::Null),
    )
    .unwrap();
    let second = pass(&mut monitor, later, json!({"dirty":["b.jsonl"]}));
    assert_eq!(
        second["rows"][0]["session_id"],
        first["rows"][0]["session_id"]
    );
    assert_eq!(second["rows"][0]["state"], "idle");
    assert_ne!(
        second["rows"][1]["session_id"],
        first["rows"][0]["session_id"]
    );
    assert_eq!(second["rows"][1]["state"], "working");
}
