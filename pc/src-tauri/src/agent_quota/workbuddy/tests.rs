use super::*;
#[cfg(target_os = "macos")]
use std::os::unix::{
    fs::{symlink, PermissionsExt},
    net::UnixListener,
};

#[cfg(target_os = "macos")]
#[test]
fn discovery_requires_private_owner_and_unchanged_regular_file() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("fixture");
    let sock = tmp.path().join("test.sock");
    let _listener = UnixListener::bind(&sock).unwrap();
    let bytes =
        serde_json::to_vec(&serde_json::json!({"endpoint":sock,"ticket":"fixture"})).unwrap();
    fs::write(&file, &bytes).unwrap();
    let permissions = |mode| fs::set_permissions(&file, fs::Permissions::from_mode(mode)).unwrap();
    permissions(0o644);
    let read_host = || Host::from_meta(10, &fs::symlink_metadata(&file).unwrap());
    assert!(read_host().is_none());
    permissions(0o600);
    let host = read_host().unwrap();
    assert!(discovery(&file, host).is_ok());
    let link = tmp.path().join("alias");
    symlink(&file, &link).unwrap();
    assert!(discovery(&link, host).is_err());
    let other = tmp.path().join("replaced");
    fs::write(&other, &bytes).unwrap();
    fs::rename(&other, &file).unwrap();
    permissions(0o600);
    assert!(discovery(&file, host).is_err());
    fs::write(&file, vec![b' '; LIMIT as usize + 1]).unwrap();
    assert!(read_host().is_none());
}

#[test]
#[ignore = "requires an already running and logged-in local WorkBuddy personal account"]
fn workbuddy_wbipc_live() {
    use std::time::Instant;
    let rounds = if std::env::var_os("HACHIMI_WBIPC_CHECK_REFRESH").is_some() {
        2
    } else {
        1
    };
    let mut entry = super::super::Entry::new(super::super::native::KEY.into());
    for i in 0..rounds {
        if i != 0 {
            std::thread::sleep(
                entry.fresh_until.saturating_duration_since(Instant::now())
                    + Duration::from_millis(20),
            );
        }
        let start = Instant::now();
        assert!(entry.due(crate::current_timestamp_ms()));
        let value = fetch().expect("WorkBuddy native read");
        let w = &value["windows"][0];
        assert!(value["status"] == "ok" && w["label"] == "套餐基础积分");
        assert!(w["usedPercent"]
            .as_f64()
            .is_some_and(|p| (0.0..=100.0).contains(&p)));
        let dates = w["resetsAt"]
            .as_u64()
            .is_some_and(|ms| ms > crate::current_timestamp_ms());
        let reward = value["detail"]
            .as_str()
            .is_some_and(|s| s.contains("平台奖励积分"));
        let expiry = value["detail"]
            .as_str()
            .is_some_and(|s| s.contains("奖励最近到期"));
        let old = entry.value["observedAt"].as_u64().unwrap_or_default();
        super::super::native::finish(
            &mut entry,
            "workbuddy",
            value,
            crate::current_timestamp_ms(),
        );
        assert!(entry.value["observedAt"]
            .as_u64()
            .is_some_and(|ms| ms > old));
        assert!(!entry.due(crate::current_timestamp_ms()));
        eprintln!(
            "WBIPC #{} elapsed_ms={} base_reset={} reward={} reward_date={} ttl_seconds={}",
            i + 1,
            start.elapsed().as_millis(),
            dates,
            reward,
            expiry,
            super::super::native::WORKBUDDY_TTL
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn reject_unrelated_process_as_service() {
    let this = std::process::id() as libc::pid_t;
    assert!(!service_process(this, this));
    assert!(!service_process(this, 1));
    assert!(!service_process(0, this));
}

#[test]
fn availability_never_suggests_web_login_or_fabricates_credits() {
    let mut reasons = std::collections::BTreeSet::new();
    for err in [
        Error::Offline,
        Error::AmbiguousHost,
        Error::EndpointUnavailable,
        Error::Authentication,
        Error::ServiceDenied,
        Error::Busy,
        Error::NoPlan,
        Error::Timeout,
        Error::Protocol,
    ] {
        let row = unavailable(err);
        assert_eq!(row["status"], "unavailable");
        assert_eq!(row["windows"], serde_json::json!([]));
        assert_eq!(row["source"], "WorkBuddy · 客户端积分");
        let detail = row["detail"].as_str().unwrap();
        assert!(!detail.contains("登录") && !detail.contains("官方用量"));
        assert!(reasons.insert(detail.to_owned()));
    }
}

#[test]
fn endpoint_record_rejects_missing_or_oversized_fields_before_connect() {
    let endpoint = r"\\.\pipe\wbipc-Desktop_02";
    for invalid in [
        serde_json::json!({"endpoint":endpoint}),
        serde_json::json!({"endpoint":endpoint, "ticket":""}),
        serde_json::json!({"endpoint":endpoint, "ticket":"a".repeat(1025)}),
        serde_json::json!({"endpoint":endpoint, "ticket":"fixture", "padding":".".repeat(LIMIT as usize)}),
    ] {
        assert!(parse_discovery(&serde_json::to_vec(&invalid).unwrap()[..]).is_err());
    }
    let record = serde_json::json!({"endpoint":endpoint, "ticket":"fixture"});
    assert_eq!(
        parse_discovery(&serde_json::to_vec(&record).unwrap()[..])
            .unwrap()
            .endpoint,
        endpoint
    );
}
