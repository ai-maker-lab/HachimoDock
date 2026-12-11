//! PetUI Python reads only explicitly granted inputs and returns a bounded JSON object.
use crate::component_runtime_lifecycle::{capture_owner, Resource, ResourceOwner};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

pub(crate) const PATH: &str = "pc/plugin.py";
pub(crate) const MAX_SOURCE: usize = 16 * 1024 - 1;
const MAX_TEXT: usize = 12 * 1024;
const MAX_OUTPUT: usize = 16 * 1024;
const ERROR: &str = "Python 插件运行失败或超出限额";

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) enum Input {
    None,
    TextFile,
    HttpsJson {
        endpoint: String,
        hosts: Vec<String>,
        pointer: String,
    },
}

#[derive(Clone, Serialize, PartialEq)]
pub(crate) struct Spec {
    pub(crate) input: Input,
    pub(crate) refresh_sec: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SelectedFile {
    path: PathBuf,
    identity: [u64; 2],
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    fingerprint: String,
    file: Option<SelectedFile>,
}

struct Program {
    code: String,
    fingerprint: String,
    version: String,
}

struct Paths {
    resources: PathBuf,
    grants: PathBuf,
}
static PATHS: OnceLock<Paths> = OnceLock::new();
static AUTHORITY: Mutex<()> = Mutex::new(());

pub(crate) fn configure(app: &tauri::AppHandle, grants: PathBuf) {
    if let Ok(resources) = app.path().resource_dir() {
        let _ = PATHS.set(Paths { resources, grants });
    }
}

pub(crate) fn validate_source(data: &[u8]) -> Result<&str, String> {
    let code = std::str::from_utf8(data).map_err(|_| "Python 入口需为 UTF-8")?;
    if code.trim().is_empty() || data.len() > MAX_SOURCE || data.contains(&0) {
        return Err("Python 入口为空、包含空字节或超过 16 KiB".into());
    }
    Ok(code)
}

fn program(id: &str, spec: &Spec) -> Result<Program, String> {
    program_at(&crate::get_home_dir()?, id, spec)
}

fn program_at(home: &Path, id: &str, spec: &Spec) -> Result<Program, String> {
    let entry = crate::component_library::current(home, id)?.ok_or("组件未安装")?;
    if !entry.valid {
        return Err("组件校验未通过".into());
    }
    let directory = Path::new(&entry.path);
    let path = directory.join(PATH);
    let bytes = crate::clawpkg::read_clawpkg_source_file(&path, MAX_SOURCE as u64)?;
    let actual = crate::component_library::package_content_hash(directory)?;
    if actual != entry.version_hash {
        return Err("组件内容已变化，请重新导入".into());
    }
    let mut digest = Sha256::new();
    digest.update(entry.version_hash.as_bytes());
    digest.update(serde_json::to_vec(spec).map_err(|_| ERROR)?);
    digest.update([0]);
    digest.update(&bytes);
    Ok(Program {
        code: validate_source(&bytes)?.to_owned(),
        fingerprint: format!("{:x}", digest.finalize()),
        version: actual,
    })
}

fn grant_path(paths: &Paths, id: &str) -> PathBuf {
    paths.grants.join(format!("{id}.json"))
}

fn load_grant(paths: &Paths, id: &str, program: &Program) -> Option<Grant> {
    grant_for_fingerprint(paths, id, &program.fingerprint)
}

fn grant_for_fingerprint(paths: &Paths, id: &str, fingerprint: &str) -> Option<Grant> {
    let path = grant_path(paths, id);
    let mut data = Vec::new();
    File::open(path)
        .ok()?
        .take(8193)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > 8192 {
        return None;
    }
    let grant: Grant = serde_json::from_slice(&data).ok()?;
    (grant.fingerprint == fingerprint).then_some(grant)
}

#[cfg(unix)]
fn file_identity(file: &File) -> Option<[u64; 2]> {
    use std::os::unix::fs::MetadataExt;
    let metadata = file.metadata().ok()?;
    metadata.is_file().then(|| [metadata.dev(), metadata.ino()])
}

#[cfg(windows)]
fn file_identity(file: &File) -> Option<[u64; 2]> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let success = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    (success != 0).then(|| {
        [
            u64::from(info.dwVolumeSerialNumber),
            u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
        ]
    })
}

