//! Native community boundary: fixed public origin, OS/private credentials, safe packages.
//! [Sync] Update pc/.folder.md when changing publication/download behavior.
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
mod network;
mod media_stream;
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::SystemTime,
};

// This is the intentionally public community endpoint, not an internal API.
pub(crate) const ORIGIN: &str = "https://115.191.67.48";
const MAX_PACKAGE: usize = 8 * 1024 * 1024;
const MAX_RESPONSE: u64 = 8 * 1024 * 1024;
pub const PREVIEW_CACHE_DIR_NAME: &str = "community-preview-cache";
const MAX_PREVIEW_CACHE_FILES: usize = 120;
const MAX_PREVIEW_CACHE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PREVIEW_CACHE_QUERY_HASHES: usize = 64;
const RESERVED: &[&str] = &[
    "stock-watchlist",
    "wooden-fish",
    "music-player",
    "city-radio",
    "upcoming-todos",
    "computer-status",
    "fruit-slice",
    "fresh-fruit-slice",
    "touch-slice",
    "two-key-pong",
    "tomato-clock",
    "snake-turn",
    "drink-reminder",
    "bloomfrog_companion",
    "token-usage",
    "block-combo",
    "flappy-bird",
];
static MUTATION: Mutex<()> = Mutex::new(());
static IMAGE_CACHE: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();
static PREVIEW_CACHE_LOCK: Mutex<()> = Mutex::new(());
static PREVIEW_HOVER_EPOCH: AtomicU64 = AtomicU64::new(0);
static PREVIEW_PREFETCH_EPOCH: AtomicU64 = AtomicU64::new(0);

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LocalState {
    #[serde(default)]
    downloaded: BTreeMap<String, Value>,
    #[serde(default)]
    owned: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommunityInput {
    pub action: String,
    pub id: Option<String>,
    pub query: Option<String>,
    pub category: Option<String>,
    pub order: Option<String>,
    pub metric: Option<String>,
    pub window: Option<String>,
    pub offset: Option<u32>,
    pub path: Option<String>,
    pub active: Option<bool>,
    pub name: Option<String>,
    pub text: Option<String>,
    pub request_id: Option<String>,
    pub metadata: Option<Value>,
    pub covers: Option<Vec<String>>,
    pub expected_content_hash: Option<String>,
    pub hashes: Option<Vec<String>>,
    pub priority: Option<String>,
    pub force_refresh: Option<bool>,
    // Accepted for older clients; publication no longer requires or fabricates acknowledgments.
    #[allow(dead_code)]
    pub rights_confirmed: Option<bool>,
    #[allow(dead_code)]
    pub privacy_confirmed: Option<bool>,
}

pub(crate) fn root(home: &Path) -> PathBuf {
    home.join(".claw-pet/components/community")
}
fn state(home: &Path) -> Result<LocalState, String> {
    let path = root(home).join("state.json");
    match fs::read(path) {
        Ok(bytes) if bytes.len() <= 2 * 1024 * 1024 => serde_json::from_slice(&bytes)
            .map_err(|_| "社区本地来源记录损坏，请勿覆盖，联系开发者处理".into()),
        Ok(_) => Err("社区来源记录过大".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(LocalState::default()),
        Err(_) => Err("无法读取社区来源记录".into()),
    }
}
fn save(home: &Path, state: &LocalState) -> Result<(), String> {
    let dir = root(home);
    fs::create_dir_all(&dir).map_err(|_| "无法创建社区目录")?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|_| "无法保存社区来源记录")?;
    temp.write_all(&serde_json::to_vec(state).map_err(|_| "来源记录无效")?)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "无法保存社区来源记录")?;
    temp.persist(dir.join("state.json"))
        .map_err(|_| "无法替换社区来源记录")?;
    Ok(())
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn identity(home: &Path, purpose: &str) -> Result<String, String> {
    let secret = crate::community_credentials::load_or_create(&root(home))?;
    Ok(digest(format!("{purpose}:{ORIGIN}:{secret}").as_bytes()))
}
fn safe_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 44
        && value.as_bytes()[0].is_ascii_lowercase()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn reserved(id: &str) -> bool {
    RESERVED.contains(&id) || id.starts_with("official-") || id.starts_with("hachimo-")
}
fn response_bytes(response: reqwest::blocking::Response, max: u64) -> Result<Vec<u8>, String> {
    receive_response(response, max, None)
}

fn receive_response(response: reqwest::blocking::Response, max: u64, progress: Option<&dyn Fn(u64, Option<u64>)>) -> Result<Vec<u8>, String> {
    receive_response_cancellable(response, max, progress, &|| false)
}

fn receive_response_cancellable(
    mut response: reqwest::blocking::Response,
    max: u64,
    progress: Option<&dyn Fn(u64, Option<u64>)>,
    should_cancel: &dyn Fn() -> bool,
) -> Result<Vec<u8>, String> {
    let status = response.status();
    let total = response.content_length();
    let bytes = media_stream::receive_cancellable(
        &mut response,
        max,
        total,
        if status.is_success() { progress } else { None },
        should_cancel,
    )?;
    if !status.is_success() {
        let detail = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| {
                v["error"]
                    .as_str()
                    .map(|s| s.chars().take(600).collect::<String>())
            })
            .unwrap_or_else(|| format!("社区服务暂不可用（HTTP {}）", status.as_u16()));
        return Err(detail);
    }
    Ok(bytes)
}

fn preview_cache_path(cache_dir: &Path, hash: &str) -> Option<PathBuf> {
    valid_hash(hash).then(|| cache_dir.join(format!("{hash}.mp4")))
}

fn preview_cache_relative_path(hash: &str) -> String {
    format!("{PREVIEW_CACHE_DIR_NAME}/{hash}.mp4")
}

fn touch_preview_cache_file(path: &Path) {
    let _ = fs::OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
}

fn preview_cache_hit(cache_dir: &Path, hash: &str) -> Option<PathBuf> {
    let path = preview_cache_path(cache_dir, hash)?;
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 16 * 1024 * 1024 {
        return None;
    }
    Some(path)
}

fn prune_preview_cache_with_limits(
    cache_dir: &Path,
    keep_hash: &str,
    max_files: usize,
    max_bytes: u64,
) {
    let Ok(_guard) = PREVIEW_CACHE_LOCK.lock() else {
        return;
    };
    let Ok(entries) = fs::read_dir(cache_dir) else {
        return;
    };
    let keep_name = format!("{keep_hash}.mp4");
    let mut files: Vec<(SystemTime, u64, PathBuf, bool)> = Vec::new();
    let mut total_bytes: u64 = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".mp4") {
            continue;
        }
        let is_keep = name == keep_name;
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        files.push((modified, len, path, is_keep));
    }
    if files.len() <= max_files && total_bytes <= max_bytes {
        return;
    }
    files.sort_by_key(|(modified, _, _, is_keep)| (*is_keep, *modified));
    let mut remaining_files = files.len();
    for (_, len, path, is_keep) in files {
        if remaining_files <= max_files && total_bytes <= max_bytes {
            break;
        }
        if is_keep {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            remaining_files = remaining_files.saturating_sub(1);
            total_bytes = total_bytes.saturating_sub(len);
        }
    }
}

fn write_preview_cache(cache_dir: &Path, hash: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let target = preview_cache_path(cache_dir, hash).ok_or_else(|| "形象素材标识无效".to_string())?;
    fs::create_dir_all(cache_dir).map_err(|_| "无法创建预览缓存目录")?;
    let mut temp = tempfile::NamedTempFile::new_in(cache_dir).map_err(|_| "无法写入预览缓存")?;
    temp.write_all(bytes).map_err(|_| "无法写入预览缓存")?;
    temp.flush().map_err(|_| "无法刷新预览缓存")?;
    match temp.persist(&target) {
        Ok(_) => {}
        Err(err) => {
            // Concurrent writer for the same immutable SHA-256 already persisted the file.
            if preview_cache_hit(cache_dir, hash).is_none() {
                return Err(format!("无法保存预览缓存: {}", err.error));
            }
        }
    }
    touch_preview_cache_file(&target);
    prune_preview_cache_with_limits(
        cache_dir,
        hash,
        MAX_PREVIEW_CACHE_FILES,
        MAX_PREVIEW_CACHE_BYTES,
    );
    Ok(target)
}
fn community_headers(home: &Path, owner: bool, identify: bool) -> Result<reqwest::header::HeaderMap, String> {
    let mut headers=reqwest::header::HeaderMap::new();
    if identify {
        headers.insert("X-Community-Client",identity(home,"client")?.parse().map_err(|_|"社区身份格式无效")?);
    }
    if owner {
        headers.insert(reqwest::header::AUTHORIZATION,format!("Bearer {}",identity(home,"owner")?).parse().map_err(|_|"社区身份格式无效")?);
    }
    Ok(headers)
}
// Only gallery lists expose transient transport failures to the UI. HTTP
// error bodies and local validation messages remain plain, non-retryable text.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum CommunityError {
    Message(String),
    Transient { message: &'static str, retryable: bool },
}

impl From<String> for CommunityError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<CommunityError> for String {
    fn from(error: CommunityError) -> Self {
        match error {
            CommunityError::Message(message) => message,
            CommunityError::Transient { message, .. } => message.to_owned(),
        }
    }
}

