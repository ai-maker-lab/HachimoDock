//! Owner-only local capability bootstrap for approval, voice and wallet callers.
//! Credentials are never obtained from HTTP, URLs, redirects, or diagnostics.
use serde_json::Value;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone)]
pub(crate) struct Capability {
    pub base_url: String,
    pub epoch: String,
    pub token: String,
}

pub(crate) fn capability_path() -> Option<PathBuf> {
    std::env::var_os("HACHIMODOCK_DSH_CAPABILITY_FILE")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            crate::dsh_paths::user_home(
                cfg!(windows),
                std::env::var_os("HOME").as_deref(),
                std::env::var_os("USERPROFILE").as_deref(),
            )
            .as_deref()
            .map(crate::dsh_paths::capability_file)
        })
}

pub(crate) fn load(role: &str) -> Result<Capability, String> {
    let file = capability_path().ok_or("DSH capability unavailable")?;
    let dir = file.parent().ok_or("DSH capability unavailable")?;
    let dm = std::fs::symlink_metadata(dir).map_err(|_| "DSH unpaired")?;
    if !dm.is_dir() || dm.file_type().is_symlink() {
        return Err("unsafe DSH capability directory".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
        if dm.uid() != unsafe { libc::geteuid() } || dm.mode() & 0o077 != 0 {
            return Err("unsafe DSH capability permissions".into());
        }
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        if dm.file_attributes() & 0x400 != 0 {
            return Err("unsafe DSH reparse directory".into());
        }
        crate::dsh_windows_acl::verify_file(&file)?;
        // Open the reparse entry itself rather than following it, and prohibit
        // sharing writes/deletes while the protected descriptor is being read.
        options.custom_flags(0x00200000).share_mode(1);
    }
    #[cfg(not(any(unix, windows)))]
    {
        return Err("DSH capability ACL verification unavailable on this platform".into());
    }
    #[cfg(any(unix, windows))]
    {
        let mut f = options.open(&file).map_err(|_| "DSH unpaired")?;
        let m = f.metadata().map_err(|_| "DSH unpaired")?;
        if !m.is_file() || m.len() > 4096 {
            return Err("unsafe DSH capability file".into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if m.uid() != unsafe { libc::geteuid() } || m.mode() & 0o077 != 0 {
                return Err("unsafe DSH capability file".into());
            }
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if m.file_attributes() & 0x400 != 0 {
                return Err("unsafe DSH reparse file".into());
            }
            crate::dsh_windows_acl::verify_file(&file)?;
        }
        let mut raw = String::new();
        f.by_ref()
            .take(4097)
            .read_to_string(&mut raw)
            .map_err(|_| "DSH unpaired")?;
        let v: Value = serde_json::from_str(&raw).map_err(|_| "invalid DSH capability")?;
        let base = v["baseUrl"].as_str().ok_or("invalid DSH endpoint")?;
        let u = reqwest::Url::parse(base).map_err(|_| "invalid DSH endpoint")?;
        if v["version"] != 2
            || u.scheme() != "http"
            || u.host_str() != Some("127.0.0.1")
            || u.port().is_none()
            || !u.username().is_empty()
            || u.password().is_some()
            || u.path() != "/"
            || u.query().is_some()
            || u.fragment().is_some()
        {
            return Err("invalid DSH endpoint".into());
        }
        let epoch = v["epoch"].as_str().ok_or("invalid DSH epoch")?;
        let token = v["tokens"][role]
            .as_str()
            .ok_or("invalid DSH capability role")?;
        if ![epoch, token]
            .iter()
            .all(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            return Err("invalid DSH capability".into());
        }
        Ok(Capability {
            base_url: base.trim_end_matches('/').into(),
            epoch: epoch.into(),
            token: token.into(),
        })
    }
}

pub(crate) fn client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
        .build()
        .map_err(|_| "DSH HTTP client unavailable".into())
}

const WALLET_MAX_BYTES: usize = 4096;

/// Deliberately coarse categories only. Do not surface paths, server bodies,
/// credentials, or account identifiers in the quota snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WalletError {
    NotReady,
    Unavailable,
    Access,
    Busy,
    Timeout,
    Invalid,
    Changed,
}

fn wallet_capability_error(error: &str) -> WalletError {
    match error {
        "DSH capability unavailable" | "DSH unpaired" => WalletError::NotReady,
        "invalid DSH capability role" => WalletError::Unavailable,
        _ => WalletError::Access,
    }
}

