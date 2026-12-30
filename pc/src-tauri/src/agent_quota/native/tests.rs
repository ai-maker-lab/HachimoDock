use super::*;

#[test]
fn signed_wallet_precision_and_limits() {
    for (raw, expected) in [
        ("0E-16", "0.00"),
        ("-0.00", "0.00"),
        ("+2.5e-3", "0.0025"),
        ("1.20E+2", "120.00"),
        ("-0.003", "-0.003"),
        ("0.000000001", "<0.01"),
        ("12.000000009", "12.00000000…"),
    ] {
        assert_eq!(amount(raw).as_deref(), Some(expected));
    }
    for bad in [
        "", "--1", "1.0.0", "−2", "1.", "NaN", "0x2", "1e99", "1e-100", "5元", "3.0\n",
    ] {
        assert!(amount(bad).is_none());
    }
}
#[test]
fn independent_wallets_no_totals_or_identity() {
    let mut body = json!({"status":"ready","value":[{"currency":"CNY","balance":"0E-16"},{"currency":"USD","balance":"2.750"}],"bonusWallets":[{"currency":"CNY","balance":"4.90"}],"email":"private"});
    let row = wallet(&body).unwrap();
    assert_eq!(row["status"], "balance");
    assert_eq!(
        row["detail"],
        "充值余额 0.00 元 · 充值余额 2.75 美元 · 赠金 4.90 元"
    );
    assert_eq!(row["windows"], json!([]));
    assert!(!row.to_string().contains("private"));
    body["value"][0]["currency"] = json!("EUR");
    assert!(wallet(&body).is_none());
    for invalid in [
        json!({"status":"failed"}),
        json!({"status":"ready","value":[],"bonusWallets":[]}),
    ] {
        assert!(wallet(&invalid).is_none());
    }
}
#[test]
fn only_verified_followed_agents_with_native_source() {
    let dsh = "deepseek-harness";
    let mut agents = vec![
        "codex".into(),
        "antigravity".into(),
        "claude-code".into(),
        dsh.into(),
    ];
    let mut choices = sources::Choices::new();
    assert!(eligible(&agents, Some(&choices), |_| true).is_empty());
    agents.remove(0);
    assert!(eligible(&agents, None, |_| true).is_empty());
    assert!(eligible(&agents, Some(&choices), |_| false).is_empty());
    assert_eq!(eligible(&agents, Some(&choices), |_| true), [dsh]);
    for src in ["off", "api", "unrecognized"] {
        choices.insert(dsh.into(), src.into());
        assert!(eligible(&agents, Some(&choices), |_| true).is_empty());
    }
}

#[test]
fn minimax_queries_only_detected_native_clients_in_the_first_three_slots() {
    let mut queue = ["codex", "antigravity", "claude-code", "minimax"].map(String::from);
    let mut prefs = sources::Choices::new();
    let no_probe = |id: &str| -> bool { panic!("unexpected client probe for {id}") };
    assert!(eligible(&queue, Some(&prefs), no_probe).is_empty());
    queue.swap(2, 3);
    assert!(eligible(&queue, None, no_probe).is_empty());
    assert!(eligible(&queue, Some(&prefs), |_| false).is_empty());
    let selected = eligible(&queue, Some(&prefs), |_| true);
    if cfg!(any(target_os = "macos", windows)) {
        assert_eq!(selected, ["minimax"]);
    } else {
        assert!(selected.is_empty());
    }
    prefs.insert("minimax".into(), "off".into());
    assert!(eligible(&queue, Some(&prefs), no_probe).is_empty());
}

#[test]
fn minimax_refreshes_at_the_first_countdown_even_before_cache_expiry() {
    let mut entry = Entry::new(KEY.into());
    let t = 1_800_000_000_000_u64;
    let sample = json!({
        "status":"ok", "source":"MiniMax Code", "observedAt":t,
        "windows":[
            {"label":"5 小时","usedPercent":25.0,"resetsAt":t+15_000},
            {"label":"每周","usedPercent":40.0,"resetsAt":t+90_000}
        ]
    });
    finish(&mut entry, "minimax", sample.clone(), t);
    assert!(!entry.due(t + 14_999));
    assert!(entry.begin_if_due(KEY.into(), t + 15_000).is_some());
    assert!(!entry.due(t + 15_001));
    finish(&mut entry, "minimax", sample.clone(), t + 15_001);
    assert_eq!(entry.value["windows"], json!([sample["windows"][1]]));
    assert!(!entry.due(t + 89_999));
    assert!(entry.due(t + 90_000));
    finish(&mut entry, "minimax", sample, t + 90_000);
    assert_eq!(entry.value["status"], "unavailable");
    assert_eq!(entry.value["windows"], json!([]));
    assert!(entry.value["observedAt"].is_null());
}

