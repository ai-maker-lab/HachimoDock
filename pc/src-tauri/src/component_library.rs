/*
 * [Input] Content-addressed petui publications plus ~/.claw-pet legacy draft roots.
 * [Output] Content-addressed formal local component library with one-time lossless
 *          legacy migration, atomic staging/publish, shared selection for UI and host services,
 *          strict deletion guards, bounded ZIP extraction, and scene/sprite preview metadata.
 * [Pos] Local component-library ownership node in pc/src-tauri/src
 * [Sync] If this file changes, update pc/.folder.md.
 */

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) mod offline_editions;

const CLAW_PET_DIR_NAME: &str = ".claw-pet";
const LEGACY_OPENCLAW_DIR_NAME: &str = ".openclaw";
const LEGACY_DRAFTS_DIR_NAME: &str = "component-drafts";
const COMPONENTS_DIR_NAME: &str = "components";
const COMPONENT_STAGING_DIR_NAME: &str = ".staging";
const COMPONENT_LIBRARY_DIR_NAME: &str = "library";
// Serialized imports also have unique times when the wall clock has coarse resolution.
static LIBRARY_MUTATION: std::sync::Mutex<u64> = std::sync::Mutex::new(0);
static BUNDLED_CONTENT: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<(String,String)>>> = std::sync::OnceLock::new();
const LEGACY_MIGRATION_MARKER: &str = ".legacy-component-migration-v1.json";
// Import budgets exceed the bounded widget/sprite contract while preventing ZIP bombs.
const COMPONENT_IMPORT_MAX_FILES: usize = 256;
const COMPONENT_IMPORT_MAX_BYTES: u64 = 16 * 1024 * 1024;
pub(crate) const FORBIDDEN_COMPONENT_SUFFIXES: &[&str] = &[
    "bat", "cmd", "com", "css", "dll", "dylib", "exe", "html", "js", "mjs", "cjs", "ps1", "py",
    "sh", "so", "svg",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentLibraryEntry {
    pub id: String,
    pub name: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub path: String,
    pub version_hash: String,
    pub is_bundled_copy: bool,
    pub mtime_ms: u64,
    pub created_at_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_user_import_at_ms: Option<u64>,
    pub dashboard: HashMap<String, String>,
    pub device_center_title: Option<String>,
    pub cover_data_url: Option<String>,
    pub wasm_preview: Option<WasmPreview>,
    pub buttons: Vec<serde_json::Value>,
    pub game_type: Option<String>,
    pub runtime_engine: Option<String>,
    pub data_source: Option<String>,
    pub media_source: Option<String>,
    pub feature_manifest: Option<serde_json::Value>,
    pub sync_requirements: crate::clawpkg::ComponentSyncRequirements,
    pub pc_extension: Option<serde_json::Value>,
    pub media_surface: Option<serde_json::Value>,
    pub app_runtime: Option<serde_json::Value>,
    pub input_policy: Option<serde_json::Value>,
    pub pc_application: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wasm_config: Option<serde_json::Value>,
    pub desktop_input: u8,
    pub desktop_keys: bool,
    pub instrument_source: Option<String>,
    pub scene_engine: Option<String>,
    pub game_preset: Option<String>,
    pub scene: Option<serde_json::Value>,
    pub scene_sprites: Vec<ComponentSceneSpritePreview>,
    pub kind: Option<String>,
    pub valid: bool,
    pub validation_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WasmPreview {
    sha256: String,
    canvas: Option<String>,
    host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    credentials: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    audio_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentSceneSpritePreview {
    pub id: String,
    pub data_url: String,
    pub frame_width: u32,
    pub frame_height: u32,
    pub frames: u32,
    pub fps: u32,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyMigrationSummary {
    pub schema_version: u32,
    pub completed_at_ms: u64,
    pub migrated_count: u32,
    pub skipped_count: u32,
    pub retained_source_roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentLibrarySnapshot {
    pub components: Vec<ComponentLibraryEntry>,
    pub library_path: String,
    pub migration: LegacyMigrationSummary,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteLibraryComponentInput {
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteLibraryComponentResult {
    pub ok: bool,
    pub deleted_component_id: String,
    pub deleted_path: String,
    pub recovery_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedComponent {
    pub recovery_id: String,
    pub component_id: String,
    pub name: String,
    pub deleted_at_ms: u64,
}
fn trash_root(home: &Path) -> PathBuf { library_root(home).parent().unwrap().join(".trash") }
pub fn removed(home: &Path) -> Result<Vec<RemovedComponent>, String> {
    let root=trash_root(home);
    if !root.exists(){return Ok(vec![]);}
    let mut records=Vec::new();
    for entry in fs::read_dir(root).map_err(|e|e.to_string())?.flatten() {
        if entry.file_type().map_err(|e|e.to_string())?.is_symlink(){continue;}
        let path=entry.path();
        if let Ok(bytes)=fs::read(path.join("record.json")) {
            if let Ok(record)=serde_json::from_slice::<RemovedComponent>(&bytes) {
                if uuid::Uuid::parse_str(&record.recovery_id).is_ok() && path.file_name().and_then(|s|s.to_str())==Some(record.recovery_id.as_str()) && crate::component_extension::valid_id(&record.component_id) && path.join(&record.component_id).is_dir(){records.push(record);}
            }
        }
    }
    records.sort_by_key(|r|std::cmp::Reverse(r.deleted_at_ms));
    Ok(records)
}
pub fn restore(home: &Path, recovery_id: &str) -> Result<(), String> {
    let _guard=LIBRARY_MUTATION.lock().map_err(|_|"组件库繁忙")?;
    let record=removed(home)?.into_iter().find(|r|r.recovery_id==recovery_id).ok_or("找不到可恢复的组件")?;
    let root=trash_root(home).canonicalize().map_err(|e|e.to_string())?;
    let source=root.join(recovery_id).join(&record.component_id).canonicalize().map_err(|e|e.to_string())?;
    if source.parent().and_then(|p|p.parent())!=Some(root.as_path()){return Err("恢复路径无效".into());}
    let target=library_root(home).join(&record.component_id);
    if target.exists(){return Err("本机已存在同 ID 组件。为避免覆盖，请先将当前本地副本移入回收站，再恢复所选版本。".into());}
    crate::program_autostart::native::component_changed(&record.component_id,false);
    crate::component_composition::library_mutation(&record.component_id,||fs::rename(source,target).map_err(|e|format!("恢复未完成，备份仍保留：{e}")))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn metadata_timestamp_ms(value: Option<SystemTime>) -> u64 {
    value
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn metadata_created_at_ms(metadata: &fs::Metadata) -> u64 {
    metadata_timestamp_ms(metadata.created().ok().or_else(|| metadata.modified().ok()))
}

fn next_user_import_at_ms(now: u64, previous: u64) -> u64 {
    now.max(previous.saturating_add(1))
}

fn components_root(home: &Path) -> PathBuf {
    home.join(CLAW_PET_DIR_NAME).join(COMPONENTS_DIR_NAME)
}

pub fn library_root(home: &Path) -> PathBuf {
    components_root(home).join(COMPONENT_LIBRARY_DIR_NAME)
}

fn staging_root(home: &Path) -> PathBuf {
    components_root(home).join(COMPONENT_STAGING_DIR_NAME)
}

fn ensure_layout(home: &Path) -> Result<(), String> {
    fs::create_dir_all(library_root(home))
        .map_err(|error| format!("创建正式组件库失败: {}", error))?;
    fs::create_dir_all(staging_root(home))
        .map_err(|error| format!("创建组件事务目录失败: {}", error))?;
    Ok(())
}

fn copy_dir_recursive_safe(source: &Path, destination: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source)
        .map_err(|error| format!("读取组件源失败 {}: {}", source.display(), error))?;
    if metadata.file_type().is_symlink() {
        return Err(format!("组件包不允许符号链接: {}", source.display()));
    }
    fs::create_dir_all(destination)
        .map_err(|error| format!("创建事务目录失败 {}: {}", destination.display(), error))?;
    for entry in fs::read_dir(source)
        .map_err(|error| format!("读取组件目录失败 {}: {}", source.display(), error))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let entry_source = entry.path();
        let entry_destination = destination.join(entry.file_name());
        let entry_type = entry
            .file_type()
            .map_err(|error| format!("读取组件文件类型失败: {}", error))?;
        if entry_type.is_symlink() {
            return Err(format!("组件包不允许符号链接: {}", entry_source.display()));
        }
        if entry_type.is_dir() {
            copy_dir_recursive_safe(&entry_source, &entry_destination)?;
        } else if entry_type.is_file() {
            fs::copy(&entry_source, &entry_destination).map_err(|error| {
                format!("复制组件文件失败 {}: {}", entry_source.display(), error)
            })?;
        }
    }
    Ok(())
}

pub(crate) fn extract_zip_safe(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    let bytes = crate::clawpkg::read_clawpkg_source_file(source, crate::clawpkg::CLAWPKG_MAX_ARCHIVE_BYTES as u64)?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
        .map_err(|error| format!("读取组件 zip 失败 {}: {}", source.display(), error))?;
    if archive.has_duplicate_names() {
        return Err("组件 zip 含重复路径".into());
    }
    if archive.len() > COMPONENT_IMPORT_MAX_FILES {
        return Err("组件 zip 文件数量超过导入限制".to_string());
    }
    let mut remaining = COMPONENT_IMPORT_MAX_BYTES;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        if entry.size() > remaining {
            return Err("组件 zip 解压大小超过导入限制".to_string());
        }
        if entry.name().map_err(|_| "组件 zip 文件名无效")?.contains(['\\', ':']) {
            return Err("组件 zip 含不安全的平台路径".to_string());
        }
        if entry
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("组件 zip 不允许符号链接".into());
        }
        let relative = entry
            .enclosed_name()
            .ok_or("组件 zip 含越界路径")?;
        let output = destination.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&output).map_err(|error| error.to_string())?;
            continue;
        }
        if let Some(parent) = output.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut output_file = fs::OpenOptions::new().write(true).create_new(true).open(&output)
            .map_err(|error| format!("组件 zip 含重复或无法写入的路径: {}", error))?;
        let copied = std::io::copy(&mut entry.by_ref().take(remaining + 1), &mut output_file)
            .map_err(|error| error.to_string())?;
        remaining = remaining.checked_sub(copied)
            .ok_or_else(|| "组件 zip 解压大小超过导入限制".to_string())?;
    }
    // Canonical ZIPs store files only. Materialize the empty asset root without
    // adding a hashed file or satisfying references to individual resources.
    fs::create_dir_all(destination.join("assets")).map_err(|error| error.to_string())
}

fn collect_package_files(
    root: &Path,
    current: &Path,
    files: &mut Vec<PathBuf>,
) -> Result<(), String> {
    for entry in fs::read_dir(current)
        .map_err(|error| format!("读取组件目录失败 {}: {}", current.display(), error))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        let path = entry.path();
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if file_type.is_symlink() {
            return Err(format!("组件包不允许符号链接: {}", path.display()));
        }
        if file_type.is_dir() {
            collect_package_files(root, &path, files)?;
        } else if file_type.is_file() {
            path.strip_prefix(root)
                .map_err(|_| "组件哈希路径越界".to_string())?;
            files.push(path);
        }
    }
    Ok(())
}

pub(crate) fn package_content_hash(root: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    collect_package_files(root, root, &mut files)?;
    let mut entries = Vec::with_capacity(files.len());
    for path in files {
        let relative = path.strip_prefix(root).map_err(|_| "组件哈希路径越界")?
            .to_string_lossy().replace('\\', "/");
        entries.push((relative, path));
    }
    entries.sort_by(|left, right| left.0.cmp(&right.0));
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 32 * 1024];
    for (relative, path) in entries {
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        let read_error = |error| format!("读取组件文件失败 {}: {}", path.display(), error);
        let mut file = fs::File::open(&path).map_err(read_error)?;
        loop {
            let n = file.read(&mut buffer).map_err(read_error)?;
            if n == 0 { break; }
            hasher.update(&buffer[..n]);
        }
        hasher.update([0]);
    }
    let digest = format!("{:x}", hasher.finalize());
    Ok(digest[..16].to_string())
}

fn validate_package_file_policy(root: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    collect_package_files(root, root, &mut files)?;
    for path in files {
        let suffix = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let python_entry = relative == Path::new(crate::component_python::PATH);
        if FORBIDDEN_COMPONENT_SUFFIXES.contains(&suffix.as_str()) && !python_entry {
            return Err(format!(
                "组件包不允许可执行或脚本文件: {}",
                relative.display()
            ));
        }
    }
    Ok(())
}

fn atomic_write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "JSON 目标目录无效".to_string())?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temp = parent.join(format!(
        ".{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        uuid::Uuid::new_v4()
    ));
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let mut file = fs::File::create(&temp).map_err(|error| error.to_string())?;
    file.write_all(&bytes).map_err(|error| error.to_string())?;
    file.write_all(b"\n").map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    fs::rename(&temp, path).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("写入组件迁移记录失败: {}", error)
    })
}

fn read_json_from_dir(path: &Path, relative: &str) -> Option<serde_json::Value> {
    fs::read(path.join(relative))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}
fn application_preview(path:&Path)->Option<serde_json::Value>{
    let mut v=read_json_from_dir(path,"pc/application.json")?;
    if v["engine"]=="pc-app-services-v3"&&v["service"]=="knowledge"||matches!(v["service"].as_str(),Some("calendar"|"books")){
        // The list view needs controls, not a multi-megabyte article database.
        v["content"]=serde_json::json!([]);
    }
    Some(v)
}