fn wallet_status(status: reqwest::StatusCode) -> Result<(), WalletError> {
    use reqwest::StatusCode;
    match status {
        StatusCode::OK => Ok(()),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(WalletError::Access),
        StatusCode::TOO_MANY_REQUESTS => Err(WalletError::Busy),
        StatusCode::GATEWAY_TIMEOUT | StatusCode::REQUEST_TIMEOUT => Err(WalletError::Timeout),
        _ => Err(WalletError::Unavailable),
    }
}

/// A v2 bridge without the dedicated wallet capability is an older build.
/// Never substitute an approval/session capability or another account's key.
pub(crate) fn account_balance() -> Result<Value, WalletError> {
    let cap = load("wallet").map_err(|e| wallet_capability_error(&e))?;
    let response = client(Duration::from_secs(6))
        .map_err(|_| WalletError::NotReady)?
        .get(format!("{}/account/balance", cap.base_url))
        .bearer_auth(&cap.token)
        .send()
        .map_err(|e| {
            if e.is_timeout() { WalletError::Timeout } else { WalletError::NotReady }
        })?;
    wallet_status(response.status())?;
    let mut raw = Vec::new();
    response
        .take(WALLET_MAX_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| WalletError::Invalid)?;
    let balance = parse_wallet(&raw).ok_or(WalletError::Invalid)?;
    // A managed profile reload can replace the endpoint during a slow lookup.
    let current = load("wallet").map_err(|_| WalletError::Changed)?;
    if current.epoch != cap.epoch || current.base_url != cap.base_url || current.token != cap.token {
        return Err(WalletError::Changed);
    }
    Ok(balance)
}

fn parse_wallet(raw: &[u8]) -> Option<Value> {
    use serde::{Deserialize, Serialize};
    use std::sync::LazyLock;

    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields, rename_all = "camelCase")]
    struct Balance {
        status: String,
        value: Vec<Wallet>,
        bonus_wallets: Vec<Wallet>,
    }
    #[derive(Deserialize, Serialize)]
    #[serde(deny_unknown_fields)]
    struct Wallet {
        currency: String,
        balance: String,
    }
    static DECIMAL: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\A[+-]?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]{1,2})?\z").unwrap()
    });
    if raw.len() > WALLET_MAX_BYTES {
        return None;
    }
    let body: Balance = serde_json::from_slice(raw).ok()?;
    if body.status != "ready"
        || (body.value.is_empty() && body.bonus_wallets.is_empty())
        || body.value.len() > 16
        || body.bonus_wallets.len() > 16
    {
        return None;
    }
    for row in body.value.iter().chain(&body.bonus_wallets) {
        if !matches!(row.currency.as_str(), "CNY" | "USD")
            || row.balance.len() > 48
            || !DECIMAL.is_match(&row.balance)
            || row.balance.parse::<f64>().ok()?.abs() >= 1e15
        {
            return None;
        }
    }
    serde_json::to_value(body).ok()
}

#[allow(dead_code)]
pub(crate) fn get(cap: &Capability, path: &str) -> Result<Value, String> {
    if !["/sessions"].contains(&path) {
        return Err("invalid DSH operation".into());
    }
    let response = client(Duration::from_secs(3))?
        .get(format!("{}{path}", cap.base_url))
        .bearer_auth(&cap.token)
        .send()
        .map_err(|_| "DSH query failed".to_string())?;
    let status = response.status();
    let mut raw = String::new();
    response
        .take(65537)
        .read_to_string(&mut raw)
        .map_err(|_| "DSH receipt unavailable")?;
    if !status.is_success() {
        return Err(format!("DSH query rejected (HTTP {})", status.as_u16()));
    }
    serde_json::from_str(&raw).map_err(|_| "invalid DSH receipt".into())
}