#[test]
fn minimax_discards_both_plan_and_credit_readings_on_account_loss() {
    let missing = super::super::unavailable("MiniMax Code", "账号状态已变化");
    for sample in [
        json!({"status":"ok","windows":[{"label":"5 小时","usedPercent":25.0}]}),
        json!({"status":"balance","detail":"可用积分 135","windows":[]}),
    ] {
        let mut entry = Entry::new(KEY.into());
        let before = Instant::now();
        finish(&mut entry, "minimax", sample.clone(), 1_000);
        assert_eq!(entry.value["status"], sample["status"]);
        assert!(entry.fresh_until >= before + Duration::from_secs(120));
        assert!(entry.fresh_until <= Instant::now() + Duration::from_secs(120));
        let retry = Instant::now();
        finish(&mut entry, "minimax", missing.clone(), 121_000);
        assert_eq!(entry.value, missing);
        assert!(entry.fresh_until >= retry + Duration::from_secs(5));
        assert!(entry.fresh_until <= Instant::now() + Duration::from_secs(5));
    }
}

#[test]
fn native_survives_webview_release_but_not_provider_reset() {
    let mut cache = std::collections::HashMap::new();
    cache.insert("workbuddy".into(), Entry::new(KEY.into()));
    cache.insert("codex".into(), Entry::new("native".into()));
    super::super::retire(&mut cache, &[], &[], true);
    assert_eq!(cache.len(), 1);
    let entry = cache.get_mut("workbuddy").unwrap();
    let missing = super::super::unavailable("", "unavailable");
    let t = 1_000;
    let sample = json!({"status":"ok","observedAt":t,"windows":[{"usedPercent":10.0}]});
    finish(entry, "workbuddy", sample.clone(), t);
    assert!(!entry.due(t + 20_000));
    assert!(
        entry
            .fresh_until
            .saturating_duration_since(Instant::now())
            .as_secs()
            >= 179
    );
    finish(entry, "workbuddy", missing.clone(), t + 20000);
    assert_eq!(entry.value["status"], "unavailable");
    assert_eq!(entry.value["windows"], json!([]));
    assert!(entry.value["observedAt"].is_null());
    assert_eq!(entry.failures, 1);
    finish(entry, "workbuddy", missing.clone(), t + 80000);
    assert!(
        entry
            .fresh_until
            .saturating_duration_since(Instant::now())
            .as_secs()
            >= 119
    );
    finish(entry, "workbuddy", sample, t);
    assert_eq!(entry.failures, 0);
    entry.value["windows"][0]["resetsAt"] = json!(t + 50);
    assert!(entry.due(t + 50));
    finish(
        entry,
        "deepseek-harness",
        json!({"status":"balance","detail":"old","windows":[]}),
        t,
    );
    finish(entry, "deepseek-harness", missing, t + 1);
    assert_eq!(entry.value["status"], "unavailable");
    assert!(!entry.value.to_string().contains("old"));
}

#[test]
#[ignore = "requires local managed Harness bridge and an already signed-in account"]
fn deepseek_wallet_smoke() {
    assert!(
        crate::dsh_auth::load("wallet").is_ok(),
        "wallet capability unavailable"
    );
    let body = crate::dsh_auth::account_balance().expect("managed account service unavailable");
    let row = wallet(&body).expect("no validated balance");
    assert!(row["status"] == "balance" && row["windows"] == json!([]));
}

#[test]
fn deepseek_launch_reconnect_and_exit_drop_stale_tickets_without_assuming_logout() {
    let id = "deepseek-harness";
    let rev = |pid, stamp: &str| Revision::Dsh {
        pid,
        stamp: Some(stamp.into()),
    };
    let mut entry = Entry::new(KEY.into());
    assert!(reconcile(&mut entry, rev(Some(0), "previous")));
    let offline = waiting(id, &entry.revision).unwrap();
    assert_eq!(offline["detail"], "等待 DeepSeek 启动");
    assert_eq!(offline["waitingForClient"], true);
    assert!(waiting(id, &rev(None, "unknown")).is_none());
    assert!(reconcile(&mut entry, rev(Some(41), "previous")));
    assert!(waiting(id, &entry.revision).is_none());
    let ticket = entry.begin_if_due(KEY.into(), 1).unwrap();
    assert!(!reconcile(&mut entry, rev(Some(41), "previous")));
    assert!(entry.owns(&ticket));
    assert!(reconcile(&mut entry, rev(Some(41), "reconnected")));
    assert!(!entry.owns(&ticket));
    assert!(entry.due(2));
    finish(
        &mut entry,
        id,
        json!({"status":"balance","detail":"previous","windows":[]}),
        3,
    );
    assert!(!entry.due(4));
    assert!(reconcile(&mut entry, rev(Some(72), "reconnected")));
    assert!(entry.due(5) && entry.value["detail"].is_null());
    assert!(reconcile(&mut entry, rev(Some(0), "reconnected")));
    assert!(waiting(id, &entry.revision).is_some());
}