#[cfg(not(any(unix, windows)))]
fn file_identity(_: &File) -> Option<[u64; 2]> {
    None
}

fn open_local(path: &Path) -> std::io::Result<File> {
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
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

fn read_text(selected: &SelectedFile) -> Result<Value, String> {
    let file = open_local(&selected.path).map_err(|_| "无法读取已授权文件，请重新选择")?;
    if file_identity(&file) != Some(selected.identity) {
        return Err("已授权文件已更换，请重新选择".into());
    }
    let mut bytes = Vec::new();
    file.take((MAX_TEXT + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "无法读取已授权文件")?;
    if bytes.len() > MAX_TEXT {
        return Err("已授权文件超过 12 KiB".into());
    }
    String::from_utf8(bytes)
        .map(Value::String)
        .map_err(|_| "已授权文件需为 UTF-8 文本".into())
}

fn save_grant(
    paths: &Paths,
    id: &str,
    program: &Program,
    selected: Option<SelectedFile>,
) -> Result<(), String> {
    fs::create_dir_all(&paths.grants).map_err(|_| "无法保存 Python 授权")?;
    let grant = Grant {
        fingerprint: program.fingerprint.clone(),
        file: selected,
    };
    let mut pending =
        tempfile::NamedTempFile::new_in(&paths.grants).map_err(|_| "无法保存 Python 授权")?;
    serde_json::to_writer(&mut pending, &grant).map_err(|_| "无法保存 Python 授权")?;
    pending
        .as_file()
        .sync_all()
        .map_err(|_| "无法保存 Python 授权")?;
    pending
        .persist(grant_path(paths, id))
        .map_err(|_| "无法保存 Python 授权")?;
    Ok(())
}

// Only report status for the same installed content. Never expose the chosen path or value.
pub(crate) fn local_input_status(id: &str, version: &str, spec: &Spec) -> &'static str {
    let Ok(home) = crate::get_home_dir() else {
        return "unknown";
    };
    let Ok(Some(entry)) = crate::component_library::current(&home, id) else {
        return "not-installed";
    };
    if entry.version_hash != version {
        return "different-installed-version";
    }
    let Ok(program) = program_at(&home, id, spec) else {
        return "unknown";
    };
    let data = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        let Some(dir) = std::env::var_os("APPDATA") else {
            return "unknown";
        };
        PathBuf::from(dir)
    } else if cfg!(target_os = "linux") {
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from)
            .filter(|path| path.is_absolute()).unwrap_or_else(|| home.join(".local/share"))
    } else {
        return "unknown";
    };
    let config: Value = match serde_json::from_str(include_str!("../tauri.conf.json")) {
        Ok(v) => v,
        Err(_) => return "unknown",
    };
    let Some(identifier) = config["identifier"].as_str() else {
        return "unknown";
    };
    let paths = Paths {
        resources: PathBuf::new(),
        grants: data.join(identifier).join("python-component-grants"),
    };
    match load_grant(&paths, id, &program) {
        None => "grant-required",
        Some(grant) if matches!(spec.input, Input::TextFile) => {
            if grant.file.as_ref().is_some_and(|f| read_text(f).is_ok()) {
                "file-ready"
            } else {
                "reselect-file"
            }
        }
        Some(_) => "granted",
    }
}

// The caller owns a fresh temporary library. All writes stay in that library.
pub(crate) fn rehearsal(
    home: &Path,
    resources: &Path,
    id: &str,
    spec: &Spec,
    fixture: Option<Value>,
) -> Result<(Value, Option<Value>), String> {
    let paths = Paths {
        resources: resources.into(),
        grants: home.join("preview-grants"),
    };
    let program = program_at(home, id, spec)?;
    let before = load_grant(&paths, id, &program).is_some();
    let mut result =
        json!({"grantBefore":before,"grantAfter":"unobserved","input":"fixture-needed"});
    let (selected, input) = match (&spec.input, fixture) {
        (Input::None, None | Some(Value::Null)) => (None, Value::Null),
        (_, None) => return Ok((result, None)),
        (Input::TextFile, Some(Value::String(text))) => {
            let path = home.join("fixture.txt");
            fs::write(&path, text).map_err(|_| "无法写入预演输入")?;
            let file = open_local(&path).map_err(|_| "无法打开预演输入")?;
            let selection = SelectedFile {
                path,
                identity: file_identity(&file).ok_or("预演输入无效")?,
            };
            let value = read_text(&selection)?;
            (Some(selection), value)
        }
        (Input::HttpsJson { pointer, .. }, Some(response)) => (
            None,
            response
                .pointer(pointer)
                .cloned()
                .ok_or("HTTPS 样例缺少输入投影字段")?,
        ),
        _ => return Err("text-file 样例须为 JSON 字符串，none 须为空".into()),
    };
    save_grant(&paths, id, &program, selected)?;
    result["grantAfter"] = load_grant(&paths, id, &program).is_some().into();
    result["input"] = "fixture-ready".into();
    let value = run(resources, &program.code, input, || false)?;
    Ok((result, Some(value)))
}