pub(crate) fn post(cap: &Capability, path: &str, body: &Value) -> Result<Value, String> {
    if ![
        "/voice/status",
        "/pair/ticket",
        "/voice/begin",
        "/voice/draft",
        "/voice/submit",
        "/interrupt",
        "/approval/decision",
        "/relay/close",
    ]
    .contains(&path)
    {
        return Err("invalid DSH operation".into());
    }
    let response = client(Duration::from_secs(5))?
        .post(format!("{}{path}", cap.base_url))
        .bearer_auth(&cap.token)
        .json(body)
        .send()
        .map_err(|_| "DSH delivery unknown; no automatic resend")?;
    let status = response.status();
    let mut raw = String::new();
    response
        .take(65537)
        .read_to_string(&mut raw)
        .map_err(|_| "DSH receipt unavailable")?;
    if raw.len() > 65536 { return Err("DSH receipt too large".into()); }
    let result: Value = serde_json::from_str(&raw).map_err(|_| "invalid DSH receipt")?;
    if !status.is_success() || result["ok"] != true {
        // Return only protocol error codes; never response text/session/token.
        let code = match result["error"].as_str().unwrap_or("") {
            "composer-unavailable" => "composer-unavailable",
            "question-pending" => "question-pending",
            "exact-pair-target-required" => "exact-pair-target-required",
            "forbidden-origin" => "forbidden-origin",
            "delivery-unknown" => "delivery-unknown",
            "stale-lease" => "stale-lease",
            "unpaired" => "unpaired",
            "forbidden" => "forbidden",
            _ => "request-rejected",
        };
        return Err(format!("DSH {code} (HTTP {})", status.as_u16()));
    }
    Ok(result)
}

#[cfg(test)]
mod wallet_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wallet_diagnostics_never_infer_login_or_display_upstream_errors() {
        use reqwest::StatusCode;
        use WalletError::*;
        assert_eq!(wallet_capability_error("DSH unpaired"), NotReady);
        assert_eq!(wallet_capability_error("invalid DSH capability role"), Unavailable);
        assert_eq!(wallet_capability_error("invalid Windows DSH capability path"), Access);
        assert_eq!(wallet_capability_error("untrusted private data"), Access);
        assert_eq!(wallet_status(StatusCode::OK), Ok(()));
        for (code, issue) in [
            (401, Access), (403, Access), (404, Unavailable), (408, Timeout),
            (429, Busy), (503, Unavailable), (504, Timeout), (302, Unavailable),
        ] {
            assert_eq!(wallet_status(StatusCode::from_u16(code).unwrap()), Err(issue));
        }
    }

    #[test]
    fn wallet_preserves_separate_grants_decimal_precision_and_currency() {
        let receipt = json!({
            "status":"ready", "value":[{"currency":"USD","balance":"-1.02E-7"}],
            "bonusWallets":[{"currency":"CNY","balance":"20.0100"},{"currency":"CNY","balance":"0"}]
        });
        let parse = |v: &Value| parse_wallet(&serde_json::to_vec(v).unwrap());
        assert_eq!(parse(&receipt).as_ref(), Some(&receipt));
        let mut grants_only = receipt.clone();
        grants_only["value"] = json!([]);
        assert_eq!(parse(&grants_only).as_ref(), Some(&grants_only));
        for field in ["status", "value", "bonusWallets"] {
            let mut missing = receipt.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(parse(&missing).is_none());
        }
        for amount in [
            json!(true), json!(0), json!("1\n"), json!("NaN"), json!("1e99"),
            json!("0x10"), json!("1.2.3"), json!("1e-999"), json!("0".repeat(49)),
        ] {
            let mut bad = receipt.clone();
            bad["value"][0]["balance"] = amount;
            assert!(parse(&bad).is_none());
        }
    }

    #[test]
    fn wallet_rejects_unknown_fields_oversized_or_partial_receipts() {
        let row = json!({"currency":"CNY","balance":"12"});
        for invalid in [
            json!({"status":"ready","value":[],"bonusWallets":[]}),
            json!({"status":"failed","value":[row],"bonusWallets":[]}),
            json!({"status":"ready","value":[row],"bonusWallets":[],"profile":{}}),
            json!({"status":"ready","value":[row],"bonusWallets":[{"currency":"USD","balance":"1","extra":0}]}),
            json!({"status":"ready","value":[row],"bonusWallets":[{"currency":"JPY","balance":"1"}]}),
            json!({"status":"ready","value":[row],"bonusWallets":vec![row.clone(); 17]}),
        ] {
            assert!(parse_wallet(&serde_json::to_vec(&invalid).unwrap()).is_none());
        }
        let mut raw = serde_json::to_vec(&json!({"status":"ready","value":[row],"bonusWallets":[]})).unwrap();
        raw.resize(WALLET_MAX_BYTES + 1, b' ');
        assert!(parse_wallet(&raw).is_none());
    }
}