fn scene_sprite_previews(
    path: &Path,
    runtime: Option<&serde_json::Value>,
) -> Vec<ComponentSceneSpritePreview> {
    // Only bounded, package-owned regular files may become inline preview data.
    // Charge every completed read, even when decoding or a later check fails.
    fn read_preview_asset(root: &Path, asset: &str, suffix: &str, limit: u64, remaining: &mut u64) -> Option<Vec<u8>> {
        if !asset.ends_with(suffix) || asset.contains(['\\', ':'])
            || asset.chars().any(char::is_control)
            || asset.split('/').any(|part| part.is_empty() || part == "." || part == "..")
        {
            return None;
        }
        let mut source = root.to_path_buf();
        for part in Path::new(asset).components() {
            let std::path::Component::Normal(part) = part else { return None; };
            source.push(part);
            if fs::symlink_metadata(&source).ok()?.file_type().is_symlink() { return None; }
        }
        let source = source.canonicalize().ok()?;
        if !source.starts_with(root) || !fs::metadata(&source).ok()?.is_file() { return None; }
        let mut file = fs::File::open(source).ok()?;
        let metadata = file.metadata().ok()?;
        let cap = limit.min(*remaining);
        if !metadata.is_file() || metadata.len() == 0 || metadata.len() > cap { return None; }
        let mut bytes = Vec::new();
        let result = (&mut file).take(cap).read_to_end(&mut bytes);
        *remaining -= bytes.len() as u64;
        if result.is_err() || file.metadata().ok()?.len() != bytes.len() as u64 { return None; }
        Some(bytes)
    }
    fn read_image(root: &Path, asset: &str, limit: u64) -> Option<Vec<u8>> {
        let mut remaining = limit;
        read_preview_asset(root, asset, ".png", limit, &mut remaining)
    }
    fn append_keyframes(root: &Path, runtime: &serde_json::Value, images: &[serde_json::Value], previews: &mut Vec<ComponentSceneSpritePreview>) {
        let surface = &runtime["surface"];
        if surface["engine"] != "p4-app-surface-v1" || surface["graphics"] != "p4-app-graphics-v1"
            || crate::app_graphics::validate_keyframes(surface, Some(runtime)).is_err() { return; }
        let Some((frames, _)) = crate::app_graphics::keyframes(surface) else { return; };
        let Some(background) = images.first() else { return; };
        let (Some(id), Some(asset)) = (background["id"].as_str(), background["asset"].as_str()) else { return; };
        if !previews.iter().any(|image| image.id == id) { return; }
        // Match device compilation: original IDs first, then bg.2 ... bg.N.
        for frame in 2..=frames {
            let asset = crate::app_graphics::keyframe_asset(asset, frame);
            let Some(bytes) = read_image(root, &asset, 1024 * 1024) else { continue; };
            if crate::component_extension::decode_surface_image(background, &bytes).is_err() { continue; }
            previews.push(ComponentSceneSpritePreview {
                id: crate::app_graphics::keyframe_id(id, frame),
                data_url: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
                frame_width: 640, frame_height: 480, frames: 1, fps: 1,
            });
        }
    }
    fn media_asset_name(asset: &str, suffix: &str) -> bool {
        asset.strip_prefix("assets/").and_then(|name| name.strip_suffix(suffix))
            .is_some_and(|name| !name.is_empty() && name.len() <= 15
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c)))
    }

    let Some(runtime) = runtime else { return Vec::new(); };
    let Ok(root) = path.canonicalize() else { return Vec::new(); };
    let scene = runtime.get("scene").and_then(|scene| scene.get("sprites"));
    // Preserve the legacy precedence, including an explicitly empty sprite array.
    // A media-only surface need not declare ordinary images at all.
    let images = scene.or_else(|| runtime.get("surface").and_then(|s| s.get("images")))
        .and_then(|value| value.as_array()).map(Vec::as_slice).unwrap_or(&[]);
    let mut previews: Vec<ComponentSceneSpritePreview> = images.iter().filter_map(|sprite| {
        let id = sprite.get("id")?.as_str()?.to_string();
        let asset = sprite.get("asset")?.as_str()?;
        let limit = if sprite["encoding"] == "jpeg" { 1024 * 1024 } else { 128 * 1024 };
        let bytes = read_image(&root, asset, limit)?;
        Some(ComponentSceneSpritePreview {
            id,
            data_url: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
            frame_width: u32::try_from(sprite.get("frame_width")?.as_u64()?).ok()?,
            frame_height: u32::try_from(sprite.get("frame_height")?.as_u64()?).ok()?,
            frames: u32::try_from(sprite.get("frames")?.as_u64()?).ok()?,
            fps: u32::try_from(sprite.get("fps")?.as_u64()?).ok()?,
        })
    }).collect();
    if scene.is_none() { append_keyframes(&root, runtime, images, &mut previews); }

    let surface = &runtime["surface"];
    let bigs = surface["big_images"].as_array();
    let nodes = surface["elements"].as_array();
    let has_media = bigs.is_some_and(|items| !items.is_empty())
        || nodes.is_some_and(|items| items.iter().any(|node| node["type"] == "clip"));
    if !has_media || surface["engine"] != "p4-app-surface-v1"
        || surface["graphics"] != "p4-app-graphics-v1" || surface["bindings"] != "p4-variable-bindings-v1" {
        return previews;
    }
    let mut errors = Vec::new();
    crate::component_capability_ext::validate_runtime(runtime, &mut errors);
    if !errors.is_empty() { return previews; }

    // Independent media IDs never replace/reorder image, font or sprite entries.
    // This shared budget includes bytes read for invalid PNGs and rejected clips.
    let mut remaining = COMPONENT_IMPORT_MAX_BYTES;
    for big in bigs.into_iter().flatten() {
        let (Some(id), Some(asset), Some(width), Some(height)) =
            (big["id"].as_str(), big["asset"].as_str(), big["width"].as_u64(), big["height"].as_u64()) else { continue; };
        if !(241..=1280).contains(&width) || !(1..=960).contains(&height) || !media_asset_name(asset, ".png") { continue; }
        let Some(bytes) = read_preview_asset(&root, asset, ".png", COMPONENT_IMPORT_MAX_BYTES, &mut remaining) else { continue; };
        use image::ImageDecoder;
        let Ok(mut decoder) = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&bytes)) else { continue; };
        let (actual_width, actual_height) = decoder.dimensions();
        // Reject mismatched/oversized headers before allocating decoded pixels.
        if actual_width > 1280 || actual_height > 960
            || (u64::from(actual_width), u64::from(actual_height)) != (width, height) { continue; }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(1280); limits.max_image_height = Some(960); limits.max_alloc = Some(COMPONENT_IMPORT_MAX_BYTES);
        if decoder.set_limits(limits).is_err() || image::DynamicImage::from_decoder(decoder).is_err() { continue; }
        previews.push(ComponentSceneSpritePreview {
            id: format!("big:{id}"),
            data_url: format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
            frame_width: width as u32, frame_height: height as u32, frames: 1, fps: 1,
        });
    }
    for node in nodes.into_iter().flatten().filter(|node| node["type"] == "clip") {
        let (Some(asset), Some(width), Some(height)) = (node["asset"].as_str(), node["w"].as_u64(), node["h"].as_u64()) else { continue; };
        if !media_asset_name(asset, ".mp4") || !matches!((width, height), (160, 120) | (320, 240)) { continue; }
        let Some(bytes) = read_preview_asset(&root, asset, ".mp4", COMPONENT_IMPORT_MAX_BYTES, &mut remaining) else { continue; };
        previews.push(ComponentSceneSpritePreview {
            id: format!("clip:{asset}"),
            data_url: format!("data:video/mp4;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)),
            frame_width: width as u32, frame_height: height as u32,
            frames: crate::component_capability_ext::CLIP_MAX_FRAMES, fps: crate::component_capability_ext::CLIP_FPS,
        });
    }
    previews
}