fn request(
    home: &Path,
    path: &str,
    body: Option<Value>,
    owner: bool,
    identify: bool,
) -> Result<Value, String> {
    request_classified(home, path, body, owner, identify).map_err(String::from)
}

fn request_classified(
    home: &Path,
    path: &str,
    body: Option<Value>,
    owner: bool,
    identify: bool,
) -> Result<Value, CommunityError> {
    if !path.starts_with("/api/v1/") || path.contains('#') {
        return Err("社区请求路径无效".to_string().into());
    }
    let url = format!("{ORIGIN}{path}");
    let headers = community_headers(home, owner, identify)?;
    let bytes = response_bytes(network::send(home,&url,body,headers)?, MAX_RESPONSE)?;
    serde_json::from_slice(&bytes).map_err(|_| "社区响应格式无效".to_string().into())
}
fn with_query(path: &str, pairs: &[(&str, String)]) -> String {
    let mut url = reqwest::Url::parse(&format!("{ORIGIN}{path}")).expect("fixed public origin");
    for (k, v) in pairs {
        if !v.is_empty() {
            url.query_pairs_mut().append_pair(k, v);
        }
    }
    format!(
        "{}{}",
        url.path(),
        url.query().map(|s| format!("?{s}")).unwrap_or_default()
    )
}
fn valid_hash(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
const WASM_MODULE: &str = "runtime/app.wasm";

fn file_limit(name: &str) -> u64 {
    if name == crate::clawpkg::HACHI_COVER_PATH {
        crate::clawpkg::HACHI_COVER_MAX
    } else if name == crate::component_python::PATH {
        crate::component_python::MAX_SOURCE as u64
    } else if name == crate::wasm_audio::ASSET {
        crate::wasm_audio::MAX_BYTES as u64
    } else if name == WASM_MODULE {
        crate::clawpkg::HACHI_MAX_MODULE_BYTES as u64
    } else if name == crate::component_extension::CATALOG_PATH {
        crate::component_extension::CATALOG_MAX_BYTES as u64
    } else {
        4 * 1024 * 1024
    }
}

fn valid_asset_stem(stem: &str) -> bool {
    stem.split('.').enumerate().all(|(index, part)| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && (index == 0 || !matches!(part.to_ascii_lowercase().as_str(), "bak" | "tmp" | "temp" | "part" | "swp" | "orig"))
    })
}

fn numbered_png_frame(name: &str) -> bool {
    let Some((stem, frame)) = name.strip_prefix("assets/")
        .and_then(|name| name.strip_suffix(".png"))
        .and_then(|name| name.rsplit_once('.')) else { return false; };
    matches!(frame, "2" | "3" | "4") && valid_asset_stem(stem)
}

fn validate_numbered_frames(files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let supplied: std::collections::BTreeSet<_> = files.keys()
        .filter(|name| numbered_png_frame(name)).cloned().collect();
    let Some(widget) = files.get("runtime/widget.json") else {
        return if supplied.is_empty() { Ok(()) } else { Err("关键帧背景缺少运行时声明".into()) };
    };
    let runtime: Value = serde_json::from_slice(widget).map_err(|_| "组件运行时无效")?;
    let surface = &runtime["surface"];
    let mut expected = std::collections::BTreeSet::new();
    if let Some((frames, _)) = crate::app_graphics::keyframes(surface) {
        crate::app_graphics::validate_keyframes(surface, Some(&runtime))?;
        let asset = surface["images"][0]["asset"].as_str().ok_or("关键帧背景缺少图片路径")?;
        for frame in 2..=frames {
            expected.insert(crate::app_graphics::keyframe_asset(asset, frame));
        }
    }
    if supplied != expected {
        return Err("包内背景帧与组件声明不一致，请核对背景图片名称和帧数".into());
    }
    Ok(())
}

fn allowed_file(name: &str) -> bool {
    if name.eq_ignore_ascii_case("README.md") || name.eq_ignore_ascii_case("README.txt") { return true; }
    if [
        "component.json",
        "negative-screen.json",
        "buttons.json",
        "runtime/widget.json",
        WASM_MODULE,
        crate::wasm_audio::ASSET,
        "hachiapp.json",
        crate::clawpkg::HACHI_COVER_PATH,
        "share.json",
        "pc/extension.json",
        "pc/application.json",
        crate::wasm_config::PATH,
        crate::component_python::PATH,
        "assets/.keep",
        "LICENSE.txt",
        "THIRD_PARTY_NOTICES.txt",
    ]
    .contains(&name)
    {
        return true;
    }
    let parts = name.split('/').collect::<Vec<_>>();
    if parts.len() != 2 {
        return false;
    }
    let safe = parts[1]
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && !parts[1].starts_with('.');
    let public_asset = parts[1].rsplit_once('.').is_some_and(|(stem, ext)| {
        let numbered = ext == "png" && stem.rsplit_once('.')
            .is_some_and(|(_, part)| part.bytes().all(|b| b.is_ascii_digit()));
        matches!(ext, "png" | "wav" | "mp4") && valid_asset_stem(stem)
            && (!numbered || numbered_png_frame(name))
    });
    safe && ((parts[0] == "assets" && public_asset)
        || (parts[0] == "licenses" && (parts[1].ends_with(".txt") || parts[1].ends_with(".md"))))
}

