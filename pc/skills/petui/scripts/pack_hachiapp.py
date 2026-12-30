#!/usr/bin/env python3
"""Package a PetUI directory and optional WASM module as one .hachiapp archive."""
import sys
import argparse
import os
import subprocess
import hashlib
import json
from pathlib import Path
import re
import struct
import zlib
import tempfile
import zipfile

if __name__ == "__main__":
    sys.dont_write_bytecode = True  # Installed skills may be shared and receipt-checked.

FORMAT = "hachiapp/1"
COVER = "pc/cover.png"
COVER_MAX = 256 * 1024


def validate_cover(data):
    if not (33 < len(data) <= COVER_MAX and data[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR"):
        raise ValueError("封面必须是 PNG 且不超过 256 KiB")
    if struct.unpack(">II", data[16:24]) not in {(320, 240), (640, 480)}:
        raise ValueError("封面尺寸必须为 320×240 或 640×480")
    offset = 8
    saw_pixels = False
    while offset + 12 <= len(data):
        size = struct.unpack_from(">I", data, offset)[0]
        end = offset + 12 + size
        if end > len(data):
            break
        kind = data[offset+4:offset+8]
        crc = struct.unpack_from(">I", data, end-4)[0]
        if zlib.crc32(data[offset+4:end-4]) != crc:
            break
        saw_pixels |= kind == b"IDAT"
        if kind == b"IEND" and not size and end == len(data) and saw_pixels:
            return
        offset = end
    raise ValueError("封面 PNG 数据损坏")


def publication_cover(data, *, allow_legacy_size=False):
    """Decode the bounded PNG on a light backdrop, including palette transparency."""
    from io import BytesIO
    from PIL import Image
    validate_cover(data)
    if not allow_legacy_size and struct.unpack_from(">II", data, 16) != (640, 480):
        raise ValueError("请从组件原生画面导出 640×480 PNG 封面")
    try:
        with Image.open(BytesIO(data)) as image:
            rgba = image.convert("RGBA")
            visible = Image.new("RGB", rgba.size, "white")
            visible.paste(rgba, mask=rgba.getchannel("A"))
    except (OSError, ValueError) as error:
        raise ValueError("组件封面解码失败") from error
    tile = visible.resize((64, 48), Image.Resampling.LANCZOS).quantize(colors=16,
                  method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE).convert("RGB").tobytes()
    colors = {(r >> 3, g >> 2, b >> 3) for r, g, b in zip(tile[::3], tile[1::3], tile[2::3])}
    if len(colors) < 2:
        raise ValueError("封面缩至 64×48 后为空白或纯色，请截取有代表性的组件画面")
    return visible
REQUIRED = ("component.json", "negative-screen.json", "buttons.json",
            "runtime/widget.json", "share.json")
UNSAFE = {".bat",".cmd",".com",".css",".dll",".dylib",".exe",".html",".js",
          ".mjs",".cjs",".ps1",".py",".sh",".so",".svg",".wasm"}


def json_bytes(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def initial_host_dashboard(widget):
    if not isinstance(widget, dict) or widget.get("host") is not True or "hachiWasm" in widget:
        return None
    surface, dashboard = widget.get("surface"), widget.get("dashboard")
    if (isinstance(surface, dict) and surface.get("engine") == "p4-app-surface-v1"
            and surface.get("bindings") == "p4-variable-bindings-v1"
            and isinstance(dashboard, dict) and dashboard
            and all(isinstance(value, str) for value in dashboard.values())):
        return dashboard
    return None


def package_entries(source, max_entries=1024):
    # Count directories too. scandir streams even a single very wide directory.
    directories = [source]
    count = 0
    while directories:
        directory = directories.pop()
        if directory.is_symlink():
            raise ValueError(f"不安全的组件路径: {directory.relative_to(source)}")
        with os.scandir(directory) as entries:
            for entry in entries:
                count += 1
                if count > max_entries:
                    raise ValueError(f"组件源目录超过 {max_entries} 个目录项")
                path = Path(entry.path)
                yield path
                if entry.is_dir(follow_symlinks=False):
                    directories.append(path)


def package_directory(source, module=None):
    from python_plugin import ENTRY as PYTHON_ENTRY
    if not source.is_dir() or source.is_symlink():
        raise ValueError("组件源必须是本地普通目录")
    files = {}
    total = 0
    for path in package_entries(source):
        name = path.relative_to(source).as_posix()
        if path.is_symlink() or ":" in name or "\\" in name:
            raise ValueError(f"不安全的组件路径: {name}")
        if path.is_dir():
            continue
        if not path.is_file() or path.suffix.lower() in UNSAFE and name not in ("runtime/app.wasm", PYTHON_ENTRY):
            raise ValueError(f"组件内不允许该文件: {name}")
        length = path.stat().st_size
        total += length
        if len(files) >= 120 or length > 4*1024*1024 or total > 7*1024*1024:
            raise ValueError("组件超过打包大小或文件数量上限")
        with path.open("rb") as stream:
            data = stream.read(length + 1)
        if len(data) != length:
            raise ValueError(f"打包时文件已变化: {name}")
        files[name] = data
    if module is None:
        module = files.get("runtime/app.wasm")
    for name in REQUIRED:
        if name not in files:
            if (name == "negative-screen.json" and module is None
                    and initial_host_dashboard(json.loads(files.get("runtime/widget.json", b"null"))) is not None):
                continue
            raise ValueError(f"缺少 {name}")
    return files, module


MAX_WASM_BYTES = 192 * 1024
CANVAS_PROFILE = "640x480-v1"
HOST_PROFILE = "hachi-host-v1"
AUDIO_PROFILE = "hachi-audio-v2"
RENDER_PROFILES = {
    b"stack_draw": ("hachiStack", "widgetWasmSpriteStack", "mirui-sprite-stack-v1"),
    b"terrain_draw": ("hachiTerrain", "widgetWasmStackTerrain", "mirui-height-field-v1"),
    b"world_draw": ("hachiWorld", "widgetWasmStackWorld", "mirui-world-canvas-v1"),
    b"scene_draw": ("hachiScene", "widgetWasmScene", "mirui-scene-v1"),
}
AUDIO_ASSET = "assets/speech.hab"
VAULT_PROFILE = "component-vault-v1"
VAULT_IMPORTS = {b"credential_write", b"credential_read", b"credential_erase"}
NETWORK_IMPORTS = {b"service_submit", b"service_poll", b"service_read", b"service_release"}
HOST_IMPORTS = {b"clock_read", b"uv_read", b"random_u32"}
WASM_IMPORTS = HOST_IMPORTS | VAULT_IMPORTS | NETWORK_IMPORTS | RENDER_PROFILES.keys() | {
    b"canvas640", b"text", b"rect", b"blit", b"sprite", b"tone", b"sample", b"load", b"save", b"media_cmd",
}


def wasm_profile(module, include_network=False, *, include_render=False, include_vault=False, component_id=None):
    """Return the profiles selected by imports."""
    if not 8 <= len(module) <= MAX_WASM_BYTES or not module.startswith(b"\0asm\x01\0\0\0"):
        raise ValueError("WASM 模块格式不正确或超过 192 KiB")
    at = 8

    def u32(end):
        nonlocal at
        value = 0
        for shift in range(0, 29, 7):
            if at >= end:
                break
            byte = module[at]
            at += 1
            if shift == 28 and byte > 15:
                break
            value |= (byte & 127) << shift
            if byte < 128:
                return value
        raise ValueError("WASM 区段编码无效")

    def name(end):
        nonlocal at
        length = u32(end)
        if length > end - at:
            raise ValueError("WASM 导入名称越界")
        start = at
        at += length
        return module[start:at]

    type_section = None

    def check_vault_type(index, function):
        nonlocal at
        resume = at
        if type_section is None:
            raise ValueError("WASM 凭据接口缺少类型声明")
        at, limit = type_section
        if index >= u32(limit):
            raise ValueError("WASM 凭据接口类型索引无效")
        for _ in range(index + 1):
            if at >= limit or module[at] != 0x60:
                raise ValueError("WASM 凭据接口函数类型无效")
            at += 1
            params, results = name(limit), name(limit)
        at = resume
        count = 1 if function == b"credential_erase" else 3
        if params != b"\x7f" * count or results != b"\x7f":
            raise ValueError("WASM 凭据接口签名不匹配")

    imports = set()
    saw_imports = saw_memory = False
    while at < len(module):
        kind = module[at]
        at += 1
        length = u32(len(module))
        end = at + length
        if kind == 8 or end > len(module):
            raise ValueError("WASM 区段无效或含有 start")
        if kind == 1:
            type_section = (at, end)
        if kind == 2:
            count = u32(end)
            if saw_imports or count > len(WASM_IMPORTS):
                raise ValueError("WASM 导入过多")
            saw_imports = True
            for _ in range(count):
                namespace, function = name(end), name(end)
                if namespace != b"hachi" or at == end or module[at] != 0 or function not in WASM_IMPORTS or function in imports:
                    raise ValueError("WASM 导入了未开放或重复的宿主接口")
                imports.add(function)
                at += 1
                type_index = u32(end)
                if function in VAULT_IMPORTS:
                    check_vault_type(type_index, function)
            if at != end:
                raise ValueError("WASM 导入区段长度无效")
        if kind == 5:
            if saw_memory or module[at:end] not in (bytes((1, 1, 2, 2)), bytes((1, 1, 4, 4))):
                raise ValueError("WASM 必须使用固定的两页或四页内存")
            saw_memory = True
        at = end
    if b"canvas640" not in imports:
        raise ValueError("组件必须使用 640×480 原生画布，请调整布局与触点，在 hachi_init 中调用 hachi_canvas640() 后重新构建")
    if not saw_memory:
        raise ValueError("WASM 缺少固定内存或原生画布声明")
    if component_id is not None and b"media_cmd" in imports and component_id != "city-radio":
        raise ValueError("media_cmd 仅用于旧电台兼容")
    canvas = CANVAS_PROFILE
    services = HOST_PROFILE if imports & HOST_IMPORTS else None
    audio = AUDIO_PROFILE if b"sample" in imports else None
    profiles = (canvas, services, audio)
    if include_network:
        profiles += (bool(imports & NETWORK_IMPORTS),)
    if include_render:
        profiles += ({key: version for name, (key, _, version) in RENDER_PROFILES.items() if name in imports},)
    if include_vault:
        profiles += (bool(imports & VAULT_IMPORTS),)
    return profiles


def vault_form_fields(runtime):
    return runtime.get("form", {}).get("fields", [])


def vault_text_limit(runtime, name):
    maximum = 127 if runtime.get("quota") == "p4-quota-v3" else 63
    return min([maximum] + [f["max_bytes"] for f in vault_form_fields(runtime)
                            if name in (f.get("var"), f.get("draft_var")) and "max_bytes" in f])


def vault_private_vars(runtime):
    names = {r["credential"]["var"] for r in runtime.get("transitions", [])
             if isinstance(r.get("credential"), dict) and isinstance(r["credential"].get("var"), str)}
    for field in vault_form_fields(runtime):
        pair = {field.get("var"), field.get("draft_var")}
        if names & pair:
            names.update(pair - {None})
    return names


WASM_CONFIG_ENGINE = "p4-wasm-config-v1"
WASM_CONFIG_PATH = "pc/wasm-config.json"


def validate_wasm_config(cfg, runtime, has_wasm=None):
    if cfg is None:
        return
    if has_wasm is False or (has_wasm is None and "hachiWasm" not in runtime):
        raise ValueError("pc/wasm-config.json 仅适用于 WASM 组件")
    if runtime.get("hachiCredentials") != VAULT_PROFILE:
        raise ValueError('pc/wasm-config.json 需要同时在 runtime/widget.json 声明 hachiCredentials="component-vault-v1"')
    if not isinstance(cfg, dict):
        raise ValueError("pc/wasm-config.json 必须是 JSON 对象")
    if cfg.get("engine") != WASM_CONFIG_ENGINE:
        raise ValueError("pc/wasm-config.json 的 engine 必须为 p4-wasm-config-v1")
    def _text(v, limit):
        return (isinstance(v, str) and bool(v.strip()) and len(v.encode("utf-8")) <= limit
                and not any((ord(c) < 32 and c not in "\n\r\t") or 127 <= ord(c) <= 159 for c in v))
    if "title" in cfg and not _text(cfg["title"], 80):
        raise ValueError("wasmConfig.title 须为不超过 80 字节的非空文本")
    if "note" in cfg and not _text(cfg["note"], 300):
        raise ValueError("wasmConfig.note 须为不超过 300 字节的非空文本")
    fields = cfg.get("fields")
    if not isinstance(fields, list) or not 1 <= len(fields) <= 8:
        raise ValueError("wasmConfig.fields 须包含 1–8 个配置项")
    seen_ids, seen_slots = set(), set()
    for idx, f in enumerate(fields):
        if not isinstance(f, dict):
            raise ValueError(f"wasmConfig.fields[{idx}] 必须是对象")
        fid = f.get("id")
        if not isinstance(fid, str) or not re.fullmatch(r"[a-z0-9_-]{1,32}", fid):
            raise ValueError(f"wasmConfig.fields[{idx}].id 格式无效")
        if fid in seen_ids:
            raise ValueError(f"wasmConfig.fields 存在重复 id: {fid}")
        seen_ids.add(fid)
        slot = f.get("slot")
        if type(slot) is not int or not 0 <= slot < 8:
            raise ValueError(f"wasmConfig.fields[{idx}].slot 须为 0–7 的整数")
        if slot in seen_slots:
            raise ValueError(f"wasmConfig.fields 存在重复 slot: {slot}")
        seen_slots.add(slot)
        if not _text(f.get("label"), 80):
            raise ValueError(f"wasmConfig.fields[{idx}].label 无效")
        kind = f.get("type")
        if kind == "text":
            if "maxBytes" in f and (type(f["maxBytes"]) is not int or not 1 <= f["maxBytes"] <= 512):
                raise ValueError(f"wasmConfig.fields[{idx}].maxBytes 须在 1–512 之间")
            if "placeholder" in f and not _text(f["placeholder"], 160):
                raise ValueError(f"wasmConfig.fields[{idx}].placeholder 越界")
        elif kind in ("select", "multi_select"):
            opts = f.get("options")
            if not isinstance(opts, list) or not 1 <= len(opts) <= 64:
                raise ValueError(f"wasmConfig.fields[{idx}].options 须包含 1–64 个选项")
            seen_vals = set()
            for oi, o in enumerate(opts):
                if not isinstance(o, dict):
                    raise ValueError(f"wasmConfig.fields[{idx}].options[{oi}] 必须是对象")
                val = o.get("value")
                if not isinstance(val, str) or not val or len(val.encode("utf-8")) > 64 or "," in val or any(ord(c) < 32 or ord(c) == 127 for c in val):
                    raise ValueError(f"wasmConfig.fields[{idx}].options[{oi}].value 无效")
                if val in seen_vals:
                    raise ValueError(f"wasmConfig.fields[{idx}] 存在重复选项值: {val}")
                seen_vals.add(val)
                if not _text(o.get("label"), 80):
                    raise ValueError(f"wasmConfig.fields[{idx}].options[{oi}].label 无效")
            if kind == "multi_select":
                min_s = f.get("minSelect", 0)
                max_s = f.get("maxSelect", len(opts))
                if type(min_s) is not int or type(max_s) is not int or min_s < 0 or min_s > max_s or max_s > len(opts):
                    raise ValueError(f"wasmConfig.fields[{idx}] minSelect/maxSelect 范围无效")
        elif kind == "toggle":
            pass
        else:
            raise ValueError(f"wasmConfig.fields[{idx}].type 不受支持: {kind!r}")


def validate_wasm_config_file(files, runtime, has_wasm=None):
    if isinstance(runtime, dict) and "wasmTouch" in runtime:
        raise ValueError("wasmTouch 请放在 component.json，不要写入 runtime/widget.json（设备固件会拒收未知顶层字段）")
    if isinstance(runtime, dict) and "wasmConfig" in runtime:
        raise ValueError("wasmConfig 请放在 pc/wasm-config.json，不要写入 runtime/widget.json（设备固件会拒收未知顶层字段）")
    raw = files.get(WASM_CONFIG_PATH)
    if raw is None:
        return
    try:
        cfg = json.loads(raw)
    except (UnicodeError, json.JSONDecodeError) as exc:
        raise ValueError(f"{WASM_CONFIG_PATH} JSON 解析失败") from exc
    validate_wasm_config(cfg, runtime, has_wasm=has_wasm)


def validate_vault(runtime, uses_vault=None):
    try:
        _validate_vault(runtime, uses_vault)
        if isinstance(runtime, dict) and "wasmConfig" in runtime:
            raise ValueError("wasmConfig 请放在 pc/wasm-config.json，不要写入 runtime/widget.json（设备固件会拒收未知顶层字段）")
    except (AttributeError, TypeError, KeyError) as exc:
        raise ValueError("凭据动作引用的组件声明无效") from exc


def _validate_vault(runtime, uses_vault):
    declared = "hachiCredentials" in runtime
    if declared and runtime["hachiCredentials"] != VAULT_PROFILE:
        raise ValueError("hachiCredentials 必须是 component-vault-v1")
    if uses_vault is not None and uses_vault != declared:
        raise ValueError("WASM 凭据接口与 hachiCredentials 声明不匹配")
    rules = runtime.get("transitions", [])
    ticks = runtime.get("tick", [])
    if not isinstance(rules, list) or not isinstance(ticks, list):
        raise ValueError("transitions 和 tick 必须是数组")
    rules = [r for r in rules if isinstance(r, dict)]
    ticks = [t for t in ticks if isinstance(t, dict)]
    branches = [b for b in [*(r.get("else") for r in rules), *ticks, *(t.get("then") for t in ticks)] if isinstance(b, dict)]
    if any("credential" in b for b in branches):
        raise ValueError("credential 只能用于主 transition")
    if not any("credential" in r for r in rules):
        return
    if not declared or uses_vault is not None or "hachiWasm" in runtime:
        raise ValueError("credential 动作需要声明式组件声明 hachiCredentials")
    owned = runtime.get("ownership")
    host = runtime.get("host") is True

    form = runtime.get("form", {})
    reserved = {form.get("focus_var"), form.get("active_var"), *runtime.get("program", {}).get("outputs", [])}
    reserved.update(v for k, v in form.get("keyboard", {}).items() if k.endswith("_var"))
    reserved.update(n.get("count_var") for n in runtime.get("surface", {}).get("elements", []) if n.get("type") == "longtext")
    for field in vault_form_fields(runtime):
        if field.get("kind") != "text":
            reserved.update((field.get("var"), field.get("draft_var")))

    def variable(key, kind):
        if (not isinstance(key, str) or key in reserved or runtime.get("vars", {}).get(key, {}).get("type") != kind
                or host and (owned is None or key in owned.get("host", []))):
            raise ValueError("credential 必须引用本地变量")

    for rule in rules:
        if "credential" not in rule:
            continue
        action = rule["credential"]
        on = rule.get("on", "")
        if (host and (owned is None or on.startswith("host."))
                or any(k in runtime for k in ("local", "instrument", "media"))
                or runtime.get("scene", {}).get("engine") in ("p4-side-scene-v1", "p4-touch-slice-v1")
                or on in ("tab.next", "tab.prev") or on in form.get("actions", {}).values()
                or on in runtime.get("program", {}).get("actions", {})):
            raise ValueError("credential 需要设备本地动作")
        op = action.get("op") if isinstance(action, dict) else None
        if op not in ("write", "read", "erase") or set(action) != ({"op", "slot", "result"} if op == "erase" else {"op", "slot", "result", "var"}):
            raise ValueError("credential 操作或字段无效")
        if type(action["slot"]) is not int or not 0 <= action["slot"] < 8:
            raise ValueError("credential.slot 必须是 0–7 的整数")
        variable(action["result"], "int")
        if op != "erase":
            variable(action["var"], "string")
        maximum = vault_text_limit(runtime, action["var"]) if op == "read" else 0
        limits = runtime.get("limits", {}).get(action["result"], [-10**9, 10**9])
        if not isinstance(limits, list) or len(limits) != 2 or not all(type(v) is int for v in limits) or limits[0] > -3 or limits[1] < maximum:
            raise ValueError("credential.result 的 limits 无法容纳返回值")
    for key in vault_private_vars(runtime):
        if (runtime["vars"][key].get("init", "") != "" or key in runtime.get("persist", {}).get("vars", [])
                or any(isinstance(r.get("set"), dict) and r["set"].get(key, "") != "" for r in rules + branches)):
            raise ValueError("凭据字符串须为空初值，不可写入非空字面值或加入 persist.vars")


def validate_audio_ownership(runtime):
    owners = ("instrument", "media", "local", "program", "host", "sequence", "samples", "sfx")
    surface = runtime.get("surface")
    if any(key in runtime for key in owners):
        raise ValueError("WASM 离线语音不能与其他音频、媒体或宿主服务混用")
    if isinstance(surface, dict):
        for field in ("nodes", "elements"):
            nodes = surface.get(field)
            if isinstance(nodes, list) and any(isinstance(n, dict) and n.get("type") == "clip" for n in nodes):
                raise ValueError("WASM 离线语音不能与视频混用")
        if "big_images" in surface:
            raise ValueError("WASM 离线语音不能与 big_images 混用")


def validate_audio(data):
    error = ValueError("WASM 语音资源格式、数量或时长无效")
    if data is None or not 16 <= len(data) <= 512 * 1024 or data[:4] != b"HAB1":
        raise error
    count, = struct.unpack_from("<I", data, 4)
    cursor = 8 + 8 * count
    if not 1 <= count <= 64 or cursor > len(data):
        raise error
    for index in range(count):
        offset, length = struct.unpack_from("<II", data, 8 + 8 * index)
        if offset != cursor or not 166 <= length <= 166 * 400 or length % 166 or length > len(data) - cursor:
            raise error
        for at in range(cursor, cursor + length, 166):
            if data[at+2] > 88 or data[at+3:at+6] != b"\0\x40\x01" or data[at+165] & 0xf0:
                raise error
        cursor += length
    if cursor != len(data):
        raise error


def native_command(arguments):
    """Use the installed client's contract, including its firmware interpreter."""
    configured = os.environ.get("PETUI_NATIVE_EXECUTABLE")
    if configured:
        desktop = Path(configured)
    else:
        marker = Path.home() / ".claw-pet/authoring/desktop-path"
        if not marker.is_file():
            raise ValueError("Open Component Center to prepare the current PetUI tools")
        desktop = Path(marker.read_text(encoding="utf-8").strip())
    try:
        result = subprocess.run([str(desktop), "--petui", "tool-info"], capture_output=True, text=True, encoding="utf-8", timeout=15)
        if result.returncode or json.loads(result.stdout).get("protocol", 0) < 2:
            raise ValueError("Update Pet Manager and open Component Center before packaging")
        result = subprocess.run([str(desktop), "--petui", *map(str, arguments)], capture_output=True, text=True, encoding="utf-8", timeout=90)
        if result.returncode:
            raise ValueError(result.stderr.strip() or "Native package validation failed")
        return result.stdout.strip()
    except (OSError, subprocess.TimeoutExpired, json.JSONDecodeError) as error:
        raise ValueError(f"PetUI native validation unavailable: {error}") from error


def native_validate(path):
    native_command(["validate", path])


def write_package(destination, files, module=None, *, require_cover=True, device_profile=None):
    if COVER in files and require_cover:
        publication_cover(files[COVER])
    elif COVER in files:
        validate_cover(files[COVER])
    elif require_cover:
        raise ValueError(f"交付包缺少封面 {COVER}")
    info = json.loads(files["component.json"])
    component_id = info["id"]
    if not re.fullmatch(r"[a-z][a-z0-9_-]{0,46}", component_id):
        raise ValueError("组件 ID 不合法")
    manifest = {"format": FORMAT, "id": component_id}
    share = json.loads(files["share.json"])
    if not isinstance(share, dict):
        raise ValueError("share.json 必须是对象")
    title = share.get("title", "")
    name = info.get("name")
    if isinstance(title, str) and not title.strip() and isinstance(name, str) and name.strip():
        share["title"] = name
        files["share.json"] = json_bytes(share)
    widget = json.loads(files["runtime/widget.json"])
    if not isinstance(widget, dict):
        raise ValueError("runtime/widget.json 必须是对象")
    media = widget.get("media")
    if isinstance(media, dict) and media.get("source") == "audio.player":
        raise ValueError("audio.player 已停用。请使用 PetUI 本地媒体服务桥（local-media）创作。")
    surface = widget.get("surface")
    if isinstance(surface, dict) and "services" in surface:
        from app_services import application_errors
        from service_bridge import surface_errors
        declaration = files.get("pc/application.json")
        if declaration is None:
            raise ValueError("服务桥组件缺少 pc/application.json")
        errors = surface_errors(surface, widget) + application_errors(json.loads(declaration), widget)
        if errors:
            raise ValueError("；".join(errors))
    # Match the native runtime's compatible container defaults.
    widget.setdefault("vars", {})
    widget.setdefault("transitions", [])
    states = widget.get("states")
    transitions = widget.get("transitions", [])
    if not isinstance(transitions, list):
        raise ValueError("runtime/widget.json.transitions 必须是数组")
    for index, rule in enumerate(transitions):
        source = rule.get("from") if isinstance(rule, dict) else None
        if source == "*" or (isinstance(source, str) and source and
                             isinstance(states, list) and source in states):
            continue
        raise ValueError(
            f"runtime/widget.json.transitions[{index}].from 必须是已声明的状态或 '*'"
        )
    if module is not None:
        from keyboard_view import keyboard_view, validate as validate_keyboard_view

        canvas, services, audio, network, render, vault = wasm_profile(
            module, include_network=True, include_render=True, include_vault=True, component_id=component_id)
        validate_vault(widget, vault)
        if network:
            from component_network import validate as validate_network
            validate_network(widget.get("hachiNetwork"))
        elif "hachiNetwork" in widget:
            raise ValueError("Unused component network declaration")
        profiles = [("hachiCanvas", canvas), ("hachiHost", services), ("hachiAudio", audio)]
        profiles.extend((key, render.get(key)) for key, _, _ in RENDER_PROFILES.values())
        for key, profile in profiles:
            if profile:
                widget[key] = profile
            else:
                widget.pop(key, None)
        sample_count = 0
        if audio:
            validate_audio_ownership(widget)
            bank = files.get(AUDIO_ASSET)
            validate_audio(bank)
            sample_count, = struct.unpack_from("<I", bank, 4)
            widget["hachiAudioSha256"] = hashlib.sha256(bank).hexdigest()
        else:
            widget.pop("hachiAudioSha256", None)
        if not audio and AUDIO_ASSET in files:
            raise ValueError("WASM 模块未使用包内语音资源")
        desktop_view = keyboard_view(module)
        if desktop_view is not None:
            validate_keyboard_view(desktop_view, sample_count=sample_count, module=module)
        widget["hachiWasm"] = hashlib.sha256(module).hexdigest()
        files["runtime/widget.json"] = json_bytes(widget)
        files["runtime/app.wasm"] = module
    elif AUDIO_ASSET in files or any(key in widget for key in ("hachiWasm", "hachiCanvas", "hachiHost", "hachiAudio", "hachiAudioSha256", "hachiNetwork")) or any(
            key in widget for key, _, _ in RENDER_PROFILES.values()):
        raise ValueError("声明了 WASM 但包内缺少 runtime/app.wasm")
    if module is None:
        validate_vault(widget)
    validate_wasm_config_file(files, widget, has_wasm=(module is not None))
    dashboard = initial_host_dashboard(widget)
    if dashboard is not None:
        preview = json.loads(files.get("negative-screen.json", b"{}"))
        if not isinstance(preview, dict):
            raise ValueError("negative-screen.json 必须是对象")
        if preview.get("dashboard") != dashboard:
            preview["dashboard"] = dashboard
            files["negative-screen.json"] = json_bytes(preview)
    files["runtime/widget.json"] = json_bytes(widget)
    files["hachiapp.json"] = json_bytes(manifest)
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as scratch:
        staged = Path(scratch) / destination.name
        with zipfile.ZipFile(staged, "w") as archive:
            assets = zipfile.ZipInfo("assets/")
            assets.external_attr = (0o40755 << 16) | 0x10
            archive.writestr(assets, b"")
            for name, data in sorted(files.items()):
                archive.writestr(zipfile.ZipInfo(name), data)
        native_validate(staged)
        delivery = None
        if device_profile is not None:
            from p4_local_delivery import PROFILE, compile_payload
            if device_profile != PROFILE:
                raise ValueError("未知设备目录配置")
            delivery = compile_payload(files)
            if delivery is None:
                raise ValueError("组件超出 WiFi6 本地目录配置")
        staged.replace(destination)
        if delivery is not None:
            return {k: v for k, v in delivery.items() if k != "payload"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--wasm", type=Path)
    parser.add_argument("--keyboard-view", type=Path, help="embed the protected presentation declaration and local sprites")
    parser.add_argument("--device-profile", choices=["p4-local-v1"], help="check WiFi6 delivery and report costs")
    args = parser.parse_args()
    if args.output.suffix != ".hachiapp":
        parser.error("输出必须为 .hachiapp")
    if args.wasm and args.wasm.stat().st_size > MAX_WASM_BYTES:
        parser.error("WASM 模块超过 192 KiB")
    try:
        files, module = package_directory(args.source, args.wasm.read_bytes() if args.wasm else None)
        if args.keyboard_view:
            from keyboard_view import append_keyboard_view

            if module is None:
                raise ValueError("键位显示需要 runtime/app.wasm")
            layout = json.loads(args.keyboard_view.read_text(encoding="utf-8"))
            module = append_keyboard_view(module, layout, args.keyboard_view.parent)
        costs = write_package(args.output, files, module, require_cover=True, device_profile=args.device_profile)
        if costs is not None:
            print(json.dumps(costs, sort_keys=True))
    except (ValueError, OSError, KeyError) as exc:
        parser.error(str(exc))
    print(args.output.resolve())


if __name__ == "__main__":
    main()