fn entry_from_directory(path: &Path) -> Result<ComponentLibraryEntry, String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("读取组件目录失败 {}: {}", path.display(), error))?;
    let validation = crate::clawpkg::validate_clawpkg_at_path(path)?;
    let fallback_manifest = read_json_from_dir(path, "component.json");
    let (id, name, dashboard) = if let Some(manifest) = validation.manifest.as_ref() {
        (
            manifest.id.clone(),
            manifest.name.clone(),
            manifest.dashboard.clone(),
        )
    } else {
        let id = fallback_manifest
            .as_ref()
            .and_then(|value| value.get("id"))
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        if id.is_empty() {
            return Err(format!("组件缺少可读取的 ID: {}", path.display()));
        }
        let name = fallback_manifest
            .as_ref()
            .and_then(|value| value.get("name"))
            .and_then(|value| value.as_str())
            .unwrap_or(&id)
            .to_string();
        (id, name, HashMap::new())
    };
    let description = fallback_manifest
        .as_ref()
        .and_then(|value| value.get("description"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let kind = fallback_manifest
        .as_ref()
        .and_then(|value| value.get("kind"))
        .and_then(|value| value.as_str())
        .map(str::to_string);
    let version = fallback_manifest
        .as_ref()
        .and_then(|value| value.get("version"))
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let runtime = read_json_from_dir(path, "runtime/widget.json");
    let game_type = runtime
        .as_ref()
        .and_then(|value| value.get("game"))
        .and_then(|value| value.get("type"))
        .and_then(|value| value.as_str())
        .map(str::to_string);
    let runtime_engine = runtime
        .as_ref()
        .and_then(|value| value.get("engine"))
        .and_then(|value| value.as_str())
        .map(str::to_string);
    let scene_engine = runtime
        .as_ref()
        .filter(|value| value.get("scene").is_some())
        .map(|value| {
            if value["scene"]["engine"]=="p4-touch-slice-v1" {"p4-touch-slice-v1".to_string()}
            else if value["scene"]["engine"]==crate::side_scene::ENGINE {crate::side_scene::ENGINE.to_string()}
            else if runtime_engine.as_deref() == Some("p4-bounded-runtime-v4") {
                "p4-grid-scene-v2".to_string()
            } else {
                "p4-grid-scene-v1".to_string()
            }
        });
    let scene = runtime
        .as_ref()
        .and_then(|value| value.get("scene"))
        .cloned();
    let scene_sprites = if validation.ok {
        scene_sprite_previews(path, runtime.as_ref())
    } else {
        Vec::new()
    };
    let game_preset = game_type.clone();
    let buttons = if validation.ok {
        read_json_from_dir(path, "buttons.json")
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let version_hash = match path
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| value.len() == 16 && value.chars().all(|ch| ch.is_ascii_hexdigit()))
        .map(str::to_string) {
            Some(hash) => hash,
            None => package_content_hash(path)?,
        };
    let pc_application = if validation.ok {application_preview(path)}else{None};
    let pc_extension = if validation.ok {read_json_from_dir(path,"pc/extension.json")}else{None};
    let (desktop_input, desktop_keys) = runtime.as_ref().filter(|_| validation.ok)
            .and_then(|v| v["hachiWasm"].as_str())
            .and_then(|digest| {
                let bytes = crate::clawpkg::read_clawpkg_source_file(&path.join("runtime/app.wasm"), crate::clawpkg::HACHI_MAX_MODULE_BYTES as u64).ok()?;
                match crate::clawpkg::desktop_input_profile(&bytes)? {
                    // Pre-ABI guest with a verified activity-only adapter on the device.
                    (0, false) if digest == "cd715842f4be99be63466b5f2d78c396ff470c3c7209337cfd5cb32959cc3b59" => Some((1, false)),
                    flags => Some(flags),
                }
            }).unwrap_or_default();
    Ok(ComponentLibraryEntry {
        feature_manifest: runtime.as_ref().filter(|_| validation.ok).map(|r| crate::petui_authoring::features::manifest(&id,r,pc_application.as_ref(),pc_extension.is_some())),
        id: id.clone(),
        name,
        author: fallback_manifest.as_ref().and_then(|v|v.get("author")).and_then(|v|v.as_str()).map(|v|crate::widget_data::bounded_text(v,120)).unwrap_or_default(),
        description,
        version,
        path: path.display().to_string(),
        is_bundled_copy: BUNDLED_CONTENT.get_or_init(Default::default).lock().unwrap().contains(&(id.clone(),version_hash.clone())),
        version_hash,
        mtime_ms: metadata_timestamp_ms(metadata.modified().ok()),
        created_at_ms: metadata_created_at_ms(&metadata),
        last_user_import_at_ms: None,
        dashboard,
        device_center_title: runtime.as_ref().map(|widget| {
            widget["dashboard"]["title"].as_str()
                .filter(|title| !title.is_empty()).unwrap_or(&id).to_owned()
        }),
        cover_data_url: if validation.ok {
            crate::clawpkg::read_clawpkg_source_file(
                &path.join(crate::clawpkg::HACHI_COVER_PATH), crate::clawpkg::HACHI_COVER_MAX,
            ).ok().map(|bytes| format!("data:image/png;base64,{}",
                base64::engine::general_purpose::STANDARD.encode(bytes))).or_else(||{
                    let components=path.parent()?.parent()?.parent()?;
                    let hash=path.file_name()?.to_str()?;
                    let bytes=crate::clawpkg::read_clawpkg_source_file(&components.join("community/covers").join(format!("{id}-{hash}.jpg")),2*1024*1024).ok()?;
                    Some(format!("data:image/jpeg;base64,{}",base64::engine::general_purpose::STANDARD.encode(bytes)))
                })
        } else { None },
        wasm_preview: runtime.as_ref().filter(|_| validation.ok).and_then(|runtime| {
            Some(WasmPreview {
                sha256: runtime["hachiWasm"].as_str()?.to_owned(),
                canvas: runtime["hachiCanvas"].as_str().map(str::to_owned),
                host: runtime["hachiHost"].as_str().map(str::to_owned),
                credentials: runtime["hachiCredentials"].as_str().map(str::to_owned),
                audio_sha256: runtime["hachiAudioSha256"].as_str().map(str::to_owned),
            })
        }),
        buttons,
        game_type,
        runtime_engine,
        data_source: runtime.as_ref().and_then(|v| v.get("data")).and_then(|v| v.get("source")).and_then(|v| v.as_str()).map(str::to_string),
        media_source: runtime.as_ref().and_then(|v| v.get("media")).and_then(|v| v.get("source")).and_then(|v| v.as_str()).map(str::to_string),
        sync_requirements: runtime.as_ref()
            .map(crate::clawpkg::ComponentSyncRequirements::from_runtime)
            .unwrap_or_default(),
        pc_extension,
        media_surface: if validation.ok {runtime.as_ref().and_then(|v|v.get("surface")).cloned()}else{None},
        app_runtime: if validation.ok {runtime.as_ref().filter(|v|v["surface"]["engine"]=="p4-app-surface-v1").cloned()}else{None},
        input_policy: if validation.ok {runtime.as_ref().and_then(|v|v.get("input")).cloned()}else{None},
        pc_application,
        desktop_input,
        desktop_keys,
        wasm_config: if validation.ok {
            read_json_from_dir(path, crate::wasm_config::PATH)
        } else {
            None
        },
        instrument_source: runtime.as_ref().and_then(|v| v.get("instrument")).and_then(|v| v.get("source")).and_then(|v| v.as_str()).map(str::to_string),
        scene_engine,
        game_preset,
        scene,
        scene_sprites,
        kind,
        valid: validation.ok,
        validation_errors: validation.errors,
    })
}

pub(crate) fn publish_source(home: &Path, source: &Path) -> Result<ComponentLibraryEntry, String> {
    publish_source_with_stager(home, source, stage_source_package)
}
pub(crate) fn publish_authored(home: &Path, source: &Path) -> Result<ComponentLibraryEntry, String> {
    publish_source_with_stager(home, source, |input, destination| {
        stage_source_package(input, destination)?;
        let path = destination.join(crate::clawpkg::HACHI_COVER_PATH);
        if !path.is_file() { return crate::clawpkg::require_publication_cover(None); }
        let bytes = crate::clawpkg::read_clawpkg_source_file(&path, crate::clawpkg::HACHI_COVER_MAX)?;
        crate::clawpkg::require_publication_cover(Some(&bytes))
    })
}
fn publish_source_with_stager(
    home: &Path, source: &Path,
    stage: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> Result<ComponentLibraryEntry, String> {
    publish_with_receipt(home, source, stage, None, true)
}

fn publish_with_receipt(
    home: &Path, source: &Path,
    stage: impl FnOnce(&Path, &Path) -> Result<(), String>,
    receipt: Option<crate::petui_authoring::CheckedWasm>,
    user_import: bool,
) -> Result<ComponentLibraryEntry, String> {
    let mut last_user_import = LIBRARY_MUTATION.lock().map_err(|_| "组件库繁忙")?;
    publish_with_receipt_locked(home, source, stage, receipt, user_import, &mut last_user_import)
}

// Capture an explicit choice (including a re-selection of identical bytes) or
// the absence of a local package. Never keep a library lock across the network.
pub(crate) struct DownloadBase {
    pub(crate) entry: Option<ComponentLibraryEntry>,
    id: String,
    receipt: Option<[u8; 32]>,
}

pub(crate) fn download_base(home: &Path, id: &str) -> Result<DownloadBase, String> {
    if !crate::component_extension::valid_id(id) { return Err("组件 ID 无效".into()); }
    migrate_legacy_once(home)?;
    let _guard = LIBRARY_MUTATION.lock().map_err(|_| "组件库繁忙")?;
    let entry = installed_version(home, id)?.map(|v| checked_host_entry(id, v)).transpose()?;
    if entry.as_ref().is_some_and(|e| !e.valid) {
        return Err("本机组件不可用，请先核对本机版本".into());
    }
    let receipt = entry.as_ref().and_then(|e| link_receipt(home, id, &e.version_hash));
    Ok(DownloadBase { id: id.to_owned(), entry, receipt })
}

pub(crate) fn publish_download(
    home: &Path, id: &str, source: &Path, base: &DownloadBase,
    before_import: impl FnOnce() -> Result<(), String>,
) -> Result<ComponentLibraryEntry, String> {
    let mut last_user_import = LIBRARY_MUTATION.lock().map_err(|_| "组件库繁忙")?;
    let expected = base.entry.as_ref().map(|entry| entry.version_hash.as_str());
    let current = installed_version(home, id)?.map(|v| package_content_hash(&v.path)).transpose()?;
    if base.id != id || current.as_deref() != expected
        || current.as_deref().and_then(|hash| link_receipt(home, id, hash)) != base.receipt {
        return Err("下载期间本机组件已变化，已保留当前版本，请刷新后重新确认。".into());
    }
    // Only a current download may claim provenance and change the selection.
    before_import()?;
    publish_with_receipt_locked(home, source, stage_source_package, None, true, &mut last_user_import)
}

// Device submission follows the current formal selection. A path and its hash
// can still be valid long after another revision has been selected.
pub(crate) fn require_selected_for_install(source: &Path, id: &str) -> Result<(), String> {
    // <home>/.claw-pet/components/library/<id>/<revision>
    let Some(home) = source.ancestors().nth(5) else { return Ok(()); };
    if source.ancestors().nth(2) != Some(library_root(home).as_path()) {
        return Ok(()); // A direct file, draft or shipped resource.
    }
    if !crate::component_extension::valid_id(id) { return Err("组件 ID 无效".into()); }
    let _guard = LIBRARY_MUTATION.lock().map_err(|_| "组件库繁忙")?;
    if !installed_version(home, id)?.is_some_and(|v| v.path == source) {
        return Err("本机组件已变化，请重新确认版本再同步。".into());
    }
    Ok(())
}

fn publish_with_receipt_locked(
    home: &Path, source: &Path,
    stage: impl FnOnce(&Path, &Path) -> Result<(), String>,
    receipt: Option<crate::petui_authoring::CheckedWasm>,
    user_import: bool, last_user_import: &mut u64,
) -> Result<ComponentLibraryEntry, String> {
    let (mut entry, changing_selection) = publish_source_locked_with_stager(home, source, stage, receipt, true)?;
    let acceptance=components_root(home).join("acceptance");
    fs::create_dir_all(&acceptance).map_err(|e|e.to_string())?;
    atomic_write_json(&acceptance.join(format!("{}.json",entry.version_hash)),&serde_json::json!({
        "packageHash":entry.version_hash,"clientVersion":env!("CARGO_PKG_VERSION"),"checkedAt":now_ms(),
        "scope":if entry.wasm_preview.is_some(){"native-startup-frames-inputs-three-seeds"}else{"declarative-contract-assets"},
        "fullGameplayVerified":false
    }))?;
    let selections=components_root(home).join("selected");
    fs::create_dir_all(&selections).map_err(|e|e.to_string())?;
    let now = now_ms();
    entry.last_user_import_at_ms = user_import.then(|| next_user_import_at_ms(now, *last_user_import));
    let imported_at = entry.last_user_import_at_ms.unwrap_or(now);
    let select = || atomic_write_json(&selections.join(format!("{}.json", entry.id)), &serde_json::json!({
        "hash": entry.version_hash,
        "importedAt": imported_at,
        "lastUserImportAtMs": entry.last_user_import_at_ms,
        "selectionId": uuid::Uuid::new_v4().to_string()
    }));
    if changing_selection {
        crate::program_autostart::native::component_changed(&entry.id, false);
        crate::component_composition::library_mutation(&entry.id, select)?;
    } else {
        select()?;
    }
    if user_import { *last_user_import = imported_at; }
    Ok(entry)
}
pub(crate) fn import_hachiapp(home: &Path, source: &Path) -> Result<ComponentLibraryEntry, String> {
    import_built_package(home, source, None)
}

pub(crate) fn import_built_package(
    home: &Path, source: &Path, receipt: Option<crate::petui_authoring::CheckedWasm>,
) -> Result<ComponentLibraryEntry, String> {
    let extension = source.extension().and_then(|value| value.to_str()).unwrap_or("");
    if !source.is_file() || !(extension.eq_ignore_ascii_case("hachiapp") || extension.eq_ignore_ascii_case("clawpkg")) {
        return Err("请选择 .hachiapp 或旧 .clawpkg 文件".into());
    }
    publish_with_receipt(home, source, |input, destination| {
        stage_source_package(input, destination)?;
        let path = destination.join("hachiapp.json");
        if !path.exists() {
            if extension.eq_ignore_ascii_case("hachiapp") {
                return Err(".hachiapp 缺少包清单".into());
            }
            let info = read_json_from_dir(destination, "component.json")
                .ok_or("缺少组件清单")?;
            atomic_write_json(&path, &serde_json::json!({"format":"hachiapp/1","id":info["id"]}))?;
        }
        Ok(())
    }, receipt, true)
}

fn stage_source_package(source: &Path, destination: &Path) -> Result<(), String> {
    if source.is_dir() {
        copy_dir_recursive_safe(source, destination)
    } else if source.is_file() {
        extract_zip_safe(source, destination)
    } else {
        Err(format!("组件源不存在: {}", source.display()))
    }
}
fn publish_source_locked(home: &Path, source: &Path) -> Result<ComponentLibraryEntry, String> {
    publish_source_locked_with_stager(home, source, stage_source_package, None, false).map(|(entry, _)| entry)
}
// A per-call staging seam allows deterministic source-replacement tests. No
// global hook exists; production always uses the real copy/extract stager.
fn publish_source_locked_with_stager(
    home: &Path, source: &Path,
    stage: impl FnOnce(&Path, &Path) -> Result<(), String>,
    receipt: Option<crate::petui_authoring::CheckedWasm>,
    selects: bool,
) -> Result<(ComponentLibraryEntry, bool), String> {
    ensure_layout(home)?;
    let validation = crate::clawpkg::validate_clawpkg_at_path(source)?;
    if !validation.ok {
        return Err(format!("组件包校验失败: {}", validation.errors.join("; ")));
    }
    let manifest = validation
        .manifest
        .ok_or_else(|| "组件包缺少可发布 manifest".to_string())?;
    let job_root = staging_root(home).join(format!("desktop-import-{}", uuid::Uuid::new_v4()));
    let staged_package = job_root.join("package");
    let staged_result = stage(source, &staged_package);
    if let Err(error) = staged_result {
        let _ = fs::remove_dir_all(&job_root);
        return Err(error);
    }
    let publish_result = (|| {
        validate_package_file_policy(&staged_package)?;
        let staged_validation = crate::clawpkg::validate_clawpkg_at_path(&staged_package)?;
        if !staged_validation.ok {
            return Err(format!(
                "组件复制后校验失败: {}",
                staged_validation.errors.join("; ")
            ));
        }
        let staged_manifest = staged_validation.manifest.as_ref()
            .ok_or_else(|| "暂存组件缺少可发布 manifest".to_string())?;
        if staged_manifest.id != manifest.id {
            return Err("组件来源在导入期间发生变化，请重新选择后导入".to_string());
        }
        let wasm = staged_package.join("runtime/app.wasm");
        if wasm.is_file() {
            let bytes = crate::clawpkg::read_clawpkg_source_file(&wasm, crate::clawpkg::HACHI_MAX_MODULE_BYTES as u64)?;
            if !receipt.is_some_and(|proof| proof.accepts(&bytes)) {
                crate::petui_authoring::validate_wasm(&bytes)?;
            }
        }
        let version_hash = package_content_hash(&staged_package)?;
        let component_root = library_root(home).join(&manifest.id);
        let destination = component_root.join(&version_hash);
        if destination.exists() {
            let existing_hash = package_content_hash(&destination)?;
            if existing_hash != version_hash {
                return Err(format!("正式组件目录哈希冲突: {}", destination.display()));
            }
            let changing_selection = selects && !installed_version(home, &manifest.id).is_ok_and(|current| {
                current.is_some_and(|v| v.address.or_else(|| package_content_hash(&v.path).ok())
                    .as_ref() == Some(&version_hash))
            });
            return Ok((entry_from_directory(&destination)?, changing_selection));
        }
        // If an older package is explicitly pinned it stays current until the
        // selection file changes. Fence existing jobs at that exact commit.
        let changing_selection = selects && matches!(selected_package(home, &manifest.id), Ok(Some(_)));
        fs::create_dir_all(&component_root).map_err(|error| error.to_string())?;
        let publish = || fs::rename(&staged_package, &destination).map_err(|e| e.to_string());
        let result = if changing_selection {
            publish()
        } else {
            crate::program_autostart::native::component_changed(&manifest.id, false);
            crate::component_composition::library_mutation(&manifest.id, publish)
        };
        if let Err(error) = result {
            if destination.exists() {
                let existing_hash = package_content_hash(&destination)?;
                if existing_hash == version_hash {
                    return Ok((entry_from_directory(&destination)?, selects));
                }
            }
            return Err(format!("原子发布组件失败: {}", error));
        }
        Ok((entry_from_directory(&destination)?, changing_selection))
    })();
    let _ = fs::remove_dir_all(&job_root);
    publish_result
}

/// Install build-owned resource packages through the same validated atomic
/// importer as downloaded components. Keep every previous/user revision and
/// all host state; never copy the user's library into a distributable build.
pub(crate) fn ensure_bundled(home: &Path, root: &Path) -> Result<(), String> {
    let _guard=LIBRARY_MUTATION.lock().map_err(|_|"组件库繁忙")?;
    if !root.is_dir() { return Ok(()); }
    let removed_ids:std::collections::HashSet<_>=removed(home)?.into_iter().map(|r|r.component_id).collect();
    for item in fs::read_dir(root).map_err(|e|e.to_string())? {
        let source=item.map_err(|e|e.to_string())?.path();
        if !source.is_dir() || !source.join("component.json").is_file() { continue; }
        let manifest=read_json_from_dir(&source,"component.json").ok_or("内置组件清单不可读")?;
        let id=manifest["id"].as_str().filter(|id|crate::component_extension::valid_id(id)).ok_or("内置组件 ID 无效")?;
        // Delisted components must not be silently restored by an upgrade.
        if matches!(id,"music-player"|"hachimi-agent"|"hachimi-desk") { continue; }
        if removed_ids.contains(id) {continue;}
        let hash=package_content_hash(&source)?;
        BUNDLED_CONTENT.get_or_init(Default::default).lock().unwrap().insert((id.to_owned(),hash.clone()));
        let destination=library_root(home).join(id).join(&hash);
        if destination.is_dir() && package_content_hash(&destination)?==hash {continue;}
        publish_source_locked(home,&source).map_err(|error| format!("{id}: {error}"))?;
    }
    Ok(())
}

/// Built-in resources are immutable within a packaged process. Retry failures;
/// don't re-hash every bundled PNG on each UI refresh. Developer mode remains live.
pub(crate) fn ensure_bundled_for_ui(home:&Path,root:&Path)->Result<(),String>{
    if cfg!(debug_assertions){return ensure_bundled(home,root);}
    static SEEDED:std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<(PathBuf,PathBuf)>>> = std::sync::OnceLock::new();
    let mut done=SEEDED.get_or_init(Default::default).lock().map_err(|_|"组件初始化繁忙")?;
    let key=(home.to_path_buf(),root.to_path_buf());
    if done.contains(&key){return Ok(());}
    ensure_bundled(home,root)?;if root.is_dir(){done.insert(key);}Ok(())
}

// Device host requests can arrive before the component-center view has ever
// mounted (especially on a clean installation). Share the same atomic seed
// gate with the UI; never require a user to visit a page to install PC data.
static BUNDLED_HOST_ROOT: std::sync::OnceLock<(PathBuf,PathBuf)> = std::sync::OnceLock::new();
/// Recovery may use only the shipped, validated package for the same identity.
/// Never restore a deliberately removed component or substitute a community update.
pub(crate) fn bundled_repair_source(id:&str)->Result<Option<ComponentLibraryEntry>,String>{
    if !crate::component_extension::valid_id(id){return Ok(None);}
    let Some((home,root))=BUNDLED_HOST_ROOT.get()else{return Ok(None);};
    if removed(home)?.iter().any(|r|r.component_id==id){return Ok(None);}
    let path=root.join(id);if !path.is_dir(){return Ok(None);}
    let entry=inspect(&path)?;
    if !entry.valid||entry.id!=id{return Err("内置恢复包校验失败，设备原数据未修改".into());}
    Ok(Some(entry))
}
pub(crate) fn configure_bundled_host(home:PathBuf,root:PathBuf){
    if BUNDLED_HOST_ROOT.set((home.clone(),root.clone())).is_err(){return;}
    std::thread::spawn(move||{
        if ensure_bundled_for_host(&home,&root).is_err(){
            eprintln!("[components] bundled initialization failed; host requests may retry");
        }
    });
}
fn ensure_bundled_for_host(home:&Path,root:&Path)->Result<(),String>{
    if !root.is_dir(){return Err("客户端内置组件资源缺失，请重新安装客户端；原数据未修改".into());}
    ensure_bundled_for_ui(home,root).map_err(|_|"客户端组件资源初始化失败，请检查磁盘空间后重试；原数据保留".into())
}

fn preview_fingerprint(path:&Path)->Result<Vec<u8>,String>{
    fn visit(path:&Path,depth:usize,count:&mut usize,hash:&mut Sha256)->Result<(),String>{
        *count+=1;if depth>16||*count>10000{return Err("组件预览文件过多".into());}
        let meta=fs::symlink_metadata(path).map_err(|_|"组件预览不可读")?;
        if meta.file_type().is_symlink(){return Err("组件预览不允许符号链接".into());}
        hash.update(path.as_os_str().to_string_lossy().as_bytes());hash.update(meta.len().to_le_bytes());
        hash.update(meta.modified().map_err(|_|"无法读取修改时间")?.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos().to_le_bytes());
        if meta.is_dir(){let mut entries=fs::read_dir(path).map_err(|_|"组件预览不可读")?.collect::<Result<Vec<_>,_>>().map_err(|_|"组件预览不可读")?;
            entries.sort_by_key(|e|e.path());for entry in entries{visit(&entry.path(),depth+1,count,hash)?;}}
        Ok(())
    }
    let mut hash=Sha256::new();visit(path,0,&mut 0,&mut hash)?;Ok(hash.finalize().to_vec())
}

/// UI-only metadata/image cache. Execution and sync still use full validation.
fn preview_entry(path:&Path)->Result<ComponentLibraryEntry,String>{
    type Cache=Vec<(PathBuf,Vec<u8>,std::time::Instant,ComponentLibraryEntry)>;
    static CACHE:std::sync::OnceLock<std::sync::Mutex<Cache>>=std::sync::OnceLock::new();
    let fingerprint=preview_fingerprint(path)?;
    let cache=CACHE.get_or_init(Default::default).lock().map_err(|_|"组件预览繁忙")?;
    if let Some((_,_,_,entry))=cache.iter().find(|(p,fp,at,_)|p==path&&fp==&fingerprint&&at.elapsed()<std::time::Duration::from_secs(300)){return Ok(entry.clone());}
    drop(cache);
    let mut entry=entry_from_directory(path)?;
    if package_content_hash(path)?!=entry.version_hash {entry.valid=false;entry.validation_errors.push("组件内容已变化，请重新导入".into());}
    let mut cache=CACHE.get().unwrap().lock().map_err(|_|"组件预览繁忙")?;
    cache.retain(|(p,_,_,_)|p!=path);if cache.len()>=512{cache.remove(0);}
    cache.push((path.to_path_buf(),fingerprint,std::time::Instant::now(),entry.clone()));Ok(entry)
}

fn legacy_roots(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(CLAW_PET_DIR_NAME).join(LEGACY_DRAFTS_DIR_NAME),
        home.join(LEGACY_OPENCLAW_DIR_NAME)
            .join(LEGACY_DRAFTS_DIR_NAME),
    ]
}

fn legacy_candidates(root: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    let Ok(entries) = fs::read_dir(root) else {
        return candidates;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.join("component.json").is_file() {
                candidates.push(path);
            } else if let Ok(children) = fs::read_dir(&path) {
                for child in children.flatten() {
                    let child_path = child.path();
                    if child_path.is_dir() && child_path.join("component.json").is_file() {
                        candidates.push(child_path);
                    }
                }
            }
        } else if path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| {
                value.eq_ignore_ascii_case("zip") || value.eq_ignore_ascii_case("clawpkg")
            })
        {
            candidates.push(path);
        }
    }
    candidates
}