fn validate_public_application(files: &BTreeMap<String, Vec<u8>>) -> Result<(), String> {
    let Some(application) = files.get("pc/application.json") else {
        return if files.contains_key(crate::component_python::PATH) {
            Err("Python 入口缺少 PC 应用声明".into())
        } else { Ok(()) };
    };
    let runtime = files.get("runtime/widget.json")
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .ok_or("PC 应用缺少有效的运行时声明")?;
    let declaration = crate::app_services::parse(application, &runtime)?;
    match (crate::component_composition::python_spec(&declaration), files.get(crate::component_python::PATH)) {
        (Some(_), Some(data)) => crate::component_python::validate_source(data).map(|_| ()),
        (None, None) => Ok(()),
        _ => Err("Python 声明与入口不匹配".into()),
    }
}
fn sensitive_text(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if [
        "begin private key",
        "begin rsa private key",
        "begin openssh private key",
        "/users/",
        "/home/",
        "/root/",
        "/etc/",
        ":\\users\\",
        ":/users/",
    ]
    .iter()
    .any(|x| lower.contains(x))
    {
        return true;
    }
    static URLS: OnceLock<regex::Regex> = OnceLock::new();
    let urls = URLS.get_or_init(|| regex::Regex::new(r#"https?://[^\s\"'<>\\)]+"#).expect("static regex"));
    for item in urls.find_iter(text) {
        if let Ok(url) = reqwest::Url::parse(item.as_str()) {
            let host = url.host_str().unwrap_or("");
            if !url.username().is_empty()
                || url.password().is_some()
                || host == "localhost"
                || [".internal", ".local", ".lan", ".localhost"]
                    .iter()
                    .any(|s| host.ends_with(s))
            {
                return true;
            }
            if let Ok(ip) = host.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
                if !crate::media_network::public_ip(ip) {
                    return true;
                }
            }
        }
    }
    static TOKEN: OnceLock<regex::Regex> = OnceLock::new();
    TOKEN.get_or_init(|| regex::Regex::new(r"\b(sk-|gh[pousr]_|github_pat_)[A-Za-z0-9_-]{20,}").expect("static regex"))
        .is_match(text)
}
fn sensitive_json(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(k, v)| {
            let key = k.to_lowercase().replace(['_', '-'], "");
            ([
                "apikey",
                "accesstoken",
                "refreshtoken",
                "password",
                "secret",
                "clientsecret",
                "authorization",
                "privatekey",
            ]
            .contains(&key.as_str())
                && !v.is_null()
                && v != ""
                && v != false)
                || sensitive_json(v)
        }),
        Value::Array(values) => values.iter().any(sensitive_json),
        Value::String(s) => sensitive_text(s),
        _ => false,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum FileUse { Publish, Verify { catalog: bool } }

fn collect(
    root: &Path,
    current: &Path,
    has_wasm: bool,
    usage: FileUse,
    files: &mut BTreeMap<String, Vec<u8>>,
    total: &mut usize,
) -> Result<(), String> {
    for entry in fs::read_dir(current).map_err(|_| "无法读取组件文件")? {
        let entry = entry.map_err(|_| "无法读取组件目录")?;
        let ty = entry.file_type().map_err(|_| "无法检查组件文件")?;
        if ty.is_symlink() {
            return Err("资源包不允许符号链接".into());
        }
        let path = entry.path();
        let name = path
            .strip_prefix(root)
            .map_err(|_| "组件路径越界")?
            .to_string_lossy()
            .replace('\\', "/");
        if ty.is_dir() {
            if name.split('/').count() > 8 || (usage != FileUse::Publish && !["runtime", "assets", "pc", "licenses"].contains(&name.as_str())) {
                return Err("资源包中包含非发布目录，请移出私人文件后重试".into());
            }
            collect(root, &path, has_wasm, usage, files, total)?;
        } else if ty.is_file() {
            if name == WASM_MODULE && !has_wasm {
                return Err("组件在准备发布期间发生变化，请重试".into());
            }
            if let FileUse::Verify { catalog } = usage {
                if !(allowed_file(&name) || catalog && name == crate::component_extension::CATALOG_PATH) {
                    return Err(format!("不可导入的文件：{name}"));
                }
            }
            if usage == FileUse::Publish && name != "assets/.keep" && name.split('/').any(|part| {
                let lower = part.to_ascii_lowercase();
                part.starts_with('.') || matches!(lower.as_str(), "credentials" | "credentials.json" | "id_rsa" | "id_ed25519")
                    || [".pem", ".p8", ".p12", ".pfx", ".key", ".keystore"].iter().any(|suffix| lower.ends_with(suffix))
            }) {
                return Err(format!("不可发布的文件：{name}"));
            }
            let limit = if usage == FileUse::Publish { MAX_PACKAGE as u64 } else { file_limit(&name) };
            if files.len() >= 128
                || entry.metadata().map_err(|_| "无法检查资源大小")?.len() > limit
            {
                return Err("组件资源超出发布预算".into());
            }
            let bytes = crate::clawpkg::read_clawpkg_source_file(&path, limit)?;
            *total += bytes.len();
            if *total > 16 * 1024 * 1024 {
                return Err("组件展开大小超过 16 MiB".into());
            }
            let text = std::str::from_utf8(&bytes);
            if name.ends_with(".json") {
                match serde_json::from_slice::<Value>(&bytes) {
                    Ok(value) if sensitive_json(&value) => return Err(format!("{name} 可能含敏感配置，请检查")),
                    Err(_) if usage != FileUse::Publish => return Err("组件 JSON 无效".into()),
                    _ => {}
                }
            }
            let declared_text = name.ends_with(".txt") || name.ends_with(".md") || name == crate::component_python::PATH;
            if (usage == FileUse::Publish || declared_text) && text.is_ok_and(sensitive_text) {
                return Err(format!("{name} 可能含密钥、内部地址或个人路径，请检查"));
            }
            if usage != FileUse::Publish && declared_text && text.is_err() {
                return Err("声明文件需为 UTF-8".into());
            }
            files.insert(name, bytes);
        } else {
            return Err("资源包含特殊文件".into());
        }
    }
    Ok(())
}
fn public_content_hash(path:&Path, embedded_cover:bool)->Result<String,String>{
    let mut files=BTreeMap::new();let mut total=0;
    collect(path,path,path.join(WASM_MODULE).is_file(),FileUse::Verify { catalog: true },&mut files,&mut total)?;
    // Earlier public archives omitted these files. Compare the exact file
    // set advertised by that release when checking a same-version download.
    if !embedded_cover {
        files.remove(crate::clawpkg::HACHI_COVER_PATH);
        if !files.contains_key(WASM_MODULE) { files.remove("hachiapp.json"); }
    }
    let mut hash=Sha256::new();for (name,bytes) in files{hash.update(name.as_bytes());hash.update([0]);hash.update(bytes);hash.update([0]);}
    Ok(format!("{:x}",hash.finalize()))
}
fn cache_cover(home:&Path,id:&str,work:&Value)->Result<(),String>{
    let Some(hash)=work["covers"].as_array().and_then(|v|v.first()).and_then(Value::as_str).filter(|v|valid_hash(v)) else{return Ok(());};
    let bytes=response_bytes(network::send(home,&format!("{ORIGIN}/api/v1/images/{hash}"),None,Default::default())?,2*1024*1024)?;
    if digest(&bytes)!=hash{return Err("Community cover digest mismatch".into());}
    let mut reader=image::ImageReader::new(Cursor::new(&bytes)).with_guessed_format().map_err(|e|e.to_string())?;
    let mut limits=image::Limits::default();limits.max_image_width=Some(2048);limits.max_image_height=Some(2048);limits.max_alloc=Some(24*1024*1024);reader.limits(limits);
    if reader.format()!=Some(image::ImageFormat::Jpeg){return Err("Invalid community cover".into());}
    reader.decode().map_err(|e|e.to_string())?;
    let dir=root(home).join("covers");fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    let content=work["contentHash"].as_str().filter(|v|valid_hash(v)).ok_or("Invalid content hash")?;
    let mut file=tempfile::NamedTempFile::new_in(&dir).map_err(|e|e.to_string())?;file.write_all(&bytes).map_err(|e|e.to_string())?;
    file.persist(dir.join(format!("{id}-{}.jpg",&content[..16]))).map_err(|e|e.to_string())?;Ok(())
}
#[derive(Deserialize)]
struct PublicationEntry {
    id: String,
    #[serde(default)] name: String,
    #[serde(default)] version: String,
    #[serde(default)] description: String,
    #[serde(default)] kind: Option<String>,
    #[serde(skip)] cover_data_url: Option<String>,
}
struct Prepared {
    entry: PublicationEntry,
    files: BTreeMap<String, Vec<u8>>,
    hash: String,
    archive: Vec<u8>,
    expanded: usize,
}
// Validate the complete downloaded content before the library is mutated. The
// archive digest authenticates transport; this binds its manifest and every file
// to the published identity, including the full (not display-truncated) hash.
fn verify_download(bytes: &[u8], work: &Value) -> Result<bool, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| "组件压缩包无效")?;
    if archive.has_duplicate_names() {
        return Err("组件包含重复路径".into());
    }
    if archive.len() > 128 {
        return Err("资源包文件过多".into());
    }
    let mut files = BTreeMap::new();
    let mut names = std::collections::BTreeSet::new();
    let mut total = 0;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|_| "无法读取组件压缩包")?;
        let name = file.name().map_err(|_| "组件压缩包文件名无效")?.into_owned();
        let limit = file_limit(&name);
        if file.is_dir()
            || !(allowed_file(&name) || work["official"] == true && name == crate::component_extension::CATALOG_PATH)
            || !names.insert(name.to_lowercase())
            || file.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
            || file.size() > limit
        {
            return Err("组件包含不允许的文件、重复路径或链接".into());
        }
        let mut data = Vec::new();
        (&mut file)
            .take(limit + 1)
            .read_to_end(&mut data)
            .map_err(|_| "组件包读取失败")?;
        total += data.len();
        if data.len() as u64 > limit || total > 16 * 1024 * 1024 {
            return Err("组件包展开超出预算".into());
        }
        if name.ends_with(".json")
            && sensitive_json(
                &serde_json::from_slice::<Value>(&data).map_err(|_| "组件 JSON 无效")?,
            )
        {
            return Err("组件包含敏感数据，已停止导入".into());
        }
        files.insert(name, data);
    }
    let manifest: Value =
        serde_json::from_slice(files.get("component.json").ok_or("缺少组件清单")?)
            .map_err(|_| "组件清单无效")?;
    if manifest["id"] != work["id"] || manifest["version"] != work["version"] {
        return Err("组件身份或版本不匹配，未导入".into());
    }
    let has_wasm = files.contains_key(WASM_MODULE);
    if (has_wasm || files.contains_key(crate::clawpkg::HACHI_COVER_PATH)) && !files.contains_key("hachiapp.json") {
        return Err("WASM 文件或包清单不完整，未导入".into());
    }
    let catalog = crate::component_extension::CATALOG_PATH;
    let extension = files.get("pc/extension.json")
        .map(|data| crate::component_extension::parse(data))
        .transpose()?;
    let declaration = extension.as_ref().and_then(|value| value.search.catalog.as_deref());
    match (declaration, files.get(catalog)) {
        (Some(path), Some(bytes)) if path == catalog => {
            crate::component_extension::Extension::validate_catalog_bytes(bytes)?;
        }
        (None, None) => {}
        _ => return Err("包内电台目录与 PC 扩展声明不匹配".into()),
    }
    validate_numbered_frames(&files)?;
    validate_public_application(&files)?;
    let mut hash = Sha256::new();
    for (name, data) in files {
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(data);
        hash.update([0]);
    }
    if work["contentHash"].as_str() != Some(format!("{:x}", hash.finalize()).as_str()) {
        return Err("组件文件摘要不匹配，未导入".into());
    }
    Ok(has_wasm)
}
fn install_download(
    home: &Path, id: &str, version: &str, hash: &str, work: &Value, bytes: &[u8],
    base: &crate::component_library::DownloadBase,
    before_import: impl FnOnce() -> Result<(), String>,
) -> Result<crate::component_library::ComponentLibraryEntry, String> {
    if digest(bytes) != hash || work["packageBytes"].as_u64() != Some(bytes.len() as u64) {
        return Err("下载内容完整性校验失败，未导入组件".into());
    }
    let has_wasm = verify_download(bytes, work)?;
    let temp = tempfile::tempdir().map_err(|_| "无法创建下载暂存区")?;
    let archive = temp.path().join(if has_wasm {
        "package.hachiapp"
    } else {
        "package.clawpkg"
    });
    fs::write(&archive, bytes).map_err(|_| "无法暂存下载")?;
    // Canonical server ZIPs store files only, so an empty assets directory
    // can be absent. Recreate it after verification without changing any bytes.
    let staged = temp.path().join("package");
    crate::component_library::extract_zip_safe(&archive, &staged)?;
    fs::create_dir_all(staged.join("assets")).map_err(|_| "无法暂存组件素材目录")?;
    let validation = crate::clawpkg::validate_clawpkg_at_path(&staged)?;
    if !validation.ok {
        return Err(format!("下载的组件未通过本地 PetUI 校验：{}", validation.errors.join("；")));
    }
    if validation.manifest.as_ref().is_none_or(|manifest| manifest.id != id) {
        return Err("下载的组件清单与作品不匹配".into());
    }
    let entry = crate::component_library::publish_download(home, id, &staged, base, before_import)?;
    if entry.version_hash
        != work["contentHash"]
            .as_str()
            .unwrap_or("")
            .get(..16)
            .unwrap_or("")
        || entry.version != version
    {
        return Err("导入后的组件版本不匹配，请勿安装".into());
    }
    Ok(entry)
}
// Keep pixel and palette chunks byte-identical when removing publication metadata.
fn publication_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let invalid = || "组件封面 PNG 数据不完整".to_string();
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") { return Err(invalid()); }
    let mut clean = bytes[..8].to_vec();
    let mut chunks = &bytes[8..];
    while chunks.len() >= 12 {
        let size = u32::from_be_bytes(chunks[..4].try_into().unwrap()) as usize;
        let (chunk, rest) = chunks.split_at_checked(size.checked_add(12).ok_or_else(invalid)?).ok_or_else(invalid)?;
        let kind = &chunk[4..8];
        if !matches!(kind, b"tEXt" | b"iTXt" | b"zTXt" | b"eXIf") { clean.extend_from_slice(chunk); }
        if kind == b"IEND" { return Ok(clean); }
        chunks = rest;
    }
    Err(invalid())
}

