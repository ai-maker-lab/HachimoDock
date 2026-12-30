use super::*;
const NOW: u64 = 1_800_000_000_000;

fn payload() -> String {
    json!({
        "session_id":"PRIVATE-session","workspace":{"current_dir":"PRIVATE-path"},
        "context_window":{"used_percentage":99},"prompt":"PRIVATE-prompt",
        "rate_limits":{
            "five_hour":{"used_percentage":0,"resets_at":NOW/1000+1800},
            "seven_day":{"used_percentage":99.75,"resets_at":NOW/1000+3600},
            "spend_limit":{"used_percentage":33,"name":"PRIVATE-billing"}
        }
    })
    .to_string()
}

#[test]
fn statusline_projection_is_atomic_numeric_and_never_writes_the_incoming_context() {
    let t = tempfile::tempdir().unwrap();
    assert!(directory(t.path(), false).is_none());
    let data = sample(payload().as_bytes(), NOW);
    assert_eq!(summary(&data), "Claude Code · 5h 已用 0.0% · 7d 已用 99.8%");
    save(t.path(), &data).unwrap();
    let path = directory(t.path(), false).unwrap().join(FILENAME);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.len() < SNAPSHOT_LIMIT as usize);
    assert!(!text.contains("PRIVATE") && !text.contains("spend_limit"));
    let out = project(load(t.path()), NOW);
    assert_eq!(out["source"], SOURCE);
    assert_eq!(out["windows"].as_array().unwrap().len(), 2);
    assert_eq!(out["windows"][0]["usedPercent"], 0.0);
    assert_eq!(out["windows"][1]["usedPercent"], 99.75);
    assert_eq!(out["windows"][0]["resetsAt"], NOW + 1800 * 1000);
    assert!(!out.to_string().contains("PRIVATE"));
    assert_eq!(project(load(t.path()), NOW + STALE_MS)["status"], "stale");
    assert_ne!(project(load(t.path()), NOW + EXPIRE_MS)["status"], "ok");
    assert_ne!(project(load(t.path()), NOW - 1)["status"], "ok");
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    let absent = sample(
        br#"{"context_window":{"used_percentage":20}}"#.as_slice(),
        NOW + 3000,
    );
    save(t.path(), &absent).unwrap();
    assert_ne!(project(load(t.path()), NOW + 3000)["status"], "ok");
}

#[test]
fn missing_invalid_expired_and_oversized_inputs_do_not_create_phantom_quota() {
    for text in [
        "malformed".to_string(),
        payload() + &" ".repeat(INPUT_LIMIT as usize),
        json!({"rate_limits":{"five_hour":{"used_percentage":110}}}).to_string(),
        json!({"rate_limits":{"five_hour":{"used_percentage":-1}}}).to_string(),
        json!({"rate_limits":{"seven_day":{"used_percentage":20,"resets_at":u64::MAX}}})
            .to_string(),
        json!({"rate_limits":{"five_hour":{"used_percentage":5,"resets_at":NOW/1000}}}).to_string(),
    ] {
        let empty = sample(text.as_bytes(), NOW);
        assert_eq!(summary(&empty), "Claude Code");
        assert_ne!(project(Some(empty), NOW)["status"], "ok");
    }
    let valid = json!({"rate_limits":{"five_hour":{"used_percentage":100,"resets_at":NOW/1000+3}}})
        .to_string();
    let s = sample(valid.as_bytes(), NOW);
    assert_eq!(summary(&s), "Claude Code · 5h 已用 100.0%");
    assert_ne!(project(Some(s), NOW + 3000)["status"], "ok");
}

#[test]
fn corrupted_and_oversized_disk_data_are_rejected() {
    let t = tempfile::tempdir().unwrap();
    save(t.path(), &sample(payload().as_bytes(), NOW)).unwrap();
    let path = directory(t.path(), false).unwrap().join(FILENAME);
    fs::write(
        &path,
        br#"{"version":1,"observed_ms":1800000000000,"session":"PRIVATE"}"#,
    )
    .unwrap();
    assert!(load(t.path()).is_none());
    fs::write(&path, vec![b'x'; SNAPSHOT_LIMIT as usize + 1]).unwrap();
    assert!(load(t.path()).is_none());
}

#[cfg(unix)]
#[test]
fn links_to_other_profiles_or_files_are_never_read_or_replaced() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let sample = sample(payload().as_bytes(), NOW);
    symlink(outside.path(), t.path().join(".claw-pet")).unwrap();
    assert!(save(t.path(), &sample).is_none());
    assert!(load(t.path()).is_none());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    fs::remove_file(t.path().join(".claw-pet")).unwrap();
    let target = outside.path().join("untouched");
    fs::write(&target, "PRIVATE").unwrap();
    let path = directory(t.path(), true).unwrap().join(FILENAME);
    symlink(&target, &path).unwrap();
    assert!(save(t.path(), &sample).is_none());
    assert!(load(t.path()).is_none());
    fs::remove_file(&path).unwrap();
    fs::hard_link(&target, &path).unwrap();
    assert!(save(t.path(), &sample).is_none());
    assert!(load(t.path()).is_none());
    assert_eq!(fs::read_to_string(target).unwrap(), "PRIVATE");
}