fn migrate_legacy_once(home: &Path) -> Result<LegacyMigrationSummary, String> {
    ensure_layout(home)?;
    let marker = components_root(home).join(LEGACY_MIGRATION_MARKER);
    if marker.is_file() {
        if let Ok(bytes) = fs::read(&marker) {
            if let Ok(summary) = serde_json::from_slice::<LegacyMigrationSummary>(&bytes) {
                return Ok(summary);
            }
        }
    }
    let roots = legacy_roots(home);
    let mut summary = LegacyMigrationSummary {
        schema_version: 1,
        completed_at_ms: now_ms(),
        migrated_count: 0,
        skipped_count: 0,
        retained_source_roots: roots
            .iter()
            .filter(|root| root.exists())
            .map(|root| root.display().to_string())
            .collect(),
    };
    for root in roots.iter().filter(|root| root.exists()) {
        for candidate in legacy_candidates(root) {
            match publish_with_receipt(home, &candidate, stage_source_package, None, false) {
                Ok(_) => summary.migrated_count += 1,
                Err(error) => {
                    summary.skipped_count += 1;
                    eprintln!(
                        "[component-library] legacy source retained but not migrated {}: {}",
                        candidate.display(),
                        error
                    );
                }
            }
        }
    }
    summary.completed_at_ms = now_ms();
    atomic_write_json(&marker, &summary)?;
    Ok(summary)
}

fn release_version(value: &str) -> Option<semver::Version> {
    // Publishing tools preserve source directory timestamps; content hashes do
    // not order releases. Prefer declared SemVer, then dates for same-version
    // edits and legacy packages. Option ordering keeps mixed legacy/SemVer
    // comparisons transitive; build metadata does not affect release precedence.
    semver::Version::parse(value.trim()).ok().map(|mut v| {
        v.build = semver::BuildMetadata::EMPTY;
        v
    })
}

fn compare_component_versions(left: &ComponentLibraryEntry, right: &ComponentLibraryEntry) -> std::cmp::Ordering {
    release_version(&right.version).cmp(&release_version(&left.version))
        .then_with(|| right.created_at_ms.cmp(&left.created_at_ms))
        .then_with(|| right.mtime_ms.cmp(&left.mtime_ms))
        .then_with(|| right.version_hash.cmp(&left.version_hash))
}

#[cfg(test)]
fn scan_latest_versions(home: &Path) -> Result<Vec<ComponentLibraryEntry>, String> {
    scan_versions(home, &mut Vec::new())
}
struct SelectedPackage {
    path: PathBuf,
    hash: String,
    imported_at: u64,
    last_user_import_at_ms: Option<u64>,
}

fn is_package_address(name: &str) -> bool {
    name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

// A CLI import can change the selected package in another process. Check
// a bounded receipt and the selected directory without taking the library
// lock from inside a composition transaction. No component contents are read.
pub(crate) fn link_receipt(home:&Path,id:&str,hash:&str)->Option<[u8;32]> {
    use std::io::Read;
    if !crate::component_extension::valid_id(id) || !is_package_address(hash) {return None}
    let root=library_root(home).join(id);
    if !fs::symlink_metadata(&root).ok()?.is_dir() || !fs::symlink_metadata(root.join(hash)).ok()?.is_dir(){return None}
    let path=components_root(home).join("selected").join(format!("{id}.json"));
    if !fs::symlink_metadata(&path).ok()?.is_file(){return None}
    let mut bytes=Vec::new();
    fs::File::open(path).ok()?.take(1025).read_to_end(&mut bytes).ok()?;
    if bytes.len()>1024{return None}
    let selection:serde_json::Value=serde_json::from_slice(&bytes).ok()?;
    if selection["hash"]!=hash || !selection["importedAt"].is_u64(){return None}
    Some(Sha256::digest(bytes).into())
}

/// The UI and the host must follow the same import, even after a downgrade.
/// A missing revision can fall back to version ordering. An installed but
/// unreadable selection must never silently authorize a different package.
fn selected_package(home: &Path, id: &str) -> Result<Option<SelectedPackage>, String> {
    if !crate::component_extension::valid_id(id) { return Ok(None); }
    let Some(selection) = read_json_from_dir(&components_root(home).join("selected"), &format!("{id}.json"))
        else { return Ok(None); };
    let Some(hash) = selection["hash"].as_str().filter(|h| is_package_address(h))
        else { return Ok(None); };
    let imported_at = selection["importedAt"].as_u64().unwrap_or_default();
    let selected = |path| SelectedPackage {
        path, hash: hash.to_owned(), imported_at,
        last_user_import_at_ms: selection["lastUserImportAtMs"].as_u64()
            .filter(|time| *time != 0 && *time == imported_at),
    };
    let root = library_root(home).join(id);
    let path = root.join(hash);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_dir() => return Ok(Some(selected(path))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err("选中的组件目录不可用，请重新导入".into()),
    }
    // Older libraries used version names. Only pay for a content scan when
    // the explicit selection did not resolve to a hash-named directory.
    for (index, item) in fs::read_dir(root).map_err(|_| "无法读取组件库")?.enumerate() {
        if index == 128 { return Err("组件版本过多，无法确定当前版本".into()); }
        let item = item.map_err(|_| "无法读取组件库")?;
        if item.file_name().to_str().is_some_and(is_package_address)
            || !item.file_type().map_err(|_| "组件目录不可读")?.is_dir() { continue; }
        let path = item.path();
        if !path.join("component.json").is_file() { continue; }
        let files = crate::clawpkg::collect_clawpkg_directory_files(&path)?;
        if host_package_identity(&files).0 == hash {
            return Ok(Some(selected(path)));
        }
    }
    Ok(None)
}

fn scan_versions(home: &Path, warnings: &mut Vec<String>) -> Result<Vec<ComponentLibraryEntry>, String> {
    let root = library_root(home);
    let mut components = Vec::new();
    for component_dir in fs::read_dir(&root)
        .map_err(|error| format!("读取正式组件库失败 {}: {}", root.display(), error))?
        .flatten()
    {
        let component_path = component_dir.path();
        if !component_dir.file_type().is_ok_and(|kind| kind.is_dir()) { continue; }
        let Some(id) = component_path.file_name().and_then(|s| s.to_str()) else { continue; };
        match selected_package(home, id) {
            Ok(Some(selected)) => {
                match preview_entry(&selected.path) {
                    Ok(mut entry) if entry.id == id && entry.version_hash == selected.hash => {
                        entry.created_at_ms = entry.created_at_ms.max(selected.imported_at);
                        entry.last_user_import_at_ms = selected.last_user_import_at_ms;
                        components.push(entry);
                    }
                    Ok(_) => warnings.push(format!("{id} 组件清单与安装位置不符，请重新导入")),
                    Err(error) => warnings.push(format!("{id}：当前组件版本不可用，请重新导入：{error}")),
                }
                continue;
            }
            Err(error) => {
                warnings.push(format!("{id}：{error}"));
                continue;
            }
            Ok(None) => {}
        }
        let mut versions: Vec<ComponentLibraryEntry> = fs::read_dir(&component_path)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_dir() || !path.join("component.json").is_file() {
                    return None;
                }
                match preview_entry(&path) {
                    Ok(component) => Some(component),
                    Err(error) => {
                        eprintln!(
                            "[component-library] skip unreadable version {}: {}",
                            path.display(),
                            error
                        );
                        warnings.push(format!("{}：{}",path.display(),error));
                        None
                    }
                }
            })
            .collect();
        versions.sort_by(compare_component_versions);
        if let Some(latest) = versions.into_iter().next() {
            components.push(latest);
        }
    }
    sort_library(&mut components, |e| (&e.id, e.last_user_import_at_ms, e.created_at_ms, e.mtime_ms));
    Ok(components)
}

// The eight background slots follow the same order as the component center.
fn sort_library<T>(items: &mut [T], rank: impl Fn(&T) -> (&str, Option<u64>, u64, u64)) {
    items.sort_by(|left, right| {
        let (left_id, left_import, left_created, left_mtime) = rank(left);
        let (right_id, right_import, right_created, right_mtime) = rank(right);
        right_import.cmp(&left_import).then_with(|| {
            if left_import.is_some() {
                // Separate processes may finish in the same millisecond.
                return left_id.cmp(right_id);
            }
            right_created.cmp(&left_created)
                .then_with(|| right_mtime.cmp(&left_mtime))
                .then_with(|| left_id.cmp(right_id))
        })
    });
}