fn paths() -> Result<&'static Paths, String> {
    PATHS
        .get()
        .ok_or_else(|| "Python 插件服务尚未初始化".into())
}

fn request(
    app: &tauri::AppHandle,
    id: &str,
    version: &str,
    operation: &str,
) -> Result<Value, String> {
    if !crate::component_extension::valid_id(id) {
        return Err("组件 ID 无效".into());
    }
    let paths = paths()?;
    let (decl, spec) = crate::component_app::python_spec(id)?;
    if decl != version {
        return Err("组件已经更新，请重新打开详情".into());
    }
    let program = program(id, &spec)?;
    if program.version != version {
        return Err("组件已经更新，请重新打开详情".into());
    }

    let chosen = if operation == "enable" && matches!(spec.input, Input::TextFile) {
        let Some(picked) = app
            .dialog()
            .file()
            .set_title("为此组件选择一个只读 UTF-8 文件")
            .blocking_pick_file()
        else {
            return Ok(json!({"cancelled":true}));
        };
        let path = picked
            .into_path()
            .map_err(|_| "请选择本机文本文件")?
            .canonicalize()
            .map_err(|_| "无法打开所选文件")?;
        let file = open_local(&path).map_err(|_| "无法打开所选文件")?;
        let identity = file_identity(&file).ok_or("请选择本机普通文件")?;
        let selection = SelectedFile { path, identity };
        read_text(&selection)?;
        Some(selection)
    } else {
        None
    };

    if operation == "enable" {
        let (current, _) = crate::component_app::python_spec(id)?;
        if current != program.version {
            return Err("组件已经更新，请重新授权".into());
        }
    }
    let _guard = AUTHORITY.lock().map_err(|_| "Python 授权服务暂不可用")?;
    match operation {
        "status" => (),
        "enable" => {
            save_grant(paths, id, &program, chosen)?;
            disable(id);
        }
        "disable" => {
            match fs::remove_file(grant_path(paths, id)) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => return Err("无法撤销 Python 授权".into()),
            }
            disable(id);
        }
        _ => return Err("未知 Python 授权操作".into()),
    }
    let grant = load_grant(paths, id, &program);
    Ok(json!({"enabled":grant.is_some(), "input":spec.input,
        "file":grant.as_ref().and_then(|g|g.file.as_ref()?.path.file_name()).map(|v|v.to_string_lossy())}))
}

#[tauri::command]
pub(crate) async fn component_python_request(
    app: tauri::AppHandle,
    component_id: String,
    version_hash: String,
    operation: String,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        request(&app, &component_id, &version_hash, &operation)
    })
    .await
    .map_err(|_| "Python 授权服务暂不可用")?
}

const SAFE_INT_LIMIT: f64 = 9_007_199_254_740_991.0;

fn normalize_python_output(v: &mut Value) {
    match v {
        Value::Number(num) => {
            if num.as_i64().is_none() {
                if let Some(f) = num.as_f64() {
                    if f.is_finite() && f.fract() == 0.0 && (-SAFE_INT_LIMIT..=SAFE_INT_LIMIT).contains(&f) {
                        *v = json!(f as i64);
                    }
                }
            }
        }
        Value::String(s) => {
            if s.chars().any(|c| matches!(c, '\r' | '\n' | '\t')) {
                let cleaned = s
                    .replace("\r\n", " ")
                    .chars()
                    .map(|c| if matches!(c, '\r' | '\n' | '\t') { ' ' } else { c })
                    .collect::<String>();
                *s = cleaned;
            }
        }
        Value::Array(items) => {
            for item in items {
                normalize_python_output(item);
            }
        }
        Value::Object(map) => {
            for val in map.values_mut() {
                normalize_python_output(val);
            }
        }
        Value::Null | Value::Bool(_) => {}
    }
}

