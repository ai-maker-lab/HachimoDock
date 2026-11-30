use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use hachimodock_codex_accounts_tests::local_telemetry::snapshot;
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

fn login(dir: &Path, account: &str) {
    fs::create_dir_all(dir).unwrap();
    let claims = json!({"email":"fixture@example.invalid","https://api.openai.com/auth":{
        "chatgpt_account_id":account,"chatgpt_user_id":"fixture-user"}});
    let body = URL_SAFE_NO_PAD.encode(claims.to_string());
    fs::write(
        dir.join("auth.json"),
        json!({"auth_mode":"chatgpt","tokens":{
        "account_id":account,"id_token":format!("fixture.{body}.fixture")}})
        .to_string(),
    )
    .unwrap();
}

fn history(root: &Path, account: &str, count: u64) {
    let date = Utc::now().to_rfc3339();
    let tokens = json!({"input_tokens":count,"cached_input_tokens":0,"output_tokens":1,"reasoning_output_tokens":0,"total_tokens":count+1});
    let rows = [
        json!({"type":"session_meta","timestamp":date,"payload":{"id":account,"timestamp":date,"account_scoped":true,"creator_account_id":account,"creator_user_id":"fixture-user"}}),
        json!({"type":"event_msg","timestamp":date,"payload":{"type":"token_count","info":{"last_token_usage":tokens,"total_token_usage":tokens}}}),
    ];
    let text = rows
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(root.join(format!("rollout-{account}.jsonl")), text).unwrap();
}

#[test]
fn components_get_only_the_selected_accounts_counters() {
    let temp = tempfile::tempdir().unwrap();
    let cli = temp.path().join("cli");
    let managed = temp.path().join("accounts");
    std::env::set_var("CODEX_HOME", &cli);
    std::env::set_var("HACHIMO_CODEX_ACCOUNTS_HOME", &managed);
    login(&cli, "one");
    let logs = cli.join("archived_sessions");
    fs::create_dir(&logs).unwrap();
    history(&logs, "one", 20);
    history(&logs, "two", 75);
    let mut slot = 1;
    let start = Instant::now();
    loop {
        let view = snapshot(
            "codex.history",
            &mut slot,
            Utc::now().timestamp_millis(),
            None,
        )
        .unwrap();
        if view["available"] == true {
            assert_eq!(view["today"]["total"], 21);
            assert_eq!(view["days"].as_array().unwrap().len(), 7);
            for private in ["fixture", "rollout", "auth.json"] {
                assert!(!view.to_string().contains(private));
            }
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "history never became ready"
        );
        thread::sleep(Duration::from_millis(15));
    }
    assert!(snapshot("codex.history", &mut slot, 0, Some("write")).is_err());
    if cfg!(target_os = "macos") {
        login(&managed.join("1"), "one");
        login(&managed.join("2"), "two");
        let view = snapshot(
            "codex.history",
            &mut slot,
            Utc::now().timestamp_millis(),
            Some("next"),
        )
        .unwrap();
        assert_eq!(view["today"]["total"], 76);
        fs::write(
            managed.join("display-settings.json"),
            r#"{"version":1,"revision":1,"order":[1,2],"visible":[]}"#,
        )
        .unwrap();
        let view = snapshot("codex.history", &mut slot, 0, None).unwrap();
        assert_eq!(view["available"], false);
        assert_eq!(view["accountCount"], 0);
    }
}