pub fn list(home: &Path) -> Result<ComponentLibrarySnapshot, String> {
    ensure_layout(home)?;
    let migration = migrate_legacy_once(home)?;
    let mut warnings=Vec::new();
    let components=scan_versions(home,&mut warnings)?;
    Ok(ComponentLibrarySnapshot {
        components,
        warnings,
        library_path: library_root(home).display().to_string(),
        migration,
    })
}

/// Targeted resolution for host events; do not re-decode every installed package.
/// Cache only parsed host metadata. Re-hash actual bytes on every request:
/// timestamps alone must never authorize modified executable/service declarations.
fn host_entry(path:&Path)->Result<ComponentLibraryEntry,String>{
    type Cache=Vec<(PathBuf,String,Option<SystemTime>,ComponentLibraryEntry)>;
    static CACHE:std::sync::OnceLock<std::sync::Mutex<Cache>>=std::sync::OnceLock::new();
    let hash=package_content_hash(path)?;
    let modified=fs::metadata(path).map_err(|_|"组件目录不可读")?.modified().ok();
    let cache=CACHE.get_or_init(Default::default);
    if let Some(entry)=cache.lock().map_err(|_|"组件缓存不可用")?.iter()
        .find(|(p,h,m,_)|p==path&&h==&hash&&m==&modified).map(|(_,_,_,v)|v.clone()){return Ok(entry);}
    let mut entry=entry_from_directory(path)?;
    // Host events never need base64 artwork or a second copy of the knowledge book.
    entry.scene_sprites.clear();entry.pc_application=None;
    if hash!=entry.version_hash {entry.valid=false;entry.validation_errors.push("组件内容已变化，请重新导入".into());}
    if entry.valid{
        let mut cache=cache.lock().map_err(|_|"组件缓存不可用")?;
        cache.retain(|(p,_,_,_)|p!=path);
        if cache.len()>=8{cache.remove(0);}
        cache.push((path.into(),hash,modified,entry.clone()));
    }
    Ok(entry)
}
struct HostVersion {
    path: PathBuf,
    version: String,
    address: Option<String>,
}

/// Prefer the last explicit import over the highest semantic version. All
/// callers, including Python, refresh events and host actions, use this path.
fn latest_host_version(home:&Path,id:&str)->Result<Option<HostVersion>,String>{
    if !crate::component_extension::valid_id(id){return Err("组件 ID 无效".into());}
    if let Some((configured_home,root))=BUNDLED_HOST_ROOT.get(){
        if home==configured_home {ensure_bundled_for_host(home,root)?;}
    }
    installed_version(home, id)
}

// Never initialize bundled content from inside LIBRARY_MUTATION.
fn installed_version(home: &Path, id: &str) -> Result<Option<HostVersion>, String> {
    let root=library_root(home).join(id);
    if !fs::symlink_metadata(&root).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()){return Ok(None);}
    if let Some(SelectedPackage { path, hash, .. }) = selected_package(home, id)? {
        let bytes = crate::clawpkg::read_clawpkg_source_file(&path.join("component.json"), crate::clawpkg::CLAWPKG_MAX_ENTRY_BYTES)?;
        let meta: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_|"组件清单无效")?;
        if meta["id"] != id { return Err("组件清单 ID 与安装位置不符".into()); }
        return Ok(Some(HostVersion { path, address: Some(hash), version:meta["version"].as_str().unwrap_or_default().into() }));
    }
    unselected_host_version(&root, id)
}

fn unselected_host_version(root: &Path, id: &str) -> Result<Option<HostVersion>, String> {
    let mut candidates = Vec::new();
    for (index, item) in fs::read_dir(root).map_err(|_|"无法读取组件库")?.enumerate() {
        if index == 128 { return Err("组件版本过多，无法确定当前版本".into()); }
        let item = item.map_err(|_|"无法读取组件库")?;
        if !item.file_type().map_err(|_|"组件目录不可读")?.is_dir() { continue; }
        let path = item.path();
        let name = item.file_name();
        let address = name.to_str().filter(|s| is_package_address(s));
        if address.is_none() && !path.join("component.json").exists() { continue; }
        let bytes = crate::clawpkg::read_clawpkg_source_file(&path.join("component.json"), crate::clawpkg::CLAWPKG_MAX_ENTRY_BYTES)?;
        let meta: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_|"组件清单无效")?;
        if meta["id"] != id { return Err("组件清单 ID 与安装位置不符".into()); }
        let version = meta["version"].as_str().unwrap_or_default();
        let stat = item.metadata().map_err(|_|"组件目录不可读")?;
        let rank = (release_version(version), metadata_created_at_ms(&stat),
                    metadata_timestamp_ms(stat.modified().ok()));
        candidates.push((rank, HostVersion { path, version: version.into(), address: address.map(str::to_owned) }));
    }
    candidates.sort_by(|(a,_),(b,_)| b.cmp(a));
    let mut candidates = candidates.into_iter();
    let Some((rank, mut best)) = candidates.next() else { return Ok(None); };
    for (_, mut other) in candidates.take_while(|(r,_)| *r == rank) {
        // Only legacy directories tied for first place need a content read to rank them.
        for candidate in [&mut best, &mut other] {
            if candidate.address.is_none() { candidate.address = Some(package_content_hash(&candidate.path)?); }
        }
        if other.address > best.address { best = other; }
    }
    Ok(Some(best))
}

/// Hints only. Resolve the installed application again before using its
/// declaration. The 16 KiB limit mirrors app_services::parse for small services
/// and rejects large book/calendar payloads before opening their files.
pub(crate) fn small_service_candidates(home: &Path, service: &str) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    struct Hint { service: String }

    migrate_legacy_once(home)?;
    let root = library_root(home);
    let mut candidates = Vec::new();
    for item in fs::read_dir(root).map_err(|_| "无法读取组件库")?.flatten() {
        if !item.file_type().is_ok_and(|kind| kind.is_dir()) { continue; }
        let Ok(id) = item.file_name().into_string() else { continue; };
        if !crate::component_extension::valid_id(&id) { continue; }
        // Select first. An older matching version cannot stand in for the
        // current package, even if the latter has no PC service.
        let (path, imported, user_import) = match selected_package(home, &id) {
            Ok(Some(s)) => (s.path, s.imported_at, s.last_user_import_at_ms),
            Ok(None) => match unselected_host_version(&item.path(), &id) {
                Ok(Some(v)) => (v.path, 0, None),
                _ => continue,
            },
            Err(_) => continue,
        };
        let pc = path.join("pc");
        if !fs::symlink_metadata(&pc).is_ok_and(|m| m.is_dir()) { continue; }
        let Ok(bytes) = crate::clawpkg::read_clawpkg_source_file(&pc.join("application.json"), 16 * 1024)
            else { continue; };
        if !serde_json::from_slice::<Hint>(&bytes).is_ok_and(|hint| hint.service == service) { continue; }
        let Ok(stat) = fs::symlink_metadata(path) else { continue; };
        if !stat.is_dir() { continue; }
        candidates.push((id, user_import, metadata_created_at_ms(&stat).max(imported),
                         metadata_timestamp_ms(stat.modified().ok())));
    }
    sort_library(&mut candidates, |(id, user, created, modified)| (id, *user, *created, *modified));
    Ok(candidates.into_iter().map(|(id, ..)| id).collect())
}

fn checked_host_entry(id: &str, version: HostVersion) -> Result<ComponentLibraryEntry, String> {
    let entry = host_entry(&version.path)?;
    if entry.id != id || entry.version != version.version || version.address.is_some_and(|h| entry.version_hash != h) {
        return Err("组件内容已变化，请重新导入".into());
    }
    Ok(entry)
}

pub(crate) fn latest(home:&Path,id:&str)->Result<Option<ComponentLibraryEntry>,String>{
    latest_host_version(home, id)?.map(|v| checked_host_entry(id, v)).transpose()
}

pub(crate) type HostApplication = (String, std::sync::Arc<crate::app_services::Declaration>, serde_json::Value);

// Compute the legacy package address and a boundary-aware cache key from
// exactly the same bounded file set for both resolution and execution.
fn host_package_identity(files: &HashMap<String, Vec<u8>>) -> (String, [u8; 32]) {
    let mut entries: Vec<_> = files.iter().collect();
    entries.sort_unstable_by_key(|(name, _)| *name);
    let mut content = Sha256::new();
    let mut shape = Sha256::new();
    for (name, bytes) in entries {
        content.update(name.as_bytes());
        content.update([0]);
        content.update(bytes);
        content.update([0]);
        // Bind the legacy delimited stream to exact file boundaries for cache reuse.
        shape.update((name.len() as u64).to_le_bytes());
        shape.update((bytes.len() as u64).to_le_bytes());
    }
    let digest = content.finalize();
    let hash = format!("{digest:x}")[..16].to_owned();
    shape.update(digest);
    let key: [u8; 32] = shape.finalize().into();
    (hash, key)
}

pub(crate) fn latest_application(home: &Path, id: &str) -> Result<HostApplication, String> {
    let version = latest_host_version(home, id)?.ok_or("电脑未安装此组件，请在组件中心恢复或导入同一组件")?;
    let changed = "组件内容已变化，请重新导入";
    // Empty assets/ is valid, and its presence is part of directory validation
    // even though empty directories are absent from the publication digest.
    for path in [version.path.parent().unwrap().to_owned(), version.path.clone(), version.path.join("assets")] {
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) { return Err(changed.into()); }
    }
    let files = crate::clawpkg::collect_clawpkg_directory_files(&version.path)?;
    let (hash, key) = host_package_identity(&files);
    if version.address.is_some_and(|address| address != hash) { return Err(changed.into()); }
    let manifest: serde_json::Value = serde_json::from_slice(files.get("component.json").ok_or(changed)?)
        .map_err(|_| changed)?;
    if manifest["id"] != id || manifest["version"] != version.version { return Err(changed.into()); }
    type Cache = Vec<([u8; 32], HostApplication)>;
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Cache>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((_, app)) = cache.lock().map_err(|_|"组件声明缓存不可用")?.iter().find(|(k,_)| *k == key) {
        return Ok(app.clone());
    }

    // The directory validator takes a path. On a cold miss give it a private
    // copy of the bounded bytes we hashed, including a possibly empty assets/.
    // Parsing a later live read here could cache a different declaration.
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)] {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let copy = builder.tempdir().map_err(|e| e.to_string())?;
    fs::create_dir(copy.path().join("assets")).map_err(|e| e.to_string())?;
    for (name, bytes) in &files {
        let path = copy.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        fs::OpenOptions::new().write(true).create_new(true).open(path)
            .and_then(|mut f| f.write_all(bytes)).map_err(|e| e.to_string())?;
    }
    let validation = crate::clawpkg::validate_clawpkg_at_path(copy.path())?;
    if !validation.ok { return Err("组件校验未通过".into()); }
    let runtime: serde_json::Value = serde_json::from_slice(files.get("runtime/widget.json").ok_or("组件没有应用界面")?)
        .map_err(|_|"组件没有应用界面")?;
    if runtime["surface"]["engine"] != "p4-app-surface-v1" { return Err("组件没有应用界面".into()); }
    let declaration = crate::app_services::parse(files.get("pc/application.json").ok_or("组件没有 PC 应用服务")?, &runtime)?;
    let app = (hash, std::sync::Arc::new(declaration), runtime);
    let mut cache = cache.lock().map_err(|_|"组件声明缓存不可用")?;
    if cache.len() >= 8 { cache.remove(0); }
    cache.push((key, app.clone()));
    Ok(app)
}

/// No lazy import/publication while the policy mutex is held. try_lock avoids
/// library->policy / policy->library deadlock; all managed mutations share it.
pub(crate) fn with_autostart_component<T>(home:&Path,id:&str,work:impl FnOnce(&Path)->Result<T,crate::program_autostart::CheckFailure>)->Result<T,crate::program_autostart::CheckFailure>{
    use crate::program_autostart::CheckFailure as F;
    let _guard=LIBRARY_MUTATION.try_lock().map_err(|_|F::Unavailable)?;
    if !crate::component_extension::valid_id(id){return Err(F::Unavailable);}
    let root=library_root(home).join(id);
    match fs::symlink_metadata(&root){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Err(F::ComponentDeleted),
        Ok(m) if m.is_dir()&&!m.file_type().is_symlink()=>{},
        _=>return Err(F::Unavailable),
    }
    let mut versions=Vec::new();let mut count=0;
    for entry in fs::read_dir(&root).map_err(|_|F::Unavailable)?{
        count+=1;if count>32{return Err(F::Unavailable);}
        let entry=entry.map_err(|_|F::Unavailable)?;
        if !entry.file_type().map_err(|_|F::Unavailable)?.is_dir(){return Err(F::Unavailable);}
        let value=host_entry(&entry.path()).map_err(|_|F::Unavailable)?;
        if value.id!=id{return Err(F::Unavailable);}versions.push(value);
    }
    versions.sort_by(compare_component_versions);
    let current=versions.first().ok_or(F::ComponentDeleted)?;
    if !current.valid{return Err(F::ContentChanged);}
    work(Path::new(&current.path))
}
pub fn inspect(path: &Path) -> Result<ComponentLibraryEntry, String> {
    if path.is_dir() {
        return entry_from_directory(path);
    }
    let temporary = tempfile::tempdir().map_err(|error| error.to_string())?;
    let extracted = temporary.path().join("package");
    extract_zip_safe(path, &extracted)?;
    let mut entry = entry_from_directory(&extracted)?;
    entry.path = path.display().to_string();
    Ok(entry)
}