struct WarmRunner {
    resources: PathBuf,
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    lines: mpsc::Receiver<std::io::Result<Vec<u8>>>,
}

impl WarmRunner {
    fn spawn(resources: &Path) -> Result<Self, String> {
        let node = resources
            .join("bridge/runtime")
            .join(if cfg!(windows) { "node.exe" } else { "node" });
        let runner = resources.join("skills/petui/runtime/python/runner.mjs");
        let mut command = Command::new(node);
        command
            .arg("--max-old-space-size=48")
            .arg(runner)
            .arg("--daemon")
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().map_err(|_| "未找到随包 Python 运行时")?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let (tx, rx) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("petui-python-rx".into())
            .spawn(move || {
                use std::io::BufRead;
                let mut reader = std::io::BufReader::new(stdout);
                loop {
                    let mut line = Vec::new();
                    match (&mut reader)
                        .take((MAX_OUTPUT + 256) as u64)
                        .read_until(b'\n', &mut line)
                    {
                        Ok(0) => break,
                        Ok(_) => {
                            if tx.send(Ok(line)).is_err() {
                                break;
                            }
                        }
                        Err(err) => {
                            let _ = tx.send(Err(err));
                            break;
                        }
                    }
                }
            })
            .map_err(|_| ERROR)?;
        Ok(Self {
            resources: resources.to_path_buf(),
            child,
            stdin,
            lines: rx,
        })
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static WARM_RUNNER: OnceLock<Mutex<Option<WarmRunner>>> = OnceLock::new();

fn parse_warm_runner_envelope(raw_line: &[u8]) -> Result<Value, String> {
    if raw_line.len() > MAX_OUTPUT + 128 || !raw_line.ends_with(b"\n") {
        return Err(ERROR.into());
    }
    serde_json::from_slice(raw_line).map_err(|_| ERROR.into())
}

pub(crate) fn run(
    resources: &Path,
    code: &str,
    input: Value,
    cancelled: impl Fn() -> bool,
) -> Result<Value, String> {
    let mut request = serde_json::to_vec(&json!({"source":code,"input":input})).map_err(|_| ERROR)?;
    if request.len() > 112 * 1024 || cancelled() {
        return Err(ERROR.into());
    }
    request.push(b'\n');

    let slot = WARM_RUNNER.get_or_init(|| Mutex::new(None));
    let mut guard = slot.lock().map_err(|_| ERROR)?;
    let needs_spawn = guard.as_mut().map_or(true, |w| {
        w.resources != resources || !matches!(w.child.try_wait(), Ok(None))
    });
    if needs_spawn {
        if let Some(mut old) = guard.take() {
            old.kill();
        }
        *guard = Some(WarmRunner::spawn(resources)?);
    }
    let daemon = guard.as_mut().expect("warm runner initialized");
    if daemon.stdin.write_all(&request).and_then(|_| daemon.stdin.flush()).is_err() {
        if let Some(mut broken) = guard.take() {
            broken.kill();
        }
        *guard = Some(WarmRunner::spawn(resources)?);
        let retry = guard.as_mut().expect("warm runner respawned");
        if retry
            .stdin
            .write_all(&request)
            .and_then(|_| retry.stdin.flush())
            .is_err()
        {
            if let Some(mut broken) = guard.take() {
                broken.kill();
            }
            return Err(ERROR.into());
        }
    }

    let deadline = Instant::now() + Duration::from_secs(3);
    let raw_line = loop {
        if cancelled() || Instant::now() >= deadline {
            if let Some(mut hung) = guard.take() {
                hung.kill();
            }
            return Err(ERROR.into());
        }
        let daemon = guard.as_ref().expect("warm runner active");
        match daemon.lines.recv_timeout(Duration::from_millis(20)) {
            Ok(Ok(line)) => break line,
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                if let Some(mut dead) = guard.take() {
                    dead.kill();
                }
                return Err(ERROR.into());
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
        }
    };

    let envelope = match parse_warm_runner_envelope(&raw_line) {
        Ok(envelope) => envelope,
        Err(error) => {
            if let Some(mut desynced) = guard.take() {
                desynced.kill();
            }
            return Err(error);
        }
    };
    if cancelled() {
        return Err(ERROR.into());
    }
    if envelope.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(ERROR.into());
    }
    let mut value = envelope.get("data").cloned().unwrap_or(Value::Null);
    if !value.is_object() {
        return Err("Python 插件返回值必须为 JSON 对象".into());
    }
    normalize_python_output(&mut value);
    let encoded_len = serde_json::to_vec(&value).map(|b| b.len()).unwrap_or(usize::MAX);
    if encoded_len > MAX_OUTPUT {
        return Err(ERROR.into());
    }
    if !crate::component_expr::bounded(&value) {
        if let Some(detail) = crate::component_expr::describe_unbounded(&value) {
            return Err(format!("Python 插件输出超出类型或限额（{detail}）"));
        }
        return Err(ERROR.into());
    }
    Ok(value)
}

struct Job {
    deadline: Instant,
    id: String,
    owner: ResourceOwner,
    cancelled: Arc<AtomicBool>,
    code: String,
    input: Input,
    file: Option<SelectedFile>,
    prefetched: Option<Value>,
}
struct Cache {
    owner: ResourceOwner,
    spec: Spec,
    fingerprint: String,
    cancelled: Arc<AtomicBool>,
    value: Value,
    status: &'static str,
    last_run: Option<Instant>,
}
struct Pool {
    cache: Arc<Mutex<BTreeMap<String, Cache>>>,
    jobs: mpsc::SyncSender<Job>,
}
static POOL: OnceLock<Pool> = OnceLock::new();

async fn wait_input<T>(input: impl std::future::Future<Output = Result<T, String>>,
                       cancelled: impl Fn() -> bool) -> Result<T, String> {
    tokio::pin!(input);
    while !cancelled() {
        if let Ok(result) = tokio::time::timeout(Duration::from_millis(25), &mut input).await {
            return if cancelled() { Err(ERROR.into()) } else { result };
        }
    }
    Err(ERROR.into())
}

fn execute(job: &Job) -> Result<Value, String> {
    let cancelled = || Instant::now() >= job.deadline || job.cancelled.load(Ordering::Acquire) || !job.owner.is_current();
    if cancelled() {
        return Err(ERROR.into());
    }
    let data = if let Some(ready) = job.prefetched.clone() {
        ready
    } else {
        match &job.input {
        Input::None => Value::Null,
        Input::TextFile => {
            static READ: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
            let file = job.file.clone().ok_or("请先选择只读文件")?;
            let owner = job.owner.clone();
            let stop = job.cancelled.clone();
            let deadline = job.deadline;
            tauri::async_runtime::block_on(wait_input(async move {
                let slot = READ.try_acquire().map_err(|_| "文件读取繁忙")?;
                tokio::task::spawn_blocking(move || {
                    let _slot = slot;
                    if !owner.is_current() || stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                        return Err(ERROR.into());
                    }
                    read_text(&file)
                }).await.map_err(|_| "文件读取失败")?
            }, cancelled))?
        }
        Input::HttpsJson {
            endpoint,
            hosts,
            pointer,
        } => {
            let permit = Arc::new(job.owner.acquire(Resource::PublicNetwork)?);
            let stop = job.cancelled.clone();
            let deadline = job.deadline;
            let check = move || {
                if stop.load(Ordering::Acquire) || Instant::now() >= deadline { return Err(ERROR.into()); }
                permit.ensure_current()
            };
            let response = tauri::async_runtime::block_on(wait_input(
                crate::media_network::python_json(endpoint, hosts, 32 * 1024, check), cancelled,
            ))?;
            response
                .pointer(pointer)
                .cloned()
                .ok_or("响应中缺少所声明的 JSON 字段")?
        }
        }
    };
    run(&paths()?.resources, &job.code, data, cancelled)
}

