use super::*;
const NOW: u64 = 1_800_000_000_000;

fn fixture() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    for slot in [1, 2, 3] {
        let dir = t.path().join(slot.to_string());
        fs::create_dir(&dir).unwrap();
        // Opaque fixture bytes prove selection never parses the credential.
        fs::write(dir.join("auth.json"), format!("PRIVATE-{slot}")).unwrap();
    }
    t
}
fn configure(dir: &Path, revision: u64, visible: &[u8]) {
    fs::write(
        dir.join("display-settings.json"),
        json!({"version":1,"revision":revision,"order":[3,2,1],"visible":visible}).to_string(),
    )
    .unwrap();
}
fn limits() -> Value {
    json!({"limit_id":"codex","plan_type":"plus","primary":{"window_minutes":300,"used_percent":0,"resets_at":NOW/1000+3600},
        "secondary":{"window_minutes":10080,"used_percent":100,"resets_at":NOW/1000+36000},
        "email":"PRIVATE-ADDRESS","other":"PRIVATE-DETAIL"})
}

#[test]
fn weekly_only_primary_is_a_complete_reading() {
    let t = fixture();
    let selected = current_at(t.path().to_owned()).unwrap();
    let raw = json!({"limit_id":"codex","primary":{"window_minutes":10080,
        "used_percent":27,"resets_at":NOW/1000+604800},"secondary":null});
    let row = finish(&selected, current_at(t.path().to_owned()), Ok(raw), NOW);
    assert_eq!(row["status"], "ok");
    assert_eq!(
        row["windows"],
        json!([{"label":"7 天","usedPercent":27.0,"resetsAt":NOW+604800000}])
    );
}

#[test]
fn explicit_settings_order_is_respected_without_opening_credentials_or_merging_users() {
    let t = fixture();
    let dir = t.path();
    assert!(managed(dir).unwrap().is_none());
    configure(dir, 1, &[1, 2]);
    let first = managed(dir).unwrap().unwrap();
    assert_eq!(first.slot, Some(2));
    assert_eq!(first.count, 2);
    assert!(!first.key().contains("PRIVATE"));
    let out = finish(
        &first,
        Ok(managed(dir).unwrap().unwrap()),
        Ok(limits()),
        NOW,
    );
    assert!(!out.to_string().contains("PRIVATE"));
    assert_eq!(out["source"], "Codex 看板账号 2");
    assert_eq!(out["plan"], "Plus");
    assert_eq!(out["windows"][0]["label"], "5 小时");
    assert_eq!(out["windows"][0]["usedPercent"], 0.0);
    assert_eq!(out["windows"][1]["label"], "7 天");
    assert_eq!(out["windows"][1]["usedPercent"], 100.0);
    assert_eq!(out["windows"][0]["resetsAt"], NOW + 3600000);
    configure(dir, 2, &[1]);
    let next = managed(dir).unwrap().unwrap();
    assert_ne!(first.key(), next.key());
    assert_eq!(next.slot, Some(1));
    assert_ne!(finish(&first, Ok(next), Ok(limits()), NOW)["status"], "ok");
    configure(dir, 3, &[]);
    assert!(managed(dir).is_err());
    fs::write(dir.join("display-settings.json"), "bad").unwrap();
    assert!(managed(dir).is_err());
}

#[test]
fn credential_replacement_or_removal_discards_inflight_data() {
    let t = fixture();
    configure(t.path(), 2, &[2]);
    let source = managed(t.path()).unwrap().unwrap();
    let auth = source.root.join("auth.json");
    fs::write(&auth, "PRIVATE-new-identity").unwrap();
    let after = managed(t.path()).unwrap().unwrap();
    assert_ne!(source.key(), after.key());
    assert_ne!(
        finish(&source, Ok(after), Ok(limits()), NOW)["status"],
        "ok"
    );
    fs::remove_file(auth).unwrap();
    assert!(managed(t.path()).is_err());
}

#[test]
fn arbitrary_plan_errors_wrong_bucket_expired_and_out_of_range_windows_are_rejected() {
    let t = fixture();
    configure(t.path(), 1, &[3]);
    let selected = managed(t.path()).unwrap().unwrap();
    let run = |raw| finish(&selected, Ok(managed(t.path()).unwrap().unwrap()), raw, NOW);
    assert!(!run(Err("PRIVATE".into())).to_string().contains("PRIVATE"));
    let mut v = limits();
    v["plan_type"] = json!("PRIVATE");
    v["primary"]["resets_at"] = json!(NOW / 1000);
    let out = run(Ok(v.clone()));
    assert!(out["plan"].is_null());
    assert_eq!(out["windows"].as_array().unwrap().len(), 1);
    v["secondary"]["used_percent"] = json!(-1);
    assert_ne!(run(Ok(v))["status"], "ok");
    let mut wrong = limits();
    wrong["limit_id"] = json!("other");
    assert_ne!(run(Ok(wrong))["status"], "ok");
}

#[cfg(unix)]
#[test]
fn redirected_account_slots_are_refused() {
    let t = fixture();
    configure(t.path(), 1, &[1]);
    let auth = t.path().join("1/auth.json");
    fs::remove_file(&auth).unwrap();
    std::os::unix::fs::symlink(t.path().join("2/auth.json"), auth).unwrap();
    assert!(managed(t.path()).is_err());
}

#[test]
fn current_cli_cache_tracks_backend_and_login_metadata_only() {
    let t = tempfile::tempdir().unwrap();
    let read = || current_at(t.path().to_owned()).unwrap();
    let keychain = read();
    assert_eq!(keychain.slot, None);
    assert!(keychain.detail().contains("切换"));
    fs::write(t.path().join("auth.json"), "PRIVATE-opaque-credential").unwrap();
    let first = read();
    assert_ne!(first.key(), keychain.key());
    fs::write(t.path().join("config.toml"), "PRIVATE-backend").unwrap();
    let changed = read();
    assert_ne!(first.key(), changed.key());
    assert_ne!(
        finish(&first, Ok(changed), Ok(limits()), NOW)["status"],
        "ok"
    );
    let value = finish(&read(), Ok(read()), Ok(limits()), NOW);
    assert_eq!(value["source"], "Codex CLI");
    assert!(!value.to_string().contains("PRIVATE"));
}

#[test]
#[ignore = "read-only query of the already selected Codex account, no credentials or values logged"]
fn selected_quota_smoke() {
    let key = cache_key();
    let row = read();
    let count = row["windows"].as_array().map_or(0, Vec::len);
    let ok = row["status"] == "ok" && count > 0 && key == cache_key();
    eprintln!("codex ok={ok} valid_windows={count}");
    if !ok {
        assert_ne!(row["status"], "unavailable", "{}", row["detail"]);
    }
    assert!(ok);
}
