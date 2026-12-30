//! Read the selected production desktop profile. No keychain access, token
//! exchange, account discovery outside this profile or writes to MiniMax.
use reqwest::header::HeaderValue;
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const LIMIT: u64 = 64 * 1024;
#[derive(Copy, Clone, PartialEq, Eq)]
pub(super) enum Region {
    China,
    Global,
}
impl Region {
    fn parse(v: &str) -> Option<Self> {
        match v {
            "cn" => Some(Self::China),
            "en" => Some(Self::Global),
            _ => None,
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::China => "cn",
            Self::Global => "en",
        }
    }
    fn directory(self, root: &Path) -> PathBuf {
        root.join("auth/prod")
            .join(self.label())
            .join("mcode-public")
    }
}

fn safe(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.file_type().is_symlink()
}
fn file(path: &Path, secret: bool) -> Option<Zeroizing<Vec<u8>>> {
    if !path.is_absolute()
        || path
            .components()
            .any(|s| s == std::path::Component::ParentDir)
    {
        return None;
    }
    for d in path.ancestors().skip(1) {
        let m = fs::symlink_metadata(d).ok()?;
        if !safe(&m) || !m.is_dir() {
            return None;
        }
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x00200000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let f = options.open(path).ok()?;
    let m = f.metadata().ok()?;
    if !safe(&m) || !m.is_file() || m.len() > LIMIT {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.uid() != unsafe { libc::geteuid() }
            || m.nlink() != 1
            || m.mode() & (if secret { 0o077 } else { 0o022 }) != 0
        {
            return None;
        }
    }
    #[cfg(not(unix))]
    let _ = secret;
    let mut bytes = Zeroizing::new(Vec::with_capacity(m.len() as usize));
    f.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= LIMIT).then_some(bytes)
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Binding {
    client_id: String,
    audience: String,
    generation: u64,
    expires_at_ms: u64,
    scopes: Vec<String>,
}
#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct State {
    schema_version: u32,
    status: String,
    region: String,
    build_env: String,
    store_kind: String,
    #[serde(flatten)]
    binding: Binding,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    schema_version: u32,
    token_type: String,
    access_token: String,
    #[serde(flatten)]
    binding: Binding,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Store {
    schema_version: u32,
    records: BTreeMap<String, Record>,
}

#[derive(PartialEq)]
pub(super) struct Session {
    pub region: Region,
    pub auth: HeaderValue,
    generation: u64,
}
fn selected(root: &Path, forced: Option<&str>) -> Option<Region> {
    if let Some(s) = forced {
        return Region::parse(s);
    }
    let p = root.join("preferences/mcode-region.json");
    match fs::symlink_metadata(&p) {
        Ok(_) => {
            let pref: Value = serde_json::from_slice(&file(&p, false)?).ok()?;
            if pref["version"] != 1 {
                return None;
            }
            Region::parse(pref["region"].as_str()?)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut regions = [Region::China, Region::Global]
                .into_iter()
                .filter(|region| {
                    let p = region.directory(root).join("auth-state.json");
                    file(&p, false)
                        .and_then(|b| serde_json::from_slice::<State>(&b).ok())
                        .is_some_and(|s| s.status == "authenticated")
                });
            let single = regions.next()?;
            regions.next().is_none().then_some(single)
        }
        _ => None,
    }
}

fn load(root: &Path, forced: Option<&str>, now: u64) -> Option<Session> {
    let region = selected(root, forced)?;
    let dir = region.directory(root);
    let state_path = dir.join("auth-state.json");
    let data = file(&state_path, false)?;
    let s: State = serde_json::from_slice(&data).ok()?;
    if !matches!(s.schema_version, 1 | 2)
        || s.store_kind != "file"
        || s.status != "authenticated"
        || s.region != region.label()
        || s.build_env != "prod"
        || s.binding.client_id != "mcode-public"
        || s.binding.audience != "agent-backend"
        || s.binding.expires_at_ms <= now.saturating_add(30_000)
    {
        return None;
    }
    let store: Store = serde_json::from_slice(&file(&dir.join("auth.json"), true)?).ok()?;
    if store.schema_version != 1 || store.records.len() != 1 {
        return None;
    }
    let r = store.records.into_values().next()?;
    let token = Zeroizing::new(r.access_token);
    if r.schema_version != 1
        || r.binding != s.binding
        || !r.token_type.eq_ignore_ascii_case("Bearer")
        || token.is_empty()
        || token.len() > 8192
        || !token.bytes().all(|b| b.is_ascii_graphic())
        || file(&state_path, false)? != data
    {
        return None;
    }
    let mut auth =
        HeaderValue::from_str(&Zeroizing::new(format!("Bearer {}", token.as_str()))).ok()?;
    auth.set_sensitive(true);
    Some(Session {
        region,
        auth,
        generation: s.binding.generation,
    })
}
fn location() -> Option<(PathBuf, Option<String>)> {
    let root = crate::minimax_desktop::activity_root(crate::get_home_dir().ok().as_deref())?;
    let region = std::env::var_os("MAVIS_REGION");
    let forced = match region.as_ref() {
        Some(val) => Some(val.to_str()?),
        None => None,
    };
    Some((root, forced.map(str::to_owned)))
}

pub(super) fn current() -> Option<Session> {
    let (root, forced) = location()?;
    load(&root, forced.as_deref(), crate::current_timestamp_ms())
}

/// Cache metadata only. Discard readings and pending tickets on an account
/// switch, even if the previous account's normal two-minute TTL has not elapsed.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(in crate::agent_quota) struct Revision {
    region: Region,
    state: std::time::SystemTime,
    store: std::time::SystemTime,
}
pub(in crate::agent_quota) fn watch_dir() -> Option<PathBuf> {
    let (root, forced) = location()?;
    Some(selected(&root, forced.as_deref())?.directory(&root))
}
pub(in crate::agent_quota) fn revision() -> Option<Revision> {
    let (root, forced) = location()?;
    let region = selected(&root, forced.as_deref())?;
    let dir = region.directory(&root);
    let modified = |name: &str| {
        let m = fs::symlink_metadata(dir.join(name)).ok()?;
        if !safe(&m) || !m.is_file() {
            return None;
        }
        m.modified().ok()
    };
    Some(Revision {
        region,
        state: modified("auth-state.json")?,
        store: modified("auth.json")?,
    })
}

