use super::*;

#[test]
fn agy_versions_never_send_usage_as_a_legacy_prompt() {
    for version in [
        "1.5.21",
        "v1.5.22-rc.1",
        "unknown",
        "update available 1.5.31\n1.5.1",
        "1.5.1\nupdate to 1.5.31",
    ] {
        let result = query("antigravity", |name, args| {
            assert_eq!(name, "agy");
            assert_eq!(args, ["--version"]);
            Ok(version.as_bytes().to_vec())
        });
        assert_eq!(result["status"], "unavailable");
    }
    let mut calls = 0;
    let result = query("antigravity", |name, args| {
        calls += 1;
        assert_eq!(name, "agy");
        match calls {
            1 => {
                assert_eq!(args, ["--version"]);
                Ok(b"Antigravity CLI v1.5.22\n".to_vec())
            }
            2 => {
                assert_eq!(args, ["usage", "--json"]);
                Ok(b"not JSON, private-data".to_vec())
            }
            _ => panic!("no retries or interactive fallback"),
        }
    });
    assert_eq!(calls, 2);
    assert_eq!(result["status"], "unavailable");
    assert!(!result.to_string().contains("private-data"));
}

#[test]
fn agy_uses_remaining_fraction_and_skips_disabled_or_unknown_limits() {
    let mock = json!({
        "status":"SUCCESS","response":"private-data","command":{"name":"usage","data":{"groups":[
            {"name":"private-data","buckets":[
                {"id":"gemini-weekly", "window":"weekly", "remaining_fraction":0.0,
                 "reset_time":"2026-01-01T08:00:00+08:00"},
                {"id":"gemini-5h", "window":"5h", "disabled":true, "remaining_fraction":0.99},
                {"remaining_fraction":1.01},{"remaining_fraction":-1},{"remaining_amount":90}
            ]},
            {"buckets":[
                {"id":"3p-5h","window":"5h","remaining_fraction":0.877,"reset_time":"1970-01-01T00:00:00Z"},
                {"id":"private-data","window":"private-data","remaining_fraction":1.0}
            ]}
        ]}}
    });
    let result = agy(&serde_json::to_vec(&mock).unwrap()).unwrap();
    let rows = result["windows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["label"], "Gemini 每周");
    assert_eq!(rows[0]["usedPercent"], 100.0);
    assert_eq!(rows[0]["resetsAt"], 1_767_225_600_000u64);
    assert!((rows[1]["usedPercent"].as_f64().unwrap() - 12.3).abs() < 1e-8);
    assert!(
        window("5 小时".into(), 1e-8, None)["usedPercent"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    assert!(rows[1]["resetsAt"].is_null());
    assert_eq!(rows[2]["usedPercent"], 0.0);
    assert!(!result.to_string().contains("private-data"));
    let mut failure = mock;
    failure["status"] = "FAILED".into();
    assert!(agy(&serde_json::to_vec(&failure).unwrap()).is_none());
}

#[test]
fn openclaw_uses_normalized_windows_only_and_keeps_provider_scope() {
    let result = query("openclaw", |name, args| {
        assert_eq!(name, "openclaw");
        assert_eq!(args, ["status", "--usage", "--json"]);
        Ok(serde_json::to_vec(&json!({"usage":{
            "updatedAt":1_700_000_000_000u64, "providers":[
                {"provider":"anthropic", "error":"private-data","windows":[{"usedPercent":50}]},
                {"provider":"openai","plan":"private-data","accountEmail":"private-data",
                 "windows":[{"label":"5h","usedPercent":12.5,"resetAt":1_900_000_000_000u64},
                            {"label":"Week","usedPercent":0,"resetAt":1_900_000_000}]},
                {"provider":"private-data","displayName":"private-data",
                 "windows":[{"label":"private-data","usedPercent":100},{"usedPercent":"10"},
                            {"usedPercent":-1},{"usedPercent":101},{"left":40}]}
            ]
        }}))
        .unwrap())
    });
    let rows = result["windows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["label"], "OpenAI 5 小时");
    assert_eq!(rows[0]["usedPercent"], 12.5);
    assert_eq!(rows[0]["resetsAt"], 1_900_000_000_000u64);
    assert_eq!(rows[1]["label"], "OpenAI 每周");
    assert!(rows[1]["resetsAt"].is_null());
    assert_eq!(rows[2]["usedPercent"], 100.0);
    assert_eq!(result["observedAt"], 1_700_000_000_000u64);
    assert!(!result.to_string().contains("private-data"));
}

#[test]
fn openclaw_does_not_infer_limits_from_session_tokens_or_unbounded_status() {
    assert!(openclaw(br#"{"usage":{"providers":[]},"sessions":{"usedPercent":10}}"#).is_none());
    assert!(openclaw(br#"{"providers":[{"windows":[{"usedPercent":99}]}]}"#).is_none());
    let body = json!({"usage":{"refreshing":true,"providers":[
        {"provider":"openai","windows":vec![json!({"label":"5h","usedPercent":8}); 200]}
    ]}});
    let result = openclaw(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert_eq!(result["status"], "stale");
    assert_eq!(result["windows"].as_array().unwrap().len(), MAX_WINDOWS);
}

#[test]
fn unsupported_clients_never_launch_an_agent() {
    for id in ["kiro", "qoder", "other"] {
        let result = query(id, |_, _| panic!("no subprocess expected"));
        assert_eq!(result["status"], "unsupported");
        assert_eq!(result["windows"], json!([]));
    }
}

#[test]
fn agy_native_windows_without_third_party_tools_or_prompt() {
    let mut calls = vec![];
    let v = query("antigravity", |name, args| {
        assert_eq!(name, "agy");
        calls.push(args.join(" "));
        match args {
            ["--version"] => Ok(b"1.5.25\n".to_vec()),
            ["usage", "--json"] => Ok(serde_json::to_vec(&json!({
                "conversation_id":"private",
                "status":"SUCCESS","response":"private",
                "command":{"name":"usage","data":{"groups":[
                    {"name":"Gemini Models","buckets":[
                        {"id":"gemini-5h","window":"5h","remaining_fraction":1.0},
                        {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.25}
                    ]},
                    {"name":"Claude and GPT models","buckets":[
                        {"id":"3p-5h","window":"5h","remaining_fraction":0.0},
                        {"id":"3p-weekly","window":"weekly","remaining_fraction":0.8}
                    ]}
                ]}}
            }))
            .unwrap()),
            _ => panic!("only official read-only usage is allowed"),
        }
    });
    assert_eq!(calls, ["--version", "usage --json"]);
    assert_eq!(v["windows"].as_array().unwrap().len(), 4);
    assert_eq!(v["windows"][1]["usedPercent"], 75.0);
    assert!(!v.to_string().contains("private"));
}

#[test]
fn agy_bare_groups_are_bounded_and_never_override_failure() {
    let mut payload = json!({"groups":[{"buckets":[
        {"remainingFraction":0.25,"window":"5h","resetTime":"2026-01-01T00:00:00Z"},
        {"remainingFraction":1.0,"isDisabled":true},
        {"remainingFraction":1.0,"remaining_fraction":0.6},
        {"remainingFraction":1.0,"disabled":"false"}
    ]}]});
    let ask = |value: &Value| agy(&serde_json::to_vec(value).unwrap());
    let v = ask(&payload).unwrap();
    assert_eq!(v["windows"].as_array().unwrap().len(), 1);
    assert_eq!(v["windows"][0]["usedPercent"], 75.0);
    assert_eq!(v["windows"][0]["resetsAt"], 1_767_225_600_000u64);
    payload["status"] = json!("FAILED");
    assert!(ask(&payload).is_none());
    payload["status"] = json!("SUCCESS");
    payload["command"] = json!({"name":"chat"});
    assert!(ask(&payload).is_none());
}

#[test]
fn slow_antigravity_does_not_infer_logout_or_empty_allowance() {
    let v = query("antigravity", |_, args| match args {
        ["--version"] => Ok(b"1.6.1\n".to_vec()),
        ["usage", "--json"] => Err(CliError::Timeout),
        _ => panic!("no fallback"),
    });
    assert_eq!(v["status"], "unavailable");
    assert_eq!(v["windows"], json!([]));
    assert!(v["detail"].as_str().unwrap().contains("超时"));
    assert!(!v.to_string().contains("登录"));
}