async fn resolve_input_async(
    input: Input,
    file: Option<SelectedFile>,
    owner: ResourceOwner,
    cancelled_flag: Arc<AtomicBool>,
    deadline: Instant,
) -> Result<Value, String> {
    let is_cancelled = || {
        Instant::now() >= deadline
            || cancelled_flag.load(Ordering::Acquire)
            || !owner.is_current()
    };
    if is_cancelled() {
        return Err(ERROR.into());
    }
    match input {
        Input::None => Ok(Value::Null),
        Input::TextFile => {
            static READ: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
            let file = file.ok_or("请先选择只读文件")?;
            let task_owner = owner.clone();
            let stop = cancelled_flag.clone();
            wait_input(
                async move {
                    let slot = READ.acquire().await.map_err(|_| "文件读取繁忙")?;
                    tokio::task::spawn_blocking(move || {
                        let _slot = slot;
                        if !task_owner.is_current()
                            || stop.load(Ordering::Acquire)
                            || Instant::now() >= deadline
                        {
                            return Err(ERROR.into());
                        }
                        read_text(&file)
                    })
                    .await
                    .map_err(|_| "文件读取失败")?
                },
                is_cancelled,
            )
            .await
        }
        Input::HttpsJson {
            endpoint,
            hosts,
            pointer,
        } => {
            let permit = Arc::new(owner.acquire(Resource::PublicNetwork)?);
            let stop = cancelled_flag.clone();
            let check = move || {
                if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                    return Err(ERROR.into());
                }
                permit.ensure_current()
            };
            let response = wait_input(
                crate::media_network::python_json(&endpoint, &hosts, 32 * 1024, check),
                is_cancelled,
            )
            .await?;
            response
                .pointer(&pointer)
                .cloned()
                .ok_or("响应中缺少所声明的 JSON 字段".into())
        }
    }
}