fn prepare(home: &Path, path: &str) -> Result<Prepared, String> {
    let source = PathBuf::from(path);
    let canonical = source.canonicalize().map_err(|_| "组件源不存在")?;
    let library = crate::component_library::library_root(home)
        .canonicalize()
        .map_err(|_| "正式本地组件库不可用")?;
    if !canonical.starts_with(&library)
        || canonical
            .strip_prefix(&library)
            .map_err(|_| "组件源无效")?
            .components()
            .count()
            != 2
        || source
            .symlink_metadata()
            .map_err(|_| "无法检查组件源")?
            .file_type()
            .is_symlink()
    {
        return Err("只能发布正式本地组件库中的完整组件".into());
    }
    let mut files = BTreeMap::new();
    let mut expanded = 0;
    collect(&canonical, &canonical, canonical.join(WASM_MODULE).is_file(), FileUse::Publish, &mut files, &mut expanded)?;
    // Only transmit the exact bytes registered by the library. A newly added
    // file or a changed resource must be explicitly imported by its author.
    let mut original = Sha256::new();
    for (name, data) in &files {
        original.update(name.as_bytes()); original.update([0]); original.update(data); original.update([0]);
    }
    let original = format!("{:x}", original.finalize());
    if canonical.file_name().and_then(|v| v.to_str()) != Some(&original[..16]) {
        return Err("本地组件文件已变化，请重新导入后再发布".into());
    }
    let mut entry: PublicationEntry = serde_json::from_slice(files.get("component.json").ok_or("缺少组件身份")?)
        .map_err(|_| "无法读取组件身份")?;
    if canonical.parent().and_then(Path::file_name).and_then(|v| v.to_str()) != Some(entry.id.as_str()) {
        return Err("组件身份与本地库不一致".into());
    }
    let local = state(home)?;
    if local.downloaded.contains_key(&entry.id) && !local.owned.contains_key(&entry.id) {
        return Err("下载的作品需使用新 ID 并注明来源与授权后再发布".into());
    }
    if let Some(cover) = files.get_mut(crate::clawpkg::HACHI_COVER_PATH) {
        let clean = publication_png(cover)?;
        expanded -= cover.len() - clean.len();
        *cover = clean;
        if crate::clawpkg::require_publication_cover(Some(cover)).is_ok() {
            entry.cover_data_url = Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(&*cover)));
        }
    }
    // Supply the legacy dashboard projection when the desktop knows this
    // format. Newer runtimes are forwarded intact for server-side review.
    let preview_path = "negative-screen.json";
    let prior_preview = files.get(preview_path).map(Vec::as_slice);
    if let Some(preview) = files.get("runtime/widget.json")
        .and_then(|data| serde_json::from_slice::<Value>(data).ok())
        .and_then(|runtime| crate::clawpkg::initial_host_preview(&runtime, prior_preview).ok().flatten()) {
        expanded = expanded - prior_preview.map_or(0, <[u8]>::len) + preview.len();
        if expanded > 16 * 1024 * 1024 { return Err("组件展开大小超过 16 MiB".into()); }
        files.insert(preview_path.into(), preview);
    }
    let mut hash = Sha256::new();
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in &files {
        hash.update(name.as_bytes());
        hash.update([0]);
        hash.update(bytes);
        hash.update([0]);
        archive
            .start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated)
                    .unix_permissions(0o644),
            )
            .map_err(|_| "无法打包组件")?;
        archive.write_all(bytes).map_err(|_| "无法打包组件")?;
    }
    let archive = archive.finish().map_err(|_| "无法完成资源包")?.into_inner();
    if archive.len() > MAX_PACKAGE {
        return Err("压缩组件包超过 8 MiB".into());
    }
    Ok(Prepared {
        entry,
        files,
        hash: format!("{:x}", hash.finalize()),
        archive,
        expanded,
    })
}

fn apply_unlist_receipt(local: &mut LocalState, id: &str, result: &Value) -> Result<bool, String> {
    if result["id"] != id || result["available"] != false {
        return Err("服务端下架回执不匹配，请刷新我的创作核对".into());
    }
    let Some(object) = local.owned.get_mut(id).and_then(Value::as_object_mut) else {
        return Ok(false);
    };
    object.insert("available".into(), json!(false));
    if object.get("status").and_then(Value::as_str) == Some("pending") {
        object.insert("status".into(), json!("withdrawn"));
    }
    object.insert("afterUnlist".into(), json!(false));
    if let Some(published) = object.get_mut("published").and_then(Value::as_object_mut) {
        published.insert("available".into(), json!(false));
        published.insert("unlistedBy".into(), json!("author"));
        published.insert("canRepublish".into(), json!(true));
    }
    Ok(true)
}

fn check_server_publication(home: &Path, prepared: &Prepared) -> Result<Vec<String>, String> {
    let result = request(
        home,
        "/api/v1/works/preflight",
        Some(json!({"package": base64::engine::general_purpose::STANDARD.encode(&prepared.archive)})),
        true,
        false,
    )?;
    if result["ok"] != true || result["id"] != prepared.entry.id
        || result["contentHash"] != prepared.hash
    {
        return Err("社区预检结果与组件包不一致，请重新检查".into());
    }
    Ok(serde_json::from_value(result["warnings"].clone()).unwrap_or_default())
}

pub fn execute(home: &Path, input: CommunityInput, progress: Option<&dyn Fn(u64, Option<u64>)>) -> Result<Value, String> {
    execute_with_cache(home, None, input, progress).map_err(String::from)
}

pub fn execute_with_cache(
    home: &Path,
    preview_cache_dir: Option<&Path>,
    input: CommunityInput,
    progress: Option<&dyn Fn(u64, Option<u64>)>,
) -> Result<Value, CommunityError> {
    let id = input.id.as_deref().unwrap_or("");
    if !id.is_empty()
        && !safe_id(id)
        && !(matches!(
            input.action.as_str(),
            "image" | "appearanceMedia" | "appearanceOwnerPreview" | "appearancePreviewFetch"
        ) && valid_hash(id))
    {
        return Err("组件标识无效".to_string().into());
    }
    match input.action.as_str() {
        "appearanceBrowse" | "appearanceMine" | "appearanceFavorites" => {
            let path = match input.action.as_str() {
                "appearanceMine" => "/api/v1/appearances/mine",
                "appearanceFavorites" => "/api/v1/appearances/favorites",
                _ => "/api/v1/appearances",
            };
            request_classified(home, &with_query(path, &[("offset", input.offset.unwrap_or(0).to_string())]),
                    None, input.action == "appearanceMine", true)
        }
        _ => execute_other(home, preview_cache_dir, input, progress).map_err(CommunityError::Message),
    }
}