#[cfg(test)]
pub(super) fn fixture(region: Region) -> Session {
    let mut auth = HeaderValue::from_static("Bearer test-only");
    auth.set_sensitive(true);
    Session {
        auth,
        region,
        generation: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn save(path: &Path, body: &Value) {
        fs::write(path, serde_json::to_vec(body).unwrap()).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
    fn account(root: &Path, r: Region) -> PathBuf {
        let dir = r.directory(root);
        fs::create_dir_all(&dir).unwrap();
        let mut state = json!({"clientId":"mcode-public","scopes":["local"],"audience":"agent-backend",
       "expiresAtMs":50000,"generation":1});
        let mut record = state.clone();
        record["tokenType"] = "Bearer".into();
        record["accessToken"] = "test-only".into();
        record["schemaVersion"] = 1.into();
        save(
            &dir.join("auth.json"),
            &json!({"schemaVersion":1,"records":{"selected":record}}),
        );
        let extra = json!({"schemaVersion":2,"region":r.label(),"storeKind":"file","buildEnv":"prod","status":"authenticated"});
        state
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        save(&dir.join("auth-state.json"), &state);
        dir
    }
    #[test]
    fn profile_region_must_be_unambiguous_and_live() {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        account(&root, Region::China);
        assert!(load(&root, None, 10).unwrap().region == Region::China);
        assert!(load(&root, None, 20000).is_none());
        account(&root, Region::Global);
        assert!(load(&root, None, 10).is_none());
        assert!(load(&root, Some("test"), 10).is_none());
        assert!(load(&root, Some("en"), 10).unwrap().region == Region::Global);
        fs::create_dir(root.join("preferences")).unwrap();
        save(
            &root.join("preferences/mcode-region.json"),
            &json!({"version":1,"region":"cn"}),
        );
        assert!(load(&root, None, 10).unwrap().region == Region::China);
    }
    #[test]
    fn revoke_switch_and_foreign_build_abort_reads() {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        let path = account(&root, Region::China).join("auth-state.json");
        let valid: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for (field, value) in [
            ("status", json!("logged_out")),
            ("generation", json!(2)),
            ("clientId", json!("other")),
            ("audience", json!("api")),
            ("buildEnv", json!("dev")),
            ("region", json!("en")),
            ("storeKind", json!("keychain")),
            ("scopes", json!([])),
        ] {
            let mut broken = valid.clone();
            broken[field] = value;
            save(&path, &broken);
            assert!(load(&root, Some("cn"), 1).is_none(), "{field}");
        }
    }
    #[cfg(unix)]
    #[test]
    fn unsafe_or_redirected_credentials_are_not_consumed() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        let auth = account(&root, Region::China).join("auth.json");
        fs::set_permissions(&auth, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(load(&root, None, 1).is_none());
        fs::set_permissions(&auth, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(&auth, root.join("other")).unwrap();
        symlink(root.join("other"), &auth).unwrap();
        assert!(load(&root, None, 1).is_none());
    }
}