#[test]
fn desktop_waits_only_on_confirmed_absence_and_retries_on_window_restore() {
    for id in ["mimocode", "doubao-work"] {
        let mut e = Entry::new(KEY.into());
        assert!(waiting(id, &Revision::Window(None)).is_none());
        assert!(waiting(id, &Revision::Window(Some((0, 0)))).is_some());
        assert!(reconcile(&mut e, Revision::Window(Some((42, 0)))));
        assert!(waiting(id, &e.revision).is_none());
        finish(&mut e, id, super::super::unavailable("", "no window"), 1);
        assert!(!e.due(2));
        assert!(reconcile(&mut e, Revision::Window(Some((42, 50)))));
        assert!(e.due(3));
    }
}

#[test]
fn first_transient_failure_retries_once_then_respects_backoff_and_manual_throttle() {
    for id in [
        "deepseek-harness",
        "workbuddy",
        "minimax",
        "mimocode",
        "doubao-work",
    ] {
        let missing = super::super::unavailable("", "timeout");
        let mut e = Entry::new(KEY.into());
        finish(&mut e, id, missing.clone(), 1);
        assert!((4000..=5000).contains(&e.row(id)["retryAfterMs"].as_u64().unwrap()));
        e.request_refresh(false);
        assert!(!e.due(2));
        finish(&mut e, id, missing.clone(), 3);
        assert!(e.row(id)["retryAfterMs"].as_u64().unwrap() > 58_000);
        e.refresh_after = Instant::now();
        e.request_refresh(false);
        let ticket = e.begin_if_due(KEY.into(), 4).unwrap();
        e.request_refresh(true);
        assert!(e.begin_if_due(KEY.into(), 5).is_none() && e.owns(&ticket));
        let sample = if id == "deepseek-harness" {
            json!({"status":"balance","detail":"0.00","windows":[]})
        } else {
            json!({"status":"ok","windows":[{"usedPercent":42}]})
        };
        finish(&mut e, id, sample, 6);
        e.request_refresh(false);
        assert!(!e.due(7));
        e.request_refresh(true);
        assert!(e.due(8));
        finish(&mut e, id, missing, 9);
        e.request_refresh(true);
        assert!(!e.due(10), "repeated clicks bypassed throttle");
        assert_eq!(e.failures, 1);
    }
}

#[test]
fn explicit_limit_cannot_be_bypassed_by_reentry_or_clicking_refresh() {
    let mut e = Entry::new(KEY.into());
    let mut missing = super::super::unavailable("DeepSeek", "busy");
    missing["providerCooldown"] = json!(true);
    finish(&mut e, "deepseek-harness", missing, 1);
    assert!(e.value.get("providerCooldown").is_none());
    for manual in [false, true] {
        e.request_refresh(manual);
        assert!(!e.due(2));
    }
    assert!(e.row("deepseek-harness")["retryAfterMs"].as_u64().unwrap() > 58_000);
}

#[test]
#[cfg(any(target_os = "macos", windows))]
fn atomic_wallet_publication_wakes_without_reading_capability_contents() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("capability.json");
    let mut watcher = crate::directory_watch::Watch::open(dir.path()).unwrap();
    assert!(dsh_stamp(&file).is_none());
    std::fs::write(&file, "not a capability").unwrap();
    assert_eq!(watcher.wait(Duration::from_secs(2)), Some(true));
    let before = dsh_stamp(&file).unwrap();
    let next = dir.path().join("next");
    std::fs::write(&next, "new bridge").unwrap();
    std::fs::rename(&next, &file).unwrap();
    assert_eq!(watcher.wait(Duration::from_secs(2)), Some(true));
    assert_ne!(dsh_stamp(&file), Some(before));
    std::fs::remove_file(&file).unwrap();
    assert!(dsh_stamp(&file).is_none());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "read-only local quota registration benchmark, no wallet or provider requests"]
fn measure_local_quota_registration() {
    fn cpu() -> i64 {
        let mut usage = unsafe { std::mem::zeroed::<libc::rusage>() };
        assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) }, 0);
        let micros = |v: libc::timeval| v.tv_sec * 1_000_000 + i64::from(v.tv_usec);
        micros(usage.ru_utime) + micros(usage.ru_stime)
    }
    for include_dsh in [false, true] {
        let mut samples = Vec::new();
        let start = cpu();
        let mut count = 0;
        let mut dsh = false;
        for _ in 0..30 {
            let t = Instant::now();
            let prefs = crate::get_home_dir()
                .ok()
                .and_then(|home| sources::load(&home));
            let ids = allowed(prefs.as_ref());
            count = ids.len();
            dsh = ids.iter().any(|id| id == "deepseek-harness");
            for id in &ids {
                if include_dsh || id != "deepseek-harness" {
                    std::hint::black_box(revision(id));
                }
            }
            samples.push(t.elapsed().as_micros());
        }
        let total = cpu() - start;
        samples.sort_unstable();
        eprintln!("local_registration with_dsh_signal={include_dsh} native_count={count} dsh_followed={dsh} samples=30 median_us={} p95_us={} mean_cpu_us={}", samples[15], samples[28], total/30);
    }
}