/// Read only the validated module from the selected content-addressed library entry.
fn read_wasm_preview_resource(home: &Path, id: &str, version: &str, sha256: &str, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    use sha2::{Digest, Sha256};
    if id.is_empty() || id.len() > 47
        || !id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte))
        || version.len() != 16 || !version.bytes().all(|byte| byte.is_ascii_hexdigit())
        || sha256.len() != 64 || !sha256.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("WASM 组件来源无效".into());
    }
    let root = library_root(home).canonicalize().map_err(|_| "组件库不可用")?;
    let module = root.join(id).join(version).join(name);
    if module.canonicalize().ok().as_ref() != Some(&module) {
        return Err("WASM 模块已移除或组件来源已变化".into());
    }
    let bytes = crate::clawpkg::read_clawpkg_source_file(&module, limit as u64)?;
    if format!("{:x}", Sha256::digest(&bytes)) != sha256 {
        return Err("WASM 资源校验失败，请重新导入组件".into());
    }
    Ok(bytes)
}

pub fn wasm_preview_module(home: &Path, id: &str, version: &str, sha256: &str) -> Result<Vec<u8>, String> {
    let bytes = read_wasm_preview_resource(home, id, version, sha256, "runtime/app.wasm", crate::clawpkg::HACHI_MAX_MODULE_BYTES)?;
    if crate::clawpkg::wasm_profile(&bytes).is_none() {
        return Err("WASM 模块校验失败，请重新导入组件".into());
    }
    Ok(bytes)
}

pub fn wasm_preview_audio(home: &Path, id: &str, version: &str, sha256: &str) -> Result<Vec<u8>, String> {
    let bytes = read_wasm_preview_resource(home, id, version, sha256, crate::wasm_audio::ASSET, crate::wasm_audio::MAX_BYTES)?;
    crate::wasm_audio::validate(&bytes)?;
    Ok(bytes)
}