fn pool() -> &'static Pool {
    POOL.get_or_init(|| {
        let cache: Arc<Mutex<BTreeMap<String, Cache>>> = Default::default();
        let (jobs, pending) = mpsc::sync_channel::<Job>(4);
        let update = cache.clone();
        thread::Builder::new()
            .name("petui-python".into())
            .spawn(move || {
                while let Ok(job) = pending.recv() {
                    let result = execute(&job);
                    let mut cache = update.lock().unwrap();
                    if let Some(entry) = cache
                        .get_mut(&job.id)
                        .filter(|e| Arc::ptr_eq(&e.cancelled, &job.cancelled))
                    {
                        if !job.owner.is_current() {
                            entry.value = Value::Null;
                            entry.status = "idle";
                            entry.last_run = None;
                        } else {
                            match result {
                                Ok(value) if Instant::now() < job.deadline => {
                                    entry.value = value;
                                    entry.status = "ready";
                                }
                                _ => {
                                    entry.value = Value::Null;
                                    entry.status = "error";
                                }
                            }
                        }
                    }
                }
            })
            .expect("bounded Python worker");
        Pool { cache, jobs }
    })
}

pub(crate) fn disable(id: &str) {
    if let Some(pool) = POOL.get() {
        if let Some(entry) = pool.cache.lock().unwrap().remove(id) {
            entry.cancelled.store(true, Ordering::Release);
        }
    }
}