fn execute_other(
    home: &Path,
    preview_cache_dir: Option<&Path>,
    input: CommunityInput,
    progress: Option<&dyn Fn(u64, Option<u64>)>,
) -> Result<Value, String> {
    let id = input.id.as_deref().unwrap_or("");
    match input.action.as_str() {
        "appearanceUpload" | "appearanceSubmit" => {
            let path = if input.action == "appearanceUpload" { "/api/v1/appearances/uploads" } else { "/api/v1/appearances" };
            request(home, path, Some(input.metadata.ok_or("缺少形象资料")?), true, true)
        }
        "appearanceDetail" if safe_id(id) => request(home, &format!("/api/v1/appearances/{id}"), None, false, true),
        "appearanceFavorite" if safe_id(id) => request(home, &format!("/api/v1/appearances/{id}/favorite"),
            Some(json!({"active":input.active.ok_or("缺少收藏状态")?})), false, true),
        "appearancePreviewCacheStatus" => {
            let mut cached = serde_json::Map::new();
            if let Some(cache_dir) = preview_cache_dir {
                for hash in input.hashes.unwrap_or_default().into_iter().take(MAX_PREVIEW_CACHE_QUERY_HASHES) {
                    if let Some(path) = preview_cache_hit(cache_dir, &hash) {
                        cached.insert(
                            hash.clone(),
                            json!({
                                "path": path.to_string_lossy(),
                                "relativePath": preview_cache_relative_path(&hash),
                            }),
                        );
                    }
                }
            }
            Ok(json!({ "cached": cached }))
        }
        "appearancePreviewCancel" => {
            PREVIEW_HOVER_EPOCH.fetch_add(1, Ordering::SeqCst);
            PREVIEW_PREFETCH_EPOCH.fetch_add(1, Ordering::SeqCst);
            Ok(json!({ "ok": true }))
        }
        "appearancePreviewFetch" if valid_hash(id) => {
            let is_hover = input.priority.as_deref().unwrap_or("hover") != "prefetch";
            let force_refresh = input.force_refresh.unwrap_or(false);
            if !force_refresh {
                if let Some(path) = preview_cache_dir.and_then(|dir| preview_cache_hit(dir, id)) {
                    touch_preview_cache_file(&path);
                    return Ok(json!({
                        "hash": id,
                        "path": path.to_string_lossy(),
                        "relativePath": preview_cache_relative_path(id),
                        "cached": true,
                    }));
                }
            } else if let Some(path) = preview_cache_dir.and_then(|dir| preview_cache_path(dir, id)) {
                let _ = fs::remove_file(path);
            }
            let hover_epoch = if is_hover {
                let next = PREVIEW_HOVER_EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
                PREVIEW_PREFETCH_EPOCH.fetch_add(1, Ordering::SeqCst);
                next
            } else {
                PREVIEW_HOVER_EPOCH.load(Ordering::SeqCst)
            };
            let prefetch_epoch = if is_hover {
                0
            } else {
                PREVIEW_PREFETCH_EPOCH.fetch_add(1, Ordering::SeqCst) + 1
            };
            let should_cancel = || {
                if is_hover {
                    PREVIEW_HOVER_EPOCH.load(Ordering::SeqCst) != hover_epoch
                } else {
                    PREVIEW_HOVER_EPOCH.load(Ordering::SeqCst) != hover_epoch
                        || PREVIEW_PREFETCH_EPOCH.load(Ordering::SeqCst) != prefetch_epoch
                }
            };
            if should_cancel() {
                return Ok(json!({ "hash": id, "cancelled": true }));
            }
            let url = format!("{ORIGIN}/api/v1/appearances/media/{id}");
            let headers = community_headers(home, false, false)?;
            let response = network::send(home, &url, None, headers)?;
            if should_cancel() {
                return Ok(json!({ "hash": id, "cancelled": true }));
            }
            let bytes = match receive_response_cancellable(response, 16 * 1024 * 1024, progress, &should_cancel) {
                Ok(bytes) => bytes,
                Err(err) if err == media_stream::CANCELLED => {
                    return Ok(json!({ "hash": id, "cancelled": true }));
                }
                Err(err) => return Err(err),
            };
            if digest(&bytes) != id {
                return Err("形象素材校验失败，请重试".into());
            }
            if let Some(cache_dir) = preview_cache_dir {
                let path = write_preview_cache(cache_dir, id, &bytes)?;
                return Ok(json!({
                    "hash": id,
                    "path": path.to_string_lossy(),
                    "relativePath": preview_cache_relative_path(id),
                    "cached": false,
                }));
            }
            Ok(json!({
                "hash": id,
                "base64": base64::engine::general_purpose::STANDARD.encode(bytes),
                "cached": false,
            }))
        }
        "appearanceMedia" | "appearanceOwnerPreview" if valid_hash(id) => {
            let owner = input.action == "appearanceOwnerPreview";
            if !owner {
                if let Some(path) = preview_cache_dir.and_then(|dir| preview_cache_hit(dir, id)) {
                    if let Ok(bytes) = fs::read(&path) {
                        if digest(&bytes) == id {
                            touch_preview_cache_file(&path);
                            if let Some(report) = progress {
                                let len = bytes.len() as u64;
                                report(len, Some(len));
                            }
                            return Ok(Value::String(base64::engine::general_purpose::STANDARD.encode(bytes)));
                        }
                        let _ = fs::remove_file(&path);
                    }
                }
            }
            let prefix = if owner { "mine/media" } else { "media" };
            let url = format!("{ORIGIN}/api/v1/appearances/{prefix}/{id}");
            let headers = community_headers(home, owner, false)?;
            let bytes = receive_response(network::send(home, &url, None, headers)?, 16 * 1024 * 1024, progress)?;
            if digest(&bytes) != id { return Err("形象素材校验失败，请重试".into()); }
            Ok(Value::String(base64::engine::general_purpose::STANDARD.encode(bytes)))
        }
        "browse" => request(
            home,
            &with_query(
                "/api/v1/works",
                &[
                    (
                        "q",
                        input.query.unwrap_or_default().chars().take(80).collect(),
                    ),
                    ("category", input.category.unwrap_or_default()),
                    ("order", input.order.unwrap_or_else(|| "featured".into())),
                    ("offset", input.offset.unwrap_or(0).to_string()),
                ],
            ),
            None,
            false,
            false,
        ),
        "rankings" => request(
            home,
            &with_query(
                "/api/v1/rankings",
                &[
                    ("metric", input.metric.unwrap_or_else(|| "downloads".into())),
                    ("window", input.window.unwrap_or_else(|| "7d".into())),
                ],
            ),
            None,
            false,
            false,
        ),
        "detail" => request(home, &format!("/api/v1/works/{id}"), None, false, true),
        "comments" => request(
            home,
            &with_query(
                &format!("/api/v1/works/{id}/comments"),
                &[("offset", input.offset.unwrap_or(0).to_string())],
            ),
            None,
            false,
            false,
        ),
        "config" => Ok(
            json!({"baseUrl":ORIGIN,"contactUrl":"https://github.com/ai-maker-lab/HachimoDock/issues","schemaVersion":1}),
        ),
        "local" => {
            let mut value =
                serde_json::to_value(state(home)?).map_err(|_| "社区来源状态不可读取")?;
            value["reservedIds"] = json!(RESERVED);
            Ok(value)
        }
        "mine" => {
            let _lock = MUTATION.lock().map_err(|_| "社区操作繁忙")?;
            let endpoint = match input.offset {
                Some(offset) => with_query("/api/v1/mine", &[("offset", offset.to_string())]),
                None => "/api/v1/mine".to_owned(),
            };
            let result = request(home, &endpoint, None, true, false)?;
            let mut local = state(home)?;
            if let Some(items) = result["items"].as_array() {
                for work in items {
                    if let Some(id) = work["id"].as_str().filter(|s| safe_id(s)) {
                        local.owned.insert(id.into(), work.clone());
                    }
                }
            }
            save(home, &local)?;
            Ok(result)
        }
        "image" => {
            if !valid_hash(id) {
                return Err("截图标识无效".into());
            }
            let cache = IMAGE_CACHE.get_or_init(|| Mutex::new(BTreeMap::new()));
            if let Ok(cache) = cache.lock() {
                if let Some(value) = cache.get(id) {
                    return Ok(json!({"dataUrl":value}));
                }
            }
            let bytes = response_bytes(
                network::send(home,&format!("{ORIGIN}/api/v1/images/{id}"),None,Default::default())?,
                2 * 1024 * 1024,
            )?;
            if digest(&bytes) != id {
                return Err("截图完整性校验失败".into());
            }
            let mut reader = image::ImageReader::new(Cursor::new(&bytes))
                .with_guessed_format()
                .map_err(|_| "截图格式无效")?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(2048);
            limits.max_image_height = Some(2048);
            limits.max_alloc = Some(24 * 1024 * 1024);
            reader.limits(limits);
            if reader.format() != Some(image::ImageFormat::Jpeg) {
                return Err("社区截图格式不受支持".into());
            }
            reader.decode().map_err(|_| "截图解码失败")?;
            let value = format!(
                "data:image/jpeg;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            );
            if let Ok(mut cache) = cache.lock() {
                if cache.len() >= 40 {
                    cache.pop_first();
                }
                cache.insert(id.into(), value.clone());
            }
            Ok(json!({"dataUrl":value}))
        }
        "prepare" => {
            let prepared = prepare(home, input.path.as_deref().ok_or("请选择本地组件")?)?;
            let warnings = check_server_publication(home, &prepared)?;
            let share: Value = prepared.files.get("share.json")
                .and_then(|bytes| serde_json::from_slice(bytes).ok()).unwrap_or(Value::Null);
            let manifest: Value = prepared.files.get("component.json")
                .and_then(|bytes| serde_json::from_slice(bytes).ok()).unwrap_or(Value::Null);
            let metadata = |key: &str| share.get(key).and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty()).or_else(|| manifest.get(key).and_then(Value::as_str)).unwrap_or("");
            let license = prepared
                .files
                .get("LICENSE.txt")
                .is_some_and(|b| !b.is_empty());
            Ok(
                json!({"id":prepared.entry.id,"name":prepared.entry.name,"version":prepared.entry.version,"summary":metadata("summary"),"category":metadata("category"),"releaseNotes":metadata("releaseNotes"),"description":if metadata("description").is_empty(){prepared.entry.description.as_str()}else{metadata("description")},"kind":prepared.entry.kind,"contentHash":prepared.hash,"packageBytes":prepared.archive.len(),"expandedBytes":prepared.expanded,"files":prepared.files.keys().collect::<Vec<_>>(),"warnings":warnings,"hasLicense":license,"serverChecked":true,"canPublish":true,"coverDataUrl":prepared.entry.cover_data_url,"warning":"社区预检通过。提交后进入审核。"}),
            )
        }
        "publish" => {
            let _lock = MUTATION.lock().map_err(|_| "社区操作繁忙")?;
            let prepared = prepare(home, input.path.as_deref().ok_or("请选择本地组件")?)?;
            if input.expected_content_hash.as_deref() != Some(prepared.hash.as_str()) {
                return Err("组件文件在预览后发生变化，请重新检查再发布".into());
            }
            let covers = input.covers.unwrap_or_default();
            if covers.len() > 2
                || covers.iter().any(|s| s.len() > 3 * 1024 * 1024)
            {
                return Err("最多可附两张不超过 2 MiB 的截图".into());
            }
            let metadata = input.metadata.ok_or("缺少作品介绍")?;
            if sensitive_json(&metadata) {
                return Err("作品介绍可能含内部地址或敏感信息，请检查".into());
            }
            let result = request(
                home,
                "/api/v1/works",
                Some(
                    json!({"requestId":input.request_id.ok_or("缺少发布请求编号")?,"metadata":metadata,"package":base64::engine::general_purpose::STANDARD.encode(&prepared.archive),"covers":covers}),
                ),
                true,
                true,
            )?;
            if result["id"] != prepared.entry.id || result["contentHash"] != prepared.hash {
                return Err("服务端发布回执不匹配，请刷新我的创作核对，不要重复创建作品".into());
            }
            let mut local = state(home)?;
            local.owned.insert(prepared.entry.id, result.clone());
            save(home, &local)?;
            Ok(result)
        }
        "download" => {
            let _lock = MUTATION.lock().map_err(|_| "社区操作繁忙")?;
            if !safe_id(id) {
                return Err("此社区组件标识不可下载".into());
            }
            let mut local = state(home)?;
            let base = crate::component_library::download_base(home, id)?;
            let ticket = request(
                home,
                &format!("/api/v1/works/{id}/download"),
                Some(json!({})),
                false,
                true,
            )?;
            let work = &ticket["work"];
            if let Some(expected) = input.expected_content_hash.as_deref() {
                if work["contentHash"].as_str() != Some(expected) {
                    return Err("社区版本已变化，请刷新详情并重新确认下载".into());
                }
            }
            if reserved(id) && work["official"] != true {
                return Err("保留组件 ID 只接受社区服务器认证的维护者作品".into());
            }
            if work["requirements"]["media"] == "audio.player" {
                return Err("此音源尚未开放，暂不支持下载".into());
            }
            let hash = work["sha256"]
                .as_str()
                .filter(|s| valid_hash(s))
                .ok_or("下载摘要无效")?;
            if work["id"] != id {
                return Err("下载回执与作品不匹配".into());
            }
            let version = work["version"].as_str().ok_or("版本无效")?;
            if let Some(existing) = &base.entry {
                let official_bundled = work["official"] == true && existing.is_bundled_copy;
                if !official_bundled && !local.downloaded.contains_key(id) && !local.owned.contains_key(id) {
                    return Err("本机已有同 ID 的非社区组件，已停止下载，避免覆盖你的创作".into());
                }
                let local_version = semver::Version::parse(&existing.version).map_err(|_| "本机组件版本待核对")?;
                let remote_version = semver::Version::parse(version).map_err(|_| "社区组件版本无效")?;
                if local_version > remote_version {
                    return Err("本机版本更高，已阻止降级".into());
                }
                if local_version == remote_version && !official_bundled
                    && public_content_hash(Path::new(&existing.path), work["files"].as_array()
                        .is_some_and(|names| names.iter().any(|name| name == crate::clawpkg::HACHI_COVER_PATH)))?.as_str() != work["contentHash"].as_str().unwrap_or("")
                {
                    return Err("本机同版本内容不同，已停止覆盖".into());
                }
            }
            let bytes = response_bytes(
                network::send(home,&format!("{ORIGIN}/api/v1/packages/{hash}"),None,Default::default())?,
                MAX_PACKAGE as u64,
            )?;
            let entry = install_download(home, id, version, hash, work, &bytes, &base, || {
                local.downloaded.insert(id.into(), work.clone());
                save(home, &local)
            })?;
            // The separately fetched cover is optional and does not affect installation.
            if entry.cover_data_url.is_none() { if let Err(error) = cache_cover(home, id, work) {
                eprintln!("[community] cover: {error}");
            } }
            let confirmed = request(
                home,
                &format!("/api/v1/works/{id}/confirm-download"),
                Some(json!({"ticket":ticket["ticket"],"sha256":hash})),
                false,
                true,
            )
            .is_ok();
            Ok(json!({"entry":entry,"work":work,"downloadCountConfirmed":confirmed}))
        }
        "like" => request(
            home,
            &format!("/api/v1/works/{id}/like"),
            Some(json!({"active":input.active.ok_or("缺少点赞状态")?})),
            false,
            true,
        ),
        "comment" => request(
            home,
            &format!("/api/v1/works/{id}/comments"),
            Some(
                json!({"name":input.name.ok_or("请填写显示名")?,"text":input.text.ok_or("请填写评论")?,"requestId":input.request_id.ok_or("缺少评论编号")?}),
            ),
            false,
            true,
        ),
        "unlist" => {
            let _lock = MUTATION.lock().map_err(|_| "社区操作繁忙")?;
            if !safe_id(id) {
                return Err("组件标识无效".into());
            }
            let result = request(
                home,
                &format!("/api/v1/works/{id}/unlist"),
                Some(json!({})),
                true,
                false,
            )
            .map_err(|error| {
                if error == "接口不存在" {
                    "当前社区服务暂不支持自助下架，请稍后重试或联系开发者".into()
                } else {
                    error
                }
            })?;
            let mut local = state(home)?;
            if apply_unlist_receipt(&mut local, id, &result)? {
                save(home, &local)?;
            }
            Ok(result)
        }
        _ => Err("未知社区操作".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_identity_ignores_only_nonpublished_cover_and_declarative_envelope() {
        let root=tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("pc")).unwrap();
        fs::write(root.path().join("component.json"),br#"{"id":"sample"}"#).unwrap();
        let hash=public_content_hash(root.path(),false).unwrap();
        fs::write(root.path().join("pc/cover.png"),b"cover").unwrap();
        fs::write(root.path().join("hachiapp.json"),br#"{"format":"hachiapp/1"}"#).unwrap();
        assert_eq!(hash,public_content_hash(root.path(),false).unwrap());
        assert_ne!(hash,public_content_hash(root.path(),true).unwrap());
        fs::write(root.path().join("component.json"),br#"{"id":"changed"}"#).unwrap();
        assert_ne!(hash,public_content_hash(root.path(),false).unwrap());
        assert!(allowed_file("assets/intro.mp4"));
        assert!(!allowed_file("assets/intro.exe"));
    }
    #[test]
    fn public_endpoint_and_paths() {
        assert!(ORIGIN.starts_with("https://"));
        assert!(!safe_id("../x"));
        assert!(safe_id("focus-timer"));
        assert!(reserved("stock-watchlist"));
        assert!(!allowed_file("private/key.pem"));
        assert!(allowed_file("LICENSE.txt"));
        assert!(allowed_file("licenses/font-LICENSE.txt"));
        assert!(allowed_file("pc/application.json"));
        assert!(allowed_file("pc/wasm-config.json"));
        assert!(!allowed_file("pc/wasm-config.json.bak"));
        assert!(!allowed_file("pc/other-config.json"));
        assert!(!allowed_file("pc/player.json"));
        assert!(!allowed_file("assets/a.js"));
    }
    #[test]
    fn local_music_declaration_can_be_shared_without_local_player_data() {
        let home = tempfile::tempdir().unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../candidate-clawpkgs/local-music-player");
        let draft = home.path().join("draft");
        let mut files = BTreeMap::new();
        collect(&source, &source, false, FileUse::Verify { catalog: false }, &mut files, &mut 0).unwrap();
        for (name, bytes) in files {
            let path = draft.join(name); fs::create_dir_all(path.parent().unwrap()).unwrap(); fs::write(path, bytes).unwrap();
        }
        fs::create_dir_all(draft.join("assets")).unwrap();
        let legacy = crate::component_library::publish_source(home.path(), &draft).unwrap();
        assert!(prepare(home.path(), &legacy.path).unwrap().entry.cover_data_url.is_none());
        fs::write(draft.join("hachiapp.json"),json!({"format":"hachiapp/1","id":legacy.id}).to_string()).unwrap();
        fs::write(draft.join("pc/cover.png"),include_bytes!("../../builtin-clawpkgs/hachimi-notes/pc/cover.png")).unwrap();
        let entry = crate::component_library::publish_source(home.path(), &draft).unwrap();
        let package = prepare(home.path(), &entry.path).unwrap();
        assert!(package.files.contains_key("pc/application.json"));
        assert!(package.files.contains_key("pc/cover.png"));
        let work = json!({"id": entry.id, "version": entry.version, "contentHash": package.hash,
            "packageBytes":package.archive.len()});
        assert_eq!(verify_download(&package.archive, &work), Ok(false));
        let other_home = tempfile::tempdir().unwrap();
        let installed = install_download(other_home.path(), &entry.id, &entry.version,
            &digest(&package.archive), &work, &package.archive,
            &crate::component_library::download_base(other_home.path(), &entry.id).unwrap(), || Ok(())).unwrap();
        assert_eq!(installed.cover_data_url, entry.cover_data_url);
        let mut src_tile = Vec::new();
        let mut dst_tile = Vec::new();
        crate::usb_serial::center_thumb::append(&draft, &mut src_tile).unwrap();
        crate::usb_serial::center_thumb::append(Path::new(&installed.path), &mut dst_tile).unwrap();
        assert_eq!(dst_tile, src_tile);
        assert_eq!(dst_tile[0].1.len(), 1568);

        let mut files = package.files;
        files.insert("pc/application.json".into(), br#"{"service":"unsupported"}"#.to_vec());
        assert!(validate_public_application(&files).is_err());
    }
    #[test]
    fn community_archive_keeps_cover_and_manifest_for_both_runtime_types() {
        let root = tempfile::tempdir().unwrap();
        for dir in ["pc", "runtime"] {
            fs::create_dir(root.path().join(dir)).unwrap();
        }
        for (name, data) in [
            ("component.json", b"{}".as_slice()),
            ("hachiapp.json", b"{}"),
            (crate::clawpkg::HACHI_COVER_PATH, b"cover"),
            ("runtime/widget.json", b"{}"),
        ] {
            fs::write(root.path().join(name), data).unwrap();
        }
        let mut files = BTreeMap::new();
        let mut total = 0;
        collect(root.path(), root.path(), false, FileUse::Verify { catalog: false }, &mut files, &mut total).unwrap();
        assert_eq!(files.keys().map(String::as_str).collect::<Vec<_>>(),
            ["component.json", "hachiapp.json", "pc/cover.png", "runtime/widget.json"]);
        assert_eq!(total, 11);
        fs::write(root.path().join(WASM_MODULE), b"wasm").unwrap();
        fs::write(root.path().join(crate::wasm_config::PATH), b"{}").unwrap();
        files.clear();
        collect(root.path(), root.path(), true, FileUse::Verify { catalog: false }, &mut files, &mut 0).unwrap();
        assert_eq!(files.keys().map(String::as_str).collect::<Vec<_>>(),
            ["component.json", "hachiapp.json", "pc/cover.png", "pc/wasm-config.json", WASM_MODULE, "runtime/widget.json"]);
        assert!(!allowed_file("runtime/extra.wasm"));
        fs::write(root.path().join(WASM_MODULE), vec![0; file_limit(WASM_MODULE) as usize + 1]).unwrap();
        assert!(collect(root.path(), root.path(), true, FileUse::Verify { catalog: false }, &mut BTreeMap::new(), &mut 0).is_err());
    }
    #[test]
    fn publication_forwards_new_resources_but_only_from_the_registered_snapshot() {
        let home = tempfile::tempdir().unwrap();
        let parent = crate::component_library::library_root(home.path()).join("future-widget");
        let temp = parent.join("incoming");
        fs::create_dir_all(temp.join("resources/audio")).unwrap();
        let manifest = br#"{"id":"future-widget","name":"Future","version":"1.0.0"}"#;
        fs::write(temp.join("component.json"), manifest).unwrap();
        fs::write(temp.join("resources/audio/tune.future"), b"future sample").unwrap();
        let hash = crate::component_library::package_content_hash(&temp).unwrap();
        let package = parent.join(hash);
        fs::rename(&temp, &package).unwrap();
        let prepared = prepare(home.path(), package.to_str().unwrap()).unwrap();
        assert_eq!(prepared.files["resources/audio/tune.future"], b"future sample");
        assert!(prepared.entry.cover_data_url.is_none());
        fs::write(package.join("personal.txt"), b"local only").unwrap();
        assert!(prepare(home.path(), package.to_str().unwrap()).err().unwrap().contains("重新导入"));
    }

    #[test]
    fn community_numbered_frames_match_the_declared_background() {
        let runtime = json!({"graphics":"p4-graphics-v2","surface":{"images":[
            {"encoding":"jpeg","id":"bg","asset":"assets/bg.main.png","frames":2,"fps":1}]}});
        let mut files = BTreeMap::from([("runtime/widget.json".into(), runtime.to_string().into_bytes())]);
        assert!(allowed_file("assets/bg.main.2.png"));
        assert!(!allowed_file("assets/bg.main.5.png"));
        assert!(!allowed_file("assets/bg.BAK.png"));
        assert!(!allowed_file("assets/bg..png"));
        assert!(allowed_file("assets/notify.short.wav"));
        assert!(!allowed_file("assets/bg/other.2.png"));
        assert!(validate_numbered_frames(&files).is_err());
        files.insert("assets/bg.main.2.png".into(), vec![]);
        assert!(validate_numbered_frames(&files).is_ok());
        files.insert("assets/other.3.png".into(), vec![]);
        assert!(validate_numbered_frames(&files).is_err());
        assert!(validate_public_application(&BTreeMap::from([
            (crate::component_python::PATH.to_owned(), vec![])])).is_err());
    }
    #[test]
    fn blocks_private_values() {
        for value in [
            "http://127.0.0.1/",
            "https://192.168.1.2/",
            "https://secret.internal/",
            "/Users/private/data",
            concat!("-----BEGIN ", "PRIVATE KEY-----"),
        ] {
            assert!(sensitive_text(value), "{value}");
        }
        assert!(sensitive_json(&json!({"apiKey":"abc"})));
        assert!(!sensitive_json(
            &json!({"title":"专注","source":"https://github.com/example/project"})
        ));
    }
    #[test]
    fn downloaded_manifest_and_full_hash_are_bound_before_import() {
        let data = br#"{"id":"sample","version":"1.0.0"}"#;
        let mut hash = Sha256::new();
        hash.update(b"component.json\0");
        hash.update(data);
        hash.update([0]);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("component.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(data).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let mut work =
            json!({"id":"sample","version":"1.0.0","contentHash":format!("{:x}",hash.finalize())});
        assert!(verify_download(&bytes, &work).is_ok());
        work["version"] = json!("2.0.0");
        assert!(verify_download(&bytes, &work).is_err());
        work["version"] = json!("1.0.0");
        work["contentHash"] = json!("a".repeat(64));
        assert!(verify_download(&bytes, &work).is_err());
    }
    #[test]
    fn unlist_receipt_updates_owned_state_and_rejects_mismatched_receipt() {
        let mut local = LocalState::default();
        local.owned.insert(
            "focus-timer".into(),
            json!({
                "id": "focus-timer",
                "status": "pending",
                "available": false,
                "published": { "id": "focus-timer", "version": "1.0.0", "available": true }
            }),
        );
        assert!(apply_unlist_receipt(&mut local, "focus-timer", &json!({"id": "other", "available": false})).is_err());
        assert!(apply_unlist_receipt(&mut local, "focus-timer", &json!({"id": "focus-timer", "available": true})).is_err());
        assert_eq!(
            apply_unlist_receipt(&mut local, "focus-timer", &json!({"id": "focus-timer", "available": false})),
            Ok(true)
        );
        let updated = &local.owned["focus-timer"];
        assert_eq!(updated["available"], json!(false));
        assert_eq!(updated["status"], json!("withdrawn"));
        assert_eq!(updated["afterUnlist"], json!(false));
        assert_eq!(updated["published"]["available"], json!(false));
        assert_eq!(updated["published"]["unlistedBy"], json!("author"));
        assert_eq!(updated["published"]["canRepublish"], json!(true));
        assert_eq!(
            apply_unlist_receipt(&mut local, "untracked", &json!({"id": "untracked", "available": false})),
            Ok(false)
        );
        let home = tempfile::tempdir().unwrap();
        let bad = execute(
            home.path(),
            CommunityInput {
                action: "unlist".into(),
                id: Some("../bad".into()),
                query: None, category: None, order: None, metric: None, window: None,
                offset: None, path: None, active: None, name: None, text: None,
                request_id: None, metadata: None, covers: None, expected_content_hash: None,
                hashes: None, priority: None, force_refresh: None,
                rights_confirmed: None, privacy_confirmed: None,
            },
            None,
        );
        assert!(bad.is_err());
        let empty = execute(
            home.path(),
            CommunityInput {
                action: "unlist".into(),
                id: None,
                query: None, category: None, order: None, metric: None, window: None,
                offset: None, path: None, active: None, name: None, text: None,
                request_id: None, metadata: None, covers: None, expected_content_hash: None,
                hashes: None, priority: None, force_refresh: None,
                rights_confirmed: None, privacy_confirmed: None,
            },
            None,
        );
        assert_eq!(empty.unwrap_err(), "组件标识无效");
    }
    #[test]
    fn preview_disk_cache_hydrates_prunes_lru_and_reuses_verified_media() {
        let home = tempfile::tempdir().unwrap();
        let cache = tempfile::tempdir().unwrap();
        let bytes_a = b"fake-mp4-payload-alpha".to_vec();
        let bytes_b = b"fake-mp4-payload-beta-longer".to_vec();
        let bytes_c = b"fake-mp4-payload-gamma".to_vec();
        let hash_a = digest(&bytes_a);
        let hash_b = digest(&bytes_b);
        let hash_c = digest(&bytes_c);

        let path_a = write_preview_cache(cache.path(), &hash_a, &bytes_a).unwrap();
        assert!(path_a.is_file());
        // Query status returns hit for hash_a, ignores misses and invalid hashes.
        let status = execute_with_cache(
            home.path(),
            Some(cache.path()),
            CommunityInput {
                action: "appearancePreviewCacheStatus".into(),
                id: None, query: None, category: None, order: None, metric: None, window: None,
                offset: None, path: None, active: None, name: None, text: None,
                request_id: None, metadata: None, covers: None, expected_content_hash: None,
                hashes: Some(vec![hash_a.clone(), hash_b.clone(), "../escape".into()]),
                priority: None, force_refresh: None,
                rights_confirmed: None, privacy_confirmed: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(
            status["cached"][&hash_a]["relativePath"],
            json!(format!("{PREVIEW_CACHE_DIR_NAME}/{hash_a}.mp4"))
        );
        assert!(status["cached"].get(&hash_b).is_none());
        assert!(status["cached"].get("../escape").is_none());

        // appearancePreviewFetch returns cached=true directly from disk without network.
        let fetch_hit = execute_with_cache(
            home.path(),
            Some(cache.path()),
            CommunityInput {
                action: "appearancePreviewFetch".into(),
                id: Some(hash_a.clone()),
                query: None, category: None, order: None, metric: None, window: None,
                offset: None, path: None, active: None, name: None, text: None,
                request_id: None, metadata: None, covers: None, expected_content_hash: None,
                hashes: None, priority: Some("hover".into()), force_refresh: None,
                rights_confirmed: None, privacy_confirmed: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(fetch_hit["cached"], json!(true));
        assert_eq!(fetch_hit["path"], json!(path_a.to_string_lossy()));

        // appearanceMedia reuses the verified cached file directly without network.
        let media = execute_with_cache(
            home.path(),
            Some(cache.path()),
            CommunityInput {
                action: "appearanceMedia".into(),
                id: Some(hash_a.clone()),
                query: None, category: None, order: None, metric: None, window: None,
                offset: None, path: None, active: None, name: None, text: None,
                request_id: None, metadata: None, covers: None, expected_content_hash: None,
                hashes: None, priority: None, force_refresh: None,
                rights_confirmed: None, privacy_confirmed: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(
            media,
            Value::String(base64::engine::general_purpose::STANDARD.encode(&bytes_a))
        );

        // LRU pruning keeps keep_hash and newest files within limit.
        let path_b = write_preview_cache(cache.path(), &hash_b, &bytes_b).unwrap();
        let path_c = write_preview_cache(cache.path(), &hash_c, &bytes_c).unwrap();
        let old = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(100);
        let mid = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(200);
        let newest = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(300);
        fs::OpenOptions::new().write(true).open(&path_a).unwrap().set_modified(old).unwrap();
        fs::OpenOptions::new().write(true).open(&path_b).unwrap().set_modified(mid).unwrap();
        fs::OpenOptions::new().write(true).open(&path_c).unwrap().set_modified(newest).unwrap();
        prune_preview_cache_with_limits(cache.path(), &hash_c, 2, 1024);
        assert!(!path_a.exists());
        assert!(path_b.exists());
        assert!(path_c.exists());

        // Cancel bumps epochs cleanly.
        let before_hover = PREVIEW_HOVER_EPOCH.load(Ordering::SeqCst);
        let before_prefetch = PREVIEW_PREFETCH_EPOCH.load(Ordering::SeqCst);
        let cancel = execute_with_cache(
            home.path(),
            Some(cache.path()),
            CommunityInput {
                action: "appearancePreviewCancel".into(),
                id: None, query: None, category: None, order: None, metric: None, window: None,
                offset: None, path: None, active: None, name: None, text: None,
                request_id: None, metadata: None, covers: None, expected_content_hash: None,
                hashes: None, priority: None, force_refresh: None,
                rights_confirmed: None, privacy_confirmed: None,
            },
            None,
        )
        .unwrap();
        assert_eq!(cancel["ok"], json!(true));
        assert!(PREVIEW_HOVER_EPOCH.load(Ordering::SeqCst) > before_hover);
        assert!(PREVIEW_PREFETCH_EPOCH.load(Ordering::SeqCst) > before_prefetch);
    }
    #[test]
    #[ignore = "requires the desktop FFmpeg H.264 encoder"]
    fn downloaded_appearance_prepares_for_usb_and_wifi() {
        let local = tempfile::tempdir().unwrap();
        let relative = "custom-appearances/pet-0123456789abcdef0123456789abcdef-v1";
        let directory = local.path().join(relative);
        let videos = directory.join("videos");
        fs::create_dir_all(&videos).unwrap();
        fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../public/terrier-clips/done.mp4"), videos.join("done.mp4")).unwrap();
        let manifest = json!({"schema_version":1,"type":"custom","name":"社区验收","provider":"community",
            "families":[{"family":"done","ok":true,"videoPath":format!("{relative}/videos/done.mp4")}]});
        fs::write(directory.join("manifest.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        let prepared = crate::usb_serial::prepare_p4_appearance(&directory,local.path()).unwrap();
        let (wireless, files) = crate::usb_serial::prepared_p4_lan_files(&directory).unwrap();
        assert_eq!(wireless.pack_id, prepared.pack_id);
        let (_, manifest_path) = files.iter().find(|(name, _)| name == "p4/manifest.json").unwrap();
        let device_manifest: Value = serde_json::from_slice(&fs::read(manifest_path).unwrap()).unwrap();
        assert_eq!(device_manifest["fps"], 24);
        assert_eq!(device_manifest["families"][0]["fps"], 24);
        assert_eq!(device_manifest["families"][0]["frames"], 242);
        assert!(files.iter().any(|(name,path)| name.ends_with(".h264") && path.is_file()));
        assert_eq!(crate::usb_serial::inspect_prepared_p4_appearance(&directory).unwrap().byte_count, prepared.byte_count);
    }
    #[test]
    #[ignore = "read-only production HTTPS check; run explicitly after deployment"]
    fn public_service_tls_read_only() {
        let home = tempfile::tempdir().unwrap();
        let result = request(home.path(), "/api/v1/health", None, false, false).unwrap();
        assert_eq!(result["ok"], true);
        let pets=request(home.path(),"/api/v1/appearances",None,false,false).unwrap();
        assert!(pets["items"].is_array());
        let works=request(home.path(),"/api/v1/works?order=featured&offset=0",None,false,false).unwrap();
        assert!(works["items"].is_array());
        request(home.path(),"/api/v1/rankings?metric=downloads&window=7d",None,false,false).unwrap();
        assert!(!root(home.path()).join("private").exists());
    }
    #[test]
    #[ignore = "requires an explicitly staged, offline-validated official batch"]
    fn staged_community_packages_import_with_exact_content_hash() {
        let directory = PathBuf::from(std::env::var("PET_COMMUNITY_TEST_BATCH").expect("staged canonical directory"));
        let records: Vec<Value> = serde_json::from_slice(&fs::read(directory.join("catalog.json")).unwrap()).unwrap();
        assert!(!records.is_empty());
        let home = tempfile::tempdir().unwrap();
        for work in records {
            let id = work["id"].as_str().unwrap();
            assert!(safe_id(id));
            let path = directory.join(format!("{id}.clawpkg"));
            let bytes = fs::read(&path).unwrap();
            let entry = install_download(
                home.path(), id, work["version"].as_str().unwrap(), work["sha256"].as_str().unwrap(),
                &work, &bytes, &crate::component_library::download_base(home.path(), id).unwrap(), || Ok(()),
            ).unwrap_or_else(|error| panic!("{id}: {error}"));
            assert!(entry.valid, "{id}: {:?}", entry.validation_errors);
            assert_eq!(Some(entry.version_hash.as_str()), work["contentHash"].as_str().map(|v| &v[..16]), "{id}");
            assert_eq!(work["version"], entry.version, "{id}");
            let installed = Path::new(&entry.path);
            let embedded_cover = installed.join(crate::clawpkg::HACHI_COVER_PATH).is_file();
            assert_eq!(public_content_hash(installed, embedded_cover).unwrap(), work["contentHash"], "{id}");
            assert_eq!(entry.wasm_config.is_some(), installed.join(crate::wasm_config::PATH).is_file(), "{id}");
            println!("PASS: {id} verified and imported into isolated library");
        }
    }
}