pub fn delete(
    home: &Path,
    input: DeleteLibraryComponentInput,
) -> Result<DeleteLibraryComponentResult, String> {
    let _guard=LIBRARY_MUTATION.lock().map_err(|_|"组件库繁忙")?;
    ensure_layout(home)?;
    let root = library_root(home)
        .canonicalize()
        .map_err(|error| format!("无法解析正式组件库: {}", error))?;
    let target = PathBuf::from(&input.path);
    if !target.is_absolute() {
        return Err("正式组件路径必须是绝对路径".to_string());
    }
    let target = target
        .canonicalize()
        .map_err(|error| format!("无法解析正式组件路径: {}", error))?;
    if !target.is_dir() || !target.join("component.json").is_file() {
        return Err("只能删除正式组件库中的单个已发布组件".to_string());
    }
    let component_root = target
        .parent()
        .ok_or_else(|| "正式组件路径层级无效".to_string())?;
    if component_root.parent() != Some(root.as_path()) || component_root == root {
        return Err("拒绝删除正式组件库之外的路径".to_string());
    }
    let component_id = component_root
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| "正式组件 ID 无效".to_string())?
        .to_string();
    let recovery_id=uuid::Uuid::new_v4().to_string();
    crate::program_autostart::native::component_changed(&component_id,true);
    let backup=trash_root(home).join(&recovery_id);
    fs::create_dir_all(&backup).map_err(|e|e.to_string())?;
    let record=RemovedComponent{recovery_id:recovery_id.clone(),component_id:component_id.clone(),name:read_json_from_dir(&target,"component.json").and_then(|m|m["name"].as_str().map(str::to_owned)).unwrap_or_else(||component_id.clone()),deleted_at_ms:now_ms()};
    fs::write(backup.join("record.json"),serde_json::to_vec(&record).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    crate::component_composition::library_mutation(&component_id,||fs::rename(component_root,backup.join(&component_id)).map_err(|e|format!("移入回收站失败，原组件保留：{e}")))?;
    Ok(DeleteLibraryComponentResult {
        ok: true,
        deleted_component_id: component_id,
        deleted_path: component_root.display().to_string(),
        recovery_id,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_host_can_resolve_radio_without_opening_component_center(){
        let home=tempfile::tempdir().unwrap();
        let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs");
        assert!(latest(home.path(),"city-radio").unwrap().is_none());
        ensure_bundled_for_host(home.path(),&root).unwrap();
        let entry=latest(home.path(),"city-radio").unwrap().unwrap();
        assert!(entry.valid && entry.pc_extension.is_some());
        ensure_bundled_for_host(home.path(),&root).unwrap();
        assert_eq!(latest(home.path(),"city-radio").unwrap().unwrap().version_hash,entry.version_hash);
    }

    #[test]
    fn missing_bundled_host_root_is_not_reported_as_component_validation_failure(){
        let home=tempfile::tempdir().unwrap();
        let error=ensure_bundled_for_host(home.path(),&home.path().join("missing")).unwrap_err();
        assert!(error.contains("内置组件资源缺失"));
        assert!(!library_root(home.path()).exists());
    }

    #[test]
    fn background_service_selects_before_matching_and_preserves_import_order() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let root = library_root(home);
        let receipts = components_root(home).join("selected");
        fs::create_dir_all(&receipts).unwrap();
        let install = |id: &str, hash: &str, version: &str, service: &str| {
            let path = root.join(id).join(hash);
            fs::create_dir_all(path.join("pc")).unwrap();
            atomic_write_json(&path.join("component.json"), &serde_json::json!({"id":id, "version":version})).unwrap();
            atomic_write_json(&path.join("pc/application.json"), &serde_json::json!({"service":service})).unwrap();
        };
        let select = |id: &str, hash: &str, at: u64| {
            atomic_write_json(&receipts.join(format!("{id}.json")), &serde_json::json!({
                "hash":hash, "importedAt":at, "lastUserImportAtMs":at
            })).unwrap();
        };
        let low = "1111111111111111";
        let high = "2222222222222222";
        install("first", low, "1.0.0", "weather");
        install("first", high, "2.0.0", "other");
        install("second", low, "1.0.0", "weather");
        install("third", low, "1.0.0", "weather");
        select("second", low, 10);
        let scan = || small_service_candidates(home, "weather").unwrap();
        assert_eq!(scan(), ["second", "third"]);
        select("first", low, 20);
        assert_eq!(scan(), ["first", "second", "third"]);
        assert!(latest_application(home, "first").is_err(), "hints are not validated packages");
        select("first", high, 30);
        assert_eq!(scan(), ["second", "third"]);
        select("first", "3333333333333333", 40);
        assert_eq!(scan(), ["second", "third"], "missing selection follows newest version");
    }

    #[test]
    fn background_service_bounds_hints_and_rejects_links() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let path = library_root(home).join("example/1234567890abcdef");
        let pc = path.join("pc");
        fs::create_dir_all(&pc).unwrap();
        fs::write(path.join("component.json"), br#"{"id":"example","version":"1.0.0"}"#).unwrap();
        let app = pc.join("application.json");
        let scan = || small_service_candidates(home, "news").unwrap();
        let mut bytes = br#"{"service":"news"}"#.to_vec();
        bytes.resize(16 * 1024, b' ');
        fs::write(&app, &bytes).unwrap();
        assert_eq!(scan(), ["example"]);
        bytes.push(b' ');
        fs::write(&app, &bytes).unwrap();
        assert!(scan().is_empty());
        #[cfg(unix)] {
            use std::os::unix::fs::symlink;
            let external = home.join("external");
            fs::create_dir(&external).unwrap();
            fs::write(external.join("application.json"), br#"{"service":"news"}"#).unwrap();
            fs::remove_file(&app).unwrap();
            symlink(external.join("application.json"), &app).unwrap();
            assert!(scan().is_empty());
            fs::remove_file(app).unwrap();
            fs::remove_dir(&pc).unwrap();
            symlink(&external, pc).unwrap();
            assert!(scan().is_empty());
        }
    }

    #[test]
    fn ui_preview_cache_revalidates_changed_files() {
        let home=tempfile::tempdir().unwrap();
        let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../optional-clawpkgs/hachimi-weather");
        let published=publish_source(home.path(),&source).unwrap();
        let path=PathBuf::from(&published.path);
        assert!(preview_entry(&path).unwrap().valid);
        assert!(preview_entry(&path).unwrap().valid);
        let file=path.join("pc/application.json");
        let original=fs::read(&file).unwrap();let mut changed=original.clone();changed.push(b' ');
        fs::write(&file,changed).unwrap();
        assert!(!preview_entry(&path).unwrap().valid);
        fs::write(&file,original).unwrap();
        assert!(preview_entry(&path).unwrap().valid);
    }

    #[test]
    fn host_cache_reuses_art_free_metadata_but_never_hides_content_changes(){
        let home=tempfile::tempdir().unwrap();
        let source=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../optional-clawpkgs/hachimi-weather");
        let published=publish_source(home.path(),&source).unwrap();
        let first=latest(home.path(),"hachimi-weather").unwrap().unwrap();
        assert!(first.valid);assert!(first.scene_sprites.is_empty());assert!(first.pc_application.is_none());
        assert_eq!(latest(home.path(),"hachimi-weather").unwrap().unwrap().version_hash,first.version_hash);
        let file=PathBuf::from(&published.path).join("pc/application.json");
        let original=fs::read(&file).unwrap();let mut edited=original.clone();edited.push(b' ');
        fs::write(&file,&edited).unwrap();
        assert!(!latest(home.path(),"hachimi-weather").unwrap().unwrap().valid);
        fs::write(&file,original).unwrap();
        assert!(latest(home.path(),"hachimi-weather").unwrap().unwrap().valid);
    }

    #[test]
    fn application_resolution_checks_live_bytes_and_library_lifecycle() {
        let home = tempfile::tempdir().unwrap();
        let id = "hachimi-weather";
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../optional-clawpkgs").join(id);
        let published = publish_source(home.path(), &source).unwrap();
        let resolve = || latest_application(home.path(), id);
        let (hash, declaration, _) = resolve().unwrap();
        assert_eq!(hash, published.version_hash);
        assert!(std::sync::Arc::ptr_eq(&declaration, &resolve().unwrap().1));

        let path = Path::new(&published.path);
        for name in ["pc/application.json", "runtime/widget.json", "LICENSE.txt"] {
            let file = path.join(name);
            let modified = fs::metadata(&file).unwrap().modified().unwrap();
            let original = fs::read(&file).unwrap();
            let mut altered = original.clone();
            altered[0] ^= 1;
            fs::write(&file, altered).unwrap();
            fs::OpenOptions::new().write(true).open(&file).unwrap().set_modified(modified).unwrap();
            assert!(resolve().is_err(), "accepted changed {name}");
            fs::write(&file, original).unwrap();
        }
        let revised = tempfile::tempdir().unwrap();
        copy_dir_recursive_safe(&source, revised.path()).unwrap();
        let meta = revised.path().join("component.json");
        let mut manifest = read_json_from_dir(revised.path(), "component.json").unwrap();
        manifest["version"] = "99.0.0".into();
        fs::write(meta, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let newer = publish_source(home.path(), revised.path()).unwrap();
        assert_eq!(resolve().unwrap().0, newer.version_hash);
        // Explicitly reimporting the previous package must select that same
        // revision for library, host status, and desktop actions.
        publish_source(home.path(), &source).unwrap();
        assert_eq!(list(home.path()).unwrap().components[0].version_hash, published.version_hash);
        assert_eq!(latest(home.path(), id).unwrap().unwrap().version_hash, published.version_hash);
        assert_eq!(resolve().unwrap().0, published.version_hash);
        publish_source(home.path(), revised.path()).unwrap();
        assert_eq!(resolve().unwrap().0, newer.version_hash);
        // No fallback to the old declaration when the newest package fails verification.
        fs::write(Path::new(&newer.path).join("extra.txt"), "changed").unwrap();
        assert!(resolve().is_err());
        fs::remove_file(Path::new(&newer.path).join("extra.txt")).unwrap();
        let deleted = delete(home.path(), DeleteLibraryComponentInput { path: newer.path }).unwrap();
        assert!(resolve().is_err());
        restore(home.path(), &deleted.recovery_id).unwrap();
        assert_eq!(resolve().unwrap().0, newer.version_hash);
    }

    #[test]
    fn selected_downgrade_supports_legacy_folders_and_stale_records() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let id = "hachimi-weather";
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../optional-clawpkgs").join(id);
        let draft = tempfile::tempdir().unwrap();
        copy_dir_recursive_safe(&source, draft.path()).unwrap();
        let mut manifest = read_json_from_dir(draft.path(), "component.json").unwrap();
        manifest["version"] = "99.0.0".into();
        fs::write(draft.path().join("component.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        let high = publish_source(home, draft.path()).unwrap();
        let low = publish_source(home, &source).unwrap();
        let check = |expected: &str| {
            let listed = scan_latest_versions(home).unwrap();
            assert_eq!(listed.len(), 1);
            assert!(listed[0].valid);
            assert_eq!(listed[0].version_hash, expected);
            let entry = latest(home, id).unwrap().unwrap();
            assert!(entry.valid);
            assert_eq!(entry.version_hash, expected);
            assert_eq!(latest_application(home, id).unwrap().0, expected);
        };
        check(&low.version_hash);

        // An installed but corrupted selection never runs the other installed version.
        let damaged = Path::new(&low.path).join("extra.txt");
        fs::write(&damaged, "changed").unwrap();
        assert!(latest_application(home, id).is_err());
        assert!(!latest(home, id).unwrap().unwrap().valid);
        assert!(!scan_latest_versions(home).unwrap()[0].valid);
        fs::remove_file(damaged).unwrap();
        check(&low.version_hash);

        // A legacy directory can only be selected by matching the actual package bytes.
        let legacy = library_root(home).join(id).join("legacy-install");
        fs::rename(&low.path, &legacy).unwrap();
        check(&low.version_hash);
        let selection = components_root(home).join("selected").join(format!("{id}.json"));
        atomic_write_json(&selection, &serde_json::json!({"hash":"0123456789abcdef","importedAt":1})).unwrap();
        check(&high.version_hash);
        fs::remove_file(selection).unwrap();
        check(&high.version_hash);
    }

    #[test]
    fn host_requires_full_package_validation_on_a_declaration_cache_miss() {
        let home = tempfile::tempdir().unwrap();
        let draft = tempfile::tempdir().unwrap();
        let id = "hachimi-weather";
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../optional-clawpkgs").join(id);
        copy_dir_recursive_safe(&source, draft.path()).unwrap();
        fs::remove_file(draft.path().join("buttons.json")).unwrap();
        let hash = package_content_hash(draft.path()).unwrap();
        copy_dir_recursive_safe(draft.path(), &library_root(home.path()).join(id).join(hash)).unwrap();
        assert!(latest_application(home.path(), id).is_err());
    }

    #[test]
    #[ignore = "Local cache-hit timing with one and sixteen installed revisions"]
    fn measure_application_resolution() {
        for (catalog, id) in [("optional-clawpkgs", "hachimi-weather"), ("builtin-clawpkgs", "hachimi-learn")] {
            let home = tempfile::tempdir().unwrap();
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(catalog).join(id);
            let first = publish_source(home.path(), &source).unwrap();
            let files = crate::clawpkg::collect_clawpkg_directory_files(&source).unwrap();
            let package_bytes: usize = files.values().map(Vec::len).sum();
            let mut manifest_bytes = files["component.json"].len();
            let root = Path::new(&first.path).parent().unwrap();
            for count in 1..=16 {
                if count > 1 {
                    let stage = tempfile::tempdir_in(root).unwrap();
                    copy_dir_recursive_safe(&source, stage.path()).unwrap();
                    let mut meta = read_json_from_dir(stage.path(), "component.json").unwrap();
                    meta["version"] = format!("0.0.{count}").into();
                    let bytes = serde_json::to_vec(&meta).unwrap();
                    manifest_bytes += bytes.len();
                    fs::write(stage.path().join("component.json"), bytes).unwrap();
                    let hash = package_content_hash(stage.path()).unwrap();
                    fs::rename(stage.path(), root.join(hash)).unwrap();
                }
                if count == 1 || count == 16 {
                    let resolve = || latest_application(home.path(), id).unwrap();
                    assert_eq!(resolve().0, first.version_hash);
                    // Measure the former cache-hit path on the same files and OS cache.
                    let previous = || {
                        let mut entries: Vec<_> = fs::read_dir(root).unwrap()
                            .map(|e| host_entry(&e.unwrap().path()).unwrap()).collect();
                        entries.sort_by(compare_component_versions);
                        package_content_hash(Path::new(&entries[0].path)).unwrap()
                    };
                    assert_eq!(previous(), first.version_hash);
                    let median = |call: &dyn Fn() -> String| {
                        let mut samples = Vec::new();
                        for _ in 0..9 {
                            let start = std::time::Instant::now();
                            assert_eq!(call(), first.version_hash);
                            samples.push(start.elapsed());
                        }
                        samples.sort();
                        samples[4]
                    };
                    println!("{id} versions={count} selected_bytes={package_bytes} manifest_bytes={manifest_bytes} previous={:?} current={:?}",
                        median(&previous), median(&|| resolve().0));
                }
            }
        }
    }

    #[test]
    fn bundled_catalog_is_complete_idempotent_and_keeps_user_revisions() {
        let home=tempfile::tempdir().unwrap();
        let root=PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs");
        let config:serde_json::Value=serde_json::from_slice(
            &fs::read(root.join("../../firmware/factory-config.json")).unwrap()
        ).unwrap();
        let ids=config["components"]["ids"].as_array().unwrap();
        let firmware_only = config["components"]["firmwareOnlyIds"].as_array().unwrap();
        assert!(firmware_only.iter().all(|id| ids.contains(id)));
        let desktop_ids: Vec<_> = ids.iter().filter(|id| !firmware_only.contains(id)).collect();
        assert!(!desktop_ids.is_empty());
        let expected:HashMap<String,String>=desktop_ids.iter().map(|id| {
            let id=id.as_str().unwrap();
            let source=root.join(id);
            assert_eq!(read_json_from_dir(&source,"component.json").unwrap()["id"],id);
            (id.to_owned(),package_content_hash(&source).unwrap())
        }).collect();
        assert_eq!(expected.len(),desktop_ids.len(),"desktop package IDs must be unique");
        ensure_bundled(home.path(),&root).unwrap();
        let first=scan_latest_versions(home.path()).unwrap();
        assert_eq!(first.len(),expected.len());
        assert!(first.iter().all(|c|c.valid),"{:?}",first.iter().filter(|c|!c.valid).map(|c|(&c.id,&c.validation_errors)).collect::<Vec<_>>());
        assert!(first.iter().all(|c|c.is_bundled_copy));
        for id in ["hachimi-notes","cloud-hop","book-pocket","city-radio","decision-capsule","answer-book","qiaoqiao-typing-cat","yuzu-onsen","xiangqi","wasm-2046","wasm-piano"] {
            assert!(first.iter().any(|c|c.id==id&&c.valid));
        }
        assert!(!first.iter().any(|c|matches!(c.id.as_str(),"drink-reminder"|"token-usage"|"hope-train"|"music-player"|"hachimi-agent"|"hachimi-desk"|"hachimi-home"|"hachimi-weather"|"daily-almanac"|"hachimi-garden"|"hachimi-break")));
        let learn=first.iter().find(|c|c.id=="hachimi-learn").unwrap();
        assert_eq!(learn.name,"每日新知");assert!(learn.pc_application.is_some());
        assert_eq!(first.iter().find(|c|c.id=="two-key-pong").unwrap().author,"弹珠汽水");
        let before:HashMap<_,_>=first.iter().map(|c|(c.id.clone(),c.version_hash.clone())).collect();
        assert_eq!(before,expected,"published IDs and bytes must match the factory sources");
        ensure_bundled(home.path(),&root).unwrap();
        let after:HashMap<_,_>=scan_latest_versions(home.path()).unwrap().iter().map(|c|(c.id.clone(),c.version_hash.clone())).collect();
        assert_eq!(before,after);
        // A real same-ID user revision must survive reseeding unchanged and stay selected.
        let user_source=tempfile::tempdir().unwrap();
        copy_dir_recursive_safe(&root.join("city-radio"),user_source.path()).unwrap();
        let manifest_path=user_source.path().join("component.json");
        let mut manifest:serde_json::Value=serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
        manifest["version"]=serde_json::json!("999.0.0");
        fs::write(&manifest_path,serde_json::to_vec(&manifest).unwrap()).unwrap();
        let user_hash=package_content_hash(user_source.path()).unwrap();
        let user=publish_source(home.path(),user_source.path()).unwrap();
        assert!(user.valid&&!user.is_bundled_copy);
        assert_eq!(user.version_hash,user_hash);
        for _ in 0..2 {
            ensure_bundled(home.path(),&root).unwrap();
            assert_eq!(package_content_hash(Path::new(&user.path)).unwrap(),user_hash);
            let selected=scan_latest_versions(home.path()).unwrap();
            assert_eq!(selected.len(),expected.len());
            let selected=selected.iter().find(|c|c.id=="city-radio").unwrap();
            assert_eq!(selected.version,"999.0.0");
            assert_eq!(selected.version_hash,user_hash);
            assert!(!selected.is_bundled_copy);
            for (id,hash) in &expected {
                assert_eq!(&package_content_hash(&library_root(home.path()).join(id).join(hash)).unwrap(),hash);
            }
        }
        // Importing resources must not create host recordings, todos or API settings.
        assert!(!home.path().join(".claw-pet/component-apps").exists());
    }

    #[test]
    fn explicit_import_of_bundled_bytes_keeps_its_receipt_across_library_refresh() {
        assert_eq!(next_user_import_at_ms(5, 4), 5);
        assert_eq!(next_user_import_at_ms(5, 5), 6);
        assert_eq!(next_user_import_at_ms(5, 6), 7);
        let home = tempfile::tempdir().unwrap();
        let seed = tempfile::tempdir().unwrap();
        let authored = tempfile::tempdir().unwrap();
        let shipped = seed.path().join("ordering-bundled-example");
        write_package(&shipped, "ordering-bundled-example");
        write_package(authored.path(), "ordering-authored-example");
        ensure_bundled(home.path(), seed.path()).unwrap();
        let seeded = list(home.path()).unwrap().components.remove(0);
        assert!(seeded.is_bundled_copy);
        assert!(seeded.last_user_import_at_ms.is_none());
        let user_work = publish_source(home.path(), authored.path()).unwrap();
        assert!(user_work.last_user_import_at_ms.is_some());

        // Set the first action to an earlier known time without sleeping or
        // depending on the host's directory timestamp precision.
        let prior_receipt = components_root(home.path()).join("selected/ordering-authored-example.json");
        let mut previous: serde_json::Value = serde_json::from_slice(&fs::read(&prior_receipt).unwrap()).unwrap();
        previous["importedAt"] = 1.into();
        previous["lastUserImportAtMs"] = 1.into();
        atomic_write_json(&prior_receipt, &previous).unwrap();

        let download = publish_source(home.path(), &shipped).unwrap();
        let imported_at = download.last_user_import_at_ms.unwrap();
        assert!(imported_at > 1);
        assert_eq!(download.version_hash, seeded.version_hash);
        assert_eq!(download.path, seeded.path);
        assert!(download.is_bundled_copy);
        ensure_bundled(home.path(), seed.path()).unwrap();

        for entries in [list(home.path()).unwrap().components, list(home.path()).unwrap().components] {
            assert_eq!(entries.len(), 2);
            assert_eq!(entries[0].id, download.id);
            assert_eq!(entries[0].last_user_import_at_ms, Some(imported_at));
            assert_eq!(entries[1].id, user_work.id);
            assert_eq!(entries[1].last_user_import_at_ms, Some(1));
        }
    }

    #[test]
    fn generic_media_package_keeps_extension_and_surface_after_library_scan() {
        let home = tempfile::tempdir().unwrap();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../tests/fixtures/media-sample");
        publish_source(home.path(), &source).unwrap();
        let entries = scan_latest_versions(home.path()).unwrap();
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.id, "media-sample");
        assert!(entry.valid, "{:?}", entry.validation_errors);
        assert!(!entry.is_bundled_copy);
        assert!(entry.pc_extension.is_some());
        assert!(entry.media_surface.is_some());
        assert_eq!(entry.media_source.as_deref(), Some("pc.media-sample"));
    }

    fn write_package(path: &Path, id: &str) {
        fs::create_dir_all(path.join("runtime")).unwrap();
        fs::create_dir_all(path.join("assets")).unwrap();
        fs::write(
            path.join("component.json"),
            format!(
                r#"{{"id":"{}","name":"Timer","version":"1.0.0","kind":"tool","description":"test"}}"#,
                id
            ),
        )
        .unwrap();
        fs::write(
            path.join("negative-screen.json"),
            br#"{"dashboard":{"title":"Timer"}}"#,
        )
        .unwrap();
        fs::write(path.join("buttons.json"), b"[]").unwrap();
        fs::write(path.join("runtime/widget.json"), br#"{"schema_version":1}"#).unwrap();
        fs::write(path.join("share.json"), br#"{"title":"Timer"}"#).unwrap();
        fs::write(path.join("assets/.keep"), b"").unwrap();
    }

    fn archive_fixture(source: &Path, archive: &Path) {
        let mut paths = Vec::new();
        collect_package_files(source, source, &mut paths).unwrap();
        paths.sort();
        let mut zip = zip::ZipWriter::new(fs::File::create(archive).unwrap());
        for path in paths {
            let name = path.strip_prefix(source).unwrap().to_string_lossy().replace('\\', "/");
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&fs::read(path).unwrap()).unwrap();
        }
        zip.finish().unwrap();
    }

    fn source_fingerprint(path: &Path) -> String {
        if path.is_dir() { return package_content_hash(path).unwrap(); }
        let mut hash = Sha256::new(); hash.update(fs::read(path).unwrap());
        hash.finalize().iter().map(|b| format!("{:02x}", b)).collect()
    }

    #[test]
    fn files_only_archive_import_preserves_empty_assets_and_content_hash() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../skills/petui/examples/local-notebook");
        copy_dir_recursive_safe(&example, &source).unwrap();
        fs::remove_file(source.join("assets/.keep")).unwrap();
        let archive = temp.path().join("notebook.hachiapp");
        archive_fixture(&source, &archive);

        let entry = import_hachiapp(temp.path(), &archive).unwrap();
        assert_eq!(entry.version_hash, package_content_hash(&source).unwrap());
        let assets = Path::new(&entry.path).join("assets");
        assert_eq!(fs::read_dir(assets).unwrap().count(), 0);
    }

    #[test]
    fn files_only_archive_import_rejects_missing_referenced_image() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../builtin-clawpkgs/cloud-hop");
        copy_dir_recursive_safe(&example, &source).unwrap();
        fs::remove_dir_all(source.join("assets")).unwrap();
        let archive = temp.path().join("cloud-hop.hachiapp");
        archive_fixture(&source, &archive);

        let error = import_hachiapp(temp.path(), &archive).unwrap_err();
        assert!(error.contains("通用应用图片缺失"), "{error}");
        assert!(latest(temp.path(), "cloud-hop").unwrap().is_none());
    }

    fn directory_members(path: &Path) -> Vec<PathBuf> {
        let mut items = if path.exists() { fs::read_dir(path).unwrap().map(|e| e.unwrap().path()).collect() } else { Vec::new() };
        items.sort(); items
    }

    fn assert_interleaved_publication(archive: bool, drift_id: bool, preserve_old: bool) {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let original = temp.path().join("original");
        let replacement = temp.path().join("replacement");
        let kind = if archive { "archive" } else { "directory" };
        let id = format!("guard-{kind}-{}", if preserve_old { "existing" } else { "empty" });
        let replacement_id = if drift_id { format!("other-{kind}") } else { id.clone() };
        write_package(&original, &id);
        let old = preserve_old.then(|| publish_source(&home, &original).unwrap());
        let old_hash = old.as_ref().map(|e| package_content_hash(Path::new(&e.path)).unwrap());
        let old_members = directory_members(&library_root(&home).join(&id));
        write_package(&replacement, &replacement_id);
        let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(replacement.join("component.json")).unwrap()).unwrap();
        manifest["version"] = "2.0.0".into();
        fs::write(replacement.join("component.json"), serde_json::to_vec(&manifest).unwrap()).unwrap();
        fs::write(replacement.join("share.json"), br#"{"title":"Updated content"}"#).unwrap();
        let (source, next) = if archive {
            let source = temp.path().join("input.clawpkg");
            let next = temp.path().join("next.clawpkg");
            archive_fixture(&original, &source); archive_fixture(&replacement, &next);
            (source, next)
        } else { (original.clone(), replacement) };
        let original_hash = source_fingerprint(&source);
        let replacement_hash = source_fingerprint(&next);
        let saved = temp.path().join("source-before-replacement");
        let calls = std::cell::Cell::new(0);
        let result = publish_source_with_stager(&home, &source, |source, destination| {
            calls.set(calls.get() + 1);
            // This runs after real source validation and before real staging.
            fs::rename(source, &saved).map_err(|e| e.to_string())?;
            fs::rename(&next, source).map_err(|e| e.to_string())?;
            stage_source_package(source, destination)
        });
        assert_eq!(calls.get(), 1);
        assert_eq!(source_fingerprint(&source), replacement_hash, "current source must remain untouched");
        assert_eq!(source_fingerprint(&saved), original_hash, "replaced source must remain recoverable");
        if let Some(old) = old.as_ref() {
            assert_eq!(package_content_hash(Path::new(&old.path)).unwrap(), old_hash.unwrap(), "old publication must remain byte-identical");
        }
        assert!(directory_members(&staging_root(&home)).is_empty(), "only owned staging is cleaned");
        if drift_id {
            assert!(result.unwrap_err().contains("组件来源在导入期间发生变化"));
            assert_eq!(directory_members(&library_root(&home).join(&id)), old_members, "no new namespace/version may publish");
            assert!(!library_root(&home).join(&replacement_id).exists());
            if !preserve_old { assert!(directory_members(&library_root(&home)).is_empty()); }
        } else {
            let published = result.unwrap();
            assert_eq!(published.id, id);
            assert_eq!(published.version, "2.0.0");
            assert!(published.valid);
            assert_eq!(directory_members(&library_root(&home).join(&id)).len(), old_members.len() + 1);
        }
    }

    #[test]
    fn publication_rejects_directory_id_drift_before_commit() {
        for preserve_old in [false, true] { assert_interleaved_publication(false, true, preserve_old); }
    }
    #[test]
    fn publication_rejects_zip_id_drift_before_commit() {
        for preserve_old in [false, true] { assert_interleaved_publication(true, true, preserve_old); }
    }
    #[test]
    fn publication_allows_same_id_version_and_content_updates() {
        for archive in [false, true] { assert_interleaved_publication(archive, false, true); }
    }

    #[test]
    fn community_download_does_not_replace_a_new_local_choice_or_claim_its_provenance() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let source = temp.path().join("source");
        let id = "download-guard";
        write_package(&source, id);
        let empty = download_base(&home, id).unwrap();
        assert!(empty.entry.is_none());
        let old = publish_source(&home, &source).unwrap();
        let first = download_base(&home, id).unwrap();
        let stale = |base: &DownloadBase| {
            let result = publish_download(&home, id, &source, base, || panic!("stale provenance"));
            assert!(result.unwrap_err().contains("本机组件已变化"));
        };
        stale(&empty);
        // An intervening re-import gets a new receipt even for identical bytes.
        publish_source(&home, &source).unwrap();
        stale(&first);
        let before = download_base(&home, id).unwrap();
        let upgrade = temp.path().join("upgrade");
        write_package(&upgrade, id);
        let manifest = upgrade.join("component.json");
        let data = fs::read_to_string(&manifest).unwrap().replace("1.0.0", "2.0.0");
        fs::write(&manifest, data).unwrap();
        let new = publish_source(&home, &upgrade).unwrap();
        stale(&before);
        assert_eq!(latest(&home, id).unwrap().unwrap().version_hash, new.version_hash);
        assert!(require_selected_for_install(Path::new(&old.path), id).is_err());
        assert!(require_selected_for_install(Path::new(&new.path), id).is_ok());
        assert!(require_selected_for_install(&source, id).is_ok());
        let fresh = download_base(&home, id).unwrap();
        let mut recorded = false;
        publish_download(&home, id, &upgrade, &fresh, || { recorded = true; Ok(()) }).unwrap();
        assert!(recorded);
    }

    #[test]
    fn publish_list_and_delete_use_formal_content_addressed_paths() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let source = temp.path().join("source");
        write_package(&source, "timer");

        let published = publish_source(&home, &source).unwrap();
        assert_eq!(published.version_hash.len(), 16);
        assert!(published.path.contains("components"));
        assert!(published.path.contains("library"));

        let snapshot = list(&home).unwrap();
        assert_eq!(snapshot.components.len(), 1);
        assert_eq!(snapshot.components[0].id, "timer");

        let deleted = delete(
            &home,
            DeleteLibraryComponentInput {
                path: published.path,
            },
        )
        .unwrap();
        assert_eq!(deleted.deleted_component_id, "timer");
        assert!(list(&home).unwrap().components.is_empty());
        let records=removed(&home).unwrap();
        assert_eq!(records.len(),1);
        assert_eq!(records[0].recovery_id,deleted.recovery_id);
        restore(&home,&deleted.recovery_id).unwrap();
        assert_eq!(list(&home).unwrap().components[0].id,"timer");
        assert!(removed(&home).unwrap().is_empty());
    }

    #[test]
    fn recovery_never_overwrites_new_content_and_rejects_traversal() {
        let temp=tempfile::tempdir().unwrap();let home=temp.path().join("home");let source=temp.path().join("source");
        write_package(&source,"timer");
        let first=publish_source(&home,&source).unwrap();
        let deleted=delete(&home,DeleteLibraryComponentInput{path:first.path}).unwrap();
        assert!(restore(&home,"../library").is_err());
        publish_source(&home,&source).unwrap();
        assert!(restore(&home,&deleted.recovery_id).unwrap_err().contains("同 ID"));
        assert_eq!(removed(&home).unwrap().len(),1);
        assert_eq!(list(&home).unwrap().components.len(),1);
    }

    #[test]
    fn removed_builtin_is_not_reseeded_while_backup_is_available() {
        let temp=tempfile::tempdir().unwrap();let home=temp.path().join("home");let bundled=temp.path().join("bundled");
        write_package(&bundled.join("timer"),"timer");
        ensure_bundled(&home,&bundled).unwrap();
        let first=list(&home).unwrap().components.remove(0);
        let deleted=delete(&home,DeleteLibraryComponentInput{path:first.path}).unwrap();
        ensure_bundled(&home,&bundled).unwrap();
        assert!(list(&home).unwrap().components.is_empty());
        restore(&home,&deleted.recovery_id).unwrap();
        assert_eq!(list(&home).unwrap().components.len(),1);
    }

    #[test]
    fn release_version_wins_over_preserved_timestamps_and_hash_order() {
        let temp = tempfile::tempdir().unwrap();
        let root = library_root(temp.path()).join("radio");
        for (hash, version) in [("ffffffffffffffff", "1.1.0"), ("0000000000000001", "1.2.0")] {
            let path = root.join(hash);
            write_package(&path, "radio");
            let manifest = fs::read_to_string(path.join("component.json")).unwrap();
            fs::write(path.join("component.json"), manifest.replace("1.0.0", version)).unwrap();
        }
        let selected = scan_latest_versions(temp.path()).unwrap();
        assert_eq!(selected[0].version, "1.2.0");
        let mut newer = entry_from_directory(&root.join("0000000000000001")).unwrap();
        let mut older = entry_from_directory(&root.join("ffffffffffffffff")).unwrap();
        newer.created_at_ms = 1;
        newer.mtime_ms = 1;
        older.created_at_ms = 99;
        older.mtime_ms = 99;
        assert!(compare_component_versions(&newer, &older).is_lt());
        for (a, b) in [("1.10.0", "1.9.0"), ("1.2.0", "1.2.0-rc.1"), ("1.2.0-rc.10", "1.2.0-rc.2")] {
            newer.version = a.into(); older.version = b.into();
            assert!(compare_component_versions(&newer, &older).is_lt(), "{a} > {b}");
        }
        newer.version = "1.2.0+new".into(); older.version = "1.2.0+old".into();
        assert!(compare_component_versions(&newer, &older).is_gt(), "equal release uses publication dates");
        newer.version = "legacy-new".into(); older.version = "legacy-old".into();
        assert!(compare_component_versions(&newer, &older).is_gt());
    }

    #[test]
    fn side_scene_without_legacy_sprites_uses_surface_atlas_preview(){
        let dir=tempfile::tempdir().unwrap();fs::write(dir.path().join("world.png"),b"bounded preview test").unwrap();
        let runtime=serde_json::json!({"scene":{"engine":"p4-side-scene-v1"},"surface":{"images":[{"id":"world","asset":"world.png","frame_width":256,"frame_height":64,"frames":1,"fps":1}]}});
        let images=scene_sprite_previews(dir.path(),Some(&runtime));assert_eq!(images.len(),1);assert_eq!(images[0].id,"world");
        assert!(images[0].data_url.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn formal_directory_sprite_packages_validate_and_expose_preview_data() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let source = temp.path().join("source");
        write_package(&source, "sprite-tool");
        fs::write(
            source.join("runtime/widget.json"),
            br#"{
              "schema_version":1,
              "engine":"p4-bounded-runtime-v4",
              "vars":{},
              "states":["idle"],
              "initial_state":"idle",
              "transitions":[],
              "tick":[],
              "dashboard":{"title":"Timer"},
              "scene":{
                "tick_ms":200,
                "active_state":"idle",
                "auto_start":true,
                "grid":{"width":4,"height":4},
                "sprites":[{"id":"hero","asset":"assets/hero.png","frame_width":8,"frame_height":8,"frames":2,"fps":8}],
                "entities":[{"id":"hero","x":0,"y":0,"width":1,"height":1,"sprite":"hero"}],
                "rules":[{"on":"tick","do":[{"op":"move","entity":"hero","dx":1,"dy":0}]}]
              }
            }"#,
        )
        .unwrap();
        let sprite = image::RgbaImage::from_pixel(16, 8, image::Rgba([255, 128, 32, 255]));
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(sprite)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        fs::write(source.join("assets/hero.png"), png.into_inner()).unwrap();

        let published = publish_source(&home, &source).unwrap();
        assert!(published.valid, "{:?}", published.validation_errors);
        let snapshot = list(&home).unwrap();
        assert_eq!(snapshot.components.len(), 1);
        assert_eq!(snapshot.components[0].scene_sprites.len(), 1);
        assert_eq!(snapshot.components[0].scene_sprites[0].id, "hero");
        assert!(snapshot.components[0].scene_sprites[0]
            .data_url
            .starts_with("data:image/png;base64,"));
    }

    #[test]
    fn legacy_migration_copies_valid_packages_without_deleting_sources() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let source = home
            .join(CLAW_PET_DIR_NAME)
            .join(LEGACY_DRAFTS_DIR_NAME)
            .join("old-job")
            .join("legacy-timer");
        write_package(&source, "legacy-timer");

        let snapshot = list(&home).unwrap();
        assert_eq!(snapshot.migration.migrated_count, 1);
        assert!(snapshot.components.iter().all(|entry| entry.last_user_import_at_ms.is_none()));
        assert_eq!(snapshot.components[0].id, "legacy-timer");
        assert!(source.exists());
        assert!(components_root(&home)
            .join(LEGACY_MIGRATION_MARKER)
            .is_file());

        let second = list(&home).unwrap();
        assert_eq!(second.components.len(), 1);
        assert_eq!(second.migration.migrated_count, 1);
    }

    #[test]
    fn delete_rejects_paths_outside_the_formal_library() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let outside = temp.path().join("outside");
        write_package(&outside, "outside");
        ensure_layout(&home).unwrap();

        let error = delete(
            &home,
            DeleteLibraryComponentInput {
                path: outside.display().to_string(),
            },
        )
        .unwrap_err();
        assert!(error.contains("正式组件库之外"));
        assert!(outside.exists());
    }

    #[test]
    fn publication_rejects_executable_or_script_payloads() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let source = temp.path().join("source");
        write_package(&source, "unsafe-widget");
        fs::write(source.join("assets/behavior.js"), "alert('no')").unwrap();

        let error = publish_source(&home, &source).unwrap_err();
        assert!(error.contains("不允许可执行或脚本文件"));
        assert!(list(&home).unwrap().components.is_empty());
    }

    #[test]
    fn zip_import_rejects_oversize_and_platform_paths() {
        let temp = tempfile::tempdir().unwrap();
        for (case, names, size) in [
            ("oversize", vec!["payload"], COMPONENT_IMPORT_MAX_BYTES as usize + 1),
            ("alternate-stream", vec!["payload:stream"], 1),
            ("backslash", vec![r"..\payload"], 1),
            ("traversal", vec!["../payload"], 1),
        ] {
            let input = temp.path().join(format!("{case}.zip"));
            let mut zip = zip::ZipWriter::new(fs::File::create(&input).unwrap());
            for name in names {
                zip.start_file(name, zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated)).unwrap();
                zip.write_all(&vec![0u8; size]).unwrap();
            }
            zip.finish().unwrap();
            assert!(extract_zip_safe(&input, &temp.path().join(case)).is_err(), "{case}");
        }
    }

    #[test]
    fn zip_import_accepts_normal_files_and_rejects_excess_entries() {
        let temp = tempfile::tempdir().unwrap();
        for count in [2, COMPONENT_IMPORT_MAX_FILES + 1] {
            let input = temp.path().join(format!("{count}.zip"));
            let mut zip = zip::ZipWriter::new(fs::File::create(&input).unwrap());
            for i in 0..count {
                zip.start_file(format!("assets/{i}.json"), zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(b"{}").unwrap();
            }
            zip.finish().unwrap();
            let result = extract_zip_safe(&input, &temp.path().join(count.to_string()));
            assert_eq!(result.is_ok(), count <= COMPONENT_IMPORT_MAX_FILES);
        }
    }
}