pub(crate) fn snapshot(id: &str, spec: Spec, refresh: bool) -> (Value, &'static str) {
    let Ok(paths) = paths() else {
        return (Value::Null, "error");
    };
    let Ok(owner) = capture_owner() else {
        return (Value::Null, "error");
    };
    let delay = if refresh { 15 } else { u64::from(spec.refresh_sec) };
    {
        // Library mutations and formal grant changes evict this entry. Reading
        // a cached result never executes code; recheck the on-disk grant too.
        let Ok(_authority) = AUTHORITY.lock() else { return (Value::Null, "error"); };
        let cache = pool().cache.lock().unwrap();
        if let Some(e) = cache.get(id).filter(|e| e.owner.is_current() && e.spec == spec && (e.status == "preparing"
            || e.last_run.is_some_and(|last| last.elapsed().as_secs() < delay))) {
            return if grant_for_fingerprint(paths, id, &e.fingerprint).is_some() {
                (e.value.clone(), e.status)
            } else { (Value::Null, "authorization") };
        }
    }
    let Ok(program) = program(id, &spec) else {
        return (Value::Null, "error");
    };
    let Ok(_guard) = AUTHORITY.lock() else {
        return (Value::Null, "error");
    };
    let Some(grant) = load_grant(paths, id, &program) else {
        return (Value::Null, "authorization");
    };
    let pool = pool();
    let mut cache = pool.cache.lock().unwrap();
    if cache
        .get(id)
        .is_some_and(|e| !e.owner.is_current() || e.fingerprint != program.fingerprint)
    {
        cache
            .remove(id)
            .unwrap()
            .cancelled
            .store(true, Ordering::Release);
    }
    if !cache.contains_key(id) && cache.len() >= 16 {
        let evict = cache
            .iter()
            .filter(|(_, v)| v.status != "preparing")
            .min_by_key(|(_, v)| v.last_run)
            .map(|(id, _)| id.clone());
        let Some(evict) = evict else {
            return (Value::Null, "busy");
        };
        cache.remove(&evict);
    }
    let entry = cache.entry(id.to_owned()).or_insert_with(|| Cache {
        owner: owner.clone(),
        spec: spec.clone(),
        fingerprint: program.fingerprint,
        cancelled: Arc::new(AtomicBool::new(false)),
        value: Value::Null,
        status: "idle",
        last_run: None,
    });
    if entry.status != "preparing"
        && entry
            .last_run
            .is_none_or(|last| last.elapsed().as_secs() >= delay)
    {
        let deadline = Instant::now() + Duration::from_secs(18);
        let job_id: String = id.into();
        let job_cancelled = entry.cancelled.clone();
        let job_code = program.code;
        let job_input = spec.input;
        let job_file = grant.file;
        if matches!(job_input, Input::None) {
            let job = Job {
                deadline,
                id: job_id,
                owner: owner.clone(),
                cancelled: job_cancelled,
                code: job_code,
                input: job_input,
                file: job_file,
                prefetched: Some(Value::Null),
            };
            entry.status = if pool.jobs.try_send(job).is_ok() {
                entry.owner = owner;
                entry.last_run = Some(Instant::now());
                "preparing"
            } else {
                "busy"
            };
        } else {
            entry.owner = owner.clone();
            entry.last_run = Some(Instant::now());
            entry.status = "preparing";
            let jobs_tx = pool.jobs.clone();
            let cache_ref = pool.cache.clone();
            tauri::async_runtime::spawn(async move {
                match resolve_input_async(
                    job_input.clone(),
                    job_file,
                    owner.clone(),
                    job_cancelled.clone(),
                    deadline,
                )
                .await
                {
                    Ok(prefetched) => {
                        let job = Job {
                            deadline,
                            id: job_id.clone(),
                            owner: owner.clone(),
                            cancelled: job_cancelled.clone(),
                            code: job_code,
                            input: job_input,
                            file: None,
                            prefetched: Some(prefetched),
                        };
                        if jobs_tx.try_send(job).is_err() {
                            let mut cache = cache_ref.lock().unwrap();
                            if let Some(e) = cache
                                .get_mut(&job_id)
                                .filter(|e| Arc::ptr_eq(&e.cancelled, &job_cancelled))
                            {
                                e.status = "busy";
                            }
                        }
                    }
                    Err(_) => {
                        let mut cache = cache_ref.lock().unwrap();
                        if let Some(e) = cache
                            .get_mut(&job_id)
                            .filter(|e| Arc::ptr_eq(&e.cancelled, &job_cancelled))
                        {
                            e.value = Value::Null;
                            e.status = if owner.is_current() { "error" } else { "idle" };
                            if !owner.is_current() {
                                e.last_run = None;
                            }
                        }
                    }
                }
            });
        }
    }
    (entry.value.clone(), entry.status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_queued_job_fails_before_accessing_inputs() {
        let job = Job {
            deadline: Instant::now(), id: "expired".into(), owner: ResourceOwner::fresh(),
            cancelled: Arc::new(AtomicBool::new(false)), code: String::new(),
            input: Input::TextFile, file: None, prefetched: None,
        };
        assert_eq!(execute(&job), Err(ERROR.into()));
    }

    #[test]
    fn stalled_input_cancel_drops_socket_before_next_job() {
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let (started, stalled) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut peer, _) = listener.accept().unwrap();
            peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                peer.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
                assert!(request.len() < 4096);
            }
            peer.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\n{").unwrap();
            started.send(Instant::now()).unwrap();
            assert_eq!(peer.read(&mut [0; 1]).unwrap(), 0);
        });
        let owner = ResourceOwner::fresh();
        let request_owner = owner.clone();
        let worker = thread::spawn(move || {
            tauri::async_runtime::block_on(wait_input(async {
                let client = reqwest::Client::builder().no_proxy().build().unwrap();
                let response = client.get(format!("http://{address}")).send().await.unwrap();
                response.bytes().await.map_err(|e| e.to_string())
            }, || !request_owner.is_current()))
        });
        stalled.recv_timeout(Duration::from_secs(3)).unwrap();
        let start = Instant::now();
        owner.cancel();
        assert!(worker.join().unwrap().is_err());
        assert_eq!(tauri::async_runtime::block_on(wait_input(async { Ok(42) }, || false)).unwrap(), 42);
        assert!(start.elapsed() < Duration::from_millis(500));
        server.join().unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn file_grant_reads_the_selected_file_and_rejects_a_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.txt");
        fs::write(&path, "first").unwrap();
        let identity = file_identity(&open_local(&path).unwrap()).unwrap();
        let selected = SelectedFile {
            path: path.clone(),
            identity,
        };
        assert_eq!(read_text(&selected).unwrap(), json!("first"));
        fs::rename(&path, dir.path().join("original.txt")).unwrap();
        fs::write(&path, "replacement").unwrap();
        assert!(read_text(&selected).is_err());
    }

    #[test]
    fn changing_a_program_invalidates_its_previous_grant() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths {
            resources: dir.path().into(),
            grants: dir.path().into(),
        };
        let mut program = Program {
            code: String::new(),
            version: "version".into(),
            fingerprint: "first".into(),
        };
        let grant = Grant {
            fingerprint: program.fingerprint.clone(),
            file: None,
        };
        fs::write(
            grant_path(&paths, "sample"),
            serde_json::to_vec(&grant).unwrap(),
        )
        .unwrap();
        assert!(load_grant(&paths, "sample", &program).is_some());
        program.fingerprint = "updated".into();
        assert!(load_grant(&paths, "sample", &program).is_none());
    }

    #[test]
    fn warm_runner_envelope_rejects_oversized_unterminated_and_malformed_lines() {
        let valid = b"{\"ok\":true,\"data\":{\"v\":1}}\n";
        assert_eq!(parse_warm_runner_envelope(valid).unwrap()["ok"], true);
        assert!(parse_warm_runner_envelope(b"{\"ok\":true,\"data\":{\"v\":1}}").is_err());
        assert!(parse_warm_runner_envelope(b"not-json\n").is_err());
        let mut oversized = vec![b' '; MAX_OUTPUT + 129];
        oversized.push(b'\n');
        assert!(parse_warm_runner_envelope(&oversized).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn warm_runner_kills_daemon_on_oversized_or_malformed_stdout_without_leaking_tail() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let node_path = dir.path().join("bridge/runtime/node");
        fs::create_dir_all(node_path.parent().unwrap()).unwrap();
        let script = format!(
            "#!/bin/sh\n\
             pad=\"{}\"\n\
             while IFS= read -r line; do\n\
               case \"$line\" in\n\
                 *'\"source\":\"oversized\"'*)\n\
                   printf '{{\"ok\":true,\"data\":{{\"p\":\"%s\"}}}}{{\"ok\":true,\"data\":{{\"stale\":1}}}}\\n' \"$pad\"\n\
                   ;;\n\
                 *'\"source\":\"malformed\"'*)\n\
                   printf 'not-valid-json\\n{{\"ok\":true,\"data\":{{\"stale\":2}}}}\\n'\n\
                   ;;\n\
                 *)\n\
                   printf '{{\"ok\":true,\"data\":{{\"fresh\":1}}}}\\n'\n\
                   ;;\n\
               esac\n\
             done\n",
            "x".repeat(MAX_OUTPUT + 512)
        );
        fs::write(&node_path, script).unwrap();
        let mut perms = fs::metadata(&node_path).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&node_path, perms).unwrap();

        let oversized_err = run(dir.path(), "oversized", Value::Null, || false);
        assert!(oversized_err.is_err());
        assert!(WARM_RUNNER.get().unwrap().lock().unwrap().is_none());

        let after_oversized = run(dir.path(), "ok", Value::Null, || false).unwrap();
        assert_eq!(after_oversized, json!({"fresh": 1}));

        let malformed_err = run(dir.path(), "malformed", Value::Null, || false);
        assert!(malformed_err.is_err());
        assert!(WARM_RUNNER.get().unwrap().lock().unwrap().is_none());

        let after_malformed = run(dir.path(), "ok", Value::Null, || false).unwrap();
        assert_eq!(after_malformed, json!({"fresh": 1}));

        if let Some(slot) = WARM_RUNNER.get() {
            if let Ok(mut guard) = slot.lock() {
                if let Some(mut runner) = guard.take() {
                    runner.kill();
                }
            }
        }
    }
}
